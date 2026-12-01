//! Tree-backed Serde deserialization.

mod stream;
mod tree;

use core::cell::RefCell;

use ryml::NodeId;
#[cfg(not(feature = "alloc"))]
use ryml::{CapacityError, Resource};
#[cfg(feature = "alloc")]
use serde::de::DeserializeOwned;
use serde::de::value::BorrowedStrDeserializer;
use serde::de::{DeserializeSeed, EnumAccess, MapAccess, SeqAccess, VariantAccess, Visitor};
use serde::{Deserialize, Deserializer};

#[cfg(feature = "alloc")]
use ryml::Tree;
#[cfg(feature = "std")]
use std::io::Read;
#[cfg(feature = "std")]
use std::path::Path;

use crate::error::{Error, ErrorKind, Expected, Unsupported};
use crate::options::{DuplicateKeyPolicy, Profile, ReadOptions, ReferencePolicy, UnknownTagPolicy};
use crate::schema::{self, ScalarError, ScalarValue, StandardTag};
use crate::scratch::Scratch;

#[cfg(feature = "std")]
pub use self::stream::{from_reader_stream, from_reader_stream_with};
#[cfg(feature = "alloc")]
pub use self::stream::{
    from_slice_stream, from_slice_stream_with, from_str_stream, from_str_stream_with,
};
use self::tree::{Side, TreeView};

#[cfg(feature = "alloc")]
pub use self::stream::{
    from_fixed_tree_stream, from_fixed_tree_stream_with, from_tree_stream, from_tree_stream_with,
};

/// A deserializer over one node in an existing `ryml` tree.
///
/// Values may borrow directly from the tree and, when supplied, decoded binary
/// values borrow disjoint allocations from a caller-provided [`Scratch`].
pub struct NodeDeserializer<'de, 'ctx> {
    view: TreeView<'de>,
    node: NodeId,
    side: Side,
    options: ReadOptions,
    depth: usize,
    scratch: Option<&'ctx RefCell<&'ctx mut Scratch<'de>>>,
    suppress_local_tag: bool,
}

impl Clone for NodeDeserializer<'_, '_> {
    fn clone(&self) -> Self {
        *self
    }
}

impl Copy for NodeDeserializer<'_, '_> {}

impl<'de, 'ctx> NodeDeserializer<'de, 'ctx> {
    pub(crate) fn new(
        view: TreeView<'de>,
        node: NodeId,
        options: ReadOptions,
        scratch: Option<&'ctx RefCell<&'ctx mut Scratch<'de>>>,
    ) -> Self {
        Self {
            view,
            node,
            side: Side::Val,
            options,
            depth: 0,
            scratch,
            suppress_local_tag: false,
        }
    }

    fn at(self, node: NodeId, side: Side) -> Self {
        Self {
            node,
            side,
            suppress_local_tag: false,
            ..self
        }
    }

    fn child(self, node: NodeId) -> Self {
        Self {
            node,
            side: Side::Val,
            depth: self.depth.saturating_add(1),
            suppress_local_tag: false,
            ..self
        }
    }

