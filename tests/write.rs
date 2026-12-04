//! Integration tests for tree-backed serialization.
#![cfg(feature = "alloc")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fmt;

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_ryml::{
    EnumOutput, ErrorKind, Profile, ReadOptions, Scratch, WriteOptions, from_slice, from_str,
    from_str_with, to_fixed_json, to_fixed_yaml, to_string, to_string_stream, to_string_with,
    to_tree, to_tree_at, to_vec_stream,
};

#[derive(Debug, Deserialize, PartialEq, Serialize)]
struct Point {
    x: i32,
    label: String,
    tags: Vec<String>,
}

#[derive(Debug, Deserialize, PartialEq, Serialize)]
enum Value {
    Unit,
    Number(i64),
    Pair(i64, i64),
    Record { code: i32 },
}

#[derive(Debug, Serialize)]
struct Markers {
    #[serde(with = "serde_ryml::with::yaml_tag")]
    outer: Value,
    #[serde(with = "serde_ryml::with::yaml_tag_recursive")]
    nested: Vec<Value>,
    #[serde(with = "serde_ryml::with::singleton_map")]
    mapped: Value,
}

#[derive(Debug, PartialEq)]
struct Bytes(Vec<u8>);

impl Serialize for Bytes {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(&self.0)
    }
}

impl<'de> Deserialize<'de> for Bytes {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct BytesVisitor;

        impl<'de> Visitor<'de> for BytesVisitor {
            type Value = Bytes;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("bytes")
            }

            fn visit_bytes<E: de::Error>(self, value: &[u8]) -> Result<Self::Value, E> {
                Ok(Bytes(value.to_vec()))
            }

            fn visit_borrowed_bytes<E: de::Error>(
                self,
                value: &'de [u8],
            ) -> Result<Self::Value, E> {
                Ok(Bytes(value.to_vec()))
            }

            fn visit_byte_buf<E: de::Error>(self, value: Vec<u8>) -> Result<Self::Value, E> {
                Ok(Bytes(value))
            }

            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut bytes = Vec::new();
                while let Some(byte) = seq.next_element::<u8>()? {
                    bytes.push(byte);
                }
                Ok(Bytes(bytes))
            }
        }

        deserializer.deserialize_bytes(BytesVisitor)
    }
}

struct Displayed(u64);

impl fmt::Display for Displayed {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "display-{}", self.0)
    }
}

