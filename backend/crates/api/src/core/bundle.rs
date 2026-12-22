//! The `/v1/content` bundle and the icon bytes, built once at startup (ARCHITECTURE §1.7, §8).

use std::collections::{BTreeMap, HashMap};

use serde_json::{Map, Value, json};
use sha2::Digest as _;

/// The serialized bundle plus its `ETag`, and icons by `<hash>.png` for dev serving.
pub struct ContentBundle {
    /// Quoted hash of `body`.
    pub etag: String,
    pub body: Vec<u8>,
    pub icons: HashMap<String, Vec<u8>>,
}

/// TOML → JSON. Datetimes become RFC 3339 strings.
pub fn toml_to_json(v: &toml::Value) -> Value {
    match v {
        toml::Value::String(s) => Value::String(s.clone()),
        toml::Value::Integer(i) => Value::from(*i),
        toml::Value::Float(f) => {
            serde_json::Number::from_f64(*f).map_or(Value::Null, Value::Number)
        }
        toml::Value::Boolean(b) => Value::Bool(*b),
        toml::Value::Datetime(d) => Value::String(d.to_string()),
        toml::Value::Array(a) => Value::Array(a.iter().map(toml_to_json).collect()),
        toml::Value::Table(t) => table_to_json(t),
    }
}

pub fn table_to_json(t: &toml::Table) -> Value {
    Value::Object(
        t.iter()
            .map(|(k, v)| (k.clone(), toml_to_json(v)))
            .collect(),
    )
}

impl ContentBundle {
    /// `{ version, config, entries: { <kind>: [...] }, icons: { <icon or scene key>: <url> } }`.
    pub fn build(
        content: &content::Content,
        sources: &content::Sources,
        version: &str,
        asset_base_url: &str,
    ) -> Result<Self, serde_json::Error> {
        let mut config = Value::Null;
        let mut entries: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        for e in content::raw_entries(sources) {
            let data = table_to_json(&e.data);
            if e.kind == "config" {
                config = data;
            } else {
                entries.entry(e.kind).or_default().push(data);
            }
        }
        let manifest = content::image_manifest(content, sources);
        let base = asset_base_url.trim_end_matches('/');
        let icons: Map<String, Value> = manifest
            .iter()
            .map(|(key, hash)| (key.clone(), Value::String(format!("{base}/{hash}.png"))))
            .collect();
        let mut icon_bytes = HashMap::new();
        for (key, path) in content.images() {
            if let (Some(hash), Some(bytes)) = (manifest.get(key), sources.files.get(path)) {
                icon_bytes.insert(format!("{hash}.png"), bytes.clone());
            }
        }
        let body = serde_json::to_vec(&json!({
            "version": version,
            "config": config,
            "entries": entries,
            "icons": icons,
        }))?;
        // The body also depends on ASSET_BASE_URL, so the tag hashes the bytes, not just the
        // content version.
        let digest = sha2::Sha256::digest(&body);
        let tag = digest.iter().take(16).fold(String::new(), |mut s, b| {
            use std::fmt::Write as _;
            let _ = write!(s, "{b:02x}");
            s
        });
        Ok(Self {
            etag: format!("\"{tag}\""),
            body,
            icons: icon_bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn datetimes_become_strings() {
        let t: toml::Table = "from = 2027-01-01T00:00:00Z\nn = [1, 2.5]\n[x]\ny = true\n"
            .parse()
            .unwrap();
        assert_eq!(
            super::table_to_json(&t),
            serde_json::json!({ "from": "2027-01-01T00:00:00Z", "n": [1, 2.5], "x": { "y": true } })
        );
    }
}
