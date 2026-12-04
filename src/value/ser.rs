//! Serialization into YAML text and dynamically typed values.

use core::fmt::Display;

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::string::ToString;
use alloc::vec::Vec;
use serde::Serialize;
use serde::ser::{
    SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant, SerializeTuple,
    SerializeTupleStruct, SerializeTupleVariant,
};

use super::tagged::valid_tag_text;
use super::{BorrowedValue, Mapping, Tag, TaggedValue, Value};
use crate::Error;

impl Serialize for Value {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            Value::Null => serializer.serialize_unit(),
            Value::Bool(value) => serializer.serialize_bool(*value),
            Value::Number(value) => value.serialize(serializer),
            Value::String(value) => serializer.serialize_str(value),
            Value::Sequence(value) => value.serialize(serializer),
            Value::Mapping(value) => value.serialize(serializer),
            Value::Tagged(value) => value.serialize(serializer),
        }
    }
}

impl Serialize for BorrowedValue<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            BorrowedValue::Null => serializer.serialize_unit(),
            BorrowedValue::Bool(value) => serializer.serialize_bool(*value),
            BorrowedValue::Number(value) => value.serialize(serializer),
            BorrowedValue::String(value) => serializer.serialize_str(value),
            BorrowedValue::Sequence(value) => value.serialize(serializer),
            BorrowedValue::Mapping(value) => value.serialize(serializer),
            BorrowedValue::Tagged(value) => value.serialize(serializer),
        }
    }
}

/// A serializer whose output is an owned [`Value`].
///
/// This backs [`crate::to_value`]. Enum variants use the same YAML local-tag
/// representation as `serde_yaml`.
pub struct Serializer;

impl serde::Serializer for Serializer {
    type Ok = Value;
    type Error = Error;

    type SerializeSeq = ArrayBuilder;
    type SerializeTuple = ArrayBuilder;
    type SerializeTupleStruct = ArrayBuilder;
    type SerializeTupleVariant = TupleVariantBuilder;
    type SerializeMap = MapBuilder;
    type SerializeStruct = MapBuilder;
    type SerializeStructVariant = StructVariantBuilder;

    fn serialize_bool(self, value: bool) -> Result<Value, Error> {
        Ok(Value::Bool(value))
    }

    fn serialize_i8(self, value: i8) -> Result<Value, Error> {
        self.serialize_i64(i64::from(value))
    }

    fn serialize_i16(self, value: i16) -> Result<Value, Error> {
        self.serialize_i64(i64::from(value))
    }

    fn serialize_i32(self, value: i32) -> Result<Value, Error> {
        self.serialize_i64(i64::from(value))
    }

    fn serialize_i64(self, value: i64) -> Result<Value, Error> {
        Ok(Value::Number(value.into()))
    }

    fn serialize_i128(self, value: i128) -> Result<Value, Error> {
        if let Ok(value) = u64::try_from(value) {
            self.serialize_u64(value)
        } else if let Ok(value) = i64::try_from(value) {
            self.serialize_i64(value)
        } else {
            Ok(Value::String(value.to_string()))
        }
    }

    fn serialize_u8(self, value: u8) -> Result<Value, Error> {
        self.serialize_u64(u64::from(value))
    }

    fn serialize_u16(self, value: u16) -> Result<Value, Error> {
        self.serialize_u64(u64::from(value))
    }

    fn serialize_u32(self, value: u32) -> Result<Value, Error> {
        self.serialize_u64(u64::from(value))
    }

    fn serialize_u64(self, value: u64) -> Result<Value, Error> {
        Ok(Value::Number(value.into()))
    }

    fn serialize_u128(self, value: u128) -> Result<Value, Error> {
        if let Ok(value) = u64::try_from(value) {
            self.serialize_u64(value)
        } else {
            Ok(Value::String(value.to_string()))
        }
    }

    fn serialize_f32(self, value: f32) -> Result<Value, Error> {
        Ok(Value::Number(value.into()))
    }

    fn serialize_f64(self, value: f64) -> Result<Value, Error> {
        Ok(Value::Number(value.into()))
    }

    fn serialize_char(self, value: char) -> Result<Value, Error> {
        Ok(Value::String(value.to_string()))
    }

