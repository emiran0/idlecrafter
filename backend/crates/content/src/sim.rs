//! Balance simulator (CONTENT §5): a scripted greedy bot plays the real content on the real
//! `domain` engine and reports how fast it progresses. Deterministic for a given seed, so a
//! before/after diff of the report shows what a content patch changes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};

use domain::actions::fight::{energy_cost, unlocked};
use domain::events::{Sink, Source};
use domain::rng::derive_seed;
use domain::rules::{Effect, EquipmentKind, Objective, Rules};
use domain::{Action, ContentKey, Event, InstanceId, PlayerState, Timestamp, apply, catch_up};

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub days: u32,
    pub seed: u64,
    /// How often the bot "opens the app".
    pub step_secs: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            days: 7,
            seed: 1,
            step_secs: 60,
        }
    }
}

/// Everything the report shows. Times are seconds since the start.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    pub options: (u32, u64, u32),
    /// `(category, level) → time` it was first reached.
    pub levels: BTreeMap<(ContentKey, u32), u64>,
    /// Main-chain quests in completion order.
    pub main_quests: Vec<(ContentKey, u64)>,
    pub side_quests: u32,
    /// Gold at the end of each day.
    pub gold_by_day: Vec<i64>,
    pub meals_eaten: u64,
    pub energy_restored: u64,
    pub energy_wasted: u64,
    pub energy_spent: u64,
    pub fights_won: u64,
    pub fights_lost: u64,
    pub gold_spent: BTreeMap<String, i64>,
    pub gold_earned: BTreeMap<String, i64>,
    pub final_total_level: u64,
    pub final_gold: i64,
    pub current_quest: Option<ContentKey>,
}

impl Report {
    fn record(&mut self, rules: &Rules, t: u64, events: &[Event]) {
        for e in events {
            match e {
                Event::LevelUp { category, level } => {
                    self.levels.entry((category.clone(), *level)).or_insert(t);
                }
                Event::QuestCompleted { quest } => {
                    if rules.quests.get(quest).is_some_and(|q| rules.is_main(q)) {
                        self.main_quests.push((quest.clone(), t));
                    } else {
                        self.side_quests += 1;
                    }
                }
                Event::ItemUsed { item, qty } => {
                    if rules
                        .items
                        .get(item)
                        .is_some_and(|i| i.tags.contains("meal"))
                    {
                        self.meals_eaten += qty;
                    }
                }
                Event::EnergyChanged { from, to, wasted } => {
                    if to > from {
                        self.energy_restored += u64::from(to - from);
                    } else {
                        self.energy_spent += u64::from(from - to);
                    }
                    self.energy_wasted += u64::from(*wasted);
                }
                Event::BattleWon { .. } => self.fights_won += 1,
                Event::BattleLost { .. } => self.fights_lost += 1,
                Event::GoldSpent { sink, amount } => {
                    *self.gold_spent.entry(sink_name(*sink)).or_default() += amount.get();
                }
                Event::GoldGained { source, amount } => {
                    *self.gold_earned.entry(source_name(*source)).or_default() += amount.get();
                }
                Event::ItemSold { gold, .. } => {
                    *self.gold_earned.entry("quick_sell".into()).or_default() += gold.get();
                }
                _ => {}
            }
        }
    }
}

fn sink_name(s: Sink) -> String {
    format!("{s:?}").to_lowercase()
}

fn source_name(s: Source) -> String {
    format!("{s:?}").to_lowercase()
}

