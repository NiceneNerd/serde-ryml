use anyhow::{Context, Result, bail};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct Pair {
    pub relative: PathBuf,
    pub msyt: PathBuf,
    pub msbt: PathBuf,
}

pub fn discover(corpus: &Path) -> Result<Vec<Pair>> {
    if !corpus.is_dir() {
        bail!("MSYT corpus is not a directory: {}", corpus.display());
    }
    let mut yaml_files = Vec::new();
    visit(corpus, &mut yaml_files)?;
    yaml_files.sort();

    let mut pairs = Vec::with_capacity(yaml_files.len());
    for msyt in yaml_files {
        let msbt = msyt.with_extension("msbt");
        if !msbt.is_file() {
            bail!("missing adjacent MSBT for {}", msyt.display());
        }
        let relative = msyt
            .strip_prefix(corpus)
            .with_context(|| format!("making {} corpus-relative", msyt.display()))?
            .to_path_buf();
        pairs.push(Pair {
            relative,
            msyt,
            msbt,
        });
    }
    if pairs.is_empty() {
        bail!("no .msyt files found below {}", corpus.display());
    }
    Ok(pairs)
}

fn visit(directory: &Path, output: &mut Vec<PathBuf>) -> Result<()> {
    let entries = fs::read_dir(directory)
        .with_context(|| format!("reading corpus directory {}", directory.display()))?;
    for entry in entries {
        let entry = entry.with_context(|| format!("reading entry in {}", directory.display()))?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .with_context(|| format!("reading file type for {}", path.display()))?;
        if file_type.is_dir() {
            visit(&path, output)?;
        } else if file_type.is_file()
            && path.extension().and_then(|value| value.to_str()) == Some("msyt")
        {
            output.push(path);
        }
    }
    Ok(())
}

/// Selects an evenly spaced deterministic subset, always including both ends.
pub fn evenly_spaced(pairs: Vec<Pair>, count: usize) -> Vec<Pair> {
    if count == 0 || pairs.len() <= count {
        return pairs;
    }
    if count == 1 {
        return pairs.into_iter().next().into_iter().collect();
    }
    let last = pairs.len() - 1;
    (0..count)
        .map(|index| index * last / (count - 1))
        .filter_map(|index| pairs.get(index).cloned())
        .collect()
}
