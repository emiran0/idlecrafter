//! The gameplay pipeline (ARCHITECTURE §5): lock → settle → action → subscribers →
//! persist + audit + outbox, in one transaction. Every gameplay endpoint goes through here.

use axum::extract::FromRequestParts;
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use domain::{Action, ActionError, Event, PlayerState};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use time::{Duration, OffsetDateTime};
use utoipa::ToSchema;
use uuid::Uuid;

use super::error::ApiError;
use super::extract::{AuthUser, Ctx};
use super::state::AppState;
use super::view::{StateView, to_datetime, to_timestamp};

/// Idempotency keys are honoured for 24 h (BACKEND §3).
pub const IDEMPOTENCY_TTL_HOURS: i64 = 24;

/// Body of every gameplay response: the fresh state and what happened.
#[derive(Serialize, ToSchema)]
pub struct GameResponse {
    pub state: StateView,
    /// Domain events of this request (settle, the action, follow-ups), in order.
    #[schema(value_type = Vec<Object>)]
    pub events: Vec<Event>,
    /// Fights only: the stored battle (`GET /v1/combat/fights/{id}` returns it again).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub battle: Option<BattleView>,
}

/// A fight's report with its id: biome, difficulty, monster, seed, energy spent, loot, XP and
/// the turn-by-turn log.
#[derive(Serialize, ToSchema)]
pub struct BattleView {
    pub id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
    /// `domain::BattleReport` (fields flattened in).
    #[serde(flatten)]
    #[schema(value_type = Object)]
    pub report: Value,
}

/// The optional `Idempotency-Key` header (a UUID).
#[derive(Debug, Clone, Copy)]
pub struct IdempotencyKey(pub Option<Uuid>);

impl<S: Send + Sync> FromRequestParts<S> for IdempotencyKey {
    type Rejection = ApiError;

    fn from_request_parts(
        parts: &mut Parts,
        _: &S,
    ) -> impl Future<Output = Result<Self, ApiError>> + Send {
        let r = match parts.headers.get("idempotency-key") {
            None => Ok(Self(None)),
            Some(v) => v
                .to_str()
                .ok()
                .and_then(|s| Uuid::parse_str(s.trim()).ok())
                .map(|k| Self(Some(k)))
                .ok_or_else(|| {
                    ApiError::validation(
                        "invalid_idempotency_key",
                        "Idempotency-Key must be a UUID",
                    )
                }),
        };
        std::future::ready(r)
    }
}

/// Maps an engine refusal to a problem (D36).
pub fn action_error(e: ActionError) -> ApiError {
    let status = match e {
        ActionError::NotFound | ActionError::UnknownContent => StatusCode::NOT_FOUND,
        ActionError::InvalidQuantity | ActionError::Overflow => StatusCode::UNPROCESSABLE_ENTITY,
        _ => StatusCode::CONFLICT,
    };
    ApiError::new(status, e.code(), "Action refused").detail(e.to_string())
}

/// A fresh random seed from the OS (new players, fights). Never derived from client input.
/// Limited to `0..=i64::MAX` (2^63 values) so it fits `bigint` and decodes as `Int64` in
/// typed clients (fight seeds are sent back with the battle).
pub fn seed() -> Result<u64, ApiError> {
    let mut b = [0u8; 8];
    getrandom::fill(&mut b).map_err(|e| ApiError::internal(&e))?;
    Ok(u64::from_le_bytes(b) & (i64::MAX as u64))
}

fn to_json(s: &PlayerState) -> Result<Value, ApiError> {
    serde_json::to_value(s).map_err(|e| ApiError::internal(&e))
}

