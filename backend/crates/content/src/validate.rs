//! Content validation rules (docs/CONTENT.md §4). Each rule reports a stable code.
// One function per content kind reads best as a flat list of rules, and the short names
// (`f` file, `k` key, `c` content) repeat in every rule.
#![allow(clippy::too_many_lines, clippy::many_single_char_names)]

use std::collections::{BTreeMap, BTreeSet};

use domain::ContentKey;

use crate::diag::Diags;
use crate::load::{CONFIG_FILE, Content};
use crate::schema::{
    CountMode, Effect, EquipmentKind, LevelCurve, ModifierStat, Objective, QtyMap, Stats, Trigger,
    Unlock,
};
use crate::source::Sources;

pub(crate) fn validate(c: &Content, sources: &Sources, strict: bool, d: &mut Diags) {
    let mut v = V { c, d };
    v.config();
    v.categories();
    v.items();
    v.equipment();
    v.producers();
    v.recipes();
    v.consumables();
    v.upgrade_tables();
    v.monsters();
    v.biomes();
    v.loot_tables();
    v.quests();
    v.achievements();
    v.modifiers();
    v.deprecated_produced();
    v.reachability();
    v.icons(sources, strict);
    v.scenes(sources, strict);
}

struct V<'a> {
    c: &'a Content,
    d: &'a mut Diags,
}

