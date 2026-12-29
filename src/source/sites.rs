//! Engines of single sites and of scripts that several share. After the
//! extensions of the Keiyoushi project.

use super::*;

const CHANGED: &str = "The site has changed, cannot read it";
const MMRCMS_PER_PAGE: usize = 24;

impl Site {
    // ---- LibGroup ------------------------------------------------------

    /// The site's number, which one server for several sites tells them by.
    fn lib(self, web: &dyn Web, path: &str) -> Result<Value, String> {
        let url = format!("{}/api{path}", self.url("api"));
        let reply = web.fetch(&url, Send::With("Site-Id", &self.info().path), &self.referer(), &|| false)?;
        serde_json::from_slice(&reply).map_err(|_| CHANGED.into())
    }

    pub(super) fn lib_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let mut ask = format!("/manga?site_id[]={}&page={page}", self.info().path);
        if latest {
            ask += "&sort_by=last_chapter_at&sort_type=desc";
        } else if !query.is_empty() {
            ask += &format!("&q={}", escape(query));
        }
        let d = self.lib(web, &ask)?;
        let titles = list(&d["data"]).map(|t| self.lib_title_of(t)).collect();
        Ok(Found { titles, more: d["meta"]["has_next_page"] == true })
    }

    fn lib_title_of(self, t: &Value) -> Title {
        let name = [&t["rus_name"], &t["eng_name"], &t["name"]].map(text).into_iter().find(|n| !n.is_empty()).unwrap_or_default();
        Title::new(self, &format!("/{}", text(&t["slug_url"])), name, text(&t["cover"]["default"]))
    }

    pub(super) fn lib_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let slug = url.trim_matches('/');
        let d = self.lib(web, &format!("/manga/{slug}?fields[]=summary"))?;
        if text(&d["data"]["slug_url"]).is_empty() {
            return Err(CHANGED.into());
        }
        let mut t = self.lib_title_of(&d["data"]);
        lib_text(&d["data"]["summary"], &mut t.about);
        for c in list(&self.lib(web, &format!("/manga/{slug}/chapters"))?["data"]) {
            // One of the translations, which can be read without paying.
            let Some(b) = list(&c["branches"]).find(|b| b["restricted_view"]["is_open"] != false) else { continue };
            let (volume, number) = (any(&c["volume"]), any(&c["number"]));
            let branch = if b["branch_id"].is_null() { String::new() } else { format!("&branch_id={}", any(&b["branch_id"])) };
            let teams: Vec<&str> = list(&b["teams"]).map(|t| text(&t["name"])).collect();
            t.chapters.push(Entry {
                url: format!("/{slug}/chapter?{branch}&volume={volume}&number={number}"),
                name: one_line(&format!("Том {volume}. Глава {number} {}", text(&c["name"]))),
                group: one_line(&teams.join(", ")),
                found: 0,
            });
        }
        Ok(t)
    }

    pub(super) fn lib_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let servers = self.lib(web, "/constants?fields[]=imageServers")?;
        let mine = |s: &&Value| list(&s["site_ids"]).any(|n| any(n) == self.info().path);
        let server = list(&servers["data"]["imageServers"]).find(mine).map(|s| text(&s["url"])).ok_or(CHANGED)?;
        let d = self.lib(web, &format!("/manga{chapter}"))?;
        Ok(list(&d["data"]["pages"]).map(|p| format!("{server}{}", text(&p["url"]))).collect())
    }

    // ---- Desu ----------------------------------------------------------

    pub(super) fn desu_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let home = &self.info().home;
        let id = |a: ElementRef| {
            let link = attr(a, "href").trim_end_matches('/');
            format!("/{}", link.rsplit('.').next().unwrap_or(link))
        };
        if !query.is_empty() {
            let form = format!("q={}&type=manga&_xfToken=&_xfRequestUri=%2Fmanga%2F&_xfNoRedirect=1&_xfResponseType=json", escape(query));
            let d = json(web, &format!("{home}/manga/search/"), Send::Form(&form))?;
            let d = Html::parse_fragment(text(&d["templateHtml"]));
            let cards = select(d.root_element(), "li.AniMangaSearchCard").into_iter().filter_map(|c| {
                let name = first(c, ".AniMangaSearchCard__title")?;
                let cover = attr_of(c, "img.AniMangaSearchCard__cover", "src").replace("/x120/", "/preview/");
                Some(Title::new(self, &id(first(c, "a.AniMangaSearchCard__link")?), &words(name), &cover))
            });
            return Ok(Found { titles: cards.collect(), more: false });
        }
        let order = if latest { "updated" } else { "popular" };
        let d = html(web, &format!("{home}/manga/?page={page}&order_by={order}"))?;
        let root = d.root_element();
        let titles = select(root, "ol.memberList > li.memberListItem").into_iter().filter_map(|c| {
            let a = first(c, "h3 a")?;
            let name = first(c, "div.dimmed span").unwrap_or(a);
            Some(Title::new(self, &id(a), &words(name), &background(attr_of(c, "span.img", "style"))))
        });
        let titles = titles.collect();
        // "Страница 1 из 90"
        let counter = first(root, "span.pageNavHeader").map(words).unwrap_or_default();
        let numbers: Vec<usize> = counter.split(' ').filter_map(|n| n.parse().ok()).collect();
        Ok(Found { titles, more: matches!(numbers[..], [now, all] if now < all) })
    }

    pub(super) fn desu_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let api = format!("{}/api/manga{url}", self.info().home);
        let d = json(web, &api, Send::Nothing)?;
        let d = &d["manga"];
        let name = [&d["russian"], &d["name"]].map(text).into_iter().find(|n| !n.is_empty()).ok_or(CHANGED)?;
        let mut t = Title::new(self, url, name, text(&d["cover"]["preview"]));
        t.about = plain(text(&d["description"]));
        let chapters = json(web, &format!("{api}/chapters"), Send::Nothing)?;
        // Newest first on the site.
        let chapters: Vec<&Value> = list(&chapters["chapters"]).collect();
        for c in chapters.into_iter().rev().filter(|c| c["is_readable"] != false) {
            let name = format!("Том {}. Глава {} {}", any(&c["volume"]), any(&c["number"]), text(&c["title"]));
            t.chapters.push(Entry { url: format!("{url}/chapters/{}", any(&c["id"])), name: one_line(&name), ..Entry::default() });
        }
        Ok(t)
    }

    pub(super) fn desu_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let d = json(web, &format!("{}/api/manga{chapter}", self.info().home), Send::Nothing)?;
        Ok(list(&d["chapter"]["pages"]).map(|p| text(&p["url"]).to_string()).collect())
    }

    // ---- MangaPill -----------------------------------------------------

    pub(super) fn pill_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let home = &self.info().home;
        let url = match query {
            "" if latest => format!("{home}/chapters"),
            "" => home.clone(),
            q => format!("{home}/search?page={page}&q={}", escape(q)),
        };
        let d = html(web, &url)?;
        let root = d.root_element();
        let cards = select(root, ".grid > div:not([class])").into_iter().filter_map(|c| {
            let a = first(c, "a[href^='/manga/']")?;
            Some(Title::new(self, attr(a, "href"), &words(first(c, "div.line-clamp-2")?), &image(first(c, "img")?)))
        });
        // The home page has a title twice, by its new chapters.
        let mut seen = std::collections::HashSet::new();
        let titles = cards.filter(|t| seen.insert(t.url.clone())).collect();
        Ok(Found { titles, more: !query.is_empty() && first(root, "a.btn.btn-sm").is_some() })
    }

    pub(super) fn pill_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let d = html(web, &self.absolute(url))?;
        let root = d.root_element();
        let name = first(root, "h1").map(words).ok_or(CHANGED)?;
        let mut t = Title::new(self, url, &name, &first(root, "div.container img").map(image).unwrap_or_default());
        t.about = first(root, "div.container p.text--secondary").map(words).unwrap_or_default();
        t.chapters = oldest_first(select(root, "#chapters > div > a"));
        Ok(t)
    }

    // ---- TCB Scans -----------------------------------------------------

    pub(super) fn tcb_search(self, web: &dyn Web, query: &str, _: bool, _: usize) -> Result<Found, String> {
        let d = html(web, &format!("{}/projects", self.info().home))?;
        let cards = select(d.root_element(), "div.bg-card").into_iter().filter_map(|c| {
            let a = first(c, "a.text-white[href]")?;
            Some(Title::new(self, attr(a, "href"), &words(a), attr_of(c, "img", "src")))
        });
        let query = query.to_lowercase();
        Ok(Found { titles: cards.filter(|t| t.name.to_lowercase().contains(&query)).collect(), more: false })
    }

    pub(super) fn tcb_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let d = html(web, &self.absolute(url))?;
        let info = first(d.root_element(), "div.order-1").ok_or(CHANGED)?;
        let name = first(info, "h1").map(words).ok_or(CHANGED)?;
        let mut t = Title::new(self, url, &name, attr_of(info, "img", "src"));
        t.about = first(info, "p").map(words).unwrap_or_default();
        for a in select(d.root_element(), "div.grid a[href*='/chapters/']").into_iter().rev() {
            let (title, about) = (first(a, "div.font-bold").map(words).unwrap_or_default(), first(a, ".text-gray-500").map(words).unwrap_or_default());
            let title = title.strip_prefix(&name).unwrap_or(&title).trim();
            let name = if about.is_empty() { title.to_string() } else { format!("{title}: {about}") };
            t.chapters.push(Entry { url: self.address(attr(a, "href")), name, ..Entry::default() });
        }
        Ok(t)
    }

    /// Of a page that has nothing but the images in `picture` elements.
    pub(super) fn picture_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let d = html(web, &self.absolute(chapter))?;
        Ok(select(d.root_element(), "picture img, .image-container img").into_iter().map(image).collect())
    }

    // ---- FoolSlide -----------------------------------------------------

    pub(super) fn slide_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let base = self.within("");
        let d = if query.is_empty() {
            html(web, &format!("{base}/{}/{page}/", if latest { "latest" } else { "directory" }))?
        } else {
            Html::parse_document(&web.text(&format!("{base}/search/"), Send::Form(&format!("search={}", escape(query))))?)
        };
        let root = d.root_element();
        let cards = select(root, "div.group, div.series_element").into_iter().filter_map(|c| {
            let a = first(c, "a[title][href*='/series/']")?;
            Some(Title::new(self, attr(a, "href"), &words(a), &attr_of(c, "img", "src").replace("/thumb_", "/")))
        });
        let titles = cards.collect();
        Ok(Found { titles, more: query.is_empty() && first(root, "div.next").is_some() })
    }

    pub(super) fn slide_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let d = Html::parse_document(&web.text(&self.absolute(url), Send::Form("adult=true"))?);
        let root = d.root_element();
        let name = first(root, "title").map(words).ok_or(CHANGED)?;
        let name = name.rsplit_once(" :: ").map_or(name.as_str(), |n| n.0);
        let mut t = Title::new(self, url, name, attr_of(root, "div.thumbnail img, table.thumb img", "src"));
        let about = first(root, "div.info, div.info_comic").map(words).unwrap_or_default();
        // "Author : … Synopsis : …"
        let labels = ["Synopsis :", "Description :", "Descripción :", "Trama :"];
        t.about = labels.iter().find_map(|l| about.split_once(l)).map_or(about.as_str(), |a| a.1).into();
        for c in select(root, "div.element").into_iter().rev() {
            let Some(a) = first(c, "a[title][href*='/read/']") else { continue };
            let group = first(c, "div.meta_r a").map(words).unwrap_or_default();
            t.chapters.push(Entry { url: self.address(attr(a, "href")), name: words(a), group, found: 0 });
        }
        Ok(t)
    }

    pub(super) fn slide_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let page = web.text(&self.absolute(chapter), Send::Form("adult=true"))?;
        let start = page.find("var pages = ").ok_or(CHANGED)? + "var pages = ".len();
        let pages = serde_json::Deserializer::from_str(&page[start..]).into_iter::<Value>().next();
        let pages = pages.and_then(Result::ok).ok_or(CHANGED)?;
        Ok(list(&pages).map(|p| text(&p["url"]).to_string()).collect())
    }

    /// Address of something in the site's folder, if it has one.
    fn within(self, path: &str) -> String {
        let info = self.info();
        let folder = if info.path.is_empty() { String::new() } else { format!("/{}", info.path) };
        format!("{}{folder}{path}", info.home)
    }

    // ---- MangaBox ------------------------------------------------------

    pub(super) fn box_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let home = &self.info().home;
        let page = if query.is_empty() {
            web.text(&format!("{home}/manga-list/{}?page={page}", if latest { "latest-manga" } else { "hot-manga" }), Send::Nothing)
        } else {
            match web.text(&format!("{home}/search?q={}&page={page}", escape(query)), Send::Nothing) {
                // Sites that still have the older look.
                Err(e) if e == crate::web::GONE => {
                    let words: String = query.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
                    let words = words.split_whitespace().collect::<Vec<_>>().join("_");
                    web.text(&format!("{home}/search/story/{}?page={page}", escape(&words)), Send::Nothing)
                }
                other => other,
            }
        };
        let d = Html::parse_document(&page?);
        let root = d.root_element();
        let cards = "div.grid > div.group, .list-truyen-item-wrap, .list-comic-item-wrap, .panel_story_list .story_item";
        let titles = select(root, cards).into_iter().filter_map(|c| {
            let a = first(c, "h3 a")?;
            Some(Title::new(self, attr(a, "href"), &words(a), attr_of(c, "img", "src")))
        });
        let titles = titles.collect();
        let next = "nav[aria-label=Pagination] a[aria-label*=Next], .page_select + a[href]:not(.page_last), a.page-select + a:not(.page-last)";
        let next = first(root, next).is_some() || select(root, "nav[aria-label=Pagination] a").iter().any(|a| words(*a).contains("Next"));
        Ok(Found { titles, more: next })
    }

    pub(super) fn box_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let slug = url.trim_end_matches('/').rsplit('/').next().unwrap_or(url);
        let d = html(web, &self.absolute(url))?;
        let root = d.root_element();
        let info = first(root, "div.manga-info-top, div.panel-story-info").unwrap_or(root);
        let name = first(info, "h1, h2").map(words).ok_or(CHANGED)?;
        let cover = format!("div.manga-info-pic img, span.info-image img, img[alt='{}']", name.replace(['\'', '\\'], ""));
        let mut t = Title::new(self, url, &name, attr_of(root, &cover, "src"));
        t.about = first(root, "div.prose-summary, div#noidungm, div#panel-story-info-description, div#contentBox").map(words).unwrap_or_default();
        let d = json(web, &format!("{}/api/manga/{slug}/chapters?limit=-1", self.info().home), Send::Nothing)?;
        let chapters: Vec<&Value> = list(&d["data"]["chapters"]).collect();
        for c in chapters.into_iter().rev() {
            t.chapters.push(Entry {
                url: format!("/manga/{slug}/{}", text(&c["chapter_slug"])),
                name: one_line(text(&c["chapter_name"])),
                ..Entry::default()
            });
        }
        Ok(t)
    }

    pub(super) fn box_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let page = web.text(&self.absolute(chapter), Send::Nothing)?;
        let array = |name: &str| -> Vec<String> {
            let rest = page.split_once(name).and_then(|p| p.1.split_once('['));
            let array = rest.and_then(|r| r.1.split_once(']')).map(|r| format!("[{}]", r.0));
            array.and_then(|a| serde_json::from_str(&a).ok()).unwrap_or_default()
        };
        let (servers, images) = (array("cdns ="), array("chapterImages ="));
        if let (Some(server), false) = (servers.first(), images.is_empty()) {
            return Ok(images.iter().map(|i| format!("{}/{}", server.trim_end_matches('/'), i.trim_start_matches('/'))).collect());
        }
        let d = Html::parse_document(&page);
        let images = select(d.root_element(), "div[data-page] > img, div.container-chapter-reader > img");
        Ok(images.into_iter().map(image).collect())
    }

    // ---- My Manga Reader CMS -------------------------------------------

    pub(super) fn mmr_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let home = &self.info().home;
        let cover = |url: &str, given: &str| {
            let slug = url.trim_end_matches('/').rsplit('/').next().unwrap_or(url);
            let none = given.is_empty() || given.ends_with("no-image.png");
            if none { format!("{home}/uploads/manga/{slug}/cover/cover_250x350.jpg") } else { given.to_string() }
        };
        if !query.is_empty() {
            let d = json(web, &format!("{home}/search?query={}", escape(query)), Send::Nothing)?;
            let all: Vec<&Value> = list(&d["suggestions"]).collect();
            let part = all.iter().skip((page - 1) * MMRCMS_PER_PAGE).take(MMRCMS_PER_PAGE);
            let titles = part.map(|s| {
                let url = self.within(&format!("/{}", text(&s["data"])));
                Title::new(self, &url, &plain(text(&s["value"])), &cover(&url, ""))
            });
            return Ok(Found { titles: titles.collect(), more: all.len() > page * MMRCMS_PER_PAGE });
        }
        let url = if latest { format!("{home}/latest-release?page={page}") } else { format!("{home}/filterList?page={page}&sortBy=views&asc=false") };
        let d = html(web, &url)?;
        let root = d.root_element();
        let cards = select(root, "div.media, div.chapter-container, div.mangalist div.manga-item").into_iter().filter_map(|c| {
            let a = first(c, ".media-heading a, .manga-heading a")?;
            let url = attr(a, "href");
            Some(Title::new(self, url, &words(a), &cover(url, &first(c, "img").map(image).unwrap_or_default())))
        });
        let mut seen = std::collections::HashSet::new();
        let titles = cards.filter(|t| seen.insert(t.url.clone())).collect();
        Ok(Found { titles, more: first(root, ".pagination a[rel=next]").is_some() })
    }

    pub(super) fn mmr_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let d = html(web, &self.absolute(url))?;
        let root = d.root_element();
        let name = first(root, ".listmanga-header, .widget-title, .panel-heading").map(words).ok_or(CHANGED)?;
        let mut t = Title::new(self, url, &name, &first(root, ".row img.img-responsive").map(image).unwrap_or_default());
        t.about = first(root, ".row .well p, .row .well").map(words).unwrap_or_default();
        for c in select(root, "ul.chapters > li:not(.btn)").into_iter().rev() {
            let Some(line) = first(c, ".chapter-title-rtl") else { continue };
            let full = words(line);
            // "One Piece 1234 : Chapter 1234"
            let short = full.strip_prefix(&name).unwrap_or(&full).trim().trim_end_matches(':').trim();
            t.chapters.push(Entry { url: self.address(attr_of(line, "a", "href")), name: short.replace(" : ", ": "), ..Entry::default() });
        }
        Ok(t)
    }

    pub(super) fn mmr_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let d = html(web, &self.absolute(chapter))?;
        let images = select(d.root_element(), "#all > img.img-responsive").into_iter().map(image);
        // Google's own pages for its files refuse to show them elsewhere.
        let direct = |u: String| match u.split_once("drive.google.com/uc?").and_then(|u| u.1.split('&').find_map(|p| p.strip_prefix("id="))) {
            Some(id) => format!("https://lh3.googleusercontent.com/d/{id}"),
            None => u.trim().to_string(),
        };
        Ok(images.map(direct).collect())
    }

    // ---- Guya ----------------------------------------------------------

    pub(super) fn guya_search(self, web: &dyn Web, query: &str, latest: bool, _: usize) -> Result<Found, String> {
        let d = json(web, &format!("{}/api/get_all_series/", self.info().home), Send::Nothing)?;
        let query = query.to_lowercase();
        let all = d.as_object().ok_or(CHANGED)?;
        let mut all: Vec<_> = all.iter().filter(|(name, _)| name.to_lowercase().contains(&query)).collect();
        if latest {
            all.sort_by_key(|(_, s)| std::cmp::Reverse(s["last_updated"].as_i64()));
        }
        let titles = all.into_iter().map(|(name, s)| Title::new(self, text(&s["slug"]), name, text(&s["cover"])));
        Ok(Found { titles: titles.collect(), more: false })
    }

    pub(super) fn guya_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let d = json(web, &format!("{}/api/series/{url}/", self.info().home), Send::Nothing)?;
        let mut t = Title::new(self, url, text(&d["title"]), text(&d["cover"]));
        t.about = words(Html::parse_fragment(text(&d["description"])).root_element());
        let mut chapters: Vec<(&String, &Value)> = d["chapters"].as_object().ok_or(CHANGED)?.iter().collect();
        chapters.sort_by(|a, b| a.0.parse::<f64>().unwrap_or(0.0).total_cmp(&b.0.parse().unwrap_or(0.0)));
        for (number, c) in chapters {
            let Some(group) = guya_group(&d, c) else { continue };
            t.chapters.push(Entry {
                url: format!("{url}/{number}"),
                name: one_line(&format!("{number} - {}", text(&c["title"]))),
                group: one_line(text(&d["groups"][group])),
                found: 0,
            });
        }
        Ok(t)
    }

    pub(super) fn guya_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let (slug, number) = chapter.split_once('/').ok_or(CHANGED)?;
        let home = &self.info().home;
        let d = json(web, &format!("{home}/api/series/{slug}/"), Send::Nothing)?;
        let c = &d["chapters"][number];
        let group = guya_group(&d, c).ok_or(CHANGED)?;
        let folder = format!("{home}/media/manga/{slug}/chapters/{}/{group}", text(&c["folder"]));
        Ok(list(&c["groups"][group]).map(|p| format!("{folder}/{}", text(p))).collect())
    }

    // ---- Webtoons ------------------------------------------------------

    pub(super) fn toons_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let base = format!("{}/{}", self.info().home, self.info().lang);
        let url = match query {
            "" if latest => format!("{base}/originals?sortOrder=UPDATE"),
            // Titles of the publisher first, then those that anyone adds.
            "" => format!("{base}/ranking/{}", if page == 1 { "popular" } else { "canvas" }),
            q => format!("{base}/search/{}?keyword={}", if page == 1 { "originals" } else { "canvas" }, escape(q)),
        };
        let d = html(web, &url)?;
        let cards = select(d.root_element(), ".webtoon_list li a").into_iter().filter_map(|a| {
            Some(Title::new(self, attr(a, "href"), &words(first(a, ".title, .subj")?), attr_of(a, "img", "src")))
        });
        Ok(Found { titles: cards.collect(), more: page == 1 && !latest })
    }

    pub(super) fn toons_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let d = html(web, &self.absolute(url))?;
        let root = d.root_element();
        let name = first(root, "h1.subj, h3.subj").map(words).ok_or(CHANGED)?;
        let mut t = Title::new(self, url, &name, attr_of(root, "meta[property='og:image']", "content"));
        t.about = first(root, "#_asideDetail p.summary").map(words).unwrap_or_default();
        let number = url.split(['?', '&']).find_map(|p| p.strip_prefix("title_no=")).ok_or(CHANGED)?;
        let kind = if url.contains("/canvas/") { "canvas" } else { "webtoon" };
        let mobile = self.info().home.replacen("www.", "m.", 1);
        let d = json(web, &format!("{mobile}/api/v1/{kind}/{number}/episodes?pageSize=99999"), Send::Nothing)?;
        for c in list(&d["result"]["episodeList"]) {
            t.chapters.push(Entry { url: text(&c["viewerLink"]).into(), name: one_line(&plain(text(&c["episodeTitle"]))), ..Entry::default() });
        }
        Ok(t)
    }

    pub(super) fn toons_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let d = html(web, &self.absolute(chapter))?;
        Ok(select(d.root_element(), "#_imageList > img").into_iter().map(|i| attr(i, "data-url").to_string()).collect())
    }
}

