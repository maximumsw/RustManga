//! Software drawing: rectangles, text and scaled images.

use crate::bitmap::{rgb, Bitmap};
use ab_glyph::{Font, FontVec, GlyphId, PxScale, ScaleFont};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    pub fn inset(&self, d: f32) -> Rect {
        Rect::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d)
    }
}

/// Loads those of the named files that exist in the system font folder.
fn font_files(names: &[&str]) -> Vec<FontVec> {
    let dir = match std::env::var_os("WINDIR") {
        Some(w) if cfg!(windows) => std::path::PathBuf::from(w).join("Fonts"),
        _ => "/system/fonts".into(),
    };
    let load = |n: &&str| FontVec::try_from_vec_and_index(std::fs::read(dir.join(n)).ok()?, 0).ok();
    names.iter().filter_map(load).collect()
}

/// Finds installed fonts by family name, for systems without fixed paths.
#[cfg(not(target_os = "android"))]
fn installed_fonts(families: &[&str], or_default: bool) -> Vec<FontVec> {
    use fontdb::{Database, Family, Query};
    let mut db = Database::new();
    db.load_system_fonts();
    let query = |f| db.query(&Query { families: &[f], ..Query::default() });
    let mut ids: Vec<_> = families.iter().filter_map(|n| query(Family::Name(n))).collect();
    if or_default {
        ids.extend(query(Family::SansSerif));
        ids.extend(db.faces().map(|f| f.id).next());
    }
    let load = |id| db.with_face_data(id, |d, i| FontVec::try_from_vec_and_index(d.to_vec(), i).ok()).flatten();
    ids.into_iter().filter_map(load).take(if or_default { 1 } else { 4 }).collect()
}

struct Glyph {
    x: i32,
    y: i32,
    w: usize,
    cover: Vec<u8>,
}

/// The system's interface font, plus fallbacks (mainly for CJK titles) that
/// are only loaded when a character is missing from it.
#[derive(Default)]
pub struct Fonts {
    fonts: Vec<FontVec>,
    tried_fallback: bool,
    lookup: HashMap<char, (usize, GlyphId)>,
    glyphs: HashMap<(usize, GlyphId, u32), Glyph>,
}

impl Fonts {
    pub fn load() -> Fonts {
        let mut f = Fonts::default();
        let files = ["Roboto-Regular.ttf", "RobotoStatic-Regular.ttf", "DroidSans.ttf", "segoeui.ttf", "arial.ttf"];
        f.fonts.extend(font_files(&files).into_iter().next());
        #[cfg(not(target_os = "android"))]
        if f.fonts.is_empty() {
            let names = ["Inter", "Roboto", "Noto Sans", "Ubuntu", "Cantarell", "DejaVu Sans", "Liberation Sans", "Arial"];
            f.fonts.extend(installed_fonts(&names, true).into_iter().next());
        }
        f
    }

    fn load_fallbacks(&mut self) {
        let files = ["NotoSansCJK-Regular.ttc", "YuGothM.ttc", "msgothic.ttc", "msyh.ttc", "malgun.ttf", "seguisym.ttf"];
        let found = font_files(&files);
        #[cfg(not(target_os = "android"))]
        let found = if found.is_empty() {
            let names = [
                "Noto Sans CJK JP", "Noto Sans JP", "Source Han Sans JP", "IPAGothic", "Noto Sans CJK SC",
                "WenQuanYi Micro Hei", "Droid Sans Fallback", "Hiragino Sans", "Noto Sans CJK KR", "DejaVu Sans",
            ];
            installed_fonts(&names, false)
        } else {
            found
        };
        self.fonts.extend(found);
    }

    fn find(&mut self, c: char) -> (usize, GlyphId) {
        if let Some(hit) = self.lookup.get(&c) {
            return *hit;
        }
        let search = |fonts: &[FontVec]| {
            fonts.iter().map(|f| f.glyph_id(c)).enumerate().find(|(_, id)| id.0 != 0)
        };
        let mut hit = search(&self.fonts);
        if hit.is_none() && !self.tried_fallback && c as u32 >= 0x250 {
            self.tried_fallback = true;
            self.load_fallbacks();
            hit = search(&self.fonts);
        }
        let hit = hit.unwrap_or((0, GlyphId(0)));
        self.lookup.insert(c, hit);
        hit
    }

