//! Levels and XP: the single implementation of total level and total XP (LEGACY bug 13).

use std::collections::BTreeMap;

use crate::ContentKey;
use crate::events::Event;
use crate::num;
use crate::rules::{LevelCurve, Rules};
use crate::state::PlayerState;

/// Level reached with `xp` total XP on `curve` (≥ 1, ≤ the curve's max level).
pub fn level_for(curve: &LevelCurve, xp: u64) -> u32 {
    match curve {
        LevelCurve::Table(table) => {
            let n = table.iter().take_while(|need| **need <= xp).count();
            u32::try_from(n).unwrap_or(u32::MAX).max(1)
        }
        LevelCurve::Geometric {
            first,
            ratio,
            max_level,
        } => {
            let mut level = 1;
            let mut need = num::f(*first);
            while level < *max_level && need <= num::f(xp) {
                level += 1;
                need *= ratio;
            }
            level
        }
    }
}

/// Where the level reached with `xp` starts, and the XP needed for the next one (`None` at the
/// curve's max level). Consistent with [`level_for`]: `level_for(start) == level` and
/// `level_for(next) == level + 1` (the app shows these, D50).
pub fn level_bounds(curve: &LevelCurve, xp: u64) -> (u64, Option<u64>) {
    let level = level_for(curve, xp);
    match curve {
        LevelCurve::Table(table) => {
            let at = |l: u32| table.get(usize::try_from(l).ok()?).copied();
            let start = if level >= 2 {
                at(level - 1).unwrap_or(0)
            } else {
                0
            };
            (start, at(level))
        }
        LevelCurve::Geometric {
            first,
            ratio,
            max_level,
        } => {
            // Level L + 1 is reached at `first · ratio^(L-1)` (same float walk as `level_for`).
            let mut need = num::f(*first);
            let mut start = 0;
            for _ in 1..level {
                start = num::ceil_u64(need);
                need *= ratio;
            }
            let next = (level < *max_level).then(|| num::ceil_u64(need));
            (start, next)
        }
    }
}

/// Level of `category` with `xp`; 1 for an unknown category.
pub fn level(rules: &Rules, category: &ContentKey, xp: u64) -> u32 {
    rules
        .categories
        .get(category)
        .map_or(1, |c| level_for(&c.level_curve, xp))
}

/// Total level = sum of every category's level (GAME_DESIGN §2).
pub fn total_level(rules: &Rules, xp: &BTreeMap<ContentKey, u64>) -> u64 {
    rules
        .categories
        .iter()
        .map(|(k, c)| u64::from(level_for(&c.level_curve, xp.get(k).copied().unwrap_or(0))))
        .sum()
}

/// Total XP = sum of every category's XP.
pub fn total_xp(xp: &BTreeMap<ContentKey, u64>) -> u64 {
    xp.values().fold(0u64, |a, b| a.saturating_add(*b))
}

/// Adds XP to a category and reports level-ups. XP saturates; it is never lost below the cap.
pub fn grant_xp(
    state: &mut PlayerState,
    rules: &Rules,
    category: &ContentKey,
    amount: u64,
    out: &mut Vec<Event>,
) {
    if amount == 0 || !rules.categories.contains_key(category) {
        return;
    }
    let before = state.level(rules, category);
    let xp = state.xp.entry(category.clone()).or_default();
    *xp = xp.saturating_add(amount);
    out.push(Event::XpGained {
        category: category.clone(),
        amount,
    });
    let after = state.level(rules, category);
    for level in before + 1..=after {
        out.push(Event::LevelUp {
            category: category.clone(),
            level,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixture::{k, rules};
    use crate::types::Timestamp;

    #[test]
    fn bounds_match_levels() {
        let t = LevelCurve::Table(vec![0, 10, 30]);
        assert_eq!(level_bounds(&t, 0), (0, Some(10)));
        assert_eq!(level_bounds(&t, 15), (10, Some(30)));
        assert_eq!(level_bounds(&t, 1_000), (30, None));
        let g = LevelCurve::Geometric {
            first: 100,
            ratio: 1.5,
            max_level: 4,
        };
        assert_eq!(level_bounds(&g, 0), (0, Some(100)));
        assert_eq!(level_bounds(&g, 100), (100, Some(150)));
        assert_eq!(level_bounds(&g, 150), (150, Some(225)));
        assert_eq!(level_bounds(&g, 10_000), (225, None));
    }

    proptest::proptest! {
        /// The bounds bracket `xp` and sit exactly on the level changes.
        #[test]
        fn bounds_bracket_xp(xp in 0u64..5_000_000, first in 1u64..1_000, ratio in 1.01f64..3.0, max in 2u32..60) {
            for c in [
                LevelCurve::Geometric { first, ratio, max_level: max },
                LevelCurve::Table(vec![0, first, first * 3, first * 10]),
            ] {
                let level = level_for(&c, xp);
                let (start, next) = level_bounds(&c, xp);
                proptest::prop_assert!(start <= xp);
                proptest::prop_assert_eq!(level_for(&c, start), level);
                if let Some(n) = next {
                    proptest::prop_assert!(n > xp);
                    proptest::prop_assert_eq!(level_for(&c, n), level + 1);
                    proptest::prop_assert_eq!(level_for(&c, n - 1), level);
                }
            }
        }
    }

    #[test]
    fn table_curve() {
        let c = LevelCurve::Table(vec![0, 10, 30]);
        assert_eq!(level_for(&c, 0), 1);
        assert_eq!(level_for(&c, 9), 1);
        assert_eq!(level_for(&c, 10), 2);
        assert_eq!(level_for(&c, 1_000), 3);
        assert_eq!(level_for(&LevelCurve::Table(vec![]), 5), 1);
    }

    #[test]
    fn geometric_curve() {
        let c = LevelCurve::Geometric {
            first: 500,
            ratio: 2.5,
            max_level: 10,
        };
        assert_eq!(level_for(&c, 499), 1);
        assert_eq!(level_for(&c, 500), 2);
        assert_eq!(level_for(&c, 1_250), 3);
        assert_eq!(level_for(&c, 762_939), 9);
        assert_eq!(level_for(&c, 762_940), 10);
        assert_eq!(level_for(&c, u64::MAX), 10);
    }

    #[test]
    fn grant_and_totals() {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, Timestamp::from_unix(0)).unwrap();
        let mut ev = Vec::new();
        grant_xp(&mut s, &r, &k("mining"), 35, &mut ev);
        assert_eq!(
            ev,
            vec![
                Event::XpGained {
                    category: k("mining"),
                    amount: 35
                },
                Event::LevelUp {
                    category: k("mining"),
                    level: 2
                },
                Event::LevelUp {
                    category: k("mining"),
                    level: 3
                },
            ]
        );
        grant_xp(&mut s, &r, &k("nope"), 5, &mut ev);
        grant_xp(&mut s, &r, &k("mining"), 0, &mut ev);
        assert_eq!(ev.len(), 3);
        assert_eq!(total_level(&r, &s.xp), 5);
        assert_eq!(total_xp(&s.xp), 35);
        assert_eq!(level(&r, &k("nope"), 99), 1);
        grant_xp(&mut s, &r, &k("mining"), u64::MAX, &mut ev);
        assert_eq!(total_xp(&s.xp), u64::MAX);
    }
}
