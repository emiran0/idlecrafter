//! Turn-based auto-battle (GAME_DESIGN §7). Pure and seeded: the same inputs and seed always
//! give the same log.
//!
//! The engine gives meaning to six stats (D27); any other `config.stats` entry is carried but
//! unused. Monster powers that buff (`stat_mod`, `heal`, `shield`) target the monster; powers
//! that hurt (`damage_over_time`, `stun`) target the player.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::ContentKey;
use crate::modifiers::Acc;
use crate::num;
use crate::rng::GameRng;
use crate::rules::{CombatConfig, Effect, Monster, Op, Power, Rules, StatRef, Trigger};
use crate::state::PlayerState;
use crate::types::{Stats, Timestamp};

pub const HP: &str = "hp";
pub const ATTACK: &str = "attack";
pub const DEFENCE: &str = "defence";
pub const SPEED: &str = "speed";
pub const CRIT_CHANCE: &str = "crit_chance";
pub const CRIT_MULT: &str = "crit_mult";

/// Stats difficulty `stat_mult` does not scale.
const UNSCALED: [&str; 2] = [CRIT_CHANCE, CRIT_MULT];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Player,
    Monster,
}

impl Side {
    #[must_use]
    pub fn other(self) -> Self {
        match self {
            Self::Player => Self::Monster,
            Self::Monster => Self::Player,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Attack,
    Crit,
    /// Damage soaked by a shield.
    Absorbed,
    Dot,
    Heal,
    Shield,
    Stun,
    Stunned,
    Buff,
}

/// One line of the battle log: `actor` did `action` to `target`. `value` is damage, healing,
/// shield or turns; `hp` is the target's HP afterwards. A damage-over-time tick or a stunned turn
/// has the same actor and target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    pub turn: u32,
    pub actor: Side,
    pub target: Side,
    pub action: Action,
    pub value: u64,
    pub hp: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleLog {
    pub won: bool,
    pub turns: u32,
    pub player_hp: u64,
    pub monster_hp: u64,
    /// Starting (maximum) HP of each side, for HP bars. Absent in reports stored before it
    /// existed (D44).
    #[serde(default)]
    pub player_max_hp: u64,
    #[serde(default)]
    pub monster_max_hp: u64,
    pub entries: Vec<LogEntry>,
}

impl BattleLog {
    /// Compact text form for snapshots and debugging.
    pub fn render(&self) -> String {
        let mut s = format!(
            "{} in {} turns (player {} hp, monster {} hp)\n",
            if self.won { "WON" } else { "LOST" },
            self.turns,
            self.player_hp,
            self.monster_hp
        );
        for e in &self.entries {
            let _ = writeln!(
                s,
                "t{:<2} {:<7} > {:<7} {:<8} {:>4}  ({} hp)",
                e.turn,
                format!("{:?}", e.actor),
                format!("{:?}", e.target),
                format!("{:?}", e.action),
                e.value,
                e.hp
            );
        }
        s
    }
}

#[derive(Debug, Clone)]
struct Fighter {
    hp: u64,
    max_hp: u64,
    base: Stats,
    /// `(stat, op, value, turns left)`.
    mods: Vec<(String, Op, f64, u32)>,
    shield: u64,
    /// `None` = until broken.
    shield_turns: Option<u32>,
    /// `(per turn, turns left)`.
    dots: Vec<(u64, u32)>,
    stunned: u32,
}

impl Fighter {
    fn new(stats: Stats) -> Self {
        let hp = num::floor_u64(stats.get(HP).copied().unwrap_or(1.0)).max(1);
        Self {
            hp,
            max_hp: hp,
            base: stats,
            mods: Vec::new(),
            shield: 0,
            shield_turns: None,
            dots: Vec::new(),
            stunned: 0,
        }
    }

    fn stat(&self, name: &str) -> f64 {
        let mut acc = Acc::default();
        for (s, op, v, _) in &self.mods {
            if s == name {
                acc.push(*op, *v);
            }
        }
        acc.apply(self.base.get(name).copied().unwrap_or(0.0))
    }

    fn alive(&self) -> bool {
        self.hp > 0
    }

    fn end_turn(&mut self) {
        for m in &mut self.mods {
            m.3 = m.3.saturating_sub(1);
        }
        self.mods.retain(|m| m.3 > 0);
        if let Some(t) = &mut self.shield_turns {
            *t = t.saturating_sub(1);
            if *t == 0 {
                self.shield = 0;
                self.shield_turns = None;
            }
        }
    }
}

/// Applies `bonus` stats on top of `stats` (missing stats count as 0).
fn add_stats(stats: &mut Stats, bonus: &Stats, scale: f64) {
    for (k, v) in bonus {
        *stats.entry(k.clone()).or_default() += v * scale;
    }
}

/// The combat stats one piece of gear gives at `tier` and `upgrade_level`: the tier's stats
/// grown by the upgrade table. Empty for equipment without stats.
pub fn gear_stats(rules: &Rules, key: &ContentKey, tier: u32, upgrade_level: u32) -> Stats {
    let mut stats = Stats::new();
    let Some(eq) = rules.equipment.get(key) else {
        return stats;
    };
    let growth = eq
        .upgrade_table
        .as_ref()
        .and_then(|t| rules.upgrade_tables.get(t))
        .map_or(0.0, |t| t.stat_growth_pct_per_level);
    let scale = 1.0 + growth / 100.0 * f64::from(upgrade_level);
    if let Some(t) = eq.tier(tier) {
        add_stats(&mut stats, &t.stats, scale);
    }
    stats
}

/// Player stats at `now`: `base + per_level × combat level + gear + active buffs`.
pub fn player_stats(s: &PlayerState, rules: &Rules, now: Timestamp) -> Stats {
    let cfg = &rules.config.combat;
    let mut stats = cfg.base.clone();
    let level = f64::from(s.level(rules, &cfg.category));
    add_stats(&mut stats, &cfg.per_level, level);
    for id in s.equipped.values() {
        let Some(inst) = s.equipment.get(id) else {
            continue;
        };
        if inst.ready_at > now {
            continue;
        }
        let gear = gear_stats(rules, &inst.key, inst.tier, inst.upgrade_level);
        add_stats(&mut stats, &gear, 1.0);
    }
    let mut buffs: std::collections::BTreeMap<&str, Acc> = std::collections::BTreeMap::new();
    for e in &s.effects {
        if let StatRef::Combat(stat) = &e.stat
            && e.expires_at > now
        {
            buffs.entry(stat).or_default().push(e.op, e.value);
        }
    }
    for (stat, acc) in buffs {
        let v = stats.entry(stat.to_owned()).or_default();
        *v = acc.apply(*v);
    }
    stats
}

/// Monster stats at a difficulty: `stats × stat_mult` (crit stats unscaled), then buffs.
pub fn monster_stats(m: &Monster, stat_mult: f64) -> Stats {
    let mut stats: Stats = m
        .stats
        .iter()
        .map(|(k, v)| {
            let scale = if UNSCALED.contains(&k.as_str()) {
                1.0
            } else {
                stat_mult
            };
            (k.clone(), v * scale)
        })
        .collect();
    let mut buffs: std::collections::BTreeMap<&str, Acc> = std::collections::BTreeMap::new();
    for b in &m.buffs {
        buffs.entry(&b.stat).or_default().push(b.op, b.value);
    }
    for (stat, acc) in buffs {
        let v = stats.entry(stat.to_owned()).or_default();
        *v = acc.apply(*v);
    }
    stats
}

struct Battle<'a> {
    cfg: &'a CombatConfig,
    rng: &'a mut GameRng,
    p: Fighter,
    m: Fighter,
    log: Vec<LogEntry>,
    turn: u32,
}

impl Battle<'_> {
    fn side(&mut self, side: Side) -> (&mut Fighter, &mut Fighter) {
        match side {
            Side::Player => (&mut self.p, &mut self.m),
            Side::Monster => (&mut self.m, &mut self.p),
        }
    }

