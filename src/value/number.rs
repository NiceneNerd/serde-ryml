//! YAML numeric values.

use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::str::FromStr;

use serde::de::{Deserialize, Deserializer, Visitor};
use serde::forward_to_deserialize_any;
use serde::{Serialize, Serializer};

use crate::Profile;
use crate::error::Error;
use crate::schema::{self, ScalarValue};

/// Represents a YAML number, whether integer or floating point.
#[derive(Clone, Copy)]
pub struct Number {
    n: N,
}

#[derive(Clone, Copy)]
enum N {
    PosInt(u64),
    /// Always less than zero.
    NegInt(i64),
    Float(f64),
}

impl Number {
    /// Whether this is an integer representable as `i64`.
    pub fn is_i64(&self) -> bool {
        self.as_i64().is_some()
    }

    /// Whether this is an integer representable as `u64`.
    pub fn is_u64(&self) -> bool {
        self.as_u64().is_some()
    }

    /// Whether this value was represented as a floating-point number.
    pub fn is_f64(&self) -> bool {
        matches!(self.n, N::Float(_))
    }

    /// Return the integer as `i64`, if it fits.
    pub fn as_i64(&self) -> Option<i64> {
        match self.n {
            N::PosInt(value) => i64::try_from(value).ok(),
            N::NegInt(value) => Some(value),
            N::Float(_) => None,
        }
    }

    /// Return the integer as `u64`, if it is nonnegative and fits.
    pub fn as_u64(&self) -> Option<u64> {
        match self.n {
            N::PosInt(value) => Some(value),
            N::NegInt(_) | N::Float(_) => None,
        }
    }

    /// Return this number as `f64`.
    pub fn as_f64(&self) -> Option<f64> {
        match self.n {
            N::PosInt(value) => Some(value as f64),
            N::NegInt(value) => Some(value as f64),
            N::Float(value) => Some(value),
        }
    }

    /// Whether this number is NaN.
    pub fn is_nan(&self) -> bool {
        matches!(self.n, N::Float(value) if value.is_nan())
    }

    /// Whether this number is positive or negative infinity.
    pub fn is_infinite(&self) -> bool {
        matches!(self.n, N::Float(value) if value.is_infinite())
    }

    /// Whether this number is finite.
    pub fn is_finite(&self) -> bool {
        !self.is_nan() && !self.is_infinite()
    }

    pub(crate) fn total_cmp(&self, other: &Self) -> Ordering {
        self.n.total_cmp(&other.n)
    }
}

impl Default for Number {
    fn default() -> Self {
        Self::from(0u8)
    }
}

impl fmt::Display for Number {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.n {
            N::PosInt(value) => value.fmt(formatter),
            N::NegInt(value) => value.fmt(formatter),
            N::Float(value) if value.is_nan() => formatter.write_str(".nan"),
            N::Float(value) if value == f64::INFINITY => formatter.write_str(".inf"),
            N::Float(value) if value == f64::NEG_INFINITY => formatter.write_str("-.inf"),
            N::Float(value) => {
                let text = alloc::format!("{value}");
                if text.bytes().any(|byte| matches!(byte, b'.' | b'e' | b'E')) {
                    formatter.write_str(&text)
                } else {
                    write!(formatter, "{text}.0")
                }
            }
        }
    }
}

impl fmt::Debug for Number {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Number({self})")
    }
}

impl FromStr for Number {
    type Err = Error;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        use serde::de::Error as _;
        match schema::resolve(input.as_bytes(), Profile::SerdeYaml, false, None) {
            Ok(ScalarValue::I64(value)) => Ok(Self::from(value)),
            Ok(ScalarValue::U64(value)) => Ok(Self::from(value)),
            Ok(ScalarValue::F64(value)) => Ok(Self::from(value)),
            _ => Err(Error::custom("invalid YAML number")),
        }
    }
}