    fn scalar(self) -> Result<tree::Scalar<'de>, Error> {
        self.view.scalar(self.node, self.side)
    }

    fn local_tag(self) -> Result<Option<&'de str>, Error> {
        if self.suppress_local_tag {
            return Ok(None);
        }
        let Some(tag) = self.view.tag(self.node, self.side)? else {
            return Ok(None);
        };
        // A lone `!` is YAML's non-specific string tag, not a local enum tag.
        if tag.len() <= 1 || tag[0] != b'!' || tag.starts_with(b"!!") || tag.starts_with(b"!<") {
            return Ok(None);
        }
        core::str::from_utf8(&tag[1..])
            .map(Some)
            .map_err(|_| Error::new(ErrorKind::InvalidUtf8).at(self.node))
    }

    fn unknown_tag(self, tag: &[u8]) -> Result<(), Error> {
        if tag == b"!"
            || (tag.starts_with(b"!") && !tag.starts_with(b"!!") && !tag.starts_with(b"!<"))
        {
            return Ok(());
        }
        match self.options.unknown_tags {
            UnknownTagPolicy::Ignore => Ok(()),
            UnknownTagPolicy::Error => Err(Error::new(ErrorKind::UnknownTag).at(self.node)),
        }
    }

    fn standard_tag(self, tag: Option<&[u8]>) -> Result<Option<StandardTag>, Error> {
        let Some(tag) = tag else {
            return Ok(None);
        };
        if tag == b"!" {
            return Ok(Some(StandardTag::Str));
        }
        match schema::standard_tag(tag) {
            Some(Some(StandardTag::Seq)) => Err(Error::expected(Expected::Sequence, self.node)),
            Some(Some(StandardTag::Map)) => Err(Error::expected(Expected::Mapping, self.node)),
            Some(Some(tag)) => Ok(Some(tag)),
            Some(None) | None => {
                self.unknown_tag(tag)?;
                Ok(None)
            }
        }
    }

    fn resolved(self) -> Result<ScalarValue<'de>, Error> {
        let scalar = self.scalar()?;
        let tag = self.standard_tag(scalar.tag)?;
        schema::resolve(scalar.bytes, self.options.profile, scalar.quoted, tag)
            .map_err(|error| Error::scalar(error, self.node))
    }

    fn text(self) -> Result<&'de str, Error> {
        let scalar = self.scalar()?;
        let tag = self.standard_tag(scalar.tag)?;
        schema::string(scalar.bytes, self.options.profile, scalar.quoted, tag)
            .map_err(|error| Error::scalar(error, self.node))
    }

    fn enter(self, expected: Expected) -> Result<(), Error> {
        self.view.check_reference(self.node)?;
        if self.depth >= self.options.limits.max_depth {
            Err(Error::new(ErrorKind::DepthLimitExceeded {
                limit: self.options.limits.max_depth,
            })
            .at(self.node))
        } else if (expected == Expected::Sequence && !self.view.is_seq(self.node))
            || (expected == Expected::Mapping && !self.view.is_map(self.node))
        {
            Err(Error::expected(expected, self.node))
        } else {
            self.validate_container_tag(expected)?;
            Ok(())
        }
    }

    fn validate_container_tag(self, expected: Expected) -> Result<(), Error> {
        let Some(raw) = self.view.tag(self.node, self.side)? else {
            return Ok(());
        };
        if raw == b"!" {
            return Ok(());
        }
        let Some(known) = schema::standard_tag(raw) else {
            return self.unknown_tag(raw);
        };
        let Some(tag) = known else {
            return self.unknown_tag(raw);
        };
        let agrees = matches!(
            (expected, tag),
            (Expected::Sequence, StandardTag::Seq) | (Expected::Mapping, StandardTag::Map)
        );
        if agrees {
            Ok(())
        } else {
            Err(Error::expected(expected, self.node))
        }
    }

    fn legacy_empty_container(self) -> Result<bool, Error> {
        if self.options.profile != Profile::SerdeYaml || !self.view.node(self.node).ty().has_val() {
            return Ok(false);
        }
        let scalar = self.scalar()?;
        Ok(scalar.bytes.is_empty() && !scalar.quoted && scalar.tag.is_none())
    }

    fn seq_access(self) -> Result<NodeSeqAccess<'de, 'ctx>, Error> {
        self.enter(Expected::Sequence)?;
        Ok(NodeSeqAccess {
            de: self,
            next: self.view.first_child(self.node),
        })
    }

    fn map_access(self) -> Result<NodeMapAccess<'de, 'ctx>, Error> {
        self.enter(Expected::Mapping)?;
        Ok(NodeMapAccess {
            de: self,
            next: self.view.first_child(self.node),
            pending: None,
        })
    }

    fn signed<T>(self) -> Result<T, Error>
    where
        T: TryFrom<i128>,
    {
        self.view.check_reference(self.node)?;
        let scalar = self.scalar()?;
        let tag = self.standard_tag(scalar.tag)?;
        let value = schema::signed(scalar.bytes, self.options.profile, scalar.quoted, tag)
            .map_err(|error| Error::scalar(error, self.node))?;
        T::try_from(value).map_err(|_| Error::scalar(ScalarError::IntegerOverflow, self.node))
    }

    fn unsigned<T>(self) -> Result<T, Error>
    where
        T: TryFrom<u128>,
    {
        self.view.check_reference(self.node)?;
        let scalar = self.scalar()?;
        let tag = self.standard_tag(scalar.tag)?;
        let value = schema::unsigned(scalar.bytes, self.options.profile, scalar.quoted, tag)
            .map_err(|error| Error::scalar(error, self.node))?;
        T::try_from(value).map_err(|_| Error::scalar(ScalarError::IntegerOverflow, self.node))
    }

    fn float(self) -> Result<f64, Error> {
        self.view.check_reference(self.node)?;
        let scalar = self.scalar()?;
        let tag = self.standard_tag(scalar.tag)?;
        match schema::float64(scalar.bytes, scalar.quoted, tag) {
            Ok(value) => Ok(value),
            Err(ScalarError::InvalidFloat)
                if self.options.profile == Profile::SerdeYaml
                    && !scalar.quoted
                    && tag != Some(StandardTag::Str) =>
            {
                // serde_yaml's Number permits its integer variants to be read
                // as floating-point values, even though their lexical form has
                // neither a decimal point nor an exponent.
                match schema::resolve(scalar.bytes, self.options.profile, false, tag)
                    .map_err(|error| Error::scalar(error, self.node))?
                {
                    ScalarValue::I64(value) => Ok(value as f64),
                    ScalarValue::U64(value) => Ok(value as f64),
                    ScalarValue::I128(value) => Ok(value as f64),
                    ScalarValue::U128(value) => Ok(value as f64),
                    _ => Err(Error::scalar(ScalarError::InvalidFloat, self.node)),
                }
            }
            Err(error) => Err(Error::scalar(error, self.node)),
        }
    }

    fn deserialize_bytes_inner<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        self.view.check_reference(self.node)?;
        if self.options.profile == Profile::SerdeYaml {
            return Err(serde::de::Error::custom(
                "serde_yaml byte hooks are unsupported by serde-ryml",
            ));
        }
        let scalar = self.scalar()?;
        let tag = self.standard_tag(scalar.tag)?;
        if tag != Some(StandardTag::Binary) {
            return visitor.visit_borrowed_bytes(scalar.bytes);
        }

        if let Some(scratch) = self.scratch {
            let decoded = {
                let mut scratch = scratch.borrow_mut();
                let output = scratch.allocate(scalar.bytes.len())?;
                crate::binary::decode(scalar.bytes, output)
                    .map_err(|error| Error::new(ErrorKind::Base64(error)).at(self.node))?
            };
            visitor.visit_borrowed_bytes(decoded)
        } else {
            #[cfg(feature = "alloc")]
            {
                let mut output = alloc::vec![0; scalar.bytes.len()];
                let len = crate::binary::decode(scalar.bytes, &mut output)
                    .map_err(|error| Error::new(ErrorKind::Base64(error)).at(self.node))?
                    .len();
                output.truncate(len);
                visitor.visit_byte_buf(output)
            }
            #[cfg(not(feature = "alloc"))]
            {
                Err(Error::new(ErrorKind::Capacity(CapacityError {
                    resource: Resource::Scratch,
                    required: Some(scalar.bytes.len()),
                }))
                .at(self.node))
            }
        }
    }

    fn enum_access(self) -> Result<NodeEnumAccess<'de, 'ctx>, Error> {
        self.view.check_reference(self.node)?;
        if let Some(tag) = self.local_tag()? {
            return Ok(NodeEnumAccess {
                de: self,
                variant: EnumVariant::Borrowed(tag),
                payload: Some(NodeDeserializer {
                    suppress_local_tag: true,
                    ..self
                }),
            });
        }
        if self.view.is_map(self.node) {
            self.enter(Expected::Mapping)?;
            let first = self.view.first_child(self.node);
            let Some(first) = first else {
                return Err(Error::expected(Expected::Enum, self.node));
            };
            if self.view.next_sibling(first).is_some() {
                return Err(Error::expected(Expected::Enum, self.node));
            }
            if !self.view.node(first).ty().has_key() {
                return Err(Error::expected(Expected::ScalarKey, first));
            }
            return Ok(NodeEnumAccess {
                de: self,
                variant: EnumVariant::Node(first, Side::Key),
                payload: Some(self.child(first).at(first, Side::Val)),
            });
        }
        // A plain scalar is the unit-variant spelling. Resolve it as text at
        // the identifier boundary, rather than accepting arbitrary bytes.
        let _ = self.text()?;
        Ok(NodeEnumAccess {
            de: self,
            variant: EnumVariant::Node(self.node, self.side),
            payload: None,
        })
    }
}

