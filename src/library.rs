//! Finds manga in Mihon-style storage folders, which are only ever read, and
//! joins them with titles from online sources.

use crate::archive::{self, MAX_PAGE_BYTES};
use crate::bitmap::Bitmap;
use crate::names::{chapter_number, download_hash, natural_cmp, strip_download_hash};
use crate::source::{Remote, Site, Title};
use crate::store::{Progress, Store};
use crate::web::{Send, Web};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

const IMAGES: [&str; 7] = ["jpg", "jpeg", "png", "webp", "gif", "bmp", "avif"];
const UNSUPPORTED: [&str; 3] = ["mobi", "azw3", "djvu"];

#[derive(Default, Clone, Debug)]
pub struct Chapter {
    pub name: String,
    /// Tells chapters apart: the file, or `Site::id` for online ones.
    pub path: PathBuf,
    /// What to read. Online chapters have none until they are downloaded.
    pub file: Option<PathBuf>,
    /// Address within the site, for online chapters.
    pub url: Option<String>,
    /// Translators, where the site tells.
    pub group: String,
    /// When a site's chapter was first seen, as `Entry::found`.
    pub found: u64,
}

/// What a title has in addition when it comes from a site.
#[derive(Clone, Debug)]
pub struct Online {
    pub site: Site,
    pub url: String,
    pub cover: String,
    pub about: String,
    /// In the library, rather than just being looked at.
    pub kept: bool,
}

#[derive(Clone, Debug)]
pub struct Manga {
    pub title: String,
    pub source: String,
    /// Tells titles apart, like a chapter's `path`.
    pub path: PathBuf,
    pub cover: Option<PathBuf>,
    /// In reading order, first chapter first.
    pub chapters: Vec<Chapter>,
    pub online: Option<Online>,
}

#[derive(Clone, Debug)]
pub enum Page {
    File(PathBuf),
    /// By its position in the ZIP.
    Zip(PathBuf, usize),
    /// A stretch of bytes, as in TAR files.
    Part(PathBuf, u64, u64),
    /// In a RAR or 7Z file, by its position there.
    Packed(PathBuf, usize),
    /// Of a PDF file, by its number from 0.
    Pdf(PathBuf, usize),
    Online(Remote),
}

#[derive(Default)]
pub struct Scan {
    pub bases: Vec<PathBuf>,
    pub manga: Vec<Manga>,
    /// Chapters skipped because their format is not supported.
    pub skipped: usize,
}

pub fn key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn extension(name: &str) -> String {
    name.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_lowercase())
}

pub(crate) fn is_image(name: &str) -> bool {
    let base = name.rsplit('/').next().unwrap_or(name);
    !base.starts_with('.') && !name.contains("__MACOSX") && IMAGES.contains(&extension(base).as_str())
}

/// Visible entries of a folder; unreadable folders count as empty.
pub(crate) fn entries(dir: &Path) -> Vec<PathBuf> {
    let Ok(read) = fs::read_dir(dir) else { return Vec::new() };
    read.flatten().map(|e| e.path()).filter(|p| !name(p).starts_with('.')).collect()
}

pub(crate) fn subdirs(dir: &Path) -> Vec<PathBuf> {
    entries(dir).into_iter().filter(|p| p.is_dir()).collect()
}

/// Where to look for manga.
#[derive(Clone, Debug, PartialEq)]
pub enum Root {
    /// A phone's shared storage: only Mihon-style folders in it count.
    Storage(PathBuf),
    /// A folder the user picked: a Mihon folder, a folder of titles, or a
    /// single title.
    Folder(PathBuf),
}

/// Folders with Mihon's layout directly inside `dir`.
fn mihon_folders(dir: &Path) -> Vec<PathBuf> {
    let mut found = subdirs(dir);
    found.retain(|d| {
        let n = name(d).to_lowercase();
        let known = ["mihon", "tachiyomi", "rustmanga"].contains(&n.as_str());
        let (local, downloads) = (d.join("local").is_dir(), d.join("downloads").is_dir());
        n != "android" && ((local && downloads) || (known && (local || downloads)))
    });
    found
}

