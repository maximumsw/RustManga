//! Backups. The app's own (`.rsmanga`: gzipped JSON) hold everything: online
//! titles, progress, categories, lists of sites and settings. Those of Mihon
//! (`.tachibk`: gzipped protobuf) are read and written too, with what both
//! apps know. Taking one in only adds, and never changes the file.

use crate::archive;
use crate::library::{self, key, Manga, Root};
use crate::names::{chapter_number, download_hash, strip_download_hash};
use crate::source::{self, Site, Title};
use crate::store::{Merged, Mode, Progress, Store};
use serde_json::Value as Json;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{Read, Write};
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
    /// Time spent reading it.
    secs: u64,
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

pub(crate) enum Value<'a> {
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
pub(crate) fn fields<'a>(mut b: &'a [u8], mut f: impl FnMut(u64, Value<'a>) -> Option<()>) -> Option<()> {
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

/// A backup of either kind.
pub enum Either {
    Own(Own),
    Mihon(Backup),
}

/// A backup of this app.
pub struct Own {
    /// What `Store::text` wrote.
    pub state: String,
    /// What `Shelf::data` gave.
    pub online: Json,
    /// Lists of sites by address.
    pub sites: HashMap<String, String>,
}

impl Own {
    /// Addresses of the lists of sites.
    pub fn lists(&self) -> Vec<String> {
        self.state.lines().filter_map(|l| l.strip_prefix("repo\t")).filter(|u| u.starts_with("http")).map(str::to_string).collect()
    }
}

/// Grows only when older versions could not read the file any more.
const FORMAT: u64 = 1;

/// Reads a backup, whatever its name says.
pub fn open(path: &Path) -> Result<Either, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut data = Vec::new();
    file.take(MAX_BYTES).read_to_end(&mut data).map_err(|e| e.to_string())?;
    if data.starts_with(&[0x1f, 0x8b]) {
        let mut plain = Vec::new();
        let unpacked = flate2::read::MultiGzDecoder::new(&data[..]).take(MAX_BYTES).read_to_end(&mut plain);
        unpacked.map_err(|_| "The backup is damaged")?;
        data = plain;
    }
    if !data.starts_with(b"{") {
        return Backup::parse(&data).map(Either::Mihon).ok_or_else(|| "This is not a backup of RustManga or Mihon".into());
    }
    let mut v: Json = serde_json::from_slice(&data).map_err(|_| "The backup is damaged")?;
    match v["rustmanga"].as_u64() {
        None => return Err("Old JSON backups are not supported".into()),
        Some(n) if n > FORMAT => return Err("The backup is from a newer version of RustManga".into()),
        _ => {}
    }
    let state = v["state"].as_str().ok_or("The backup is damaged")?.to_string();
    let sites = v["sites"].as_object().into_iter().flatten();
    let sites = sites.filter_map(|(url, text)| Some((url.clone(), text.as_str()?.to_string()))).collect();
    Ok(Either::Own(Own { state, online: v["online"].take(), sites }))
}