macro_rules! deserialize_signed {
    ($method:ident, $visit:ident, $type:ty) => {
        fn $method<V>(self, visitor: V) -> Result<V::Value, Self::Error>
        where
            V: Visitor<'de>,
        {
            visitor.$visit(self.signed::<$type>()?)
        }
    };
}

macro_rules! deserialize_unsigned {
    ($method:ident, $visit:ident, $type:ty) => {
        fn $method<V>(self, visitor: V) -> Result<V::Value, Self::Error>
        where
            V: Visitor<'de>,
        {
            visitor.$visit(self.unsigned::<$type>()?)
        }
    };
}

impl<'de> Deserializer<'de> for NodeDeserializer<'de, '_> {
    type Error = Error;

    fn deserialize_any<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.view.check_reference(self.node)?;
        if self.local_tag()?.is_some() {
            return visitor.visit_enum(self.enum_access()?);
        }
        // A mapping member with a container value is a KEYSEQ or KEYMAP node.
        // Its key side is still the scalar key, not the container value.
        if self.side == Side::Val && self.view.is_map(self.node) {
            if self.legacy_empty_container()? {
                return visitor.visit_map(NodeMapAccess {
                    de: self,
                    next: None,
                    pending: None,
                });
            }
            return visitor.visit_map(self.map_access()?);
        }
        if self.side == Side::Val && self.view.is_seq(self.node) {
            return visitor.visit_seq(self.seq_access()?);
        }
        match self.resolved()? {
            ScalarValue::Null => visitor.visit_unit(),
            ScalarValue::Bool(value) => visitor.visit_bool(value),
            ScalarValue::I64(value) => visitor.visit_i64(value),
            ScalarValue::U64(value) => visitor.visit_u64(value),
            ScalarValue::I128(value) => visitor.visit_i128(value),
            ScalarValue::U128(value) => visitor.visit_u128(value),
            ScalarValue::F64(value) => visitor.visit_f64(value),
            ScalarValue::Str(value) => {
                let value = core::str::from_utf8(value)
                    .map_err(|_| Error::new(ErrorKind::InvalidUtf8).at(self.node))?;
                visitor.visit_borrowed_str(value)
            }
        }
    }

    fn deserialize_bool<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        match self.resolved()? {
            ScalarValue::Bool(value) => visitor.visit_bool(value),
            _ => Err(Error::scalar(ScalarError::InvalidBool, self.node)),
        }
    }

    deserialize_signed!(deserialize_i8, visit_i8, i8);
    deserialize_signed!(deserialize_i16, visit_i16, i16);
    deserialize_signed!(deserialize_i32, visit_i32, i32);
    deserialize_signed!(deserialize_i64, visit_i64, i64);
    deserialize_signed!(deserialize_i128, visit_i128, i128);
    deserialize_unsigned!(deserialize_u8, visit_u8, u8);
    deserialize_unsigned!(deserialize_u16, visit_u16, u16);
    deserialize_unsigned!(deserialize_u32, visit_u32, u32);
    deserialize_unsigned!(deserialize_u64, visit_u64, u64);
    deserialize_unsigned!(deserialize_u128, visit_u128, u128);

    fn deserialize_f32<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.view.check_reference(self.node)?;
        let scalar = self.scalar()?;
        let tag = self.standard_tag(scalar.tag)?;
        match schema::float32(scalar.bytes, scalar.quoted, tag) {
            Ok(value) => visitor.visit_f32(value),
            Err(ScalarError::InvalidFloat)
                if self.options.profile == Profile::SerdeYaml
                    && !scalar.quoted
                    && tag != Some(StandardTag::Str) =>
            {
                let value = self.float()?;
                let narrowed = value as f32;
                if value.is_finite() && narrowed.is_infinite() {
                    Err(Error::scalar(ScalarError::FloatOverflow, self.node))
                } else {
                    visitor.visit_f32(narrowed)
                }
            }
            Err(error) => Err(Error::scalar(error, self.node)),
        }
    }

    fn deserialize_f64<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        visitor.visit_f64(self.float()?)
    }

    fn deserialize_char<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        let text = self.text()?;
        let mut chars = text.chars();
        let Some(value) = chars.next() else {
            return Err(Error::expected(Expected::String, self.node));
        };
        if chars.next().is_some() {
            return Err(Error::expected(Expected::String, self.node));
        }
        visitor.visit_char(value)
    }

    fn deserialize_str<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        visitor.visit_borrowed_str(self.text()?)
    }

    fn deserialize_string<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        visitor.visit_borrowed_str(self.text()?)
    }

    fn deserialize_bytes<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_bytes_inner(visitor)
    }

    fn deserialize_byte_buf<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_bytes_inner(visitor)
    }

    fn deserialize_option<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.view.check_reference(self.node)?;
        if self.local_tag()?.is_some() {
            return visitor.visit_some(self);
        }
        if !self.view.is_map(self.node)
            && !self.view.is_seq(self.node)
            && matches!(self.resolved()?, ScalarValue::Null)
        {
            return visitor.visit_none();
        }
        visitor.visit_some(self)
    }

    fn deserialize_unit<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        match self.resolved()? {
            ScalarValue::Null => visitor.visit_unit(),
            _ => Err(Error::expected(Expected::Null, self.node)),
        }
    }

    fn deserialize_unit_struct<V>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_unit(visitor)
    }

    fn deserialize_newtype_struct<V>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_seq<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        if self.legacy_empty_container()? {
            self.view.check_reference(self.node)?;
            return visitor.visit_seq(NodeSeqAccess {
                de: self,
                next: None,
            });
        }
        visitor.visit_seq(self.seq_access()?)
    }

    fn deserialize_tuple<V>(self, _len: usize, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_seq(visitor)
    }

    fn deserialize_tuple_struct<V>(
        self,
        _name: &'static str,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_seq(visitor)
    }

    fn deserialize_map<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        if self.legacy_empty_container()? {
            self.view.check_reference(self.node)?;
            return visitor.visit_map(NodeMapAccess {
                de: self,
                next: None,
                pending: None,
            });
        }
        visitor.visit_map(self.map_access()?)
    }

    fn deserialize_struct<V>(
        self,
        _name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_map(visitor)
    }

    fn deserialize_enum<V>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        visitor.visit_enum(self.enum_access()?)
    }

    fn deserialize_identifier<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_str(visitor)
    }

    fn deserialize_ignored_any<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.view.check_reference(self.node)?;
        visitor.visit_unit()
    }
}

