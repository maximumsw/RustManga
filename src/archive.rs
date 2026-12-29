//! Pages inside archives: ZIP, RAR, 7Z, TAR, EPUB and PDF, all only ever read.
//!
//! ZIP and TAR pages can be read one by one. RAR and 7Z often compress all
//! files as one stream, so the open chapter is unpacked into memory once, in
//! the background, and every page is shown as soon as it is there.

use crate::bitmap::{rgb, Bitmap};
use crate::library::{is_image, Page};
use crate::names::natural_cmp;
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

pub const MAX_PAGE_BYTES: u64 = 200 << 20;
/// Most that one RAR, 7Z or PDF chapter may take up in memory.
const MAX_CHAPTER_BYTES: usize = 1 << 30;

/// How large pages of PDF files are drawn: this wide, if that is not more
/// pixels than this, nor a side longer than this.
const PDF_WIDTH: f32 = 1800.0;
const PDF_PIXELS: f32 = 12e6;
const PDF_MOST: f32 = 30000.0;

const EXTENSIONS: [&str; 10] = ["cbz", "zip", "cbr", "rar", "cb7", "7z", "cbt", "tar", "epub", "pdf"];

/// The name without its archive extension; `None` if it is not an archive's.
pub fn stem(file: &str) -> Option<&str> {
    let (stem, ext) = file.rsplit_once('.')?;
    EXTENSIONS.contains(&ext.to_lowercase().as_str()).then_some(stem)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Zip,
    Rar,
    SevenZ,
    Tar,
    Pdf,
}

/// Goes by the content: a ".cbr" that is really a ZIP is quite common.
fn kind(path: &Path) -> Result<Kind, String> {
    let mut head = Vec::new();
    open(path)?.take(512).read_to_end(&mut head).map_err(|e| e.to_string())?;
    match &head[..] {
        [b'P', b'K', ..] => Ok(Kind::Zip),
        [b'R', b'a', b'r', b'!', ..] | [b'R', b'E', b'~', b'^', ..] => Ok(Kind::Rar),
        [b'7', b'z', 0xbc, 0xaf, 0x27, 0x1c, ..] => Ok(Kind::SevenZ),
        h if h.windows(5).any(|w| w == b"%PDF-") => Ok(Kind::Pdf),
        h if h.get(257..262) == Some(b"ustar") => Ok(Kind::Tar),
        // The rest are ZIPs with something in front, and old TARs.
        _ if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("tar") || e.eq_ignore_ascii_case("cbt")) => {
            Ok(Kind::Tar)
        }
        _ => Ok(Kind::Zip),
    }
}

fn open(path: &Path) -> Result<File, String> {
    File::open(path).map_err(|e| e.to_string())
}

/// All pages of an archive, in reading order.
pub fn pages(path: &Path) -> Result<Vec<Page>, String> {
    let mut found: Vec<(String, Page)> = match kind(path)? {
        Kind::Zip => {
            let mut zip = open_zip(path)?;
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("epub")) {
                let order = epub_images(&mut zip).unwrap_or_default();
                if !order.is_empty() {
                    return Ok(order.into_iter().map(|i| Page::Zip(path.into(), i)).collect());
                }
            }
            let names = (0..zip.len()).filter_map(|i| zip.name_for_index(i).map(|n| (n.to_string(), i)));
            names.map(|(n, i)| (n, Page::Zip(path.into(), i))).collect()
        }
        Kind::Tar => {
            let mut tar = tar::Archive::new(BufReader::new(open(path)?));
            let mut found = Vec::new();
            for entry in tar.entries_with_seek().map_err(|e| e.to_string())? {
                // A cut-off archive still shows what is there.
                let Ok(e) = entry else { break };
                if e.header().entry_type().is_file() {
                    let name = String::from_utf8_lossy(&e.path_bytes()).into_owned();
                    found.push((name, Page::Part(path.into(), e.raw_file_position(), e.size())));
                }
            }
            found
        }
        Kind::Pdf => return Ok((0..open_pdf(path)?.pages().len()).map(|i| Page::Pdf(path.into(), i)).collect()),
        kind => members(path, kind)?.into_iter().map(|(i, n)| (n, Page::Packed(path.into(), i))).collect(),
    };
    found.retain(|(name, _)| is_image(name));
    found.sort_by(|a, b| natural_cmp(&a.0, &b.0));
    Ok(found.into_iter().map(|f| f.1).collect())
}