fn hms(t: u64) -> String {
    format!(
        "{}d {:02}h{:02}m",
        t / 86_400,
        t % 86_400 / 3_600,
        t % 3_600 / 60
    )
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (days, seed, step) = self.options;
        writeln!(
            f,
            "# Balance report: {days} days, seed {seed}, step {step}s\n"
        )?;
        writeln!(f, "## Main quests ({} completed)", self.main_quests.len())?;
        for (q, t) in &self.main_quests {
            writeln!(f, "  {:<12} {q}", hms(*t))?;
        }
        if let Some(q) = &self.current_quest {
            writeln!(f, "  (stuck on)   {q}")?;
        }
        writeln!(f, "  side quests completed: {}\n", self.side_quests)?;
        writeln!(f, "## Category levels (time first reached)")?;
        let mut by_cat: BTreeMap<&ContentKey, Vec<(u32, u64)>> = BTreeMap::new();
        for ((c, l), t) in &self.levels {
            by_cat.entry(c).or_default().push((*l, *t));
        }
        for (c, ls) in by_cat {
            let mut line = format!("  {c:<12}");
            for (l, t) in ls {
                let _ = write!(line, " L{l} {}", hms(t));
                line.push(';');
            }
            writeln!(f, "{}", line.trim_end_matches(';'))?;
        }
        writeln!(f, "  final total level: {}\n", self.final_total_level)?;
        writeln!(f, "## Gold")?;
        let days: Vec<String> = self.gold_by_day.iter().map(ToString::to_string).collect();
        writeln!(f, "  end of day: {}", days.join(", "))?;
        writeln!(f, "  earned: {:?}", self.gold_earned)?;
        writeln!(f, "  spent (sinks): {:?}\n", self.gold_spent)?;
        writeln!(f, "## Energy")?;
        writeln!(
            f,
            "  meals eaten {}, restored {}, wasted {}, spent {}",
            self.meals_eaten, self.energy_restored, self.energy_wasted, self.energy_spent
        )?;
        writeln!(
            f,
            "  fights won {}, lost {}",
            self.fights_won, self.fights_lost
        )
    }
}

/// The greedy player.
struct Bot<'a> {
    rules: &'a Rules,
    state: PlayerState,
    now: Timestamp,
    seed: u64,
    fights: u64,
    /// `(biome, difficulty) → (wins, losses)`.
    record: BTreeMap<(ContentKey, ContentKey), (u32, u32)>,
    /// Items any recipe, craft, upgrade, producer or quest delivery uses: never quick-sold.
    needed: BTreeSet<ContentKey>,
    report: Report,
}