struct NodeSeqAccess<'de, 'ctx> {
    de: NodeDeserializer<'de, 'ctx>,
    next: Option<NodeId>,
}

impl<'de> SeqAccess<'de> for NodeSeqAccess<'de, '_> {
    type Error = Error;

    fn next_element_seed<T>(&mut self, seed: T) -> Result<Option<T::Value>, Self::Error>
    where
        T: DeserializeSeed<'de>,
    {
        let Some(node) = self.next else {
            return Ok(None);
        };
        self.next = self.de.view.next_sibling(node);
        seed.deserialize(self.de.child(node)).map(Some)
    }
}

struct NodeMapAccess<'de, 'ctx> {
    de: NodeDeserializer<'de, 'ctx>,
    next: Option<NodeId>,
    pending: Option<NodeId>,
}

impl NodeMapAccess<'_, '_> {
    fn previous_equal(&self, node: NodeId) -> Result<bool, Error> {
        let mut previous = self.de.view.first_child(self.de.node);
        while let Some(candidate) = previous {
            if candidate == node {
                return Ok(false);
            }
            if keys_equal(self.de, candidate, node)? {
                return Ok(true);
            }
            previous = self.de.view.next_sibling(candidate);
        }
        Ok(false)
    }

    fn next_equal(&self, node: NodeId) -> Result<bool, Error> {
        let mut next = self.de.view.next_sibling(node);
        while let Some(candidate) = next {
            if keys_equal(self.de, node, candidate)? {
                return Ok(true);
            }
            next = self.de.view.next_sibling(candidate);
        }
        Ok(false)
    }

