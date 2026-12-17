//! Page position, zoom and motion inside one chapter.

use crate::library::Page;
use crate::loader::{Job, Loader, PageImage, PageJob};
use crate::paint::{Painter, Rect, DIM};
use crate::store::Mode;
use std::collections::{HashMap, HashSet};

const MAX_ZOOM: f32 = 5.0;

enum Slot {
    Loading,
    Ready(PageImage),
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Moved,
    PastStart,
    PastEnd,
}

pub struct Reader {
    pub manga: usize,
    pub chapter: usize,
    pub mode: Mode,
    pub pages: Vec<Page>,
    /// Current page; `pages.len()` is the "end of chapter" screen.
    pub page: usize,
    pub menu: bool,
    pub zoom: f32,
    pan: (f32, f32),
    /// Pager: distance from rest. Strip: how far into the page the top is.
    offset: f32,
    velocity: f32,
    /// Strip: distance still to scroll after a tap.
    glide: f32,
    slots: HashMap<usize, Slot>,
    epoch: u64,
    view: (f32, f32),
    /// Width of the long strip.
    column: f32,
    /// Pages decoded for a previous window size.
    stale: HashSet<usize>,
}

impl Reader {
    pub fn new(manga: usize, chapter: usize, mode: Mode, pages: Vec<Page>, page: usize, epoch: u64) -> Reader {
        Reader {
            manga,
            chapter,
            mode,
            page: page.min(pages.len().saturating_sub(1)),
            pages,
            menu: false,
            zoom: 1.0,
            pan: (0.0, 0.0),
            offset: 0.0,
            velocity: 0.0,
            glide: 0.0,
            slots: HashMap::new(),
            epoch,
            view: (1.0, 1.0),
            column: 1.0,
            stale: HashSet::new(),
        }
    }

    pub fn strip(&self) -> bool {
        self.mode == Mode::Strip
    }

    /// Screen direction of the next page: 1 right, -1 left.
    pub fn dir(&self) -> f32 {
        if self.mode == Mode::RightToLeft { -1.0 } else { 1.0 }
    }

    /// Drops decoded pages, e.g. when the mode or screen size changes.
    pub fn reset(&mut self, epoch: u64) {
        self.epoch = epoch;
        self.slots.clear();
        self.stale.clear();
        self.rest();
    }

    fn rest(&mut self) {
        self.zoom = 1.0;
        self.pan = (0.0, 0.0);
        self.offset = 0.0;
        self.velocity = 0.0;
        self.glide = 0.0;
    }

    pub fn jump(&mut self, page: usize) {
        self.page = page.min(self.pages.len());
        self.rest();
    }

    /// Requests the pages around the current one and forgets distant ones.
    /// `column` is the widest a strip may get.
    pub fn update(&mut self, loader: &Loader, w: f32, h: f32, column: f32) {
        let column = column.min(w);
        if (self.view, self.column) != ((w, h), column) {
            let first = self.view == (1.0, 1.0);
            let before = self.height(self.page);
            self.view = (w, h);
            self.column = column;
            if !first {
                // Old images stay on screen until their replacements are ready.
                self.epoch = loader.next_epoch();
                self.slots.retain(|_, s| !matches!(s, Slot::Loading));
                self.stale = self.slots.keys().copied().collect();
                let offset = self.offset * self.height(self.page) / before;
                self.rest();
                if self.strip() {
                    self.offset = offset;
                }
            }
        }
        let p = self.page;
        self.slots.retain(|i, _| *i + 2 >= p && *i <= p + 4);
        let fit = (if self.strip() { column } else { w } as usize, (!self.strip()).then_some(h as usize));
        for i in [p, p + 1, p.wrapping_sub(1), p + 2, p + 3] {
            let stale = self.stale.remove(&i);
            if i < self.pages.len() && (stale || !self.slots.contains_key(&i)) {
                self.slots.entry(i).or_insert(Slot::Loading);
                let page = self.pages[i].clone();
                loader.push(Job::Page(PageJob { epoch: self.epoch, index: i, page, fit }));
            }
        }
    }

