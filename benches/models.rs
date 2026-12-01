use std::collections::BTreeMap;
use std::fmt;
use std::fmt::Write as _;

use serde::de::{EnumAccess, MapAccess, SeqAccess, VariantAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub name: String,
    pub enabled: bool,
    pub workers: u32,
    pub threshold: f64,
    pub endpoints: Vec<Endpoint>,
    pub labels: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
    pub path: Option<String>,
    pub weights: Vec<f32>,
}

pub const CONFIG_YAML: &str = r#"name: edge-cache
enabled: true
workers: 16
threshold: 0.875
endpoints:
  - host: alpha.internal
    port: 8080
    path: /v1
    weights: [0.25, 0.5, 1.0]
  - host: beta.internal
    port: 9090
    path: null
    weights: [1.5, 2.0]
labels:
  - [environment, production]
  - [region, eu-west]
  - [owner, runtime]
"#;

pub fn config() -> Config {
    Config {
        name: "edge-cache".into(),
        enabled: true,
        workers: 16,
        threshold: 0.875,
        endpoints: vec![
            Endpoint {
                host: "alpha.internal".into(),
                port: 8080,
                path: Some("/v1".into()),
                weights: vec![0.25, 0.5, 1.0],
            },
            Endpoint {
                host: "beta.internal".into(),
                port: 9090,
                path: None,
                weights: vec![1.5, 2.0],
            },
        ],
        labels: vec![
            ("environment".into(), "production".into()),
            ("region".into(), "eu-west".into()),
            ("owner".into(), "runtime".into()),
        ],
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub id: u32,
    pub name: String,
    pub enabled: bool,
    pub score: f64,
    pub tags: Vec<String>,
    pub alias: Option<String>,
}

pub fn records(count: usize) -> Vec<Record> {
    (0..count)
        .map(|index| Record {
            id: index as u32,
            name: format!("record-{index:05}"),
            enabled: index % 3 != 0,
            score: (index as f64 * 0.125) + 0.5,
            tags: vec!["alpha".into(), format!("group-{}", index % 17)],
            alias: (index % 4 == 0).then(|| format!("alias-{index:05}")),
        })
        .collect()
}

fn write_record(output: &mut String, record: &Record, indent: &str) {
    write!(
        output,
        "{indent}id: {}\n{indent}name: {}\n{indent}enabled: {}\n{indent}score: {:?}\n{indent}tags: [alpha, group-{}]\n",
        record.id,
        record.name,
        record.enabled,
        record.score,
        record.id % 17,
    )
    .unwrap();
    match &record.alias {
        Some(alias) => writeln!(output, "{indent}alias: {alias}").unwrap(),
        None => writeln!(output, "{indent}alias: null").unwrap(),
    }
}

pub fn records_yaml(records: &[Record]) -> String {
    let mut output = String::with_capacity(records.len() * 140);
    for record in records {
        output.push_str("-\n");
        write_record(&mut output, record, "  ");
    }
    output
}

pub fn stream_yaml(records: &[Record]) -> String {
    let mut output = String::with_capacity(records.len() * 150);
    for record in records {
        output.push_str("---\n");
        write_record(&mut output, record, "");
    }
    output
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextDocument {
    pub title: String,
    pub body: String,
}

pub fn text_documents(count: usize) -> Vec<TextDocument> {
    (0..count)
        .map(|index| TextDocument {
            title: format!("Document {index:04}"),
            body: format!(
                "Heading {index}\nA line with trailing space. \n\n  an indented line\nLast line"
            ),
        })
        .collect()
}

pub fn text_yaml(documents: &[TextDocument]) -> String {
    let mut output = String::with_capacity(documents.len() * 180);
    for document in documents {
        writeln!(output, "- title: {}", document.title).unwrap();
        output.push_str("  body: |-\n");
        for line in document.body.split('\n') {
            if line.is_empty() {
                output.push('\n');
            } else {
                writeln!(output, "    {line}").unwrap();
            }
        }
    }
    output
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocationRecord {
    #[serde(rename = "MessageID")]
    pub message_id: String,
    #[serde(rename = "ShowLevel")]
    pub show_level: u32,
    #[serde(rename = "Translate")]
    pub translate: Coordinates,
    #[serde(rename = "Type")]
    pub kind: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Coordinates {
    #[serde(rename = "X")]
    pub x: f64,
    #[serde(rename = "Y")]
    pub y: f64,
    #[serde(rename = "Z")]
    pub z: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Aamp {
    pub version: u32,
    #[serde(rename = "type")]
    pub kind: String,
    pub param_root: AampRoot,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AampRoot {
    pub objects: BTreeMap<String, BTreeMap<String, NeutralValue>>,
    pub lists: BTreeMap<String, NeutralValue>,
}

/// A backend-neutral value for AAMP's tag-rich YAML. YAML tags are accepted
/// through `visit_enum`; their labels are deliberately outside this comparison.
#[derive(Debug, Clone, PartialEq)]
pub enum NeutralValue {
    Null,
    Bool(bool),
    Number(serde_json::Number),
    String(String),
    Sequence(Vec<Self>),
    Mapping(BTreeMap<String, Self>),
}

impl<'de> Deserialize<'de> for NeutralValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(NeutralVisitor)
    }
}

struct NeutralVisitor;

impl<'de> Visitor<'de> for NeutralVisitor {
    type Value = NeutralValue;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a YAML value")
    }

    fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E> {
        Ok(NeutralValue::Bool(value))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E> {
        Ok(NeutralValue::Number(value.into()))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E> {
        Ok(NeutralValue::Number(value.into()))
    }

    fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E>
    where
        E: serde::de::Error,
    {
        serde_json::Number::from_f64(value)
            .map(NeutralValue::Number)
            .ok_or_else(|| E::custom("non-finite float in AAMP fixture"))
    }

    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
        Ok(NeutralValue::String(value.to_owned()))
    }

    fn visit_string<E>(self, value: String) -> Result<Self::Value, E> {
        Ok(NeutralValue::String(value))
    }

    fn visit_none<E>(self) -> Result<Self::Value, E> {
        Ok(NeutralValue::Null)
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(NeutralValue::Null)
    }

    fn visit_some<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        NeutralValue::deserialize(deserializer)
    }

    fn visit_newtype_struct<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        NeutralValue::deserialize(deserializer)
    }

    fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut values = Vec::with_capacity(sequence.size_hint().unwrap_or(0));
        while let Some(value) = sequence.next_element()? {
            values.push(value);
        }
        Ok(NeutralValue::Sequence(values))
    }

    fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        let mut values = BTreeMap::new();
        while let Some((key, value)) = map.next_entry::<String, NeutralValue>()? {
            values.insert(key, value);
        }
        Ok(NeutralValue::Mapping(values))
    }

    fn visit_enum<A>(self, data: A) -> Result<Self::Value, A::Error>
    where
        A: EnumAccess<'de>,
    {
        let (_tag, variant) = data.variant::<String>()?;
        variant.newtype_variant()
    }
}
