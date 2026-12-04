//! Owned and borrowed dynamically typed YAML values.

mod borrowed;
mod borrowed_index;
mod de;
mod index;
mod mapping;
mod number;
mod ser;
mod tagged;

use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::mem;

use alloc::borrow::Cow;
use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use serde::de::{DeserializeOwned, IntoDeserializer};
use serde::{Deserialize, Serialize};

use crate::Error;

pub use borrowed::{
    BorrowedEntry, BorrowedIter, BorrowedIterMut, BorrowedMapping, BorrowedOccupiedEntry,
    BorrowedTag, BorrowedTaggedValue, BorrowedVacantEntry, BorrowedValue,
};
pub use borrowed_index::BorrowedIndex;
pub use index::Index;
pub use mapping::{Entry, Iter, IterMut, Mapping, OccupiedEntry, VacantEntry};
pub use number::Number;
pub use ser::Serializer;
pub use tagged::{Tag, TaggedValue};

/// A YAML sequence in which the elements are [`Value`]s.
pub type Sequence = Vec<Value>;

/// Represents any YAML value supported by the `serde_yaml` data model.
#[derive(Clone, Default, PartialEq)]
pub enum Value {
    /// A YAML null.
    #[default]
    Null,
    /// A YAML boolean.
    Bool(bool),
    /// A YAML integer or floating-point number.
    Number(Number),
    /// A YAML string.
    String(String),
    /// A YAML sequence.
    Sequence(Sequence),
    /// A YAML mapping.
    Mapping(Mapping),
    /// A local YAML `!Tag` and its value.
    Tagged(Box<TaggedValue>),
}

/// Convert a serializable type into an owned [`Value`].
pub fn to_value<T>(value: T) -> Result<Value, Error>
where
    T: Serialize,
{
    value.serialize(Serializer)
}

/// Interpret an owned [`Value`] as an instance of `T`.
pub fn from_value<T>(value: Value) -> Result<T, Error>
where
    T: DeserializeOwned,
{
    Deserialize::deserialize(value)
}

impl<'de> IntoDeserializer<'de, Error> for Value {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self::Deserializer {
        self
    }
}

impl Value {
    /// Index into a sequence or mapping, returning `None` when absent or mistyped.
    pub fn get<I: Index>(&self, index: I) -> Option<&Value> {
        index.index_into(self)
    }

    /// Index mutably into a sequence or mapping, returning `None` when absent or mistyped.
    pub fn get_mut<I: Index>(&mut self, index: I) -> Option<&mut Value> {
        index.index_into_mut(self)
    }

    /// Whether this value, ignoring any tags, is null.
    pub fn is_null(&self) -> bool {
        matches!(self.untag_ref(), Self::Null)
    }

    /// Return `Some(())` when this value, ignoring any tags, is null.
    pub fn as_null(&self) -> Option<()> {
        self.is_null().then_some(())
    }

    /// Whether this value, ignoring any tags, is a boolean.
    pub fn is_bool(&self) -> bool {
        self.as_bool().is_some()
    }

