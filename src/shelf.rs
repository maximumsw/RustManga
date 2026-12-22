//! Online titles in the library, with their chapter lists, kept in a file so
//! that the library is there without a connection.

use crate::source::{Entry, Site, Title};
use serde_json::{json, Value};
use std::path::PathBuf;

#[derive(Default)]
pub struct Shelf {
    file: Option<PathBuf>,
    pub titles: Vec<Title>,
    /// Titles of sites not known now, kept as they are until their list arrives.
    unknown: Vec<Value>,
}

impl Shelf {
    pub fn load(file: Option<PathBuf>) -> Shelf {
        let text = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
        let data: Value = text.as_ref().and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
        if let (true, Some(f), Some(_)) = (data.is_null(), &file, &text) {
            // Out of the way of the next save, but not lost.
            let _ = std::fs::rename(f, f.with_extension("damaged"));
        }
        let mut shelf = Shelf { file, titles: Vec::new(), unknown: data.as_array().cloned().unwrap_or_default() };
        shelf.revive();
        shelf
    }

    /// Reads the titles whose sites have become known; true if there were any.
    pub fn revive(&mut self) -> bool {
        let before = self.titles.len();
        for v in std::mem::take(&mut self.unknown) {
            match read(&v) {
                Some(t) => self.titles.push(t),
                None if v["site"].as_str().is_some_and(|d| Site::by_domain(d).is_none()) => self.unknown.push(v),
                None => {}
            }
        }
        self.titles.len() > before
    }

    /// Whether some titles wait for their site to become known.
    pub fn waiting(&self) -> bool {
        !self.unknown.is_empty()
    }

    pub fn find(&mut self, site: Site, url: &str) -> Option<&mut Title> {
        self.titles.iter_mut().find(|t| t.site == site && t.url == url)
    }

    /// All titles as they are kept in the file.
    pub fn data(&self) -> Value {
        self.titles.iter().map(write).chain(self.unknown.iter().cloned()).collect::<Vec<_>>().into()
    }

    /// Adds the titles of another shelf's `data` that are not here; returns
    /// how many there were.
    pub fn merge(&mut self, data: &Value) -> usize {
        let mut added = 0;
        for v in data.as_array().into_iter().flatten() {
            let same = |a: &Value| a["site"] == v["site"] && a["url"] == v["url"];
            if self.unknown.iter().any(same) {
                continue;
            }
            match read(v) {
                Some(t) if self.find(t.site, &t.url).is_none() => self.titles.push(t),
                None if v["site"].as_str().is_some_and(|d| Site::by_domain(d).is_none()) => self.unknown.push(v.clone()),
                _ => continue,
            }
            added += 1;
        }
        added
    }

    pub fn save(&self) {
        let Some(file) = &self.file else { return };
        // Written aside first, so a crash cannot leave a half-written file.
        let tmp = file.with_extension("tmp2");
        let _ = std::fs::write(&tmp, self.data().to_string()).and_then(|_| std::fs::rename(&tmp, file));
    }
}

fn read(v: &Value) -> Option<Title> {
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let chapter =
        |c: &Value| Entry { url: text(&c[0]), name: text(&c[1]), group: text(&c[2]), found: c[3].as_u64().unwrap_or(0) };
    Some(Title {
        site: Site::by_domain(v["site"].as_str()?)?,
        url: v["url"].as_str()?.to_string(),
        name: text(&v["name"]),
        cover: text(&v["cover"]),
        about: text(&v["about"]),
        chapters: v["chapters"].as_array()?.iter().map(chapter).collect(),
        checked: v["checked"].as_u64().unwrap_or(0),
    })
}

fn write(t: &Title) -> Value {
    let chapter = |c: &Entry| match c.found {
        0 => json!([c.url, c.name, c.group]),
        f => json!([c.url, c.name, c.group, f]),
    };
    let chapters: Vec<Value> = t.chapters.iter().map(chapter).collect();
    json!({
        "site": t.site.domain(), "url": t.url, "name": t.name, "cover": t.cover,
        "about": t.about, "checked": t.checked, "chapters": chapters,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_restart() {
        let file = std::env::temp_dir().join(format!("rustmanga-shelf-{}.json", std::process::id()));
        let mut t = Title::new(crate::source::example("Zenko", "uk", "https://zenko.online", "zenko"), "/titles/1", "Назва \"у лапках\"", "https://a/b");
        t.chapters.push(Entry { url: "/titles/1/2".into(), name: "Розділ 1".into(), group: "Т".into(), found: 0 });
        t.chapters.push(Entry { url: "/titles/1/3".into(), name: "Розділ 2".into(), group: "".into(), found: 9 });
        t.checked = 5;
        let shelf = Shelf { file: Some(file.clone()), titles: vec![t.clone()], unknown: Vec::new() };
        shelf.save();
        assert_eq!(Shelf::load(Some(file.clone())).titles, [t]);
        // A title of a site not known yet stays in the file.
        let other = r#"{"site":"later.example","url":"/t","name":"N","chapters":[]}"#;
        let text = std::fs::read_to_string(&file).unwrap().replacen('[', &format!("[{other},"), 1);
        std::fs::write(&file, text).unwrap();
        let shelf = Shelf::load(Some(file.clone()));
        assert!(shelf.waiting() && shelf.titles.len() == 1);
        shelf.save();
        assert!(std::fs::read_to_string(&file).unwrap().contains("later.example"));
        std::fs::write(&file, "{broken").unwrap();
        assert!(Shelf::load(Some(file.clone())).titles.is_empty());
        std::fs::remove_file(file.with_extension("damaged")).unwrap();
    }
}
