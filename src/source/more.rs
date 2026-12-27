//! Large sites that are neither Madara nor MangaThemesia, one for most
//! languages. After the extensions of the Keiyoushi project.

use super::*;

const CHANGED: &str = "The site has changed, cannot read it";
const DEX_PER_PAGE: usize = 30;
/// The most MangaDex gives at once.
const DEX_CHAPTERS: usize = 500;

impl Site {
    // ---- MangaDex ------------------------------------------------------
    // One site in the list for each language.

    /// The language as MangaDex names it.
    fn dex_lang(self) -> &'static str {
        match self.info().lang.as_str() {
            "es-419" => "es-la",
            "zh-hans" => "zh",
            "zh-hant" => "zh-hk",
            other => other,
        }
    }

    pub(super) fn dex_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let offset = (page - 1) * DEX_PER_PAGE;
        let sort = if latest { "order[latestUploadedChapter]=desc".into() } else if query.is_empty() { "order[followedCount]=desc".into() } else { format!("order[relevance]=desc&title={}", escape(query)) };
        let url = format!(
            "{}/manga?limit={DEX_PER_PAGE}&offset={offset}&availableTranslatedLanguage[]={}&hasAvailableChapters=true\
             &includes[]=cover_art&contentRating[]=safe&contentRating[]=suggestive&{sort}",
            self.url("api"),
            self.dex_lang(),
        );
        let d = json(web, &brackets(&url), Send::Nothing)?;
        let titles = list(&d["data"]).map(|t| self.dex_title_of(t)).collect();
        // Further than this it does not go.
        let last = d["total"].as_u64().unwrap_or(0).min(10_000 - DEX_PER_PAGE as u64);
        Ok(Found { titles, more: ((offset + DEX_PER_PAGE) as u64) < last })
    }

    fn dex_title_of(self, t: &Value) -> Title {
        let (id, a) = (text(&t["id"]), &t["attributes"]);
        let lang = self.dex_lang();
        let first_of = |v: &Value| v.as_object().and_then(|o| o.values().next()).map(|v| text(v).to_string());
        let own = Some(text(&a["title"][lang])).filter(|n| !n.is_empty());
        let own = own.or_else(|| list(&a["altTitles"]).map(|n| text(&n[lang])).find(|n| !n.is_empty()));
        let name = own.map(str::to_string).or_else(|| first_of(&a["title"])).unwrap_or_default();
        let art = list(&t["relationships"]).find(|r| r["type"] == "cover_art").map_or("", |r| text(&r["attributes"]["fileName"]));
        let cover = if art.is_empty() { String::new() } else { format!("{}/covers/{id}/{art}.512.jpg", self.url("images")) };
        let mut t = Title::new(self, &format!("/manga/{id}"), &name, &cover);
        let about = [lang, "en"].iter().map(|l| text(&a["description"][*l])).find(|d| !d.is_empty());
        t.about = about.unwrap_or_default().to_string();
        t
    }

    pub(super) fn dex_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let id = escape(last_part(url));
        let api = self.url("api");
        let d = json(web, &brackets(&format!("{api}/manga/{id}?includes[]=cover_art")), Send::Nothing)?;
        if text(&d["data"]["id"]).is_empty() {
            return Err(CHANGED.into());
        }
        let mut t = self.dex_title_of(&d["data"]);
        let mut found: Vec<Value> = Vec::new();
        for part in 0..20 {
            let url = format!(
                "{api}/manga/{id}/feed?limit={DEX_CHAPTERS}&offset={}&translatedLanguage[]={}&includes[]=scanlation_group&order[volume]=asc&order[chapter]=asc\
                 &contentRating[]=safe&contentRating[]=suggestive&contentRating[]=erotica&contentRating[]=pornographic",
                part * DEX_CHAPTERS,
                self.dex_lang(),
            );
            let d = json(web, &brackets(&url), Send::Nothing)?;
            found.extend(list(&d["data"]).cloned());
            if d["total"].as_u64().unwrap_or(0) <= ((part + 1) * DEX_CHAPTERS) as u64 {
                break;
            }
        }
        // Some are only links to the publisher's site.
        found.retain(|c| {
            let a = &c["attributes"];
            text(&a["externalUrl"]).is_empty() && a["pages"].as_u64().unwrap_or(0) > 0 && a["isUnavailable"] != true
        });
        dex_order(&mut found);
        t.chapters = found
            .iter()
            .map(|c| {
                let groups = list(&c["relationships"]).filter(|r| r["type"] == "scanlation_group").map(|r| text(&r["attributes"]["name"]));
                let group = groups.filter(|g| !g.is_empty()).collect::<Vec<_>>().join(", ");
                Entry { url: format!("/chapter/{}", text(&c["id"])), name: dex_name(&c["attributes"]), group: one_line(&group), found: 0 }
            })
            .collect();
        Ok(t)
    }

    pub(super) fn dex_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let d = json(web, &format!("{}/at-home/server/{}", self.url("api"), escape(last_part(chapter))), Send::Nothing)?;
        let (server, hash) = (text(&d["baseUrl"]), text(&d["chapter"]["hash"]));
        Ok(list(&d["chapter"]["data"]).map(|f| format!("{server}/data/{hash}/{}", text(f))).collect())
    }

    // ---- GroupLe: ReadManga and its sisters ----------------------------

    pub(super) fn grouple_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let q = if query.is_empty() { String::new() } else { format!("&q={}", escape(query)) };
        let d = json(web, &format!("{}/api/catalog/search?offset={}&sortType={}{q}", self.info().home, (page - 1) * 50, if latest { "DATE_UPDATE" } else { "RATING" }), Send::Nothing)?;
        let titles = list(&d["list"])
            .filter(|t| !text(&t["elementId"]["linkName"]).is_empty())
            .map(|t| Title::new(self, &format!("/{}", text(&t["elementId"]["linkName"])), text(&t["name"]), text(&t["picUrl"])));
        let titles = titles.collect();
        let n = |k: &str| d[k].as_u64().unwrap_or(0);
        Ok(Found { titles, more: n("offset") + n("limit") < n("total") })
    }

    pub(super) fn grouple_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let d = html(web, &self.absolute(url))?;
        let root = d.root_element();
        let name = first(root, ".cr-hero-names__main").map(words).filter(|n| !n.is_empty());
        let name = name.unwrap_or_else(|| attr_of(root, "meta[itemprop=name]", "content").to_string());
        if name.is_empty() {
            return Err(CHANGED.into());
        }
        let cover = first(root, ".cr-hero-poster__img").map(image).unwrap_or_default();
        let mut t = Title::new(self, url, &name, &cover);
        t.about = first(root, "div[itemprop=description]").map(words).unwrap_or_default();
        // Newest first on the site.
        for a in select(root, "tr.item-row a.chapter-link").into_iter().rev() {
            let url = self.address(attr(a, "href"));
            if !url.is_empty() && !t.chapters.iter().any(|c| c.url == url) {
                t.chapters.push(Entry { url, name: own_words(a), group: one_line(attr(a, "title")), found: 0 });
            }
        }
        Ok(t)
    }

    pub(super) fn grouple_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let page = web.text(&format!("{}?mtr=true", self.absolute(chapter)), Send::Nothing)?;
        let images = grouple_images(&page, &self.info().home);
        // What visitors get in place of the pages.
        if images.iter().any(|i| i.contains("/static/deleted")) {
            return Err("The site lets only its members read this".into());
        }
        Ok(images)
    }

    // ---- MangaWorld ----------------------------------------------------

    pub(super) fn world_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let ask = if latest { "sort=newest".into() } else if query.is_empty() { "sort=most_read".into() } else { format!("keyword={}", escape(query)) };
        let d = html(web, &format!("{}/archive?{ask}&page={page}", self.info().home))?;
        let root = d.root_element();
        let mut titles = Vec::new();
        for card in select(root, ".archive-grid .archive-card, article.card") {
            let Some(a) = first(card, ".card-title a") else { continue };
            let name = Some(attr(a, "title").to_string()).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| words(a));
            let cover = first(card, ".card-cover img").map(image).unwrap_or_default();
            titles.push(Title::new(self, attr(a, "href").trim_end_matches('/'), &name, &cover));
        }
        Ok(Found { titles, more: first(root, ".pager a[rel=next]").is_some() })
    }

    pub(super) fn world_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let d = html(web, &self.absolute(url))?;
        let root = d.root_element();
        let name = first(root, "h1.manga-title").map(words).filter(|n| !n.is_empty()).ok_or(CHANGED)?;
        let mut t = Title::new(self, url, &name, &first(root, ".manga-cover img").map(image).unwrap_or_default());
        t.about = first(root, ".manga-plot").map(words).unwrap_or_default();
        for row in select(root, ".volume-list .ch-row").into_iter().rev() {
            let Some(a) = first(row, "a.ch") else { continue };
            let name = first(row, ".ch-name").map(words).unwrap_or_else(|| words(a));
            // As the Mihon extension has it, with all pages at once.
            let url = format!("{}?style=list", self.address(attr(a, "href")).split('?').next().unwrap_or_default());
            t.chapters.push(Entry { url, name, ..Entry::default() });
        }
        Ok(t)
    }

    pub(super) fn world_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let d = html(web, &self.absolute(chapter))?;
        Ok(select(d.root_element(), "img.reader-page").into_iter().map(image).collect())
    }

    // ---- Komiku --------------------------------------------------------

    pub(super) fn komiku_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let part = if page > 1 { format!("page/{page}/") } else { String::new() };
        let api = self.url("api");
        let url = if latest {
            format!("{api}/manga/{part}?orderby=modified")
        } else if query.is_empty() {
            format!("{api}/other/hot/{part}?orderby=meta_value_num")
        } else {
            format!("{api}/manga/{part}?s={}", escape(query))
        };
        let d = html(web, &url)?;
        let mut titles = Vec::new();
        for card in select(d.root_element(), "div.bge") {
            let link = select(card, "a").into_iter().find(|a| first(*a, "h3").is_some());
            let Some((a, h)) = link.and_then(|a| Some((a, first(a, "h3")?))) else { continue };
            let cover = first(card, "img").map(image).unwrap_or_default();
            titles.push(Title::new(self, attr(a, "href"), &words(h), cover.split('?').next().unwrap_or_default()));
        }
        let more = first(d.root_element(), "span[hx-get]").is_some();
        Ok(Found { titles, more })
    }

    pub(super) fn komiku_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let d = html(web, &self.absolute(url))?;
        let root = d.root_element();
        let name = first(root, "h1").map(words).filter(|n| !n.is_empty()).ok_or(CHANGED)?;
        let name = name.strip_prefix("Komik ").unwrap_or(&name);
        let cover = first(root, "div.ims > img, img[itemprop=image]").map(image).unwrap_or_default();
        let mut t = Title::new(self, url, name, cover.split('?').next().unwrap_or_default());
        t.about = first(root, "#Sinopsis > p, p.desc[itemprop=description]").map(words).unwrap_or_default();
        for a in select(root, "#Daftar_Chapter td.judulseries a").into_iter().rev() {
            t.chapters.push(Entry { url: self.address(attr(a, "href")), name: words(a), ..Entry::default() });
        }
        Ok(t)
    }

    pub(super) fn komiku_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let d = html(web, &self.absolute(chapter))?;
        let images = select(d.root_element(), "#Baca_Komik img[data-src]").into_iter().map(|i| attr(i, "data-src").to_string());
        Ok(images.filter(|i| !i.contains("komiku-promosi")).collect())
    }

    // ---- TruyenQQ ------------------------------------------------------

    pub(super) fn qq_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let part = if page > 1 { format!("/trang-{page}") } else { String::new() };
        let home = &self.info().home;
        if !query.is_empty() {
            // What the search field of the site asks; it has one page.
            let form = format!("search={}&type=0", escape(query));
            let d = Html::parse_fragment(&web.text(&format!("{home}/frontend/search/search"), Send::Form(&form))?);
            let found = select(d.root_element(), "li > a").into_iter().filter_map(|a| {
                let cover = attr_of(a, "img", "src").replace("/80x105/", "/190x247/");
                Some(Title::new(self, attr(a, "href"), &words(first(a, ".name")?), &cover))
            });
            return Ok(Found { titles: found.collect(), more: false });
        }
        let d = html(web, &format!("{home}/{}{part}", if latest { "truyen-moi-cap-nhat" } else { "truyen-yeu-thich" }))?;
        let root = d.root_element();
        let mut titles: Vec<Title> = Vec::new();
        for card in select(root, "li") {
            let Some(a) = first(card, ".book_info .qtip a") else { continue };
            let t = Title::new(self, attr(a, "href"), &words(a), &first(card, ".book_avatar img").map(image).unwrap_or_default());
            if !titles.iter().any(|o| o.url == t.url) {
                titles.push(t);
            }
        }
        let more = first(root, ".page_redirect > a:nth-last-child(2) > p:not(.active)").is_some();
        Ok(Found { titles, more })
    }

    pub(super) fn qq_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let d = html(web, &self.absolute(url))?;
        let root = d.root_element();
        let name = first(root, "h1").map(words).filter(|n| !n.is_empty()).ok_or(CHANGED)?;
        let mut t = Title::new(self, url, &name, attr_of(root, "img[itemprop=image]", "src"));
        t.about = first(root, ".story-detail-info").map(words).unwrap_or_default();
        for a in select(root, "div.works-chapter-list div.works-chapter-item a").into_iter().rev() {
            t.chapters.push(Entry { url: self.address(attr(a, "href")), name: words(a), ..Entry::default() });
        }
        Ok(t)
    }

    pub(super) fn qq_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let d = html(web, &self.absolute(chapter))?;
        // The first one is the site's own banner.
        let images = select(d.root_element(), ".page-chapter:not(.page-chapter-banner) img").into_iter().map(|i| attr(i, "src").to_string());
        Ok(images.filter(|i| !i.contains("stress.gif")).collect())
    }

    // ---- DGManga -------------------------------------------------------

    pub(super) fn dg_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        if query.chars().count() == 1 {
            return Err("This site needs at least 2 letters".into());
        }
        let q = if query.is_empty() { String::new() } else { format!("&q={}", escape(query)) };
        let d = json(web, &format!("{}/api/titles?page={page}&limit=28&sort={}{q}", self.info().home, if latest { "updated" } else { "popular" }), Send::Nothing)?;
        let titles = list(&d["titles"]).map(|t| self.dg_title_of(t)).collect();
        Ok(Found { titles, more: (page as u64) < d["totalPages"].as_u64().unwrap_or(1) })
    }

    fn dg_title_of(self, t: &Value) -> Title {
        let mut title = Title::new(self, text(&t["_id"]), text(&t["title"]), text(&t["cover"]));
        title.about = text(&t["description"]).to_string();
        title
    }

    pub(super) fn dg_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let (home, id) = (&self.info().home, escape(url));
        let d = json(web, &format!("{home}/api/titles/{id}"), Send::Nothing)?;
        if text(&d["_id"]).is_empty() {
            return Err(CHANGED.into());
        }
        let mut t = self.dg_title_of(&d);
        let d = json(web, &format!("{home}/api/chapters/title/{id}"), Send::Nothing)?;
        let shown = |c: &&Value| c["type"].as_str().is_none_or(|k| k == "image") && c["isHidden"] != true && c["isDraft"] != true;
        let mut chapters: Vec<&Value> = list(&d).filter(shown).collect();
        let number = |c: &Value| c["chapterNumber"].as_f64().unwrap_or(0.0);
        chapters.sort_by(|a, b| number(a).total_cmp(&number(b)));
        for c in chapters {
            let n = number(c);
            let name = format!("Том {} Розділ {n} {}", any(&c["volumeNumber"]), text(&c["chapterName"]));
            let teams = list(&c["teams"]).map(|t| text(&t["name"])).collect::<Vec<_>>().join(", ");
            t.chapters.push(Entry { url: format!("{}/{n}/{}", text(&c["_id"]), text(&c["title"])), name: one_line(&name), group: one_line(&teams), found: 0 });
        }
        Ok(t)
    }

    pub(super) fn dg_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let id = chapter.split('/').next().unwrap_or_default();
        let d = json(web, &format!("{}/api/chapters/{}", self.info().home, escape(id)), Send::Nothing)?;
        Ok(list(&d["pages"]).map(|p| text(p).to_string()).collect())
    }
}