impl V<'_> {
    // --- shared helpers --------------------------------------------------------------------

    fn err(&mut self, code: &'static str, file: &str, key: &str, msg: impl Into<String>) {
        self.d.error(code, file, Some(key), msg);
    }

    fn is_item(&self, k: &ContentKey) -> bool {
        self.c.items.contains_key(k)
    }

    fn item_ref(&mut self, file: &str, key: &str, what: &str, item: &ContentKey) {
        if !self.is_item(item) {
            self.err(
                "dangling-ref",
                file,
                key,
                format!("{what} `{item}` is not a defined item"),
            );
        }
    }

    /// Items with quantities: every item must exist and every quantity must be > 0.
    fn qty_map(&mut self, file: &str, key: &str, what: &str, map: &QtyMap) {
        for (item, qty) in map {
            self.item_ref(file, key, what, item);
            if *qty == 0 {
                self.err(
                    "non-positive-cost",
                    file,
                    key,
                    format!("{what} `{item}` has quantity 0"),
                );
            }
        }
    }

    fn category_ref(&mut self, file: &str, key: &str, what: &str, cat: &ContentKey) {
        if !self.c.categories.contains_key(cat) {
            self.err(
                "dangling-ref",
                file,
                key,
                format!("{what} `{cat}` is not a defined category"),
            );
        }
    }

    fn level_req(&mut self, file: &str, key: &str, req: &BTreeMap<ContentKey, u32>) {
        for (cat, level) in req {
            self.category_ref(file, key, "level requirement category", cat);
            if let Some(entry) = self.c.categories.get(cat) {
                let max = entry.level_curve.max_level();
                if *level == 0 || *level > max {
                    self.err(
                        "bad-value",
                        file,
                        key,
                        format!("level {level} for `{cat}` is outside 1..={max}"),
                    );
                }
            }
        }
    }

    fn chance(&mut self, file: &str, key: &str, what: &str, chance: f64) {
        if !(chance > 0.0 && chance <= 1.0) {
            self.err(
                "chance-range",
                file,
                key,
                format!("{what} chance {chance} must be in (0, 1]"),
            );
        }
    }

    fn duration(&mut self, file: &str, key: &str, what: &str, seconds: u32) {
        if seconds == 0 {
            self.err(
                "non-positive-duration",
                file,
                key,
                format!("{what} must be > 0"),
            );
        }
    }

    fn positive(&mut self, file: &str, key: &str, what: &str, value: f64) {
        if !(value.is_finite() && value > 0.0) {
            self.err(
                "bad-value",
                file,
                key,
                format!("{what} must be > 0 (got {value})"),
            );
        }
    }

    fn is_player_stat(&self, stat: &str) -> bool {
        self.c.config.stats.iter().any(|s| s == stat)
    }

    fn stat_names(&mut self, file: &str, key: &str, stats: &Stats) {
        for (name, value) in stats {
            if !self.is_player_stat(name) {
                self.err(
                    "dangling-ref",
                    file,
                    key,
                    format!("stat `{name}` is not listed in config.stats"),
                );
            }
            if !value.is_finite() {
                self.err(
                    "bad-value",
                    file,
                    key,
                    format!("stat `{name}` is not a finite number"),
                );
            }
        }
    }

    /// `global | category:<k> | equipment:<k> | item:<k> | biome:<k>`
    fn target(&mut self, file: &str, key: &str, target: &str) {
        if target == "global" {
            return;
        }
        let ok = match target.split_once(':') {
            Some((kind, k)) => match ContentKey::new(k) {
                Ok(k) => match kind {
                    "category" => self.c.categories.contains_key(&k),
                    "equipment" => self.c.equipment.contains_key(&k),
                    "item" => self.c.items.contains_key(&k),
                    "biome" => self.c.biomes.contains_key(&k),
                    _ => false,
                },
                Err(_) => false,
            },
            None => false,
        };
        if !ok {
            self.err(
                "dangling-ref",
                file,
                key,
                format!(
                    "target `{target}` must be `global` or `category|equipment|item|biome:<key>` \
                     naming something that exists"
                ),
            );
        }
    }

    fn effect(&mut self, file: &str, key: &str, effect: &Effect, in_combat: bool) {
        match effect {
            Effect::StatMod {
                stat,
                value,
                duration_seconds,
                turns,
                target,
                ..
            } => {
                if !self.is_player_stat(stat) && ModifierStat::parse(stat).is_none() {
                    self.err(
                        "dangling-ref",
                        file,
                        key,
                        format!(
                            "stat_mod stat `{stat}` is neither in config.stats nor a modifier stat"
                        ),
                    );
                }
                if !value.is_finite() {
                    self.err(
                        "bad-value",
                        file,
                        key,
                        "stat_mod value is not a finite number",
                    );
                }
                if in_combat {
                    match turns {
                        Some(t) if *t > 0 => {}
                        _ => self.err(
                            "non-positive-duration",
                            file,
                            key,
                            "a combat stat_mod needs `turns` > 0",
                        ),
                    }
                } else {
                    match duration_seconds {
                        Some(s) if *s > 0 => {}
                        _ => self.err(
                            "non-positive-duration",
                            file,
                            key,
                            "a consumable stat_mod needs `duration_seconds` > 0",
                        ),
                    }
                }
                if let Some(t) = target {
                    self.target(file, key, t);
                }
            }
            Effect::Heal { amount } | Effect::RestoreEnergy { amount } => {
                if *amount == 0 {
                    self.err("bad-value", file, key, "effect amount must be > 0");
                }
                if in_combat && matches!(effect, Effect::RestoreEnergy { .. }) {
                    self.err(
                        "bad-value",
                        file,
                        key,
                        "restore_energy can't be a combat power",
                    );
                }
            }
            Effect::DamageOverTime { per_turn, turns } => {
                if *per_turn == 0 {
                    self.err(
                        "bad-value",
                        file,
                        key,
                        "damage_over_time per_turn must be > 0",
                    );
                }
                if *turns == 0 {
                    self.err(
                        "non-positive-duration",
                        file,
                        key,
                        "damage_over_time turns must be > 0",
                    );
                }
            }
            Effect::Shield { amount, turns } => {
                if *amount == 0 {
                    self.err("bad-value", file, key, "shield amount must be > 0");
                }
                if *turns == Some(0) {
                    self.err(
                        "non-positive-duration",
                        file,
                        key,
                        "shield turns must be > 0",
                    );
                }
            }
            Effect::Stun { turns } => {
                if *turns == 0 {
                    self.err("non-positive-duration", file, key, "stun turns must be > 0");
                }
            }
        }
    }

    fn unlock(&mut self, file: &str, key: &str, unlock: &Unlock) {
        self.level_req(file, key, &unlock.level);
        if let Some(q) = &unlock.quest
            && !self.c.quests.contains_key(q)
        {
            self.err(
                "dangling-ref",
                file,
                key,
                format!("unlock quest `{q}` is not a defined quest"),
            );
        }
    }

    // --- per kind ------------------------------------------------------------------------

    fn config(&mut self) {
        let cfg = &self.c.config;
        let f = CONFIG_FILE;
        let k = "config";
        let mut seen = BTreeSet::new();
        for slot in &cfg.equipment_slots {
            if !seen.insert(slot) {
                self.err(
                    "duplicate-key",
                    f,
                    k,
                    format!("equipment slot `{slot}` is listed twice"),
                );
            }
        }
        let mut seen = BTreeSet::new();
        for stat in &cfg.stats {
            if !seen.insert(stat) {
                self.err(
                    "duplicate-key",
                    f,
                    k,
                    format!("stat `{stat}` is listed twice"),
                );
            }
            if ModifierStat::parse(stat).is_some() {
                self.err(
                    "bad-value",
                    f,
                    k,
                    format!("stat `{stat}` clashes with a modifier stat"),
                );
            }
        }
        if cfg.equipment_slots.is_empty() || cfg.stats.is_empty() {
            self.err(
                "bad-value",
                f,
                k,
                "equipment_slots and stats must not be empty",
            );
        }
        if cfg.energy.max == 0 {
            self.err("bad-value", f, k, "energy.max must be > 0");
        }
        if cfg.market.fee_pct > 100 {
            self.err("bad-value", f, k, "market.fee_pct must be ≤ 100");
        }
        if !(cfg.market.quick_sell_mult.is_finite() && cfg.market.quick_sell_mult >= 0.0) {
            self.err("bad-value", f, k, "market.quick_sell_mult must be ≥ 0");
        }
        if cfg.market.max_unit_price.get() == 0 {
            self.err("bad-value", f, k, "market.max_unit_price must be > 0");
        }
        if cfg.market.listing_hours == 0 || cfg.offline_cap_hours == 0 {
            self.err(
                "non-positive-duration",
                f,
                k,
                "listing_hours and offline_cap_hours must be > 0",
            );
        }
        let combat = cfg.combat.category.clone();
        self.category_ref(f, k, "combat.category", &combat);
        if cfg.combat.max_turns == 0 {
            self.err("bad-value", f, k, "combat.max_turns must be > 0");
        }
        let [lo, hi] = cfg.combat.damage_roll;
        if !(lo.is_finite() && hi.is_finite() && lo > 0.0 && lo <= hi) {
            self.err(
                "bad-value",
                f,
                k,
                "combat.damage_roll must be [lo, hi] with 0 < lo ≤ hi",
            );
        }
        if !(cfg.combat.defence_factor.is_finite() && cfg.combat.defence_factor >= 0.0) {
            self.err("bad-value", f, k, "combat.defence_factor must be ≥ 0");
        }
        let (base, per_level) = (&cfg.combat.player.base, &cfg.combat.player.per_level);
        self.stat_names(f, k, base);
        self.stat_names(f, k, per_level);
        if base.get("hp").copied().unwrap_or(0.0) <= 0.0 && self.is_player_stat("hp") {
            self.err("bad-value", f, k, "combat.player.base.hp must be > 0");
        }
        if cfg.friends.max == 0 {
            self.err("bad-value", f, k, "friends.max must be > 0");
        }
        let chat = &cfg.chat;
        if chat.max_len == 0 || chat.max_len > 300 {
            self.err("bad-value", f, k, "chat.max_len must be 1..=300");
        }
        if chat.max_mutes == 0 || chat.history_page_max == 0 {
            self.err(
                "bad-value",
                f,
                k,
                "chat.max_mutes and chat.history_page_max must be > 0",
            );
        }
        let kit = &cfg.starting_kit;
        if kit.energy > cfg.energy.max {
            self.err("bad-value", f, k, "starting_kit.energy is above energy.max");
        }
        self.qty_map(f, k, "starting_kit item", &kit.items);
        for e in &kit.equipment {
            if !self.c.equipment.contains_key(e) {
                self.err(
                    "dangling-ref",
                    f,
                    k,
                    format!("starting_kit equipment `{e}` is not defined"),
                );
            }
        }
    }

    fn categories(&mut self) {
        let c = self.c;
        for (key, e) in &c.categories {
            let k = key.as_str();
            match &e.level_curve {
                LevelCurve::Table { xp } => {
                    if xp.len() < 2 || xp[0] != 0 || xp.windows(2).any(|w| w[1] <= w[0]) {
                        self.err(
                            "level-curve",
                            &e.file,
                            k,
                            "level_curve.xp must start at 0, have at least 2 levels and strictly increase",
                        );
                    }
                }
                LevelCurve::Geometric {
                    first,
                    ratio,
                    max_level,
                } => {
                    if *first == 0 || !(ratio.is_finite() && *ratio > 1.0) || *max_level < 2 {
                        self.err(
                            "level-curve",
                            &e.file,
                            k,
                            "geometric level_curve needs first > 0, ratio > 1 and max_level ≥ 2",
                        );
                    }
                }
            }
        }
    }

    fn items(&mut self) {
        let c = self.c;
        for (key, e) in &c.items {
            let k = key.as_str();
            self.category_ref(&e.file, k, "category", &e.category);
            if c.equipment.contains_key(key) {
                self.err(
                    "duplicate-key",
                    &e.file,
                    k,
                    "the same key is also used by equipment",
                );
            }
            for tag in &e.tags {
                if ContentKey::new(tag.clone()).is_err() || tag.contains('.') {
                    self.err(
                        "bad-key",
                        &e.file,
                        k,
                        format!("tag `{tag}` must be lowercase snake_case"),
                    );
                }
            }
            let quest_material = e.tags.iter().any(|t| t == "quest_material");
            if quest_material && !e.untradable {
                self.err(
                    "untradable",
                    &e.file,
                    k,
                    "quest materials must be `untradable = true` (D15)",
                );
            }
            if (quest_material || e.untradable) && e.gold_value.get() != 0 {
                self.err(
                    "untradable",
                    &e.file,
                    k,
                    "untradable items must have gold_value = 0 so they can't be quick-sold (D15)",
                );
            }
            if e.tags.iter().any(|t| t == "meal") {
                let restores = c.consumables.get(key).is_some_and(|cons| {
                    cons.effects
                        .iter()
                        .any(|ef| matches!(ef, Effect::RestoreEnergy { .. }))
                });
                if !restores {
                    self.err(
                        "meal-without-energy",
                        &e.file,
                        k,
                        "items tagged `meal` need a consumable with a restore_energy effect (D18)",
                    );
                }
            }
        }
    }

    fn equipment(&mut self) {
        let c = self.c;
        for (key, e) in &c.equipment {
            let (f, k) = (e.file.as_str(), key.as_str());
            match &e.category {
                Some(cat) => self.category_ref(f, k, "category", cat),
                None if key.namespace() == "core" => {}
                None => self.err(
                    "dangling-ref",
                    f,
                    k,
                    "equipment needs a category (only core.* may omit it)",
                ),
            }
            let wearable = matches!(e.kind, EquipmentKind::Weapon | EquipmentKind::Armour);
            match (&e.slot, wearable) {
                (Some(slot), true) if !c.config.equipment_slots.contains(slot) => self.err(
                    "bad-slot",
                    f,
                    k,
                    format!("slot `{slot}` is not in config.equipment_slots"),
                ),
                (None, true) => self.err("bad-slot", f, k, "weapons and armour need a slot"),
                (Some(_), false) => {
                    self.err("bad-slot", f, k, "only weapons and armour have a slot");
                }
                _ => {}
            }
            if !wearable && !e.untradable {
                self.err(
                    "untradable",
                    f,
                    k,
                    "only weapons and armour can be sold: tools and stations must be `untradable = true` (D64)",
                );
            }
            if e.max_instances == 0 {
                self.err("bad-value", f, k, "max_instances must be ≥ 1");
            }
            if e.tiers.is_empty() {
                self.err("tier-gap", f, k, "equipment needs at least one tier");
            }
            for (i, t) in e.tiers.iter().enumerate() {
                if usize::try_from(t.tier).ok() != Some(i + 1) {
                    self.err(
                        "tier-gap",
                        f,
                        k,
                        format!(
                            "tiers must be listed as 1, 2, 3… (position {} has tier {})",
                            i + 1,
                            t.tier
                        ),
                    );
                }
                if t.level_req == 0 {
                    self.err("bad-value", f, k, "level_req must be ≥ 1");
                }
                if let Some(craft) = &t.craft {
                    if craft.inputs.is_empty() && craft.gold.is_none_or(|g| g.get() == 0) {
                        self.err(
                            "non-positive-cost",
                            f,
                            k,
                            format!("tier {} craft costs nothing", t.tier),
                        );
                    }
                    self.qty_map(f, k, "craft input", &craft.inputs);
                    self.duration(f, k, "craft seconds", craft.seconds);
                }
                self.stat_names(f, k, &t.stats);
                if wearable && t.stats.is_empty() {
                    self.err(
                        "bad-value",
                        f,
                        k,
                        format!("tier {} of a weapon/armour needs stats", t.tier),
                    );
                }
                match (e.kind, t.queue_slots) {
                    (EquipmentKind::Station, None | Some(0)) => self.err(
                        "bad-value",
                        f,
                        k,
                        format!("station tier {} needs queue_slots ≥ 1", t.tier),
                    ),
                    (EquipmentKind::Station, _) | (_, None) => {}
                    (_, Some(_)) => self.err("bad-value", f, k, "only stations have queue_slots"),
                }
            }
            if let Some(table) = &e.upgrade_table
                && !c.upgrade_tables.contains_key(table)
            {
                self.err(
                    "dangling-ref",
                    f,
                    k,
                    format!("upgrade_table `{table}` is not defined"),
                );
            }
        }
    }

    fn producers(&mut self) {
        let c = self.c;
        let mut seen = BTreeSet::new();
        for p in &c.producers {
            let k = format!("{} tier {}", p.equipment, p.tier);
            let (f, k) = (p.file.as_str(), k.as_str());
            if !seen.insert((&p.equipment, p.tier)) {
                self.err(
                    "duplicate-key",
                    f,
                    k,
                    "a producer for this equipment tier is already defined",
                );
            }
            match c.equipment.get(&p.equipment) {
                None => self.err(
                    "dangling-ref",
                    f,
                    k,
                    format!("equipment `{}` is not defined", p.equipment),
                ),
                Some(eq) => {
                    if eq.kind != EquipmentKind::Tool {
                        self.err(
                            "dangling-ref",
                            f,
                            k,
                            format!("`{}` is not a tool", p.equipment),
                        );
                    }
                    if !eq.tiers.iter().any(|t| t.tier == p.tier) {
                        self.err(
                            "dangling-ref",
                            f,
                            k,
                            format!("`{}` has no tier {}", p.equipment, p.tier),
                        );
                    }
                }
            }
            self.duration(f, k, "tick_seconds", p.tick_seconds);
            if p.storage_cap == Some(0) {
                self.err("bad-value", f, k, "storage_cap must be > 0 when set");
            }
            if p.outputs.is_empty() {
                self.err("empty-outputs", f, k, "producer has no outputs");
            }
            for o in &p.outputs {
                self.item_ref(f, k, "output", &o.item);
                self.chance(f, k, &format!("output `{}`", o.item), o.chance);
                if o.qty == 0 {
                    self.err(
                        "empty-outputs",
                        f,
                        k,
                        format!("output `{}` has qty 0", o.item),
                    );
                }
                self.qty_map(f, k, "output input", &o.inputs);
            }
        }
    }

    fn recipes(&mut self) {
        let c = self.c;
        for (key, r) in &c.recipes {
            let (f, k) = (r.file.as_str(), key.as_str());
            match c.equipment.get(&r.station) {
                None => self.err(
                    "dangling-ref",
                    f,
                    k,
                    format!("station `{}` is not defined", r.station),
                ),
                Some(eq) if eq.kind != EquipmentKind::Station => {
                    self.err(
                        "dangling-ref",
                        f,
                        k,
                        format!("`{}` is not a station", r.station),
                    );
                }
                Some(eq) => {
                    let max = u32::try_from(eq.tiers.len()).unwrap_or(u32::MAX);
                    if r.min_station_tier == 0 || r.min_station_tier > max {
                        self.err(
                            "dangling-ref",
                            f,
                            k,
                            format!(
                                "min_station_tier {} doesn't exist on `{}`",
                                r.min_station_tier, r.station
                            ),
                        );
                    }
                }
            }
            self.level_req(f, k, &r.level_req);
            if r.inputs.is_empty() {
                self.err("non-positive-cost", f, k, "recipe has no inputs");
            }
            self.qty_map(f, k, "input", &r.inputs);
            if r.outputs.is_empty() || r.outputs.values().any(|q| *q == 0) {
                self.err("empty-outputs", f, k, "recipe needs outputs with qty > 0");
            }
            for item in r.outputs.keys() {
                self.item_ref(f, k, "output", item);
            }
            self.duration(f, k, "seconds", r.seconds);
        }
    }

    fn consumables(&mut self) {
        let c = self.c;
        for (key, e) in &c.consumables {
            let (f, k) = (e.file.as_str(), key.as_str());
            self.item_ref(f, k, "consumable item", key);
            if e.effects.is_empty() {
                self.err("empty-outputs", f, k, "consumable has no effects");
            }
            for ef in &e.effects {
                self.effect(f, k, ef, false);
            }
        }
    }

    fn upgrade_tables(&mut self) {
        let c = self.c;
        for (key, t) in &c.upgrade_tables {
            let (f, k) = (t.file.as_str(), key.as_str());
            if t.max_level == 0 {
                self.err("bad-value", f, k, "max_level must be ≥ 1");
            }
            if t.cost.gold.base.get() == 0 {
                self.err("non-positive-cost", f, k, "gold base cost must be > 0");
            }
            if !(t.cost.gold.growth.is_finite() && t.cost.gold.growth >= 1.0) {
                self.err("bad-value", f, k, "gold growth must be ≥ 1");
            }
            for m in &t.cost.materials {
                self.item_ref(f, k, "material", &m.item);
                if m.base == 0 {
                    self.err(
                        "non-positive-cost",
                        f,
                        k,
                        format!("material `{}` base must be > 0", m.item),
                    );
                }
                if !(m.growth.is_finite() && m.growth >= 1.0) {
                    self.err(
                        "bad-value",
                        f,
                        k,
                        format!("material `{}` growth must be ≥ 1", m.item),
                    );
                }
            }
            if !(t.stat_growth_pct_per_level.is_finite() && t.stat_growth_pct_per_level >= 0.0) {
                self.err("bad-value", f, k, "stat_growth_pct_per_level must be ≥ 0");
            }
            for (level, items) in &t.special {
                match level.parse::<u32>() {
                    Ok(l) if (1..=t.max_level).contains(&l) => {}
                    _ => self.err(
                        "bad-value",
                        f,
                        k,
                        format!(
                            "special level `{level}` must be a number in 1..={}",
                            t.max_level
                        ),
                    ),
                }
                self.qty_map(f, k, "special material", items);
            }
        }
    }

    fn monsters(&mut self) {
        let c = self.c;
        for (key, m) in &c.monsters {
            let (f, k) = (m.file.as_str(), key.as_str());
            if m.level == 0 {
                self.err("bad-value", f, k, "level must be ≥ 1");
            }
            self.stat_names(f, k, &m.stats);
            if self.is_player_stat("hp") && m.stats.get("hp").copied().unwrap_or(0.0) <= 0.0 {
                self.err("bad-value", f, k, "monster needs hp > 0");
            }
            for b in &m.buffs {
                if !self.is_player_stat(&b.stat) {
                    self.err(
                        "dangling-ref",
                        f,
                        k,
                        format!("buff stat `{}` is not in config.stats", b.stat),
                    );
                }
            }
            for p in &m.powers {
                match p.trigger {
                    Trigger::OnStart => {}
                    Trigger::EveryNTurns(n) if n > 0 => {}
                    Trigger::BelowHpPct(pct) if (1..100).contains(&pct) => {} // 1..=99
                    _ => self.err(
                        "bad-value",
                        f,
                        k,
                        "power trigger needs every_n_turns > 0 or below_hp_pct in 1..99",
                    ),
                }
                self.effect(f, k, &p.effect, true);
            }
            if !c.loot_tables.contains_key(&m.loot) {
                self.err(
                    "dangling-ref",
                    f,
                    k,
                    format!("loot table `{}` is not defined", m.loot),
                );
            }
        }
    }

    fn biomes(&mut self) {
        let c = self.c;
        for (key, b) in &c.biomes {
            let (f, k) = (b.file.as_str(), key.as_str());
            if let Some(u) = &b.unlock {
                self.unlock(f, k, u);
            }
            if b.difficulties.is_empty() {
                self.err("bad-value", f, k, "biome needs at least one difficulty");
            }
            let mut seen = BTreeSet::new();
            for d in &b.difficulties {
                if !seen.insert(&d.key) {
                    self.err(
                        "duplicate-key",
                        f,
                        k,
                        format!("difficulty `{}` is listed twice", d.key),
                    );
                }
                if d.energy == 0 {
                    self.err(
                        "non-positive-cost",
                        f,
                        k,
                        format!("difficulty `{}` energy must be > 0", d.key),
                    );
                }
                self.positive(f, k, "stat_mult", d.stat_mult);
                self.positive(f, k, "loot_mult", d.loot_mult);
                self.positive(f, k, "xp_mult", d.xp_mult);
                if let Some(u) = &d.unlock {
                    self.unlock(f, k, u);
                }
            }
            if b.monsters.is_empty() {
                self.err("bad-value", f, k, "biome needs at least one monster");
            }
            for m in &b.monsters {
                if !c.monsters.contains_key(&m.monster) {
                    self.err(
                        "dangling-ref",
                        f,
                        k,
                        format!("monster `{}` is not defined", m.monster),
                    );
                }
                if m.weight == 0 {
                    self.err(
                        "bad-value",
                        f,
                        k,
                        format!("monster `{}` weight must be > 0", m.monster),
                    );
                }
            }
        }
    }

    fn loot_tables(&mut self) {
        let c = self.c;
        for (key, t) in &c.loot_tables {
            let (f, k) = (t.file.as_str(), key.as_str());
            if let Some(g) = &t.gold
                && g.min > g.max
            {
                self.err("bad-value", f, k, "gold.min is above gold.max");
            }
            let gives_gold = t.gold.as_ref().is_some_and(|g| g.max.get() > 0);
            if t.drops.is_empty() && !gives_gold {
                self.err(
                    "empty-outputs",
                    f,
                    k,
                    "loot table gives neither gold nor drops",
                );
            }
            for drop in &t.drops {
                self.item_ref(f, k, "drop", &drop.item);
                self.chance(f, k, &format!("drop `{}`", drop.item), drop.chance);
                let [lo, hi] = drop.qty;
                if lo == 0 || lo > hi {
                    self.err(
                        "empty-outputs",
                        f,
                        k,
                        format!(
                            "drop `{}` qty must be [min, max] with 1 ≤ min ≤ max",
                            drop.item
                        ),
                    );
                }
            }
        }
    }

    fn objective(&mut self, f: &str, k: &str, o: &Objective) {
        let c = self.c;
        let qty0 = |q: u64| q == 0;
        match o {
            Objective::DeliverItems { items } => {
                if items.is_empty() {
                    self.err("bad-value", f, k, "deliver_items needs items");
                }
                self.qty_map(f, k, "objective item", items);
            }
            Objective::ProduceItems { item, qty }
            | Objective::SellItems { item, qty }
            | Objective::UseItems { item, qty } => {
                self.item_ref(f, k, "objective item", item);
                if qty0(*qty) {
                    self.err("bad-value", f, k, "objective qty must be > 0");
                }
                if matches!(o, Objective::UseItems { .. }) && !c.consumables.contains_key(item) {
                    self.err(
                        "dangling-ref",
                        f,
                        k,
                        format!("use_items: `{item}` is not a consumable"),
                    );
                }
                if matches!(o, Objective::SellItems { .. })
                    && c.items.get(item).is_some_and(|i| i.untradable)
                {
                    self.err(
                        "untradable",
                        f,
                        k,
                        format!("sell_items: `{item}` is untradable and can't be sold"),
                    );
                }
            }
            Objective::CraftItems { item, qty } => {
                let craftable_item = c.recipes.values().any(|r| r.outputs.contains_key(item));
                let craftable_eq = c
                    .equipment
                    .get(item)
                    .is_some_and(|e| e.tiers.iter().any(|t| t.craft.is_some()));
                if !craftable_item && !craftable_eq {
                    self.err(
                        "dangling-ref",
                        f,
                        k,
                        format!("craft_items: nothing crafts `{item}`"),
                    );
                }
                if qty0(*qty) {
                    self.err("bad-value", f, k, "objective qty must be > 0");
                }
            }
            Objective::DefeatMonsters { monster, qty } => {
                if !c.monsters.contains_key(monster) {
                    self.err(
                        "dangling-ref",
                        f,
                        k,
                        format!("monster `{monster}` is not defined"),
                    );
                }
                if qty0(*qty) {
                    self.err("bad-value", f, k, "objective qty must be > 0");
                }
            }
            Objective::ReachLevel { category, level } => {
                let mut req = BTreeMap::new();
                req.insert(category.clone(), *level);
                self.level_req(f, k, &req);
            }
            Objective::PayGold { gold } => {
                if gold.get() == 0 {
                    self.err("non-positive-cost", f, k, "pay_gold must be > 0");
                }
            }
            Objective::UpgradeEquipment { equipment, level } => match c.equipment.get(equipment) {
                None => self.err(
                    "dangling-ref",
                    f,
                    k,
                    format!("equipment `{equipment}` is not defined"),
                ),
                Some(e) => {
                    let max = e
                        .upgrade_table
                        .as_ref()
                        .and_then(|t| c.upgrade_tables.get(t))
                        .map_or(0, |t| t.max_level);
                    if *level == 0 || *level > max {
                        self.err(
                            "bad-value",
                            f,
                            k,
                            format!("`{equipment}` can't be upgraded to level {level}"),
                        );
                    }
                }
            },
            Objective::ClearBiome {
                biome,
                difficulty,
                qty,
            } => {
                match c.biomes.get(biome) {
                    None => self.err(
                        "dangling-ref",
                        f,
                        k,
                        format!("biome `{biome}` is not defined"),
                    ),
                    Some(b) if !b.difficulties.iter().any(|d| &d.key == difficulty) => self.err(
                        "dangling-ref",
                        f,
                        k,
                        format!("biome `{biome}` has no difficulty `{difficulty}`"),
                    ),
                    Some(_) => {}
                }
                if qty0(*qty) {
                    self.err("bad-value", f, k, "objective qty must be > 0");
                }
            }
        }
    }

    fn quests(&mut self) {
        let c = self.c;
        for (key, q) in &c.quests {
            let (f, k) = (q.file.as_str(), key.as_str());
            if !c.quest_groups.contains_key(&q.group) {
                self.err(
                    "dangling-ref",
                    f,
                    k,
                    format!("quest group `{}` is not defined", q.group),
                );
            }
            for r in q.unlock.quests.iter().chain(&q.unlock.any_of) {
                if !c.quests.contains_key(r) {
                    self.err(
                        "dangling-ref",
                        f,
                        k,
                        format!("unlock quest `{r}` is not defined"),
                    );
                }
            }
            self.level_req(f, k, &q.unlock.level);
            if q.objectives.is_empty() {
                self.err("bad-value", f, k, "a quest needs at least one objective");
            }
            for o in &q.objectives {
                self.objective(f, k, o);
                // Counting from unlock can't see an equipment piece made earlier, and
                // `max_instances` may forbid making another: a softlock (D31).
                if q.count == CountMode::SinceUnlock
                    && let Objective::CraftItems { item, .. } = o
                    && c.equipment.contains_key(item)
                {
                    self.err(
                        "bad-value",
                        f,
                        k,
                        format!(
                            "`count = \"since_unlock\"` can't be used with craft_items on equipment \
                             (`{item}`): it can softlock; use `lifetime`"
                        ),
                    );
                }
            }
            self.qty_map(f, k, "reward item", &q.rewards.items);
            for e in &q.rewards.equipment {
                if !c.equipment.contains_key(e) {
                    self.err(
                        "dangling-ref",
                        f,
                        k,
                        format!("reward equipment `{e}` is not defined"),
                    );
                }
            }
            for (cat, xp) in &q.rewards.xp {
                self.category_ref(f, k, "reward xp category", cat);
                if *xp == 0 {
                    self.err("bad-value", f, k, format!("reward xp for `{cat}` is 0"));
                }
            }
        }
        self.quest_graph();
    }

    fn quest_graph(&mut self) {
        let c = self.c;
        // Edges: unlock prerequisite (all-of or any-of) → quest.
        let mut edges: BTreeMap<&ContentKey, Vec<&ContentKey>> = BTreeMap::new();
        for (key, q) in &c.quests {
            for r in q.unlock.quests.iter().chain(&q.unlock.any_of) {
                edges.entry(r).or_default().push(key);
            }
        }
        // Cycle detection (iterative three-colour DFS).
        let mut state: BTreeMap<&ContentKey, u8> = BTreeMap::new(); // 1 = in progress, 2 = done
        let mut reported = false;
        for start in c.quests.keys() {
            if state.contains_key(start) || reported {
                continue;
            }
            let mut stack: Vec<(&ContentKey, usize)> = vec![(start, 0)];
            state.insert(start, 1);
            while let Some((node, idx)) = stack.pop() {
                let next = edges.get(node).and_then(|v| v.get(idx)).copied();
                match next {
                    Some(n) => {
                        stack.push((node, idx + 1));
                        match state.get(n) {
                            Some(1) => {
                                let q = &c.quests[n];
                                self.err(
                                    "quest-cycle",
                                    &q.file,
                                    n.as_str(),
                                    format!("quest unlocks loop back to `{n}` (via `{node}`)"),
                                );
                                reported = true;
                                break;
                            }
                            None if c.quests.contains_key(n) => {
                                state.insert(n, 1);
                                stack.push((n, 0));
                            }
                            // Already finished, or a dangling ref (reported elsewhere).
                            _ => {}
                        }
                    }
                    None => {
                        state.insert(node, 2);
                    }
                }
            }
        }
        if reported {
            return;
        }
        let reach = reachable_quests(c);
        for (key, q) in &c.quests {
            if !reach.contains(key) && !q.deprecated {
                self.err(
                    "quest-unreachable",
                    &q.file,
                    key.as_str(),
                    "its unlock can never be met: no path of claimable quests leads to it",
                );
            }
        }
    }

    fn achievements(&mut self) {
        let c = self.c;
        let tags: BTreeSet<&str> = c
            .items
            .values()
            .flat_map(|i| i.tags.iter().map(String::as_str))
            .collect();
        for (key, a) in &c.achievements {
            let (f, k) = (a.file.as_str(), key.as_str());
            self.category_ref(f, k, "category", &a.category);
            if let Err(msg) = check_stat(c, &tags, &a.stat) {
                self.err("achievement", f, k, msg);
            }
            if a.tiers.is_empty() {
                self.err("achievement", f, k, "achievement needs at least one tier");
            }
            if a.tiers.iter().any(|t| t.at == 0 || t.xp == 0)
                || a.tiers.windows(2).any(|w| w[1].at <= w[0].at)
            {
                self.err(
                    "achievement",
                    f,
                    k,
                    "tiers need at > 0, xp > 0, and strictly increasing `at`",
                );
            }
        }
    }

    fn modifiers(&mut self) {
        let c = self.c;
        for (key, m) in &c.modifiers {
            let (f, k) = (m.file.as_str(), key.as_str());
            self.target(f, k, &m.target);
            self.positive(f, k, "value", m.value);
            match (utc(&m.from), utc(&m.until)) {
                (Some(a), Some(b)) if a < b => {}
                (Some(_), Some(_)) => {
                    self.err("modifier-window", f, k, "`from` must be before `until`");
                }
                _ => self.err(
                    "modifier-window",
                    f,
                    k,
                    "`from` and `until` must be full UTC timestamps like 2027-01-10T00:00:00Z",
                ),
            }
        }
    }

    /// Nothing may newly produce a deprecated item (CONTENT §6).
    fn deprecated_produced(&mut self) {
        let c = self.c;
        let dep = |k: &ContentKey| c.items.get(k).is_some_and(|i| i.deprecated);
        let mut found: Vec<(String, String, String)> = Vec::new();
        for p in &c.producers {
            for o in p.outputs.iter().filter(|o| dep(&o.item)) {
                found.push((p.file.clone(), p.equipment.to_string(), o.item.to_string()));
            }
        }
        for (key, r) in &c.recipes {
            for item in r.outputs.keys().filter(|i| dep(i)) {
                found.push((r.file.clone(), key.to_string(), item.to_string()));
            }
        }
        for (key, t) in &c.loot_tables {
            for d in t.drops.iter().filter(|d| dep(&d.item)) {
                found.push((t.file.clone(), key.to_string(), d.item.to_string()));
            }
        }
        for (key, q) in &c.quests {
            for item in q.rewards.items.keys().filter(|i| dep(i)) {
                found.push((q.file.clone(), key.to_string(), item.to_string()));
            }
        }
        for item in c.config.starting_kit.items.keys().filter(|i| dep(i)) {
            found.push((
                CONFIG_FILE.to_owned(),
                "starting_kit".to_owned(),
                item.to_string(),
            ));
        }
        for (file, key, item) in found {
            self.err(
                "deprecated-produced",
                &file,
                &key,
                format!("produces deprecated item `{item}`"),
            );
        }
    }

    /// Fixpoint over everything a player can obtain, starting from the starting kit. Equipment
    /// is tracked per tier: a producer only counts at its own tier, and a recipe only when its
    /// station is reachable at `min_station_tier` or higher. Quest rewards and biome loot only
    /// count when the quest or biome can be reached.
    fn reachability(&mut self) {
        let c = self.c;
        let kit = &c.config.starting_kit;
        let quests: BTreeSet<&ContentKey> = reachable_quests(c)
            .into_iter()
            .filter(|k| c.quests.get(*k).is_some_and(|q| !q.deprecated))
            .collect();
        let mut items: BTreeSet<&ContentKey> = kit.items.keys().collect();
        // (equipment, tier) pairs a player can own. Kit and reward equipment start at tier 1.
        let mut equip: BTreeSet<(&ContentKey, u32)> =
            kit.equipment.iter().map(|k| (k, 1)).collect();
        let has_all = |set: &BTreeSet<&ContentKey>, m: &QtyMap| m.keys().all(|k| set.contains(k));
        let station_ok = |equip: &BTreeSet<(&ContentKey, u32)>, station: &ContentKey, min: u32| {
            equip.iter().any(|(k, t)| *k == station && *t >= min)
        };
        loop {
            let before = items.len() + equip.len();
            for (key, e) in &c.equipment {
                for t in &e.tiers {
                    if t.craft
                        .as_ref()
                        .is_some_and(|cr| has_all(&items, &cr.inputs))
                    {
                        equip.insert((key, t.tier));
                    }
                }
            }
            for p in &c.producers {
                if equip.contains(&(&p.equipment, p.tier)) {
                    for o in &p.outputs {
                        if has_all(&items, &o.inputs) {
                            items.insert(&o.item);
                        }
                    }
                }
            }
            for r in c.recipes.values() {
                if station_ok(&equip, &r.station, r.min_station_tier) && has_all(&items, &r.inputs)
                {
                    items.extend(r.outputs.keys());
                }
            }
            for b in c.biomes.values() {
                // A deprecated unlock quest counts as met (D31), like in `Content::rules`.
                let unlock_quest = b.unlock.as_ref().and_then(|u| u.quest.as_ref());
                let deprecated = |q: &ContentKey| c.quests.get(q).is_some_and(|q| q.deprecated);
                if unlock_quest.is_some_and(|q| !quests.contains(q) && !deprecated(q)) {
                    continue;
                }
                for wm in &b.monsters {
                    let loot = c
                        .monsters
                        .get(&wm.monster)
                        .and_then(|m| c.loot_tables.get(&m.loot));
                    if let Some(t) = loot {
                        items.extend(t.drops.iter().map(|d| &d.item));
                    }
                }
            }
            for q in quests.iter().filter_map(|k| c.quests.get(*k)) {
                items.extend(q.rewards.items.keys());
                equip.extend(q.rewards.equipment.iter().map(|k| (k, 1)));
            }
            if items.len() + equip.len() == before {
                break;
            }
        }

        for (key, r) in &c.recipes {
            let exists = c.equipment.get(&r.station).is_some_and(|e| {
                e.kind == EquipmentKind::Station
                    && e.tiers.iter().any(|t| t.tier >= r.min_station_tier)
            });
            if exists && !station_ok(&equip, &r.station, r.min_station_tier) {
                self.err(
                    "unreachable-input",
                    &r.file,
                    key.as_str(),
                    format!(
                        "needs `{}` tier {} or higher, which no player can obtain",
                        r.station, r.min_station_tier
                    ),
                );
            }
        }

        let mut missing: Vec<(String, String, String)> = Vec::new();
        let mut need = |file: &str, key: &str, m: &QtyMap, items: &BTreeSet<&ContentKey>| {
            for i in m
                .keys()
                .filter(|i| !items.contains(i) && c.items.contains_key(*i))
            {
                missing.push((file.to_owned(), key.to_owned(), i.to_string()));
            }
        };
        for (key, r) in &c.recipes {
            need(&r.file, key.as_str(), &r.inputs, &items);
        }
        for (key, e) in &c.equipment {
            for t in &e.tiers {
                if let Some(cr) = &t.craft {
                    need(&e.file, key.as_str(), &cr.inputs, &items);
                }
            }
        }
        for p in &c.producers {
            for o in &p.outputs {
                need(&p.file, p.equipment.as_str(), &o.inputs, &items);
            }
        }
        for (key, t) in &c.upgrade_tables {
            let mats: QtyMap = t
                .cost
                .materials
                .iter()
                .map(|m| (m.item.clone(), m.base))
                .collect();
            need(&t.file, key.as_str(), &mats, &items);
            for special in t.special.values() {
                need(&t.file, key.as_str(), special, &items);
            }
        }
        for (key, q) in &c.quests {
            for o in &q.objectives {
                let wanted: QtyMap = match o {
                    Objective::DeliverItems { items } => items.clone(),
                    Objective::ProduceItems { item, qty }
                    | Objective::SellItems { item, qty }
                    | Objective::UseItems { item, qty } => [(item.clone(), *qty)].into(),
                    _ => QtyMap::new(),
                };
                need(&q.file, key.as_str(), &wanted, &items);
            }
        }
        for (file, key, item) in missing {
            self.err(
                "unreachable-input",
                &file,
                &key,
                format!("needs `{item}`, but nothing a player can reach produces it"),
            );
        }

        for (key, i) in &c.items {
            if !items.contains(key) && !i.deprecated {
                self.d.warn(
                    "never-produced",
                    &i.file,
                    Some(key.as_str()),
                    "no producer, recipe, loot table, quest or starting kit gives this item",
                );
            }
        }
        for (key, e) in &c.equipment {
            if !equip.iter().any(|(k, _)| *k == key) && !e.deprecated {
                self.d.warn(
                    "never-produced",
                    &e.file,
                    Some(key.as_str()),
                    "this equipment can't be crafted or obtained",
                );
            }
        }
    }

    fn icons(&mut self, sources: &Sources, strict: bool) {
        let c = self.c;
        let mut used = BTreeSet::new();
        for r in c.icon_refs() {
            let (file, key, icon) = (r.file, r.key.as_str(), r.icon);
            used.insert(icon.clone());
            match c.icons.get(&icon) {
                None => {
                    let msg = format!(
                        "icon `assets/icons/{icon}.png` is missing (run `cargo run -p gen-icons`)"
                    );
                    if strict {
                        self.err("missing-icon", file, key, msg);
                    } else {
                        self.d.warn("missing-icon", file, Some(key), msg);
                    }
                }
                Some(path) => {
                    if let Err(msg) = check_png(&sources.files[path], (32, 32)) {
                        self.err("bad-icon", path, key, msg);
                    }
                }
            }
        }
        for (icon, path) in &c.icons {
            if ContentKey::new(icon.clone()).is_err() {
                self.err(
                    "bad-icon",
                    path,
                    icon,
                    "icon file name must be a valid content key",
                );
            } else if !used.contains(icon) {
                self.d.warn(
                    "unused-icon",
                    path,
                    Some(icon),
                    "no content entry uses this icon",
                );
            }
        }
    }

    fn scenes(&mut self, sources: &Sources, strict: bool) {
        let c = self.c;
        let categories = c.categories.iter().map(|(k, e)| (k, &e.file, &e.def.scene));
        let biomes = c.biomes.iter().map(|(k, e)| (k, &e.file, &e.def.scene));
        let mut used = BTreeSet::new();
        for (key, file, scene) in categories.chain(biomes) {
            let Some(scene) = scene.as_ref().map(ContentKey::as_str) else {
                continue;
            };
            used.insert(scene);
            if !c.scenes.contains_key(scene) {
                let msg = format!("scene `assets/scenes/{scene}.png` is missing");
                if strict {
                    self.err("missing-scene", file, key.as_str(), msg);
                } else {
                    self.d.warn("missing-scene", file, Some(key.as_str()), msg);
                }
            }
        }
        for (scene, path) in &c.scenes {
            if ContentKey::new(scene.clone()).is_err() {
                self.err(
                    "bad-scene",
                    path,
                    scene,
                    "scene file name must be a valid content key",
                );
            } else if c.icons.contains_key(scene) {
                self.err("bad-scene", path, scene, "an icon already uses this key");
            } else if let Err(msg) = check_png(&sources.files[path], (96, 48)) {
                self.err("bad-scene", path, scene, msg);
            } else if !used.contains(scene.as_str()) {
                self.d.warn(
                    "unused-scene",
                    path,
                    Some(scene),
                    "no category or biome uses this scene",
                );
            }
        }
    }
}

