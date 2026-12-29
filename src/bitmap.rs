//! Decoded images. Pixels are R | G<<8 | B<<16 | 255<<24, which is the byte
//! order of Android's RGBX window buffers.

use crate::paint::{Fonts, Painter, Rect};

pub struct Bitmap {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

pub fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16 | 0xff00_0000
}

fn decode_avif(bytes: &[u8]) -> Result<Bitmap, String> {
    use avif_decode::{Decoder, Image};
    macro_rules! all {
        ($i:expr, $colour:expr) => {
            Bitmap { w: $i.width(), h: $i.height(), px: $i.pixels().map($colour).collect() }
        };
    }
    let high = |r: u16, g: u16, b: u16| rgb((r >> 8) as u8, (g >> 8) as u8, (b >> 8) as u8);
    let image = Decoder::from_avif(bytes).and_then(|d| d.to_image()).map_err(|e| e.to_string())?;
    Ok(match image {
        Image::Rgb8(i) => all!(i, |p| rgb(p.r, p.g, p.b)),
        Image::Rgba8(i) => all!(i, |p| rgb(p.r, p.g, p.b)),
        Image::Gray8(i) => all!(i, |p| rgb(p.value(), p.value(), p.value())),
        Image::Rgb16(i) => all!(i, |p| high(p.r, p.g, p.b)),
        Image::Rgba16(i) => all!(i, |p| high(p.r, p.g, p.b)),
        Image::Gray16(i) => all!(i, |p| high(p.value(), p.value(), p.value())),
    })
}

impl Bitmap {
    pub fn decode(bytes: &[u8]) -> Result<Bitmap, String> {
        if matches!(image::guess_format(bytes), Ok(image::ImageFormat::Avif)) {
            return decode_avif(bytes);
        }
        let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?.to_rgb8();
        let (w, h) = (img.width() as usize, img.height() as usize);
        if w == 0 || h == 0 {
            return Err("Empty image".into());
        }
        let px = img.as_raw().chunks_exact(3).map(|p| rgb(p[0], p[1], p[2])).collect();
        Ok(Bitmap { w, h, px })
    }

    /// The page without plain white or black margins, if it has any. Specks
    /// of dust or JPEG noise do not count as content.
    pub fn crop_borders(&self) -> Option<Bitmap> {
        let (w, h) = (self.w, self.h);
        if w < 16 || h < 16 {
            return None;
        }
        let light = |p: u32| (p & 255) + (p >> 8 & 255) + (p >> 16 & 255);
        let corners = [self.px[0], self.px[w - 1], self.px[(h - 1) * w], self.px[h * w - 1]];
        // Margins are the colour most corners have, if it is near white or black.
        let white = corners.iter().filter(|p| light(**p) > 3 * 225).count();
        let black = corners.iter().filter(|p| light(**p) < 3 * 30).count();
        let plain: Box<dyn Fn(u32) -> bool> = if white >= 3 {
            Box::new(move |p| light(p) > 3 * 210)
        } else if black >= 3 {
            Box::new(move |p| light(p) < 3 * 45)
        } else {
            return None;
        };
        // A line is margin when nearly all of it is plain.
        let row_plain = |y: usize| self.px[y * w..][..w].iter().filter(|p| !plain(**p)).count() <= w / 200 + 1;
        let col_plain = |x: usize, y0: usize, y1: usize| (y0..y1).filter(|y| !plain(self.px[y * w + x])).count() <= (y1 - y0) / 200 + 1;
        let top = (0..h).find(|y| !row_plain(*y))?;
        let bottom = (top..h).rev().find(|y| !row_plain(*y))? + 1;
        let left = (0..w).find(|x| !col_plain(*x, top, bottom)).unwrap_or(0);
        let right = (left..w).rev().find(|x| !col_plain(*x, top, bottom)).map_or(w, |x| x + 1);
        // Keep a little of the margin, and leave pages that are mostly empty alone.
        let pad = (w.min(h) / 100).max(2);
        let (x0, y0) = (left.saturating_sub(pad), top.saturating_sub(pad));
        let (x1, y1) = ((right + pad).min(w), (bottom + pad).min(h));
        let (nw, nh) = (x1 - x0, y1 - y0);
        if (nw == w && nh == h) || nw < w / 3 || nh < h / 3 {
            return None;
        }
        let mut px = Vec::with_capacity(nw * nh);
        for y in y0..y1 {
            px.extend_from_slice(&self.px[y * w + x0..y * w + x1]);
        }
        Some(Bitmap { w: nw, h: nh, px })
    }

