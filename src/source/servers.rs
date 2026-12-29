//! Servers of the user's own: Komga and Kavita. The key goes with every
//! request, see `web::set_key`.

use super::*;
use crate::web::{self, GONE, KEY, LOCKED};

const CHANGED: &str = "The site has changed, cannot read it";
const PER_PAGE: usize = 30;
/// How the address of a server starts where one of a list is expected.
pub const SERVER: &str = "server+";
/// The language group such sites are in.
pub const OWN: &str = "own";
/// Kavita's number for "no volume" and "no chapter"; more is for specials.
const KAVITA_NONE: f64 = 100000.0;

/// Finds out what is at the address of a server and makes a list of it, which
/// holds this one site.
pub(crate) fn find(web: &dyn Web, home: &str) -> Result<String, String> {
    let komga = json(web, &format!("{home}/api/v1/series?size=1"), Send::Nothing);
    let engine = match komga {
        Ok(d) if d["content"].is_array() => Engine::Komga,
        komga => match kavita_token(web, home) {
            Ok(()) => Engine::Kavita,
            Err(e) if e == LOCKED || komga.is_err_and(|e| e == LOCKED) => return Err(LOCKED.into()),
            Err(e) if e == GONE || e == CHANGED || e.contains("answered with") => return Err("There is no Komga or Kavita at this address".into()),
            Err(e) => return Err(e),
        },
    };
    let name = if engine == Engine::Komga { "Komga" } else { "Kavita" };
    Ok(json!({"sites": [{"name": name, "lang": OWN, "url": home, "engine": engine.code()}]}).to_string())
}

/// Kavita wants a pass that it gives for the key.
fn kavita_token(web: &dyn Web, home: &str) -> Result<(), String> {
    let d = json(web, &format!("{home}/api/Plugin/authenticate?apiKey={KEY}&pluginName=RustManga"), Send::Json("{}"))?;
    let token = text(&d["token"]);
    if token.is_empty() {
        return Err(CHANGED.into());
    }
    web::set_token(home, token);
    Ok(())
}

impl Site {
    // ---- Komga ---------------------------------------------------------

    fn komga(self, web: &dyn Web, path: &str) -> Result<Value, String> {
        json(web, &format!("{}/api/v1{path}", self.info().home), Send::Nothing)
    }

