//! Reads the index of a repository of Mihon extensions as a list of sites.
//! The index names the sites; what each is made with stands in the source of
//! its extension, a few lines of which are fetched. No code is run, and only
//! sites with an engine in this app are taken.

use crate::backup::{fields, Value as Wire};
use crate::source::{servers, Engine};
use crate::web::{self, host, Send, Web};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// Small files, from a network made to serve them.
const FILES: &str = "cdn.jsdelivr.net";
const AT_ONCE: usize = 16;
/// An index is a megabyte or two unpacked.
const MAX_INDEX: u64 = 64 << 20;
const PKG: &str = "eu.kanade.tachiyomi.extension.";
/// Extensions for a server of the reader's own.
const SERVERS: [&str; 3] = ["all.komga", "all.kavita", "all.tachidesk"];

#[derive(Default, Debug, PartialEq)]
struct Source {
    id: u64,
    name: String,
    lang: String,
    home: String,
}

#[derive(Default, Debug, PartialEq)]
struct Extension {
    /// Language and name, such as `uk.zenko`.
    pkg: String,
    icon: String,
    version: u64,
    adult: bool,
    sources: Vec<Source>,
}

/// Makes a list of sites, as `source::parse_list` reads it, of whatever is at
/// `url`. A list of this app's own is returned as it is. `old` is what this
/// gave the last time, so that only changes are fetched; `known` tells the
/// domain a site is already known by; `tell` hears how far it is.
pub fn read(web: &dyn Web, url: &str, old: Option<&str>, adult: bool, known: &dyn Fn(u64) -> Option<String>, tell: &(dyn Fn(usize, usize) + Sync)) -> Result<String, String> {
    if let Some(home) = url.strip_prefix(servers::SERVER) {
        return servers::find(web, home);
    }
    let get = |url: &str| web.fetch(url, Send::Nothing, "", &|| false);
    let mut data = get(url)?;
    if let Some(folder) = url.strip_suffix("repo.json") {
        // Only tells about the repository, which has the index next to it.
        if serde_json::from_slice::<Value>(&data).is_ok_and(|v| v["meta"].is_object()) {
            data = get(&format!("{folder}index.min.json"))?;
        }
    }
    let Some(all) = index(&data) else { return Ok(String::from_utf8_lossy(&data).into_owned()) };
    if !all.is_empty() && all.iter().all(|e| SERVERS.contains(&e.pkg.as_str())) {
        return Err("This list is for a server of your own: use “Add a server”".into());
    }
    let old: Value = old.and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
    let all: Vec<Extension> = all.into_iter().filter(|e| adult || !e.adult).collect();
    convert(web, &all, &old, known, tell)
}

/// The extensions an index names; `None` if this is no index.
fn index(data: &[u8]) -> Option<Vec<Extension>> {
    if data.first().is_some_and(|b| matches!(b, b'{' | b'[')) {
        let v: Value = serde_json::from_slice(data).ok()?;
        return v["extensionList"]["extensions"].as_array().or(v.as_array()).map(|a| a.iter().map(from_json).collect());
    }
    let mut plain = Vec::new();
    let data = if data.starts_with(&[0x1f, 0x8b]) {
        flate2::read::MultiGzDecoder::new(data).take(MAX_INDEX).read_to_end(&mut plain).ok()?;
        &plain
    } else {
        data
    };
    let mut out = None;
    fields(data, |id, v| {
        if let (101, Wire::Bytes(list)) = (id, v) {
            let all: &mut Vec<Extension> = out.get_or_insert_default();
            fields(list, |id, v| {
                if let (1, Wire::Bytes(b)) = (id, v) {
                    all.push(from_wire(b)?);
                }
                Some(())
            })?;
        }
        Some(())
    })?;
    out
}

fn short(pkg: &str) -> String {
    pkg.strip_prefix(PKG).unwrap_or(pkg).to_string()
}

fn from_json(v: &Value) -> Extension {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let number = |v: &Value| v.as_u64().or(v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0);
    // The older form has other names for the same.
    let either = |v: &Value, a: &str, b: &str| if v[a].is_null() { v[b].clone() } else { v[a].clone() };
    let sources = v["sources"].as_array().into_iter().flatten();
    Extension {
        pkg: short(&text(&either(v, "packageName", "pkg"))),
        icon: text(&v["resources"]["iconUrl"]),
        version: number(&either(v, "versionCode", "code")),
        adult: v["contentWarning"] == "CONTENT_WARNING_NSFW" || v["nsfw"] == 1,
        sources: sources
            .map(|s| Source {
                id: number(&s["id"]),
                name: text(&s["name"]),
                lang: text(&either(s, "language", "lang")),
                home: text(&either(s, "homeUrl", "baseUrl")),
            })
            .collect(),
    }
}

