//! More engines: blogs, sites that share scripts, and Ukrainian sites. After
//! the extensions of the Keiyoushi project.

use super::*;

const CHANGED: &str = "The site has changed, cannot read it";
const ZEIST_PER_PAGE: usize = 20;
const FAUST_PER_PAGE: usize = 30;
const COMIX_PER_PAGE: usize = 30;
const UAM_PER_PAGE: u64 = 24;

/// Labels by which blogs tell titles from chapters and other posts.
const ZEIST_TITLES: [&str; 5] = ["Series", "Manga", "Manhwa", "Manhua", "Doujinshi"];
const ZEIST_OTHERS: [&str; 3] = ["Anime", "Novel", "Novela"];

impl Site {
    // ---- ZeistManga ----------------------------------------------------

    pub(super) fn zeist_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let home = &self.info().home;
        if query.is_empty() && !latest && page == 1 {
            let d = html(web, home)?;
            let popular = select(d.root_element(), ".PopularPosts figure, .PopularPosts article, .pop-card").into_iter().filter_map(|f| {
                let a = first(f, "figcaption a, h3 a, h4 a")?;
                Some(Title::new(self, attr(a, "href"), &words(a), attr_of(f, "img", "src")))
            });
            let titles: Vec<Title> = popular.collect();
            if !titles.is_empty() {
                // The newest ones follow, as there are no more of these.
                return Ok(Found { titles, more: false });
            }
        }
        let labels: Vec<String> = ZEIST_TITLES.iter().map(|l| format!("label:\"{l}\"")).collect();
        let others: Vec<String> = ZEIST_OTHERS.iter().copied().chain([self.info().path.as_str()]).map(|l| format!("-label:\"{l}\"")).collect();
        let ask = format!("{{{}}} {} {query}", labels.join(" "), others.join(" "));
        let url = format!(
            "{home}/feeds/posts/default/?alt=json&orderby=published&max-results={}&start-index={}&q={}",
            ZEIST_PER_PAGE + 1,
            ZEIST_PER_PAGE * (page - 1) + 1,
            escape(ask.trim())
        );
        let d = json(web, &url, Send::Nothing)?;
        let mut titles: Vec<Title> = list(&d["feed"]["entry"]).filter_map(|e| self.zeist_title_of(e)).collect();
        let more = titles.len() > ZEIST_PER_PAGE;
        titles.truncate(ZEIST_PER_PAGE);
        Ok(Found { titles, more })
    }

    fn zeist_title_of(self, e: &Value) -> Option<Title> {
        let small = text(&e["media$thumbnail"]["url"]);
        let cover = if small.is_empty() {
            let post = Html::parse_fragment(text(&e["content"]["$t"]));
            attr_of(post.root_element(), "img", "src").to_string()
        } else {
            blogger(small, "w600")
        };
        Some(Title::new(self, zeist_link(e)?, text(&e["title"]["$t"]), &cover))
    }

    pub(super) fn zeist_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let d = html(web, &self.absolute(url))?;
        let root = d.root_element();
        let name = first(root, "h1[itemprop=name], header h1, h1").map(words).filter(|n| !n.is_empty());
        let name = name.unwrap_or_else(|| attr_of(root, "meta[property='og:title']", "content").to_string());
        let cover = first(root, ".grid.gtc-235fr img").map(image).unwrap_or_default();
        let cover = if cover.is_empty() { attr_of(root, "meta[property='og:image']", "content").to_string() } else { cover };
        let mut t = Title::new(self, url, &name, &cover);
        t.about = first(root, "#synopsis").map(words).unwrap_or_default();
        let feed = zeist_feed(root).unwrap_or_else(|| t.name.clone());
        let label = &self.info().path;
        let mut entries: Vec<Value> = Vec::new();
        for _ in 0..30 {
            // Without the posts' text, which is of no use here.
            let url = format!(
                "{}/feeds/posts/summary/-/{}/{}?alt=json&max-results=150&start-index={}",
                self.info().home,
                escape(label),
                escape(&feed),
                entries.len() + 1
            );
            let d = json(web, &url, Send::Nothing)?;
            let before = entries.len();
            entries.extend(list(&d["feed"]["entry"]).cloned());
            let all: usize = text(&d["feed"]["openSearch$totalResults"]["$t"]).parse().unwrap_or(0);
            if entries.len() == before || entries.len() >= all {
                break;
            }
        }
        // Newest first on the site.
        for e in entries.iter().rev() {
            let Some(link) = zeist_link(e) else { continue };
            t.chapters.push(Entry { url: self.address(link), name: one_line(text(&e["title"]["$t"])), ..Entry::default() });
        }
        Ok(t)
    }

    pub(super) fn zeist_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let d = html(web, &self.absolute(chapter))?;
        let images = |root: ElementRef, what: &str| -> Vec<String> {
            select(root, what).into_iter().map(image).filter(|i| !i.starts_with("data:")).map(|i| blogger(&i, "s0")).collect()
        };
        let places = ["div.check-box div.separator img", "#reader img", "#cvOriginal img", "div.i_img img", ".chapter-raw-content img"];
        let found = places.iter().map(|p| images(d.root_element(), p)).find(|i| !i.is_empty());
        // Some keep the post in a field for their script.
        let raw = || first(d.root_element(), "textarea#zeist-raw-data").map(|t| Html::parse_fragment(&t.text().collect::<String>()));
        Ok(found.or_else(|| raw().map(|r| images(r.root_element(), "img"))).unwrap_or_default())
    }

    // ---- Yiimanga ------------------------------------------------------

    pub(super) fn yii_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let home = &self.info().home;
        let url = if !query.is_empty() {
            // Lists give the whole start of the address where it is another.
            let start = self.info().urls.get("search").cloned().unwrap_or_else(|| format!("{home}/search/?s="));
            format!("{start}{}&page={page}", escape(query))
        } else if let (false, Some(popular)) = (latest, self.info().urls.get("popular")) {
            format!("{popular}/page/{page}/?order=views")
        } else {
            format!("{home}/page/{page}/")
        };
        let d = html(web, &url)?;
        let root = d.root_element();
        let mut titles: Vec<Title> = Vec::new();
        for card in select(root, ".latest-list .latest-item, .list .list-item") {
            let links = select(card, ".latest-right a, .item-title a");
            let Some(a) = links.into_iter().find(|a| !words(*a).is_empty()) else { continue };
            let cover = first(card, ".latest-left img, .item-img img").map(image).unwrap_or_default();
            let t = Title::new(self, attr(a, "href"), &words(a), &cover);
            if !titles.iter().any(|o| o.url == t.url) {
                titles.push(t);
            }
        }
        Ok(Found { titles, more: first(root, "#pagination li.next a").is_some() })
    }

    pub(super) fn yii_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let d = html(web, &self.absolute(url))?;
        let root = d.root_element();
        let name = first(root, "h1.main-info-title, .post-title h1, .manga-detail .info h1").map(words).ok_or(CHANGED)?;
        let cover = first(root, "img.img-cover, .summary_image img, .manga-detail .poster img").map(image).unwrap_or_default();
        let mut t = Title::new(self, url, &name, &cover);
        t.about = first(root, ".short-desc-content, .dsct, .description-summary").map(words).unwrap_or_default();
        // Newest first on the site.
        for row in select(root, "ul.chapter-list li, ul.row-content-chapter li, .list-items li.item").into_iter().rev() {
            let Some(a) = first(row, "a[href]") else { continue };
            let name = first(row, ".chapter-name, .item a > span:first-child").unwrap_or(a);
            t.chapters.push(Entry { url: self.address(attr(a, "href")), name: words(name), ..Entry::default() });
        }
        Ok(t)
    }

    pub(super) fn yii_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let d = html(web, &self.absolute(chapter))?;
        Ok(select(d.root_element(), ".reading-content img, .read-content img").into_iter().map(image).collect())
    }

    // ---- ZinMangaArt ---------------------------------------------------

    pub(super) fn zin_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let part = if page > 1 { format!("page/{page}") } else { String::new() };
        let order = if !query.is_empty() { "" } else if latest { "latest" } else { "views" };
        let base = self.url("search").trim_end_matches('/');
        let d = html(web, &format!("{base}/{part}?s={}&post_type=wp-manga&orderby={order}", escape(query)))?;
        let root = d.root_element();
        let titles = select(root, "div.page-item-detail, div.c-tabs-item__content").into_iter().filter_map(|card| {
            let a = first(card, ".post-title a, .widget-title a")?;
            let cover = first(card, "img");
            let spare = cover.map_or("", |i| attr(i, "data-backup")).to_string();
            let cover = if spare.is_empty() { cover.map(image).unwrap_or_default() } else { spare };
            Some(Title::new(self, attr(a, "href").trim_end_matches('/'), &words(a), &cover))
        });
        let titles = titles.collect();
        Ok(Found { titles, more: first(root, "a[aria-label=Next]").is_some() })
    }

    pub(super) fn zin_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let d = html(web, &self.absolute(url))?;
        let root = d.root_element();
        let name = first(root, "div.post-title h1").map(words).filter(|n| !n.is_empty()).ok_or(CHANGED)?;
        let mut t = Title::new(self, url, &name, &first(root, ".summary_image img").map(image).unwrap_or_default());
        t.about = first(root, ".description-summary .summary__content").map(words).unwrap_or_default();
        let slug = url.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
        for page in 1..50 {
            let api = format!("{}/api/comics/{}/chapters?per_page=100&order=asc&page={page}", self.info().home, escape(slug));
            let d = json(web, &api, Send::Nothing)?;
            t.chapters.extend(list(&d["data"]["chapters"]).map(|c| Entry {
                url: format!("/manga/{slug}/{}", text(&c["chapter_slug"])),
                name: one_line(text(&c["chapter_name"])),
                ..Entry::default()
            }));
            if page >= d["data"]["last_page"].as_u64().unwrap_or(1) {
                break;
            }
        }
        Ok(t)
    }

    pub(super) fn zin_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let d = html(web, &self.absolute(chapter))?;
        Ok(select(d.root_element(), ".reading-content .page-break img").into_iter().map(image).collect())
    }

    // ---- UzayManga -----------------------------------------------------

    /// What a page of the site is made from.
    fn uzay_data(self, web: &dyn Web, path: &str, ask: &str) -> Result<Value, String> {
        let url = format!("{}{path}/__data.json?{ask}x-sveltekit-invalidated=001", self.info().home);
        let d = json(web, &url, Send::Nothing)?;
        let values = list(&d["nodes"]).last().and_then(|n| n["data"].as_array()).ok_or(CHANGED)?;
        Ok(svelte(values, 0, 0))
    }

    pub(super) fn uzay_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let (titles, now, all) = if latest {
            let d = self.uzay_data(web, "", &format!("page={page}&"))?;
            let d = &d["lastEpisodes"];
            (d["data"].clone(), d["currentPage"].as_u64(), d["totalPage"].as_u64())
        } else {
            let ask = if query.is_empty() { "sort=popular".into() } else { format!("search={}", escape(query)) };
            let d = self.uzay_data(web, "/manga", &format!("page={page}&{ask}&"))?;
            (d["series"].clone(), d["currentPage"].as_u64(), d["totalPages"].as_u64())
        };
        Ok(Found { titles: list(&titles).map(|t| self.uzay_title_of(t)).collect(), more: now < all })
    }

    fn uzay_title_of(self, t: &Value) -> Title {
        let cover = text(&t["image"]).trim_start_matches('/');
        let cover = if cover.is_empty() || cover.contains("://") { cover.to_string() } else { format!("/upload/{cover}") };
        Title::new(self, &format!("/manga/{}", text(&t["slug"])), text(&t["name"]), &cover)
    }

    pub(super) fn uzay_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let d = self.uzay_data(web, url.trim_end_matches('/'), "")?;
        let series = &d["series"];
        if text(&series["slug"]).is_empty() {
            return Err(CHANGED.into());
        }
        let mut t = self.uzay_title_of(series);
        t.about = plain(text(&series["description"]));
        let mut episodes: Vec<&Value> = list(&series["SeriesEpisode"]).collect();
        let order = |e: &Value| e["order"].as_f64().unwrap_or(0.0);
        episodes.sort_by(|a, b| order(a).total_cmp(&order(b)));
        for e in episodes {
            let (n, name) = (order(e).to_string(), text(&e["name"]).trim());
            let name = if name.is_empty() || name == n { format!("Bölüm {n}") } else { format!("Bölüm {n} - {name}") };
            t.chapters.push(Entry { url: format!("{}/{}", t.url, text(&e["slug"])), name: one_line(&name), ..Entry::default() });
        }
        Ok(t)
    }

    pub(super) fn uzay_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let d = self.uzay_data(web, chapter, "")?;
        // The images move to another host from time to time.
        let settings = web.text(&format!("{}/_app/env.js", self.info().home), Send::Nothing)?;
        let settings = json_after(&settings, "env=").ok_or(CHANGED)?;
        let host = text(&settings["PUBLIC_CDN_URL"]).trim_end_matches('/');
        let whole = |i: &Value| {
            let i = text(i);
            if i.contains("://") { i.to_string() } else { format!("{host}/{}", i.trim_start_matches('/')) }
        };
        Ok(list(&d["episode"]["images"]).map(whole).collect())
    }

    // ---- PizzaReader ---------------------------------------------------

    pub(super) fn pizza_search(self, web: &dyn Web, query: &str, latest: bool, _: usize) -> Result<Found, String> {
        let api = format!("{}/api", self.info().home);
        let url = if query.is_empty() { format!("{api}/comics") } else { format!("{api}/search/{}", escape(query)) };
        let d = json(web, &url, Send::Nothing)?;
        let mut comics: Vec<&Value> = list(&d["comics"]).collect();
        if latest {
            comics.sort_by(|a, b| text(&b["last_chapter"]["published_on"]).cmp(text(&a["last_chapter"]["published_on"])));
        }
        Ok(Found { titles: comics.into_iter().map(|c| self.pizza_title_of(c)).collect(), more: false })
    }

    fn pizza_title_of(self, c: &Value) -> Title {
        Title::new(self, text(&c["url"]), text(&c["title"]), text(&c["thumbnail"]))
    }

    pub(super) fn pizza_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let d = json(web, &format!("{}/api{url}", self.info().home), Send::Nothing)?;
        let c = &d["comic"];
        if text(&c["title"]).is_empty() {
            return Err(CHANGED.into());
        }
        let mut t = self.pizza_title_of(c);
        t.about = text(&c["description"]).to_string();
        // Newest first on the site.
        let chapters: Vec<&Value> = list(&c["chapters"]).collect();
        for c in chapters.into_iter().rev() {
            let teams: Vec<&str> = list(&c["teams"]).map(|t| text(&t["name"])).filter(|n| !n.is_empty()).collect();
            t.chapters.push(Entry { url: text(&c["url"]).into(), name: one_line(text(&c["full_title"])), group: one_line(&teams.join(", ")), found: 0 });
        }
        Ok(t)
    }

    pub(super) fn pizza_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let d = json(web, &format!("{}/api{chapter}", self.info().home), Send::Nothing)?;
        Ok(list(&d["chapter"]["pages"]).map(|p| text(p).to_string()).collect())
    }

    // ---- Faust ---------------------------------------------------------

    pub(super) fn faust_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let mut ask = json!({"searchQuery": query, "page": page, "pageSize": FAUST_PER_PAGE});
        if query.is_empty() {
            ask["sortBy"] = if latest { "+updated" } else { "-popularity" }.into();
        }
        let d = json(web, &format!("{}/api/titles/search/library", self.info().home), Send::Json(&ask.to_string()))?;
        let titles = list(&d["titles"]).map(|t| self.faust_title_of(t)).collect();
        Ok(Found { titles, more: d["totalPages"].as_u64() > d["page"].as_u64() })
    }

    fn faust_title_of(self, t: &Value) -> Title {
        Title::new(self, text(&t["slug"]), text(&t["name"]), text(&t["coverImageUrl"]))
    }

    pub(super) fn faust_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let d = json(web, &format!("{}/api/titles/{}", self.info().home, escape(url)), Send::Nothing)?;
        if text(&d["slug"]).is_empty() {
            return Err(CHANGED.into());
        }
        let mut t = self.faust_title_of(&d);
        t.about = text(&d["description"]).to_string();
        let mut chapters: Vec<&Value> = list(&d["volumes"]).flat_map(|v| list(&v["chapters"])).collect();
        let order = |c: &Value| (c["volumeOrder"].as_f64().unwrap_or(0.0), c["number"].as_f64().unwrap_or(0.0));
        chapters.sort_by(|a, b| order(a).partial_cmp(&order(b)).unwrap_or(std::cmp::Ordering::Equal));
        for c in chapters {
            let ((volume, number), name) = (order(c), text(&c["name"]));
            let number = if name.contains("Розділ") { String::new() } else { format!("Розділ {number} ") };
            let teams = list(&c["translationTeams"]).map(|t| text(&t["name"])).collect::<Vec<_>>().join(", ");
            let name = one_line(&format!("Том {volume} {number}{name}"));
            t.chapters.push(Entry { url: format!("{}/{}", text(&c["slug"]), t.url), name, group: one_line(&teams), found: 0 });
        }
        Ok(t)
    }

    pub(super) fn faust_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let (chapter, title) = chapter.split_once('/').ok_or(CHANGED)?;
        let url = format!("{}/api/chapters/{}?titleSlug={}", self.info().home, escape(chapter), escape(title));
        let d = match json(web, &url, Send::Nothing) {
            // Chapters for adults want an account.
            Err(e) if e == "The site refused the request" => return Err("The site lets only its members read this".into()),
            other => other?,
        };
        let mut pages: Vec<&Value> = list(&d["pages"]).collect();
        pages.sort_by_key(|p| p["pageNumber"].as_i64());
        Ok(pages.into_iter().map(|p| text(&p["blobName"]).to_string()).collect())
    }

    // ---- ComixTopia ----------------------------------------------------

    /// Asks the site's database. Its list gives the address with the key that
    /// the site gives every visitor.
    fn comix_ask(self, web: &dyn Web, table: &str, ask: &str) -> Result<Value, String> {
        let (api, key) = self.url("api").split_once('?').ok_or(CHANGED)?;
        json(web, &format!("{api}/{table}?{key}&{ask}"), Send::Nothing)
    }

    pub(super) fn comix_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let mut ask = format!(
            "select=slug,ukrainian_name,cover,metadata:comics_metadata!inner(state,views)&metadata.state=eq.approved&limit={COMIX_PER_PAGE}&offset={}",
            (page - 1) * COMIX_PER_PAGE
        );
        if query.is_empty() {
            ask += if latest { "&order=updated_at.desc" } else { "&order=metadata(views).desc" };
        } else {
            // These would end the condition.
            let q = escape(&query.replace(['(', ')', ',', '"', '\\'], "*"));
            ask += &format!("&or=(ukrainian_name.ilike.*{q}*,original_name.ilike.*{q}*)");
        }
        let d = self.comix_ask(web, "comics", &ask)?;
        let titles: Vec<Title> = list(&d).map(|t| self.comix_title_of(t)).collect();
        Ok(Found { more: titles.len() == COMIX_PER_PAGE, titles })
    }

    fn comix_title_of(self, t: &Value) -> Title {
        Title::new(self, text(&t["slug"]), text(&t["ukrainian_name"]), &format!("{}/{}", self.url("images"), text(&t["cover"])))
    }

    pub(super) fn comix_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let ask = format!(
            "select=slug,ukrainian_name,description,cover,issues:issues(id,issue_no,translator,metadata:issues_metadata!inner(state))\
             &slug=eq.{}&issues.metadata.state=eq.approved",
            escape(url)
        );
        let d = self.comix_ask(web, "comics", &ask)?;
        let found = list(&d).next().ok_or(crate::web::GONE)?;
        let mut t = self.comix_title_of(found);
        t.about = text(&found["description"]).to_string();
        let mut issues: Vec<&Value> = list(&found["issues"]).collect();
        issues.sort_by_key(|i| (i["issue_no"].as_i64(), i["id"].as_i64()));
        t.chapters = issues
            .into_iter()
            .map(|i| Entry {
                url: any(&i["id"]),
                name: format!("Розділ #{}", any(&i["issue_no"])),
                group: one_line(text(&i["translator"])),
                found: 0,
            })
            .collect();
        Ok(t)
    }

    pub(super) fn comix_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let d = self.comix_ask(web, "issues", &format!("select=image_list&id=eq.{}", escape(chapter)))?;
        let images = list(&d).next().map(|i| i["image_list"].clone()).unwrap_or_default();
        Ok(list(&images).map(|i| format!("{}/{}", self.url("images"), text(i).replace(' ', "%20"))).collect())
    }

    // ---- UAManga -------------------------------------------------------

    pub(super) fn uam_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let q = if query.is_empty() { String::new() } else { format!("&q={}", escape(query)) };
        let sort = if latest { "updated" } else { "popular" };
        let d = json(web, &format!("{}/api/catalog?sort={sort}&page={page}&limit={UAM_PER_PAGE}{q}", self.info().home), Send::Nothing)?;
        let titles = list(&d["items"]).map(|t| self.uam_title_of(t)).collect();
        Ok(Found { titles, more: UAM_PER_PAGE * (page as u64) < d["total"].as_u64().unwrap_or(0) })
    }

    fn uam_title_of(self, t: &Value) -> Title {
        Title::new(self, text(&t["slug"]), text(&t["name"]), text(&t["cover"]))
    }

    pub(super) fn uam_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let base = format!("{}/api/titles/{}", self.info().home, escape(url));
        let d = json(web, &base, Send::Nothing)?;
        if text(&d["slug"]).is_empty() {
            return Err(CHANGED.into());
        }
        let mut t = self.uam_title_of(&d);
        t.about = text(&d["description"]).to_string();
        for page in 1..100 {
            let d = json(web, &format!("{base}/chapters?page={page}&sort=asc&perpage=100"), Send::Nothing)?;
            t.chapters.extend(list(&d["items"]).map(|c| {
                let n = c["number"].as_f64().unwrap_or(0.0);
                // The number alone, as Mihon has it, is not unique on the site.
                Entry { url: format!("{}/{n}", t.url), name: one_line(text(&c["name"])), ..Entry::default() }
            }));
            if page >= d["pages"].as_u64().unwrap_or(1) {
                break;
            }
        }
        Ok(t)
    }

    pub(super) fn uam_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let (title, number) = chapter.rsplit_once('/').ok_or(CHANGED)?;
        let d = json(web, &format!("{}/api/titles/{}/chapters/{}", self.info().home, escape(title), escape(number)), Send::Nothing)?;
        let mut pages: Vec<&Value> = list(&d["pages"]).collect();
        pages.sort_by_key(|p| p["index"].as_i64());
        Ok(pages.into_iter().map(|p| text(&p["url"]).to_string()).collect())
    }
}

