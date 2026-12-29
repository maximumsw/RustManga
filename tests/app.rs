//! Runs the real app logic, without Android, on a generated library.

use rustmanga::app::{Action, App, Field, Key, Phase, Tab, Touch};
use rustmanga::backup::{self, Backup};
use rustmanga::bitmap::{rgb, Bitmap};
use rustmanga::library::{self, Root};
use rustmanga::loader::{Loader, Places};
use rustmanga::source::Site;
use rustmanga::store::Store;
use rustmanga::web::{Send, Web};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const W: f32 = 540.0;
const H: f32 = 1200.0;

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn jpeg(w: usize, h: usize, shade: u8) -> Vec<u8> {
    Bitmap { w, h, px: vec![rgb(shade, 90, 160); w * h] }.to_jpeg().unwrap()
}

fn cbz(path: &Path, pages: usize) {
    let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    z.start_file("ComicInfo.xml", o).unwrap();
    for i in 0..pages {
        z.start_file(format!("{}.jpg", i + 1), o).unwrap();
        z.write_all(&jpeg(300, 450, i as u8 * 10)).unwrap();
    }
    z.finish().unwrap();
}

fn fixture(tag: &str) -> Temp {
    let t = Temp(std::env::temp_dir().join(format!("rustmanga-{tag}-{}", std::process::id())));
    let _ = fs::remove_dir_all(&t.0);
    let base = t.0.join("MANGA");
    let dl = base.join("downloads/Source (EN)/Alpha");
    fs::create_dir_all(&dl).unwrap();
    for (n, pages) in [(10, 3), (2, 4), (1, 12)] {
        cbz(&dl.join(format!("Group_Chapter {n}_0a1b2c.cbz")), pages);
    }
    let ch = base.join("local/Бета/Розділ 1");
    fs::create_dir_all(&ch).unwrap();
    fs::write(ch.join("001.jpg"), jpeg(300, 2000, 40)).unwrap();
    fs::write(ch.join("002.jpg"), b"not an image").unwrap();
    fs::write(base.join("local/Бета/old.mobi"), b"x").unwrap();
    // Must be ignored: video folders, unfinished downloads, unrelated folders.
    fs::create_dir_all(base.join("downloads/Anime/Show/Episode 1")).unwrap();
    fs::write(base.join("downloads/Anime/Show/Episode 1/a.mkv"), b"x").unwrap();
    fs::create_dir_all(dl.join("Chapter 3_tmp")).unwrap();
    fs::write(dl.join("Chapter 3_tmp/001.jpg"), jpeg(10, 10, 0)).unwrap();
    fs::create_dir_all(t.0.join("Pictures/Trip/Day 1")).unwrap();
    t
}

/// Every file with its size and time, to prove nothing was changed.
/// Folders count only by being there: Windows updates their times late.
fn listing(dir: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).unwrap().flatten() {
        let m = e.metadata().unwrap();
        let time = if m.is_dir() { std::time::UNIX_EPOCH } else { m.modified().unwrap() };
        out.push((e.path(), if m.is_dir() { 0 } else { m.len() }, time));
        if m.is_dir() {
            out.extend(listing(&e.path()));
        }
    }
    out.sort();
    out
}

/// A small Zenko. Nothing in the tests uses the real internet.
#[derive(Clone, Default)]
struct FakeWeb {
    offline: Arc<AtomicBool>,
    /// Whether the third chapter is out.
    more: Arc<AtomicBool>,
    /// Whether a new version of the app is out.
    release: Arc<AtomicBool>,
}

impl Web for FakeWeb {
    fn fetch(&self, url: &str, _: Send, _: &str, _: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
        if self.offline.load(Ordering::Relaxed) {
            return Err("No internet connection".into());
        }
        let title = r#"{"id":7,"name":"Гамма","coverImg":"c","description":"Про що це","category":"MANGA"}"#;
        let chapter = |n: u32| format!(r#"{{"id":{n}0,"name":"1@#%&;№%#&**#!@{n}","publisher":{{"name":"Т"}}}}"#);
        // A second site has the same titles.
        let path = url.strip_prefix("https://api.zenko.online").or(url.strip_prefix("https://api.second.example")).unwrap_or(url);
        let reply = match path {
            "/titles/7" => title.to_string(),
            "/titles/7/chapters" if self.more.load(Ordering::Relaxed) => {
                format!("[{},{},{}]", chapter(1), chapter(2), chapter(3))
            }
            "/titles/7/chapters" => format!("[{},{}]", chapter(2), chapter(1)),
            p if p.starts_with("/titles?") => format!(r#"{{"data":[{title}],"meta":{{"hasNextPage":false}}}}"#),
            p if p.starts_with("/chapters/") => {
                r#"{"pages":[{"order":2,"content":"p2"},{"order":1,"content":"p1"},{"order":3,"content":"p3"}]}"#.into()
            }
            p if p.starts_with("https://storage.zenko.online/") => return Ok(jpeg(300, 450, 9)),
            // A list of sites, with one on the Madara theme.
            "https://example.org/sites.json" => {
                r#"{"sites":[{"name":"Тест","lang":"uk","url":"https://madara.example/","engine":"madara"},{"name":"Unknown","lang":"en","url":"https://x.example","engine":"other"}]}"#.into()
            }
            // The list that came with the app before.
            "https://lists.example/old.json" => {
                r#"{"sites":[{"name":"Старий","lang":"en","url":"https://old.example","engine":"madara"}]}"#.into()
            }
            // A Komga with one series.
            p if p.starts_with("http://nas:25600/api/v1/series?") => {
                r#"{"content":[{"id":"S1","name":"Ґамма","metadata":{"title":"Ґамма"}}],"last":true}"#.into()
            }
            "https://madara.example/wp-admin/admin-ajax.php" => {
                r#"<div class="page-item-detail"><div class="post-title"><a href="https://madara.example/manga/a/">Альфа</a></div><img data-src="https://madara.example/a-175x238.jpg"></div>"#.into()
            }
            rustmanga::update::RELEASES if self.release.load(Ordering::Relaxed) => {
                let asset = |n: &str| format!(r#"{{"name":"RustManga-99.0.0-{n}","browser_download_url":"https://dl.example/{n}"}}"#);
                format!(
                    r#"{{"tag_name":"v99.0.0","html_url":"https://github.com/maximumsw/RustManga/releases/tag/v99.0.0","body":"- Faster\n- Smaller","assets":[{},{},{}]}}"#,
                    asset("linux-x64.tar.gz"),
                    asset("windows-x64.zip"),
                    asset("android.apk")
                )
            }
            rustmanga::update::RELEASES => r#"{"tag_name":"v0.0.1","assets":[]}"#.into(),
            _ => return Err(format!("unexpected request: {url}")),
        };
        Ok(reply.into_bytes())
    }
}

/// Zenko, as a list of sites gives it; the app itself knows no site.
fn zenko() -> Site {
    let list = r#"{"sites":[{"name":"Zenko","lang":"uk","url":"https://zenko.online","engine":"zenko",
        "urls":{"api":"https://api.zenko.online","images":"https://storage.zenko.online"}}]}"#;
    Site::add(rustmanga::source::parse_list(list, "https://lists.example/sites.json").unwrap().remove(0))
}

/// A site like it, which has the same titles.
fn second() -> Site {
    let list = r#"{"sites":[{"name":"Second","lang":"en","url":"https://second.example","engine":"zenko",
        "urls":{"api":"https://api.second.example","images":"https://storage.zenko.online"}}]}"#;
    Site::add(rustmanga::source::parse_list(list, "https://lists.example/sites.json").unwrap().remove(0))
}

struct Driver {
    app: App,
    t: f64,
}

impl Driver {
    fn new(t: &Temp) -> Driver {
        Driver::online(t, FakeWeb::default())
    }

    fn online(t: &Temp, web: FakeWeb) -> Driver {
        let private = t.0.join("private");
        fs::create_dir_all(&private).unwrap();
        let zenko = zenko();
        let mut store = Store::load(Some(private.join("state.tsv")));
        store.install(zenko, true);
        let places = Places { pictures: Some(t.0.join("Pictures/RustManga")), ..Places::new(Some(&private), Some(t.0.join("own"))) };
        let loader = Loader::new(places, web, || ());
        let mut app = App::new(Some(Root::Storage(t.0.clone())), store, loader, true);
        app.set_view(W, H, 1.5, 36.0, 18.0);
        let mut d = Driver { app, t: 1.0 };
        d.settle();
        // The news shown once after the first start or an update.
        d.app.render();
        if d.app.targets().iter().any(|t| t.0 == "GotIt") {
            d.press("GotIt");
        }
        d
    }

