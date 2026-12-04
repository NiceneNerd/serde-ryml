//! The Serde `Serializer` that writes directly into an `ryml` tree.

use core::cell::Cell;
use core::fmt::{self, Arguments, Write as _};

use ryml::{CapacityError, NodeId, NodeType, Resource};
use serde::ser::Error as _;
use serde::ser::{
    Serialize, SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant, SerializeTuple,
    SerializeTupleStruct, SerializeTupleVariant, Serializer,
};

use crate::binary;
use crate::error::{Error, ErrorKind, Unsupported};
use crate::options::{EnumOutput, Profile, WriteOptions};
use crate::schema;
use crate::scratch::Scratch;
use crate::with::{SINGLETON_MAP, SINGLETON_MAP_RECURSIVE, YAML_TAG, YAML_TAG_RECURSIVE};

use super::TreeBuild;

#[cfg(feature = "alloc")]
use alloc::{format, string::String, vec};

/// Which half of a mapping member a scalar serializer is writing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Key,
    Value,
}

/// The presentation requested for a scalar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScalarStyle {
    Auto,
    Plain,
    SingleQuoted,
    Literal,
}

/// A fixed-size `core::fmt::Write` destination for numeric scalar spellings.
struct StackWriter {
    bytes: [u8; 64],
    len: usize,
}

impl StackWriter {
    const fn new() -> Self {
        Self {
            bytes: [0; 64],
            len: 0,
        }
    }

    fn bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl fmt::Write for StackWriter {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        let bytes = value.as_bytes();
        if self.len + bytes.len() > self.bytes.len() {
            return Err(fmt::Error);
        }
        self.bytes[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
        Ok(())
    }
}

/// A fixed-size `core::fmt::Write` destination backed by caller scratch.
struct ScratchWriter<'a> {
    bytes: &'a mut [u8],
    len: usize,
    required: usize,
}

impl ScratchWriter<'_> {
    fn bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl fmt::Write for ScratchWriter<'_> {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        let bytes = value.as_bytes();
        if self.len + bytes.len() > self.bytes.len() {
            self.required = self.required.max(self.len + bytes.len());
            return Err(fmt::Error);
        }
        self.bytes[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
        Ok(())
    }
}

/// A fixed-size `core::fmt::Write` destination that emits the YAML 1.2
/// double-quoted form of a string, escaping non-printable characters itself
/// (`ryml`'s emitter only escapes `"`, `\\`, newline, carriage return and
/// backspace, so control bytes need this crate's own escaping).
struct DquoteWriter<'a> {
    bytes: &'a mut [u8],
    len: usize,
    required: usize,
}

impl DquoteWriter<'_> {
    fn new(bytes: &mut [u8]) -> DquoteWriter<'_> {
        DquoteWriter {
            bytes,
            len: 0,
            required: 0,
        }
    }

    fn bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    fn put(&mut self, bytes: &[u8]) -> fmt::Result {
        if self.len + bytes.len() > self.bytes.len() {
            self.required = self.required.max(self.len + bytes.len());
            return Err(fmt::Error);
        }
        self.bytes[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
        Ok(())
    }
}

impl fmt::Write for DquoteWriter<'_> {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        for c in value.chars() {
            self.write_char(c)?;
        }
        Ok(())
    }

    fn write_char(&mut self, c: char) -> fmt::Result {
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        match c {
            '"' => self.put(b"\\\""),
            '\\' => self.put(b"\\\\"),
            '\0' => self.put(b"\\0"),
            '\u{7}' => self.put(b"\\a"),
            '\u{8}' => self.put(b"\\b"),
            '\t' => self.put(b"\\t"),
            '\n' => self.put(b"\\n"),
            '\u{b}' => self.put(b"\\v"),
            '\u{c}' => self.put(b"\\f"),
            '\r' => self.put(b"\\r"),
            '\u{1b}' => self.put(b"\\e"),
            '\u{7f}' => self.put(b"\\x7F"),
            '\u{85}' => self.put(b"\\N"),
            '\u{2028}' => self.put(b"\\L"),
            '\u{2029}' => self.put(b"\\P"),
            c if (c as u32) < 0x20 => {
                let byte = c as u8;
                self.put(b"\\x")?;
                self.put(&[HEX[usize::from(byte >> 4)], HEX[usize::from(byte & 0xf)]])
            }
            c => {
                let mut encoded = [0u8; 4];
                self.put(c.encode_utf8(&mut encoded).as_bytes())
            }
        }
    }
}

/// How a rendered string scalar should be written.
enum TextPlan {
    /// Emit the bytes with this style.
    Pass(ScalarStyle),
    /// Emit a self-escaped double-quoted scalar verbatim (plain pass-through).
    Escaped,
}