impl PartialEq for Number {
    fn eq(&self, other: &Self) -> bool {
        match (self.n, other.n) {
            (N::PosInt(a), N::PosInt(b)) => a == b,
            (N::NegInt(a), N::NegInt(b)) => a == b,
            (N::Float(a), N::Float(b)) => a == b || a.is_nan() && b.is_nan(),
            _ => false,
        }
    }
}

impl Eq for Number {}

impl PartialOrd for Number {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        match (self.n, other.n) {
            (N::Float(a), N::Float(b)) if a.is_nan() && b.is_nan() => Some(Ordering::Equal),
            (N::Float(a), N::Float(b)) => a.partial_cmp(&b),
            _ => Some(self.total_cmp(other)),
        }
    }
}

impl N {
    fn total_cmp(&self, other: &Self) -> Ordering {
        match (*self, *other) {
            (N::PosInt(a), N::PosInt(b)) => a.cmp(&b),
            (N::NegInt(a), N::NegInt(b)) => a.cmp(&b),
            (N::NegInt(_), N::PosInt(_)) => Ordering::Less,
            (N::PosInt(_), N::NegInt(_)) => Ordering::Greater,
            (N::Float(a), N::Float(b)) => a.partial_cmp(&b).unwrap_or_else(|| {
                if !a.is_nan() {
                    Ordering::Less
                } else if !b.is_nan() {
                    Ordering::Greater
                } else {
                    Ordering::Equal
                }
            }),
            (_, N::Float(_)) => Ordering::Less,
            (N::Float(_), _) => Ordering::Greater,
        }
    }
}

impl Hash for Number {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self.n {
            N::Float(_) => 3u8.hash(state),
            N::PosInt(value) => value.hash(state),
            N::NegInt(value) => value.hash(state),
        }
    }
}

impl Serialize for Number {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self.n {
            N::PosInt(value) => serializer.serialize_u64(value),
            N::NegInt(value) => serializer.serialize_i64(value),
            N::Float(value) => serializer.serialize_f64(value),
        }
    }
}

struct NumberVisitor;

impl<'de> Visitor<'de> for NumberVisitor {
    type Value = Number;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a YAML number")
    }

    fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E> {
        Ok(value.into())
    }

    fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E> {
        Ok(value.into())
    }

    fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E> {
        Ok(value.into())
    }
}

impl<'de> Deserialize<'de> for Number {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(NumberVisitor)
    }
}

impl<'de> Deserializer<'de> for Number {
    type Error = Error;

    fn deserialize_any<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        match self.n {
            N::PosInt(value) => visitor.visit_u64(value),
            N::NegInt(value) => visitor.visit_i64(value),
            N::Float(value) => visitor.visit_f64(value),
        }
    }

    forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map struct enum identifier ignored_any
    }
}

impl<'de> Deserializer<'de> for &Number {
    type Error = Error;

    fn deserialize_any<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        (*self).deserialize_any(visitor)
    }

    forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map struct enum identifier ignored_any
    }
}

macro_rules! from_signed {
    ($($ty:ident)*) => {$(
        impl From<$ty> for Number {
            fn from(value: $ty) -> Self {
                if value < 0 {
                    Number { n: N::NegInt(value as i64) }
                } else {
                    Number { n: N::PosInt(value as u64) }
                }
            }
        }
    )*};
}

macro_rules! from_unsigned {
    ($($ty:ident)*) => {$(
        impl From<$ty> for Number {
            fn from(value: $ty) -> Self {
                Number { n: N::PosInt(value as u64) }
            }
        }
    )*};
}

from_signed!(i8 i16 i32 i64 isize);
from_unsigned!(u8 u16 u32 u64 usize);

impl From<f32> for Number {
    fn from(value: f32) -> Self {
        Self::from(f64::from(value))
    }
}

impl From<f64> for Number {
    fn from(value: f64) -> Self {
        Number { n: N::Float(value) }
    }
}
