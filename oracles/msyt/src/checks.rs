use crate::model::{Content, MsbtInfo, Msyt};
use anyhow::{Context, Result, anyhow, bail};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_ryml::{ReadOptions, WriteOptions};
use std::fmt::Debug;

pub struct Comparison {
    pub old: Msyt,
    pub new: Msyt,
    pub new_yaml: String,
    /// YAML accepted by the old binary for create/import checks.
    pub old_yaml: Vec<u8>,
}

/// Serialize only the outer `Content` enum with YAML tags. Nested enums use
/// singleton maps, which is the mixed form MSYT 1.4.0 accepts both for create
/// and for its import fallback.
#[derive(Serialize)]
struct MixedMsyt<'a> {
    #[serde(flatten)]
    msbt: &'a MsbtInfo,
    entries: IndexMap<String, MixedEntry<'a>>,
}

#[derive(Serialize)]
struct MixedEntry<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    attributes: Option<&'a String>,
    contents: Vec<MixedContent<'a>>,
}

struct MixedContent<'a>(&'a Content);

impl Serialize for MixedContent<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serde_ryml::with::yaml_tag::serialize(self.0, serializer)
    }
}

fn new_write_msyt(value: &Msyt, context: &str) -> Result<String> {
    let entries = value
        .entries
        .iter()
        .map(|(label, entry)| {
            (
                label.clone(),
                MixedEntry {
                    attributes: entry.attributes.as_ref(),
                    contents: entry
                        .contents
                        .iter()
                        .map(|content| MixedContent(content))
                        .collect(),
                },
            )
        })
        .collect();
    let mixed = MixedMsyt {
        msbt: &value.msbt,
        entries,
    };
    serde_ryml::to_string_with(&mixed, WriteOptions::default())
        .map_err(|error| anyhow!("{context}: serde_ryml MSYT write failed: {error}"))
}

pub fn old_read<T: DeserializeOwned>(bytes: &[u8], context: &str) -> Result<T> {
    serde_yaml::from_slice(bytes)
        .map_err(|error| anyhow!("{context}: serde_yaml read failed: {error}"))
}

pub fn new_read<T: DeserializeOwned>(bytes: &[u8], context: &str) -> Result<T> {
    serde_ryml::from_slice_with(bytes, ReadOptions::serde_yaml())
        .map_err(|error| anyhow!("{context}: serde_ryml read failed: {error}"))
}

pub fn old_singleton_read<T: DeserializeOwned>(bytes: &[u8], context: &str) -> Result<T> {
    let deserializer = serde_yaml::Deserializer::from_slice(bytes);
    serde_yaml::with::singleton_map_recursive::deserialize(deserializer).map_err(|error| {
        anyhow!("{context}: serde_yaml singleton_map_recursive read failed: {error}")
    })
}

pub fn old_singleton_write<T: Serialize>(value: &T, context: &str) -> Result<String> {
    let mut bytes = Vec::new();
    let mut serializer = serde_yaml::Serializer::new(&mut bytes);
    serde_yaml::with::singleton_map_recursive::serialize(value, &mut serializer).map_err(
        |error| anyhow!("{context}: serde_yaml singleton_map_recursive write failed: {error}"),
    )?;
    String::from_utf8(bytes).context("serde_yaml emitted non-UTF-8 singleton-map YAML")
}

pub fn new_write<T: Serialize>(value: &T, context: &str) -> Result<String> {
    serde_ryml::to_string_with(value, WriteOptions::serde_yaml())
        .map_err(|error| anyhow!("{context}: serde_ryml write failed: {error}"))
}

/// Full corpus comparison. This never treats a new-to-new roundtrip as proof.
pub fn compare_msyt(bytes: &[u8], context: &str) -> Result<Comparison> {
    let old: Msyt = old_read(bytes, context)?;
    let new: Msyt = new_read(bytes, context)?;
    ensure_msyt_equal(&old, &new, &format!("{context}: direct typed comparison"))?;

    // MSYT's import command uses singleton_map_recursive as a fallback for
    // externally tagged maps, not for the normal YAML-tag corpus spelling.
    // Produce that alternate representation with the old implementation.
    let singleton_yaml = old_singleton_write(&old, context)?;
    let old_singleton: Msyt = old_singleton_read(singleton_yaml.as_bytes(), context)?;
    let new_singleton: Msyt = new_read(singleton_yaml.as_bytes(), context)?;
    ensure_msyt_equal(
        &old_singleton,
        &new_singleton,
        &format!("{context}: singleton_map_recursive typed comparison"),
    )?;
    ensure_msyt_equal(
        &old,
        &old_singleton,
        &format!("{context}: old singleton-map conversion"),
    )?;

    let new_yaml = new_write_msyt(&new, context)?;
    let old_reparsed: Msyt = old_read(new_yaml.as_bytes(), &format!("{context}: new YAML"))?;
    ensure_msyt_equal(
        &old,
        &old_reparsed,
        &format!("{context}: old model rejected or changed new YAML"),
    )?;

    Ok(Comparison {
        old,
        new,
        new_yaml,
        old_yaml: bytes.to_vec(),
    })
}

