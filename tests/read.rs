//! Integration tests for tree-backed deserialization.
#![cfg(feature = "alloc")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fmt;

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer};
use serde_ryml::{
    DuplicateKeyPolicy, ErrorKind, ReadOptions, ReferencePolicy, Scratch, from_fixed_tree,
    from_slice_stream, from_slice_with, from_str, from_str_with, from_tree, from_tree_with_scratch,
};

#[derive(Debug, Deserialize, PartialEq)]
struct Flattened {
    name: String,
    #[serde(flatten)]
    extra: BTreeMap<String, i64>,
}

#[derive(Debug, Deserialize, PartialEq)]
struct Borrowed<'a> {
    text: &'a str,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(tag = "kind")]
enum Internal {
    Number { value: i32 },
    Text { value: String },
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(tag = "type", content = "data")]
enum Adjacent {
    Number(i32),
    Pair(i32, i32),
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(untagged)]
enum Untagged {
    Integer(i64),
    Text(String),
    Pair(Vec<i32>),
}

#[derive(Debug, Deserialize, PartialEq)]
enum Tagged {
    #[serde(rename = "text")]
    Text(String),
    #[serde(rename = "control")]
    Control {
        code: i32,
    },
    #[serde(rename = "pair")]
    Pair(i32, i32),
    Unit,
}

#[derive(Debug, PartialEq)]
enum AnyScalar {
    Null,
    Bool(bool),
    I64(i64),
    U64(u64),
    I128(i128),
    U128(u128),
    F64(f64),
    String(String),
}

struct AnyScalarVisitor;

impl<'de> Visitor<'de> for AnyScalarVisitor {
    type Value = AnyScalar;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a scalar")
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(AnyScalar::Null)
    }

    fn visit_none<E>(self) -> Result<Self::Value, E> {
        Ok(AnyScalar::Null)
    }

    fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E> {
        Ok(AnyScalar::Bool(value))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E> {
        Ok(AnyScalar::I64(value))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E> {
        Ok(AnyScalar::U64(value))
    }

    fn visit_i128<E>(self, value: i128) -> Result<Self::Value, E> {
        Ok(AnyScalar::I128(value))
    }

    fn visit_u128<E>(self, value: u128) -> Result<Self::Value, E> {
        Ok(AnyScalar::U128(value))
    }

    fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E> {
        Ok(AnyScalar::F64(value))
    }

    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(AnyScalar::String(value.to_owned()))
    }

    fn visit_borrowed_str<E>(self, value: &'de str) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        self.visit_str(value)
    }

    fn visit_string<E>(self, value: String) -> Result<Self::Value, E> {
        Ok(AnyScalar::String(value))
    }
}

impl<'de> Deserialize<'de> for AnyScalar {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(AnyScalarVisitor)
    }
}

#[derive(Debug, Deserialize, PartialEq)]
struct Item {
    a: i32,
    #[serde(default)]
    b: i32,
}

#[derive(Debug, Deserialize, PartialEq)]
struct Aliases {
    base: Item,
    copy: Item,
}

#[derive(Debug, Deserialize, PartialEq)]
struct Merged {
    defaults: Item,
    result: Item,
}

struct BorrowedBytes<'a>(&'a [u8]);

struct BorrowedBytesVisitor<'a>(std::marker::PhantomData<&'a ()>);

impl<'de: 'a, 'a> Visitor<'de> for BorrowedBytesVisitor<'a> {
    type Value = BorrowedBytes<'a>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("borrowed bytes")
    }

    fn visit_borrowed_bytes<E>(self, value: &'de [u8]) -> Result<Self::Value, E> {
        Ok(BorrowedBytes(value))
    }
}

impl<'de: 'a, 'a> Deserialize<'de> for BorrowedBytes<'a> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_bytes(BorrowedBytesVisitor(std::marker::PhantomData))
    }
}

#[derive(Deserialize)]
#[serde(bound(deserialize = "'de: 'a"))]
struct TwoBinary<'a> {
    first: BorrowedBytes<'a>,
    second: BorrowedBytes<'a>,
}

#[test]
fn structs_flatten_and_borrowed_strings() {
    let value: Flattened = from_str("name: Caleb\ncount: 2\nother: -3\n").unwrap();
    assert_eq!(
        value,
        Flattened {
            name: "Caleb".into(),
            extra: BTreeMap::from([("count".into(), 2), ("other".into(), -3)]),
        }
    );

    let tree = ryml::parse::parse_tree(b"text: borrowed\n").unwrap();
    let value: Borrowed<'_> = from_tree(&tree).unwrap();
    assert_eq!(value.text, "borrowed");
}

