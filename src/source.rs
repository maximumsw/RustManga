//! Online sources. What to ask each site for is taken from the Mihon
//! extensions of the Keiyoushi project (Apache License 2.0).

use crate::web::{escape, Send, Web};
use scraper::{ElementRef, Html, Selector};
use serde_json::{json, Value};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Site {
    MangaInUa,
    HoneyManga,
    Zenko,
    MangaKatana,
    Mangatown,
    WeebCentral,
}

/// A chapter as a site lists it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Entry {
    pub url: String,
    pub name: String,
    /// Translators.
    pub group: String,
    /// Unix seconds of when this app first saw it, 0 if it came with the title.
    pub found: u64,
}

/// A title on a site.
#[derive(Clone, PartialEq, Debug)]
pub struct Title {
    pub site: Site,
    /// Address within the site, in the form the Mihon extension uses.
    pub url: String,
    pub name: String,
    pub cover: String,
    pub about: String,
    /// In reading order.
    pub chapters: Vec<Entry>,
    /// Unix seconds of the last look at the site, 0 for never.
    pub checked: u64,
}

/// One page of search results.
#[derive(Default, Debug)]
pub struct Found {
    pub titles: Vec<Title>,
    pub more: bool,
}

/// A page that still has to be fetched.
#[derive(Clone, PartialEq, Debug)]
pub struct Remote {
    pub url: String,
    pub referer: String,
    /// The address is a web page that holds the image.
    pub wrapped: bool,
}

const HONEY_IMAGES: &str = "https://hmvolumestorage.b-cdn.net/public-resources";
const HONEY_API: &str = "https://data.api.honey-manga.com.ua";
const ZENKO_API: &str = "https://api.zenko.online";
const ZENKO_IMAGES: &str = "https://storage.zenko.online";
/// Zenko puts volume, chapter and name into one text with this in between.
const ZENKO_GAP: &str = "@#%&;№%#&**#!@";

impl Title {
    pub fn new(site: Site, url: &str, name: &str, cover: &str) -> Title {
        Title {
            site,
            url: site.address(url),
            name: one_line(name),
            cover: site.absolute(cover),
            about: String::new(),
            chapters: Vec::new(),
            checked: 0,
        }
    }

    pub fn id(&self) -> PathBuf {
        self.site.id(&self.url)
    }
}

impl Site {
    pub const ALL: [Site; 6] =
        [Site::MangaInUa, Site::HoneyManga, Site::Zenko, Site::MangaKatana, Site::Mangatown, Site::WeebCentral];