/// Whether `text` (already known to start with `!`) is a valid YAML local
/// tag suffix.
fn valid_tag_suffix(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('!') else {
        return false;
    };
    !rest.is_empty()
        && !rest
            .chars()
            .any(|c| c.is_control() || matches!(c, ' ' | '\t' | '\n' | ',' | '[' | ']' | '{' | '}'))
}

/// Bytes that can never start a plain scalar.
const PLAIN_FIRST_FORBIDDEN: &[u8] = b",[]{}#&*!|>'\"%@`";

/// Bytes that start a plain scalar unless they are followed by whitespace.
///
/// YAML treats `-`, `?` and `:` as indicators only in that case, so `-foo`
/// is a plain scalar while `- foo` is not.
const PLAIN_FIRST_CONDITIONAL: &[u8] = b"-?:";

/// Bytes that a plain scalar cannot contain inside a flow collection.
const FLOW_UNSAFE: &[u8] = b",[]{}";

/// Classify the common single-line ASCII case with one byte scan. Anything
/// unusual falls back to the full Unicode-aware checks below.
#[inline]
fn plan_ascii_text(value: &str, side: Side, profile: Profile) -> Option<ScalarStyle> {
    let bytes = value.as_bytes();

    // The first byte decides whether a plain scalar is allowed at all.
    let plain_first = match bytes.first() {
        None => false,
        Some(&first) if PLAIN_FIRST_FORBIDDEN.contains(&first) || first == b' ' => false,
        Some(&first) if PLAIN_FIRST_CONDITIONAL.contains(&first) => {
            // An indicator only counts when it stands alone or is followed by
            // whitespace; otherwise it is ordinary scalar content.
            !(bytes.len() == 1 || matches!(bytes.get(1), Some(b' ' | b'\t')))
        }
        Some(_) => true,
    };

    let mut plain_safe = plain_first
        && !bytes.starts_with(b"...")
        && !bytes.starts_with(b"---")
        && !matches!(bytes.last(), Some(b' ' | b'\t'));

    // A plain scalar inside a flow collection cannot contain these bytes, so
    // such scalars must leave the style choice to the emitter.
    let mut flow_safe = true;

    for (index, &byte) in bytes.iter().enumerate() {
        if !byte.is_ascii() || matches!(byte, b'\n' | b'\t') || schema::is_forbidden_control(byte) {
            return None;
        }
        if byte == b':' && (index + 1 == bytes.len() || bytes[index + 1] == b' ') {
            plain_safe = false;
        }
        if byte == b'#' && index > 0 && bytes[index - 1] == b' ' {
            plain_safe = false;
        }
        if FLOW_UNSAFE.contains(&byte) {
            flow_safe = false;
        }
    }

    if side == Side::Key && value == "<<" {
        plain_safe = false;
    }
    Some(
        if plain_safe && !schema::string_requires_quotes(value, profile) {
            // Claim the plain style so the emitter does not scan the scalar a
            // second time. Flow-unsafe scalars keep the emitter's own choice
            // so that a tree emitted in flow style stays valid.
            if flow_safe {
                ScalarStyle::Plain
            } else {
                ScalarStyle::Auto
            }
        } else {
            ScalarStyle::SingleQuoted
        },
    )
}

fn plan_text(value: &str, side: Side, profile: Profile, node: NodeId) -> Result<TextPlan, Error> {
    if let Some(style) = plan_ascii_text(value, side, profile) {
        return Ok(TextPlan::Pass(style));
    }
    if schema::needs_dquote_escape(value) {
        return Ok(TextPlan::Escaped);
    }
    if value.contains('\n') {
        if side == Side::Key {
            return Err(Error::new(ErrorKind::Unsupported(Unsupported::MultilineKey)).at(node));
        }
        // Literal blocks cannot reliably retain trailing whitespace through
        // ryml's emitter/parser pair. In particular, an indentation indicator
        // followed by a whitespace-only line loses that whitespace and can
        // affect later scalars. Double quotes preserve the exact text.
        if value
            .split('\n')
            .any(|line| line.ends_with(' ') || line.ends_with('\t'))
        {
            return Ok(TextPlan::Escaped);
        }
        return Ok(TextPlan::Pass(ScalarStyle::Literal));
    }
    if schema::string_requires_quotes(value, profile)
        || !schema::plain_safe(value)
        || (side == Side::Key && value == "<<")
    {
        return Ok(TextPlan::Pass(ScalarStyle::SingleQuoted));
    }
    Ok(TextPlan::Pass(ScalarStyle::Auto))
}

