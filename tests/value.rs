//! Tests for the owned and borrowed dynamic YAML values.
#![cfg(feature = "alloc")]
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::borrow::Cow;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_ryml::value::{BorrowedValue, Mapping, Tag, TaggedValue, Value};
use serde_ryml::{
    ReadOptions, WriteOptions, from_fixed_tree, from_str, from_str_with, from_tree_with,
    from_value, to_string, to_string_with, to_value,
};

fn reference(value: &Value) -> serde_yaml::Value {
    serde_yaml::to_value(value).unwrap()
}

fn assert_matches_serde_yaml(input: &str) {
    let expected = serde_yaml::from_str::<serde_yaml::Value>(input)
        .unwrap_or_else(|error| panic!("serde_yaml rejected {input:?}: {error}"));
    let actual: Value = from_str_with(input, ReadOptions::serde_yaml())
        .unwrap_or_else(|error| panic!("serde-ryml rejected {input:?}: {error}"));
    assert_eq!(reference(&actual), expected, "input: {input}");

    let encoded = to_string_with(&actual, WriteOptions::serde_yaml()).unwrap();
    let reparsed: Value = from_str_with(&encoded, ReadOptions::serde_yaml()).unwrap();
    assert_eq!(reparsed, actual, "round trip: {encoded}");
}

#[test]
fn yaml_variants_match_serde_yaml() {
    for input in [
        "null\n",
        "~\n",
        "true\n",
        "false\n",
        "0\n",
        "-42\n",
        "9223372036854775807\n",
        "18446744073709551615\n",
        "1.25\n",
        ".inf\n",
        "-.inf\n",
        ".nan\n",
        "plain text\n",
        "'010'\n",
        "[null, true, 3, text]\n",
        "first: 1\nsecond: two\nthird: [3]\n",
        "!!str 12\n",
        "!!int '12'\n",
        "!!bool true\n",
        "!!float 1.5\n",
        "!Thing scalar\n",
        "!Thing [first, second]\n",
        "!Thing {key: value}\n",
        "scalar: !Thing x\nsequence: !Thing [first]\nmapping: !Thing {k: v}\n",
        "!Key tagged: !Value payload\n",
        "# comment\nkey: 'single quoted' # another\n",
        "base: &base [one, two]\ncopy: *base\n",
    ] {
        assert_matches_serde_yaml(input);
    }
}

#[test]
fn tags_cover_scalars_containers_and_mapping_keys() {
    let value: Value =
        from_str("scalar: !S text\nsequence: !Q [one]\nmapping: !M {key: value}\n!K key: tagged\n")
            .unwrap();

    for (key, expected) in [("scalar", "S"), ("sequence", "Q"), ("mapping", "M")] {
        let Value::Tagged(tagged) = &value[key] else {
            panic!("missing tag on {key}");
        };
        assert_eq!(tagged.tag, expected);
    }
    let key = value
        .as_mapping()
        .unwrap()
        .keys()
        .find(|key| matches!(key, Value::Tagged(_)))
        .unwrap();
    let Value::Tagged(tagged) = key else {
        unreachable!()
    };
    assert_eq!(tagged.tag, "K");
    assert_eq!(tagged.value, "key");
}

#[test]
fn single_entry_mapping_with_tagged_null_key_round_trips() {
    let key = Value::Tagged(Box::new(TaggedValue {
        tag: Tag::new("Key"),
        value: Value::Null,
    }));
    let value = Value::Mapping(Mapping::from_iter([(key, Value::from("payload"))]));
    let encoded = to_string(&value).unwrap();
    assert_eq!(encoded, "!Key null: payload\n");
    assert_eq!(from_str::<Value>(&encoded).unwrap(), value);
}

#[test]
fn mapping_order_indexing_and_entries() {
    let mut mapping = Mapping::new();
    mapping.insert("z".into(), 0.into());
    mapping.insert("a".into(), 1.into());
    mapping.insert("z".into(), 2.into());
    assert_eq!(mapping.len(), 2);
    assert_eq!(
        mapping.keys().map(Value::as_str).collect::<Vec<_>>(),
        vec![Some("z"), Some("a")]
    );

    let mut value = Value::Mapping(mapping);
    assert_eq!(value["z"], 2);
    assert_eq!(value["a"], 1);
    assert!(value["missing"].is_null());
    value["new"] = Value::from("text");
    assert_eq!(value["new"], "text");

    let sequence = Value::from(vec![1, 2, 3]);
    assert_eq!(sequence[1], 2);
    assert!(sequence[9].is_null());
    assert!(sequence.get(1).is_some());
    assert!(sequence.get(9).is_none());

    let mapping = value.as_mapping_mut().unwrap();
    assert_eq!(mapping.shift_remove("z"), Some(Value::from(2)));
    assert_eq!(
        mapping.keys().map(Value::as_str).collect::<Vec<_>>(),
        vec![Some("a"), Some("new")]
    );
}

