//! Software drawing: rectangles, text and scaled images.

use crate::bitmap::Bitmap;
use crate::icon::{self, Icon};
use ab_glyph::{Font, FontVec, GlyphId, PxScale, ScaleFont, VariableFont};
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

/// A heavier weight of the first font found, for titles.
#[cfg(not(target_os = "android"))]
fn installed_bold(families: &[&str]) -> Option<FontVec> {
    use fontdb::{Database, Family, Query, Weight};
    let mut db = Database::new();
    db.load_system_fonts();
    let families: Vec<Family> = families.iter().map(|n| Family::Name(n)).chain([Family::SansSerif]).collect();
    let id = families.iter().find_map(|f| {
        let id = db.query(&Query { families: &[*f], weight: Weight::SEMIBOLD, ..Query::default() })?;
        // The nearest match may be the normal weight.
        (db.face(id)?.weight.0 >= 500).then_some(id)
    })?;
    db.with_face_data(id, |d, i| FontVec::try_from_vec_and_index(d.to_vec(), i).ok()).flatten()
}

/// Index of the bold font in glyph caches.
const BOLD: usize = usize::MAX;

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
    heavy: Option<FontVec>,
    /// Whether text is drawn and measured in the heavier weight.
    pub bold: bool,
    tried_fallback: bool,
    lookup: HashMap<(char, bool), (usize, GlyphId)>,
    glyphs: HashMap<(usize, GlyphId, u32), Glyph>,
    icons: HashMap<(Icon, u32), Vec<u8>>,
}

impl Fonts {
    pub fn load() -> Fonts {
        let mut f = Fonts::default();
        let files = ["Roboto-Regular.ttf", "RobotoStatic-Regular.ttf", "DroidSans.ttf", "segoeui.ttf", "arial.ttf"];
        f.fonts.extend(font_files(&files).into_iter().next());
        #[cfg(not(target_os = "android"))]
        if f.fonts.is_empty() {
            let names = ["Inter", "Roboto", "Noto Sans", "Ubuntu", "Cantarell", "DejaVu Sans", "Liberation Sans", "Helvetica Neue", "Arial"];
            f.fonts.extend(installed_fonts(&names, true).into_iter().next());
        }
        // Variable fonts, as on newer Androids, have every weight in one file.
        let variable = f.fonts.first().and_then(|r| FontVec::try_from_vec(r.as_slice().to_vec()).ok());
        f.heavy = variable.and_then(|mut v| v.set_variation(b"wght", 600.0).then_some(v));
        if f.heavy.is_none() {
            let heavy = ["Roboto-Medium.ttf", "seguisb.ttf", "segoeuib.ttf", "arialbd.ttf"];
            f.heavy = font_files(&heavy).into_iter().next();
        }
        #[cfg(not(target_os = "android"))]
        if f.heavy.is_none() {
            let names = ["Inter", "Roboto", "Noto Sans", "Ubuntu", "Cantarell", "DejaVu Sans", "Liberation Sans", "Helvetica Neue", "Arial"];
            f.heavy = installed_bold(&names);
        }
        f
    }

    fn face(&self, i: usize) -> Option<&FontVec> {
        if i == BOLD { self.heavy.as_ref() } else { self.fonts.get(i) }
    }

    fn load_fallbacks(&mut self) {
        let files = ["NotoSansCJK-Regular.ttc", "YuGothM.ttc", "msgothic.ttc", "msyh.ttc", "malgun.ttf", "seguisym.ttf"];
        let found = font_files(&files);
        #[cfg(not(target_os = "android"))]
        let found = if found.is_empty() {
            let names = [
                "Noto Sans CJK JP", "Noto Sans JP", "Source Han Sans JP", "IPAGothic", "Noto Sans CJK SC",
                "WenQuanYi Micro Hei", "Droid Sans Fallback", "Hiragino Sans", "PingFang SC", "Apple SD Gothic Neo", "Noto Sans CJK KR", "DejaVu Sans",
            ];
            installed_fonts(&names, false)
        } else {
            found
        };
        self.fonts.extend(found);
    }