    /// Return the boolean, ignoring any tags.
    pub fn as_bool(&self) -> Option<bool> {
        match self.untag_ref() {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// Whether this value, ignoring any tags, is numeric.
    pub fn is_number(&self) -> bool {
        matches!(self.untag_ref(), Self::Number(_))
    }

    /// Whether this value is an integer representable as `i64`.
    pub fn is_i64(&self) -> bool {
        self.as_i64().is_some()
    }

    /// Return the number as `i64`, if it fits.
    pub fn as_i64(&self) -> Option<i64> {
        match self.untag_ref() {
            Self::Number(number) => number.as_i64(),
            _ => None,
        }
    }

    /// Whether this value is an integer representable as `u64`.
    pub fn is_u64(&self) -> bool {
        self.as_u64().is_some()
    }

    /// Return the number as `u64`, if it is nonnegative and fits.
    pub fn as_u64(&self) -> Option<u64> {
        match self.untag_ref() {
            Self::Number(number) => number.as_u64(),
            _ => None,
        }
    }

    /// Whether this value was represented as a floating-point number.
    pub fn is_f64(&self) -> bool {
        match self.untag_ref() {
            Self::Number(number) => number.is_f64(),
            _ => false,
        }
    }

    /// Return the number as `f64`.
    pub fn as_f64(&self) -> Option<f64> {
        match self.untag_ref() {
            Self::Number(number) => number.as_f64(),
            _ => None,
        }
    }

    /// Whether this value, ignoring any tags, is a string.
    pub fn is_string(&self) -> bool {
        self.as_str().is_some()
    }

    /// Return the string, ignoring any tags.
    pub fn as_str(&self) -> Option<&str> {
        match self.untag_ref() {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    /// Whether this value, ignoring any tags, is a sequence.
    pub fn is_sequence(&self) -> bool {
        self.as_sequence().is_some()
    }

    /// Return the sequence, ignoring any tags.
    pub fn as_sequence(&self) -> Option<&Sequence> {
        match self.untag_ref() {
            Self::Sequence(value) => Some(value),
            _ => None,
        }
    }

    /// Return the mutable sequence, ignoring any tags.
    pub fn as_sequence_mut(&mut self) -> Option<&mut Sequence> {
        match self.untag_mut() {
            Self::Sequence(value) => Some(value),
            _ => None,
        }
    }

    /// Whether this value, ignoring any tags, is a mapping.
    pub fn is_mapping(&self) -> bool {
        self.as_mapping().is_some()
    }

    /// Return the mapping, ignoring any tags.
    pub fn as_mapping(&self) -> Option<&Mapping> {
        match self.untag_ref() {
            Self::Mapping(value) => Some(value),
            _ => None,
        }
    }

    /// Return the mutable mapping, ignoring any tags.
    pub fn as_mapping_mut(&mut self) -> Option<&mut Mapping> {
        match self.untag_mut() {
            Self::Mapping(value) => Some(value),
            _ => None,
        }
    }

    /// Apply YAML `<<` merge keys throughout this value.
    ///
    /// Existing keys win over merged keys. Parsing already applies merges when
    /// enabled by [`crate::ReadOptions`], so this is primarily useful for values
    /// constructed or modified programmatically.
    pub fn apply_merge(&mut self) -> Result<(), Error> {
        use serde::de::Error as _;
        let mut stack = vec![self];
        while let Some(value) = stack.pop() {
            match value {
                Value::Mapping(mapping) => {
                    match mapping.shift_remove("<<") {
                        Some(Value::Mapping(merge)) => {
                            for (key, value) in merge {
                                mapping.entry(key).or_insert(value);
                            }
                        }
                        Some(Value::Sequence(sequence)) => {
                            for value in sequence {
                                match value {
                                    Value::Mapping(merge) => {
                                        for (key, value) in merge {
                                            mapping.entry(key).or_insert(value);
                                        }
                                    }
                                    _ => return Err(Error::custom("invalid YAML merge sequence")),
                                }
                            }
                        }
                        None => {}
                        Some(_) => return Err(Error::custom("invalid YAML merge value")),
                    }
                    stack.extend(mapping.values_mut());
                }
                Value::Sequence(sequence) => stack.extend(sequence),
                Value::Tagged(tagged) => stack.push(&mut tagged.value),
                _ => {}
            }
        }
        Ok(())
    }

    pub(crate) fn untag(self) -> Self {
        let mut current = self;
        while let Value::Tagged(tagged) = current {
            current = tagged.value;
        }
        current
    }

    pub(crate) fn untag_ref(&self) -> &Self {
        let mut current = self;
        while let Value::Tagged(tagged) = current {
            current = &tagged.value;
        }
        current
    }

    pub(crate) fn untag_mut(&mut self) -> &mut Self {
        let mut current = self;
        while let Value::Tagged(tagged) = current {
            current = &mut tagged.value;
        }
        current
    }

    pub(crate) fn total_cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Value::Null, Value::Null) => Ordering::Equal,
            (Value::Null, _) => Ordering::Less,
            (_, Value::Null) => Ordering::Greater,
            (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
            (Value::Bool(_), _) => Ordering::Less,
            (_, Value::Bool(_)) => Ordering::Greater,
            (Value::Number(a), Value::Number(b)) => a.total_cmp(b),
            (Value::Number(_), _) => Ordering::Less,
            (_, Value::Number(_)) => Ordering::Greater,
            (Value::String(a), Value::String(b)) => a.cmp(b),
            (Value::String(_), _) => Ordering::Less,
            (_, Value::String(_)) => Ordering::Greater,
            (Value::Sequence(a), Value::Sequence(b)) => cmp_sequences(a, b),
            (Value::Sequence(_), _) => Ordering::Less,
            (_, Value::Sequence(_)) => Ordering::Greater,
            (Value::Mapping(a), Value::Mapping(b)) => a.total_cmp(b),
            (Value::Mapping(_), _) => Ordering::Less,
            (_, Value::Mapping(_)) => Ordering::Greater,
            (Value::Tagged(a), Value::Tagged(b)) => {
                a.tag.cmp(&b.tag).then_with(|| a.value.total_cmp(&b.value))
            }
        }
    }
}

fn cmp_sequences(left: &[Value], right: &[Value]) -> Ordering {
    for (a, b) in left.iter().zip(right.iter()) {
        let ordering = a.total_cmp(b);
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    left.len().cmp(&right.len())
}

impl Eq for Value {}

impl PartialOrd for Value {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.total_cmp(other))
    }
}

impl Hash for Value {
    fn hash<H: Hasher>(&self, state: &mut H) {
        mem::discriminant(self).hash(state);
        match self {
            Value::Null => {}
            Value::Bool(value) => value.hash(state),
            Value::Number(value) => value.hash(state),
            Value::String(value) => value.hash(state),
            Value::Sequence(value) => value.hash(state),
            Value::Mapping(value) => value.hash(state),
            Value::Tagged(value) => value.hash(state),
        }
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Null => formatter.write_str("Null"),
            Value::Bool(value) => write!(formatter, "Bool({value})"),
            Value::Number(value) => fmt::Debug::fmt(value, formatter),
            Value::String(value) => write!(formatter, "String({value:?})"),
            Value::Sequence(value) => {
                formatter.write_str("Sequence ")?;
                formatter.debug_list().entries(value).finish()
            }
            Value::Mapping(value) => fmt::Debug::fmt(value, formatter),
            Value::Tagged(value) => fmt::Debug::fmt(value, formatter),
        }
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

macro_rules! from_number {
    ($($ty:ident)*) => {$(
        impl From<$ty> for Value {
            fn from(value: $ty) -> Self {
                Self::Number(value.into())
            }
        }
    )*};
}

from_number!(i8 i16 i32 i64 isize u8 u16 u32 u64 usize f32 f64);

impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::String(value.to_owned())
    }
}