    /// As Mihon names it.
    pub fn name(self) -> &'static str {
        match self {
            Site::MangaInUa => "MANGA/in/UA",
            Site::HoneyManga => "HoneyManga",
            Site::Zenko => "Zenko",
            Site::MangaKatana => "MangaKatana",
            Site::Mangatown => "Mangatown",
            Site::WeebCentral => "Weeb Central",
        }
    }

    pub fn language(self) -> &'static str {
        match self {
            Site::MangaInUa | Site::HoneyManga | Site::Zenko => "Ukrainian",
            Site::MangaKatana | Site::Mangatown | Site::WeebCentral => "English",
        }
    }

    /// Name of the folder that Mihon keeps downloads from here in.
    pub fn folder(self) -> &'static str {
        match self {
            Site::MangaInUa => "MANGA_in_UA (UK)",
            Site::HoneyManga => "HoneyManga (UK)",
            Site::Zenko => "Zenko (UK)",
            Site::MangaKatana => "MangaKatana (EN)",
            Site::Mangatown => "Mangatown (EN)",
            Site::WeebCentral => "Weeb Central (EN)",
        }
    }

    pub fn domain(self) -> &'static str {
        match self {
            Site::MangaInUa => "manga.in.ua",
            Site::HoneyManga => "honey-manga.com.ua",
            Site::Zenko => "zenko.online",
            Site::MangaKatana => "mangakatana.com",
            Site::Mangatown => "www.mangatown.com",
            Site::WeebCentral => "weebcentral.com",
        }
    }

    pub fn by_name(name: &str) -> Option<Site> {
        Site::ALL.into_iter().find(|s| s.name().eq_ignore_ascii_case(name))
    }

    pub fn by_domain(domain: &str) -> Option<Site> {
        Site::ALL.into_iter().find(|s| s.domain() == domain)
    }

    /// Stands for something on the site wherever a file path is expected.
    pub fn id(self, url: &str) -> PathBuf {
        format!("online:{}/{}", self.domain(), url.trim_start_matches('/')).into()
    }

    /// Cuts an address down to the part that tells things apart, so that
    /// forms used by different versions of an extension compare equal.
    pub fn address(self, url: &str) -> String {
        let path = match url.split_once("://") {
            Some((_, rest)) => rest.find('/').map_or("/", |i| &rest[i..]),
            None => url,
        };
        if self == Site::HoneyManga {
            let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
            return match parts[..] {
                ["book" | "read", id, ..] | [id] => id.to_string(),
                _ => path.to_string(),
            };
        }
        path.to_string()
    }

    /// Hashes by which Mihon marks downloads of a chapter. The first one is
    /// used for new downloads, the others by older versions.
    pub fn hashes(self, title: &str, chapter: &str) -> Vec<String> {
        let mut forms = vec![chapter.to_string()];
        if self == Site::HoneyManga {
            forms.push(format!("https://{}/read/{chapter}/{title}", self.domain()));
        }
        forms.iter().map(|f| format!("{:x}", md5::compute(f))[..6].to_string()).collect()
    }

    /// Sent along with requests for images, which some sites insist on.
    pub fn referer(self) -> String {
        format!("https://{}/", self.domain())
    }

    fn absolute(self, url: &str) -> String {
        if url.is_empty() || url.contains("://") {
            url.to_string()
        } else if url.starts_with("//") {
            format!("https:{url}")
        } else {
            format!("https://{}/{}", self.domain(), url.trim_start_matches('/'))
        }
    }

    /// Titles matching `query`, or popular ones without a query. Pages count from 1.
    pub fn search(self, web: &dyn Web, query: &str, page: usize) -> Result<Found, String> {
        let query = query.trim();
        let q = escape(query);
        match self {
            Site::MangaInUa => {
                let url = format!("https://manga.in.ua/engine/ajax/mgsearch.php?mode=catalog&sort=pop&page={page}&per=36&q={q}");
                let d = json(web, &url, Send::Nothing)?;
                // Entries without a picture have been deleted.
                let titles = list(&d["items"])
                    .filter(|t| !text(&t["img"]).is_empty())
                    .map(|t| Title::new(self, text(&t["url"]), &plain(text(&t["name"])), text(&t["img"])));
                Ok(Found { titles: titles.collect(), more: (page as u64) < d["pages"].as_u64().unwrap_or(1) })
            }
            Site::HoneyManga => {
                let (d, more) = if query.is_empty() {
                    let body = json!({"page": page, "pageSize": 30, "sort": {"sortBy": "likes", "sortOrder": "DESC"}});
                    let d = json(web, &format!("{HONEY_API}/v2/manga/cursor-list"), Send::Json(&body.to_string()))?;
                    let more = d["cursorNext"].as_object().is_some_and(|c| !c.is_empty());
                    (d["data"].clone(), more)
                } else if query.chars().count() < 3 {
                    return Err("This site needs at least 3 letters".into());
                } else {
                    let url = format!("https://search.api.honey-manga.com.ua/v2/manga/pattern?query={q}");
                    (json(web, &url, Send::Nothing)?, false)
                };
                let titles = list(&d).filter(|t| text(&t["type"]) != "Новела").map(honey_title);
                Ok(Found { titles: titles.collect(), more })
            }
            Site::Zenko => {
                if query.chars().count() == 1 {
                    return Err("This site needs at least 2 letters".into());
                }
                let offset = (page - 1) * 30;
                let mut url = format!("{ZENKO_API}/titles?limit=30&offset={offset}&sortBy=viewsCount&order=DESC");
                if !query.is_empty() {
                    url += &format!("&name={q}");
                }
                let d = json(web, &url, Send::Nothing)?;
                let titles = list(&d["data"]).filter(|t| text(&t["category"]) != "RANOBE").map(zenko_title);
                Ok(Found { titles: titles.collect(), more: d["meta"]["hasNextPage"] == true })
            }
            Site::MangaKatana => {
                let url = if query.is_empty() {
                    format!("https://mangakatana.com/page/{page}")
                } else {
                    format!("https://mangakatana.com/page/{page}?search={q}&search_by=book_name")
                };
                // Without results, the site says "not found"; with a single
                // one, it goes straight to that title.
                let html = match web.text(&url, Send::Nothing) {
                    Err(e) if e.contains("no longer has") => return Ok(Found::default()),
                    other => other?,
                };
                let d = Html::parse_document(&html);
                let mut titles = Vec::new();
                for item in select(d.root_element(), "#book_list > .item") {
                    let Some(a) = first(item, "h3 a") else { continue };
                    titles.push(Title::new(self, attr(a, "href"), &words(a), attr_of(item, "img", "src")));
                }
                let single = first(d.root_element(), "link[rel=canonical]").map_or("", |l| attr(l, "href"));
                if let (true, Some(h), true) = (titles.is_empty(), first(d.root_element(), "h1.heading"), single.contains("/manga/")) {
                    let cover = attr_of(d.root_element(), ".media .cover img, .cover img", "src");
                    titles.push(Title::new(self, single, &words(h), cover));
                }
                Ok(Found { titles, more: first(d.root_element(), "a.next.page-numbers").is_some() })
            }
            Site::Mangatown => {
                let url = if query.is_empty() {
                    format!("https://www.mangatown.com/directory/0-0-0-0-0-0/{page}.htm")
                } else {
                    format!("https://www.mangatown.com/search?page={page}&name={q}")
                };
                let d = html(web, &url)?;
                let mut titles = Vec::new();
                for item in select(d.root_element(), "ul.manga_pic_list > li") {
                    let Some(a) = first(item, "p.title a") else { continue };
                    titles.push(Title::new(self, attr(a, "href"), &words(a), attr_of(item, "a.manga_cover img", "src")));
                }
                let next = select(d.root_element(), ".next-page a.next");
                let more = next.iter().any(|a| !attr(*a, "href").starts_with("javascript"));
                Ok(Found { titles, more })
            }
            Site::WeebCentral => {
                let sort = if query.is_empty() { "Popularity" } else { "Best%20Match" };
                // The site reads these as separators.
                let text: String = query.chars().map(|c| if "!#:(),-".contains(c) { ' ' } else { c }).collect();
                let url = format!(
                    "https://weebcentral.com/search/data?text={}&sort={sort}&order=Descending&official=Any&anime=Any&adult=Any&display_mode=Full%20Display&limit=32&offset={}",
                    escape(text.trim()),
                    (page - 1) * 32
                );
                let d = html(web, &url)?;
                let mut titles = Vec::new();
                for a in select(d.root_element(), "article > section > a") {
                    let name = first(a, "div:not([class]):last-child").map(words).unwrap_or_default();
                    if !name.is_empty() {
                        titles.push(Title::new(self, attr(a, "href"), &name, &central_cover(a)));
                    }
                }
                Ok(Found { titles, more: first(d.root_element(), "button").is_some() })
            }
        }
    }

    /// Everything about one title, with its chapters.
    pub fn title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let mut title = match self {
            Site::MangaInUa => {
                let d = html(web, &self.absolute(url))?;
                let root = d.root_element();
                let name = first(root, ".mt-title").map(words).ok_or("The site has changed, cannot read it")?;
                // The cover is either an image or a background.
                let style = attr_of(root, ".mt-cover", "style");
                let back = style.split_once("url(").and_then(|s| s.1.split(')').next()).unwrap_or("");
                let cover = Some(attr_of(root, ".mt-cover img", "src")).filter(|c| !c.is_empty()).unwrap_or(back);
                let mut t = Title::new(self, url, &name, cover.trim_matches(['\'', '"']));
                t.about = first(root, ".mt-desc").map(words).unwrap_or_default();
                let file = url.rsplit('/').next().unwrap_or(url);
                let number: String = file.chars().take_while(char::is_ascii_digit).collect();
                let form = format!("news_id={number}");
                let api = "https://manga.in.ua/engine/ajax/controller.php?mod=mgchapters";
                let d = json(web, api, Send::Form(&form))?;
                t.chapters = list(&d["chapters"])
                    .map(|c| Entry {
                        url: self.address(text(&c["link"])),
                        name: one_line(&format!("Том {} Розділ {} {}", any(&c["tom"]), any(&c["num"]), plain(text(&c["name"])))),
                        group: one_line(&plain(text(&c["team"]))),
                        found: 0,
                    })
                    .collect();
                t
            }
            Site::HoneyManga => {
                let d = json(web, &format!("{HONEY_API}/manga/{url}"), Send::Nothing)?;
                let mut t = honey_title(&d);
                t.about = text(&d["description"]).to_string();
                for page in 1..50 {
                    let api = format!("{HONEY_API}/v3/comics/{url}/chapters?sortOrder=ASC&page={page}&pageSize=1000");
                    let d = json(web, &api, Send::Nothing)?;
                    // Paid chapters cannot be read here.
                    t.chapters.extend(list(&d["data"]).filter(|c| c["isMonetized"] != true).map(honey_chapter));
                    if page * 1000 >= d["total"].as_u64().unwrap_or(0) {
                        break;
                    }
                }
                t
            }
            Site::Zenko => {
                let id = url.rsplit('/').next().unwrap_or(url);
                let d = json(web, &format!("{ZENKO_API}/titles/{id}"), Send::Nothing)?;
                let mut t = zenko_title(&d);
                t.about = text(&d["description"]).to_string();
                let d = json(web, &format!("{ZENKO_API}/titles/{id}/chapters"), Send::Nothing)?;
                let mut chapters: Vec<_> = list(&d).map(|c| zenko_chapter(c, id)).collect();
                chapters.sort_by(|a, b| a.0.total_cmp(&b.0));
                t.chapters = chapters.into_iter().map(|c| c.1).collect();
                t
            }
            Site::MangaKatana => {
                let d = html(web, &self.absolute(url))?;
                let root = d.root_element();
                let name = first(root, "h1.heading").map(words).ok_or("The site has changed, cannot read it")?;
                let mut t = Title::new(self, url, &name, attr_of(root, ".cover img", "src"));
                t.about = first(root, ".summary > p").map(words).unwrap_or_default();
                let links = select(root, "tr .chapter a").into_iter().rev();
                t.chapters = links
                    .map(|a| Entry { url: self.address(attr(a, "href")), name: words(a), ..Entry::default() })
                    .collect();
                t
            }
            Site::Mangatown => {
                let d = html(web, &self.absolute(url))?;
                let root = d.root_element();
                let name = first(root, "h1").map(words).ok_or("The site has changed, cannot read it")?;
                let mut t = Title::new(self, url, &name, attr_of(root, ".detail_info img", "src"));
                let about = first(root, "#show").map(words).unwrap_or_default();
                t.about = about.trim_end_matches("HIDE").trim().to_string();
                for item in select(root, "ul.chapter_list > li").into_iter().rev() {
                    let Some(a) = first(item, "a") else { continue };
                    let text = words(a);
                    // "Dandadan 12" says nothing new on Dandadan's own page.
                    let number = text.strip_prefix(&t.name).map_or(text.as_str(), str::trim);
                    let mut name = if number.starts_with(|c: char| c.is_ascii_digit()) {
                        format!("Chapter {number}")
                    } else {
                        text.clone()
                    };
                    for extra in select(item, "span:not(.time):not(.new)") {
                        name = format!("{name} {}", words(extra));
                    }
                    let name = one_line(&name);
                    t.chapters.push(Entry { url: self.address(attr(a, "href")), name, ..Entry::default() });
                }
                t
            }
            Site::WeebCentral => {
                let d = html(web, &self.absolute(url))?;
                let root = d.root_element();
                let parts = select(root, "section[x-data] > section");
                let name = parts.get(1).and_then(|s| first(*s, "h1")).map(words);
                let name = name.ok_or("The site has changed, cannot read it")?;
                let cover = parts.first().map(|s| central_cover(*s)).unwrap_or_default();
                let mut t = Title::new(self, url, &name, &cover);
                // The list item whose heading says "Description".
                for li in select(root, "li") {
                    if first(li, "strong").is_some_and(|s| words(s).contains("Description")) {
                        t.about = first(li, "p").map(words).unwrap_or_default();
                        break;
                    }
                }
                let id = url.split('/').filter(|p| !p.is_empty()).nth(1).unwrap_or_default();
                let d = html(web, &format!("https://weebcentral.com/series/{id}/full-chapter-list"))?;
                // Newest first on the site.
                for a in select(d.root_element(), "div[x-data] > a").into_iter().rev() {
                    let Some(name) = first(a, "span.grow > span").map(words) else { continue };
                    let official = select(a, "img").iter().any(|i| attr(*i, "src").to_lowercase().contains("official"));
                    let group = if official { "Official" } else { "" }.to_string();
                    t.chapters.push(Entry { url: self.address(attr(a, "href")), name, group, ..Entry::default() });
                }
                t
            }
        };
        title.url = self.address(url);
        title.about = one_line(&title.about).chars().take(2000).collect();
        let mut seen = std::collections::HashSet::new();
        title.chapters.retain(|c| !c.url.is_empty() && seen.insert(c.url.clone()));
        if title.chapters.is_empty() {
            return Err("The site lists no chapters, perhaps at the publisher's request".into());
        }
        Ok(title)
    }

    pub fn pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<Remote>, String> {
        let referer = self.referer();
        let images: Vec<String> = match self {
            Site::MangaInUa => {
                let d = html(web, &self.absolute(chapter))?;
                let images = select(d.root_element(), ".rd-pages img");
                images.iter().map(|i| i.attr("data-src").unwrap_or(attr(*i, "src")).to_string()).collect()
            }
            Site::HoneyManga => {
                let d = json(web, &format!("{HONEY_API}/v3/chapters/{chapter}/frames"), Send::Nothing)?;
                let mut frames: Vec<&Value> = list(&d).collect();
                frames.sort_by_key(|f| f["frameIndex"].as_i64());
                let address = |f: &&Value| format!("{HONEY_IMAGES}{}", text(&f["dataUrl"]).trim_start_matches("public-resources"));
                frames.iter().map(address).collect()
            }
            Site::Zenko => {
                let id = chapter.rsplit('/').next().unwrap_or(chapter);
                let d = json(web, &format!("{ZENKO_API}/chapters/{id}"), Send::Nothing)?;
                let mut pages: Vec<&Value> = list(&d["pages"]).collect();
                pages.sort_by_key(|p| p["order"].as_i64());
                pages.iter().map(|p| format!("{ZENKO_IMAGES}/{}", text(&p["content"]))).collect()
            }
            Site::MangaKatana => katana_images(&web.text(&self.absolute(chapter), Send::Nothing)?),
            Site::Mangatown => {
                let d = html(web, &self.absolute(chapter))?;
                let root = d.root_element();
                // The same list is there twice, above and below the page.
                let lists = select(root, ".page_select select");
                let options = lists.first().map(|l| select(*l, "option")).unwrap_or_default();
                let wrapped: Vec<Remote> = options
                    .iter()
                    .map(|o| attr(*o, "value"))
                    .filter(|v| !v.contains("featured"))
                    .map(|v| Remote { url: self.absolute(v), referer: referer.clone(), wrapped: true })
                    .collect();
                if !wrapped.is_empty() {
                    return Ok(wrapped);
                }
                select(root, "#viewer img").iter().map(|i| attr(*i, "src").to_string()).collect()
            }
            Site::WeebCentral => {
                let url = format!("{}/images?is_prev=False&reading_style=long_strip", self.absolute(chapter));
                let d = html(web, &url)?;
                let images = select(d.root_element(), "section > img");
                images.iter().map(|i| attr(*i, "src")).filter(|s| !s.contains("broken_image")).map(str::to_string).collect()
            }
        };
        let images = images.iter().filter(|u| !u.is_empty());
        let pages: Vec<Remote> =
            images.map(|u| Remote { url: self.absolute(u), referer: referer.clone(), wrapped: false }).collect();
        if pages.is_empty() { Err("The site shows no pages here".into()) } else { Ok(pages) }
    }
}

