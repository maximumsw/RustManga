//! Page position, zoom and motion inside one chapter.

use crate::library::Page;
use crate::loader::{Job, Loader, PageImage, PageJob};
use crate::lang::{fill, message, tr};
use crate::paint::{Painter, Rect};
use crate::store::{Mode, Spread};
use std::collections::{HashMap, HashSet};

const MAX_ZOOM: f32 = 5.0;
/// Windows at least this much wider than high have room for two pages.
const WIDE: f32 = 1.2;
/// How hard a turned page is pulled into its place: 95% there in 0.2 s.
const PULL: f32 = 24.0;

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
    pub spread: Spread,
    pub pages: Vec<Page>,
    /// Current page, or any page of the current spread; `pages.len()` is the "end of chapter" screen.
    pub page: usize,
    pub menu: bool,
    pub zoom: f32,
    pan: (f32, f32),
    /// Pager: distance from rest. Strip: how far into the page the top is.
    offset: f32,
    /// Pixels per second: of the page being turned, or of the strip.
    velocity: f32,
    /// Strip: distance still to scroll after a tap.
    glide: f32,
    slots: HashMap<usize, Slot>,
    epoch: u64,
    view: (f32, f32),
    /// Width of the long strip, before zooming.
    column: f32,
    /// How many times wider than the strip its pages are decoded.
    detail: f32,
    /// Pages decoded for a previous window size.
    stale: HashSet<usize>,
    /// Pages found to be wider than high. They are shown alone.
    landscape: HashSet<usize>,
    /// Whether the last pages were requested for showing two at once.
    was_double: bool,
    /// Page of the last update.
    was_at: usize,
    /// Plain margins are cut off the pages.
    pub crop: bool,
    /// Space below each page of the strip.
    pub gap: f32,
}

impl Reader {
    pub fn new(manga: usize, chapter: usize, mode: Mode, pages: Vec<Page>, page: usize, epoch: u64) -> Reader {
        Reader {
            manga,
            chapter,
            mode,
            spread: Spread::Single,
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
            detail: 1.0,
            stale: HashSet::new(),
            landscape: HashSet::new(),
            was_double: false,
            was_at: usize::MAX,
            crop: false,
            gap: 0.0,
        }
    }

    /// Whether the window is wide enough for two pages in this mode.
    pub fn room_for_two(&self) -> bool {
        !self.strip() && self.view.0 >= self.view.1 * WIDE
    }

    fn double(&self) -> bool {
        self.spread != Spread::Single && self.room_for_two()
    }

    /// First and last page of what is shown together with page `i`.
    pub fn together(&self, i: usize) -> (usize, usize) {
        let n = self.pages.len();
        if !self.double() || i >= n {
            return (i, i);
        }
        // Wide pages shift the pairs after them, so count from the start.
        let mut a = 0;
        loop {
            let cover = a == 0 && self.spread == Spread::Cover;
            let next = a + 1;
            let pair = !cover && next < n && !self.landscape.contains(&a) && !self.landscape.contains(&next);
            let b = if pair { next } else { a };
            if i <= b {
                return (a, b);
            }
            a = b + 1;
        }
    }

