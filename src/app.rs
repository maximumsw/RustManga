//! Screens, touch handling and everything that happens on a tap.

mod stats_page;

use crate::archive;
use crate::backup::{self, Backup};
use crate::bitmap::Bitmap;
use crate::icon::Icon;
use crate::library::{self, key, Manga, Page, Root};
use crate::loader::{Done, Download, Job, Keep, Loader, THUMB};
use crate::lang::{self, count, fill, message, tr, CHAPTERS, OF_CHAPTERS, OF_SITES, OF_TITLES, SITES, TITLES};
use crate::paint::*;
use crate::reader::{Reader, Step};
use crate::source::{servers::SERVER, Found, Site, Title};
use crate::stats::Stats;
use crate::store::{Mode, Progress, Store, BADGE_DOWNLOADED, BADGE_LANGUAGE, BADGE_LOCAL, BADGE_UNREAD, CONTINUE_BUTTON, FILTERS, SORTS, TAB_COUNTS};
use crate::update;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Library = 0,
    History = 1,
    More = 2,
    /// The numbers are places in `App::scroll`.
    Browse = 5,
    Updates = 6,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Cmd {
    CreateBackup,
    Export(backup::Kind),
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
    Site(Site),
    /// Opens a title the site has found.
    Result(usize),
    MoreResults,
    /// Whether a site lists its latest titles or its popular ones.
    Latest(bool),
    /// Opens the search of every site; there, one of the sites that found
    /// something, and a title by site and place.
    Hunt,
    HuntSite(usize),
    Hunted(usize, usize),
    /// Looks for a title on other sites, and moves it to the one on the screen.
    Move(usize),
    MoveHere(usize),
    /// Turns pages by itself, until a tap.
    Flow,
    Pace,
    Incognito,
    BackupEvery,
    /// Puts an online title into the library or takes it out.
    Keep(usize),
    Download(usize, usize),
    StopDownload(usize, usize),
    /// Deletes a download of this app, after a second tap.
    Delete(usize, usize),
    /// Changes the reading mode of one title.
    TitleMode(usize),
    /// Asks the site about a title now.
    LookAgain(usize),
    /// Shows all of a description or only its start.
    Expand,
    /// Steps through how often to look for new chapters.
    CheckEvery,
    /// Downloads new chapters as they are found, or not.
    FetchNew,
    /// Lists sites for adults, or hides them.
    Adult,
    Downloads,
    PauseDownloads,
    ClearDownloads,
    /// Takes a download out of the queue, by its place there.
    Unqueue(usize),
    /// Shows the sites that can be added to Browse.
    Extensions,
    /// Puts the cursor into the field that looks for a site.
    FindSite,
    ClearFind,
    /// The languages whose sites are listed, and one of them; `None` is all.
    SiteLanguages,
    SiteLanguage(Option<&'static str>),
    /// Adds a site to Browse, or takes it away.
    Install(Site),
    AddRepo,
    AddServer,
    /// What can be done with a page of the open chapter.
    PageMenu(usize),
    SavePage(usize),
    SharePage(usize),
    /// Makes the page the cover of its title.
    CoverPage(usize),
    /// Goes back to the title's own cover.
    OwnCover,
    RemoveRepo(usize),
    /// Fetches the lists of sites again.
    RefreshRepos,
    /// Shows the reader's settings: over the pages while reading, or as a page.
    ReaderSettings,
    Crop,
    Background,
    Gap,
    StripWidth,
    Counter,
    Awake,
    Taps,
    Dim,
    Volume,
    /// Shows the ways to download a title's chapters.
    DownloadMenu(usize),
    /// Downloads this many of the next unread chapters; `usize::MAX` for all of them.
    DownloadNext(usize, usize),
    DownloadAll(usize),
    /// Shows what can be done with one chapter.
    ChapterMenu(usize, usize),
    Bookmark(usize, usize),
    /// Asks what to take out of the history: something of this chapter's
    /// title, or all of it.
    ForgetMenu(Option<(usize, usize)>),
    ForgetChapter(usize, usize),
    ForgetTitle(usize),
    ForgetAll,
    /// Marks every chapter before this one as read.
    ReadBefore(usize, usize),
    /// Deletes a download of this app without asking.
    DeleteNow(usize, usize),
    /// Shows which chapters a manga's page lists, and in which order.
    ChapterView,
    /// Turns one of the `crate::store::UNREAD`… bits on or off.
    ChapterFilter(u8),
    Settings,
    Section(Section),
    /// Shows the themes to choose from, and takes one.
    Themes,
    Theme(u8),
    Languages,
    Language(u8),
    Motion,
    DeleteAfter,
    Ahead,
    /// Closes the menu that is open.
    ClosePopup,
    Statistics,
    /// Whether the statistics chart is of a week, a month or a year.
    Period(u8),
    /// Shows every version's changes.
    Changes,
    /// Closes the news.
    GotIt,
    /// Shows the new version, or looks for one.
    Updates,
    AutoUpdate,
    GetUpdate,
    /// Opens Android's installer again, or restarts the program.
    InstallUpdate,
    ReleasePage,
    CloseUpdate,
    /// Asks for the clipboard's text, or offers to (a long press on a text field).
    Paste,
    PasteMenu,
    /// Opens or closes the library's sheet, on one of its pages.
    LibrarySheet(Option<u8>),
    LibraryFilter(usize),
    LibrarySort(u8),
    LibraryDisplay(u8),
    LibraryColumns,
    LibraryBadge(u8),
    /// Swallows taps on bars that are not buttons.
    Nothing,
}

/// What comes first in a list row.
#[derive(Clone, Copy, PartialEq)]
enum Lead {
    None,
    Icon(Icon),
    Check(bool),
}

/// Sites grouped by language: Ukrainian, English, then the rest by name;
/// within a language, by name.
fn by_language(sites: impl Iterator<Item = Site>) -> Vec<Site> {
    let mut sites: Vec<Site> = sites.collect();
    let rank = |s: &Site| match s.language() {
        "Ukrainian" => (0, ""),
        "English" => (1, ""),
        other => (2, other),
    };
    sites.sort_by_cached_key(|s| (rank(s), s.name().to_lowercase()));
    sites
}

fn engine_name(site: Site) -> &'static str {
    match site.engine() {
        crate::source::Engine::Madara => "Madara",
        crate::source::Engine::Themesia => "MangaThemesia",
        crate::source::Engine::Iken => "Iken",
        crate::source::Engine::Keyoapp => "Keyoapp",
        crate::source::Engine::GroupLe => "GroupLe",
        _ => "",
    }
}

/// A Material switch whose right edge is at `right`.
fn switch(p: &mut Painter, right: f32, cy: f32, on: f32, dp: f32) {
    let track = Rect::new(right - 52.0 * dp, cy - 16.0 * dp, 52.0 * dp, 32.0 * dp);
    let f = (on * 256.0) as u32;
    p.round_rect(track, 16.0 * dp, mix(ink::faint(), ink::primary(), f));
    p.round_rect(track.inset(2.0 * dp), 14.0 * dp, mix(ink::high(), ink::primary(), f));
    p.circle(track.x + (16.0 + 20.0 * on) * dp, cy, (8.0 + 4.0 * on) * dp, mix(ink::faint(), ink::on_primary(), f));
}

/// Height of the field that looks for a site, with the space below.
const FIND: f32 = 50.0;

/// How long a cover takes to appear.
const COVER_TIME: f64 = 0.18;

/// Slows down towards the end.
fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// What is on the screen, to notice when that changes.
#[derive(Clone, Copy, PartialEq)]
struct View {
    /// How far from the tabs, and what it is there.
    depth: usize,
    screen: usize,
    /// Menus and sheets over it, as bits.
    over: u8,
    theme: u8,
}

#[derive(Clone, Copy, PartialEq)]
enum Change {
    /// Between tabs, or in colours.
    Fade,
    Deeper,
    Back,
    /// A menu or a sheet opens or closes.
    Open,
    Close,
}

/// A change of screen under way.
struct Motion {
    change: Change,
    start: f64,
    old: Vec<u32>,
}

impl Motion {
    fn length(&self) -> f64 {
        match self.change {
            Change::Deeper | Change::Back => 0.19,
            Change::Fade | Change::Open => 0.15,
            Change::Close => 0.10,
        }
    }

    fn at(&self, now: f64) -> f32 {
        ((now - self.start) / self.length()) as f32
    }
}

/// A letter in place of the site's own icon.
fn avatar(p: &mut Painter, site: Site, a: Rect, dp: f32) {
    p.round_rect(a, 10.0 * dp, TONES[site.index() % TONES.len()]);
    let letter: String = site.name().chars().take(1).collect();
    p.fonts.bold = true;
    p.centered(&letter, 18.0 * dp, a, hex(0xd9e2ff));
    p.fonts.bold = false;
}

/// Colours of the letters that stand for sites.
const TONES: [u32; 4] = [hex(0x00429b), hex(0x005312), hex(0x4f378b), hex(0x6d3a00)];

/// Pages opened on top of a tab or a manga.
enum Panel {
    Backups(Vec<backup::Found>),
    /// Result of an import, as titles and details.
    Report(&'static str, Vec<(String, String)>),
    /// Categories of the open manga, or all of them for editing. Holds the
    /// one whose deletion waits for a second tap.
    Categories(Option<usize>),
    /// Name being typed for a new category, or a new name for an old one.
    Name(Option<String>, String),
    Downloads,
    Statistics,
    Extensions,
    /// Address of a list of sites being typed.
    Repo(String),
    /// Asks for the address of a server, and after that for the key to it.
    Server(Option<String>, String),
    /// The list of settings, and the settings of one kind.
    Settings,
    Section(Section),
    /// What changed, by version, newest first.
    News(News, Vec<(String, Vec<String>)>),
}

/// Kinds of settings, as Mihon groups them.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Section {
    General,
    Appearance,
    Library,
    Reader,
    Downloads,
    Sites,
    Backup,
    About,
}

const SECTIONS: [(Section, Icon, &str, &str); 8] = [
    (Section::General, Icon::Settings, "General", "Language, app updates"),
    (Section::Appearance, Icon::Palette, "Appearance", "Theme, animations"),
    (Section::Library, Icon::Library, "Library", "Folder, categories, new chapters"),
    (Section::Reader, Icon::ReaderMode, "Reader", "Reading mode, background, taps, brightness"),
    (Section::Downloads, Icon::Download, "Downloads", "Automatic download, deleting after reading"),
    (Section::Sites, Icon::Browse, "Browse", "Sites and lists of sites"),
    (Section::Backup, Icon::Restore, "Data and storage", "Create and restore backups"),
    (Section::About, Icon::Info, "About", "Version, changes, licence"),
];

const KEYS: [(&str, &str); 3] = [
    ("Arrows or Space", "Turn pages"),
    ("M, V, D", "Menu, reading mode, two pages"),
    ("Ctrl+F, F11, Esc", "Search, full screen, back"),
];

const THEMES: [&str; 4] = ["As the system", "Light", "Dark", "Black (AMOLED)"];

/// Where getting a new version of the app stands.
#[derive(Clone, PartialEq, Debug)]
enum Updating {
    Idle,
    Checking,
    Getting,
    /// In place; on Android, the package waiting to be installed.
    Ready(Option<PathBuf>),
    Failed(String),
}

/// Why the changes are shown, as Mihon does after an update.
#[derive(Clone, Copy, PartialEq, Debug)]
enum News {
    /// The first start: a welcome, then what this version has.
    Welcome,
    /// The first start after an update.
    Update,
    /// Asked for, in More.
    All,
}

const CHANGELOG: &str = include_str!("../CHANGELOG.md");

/// Versions of the change log newer than `since` and not newer than this
/// one, newest first, with their items as plain text. An empty `since`
/// gives this version only.
fn changes(since: &str) -> Vec<(String, Vec<String>)> {
    let number = |v: &str| -> Vec<u32> { v.split('.').map(|n| n.trim().parse().unwrap_or(0)).collect() };
    let now = number(env!("CARGO_PKG_VERSION"));
    let since = if since.is_empty() { None } else { Some(number(since)) };
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for line in CHANGELOG.lines() {
        if let Some(v) = line.strip_prefix("## ") {
            let n = number(v);
            let wanted = n <= now && since.as_ref().map_or(n == now, |s| n > *s);
            out.push((if wanted { v.trim().to_string() } else { String::new() }, Vec::new()));
            continue;
        }
        let Some((_, items)) = out.last_mut() else { continue };
        let line = line.trim();
        if let Some(item) = line.strip_prefix("- ") {
            items.push(plain_markdown(item));
        } else if let (false, Some(last)) = (line.is_empty(), items.last_mut()) {
            *last = format!("{last} {}", plain_markdown(line));
        }
    }
    out.retain(|(v, _)| !v.is_empty());
    out
}

/// Markdown's links and code marks taken out.
fn plain_markdown(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('[') {
        out += &rest[..i];
        let after = &rest[i + 1..];
        match after.split_once("](").and_then(|(text, more)| Some((text, more.split_once(')')?.1))) {
            Some((text, more)) => {
                out += text;
                rest = more;
            }
            None => {
                out.push('[');
                rest = after;
            }
        }
    }
    out += rest;
    out.replace('`', "")
}

/// A small menu over everything else, as Mihon's drop-down menus.
struct Popup {
    /// Text, a check mark (`Some(on)`) or none, and what a tap does.
    items: Vec<(String, Option<bool>, Cmd)>,
    /// Top right corner.
    at: (f32, f32),
}

/// One site, with what it was asked for.
struct Browse {
    site: Site,
    /// Text being typed, and the text the results are for.
    query: String,
    asked: String,
    /// Without a text: the latest rather than the popular ones.
    latest: bool,
    titles: Vec<Title>,
    /// Last page of results that has arrived.
    page: usize,
    more: bool,
    error: Option<String>,
    /// Number of the request under way.
    request: Option<u64>,
}

/// Sites asked at the same time, which leaves some threads to covers.
const HUNTERS: usize = 4;
/// Automatic backups that are kept.
const BACKUPS: usize = 4;

/// A search of every added site.
#[derive(Default)]
struct Hunt {
    query: String,
    asked: String,
    /// Sites still to ask, and those being asked by request number.
    waiting: VecDeque<Site>,
    running: Vec<(u64, Site)>,
    /// What was found, in the order it came, so that nothing moves away
    /// from under a finger.
    found: Vec<(Site, Vec<Title>)>,
    all: usize,
    failed: usize,
    /// The title that looks for another site, by its id.
    moving: Option<PathBuf>,
}

/// An online chapter whose pages are being looked up, by title and chapter.
struct Opening {
    manga: PathBuf,
    chapter: PathBuf,
    at_end: bool,
}

/// Things only the platform can do.
#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    AskPermission,
    ChooseFolder,
    ChooseBackup,
    /// Asks where to save a backup, for `App::export_backup`.
    SaveBackup(backup::Kind),
    KeepScreenOn(bool),
    /// Types what the clipboard holds, through `App::text`.
    Paste,
    /// Shows Android's dialog that installs this package.
    Install(PathBuf),
    /// The package of a new version is here: Android tells so in a
    /// notification, which installs it when tapped.
    Downloaded(PathBuf, String),
    /// A new version is being downloaded, for a notification.
    Downloading(String),
    /// Its download failed, and why.
    UpdateFailed(String),
    /// Asks for leave to show notifications, where Android wants that.
    AskNotifications,
    /// Starts the program again, after it was replaced.
    Restart,
    /// Opens a web page in the browser.
    Open(String),
    /// Hands a picture to another app.
    Share(PathBuf),
}

/// What the text of a field is, for the system's keyboard.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Field {
    Search,
    Name,
    Address,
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
    /// The bar of a list, held this far below the top of its thumb.
    Bar(f32),
}

/// Part of a touchpad gesture.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    Start,
    Move,
    End,
}

#[derive(Clone, Copy, PartialEq, Default)]
enum PadState {
    #[default]
    None,
    Fingers,
    /// The fingers have just left.
    Lifted,
    Momentum,
}

