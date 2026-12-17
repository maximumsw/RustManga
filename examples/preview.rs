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
    fn shot(&mut self, name: &str) {
        let raw: Vec<u8> = self.app.render().iter().flat_map(|p| [*p as u8, (p >> 8) as u8, (p >> 16) as u8]).collect();
        image::save_buffer(self.out.join(name), &raw, W as u32, H as u32, image::ColorType::Rgb8).unwrap();
    }
}

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).expect("output directory"));
    let root = out.join("library");
    build(&root);
    let app = App::new(Some(Root::Storage(root.clone())), Store::load(None), Loader::new(Places::new(Some(&out), None), Internet::new(), || ()), true);
    let mut s = Sim { app, t: 1.0, out };
    s.app.set_view(W as f32, H as f32, 2.75, 90.0, 40.0);
    s.settle();
    s.shot("1library.png");
    let (w, h) = (W as f32, H as f32);
    s.tap(150.0, 450.0);
    s.tap(w / 2.0, 765.0);
    s.tap(60.0, h / 2.0);
    s.tap(60.0, h / 2.0);
    s.shot("3page.png");
    s.tap(w / 2.0, h / 2.0);
    s.shot("4menu.png");
    s.tap(w / 2.0, h / 2.0);
    for _ in 0..4 {
        s.tap(60.0, h / 2.0);
    }
    s.shot("5end.png");
    s.app.back();
    s.settle();
    s.shot("2manga.png");
    s.app.back();
    s.settle();
    s.tap(w / 2.0, h - 110.0);
    s.shot("6history.png");
    s.tap(w * 0.85, h - 110.0);
    s.shot("7more.png");
    s.app.back();
    s.settle();
    // Strip mode: last title, resume, menu, mode button twice.
    s.tap(w * 0.8, 1100.0);
    s.tap(w / 2.0, 765.0);
    s.tap(w / 2.0, h / 2.0);
    s.tap(w - 200.0, h - 40.0 - 33.0 * 2.75);
    s.tap(w - 200.0, h - 40.0 - 33.0 * 2.75);
    s.tap(w / 2.0, h / 2.0);
    s.tap(w / 2.0, h * 0.9);
    s.shot("8strip.png");
    let strip = Instant::now();
    for _ in 0..60 {
        s.app.render();
    }
    println!("strip frame: {:?}", strip.elapsed() / 60);
    // Search, then a category made from a manga's page.
    s.app.key(Key::Search);
    s.app.back();
    s.app.back();
    s.settle();
    s.app.key(Key::Search);
    s.app.text("зраз");
    s.settle();
    s.shot("9search.png");
    s.tap(150.0, 450.0);
    s.tap(w - 150.0, 90.0 + 26.0 * 2.75);
    s.tap(150.0, 90.0 + 86.0 * 2.75);
    s.shot("10name.png");
    s.app.text("Favourites");
    s.app.key(Key::Enter);
    s.settle();
    s.shot("11categories.png");
    s.app.back();
    s.settle();
    s.shot("12manga.png");
}
