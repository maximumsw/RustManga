//! Reading progress and settings, kept in one small text file inside the
//! app's private folder.

use crate::loader::Download;
use crate::shelf::Shelf;
use crate::source::{self, Site};
use crate::stats::local;
use crate::web;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    RightToLeft,
    LeftToRight,
    Strip,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::RightToLeft => "Right to left",
            Mode::LeftToRight => "Left to right",
            Mode::Strip => "Long strip",
        }
    }

    pub fn next(self) -> Mode {
        match self {
            Mode::RightToLeft => Mode::LeftToRight,
            Mode::LeftToRight => Mode::Strip,
            Mode::Strip => Mode::RightToLeft,
        }
    }

    fn code(self) -> &'static str {
        match self {
            Mode::RightToLeft => "rtl",
            Mode::LeftToRight => "ltr",
            Mode::Strip => "strip",
        }
    }

    fn parse(s: &str) -> Option<Mode> {
        [Mode::RightToLeft, Mode::LeftToRight, Mode::Strip].into_iter().find(|m| m.code() == s)
    }
}

/// How pages are shown when the window is wide enough for two.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spread {
    /// Side by side, with the first page (usually a cover) alone.
    Cover,
    /// Side by side from the first page on.
    Pairs,
    Single,
}

impl Spread {
    const ALL: [Spread; 3] = [Spread::Cover, Spread::Pairs, Spread::Single];

    pub fn label(self) -> &'static str {
        match self {
            Spread::Cover => "Two pages, cover alone",
            Spread::Pairs => "Two pages",
            Spread::Single => "One page",
        }
    }

    pub fn next(self) -> Spread {
        Spread::ALL[(self as usize + 1) % 3]
    }

    fn code(self) -> &'static str {
        match self {
            Spread::Cover => "cover",
            Spread::Pairs => "pairs",
            Spread::Single => "single",
        }
    }

    fn parse(s: &str) -> Option<Spread> {
        Spread::ALL.into_iter().find(|m| m.code() == s)
    }
}

/// How the reader looks and reacts, for all titles.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    /// Cut off plain white or black margins.
    pub crop: bool,
    /// 0 black, 1 grey, 2 white.
    pub background: u8,
    /// Space between pages of the long strip.
    pub gap: bool,
    /// Width of the long strip, in tenths of the window: 7 to 10.
    pub width: u8,
    pub counter: bool,
    /// Keep the screen on while reading.
    pub awake: bool,
    /// 0 as usual, 1 the other way round, 2 taps only show the menu.
    pub taps: u8,
    /// Darkening of the pages, in tenths: 0 to 6.
    pub dim: u8,
    /// Volume keys turn pages (Android).
    pub volume: bool,
    /// How fast pages go by themselves, 1 to 9.
    pub pace: u8,
}

impl Default for Look {
    fn default() -> Look {
        Look { crop: false, background: 0, gap: false, width: 10, counter: true, awake: true, taps: 0, dim: 0, volume: false, pace: 4 }
    }
}

impl Look {
    /// How long a screenful is shown when pages go by themselves.
    pub fn seconds(&self) -> f64 {
        40.0 / f64::from(self.pace)
    }

    fn code(&self) -> String {
        let b = |v: bool| v as u8;
        let (c, g, n, a, v) = (b(self.crop), b(self.gap), b(self.counter), b(self.awake), b(self.volume));
        format!("{c} {} {g} {} {n} {a} {} {} {v} {}", self.background, self.width, self.taps, self.dim, self.pace)
    }

    fn parse(code: &str) -> Look {
        let mut l = Look::default();
        let f: Vec<u8> = code.split(' ').map(|v| v.parse().unwrap_or(u8::MAX)).collect();
        let get = |i: usize, most: u8| f.get(i).copied().filter(|v| *v <= most);
        let flag = |i: usize, old: bool| get(i, 1).map_or(old, |v| v == 1);
        l.crop = flag(0, l.crop);
        l.background = get(1, 2).unwrap_or(l.background);
        l.gap = flag(2, l.gap);
        l.width = get(3, 10).filter(|w| *w >= 7).unwrap_or(l.width);
        l.counter = flag(4, l.counter);
        l.awake = flag(5, l.awake);
        l.taps = get(6, 2).unwrap_or(l.taps);
        l.dim = get(7, 6).unwrap_or(l.dim);
        l.volume = flag(8, l.volume);
        l.pace = get(9, 9).filter(|p| *p > 0).unwrap_or(l.pace);
        l
    }
}