impl Backup {
    pub fn open(path: &Path) -> Result<Backup, String> {
        match open(path)? {
            Either::Mihon(b) => Ok(b),
            Either::Own(_) => Err("This is not a Mihon backup".into()),
        }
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
        let mut millis = 0;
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
                            3 => millis += v.number(),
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
        e.secs = millis / 1000;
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
        // Names are the same for all languages of a site.
        Site::by_mihon_id(e.source).or_else(|| Site::by_name(self.sources.get(&e.source)?))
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
        if entry.secs > 0 {
            // Time counted here may have gone to Mihon and come back.
            let t = store.spent.entry(k.clone()).or_default();
            t.brought = t.brought.max(entry.secs.saturating_sub(t.secs));
            store.touch();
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

/// Adds everything of the app's own backup. The library must hold the
/// backup's online titles already, so that names of files can be compared.
pub fn restore(own: &Own, library: &[Manga], store: &mut Store) -> Merged {
    // The same files may be in another folder here, so the ends of their
    // paths have to do: source, title and chapter, or just title and chapter.
    let mut chapters = Tails::default();
    let mut titles = Tails::default();
    for m in library {
        titles.add(&key(&m.path), &[2, 1]);
        for c in &m.chapters {
            chapters.add(&key(&c.path), &[3, 2]);
        }
    }
    store.merge(&own.state, &|k| chapters.find(k, &[3, 2]), &|k| titles.find(k, &[2, 1]))
}

/// Keys by the last parts of their paths; `None` where several share them.
#[derive(Default)]
struct Tails {
    exact: HashSet<String>,
    ends: HashMap<(usize, String), Option<String>>,
}

impl Tails {
    fn end(key: &str, parts: usize) -> Option<(usize, String)> {
        let all: Vec<&str> = key.split(['/', '\\']).collect();
        let mut end = all.get(all.len().checked_sub(parts)?..)?.to_vec();
        let last = end.pop()?;
        // An archive here may be a folder there.
        end.push(archive::stem(last).unwrap_or(last));
        Some((parts, end.join("/")))
    }

    fn add(&mut self, key: &str, lengths: &[usize]) {
        self.exact.insert(key.to_string());
        if key.starts_with("online:") {
            return;
        }
        for n in lengths {
            let Some(end) = Tails::end(key, *n) else { continue };
            self.ends.entry(end).and_modify(|k| *k = None).or_insert_with(|| Some(key.to_string()));
        }
    }

    /// What `key` is called here, or `key` itself when it is not here.
    fn find(&self, key: &str, lengths: &[usize]) -> String {
        if key.starts_with("online:") || self.exact.contains(key) {
            return key.to_string();
        }
        let found = lengths.iter().find_map(|n| self.ends.get(&Tails::end(key, *n)?)?.clone());
        found.unwrap_or_else(|| key.to_string())
    }
}

// ---- Writing -----------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// `.rsmanga`, with everything.
    Own,
    /// `.tachibk`, for Mihon.
    Mihon,
}

impl Kind {
    pub fn extension(self) -> &'static str {
        match self {
            Kind::Own => "rsmanga",
            Kind::Mihon => "tachibk",
        }
    }

    /// By the end of a file's name.
    pub fn of(path: &Path) -> Kind {
        let own = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rsmanga"));
        if own { Kind::Own } else { Kind::Mihon }
    }
}

/// What went into a backup.
#[derive(Default, Debug, PartialEq)]
pub struct Written {
    pub titles: usize,
    pub chapters: usize,
    /// Titles that Mihon could not find by what is known here.
    pub left_out: usize,
}

/// A name with the date, such as "RustManga_2026-12-22.rsmanga".
pub fn file_name(kind: Kind, now: u64) -> String {
    let (y, m, d) = date(now / 86400);
    format!("RustManga_{y}-{m:02}-{d:02}.{}", kind.extension())
}

/// Year, month and day from days since 1970.
fn date(days: u64) -> (u64, u64, u64) {
    // Years start in March here, so that a leap day comes last.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + u64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}

/// A path in `dir` that is not taken: the name, or the name with a number.
pub fn free_path(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    let numbered = (2..).map(|n| dir.join(format!("{stem}_{n}.{ext}")));
    std::iter::once(dir.join(name)).chain(numbered).find(|p| !p.exists()).unwrap()
}

/// How the names of automatic backups start.
const AUTOMATIC: &str = "RustManga_auto_";

/// Makes a backup of the app's own kind in `dir` and leaves the newest `keep`
/// of those made this way. Other files are never touched.
pub fn automatic(dir: &Path, library: &[Manga], store: &Store, now: u64, keep: usize) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("Cannot save: {e}"))?;
    let name = file_name(Kind::Own, now).replacen("RustManga_", AUTOMATIC, 1);
    write(&dir.join(name), Kind::Own, library, store, now)?;
    let ours = |p: &PathBuf| {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        name.starts_with(AUTOMATIC) && name.ends_with(".rsmanga")
    };
    // The date in the name puts them in order.
    let mut old: Vec<PathBuf> = library::entries(dir).into_iter().filter(ours).collect();
    old.sort();
    for path in old.iter().rev().skip(keep) {
        let _ = std::fs::remove_file(path);
    }
    Ok(())
}

/// Writes a backup and reads it again, to be sure that it is good.
pub fn write(path: &Path, kind: Kind, library: &[Manga], store: &Store, now: u64) -> Result<Written, String> {
    let (data, written) = match kind {
        Kind::Own => own(store, now),
        Kind::Mihon => mihon(library, store, now),
    };
    let fail = |e: std::io::Error| format!("Cannot save: {e}");
    // Written aside first, so that a failure leaves an older file as it was.
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".part");
    let tmp = PathBuf::from(tmp);
    let pack = || {
        let mut z = flate2::write::GzEncoder::new(std::fs::File::create(&tmp)?, Default::default());
        z.write_all(&data)?;
        z.finish()?.sync_all()
    };
    let done = pack().map_err(fail).and_then(|_| {
        let good = match open(&tmp)? {
            Either::Own(o) => kind == Kind::Own && o.state == store.text(),
            Either::Mihon(b) => kind == Kind::Mihon && b.manga.len() == written.titles,
        };
        if !good {
            return Err("The backup is damaged".into());
        }
        std::fs::rename(&tmp, path).map_err(fail)
    });
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done.map(|_| written)
}

