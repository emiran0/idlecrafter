use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

/// Directory for icon files, relative to the content root.
pub const ICON_DIR: &str = "assets/icons/";
/// Directory for scene banners (D57), relative to the content root.
pub const SCENE_DIR: &str = "assets/scenes/";
/// The text source `tools/gen-icons` draws icons and scenes from. Not served, not versioned:
/// the rendered files are the content.
pub const ART_FILE: &str = "assets/art.toml";

/// All files of a content tree, in memory: relative path (`/`-separated) → bytes.
///
/// Loading from memory keeps validation pure and lets tests layer a broken overlay on top
/// of a valid fixture without touching the disk.
#[derive(Debug, Clone, Default)]
pub struct Sources {
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Sources {
    /// Reads every file under `root`. Hidden files (`.DS_Store`, …) are skipped.
    pub fn from_dir(root: &Path) -> io::Result<Self> {
        let mut files = BTreeMap::new();
        walk(root, root, &mut files)?;
        Ok(Self { files })
    }

    /// Adds or replaces files (used for test overlays).
    pub fn overlay(&mut self, other: Sources) {
        self.files.extend(other.files);
    }

    pub fn insert(&mut self, path: &str, bytes: impl Into<Vec<u8>>) {
        self.files.insert(path.to_owned(), bytes.into());
    }
}

/// Generated files: `_*.png` next to icons and scenes (e.g. `_preview.png`). Not content, not
/// versioned. Only the image directories have generated files; a `_name.toml` elsewhere is ordinary content.
pub(crate) fn is_generated(path: &str) -> bool {
    path.strip_prefix(ICON_DIR)
        .or_else(|| path.strip_prefix(SCENE_DIR))
        .is_some_and(|name| name.starts_with('_') && !name.contains('/'))
}

fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) -> io::Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            walk(root, &path, out)?;
        } else {
            let rel = path
                .strip_prefix(root)
                .map_err(io::Error::other)?
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            out.insert(rel, fs::read(&path)?);
        }
    }
    Ok(())
}