fn open_zip(path: &Path) -> Result<zip::ZipArchive<BufReader<File>>, String> {
    zip::ZipArchive::new(BufReader::new(open(path)?)).map_err(|e| e.to_string())
}

fn read_all(from: impl Read) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    from.take(MAX_PAGE_BYTES).read_to_end(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn read_zip(path: &Path, index: usize) -> Result<Vec<u8>, String> {
    read_all(open_zip(path)?.by_index(index).map_err(|e| e.to_string())?)
}

pub fn read_part(path: &Path, start: u64, len: u64) -> Result<Vec<u8>, String> {
    let mut f = open(path)?;
    f.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
    read_all(f.take(len))
}

// ---- PDF ---------------------------------------------------------------

/// The PDF that was read last, as its pages are asked for one by one.
/// shortcut: it stays in memory after the chapter is closed; let go of it
/// then if phones run short.
static PDF: Mutex<Option<(PathBuf, Arc<Pdf>)>> = Mutex::new(None);

fn open_pdf(path: &Path) -> Result<Arc<Pdf>, String> {
    let mut last = PDF.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, pdf)) = last.as_ref().filter(|l| l.0 == path) {
        return Ok(pdf.clone());
    }
    let file = open(path)?;
    if file.metadata().map_err(|e| e.to_string())?.len() > MAX_CHAPTER_BYTES as u64 {
        return Err("The file is too large".into());
    }
    // Two of these may be more than a phone can hold.
    *last = None;
    let mut data = Vec::new();
    file.take(MAX_CHAPTER_BYTES as u64).read_to_end(&mut data).map_err(|e| e.to_string())?;
    let pdf = Pdf::new(data).map_err(|e| match e {
        LoadPdfError::Decryption(_) => "Password-protected archive",
        _ => "Damaged data",
    })?;
    let pdf = Arc::new(pdf);
    *last = Some((path.into(), pdf.clone()));
    Ok(pdf)
}

pub fn draw_pdf(path: &Path, index: usize) -> Result<Bitmap, String> {
    use hayro::{vello_cpu::color::palette::css::WHITE, *};
    let pdf = open_pdf(path)?;
    let page = pdf.pages().get(index).ok_or("Damaged data")?;
    let (w, h) = page.render_dimensions();
    // Wide enough to zoom into, but no more pixels than a large scan has.
    let scale = (PDF_WIDTH / w).min((PDF_PIXELS / (w * h)).sqrt()).min(PDF_MOST / w.max(h));
    if !scale.is_finite() || w * scale < 1.0 || h * scale < 1.0 {
        return Err("Damaged data".into());
    }
    let size = PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE };
    let drawn = render(page, &RenderCache::new(), &Default::default(), &Default::default(), &size);
    let px = drawn.data().iter().map(|p| rgb(p.r, p.g, p.b)).collect();
    Ok(Bitmap { w: drawn.width().into(), h: drawn.height().into(), px })
}

// ---- RAR and 7Z --------------------------------------------------------

fn rar_options() -> rars::ArchiveReadOptions<'static> {
    rars::ArchiveReadOptions::new()
        .with_max_member_output_bytes(MAX_PAGE_BYTES)
        .with_max_total_output_bytes(MAX_CHAPTER_BYTES as u64)
}

/// Words the two libraries' many errors for the people reading them.
fn explain(e: impl std::fmt::Display) -> String {
    let text = e.to_string();
    let low = text.to_lowercase();
    if low.contains("password") || low.contains("encrypt") { "Password-protected archive".into() } else { text }
}

