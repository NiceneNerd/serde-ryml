//! Serde field-attribute helpers.
//!
//! The enum representation helpers use private newtype-struct markers. The
//! `serde-ryml` tree serializer recognizes these markers without requiring a
//! custom derive or extensions to Serde itself.

pub(crate) const YAML_TAG: &str = "$serde_ryml::yaml_tag";
pub(crate) const YAML_TAG_RECURSIVE: &str = "$serde_ryml::yaml_tag_recursive";
pub(crate) const SINGLETON_MAP: &str = "$serde_ryml::singleton_map";
pub(crate) const SINGLETON_MAP_RECURSIVE: &str = "$serde_ryml::singleton_map_recursive";

/// Serialize a field's outer enum as `!Variant` regardless of the document's
/// default enum representation. Deserialization accepts every enum input form
/// supported by the crate.
pub mod yaml_tag {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    /// Serialize with a YAML-tag outer enum representation.
    pub fn serialize<T: Serialize + ?Sized, S: Serializer>(
        value: &T,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_newtype_struct(super::YAML_TAG, value)
    }

    /// Deserialize an enum value.
    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<T, D::Error> {
        T::deserialize(deserializer)
    }
}

/// Serialize all enums in a field as YAML tags. Deserialization accepts every
/// enum input form supported by the crate.
pub mod yaml_tag_recursive {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    /// Serialize with recursive YAML-tag enum representations.
    pub fn serialize<T: Serialize + ?Sized, S: Serializer>(
        value: &T,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_newtype_struct(super::YAML_TAG_RECURSIVE, value)
    }

    /// Deserialize an enum-containing value.
    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<T, D::Error> {
        T::deserialize(deserializer)
    }
}

/// Use singleton-map enum representation for a field's outer enum.
pub mod singleton_map {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    /// Serialize with an externally tagged singleton map.
    pub fn serialize<T: Serialize + ?Sized, S: Serializer>(
        value: &T,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_newtype_struct(super::SINGLETON_MAP, value)
    }

    /// Deserialize an enum value.
    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<T, D::Error> {
        T::deserialize(deserializer)
    }
}

/// Use singleton-map representation for every enum nested in a field.
pub mod singleton_map_recursive {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    /// Serialize with recursive singleton-map enum representations.
    pub fn serialize<T: Serialize + ?Sized, S: Serializer>(
        value: &T,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_newtype_struct(super::SINGLETON_MAP_RECURSIVE, value)
    }

    /// Deserialize an enum-containing value.
    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<T, D::Error> {
        T::deserialize(deserializer)
    }
}

/// Parse primitive scalar spellings according to YAML Core Schema before
/// deserializing the target primitive or `Option<T>`.
///
/// This helper is intentionally limited to scalar values. It does not recurse
/// into sequences, maps, or structs.
pub mod coerce {
    use core::fmt;
    use core::marker::PhantomData;

    use serde::de::{DeserializeOwned, Error as _, MapAccess, SeqAccess, Visitor};
    use serde::{Deserializer, Serialize, Serializer};

    use crate::options::Profile;
    use crate::schema::{ScalarValue, resolve};

    /// Serialize the underlying value unchanged.
    pub fn serialize<T: Serialize + ?Sized, S: Serializer>(
        value: &T,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value.serialize(serializer)
    }