fn node_style(side: Side, style: ScalarStyle) -> NodeType {
    match (side, style) {
        (Side::Key, ScalarStyle::Auto) | (Side::Value, ScalarStyle::Auto) => NodeType::NOTYPE,
        (Side::Key, ScalarStyle::Plain) => NodeType::KEY_PLAIN,
        (Side::Value, ScalarStyle::Plain) => NodeType::VAL_PLAIN,
        (Side::Key, ScalarStyle::SingleQuoted) => NodeType::KEY_SQUO,
        (Side::Value, ScalarStyle::SingleQuoted) => NodeType::VAL_SQUO,
        (Side::Key, ScalarStyle::Literal) => NodeType::KEY_LITERAL,
        (Side::Value, ScalarStyle::Literal) => NodeType::VAL_LITERAL,
    }
}

fn write_scalar<T: TreeBuild>(
    tree: &mut T,
    node: NodeId,
    side: Side,
    bytes: &[u8],
    style: ScalarStyle,
    fresh: bool,
) -> Result<NodeId, Error> {
    match side {
        Side::Key => tree.set_key(node, bytes).map_err(Error::from)?,
        Side::Value => tree.set_val(node, bytes, fresh).map_err(Error::from)?,
    }
    let style = node_style(side, style);
    if !fresh || style != NodeType::NOTYPE {
        match side {
            Side::Key => tree.set_key_style(node, style),
            Side::Value => tree.set_val_style(node, style),
        }
    }
    Ok(node)
}

fn write_tag<T: TreeBuild>(
    tree: &mut T,
    node: NodeId,
    side: Side,
    tag: &[u8],
) -> Result<(), Error> {
    match side {
        Side::Key => tree.set_key_tag(node, tag).map_err(Error::from),
        Side::Value => tree.set_val_tag(node, tag).map_err(Error::from),
    }
}

fn capacity(required: usize) -> Error {
    Error::new(ErrorKind::Capacity(CapacityError {
        resource: Resource::Scratch,
        required: Some(required),
    }))
}

/// A serializer for one tree node.
struct NodeSerializer<'a, 'buf, T> {
    tree: &'a mut T,
    scratch: Option<&'a mut Scratch<'buf>>,
    node: NodeId,
    side: Side,
    options: WriteOptions,
    enum_output: EnumOutput,
    next_enum: Option<EnumOutput>,
    depth: u32,
    /// Set on a map-key child of a deferred single-entry map so that
    /// `collect_str` can recognize a `serde_yaml`-style tag key.
    key_tag_probe: bool,
    /// Set when that probe actually recognizes a tag.
    tag_probe_hit: Option<&'a Cell<bool>>,
    /// The side on which a recognized tag belongs on the parent slot.
    parent_side: Side,
    /// Whether this node was freshly appended rather than replaced.
    fresh: bool,
}

impl<'a, 'buf, T: TreeBuild> NodeSerializer<'a, 'buf, T> {
    fn new(
        tree: &'a mut T,
        node: NodeId,
        scratch: Option<&'a mut Scratch<'buf>>,
        options: WriteOptions,
    ) -> Self {
        Self {
            tree,
            scratch,
            node,
            side: Side::Value,
            options,
            enum_output: options.enums,
            next_enum: None,
            depth: 0,
            key_tag_probe: false,
            tag_probe_hit: None,
            parent_side: Side::Value,
            fresh: false,
        }
    }

    fn at(&mut self, node: NodeId, side: Side, fresh: bool) -> NodeSerializer<'_, 'buf, T> {
        NodeSerializer {
            tree: &mut *self.tree,
            scratch: self.scratch.as_deref_mut(),
            node,
            side,
            options: self.options,
            enum_output: self.enum_output,
            next_enum: None,
            depth: self.depth + 1,
            key_tag_probe: false,
            tag_probe_hit: None,
            parent_side: self.side,
            fresh,
        }
    }

    fn into_node(mut self, node: NodeId, side: Side) -> Self {
        self.node = node;
        self.side = side;
        self.next_enum = None;
        self.key_tag_probe = false;
        self.tag_probe_hit = None;
        self.fresh = true;
        self
    }

    fn child(&mut self, side: Side) -> Result<NodeSerializer<'_, 'buf, T>, Error> {
        let node = self.tree.append_child(self.node).map_err(Error::from)?;
        Ok(self.at(node, side, true))
    }

    fn set_scalar(&mut self, bytes: &[u8], style: ScalarStyle) -> Result<NodeId, Error> {
        write_scalar(self.tree, self.node, self.side, bytes, style, self.fresh)
            .map_err(|error| error.at(self.node))
    }

    fn set_string(&mut self, value: &str) -> Result<NodeId, Error> {
        match plan_text(value, self.side, self.options.profile, self.node)? {
            TextPlan::Pass(style) => self.set_scalar(value.as_bytes(), style),
            TextPlan::Escaped => self.set_escaped_str(value),
        }
    }