impl Bot<'_> {
    fn t(&self) -> u64 {
        self.now.unix().unsigned_abs()
    }

    /// Applies an action; failures are normal (the bot just tries things).
    fn act(&mut self, a: &Action) -> bool {
        match apply(&mut self.state, self.rules, self.now, a) {
            Ok(out) => {
                if let Some(b) = &out.battle {
                    let e = self
                        .record
                        .entry((b.biome.clone(), b.difficulty.clone()))
                        .or_default();
                    if b.log.won {
                        e.0 += 1;
                    } else {
                        e.1 += 1;
                    }
                }
                let t = self.t();
                self.report.record(self.rules, t, &out.events);
                true
            }
            Err(_) => false,
        }
    }

    fn instances(&self, key: &ContentKey) -> Vec<(InstanceId, u32)> {
        self.state
            .equipment
            .iter()
            .filter(|(_, i)| &i.key == key)
            .map(|(id, i)| (*id, i.tier))
            .collect()
    }

    fn craft(&mut self, key: &ContentKey) -> bool {
        let Some(eq) = self.rules.equipment.get(key) else {
            return false;
        };
        let owned = self.instances(key);
        if owned.len() < usize::try_from(eq.max_instances).unwrap_or(0)
            && self.act(&Action::CraftEquipment {
                equipment: key.clone(),
                tier: 1,
                instance: None,
            })
        {
            return true;
        }
        for (id, tier) in owned {
            if self.act(&Action::CraftEquipment {
                equipment: key.clone(),
                tier: tier + 1,
                instance: Some(id),
            }) {
                return true;
            }
        }
        false
    }

    /// Queues `recipe` on any matching station, as many units as affordable (≤ 20).
    fn queue(&mut self, recipe: &ContentKey) -> bool {
        let Some(r) = self.rules.recipes.get(recipe) else {
            return false;
        };
        let afford = r
            .inputs
            .iter()
            .map(|(k, q)| self.state.qty(k) / (*q).max(1))
            .min()
            .unwrap_or(0)
            .min(20);
        if afford == 0 {
            return false;
        }
        for (id, _) in self.instances(&r.station) {
            if self.act(&Action::QueueRecipe {
                station: id,
                recipe: recipe.clone(),
                count: afford,
            }) {
                return true;
            }
        }
        false
    }

    fn fight_in(&mut self, biome: &ContentKey, difficulty: &ContentKey) -> bool {
        self.fights += 1;
        let seed = derive_seed(self.seed, self.fights);
        self.eat_for(biome, difficulty);
        self.act(&Action::Fight {
            biome: biome.clone(),
            difficulty: difficulty.clone(),
            seed,
        })
    }

    /// Eats meals until a fight there is affordable (or no meal helps).
    fn eat_for(&mut self, biome: &ContentKey, difficulty: &ContentKey) {
        let Some(cost) = self.rules.biomes.get(biome).and_then(|b| {
            b.difficulties
                .iter()
                .find(|d| &d.key == difficulty)
                .map(|d| energy_cost(&self.state, self.rules, biome, d.energy, self.now))
        }) else {
            return;
        };
        let meals: Vec<ContentKey> = self
            .rules
            .consumables
            .iter()
            .filter(|(_, fx)| fx.iter().any(|e| matches!(e, Effect::RestoreEnergy { .. })))
            .map(|(k, _)| k.clone())
            .collect();
        for meal in meals {
            while self.state.energy < cost && self.state.qty(&meal) > 0 {
                if !self.act(&Action::UseItem {
                    item: meal.clone(),
                    qty: 1,
                }) {
                    break;
                }
            }
        }
    }

    /// Works on the objective of an active main quest.
    fn chase(&mut self, objective: &Objective) {
        match objective {
            Objective::CraftItems { item, .. } => {
                if self.rules.equipment.contains_key(item) {
                    self.craft(item);
                } else {
                    let recipes: Vec<ContentKey> = self
                        .rules
                        .recipes
                        .iter()
                        .filter(|(_, r)| r.outputs.contains_key(item))
                        .map(|(k, _)| k.clone())
                        .collect();
                    for r in recipes {
                        if self.queue(&r) {
                            break;
                        }
                    }
                }
            }
            Objective::SellItems { item, qty } => {
                self.act(&Action::Sell {
                    item: item.clone(),
                    qty: *qty,
                });
            }
            Objective::UseItems { item, .. } => {
                self.act(&Action::UseItem {
                    item: item.clone(),
                    qty: 1,
                });
            }
            Objective::ClearBiome {
                biome, difficulty, ..
            } => {
                self.fight_in(biome, difficulty);
            }
            Objective::UpgradeEquipment { equipment, .. } => {
                for (id, _) in self.instances(equipment) {
                    self.act(&Action::Upgrade { instance: id });
                }
            }
            _ => {}
        }
    }

    fn step(&mut self) {
        let t = self.t();
        let ev = catch_up(&mut self.state, self.rules, self.now);
        self.report.record(self.rules, t, &ev);

        let quests: Vec<ContentKey> = self.state.quests.active.keys().cloned().collect();
        for q in &quests {
            self.act(&Action::TurnInQuest { quest: q.clone() });
        }
        let side: Vec<ContentKey> = self
            .rules
            .quests
            .iter()
            .filter(|(_, q)| !self.rules.is_main(q))
            .map(|(k, _)| k.clone())
            .collect();
        for q in side {
            self.act(&Action::AcceptQuest { quest: q });
        }
        let active: Vec<Objective> = self
            .state
            .quests
            .active
            .keys()
            .filter_map(|k| self.rules.quests.get(k))
            .map(|q| q.objective.clone())
            .collect();
        for o in &active {
            self.chase(o);
        }

        // Tools on, gear crafted and worn, stations busy.
        let ids: Vec<InstanceId> = self.state.equipment.keys().copied().collect();
        for id in ids {
            self.act(&Action::SetEnabled {
                instance: id,
                enabled: true,
            });
        }
        let keys: Vec<ContentKey> = self.rules.equipment.keys().cloned().collect();
        for k in &keys {
            self.craft(k);
        }
        self.wear_best();
        let recipes: Vec<ContentKey> = self.rules.recipes.keys().cloned().collect();
        let start = usize::try_from(t / 60).unwrap_or(0) % recipes.len().max(1);
        for r in recipes.iter().cycle().skip(start).take(recipes.len()) {
            self.queue(r);
        }

        self.fight_best();
        self.sell_surplus();
    }

    fn wear_best(&mut self) {
        let mut best: BTreeMap<String, (u32, u32, InstanceId)> = BTreeMap::new();
        for (id, inst) in &self.state.equipment {
            let Some(eq) = self.rules.equipment.get(&inst.key) else {
                continue;
            };
            if !matches!(eq.kind, EquipmentKind::Weapon | EquipmentKind::Armour) {
                continue;
            }
            let Some(slot) = &eq.slot else { continue };
            let score = (inst.tier, inst.upgrade_level, *id);
            let e = best.entry(slot.clone()).or_insert(score);
            if score > *e {
                *e = score;
            }
        }
        for (slot, (_, _, id)) in best {
            if self.state.equipped.get(&slot) != Some(&id) {
                self.act(&Action::Equip { instance: id });
            }
        }
    }

    /// Fights at the hardest unlocked difficulty that it wins at least half the time.
    fn fight_best(&mut self) {
        let mut options = Vec::new();
        for (bk, b) in &self.rules.biomes {
            if !unlocked(&self.state, self.rules, &b.unlock) {
                continue;
            }
            for d in &b.difficulties {
                if !unlocked(&self.state, self.rules, &d.unlock) {
                    continue;
                }
                let (w, l) = self
                    .record
                    .get(&(bk.clone(), d.key.clone()))
                    .copied()
                    .unwrap_or((0, 0));
                if w + l < 5 || w >= l {
                    options.push((d.energy, bk.clone(), d.key.clone()));
                }
            }
        }
        options.sort();
        let Some((_, b, d)) = options.pop() else {
            return;
        };
        for _ in 0..10 {
            if !self.fight_in(&b, &d) {
                break;
            }
        }
    }

    fn sell_surplus(&mut self) {
        let surplus: Vec<(ContentKey, u64)> = self
            .state
            .inventory
            .iter()
            .filter(|(k, _)| !self.needed.contains(*k) && !self.rules.consumables.contains_key(*k))
            .map(|(k, q)| (k.clone(), q.get()))
            .collect();
        for (item, qty) in surplus {
            self.act(&Action::Sell { item, qty });
        }
    }
}