    fn find(&mut self, c: char) -> (usize, GlyphId) {
        if let Some(hit) = self.lookup.get(&(c, self.bold)) {
            return *hit;
        }
        if let Some(id) = self.heavy.as_ref().filter(|_| self.bold).map(|h| h.glyph_id(c)).filter(|id| id.0 != 0) {
            self.lookup.insert((c, true), (BOLD, id));
            return (BOLD, id);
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
        self.lookup.insert((c, self.bold), hit);
        hit
    }

    /// ab_glyph scales by line height; text sizes here are per em.
    fn scale(font: &FontVec, size: f32) -> PxScale {
        let em = font.units_per_em().unwrap_or(1000.0);
        PxScale::from(size * font.height_unscaled() / em)
    }

    fn advance(&mut self, c: char, size: f32) -> f32 {
        let (i, id) = self.find(c);
        let Some(font) = self.face(i) else { return size * 0.5 };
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
        let font = if i == BOLD { self.heavy.as_ref() } else { self.fonts.get(i) }.expect("found fonts exist");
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

impl Fonts {
    fn icon(&mut self, icon: Icon, size: u32) -> &[u8] {
        if self.icons.len() > 300 {
            self.icons.clear();
        }
        self.icons.entry((icon, size)).or_insert_with(|| icon::render(icon, size as usize))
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

    /// Draws an icon centred on a point.
    pub fn icon(&mut self, icon: Icon, cx: f32, cy: f32, size: f32, c: u32) {
        let n = size.round().max(1.0) as u32;
        let (x0, y0) = ((cx - n as f32 / 2.0).round() as i32, (cy - n as f32 / 2.0).round() as i32);
        let cover = self.fonts.icon(icon, n).to_vec();
        for (i, &v) in cover.iter().enumerate() {
            if v > 0 {
                let (x, y) = (x0 + (i % n as usize) as i32, y0 + (i / n as usize) as i32);
                self.blend(x, y, c, v as u32 + (v >> 7) as u32);
            }
        }
    }

    /// Fills with a colour whose opacity changes from top to bottom.
    pub fn gradient(&mut self, r: Rect, c: u32, from: f32, to: f32) {
        let (_, y0, _, y1) = self.clip(r);
        for y in y0..y1 {
            let f = (y as f32 + 0.5 - r.y) / r.h.max(1.0);
            self.shade(Rect { y: y as f32, h: 1.0, ..r }, c, from + (to - from) * f.clamp(0.0, 1.0));
        }
    }

    pub fn circle(&mut self, cx: f32, cy: f32, radius: f32, c: u32) {
        self.round_rect(Rect::new(cx - radius, cy - radius, radius * 2.0, radius * 2.0), radius, c);
    }

    /// A ring of the given thickness; `part` of it, clockwise from the top.
    pub fn ring(&mut self, cx: f32, cy: f32, radius: f32, width: f32, c: u32, part: f32) {
        let outer = radius + 1.0;
        let (x0, y0) = ((cx - outer).floor() as i32, (cy - outer).floor() as i32);
        let (x1, y1) = ((cx + outer).ceil() as i32, (cy + outer).ceil() as i32);
        let inner = radius - width;
        for y in y0..y1 {
            for x in x0..x1 {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let d = dx.hypot(dy);
                let f = (radius + 0.5 - d).min(d - inner + 0.5).clamp(0.0, 1.0);
                if f <= 0.0 {
                    continue;
                }
                let angle = (dx.atan2(-dy) / std::f32::consts::TAU).rem_euclid(1.0);
                if angle <= part {
                    self.blend(x, y, c, (f * 256.0) as u32);
                }
            }
        }
    }

    /// Draws `b` into `r` with rounded corners over whatever is below.
    pub fn rounded_image(&mut self, b: &Bitmap, r: Rect, radius: f32) {
        let n = radius.ceil() as i32;
        let (x0, y0) = (r.x.round() as i32, r.y.round() as i32);
        let (x1, y1) = ((r.x + r.w).round() as i32 - 1, (r.y + r.h).round() as i32 - 1);
        let mut below = Vec::new();
        for j in 0..n {
            for i in 0..n {
                let (dx, dy) = (radius - i as f32 - 0.5, radius - j as f32 - 0.5);
                let f = ((dx * dx + dy * dy).sqrt() - radius + 0.5).clamp(0.0, 1.0);
                if f > 0.0 {
                    for (x, y) in [(x0 + i, y0 + j), (x1 - i, y0 + j), (x0 + i, y1 - j), (x1 - i, y1 - j)] {
                        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
                            below.push((x, y, self.px[y as usize * self.w + x as usize], f));
                        }
                    }
                }
            }
        }
        self.image(b, r);
        for (x, y, c, f) in below {
            self.blend(x, y, c, (f * 256.0) as u32);
        }
    }

    /// Text in the heavier weight.
    pub fn strong(&mut self, s: &str, size: f32, x: f32, baseline: f32, c: u32) {
        self.fonts.bold = true;
        self.text(s, size, x, baseline, c);
        self.fonts.bold = false;
    }

    pub fn text(&mut self, s: &str, size: f32, x: f32, baseline: f32, c: u32) {
        let mut pen = x;
        for ch in s.chars() {
            let (i, id) = self.fonts.find(ch);
            if self.fonts.face(i).is_none() {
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

/// A colour written as 0xRRGGBB.
pub const fn hex(v: u32) -> u32 {
    0xff00_0000 | (v >> 16 & 255) | (v & 0xff00) | (v & 255) << 16
}

// Mihon's default dark theme (Material 3).
pub const BG: u32 = hex(0x1b1b1f);
/// Surface containers: navigation, cards, then fields and keys.
pub const BAR: u32 = hex(0x211f26);
pub const CARD: u32 = hex(0x292730);
pub const HIGH: u32 = hex(0x302e38);
pub const TEXT: u32 = hex(0xe3e2e6);
pub const DIM: u32 = hex(0xc5c6d0);
pub const FAINT: u32 = hex(0x8f9099);
/// Read chapters: the text colour at 38 %.
pub const READ: u32 = hex(0x66666b);
pub const LINE: u32 = hex(0x44464f);
pub const PRIMARY: u32 = hex(0xb0c6ff);
pub const ON_PRIMARY: u32 = hex(0x002d6e);
pub const PRIMARY_BOX: u32 = hex(0x00429b);
pub const ON_PRIMARY_BOX: u32 = hex(0xd9e2ff);
pub const TERTIARY: u32 = hex(0x7adc77);
pub const ON_TERTIARY: u32 = hex(0x003909);
pub const ERROR: u32 = hex(0xffb4ab);
pub const BLACK: u32 = 0xff00_0000;
pub const WHITE: u32 = 0xffff_ffff;
pub const SHADOW: u32 = hex(0x121215);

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
        assert_eq!(hex(0x102030), crate::bitmap::rgb(0x10, 0x20, 0x30));
    }
}
