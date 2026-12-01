#![forbid(unsafe_code)]

mod binary;
mod checks;
mod discovery;
mod model;
mod temp;

use anyhow::{Context, Result, bail};
use binary::ByteChecks;
use checks::{compare_msyt, compare_msyt_msbt, old_read, run_synthetics};
use discovery::{Pair, discover, evenly_spaced};
use model::Msyt;
use std::{ffi::OsString, fs, path::PathBuf, process::ExitCode};
use temp::TempDir;

const DEFAULT_CORPUS: &str = "/cella/.local/share/Cemu/mlc01/usr/title/0005000E/101C9400/content/Pack/Bootup_USen/Message/Msg_USen.product";
const DEFAULT_MSYT_BIN: &str = "/opt/cargo/bin/msyt";

struct Config {
    corpus: PathBuf,
    binary: PathBuf,
    byte_checks: ByteChecks,
    limit: Option<usize>,
    sample: Option<usize>,
    files: Vec<PathBuf>,
    synthetic_only: bool,
    keep_temp: bool,
}

impl Config {
    fn parse() -> Result<Self> {
        let mut config = Self {
            corpus: std::env::var_os("MSYT_CORPUS")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(DEFAULT_CORPUS)),
            binary: std::env::var_os("MSYT_BIN")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(DEFAULT_MSYT_BIN)),
            byte_checks: ByteChecks::Binary,
            limit: None,
            sample: None,
            files: Vec::new(),
            synthetic_only: false,
            keep_temp: false,
        };
        let mut arguments = std::env::args_os().skip(1);
        while let Some(argument) = arguments.next() {
            let text = argument
                .to_str()
                .ok_or_else(|| anyhow::anyhow!("non-UTF-8 option: {argument:?}"))?;
            match text {
                "--corpus" => config.corpus = PathBuf::from(next_value(&mut arguments, text)?),
                "--msyt-bin" => config.binary = PathBuf::from(next_value(&mut arguments, text)?),
                "--byte-checks" => {
                    let value = next_value(&mut arguments, text)?;
                    config.byte_checks = ByteChecks::parse(
                        value
                            .to_str()
                            .ok_or_else(|| anyhow::anyhow!("non-UTF-8 --byte-checks value"))?,
                    )?;
                }
                "--limit" => {
                    config.limit = Some(parse_count(next_value(&mut arguments, text)?, text)?)
                }
                "--sample" => {
                    config.sample = Some(parse_count(next_value(&mut arguments, text)?, text)?)
                }
                "--file" => config
                    .files
                    .push(PathBuf::from(next_value(&mut arguments, text)?)),
                "--synthetic-only" => config.synthetic_only = true,
                "--keep-temp" => config.keep_temp = true,
                "--help" | "-h" => {
                    print_help();
                    std::process::exit(0);
                }
                _ => bail!("unknown argument {text:?}; use --help for usage"),
            }
        }
        if config.limit.is_some() && config.sample.is_some() {
            bail!("--limit and --sample are mutually exclusive");
        }
        Ok(config)
    }
}

fn next_value(arguments: &mut impl Iterator<Item = OsString>, option: &str) -> Result<OsString> {
    arguments
        .next()
        .ok_or_else(|| anyhow::anyhow!("{option} requires a value"))
}

fn parse_count(value: OsString, option: &str) -> Result<usize> {
    let value = value
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("non-UTF-8 {option} value"))?
        .parse::<usize>()
        .with_context(|| format!("parsing {option} as a positive integer"))?;
    if value == 0 {
        bail!("{option} must be greater than zero");
    }
    Ok(value)
}