/// What the library shows, in what order and how, as Mihon's library sheet.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shelving {
    /// Two bits for each of `FILTERS`: 0 any, 1 only these, 2 all but these.
    pub filters: u16,
    /// One of `SORTS`, and whether from the largest or latest.
    pub sort: u8,
    pub descending: bool,
    /// 0 compact grid, 1 comfortable grid (titles under covers), 2 list.
    pub display: u8,
    /// Covers in a row; 0 picks by the width.
    pub columns: u8,
    /// `BADGE_…` bits.
    pub badges: u8,
}

/// Filters of the library, by their place in `Shelving::filters`.
pub const FILTERS: [&str; 5] = ["Downloaded", "Unread", "Started", "Bookmarked", "From sites"];
pub const SORTS: [&str; 5] = ["Alphabetically", "Last read", "Latest chapter", "Unread chapters", "Total chapters"];
pub const BADGE_UNREAD: u8 = 1;
pub const BADGE_DOWNLOADED: u8 = 2;
pub const BADGE_LANGUAGE: u8 = 4;
pub const BADGE_LOCAL: u8 = 8;
pub const CONTINUE_BUTTON: u8 = 16;
pub const TAB_COUNTS: u8 = 32;

impl Default for Shelving {
    fn default() -> Shelving {
        let badges = BADGE_UNREAD | BADGE_DOWNLOADED | CONTINUE_BUTTON | TAB_COUNTS;
        Shelving { filters: 0, sort: 0, descending: false, display: 0, columns: 0, badges }
    }
}

impl Shelving {
    /// 0 any, 1 only, 2 all but, for filter `i`.
    pub fn filter(&self, i: usize) -> u8 {
        (self.filters >> (i * 2)) as u8 & 3
    }

    /// Any, only, all but, and any again, as Mihon's three-way boxes.
    pub fn next_filter(&mut self, i: usize) {
        let v = (self.filter(i) + 1) % 3;
        self.filters = self.filters & !(3 << (i * 2)) | (v as u16) << (i * 2);
    }

    pub fn has(&self, badge: u8) -> bool {
        self.badges & badge != 0
    }

    fn code(&self) -> String {
        let s = self;
        format!("{} {} {} {} {} {}", s.filters, s.sort, s.descending as u8, s.display, s.columns, s.badges)
    }