fn last_part(url: &str) -> &str {
    url.rsplit('/').next().unwrap_or(url)
}

/// Brackets are not allowed in addresses as they are.
fn brackets(url: &str) -> String {
    url.replace('[', "%5B").replace(']', "%5D")
}

fn dex_number(c: &Value) -> Option<f64> {
    text(&c["attributes"]["chapter"]).parse().ok()
}

/// Some groups give the volume and some do not, which would tear chapters
/// apart. Numbers alone decide, unless they start again with each volume.
fn dex_order(chapters: &mut [Value]) {
    let mut volumes: std::collections::HashMap<String, String> = Default::default();
    let again = chapters.iter().any(|c| {
        let (volume, number) = (text(&c["attributes"]["volume"]), text(&c["attributes"]["chapter"]));
        !volume.is_empty() && !number.is_empty() && volumes.insert(number.into(), volume.into()).is_some_and(|v| v != volume)
    });
    if !again {
        // Those without a number are extras of their own.
        chapters.sort_by(|a, b| dex_number(a).unwrap_or(-1.0).total_cmp(&dex_number(b).unwrap_or(-1.0)));
    }
}

/// "Vol.1 Ch.2 - Name", as the Mihon extension puts it.
fn dex_name(a: &Value) -> String {
    let mut parts = Vec::new();
    for (key, short) in [("volume", "Vol."), ("chapter", "Ch.")] {
        if !text(&a[key]).is_empty() {
            parts.push(format!("{short}{}", text(&a[key])));
        }
    }
    let title = text(&a["title"]);
    if !title.is_empty() {
        if !parts.is_empty() {
            parts.push("-".into());
        }
        parts.push(title.into());
    }
    if parts.is_empty() { "Oneshot".into() } else { one_line(&parts.join(" ")) }
}