impl Remote {
    pub fn fetch(&self, web: &dyn Web, stale: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
        if !self.wrapped {
            return web.fetch(&self.url, Send::Nothing, &self.referer, stale);
        }
        let page = web.fetch(&self.url, Send::Nothing, &self.referer, stale)?;
        let page = Html::parse_document(&String::from_utf8_lossy(&page));
        let image = attr_of(page.root_element(), "#viewer img", "src");
        if image.is_empty() {
            return Err("The site shows no page here".into());
        }
        web.fetch(&Site::Mangatown.absolute(image), Send::Nothing, &self.referer, stale)
    }
}

/// The larger of the cover pictures inside `e`.
fn central_cover(e: ElementRef) -> String {
    match first(e, "source") {
        Some(s) => attr(s, "srcset").replace("/small/", "/normal/"),
        None => attr_of(e, "img", "src").to_string(),
    }
}

fn honey_title(d: &Value) -> Title {
    let cover = format!("{HONEY_IMAGES}/{}", text(&d["posterId"]));
    Title::new(Site::HoneyManga, text(&d["id"]), text(&d["title"]), &cover)
}

fn honey_chapter(c: &Value) -> Entry {
    let part = match c["subChapterNum"].as_i64().unwrap_or(0) {
        0 => String::new(),
        n => format!(".{n}"),
    };
    let name = text(&c["title"]).trim();
    let empty = matches!(name, "" | "-" | "--" | "title" | "Title") || name.to_lowercase().contains("розділ");
    let name = if empty { "" } else { name };
    let name = format!("Том {} - Розділ {}{part} {name}", any(&c["volume"]), any(&c["chapterNum"]));
    Entry { url: text(&c["id"]).to_string(), name: one_line(&name), ..Entry::default() }
}