    fn select(&self, node: NodeId) -> Result<bool, Error> {
        let reject_merge = match self.de.options.references {
            ReferencePolicy::Reject => true,
            ReferencePolicy::Resolve { merge, .. } => merge,
        };
        if self.de.view.is_merge_key(node)? && reject_merge {
            let error = ryml::ResolveError {
                kind: ryml::ResolveErrorKind::MergeTargetNotMap,
                node,
            };
            return Err(Error::new(ErrorKind::Reference(error)).at(node));
        }
        match self.de.options.duplicate_keys {
            DuplicateKeyPolicy::PassThrough => Ok(true),
            DuplicateKeyPolicy::Error => {
                if self.previous_equal(node)? {
                    Err(Error::new(ErrorKind::DuplicateKey).at(node))
                } else {
                    Ok(true)
                }
            }
            DuplicateKeyPolicy::FirstWins => Ok(!self.previous_equal(node)?),
            DuplicateKeyPolicy::LastWins => Ok(!self.next_equal(node)?),
        }
    }
}

impl<'de> MapAccess<'de> for NodeMapAccess<'de, '_> {
    type Error = Error;

    fn next_key_seed<K>(&mut self, seed: K) -> Result<Option<K::Value>, Self::Error>
    where
        K: DeserializeSeed<'de>,
    {
        while let Some(node) = self.next {
            self.next = self.de.view.next_sibling(node);
            let key_type = self.de.view.node(node).ty();
            if key_type.is_container() && !key_type.has_key() {
                return Err(Error::new(ErrorKind::Unsupported(Unsupported::ContainerKey)).at(node));
            }
            if !key_type.has_key() {
                return Err(Error::expected(Expected::ScalarKey, node));
            }
            if key_type.is_key_literal() || key_type.is_key_folded() {
                return Err(Error::new(ErrorKind::Unsupported(Unsupported::MultilineKey)).at(node));
            }
            if !self.select(node)? {
                continue;
            }
            self.pending = Some(node);
            return seed
                .deserialize(self.de.child(node).at(node, Side::Key))
                .map(Some);
        }
        Ok(None)
    }

