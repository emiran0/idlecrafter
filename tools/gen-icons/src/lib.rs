//! Deterministic placeholder pixel icons for content entries without art (DESIGN_UI §3).

pub mod canvas;
pub mod shapes;

use std::io::Cursor;

use content::schema::EquipmentKind;
use content::{Content, IconOwner, IconRef};

use canvas::SIZE;
pub use shapes::{Shape, Style, draw, hash};

/// Item tags that pick a silhouette, most specific first.
const TAG_SHAPES: &[(&str, Shape)] = &[
    ("quest_material", Shape::QuestGem),
    ("ore", Shape::Ore),
    ("bar", Shape::Bar),
    ("gem", Shape::Gem),
    ("rock", Shape::Rock),
    ("log", Shape::Log),
    ("tree", Shape::Tree),
    ("seed", Shape::Seed),
    ("crop", Shape::Crop),
    ("fish", Shape::Fish),
    ("meal", Shape::Meal),
    ("potion", Shape::Potion),
    ("fuel", Shape::Fuel),
    ("meat", Shape::Meat),
    ("pelt", Shape::Pelt),
];

/// Words in a tool key that pick a silhouette (`mining.pickaxe` → pick).
const TOOL_WORDS: &[(&str, Shape)] = &[
    ("pickaxe", Shape::Pick),
    ("axe", Shape::Axe),
    ("rod", Shape::Rod),
    ("rake", Shape::Rake),
    ("drill", Shape::Drill),
    ("extractor", Shape::Drill),
    ("hands", Shape::Hand),
];

/// Silhouette and hue source for one icon.
pub fn style_for(content: &Content, r: &IconRef<'_>) -> (Shape, Style) {
    let key = r.key.as_str();
    let seed = hash(&r.icon);
    #[allow(clippy::cast_precision_loss)]
    let hue_of = |s: &str| (hash(s) % 360) as f64;
    let (shape, hue) = match r.owner {
        IconOwner::Category => (Shape::Emblem, hue_of(key)),
        IconOwner::Achievement => {
            let cat = content
                .achievements
                .get(r.key)
                .map_or(key, |a| a.category.as_str());
            (Shape::Medal, hue_of(cat))
        }
        IconOwner::Monster => (Shape::Monster, hue_of(key)),
        IconOwner::Biome => (Shape::Landscape, hue_of(key)),
        IconOwner::Item => {
            let tags: &[String] = content.items.get(r.key).map_or(&[], |i| &i.tags);
            let shape = TAG_SHAPES
                .iter()
                .find(|(t, _)| tags.iter().any(|x| x == t))
                .map_or(Shape::Pouch, |(_, s)| *s);
            (shape, hue_of(key))
        }
        IconOwner::Equipment => {
            let eq = content.equipment.get(r.key);
            let cat = eq
                .and_then(|e| e.category.as_ref())
                .map_or(key, |c| c.as_str());
            let name = key.rsplit('.').next().unwrap_or(key);
            let shape = match eq.map(|e| (e.kind, e.slot.as_deref())) {
                Some((EquipmentKind::Weapon, _)) => Shape::Blade,
                Some((EquipmentKind::Armour, Some("head"))) => Shape::Helm,
                Some((EquipmentKind::Armour, Some("feet"))) => Shape::Boot,
                Some((EquipmentKind::Armour, Some("hands"))) => Shape::Glove,
                Some((EquipmentKind::Armour, _)) => Shape::Chest,
                // Tool words win, so a station like the legacy axe still looks like an axe.
                kind => {
                    let word = TOOL_WORDS
                        .iter()
                        .find(|(w, _)| name.split('_').any(|part| part == *w))
                        .map(|(_, s)| *s);
                    match (word, kind) {
                        (Some(s), _) => s,
                        (None, Some((EquipmentKind::Station, _))) => Shape::Station,
                        (None, _) => Shape::Pick,
                    }
                }
            };
            (shape, hue_of(cat) + hue_of(key) % 40.0 - 20.0)
        }
    };
    (shape, Style { hue, seed })
}

