//! Renders sample screens from a generated library into PNG files:
//! cargo run --release --example preview -- <output dir>
use rustmanga::app::{App, Key, Touch};
use rustmanga::bitmap::{rgb, Bitmap};
use rustmanga::library::Root;
use rustmanga::loader::{Loader, Places};
use rustmanga::paint::{Fonts, Painter, Rect};
use rustmanga::store::Store;
use rustmanga::web::Internet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const W: usize = 1080;
const H: usize = 2340;

fn page(fonts: &mut Fonts, label: &str, w: usize, h: usize, tint: u32) -> Vec<u8> {
    let mut px = vec![rgb(250, 250, 250); w * h];
    let mut p = Painter { px: &mut px, w, h, fonts };
    let (fw, fh) = (w as f32, h as f32);
    for (i, r) in [(0.04, 0.03, 0.92, 0.3), (0.04, 0.35, 0.44, 0.3), (0.52, 0.35, 0.44, 0.3), (0.04, 0.67, 0.92, 0.3)]
        .into_iter()
        .enumerate()
    {
        let r = Rect::new(r.0 * fw, r.1 * fh, r.2 * fw, r.3 * fh);
        p.fill(r, rgb(20, 20, 20));
        p.fill(r.inset(6.0), if i % 2 == 0 { tint } else { rgb(225, 225, 225) });
    }
    p.centered(label, fw * 0.09, Rect::new(0.0, fh * 0.1, fw, fh * 0.15), rgb(20, 20, 20));
    Bitmap { w, h, px }.to_jpeg().unwrap()
}

fn build(root: &Path) {
    let mut fonts = Fonts::load();
    let titles = [
        "Sample Manga", "Зразок українською", "見本の漫画", "A Rather Long Title That Needs Two Lines or More",
        "Night Train", "Paper Boats", "Little Robot", "Webtoon Sample",
    ];
    for (t, title) in titles.iter().enumerate() {
        let tint = rgb(150 + (t * 37 % 100) as u8, 150 + (t * 71 % 100) as u8, 150 + (t * 13 % 100) as u8);
        for c in 1..=(3 + t * 2) {
            let dir = root.join(format!("MANGA/downloads/Demo/{title}/Chapter {c}"));
            std::fs::create_dir_all(&dir).unwrap();
            for i in 1..=(if c < 3 { 6 } else { 1 }) {
                let h = if t == 7 { 4000 } else { 1700 };
                std::fs::write(dir.join(format!("{i}.jpg")), page(&mut fonts, &format!("{c} - {i}"), 1200, h, tint)).unwrap();
            }
        }
    }
    std::fs::create_dir_all(root.join("MANGA/local")).unwrap();
}

struct Sim {
    app: App,
    t: f64,
    out: PathBuf,
}

