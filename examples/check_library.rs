//! Reads a real library and prints totals only, never names:
//! cargo run --release --example check_library -- <library folder>
use rustmanga::bitmap::Bitmap;
use rustmanga::library;
use std::time::Instant;

fn main() {
    let root = std::env::args().nth(1).expect("library folder");
    let t = Instant::now();
    let s = library::scan(&library::Root::Folder(root.into()));
    let chapters: usize = s.manga.iter().map(|m| m.chapters.len()).sum();
    println!("bases {}, titles {}, chapters {chapters}, skipped {}, scan {:?}", s.bases.len(), s.manga.len(), s.skipped, t.elapsed());
    let (mut unreadable, mut pages, mut bad, mut sampled, mut widest, mut tallest) = (0, 0, 0, 0, 0, 0);
    let mut time = std::time::Duration::ZERO;
    for c in s.manga.iter().flat_map(|m| &m.chapters) {
        let p = match library::pages(&c.path) {
            Ok(p) => p,
            Err(e) => {
                println!("{e}");
                unreadable += 1;
                continue;
            }
        };
        pages += p.len();
        let t = Instant::now();
        match p[p.len() / 2].read_alone().and_then(|b| Bitmap::decode(&b)) {
            Ok(b) => (widest, tallest) = (widest.max(b.w), tallest.max(b.h)),
            Err(e) => {
                println!("{e}");
                bad += 1;
            }
        }
        time += t.elapsed();
        sampled += 1;
    }
    println!("unreadable chapters {unreadable}, pages {pages}");
    println!("sampled {sampled} pages: {bad} failed, max {widest}x{tallest}, average decode {:?}", time / sampled.max(1));
}