/// The words of a text that is given either plainly or as nested parts.
fn lib_text(v: &Value, out: &mut String) {
    match v {
        Value::String(s) => out.push_str(&plain(s)),
        Value::Object(_) => {
            out.push_str(text(&v["text"]));
            list(&v["content"]).for_each(|part| lib_text(part, out));
            out.push(' ');
        }
        _ => {}
    }
}

/// Chapters from links that have the newest first.
fn oldest_first(links: Vec<ElementRef>) -> Vec<Entry> {
    links.into_iter().rev().map(|a| Entry { url: attr(a, "href").to_string(), name: words(a), ..Entry::default() }).collect()
}

/// The address in `background-image: url('…')`.
fn background(style: &str) -> String {
    let url = style.split_once("url(").and_then(|s| s.1.split(')').next()).unwrap_or_default();
    url.trim_matches(['\'', '"']).to_string()
}

/// The translators of a chapter that the site puts first.
fn guya_group<'a>(series: &'a Value, chapter: &'a Value) -> Option<&'a str> {
    let groups = chapter["groups"].as_object()?;
    let order = if chapter["preferred_sort"].is_null() { &series["preferred_sort"] } else { &chapter["preferred_sort"] };
    list(order).map(text).find(|g| groups.contains_key(*g)).or(groups.keys().next().map(|g| g.as_str()))
}