/// The JSON that follows a mark in a script.
fn json_after(script: &str, mark: &str) -> Option<Value> {
    let rest = &script[script.find(mark)? + mark.len()..];
    serde_json::Deserializer::from_str(rest).into_iter::<Value>().next()?.ok()
}

fn zeist_link(e: &Value) -> Option<&str> {
    list(&e["link"]).find(|l| l["rel"] == "alternate").map(|l| text(&l["href"])).filter(|l| !l.is_empty())
}

/// The label that a title's chapters have, which a script on its page names.
fn zeist_feed(root: ElementRef) -> Option<String> {
    let script = |what: &str| first(root, what).map(|s| s.text().collect::<String>());
    let quoted = |s: &str| {
        let s = s.trim_start_matches([' ', '=']);
        let q = s.chars().next().filter(|c| "'\"".contains(*c))?;
        s[1..].split(q).next().filter(|f| !f.is_empty()).map(str::to_string)
    };
    let named = |s: String, mark: &str| s.split_once(mark).and_then(|(_, rest)| quoted(rest));
    if let Some(f) = script("#clwd > script").and_then(|s| named(s, "clwd.run(")) {
        return Some(f);
    }
    // `/feeds/posts/default/-/Label?...`
    let old = first(root, "#myUL > script").map(|s| attr(s, "src")).and_then(|s| s.split_once("/-/"));
    if let Some((_, label)) = old {
        return label.split('?').next().and_then(|l| l.rsplit('/').next()).map(unescape);
    }
    let kept = |what: &str, name: &str| Some(attr_of(root, what, name).to_string()).filter(|l| !l.is_empty());
    let script = script("#latest > script").and_then(|s| named(s, "label"));
    script.or_else(|| kept(".chapter_get", "data-labelchapter")).or_else(|| kept("[data-label]", "data-label"))
}

