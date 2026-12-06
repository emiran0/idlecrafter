//! Converts the legacy prototype's game-content CSVs (docs/LEGACY.md) into `content/` TOML.
//!
//! A one-shot bootstrap (D24): it writes the initial files, which are hand-maintained from then
//! on. Renames, text fixes, tags and dropped entries come from `legacy_map.toml`, not code.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use domain::ContentKey;
use serde::Deserialize;

// --- legacy_map.toml ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LegacyMap {
    pub tick_seconds: u32,
    pub station_queue_slots: Vec<u32>,
    #[serde(default)]
    pub rename: BTreeMap<String, String>,
    #[serde(default, rename = "override")]
    pub overrides: BTreeMap<String, TextOverride>,
    #[serde(default)]
    pub tags: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub drop: BTreeMap<String, String>,
    #[serde(default)]
    pub drop_category: BTreeMap<String, String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextOverride {
    pub name: Option<String>,
    pub description: Option<String>,
}

impl LegacyMap {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// New key for a legacy unique name: the rename table, else `cat_rest` → `cat.rest`.
    fn key(&self, legacy: &str) -> Result<String, String> {
        let key = match self.rename.get(legacy) {
            Some(k) => k.clone(),
            None => legacy.to_lowercase().replacen('_', ".", 1),
        };
        ContentKey::new(key.clone()).map_err(|e| e.to_string())?;
        Ok(key)
    }
}