/// Quests a player can reach: the first quest, then along `next`; a quest whose prerequisites
/// are all reachable is reachable too, as is a side-chain start without prerequisites.
/// Quests a player can open and claim: a fixpoint from the quests with no quest
/// prerequisites. A deprecated prerequisite counts as met (D31); levels are assumed reachable
/// (`level_req` checks they exist on the curve).
fn reachable_quests(c: &Content) -> BTreeSet<&ContentKey> {
    let mut reach: BTreeSet<&ContentKey> = BTreeSet::new();
    let ok = |reach: &BTreeSet<&ContentKey>, r: &ContentKey| {
        reach.contains(r) || c.quests.get(r).is_some_and(|q| q.deprecated)
    };
    loop {
        let before = reach.len();
        for (key, q) in &c.quests {
            if reach.contains(key) || q.deprecated {
                continue;
            }
            let all = q.unlock.quests.iter().all(|r| ok(&reach, r));
            let live_any: Vec<&ContentKey> = q
                .unlock
                .any_of
                .iter()
                .filter(|r| c.quests.get(*r).is_some_and(|q| !q.deprecated))
                .collect();
            let any = live_any.is_empty() || live_any.iter().any(|r| reach.contains(*r));
            if all && any {
                reach.insert(key);
            }
        }
        if reach.len() == before {
            return reach;
        }
    }
}