    fn settle(&mut self) {
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            self.t += 0.016;
            self.app.receive();
            self.app.tick(self.t);
            self.app.render();
            if self.app.settled() && self.app.next_frame().is_none() {
                return;
            }
            assert!(Instant::now() < until, "did not settle");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn tap(&mut self, x: f32, y: f32) {
        self.app.touch(Touch::Down, 0, x, y, self.t);
        self.t += 0.05;
        self.app.touch(Touch::Up, 0, x, y, self.t);
        self.settle();
    }

    /// Taps whatever runs the command, named as `Debug` writes it.
    fn press(&mut self, cmd: &str) {
        self.press_like(|c| c == cmd);
    }

    /// Taps the topmost thing whose command passes `test`.
    fn press_like(&mut self, test: impl Fn(&str) -> bool) {
        self.app.render();
        let targets = self.app.targets();
        let (_, x, y) = targets.into_iter().rev().find(|t| test(&t.0)).expect("nothing on the screen does that");
        self.tap(x, y);
    }

    /// Height of the middle of chapter row `i` on a manga's page, from the top.
    fn chapter_row(&mut self, i: usize) -> f32 {
        self.app.render();
        let mut rows: Vec<f32> = self.app.targets().into_iter().filter(|t| t.0.starts_with("Read(")).map(|t| t.2).collect();
        rows.sort_by(f32::total_cmp);
        rows[i]
    }

    /// Opens chapter row `i`.
    fn read_row(&mut self, i: usize) {
        let y = self.chapter_row(i);
        self.tap(100.0, y);
    }

    /// Taps the download button of chapter row `i`.
    fn download_row(&mut self, i: usize) {
        let y = self.chapter_row(i);
        let targets = self.app.targets();
        let on_row = |t: &&(String, f32, f32)| (t.2 - y).abs() < 1.0 && !t.0.starts_with("Read(");
        let (_, x, y) = targets.iter().rev().find(on_row).expect("a download button");
        let (x, y) = (*x, *y);
        self.tap(x, y);
    }

    fn state(&mut self, t: &Temp) -> String {
        self.app.save();
        fs::read_to_string(t.0.join("private/state.tsv")).unwrap_or_default()
    }
}

#[test]
fn scan_follows_mihon_layout() {
    let t = fixture("scan");
    let s = library::scan(&Root::Storage(t.0.clone()));
    let titles: Vec<_> = s.manga.iter().map(|m| (m.title.as_str(), m.source.as_str())).collect();
    assert_eq!(titles, [("Alpha", "Source (EN)"), ("Бета", "Local")]);
    let names: Vec<_> = s.manga[0].chapters.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Group_Chapter 1", "Group_Chapter 2", "Group_Chapter 10"]);
    assert_eq!((s.skipped, s.bases.len()), (1, 1));
    assert_eq!(library::pages(&s.manga[0].chapters[0].path).unwrap().len(), 12);
}

#[test]
fn reading_session() {
    let t = fixture("session");
    let before = listing(&t.0.join("MANGA"));
    let mut d = Driver::new(&t);

    d.press("Open(0)");
    d.press("Resume(0)");
    assert!(d.app.is_reading());
    assert_eq!(d.app.actions, [Action::KeepScreenOn(true)]);

    // Right to left: the left side goes forward.
    for _ in 0..4 {
        d.tap(20.0, 600.0);
    }
    d.tap(520.0, 600.0);
    assert!(d.state(&t).contains("ch\t3\t12\t0\t"), "{}", d.state(&t));

    // To the end of chapter 1, its transition screen, then chapter 2.
    for _ in 0..9 {
        d.tap(20.0, 600.0);
    }
    assert!(d.state(&t).contains("ch\t11\t12\t1\t"), "{}", d.state(&t));
    d.tap(20.0, 600.0);
    assert!(d.state(&t).contains("\t4\t0\t"), "{}", d.state(&t));

    // Back through the screens, and out.
    assert!(d.app.back());
    assert!(!d.app.is_reading());
    assert!(d.app.back());
    d.settle();
    d.press("Tab(History)");
    assert_eq!(d.app.tab, Tab::History);
    assert!(d.app.back());
    assert!(!d.app.back());

    // Progress is still there after a restart.
    let mut d = Driver::new(&t);
    assert!(d.state(&t).contains("ch\t11\t12\t1\t"));
    assert_eq!(listing(&t.0.join("MANGA")), before, "the library must never be modified");
}

#[test]
fn desktop_folders_can_be_picked_at_any_level() {
    let t = fixture("folders");
    let count = |p: &str| library::scan(&Root::Folder(t.0.join(p))).manga.len();
    assert_eq!(count(""), 2, "the parent of a Mihon folder");
    assert_eq!(count("MANGA"), 2, "a Mihon folder");
    assert_eq!(count("MANGA/local"), 1, "a folder of titles");
    assert_eq!(count("MANGA/local/Бета"), 1, "one title");
    assert_eq!(count("Pictures"), 0);
    assert_eq!(count("missing"), 0);
}

#[test]
fn touchpad() {
    let t = fixture("touchpad");
    let mut d = Driver::new(&t);
    d.press("Open(0)");
    d.press("Resume(0)");
    // A swipe as macOS sends it: the fingers, then momentum.
    let swipe = |d: &mut Driver, x: f32, y: f32, steps: usize| {
        let mut send = |phase, k: f32| {
            d.t += 0.01;
            d.app.swipe(x * k, y * k, phase, 100.0, 100.0, d.t);
            d.app.tick(d.t);
        };
        send(Phase::Start, 0.0);
        (0..steps).for_each(|_| send(Phase::Move, 1.0));
        send(Phase::End, 0.0);
        send(Phase::Start, 1.0);
        (0..60).for_each(|i| send(Phase::Move, 1.0 - i as f32 / 60.0));
        send(Phase::End, 0.0);
        d.settle();
    };
    let at = |d: &mut Driver, page: &str| {
        let s = d.state(&t);
        assert!(s.contains(&format!("ch\t{page}\t12\t")), "not at {page}: {s}");
    };
    // Up or down, one page a swipe, whatever the momentum.
    swipe(&mut d, 0.0, -30.0, 10);
    at(&mut d, "1");
    swipe(&mut d, 0.0, -30.0, 10);
    at(&mut d, "2");
    swipe(&mut d, 0.0, 30.0, 10);
    at(&mut d, "1");
    // Sideways, the page follows: right to left, so to the right is on.
    swipe(&mut d, 40.0, 2.0, 8);
    at(&mut d, "2");
    swipe(&mut d, -40.0, 2.0, 8);
    at(&mut d, "1");
    // Too short a swipe lets the page back.
    swipe(&mut d, 1.0, 0.0, 12);
    at(&mut d, "1");
    // Pinching zooms; a swipe then moves the page and does not turn it.
    d.app.magnify(1.0, 100.0, 100.0);
    swipe(&mut d, 0.0, -30.0, 10);
    at(&mut d, "1");
    d.app.magnify(-0.9, 100.0, 100.0);
    d.app.magnify(-0.9, 100.0, 100.0);
    // The strip scrolls exactly as far as told, at once.
    d.app.key(Key::Mode);
    d.app.key(Key::Mode);
    d.settle();
    d.app.swipe(0.0, 0.0, Phase::Start, 100.0, 100.0, d.t);
    d.app.swipe(0.0, -300.0, Phase::Move, 100.0, 100.0, d.t + 0.01);
    assert!(d.app.next_frame().is_none(), "nothing left to catch up with");
}

#[test]
fn keyboard_and_wheel() {
    let t = fixture("keys");
    let mut d = Driver::new(&t);
    d.press("Open(0)");
    d.press("Resume(0)");
    assert!(d.app.is_reading());
    let press = |d: &mut Driver, k| {
        d.app.key(k);
        d.settle();
    };
    // Right to left: the left arrow goes forward, Space always does.
    press(&mut d, Key::Left);
    press(&mut d, Key::PageDown);
    press(&mut d, Key::Right);
    assert!(d.state(&t).contains("ch\t1\t12\t0\t"), "{}", d.state(&t));
    press(&mut d, Key::End);
    assert!(d.state(&t).contains("ch\t11\t12\t1\t"), "{}", d.state(&t));
    press(&mut d, Key::Home);
    // One notch is a page, and so are several small touchpad steps.
    d.app.wheel(-75.0, 100.0, 100.0, false, d.t);
    d.app.wheel(-75.0, 100.0, 100.0, false, d.t + 0.001); // doubled event
    d.settle();
    for _ in 0..8 {
        d.app.wheel(-10.0, 100.0, 100.0, false, d.t);
    }
    d.settle();
    assert!(d.state(&t).contains("ch\t2\t12\t1\t"), "{}", d.state(&t));
    // In a long strip, resizing keeps the place.
    press(&mut d, Key::Mode);
    press(&mut d, Key::Mode);
    press(&mut d, Key::PageDown);
    let before = d.state(&t);
    d.app.set_view(900.0, 700.0, 1.0, 0.0, 0.0);
    d.settle();
    d.app.set_view(W, H, 1.5, 36.0, 18.0);
    d.settle();
    assert_eq!(d.state(&t), before);
}

#[test]
fn rough_handling_does_not_panic() {
    let t = fixture("rough");
    write_backup(&t);
    let mut d = Driver::new(&t);
    let mut seed = 12345u64;
    let mut rnd = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for i in 0..3000 {
        let (x, y) = (rnd(W as u64) as f32, rnd(H as u64) as f32);
        let kind = match rnd(10) {
            0..=2 => Touch::Down,
            3..=6 => Touch::Move,
            7..=8 => Touch::Up,
            _ => Touch::Cancel,
        };
        d.t += rnd(120) as f64 / 1000.0;
        d.app.receive();
        d.app.tick(d.t);
        d.app.touch(kind, rnd(3) as i32, x, y, d.t);
        let keys = [
            Key::Left, Key::Right, Key::Up, Key::Down, Key::PageUp, Key::PageDown, Key::End, Key::Menu, Key::Mode,
            Key::Search, Key::Enter, Key::Erase, Key::Spread,
        ];
        match rnd(13) {
            0 => d.app.key(keys[rnd(13) as usize]),
            3 => d.app.text(["a", "Бе", " ", "\t漢"][rnd(4) as usize]),
            1 => d.app.wheel(rnd(400) as f32 - 200.0, x, y, rnd(2) == 0, d.t),
            2 => d.app.secondary(x, y),
            _ => {}
        }
        match i % 500 {
            100 => d.app.set_view(H, W, 1.5, 36.0, 18.0),
            300 => d.app.set_view(W, H, 1.5, 36.0, 18.0),
            400 => {
                d.app.back();
            }
            _ => {}
        }
        if i % 3 == 0 {
            d.app.render();
        }
    }
}

#[test]
fn two_pages_on_a_wide_window() {
    let t = fixture("wide");
    let mut d = Driver::new(&t);
    d.press("Open(0)");
    d.press("Resume(0)");
    d.app.set_view(1400.0, 900.0, 1.0, 0.0, 0.0);
    d.settle();
    let press = |d: &mut Driver, k| {
        d.app.key(k);
        d.settle();
    };
    // Left and right of the middle: which pages are there.
    let seen = |d: &mut Driver| {
        let frame = d.app.render();
        [frame[300 * 1400 + 600], frame[300 * 1400 + 800]]
    };
    let cover = seen(&mut d);
    assert_eq!(cover[0], cover[1], "the cover is alone in the middle");
    press(&mut d, Key::PageDown);
    let pair = seen(&mut d);
    assert_ne!(pair[0], pair[1]);
    press(&mut d, Key::PageDown);
    assert!(d.state(&t).contains("ch\t3\t12\t0\t"), "{}", d.state(&t));
    // Without the cover, pages 3 and 4 are still together, as 2 and 3.
    press(&mut d, Key::Spread);
    assert!(d.state(&t).contains("spread\tpairs\t"), "{}", d.state(&t));
    press(&mut d, Key::PageUp);
    assert!(d.state(&t).contains("ch\t0\t12\t0\t"), "{}", d.state(&t));
    // The last pair finishes the chapter, though its first page is not the last.
    press(&mut d, Key::End);
    assert!(d.state(&t).contains("ch\t10\t12\t1\t"), "{}", d.state(&t));
    // Turning the window upright goes on with single pages.
    d.app.set_view(W, H, 1.5, 36.0, 18.0);
    d.settle();
    press(&mut d, Key::PageUp);
    let (a, b) = { let f = d.app.render(); (f[600 * W as usize + 200], f[600 * W as usize + 340]) };
    assert_eq!(a, b);
}

// ---- Mihon backups: a tiny protobuf writer and a sample -----------------

fn varint(mut v: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while v > 0x7f {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
    out
}

fn num(id: u64, v: u64) -> Vec<u8> {
    [varint(id << 3), varint(v)].concat()
}

fn bytes(id: u64, b: &[u8]) -> Vec<u8> {
    [&varint(id << 3 | 2)[..], &varint(b.len() as u64), b].concat()
}

fn text(id: u64, s: &str) -> Vec<u8> {
    bytes(id, s.as_bytes())
}

fn chapter(url: &str, name: &str, read: u64, page: u64) -> Vec<u8> {
    let number = [&[9 << 3 | 5][..], &1f32.to_le_bytes()].concat();
    bytes(16, &[text(1, url), text(2, name), text(3, "Group"), num(4, read), num(6, page), number].concat())
}

fn write_backup(t: &Temp) -> PathBuf {
    let history = bytes(104, &[text(1, "/a/2"), num(2, 1_700_000_000_000)].concat());
    let alpha = [
        num(1, 42),
        text(2, "/a"),
        text(3, "Alpha"),
        num(103, 1),
        num(17, 1),
        chapter("/a/1", "Chapter 1", 1, 0),
        chapter("/a/2", "Chapter 2", 0, 2),
        chapter("/a/10", "Chapter 10", 0, 0),
        chapter("/a/11", "Chapter 11", 1, 0),
        history,
    ];
    // The same title from another source, with less progress.
    let other = [num(1, 7), text(2, "/x"), text(3, "Alpha"), chapter("/x/10", "Ch. 10", 1, 0)];
    let local = [text(2, "Бета"), text(3, "Beta (from details.json)"), num(1, 0), chapter("Бета/Розділ 1", "Розділ 1", 0, 1)];
    let data = [
        bytes(1, &alpha.concat()),
        bytes(1, &other.concat()),
        bytes(1, &local.concat()),
        bytes(2, &[text(1, "Default"), num(3, 1)].concat()),
        bytes(2, &[text(1, "Улюблене"), num(2, 1), num(3, 2)].concat()),
        bytes(101, &[text(1, "Source"), num(2, 42)].concat()),
        bytes(101, &[text(1, "Elsewhere"), num(2, 7)].concat()),
    ];
    let dir = t.0.join("MANGA/autobackup");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("app.mihon_2026-01-01_00-00.tachibk");
    let mut z = flate2::write::GzEncoder::new(fs::File::create(&path).unwrap(), Default::default());
    z.write_all(&data.concat()).unwrap();
    z.finish().unwrap();
    path
}

#[test]
fn mihon_progress_is_merged() {
    let t = fixture("merge");
    let backup = Backup::open(&write_backup(&t)).unwrap();
    let library = library::scan(&Root::Storage(t.0.clone())).manga;
    let mut store = Store::load(None);
    let key = |m: usize, c: usize| library::key(&library[m].chapters[c].path);
    // Read further here than in Mihon: that must survive.
    store.set_progress(&key(0, 1), rustmanga::store::Progress { page: 3, total: 4, read: false, time: 5 });
    let r = backup::import(&backup, &library, &mut store);
    assert_eq!((r.titles, r.read, r.started, r.categories, r.missing), (2, 1, 1, 1, 2));
    assert!(store.progress(&key(0, 0)).read);
    let second = store.progress(&key(0, 1));
    assert_eq!((second.page, second.total, second.read, second.time), (3, 4, false, 1_700_000_000));
    assert!(!store.progress(&key(0, 2)).read, "progress from another source's entry");
    assert_eq!(store.progress(&key(1, 0)).page, 1, "local titles go by their folder");
    assert_eq!(store.mode(&library::key(&library[0].path)), rustmanga::store::Mode::LeftToRight);
    assert_eq!(store.categories, ["Улюблене"]);
    assert!(store.in_category(&library::key(&library[0].path), "Улюблене"));
    let again = backup::import(&backup, &library, &mut store);
    assert_eq!((again.read, again.started, again.categories), (0, 0, 0));
}

#[test]
fn import_search_and_categories() {
    let t = fixture("stage");
    write_backup(&t);
    let before = listing(&t.0.join("MANGA"));
    let mut d = Driver::new(&t);
    let press = |d: &mut Driver, k| {
        d.app.key(k);
        d.settle();
    };

    // More, Import from Mihon, the only backup found.
    d.press("Tab(More)");
    d.press("Settings");
    d.press("Section(Backup)");
    d.press("Backups");
    d.press("Import(0)");
    let state = d.state(&t);
    assert!(state.contains("category\tУлюблене\n") && state.contains("in\tУлюблене\t"), "{state}");
    assert!(state.contains("ch\t2\t0\t0\t1700000000\t"), "{state}");
    // Back goes through the settings one by one.
    assert!(d.app.back() && d.app.back() && d.app.back());
    d.settle();

    // A new category, typed on the phone's keyboard: first key of row two.
    d.press("Categories");
    d.press("NewCategory");
    assert!(d.app.typing());
    d.press("Type('Q')");
    d.press("Type('q')");
    d.press("Enter");
    assert!(d.state(&t).contains("category\tQq\n"), "{}", d.state(&t));
    // "Delete" wants a second tap.
    d.press("DeleteCategory(1)");
    assert!(d.state(&t).contains("category\tQq\n"));
    d.press("DeleteCategory(1)");
    assert!(!d.state(&t).contains("Qq"), "{}", d.state(&t));
    assert!(d.app.back() && d.app.back());

    // Search ignores case, finds sources too, and opens the first hit.
    press(&mut d, Key::Search);
    d.app.text("бЕТ");
    d.settle();
    press(&mut d, Key::Enter); // closes the keyboard
    d.press("Open(1)");
    d.press("Resume(1)");
    assert!(d.app.is_reading());
    assert!(d.state(&t).contains("Розділ 1\n"));
    assert!(d.app.back() && d.app.back() && d.app.typing());
    assert!(d.app.back() && !d.app.typing());
    assert!(!d.app.back(), "nothing left to close");
    assert_eq!(listing(&t.0.join("MANGA")), before, "the library must never be modified");
}

#[test]
fn online_titles() {
    let t = fixture("online");
    let web = FakeWeb::default();
    // Downloaded by Mihon before: the name ends with the address's hash.
    let hash = zenko().hashes("/titles/7", "/titles/7/10").remove(0);
    let mihon = t.0.join("MANGA/downloads/Zenko (UK)/Гамма");
    fs::create_dir_all(&mihon).unwrap();
    cbz(&mihon.join(format!("Т_Том 1 Розділ 1_{hash}.cbz")), 2);
    let scan = || library::scan(&Root::Storage(t.0.clone())).manga;
    let mut title = rustmanga::source::Title::new(zenko(), "/titles/7", "Гамма", "");
    for (url, group) in [("/a", "Інші"), ("/b", "Т"), ("/c", "Т")] {
        let name = format!("Том 1 Розділ {}", if url == "/c" { 2 } else { 1 });
        title.chapters.push(rustmanga::source::Entry { url: url.into(), name, group: group.into(), found: 0 });
    }
    let joined = library::join(&scan(), &[title], None, &Default::default()).0;
    let gamma = joined.iter().find(|m| m.title == "Гамма").unwrap();
    let files: Vec<bool> = gamma.chapters.iter().map(|c| c.file.is_some()).collect();
    assert_eq!(files, [false, true, false], "an unknown hash leaves number and translators to go by");
    let before = listing(&t.0.join("MANGA"));

    // Left over from a download that the end of the app cut short.
    let own = t.0.join("own/downloads/Zenko (UK)/Гамма");
    fs::create_dir_all(&own).unwrap();
    fs::write(own.join("x.cbz.part"), b"x").unwrap();

    let mut d = Driver::online(&t, web.clone());
    d.press("Tab(Browse)");
    d.press("Site(Zenko)");
    assert!(d.app.typing(), "a site opens with its search field");
    d.press("Result(0)");
    let shelf = || fs::read_to_string(t.0.join("private/online.json")).unwrap_or_default();
    assert!(!shelf().contains("Гамма"), "looking is not adding");
    d.press_like(|c| c.starts_with("Keep("));
    assert!(shelf().contains("Гамма"));

    // Reading without a download.
    d.read_row(0);
    assert!(d.app.is_reading());
    d.app.key(Key::End);
    d.settle();
    assert!(d.app.back());
    assert!(d.state(&t).contains("ch\t2\t3\t1\t"), "{}", d.state(&t));

    // New chapters appear on refresh, and one is downloaded.
    web.more.store(true, Ordering::Relaxed);
    assert!(d.app.back() && d.app.back());
    d.settle();
    d.press("Tab(More)");
    d.press("Rescan");
    assert!(shelf().contains("Розділ 3"));
    d.press("Tab(Library)");
    d.app.key(Key::Search);
    d.app.text("гам");
    d.app.key(Key::Enter);
    d.settle();
    d.press_like(|c| c.starts_with("Open("));
    d.download_row(0);
    let hash = zenko().hashes("/titles/7", "/titles/7/30").remove(0);
    let file = own.join(format!("Т_Том 1 Розділ 3_{hash}.cbz"));
    assert_eq!(library::pages(&file).unwrap().len(), 3);
    assert_eq!(fs::read_dir(&own).unwrap().count(), 1, "nothing half-finished stays");

    // After a restart without a connection, files still open; the rest says why not.
    d.app.save();
    web.offline.store(true, Ordering::Relaxed);
    let mut d = Driver::online(&t, web.clone());
    d.app.key(Key::Search);
    d.app.text("гам");
    d.app.key(Key::Enter);
    d.settle();
    d.press_like(|c| c.starts_with("Open("));
    for (row, opens) in [(0, true), (1, false), (2, true)] {
        d.read_row(row);
        assert_eq!(d.app.is_reading(), opens, "row {row}");
        if opens {
            assert!(d.app.back());
            d.settle();
        }
    }

    // Deleting takes two taps, and only works for the app's own file.
    d.download_row(2);
    d.download_row(2);
    d.download_row(0);
    assert!(file.exists());
    d.download_row(0);
    assert!(!file.exists());

    // Out of the library, the old download is a title of its own again.
    d.press_like(|c| c.starts_with("Keep("));
    assert!(!shelf().contains("Гамма"));
    assert_eq!(listing(&t.0.join("MANGA")), before, "Mihon's folder must never be modified");
}

#[test]
fn moving_to_another_site() {
    let t = fixture("another-site");
    let mut d = Driver::new(&t);
    d.press("Tab(Browse)");
    d.press("Site(Zenko)");
    d.press("Latest(true)");
    d.press("Result(0)");
    d.press_like(|c| c.starts_with("Keep("));
    // The newest chapter is on top: the second gets a bookmark, the first is read.
    let y = d.chapter_row(0);
    d.app.secondary(100.0, y);
    d.press_like(|c| c.starts_with("Bookmark("));
    d.read_row(1);
    d.app.key(Key::End);
    d.settle();
    assert!(d.app.back());
    d.settle();
    let state = d.state(&t);
    assert!(state.contains("latest\t1") && state.contains("bm\tonline:zenko.online/titles/7/20"), "{state}");

    // Without another site there is nowhere to go, and back leads to the title.
    d.press_like(|c| c.starts_with("Move("));
    assert!(!d.app.targets().iter().any(|t| t.0.starts_with("Hunted(")));
    assert!(d.app.back());
    d.app.render();
    assert!(d.app.targets().iter().any(|t| t.0.starts_with("Move(")));

    // The next start knows the second site, and makes a backup by itself.
    d.app.save();
    let private = t.0.join("private/state.tsv");
    let mut state = fs::read_to_string(&private).unwrap();
    assert!(!t.0.join("own/backups").exists());
    second();
    state = state.replace("sites\tzenko.online", "sites\tsecond.example zenko.online");
    fs::write(&private, state).unwrap();
    let mut d = Driver::new(&t);
    let backups: Vec<_> = fs::read_dir(t.0.join("own/backups")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    assert!(backups.len() == 1 && backups[0].starts_with("RustManga_auto_"), "{backups:?}");
    d.app.key(Key::Search);
    d.app.text("гам");
    d.app.key(Key::Enter);
    d.settle();
    d.press_like(|c| c.starts_with("Open("));
    d.press_like(|c| c.starts_with("Move("));
    // Every site is asked; its name leads to all it has found.
    d.press("HuntSite(0)");
    d.press("Result(0)");
    assert!(d.app.back() && d.app.back());
    d.press("Hunted(0, 0)");
    d.press_like(|c| c.starts_with("MoveHere("));
    let shelf = fs::read_to_string(t.0.join("private/online.json")).unwrap();
    assert!(shelf.contains("second.example") && !shelf.contains("\"zenko.online"), "{shelf}");
    let state = d.state(&t);
    assert!(state.contains("bm\tonline:second.example/titles/7/20"), "{state}");
    let read = |l: &str| l.starts_with("ch\t") && l.split('\t').nth(3) == Some("1") && l.ends_with("online:second.example/titles/7/10");
    assert!(state.lines().any(read), "{state}");
    // The page of the new one is open, over the library.
    d.read_row(1);
    assert!(d.app.is_reading());
}

#[test]
fn reading_by_itself_and_without_traces() {
    let t = fixture("incognito");
    let mut d = Driver::new(&t);
    d.press("Tab(More)");
    d.press("Incognito");
    d.press("Tab(Browse)");
    d.press("Site(Zenko)");
    d.press("Result(0)");
    d.read_row(1);
    d.app.key(Key::End);
    d.settle();
    assert!(d.app.back());
    let state = d.state(&t);
    let traces = |s: &str| s.lines().any(|l| ["ch\t", "day\t", "spent\t"].iter().any(|k| l.starts_with(k)));
    assert!(state.contains("incognito\t1") && !traces(&state), "{state}");

    assert!(d.app.back() && d.app.back());
    d.press("Tab(More)");
    d.press("Incognito");
    d.press("Tab(Browse)");
    d.press("Site(Zenko)");
    d.press("Result(0)");
    d.read_row(1);
    d.app.key(Key::Menu);
    d.press("ReaderSettings");
    for _ in 0..5 {
        d.press("Pace");
    }
    // Goes through all pages and stops at the end.
    let before = d.t;
    d.press("Flow");
    assert!((8.0..12.0).contains(&(d.t - before)), "{}", d.t - before);
    let state = d.state(&t);
    assert!(state.contains("ch\t2\t3\t1\t"), "{state}");
    // The time counts, though nobody touched anything.
    assert!(state.lines().any(|l| l.starts_with("spent\t")), "{state}");
}

#[test]
fn backups_bring_online_titles() {
    let t = fixture("online-import");
    // The backup names the site, which must be known from a list.
    zenko();
    let chapter = |url: &str, name: &str, read: u64, order: u64| {
        [text(1, url), text(2, name), num(4, read), num(10, order)].concat()
    };
    let title = [
        num(1, 42),
        text(2, "/titles/7"),
        text(3, "Гамма"),
        bytes(16, &chapter("/titles/7/20", "Том 1 Розділ 2", 0, 0)),
        bytes(16, &chapter("/titles/7/10", "Том 1 Розділ 1", 1, 1)),
    ]
    .concat();
    let visited = [num(1, 42), text(2, "/titles/8"), text(3, "Visited"), num(100, 0)].concat();
    let other = [num(1, 43), text(2, "/x"), text(3, "Other")].concat();
    let source = |id: u64, name: &str| [text(1, name), num(2, id)].concat();
    let data = [
        bytes(1, &title),
        bytes(1, &visited),
        bytes(1, &other),
        bytes(101, &source(42, "Zenko")),
        bytes(101, &source(43, "Unknown Site")),
    ]
    .concat();
    let path = t.0.join("b.tachibk");
    fs::write(&path, data).unwrap();

    let (titles, others) = { let b = Backup::open(&path).unwrap(); let (t, o) = b.online(); (t, o.len()) };
    assert_eq!((titles.len(), others), (1, 1));
    assert_eq!(titles[0].chapters[0].name, "Том 1 Розділ 1", "oldest first");

    let web = FakeWeb::default();
    web.offline.store(true, Ordering::Relaxed);
    let mut d = Driver::online(&t, web);
    d.app.import_backup(&path);
    d.settle();
    let state = d.state(&t);
    assert!(state.contains("\t1\t") && state.contains("online:zenko.online/titles/7/10"), "{state}");
    assert!(!state.contains("titles/7/20"), "{state}");
}

/// The library, progress and settings that the backup tests save.
fn lived_in(t: &Temp) -> Driver {
    let zenko = zenko();
    let mut d = Driver::online(t, FakeWeb::default());
    d.app.import_backup(&write_backup(t));
    d.settle();
    d.app.back();
    let web = t.0.join("web.tachibk");
    let one = |url: &str, name: &str, read: u64, order: u64| bytes(16, &[text(1, url), text(2, name), num(4, read), num(10, order)].concat());
    let title = [
        num(1, zenko.mihon_id()),
        text(2, "/titles/7"),
        text(3, "Гамма"),
        num(17, 1),
        one("/titles/7/20", "Том 1 Розділ 2", 0, 0),
        one("/titles/7/10", "Том 1 Розділ 1", 1, 1),
        // Two hours of reading, as Mihon counts them.
        bytes(104, &[text(1, "/titles/7/10"), num(2, 1_700_000_000_000), num(3, 7_200_000)].concat()),
    ];
    let data = [bytes(1, &title.concat()), bytes(2, &[text(1, "Улюблене"), num(2, 1)].concat()), bytes(101, &[text(1, "Zenko"), num(2, zenko.mihon_id())].concat())];
    fs::write(&web, data.concat()).unwrap();
    d.app.import_backup(&web);
    d.settle();
    fs::remove_file(web).unwrap();
    d.app.back();
    d
}

fn progress_lines(state: &str) -> Vec<String> {
    let kept = |l: &&str| ["ch\t", "in\t", "bm\t", "category\t", "mode\t", "spent\t", "day\t"].iter().any(|k| l.starts_with(k));
    let mut lines: Vec<String> = state.lines().filter(kept).map(str::to_string).collect();
    lines.sort();
    lines
}

#[test]
fn own_backup_restores_everything() {
    let t = fixture("own-backup");
    let mut d = lived_in(&t);
    let before = listing(&t.0.join("MANGA"));
    d.press("Tab(More)");
    d.press("Settings");
    d.press("Section(Backup)");
    d.press("CreateBackup");
    d.press("Export(Own)");
    let made: Vec<PathBuf> = fs::read_dir(t.0.join("own/backups")).unwrap().map(|f| f.unwrap().path()).collect();
    assert_eq!(made.len(), 1, "{made:?}");
    assert_eq!(made[0].extension().unwrap(), "rsmanga");
    assert_eq!(listing(&t.0.join("MANGA")), before, "the manga folder is left alone");
    let old = d.state(&t);
    assert!(progress_lines(&old).len() > 4, "{old}");
    drop(d);

    // A new start with nothing stored.
    fs::remove_dir_all(t.0.join("private")).unwrap();
    let mut d = Driver::new(&t);
    assert!(!d.state(&t).contains("titles/7"));
    d.press("Tab(More)");
    d.press("Settings");
    d.press("Section(Backup)");
    d.press("Backups");
    d.press("Import(0)");
    let new = d.state(&t);
    assert_eq!(progress_lines(&new), progress_lines(&old));
    assert!(fs::read_to_string(t.0.join("private/online.json")).unwrap().contains("Гамма"));
    // Once more changes nothing.
    d.app.import_backup(&made[0]);
    d.settle();
    assert_eq!(progress_lines(&d.state(&t)), progress_lines(&old));

    // Cut short, or from a later version: refused, and nothing changes.
    let whole = fs::read(&made[0]).unwrap();
    let bad = t.0.join("bad.rsmanga");
    for data in [&whole[..whole.len() / 2], &b"{\"rustmanga\":999,\"state\":\"\"}"[..], b"{\"rustmanga\":1}", b"", b"{}"] {
        fs::write(&bad, data).unwrap();
        assert!(backup::open(&bad).is_err());
        d.app.import_backup(&bad);
        d.settle();
        assert_eq!(progress_lines(&d.state(&t)), progress_lines(&old));
    }
}

#[test]
fn backup_for_mihon_reads_back() {
    let t = fixture("mihon-backup");
    let mut d = lived_in(&t);
    d.press("Tab(More)");
    d.press("Settings");
    d.press("Section(Backup)");
    d.press("CreateBackup");
    d.press("Export(Mihon)");
    let old = d.state(&t);
    let made = fs::read_dir(t.0.join("own/backups")).unwrap().next().unwrap().unwrap().path();
    assert_eq!(made.extension().unwrap(), "tachibk");
    let b = Backup::open(&made).unwrap();
    let (titles, others) = b.online();
    assert_eq!((titles.len(), others.len()), (1, 0));
    assert_eq!(titles[0].name, "Гамма");
    assert_eq!(titles[0].chapters[0].name, "Том 1 Розділ 1", "oldest first");
    drop(d);

    fs::remove_dir_all(t.0.join("private")).unwrap();
    let mut d = Driver::new(&t);
    d.app.import_backup(&made);
    d.settle();
    let new = d.state(&t);
    let online = |s: &str| progress_lines(s).into_iter().filter(|l| l.contains("online:")).collect::<Vec<_>>();
    assert!(online(&old).iter().any(|l| l.starts_with("spent\t0\t7200\t")), "{old}");
    assert_eq!(online(&new), online(&old));
    assert!(new.contains("category\tУлюблене"));
}

#[test]
fn updates_and_the_download_queue() {
    let t = fixture("updates");
    let web = FakeWeb::default();
    let mut d = Driver::online(&t, web.clone());
    let count = |d: &mut Driver, prefix: &str| {
        d.app.render();
        d.app.targets().iter().filter(|t| t.0.starts_with(prefix)).count()
    };
    d.press("Tab(Browse)");
    d.press("Site(Zenko)");
    d.press("Result(0)");
    d.press_like(|c| c.starts_with("Keep("));
    assert!(d.app.back() && d.app.back() && d.app.back());
    d.settle();
    d.press("Tab(Updates)");
    assert_eq!(count(&mut d, "Read("), 0, "what came with the title is not news");

    // New chapters are downloaded as they are found, if the user wants.
    d.press("Tab(More)");
    d.press("Settings");
    d.press("Section(Downloads)");
    d.press("FetchNew");
    assert!(d.app.back() && d.app.back());
    web.more.store(true, Ordering::Relaxed);
    d.press("Tab(Updates)");
    d.press("Rescan");
    assert_eq!(count(&mut d, "Read("), 1);
    let own = t.0.join("own/downloads/Zenko (UK)/Гамма");
    let hash = |c: &str| zenko().hashes("/titles/7", c).remove(0);
    assert!(own.join(format!("Т_Том 1 Розділ 3_{}.cbz", hash("/titles/7/30"))).is_file());

    // A paused queue waits through a restart, and goes on when asked.
    d.app.save();
    let name = format!("Т_Том 1 Розділ 2_{}", hash("/titles/7/20"));
    let line = format!("paused\t1\ndl\tzenko.online\t/titles/7/20\tГамма\t{name}\tonline:zenko.online/titles/7/20\n");
    fs::OpenOptions::new().append(true).open(t.0.join("private/state.tsv")).unwrap().write_all(line.as_bytes()).unwrap();
    let mut d = Driver::online(&t, web.clone());
    d.press("Tab(More)");
    d.press("Downloads");
    assert_eq!(count(&mut d, "Unqueue("), 1);
    assert!(!own.join(format!("{name}.cbz")).exists());
    d.press("PauseDownloads");
    assert!(own.join(format!("{name}.cbz")).is_file());
    assert_eq!(count(&mut d, "Unqueue("), 0);
    assert!(!d.state(&t).contains("\ndl\t"), "{}", d.state(&t));
}

#[test]
fn chapter_menus_and_downloads() {
    let t = fixture("chapters");
    let web = FakeWeb::default();
    web.more.store(true, Ordering::Relaxed);
    let mut d = Driver::online(&t, web.clone());
    let own = t.0.join("own/downloads/Zenko (UK)/Гамма");
    let file = |n: u32| own.join(format!("Т_Том 1 Розділ {n}_{}.cbz", zenko().hashes("/titles/7", &format!("/titles/7/{n}0")).remove(0)));
    let rows = |d: &mut Driver| {
        d.app.render();
        d.app.targets().iter().filter(|t| t.0.starts_with("Read(")).count()
    };
    d.press("Tab(Browse)");
    d.press("Site(Zenko)");
    d.press("Result(0)");
    d.press_like(|c| c.starts_with("Keep("));
    assert_eq!(rows(&mut d), 3);

    // Mihon's download menu.
    d.press_like(|c| c.starts_with("DownloadMenu("));
    d.press_like(|c| c.starts_with("DownloadNext(") && c.ends_with(", 1)"));
    d.settle();
    assert!(file(1).is_file() && !file(2).exists());

    // Only downloaded chapters, then all again; the oldest can come first.
    d.press("ChapterView");
    d.press("ChapterFilter(2)");
    assert!(d.app.back(), "the menu closes first");
    assert_eq!(rows(&mut d), 1);
    d.press("ChapterView");
    d.press("ChapterFilter(2)");
    d.press("ChapterFilter(8)");
    d.press("ClosePopup");
    assert_eq!(rows(&mut d), 3);
    let top = d.chapter_row(0);
    assert!(d.app.targets().iter().any(|t| t.0.starts_with("Read(") && t.0.ends_with(", 0)") && t.2 == top), "oldest first");
    d.press("ChapterView");
    d.press("ChapterFilter(8)");
    d.press("ClosePopup");

    // Delete the last read chapter, and download two ahead.
    assert!(d.app.back() && d.app.back() && d.app.back());
    d.press("Tab(More)");
    d.press("Settings");
    d.press("Section(Downloads)");
    d.press("DeleteAfter");
    d.press("Ahead");
    let state = d.state(&t);
    assert!(state.contains("delafter\t1\n") && state.contains("ahead\t2\n"), "{state}");
    assert!(d.app.back() && d.app.back());
    d.press("Tab(Library)");
    d.press_like(|c| c.starts_with("Open("));
    d.read_row(2);
    assert!(d.app.is_reading());
    d.settle();
    assert!(file(2).is_file() && file(3).is_file(), "downloaded ahead");
    d.app.key(Key::End);
    d.settle();
    assert!(file(1).is_file(), "not while it is open");
    assert!(d.app.back());
    d.settle();
    assert!(!file(1).exists(), "deleted after reading");

    // The chapter menu: a bookmark keeps a chapter from being deleted.
    let y = d.chapter_row(1);
    d.app.secondary(100.0, y);
    d.press_like(|c| c.starts_with("Bookmark("));
    assert!(d.state(&t).contains("\nbm\t"));
    d.read_row(1);
    d.app.key(Key::End);
    d.settle();
    assert!(d.app.back());
    d.settle();
    assert!(file(2).is_file(), "bookmarked");

    // Mark the ones before as read, and show the unread ones only.
    let y = d.chapter_row(0);
    d.app.secondary(100.0, y);
    d.press_like(|c| c.starts_with("ToggleRead("));
    d.app.secondary(100.0, y);
    d.press_like(|c| c.starts_with("ReadBefore("));
    d.press("ChapterView");
    d.press("ChapterFilter(1)");
    d.press("ClosePopup");
    assert_eq!(rows(&mut d), 0);
}

#[test]
fn sites_can_be_added() {
    let t = fixture("sites");
    let mut d = Driver::new(&t);
    d.press("Tab(Browse)");
    d.app.render();
    let shown = |d: &mut Driver| {
        d.app.render();
        d.app.targets().into_iter().filter_map(|t| t.0.strip_prefix("Site(").map(|s| s.trim_end_matches(')').to_string())).collect::<Vec<_>>()
    };
    assert_eq!(shown(&mut d), ["Zenko"], "the tests add only this one");
    assert!(!Store::load(Some(t.0.join("new/state.tsv"))).installed(zenko()), "a new start shows no sites");

    // A list of the user's own, typed without "https://".
    d.press("Extensions");
    d.press("AddRepo");
    // The paste button and a long press both ask for the clipboard.
    d.press("Paste");
    assert!(d.app.actions.iter().any(|a| matches!(a, Action::Paste)));
    d.app.actions.clear();
    d.app.render();
    let (_, x, y) = d.app.targets().into_iter().find(|t| t.0 == "Focus").unwrap();
    d.app.secondary(x, y);
    d.press("Paste");
    assert!(d.app.actions.iter().any(|a| matches!(a, Action::Paste)));
    d.app.text("example.org/sites.json");
    d.press("Enter");
    d.settle();
    assert!(d.state(&t).contains("repo\thttps://example.org/sites.json\n"));
    d.press("Install(Тест)");
    assert!(d.app.back());
    d.settle();
    d.press("Site(Тест)");
    d.settle();
    d.app.render();
    assert!(d.app.targets().iter().any(|t| t.0 == "Result(0)"), "the Madara site was asked");

    // All of it is still there after a restart.
    let kept = fs::read_to_string(t.0.join("private/sites.json")).unwrap();
    assert!(kept.contains("madara.example"));
    let mut d = Driver::new(&t);
    d.press("Tab(Browse)");
    assert_eq!(shown(&mut d), ["Zenko", "Тест"]);

    // Taking the list away takes its sites with it.
    d.press("Extensions");
    d.app.key(Key::End);
    d.press("RemoveRepo(0)");
    assert!(d.app.back());
    d.settle();
    assert!(!shown(&mut d).contains(&"Тест".to_string()));
}

#[test]
fn titles_wait_for_their_list() {
    let t = fixture("oldlist");
    let private = t.0.join("private");
    fs::create_dir_all(&private).unwrap();
    // Left by a version whose list of sites came with the app, which is now
    // to be added by hand.
    fs::write(private.join("state.tsv"), "sites\tzenko.online old.example\n").unwrap();
    let title = r#"[{"site":"old.example","url":"/manga/a/","name":"Альфа","cover":"","about":"","checked":1,"chapters":[["/manga/a/1/","Chapter 1",""]]}]"#;
    fs::write(private.join("online.json"), title).unwrap();
    let mut d = Driver::new(&t);
    d.settle();
    let count = |d: &mut Driver| {
        d.app.render();
        d.app.targets().iter().filter(|t| t.0.starts_with("Open(")).count()
    };
    assert_eq!(count(&mut d), 2, "only the local titles");
    d.app.save();
    assert!(fs::read_to_string(private.join("online.json")).unwrap().contains("Альфа"), "kept for later");
    d.press("Tab(Browse)");
    d.press("Extensions");
    d.press("AddRepo");
    d.app.text("lists.example/old.json");
    d.press("Enter");
    d.settle();
    assert!(d.app.back());
    d.settle();
    d.press("Tab(Library)");
    d.app.render();
    assert_eq!(d.app.targets().iter().filter(|t| t.0.starts_with("Open(")).count(), 3, "the title is in the library");
    d.press("Tab(Browse)");
    d.app.render();
    assert!(d.app.targets().iter().any(|t| t.0 == "Site(Старий)"), "and its site is in Browse");
}

#[test]
fn news_once_after_an_update() {
    let t = fixture("news");
    let private = t.0.join("private");
    fs::create_dir_all(&private).unwrap();
    let news = |d: &mut Driver| {
        d.app.render();
        d.app.targets().iter().any(|t| t.0 == "GotIt")
    };
    let start = |t: &Temp| {
        let store = Store::load(Some(t.0.join("private/state.tsv")));
        let loader = Loader::new(Places::new(Some(&t.0.join("private")), None), FakeWeb::default(), || ());
        let mut app = App::new(Some(Root::Storage(t.0.clone())), store, loader, true);
        app.set_view(W, H, 1.5, 36.0, 18.0);
        Driver { app, t: 1.0 }
    };
    // The first start welcomes.
    let mut d = start(&t);
    assert!(news(&mut d));
    d.press("GotIt");
    assert!(!news(&mut d));
    d.app.save();
    assert!(!news(&mut start(&t)), "only once");
    // An update from a version before this one.
    let state = fs::read_to_string(private.join("state.tsv")).unwrap();
    let older = state.lines().filter(|l| !l.starts_with("version\t")).map(|l| format!("{l}\n")).collect::<String>() + "version\t0.10.0\n";
    fs::write(private.join("state.tsv"), older).unwrap();
    let mut d = start(&t);
    assert!(news(&mut d));
    assert!(d.app.back(), "back closes it too");
    assert!(!news(&mut d));
    // All the changes, from More.
    d.press("Tab(More)");
    d.press("Section(About)");
    d.press("Changes");
    d.app.render();
    assert!(d.app.targets().iter().any(|t| t.0 == "Back"));
}

#[test]
fn reader_settings() {
    let t = fixture("look");
    let mut d = Driver::new(&t);
    d.press("Open(0)");
    d.press("Resume(0)");
    d.app.key(Key::Menu);
    d.press("ReaderSettings");
    d.app.render();
    let names: Vec<String> = d.app.targets().into_iter().map(|t| t.0).collect();
    for name in ["Crop", "Background", "Gap", "StripWidth", "Counter", "Taps", "Dim", "Awake"] {
        assert!(names.iter().any(|n| n == name), "{name} is missing");
    }
    d.press("Crop");
    d.press("Taps");
    d.press("Dim");
    // Back closes the settings first, then the reader.
    assert!(d.app.back());
    assert!(d.app.is_reading());
    d.app.key(Key::Menu);
    d.settle();
    // Right to left, the other way round: the right side goes forward.
    d.tap(520.0, 600.0);
    assert!(d.state(&t).contains("ch\t1\t12\t0\t"), "{}", d.state(&t));
    assert!(d.state(&t).contains("look\t1 0 0 10 1 1 1 2 0 4\n"), "{}", d.state(&t));
    // Taps that only show the menu.
    d.app.key(Key::Menu);
    d.press("ReaderSettings");
    d.press("Taps");
    d.app.key(Key::Menu);
    d.settle();
    d.tap(520.0, 600.0);
    assert!(d.state(&t).contains("ch\t1\t12\t0\t"), "{}", d.state(&t));
    d.app.render();
    assert!(d.app.targets().iter().any(|t| t.0 == "ReaderSettings"), "the menu is shown");
    assert!(d.app.back());
    d.settle();

    // The same settings in More, kept after a restart.
    let mut d = Driver::new(&t);
    d.press("Tab(More)");
    d.press("Settings");
    d.press("Section(Reader)");
    d.press("Background");
    assert!(d.state(&t).contains("look\t1 1 0 10 1 1 2 2 0 4\n"), "{}", d.state(&t));
}

#[test]
fn app_updates() {
    let t = fixture("update");
    let web = FakeWeb::default();
    web.release.store(true, Ordering::Relaxed);
    let mut d = Driver::online(&t, web.clone());
    let offered = |d: &mut Driver| {
        d.app.render();
        d.app.targets().iter().any(|t| t.0 == "ReleasePage")
    };
    // Looked for by itself at the start, and offered in a window.
    let until = Instant::now() + Duration::from_secs(20);
    while !offered(&mut d) {
        d.settle();
        assert!(Instant::now() < until, "no update offered");
        std::thread::sleep(Duration::from_millis(5));
    }
    d.press("ReleasePage");
    assert!(d.app.actions.contains(&Action::Open("https://github.com/maximumsw/RustManga/releases/tag/v99.0.0".into())));
    d.app.actions.clear();
    d.press("CloseUpdate");
    assert!(!offered(&mut d));
    // The news of the first start may wait under the window.
    if d.app.targets().iter().any(|t| t.0 == "GotIt") {
        d.press("GotIt");
    }
    // Offered again from More; Back closes it.
    d.press("Tab(More)");
    d.press("Updates");
    assert!(offered(&mut d));
    assert!(d.app.back());
    assert!(!offered(&mut d));
    // Coming back soon after does not ask GitHub again.
    d.app.came_back();
    d.settle();
    assert!(!offered(&mut d));
    // The look at each start can be turned off.
    d.press("Settings");
    d.press("Section(General)");
    d.press("AutoUpdate");
    d.app.save();
    let state = fs::read_to_string(t.0.join("private/state.tsv")).unwrap();
    assert!(state.contains("autoupdate\t0\n") && !state.contains("updatechecked\t0\n"), "{state}");
    let mut d = Driver::online(&t, web);
    d.settle();
    assert!(!offered(&mut d));
}

#[test]
fn library_sheet() {
    let t = fixture("shelving");
    let mut d = Driver::new(&t);
    // Titles in the library, in the order shown.
    let shown = |d: &mut Driver| -> Vec<String> {
        d.app.render();
        let mut v: Vec<(i64, i64, String)> =
            d.app.targets().into_iter().filter(|t| t.0.starts_with("Open(")).map(|t| (t.2 as i64, t.1 as i64, t.0)).collect();
        v.sort();
        v.into_iter().map(|t| t.2).collect()
    };
    let all = shown(&mut d);
    assert_eq!(all.len(), 2);
    d.press("Sort");
    d.press("LibrarySheet(Some(1))");
    // The same order again turns it round.
    d.press("LibrarySort(0)");
    let mut reversed = all.clone();
    reversed.reverse();
    assert_eq!(shown(&mut d), reversed);
    d.press("LibrarySort(0)");
    assert_eq!(shown(&mut d), all);
    // Only titles from sites, all but those, then any again.
    d.press("LibrarySheet(Some(0))");
    d.press("LibraryFilter(4)");
    assert!(shown(&mut d).is_empty());
    d.press("LibraryFilter(4)");
    assert_eq!(shown(&mut d).len(), 2);
    d.press("LibraryFilter(4)");
    d.press("LibraryFilter(2)");
    assert!(shown(&mut d).is_empty(), "nothing was started");
    // A list, then back to the grid; the sheet closes with Back.
    d.press("LibrarySheet(Some(2))");
    d.press("LibraryDisplay(2)");
    assert_eq!(shown(&mut d).len(), 0);
    d.press("LibraryBadge(4)");
    assert!(d.app.back());
    d.app.render();
    assert!(!d.app.targets().iter().any(|t| t.0.starts_with("LibrarySheet(Some")));
    d.app.save();
    let state = fs::read_to_string(t.0.join("private/state.tsv")).unwrap();
    assert!(state.contains("shelving\t16 0 0 2 0 55\n"), "{state}");
}

#[test]
fn settings_and_themes() {
    let t = fixture("themes");
    let mut d = Driver::new(&t);
    let corner = |d: &mut Driver| d.app.render()[0];
    let dark = corner(&mut d);
    // A new start follows the system.
    d.app.set_system(true, "en-GB");
    let light = corner(&mut d);
    assert_ne!(dark, light);
    d.press("Tab(More)");
    d.press("Settings");
    for section in ["General", "Appearance", "Library", "Reader", "Downloads", "Sites", "Backup", "About"] {
        d.press(&format!("Section({section})"));
        d.app.render();
        assert!(d.app.back(), "{section}");
        d.settle();
    }
    d.press("Section(Appearance)");
    d.press("Themes");
    d.press("Theme(3)");
    assert_eq!(corner(&mut d), 0xff00_0000);
    d.press("Themes");
    d.press("Theme(2)");
    assert_eq!(corner(&mut d), dark);
    assert!(d.state(&t).contains("theme\t2\n"), "{}", d.state(&t));
    let mut d = Driver::new(&t);
    d.app.set_system(true, "en-GB");
    assert_eq!(corner(&mut d), dark, "kept after a restart");
}

#[test]
fn ukrainian_and_animations() {
    let t = fixture("moving");
    let mut d = Driver::new(&t);
    d.press("Tab(More)");
    d.press("Settings");
    d.press("Section(General)");
    let english = d.app.render().to_vec();
    d.press("Languages");
    d.press("Language(2)");
    assert!(d.app.render() != english.as_slice(), "in Ukrainian now");
    assert!(d.state(&t).contains("language\t2\n"), "{}", d.state(&t));

    // A screen comes over several frames, and ends as it is without them.
    let steps = |d: &mut Driver| {
        d.app.back();
        let mut frames = vec![d.app.render().to_vec()];
        while d.app.next_frame().is_some() && frames.len() < 100 {
            d.t += 0.016;
            d.app.tick(d.t);
            frames.push(d.app.render().to_vec());
        }
        frames
    };
    let moving = steps(&mut d);
    assert!((8..40).contains(&moving.len()), "{} frames", moving.len());
    assert!(moving[0] != moving[4] && moving[4] != *moving.last().unwrap());
    d.press("Section(Appearance)");
    d.press("Motion");
    let still = steps(&mut d);
    assert_eq!(still.len(), 1);
    assert!(still[0] == *moving.last().unwrap(), "the same settings page");
}

/// Every site that Browse or the page of sites shows.
fn listed(d: &mut Driver, cmd: &str) -> Vec<String> {
    d.app.render();
    let names = d.app.targets().into_iter().filter_map(|t| t.0.strip_prefix(cmd).map(|s| s.trim_matches(['(', ')']).to_string()));
    let mut names: Vec<String> = names.collect();
    names.dedup();
    names
}

#[test]
fn sites_are_searched_and_filtered() {
    let t = fixture("findsite");
    let mut d = Driver::new(&t);
    d.press("Tab(Browse)");
    d.press("Extensions");
    d.press("AddRepo");
    d.app.text("example.org/sites.json");
    d.press("Enter");
    d.settle();
    // The page of sites has only those of the user's lists.
    let shown = |d: &mut Driver| listed(d, "Install");
    assert_eq!(shown(&mut d), ["Тест"]);
    d.press("Install(Тест)");

    // By name, in any case, and by address.
    d.press("FindSite");
    d.app.text("тЕС");
    assert_eq!(shown(&mut d), ["Тест"]);
    d.press("ClearFind");
    d.app.text("madara.ex");
    assert_eq!(shown(&mut d), ["Тест"]);
    d.app.text("nothing");
    assert!(shown(&mut d).is_empty());
    // Back only ends the search.
    assert!(d.app.back());
    d.settle();
    assert_eq!(shown(&mut d), ["Тест"]);
    assert!(d.app.back());
    d.settle();

    // The marks stay open for more than one language, and are kept.
    let both = listed(&mut d, "Site(");
    assert!(both.contains(&"Zenko".to_string()) && both.contains(&"Тест".to_string()), "{both:?}");
    d.press("SiteLanguages");
    d.press("SiteLanguage(Some(\"Ukrainian\"))");
    assert!(d.state(&t).contains("sitelang\tUkrainian\n"));
    d.press("SiteLanguage(Some(\"Ukrainian\"))");
    assert!(!d.state(&t).contains("sitelang"), "taken away again");
    d.press("SiteLanguage(None)");
    d.press("ClosePopup");
    assert_eq!(listed(&mut d, "Site("), both);

    // Browse has the same field; Enter opens what it found.
    d.app.key(Key::Search);
    assert!(d.app.typing());
    d.app.text("zenk");
    assert_eq!(listed(&mut d, "Site("), ["Zenko"]);
    d.app.key(Key::Enter);
    if !d.app.typing() {
        // A phone: Enter has put the keyboard away.
        d.settle();
        d.press("Site(Zenko)");
    }
    d.settle();
    d.app.render();
    assert!(d.app.targets().iter().any(|t| t.0 == "Result(0)"));
}

#[test]
fn lists_have_a_bar() {
    let t = fixture("bar");
    let mut d = Driver::new(&t);
    d.press("Tab(More)");
    d.press("Section(About)");
    d.press("Changes");
    d.settle();
    let top = d.app.render().to_vec();
    let (w, h) = (W, H);
    // From the top of the thumb to the end of the page and back.
    let drag = |d: &mut Driver, from: f32, to: f32| {
        d.app.touch(Touch::Down, 0, w - 5.0, from, d.t);
        for i in 1..=10 {
            d.t += 0.016;
            d.app.touch(Touch::Move, 0, w - 60.0, from + (to - from) * i as f32 / 10.0, d.t);
        }
        d.t += 0.016;
        d.app.touch(Touch::Up, 0, w - 60.0, to, d.t);
        d.settle();
        d.app.render().to_vec()
    };
    let end = drag(&mut d, h * 0.12, h * 2.0);
    assert!(end != top, "the bar moves the list");
    d.app.key(Key::End);
    d.settle();
    assert!(d.app.render().to_vec() == end, "to its very end");
    assert!(drag(&mut d, h * 0.95, -h) == top, "and back");
}

#[test]
fn reading_is_counted() {
    let t = fixture("stats");
    let mut d = Driver::new(&t);
    d.press("Tab(More)");
    d.press("Statistics");
    assert!(!d.app.targets().iter().any(|t| t.0.starts_with("Period(")), "nothing to show yet");
    assert!(d.app.back());
    d.settle();
    d.press("Tab(Library)");
    d.press("Open(0)");
    d.press("Resume(0)");
    // A minute on a page, then away for hours, of which only a little counts.
    d.t += 60.0;
    d.app.key(Key::PageDown);
    d.settle();
    d.t += 20_000.0;
    d.app.key(Key::PageDown);
    d.settle();
    assert!(d.app.back());
    d.settle();
    let state = d.state(&t);
    let line = |name: &str| {
        let l = state.lines().find(|l| l.starts_with(name)).unwrap_or_else(|| panic!("no {name}: {state}"));
        l.split('\t').skip(1).map(str::to_string).collect::<Vec<_>>()
    };
    let secs: u64 = line("spent\t")[0].parse().unwrap();
    assert!((235..=250).contains(&secs), "{secs}");
    let day = line("day\t");
    assert_eq!((day[1].as_str(), day[2].as_str()), (secs.to_string().as_str(), "3"), "three pages");
    // Being elsewhere in the app is not reading.
    d.t += 100.0;
    d.settle();
    d.app.save();
    assert!(d.state(&t).contains(&format!("spent\t{secs}\t0\t")));

    assert!(d.app.back());
    d.press("Tab(More)");
    d.press("Statistics");
    for period in ["Period(1)", "Period(2)", "Period(0)"] {
        d.press(period);
    }
    // The list of titles is further down.
    for _ in 0..40 {
        d.app.render();
        if d.app.targets().iter().any(|t| t.0 == "Open(0)" && (200.0..H - 100.0).contains(&t.2)) {
            break;
        }
        d.app.key(Key::Down);
    }
    d.press("Open(0)");
    d.app.render();
    assert!(d.app.targets().iter().any(|t| t.0 == "Resume(0)"), "a title opens from there");
}

/// Two pages, the second twice as wide as high, with a red square on each.
fn pdf() -> Vec<u8> {
    let page = |w: u32| format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 {w} 300]/Contents 5 0 R/Resources<<>>>>");
    let draw = "1 0 0 rg 0 0 100 100 re f";
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        "<</Type/Pages/Count 2/Kids[3 0 R 4 0 R]>>".into(),
        page(200),
        page(600),
        format!("<</Length {}>>stream\n{draw}\nendstream", draw.len()),
    ];
    let mut out = "%PDF-1.4\n".to_string();
    let mut places = String::new();
    for (i, o) in objects.iter().enumerate() {
        places += &format!("{:010} 00000 n \n", out.len());
        out += &format!("{} 0 obj{o}endobj\n", i + 1);
    }
    let start = out.len();
    out += &format!("xref\n0 6\n0000000000 65535 f \n{places}trailer<</Root 1 0 R/Size 6>>startxref\n{start}\n%%EOF");
    out.into_bytes()
}

#[test]
fn pdf_and_avif() {
    let t = fixture("formats");
    let title = t.0.join("MANGA/local/Дельта");
    fs::create_dir_all(title.join("Chapter 2")).unwrap();
    fs::write(title.join("Chapter 1.pdf"), pdf()).unwrap();
    fs::write(title.join("Chapter 2/1.avif"), include_bytes!("page.avif")).unwrap();
    let scan = library::scan(&Root::Storage(t.0.clone()));
    let delta = scan.manga.iter().find(|m| m.title == "Дельта").unwrap();
    assert_eq!(delta.chapters.len(), 2);
    let pages = library::pages(&delta.chapters[0].path).unwrap();
    let draw = |i: usize| pages[i].decode(&|| false).unwrap();
    assert_eq!((pages.len(), draw(0).w, draw(0).h, draw(1).w, draw(1).h), (2, 1800, 2700, 1800, 900));
    let first = draw(0);
    assert_eq!((first.px[0], first.px[2699 * 1800]), (rgb(255, 255, 255), rgb(255, 0, 0)));
    // As a file of its own, to be saved or shared.
    let png = Bitmap::decode(&pages[0].read(&|| false).unwrap()).unwrap();
    assert_eq!((png.w, png.px == first.px), (1800, true));
    let pages = library::pages(&delta.chapters[1].path).unwrap();
    assert_eq!(pages[0].decode(&|| false).unwrap().w, 16);
    // A damaged file only says so.
    fs::write(title.join("Chapter 3.pdf"), b"%PDF-1.4 nothing").unwrap();
    assert!(library::pages(&title.join("Chapter 3.pdf")).map_or(true, |p| p.is_empty()));
}

#[test]
fn pages_are_saved_shared_and_made_covers() {
    let t = fixture("page");
    let mut d = Driver::new(&t);
    d.press("Open(0)");
    d.press("Resume(0)");
    d.app.actions.clear();
    // Holding a finger on the page asks what to do with it.
    d.app.touch(Touch::Down, 0, 270.0, 600.0, d.t);
    for _ in 0..60 {
        d.t += 0.016;
        d.app.tick(d.t);
    }
    d.app.touch(Touch::Up, 0, 270.0, 600.0, d.t);
    d.settle();
    // The picture is written in the background, which the app does not wait for.
    let choose = |d: &mut Driver, cmd: &str, done: &dyn Fn(&App) -> bool| {
        d.app.render();
        let (_, x, y) = d.app.targets().into_iter().find(|t| t.0 == cmd).expect(cmd);
        d.app.touch(Touch::Down, 0, x, y, d.t);
        d.app.touch(Touch::Up, 0, x, y, d.t);
        let until = Instant::now() + Duration::from_secs(20);
        while !done(&d.app) {
            assert!(Instant::now() < until, "{cmd} took too long");
            std::thread::sleep(Duration::from_millis(5));
            d.app.receive();
        }
    };
    let saved = t.0.join("Pictures/RustManga/Alpha - Group_Chapter 1 - 001.jpg");
    choose(&mut d, "SavePage(0)", &|_| fs::metadata(&saved).is_ok_and(|m| m.len() == jpeg(300, 450, 0).len() as u64));
    assert_eq!(fs::read(&saved).unwrap(), jpeg(300, 450, 0));
    // So does the right mouse button.
    let menu = |d: &mut Driver| {
        d.app.secondary(270.0, 600.0);
        d.app.render();
    };
    menu(&mut d);
    choose(&mut d, "SharePage(0)", &|a| a.actions.iter().any(|a| matches!(a, Action::Share(f) if f.exists())));
    let chosen = || fs::read_dir(t.0.join("private/chosen-covers")).map_or(0, |d| d.count());
    menu(&mut d);
    assert!(!d.app.targets().iter().any(|t| t.0 == "OwnCover"), "nothing to bring back yet");
    choose(&mut d, "CoverPage(0)", &|_| chosen() == 1);
    menu(&mut d);
    choose(&mut d, "OwnCover", &|_| chosen() == 0);
    assert!(d.app.back() && d.app.back());
    d.settle();
}

#[test]
fn a_server_of_the_readers_own() {
    let t = fixture("server");
    let mut d = Driver::new(&t);
    d.press("Tab(Browse)");
    d.press("Extensions");
    d.press("AddServer");
    d.app.text("nas:25600/");
    d.press("Enter");
    d.press("Enter");
    assert!(!d.state(&t).contains("nas"), "a key is needed");
    d.app.text("SeCret");
    d.press("Enter");
    d.settle();
    assert!(d.state(&t).contains("repo\tserver+http://nas:25600\n"));
    assert!(!d.state(&t).contains("SeCret") && fs::read_to_string(t.0.join("private/keys.json")).unwrap().contains("SeCret"));
    assert!(d.app.back());
    d.settle();
    // It is in use at once.
    d.press("Site(Komga)");
    d.settle();
    d.app.render();
    assert!(d.app.targets().iter().any(|t| t.0 == "Result(0)"));
    assert!(d.app.back());
    d.settle();
    d.press("Extensions");
    d.app.key(Key::End);
    d.press("RemoveRepo(0)");
    assert!(!fs::read_to_string(t.0.join("private/keys.json")).unwrap_or_default().contains("SeCret"));
}

#[test]
fn the_keyboard_of_the_system() {
    let t = fixture("keys");
    let mut d = Driver::new(&t);
    d.app.key(Key::Search);
    assert_eq!(d.app.field_text(), Some((Field::Search, String::new())));
    let drawn = |d: &mut Driver| {
        d.app.render();
        d.app.targets().iter().any(|t| t.0.starts_with("Type("))
    };
    assert!(drawn(&mut d), "without one, the app has its own");
    assert!(d.app.set_keys(Some(500.0)) && !drawn(&mut d));
    d.app.set_field("Бета\n");
    assert_eq!(d.app.field_text(), Some((Field::Search, "Бета".into())));
    d.app.render();
    assert_eq!(d.app.targets().iter().filter(|t| t.0.starts_with("Open(")).count(), 1);
    // Put away, the text stays.
    d.app.keyboard_gone();
    assert!(d.app.field_text().is_none() && d.app.typing());
}

#[test]
fn history_can_be_cleared() {
    let t = fixture("history");
    let mut d = Driver::new(&t);
    // Two chapters of one title and one of another; the first with a page turned.
    d.press("Open(0)");
    for (i, row) in [2, 1].into_iter().enumerate() {
        d.read_row(row);
        assert!(d.app.is_reading());
        if i == 0 {
            d.tap(20.0, 600.0);
        } else {
            d.app.key(Key::End);
            d.settle();
        }
        assert!(d.app.back());
        d.settle();
    }
    assert!(d.app.back());
    d.settle();
    d.press("Open(1)");
    d.press("Resume(1)");
    assert!(d.app.back() && d.app.back());
    d.settle();
    d.press("Tab(History)");
    let rows = |d: &mut Driver| {
        d.app.render();
        d.app.targets().iter().filter(|t| t.0.starts_with("ForgetMenu(Some")).count()
    };
    assert_eq!(rows(&mut d), 3);
    d.press_like(|c| c.starts_with("ForgetMenu(Some((0"));
    assert_eq!(rows(&mut d), 3, "it asks first");
    d.press_like(|c| c.starts_with("ForgetChapter(0"));
    assert_eq!(rows(&mut d), 2);
    let titles = |d: &mut Driver| {
        let state = d.state(&t);
        let file = t.0.join("copy.tsv");
        fs::write(&file, state).unwrap();
        let library = library::scan(&Root::Storage(t.0.clone())).manga;
        let stats = rustmanga::stats::Stats::new(&Store::load(Some(file)), &library, 2_000_000_000);
        (stats.top.iter().map(|t| t.title.clone()).collect::<Vec<_>>(), stats.chapters, stats.pages)
    };
    // The most read titles are those of the history, but nothing is uncounted.
    let (top, chapters, pages) = titles(&mut d);
    assert!(top.contains(&"Alpha".to_string()), "{top:?}");
    d.press_like(|c| c.starts_with("ForgetMenu(Some((0"));
    d.press("ForgetTitle(0)");
    assert_eq!(rows(&mut d), 1);
    let after = titles(&mut d);
    assert!(!after.0.contains(&"Alpha".to_string()));
    assert_eq!((after.1, after.2), (chapters, pages));
    assert!(d.state(&t).contains("ch\t1\t12\t0\t0\t"), "the page stays: {}", d.state(&t));
    d.press("ForgetMenu(None)");
    d.press("ForgetAll");
    assert_eq!(rows(&mut d), 0);
    assert!(!d.app.targets().iter().any(|t| t.0 == "ForgetMenu(None)"), "nothing is left to clear");
}
