//! The page of statistics.

use super::*;
use crate::lang::{DAYS, OF_PAGES, PAGES};
use crate::stats::{date, number, weekday};
use crate::store::Day;

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// Colours of the cards' icons: fire, night, gold and grass.
const FIRE: u32 = hex(0xf5783c);
const NIGHT: u32 = hex(0x8f7bf0);
const GOLD: u32 = hex(0xe5a82e);
const GRASS: u32 = hex(0x3fae6a);

/// 12345 as "12 345".
fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    out
}

fn time(secs: u64) -> String {
    match (secs / 3600, secs / 60 % 60) {
        (0, 0) if secs > 0 => fill("{} s", &[&secs]),
        (0, m) => fill("{} min", &[&m]),
        (h, 0) => fill("{} h", &[&group(h)]),
        (h, m) if h < 100 => fill("{} h {} min", &[&h, &m]),
        (h, _) => fill("{} h", &[&group(h)]),
    }
}

fn day(day: i64) -> String {
    let (y, m, d) = date(day);
    fill("{} {} {}", &[&d, &tr(MONTHS[m - 1]), &y])
}

fn rank(level: u64) -> &'static str {
    match level {
        0..=2 => tr("Newcomer"),
        3..=5 => tr("Avid reader"),
        6..=9 => tr("Bookworm"),
        10..=14 => tr("Connoisseur"),
        15..=24 => tr("Otaku"),
        25..=39 => tr("Sensei"),
        _ => tr("Legend"),
    }
}

/// One award: how far it is, how far it goes, and whether that is time.
struct Award {
    icon: Icon,
    color: u32,
    name: &'static str,
    how: &'static str,
    have: u64,
    goal: u64,
    time: bool,
}

fn awards(s: &Stats) -> Vec<Award> {
    let most = s.best(|d| d.chapters).map_or(0, |b| b.1);
    let (chapters, best) = (s.chapters as u64, s.best_streak as u64);
    let list = [
        (Icon::Book, GRASS, tr("First page"), tr("Read a chapter"), chapters, 1, false),
        (Icon::Star, GOLD, tr("A hundred"), tr("Read 100 chapters"), chapters, 100, false),
        (Icon::Trophy, GOLD, tr("A thousand"), tr("Read 1000 chapters"), chapters, 1000, false),
        (Icon::Timer, GRASS, tr("Warmed up"), tr("Read for 10 hours"), s.secs, 36_000, true),
        (Icon::Medal, GOLD, tr("Hundred hours"), tr("Read for 100 hours"), s.secs, 360_000, true),
        (Icon::Fire, FIRE, tr("On fire"), tr("Read 7 days in a row"), best, 7, false),
        (Icon::Calendar, FIRE, tr("Unstoppable"), tr("Read 30 days in a row"), best, 30, false),
        (Icon::Bolt, FIRE, tr("Marathon"), tr("Read 20 chapters in a day"), most, 20, false),
        (Icon::Moon, NIGHT, tr("Night owl"), tr("Read 300 pages after midnight"), s.pages_at(0..5), 300, false),
        (Icon::Twilight, GOLD, tr("Early bird"), tr("Read 300 pages before 9"), s.pages_at(5..9), 300, false),
        (Icon::Flag, GRASS, tr("To the end"), tr("Finish a title"), s.finished as u64, 1, false),
        (Icon::Shelf, NIGHT, tr("Collector"), tr("Keep 25 titles in the library"), s.titles as u64, 25, false),
    ];
    let made = list.into_iter().map(|(icon, color, name, how, have, goal, time)| Award { icon, color, name, how, have, goal, time });
    let mut made: Vec<Award> = made.collect();
    // Those that are there first, then the nearest ones.
    made.sort_by_key(|a| if a.have >= a.goal { 0 } else { 1000 - a.have * 999 / a.goal });
    made
}

/// Bars of the chart: name below, what was read, and whether it is now.
type Bar = (String, Day, bool);

