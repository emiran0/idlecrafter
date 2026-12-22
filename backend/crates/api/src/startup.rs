//! Process startup: config, logging, database, content, server.

use std::net::SocketAddr;
use std::sync::Arc;

use secrecy::ExposeSecret;

use crate::core::apple::{Apple, LiveAppleHttp};
use crate::core::bundle::ContentBundle;
use crate::core::clock::{Clock, SystemClock};
use crate::core::config::{Config, MailerKind};
use crate::core::mailer::{LogMailer, Mailer, SmtpMailer};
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
            data: crate::core::bundle::table_to_json(&e.data),
        })
        .collect::<Vec<_>>();
    db::content::mirror(pool, version, clock.now(), &entries)
        .await
        .map_err(|e| e.to_string())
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

/// Loads content, connects to the database and builds the shared state. The server also
/// migrates and mirrors content; `admin-cli` (`migrate: false`) uses the schema as it is.
pub async fn build_state(config: Config, migrate: bool) -> Result<AppState, String> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let (content, sources, version) = load_content(&config.content_dir)?;
    let pool = db::connect(
        config.database_url.expose_secret(),
        config.database_max_connections,
    )
    .await
    .map_err(|e| format!("database: {e}"))?;
    if migrate {
        db::migrate(&pool)
            .await
            .map_err(|e| format!("migrations: {e}"))?;
        let new = mirror_content(&pool, &sources, &version, clock.as_ref()).await?;
        tracing::info!(content_version = %version, newly_mirrored = new, "content loaded");
    }
    let mailer: Arc<dyn Mailer> = match &config.mailer {
        MailerKind::Log => {
            if migrate {
                tracing::warn!("MAILER=log: email codes are written to the log (dev/staging only)");
            }
            Arc::new(LogMailer)
        }
        MailerKind::Smtp(smtp) => {
            if migrate {
                tracing::info!(host = %smtp.host, port = smtp.port, tls = ?smtp.tls, "MAILER=smtp");
            }
            Arc::new(SmtpMailer::new(smtp)?)
        }
    };
    let apple_key = match &config.apple {
        Some(a) => Some(Arc::new(
            auth::apple::ClientKey::new(
                a.private_key.expose_secret(),
                &a.client_id,
                &a.team_id,
                &a.key_id,
            )
            .map_err(|_| "config: APPLE_PRIVATE_KEY: not a .p8 key from Apple")?,
        )),
        None => None,
    };
    let apple = Apple::new(apple_key, Arc::new(LiveAppleHttp::new()?));
    let hasher = Arc::new(auth::password::Hasher::new().map_err(|e| e.to_string())?);
    let rules = Arc::new(content.rules()?);
    let bundle = Arc::new(
        ContentBundle::build(&content, &sources, &version, &config.asset_base_url)
            .map_err(|e| format!("content bundle: {e}"))?,
    );
    Ok(AppState::new(Parts {
        pool,
        config,
        content: Arc::new(content),
        content_version: version,
        rules,
        bundle,
        clock,
        mailer,
        apple,
        hasher,
    }))
}

/// Human-readable warnings and errors on stderr, for `admin-cli` (stdout stays its output).
pub fn init_cli_tracing() {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
}

/// Runs the server until Ctrl-C / SIGTERM.
pub async fn run(config: Config) -> Result<(), String> {
    let bind = config.bind_addr;
    let state = build_state(config, true).await?;
    spawn_housekeeping(state.pool.clone(), Arc::clone(&state.clock));
    tokio::spawn(crate::core::realtime::dispatch::run(state.clone()));
    let hub = Arc::clone(&state.hub);
    let app = crate::router(state).into_make_service_with_connect_info::<SocketAddr>();
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .map_err(|e| format!("bind {bind}: {e}"))?;
    tracing::info!(%bind, "listening");
    let closing = Arc::clone(&hub);
    let served = axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            shutdown().await;
            // Upgraded sockets aren't tracked by `serve`: close them ourselves (code 1001).
            closing.shutdown();
        })
        .await
        .map_err(|e| e.to_string());
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
    while !hub.is_empty() && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    served
}

/// Purges expired rows every 10 minutes; one instance at a time (advisory lock).
fn spawn_housekeeping(pool: db::PgPool, clock: Arc<dyn Clock>) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(600));
        loop {
            tick.tick().await;
            match db::housekeeping::run(&pool, clock.now()).await {
                Ok(Some(p)) => tracing::info!(?p, "housekeeping"),
                Ok(None) => {}
                Err(e) => tracing::warn!(error = %e, "housekeeping failed"),
            }
        }
    });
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

    /// After a rollback the database can hold a migration from the newer release (D52).
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn migrations_tolerate_a_newer_release(pool: db::PgPool) {
        sqlx::query(
            "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
             VALUES (99999999, 'from a newer release', true, '\\x00', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        db::migrate(&pool).await.unwrap();
        assert!(
            db::MIGRATOR.run(&pool).await.is_err(),
            "the strict migrator refuses"
        );
    }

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

    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn housekeeping_purges_only_expired_rows(pool: db::PgPool) {
        let now = time::macros::datetime!(2027-01-10 00:00 UTC);
        let user = uuid::Uuid::now_v7();
        sqlx::query(
            "INSERT INTO users (id, username, email, password_hash, created_at)
             VALUES ($1, 'hkuser', 'hk@example.com', 'x', $2)",
        )
        .bind(user)
        .bind(now)
        .execute(&pool)
        .await
        .unwrap();
        for (key, age_h) in [(uuid::Uuid::now_v7(), 25), (uuid::Uuid::now_v7(), 1)] {
            sqlx::query(
                "INSERT INTO idempotency_keys (user_id, key, request_hash, status, response, created_at)
                 VALUES ($1, $2, '\\x00', 200, '{}', $3)",
            )
            .bind(user)
            .bind(key)
            .bind(now - time::Duration::hours(age_h))
            .execute(&pool)
            .await
            .unwrap();
        }
        // Chat: an old message goes, unless it's under an open report (D41).
        for (age_d, reported) in [(31, false), (31, true), (1, false)] {
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO chat_messages (user_id, body, created_at) VALUES ($1, 'hi', $2) RETURNING id",
            )
            .bind(user)
            .bind(now - time::Duration::days(age_d))
            .fetch_one(&pool)
            .await
            .unwrap();
            if reported {
                sqlx::query(
                    "INSERT INTO chat_reports (id, message_id, reporter_id, reason, created_at)
                     VALUES ($1, $2, $3, 'spam', $4)",
                )
                .bind(uuid::Uuid::now_v7())
                .bind(id)
                .bind(user)
                .bind(now)
                .execute(&pool)
                .await
                .unwrap();
            }
        }
        let p = db::housekeeping::run(&pool, now).await.unwrap().unwrap();
        assert_eq!(p.idempotency_keys, 1);
        assert_eq!(p.chat_messages, 1);
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM idempotency_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(left, 1);
    }
}