    /// ab_glyph scales by line height; text sizes here are per em.
    fn scale(font: &FontVec, size: f32) -> PxScale {
        let em = font.units_per_em().unwrap_or(1000.0);
        PxScale::from(size * font.height_unscaled() / em)
    }

    fn advance(&mut self, c: char, size: f32) -> f32 {
        let (i, id) = self.find(c);
        let Some(font) = self.fonts.get(i) else { return size * 0.5 };
        font.as_scaled(Self::scale(font, size)).h_advance(id)
    }

    pub fn width(&mut self, s: &str, size: f32) -> f32 {
        s.chars().map(|c| self.advance(c, size)).sum()
    }

    /// Cuts `s` with an ellipsis so that it fits `max`.
    pub fn fit(&mut self, s: &str, size: f32, max: f32) -> String {
        if self.width(s, size) <= max {
            return s.to_string();
        }
        let mut used = self.advance('…', size);
        let mut out = String::new();
        for c in s.chars() {
            used += self.advance(c, size);
            if used > max {
                break;
            }
            out.push(c);
        }
        out.trim_end().to_string() + "…"
    }

    /// Breaks `s` into at most `lines` lines, at spaces where possible.
    pub fn wrap(&mut self, s: &str, size: f32, max: f32, lines: usize) -> Vec<String> {
        let mut out = Vec::new();
        let mut rest = s.trim();
        while !rest.is_empty() && out.len() + 1 < lines && self.width(rest, size) > max {
            let (mut used, mut end, mut space) = (0.0, 0, None);
            for (i, c) in rest.char_indices() {
                used += self.advance(c, size);
                if used > max && i > 0 {
                    break;
                }
                if c == ' ' && i > 0 {
                    space = Some(i);
                }
                end = i + c.len_utf8();
            }
            let cut = space.unwrap_or(end);
            out.push(rest[..cut].trim_end().to_string());
            rest = rest[cut..].trim_start();
        }
        if !rest.is_empty() {
            out.push(self.fit(rest, size, max));
        }
        out
    }

    fn glyph(&mut self, i: usize, id: GlyphId, size: f32) -> &Glyph {
        if self.glyphs.len() > 4000 {
            self.glyphs.clear();
        }
        let font = &self.fonts[i];
        self.glyphs.entry((i, id, (size * 4.0) as u32)).or_insert_with(|| {
            let outline = font.outline_glyph(id.with_scale(Self::scale(font, size)));
            let Some(o) = outline else { return Glyph { x: 0, y: 0, w: 0, cover: Vec::new() } };
            let b = o.px_bounds();
            let (w, h) = (b.width().ceil() as usize, b.height().ceil() as usize);
            let mut cover = vec![0; w * h];
            o.draw(|x, y, c| {
                if let Some(v) = cover.get_mut(y as usize * w + x as usize) {
                    *v = (c.clamp(0.0, 1.0) * 255.0) as u8;
                }
            });
            Glyph { x: b.min.x as i32, y: b.min.y as i32, w, cover }
        })
    }
}

pub struct Painter<'a> {
    pub px: &'a mut [u32],
    pub w: usize,
    pub h: usize,
    pub fonts: &'a mut Fonts,
}

/// `f` of 256 parts `b` over `a`, for all channels at once.
fn mix(a: u32, b: u32, f: u32) -> u32 {
    const M: u32 = 0x00ff_00ff;
    let low = ((a & M) * (256 - f) + (b & M) * f) >> 8 & M;
    let high = ((a >> 8 & M) * (256 - f) + (b >> 8 & M) * f) & !M;
    low | high | 0xff00_0000
}

