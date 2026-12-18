//! Reads Mihon backups (`.tachibk`: gzipped protobuf) and copies reading
//! progress, categories and reading modes from them. Backups are only read.

use crate::archive;
use crate::library::{self, key, Manga, Root};
use crate::names::{chapter_number, download_hash, strip_download_hash};
use crate::source::{self, Site, Title};
use crate::store::{Mode, Progress, Store};
use std::collections::{BTreeSet, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Far above any real backup; stops a broken file from filling the memory.
const MAX_BYTES: u64 = 512 << 20;

#[derive(Default)]
pub struct Backup {
    pub manga: Vec<Entry>,
    /// Names by position; entries refer to categories by position.
    categories: Vec<(u64, String)>,
    sources: HashMap<u64, String>,
}

#[derive(Default)]
pub struct Entry {
    source: u64,
    url: String,
    title: String,
    cover: String,
    /// Not in Mihon's library, just opened once.
    visited: bool,
    viewer: u64,
    chapters: Vec<Chapter>,
    categories: Vec<u64>,
}

#[derive(Default, Clone)]
struct Chapter {
    url: String,
    name: String,
    group: String,
    number: f32,
    read: bool,
    bookmark: bool,
    page: u64,
    order: u64,
    /// Unix seconds of the last visit.
    time: u64,
}

// ---- Protobuf ----------------------------------------------------------

enum Value<'a> {
    Number(u64),
    Float(f32),
    Bytes(&'a [u8]),
}

impl Value<'_> {
    fn number(&self) -> u64 {
        if let Value::Number(n) = self { *n } else { 0 }
    }

    fn text(&self) -> String {
        if let Value::Bytes(b) = self { String::from_utf8_lossy(b).into_owned() } else { String::new() }
    }

    fn bytes(&self) -> &[u8] {
        if let Value::Bytes(b) = self { b } else { &[] }
    }
}

