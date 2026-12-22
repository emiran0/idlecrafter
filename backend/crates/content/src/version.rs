use std::collections::BTreeMap;
use std::fmt::Write as _;

use sha2::{Digest, Sha256};

use crate::load::{Content, is_content_file};
use crate::source::Sources;

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// SHA-256 over every content file and icon (sorted by path), as hex. Docs, generated previews
/// and stray files are excluded. Any change to rules or art gives a new version
/// (ARCHITECTURE §8); editing a README doesn't.
pub fn content_version(sources: &Sources) -> String {
    let mut h = Sha256::new();
    for (path, bytes) in sources.files.iter().filter(|(p, _)| is_content_file(p)) {
        h.update(path.as_bytes());
        h.update([0]);
        h.update((bytes.len() as u64).to_be_bytes());
        h.update(bytes);
    }
    hex(&h.finalize())
}

/// `icon or scene key → first 16 hex chars of the file's SHA-256`. Images are served at
/// `/assets/<hash>.png` with immutable caching (D13, D57).
pub fn image_manifest(content: &Content, sources: &Sources) -> BTreeMap<String, String> {
    content
        .images()
        .filter_map(|(key, path)| {
            let bytes = sources.files.get(path)?;
            let mut digest = hex(&Sha256::digest(bytes));
            digest.truncate(16);
            Some((key.to_owned(), digest))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_changes_with_content_but_not_previews_or_docs() {
        let mut s = Sources::default();
        s.insert("config.toml", "a = 1");
        let v1 = content_version(&s);
        s.insert("assets/icons/_preview.png", "x");
        s.insert("assets/scenes/_preview.png", "x");
        s.insert("assets/art.toml", "source of the rendered files");
        s.insert("CLAUDE.md", "docs");
        s.insert("items/README.md", "docs");
        s.insert("notes.txt", "stray");
        assert_eq!(v1, content_version(&s));
        // `_` only marks generated files in the icon directory; elsewhere it's content.
        s.insert("items/_shared.toml", "[[item]]");
        assert_ne!(v1, content_version(&s));
        s.files.remove("items/_shared.toml");
        s.insert("config.toml", "a = 2");
        assert_ne!(v1, content_version(&s));
        assert_eq!(v1.len(), 64);
    }
}