    /// Write a string containing non-printable bytes as a self-escaped
    /// double-quoted scalar. The escaped text (quotes included) is stored
    /// with plain style so `ryml` emits it verbatim; its own double-quote
    /// escaping only covers `"`, `\\`, newline, carriage return and
    /// backspace, not the remaining control bytes.
    fn set_escaped_str(&mut self, value: &str) -> Result<NodeId, Error> {
        #[cfg(feature = "alloc")]
        if self.scratch.is_none() {
            let mut text = String::with_capacity(value.len() + 2);
            schema::write_dquote(&mut text, value)
                .map_err(|_| Error::custom("double-quote escaping failed"))?;
            return self.set_scalar(text.as_bytes(), ScalarStyle::Plain);
        }
        let node = self.node;
        let side = self.side;
        let fresh = self.fresh;
        let tree = &mut *self.tree;
        let Some(scratch) = self.scratch.as_deref_mut() else {
            return Err(Error::custom(
                "double-quoted string escaping requires allocation or caller scratch",
            )
            .at(node));
        };
        let used_before = scratch.used();
        scratch.with_temporary(|buffer| {
            let mut writer = DquoteWriter::new(buffer);
            writer
                .put(b"\"")
                .map_err(|_| capacity(used_before + writer.required.max(1)).at(node))?;
            writer
                .write_str(value)
                .map_err(|_| capacity(used_before + writer.required.max(1)).at(node))?;
            writer
                .put(b"\"")
                .map_err(|_| capacity(used_before + writer.required.max(1)).at(node))?;
            write_scalar(tree, node, side, writer.bytes(), ScalarStyle::Plain, fresh)?;
            Ok((writer.len, node))
        })
    }

    fn number(mut self, value: Arguments<'_>) -> Result<NodeId, Error> {
        let mut writer = StackWriter::new();
        writer
            .write_fmt(value)
            .map_err(|_| Error::custom("numeric scalar formatting failed"))?;
        self.set_scalar(writer.bytes(), ScalarStyle::Plain)
    }

    fn finite_float(
        mut self,
        value: Arguments<'_>,
        append_point_zero: bool,
    ) -> Result<NodeId, Error> {
        let mut writer = StackWriter::new();
        writer
            .write_fmt(value)
            .map_err(|_| Error::custom("floating-point scalar formatting failed"))?;
        if append_point_zero
            && !writer
                .bytes()
                .iter()
                .any(|byte| matches!(byte, b'.' | b'e' | b'E'))
        {
            writer
                .write_str(".0")
                .map_err(|_| Error::custom("floating-point scalar formatting failed"))?;
        }
        self.set_scalar(writer.bytes(), ScalarStyle::Plain)
    }

    /// If this node is a probeable single-entry-map key rendered through
    /// `collect_str` and the text is a YAML local tag (`!name`), record it as
    /// a tag on the parent slot instead of a key — mirroring how
    /// `serde_yaml` 0.9 serializes `Value::Tagged`. Returns true when handled.
    #[cfg(feature = "alloc")]
    fn probe_tag_key(&mut self, text: &str) -> Result<bool, Error> {
        if !self.key_tag_probe || self.side != Side::Key || !valid_tag_suffix(text) {
            return Ok(false);
        }
        if let Some(parent) = self.tree.parent(self.node) {
            write_tag(self.tree, parent, self.parent_side, text.as_bytes())
                .map_err(|error| error.at(parent))?;
        }
        if let Some(hit) = self.tag_probe_hit {
            hit.set(true);
        }
        write_tag(self.tree, self.node, Side::Key, text.as_bytes())
            .map_err(|error| error.at(self.node))?;
        Ok(true)
    }