    fn serialize_str(self, value: &str) -> Result<Value, Error> {
        Ok(Value::String(value.to_owned()))
    }

    fn serialize_bytes(self, value: &[u8]) -> Result<Value, Error> {
        Ok(Value::Sequence(
            value
                .iter()
                .map(|byte| Value::Number((*byte).into()))
                .collect(),
        ))
    }

    fn serialize_unit(self) -> Result<Value, Error> {
        Ok(Value::Null)
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<Value, Error> {
        self.serialize_unit()
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<Value, Error> {
        Ok(Value::String(variant.to_owned()))
    }

    fn serialize_newtype_struct<T>(self, _name: &'static str, value: &T) -> Result<Value, Error>
    where
        T: ?Sized + Serialize,
    {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T>(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<Value, Error>
    where
        T: ?Sized + Serialize,
    {
        if variant.is_empty() {
            return Err(serde::ser::Error::custom("empty YAML tag"));
        }
        Ok(Value::Tagged(Box::new(TaggedValue {
            tag: Tag::new(variant),
            value: value.serialize(Serializer)?,
        })))
    }

    fn serialize_none(self) -> Result<Value, Error> {
        self.serialize_unit()
    }

    fn serialize_some<T>(self, value: &T) -> Result<Value, Error>
    where
        T: ?Sized + Serialize,
    {
        value.serialize(self)
    }

    fn serialize_seq(self, len: Option<usize>) -> Result<ArrayBuilder, Error> {
        Ok(ArrayBuilder {
            sequence: Vec::with_capacity(len.unwrap_or(0)),
        })
    }

    fn serialize_tuple(self, len: usize) -> Result<ArrayBuilder, Error> {
        self.serialize_seq(Some(len))
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        len: usize,
    ) -> Result<ArrayBuilder, Error> {
        self.serialize_seq(Some(len))
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<TupleVariantBuilder, Error> {
        if variant.is_empty() {
            return Err(serde::ser::Error::custom("empty YAML tag"));
        }
        Ok(TupleVariantBuilder {
            tag: variant,
            sequence: Vec::with_capacity(len),
        })
    }

    fn serialize_map(self, len: Option<usize>) -> Result<MapBuilder, Error> {
        Ok(MapBuilder {
            mapping: Mapping::with_capacity(len.unwrap_or(0)),
            next_key: None,
            tagged: None,
            probe_tag: len == Some(1),
        })
    }

    fn serialize_struct(self, _name: &'static str, len: usize) -> Result<MapBuilder, Error> {
        Ok(MapBuilder {
            mapping: Mapping::with_capacity(len),
            next_key: None,
            tagged: None,
            probe_tag: false,
        })
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<StructVariantBuilder, Error> {
        if variant.is_empty() {
            return Err(serde::ser::Error::custom("empty YAML tag"));
        }
        Ok(StructVariantBuilder {
            tag: variant,
            mapping: Mapping::with_capacity(len),
        })
    }
}

/// Sequence builder used by [`Serializer`].
pub struct ArrayBuilder {
    sequence: Vec<Value>,
}

impl SerializeSeq for ArrayBuilder {
    type Ok = Value;
    type Error = Error;

    fn serialize_element<T>(&mut self, value: &T) -> Result<(), Error>
    where
        T: ?Sized + Serialize,
    {
        self.sequence.push(value.serialize(Serializer)?);
        Ok(())
    }

    fn end(self) -> Result<Value, Error> {
        Ok(Value::Sequence(self.sequence))
    }
}

impl SerializeTuple for ArrayBuilder {
    type Ok = Value;
    type Error = Error;

    fn serialize_element<T>(&mut self, value: &T) -> Result<(), Error>
    where
        T: ?Sized + Serialize,
    {
        SerializeSeq::serialize_element(self, value)
    }

    fn end(self) -> Result<Value, Error> {
        SerializeSeq::end(self)
    }
}

impl SerializeTupleStruct for ArrayBuilder {
    type Ok = Value;
    type Error = Error;

    fn serialize_field<T>(&mut self, value: &T) -> Result<(), Error>
    where
        T: ?Sized + Serialize,
    {
        SerializeSeq::serialize_element(self, value)
    }

    fn end(self) -> Result<Value, Error> {
        SerializeSeq::end(self)
    }
}

/// Tuple-variant builder used by [`Serializer`].
pub struct TupleVariantBuilder {
    tag: &'static str,
    sequence: Vec<Value>,
}

impl SerializeTupleVariant for TupleVariantBuilder {
    type Ok = Value;
    type Error = Error;

    fn serialize_field<T>(&mut self, value: &T) -> Result<(), Error>
    where
        T: ?Sized + Serialize,
    {
        self.sequence.push(value.serialize(Serializer)?);
        Ok(())
    }

    fn end(self) -> Result<Value, Error> {
        Ok(Value::Tagged(Box::new(TaggedValue {
            tag: Tag::new(self.tag),
            value: Value::Sequence(self.sequence),
        })))
    }
}

#[derive(Debug)]
enum Key {
    Value(Value),
    Tag(String),
}

impl Key {
    fn into_value(self) -> Value {
        match self {
            Key::Value(value) => value,
            Key::Tag(tag) => Value::String(tag),
        }
    }
}

/// Mapping builder used by [`Serializer`].
pub struct MapBuilder {
    mapping: Mapping,
    next_key: Option<Key>,
    tagged: Option<TaggedValue>,
    probe_tag: bool,
}

impl SerializeMap for MapBuilder {
    type Ok = Value;
    type Error = Error;

    fn serialize_key<T>(&mut self, value: &T) -> Result<(), Error>
    where
        T: ?Sized + Serialize,
    {
        if self.next_key.is_some() {
            return Err(serde::ser::Error::custom(
                "map key serialized without a value",
            ));
        }
        let probe = self.probe_tag;
        self.probe_tag = false;
        let key = if probe {
            value.serialize(KeySerializer)?
        } else {
            Key::Value(value.serialize(Serializer)?)
        };
        if let Some(tagged) = self.tagged.take() {
            self.mapping
                .insert(Value::String(tagged.tag.to_string()), tagged.value);
        }
        self.next_key = Some(key);
        Ok(())
    }

    fn serialize_value<T>(&mut self, value: &T) -> Result<(), Error>
    where
        T: ?Sized + Serialize,
    {
        let Some(key) = self.next_key.take() else {
            return Err(serde::ser::Error::custom(
                "map value serialized without a key",
            ));
        };
        let value = value.serialize(Serializer)?;
        match key {
            Key::Tag(tag) => {
                self.tagged = Some(TaggedValue {
                    tag: Tag::new(tag),
                    value,
                });
            }
            key => {
                self.mapping.insert(key.into_value(), value);
            }
        }
        Ok(())
    }

    fn end(self) -> Result<Value, Error> {
        if self.next_key.is_some() {
            return Err(serde::ser::Error::custom(
                "map key serialized without a value",
            ));
        }
        if let Some(tagged) = self.tagged {
            Ok(Value::Tagged(Box::new(tagged)))
        } else {
            Ok(Value::Mapping(self.mapping))
        }
    }
}

impl SerializeStruct for MapBuilder {
    type Ok = Value;
    type Error = Error;

    fn serialize_field<T>(&mut self, key: &'static str, value: &T) -> Result<(), Error>
    where
        T: ?Sized + Serialize,
    {
        self.mapping
            .insert(Value::String(key.to_owned()), value.serialize(Serializer)?);
        Ok(())
    }

    fn end(self) -> Result<Value, Error> {
        Ok(Value::Mapping(self.mapping))
    }
}

/// Struct-variant builder used by [`Serializer`].
pub struct StructVariantBuilder {
    tag: &'static str,
    mapping: Mapping,
}

impl SerializeStructVariant for StructVariantBuilder {
    type Ok = Value;
    type Error = Error;

    fn serialize_field<T>(&mut self, key: &'static str, value: &T) -> Result<(), Error>
    where
        T: ?Sized + Serialize,
    {
        self.mapping
            .insert(Value::String(key.to_owned()), value.serialize(Serializer)?);
        Ok(())
    }

    fn end(self) -> Result<Value, Error> {
        Ok(Value::Tagged(Box::new(TaggedValue {
            tag: Tag::new(self.tag),
            value: Value::Mapping(self.mapping),
        })))
    }
}

struct KeySerializer;

macro_rules! key_scalar {
    ($method:ident, $ty:ty) => {
        fn $method(self, value: $ty) -> Result<Key, Error> {
            Serializer.$method(value).map(Key::Value)
        }
    };
}

impl serde::Serializer for KeySerializer {
    type Ok = Key;
    type Error = Error;

    type SerializeSeq = KeyWrap<ArrayBuilder>;
    type SerializeTuple = KeyWrap<ArrayBuilder>;
    type SerializeTupleStruct = KeyWrap<ArrayBuilder>;
    type SerializeTupleVariant = KeyWrap<TupleVariantBuilder>;
    type SerializeMap = KeyWrap<MapBuilder>;
    type SerializeStruct = KeyWrap<MapBuilder>;
    type SerializeStructVariant = KeyWrap<StructVariantBuilder>;

    key_scalar!(serialize_bool, bool);
    key_scalar!(serialize_i8, i8);
    key_scalar!(serialize_i16, i16);
    key_scalar!(serialize_i32, i32);
    key_scalar!(serialize_i64, i64);
    key_scalar!(serialize_i128, i128);
    key_scalar!(serialize_u8, u8);
    key_scalar!(serialize_u16, u16);
    key_scalar!(serialize_u32, u32);
    key_scalar!(serialize_u64, u64);
    key_scalar!(serialize_u128, u128);
    key_scalar!(serialize_f32, f32);
    key_scalar!(serialize_f64, f64);
    key_scalar!(serialize_char, char);
    key_scalar!(serialize_str, &str);
    key_scalar!(serialize_bytes, &[u8]);

    fn serialize_unit(self) -> Result<Key, Error> {
        Serializer.serialize_unit().map(Key::Value)
    }

    fn serialize_unit_struct(self, name: &'static str) -> Result<Key, Error> {
        Serializer.serialize_unit_struct(name).map(Key::Value)
    }

    fn serialize_unit_variant(
        self,
        name: &'static str,
        variant_index: u32,
        variant: &'static str,
    ) -> Result<Key, Error> {
        Serializer
            .serialize_unit_variant(name, variant_index, variant)
            .map(Key::Value)
    }

    fn serialize_newtype_struct<T>(self, _name: &'static str, value: &T) -> Result<Key, Error>
    where
        T: ?Sized + Serialize,
    {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T>(
        self,
        name: &'static str,
        variant_index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<Key, Error>
    where
        T: ?Sized + Serialize,
    {
        Serializer
            .serialize_newtype_variant(name, variant_index, variant, value)
            .map(Key::Value)
    }

    fn serialize_none(self) -> Result<Key, Error> {
        Serializer.serialize_none().map(Key::Value)
    }

    fn serialize_some<T>(self, value: &T) -> Result<Key, Error>
    where
        T: ?Sized + Serialize,
    {
        value.serialize(self)
    }

    fn serialize_seq(self, len: Option<usize>) -> Result<Self::SerializeSeq, Error> {
        Serializer.serialize_seq(len).map(KeyWrap::new)
    }

    fn serialize_tuple(self, len: usize) -> Result<Self::SerializeTuple, Error> {
        Serializer.serialize_tuple(len).map(KeyWrap::new)
    }

    fn serialize_tuple_struct(
        self,
        name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleStruct, Error> {
        Serializer
            .serialize_tuple_struct(name, len)
            .map(KeyWrap::new)
    }

    fn serialize_tuple_variant(
        self,
        name: &'static str,
        variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleVariant, Error> {
        Serializer
            .serialize_tuple_variant(name, variant_index, variant, len)
            .map(KeyWrap::new)
    }

    fn serialize_map(self, len: Option<usize>) -> Result<Self::SerializeMap, Error> {
        Serializer.serialize_map(len).map(KeyWrap::new)
    }

    fn serialize_struct(
        self,
        name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStruct, Error> {
        Serializer.serialize_struct(name, len).map(KeyWrap::new)
    }

    fn serialize_struct_variant(
        self,
        name: &'static str,
        variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStructVariant, Error> {
        Serializer
            .serialize_struct_variant(name, variant_index, variant, len)
            .map(KeyWrap::new)
    }

    fn collect_str<T>(self, value: &T) -> Result<Key, Error>
    where
        T: ?Sized + Display,
    {
        let text = alloc::format!("{value}");
        if valid_tag_text(&text) {
            Ok(Key::Tag(text))
        } else {
            Ok(Key::Value(Value::String(text)))
        }
    }
}

/// Builder wrapper which makes a serialized key an ordinary value, not a tag.
struct KeyWrap<T> {
    delegate: T,
}

impl<T> KeyWrap<T> {
    fn new(delegate: T) -> Self {
        Self { delegate }
    }
}

impl SerializeSeq for KeyWrap<ArrayBuilder> {
    type Ok = Key;
    type Error = Error;

    fn serialize_element<T>(&mut self, value: &T) -> Result<(), Error>
    where
        T: ?Sized + Serialize,
    {
        SerializeSeq::serialize_element(&mut self.delegate, value)
    }

    fn end(self) -> Result<Key, Error> {
        SerializeSeq::end(self.delegate).map(Key::Value)
    }
}

impl SerializeTuple for KeyWrap<ArrayBuilder> {
    type Ok = Key;
    type Error = Error;

    fn serialize_element<T>(&mut self, value: &T) -> Result<(), Error>
    where
        T: ?Sized + Serialize,
    {
        SerializeTuple::serialize_element(&mut self.delegate, value)
    }

    fn end(self) -> Result<Key, Error> {
        SerializeTuple::end(self.delegate).map(Key::Value)
    }
}

impl SerializeTupleStruct for KeyWrap<ArrayBuilder> {
    type Ok = Key;
    type Error = Error;

    fn serialize_field<T>(&mut self, value: &T) -> Result<(), Error>
    where
        T: ?Sized + Serialize,
    {
        SerializeTupleStruct::serialize_field(&mut self.delegate, value)
    }

    fn end(self) -> Result<Key, Error> {
        SerializeTupleStruct::end(self.delegate).map(Key::Value)
    }
}

impl SerializeTupleVariant for KeyWrap<TupleVariantBuilder> {
    type Ok = Key;
    type Error = Error;

    fn serialize_field<T>(&mut self, value: &T) -> Result<(), Error>
    where
        T: ?Sized + Serialize,
    {
        SerializeTupleVariant::serialize_field(&mut self.delegate, value)
    }

    fn end(self) -> Result<Key, Error> {
        SerializeTupleVariant::end(self.delegate).map(Key::Value)
    }
}

impl SerializeMap for KeyWrap<MapBuilder> {
    type Ok = Key;
    type Error = Error;

    fn serialize_key<T>(&mut self, key: &T) -> Result<(), Error>
    where
        T: ?Sized + Serialize,
    {
        SerializeMap::serialize_key(&mut self.delegate, key)
    }

    fn serialize_value<T>(&mut self, value: &T) -> Result<(), Error>
    where
        T: ?Sized + Serialize,
    {
        SerializeMap::serialize_value(&mut self.delegate, value)
    }

    fn end(self) -> Result<Key, Error> {
        SerializeMap::end(self.delegate).map(Key::Value)
    }
}

impl SerializeStruct for KeyWrap<MapBuilder> {
    type Ok = Key;
    type Error = Error;

    fn serialize_field<T>(&mut self, key: &'static str, value: &T) -> Result<(), Error>
    where
        T: ?Sized + Serialize,
    {
        SerializeStruct::serialize_field(&mut self.delegate, key, value)
    }

    fn end(self) -> Result<Key, Error> {
        SerializeStruct::end(self.delegate).map(Key::Value)
    }
}

impl SerializeStructVariant for KeyWrap<StructVariantBuilder> {
    type Ok = Key;
    type Error = Error;

    fn serialize_field<T>(&mut self, key: &'static str, value: &T) -> Result<(), Error>
    where
        T: ?Sized + Serialize,
    {
        SerializeStructVariant::serialize_field(&mut self.delegate, key, value)
    }

    fn end(self) -> Result<Key, Error> {
        SerializeStructVariant::end(self.delegate).map(Key::Value)
    }
}