#[test]
fn internally_adjacently_and_untagged_enums() {
    assert_eq!(
        from_str::<Internal>("kind: Number\nvalue: 4\n").unwrap(),
        Internal::Number { value: 4 }
    );
    assert_eq!(
        from_str::<Adjacent>("type: Pair\ndata: [3, 5]\n").unwrap(),
        Adjacent::Pair(3, 5)
    );
    assert_eq!(from_str::<Untagged>("42").unwrap(), Untagged::Integer(42));
    assert_eq!(
        from_str::<Untagged>("hello").unwrap(),
        Untagged::Text("hello".into())
    );
    assert_eq!(
        from_str::<Untagged>("[1, 2]").unwrap(),
        Untagged::Pair(vec![1, 2])
    );
}

#[test]
fn yaml_tag_and_external_map_enum_forms() {
    assert_eq!(
        from_str::<Tagged>("!text hello").unwrap(),
        Tagged::Text("hello".into())
    );
    assert_eq!(
        from_str::<Tagged>("!control {code: 7}").unwrap(),
        Tagged::Control { code: 7 }
    );
    assert_eq!(
        from_str::<Tagged>("!pair [8, 9]").unwrap(),
        Tagged::Pair(8, 9)
    );
    assert_eq!(from_str::<Tagged>("Unit").unwrap(), Tagged::Unit);
    assert_eq!(
        from_str::<Tagged>("text: hello").unwrap(),
        Tagged::Text("hello".into())
    );
    assert_eq!(
        from_str::<Tagged>("control: {code: 10}").unwrap(),
        Tagged::Control { code: 10 }
    );
    assert_eq!(from_str::<Tagged>("Unit: null").unwrap(), Tagged::Unit);
    assert!(from_str::<Tagged>("text: a\nUnit: null\n").is_err());
}

#[test]
fn local_tags_are_ignored_for_typed_non_enum_values() {
    #[derive(Deserialize, PartialEq, Debug)]
    struct Value {
        number: i32,
    }
    assert_eq!(
        from_str::<Value>("!custom {number: 3}").unwrap(),
        Value { number: 3 }
    );
    assert_eq!(from_str::<i32>("!custom 4").unwrap(), 4);
    assert_eq!(
        from_str::<Option<Tagged>>("!text hello").unwrap(),
        Some(Tagged::Text("hello".into()))
    );
}

#[test]
fn non_specific_tag_is_not_an_enum_tag() {
    assert_eq!(from_str::<String>("! 123").unwrap(), "123");
    assert_eq!(from_str::<Vec<i32>>("! [1, 2]").unwrap(), vec![1, 2]);
    let map: BTreeMap<String, i32> = from_str("! {a: 1}").unwrap();
    assert_eq!(map.get("a"), Some(&1));
    assert_eq!(from_str::<Tagged>("! Unit").unwrap(), Tagged::Unit);
    assert_eq!(
        from_str::<AnyScalar>("! 123").unwrap(),
        AnyScalar::String("123".into())
    );
}

#[test]
fn standard_container_tags_must_agree() {
    assert_eq!(from_str::<Vec<i32>>("!!seq [1, 2]").unwrap(), vec![1, 2]);
    assert!(from_str::<Vec<i32>>("!!map {a: 1}").is_err());
    assert!(from_str::<BTreeMap<String, i32>>("!!str {a: 1}").is_err());
    assert!(from_str::<AnyScalar>("!!seq scalar").is_err());
    assert!(from_str::<String>("!!map scalar").is_err());
}

#[test]
fn duplicate_key_policies_are_schema_aware() {
    let input = "1: first\n0x1: second\n2: third\n";
    let options = |duplicate_keys| ReadOptions {
        duplicate_keys,
        ..ReadOptions::default()
    };
    let error = from_str_with::<BTreeMap<i64, String>>(input, options(DuplicateKeyPolicy::Error))
        .unwrap_err();
    assert!(matches!(error.kind(), ErrorKind::DuplicateKey));
    let first: BTreeMap<i64, String> =
        from_str_with(input, options(DuplicateKeyPolicy::FirstWins)).unwrap();
    assert_eq!(first.get(&1).map(String::as_str), Some("first"));
    let last: BTreeMap<i64, String> =
        from_str_with(input, options(DuplicateKeyPolicy::LastWins)).unwrap();
    assert_eq!(last.get(&1).map(String::as_str), Some("second"));

    let distinct: serde_yaml::Mapping = from_str_with(
        "1: number\n'1': string\n",
        options(DuplicateKeyPolicy::Error),
    )
    .unwrap();
    assert_eq!(distinct.len(), 2);

    #[derive(Deserialize)]
    #[allow(dead_code)]
    struct DuplicateField {
        value: i32,
    }
    assert!(from_str::<DuplicateField>("value: 1\nvalue: 2\n").is_err());
}

