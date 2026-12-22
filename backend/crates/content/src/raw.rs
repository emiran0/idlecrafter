//! Content entries as plain TOML values, for mirroring into the database (ARCHITECTURE §8).

use crate::load::{CONFIG_FILE, FileKind, classify};
use crate::source::Sources;

/// One `[[section]]` table of a content file, or the whole `config.toml`.
#[derive(Debug, Clone, PartialEq)]
pub struct RawEntry {
    /// The section name (`item`, `producer`, …) or `config`.
    pub kind: String,
    /// The entry's `key`. Producers have none and use `<equipment>@<tier>`; consumables use
    /// their `item`; the config entry is `config`.
    pub key: String,
    pub deprecated: bool,
    pub data: toml::Table,
}

/// Every entry of every content file, sorted by `(kind, key)`. Call on validated content:
/// files that don't parse and tables without a key are skipped.
pub fn raw_entries(sources: &Sources) -> Vec<RawEntry> {
    let mut out = Vec::new();
    for (path, bytes) in &sources.files {
        let Ok(text) = std::str::from_utf8(bytes) else {
            continue;
        };
        match classify(path) {
            FileKind::Config => {
                if let Ok(data) = text.parse::<toml::Table>() {
                    out.push(RawEntry {
                        kind: "config".into(),
                        key: CONFIG_FILE.trim_end_matches(".toml").into(),
                        deprecated: false,
                        data,
                    });
                }
            }
            FileKind::Toml(sections) => {
                let Ok(table) = text.parse::<toml::Table>() else {
                    continue;
                };
                for section in sections {
                    // `[[item]]` (array of tables) or a single `[category]` table.
                    let items: Vec<&toml::Table> = match table.get(*section) {
                        Some(toml::Value::Array(a)) => {
                            a.iter().filter_map(toml::Value::as_table).collect()
                        }
                        Some(toml::Value::Table(t)) => vec![t],
                        _ => continue,
                    };
                    for data in items {
                        let Some(key) = entry_key(section, data) else {
                            continue;
                        };
                        out.push(RawEntry {
                            kind: (*section).to_owned(),
                            key,
                            deprecated: data
                                .get("deprecated")
                                .and_then(toml::Value::as_bool)
                                .unwrap_or(false),
                            data: data.clone(),
                        });
                    }
                }
            }
            FileKind::Icon(_) | FileKind::Scene(_) | FileKind::Ignored | FileKind::Stray => {}
        }
    }
    out.sort_by(|a, b| (&a.kind, &a.key).cmp(&(&b.kind, &b.key)));
    out
}

fn entry_key(section: &str, data: &toml::Table) -> Option<String> {
    if let Some(key) = data.get("key").and_then(toml::Value::as_str) {
        return Some(key.to_owned());
    }
    // A consumable describes the item it's named after (meals and potions: their effects).
    if section == "consumable" {
        return data.get("item")?.as_str().map(str::to_owned);
    }
    if section == "producer" {
        let equipment = data.get("equipment")?.as_str()?;
        let tier = data.get("tier")?.as_integer()?;
        return Some(format!("{equipment}@{tier}"));
    }
    None
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn sources(files: &[(&str, &str)]) -> Sources {
        Sources {
            files: files
                .iter()
                .map(|(p, t)| ((*p).to_owned(), t.as_bytes().to_vec()))
                .collect::<BTreeMap<_, _>>(),
        }
    }

    #[test]
    fn collects_sections_config_producer_and_consumable_keys() {
        let s = sources(&[
            ("config.toml", "a = 1\n"),
            (
                "items/x.toml",
                "[[item]]\nkey = \"m.ore\"\n\n[[item]]\nkey = \"m.old\"\ndeprecated = true\n",
            ),
            (
                "producers/p.toml",
                "[[producer]]\nequipment = \"m.pick\"\ntier = 2\n",
            ),
            ("categories/m.toml", "[category]\nkey = \"mining\"\n"),
            (
                "consumables/meals.toml",
                "[[consumable]]\nitem = \"c.stew\"\neffects = []\n",
            ),
            ("items/README.md", "[[item]]\nkey = \"nope\"\n"),
            ("assets/icons/m.ore.png", "png"),
        ]);
        let e = raw_entries(&s);
        let ids: Vec<_> = e
            .iter()
            .map(|e| (e.kind.as_str(), e.key.as_str(), e.deprecated))
            .collect();
        assert_eq!(
            ids,
            [
                ("category", "mining", false),
                ("config", "config", false),
                ("consumable", "c.stew", false),
                ("item", "m.old", true),
                ("item", "m.ore", false),
                ("producer", "m.pick@2", false),
            ]
        );
        assert_eq!(
            e[1].data.get("a").and_then(toml::Value::as_integer),
            Some(1)
        );
    }

    #[test]
    fn real_content_has_unique_ids() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../content");
        let s = Sources::from_dir(&dir).unwrap();
        let e = raw_entries(&s);
        assert!(e.len() > 50);
        let mut ids: Vec<_> = e.iter().map(|e| (&e.kind, &e.key)).collect();
        ids.dedup();
        assert_eq!(ids.len(), e.len(), "(kind, key) must be unique");
        // Every loaded entry is mirrored, whatever its table shape.
        let c = crate::load_dir(&dir).unwrap().0;
        let count = |kind: &str| e.iter().filter(|x| x.kind == kind).count();
        assert_eq!(count("category"), c.categories.len());
        assert_eq!(count("item"), c.items.len());
        assert_eq!(count("producer"), c.producers.len());
        assert_eq!(count("quest"), c.quests.len());
    }
}