    /// Area-averaged reduction, which keeps screentones free of moiré.
    pub fn shrink(&self, w: usize, h: usize) -> Bitmap {
        let (w, h) = (w.clamp(1, self.w), h.clamp(1, self.h));
        let xs = spans(self.w, w);
        let ys = spans(self.h, h);
        let mut px = Vec::with_capacity(w * h);
        let mut sum = vec![[0f32; 3]; w];
        for (from, weights) in &ys {
            sum.fill([0.0; 3]);
            for (j, wy) in weights.iter().enumerate() {
                let row = &self.px[(from + j) * self.w..][..self.w];
                for (s, (x0, wxs)) in sum.iter_mut().zip(&xs) {
                    for (p, wx) in row[*x0..].iter().zip(wxs) {
                        let k = wx * wy;
                        s[0] += (p & 255) as f32 * k;
                        s[1] += (p >> 8 & 255) as f32 * k;
                        s[2] += (p >> 16 & 255) as f32 * k;
                    }
                }
            }
            px.extend(sum.iter().map(|s| rgb((s[0] + 0.5) as u8, (s[1] + 0.5) as u8, (s[2] + 0.5) as u8)));
        }
        Bitmap { w, h, px }
    }

    /// Smoothly made larger.
    pub fn enlarge(&self, w: usize, h: usize) -> Bitmap {
        let mut px = vec![0; w * h];
        let mut p = Painter { px: &mut px, w, h, fonts: &mut Fonts::default() };
        p.image(self, Rect::new(0.0, 0.0, w as f32, h as f32));
        Bitmap { w, h, px }
    }

    /// Box blur, run twice for something close to a Gaussian.
    pub fn blur(&self, radius: usize) -> Bitmap {
        let mut b = Bitmap { w: self.w, h: self.h, px: self.px.clone() };
        for _ in 0..2 {
            b = b.blur_rows(radius).turned().blur_rows(radius).turned();
        }
        b
    }

    fn blur_rows(&self, r: usize) -> Bitmap {
        let mut px = Vec::with_capacity(self.px.len());
        for row in self.px.chunks_exact(self.w) {
            for x in 0..self.w {
                let (a, b) = (x.saturating_sub(r), (x + r + 1).min(self.w));
                let mut s = [0u32; 3];
                for p in &row[a..b] {
                    s[0] += p & 255;
                    s[1] += p >> 8 & 255;
                    s[2] += p >> 16 & 255;
                }
                let n = (b - a) as u32;
                px.push(rgb((s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8));
            }
        }
        Bitmap { w: self.w, h: self.h, px }
    }

    fn turned(&self) -> Bitmap {
        let px = (0..self.w).flat_map(|x| (0..self.h).map(move |y| self.px[y * self.w + x])).collect();
        Bitmap { w: self.h, h: self.w, px }
    }

    /// Centre crop to the given shape, then reduction to at most that size.
    pub fn thumbnail(&self, w: usize, h: usize) -> Bitmap {
        let scale = (self.w as f32 / w as f32).min(self.h as f32 / h as f32);
        let cw = ((w as f32 * scale) as usize).clamp(1, self.w);
        let ch = ((h as f32 * scale) as usize).clamp(1, self.h);
        // Long strips look best from the top, normal pages from the centre.
        let (x0, y0) = ((self.w - cw) / 2, if self.h > self.w * 3 { 0 } else { (self.h - ch) / 2 });
        let px = (y0..y0 + ch).flat_map(|y| &self.px[y * self.w + x0..][..cw]).copied().collect();
        Bitmap { w: cw, h: ch, px }.shrink(w, h)
    }

    pub fn to_png(&self) -> Option<Vec<u8>> {
        use image::codecs::png::{CompressionType, FilterType, PngEncoder};
        let bytes: Vec<u8> = self.px.iter().flat_map(|p| [*p as u8, (p >> 8) as u8, (p >> 16) as u8]).collect();
        let mut out = Vec::new();
        let png = PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive);
        image::ImageEncoder::write_image(png, &bytes, self.w as u32, self.h as u32, image::ExtendedColorType::Rgb8).ok()?;
        Some(out)
    }