    pub(super) fn komga_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        let order = match query {
            "" if latest => "&sort=lastModified,desc".to_string(),
            "" => "&sort=metadata.titleSort,asc".into(),
            q => format!("&search={}", escape(q)),
        };
        let d = self.komga(web, &format!("/series?page={}&size={PER_PAGE}&deleted=false{order}", page - 1))?;
        Ok(Found { titles: list(&d["content"]).map(|s| self.komga_title_of(s)).collect(), more: d["last"] == false })
    }

    fn komga_title_of(self, s: &Value) -> Title {
        let (id, name) = (text(&s["id"]), text(&s["metadata"]["title"]));
        let name = if name.is_empty() { text(&s["name"]) } else { name };
        Title::new(self, &format!("/series/{id}"), name, &format!("/api/v1/series/{id}/thumbnail"))
    }

    pub(super) fn komga_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let s = self.komga(web, url)?;
        let mut t = self.komga_title_of(&s);
        let summary = [&s["metadata"]["summary"], &s["booksMetadata"]["summary"]].map(text);
        t.about = summary.into_iter().find(|s| !s.is_empty()).unwrap_or_default().to_string();
        let books = self.komga(web, &format!("{url}/books?unpaged=true&media_status=READY&deleted=false&sort=metadata.numberSort,asc"))?;
        // Books of text have no pages to show.
        let text_only = |b: &&Value| b["media"]["mediaProfile"] == "EPUB" && b["media"]["epubDivinaCompatible"] != true;
        for b in list(&books["content"]).filter(|b| !text_only(b)) {
            let (number, name) = (text(&b["metadata"]["number"]), text(&b["metadata"]["title"]));
            // Most are named after their file, which has the number.
            let name = if name.contains(number) { name.to_string() } else { format!("{number} - {name}") };
            t.chapters.push(Entry { url: format!("/books/{}", text(&b["id"])), name: one_line(&name), ..Entry::default() });
        }
        Ok(t)
    }

    pub(super) fn komga_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let d = self.komga(web, &format!("{chapter}/pages"))?;
        let page = |p: &Value| {
            let known = ["image/jpeg", "image/png", "image/gif", "image/webp", "image/avif"].contains(&text(&p["mediaType"]));
            let convert = if known { "" } else { "?convert=jpeg" };
            format!("/api/v1{chapter}/pages/{}{convert}", any(&p["number"]))
        };
        Ok(list(&d).map(page).collect())
    }

    // ---- Kavita --------------------------------------------------------

    fn kavita(self, web: &dyn Web, path: &str, body: Send) -> Result<Value, String> {
        let home = &self.info().home;
        let url = format!("{home}/api{path}");
        match json(web, &url, body) {
            // The pass is only good for a time.
            Err(e) if e == LOCKED => kavita_token(web, home).and_then(|_| json(web, &url, body)),
            other => other,
        }
    }

    fn kavita_title_of(self, id: &Value, name: &Value) -> Title {
        let id = any(id);
        Title::new(self, &format!("/series/{id}"), text(name), &format!("/api/image/series-cover?seriesId={id}&apiKey={KEY}"))
    }

    pub(super) fn kavita_search(self, web: &dyn Web, query: &str, latest: bool, page: usize) -> Result<Found, String> {
        if !query.is_empty() {
            let d = self.kavita(web, &format!("/Search/search?includeChapterAndFiles=false&queryString={}", escape(query)), Send::Nothing)?;
            return Ok(Found { titles: list(&d["series"]).map(|s| self.kavita_title_of(&s["seriesId"], &s["name"])).collect(), more: false });
        }
        // By the last chapter added, or by name.
        let sort = json!({"sortField": if latest { 4 } else { 1 }, "isAscending": !latest});
        let ask = json!({"id": 0, "entityType": 0, "statements": [], "combination": 1, "limitTo": 0, "sortOptions": sort}).to_string();
        let d = self.kavita(web, &format!("/Series/all-v2?PageNumber={page}&PageSize={PER_PAGE}"), Send::Json(&ask))?;
        let titles: Vec<Title> = list(&d).map(|s| self.kavita_title_of(&s["id"], &s["name"])).collect();
        Ok(Found { more: titles.len() == PER_PAGE, titles })
    }

    pub(super) fn kavita_title(self, web: &dyn Web, url: &str) -> Result<Title, String> {
        let id = url.rsplit('/').next().unwrap_or(url);
        let s = self.kavita(web, &format!("/Series/{id}"), Send::Nothing)?;
        let mut t = self.kavita_title_of(&s["id"], &s["name"]);
        let about = self.kavita(web, &format!("/Series/metadata?seriesId={id}"), Send::Nothing).unwrap_or_default();
        t.about = plain(text(&about["summary"]));
        let volumes = self.kavita(web, &format!("/Series/volumes?seriesId={id}"), Send::Nothing)?;
        let number = |v: &Value| v["minNumber"].as_f64().unwrap_or(0.0);
        let mut chapters: Vec<((f64, f64), Entry)> = Vec::new();
        for v in list(&volumes) {
            for c in list(&v["chapters"]) {
                let (volume, chapter) = (number(v), number(c));
                let title = [&c["titleName"], &c["range"], &c["title"]].map(text).into_iter().find(|t| !t.is_empty()).unwrap_or_default();
                let loose = volume.abs() >= KAVITA_NONE;
                let name = if c["isSpecial"] == true {
                    title.to_string()
                } else if chapter.abs() >= KAVITA_NONE {
                    format!("Volume {volume}")
                } else {
                    let volume = if loose { String::new() } else { format!("Volume {volume} ") };
                    let name = text(&c["titleName"]);
                    format!("{volume}Chapter {chapter}{}", if name.is_empty() { String::new() } else { format!(": {name}") })
                };
                // Chapters outside of volumes are the newest, specials last.
                let place = if loose { KAVITA_NONE + f64::from(c["isSpecial"] == true) } else { volume };
                chapters.push(((place, chapter), Entry { url: format!("/chapter/{}", any(&c["id"])), name: one_line(&name), ..Entry::default() }));
            }
        }
        chapters.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        t.chapters = chapters.into_iter().map(|c| c.1).collect();
        Ok(t)
    }

    pub(super) fn kavita_pages(self, web: &dyn Web, chapter: &str) -> Result<Vec<String>, String> {
        let id = chapter.rsplit('/').next().unwrap_or(chapter);
        // This also makes the server take the pages out of the file.
        let d = self.kavita(web, &format!("/Reader/chapter-info?chapterId={id}&extractPdf=true"), Send::Nothing)?;
        let page = |n| format!("/api/Reader/image?chapterId={id}&page={n}&extractPdf=true&apiKey={KEY}");
        Ok((0..d["pages"].as_u64().unwrap_or(0)).map(page).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Answers as Kavita does; the pass is refused once.
    struct Kavita(Mutex<Vec<String>>);

    impl Web for Kavita {
        fn fetch(&self, url: &str, _: Send, _: &str, _: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
            let path = url.strip_prefix("http://nas:5000/k/api/").unwrap();
            let mut asked = self.0.lock().unwrap();
            let again = asked.iter().any(|a| a == path);
            asked.push(path.to_string());
            let reply = match path.split('?').next().unwrap() {
                "v1/series" => return Err(GONE.into()),
                "Plugin/authenticate" => json!({"token": "t"}),
                "Series/7" if !again => return Err(LOCKED.into()),
                "Series/7" => json!({"id": 7, "name": "Title"}),
                "Series/metadata" => json!({"summary": "About"}),
                "Series/volumes" => json!([
                    {"minNumber": 100000, "chapters": [{"id": 5, "minNumber": 100000, "isSpecial": true, "range": "Extra"}]},
                    {"minNumber": -100000, "chapters": [{"id": 4, "minNumber": 12.5, "titleName": "Name"}]},
                    {"minNumber": 2, "chapters": [{"id": 3, "minNumber": -100000}]},
                    {"minNumber": 1, "chapters": [{"id": 2, "minNumber": 2}, {"id": 1, "minNumber": 1}]}
                ]),
                "Reader/chapter-info" => json!({"pages": 2}),
                other => panic!("{other}"),
            };
            Ok(reply.to_string().into_bytes())
        }
    }

    #[test]
    fn kavita() {
        let web = Kavita(Mutex::default());
        let list = find(&web, "http://nas:5000/k").unwrap();
        let site = Site::add(parse_list(&list, "server+http://nas:5000/k").unwrap().remove(0));
        assert_eq!((site.name(), site.info().home.as_str()), ("Kavita", "http://nas:5000/k"));
        let t = site.title(&web, "/series/7").unwrap();
        assert_eq!((t.name.as_str(), t.about.as_str()), ("Title", "About"));
        assert_eq!(t.cover, "http://nas:5000/k/api/image/series-cover?seriesId=7&apiKey={key}");
        let names: Vec<&str> = t.chapters.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Volume 1 Chapter 1", "Volume 1 Chapter 2", "Volume 2", "Chapter 12.5: Name", "Extra"]);
        let pages = site.pages(&web, "/chapter/3").unwrap();
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[1].url, "http://nas:5000/k/api/Reader/image?chapterId=3&page=1&extractPdf=true&apiKey={key}");
    }
}