    fn log(&mut self, actor: Side, target: Side, action: Action, value: u64, hp: u64) {
        self.log.push(LogEntry {
            turn: self.turn,
            actor,
            target,
            action,
            value,
            hp,
        });
    }

    /// A power used by `actor`.
    fn effect(&mut self, actor: Side, effect: &Effect) {
        let foe_side = actor.other();
        let (me, foe) = self.side(actor);
        let (action, value, hp, target) = match effect {
            Effect::Heal { amount } => {
                let before = me.hp;
                me.hp = me.hp.saturating_add(u64::from(*amount)).min(me.max_hp);
                (Action::Heal, me.hp - before, me.hp, actor)
            }
            Effect::Shield { amount, turns } => {
                me.shield = me.shield.saturating_add(u64::from(*amount));
                me.shield_turns = *turns;
                (Action::Shield, u64::from(*amount), me.hp, actor)
            }
            Effect::DamageOverTime { per_turn, turns } => {
                foe.dots.push((u64::from(*per_turn), *turns));
                (Action::Dot, u64::from(*per_turn), foe.hp, foe_side)
            }
            Effect::Stun { turns } => {
                foe.stunned = foe.stunned.saturating_add(*turns);
                (Action::Stun, u64::from(*turns), foe.hp, foe_side)
            }
            Effect::StatMod {
                stat: StatRef::Combat(stat),
                op,
                value,
                turns,
                ..
            } => {
                let t = turns.unwrap_or(1).max(1);
                me.mods.push((stat.clone(), *op, *value, t));
                (Action::Buff, u64::from(t), me.hp, actor)
            }
            Effect::StatMod { .. } | Effect::RestoreEnergy { .. } => return,
        };
        self.log(actor, target, action, value, hp);
    }