    fn parse(code: &str) -> Shelving {
        let d = Shelving::default();
        let f: Vec<u16> = code.split(' ').map(|v| v.parse().unwrap_or(u16::MAX)).collect();
        let get = |i: usize, most: u16| f.get(i).copied().filter(|v| *v <= most);
        Shelving {
            filters: get(0, 0x3ff).unwrap_or(d.filters),
            sort: get(1, SORTS.len() as u16 - 1).map_or(d.sort, |v| v as u8),
            descending: get(2, 1).map_or(d.descending, |v| v == 1),
            display: get(3, 2).map_or(d.display, |v| v as u8),
            columns: get(4, 10).map_or(d.columns, |v| v as u8),
            badges: get(5, 255).map_or(d.badges, |v| v as u8),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Progress {
    pub page: usize,
    pub total: usize,
    pub read: bool,
    /// Unix seconds of the last visit, 0 if never opened.
    pub time: u64,
}

impl Progress {
    /// Whether any of the chapter was read, though it may be out of the history.
    pub fn started(&self) -> bool {
        self.read || self.page > 0 || self.time > 0
    }
}

/// What was read on one day.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Day {
    pub secs: u64,
    pub pages: u64,
    pub chapters: u64,
}

/// Seconds spent on a title, here and before that in Mihon.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Spent {
    pub secs: u64,
    pub brought: u64,
}

/// Bits of `Store::chapter_view`.
pub const UNREAD: u8 = 1;
pub const SAVED: u8 = 2;
pub const MARKED: u8 = 4;
pub const OLDEST_FIRST: u8 = 8;

pub struct Store {
    file: Option<PathBuf>,
    pub chapters: HashMap<String, Progress>,
    pub modes: HashMap<String, Mode>,
    pub default_mode: Mode,
    spreads: HashMap<String, Spread>,
    pub default_spread: Spread,
    pub shelving: Shelving,
    /// Library folder picked by the user (desktop only).
    pub folder: Option<PathBuf>,
    /// Category names in display order.
    pub categories: Vec<String>,
    /// Category names of each manga.
    members: HashMap<String, BTreeSet<String>>,
    /// Category shown in the library; `None` shows everything.
    pub shown: Option<String>,
    /// Online titles in the library.
    pub shelf: Shelf,
    /// Hours between looks for new chapters, 0 for never.
    pub check_hours: u64,
    /// Whether new chapters are downloaded as soon as they are found.
    pub fetch_new: bool,
    /// Downloads waiting, in order, and whether they wait for the user.
    pub queue: Vec<Download>,
    pub paused: bool,
    /// When the updates were last looked at.
    pub seen: u64,
    /// Version whose news were last shown; empty before 0.10.2.
    pub version: String,
    /// Whether nothing was stored yet: the app is new here.
    pub fresh: bool,
    /// Whether new versions of the app are looked for by themselves, and
    /// when that was last done.
    pub auto_update: bool,
    pub update_checked: u64,
    /// Domains of the sites shown in Browse; `None` until the user picks,
    /// which shows the sites built in.
    installed: Option<BTreeSet<String>>,
    /// Addresses of lists of sites the user added.
    pub repos: Vec<String>,
    /// Lists of sites added but not read yet.
    pub unread_lists: Vec<String>,
    /// Unix seconds of when the lists of sites were last looked at.
    pub lists_read: u64,
    /// Whether sites only for adults are listed.
    pub adult: bool,
    /// Downloads of sites not known now, as they were written.
    held: Vec<String>,
    pub look: Look,
    /// Which read chapter's download goes once a chapter is read: 0 none,
    /// 1 that one, 2 the one before it, and so on up to 5.
    pub delete_after: u8,
    /// Chapters downloaded ahead of the one being read, 0 for none.
    pub ahead: u8,
    /// Whether sites open with their latest titles.
    pub latest: bool,
    /// Whether reading leaves no traces here.
    pub incognito: bool,
    /// How often a backup is made by itself, 0 for never, and when one was.
    pub backup_hours: u64,
    pub backed_up: u64,
    /// Chapters with a bookmark, by key.
    bookmarks: BTreeSet<String>,
    /// Chapters shown on a manga's page: `UNREAD`, `SAVED`, `MARKED` and `OLDEST_FIRST`.
    pub chapter_view: u8,
    /// 0 as the system, 1 light, 2 dark, 3 black.
    pub theme: u8,
    /// 0 as the system, 1 English, 2 Ukrainian.
    pub language: u8,
    /// Whether screens and switches move.
    pub motion: bool,
    /// Languages whose sites are listed, by English name; none means all.
    pub site_languages: BTreeSet<String>,
    /// For the statistics: by day (see `stats::local`), pages by the hour, and
    /// by title.
    pub days: BTreeMap<i64, Day>,
    pub hours: [u64; 24],
    pub spent: HashMap<String, Spent>,
    dirty: bool,
}

impl Store {
    pub fn load(file: Option<PathBuf>) -> Store {
        // Titles and downloads name their sites, so these must be known first.
        let lists = file.as_ref().map(|f| f.with_file_name("sites.json"));
        let lists = lists.and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        let lists: HashMap<String, String> = serde_json::from_str(&lists).unwrap_or_default();
        for (repo, text) in &lists {
            for info in source::parse_list(text, repo).unwrap_or_default() {
                Site::add(info);
            }
        }
        for (home, key) in keys(file.as_deref()) {
            web::set_key(&home, Some(&key));
        }
        let shelf = Shelf::load(file.as_ref().map(|f| f.with_file_name("online.json")));
        let mut s = Store::empty(file, shelf);
        let text = s.file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        s.read(&text);
        s.unread_lists = s.repos.iter().filter(|r| !lists.contains_key(*r)).cloned().collect();
        s
    }

    fn empty(file: Option<PathBuf>, shelf: Shelf) -> Store {
        Store {
            file,
            shelf,
            chapters: HashMap::new(),
            modes: HashMap::new(),
            default_mode: Mode::RightToLeft,
            spreads: HashMap::new(),
            default_spread: Spread::Cover,
            shelving: Shelving::default(),
            folder: None,
            categories: Vec::new(),
            members: HashMap::new(),
            shown: None,
            check_hours: 24,
            fetch_new: false,
            queue: Vec::new(),
            paused: false,
            seen: 0,
            version: String::new(),
            fresh: false,
            auto_update: true,
            update_checked: 0,
            installed: None,
            repos: Vec::new(),
            unread_lists: Vec::new(),
            lists_read: 0,
            adult: false,
            held: Vec::new(),
            look: Look::default(),
            delete_after: 0,
            ahead: 0,
            latest: false,
            incognito: false,
            backup_hours: 168,
            backed_up: 0,
            bookmarks: BTreeSet::new(),
            chapter_view: 0,
            theme: 0,
            language: 0,
            motion: true,
            site_languages: BTreeSet::new(),
            days: BTreeMap::new(),
            hours: [0; 24],
            spent: HashMap::new(),
            dirty: false,
        }
    }