pub fn scan(root: &Root) -> Scan {
    scan_all(Some(root), None)
}

/// Also looks into the app's own folder, `own`.
pub fn scan_all(root: Option<&Root>, own: Option<&Path>) -> Scan {
    let mut scan = Scan::default();
    let mut bases = match root {
        None => Vec::new(),
        Some(root) => bases(root),
    };
    let found_none = bases.is_empty();
    bases.extend(own.filter(|o| o.join("downloads").is_dir() && !bases.iter().any(|b| b == o)).map(Path::to_path_buf));
    for base in &bases {
        for m in subdirs(&base.join("local")) {
            add_manga(&mut scan, m, "Local", false);
        }
        for source in subdirs(&base.join("downloads")) {
            let label = name(&source);
            for m in subdirs(&source) {
                add_manga(&mut scan, m, &label, true);
            }
        }
    }
    scan.bases = bases;
    if let (Some(Root::Folder(dir)), true) = (root, found_none) {
        let before = scan.manga.len();
        for m in subdirs(dir) {
            add_manga(&mut scan, m, "Local", false);
        }
        if scan.manga.len() == before {
            add_manga(&mut scan, dir.clone(), "Local", false);
        }
        scan.bases.push(dir.clone());
    }
    scan.manga.sort_by(|a, b| natural_cmp(&a.title, &b.title));
    scan
}

fn add_manga(scan: &mut Scan, path: PathBuf, source: &str, download: bool) {
    let title = name(&path);
    let mut chapters = Vec::new();
    let mut cover = None;
    for p in entries(&path) {
        let file = name(&p);
        let ext = extension(&file);
        let label = if p.is_dir() {
            // "_tmp" folders are downloads Mihon has not finished.
            if file.ends_with("_tmp") || !entries(&p).iter().any(|f| is_image(&name(f))) {
                continue;
            }
            file.as_str()
        } else if let Some(stem) = archive::stem(&file) {
            stem
        } else {
            if is_image(&file) && file.to_lowercase().starts_with("cover.") {
                cover = Some(p);
            } else if UNSUPPORTED.contains(&ext.as_str()) {
                scan.skipped += 1;
            }
            continue;
        };
        let label = if download { strip_download_hash(label) } else { label };
        chapters.push(Chapter {
            name: label.to_string(),
            file: Some(p.clone()),
            path: p,
            url: None,
            group: String::new(),
            found: 0,
        });
    }
    if chapters.is_empty() {
        return;
    }
    sort_chapters(&title, &mut chapters);
    scan.manga.push(Manga { title, source: source.to_string(), path, cover, chapters, online: None });
}

fn bases(root: &Root) -> Vec<PathBuf> {
    match root {
        Root::Storage(dir) => mihon_folders(dir),
        Root::Folder(dir) if dir.join("local").is_dir() || dir.join("downloads").is_dir() => vec![dir.clone()],
        Root::Folder(dir) => mihon_folders(dir),
    }
}

/// Gives a title what is known about the same one of another site. As in Mihon,
/// chapters are told by their numbers, and all up to the last read one count
/// as read, unless the old title has that very number unread.
pub fn transfer(store: &mut Store, old: &Manga, new: &Manga) {
    let known: Vec<((f64, f64), Progress, bool)> = old
        .chapters
        .iter()
        .filter_map(|c| Some((chapter_number(&old.title, &c.name)?, store.progress(&key(&c.path)), store.bookmarked(&key(&c.path)))))
        .collect();
    let last = known.iter().filter(|k| k.1.read).map(|k| k.0 .1).fold(f64::MIN, f64::max);
    for c in &new.chapters {
        let Some((volume, n)) = chapter_number(&new.title, &c.name) else { continue };
        // Numbers may start again in each volume, if both sites name them.
        let same = |k: &&((f64, f64), Progress, bool)| k.0 .1 == n && (volume == 0.0 || k.0 .0 == 0.0 || k.0 .0 == volume);
        let same: Vec<_> = known.iter().filter(same).collect();
        let k = key(&c.path);
        let mut p = store.progress(&k);
        p.read |= if same.is_empty() { n <= last } else { same.iter().any(|s| s.1.read) };
        for (_, was, marked) in same {
            p.page = p.page.max(was.page);
            p.time = p.time.max(was.time);
            if *marked {
                store.set_bookmark(&k, true);
            }
        }
        store.set_progress(&k, p);
    }
    let (from, to) = (key(&old.path), key(&new.path));
    store.carry(&from, &to, new.online.as_ref().is_some_and(|o| !o.kept));
    if let Some(t) = store.spent.remove(&from) {
        let here = store.spent.entry(to).or_default();
        here.secs += t.secs;
        here.brought += t.brought;
    }
    store.touch();
}