    /// `actor`'s turn: damage over time, then stun or an attack.
    fn act(&mut self, actor: Side) {
        let factor = self.cfg.defence_factor;
        let (me, _) = self.side(actor);
        let dot: u64 = me.dots.iter().map(|d| d.0).sum();
        for d in &mut me.dots {
            d.1 = d.1.saturating_sub(1);
        }
        me.dots.retain(|d| d.1 > 0);
        if dot > 0 {
            me.hp = me.hp.saturating_sub(dot);
            let hp = me.hp;
            self.log(actor, actor, Action::Dot, dot, hp);
            if hp == 0 {
                return;
            }
        }
        let (me, _) = self.side(actor);
        if me.stunned > 0 {
            me.stunned -= 1;
            let hp = me.hp;
            self.log(actor, actor, Action::Stunned, 0, hp);
            return;
        }
        let (lo, hi) = self.cfg.damage_roll;
        let roll = self.rng.uniform(lo, hi);
        let crit_roll = self.rng.unit();
        let target = actor.other();
        let (me, foe) = self.side(actor);
        let raw = me.stat(ATTACK) * roll - foe.stat(DEFENCE) * factor;
        let mut dmg = num::floor_u64(raw).max(1);
        let crit = crit_roll < me.stat(CRIT_CHANCE);
        if crit {
            dmg = num::floor_u64(num::f(dmg) * me.stat(CRIT_MULT)).max(1);
        }
        let absorbed = dmg.min(foe.shield);
        foe.shield -= absorbed;
        dmg -= absorbed;
        foe.hp = foe.hp.saturating_sub(dmg);
        let hp = foe.hp;
        if absorbed > 0 {
            self.log(actor, target, Action::Absorbed, absorbed, hp);
        }
        self.log(
            actor,
            target,
            if crit { Action::Crit } else { Action::Attack },
            dmg,
            hp,
        );
    }
}