pub fn encode_png(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let (w, h) = (
        u32::try_from(width).map_err(|e| e.to_string())?,
        u32::try_from(height).map_err(|e| e.to_string())?,
    );
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

/// Decodes any PNG to 32×32 RGBA (other sizes are rejected; `content check` enforces 32×32).
pub fn decode_icon(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut dec = png::Decoder::new(Cursor::new(bytes));
    dec.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = dec.read_info().map_err(|e| e.to_string())?;
    let size = reader.output_buffer_size().ok_or("image too large")?;
    let mut buf = vec![0; size];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    if (info.width, info.height) != (32, 32) {
        return Err(format!("{}×{} is not 32×32", info.width, info.height));
    }
    let px = &buf[..info.buffer_size()];
    Ok(match info.color_type {
        png::ColorType::Rgba => px.to_vec(),
        png::ColorType::Rgb => px.chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => px
            .chunks(2)
            .flat_map(|c| [c[0], c[0], c[0], c[1]])
            .collect(),
        png::ColorType::Grayscale => px.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
        png::ColorType::Indexed => return Err("indexed PNG was not expanded".into()),
    })
}

/// Contact sheet of icons at 2×, on a checkerboard so transparency shows.
pub fn contact_sheet(icons: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    const SCALE: usize = 2;
    const PAD: usize = 4;
    const COLS: usize = 16;
    let cell = SIZE * SCALE + PAD;
    let rows = icons.len().div_ceil(COLS).max(1);
    let (w, h) = (COLS * cell + PAD, rows * cell + PAD);
    let mut img = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let v = if (x / 8 + y / 8) % 2 == 0 { 236 } else { 214 };
            img[(y * w + x) * 4..][..4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    for (i, icon) in icons.iter().enumerate() {
        let (ox, oy) = (PAD + (i % COLS) * cell, PAD + (i / COLS) * cell);
        for y in 0..SIZE * SCALE {
            for x in 0..SIZE * SCALE {
                let src = &icon[((y / SCALE) * SIZE + x / SCALE) * 4..][..4];
                if src[3] == 0 {
                    continue;
                }
                img[((oy + y) * w + ox + x) * 4..][..4].copy_from_slice(src);
            }
        }
    }
    encode_png(w, h, &img)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use canvas::Rgba;

    const ALL: &[Shape] = &[
        Shape::Ore,
        Shape::Bar,
        Shape::Gem,
        Shape::QuestGem,
        Shape::Rock,
        Shape::Log,
        Shape::Tree,
        Shape::Seed,
        Shape::Crop,
        Shape::Fish,
        Shape::Meal,
        Shape::Potion,
        Shape::Fuel,
        Shape::Meat,
        Shape::Pelt,
        Shape::Pouch,
        Shape::Pick,
        Shape::Axe,
        Shape::Rod,
        Shape::Rake,
        Shape::Drill,
        Shape::Hand,
        Shape::Station,
        Shape::Blade,
        Shape::Helm,
        Shape::Chest,
        Shape::Boot,
        Shape::Glove,
        Shape::Monster,
        Shape::Landscape,
        Shape::Emblem,
        Shape::Medal,
    ];

    #[test]
    fn every_shape_follows_the_icon_spec() {
        for &shape in ALL {
            let c = draw(
                shape,
                &Style {
                    hue: 120.0,
                    seed: hash("x.y"),
                },
            );
            let colours: BTreeSet<_> = c.pixels().filter(|p| *p != Rgba::CLEAR).collect();
            assert!(colours.len() >= 3, "{shape:?} is too plain");
            assert!(
                colours.len() <= 16,
                "{shape:?} uses {} colours",
                colours.len()
            );
            let opaque = c.pixels().filter(|p| p.0[3] == 255).count();
            assert!(opaque > 60, "{shape:?} is nearly empty");
            assert!(
                c.pixels().all(|p| p.0[3] == 0 || p.0[3] == 255),
                "{shape:?} has partial alpha"
            );
        }
    }

    #[test]
    fn drawing_is_deterministic() {
        let a = draw(
            Shape::Monster,
            &Style {
                hue: 10.0,
                seed: hash("forest.wolf"),
            },
        );
        let b = draw(
            Shape::Monster,
            &Style {
                hue: 10.0,
                seed: hash("forest.wolf"),
            },
        );
        assert_eq!(a.rgba_bytes(), b.rgba_bytes());
        // FNV-1a 64 reference values: stable hashes mean stable icons.
        assert_eq!(hash(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(hash("a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn png_round_trips() {
        let c = draw(Shape::Bar, &Style { hue: 30.0, seed: 7 });
        let png = encode_png(SIZE, SIZE, &c.rgba_bytes()).unwrap();
        assert_eq!(decode_icon(&png).unwrap(), c.rgba_bytes());
        assert!(contact_sheet(&[c.rgba_bytes()]).is_ok());
    }
}
