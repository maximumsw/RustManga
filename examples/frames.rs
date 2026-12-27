//! Measures how long the frames of turning pages take, as on a phone:
//! cargo run --release --example frames -- <folder for the pages> [width of a page]
use rustmanga::app::{App, Key, Touch};
use rustmanga::bitmap::{rgb, Bitmap};
use rustmanga::library::Root;
use rustmanga::loader::{Loader, Places};
use rustmanga::store::Store;
use rustmanga::web::Internet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const W: usize = 1080;
const H: usize = 2340;

fn main() {
    let root = PathBuf::from(std::env::args().nth(1).expect("a folder"));
    let wide: usize = std::env::args().nth(2).map_or(1400, |w| w.parse().expect("a width"));
    let root = root.join(wide.to_string());
    let dir = root.join("MANGA/downloads/Demo/Frames/Chapter 1");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(root.join("MANGA/local")).unwrap();
    for i in 0..24usize {
        // Noise and lines, as hard to decode as scans are.
        let px = (0..wide * (wide * 10 / 7)).map(|k| {
            let v = ((k * 7919 + i * 31) >> 3 & 63) as u8 + if k / wide / 40 % 2 == 0 { 180 } else { 20 };
            rgb(v, v, v)
        });
        let file = dir.join(format!("{i:02}.jpg"));
        if !file.exists() {
            std::fs::write(file, Bitmap { w: wide, h: wide * 10 / 7, px: px.collect() }.to_jpeg().unwrap()).unwrap();
        }
    }
    let loader = Loader::new(Places::new(Some(&root.join("app")), None), Internet::new(), || {});
    let mut app = App::new(Some(Root::Storage(root)), Store::load(None), loader, true);
    let clock = Instant::now();
    let mut window = vec![0u32; W * H];
    let mut frame = |app: &mut App| {
        app.set_view(W as f32, H as f32, 2.8, 100.0, 60.0);
        app.tick(clock.elapsed().as_secs_f64());
        app.receive();
        let a = Instant::now();
        let px = app.render();
        let b = Instant::now();
        window.copy_from_slice(px);
        (b - a, b.elapsed())
    };
    let mut rest = |app: &mut App, ms: u64| {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            frame(app);
            std::thread::sleep(Duration::from_millis(4));
        }
    };
    rest(&mut app, 1500);
    for name in ["GotIt", "Open(0)", "Resume(0)"] {
        let (x, y) = loop {
            match app.targets().into_iter().rev().find(|t| t.0 == name) {
                Some((_, x, y)) => break (x, y),
                None if clock.elapsed().as_secs() > 20 => panic!("no {name} in {:?}", app.targets()),
                None => rest(&mut app, 100),
            }
        };
        let now = clock.elapsed().as_secs_f64();
        app.touch(Touch::Down, 0, x, y, now);
        app.touch(Touch::Up, 0, x, y, now + 0.02);
        rest(&mut app, 1200);
    }
    assert!(app.is_reading(), "no chapter was opened");
    let mut all = Vec::new();
    for turn in 0..14 {
        app.key(Key::PageDown);
        let mut line = Vec::new();
        for _ in 0..60 {
            let start = Instant::now();
            let (r, c) = frame(&mut app);
            line.push((r + c).as_secs_f32() * 1000.0);
            std::thread::sleep(Duration::from_micros(8333).saturating_sub(start.elapsed()));
        }
        if turn < 3 {
            println!("{}", line.iter().take(30).map(|t| format!("{t:.1}")).collect::<Vec<_>>().join(" "));
        }
        all.extend(line);
    }
    all.sort_by(f32::total_cmp);
    let at = |q: f32| all[((all.len() - 1) as f32 * q) as usize];
    println!("ms: middle {:.1}, 90% {:.1}, 99% {:.1}, most {:.1}", at(0.5), at(0.9), at(0.99), at(1.0));
}