    /// Changes the space between pages of the strip, keeping the place.
    pub fn set_gap(&mut self, gap: f32) {
        let before = self.height(self.page);
        self.gap = gap;
        self.offset *= self.height(self.page) / before;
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
        let double = self.spread != Spread::Single && !self.strip() && w >= h * WIDE;
        let detail = self.wanted_detail();
        if (self.view, self.column, self.was_double) != ((w, h), column, double) {
            let first = self.view == (1.0, 1.0);
            let before = self.height(self.page);
            self.view = (w, h);
            self.column = column;
            self.was_double = double;
            if !first {
                // Old images stay on screen until their replacements are ready.
                self.epoch = loader.next_epoch();
                self.slots.retain(|_, s| !matches!(s, Slot::Loading));
                self.stale = self.slots.keys().copied().collect();
                let offset = self.offset;
                self.rest();
                if self.strip() {
                    self.offset = offset * self.height(self.page) / before;
                }
            }
        } else if detail != self.detail {
            // Sharper pages for a closer look; the old ones stay until then.
            self.epoch = loader.next_epoch();
            self.slots.retain(|_, s| !matches!(s, Slot::Loading));
            self.stale = self.slots.keys().copied().collect();
        }
        self.detail = detail;
        let p = self.page;
        loader.look_at(p);
        if std::mem::replace(&mut self.was_at, p) != p {
            // Turning a page gives those that did not load another chance.
            self.slots.retain(|_, s| !matches!(s, Slot::Failed(_)));
        }
        let (behind, ahead) = if double { (3, 5) } else { (2, 4) };
        let gone: Vec<_> = self.slots.extract_if(|i, _| *i + behind < p || *i > p + ahead).collect();
        if gone.iter().any(|(_, s)| matches!(s, Slot::Ready(_))) {
            // Giving back that much memory would hold up this frame.
            std::thread::spawn(move || drop(gone));
        }
        let fit = (if self.strip() { column * detail } else { w } as usize, (!self.strip()).then_some(h as usize));
        let near = [p, p + 1, p.wrapping_sub(1), p + 2, p + 3, p.wrapping_sub(2)];
        for i in near.into_iter().take(if double { 6 } else { 5 }) {
            let stale = self.stale.remove(&i);
            if i < self.pages.len() && (stale || !self.slots.contains_key(&i)) {
                self.slots.entry(i).or_insert(Slot::Loading);
                let page = self.pages[i].clone();
                loader.push(Job::Page(PageJob { epoch: self.epoch, index: i, page, fit, half: double, crop: self.crop }));
            }
        }
    }

    pub fn loaded(&mut self, epoch: u64, index: usize, result: Result<PageImage, String>) {
        if epoch != self.epoch || !self.slots.contains_key(&index) {
            return;
        }
        let before = self.height(index);
        if result.as_ref().is_ok_and(|img| img.w > img.h) {
            self.landscape.insert(index);
        }
        self.slots.insert(index, result.map_or_else(Slot::Failed, Slot::Ready));
        if self.strip() && index == self.page && self.offset > 0.0 {
            // Keep the same part of the page on screen at its real height.
            self.offset *= self.height(index) / before;
        }
    }

    pub fn loading(&self) -> bool {
        let (a, b) = self.together(self.page);
        let done = |i| matches!(self.slots.get(&i), Some(Slot::Ready(_) | Slot::Failed(_)));
        self.page < self.pages.len() && !(a..=b).all(done)
    }

    /// Height of a page in the strip.
    fn height(&self, i: usize) -> f32 {
        match self.slots.get(&i) {
            Some(Slot::Ready(img)) => ((self.column * img.h as f32 / img.w as f32).max(1.0) + self.gap) * self.zoom,
            _ => (self.view.1 + self.gap) * self.zoom,
        }
    }

    /// See `detail`. In few steps, as each decodes the pages again.
    fn wanted_detail(&self) -> f32 {
        match self.zoom {
            z if !self.strip() || z <= 1.05 => 1.0,
            z if z <= 2.0 => 2.0,
            _ => MAX_ZOOM,
        }
    }

    /// The page the reader is looking at, for the counter and progress.
    pub fn shown(&self) -> usize {
        let mut i = self.together(self.page).0;
        if self.strip() {
            let mut bottom = self.height(i) - self.offset;
            while bottom < self.view.1 * 0.5 && i < self.pages.len() {
                i += 1;
                bottom += self.height(i);
            }
        }
        i
    }

    /// The page at a point of the screen.
    pub fn page_at(&self, x: f32, y: f32) -> Option<usize> {
        let mut i = self.page;
        if self.strip() {
            let mut bottom = self.height(i) - self.offset;
            while bottom <= y && i < self.pages.len() {
                i += 1;
                bottom += self.height(i);
            }
        } else {
            let (a, b) = self.together(i);
            let middle = self.view.0 / 2.0 + self.pan.0 + (self.page_size(a).0 - self.page_size(b).0) / 2.0 * self.dir() * self.zoom;
            i = if (x > middle) == (self.dir() > 0.0) { b } else { a };
        }
        Some(i).filter(|i| *i < self.pages.len())
    }