    fn next_value_seed<V>(&mut self, seed: V) -> Result<V::Value, Self::Error>
    where
        V: DeserializeSeed<'de>,
    {
        let Some(node) = self.pending.take() else {
            return Err(serde::de::Error::custom(
                "next_value_seed called before next_key_seed",
            ));
        };
        seed.deserialize(self.de.child(node).at(node, Side::Val))
    }
}

fn resolved_key<'de>(
    de: NodeDeserializer<'de, '_>,
    node: NodeId,
) -> Result<ScalarValue<'de>, Error> {
    let key = de.view.scalar(node, Side::Key)?;
    let tag = de.at(node, Side::Key).standard_tag(key.tag)?;
    schema::resolve(key.bytes, de.options.profile, key.quoted, tag)
        .map_err(|error| Error::scalar(error, node))
}

fn integer_key(value: ScalarValue<'_>) -> Option<(bool, u128)> {
    match value {
        ScalarValue::I64(value) => Some((value < 0, value.unsigned_abs().into())),
        ScalarValue::U64(value) => Some((false, value.into())),
        ScalarValue::I128(value) => Some((value < 0, value.unsigned_abs())),
        ScalarValue::U128(value) => Some((false, value)),
        _ => None,
    }
}

fn keys_equal(de: NodeDeserializer<'_, '_>, left: NodeId, right: NodeId) -> Result<bool, Error> {
    let left = resolved_key(de, left)?;
    let right = resolved_key(de, right)?;
    if let (Some(left), Some(right)) = (integer_key(left), integer_key(right)) {
        return Ok(left == right);
    }
    Ok(match (left, right) {
        (ScalarValue::Null, ScalarValue::Null) => true,
        (ScalarValue::Bool(left), ScalarValue::Bool(right)) => left == right,
        (ScalarValue::F64(left), ScalarValue::F64(right)) => {
            left == right || left.is_nan() && right.is_nan() && left.to_bits() == right.to_bits()
        }
        (ScalarValue::Str(left), ScalarValue::Str(right)) => left == right,
        _ => false,
    })
}

enum EnumVariant<'de> {
    Borrowed(&'de str),
    Node(NodeId, Side),
}

struct NodeEnumAccess<'de, 'ctx> {
    de: NodeDeserializer<'de, 'ctx>,
    variant: EnumVariant<'de>,
    payload: Option<NodeDeserializer<'de, 'ctx>>,
}

struct NodeVariantAccess<'de, 'ctx> {
    de: NodeDeserializer<'de, 'ctx>,
    payload: Option<NodeDeserializer<'de, 'ctx>>,
}

impl<'de, 'ctx> EnumAccess<'de> for NodeEnumAccess<'de, 'ctx> {
    type Error = Error;
    type Variant = NodeVariantAccess<'de, 'ctx>;

    fn variant_seed<V>(self, seed: V) -> Result<(V::Value, Self::Variant), Self::Error>
    where
        V: DeserializeSeed<'de>,
    {
        let value = match self.variant {
            EnumVariant::Borrowed(tag) => {
                seed.deserialize(BorrowedStrDeserializer::<Error>::new(tag))?
            }
            EnumVariant::Node(node, side) => {
                seed.deserialize(self.de.child(node).at(node, side))?
            }
        };
        Ok((
            value,
            NodeVariantAccess {
                de: self.de,
                payload: self.payload,
            },
        ))
    }
}

impl<'de> VariantAccess<'de> for NodeVariantAccess<'de, '_> {
    type Error = Error;

    fn unit_variant(self) -> Result<(), Self::Error> {
        let Some(payload) = self.payload else {
            return Ok(());
        };
        match payload.resolved()? {
            ScalarValue::Null => Ok(()),
            _ => Err(Error::expected(Expected::Null, payload.node)),
        }
    }

    fn newtype_variant_seed<T>(self, seed: T) -> Result<T::Value, Self::Error>
    where
        T: DeserializeSeed<'de>,
    {
        let Some(payload) = self.payload else {
            return Err(Error::expected(Expected::Enum, self.de.node));
        };
        seed.deserialize(payload)
    }

    fn tuple_variant<V>(self, _len: usize, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        let Some(payload) = self.payload else {
            return Err(Error::expected(Expected::Sequence, self.de.node));
        };
        payload.deserialize_seq(visitor)
    }

    fn struct_variant<V>(
        self,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        let Some(payload) = self.payload else {
            return Err(Error::expected(Expected::Mapping, self.de.node));
        };
        payload.deserialize_map(visitor)
    }
}