/// Locks the caller's player row, creating the player from the starting kit first if needed.
async fn load(
    conn: &mut PgConnection,
    state: &AppState,
    user_id: Uuid,
) -> Result<PlayerState, ApiError> {
    let raw = if let Some(v) = db::players::lock(conn, user_id).await? {
        v
    } else {
        let now = state.clock.now();
        let fresh =
            PlayerState::new(&state.rules, seed()?, to_timestamp(now)).map_err(action_error)?;
        db::players::create_if_missing(conn, user_id, &to_json(&fresh)?, &columns(&fresh), now)
            .await?;
        // Another request may have created it first: read whichever row won.
        db::players::lock(conn, user_id)
            .await?
            .ok_or_else(|| ApiError::internal(&"player row vanished"))?
    };
    serde_json::from_value(raw).map_err(|e| ApiError::internal(&e))
}

fn columns(s: &PlayerState) -> db::players::Columns {
    db::players::Columns {
        gold: s.gold.get(),
        energy: i64::from(s.energy),
    }
}

/// Writes the state, the rank projection and the outbox row (events) in the caller's tx.
async fn persist(
    conn: &mut PgConnection,
    state: &AppState,
    user_id: Uuid,
    s: &PlayerState,
    events: &[Event],
) -> Result<(), ApiError> {
    let now = state.clock.now();
    db::players::save(conn, user_id, &to_json(s)?, &columns(s), now).await?;
    let clamp = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
    db::players::upsert_rank(
        conn,
        user_id,
        &db::players::Rank {
            total_level: clamp(s.rank.total_level),
            total_xp: clamp(s.rank.total_xp),
            reached_at: to_datetime(s.rank.reached_at),
        },
    )
    .await?;
    if !events.is_empty() {
        let payload = json!({ "user_id": user_id, "events": events });
        db::outbox::push(conn, &format!("player.{user_id}"), &payload, now).await?;
    }
    Ok(())
}

/// The caller's state settled to now and persisted (the ARCHITECTURE §5 read path).
pub async fn settled(
    state: &AppState,
    user: AuthUser,
) -> Result<(PlayerState, Vec<Event>, OffsetDateTime), ApiError> {
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let mut s = load(&mut tx, state, user.user_id).await?;
    let events = domain::catch_up(&mut s, &state.rules, to_timestamp(now));
    persist(&mut tx, state, user.user_id, &s, &events).await?;
    tx.commit().await?;
    Ok((s, events, now))
}

/// `GET /me/state`: settle, persist, return the view.
pub async fn read(state: &AppState, user: AuthUser) -> Result<GameResponse, ApiError> {
    let (s, events, now) = settled(state, user).await?;
    Ok(GameResponse {
        state: StateView::new(&s, &state.rules, now),
        events,
        battle: None,
    })
}

/// Stores a fight report in the caller's transaction.
async fn store_battle(
    conn: &mut PgConnection,
    user_id: Uuid,
    report: &domain::BattleReport,
    now: OffsetDateTime,
) -> Result<BattleView, ApiError> {
    let id = crate::core::session::new_id(now);
    let value = serde_json::to_value(report).map_err(|e| ApiError::internal(&e))?;
    let clamp = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
    db::battles::insert(
        conn,
        db::battles::NewBattle {
            id,
            user_id,
            biome: report.biome.as_str(),
            difficulty: report.difficulty.as_str(),
            monster: report.monster.as_str(),
            seed: i64::try_from(report.seed).map_err(|e| ApiError::internal(&e))?,
            won: report.log.won,
            energy_spent: i32::try_from(report.energy_spent).unwrap_or(i32::MAX),
            gold: report.gold.get(),
            xp: clamp(report.xp),
            report: &value,
            at: now,
        },
    )
    .await?;
    Ok(BattleView {
        id,
        created_at: now,
        report: value,
    })
}

/// Who is asking, as every gameplay service needs it.
#[derive(Debug, Clone, Copy)]
pub struct Caller<'a> {
    pub user: AuthUser,
    pub ctx: &'a Ctx,
    pub idempotency: IdempotencyKey,
}