fn open_rar(path: &Path) -> Result<rars::Archive, String> {
    rars::ArchiveReader::read_path_with_options(path, rar_options()).map_err(explain)
}

fn open_7z(path: &Path) -> Result<sevenz_rust2::ArchiveReader<File>, String> {
    let password = sevenz_rust2::Password::empty();
    sevenz_rust2::ArchiveReader::new(open(path)?, password).map_err(explain)
}

/// Files in a RAR or 7Z archive, with their positions in it.
fn members(path: &Path, kind: Kind) -> Result<Vec<(usize, String)>, String> {
    if kind == Kind::Rar {
        let rar = open_rar(path)?;
        // Files cut in two by a multi-part archive are left out.
        let whole = |m: &rars::ArchiveMember| {
            m.meta.has_payload() && !m.meta.is_split_before && !m.meta.is_split_after
        };
        let all = rar.members().enumerate().filter(|(_, m)| whole(m));
        return Ok(all.map(|(i, m)| (i, m.meta.name_lossy().replace('\\', "/"))).collect());
    }
    let reader = open_7z(path)?;
    let files = reader.archive().files.iter().enumerate();
    Ok(files.filter(|(_, f)| f.has_stream && !f.is_directory).map(|(i, f)| (i, f.name.clone())).collect())
}

/// Unpacks the `wanted` files and hands them over one by one, as long as
/// `sink` returns true. `first` is the one needed soonest.
fn unpack(
    path: &Path,
    wanted: &[usize],
    first: usize,
    sink: &mut dyn FnMut(usize, Result<Vec<u8>, String>) -> bool,
) -> Result<(), String> {
    if kind(path)? == Kind::Rar {
        let rar = open_rar(path)?;
        let solid = rar.has_solid_flag() || rar.members().any(|m| m.is_solid());
        // Separate files can come in any order; a solid archive is one stream.
        let split = if solid { 0 } else { wanted.iter().position(|i| *i == first).unwrap_or(0) };
        for part in [&wanted[split..], &wanted[..split]] {
            if part.is_empty() {
                continue;
            }
            let mut left = part.iter();
            for item in rar.read_members_iter(part, rar_options()).map_err(explain)? {
                let due = left.next().copied();
                let (i, data) = match item {
                    Ok((i, data)) => (i, Ok(data)),
                    // Failures do not name the file, but come in its place.
                    Err(e) => match due {
                        Some(i) => (i, Err(explain(e))),
                        None => return Err(explain(e)),
                    },
                };
                if !sink(i, data) {
                    return Ok(());
                }
            }
        }
        return Ok(());
    }
    let mut reader = open_7z(path)?;
    // Entries come with their name only, so they are told apart by that.
    let mut places: HashMap<String, Vec<usize>> = HashMap::new();
    for i in wanted.iter().rev() {
        if let Some(f) = reader.archive().files.get(*i) {
            places.entry(f.name.clone()).or_default().push(*i);
        }
    }
    let mut left = wanted.len();
    let result = reader.for_each_entries(|entry, data| {
        let place = (entry.has_stream && !entry.is_directory).then(|| places.get_mut(&entry.name)?.pop()).flatten();
        let Some(i) = place else { return Ok(true) };
        left -= 1;
        Ok(sink(i, read_all(data)) && left > 0)
    });
    result.map_err(explain)
}

/// One file from a RAR or 7Z archive, without disturbing the open chapter.
pub fn read_packed_once(path: &Path, index: usize) -> Result<Vec<u8>, String> {
    let mut found = Err("Not in the archive".to_string());
    unpack(path, &[index], index, &mut |_, data| {
        found = data;
        false
    })?;
    found
}

#[derive(Default)]
struct State {
    pages: HashMap<usize, Result<Arc<Vec<u8>>, String>>,
    /// Set when no more pages will come, with the reason.
    ended: Option<String>,
}

/// A chapter being unpacked, or already unpacked.
struct Unpacked {
    path: PathBuf,
    state: Mutex<State>,
    news: Condvar,
    stop: AtomicBool,
}

static CURRENT: Mutex<Option<Arc<Unpacked>>> = Mutex::new(None);

