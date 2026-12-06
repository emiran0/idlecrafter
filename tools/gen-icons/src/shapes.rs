//! Placeholder silhouettes (DESIGN_UI §3). Each shape is a handful of primitives; colour and
//! small details vary with a stable hash of the icon key.
// Geometry code: x/y/r/h/s/l are the conventional names.
#![allow(clippy::many_single_char_names, clippy::similar_names)]

use crate::canvas::{Canvas, Prim, Ramp, Rgba, hsl};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Ore,
    Bar,
    Gem,
    QuestGem,
    Rock,
    Log,
    Tree,
    Seed,
    Crop,
    Fish,
    Meal,
    Potion,
    Fuel,
    Meat,
    Pelt,
    Pouch,
    Pick,
    Axe,
    Rod,
    Rake,
    Drill,
    Hand,
    Station,
    Blade,
    Helm,
    Chest,
    Boot,
    Glove,
    Monster,
    Landscape,
    Emblem,
    Medal,
}

/// FNV-1a: stable across Rust releases (unlike `DefaultHasher`), so icons are reproducible.
pub fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Inputs for one icon.
pub struct Style {
    /// Main hue in degrees (from the category or the key).
    pub hue: f64,
    /// Per-key variation.
    pub seed: u64,
}

impl Style {
    fn bits(&self, shift: u32, n: u64) -> u64 {
        (self.seed >> shift) % n
    }
    #[allow(clippy::cast_precision_loss)] // small values
    fn jitter(&self, shift: u32, range: f64) -> f64 {
        (self.bits(shift, 1000) as f64 / 999.0 - 0.5) * 2.0 * range
    }
    fn primary(&self) -> Ramp {
        Ramp::new(self.hue + self.jitter(0, 12.0), 0.55, 0.5)
    }
}

fn wood() -> Ramp {
    Ramp::new(28.0, 0.45, 0.36)
}
fn stone() -> Ramp {
    Ramp::new(30.0, 0.06, 0.52)
}
fn steel() -> Ramp {
    Ramp::new(210.0, 0.1, 0.66)
}
fn glass() -> Ramp {
    Ramp::new(195.0, 0.25, 0.82)
}

const WHITE: Rgba = Rgba([245, 245, 240, 255]);
const BLACK: Rgba = Rgba([24, 22, 28, 255]);

fn e(cx: f64, cy: f64, rx: f64, ry: f64) -> Prim {
    Prim::Ellipse { cx, cy, rx, ry }
}
fn r(x0: f64, y0: f64, x1: f64, y1: f64) -> Prim {
    Prim::Rect { x0, y0, x1, y1 }
}
fn p(pts: &[(f64, f64)]) -> Prim {
    Prim::Poly(pts.to_vec())
}
fn l(a: (f64, f64), b: (f64, f64), r: f64) -> Prim {
    Prim::Line { a, b, r }
}

