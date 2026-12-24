use axum::http::StatusCode;
use db::leaderboard::Key;
use time::{Duration, OffsetDateTime};

use super::dto::{Entry, LeaderboardPage, MyRank, PageQuery};
use crate::core::error::ApiError;
use crate::core::extract::AuthUser;
use crate::core::gameplay;
use crate::core::state::AppState;

pub const DEFAULT_LIMIT: u32 = 50;
pub const MAX_LIMIT: u32 = 100;
/// The first page is cached this long (GAME_DESIGN §10).
pub const CACHE_SECS: i64 = 30;

fn invalid_cursor() -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, "invalid_cursor", "Invalid cursor")
}

/// `<level>_<xp>_<reached_at µs>_<user_id>`; opaque to clients.
fn encode(k: &Key) -> String {
    let micros = k.reached_at.unix_timestamp_nanos() / 1000;
    format!(
        "{}_{}_{}_{}",
        k.total_level,
        k.total_xp,
        micros,
        k.user_id.simple()
    )
}

fn decode(s: &str) -> Result<Key, ApiError> {
    let parts: Vec<&str> = s.split('_').collect();
    let [lvl, xp, micros, id] = parts.as_slice() else {
        return Err(invalid_cursor());
    };
    let micros: i128 = micros.parse().map_err(|_| invalid_cursor())?;
    Ok(Key {
        total_level: lvl.parse().map_err(|_| invalid_cursor())?,
        total_xp: xp.parse().map_err(|_| invalid_cursor())?,
        reached_at: OffsetDateTime::from_unix_timestamp_nanos(micros * 1000)
            .map_err(|_| invalid_cursor())?,
        user_id: id.parse().map_err(|_| invalid_cursor())?,
    })
}

fn same_place(a: &Key, b: &Key) -> bool {
    a.total_level == b.total_level && a.total_xp == b.total_xp && a.reached_at == b.reached_at
}

pub async fn page(state: &AppState, q: PageQuery) -> Result<LeaderboardPage, ApiError> {
    let limit = q.limit.unwrap_or(DEFAULT_LIMIT);
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(ApiError::validation(
            "invalid_limit",
            format!("limit must be 1-{MAX_LIMIT}"),
        ));
    }
    let after = q.cursor.as_deref().map(decode).transpose()?;
    let now = state.clock.now();
    let cache_key = format!("leaderboard:{limit}");
    if after.is_none()
        && let Some(hit) = state.cache.get(&cache_key, now)
        && let Ok(page) = serde_json::from_value(hit)
    {
        return Ok(page);
    }

    // One moment for all queries: a player gaining XP in between would count as ahead of
    // their own row, and the board would start at 2.
    let mut conn = db::snapshot(&state.pool).await?;
    let rows = db::leaderboard::page(&mut conn, after, i64::from(limit) + 1).await?;
    let more = rows.len() > usize::try_from(limit).unwrap_or(usize::MAX);
    let rows = &rows[..rows.len().min(usize::try_from(limit).unwrap_or(usize::MAX))];

    let mut entries = Vec::with_capacity(rows.len());
    if let Some(first) = rows.first() {
        let k = first.key();
        let ahead = db::leaderboard::ahead_of(&mut conn, &k).await?;
        let position = ahead + db::leaderboard::ties_before(&mut conn, &k).await?;
        let mut prev: Option<(Key, i64)> = None;
        for (i, r) in rows.iter().enumerate() {
            let key = r.key();
            let rank = match prev {
                Some((p, rank)) if same_place(&p, &key) => rank,
                None => ahead + 1,
                Some(_) => position + i64::try_from(i).unwrap_or(i64::MAX) + 1,
            };
            prev = Some((key, rank));
            entries.push(Entry {
                rank,
                user_id: r.user_id,
                username: r.username.clone(),
                total_level: r.total_level,
                total_xp: r.total_xp,
            });
        }
    }
    let next_cursor = if more {
        rows.last().map(|r| encode(&r.key()))
    } else {
        None
    };
    let page = LeaderboardPage {
        entries,
        next_cursor,
    };
    if after.is_none()
        && let Ok(v) = serde_json::to_value(&page)
    {
        state
            .cache
            .put(cache_key, v, now, Duration::seconds(CACHE_SECS));
    }
    Ok(page)
}

pub async fn me(state: &AppState, user: AuthUser) -> Result<MyRank, ApiError> {
    // Settling creates the player (and its rank row) on first use.
    gameplay::settled(state, user).await?;
    let mut conn = db::snapshot(&state.pool).await?;
    let row = db::leaderboard::of_user(&mut conn, user.user_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let ahead = db::leaderboard::ahead_of(&mut conn, &row.key()).await?;
    Ok(MyRank {
        rank: ahead + 1,
        total_level: row.total_level,
        total_xp: row.total_xp,
        players: db::leaderboard::players(&mut conn).await?,
    })
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn cursor_round_trips_and_rejects_garbage() {
        let k = Key {
            total_level: 12,
            total_xp: 3456,
            reached_at: time::macros::datetime!(2027-01-01 12:00:00.123456 UTC),
            user_id: uuid::Uuid::from_u128(42),
        };
        assert_eq!(decode(&encode(&k)).unwrap(), k);
        for bad in ["", "1_2_3", "a_2_3_x", "1_2_3_notauuid", "1_2_3_4_5"] {
            assert_eq!(decode(bad).unwrap_err().code, "invalid_cursor", "{bad}");
        }
    }
}