/// The bars of a period and what the one before it had.
fn period(s: &Stats, which: u8) -> (Vec<Bar>, Day) {
    let t = s.today;
    match which {
        0 => {
            let bars = (t - 6..=t).map(|d| (tr(WEEKDAYS[weekday(d)]).to_string(), s.between(d, d + 1), d == t));
            (bars.collect(), s.between(t - 13, t - 6))
        }
        1 => {
            // Every fifth day is named.
            let name = |d: i64| if (t - d) % 5 == 0 { date(d).2.to_string() } else { String::new() };
            ((t - 29..=t).map(|d| (name(d), s.between(d, d + 1), d == t)).collect(), s.between(t - 59, t - 29))
        }
        _ => {
            let (y, m, _) = date(t);
            let start = |back: i64| {
                let n = y * 12 + m as i64 - 1 - back;
                number(n.div_euclid(12), n.rem_euclid(12) + 1, 1)
            };
            let bars = (0..12).rev().map(|b| {
                let from = start(b);
                (tr(MONTHS[date(from).1 - 1]).to_string(), s.between(from, start(b - 1)), b == 0)
            });
            (bars.collect(), s.between(start(23), start(11)))
        }
    }
}

/// A card with its title; returns the room inside.
fn card(p: &mut Painter, r: Rect, title: &str, dp: f32) -> Rect {
    p.round_rect(r, 18.0 * dp, ink::card());
    let r = r.inset(18.0 * dp);
    if title.is_empty() {
        return r;
    }
    let title = p.fonts.fit(title, 15.0 * dp, r.w);
    p.strong(&title, 15.0 * dp, r.x, r.y + 13.0 * dp, ink::text());
    Rect { y: r.y + 30.0 * dp, h: r.h - 30.0 * dp, ..r }
}

/// Text that ends at `right`.
fn right(p: &mut Painter, text: &str, size: f32, right: f32, y: f32, ink: u32) -> f32 {
    let w = p.fonts.width(text, size);
    p.text(text, size, right - w, y, ink);
    w
}

fn track(p: &mut Painter, r: Rect, part: f32, back: u32, front: u32) {
    p.round_rect(r, r.h / 2.0, back);
    let w = r.w * part.clamp(0.0, 1.0);
    if w > 0.0 {
        p.round_rect(Rect { w: w.max(r.h), ..r }, r.h / 2.0, front);
    }
}

impl App {
    /// How far the charts have grown since the page opened.
    pub(super) fn stats_grow(&self) -> f32 {
        match (&self.stats, &self.panel) {
            (Some((_, since)), Some(Panel::Statistics)) if self.store.motion => ((self.now - since) / 0.7).clamp(0.0, 1.0) as f32,
            _ => 1.0,
        }
    }

    pub(super) fn draw_stats(&mut self, p: &mut Painter) {
        let Some((s, since)) = self.stats.take() else { return };
        let grow = if self.store.motion { ease(((self.now - since) / 0.7) as f32) } else { 1.0 };
        let dp = self.dp;
        let top = self.top + 64.0 * dp;
        if s.empty() {
            self.empty(p, &[tr("Nothing here yet."), tr("Read a chapter, and your numbers"), tr("start to grow.")]);
            self.bar(p, tr("Statistics"), true);
            self.stats = Some((s, since));
            return;
        }
        let w = (self.w - 32.0 * dp).min(720.0 * dp);
        let x = (self.w - w) / 2.0;
        let gap = 12.0 * dp;
        // Awards and small cards stand side by side as they fit.
        let across = ((w + gap) / (164.0 * dp)).floor().clamp(2.0, 4.0) as usize;
        let given = awards(&s);
        let rows = given.len().div_ceil(across) as f32;
        let fun = self.fun(&s);
        let heights = [
            206.0,
            104.0 * if across == 4 { 1.0 } else { 2.0 } + if across == 4 { 0.0 } else { 12.0 },
            282.0,
            196.0,
            212.0,
            if s.top.is_empty() { 0.0 } else { 60.0 + 68.0 * s.top.len() as f32 },
            172.0,
            60.0 + 44.0 * fun.len() as f32,
            32.0 + rows * 132.0 + (rows - 1.0) * 12.0,
        ];
        let all: f32 = heights.iter().filter(|h| **h > 0.0).map(|h| h * dp + gap).sum();
        let sc = &mut self.scroll[4];
        sc.max = (all + 16.0 * dp - (self.h - self.bottom - top)).max(0.0);
        sc.by(0.0);
        let mut y = top + 4.0 * dp - sc.y;
        for (i, h) in heights.iter().enumerate() {
            let r = Rect::new(x, y, w, h * dp);
            if *h == 0.0 {
                continue;
            }
            y += r.h + gap;
            if r.y > self.h || r.y + r.h < top {
                continue;
            }
            match i {
                0 => self.stats_hero(p, r, &s, grow),
                1 => self.stats_tiles(p, r, &s, grow, if across == 4 { 4 } else { 2 }),
                2 => self.stats_chart(p, r, &s, grow),
                3 => self.stats_calendar(p, r, &s),
                4 => self.stats_clock(p, r, &s, grow),
                5 => self.stats_top(p, r, &s, grow),
                6 => self.stats_library(p, r, &s, grow),
                7 => {
                    let r = card(p, r, tr("Did you know?"), dp);
                    for (i, (icon, color, text)) in fun.iter().enumerate() {
                        let cy = r.y + (i as f32 * 44.0 + 20.0) * dp;
                        p.icon(*icon, r.x + 12.0 * dp, cy, 22.0 * dp, *color);
                        let lines = p.fonts.wrap(text, 14.0 * dp, r.w - 40.0 * dp, 2);
                        let first = if lines.len() > 1 { -4.0 } else { 5.0 };
                        for (n, line) in lines.iter().enumerate() {
                            p.text(line, 14.0 * dp, r.x + 40.0 * dp, cy + (first + n as f32 * 18.0) * dp, ink::text());
                        }
                    }
                }
                _ => self.stats_awards(p, r, &given, across, grow),
            }
        }
        self.scroll_bar(p, 4, Rect::new(0.0, top, self.w, self.h - self.bottom - top));
        self.bar(p, tr("Statistics"), true);
        self.stats = Some((s, since));
    }