    pub fn loaded(&mut self, epoch: u64, index: usize, result: Result<PageImage, String>) {
        if epoch != self.epoch || !self.slots.contains_key(&index) {
            return;
        }
        let before = self.height(index);
        self.slots.insert(index, result.map_or_else(Slot::Failed, Slot::Ready));
        if self.strip() && index == self.page && self.offset > 0.0 {
            // Keep the same part of the page on screen at its real height.
            self.offset *= self.height(index) / before;
        }
    }

    pub fn loading(&self) -> bool {
        self.page < self.pages.len() && !matches!(self.slots.get(&self.page), Some(Slot::Ready(_) | Slot::Failed(_)))
    }

    /// Height of a page in the strip.
    fn height(&self, i: usize) -> f32 {
        match self.slots.get(&i) {
            Some(Slot::Ready(img)) => (self.column * img.h as f32 / img.w as f32).max(1.0),
            _ => self.view.1,
        }
    }

    /// The page the reader is looking at, for the counter and progress.
    pub fn shown(&self) -> usize {
        let mut i = self.page;
        if self.strip() {
            let mut bottom = self.height(i) - self.offset;
            while bottom < self.view.1 * 0.5 && i < self.pages.len() {
                i += 1;
                bottom += self.height(i);
            }
        }
        i
    }

    /// Whether the end of the last page has been reached.
    pub fn finished(&self) -> bool {
        let n = self.pages.len();
        if !self.strip() {
            return self.page + 1 >= n;
        }
        let mut i = self.page;
        let mut bottom = self.height(i) - self.offset;
        while i + 1 < n && bottom < self.view.1 {
            i += 1;
            bottom += self.height(i);
        }
        i + 1 >= n && bottom <= self.view.1 + 1.0 && !self.loading()
    }

    /// Shown size of the current page before zooming.
    fn page_size(&self, i: usize) -> Option<(f32, f32)> {
        let Some(Slot::Ready(img)) = self.slots.get(&i) else { return None };
        let s = (self.view.0 / img.w as f32).min(self.view.1 / img.h as f32);
        Some((img.w as f32 * s, img.h as f32 * s))
    }

    fn clamp_pan(&mut self) {
        let (w, h) = self.page_size(self.page).unwrap_or((0.0, 0.0));
        let mx = ((w * self.zoom - self.view.0) / 2.0).max(0.0);
        let my = ((h * self.zoom - self.view.1) / 2.0).max(0.0);
        self.pan = (self.pan.0.clamp(-mx, mx), self.pan.1.clamp(-my, my));
    }

    /// Multiplies the zoom, keeping the point under the fingers still.
    pub fn zoom_at(&mut self, factor: f32, x: f32, y: f32) {
        if self.strip() || self.page >= self.pages.len() {
            return;
        }
        let z = (self.zoom * factor).clamp(1.0, MAX_ZOOM);
        let k = z / self.zoom;
        let (cx, cy) = (x - self.view.0 / 2.0, y - self.view.1 / 2.0);
        self.pan = (cx - (cx - self.pan.0) * k, cy - (cy - self.pan.1) * k);
        self.zoom = z;
        self.clamp_pan();
    }

    pub fn grab(&mut self) {
        self.velocity = 0.0;
        self.glide = 0.0;
    }

    pub fn drag(&mut self, mut dx: f32, dy: f32) {
        if self.strip() {
            self.scroll(-dy);
            return;
        }
        if self.offset != 0.0 {
            // Undo a started page turn before panning again.
            let next = self.offset + dx;
            if next * self.offset > 0.0 {
                self.offset = next;
                return;
            }
            self.offset = 0.0;
            dx = next;
        }
        let want = self.pan.0 + dx;
        self.pan = (want, self.pan.1 + dy);
        self.clamp_pan();
        self.offset = want - self.pan.0;
    }

    /// Ends a drag with the given finger speed in pixels per second.
    pub fn release(&mut self, vx: f32, vy: f32) -> Step {
        if self.strip() {
            self.velocity = -vy;
            return Step::Moved;
        }
        let w = self.view.0;
        let flung = vx.abs() > w * 0.6 && vx * self.offset > 0.0 && self.offset.abs() > w * 0.02;
        if self.offset.abs() > w * 0.25 || flung {
            self.turn(self.offset * self.dir() < 0.0)
        } else {
            Step::Moved
        }
    }