    pub fn to_jpeg(&self) -> Option<Vec<u8>> {
        let raw: Vec<u8> = self.px.iter().flat_map(|p| [*p as u8, (p >> 8) as u8, (p >> 16) as u8]).collect();
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88)
            .encode(&raw, self.w as u32, self.h as u32, image::ExtendedColorType::Rgb8)
            .ok()?;
        Some(out)
    }
}

/// For each output pixel, the first source pixel and normalised weights.
fn spans(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    let ratio = from as f64 / to as f64;
    (0..to)
        .map(|i| {
            let (a, b) = (i as f64 * ratio, ((i + 1) as f64 * ratio).min(from as f64));
            let first = a as usize;
            let last = (b.ceil() as usize).clamp(first + 1, from);
            let weights = (first..last)
                .map(|s| ((b.min(s as f64 + 1.0) - a.max(s as f64)).max(0.0) / (b - a)) as f32)
                .collect();
            (first, weights)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrink_averages() {
        let b = Bitmap { w: 4, h: 2, px: [0, 200, 100, 100, 200, 0, 100, 100].map(|v| rgb(v, v, v)).to_vec() };
        let s = b.shrink(2, 1);
        assert_eq!((s.w, s.h, s.px), (2, 1, vec![rgb(100, 100, 100); 2]));
        assert_eq!(b.shrink(3, 2).px.len(), 6);
        assert_eq!((b.shrink(9, 9).w, b.shrink(9, 9).h), (4, 2));
    }

    #[test]
    fn enlarging_is_smooth() {
        let b = Bitmap { w: 2, h: 2, px: [0, 200, 100, 0].map(|v| rgb(v, v, v)).to_vec() };
        let e = b.enlarge(8, 8);
        let at = |x: usize, y: usize| (e.px[y * 8 + x] & 255) as i32;
        assert_eq!((e.w, e.h, at(0, 0), at(7, 0), at(0, 7), at(7, 7)), (8, 8, 0, 200, 100, 0));
        // Both ways, no step is larger than a quarter of the difference.
        for i in 1..8 {
            assert!((at(i, 0) - at(i - 1, 0)).abs() <= 51 && (at(0, i) - at(0, i - 1)).abs() <= 26);
        }
        // The middle is a bit of all four.
        assert!((60..=90).contains(&at(3, 3)), "{}", at(3, 3));
    }

    #[test]
    fn crops_plain_margins() {
        let (w, h) = (200, 300);
        let mut px = vec![rgb(255, 255, 255); w * h];
        for y in 50..250 {
            for x in 40..160 {
                px[y * w + x] = rgb(20, 20, 20);
            }
        }
        px[5 * w + 5] = rgb(0, 0, 0);
        let page = Bitmap { w, h, px };
        let c = page.crop_borders().unwrap();
        assert_eq!((c.w, c.h), (124, 204));
        // Nothing to cut, and a page of a different colour.
        assert!(c.crop_borders().is_none());
        assert!(Bitmap { w: 100, h: 100, px: vec![rgb(200, 30, 30); 10000] }.crop_borders().is_none());
    }
}