#[test]
fn core_and_serde_yaml_scalar_matrix() {
    let legacy = ReadOptions::serde_yaml();
    assert!(from_str::<String>("123").is_err());
    assert_eq!(from_str_with::<String>("123", legacy).unwrap(), "123");
    assert_eq!(from_str_with::<String>("null", legacy).unwrap(), "null");
    assert!(from_str::<i32>("'123'").is_err());
    assert!(from_str_with::<i32>("'123'", legacy).is_err());
    assert_eq!(from_str::<i32>("!!int '123'").unwrap(), 123);
    assert_eq!(from_str::<i32>("0x10").unwrap(), 16);
    assert_eq!(from_str::<i32>("0o10").unwrap(), 8);
    assert!(from_str::<i32>("0b10").is_err());
    assert_eq!(from_str_with::<i32>("0b10", legacy).unwrap(), 2);
    assert_eq!(from_str::<i32>("010").unwrap(), 10);
    assert!(from_str_with::<i32>("010", legacy).is_err());
    assert_eq!(from_str_with::<String>("010", legacy).unwrap(), "010");
    assert!(from_str::<bool>("yes").is_err());
    assert!(from_str::<bool>("Yes").is_err());
    assert!(from_str::<bool>("TRUE").unwrap());
    assert!(from_str::<String>("!!timestamp today").is_err());
    assert_eq!(
        from_str_with::<String>("!!timestamp today", legacy).unwrap(),
        "today"
    );
}

#[test]
fn deserialize_any_integer_widths_follow_profile() {
    assert_eq!(from_str::<AnyScalar>("1").unwrap(), AnyScalar::I64(1));
    assert_eq!(
        from_str_with::<AnyScalar>("1", ReadOptions::serde_yaml()).unwrap(),
        AnyScalar::U64(1)
    );
    assert_eq!(
        from_str_with::<AnyScalar>("-1", ReadOptions::serde_yaml()).unwrap(),
        AnyScalar::I64(-1)
    );
    assert_eq!(
        from_str::<AnyScalar>("9223372036854775808").unwrap(),
        AnyScalar::U64(9_223_372_036_854_775_808)
    );
}

#[test]
fn integer_128_bounds_and_overflow_are_checked() {
    assert_eq!(
        from_str::<u128>(u128::MAX.to_string().as_str()).unwrap(),
        u128::MAX
    );
    assert_eq!(
        from_str::<i128>(i128::MIN.to_string().as_str()).unwrap(),
        i128::MIN
    );
    assert!(from_str::<u128>("340282366920938463463374607431768211456").is_err());
    assert!(from_str::<i128>("-170141183460469231731687303715884105729").is_err());
    assert!(from_str::<u8>("256").is_err());
    assert!(from_str::<i8>("-129").is_err());
}

#[test]
fn serde_yaml_typed_floats_accept_integer_lexemes() {
    let options = ReadOptions::serde_yaml();
    assert_eq!(from_str_with::<f64>("1", options).unwrap(), 1.0);
    assert_eq!(from_str_with::<f32>("-2", options).unwrap(), -2.0);
    assert!(from_str_with::<f64>("'1'", options).is_err());
    assert_eq!(from_str_with::<f64>("!!float '1'", options).unwrap(), 1.0);
    assert!(from_str::<f64>("1").is_err());
}

#[test]
fn empty_scalars_and_single_document_rules() {
    assert!(from_str::<Option<i32>>("").is_err());
    assert_eq!(from_str::<Option<i32>>("null").unwrap(), None);
    assert_eq!(from_str::<Option<i32>>("~").unwrap(), None);
    assert_eq!(
        from_str_with::<Vec<i32>>("---\n", ReadOptions::serde_yaml()).unwrap(),
        Vec::<i32>::new()
    );
    let empty: BTreeMap<String, i32> = from_str_with("---\n", ReadOptions::serde_yaml()).unwrap();
    assert!(empty.is_empty());
    assert!(matches!(
        from_str::<i32>("--- 1\n--- 2\n").unwrap_err().kind(),
        ErrorKind::MultipleDocuments
    ));
    assert_eq!(
        from_slice_stream::<i32>(b"--- 1\n--- 2\n").unwrap(),
        vec![1, 2]
    );
}