    /// Time, level and how far the next one is.
    fn stats_hero(&mut self, p: &mut Painter, r: Rect, s: &Stats, grow: f32) {
        let dp = self.dp;
        let (back, front) = (ink::primary_box(), ink::on_primary_box());
        p.round_rect(r, 24.0 * dp, back);
        let soft = mix(back, front, 36);
        // The level in a ring at the right.
        let (level, have, need) = s.level();
        let part = have as f32 / need as f32;
        let (cx, cy, radius) = (r.x + r.w - 62.0 * dp, r.y + 66.0 * dp, 42.0 * dp);
        p.ring(cx, cy, radius, 7.0 * dp, soft, 1.0);
        p.ring(cx, cy, radius, 7.0 * dp, front, part * grow);
        p.fonts.bold = true;
        p.centered(&level.to_string(), 27.0 * dp, Rect::new(cx - 30.0 * dp, cy - 21.0 * dp, 60.0 * dp, 30.0 * dp), front);
        p.fonts.bold = false;
        p.centered(tr("level"), 11.5 * dp, Rect::new(cx - 30.0 * dp, cy + 6.0 * dp, 60.0 * dp, 16.0 * dp), front);

        let (x, room) = (r.x + 20.0 * dp, r.w - 148.0 * dp);
        p.icon(Icon::Timer, x + 9.0 * dp, r.y + 29.0 * dp, 18.0 * dp, front);
        let label = p.fonts.fit(tr("Time spent reading"), 14.0 * dp, room - 26.0 * dp);
        p.text(&label, 14.0 * dp, x + 26.0 * dp, r.y + 34.0 * dp, front);
        let big = time((s.secs as f32 * grow) as u64);
        let mut size = 36.0 * dp;
        p.fonts.bold = true;
        let whole = p.fonts.width(&time(s.secs), size);
        size *= (room / whole.max(1.0)).min(1.0);
        p.text(&big, size, x, r.y + 80.0 * dp, front);
        p.fonts.bold = false;
        let note = if s.untimed >= 1800 {
            fill("and about {} before it was counted", &[&time(s.untimed / 1800 * 1800)])
        } else {
            match s.days.values().filter(|d| d.secs > 0).count() as u64 {
                0 => tr("Counted from now on").to_string(),
                n => fill("{} on a day of reading", &[&time(s.days.values().map(|d| d.secs).sum::<u64>() / n)]),
            }
        };
        for (i, line) in p.fonts.wrap(&note, 13.0 * dp, room, 2).iter().enumerate() {
            p.text(line, 13.0 * dp, x, r.y + (104.0 + i as f32 * 17.0) * dp, front);
        }
        let y = r.y + r.h - 46.0 * dp;
        p.strong(rank(level), 16.0 * dp, x, y, front);
        let left = fill("{} to level {}", &[&count((need - have) as usize, PAGES), &(level + 1)]);
        right(p, &left, 13.0 * dp, r.x + r.w - 20.0 * dp, y, front);
        track(p, Rect::new(x, y + 14.0 * dp, r.w - 40.0 * dp, 8.0 * dp), part * grow, soft, front);
    }

