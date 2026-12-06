use super::dto::{AchievementView, AchievementsResponse, TierView};
use crate::core::error::ApiError;
use crate::core::extract::AuthUser;
use crate::core::gameplay;
use crate::core::state::AppState;

pub async fn list(state: &AppState, user: AuthUser) -> Result<AchievementsResponse, ApiError> {
    let (s, _, _) = gameplay::settled(state, user).await?;
    let achievements = state
        .rules
        .achievements
        .iter()
        .map(|(key, a)| {
            let reached = s.achievements.get(key).copied().unwrap_or(0);
            AchievementView {
                key: key.as_str().to_owned(),
                category: a.category.as_str().to_owned(),
                stat: a.stat.clone(),
                value: s.stats.get(&a.stat).copied().unwrap_or(0),
                tiers_reached: reached,
                tiers: a
                    .tiers
                    .iter()
                    .map(|&(at, xp)| TierView { at, xp })
                    .collect(),
                next_at: usize::try_from(reached)
                    .ok()
                    .and_then(|i| a.tiers.get(i))
                    .map(|t| t.0),
            }
        })
        .collect();
    Ok(AchievementsResponse { achievements })
}