fn zenko_title(d: &Value) -> Title {
    let cover = format!("{ZENKO_IMAGES}/{}", text(&d["coverImg"]));
    Title::new(Site::Zenko, &format!("/titles/{}", any(&d["id"])), text(&d["name"]), &cover)
}

/// With a number to sort by: volume first, then chapter.
fn zenko_chapter(c: &Value, title: &str) -> (f64, Entry) {
    let parts: Vec<&str> = text(&c["name"]).split(ZENKO_GAP).map(str::trim).collect();
    let (volume, number, name) = match parts[..] {
        [v, n, name, ..] => (v, n, name),
        [v, n] => (v, n, ""),
        [name] => ("", "", name),
        [] => ("", "", ""),
    };
    let mut full = Vec::new();
    if !volume.is_empty() {
        full.push(format!("Том {volume}"));
    }
    if !number.is_empty() {
        full.push(format!("Розділ {number}{}", if name.is_empty() { "" } else { ":" }));
    }
    full.push(name.to_string());
    let value = |s: &str| s.parse::<f64>().unwrap_or(0.0);
    let entry = Entry {
        url: format!("/titles/{title}/{}", any(&c["id"])),
        name: one_line(&full.join(" ")),
        group: one_line(text(&c["publisher"]["name"])),
        found: 0,
    };
    (value(volume) * 1e6 + value(number), entry)
}