    fn stats_tiles(&mut self, p: &mut Painter, r: Rect, s: &Stats, grow: f32, across: usize) {
        let dp = self.dp;
        let gap = 12.0 * dp;
        let w = (r.w - gap * (across as f32 - 1.0)) / across as f32;
        let up = |n: u64| group((n as f32 * grow).round() as u64);
        let days = |n: i64| count(n.max(0) as usize, DAYS);
        let streak = if s.streak == 0 { tr("Read today to start one").to_string() } else { tr("in a row, keep going!").into() };
        let pages = if s.about { format!("≈ {}", up(s.pages)) } else { up(s.pages) };
        let today = s.days.get(&s.today).copied().unwrap_or_default();
        let tiles = [
            (Icon::Fire, FIRE, days(s.streak), streak),
            (Icon::Trophy, GOLD, days(s.best_streak), tr("the longest streak").into()),
            (Icon::DoneAll, GRASS, up(s.chapters as u64), fill("chapters read, {} today", &[&today.chapters])),
            (Icon::Book, NIGHT, pages, fill("pages read, {} today", &[&group(today.pages)])),
        ];
        for (i, (icon, color, value, label)) in tiles.into_iter().enumerate() {
            let c = Rect::new(r.x + (i % across) as f32 * (w + gap), r.y + (i / across) as f32 * (104.0 * dp + gap), w, 104.0 * dp);
            p.round_rect(c, 18.0 * dp, ink::card());
            p.circle(c.x + 30.0 * dp, c.y + 30.0 * dp, 16.0 * dp, mix(ink::card(), color, 56));
            p.icon(icon, c.x + 30.0 * dp, c.y + 30.0 * dp, 20.0 * dp, color);
            p.fonts.bold = true;
            let room = c.w - 66.0 * dp;
            let size = 21.0 * dp * (room / p.fonts.width(&value, 21.0 * dp).max(1.0)).min(1.0);
            p.text(&value, size, c.x + 54.0 * dp, c.y + 37.0 * dp, ink::text());
            p.fonts.bold = false;
            for (n, line) in p.fonts.wrap(&label, 13.0 * dp, c.w - 28.0 * dp, 2).iter().enumerate() {
                p.text(line, 13.0 * dp, c.x + 14.0 * dp, c.y + (68.0 + n as f32 * 17.0) * dp, ink::dim());
            }
        }
    }