impl Sim {
    fn settle(&mut self) {
        let until = Instant::now() + Duration::from_secs(30);
        while Instant::now() < until {
            self.t += 0.016;
            self.app.receive();
            self.app.tick(self.t);
            self.app.render();
            if self.app.settled() && self.app.next_frame().is_none() {
                break;
            }
        }
    }
    fn tap(&mut self, x: f32, y: f32) {
        self.app.touch(Touch::Down, 0, x, y, self.t);
        self.t += 0.04;
        self.app.touch(Touch::Up, 0, x, y, self.t);
        self.settle();
    }
    fn press(&mut self, cmd: &str) {
        self.app.render();
        let targets = self.app.targets();
        let (_, x, y) = targets.iter().rev().find(|t| t.0 == cmd).unwrap_or_else(|| panic!("no {cmd}"));
        let (x, y) = (*x, *y);
        self.tap(x, y);
    }
    fn shot(&mut self, name: &str) {
        let raw: Vec<u8> = self.app.render().iter().flat_map(|p| [*p as u8, (p >> 8) as u8, (p >> 16) as u8]).collect();
        image::save_buffer(self.out.join(name), &raw, W as u32, H as u32, image::ColorType::Rgb8).unwrap();
    }
}

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).expect("output directory"));
    let root = out.join("library");
    build(&root);
    let app = App::new(Some(Root::Storage(root.clone())), Store::load(None), Loader::new(Places::new(Some(&out), Some(out.join("own"))), Internet::new(), || ()), true);
    let mut s = Sim { app, t: 1.0, out };
    s.app.set_view(W as f32, H as f32, 2.75, 90.0, 40.0);
    s.settle();
    s.shot("0welcome.png");
    s.press("GotIt");
    s.shot("1library.png");
    let (w, h) = (W as f32, H as f32);
    s.press("Open(0)");
    s.press("Resume(0)");
    s.tap(60.0, h / 2.0);
    s.tap(60.0, h / 2.0);
    s.shot("3page.png");
    s.app.secondary(w / 2.0, h * 0.7);
    s.settle();
    s.shot("3actions.png");
    s.press("ClosePopup");
    s.tap(w / 2.0, h / 2.0);
    s.shot("4menu.png");
    s.press("ReaderSettings");
    s.shot("4settings.png");
    s.press("ReaderSettings");
    s.tap(w / 2.0, h / 2.0);
    for _ in 0..4 {
        s.tap(60.0, h / 2.0);
    }
    s.shot("5end.png");
    s.app.back();
    s.settle();
    s.shot("2manga.png");
    s.press("ChapterView");
    s.shot("2filter.png");
    s.press("ClosePopup");
    s.app.secondary(w / 2.0, h * 0.8);
    s.shot("2chapter.png");
    s.press("ClosePopup");
    s.app.back();
    s.settle();
    s.press("Tab(History)");
    s.shot("6history.png");
    s.press("Tab(Browse)");
    s.shot("6browse.png");
    s.press("Extensions");
    s.shot("6sites.png");
    s.press("AddServer");
    s.shot("6server.png");
    s.app.text("192.168.1.10:25600");
    // With the system's keyboard, of which there is no picture here.
    s.app.set_keys(Some(900.0));
    s.app.key(Key::Enter);
    s.settle();
    s.shot("6key.png");
    s.app.keyboard_gone();
    s.settle();
    s.shot("6key2.png");
    s.app.set_keys(None);
    s.app.back();
    s.settle();
    s.press("AddRepo");
    s.shot("6list.png");
    s.app.secondary(W as f32 / 2.0, 140.0);
    s.shot("6paste.png");
    s.press("ClosePopup");
    s.app.back();
    s.app.back();
    s.settle();
    s.shot("6browse2.png");
    s.press("Tab(Updates)");
    s.shot("6updates.png");
    s.press("Tab(More)");
    s.shot("7more.png");
    s.press("Downloads");
    s.shot("7downloads.png");
    s.app.back();
    s.settle();
    s.press("Settings");
    s.shot("7settings.png");
    s.press("Section(General)");
    s.shot("7general.png");
    s.app.back();
    s.press("Section(Reader)");
    s.shot("7reader.png");
    s.app.back();
    s.press("Section(Appearance)");
    s.press("Themes");
    s.shot("7themes.png");
    s.press("ClosePopup");
    s.app.back();
    s.press("Section(Downloads)");
    s.press("DeleteAfter");
    s.press("DeleteAfter");
    s.press("Ahead");
    s.shot("7dlsettings.png");
    s.app.back();
    s.settle();
    s.app.back();
    s.settle();
    s.app.back();
    s.settle();
    s.press("Open(7)");
    s.press("Resume(7)");
    s.tap(w / 2.0, h / 2.0);
    s.press("ReaderMode");
    s.press("ReaderMode");
    s.tap(w / 2.0, h / 2.0);
    s.tap(w / 2.0, h * 0.9);
    s.shot("8strip.png");
    let strip = Instant::now();
    for _ in 0..60 {
        s.app.render();
    }
    println!("strip frame: {:?}", strip.elapsed() / 60);
    s.app.back();
    s.app.back();
    s.settle();
    s.app.key(Key::Search);
    s.app.text("зраз");
    s.settle();
    s.shot("9search.png");
    s.app.key(Key::Enter);
    s.app.key(Key::Enter);
    s.settle();
    s.press("Categories");
    s.press("NewCategory");
    s.shot("10name.png");
    s.app.text("Favourites");
    s.app.key(Key::Enter);
    s.settle();
    s.shot("11categories.png");
    s.app.back();
    s.settle();
    s.shot("12manga.png");
    s.app.back();
    s.app.back();
    s.app.back();
    s.settle();
    s.shot("13library.png");
    let frame = Instant::now();
    for _ in 0..30 {
        s.app.render();
    }
    println!("library frame: {:?}", frame.elapsed() / 30);
    // How long frames take while a title opens.
    let (_, x, y) = s.app.targets().into_iter().find(|t| t.0 == "Open(1)").unwrap();
    s.app.touch(Touch::Down, 0, x, y, s.t);
    s.t += 0.04;
    s.app.touch(Touch::Up, 0, x, y, s.t);
    let (mut frames, mut worst) = (0, Duration::ZERO);
    let start = Instant::now();
    while frames == 0 || s.app.next_frame().is_some() {
        let one = Instant::now();
        s.t += 0.016;
        s.app.tick(s.t);
        s.app.render();
        worst = worst.max(one.elapsed());
        frames += 1;
        if frames == 5 {
            s.shot("13opening.png");
        }
    }
    println!("opening: {frames} frames, {:?} each with a screenshot, worst {worst:?}", start.elapsed() / frames);
    s.app.back();
    s.settle();
    // The library's sheet, and other ways to show titles.
    s.press("Sort");
    s.press("LibraryFilter(1)");
    s.press("LibraryFilter(4)");
    s.press("LibraryFilter(4)");
    s.shot("13filter.png");
    s.press("LibraryFilter(1)");
    s.press("LibraryFilter(1)");
    s.press("LibraryFilter(4)");
    s.press("LibrarySheet(Some(1))");
    s.press("LibrarySort(1)");
    s.shot("13sort.png");
    s.press("LibrarySheet(Some(2))");
    s.press("LibraryDisplay(1)");
    s.shot("13display.png");
    s.app.back();
    s.settle();
    s.shot("13comfortable.png");
    s.press("Sort");
    s.press("LibrarySheet(Some(2))");
    s.press("LibraryDisplay(2)");
    s.press("LibraryBadge(4)");
    s.press("LibraryBadge(8)");
    s.app.back();
    s.settle();
    s.shot("13list.png");
    s.press("Sort");
    s.press("LibrarySheet(Some(2))");
    s.press("LibraryDisplay(0)");
    s.app.back();
    s.settle();
    // In Ukrainian and light.
    s.app.set_system(true, "uk");
    s.shot("16library.png");
    s.press("Tab(More)");
    s.shot("16more.png");
    s.press("Settings");
    s.shot("16settings.png");
    s.press("Section(Backup)");
    s.shot("17data.png");
    s.press("CreateBackup");
    s.shot("17kinds.png");
    s.press("Export(Own)");
    s.shot("17made.png");
    s.app.back();
    s.settle();
    s.press("Backups");
    s.shot("17found.png");
    s.press("Import(0)");
    s.shot("17restored.png");
    s.app.back();
    s.settle();
    s.app.back();
    s.settle();
    for name in ["General", "Reader", "Library", "Downloads"] {
        s.press(&format!("Section({name})"));
        s.shot(&format!("16{name}.png"));
        s.app.back();
        s.settle();
    }
    s.app.back();
    s.settle();
    s.press("Tab(Browse)");
    s.press("Extensions");
    s.shot("16sites.png");
    s.app.back();
    s.settle();
    s.press("Tab(Library)");
    s.press("Sort");
    s.press("LibrarySheet(Some(2))");
    s.shot("16sheet.png");
    s.app.back();
    s.settle();
    s.press("Open(0)");
    s.shot("16manga.png");
    s.app.back();
    s.settle();
    s.app.set_system(false, "en");
    // A desktop window: tabs at the side.
    let (w, h) = (1400usize, 900usize);
    s.app.set_view(w as f32, h as f32, 1.0, 0.0, 0.0);
    s.settle();
    let raw: Vec<u8> = s.app.render().iter().flat_map(|p| [*p as u8, (p >> 8) as u8, (p >> 16) as u8]).collect();
    image::save_buffer(s.out.join("14desktop.png"), &raw, w as u32, h as u32, image::ColorType::Rgb8).unwrap();
    s.press("Open(3)");
    let raw: Vec<u8> = s.app.render().iter().flat_map(|p| [*p as u8, (p >> 8) as u8, (p >> 16) as u8]).collect();
    image::save_buffer(s.out.join("15desktop.png"), &raw, w as u32, h as u32, image::ColorType::Rgb8).unwrap();
}
