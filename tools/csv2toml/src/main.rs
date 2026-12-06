//! `cargo run -p csv2toml -- [--out <dir>] [--force] [--dry-run]`
//!
//! Converts `tools/csv2toml/legacy/*.csv` into content TOML. Existing files are never
//! overwritten without `--force`, because converted files are hand-maintained afterwards.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use csv2toml::{Legacy, LegacyMap, convert};

const USAGE: &str =
    "usage: csv2toml [--out <dir>] [--legacy <dir>] [--map <file>] [--force] [--dry-run]";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut out_dir = PathBuf::from("content");
    let mut legacy_dir = here.join("legacy");
    let mut map_file = here.join("legacy_map.toml");
    let (mut force, mut dry_run) = (false, false);

    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut path = || {
            args.next()
                .map(PathBuf::from)
                .ok_or(format!("{a} needs a path\n{USAGE}"))
        };
        match a.as_str() {
            "--out" => out_dir = path()?,
            "--legacy" => legacy_dir = path()?,
            "--map" => map_file = path()?,
            "--force" => force = true,
            "--dry-run" => dry_run = true,
            _ => return Err(format!("unknown argument `{a}`\n{USAGE}")),
        }
    }

    let output = convert(&Legacy::read(&legacy_dir)?, &LegacyMap::load(&map_file)?)?;
    for (rel, text) in &output.files {
        let path = out_dir.join(rel);
        if path.exists() && !force {
            println!("skip   {} (exists; --force to overwrite)", path.display());
            continue;
        }
        if dry_run {
            println!("would write {}", path.display());
            continue;
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("wrote  {}", path.display());
    }
    for note in &output.notes {
        println!("note   {note}");
    }
    Ok(())
}