    /// Bars of the last week, month or year.
    fn stats_chart(&mut self, p: &mut Painter, r: Rect, s: &Stats, grow: f32) {
        let dp = self.dp;
        p.round_rect(r, 18.0 * dp, ink::card());
        // Which period, as three buttons in one.
        let names = [tr("Week"), tr("Month"), tr("Year")];
        let whole = Rect::new(r.x + 14.0 * dp, r.y + 14.0 * dp, r.w - 28.0 * dp, 36.0 * dp);
        p.round_rect(whole, 18.0 * dp, ink::high());
        let third = whole.w / 3.0;
        for (i, name) in names.iter().enumerate() {
            let b = Rect::new(whole.x + i as f32 * third, whole.y, third, whole.h);
            let on = self.period == i as u8;
            if on {
                p.round_rect(b.inset(3.0 * dp), 15.0 * dp, ink::primary());
            }
            p.fonts.bold = on;
            p.centered(name, 13.5 * dp, b, if on { ink::on_primary() } else { ink::dim() });
            p.fonts.bold = false;
            self.hits.push((b, Cmd::Period(i as u8), None));
        }
        let (bars, before) = period(s, self.period);
        let sum = bars.iter().fold(Day::default(), |a, b| Day {
            secs: a.secs + b.1.secs,
            pages: a.pages + b.1.pages,
            chapters: a.chapters + b.1.chapters,
        });
        // Pages are known for longer than the time is.
        let timed = sum.secs >= 60 && self.period < 2;
        let of = |d: &Day| if timed { d.secs } else { d.pages };
        let total = if timed { time(sum.secs) } else { count(sum.pages as usize, PAGES) };
        let y = r.y + 82.0 * dp;
        p.strong(&total, 21.0 * dp, r.x + 18.0 * dp, y, ink::text());
        let read = chapters(sum.chapters as usize);
        p.text(&read, 13.0 * dp, r.x + 18.0 * dp, y + 20.0 * dp, ink::dim());
        if of(&before) > 0 && of(&sum) > 0 {
            let change = (of(&sum) as f64 / of(&before) as f64 - 1.0) * 100.0;
            let up = change >= 0.0;
            let (text, color) = if change > 900.0 { (tr("much more").to_string(), GRASS) } else {
                (format!("{:.0}%", change.abs()), if up { GRASS } else { FIRE })
            };
            let width = right(p, &text, 15.0 * dp, r.x + r.w - 18.0 * dp, y - 2.0 * dp, color);
            p.icon(if up { Icon::Up } else { Icon::ArrowDown }, r.x + r.w - 28.0 * dp - width, y - 7.0 * dp, 16.0 * dp, color);
            right(p, tr("than the time before"), 12.0 * dp, r.x + r.w - 18.0 * dp, y + 20.0 * dp, ink::faint());
        }
        let most = bars.iter().map(|b| of(&b.1)).max().unwrap_or(0).max(1);
        let (base, high) = (r.y + r.h - 34.0 * dp, 110.0 * dp);
        let step = (r.w - 28.0 * dp) / bars.len() as f32;
        let wide = (step * 0.62).min(38.0 * dp);
        for part in [0.5, 1.0] {
            p.shade(Rect::new(r.x + 18.0 * dp, base - high * part, r.w - 36.0 * dp, 1.0), ink::line(), 0.5);
        }
        for (i, (name, d, now)) in bars.iter().enumerate() {
            let cx = r.x + 14.0 * dp + (i as f32 + 0.5) * step;
            let h = (high * of(d) as f32 / most as f32 * grow).max(if of(d) > 0 { 4.0 * dp } else { 2.0 * dp });
            let color = match (of(d) > 0, *now) {
                (false, _) => ink::line(),
                (_, true) => ink::primary(),
                _ => mix(ink::card(), ink::primary(), 150),
            };
            p.round_rect(Rect::new(cx - wide / 2.0, base - h, wide, h), (5.0 * dp).min(wide / 2.0), color);
            let room = Rect::new(cx - step.max(24.0 * dp) / 2.0, base + 6.0 * dp, step.max(24.0 * dp), 18.0 * dp);
            p.centered(name, 11.5 * dp, room, if *now { ink::text() } else { ink::faint() });
        }
    }

    /// A square for each day of the last months.
    fn stats_calendar(&mut self, p: &mut Painter, r: Rect, s: &Stats) {
        let dp = self.dp;
        let n = s.days.range(s.today - 364..).count();
        let c = card(p, r, &fill("{} with reading in a year", &[&count(n, DAYS)]), dp);
        let (cell, names) = (16.0 * dp, 26.0 * dp);
        let weeks = (((c.w - names) / cell) as i64).min(53);
        let monday = s.today - weekday(s.today) as i64;
        let mut pages: Vec<u64> = s.days.range(monday - (weeks - 1) * 7..).map(|d| d.1.pages.max(1)).collect();
        pages.sort_unstable();
        // Four shades, by quarters of the days there are.
        let bound = |q: usize| pages.get(pages.len() * q / 4).copied().unwrap_or(u64::MAX);
        let bounds = [bound(1), bound(2), bound(3)];
        for i in [0, 2, 4, 6] {
            p.text(tr(WEEKDAYS[i]), 10.0 * dp, c.x, c.y + 14.0 * dp + i as f32 * cell + 11.0 * dp, ink::faint());
        }
        let mut last = usize::MAX;
        let mut free = 0.0;
        for week in 0..weeks {
            let first = monday - (weeks - 1 - week) * 7;
            let x = c.x + names + week as f32 * cell;
            let month = date(first).1;
            if month != last {
                last = month;
                let name = tr(MONTHS[month - 1]);
                let width = p.fonts.width(name, 10.0 * dp);
                if x >= free && x + width <= c.x + c.w {
                    p.text(name, 10.0 * dp, x, c.y + 8.0 * dp, ink::faint());
                    free = x + width + 6.0 * dp;
                }
            }
            for i in 0..7 {
                if first + i > s.today {
                    break;
                }
                let color = match s.days.get(&(first + i)) {
                    None => ink::high(),
                    Some(d) => {
                        let shade = bounds.iter().filter(|b| d.pages.max(1) >= **b).count();
                        mix(ink::card(), ink::primary(), [80, 135, 190, 256][shade])
                    }
                };
                let q = Rect::new(x, c.y + 14.0 * dp + i as f32 * cell, cell - 3.0 * dp, cell - 3.0 * dp);
                p.round_rect(q, 3.0 * dp, color);
            }
        }
    }