fn own(store: &Store, now: u64) -> (Vec<u8>, Written) {
    let online = store.shelf.data();
    let written = Written {
        titles: online.as_array().map_or(0, Vec::len),
        chapters: store.chapters.values().filter(|p| p.read || p.page > 0 || p.time > 0).count(),
        left_out: 0,
    };
    let data = serde_json::json!({
        "rustmanga": FORMAT, "version": env!("CARGO_PKG_VERSION"), "time": now,
        "state": store.text(), "online": online, "sites": store.lists(),
    });
    (data.to_string().into_bytes(), written)
}

/// Builds protobuf messages. Zeros and empty texts are left out, as in Mihon.
#[derive(Default)]
struct Message(Vec<u8>);

impl Message {
    fn varint(&mut self, mut n: u64) {
        while n > 0x7f {
            self.0.push(n as u8 | 0x80);
            n >>= 7;
        }
        self.0.push(n as u8);
    }

    /// Even when it is zero.
    fn exact(&mut self, id: u64, n: u64) {
        self.varint(id << 3);
        self.varint(n);
    }

    fn number(&mut self, id: u64, n: u64) {
        if n != 0 {
            self.exact(id, n);
        }
    }

    fn bytes(&mut self, id: u64, b: &[u8]) {
        self.varint(id << 3 | 2);
        self.varint(b.len() as u64);
        self.0.extend(b);
    }

    fn text(&mut self, id: u64, s: &str) {
        if !s.is_empty() {
            self.bytes(id, s.as_bytes());
        }
    }

    fn float(&mut self, id: u64, n: f32) {
        self.varint(id << 3 | 5);
        self.0.extend(n.to_le_bytes());
    }
}

fn mihon(library: &[Manga], store: &Store, now: u64) -> (Vec<u8>, Written) {
    let (mut out, mut written) = (Message::default(), Written::default());
    let mut sources = BTreeMap::new();
    for m in library {
        let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // Mihon finds titles by their source and address. Downloads of sites
        // not known here have neither.
        let (source, url) = match &m.online {
            Some(o) if !o.kept => continue,
            Some(o) => {
                sources.insert(o.site.mihon_id(), o.site.name());
                (o.site.mihon_id(), o.site.mihon_urls(&o.url, "").0)
            }
            None if m.source == "Local" => (0, name(&m.path)),
            None => {
                written.left_out += 1;
                continue;
            }
        };
        let k = key(&m.path);
        let mut e = Message::default();
        // Not having a source would mean the first one.
        e.exact(1, source);
        // The address and the title are never left out.
        e.bytes(2, url.as_bytes());
        e.bytes(3, m.title.as_bytes());
        if let Some(o) = &m.online {
            e.text(6, &o.about);
            e.text(9, &o.cover);
        }
        e.number(13, now * 1000);
        let mut history = Message::default();
        // Mihon keeps the time by chapter; here it all goes to the last one read.
        let last = m.chapters.iter().map(|c| store.progress(&key(&c.path)).time).max().unwrap_or(0);
        let mut spent = store.spent.get(&k).map_or(0, |t| t.secs + t.brought);
        for (i, c) in m.chapters.iter().enumerate() {
            let address = match (&m.online, &c.url) {
                (Some(o), Some(u)) => o.site.mihon_urls(&o.url, u).1,
                // A file that the site does not list any more.
                (Some(_), None) => continue,
                _ => format!("{url}/{}", name(&c.path)),
            };
            let ck = key(&c.path);
            let p = store.progress(&ck);
            let mut one = Message::default();
            one.bytes(1, address.as_bytes());
            one.bytes(2, c.name.as_bytes());
            one.text(3, &c.group);
            one.number(4, p.read as u64);
            one.number(5, store.bookmarked(&ck) as u64);
            one.number(6, if p.read { 0 } else { p.page as u64 });
            one.number(7, c.found * 1000);
            one.float(9, chapter_number(&m.title, &c.name).map_or(-1.0, |n| n.1 as f32));
            // Mihon counts from the newest.
            one.number(10, (m.chapters.len() - 1 - i) as u64);
            e.bytes(16, &one.0);
            if p.time > 0 {
                let mut visit = Message::default();
                visit.bytes(1, address.as_bytes());
                visit.number(2, p.time * 1000);
                if p.time == last {
                    visit.number(3, std::mem::take(&mut spent) * 1000);
                }
                history.bytes(104, &visit.0);
            }
            written.chapters += usize::from(p.read || p.page > 0 || p.time > 0);
        }
        for (i, category) in store.categories.iter().enumerate() {
            if store.in_category(&k, category) {
                e.exact(17, i as u64 + 1);
            }
        }
        e.exact(100, 1);
        if let Some(mode) = store.modes.get(&k) {
            let flag = match mode {
                Mode::LeftToRight => 1,
                Mode::RightToLeft => 2,
                Mode::Strip => 4,
            };
            e.number(14, flag);
            e.exact(103, flag);
        }
        e.0.extend(history.0);
        out.bytes(1, &e.0);
        written.titles += 1;
    }
    for (i, category) in store.categories.iter().enumerate() {
        let mut c = Message::default();
        c.text(1, category);
        c.number(2, i as u64 + 1);
        out.bytes(2, &c.0);
    }
    for (id, name) in sources {
        let mut s = Message::default();
        s.text(1, name);
        s.number(2, id);
        out.bytes(101, &s.0);
    }
    (out.0, written)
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
    name.ends_with(".rsmanga") || name.ends_with(".tachibk") || name.ends_with(".proto.gz")
}