    /// Takes in what `text` wrote.
    fn read(&mut self, text: &str) {
        let s = self;
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            match f[..] {
                ["default", m] => s.default_mode = Mode::parse(m).unwrap_or(s.default_mode),
                // Before 0.12: a choice of name or last read.
                ["recent", "1"] => (s.shelving.sort, s.shelving.descending) = (1, true),
                ["shelving", code] => s.shelving = Shelving::parse(code),
                ["folder", path] => s.folder = Some(path.into()),
                ["category", name] => {
                    s.add_category(name);
                }
                ["shown", name] => s.shown = Some(name.into()),
                ["check", v] => s.check_hours = v.parse().unwrap_or(s.check_hours),
                ["fetchnew", v] => s.fetch_new = v == "1",
                ["paused", v] => s.paused = v == "1",
                ["seen", v] => s.seen = v.parse().unwrap_or(0),
                ["version", v] => s.version = v.into(),
                ["lists", at, adult] => (s.lists_read, s.adult) = (at.parse().unwrap_or(0), adult == "1"),
                ["theme", v] => s.theme = v.parse().unwrap_or(0),
                ["language", v] => s.language = v.parse().unwrap_or(0),
                ["motion", v] => s.motion = v == "1",
                ["sitelang", name] => drop(s.site_languages.insert(name.into())),
                ["autoupdate", v] => s.auto_update = v == "1",
                ["updatechecked", v] => s.update_checked = v.parse().unwrap_or(0),
                ["sites", picked] => {
                    let set = s.installed.get_or_insert_with(BTreeSet::new);
                    set.extend(picked.split(' ').filter(|d| !d.is_empty()).map(str::to_string));
                }
                ["repo", url] => s.repos.push(url.into()),
                ["look", code] => s.look = Look::parse(code),
                ["delafter", v] => s.delete_after = v.parse().unwrap_or(0).min(5),
                ["ahead", v] => s.ahead = v.parse().unwrap_or(0).min(10),
                ["latest", v] => s.latest = v == "1",
                ["incognito", v] => s.incognito = v == "1",
                ["autobackup", hours, last] => {
                    s.backup_hours = hours.parse().unwrap_or(s.backup_hours);
                    s.backed_up = last.parse().unwrap_or(0);
                }
                ["chview", v] => s.chapter_view = v.parse().unwrap_or(0),
                ["bm", key] => {
                    s.bookmarks.insert(key.into());
                }
                ["dl", site, url, title, name, id] => {
                    if let Some(site) = Site::by_domain(site) {
                        let (url, title, name, id) = (url.into(), title.into(), name.into(), id.into());
                        s.queue.push(Download { site, url, id, title, name });
                    } else {
                        s.held.push(line.to_string());
                    }
                }
                ["in", name, key] => {
                    s.members.entry(key.into()).or_default().insert(name.into());
                }
                ["spreads", v] => s.default_spread = Spread::parse(v).unwrap_or(s.default_spread),
                ["spread", v, key] => {
                    if let Some(v) = Spread::parse(v) {
                        s.spreads.insert(key.into(), v);
                    }
                }
                ["day", day, secs, pages, chapters] => {
                    let n = |v: &str| v.parse::<u64>().unwrap_or(0);
                    if let Ok(day) = day.parse() {
                        s.days.insert(day, Day { secs: n(secs), pages: n(pages), chapters: n(chapters) });
                    }
                }
                ["hours", list] => {
                    s.hours.iter_mut().zip(list.split(' ')).for_each(|(h, v)| *h = v.parse().unwrap_or(0));
                }
                ["spent", secs, brought, key] => {
                    let n = |v: &str| v.parse::<u64>().unwrap_or(0);
                    s.spent.insert(key.into(), Spent { secs: n(secs), brought: n(brought) });
                }
                ["mode", m, key] => {
                    if let Some(m) = Mode::parse(m) {
                        s.modes.insert(key.into(), m);
                    }
                }
                ["ch", page, total, read, time, key] => {
                    let n = |v: &str| v.parse::<u64>().unwrap_or(0);
                    let p = Progress {
                        page: n(page) as usize,
                        total: n(total) as usize,
                        read: read == "1",
                        time: n(time),
                    };
                    s.chapters.insert(key.into(), p);
                }
                _ => {}
            }
        }
        s.shown = s.shown.take().filter(|n| s.categories.contains(n));
        s.dirty = false;
        // A new start shows no sites until some are added.
        s.fresh = text.trim().is_empty();
        if !s.fresh && !text.lines().any(|l| l.starts_with("theme\t")) {
            // Before 0.13 the app was always dark, and stays so until told.
            s.theme = 2;
        }
        if s.installed.is_none() && s.fresh {
            s.installed = Some(BTreeSet::new());
        }
    }

    /// Adds a category, unless the name is empty or taken.
    pub fn add_category(&mut self, name: &str) -> bool {
        let name = clean(name);
        let new = !name.is_empty() && !self.categories.contains(&name);
        if new {
            self.categories.push(name);
            self.dirty = true;
        }
        new
    }

