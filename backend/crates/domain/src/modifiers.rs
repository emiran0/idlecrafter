//! Modifier evaluation: content modifiers in their time window plus active consumable buffs.
//! Factor = `(1 + Σ add) × Π mul`, never negative.

use crate::ContentKey;
use crate::rules::{ModifierStat, Op, Rules, StatRef, Target};
use crate::state::ActiveEffect;
use crate::types::Timestamp;

/// What an action or tick is about, for matching modifier targets.
#[derive(Debug, Clone, Copy, Default)]
pub struct Ctx<'a> {
    /// Up to two categories (e.g. the tool's and the produced item's).
    pub categories: [Option<&'a ContentKey>; 2],
    pub equipment: Option<&'a ContentKey>,
    pub item: Option<&'a ContentKey>,
    pub biome: Option<&'a ContentKey>,
}

impl Ctx<'_> {
    pub fn matches(&self, target: &Target) -> bool {
        match target {
            Target::Global => true,
            Target::Category(c) => self.categories.iter().flatten().any(|x| *x == c),
            Target::Equipment(e) => self.equipment == Some(e),
            Target::Item(i) => self.item == Some(i),
            Target::Biome(b) => self.biome == Some(b),
        }
    }
}

/// Accumulates `add` and `mul` parts.
#[derive(Debug, Clone, Copy)]
pub struct Acc {
    add: f64,
    mul: f64,
}

impl Default for Acc {
    fn default() -> Self {
        Self { add: 0.0, mul: 1.0 }
    }
}

impl Acc {
    pub fn push(&mut self, op: Op, value: f64) {
        match op {
            Op::Add => self.add += value,
            Op::Mul => self.mul *= value,
        }
    }

    /// Applies to a base value: `(base + Σ add) × Π mul`.
    pub fn apply(self, base: f64) -> f64 {
        (base + self.add) * self.mul
    }
}

/// Effective multiplier of `stat` for `ctx` at time `t`.
pub fn factor(
    rules: &Rules,
    effects: &[ActiveEffect],
    stat: ModifierStat,
    ctx: &Ctx<'_>,
    t: Timestamp,
) -> f64 {
    let mut acc = Acc::default();
    for m in &rules.modifiers {
        if m.stat == stat && m.from <= t && t < m.until && ctx.matches(&m.target) {
            acc.push(m.op, m.value);
        }
    }
    for e in effects {
        if let StatRef::Modifier(s, target) = &e.stat
            && *s == stat
            && t < e.expires_at
            && ctx.matches(target)
        {
            acc.push(e.op, e.value);
        }
    }
    acc.apply(1.0).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::Modifier;
    use crate::test_fixture::{k, rules};

    fn m(target: Target, op: Op, value: f64) -> Modifier {
        Modifier {
            key: k("event.x"),
            target,
            stat: ModifierStat::ProductionChance,
            op,
            value,
            from: Timestamp::from_unix(10),
            until: Timestamp::from_unix(20),
        }
    }

    #[test]
    fn windows_targets_and_ops() {
        let mut r = rules();
        r.modifiers = vec![
            m(Target::Global, Op::Mul, 2.0),
            m(Target::Category(k("mining")), Op::Add, 0.5),
            m(Target::Biome(k("forest")), Op::Mul, 10.0),
        ];
        let mining = k("mining");
        let ctx = Ctx {
            categories: [Some(&mining), None],
            ..Ctx::default()
        };
        let at = |t| {
            factor(
                &r,
                &[],
                ModifierStat::ProductionChance,
                &ctx,
                Timestamp::from_unix(t),
            )
        };
        assert!((at(9) - 1.0).abs() < 1e-9);
        assert!((at(10) - 3.0).abs() < 1e-9);
        assert!((at(20) - 1.0).abs() < 1e-9);
        assert!(
            (factor(
                &r,
                &[],
                ModifierStat::XpGain,
                &ctx,
                Timestamp::from_unix(15)
            ) - 1.0)
                .abs()
                < 1e-9
        );

        let effect = ActiveEffect {
            source: k("potion"),
            index: 0,
            stat: StatRef::Modifier(ModifierStat::ProductionChance, Target::Item(k("ore"))),
            op: Op::Mul,
            value: 1.5,
            expires_at: Timestamp::from_unix(5),
        };
        let ore = k("ore");
        let ictx = Ctx {
            item: Some(&ore),
            ..Ctx::default()
        };
        let f = |t| {
            factor(
                &r,
                std::slice::from_ref(&effect),
                ModifierStat::ProductionChance,
                &ictx,
                Timestamp::from_unix(t),
            )
        };
        assert!((f(4) - 1.5).abs() < 1e-9);
        assert!((f(5) - 1.0).abs() < 1e-9);
        assert!(!ictx.matches(&Target::Equipment(k("x"))));
        assert!(!ictx.matches(&Target::Biome(k("x"))));
        let mut neg = rules();
        neg.modifiers = vec![m(Target::Global, Op::Add, -5.0)];
        let f = factor(
            &neg,
            &[],
            ModifierStat::ProductionChance,
            &ctx,
            Timestamp::from_unix(15),
        );
        assert!(f.abs() < 1e-9);
    }
}