/// Backups in `own`, where this app puts them, in the library's folders and
/// in Downloads, newest first.
pub fn find(bases: &[PathBuf], root: Option<&Root>, own: Option<&Path>) -> Vec<Found> {
    let mut dirs: Vec<PathBuf> = own.map(Path::to_path_buf).into_iter().collect();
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
    fn dates_and_names() {
        assert_eq!(date(0), (1970, 1, 1));
        assert_eq!(date(11_016), (2000, 2, 29));
        assert_eq!(file_name(Kind::Own, 1_798_761_600), "RustManga_2027-01-01.rsmanga");
        assert_eq!(Kind::of(Path::new("a.RSMANGA")), Kind::Own);
        assert_eq!(Kind::of(Path::new("a.tachibk")), Kind::Mihon);
    }

    #[test]
    fn sources_have_the_numbers_of_mihon() {
        // From a backup of Mihon.
        let site = source::example("Zenko", "uk", "https://zenko.online", "zenko");
        assert_eq!(site.mihon_id(), 8_431_849_810_637_608_898);
    }

    #[test]
    fn files_are_found_in_another_folder() {
        let mut t = Tails::default();
        t.add("/home/me/MANGA/downloads/Zenko (UK)/Alpha/Ch 1.cbz", &[3, 2]);
        t.add("/home/me/MANGA/local/Alpha/Ch 1", &[3, 2]);
        t.add("/home/me/MANGA/local/Beta/Ch 1", &[3, 2]);
        let find = |k: &str| t.find(k, &[3, 2]);
        assert_eq!(find("/storage/emulated/0/MANGA/local/Alpha/Ch 1.cbz"), "/home/me/MANGA/local/Alpha/Ch 1");
        assert_eq!(find("D:\\Manga\\Beta\\Ch 1.zip"), "/home/me/MANGA/local/Beta/Ch 1");
        assert_eq!(find("D:\\Manga\\Alpha\\Ch 1.zip"), "D:\\Manga\\Alpha\\Ch 1.zip", "there are two of them");
        assert_eq!(find("online:zenko.online/1"), "online:zenko.online/1");
    }

    #[test]
    fn automatic_ones_make_room() {
        let dir = std::env::temp_dir().join(format!("rustmanga-auto-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("RustManga_2020-01-01.rsmanga"), "mine").unwrap();
        let store = Store::load(None);
        for week in 0..6 {
            automatic(&dir, &[], &store, 1_700_000_000 + week * 7 * 86400, 4).unwrap();
        }
        let mut names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names.len(), 5, "{names:?}");
        assert_eq!((names[0].as_str(), names[1].as_str()), ("RustManga_2020-01-01.rsmanga", "RustManga_auto_2023-11-28.rsmanga"));
        std::fs::remove_dir_all(&dir).unwrap();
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
