//! `cargo run -p content -- <subcommand>`

use std::process::ExitCode;

use content::{Command, parse_args};

const USAGE: &str = "usage: content <check>";

fn main() -> ExitCode {
    match parse_args(std::env::args().skip(1)) {
        Ok(Command::Check) => {
            // Schemas and the validator arrive in Phase 1 (docs/ROADMAP.md).
            println!("content check: no content kinds defined yet (Phase 1), nothing to validate");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: {err}\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