    fn collect_display(mut self, value: &dyn fmt::Display) -> Result<NodeId, Error> {
        #[cfg(feature = "alloc")]
        if self.scratch.is_none() {
            let text = format!("{value}");
            if self.probe_tag_key(&text)? {
                return Ok(self.node);
            }
            return self.set_string(&text);
        }

        let Some(scratch) = self.scratch.as_deref_mut() else {
            return Err(Error::custom(
                "collect_str requires allocation or caller scratch",
            ));
        };
        let node = self.node;
        let side = self.side;
        let fresh = self.fresh;
        let probe = self.key_tag_probe;
        let profile = self.options.profile;
        let parent_side = self.parent_side;
        let tag_probe_hit = self.tag_probe_hit;
        let tree = &mut *self.tree;
        let used_before = scratch.used();
        // First pass: render to inspect the text and choose a plan.
        // (`format_args!` cannot be bound to a variable on the MSRV.)
        let (plan, tag_key) = scratch.with_temporary(|buffer| {
            let mut writer = ScratchWriter {
                bytes: buffer,
                len: 0,
                required: 0,
            };
            if writer.write_fmt(format_args!("{value}")).is_err() {
                return Err(capacity(used_before + writer.required.max(1)).at(node));
            }
            let text = core::str::from_utf8(writer.bytes())
                .map_err(|_| Error::new(ErrorKind::InvalidUtf8).at(node))?;
            Ok((
                0,
                (
                    plan_text(text, side, profile, node)?,
                    probe && valid_tag_suffix(text),
                ),
            ))
        })?;
        if tag_key {
            return scratch.with_temporary(|buffer| {
                let mut writer = ScratchWriter {
                    bytes: buffer,
                    len: 0,
                    required: 0,
                };
                if writer.write_fmt(format_args!("{value}")).is_err() {
                    return Err(capacity(used_before + writer.required.max(1)).at(node));
                }
                let text = core::str::from_utf8(writer.bytes())
                    .map_err(|_| Error::new(ErrorKind::InvalidUtf8).at(node))?;
                if let Some(parent) = tree.parent(node) {
                    write_tag(tree, parent, parent_side, text.as_bytes())
                        .map_err(|error| error.at(parent))?;
                }
                if let Some(hit) = tag_probe_hit {
                    hit.set(true);
                }
                write_tag(tree, node, Side::Key, text.as_bytes())
                    .map_err(|error| error.at(node))?;
                Ok((0, node))
            });
        }
        scratch.with_temporary(|buffer| match plan {
            TextPlan::Pass(style) => {
                let mut writer = ScratchWriter {
                    bytes: buffer,
                    len: 0,
                    required: 0,
                };
                if writer.write_fmt(format_args!("{value}")).is_err() {
                    return Err(capacity(used_before + writer.required.max(1)).at(node));
                }
                write_scalar(tree, node, side, writer.bytes(), style, fresh)?;
                Ok((writer.len, node))
            }
            TextPlan::Escaped => {
                let mut writer = DquoteWriter::new(buffer);
                writer
                    .put(b"\"")
                    .map_err(|_| capacity(used_before + writer.required.max(1)).at(node))?;
                if writer.write_fmt(format_args!("{value}")).is_err() {
                    return Err(capacity(used_before + writer.required.max(1)).at(node));
                }
                writer
                    .put(b"\"")
                    .map_err(|_| capacity(used_before + writer.required.max(1)).at(node))?;
                write_scalar(tree, node, side, writer.bytes(), ScalarStyle::Plain, fresh)?;
                Ok((writer.len, node))
            }
        })
    }

    fn bytes(mut self, value: &[u8]) -> Result<NodeId, Error> {
        if self.options.profile == Profile::SerdeYaml {
            return Err(Error::custom(
                "the SerdeYaml profile does not support native Serde byte hooks",
            )
            .at(self.node));
        }

        #[cfg(feature = "alloc")]
        if self.scratch.is_none() {
            let required = binary::encoded_len(value.len());
            let mut encoded = vec![0u8; required];
            let encoded = binary::encode(value, &mut encoded).map_err(Error::from)?;
            let node = self.set_scalar(encoded, ScalarStyle::Plain)?;
            write_tag(self.tree, node, self.side, b"!!binary")?;
            return Ok(node);
        }

        let Some(scratch) = self.scratch.as_deref_mut() else {
            return Err(
                Error::custom("serialize_bytes requires allocation or caller scratch")
                    .at(self.node),
            );
        };
        let node = self.node;
        let side = self.side;
        let fresh = self.fresh;
        let tree = &mut *self.tree;
        let used_before = scratch.used();
        scratch.with_temporary(|buffer| {
            let required = binary::encoded_len(value.len());
            if buffer.len() < required {
                return Err(capacity(used_before + required).at(node));
            }
            let encoded = binary::encode(value, &mut buffer[..required]).map_err(Error::from)?;
            write_scalar(tree, node, side, encoded, ScalarStyle::Plain, fresh)?;
            write_tag(tree, node, side, b"!!binary")?;
            Ok((required, node))
        })
    }

    fn check_depth(&self) -> Result<(), Error> {
        if self.depth >= self.options.max_depth {
            return Err(Error::new(ErrorKind::DepthLimitExceeded {
                limit: self.options.max_depth as usize,
            })
            .at(self.node));
        }
        Ok(())
    }