fn varint(b: &mut &[u8]) -> Option<u64> {
    let mut v = 0;
    for shift in (0..64).step_by(7) {
        let (first, rest) = b.split_first()?;
        *b = rest;
        v |= u64::from(first & 0x7f) << shift;
        if first & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

/// Calls `f` with every field of a message; `None` if the data is damaged.
fn fields<'a>(mut b: &'a [u8], mut f: impl FnMut(u64, Value<'a>) -> Option<()>) -> Option<()> {
    while !b.is_empty() {
        let tag = varint(&mut b)?;
        let mut take = |n: usize| {
            let (head, rest) = b.split_at_checked(n)?;
            b = rest;
            Some(head)
        };
        let value = match tag & 7 {
            1 => Value::Bytes(take(8)?),
            5 => Value::Float(f32::from_le_bytes(take(4)?.try_into().ok()?)),
            0 => Value::Number(varint(&mut b)?),
            2 => {
                let n = usize::try_from(varint(&mut b)?).ok()?;
                let (head, rest) = b.split_at_checked(n)?;
                b = rest;
                Value::Bytes(head)
            }
            _ => return None,
        };
        f(tag >> 3, value)?;
    }
    Some(())
}

impl Backup {
    pub fn open(path: &Path) -> Result<Backup, String> {
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let mut data = Vec::new();
        file.take(MAX_BYTES).read_to_end(&mut data).map_err(|e| e.to_string())?;
        if data.starts_with(&[0x1f, 0x8b]) {
            let mut plain = Vec::new();
            let unpacked = flate2::read::MultiGzDecoder::new(&data[..]).take(MAX_BYTES).read_to_end(&mut plain);
            unpacked.map_err(|_| "The backup is damaged")?;
            data = plain;
        }
        if data.starts_with(b"{") {
            return Err("Old JSON backups are not supported".into());
        }
        Backup::parse(&data).ok_or_else(|| "This is not a Mihon backup".into())
    }

    pub fn parse(data: &[u8]) -> Option<Backup> {
        let mut backup = Backup::default();
        fields(data, |id, v| {
            match id {
                1 => backup.manga.push(Entry::parse(v.bytes())?),
                2 => {
                    let (mut name, mut order) = (String::new(), 0);
                    fields(v.bytes(), |id, v| {
                        match id {
                            1 => name = v.text(),
                            2 => order = v.number(),
                            _ => {}
                        }
                        Some(())
                    })?;
                    backup.categories.push((order, name));
                }
                101 => {
                    let (mut name, mut source) = (String::new(), 0);
                    fields(v.bytes(), |id, v| {
                        match id {
                            1 => name = v.text(),
                            2 => source = v.number(),
                            _ => {}
                        }
                        Some(())
                    })?;
                    backup.sources.insert(source, name);
                }
                _ => {}
            }
            Some(())
        })?;
        // "Default" only means "in no category".
        backup.categories.retain(|c| !c.1.trim().is_empty() && c.1 != "Default");
        backup.categories.sort();
        (!data.is_empty()).then_some(backup)
    }
}

impl Entry {
    fn parse(data: &[u8]) -> Option<Entry> {
        let mut e = Entry::default();
        let mut history = HashMap::new();
        let (mut viewer, mut viewer_flags) = (0, None);
        fields(data, |id, v| {
            match id {
                1 => e.source = v.number(),
                2 => e.url = v.text(),
                3 => e.title = v.text(),
                9 => e.cover = v.text(),
                100 => e.visited = v.number() == 0,
                14 => viewer = v.number(),
                103 => viewer_flags = Some(v.number()),
                16 => e.chapters.push(Chapter::parse(v.bytes())?),
                17 => match v {
                    Value::Bytes(mut b) => {
                        while !b.is_empty() {
                            e.categories.push(varint(&mut b)?);
                        }
                    }
                    v => e.categories.push(v.number()),
                },
                104 => {
                    let (mut url, mut time) = (String::new(), 0);
                    fields(v.bytes(), |id, v| {
                        match id {
                            1 => url = v.text(),
                            2 => time = v.number() / 1000,
                            _ => {}
                        }
                        Some(())
                    })?;
                    history.insert(url, time);
                }
                _ => {}
            }
            Some(())
        })?;
        e.viewer = viewer_flags.unwrap_or(viewer);
        for c in &mut e.chapters {
            c.time = history.get(&c.url).copied().unwrap_or(0);
        }
        Some(e)
    }

    fn mode(&self) -> Option<Mode> {
        match self.viewer & 7 {
            1 => Some(Mode::LeftToRight),
            2 => Some(Mode::RightToLeft),
            4 | 5 => Some(Mode::Strip),
            _ => None,
        }
    }
}

impl Chapter {
    fn parse(data: &[u8]) -> Option<Chapter> {
        let mut c = Chapter::default();
        fields(data, |id, v| {
            match (id, v) {
                (1, v) => c.url = v.text(),
                (2, v) => c.name = v.text(),
                (3, v) => c.group = v.text(),
                (4, v) => c.read = v.number() != 0,
                (5, v) => c.bookmark = v.number() != 0,
                // Negative pages would come out huge.
                (6, v) => c.page = Some(v.number()).filter(|p| *p < 1 << 31).unwrap_or(0),
                (9, Value::Float(n)) => c.number = n,
                (10, v) => c.order = v.number(),
                _ => {}
            }
            Some(())
        })?;
        Some(c)
    }

    fn touched(&self) -> bool {
        self.read || self.bookmark || self.page > 0 || self.time > 0
    }
}

// ---- Import ------------------------------------------------------------

impl Backup {
    fn site(&self, e: &Entry) -> Option<Site> {
        Site::by_name(self.sources.get(&e.source)?)
    }

    /// Library titles from the sites this app knows, and the names of the
    /// other sources.
    pub fn online(&self) -> (Vec<Title>, BTreeSet<&str>) {
        let (mut titles, mut others) = (Vec::new(), BTreeSet::new());
        for e in self.manga.iter().filter(|e| !e.visited && e.source != 0) {
            let Some(site) = self.site(e) else {
                others.insert(self.sources.get(&e.source).map_or("Unknown", |s| s));
                continue;
            };
            let mut t = Title::new(site, &e.url, &e.title, &e.cover);
            let mut chapters: Vec<&Chapter> = e.chapters.iter().collect();
            // Mihon counts from the newest.
            chapters.sort_by_key(|c| std::cmp::Reverse(c.order));
            let chapters = chapters.iter().map(|c| source::Entry {
                url: site.address(&c.url),
                name: c.name.clone(),
                group: c.group.clone(),
                found: 0,
            });
            t.chapters = chapters.collect();
            titles.push(t);
        }
        (titles, others)
    }
}

#[derive(Default, Debug, PartialEq)]
pub struct Report {
    /// Library titles that the backup knows.
    pub titles: usize,
    pub read: usize,
    pub started: usize,
    pub categories: usize,
    /// Chapters with progress in the backup that have no file here.
    pub missing: usize,
}

/// Letters and digits only, so that names compare equal to the file names
/// Mihon made from them. Gaps stay, as "1.5" must not become "15".
fn plain(s: &str) -> String {
    let s = s.to_lowercase();
    let words: Vec<&str> = s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    if words.is_empty() { s } else { words.join(" ") }
}

/// Whether a download folder such as "MangaDex (EN)" belongs to a source.
fn same_source(label: &str, entry: &Entry, backup: &Backup) -> bool {
    if label == "Local" {
        return entry.source == 0;
    }
    let Some(name) = backup.sources.get(&entry.source) else { return false };
    let label = label.rsplit_once(" (").map_or(label, |l| l.0);
    plain(label) == plain(name)
}

/// Finds a library chapter's counterparts among a backup entry's chapters.
struct Index<'a> {
    entry: &'a Entry,
    site: Option<Site>,
    /// By address, for sites this app knows.
    urls: HashMap<String, usize>,
    hashes: HashMap<String, usize>,
    names: HashMap<String, Vec<usize>>,
    numbers: HashMap<u64, Vec<(f64, usize)>>,
}

impl<'a> Index<'a> {
    fn new(entry: &'a Entry, site: Option<Site>) -> Index<'a> {
        let mut x = Index { entry, site, urls: HashMap::new(), hashes: HashMap::new(), names: HashMap::new(), numbers: HashMap::new() };
        for (i, c) in entry.chapters.iter().enumerate() {
            if let Some(site) = site {
                x.urls.insert(site.address(&c.url), i);
            }
            x.hashes.insert(format!("{:x}", md5::compute(&c.url))[..6].to_string(), i);
            x.names.entry(plain(&format!("{} {}", c.group, c.name))).or_default().push(i);
            if entry.source == 0 {
                // Local chapters: the address is "<title>/<file>".
                let file = c.url.rsplit('/').next().unwrap_or_default();
                x.names.entry(plain(archive::stem(file).unwrap_or(file))).or_default().push(i);
            }
            let parsed = chapter_number(&entry.title, &c.name);
            let Some((volume, number)) = parsed.or((c.number > 0.0).then_some((0.0, c.number.into()))) else {
                continue;
            };
            x.numbers.entry(number.to_bits()).or_default().push((volume, i));
        }
        x
    }

    fn find(&self, manga: &Manga, chapter: &library::Chapter) -> Vec<usize> {
        if let Some(url) = &chapter.url {
            if let Some(i) = self.urls.get(url).filter(|_| manga.online.as_ref().is_some_and(|o| self.site == Some(o.site))) {
                return vec![*i];
            }
        }
        let file = chapter.path.file_name().unwrap_or_default().to_string_lossy();
        let stem = archive::stem(&file).unwrap_or(&file);
        if let Some(i) = download_hash(stem).and_then(|h| self.hashes.get(h)) {
            return vec![*i];
        }
        for name in [stem, strip_download_hash(stem)] {
            if let Some(found) = self.names.get(&plain(name)) {
                return found.clone();
            }
        }
        // Another source or a renamed file: the number has to do.
        let Some((volume, number)) = chapter_number(&manga.title, &chapter.name) else { return Vec::new() };
        let same = self.numbers.get(&number.to_bits()).map_or(&[][..], |v| v);
        let fits = |v: f64| v == volume || v == 0.0 || volume == 0.0;
        same.iter().filter(|s| fits(s.0)).map(|s| s.1).collect()
    }
}

/// Adds the backup's progress to the store. Nothing is ever taken away: a
/// chapter that is read here stays read.
pub fn import(backup: &Backup, library: &[Manga], store: &mut Store) -> Report {
    let mut report = Report::default();
    let mut used = vec![Vec::new(); backup.manga.len()];
    let before = store.categories.len();
    for (_, name) in &backup.categories {
        store.add_category(name);
    }
    report.categories = store.categories.len() - before;

    let mut by_title: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, e) in backup.manga.iter().enumerate() {
        let names = [plain(&e.title), if e.source == 0 { plain(&e.url) } else { String::new() }];
        by_title.entry(names[0].clone()).or_default().push(i);
        if !names[1].is_empty() && names[1] != names[0] {
            by_title.entry(names[1].clone()).or_default().push(i);
        }
    }
    for manga in library {
        let found = by_title.get(&plain(&manga.title)).map_or(&[][..], |v| v);
        // The same title may be there from several sources.
        let best = found.iter().copied().max_by_key(|i| {
            let e = &backup.manga[*i];
            (same_source(&manga.source, e, backup), e.chapters.iter().filter(|c| c.touched()).count())
        });
        // An online title is the one with the same address, whatever its name.
        let exact = manga.online.as_ref().and_then(|o| {
            backup.manga.iter().position(|e| backup.site(e) == Some(o.site) && o.site.address(&e.url) == o.url)
        });
        let Some(best) = exact.or(best) else { continue };
        let entry = &backup.manga[best];
        let same = same_source(&manga.source, entry, backup);
        report.titles += 1;
        let k = key(&manga.path);
        for (order, name) in &backup.categories {
            if entry.categories.contains(order) && !store.in_category(&k, name) {
                store.toggle_category(&k, name);
            }
        }
        if let (Some(mode), false) = (entry.mode(), store.modes.contains_key(&k)) {
            store.set_mode(&k, mode);
        }
        let index = Index::new(entry, backup.site(entry));
        for chapter in &manga.chapters {
            let twins = index.find(manga, chapter);
            used[best].extend(&twins);
            let twins = || twins.iter().map(|i| &index.entry.chapters[*i]);
            if !twins().any(Chapter::touched) {
                continue;
            }
            let k = key(&chapter.path);
            if twins().any(|c| c.bookmark) {
                store.set_bookmark(&k, true);
            }
            let old = store.progress(&k);
            let read = old.read || twins().any(|c| c.read);
            // Other sources split chapters into pages differently.
            let page = twins().map(|c| c.page as usize).max().filter(|_| same).unwrap_or(0);
            let new = Progress {
                read,
                page: old.page.max(page),
                total: old.total,
                time: old.time.max(twins().map(|c| c.time).max().unwrap_or(0)),
            };
            report.read += usize::from(new.read && !old.read);
            report.started += usize::from(!new.read && new.page > old.page);
            store.set_progress(&k, new);
        }
    }
    for (entry, used) in backup.manga.iter().zip(&used) {
        let touched = entry.chapters.iter().enumerate().filter(|(_, c)| c.touched());
        let used: std::collections::HashSet<_> = used.iter().collect();
        report.missing += touched.filter(|(i, _)| !used.contains(i)).count();
    }
    report
}

// ---- Finding backups ---------------------------------------------------

#[derive(Clone, Debug)]
pub struct Found {
    pub path: PathBuf,
    /// Unix seconds.
    pub time: u64,
}

pub fn is_backup(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    name.ends_with(".tachibk") || name.ends_with(".proto.gz")
}

/// Backups in the library's own folders and in Downloads, newest first.
pub fn find(bases: &[PathBuf], root: Option<&Root>) -> Vec<Found> {
    let mut dirs = Vec::new();
    for base in bases {
        dirs.push(base.clone());
        let large = ["local", "downloads", "localanime"];
        let wanted = |d: &PathBuf| !large.iter().any(|l| d.ends_with(l));
        dirs.extend(library::subdirs(base).into_iter().filter(wanted));
    }
    if let Some(Root::Storage(dir)) = root {
        dirs.extend([dir.join("Download"), dir.join("Documents")]);
    }
    #[cfg(not(target_os = "android"))]
    if matches!(root, None | Some(Root::Folder(_))) {
        dirs.extend(dirs::download_dir());
    }
    let mut found: Vec<Found> = Vec::new();
    for path in dirs.iter().flat_map(|d| library::entries(d)).filter(|p| is_backup(p)) {
        if found.iter().any(|f| f.path == path) {
            continue;
        }
        let time = path.metadata().and_then(|m| m.modified()).ok();
        let time = time.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        found.push(Found { path, time });
    }
    found.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| a.path.cmp(&b.path)));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_compare_like_file_names() {
        assert_eq!(plain("Re:Zero – Chapter 1.5?"), plain("Re_Zero – Chapter 1.5_"));
        assert_ne!(plain("Chapter 1.5"), plain("Chapter 15"));
        assert_ne!(plain("!!"), plain("??"));
    }

    #[test]
    fn damaged_data_is_refused() {
        assert!(Backup::parse(b"").is_none());
        assert!(Backup::parse(&[0x0a, 0x7f, 1]).is_none(), "length past the end");
        assert!(Backup::parse(&[0xff; 20]).is_none());
        let mut seed = 7u32;
        for n in 0..5000 {
            let junk: Vec<u8> = (0..n % 60)
                .map(|_| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    (seed >> 24) as u8
                })
                .collect();
            let _ = Backup::parse(&junk);
        }
    }
}
