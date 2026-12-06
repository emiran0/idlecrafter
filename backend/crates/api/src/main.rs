//! `api` — run the server. `api openapi` — print the OpenAPI document.

use std::process::ExitCode;

use api::core::config::Config;

#[tokio::main]
async fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("openapi") => match api::openapi::json() {
            Ok(s) => {
                print!("{s}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("openapi: {e}");
                ExitCode::FAILURE
            }
        },
        None | Some("serve") => serve().await,
        Some(other) => {
            eprintln!("unknown command {other:?}; usage: api [serve|openapi]");
            ExitCode::from(2)
        }
    }
}

async fn serve() -> ExitCode {
    // Local development only: release builds read the real environment.
    if cfg!(debug_assertions) {
        let _ = dotenvy::dotenv();
    }
    api::startup::init_tracing();
    let config = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(error = %e, "invalid configuration");
            return ExitCode::FAILURE;
        }
    };
    match api::startup::run(config).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(error = %e, "server failed");
            ExitCode::FAILURE
        }
    }
}
