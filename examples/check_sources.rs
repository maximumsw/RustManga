//! Asks every online source for a title, its chapters and its first page:
//! cargo run --release --example check_sources -- [search text] [site, or "lists"] [list address or file]
//! "lists" checks the sites of a list, by default the one for this app.
use rustmanga::bitmap::Bitmap;
use rustmanga::source::{parse_list, Site, DEFAULT_LIST};
use rustmanga::web::{self, Internet, Web};

fn main() {
    let query = std::env::args().nth(1).unwrap_or_default();
    let only = std::env::args().nth(2);
    let web = Internet::new();
    if only.as_deref() == Some("lists") {
        let list = std::env::args().nth(3).unwrap_or(DEFAULT_LIST.into());
        let text = if list.starts_with("http") { web.text(&list, web::Send::Nothing) } else { std::fs::read_to_string(&list).map_err(|e| e.to_string()) };
        for info in parse_list(&text.expect("the list"), &list).expect("a list of sites") {
            Site::add(info);
        }
    }
    for site in Site::all().into_iter().filter(|s| only.as_deref().is_none_or(|o| s.name() == o || (o == "lists" && !s.builtin()))) {
        let result = site.search(&web, &query, 1).and_then(|found| {
            println!("{}: {} titles, more: {}", site.name(), found.titles.len(), found.more);
            let t = found.titles.first().ok_or("nothing found")?;
            let cover = web_image(&web, site, &t.cover);
            println!("  {} | {} | cover {cover}", t.name, t.url);
            let t = site.title(&web, &t.url)?;
            let (a, b) = (&t.chapters[0], &t.chapters[t.chapters.len() - 1]);
            println!("  {} | {} chapters: {} [{}] … {}", t.name, t.chapters.len(), a.name, a.group, b.name);
            println!("  about: {}… | cover {}", t.about.chars().take(60).collect::<String>(), web_image(&web, site, &t.cover));
            let pages = site.pages(&web, &a.url)?;
            let last = pages.last().unwrap().fetch(&web, &|| false)?;
            let b = Bitmap::decode(&last)?;
            println!("  {} pages, the last is {}x{}, {} KB", pages.len(), b.w, b.h, last.len() / 1024);
            Ok(())
        });
        if let Err(e) = result {
            println!("  FAILED {}: {e}", site.name());
        }
    }
}

fn web_image(web: &Internet, site: Site, url: &str) -> String {
    use rustmanga::web::{Send, Web};
    let bytes = web.fetch(url, Send::Nothing, &site.referer(), &|| false);
    bytes.and_then(|b| Bitmap::decode(&b)).map_or_else(|e| format!("FAILED {e} {url}"), |b| format!("{}x{}", b.w, b.h))
}