/// Singleton-map form is intentionally read through MSYT's actual old fallback.
pub fn compare_msyt_singleton(bytes: &[u8], context: &str) -> Result<Comparison> {
    let old: Msyt = old_singleton_read(bytes, context)?;
    let new: Msyt = new_read(bytes, context)?;
    ensure_msyt_equal(
        &old,
        &new,
        &format!("{context}: singleton-map typed comparison"),
    )?;
    let new_yaml = new_write_msyt(&new, context)?;
    let old_reparsed: Msyt = old_read(new_yaml.as_bytes(), &format!("{context}: new YAML"))?;
    ensure_msyt_equal(
        &old,
        &old_reparsed,
        &format!("{context}: new YAML acceptance"),
    )?;
    Ok(Comparison {
        old,
        new,
        new_yaml,
        old_yaml: bytes.to_vec(),
    })
}

/// Fallback for original MSYT files that MSYT 1.4.0 itself cannot read (for
/// example, a local enum tag nested in an internally tagged control). The
/// original MSBT is the authoritative old input in that case.
pub fn compare_msyt_msbt(msbt: &[u8], context: &str) -> Result<Comparison> {
    let old = Msyt::from_msbt_bytes(msbt)
        .map_err(|error| anyhow!("{context}: old MSBT-derived model failed: {error:#}"))?;
    let new_yaml = new_write_msyt(&old, context)?;
    let new: Msyt = new_read(new_yaml.as_bytes(), &format!("{context}: MSBT-derived YAML"))?;
    ensure_msyt_equal(&old, &new, &format!("{context}: MSBT-derived typed comparison"))?;
    let old_reparsed: Msyt = old_read(new_yaml.as_bytes(), &format!("{context}: new YAML"))?;
    ensure_msyt_equal(
        &old,
        &old_reparsed,
        &format!("{context}: old acceptance of MSBT-derived YAML"),
    )?;
    Ok(Comparison {
        old,
        new,
        new_yaml: new_yaml.clone(),
        old_yaml: new_yaml.into_bytes(),
    })
}

fn ensure_msyt_equal(old: &Msyt, new: &Msyt, context: &str) -> Result<()> {
    if old == new {
        return Ok(());
    }
    if old.msbt != new.msbt {
        bail!(
            "{context}: MSBT metadata differs\nold: {:#?}\nnew: {:#?}",
            old.msbt,
            new.msbt
        );
    }
    if old.entries.len() != new.entries.len() {
        bail!(
            "{context}: entry count differs (old {}, new {})",
            old.entries.len(),
            new.entries.len()
        );
    }
    for (index, ((old_key, old_entry), (new_key, new_entry))) in
        old.entries.iter().zip(&new.entries).enumerate()
    {
        if old_key != new_key {
            bail!("{context}: entry key {index} differs ({old_key:?} versus {new_key:?})");
        }
        if old_entry.attributes != new_entry.attributes {
            bail!(
                "{context}: attributes differ for {old_key}\nold: {:?}\nnew: {:?}",
                old_entry.attributes,
                new_entry.attributes
            );
        }
        if old_entry.contents != new_entry.contents {
            let content_difference = old_entry
                .contents
                .iter()
                .zip(&new_entry.contents)
                .position(|(left, right)| left != right);
            bail!(
                "{context}: contents differ for {old_key} at {:?}\nold: {:#?}\nnew: {:#?}",
                content_difference,
                old_entry.contents,
                new_entry.contents
            );
        }
    }
    bail!("{context}: typed values differ (entry ordering or length mismatch)")
}

fn compare_direct<T>(bytes: &[u8], context: &str) -> Result<()>
where
    T: DeserializeOwned + Serialize + PartialEq + Debug,
{
    let old: T = old_read(bytes, context)?;
    let new: T = new_read(bytes, context)?;
    ensure_equal(&old, &new, &format!("{context}: direct typed comparison"))?;
    let new_yaml = new_write(&new, context)?;
    let old_reparsed: T = old_read(new_yaml.as_bytes(), &format!("{context}: new YAML"))?;
    ensure_equal(
        &old,
        &old_reparsed,
        &format!("{context}: old acceptance of new YAML"),
    )
}

