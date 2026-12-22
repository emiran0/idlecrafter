//! `cargo run -p gen-icons [-- --redraw] [--dir <content dir>]`
//!
//! Renders every icon and scene that has no file yet: from `assets/art.toml` where it is
//! listed there, else (icons only) as a placeholder. Existing files are kept, so hand-drawn art
//! always wins; `--redraw` renders the ones listed in `art.toml` again. Always rewrites the
//! contact sheets (`_preview.png`).
//!
//! `gen-icons --art <file> --size <w>x<h> --out <dir>` renders another art file, using the
//! materials and shapes of `assets/art.toml` too (the app's own glyphs, DESIGN_UI §3).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use content::{ART_FILE, ICON_DIR, SCENE_DIR};
use gen_icons::art::{Art, SCENE_SIZE};
use gen_icons::canvas::Canvas;
use gen_icons::{contact_sheet, decode, draw, encode_png, encode_scaled, style_for};

const USAGE: &str = "usage: gen-icons [--redraw] [--dir <path>]
       gen-icons --art <file> --size <w>x<h> [--scale <n>] --out <dir> [--dir <path>]";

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
    let (mut dir, mut art, mut size, mut out, mut redraw) = (None, None, None, None, false);
    let mut scale = 1;
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or(format!("{a} needs a value\n{USAGE}"));
        match a.as_str() {
            "--redraw" => redraw = true,
            "--dir" => dir = Some(PathBuf::from(value()?)),
            "--art" => art = Some(PathBuf::from(value()?)),
            "--size" => size = Some(parse_size(&value()?)?),
            "--scale" => {
                scale = value()?
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("bad --scale")?;
            }
            "--out" => out = Some(PathBuf::from(value()?)),
            _ => return Err(format!("unknown argument `{a}`\n{USAGE}")),
        }
    }
    let dir = content::resolve_dir(dir);
    let base = Art::parse(&read_text(&dir.join(ART_FILE))?)?;
    match (art, size, out) {
        (None, None, None) => game_art(&dir, &base, redraw),
        (Some(art), Some(size), Some(out)) => {
            let extra = Art::parse(&read_text(&art)?)?;
            extra_art(&base.with(extra), size, scale, &out)
        }
        _ => Err(format!("--art, --size and --out go together\n{USAGE}")),
    }
}

fn parse_size(s: &str) -> Result<(usize, usize), String> {
    s.split_once('x')
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .ok_or_else(|| format!("bad size `{s}` (want e.g. 16x16)"))
}

fn read_text(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn png(c: &Canvas) -> Result<Vec<u8>, String> {
    let (w, h) = c.size();
    encode_png(w, h, &c.rgba_bytes())
}

fn game_art(dir: &Path, art: &Art, redraw: bool) -> Result<(), String> {
    let (content, _) = content::load_dir(dir).map_err(|e| format!("content has errors:\n{e}"))?;
    let (mut written, mut kept) = (0, 0);

    let icon_dir = dir.join(ICON_DIR);
    std::fs::create_dir_all(&icon_dir).map_err(|e| format!("{}: {e}", icon_dir.display()))?;
    let mut seen = BTreeSet::new();
    let mut sheet = Vec::new();
    for r in content.icon_refs() {
        if !seen.insert(r.icon.clone()) {
            continue;
        }
        let path = icon_dir.join(format!("{}.png", r.icon));
        let spec = art.icons.get(&r.icon);
        if path.exists() && !(redraw && spec.is_some()) {
            kept += 1;
        } else {
            let canvas = if let Some(spec) = spec {
                art.icon(spec, (32, 32))
                    .map_err(|e| format!("{}: {e}", r.icon))?
            } else {
                let (shape, style) = style_for(&content, &r);
                draw(shape, &style)
            };
            write(&path, &png(&canvas)?)?;
            written += 1;
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        match decode(&bytes, (32, 32)) {
            Ok(px) => sheet.push(px),
            Err(e) => eprintln!("warning: {} left out of the preview: {e}", path.display()),
        }
    }
    if let Some(key) = art.icons.keys().find(|k| !seen.contains(*k)) {
        return Err(format!(
            "art.toml draws `{key}`, but no content entry uses it"
        ));
    }
    write(
        &icon_dir.join("_preview.png"),
        &contact_sheet(&sheet, (32, 32), 16)?,
    )?;

    let scene_dir = dir.join(SCENE_DIR);
    std::fs::create_dir_all(&scene_dir).map_err(|e| format!("{}: {e}", scene_dir.display()))?;
    let mut sheet = Vec::new();
    for (key, spec) in &art.scenes {
        let path = scene_dir.join(format!("{key}.png"));
        let canvas = art.scene(spec).map_err(|e| format!("{key}: {e}"))?;
        if path.exists() && !redraw {
            kept += 1;
        } else {
            write(&path, &png(&canvas)?)?;
            written += 1;
        }
        sheet.push(canvas.rgba_bytes());
    }
    write(
        &scene_dir.join("_preview.png"),
        &contact_sheet(&sheet, SCENE_SIZE, 4)?,
    )?;
    println!("drew {written}, kept {kept}; contact sheets: _preview.png in icons/ and scenes/");
    Ok(())
}

fn extra_art(art: &Art, size: (usize, usize), scale: usize, out: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    for (name, spec) in &art.icons {
        let canvas = art.icon(spec, size).map_err(|e| format!("{name}: {e}"))?;
        let bytes = encode_scaled(&canvas.rgba_bytes(), size, scale)?;
        write(&out.join(format!("{name}.png")), &bytes)?;
    }
    for (name, spec) in &art.scenes {
        let canvas = art.scene(spec).map_err(|e| format!("{name}: {e}"))?;
        write(&out.join(format!("{name}.png")), &png(&canvas)?)?;
    }
    println!(
        "drew {} in {}",
        art.icons.len() + art.scenes.len(),
        out.display()
    );
    Ok(())
}
