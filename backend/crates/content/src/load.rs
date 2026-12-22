use std::collections::BTreeMap;
use std::ops::Deref;

use domain::ContentKey;
use serde::de::DeserializeOwned;

use crate::diag::Diags;
use crate::schema::{
    Achievement, Biome, Category, Config, Consumable, Equipment, FileDoc, Item, LootTable,
    Modifier, Monster, Producer, Quest, QuestGroup, Recipe, UpgradeTable,
};
use crate::source::{ART_FILE, ICON_DIR, SCENE_DIR, Sources, is_generated};

pub const CONFIG_FILE: &str = "config.toml";

/// A content definition plus the file it came from (for error messages).
#[derive(Debug, Clone)]
pub struct Entry<T> {
    pub file: String,
    pub def: T,
}

impl<T> Deref for Entry<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.def
    }
}

pub type Map<T> = BTreeMap<ContentKey, Entry<T>>;

/// All loaded content, indexed by key.
#[derive(Debug, Clone)]
pub struct Content {
    pub config: Config,
    pub categories: Map<Category>,
    pub items: Map<Item>,
    pub equipment: Map<Equipment>,
    pub producers: Vec<Entry<Producer>>,
    pub recipes: Map<Recipe>,
    /// Keyed by the consumable item.
    pub consumables: Map<Consumable>,
    pub upgrade_tables: Map<UpgradeTable>,
    pub monsters: Map<Monster>,
    pub biomes: Map<Biome>,
    pub loot_tables: Map<LootTable>,
    pub quests: Map<Quest>,
    pub quest_groups: Map<QuestGroup>,
    pub achievements: Map<Achievement>,
    pub modifiers: Map<Modifier>,
    /// Icon key → file path (`assets/icons/<key>.png`).
    pub icons: BTreeMap<String, String>,
    /// Scene key → file path (`assets/scenes/<key>.png`).
    pub scenes: BTreeMap<String, String>,
}

/// What an icon is drawn for (`gen-icons` picks a silhouette from this).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconOwner {
    Category,
    Item,
    Equipment,
    Monster,
    Biome,
    Achievement,
}

/// One content entry that needs an icon.
#[derive(Debug, Clone)]
pub struct IconRef<'a> {
    pub owner: IconOwner,
    pub key: &'a ContentKey,
    pub file: &'a str,
    /// `icon` field, or the entry key when absent.
    pub icon: String,
}

impl Content {
    /// Every served image, icons and scenes: key → file path. The two never share a key
    /// (`content check`).
    pub fn images(&self) -> impl Iterator<Item = (&str, &String)> {
        self.icons
            .iter()
            .chain(&self.scenes)
            .map(|(k, p)| (k.as_str(), p))
    }

    /// Every entry that has an icon, in a stable order.
    pub fn icon_refs(&self) -> Vec<IconRef<'_>> {
        fn add<'a, T>(
            out: &mut Vec<IconRef<'a>>,
            owner: IconOwner,
            map: &'a Map<T>,
            icon: impl Fn(&'a T) -> &'a Option<ContentKey>,
        ) {
            for (key, e) in map {
                let icon = icon(&e.def).as_ref().unwrap_or(key).to_string();
                out.push(IconRef {
                    owner,
                    key,
                    file: &e.file,
                    icon,
                });
            }
        }
        let mut out = Vec::new();
        add(&mut out, IconOwner::Category, &self.categories, |d| &d.icon);
        add(&mut out, IconOwner::Item, &self.items, |d| &d.icon);
        add(&mut out, IconOwner::Equipment, &self.equipment, |d| &d.icon);
        add(&mut out, IconOwner::Monster, &self.monsters, |d| &d.icon);
        add(&mut out, IconOwner::Biome, &self.biomes, |d| &d.icon);
        add(&mut out, IconOwner::Achievement, &self.achievements, |d| {
            &d.icon
        });
        out
    }
}