impl Caller<'_> {
    /// Runs `action` through [`write`] for this caller.
    pub async fn write<F>(
        self,
        state: &AppState,
        name: &'static str,
        fingerprint: Value,
        action: F,
    ) -> Result<Response, ApiError>
    where
        F: FnOnce(&PlayerState) -> Result<Action, ApiError>,
    {
        write(
            state,
            Write {
                user: self.user,
                ctx: self.ctx,
                idempotency: self.idempotency,
                name,
                fingerprint,
                action,
            },
        )
        .await
    }
}

/// One gameplay write.
pub struct Write<'a, F> {
    pub user: AuthUser,
    pub ctx: &'a Ctx,
    pub idempotency: IdempotencyKey,
    /// Audit action name, e.g. `inventory.sell`.
    pub name: &'static str,
    /// Identifies the request for idempotency (route + parameters + body).
    pub fingerprint: Value,
    /// Builds the engine action from the settled, locked state.
    pub action: F,
}

/// Runs a write through the whole pipeline and returns the response to send.
pub async fn write<F>(state: &AppState, w: Write<'_, F>) -> Result<Response, ApiError>
where
    F: FnOnce(&PlayerState) -> Result<Action, ApiError>,
{
    let now = state.clock.now();
    let ts = to_timestamp(now);
    let user_id = w.user.user_id;
    let hash: [u8; 32] = Sha256::digest(
        serde_json::to_vec(&json!({ "op": w.name, "request": w.fingerprint }))
            .map_err(|e| ApiError::internal(&e))?,
    )
    .into();

    let mut tx = state.pool.begin().await?;
    let mut s = load(&mut tx, state, user_id).await?;

    // The player lock serialises this user's requests, so a key is checked and stored
    // atomically.
    if let IdempotencyKey(Some(key)) = w.idempotency
        && let Some(stored) = db::idempotency::get(
            &mut tx,
            user_id,
            key,
            now - Duration::hours(IDEMPOTENCY_TTL_HOURS),
        )
        .await?
    {
        if !auth::ct_eq(&stored.request_hash, &hash) {
            return Err(ApiError::validation(
                "idempotency_key_reused",
                "this Idempotency-Key was used for a different request",
            ));
        }
        let status = StatusCode::from_u16(u16::try_from(stored.status).unwrap_or(200))
            .unwrap_or(StatusCode::OK);
        return Ok((status, axum::Json(stored.response)).into_response());
    }

    let mut events = domain::catch_up(&mut s, &state.rules, ts);
    let outcome = (w.action)(&s).and_then(|action| {
        domain::apply(&mut s, &state.rules, ts, &action)
            .map(|o| (action, o))
            .map_err(action_error)
    });
    let (action, outcome) = match outcome {
        Ok(v) => v,
        Err(e) => {
            // Refused: keep the settled progress, change nothing else.
            persist(&mut tx, state, user_id, &s, &events).await?;
            tx.commit().await?;
            return Err(e);
        }
    };
    let battle = match &outcome.battle {
        Some(report) => Some(store_battle(&mut tx, user_id, report, now).await?),
        None => None,
    };
    events.extend(outcome.events);

    persist(&mut tx, state, user_id, &s, &events).await?;
    let ledger = domain::Ledger::of(&events);
    crate::core::session::audit(
        &mut tx,
        state,
        w.ctx,
        Some(user_id),
        w.name,
        json!({ "action": action, "gold": ledger.gold.to_string(), "items": ledger.items.iter().map(|(k, v)| (k.as_str().to_owned(), v.to_string())).collect::<std::collections::BTreeMap<_, _>>() }),
    )
    .await?;
    let body = GameResponse {
        state: StateView::new(&s, &state.rules, now),
        events,
        battle,
    };
    let value = serde_json::to_value(&body).map_err(|e| ApiError::internal(&e))?;
    if let IdempotencyKey(Some(key)) = w.idempotency {
        db::idempotency::put(
            &mut tx,
            db::idempotency::New {
                user_id,
                key,
                request_hash: &hash,
                status: 200,
                response: &value,
                at: now,
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok((StatusCode::OK, axum::Json(value)).into_response())
}