    pub fn rename_category(&mut self, from: &str, to: &str) -> bool {
        let to = clean(to);
        if to == from {
            return true;
        }
        if to.is_empty() || self.categories.contains(&to) {
            return false;
        }
        self.categories.iter_mut().filter(|c| *c == from).for_each(|c| *c = to.clone());
        for names in self.members.values_mut() {
            if names.remove(from) {
                names.insert(to.clone());
            }
        }
        if self.shown.as_deref() == Some(from) {
            self.shown = Some(to);
        }
        self.dirty = true;
        true
    }

    /// Removes a category; the manga in it stay in the library.
    pub fn delete_category(&mut self, name: &str) {
        self.categories.retain(|c| c != name);
        self.members.values_mut().for_each(|names| {
            names.remove(name);
        });
        self.shown = self.shown.take().filter(|s| s != name);
        self.dirty = true;
    }

    pub fn in_category(&self, manga: &str, name: &str) -> bool {
        self.members.get(manga).is_some_and(|names| names.contains(name))
    }

    pub fn toggle_category(&mut self, manga: &str, name: &str) {
        let names = self.members.entry(manga.into()).or_default();
        if !names.remove(name) {
            names.insert(name.into());
        }
        self.dirty = true;
    }

    pub fn progress(&self, key: &str) -> Progress {
        self.chapters.get(key).copied().unwrap_or_default()
    }

    pub fn set_progress(&mut self, key: &str, p: Progress) {
        if self.chapters.get(key) != Some(&p) {
            self.chapters.insert(key.into(), p);
            self.dirty = true;
        }
    }

    /// Takes a chapter, or all with `None`, out of the history. What was read
    /// of it stays.
    pub fn forget(&mut self, key: Option<&str>) {
        for (_, p) in self.chapters.iter_mut().filter(|(k, _)| key.is_none_or(|key| *k == key)) {
            p.time = 0;
        }
        self.dirty = true;
    }

    /// Counts time spent reading a title, up to `now` in Unix seconds.
    pub fn spend(&mut self, manga: &str, secs: u64, now: u64) {
        self.spent.entry(manga.into()).or_default().secs += secs;
        self.today(now).secs += secs;
    }

    pub fn count_pages(&mut self, pages: u64, now: u64) {
        self.hours[local(now).1] += pages;
        self.today(now).pages += pages;
    }

    pub fn count_chapter(&mut self, now: u64) {
        self.today(now).chapters += 1;
    }

    fn today(&mut self, now: u64) -> &mut Day {
        self.dirty = true;
        self.days.entry(local(now).0).or_default()
    }

    pub fn mode(&self, manga: &str) -> Mode {
        self.modes.get(manga).copied().unwrap_or(self.default_mode)
    }

    pub fn set_mode(&mut self, manga: &str, m: Mode) {
        self.modes.insert(manga.into(), m);
        self.dirty = true;
    }

    pub fn spread(&self, manga: &str) -> Spread {
        self.spreads.get(manga).copied().unwrap_or(self.default_spread)
    }

    pub fn set_spread(&mut self, manga: &str, s: Spread) {
        self.spreads.insert(manga.into(), s);
        self.dirty = true;
    }

    /// Gives `to` what is known about `from`: progress, categories and
    /// settings. Without `replace`, what `to` already has stays.
    pub fn carry(&mut self, from: &str, to: &str, replace: bool) {
        fn copy<T: Clone>(map: &mut HashMap<String, T>, from: &str, to: &str, replace: bool) -> bool {
            let Some(v) = map.get(from).filter(|_| replace || !map.contains_key(to)).cloned() else { return false };
            map.insert(to.into(), v);
            true
        }
        let changed = [
            copy(&mut self.chapters, from, to, replace),
            copy(&mut self.modes, from, to, replace),
            copy(&mut self.spreads, from, to, replace),
            copy(&mut self.members, from, to, replace),
        ];
        self.dirty |= changed.contains(&true);
    }

    pub fn bookmarked(&self, chapter: &str) -> bool {
        self.bookmarks.contains(chapter)
    }

    pub fn set_bookmark(&mut self, chapter: &str, on: bool) {
        let changed = if on { self.bookmarks.insert(chapter.to_string()) } else { self.bookmarks.remove(chapter) };
        self.dirty |= changed;
    }

    /// Whether the site is among those shown in Browse. Versions that had
    /// sites built in showed those of engines for a single site, unless the
    /// user chose otherwise.
    pub fn installed(&self, site: Site) -> bool {
        self.installed.as_ref().map_or(site.engine().single(), |set| set.contains(site.domain()))
    }

