//! What has been read, how long and when, from what the store keeps.

use crate::library::{key, Manga};
use crate::store::{Day, Store};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The day, counted from 1970 where the reader is, and the hour of a time in
/// Unix seconds.
pub fn local(time: u64) -> (i64, usize) {
    let there = time as i64 + offset(time as i64);
    (there.div_euclid(86400), (there.rem_euclid(86400) / 3600) as usize)
}

/// Seconds that clocks here are ahead of UTC.
#[cfg(unix)]
fn offset(time: i64) -> i64 {
    let t = time as libc::time_t;
    // SAFETY: both point to values of this function.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() { 0 } else { tm.tm_gmtoff as i64 }
    }
}

#[cfg(windows)]
fn offset(_: i64) -> i64 {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocalTime(time: *mut [u16; 8]);
        fn GetSystemTime(time: *mut [u16; 8]);
    }
    let (mut here, mut utc) = ([0u16; 8], [0u16; 8]);
    // SAFETY: a SYSTEMTIME is eight 16-bit numbers.
    unsafe {
        GetLocalTime(&mut here);
        GetSystemTime(&mut utc);
    }
    // Year, month, day of the week, day, hour, minute.
    let minutes = |t: [u16; 8]| (number(t[0] as i64, t[1] as i64, t[3] as i64) * 24 + t[4] as i64) * 60 + t[5] as i64;
    // Quarters of an hour, should a minute pass in between.
    ((minutes(here) - minutes(utc)) as f64 / 15.0).round() as i64 * 900
}

/// Year, month and day of the month of a day since 1970.
pub fn date(day: i64) -> (i64, usize, usize) {
    // Counted in eras of 400 years that start in March.
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month as usize, (doy - (153 * mp + 2) / 5 + 1) as usize)
}