/// Nothing here can be left half-changed by a panic.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Unpacked {
    fn run(&self, first: usize) {
        let fill = || {
            let wanted: Vec<usize> =
                members(&self.path, kind(&self.path)?)?.into_iter().filter(|m| is_image(&m.1)).map(|m| m.0).collect();
            let mut total = 0;
            let mut full = false;
            unpack(&self.path, &wanted, first, &mut |i, data| {
                total += data.as_ref().map_or(0, Vec::len);
                full = total > MAX_CHAPTER_BYTES;
                if !full {
                    lock(&self.state).pages.insert(i, data.map(Arc::new));
                    self.news.notify_all();
                }
                !full && !self.stop.load(Ordering::Relaxed)
            })?;
            if full { Err("The archive is too large to unpack".to_string()) } else { Ok(()) }
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(fill));
        let reason = match result {
            Ok(Ok(())) => "Not in the archive".to_string(),
            Ok(Err(e)) => e,
            Err(_) => "Damaged archive".to_string(),
        };
        lock(&self.state).ended = Some(reason);
        self.news.notify_all();
    }
}

/// Frees the unpacked chapter, unless it is `path`.
pub fn keep_only(path: Option<&Path>) {
    let mut current = lock(&CURRENT);
    if current.as_ref().is_some_and(|c| Some(&*c.path) != path) {
        if let Some(old) = current.take() {
            old.stop.store(true, Ordering::Relaxed);
        }
    }
}

/// A page of the open chapter. Waits until it is unpacked, or until `stale`
/// says that nobody needs it any more.
pub fn read_packed(path: &Path, index: usize, stale: &dyn Fn() -> bool) -> Result<Arc<Vec<u8>>, String> {
    if stale() {
        return Err("Closed".into());
    }
    let chapter = {
        let mut current = lock(&CURRENT);
        match &*current {
            Some(c) if c.path == path => c.clone(),
            other => {
                if let Some(old) = other {
                    old.stop.store(true, Ordering::Relaxed);
                }
                let new = Arc::new(Unpacked {
                    path: path.into(),
                    state: Mutex::default(),
                    news: Condvar::new(),
                    stop: AtomicBool::new(false),
                });
                let worker = new.clone();
                std::thread::spawn(move || worker.run(index));
                *current = Some(new.clone());
                new
            }
        }
    };
    let mut state = lock(&chapter.state);
    loop {
        if let Some(page) = state.pages.get(&index) {
            return page.clone();
        }
        if let Some(reason) = &state.ended {
            return Err(reason.clone());
        }
        if stale() {
            return Err("Closed".into());
        }
        let wait = chapter.news.wait_timeout(state, Duration::from_millis(100));
        state = wait.unwrap_or_else(|e| e.into_inner()).0;
    }
}

// ---- EPUB --------------------------------------------------------------

/// Images of an EPUB in the order of its pages, as positions in the ZIP.
fn epub_images(zip: &mut zip::ZipArchive<BufReader<File>>) -> Option<Vec<usize>> {
    let mut text = |name: &str| {
        let data = read_all(zip.by_name(name).ok()?).ok()?;
        Some(String::from_utf8_lossy(&data).into_owned())
    };
    let container = text("META-INF/container.xml")?;
    let package = tags(&container).find(|t| t.name == "rootfile")?.get("full-path")?;
    let opf = text(&package)?;
    let mut files = HashMap::new();
    let mut images = Vec::new();
    for t in tags(&opf) {
        if t.name == "item" {
            files.insert(t.get("id")?, t.get("href")?);
        } else if t.name == "itemref" {
            let Some(href) = t.get("idref").and_then(|id| files.get(&id)) else { continue };
            let page = resolve(&package, href);
            if is_image(&page) {
                images.push(page);
                continue;
            }
            let Some(html) = text(&page) else { continue };
            for t in tags(&html) {
                let link = match t.name {
                    "img" => t.get("src"),
                    "image" => t.get("href"),
                    _ => None,
                };
                images.extend(link.map(|l| resolve(&page, &l)).filter(|l| is_image(l)));
            }
        }
    }
    // Covers are often there twice.
    let mut seen = std::collections::HashSet::new();
    images.retain(|i| seen.insert(i.clone()));
    Some(images.iter().filter_map(|i| zip.index_for_name(i)).collect())
}

