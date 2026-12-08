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
    /// Market listing writes only: the listing.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Object>)]
    pub listing: Option<Value>,
    /// Market purchases only: the trade.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Object>)]
    pub trade: Option<Value>,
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
        ActionError::InvalidQuantity | ActionError::Overflow | ActionError::PriceOutOfRange => {
            StatusCode::UNPROCESSABLE_ENTITY
        }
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

/// Locks (or creates) one player in the caller's transaction, settles it to `now` and collects
/// what the market owes it. [`Session`] wraps this; operator tooling (`crate::admin`) calls it
/// for several players in one transaction, locking them in user-id order.
pub async fn open_player(
    conn: &mut PgConnection,
    state: &AppState,
    user_id: Uuid,
    now: OffsetDateTime,
    ctx: Option<&Ctx>,
) -> Result<(PlayerState, Vec<Event>), ApiError> {
    let mut player = load(conn, state, user_id).await?;
    let mut events = domain::catch_up(&mut player, &state.rules, to_timestamp(now));
    collect_market(conn, state, user_id, &mut player, &mut events, now, ctx).await?;
    Ok((player, events))
}

/// Writes the state, the rank projection and the outbox row (events) in the caller's tx.
pub async fn persist(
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

/// One player's locked, settled state inside an open transaction: the shared core of every
/// gameplay read and write (ARCHITECTURE §5). Features that also touch their own tables (the
/// market) use it directly and run their queries on [`Session::tx`].
pub struct Session {
    pub tx: sqlx::Transaction<'static, sqlx::Postgres>,
    pub user_id: Uuid,
    pub player: PlayerState,
    /// Everything that happened so far in this request.
    pub events: Vec<Event>,
    pub now: OffsetDateTime,
}

impl Session {
    /// Locks (or creates) the player, settles to now and collects what the market owes them
    /// (sale proceeds, returned escrow; D40).
    pub async fn begin(
        state: &AppState,
        user_id: Uuid,
        ctx: Option<&Ctx>,
    ) -> Result<Self, ApiError> {
        let now = state.clock.now();
        let mut tx = state.pool.begin().await?;
        let (player, events) = open_player(&mut tx, state, user_id, now, ctx).await?;
        Ok(Self {
            tx,
            user_id,
            player,
            events,
            now,
        })
    }

    pub fn ts(&self) -> domain::Timestamp {
        to_timestamp(self.now)
    }

    /// A stored response for this idempotency key, or `idempotency_key_reused`. Checked under
    /// the player lock, so a key is checked and stored atomically.
    pub async fn replay(
        &mut self,
        key: IdempotencyKey,
        hash: &[u8; 32],
    ) -> Result<Option<Response>, ApiError> {
        let IdempotencyKey(Some(key)) = key else {
            return Ok(None);
        };
        let since = self.now - Duration::hours(IDEMPOTENCY_TTL_HOURS);
        let Some(stored) = db::idempotency::get(&mut self.tx, self.user_id, key, since).await?
        else {
            return Ok(None);
        };
        if !auth::ct_eq(&stored.request_hash, hash) {
            return Err(ApiError::validation(
                "idempotency_key_reused",
                "this Idempotency-Key was used for a different request",
            ));
        }
        let status = StatusCode::from_u16(u16::try_from(stored.status).unwrap_or(200))
            .unwrap_or(StatusCode::OK);
        Ok(Some((status, axum::Json(stored.response)).into_response()))
    }

    /// Runs an engine action on the settled state. On `Err` nothing but the settle remains.
    pub fn apply(
        &mut self,
        state: &AppState,
        action: &Action,
    ) -> Result<domain::Outcome, ApiError> {
        let ts = self.ts();
        let out =
            domain::apply(&mut self.player, &state.rules, ts, action).map_err(action_error)?;
        self.events.extend(out.events.iter().cloned());
        Ok(out)
    }

    /// A refused request: keeps the settled progress, commits, and returns the error.
    pub async fn refuse(mut self, state: &AppState, err: ApiError) -> ApiError {
        let done = async {
            persist(
                &mut self.tx,
                state,
                self.user_id,
                &self.player,
                &self.events,
            )
            .await?;
            self.tx.commit().await?;
            Ok::<_, ApiError>(())
        }
        .await;
        match done {
            Ok(()) => err,
            Err(e) => e,
        }
    }

    /// Persists state, rank, outbox and (for writes) audit, then commits. Returns the view.
    pub async fn commit(
        mut self,
        state: &AppState,
    ) -> Result<(PlayerState, Vec<Event>, OffsetDateTime), ApiError> {
        persist(
            &mut self.tx,
            state,
            self.user_id,
            &self.player,
            &self.events,
        )
        .await?;
        self.tx.commit().await?;
        Ok((self.player, self.events, self.now))
    }
}

/// Request hash for idempotency: the operation name and its parameters.
pub fn request_hash(name: &str, fingerprint: &Value) -> Result<[u8; 32], ApiError> {
    let bytes = serde_json::to_vec(&json!({ "op": name, "request": fingerprint }))
        .map_err(|e| ApiError::internal(&e))?;
    Ok(Sha256::digest(bytes).into())
}

/// Writes the audit row of a gameplay write: the action and its net gold/item effect.
pub async fn audit_write(
    conn: &mut PgConnection,
    state: &AppState,
    ctx: &Ctx,
    user_id: Uuid,
    name: &str,
    action: &Value,
    events: &[Event],
) -> Result<(), ApiError> {
    let ledger = domain::Ledger::of(events);
    let items: std::collections::BTreeMap<_, _> = ledger
        .items
        .iter()
        .map(|(k, v)| (k.as_str().to_owned(), v.to_string()))
        .collect();
    crate::core::session::audit(
        conn,
        state,
        ctx,
        Some(user_id),
        name,
        json!({ "action": action, "gold": ledger.gold.to_string(), "items": items }),
    )
    .await
}

/// Stores a successful write's response under its idempotency key.
pub async fn remember(
    conn: &mut PgConnection,
    user_id: Uuid,
    key: IdempotencyKey,
    hash: &[u8; 32],
    body: &Value,
    at: OffsetDateTime,
) -> Result<(), ApiError> {
    if let IdempotencyKey(Some(key)) = key {
        db::idempotency::put(
            conn,
            db::idempotency::New {
                user_id,
                key,
                request_hash: hash,
                status: 200,
                response: body,
                at,
            },
        )
        .await?;
    }
    Ok(())
}

/// Delivers market proceeds and returned escrow to the (locked) seller. A failure (content
/// removed, overflow) is logged and retried on a later request; it never blocks play.
async fn collect_market(
    conn: &mut PgConnection,
    state: &AppState,
    user_id: Uuid,
    player: &mut PlayerState,
    events: &mut Vec<Event>,
    now: OffsetDateTime,
    ctx: Option<&Ctx>,
) -> Result<(), ApiError> {
    let mut pending = db::market::pending_for(conn, user_id, now).await?;
    if pending.is_empty() {
        return Ok(());
    }
    let mut items = domain::QtyMap::new();
    for (k, q) in &pending.items {
        let (Ok(key), Ok(q)) = (domain::ContentKey::new(k.as_str()), u64::try_from(*q)) else {
            continue;
        };
        let e = items.entry(key).or_default();
        *e = e.saturating_add(q);
    }
    // An instance whose equipment can't be delivered (unreadable, or gone from content) stays
    // pending on its listing; it never holds back the rest.
    let mut instances = Vec::new();
    let mut held = Vec::new();
    for (listing, v) in &pending.instances {
        match serde_json::from_value::<domain::actions::market::InstanceSnapshot>(v.clone()) {
            Ok(snap) if state.rules.equipment.contains_key(&snap.equipment) => instances.push(snap),
            _ => held.push(*listing),
        }
    }
    if !held.is_empty() {
        tracing::warn!(user_id = %user_id, listings = ?held, "market escrow held back: unknown equipment");
        pending.listing_ids.retain(|id| !held.contains(id));
    }
    let proceeds = domain::Gold::new(pending.proceeds).unwrap_or(domain::Gold::ZERO);
    let action = Action::MarketCollect {
        proceeds,
        items,
        instances,
    };
    let mut next = player.clone();
    match domain::apply(&mut next, &state.rules, to_timestamp(now), &action) {
        Ok(out) => {
            *player = next;
            db::market::mark_collected(conn, &pending, now).await?;
            let payload = json!({
                "proceeds": pending.proceeds,
                "trades": pending.trade_ids,
                "listings": pending.listing_ids,
            });
            db::audit::record(
                conn,
                db::audit::Entry {
                    user_id: Some(user_id),
                    action: "market.collect",
                    request_id: ctx.and_then(|c| c.request_id.as_deref()),
                    payload,
                    at: now,
                },
            )
            .await?;
            events.extend(out.events);
        }
        Err(e) => {
            tracing::error!(user_id = %user_id, error = %e, "market collection refused; will retry");
        }
    }
    Ok(())
}

/// The caller's state settled to now and persisted (the ARCHITECTURE §5 read path).
pub async fn settled(
    state: &AppState,
    user: AuthUser,
) -> Result<(PlayerState, Vec<Event>, OffsetDateTime), ApiError> {
    Session::begin(state, user.user_id, None)
        .await?
        .commit(state)
        .await
}

/// `GET /me/state`: settle, persist, return the view.
pub async fn read(state: &AppState, user: AuthUser) -> Result<GameResponse, ApiError> {
    let (s, events, now) = settled(state, user).await?;
    Ok(GameResponse {
        state: StateView::new(&s, &state.rules, now),
        events,
        battle: None,
        listing: None,
        trade: None,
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
    let hash = request_hash(w.name, &w.fingerprint)?;
    let mut session = Session::begin(state, w.user.user_id, Some(w.ctx)).await?;
    if let Some(stored) = session.replay(w.idempotency, &hash).await? {
        return Ok(stored);
    }
    let result = (w.action)(&session.player).and_then(|action| {
        let out = session.apply(state, &action)?;
        Ok((action, out))
    });
    let (action, outcome) = match result {
        Ok(v) => v,
        Err(e) => return Err(session.refuse(state, e).await),
    };
    let battle = match &outcome.battle {
        Some(report) => {
            Some(store_battle(&mut session.tx, session.user_id, report, session.now).await?)
        }
        None => None,
    };
    let action_json = serde_json::to_value(&action).map_err(|e| ApiError::internal(&e))?;
    audit_write(
        &mut session.tx,
        state,
        w.ctx,
        session.user_id,
        w.name,
        &action_json,
        &session.events,
    )
    .await?;
    finish(state, session, w.idempotency, &hash, battle, None, None).await
}

/// Builds the `{ state, events, … }` body, remembers it for the idempotency key, persists and
/// commits.
pub async fn finish(
    state: &AppState,
    mut session: Session,
    key: IdempotencyKey,
    hash: &[u8; 32],
    battle: Option<BattleView>,
    listing: Option<Value>,
    trade: Option<Value>,
) -> Result<Response, ApiError> {
    let body = GameResponse {
        state: StateView::new(&session.player, &state.rules, session.now),
        events: session.events.clone(),
        battle,
        listing,
        trade,
    };
    let value = serde_json::to_value(&body).map_err(|e| ApiError::internal(&e))?;
    remember(
        &mut session.tx,
        session.user_id,
        key,
        hash,
        &value,
        session.now,
    )
    .await?;
    session.commit(state).await?;
    Ok((StatusCode::OK, axum::Json(value)).into_response())
}
