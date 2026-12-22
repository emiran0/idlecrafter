//! A small RGBA canvas (32×32 for icons, any size for scenes) with a few primitives.
// Geometry code: x/y/r/h/s/l are the conventional names.
#![allow(clippy::many_single_char_names, clippy::similar_names)]

pub const SIZE: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    pub const CLEAR: Self = Self([0, 0, 0, 0]);
}

/// HSL (h in degrees, s and l in 0..1) to opaque RGBA.
pub fn hsl(h: f64, s: f64, l: f64) -> Rgba {
    let h = h.rem_euclid(360.0) / 360.0;
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let ch = |t: f64| {
        let t = t.rem_euclid(1.0);
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped to 0..=255
        let byte = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        byte
    };
    Rgba([ch(h + 1.0 / 3.0), ch(h), ch(h - 1.0 / 3.0), 255])
}

/// Three shading steps (DESIGN_UI §3): light, base, shadow, plus the outline colour.
#[derive(Debug, Clone, Copy)]
pub struct Ramp {
    pub light: Rgba,
    pub base: Rgba,
    pub dark: Rgba,
    pub outline: Rgba,
}

impl Ramp {
    pub fn new(h: f64, s: f64, l: f64) -> Self {
        Self {
            light: hsl(h - 8.0, s, (l + 0.18).min(0.92)),
            base: hsl(h, s, l),
            dark: hsl(h + 8.0, s, (l - 0.16).max(0.08)),
            outline: hsl(h + 10.0, (s * 0.8).min(0.6), (l * 0.25).max(0.06)),
        }
    }
}

/// A filled region: a membership test over pixel centres.
pub enum Prim {
    Ellipse {
        cx: f64,
        cy: f64,
        rx: f64,
        ry: f64,
    },
    Rect {
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
    },
    Poly(Vec<(f64, f64)>),
    /// Thick line segment.
    Line {
        a: (f64, f64),
        b: (f64, f64),
        r: f64,
    },
}

impl Prim {
    fn contains(&self, x: f64, y: f64) -> bool {
        match self {
            Prim::Ellipse { cx, cy, rx, ry } => {
                let (dx, dy) = ((x - cx) / rx, (y - cy) / ry);
                dx * dx + dy * dy <= 1.0
            }
            Prim::Rect { x0, y0, x1, y1 } => x >= *x0 && x < *x1 && y >= *y0 && y < *y1,
            Prim::Poly(pts) => {
                let mut inside = false;
                let mut j = pts.len() - 1;
                for i in 0..pts.len() {
                    let ((xi, yi), (xj, yj)) = (pts[i], pts[j]);
                    if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
                        inside = !inside;
                    }
                    j = i;
                }
                inside
            }
            Prim::Line { a, b, r } => {
                let (vx, vy) = (b.0 - a.0, b.1 - a.1);
                let len2 = vx * vx + vy * vy;
                let t = (((x - a.0) * vx + (y - a.1) * vy) / len2).clamp(0.0, 1.0);
                let (px, py) = (a.0 + t * vx - x, a.1 + t * vy - y);
                px * px + py * py <= r * r
            }
        }
    }

    fn bbox(&self) -> (f64, f64, f64, f64) {
        match self {
            Prim::Ellipse { cx, cy, rx, ry } => (cx - rx, cy - ry, cx + rx, cy + ry),
            Prim::Rect { x0, y0, x1, y1 } => (*x0, *y0, *x1, *y1),
            Prim::Poly(pts) => pts.iter().fold(
                (f64::MAX, f64::MAX, f64::MIN, f64::MIN),
                |(a, b, c, d), (x, y)| (a.min(*x), b.min(*y), c.max(*x), d.max(*y)),
            ),
            Prim::Line { a, b, r } => (
                a.0.min(b.0) - r,
                a.1.min(b.1) - r,
                a.0.max(b.0) + r,
                a.1.max(b.1) + r,
            ),
        }
    }
}

#[derive(Clone)]
pub struct Canvas {
    w: usize,
    h: usize,
    px: Vec<Rgba>,
    /// Outline colour per filled pixel, used when the outline pass runs.
    edge: Vec<Option<Rgba>>,
}

impl Default for Canvas {
    fn default() -> Self {
        Self::new(SIZE, SIZE)
    }
}

