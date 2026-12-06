//! `cargo run -p content -- check [--dir <path>] [--strict]`

use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: content check [--dir <path>] [--strict]

  --dir <path>   content directory (default: $CONTENT_DIR, else ./content)
  --strict       treat missing icons as errors (CI)";

struct Args {
    dir: Option<PathBuf>,
    strict: bool,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    match args.next().as_deref() {
        Some("check") => {}
        Some(other) => return Err(format!("unknown subcommand `{other}`")),
        None => return Err("missing subcommand".into()),
    }
    let mut out = Args {
        dir: None,
        strict: false,
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--strict" => out.strict = true,
            "--dir" => out.dir = Some(args.next().ok_or("--dir needs a path")?.into()),
            _ => return Err(format!("unknown argument `{arg}`")),
        }
    }
    Ok(out)
}

fn main() -> ExitCode {
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let dir = content::resolve_dir(args.dir);
    let report = match content::check_dir(&dir, args.strict) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: can't read {}: {e}", dir.display());
            return ExitCode::from(2);
        }
    };
    for d in &report.diagnostics {
        println!("{d}");
    }
    let errors = report.errors().count();
    let warnings = report.warnings().count();
    if let Some(c) = &report.content {
        println!(
            "\n{} categories, {} items, {} equipment, {} producers, {} recipes, {} monsters, \
             {} biomes, {} quests, {} achievements, {} icons",
            c.categories.len(),
            c.items.len(),
            c.equipment.len(),
            c.producers.len(),
            c.recipes.len(),
            c.monsters.len(),
            c.biomes.len(),
            c.quests.len(),
            c.achievements.len(),
            c.icons.len(),
        );
    }
    println!("content_version {}", report.version);
    println!("{errors} error(s), {warnings} warning(s)");
    if report.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Result<Args, String> {
        parse_args(v.iter().map(|s| (*s).to_owned()))
    }

    #[test]
    fn parses_check_flags() {
        let a = args(&["check", "--strict", "--dir", "x"]).unwrap();
        assert!(a.strict);
        assert_eq!(a.dir, Some(PathBuf::from("x")));
    }

    #[test]
    fn rejects_bad_args() {
        assert!(args(&[]).is_err());
        assert!(args(&["nope"]).is_err());
        assert!(args(&["check", "--dir"]).is_err());
        assert!(args(&["check", "--bogus"]).is_err());
    }
}