    /// Goes one page (or most of a screen, in the strip) on or back.
    pub fn turn(&mut self, forward: bool) -> Step {
        let n = self.pages.len();
        if self.strip() {
            if forward && self.page >= n {
                return Step::PastEnd;
            }
            if !forward && self.page == 0 && self.offset <= 0.0 {
                return Step::PastStart;
            }
            self.velocity = 0.0;
            self.glide = self.view.1 * if forward { 0.75 } else { -0.75 };
            return Step::Moved;
        }
        if forward && self.page >= n {
            return Step::PastEnd;
        }
        if !forward && self.page == 0 {
            return Step::PastStart;
        }
        // The old page stays where it is, then everything slides to rest.
        let shift = self.view.0 * self.dir();
        self.page = if forward { self.page + 1 } else { self.page - 1 };
        self.offset += if forward { shift } else { -shift };
        self.zoom = 1.0;
        self.pan = (0.0, 0.0);
        Step::Moved
    }

    /// Scrolls the strip smoothly by `dy` pixels.
    pub fn glide(&mut self, dy: f32) {
        self.velocity = 0.0;
        self.glide += dy;
    }

    fn scroll(&mut self, dy: f32) {
        let n = self.pages.len();
        self.offset += dy;
        while self.offset < 0.0 && self.page > 0 {
            self.page -= 1;
            self.offset += self.height(self.page);
        }
        while self.page < n && self.offset >= self.height(self.page) {
            self.offset -= self.height(self.page);
            self.page += 1;
        }
        let stuck = self.offset < 0.0 || self.page == n;
        if stuck {
            self.offset = 0.0;
            self.velocity = 0.0;
            self.glide = 0.0;
        }
    }

    pub fn moving(&self) -> bool {
        self.velocity != 0.0 || self.glide != 0.0 || (!self.strip() && self.offset != 0.0)
    }

    /// Advances animations; `held` while a finger is on the screen.
    pub fn tick(&mut self, dt: f32, held: bool) {
        if held {
            return;
        }
        if !self.strip() {
            self.offset *= (-dt * 14.0).exp();
            if self.offset.abs() < 1.0 {
                self.offset = 0.0;
            }
            return;
        }
        if self.glide != 0.0 {
            let mut step = self.glide * (1.0 - (-dt * 14.0).exp());
            if self.glide.abs() < 1.0 {
                step = self.glide;
            }
            self.glide -= step;
            self.scroll(step);
        }
        if self.velocity != 0.0 {
            let step = self.velocity * dt;
            self.velocity *= (-dt * 2.2).exp();
            if self.velocity.abs() < 20.0 {
                self.velocity = 0.0;
            }
            self.scroll(step);
        }
    }

    fn draw_page(&self, p: &mut Painter, i: usize, r: Rect, size: f32) {
        let centre = Rect::new(r.x, r.y + r.h / 2.0 - size, r.w, size * 2.0);
        match self.slots.get(&i) {
            Some(Slot::Ready(img)) => {
                // The reduced copy is sharpest unless zoomed past its size.
                let best = match (&img.fit, &img.full) {
                    (Some(f), Some(full)) => if r.w > f.w as f32 * 1.02 { full } else { f },
                    (Some(b), None) | (None, Some(b)) => b,
                    (None, None) => return,
                };
                p.image(best, r);
            }
            Some(Slot::Failed(e)) => p.centered(&format!("Page {}: {e}", i + 1), size, centre, DIM),
            _ => p.centered("Loading…", size, centre, DIM),
        }
    }