/// `rm_h.readerInit(chapterInfo, [['host','folder',"file",width,height, ''],…`
fn grouple_images(page: &str, home: &str) -> Vec<String> {
    let start = ["rm_h.readerInit(", "rm_h.readerDoInit("].iter().find_map(|m| page.find(m));
    let Some(script) = start.map(|i| &page[i..]) else { return Vec::new() };
    let script = &script[..script.find(");").unwrap_or(script.len())];
    let one = |part: &str| {
        let (host, rest) = part.split_once("','").or_else(|| part.split_once("', '"))?;
        let (folder, rest) = rest.split_once("',")?;
        let file = rest.trim_start().strip_prefix('"')?.split('"').next()?;
        let mut url = match folder {
            "" if file.starts_with("/static/") => format!("{home}{file}"),
            f if f.ends_with("/manga/") => format!("{host}{file}"),
            f => format!("{f}{host}{file}"),
        };
        if url.starts_with("//") {
            url = format!("https:{url}");
        }
        // This server needs none of the keys.
        if url.contains("one-way.work") {
            url.truncate(url.find('?').unwrap_or(url.len()));
        }
        Some(url)
    };
    script.split("['").skip(1).filter_map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_of_grouple() {
        let page = r#"x rm_h.readerInit(chapterInfo, [['https://rm.one-way.work/','',"auto/1/01.png?t=1&h=a",800,1150, ''],['','',"/static/deleted1.png?t=1",6,8, ''],['//h.example/','',"a/2.jpg?k=1",1,1]], false); ['a','b',"c"]"#;
        let images = grouple_images(page, "https://home.example");
        assert_eq!(images, ["https://rm.one-way.work/auto/1/01.png", "https://home.example/static/deleted1.png?t=1", "https://h.example/a/2.jpg?k=1"]);
        assert!(grouple_images("nothing", "").is_empty());
    }

    #[test]
    fn chapters_of_mangadex() {
        let c = |v: Value, n: &str| json!({"attributes": {"volume": v, "chapter": n, "title": ""}});
        let names = |c: &[Value]| c.iter().map(|c| dex_name(&c["attributes"])).collect::<Vec<_>>();
        let mut one = vec![c(json!("1"), "1"), c(json!("1"), "3"), c(Value::Null, "2"), c(Value::Null, "10")];
        dex_order(&mut one);
        assert_eq!(names(&one), ["Vol.1 Ch.1", "Ch.2", "Vol.1 Ch.3", "Ch.10"]);
        let mut again = vec![c(json!("1"), "1"), c(json!("1"), "2"), c(json!("2"), "1")];
        dex_order(&mut again);
        assert_eq!(names(&again), ["Vol.1 Ch.1", "Vol.1 Ch.2", "Vol.2 Ch.1"]);
        assert_eq!(dex_name(&json!({"volume": null, "chapter": null, "title": null})), "Oneshot");
    }

    #[test]
    fn mangadex_is_a_site_for_each_language() {
        let uk = example("MangaDex", "uk", "https://mangadex.org", "mangadex");
        let es = example("MangaDex", "es-419", "https://mangadex.org", "mangadex");
        assert_ne!(uk, es);
        assert_eq!((uk.domain(), es.dex_lang()), ("mangadex.org-uk", "es-la"));
        assert_eq!(Site::by_domain("mangadex.org-es-419"), Some(es));
        assert_eq!(uk.address("https://mangadex.org/chapter/1"), "/chapter/1");
    }
}