#[test]
fn owned_aliases_and_merges_resolve_but_reject_policy_works() {
    let aliases = "base: &base {a: 1, b: 2}\ncopy: *base\n";
    let value: Aliases = from_str(aliases).unwrap();
    assert_eq!(value.base, value.copy);
    let reject = ReadOptions {
        references: ReferencePolicy::Reject,
        ..ReadOptions::default()
    };
    assert!(matches!(
        from_str_with::<Aliases>(aliases, reject)
            .unwrap_err()
            .kind(),
        ErrorKind::Reference(_)
    ));

    let merged = "defaults: &defaults {a: 1, b: 2}\nresult: {<<: *defaults, b: 3}\n";
    let value: Merged = from_str(merged).unwrap();
    assert_eq!(value.result, Item { a: 1, b: 3 });
}

#[test]
fn multi_document_references_never_use_whole_stream_resolution() {
    let error = from_slice_stream::<Item>(b"--- &a {a: 1}\n--- *a\n").unwrap_err();
    assert!(matches!(error.kind(), ErrorKind::Reference(_)));
}

#[test]
fn binary_borrows_scratch_and_integer_sequences_stay_sequences() {
    let tree = ryml::parse::parse_tree(b"first: !!binary Zm9v\nsecond: !!binary YmFy\n").unwrap();
    let mut storage = [0u8; 32];
    let mut scratch = Scratch::new(&mut storage);
    let decoded: TwoBinary<'_> = from_tree_with_scratch(&tree, &mut scratch).unwrap();
    assert_eq!(decoded.first.0, b"foo");
    assert_eq!(decoded.second.0, b"bar");
    assert_eq!(from_str::<Vec<u8>>("[1, 2, 255]").unwrap(), vec![1, 2, 255]);
    let raw = ryml::parse::parse_tree(b"abc").unwrap();
    assert!(
        serde_ryml::from_tree_with::<BorrowedBytes<'_>>(&raw, ReadOptions::serde_yaml()).is_err()
    );
}

#[test]
fn invalid_utf8_is_rejected_at_text_boundary() {
    let mut tree = ryml::Tree::new().unwrap();
    tree.to_val(tree.root(), &[0xff, b'a']).unwrap();
    let error = from_tree::<String>(&tree).unwrap_err();
    assert!(matches!(error.kind(), ErrorKind::InvalidUtf8));
}

#[test]
fn depth_and_input_limits_are_enforced() {
    let options = ReadOptions {
        limits: serde_ryml::ReadLimits {
            max_depth: 1,
            ..ReadOptions::default().limits
        },
        ..ReadOptions::default()
    };
    assert!(matches!(
        from_str_with::<Vec<Vec<i32>>>("[[1]]", options)
            .unwrap_err()
            .kind(),
        ErrorKind::DepthLimitExceeded { limit: 1 }
    ));
    let options = ReadOptions {
        limits: serde_ryml::ReadLimits {
            max_input_size: 2,
            ..ReadOptions::default().limits
        },
        ..ReadOptions::default()
    };
    assert!(matches!(
        from_slice_with::<i32>(b"123", options).unwrap_err().kind(),
        ErrorKind::InputLimitExceeded { limit: 2 }
    ));
}

#[test]
fn fixed_tree_parse_and_deserialize() {
    let mut source = *b"text: fixed\n";
    let mut nodes = [ryml::Node::default(); 16];
    let mut arena = [0u8; 256];
    let mut states = [ryml::parse::State::default(); 16];
    let mut tags = [ryml::parse::TagCacheEntry::default(); 4];
    let tree = ryml::FixedTree::new(&mut nodes, &mut arena).unwrap();
    let mut parser_scratch = ryml::parse::FixedParserScratch::new(&mut states, &mut tags);
    let tree = ryml::parse::parse_fixed_tree(tree, &mut source, &mut parser_scratch).unwrap();
    let value: Borrowed<'_> = from_fixed_tree(&tree, &source).unwrap();
    assert_eq!(value.text, "fixed");
}

#[cfg(feature = "std")]
#[test]
fn reader_entry_point() {
    let value: Item = serde_ryml::from_reader(&b"a: 3\nb: 4\n"[..]).unwrap();
    assert_eq!(value, Item { a: 3, b: 4 });
}