    /// Whether the end of the last page has been reached.
    pub fn finished(&self) -> bool {
        let n = self.pages.len();
        if !self.strip() {
            return self.together(self.page).1 + 1 >= n;
        }
        let mut i = self.page;
        let mut bottom = self.height(i) - self.offset;
        while i + 1 < n && bottom < self.view.1 {
            i += 1;
            bottom += self.height(i);
        }
        i + 1 >= n && bottom <= self.view.1 + 1.0 && !self.loading()
    }

    /// Shown size of a page before zooming. Pages still loading take up all
    /// the room they may get.
    fn page_size(&self, i: usize) -> (f32, f32) {
        let half = self.double() && !self.landscape.contains(&i);
        let room = if half { self.view.0 / 2.0 } else { self.view.0 };
        let Some(Slot::Ready(img)) = self.slots.get(&i) else { return (room, self.view.1) };
        let s = (room / img.w as f32).min(self.view.1 / img.h as f32);
        (img.w as f32 * s, img.h as f32 * s)
    }

    /// Size of everything shown together with page `i`.
    fn spread_size(&self, i: usize) -> (f32, f32) {
        let (a, b) = self.together(i);
        (a..=b).map(|i| self.page_size(i)).fold((0.0, 0.0), |sum, s| (sum.0 + s.0, f32::max(sum.1, s.1)))
    }

    fn clamp_pan(&mut self) {
        if self.strip() {
            let most = ((self.column * self.zoom - self.view.0) / 2.0).max(0.0);
            self.pan = (self.pan.0.clamp(-most, most), 0.0);
            return;
        }
        let (w, h) = self.spread_size(self.page);
        let mx = ((w * self.zoom - self.view.0) / 2.0).max(0.0);
        let my = ((h * self.zoom - self.view.1) / 2.0).max(0.0);
        self.pan = (self.pan.0.clamp(-mx, mx), self.pan.1.clamp(-my, my));
    }

    /// Multiplies the zoom, keeping the point under the fingers still.
    pub fn zoom_at(&mut self, factor: f32, x: f32, y: f32) {
        if !self.strip() && self.page >= self.pages.len() {
            return;
        }
        let z = (self.zoom * factor).clamp(1.0, MAX_ZOOM);
        let k = z / self.zoom;
        if self.strip() {
            // Everything grows from the top of the first page on the screen.
            let cx = x - self.view.0 / 2.0;
            self.pan.0 = cx - (cx - self.pan.0) * k;
            self.zoom = z;
            self.clamp_pan();
            let to = (self.offset + y) * k - y;
            return self.scroll(to - self.offset);
        }
        let (cx, cy) = (x - self.view.0 / 2.0, y - self.view.1 / 2.0);
        self.pan = (cx - (cx - self.pan.0) * k, cy - (cy - self.pan.1) * k);
        self.zoom = z;
        self.clamp_pan();
    }

    pub fn grab(&mut self) {
        // A page being turned goes on, as the next tap turns another.
        if self.strip() {
            self.velocity = 0.0;
        }
        self.glide = 0.0;
    }