fn from_wire(data: &[u8]) -> Option<Extension> {
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let mut e = Extension::default();
    fields(data, |id, v| {
        match (id, v) {
            (2, Wire::Bytes(b)) => e.pkg = short(&text(b)),
            (3, Wire::Bytes(b)) => fields(b, |id, v| {
                if let (2, Wire::Bytes(b)) = (id, v) {
                    e.icon = text(b);
                }
                Some(())
            })?,
            (5, Wire::Number(n)) => e.version = n,
            (7, Wire::Number(n)) => e.adult = n == 3,
            (8, Wire::Bytes(b)) => {
                let mut s = Source::default();
                fields(b, |id, v| {
                    match (id, v) {
                        (1, Wire::Number(n)) => s.id = n,
                        (2, Wire::Bytes(b)) => s.name = text(b),
                        (3, Wire::Bytes(b)) => s.lang = text(b),
                        (4, Wire::Bytes(b)) => s.home = text(b),
                        _ => {}
                    }
                    Some(())
                })?;
                e.sources.push(s);
            }
            _ => {}
        }
        Some(())
    })?;
    Some(e)
}

/// Where the sources of the extensions are, from the address of an icon:
/// `https://cdn.jsdelivr.net/gh/<owner>/<name>@<branch>/…`.
fn sources_at(all: &[Extension]) -> Option<(String, String)> {
    let start = format!("https://{FILES}/gh/");
    all.iter().find_map(|e| {
        let mut parts = e.icon.strip_prefix(&start)?.split('/');
        let (owner, repo) = (parts.next()?, parts.next()?);
        let (name, branch) = repo.split_once('@')?;
        let tree = format!("https://api.github.com/repos/{owner}/{name}/git/trees/{branch}?recursive=1");
        Some((format!("{start}{owner}/{repo}/"), tree))
    })
}

fn convert(web: &dyn Web, all: &[Extension], old: &Value, known: &dyn Fn(u64) -> Option<String>, tell: &(dyn Fn(usize, usize) + Sync)) -> Result<String, String> {
    web::set_pause(FILES, Duration::from_millis(10));
    let place = sources_at(all);
    let folder = |e: &Extension| format!("src/{}/", e.pkg.replacen('.', "/", 1));
    // The theme each was made with the last time, with the version.
    let mut themes: Map<String, Value> = old["themes"].as_object().cloned().unwrap_or_default();
    themes.retain(|pkg, _| all.iter().any(|e| e.pkg == *pkg));
    if let Some((files, _)) = &place {
        let new: Vec<&Extension> = all.iter().filter(|e| single(e).is_none() && themes.get(&e.pkg).is_none_or(|t| t[0] != e.version)).collect();
        let found = many(&new, tell, |e| {
            // The icon of some is that of their theme.
            if let Some((_, rest)) = e.icon.split_once("/lib-multisrc/") {
                return Ok(rest.split('/').next().unwrap_or_default().to_string());
            }
            let text = web.text(&format!("{files}{}build.gradle.kts", folder(e)), Send::Nothing);
            match text {
                Ok(t) => Ok(constant(&t, "theme").or_else(|| constant(&t, "themePkg")).unwrap_or_default()),
                Err(e) if e == web::GONE => Ok(String::new()),
                Err(e) => Err(e),
            }
        });
        let failed = found.iter().filter(|f| f.is_err()).count();
        if failed * 5 > new.len() {
            return Err(found.into_iter().find_map(|f| f.err()).unwrap_or_default());
        }
        for (e, theme) in new.iter().zip(found) {
            if let Ok(theme) = theme {
                themes.insert(e.pkg.clone(), json!([e.version, theme]));
            }
        }
    }
    let engine = |e: &Extension| single(e).or_else(|| Engine::parse(themes.get(&e.pkg)?[1].as_str()?));
    let ours: Vec<(&Extension, Engine)> = all.iter().filter_map(|e| Some((e, engine(e)?))).collect();

    // Some sites differ a little from others of their theme.
    let was = |e: &Extension| old["sites"].as_array()?.iter().find(|s| s["pkg"] == *e.pkg && s["version"] == e.version && !s["extra"].is_null());
    let ask: Vec<&(&Extension, Engine)> = ours.iter().filter(|(e, _)| was(e).is_none()).collect();
    let mut extras: HashMap<&str, Map<String, Value>> = HashMap::new();
    if let Some((files, tree)) = place.as_ref().filter(|_| !ask.is_empty()) {
        let names = kotlin(&web.text(tree, Send::Nothing)?);
        let found = many(&ask, tell, |(e, engine)| {
            let start = folder(e);
            let mut code = String::new();
            // Where this one's other addresses are.
            let shared = if *engine == Engine::LibGroup { "lib-multisrc/libgroup/" } else { &start };
            for path in names.iter().filter(|n| n.starts_with(&start) || n.starts_with(shared)) {
                code += &web.text(&format!("{files}{path}"), Send::Nothing)?;
            }
            Ok(extra(*engine, host(&e.sources.first().map_or("", |s| &s.home)), &code))
        });
        extras = ask.iter().zip(found).filter_map(|((e, _), x)| Some((e.pkg.as_str(), x.ok()?))).collect();
    }

    let (mut sites, mut taken) = (Vec::new(), HashSet::new());
    for (e, engine) in ours {
        let extra = was(e).and_then(|s| s["extra"].as_object().cloned()).or_else(|| extras.remove(e.pkg.as_str()));
        for s in &e.sources {
            let own = if engine.by_language() { format!("{}-{}", host(&s.home), s.lang.to_lowercase()) } else { host(&s.home).to_string() };
            // Other languages of the same site are not told apart. Some are
            // examples, for an address of one's own.
            if own.is_empty() || own.starts_with("127.") || !taken.insert(own.clone()) {
                continue;
            }
            let mut site = json!({"name": s.name, "lang": s.lang, "url": s.home, "engine": engine.code(), "id": s.id, "pkg": e.pkg, "version": e.version});
            if e.adult {
                site["adult"] = true.into();
            }
            // The site may have moved since titles from it were added.
            if let Some(key) = known(s.id).filter(|k| *k != own) {
                site["key"] = key.into();
            }
            for (k, v) in extra.iter().flatten() {
                site[k] = v.clone();
            }
            if let Some(extra) = &extra {
                site["extra"] = extra.clone().into();
            }
            sites.push(site);
        }
    }
    if sites.is_empty() {
        return Err("This list has no sites that this app can read".into());
    }
    Ok(json!({"sites": sites, "themes": themes}).to_string())
}

