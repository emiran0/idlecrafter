//! `cargo run -p gen-icons [-- --dir <content dir>]`
//!
//! Writes a placeholder for every icon key that has no file yet. Never overwrites an existing
//! icon, so drawn art always wins. Always rewrites `assets/icons/_preview.png`.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::ExitCode;

use content::ICON_DIR;
use gen_icons::{contact_sheet, decode_icon, draw, encode_png, style_for};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut dir = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--dir" => dir = Some(PathBuf::from(args.next().ok_or("--dir needs a path")?)),
            _ => {
                return Err(format!(
                    "unknown argument `{a}`\nusage: gen-icons [--dir <path>]"
                ));
            }
        }
    }
    let dir = content::resolve_dir(dir);
    let (content, _) = content::load_dir(&dir).map_err(|e| format!("content has errors:\n{e}"))?;
    let icon_dir = dir.join(ICON_DIR);
    std::fs::create_dir_all(&icon_dir).map_err(|e| format!("{}: {e}", icon_dir.display()))?;

    let (mut written, mut kept) = (0, 0);
    let mut seen = BTreeSet::new();
    let mut sheet = Vec::new();
    for r in content.icon_refs() {
        if !seen.insert(r.icon.clone()) {
            continue;
        }
        let path = icon_dir.join(format!("{}.png", r.icon));
        if path.exists() {
            kept += 1;
        } else {
            let (shape, style) = style_for(&content, &r);
            let png = encode_png(32, 32, &draw(shape, &style).rgba_bytes())?;
            std::fs::write(&path, png).map_err(|e| format!("{}: {e}", path.display()))?;
            written += 1;
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        match decode_icon(&bytes) {
            Ok(px) => sheet.push(px),
            Err(e) => eprintln!("warning: {} left out of the preview: {e}", path.display()),
        }
    }
    let preview = icon_dir.join("_preview.png");
    std::fs::write(&preview, contact_sheet(&sheet)?)
        .map_err(|e| format!("{}: {e}", preview.display()))?;
    println!(
        "generated {written}, kept {kept} existing; preview at {}",
        preview.display()
    );
    Ok(())
}