pub(crate) fn check_nodes(view: TreeView<'_>, options: ReadOptions) -> Result<(), Error> {
    if view.size() > options.limits.max_nodes {
        Err(Error::new(ErrorKind::NodeLimitExceeded {
            limit: options.limits.max_nodes,
        }))
    } else {
        Ok(())
    }
}

pub(crate) fn one_document(view: TreeView<'_>) -> Result<NodeId, Error> {
    let root = view.root();
    if !view.is_stream(root) {
        if view.is_value(root) {
            return Ok(root);
        }
        return Err(Error::new(ErrorKind::NoDocument));
    }
    let mut documents = view.first_child(root);
    let Some(document) = documents else {
        return Err(Error::new(ErrorKind::NoDocument));
    };
    documents = view.next_sibling(document);
    if documents.is_some() {
        Err(Error::new(ErrorKind::MultipleDocuments))
    } else {
        Ok(document)
    }
}

pub(crate) fn validate_borrowed_document(
    view: TreeView<'_>,
    document: NodeId,
    options: ReadOptions,
) -> Result<(), Error> {
    let mut current = Some(document);
    while let Some(node) = current {
        // Borrowing entry points cannot expand an alias, irrespective of the
        // configured expansion policy. Owned inputs have already resolved it.
        view.check_reference(node)?;
        let reject_merge = match options.references {
            ReferencePolicy::Reject => true,
            ReferencePolicy::Resolve { merge, .. } => merge,
        };
        if reject_merge && view.is_merge_key(node)? {
            let error = ryml::ResolveError {
                kind: ryml::ResolveErrorKind::MergeTargetNotMap,
                node,
            };
            return Err(Error::new(ErrorKind::Reference(error)).at(node));
        }
        current = view.next_in_subtree(document, node);
    }
    Ok(())
}

fn deserialize_document<'de, 'ctx, T>(
    view: TreeView<'de>,
    options: ReadOptions,
    scratch: Option<&'ctx RefCell<&'ctx mut Scratch<'de>>>,
) -> Result<T, Error>
where
    T: Deserialize<'de>,
{
    check_nodes(view, options)?;
    let document = one_document(view)?;
    validate_borrowed_document(view, document, options)?;
    T::deserialize(NodeDeserializer::new(view, document, options, scratch))
}

/// Deserialize one owned value from UTF-8 YAML.
#[cfg(feature = "alloc")]
pub fn from_str<T>(input: &str) -> Result<T, Error>
where
    T: DeserializeOwned,
{
    from_str_with(input, ReadOptions::default())
}

/// Deserialize one owned value from UTF-8 YAML with explicit options.
#[cfg(feature = "alloc")]
pub fn from_str_with<T>(input: &str, options: ReadOptions) -> Result<T, Error>
where
    T: DeserializeOwned,
{
    from_slice_with(input.as_bytes(), options)
}

/// Deserialize one owned value from YAML bytes.
#[cfg(feature = "alloc")]
pub fn from_slice<T>(input: &[u8]) -> Result<T, Error>
where
    T: DeserializeOwned,
{
    from_slice_with(input, ReadOptions::default())
}

/// Deserialize one owned value from YAML bytes with explicit options.
#[cfg(feature = "alloc")]
pub fn from_slice_with<T>(input: &[u8], options: ReadOptions) -> Result<T, Error>
where
    T: DeserializeOwned,
{
    if input.len() > options.limits.max_input_size {
        return Err(Error::new(ErrorKind::InputLimitExceeded {
            limit: options.limits.max_input_size,
        }));
    }
    let mut tree = ryml::parse::parse_tree(input)?;
    check_nodes(TreeView::tree(&tree), options)?;
    stream::resolve_owned_single(&mut tree, options)?;
    deserialize_document(TreeView::tree(&tree), options, None)
}

/// Deserialize a borrowing value from a single document in an existing tree.
///
/// The tree must already have had aliases resolved. Remaining aliases are
/// rejected when reached; this function never mutates or resolves the tree.
#[cfg(feature = "alloc")]
pub fn from_tree<'de, T>(tree: &'de Tree) -> Result<T, Error>
where
    T: Deserialize<'de>,
{
    from_tree_with(tree, ReadOptions::default())
}

/// Deserialize from an existing tree with explicit options.
#[cfg(feature = "alloc")]
pub fn from_tree_with<'de, T>(tree: &'de Tree, options: ReadOptions) -> Result<T, Error>
where
    T: Deserialize<'de>,
{
    deserialize_document(TreeView::tree(tree), options, None)
}