/// Two fingers on a touchpad.
#[derive(Default)]
struct Pad {
    state: PadState,
    sum: (f32, f32),
    /// Whether they move sideways, once that is clear.
    across: Option<bool>,
    /// Whether this swipe has turned its page.
    spent: bool,
    speed: f32,
    last: f64,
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
    /// Settings to go back to from the panel, and where they were scrolled.
    under: Vec<(Panel, f32)>,
    /// The system's theme, and its language as a number of `Store::language`.
    system: (bool, u8),
    search: Option<String>,
    /// Whether the on-screen keyboard is up, and in which alphabet.
    keyboard: bool,
    cyrillic: bool,
    /// How much the system's keyboard covers, if that is the one in use.
    keys: Option<f32>,
    /// What `local` and the store's online titles amount to.
    library: Vec<Manga>,
    local: Vec<Manga>,
    /// An online title that is open without being in the library.
    look: Option<Title>,
    browse: Option<Browse>,
    hunt: Option<Hunt>,
    /// When pages turn by themselves: when the next one does.
    flow: Option<f64>,
    /// What the lists of sites are searched for, and whether keys go there.
    find: String,
    finding: bool,
    opening: Option<Opening>,
    requests: u64,
    /// Titles being looked up, and how many of them by "Refresh library".
    looking: HashSet<PathBuf>,
    refreshing: usize,
    /// New chapters found, and titles that could not be looked up.
    news: usize,
    failed: usize,
    /// Downloads waiting or running, with pages done and in total.
    downloads: HashMap<PathBuf, (usize, usize)>,
    /// Downloads made since the last scan.
    saved: HashMap<PathBuf, PathBuf>,
    /// The download whose deletion waits for a second tap.
    doomed: Option<PathBuf>,
    /// Number of titles in the library, which leaves out `look`.
    kept: usize,
    /// The end of the results has come into view.
    wants_more: bool,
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
    /// The blurred cover behind the top of a manga's page, with its size.
    backdrop: Option<(PathBuf, (usize, usize), Bitmap)>,
    /// Whether the open manga's description is shown in full.
    expanded: bool,
    /// Where the screen starts, right of the tabs on wide windows.
    left: f32,
    /// The first scan has come, and the queue and updates were taken up.
    started: bool,
    /// When to see whether titles are due for a look, and whether the
    /// look under way was started by the app rather than the user.
    next_check: u64,
    quiet: bool,
    /// The list of sites being read: its address, how much of it, and of how
    /// much. And whether the user asked for lists.
    reading_list: Option<(String, usize, usize)>,
    lists_asked: bool,
    /// The reader's settings are shown over its menu.
    sheet: bool,
    popup: Option<Popup>,
    /// Where the last finger or click came down.
    last_down: (f32, f32),
    /// Downloads to delete once the reader has left them.
    to_delete: Vec<PathBuf>,
    /// Covers that have been asked for.
    awaited: HashSet<PathBuf>,
    /// Page of the library's sheet that is open: filter, sort or display.
    library_sheet: Option<u8>,
    /// A newer version of the app, once found.
    release: Option<update::Release>,
    updating: Updating,
    /// Whether the window about the new version is open.
    update_dialog: bool,
    store: Store,
    loader: Loader,
    fonts: Fonts,
    frame: Vec<u32>,
    hits: Vec<(Rect, Cmd, Option<Cmd>)>,
    /// Library, history, more, the manga page, panels, browsing, updates,
    /// the library's sheet, the new version, menus and the search of all sites.
    scroll: [Scroll; 11],
    slider: Option<Rect>,
    /// Which list has a bar at its right, and the room the bar moves in.
    lane: Option<(usize, Rect)>,
    /// The text, when it came and when it goes.
    message: Option<(String, f64, f64)>,
    view: Option<View>,
    motion: Option<Motion>,
    /// A frame's memory kept for the next change of screen.
    spare: Vec<u32>,
    /// Switches on the screen: where they are and where they go, 0 to 1.
    knobs: Vec<(Cmd, f32, f32)>,
    /// When covers came, for those that are still appearing.
    arrived: HashMap<PathBuf, f64>,
    /// What a finger is on: its place, and when it came down and left.
    pressed: Option<(Rect, f64, Option<f64>)>,
    pub actions: Vec<Action>,
    /// The statistics as they were when opened, and since when they show.
    stats: Option<(Stats, f64)>,
    period: u8,
    /// When reading was last counted, seconds still to be written down, and
    /// whether the reader was touched since.
    counted: Option<f64>,
    owed: f64,
    stirred: bool,
    /// Pages of the open chapter that were on the screen.
    seen: HashSet<usize>,
    // Touch state
    gesture: Gesture,
    pointers: Vec<(i32, f32, f32)>,
    start: (f32, f32, f64),
    last: (f32, f32, f64),
    speed: (f32, f32),
    /// Wheel distance towards the next page, and when one last turned.
    wheel: (f32, f64),
    pad: Pad,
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
            under: Vec::new(),
            system: (false, 1),
            search: None,
            keyboard: false,
            keys: None,
            cyrillic: false,
            library: Vec::new(),
            local: Vec::new(),
            look: None,
            browse: None,
            hunt: None,
            flow: None,
            find: String::new(),
            finding: false,
            opening: None,
            requests: 0,
            looking: HashSet::new(),
            refreshing: 0,
            news: 0,
            failed: 0,
            downloads: HashMap::new(),
            saved: HashMap::new(),
            doomed: None,
            kept: 0,
            wants_more: false,
            order: Vec::new(),
            counts: Vec::new(),
            bases: Vec::new(),
            skipped: 0,
            scanned: false,
            desktop: !matches!(root, Some(Root::Storage(_))),
            root,
            permitted: false,
            covers: HashMap::new(),
            backdrop: None,
            expanded: false,
            left: 0.0,
            started: false,
            next_check: 0,
            reading_list: None,
            lists_asked: false,
            quiet: false,
            sheet: false,
            popup: None,
            last_down: (0.0, 0.0),
            to_delete: Vec::new(),
            awaited: HashSet::new(),
            library_sheet: None,
            release: None,
            updating: Updating::Idle,
            update_dialog: false,
            store,
            loader,
            fonts: Fonts::load(),
            frame: Vec::new(),
            hits: Vec::new(),
            scroll: Default::default(),
            slider: None,
            lane: None,
            stats: None,
            period: 0,
            counted: None,
            owed: 0.0,
            stirred: false,
            seen: HashSet::new(),
            message: None,
            view: None,
            motion: None,
            spare: Vec::new(),
            knobs: Vec::new(),
            arrived: HashMap::new(),
            pressed: None,
            actions: Vec::new(),
            gesture: Gesture::None,
            pointers: Vec::new(),
            start: (0.0, 0.0, 0.0),
            last: (0.0, 0.0, 0.0),
            speed: (0.0, 0.0),
            wheel: (0.0, 0.0),
            pad: Pad::default(),
            waiting_tap: None,
            now: 0.0,
            w: 1.0,
            h: 1.0,
            dp: 1.0,
            top: 0.0,
            bottom: 0.0,
        };
        app.dress();
        app.set_permitted(permitted);
        // Once after an update or the first start, as Mihon does.
        let now = env!("CARGO_PKG_VERSION");
        if app.store.version != now {
            let kind = if app.store.fresh { News::Welcome } else { News::Update };
            let items = changes(&app.store.version);
            // This version may read more of the sites in them.
            app.store.lists_read = 0;
            if !items.is_empty() {
                app.panel = Some(Panel::News(kind, items));
            }
            app.store.version = now.to_string();
            app.store.touch();
            app.store.save();
        }
        // Lists of sites not read yet, such as one added by itself.
        for url in &app.store.unread_lists {
            app.ask_list(url);
        }
        app
    }

    /// Tells whether the system is light, and its language, such as "uk-UA".
    pub fn set_system(&mut self, light: bool, language: &str) {
        self.system = (light, if language.to_lowercase().starts_with("uk") { 2 } else { 1 });
        self.dress();
    }

    /// Takes up the chosen theme and language.
    fn dress(&mut self) {
        ink::choose(match self.store.theme {
            0 => self.system.0 as u8,
            1 => 1,
            3 => 2,
            _ => 0,
        });
        lang::choose(if self.store.language == 0 { self.system.1 } else { self.store.language });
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
        self.scanned = false;
        self.loader.push(Job::Scan(self.root.clone()));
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

    /// The app goes out of sight.
    pub fn pause(&mut self) {
        self.count_time();
        self.counted = None;
        self.store.save();
    }

    /// Counts the time since the reader was last touched. Only so much of it,
    /// as the reader may have gone away.
    fn count_time(&mut self) {
        let Some(r) = &self.reader else { return };
        if let Some(from) = self.counted.replace(self.now) {
            if !self.store.incognito {
                self.owed += (self.now - from).clamp(0.0, 180.0);
            }
        }
        // In larger steps, as each is written to the disk.
        if self.owed >= 5.0 {
            if let Some(m) = self.library.get(r.manga) {
                self.store.spend(&key(&m.path), self.owed as u64, unix_now());
            }
            self.owed = self.owed.fract();
        }
    }

    pub fn is_reading(&self) -> bool {
        self.reader.is_some()
    }

    /// Whether the volume keys should turn pages now.
    pub fn volume_turns(&self) -> bool {
        self.reader.is_some() && self.store.look.volume
    }

    /// True while nothing is waiting to load (used by tests and previews).
    pub fn settled(&self) -> bool {
        let covers = self.library.iter().all(|m| self.covers.contains_key(&m.path));
        let browsing = self.browse.as_ref().is_some_and(|b| {
            b.request.is_some() || !b.titles.iter().all(|t| self.covers.contains_key(&t.id()))
        });
        let downloading = !self.downloads.is_empty() && !self.store.paused;
        let hunting = self.hunt.as_ref().is_some_and(|h| !h.running.is_empty() || !self.awaited.is_empty());
        let online = !browsing && !hunting && self.opening.is_none() && self.looking.is_empty() && !downloading;
        self.scanned && covers && online && self.reader.as_ref().is_none_or(|r| !r.loading())
    }

    fn update_detail(&self) -> String {
        match (&self.updating, &self.release) {
            (Updating::Checking, _) => tr("Looking for a new version…").into(),
            (Updating::Getting, _) => tr("Downloading…").into(),
            (Updating::Ready(_), Some(r)) => fill("Version {} is downloaded", &[&r.version]),
            (_, Some(r)) => fill("Version {} is out, tap to update", &[&r.version]),
            _ => tr("Tap to look for a new version").into(),
        }
    }

    pub fn say(&mut self, text: impl Into<String>) {
        let text = message(&text.into());
        // Long messages, such as an address, stay up long enough to be read.
        let time = (text.chars().count() as f64 / 15.0).max(2.5);
        self.message = Some((text, self.now, self.now + time));
    }

    /// How soon another frame is needed; `None` means not until something happens.
    pub fn next_frame(&self) -> Option<Duration> {
        let moving = self.reader.as_ref().is_some_and(Reader::moving)
            || self.scroll.iter().any(|s| s.v != 0.0);
        if self.update_dialog && matches!(self.updating, Updating::Getting) {
            return Some(Duration::from_millis(33));
        }
        let fading = self.message.as_ref().is_some_and(|m| self.now < m.1 + 0.15 || self.now > m.2 - 0.2);
        let lively = self.motion.is_some()
            || !self.arrived.is_empty()
            || self.pressed.is_some()
            || self.knobs.iter().any(|k| k.1 != k.2)
            || self.stats_grow() < 1.0;
        if moving || self.store.motion && (lively || fading) {
            Some(Duration::from_millis(4))
        } else if self.flow.is_some() && self.reader.as_ref().is_some_and(Reader::strip) {
            Some(Duration::from_millis(4))
        } else if self.flow.is_some() || self.gesture == Gesture::Tap || self.waiting_tap.is_some() || self.message.is_some() {
            Some(Duration::from_millis(50))
        } else {
            None
        }
    }

    /// Whether a list of sites is on the screen, to search and to filter.
    fn site_list(&self) -> bool {
        match &self.panel {
            Some(panel) => matches!(panel, Panel::Extensions),
            None => self.manga.is_none() && self.tab == Tab::Browse && self.browse.is_none() && self.hunt.is_none(),
        }
    }

    /// Whether the search and the filter let a site through.
    fn looked_for(&self, site: Site) -> bool {
        let (find, picked) = (self.find.trim().to_lowercase(), &self.store.site_languages);
        let named = || site.name().to_lowercase().contains(&find) || crate::web::host(&site.info().home).contains(&find);
        (picked.is_empty() || picked.contains(site.language())) && (find.is_empty() || named())
    }

    fn view_index(&self) -> usize {
        if self.popup.is_some() {
            return 9;
        }
        if self.update_dialog {
            return 8;
        }
        match (&self.panel, self.manga) {
            (Some(_), _) => 4,
            (_, Some(_)) => 3,
            _ if self.tab == Tab::Library && self.library_sheet.is_some() => 7,
            _ if self.tab == Tab::Browse && self.browse.is_none() && self.hunt.is_some() => 10,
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
                Done::Pages(id, pages) => self.pages_found(&id, pages),
                Done::Search(n, found) => self.results(n, found),
                Done::Title(site, url, title) => self.title_found(site, &url, title),
                Done::Progress(id, done, total) => {
                    // Cancelled ones may still report something.
                    if let Some(d) = self.downloads.get_mut(&id) {
                        *d = (done, total);
                    }
                }
                Done::Download(id, file) => self.downloaded(id, file),
                Done::Reading(url, done, all) => self.reading_list = Some((url, done, all)),
                Done::Kept(keep, result) => self.page_kept(keep, result),
                Done::Repo(url, text) => self.list_found(&url, text),
                Done::Update(asked, found) => self.update_found(asked, found),
                Done::Updated(result) => self.update_got(result),
                Done::Cover(path, b) => {
                    self.awaited.remove(&path);
                    if self.store.motion && b.is_some() {
                        self.arrived.insert(path.clone(), self.now);
                    }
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

    /// Looks for a new version, unless one is on its way already.
    fn check_update(&mut self, asked: bool) {
        if matches!(self.updating, Updating::Idle | Updating::Failed(_)) {
            self.updating = Updating::Checking;
            self.loader.push(Job::CheckUpdate(asked));
        }
    }

    /// The app is on the screen again, as after switching back to it: a new
    /// version may have come out meanwhile.
    pub fn came_back(&mut self) {
        let due = unix_now().saturating_sub(self.store.update_checked) >= 600;
        if self.started && self.store.auto_update && due && !self.update_dialog {
            self.check_update(false);
        }
    }

    fn update_found(&mut self, asked: bool, found: Result<Option<update::Release>, String>) {
        self.store.update_checked = unix_now();
        self.store.touch();
        if self.updating == Updating::Checking {
            self.updating = Updating::Idle;
        }
        match found {
            Ok(Some(release)) => {
                let version = release.version.clone();
                let same = self.release.as_ref().is_some_and(|r| r.version == version);
                if !same {
                    self.release = Some(release);
                }
                if asked || self.reader.is_none() {
                    self.update_dialog = true;
                    self.scroll[8] = Scroll::default();
                } else {
                    self.say(fill("Version {} is out: see More", &[&version]));
                }
            }
            Ok(None) => {
                self.release = None;
                if asked {
                    self.say(tr("You have the newest version"));
                }
            }
            Err(e) if asked => self.say(e),
            Err(_) => {}
        }
    }

    fn update_got(&mut self, result: Result<Option<PathBuf>, String>) {
        match result {
            Ok(file) => {
                if let (Some(f), Some(r)) = (&file, &self.release) {
                    self.actions.push(Action::Downloaded(f.clone(), r.version.clone()));
                }
                self.updating = Updating::Ready(file);
            }
            Err(e) => {
                self.actions.push(Action::UpdateFailed(e.clone()));
                self.updating = Updating::Failed(e);
            }
        }
    }

    fn set_library(&mut self, scan: library::Scan) {
        self.local = scan.manga;
        self.bases = scan.bases;
        self.skipped = scan.skipped;
        self.scanned = true;
        self.saved.retain(|_, file| file.is_file());
        self.rebuild();
        if !std::mem::replace(&mut self.started, true) {
            self.resume_queue();
            self.check_due();
            // Each time the app starts, as Mihon does.
            if self.store.auto_update {
                self.check_update(false);
            }
        }
    }

    /// Takes up downloads left from the last time.
    fn resume_queue(&mut self) {
        let done = |d: &Download| self.library.iter().flat_map(|m| &m.chapters).any(|c| c.path == d.id && c.file.is_some());
        let queue: Vec<Download> = self.store.queue.iter().filter(|d| !done(d)).cloned().collect();
        for d in &queue {
            self.downloads.insert(d.id.clone(), (0, 0));
            if !self.store.paused {
                self.loader.push(Job::Download(d.clone()));
            }
        }
        if queue.len() != self.store.queue.len() {
            self.store.queue = queue;
            self.store.touch();
        }
    }

    /// Looks for new chapters of titles not looked at for long enough.
    fn check_due(&mut self) {
        self.backup_due();
        if !self.store.repos.is_empty() && unix_now().saturating_sub(self.store.lists_read) > 7 * 86400 {
            self.lists_asked = false;
            self.ask_lists();
        }
        let now = unix_now();
        self.next_check = now + 1800;
        let hours = self.store.check_hours;
        if hours == 0 {
            return;
        }
        let due: Vec<_> = self.store.shelf.titles.iter().filter(|t| now.saturating_sub(t.checked) >= hours * 3600).map(|t| (t.site, t.url.clone())).collect();
        if !due.is_empty() && self.refreshing == 0 {
            self.quiet = true;
        }
        for (site, url) in due {
            self.refreshing += usize::from(self.look_up(site, url));
        }
    }

    /// Makes a backup when the last one is old enough.
    // shortcut: written on the thread that draws, move it to the loader if a
    // large library makes that felt.
    fn backup_due(&mut self) {
        let (now, hours) = (unix_now(), self.store.backup_hours);
        if hours == 0 || now.saturating_sub(self.store.backed_up) < hours * 3600 || self.store.is_empty() {
            return;
        }
        let Some(dir) = self.loader.library().map(|d| d.join("backups")) else { return };
        match backup::automatic(&dir, &self.library, &self.store, now, BACKUPS) {
            Ok(()) => {
                self.store.backed_up = now;
                self.store.touch();
                self.store.save();
            }
            Err(e) => self.say(format!("{}: {}", tr("No backup was made"), message(&e))),
        }
    }

    /// Puts local and online titles together.
    fn rebuild(&mut self) {
        // Open screens refer to manga by index, so carry them over by path.
        let path = |i: usize| self.library.get(i).map(|m| m.path.clone());
        let open = self.manga.and_then(path);
        let was_open = open.is_some();
        let reading = self.reader.as_ref().and_then(|r| {
            let m = self.library.get(r.manga)?;
            Some((m.path.clone(), m.chapters.get(r.chapter)?.path.clone()))
        });
        let (library, moved) = library::join(&self.local, &self.store.shelf.titles, self.look.as_ref(), &self.saved);
        self.library = library;
        for (from, to) in moved {
            self.store.carry(&key(&from), &key(&to), false);
        }
        let find = |p: PathBuf| self.library.iter().position(|m| m.path == p);
        self.manga = open.and_then(find);
        if was_open && self.manga.is_none() {
            self.panel = None;
            self.under.clear();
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
            if !self.covers.contains_key(&m.path) && self.awaited.insert(m.path.clone()) {
                self.loader.push(Job::Cover(Box::new(m.clone())));
            }
        }
        self.sort();
    }

    /// Changes from the library's sheet, which show at once.
    fn shelving(&mut self, cmd: Cmd) {
        let s = &mut self.store.shelving;
        match cmd {
            Cmd::LibrarySheet(page) => {
                self.library_sheet = page;
                self.scroll[7] = Scroll::default();
                return;
            }
            Cmd::Sort => {
                self.library_sheet = Some(0);
                self.scroll[7] = Scroll::default();
                return;
            }
            Cmd::LibraryFilter(f) => s.next_filter(f),
            // The chosen order turns round; another starts as Mihon's do.
            Cmd::LibrarySort(k) if k == s.sort => s.descending = !s.descending,
            Cmd::LibrarySort(k) => (s.sort, s.descending) = (k, k != 0),
            Cmd::LibraryDisplay(d) => s.display = d,
            Cmd::LibraryColumns => s.columns = if s.columns == 0 { 2 } else if s.columns >= 8 { 0 } else { s.columns + 1 },
            Cmd::LibraryBadge(b) => s.badges ^= b,
            _ => return,
        }
        self.store.touch();
        self.store.save();
        self.scroll[0].by(0.0);
        self.sort();
    }

    /// Brings the list of shown manga up to date.
    fn sort(&mut self) {
        let keys: Vec<String> = self.library.iter().map(|m| key(&m.path)).collect();
        let in_library = |i: &usize| self.library[*i].online.as_ref().is_none_or(|o| o.kept);
        self.kept = (0..self.library.len()).filter(in_library).count();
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
        let shelving = self.store.shelving;
        let passes = |i: &usize| {
            let m = &self.library[*i];
            let has = [
                m.online.is_none() || m.chapters.iter().any(|c| c.file.is_some()),
                self.unread(*i) > 0,
                m.chapters.iter().any(|c| self.store.progress(&key(&c.path)).started()),
                m.chapters.iter().any(|c| self.store.bookmarked(&key(&c.path))),
                m.online.is_some(),
            ];
            has.iter().enumerate().all(|(f, has)| match shelving.filter(f) {
                1 => *has,
                2 => !*has,
                _ => true,
            })
        };
        // A search finds titles whatever the filters say, as in Mihon.
        let searching = !query.trim().is_empty();
        self.order = (0..self.library.len()).filter(in_library).filter(matches).filter(|i| searching || passes(i)).collect();
        let value = |i: usize| -> u64 {
            let m = &self.library[i];
            match shelving.sort {
                1 => m.chapters.iter().map(|c| self.store.progress(&key(&c.path)).time).max().unwrap_or(0),
                2 => m.chapters.iter().map(|c| c.found).max().unwrap_or(0),
                3 => self.unread(i) as u64,
                4 => m.chapters.len() as u64,
                _ => 0,
            }
        };
        // Worked out once for each title, then put in order with its title.
        let mut keyed: Vec<(u64, String, usize)> =
            self.order.iter().map(|&i| (value(i), self.library[i].title.to_lowercase(), i)).collect();
        keyed.sort_by(|a, b| {
            let by_value = if shelving.descending { b.0.cmp(&a.0) } else { a.0.cmp(&b.0) };
            let by_name = if shelving.sort == 0 && shelving.descending { b.1.cmp(&a.1) } else { a.1.cmp(&b.1) };
            by_value.then(by_name)
        });
        self.order = keyed.into_iter().map(|k| k.2).collect();
    }

    fn open_chapter(&mut self, m: usize, c: usize, at_end: bool) {
        let manga = &self.library[m];
        let chapter = &manga.chapters[c];
        self.opening = None;
        if let Some(file) = &chapter.file {
            return match library::pages(file) {
                Ok(pages) => self.start_reading(m, c, at_end, pages),
                Err(e) => self.say(fill("Cannot open: {}", &[&message(&e)])),
            };
        }
        let (Some(o), Some(url)) = (&manga.online, &chapter.url) else { return };
        self.loader.push(Job::Pages(o.site, url.clone(), chapter.path.clone()));
        self.opening = Some(Opening { manga: manga.path.clone(), chapter: chapter.path.clone(), at_end });
    }

    fn pages_found(&mut self, id: &Path, pages: Result<Vec<Page>, String>) {
        let Some(o) = self.opening.take_if(|o| o.chapter == id) else { return };
        let Some(m) = self.library.iter().position(|m| m.path == o.manga) else { return };
        let Some(c) = self.library[m].chapters.iter().position(|c| c.path == o.chapter) else { return };
        match pages {
            Ok(pages) => self.start_reading(m, c, o.at_end, pages),
            Err(e) => self.say(e),
        }
    }

    fn start_reading(&mut self, m: usize, c: usize, at_end: bool, pages: Vec<Page>) {
        let manga = &self.library[m];
        let k = key(&manga.chapters[c].path);
        let saved = self.store.progress(&k);
        let page = match (at_end, saved.read) {
            (true, _) => pages.len() - 1,
            (_, true) => 0,
            _ => saved.page,
        };
        let mode = self.store.mode(&key(&manga.path));
        // Opening alone already puts the chapter into the history.
        if !self.store.incognito {
            let opened = Progress { page, total: pages.len(), read: saved.read, time: unix_now() };
            self.store.set_progress(&k, opened);
            self.store.count_pages(1, unix_now());
        } else if self.reader.is_none() {
            self.say(tr("Incognito: this reading is not written down"));
        }
        let epoch = self.loader.next_epoch();
        if self.reader.is_none() && self.store.look.awake {
            self.actions.push(Action::KeepScreenOn(true));
        }
        self.count_time();
        self.counted = Some(self.now);
        // Later ones count as they come onto the screen.
        self.seen = HashSet::from([page]);
        let manga = &self.library[m];
        let mut reader = Reader::new(m, c, mode, pages, page, epoch);
        reader.spread = self.store.spread(&key(&manga.path));
        reader.crop = self.store.look.crop;
        reader.gap = if self.store.look.gap { 16.0 * self.dp } else { 0.0 };
        archive::keep_only(manga.chapters[c].file.as_deref());
        let open = manga.chapters[c].file.clone();
        self.reader = Some(reader);
        self.waiting_tap = None;
        // Chapters read before go now that they are not open.
        let (kept, doomed) = std::mem::take(&mut self.to_delete).into_iter().partition(|f| Some(f) == open.as_ref());
        self.to_delete = kept;
        self.delete_files(doomed);
        self.download_ahead(m, c);
    }

    /// Queues the next chapters of a title in the library, as set in the settings.
    fn download_ahead(&mut self, m: usize, c: usize) {
        let ahead = self.store.ahead as usize;
        if ahead == 0 || self.store.incognito || !self.library[m].online.as_ref().is_some_and(|o| o.kept) {
            return;
        }
        let next: Vec<usize> = (c + 1..self.library[m].chapters.len())
            .filter(|i| !self.store.progress(&key(&self.library[m].chapters[*i].path)).read)
            .take(ahead)
            .filter(|i| self.can_download(m, *i))
            .collect();
        for i in next {
            self.download(m, i);
        }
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
            self.say(if forward { tr("This is the last chapter") } else { tr("This is the first chapter") });
        }
    }

    fn close_reader(&mut self) {
        self.sheet = false;
        self.note_progress();
        self.count_time();
        (self.counted, self.owed) = (None, 0.0);
        self.reader = None;
        self.loader.next_epoch();
        archive::keep_only(None);
        let doomed = std::mem::take(&mut self.to_delete);
        self.delete_files(doomed);
        self.actions.push(Action::KeepScreenOn(false));
        self.store.save();
        self.sort();
    }

    fn note_progress(&mut self) {
        if self.store.incognito {
            return;
        }
        let Some(r) = &self.reader else { return };
        let Some(c) = self.library.get(r.manga).and_then(|m| m.chapters.get(r.chapter)) else { return };
        let k = key(&c.path);
        let old = self.store.progress(&k);
        let page = r.shown().min(r.pages.len() - 1);
        let read = old.read || r.finished();
        let (m, at) = (r.manga, r.chapter);
        let (a, b) = r.together(page);
        let new = (a..=b).filter(|i| self.seen.insert(*i)).count();
        if new > 0 {
            self.store.count_pages(new as u64, unix_now());
        }
        if read && !old.read {
            self.store.count_chapter(unix_now());
        }
        if (old.page, old.total, old.read) != (page, r.pages.len(), read) {
            self.store.set_progress(&k, Progress { page, total: r.pages.len(), read, time: unix_now() });
        }
        // Mihon's "delete after reading": the last read chapter, or one before it.
        let n = self.store.delete_after as usize;
        if read && !old.read && n > 0 && at + 1 >= n {
            let gone = at + 1 - n;
            let bookmarked = self.store.bookmarked(&key(&self.library[m].chapters[gone].path));
            if let Some(file) = self.own_download(m, gone).filter(|f| !bookmarked && !self.to_delete.contains(f)) {
                self.to_delete.push(file);
            }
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
        self.doomed = None;
        if self.popup.take().is_some() {
            // Only the menu closes.
        } else if std::mem::take(&mut self.update_dialog) {
            // Only the window about the new version closes.
        } else if self.opening.take().is_some() && self.reader.is_none() {
            // Only the wait ends.
        } else if self.reader.is_some() && self.sheet {
            self.sheet = false;
        } else if self.site_list() && std::mem::take(&mut self.finding) {
            self.keyboard = false;
            self.find.clear();
        } else if self.view_index() == 7 && self.library_sheet.take().is_some() {
            // Only the sheet closes.
        } else if self.reader.is_some() {
            self.close_reader();
        } else if let Some(panel) = self.panel.take() {
            if let Panel::Name(..) = panel {
                self.keyboard = false;
                self.panel = Some(Panel::Categories(None));
            }
            if let Panel::Repo(_) | Panel::Server(..) = panel {
                self.keyboard = false;
                self.panel = Some(Panel::Extensions);
            }
            self.scroll[4] = Scroll::default();
            if let (None, Some((panel, y))) = (&self.panel, self.under.pop()) {
                self.panel = Some(panel);
                self.scroll[4] = Scroll { y, v: 0.0, max: y };
            }
        } else if self.manga.is_some() {
            self.manga = None;
        } else if self.tab == Tab::Browse && self.browse.take().is_some() {
            self.keyboard = false;
            self.scroll[5] = Scroll::default();
        } else if let Some(hunt) = self.hunt.take_if(|_| self.tab == Tab::Browse) {
            self.keyboard = false;
            // Back to the title that was to be moved.
            if let Some(m) = hunt.moving.and_then(|id| self.library.iter().position(|m| m.path == id)) {
                self.tab = Tab::Library;
                self.manga = Some(m);
            }
        } else if self.site_list() && !self.find.is_empty() {
            self.find.clear();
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
        if cmd != Cmd::Nothing && self.popup.take().is_none() {
            // A menu that opens anew starts at its top.
            self.scroll[9] = Scroll::default();
        }
        match cmd {
            Cmd::Nothing => {}
            Cmd::Tab(t) => {
                if t == Tab::Updates || self.tab == Tab::Updates {
                    self.store.seen = unix_now();
                    self.store.touch();
                }
                self.tab = t;
                self.library_sheet = None;
                self.keyboard = false;
                self.finding = false;
                self.find.clear();
                if self.search.take().is_some() {
                    self.keyboard = false;
                    self.sort();
                }
                self.scroll[t as usize].v = 0.0;
            }
            Cmd::Open(m) => {
                if let Some(Panel::Statistics) = self.panel {
                    self.panel = None;
                }
                self.manga = Some(m);
                self.keyboard = false;
                self.expanded = false;
                self.scroll[3] = Scroll::default();
                self.look_again(m);
            }
            Cmd::Site(site) => self.open_site(site, String::new()),
            Cmd::MoreResults => self.ask(false),
            Cmd::Result(i) => {
                if let Some(t) = self.browse.as_ref().and_then(|b| b.titles.get(i)).cloned() {
                    self.open_found(t);
                }
            }
            Cmd::Latest(latest) => {
                self.store.latest = latest;
                self.store.touch();
                if let Some(b) = &mut self.browse {
                    b.latest = latest;
                    b.query.clear();
                }
                self.keyboard = false;
                self.ask(true);
            }
            Cmd::Hunt => {
                self.finding = false;
                // What was typed to find a site may well be a title.
                let query = std::mem::take(&mut self.find);
                self.keyboard = !self.desktop;
                self.start_hunt(Hunt { query, ..Hunt::default() });
            }
            Cmd::HuntSite(i) => {
                let Some(h) = &self.hunt else { return };
                let Some(site) = h.found.get(i).map(|f| f.0) else { return };
                let query = h.asked.clone();
                self.open_site(site, query);
            }
            Cmd::Hunted(i, j) => {
                if let Some(t) = self.hunt.as_ref().and_then(|h| h.found.get(i)?.1.get(j)).cloned() {
                    self.keyboard = false;
                    self.open_found(t);
                }
            }
            Cmd::Move(m) => {
                let manga = &self.library[m];
                let hunt = Hunt { query: manga.title.clone(), moving: Some(manga.path.clone()), ..Hunt::default() };
                (self.manga, self.browse, self.search) = (None, None, None);
                self.sort();
                self.tab = Tab::Browse;
                self.start_hunt(hunt);
                self.hunt_all();
            }
            Cmd::MoveHere(m) => self.move_here(m),
            Cmd::Flow => {
                let Some(r) = &mut self.reader else { return };
                r.menu = false;
                self.sheet = false;
                self.flow = Some(self.now + self.store.look.seconds());
                self.actions.push(Action::KeepScreenOn(true));
                self.say(tr("A tap stops it"));
            }
            Cmd::Incognito => {
                self.store.incognito = !self.store.incognito;
                self.store.touch();
                self.store.save();
            }
            Cmd::BackupEvery => {
                const STEPS: [u64; 4] = [0, 24, 168, 720];
                let at = STEPS.iter().position(|h| *h == self.store.backup_hours).unwrap_or(0);
                self.store.backup_hours = STEPS[(at + 1) % STEPS.len()];
                self.store.touch();
                self.store.save();
            }
            Cmd::Keep(m) => self.keep(m),
            Cmd::Expand => self.expanded = !self.expanded,
            Cmd::LookAgain(m) => {
                let Some(o) = &self.library[m].online else { return };
                let (site, url) = (o.site, o.url.clone());
                self.look_up(site, url);
            }
            Cmd::TitleMode(m) => {
                let k = key(&self.library[m].path);
                let mode = self.store.mode(&k).next();
                self.store.set_mode(&k, mode);
                self.store.save();
                self.say(tr(mode.label()));
            }
            Cmd::Download(m, c) => self.download(m, c),
            Cmd::ClosePopup => {}
            Cmd::Changes => self.open_panel(Panel::News(News::All, changes("0"))),
            Cmd::GotIt => self.panel = None,
            Cmd::Updates => {
                if self.release.is_some() {
                    self.update_dialog = true;
                    self.scroll[8] = Scroll::default();
                } else {
                    self.check_update(true);
                }
            }
            Cmd::CloseUpdate => self.update_dialog = false,
            Cmd::AutoUpdate => {
                self.store.auto_update = !self.store.auto_update;
                self.store.touch();
                self.store.save();
            }
            Cmd::GetUpdate => {
                match self.release.as_ref().and_then(|r| r.file.clone()) {
                    Some(url) if !matches!(self.updating, Updating::Getting | Updating::Ready(_)) => {
                        self.updating = Updating::Getting;
                        self.loader.push(Job::GetUpdate(url));
                        self.actions.push(Action::AskNotifications);
                        if let Some(r) = &self.release {
                            self.actions.push(Action::Downloading(r.version.clone()));
                        }
                    }
                    Some(_) => {}
                    None => self.run(Cmd::ReleasePage),
                }
            }
            Cmd::InstallUpdate => match &self.updating {
                Updating::Ready(Some(file)) => self.actions.push(Action::Install(file.clone())),
                Updating::Ready(None) => {
                    self.save();
                    self.actions.push(Action::Restart);
                }
                _ => {}
            },
            Cmd::ReleasePage => {
                let page = self.release.as_ref().map_or(update::PAGE.to_string(), |r| r.page.clone());
                self.actions.push(Action::Open(page));
            }
            Cmd::Paste => self.actions.push(Action::Paste),
            Cmd::PasteMenu => {
                let (x, y) = self.last_down;
                let items = vec![(tr("Paste").to_string(), None, Cmd::Paste)];
                self.popup = Some(Popup { items, at: (x + 80.0 * self.dp, y + 16.0 * self.dp) });
            }
            Cmd::PageMenu(i) => {
                let Some(r) = &self.reader else { return };
                let mut items = vec![(tr("Save the page"), Cmd::SavePage(i))];
                if !self.desktop {
                    items.push((tr("Share the page"), Cmd::SharePage(i)));
                }
                items.push((tr("Set as cover"), Cmd::CoverPage(i)));
                if self.loader.chosen_cover(&self.library[r.manga].path).is_some() {
                    items.push((tr("Bring back the old cover"), Cmd::OwnCover));
                }
                let items = items.into_iter().map(|(t, c)| (t.to_string(), None, c)).collect();
                let (x, y) = self.last_down;
                self.popup = Some(Popup { items, at: ((x + 120.0 * self.dp).min(self.w - 8.0 * self.dp), y) });
            }
            Cmd::SavePage(i) | Cmd::SharePage(i) | Cmd::CoverPage(i) => {
                let Some(r) = &self.reader else { return };
                let (manga, Some(page)) = (&self.library[r.manga], r.pages.get(i)) else { return };
                let name = format!("{} - {} - {:03}", manga.title, manga.chapters[r.chapter].name, i + 1);
                let keep = match cmd {
                    Cmd::SavePage(_) => Keep::Save(name),
                    Cmd::SharePage(_) => Keep::Share(name),
                    _ => Keep::Cover(manga.path.clone()),
                };
                self.loader.push(Job::Keep(page.clone(), keep));
            }
            Cmd::OwnCover => {
                let Some(r) = &self.reader else { return };
                let path = self.library[r.manga].path.clone();
                if let Some(file) = self.loader.chosen_cover(&path) {
                    let _ = std::fs::remove_file(file);
                    self.renew_cover(&path);
                    self.say(tr("The old cover is back"));
                }
            }
            Cmd::DownloadMenu(m) => {
                let items = [
                    (tr("Next chapter"), Cmd::DownloadNext(m, 1)),
                    (tr("Next 5 chapters"), Cmd::DownloadNext(m, 5)),
                    (tr("Next 10 chapters"), Cmd::DownloadNext(m, 10)),
                    (tr("Next 25 chapters"), Cmd::DownloadNext(m, 25)),
                    (tr("Unread"), Cmd::DownloadNext(m, usize::MAX)),
                    (tr("All"), Cmd::DownloadAll(m)),
                ];
                let items = items.into_iter().map(|(t, c)| (t.to_string(), None, c)).collect();
                self.popup = Some(Popup { items, at: (self.w - 8.0 * self.dp, self.top + 8.0 * self.dp) });
            }
            // Choosing from the menu is the second tap that deleting takes.
            Cmd::ForgetMenu(None) => self.choice(vec![(tr("Clear the whole history").into(), None, Cmd::ForgetAll)]),
            Cmd::ForgetMenu(Some((m, c))) => self.choice(vec![
                (tr("Remove this chapter from the history").into(), None, Cmd::ForgetChapter(m, c)),
                (tr("Remove the whole title from the history").into(), None, Cmd::ForgetTitle(m)),
            ]),
            Cmd::ForgetChapter(..) | Cmd::ForgetTitle(_) | Cmd::ForgetAll => {
                match cmd {
                    Cmd::ForgetChapter(m, c) => self.store.forget(Some(&key(&self.library[m].chapters[c].path))),
                    Cmd::ForgetTitle(m) => self.library[m].chapters.iter().for_each(|c| self.store.forget(Some(&key(&c.path)))),
                    _ => self.store.forget(None),
                }
                self.store.save();
                self.sort();
            }
            Cmd::DownloadNext(m, n) => {
                let wanted: Vec<usize> = (0..self.library[m].chapters.len())
                    .filter(|c| !self.store.progress(&key(&self.library[m].chapters[*c].path)).read)
                    .filter(|c| self.can_download(m, *c))
                    .take(n)
                    .collect();
                self.download_some(m, wanted);
            }
            Cmd::DownloadAll(m) => {
                let wanted: Vec<usize> = (0..self.library[m].chapters.len()).filter(|c| self.can_download(m, *c)).collect();
                self.download_some(m, wanted);
            }
            Cmd::ChapterMenu(m, c) => {
                let chapter = &self.library[m].chapters[c];
                let k = key(&chapter.path);
                let read = self.store.progress(&k).read;
                let mut items = vec![
                    (if read { tr("Mark as unread") } else { tr("Mark as read") }.to_string(), None, Cmd::ToggleRead(m, c)),
                    (if self.store.bookmarked(&k) { tr("Remove bookmark") } else { tr("Bookmark") }.into(), None, Cmd::Bookmark(m, c)),
                ];
                if c > 0 {
                    items.push((tr("Mark previous as read").into(), None, Cmd::ReadBefore(m, c)));
                }
                if self.can_download(m, c) {
                    items.push((tr("Download").into(), None, Cmd::Download(m, c)));
                } else if self.own_download(m, c).is_some() {
                    items.push((tr("Delete download").into(), None, Cmd::DeleteNow(m, c)));
                }
                let y = self.pointers.first().map_or(self.h / 2.0, |p| p.2).max(self.last_down.1);
                self.popup = Some(Popup { items, at: (self.w - 16.0 * self.dp, y) });
            }
            Cmd::Bookmark(m, c) => {
                let k = key(&self.library[m].chapters[c].path);
                let on = !self.store.bookmarked(&k);
                self.store.set_bookmark(&k, on);
                self.store.save();
                self.say(if on { tr("Bookmarked") } else { tr("Bookmark removed") });
            }
            Cmd::ReadBefore(m, c) => {
                for i in 0..c {
                    let k = key(&self.library[m].chapters[i].path);
                    let old = self.store.progress(&k);
                    if !old.read {
                        self.store.set_progress(&k, Progress { read: true, page: 0, ..old });
                    }
                }
                self.store.save();
                self.say(tr("Previous chapters marked as read"));
            }
            Cmd::DeleteNow(m, c) => {
                if let Some(file) = self.own_download(m, c) {
                    self.delete_files(vec![file]);
                    self.say(tr("Download deleted"));
                }
            }
            Cmd::ChapterView => {
                let v = self.store.chapter_view;
                let items = [
                    (tr("Unread only"), crate::store::UNREAD),
                    (tr("Downloaded only"), crate::store::SAVED),
                    (tr("Bookmarked only"), crate::store::MARKED),
                    (tr("Oldest first"), crate::store::OLDEST_FIRST),
                ];
                let items = items.into_iter().map(|(t, bit)| (t.to_string(), Some(v & bit != 0), Cmd::ChapterFilter(bit))).collect();
                self.popup = Some(Popup { items, at: (self.w - 8.0 * self.dp, self.top + 8.0 * self.dp) });
            }
            Cmd::ChapterFilter(bit) => {
                self.store.chapter_view ^= bit;
                self.store.touch();
                self.store.save();
                // The menu stays, as its marks change.
                self.run(Cmd::ChapterView);
            }
            Cmd::Settings => self.open_panel(Panel::Settings),
            Cmd::Section(which) => self.open_panel(Panel::Section(which)),
            Cmd::Themes => {
                let items = THEMES.iter().enumerate().map(|(i, name)| {
                    (tr(name).to_string(), Some(self.store.theme == i as u8), Cmd::Theme(i as u8))
                });
                self.choice(items.collect());
            }
            Cmd::Theme(theme) => {
                self.store.theme = theme;
                self.dress();
                self.store.touch();
                self.store.save();
            }
            Cmd::Languages => {
                let items = ["As the system", "English", "Українська"].iter().enumerate().map(|(i, name)| {
                    (tr(name).to_string(), Some(self.store.language == i as u8), Cmd::Language(i as u8))
                });
                self.choice(items.collect());
            }
            Cmd::Language(language) => {
                self.store.language = language;
                self.dress();
                self.store.touch();
                self.store.save();
            }
            Cmd::Motion => {
                self.store.motion = !self.store.motion;
                self.store.touch();
                self.store.save();
            }
            Cmd::DeleteAfter => {
                self.store.delete_after = (self.store.delete_after + 1) % 6;
                self.store.touch();
                self.store.save();
            }
            Cmd::Ahead => {
                self.store.ahead = match self.store.ahead {
                    0 => 2,
                    2 => 3,
                    3 => 5,
                    5 => 10,
                    _ => 0,
                };
                self.store.touch();
                self.store.save();
            }
            Cmd::StopDownload(m, c) => {
                let id = self.library[m].chapters[c].path.clone();
                self.unqueue(&id);
                self.say(tr("Download stopped"));
            }
            Cmd::Unqueue(i) => {
                if let Some(id) = self.store.queue.get(i).map(|d| d.id.clone()) {
                    self.unqueue(&id);
                }
            }
            Cmd::Downloads => self.open_panel(Panel::Downloads),
            Cmd::Statistics => {
                let stats = Stats::new(&self.store, &self.library, unix_now());
                self.stats = Some((stats, self.now));
                self.open_panel(Panel::Statistics);
            }
            Cmd::Period(period) => {
                self.period = period;
                if let Some(s) = &mut self.stats {
                    s.1 = self.now;
                }
            }
            Cmd::Extensions => {
                self.finding = false;
                self.keyboard = false;
                self.open_panel(Panel::Extensions);
            }
            Cmd::FindSite => {
                self.finding = true;
                self.keyboard = !self.desktop;
            }
            Cmd::ClearFind => {
                self.find.clear();
                self.site_list_changed();
            }
            Cmd::SiteLanguages => {
                let picked = &self.store.site_languages;
                let mut items = vec![(tr("All languages").to_string(), Some(picked.is_empty()), Cmd::SiteLanguage(None))];
                let mut last = "";
                for site in by_language(Site::all().into_iter()) {
                    let name = site.language();
                    if std::mem::replace(&mut last, name) != name {
                        items.push((tr(name).to_string(), Some(picked.contains(name)), Cmd::SiteLanguage(Some(name))));
                    }
                }
                self.popup = Some(Popup { items, at: (self.w - 8.0 * self.dp, self.top + 8.0 * self.dp) });
            }
            Cmd::SiteLanguage(which) => {
                let picked = &mut self.store.site_languages;
                match which {
                    None => picked.clear(),
                    Some(name) if !picked.remove(name) => drop(picked.insert(name.to_string())),
                    _ => {}
                }
                self.store.touch();
                self.store.save();
                self.site_list_changed();
                // The menu stays, for more than one.
                self.run(Cmd::SiteLanguages);
            }
            Cmd::Install(site) => {
                let yes = !self.store.installed(site);
                self.store.install(site, yes);
                self.store.save();
            }
            Cmd::AddRepo => {
                self.open_panel(Panel::Repo(String::new()));
                self.keyboard = !self.desktop;
            }
            Cmd::AddServer => {
                self.open_panel(Panel::Server(None, String::new()));
                self.keyboard = !self.desktop;
            }
            Cmd::RemoveRepo(i) => {
                if i < self.store.repos.len() {
                    let url = self.store.repos.remove(i);
                    if let Some(home) = url.strip_prefix(SERVER) {
                        self.store.keep_key(home, None);
                    }
                    // Sites that are in another list too stay.
                    for (repo, text) in self.store.lists().iter().filter(|l| self.store.repos.contains(l.0)) {
                        crate::source::parse_list(text, repo).unwrap_or_default().into_iter().for_each(|info| { Site::add(info); });
                    }
                    for site in Site::all().into_iter().filter(|s| s.info().repo == url) {
                        self.store.install(site, false);
                    }
                    self.store.keep_list(&url, None);
                    self.store.touch();
                    self.store.save();
                }
            }
            Cmd::RefreshRepos => {
                self.lists_asked = true;
                self.ask_lists();
                self.say(tr("Looking for new sites…"));
            }
            Cmd::PauseDownloads => {
                self.store.paused = !self.store.paused;
                for d in self.store.queue.clone() {
                    if self.store.paused {
                        self.loader.cancel(&d.id);
                        self.downloads.insert(d.id, (0, 0));
                    } else {
                        self.loader.push(Job::Download(d));
                    }
                }
                self.store.touch();
                self.store.save();
            }
            Cmd::ClearDownloads => {
                for d in std::mem::take(&mut self.store.queue) {
                    self.loader.cancel(&d.id);
                    self.downloads.remove(&d.id);
                }
                self.store.touch();
                self.store.save();
            }
            Cmd::CheckEvery => {
                const STEPS: [u64; 6] = [0, 6, 12, 24, 48, 168];
                let at = STEPS.iter().position(|h| *h == self.store.check_hours).unwrap_or(0);
                self.store.check_hours = STEPS[(at + 1) % STEPS.len()];
                self.store.touch();
                self.store.save();
            }
            Cmd::Adult => {
                self.store.adult = !self.store.adult;
                self.store.touch();
                self.store.save();
                // Indexes are read without them otherwise.
                if self.store.adult && !self.store.repos.is_empty() {
                    self.run(Cmd::RefreshRepos);
                }
            }
            Cmd::FetchNew => {
                self.store.fetch_new = !self.store.fetch_new;
                self.store.touch();
                self.store.save();
            }
            Cmd::Delete(m, c) => {
                let path = self.library[m].chapters[c].path.clone();
                if self.doomed.as_ref() != Some(&path) {
                    self.doomed = Some(path);
                    return;
                }
                self.doomed = None;
                if let Some(file) = self.own_download(m, c) {
                    self.delete_files(vec![file]);
                    self.say(tr("Download deleted"));
                }
            }
            Cmd::Read(m, c) => self.open_chapter(m, c, false),
            Cmd::Resume(m) => self.open_chapter(m, self.resume_at(m), false),
            Cmd::ToggleRead(m, c) => {
                let k = key(&self.library[m].chapters[c].path);
                let old = self.store.progress(&k);
                self.store.set_progress(&k, Progress { read: !old.read, page: 0, ..old });
                self.store.save();
                self.say(if old.read { tr("Marked as unread") } else { tr("Marked as read") });
            }
            Cmd::Back => {
                self.back();
            }
            Cmd::Rescan => {
                self.quiet = false;
                // Covers that could not be fetched get another chance.
                self.covers.retain(|_, c| c.is_some());
                self.rescan();
                let titles: Vec<_> = self.store.shelf.titles.iter().map(|t| (t.site, t.url.clone())).collect();
                for (site, url) in titles {
                    self.refreshing += usize::from(self.look_up(site, url));
                }
            }
            Cmd::Sort | Cmd::LibrarySheet(_) | Cmd::LibraryFilter(_) | Cmd::LibrarySort(_) | Cmd::LibraryDisplay(_) | Cmd::LibraryColumns | Cmd::LibraryBadge(_) => {
                self.shelving(cmd)
            }
            Cmd::DefaultMode => {
                self.store.default_mode = self.store.default_mode.next();
                self.store.touch();
                self.store.save();
            }
            Cmd::ReaderSettings => {
                if let Some(r) = &mut self.reader {
                    self.sheet = !self.sheet;
                    r.menu = true;
                } else {
                    self.open_panel(Panel::Section(Section::Reader));
                }
            }
            Cmd::Crop
            | Cmd::Background
            | Cmd::Gap
            | Cmd::StripWidth
            | Cmd::Counter
            | Cmd::Awake
            | Cmd::Taps
            | Cmd::Dim
            | Cmd::Pace
            | Cmd::Volume => self.change_look(cmd),
            Cmd::ReaderMode => {
                let Some(r) = &mut self.reader else { return };
                let page = r.shown();
                r.mode = r.mode.next();
                let mode = r.mode;
                r.jump(page);
                r.reset(self.loader.next_epoch());
                self.store.set_mode(&key(&self.library[r.manga].path), mode);
                self.say(tr(mode.label()));
            }
            Cmd::DefaultSpread => {
                self.store.default_spread = self.store.default_spread.next();
                self.store.touch();
                self.store.save();
            }
            Cmd::ReaderSpread => {
                let Some(r) = &mut self.reader else { return };
                if !r.room_for_two() {
                    return self.say(tr("The window is too narrow for two pages"));
                }
                r.jump(r.page);
                r.spread = r.spread.next();
                let spread = r.spread;
                self.store.set_spread(&key(&self.library[r.manga].path), spread);
                self.say(tr(spread.label()));
            }
            Cmd::Folder => self.actions.push(Action::ChooseFolder),
            Cmd::Grant => self.actions.push(Action::AskPermission),
            Cmd::Chapter(forward) => self.step_chapter(forward, false),
            Cmd::Search if self.site_list() => self.run(Cmd::FindSite),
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
            Cmd::Backups => {
                let own = self.loader.library().map(|d| d.join("backups"));
                self.open_panel(Panel::Backups(backup::find(&self.bases, self.root.as_ref(), own.as_deref())));
            }
            Cmd::CreateBackup => self.choice(vec![
                (tr("RustManga (.rsmanga): everything").into(), None, Cmd::Export(backup::Kind::Own)),
                (tr("For Mihon (.tachibk)").into(), None, Cmd::Export(backup::Kind::Mihon)),
            ]),
            Cmd::Export(kind) if self.desktop => self.actions.push(Action::SaveBackup(kind)),
            Cmd::Export(kind) => {
                let Some(dir) = self.loader.library().map(|d| d.join("backups")) else { return };
                if let Err(e) = std::fs::create_dir_all(&dir) {
                    return self.say(message(&format!("Cannot save: {e}")));
                }
                self.export_backup(&backup::free_path(&dir, &backup::file_name(kind, unix_now())), kind);
            }
            Cmd::PickBackup => self.actions.push(Action::ChooseBackup),
            Cmd::Import(i) => {
                let Some(Panel::Backups(found)) = &self.panel else { return };
                if let Some(f) = found.get(i).cloned() {
                    self.import_backup(&f.path);
                }
            }
        }
    }

    // ---- Online titles -------------------------------------------------

    /// Asks the open site for its first page of results, or for the next one.
    fn ask(&mut self, anew: bool) {
        let Some(b) = &mut self.browse else { return };
        if !anew && b.request.is_some() {
            return;
        }
        if anew {
            self.loader.drop_covers();
            let stays = |m: &&Manga| m.online.as_ref().is_none_or(|o| o.kept);
            let library: HashSet<&PathBuf> = self.library.iter().filter(stays).map(|m| &m.path).collect();
            self.awaited.retain(|id| library.contains(id));
            b.asked = b.query.trim().to_string();
            b.titles.clear();
            b.page = 0;
            self.scroll[5] = Scroll::default();
        }
        self.requests += 1;
        (b.request, b.error, b.more) = (Some(self.requests), None, false);
        self.loader.push(Job::Search(self.requests, b.site, b.asked.clone(), b.latest, b.page + 1));
    }

    fn open_site(&mut self, site: Site, query: String) {
        self.finding = false;
        self.keyboard = false;
        self.browse = Some(Browse {
            site,
            query,
            asked: String::new(),
            latest: self.store.latest,
            titles: Vec::new(),
            page: 0,
            more: false,
            error: None,
            request: None,
        });
        self.ask(true);
    }

    /// Opens the page of a title that a site has found.
    fn open_found(&mut self, t: Title) {
        let id = t.id();
        self.look = self.store.shelf.find(t.site, &t.url).is_none().then_some(t);
        self.rebuild();
        if let Some(m) = self.library.iter().position(|m| m.path == id) {
            self.run(Cmd::Open(m));
        }
    }

    fn start_hunt(&mut self, hunt: Hunt) {
        self.hunt = Some(hunt);
        self.scroll[10] = Scroll::default();
    }

    /// Asks every added site of the chosen languages.
    fn hunt_all(&mut self) {
        let sites = Site::all().into_iter().filter(|s| self.store.installed(*s));
        let sites = by_language(sites.filter(|s| self.store.site_languages.is_empty() || self.store.site_languages.contains(s.language())));
        let Some(h) = &mut self.hunt else { return };
        let query = h.query.trim().to_string();
        if query.is_empty() {
            return;
        }
        let (query, moving) = (query, h.moving.take());
        self.start_hunt(Hunt { asked: query.clone(), query, all: sites.len(), waiting: sites.into(), moving, ..Hunt::default() });
        self.hunt_on();
    }

    fn hunt_on(&mut self) {
        let Some(h) = &mut self.hunt else { return };
        while h.running.len() < HUNTERS {
            let Some(site) = h.waiting.pop_front() else { return };
            self.requests += 1;
            h.running.push((self.requests, site));
            self.loader.push(Job::Search(self.requests, site, h.asked.clone(), false, 1));
        }
    }

    /// Reads a title's cover again; the old one is shown until then.
    fn renew_cover(&mut self, path: &std::path::Path) {
        if let Some(m) = self.library.iter().find(|m| m.path == path) {
            self.loader.push(Job::Cover(Box::new(m.clone())));
        }
    }

    /// Asks for a cover, unless that was done.
    fn want_cover(&mut self, t: &Title) {
        let id = t.id();
        if !self.covers.contains_key(&id) && self.awaited.insert(id) {
            let (manga, _) = library::join(&[], &[], Some(t), &HashMap::new());
            manga.into_iter().for_each(|m| self.loader.push(Job::Cover(Box::new(m))));
        }
    }

    /// Puts the title on the screen in place of the one that was to be moved.
    fn move_here(&mut self, m: usize) {
        let Some(from) = self.hunt.as_ref().and_then(|h| h.moving.clone()) else { return };
        let Some(old) = self.library.iter().find(|m| m.path == from).cloned() else { return };
        let new = self.library[m].clone();
        if new.chapters.is_empty() {
            let looking = self.looking.contains(&new.path);
            return self.say(if looking { tr("Looking for chapters…") } else { tr("No chapters") });
        }
        library::transfer(&mut self.store, &old, &new);
        let place = |app: &App, id: &Path| app.library.iter().position(|m| m.path == id);
        if new.online.as_ref().is_some_and(|o| !o.kept) {
            self.keep(m);
        }
        if let Some(m) = place(self, &old.path).filter(|m| self.library[*m].online.as_ref().is_some_and(|o| o.kept)) {
            self.keep(m);
        }
        (self.look, self.hunt, self.browse, self.tab) = (None, None, None, Tab::Library);
        self.rebuild();
        self.manga = place(self, &new.path);
        self.say(fill("Moved to {}", &[&new.source]));
    }

    fn results(&mut self, n: u64, found: Result<Found, String>) {
        if let Some(h) = &mut self.hunt {
            if let Some(i) = h.running.iter().position(|r| r.0 == n) {
                let site = h.running.remove(i).1;
                match found {
                    Ok(f) => {
                        let mut titles = f.titles;
                        // The one to be moved is no place to move it to.
                        titles.retain(|t| h.moving.as_ref() != Some(&t.id()));
                        if !titles.is_empty() {
                            h.found.push((site, titles));
                        }
                    }
                    Err(_) => h.failed += 1,
                }
                return self.hunt_on();
            }
        }
        let Some(b) = self.browse.as_mut().filter(|b| b.request == Some(n)) else { return };
        b.request = None;
        match found {
            Ok(found) => {
                (b.page, b.more) = (b.page + 1, found.more && !found.titles.is_empty());
                let before = b.titles.len();
                // Lists move on between requests, so some come twice.
                for t in found.titles {
                    if b.titles.iter().any(|o| o.url == t.url) {
                        continue;
                    }
                    b.titles.push(t);
                }
                b.titles[before..].to_vec().iter().for_each(|t| self.want_cover(t));
            }
            // The button for more results stays, to try again.
            Err(e) => (b.error, b.more) = (Some(e), b.page > 0),
        }
    }

    /// Asks the site about a title. Returns false if that is under way.
    fn look_up(&mut self, site: Site, url: String) -> bool {
        let new = self.looking.insert(site.id(&url));
        if new {
            self.loader.push(Job::Title(site, url));
        }
        new
    }

    /// Looks for new chapters of an opened title, unless that was just done.
    fn look_again(&mut self, m: usize) {
        let Some((site, url)) = self.library[m].online.as_ref().map(|o| (o.site, o.url.clone())) else { return };
        let title = self.store.shelf.find(site, &url).or(self.look.as_mut());
        if title.is_some_and(|t| unix_now().saturating_sub(t.checked) > 3 * 3600) {
            self.look_up(site, url);
        }
    }

    fn title_found(&mut self, site: Site, url: &str, found: Result<Title, String>) {
        let id = site.id(url);
        self.looking.remove(&id);
        let refreshed = self.refreshing > 0;
        self.refreshing = self.refreshing.min(self.looking.len());
        match found {
            Ok(mut new) => {
                new.checked = unix_now();
                let looked = self.look.as_mut().filter(|t| t.id() == id);
                if let Some(old) = self.store.shelf.find(site, url).or(looked) {
                    let known: HashMap<&str, u64> = old.chapters.iter().map(|c| (c.url.as_str(), c.found)).collect();
                    // Chapters there from the start are not news.
                    if !known.is_empty() {
                        for c in &mut new.chapters {
                            c.found = known.get(c.url.as_str()).copied().unwrap_or_else(|| {
                                self.news += 1;
                                new.checked
                            });
                        }
                    }
                    // Keeps the place in the list when a site changes names.
                    new.name = std::mem::take(&mut old.name);
                    if old.cover.split('?').next() != new.cover.split('?').next() {
                        self.covers.remove(&id);
                    }
                    *old = new;
                }
                self.store.shelf.save();
                self.rebuild();
                self.fetch_found(&id);
            }
            Err(e) if !refreshed => self.say(e),
            // One missing title says little about the others.
            Err(_) => self.failed += 1,
        }
        if self.looking.is_empty() && (refreshed || self.news > 0) {
            let (news, failed) = (std::mem::take(&mut self.news), std::mem::take(&mut self.failed));
            // A look of the app's own only speaks up about news.
            if std::mem::take(&mut self.quiet) && news == 0 {
                return;
            }
            let news = if news == 0 { tr("No new chapters").into() } else { fill("New: {}", &[&chapters(news)]) };
            self.say(if failed == 0 { news } else { fill("{}, {} titles could not be checked", &[&news, &failed]) });
        }
    }

    /// Downloads the chapters just found, if the user wants that.
    fn fetch_found(&mut self, id: &Path) {
        let Some(m) = self.library.iter().position(|m| m.path == id && m.online.as_ref().is_some_and(|o| o.kept)) else { return };
        let Some(t) = self.store.shelf.titles.iter().find(|t| t.id() == id) else { return };
        if !self.store.fetch_new {
            return;
        }
        let checked = t.checked;
        let new: Vec<usize> = (0..self.library[m].chapters.len()).filter(|c| self.library[m].chapters[*c].found == checked).collect();
        new.into_iter().for_each(|c| self.download(m, c));
    }

    fn keep(&mut self, m: usize) {
        let manga = &self.library[m];
        let Some(o) = &manga.online else { return };
        let id = manga.path.clone();
        if o.kept {
            // Files on the disk become titles of their own again, with what
            // has been read of them in the meantime.
            for local in &self.local {
                for c in &local.chapters {
                    if let Some(twin) = manga.chapters.iter().find(|t| t.file.as_ref() == Some(&c.path)) {
                        if twin.path != c.path {
                            self.store.carry(&key(&twin.path), &key(&c.path), true);
                        }
                    }
                }
                if local.chapters.iter().any(|c| manga.chapters.iter().any(|t| t.file.as_ref() == Some(&c.path))) {
                    self.store.carry(&key(&id), &key(&local.path), true);
                }
            }
            let at = self.store.shelf.titles.iter().position(|t| t.id() == id);
            self.look = at.map(|i| self.store.shelf.titles.remove(i));
            self.say(tr("Removed from the library"));
        } else if let Some(t) = self.look.take_if(|t| t.id() == id) {
            self.store.shelf.titles.push(t);
            self.say(tr("Added to the library"));
        }
        self.store.shelf.save();
        self.store.save();
        self.rebuild();
    }

    /// Whether a chapter is online, not downloaded and not queued.
    fn can_download(&self, m: usize, c: usize) -> bool {
        let manga = &self.library[m];
        let chapter = &manga.chapters[c];
        manga.online.is_some() && chapter.url.is_some() && chapter.file.is_none() && !self.downloads.contains_key(&chapter.path)
    }

    /// A chapter's file, if this app downloaded it into its own folder.
    fn own_download(&self, m: usize, c: usize) -> Option<PathBuf> {
        let own = self.loader.library()?.join("downloads");
        self.library[m].chapters[c].file.clone().filter(|f| f.starts_with(&own))
    }

    /// Deletes downloads of this app; anything else stays.
    fn delete_files(&mut self, files: Vec<PathBuf>) {
        let Some(own) = self.loader.library().map(|l| l.join("downloads")) else { return };
        let mut any = false;
        for file in files.iter().filter(|f| f.starts_with(&own)) {
            if let Err(e) = std::fs::remove_file(file) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    self.say(fill("Cannot delete: {}", &[&e]));
                    continue;
                }
            }
            any = true;
            for c in self.library.iter_mut().flat_map(|m| &mut m.chapters).filter(|c| c.file.as_ref() == Some(file)) {
                c.file = None;
            }
            self.saved.retain(|_, f| f != file);
        }
        if any {
            self.rescan();
        }
    }

    fn download_some(&mut self, m: usize, chapters: Vec<usize>) {
        if chapters.is_empty() {
            return self.say(tr("Nothing to download"));
        }
        let n = chapters.len();
        for c in chapters {
            self.download(m, c);
        }
        self.say(fill("Queued: {}", &[&count(n, CHAPTERS)]));
    }

    fn download(&mut self, m: usize, c: usize) {
        let manga = &self.library[m];
        let chapter = &manga.chapters[c];
        let (Some(o), Some(url)) = (&manga.online, &chapter.url) else { return };
        if chapter.file.is_some() || self.downloads.contains_key(&chapter.path) {
            return;
        }
        let group = if chapter.group.is_empty() { String::new() } else { format!("{}_", chapter.group) };
        let name = library::file_name(&format!("{group}{}", chapter.name));
        let d = Download {
            site: o.site,
            url: url.clone(),
            id: chapter.path.clone(),
            title: manga.title.clone(),
            name: format!("{name}_{}", o.site.hashes(&o.url, url)[0]),
        };
        self.downloads.insert(chapter.path.clone(), (0, 0));
        if !self.store.paused {
            self.loader.push(Job::Download(d.clone()));
        }
        self.store.queue.push(d);
        self.store.touch();
        self.store.save();
    }

    /// Takes a download out of the queue, and stops it if it is running.
    fn unqueue(&mut self, id: &Path) {
        self.loader.cancel(id);
        self.downloads.remove(id);
        self.store.queue.retain(|d| d.id != id);
        self.store.touch();
        self.store.save();
    }

    fn downloaded(&mut self, id: PathBuf, file: Result<PathBuf, String>) {
        let queued = self.store.queue.iter().any(|d| d.id == id);
        match file {
            Ok(file) => {
                self.downloads.remove(&id);
                for c in self.library.iter_mut().flat_map(|m| &mut m.chapters).filter(|c| c.path == id) {
                    c.file.get_or_insert_with(|| file.clone());
                }
                self.saved.insert(id.clone(), file);
                if self.downloads.is_empty() {
                    self.rescan();
                }
            }
            // Stopped by the pause; it goes on later.
            Err(_) if self.store.paused && queued => {
                self.downloads.insert(id.clone(), (0, 0));
                return;
            }
            Err(e) => {
                if self.downloads.remove(&id).is_some() {
                    self.say(fill("Not downloaded: {}", &[&message(&e)]));
                }
            }
        }
        self.store.queue.retain(|d| d.id != id);
        self.store.touch();
        self.store.save();
    }

    fn page_kept(&mut self, keep: Keep, result: Result<PathBuf, String>) {
        match (keep, result) {
            (_, Err(e)) => self.say(format!("{}: {}", tr("The page was not saved"), message(&e))),
            (Keep::Save(_), Ok(file)) => {
                let dir = file.parent().unwrap_or(&file).display();
                self.say(fill("Saved to {}", &[&dir]));
            }
            (Keep::Share(_), Ok(file)) => self.actions.push(Action::Share(file)),
            (Keep::Cover(path), Ok(_)) => {
                self.renew_cover(&path);
                self.say(tr("This is the cover now"));
            }
        }
    }

    fn open_panel(&mut self, panel: Panel) {
        if matches!(self.panel, Some(Panel::Settings | Panel::Section(_))) {
            self.under.extend(self.panel.take().map(|p| (p, self.scroll[4].y)));
        }
        self.panel = Some(panel);
        self.scroll[4] = Scroll::default();
    }

    /// A menu of values, at the row that was tapped.
    fn choice(&mut self, items: Vec<(String, Option<bool>, Cmd)>) {
        let at = (self.w - 16.0 * self.dp, self.last_down.1);
        self.popup = Some(Popup { items, at });
    }

    /// Saves a backup and tells what went into it.
    pub fn export_backup(&mut self, path: &Path, kind: backup::Kind) {
        if !self.scanned {
            return self.say(tr("Wait until the library is ready"));
        }
        self.store.save();
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let lines = match backup::write(path, kind, &self.library, &self.store, unix_now()) {
            Err(e) => vec![(tr("No backup was made").to_string(), message(&e)), (tr("File").into(), name)],
            Ok(w) => {
                let folder = path.parent().unwrap_or(path).display().to_string();
                let titles = if kind == backup::Kind::Own { tr("Online titles") } else { tr("Titles") };
                let mut lines = vec![
                    (tr("Backup created").to_string(), name),
                    (tr("Folder").into(), folder),
                    (titles.into(), w.titles.to_string()),
                    (tr("With reading progress").into(), chapters(w.chapters)),
                ];
                if w.left_out > 0 {
                    let what = tr("Downloads of sites that are not known here, or of titles not in the library");
                    lines.push((fill("Left out: {}", &[&count(w.left_out, TITLES)]), what.into()));
                }
                lines
            }
        };
        self.open_panel(Panel::Report(tr("Backup"), lines));
    }

    /// Adds what a backup of this app or of Mihon holds.
    pub fn import_backup(&mut self, path: &Path) {
        if self.reader.is_some() {
            self.close_reader();
        }
        if !self.scanned {
            return self.say(tr("Wait until the library is ready"));
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let lines = match backup::open(path) {
            Err(e) => vec![(tr("Nothing was imported").into(), message(&e)), (tr("File").into(), name)],
            Ok(backup::Either::Own(b)) => self.import_own(&b, name),
            Ok(backup::Either::Mihon(b)) => self.import_mihon(&b, name),
        };
        self.manga = None;
        self.open_panel(Panel::Report(tr("Restore backup"), lines));
    }

    fn import_own(&mut self, b: &backup::Own, name: String) -> Vec<(String, String)> {
        // Sites first: titles need them.
        for url in b.lists() {
            if !self.store.repos.contains(&url) {
                self.store.repos.push(url.clone());
            } else if !self.store.unread_lists.contains(&url) {
                // What is known here is at least as new.
                continue;
            }
            match b.sites.get(&url).and_then(|t| Some((t, crate::source::parse_list(t, &url).ok()?))) {
                Some((text, list)) => {
                    for info in list {
                        Site::add(info);
                    }
                    self.store.keep_list(&url, Some(text));
                    self.store.unread_lists.retain(|r| *r != url);
                }
                None => self.ask_list(&url),
            }
        }
        self.store.shelf.revive();
        let added = self.store.shelf.merge(&b.online);
        let shelf = &self.store.shelf;
        self.look.take_if(|l| shelf.titles.iter().any(|t| t.id() == l.id()));
        self.store.shelf.save();
        self.rebuild();
        let r = backup::restore(b, &self.library, &mut self.store);
        self.store.save();
        self.dress();
        self.sort();
        vec![
            (tr("Backup restored").into(), name),
            (tr("Online titles added").into(), added.to_string()),
            (tr("Newly marked as read").into(), chapters(r.read)),
            (tr("Continue from the saved page").into(), chapters(r.started)),
            (tr("New bookmarks").into(), r.bookmarks.to_string()),
            (tr("New categories").into(), r.categories.to_string()),
            (tr("Settings").into(), tr("As in the backup").into()),
        ]
    }

    fn import_mihon(&mut self, b: &Backup, name: String) -> Vec<(String, String)> {
        let (titles, others) = b.online();
        let others = others.into_iter().collect::<Vec<_>>().join(", ");
        let before = self.store.shelf.titles.len();
        for t in titles {
            // Sites with titles in Mihon's library are wanted here too.
            self.store.install(t.site, true);
            if self.store.shelf.find(t.site, &t.url).is_none() {
                self.look.take_if(|l| l.id() == t.id());
                self.store.shelf.titles.push(t);
            }
        }
        let added = self.store.shelf.titles.len() - before;
        self.store.shelf.save();
        self.rebuild();
        let r = backup::import(b, &self.library, &mut self.store);
        self.store.save();
        self.sort();
        let mut lines = vec![
            (tr("Import finished").to_string(), name),
            (tr("Online titles added").into(), added.to_string()),
            (tr("Titles found in both").into(), fill("{} of {} here", &[&r.titles, &self.kept])),
            (tr("Newly marked as read").into(), chapters(r.read)),
            (tr("Continue from the saved page").into(), chapters(r.started)),
            (tr("New categories").into(), r.categories.to_string()),
            (tr("Read in Mihon, but not found here").into(), chapters(r.missing)),
        ];
        if !others.is_empty() {
            lines.push((tr("Sources this app does not know").into(), others));
        }
        lines
    }

    // ---- Text input ----------------------------------------------------

    /// The text field in use, if there is one on the screen.
    fn field(&mut self) -> Option<&mut String> {
        if self.reader.is_none() && self.finding && self.site_list() {
            return Some(&mut self.find);
        }
        match (&self.reader, &mut self.panel, self.manga, self.tab) {
            (None, Some(Panel::Name(_, text) | Panel::Repo(text) | Panel::Server(_, text)), ..) => Some(text),
            (None, None, None, Tab::Library) => self.search.as_mut(),
            (None, None, None, Tab::Browse) => match &mut self.browse {
                Some(b) => Some(&mut b.query),
                None => self.hunt.as_mut().map(|h| &mut h.query),
            },
            _ => None,
        }
    }

    /// Whether keys should type instead of being shortcuts.
    pub fn typing(&mut self) -> bool {
        self.field().is_some()
    }

    /// What the field in use is for and holds, while a keyboard is up.
    pub fn field_text(&mut self) -> Option<(Field, String)> {
        let kind = match self.panel {
            Some(Panel::Name(..)) => Field::Name,
            Some(Panel::Repo(_) | Panel::Server(..)) => Field::Address,
            _ => Field::Search,
        };
        if !self.keyboard {
            return None;
        }
        self.field().map(|text| (kind, text.clone()))
    }

    /// The system's keyboard has changed the whole text of the field.
    pub fn set_field(&mut self, typed: &str) {
        self.edit(|text| *text = typed.chars().filter(|c| !c.is_control()).collect());
    }

    /// How much the system's keyboard covers; `None` for the one drawn here.
    /// Says whether that is new.
    pub fn set_keys(&mut self, keys: Option<f32>) -> bool {
        std::mem::replace(&mut self.keys, keys) != keys
    }

    /// The system's keyboard was put away.
    pub fn keyboard_gone(&mut self) {
        self.keyboard = false;
    }

    pub fn text(&mut self, typed: &str) {
        self.edit(|text| text.extend(typed.chars().filter(|c| !c.is_control())));
    }

    fn edit(&mut self, change: impl FnOnce(&mut String)) {
        let most = if matches!(self.panel, Some(Panel::Repo(_) | Panel::Server(..))) { 500 } else { 100 };
        let Some(text) = self.field() else { return };
        change(text);
        if text.chars().count() > most {
            *text = text.chars().take(most).collect();
        }
        if self.panel.is_none() && self.tab == Tab::Library {
            self.scroll[0] = Scroll::default();
            self.sort();
        } else if self.site_list() {
            self.site_list_changed();
        }
    }

    /// Other sites are listed now, so from the top.
    fn site_list_changed(&mut self) {
        self.scroll[if self.panel.is_some() { 4 } else { 5 }] = Scroll::default();
    }

    fn change_look(&mut self, cmd: Cmd) {
        let l = &mut self.store.look;
        match cmd {
            Cmd::Crop => l.crop = !l.crop,
            Cmd::Background => l.background = (l.background + 1) % 3,
            Cmd::Gap => l.gap = !l.gap,
            Cmd::StripWidth => l.width = if l.width <= 7 { 10 } else { l.width - 1 },
            Cmd::Counter => l.counter = !l.counter,
            Cmd::Awake => l.awake = !l.awake,
            Cmd::Taps => l.taps = (l.taps + 1) % 3,
            Cmd::Dim => l.dim = (l.dim + 2) % 8,
            Cmd::Volume => l.volume = !l.volume,
            Cmd::Pace => l.pace = l.pace % 9 + 1,
            _ => return,
        }
        let l = *l;
        self.store.touch();
        self.store.save();
        let Some(r) = &mut self.reader else { return };
        match cmd {
            Cmd::Crop => {
                r.crop = l.crop;
                r.reset(self.loader.next_epoch());
            }
            Cmd::Gap => r.set_gap(if l.gap { 16.0 * self.dp } else { 0.0 }),
            Cmd::Awake => self.actions.push(Action::KeepScreenOn(l.awake)),
            _ => {}
        }
    }

    /// The reader's settings, as icon, name, value and command; values that
    /// are on or off come as `None` and `Some(on)`.
    fn look_rows(&self) -> Vec<(Icon, &'static str, String, Option<bool>, Cmd)> {
        let l = self.store.look;
        let background = [tr("Black"), tr("Grey"), tr("White")][l.background as usize % 3];
        let width = if l.width >= 10 { tr("Whole window").to_string() } else { format!("{}%", l.width as u32 * 10) };
        let taps = [tr("Left and right side"), tr("The other way round"), tr("Only show the menu")][l.taps as usize % 3];
        let dim = if l.dim == 0 { tr("Off").to_string() } else { format!("{}%", l.dim as u32 * 10) };
        let mut rows = vec![
            (Icon::ReaderMode, tr("Crop borders"), String::new(), Some(l.crop), Cmd::Crop),
            (Icon::Book, tr("Background"), background.into(), None, Cmd::Background),
            (Icon::TwoPages, tr("Space between strip pages"), String::new(), Some(l.gap), Cmd::Gap),
            (Icon::ExpandMore, tr("Width of the strip"), width, None, Cmd::StripWidth),
            (Icon::Info, tr("Page number"), String::new(), Some(l.counter), Cmd::Counter),
            (Icon::Play, tr("Tapping turns pages"), taps.into(), None, Cmd::Taps),
            (Icon::Stop, tr("Darken pages"), dim, None, Cmd::Dim),
            (Icon::Speed, tr("Auto-scroll speed"), fill("{} of {}", &[&l.pace, &9]), None, Cmd::Pace),
            (Icon::Waiting, tr("Keep the screen on"), String::new(), Some(l.awake), Cmd::Awake),
        ];
        if !self.desktop {
            rows.push((Icon::Keyboard, tr("Volume keys turn pages"), String::new(), Some(l.volume), Cmd::Volume));
        }
        rows
    }

    fn add_repo(&mut self, text: String) {
        let url = if text.contains("://") { text } else { format!("https://{text}") };
        if crate::web::host(&url).is_empty() || !url.starts_with("http") || url.contains(char::is_whitespace) {
            return self.say(tr("Type the address of a list of sites"));
        }
        if self.store.repos.contains(&url) {
            return self.say(tr("This list is already added"));
        }
        self.store.repos.push(url.clone());
        self.store.touch();
        self.store.save();
        self.lists_asked = true;
        self.ask_list(&url);
        self.keyboard = false;
        self.open_panel(Panel::Extensions);
        self.say(tr("Looking for new sites…"));
    }

    /// First the address of a server is typed, then the key.
    fn add_server(&mut self, home: Option<String>, text: String) {
        let Some(home) = home else {
            // At home few have a certificate.
            let home = if text.contains("://") { text } else { format!("http://{text}") };
            let home = home.trim_end_matches('/').to_string();
            if crate::web::host(&home).is_empty() || !home.starts_with("http") || home.contains(char::is_whitespace) {
                return self.say(tr("Type the address of your server"));
            }
            self.panel = Some(Panel::Server(Some(home), String::new()));
            return;
        };
        if text.is_empty() {
            return self.say(tr("Type the key first"));
        }
        self.store.keep_key(&home, Some(&text));
        let url = format!("{SERVER}{home}");
        if !self.store.repos.contains(&url) {
            self.store.repos.push(url.clone());
        }
        self.store.touch();
        self.store.save();
        self.lists_asked = true;
        self.ask_list(&url);
        self.keyboard = false;
        self.open_panel(Panel::Extensions);
        self.say(tr("Asking the server…"));
    }

    /// A list of sites has arrived.
    fn list_found(&mut self, url: &str, text: Result<String, String>) {
        self.reading_list.take_if(|r| r.0 == url);
        // The app looks at them by itself too, and says nothing then.
        let asked = self.lists_asked || self.store.unread_lists.iter().any(|r| r == url);
        if !self.store.repos.iter().any(|r| r == url) {
            return;
        }
        match text.and_then(|t| crate::source::parse_list(&t, url).map(|l| (t, l))) {
            Ok((text, list)) => {
                let n = list.len();
                for info in list {
                    let site = Site::add(info);
                    if asked && url.starts_with(SERVER) {
                        self.store.install(site, true);
                        self.store.save();
                    }
                }
                self.store.keep_list(url, Some(&text));
                self.store.unread_lists.retain(|r| r != url);
                if self.store.shelf.revive() {
                    self.rebuild();
                }
                if asked && url.starts_with(SERVER) {
                    self.say(tr("The server is added"));
                } else if asked {
                    self.say(fill("In the list: {}", &[&count(n, SITES)]));
                }
            }
            Err(_) if !asked => {}
            // Most often a mistyped address.
            Err(e) if e == crate::web::GONE => self.say(fill("There is no list at {}", &[&url])),
            Err(e) => self.say(format!("{}: {}", message(&e), crate::web::host(url))),
        }
    }

    /// Asks for a list of sites.
    fn ask_list(&self, url: &str) {
        self.loader.push(Job::Repo(url.to_string(), self.store.lists().remove(url), self.store.adult));
    }

    fn ask_lists(&mut self) {
        for url in &self.store.repos {
            self.ask_list(url);
        }
        self.store.lists_read = unix_now();
        self.store.touch();
    }

    fn name_category(&mut self, old: Option<String>) {
        let text = old.clone().unwrap_or_default();
        self.open_panel(Panel::Name(old, text));
        self.keyboard = !self.desktop;
    }

    /// Enter: saves a name, or opens what the search has found.
    fn enter(&mut self) {
        if let Some(Panel::Repo(text)) = &self.panel {
            let text = text.trim().to_string();
            return self.add_repo(text);
        }
        if let Some(Panel::Server(home, text)) = &self.panel {
            let (home, text) = (home.clone(), text.trim().to_string());
            return self.add_server(home, text);
        }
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
                return self.say(if empty { tr("Type a name first") } else { tr("This category already exists") });
            }
            // A category made from a manga's page is meant for that manga.
            if let (Some(m), None, Some(name)) = (self.manga, old, self.store.categories.last().cloned()) {
                self.store.toggle_category(&key(&self.library[m].path), &name);
            }
            self.store.save();
            self.sort();
            self.keyboard = false;
            self.open_panel(Panel::Categories(None));
        } else if self.site_list() && self.finding {
            // The first site found; phones only put the keyboard away.
            let first = by_language(Site::all().into_iter().filter(|s| self.store.installed(*s) && self.looked_for(*s)));
            if std::mem::take(&mut self.keyboard) {
                self.finding = false;
            } else if let (None, false, Some(site)) = (&self.panel, self.find.trim().is_empty(), first.first()) {
                self.run(Cmd::Site(*site));
            }
        } else if self.tab == Tab::Browse && self.typing() {
            self.keyboard = false;
            if self.browse.is_some() { self.ask(true) } else { self.hunt_all() }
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
        self.stirred = true;
        match kind {
            Touch::Down => {
                self.last_down = (x, y);
                self.down(id, x, y)
            }
            Touch::Move => self.moved(id, x, y),
            Touch::Up => self.up(id, x, y),
            Touch::Cancel => {
                self.pointers.clear();
                self.end_drag((0.0, 0.0));
                self.gesture = Gesture::None;
                self.pressed = None;
            }
        }
    }

    /// Whether a finger or mouse button is down.
    pub fn touching(&self) -> bool {
        !self.pointers.is_empty()
    }

    fn down(&mut self, id: i32, x: f32, y: f32) {
        self.pressed = None;
        self.pointers.retain(|p| p.0 != id);
        self.pointers.push((id, x, y));
        let pages = self.reader.as_ref().is_some_and(|r| !r.menu);
        if self.pointers.len() == 2 && pages {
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
        if let Some(held) = self.hold_bar(x, y) {
            self.gesture = Gesture::Bar(held);
            self.drag_bar(held, y);
        }
        if self.gesture == Gesture::Tap && self.store.motion && self.reader.is_none() {
            let under = self.hits.iter().rev().find(|h| h.0.contains(x, y));
            self.pressed = under
                .filter(|h| !matches!(h.1, Cmd::Nothing | Cmd::ClosePopup | Cmd::LibrarySheet(None)))
                .map(|h| (h.0, self.now, None));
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
            self.pressed = None;
            self.last = (x, y, self.now);
            return;
        }
        if self.gesture == Gesture::Slider {
            self.slide(x);
        }
        if let Gesture::Bar(held) = self.gesture {
            self.drag_bar(held, y);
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
        if let Some(p) = &mut self.pressed {
            p.2 = Some(self.now);
        }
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
            // A finger that only touched the bar meant what is under it.
            Gesture::Bar(_) if !self.desktop && (y - self.start.1).abs() < 8.0 * self.dp && self.now - self.start.2 < 0.3 => {
                self.tap(x, y);
            }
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
            Step::Moved => {
                self.flow = self.flow.map(|_| self.now + self.store.look.seconds());
                self.note_progress();
            }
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
        if self.flow.is_some() {
            r.menu = true;
            return;
        }
        if r.menu {
            r.menu = false;
            self.sheet = false;
            return;
        }
        // Pager: left and right thirds. Strip: Mihon's L-shaped zones.
        let third = |v: f32, of: f32| (v / of * 3.0) as i32;
        let taps = self.store.look.taps;
        let side = if taps == 2 {
            None
        } else if r.strip() {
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
        let side = side.map(|forward| forward != (taps == 1));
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
        self.last_down = (x, y);
        if let Some((_, Some(long))) = self.hit(x, y) {
            self.run(long);
        } else {
            self.press_page(x, y);
        }
    }

    /// Offers what can be done with the page at a point, if there is one.
    fn press_page(&mut self, x: f32, y: f32) -> bool {
        let page = self.reader.as_ref().filter(|r| !r.menu && self.popup.is_none()).and_then(|r| r.page_at(x, y));
        if let Some(i) = page {
            self.run(Cmd::PageMenu(i));
        }
        page.is_some()
    }

    /// Mouse wheel or touchpad; `dy` is positive towards the top.
    pub fn wheel(&mut self, dy: f32, x: f32, y: f32, zoom: bool, now: f64) {
        self.stirred = true;
        let i = self.view_index();
        let notch = 50.0 * self.dp;
        let Some(r) = &mut self.reader else {
            self.scroll[i].v = 0.0;
            return self.scroll[i].by(-dy);
        };
        if zoom {
            r.zoom_at(1.15f32.powf(dy / notch), x, y);
        } else if r.strip() {
            r.glide(-dy);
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

    /// Two fingers moving on a touchpad that tells when they come and go. The
    /// system sends such steps ready smoothed, and goes on with steps of its own
    /// (momentum) after the fingers left. Those only scroll: they never turn a
    /// page, or one swipe would turn several.
    pub fn swipe(&mut self, dx: f32, dy: f32, phase: Phase, x: f32, y: f32, now: f64) {
        let gap = now - self.pad.last;
        self.stirred = true;
        match phase {
            Phase::Start => {
                // Momentum starts right as the fingers leave.
                let momentum = self.pad.state == PadState::Lifted && gap < 0.06;
                self.end_swipe(false);
                self.pad = Pad { state: if momentum { PadState::Momentum } else { PadState::Fingers }, last: now, ..Pad::default() };
            }
            // A precise mouse wheel tells no start.
            Phase::Move if matches!(self.pad.state, PadState::None | PadState::Lifted) => return self.wheel(dy, x, y, false, now),
            Phase::Move => {}
            Phase::End => {
                let fingers = self.pad.state == PadState::Fingers;
                self.end_swipe(gap < 0.1);
                self.pad.state = if fingers { PadState::Lifted } else { PadState::None };
                self.pad.last = now;
                return;
            }
        }
        self.pad.last = now;
        let i = self.view_index();
        let (dp, momentum) = (self.dp, self.pad.state == PadState::Momentum);
        let Some(r) = &mut self.reader else {
            self.scroll[i].v = 0.0;
            return self.scroll[i].by(-dy);
        };
        if r.strip() {
            r.grab();
            r.drag(dx, dy);
            return self.note_progress();
        }
        if r.zoom > 1.0 {
            return r.pan_by(dx, dy);
        }
        if momentum {
            return;
        }
        let pad = &mut self.pad;
        pad.sum = (pad.sum.0 + dx, pad.sum.1 + dy);
        if pad.across.is_none() && pad.sum.0.abs().max(pad.sum.1.abs()) > 6.0 * dp {
            pad.across = Some(pad.sum.0.abs() > pad.sum.1.abs());
        }
        match pad.across {
            // Sideways, the page follows the fingers.
            Some(true) => {
                pad.speed = pad.speed * 0.6 + dx / (gap as f32).clamp(0.004, 0.1) * 0.4;
                r.drag(dx, 0.0);
            }
            // Up or down, a swipe is one page.
            Some(false) if !pad.spent && pad.sum.1.abs() >= 40.0 * dp => {
                pad.spent = true;
                let step = r.turn(pad.sum.1 < 0.0);
                self.after_step(step);
            }
            _ => {}
        }
    }

    /// Lets go of a page that followed the fingers.
    fn end_swipe(&mut self, moving: bool) {
        if self.pad.state != PadState::Fingers || self.pad.across != Some(true) {
            return;
        }
        let speed = if moving { self.pad.speed } else { 0.0 };
        self.pad.state = PadState::None;
        if let Some(r) = self.reader.as_mut().filter(|r| !r.strip() && r.zoom == 1.0) {
            let step = r.release(speed, 0.0);
            self.after_step(step);
        }
    }

    /// Two fingers moving apart or together on a touchpad.
    pub fn magnify(&mut self, by: f32, x: f32, y: f32) {
        self.stirred = true;
        if let Some(r) = self.reader.as_mut().filter(|_| by.is_finite()) {
            r.zoom_at((1.0 + by).clamp(0.5, 2.0), x, y);
            self.note_progress();
        }
    }

    /// The part of its lane that a list's bar takes up.
    fn thumb(&self) -> Option<Rect> {
        let (i, lane) = self.lane?;
        let s = &self.scroll[i];
        let h = (lane.h * lane.h / (lane.h + s.max)).max(44.0 * self.dp).min(lane.h);
        Some(Rect { y: lane.y + (lane.h - h) * (s.y / s.max).clamp(0.0, 1.0), h, ..lane })
    }

    /// Whether the bar of the list is taken hold of here, and how far below its
    /// top. A mouse may also press beside it, to go there; fingers need more
    /// room, but should not hit it by chance.
    fn hold_bar(&self, x: f32, y: f32) -> Option<f32> {
        let (dp, (i, lane)) = (self.dp, self.lane?);
        if self.reader.is_some() || i != self.view_index() {
            return None;
        }
        let (thumb, wide) = (self.thumb()?, if self.desktop { 14.0 } else { 24.0 } * dp);
        if x < lane.x + lane.w - wide || x > lane.x + lane.w || y < lane.y || y > lane.y + lane.h {
            return None;
        }
        let around = if self.desktop { 0.0 } else { 8.0 * dp };
        if y >= thumb.y - around && y <= thumb.y + thumb.h + around {
            Some(y - thumb.y)
        } else {
            self.desktop.then_some(thumb.h / 2.0)
        }
    }

    fn drag_bar(&mut self, held: f32, y: f32) {
        let (Some((i, lane)), Some(thumb)) = (self.lane, self.thumb()) else { return };
        let s = &mut self.scroll[i];
        s.v = 0.0;
        s.y = ((y - held - lane.y) / (lane.h - thumb.h).max(1.0) * s.max).clamp(0.0, s.max);
    }

    /// The bar at the right of a list that is longer than its place, `lane`.
    /// Each list on the screen calls this, so that the topmost one counts.
    fn scroll_bar(&mut self, p: &mut Painter, i: usize, lane: Rect) {
        let dp = self.dp;
        let end = if self.keyboard && self.typing() { self.keyboard_top() } else { self.h };
        let lane = Rect { y: lane.y + 4.0 * dp, h: (lane.y + lane.h).min(end) - lane.y - 8.0 * dp, ..lane };
        self.lane = (self.scroll[i].max > 8.0 * dp && lane.h > 88.0 * dp).then_some((i, lane));
        let Some(t) = self.thumb() else { return };
        let held = matches!(self.gesture, Gesture::Bar(_)) && i == self.view_index();
        let w = if held { 7.0 } else { 4.0 } * dp;
        let r = Rect { x: lane.x + lane.w - w - 3.0 * dp, w, ..t };
        p.faded(r, if held { 1.0 } else { 0.55 }, |p| p.round_rect(r, w / 2.0, if held { ink::primary() } else { ink::dim() }));
    }

    /// The small field that looks for a site, below the title.
    fn find_bar(&mut self, p: &mut Painter, top: f32) {
        let (dp, l) = (self.dp, self.left);
        let strip = Rect::new(l, top, self.w - l, FIND * dp);
        p.fill(strip, ink::bg());
        self.hits.push((strip, Cmd::Nothing, None));
        let r = Rect::new(l + 16.0 * dp, top + 2.0 * dp, (self.w - l - 32.0 * dp).min(440.0 * dp), 40.0 * dp);
        let cy = r.y + r.h / 2.0;
        if self.finding {
            p.round_rect(r, r.h / 2.0, ink::primary());
            p.round_rect(r.inset(1.5 * dp), r.h / 2.0, ink::high());
        } else {
            p.round_rect(r, r.h / 2.0, ink::high());
        }
        self.hits.push((r, Cmd::FindSite, self.finding.then_some(Cmd::PasteMenu)));
        p.icon(Icon::Search, r.x + 22.0 * dp, cy, 20.0 * dp, ink::dim());
        let (size, x, y) = (15.0 * dp, r.x + 42.0 * dp, cy + 5.0 * dp);
        let room = r.w - 84.0 * dp;
        let find = self.find.clone();
        let mut shown = find.as_str();
        while p.fonts.width(shown, size) > room {
            shown = &shown[shown.chars().next().map_or(0, char::len_utf8)..];
        }
        let end = x + p.fonts.width(shown, size);
        if find.is_empty() {
            let hint = p.fonts.fit(tr("Find a site"), size, room);
            p.text(&hint, size, x + if self.finding { 4.0 * dp } else { 0.0 }, y, ink::faint());
        } else {
            p.text(shown, size, x, y, ink::text());
            self.icon_button(p, r.x + r.w - 22.0 * dp, cy, Icon::Close, ink::dim(), Cmd::ClearFind);
        }
        if self.finding {
            p.fill(Rect::new(end + 1.0 * dp, r.y + 10.0 * dp, (2.0 * dp).max(1.0), 20.0 * dp), ink::primary());
        }
    }

    /// The button that picks languages, lit while some sites are hidden.
    fn language_button(&mut self, p: &mut Painter) {
        let ink = if self.store.site_languages.is_empty() { ink::dim() } else { ink::primary() };
        self.icon_button(p, self.w - 28.0 * self.dp, self.top + 32.0 * self.dp, Icon::Filter, ink, Cmd::SiteLanguages);
    }

    fn keyboard_top(&self) -> f32 {
        self.h - self.keys.unwrap_or(self.bottom + (5.0 * 46.0 + 8.0) * self.dp)
    }

    /// How much of a list that ends at `end` is under the keyboard.
    fn covered(&self, end: f32) -> f32 {
        if self.keyboard { (end - self.keyboard_top()).max(0.0) } else { 0.0 }
    }

    pub fn key(&mut self, key: Key) {
        self.stirred = true;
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
                self.sheet &= r.menu;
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
        if std::mem::take(&mut self.stirred) {
            self.count_time();
        }
        for k in &mut self.knobs {
            k.1 += (k.2 - k.1).clamp(-dt * 7.5, dt * 7.5);
        }
        self.arrived.retain(|_, t| now - *t < COVER_TIME);
        self.pressed = self.pressed.take().filter(|p| p.2.is_none_or(|up| now - up < 0.18));
        if self.started && self.next_check > 0 && unix_now() >= self.next_check && self.reader.is_none() {
            self.check_due();
        }
        if self.message.as_ref().is_some_and(|m| now > m.2) {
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
            } else if self.press_page(self.start.0, self.start.1) {
                self.gesture = Gesture::None;
            }
        }
        if self.pad.state == PadState::Fingers && now - self.pad.last > 1.0 {
            // The end of a swipe can get lost, as when the window changes.
            self.end_swipe(false);
        }
        let swiping = self.pad.state == PadState::Fingers && self.pad.across == Some(true);
        let held = swiping || matches!(self.gesture, Gesture::Drag | Gesture::Pinch | Gesture::Slider);
        for s in &mut self.scroll {
            if s.v != 0.0 {
                s.by(s.v * dt);
                s.v *= (-dt * 2.5).exp();
                if s.v.abs() < 20.0 || s.y <= 0.0 && s.v < 0.0 || s.y >= s.max && s.v > 0.0 {
                    s.v = 0.0;
                }
            }
        }
        self.flow_on(dt, held || !self.pointers.is_empty());
        if self.reader.as_ref().is_some_and(Reader::moving) {
            self.reader.as_mut().unwrap().tick(dt, held);
            self.note_progress();
        }
    }

    /// Moves the pages on by themselves. The menu stops that, and so does the
    /// end of the chapter.
    fn flow_on(&mut self, dt: f32, held: bool) {
        let Some(next) = self.flow else { return };
        let look = self.store.look;
        let done = self.reader.as_ref().is_none_or(|r| r.menu || r.finished());
        if done {
            self.flow = None;
            self.actions.push(Action::KeepScreenOn(self.reader.is_some() && look.awake));
            return self.note_progress();
        }
        let Some(r) = &mut self.reader else { return };
        if held || r.loading() || self.opening.is_some() {
            // A page is shown for its whole time.
            self.flow = Some(next.max(self.now + look.seconds()));
            return;
        }
        if r.strip() {
            r.flow(self.h / look.seconds() as f32 * dt);
        } else if self.now >= next {
            r.turn(true);
            self.flow = Some(self.now + look.seconds());
        } else {
            return;
        }
        // Someone is reading, though nothing is touched.
        self.stirred = true;
        self.note_progress();
    }

    // ---- Drawing -------------------------------------------------------

    fn now_shown(&self) -> View {
        let (depth, screen) = match (&self.reader, &self.panel, self.manga) {
            (Some(_), ..) => (99, 0),
            (_, Some(panel), _) => {
                let (typing, id) = match panel {
                    Panel::Backups(_) => (0, 1),
                    Panel::Report(..) => (1, 2),
                    Panel::Categories(_) => (0, 3),
                    Panel::Name(..) => (1, 4),
                    Panel::Downloads => (0, 5),
                    Panel::Statistics => (0, 40),
                    Panel::Extensions => (0, 6),
                    Panel::Repo(_) => (1, 7),
                    Panel::Server(home, _) => (1, 41 + home.is_some() as usize),
                    Panel::Settings => (0, 8),
                    Panel::News(..) => (0, 9),
                    Panel::Section(section) => (0, 10 + *section as usize),
                };
                (4 + self.under.len() + typing, id)
            }
            (.., Some(_)) => (3, 0),
            _ if self.tab == Tab::Browse && self.browse.is_some() => (1 + self.hunt.is_some() as usize, 0),
            _ if self.tab == Tab::Browse && self.hunt.is_some() => (1, 1),
            _ => (0, self.tab as usize),
        };
        let over = [
            self.popup.is_some(),
            depth == 0 && self.tab == Tab::Library && self.library_sheet.is_some(),
            self.update_dialog,
            self.reader.is_some() && self.sheet,
            self.reader.as_ref().is_some_and(|r| r.menu),
        ];
        let over = over.iter().enumerate().map(|(i, on)| (*on as u8) << i).sum();
        View { depth, screen, over, theme: self.store.theme }
    }

    /// Starts a movement when the screen is another than in the last frame.
    fn note_change(&mut self) {
        let view = self.now_shown();
        let Some(before) = self.view.replace(view).filter(|v| *v != view) else { return };
        let change = if view.depth > before.depth {
            Change::Deeper
        } else if view.depth < before.depth {
            Change::Back
        } else if view.screen != before.screen || view.theme != before.theme {
            Change::Fade
        } else if view.over & !before.over != 0 {
            Change::Open
        } else {
            Change::Close
        };
        if matches!(change, Change::Deeper | Change::Back | Change::Fade) {
            self.pressed = None;
            self.knobs.clear();
        }
        if !self.store.motion || self.frame.len() != self.w as usize * self.h as usize {
            self.motion = None;
            return;
        }
        // The last frame stays as the old screen; the new one gets other memory.
        let free = self.motion.take().map_or_else(|| std::mem::take(&mut self.spare), |m| m.old);
        let old = std::mem::replace(&mut self.frame, free);
        // One frame on, so that the first one already shows something new.
        self.motion = Some(Motion { change, start: self.now - 0.016, old });
    }

    /// How far below its place a sheet is that is just opening.
    fn lift(&self) -> f32 {
        match &self.motion {
            Some(m) if m.change == Change::Open => (1.0 - ease(m.at(self.now))) * 56.0 * self.dp,
            _ => 0.0,
        }
    }

    /// Where a switch is on its way between off and on.
    fn knob(&mut self, cmd: Cmd, on: bool) -> f32 {
        let to = on as u8 as f32;
        match self.knobs.iter_mut().find(|k| k.0 == cmd) {
            Some(k) if self.store.motion => {
                k.2 = to;
                k.1 * k.1 * (3.0 - 2.0 * k.1)
            }
            Some(k) => {
                (k.1, k.2) = (to, to);
                to
            }
            None => {
                self.knobs.push((cmd, to, to));
                to
            }
        }
    }

    /// How much of a cover shows, as it appears.
    fn shown_part(&self, id: &Path) -> f32 {
        self.arrived.get(id).map_or(1.0, |t| ease(((self.now - t) / COVER_TIME) as f32))
    }

    /// A light over what is being pressed.
    fn draw_pressed(&self, p: &mut Painter) {
        let Some((r, down, up)) = self.pressed else { return };
        let dp = self.dp;
        // Later while the finger is down, as it may be about to scroll.
        let alpha = match up {
            Some(up) => 1.0 - (self.now - up) as f32 / 0.18,
            None => ((self.now - down - 0.06) / 0.1).clamp(0.0, 1.0) as f32,
        };
        let small = r.w.max(r.h) <= 60.0 * dp;
        let round = Rect::new(r.x + r.w / 2.0 - 20.0 * dp, r.y + r.h / 2.0 - 20.0 * dp, 40.0 * dp, 40.0 * dp);
        let r = if small { round } else { r };
        let radius = if r.w >= (self.w - self.left) * 0.95 { 0.0 } else if r.h <= 50.0 * dp { r.h / 2.0 } else { 8.0 * dp };
        p.faded(r, alpha * 0.12, |p| p.round_rect(r, radius, ink::text()));
    }

    pub fn render(&mut self) -> &[u32] {
        let (w, h) = (self.w as usize, self.h as usize);
        self.note_change();
        let mut frame = std::mem::take(&mut self.frame);
        let mut fonts = std::mem::take(&mut self.fonts);
        frame.resize(w * h, ink::bg());
        let paper = [BLACK, hex(0x404040), WHITE][self.store.look.background as usize % 3];
        frame.fill(if self.reader.is_some() { paper } else { ink::bg() });
        self.hits.clear();
        self.slider = None;
        self.lane = None;
        self.left = 0.0;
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
            if self.rail() {
                self.left = 80.0 * self.dp;
            }
            match self.tab {
                Tab::Library => self.draw_library(&mut p),
                Tab::History => self.draw_history(&mut p),
                Tab::More => self.draw_more(&mut p),
                Tab::Browse => self.draw_browse(&mut p),
                Tab::Updates => self.draw_updates(&mut p),
            }
            self.draw_tabs(&mut p);
            // Over the tabs, as Mihon's sheets are.
            if let (Tab::Library, Some(page)) = (self.tab, self.library_sheet) {
                self.draw_library_sheet(&mut p, page);
            }
        }
        if self.keyboard && self.keys.is_none() && self.typing() {
            self.draw_keyboard(&mut p);
        }
        if let Some(popup) = self.popup.take() {
            self.draw_popup(&mut p, &popup);
            self.popup = Some(popup);
        }
        if self.update_dialog {
            self.draw_update_dialog(&mut p);
        }
        self.draw_pressed(&mut p);
        if let Some(m) = &self.motion {
            let t = m.at(self.now);
            let far = (30.0 * self.dp) as i32;
            let (gone, left) = ((ease(t) * far as f32) as i32, ((1.0 - ease(t)) * far as f32) as i32);
            let (out, come) = match m.change {
                Change::Deeper => (gone, -left),
                Change::Back => (-gone, left),
                _ => (0, 0),
            };
            let most = w as i32 - 1;
            cross(p.px, &m.old, w, (ease(t) * 256.0) as u32, out.clamp(-most, most), come.clamp(-most, most));
        }
        let waiting = self.opening.as_ref().map(|_| tr("Loading chapter…"));
        if let Some(text) = waiting.or(self.message.as_ref().map(|m| m.0.as_str())) {
            let dp = self.dp;
            let size = 14.0 * dp;
            let lines = p.fonts.wrap(text, size, self.w * 0.9 - 40.0 * dp, 3);
            let widest = lines.iter().map(|l| p.fonts.width(l, size)).fold(0.0, f32::max);
            let width = (widest + 40.0 * dp).min(self.w * 0.9);
            let line = 20.0 * dp;
            let height = 44.0 * dp + (lines.len().max(1) - 1) as f32 * line;
            let mut y = self.h - self.bottom - 106.0 * dp - height;
            if self.keyboard && self.keys.is_some() {
                // Nothing can be drawn over the system's keyboard.
                y = y.min(self.keyboard_top() - 16.0 * dp - height);
            }
            let r = Rect::new(self.left + (self.w - self.left - width) / 2.0, y, width, height);
            let alpha = match &self.message {
                Some(m) if self.store.motion && self.opening.is_none() => {
                    ((self.now - m.1 + 0.016) / 0.15).min((m.2 - self.now) / 0.2).clamp(0.0, 1.0) as f32
                }
                _ => 1.0,
            };
            p.faded(r, alpha, |p| {
                p.round_rect(r, 22.0 * dp, ink::text());
                for (i, l) in lines.iter().enumerate() {
                    let row = Rect::new(r.x + 12.0 * dp, r.y + 12.0 * dp + i as f32 * line, r.w - 24.0 * dp, 20.0 * dp);
                    p.centered(l, size, row, ink::bg());
                }
            });
        }
        self.frame = frame;
        self.fonts = fonts;
        if self.motion.as_ref().is_some_and(|m| m.at(self.now) >= 1.0) {
            self.spare = self.motion.take().map(|m| m.old).unwrap_or_default();
        }
        if std::mem::take(&mut self.wants_more) {
            self.ask(false);
        }
        &self.frame
    }

    /// A menu over the screen; a tap anywhere else closes it.
    fn draw_popup(&mut self, p: &mut Painter, popup: &Popup) {
        let dp = self.dp;
        self.hits.push((Rect::new(0.0, 0.0, self.w, self.h), Cmd::ClosePopup, None));
        let (size, row) = (15.0 * dp, 48.0 * dp);
        let checks = popup.items.iter().any(|i| i.1.is_some());
        let text = popup.items.iter().map(|i| p.fonts.width(&i.0, size)).fold(0.0, f32::max);
        let width = (text + if checks { 76.0 } else { 40.0 } * dp).clamp(160.0 * dp, self.w - 16.0 * dp);
        let all = popup.items.len() as f32 * row + 16.0 * dp;
        let height = all.min(self.h - self.top - self.bottom - 16.0 * dp);
        let s = &mut self.scroll[9];
        s.max = all - height;
        s.by(0.0);
        let scroll = s.y;
        let x = (popup.at.0 - width).max(8.0 * dp);
        let y = popup.at.1.min(self.h - self.bottom - height - 8.0 * dp).max(self.top + 8.0 * dp);
        let r = Rect::new(x, y, width, height);
        p.round_rect(Rect { y: r.y + 3.0 * dp, ..r }, 8.0 * dp, ink::shadow());
        p.round_rect(r, 8.0 * dp, ink::high());
        self.hits.push((r, Cmd::Nothing, None));
        for (i, (name, check, cmd)) in popup.items.iter().enumerate() {
            let line = Rect::new(x, y + 8.0 * dp + i as f32 * row - scroll, width, row);
            // Rows at the edges show while enough of them is inside.
            if line.y + row * 0.7 > y + height || line.y + row * 0.3 < y {
                continue;
            }
            let mut tx = x + 20.0 * dp;
            if let Some(on) = check {
                let (cx, cy) = (tx + 9.0 * dp, line.y + row / 2.0);
                let b = Rect::new(cx - 9.0 * dp, cy - 9.0 * dp, 18.0 * dp, 18.0 * dp);
                p.round_rect(b, 2.0 * dp, if *on { ink::primary() } else { ink::dim() });
                if *on {
                    p.icon(Icon::Check, cx, cy, 16.0 * dp, ink::on_primary());
                } else {
                    p.round_rect(b.inset(2.0 * dp), 1.0 * dp, ink::high());
                }
                tx += 36.0 * dp;
            }
            p.text(name, size, tx, line.y + row / 2.0 + 5.0 * dp, ink::text());
            self.hits.push((line, *cmd, None));
        }
        self.scroll_bar(p, 9, r);
    }

    /// What a tap runs and where, named as `Debug` writes it, for tests.
    /// Later ones are on top.
    pub fn targets(&self) -> Vec<(String, f32, f32)> {
        self.hits.iter().map(|h| (format!("{:?}", h.1), h.0.x + h.0.w / 2.0, h.0.y + h.0.h / 2.0)).collect()
    }

    /// Wide windows get the tabs at the side, as Mihon on tablets.
    fn rail(&self) -> bool {
        self.w / self.dp >= 720.0
    }

    fn button(&mut self, p: &mut Painter, r: Rect, text: &str, color: u32, on: u32, cmd: Cmd) {
        p.round_rect(r, r.h / 2.0, color);
        p.fonts.bold = true;
        p.centered(text, 14.0 * self.dp, r.inset(8.0 * self.dp), on);
        p.fonts.bold = false;
        self.hits.push((r, cmd, None));
    }

    /// A round button with an icon, as in Material's top bars.
    fn icon_button(&mut self, p: &mut Painter, cx: f32, cy: f32, icon: Icon, color: u32, cmd: Cmd) {
        let half = 24.0 * self.dp;
        p.icon(icon, cx, cy, 24.0 * self.dp, color);
        self.hits.push((Rect::new(cx - half, cy - half, half * 2.0, half * 2.0), cmd, None));
    }

    /// Icons at the right end of the top bar, from the right.
    fn actions(&mut self, p: &mut Painter, icons: &[(Icon, Cmd)]) {
        let dp = self.dp;
        for (i, (icon, cmd)) in icons.iter().enumerate() {
            let cx = self.w - 28.0 * dp - i as f32 * 48.0 * dp;
            self.icon_button(p, cx, self.top + 32.0 * dp, *icon, ink::dim(), *cmd);
        }
    }

    /// Title bar; returns its bottom edge.
    fn bar(&mut self, p: &mut Painter, title: &str, back: bool) -> f32 {
        let dp = self.dp;
        let end = self.top + 64.0 * dp;
        let r = Rect::new(self.left, 0.0, self.w - self.left, end);
        p.fill(r, ink::bg());
        self.hits.push((r, Cmd::Nothing, None));
        let mut x = self.left + 16.0 * dp;
        if back {
            self.icon_button(p, self.left + 28.0 * dp, self.top + 32.0 * dp, Icon::Back, ink::text(), Cmd::Back);
            x = self.left + 64.0 * dp;
        }
        let title = p.fonts.fit(title, 22.0 * dp, self.w - x - 150.0 * dp);
        p.text(&title, 22.0 * dp, x, self.top + 40.0 * dp, ink::text());
        end
    }

    /// Text field in place of the title bar.
    fn text_bar(&mut self, p: &mut Painter, text: &str, hint: &str, icon: Icon) {
        let dp = self.dp;
        self.bar(p, "", true);
        let r = Rect::new(self.left + 60.0 * dp, self.top + 10.0 * dp, self.w - self.left - 72.0 * dp, 44.0 * dp);
        p.round_rect(r, r.h / 2.0, ink::high());
        self.hits.push((r, Cmd::Focus, Some(Cmd::PasteMenu)));
        p.icon(icon, r.x + 24.0 * dp, r.y + r.h / 2.0, 22.0 * dp, ink::dim());
        let (size, x, y) = (16.0 * dp, r.x + 46.0 * dp, r.y + 28.0 * dp);
        let room = r.w - 96.0 * dp;
        // Long text scrolls so that its end stays visible.
        let mut shown = text;
        while p.fonts.width(shown, size) > room {
            shown = &shown[shown.chars().next().map_or(0, char::len_utf8)..];
        }
        let end = x + p.fonts.width(shown, size);
        if text.is_empty() {
            let hint = p.fonts.fit(hint, size, room);
            p.text(&hint, size, x + 4.0 * dp, y, ink::faint());
            if !self.desktop {
                self.icon_button(p, r.x + r.w - 24.0 * dp, r.y + r.h / 2.0, Icon::Paste, ink::dim(), Cmd::Paste);
            }
        } else {
            p.text(shown, size, x, y, ink::text());
            self.icon_button(p, r.x + r.w - 24.0 * dp, r.y + r.h / 2.0, Icon::Close, ink::dim(), Cmd::Clear);
        }
        p.fill(Rect::new(end + 1.0 * dp, r.y + 11.0 * dp, (2.0 * dp).max(1.0), 22.0 * dp), ink::primary());
    }

    /// For phones whose own keyboard does not come up.
    fn draw_keyboard(&mut self, p: &mut Painter) {
        let dp = self.dp;
        let row = 46.0 * dp;
        let top = self.keyboard_top();
        let back = Rect::new(0.0, top, self.w, self.h - top);
        p.fill(back, ink::bar());
        self.hits.push((back, Cmd::Nothing, None));
        let letters = if matches!(self.panel, Some(Panel::Repo(_) | Panel::Server(..))) {
            ["1234567890", "qwertyuiop", "asdfghjkl:", "zxcvbnm-./"]
        } else if self.cyrillic {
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
                p.round_rect(r.inset(gap), 8.0 * dp, ink::high());
                p.centered(c.encode_utf8(&mut [0; 4]), 19.0 * dp, r, ink::text());
                self.hits.push((r, Cmd::Type(c), None));
            }
        }
        let (y, unit) = (top + 4.0 * dp + 4.0 * row, (self.w - 8.0 * dp) / 10.0);
        let other = if self.cyrillic { "ABC" } else { "АБВ" };
        let keys = [(other, 2.0, Cmd::Alphabet), ("", 4.0, Cmd::Type(' ')), ("", 2.0, Cmd::Erase), ("", 2.0, Cmd::Enter)];
        let mut x = 4.0 * dp;
        for (label, units, cmd) in keys {
            let r = Rect::new(x, y, units * unit, row);
            let (color, ink) = if cmd == Cmd::Enter { (ink::primary(), ink::on_primary()) } else { (ink::card(), ink::text()) };
            p.round_rect(r.inset(gap), 8.0 * dp, color);
            let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            match cmd {
                Cmd::Erase => p.icon(Icon::Backspace, cx, cy, 22.0 * dp, ink),
                Cmd::Enter => p.icon(Icon::Return, cx, cy, 22.0 * dp, ink),
                Cmd::Type(_) => p.fill(Rect::new(cx - r.w * 0.25, cy + 6.0 * dp, r.w * 0.5, 2.0 * dp), ink::faint()),
                _ => p.centered(label, 15.0 * dp, r, ink),
            }
            self.hits.push((r, cmd, None));
            x += r.w;
        }
    }

    /// A list row with an icon, a title and a line below it.
    #[allow(clippy::too_many_arguments)]
    fn row(&mut self, p: &mut Painter, y: f32, h: f32, lead: Lead, title: &str, detail: &str, ink: u32, room: f32) {
        let dp = self.dp;
        let x = self.left + if lead == Lead::None { 16.0 } else { 72.0 } * dp;
        let (cx, cy) = (self.left + 28.0 * dp, y + h / 2.0);
        match lead {
            Lead::None => {}
            Lead::Icon(icon) => p.icon(icon, cx, cy, 24.0 * dp, if ink == ink::text() { ink::dim() } else { ink }),
            Lead::Check(on) => {
                let b = Rect::new(cx - 9.0 * dp, cy - 9.0 * dp, 18.0 * dp, 18.0 * dp);
                p.round_rect(b, 2.0 * dp, if on { ink::primary() } else { ink::dim() });
                if on {
                    p.icon(Icon::Check, cx, cy, 16.0 * dp, ink::on_primary());
                } else {
                    p.round_rect(b.inset(2.0 * dp), 1.0 * dp, ink::bg());
                }
            }
        }
        let room = room - x;
        let title = p.fonts.fit(title, 16.0 * dp, room);
        if detail.is_empty() {
            p.text(&title, 16.0 * dp, x, y + h / 2.0 + 6.0 * dp, ink);
            return;
        }
        p.text(&title, 16.0 * dp, x, y + h / 2.0 - 3.0 * dp, ink);
        let detail = p.fonts.fit(detail, 14.0 * dp, room);
        p.text(&detail, 14.0 * dp, x, y + h / 2.0 + 17.0 * dp, ink::dim());
    }

    fn draw_panel(&mut self, p: &mut Painter, panel: &Panel) {
        let dp = self.dp;
        let row = 72.0 * dp;
        let top = self.top + 64.0 * dp;
        // Icon, title, detail, what a tap does, and small buttons from the right.
        type Line = (Lead, String, String, Cmd, Vec<(Icon, Cmd)>);
        let mut rows: Vec<Line> = Vec::new();
        let mut doomed_row = None;
        // Rows that are on or off.
        let mut switches: Vec<Option<bool>> = Vec::new();
        let title = match panel {
            Panel::Downloads => return self.draw_downloads(p),
            Panel::Statistics => return self.draw_stats(p),
            Panel::Extensions => return self.draw_extensions(p),
            Panel::News(kind, items) => return self.draw_news(p, *kind, items),
            Panel::Settings => {
                for (section, icon, name, detail) in SECTIONS {
                    rows.push((Lead::Icon(icon), tr(name).into(), tr(detail).into(), Cmd::Section(section), vec![]));
                }
                tr("Settings")
            }
            Panel::Section(section) => {
                for (icon, name, detail, on, cmd) in self.section_rows(*section) {
                    rows.push((Lead::Icon(icon), name, detail, cmd, vec![]));
                    switches.push(on);
                }
                SECTIONS.iter().find(|s| s.0 == *section).map_or("", |s| tr(s.2))
            }
            Panel::Repo(text) => {
                self.text_bar(p, text, tr("Address of a list of sites"), Icon::Public);
                let lines = [tr("A list of sites, or an index of extensions"), tr("for Mihon. The sites in it are read by this"), tr("app itself: no code is downloaded.")];
                for (i, line) in lines.iter().enumerate() {
                    p.text(line, 14.0 * dp, self.left + 24.0 * dp, top + 36.0 * dp + i as f32 * 22.0 * dp, ink::dim());
                }
                if !self.keyboard {
                    let r = Rect::new(self.w / 2.0 - 70.0 * dp, top + 108.0 * dp, 140.0 * dp, 44.0 * dp);
                    self.button(p, r, tr("Add"), ink::primary(), ink::on_primary(), Cmd::Enter);
                }
                return;
            }
            Panel::Server(home, text) => {
                let (hint, lines) = match home {
                    None => (tr("Address of the server"), [tr("Your own Komga or Kavita, for example"), "http://192.168.1.10:25600", ""]),
                    Some(_) => (tr("Key"), [tr("Make a key in the settings of your account"), tr("on the server. For an older Komga, type"), tr("your e-mail and password as name:password")]),
                };
                self.text_bar(p, text, hint, Icon::Public);
                for (i, line) in lines.iter().enumerate() {
                    p.text(line, 14.0 * dp, self.left + 24.0 * dp, top + 36.0 * dp + i as f32 * 22.0 * dp, ink::dim());
                }
                if !self.keyboard {
                    let r = Rect::new(self.w / 2.0 - 70.0 * dp, top + 108.0 * dp, 140.0 * dp, 44.0 * dp);
                    let label = if home.is_some() { tr("Add") } else { tr("Next") };
                    self.button(p, r, label, ink::primary(), ink::on_primary(), Cmd::Enter);
                }
                return;
            }
            Panel::Backups(found) => {
                if self.desktop {
                    let detail = tr("A .rsmanga file, or a .tachibk from Mihon, Suwayomi or Aniyomi").into();
                    rows.push((Lead::Icon(Icon::Folder), tr("Choose a file…").into(), detail, Cmd::PickBackup, vec![]));
                }
                let now = unix_now();
                for (i, f) in found.iter().enumerate() {
                    let name = f.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    let folder = f.path.parent().unwrap_or(&f.path).display();
                    let detail = format!("{}  ·  {folder}", ago(now.saturating_sub(f.time)));
                    rows.push((Lead::Icon(Icon::Restore), name, detail, Cmd::Import(i), vec![]));
                }
                if rows.is_empty() {
                    self.empty(p, &[
                        tr("No backups found in your manga"),
                        tr("folder or in Downloads."),
                        tr("Make one here with Create backup, or in Mihon:"),
                        tr("More, Data and storage, Create backup."),
                    ]);
                }
                tr("Restore backup")
            }
            Panel::Report(title, lines) => {
                rows.extend(lines.iter().map(|(t, d)| (Lead::None, t.clone(), d.clone(), Cmd::Nothing, vec![])));
                title
            }
            Panel::Categories(doomed) => {
                rows.push((Lead::Icon(Icon::Add), tr("New category").into(), String::new(), Cmd::NewCategory, vec![]));
                let manga = self.manga.map(|m| key(&self.library[m].path));
                for (i, name) in self.store.categories.iter().enumerate() {
                    if let Some(manga) = &manga {
                        let on = self.store.in_category(manga, name);
                        rows.push((Lead::Check(on), name.clone(), String::new(), Cmd::ToggleCategory(i), vec![]));
                        continue;
                    }
                    let mut buttons = vec![(Icon::Delete, Cmd::DeleteCategory(i))];
                    if *doomed == Some(i) {
                        doomed_row = Some(i + 1);
                    }
                    if i > 0 {
                        buttons.push((Icon::Up, Cmd::RaiseCategory(i)));
                    }
                    let detail = count(*self.counts.get(i).unwrap_or(&0), TITLES);
                    rows.push((Lead::Icon(Icon::Label), name.clone(), detail, Cmd::RenameCategory(i), buttons));
                }
                if manga.is_some() { tr("Set categories") } else { tr("Edit categories") }
            }
            Panel::Name(_, text) => {
                self.text_bar(p, text, tr("Category name"), Icon::Label);
                if !self.keyboard {
                    let r = Rect::new(self.w / 2.0 - 70.0 * dp, top + 24.0 * dp, 140.0 * dp, 44.0 * dp);
                    self.button(p, r, tr("Save"), ink::primary(), ink::on_primary(), Cmd::Enter);
                }
                return;
            }
        };
        let s = &mut self.scroll[4];
        s.max = (rows.len() as f32 * row - (self.h - self.bottom - top)).max(0.0);
        s.by(0.0);
        let scroll = s.y;
        for (i, (lead, name, detail, cmd, buttons)) in rows.into_iter().enumerate() {
            let y = top + i as f32 * row - scroll;
            if y + row < top || y > self.h {
                continue;
            }
            self.hits.push((Rect::new(0.0, y, self.w, row), cmd, None));
            let mut right = self.w - 4.0 * dp;
            for (icon, cmd) in buttons {
                if doomed_row == Some(i) && matches!(cmd, Cmd::DeleteCategory(_)) {
                    let w = p.fonts.width(tr("Delete?"), 14.0 * dp) + 32.0 * dp;
                    let r = Rect::new(right - w - 8.0 * dp, y + 16.0 * dp, w, 40.0 * dp);
                    self.button(p, r, tr("Delete?"), ink::error(), ink::on_error(), cmd);
                    right -= w + 16.0 * dp;
                    continue;
                }
                self.icon_button(p, right - 24.0 * dp, y + row / 2.0, icon, ink::dim(), cmd);
                right -= 48.0 * dp;
            }
            if let Some(Some(on)) = switches.get(i) {
                let on = self.knob(cmd, *on);
                switch(p, right - 12.0 * dp, y + row / 2.0, on, dp);
                right -= 76.0 * dp;
            }
            let ink = if matches!(cmd, Cmd::NewCategory | Cmd::PickBackup) { ink::primary() } else { ink::text() };
            self.row(p, y, row, lead, &name, &detail, ink, right);
        }
        self.scroll_bar(p, 4, Rect::new(0.0, top, self.w, self.h - self.bottom - top));
        self.bar(p, title, true);
    }

    /// What is new, as Mihon shows it after an update.
    fn draw_news(&mut self, p: &mut Painter, kind: News, items: &[(String, Vec<String>)]) {
        let intro: &[&str] = if kind == News::Welcome {
            &[
                tr("A fast manga reader for your own files and for online sites."),
                tr("Your manga folder is only read, never changed. Online sites come from lists of sites: add one in Browse, \"Add sites\"."),
            ]
        } else {
            &[]
        };
        let buttons: &[(&str, Cmd, bool)] = if kind == News::All { &[] } else { &[(tr("Got it"), Cmd::GotIt, true)] };
        let title = match kind {
            News::Welcome => tr("Welcome to RustManga").to_string(),
            News::Update => fill("What's new in {}", &[&env!("CARGO_PKG_VERSION")]),
            News::All => tr("Changes").into(),
        };
        self.notes_page(p, &title, intro, items, buttons);
    }

    /// The window about a new version: what changed, and buttons to get it.
    fn draw_update_dialog(&mut self, p: &mut Painter) {
        let Some(release) = self.release.clone() else {
            self.update_dialog = false;
            return;
        };
        let dp = self.dp;
        let screen = Rect::new(0.0, 0.0, self.w, self.h);
        p.shade(screen, BLACK, 0.6);
        self.hits.push((screen, Cmd::Nothing, None));
        let width = (self.w - 32.0 * dp).min(520.0 * dp);
        let space = self.h - self.top - self.bottom - 48.0 * dp;
        let card = Rect::new((self.w - width) / 2.0, self.top + 24.0 * dp + self.lift(), width, space);
        p.round_rect(Rect { y: card.y + 3.0 * dp, ..card }, 28.0 * dp, ink::shadow());
        p.round_rect(card, 28.0 * dp, ink::card());
        self.hits.push((card, Cmd::Nothing, None));
        let (x, inner) = (card.x + 24.0 * dp, card.w - 48.0 * dp);
        // The top: a mark, the news and the versions.
        let cx = card.x + card.w / 2.0;
        let mut y = card.y + 28.0 * dp;
        p.circle(cx, y + 36.0 * dp, 36.0 * dp, ink::primary_box());
        p.icon(Icon::NewReleases, cx, y + 36.0 * dp, 40.0 * dp, ink::on_primary_box());
        y += 96.0 * dp;
        p.fonts.bold = true;
        p.centered(tr("A new version is out"), 22.0 * dp, Rect::new(card.x, y, card.w, 30.0 * dp), ink::text());
        p.fonts.bold = false;
        y += 34.0 * dp;
        let versions = fill("RustManga {} · you have {}", &[&release.version, &env!("CARGO_PKG_VERSION")]);
        p.centered(&versions, 14.0 * dp, Rect::new(card.x, y, card.w, 22.0 * dp), ink::dim());
        y += 36.0 * dp;
        // The buttons and the state of the download, from the bottom.
        let (bh, gap) = (48.0 * dp, 10.0 * dp);
        let main = match &self.updating {
            _ if release.file.is_none() => None,
            Updating::Getting => Some((tr("Downloading…"), Cmd::Nothing)),
            Updating::Ready(Some(_)) => Some((tr("Install"), Cmd::InstallUpdate)),
            Updating::Ready(None) => Some((tr("Restart"), Cmd::InstallUpdate)),
            Updating::Failed(_) => Some((tr("Try again"), Cmd::GetUpdate)),
            _ => Some((tr("Download"), Cmd::GetUpdate)),
        };
        let state = match &self.updating {
            _ if release.file.is_none() => Some(tr("There is no download for this system: get it from GitHub.").to_string()),
            Updating::Getting => Some(tr("Downloading the new version…").into()),
            Updating::Ready(Some(_)) if !self.desktop => Some(tr("Downloaded. Tap the notification, or Install.").into()),
            Updating::Ready(Some(_)) => Some(tr("Downloaded.").into()),
            Updating::Ready(None) => Some(tr("Installed. Restart to use the new version.").into()),
            Updating::Failed(e) => Some(fill("The download failed: {}", &[&message(e)])),
            _ => None,
        };
        let buttons = 2 + usize::from(main.is_some());
        let mut by = card.y + card.h - 20.0 * dp - buttons as f32 * (bh + gap) + gap;
        let state_lines = state.as_ref().map(|t| p.fonts.wrap(t, 13.5 * dp, inner, 2)).unwrap_or_default();
        let state_h = if state.is_some() { 26.0 * dp + state_lines.len() as f32 * 19.0 * dp } else { 0.0 };
        let notes_end = by - state_h - 8.0 * dp;
        // What changed, scrolling within its place.
        p.fill(Rect::new(x, y - 12.0 * dp, inner, 1.0), ink::line());
        let (size, line) = (14.5 * dp, 21.0 * dp);
        let mut lines: Vec<(bool, String)> = Vec::new();
        for note in &release.notes {
            for (i, l) in p.fonts.wrap(note, size, inner - 20.0 * dp, 20).into_iter().enumerate() {
                lines.push((i == 0, l));
            }
        }
        if lines.is_empty() {
            lines.push((false, tr("See the release on GitHub for what changed.").into()));
        }
        let heading = 30.0 * dp;
        let s = &mut self.scroll[8];
        s.max = (heading + lines.len() as f32 * line - (notes_end - y)).max(0.0);
        s.by(0.0);
        let mut ly = y - s.y;
        if ly + heading > y {
            p.fonts.bold = true;
            p.text(tr("What's new"), 15.0 * dp, x, ly + 18.0 * dp, ink::primary());
            p.fonts.bold = false;
        }
        ly += heading;
        for (first, l) in lines {
            if ly >= y && ly + line <= notes_end {
                if first {
                    p.circle(x + 5.0 * dp, ly + 10.0 * dp, 2.5 * dp, ink::dim());
                }
                p.text(&l, size, x + 20.0 * dp, ly + 15.0 * dp, ink::text());
            }
            ly += line;
        }
        self.scroll_bar(p, 8, Rect::new(card.x, y, card.w, notes_end - y));
        if let Some(state) = state {
            let sy = notes_end + 8.0 * dp;
            if matches!(self.updating, Updating::Getting) {
                // A bar that keeps moving while the size is not known.
                let track = Rect::new(x, sy + 4.0 * dp, inner, 4.0 * dp);
                p.round_rect(track, 2.0 * dp, ink::high());
                let t = (self.now * 0.8).fract() as f32;
                let start = track.x + (t * 1.4 - 0.4) * inner;
                let (a, b) = (start.max(track.x), (start + inner * 0.4).min(track.x + inner));
                if b > a {
                    p.round_rect(Rect::new(a, track.y, b - a, track.h), 2.0 * dp, ink::primary());
                }
            }
            let ink = if matches!(self.updating, Updating::Failed(_)) { ink::error() } else { ink::dim() };
            let _ = state;
            for (i, text) in state_lines.iter().enumerate() {
                p.text(text, 13.5 * dp, x, sy + 30.0 * dp + i as f32 * 19.0 * dp, ink);
            }
        }
        if let Some((label, cmd)) = main {
            let r = Rect::new(x, by, inner, bh);
            let busy = cmd == Cmd::Nothing;
            self.button(p, r, label, if busy { ink::high() } else { ink::primary() }, if busy { ink::dim() } else { ink::on_primary() }, cmd);
            by += bh + gap;
        }
        self.button(p, Rect::new(x, by, inner, bh), tr("Release on GitHub"), ink::primary_box(), ink::on_primary_box(), Cmd::ReleasePage);
        by += bh + gap;
        self.button(p, Rect::new(x, by, inner, bh), tr("Later"), ink::card(), ink::primary(), Cmd::CloseUpdate);
    }

    /// Text that scrolls, by version, with buttons at the bottom.
    fn notes_page(&mut self, p: &mut Painter, title: &str, intro: &[&str], items: &[(String, Vec<String>)], buttons: &[(&str, Cmd, bool)]) {
        let dp = self.dp;
        let (l, top) = (self.left, self.top + 64.0 * dp);
        let (x, width) = (l + 24.0 * dp, (self.w - l - 48.0 * dp).min(680.0 * dp));
        let (size, gap) = (15.0 * dp, 22.0 * dp);
        // Heading or not, then the line.
        let mut lines: Vec<(u8, String)> = Vec::new();
        for text in intro {
            lines.extend(p.fonts.wrap(text, size, width, 20).into_iter().map(|l| (0, l)));
            lines.push((0, String::new()));
        }
        for (version, changes) in items {
            lines.push((1, fill("Version {}", &[&version])));
            for change in changes {
                for (i, l) in p.fonts.wrap(change, size, width - 20.0 * dp, 20).into_iter().enumerate() {
                    lines.push((if i == 0 { 2 } else { 3 }, l));
                }
            }
            lines.push((0, String::new()));
        }
        let button = !buttons.is_empty();
        let bottom = self.h - self.bottom - if button { 88.0 } else { 16.0 } * dp;
        let height = lines.iter().map(|(k, _)| if *k == 1 { 40.0 * dp } else { gap }).sum::<f32>();
        let s = &mut self.scroll[4];
        s.max = (height - (bottom - top - 16.0 * dp)).max(0.0);
        s.by(0.0);
        let mut y = top + 8.0 * dp - s.y;
        for (k, line) in lines {
            let h = if k == 1 { 40.0 * dp } else { gap };
            if y + h > top && y < bottom {
                match k {
                    1 => {
                        p.fonts.bold = true;
                        p.text(&line, 17.0 * dp, x, y + 30.0 * dp, ink::primary());
                        p.fonts.bold = false;
                    }
                    2 | 3 => {
                        if k == 2 {
                            p.circle(x + 5.0 * dp, y + 11.0 * dp, 2.5 * dp, ink::dim());
                        }
                        p.text(&line, size, x + 20.0 * dp, y + 16.0 * dp, ink::text());
                    }
                    _ => p.text(&line, size, x, y + 16.0 * dp, ink::text()),
                }
            }
            y += h;
        }
        self.scroll_bar(p, 4, Rect::new(0.0, top, self.w, bottom - top));
        if button {
            p.fill(Rect::new(0.0, bottom, self.w, self.h - bottom), ink::bg());
            let (bw, space) = (160.0 * dp, 12.0 * dp);
            let total = buttons.len() as f32 * (bw + space) - space;
            let mut bx = l + (self.w - l - total) / 2.0;
            for (text, cmd, primary) in buttons {
                let r = Rect::new(bx, bottom + 20.0 * dp, bw, 48.0 * dp);
                let (color, ink) = if *primary { (ink::primary(), ink::on_primary()) } else { (ink::card(), ink::primary()) };
                self.button(p, r, text, color, ink, *cmd);
                bx += bw + space;
            }
        }
        self.bar(p, title, true);
    }

    /// Category tabs below the top bar; returns the height they take.
    fn draw_category_tabs(&mut self, p: &mut Painter, top: f32) -> f32 {
        if self.store.categories.is_empty() || self.kept == 0 || self.search.is_some() {
            return 0.0;
        }
        let dp = self.dp;
        let mut tabs = vec![(tr("All").to_string(), self.kept, None)];
        for (i, name) in self.store.categories.iter().enumerate() {
            tabs.push((name.clone(), *self.counts.get(i).unwrap_or(&0), Some(i)));
        }
        let shown = self.store.shown.as_ref().and_then(|s| self.store.categories.iter().position(|c| c == s));
        let (size, small, height) = (14.0 * dp, 11.0 * dp, 48.0 * dp);
        let (mut x, mut y) = (self.left + 8.0 * dp, top);
        let mut places = Vec::new();
        for (label, count, which) in tabs {
            p.fonts.bold = true;
            let label = p.fonts.fit(&label, size, self.w * 0.6);
            let tw = p.fonts.width(&label, size);
            p.fonts.bold = false;
            let count = if self.store.shelving.has(TAB_COUNTS) { count.to_string() } else { String::new() };
            let cw = if count.is_empty() { 0.0 } else { p.fonts.width(&count, small) + 12.0 * dp };
            let w = tw + cw + 6.0 * dp + 32.0 * dp;
            if x + w > self.w - 8.0 * dp && x > self.left + 8.0 * dp {
                (x, y) = (self.left + 8.0 * dp, y + height);
            }
            places.push((Rect::new(x, y, w, height), label, tw, count, cw, which));
            x += w;
        }
        let end = y + height;
        p.fill(Rect::new(self.left, top, self.w - self.left, end - top), ink::bg());
        for (r, label, tw, count, cw, which) in places {
            let on = which == shown;
            let ink = if on { ink::primary() } else { ink::dim() };
            let x = r.x + 16.0 * dp;
            p.fonts.bold = true;
            p.text(&label, size, x, r.y + 29.0 * dp, ink);
            p.fonts.bold = false;
            if !count.is_empty() {
                let b = Rect::new(x + tw + 6.0 * dp, r.y + 15.0 * dp, cw, 18.0 * dp);
                p.round_rect(b, 9.0 * dp, if on { ink::primary_box() } else { ink::card() });
                p.centered(&count, small, b, if on { ink::on_primary_box() } else { ink::dim() });
            }
            if on {
                p.round_rect(Rect::new(r.x + 12.0 * dp, r.y + r.h - 4.0 * dp, r.w - 24.0 * dp, 3.0 * dp), 1.5 * dp, ink::primary());
            }
            self.hits.push((r, Cmd::Show(which), None));
        }
        p.fill(Rect::new(self.left, end - 1.0, self.w - self.left, 1.0), ink::line());
        end - top
    }

    fn tabs_top(&self) -> f32 {
        if self.rail() { self.h } else { self.h - self.bottom - 80.0 * self.dp }
    }

    fn draw_tabs(&mut self, p: &mut Painter) {
        let dp = self.dp;
        let tabs = [
            (Tab::Library, tr("Library"), Icon::Library),
            (Tab::Updates, tr("Updates"), Icon::NewReleases),
            (Tab::History, tr("History"), Icon::History),
            (Tab::Browse, tr("Browse"), Icon::Browse),
            (Tab::More, tr("More"), Icon::More),
        ];
        let rail = self.rail();
        if rail {
            p.fill(Rect::new(0.0, 0.0, self.left, self.h), ink::bar());
        } else {
            let y = self.tabs_top();
            p.fill(Rect::new(0.0, y, self.w, self.h - y), ink::bar());
        }
        let tw = self.w / tabs.len() as f32;
        // Chapters found since the updates were last looked at.
        let fresh = self.updates().iter().filter(|(t, m, c)| *t > self.store.seen && !self.store.progress(&key(&self.library[*m].chapters[*c].path)).read).count();
        for (i, (t, name, icon)) in tabs.into_iter().enumerate() {
            let r = if rail {
                Rect::new(0.0, self.top + 24.0 * dp + i as f32 * 72.0 * dp, self.left, 72.0 * dp)
            } else {
                Rect::new(i as f32 * tw, self.tabs_top(), tw, self.h - self.tabs_top())
            };
            let (cx, cy) = (r.x + r.w / 2.0, r.y + if rail { 24.0 } else { 28.0 } * dp);
            let on = t == self.tab;
            if on {
                // It grows from the middle when the tab changes.
                let grow = match &self.motion {
                    Some(m) if m.change == Change::Fade => 0.5 + 0.5 * ease(m.at(self.now)),
                    _ => 1.0,
                };
                let half = 32.0 * grow * dp;
                p.round_rect(Rect::new(cx - half, cy - 16.0 * dp, half * 2.0, 32.0 * dp), 16.0 * dp, ink::primary_box());
            }
            p.icon(icon, cx, cy, 24.0 * dp, if on { ink::on_primary_box() } else { ink::dim() });
            if t == Tab::Updates && fresh > 0 && !on {
                let text = if fresh > 99 { "99+".to_string() } else { fresh.to_string() };
                let bw = (p.fonts.width(&text, 11.0 * dp) + 8.0 * dp).max(16.0 * dp);
                let b = Rect::new(cx + 6.0 * dp, cy - 18.0 * dp, bw, 16.0 * dp);
                p.round_rect(b, 8.0 * dp, ink::error());
                p.centered(&text, 11.0 * dp, b, ink::on_error());
            }
            p.fonts.bold = on;
            p.centered(name, 12.0 * dp, Rect::new(r.x, cy + 20.0 * dp, r.w, 16.0 * dp), if on { ink::text() } else { ink::dim() });
            p.fonts.bold = false;
            self.hits.push((r, Cmd::Tab(t), None));
        }
    }

    fn draw_permission(&mut self, p: &mut Painter) {
        let dp = self.dp;
        let mid = self.h * 0.4;
        p.icon(Icon::Folder, self.w / 2.0, mid - 120.0 * dp, 64.0 * dp, ink::primary());
        let line = |i: f32| Rect::new(24.0 * dp, mid + i * 24.0 * dp, self.w - 48.0 * dp, 24.0 * dp);
        p.fonts.bold = true;
        p.centered(tr("Access to your manga"), 22.0 * dp, line(-2.5), ink::text());
        p.fonts.bold = false;
        p.centered(tr("To read CBZ files, Android requires"), 15.0 * dp, line(-0.8), ink::dim());
        p.centered(tr("the \"All files access\" permission."), 15.0 * dp, line(0.2), ink::dim());
        p.centered(tr("Your files are only read, never changed."), 15.0 * dp, line(1.2), ink::dim());
        let r = Rect::new(self.w / 2.0 - 100.0 * dp, mid + 80.0 * dp, 200.0 * dp, 48.0 * dp);
        self.button(p, r, tr("Open settings"), ink::primary(), ink::on_primary(), Cmd::Grant);
    }

    /// A message for an empty screen, under one of Mihon's faces.
    fn empty(&self, p: &mut Painter, lines: &[&str]) {
        let (l, w) = (self.left, self.w - self.left);
        p.centered("(·o·;)", 44.0 * self.dp, Rect::new(l, self.h * 0.42 - 76.0 * self.dp, w, 50.0 * self.dp), ink::faint());
        self.note(p, lines);
    }

    fn note(&self, p: &mut Painter, lines: &[&str]) {
        let (l, w) = (self.left, self.w - self.left);
        for (i, line) in lines.iter().enumerate() {
            let y = self.h * 0.42 + i as f32 * 24.0 * self.dp;
            p.centered(line, 15.0 * self.dp, Rect::new(l + 16.0, y, w - 32.0, 24.0 * self.dp), ink::dim());
        }
    }

    fn cover(&self, p: &mut Painter, id: &Path, r: Rect, radius: f32) {
        match self.covers.get(id) {
            Some(Some(b)) => {
                let part = self.shown_part(id);
                if part < 1.0 {
                    p.round_rect(r, radius, ink::card());
                }
                p.faded(r, part, |p| p.rounded_image(b, r, radius));
            }
            other => {
                p.round_rect(r, radius, ink::card());
                if other.is_some() {
                    p.icon(Icon::Book, r.x + r.w / 2.0, r.y + r.h / 2.0, r.w.min(r.h) * 0.4, ink::faint());
                }
            }
        }
    }

    /// The settings of one kind: icon, name, value, on or off, and command.
    fn section_rows(&self, section: Section) -> Vec<(Icon, String, String, Option<bool>, Cmd)> {
        let s = &self.store;
        match section {
            Section::General => {
                let language = match (s.language, self.system.1) {
                    (0, _) => tr("As the system"),
                    (1, _) => "English",
                    _ => "Українська",
                };
                let mut rows = vec![
                    (Icon::Translate, tr("Language").to_string(), language.to_string(), None, Cmd::Languages),
                    (Icon::Update, tr("Look for app updates").into(), tr("Each time the app opens").into(), Some(s.auto_update), Cmd::AutoUpdate),
                    (Icon::NewReleases, tr("App updates").into(), self.update_detail(), None, Cmd::Updates),
                ];
                if self.desktop {
                    for (name, keys) in KEYS {
                        rows.push((Icon::Keyboard, tr(name).into(), tr(keys).into(), None, Cmd::Nothing));
                    }
                }
                rows
            }
            Section::Appearance => vec![
                (Icon::Palette, tr("Theme").into(), tr(THEMES[s.theme as usize % 4]).into(), None, Cmd::Themes),
                (Icon::Play, tr("Animations").into(), tr("Screens and switches move smoothly").into(), Some(s.motion), Cmd::Motion),
            ],
            Section::Library => {
                let categories = match s.categories.len() {
                    0 => tr("None yet, tap to add").into(),
                    _ => s.categories.join(", "),
                };
                let every = match s.check_hours {
                    0 => tr("Off").to_string(),
                    168 => tr("Once a week").into(),
                    h => fill("Every {} hours", &[&h]),
                };
                let folders = self.bases.iter().map(|b| b.display().to_string()).collect::<Vec<_>>().join(", ");
                let folders = if folders.is_empty() { tr("None found").into() } else { folders };
                let folder = if self.desktop { Cmd::Folder } else { Cmd::Nothing };
                vec![
                    (Icon::Folder, tr("Folders").into(), folders, None, folder),
                    (Icon::Label, tr("Categories").into(), categories, None, Cmd::Categories),
                    (Icon::Update, tr("Look for new chapters").into(), every, None, Cmd::CheckEvery),
                    (Icon::Storage, tr("Unsupported files").into(), fill("{} skipped (MOBI, AZW3, DJVU)", &[&self.skipped]), None, Cmd::Nothing),
                ]
            }
            Section::Reader => {
                let mut rows = vec![
                    (Icon::ReaderMode, tr("Default reading mode").to_string(), tr(s.default_mode.label()).to_string(), None, Cmd::DefaultMode),
                    (Icon::TwoPages, tr("On wide screens").into(), tr(s.default_spread.label()).into(), None, Cmd::DefaultSpread),
                ];
                rows.extend(self.look_rows().into_iter().map(|(icon, name, value, on, cmd)| (icon, name.to_string(), value, on, cmd)));
                rows
            }
            Section::Downloads => {
                let delete = match s.delete_after {
                    0 => tr("Off").to_string(),
                    1 => tr("Last read chapter").into(),
                    2 => tr("2nd to last read chapter").into(),
                    3 => tr("3rd to last read chapter").into(),
                    n => fill("{}th to last read chapter", &[&n]),
                };
                let ahead = if s.ahead == 0 { tr("Off").to_string() } else { chapters(s.ahead as usize) };
                let place = self.loader.library().map_or(tr("Not possible here").into(), |l| l.join("downloads").display().to_string());
                vec![
                    (Icon::Folder, tr("Download location").into(), place, None, Cmd::Nothing),
                    (Icon::Update, tr("Download new chapters").into(), tr("Of titles in the library, as they are found").into(), Some(s.fetch_new), Cmd::FetchNew),
                    (Icon::Delete, tr("Delete after reading").into(), delete, None, Cmd::DeleteAfter),
                    (Icon::Download, tr("Download ahead while reading").into(), ahead, None, Cmd::Ahead),
                ]
            }
            Section::Sites => {
                let known = Site::all();
                let added = known.iter().filter(|site| s.installed(**site)).count();
                let count = fill("{} of {} added to Browse", &[&added, &known.len()]);
                vec![
                    (Icon::Public, tr("Sites and lists of sites").into(), count, None, Cmd::Extensions),
                    (Icon::Hidden, tr("Sites for adults (18+)").into(), tr("Listed with the others").into(), Some(s.adult), Cmd::Adult),
                ]
            }
            Section::Backup => {
                let every = match s.backup_hours {
                    0 => tr("Off"),
                    24 => tr("Once a day"),
                    168 => tr("Once a week"),
                    _ => tr("Once a month"),
                };
                let last = if s.backed_up == 0 { String::new() } else { format!("  ·  {}", fill("last one: {}", &[&ago(unix_now().saturating_sub(s.backed_up)).to_lowercase()])) };
                vec![
                (Icon::Update, tr("Automatic backups").into(), format!("{every}{last}"), None, Cmd::BackupEvery),
                (Icon::Storage, tr("Create backup").into(), tr("With everything (.rsmanga), or for Mihon (.tachibk)").into(), None, Cmd::CreateBackup),
                (Icon::Restore, tr("Restore backup").into(), tr("From RustManga or Mihon. Nothing here is lost.").into(), None, Cmd::Backups),
                ]
            }
            Section::About => vec![
                (Icon::Info, tr("Version").into(), env!("CARGO_PKG_VERSION").into(), None, Cmd::Nothing),
                (Icon::NewReleases, tr("What's new").into(), tr("Changes in every version").into(), None, Cmd::Changes),
                (Icon::Public, tr("RustManga on GitHub").into(), tr("Releases and source code").into(), None, Cmd::ReleasePage),
                (Icon::Favorite, tr("Based on Mihon").into(), tr("Apache 2.0 licence. Not affiliated.").into(), None, Cmd::Nothing),
            ],
        }
    }

    fn unread(&self, m: usize) -> usize {
        self.library[m].chapters.iter().filter(|c| !self.store.progress(&key(&c.path)).read).count()
    }

    /// Columns, gap, and the size of a cover in a grid.
    fn grid(&self) -> (usize, f32, f32, f32) {
        let width = self.w - self.left;
        let cols = match self.store.shelving.columns {
            0 => ((width / (112.0 * self.dp)) as usize).max(2),
            n => n as usize,
        };
        let gap = 8.0 * self.dp;
        let cw = (width - gap * (cols as f32 + 1.0)) / cols as f32;
        (cols, gap, cw, cw * THUMB.1 as f32 / THUMB.0 as f32)
    }

    /// A cover with its title over a shadow at the bottom, as Mihon's compact grid.
    fn grid_item(&self, p: &mut Painter, id: &Path, title: &str, r: Rect, room: f32) {
        let dp = self.dp;
        match self.covers.get(id) {
            Some(Some(b)) => {
                p.image(b, r);
                let part = self.shown_part(id);
                if part < 1.0 {
                    p.shade(r, ink::card(), 1.0 - part);
                }
            }
            other => {
                p.fill(r, ink::card());
                if other.is_some() {
                    p.icon(Icon::Book, r.x + r.w / 2.0, r.y + r.h * 0.4, r.w * 0.3, ink::faint());
                }
            }
        }
        let lines = p.fonts.wrap(title, 12.5 * dp, r.w - room - 16.0 * dp, 2);
        // The shadow is only there for the title on the cover.
        if !title.is_empty() {
            p.gradient(Rect { y: r.y + r.h * 0.55, h: r.h * 0.45, ..r }, BLACK, 0.0, 0.75);
        }
        p.round_corners(r, 6.0 * dp, ink::bg());
        p.fonts.bold = true;
        let n = lines.len() as f32;
        for (i, l) in lines.iter().enumerate() {
            let y = r.y + r.h - 10.0 * dp - (n - 1.0 - i as f32) * 16.0 * dp;
            p.text(l, 12.5 * dp, r.x + 8.0 * dp, y, WHITE);
        }
        p.fonts.bold = false;
    }

    /// Small counts in the top corner of a cover, as one rounded group.
    fn badges(&self, p: &mut Painter, x: f32, y: f32, badges: &[(String, u32, u32)]) {
        let dp = self.dp;
        let mut x = x;
        p.fonts.bold = true;
        for (i, (text, color, ink)) in badges.iter().enumerate() {
            let w = p.fonts.width(text, 11.0 * dp) + 10.0 * dp;
            let r = Rect::new(x, y, w, 20.0 * dp);
            p.round_rect(r, 4.0 * dp, *color);
            // Square where badges meet.
            let edge = 5.0 * dp;
            if i > 0 {
                p.fill(Rect { w: edge, ..r }, *color);
            }
            if i + 1 < badges.len() {
                p.fill(Rect { x: r.x + w - edge, w: edge, ..r }, *color);
            }
            p.centered(text, 11.0 * dp, r, *ink);
            x += w;
        }
        p.fonts.bold = false;
    }

    fn draw_library(&mut self, p: &mut Painter) {
        let dp = self.dp;
        let (l, end) = (self.left, self.tabs_top());
        let bar = self.top + 64.0 * dp;
        let tabs = self.draw_category_tabs(p, bar);
        let top = bar + tabs;
        if !self.scanned && self.kept == 0 {
            self.note(p, &[tr("Looking for manga…")]);
        } else if self.kept == 0 && self.desktop {
            let text = if self.root.is_some() { tr("No manga found in this folder.") } else { tr("Where is your manga?") };
            self.empty(p, &[text, tr("Pick a folder with titles, or a Mihon folder,"), tr("or find something online in Browse.")]);
            let r = Rect::new(l + (self.w - l) / 2.0 - 95.0 * dp, self.h * 0.42 + 92.0 * dp, 190.0 * dp, 46.0 * dp);
            self.button(p, r, tr("Choose folder"), ink::primary(), ink::on_primary(), Cmd::Folder);
        } else if self.kept == 0 {
            self.empty(p, &[
                tr("Your library is empty. Add some in Browse,"),
                tr("or put chapters (folders or CBZ) in"),
                tr("RustManga/local/<title>/"),
                tr("or use an existing Mihon folder."),
            ]);
        }
        let shelving = self.store.shelving;
        let (cols, gap, cw, cover_h) = if shelving.display == 2 {
            (1, 0.0, self.w - l, 72.0 * dp)
        } else {
            self.grid()
        };
        // Comfortable grids have the title under the cover.
        let ch = cover_h + if shelving.display == 1 { 42.0 * dp } else { 0.0 };
        let row = ch + gap;
        let rows = self.order.len().div_ceil(cols) as f32;
        // The keyboard covers the end of the list, so it may scroll further.
        let covered = self.covered(end);
        let s = &mut self.scroll[0];
        s.max = (rows * row + gap + covered - (end - top)).max(0.0);
        s.by(0.0);
        let scroll = s.y;
        if self.order.is_empty() && self.kept > 0 {
            let text = if self.search.is_some() {
                tr("Nothing found.")
            } else if shelving.filters != 0 {
                tr("No titles pass the filters.")
            } else {
                tr("This category is empty.")
            };
            self.empty(p, &[text]);
        }
        for (i, m) in self.order.clone().into_iter().enumerate() {
            let x = l + gap + (i % cols) as f32 * (cw + gap);
            let y = top + gap + (i / cols) as f32 * row - scroll;
            if y + row < top || y > end {
                continue;
            }
            let r = Rect::new(x, y, cw, ch);
            let manga = &self.library[m];
            let started = manga.chapters.iter().any(|c| self.store.progress(&key(&c.path)).started());
            let mut badges = Vec::new();
            if let Some(o) = &manga.online {
                let saved = manga.chapters.iter().filter(|c| c.file.is_some()).count();
                if saved > 0 && shelving.has(BADGE_DOWNLOADED) {
                    badges.push((saved.to_string(), ink::tertiary(), ink::on_tertiary()));
                }
                if shelving.has(BADGE_LANGUAGE) {
                    badges.push((o.site.info().lang.to_uppercase(), ink::high(), ink::text()));
                }
            } else if shelving.has(BADGE_LOCAL) {
                badges.push((tr("Local").into(), ink::high(), ink::text()));
            }
            let left = self.unread(m);
            if left > 0 && shelving.has(BADGE_UNREAD) {
                badges.push((left.to_string(), ink::primary(), ink::on_primary()));
            }
            let path = manga.path.clone();
            let title = manga.title.clone();
            if shelving.display == 2 {
                let detail = match (left, manga.chapters.len()) {
                    (0, n) => chapters(n),
                    (u, n) => fill("{} unread of {}", &[&u, &n]),
                };
                let source = manga.online.as_ref().map_or(tr("Local").to_string(), |o| o.site.name().to_string());
                self.list_item(p, &path, &title, &format!("{source} · {detail}"), r, &badges);
            } else {
                let play = started && cw > 80.0 * dp && shelving.has(CONTINUE_BUTTON);
                let cover = Rect { h: cover_h, ..r };
                if shelving.display == 1 {
                    self.grid_item(p, &path, "", cover, 0.0);
                    let lines = p.fonts.wrap(&title, 12.5 * dp, cw - 4.0 * dp, 2);
                    for (n, line) in lines.iter().enumerate() {
                        p.text(line, 12.5 * dp, x + 2.0 * dp, y + cover_h + 17.0 * dp + n as f32 * 16.0 * dp, ink::text());
                    }
                } else {
                    self.grid_item(p, &path, &title, cover, if play { 30.0 * dp } else { 0.0 });
                }
                self.badges(p, x + 4.0 * dp, y + 4.0 * dp, &badges);
                if play {
                    // Mihon's "continue reading" button.
                    let (cx, cy) = (x + cw - 20.0 * dp, y + cover_h - 20.0 * dp);
                    p.circle(cx, cy, 14.0 * dp, ink::primary_box());
                    p.icon(Icon::Play, cx, cy, 18.0 * dp, ink::on_primary_box());
                    let b = Rect::new(cx - 20.0 * dp, cy - 20.0 * dp, 40.0 * dp, 40.0 * dp);
                    self.hits.push((r, Cmd::Open(m), None));
                    self.hits.push((b, Cmd::Resume(m), None));
                    continue;
                }
            }
            self.hits.push((r, Cmd::Open(m), None));
        }
        self.scroll_bar(p, 0, Rect::new(l, top, self.w - l, end - top));
        // Covers scrolled under the tabs are hidden again.
        if tabs > 0.0 {
            self.draw_category_tabs(p, bar);
        }
        if let Some(text) = self.search.clone() {
            return self.text_bar(p, &text, tr("Search titles and sources"), Icon::Search);
        }
        self.bar(p, tr("Library"), false);
        if self.kept > 0 {
            self.actions(p, &[(Icon::Refresh, Cmd::Rescan)]);
            // Lit while some filter hides titles, as in Mihon.
            let ink = if self.store.shelving.filters != 0 { ink::primary() } else { ink::dim() };
            self.icon_button(p, self.w - 76.0 * dp, self.top + 32.0 * dp, Icon::Filter, ink, Cmd::Sort);
            self.icon_button(p, self.w - 124.0 * dp, self.top + 32.0 * dp, Icon::Search, ink::dim(), Cmd::Search);
        }
    }

    /// A row of the library's list: small cover, title, where it comes from.
    fn list_item(&self, p: &mut Painter, id: &Path, title: &str, detail: &str, r: Rect, badges: &[(String, u32, u32)]) {
        let dp = self.dp;
        let cover = Rect::new(r.x + 16.0 * dp, r.y + 8.0 * dp, 40.0 * dp, r.h - 16.0 * dp);
        self.grid_item(p, id, "", cover, 0.0);
        let room = badges.iter().map(|b| p.fonts.width(&b.0, 11.0 * dp) + 10.0 * dp).sum::<f32>();
        let x = cover.x + cover.w + 16.0 * dp;
        let width = r.x + r.w - x - room - 24.0 * dp;
        let title = p.fonts.fit(title, 15.0 * dp, width);
        p.text(&title, 15.0 * dp, x, r.y + r.h / 2.0 - 3.0 * dp, ink::text());
        let detail = p.fonts.fit(detail, 13.0 * dp, width);
        p.text(&detail, 13.0 * dp, x, r.y + r.h / 2.0 + 16.0 * dp, ink::dim());
        self.badges(p, r.x + r.w - room - 16.0 * dp, r.y + r.h / 2.0 - 10.0 * dp, badges);
    }

    /// Mihon's library sheet: filters, order and how titles look.
    fn draw_library_sheet(&mut self, p: &mut Painter, page: u8) {
        let dp = self.dp;
        let l = self.left;
        let full = Rect::new(l, 0.0, self.w - l, self.h);
        p.shade(full, BLACK, 0.5);
        self.hits.push((full, Cmd::LibrarySheet(None), None));
        let s = self.store.shelving;
        // A heading, or a row: what is at its start, its name, and on/off.
        enum Lead {
            Heading,
            Filter(u8),
            Arrow(Option<bool>),
            Radio(bool),
            Value(String),
            Switch(bool),
        }
        let mut rows: Vec<(Lead, String, Cmd)> = Vec::new();
        match page {
            0 => {
                for (i, name) in FILTERS.iter().enumerate() {
                    rows.push((Lead::Filter(s.filter(i)), tr(name).to_string(), Cmd::LibraryFilter(i)));
                }
            }
            1 => {
                for (i, name) in SORTS.iter().enumerate() {
                    let arrow = (s.sort == i as u8).then_some(s.descending);
                    rows.push((Lead::Arrow(arrow), tr(name).to_string(), Cmd::LibrarySort(i as u8)));
                }
            }
            _ => {
                rows.push((Lead::Heading, tr("Display mode").into(), Cmd::Nothing));
                for (i, name) in [tr("Compact grid"), tr("Comfortable grid"), tr("List")].iter().enumerate() {
                    rows.push((Lead::Radio(s.display == i as u8), name.to_string(), Cmd::LibraryDisplay(i as u8)));
                }
                if s.display != 2 {
                    let n = if s.columns == 0 { tr("Auto").to_string() } else { s.columns.to_string() };
                    rows.push((Lead::Value(n), tr("Covers in a row").into(), Cmd::LibraryColumns));
                }
                rows.push((Lead::Heading, tr("Badges").into(), Cmd::Nothing));
                let switches = [
                    (BADGE_UNREAD, tr("Unread chapters")),
                    (BADGE_DOWNLOADED, tr("Downloaded chapters")),
                    (BADGE_LANGUAGE, tr("Language")),
                    (BADGE_LOCAL, tr("Local titles")),
                ];
                for (bit, name) in switches {
                    rows.push((Lead::Switch(s.has(bit)), name.into(), Cmd::LibraryBadge(bit)));
                }
                rows.push((Lead::Heading, tr("Other").into(), Cmd::Nothing));
                rows.push((Lead::Switch(s.has(CONTINUE_BUTTON)), tr("Continue reading button").into(), Cmd::LibraryBadge(CONTINUE_BUTTON)));
                rows.push((Lead::Switch(s.has(TAB_COUNTS)), tr("Number of titles in category tabs").into(), Cmd::LibraryBadge(TAB_COUNTS)));
            }
        }
        let (row, heading, tabs) = (52.0 * dp, 40.0 * dp, 52.0 * dp);
        let content: f32 = rows.iter().map(|r| if matches!(r.0, Lead::Heading) { heading } else { row }).sum();
        let width = (self.w - l).min(640.0 * dp);
        let bottom = self.h;
        let room = bottom - self.top - 72.0 * dp;
        let height = (tabs + content + 16.0 * dp + self.bottom).min(room);
        let card = Rect::new(l + (self.w - l - width) / 2.0, bottom - height + self.lift(), width, height);
        p.round_rect(card, 24.0 * dp, ink::card());
        p.fill(Rect { y: card.y + 24.0 * dp, h: card.h - 24.0 * dp, ..card }, ink::card());
        self.hits.push((card, Cmd::Nothing, None));
        // Scrolls when the window is too low for all of it.
        let view = card.h - tabs - self.bottom;
        let sc = &mut self.scroll[7];
        sc.max = (content + 16.0 * dp - view).max(0.0);
        sc.by(0.0);
        let mut y = card.y + tabs + 8.0 * dp - sc.y;
        let (top_edge, end_edge) = (card.y + tabs, card.y + card.h - self.bottom);
        for (lead, name, cmd) in rows {
            let h = if matches!(lead, Lead::Heading) { heading } else { row };
            if y + h <= top_edge || y >= end_edge {
                y += h;
                continue;
            }
            let r = Rect::new(card.x, y, card.w, h);
            let (cy, size) = (y + h / 2.0, 15.0 * dp);
            let lx = r.x + 32.0 * dp;
            match &lead {
                Lead::Heading => {
                    p.fonts.bold = true;
                    p.text(&name, 13.0 * dp, r.x + 20.0 * dp, y + 28.0 * dp, ink::primary());
                    p.fonts.bold = false;
                }
                Lead::Filter(v) => {
                    let b = Rect::new(lx - 10.0 * dp, cy - 10.0 * dp, 20.0 * dp, 20.0 * dp);
                    if *v == 0 {
                        p.round_rect(b, 3.0 * dp, ink::dim());
                        p.round_rect(b.inset(2.0 * dp), 2.0 * dp, ink::card());
                    } else {
                        p.round_rect(b, 3.0 * dp, ink::primary());
                        let icon = if *v == 1 { Icon::Check } else { Icon::Close };
                        p.icon(icon, lx, cy, 18.0 * dp, ink::on_primary());
                    }
                }
                Lead::Arrow(Some(down)) => p.icon(if *down { Icon::ArrowDown } else { Icon::Up }, lx, cy, 22.0 * dp, ink::primary()),
                Lead::Arrow(None) => {}
                Lead::Radio(on) => {
                    p.ring(lx, cy, 10.0 * dp, 2.0 * dp, if *on { ink::primary() } else { ink::dim() }, 1.0);
                    if *on {
                        p.circle(lx, cy, 5.0 * dp, ink::primary());
                    }
                }
                Lead::Value(v) => {
                    let vw = p.fonts.width(v, 14.0 * dp);
                    p.text(v, 14.0 * dp, r.x + r.w - 20.0 * dp - vw, cy + 5.0 * dp, ink::primary());
                }
                Lead::Switch(on) => {
                    let on = self.knob(cmd, *on);
                    switch(p, r.x + r.w - 20.0 * dp, cy, on, dp);
                }
            }
            if !matches!(lead, Lead::Heading) {
                let x = if matches!(lead, Lead::Value(_) | Lead::Switch(_)) { r.x + 20.0 * dp } else { r.x + 64.0 * dp };
                let name = p.fonts.fit(&name, size, r.w - (x - r.x) - 90.0 * dp);
                p.text(&name, size, x, cy + 5.0 * dp, ink::text());
                let hit = Rect { y: r.y.max(top_edge), h: (r.y + r.h).min(end_edge) - r.y.max(top_edge), ..r };
                self.hits.push((hit, cmd, None));
            }
            y += h;
        }
        self.scroll_bar(p, 7, Rect::new(card.x, top_edge, card.w, end_edge - top_edge));
        // Page tabs over the rows scrolled under them.
        p.round_rect(Rect { h: tabs, ..card }, 24.0 * dp, ink::card());
        p.fill(Rect { y: card.y + tabs / 2.0, h: tabs / 2.0, ..card }, ink::card());
        let tw = card.w / 3.0;
        for (i, name) in [tr("Filter"), tr("Sort"), tr("Display")].iter().enumerate() {
            let r = Rect::new(card.x + i as f32 * tw, card.y, tw, tabs);
            let on = i as u8 == page;
            p.fonts.bold = true;
            p.centered(name, 14.0 * dp, r, if on { ink::primary() } else { ink::dim() });
            p.fonts.bold = false;
            if on {
                p.round_rect(Rect::new(r.x + tw / 2.0 - 28.0 * dp, r.y + r.h - 3.0 * dp, 56.0 * dp, 3.0 * dp), 1.5 * dp, ink::primary());
            }
            self.hits.push((r, Cmd::LibrarySheet(Some(i as u8)), None));
        }
        if self.bottom > 0.0 {
            p.fill(Rect::new(card.x, end_edge, card.w, self.bottom), ink::card());
        }
        p.fill(Rect::new(card.x, card.y + tabs - 1.0, card.w, 1.0), ink::line());
    }

    /// The cover, blurred, for the top of a manga's page.
    fn backdrop(&mut self, id: &Path, w: f32, h: f32) -> Option<&Bitmap> {
        let size = ((w / 16.0).max(1.0) as usize, (h / 16.0).max(1.0) as usize);
        let stale = self.backdrop.as_ref().is_none_or(|(p, s, _)| p != id || *s != size);
        if stale {
            let Some(Some(cover)) = self.covers.get(id) else { return None };
            let b = cover.thumbnail(size.0, size.1).blur(2);
            self.backdrop = Some((id.to_path_buf(), size, b));
        }
        self.backdrop.as_ref().map(|b| &b.2)
    }

    fn draw_manga(&mut self, p: &mut Painter, m: usize) {
        let dp = self.dp;
        let manga = self.library[m].clone();
        let top = self.top + 64.0 * dp;
        let w = self.w;
        let k = key(&manga.path);
        let about = manga.online.as_ref().map_or("", |o| o.about.as_str());
        let all = p.fonts.wrap(about, 14.0 * dp, w - 32.0 * dp, 40);
        let longer = all.len() > 3;
        let about = if self.expanded { all } else { p.fonts.wrap(about, 14.0 * dp, w - 32.0 * dp, 3) };
        // Header, buttons, description, then the line above the chapters.
        let header = top + 166.0 * dp;
        let actions = header + 8.0 * dp;
        let text_top = actions + 72.0 * dp;
        let text_h = if about.is_empty() { 0.0 } else { about.len() as f32 * 20.0 * dp + if longer { 28.0 } else { 12.0 } * dp };
        let list = text_top + text_h + 48.0 * dp;
        let row = 64.0 * dp;
        let shown = self.shown_chapters(m);
        let s = &mut self.scroll[3];
        s.max = (list + shown.len() as f32 * row + 88.0 * dp + self.bottom - self.h).max(0.0);
        s.by(0.0);
        let scroll = s.y;
        let y0 = -scroll;

        if let Some(b) = self.backdrop(&manga.path, w, header) {
            p.image(b, Rect::new(0.0, y0, w, header));
            p.shade(Rect::new(0.0, y0, w, header), ink::bg(), 0.72);
            p.gradient(Rect::new(0.0, y0 + header * 0.4, w, header * 0.6 + 1.0), ink::bg(), 0.0, 1.0);
        }
        let cover = Rect::new(16.0 * dp, y0 + top + 8.0 * dp, 100.0 * dp, 150.0 * dp);
        self.cover(p, &manga.path, cover, 6.0 * dp);
        let (x, width) = (132.0 * dp, w - 148.0 * dp);
        p.fonts.bold = true;
        let lines = p.fonts.wrap(&manga.title, 20.0 * dp, width, 3);
        let mut y = cover.y + 22.0 * dp;
        for l in &lines {
            p.text(l, 20.0 * dp, x, y, ink::text());
            y += 26.0 * dp;
        }
        p.fonts.bold = false;
        let unread = self.unread(m);
        let info = fill("{}  ·  {} unread", &[&chapters(manga.chapters.len()), &unread]);
        let source = if manga.online.is_some() { Icon::Public } else { Icon::Folder };
        for (icon, l) in [(source, if manga.online.is_some() { manga.source.as_str() } else { tr(&manga.source) }), (Icon::Book, &info)] {
            p.icon(icon, x + 8.0 * dp, y - 5.0 * dp, 16.0 * dp, ink::dim());
            let l = p.fonts.fit(l, 14.0 * dp, width - 24.0 * dp);
            p.text(&l, 14.0 * dp, x + 24.0 * dp, y, ink::dim());
            y += 22.0 * dp;
        }

        // Mihon's row of buttons with an icon above a word.
        let names: Vec<&str> =
            self.store.categories.iter().filter(|c| self.store.in_category(&k, c)).map(|c| c.as_str()).collect();
        let mut buttons = Vec::new();
        if let Some(o) = &manga.online {
            let moving = self.hunt.as_ref().and_then(|h| h.moving.as_ref()).filter(|_| self.tab == Tab::Browse);
            if moving.is_some_and(|id| *id != manga.path) {
                buttons.push((Icon::Move, tr("Move here").to_string(), true, Cmd::MoveHere(m)));
            } else {
                let (icon, text) = if o.kept { (Icon::Favorite, tr("In library")) } else { (Icon::FavoriteBorder, tr("Add to library")) };
                buttons.push((icon, text.to_string(), o.kept, Cmd::Keep(m)));
                if o.kept {
                    buttons.push((Icon::Move, tr("Move").into(), false, Cmd::Move(m)));
                }
            }
            buttons.push((Icon::Download, tr("Download").into(), false, Cmd::DownloadMenu(m)));
        }
        let category = if names.is_empty() { tr("Categories").into() } else { names.join(", ") };
        buttons.push((Icon::Label, category, !names.is_empty(), Cmd::Categories));
        buttons.push((Icon::ReaderMode, tr(self.store.mode(&k).label()).into(), false, Cmd::TitleMode(m)));
        // Wide windows keep the buttons together under the cover.
        let bw = ((w - 16.0 * dp) / buttons.len() as f32).min(120.0 * dp);
        let size = if bw < 80.0 * dp { 10.5 * dp } else { 12.0 * dp };
        for (i, (icon, text, on, cmd)) in buttons.into_iter().enumerate() {
            let r = Rect::new(8.0 * dp + i as f32 * bw, y0 + actions, bw, 64.0 * dp);
            let ink = if on { ink::primary() } else { ink::dim() };
            p.icon(icon, r.x + bw / 2.0, r.y + 20.0 * dp, 24.0 * dp, ink);
            let text = p.fonts.fit(&text, size, bw - 4.0 * dp);
            p.centered(&text, size, Rect::new(r.x + 2.0 * dp, r.y + 38.0 * dp, bw - 4.0 * dp, 16.0 * dp), ink);
            self.hits.push((r, cmd, None));
        }

        if !about.is_empty() {
            let mut y = y0 + text_top + 14.0 * dp;
            for l in &about {
                p.text(l, 14.0 * dp, 16.0 * dp, y, ink::dim());
                y += 20.0 * dp;
            }
            if longer {
                if !self.expanded {
                    p.gradient(Rect::new(0.0, y - 36.0 * dp, w, 24.0 * dp), ink::bg(), 0.0, 0.9);
                }
                let icon = if self.expanded { Icon::ExpandLess } else { Icon::ExpandMore };
                p.icon(icon, w / 2.0, y + 2.0 * dp, 24.0 * dp, ink::dim());
                self.hits.push((Rect::new(0.0, y0 + text_top, w, text_h), Cmd::Expand, None));
            }
        }
        let looking = self.looking.contains(&manga.path);
        let y = y0 + list - 48.0 * dp;
        p.fonts.bold = true;
        let head = match (looking && manga.chapters.is_empty(), shown.len() == manga.chapters.len()) {
            (true, _) => tr("Looking for chapters…").into(),
            (_, true) => chapters(manga.chapters.len()),
            _ => fill("{} of {}", &[&shown.len(), &count(manga.chapters.len(), OF_CHAPTERS)]),
        };
        p.text(&head, 16.0 * dp, 16.0 * dp, y + 30.0 * dp, ink::text());
        p.fonts.bold = false;
        if looking && !manga.chapters.is_empty() {
            let t = tr("Checking for new chapters…");
            let tw = p.fonts.width(t, 12.0 * dp);
            p.text(t, 12.0 * dp, w - 16.0 * dp - tw, y + 29.0 * dp, ink::faint());
        }
        if manga.chapters.is_empty() && !looking {
            p.centered(tr("No chapters"), 15.0 * dp, Rect::new(0.0, y0 + list, w, 60.0 * dp), ink::dim());
        }

        for (i, c) in shown.into_iter().enumerate() {
            let chapter = &manga.chapters[c];
            let y = y0 + list + i as f32 * row;
            if y + row < top || y > self.h {
                continue;
            }
            let g = self.store.progress(&key(&chapter.path));
            let room = if chapter.url.is_some() { 64.0 } else { 16.0 } * dp;
            let (ink, detail_ink) = if g.read { (ink::read(), ink::read()) } else { (ink::text(), ink::dim()) };
            let mut x = 16.0 * dp;
            if !g.read {
                let lift = if g.page == 0 && chapter.group.is_empty() { 10.0 * dp } else { 0.0 };
                p.circle(x + 4.0 * dp, y + 21.0 * dp + lift, 4.0 * dp, ink::primary());
                x += 14.0 * dp;
            }

            let state = match g {
                Progress { read: true, .. } => String::new(),
                // Imported progress does not say how many pages there are.
                Progress { page, total: 0, .. } if page > 0 => fill("Page {}", &[&(page + 1)]),
                Progress { page, total, .. } if page > 0 => fill("Page {} of {}", &[&(page + 1), &total]),
                _ => String::new(),
            };
            let parts: Vec<&str> = [state.as_str(), chapter.group.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
            // A single line sits in the middle of the row.
            let lift = if parts.is_empty() { 10.0 * dp } else { 0.0 };
            if self.store.bookmarked(&key(&chapter.path)) {
                p.icon(Icon::Bookmark, x + 8.0 * dp, y + 22.0 * dp + lift, 18.0 * dp, ink::primary());
                x += 22.0 * dp;
            }
            let name = p.fonts.fit(&chapter.name, 15.0 * dp, w - x - room);
            p.text(&name, 15.0 * dp, x, y + 27.0 * dp + lift, ink);
            let state = p.fonts.fit(&parts.join("  ·  "), 13.0 * dp, w - 32.0 * dp - room);
            p.text(&state, 13.0 * dp, 16.0 * dp, y + 47.0 * dp, detail_ink);
            self.hits.push((Rect::new(0.0, y, w, row), Cmd::Read(m, c), Some(Cmd::ChapterMenu(m, c))));
            if chapter.url.is_none() {
                continue;
            }
            self.download_state(p, m, c, Rect::new(w - 64.0 * dp, y, 56.0 * dp, row), detail_ink);
        }

        // Mihon's floating button.
        if !manga.chapters.is_empty() {
            let started = manga.chapters.iter().any(|c| self.store.progress(&key(&c.path)).started());
            let label = match (unread, started) {
                (0, _) => tr("Read again"),
                (_, true) => tr("Resume"),
                _ => tr("Start"),
            };
            p.fonts.bold = true;
            let fw = p.fonts.width(label, 15.0 * dp) + 68.0 * dp;
            let r = Rect::new(w - 16.0 * dp - fw, self.h - self.bottom - 72.0 * dp, fw, 56.0 * dp);
            p.round_rect(Rect { y: r.y + 2.0 * dp, ..r }, 16.0 * dp, ink::shadow());
            p.round_rect(r, 16.0 * dp, ink::primary_box());
            p.icon(Icon::Play, r.x + 30.0 * dp, r.y + r.h / 2.0, 24.0 * dp, ink::on_primary_box());
            p.text(label, 15.0 * dp, r.x + 50.0 * dp, r.y + 33.0 * dp, ink::on_primary_box());
            p.fonts.bold = false;
            self.hits.push((r, Cmd::Resume(m), None));
        }

        self.scroll_bar(p, 3, Rect::new(0.0, top, w, self.h - self.bottom - top));
        // The bar fills in once the header has scrolled away.
        let fill = ((scroll - 100.0 * dp) / (60.0 * dp)).clamp(0.0, 1.0);
        let bar = Rect::new(0.0, 0.0, w, top);
        p.shade(bar, ink::bg(), fill);
        self.hits.push((bar, Cmd::Nothing, None));
        self.icon_button(p, 28.0 * dp, self.top + 32.0 * dp, Icon::Back, ink::text(), Cmd::Back);
        if fill >= 1.0 {
            let title = p.fonts.fit(&manga.title, 20.0 * dp, w - 130.0 * dp);
            p.text(&title, 20.0 * dp, 64.0 * dp, self.top + 39.0 * dp, ink::text());
        }
        let filter = if self.store.chapter_view & !crate::store::OLDEST_FIRST != 0 { ink::primary() } else { ink::dim() };
        let cx = w - 28.0 * dp - if manga.online.is_some() { 96.0 } else { 0.0 } * dp;
        self.icon_button(p, cx, self.top + 32.0 * dp, Icon::Filter, filter, Cmd::ChapterView);
        if manga.online.is_some() {
            self.actions(p, &[(Icon::Refresh, Cmd::LookAgain(m)), (Icon::Download, Cmd::DownloadMenu(m))]);
        }
    }

    /// The chapters a manga's page lists, in the order it lists them.
    fn shown_chapters(&self, m: usize) -> Vec<usize> {
        use crate::store::{MARKED, OLDEST_FIRST, SAVED, UNREAD};
        let v = self.store.chapter_view;
        let manga = &self.library[m];
        let mut list: Vec<usize> = (0..manga.chapters.len())
            .filter(|c| {
                let chapter = &manga.chapters[*c];
                let k = key(&chapter.path);
                (v & UNREAD == 0 || !self.store.progress(&k).read)
                    && (v & SAVED == 0 || chapter.file.is_some())
                    && (v & MARKED == 0 || self.store.bookmarked(&k))
            })
            .collect();
        // Newest first, like Mihon.
        if v & OLDEST_FIRST == 0 {
            list.reverse();
        }
        list
    }

    /// The download button of a site's chapter, drawn in the middle of `r`.
    fn download_state(&mut self, p: &mut Painter, m: usize, c: usize, r: Rect, ink: u32) {
        let dp = self.dp;
        let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let chapter = &self.library[m].chapters[c];
        let own = self.loader.library().map(|l| l.join("downloads"));
        let mine = |f: &PathBuf| own.as_ref().is_some_and(|o| f.starts_with(o));
        let cmd = match (self.downloads.get(&chapter.path), &chapter.file) {
            (Some((_, 0)), _) => {
                p.ring(cx, cy, 11.0 * dp, 2.0 * dp, ink::line(), 1.0);
                let icon = if self.store.paused { Icon::Pause } else { Icon::Waiting };
                p.icon(icon, cx, cy, 16.0 * dp, ink::dim());
                Cmd::StopDownload(m, c)
            }
            (Some((n, all)), _) => {
                p.ring(cx, cy, 11.0 * dp, 2.0 * dp, ink::line(), 1.0);
                p.ring(cx, cy, 11.0 * dp, 2.0 * dp, ink::primary(), *n as f32 / *all as f32);
                p.icon(Icon::ArrowDown, cx, cy, 14.0 * dp, ink::primary());
                Cmd::StopDownload(m, c)
            }
            (_, None) => {
                p.ring(cx, cy, 11.0 * dp, 1.8 * dp, ink, 1.0);
                p.icon(Icon::ArrowDown, cx, cy, 15.0 * dp, ink);
                Cmd::Download(m, c)
            }
            // Files of other apps are not this one's to delete.
            (_, Some(f)) if !mine(f) => {
                p.icon(Icon::Downloaded, cx, cy, 24.0 * dp, ink::faint());
                Cmd::Nothing
            }
            _ if self.doomed.as_ref() == Some(&chapter.path) => {
                p.circle(cx, cy, 16.0 * dp, ink::error());
                p.icon(Icon::Delete, cx, cy, 20.0 * dp, ink::on_error());
                Cmd::Delete(m, c)
            }
            _ => {
                p.icon(Icon::Downloaded, cx, cy, 24.0 * dp, ink);
                Cmd::Delete(m, c)
            }
        };
        self.hits.push((r, cmd, None));
    }

    /// Chapters found by looking for news, newest first.
    fn updates(&self) -> Vec<(u64, usize, usize)> {
        let mut items = Vec::new();
        for (m, manga) in self.library.iter().enumerate() {
            if manga.online.as_ref().is_some_and(|o| o.kept) {
                items.extend(manga.chapters.iter().enumerate().filter(|(_, c)| c.found > 0).map(|(c, ch)| (ch.found, m, c)));
            }
        }
        items.sort_by(|a, b| b.cmp(a));
        items.truncate(300);
        items
    }

    fn draw_updates(&mut self, p: &mut Painter) {
        let dp = self.dp;
        let (l, top, end) = (self.left, self.top + 64.0 * dp, self.tabs_top());
        let (row, head) = (80.0 * dp, 44.0 * dp);
        let items = self.updates();
        let now = unix_now();
        let last = self.store.shelf.titles.iter().map(|t| t.checked).max().unwrap_or(0);
        let state = match (self.refreshing, last) {
            (n, _) if n > 0 => fill("Looking for new chapters of {}…", &[&count(n, OF_TITLES)]),
            (_, 0) => tr("Not looked for new chapters yet").into(),
            (_, t) => fill("Last looked for new chapters: {}", &[&ago(now.saturating_sub(t)).to_lowercase()]),
        };
        if items.is_empty() {
            self.empty(p, &[tr("No recent updates."), tr("New chapters of titles in your"), tr("library will show up here.")]);
        }
        // Rows grouped under the day they were found, under a line about the last look.
        let mut lines: Vec<(Option<String>, f32)> = Vec::new();
        let mut group = None;
        let mut y = 40.0 * dp;
        for (t, ..) in &items {
            let label = when(now.saturating_sub(*t));
            if group.as_ref() != Some(&label) {
                lines.push((Some(label.clone()), y));
                y += head;
                group = Some(label);
            }
            lines.push((None, y));
            y += row;
        }
        let s = &mut self.scroll[6];
        s.max = (y + 8.0 * dp - (end - top)).max(0.0);
        s.by(0.0);
        let scroll = s.y;
        let state = p.fonts.fit(&state, 13.0 * dp, self.w - l - 32.0 * dp);
        p.text(&state, 13.0 * dp, l + 16.0 * dp, top + 26.0 * dp - scroll, ink::faint());
        let mut items = items.into_iter();
        for (label, at) in lines {
            let y = top + at - scroll;
            if let Some(label) = label {
                if y + head > top && y < end {
                    p.fonts.bold = true;
                    p.text(&label, 14.0 * dp, l + 16.0 * dp, y + 28.0 * dp, ink::dim());
                    p.fonts.bold = false;
                }
                continue;
            }
            let Some((_, m, c)) = items.next() else { break };
            if y + row < top || y > end {
                continue;
            }
            let manga = &self.library[m];
            let chapter = &manga.chapters[c];
            let g = self.store.progress(&key(&chapter.path));
            let (ink, detail) = if g.read { (ink::read(), ink::read()) } else { (ink::text(), ink::dim()) };
            let cover = Rect::new(l + 16.0 * dp, y + 8.0 * dp, 43.0 * dp, 64.0 * dp);
            self.cover(p, &manga.path, cover, 6.0 * dp);
            let (x, width) = (l + 75.0 * dp, self.w - l - 75.0 * dp - 64.0 * dp);
            p.fonts.bold = true;
            let title = p.fonts.fit(&manga.title, 15.0 * dp, width);
            p.text(&title, 15.0 * dp, x, y + 33.0 * dp, ink);
            p.fonts.bold = false;
            let mut cx = x;
            if !g.read {
                p.circle(cx + 4.0 * dp, y + 50.0 * dp, 4.0 * dp, ink::primary());
                cx += 14.0 * dp;
            }
            let name = match g {
                Progress { read: false, page, total, .. } if page > 0 && total > 0 => format!("{}  ·  {}", chapter.name, fill("Page {} of {}", &[&(page + 1), &total])),
                _ => chapter.name.clone(),
            };
            let name = p.fonts.fit(&name, 13.0 * dp, width - (cx - x));
            p.text(&name, 13.0 * dp, cx, y + 55.0 * dp, detail);
            self.hits.push((Rect::new(l, y, self.w - l, row), Cmd::Read(m, c), Some(Cmd::Open(m))));
            self.hits.push((cover, Cmd::Open(m), None));
            self.download_state(p, m, c, Rect::new(self.w - 64.0 * dp, y, 56.0 * dp, row), detail);
        }
        self.scroll_bar(p, 6, Rect::new(l, top, self.w - l, end - top));
        self.bar(p, tr("Updates"), false);
        self.actions(p, &[(Icon::Refresh, Cmd::Rescan)]);
    }

    fn draw_downloads(&mut self, p: &mut Painter) {
        let dp = self.dp;
        let (top, row) = (self.top + 64.0 * dp, 76.0 * dp);
        let queue = self.store.queue.clone();
        if queue.is_empty() {
            self.empty(p, &[tr("No downloads.")]);
        }
        let s = &mut self.scroll[4];
        s.max = (queue.len() as f32 * row + 88.0 * dp - (self.h - self.bottom - top)).max(0.0);
        s.by(0.0);
        let scroll = s.y;
        for (i, d) in queue.iter().enumerate() {
            let y = top + i as f32 * row - scroll;
            if y + row < top || y > self.h {
                continue;
            }
            // The chapter's own name where the library still has it.
            let chapter = self.library.iter().flat_map(|m| &m.chapters).find(|c| c.path == d.id);
            let name = chapter.map_or(d.name.as_str(), |c| c.name.as_str());
            let width = self.w - 88.0 * dp;
            p.fonts.bold = true;
            let title = p.fonts.fit(&d.title, 15.0 * dp, width);
            p.text(&title, 15.0 * dp, 16.0 * dp, y + 24.0 * dp, ink::text());
            p.fonts.bold = false;
            let (done, all) = self.downloads.get(&d.id).copied().unwrap_or((0, 0));
            let state = match (self.store.paused, all) {
                (true, _) => tr("Paused").to_string(),
                (_, 0) => tr("Waiting").into(),
                _ => fill("{} of {} pages", &[&done, &all]),
            };
            let line = p.fonts.fit(&format!("{name}  ·  {state}"), 13.0 * dp, width);
            p.text(&line, 13.0 * dp, 16.0 * dp, y + 44.0 * dp, ink::dim());
            let track = Rect::new(16.0 * dp, y + 56.0 * dp, width, 4.0 * dp);
            p.round_rect(track, 2.0 * dp, ink::line());
            if all > 0 && done > 0 {
                p.round_rect(Rect { w: track.w * done as f32 / all as f32, ..track }, 2.0 * dp, ink::primary());
            }
            self.icon_button(p, self.w - 36.0 * dp, y + row / 2.0, Icon::Close, ink::dim(), Cmd::Unqueue(i));
        }
        self.scroll_bar(p, 4, Rect::new(0.0, top, self.w, self.h - self.bottom - top));
        if !queue.is_empty() {
            // A floating button to pause and go on, as in Mihon.
            let (icon, label) = if self.store.paused { (Icon::Play, tr("Resume")) } else { (Icon::Pause, tr("Pause")) };
            p.fonts.bold = true;
            let fw = p.fonts.width(label, 15.0 * dp) + 68.0 * dp;
            let r = Rect::new(self.w - 16.0 * dp - fw, self.h - self.bottom - 72.0 * dp, fw, 56.0 * dp);
            p.round_rect(Rect { y: r.y + 2.0 * dp, ..r }, 16.0 * dp, ink::shadow());
            p.round_rect(r, 16.0 * dp, ink::primary_box());
            p.icon(icon, r.x + 30.0 * dp, r.y + r.h / 2.0, 24.0 * dp, ink::on_primary_box());
            p.text(label, 15.0 * dp, r.x + 50.0 * dp, r.y + 33.0 * dp, ink::on_primary_box());
            p.fonts.bold = false;
            self.hits.push((r, Cmd::PauseDownloads, None));
        }
        let title = match queue.len() {
            0 => tr("Downloads").to_string(),
            n => fill("Downloads ({})", &[&n]),
        };
        self.bar(p, &title, true);
        if !queue.is_empty() {
            self.actions(p, &[(Icon::Delete, Cmd::ClearDownloads)]);
        }
    }

    fn draw_extensions(&mut self, p: &mut Painter) {
        let dp = self.dp;
        let (l, top) = (self.left, self.top + (64.0 + FIND) * dp);
        let (row, head) = (64.0 * dp, 44.0 * dp);
        // Sites of lists the user took away stay known until the app closes.
        let shown = Site::all().into_iter().filter(|s| s.info().repo.is_empty() || self.store.repos.contains(&s.info().repo));
        let shown = shown.filter(|s| !s.info().adult || self.store.adult || self.store.installed(*s));
        let mut lines: Vec<(Option<&str>, Option<Site>)> = Vec::new();
        let shown: Vec<Site> = shown.filter(|s| self.looked_for(*s)).collect();
        for site in by_language(shown.into_iter()) {
            if lines.iter().rev().find_map(|l| l.1).is_none_or(|s| s.language() != site.language()) {
                lines.push((Some(site.language()), None));
            }
            lines.push((None, Some(site)));
        }
        if lines.is_empty() && !Site::all().is_empty() {
            lines.push((Some(tr("No such site in your lists.")), None));
        }
        lines.push((Some(tr("Lists of sites")), None));
        let repos = self.store.repos.clone();
        if repos.is_empty() {
            let hint = [tr("No sites come with the app. Add a list of"), tr("sites by its address; its sites appear here.")];
            for (i, line) in hint.iter().enumerate() {
                p.text(line, 14.0 * dp, l + 16.0 * dp, self.h - self.bottom - 60.0 * dp + i as f32 * 22.0 * dp, ink::dim());
            }
        }
        let height: f32 = lines.iter().map(|l| if l.0.is_some() { head } else { row }).sum::<f32>() + (repos.len() + 2) as f32 * row;
        let covered = self.covered(self.h - self.bottom);
        let s = &mut self.scroll[4];
        s.max = (height + 16.0 * dp + covered - (self.h - self.bottom - top)).max(0.0);
        s.by(0.0);
        let mut y = top - s.y;
        for line in lines {
            if let (Some(language), _) = line {
                p.fonts.bold = true;
                p.text(tr(language), 14.0 * dp, l + 16.0 * dp, y + 28.0 * dp, ink::dim());
                p.fonts.bold = false;
                y += head;
                continue;
            }
            let Some(site) = line.1 else { continue };
            if y + row >= top && y <= self.h {
                avatar(p, site, Rect::new(l + 16.0 * dp, y + 12.0 * dp, 40.0 * dp, 40.0 * dp), dp);
                let on = self.store.installed(site);
                let label = if on { tr("Remove") } else { tr("Add") };
                p.fonts.bold = true;
                let bw = p.fonts.width(label, 14.0 * dp) + 32.0 * dp;
                p.fonts.bold = false;
                let x = l + 72.0 * dp;
                let room = self.w - x - bw - 28.0 * dp;
                let name = p.fonts.fit(site.name(), 16.0 * dp, room);
                p.text(&name, 16.0 * dp, x, y + 29.0 * dp, ink::text());
                let from = crate::web::host(&site.info().repo);
                let kind = match engine_name(site) {
                    "" => fill("from {}", &[&from]),
                    engine => fill("{} site, from {}", &[&engine, &from]),
                };
                let adult = if site.info().adult { "18+  ·  " } else { "" };
                let detail = p.fonts.fit(&format!("{adult}{}  ·  {kind}", crate::web::host(&site.info().home)), 13.0 * dp, room);
                p.text(&detail, 13.0 * dp, x, y + 48.0 * dp, ink::dim());
                self.hits.push((Rect::new(l, y, self.w - l, row), Cmd::Install(site), None));
                let r = Rect::new(self.w - 16.0 * dp - bw, y + 14.0 * dp, bw, 36.0 * dp);
                if on {
                    p.round_rect(r, r.h / 2.0, ink::line());
                    p.round_rect(r.inset(1.0 * dp), r.h / 2.0, ink::bg());
                    p.fonts.bold = true;
                    p.centered(label, 14.0 * dp, r, ink::primary());
                    p.fonts.bold = false;
                    self.hits.push((r, Cmd::Install(site), None));
                } else {
                    self.button(p, r, label, ink::primary(), ink::on_primary(), Cmd::Install(site));
                }
            }
            y += row;
        }
        for (i, url) in repos.iter().enumerate() {
            let known = Site::all().iter().filter(|s| s.info().repo == *url).count();
            let detail = match &self.reading_list {
                Some((r, done, all)) if r == url => fill("Reading: {} of {}", &[done, all]),
                _ => format!("{}  ·  {}", crate::web::host(url), count(known, SITES)),
            };
            let url = url.strip_prefix(SERVER).unwrap_or(url);
            self.row(p, y, row, Lead::Icon(Icon::Public), url, &detail, ink::text(), self.w - 56.0 * dp);
            self.hits.push((Rect::new(l, y, self.w - l, row), Cmd::Nothing, None));
            self.icon_button(p, self.w - 32.0 * dp, y + row / 2.0, Icon::Delete, ink::dim(), Cmd::RemoveRepo(i));
            y += row;
        }
        self.row(p, y, row, Lead::Icon(Icon::Add), tr("Add a list"), tr("By its address"), ink::primary(), self.w - 16.0 * dp);
        self.hits.push((Rect::new(l, y, self.w - l, row), Cmd::AddRepo, None));
        y += row;
        self.row(p, y, row, Lead::Icon(Icon::Add), tr("Add a server"), tr("Your own Komga or Kavita"), ink::primary(), self.w - 16.0 * dp);
        self.hits.push((Rect::new(l, y, self.w - l, row), Cmd::AddServer, None));
        self.scroll_bar(p, 4, Rect::new(l, top, self.w - l, self.h - self.bottom - top));
        self.bar(p, tr("Sites"), true);
        self.find_bar(p, top - FIND * dp);
        self.language_button(p);
        if !repos.is_empty() {
            self.icon_button(p, self.w - 76.0 * dp, self.top + 32.0 * dp, Icon::Refresh, ink::dim(), Cmd::RefreshRepos);
        }
    }

    fn draw_history(&mut self, p: &mut Painter) {
        let dp = self.dp;
        let (l, top, end) = (self.left, self.top + 64.0 * dp, self.tabs_top());
        let (row, head) = (96.0 * dp, 44.0 * dp);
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
        let some = !items.is_empty();
        if !some {
            self.empty(p, &[tr("The history is empty.")]);
        }
        // Rows grouped under the time they were read.
        let now = unix_now();
        let mut lines: Vec<(Option<String>, f32)> = Vec::new();
        let mut last = None;
        let mut y = 0.0;
        for (t, ..) in &items {
            let label = when(now.saturating_sub(*t));
            if last.as_ref() != Some(&label) {
                lines.push((Some(label.clone()), y));
                y += head;
                last = Some(label);
            }
            lines.push((None, y));
            y += row;
        }
        let s = &mut self.scroll[1];
        s.max = (y + 8.0 * dp - (end - top)).max(0.0);
        s.by(0.0);
        let scroll = s.y;
        let mut items = items.into_iter();
        for (label, at) in lines {
            let y = top + at - scroll;
            if let Some(label) = label {
                if y + head > top && y < end {
                    p.fonts.bold = true;
                    p.text(&label, 14.0 * dp, l + 16.0 * dp, y + 28.0 * dp, ink::dim());
                    p.fonts.bold = false;
                }
                continue;
            }
            let Some((t, m, c)) = items.next() else { break };
            if y + row < top || y > end {
                continue;
            }
            let manga = &self.library[m];
            self.cover(p, &manga.path, Rect::new(l + 16.0 * dp, y + 8.0 * dp, 54.0 * dp, 80.0 * dp), 6.0 * dp);
            let (x, width) = (l + 86.0 * dp, self.w - l - 190.0 * dp);
            p.fonts.bold = true;
            let lines = p.fonts.wrap(&manga.title, 15.0 * dp, width, 2);
            p.fonts.bold = false;
            let mut ty = y + 30.0 * dp + if lines.len() == 1 { 8.0 * dp } else { 0.0 };
            p.fonts.bold = true;
            for line in &lines {
                p.text(line, 15.0 * dp, x, ty, ink::text());
                ty += 19.0 * dp;
            }
            p.fonts.bold = false;
            let g = self.store.progress(&key(&manga.chapters[c].path));
            let page = match g {
                Progress { read: true, .. } => String::new(),
                Progress { page, total: 0, .. } => format!("  ·  {}", fill("Page {}", &[&(page + 1)])),
                Progress { page, total, .. } => format!("  ·  {}", fill("Page {} of {}", &[&(page + 1), &total])),
            };
            let detail = format!("{}{page}  ·  {}", manga.chapters[c].name, ago(now.saturating_sub(t)));
            let detail = p.fonts.fit(&detail, 13.0 * dp, width);
            p.text(&detail, 13.0 * dp, x, ty + 2.0 * dp, ink::dim());
            self.hits.push((Rect::new(l, y, self.w - l, row), Cmd::Open(m), Some(Cmd::Read(m, c))));
            self.icon_button(p, self.w - 76.0 * dp, y + row / 2.0, Icon::Play, ink::dim(), Cmd::Read(m, c));
            self.icon_button(p, self.w - 32.0 * dp, y + row / 2.0, Icon::Delete, ink::dim(), Cmd::ForgetMenu(Some((m, c))));
        }
        self.scroll_bar(p, 1, Rect::new(l, top, self.w - l, end - top));
        self.bar(p, tr("History"), false);
        if some {
            self.icon_button(p, self.w - 32.0 * dp, self.top + 32.0 * dp, Icon::Delete, ink::text(), Cmd::ForgetMenu(None));
        }
    }

    /// What every site has found: for each its name and a row of covers.
    fn draw_hunt(&mut self, p: &mut Painter, h: &Hunt) {
        let dp = self.dp;
        let (l, top, end) = (self.left, self.top + 64.0 * dp, self.tabs_top());
        let (cols, gap, cw, ch) = self.grid();
        let (state, head) = (40.0 * dp, 52.0 * dp);
        let row = head + ch + gap;
        let covered = self.covered(end);
        let s = &mut self.scroll[10];
        s.max = (state + h.found.len() as f32 * row + 8.0 * dp + covered - (end - top)).max(0.0);
        s.by(0.0);
        let scroll = s.y;
        let left = h.waiting.len() + h.running.len();
        let line = match (left, h.failed) {
            _ if h.asked.is_empty() => tr("Asks every site you have added").to_string(),
            (0, 0) => fill("Found on {} of {}", &[&h.found.len(), &count(h.all, OF_SITES)]),
            (0, n) => fill("Found on {} of {}, no answer from {}", &[&h.found.len(), &count(h.all, OF_SITES), &n]),
            _ => fill("Asked {} of {}…", &[&(h.all - left), &count(h.all, OF_SITES)]),
        };
        let line = if h.moving.is_some() { format!("{}  ·  {line}", tr("Choose where to move")) } else { line };
        let line = p.fonts.fit(&line, 13.0 * dp, self.w - l - 32.0 * dp);
        p.text(&line, 13.0 * dp, l + 16.0 * dp, top + 26.0 * dp - scroll, ink::dim());
        for (i, (site, titles)) in h.found.iter().enumerate() {
            let y = top + state + i as f32 * row - scroll;
            if y + row < top || y > end {
                continue;
            }
            avatar(p, *site, Rect::new(l + 12.0 * dp, y + 8.0 * dp, 36.0 * dp, 36.0 * dp), dp);
            let room = self.w - l - 104.0 * dp;
            p.fonts.bold = true;
            let name = p.fonts.fit(site.name(), 15.0 * dp, room);
            p.text(&name, 15.0 * dp, l + 58.0 * dp, y + 23.0 * dp, ink::text());
            p.fonts.bold = false;
            p.text(tr(site.language()), 12.5 * dp, l + 58.0 * dp, y + 41.0 * dp, ink::dim());
            p.icon(Icon::Search, self.w - 28.0 * dp, y + head / 2.0, 22.0 * dp, ink::dim());
            self.hits.push((Rect::new(l, y, self.w - l, head), Cmd::HuntSite(i), None));
            for (j, t) in titles.iter().take(cols).enumerate() {
                self.want_cover(t);
                let r = Rect::new(l + gap + j as f32 * (cw + gap), y + head, cw, ch);
                self.found_item(p, t, r, Cmd::Hunted(i, j));
            }
        }
        if left == 0 && h.found.is_empty() && !h.asked.is_empty() {
            self.empty(p, &[tr("Nothing found.")]);
        }
        self.scroll_bar(p, 10, Rect::new(l, top, self.w - l, end - top));
        self.text_bar(p, &h.query, tr("Search all sites"), Icon::Search);
    }

    /// A title of a site in a grid, dimmed when it is in the library.
    fn found_item(&mut self, p: &mut Painter, t: &Title, r: Rect, cmd: Cmd) {
        let dp = self.dp;
        self.grid_item(p, &t.id(), &t.name, r, 0.0);
        if self.store.shelf.titles.iter().any(|k| k.site == t.site && k.url == t.url) {
            // Mihon dims what is already in the library.
            p.shade(r, ink::bg(), 0.5);
            p.round_corners(r, 6.0 * dp, ink::bg());
            self.badges(p, r.x + 4.0 * dp, r.y + 4.0 * dp, &[(tr("In library").into(), ink::primary(), ink::on_primary())]);
        }
        self.hits.push((r, cmd, None));
    }

    fn draw_browse(&mut self, p: &mut Painter) {
        let dp = self.dp;
        let (l, top, end) = (self.left, self.top + 64.0 * dp, self.tabs_top());
        if let Some(h) = self.hunt.take_if(|_| self.browse.is_none()) {
            self.draw_hunt(p, &h);
            self.hunt = Some(h);
            return;
        }
        let Some(b) = self.browse.take() else {
            let top = top + FIND * dp;
            let (row, head) = (64.0 * dp, 44.0 * dp);
            let mut lines: Vec<(Option<&str>, Option<Site>)> = vec![(None, None)];
            let (mut found, mut others) = (0, 0);
            for site in Site::all().into_iter().filter(|s| self.looked_for(*s)) {
                *if self.store.installed(site) { &mut found } else { &mut others } += 1;
            }
            let some = Site::all().into_iter().any(|s| self.store.installed(s));
            for site in by_language(Site::all().into_iter().filter(|s| self.store.installed(*s) && self.looked_for(*s))) {
                if lines.iter().rev().find_map(|l| l.1).is_none_or(|s| s.language() != site.language()) {
                    lines.push((Some(site.language()), None));
                }
                lines.push((None, Some(site)));
            }
            let height: f32 = lines.iter().map(|l| if l.0.is_some() { head } else { row }).sum::<f32>() + if some { row } else { 0.0 };
            let covered = self.covered(end);
            let s = &mut self.scroll[5];
            s.max = (height + 8.0 * dp + covered - (end - top)).max(0.0);
            s.by(0.0);
            let mut y = top - s.y;
            for line in lines {
                match line {
                    (Some(language), _) => {
                        p.fonts.bold = true;
                        p.text(tr(language), 14.0 * dp, l + 16.0 * dp, y + 28.0 * dp, ink::dim());
                        p.fonts.bold = false;
                        y += head;
                    }
                    (_, Some(site)) => {
                        avatar(p, site, Rect::new(l + 16.0 * dp, y + 12.0 * dp, 40.0 * dp, 40.0 * dp), dp);
                        let x = l + 72.0 * dp;
                        p.text(site.name(), 16.0 * dp, x, y + 29.0 * dp, ink::text());
                        p.text(crate::web::host(&site.info().home), 13.0 * dp, x, y + 48.0 * dp, ink::dim());
                        p.icon(Icon::Search, self.w - 32.0 * dp, y + row / 2.0, 22.0 * dp, ink::dim());
                        self.hits.push((Rect::new(l, y, self.w - l, row), Cmd::Site(site), None));
                        y += row;
                    }
                    (None, None) => {
                        let detail = match Site::all().len() {
                            0 => tr("Add a list of sites first").to_string(),
                            _ if others > 0 && !self.find.trim().is_empty() => fill("Found in your lists, not added yet: {}", &[&others]),
                            known => fill("To choose from: {}, or more lists", &[&count(known, SITES)]),
                        };
                        self.row(p, y, row, Lead::Icon(Icon::Add), tr("Add sites"), &detail, ink::primary(), self.w - 16.0 * dp);
                        self.hits.push((Rect::new(l, y, self.w - l, row), Cmd::Extensions, None));
                        y += row;
                        if some {
                            self.row(p, y, row, Lead::Icon(Icon::Search), tr("Search all sites"), tr("One title, everywhere at once"), ink::primary(), self.w - 16.0 * dp);
                            self.hits.push((Rect::new(l, y, self.w - l, row), Cmd::Hunt, None));
                            y += row;
                        }
                    }
                }
            }
            if found == 0 && some {
                p.text(tr("None of the added sites match."), 14.0 * dp, l + 16.0 * dp, y + 28.0 * dp, ink::dim());
            }
            self.scroll_bar(p, 5, Rect::new(l, top, self.w - l, end - top));
            self.bar(p, tr("Browse"), false);
            self.find_bar(p, top - FIND * dp);
            self.language_button(p);
            return;
        };
        let (cols, gap, cw, ch) = self.grid();
        let row = ch + gap;
        // Without a text there are two lists to choose from.
        let chips = b.asked.is_empty();
        let bar = top;
        let top = top + if chips { 48.0 * dp } else { 0.0 };
        let list = b.titles.len().div_ceil(cols) as f32 * row + gap;
        let covered = self.covered(end);
        let s = &mut self.scroll[5];
        s.max = (list + 70.0 * dp + covered - (end - top)).max(0.0);
        s.by(0.0);
        let scroll = s.y;
        for (i, t) in b.titles.iter().enumerate() {
            let x = l + gap + (i % cols) as f32 * (cw + gap);
            let y = top + gap + (i / cols) as f32 * row - scroll;
            if y + row < top || y > end {
                continue;
            }
            let r = Rect::new(x, y, cw, ch);
            self.found_item(p, t, r, Cmd::Result(i));
        }
        let below = if b.titles.is_empty() { self.h * 0.42 } else { top + list - scroll + 12.0 * dp };
        let r = Rect::new(l + 16.0 * dp, below, self.w - l - 32.0 * dp, 24.0 * dp);
        if b.request.is_some() {
            p.centered(tr("Loading…"), 15.0 * dp, r, ink::dim());
        } else if let Some(e) = &b.error {
            let e = p.fonts.fit(e, 15.0 * dp, r.w);
            p.centered(&e, 15.0 * dp, r, ink::dim());
            let r = Rect::new(l + (self.w - l) / 2.0 - 70.0 * dp, below + 34.0 * dp, 140.0 * dp, 40.0 * dp);
            let again = if b.page == 0 { Cmd::Enter } else { Cmd::MoreResults };
            self.button(p, r, tr("Try again"), ink::card(), ink::text(), again);
        } else if b.titles.is_empty() {
            self.empty(p, &[tr("Nothing found.")]);
        } else if b.more && below < end {
            // Reaching the end fetches the next page.
            p.centered(tr("Loading…"), 15.0 * dp, r, ink::dim());
            self.wants_more = true;
        }
        self.scroll_bar(p, 5, Rect::new(l, top, self.w - l, end - top));
        if chips {
            let strip = Rect::new(l, bar, self.w - l, top - bar);
            p.fill(strip, ink::bg());
            self.hits.push((strip, Cmd::Nothing, None));
            let mut x = l + 16.0 * dp;
            for (name, latest) in [(tr("Popular"), false), (tr("New"), true)] {
                p.fonts.bold = true;
                let bw = p.fonts.width(name, 14.0 * dp) + 40.0 * dp;
                p.fonts.bold = false;
                let (back, front) = if b.latest == latest { (ink::primary_box(), ink::on_primary_box()) } else { (ink::card(), ink::dim()) };
                self.button(p, Rect::new(x, bar + 4.0 * dp, bw, 36.0 * dp), name, back, front, Cmd::Latest(latest));
                x += bw + 8.0 * dp;
            }
        }
        self.text_bar(p, &b.query, &fill("Search {}", &[&b.site.name()]), Icon::Search);
        self.browse = Some(b);
    }

    fn draw_more(&mut self, p: &mut Painter) {
        let dp = self.dp;
        let l = self.left;
        let shown = self.library.iter().filter(|m| m.online.as_ref().is_none_or(|o| o.kept));
        let total: usize = shown.map(|m| m.chapters.len()).sum();
        let found = format!("{}, {}", count(self.kept, TITLES), chapters(total));
        let state = match (self.scanned, self.refreshing) {
            (false, _) => tr("Scanning…").into(),
            (_, 0) => found,
            (_, n) => fill("Asking about {}…", &[&count(n, OF_TITLES)]),
        };
        let downloads = match (self.store.queue.len(), self.loader.library()) {
            (_, None) => tr("Not possible here").into(),
            (0, Some(l)) => fill("Kept in {}", &[&l.join("downloads").display()]),
            (n, _) if self.store.paused => fill("{} waiting, paused", &[&chapters(n)]),
            (n, _) => fill("{} left", &[&chapters(n)]),
        };
        let categories = match self.store.categories.len() {
            0 => tr("None yet, tap to add").into(),
            _ => self.store.categories.join(", "),
        };
        let mut rows = vec![
            (Icon::Hidden, tr("Incognito").to_string(), tr("Reading is not written down").into(), Cmd::Incognito),
            (Icon::Download, tr("Download queue").into(), downloads, Cmd::Downloads),
            (Icon::Chart, tr("Statistics").into(), tr("Time, streaks, charts and awards").into(), Cmd::Statistics),
            (Icon::Label, tr("Categories").into(), categories, Cmd::Categories),
            (Icon::Refresh, tr("Refresh library").into(), state, Cmd::Rescan),
            (Icon::Settings, tr("Settings").into(), tr("Theme, language, reader, downloads and more").into(), Cmd::Settings),
            (Icon::Info, tr("About").into(), tr("Version, changes, licence").into(), Cmd::Section(Section::About)),
        ];
        if self.release.is_some() {
            rows.insert(0, (Icon::NewReleases, tr("App updates").into(), self.update_detail(), Cmd::Updates));
        }
        let (row, logo) = (72.0 * dp, 160.0 * dp);
        let top = self.top;
        let end = self.tabs_top();
        let s = &mut self.scroll[2];
        s.max = (logo + rows.len() as f32 * row + 8.0 * dp - (end - top)).max(0.0);
        s.by(0.0);
        let scroll = s.y;
        let y = top - scroll;
        let (cx, width) = (l + (self.w - l) / 2.0, self.w - l);
        let mark = Rect::new(cx - 36.0 * dp, y + 28.0 * dp, 72.0 * dp, 72.0 * dp);
        p.round_rect(mark, 22.0 * dp, ink::primary_box());
        p.icon(Icon::Book, cx, mark.y + 36.0 * dp, 42.0 * dp, ink::on_primary_box());
        p.fonts.bold = true;
        p.centered("Rust Manga", 18.0 * dp, Rect::new(l, y + 108.0 * dp, width, 24.0 * dp), ink::text());
        p.fonts.bold = false;
        let version = fill("Version {}", &[&env!("CARGO_PKG_VERSION")]);
        p.centered(&version, 13.0 * dp, Rect::new(l, y + 130.0 * dp, width, 20.0 * dp), ink::dim());
        p.fill(Rect::new(l, y + logo - 1.0, width, 1.0), ink::line());
        for (i, (icon, title, detail, cmd)) in rows.into_iter().enumerate() {
            let y = y + logo + i as f32 * row;
            if y + row < 0.0 || y > end {
                continue;
            }
            let mut right = self.w - 16.0 * dp;
            if cmd == Cmd::Incognito {
                let on = self.knob(cmd, self.store.incognito);
                switch(p, right, y + row / 2.0, on, dp);
                right -= 64.0 * dp;
            }
            self.row(p, y, row, Lead::Icon(icon), &title, &detail, ink::text(), right);
            self.hits.push((Rect::new(l, y, self.w - l, row), cmd, None));
        }
        self.scroll_bar(p, 2, Rect::new(l, top, self.w - l, end - top));
        // Only the space of the system's status bar stays clear.
        p.fill(Rect::new(l, 0.0, self.w - l, self.top), ink::bg());
    }

    fn draw_reader(&mut self, p: &mut Painter) {
        let (dp, w, h) = (self.dp, self.w, self.h);
        let look = self.store.look;
        let r = self.reader.as_mut().unwrap();
        r.update(&self.loader, w, h, (760.0 * dp).min(w * look.width as f32 / 10.0));
        let paper = ink::on_paper(look.background % 3 == 2);
        let end = r.draw(p, 15.0 * dp, paper.dim);
        if look.dim > 0 {
            p.shade(Rect::new(0.0, 0.0, w, h), BLACK, look.dim as f32 / 10.0);
        }
        let (m, c, n) = (r.manga, r.chapter, r.pages.len());
        let (shown, mode, menu) = (r.shown(), r.mode, r.menu);
        let last = r.together(shown).1;
        let spread = r.room_for_two().then_some(r.spread);
        let manga = self.library[m].clone();
        if let Some(r) = end {
            let line = |i: f32| Rect::new(r.x + 24.0 * dp, r.y + h * 0.4 + i * 26.0 * dp, w - 48.0 * dp, 26.0 * dp);
            p.centered(tr("Finished"), 14.0 * dp, line(-2.0), paper.dim);
            p.fonts.bold = true;
            p.centered(&manga.chapters[c].name, 18.0 * dp, line(-1.0), paper.text);
            p.fonts.bold = false;
            match manga.chapters.get(c + 1) {
                Some(next) => {
                    p.centered(tr("Next"), 14.0 * dp, line(1.0), paper.dim);
                    p.fonts.bold = true;
                    p.centered(&next.name, 18.0 * dp, line(2.0), paper.text);
                    p.fonts.bold = false;
                    let b = Rect::new(r.x + w / 2.0 - 90.0 * dp, line(4.0).y, 180.0 * dp, 48.0 * dp);
                    self.button(p, b, tr("Next chapter"), paper.primary, paper.on_primary, Cmd::Chapter(true));
                }
                None => p.centered(tr("There is no next chapter"), 15.0 * dp, line(1.5), paper.dim),
            }
        }
        let counter = match shown + 1 {
            first if last > shown => format!("{first}–{} / {n}", last + 1),
            first => format!("{} / {n}", first.min(n)),
        };
        if !menu {
            if shown < n && look.counter {
                let size = 12.0 * dp;
                let tw = p.fonts.width(&counter, size) + 16.0 * dp;
                let r = Rect::new((w - tw) / 2.0, h - self.bottom - 24.0 * dp, tw, 20.0 * dp);
                p.shade(r, BLACK, 0.55);
                p.round_corners(r, 6.0 * dp, BLACK);
                p.centered(&counter, size, r, WHITE);
            }
            return;
        }

        let bar = Rect::new(0.0, 0.0, w, self.top + 64.0 * dp);
        p.shade(bar, ink::bar(), 0.95);
        self.hits.push((bar, Cmd::Nothing, None));
        self.icon_button(p, 28.0 * dp, self.top + 32.0 * dp, Icon::Back, ink::text(), Cmd::Back);
        let width = w - 80.0 * dp;
        p.fonts.bold = true;
        let title = p.fonts.fit(&manga.title, 17.0 * dp, width);
        p.text(&title, 17.0 * dp, 64.0 * dp, self.top + 28.0 * dp, ink::text());
        p.fonts.bold = false;
        let name = p.fonts.fit(&manga.chapters[c].name, 13.5 * dp, width);
        p.text(&name, 13.5 * dp, 64.0 * dp, self.top + 48.0 * dp, ink::dim());

        let y = h - self.bottom - 136.0 * dp;
        let bar = Rect::new(0.0, y, w, h - y);
        p.gradient(Rect::new(0.0, y - 24.0 * dp, w, 24.0 * dp), BLACK, 0.0, 0.5);
        p.shade(bar, BLACK, 0.5);
        self.hits.push((bar, Cmd::Nothing, None));
        // Everything mirrors for right-to-left reading.
        let rtl = mode == Mode::RightToLeft;
        let row = y + 12.0 * dp;
        for (cx, forward, icon) in [(32.0 * dp, rtl, Icon::Previous), (w - 32.0 * dp, !rtl, Icon::Next)] {
            p.circle(cx, row + 24.0 * dp, 24.0 * dp, ink::bar());
            self.icon_button(p, cx, row + 24.0 * dp, icon, ink::text(), Cmd::Chapter(forward));
        }
        let pill = Rect::new(64.0 * dp, row, w - 128.0 * dp, 48.0 * dp);
        p.round_rect(pill, 24.0 * dp, ink::bar());
        let (first, total) = ((if shown == 0 { 0 } else { last }).min(n - 1) + 1, n.to_string());
        let (a, b) = if rtl { (total.clone(), first.to_string()) } else { (first.to_string(), total.clone()) };
        p.centered(&a, 13.0 * dp, Rect::new(pill.x + 4.0 * dp, row, 40.0 * dp, 48.0 * dp), ink::text());
        p.centered(&b, 13.0 * dp, Rect::new(pill.x + pill.w - 44.0 * dp, row, 40.0 * dp, 48.0 * dp), ink::text());
        let track = Rect::new(pill.x + 48.0 * dp, row + 22.0 * dp, pill.w - 96.0 * dp, 4.0 * dp);
        // A spread counts as its last page, so that the end is reached.
        let mut f = (first - 1) as f32 / (n.max(2) - 1) as f32;
        if rtl {
            f = 1.0 - f;
        }
        p.round_rect(track, 2.0 * dp, ink::line());
        let filled = if rtl {
            Rect { x: track.x + track.w * f, w: track.w * (1.0 - f), ..track }
        } else {
            Rect { w: track.w * f, ..track }
        };
        if filled.w > 1.0 {
            p.round_rect(filled, 2.0 * dp, ink::primary());
        }
        p.circle(track.x + track.w * f, track.y + track.h / 2.0, 9.0 * dp, ink::primary());
        self.slider = Some(Rect::new(track.x - 8.0 * dp, row, track.w + 16.0 * dp, 48.0 * dp));

        // Settings as tonal buttons with an icon and a word.
        let mut buttons = vec![(Icon::ReaderMode, tr(mode.label()), Cmd::ReaderMode)];
        if let Some(spread) = spread {
            buttons.push((Icon::TwoPages, tr(spread.label()), Cmd::ReaderSpread));
        }
        // These two are known by their icons, as there is little room.
        buttons.push((Icon::Play, "", Cmd::Flow));
        buttons.push((Icon::Settings, "", Cmd::ReaderSettings));
        let size = 14.0 * dp;
        let widths: Vec<f32> = buttons.iter().map(|b| if b.1.is_empty() { 52.0 * dp } else { p.fonts.width(b.1, size) + 64.0 * dp }).collect();
        let mut x = (w - widths.iter().sum::<f32>() - 8.0 * dp * (widths.len() - 1) as f32) / 2.0;
        for ((icon, label, cmd), bw) in buttons.into_iter().zip(widths) {
            let r = Rect::new(x.max(8.0 * dp), row + 64.0 * dp, bw, 44.0 * dp);
            p.round_rect(r, 22.0 * dp, ink::bar());
            p.icon(icon, r.x + 26.0 * dp, r.y + 22.0 * dp, 20.0 * dp, ink::primary());
            p.text(label, size, r.x + 44.0 * dp, r.y + 27.0 * dp, ink::text());
            self.hits.push((r, cmd, None));
            x += bw + 8.0 * dp;
        }
        if self.sheet {
            self.draw_sheet(p, y);
        }
    }

    /// The reader's settings above its bottom bar, so that changes show at once.
    fn draw_sheet(&mut self, p: &mut Painter, bottom: f32) {
        let dp = self.dp;
        let rows = self.look_rows();
        let row = 52.0 * dp;
        let width = (self.w - 16.0 * dp).min(480.0 * dp);
        let height = rows.len() as f32 * row + 16.0 * dp;
        let top = (bottom - 8.0 * dp - height).max(self.top + 72.0 * dp);
        let card = Rect::new((self.w - width) / 2.0, top + self.lift(), width, bottom - 8.0 * dp - top);
        p.round_rect(Rect { y: card.y + 2.0 * dp, ..card }, 20.0 * dp, ink::shadow());
        p.round_rect(card, 20.0 * dp, ink::card());
        self.hits.push((card, Cmd::Nothing, None));
        let mut y = card.y + 8.0 * dp;
        for (icon, name, value, on, cmd) in rows {
            if y + row > card.y + card.h + 1.0 {
                break;
            }
            let r = Rect::new(card.x, y, card.w, row);
            p.icon(icon, r.x + 28.0 * dp, y + row / 2.0, 22.0 * dp, ink::dim());
            let size = 15.0 * dp;
            let name = p.fonts.fit(name, size, card.w * 0.55);
            p.text(&name, size, r.x + 56.0 * dp, y + row / 2.0 + 5.0 * dp, ink::text());
            let right = r.x + r.w - 16.0 * dp;
            match on {
                Some(on) => {
                    let on = self.knob(cmd, on);
                    switch(p, right, y + row / 2.0, on, dp);
                }
                None => {
                    let value = p.fonts.fit(&value, 14.0 * dp, card.w * 0.4);
                    let vw = p.fonts.width(&value, 14.0 * dp);
                    p.text(&value, 14.0 * dp, right - vw, y + row / 2.0 + 5.0 * dp, ink::primary());
                }
            }
            self.hits.push((r, cmd, None));
            y += row;
        }
    }
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(1, |d| d.as_secs())
}

fn chapters(n: usize) -> String {
    count(n, CHAPTERS)
}

fn ago(secs: u64) -> String {
    match secs {
        0..60 => tr("Just now").into(),
        60..3600 => fill("{} min ago", &[&(secs / 60)]),
        3600..86400 => fill("{} h ago", &[&(secs / 3600)]),
        _ => fill("{} d ago", &[&(secs / 86400)]),
    }
}

/// Heading for things done this long ago.
fn when(secs: u64) -> String {
    match secs / 86400 {
        0 => tr("Today").into(),
        1 => tr("Yesterday").into(),
        d @ 2..7 => fill("{} days ago", &[&d]),
        d @ 7..14 => fill("{} week ago", &[&(d / 7)]),
        d @ 14..30 => fill("{} weeks ago", &[&(d / 7)]),
        30..60 => tr("1 month ago").into(),
        d if d < 365 => fill("{} months ago", &[&(d / 30)]),
        _ => tr("Over a year ago").into(),
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_by_version() {
        let now = env!("CARGO_PKG_VERSION");
        let only = changes("");
        assert_eq!(only.len(), 1);
        assert_eq!(only[0].0, now);
        assert!(!only[0].1.is_empty());
        let since = changes("0.9.0");
        assert!(since.len() >= 2 && since[0].0 == now && since.iter().all(|(v, _)| v != "0.9.0"));
        assert!(changes("0").iter().any(|(v, _)| v == "0.1.0"));
        assert_eq!(plain_markdown("See [a list](https://x/y) and `code` [not"), "See a list and code [not");
    }

    #[test]
    fn lists_are_translated() {
        lang::choose(2);
        let sections = SECTIONS.iter().flat_map(|s| [s.2, s.3]);
        for text in sections.chain(THEMES).chain(FILTERS).chain(SORTS).chain(KEYS.iter().map(|k| k.1)) {
            assert_ne!(tr(text), text);
        }
        lang::choose(1);
    }
}