/// The centre of pixel `i`.
#[allow(clippy::cast_precision_loss)] // canvases are tiny
fn mid(i: usize) -> f64 {
    i as f64 + 0.5
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            px: vec![Rgba::CLEAR; w * h],
            edge: vec![None; w * h],
        }
    }

    pub fn size(&self) -> (usize, usize) {
        (self.w, self.h)
    }

    /// Indices of the pixels whose centre is inside `prim`, with that centre.
    fn inside(&self, prim: &Prim) -> Vec<(usize, f64, f64)> {
        let mut out = Vec::new();
        for y in 0..self.h {
            for x in 0..self.w {
                if prim.contains(mid(x), mid(y)) {
                    out.push((y * self.w + x, mid(x), mid(y)));
                }
            }
        }
        out
    }

    /// Fills `prim`, shaded with light from the top-left in three steps.
    pub fn fill(&mut self, prim: &Prim, ramp: &Ramp) {
        let (x0, y0, x1, y1) = prim.bbox();
        let (w, h) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
        for (i, fx, fy) in self.inside(prim) {
            let t = (fx - x0) / w + (fy - y0) / h; // 0 (top-left) .. 2 (bottom-right)
            self.px[i] = if t < 0.65 {
                ramp.light
            } else if t < 1.35 {
                ramp.base
            } else {
                ramp.dark
            };
            self.edge[i] = Some(ramp.outline);
        }
    }

    /// Fills `prim` with one flat colour (eyes, sparkles, fire).
    pub fn flat(&mut self, prim: &Prim, color: Rgba) {
        for (i, _, _) in self.inside(prim) {
            self.px[i] = color;
            self.edge[i].get_or_insert(Rgba([20, 20, 24, 255]));
        }
    }

    /// Scatters single pixels over `pct` % of `prim`, in a fixed pattern.
    pub fn speckle(&mut self, prim: &Prim, color: Rgba, pct: u64) {
        for (i, _, _) in self.inside(prim) {
            let mut h = (i as u64).wrapping_add(0x9e37_79b9_7f4a_7c15);
            h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            if (h ^ (h >> 31)) % 100 < pct {
                self.px[i] = color;
            }
        }
    }

    /// Cuts `prim` out of what is already drawn.
    pub fn clear(&mut self, prim: &Prim) {
        for (i, _, _) in self.inside(prim) {
            self.px[i] = Rgba::CLEAR;
            self.edge[i] = None;
        }
    }

    pub fn set(&mut self, x: usize, y: usize, color: Rgba) {
        if x < self.w && y < self.h {
            self.px[y * self.w + x] = color;
        }
    }

    /// Copies `other`'s opaque pixels here, moved by (`dx`, `dy`), mirrored when `flip`.
    pub fn blit(&mut self, other: &Canvas, dx: isize, dy: isize, flip: bool) {
        for y in 0..other.h {
            for x in 0..other.w {
                let sx = if flip { other.w - 1 - x } else { x };
                let i = y * other.w + sx;
                let (Some(tx), Some(ty)) = (x.checked_add_signed(dx), y.checked_add_signed(dy))
                else {
                    continue;
                };
                if other.px[i] == Rgba::CLEAR || tx >= self.w || ty >= self.h {
                    continue;
                }
                let t = ty * self.w + tx;
                self.px[t] = other.px[i];
                self.edge[t] = other.edge[i];
            }
        }
    }

    /// 1 px dark outline around every filled region (DESIGN_UI §3).
    pub fn outline(&mut self) {
        let mut out = self.px.clone();
        for y in 0..self.h {
            for x in 0..self.w {
                if self.px[y * self.w + x] != Rgba::CLEAR {
                    continue;
                }
                for (dx, dy) in [(0, -1), (0, 1), (-1, 0), (1, 0)] {
                    let (nx, ny) = (x.checked_add_signed(dx), y.checked_add_signed(dy));
                    if let (Some(nx), Some(ny)) = (nx, ny)
                        && nx < self.w
                        && ny < self.h
                        && let Some(c) = self.edge[ny * self.w + nx]
                    {
                        out[y * self.w + x] = c;
                        break;
                    }
                }
            }
        }
        self.px = out;
    }

    pub fn rgba_bytes(&self) -> Vec<u8> {
        self.px.iter().flat_map(|p| p.0).collect()
    }

    pub fn pixels(&self) -> impl Iterator<Item = Rgba> + '_ {
        self.px.iter().copied()
    }
}