struct Tag<'a> {
    /// Without a namespace prefix.
    name: &'a str,
    rest: &'a str,
}

/// Opening tags of an XML or HTML text; enough for EPUBs.
fn tags(mut s: &str) -> impl Iterator<Item = Tag<'_>> {
    std::iter::from_fn(move || loop {
        s = &s[s.find('<')? + 1..];
        if let Some(comment) = s.strip_prefix("!--") {
            s = &comment[comment.find("-->")?..];
            continue;
        }
        // A ">" inside quotes does not end the tag.
        let mut quote = None;
        let end = s.find(|c| {
            match quote {
                Some(q) if c == q => quote = None,
                None if c == '"' || c == '\'' => quote = Some(c),
                None => return c == '>',
                _ => {}
            }
            false
        })?;
        let tag = &s[..end];
        s = &s[end..];
        let len = tag.find(|c: char| c.is_whitespace() || c == '/').unwrap_or(tag.len());
        let name = tag[..len].rsplit(':').next().unwrap_or_default();
        if !name.is_empty() {
            return Some(Tag { name, rest: &tag[len..] });
        }
    })
}

impl Tag<'_> {
    /// An attribute's value, whatever its namespace prefix.
    fn get(&self, wanted: &str) -> Option<String> {
        let mut s = self.rest;
        loop {
            let eq = s.find('=')?;
            let name = s[..eq].trim_matches(|c: char| c.is_whitespace() || c == '/');
            let name = name.rsplit([':', ' ', '\n', '\t']).next().unwrap_or_default();
            let after = s[eq + 1..].trim_start();
            let quote = after.chars().next().filter(|c| *c == '"' || *c == '\'')?;
            let value = &after[1..];
            let end = value.find(quote)?;
            if name == wanted {
                let plain = value[..end].replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'");
                return Some(plain.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"));
            }
            s = &value[end + 1..];
        }
    }
}

/// The file a link inside `from` points to.
fn resolve(from: &str, link: &str) -> String {
    let link = percent_decode(link.split(['#', '?']).next().unwrap_or_default());
    let mut parts: Vec<&str> = match link.starts_with('/') {
        true => Vec::new(),
        false => from.split('/').collect(),
    };
    parts.pop();
    for p in link.split('/') {
        match p {
            "" | "." => {}
            ".." => drop(parts.pop()),
            p => parts.push(p),
        }
    }
    parts.join("/")
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let hex = |n: usize| b.get(n).and_then(|c| (*c as char).to_digit(16));
        match (b[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_names() {
        assert_eq!(stem("Vol. 1.CBR"), Some("Vol. 1"));
        assert_eq!(stem("a.epub"), Some("a"));
        assert_eq!(stem("a.tar.gz"), None);
        assert_eq!(stem("cbz"), None);
    }

    #[test]
    fn epub_links() {
        assert_eq!(resolve("OEBPS/Text/p1.xhtml", "../Images/a%20b.jpg#x"), "OEBPS/Images/a b.jpg");
        assert_eq!(resolve("content.opf", "./p.xhtml"), "p.xhtml");
        assert_eq!(resolve("a/b.opf", "/c/d.jpg"), "c/d.jpg");
    }

    #[test]
    fn epub_tags() {
        let s = r#"<?xml version="1.0"?><!-- <img src="no"/> --><svg:image width='1' xlink:href='a&amp;b.jpg'/>
            <img alt="x > y" src = "c.png"><br/><p>1 < 2</p><img src="open"#;
        let found: Vec<_> = tags(s).filter_map(|t| t.get("href").or(t.get("src"))).collect();
        assert_eq!(found, ["a&b.jpg", "c.png"]);
    }
}