/// The images are in a script, as an array whose name changes all the time:
/// `attr('data-src', name[...])`. Another array is a decoy.
fn katana_images(page: &str) -> Vec<String> {
    for (i, mark) in page.match_indices("data-src") {
        let rest = page[i + mark.len()..].trim_start_matches(['\'', '"']);
        let Some(rest) = rest.strip_prefix(',') else { continue };
        let name: String = rest.trim_start().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        let start = format!("var {name}=[");
        let Some(at) = page.find(&start).filter(|_| !name.is_empty()) else { continue };
        let array = &page[at + start.len()..];
        let array = &array[..array.find(']').unwrap_or(0)];
        return array.split('\'').skip(1).step_by(2).map(str::to_string).collect();
    }
    Vec::new()
}

// ---- Reading replies ---------------------------------------------------

fn json(web: &dyn Web, url: &str, body: Send) -> Result<Value, String> {
    serde_json::from_str(&web.text(url, body)?).map_err(|_| "The site has changed, cannot read it".into())
}

fn html(web: &dyn Web, url: &str) -> Result<Html, String> {
    Ok(Html::parse_document(&web.text(url, Send::Nothing)?))
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// Text or a number.
fn any(v: &Value) -> String {
    v.as_str().map_or_else(|| if v.is_null() { String::new() } else { v.to_string() }, str::to_string)
}

fn select<'a>(e: ElementRef<'a>, what: &str) -> Vec<ElementRef<'a>> {
    Selector::parse(what).map(|s| e.select(&s).collect()).unwrap_or_default()
}

