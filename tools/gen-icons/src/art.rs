//! Art described as text (DESIGN_UI §3): `content/assets/art.toml` names materials, shapes
//! built from a few drawing lines, and which shape and materials each icon uses. This module
//! only knows how to draw; what an item looks like is content.
//!
//! One line is one operation. `M` is a material (shaded light → dark) or one flat step of it
//! (`copper.l`, `.b`, `.d`, `.o` for light, base, dark, outline):
//!
//! ```text
//! rect M x0,y0 x1,y1        ell M cx,cy rx,ry       poly M x,y x,y x,y …
//! line M x,y x,y r          px M x,y x,y …          dust M x0,y0 x1,y1 percent
//! cut rect|ell|poly …       use shape M … @dx,dy    flip shape M … @dx,dy
//! ```
//!
//! Inside a shape, `$1`, `$2`, … are the words given after the shape's name.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::canvas::{Canvas, Prim, Ramp, Rgba};

/// Nested `use` lines allowed before a shape is taken to contain itself.
const MAX_DEPTH: usize = 6;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Art {
    /// Material → `[light, base, dark, outline]` as `#rrggbb`.
    #[serde(default)]
    materials: BTreeMap<String, [String; 4]>,
    /// Shape → drawing lines.
    #[serde(default)]
    shapes: BTreeMap<String, String>,
    /// Icon key → `shape material …`.
    #[serde(default)]
    pub icons: BTreeMap<String, String>,
    /// Scene key → shape (drawn at [`SCENE_SIZE`], without an outline).
    #[serde(default)]
    pub scenes: BTreeMap<String, String>,
}

/// Scenes are wide banners.
pub const SCENE_SIZE: (usize, usize) = (96, 48);

type Point = (f64, f64);

impl Art {
    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| format!("art.toml: {e}"))
    }

    /// `extra`'s icons and scenes, drawn with the materials and shapes of both (its own win).
    #[must_use]
    pub fn with(mut self, extra: Art) -> Self {
        self.materials.extend(extra.materials);
        self.shapes.extend(extra.shapes);
        self.icons = extra.icons;
        self.scenes = extra.scenes;
        self
    }

    pub fn icon(&self, spec: &str, size: (usize, usize)) -> Result<Canvas, String> {
        self.shape(spec, size, 0)
    }

    pub fn scene(&self, spec: &str) -> Result<Canvas, String> {
        let mut c = Canvas::new(SCENE_SIZE.0, SCENE_SIZE.1);
        self.run(&mut c, spec, 0)?;
        Ok(c)
    }

    fn shape(&self, spec: &str, size: (usize, usize), depth: usize) -> Result<Canvas, String> {
        let mut c = Canvas::new(size.0, size.1);
        self.run(&mut c, spec, depth)?;
        c.outline();
        Ok(c)
    }

    fn run(&self, c: &mut Canvas, spec: &str, depth: usize) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Err(format!("`{spec}`: shapes nested too deeply"));
        }
        let mut words = spec.split_whitespace();
        let name = words.next().ok_or("empty shape")?;
        let args: Vec<&str> = words.collect();
        let body = self
            .shapes
            .get(name)
            .ok_or_else(|| format!("unknown shape `{name}`"))?;
        for (n, line) in body.lines().enumerate() {
            let line = line.split('#').next().unwrap_or_default().trim();
            if line.is_empty() {
                continue;
            }
            let words = line
                .split_whitespace()
                .map(|w| match w.strip_prefix('$') {
                    None => Ok(w.to_owned()),
                    Some(rest) => {
                        let (n, step) = rest.split_once('.').unwrap_or((rest, ""));
                        let arg = n
                            .parse::<usize>()
                            .ok()
                            .and_then(|i| args.get(i.checked_sub(1)?))
                            .ok_or_else(|| format!("`{w}` has no value"))?;
                        Ok(if step.is_empty() {
                            (*arg).to_owned()
                        } else {
                            format!("{arg}.{step}")
                        })
                    }
                })
                .collect::<Result<Vec<_>, String>>()
                .and_then(|w| self.line(c, &w, depth));
            words.map_err(|e| format!("shape `{name}` line {}: {e}", n + 1))?;
        }
        Ok(())
    }

    fn line(&self, c: &mut Canvas, w: &[String], depth: usize) -> Result<(), String> {
        let op = w[0].as_str();
        match op {
            "use" | "flip" => {
                let (at, spec) = w[1..].split_last().ok_or("needs a shape")?;
                let (dx, dy) = point(at.strip_prefix('@').ok_or("needs `@dx,dy` at the end")?)?;
                let sub = self.shape(&spec.join(" "), (32, 32), depth + 1)?;
                #[allow(clippy::cast_possible_truncation)] // tiny offsets
                c.blit(&sub, dx as isize, dy as isize, op == "flip");
            }
            "cut" => c.clear(&prim(w.get(1).ok_or("needs a form")?, &w[2..])?),
            "px" => {
                let colour = self.colour(w.get(1).ok_or("needs a material")?)?;
                for p in &w[2..] {
                    let (x, y) = point(p)?;
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    c.set(x.max(0.0) as usize, y.max(0.0) as usize, colour);
                }
            }
            "dust" => {
                let (pct, rest) = w[2..].split_last().ok_or("needs a percentage")?;
                let pct = pct.parse().map_err(|_| format!("bad percentage `{pct}`"))?;
                c.speckle(&prim("rect", rest)?, self.colour(&w[1])?, pct);
            }
            _ => {
                let material = w.get(1).ok_or("needs a material")?;
                let p = prim(op, &w[2..])?;
                if material.contains('.') {
                    c.flat(&p, self.colour(material)?);
                } else {
                    c.fill(&p, &self.ramp(material)?);
                }
            }
        }
        Ok(())
    }

    fn ramp(&self, name: &str) -> Result<Ramp, String> {
        let m = self
            .materials
            .get(name)
            .ok_or_else(|| format!("unknown material `{name}`"))?;
        Ok(Ramp {
            light: hex(&m[0])?,
            base: hex(&m[1])?,
            dark: hex(&m[2])?,
            outline: hex(&m[3])?,
        })
    }

    /// `copper.l`; a bare name means its base step.
    fn colour(&self, word: &str) -> Result<Rgba, String> {
        let (name, step) = word.split_once('.').unwrap_or((word, "b"));
        let r = self.ramp(name)?;
        match step {
            "l" => Ok(r.light),
            "b" => Ok(r.base),
            "d" => Ok(r.dark),
            "o" => Ok(r.outline),
            _ => Err(format!("unknown step `{word}` (l, b, d or o)")),
        }
    }
}