    fn begin_container(&mut self, map: bool, allow_key_map: bool) -> Result<(), Error> {
        if self.side == Side::Key && !(map && allow_key_map) {
            return Err(
                Error::new(ErrorKind::Unsupported(Unsupported::ContainerKey)).at(self.node),
            );
        }
        self.check_depth()?;
        self.tree.remove_children(self.node);
        if map {
            self.tree.to_map(self.node);
        } else {
            self.tree.to_seq(self.node);
        }
        Ok(())
    }

    fn enum_output(&mut self) -> EnumOutput {
        self.next_enum.take().unwrap_or(self.enum_output)
    }

    fn variant_payload(mut self, variant: &'static str) -> Result<Self, Error> {
        if self.side == Side::Key {
            return Err(
                Error::new(ErrorKind::Unsupported(Unsupported::ContainerKey)).at(self.node),
            );
        }
        match self.enum_output() {
            EnumOutput::Map => {
                self.begin_container(true, false)?;
                let payload = self.tree.append_child(self.node).map_err(Error::from)?;
                {
                    let mut key = self.at(payload, Side::Key, true);
                    key.set_string(variant)?;
                }
                Ok(self.into_node(payload, Side::Value))
            }
            EnumOutput::YamlTag => {
                if variant.is_empty()
                    || variant.chars().any(|c| {
                        c.is_control()
                            || matches!(c, ' ' | '\t' | '\n' | ',' | '[' | ']' | '{' | '}')
                    })
                {
                    return Err(
                        Error::custom("enum variant is not a valid YAML local tag").at(self.node)
                    );
                }
                write_tag(self.tree, self.node, Side::Value, variant.as_bytes())
                    .map_err(|error| error.at(self.node))?;
                Ok(self)
            }
        }
    }
}

/// A serializer for the children of a sequence, tuple, map, struct, or enum payload.
struct ContainerSerializer<'a, 'buf, T> {
    serializer: NodeSerializer<'a, 'buf, T>,
    pending_key: Option<NodeId>,
    /// A map declared with exactly one entry may be a `serde_yaml`
    /// `TaggedValue` in disguise; probe its key for a tag.
    deferred: bool,
    /// The key node of a detected tag entry, removed when the map ends.
    tagged_key: Option<NodeId>,
    /// Whether this map's immediate key probe recognized a tag.
    probe_hit: Cell<bool>,
    /// Whether a detected tag received its payload.
    tagged_payload: bool,
}

impl<'a, 'buf, T: TreeBuild> ContainerSerializer<'a, 'buf, T> {
    fn new(serializer: NodeSerializer<'a, 'buf, T>, deferred: bool) -> Self {
        Self {
            serializer,
            pending_key: None,
            deferred,
            tagged_key: None,
            probe_hit: Cell::new(false),
            tagged_payload: false,
        }
    }

    fn missing_value(&self) -> Error {
        Error::custom("map key serialized without a value").at(self.serializer.node)
    }
}

impl<T: TreeBuild> SerializeSeq for ContainerSerializer<'_, '_, T> {
    type Ok = NodeId;
    type Error = Error;

    fn serialize_element<V: Serialize + ?Sized>(&mut self, value: &V) -> Result<(), Error> {
        let child = self.serializer.child(Side::Value)?;
        value.serialize(child)?;
        Ok(())
    }

    fn end(self) -> Result<NodeId, Error> {
        Ok(self.serializer.node)
    }
}

impl<T: TreeBuild> SerializeTuple for ContainerSerializer<'_, '_, T> {
    type Ok = NodeId;
    type Error = Error;

    fn serialize_element<V: Serialize + ?Sized>(&mut self, value: &V) -> Result<(), Error> {
        SerializeSeq::serialize_element(self, value)
    }

    fn end(self) -> Result<NodeId, Error> {
        SerializeSeq::end(self)
    }
}

impl<T: TreeBuild> SerializeTupleStruct for ContainerSerializer<'_, '_, T> {
    type Ok = NodeId;
    type Error = Error;

    fn serialize_field<V: Serialize + ?Sized>(&mut self, value: &V) -> Result<(), Error> {
        SerializeSeq::serialize_element(self, value)
    }

    fn end(self) -> Result<NodeId, Error> {
        SerializeSeq::end(self)
    }
}

impl<T: TreeBuild> SerializeMap for ContainerSerializer<'_, '_, T> {
    type Ok = NodeId;
    type Error = Error;

    fn serialize_key<K: Serialize + ?Sized>(&mut self, key: &K) -> Result<(), Error> {
        if self.pending_key.is_some() {
            return Err(
                Error::custom("map value serialized without a key").at(self.serializer.node)
            );
        }
        let child = self.serializer.child(Side::Key)?;
        let node = child.node;
        let mut child = child;
        child.key_tag_probe = self.deferred;
        child.tag_probe_hit = Some(&self.probe_hit);
        self.probe_hit.set(false);
        key.serialize(child)?;
        if self.deferred && self.probe_hit.get() {
            self.tagged_key = Some(node);
        }
        self.pending_key = Some(node);
        Ok(())
    }

