//! The game's pixel art (DESIGN_UI §3): renders `content/assets/art.toml`, and deterministic
//! placeholders for content entries it doesn't list.

pub mod art;
pub mod canvas;
pub mod shapes;

use std::io::Cursor;

use content::schema::EquipmentKind;
use content::{Content, IconOwner, IconRef};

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
    encode(width, height, png::ColorType::Rgba, rgba)
}

/// Enlarged `scale` times. Fully opaque images lose the alpha channel (app icons can't have one).
pub fn encode_scaled(rgba: &[u8], (w, h): (usize, usize), scale: usize) -> Result<Vec<u8>, String> {
    let opaque = rgba.chunks(4).all(|p| p[3] == 255);
    let (channels, colour) = if opaque {
        (3, png::ColorType::Rgb)
    } else {
        (4, png::ColorType::Rgba)
    };
    let mut data = Vec::with_capacity(w * h * scale * scale * channels);
    for y in 0..h * scale {
        for x in 0..w * scale {
            let i = ((y / scale) * w + x / scale) * 4;
            data.extend_from_slice(&rgba[i..i + channels]);
        }
    }
    encode(w * scale, h * scale, colour, &data)
}

fn encode(
    width: usize,
    height: usize,
    colour: png::ColorType,
    data: &[u8],
) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let (w, h) = (
        u32::try_from(width).map_err(|e| e.to_string())?,
        u32::try_from(height).map_err(|e| e.to_string())?,
    );
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(colour);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(data).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

/// Decodes a PNG of exactly `size` to RGBA (`content check` enforces the same sizes).
pub fn decode(bytes: &[u8], size: (u32, u32)) -> Result<Vec<u8>, String> {
    let mut dec = png::Decoder::new(Cursor::new(bytes));
    dec.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = dec.read_info().map_err(|e| e.to_string())?;
    let len = reader.output_buffer_size().ok_or("image too large")?;
    let mut buf = vec![0; len];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    if (info.width, info.height) != size {
        return Err(format!(
            "{}×{} is not {}×{}",
            info.width, info.height, size.0, size.1
        ));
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

/// Contact sheet at 3× in the app's dark wood, so contrast is judged where icons are used.
pub fn contact_sheet(
    images: &[Vec<u8>],
    (iw, ih): (usize, usize),
    cols: usize,
) -> Result<Vec<u8>, String> {
    const SCALE: usize = 3;
    const PAD: usize = 6;
    const GROUND: [u8; 4] = [0x3a, 0x2a, 0x21, 255];
    let (cw, ch) = (iw * SCALE + PAD, ih * SCALE + PAD);
    let rows = images.len().div_ceil(cols).max(1);
    let (w, h) = (cols * cw + PAD, rows * ch + PAD);
    let mut img = GROUND.repeat(w * h);
    for (i, image) in images.iter().enumerate() {
        let (ox, oy) = (PAD + (i % cols) * cw, PAD + (i / cols) * ch);
        for y in 0..ih * SCALE {
            for x in 0..iw * SCALE {
                let src = &image[((y / SCALE) * iw + x / SCALE) * 4..][..4];
                if src[3] != 0 {
                    img[((oy + y) * w + ox + x) * 4..][..4].copy_from_slice(src);
                }
            }
        }
    }
    encode_png(w, h, &img)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use canvas::{Rgba, SIZE};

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
        assert_eq!(decode(&png, (32, 32)).unwrap(), c.rgba_bytes());
        assert!(contact_sheet(&[c.rgba_bytes()], (SIZE, SIZE), 4).is_ok());
    }
}
