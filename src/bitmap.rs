//! Decoded images. Pixels are R | G<<8 | B<<16 | 255<<24, which is the byte
//! order of Android's RGBX window buffers.

pub struct Bitmap {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

pub fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16 | 0xff00_0000
}

impl Bitmap {
    pub fn decode(bytes: &[u8]) -> Result<Bitmap, String> {
        let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?.to_rgb8();
        let (w, h) = (img.width() as usize, img.height() as usize);
        if w == 0 || h == 0 {
            return Err("Empty image".into());
        }
        let px = img.as_raw().chunks_exact(3).map(|p| rgb(p[0], p[1], p[2])).collect();
        Ok(Bitmap { w, h, px })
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
}