/// The opposite of `date`.
pub fn number(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// 0 for Monday.
pub fn weekday(day: i64) -> usize {
    (day + 3).rem_euclid(7) as usize
}

/// A title by how much of it was read.
#[derive(Clone, Debug, PartialEq)]
pub struct Top {
    pub path: PathBuf,
    pub title: String,
    pub secs: u64,
    pub chapters: usize,
}

#[derive(Clone, Default, Debug)]
pub struct Stats {
    pub today: i64,
    /// Days on which something was read.
    pub days: BTreeMap<i64, Day>,
    /// Pages by the hour of the day.
    pub hours: [u64; 24],
    /// Time measured here or in Mihon, and a guess for what was read before.
    pub secs: u64,
    pub untimed: u64,
    pub chapters: usize,
    pub pages: u64,
    /// Whether some pages were never counted, as with chapters read in Mihon.
    pub about: bool,
    /// Seconds a page takes, once that is known.
    pub pace: Option<f64>,
    pub streak: i64,
    pub best_streak: i64,
    // The library.
    pub titles: usize,
    pub started: usize,
    pub finished: usize,
    pub all: usize,
    pub read: usize,
    pub saved: usize,
    pub top: Vec<Top>,
}

/// Pages of a chapter when nothing is known.
const USUAL: u64 = 20;

impl Stats {
    pub fn new(store: &Store, library: &[Manga], now: u64) -> Stats {
        let mut s = Stats { today: local(now).0, days: store.days.clone(), hours: store.hours, ..Stats::default() };
        let known: Vec<u64> = store.chapters.values().map(|p| p.total as u64).filter(|n| *n > 0).collect();
        let usual = if known.len() < 10 { USUAL } else { known.iter().sum::<u64>() / known.len() as u64 };
        // What was read before days were counted, by when it was last open.
        let first = store.days.keys().next().copied();
        let mut old: BTreeMap<i64, Day> = BTreeMap::new();
        for p in store.chapters.values() {
            let pages = match (p.read, p.total) {
                (true, 0) => {
                    s.about = true;
                    usual
                }
                (true, n) => n as u64,
                (false, _) if p.page > 0 || p.time > 0 => p.page as u64 + 1,
                _ => 0,
            };
            s.chapters += usize::from(p.read);
            s.pages += pages;
            if p.time > 0 && pages > 0 {
                let (day, hour) = local(p.time);
                if day <= s.today && (!store.days.contains_key(&day) || Some(day) == first) {
                    let d = old.entry(day).or_default();
                    d.pages += pages;
                    d.chapters += u64::from(p.read);
                    if Some(day) != first {
                        s.hours[hour] += pages;
                    }
                }
            }
        }
        for (day, o) in old {
            let d = s.days.entry(day).or_default();
            (d.pages, d.chapters) = (d.pages.max(o.pages), d.chapters.max(o.chapters));
        }
        s.days.retain(|day, d| *day <= s.today && *d != Day::default());

        let (timed, counted) = store.days.values().fold((0, 0), |sum, d| (sum.0 + d.secs, sum.1 + d.pages));
        s.pace = (counted >= 30 && timed > 0).then(|| timed as f64 / counted as f64);
        let brought: u64 = store.spent.values().map(|t| t.brought).sum();
        s.secs = store.spent.values().map(|t| t.secs).sum::<u64>() + brought;
        // Ten seconds a page is a usual pace.
        let before = s.pages.saturating_sub(counted) as f64 * s.pace.unwrap_or(10.0).clamp(4.0, 40.0);
        s.untimed = (before as u64).saturating_sub(brought);

        let mut run = 0;
        let mut last = None;
        for day in s.days.keys() {
            run = if last == Some(day - 1) { run + 1 } else { 1 };
            s.best_streak = s.best_streak.max(run);
            last = Some(*day);
        }
        // Today is not over yet, so yesterday will do.
        s.streak = if last.is_some_and(|d| d >= s.today - 1) { run } else { 0 };

        for m in library {
            let read = m.chapters.iter().filter(|c| store.progress(&key(&c.path)).read).count();
            let secs = store.spent.get(&key(&m.path)).map_or(0, |t| t.secs + t.brought);
            // What was taken out of the history is not to be seen here either.
            let known = m.chapters.iter().any(|c| store.progress(&key(&c.path)).time > 0);
            if known && (read > 0 || secs >= 60) {
                s.top.push(Top { path: m.path.clone(), title: m.title.clone(), secs, chapters: read });
            }
            if m.online.as_ref().is_some_and(|o| !o.kept) {
                continue;
            }
            s.titles += 1;
            s.all += m.chapters.len();
            s.read += read;
            s.saved += m.chapters.iter().filter(|c| c.file.is_some()).count();
            let open = |c: &crate::library::Chapter| store.progress(&key(&c.path)).started();
            if read > 0 && read == m.chapters.len() {
                s.finished += 1;
            } else if m.chapters.iter().any(open) {
                s.started += 1;
            }
        }
        // Few minutes say less than many chapters read before.
        let pace = s.pace.unwrap_or(10.0) * usual as f64;
        let weight = |t: &Top| t.secs.max((t.chapters as f64 * pace) as u64);
        s.top.sort_by(|a, b| weight(b).cmp(&weight(a)).then_with(|| a.title.cmp(&b.title)));
        s.top.truncate(5);
        // Then as the page shows them: by time if all have some.
        let timed = s.top.iter().all(|t| t.secs >= 60);
        s.top.sort_by_key(|t| std::cmp::Reverse(if timed { t.secs } else { t.chapters as u64 }));
        s
    }

    pub fn empty(&self) -> bool {
        self.days.is_empty() && self.chapters == 0 && self.secs == 0
    }

    /// Everything read from day `from` to before `to`.
    pub fn between(&self, from: i64, to: i64) -> Day {
        self.days.range(from..to).fold(Day::default(), |s, (_, d)| Day {
            secs: s.secs + d.secs,
            pages: s.pages + d.pages,
            chapters: s.chapters + d.chapters,
        })
    }

    /// The level, pages since it was reached, and pages it takes.
    pub fn level(&self) -> (u64, u64, u64) {
        // Every level takes 100 pages more than the one before.
        let start = |n: u64| 50 * n * (n - 1);
        let n = (1..).find(|n| start(n + 1) > self.pages).unwrap_or(1);
        (n, self.pages - start(n), 100 * n)
    }

    /// The day with most of something.
    pub fn best(&self, of: impl Fn(&Day) -> u64) -> Option<(i64, u64)> {
        let best = self.days.iter().map(|(day, d)| (*day, of(d))).filter(|d| d.1 > 0);
        best.max_by_key(|d| (d.1, d.0))
    }

    /// Pages by the day of the week, from Monday.
    pub fn week(&self) -> [u64; 7] {
        let mut out = [0; 7];
        self.days.iter().for_each(|(day, d)| out[weekday(*day)] += d.pages);
        out
    }

    pub fn pages_at(&self, hours: std::ops::Range<usize>) -> u64 {
        self.hours[hours].iter().sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Progress;

    #[test]
    fn days_have_dates() {
        assert_eq!((date(0), weekday(0)), ((1970, 1, 1), 3));
        assert_eq!((date(20_814), weekday(20_814)), ((2026, 12, 27), 6));
        assert_eq!(date(number(2024, 2, 29)), (2024, 2, 29));
        assert!((-800..40_000).all(|d| {
            let (y, m, day) = date(d);
            number(y, m as i64, day as i64) == d
        }));
    }

    #[test]
    fn reading_adds_up() {
        let mut store = Store::load(None);
        let now = 1_790_000_000;
        let today = local(now).0;
        let ago = |days: u64| now - days * 86400;
        let read = |total, time| Progress { page: 0, total, read: true, time };
        // Before days were counted: three in a row, then a break.
        store.set_progress("/a/1", read(10, ago(12)));
        store.set_progress("/a/2", read(20, ago(11)));
        store.set_progress("/a/3", read(30, ago(10)));
        store.set_progress("/a/4", read(0, 0));
        store.set_progress("/a/5", Progress { page: 4, total: 9, read: false, time: ago(1) });
        store.spend("/a", 600, now);
        store.count_pages(60, now);
        store.count_chapter(now);
        let s = Stats::new(&store, &[], now);
        assert_eq!((s.chapters, s.pages, s.about), (4, 10 + 20 + 30 + 20 + 5, true));
        assert_eq!((s.streak, s.best_streak), (2, 3));
        assert_eq!(s.days[&today], Day { secs: 600, pages: 60, chapters: 1 });
        assert_eq!(s.days[&(today - 10)], Day { secs: 0, pages: 30, chapters: 1 });
        assert_eq!((s.secs, s.pace), (600, Some(10.0)));
        assert_eq!(s.untimed, 250);
        assert_eq!(s.between(today - 12, today - 10).pages, 30);
        assert_eq!(s.best(|d| d.pages), Some((today, 60)));
        assert_eq!(s.hours.iter().sum::<u64>(), 60 + 65);
        assert_eq!(s.level(), (1, 85, 100));
        assert_eq!(Stats { pages: 300, ..Stats::default() }.level(), (3, 0, 300));
        assert!(Stats::new(&Store::load(None), &[], now).empty());
        // A day without reading ends it.
        assert_eq!(Stats::new(&store, &[], now + 2 * 86400).streak, 0);
    }
}
