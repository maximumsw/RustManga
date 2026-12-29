//! Online sources. What to ask each site for is taken from the Mihon
//! extensions of the Keiyoushi project (Apache License 2.0).

use crate::web::{escape, host, Send, Web};
use scraper::{ElementRef, Html, Selector};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{LazyLock, RwLock};

mod extra;
mod more;
pub mod servers;
mod sites;

/// A site, by its place among those the app knows of.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Site(u16);

impl std::fmt::Debug for Site {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// How a site is read. Lists of sites name the engine of each site; the app
/// itself names no site.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Engine {
    MangaInUa,
    HoneyManga,
    Zenko,
    MangaKatana,
    Mangatown,
    WeebCentral,
    /// The WordPress theme "Madara".
    Madara,
    /// The WordPress theme "MangaReader" by Themesia.
    Themesia,
    /// Sites made by Iken, which have their data at `api.` and the domain.
    Iken,
    /// The second version of Keyoapp's sites.
    Keyoapp,
    /// Has titles in all languages; each is a site of its own in lists.
    MangaDex,
    /// ReadManga and its sister sites.
    GroupLe,
    MangaWorld,
    Komiku,
    TruyenQQ,
    DgManga,
    /// The theme "ZeistManga" for blogs on Blogger.
    Zeist,
    /// Sites with the scripts of Yiimanga.
    Yii,
    /// Copies of Madara with chapters at `/api/comics`.
    Zin,
    /// UzayManga and its sister sites.
    Uzay,
    /// Readers of scanlators made with PizzaReader.
    Pizza,
    Faust,
    ComixTopia,
    UaManga,
    LibGroup,
    Desu,
    MangaPill,
    Tcb,
    FoolSlide,
    MangaBox,
    Mmrcms,
    Guya,
    Webtoons,
    Komga,
    Kavita,
}

impl Engine {
    /// As lists of sites name it.
    pub fn code(self) -> &'static str {
        match self {
            Engine::Madara => "madara",
            Engine::Themesia => "mangathemesia",
            Engine::Iken => "iken",
            Engine::Keyoapp => "keyoapp",
            Engine::MangaInUa => "mangainua",
            Engine::HoneyManga => "honeymanga",
            Engine::Zenko => "zenko",
            Engine::MangaKatana => "mangakatana",
            Engine::Mangatown => "mangatown",
            Engine::WeebCentral => "weebcentral",
            Engine::MangaDex => "mangadex",
            Engine::GroupLe => "grouple",
            Engine::MangaWorld => "mangaworld",
            Engine::Komiku => "komiku",
            Engine::TruyenQQ => "truyenqq",
            Engine::DgManga => "dgmanga",
            Engine::Zeist => "zeistmanga",
            Engine::Yii => "yiimanga",
            Engine::Zin => "zinmangaart",
            Engine::Uzay => "uzaymanga",
            Engine::Pizza => "pizzareader",
            Engine::Faust => "faust",
            Engine::ComixTopia => "comixtopia",
            Engine::UaManga => "uamanga",
            Engine::LibGroup => "libgroup",
            Engine::Desu => "desu",
            Engine::MangaPill => "mangapill",
            Engine::Tcb => "tcbscans",
            Engine::FoolSlide => "foolslide",
            Engine::MangaBox => "mangabox",
            Engine::Mmrcms => "mmrcms",
            Engine::Guya => "guya",
            Engine::Webtoons => "webtoons",
            Engine::Komga => "komga",
            Engine::Kavita => "kavita",
        }
    }

    const ALL: [Engine; 35] = [
        Engine::MangaInUa,
        Engine::HoneyManga,
        Engine::Zenko,
        Engine::MangaKatana,
        Engine::Mangatown,
        Engine::WeebCentral,
        Engine::Madara,
        Engine::Themesia,
        Engine::Iken,
        Engine::Keyoapp,
        Engine::MangaDex,
        Engine::GroupLe,
        Engine::MangaWorld,
        Engine::Komiku,
        Engine::TruyenQQ,
        Engine::DgManga,
        Engine::Zeist,
        Engine::Yii,
        Engine::Zin,
        Engine::Uzay,
        Engine::Pizza,
        Engine::Faust,
        Engine::ComixTopia,
        Engine::UaManga,
        Engine::LibGroup,
        Engine::Desu,
        Engine::MangaPill,
        Engine::Tcb,
        Engine::FoolSlide,
        Engine::MangaBox,
        Engine::Mmrcms,
        Engine::Guya,
        Engine::Webtoons,
        Engine::Komga,
        Engine::Kavita,
    ];

    pub(crate) fn parse(code: &str) -> Option<Engine> {
        Engine::ALL.into_iter().find(|e| e.code() == code)
    }

    /// Whether this is one of the sites that once came with the app.
    pub fn single(self) -> bool {
        use Engine::*;
        matches!(self, MangaInUa | HoneyManga | Zenko | MangaKatana | Mangatown | WeebCentral)
    }

    /// Whether this reads one site, not all that are made with something.
    pub(crate) fn alone(self) -> bool {
        use Engine::*;
        self.single() || matches!(self, MangaDex | Komiku | TruyenQQ | DgManga | Faust | ComixTopia | UaManga | Desu | MangaPill | Tcb | Webtoons)
    }

    /// The folder titles are in, where the site does not say otherwise; for
    /// blogs, the label of chapters.
    fn path(self) -> &'static str {
        match self {
            Engine::Zeist => "Chapter",
            // These have none, unless the list gives it.
            Engine::FoolSlide | Engine::Mmrcms | Engine::LibGroup => "",
            _ => "manga",
        }
    }

    /// Whether one address has a site for each language.
    pub(crate) fn by_language(self) -> bool {
        matches!(self, Engine::MangaDex | Engine::Webtoons)
    }
}

/// What the app knows about a site.
#[derive(Clone, PartialEq, Debug)]
pub struct Info {
    pub name: String,
    /// Language code, as Mihon gives it.
    pub lang: String,
    /// Tells sites apart: the domain, with the language where a domain has
    /// a site for each.
    pub id: String,
    /// Address of the home page, without a slash at the end.
    pub home: String,
    pub engine: Engine,
    /// Folder of the titles, for engines that need it.
    pub path: String,
    /// Address of the list this came from.
    pub repo: String,
    /// Other addresses the engine needs, such as `api` or `images`.
    pub urls: BTreeMap<String, String>,
    /// Seconds to wait between requests, if the site asks for more than usual.
    pub pause: u64,
    /// Number of the site's Mihon extension, where the name does not give it.
    pub mihon: Option<u64>,
    /// Only for adults.
    pub adult: bool,
}

/// Every site known, in the order they became known. Entries are never
/// removed, so that a `Site` always stays valid; a changed one is replaced.
/// None comes with the app: all are read from lists of sites.
static SITES: LazyLock<RwLock<Vec<&'static Info>>> = LazyLock::new(RwLock::default);

