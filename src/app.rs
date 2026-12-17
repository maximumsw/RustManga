//! Screens, touch handling and everything that happens on a tap.

use crate::archive;
use crate::backup::{self, Backup};
use crate::bitmap::Bitmap;
use crate::library::{self, key, Manga, Root};
use crate::loader::{Done, Job, Loader, THUMB};
use crate::paint::*;
use crate::reader::{Reader, Step};
use crate::store::{Mode, Progress, Store};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Library,
    History,
    More,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Cmd {
    Tab(Tab),
    Open(usize),
    Read(usize, usize),
    Resume(usize),
    ToggleRead(usize, usize),
    Back,
    Rescan,
    Sort,
    DefaultMode,
    ReaderMode,
    DefaultSpread,
    ReaderSpread,
    Folder,
    Grant,
    Chapter(bool),
    Search,
    /// Puts the cursor (and on phones the keyboard) back into the text field.
    Focus,
    Clear,
    Type(char),
    Erase,
    Enter,
    Alphabet,
    /// Shows one category, by position, or everything.
    Show(Option<usize>),
    Categories,
    ToggleCategory(usize),
    NewCategory,
    RenameCategory(usize),
    RaiseCategory(usize),
    DeleteCategory(usize),
    Backups,
    Import(usize),
    PickBackup,
    /// Swallows taps on bars that are not buttons.
    Nothing,
}

/// Pages opened on top of a tab or a manga.
enum Panel {
    Backups(Vec<backup::Found>),
    /// Result of an import, as titles and details.
    Report(Vec<(String, String)>),
    /// Categories of the open manga, or all of them for editing. Holds the
    /// one whose deletion waits for a second tap.
    Categories(Option<usize>),
    /// Name being typed for a new category, or a new name for an old one.
    Name(Option<String>, String),
}

/// Things only the platform can do.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    AskPermission,
    ChooseFolder,
    ChooseBackup,
    KeepScreenOn(bool),
}

/// Keyboard commands, named after what they usually do.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Menu,
    Mode,
    Spread,
    Search,
    Enter,
    Erase,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Touch {
    Down,
    Move,
    Up,
    Cancel,
}

#[derive(Clone, Copy, PartialEq)]
enum Gesture {
    None,
    Tap,
    Drag,
    Pinch,
    Slider,
}

#[derive(Default)]
struct Scroll {
    y: f32,
    v: f32,
    max: f32,
}

impl Scroll {
    fn by(&mut self, dy: f32) {
        self.y = (self.y + dy).clamp(0.0, self.max);
    }
}

pub struct App {
    pub tab: Tab,
    manga: Option<usize>,
    reader: Option<Reader>,
    panel: Option<Panel>,
    search: Option<String>,
    /// Whether the on-screen keyboard is up, and in which alphabet.
    keyboard: bool,
    cyrillic: bool,
    library: Vec<Manga>,
    /// Indices of the manga to show, in display order.
    order: Vec<usize>,
    /// How many manga each category holds.
    counts: Vec<usize>,
    bases: Vec<PathBuf>,
    skipped: usize,
    scanned: bool,
    /// `None` until a desktop user picks a folder.
    root: Option<Root>,
    desktop: bool,
    permitted: bool,
    covers: HashMap<PathBuf, Option<Bitmap>>,
    store: Store,
    loader: Loader,
    fonts: Fonts,
    frame: Vec<u32>,
    hits: Vec<(Rect, Cmd, Option<Cmd>)>,
    /// One for each tab, then the manga page and panels.
    scroll: [Scroll; 5],
    slider: Option<Rect>,
    message: Option<(String, f64)>,
    pub actions: Vec<Action>,
    // Touch state
    gesture: Gesture,
    pointers: Vec<(i32, f32, f32)>,
    start: (f32, f32, f64),
    last: (f32, f32, f64),
    speed: (f32, f32),
    /// Wheel distance towards the next page, and when one last turned.
    wheel: (f32, f64),
    waiting_tap: Option<(f32, f32, f64)>,
    now: f64,
    // View
    w: f32,
    h: f32,
    dp: f32,
    top: f32,
    bottom: f32,
}

impl App {
    pub fn new(root: Option<Root>, store: Store, loader: Loader, permitted: bool) -> App {
        let mut app = App {
            tab: Tab::Library,
            manga: None,
            reader: None,
            panel: None,
            search: None,
            keyboard: false,
            cyrillic: false,
            library: Vec::new(),
            order: Vec::new(),
            counts: Vec::new(),
            bases: Vec::new(),
            skipped: 0,
            scanned: false,
            desktop: !matches!(root, Some(Root::Storage(_))),
            root,
            permitted: false,
            covers: HashMap::new(),
            store,
            loader,
            fonts: Fonts::load(),
            frame: Vec::new(),
            hits: Vec::new(),
            scroll: Default::default(),
            slider: None,
            message: None,
            actions: Vec::new(),
            gesture: Gesture::None,
            pointers: Vec::new(),
            start: (0.0, 0.0, 0.0),
            last: (0.0, 0.0, 0.0),
            speed: (0.0, 0.0),
            wheel: (0.0, 0.0),
            waiting_tap: None,
            now: 0.0,
            w: 1.0,
            h: 1.0,
            dp: 1.0,
            top: 0.0,
            bottom: 0.0,
        };
        app.set_permitted(permitted);
        app
    }

    /// Sizes in pixels; `dp` is the density factor.
    pub fn set_view(&mut self, w: f32, h: f32, dp: f32, top: f32, bottom: f32) {
        (self.w, self.h, self.dp) = (w, h, dp);
        (self.top, self.bottom) = (top, bottom);
    }

    pub fn set_permitted(&mut self, permitted: bool) {
        if permitted && !self.permitted {
            self.permitted = true;
            self.rescan();
        }
    }

    pub fn permitted(&self) -> bool {
        self.permitted
    }

    fn rescan(&mut self) {
        self.scanned = self.root.is_none();
        if let Some(root) = &self.root {
            self.loader.push(Job::Scan(root.clone()));
        }
    }

    /// Switches the library to another folder and remembers it.
    pub fn set_folder(&mut self, folder: PathBuf) {
        self.store.folder = Some(folder.clone());
        self.store.touch();
        self.store.save();
        self.root = Some(Root::Folder(folder));
        self.rescan();
    }

    pub fn save(&mut self) {
        self.store.save();
    }

    pub fn is_reading(&self) -> bool {
        self.reader.is_some()
    }

    /// True while nothing is waiting to load (used by tests and previews).
    pub fn settled(&self) -> bool {
        let covers = self.library.iter().all(|m| self.covers.contains_key(&m.path));
        self.scanned && covers && self.reader.as_ref().is_none_or(|r| !r.loading())
    }