/// Undoes `escape`.
fn unescape(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Google's pictures come in the size that the address names: `s0` is as
/// they are.
fn blogger(url: &str, size: &str) -> String {
    if !host(url).ends_with(".blogspot.com") && !host(url).ends_with(".googleusercontent.com") {
        return url.to_string();
    }
    let sized = |s: &str| s.starts_with(['s', 'w', 'h']) && s[1..].starts_with(|c: char| c.is_ascii_digit());
    let Some((head, name)) = url.rsplit_once('/') else { return url.to_string() };
    if let Some((id, _)) = name.rsplit_once('=').filter(|(_, s)| sized(s)) {
        return format!("{head}/{id}={size}");
    }
    match head.rsplit_once('/') {
        Some((start, s)) if sized(s) => format!("{start}/{size}/{name}"),
        _ if head.ends_with("/img/a") => format!("{url}={size}"),
        _ => url.to_string(),
    }
}

/// Puts together a value of a SvelteKit page, whose lists and objects hold
/// the places of their parts.
fn svelte(values: &[Value], at: i64, depth: u8) -> Value {
    let part = |v: &Value| svelte(values, v.as_i64().unwrap_or(-1), depth + 1);
    // A list that holds itself would never end.
    match usize::try_from(at).ok().and_then(|i| values.get(i)).filter(|_| depth < 12) {
        Some(Value::Object(o)) => o.iter().map(|(k, v)| (k.clone(), part(v))).collect::<serde_json::Map<_, _>>().into(),
        // A date is `["Date", "2026-…"]`.
        Some(Value::Array(a)) if a.first().is_some_and(Value::is_string) => a.get(1).cloned().unwrap_or_default(),
        Some(Value::Array(a)) => a.iter().map(part).collect::<Vec<_>>().into(),
        other => other.cloned().unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blogs() {
        assert_eq!(blogger("https://1.bp.blogspot.com/a/s1600/1.jpg", "s0"), "https://1.bp.blogspot.com/a/s0/1.jpg");
        assert_eq!(blogger("https://blogger.googleusercontent.com/img/a/AVv=w72-h72-c", "w600"), "https://blogger.googleusercontent.com/img/a/AVv=w600");
        assert_eq!(blogger("https://blogger.googleusercontent.com/img/a/AVv", "s0"), "https://blogger.googleusercontent.com/img/a/AVv=s0");
        assert_eq!(blogger("https://x.example/s1600/1.jpg", "s0"), "https://x.example/s1600/1.jpg");
        let feed = |page: &str| zeist_feed(Html::parse_document(page).root_element());
        assert_eq!(feed(r#"<div id="clwd"><script>clwd.run('One Piece');</script></div>"#).unwrap(), "One Piece");
        assert_eq!(feed(r#"<div id="myUL"><script src="/feeds/posts/default/-/A%20B?alt=json"></script></div>"#).unwrap(), "A B");
        assert_eq!(feed(r#"<div id="latest"><script>var label = 'C';</script></div>"#).unwrap(), "C");
        assert_eq!(feed("<p>"), None);
    }

    #[test]
    fn data_of_pages() {
        let v = json!([{"a": 1, "when": 3}, [2, 2], "x", ["Date", "2026"]]);
        assert_eq!(svelte(v.as_array().unwrap(), 0, 0), json!({"a": ["x", "x"], "when": "2026"}));
        // Endless ones come to an end.
        svelte(&[json!([0])], 0, 0);
        assert_eq!(json_after("export const env={\"A\":\"b\"};x", "env=").unwrap()["A"], "b");
        assert_eq!(json_after("nothing", "env="), None);
    }

    #[test]
    fn addresses_in_mihon() {
        let s = example("UAManga", "uk", "https://uam.example", "uamanga");
        assert_eq!(s.mihon_urls("name", "name/5.5"), ("name".into(), "5.5".into()));
        assert_eq!(s.hashes("name", "name/5.5")[0], format!("{:x}", md5::compute("5.5"))[..6]);
    }
}