    /// The hours of the day.
    fn stats_clock(&mut self, p: &mut Painter, r: Rect, s: &Stats, grow: f32) {
        let dp = self.dp;
        let c = card(p, r, tr("Time of day"), dp);
        let parts = [
            (s.pages_at(0..5), Icon::Moon, NIGHT, tr("You are a night owl")),
            (s.pages_at(5..11), Icon::Twilight, GOLD, tr("You are an early bird")),
            (s.pages_at(11..17), Icon::Sun, GOLD, tr("You read by daylight")),
            (s.pages_at(17..24), Icon::Moon, NIGHT, tr("Evenings are for manga")),
        ];
        let (_, icon, color, text) = parts.into_iter().max_by_key(|x| x.0).unwrap();
        let most = s.hours.iter().copied().max().unwrap_or(0).max(1);
        let peak = s.hours.iter().position(|h| *h == most).unwrap_or(0);
        p.icon(icon, c.x + 11.0 * dp, c.y + 9.0 * dp, 22.0 * dp, color);
        let text = p.fonts.fit(text, 15.0 * dp, c.w - 130.0 * dp);
        p.text(&text, 15.0 * dp, c.x + 32.0 * dp, c.y + 14.0 * dp, ink::text());
        right(p, &fill("most at {}:00", &[&peak]), 13.0 * dp, c.x + c.w, c.y + 14.0 * dp, ink::dim());
        let (base, high) = (c.y + c.h - 18.0 * dp, 86.0 * dp);
        let step = c.w / 24.0;
        for (i, n) in s.hours.iter().enumerate() {
            let color = match i {
                0..=4 | 21..=23 => NIGHT,
                5..=10 => GOLD,
                11..=16 => GRASS,
                _ => FIRE,
            };
            let h = (high * *n as f32 / most as f32 * grow).max(3.0 * dp);
            let bar = Rect::new(c.x + i as f32 * step + step * 0.15, base - h, step * 0.7, h);
            p.round_rect(bar, (4.0 * dp).min(step * 0.35), if *n == 0 { ink::line() } else { color });
            if i % 6 == 0 {
                p.text(&format!("{i}:00"), 11.0 * dp, bar.x, base + 16.0 * dp, ink::faint());
            }
        }
    }

    fn stats_top(&mut self, p: &mut Painter, r: Rect, s: &Stats, grow: f32) {
        let dp = self.dp;
        let c = card(p, r, tr("Most read titles"), dp);
        let timed = s.top.iter().all(|t| t.secs >= 60);
        let of = |t: &crate::stats::Top| if timed { t.secs } else { t.chapters as u64 };
        let most = s.top.iter().map(of).max().unwrap_or(0).max(1);
        for (i, t) in s.top.iter().enumerate() {
            let y = c.y + i as f32 * 68.0 * dp;
            let place = Rect::new(c.x - 4.0 * dp, y, 24.0 * dp, 56.0 * dp);
            let color = [GOLD, hex(0x9aa3b2), hex(0xb9774a)].get(i).copied().unwrap_or(ink::faint());
            p.fonts.bold = true;
            p.centered(&(i + 1).to_string(), 18.0 * dp, place, color);
            p.fonts.bold = false;
            self.cover(p, &t.path, Rect::new(c.x + 26.0 * dp, y, 40.0 * dp, 56.0 * dp), 6.0 * dp);
            let (x, room) = (c.x + 80.0 * dp, c.w - 80.0 * dp);
            let title = p.fonts.fit(&t.title, 15.0 * dp, room);
            p.strong(&title, 15.0 * dp, x, y + 15.0 * dp, ink::text());
            let read = chapters(t.chapters);
            let detail = if t.secs >= 60 { format!("{}  ·  {read}", time(t.secs)) } else { read };
            p.text(&detail, 13.0 * dp, x, y + 34.0 * dp, ink::dim());
            let part = of(t) as f32 / most as f32 * grow;
            track(p, Rect::new(x, y + 44.0 * dp, room, 6.0 * dp), part, ink::high(), ink::primary());
            if let Some(m) = self.library.iter().position(|m| m.path == t.path) {
                self.hits.push((Rect::new(r.x, y - 6.0 * dp, r.w, 68.0 * dp), Cmd::Open(m), None));
            }
        }
    }