    fn serialize_value<V: Serialize + ?Sized>(&mut self, value: &V) -> Result<(), Error> {
        let Some(node) = self.pending_key.take() else {
            return Err(self.missing_value());
        };
        if let Some(key) = self.tagged_key.take() {
            // Tagged value: the tag sits on the container slot itself.
            // Remove the marker key first — writing the payload may change
            // the slot's type, which would detach its children.
            self.serializer.tree.remove_node(key);
            let slot = self.serializer.node;
            let side = self.serializer.side;
            value.serialize(self.serializer.at(slot, side, false))?;
            self.tagged_payload = true;
        } else {
            let child = self.serializer.at(node, Side::Value, true);
            value.serialize(child)?;
        }
        Ok(())
    }

    fn end(self) -> Result<NodeId, Error> {
        if self.pending_key.is_some() {
            return Err(self.missing_value());
        }
        if self.serializer.side == Side::Key && !self.tagged_payload {
            return Err(
                Error::new(ErrorKind::Unsupported(Unsupported::ContainerKey))
                    .at(self.serializer.node),
            );
        }
        Ok(self.serializer.node)
    }
}

impl<T: TreeBuild> SerializeStruct for ContainerSerializer<'_, '_, T> {
    type Ok = NodeId;
    type Error = Error;

    fn serialize_field<V: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &V,
    ) -> Result<(), Error> {
        let mut child = self.serializer.child(Side::Key)?;
        let node = child.node;
        child.set_string(key)?;
        let child = self.serializer.at(node, Side::Value, true);
        value.serialize(child)?;
        Ok(())
    }

    fn end(self) -> Result<NodeId, Error> {
        Ok(self.serializer.node)
    }
}

impl<T: TreeBuild> SerializeTupleVariant for ContainerSerializer<'_, '_, T> {
    type Ok = NodeId;
    type Error = Error;

    fn serialize_field<V: Serialize + ?Sized>(&mut self, value: &V) -> Result<(), Error> {
        SerializeSeq::serialize_element(self, value)
    }

    fn end(self) -> Result<NodeId, Error> {
        SerializeSeq::end(self)
    }
}

impl<T: TreeBuild> SerializeStructVariant for ContainerSerializer<'_, '_, T> {
    type Ok = NodeId;
    type Error = Error;

    fn serialize_field<V: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &V,
    ) -> Result<(), Error> {
        SerializeStruct::serialize_field(self, key, value)
    }

    fn end(self) -> Result<NodeId, Error> {
        SerializeStruct::end(self)
    }
}

macro_rules! integer {
    ($method:ident, $ty:ty) => {
        fn $method(self, value: $ty) -> Result<NodeId, Error> {
            self.number(format_args!("{value}"))
        }
    };
}

impl<'a, 'buf, T: TreeBuild> Serializer for NodeSerializer<'a, 'buf, T> {
    type Ok = NodeId;
    type Error = Error;
    type SerializeSeq = ContainerSerializer<'a, 'buf, T>;
    type SerializeTuple = ContainerSerializer<'a, 'buf, T>;
    type SerializeTupleStruct = ContainerSerializer<'a, 'buf, T>;
    type SerializeMap = ContainerSerializer<'a, 'buf, T>;
    type SerializeStruct = ContainerSerializer<'a, 'buf, T>;
    type SerializeTupleVariant = ContainerSerializer<'a, 'buf, T>;
    type SerializeStructVariant = ContainerSerializer<'a, 'buf, T>;

    fn serialize_bool(mut self, value: bool) -> Result<NodeId, Error> {
        self.set_scalar(if value { b"true" } else { b"false" }, ScalarStyle::Plain)
    }

    integer!(serialize_i8, i8);
    integer!(serialize_i16, i16);
    integer!(serialize_i32, i32);
    integer!(serialize_i64, i64);
    integer!(serialize_i128, i128);
    integer!(serialize_u8, u8);
    integer!(serialize_u16, u16);
    integer!(serialize_u32, u32);
    integer!(serialize_u64, u64);
    integer!(serialize_u128, u128);

    fn serialize_f32(mut self, value: f32) -> Result<NodeId, Error> {
        if value.is_nan() {
            self.set_scalar(b".nan", ScalarStyle::Plain)
        } else if value == f32::INFINITY {
            self.set_scalar(b".inf", ScalarStyle::Plain)
        } else if value == f32::NEG_INFINITY {
            self.set_scalar(b"-.inf", ScalarStyle::Plain)
        } else {
            self.finite_float(format_args!("{value}"), true)
        }
    }