    pub fn drag(&mut self, mut dx: f32, dy: f32) {
        if self.strip() {
            self.pan.0 += dx;
            self.clamp_pan();
            self.scroll(-dy);
            return;
        }
        self.velocity = 0.0;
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

    /// Moves a zoomed page, without ever turning it.
    pub fn pan_by(&mut self, dx: f32, dy: f32) {
        self.pan = (self.pan.0 + dx, self.pan.1 + dy);
        self.clamp_pan();
    }

    /// Ends a drag with the given finger speed in pixels per second.
    pub fn release(&mut self, vx: f32, vy: f32) -> Step {
        if self.strip() {
            self.velocity = -vy;
            return Step::Moved;
        }
        let w = self.view.0;
        let flung = vx.abs() > w * 0.6 && vx * self.offset > 0.0 && self.offset.abs() > w * 0.02;
        let step = if self.offset.abs() > w * 0.25 || flung {
            self.turn(self.offset * self.dir() < 0.0)
        } else {
            Step::Moved
        };
        // On at the finger's speed, but not so fast as to pass the place.
        let most = PULL * self.offset.abs();
        self.velocity = vx.clamp(-most, most);
        step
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
        let (first, last) = self.together(self.page);
        if !forward && first == 0 {
            return Step::PastStart;
        }
        // The old page stays where it is, then everything slides to rest.
        let shift = self.view.0 * self.dir();
        self.page = if forward { last + 1 } else { self.together(first - 1).0 };
        self.offset += if forward { shift } else { -shift };
        self.zoom = 1.0;
        self.pan = (0.0, 0.0);
        Step::Moved
    }

    /// Moves the strip on by `dy` pixels at once, for a steady pace.
    pub fn flow(&mut self, dy: f32) {
        self.scroll(dy);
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
            // A spring that never swings over: it starts and ends gently, and
            // where it is depends on the time only, not on the frames.
            let k = self.velocity + PULL * self.offset;
            let left = (-PULL * dt).exp();
            self.offset = (self.offset + k * dt) * left;
            self.velocity = (self.velocity - PULL * k * dt) * left;
            if self.offset.abs() < 0.5 && self.velocity.abs() < 30.0 {
                (self.offset, self.velocity) = (0.0, 0.0);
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

    fn draw_page(&self, p: &mut Painter, i: usize, r: Rect, size: f32, ink: u32) {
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
            Some(Slot::Failed(e)) => p.centered(&fill("Page {}: {}", &[&(i + 1), &message(e)]), size, centre, ink),
            _ => p.centered(tr("Loading…"), size, centre, ink),
        }
    }

    /// Draws the pages, with messages of size `text` in the colour `ink`.
    /// Returns where the end-of-chapter screen is, if visible.
    pub fn draw(&self, p: &mut Painter, text: f32, ink: u32) -> Option<Rect> {
        let (w, h) = self.view;
        let n = self.pages.len();
        if self.strip() {
            let (mut y, mut i) = (-self.offset, self.page);
            let width = self.column * self.zoom;
            while y < h {
                if i >= n {
                    return Some(Rect::new(0.0, y, w, h));
                }
                let ph = self.height(i);
                self.draw_page(p, i, Rect::new((w - width) / 2.0 + self.pan.0, y, width, ph - self.gap * self.zoom), text, ink);
                y += ph;
                i += 1;
            }
            return None;
        }
        let mut end = None;
        let (first, last) = self.together(self.page);
        // Two pages each way, as quick taps leave more than one on the move.
        let (before, after) = (first.wrapping_sub(1), last + 1);
        let before2 = if first > 0 { self.together(before).0.wrapping_sub(1) } else { usize::MAX };
        let after2 = if after < n { self.together(after).1 + 1 } else { usize::MAX };
        for (i, side) in [(before2, -2.0), (before, -1.0), (self.page, 0.0), (after, 1.0), (after2, 2.0)] {
            if i > n {
                continue;
            }
            let x = side * w * self.dir() + self.offset;
            if x <= -w || x >= w {
                continue;
            }
            if i == n {
                end = Some(Rect::new(x, 0.0, w, h));
                continue;
            }
            let (z, pan) = if side == 0.0 { (self.zoom, self.pan) } else { (1.0, (0.0, 0.0)) };
            let (a, b) = self.together(i);
            let mut left = x + (w - self.spread_size(i).0 * z) / 2.0 + pan.0;
            // The earlier page is on the right when reading right to left.
            let order = if self.mode == Mode::RightToLeft { [b, a] } else { [a, b] };
            for &i in &order[..if a == b { 1 } else { 2 }] {
                let (iw, ih) = self.page_size(i);
                let r = Rect::new(left, (h - ih * z) / 2.0 + pan.1, iw * z, ih * z);
                self.draw_page(p, i, r, text, ink);
                left += r.w;
            }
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
    fn turning_does_not_depend_on_the_frames() {
        let at = |frames: &[f32]| {
            let mut r = reader(Mode::LeftToRight, 3);
            r.turn(true);
            let mut before = r.offset;
            for dt in frames {
                r.tick(*dt, false);
                assert!(r.offset <= before && r.offset >= 0.0, "back or over: {before} {}", r.offset);
                before = r.offset;
            }
            r.offset
        };
        let (even, uneven) = (at(&[0.01; 10]), at(&[0.003, 0.03, 0.007, 0.04, 0.02]));
        assert!((even - uneven).abs() < 0.1, "{even} {uneven}");
        // The fastest finger does not throw a page past its place.
        let mut r = reader(Mode::LeftToRight, 3);
        r.drag(-40.0, 0.0);
        r.release(-1e6, 0.0);
        for _ in 0..100 {
            r.tick(0.008, false);
            assert!(r.offset >= 0.0);
        }
        assert_eq!((r.page, r.moving()), (1, false));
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
    fn strips_zoom_around_the_fingers() {
        let mut r = reader(Mode::Strip, 3);
        r.drag(0.0, -350.0);
        // The point 100 px down the window is 150 px into the second page.
        r.zoom_at(2.0, 100.0, 100.0);
        assert_eq!((r.page, r.offset, r.zoom, r.pan.0), (1, 200.0, 2.0, -50.0));
        assert_eq!((r.height(0), r.wanted_detail()), (600.0, 2.0));
        r.drag(30.0, -10.0);
        assert_eq!((r.offset, r.pan.0), (210.0, -20.0));
        r.drag(500.0, 0.0);
        assert_eq!(r.pan.0, 50.0, "not past the edge");
        r.zoom_at(0.1, 0.0, 0.0);
        assert_eq!((r.page, r.offset, r.zoom, r.pan.0), (1, 105.0, 1.0, 0.0));
        // Out at the very end stays at a page.
        r.drag(0.0, -9999.0);
        r.zoom_at(3.0, 50.0, 100.0);
        r.zoom_at(0.1, 50.0, 100.0);
        assert!(r.page <= 3 && r.offset >= 0.0);
    }

    #[test]
    fn spreads_keep_wide_pages_and_covers_alone() {
        let mut r = reader(Mode::RightToLeft, 8);
        r.spread = Spread::Cover;
        assert_eq!(r.together(1), (1, 1), "a narrow window has room for one page");
        r.view = (400.0, 200.0);
        r.slots.insert(4, Slot::Ready(PageImage { w: 300, h: 200, fit: None, full: None }));
        r.landscape.insert(4);
        let mut seen = vec![r.together(0)];
        while r.page < 8 {
            r.turn(true);
            seen.push(r.together(r.page));
        }
        assert_eq!(seen, [(0, 0), (1, 2), (3, 3), (4, 4), (5, 6), (7, 7), (8, 8)]);
        for want in [7, 5, 4, 3, 1, 0] {
            r.turn(false);
            assert_eq!(r.page, want);
        }
        assert_eq!(r.turn(false), Step::PastStart);
        r.spread = Spread::Pairs;
        assert_eq!((r.together(1), r.together(3), r.together(7)), ((0, 1), (2, 3), (7, 7)));
        // Opened on the second page of a pair: still the same pair.
        r.jump(6);
        assert_eq!((r.shown(), r.finished()), (5, false));
        // Two upright pages of 66.7 px next to each other, one wide one at 300.
        assert!((r.spread_size(5).0 - 133.3).abs() < 0.1);
        assert_eq!(r.spread_size(4), (300.0, 200.0));
        r.mode = Mode::Strip;
        assert_eq!(r.together(3), (3, 3));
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