fn hex(s: &str) -> Result<Rgba, String> {
    let n = s
        .strip_prefix('#')
        .filter(|h| h.len() == 6)
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .ok_or_else(|| format!("bad colour `{s}`"))?;
    let [_, rgb @ ..] = n.to_be_bytes();
    Ok(Rgba([rgb[0], rgb[1], rgb[2], 255]))
}

fn number(s: &str) -> Result<f64, String> {
    s.parse().map_err(|_| format!("bad number `{s}`"))
}

fn point(s: &str) -> Result<Point, String> {
    let (x, y) = s
        .split_once(',')
        .ok_or_else(|| format!("bad point `{s}`"))?;
    Ok((number(x)?, number(y)?))
}

fn prim(form: &str, w: &[String]) -> Result<Prim, String> {
    match (form, w) {
        ("rect", [a, b]) => {
            let ((x0, y0), (x1, y1)) = (point(a)?, point(b)?);
            Ok(Prim::Rect { x0, y0, x1, y1 })
        }
        ("ell", [c, r]) => {
            let ((cx, cy), (rx, ry)) = (point(c)?, point(r)?);
            Ok(Prim::Ellipse { cx, cy, rx, ry })
        }
        ("line", [a, b, r]) => Ok(Prim::Line {
            a: point(a)?,
            b: point(b)?,
            r: number(r)?,
        }),
        ("poly", pts) if pts.len() >= 3 => Ok(Prim::Poly(
            pts.iter().map(|p| point(p)).collect::<Result<_, _>>()?,
        )),
        _ => Err(format!("can't read `{form} {}`", w.join(" "))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ART: &str = r##"
        [materials]
        m = ["#ffffff", "#808080", "#404040", "#000000"]
        [shapes]
        box = "rect $1 4,4 28,28  # a comment\npx $1.d 5,5"
        pair = "use box m @0,0\nflip box m @8,8"
        loop = "use loop @0,0"
        bad = "rect nope 1,1 2,2"
    "##;

    #[test]
    fn draws_shapes_with_materials_and_an_outline() {
        let art = Art::parse(ART).unwrap();
        let c = art.icon("box m", (32, 32)).unwrap();
        let px: Vec<_> = c.pixels().collect();
        assert_eq!(px[4 * 32 + 4], Rgba([255, 255, 255, 255]));
        assert_eq!(px[5 * 32 + 5], Rgba([0x40, 0x40, 0x40, 255]));
        assert_eq!(px[3 * 32 + 4], Rgba([0, 0, 0, 255]), "outline");
        assert_eq!(px[0], Rgba::CLEAR);
        assert!(art.icon("pair", (32, 32)).is_ok());
        assert_eq!(art.scene("box m").unwrap().size(), SCENE_SIZE);
    }

    #[test]
    fn mistakes_name_the_shape_and_line() {
        let art = Art::parse(ART).unwrap();
        for (spec, want) in [
            ("nothing", "unknown shape `nothing`"),
            ("box", "shape `box` line 1: `$1` has no value"),
            ("bad", "unknown material `nope`"),
            ("loop", "nested too deeply"),
        ] {
            let e = art.icon(spec, (32, 32)).err().unwrap();
            assert!(e.contains(want), "{spec}: {e}");
        }
    }
}