#[test]
fn to_value_and_from_value_cover_structs_enums_and_large_integers() {
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Record {
        name: String,
        values: Vec<i64>,
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    enum Example {
        Unit,
        Number(i64),
        Pair(i64, i64),
        Record { code: i32 },
    }

    let record = Record {
        name: "example".into(),
        values: vec![-2, 0, 7],
    };
    let dynamic = to_value(&record).unwrap();
    assert_eq!(from_value::<Record>(dynamic.clone()).unwrap(), record);
    assert_eq!(to_value(&dynamic).unwrap(), dynamic);

    for example in [
        Example::Unit,
        Example::Number(-4),
        Example::Pair(2, 3),
        Example::Record { code: 9 },
    ] {
        let dynamic = to_value(&example).unwrap();
        let expected = serde_yaml::to_value(&example).unwrap();
        assert_eq!(reference(&dynamic), expected);
        assert_eq!(from_value::<Example>(dynamic).unwrap(), example);
    }

    assert_eq!(to_value(i128::MAX).unwrap(), i128::MAX.to_string());
    assert_eq!(to_value(i128::MIN).unwrap(), i128::MIN.to_string());
    assert_eq!(to_value(u128::MAX).unwrap(), u128::MAX.to_string());
    assert_eq!(
        to_value(i128::from(i64::MAX) + 1).unwrap().as_u64(),
        Some(i64::MAX as u64 + 1)
    );
}

#[test]
fn literal_bang_keys_are_not_tags() {
    let map = BTreeMap::from([("!literal".to_string(), 7)]);
    let value = to_value(&map).unwrap();
    assert!(matches!(value, Value::Mapping(_)));
    assert_eq!(value["!literal"], 7);

    let tagged = Value::Tagged(Box::new(TaggedValue {
        tag: Tag::new("!literal"),
        value: Value::from(7),
    }));
    assert_eq!(to_value(&tagged).unwrap(), tagged);
    assert_eq!(to_string(&tagged).unwrap(), "!literal 7\n");
}

#[test]
fn borrowed_values_borrow_scalars_tags_and_keys_from_trees() {
    let tree =
        ryml::parse::parse_tree(b"text: borrowed\n!Key tagged: !Value [one]\nnumber: 3\n").unwrap();
    let value: BorrowedValue<'_> = from_tree_with(&tree, ReadOptions::serde_yaml()).unwrap();

    assert!(matches!(
        &value["text"],
        BorrowedValue::String(Cow::Borrowed("borrowed"))
    ));
    let tagged_key = value
        .as_mapping()
        .unwrap()
        .keys()
        .find(|key| matches!(key, BorrowedValue::Tagged(_)))
        .unwrap();
    let BorrowedValue::Tagged(key_tag) = tagged_key else {
        unreachable!()
    };
    assert!(matches!(key_tag.tag.as_str(), "Key"));
    assert!(matches!(
        key_tag.tag.clone().into_string(),
        Cow::Borrowed(_)
    ));
    assert_eq!(key_tag.value, "tagged");

    let BorrowedValue::Tagged(tagged_value) = &value[tagged_key.clone()] else {
        panic!("missing tagged value")
    };
    assert!(matches!(
        tagged_value.tag.clone().into_string(),
        Cow::Borrowed(_)
    ));
    let BorrowedValue::Sequence(sequence) = &tagged_value.value else {
        panic!("missing tagged sequence")
    };
    assert!(matches!(
        sequence[0],
        BorrowedValue::String(Cow::Borrowed("one"))
    ));

    let owned = value.into_owned();
    assert_eq!(owned["text"], "borrowed");
    assert_eq!(
        to_string(&owned).unwrap(),
        "text: borrowed\n!Key tagged: !Value\n  - one\nnumber: 3\n"
    );
}

#[test]
fn fixed_tree_values_borrow_from_source() {
    let mut source = *b"text: fixed\ntagged: !Value source\n";
    let mut nodes = [ryml::Node::default(); 16];
    let mut arena = [0u8; 256];
    let mut states = [ryml::parse::State::default(); 16];
    let mut tags = [ryml::parse::TagCacheEntry::default(); 4];
    let tree = ryml::FixedTree::new(&mut nodes, &mut arena).unwrap();
    let mut parser_scratch = ryml::parse::FixedParserScratch::new(&mut states, &mut tags);
    let tree = ryml::parse::parse_fixed_tree(tree, &mut source, &mut parser_scratch).unwrap();

    let value: BorrowedValue<'_> = from_fixed_tree(&tree, &source).unwrap();
    assert!(matches!(
        &value["text"],
        BorrowedValue::String(Cow::Borrowed("fixed"))
    ));
    let BorrowedValue::Tagged(tagged) = &value["tagged"] else {
        panic!("missing tag")
    };
    assert!(matches!(tagged.tag.clone().into_string(), Cow::Borrowed(_)));
    assert!(matches!(
        tagged.value,
        BorrowedValue::String(Cow::Borrowed("source"))
    ));
}

#[test]
fn borrowed_values_deserialize_into_borrowing_structs() {
    #[derive(Debug, Deserialize)]
    struct Document<'a> {
        text: &'a str,
        count: u8,
    }

    let tree = ryml::parse::parse_tree(b"text: source\ncount: 4\n").unwrap();
    let value: BorrowedValue<'_> = serde_ryml::from_tree(&tree).unwrap();
    let document = Document::deserialize(&value).unwrap();
    assert_eq!(document.text, "source");
    assert_eq!(document.count, 4);
}
