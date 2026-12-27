//! Renders the statistics and the lists of sites into PNG files, from made-up
//! reading: cargo run --example preview_stats -- <output dir> <list of sites>
use rustmanga::app::{App, Key, Touch};
use rustmanga::library::Root;
use rustmanga::loader::{Loader, Places};
use rustmanga::store::{Progress, Store};
use rustmanga::web::Internet;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

struct Sim {
    app: App,
    t: f64,
    out: PathBuf,
    size: (usize, usize),
}

impl Sim {
    fn view(&mut self, w: usize, h: usize, dp: f32) {
        self.size = (w, h);
        let bars = if dp > 1.5 { (90.0, 40.0) } else { (0.0, 0.0) };
        self.app.set_view(w as f32, h as f32, dp, bars.0, bars.1);
    }
    fn settle(&mut self) {
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            self.t += 0.05;
            self.app.receive();
            self.app.tick(self.t);
            self.app.render();
            if self.app.settled() && self.app.next_frame().is_none() {
                break;
            }
        }
    }
    fn press(&mut self, cmd: &str) {
        self.app.render();
        let targets = self.app.targets();
        let (_, x, y) = targets.iter().rev().find(|t| t.0 == cmd).unwrap_or_else(|| panic!("no {cmd}")).clone();
        self.app.touch(Touch::Down, 0, x, y, self.t);
        self.t += 0.04;
        self.app.touch(Touch::Up, 0, x, y, self.t);
        self.settle();
    }
    fn shot(&mut self, name: &str) {
        let raw: Vec<u8> = self.app.render().iter().flat_map(|p| [*p as u8, (p >> 8) as u8, (p >> 16) as u8]).collect();
        image::save_buffer(self.out.join(name), &raw, self.size.0 as u32, self.size.1 as u32, image::ColorType::Rgb8).unwrap();
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = PathBuf::from(args.next().expect("output directory"));
    let list = std::fs::read_to_string(args.next().expect("list of sites")).unwrap();
    let root = out.join("root");
    let _ = std::fs::remove_dir_all(&root);
    let private = root.join("private");
    std::fs::create_dir_all(&private).unwrap();
    let url = "https://example.org/sites.json";
    let known = rustmanga::source::parse_list(&list, url).unwrap();
    std::fs::write(private.join("sites.json"), serde_json::json!({ url: list }).to_string()).unwrap();
    let picked: Vec<String> = known.iter().step_by(5).map(|i| i.id.clone()).collect();
    std::fs::write(private.join("state.tsv"), format!("theme\t0\nrepo\t{url}\nsites\t{}\n", picked.join(" "))).unwrap();
    let mut store = Store::load(Some(private.join("state.tsv")));
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
    for (t, title) in ["Sample Manga", "Зразок українською", "Night Train", "Paper Boats", "A Rather Long Title That Needs Two Lines", "Little Robot"].iter().enumerate() {
        let k = root.join(format!("MANGA/downloads/Demo/{title}"));
        for c in 1..=(12 + t * 9) {
            let dir = k.join(format!("Chapter {c}"));
            std::fs::create_dir_all(&dir).unwrap();
            let px = image::RgbImage::from_pixel(60, 90, image::Rgb([90 + t as u8 * 25, 120, 200 - t as u8 * 30]));
            px.save(dir.join("1.png")).unwrap();
            if c <= 14 {
                let ago = ((c * 7 + t * 3) * (c + t) % 160) as u64 * 86400 + (c * t * 5 % 11) as u64 * 3600;
                let key = rustmanga::library::key(&dir);
                store.set_progress(&key, Progress { page: 0, total: 18 + c, read: true, time: now - ago });
            }
        }
        store.spend(&rustmanga::library::key(&k), 21_000 / (t as u64 + 1), now - 86400 * 3);
    }
    for d in 0..12 {
        if d != 7 {
            store.spend("/elsewhere", 1500 + d * 977 % 4000, now - d * 86400);
            store.count_pages(120 + d * 53 % 200, now - d * 86400 - d * 3700);
            store.count_chapter(now - d * 86400);
        }
    }
    std::fs::create_dir_all(root.join("MANGA/local")).unwrap();
    store.save();
    let loader = Loader::new(Places::new(Some(&private), Some(root.join("own"))), Internet::new(), || ());
    let app = App::new(Some(Root::Storage(root.clone())), store, loader, true);
    let mut s = Sim { app, t: 1.0, out, size: (0, 0) };
    s.view(1080, 2340, 2.75);
    s.settle();
    if s.app.targets().iter().any(|t| t.0 == "GotIt") {
        s.press("GotIt");
    }
    s.app.set_system(true, "uk");
    s.press("Tab(More)");
    s.view(1080, 6400, 2.75);
    s.press("Statistics");
    s.shot("stats-phone.png");
    s.app.back();
    s.app.set_system(false, "en");
    s.press("Settings");
    s.app.back();
    s.view(1400, 1700, 1.0);
    s.press("Statistics");
    s.press("Period(2)");
    s.shot("stats-desktop.png");
    s.app.back();
    s.settle();
    s.view(1080, 2340, 2.75);
    s.app.set_system(true, "uk");
    s.press("Tab(Browse)");
    s.shot("browse.png");
    s.press("SiteLanguages");
    s.shot("languages.png");
    s.press("SiteLanguage(Some(\"Ukrainian\"))");
    s.press("SiteLanguage(Some(\"English\"))");
    s.press("ClosePopup");
    s.shot("filtered.png");
    s.press("Extensions");
    s.app.key(Key::PageDown);
    s.settle();
    s.shot("sites.png");
    s.press("FindSite");
    s.app.text("man");
    s.shot("find.png");
    s.app.back();
    s.app.back();
    s.settle();
    s.press("Tab(Library)");
    s.press("Open(0)");
    s.shot("manga.png");
    let _ = std::fs::remove_dir_all(&root);
}
