//! `cargo run -p content -- check [--dir <path>] [--strict]`
//! `cargo run -p content -- simulate [--dir <path>] [--days N] [--seed S] [--step-secs N]`
//! `cargo run -p content -- seed-icons --out <dir> [--dir <path>]`

use std::path::PathBuf;
use std::process::ExitCode;

use content::sim;

const USAGE: &str = "usage: content check [--dir <path>] [--strict]
       content simulate [--dir <path>] [--days N] [--seed S] [--step-secs N]
       content seed-icons --out <dir> [--dir <path>]

  --dir <path>     content directory (default: $CONTENT_DIR, else ./content)
  --strict         treat missing icons as errors (CI)
  --days N         simulated days (default 7)
  --seed S         player and fight seed (default 1)
  --step-secs N    how often the bot plays, in seconds (default 60)
  --out <dir>      where seed-icons writes <hash>.png (the iOS app's offline icon seed)";

#[derive(Debug, PartialEq)]
enum Command {
    Check,
    Simulate,
    SeedIcons,
}

#[derive(Debug)]
struct Args {
    command: Command,
    dir: Option<PathBuf>,
    strict: bool,
    sim: sim::Options,
    out: Option<PathBuf>,
}

fn number<T: std::str::FromStr>(flag: &str, v: Option<String>) -> Result<T, String> {
    v.ok_or_else(|| format!("{flag} needs a value"))?
        .parse()
        .map_err(|_| format!("{flag} needs a number"))
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let command = match args.next().as_deref() {
        Some("check") => Command::Check,
        Some("simulate") => Command::Simulate,
        Some("seed-icons") => Command::SeedIcons,
        Some(other) => return Err(format!("unknown subcommand `{other}`")),
        None => return Err("missing subcommand".into()),
    };
    let mut out = Args {
        command,
        dir: None,
        strict: false,
        sim: sim::Options::default(),
        out: None,
    };
    while let Some(arg) = args.next() {
        let simulate = out.command == Command::Simulate;
        let seed = out.command == Command::SeedIcons;
        match arg.as_str() {
            "--strict" if out.command == Command::Check => out.strict = true,
            "--out" if seed => out.out = Some(args.next().ok_or("--out needs a path")?.into()),
            "--dir" => out.dir = Some(args.next().ok_or("--dir needs a path")?.into()),
            "--days" if simulate => out.sim.days = number("--days", args.next())?,
            "--seed" if simulate => out.sim.seed = number("--seed", args.next())?,
            "--step-secs" if simulate => out.sim.step_secs = number("--step-secs", args.next())?,
            _ => return Err(format!("unknown argument `{arg}`")),
        }
    }
    if out.command == Command::SeedIcons && out.out.is_none() {
        return Err("seed-icons needs --out <dir>".into());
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
    match args.command {
        Command::Check => check(&dir, args.strict),
        Command::Simulate => simulate(&dir, args.sim),
        Command::SeedIcons => match args.out {
            Some(out) => seed_icons(&dir, &out),
            None => ExitCode::from(2),
        },
    }
}

/// Writes every icon and scene as `<hash>.png` (the names the API serves) and removes stale ones, so
/// the app's first launch works offline (IOS §6).
fn seed_icons(dir: &std::path::Path, out: &std::path::Path) -> ExitCode {
    let run = || -> Result<usize, String> {
        let (content, sources) = content::load_dir(dir)?;
        let manifest = content::image_manifest(&content, &sources);
        std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
        let mut keep = std::collections::BTreeSet::new();
        for (key, path) in content.images() {
            let (Some(hash), Some(bytes)) = (manifest.get(key), sources.files.get(path)) else {
                continue;
            };
            let name = format!("{hash}.png");
            std::fs::write(out.join(&name), bytes).map_err(|e| format!("{name}: {e}"))?;
            keep.insert(name);
        }
        for entry in std::fs::read_dir(out).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_owned();
            if path.extension().is_some_and(|e| e == "png") && !keep.contains(&name) {
                std::fs::remove_file(&path).map_err(|e| format!("{name}: {e}"))?;
            }
        }
        Ok(keep.len())
    };
    match run() {
        Ok(n) => {
            println!("{n} image(s) in {}", out.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn simulate(dir: &std::path::Path, opts: sim::Options) -> ExitCode {
    let rules = content::load_dir(dir).and_then(|(c, _)| c.rules());
    match rules.and_then(|r| sim::simulate(&r, opts)) {
        Ok(report) => {
            print!("{report}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn check(dir: &std::path::Path, strict: bool) -> ExitCode {
    let report = match content::check_dir(dir, strict) {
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
        assert_eq!(a.command, Command::Check);
        assert_eq!(a.dir, Some(PathBuf::from("x")));
    }

    #[test]
    fn parses_simulate_flags() {
        let a = args(&[
            "simulate",
            "--days",
            "3",
            "--seed",
            "9",
            "--step-secs",
            "30",
        ])
        .unwrap();
        assert_eq!(a.command, Command::Simulate);
        assert_eq!((a.sim.days, a.sim.seed, a.sim.step_secs), (3, 9, 30));
    }

    #[test]
    fn rejects_bad_args() {
        assert!(args(&[]).is_err());
        assert!(args(&["nope"]).is_err());
        assert!(args(&["check", "--dir"]).is_err());
        assert!(args(&["check", "--bogus"]).is_err());
        assert!(args(&["check", "--days", "3"]).is_err());
        assert!(args(&["simulate", "--strict"]).is_err());
        assert!(args(&["seed-icons"]).is_err());
        assert!(args(&["seed-icons", "--strict", "--out", "x"]).is_err());
        assert_eq!(
            args(&["seed-icons", "--out", "x"]).unwrap().out,
            Some(PathBuf::from("x"))
        );
        assert!(args(&["check", "--out", "x"]).is_err());
        assert!(args(&["simulate", "--days", "x"]).is_err());
        assert!(args(&["simulate", "--seed"]).is_err());
    }
}