fn print_help() {
    println!(
        "serde-ryml / serde_yaml 0.9.34 MSYT 1.4.0 differential oracle\n\
         \nUSAGE:\n    cargo run --release -- [OPTIONS]\n\
         \nOPTIONS:\n\
         \x20   --corpus PATH          Corpus root [env: MSYT_CORPUS]\n\
         \x20   --msyt-bin PATH       Old MSYT 1.4.0 binary [env: MSYT_BIN]\n\
         \x20   --byte-checks MODE    none, library, binary, or both [default: binary]\n\
         \x20   --limit N             First N sorted pairs (quick smoke gate)\n\
         \x20   --sample N            N evenly spaced pairs (representative smoke gate)\n\
         \x20   --file PATH           Select a relative or absolute MSYT path; repeatable\n\
         \x20   --synthetic-only      Run scalar/enum/model gap cases without the corpus\n\
         \x20   --keep-temp           Retain generated reference-binary files\n\
         \x20   -h, --help            Print this help\n\
         \nTEMP:\n\
         \x20   MSYT_ORACLE_TEMP selects the temp parent (default: system temp).\n\
         \x20   No corpus file is modified and no generated game file is written to the repo.\n\
         \nDEFAULT PATHS:\n    corpus: {DEFAULT_CORPUS}\n    binary: {DEFAULT_MSYT_BIN}"
    );
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("MSYT oracle FAILED: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let config = Config::parse()?;
    let synthetic_count = run_synthetics()?;
    println!("PASS: {synthetic_count} synthetic old/new differential cases");
    if config.synthetic_only {
        println!("PASS: synthetic-only run complete (corpus not requested)");
        return Ok(());
    }
    if config.byte_checks.uses_binary() {
        binary::check_binary_version(&config.binary)?;
    }

    let pairs = select_pairs(&config)?;
    let selected = pairs.len();
    println!(
        "Running {selected} corpus pair(s) from {}",
        config.corpus.display()
    );
    let temp = TempDir::new(config.keep_temp)?;
    if config.byte_checks.uses_binary() {
        println!("Reference-binary temp directory: {}", temp.path().display());
    }

    for (index, pair) in pairs.iter().enumerate() {
        run_pair(&config, temp.path(), index, pair)
            .with_context(|| format!("corpus pair {}", pair.relative.display()))?;
        println!(
            "[{}/{}] PASS {}",
            index + 1,
            selected,
            pair.relative.display()
        );
    }

    println!(
        "PASS: {selected} corpus pairs: direct typed equality, singleton_map_recursive equality, and old-model acceptance of new YAML"
    );
    match config.byte_checks {
        ByteChecks::None => {
            println!("Byte create/import checks: not requested (--byte-checks none)")
        }
        ByteChecks::Library => println!(
            "PASS: create/import bytes against pinned MSYT 1.4.0 library for all {selected} pairs"
        ),
        ByteChecks::Binary => println!(
            "PASS: create/import bytes against old MSYT 1.4.0 binary for all {selected} pairs"
        ),
        ByteChecks::Both => println!(
            "PASS: create/import bytes against old binary and pinned old library for all {selected} pairs"
        ),
    }
    if config.keep_temp {
        println!("Retained temp directory: {}", temp.path().display());
    }
    Ok(())
}

fn select_pairs(config: &Config) -> Result<Vec<Pair>> {
    let mut pairs = discover(&config.corpus)?;
    if !config.files.is_empty() {
        pairs.retain(|pair| {
            config
                .files
                .iter()
                .any(|selected| pair.relative == *selected || pair.msyt == *selected)
        });
        if pairs.len() != config.files.len() {
            bail!(
                "--file selection matched {} pair(s), but {} path(s) were requested",
                pairs.len(),
                config.files.len()
            );
        }
    }
    if let Some(sample) = config.sample {
        pairs = evenly_spaced(pairs, sample);
    } else if let Some(limit) = config.limit {
        pairs.truncate(limit);
    }
    if pairs.is_empty() {
        bail!("pair selection is empty");
    }
    Ok(pairs)
}

fn run_pair(config: &Config, temp_root: &std::path::Path, index: usize, pair: &Pair) -> Result<()> {
    let yaml = fs::read(&pair.msyt).with_context(|| format!("reading {}", pair.msyt.display()))?;
    let original_msbt =
        fs::read(&pair.msbt).with_context(|| format!("reading {}", pair.msbt.display()))?;
    let platform = binary::platform(&original_msbt, &pair.msbt)?;
    let label = pair.relative.display().to_string();
    let comparison = match compare_msyt(&yaml, &label) {
        Ok(comparison) => comparison,
        Err(error) => {
            println!("MSBT-derived fallback for {label}: {error:#}");
            compare_msyt_msbt(&original_msbt, &label)?
        }
    };

    if config.byte_checks.uses_library() {
        // Feed exactly the newly serialized YAML back to the old model before
        // invoking old binary logic, just as the binary-based check does.
        let new_old: Msyt = old_read(comparison.new_yaml.as_bytes(), "new YAML for old library")?;
        let old_create = binary::library_create(&comparison.old, platform.endianness)?;
        let new_create = binary::library_create(&new_old, platform.endianness)?;
        binary::ensure_bytes_equal(&old_create, &new_create, "old-library create")?;
        let old_import = binary::library_import(&comparison.old, &original_msbt)?;
        let new_import = binary::library_import(&new_old, &original_msbt)?;
        binary::ensure_bytes_equal(&old_import, &new_import, "old-library import")?;

        if config.byte_checks.uses_binary() {
            let case = binary::case_temp(temp_root, index, &pair.relative)?;
            let output = binary::run_binary_checks(
                &config.binary,
                &case,
                &comparison.old_yaml,
                &pair.msbt,
                &comparison.new_yaml,
                platform,
            )?;
            binary::ensure_bytes_equal(
                &output.old_create,
                &output.new_create,
                "old-binary create",
            )?;
            binary::ensure_bytes_equal(
                &output.old_import,
                &output.new_import,
                "old-binary import",
            )?;
            binary::ensure_bytes_equal(
                &old_create,
                &output.old_create,
                "old library versus old binary create",
            )?;
            binary::ensure_bytes_equal(
                &old_import,
                &output.old_import,
                "old library versus old binary import",
            )?;
        }
    } else if config.byte_checks.uses_binary() {
        let case = binary::case_temp(temp_root, index, &pair.relative)?;
        let output = binary::run_binary_checks(
            &config.binary,
            &case,
            &comparison.old_yaml,
            &pair.msbt,
            &comparison.new_yaml,
            platform,
        )?;
        binary::ensure_bytes_equal(&output.old_create, &output.new_create, "old-binary create")?;
        binary::ensure_bytes_equal(&output.old_import, &output.new_import, "old-binary import")?;
    }

    // `new` is deliberately part of the typed comparison and serialization;
    // keep it live here so a future refactor cannot silently drop that side.
    let _ = &comparison.new;
    Ok(())
}