    fn say(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), self.now + 2.5));
    }

    /// How soon another frame is needed; `None` means not until something happens.
    pub fn next_frame(&self) -> Option<Duration> {
        let moving = self.reader.as_ref().is_some_and(Reader::moving)
            || self.scroll.iter().any(|s| s.v != 0.0);
        if moving {
            Some(Duration::from_millis(4))
        } else if self.gesture == Gesture::Tap || self.waiting_tap.is_some() || self.message.is_some() {
            Some(Duration::from_millis(50))
        } else {
            None
        }
    }

    fn view_index(&self) -> usize {
        match (&self.panel, self.manga) {
            (Some(_), _) => 4,
            (_, Some(_)) => 3,
            _ => self.tab as usize,
        }
    }

    // ---- State changes -------------------------------------------------

    /// Takes in finished background work. Returns true if anything changed.
    pub fn receive(&mut self) -> bool {
        let mut changed = false;
        while let Ok(done) = self.loader.done.try_recv() {
            changed = true;
            match done {
                Done::Scan(scan) => self.set_library(scan),
                Done::Cover(path, b) => {
                    self.covers.insert(path, b);
                }
                Done::Page(epoch, i, result) => {
                    if let Some(r) = &mut self.reader {
                        r.loaded(epoch, i, result);
                    }
                }
            }
        }
        changed
    }

    fn set_library(&mut self, scan: library::Scan) {
        // Open screens refer to manga by index, so carry them over by path.
        let path = |i: usize| self.library.get(i).map(|m| m.path.clone());
        let open = self.manga.and_then(path);
        let was_open = open.is_some();
        let reading = self.reader.as_ref().and_then(|r| {
            let m = self.library.get(r.manga)?;
            Some((m.path.clone(), m.chapters.get(r.chapter)?.path.clone()))
        });
        self.library = scan.manga;
        self.bases = scan.bases;
        self.skipped = scan.skipped;
        self.scanned = true;
        let find = |p: PathBuf| self.library.iter().position(|m| m.path == p);
        self.manga = open.and_then(find);
        if was_open && self.manga.is_none() {
            self.panel = None;
        }
        if let Some(r) = &mut self.reader {
            let place = reading.and_then(|(m, c)| {
                let m = self.library.iter().position(|x| x.path == m)?;
                Some((m, self.library[m].chapters.iter().position(|x| x.path == c)?))
            });
            match place {
                Some((m, c)) => (r.manga, r.chapter) = (m, c),
                None => self.close_reader(),
            }
        }
        for m in &self.library {
            if !self.covers.contains_key(&m.path) {
                self.loader.push(Job::Cover(Box::new(m.clone())));
            }
        }
        self.sort();
    }

    /// Brings the list of shown manga up to date.
    fn sort(&mut self) {
        let keys: Vec<String> = self.library.iter().map(|m| key(&m.path)).collect();
        let count = |name: &String| keys.iter().filter(|k| self.store.in_category(k, name)).count();
        self.counts = self.store.categories.iter().map(count).collect();
        let query = self.search.as_deref().unwrap_or_default().to_lowercase();
        let matches = |i: &usize| {
            let m = &self.library[*i];
            let text = format!("{} {}", m.title, m.source).to_lowercase();
            // A search looks through everything, whatever category is open.
            let shown = match &self.store.shown {
                Some(name) if query.trim().is_empty() => self.store.in_category(&keys[*i], name),
                _ => true,
            };
            shown && query.split_whitespace().all(|word| text.contains(word))
        };
        self.order = (0..self.library.len()).filter(matches).collect();
        if self.store.recent_first {
            let last = |i: &usize| {
                let times = self.library[*i].chapters.iter();
                times.map(|c| self.store.progress(&key(&c.path)).time).max().unwrap_or(0)
            };
            let times: Vec<u64> = self.order.iter().map(last).collect();
            self.order.sort_by_key(|i| std::cmp::Reverse(times[*i]));
        }
    }

    fn open_chapter(&mut self, m: usize, c: usize, at_end: bool) {
        let manga = &self.library[m];
        let k = key(&manga.chapters[c].path);
        let pages = match library::pages(&manga.chapters[c].path) {
            Ok(p) => p,
            Err(e) => return self.say(format!("Cannot open: {e}")),
        };
        let saved = self.store.progress(&k);
        let page = match (at_end, saved.read) {
            (true, _) => pages.len() - 1,
            (_, true) => 0,
            _ => saved.page,
        };
        let mode = self.store.mode(&key(&manga.path));
        // Opening alone already puts the chapter into the history.
        let opened = Progress { page, total: pages.len(), read: saved.read, time: unix_now() };
        self.store.set_progress(&k, opened);
        let epoch = self.loader.next_epoch();
        if self.reader.is_none() {
            self.actions.push(Action::KeepScreenOn(true));
        }
        let mut reader = Reader::new(m, c, mode, pages, page, epoch);
        reader.spread = self.store.spread(&key(&manga.path));
        archive::keep_only(Some(&manga.chapters[c].path));
        self.reader = Some(reader);
        self.waiting_tap = None;
    }

    /// Moves to the next or previous chapter in reading order.
    fn step_chapter(&mut self, forward: bool, at_end: bool) {
        let Some(r) = &self.reader else { return };
        let (m, c) = (r.manga, r.chapter);
        self.note_progress();
        self.store.save();
        if forward && c + 1 < self.library[m].chapters.len() {
            self.open_chapter(m, c + 1, false);
        } else if !forward && c > 0 {
            self.open_chapter(m, c - 1, at_end);
        } else {
            self.say(if forward { "This is the last chapter" } else { "This is the first chapter" });
        }
    }

    fn close_reader(&mut self) {
        self.note_progress();
        self.reader = None;
        self.loader.next_epoch();
        archive::keep_only(None);
        self.actions.push(Action::KeepScreenOn(false));
        self.store.save();
        self.sort();
    }

    fn note_progress(&mut self) {
        let Some(r) = &self.reader else { return };
        let Some(c) = self.library.get(r.manga).and_then(|m| m.chapters.get(r.chapter)) else { return };
        let k = key(&c.path);
        let old = self.store.progress(&k);
        let page = r.shown().min(r.pages.len() - 1);
        let read = old.read || r.finished();
        if (old.page, old.total, old.read) != (page, r.pages.len(), read) {
            self.store.set_progress(&k, Progress { page, total: r.pages.len(), read, time: unix_now() });
        }
    }

    /// First unfinished chapter, or the first one when all are read.
    fn resume_at(&self, m: usize) -> usize {
        let unread = |c: &library::Chapter| !self.store.progress(&key(&c.path)).read;
        self.library[m].chapters.iter().position(unread).unwrap_or(0)
    }

    /// Handles the back button. Returns false when the app should close.
    pub fn back(&mut self) -> bool {
        // Buttons of the old screen must not react before the next frame.
        self.hits.clear();
        self.slider = None;
        if self.reader.is_some() {
            self.close_reader();
        } else if let Some(panel) = self.panel.take() {
            if let Panel::Name(..) = panel {
                self.keyboard = false;
                self.panel = Some(Panel::Categories(None));
            }
            self.scroll[4] = Scroll::default();
        } else if self.manga.is_some() {
            self.manga = None;
        } else if self.search.take().is_some() {
            self.keyboard = false;
            self.scroll[0] = Scroll::default();
            self.sort();
        } else if self.tab != Tab::Library {
            self.tab = Tab::Library;
        } else {
            return false;
        }
        true
    }

    fn run(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Nothing => {}
            Cmd::Tab(t) => {
                self.tab = t;
                if self.search.take().is_some() {
                    self.keyboard = false;
                    self.sort();
                }
                self.scroll[t as usize].v = 0.0;
            }
            Cmd::Open(m) => {
                self.manga = Some(m);
                self.keyboard = false;
                self.scroll[3] = Scroll::default();
            }
            Cmd::Read(m, c) => self.open_chapter(m, c, false),
            Cmd::Resume(m) => self.open_chapter(m, self.resume_at(m), false),
            Cmd::ToggleRead(m, c) => {
                let k = key(&self.library[m].chapters[c].path);
                let old = self.store.progress(&k);
                self.store.set_progress(&k, Progress { read: !old.read, page: 0, ..old });
                self.store.save();
                self.say(if old.read { "Marked as unread" } else { "Marked as read" });
            }
            Cmd::Back => {
                self.back();
            }
            Cmd::Rescan => self.rescan(),
            Cmd::Sort => {
                self.store.recent_first = !self.store.recent_first;
                self.store.touch();
                self.store.save();
                self.sort();
            }
            Cmd::DefaultMode => {
                self.store.default_mode = self.store.default_mode.next();
                self.store.touch();
                self.store.save();
            }
            Cmd::ReaderMode => {
                let Some(r) = &mut self.reader else { return };
                let page = r.shown();
                r.mode = r.mode.next();
                let mode = r.mode;
                r.jump(page);
                r.reset(self.loader.next_epoch());
                self.store.set_mode(&key(&self.library[r.manga].path), mode);
                self.say(mode.label());
            }
            Cmd::DefaultSpread => {
                self.store.default_spread = self.store.default_spread.next();
                self.store.touch();
                self.store.save();
            }
            Cmd::ReaderSpread => {
                let Some(r) = &mut self.reader else { return };
                if !r.room_for_two() {
                    return self.say("The window is too narrow for two pages");
                }
                r.jump(r.page);
                r.spread = r.spread.next();
                let spread = r.spread;
                self.store.set_spread(&key(&self.library[r.manga].path), spread);
                self.say(spread.label());
            }
            Cmd::Folder => self.actions.push(Action::ChooseFolder),
            Cmd::Grant => self.actions.push(Action::AskPermission),
            Cmd::Chapter(forward) => self.step_chapter(forward, false),
            Cmd::Search => {
                self.tab = Tab::Library;
                (self.manga, self.panel) = (None, None);
                self.search.get_or_insert_default();
                self.keyboard = !self.desktop;
                self.scroll[0].v = 0.0;
            }
            Cmd::Focus => self.keyboard = !self.desktop,
            Cmd::Clear => self.edit(|text| text.clear()),
            Cmd::Type(c) => self.edit(|text| text.push(c)),
            Cmd::Erase => self.edit(|text| {
                text.pop();
            }),
            Cmd::Alphabet => self.cyrillic = !self.cyrillic,
            Cmd::Enter => self.enter(),
            Cmd::Show(which) => {
                self.store.shown = which.and_then(|i| self.store.categories.get(i).cloned());
                self.store.touch();
                self.scroll[0] = Scroll::default();
                self.sort();
            }
            Cmd::Categories => self.open_panel(Panel::Categories(None)),
            Cmd::NewCategory => self.name_category(None),
            Cmd::RenameCategory(i) => self.name_category(self.store.categories.get(i).cloned()),
            Cmd::ToggleCategory(i) => {
                let (Some(m), Some(name)) = (self.manga, self.store.categories.get(i).cloned()) else { return };
                self.store.toggle_category(&key(&self.library[m].path), &name);
                self.store.save();
                self.sort();
            }
            Cmd::RaiseCategory(i) => {
                if i > 0 && i < self.store.categories.len() {
                    self.store.categories.swap(i - 1, i);
                    self.store.touch();
                    self.store.save();
                    self.sort();
                }
                self.panel = Some(Panel::Categories(None));
            }
            Cmd::DeleteCategory(i) => {
                let sure = matches!(self.panel, Some(Panel::Categories(Some(asked))) if asked == i);
                self.panel = Some(Panel::Categories((!sure).then_some(i)));
                if let (true, Some(name)) = (sure, self.store.categories.get(i).cloned()) {
                    self.store.delete_category(&name);
                    self.store.save();
                    self.sort();
                }
            }
            Cmd::Backups => self.open_panel(Panel::Backups(backup::find(&self.bases, self.root.as_ref()))),
            Cmd::PickBackup => self.actions.push(Action::ChooseBackup),
            Cmd::Import(i) => {
                let Some(Panel::Backups(found)) = &self.panel else { return };
                if let Some(f) = found.get(i).cloned() {
                    self.import_backup(&f.path);
                }
            }
        }
    }

    fn open_panel(&mut self, panel: Panel) {
        self.panel = Some(panel);
        self.scroll[4] = Scroll::default();
    }

    /// Copies reading progress and categories from a Mihon backup.
    pub fn import_backup(&mut self, path: &Path) {
        if self.reader.is_some() {
            self.close_reader();
        }
        if !self.scanned || self.library.is_empty() {
            return self.say("Open your library first");
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let lines = match Backup::open(path) {
            Err(e) => vec![("Nothing was imported".into(), e), ("File".into(), name)],
            Ok(b) => {
                let r = backup::import(&b, &self.library, &mut self.store);
                self.store.save();
                self.sort();
                vec![
                    ("Import finished".to_string(), name),
                    ("Titles found in both".into(), format!("{} of {} here", r.titles, self.library.len())),
                    ("Newly marked as read".into(), chapters(r.read)),
                    ("Continue from the saved page".into(), chapters(r.started)),
                    ("New categories".into(), r.categories.to_string()),
                    ("Read in Mihon, but with no file here".into(), chapters(r.missing)),
                ]
            }
        };
        self.manga = None;
        self.open_panel(Panel::Report(lines));
    }

    // ---- Text input ----------------------------------------------------

    /// The text field in use, if there is one on the screen.
    fn field(&mut self) -> Option<&mut String> {
        match (&self.reader, &mut self.panel, self.manga, self.tab) {
            (None, Some(Panel::Name(_, text)), ..) => Some(text),
            (None, None, None, Tab::Library) => self.search.as_mut(),
            _ => None,
        }
    }

    /// Whether keys should type instead of being shortcuts.
    pub fn typing(&mut self) -> bool {
        self.field().is_some()
    }

    pub fn text(&mut self, typed: &str) {
        self.edit(|text| text.extend(typed.chars().filter(|c| !c.is_control())));
    }

    fn edit(&mut self, change: impl FnOnce(&mut String)) {
        let Some(text) = self.field() else { return };
        change(text);
        if text.chars().count() > 100 {
            *text = text.chars().take(100).collect();
        }
        if self.panel.is_none() {
            self.scroll[0] = Scroll::default();
            self.sort();
        }
    }

    fn name_category(&mut self, old: Option<String>) {
        let text = old.clone().unwrap_or_default();
        self.open_panel(Panel::Name(old, text));
        self.keyboard = !self.desktop;
    }

    /// Enter: saves a name, or opens what the search has found.
    fn enter(&mut self) {
        let naming = match &self.panel {
            Some(Panel::Name(old, text)) => Some((old.clone(), text.clone())),
            _ => None,
        };
        if let Some((old, text)) = naming {
            let done = match &old {
                Some(old) => self.store.rename_category(old, &text),
                None => self.store.add_category(&text),
            };
            if !done {
                let empty = text.trim().is_empty();
                return self.say(if empty { "Type a name first" } else { "This category already exists" });
            }
            // A category made from a manga's page is meant for that manga.
            if let (Some(m), None, Some(name)) = (self.manga, old, self.store.categories.last().cloned()) {
                self.store.toggle_category(&key(&self.library[m].path), &name);
            }
            self.store.save();
            self.sort();
            self.keyboard = false;
            self.open_panel(Panel::Categories(None));
        } else if self.keyboard {
            // Phones only put the keyboard away.
            self.keyboard = false;
        } else if self.typing() && self.search.as_ref().is_some_and(|s| !s.trim().is_empty()) {
            if let Some(m) = self.order.first() {
                self.run(Cmd::Open(*m));
            }
        }
    }

    // ---- Touch ---------------------------------------------------------

    pub fn touch(&mut self, kind: Touch, id: i32, x: f32, y: f32, now: f64) {
        self.now = now;
        match kind {
            Touch::Down => self.down(id, x, y),
            Touch::Move => self.moved(id, x, y),
            Touch::Up => self.up(id, x, y),
            Touch::Cancel => {
                self.pointers.clear();
                self.end_drag((0.0, 0.0));
                self.gesture = Gesture::None;
            }
        }
    }

    /// Whether a finger or mouse button is down.
    pub fn touching(&self) -> bool {
        !self.pointers.is_empty()
    }

    fn down(&mut self, id: i32, x: f32, y: f32) {
        self.pointers.retain(|p| p.0 != id);
        self.pointers.push((id, x, y));
        let paged = self.reader.as_ref().is_some_and(|r| !r.strip() && !r.menu);
        if self.pointers.len() == 2 && paged {
            self.gesture = Gesture::Pinch;
            return;
        }
        if self.pointers.len() > 1 {
            return;
        }
        self.start = (x, y, self.now);
        self.last = self.start;
        self.speed = (0.0, 0.0);
        let i = self.view_index();
        // Touching a moving list only stops it, as everywhere on Android.
        let was_moving = match &mut self.reader {
            Some(r) => {
                let moving = r.strip() && r.moving();
                r.grab();
                moving
            }
            None => std::mem::take(&mut self.scroll[i].v).abs() > 50.0,
        };
        self.gesture = if was_moving { Gesture::Drag } else { Gesture::Tap };
        if self.slider.is_some_and(|s| s.contains(x, y)) {
            self.gesture = Gesture::Slider;
            self.slide(x);
        }
    }

    fn moved(&mut self, id: i32, x: f32, y: f32) {
        let Some(at) = self.pointers.iter().position(|p| p.0 == id) else { return };
        if self.gesture == Gesture::Pinch && at < 2 {
            let before = self.pinch();
            self.pointers[at] = (id, x, y);
            let after = self.pinch();
            if let Some(r) = &mut self.reader {
                if before.2 > 1.0 {
                    r.zoom_at(after.2 / before.2, after.0, after.1);
                }
                if r.zoom > 1.0 {
                    r.drag(after.0 - before.0, after.1 - before.1);
                }
            }
            return;
        }
        self.pointers[at] = (id, x, y);
        if at != 0 {
            return;
        }
        if self.gesture == Gesture::Tap {
            let (dx, dy) = (x - self.start.0, y - self.start.1);
            if dx.hypot(dy) < 8.0 * self.dp {
                return;
            }
            self.gesture = Gesture::Drag;
            self.last = (x, y, self.now);
            return;
        }
        if self.gesture == Gesture::Slider {
            self.slide(x);
        }
        if self.gesture != Gesture::Drag {
            return;
        }
        let (dx, dy) = (x - self.last.0, y - self.last.1);
        let dt = (self.now - self.last.2).max(0.001) as f32;
        self.speed = (self.speed.0 * 0.6 + dx / dt * 0.4, self.speed.1 * 0.6 + dy / dt * 0.4);
        self.last = (x, y, self.now);
        match &mut self.reader {
            Some(r) => r.drag(dx, dy),
            None => {
                let i = self.view_index();
                self.scroll[i].by(-dy);
            }
        }
    }

    /// Centre and distance of the first two fingers.
    fn pinch(&self) -> (f32, f32, f32) {
        let (a, b) = (self.pointers[0], self.pointers[1]);
        ((a.1 + b.1) / 2.0, (a.2 + b.2) / 2.0, (a.1 - b.1).hypot(a.2 - b.2))
    }

    fn up(&mut self, id: i32, x: f32, y: f32) {
        self.pointers.retain(|p| p.0 != id);
        if !self.pointers.is_empty() {
            // The remaining finger carries on panning from where it is.
            let (_, x, y) = self.pointers[0];
            self.last = (x, y, self.now);
            self.speed = (0.0, 0.0);
            if self.gesture == Gesture::Pinch {
                self.gesture = Gesture::Drag;
            }
            return;
        }
        match std::mem::replace(&mut self.gesture, Gesture::None) {
            Gesture::Tap => self.tap(x, y),
            Gesture::Drag => {
                let still = self.now - self.last.2 > 0.08;
                self.end_drag(if still { (0.0, 0.0) } else { self.speed });
            }
            _ => {}
        }
    }

    fn end_drag(&mut self, (vx, vy): (f32, f32)) {
        match &mut self.reader {
            Some(r) => {
                let step = r.release(vx, vy);
                self.after_step(step);
            }
            None => {
                let i = self.view_index();
                self.scroll[i].v = if vy.abs() > 100.0 { -vy } else { 0.0 };
            }
        }
    }

    fn after_step(&mut self, step: Step) {
        match step {
            Step::Moved => self.note_progress(),
            Step::PastStart => self.step_chapter(false, true),
            Step::PastEnd => self.step_chapter(true, false),
        }
    }

    fn hit(&self, x: f32, y: f32) -> Option<(Cmd, Option<Cmd>)> {
        self.hits.iter().rev().find(|h| h.0.contains(x, y)).map(|h| (h.1, h.2))
    }

    fn tap(&mut self, x: f32, y: f32) {
        if let Some((cmd, _)) = self.hit(x, y) {
            return self.run(cmd);
        }
        let (w, h, now, near) = (self.w, self.h, self.now, 60.0 * self.dp);
        let Some(r) = &mut self.reader else { return };
        if r.menu {
            r.menu = false;
            return;
        }
        // Pager: left and right thirds. Strip: Mihon's L-shaped zones.
        let third = |v: f32, of: f32| (v / of * 3.0) as i32;
        let side = if r.strip() {
            match (third(x, w), third(y, h)) {
                (_, 0) | (0, 1) => Some(false),
                (_, 2) | (2, 1) => Some(true),
                _ => None,
            }
        } else {
            match third(x, w) {
                0 => Some(r.dir() < 0.0),
                2 => Some(r.dir() > 0.0),
                _ => None,
            }
        };
        if let Some(forward) = side {
            let step = r.turn(forward);
            return self.after_step(step);
        }
        if r.strip() {
            r.menu = true;
            return;
        }
        match self.waiting_tap.take() {
            Some((px, py, _)) if (px - x).hypot(py - y) < near => {
                let factor = if r.zoom > 1.0 { 0.0 } else { 2.2 };
                r.zoom_at(factor, x, y);
            }
            _ => self.waiting_tap = Some((x, y, now)),
        }
    }

    /// Right click: what a long press does on a touch screen.
    pub fn secondary(&mut self, x: f32, y: f32) {
        if let Some((_, Some(long))) = self.hit(x, y) {
            self.run(long);
        }
    }

    /// Mouse wheel or touchpad; `dy` is positive towards the top.
    pub fn wheel(&mut self, dy: f32, x: f32, y: f32, zoom: bool, now: f64) {
        let i = self.view_index();
        let notch = 50.0 * self.dp;
        let Some(r) = &mut self.reader else {
            self.scroll[i].v = 0.0;
            return self.scroll[i].by(-dy);
        };
        if r.strip() {
            r.glide(-dy);
        } else if zoom {
            r.zoom_at(1.15f32.powf(dy / notch), x, y);
        } else if r.zoom > 1.0 {
            r.drag(0.0, dy);
        } else {
            // Touchpads send many small steps; add them up to one page.
            let (sum, last) = self.wheel;
            let sum = if sum * dy < 0.0 { dy } else { sum + dy };
            self.wheel.0 = sum;
            // The pause drops doubled events, e.g. from remote desktops.
            if now - last < 0.08 {
                self.wheel.0 = 0.0;
            } else if sum.abs() >= notch {
                let step = r.turn(sum < 0.0);
                self.wheel = (0.0, now);
                self.after_step(step);
            }
        }
    }

    pub fn key(&mut self, key: Key) {
        match key {
            Key::Enter if self.reader.is_none() => return self.enter(),
            Key::Erase => return self.run(Cmd::Erase),
            Key::Search if self.reader.is_none() => return self.run(Cmd::Search),
            _ => {}
        }
        let (h, line, i) = (self.h, 90.0 * self.dp, self.view_index());
        let Some(r) = &mut self.reader else {
            let s = &mut self.scroll[i];
            s.v = 0.0;
            return match key {
                Key::Up => s.by(-line),
                Key::Down => s.by(line),
                Key::PageUp => s.by(-h * 0.8),
                Key::PageDown => s.by(h * 0.8),
                Key::Home => s.y = 0.0,
                Key::End => s.y = s.max,
                _ => {}
            };
        };
        let forward = match key {
            Key::Up | Key::Down if r.strip() => {
                return r.glide(if key == Key::Up { -line } else { line });
            }
            Key::Up | Key::Down if r.zoom > 1.0 => {
                return r.drag(0.0, if key == Key::Up { line } else { -line });
            }
            Key::Left => r.dir() < 0.0,
            Key::Right => r.dir() > 0.0,
            Key::Up | Key::PageUp => false,
            Key::Down | Key::PageDown | Key::Enter => true,
            Key::Home | Key::End => {
                r.jump(if key == Key::Home { 0 } else { r.pages.len() - 1 });
                return self.note_progress();
            }
            Key::Menu => {
                r.menu = !r.menu;
                return;
            }
            Key::Mode => return self.run(Cmd::ReaderMode),
            Key::Spread => return self.run(Cmd::ReaderSpread),
            Key::Search | Key::Erase => return,
        };
        let step = r.turn(forward);
        self.after_step(step);
    }

    fn slide(&mut self, x: f32) {
        let (Some(s), Some(r)) = (self.slider, &mut self.reader) else { return };
        let mut f = ((x - s.x) / s.w).clamp(0.0, 1.0);
        if r.mode == Mode::RightToLeft {
            f = 1.0 - f;
        }
        let page = (f * (r.pages.len() - 1) as f32).round() as usize;
        if r.together(page) != r.together(r.page) {
            r.jump(page);
            self.note_progress();
        }
    }

    /// Advances time-based behaviour.
    pub fn tick(&mut self, now: f64) {
        let dt = (now - self.now).clamp(0.0, 0.05) as f32;
        self.now = now;
        if self.message.as_ref().is_some_and(|m| now > m.1) {
            self.message = None;
        }
        if self.waiting_tap.is_some_and(|t| now - t.2 > 0.25) {
            self.waiting_tap = None;
            if let Some(r) = &mut self.reader {
                r.menu = true;
            }
        }
        if self.gesture == Gesture::Tap && now - self.start.2 > 0.5 {
            if let Some((_, Some(long))) = self.hit(self.start.0, self.start.1) {
                self.gesture = Gesture::None;
                self.run(long);
            }
        }
        let held = matches!(self.gesture, Gesture::Drag | Gesture::Pinch | Gesture::Slider);
        for s in &mut self.scroll {
            if s.v != 0.0 {
                s.by(s.v * dt);
                s.v *= (-dt * 2.5).exp();
                if s.v.abs() < 20.0 || s.y <= 0.0 && s.v < 0.0 || s.y >= s.max && s.v > 0.0 {
                    s.v = 0.0;
                }
            }
        }
        if self.reader.as_ref().is_some_and(Reader::moving) {
            self.reader.as_mut().unwrap().tick(dt, held);
            self.note_progress();
        }
    }

    // ---- Drawing -------------------------------------------------------

    pub fn render(&mut self) -> &[u32] {
        let (w, h) = (self.w as usize, self.h as usize);
        let mut frame = std::mem::take(&mut self.frame);
        let mut fonts = std::mem::take(&mut self.fonts);
        frame.resize(w * h, BG);
        frame.fill(if self.reader.is_some() { BLACK } else { BG });
        self.hits.clear();
        self.slider = None;
        let mut p = Painter { px: &mut frame, w, h, fonts: &mut fonts };
        if self.reader.is_some() {
            self.draw_reader(&mut p);
        } else if !self.permitted {
            self.draw_permission(&mut p);
        } else if let Some(panel) = self.panel.take() {
            self.draw_panel(&mut p, &panel);
            self.panel = Some(panel);
        } else if let Some(m) = self.manga {
            self.draw_manga(&mut p, m);
        } else {
            match self.tab {
                Tab::Library => self.draw_library(&mut p),
                Tab::History => self.draw_history(&mut p),
                Tab::More => self.draw_more(&mut p),
            }
            self.draw_tabs(&mut p);
        }
        if self.keyboard && self.typing() {
            self.draw_keyboard(&mut p);
        }
        if let Some((text, _)) = &self.message {
            let size = 14.0 * self.dp;
            let width = (p.fonts.width(text, size) + 32.0 * self.dp).min(self.w * 0.9);
            let y = self.h - self.bottom - 130.0 * self.dp;
            let r = Rect::new((self.w - width) / 2.0, y, width, 40.0 * self.dp);
            p.round_rect(r, 20.0 * self.dp, TEXT);
            p.centered(text, size, r.inset(12.0 * self.dp), BG);
        }
        self.frame = frame;
        self.fonts = fonts;
        &self.frame
    }

    fn button(&mut self, p: &mut Painter, r: Rect, text: &str, color: u32, on: u32, cmd: Cmd) {
        p.round_rect(r, r.h / 2.0, color);
        p.centered(text, 15.0 * self.dp, r.inset(8.0 * self.dp), on);
        self.hits.push((r, cmd, None));
    }

    /// Title bar; returns its bottom edge.
    fn bar(&mut self, p: &mut Painter, title: &str, back: bool) -> f32 {
        let dp = self.dp;
        let end = self.top + 52.0 * dp;
        p.fill(Rect::new(0.0, 0.0, self.w, end), BG);
        self.hits.push((Rect::new(0.0, 0.0, self.w, end), Cmd::Nothing, None));
        let mut x = 16.0 * dp;
        if back {
            let r = Rect::new(0.0, self.top, 52.0 * dp, 52.0 * dp);
            p.centered("‹", 34.0 * dp, r, TEXT);
            self.hits.push((r, Cmd::Back, None));
            x = 52.0 * dp;
        }
        let title = p.fonts.fit(title, 20.0 * dp, self.w - x - 110.0 * dp);
        p.text(&title, 20.0 * dp, x, self.top + 33.0 * dp, TEXT);
        end
    }

    /// Text field in place of the title bar.
    fn text_bar(&mut self, p: &mut Painter, text: &str, hint: &str) {
        let dp = self.dp;
        self.bar(p, "", true);
        let r = Rect::new(52.0 * dp, self.top + 7.0 * dp, self.w - 68.0 * dp, 38.0 * dp);
        p.round_rect(r, r.h / 2.0, CARD);
        self.hits.push((r, Cmd::Focus, None));
        let (size, x, y) = (16.0 * dp, r.x + 16.0 * dp, r.y + 25.0 * dp);
        let room = r.w - 60.0 * dp;
        // Long text scrolls so that its end stays visible.
        let mut shown = text;
        while p.fonts.width(shown, size) > room {
            shown = &shown[shown.chars().next().map_or(0, char::len_utf8)..];
        }
        let end = x + p.fonts.width(shown, size);
        if text.is_empty() {
            p.text(hint, size, x + 4.0 * dp, y, FAINT);
        } else {
            p.text(shown, size, x, y, TEXT);
            let clear = Rect::new(r.x + r.w - 40.0 * dp, r.y, 40.0 * dp, r.h);
            p.centered("×", 22.0 * dp, clear, DIM);
            self.hits.push((clear, Cmd::Clear, None));
        }
        p.fill(Rect::new(end + 1.0 * dp, r.y + 9.0 * dp, (1.5 * dp).max(1.0), 20.0 * dp), accent());
    }

    /// Android gives native apps no way to receive text from its keyboards
    /// except plain Latin, so phones get a small one drawn here.
    fn draw_keyboard(&mut self, p: &mut Painter) {
        let dp = self.dp;
        let row = 46.0 * dp;
        let top = self.h - self.bottom - 5.0 * row - 8.0 * dp;
        let back = Rect::new(0.0, top, self.w, self.h - top);
        p.fill(back, BAR);
        self.hits.push((back, Cmd::Nothing, None));
        let letters = if self.cyrillic {
            ["1234567890", "йцукенгшщзхї", "фівапролджє'", "ґячсмитьбю-"]
        } else {
            ["1234567890", "qwertyuiop", "asdfghjkl'", "zxcvbnm-"]
        };
        // Names start with a capital letter; searches do not care.
        let capital = matches!(&self.panel, Some(Panel::Name(_, text)) if text.is_empty());
        let gap = 2.5 * dp;
        for (i, line) in letters.iter().enumerate() {
            let y = top + 4.0 * dp + i as f32 * row;
            let kw = (self.w - 8.0 * dp) / line.chars().count().max(10) as f32;
            let x0 = (self.w - kw * line.chars().count() as f32) / 2.0;
            for (n, c) in line.chars().enumerate() {
                let c = if capital { c.to_uppercase().next().unwrap_or(c) } else { c };
                let r = Rect::new(x0 + n as f32 * kw, y, kw, row);
                p.round_rect(r.inset(gap), 6.0 * dp, CARD);
                p.centered(c.encode_utf8(&mut [0; 4]), 18.0 * dp, r, TEXT);
                self.hits.push((r, Cmd::Type(c), None));
            }
        }
        let (y, unit) = (top + 4.0 * dp + 4.0 * row, (self.w - 8.0 * dp) / 10.0);
        let other = if self.cyrillic { "ABC" } else { "АБВ" };
        let keys = [(other, 2.0, Cmd::Alphabet), ("Space", 4.0, Cmd::Type(' ')), ("Del", 2.0, Cmd::Erase), ("Done", 2.0, Cmd::Enter)];
        let mut x = 4.0 * dp;
        for (label, units, cmd) in keys {
            let r = Rect::new(x, y, units * unit, row);
            let done = cmd == Cmd::Enter;
            p.round_rect(r.inset(gap), 6.0 * dp, if done { accent() } else { CARD });
            p.centered(label, 15.0 * dp, r, if done { BLACK } else { TEXT });
            self.hits.push((r, cmd, None));
            x += r.w;
        }
    }

    fn draw_panel(&mut self, p: &mut Painter, panel: &Panel) {
        let dp = self.dp;
        let row = 60.0 * dp;
        let top = self.top + 56.0 * dp;
        // Title, detail, what a tap does, and small buttons from the right.
        type Line = (String, String, Cmd, Vec<(&'static str, Cmd)>);
        let mut rows: Vec<Line> = Vec::new();
        let title = match panel {
            Panel::Backups(found) => {
                if self.desktop {
                    let detail = "A .tachibk file from Mihon, Suwayomi or Aniyomi".into();
                    rows.push(("Choose a file…".into(), detail, Cmd::PickBackup, vec![]));
                }
                let now = unix_now();
                for (i, f) in found.iter().enumerate() {
                    let name = f.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    let folder = f.path.parent().unwrap_or(&f.path).display();
                    let detail = format!("{}  ·  {folder}", ago(now.saturating_sub(f.time)));
                    rows.push((name, detail, Cmd::Import(i), vec![]));
                }
                if rows.is_empty() {
                    self.empty(p, &[
                        "No backups found in your manga",
                        "folder or in Downloads.",
                        "Make one in Mihon: More, Data and storage,",
                        "Create backup.",
                    ]);
                }
                "Import from Mihon"
            }
            Panel::Report(lines) => {
                rows.extend(lines.iter().map(|(t, d)| (t.clone(), d.clone(), Cmd::Nothing, vec![])));
                "Import from Mihon"
            }
            Panel::Categories(doomed) => {
                rows.push(("New category…".into(), String::new(), Cmd::NewCategory, vec![]));
                let manga = self.manga.map(|m| key(&self.library[m].path));
                for (i, name) in self.store.categories.iter().enumerate() {
                    if let Some(manga) = &manga {
                        let on = self.store.in_category(manga, name);
                        let switch = vec![(if on { "Added" } else { "Add" }, Cmd::ToggleCategory(i))];
                        rows.push((name.clone(), String::new(), Cmd::ToggleCategory(i), switch));
                        continue;
                    }
                    let delete = if *doomed == Some(i) { "Sure?" } else { "Delete" };
                    let mut buttons = vec![(delete, Cmd::DeleteCategory(i))];
                    if i > 0 {
                        buttons.push(("Up", Cmd::RaiseCategory(i)));
                    }
                    let detail = format!("{} titles  ·  tap to rename", self.counts.get(i).unwrap_or(&0));
                    rows.push((name.clone(), detail, Cmd::RenameCategory(i), buttons));
                }
                "Categories"
            }
            Panel::Name(_, text) => {
                self.text_bar(p, text, "Category name");
                if !self.keyboard {
                    let r = Rect::new(self.w / 2.0 - 70.0 * dp, top + 16.0 * dp, 140.0 * dp, 44.0 * dp);
                    self.button(p, r, "Save", accent(), BLACK, Cmd::Enter);
                }
                return;
            }
        };
        let s = &mut self.scroll[4];
        s.max = (rows.len() as f32 * row - (self.h - self.bottom - top)).max(0.0);
        s.by(0.0);
        let scroll = s.y;
        for (i, (name, detail, cmd, buttons)) in rows.into_iter().enumerate() {
            let y = top + i as f32 * row - scroll;
            if y + row < top || y > self.h {
                continue;
            }
            self.hits.push((Rect::new(0.0, y, self.w, row), cmd, None));
            let mut right = self.w - 12.0 * dp;
            for (label, cmd) in buttons {
                let w = p.fonts.width(label, 15.0 * dp) + 28.0 * dp;
                let on = matches!(label, "Added" | "Sure?");
                let r = Rect::new(right - w, y + 12.0 * dp, w, 36.0 * dp);
                let (color, ink) = if on { (accent(), BLACK) } else { (CARD, TEXT) };
                self.button(p, r, label, color, ink, cmd);
                right -= w + 8.0 * dp;
            }
            let room = right - 24.0 * dp;
            let name = p.fonts.fit(&name, 16.0 * dp, room);
            let middle = if detail.is_empty() { 35.0 } else { 25.0 };
            let ink = if matches!(cmd, Cmd::NewCategory | Cmd::PickBackup) { accent() } else { TEXT };
            p.text(&name, 16.0 * dp, 16.0 * dp, y + middle * dp, ink);
            let detail = p.fonts.fit(&detail, 13.0 * dp, room);
            p.text(&detail, 13.0 * dp, 16.0 * dp, y + 45.0 * dp, DIM);
        }
        self.bar(p, title, true);
    }

    /// Category buttons above the covers; returns the height they take.
    fn draw_chips(&mut self, p: &mut Painter, top: f32) -> f32 {
        if self.store.categories.is_empty() || self.library.is_empty() || self.search.is_some() {
            return 0.0;
        }
        let dp = self.dp;
        let mut chips = vec![(format!("All {}", self.library.len()), None)];
        for (i, name) in self.store.categories.iter().enumerate() {
            chips.push((format!("{name} {}", self.counts.get(i).unwrap_or(&0)), Some(i)));
        }
        let shown = self.store.shown.as_ref().and_then(|s| self.store.categories.iter().position(|c| c == s));
        let (mut x, mut y) = (10.0 * dp, top + 6.0 * dp);
        for (label, which) in chips {
            let w = (p.fonts.width(&label, 15.0 * dp) + 28.0 * dp).min(self.w - 20.0 * dp);
            if x + w > self.w - 10.0 * dp && x > 10.0 * dp {
                (x, y) = (10.0 * dp, y + 42.0 * dp);
            }
            let (color, ink) = if which == shown { (accent(), BLACK) } else { (CARD, TEXT) };
            self.button(p, Rect::new(x, y, w, 34.0 * dp), &label, color, ink, Cmd::Show(which));
            x += w + 8.0 * dp;
        }
        y + 36.0 * dp - top
    }

    fn tabs_top(&self) -> f32 {
        self.h - self.bottom - 56.0 * self.dp
    }

    fn draw_tabs(&mut self, p: &mut Painter) {
        let y = self.tabs_top();
        p.fill(Rect::new(0.0, y, self.w, self.h - y), BAR);
        let tw = self.w / 3.0;
        for (i, (t, name)) in [(Tab::Library, "Library"), (Tab::History, "History"), (Tab::More, "More")]
            .into_iter()
            .enumerate()
        {
            let r = Rect::new(i as f32 * tw, y, tw, 56.0 * self.dp);
            if t == self.tab {
                let pill = Rect::new(r.x + tw * 0.14, y + 11.0 * self.dp, tw * 0.72, 34.0 * self.dp);
                p.round_rect(pill, pill.h / 2.0, CARD);
            }
            p.centered(name, 15.0 * self.dp, r, if t == self.tab { accent() } else { DIM });
            self.hits.push((Rect::new(r.x, y, tw, self.h - y), Cmd::Tab(t), None));
        }
    }

    fn draw_permission(&mut self, p: &mut Painter) {
        let dp = self.dp;
        let mid = self.h * 0.4;
        let line = |i: f32| Rect::new(24.0 * dp, mid + i * 24.0 * dp, self.w - 48.0 * dp, 24.0 * dp);
        p.centered("Access to your manga", 22.0 * dp, line(-2.5), TEXT);
        p.centered("To read CBZ files, Android requires", 15.0 * dp, line(-0.8), DIM);
        p.centered("the \"All files access\" permission.", 15.0 * dp, line(0.2), DIM);
        p.centered("Your files are only read, never changed.", 15.0 * dp, line(1.2), DIM);
        let r = Rect::new(self.w / 2.0 - 100.0 * dp, mid + 80.0 * dp, 200.0 * dp, 48.0 * dp);
        self.button(p, r, "Open settings", accent(), BLACK, Cmd::Grant);
    }

    fn empty(&self, p: &mut Painter, lines: &[&str]) {
        for (i, l) in lines.iter().enumerate() {
            let y = self.h * 0.42 + i as f32 * 24.0 * self.dp;
            p.centered(l, 15.0 * self.dp, Rect::new(16.0, y, self.w - 32.0, 24.0 * self.dp), DIM);
        }
    }

    fn cover(&self, p: &mut Painter, m: usize, r: Rect) {
        match self.covers.get(&self.library[m].path) {
            Some(Some(b)) => p.image(b, r),
            other => {
                p.fill(r, CARD);
                let text = if other.is_some() { "No cover" } else { "…" };
                p.centered(text, 13.0 * self.dp, r, FAINT);
            }
        }
        p.round_corners(r, 8.0 * self.dp, BG);
    }

    fn unread(&self, m: usize) -> usize {
        self.library[m].chapters.iter().filter(|c| !self.store.progress(&key(&c.path)).read).count()
    }

    fn draw_library(&mut self, p: &mut Painter) {
        let dp = self.dp;
        let (top, end) = (self.top + 52.0 * dp, self.tabs_top());
        if !self.scanned && self.library.is_empty() {
            self.empty(p, &["Looking for manga…"]);
        } else if self.library.is_empty() && self.desktop {
            let text = if self.root.is_some() { "No manga found in this folder." } else { "Where is your manga?" };
            self.empty(p, &[text, "Pick a folder with titles, or a Mihon folder,", "or drop it into this window."]);
            let r = Rect::new(self.w / 2.0 - 95.0 * dp, self.h * 0.42 + 92.0 * dp, 190.0 * dp, 46.0 * dp);
            self.button(p, r, "Choose folder", accent(), BLACK, Cmd::Folder);
        } else if self.library.is_empty() {
            self.empty(p, &[
                "No manga found.",
                "Put chapters (folders or CBZ) in",
                "RustManga/local/<title>/",
                "or use an existing Mihon folder.",
            ]);
        }
        let cols = ((self.w / (125.0 * dp)) as usize).max(2);
        let gap = 10.0 * dp;
        let cw = (self.w - gap * (cols as f32 + 1.0)) / cols as f32;
        let ch = cw * THUMB.1 as f32 / THUMB.0 as f32;
        let row = ch + 44.0 * dp;
        let rows = self.order.len().div_ceil(cols) as f32;
        let mut scroll = self.scroll[0].y;
        let chips = self.draw_chips(p, top - scroll);
        let s = &mut self.scroll[0];
        // The keyboard covers the end of the list, so it may scroll further.
        let covered = if self.keyboard { 180.0 * dp } else { 0.0 };
        s.max = (chips + rows * row + gap + covered - (end - top)).max(0.0);
        s.by(0.0);
        scroll = s.y - chips;
        if self.order.is_empty() && !self.library.is_empty() {
            let searching = self.search.is_some();
            self.empty(p, &[if searching { "Nothing found." } else { "This category is empty." }]);
        }
        for (i, m) in self.order.clone().into_iter().enumerate() {
            let x = gap + (i % cols) as f32 * (cw + gap);
            let y = top + gap + (i / cols) as f32 * row - scroll;
            if y + row < top || y > end {
                continue;
            }
            let r = Rect::new(x, y, cw, ch);
            self.cover(p, m, r);
            let left = self.unread(m);
            if left > 0 {
                let t = left.to_string();
                let bw = p.fonts.width(&t, 12.0 * dp) + 10.0 * dp;
                let b = Rect::new(x + 6.0 * dp, y + 6.0 * dp, bw, 20.0 * dp);
                p.round_rect(b, 5.0 * dp, accent());
                p.centered(&t, 12.0 * dp, b, BLACK);
            }
            let lines = p.fonts.wrap(&self.library[m].title, 12.5 * dp, cw, 2);
            for (n, l) in lines.iter().enumerate() {
                p.text(l, 12.5 * dp, x, y + ch + (15.0 + n as f32 * 15.0) * dp, TEXT);
            }
            self.hits.push((Rect::new(x, y, cw, row), Cmd::Open(m), None));
        }
        if let Some(text) = self.search.clone() {
            return self.text_bar(p, &text, "Search titles and sources");
        }
        self.bar(p, "Library", false);
        if !self.library.is_empty() {
            let label = if self.store.recent_first { "Last read" } else { "A–Z" };
            let r = Rect::new(self.w - 104.0 * dp, self.top + 10.0 * dp, 90.0 * dp, 32.0 * dp);
            self.button(p, r, label, CARD, TEXT, Cmd::Sort);
            let r = Rect { x: r.x - 88.0 * dp, w: 80.0 * dp, ..r };
            self.button(p, r, "Search", CARD, TEXT, Cmd::Search);
        }
    }

    fn draw_manga(&mut self, p: &mut Painter, m: usize) {
        let dp = self.dp;
        let manga = self.library[m].clone();
        let top = self.top + 52.0 * dp;
        let (head, row) = (216.0 * dp, 60.0 * dp);
        let s = &mut self.scroll[3];
        s.max = (head + manga.chapters.len() as f32 * row + self.bottom - (self.h - top)).max(0.0);
        s.by(0.0);
        let y0 = top - s.y;

        self.cover(p, m, Rect::new(16.0 * dp, y0 + 4.0 * dp, 110.0 * dp, 165.0 * dp));
        let (x, width) = (142.0 * dp, self.w - 158.0 * dp);
        let lines = p.fonts.wrap(&manga.title, 19.0 * dp, width, 3);
        let mut y = y0 + 22.0 * dp;
        for l in &lines {
            p.text(l, 19.0 * dp, x, y, TEXT);
            y += 24.0 * dp;
        }
        let unread = self.unread(m);
        let info = format!("{}, {unread} unread", chapters(manga.chapters.len()));
        let k = key(&manga.path);
        let names: Vec<&str> =
            self.store.categories.iter().filter(|c| self.store.in_category(&k, c)).map(|c| c.as_str()).collect();
        let last = [&[self.store.mode(&k).label()], &names[..]].concat().join("  ·  ");
        for l in [manga.source.as_str(), &info, &last] {
            let l = p.fonts.fit(l, 14.0 * dp, width);
            p.text(&l, 14.0 * dp, x, y, DIM);
            y += 20.0 * dp;
        }
        let at = self.resume_at(m);
        let started = manga.chapters.iter().any(|c| self.store.progress(&key(&c.path)).time > 0);
        let label = match (unread, started) {
            (0, _) => "Read again",
            (_, true) => "Resume",
            _ => "Start reading",
        };
        let r = Rect::new(16.0 * dp, y0 + 176.0 * dp, self.w - 32.0 * dp, 34.0 * dp);
        let text = format!("{label}: {}", manga.chapters[at].name);
        self.button(p, r, &text, accent(), BLACK, Cmd::Resume(m));

        // Newest first, like Mihon.
        for (i, (c, chapter)) in manga.chapters.iter().enumerate().rev().enumerate() {
            let y = y0 + head + i as f32 * row;
            if y + row < top || y > self.h {
                continue;
            }
            let g = self.store.progress(&key(&chapter.path));
            let name = p.fonts.fit(&chapter.name, 15.0 * dp, self.w - 32.0 * dp);
            p.text(&name, 15.0 * dp, 16.0 * dp, y + 25.0 * dp, if g.read { FAINT } else { TEXT });
            let state = match g {
                Progress { read: true, .. } => "Read".to_string(),
                // Imported progress does not say how many pages there are.
                Progress { page, total: 0, .. } if page > 0 => format!("Page {}", page + 1),
                Progress { page, total, .. } if page > 0 => format!("Page {} of {total}", page + 1),
                _ => "Unread".to_string(),
            };
            p.text(&state, 12.5 * dp, 16.0 * dp, y + 44.0 * dp, if g.read { FAINT } else { DIM });
            let r = Rect::new(0.0, y, self.w, row);
            self.hits.push((r, Cmd::Read(m, c), Some(Cmd::ToggleRead(m, c))));
        }
        self.bar(p, "", true);
        let r = Rect::new(self.w - 124.0 * dp, self.top + 10.0 * dp, 110.0 * dp, 32.0 * dp);
        self.button(p, r, "Categories", CARD, TEXT, Cmd::Categories);
    }

    fn draw_history(&mut self, p: &mut Painter) {
        let dp = self.dp;
        let (top, end, row) = (self.top + 52.0 * dp, self.tabs_top(), 72.0 * dp);
        let mut items: Vec<(u64, usize, usize)> = Vec::new();
        for (m, manga) in self.library.iter().enumerate() {
            for (c, chapter) in manga.chapters.iter().enumerate() {
                let t = self.store.progress(&key(&chapter.path)).time;
                if t > 0 {
                    items.push((t, m, c));
                }
            }
        }
        items.sort_by(|a, b| b.cmp(a));
        items.truncate(100);
        if items.is_empty() {
            self.empty(p, &["Nothing read yet."]);
        }
        let s = &mut self.scroll[1];
        s.max = (items.len() as f32 * row - (end - top)).max(0.0);
        s.by(0.0);
        let scroll = s.y;
        let now = unix_now();
        for (i, (t, m, c)) in items.into_iter().enumerate() {
            let y = top + i as f32 * row - scroll;
            if y + row < top || y > end {
                continue;
            }
            self.cover(p, m, Rect::new(16.0 * dp, y + 4.0 * dp, 42.0 * dp, 63.0 * dp));
            let width = self.w - 88.0 * dp;
            let title = p.fonts.fit(&self.library[m].title, 15.0 * dp, width);
            p.text(&title, 15.0 * dp, 72.0 * dp, y + 28.0 * dp, TEXT);
            let line = format!("{}  ·  {}", ago(now.saturating_sub(t)), self.library[m].chapters[c].name);
            let line = p.fonts.fit(&line, 13.0 * dp, width);
            p.text(&line, 13.0 * dp, 72.0 * dp, y + 49.0 * dp, DIM);
            self.hits.push((Rect::new(0.0, y, self.w, row), Cmd::Read(m, c), Some(Cmd::Open(m))));
        }
        self.bar(p, "History", false);
    }

    fn draw_more(&mut self, p: &mut Painter) {
        let dp = self.dp;
        let total: usize = self.library.iter().map(|m| m.chapters.len()).sum();
        let folders = self.bases.iter().map(|b| b.display().to_string()).collect::<Vec<_>>().join(", ");
        let found = format!("{} titles, {}", self.library.len(), chapters(total));
        let folder = if self.desktop { Cmd::Folder } else { Cmd::Nothing };
        let mut rows = vec![
            ("Default reading mode".to_string(), self.store.default_mode.label().to_string(), Cmd::DefaultMode),
            ("On wide screens".into(), self.store.default_spread.label().into(), Cmd::DefaultSpread),
            (
                "Categories".into(),
                match self.store.categories.len() {
                    0 => "None yet, tap to add".into(),
                    _ => self.store.categories.join(", "),
                },
                Cmd::Categories,
            ),
            ("Import from Mihon".into(), "Reading progress and categories from a backup".into(), Cmd::Backups),
            ("Refresh library".into(), if self.scanned { found } else { "Scanning…".into() }, Cmd::Rescan),
            ("Folders".into(), if folders.is_empty() { "None found".into() } else { folders }, folder),
            (
                "Unsupported files".into(),
                format!("{} skipped (PDF, MOBI, AVIF)", self.skipped),
                Cmd::Nothing,
            ),
            (
                format!("Rust Manga Reader {}", env!("CARGO_PKG_VERSION")),
                "Based on Mihon (Apache 2.0). Not affiliated.".into(),
                Cmd::Nothing,
            ),
        ];
        if self.desktop {
            let keys = "Arrows or Space: pages · M: menu · V: reading mode · D: two pages · Ctrl+F: search · F11: full screen · Esc: back";
            rows.insert(6, ("Keyboard".into(), keys.into(), Cmd::Nothing));
        }
        let row = 66.0 * dp;
        let s = &mut self.scroll[2];
        s.max = (rows.len() as f32 * row + 56.0 * dp - (self.h - self.bottom - 56.0 * dp - self.top)).max(0.0);
        s.by(0.0);
        let scroll = s.y;
        for (i, (title, detail, cmd)) in rows.into_iter().enumerate() {
            let y = self.top + 56.0 * dp + i as f32 * row - scroll;
            p.text(&title, 16.0 * dp, 16.0 * dp, y + 26.0 * dp, TEXT);
            let detail = p.fonts.fit(&detail, 13.5 * dp, self.w - 32.0 * dp);
            let color = if cmd == Cmd::Nothing { DIM } else { accent() };
            p.text(&detail, 13.5 * dp, 16.0 * dp, y + 47.0 * dp, color);
            self.hits.push((Rect::new(0.0, y, self.w, row), cmd, None));
        }
        self.bar(p, "More", false);
    }

    fn draw_reader(&mut self, p: &mut Painter) {
        let (dp, w, h) = (self.dp, self.w, self.h);
        let r = self.reader.as_mut().unwrap();
        r.update(&self.loader, w, h, 760.0 * dp);
        let end = r.draw(p, 15.0 * dp);
        let (m, c, n) = (r.manga, r.chapter, r.pages.len());
        let (shown, mode, menu) = (r.shown(), r.mode, r.menu);
        let last = r.together(shown).1;
        let spread = r.room_for_two().then_some(r.spread);
        let manga = self.library[m].clone();
        if let Some(r) = end {
            let line = |i: f32| Rect::new(r.x + 24.0 * dp, r.y + h * 0.4 + i * 26.0 * dp, w - 48.0 * dp, 26.0 * dp);
            p.centered("Finished", 14.0 * dp, line(-2.0), DIM);
            p.centered(&manga.chapters[c].name, 18.0 * dp, line(-1.0), TEXT);
            match manga.chapters.get(c + 1) {
                Some(next) => {
                    p.centered("Next", 14.0 * dp, line(1.0), DIM);
                    p.centered(&next.name, 18.0 * dp, line(2.0), TEXT);
                    let b = Rect::new(r.x + w / 2.0 - 90.0 * dp, line(4.0).y, 180.0 * dp, 46.0 * dp);
                    self.button(p, b, "Next chapter", accent(), BLACK, Cmd::Chapter(true));
                }
                None => p.centered("There is no next chapter", 15.0 * dp, line(1.5), DIM),
            }
        }
        let counter = match shown + 1 {
            first if last > shown => format!("{first}–{} / {n}", last + 1),
            first => format!("{} / {n}", first.min(n)),
        };
        if !menu {
            if shown < n {
                let size = 12.0 * dp;
                let tw = p.fonts.width(&counter, size) + 14.0 * dp;
                let r = Rect::new((w - tw) / 2.0, h - self.bottom - 22.0 * dp, tw, 18.0 * dp);
                p.shade(r, BLACK, 0.55);
                p.centered(&counter, size, r, TEXT);
            }
            return;
        }

        let bar = Rect::new(0.0, 0.0, w, self.top + 60.0 * dp);
        p.shade(bar, BAR, 0.95);
        self.hits.push((bar, Cmd::Nothing, None));
        let back = Rect::new(0.0, self.top, 52.0 * dp, 56.0 * dp);
        p.centered("‹", 34.0 * dp, back, TEXT);
        self.hits.push((back, Cmd::Back, None));
        let width = w - 68.0 * dp;
        let title = p.fonts.fit(&manga.title, 17.0 * dp, width);
        p.text(&title, 17.0 * dp, 52.0 * dp, self.top + 25.0 * dp, TEXT);
        let name = p.fonts.fit(&manga.chapters[c].name, 13.5 * dp, width);
        p.text(&name, 13.5 * dp, 52.0 * dp, self.top + 45.0 * dp, DIM);

        let y = h - self.bottom - 116.0 * dp;
        let bar = Rect::new(0.0, y, w, h - y);
        p.shade(bar, BAR, 0.95);
        self.hits.push((bar, Cmd::Nothing, None));
        // Everything mirrors for right-to-left reading.
        let rtl = mode == Mode::RightToLeft;
        let left = Rect::new(4.0 * dp, y + 8.0 * dp, 48.0 * dp, 48.0 * dp);
        let right = Rect { x: w - 52.0 * dp, ..left };
        p.centered("«", 26.0 * dp, left, TEXT);
        p.centered("»", 26.0 * dp, right, TEXT);
        self.hits.push((left, Cmd::Chapter(rtl), None));
        self.hits.push((right, Cmd::Chapter(!rtl), None));
        let track = Rect::new(68.0 * dp, y + 30.0 * dp, w - 136.0 * dp, 4.0 * dp);
        // A spread counts as its last page, so that the end is reached.
        let mut f = (if shown == 0 { 0 } else { last }).min(n - 1) as f32 / (n.max(2) - 1) as f32;
        if rtl {
            f = 1.0 - f;
        }
        p.round_rect(track, 2.0 * dp, FAINT);
        let filled = if rtl {
            Rect { x: track.x + track.w * f, w: track.w * (1.0 - f), ..track }
        } else {
            Rect { w: track.w * f, ..track }
        };
        if filled.w > 1.0 {
            p.round_rect(filled, 2.0 * dp, accent());
        }
        let knob = 18.0 * dp;
        let k = Rect::new(track.x + track.w * f - knob / 2.0, track.y + track.h / 2.0 - knob / 2.0, knob, knob);
        p.round_rect(k, knob / 2.0, accent());
        self.slider = Some(Rect::new(track.x, y + 8.0 * dp, track.w, 48.0 * dp));
        let row = y + 64.0 * dp;
        p.text(&counter, 15.0 * dp, 20.0 * dp, row + 24.0 * dp, TEXT);
        let b = Rect::new(w - 180.0 * dp, row, 164.0 * dp, 38.0 * dp);
        self.button(p, b, mode.label(), CARD, accent(), Cmd::ReaderMode);
        if let Some(spread) = spread {
            let b = Rect { x: b.x - 218.0 * dp, w: 210.0 * dp, ..b };
            self.button(p, b, spread.label(), CARD, accent(), Cmd::ReaderSpread);
        }
    }
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(1, |d| d.as_secs())
}

fn chapters(n: usize) -> String {
    if n == 1 { "1 chapter".into() } else { format!("{n} chapters") }
}

fn ago(secs: u64) -> String {
    match secs {
        0..60 => "Just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86400 => format!("{} h ago", secs / 3600),
        _ => format!("{} d ago", secs / 86400),
    }
}