impl Painter<'_> {
    fn blend(&mut self, x: i32, y: i32, c: u32, f: u32) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            let p = &mut self.px[y as usize * self.w + x as usize];
            *p = mix(*p, c, f);
        }
    }

    /// Whole pixels of `r` inside the canvas: x0, y0, x1, y1.
    fn clip(&self, r: Rect) -> (usize, usize, usize, usize) {
        let c = |v: f32, max: usize| v.round().clamp(0.0, max as f32) as usize;
        (c(r.x, self.w), c(r.y, self.h), c(r.x + r.w, self.w), c(r.y + r.h, self.h))
    }

    pub fn fill(&mut self, r: Rect, c: u32) {
        self.shade(r, c, 1.0);
    }

    /// Fills with a translucent colour.
    pub fn shade(&mut self, r: Rect, c: u32, alpha: f32) {
        let (x0, y0, x1, y1) = self.clip(r);
        let f = (alpha * 256.0) as u32;
        if x0 >= x1 {
            return;
        }
        for y in y0..y1 {
            let row = &mut self.px[y * self.w..][x0..x1];
            if f >= 256 {
                row.fill(c);
            } else {
                row.iter_mut().for_each(|p| *p = mix(*p, c, f));
            }
        }
    }

    pub fn round_rect(&mut self, r: Rect, radius: f32, c: u32) {
        let radius = radius.min(r.w / 2.0).min(r.h / 2.0);
        self.fill(Rect::new(r.x, r.y + radius, r.w, r.h - 2.0 * radius), c);
        for i in 0..radius.ceil() as i32 {
            let dy = radius - i as f32 - 0.5;
            let dx = radius - (radius * radius - dy * dy).max(0.0).sqrt();
            let edge = dx.ceil();
            for y in [r.y.round() as i32 + i, (r.y + r.h).round() as i32 - 1 - i] {
                self.fill(Rect::new(r.x + edge, y as f32, r.w - 2.0 * edge, 1.0), c);
                let f = ((edge - dx) * 256.0) as u32;
                self.blend((r.x + edge).round() as i32 - 1, y, c, f);
                self.blend((r.x + r.w - edge).round() as i32, y, c, f);
            }
        }
    }

    /// Paints the corners of `r` with the background to make it look rounded.
    pub fn round_corners(&mut self, r: Rect, radius: f32, bg: u32) {
        for i in 0..radius as i32 {
            for j in 0..radius as i32 {
                let (dx, dy) = (radius - i as f32 - 0.5, radius - j as f32 - 0.5);
                let f = ((dx * dx + dy * dy).sqrt() - radius + 0.5).clamp(0.0, 1.0);
                if f > 0.0 {
                    let (x0, y0) = (r.x.round() as i32, r.y.round() as i32);
                    let (x1, y1) = ((r.x + r.w).round() as i32 - 1, (r.y + r.h).round() as i32 - 1);
                    for (x, y) in [(x0 + i, y0 + j), (x1 - i, y0 + j), (x0 + i, y1 - j), (x1 - i, y1 - j)] {
                        self.blend(x, y, bg, (f * 256.0) as u32);
                    }
                }
            }
        }
    }

    pub fn text(&mut self, s: &str, size: f32, x: f32, baseline: f32, c: u32) {
        let mut pen = x;
        for ch in s.chars() {
            let (i, id) = self.fonts.find(ch);
            if i >= self.fonts.fonts.len() {
                return;
            }
            let g = self.fonts.glyph(i, id, size);
            let (gx, gy) = (pen.round() as i32 + g.x, baseline.round() as i32 + g.y);
            for (n, &v) in g.cover.iter().enumerate() {
                let (px, py) = (gx + (n % g.w) as i32, gy + (n / g.w) as i32);
                if v > 0 && px >= 0 && py >= 0 && (px as usize) < self.w && (py as usize) < self.h {
                    let p = &mut self.px[py as usize * self.w + px as usize];
                    *p = mix(*p, c, v as u32 + (v >> 7) as u32);
                }
            }
            pen += self.fonts.advance(ch, size);
        }
    }

    pub fn centered(&mut self, s: &str, size: f32, r: Rect, c: u32) {
        let s = self.fonts.fit(s, size, r.w);
        let x = r.x + (r.w - self.fonts.width(&s, size)) / 2.0;
        self.text(&s, size, x, r.y + r.h / 2.0 + size * 0.35, c);
    }

    /// Draws `b` scaled into `r`, with bilinear filtering.
    pub fn image(&mut self, b: &Bitmap, r: Rect) {
        let (x0, y0, x1, y1) = self.clip(r);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let w = self.w;
        let rows = &mut self.px[y0 * w..y1 * w];
        let (left, top) = (r.x.round(), r.y.round());
        if (r.w - b.w as f32).abs() < 1.5 && (r.h - b.h as f32).abs() < 1.5 {
            // Same size: plain copy. Edges repeat if rounding differs by one.
            let sx = (x0 as f32 - left) as usize;
            for (i, row) in rows.chunks_exact_mut(w).enumerate() {
                let sy = (((y0 + i) as f32 - top) as usize).min(b.h - 1);
                let src = &b.px[sy * b.w..][sx.min(b.w - 1)..b.w];
                let n = src.len().min(x1 - x0);
                row[x0..x0 + n].copy_from_slice(&src[..n]);
                row[x0 + n..x1].fill(src[n - 1]);
            }
            return;
        }
        let sample = |p: usize, start: f32, len: f32, src: usize| {
            let v = ((p as f32 + 0.5 - start) * src as f32 / len - 0.5).clamp(0.0, (src - 1) as f32);
            let i = v as usize;
            (i, (i + 1).min(src - 1), ((v - i as f32) * 256.0) as u32)
        };
        let xs: Vec<_> = (x0..x1).map(|x| sample(x, r.x, r.w, b.w)).collect();
        let draw = |first: usize, rows: &mut [u32]| {
            for (i, row) in rows.chunks_exact_mut(w).enumerate() {
                let (ya, yb, fy) = sample(first + i, r.y, r.h, b.h);
                let (ra, rb) = (&b.px[ya * b.w..][..b.w], &b.px[yb * b.w..][..b.w]);
                for (out, &(xa, xb, fx)) in row[x0..x1].iter_mut().zip(&xs) {
                    *out = mix(mix(ra[xa], ra[xb], fx), mix(rb[xa], rb[xb], fx), fy);
                }
            }
        };
        let count = y1 - y0;
        if count * (x1 - x0) < 200_000 {
            draw(y0, rows);
            return;
        }
        let part = count.div_ceil(4);
        std::thread::scope(|s| {
            for (i, chunk) in rows.chunks_mut(part * w).enumerate() {
                let draw = &draw;
                s.spawn(move || draw(y0 + i * part, chunk));
            }
        });
    }
}