    fn stats_library(&mut self, p: &mut Painter, r: Rect, s: &Stats, grow: f32) {
        let dp = self.dp;
        let c = card(p, r, tr("Your library"), dp);
        let part = s.read as f32 / s.all.max(1) as f32;
        let (cx, cy, radius) = (c.x + 50.0 * dp, c.y + 50.0 * dp, 48.0 * dp);
        p.ring(cx, cy, radius, 10.0 * dp, ink::high(), 1.0);
        p.ring(cx, cy, radius, 10.0 * dp, GRASS, part * grow);
        p.fonts.bold = true;
        let whole = if s.read > 0 && part < 0.01 { "<1%".to_string() } else { format!("{:.0}%", (part * 100.0 * grow).floor()) };
        p.centered(&whole, 20.0 * dp, Rect::new(cx - 36.0 * dp, cy - 18.0 * dp, 72.0 * dp, 24.0 * dp), ink::text());
        p.fonts.bold = false;
        p.centered(tr("read"), 11.5 * dp, Rect::new(cx - 36.0 * dp, cy + 5.0 * dp, 72.0 * dp, 14.0 * dp), ink::dim());
        let lines = [
            (tr("Titles"), group(s.titles as u64)),
            (tr("Finished"), group(s.finished as u64)),
            (tr("In progress"), group(s.started as u64)),
            (tr("Chapters read"), fill("{} of {}", &[&group(s.read as u64), &group(s.all as u64)])),
            (tr("Chapters on this device"), group(s.saved as u64)),
        ];
        let x = c.x + 124.0 * dp;
        for (i, (name, value)) in lines.into_iter().enumerate() {
            let y = c.y + (12.0 + i as f32 * 21.5) * dp;
            p.fonts.bold = true;
            let used = right(p, &value, 14.0 * dp, c.x + c.w, y, ink::text());
            p.fonts.bold = false;
            let name = p.fonts.fit(name, 14.0 * dp, c.x + c.w - x - used - 8.0 * dp);
            p.text(&name, 14.0 * dp, x, y, ink::dim());
        }
    }

    /// Things to wonder at, as icon, colour and text.
    fn fun(&self, s: &Stats) -> Vec<(Icon, u32, String)> {
        let mut out = Vec::new();
        // A page of a volume is about 18 cm high.
        let metres = s.pages as f64 * 0.18;
        let high = [(8849.0, tr("Everest")), (2061.0, tr("Hoverla")), (330.0, tr("the Eiffel Tower")), (93.0, tr("the Statue of Liberty"))];
        if let Some((height, name)) = high.into_iter().find(|h| metres >= h.0) {
            let length = if metres >= 1000.0 { fill("{} km", &[&format!("{:.1}", metres / 1000.0)]) } else { fill("{} m", &[&(metres as u64)]) };
            let times = format!("{:.1}", metres / height);
            out.push((Icon::Mountain, GRASS, fill("Your pages end to end make {}: {} times {}", &[&length, &times, &name])));
        }
        let whole = s.secs + s.untimed;
        if whole >= 4 * 3600 {
            out.push((Icon::Movie, NIGHT, fill("In the time you read, {} films of two hours fit", &[&group(whole / 7200)])));
        }
        if let Some((d, n)) = s.best(|d| d.chapters).filter(|b| b.1 > 1) {
            out.push((Icon::Bolt, FIRE, fill("Your biggest day was {}: {}", &[&day(d), &chapters(n as usize)])));
        }
        if let Some((d, n)) = s.best(|d| d.secs).filter(|b| b.1 >= 600) {
            out.push((Icon::Timer, GOLD, fill("You read longest on {}: {}", &[&day(d), &time(n)])));
        }
        let week = s.week();
        let best = (0..7).max_by_key(|i| week[*i]).unwrap_or(0);
        if s.days.len() >= 7 {
            const ON: [&str; 7] = ["Mondays", "Tuesdays", "Wednesdays", "Thursdays", "Fridays", "Saturdays", "Sundays"];
            let share = week[best] * 100 / week.iter().sum::<u64>().max(1);
            out.push((Icon::Calendar, GRASS, fill("You read most on {}: {}% of all pages", &[&tr(ON[best]), &share])));
        }
        if let Some(pace) = s.pace {
            out.push((Icon::Speed, FIRE, fill("A page takes you {} seconds", &[&format!("{pace:.0}")])));
            let left = s.all.saturating_sub(s.read);
            if left > 0 && s.chapters > 0 {
                let secs = left as f64 * s.pages as f64 / s.chapters as f64 * pace;
                out.push((Icon::Waiting, NIGHT, fill("The rest of your library is {} of reading", &[&time(secs as u64 / 3600 * 3600 + 3600)])));
            }
        }
        if out.is_empty() {
            out.push((Icon::Book, GRASS, fill("After {} this gets interesting", &[&count(517_usize.saturating_sub(s.pages as usize).max(1), OF_PAGES)])));
        }
        out
    }