/// Deserialize from a tree, allocating decoded binary values from scratch.
#[cfg(feature = "alloc")]
pub fn from_tree_with_scratch<'de, T>(
    tree: &'de Tree,
    scratch: &mut Scratch<'de>,
) -> Result<T, Error>
where
    T: Deserialize<'de>,
{
    from_tree_with_scratch_and_options(tree, scratch, ReadOptions::default())
}

/// Deserialize from a tree with caller-provided scratch and explicit options.
#[cfg(feature = "alloc")]
pub fn from_tree_with_scratch_and_options<'de, T>(
    tree: &'de Tree,
    scratch: &mut Scratch<'de>,
    options: ReadOptions,
) -> Result<T, Error>
where
    T: Deserialize<'de>,
{
    let scratch = RefCell::new(scratch);
    deserialize_document(TreeView::tree(tree), options, Some(&scratch))
}

/// Deserialize a borrowing value from a fixed tree and its parse source.
pub fn from_fixed_tree<'de, T>(
    tree: &'de ryml::FixedTree<'de>,
    source: &'de [u8],
) -> Result<T, Error>
where
    T: Deserialize<'de>,
{
    from_fixed_tree_with(tree, source, ReadOptions::default())
}

/// Deserialize from a fixed tree with explicit options.
pub fn from_fixed_tree_with<'de, T>(
    tree: &'de ryml::FixedTree<'de>,
    source: &'de [u8],
    options: ReadOptions,
) -> Result<T, Error>
where
    T: Deserialize<'de>,
{
    deserialize_document(TreeView::fixed(tree, source), options, None)
}

/// Deserialize from a fixed tree using caller-provided binary scratch.
pub fn from_fixed_tree_with_scratch<'de, T>(
    tree: &'de ryml::FixedTree<'de>,
    source: &'de [u8],
    scratch: &mut Scratch<'de>,
) -> Result<T, Error>
where
    T: Deserialize<'de>,
{
    from_fixed_tree_with_scratch_and_options(tree, source, scratch, ReadOptions::default())
}

/// Deserialize from a fixed tree with scratch and explicit options.
pub fn from_fixed_tree_with_scratch_and_options<'de, T>(
    tree: &'de ryml::FixedTree<'de>,
    source: &'de [u8],
    scratch: &mut Scratch<'de>,
    options: ReadOptions,
) -> Result<T, Error>
where
    T: Deserialize<'de>,
{
    let scratch = RefCell::new(scratch);
    deserialize_document(TreeView::fixed(tree, source), options, Some(&scratch))
}

/// Read and deserialize one owned YAML document.
#[cfg(feature = "std")]
pub fn from_reader<R, T>(mut reader: R) -> Result<T, Error>
where
    R: Read,
    T: DeserializeOwned,
{
    from_reader_with(&mut reader, ReadOptions::default())
}

/// Read and deserialize one owned YAML document with explicit options.
#[cfg(feature = "std")]
pub fn from_reader_with<R, T>(mut reader: R, options: ReadOptions) -> Result<T, Error>
where
    R: Read,
    T: DeserializeOwned,
{
    from_reader_with_options_and_limit(&mut reader, options, options.limits.max_input_size)
}

/// Read and deserialize one document with an explicit byte limit.
#[cfg(feature = "std")]
pub fn from_reader_with_limit<R, T>(reader: R, limit: usize) -> Result<T, Error>
where
    R: Read,
    T: DeserializeOwned,
{
    let options = ReadOptions {
        limits: crate::options::ReadLimits {
            max_input_size: limit,
            ..ReadOptions::default().limits
        },
        ..ReadOptions::default()
    };
    from_reader_with(reader, options)
}

/// Read one document with explicit options and an independent byte limit.
#[cfg(feature = "std")]
pub fn from_reader_with_options_and_limit<R, T>(
    mut reader: R,
    options: ReadOptions,
    limit: usize,
) -> Result<T, Error>
where
    R: Read,
    T: DeserializeOwned,
{
    let limit = core::cmp::min(limit, options.limits.max_input_size);
    let bytes = stream::read_limited(&mut reader, limit)?;
    from_slice_with(&bytes, options)
}

/// Open and deserialize one owned YAML document.
#[cfg(feature = "std")]
pub fn from_file<P, T>(path: P) -> Result<T, Error>
where
    P: AsRef<Path>,
    T: DeserializeOwned,
{
    from_file_with(path, ReadOptions::default())
}

/// Open and deserialize one owned YAML document with explicit options.
#[cfg(feature = "std")]
pub fn from_file_with<P, T>(path: P, options: ReadOptions) -> Result<T, Error>
where
    P: AsRef<Path>,
    T: DeserializeOwned,
{
    let file = std::fs::File::open(path).map_err(Error::from)?;
    from_reader_with(file, options)
}