/// The library as shown: local titles, the online ones in `kept`, and the
/// one being looked at. An online title takes in what is already downloaded
/// of it. `saved` holds downloads made since the last scan, by chapter.
///
/// The second part lists files and folders that are now shown as something
/// online, so that reading progress can move along.
pub fn join(
    local: &[Manga],
    kept: &[Title],
    look: Option<&Title>,
    saved: &HashMap<PathBuf, PathBuf>,
) -> (Vec<Manga>, Vec<(PathBuf, PathBuf)>) {
    let mut taken = vec![false; local.len()];
    let mut moved = Vec::new();
    let mut out = Vec::new();
    let titles = kept.iter().map(|t| (t, true)).chain(look.map(|t| (t, false)));
    for (t, kept) in titles {
        let mut manga = Manga {
            title: t.name.clone(),
            source: t.site.folder().to_string(),
            path: t.id(),
            cover: None,
            chapters: Vec::with_capacity(t.chapters.len()),
            online: Some(Online {
                site: t.site,
                url: t.url.clone(),
                cover: t.cover.clone(),
                about: t.about.clone(),
                kept,
            }),
        };
        // Downloads by the hash in their names.
        let mut hashes = HashMap::new();
        for (i, c) in t.chapters.iter().enumerate() {
            for h in t.site.hashes(&t.url, &c.url) {
                hashes.entry(h).or_insert(i);
            }
            let path = t.site.id(&c.url);
            manga.chapters.push(Chapter {
                name: c.name.clone(),
                file: saved.get(&path).cloned(),
                path,
                url: Some(c.url.clone()),
                group: c.group.clone(),
                found: c.found,
            });
        }
        let mut rest = Vec::new();
        for (i, m) in local.iter().enumerate() {
            if taken[i] || !same(&m.source, &t.site.folder()) {
                continue;
            }
            let online = |c: &Chapter| {
                let file = name(&c.path);
                let stem = archive::stem(&file).unwrap_or(&file);
                download_hash(stem).and_then(|h| hashes.get(h).copied())
            };
            if !same(&m.title, &t.name) && !m.chapters.iter().any(|c| online(c).is_some()) {
                continue;
            }
            for c in &m.chapters {
                match online(c) {
                    Some(n) => {
                        let twin = &mut manga.chapters[n];
                        twin.file.get_or_insert_with(|| c.path.clone());
                        moved.push((c.path.clone(), twin.path.clone()));
                    }
                    None => rest.push(c.clone()),
                }
            }
            manga.cover = manga.cover.take().or_else(|| m.cover.clone());
            if kept {
                taken[i] = true;
                moved.push((m.path.clone(), manga.path.clone()));
            }
        }
        // Older versions of Mihon put no hash into names.
        rest.retain(|c| {
            let Some(n) = by_number(&manga, c) else { return true };
            manga.chapters[n].file = Some(c.path.clone());
            moved.push((c.path.clone(), manga.chapters[n].path.clone()));
            false
        });
        // Files the site does not list (any more) go where their number says.
        if !rest.is_empty() {
            manga.chapters.extend(rest);
            sort_chapters(&manga.title, &mut manga.chapters);
        }
        out.push(manga);
    }
    out.extend(local.iter().zip(&taken).filter(|(_, t)| !**t).map(|(m, _)| m.clone()));
    out.sort_by(|a, b| natural_cmp(&a.title, &b.title));
    (out, moved)
}