impl Serialize for Displayed {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

#[test]
fn scalar_output_is_type_preserving() {
    assert_eq!(to_string(&()).unwrap(), "null\n");
    assert_eq!(to_string(&true).unwrap(), "true\n");
    assert_eq!(to_string(&-42_i128).unwrap(), "-42\n");
    assert_eq!(
        to_string(&u128::MAX).unwrap(),
        "340282366920938463463374607431768211455\n"
    );
    assert_eq!(to_string(&1.0_f64).unwrap(), "1.0\n");
    assert_eq!(to_string(&-0.0_f32).unwrap(), "-0.0\n");
    assert_eq!(to_string(&f64::NAN).unwrap(), ".nan\n");
    assert_eq!(to_string(&f64::INFINITY).unwrap(), ".inf\n");
    assert_eq!(to_string(&f64::NEG_INFINITY).unwrap(), "-.inf\n");
    assert_eq!(to_string(&'x').unwrap(), "'x'\n");
    assert_eq!(to_string(&'1').unwrap(), "'1'\n");

    for text in [
        "null", "true", "010", "0b101", "1.0", "a: b", "", "<<", "- x",
    ] {
        let encoded = to_string(text).unwrap();
        assert_eq!(from_str::<String>(&encoded).unwrap(), text);
    }
    assert_eq!(to_string("010").unwrap(), "'010'\n");
    assert_eq!(to_string("<<").unwrap(), "<<\n");
    assert_eq!(
        from_str::<String>(&to_string("line\nbreak\n").unwrap()).unwrap(),
        "line\nbreak\n"
    );
}

#[test]
fn structures_preserve_order_and_round_trip() {
    let value = Point {
        x: -7,
        label: "seven".into(),
        tags: vec!["a".into(), "010".into()],
    };
    let encoded = to_string(&value).unwrap();
    assert_eq!(encoded, "x: -7\nlabel: seven\ntags:\n  - a\n  - '010'\n");
    assert_eq!(from_str::<Point>(&encoded).unwrap(), value);

    let sequence = vec![1, 2, 3];
    assert_eq!(to_string(&sequence).unwrap(), "- 1\n- 2\n- 3\n");
    assert_eq!(
        from_str::<Vec<i32>>(&to_string(&sequence).unwrap()).unwrap(),
        sequence
    );

    let map = BTreeMap::from([("b".to_string(), 2), ("a".to_string(), 1)]);
    let encoded = to_string(&map).unwrap();
    assert_eq!(encoded, "a: 1\nb: 2\n");
    assert_eq!(from_str::<BTreeMap<String, i32>>(&encoded).unwrap(), map);
}

#[test]
fn existing_tree_nodes_keep_replacement_semantics() {
    let mut tree = to_tree(&"010").unwrap();
    let root = tree.root();
    to_tree_at(&mut tree, root, &"hello", WriteOptions::default()).unwrap();
    let encoded = ryml::emit_yaml_vec(&tree, root, ryml::EmitOptions::default()).unwrap();
    assert_eq!(encoded, b"hello\n");

    let mut tree = to_tree(&BTreeMap::from([("key", "010")])).unwrap();
    let root = tree.root();
    let child = tree.find_child(root, b"key").unwrap();
    to_tree_at(&mut tree, child, &"world", WriteOptions::default()).unwrap();
    let encoded = ryml::emit_yaml_vec(&tree, root, ryml::EmitOptions::default()).unwrap();
    assert_eq!(encoded, b"key: world\n");
}

#[test]
fn scalar_map_keys_are_quoted_and_composite_keys_are_structured_errors() {
    let map = BTreeMap::from([
        ("1".to_string(), "one".to_string()),
        ("<<".to_string(), "merge".to_string()),
    ]);
    let encoded = to_string(&map).unwrap();
    assert_eq!(encoded, "'1': one\n'<<': merge\n");
    assert_eq!(from_str::<BTreeMap<String, String>>(&encoded).unwrap(), map);

    let numeric = BTreeMap::from([(1_i64, "one")]);
    assert_eq!(to_string(&numeric).unwrap(), "1: one\n");

    let composite = BTreeMap::from([(vec![1], 2)]);
    let error = to_string(&composite).unwrap_err();
    assert!(matches!(
        error.kind(),
        ErrorKind::Unsupported(serde_ryml::Unsupported::ContainerKey)
    ));

    let singleton_map = BTreeMap::from([(BTreeMap::from([("key".to_string(), 1)]), 2)]);
    let error = to_string(&singleton_map).unwrap_err();
    assert!(matches!(
        error.kind(),
        ErrorKind::Unsupported(serde_ryml::Unsupported::ContainerKey)
    ));

    let multiline = BTreeMap::from([("a\nb".to_string(), 1)]);
    let error = to_string(&multiline).unwrap_err();
    assert!(matches!(
        error.kind(),
        ErrorKind::Unsupported(serde_ryml::Unsupported::MultilineKey)
    ));
}

#[test]
fn core_enums_use_singleton_maps_and_serde_yaml_uses_tags() {
    assert_eq!(to_string(&Value::Unit).unwrap(), "Unit\n");
    assert_eq!(to_string(&Value::Number(4)).unwrap(), "Number: 4\n");
    assert_eq!(
        to_string(&Value::Pair(1, 2)).unwrap(),
        "Pair:\n  - 1\n  - 2\n"
    );
    assert_eq!(
        to_string(&Value::Record { code: 9 }).unwrap(),
        "Record:\n  code: 9\n"
    );

    let options = WriteOptions::serde_yaml();
    assert_eq!(to_string_with(&Value::Unit, options).unwrap(), "Unit\n");
    assert_eq!(
        to_string_with(&Value::Number(4), options).unwrap(),
        "!Number 4\n"
    );
    assert_eq!(
        to_string_with(&Value::Pair(1, 2), options).unwrap(),
        "!Pair\n- 1\n- 2\n"
    );
    assert_eq!(
        to_string_with(&Value::Record { code: 9 }, options).unwrap(),
        "!Record\ncode: 9\n"
    );

    for value in [
        Value::Unit,
        Value::Number(-3),
        Value::Pair(8, 9),
        Value::Record { code: 10 },
    ] {
        assert_eq!(
            from_str::<Value>(&to_string(&value).unwrap()).unwrap(),
            value
        );
        assert_eq!(
            from_str::<Value>(&to_string_with(&value, options).unwrap()).unwrap(),
            value
        );
    }
}

#[test]
fn explicit_enum_output_can_be_overridden_recursively() {
    let value = Markers {
        outer: Value::Number(1),
        nested: vec![Value::Pair(2, 3), Value::Unit],
        mapped: Value::Record { code: 4 },
    };
    let encoded = to_string(&value).unwrap();
    assert!(encoded.contains("outer: !Number 1\n"));
    assert!(encoded.contains("- !Pair\n"));
    assert!(encoded.contains("- Unit\n"));
    assert!(encoded.contains("mapped:\n  Record:\n    code: 4\n"));
    assert_eq!(
        from_str::<serde_yaml::Value>(&encoded)
            .unwrap()
            .as_mapping()
            .unwrap()
            .len(),
        3
    );

    let core = to_string_with(&value, WriteOptions::default()).unwrap();
    assert!(core.contains("outer: !Number 1\n"));
    let mapped = to_string_with(
        &Value::Number(2),
        WriteOptions {
            enums: EnumOutput::YamlTag,
            ..WriteOptions::default()
        },
    )
    .unwrap();
    assert_eq!(mapped, "!Number 2\n");
    assert_eq!(
        WriteOptions::for_profile(Profile::SerdeYaml).enums,
        EnumOutput::YamlTag
    );
}

#[test]
fn binary_uses_base64_and_serde_yaml_rejects_native_bytes() {
    let value = Bytes(vec![b'f', b'o', b'o']);
    let encoded = to_string(&value).unwrap();
    assert_eq!(encoded, "!!binary Zm9v\n");
    assert_eq!(from_str::<Bytes>(&encoded).unwrap(), value);

    let empty = Bytes(Vec::new());
    let encoded = to_string(&empty).unwrap();
    assert_eq!(from_str::<Bytes>(&encoded).unwrap(), empty);

    assert!(to_string_with(&value, WriteOptions::serde_yaml()).is_err());
}

#[test]
fn collect_str_is_supported_in_owned_and_fixed_tiers() {
    #[derive(Serialize)]
    struct Owned {
        value: String,
    }

    let serializer = serde_ryml::to_string(&Displayed(7)).unwrap();
    assert_eq!(serializer, "display-7\n");
    let _ = Owned {
        value: String::new(),
    };

    let mut nodes = [ryml::Node::default(); 8];
    let mut arena = [0u8; 64];
    let mut scratch_bytes = [0u8; 64];
    let mut scratch = Scratch::new(&mut scratch_bytes);
    let mut output = [0u8; 32];
    let outcome = to_fixed_yaml(
        &Displayed(12),
        &mut nodes,
        &mut arena,
        &mut scratch,
        &mut output,
    )
    .unwrap();
    assert!(outcome.is_complete());
    assert_eq!(outcome.bytes, b"display-12\n");
}

#[test]
fn fixed_yaml_and_json_round_trip() {
    let value = Point {
        x: 4,
        label: "fixed".into(),
        tags: vec![],
    };
    let mut nodes = [ryml::Node::default(); 16];
    let mut arena = [0u8; 128];
    let mut scratch_bytes = [0u8; 16];
    let mut scratch = Scratch::new(&mut scratch_bytes);
    let mut yaml = [0u8; 128];
    let outcome = to_fixed_yaml(&value, &mut nodes, &mut arena, &mut scratch, &mut yaml).unwrap();
    assert!(outcome.is_complete());
    assert_eq!(from_slice::<Point>(outcome.bytes).unwrap(), value);

    let mut nodes = [ryml::Node::default(); 16];
    let mut arena = [0u8; 128];
    let mut scratch_bytes = [0u8; 16];
    let mut scratch = Scratch::new(&mut scratch_bytes);
    let mut json = [0u8; 160];
    let outcome = to_fixed_json(&value, &mut nodes, &mut arena, &mut scratch, &mut json).unwrap();
    assert!(outcome.is_complete());
    let parsed: serde_json::Value = serde_json::from_slice(outcome.bytes).unwrap();
    assert_eq!(parsed["x"], 4);
    assert_eq!(parsed["label"], "fixed");
}

#[test]
fn multi_document_serialization_marks_later_documents() {
    assert_eq!(
        to_string_stream([&1, &2, &3]).unwrap(),
        "1\n---\n2\n---\n3\n"
    );
    assert_eq!(
        String::from_utf8(to_vec_stream([&"a", &"b"]).unwrap()).unwrap(),
        "a\n---\nb\n"
    );
    assert!(matches!(
        from_slice::<Vec<i32>>(b"1\n---\n2\n---\n3\n")
            .unwrap_err()
            .kind(),
        ErrorKind::MultipleDocuments
    ));
    assert_eq!(
        serde_ryml::from_slice_stream::<i32>(b"1\n---\n2\n---\n3\n").unwrap(),
        vec![1, 2, 3]
    );
}

#[test]
fn serialization_depth_limit_is_structured() {
    let options = WriteOptions {
        max_depth: 1,
        ..WriteOptions::default()
    };
    let error = to_string_with(&vec![vec![1]], options).unwrap_err();
    assert!(matches!(
        error.kind(),
        ErrorKind::DepthLimitExceeded { limit: 1 }
    ));
    assert_eq!(to_string_with(&vec![1], options).unwrap(), "- 1\n");
}

#[test]
fn control_characters_are_emitted_as_double_quoted_escapes() {
    let cases: &[&str] = &[
        "etl\x17\r\0\0v",
        "a\rb",
        "a\0b",
        "a\x7fb",
        "line1\r\nline2",
        "a\nb\rc",
        "\u{85}nel",
        "\u{2028}sep",
        "\u{2029}para",
    ];
    for profile in [Profile::Core, Profile::SerdeYaml] {
        let write = WriteOptions {
            profile,
            ..WriteOptions::default()
        };
        let read = ReadOptions {
            profile,
            ..ReadOptions::default()
        };
        for case in cases {
            let value = serde_yaml::Value::String((*case).to_string());
            let encoded = to_string_with(&value, write).unwrap();
            assert!(
                encoded.starts_with('"') && encoded.trim_end().ends_with('"'),
                "{case:?} must be double-quoted, got {encoded:?}"
            );
            let reparsed: serde_yaml::Value = from_str_with(&encoded, read).unwrap();
            assert_eq!(reparsed, value, "self round-trip failed for {case:?}");
            // serde_yaml 0.9 must accept the emission and agree on the value.
            let old: serde_yaml::Value = serde_yaml::from_str(&encoded).unwrap();
            assert_eq!(old, value, "serde_yaml mismatch for {case:?}: {encoded:?}");
        }
    }
}

#[test]
fn multiline_trailing_whitespace_round_trips_without_corrupting_following_scalars() {
    for profile in [Profile::Core, Profile::SerdeYaml] {
        let write = WriteOptions {
            profile,
            ..WriteOptions::default()
        };
        let read = ReadOptions {
            profile,
            ..ReadOptions::default()
        };
        for text in [" \n\n\n", "first  \nsecond\n"] {
            let value = (text.to_string(), 31_u8);
            let encoded = to_string_with(&value, write).unwrap();
            let reparsed: (String, u8) = from_str_with(&encoded, read).unwrap();
            assert_eq!(reparsed, value, "self round-trip failed: {encoded:?}");
            let old: (String, u8) = serde_yaml::from_str(&encoded).unwrap();
            assert_eq!(old, value, "serde_yaml mismatch: {encoded:?}");
        }
    }
}

#[test]
fn plain_unsafe_strings_are_quoted_as_keys_and_values() {
    let cases: &[&str] = &[
        " x",
        "x ",
        "- x",
        "a: b",
        "a #b",
        "!tag",
        "&anchor",
        "*alias",
        "? key",
        "[a]",
        "{a: b}",
        ": lead",
        "trailing: ",
        "a, b",
        "-",
        "#comment",
        "",
        "123",
        "null",
        "~",
    ];
    for profile in [Profile::Core, Profile::SerdeYaml] {
        let write = WriteOptions {
            profile,
            ..WriteOptions::default()
        };
        let read = ReadOptions {
            profile,
            ..ReadOptions::default()
        };
        for case in cases {
            let mut map = BTreeMap::new();
            map.insert((*case).to_string(), (*case).to_string());
            let value = serde_yaml::Value::Mapping(
                map.iter()
                    .map(|(k, v)| {
                        (
                            serde_yaml::Value::String(k.clone()),
                            serde_yaml::Value::String(v.clone()),
                        )
                    })
                    .collect(),
            );
            let encoded = to_string_with(&value, write).unwrap();
            let reparsed: serde_yaml::Value = from_str_with(&encoded, read).unwrap();
            assert_eq!(
                reparsed, value,
                "round-trip failed for key/value {case:?}: {encoded:?}"
            );
            let old: serde_yaml::Value = serde_yaml::from_str(&encoded).unwrap();
            assert_eq!(old, value, "serde_yaml mismatch for {case:?}: {encoded:?}");
        }
    }
}

#[test]
fn plain_scalars_use_the_same_presentation_as_serde_yaml() {
    // Scalars that YAML allows to be plain must not be quoted, including the
    // ones whose first byte is only an indicator when followed by whitespace.
    let cases = [
        "a#", "-foo", "?foo", ":foo", "a,b", "a[b", "a]b", "a{b", "a}b", "normal", "a b", "-",
        "- x", "? x", ": x", "---", "...", "---foo", "x:y", "x: y",
    ];
    for case in cases {
        let encoded = to_string(case).unwrap();
        let old = serde_yaml::to_string(case).unwrap();
        assert_eq!(encoded, old, "presentation mismatch for {case:?}");
        assert_eq!(from_str::<String>(&encoded).unwrap(), case);

        // The same presentation must be used for keys and sequence items.
        let map = BTreeMap::from([(case.to_string(), case.to_string())]);
        let encoded = to_string(&map).unwrap();
        let old = serde_yaml::to_string(&map).unwrap();
        assert_eq!(encoded, old, "key presentation mismatch for {case:?}");
        assert_eq!(from_str::<BTreeMap<String, String>>(&encoded).unwrap(), map);

        let sequence = vec![case.to_string()];
        let encoded = to_string(&sequence).unwrap();
        let old = serde_yaml::to_string(&sequence).unwrap();
        assert_eq!(encoded, old, "item presentation mismatch for {case:?}");
        assert_eq!(from_str::<Vec<String>>(&encoded).unwrap(), sequence);

        // The Unicode fallback path must agree with the ASCII fast path.
        let wide = format!("{case}é");
        let encoded = to_string(&wide).unwrap();
        let old = serde_yaml::to_string(&wide).unwrap();
        assert_eq!(encoded, old, "wide presentation mismatch for {wide:?}");
        assert_eq!(from_str::<String>(&encoded).unwrap(), wide);
    }
}

#[test]
fn generated_plain_scalars_round_trip_through_both_parsers() {
    // Scalars made only of YAML-significant bytes exercise every branch of
    // the plain-scalar planner. Whatever style is chosen, both ryml and
    // serde_yaml must read back exactly what was written.
    const ALPHABET: &[u8] = b"ab-?:#,.[]{} '\"\\\t";
    for len in 1..=3usize {
        let total = ALPHABET.len().pow(len as u32);
        for index in 0..total {
            let mut code = index;
            let mut bytes = Vec::with_capacity(len);
            for _ in 0..len {
                bytes.push(ALPHABET[code % ALPHABET.len()]);
                code /= ALPHABET.len();
            }
            let Ok(text) = std::str::from_utf8(&bytes) else {
                continue;
            };
            let value = text.to_string();
            let map = BTreeMap::from([("k".to_string(), value.clone())]);
            let encoded = to_string(&map).unwrap();
            assert_eq!(
                from_str::<BTreeMap<String, String>>(&encoded).unwrap(),
                map,
                "ryml read back something else for {value:?}: {encoded:?}"
            );
            assert_eq!(
                serde_yaml::from_str::<BTreeMap<String, String>>(&encoded).unwrap(),
                map,
                "serde_yaml read back something else for {value:?}: {encoded:?}"
            );
        }
    }
}

#[test]
fn flow_unsafe_scalars_survive_flow_style_emission() {
    // A scalar that claims an explicit plain style is emitted verbatim, and a
    // plain scalar inside a flow collection cannot contain `,[]{}`. Such
    // scalars must leave the style choice to the emitter.
    let cases = ["a,b", "a[b", "a]b", "a{b", "a}b", "key,with,commas"];
    for case in cases {
        let mut tree = to_tree(&BTreeMap::from([(case, case)])).unwrap();
        let root = tree.root();
        tree.set_container_style(root, ryml::NodeType::FLOW_SL);
        let encoded = ryml::emit_yaml_vec(&tree, root, ryml::EmitOptions::default()).unwrap();
        let text = String::from_utf8(encoded).unwrap();
        let reparsed: BTreeMap<String, String> = serde_yaml::from_str(&text).unwrap();
        assert_eq!(
            reparsed.get(case),
            Some(&case.to_string()),
            "flow emission lost {case:?}: {text:?}"
        );
    }
}

#[test]
fn multiline_keys_remain_a_structured_error() {
    let mut map = BTreeMap::new();
    map.insert("a\nb".to_string(), 1);
    let error = to_string(&map).unwrap_err();
    assert!(matches!(
        error.kind(),
        ErrorKind::Unsupported(serde_ryml::Unsupported::MultilineKey)
    ));
}

#[test]
fn serde_yaml_tagged_values_round_trip_as_yaml_tags() {
    use serde_yaml::value::{Tag, TaggedValue};
    let tagged = |name: &str, value: serde_yaml::Value| {
        serde_yaml::Value::Tagged(Box::new(TaggedValue {
            tag: Tag::new(name),
            value,
        }))
    };
    for profile in [Profile::Core, Profile::SerdeYaml] {
        let write = WriteOptions {
            profile,
            ..WriteOptions::default()
        };
        let read = ReadOptions {
            profile,
            ..ReadOptions::default()
        };
        // tagged scalar at the root
        let value = tagged("custom", serde_yaml::Value::String("x".into()));
        let encoded = to_string_with(&value, write).unwrap();
        assert_eq!(encoded, "!custom x\n");
        let reparsed: serde_yaml::Value = from_str_with(&encoded, read).unwrap();
        assert_eq!(reparsed, value);
        let old: serde_yaml::Value = serde_yaml::from_str(&encoded).unwrap();
        assert_eq!(old, value);
        // tagged sequence as a map value
        let mut mapping = serde_yaml::Mapping::new();
        mapping.insert(
            serde_yaml::Value::String("s".into()),
            tagged(
                "list",
                serde_yaml::Value::Sequence(vec![serde_yaml::Value::Number(1.into())]),
            ),
        );
        let value = serde_yaml::Value::Mapping(mapping);
        let encoded = to_string_with(&value, write).unwrap();
        let reparsed: serde_yaml::Value = from_str_with(&encoded, read).unwrap();
        assert_eq!(reparsed, value);
        let old: serde_yaml::Value = serde_yaml::from_str(&encoded).unwrap();
        assert_eq!(old, value);
        // a literal "!foo" single-key map stays a quoted key, not a tag
        let literal = serde_yaml::Value::Mapping(
            [(
                serde_yaml::Value::String("!foo".into()),
                serde_yaml::Value::String("x".into()),
            )]
            .into_iter()
            .collect(),
        );
        let encoded = to_string_with(&literal, write).unwrap();
        assert_eq!(encoded, "'!foo': x\n");
        let reparsed: serde_yaml::Value = from_str_with(&encoded, read).unwrap();
        assert_eq!(reparsed, literal);
    }
}