    fn stats_awards(&mut self, p: &mut Painter, r: Rect, given: &[Award], across: usize, grow: f32) {
        let dp = self.dp;
        let gap = 12.0 * dp;
        let have = given.iter().filter(|a| a.have >= a.goal).count();
        p.strong(&fill("Awards: {} of {}", &[&have, &given.len()]), 17.0 * dp, r.x + 4.0 * dp, r.y + 18.0 * dp, ink::text());
        let w = (r.w - gap * (across as f32 - 1.0)) / across as f32;
        for (i, a) in given.iter().enumerate() {
            let c = Rect::new(
                r.x + (i % across) as f32 * (w + gap),
                r.y + 32.0 * dp + (i / across) as f32 * (132.0 * dp + gap),
                w,
                132.0 * dp,
            );
            if c.y > self.h || c.y + c.h < 0.0 {
                continue;
            }
            let on = a.have >= a.goal;
            let back = if on { mix(ink::card(), a.color, 40) } else { ink::card() };
            p.round_rect(c, 18.0 * dp, back);
            let (cx, cy) = (c.x + c.w / 2.0, c.y + 34.0 * dp);
            if on {
                p.circle(cx, cy, 21.0 * dp, a.color);
                p.icon(a.icon, cx, cy, 26.0 * dp, WHITE);
            } else {
                p.circle(cx, cy, 21.0 * dp, ink::high());
                p.icon(a.icon, cx, cy, 24.0 * dp, ink::faint());
            }
            let line = |y: f32| Rect::new(c.x + 8.0 * dp, c.y + y * dp, c.w - 16.0 * dp, 18.0 * dp);
            p.fonts.bold = true;
            p.centered(a.name, 14.0 * dp, line(61.0), if on { ink::text() } else { ink::dim() });
            p.fonts.bold = false;
            let how = p.fonts.wrap(a.how, 11.5 * dp, c.w - 16.0 * dp, 2);
            for (n, text) in how.iter().enumerate() {
                p.centered(text, 11.5 * dp, line(79.0 + n as f32 * 14.0), ink::dim());
            }
            if !on {
                let part = a.have as f32 / a.goal as f32;
                let bar = Rect::new(c.x + 16.0 * dp, c.y + c.h - 15.0 * dp, c.w - 32.0 * dp, 5.0 * dp);
                let far = if a.time { format!("{} / {}", a.have / 3600, a.goal / 3600) } else { format!("{} / {}", a.have, a.goal) };
                let wide = p.fonts.width(&far, 11.0 * dp);
                let bar = Rect { w: (bar.w - wide - 8.0 * dp).max(0.0), ..bar };
                track(p, bar, part * grow, ink::high(), a.color);
                p.text(&far, 11.0 * dp, bar.x + bar.w + 8.0 * dp, bar.y + 6.0 * dp, ink::faint());
            }
        }
    }
}