/// Finds the online chapter without a file that a download is of, by volume,
/// number and, where several fit, translators.
fn by_number(manga: &Manga, download: &Chapter) -> Option<usize> {
    let (volume, number) = chapter_number(&manga.title, &download.name)?;
    let file = letters(&download.name);
    let fits = |c: &Chapter| {
        c.url.is_some() && c.file.is_none() && chapter_number(&manga.title, &c.name).is_some_and(|(v, n)| {
            n == number && (v == volume || v == 0.0 || volume == 0.0)
        })
    };
    let found = manga.chapters.iter().enumerate().filter(|(_, c)| fits(c));
    // The longest name of translators, as an empty one is in every name.
    let ours = |c: &Chapter| Some(letters(&c.group)).filter(|g| file.contains(g.as_str())).map_or(0, |g| g.len() + 1);
    found.max_by_key(|(i, c)| (ours(c), std::cmp::Reverse(*i))).map(|f| f.0)
}

/// Compares names regardless of what had to be replaced for a file name.
fn same(a: &str, b: &str) -> bool {
    let (x, y) = (letters(a), letters(b));
    if x.is_empty() { a == b } else { x == y }
}

fn letters(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Turns a name into one that every file system takes, like Mihon does.
pub fn file_name(name: &str) -> String {
    let bad = |c: char| c.is_control() || "\"*/:<>?\\|".contains(c);
    let mut out = String::new();
    for c in name.trim_matches(['.', ' ']).chars() {
        // Letters outside Latin take several bytes, and 255 is the limit.
        if out.len() + c.len_utf8() > 200 {
            break;
        }
        out.push(if bad(c) { '_' } else { c });
    }
    let out = out.trim_end_matches(['.', ' ']);
    if out.is_empty() { "_".into() } else { out.to_string() }
}

/// By volume and number when every name has one, otherwise by name.
fn sort_chapters(title: &str, chapters: &mut [Chapter]) {
    chapters.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    let numbers: Option<Vec<_>> = chapters.iter().map(|c| chapter_number(title, &c.name)).collect();
    let Some(numbers) = numbers else { return };
    // Volumes only help when all chapters have one; newer ones often do not.
    let volumes = numbers.iter().all(|n| n.0 > 0.0);
    chapters.sort_by_cached_key(|c| {
        let (v, n) = chapter_number(title, &c.name).unwrap_or_default();
        let fixed = |x: f64| (x * 1000.0) as u64;
        (if volumes { fixed(v) } else { 0 }, fixed(n))
    });
}

pub fn pages(chapter: &Path) -> Result<Vec<Page>, String> {
    let found = if chapter.is_dir() {
        let mut files = entries(chapter);
        files.retain(|p| is_image(&name(p)) && p.is_file());
        files.sort_by(|a, b| natural_cmp(&name(a), &name(b)));
        files.into_iter().map(Page::File).collect()
    } else {
        archive::pages(chapter)?
    };
    if found.is_empty() { Err("No images in this chapter".into()) } else { Ok(found) }
}

impl Page {
    /// Reads a page of the open chapter. Gives up when `stale` says so.
    pub fn read(&self, stale: &dyn Fn() -> bool) -> Result<Arc<Vec<u8>>, String> {
        match self {
            Page::Packed(p, i) => archive::read_packed(p, *i, stale),
            _ => self.read_alone().map(Arc::new),
        }
    }

    pub fn decode(&self, stale: &dyn Fn() -> bool) -> Result<Bitmap, String> {
        match self {
            Page::Pdf(p, i) => archive::draw_pdf(p, *i),
            _ => Bitmap::decode(&self.read(stale)?),
        }
    }

    /// Reads one page without preparing for the others.
    pub fn read_alone(&self) -> Result<Vec<u8>, String> {
        match self {
            Page::File(p) => {
                let mut out = Vec::new();
                let f = File::open(p).map_err(|e| e.to_string())?;
                f.take(MAX_PAGE_BYTES).read_to_end(&mut out).map_err(|e| e.to_string())?;
                Ok(out)
            }
            Page::Zip(p, i) => archive::read_zip(p, *i),
            Page::Part(p, start, len) => archive::read_part(p, *start, *len),
            Page::Packed(p, i) => archive::read_packed_once(p, *i),
            Page::Pdf(p, i) => archive::draw_pdf(p, *i)?.to_png().ok_or_else(|| "Damaged data".into()),
            // The loader fetches these.
            Page::Online(_) => Err("Not downloaded".into()),
        }
    }
}

/// Changes when the cover's source file does, so thumbnails can be cached.
pub fn cover_stamp(m: &Manga) -> String {
    if let Some(url) = remote_cover(m) {
        // What follows the question mark often changes with every request.
        return format!("{:x}", md5::compute(url.split('?').next().unwrap_or(url)));
    }
    let Some(path) = m.cover.as_ref().or_else(|| m.chapters.iter().find_map(|c| c.file.as_ref())) else {
        return "none".into();
    };
    let time = fs::metadata(path)
        .and_then(|d| d.modified())
        .ok()
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    // FNV-1a: stable between runs, unlike the standard hasher.
    let hash = format!("{}|{time}", path.display())
        .bytes()
        .fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    format!("{hash:016x}")
}

/// The cover's address, when there is no local one.
pub fn remote_cover(m: &Manga) -> Option<&str> {
    let o = m.online.as_ref().filter(|o| m.cover.is_none() && !o.cover.is_empty())?;
    Some(&o.cover)
}

pub fn cover_bytes(m: &Manga, web: &dyn Web, stale: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
    if let (Some(url), Some(o)) = (remote_cover(m), &m.online) {
        return web.fetch(url, Send::Nothing, &o.site.referer(), stale);
    }
    if let Some(p) = &m.cover {
        return Page::File(p.clone()).read_alone();
    }
    let file = m.chapters.iter().find_map(|c| c.file.as_ref()).ok_or("No cover")?;
    pages(file)?[0].read_alone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_goes_by_numbers() {
        let title = |site: &str, chapters: &[&str]| {
            let chapter = |name: &&str| Chapter { path: format!("{site}/{name}").into(), name: name.to_string(), ..Chapter::default() };
            Manga {
                title: "T".into(),
                source: site.into(),
                path: site.into(),
                cover: None,
                chapters: chapters.iter().map(chapter).collect(),
                online: None,
            }
        };
        let old = title("old", &["Том 1 Розділ 1", "Том 1 Розділ 2", "Том 2 Розділ 1", "Том 2 Розділ 2", "Том 2 Розділ 4"]);
        let mut s = Store::load(None);
        let read = Progress { read: true, time: 5, ..Progress::default() };
        for name in ["Том 1 Розділ 1", "Том 1 Розділ 2", "Том 2 Розділ 1"] {
            s.set_progress(&format!("old/{name}"), read);
        }
        s.set_progress("old/Том 2 Розділ 2", Progress { page: 7, total: 20, ..Progress::default() });
        s.set_bookmark("old/Том 2 Розділ 4", true);
        s.set_mode("old", crate::store::Mode::Strip);
        s.spend("old", 60, 1_700_000_000);
        // Volumes with numbers of their own do not mix.
        let new = title("new", &["Vol. 1 Ch. 1.5", "Vol. 1 Ch. 2", "Vol. 2 Ch. 2", "Vol. 2 Ch. 3", "Chapter 4", "Extra"]);
        transfer(&mut s, &old, &new);
        let got: Vec<(bool, usize)> = new.chapters.iter().map(|c| s.progress(&key(&c.path))).map(|p| (p.read, p.page)).collect();
        assert_eq!(got, [(true, 0), (true, 0), (false, 7), (false, 0), (false, 0), (false, 0)]);
        assert!(s.bookmarked("new/Chapter 4") && !s.bookmarked("new/Vol. 2 Ch. 3"));
        assert_eq!((s.mode("new"), s.spent["new"].secs, s.spent.contains_key("old")), (crate::store::Mode::Strip, 60, false));
    }
}