fn needed_items(rules: &Rules) -> BTreeSet<ContentKey> {
    let mut n = BTreeSet::new();
    for r in rules.recipes.values() {
        n.extend(r.inputs.keys().cloned());
    }
    for e in rules.equipment.values() {
        for t in &e.tiers {
            if let Some(c) = &t.craft {
                n.extend(c.inputs.keys().cloned());
            }
        }
    }
    for t in rules.upgrade_tables.values() {
        n.extend(t.materials.iter().map(|m| m.item.clone()));
        for s in t.special.values() {
            n.extend(s.keys().cloned());
        }
    }
    for p in rules.producers.values() {
        for o in &p.outputs {
            n.extend(o.inputs.keys().cloned());
        }
    }
    for q in rules.quests.values() {
        match &q.objective {
            Objective::DeliverItems { items } => n.extend(items.keys().cloned()),
            Objective::SellItems { item, .. } | Objective::UseItems { item, .. } => {
                n.insert(item.clone());
            }
            _ => {}
        }
    }
    n
}

/// Runs the bot for `opts.days` simulated days.
pub fn simulate(rules: &Rules, opts: Options) -> Result<Report, String> {
    let start = Timestamp::from_unix(0);
    let state = PlayerState::new(rules, opts.seed, start).map_err(|e| e.to_string())?;
    let mut bot = Bot {
        rules,
        state,
        now: start,
        seed: opts.seed,
        fights: 0,
        record: BTreeMap::new(),
        needed: needed_items(rules),
        report: Report {
            options: (opts.days, opts.seed, opts.step_secs),
            ..Report::default()
        },
    };
    let step = u64::from(opts.step_secs.max(1));
    let end = u64::from(opts.days) * 86_400;
    let mut t = 0;
    while t <= end {
        bot.now = Timestamp::from_unix(i64::try_from(t).map_err(|e| e.to_string())?);
        bot.step();
        if t > 0 && t % 86_400 < step {
            bot.report.gold_by_day.push(bot.state.gold.get());
        }
        t += step;
    }
    bot.report.final_total_level = bot.state.rank.total_level;
    bot.report.final_gold = bot.state.gold.get();
    bot.report.current_quest = bot
        .state
        .quests
        .active
        .keys()
        .find(|k| rules.quests.get(*k).is_some_and(|q| rules.is_main(q)))
        .cloned();
    Ok(bot.report)
}