pub const BG: u32 = 0xff15_1211;
pub const BAR: u32 = 0xff24_1f1e;
pub const CARD: u32 = 0xff32_2c2a;
pub const TEXT: u32 = 0xffec_e6e6;
pub const DIM: u32 = 0xffa0_9898;
pub const FAINT: u32 = 0xff6a_6464;
pub const BLACK: u32 = 0xff00_0000;

pub fn accent() -> u32 {
    rgb(120, 168, 255)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_clip_at_every_edge() {
        let mut fonts = Fonts::default();
        let b = Bitmap { w: 10, h: 10, px: vec![TEXT; 100] };
        for (w, h) in [(1.0, 1.0), (10.0, 10.0), (11.0, 9.0), (37.0, 52.0), (900.0, 900.0)] {
            for x in [-950.0, -12.4, -9.5, -0.5, 0.0, 0.5, 14.6, 19.5, 25.0] {
                let mut px = vec![BG; 400];
                let mut p = Painter { px: &mut px, w: 20, h: 20, fonts: &mut fonts };
                p.image(&b, Rect::new(x, x, w, h));
                p.round_rect(Rect::new(x, x, w, h), 6.0, TEXT);
                p.round_corners(Rect::new(x, x, w, h), 6.0, BG);
            }
        }
        let mut px = vec![BG; 400];
        let mut p = Painter { px: &mut px, w: 20, h: 20, fonts: &mut fonts };
        p.image(&b, Rect::new(5.0, 5.0, 10.0, 10.0));
        assert_eq!((px[5 * 20 + 5], px[14 * 20 + 14], px[4 * 20 + 5], px[15 * 20]), (TEXT, TEXT, BG, BG));
    }

    #[test]
    fn mixing() {
        assert_eq!(mix(TEXT, BG, 0), TEXT);
        assert_eq!(mix(TEXT, BG, 256), BG);
    }
}