    pub fn install(&mut self, site: Site, yes: bool) {
        if self.installed(site) == yes {
            return;
        }
        let set = self.installed.get_or_insert_with(old_choice);
        if yes {
            set.insert(site.domain().to_string());
        } else {
            set.remove(site.domain());
        }
        self.dirty = true;
    }

    /// Keeps what a list of sites says, for the next start.
    pub fn keep_list(&self, repo: &str, text: Option<&str>) {
        let Some(file) = self.file.as_ref().map(|f| f.with_file_name("sites.json")) else { return };
        let old = std::fs::read_to_string(&file).unwrap_or_default();
        let mut lists: HashMap<String, String> = serde_json::from_str(&old).unwrap_or_default();
        match text {
            Some(t) => lists.insert(repo.to_string(), t.to_string()),
            None => lists.remove(repo),
        };
        lists.retain(|r, _| self.repos.contains(r));
        let tmp = file.with_extension("tmp");
        let text = serde_json::to_string(&lists).unwrap_or_default();
        let _ = std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &file));
    }

    /// Keeps the key of a server, apart from all that goes into backups.
    pub fn keep_key(&self, home: &str, key: Option<&str>) {
        web::set_key(home, key);
        let Some(file) = self.file.as_ref().map(|f| f.with_file_name("keys.json")) else { return };
        let mut all = keys(self.file.as_deref());
        match key {
            Some(k) => all.insert(home.to_string(), k.to_string()),
            None => all.remove(home),
        };
        let tmp = file.with_extension("tmp");
        let text = serde_json::to_string(&all).unwrap_or_default();
        let _ = private(&tmp).and_then(|mut f| f.write_all(text.as_bytes())).and_then(|_| std::fs::rename(&tmp, &file));
    }

    pub fn touch(&mut self) {
        self.dirty = true;
    }

    pub fn save(&mut self) {
        let Some(file) = self.file.as_ref().filter(|_| self.dirty) else { return };
        // Written aside first, so a crash cannot leave a half-written file.
        let tmp = file.with_extension("tmp");
        if std::fs::write(&tmp, self.text()).and_then(|_| std::fs::rename(&tmp, file)).is_ok() {
            self.dirty = false;
        }
    }

    /// Whether there is nothing worth a backup.
    pub fn is_empty(&self) -> bool {
        self.shelf.titles.is_empty() && self.chapters.is_empty() && self.categories.is_empty()
    }

    /// Everything but the online titles, one thing a line.
    pub fn text(&self) -> String {
        let mut out = format!("default\t{}\nspreads\t{}\n", self.default_mode.code(), self.default_spread.code());
        out += &format!("shelving\t{}\n", self.shelving.code());
        let plain = |k: &str| !k.contains(['\t', '\n', '\r']);
        if let Some(f) = self.folder.as_ref().and_then(|f| f.to_str()).filter(|f| plain(f)) {
            out += &format!("folder\t{f}\n");
        }
        for name in &self.categories {
            out += &format!("category\t{name}\n");
        }
        if let Some(name) = &self.shown {
            out += &format!("shown\t{name}\n");
        }
        out += &format!("lists\t{}\t{}\n", self.lists_read, self.adult as u8);
        out += &format!("check\t{}\nfetchnew\t{}\n", self.check_hours, self.fetch_new as u8);
        out += &format!("paused\t{}\nseen\t{}\n", self.paused as u8, self.seen);
        if !self.version.is_empty() && !self.version.contains(['\t', '\n']) {
            out += &format!("version\t{}\n", self.version);
        }
        out += &format!("autoupdate\t{}\nupdatechecked\t{}\n", self.auto_update as u8, self.update_checked);
        out += &format!("theme\t{}\nlanguage\t{}\nmotion\t{}\n", self.theme, self.language, self.motion as u8);
        for name in &self.site_languages {
            out += &format!("sitelang\t{name}\n");
        }
        out += &format!("look\t{}\n", self.look.code());
        out += &format!("delafter\t{}\nahead\t{}\nchview\t{}\n", self.delete_after, self.ahead, self.chapter_view);
        out += &format!("latest\t{}\nincognito\t{}\n", self.latest as u8, self.incognito as u8);
        out += &format!("autobackup\t{}\t{}\n", self.backup_hours, self.backed_up);
        for k in self.bookmarks.iter().filter(|k| plain(k)) {
            out += &format!("bm\t{k}\n");
        }
        if let Some(set) = &self.installed {
            out += &format!("sites\t{}\n", set.iter().cloned().collect::<Vec<_>>().join(" "));
        }
        for url in self.repos.iter().filter(|u| plain(u)) {
            out += &format!("repo\t{url}\n");
        }
        for d in &self.queue {
            let id = d.id.to_string_lossy();
            if [d.url.as_str(), &d.title, &d.name, &id].iter().all(|f| plain(f)) {
                out += &format!("dl\t{}\t{}\t{}\t{}\t{id}\n", d.site.domain(), d.url, d.title, d.name);
            }
        }
        for line in &self.held {
            out += line;
            out.push('\n');
        }
        for (k, names) in self.members.iter().filter(|(k, _)| plain(k)) {
            names.iter().for_each(|n| out += &format!("in\t{n}\t{k}\n"));
        }
        for (k, m) in self.modes.iter().filter(|(k, _)| plain(k)) {
            out += &format!("mode\t{}\t{k}\n", m.code());
        }
        for (k, s) in self.spreads.iter().filter(|(k, _)| plain(k)) {
            out += &format!("spread\t{}\t{k}\n", s.code());
        }
        for (day, d) in &self.days {
            out += &format!("day\t{day}\t{}\t{}\t{}\n", d.secs, d.pages, d.chapters);
        }
        if self.hours != [0; 24] {
            out += &format!("hours\t{}\n", self.hours.map(|n| n.to_string()).join(" "));
        }
        for (k, t) in self.spent.iter().filter(|(k, _)| plain(k)) {
            out += &format!("spent\t{}\t{}\t{k}\n", t.secs, t.brought);
        }
        for (k, p) in self.chapters.iter().filter(|(k, _)| plain(k)) {
            out += &format!("ch\t{}\t{}\t{}\t{}\t{k}\n", p.page, p.total, p.read as u8, p.time);
        }
        out
    }

    /// What the lists of sites say, by address, as `keep_list` keeps it.
    pub fn lists(&self) -> HashMap<String, String> {
        let file = self.file.as_ref().map(|f| f.with_file_name("sites.json"));
        let text = file.and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    /// Adds what a backup's `text` holds, and takes over its settings. Nothing
    /// is taken away: what is read here stays read. `chapter` and `manga` say
    /// how things are called here. Lists of sites are left to the caller.
    pub fn merge(&mut self, text: &str, chapter: &dyn Fn(&str) -> String, manga: &dyn Fn(&str) -> String) -> Merged {
        let mut other = Store::empty(None, Shelf::default());
        other.read(text);
        let mut m = Merged::default();
        for name in &other.categories {
            m.categories += usize::from(self.add_category(name));
        }
        for (key, new) in &other.chapters {
            let key = chapter(key);
            let old = self.progress(&key);
            let both = Progress {
                page: old.page.max(new.page),
                total: if old.total > 0 { old.total } else { new.total },
                read: old.read || new.read,
                time: old.time.max(new.time),
            };
            m.read += usize::from(both.read && !old.read);
            m.started += usize::from(!both.read && both.page > old.page);
            self.set_progress(&key, both);
        }
        for key in &other.bookmarks {
            let key = chapter(key);
            m.bookmarks += usize::from(!self.bookmarked(&key));
            self.set_bookmark(&key, true);
        }
        for (key, names) in other.members {
            self.members.entry(manga(&key)).or_default().extend(names);
        }
        for (key, mode) in other.modes {
            self.modes.entry(manga(&key)).or_insert(mode);
        }
        for (key, spread) in other.spreads {
            self.spreads.entry(manga(&key)).or_insert(spread);
        }
        // The larger, so that a second restore adds nothing.
        for (day, d) in other.days {
            let here = self.days.entry(day).or_default();
            *here = Day { secs: here.secs.max(d.secs), pages: here.pages.max(d.pages), chapters: here.chapters.max(d.chapters) };
        }
        self.hours.iter_mut().zip(other.hours).for_each(|(h, o)| *h = (*h).max(o));
        for (key, t) in other.spent {
            let here = self.spent.entry(manga(&key)).or_default();
            *here = Spent { secs: here.secs.max(t.secs), brought: here.brought.max(t.brought) };
        }
        if let Some(sites) = other.installed {
            self.installed.get_or_insert_with(old_choice).extend(sites);
        }
        // Not the folder, the queue, incognito and the version: those belong to a device.
        (self.default_mode, self.default_spread) = (other.default_mode, other.default_spread);
        (self.shelving, self.look, self.chapter_view) = (other.shelving, other.look, other.chapter_view);
        (self.check_hours, self.fetch_new, self.auto_update) = (other.check_hours, other.fetch_new, other.auto_update);
        (self.delete_after, self.ahead, self.latest) = (other.delete_after, other.ahead, other.latest);
        self.backup_hours = other.backup_hours;
        (self.theme, self.language, self.motion) = (other.theme, other.language, other.motion);
        self.site_languages = other.site_languages;
        self.adult = other.adult;
        self.dirty = true;
        m
    }
}