    /// Deserialize a scalar after Core Schema recognition.
    pub fn deserialize<'de, T: DeserializeOwned, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<T, D::Error> {
        deserializer.deserialize_any(CoerceVisitor(PhantomData))
    }

    struct CoerceVisitor<T>(PhantomData<fn() -> T>);

    struct Scalar<D>(D);

    impl<'de, D: Deserializer<'de>> Deserializer<'de> for Scalar<D> {
        type Error = D::Error;

        fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
            self.0.deserialize_any(visitor)
        }

        fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
            visitor.visit_some(self)
        }

        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
            bytes byte_buf unit unit_struct newtype_struct seq tuple tuple_struct map
            struct enum identifier ignored_any
        }
    }

    impl<T: DeserializeOwned> CoerceVisitor<T> {
        fn text<E: serde::de::Error>(self, text: &str) -> Result<T, E> {
            let value = resolve(text.as_bytes(), Profile::Core, false, None).map_err(E::custom)?;
            self.scalar(value)
        }

        fn scalar<E: serde::de::Error>(self, value: ScalarValue<'_>) -> Result<T, E> {
            match value {
                ScalarValue::Null => T::deserialize(serde::de::value::UnitDeserializer::new()),
                ScalarValue::Bool(value) => {
                    T::deserialize(Scalar(serde::de::value::BoolDeserializer::new(value)))
                }
                ScalarValue::I64(value) => {
                    T::deserialize(Scalar(serde::de::value::I64Deserializer::new(value)))
                }
                ScalarValue::U64(value) => {
                    T::deserialize(Scalar(serde::de::value::U64Deserializer::new(value)))
                }
                ScalarValue::I128(value) => {
                    T::deserialize(Scalar(serde::de::value::I128Deserializer::new(value)))
                }
                ScalarValue::U128(value) => {
                    T::deserialize(Scalar(serde::de::value::U128Deserializer::new(value)))
                }
                ScalarValue::F64(value) => {
                    T::deserialize(Scalar(serde::de::value::F64Deserializer::new(value)))
                }
                ScalarValue::Str(value) => {
                    let text = core::str::from_utf8(value).map_err(E::custom)?;
                    T::deserialize(Scalar(serde::de::value::StrDeserializer::<E>::new(text)))
                }
            }
        }
    }

    impl<'de, T: DeserializeOwned> Visitor<'de> for CoerceVisitor<T> {
        type Value = T;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a primitive scalar")
        }

        fn visit_bool<E: serde::de::Error>(self, value: bool) -> Result<Self::Value, E> {
            T::deserialize(Scalar(serde::de::value::BoolDeserializer::new(value)))
        }

        fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<Self::Value, E> {
            T::deserialize(Scalar(serde::de::value::I64Deserializer::new(value)))
        }

        fn visit_i128<E: serde::de::Error>(self, value: i128) -> Result<Self::Value, E> {
            T::deserialize(Scalar(serde::de::value::I128Deserializer::new(value)))
        }

        fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<Self::Value, E> {
            T::deserialize(Scalar(serde::de::value::U64Deserializer::new(value)))
        }

        fn visit_u128<E: serde::de::Error>(self, value: u128) -> Result<Self::Value, E> {
            T::deserialize(Scalar(serde::de::value::U128Deserializer::new(value)))
        }

        fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<Self::Value, E> {
            T::deserialize(Scalar(serde::de::value::F64Deserializer::new(value)))
        }

        fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
            self.text(value)
        }

        fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            T::deserialize(serde::de::value::UnitDeserializer::new())
        }

        fn visit_none<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            self.visit_unit()
        }

        fn visit_seq<A: SeqAccess<'de>>(self, _seq: A) -> Result<Self::Value, A::Error> {
            Err(A::Error::custom("coerce helper does not accept sequences"))
        }

        fn visit_map<A: MapAccess<'de>>(self, _map: A) -> Result<Self::Value, A::Error> {
            Err(A::Error::custom("coerce helper does not accept mappings"))
        }
    }

    #[cfg(test)]
    mod tests {
        #![allow(clippy::unwrap_used)]

        use serde::Deserialize;

        #[derive(Debug, Deserialize, PartialEq)]
        struct Coerced {
            #[serde(with = "crate::with::coerce")]
            integer: u32,
            #[serde(with = "crate::with::coerce")]
            boolean: bool,
            #[serde(with = "crate::with::coerce")]
            optional: Option<u16>,
        }

        #[test]
        fn scalar_spellings_are_coerced_without_recursing() {
            let value: Coerced =
                serde_yaml::from_str("integer: '0x2a'\nboolean: 'true'\noptional: '12'\n").unwrap();
            assert_eq!(
                value,
                Coerced {
                    integer: 42,
                    boolean: true,
                    optional: Some(12),
                }
            );
            let null: Coerced =
                serde_yaml::from_str("integer: 42\nboolean: false\noptional: null\n").unwrap();
            assert_eq!(null.optional, None);
            assert!(
                serde_yaml::from_str::<Coerced>("integer: [42]\nboolean: false\noptional: null\n")
                    .is_err()
            );
        }
    }
}
