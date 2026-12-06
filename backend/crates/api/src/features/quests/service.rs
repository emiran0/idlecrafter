use axum::response::Response;
use domain::Action;
use domain::actions::quests::{goals_met, progress};
use serde_json::json;

use super::dto::{ClaimedQuest, OpenQuest, QuestsResponse};
use crate::core::error::ApiError;
use crate::core::extract::{AuthUser, content_key};
use crate::core::gameplay::{self, Caller};
use crate::core::state::AppState;
use crate::core::view::{GoalView, to_datetime};

pub async fn list(state: &AppState, user: AuthUser) -> Result<QuestsResponse, ApiError> {
    let (s, _, _) = gameplay::settled(state, user).await?;
    let rules = &state.rules;
    let group = |k: &domain::ContentKey| {
        rules
            .quests
            .get(k)
            .map_or_else(String::new, |q| q.group.as_str().to_owned())
    };
    let open = s
        .quests
        .open
        .iter()
        .map(|(k, q)| OpenQuest {
            key: k.as_str().to_owned(),
            group: group(k),
            unlocked_at: to_datetime(q.unlocked_at),
            ready: goals_met(&s, rules, k),
            goals: progress(&s, rules, k)
                .into_iter()
                .map(|(current, target)| GoalView { current, target })
                .collect(),
        })
        .collect();
    let claimed = s
        .quests
        .claimed
        .iter()
        .map(|k| ClaimedQuest {
            key: k.as_str().to_owned(),
            group: group(k),
        })
        .collect();
    Ok(QuestsResponse { open, claimed })
}

pub async fn claim(state: &AppState, caller: Caller<'_>, key: &str) -> Result<Response, ApiError> {
    let quest = content_key(key)?;
    caller
        .write(state, "quests.claim", json!({ "quest": key }), |_| {
            Ok(Action::ClaimQuest { quest })
        })
        .await
}