impl From<Cow<'_, str>> for Value {
    fn from(value: Cow<'_, str>) -> Self {
        Self::String(value.into_owned())
    }
}

impl From<Mapping> for Value {
    fn from(value: Mapping) -> Self {
        Self::Mapping(value)
    }
}

impl<T: Into<Value>> From<Vec<T>> for Value {
    fn from(value: Vec<T>) -> Self {
        Self::Sequence(value.into_iter().map(Into::into).collect())
    }
}

impl<T: Clone + Into<Value>> From<&[T]> for Value {
    fn from(value: &[T]) -> Self {
        Self::Sequence(value.iter().cloned().map(Into::into).collect())
    }
}

impl<T: Into<Value>> FromIterator<T> for Value {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        Self::Sequence(iter.into_iter().map(Into::into).collect())
    }
}

impl PartialEq<str> for Value {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == Some(other)
    }
}

impl PartialEq<&str> for Value {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == Some(*other)
    }
}

impl PartialEq<String> for Value {
    fn eq(&self, other: &String) -> bool {
        self.as_str() == Some(other)
    }
}

impl PartialEq<bool> for Value {
    fn eq(&self, other: &bool) -> bool {
        self.as_bool() == Some(*other)
    }
}

macro_rules! partial_eq_number {
    ($($ty:ty),* => $method:ident, $base:ty) => {$(
        impl PartialEq<$ty> for Value {
            fn eq(&self, other: &$ty) -> bool {
                self.$method() == Some(*other as $base)
            }
        }
    )*};
}

partial_eq_number!(i8, i16, i32, i64, isize => as_i64, i64);
partial_eq_number!(u8, u16, u32, u64, usize => as_u64, u64);
partial_eq_number!(f32, f64 => as_f64, f64);