/// Keys of the user's servers, by address, from beside the store's `file`.
fn keys(file: Option<&Path>) -> HashMap<String, String> {
    let text = file.and_then(|f| std::fs::read_to_string(f.with_file_name("keys.json")).ok()).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

/// A new file that other users of the computer cannot read.
fn private(path: &Path) -> std::io::Result<std::fs::File> {
    let _ = std::fs::remove_file(path);
    let mut how = std::fs::OpenOptions::new();
    how.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut how, 0o600);
    how.open(path)
}

/// The sites shown until the user picks, see `Store::installed`.
fn old_choice() -> BTreeSet<String> {
    Site::all().into_iter().filter(|s| s.engine().single()).map(|s| s.domain().to_string()).collect()
}

/// What `Store::merge` has added.
#[derive(Default, Debug, PartialEq)]
pub struct Merged {
    pub read: usize,
    pub started: usize,
    pub bookmarks: usize,
    pub categories: usize,
}

/// One line without surrounding or repeated spaces, as the file needs it.
fn clean(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_restart() {
        let dir = std::env::temp_dir().join(format!("rustmanga-store-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("state.tsv");
        let mut s = Store::load(Some(file.clone()));
        let p = Progress { page: 4, total: 20, read: true, time: 99 };
        s.set_progress("/a/Розділ 1.cbz", p);
        s.set_mode("/a", Mode::Strip);
        s.shelving.next_filter(1);
        s.shelving.next_filter(1);
        (s.shelving.sort, s.shelving.descending, s.shelving.display, s.shelving.columns) = (3, true, 2, 5);
        s.set_spread("/a", Spread::Single);
        s.folder = Some("/книги/манга".into());
        let d = Download {
            site: crate::source::example("Zenko", "uk", "https://zenko.online", "zenko"),
            url: "/titles/1/2".into(),
            id: "online:zenko.online/titles/1/2".into(),
            title: "Назва".into(),
            name: "Т_Розділ 1_abcdef".into(),
        };
        (s.queue, s.paused, s.check_hours, s.fetch_new, s.seen) = (vec![d.clone()], true, 6, true, 77);
        let look = Look { crop: true, background: 2, gap: true, width: 8, counter: false, awake: false, taps: 1, dim: 3, volume: true, pace: 9 };
        s.look = look;
        (s.delete_after, s.ahead, s.chapter_view) = (2, 5, 9);
        (s.latest, s.incognito, s.backup_hours, s.backed_up) = (true, true, 24, 88);
        s.set_bookmark("/a/Розділ 1.cbz", true);
        s.save();
        let s = Store::load(Some(file.clone()));
        assert_eq!(s.progress("/a/Розділ 1.cbz"), p);
        assert_eq!((s.mode("/a"), s.mode("/b")), (Mode::Strip, Mode::RightToLeft));
        let shelving = Shelving { filters: 8, sort: 3, descending: true, display: 2, columns: 5, ..Shelving::default() };
        assert_eq!(s.shelving, shelving);
        assert_eq!(s.shelving.filter(1), 2);
        assert_eq!((s.spread("/a"), s.spread("/b")), (Spread::Single, Spread::Cover));
        assert_eq!(s.folder, Some("/книги/манга".into()));
        assert_eq!((&s.queue, s.paused, s.check_hours, s.fetch_new, s.seen), (&vec![d], true, 6, true, 77));
        assert_eq!(s.look, look);
        assert_eq!((s.delete_after, s.ahead, s.chapter_view), (2, 5, 9));
        assert_eq!((s.latest, s.incognito, s.backup_hours, s.backed_up), (true, true, 24, 88));
        assert!(s.bookmarked("/a/Розділ 1.cbz") && !s.bookmarked("/a"));
        assert_eq!(Look::parse("1 9 x"), Look { crop: true, ..Look::default() });

        let mut s = s;
        assert!(s.add_category("  Читаю\tзараз ") && s.add_category("Done"));
        assert!(!s.add_category("Done") && !s.add_category(" "));
        s.toggle_category("/a", "Читаю зараз");
        s.toggle_category("/a", "Done");
        s.shown = Some("Done".into());
        assert!(!s.rename_category("Done", "Читаю зараз"));
        assert!(s.rename_category("Done", "Finished"));
        s.delete_category("Читаю зараз");
        s.save();
        let s = Store::load(Some(file.clone()));
        assert_eq!((&s.categories[..], s.shown.as_deref()), (&["Finished".to_string()][..], Some("Finished")));
        assert!(s.in_category("/a", "Finished") && !s.in_category("/a", "Читаю зараз"));
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