/// The engine of an extension for a single site, named as the engine is.
fn single(e: &Extension) -> Option<Engine> {
    let (_, name) = e.pkg.split_once('.')?;
    Engine::parse(name).filter(|e| e.alone())
}

/// Runs `job` for all, some at once, and gives the results in order.
fn many<T: Sync, R: std::marker::Send>(all: &[T], tell: &(dyn Fn(usize, usize) + Sync), job: impl Fn(&T) -> Result<R, String> + Sync) -> Vec<Result<R, String>> {
    let (next, done) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..AT_ONCE.min(all.len()) {
            s.spawn(|| {
                while let Some((i, one)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|i| Some((i, all.get(i)?))) {
                    let result = job(one);
                    let mut done = done.lock().unwrap();
                    done.push((i, result));
                    let n = done.len();
                    drop(done);
                    if n % 20 == 0 {
                        tell(n, all.len());
                    }
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}

/// Paths of the program texts in GitHub's list of all files.
fn kotlin(tree: &str) -> Vec<String> {
    let v: Value = serde_json::from_str(tree).unwrap_or_default();
    let paths = v["tree"].as_array().into_iter().flatten().filter_map(|f| f["path"].as_str());
    paths.filter(|p| (p.starts_with("src/") || p.starts_with("lib-multisrc/")) && p.ends_with(".kt")).map(str::to_string).collect()
}

/// The text that `name` is set to: `val name = "…"`, `name get() = "…"`.
fn constant(code: &str, name: &str) -> Option<String> {
    let part = |c: char| c.is_alphanumeric() || c == '_';
    code.match_indices(name).find_map(|(i, _)| {
        let rest = &code[i + name.len()..];
        if code[..i].ends_with(part) || rest.starts_with(part) {
            return None;
        }
        let (before, value) = rest.lines().next()?.split_once('"')?;
        let set = before.trim_end().ends_with('=');
        set.then(|| value.split('"').next().unwrap_or_default().to_string())
    })
}

/// What an engine has to know of a site besides its address.
fn extra(engine: Engine, host: &str, code: &str) -> Map<String, Value> {
    let get = |name: &str| constant(code, name).filter(|v| !v.contains('$'));
    let (mut out, mut urls) = (Map::new(), Map::new());
    let mut url = |key: &str, value: Option<String>| {
        if let Some(v) = value {
            urls.insert(key.into(), v.into());
        }
    };
    let path = match engine {
        Engine::Madara => get("mangaSubString"),
        Engine::Themesia => get("mangaUrlDirectory"),
        Engine::Zeist => get("chapterCategory"),
        Engine::FoolSlide => get("urlModifier"),
        Engine::Mmrcms => Some(get("itemPath").unwrap_or("manga".into())),
        // The number of the site: `val siteId: Int = 1`.
        Engine::LibGroup => code.split_once("siteId: Int = ").map(|c| c.1.chars().take_while(char::is_ascii_digit).collect()),
        _ => None,
    };
    let base = format!("https://{host}");
    match engine {
        Engine::Yii => {
            url("search", get("searchParam").map(|q| format!("{base}/search/?{q}=")));
            url("popular", get("popularPath").map(|p| format!("{base}/{p}")));
        }
        Engine::Zin => url("search", get("searchPath").map(|p| format!("{base}{p}"))),
        Engine::Zenko => {
            url("api", Some(format!("https://api.{host}")));
            url("images", Some(format!("https://storage.{host}")));
        }
        Engine::HoneyManga => {
            url("api", Some(format!("https://data.api.{host}")));
            url("search", Some(format!("https://search.api.{host}")));
            url("images", get("imgUrl"));
        }
        Engine::MangaDex => {
            url("api", Some(format!("https://api.{host}")));
            url("images", Some(format!("https://uploads.{host}")));
        }
        Engine::LibGroup => url("api", get("API_DOMAIN_DEFAULT")),
        Engine::ComixTopia => {
            url("api", get("API_KEY").map(|k| format!("https://supa.{host}/rest/v1?apikey={k}")));
            url("images", get("IMG_HOST"));
        }
        _ => {}
    }
    if let Some(p) = path {
        out.insert("path".into(), p.trim_matches('/').into());
    }
    if !urls.is_empty() {
        out.insert("urls".into(), urls.into());
    }
    if let Some(n) = pause(code) {
        out.insert("pause".into(), n.into());
    }
    out
}

/// Seconds between requests, where the extension waits longer than a second:
/// `rateLimit(1, 2.seconds)`.
fn pause(code: &str) -> Option<u64> {
    code.match_indices("rateLimit(").find_map(|(i, w)| {
        let (n, rest) = code[i + w.len()..].split_once(')')?.0.split_once(',')?;
        let (time, unit) = rest.trim().split_once('.')?;
        let time = time.parse::<u64>().ok()? * if unit.starts_with("minute") { 60 } else { 1 };
        let each = time.div_ceil(n.trim().parse::<u64>().ok().filter(|n| *n > 0)?);
        (each > 1).then_some(each)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers with files by the end of their address.
    struct Files(Vec<(&'static str, Vec<u8>)>, Mutex<Vec<String>>);

    impl Web for Files {
        fn fetch(&self, url: &str, _: Send, _: &str, _: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
            self.1.lock().unwrap().push(url.to_string());
            self.0.iter().find(|f| url.ends_with(f.0)).map(|f| f.1.clone()).ok_or(web::GONE.to_string())
        }
    }

    const ICON: &str = "https://cdn.jsdelivr.net/gh/o/r@main/src/x/res/i.png";

    fn repo(version: u64) -> Files {
        let ext = |pkg: &str, warn: &str, sources: Value| {
            json!({"name": pkg, "packageName": format!("{PKG}{pkg}"), "versionCode": version.to_string(), "contentWarning": format!("CONTENT_WARNING_{warn}"),
                "resources": {"iconUrl": ICON}, "sources": sources})
        };
        let source = |id: &str, name: &str, lang: &str, url: &str| json!({"id": id, "name": name, "language": lang, "homeUrl": url});
        let index = json!({"extensionList": {"extensions": [
            ext("uk.zenko", "MIXED", json!([source("11", "Zenko", "uk", "https://zenko.example")])),
            ext("en.a", "SAFE", json!([source("12", "A", "en", "https://a.example"), source("13", "A", "fr", "https://a.example")])),
            ext("en.b", "NSFW", json!([source("14", "B", "en", "https://b.example")])),
            ext("en.c", "SAFE", json!([source("15", "C", "en", "https://c.example")])),
        ]}});
        let tree = json!({"tree": [{"path": "src/en/a/src/p/A.kt"}, {"path": "src/en/a/res/i.png"}, {"path": "src/en/b/src/p/B.kt"}]});
        let files = vec![
            ("index.json", index.to_string().into_bytes()),
            ("recursive=1", tree.to_string().into_bytes()),
            ("en/a/build.gradle.kts", b"keiyoushi {\n    name = \"A\"\n    theme = \"madara\"\n}".to_vec()),
            ("en/b/build.gradle.kts", b"theme = \"mangathemesia\"".to_vec()),
            ("en/c/build.gradle.kts", b"theme = \"something\"".to_vec()),
            ("A.kt", b"override val mangaSubString = \"read\"\nrateLimit(1, 2.seconds)".to_vec()),
            ("B.kt", b"".to_vec()),
        ];
        Files(files, Mutex::default())
    }

    #[test]
    fn an_index_becomes_a_list() {
        let web = repo(3);
        let known = |id: u64| (id == 12).then(|| "old.example".to_string());
        let list = read(&web, "https://x.example/index.json", None, false, &known, &|_, _| {}).unwrap();
        let sites = crate::source::parse_list(&list, "r").unwrap();
        assert_eq!(sites.len(), 2);
        let (zenko, a) = (&sites[0], &sites[1]);
        assert_eq!((zenko.engine, zenko.urls["api"].as_str(), zenko.mihon), (Engine::Zenko, "https://api.zenko.example", Some(11)));
        assert_eq!((a.engine, a.path.as_str(), a.pause, a.home.as_str()), (Engine::Madara, "read", 2, "https://a.example"));
        // It has moved, and is still the site it was.
        assert_eq!(a.id, "old.example");
        // Nothing but the index is fetched where nothing has changed.
        web.1.lock().unwrap().clear();
        let again = read(&web, "https://x.example/index.json", Some(&list), false, &known, &|_, _| {}).unwrap();
        assert_eq!((again.as_str(), web.1.lock().unwrap().len()), (list.as_str(), 1));
        // Those for adults only when asked for.
        let list = read(&web, "https://x.example/index.json", Some(&list), true, &known, &|_, _| {}).unwrap();
        let sites = crate::source::parse_list(&list, "r").unwrap();
        assert!(sites.len() == 3 && sites[2].adult && !sites[0].adult);
    }

    #[test]
    fn other_forms() {
        // Lists of this app's own pass through.
        let web = Files(vec![("list.json", b"{\"sites\":[]}".to_vec())], Mutex::default());
        assert_eq!(read(&web, "https://x.example/list.json", None, false, &|_| None, &|_, _| {}).unwrap(), "{\"sites\":[]}");
        // Repositories for servers say where these are added.
        let meta = b"{\"meta\":{\"name\":\"K\"}}".to_vec();
        let old = format!("[{{\"pkg\":\"{PKG}all.komga\",\"code\":51,\"nsfw\":0,\"sources\":[{{\"name\":\"Komga\",\"lang\":\"all\",\"id\":\"45\",\"baseUrl\":\"\"}}]}}]");
        let web = Files(vec![("repo.json", meta), ("index.min.json", old.into_bytes())], Mutex::default());
        assert!(read(&web, "https://x.example/repo.json", None, false, &|_| None, &|_, _| {}).unwrap_err().contains("server"));
        // The packed form: one extension with one source.
        let field = |id: u8, b: &[u8]| [&[id << 3 | 2, b.len() as u8], b].concat();
        let source = [vec![8, 7], field(2, b"S"), field(3, b"en"), field(4, b"https://s.example")].concat();
        let ext = [field(2, format!("{PKG}en.s").as_bytes()), field(3, &field(2, b"icon")), vec![40, 9, 56, 3], field(8, &source)].concat();
        let list = field(1, &ext);
        let data = [vec![0xaa, 6, list.len() as u8], list].concat();
        let source = Source { id: 7, name: "S".into(), lang: "en".into(), home: "https://s.example".into() };
        let want = Extension { pkg: "en.s".into(), icon: "icon".into(), version: 9, adult: true, sources: vec![source] };
        assert_eq!(index(&data), Some(vec![want]));
        assert_eq!(index(b"<html>"), None);
    }

    #[test]
    fn constants() {
        let code = "val aTheme = \"no\"\nprivate val theme get() = \"a\"\nval other: String = \"b\"\nif (x == \"theme\") y";
        assert_eq!((constant(code, "theme").as_deref(), constant(code, "other").as_deref()), (Some("a"), Some("b")));
        assert_eq!((pause("rateLimit(1, 2.seconds)"), pause("rateLimit(3, 1.seconds)"), pause("rateLimit(14, 1.minutes) {")), (Some(2), None, Some(5)));
    }
}