/// Fights `player` against `monster` (already scaled) with `powers`. Ends within
/// `cfg.max_turns`; running out of turns is a loss.
pub fn simulate(
    cfg: &CombatConfig,
    player: Stats,
    monster: Stats,
    powers: &[Power],
    rng: &mut GameRng,
) -> BattleLog {
    let mut b = Battle {
        cfg,
        rng,
        p: Fighter::new(player),
        m: Fighter::new(monster),
        log: Vec::new(),
        turn: 0,
    };
    let mut fired = vec![false; powers.len()];
    let mut won = false;
    for turn in 1..=cfg.max_turns {
        b.turn = turn;
        for (i, pw) in powers.iter().enumerate() {
            let hit = match pw.trigger {
                Trigger::OnStart => turn == 1,
                Trigger::EveryNTurns(n) => n > 0 && turn % n == 0,
                Trigger::BelowHpPct(pct) => {
                    !fired[i]
                        && b.m.hp.saturating_mul(100) < b.m.max_hp.saturating_mul(u64::from(pct))
                }
            };
            if hit {
                fired[i] = true;
                b.effect(Side::Monster, &pw.effect);
            }
        }
        let order = if b.p.stat(SPEED) >= b.m.stat(SPEED) {
            [Side::Player, Side::Monster]
        } else {
            [Side::Monster, Side::Player]
        };
        for side in order {
            if !b.p.alive() || !b.m.alive() {
                break;
            }
            b.act(side);
        }
        if !b.m.alive() || !b.p.alive() {
            won = !b.m.alive() && b.p.alive();
            break;
        }
        b.p.end_turn();
        b.m.end_turn();
    }
    BattleLog {
        won,
        turns: b.turn,
        player_hp: b.p.hp,
        monster_hp: b.m.hp,
        player_max_hp: b.p.max_hp,
        monster_max_hp: b.m.max_hp,
        entries: b.log,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixture::{k, rules, stats};

    #[test]
    fn deterministic_and_bounded() {
        let r = rules();
        let wolf = &r.monsters[&k("wolf")];
        let p = stats(&[
            ("hp", 80.0),
            ("attack", 10.0),
            ("defence", 2.0),
            ("speed", 3.0),
        ]);
        for seed in 0..200 {
            let a = simulate(
                &r.config.combat,
                p.clone(),
                monster_stats(wolf, 1.0),
                &wolf.powers,
                &mut GameRng::new(seed, 0),
            );
            let b = simulate(
                &r.config.combat,
                p.clone(),
                monster_stats(wolf, 1.0),
                &wolf.powers,
                &mut GameRng::new(seed, 0),
            );
            assert_eq!(a, b);
            assert!(a.turns <= r.config.combat.max_turns);
            assert_eq!(a.won, a.monster_hp == 0 && a.player_hp > 0);
        }
    }

    #[test]
    fn turn_cap_is_a_loss() {
        let mut r = rules();
        r.config.combat.max_turns = 3;
        let tank = stats(&[("hp", 1e9), ("attack", 1.0), ("defence", 0.0)]);
        let log = simulate(
            &r.config.combat,
            tank.clone(),
            tank,
            &[],
            &mut GameRng::new(1, 0),
        );
        assert!(!log.won);
        assert_eq!(log.turns, 3);
        assert!(log.render().starts_with("LOST in 3 turns"));
        assert_eq!(Side::Monster.other(), Side::Player);
    }

    #[test]
    fn monster_scaling_and_buffs() {
        let r = rules();
        let s = monster_stats(&r.monsters[&k("wolf")], 2.0);
        assert!((s["hp"] - 120.0).abs() < 1e-9);
        assert!((s["crit_mult"] - 2.0).abs() < 1e-9);
        // speed 5 × 2 + 1 (buff).
        assert!((s["speed"] - 11.0).abs() < 1e-9);
    }

    #[test]
    fn player_stats_include_level_gear_and_buffs() {
        let r = rules();
        let now = Timestamp::from_unix(0);
        let mut s = PlayerState::new(&r, 1, now).unwrap();
        let base = player_stats(&s, &r, now);
        // Level 1: base 6 + 1.
        assert!((base["attack"] - 7.0).abs() < 1e-9);
        let sword = s.new_instance(k("sword"), 1, now);
        s.equipment.get_mut(&sword).unwrap().upgrade_level = 2;
        s.equipped.insert("weapon".into(), sword);
        let later = s.new_instance(k("helm"), 1, Timestamp::from_unix(99));
        s.equipped.insert("head".into(), later);
        s.equipped
            .insert("ghost".into(), crate::types::InstanceId(999));
        s.effects.push(crate::state::ActiveEffect {
            source: k("meal"),
            index: 1,
            stat: StatRef::Combat("attack".into()),
            op: Op::Mul,
            value: 2.0,
            expires_at: Timestamp::from_unix(10),
        });
        let st = player_stats(&s, &r, now);
        // (7 + 4 × 1.2) × 2.
        assert!((st["attack"] - 23.6).abs() < 1e-9, "{}", st["attack"]);
        assert!((st["defence"] - 2.0).abs() < 1e-9);
        assert!((player_stats(&s, &r, Timestamp::from_unix(10))["attack"] - 11.8).abs() < 1e-9);
    }
}