/// Which sections each content directory may hold (CONTENT §1).
const DIRS: &[(&str, &[&str])] = &[
    ("categories", &["category"]),
    ("items", &["item"]),
    ("equipment", &["equipment"]),
    ("producers", &["producer"]),
    ("recipes", &["recipe"]),
    ("upgrades", &["upgrade_table"]),
    ("consumables", &["consumable"]),
    ("combat", &["biome", "monster", "loot_table"]),
    ("quests", &["quest", "quest_group"]),
    ("achievements", &["achievement"]),
    ("modifiers", &["modifier"]),
];

pub(crate) enum FileKind {
    Config,
    Toml(&'static [&'static str]),
    Icon(String),
    Scene(String),
    Ignored,
    Stray,
}

/// Whether a file is content (config, a section file, an icon or a scene), i.e. counts for
/// `content_version`. Docs, generated previews and stray files don't.
pub(crate) fn is_content_file(path: &str) -> bool {
    matches!(
        classify(path),
        FileKind::Config | FileKind::Toml(_) | FileKind::Icon(_) | FileKind::Scene(_)
    )
}

// Extensions are matched exactly: content files must be lowercase `.toml` / `.png` / `.md`.
#[allow(clippy::case_sensitive_file_extension_comparisons)]
pub(crate) fn classify(path: &str) -> FileKind {
    if path == CONFIG_FILE {
        return FileKind::Config;
    }
    if is_generated(path) || path == ART_FILE || path.ends_with(".md") {
        return FileKind::Ignored;
    }
    let image = |name: &str| {
        let stem = name.strip_suffix(".png")?;
        (!stem.contains('/')).then(|| stem.to_owned())
    };
    if let Some(name) = path.strip_prefix(ICON_DIR) {
        return image(name).map_or(FileKind::Stray, FileKind::Icon);
    }
    if let Some(name) = path.strip_prefix(SCENE_DIR) {
        return image(name).map_or(FileKind::Stray, FileKind::Scene);
    }
    if let Some((dir, name)) = path.split_once('/')
        && name.ends_with(".toml")
        && !name.contains('/')
        && let Some((_, sections)) = DIRS.iter().find(|(d, _)| *d == dir)
    {
        return FileKind::Toml(sections);
    }
    FileKind::Stray
}

fn parse<T: DeserializeOwned>(path: &str, bytes: &[u8], diags: &mut Diags) -> Option<T> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        diags.error("parse", path, None, "file is not valid UTF-8");
        return None;
    };
    match toml::from_str(text) {
        Ok(v) => Some(v),
        Err(e) => {
            diags.error("parse", path, None, e.to_string().trim_end());
            None
        }
    }
}

fn insert<T>(
    map: &mut Map<T>,
    kind: &str,
    key: &ContentKey,
    file: &str,
    def: T,
    diags: &mut Diags,
) {
    if let Some(prev) = map.get(key) {
        diags.error(
            "duplicate-key",
            file,
            Some(key.as_str()),
            format!("{kind} `{key}` is already defined in {}", prev.file),
        );
        return;
    }
    map.insert(
        key.clone(),
        Entry {
            file: file.to_owned(),
            def,
        },
    );
}

/// Everything except `config.toml`, collected while files are read.
#[derive(Default)]
struct Defs {
    categories: Map<Category>,
    items: Map<Item>,
    equipment: Map<Equipment>,
    producers: Vec<Entry<Producer>>,
    recipes: Map<Recipe>,
    consumables: Map<Consumable>,
    upgrade_tables: Map<UpgradeTable>,
    monsters: Map<Monster>,
    biomes: Map<Biome>,
    loot_tables: Map<LootTable>,
    quests: Map<Quest>,
    quest_groups: Map<QuestGroup>,
    achievements: Map<Achievement>,
    modifiers: Map<Modifier>,
    icons: BTreeMap<String, String>,
    scenes: BTreeMap<String, String>,
}