// --- legacy CSV rows ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ItemRow {
    pub unique_name: String,
    pub name: String,
    pub category: String,
    pub gold_value: String,
    pub probability: String,
    #[serde(rename = "isLegendary")]
    pub is_legendary: String,
    #[serde(rename = "ItemDescription")]
    pub description: String,
    #[serde(rename = "XPYield")]
    pub xp: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ToolRow {
    pub unique_name: String,
    pub name: String,
    pub category: String,
    #[serde(rename = "isRepeating")]
    pub is_repeating: String,
    pub probability_boost: String,
    pub tool_description: String,
    pub storage_capacity: String,
    pub tier: String,
    #[serde(rename = "maxCraftingNumber")]
    pub max_crafting_number: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct GenRow {
    pub tool_unique_name: String,
    pub tool_tier: String,
    pub item_unique_name: String,
    pub resource_unique_name: String,
    pub resource_quantity: String,
    pub output_item_quantity: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct RecipeRow {
    pub input_item_unique_name: String,
    pub input_quantity: String,
    pub tool_unique_name: String,
    pub tool_tier: String,
    pub output_item_unique_name: String,
    pub output_quantity: String,
    pub generation_duration: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ToolRecipeRow {
    pub input_item_unique_name: String,
    pub input_quantity: String,
    pub output_tool_unique_name: String,
    pub output_tool_tier: String,
    pub generation_duration: String,
    pub minimum_category_level: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct LevelRow {
    pub category: String,
    pub level: String,
    pub starting_xp: String,
}

#[derive(Debug)]
pub struct Legacy {
    pub items: Vec<ItemRow>,
    pub tools: Vec<ToolRow>,
    pub producers: Vec<GenRow>,
    pub recipes: Vec<RecipeRow>,
    pub tool_recipes: Vec<ToolRecipeRow>,
    pub levels: Vec<LevelRow>,
}

fn read_csv<T: serde::de::DeserializeOwned>(dir: &Path, name: &str) -> Result<Vec<T>, String> {
    let path = dir.join(name);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let text = text.trim_start_matches('\u{feff}');
    csv::Reader::from_reader(text.as_bytes())
        .deserialize()
        .collect::<Result<Vec<T>, _>>()
        .map_err(|e| format!("{name}: {e}"))
}

impl Legacy {
    /// Reads the six content CSVs. `usersData.csv` is never read (it held a credential).
    pub fn read(dir: &Path) -> Result<Self, String> {
        Ok(Self {
            items: read_csv(dir, "ItemData.csv")?,
            tools: read_csv(dir, "ToolData.csv")?,
            producers: read_csv(dir, "GeneratableItemsData.csv")?,
            recipes: read_csv(dir, "CraftingRecipesData.csv")?,
            tool_recipes: read_csv(dir, "ToolCraftingRecipesData.csv")?,
            levels: read_csv(dir, "CategoryLevelData.csv")?,
        })
    }
}

// --- helpers -----------------------------------------------------------------------------------

fn num<T: std::str::FromStr>(field: &str, value: &str) -> Result<T, String> {
    value
        .trim()
        .parse()
        .map_err(|_| format!("{field}: `{value}` is not a number"))
}

fn num_or<T: std::str::FromStr>(field: &str, value: &str, default: T) -> Result<T, String> {
    if value.trim().is_empty() {
        Ok(default)
    } else {
        num(field, value)
    }
}

fn truthy(v: &str) -> bool {
    v.trim().eq_ignore_ascii_case("true")
}

/// TOML string literal.
fn q(s: &str) -> String {
    toml::Value::String(s.to_owned()).to_string()
}

/// Rounds to 6 decimals and prints without float noise (`0.30000000000000004` → `0.3`).
fn float(x: f64) -> String {
    let r = (x * 1e6).round() / 1e6;
    let s = format!("{r}");
    if s.contains('.') { s } else { format!("{s}.0") }
}

fn qty_map(m: &BTreeMap<String, u64>) -> String {
    let body: Vec<String> = m.iter().map(|(k, v)| format!("{} = {v}", q(k))).collect();
    format!("{{ {} }}", body.join(", "))
}

/// Legacy descriptions used `-` before "used": "The classic metal-used for many things."
/// Other hyphens are kept; odd ones are fixed with `[override]` in `legacy_map.toml`.
fn tidy(desc: &str) -> String {
    desc.trim().replace("-used ", ", used ")
}

/// A legacy category name as a one-segment content key. It becomes part of an output path,
/// so anything else (`/`, `..`, spaces) is rejected.
fn category_key(name: &str) -> Result<String, String> {
    let key = name.trim().to_lowercase();
    match ContentKey::new(key.clone()) {
        Ok(k) if !k.as_str().contains('.') => Ok(key),
        _ => Err(format!("category `{name}` is not a plain lowercase name")),
    }
}

const HEADER: &str = "# Converted from the legacy prototype's CSVs by tools/csv2toml (see legacy_map.toml).\n\
                      # Hand-maintained from here on: edit freely, and comment why numbers change.\n";

// --- conversion --------------------------------------------------------------------------------

/// The converted files (relative path → TOML) plus notes for the person running it.
#[derive(Debug, Default)]
pub struct Output {
    pub files: BTreeMap<String, String>,
    pub notes: Vec<String>,
}

/// Tool craft being assembled: inputs, seconds, minimum category level.
type CraftAcc = (BTreeMap<String, u64>, u32, u32);
/// Converter recipe being assembled: inputs, output quantity, seconds.
type RecipeAcc = (BTreeMap<String, u64>, u64, u32);

struct Tool<'a> {
    key: String,
    rows: Vec<&'a ToolRow>, // one per tier, sorted
    station: bool,
}

#[allow(clippy::too_many_lines)] // one linear pass per legacy table
pub fn convert(legacy: &Legacy, map: &LegacyMap) -> Result<Output, String> {
    let mut out = Output::default();
    for (name, why) in &map.drop {
        out.notes.push(format!("dropped {name}: {why}"));
    }
    for (name, why) in &map.drop_category {
        out.notes.push(format!("dropped category {name}: {why}"));
    }
    let dropped = |name: &str| map.drop.contains_key(name);

    // Items.
    let mut item_prob: BTreeMap<String, f64> = BTreeMap::new();
    let mut items_by_cat: BTreeMap<String, String> = BTreeMap::new();
    let mut known_items: BTreeSet<String> = BTreeSet::new();
    for r in &legacy.items {
        let key = map.key(&r.unique_name)?;
        let cat = category_key(&r.category)?;
        let ov = map.overrides.get(&key);
        let name = ov
            .and_then(|o| o.name.clone())
            .unwrap_or_else(|| r.name.trim().to_owned());
        let desc = ov
            .and_then(|o| o.description.clone())
            .unwrap_or_else(|| tidy(&r.description));
        let gold: f64 = num_or("GoldValue", &r.gold_value, 0.0)?;
        if r.gold_value.trim().is_empty() {
            out.notes.push(format!("{key}: empty GoldValue → 0"));
        }
        let mut tags = map.tags.get(&key).cloned().unwrap_or_default();
        if truthy(&r.is_legendary) {
            tags.push("legendary".into());
        }
        item_prob.insert(key.clone(), num("Probability", &r.probability)?);
        known_items.insert(key.clone());
        let f = items_by_cat
            .entry(cat.clone())
            .or_insert_with(|| HEADER.to_owned());
        #[allow(clippy::cast_possible_truncation)] // legacy gold values are small
        let gold = gold.round() as i64;
        let _ = write!(
            f,
            "\n[[item]]\nkey = {}\nname = {}\ndescription = {}\ncategory = {}\ngold_value = {gold}\nxp = {}\n",
            q(&key),
            q(&name),
            q(&desc),
            q(&cat),
            num_or::<u64>("XPYield", &r.xp, 0)?,
        );
        if !tags.is_empty() {
            let t: Vec<String> = tags.iter().map(|t| q(t)).collect();
            let _ = writeln!(f, "tags = [{}]", t.join(", "));
        }
    }
    for (cat, text) in items_by_cat {
        out.files.insert(format!("items/{cat}.toml"), text);
    }

    // An unknown reference is an error, never a silently shorter recipe: fix the CSV name or
    // add a rename in legacy_map.toml.
    let item = |legacy_name: &str| -> Result<String, String> {
        let k = map.key(legacy_name)?;
        if known_items.contains(&k) {
            Ok(k)
        } else {
            Err(format!(
                "unknown item `{legacy_name}` (→ `{k}`): add a rename to legacy_map.toml"
            ))
        }
    };

    // Tools and stations, grouped by unique name.
    let mut tools: BTreeMap<String, Tool> = BTreeMap::new();
    for r in legacy.tools.iter().filter(|r| !dropped(&r.unique_name)) {
        let t = tools.entry(r.unique_name.clone()).or_insert(Tool {
            key: map.key(&r.unique_name)?,
            rows: Vec::new(),
            station: !truthy(&r.is_repeating),
        });
        t.rows.push(r);
    }
    for t in tools.values_mut() {
        t.rows
            .sort_by_key(|r| r.tier.trim().parse::<u32>().unwrap_or(0));
    }

    // Tool crafting recipes: (tool, tier) → inputs, seconds, level.
    let mut crafts: BTreeMap<(String, u32), CraftAcc> = BTreeMap::new();
    for r in &legacy.tool_recipes {
        if dropped(&r.output_tool_unique_name) {
            continue;
        }
        let tier = num("OutputToolTier", &r.output_tool_tier)?;
        let input = item(&r.input_item_unique_name)?;
        let e = crafts
            .entry((r.output_tool_unique_name.clone(), tier))
            .or_insert_with(|| (BTreeMap::new(), 0, 1));
        e.0.insert(input, num("InputQuantity", &r.input_quantity)?);
        e.1 = e.1.max(num("GenerationDuration", &r.generation_duration)?);
        e.2 =
            e.2.max(num("MinimumCategoryLevel", &r.minimum_category_level)?);
    }

    let mut tool_file = HEADER.to_owned();
    let mut station_file = HEADER.to_owned();
    for (legacy_name, t) in &tools {
        let first = t.rows[0];
        let ov = map.overrides.get(&t.key);
        let name = ov
            .and_then(|o| o.name.clone())
            .unwrap_or_else(|| first.name.trim().to_owned());
        let desc = ov
            .and_then(|o| o.description.clone())
            .unwrap_or_else(|| tidy(&first.tool_description));
        let core = t.key.starts_with("core.");
        let f = if t.station {
            &mut station_file
        } else {
            &mut tool_file
        };
        let _ = write!(
            f,
            "\n[[equipment]]\nkey = {}\nname = {}\ndescription = {}\nkind = {}\n",
            q(&t.key),
            q(&name),
            q(&desc),
            q(if t.station { "station" } else { "tool" }),
        );
        if core {
            f.push_str("untradable = true\n");
        } else {
            let _ = writeln!(f, "category = {}", q(&first.category.trim().to_lowercase()));
        }
        let max: u32 = num_or("maxCraftingNumber", &first.max_crafting_number, 1)?;
        if max != 1 {
            let _ = writeln!(f, "max_instances = {max}");
        }
        f.push_str("tiers = [\n");
        for r in &t.rows {
            let tier: u32 = num("Tier", &r.tier)?;
            let mut parts = vec![format!("tier = {tier}")];
            if let Some((inputs, secs, level)) = crafts.get(&(legacy_name.clone(), tier)) {
                if *level > 1 {
                    parts.push(format!("level_req = {level}"));
                }
                parts.push(format!(
                    "craft = {{ inputs = {}, seconds = {} }}",
                    qty_map(inputs),
                    (*secs).max(1)
                ));
            }
            if t.station {
                let idx = usize::try_from(tier.saturating_sub(1)).unwrap_or(0);
                let slots = map.station_queue_slots.get(idx).copied().unwrap_or(1);
                parts.push(format!("queue_slots = {slots}"));
            }
            let _ = writeln!(f, "  {{ {} }},", parts.join(", "));
        }
        f.push_str("]\n");
    }
    out.files.insert("equipment/tools.toml".into(), tool_file);
    out.files
        .insert("equipment/stations.toml".into(), station_file);

    // Producers: (tool, tier) → outputs. Tiers without rows inherit the closest lower tier's
    // outputs; every chance is the item's base probability × the tier's ProbabilityBoost.
    let mut gen_rows: BTreeMap<(String, u32), Vec<&GenRow>> = BTreeMap::new();
    for r in legacy
        .producers
        .iter()
        .filter(|r| !dropped(&r.tool_unique_name))
    {
        gen_rows
            .entry((r.tool_unique_name.clone(), num("ToolTier", &r.tool_tier)?))
            .or_default()
            .push(r);
    }
    let mut producer_files: BTreeMap<String, String> = BTreeMap::new();
    for (legacy_name, t) in tools.iter().filter(|(_, t)| !t.station) {
        let mut inherited: Option<&Vec<&GenRow>> = None;
        for r in &t.rows {
            let tier: u32 = num("Tier", &r.tier)?;
            let rows = gen_rows.get(&(legacy_name.clone(), tier)).or(inherited);
            let Some(rows) = rows else { continue };
            inherited = Some(rows);
            let boost: f64 = num("ProbabilityBoost", &r.probability_boost)?;
            let mut outputs = Vec::new();
            for g in rows {
                let it = item(&g.item_unique_name)?;
                let chance = (item_prob.get(&it).copied().unwrap_or(1.0) * boost).min(1.0);
                let qty: u64 = num_or("OutputItemQuantity", &g.output_item_quantity, 1)?;
                let mut o = format!(
                    "{{ item = {}, chance = {}, qty = {qty}",
                    q(&it),
                    float(chance)
                );
                if !g.resource_unique_name.trim().is_empty() {
                    let res = item(&g.resource_unique_name)?;
                    let n: u64 = num_or("ResourceQuantity", &g.resource_quantity, 1)?;
                    let _ = write!(o, ", inputs = {{ {} = {n} }}", q(&res));
                }
                o.push_str(" }");
                outputs.push(o);
            }
            let file_cat = t.key.split('.').next().unwrap_or("core").to_owned();
            let f = producer_files
                .entry(file_cat)
                .or_insert_with(|| HEADER.to_owned());
            let _ = write!(
                f,
                "\n[[producer]]\nequipment = {}\ntier = {tier}\ntick_seconds = {}\n",
                q(&t.key),
                map.tick_seconds
            );
            if let Ok(cap) = r.storage_capacity.trim().parse::<u64>() {
                let _ = writeln!(f, "storage_cap = {cap}");
            }
            let _ = writeln!(f, "outputs = [\n  {},\n]", outputs.join(",\n  "));
        }
    }
    for (cat, text) in producer_files {
        out.files.insert(format!("producers/{cat}.toml"), text);
    }

    // Converter recipes: rows sharing (station, tier, output) are one multi-input recipe.
    let mut recipes: BTreeMap<(String, u32, String), RecipeAcc> = BTreeMap::new();
    for r in legacy
        .recipes
        .iter()
        .filter(|r| !dropped(&r.tool_unique_name))
    {
        let (input, output) = (
            item(&r.input_item_unique_name)?,
            item(&r.output_item_unique_name)?,
        );
        let e = recipes
            .entry((
                r.tool_unique_name.clone(),
                num("ToolTier", &r.tool_tier)?,
                output,
            ))
            .or_insert_with(|| (BTreeMap::new(), 0, 0));
        e.0.insert(input, num("InputQuantity", &r.input_quantity)?);
        e.1 = e.1.max(num("OutputQuantity", &r.output_quantity)?);
        e.2 = e.2.max(num("GenerationDuration", &r.generation_duration)?);
    }
    let mut recipe_files: BTreeMap<String, String> = BTreeMap::new();
    for ((station, tier, output), (inputs, out_qty, secs)) in &recipes {
        let station_key = map.key(station)?;
        let short = station_key
            .rsplit('.')
            .next()
            .unwrap_or(&station_key)
            .to_owned();
        let f = recipe_files
            .entry(short)
            .or_insert_with(|| HEADER.to_owned());
        let _ = write!(
            f,
            "\n[[recipe]]\nkey = {}\nstation = {}\nmin_station_tier = {tier}\ninputs = {}\noutputs = {{ {} = {out_qty} }}\nseconds = {}\n",
            q(output),
            q(&station_key),
            qty_map(inputs),
            q(output),
            (*secs).max(1),
        );
    }
    for (short, text) in recipe_files {
        out.files.insert(format!("recipes/{short}.toml"), text);
    }

    // Categories with their level tables.
    let mut levels: BTreeMap<String, BTreeMap<u32, u64>> = BTreeMap::new();
    for r in legacy
        .levels
        .iter()
        .filter(|r| !map.drop_category.contains_key(r.category.trim()))
    {
        levels
            .entry(r.category.trim().to_owned())
            .or_default()
            .insert(num("Level", &r.level)?, num("StartingXp", &r.starting_xp)?);
    }
    for (name, table) in levels {
        let key = category_key(&name)?;
        let xp: Vec<String> = table.values().map(u64::to_string).collect();
        out.files.insert(
            format!("categories/{key}.toml"),
            format!(
                "{HEADER}\n[category]\nkey = {}\nname = {}\nicon = {}\nlevel_curve = {{ kind = \"table\", xp = [{}] }}\n",
                q(&key),
                q(&name),
                q(&format!("category.{key}")),
                xp.join(", ")
            ),
        );
    }

    out.notes.sort();
    out.notes.dedup();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn converted() -> Output {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let legacy = Legacy::read(&root.join("legacy")).unwrap();
        let map = LegacyMap::load(&root.join("legacy_map.toml")).unwrap();
        convert(&legacy, &map).unwrap()
    }

    #[test]
    fn every_file_is_valid_toml() {
        let out = converted();
        assert!(out.files.len() >= 10);
        for (path, text) in &out.files {
            toml::from_str::<toml::Table>(text).unwrap_or_else(|e| panic!("{path}: {e}"));
        }
    }

    #[test]
    fn renames_ore_and_bar() {
        let out = converted();
        let mining = &out.files["items/mining.toml"];
        assert!(mining.contains("key = \"mining.copper_ore\"\nname = \"Copper Ore\""));
        assert!(mining.contains("key = \"mining.copper_bar\"\nname = \"Copper Bar\""));
        let all: String = out.files.values().cloned().collect();
        assert!(!all.contains("mining_"), "a legacy key leaked through");
        assert!(!all.contains("golden_ore"));
    }

    #[test]
    fn groups_multi_input_recipes() {
        let furnace = &converted().files["recipes/furnace.toml"];
        assert!(furnace.contains(
            "key = \"mining.silver_bar\"\nstation = \"mining.furnace\"\nmin_station_tier = 1\n\
             inputs = { \"mining.oil\" = 2, \"mining.silver_ore\" = 1 }"
        ));
    }

    #[test]
    fn higher_tiers_inherit_boosted_outputs() {
        let mining = &converted().files["producers/mining.toml"];
        // Pickaxe tier 2 has no legacy rows: stone 0.5 × boost 1.2.
        let t2 = mining
            .split("[[producer]]")
            .find(|p| p.contains("mining.pickaxe\"\ntier = 2"))
            .unwrap();
        assert!(t2.contains("{ item = \"mining.stone\", chance = 0.6, qty = 1 }"));
        assert!(t2.contains("{ item = \"mining.copper_ore\", chance = 0.3, qty = 1 }"));
    }

    #[test]
    fn drops_entries_without_mechanics() {
        let out = converted();
        let all: String = out.files.values().cloned().collect();
        for gone in ["oil_silo", "oil_factory", "excavator", "\"crafting\""] {
            assert!(!all.contains(gone), "{gone} should be dropped");
        }
        assert!(
            out.notes
                .iter()
                .any(|n| n.starts_with("dropped mining_oil_silo"))
        );
    }

    #[test]
    fn unknown_references_fail() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut legacy = Legacy::read(&root.join("legacy")).unwrap();
        let map = LegacyMap::load(&root.join("legacy_map.toml")).unwrap();
        legacy.recipes[0].input_item_unique_name = "mining_unobtainium".into();
        let err = convert(&legacy, &map).unwrap_err();
        assert!(err.contains("unknown item `mining_unobtainium`"), "{err}");
    }

    #[test]
    fn rejects_path_like_categories() {
        assert!(category_key("Mining").is_ok());
        for bad in ["../x", "a/b", "Two Words", "a.b", ""] {
            assert!(category_key(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn tidy_keeps_real_hyphens() {
        assert_eq!(
            tidy("The classic metal-used for things."),
            "The classic metal, used for things."
        );
        assert_eq!(tidy("A well-known ore."), "A well-known ore.");
    }

    #[test]
    fn hands_are_core_untradable() {
        let tools = &converted().files["equipment/tools.toml"];
        assert!(tools.contains("key = \"core.player_hands\"\nname = \"Your Hands\""));
        assert!(tools.contains("untradable = true"));
    }
}
