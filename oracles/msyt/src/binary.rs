use crate::model::{Content, Msyt};
use anyhow::{Context, Result, anyhow, bail};
use byteordered::Endianness;
use msbt::{Encoding, Msbt};
use std::{
    fs,
    io::{BufWriter, Cursor},
    path::{Path, PathBuf},
    process::{Command, Output},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ByteChecks {
    None,
    Library,
    #[default]
    Binary,
    Both,
}

impl ByteChecks {
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "none" => Ok(Self::None),
            "library" => Ok(Self::Library),
            "binary" => Ok(Self::Binary),
            "both" => Ok(Self::Both),
            _ => bail!(
                "invalid --byte-checks value {value:?}; expected none, library, binary, or both"
            ),
        }
    }

    pub fn uses_library(self) -> bool {
        matches!(self, Self::Library | Self::Both)
    }

    pub fn uses_binary(self) -> bool {
        matches!(self, Self::Binary | Self::Both)
    }
}

pub fn check_binary_version(binary: &Path) -> Result<()> {
    let output = Command::new(binary)
        .arg("--version")
        .output()
        .with_context(|| format!("executing old MSYT binary {}", binary.display()))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || stdout.trim() != "msyt 1.4.0" {
        bail!(
            "reference binary must report `msyt 1.4.0`; got status {}, stdout {:?}, stderr {:?}",
            output.status,
            stdout,
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub struct Platform {
    pub name: &'static str,
    pub endianness: Endianness,
}

pub fn platform(msbt_bytes: &[u8], source: &Path) -> Result<Platform> {
    if msbt_bytes.get(..8) != Some(b"MsgStdBn") {
        bail!("{} does not have an MSBT header", source.display());
    }
    match msbt_bytes.get(8..10) {
        Some([0xfe, 0xff]) => Ok(Platform {
            name: "wiiu",
            endianness: Endianness::Big,
        }),
        Some([0xff, 0xfe]) => Ok(Platform {
            name: "switch",
            endianness: Endianness::Little,
        }),
        _ => bail!("{} has an invalid MSBT byte-order mark", source.display()),
    }
}

pub struct BinaryOutput {
    pub old_create: Vec<u8>,
    pub new_create: Vec<u8>,
    pub old_import: Vec<u8>,
    pub new_import: Vec<u8>,
}

pub fn run_binary_checks(
    binary: &Path,
    temp: &Path,
    original_yaml: &[u8],
    original_msbt: &Path,
    new_yaml: &str,
    platform: Platform,
) -> Result<BinaryOutput> {
    for directory in ["create-old", "create-new", "import-old", "import-new"] {
        fs::create_dir_all(temp.join(directory))
            .with_context(|| format!("creating {directory} below {}", temp.display()))?;
    }

    let create_old_input = temp.join("create-old/case.msyt");
    let create_new_input = temp.join("create-new/case.msyt");
    fs::write(&create_old_input, original_yaml).with_context(|| {
        format!(
            "writing old YAML {} to {}",
            String::from_utf8_lossy(original_yaml),
            create_old_input.display()
        )
    })?;
    fs::write(&create_new_input, new_yaml)
        .with_context(|| format!("writing new YAML to {}", create_new_input.display()))?;

    for (yaml, name) in [(&create_old_input, "old"), (&create_new_input, "new")] {
        let output = temp.join(format!("create-{name}-out"));
        run_msyt(
            binary,
            &[
                "create".into(),
                "--platform".into(),
                platform.name.into(),
                "--no-backup".into(),
                "--output".into(),
                output.as_os_str().to_owned(),
                yaml.as_os_str().to_owned(),
            ],
        )
        .with_context(|| {
            format!(
                "old MSYT binary {name} create for {}",
                String::from_utf8_lossy(original_yaml)
            )
        })?;
    }

    for (yaml_source, name) in [(None, "old"), (Some(new_yaml), "new")] {
        let directory = temp.join(format!("import-{name}"));
        let yaml = directory.join("case.msyt");
        match yaml_source {
            Some(yaml_source) => fs::write(&yaml, yaml_source),
            None => fs::write(&yaml, original_yaml),
        }
        .with_context(|| format!("preparing {name} import YAML {}", yaml.display()))?;
        fs::copy(original_msbt, directory.join("case.msbt"))
            .with_context(|| format!("copying adjacent MSBT for {name} import"))?;
        let output = temp.join(format!("import-{name}-out"));
        run_msyt(
            binary,
            &[
                "import".into(),
                "--no-backup".into(),
                "--output".into(),
                output.as_os_str().to_owned(),
                yaml.into_os_string(),
            ],
        )
        .with_context(|| {
            format!(
                "old MSYT binary {name} import for {}",
                String::from_utf8_lossy(original_yaml)
            )
        })?;
    }

    Ok(BinaryOutput {
        old_create: read_output(temp, "create-old-out")?,
        new_create: read_output(temp, "create-new-out")?,
        old_import: read_output(temp, "import-old-out")?,
        new_import: read_output(temp, "import-new-out")?,
    })
}

fn read_output(temp: &Path, directory: &str) -> Result<Vec<u8>> {
    // `msyt --output DIR` appends the input stem and extension to `DIR`.
    let path = temp.join(format!("{directory}.msbt"));
    fs::read(&path).with_context(|| format!("reading reference output {}", path.display()))
}

fn run_msyt(binary: &Path, arguments: &[std::ffi::OsString]) -> Result<Output> {
    let output = Command::new(binary)
        .args(arguments)
        .output()
        .with_context(|| format!("executing {}", binary.display()))?;
    if !output.status.success() {
        let printable_arguments = arguments
            .iter()
            .map(|argument| argument.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ");
        return Err(anyhow!(
            "command failed: {} {}\nstatus: {}\nstdout:\n{}\nstderr:\n{}",
            binary.display(),
            printable_arguments,
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(output)
}

pub fn library_create(value: &Msyt, endianness: Endianness) -> Result<Vec<u8>> {
    value
        .clone()
        .into_msbt_bytes_with_encoding(Encoding::Utf16, endianness)
        .map_err(|error| anyhow!("old MSYT library create failed: {error:#}"))
}

/// Reproduce `msyt import` using the pinned MSYT/MSBT libraries.
pub fn library_import(value: &Msyt, original_msbt: &[u8]) -> Result<Vec<u8>> {
    let mut msbt = Msbt::from_reader(Cursor::new(original_msbt))
        .map_err(|error| anyhow!("old MSBT library could not parse original: {error}"))?;
    for (key, entry) in &value.entries {
        let new_value = Content::write_all(msbt.header(), &entry.contents)
            .map_err(|error| anyhow!("encoding contents for label {key}: {error:#}"))?;
        let mut labels = msbt
            .lbl1_mut()
            .ok_or_else(|| anyhow!("original MSBT has no LBL1 section"))?;
        if let Some(label) = labels
            .labels_mut()
            .iter_mut()
            .find(|label| label.name() == key)
        {
            label
                .set_value_raw(new_value)
                .map_err(|()| anyhow!("could not set raw string for label {key}"))?;
        }
    }
    let mut output = Vec::new();
    msbt.write_to(BufWriter::new(&mut output))
        .map_err(|error| anyhow!("old MSBT library import write failed: {error}"))?;
    Ok(output)
}

pub fn ensure_bytes_equal(old: &[u8], new: &[u8], operation: &str) -> Result<()> {
    if old == new {
        return Ok(());
    }
    let first_difference = old
        .iter()
        .zip(new)
        .position(|(left, right)| left != right)
        .unwrap_or_else(|| old.len().min(new.len()));
    bail!(
        "{operation} byte mismatch: old length {}, new length {}, first difference at offset {first_difference} (old {}, new {})",
        old.len(),
        new.len(),
        old.get(first_difference)
            .map(|byte| format!("0x{byte:02x}"))
            .unwrap_or_else(|| "EOF".into()),
        new.get(first_difference)
            .map(|byte| format!("0x{byte:02x}"))
            .unwrap_or_else(|| "EOF".into()),
    )
}

pub fn case_temp(root: &Path, index: usize, relative: &Path) -> Result<PathBuf> {
    let path = root.join(format!("case-{index:05}"));
    fs::create_dir(&path).with_context(|| {
        format!(
            "creating temp case directory {} for {}",
            path.display(),
            relative.display()
        )
    })?;
    Ok(path)
}