    /// Draws the pages. Returns where the end-of-chapter screen is, if visible.
    pub fn draw(&self, p: &mut Painter, text: f32) -> Option<Rect> {
        let (w, h) = self.view;
        let n = self.pages.len();
        if self.strip() {
            let (mut y, mut i) = (-self.offset, self.page);
            while y < h {
                if i >= n {
                    return Some(Rect::new(0.0, y, w, h));
                }
                let ph = self.height(i);
                self.draw_page(p, i, Rect::new((w - self.column) / 2.0, y, self.column, ph), text);
                y += ph;
                i += 1;
            }
            return None;
        }
        let mut end = None;
        for i in [self.page.wrapping_sub(1), self.page, self.page + 1] {
            if i > n {
                continue;
            }
            let x = (i as f32 - self.page as f32) * w * self.dir() + self.offset;
            if x <= -w || x >= w {
                continue;
            }
            if i == n {
                end = Some(Rect::new(x, 0.0, w, h));
                continue;
            }
            let (iw, ih) = self.page_size(i).unwrap_or((w, h));
            let (z, pan) = if i == self.page { (self.zoom, self.pan) } else { (1.0, (0.0, 0.0)) };
            let (iw, ih) = (iw * z, ih * z);
            let r = Rect::new(x + (w - iw) / 2.0 + pan.0, (h - ih) / 2.0 + pan.1, iw, ih);
            self.draw_page(p, i, r, text);
        }
        end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader(mode: Mode, n: usize) -> Reader {
        let pages = (0..n).map(|i| Page::File(format!("{i}").into())).collect();
        let mut r = Reader::new(0, 0, mode, pages, 0, 1);
        r.view = (100.0, 200.0);
        r.column = 100.0;
        for i in 0..n {
            r.slots.insert(i, Slot::Ready(PageImage { w: 100, h: 300, fit: None, full: None }));
        }
        r
    }

    fn settle(r: &mut Reader) {
        for _ in 0..600 {
            r.tick(0.016, false);
        }
        assert!(!r.moving());
    }

    #[test]
    fn swipes_follow_the_reading_direction() {
        for (mode, dx) in [(Mode::RightToLeft, 40.0), (Mode::LeftToRight, -40.0)] {
            let mut r = reader(mode, 3);
            r.drag(dx, 0.0);
            assert_eq!(r.release(0.0, 0.0), Step::Moved);
            assert_eq!(r.page, 1);
            settle(&mut r);
            r.drag(-dx, 0.0);
            r.release(0.0, 0.0);
            assert_eq!(r.page, 0);
            settle(&mut r);
            r.drag(-dx, 0.0);
            assert_eq!(r.release(0.0, 0.0), Step::PastStart);
            settle(&mut r);
            r.drag(dx / 4.0, 0.0);
            r.release(0.0, 0.0);
            assert_eq!(r.page, 0, "a short drag must not turn the page");
        }
    }

    #[test]
    fn pager_ends_on_the_transition_screen() {
        let mut r = reader(Mode::LeftToRight, 2);
        assert!(!r.finished());
        r.turn(true);
        assert!(r.finished());
        r.turn(true);
        assert_eq!(r.page, 2);
        assert_eq!(r.turn(true), Step::PastEnd);
    }

    #[test]
    fn strip_scrolls_across_pages_and_stops_at_both_ends() {
        let mut r = reader(Mode::Strip, 3);
        r.drag(0.0, -350.0);
        assert_eq!((r.page, r.offset), (1, 50.0));
        r.drag(0.0, 100.0);
        assert_eq!((r.page, r.offset), (0, 250.0));
        r.drag(0.0, 9999.0);
        assert_eq!((r.page, r.offset), (0, 0.0));
        assert!(!r.finished());
        r.drag(0.0, -700.0);
        assert!(r.finished());
        r.drag(0.0, -9999.0);
        assert_eq!((r.page, r.offset, r.shown()), (3, 0.0, 3));
        assert_eq!(r.turn(true), Step::PastEnd);
        r.turn(false);
        settle(&mut r);
        assert_eq!(r.page, 2);
    }

    #[test]
    fn zoomed_pages_pan_before_turning() {
        let mut r = reader(Mode::LeftToRight, 2);
        r.zoom_at(3.0, 50.0, 100.0);
        // 66.7 px wide page at 3x leaves 50 px of panning each way.
        r.drag(-40.0, 0.0);
        assert_eq!(r.offset, 0.0);
        r.drag(-40.0, 0.0);
        assert!((r.offset + 30.0).abs() < 0.1, "{}", r.offset);
        r.release(0.0, 0.0);
        assert_eq!((r.page, r.zoom), (1, 1.0));
    }
}