/// Validates an achievement stat against the documented grammar (CONTENT §3, achievements).
fn check_stat(c: &Content, tags: &BTreeSet<&str>, stat: &str) -> Result<(), String> {
    const PLAIN: &[&str] = &[
        "battles_won",
        "meals_eaten",
        "items_sold",
        "gold_earned",
        "quests_completed",
    ];
    if PLAIN.contains(&stat) {
        return Ok(());
    }
    let Some((kind, arg)) = stat.split_once(':') else {
        return Err(format!("unknown stat `{stat}`"));
    };
    let key = ContentKey::new(arg).ok();
    let exists = match kind {
        "produced" => key.is_some_and(|k| c.items.contains_key(&k)),
        "crafted" => key.is_some_and(|k| c.items.contains_key(&k) || c.equipment.contains_key(&k)),
        "produced_category" | "crafted_category" => {
            key.is_some_and(|k| c.categories.contains_key(&k))
        }
        "produced_tag" => tags.contains(arg),
        "defeated" => key.is_some_and(|k| c.monsters.contains_key(&k)),
        "sold" | "used" => key.is_some_and(|k| c.items.contains_key(&k)),
        // `cleared:<biome>:<difficulty>` (fights won there).
        "cleared" => arg.split_once(':').is_some_and(|(b, d)| {
            ContentKey::new(b)
                .ok()
                .and_then(|b| c.biomes.get(&b))
                .is_some_and(|b| b.difficulties.iter().any(|x| x.key.as_str() == d))
        }),
        _ => return Err(format!("unknown stat kind `{kind}` in `{stat}`")),
    };
    if exists {
        Ok(())
    } else {
        Err(format!(
            "stat `{stat}` refers to `{arg}`, which doesn't exist"
        ))
    }
}

/// A PNG of exactly `size`, checked from the signature and the IHDR chunk header.
fn check_png(bytes: &[u8], size: (u32, u32)) -> Result<(), String> {
    const SIG: &[u8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 24 || &bytes[..8] != SIG || &bytes[12..16] != b"IHDR" {
        return Err("not a PNG file".into());
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if (w, h) == size {
        Ok(())
    } else {
        Err(format!(
            "must be {}×{} pixels (this one is {w}×{h})",
            size.0, size.1
        ))
    }
}

/// `(date, time)` of a full UTC timestamp, for ordering.
pub(crate) fn utc(dt: &toml::value::Datetime) -> Option<(u16, u8, u8, u8, u8, u8, u32)> {
    let (date, time) = (dt.date?, dt.time?);
    if dt.offset != Some(toml::value::Offset::Z) {
        return None;
    }
    Some((
        date.year,
        date.month,
        date.day,
        time.hour,
        time.minute,
        time.second.unwrap_or(0),
        time.nanosecond.unwrap_or(0),
    ))
}
