//! Runs the real app logic, without Android, on a generated library.

use rustmanga::app::{Action, App, Key, Tab, Touch};
use rustmanga::bitmap::{rgb, Bitmap};
use rustmanga::library::{self, Root};
use rustmanga::loader::Loader;
use rustmanga::store::Store;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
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
    fs::write(base.join("local/Бета/old.cbr"), b"x").unwrap();
    // Must be ignored: video folders, unfinished downloads, unrelated folders.
    fs::create_dir_all(base.join("downloads/Anime/Show/Episode 1")).unwrap();
    fs::write(base.join("downloads/Anime/Show/Episode 1/a.mkv"), b"x").unwrap();
    fs::create_dir_all(dl.join("Chapter 3_tmp")).unwrap();
    fs::write(dl.join("Chapter 3_tmp/001.jpg"), jpeg(10, 10, 0)).unwrap();
    fs::create_dir_all(t.0.join("Pictures/Trip/Day 1")).unwrap();
    t
}

/// Every file with its size and time, to prove nothing was changed.
fn listing(dir: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).unwrap().flatten() {
        let m = e.metadata().unwrap();
        out.push((e.path(), m.len(), m.modified().unwrap()));
        if m.is_dir() {
            out.extend(listing(&e.path()));
        }
    }
    out.sort();
    out
}

struct Driver {
    app: App,
    t: f64,
}

impl Driver {
    fn new(t: &Temp) -> Driver {
        let private = t.0.join("private");
        fs::create_dir_all(&private).unwrap();
        let store = Store::load(Some(private.join("state.tsv")));
        let loader = Loader::new(Some(private.join("covers")), || ());
        let mut app = App::new(Some(Root::Storage(t.0.clone())), store, loader, true);
        app.set_view(W, H, 1.5, 36.0, 18.0);
        let mut d = Driver { app, t: 1.0 };
        d.settle();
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

    d.tap(80.0, 200.0); // first cover
    d.tap(W / 2.0, 36.0 + 78.0 + 193.0 * 1.5); // "Start reading"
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
    d.tap(W / 2.0, H - 18.0 - 40.0);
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
fn keyboard_and_wheel() {
    let t = fixture("keys");
    let mut d = Driver::new(&t);
    d.tap(80.0, 200.0);
    d.tap(W / 2.0, 36.0 + 78.0 + 193.0 * 1.5);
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
        let keys = [Key::Left, Key::Right, Key::Up, Key::Down, Key::PageUp, Key::PageDown, Key::End, Key::Menu, Key::Mode];
        match rnd(12) {
            0 => d.app.key(keys[rnd(9) as usize]),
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
