//! Goes through a list of sites, several at once, and writes those that work
//! as a list again: search, a title, its chapters and a page have to be there.
//! cargo run --example probe_sites -- <list> <result>
use rustmanga::bitmap::Bitmap;
use rustmanga::source::{parse_list, Site};
use rustmanga::web::Internet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let text = std::fs::read_to_string(&args[0]).expect("the list");
    let all: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    for info in parse_list(&text, "probe").expect("a list of sites") {
        Site::add(info);
    }
    let sites = Site::all();
    let (next, good) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                let web = Internet::new();
                while let Some(site) = sites.get(next.fetch_add(1, Ordering::Relaxed)) {
                    match check(*site, &web) {
                        Ok(what) => {
                            println!("OK   {} [{}] {what}", site.name(), site.info().lang);
                            good.lock().unwrap().push(site.info().home.clone());
                        }
                        Err(e) => println!("FAIL {} [{}] {}: {e}", site.name(), site.info().lang, site.info().home),
                    }
                }
            });
        }
    });
    let good = good.into_inner().unwrap();
    let kept = all["sites"].as_array().unwrap().iter().filter(|s| good.iter().any(|g| s["url"].as_str().is_some_and(|u| u.trim_end_matches('/') == g)));
    let kept: Vec<_> = kept.collect();
    std::fs::write(&args[1], serde_json::to_string_pretty(&serde_json::json!({ "sites": kept })).unwrap()).unwrap();
}

fn check(site: Site, web: &Internet) -> Result<String, String> {
    let found = site.search(web, "", false, 1)?;
    let mut last = "no titles".to_string();
    // The first title may be a novel or have been taken down.
    for t in found.titles.iter().take(3) {
        let result = (|| {
            let full = site.title(web, &t.url)?;
            let c = full.chapters.first().ok_or("no chapters")?;
            let pages = site.pages(web, &c.url)?;
            let page = pages.last().ok_or("no pages")?.fetch(web, &|| false)?;
            let b = Bitmap::decode(&page)?;
            if b.w < 200 {
                return Err("tiny page".to_string());
            }
            Ok(format!("{} titles; {}; {} chapters, {} pages, {}x{}", found.titles.len(), full.name, full.chapters.len(), pages.len(), b.w, b.h))
        })();
        match result {
            Ok(s) => {
                let word = t.name.split_whitespace().max_by_key(|w| w.chars().count()).unwrap_or_default();
                let n = site.search(web, word, false, 1).map_or(0, |f| f.titles.len());
                let latest = site.search(web, "", true, 1).map_or(0, |f| f.titles.len());
                return if n > 0 { Ok(format!("{s}; search {n}, latest {latest}")) } else { Err("search finds nothing".into()) };
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}
