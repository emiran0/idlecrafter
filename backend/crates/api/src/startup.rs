//! Process startup: config, logging, database, content, server.

use std::net::SocketAddr;
use std::sync::Arc;

use secrecy::ExposeSecret;

use crate::core::clock::{Clock, SystemClock};
use crate::core::config::{Config, MailerKind};
use crate::core::mailer::{LogMailer, Mailer};
use crate::core::state::{AppState, Parts};

/// Loads and validates content (CI already ran `--strict`; missing icons only warn here).
pub fn load_content(
    dir: &std::path::Path,
) -> Result<(content::Content, content::Sources, String), String> {
    let sources = content::Sources::from_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let report = content::check(&sources, false);
    if !report.is_ok() {
        let errors: Vec<String> = report.errors().map(ToString::to_string).collect();
        return Err(format!("content is invalid:\n{}", errors.join("\n")));
    }
    let version = report.version.clone();
    let content = report.content.ok_or("content did not load")?;
    Ok((content, sources, version))
}

/// Mirrors content into `content_versions` / `content_entries` (ARCHITECTURE §8).
pub async fn mirror_content(
    pool: &db::PgPool,
    sources: &content::Sources,
    version: &str,
    clock: &dyn Clock,
) -> Result<bool, String> {
    let entries = content::raw_entries(sources)
        .into_iter()
        .map(|e| db::content::Entry {
            kind: e.kind,
            key: e.key,
            deprecated: e.deprecated,
            data: table_to_json(&e.data),
        })
        .collect::<Vec<_>>();
    db::content::mirror(pool, version, clock.now(), &entries)
        .await
        .map_err(|e| e.to_string())
}

/// TOML → JSON. Datetimes become RFC 3339 strings (serde would emit a private wrapper map).
fn toml_to_json(v: &toml::Value) -> serde_json::Value {
    use serde_json::Value as J;
    match v {
        toml::Value::String(s) => J::String(s.clone()),
        toml::Value::Integer(i) => J::from(*i),
        toml::Value::Float(f) => serde_json::Number::from_f64(*f).map_or(J::Null, J::Number),
        toml::Value::Boolean(b) => J::Bool(*b),
        toml::Value::Datetime(d) => J::String(d.to_string()),
        toml::Value::Array(a) => J::Array(a.iter().map(toml_to_json).collect()),
        toml::Value::Table(t) => table_to_json(t),
    }
}

fn table_to_json(t: &toml::Table) -> serde_json::Value {
    serde_json::Value::Object(
        t.iter()
            .map(|(k, v)| (k.clone(), toml_to_json(v)))
            .collect(),
    )
}

pub fn init_tracing() {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(filter)
        .with_current_span(true)
        .init();
}

/// Runs the server until Ctrl-C / SIGTERM.
pub async fn run(config: Config) -> Result<(), String> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let (content, sources, version) = load_content(&config.content_dir)?;
    let pool = db::connect(
        config.database_url.expose_secret(),
        config.database_max_connections,
    )
    .await
    .map_err(|e| format!("database: {e}"))?;
    db::migrate(&pool)
        .await
        .map_err(|e| format!("migrations: {e}"))?;
    let new = mirror_content(&pool, &sources, &version, clock.as_ref()).await?;
    tracing::info!(content_version = %version, newly_mirrored = new, "content loaded");

    let mailer: Arc<dyn Mailer> = match config.mailer {
        MailerKind::Log => {
            tracing::warn!("MAILER=log: email codes are written to the log (dev/staging only)");
            Arc::new(LogMailer)
        }
    };
    let hasher = Arc::new(auth::password::Hasher::new().map_err(|e| e.to_string())?);
    let bind = config.bind_addr;
    let state = AppState::new(Parts {
        pool,
        config,
        content: Arc::new(content),
        content_version: version,
        clock,
        mailer,
        hasher,
    });
    let app = crate::router(state).into_make_service_with_connect_info::<SocketAddr>();
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .map_err(|e| format!("bind {bind}: {e}"))?;
    tracing::info!(%bind, "listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown())
        .await
        .map_err(|e| e.to_string())
}

async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = term => {},
    }
    tracing::info!("shutting down");
}

#[cfg(test)]
mod tests {
    use crate::core::clock::FakeClock;

    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn content_mirror_is_idempotent(pool: db::PgPool) {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../content");
        let (_, sources, version) = super::load_content(&dir).unwrap();
        let clock = FakeClock::new(time::macros::datetime!(2027-01-01 00:00 UTC));
        assert!(
            super::mirror_content(&pool, &sources, &version, &clock)
                .await
                .unwrap()
        );
        assert!(
            !super::mirror_content(&pool, &sources, &version, &clock)
                .await
                .unwrap()
        );
        let n = db::content::count_entries(&pool, &version).await.unwrap();
        assert_eq!(
            n,
            i64::try_from(content::raw_entries(&sources).len()).unwrap()
        );
        let item: serde_json::Value = sqlx::query_scalar(
            "SELECT data FROM content_entries WHERE kind = 'config' AND version = $1",
        )
        .bind(&version)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(item.is_object());
    }

    #[test]
    fn datetimes_become_strings() {
        let t: toml::Table = "from = 2027-01-01T00:00:00Z\nn = [1, 2.5]\n[x]\ny = true\n"
            .parse()
            .unwrap();
        assert_eq!(
            super::table_to_json(&t),
            serde_json::json!({ "from": "2027-01-01T00:00:00Z", "n": [1, 2.5], "x": { "y": true } })
        );
    }
}
