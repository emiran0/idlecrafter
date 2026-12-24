//! Database access: migrations (`migrations/`), one repository per aggregate, transaction
//! helpers and the outbox.
//!
//! Must not contain game rules; those live in `domain`. Repositories take a
//! `&mut PgConnection` so the caller owns the transaction (ARCHITECTURE §5).

pub mod apple;
pub mod audit;
pub mod battles;
pub mod chat;
pub mod content;
pub mod email_codes;
pub mod housekeeping;
pub mod idempotency;
pub mod leaderboard;
pub mod market;
pub mod outbox;
pub mod players;
pub mod sanctions;
pub mod sessions;
pub mod social;
pub mod users;
pub mod ws_tickets;

pub use sqlx::{Error, PgConnection, PgPool, Postgres, Transaction};

use sqlx::Connection as _;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

/// A request gives up on a row lock after this long, so one stuck transaction can't hold the
/// whole pool hostage (D63).
const LOCK_TIMEOUT: &str = "4s";
/// Postgres ends a transaction whose client went quiet, releasing its locks.
const IDLE_IN_TRANSACTION_TIMEOUT: &str = "15s";

/// Opens the connection pool. Connection errors surface on first use and at `/readyz`.
pub async fn connect(url: &str, max_connections: u32) -> Result<PgPool, Error> {
    let options = url.parse::<PgConnectOptions>()?.options([
        ("lock_timeout", LOCK_TIMEOUT),
        (
            "idle_in_transaction_session_timeout",
            IDLE_IN_TRANSACTION_TIMEOUT,
        ),
    ]);
    PgPoolOptions::new()
        .max_connections(max_connections)
        // A few stay open, so quiet hours don't end in a burst of new connections.
        .min_connections(max_connections.min(3))
        .acquire_timeout(std::time::Duration::from_secs(5))
        .connect_with(options)
        .await
}

/// A read-only transaction in which every query sees the same moment, for answers built from
/// several queries. Dropping it is enough.
pub async fn snapshot(pool: &PgPool) -> Result<Transaction<'static, Postgres>, Error> {
    pool.begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .await
}

/// Applies pending migrations. Runs at API startup (INFRA: migrations run at startup).
///
/// Migrations the database has but this binary doesn't know are tolerated, so an automatic
/// rollback to the previous release still starts after a newer release migrated (D52). That
/// only works because migrations stay backward compatible for one release (BACKEND §5:
/// expand first, contract in a later release).
pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    let mut migrator = sqlx::migrate!("./migrations");
    migrator.set_ignore_missing(true);
    // A migration may wait longer for locks than a request may, on a connection of its own.
    let mut conn = pool.acquire().await?.detach();
    sqlx::query("SET lock_timeout = 0")
        .execute(&mut conn)
        .await?;
    migrator.run(&mut conn).await?;
    conn.close().await?;
    Ok(())
}

/// The embedded migrations, also used by `#[sqlx::test(migrator = "db::MIGRATOR")]`.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// The violated constraint's name, if `err` is a unique violation.
pub fn unique_violation(err: &Error) -> Option<&str> {
    match err {
        Error::Database(db) if db.is_unique_violation() => db.constraint(),
        _ => None,
    }
}