/// Reads a list of sites:
/// `{"sites": [{"name", "lang", "url", "engine", "path"?, "urls"?, "pause"?, "id"?, "adult"?, "key"?}]}`,
/// where `key` is the domain the site had before it moved.
/// Sites this app cannot read are left out.
pub fn parse_list(text: &str, repo: &str) -> Result<Vec<Info>, String> {
    let wrong = || "This is not a list of sites for this app".to_string();
    let v: Value = serde_json::from_str(text).map_err(|_| wrong())?;
    let sites = v["sites"].as_array().ok_or_else(wrong)?;
    let plain = |s: &str| !s.is_empty() && !s.contains(['\t', '\n', '\r']) && s.len() < 200;
    let mut out = Vec::new();
    for s in sites {
        let (name, lang, home) = (one_line(text_of(&s["name"])), text_of(&s["lang"]), text_of(&s["url"]).trim_end_matches('/'));
        let Some(engine) = Engine::parse(text_of(&s["engine"])) else { continue };
        let web = home.starts_with("https://") || home.starts_with("http://");
        if !web || !plain(&name) || !plain(lang) || !plain(home) || host(home).is_empty() {
            continue;
        }
        let path = text_of(&s["path"]).trim_matches('/');
        let path = if path.is_empty() || !plain(path) { engine.path() } else { path };
        let (lang, repo) = (lang.to_lowercase(), repo.to_string());
        // Addresses within the site start at its root.
        let scheme = if home.starts_with("http://") { "http" } else { "https" };
        // A server of one's own may be in a folder.
        let own = matches!(engine, Engine::Komga | Engine::Kavita);
        let home = if own { home.to_string() } else { format!("{scheme}://{}", host(home)) };
        let mut urls = BTreeMap::new();
        for (key, url) in s["urls"].as_object().into_iter().flatten() {
            let url = text_of(url).trim_end_matches('/');
            // Longer than others, as one may hold a key.
            let fits = url.len() < 500 && !url.contains(char::is_whitespace);
            if plain(key) && fits && url.starts_with("https://") {
                urls.insert(key.clone(), url.to_string());
            }
        }
        let pause = s["pause"].as_u64().unwrap_or(0).min(10);
        let id = if engine.by_language() { format!("{}-{lang}", host(&home)) } else { host(&home).to_string() };
        let id = Some(text_of(&s["key"])).filter(|k| plain(k) && !k.contains(['/', ' '])).map_or(id, str::to_string);
        out.push(Info { adult: s["adult"] == true, id, name, lang, home, engine, path: path.to_string(), repo, urls, pause, mihon: s["id"].as_u64() });
    }
    Ok(out)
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
    /// Every site known, from all lists.
    pub fn all() -> Vec<Site> {
        (0..SITES.read().unwrap().len() as u16).map(Site).collect()
    }

    pub fn info(self) -> &'static Info {
        SITES.read().unwrap()[self.0 as usize]
    }

    /// Makes a site known, or updates what is known about it.
    pub fn add(info: Info) -> Site {
        if info.pause > 0 {
            crate::web::set_pause(host(&info.home), std::time::Duration::from_secs(info.pause));
        }
        let mut all = SITES.write().unwrap();
        match all.iter().position(|a| a.id == info.id) {
            Some(i) if *all[i] == info => Site(i as u16),
            Some(i) => {
                all[i] = Box::leak(Box::new(info));
                Site(i as u16)
            }
            None => {
                all.push(Box::leak(Box::new(info)));
                Site(all.len() as u16 - 1)
            }
        }
    }

    /// Place among the sites known, which stays the same while the app runs.
    pub fn index(self) -> usize {
        self.0 as usize
    }

    /// Another address of the site that its list gives, or its home page.
    pub fn url(self, key: &str) -> &'static str {
        let info = self.info();
        info.urls.get(key).unwrap_or(&info.home)
    }

    pub fn engine(self) -> Engine {
        self.info().engine
    }

    /// As Mihon names it.
    pub fn name(self) -> &'static str {
        &self.info().name
    }

    pub fn language(self) -> &'static str {
        language(&self.info().lang)
    }

    /// Name of the folder that Mihon keeps downloads from here in.
    pub fn folder(self) -> String {
        let name = format!("{} ({})", self.name(), self.info().lang.to_uppercase());
        name.chars().map(|c| if "\"*/:<>?\\|".contains(c) || c.is_control() { '_' } else { c }).collect()
    }

    /// See `Info::id`.
    pub fn domain(self) -> &'static str {
        &self.info().id
    }

    /// The site whose Mihon extension has this number.
    pub fn by_mihon_id(id: u64) -> Option<Site> {
        Site::all().into_iter().find(|s| s.mihon_id() == id)
    }

    pub fn by_name(name: &str) -> Option<Site> {
        Site::all().into_iter().find(|s| s.name().eq_ignore_ascii_case(name))
    }

    pub fn by_domain(domain: &str) -> Option<Site> {
        Site::all().into_iter().find(|s| s.domain() == domain)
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
        if self.engine() == Engine::GroupLe {
            // Mihon adds the number of the reader.
            return path.split(['?', '#']).next().unwrap_or(path).to_string();
        }
        if self.engine() == Engine::HoneyManga {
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
        let mut forms = vec![self.mihon_urls(title, chapter).1, chapter.to_string()];
        if self.engine() == Engine::HoneyManga {
            // New downloads have the bare number.
            forms.swap(0, 1);
        }
        forms.iter().map(|f| format!("{:x}", md5::compute(f))[..6].to_string()).collect()
    }

    /// The number Mihon knows the site's extension by.
    pub fn mihon_id(self) -> u64 {
        if let Some(id) = self.info().mihon {
            return id;
        }
        // Lists are read in small letters, Mihon has "pt-BR" and "zh-Hans".
        let lang = match self.info().lang.split_once('-') {
            Some((l, r)) if r.len() == 2 => format!("{l}-{}", r.to_uppercase()),
            Some((l, r)) if r.is_char_boundary(1) => format!("{l}-{}{}", r[..1].to_uppercase(), &r[1..]),
            _ => self.info().lang.clone(),
        };
        let hash = md5::compute(format!("{}/{lang}/1", self.name().to_lowercase()));
        u64::from_be_bytes(hash.0[..8].try_into().unwrap()) & (u64::MAX >> 1)
    }

    /// Addresses of a title and of a chapter as Mihon's extension has them.
    pub fn mihon_urls(self, title: &str, chapter: &str) -> (String, String) {
        if matches!(self.engine(), Engine::Zin | Engine::UaManga) {
            let last = |s: &str| s.rsplit('/').next().unwrap_or(s).to_string();
            return (last(title), last(chapter));
        }
        if self.engine() == Engine::HoneyManga {
            let home = &self.info().home;
            return (format!("{home}/book/{title}"), format!("{home}/read/{chapter}/{title}"));
        }
        (title.to_string(), chapter.to_string())
    }

    /// Sent along with requests for images, which some sites insist on.
    pub fn referer(self) -> String {
        format!("{}/", self.info().home)
    }

    fn absolute(self, url: &str) -> String {
        if url.is_empty() || url.contains("://") {
            url.to_string()
        } else if url.starts_with("//") {
            format!("https:{url}")
        } else {
            format!("{}/{}", self.info().home, url.trim_start_matches('/'))
        }
    }

    /// Titles matching `query`; without one, those with the `latest` chapters
    /// or the popular ones. Pages count from 1.
    pub fn search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let query = query.trim();
        let latest = latest && query.is_empty();
        let q = escape(query);
        let (home, api, images) = (&self.info().home, self.url("api"), self.url("images"));
        match self.engine() {
            Engine::Madara => self.madara_search(web, query, latest, page),
            Engine::Themesia => self.themesia_search(web, query, latest, page),
            Engine::Iken => self.iken_search(web, query, latest, page),
            Engine::Keyoapp => self.keyoapp_search(web, query, latest, page),
            Engine::MangaDex => self.dex_search(web, query, latest, page),
            Engine::GroupLe => self.grouple_search(web, query, latest, page),
            Engine::MangaWorld => self.world_search(web, query, latest, page),
            Engine::Komiku => self.komiku_search(web, query, latest, page),
            Engine::TruyenQQ => self.qq_search(web, query, latest, page),
            Engine::DgManga => self.dg_search(web, query, latest, page),
            Engine::Zeist => self.zeist_search(web, query, latest, page),
            Engine::Yii => self.yii_search(web, query, latest, page),
            Engine::Zin => self.zin_search(web, query, latest, page),
            Engine::Uzay => self.uzay_search(web, query, latest, page),
            Engine::Pizza => self.pizza_search(web, query, latest, page),
            Engine::Faust => self.faust_search(web, query, latest, page),
            Engine::ComixTopia => self.comix_search(web, query, latest, page),
            Engine::UaManga => self.uam_search(web, query, latest, page),
            Engine::LibGroup => self.lib_search(web, query, latest, page),
            Engine::Desu => self.desu_search(web, query, latest, page),
            Engine::MangaPill => self.pill_search(web, query, latest, page),
            Engine::Tcb => self.tcb_search(web, query, latest, page),
            Engine::FoolSlide => self.slide_search(web, query, latest, page),
            Engine::MangaBox => self.box_search(web, query, latest, page),
            Engine::Mmrcms => self.mmr_search(web, query, latest, page),
            Engine::Guya => self.guya_search(web, query, latest, page),
            Engine::Webtoons => self.toons_search(web, query, latest, page),
            Engine::Komga => self.komga_search(web, query, latest, page),
            Engine::Kavita => self.kavita_search(web, query, latest, page),
            Engine::MangaInUa => {
                let url = format!("{home}/engine/ajax/mgsearch.php?mode=catalog&sort={}&page={page}&per=36&q={q}", if latest { "new" } else { "pop" });
                let d = json(web, &url, Send::Nothing)?;
                // Entries without a picture have been deleted.
                let titles = list(&d["items"])
                    .filter(|t| !text(&t["img"]).is_empty())
                    .map(|t| Title::new(self, text(&t["url"]), &plain(text(&t["name"])), text(&t["img"])));
                Ok(Found { titles: titles.collect(), more: (page as u64) < d["pages"].as_u64().unwrap_or(1) })
            }
            Engine::HoneyManga => {
                let (d, more) = if query.is_empty() {
                    let body = json!({"page": page, "pageSize": 30, "sort": {"sortBy": if latest { "lastUpdated" } else { "likes" }, "sortOrder": "DESC"}});
                    let d = json(web, &format!("{api}/v2/manga/cursor-list"), Send::Json(&body.to_string()))?;
                    let more = d["cursorNext"].as_object().is_some_and(|c| !c.is_empty());
                    (d["data"].clone(), more)
                } else if query.chars().count() < 3 {
                    return Err("This site needs at least 3 letters".into());
                } else {
                    let url = format!("{}/v2/manga/pattern?query={q}", self.url("search"));
                    (json(web, &url, Send::Nothing)?, false)
                };
                let titles = list(&d).filter(|t| text(&t["type"]) != "Новела").map(|t| honey_title(t, self, images));
                Ok(Found { titles: titles.collect(), more })
            }
            Engine::Zenko => {
                if query.chars().count() == 1 {
                    return Err("This site needs at least 2 letters".into());
                }
                let offset = (page - 1) * 30;
                let sort = if latest { "lastChapterCreatedAt" } else { "viewsCount" };
                let mut url = format!("{api}/titles?limit=30&offset={offset}&sortBy={sort}&order=DESC");
                if !query.is_empty() {
                    url += &format!("&name={q}");
                }
                let d = json(web, &url, Send::Nothing)?;
                let titles = list(&d["data"]).filter(|t| text(&t["category"]) != "RANOBE").map(|t| zenko_title(t, self, images));
                Ok(Found { titles: titles.collect(), more: d["meta"]["hasNextPage"] == true })
            }
            Engine::MangaKatana => {
                let url = if latest {
                    format!("{home}/page/{page}")
                } else if query.is_empty() {
                    format!("{home}/manga/page/{page}")
                } else {
                    format!("{home}/page/{page}?search={q}&search_by=book_name")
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
            Engine::Mangatown => {
                let url = if latest {
                    format!("{home}/latest/{page}.htm")
                } else if query.is_empty() {
                    format!("{home}/directory/0-0-0-0-0-0/{page}.htm")
                } else {
                    format!("{home}/search?page={page}&name={q}")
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
            Engine::WeebCentral => {
                let sort = if latest { "Latest%20Updates" } else if query.is_empty() { "Popularity" } else { "Best%20Match" };
                // The site reads these as separators.
                let text: String = query.chars().map(|c| if "!#:(),-".contains(c) { ' ' } else { c }).collect();
                let url = format!(
                    "{home}/search/data?text={}&sort={sort}&order=Descending&official=Any&anime=Any&adult=Any&display_mode=Full%20Display&limit=32&offset={}",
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
        let (home, api, images) = (&self.info().home, self.url("api"), self.url("images"));
        let mut title = match self.engine() {
            Engine::Madara => self.madara_title(web, url)?,
            Engine::Themesia => self.themesia_title(web, url)?,
            Engine::Iken => self.iken_title(web, url)?,
            Engine::Keyoapp => self.keyoapp_title(web, url)?,
            Engine::MangaDex => self.dex_title(web, url)?,
            Engine::GroupLe => self.grouple_title(web, url)?,
            Engine::MangaWorld => self.world_title(web, url)?,
            Engine::Komiku => self.komiku_title(web, url)?,
            Engine::TruyenQQ => self.qq_title(web, url)?,
            Engine::DgManga => self.dg_title(web, url)?,
            Engine::Zeist => self.zeist_title(web, url)?,
            Engine::Yii => self.yii_title(web, url)?,
            Engine::Zin => self.zin_title(web, url)?,
            Engine::Uzay => self.uzay_title(web, url)?,
            Engine::Pizza => self.pizza_title(web, url)?,
            Engine::Faust => self.faust_title(web, url)?,
            Engine::ComixTopia => self.comix_title(web, url)?,
            Engine::UaManga => self.uam_title(web, url)?,
            Engine::LibGroup => self.lib_title(web, url)?,
            Engine::Desu => self.desu_title(web, url)?,
            Engine::MangaPill => self.pill_title(web, url)?,
            Engine::Tcb => self.tcb_title(web, url)?,
            Engine::FoolSlide => self.slide_title(web, url)?,
            Engine::MangaBox => self.box_title(web, url)?,
            Engine::Mmrcms => self.mmr_title(web, url)?,
            Engine::Guya => self.guya_title(web, url)?,
            Engine::Webtoons => self.toons_title(web, url)?,
            Engine::Komga => self.komga_title(web, url)?,
            Engine::Kavita => self.kavita_title(web, url)?,
            Engine::MangaInUa => {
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
                let d = json(web, &format!("{home}/engine/ajax/controller.php?mod=mgchapters"), Send::Form(&form))?;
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
            Engine::HoneyManga => {
                let d = json(web, &format!("{api}/manga/{url}"), Send::Nothing)?;
                let mut t = honey_title(&d, self, images);
                t.about = text(&d["description"]).to_string();
                for page in 1..50 {
                    let address = format!("{api}/v3/comics/{url}/chapters?sortOrder=ASC&page={page}&pageSize=1000");
                    let d = json(web, &address, Send::Nothing)?;
                    // Paid chapters cannot be read here.
                    t.chapters.extend(list(&d["data"]).filter(|c| c["isMonetized"] != true).map(honey_chapter));
                    if page * 1000 >= d["total"].as_u64().unwrap_or(0) {
                        break;
                    }
                }
                t
            }
            Engine::Zenko => {
                let id = url.rsplit('/').next().unwrap_or(url);
                let d = json(web, &format!("{api}/titles/{id}"), Send::Nothing)?;
                let mut t = zenko_title(&d, self, images);
                t.about = text(&d["description"]).to_string();
                let d = json(web, &format!("{api}/titles/{id}/chapters"), Send::Nothing)?;
                let mut chapters: Vec<_> = list(&d).map(|c| zenko_chapter(c, id)).collect();
                chapters.sort_by(|a, b| a.0.total_cmp(&b.0));
                t.chapters = chapters.into_iter().map(|c| c.1).collect();
                t
            }
            Engine::MangaKatana => {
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
            Engine::Mangatown => {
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
            Engine::WeebCentral => {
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
                let d = html(web, &format!("{home}/series/{id}/full-chapter-list"))?;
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
        let (api, storage) = (self.url("api"), self.url("images"));
        let images: Vec<String> = match self.engine() {
            Engine::Madara => self.madara_pages(web, chapter)?,
            Engine::Themesia => self.themesia_pages(web, chapter)?,
            Engine::Iken => self.iken_pages(web, chapter)?,
            Engine::MangaDex => self.dex_pages(web, chapter)?,
            Engine::GroupLe => self.grouple_pages(web, chapter)?,
            Engine::MangaWorld => self.world_pages(web, chapter)?,
            Engine::Komiku => self.komiku_pages(web, chapter)?,
            Engine::TruyenQQ => self.qq_pages(web, chapter)?,
            Engine::DgManga => self.dg_pages(web, chapter)?,
            Engine::Zeist => self.zeist_pages(web, chapter)?,
            Engine::Yii => self.yii_pages(web, chapter)?,
            Engine::Zin => self.zin_pages(web, chapter)?,
            Engine::Uzay => self.uzay_pages(web, chapter)?,
            Engine::Pizza => self.pizza_pages(web, chapter)?,
            Engine::Faust => self.faust_pages(web, chapter)?,
            Engine::ComixTopia => self.comix_pages(web, chapter)?,
            Engine::UaManga => self.uam_pages(web, chapter)?,
            Engine::LibGroup => self.lib_pages(web, chapter)?,
            Engine::Desu => self.desu_pages(web, chapter)?,
            Engine::FoolSlide => self.slide_pages(web, chapter)?,
            Engine::MangaBox => self.box_pages(web, chapter)?,
            Engine::Mmrcms => self.mmr_pages(web, chapter)?,
            Engine::Guya => self.guya_pages(web, chapter)?,
            Engine::Webtoons => self.toons_pages(web, chapter)?,
            Engine::Komga => self.komga_pages(web, chapter)?,
            Engine::Kavita => self.kavita_pages(web, chapter)?,
            Engine::MangaPill | Engine::Tcb => self.picture_pages(web, chapter)?,
            Engine::Keyoapp => {
                let d = html(web, &self.absolute(chapter))?;
                select(d.root_element(), "#strip-reader img.reader-page").into_iter().map(image).collect()
            }
            Engine::MangaInUa => {
                let d = html(web, &self.absolute(chapter))?;
                let images = select(d.root_element(), ".rd-pages img");
                images.iter().map(|i| i.attr("data-src").unwrap_or(attr(*i, "src")).to_string()).collect()
            }
            Engine::HoneyManga => {
                let d = json(web, &format!("{api}/v3/chapters/{chapter}/frames"), Send::Nothing)?;
                let mut frames: Vec<&Value> = list(&d).collect();
                frames.sort_by_key(|f| f["frameIndex"].as_i64());
                let address = |f: &&Value| format!("{storage}{}", text(&f["dataUrl"]).trim_start_matches("public-resources"));
                frames.iter().map(address).collect()
            }
            Engine::Zenko => {
                let id = chapter.rsplit('/').next().unwrap_or(chapter);
                let d = json(web, &format!("{api}/chapters/{id}"), Send::Nothing)?;
                let mut pages: Vec<&Value> = list(&d["pages"]).collect();
                pages.sort_by_key(|p| p["order"].as_i64());
                pages.iter().map(|p| format!("{storage}/{}", text(&p["content"]))).collect()
            }
            Engine::MangaKatana => katana_images(&web.text(&self.absolute(chapter), Send::Nothing)?),
            Engine::Mangatown => {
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
            Engine::WeebCentral => {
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

// ---- Engines --------------------------------------------------------------
// After the Madara and MangaThemesia themes of the Keiyoushi project.

/// What WordPress pages list titles with, for both themes.
const MADARA_CARDS: &str = "div.page-item-detail, .manga__item, .c-tabs-item__content";
const MADARA_PAGES: &str = "div.page-break, li.blocks-gallery-item, .reading-content .text-left";
const THEMESIA_CARDS: &str = ".utao .uta .imgu, .listupd .bs .bsx, .listo .bs .bsx";
const MADARA_PER_PAGE: usize = 20;

impl Site {
    fn madara_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let home = &self.info().home;
        let mut form = vec![
            ("action", "madara_load_more".to_string()),
            ("page", (page - 1).to_string()),
            ("template", "madara-core/content/content-archive".into()),
            ("vars[paged]", "1".into()),
            ("vars[template]", "archive".into()),
            ("vars[posts_per_page]", MADARA_PER_PAGE.to_string()),
            ("vars[post_type]", "wp-manga".into()),
            ("vars[post_status]", "publish".into()),
            ("vars[manga_archives_item_layout]", "big_thumbnail".into()),
            // Novels cannot be read here.
            ("vars[meta_query][0][key]", "_wp_manga_chapter_type".into()),
            ("vars[meta_query][0][value]", "manga".into()),
        ];
        if query.is_empty() {
            form.push(("vars[orderby]", "meta_value_num".into()));
            form.push(("vars[meta_key]", if latest { "_latest_update" } else { "_wp_manga_views" }.into()));
            form.push(("vars[order]", "DESC".into()));
        } else {
            form.push(("vars[s]", query.to_string()));
        }
        let body: Vec<String> = form.iter().map(|(k, v)| format!("{}={}", escape(k), escape(v))).collect();
        let ajax = web.text(&format!("{home}/wp-admin/admin-ajax.php"), Send::Form(&body.join("&")));
        if let Ok(page_html) = &ajax {
            let titles = self.madara_cards(&Html::parse_document(page_html));
            if !titles.is_empty() || page > 1 {
                return Ok(Found { more: titles.len() >= MADARA_PER_PAGE, titles });
            }
        }
        // Sites that turned the above off still have the ordinary pages.
        let url = if query.is_empty() {
            format!("{home}/{}/page/{page}/?m_orderby={}", self.info().path, if latest { "latest" } else { "views" })
        } else {
            format!("{home}/page/{page}/?s={}&post_type=wp-manga", escape(query))
        };
        let d = html(web, &url)?;
        let more = first(d.root_element(), ".nav-previous, nav.navigation-ajax, a.nextpostslink, .wp-pagenavi a.next").is_some();
        Ok(Found { titles: self.madara_cards(&d), more })
    }

    fn madara_cards(self, d: &Html) -> Vec<Title> {
        let mut titles: Vec<Title> = Vec::new();
        for card in select(d.root_element(), MADARA_CARDS) {
            let Some(a) = first(card, ".post-title a") else { continue };
            let cover = first(card, "img").map(image).unwrap_or_default();
            let t = Title::new(self, attr(a, "href"), &words(a), &cover);
            if !t.url.is_empty() && !t.name.is_empty() && !titles.iter().any(|o| o.url == t.url) {
                titles.push(t);
            }
        }
        titles
    }

    fn madara_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let address = self.absolute(url);
        let d = html(web, &address)?;
        let root = d.root_element();
        let name = first(root, "div.post-title h3, div.post-title h1, #manga-title > h1").map(own_words);
        let name = name.filter(|n| !n.is_empty()).ok_or("The site has changed, cannot read it")?;
        let cover = first(root, "div.summary_image img").map(image).map(|c| full_size(&c)).unwrap_or_default();
        let mut t = Title::new(self, url, &name, &cover);
        let about = "div.description-summary div.summary__content, div.summary_content div.post-content_item > h5 + div, div.summary_content div.manga-excerpt";
        t.about = first(root, about).map(words).unwrap_or_default();
        let mut chapters = madara_chapters(root);
        // Most sites send the chapters separately.
        if chapters.is_empty() {
            let ajax = format!("{}/ajax/chapters/", address.trim_end_matches('/'));
            if let Ok(h) = web.text(&ajax, Send::Form("")) {
                chapters = madara_chapters(Html::parse_document(&h).root_element());
            }
        }
        if chapters.is_empty() {
            if let Some(id) = madara_id(root) {
                let form = format!("action=manga_get_chapters&manga={}", escape(&id));
                let h = web.text(&format!("{}/wp-admin/admin-ajax.php", self.info().home), Send::Form(&form))?;
                chapters = madara_chapters(Html::parse_document(&h).root_element());
            }
        }
        // Newest first on the site.
        t.chapters = chapters.into_iter().rev().map(|(u, name)| Entry { url: self.address(&u), name, ..Entry::default() }).collect();
        Ok(t)
    }

    fn madara_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let url = self.absolute(chapter);
        let mut d = html(web, &url)?;
        // One page at a time, unless asked for all.
        if first(d.root_element(), "#single-pager").is_some() {
            d = html(web, &format!("{url}{}style=list", if url.contains('?') { '&' } else { '?' }))?;
        }
        let root = d.root_element();
        if first(root, "#chapter-protector-data").is_some() {
            return Err("This site hides its pages in a way this app cannot read yet".into());
        }
        let mut images: Vec<String> = Vec::new();
        for block in select(root, MADARA_PAGES) {
            if let Some(src) = first(block, "img").map(image).filter(|s| !s.is_empty() && !images.contains(s)) {
                images.push(src);
            }
        }
        if images.is_empty() && first(root, ".content-blocked.login-required").is_some() {
            return Err("The site lets only its members read this".into());
        }
        Ok(images)
    }

    fn themesia_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let base = format!("{}/{}/", self.info().home, self.info().path);
        // WordPress's own search, as some sites ignore the theme's.
        let url = if query.is_empty() {
            format!("{base}?page={page}&order={}", if latest { "update" } else { "popular" })
        } else {
            format!("{}/page/{page}/?s={}", self.info().home, escape(query))
        };
        let d = html(web, &url)?;
        let mut titles: Vec<Title> = Vec::new();
        for card in select(d.root_element(), THEMESIA_CARDS) {
            let Some(a) = first(card, "a") else { continue };
            let name = Some(attr(a, "title").to_string()).filter(|n| !n.trim().is_empty());
            let name = name.or_else(|| first(card, ".tt").map(words)).unwrap_or_else(|| words(a));
            let cover = first(card, "img").map(image).unwrap_or_default();
            let t = Title::new(self, attr(a, "href"), &name, &cover);
            if !t.url.is_empty() && !t.name.is_empty() && !titles.iter().any(|o| o.url == t.url) {
                titles.push(t);
            }
        }
        let more = first(d.root_element(), "div.pagination .next, div.hpage .r, a.next.page-numbers").is_some();
        Ok(Found { titles, more })
    }

    fn themesia_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let d = html(web, &self.absolute(url))?;
        let root = d.root_element();
        let part = first(root, "div.bigcontent, div.animefull, div.main-info, div.postbody").unwrap_or(root);
        let name = first(part, ".entry-title, .ts-breadcrumb li:last-child span").map(words);
        let name = name.filter(|n| !n.is_empty()).ok_or("The site has changed, cannot read it")?;
        let cover = first(part, ".infomanga > div[itemprop=image] img, .thumb img").map(image).unwrap_or_default();
        let mut t = Title::new(self, url, &name, &cover);
        t.about = first(part, ".desc, .entry-content[itemprop=description]").map(words).unwrap_or_default();
        // Newest first on the site.
        for item in select(root, "div.bxcl li, div.cl li, #chapterlist li").into_iter().rev() {
            // Chapters that have to be paid for first.
            if first(item, "a[data-bs-target], a[data-coin], .locked-badge").is_some() {
                continue;
            }
            let Some(a) = first(item, "a") else { continue };
            let name = first(item, ".lch a, .chapternum").map(words).filter(|n| !n.is_empty()).unwrap_or_else(|| words(a));
            t.chapters.push(Entry { url: self.address(attr(a, "href")), name, ..Entry::default() });
        }
        Ok(t)
    }

    fn themesia_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let page = web.text(&self.absolute(chapter), Send::Nothing)?;
        let d = Html::parse_document(&page);
        let root = d.root_element();
        let mut images: Vec<String> = Vec::new();
        for img in select(root, "div#readerarea img") {
            let src = image(img);
            if !src.is_empty() && !images.contains(&src) {
                images.push(src);
            }
        }
        if !images.is_empty() {
            return Ok(images);
        }
        // Many sites have a script put the pages in: `ts_reader.run({..."images":[...]})`,
        // sometimes written out in base64.
        let coded = select(root, "script").into_iter().map(|s| attr(s, "src")).find_map(|s| s.strip_prefix("data:text/javascript;base64,"));
        let script = coded.and_then(base64).map(|b| String::from_utf8_lossy(&b).into_owned());
        Ok(image_array(script.as_deref().unwrap_or(&page)))
    }
}

const IKEN_PER_PAGE: u64 = 18;

impl Site {
    fn iken_api(self) -> String {
        self.info().home.replacen("://", "://api.", 1)
    }

    fn iken_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let url = format!(
            "{}/api/query?perPage={IKEN_PER_PAGE}&searchTerm={}&page={page}&orderBy={}",
            self.iken_api(),
            escape(query),
            if latest { "lastChapterAddedAt" } else { "totalViews" }
        );
        let d = json(web, &url, Send::Nothing)?;
        let titles = list(&d["posts"]).filter(|t| t["isNovel"] != true).map(|t| self.iken_title_of(t)).collect();
        let more = d["totalCount"].as_u64().unwrap_or(0) > page as u64 * IKEN_PER_PAGE;
        Ok(Found { titles, more })
    }

    /// Addresses are `slug#id`, as in Mihon.
    fn iken_title_of(self, t: &Value) -> Title {
        let url = format!("{}#{}", text(&t["slug"]), any(&t["id"]));
        Title::new(self, &url, text(&t["postTitle"]), text(&t["featuredImage"]))
    }

    fn iken_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let slug = url.split('#').next().unwrap_or(url);
        let d = json(web, &format!("{}/api/post?postSlug={}", self.iken_api(), escape(slug)), Send::Nothing)?;
        let post = &d["post"];
        if text(&post["slug"]).is_empty() {
            return Err("The site has changed, cannot read it".into());
        }
        if post["isNovel"] == true {
            return Err("This is a novel, which this app cannot show".into());
        }
        let mut t = self.iken_title_of(post);
        t.about = plain(text(&post["postContent"]));
        let mut chapters: Vec<Value> = list(&post["chapters"]).cloned().collect();
        // Long lists come separately.
        if d["totalChapterCount"].as_u64().is_some_and(|n| n as usize > chapters.len()) {
            let all = json(web, &format!("{}/api/chapters?postId={}", self.iken_api(), any(&post["id"])), Send::Nothing)?;
            chapters = list(&all["post"]["chapters"]).cloned().collect();
        }
        // Chapters that have to be paid for, or wait for a date.
        let free = |c: &&Value| c["isLocked"] != true && c["isTimeLocked"] != true && c["isAccessible"] != false;
        let mut chapters: Vec<&Value> = chapters.iter().filter(free).collect();
        chapters.sort_by(|a, b| a["number"].as_f64().unwrap_or(0.0).total_cmp(&b["number"].as_f64().unwrap_or(0.0)));
        t.chapters = chapters
            .iter()
            .map(|c| {
                let title = text(&c["title"]).trim();
                let name = if title.is_empty() { format!("Chapter {}", any(&c["number"])) } else { format!("Chapter {} - {title}", any(&c["number"])) };
                let url = format!("/series/{slug}/{}#{}", text(&c["slug"]), any(&c["id"]));
                Entry { url, name: one_line(&name), ..Entry::default() }
            })
            .collect();
        Ok(t)
    }

    fn iken_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let id = chapter.rsplit('#').next().unwrap_or_default();
        let d = json(web, &format!("{}/api/chapter?chapterId={}", self.iken_api(), escape(id)), Send::Nothing)?;
        let c = &d["chapter"];
        if c["isLockedByCoins"] == true || c["isShortLinkLocked"] == true || c["isPermanentlyLocked"] == true {
            return Err("The site wants this chapter paid for".into());
        }
        let mut images: Vec<&Value> = list(&c["images"]).collect();
        images.sort_by_key(|i| i["order"].as_i64().unwrap_or(i64::MAX));
        Ok(images.iter().map(|i| text(&i["url"]).replace(' ', "%20")).collect())
    }
}

/// What Keyoapp marks novels with.
const KEYOAPP_NOVEL: &str = r#"[data-type="novel" i], [aria-label="novel" i]"#;

impl Site {
    fn keyoapp_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let home = &self.info().home;
        if latest {
            let d = html(web, &format!("{home}/?_ajax=recent-chapters&page={page}"))?;
            let root = d.root_element();
            let cards = select(root, "article.ru-card").into_iter().filter(|c| first(*c, KEYOAPP_NOVEL).is_none());
            let titles = cards.filter_map(|c| {
                let a = first(c, "h2.ru-title > a")?;
                Some(Title::new(self, attr(a, "href"), &words(a), &first(c, "img.ru-cover-img").map(image).unwrap_or_default()))
            });
            let more = first(root, "button[aria-label^=Next]:not([disabled])").is_some();
            return Ok(Found { titles: titles.collect(), more });
        }
        let ask = if query.is_empty() { "sort=popular".to_string() } else { format!("q={}", escape(query)) };
        let d = json(web, &format!("{home}/?_ajax=search&{ask}&offset={}", (page - 1) * 20), Send::Nothing)?;
        let cards = Html::parse_fragment(text(&d["html"]));
        let mut titles: Vec<Title> = Vec::new();
        for a in select(cards.root_element(), "a.group[href]") {
            let novel = attr(a, "data-type").eq_ignore_ascii_case("novel") || first(a, KEYOAPP_NOVEL).is_some();
            let Some(name) = first(a, "h2").map(words).filter(|n| !novel && !n.is_empty()) else { continue };
            let cover = first(a, "img").map(image).unwrap_or_default();
            titles.push(Title::new(self, attr(a, "href"), &name, &cover));
        }
        Ok(Found { titles, more: d["has_more"] == true })
    }

    fn keyoapp_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let d = html(web, &self.absolute(url))?;
        let root = d.root_element();
        let name = first(root, "h1").map(words).filter(|n| !n.is_empty()).ok_or("The site has changed, cannot read it")?;
        let cover = attr_of(root, "meta[property='og:image']", "content");
        let mut t = Title::new(self, url, &name, cover);
        t.about = first(root, "#series-desc").map(words).unwrap_or_default();
        let slug = attr_of(root, "[data-series-slug]", "data-series-slug");
        let slug = if slug.is_empty() { url.trim_matches('/').rsplit('/').next().unwrap_or_default() } else { slug };
        let d = json(web, &format!("{}/?_chapters_html=1&series_slug={}", self.info().home, escape(slug)), Send::Nothing)?;
        let rows = Html::parse_fragment(text(&d["rows_html"]));
        // Newest first on the site; chapters that cost coins are left out.
        for a in select(rows.root_element(), "a.chapter-row[href]").into_iter().rev() {
            if attr(a, "data-ch-locked") == "1" {
                continue;
            }
            let label = attr(a, "data-ch-label").trim();
            let name = if label.is_empty() { words(a) } else { one_line(label) };
            t.chapters.push(Entry { url: self.address(attr(a, "href")), name, ..Entry::default() });
        }
        Ok(t)
    }
}

/// Chapter addresses and names of a Madara page, newest first.
fn madara_chapters(root: ElementRef) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for item in select(root, "li.wp-manga-chapter") {
        let Some(a) = first(item, "a") else { continue };
        let href = attr(a, "href").trim();
        if href.is_empty() || href.starts_with('#') || href.starts_with("javascript") || out.iter().any(|c| c.0 == href) {
            continue;
        }
        out.push((href.to_string(), words(a)));
    }
    out
}

/// The number WordPress knows a Madara title by.
fn madara_id(root: ElementRef) -> Option<String> {
    let found = [
        ("[id^=manga-chapters-holder]", "data-id"),
        ("input.rating-post-id", "value"),
        ("a[data-post]", "data-post"),
        ("#manga-reading-nav-head[data-id]", "data-id"),
    ];
    found.iter().map(|(what, name)| attr_of(root, what, name).trim()).find(|v| !v.is_empty()).map(str::to_string)
}

/// The address of a picture, which pages that load pictures late keep aside.
fn image(e: ElementRef) -> String {
    for name in ["data-src", "data-lazy-src", "data-lzl-src", "data-cfsrc", "data-manga-src"] {
        if let Some(v) = e.value().attr(name).map(str::trim).filter(|v| !v.is_empty()) {
            return v.to_string();
        }
    }
    if let Some(set) = e.value().attr("srcset").filter(|s| !s.trim().is_empty()) {
        // The widest of "a.jpg 300w, b.jpg 600w".
        let size = |d: &str| d.trim_end_matches(['w', 'x']).parse::<f32>().unwrap_or(0.0);
        let options = set.split(", ").filter_map(|o| {
            let mut parts = o.split_whitespace();
            Some((parts.next()?, parts.next().map_or(0.0, size)))
        });
        if let Some((url, _)) = options.max_by(|a, b| a.1.total_cmp(&b.1)) {
            return url.to_string();
        }
    }
    attr(e, "src").trim().to_string()
}

/// The picture WordPress made a smaller copy from: "a-193x278.jpg" is "a.jpg".
fn full_size(url: &str) -> String {
    let Some((stem, ext)) = url.rsplit_once('.') else { return url.to_string() };
    let Some((name, size)) = stem.rsplit_once('-') else { return url.to_string() };
    let numbers = size.split_once('x').filter(|(w, h)| {
        let digits = |s: &str| !s.is_empty() && s.len() < 5 && s.bytes().all(|b| b.is_ascii_digit());
        digits(w) && digits(h)
    });
    if numbers.is_some() && ext.len() <= 4 && !ext.contains('/') { format!("{name}.{ext}") } else { url.to_string() }
}

/// A list of pictures in a script: `"images": ["a.jpg", ...]`.
fn image_array(script: &str) -> Vec<String> {
    for key in ["\"images\"", "'images'", "images", "imageUrls"] {
        for (i, _) in script.match_indices(key) {
            let rest = script[i + key.len()..].trim_start_matches(['"', '\'']).trim_start();
            let Some(rest) = rest.strip_prefix([':', '=']).map(str::trim_start) else { continue };
            if !rest.starts_with('[') {
                continue;
            }
            let Some(end) = rest.find(']') else { continue };
            if let Ok(list) = serde_json::from_str::<Vec<String>>(&rest[..=end]) {
                if !list.is_empty() {
                    return list;
                }
            }
        }
    }
    Vec::new()
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    };
    let (mut out, mut bits, mut n) = (Vec::new(), 0u32, 0);
    for c in text.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        bits = bits << 6 | value(c)? as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    Some(out)
}

/// Text of an element without that of the elements inside it, such as badges.
fn own_words(e: ElementRef) -> String {
    let own: Vec<&str> = e.children().filter_map(|c| c.value().as_text().map(|t| &**t)).collect();
    let text = one_line(&own.join(" "));
    if text.is_empty() { words(e) } else { text }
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
        // Relative to the site, whose home the referer is.
        let image = match image {
            i if i.contains("://") => i.to_string(),
            i if i.starts_with("//") => format!("https:{i}"),
            i => format!("{}/{}", self.referer.trim_end_matches('/'), i.trim_start_matches('/')),
        };
        web.fetch(&image, Send::Nothing, &self.referer, stale)
    }
}

/// The larger of the cover pictures inside `e`.
fn central_cover(e: ElementRef) -> String {
    match first(e, "source") {
        Some(s) => attr(s, "srcset").replace("/small/", "/normal/"),
        None => attr_of(e, "img", "src").to_string(),
    }
}

fn honey_title(d: &Value, site: Site, images: &str) -> Title {
    let cover = format!("{images}/{}", text(&d["posterId"]));
    Title::new(site, text(&d["id"]), text(&d["title"]), &cover)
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

fn zenko_title(d: &Value, site: Site, images: &str) -> Title {
    let cover = format!("{images}/{}", text(&d["coverImg"]));
    Title::new(site, &format!("/titles/{}", any(&d["id"])), text(&d["name"]), &cover)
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

fn language(code: &str) -> &'static str {
    match code {
        "uk" => "Ukrainian",
        "en" => "English",
        "ru" => "Russian",
        "es" | "es-419" => "Spanish",
        "pt" | "pt-br" => "Portuguese",
        "fr" => "French",
        "id" => "Indonesian",
        "it" => "Italian",
        "pl" => "Polish",
        "tr" => "Turkish",
        "ar" => "Arabic",
        "de" => "German",
        "ja" => "Japanese",
        "ko" => "Korean",
        "zh" | "zh-hans" | "zh-hant" => "Chinese",
        "vi" => "Vietnamese",
        "th" => "Thai",
        "he" => "Hebrew",
        "ro" => "Romanian",
        "ka" => "Georgian",
        "bg" => "Bulgarian",
        "be" => "Belarusian",
        "hi" => "Hindi",
        "af" => "Afrikaans",
        "sq" => "Albanian",
        "az" => "Azerbaijani",
        "eu" => "Basque",
        "bn" => "Bengali",
        "my" => "Burmese",
        "ca" => "Catalan",
        "cv" => "Chuvash",
        "hr" => "Croatian",
        "cs" => "Czech",
        "da" => "Danish",
        "nl" => "Dutch",
        "eo" => "Esperanto",
        "et" => "Estonian",
        "fil" => "Filipino",
        "fi" => "Finnish",
        "el" => "Greek",
        "hu" => "Hungarian",
        "ga" => "Irish",
        "jv" => "Javanese",
        "kk" => "Kazakh",
        "la" => "Latin",
        "lt" => "Lithuanian",
        "ms" => "Malay",
        "mn" => "Mongolian",
        "ne" => "Nepali",
        "no" => "Norwegian",
        "fa" => "Persian",
        "sr" => "Serbian",
        "sk" => "Slovak",
        "sv" => "Swedish",
        "ta" => "Tamil",
        "te" => "Telugu",
        "ur" => "Urdu",
        "uz" => "Uzbek",
        servers::OWN => "Your servers",
        _ => "Other",
    }
}

fn text_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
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

/// A site for tests, as a list would give it.
#[cfg(test)]
pub fn example(name: &str, lang: &str, home: &str, engine: &str) -> Site {
    let list = json!({"sites": [{"name": name, "lang": lang, "url": home, "engine": engine}]});
    Site::add(parse_list(&list.to_string(), "https://lists.example/sites.json").unwrap().remove(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_of_all_versions_are_equal() {
        let s = example("HoneyManga", "uk", "https://honey-manga.com.ua", "honeymanga");
        assert_eq!(s.address("https://honey-manga.com.ua/read/c-1/t-2"), "c-1");
        assert_eq!(s.address("https://honey-manga.com.ua/book/t-2"), s.address("t-2"));
        let s = example("MANGA/in/UA", "uk", "https://manga.in.ua", "mangainua");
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
    fn lists_of_sites() {
        assert_eq!(example("MANGA/in/UA", "uk", "https://manga.in.ua", "mangainua").folder(), "MANGA_in_UA (UK)");
        assert_eq!(example("Weeb Central", "en", "https://weebcentral.com", "weebcentral").folder(), "Weeb Central (EN)");
        let list = r#"{"sites":[{"name":" A\tB ","lang":"PT-BR","url":"https://a.example/x/","engine":"mangathemesia","path":"/comics/"},
            {"name":"Z","lang":"uk","url":"https://z.example","engine":"zenko","urls":{"api":"https://api.z.example/","images":"http://plain.example","bad\tkey":"https://x"}},
            {"name":"No engine","lang":"en","url":"https://b.example","engine":"apk"},{"name":"C","lang":"en","url":"ftp://c","engine":"madara"}]}"#;
        let sites = parse_list(list, "r").unwrap();
        assert_eq!(sites.len(), 2);
        let z = &sites[1];
        assert_eq!((z.engine, z.urls.len(), z.urls["api"].as_str()), (Engine::Zenko, 1, "https://api.z.example"));
        let z = Site::add(z.clone());
        assert_eq!((z.url("api"), z.url("images")), ("https://api.z.example", "https://z.example"));
        let a = &sites[0];
        assert_eq!((a.name.as_str(), a.lang.as_str(), a.home.as_str(), a.path.as_str()), ("A B", "pt-br", "https://a.example", "comics"));
        assert!(parse_list("[]", "").is_err());
        let site = Site::add(a.clone());
        assert_eq!((site.domain(), site.language(), Site::by_domain("a.example")), ("a.example", "Portuguese", Some(site)));
        assert_eq!(Site::add(Info { name: "New".into(), ..a.clone() }), site);
        assert_eq!(site.name(), "New");
        assert_eq!(site.absolute("https://a.example/comics/t/"), "https://a.example/comics/t/");
        assert_eq!(site.absolute(&site.address("https://a.example/comics/t/")), "https://a.example/comics/t/");
    }

    #[test]
    fn theme_pages() {
        let d = Html::parse_fragment(r#"<img data-src=" a.jpg "><img srcset="s.jpg 300w, l.jpg 900w, m.jpg 600w"><img src="b.jpg">"#);
        let found: Vec<String> = select(d.root_element(), "img").into_iter().map(image).collect();
        assert_eq!(found, ["a.jpg", "l.jpg", "b.jpg"]);
        assert_eq!(full_size("https://a/b/cover-193x278.jpg"), "https://a/b/cover.jpg");
        assert_eq!(full_size("https://a/b/one-piece.webp"), "https://a/b/one-piece.webp");
        let script = r#"ts_reader.run({"post_id":1,"sources":[{"source":"S","images":["https:\/\/a\/1.jpg","https:\/\/a\/2.jpg"]}]});"#;
        assert_eq!(image_array(script), ["https://a/1.jpg", "https://a/2.jpg"]);
        assert_eq!(base64("dHNfcmVhZGVyLnJ1bih7").unwrap(), b"ts_reader.run({");
        let page = Html::parse_fragment(r#"<h1 class="x">Name <span class="hot">HOT</span></h1>"#);
        assert_eq!(own_words(first(page.root_element(), "h1").unwrap()), "Name");
    }

    #[test]
    fn zenko_names() {
        let c = json!({"id": 5, "name": format!("2{ZENKO_GAP}10.5{ZENKO_GAP}Дощ"), "publisher": {"name": "Т"}});
        let (order, e) = zenko_chapter(&c, "7");
        assert_eq!((order, e.name.as_str(), e.url.as_str()), (2000010.5, "Том 2 Розділ 10.5: Дощ", "/titles/7/5"));
    }
}