    fn serialize_f64(mut self, value: f64) -> Result<NodeId, Error> {
        if value.is_nan() {
            self.set_scalar(b".nan", ScalarStyle::Plain)
        } else if value == f64::INFINITY {
            self.set_scalar(b".inf", ScalarStyle::Plain)
        } else if value == f64::NEG_INFINITY {
            self.set_scalar(b"-.inf", ScalarStyle::Plain)
        } else {
            self.finite_float(format_args!("{value}"), true)
        }
    }

    fn serialize_char(mut self, value: char) -> Result<NodeId, Error> {
        let mut encoded = [0u8; 4];
        self.set_scalar(
            value.encode_utf8(&mut encoded).as_bytes(),
            ScalarStyle::SingleQuoted,
        )
    }

    fn serialize_str(mut self, value: &str) -> Result<NodeId, Error> {
        self.set_string(value)
    }

    fn serialize_bytes(self, value: &[u8]) -> Result<NodeId, Error> {
        self.bytes(value)
    }

    fn serialize_none(mut self) -> Result<NodeId, Error> {
        self.set_scalar(b"null", ScalarStyle::Plain)
    }

    fn serialize_some<V: Serialize + ?Sized>(self, value: &V) -> Result<NodeId, Error> {
        value.serialize(self)
    }

    fn serialize_unit(mut self) -> Result<NodeId, Error> {
        self.set_scalar(b"null", ScalarStyle::Plain)
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<NodeId, Error> {
        self.serialize_unit()
    }

    fn serialize_unit_variant(
        mut self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<NodeId, Error> {
        self.next_enum = None;
        self.set_string(variant)
    }

    fn serialize_newtype_struct<V: Serialize + ?Sized>(
        mut self,
        name: &'static str,
        value: &V,
    ) -> Result<NodeId, Error> {
        match name {
            YAML_TAG => self.next_enum = Some(EnumOutput::YamlTag),
            YAML_TAG_RECURSIVE => {
                self.enum_output = EnumOutput::YamlTag;
                self.next_enum = None;
            }
            SINGLETON_MAP => self.next_enum = Some(EnumOutput::Map),
            SINGLETON_MAP_RECURSIVE => {
                self.enum_output = EnumOutput::Map;
                self.next_enum = None;
            }
            _ => {}
        }
        value.serialize(self)
    }

    fn serialize_newtype_variant<V: Serialize + ?Sized>(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        value: &V,
    ) -> Result<NodeId, Error> {
        let payload = self.variant_payload(variant)?;
        value.serialize(payload)
    }

    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq, Error> {
        let mut serializer = self;
        serializer.begin_container(false, false)?;
        Ok(ContainerSerializer::new(serializer, false))
    }

    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple, Error> {
        self.serialize_seq(None)
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleStruct, Error> {
        self.serialize_seq(None)
    }

    fn serialize_map(self, len: Option<usize>) -> Result<Self::SerializeMap, Error> {
        let mut serializer = self;
        serializer.begin_container(true, len == Some(1))?;
        // A one-entry map may be a serde_yaml TaggedValue in disguise: probe
        // its key for a leading `!` rendered through `collect_str`.
        let deferred = len == Some(1);
        Ok(ContainerSerializer::new(serializer, deferred))
    }

    fn serialize_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStruct, Error> {
        self.serialize_map(None)
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant, Error> {
        let mut payload = self.variant_payload(variant)?;
        payload.begin_container(false, false)?;
        Ok(ContainerSerializer::new(payload, false))
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant, Error> {
        let mut payload = self.variant_payload(variant)?;
        payload.begin_container(true, false)?;
        Ok(ContainerSerializer::new(payload, false))
    }

    fn collect_str<V: fmt::Display + ?Sized>(self, value: &V) -> Result<NodeId, Error> {
        self.collect_display(&value)
    }
}

#[cfg(feature = "alloc")]
pub(super) fn serialize_owned<T, V>(
    tree: &mut T,
    node: NodeId,
    value: &V,
    options: WriteOptions,
) -> Result<NodeId, Error>
where
    T: TreeBuild,
    V: Serialize + ?Sized,
{
    let serializer = NodeSerializer::<T>::new(tree, node, None, options);
    value.serialize(serializer)
}

pub(super) fn serialize_fixed<T, V>(
    tree: &mut T,
    node: NodeId,
    value: &V,
    scratch: &mut Scratch<'_>,
    options: WriteOptions,
) -> Result<NodeId, Error>
where
    T: TreeBuild,
    V: Serialize + ?Sized,
{
    let serializer = NodeSerializer::new(tree, node, Some(scratch), options);
    value.serialize(serializer)
}