#[allow(clippy::too_many_lines)] // one arm per silhouette
pub fn draw(shape: Shape, s: &Style) -> Canvas {
    let mut c = Canvas::default();
    let pr = s.primary();
    let lump = |c: &mut Canvas, ramp: &Ramp| {
        c.fill(
            &p(&[
                (6.0, 20.0),
                (9.0, 10.0),
                (17.0, 6.0),
                (25.0, 10.0),
                (27.0, 21.0),
                (20.0, 27.0),
                (10.0, 26.0),
            ]),
            ramp,
        );
    };
    match shape {
        Shape::Rock => lump(&mut c, &stone()),
        Shape::Ore => {
            lump(&mut c, &stone());
            for i in 0..4u32 {
                let x = 10.0 + 3.0 * f64::from(i) + s.jitter(i * 5, 2.0);
                let y = 12.0 + f64::from(i % 2) * 6.0 + s.jitter(i * 7 + 3, 2.0);
                c.fill(&e(x, y, 2.2, 1.8), &pr);
            }
        }
        Shape::Bar => {
            c.fill(
                &p(&[(4.0, 22.0), (28.0, 22.0), (24.0, 12.0), (8.0, 12.0)]),
                &pr,
            );
            c.fill(&r(4.0, 22.0, 28.0, 25.0), &Ramp::new(s.hue, 0.5, 0.35));
        }
        Shape::Gem | Shape::QuestGem => {
            if shape == Shape::QuestGem {
                let glow = Ramp::new(s.hue + 40.0, 0.7, 0.8);
                for (x, y) in [(16, 2), (5, 9), (27, 9), (4, 20), (28, 20), (16, 29)] {
                    c.set(x, y, glow.light);
                }
            }
            c.fill(
                &p(&[(16.0, 5.0), (25.0, 12.0), (16.0, 27.0), (7.0, 12.0)]),
                &pr,
            );
            c.flat(
                &p(&[(16.0, 7.0), (19.0, 12.0), (16.0, 14.0), (13.0, 12.0)]),
                pr.light,
            );
        }
        Shape::Log => {
            c.fill(&r(4.0, 11.0, 25.0, 22.0), &wood());
            c.fill(&e(25.0, 16.5, 4.0, 5.5), &Ramp::new(35.0, 0.45, 0.62));
            c.flat(&e(25.0, 16.5, 1.5, 2.0), wood().dark);
        }
        Shape::Tree => {
            c.fill(&r(14.0, 18.0, 18.0, 28.0), &wood());
            c.fill(&e(16.0, 13.0, 10.0, 9.0), &Ramp::new(s.hue, 0.5, 0.42));
        }
        Shape::Seed => {
            c.fill(&e(16.0, 19.0, 6.0, 8.0), &Ramp::new(35.0, 0.5, 0.45));
            c.fill(
                &l((16.0, 11.0), (20.0, 5.0), 1.2),
                &Ramp::new(110.0, 0.55, 0.45),
            );
            c.fill(&e(21.0, 6.0, 3.0, 1.8), &Ramp::new(110.0, 0.55, 0.5));
        }
        Shape::Crop => {
            c.fill(
                &l((16.0, 4.0), (16.0, 12.0), 1.0),
                &Ramp::new(110.0, 0.5, 0.4),
            );
            for (x, y) in [
                (11.0, 15.0),
                (21.0, 15.0),
                (16.0, 20.0),
                (10.0, 23.0),
                (22.0, 23.0),
            ] {
                c.fill(&e(x, y, 4.5, 4.5), &pr);
            }
        }
        Shape::Fish => {
            c.fill(&p(&[(4.0, 9.0), (10.0, 16.0), (4.0, 23.0)]), &pr);
            c.fill(&e(17.0, 16.0, 10.0, 6.0), &pr);
            c.flat(&r(22.0, 13.0, 24.0, 15.0), BLACK);
        }
        Shape::Meal => {
            c.fill(&e(16.0, 15.0, 10.0, 5.0), &pr);
            c.fill(
                &p(&[(4.0, 16.0), (28.0, 16.0), (24.0, 26.0), (8.0, 26.0)]),
                &Ramp::new(25.0, 0.25, 0.75),
            );
        }
        Shape::Potion => {
            c.fill(&r(13.0, 5.0, 19.0, 13.0), &glass());
            c.fill(&r(12.0, 3.0, 20.0, 6.0), &wood());
            c.fill(&e(16.0, 20.0, 9.0, 8.0), &pr);
            c.flat(&e(13.0, 17.0, 1.5, 2.0), WHITE);
        }
        Shape::Fuel => {
            c.fill(&r(8.0, 6.0, 24.0, 28.0), &Ramp::new(s.hue, 0.2, 0.25));
            c.fill(&r(8.0, 11.0, 24.0, 13.0), &steel());
            c.fill(&r(8.0, 21.0, 24.0, 23.0), &steel());
        }
        Shape::Meat => {
            c.fill(
                &l((20.0, 20.0), (27.0, 27.0), 2.0),
                &Ramp::new(40.0, 0.2, 0.85),
            );
            c.fill(&e(14.0, 13.0, 9.0, 8.0), &Ramp::new(5.0, 0.6, 0.45));
        }
        Shape::Pelt => {
            c.fill(
                &p(&[
                    (6.0, 8.0),
                    (13.0, 10.0),
                    (19.0, 6.0),
                    (26.0, 10.0),
                    (24.0, 20.0),
                    (27.0, 27.0),
                    (16.0, 24.0),
                    (5.0, 27.0),
                    (8.0, 18.0),
                ]),
                &pr,
            );
        }
        Shape::Pouch => {
            c.fill(&e(16.0, 19.0, 10.0, 9.0), &pr);
            c.fill(
                &p(&[(11.0, 6.0), (21.0, 6.0), (18.0, 11.0), (14.0, 11.0)]),
                &pr,
            );
            c.fill(&r(12.0, 10.0, 20.0, 12.0), &wood());
        }
        Shape::Pick => {
            c.fill(&l((9.0, 26.0), (21.0, 11.0), 1.6), &wood());
            c.fill(
                &p(&[
                    (6.0, 9.0),
                    (15.0, 5.0),
                    (26.0, 9.0),
                    (28.0, 14.0),
                    (24.0, 12.0),
                    (15.0, 9.0),
                    (8.0, 12.0),
                ]),
                &steel(),
            );
        }
        Shape::Axe => {
            c.fill(&l((10.0, 27.0), (20.0, 6.0), 1.6), &wood());
            c.fill(
                &p(&[(18.0, 7.0), (27.0, 5.0), (28.0, 16.0), (21.0, 14.0)]),
                &steel(),
            );
        }
        Shape::Rod => {
            c.fill(&l((6.0, 27.0), (24.0, 5.0), 1.2), &wood());
            c.fill(&e(11.0, 21.0, 2.5, 2.5), &steel());
            c.fill(&l((24.0, 5.0), (26.0, 22.0), 0.5), &glass());
            c.fill(&e(26.0, 23.0, 1.8, 1.8), &pr);
        }
        Shape::Rake => {
            c.fill(&l((16.0, 28.0), (16.0, 10.0), 1.4), &wood());
            c.fill(&r(7.0, 7.0, 25.0, 10.0), &steel());
            for x in [8.0, 12.0, 16.0, 20.0, 24.0] {
                c.fill(&r(x - 0.8, 3.0, x + 0.8, 7.0), &steel());
            }
        }
        Shape::Drill => {
            c.fill(&r(8.0, 5.0, 24.0, 16.0), &pr);
            c.fill(&p(&[(10.0, 16.0), (22.0, 16.0), (16.0, 29.0)]), &steel());
        }
        Shape::Hand => {
            let skin = Ramp::new(25.0, 0.45, 0.62);
            c.fill(&r(9.0, 14.0, 23.0, 27.0), &skin);
            for (i, x) in [10.0, 14.0, 18.0].iter().enumerate() {
                let top = if i == 1 { 5.0 } else { 7.0 };
                c.fill(&r(*x, top, x + 3.0, 15.0), &skin);
            }
            c.fill(&l((22.0, 18.0), (26.0, 12.0), 1.6), &skin);
        }
        Shape::Station => {
            c.fill(&r(19.0, 4.0, 24.0, 12.0), &stone());
            c.fill(&r(5.0, 11.0, 27.0, 28.0), &pr);
            c.flat(&r(11.0, 18.0, 21.0, 26.0), BLACK);
            c.flat(&e(16.0, 24.0, 3.5, 2.5), hsl(25.0, 0.95, 0.55));
        }
        Shape::Blade => {
            c.fill(
                &p(&[
                    (24.0, 4.0),
                    (28.0, 4.0),
                    (28.0, 8.0),
                    (13.0, 22.0),
                    (10.0, 19.0),
                ]),
                &steel(),
            );
            c.fill(&l((8.0, 17.0), (15.0, 24.0), 1.4), &pr);
            c.fill(&l((5.0, 27.0), (11.0, 21.0), 1.5), &wood());
        }
        Shape::Helm => {
            c.fill(&e(16.0, 17.0, 10.0, 10.0), &pr);
            c.clear(&r(5.0, 17.0, 27.0, 29.0));
            c.fill(&r(4.0, 17.0, 28.0, 21.0), &pr);
            c.clear(&r(11.0, 21.0, 21.0, 24.0));
        }
        Shape::Chest => {
            c.fill(
                &p(&[
                    (5.0, 8.0),
                    (11.0, 5.0),
                    (16.0, 8.0),
                    (21.0, 5.0),
                    (27.0, 8.0),
                    (25.0, 15.0),
                    (23.0, 14.0),
                    (23.0, 27.0),
                    (9.0, 27.0),
                    (9.0, 14.0),
                    (7.0, 15.0),
                ]),
                &pr,
            );
        }
        Shape::Boot => {
            c.fill(
                &p(&[
                    (9.0, 4.0),
                    (19.0, 4.0),
                    (19.0, 19.0),
                    (27.0, 21.0),
                    (27.0, 27.0),
                    (9.0, 27.0),
                ]),
                &pr,
            );
        }
        Shape::Glove => {
            c.fill(&r(9.0, 13.0, 23.0, 27.0), &pr);
            c.fill(&r(9.0, 6.0, 21.0, 14.0), &pr);
            c.fill(&l((22.0, 17.0), (26.0, 11.0), 1.8), &pr);
        }
        Shape::Monster => {
            if s.bits(17, 2) == 0 {
                c.fill(
                    &p(&[(8.0, 10.0), (10.0, 3.0), (13.0, 9.0)]),
                    &Ramp::new(40.0, 0.2, 0.8),
                );
                c.fill(
                    &p(&[(19.0, 9.0), (22.0, 3.0), (24.0, 10.0)]),
                    &Ramp::new(40.0, 0.2, 0.8),
                );
            }
            c.fill(&e(16.0, 18.0, 12.0, 10.0), &pr);
            for x in [11.0, 21.0] {
                c.flat(&e(x, 16.0, 2.6, 3.0), WHITE);
                c.flat(&e(x + 0.6, 17.0, 1.1, 1.5), BLACK);
            }
            c.flat(&r(12.0, 22.0, 20.0, 23.0), pr.outline);
        }
        Shape::Landscape => {
            c.fill(&r(3.0, 3.0, 29.0, 29.0), &Ramp::new(205.0, 0.45, 0.72));
            c.fill(
                &p(&[
                    (3.0, 22.0),
                    (12.0, 9.0),
                    (20.0, 19.0),
                    (24.0, 14.0),
                    (29.0, 20.0),
                    (29.0, 29.0),
                    (3.0, 29.0),
                ]),
                &pr,
            );
            c.flat(&e(23.0, 8.0, 2.5, 2.5), hsl(50.0, 0.9, 0.7));
        }
        Shape::Emblem => {
            c.fill(
                &p(&[
                    (5.0, 5.0),
                    (27.0, 5.0),
                    (27.0, 16.0),
                    (16.0, 28.0),
                    (5.0, 16.0),
                ]),
                &pr,
            );
            c.flat(
                &p(&[(16.0, 9.0), (21.0, 15.0), (16.0, 21.0), (11.0, 15.0)]),
                pr.light,
            );
        }
        Shape::Medal => {
            c.fill(
                &p(&[(10.0, 3.0), (15.0, 3.0), (17.0, 14.0), (12.0, 14.0)]),
                &pr,
            );
            c.fill(
                &p(&[(17.0, 3.0), (22.0, 3.0), (20.0, 14.0), (15.0, 14.0)]),
                &Ramp::new(s.hue + 30.0, 0.55, 0.45),
            );
            c.fill(&e(16.0, 21.0, 7.5, 7.5), &Ramp::new(45.0, 0.75, 0.55));
            c.flat(
                &p(&[(16.0, 17.0), (19.0, 21.0), (16.0, 25.0), (13.0, 21.0)]),
                hsl(45.0, 0.9, 0.8),
            );
        }
    }
    c.outline();
    c
}