fn first<'a>(e: ElementRef<'a>, what: &str) -> Option<ElementRef<'a>> {
    e.select(&Selector::parse(what).ok()?).next()
}

fn attr<'a>(e: ElementRef<'a>, name: &str) -> &'a str {
    e.value().attr(name).unwrap_or("")
}

fn attr_of<'a>(e: ElementRef<'a>, what: &str, name: &str) -> &'a str {
    first(e, what).map_or("", |e| attr(e, name))
}

fn words(e: ElementRef) -> String {
    one_line(&e.text().collect::<Vec<_>>().join(" "))
}

/// Text that may hold escapes such as `&amp;`.
fn plain(s: &str) -> String {
    if s.contains('&') { words(Html::parse_fragment(s).root_element()) } else { s.to_string() }
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_of_all_versions_are_equal() {
        let s = Site::HoneyManga;
        assert_eq!(s.address("https://honey-manga.com.ua/read/c-1/t-2"), "c-1");
        assert_eq!(s.address("https://honey-manga.com.ua/book/t-2"), s.address("t-2"));
        let s = Site::MangaInUa;
        assert_eq!(s.address("https://manga.in.ua/chapters/1-a.html"), "/chapters/1-a.html");
        assert_eq!(s.id("/chapters/1-a.html"), PathBuf::from("online:manga.in.ua/chapters/1-a.html"));
        // Made by Mihon for this very address.
        assert_eq!(s.hashes("", "/chapters/1-a.html")[0].len(), 6);
    }

    #[test]
    fn finds_the_real_array() {
        let page = "var ab=['x/0.jpg',];var cd=['y/0.jpg','y/1.jpg',];$('#a').attr('data-src', cd[i]); <img data-src=\"#\">";
        assert_eq!(katana_images(page), ["y/0.jpg", "y/1.jpg"]);
        assert!(katana_images("<img data-src=\"#\">").is_empty());
    }

    #[test]
    fn zenko_names() {
        let c = json!({"id": 5, "name": format!("2{ZENKO_GAP}10.5{ZENKO_GAP}Дощ"), "publisher": {"name": "Т"}});
        let (order, e) = zenko_chapter(&c, "7");
        assert_eq!((order, e.name.as_str(), e.url.as_str()), (2000010.5, "Том 2 Розділ 10.5: Дощ", "/titles/7/5"));
    }
}