/// Parses every file. Returns `None` when `config.toml` is missing or unreadable, because
/// nothing can be validated without it. Parse errors in other files are reported and the
/// file is skipped.
pub(crate) fn load(sources: &Sources, diags: &mut Diags) -> Option<Content> {
    let mut config = None;
    let mut d = Defs::default();

    for (path, bytes) in &sources.files {
        match classify(path) {
            FileKind::Config => config = parse::<Config>(path, bytes, diags),
            FileKind::Ignored => {}
            FileKind::Stray => diags.error(
                "stray-file",
                path,
                None,
                "file is not part of the content layout (see docs/CONTENT.md §1)",
            ),
            FileKind::Icon(key) => {
                d.icons.insert(key, path.clone());
            }
            FileKind::Scene(key) => {
                d.scenes.insert(key, path.clone());
            }
            FileKind::Toml(allowed) => {
                if let Some(doc) = parse::<FileDoc>(path, bytes, diags) {
                    add_file(&mut d, path, allowed, doc, diags);
                }
            }
        }
    }

    let Some(config) = config else {
        if !sources.files.contains_key(CONFIG_FILE) {
            diags.error("parse", CONFIG_FILE, None, "config.toml is missing");
        }
        return None;
    };
    Some(Content {
        config,
        categories: d.categories,
        items: d.items,
        equipment: d.equipment,
        producers: d.producers,
        recipes: d.recipes,
        consumables: d.consumables,
        upgrade_tables: d.upgrade_tables,
        monsters: d.monsters,
        biomes: d.biomes,
        loot_tables: d.loot_tables,
        quests: d.quests,
        quest_groups: d.quest_groups,
        achievements: d.achievements,
        modifiers: d.modifiers,
        icons: d.icons,
        scenes: d.scenes,
    })
}

fn add_file(c: &mut Defs, path: &str, allowed: &[&str], doc: FileDoc, diags: &mut Diags) {
    let sections = doc.sections();
    for s in &sections {
        if !allowed.contains(s) {
            diags.error(
                "wrong-section",
                path,
                None,
                format!(
                    "`{s}` entries don't belong in this directory (allowed here: {})",
                    allowed.join(", ")
                ),
            );
        }
    }
    if sections.iter().any(|s| !allowed.contains(s)) {
        return;
    }
    let d = diags;
    if let Some(v) = doc.category {
        let k = v.key.clone();
        insert(&mut c.categories, "category", &k, path, v, d);
    }
    for v in doc.item {
        let k = v.key.clone();
        insert(&mut c.items, "item", &k, path, v, d);
    }
    for v in doc.equipment {
        let k = v.key.clone();
        insert(&mut c.equipment, "equipment", &k, path, v, d);
    }
    for v in doc.producer {
        c.producers.push(Entry {
            file: path.to_owned(),
            def: v,
        });
    }
    for v in doc.recipe {
        let k = v.key.clone();
        insert(&mut c.recipes, "recipe", &k, path, v, d);
    }
    for v in doc.upgrade_table {
        let k = v.key.clone();
        insert(&mut c.upgrade_tables, "upgrade table", &k, path, v, d);
    }
    for v in doc.consumable {
        let k = v.item.clone();
        insert(&mut c.consumables, "consumable for item", &k, path, v, d);
    }
    for v in doc.monster {
        let k = v.key.clone();
        insert(&mut c.monsters, "monster", &k, path, v, d);
    }
    for v in doc.biome {
        let k = v.key.clone();
        insert(&mut c.biomes, "biome", &k, path, v, d);
    }
    for v in doc.loot_table {
        let k = v.key.clone();
        insert(&mut c.loot_tables, "loot table", &k, path, v, d);
    }
    for v in doc.quest {
        let k = v.key.clone();
        insert(&mut c.quests, "quest", &k, path, v, d);
    }
    for v in doc.quest_group {
        let k = v.key.clone();
        insert(&mut c.quest_groups, "quest group", &k, path, v, d);
    }
    for v in doc.achievement {
        let k = v.key.clone();
        insert(&mut c.achievements, "achievement", &k, path, v, d);
    }
    for v in doc.modifier {
        let k = v.key.clone();
        insert(&mut c.modifiers, "modifier", &k, path, v, d);
    }
}