fn compare_singleton<T>(bytes: &[u8], context: &str) -> Result<()>
where
    T: DeserializeOwned + Serialize + PartialEq + Debug,
{
    let old: T = old_singleton_read(bytes, context)?;
    let new: T = new_read(bytes, context)?;
    ensure_equal(
        &old,
        &new,
        &format!("{context}: singleton-map typed comparison"),
    )?;
    let new_yaml = new_write(&new, context)?;
    let old_reparsed: T = old_read(new_yaml.as_bytes(), &format!("{context}: new YAML"))?;
    ensure_equal(
        &old,
        &old_reparsed,
        &format!("{context}: old acceptance of new YAML"),
    )
}

fn ensure_equal<T: PartialEq + Debug>(old: &T, new: &T, context: &str) -> Result<()> {
    if old == new {
        Ok(())
    } else {
        bail!("{context}\nold: {old:#?}\nnew: {new:#?}")
    }
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum SyntheticEnum {
    Unit,
    Newtype(u16),
    Tuple(u16, String),
    Struct { code: u16, label: String },
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
struct EnumDocument {
    unit: SyntheticEnum,
    newtype: SyntheticEnum,
    tuple: SyntheticEnum,
    structure: SyntheticEnum,
}

const SYNTHETIC_ENUM_TAGS: &str = r#"
unit: !unit
newtype: !newtype 42
tuple: !tuple
- 7
- hello
structure: !struct
  code: 9
  label: world
"#;

const SYNTHETIC_ENUM_MAPS: &str = r#"
unit: unit
newtype:
  newtype: 42
tuple:
  tuple:
  - 7
  - hello
structure:
  struct:
    code: 9
    label: world
"#;

const SYNTHETIC_SCALARS: &str = r#"
null_tilde: ~
null_word: null
null_capital: Null
true_lower: true
true_capital: TRUE
false_mixed: False
yes_string: yes
no_string: NO
on_string: on
off_string: OFF
y_string: y
n_string: n
decimal: 123456
leading_zero: 0123
hexadecimal: 0x2a
octal: 0o52
float: -12.5
exponent: 1.25e+2
positive_infinity: .inf
negative_infinity: -.Inf
negative_zero: -0.0
date_like_string: 2001-12-14
empty_string: ""
colon_string: "a: b"
hash_string: "a # b"
unicode: "Hylia \u263a \n \t \\ \""
"#;

const SYNTHETIC_MSYT_TAGS: &str = r#"
group_count: 101
atr1_unknown: 0
ato1: AAEC/w==
tsy1: ""
nli1:
  id_count: 2
  global_ids:
    2: 20
    7: 70
entries:
  synthetic:
    attributes: attribute text
    contents:
    - !text "yes NO on OFF null ~ 0123 0x2a .inf"
    - !control
      kind: bin
      bytes: AAEC/w==
    - !control
      kind: raw
      type: two
      one_field:
      - 13
      - field_1: 0
    - !control
      kind: pause
      frames: 30
    - !control
      kind: sound
      unknown: [0, 1, 2, 255]
"#;

const SYNTHETIC_MSYT_MAPS: &str = r#"
group_count: 101
atr1_unknown: 0
ato1: AAEC/w==
tsy1: ""
nli1:
  id_count: 2
  global_ids:
    2: 20
    7: 70
entries:
  synthetic:
    attributes: attribute text
    contents:
    - text: "yes NO on OFF null ~ 0123 0x2a .inf"
    - control:
        kind: bin
        bytes: AAEC/w==
    - control:
        kind: raw
        type: two
        one_field:
        - 13
        - field_1: 0
    - control:
        kind: pause
        frames: 30
    - control:
        kind: sound
        unknown: [0, 1, 2, 255]
"#;

pub fn run_synthetics() -> Result<usize> {
    let mut count = 0;

    compare_direct::<serde_yaml::Value>(SYNTHETIC_SCALARS.as_bytes(), "synthetic scalar map")?;
    count += 1;

    compare_direct::<EnumDocument>(SYNTHETIC_ENUM_TAGS.as_bytes(), "synthetic tagged enums")?;
    count += 1;

    compare_singleton::<EnumDocument>(
        SYNTHETIC_ENUM_MAPS.as_bytes(),
        "synthetic singleton-map enums",
    )?;
    count += 1;

    let tagged = compare_msyt(
        SYNTHETIC_MSYT_TAGS.as_bytes(),
        "synthetic tagged MSYT model",
    )
    .context("base64, RawControl, PauseKind, and byte-vector coverage")?;
    let _ = tagged;
    count += 1;

    let mapped = compare_msyt_singleton(
        SYNTHETIC_MSYT_MAPS.as_bytes(),
        "synthetic singleton-map MSYT model",
    )
    .context("recursive Content/Control/RawControl map coverage")?;
    let _ = mapped;
    count += 1;

    Ok(count)
}
