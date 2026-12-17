//! Finds manga in Mihon-style storage folders. Only ever reads.

use crate::names::{chapter_number, natural_cmp, strip_download_hash};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const IMAGES: [&str; 6] = ["jpg", "jpeg", "png", "webp", "gif", "bmp"];
const UNSUPPORTED: [&str; 8] = ["rar", "cbr", "7z", "cb7", "tar", "cbt", "epub", "avif"];
const MAX_PAGE_BYTES: u64 = 200 << 20;

#[derive(Clone, Debug)]
pub struct Chapter {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct Manga {
    pub title: String,
    pub source: String,
    pub path: PathBuf,
    pub cover: Option<PathBuf>,
    /// In reading order, first chapter first.
    pub chapters: Vec<Chapter>,
}

#[derive(Clone, Debug)]
pub enum Page {
    File(PathBuf),
    Zip(PathBuf, usize),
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

fn is_image(name: &str) -> bool {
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
    let mut scan = Scan::default();
    let bases = match root {
        Root::Storage(dir) => mihon_folders(dir),
        Root::Folder(dir) if dir.join("local").is_dir() || dir.join("downloads").is_dir() => vec![dir.clone()],
        Root::Folder(dir) => mihon_folders(dir),
    };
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
    if let (Root::Folder(dir), true) = (root, scan.bases.is_empty()) {
        for m in subdirs(dir) {
            add_manga(&mut scan, m, "Local", false);
        }
        if scan.manga.is_empty() {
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
        } else if ext == "cbz" || ext == "zip" {
            &file[..file.len() - 4]
        } else {
            if is_image(&file) && file.to_lowercase().starts_with("cover.") {
                cover = Some(p);
            } else if UNSUPPORTED.contains(&ext.as_str()) {
                scan.skipped += 1;
            }
            continue;
        };
        let label = if download { strip_download_hash(label) } else { label };
        chapters.push(Chapter { name: label.to_string(), path: p });
    }
    if chapters.is_empty() {
        return;
    }
    sort_chapters(&title, &mut chapters);
    scan.manga.push(Manga { title, source: source.to_string(), path, cover, chapters });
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
    let mut found: Vec<(String, Page)> = if chapter.is_dir() {
        entries(chapter)
            .into_iter()
            .filter(|p| p.is_file() && is_image(&name(p)))
            .map(|p| (name(&p), Page::File(p)))
            .collect()
    } else {
        let zip = open_zip(chapter)?;
        (0..zip.len())
            .filter_map(|i| zip.name_for_index(i).map(|n| (n.to_string(), i)))
            .filter(|(n, _)| is_image(n))
            .map(|(n, i)| (n, Page::Zip(chapter.to_path_buf(), i)))
            .collect()
    };
    if found.is_empty() {
        return Err("No images in this chapter".into());
    }
    found.sort_by(|a, b| natural_cmp(&a.0, &b.0));
    Ok(found.into_iter().map(|f| f.1).collect())
}

fn open_zip(path: &Path) -> Result<zip::ZipArchive<BufReader<File>>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    zip::ZipArchive::new(BufReader::new(file)).map_err(|e| e.to_string())
}

impl Page {
    pub fn read(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        match self {
            Page::File(p) => {
                let f = File::open(p).map_err(|e| e.to_string())?;
                f.take(MAX_PAGE_BYTES).read_to_end(&mut out).map_err(|e| e.to_string())?;
            }
            Page::Zip(p, i) => {
                let mut zip = open_zip(p)?;
                let f = zip.by_index(*i).map_err(|e| e.to_string())?;
                f.take(MAX_PAGE_BYTES).read_to_end(&mut out).map_err(|e| e.to_string())?;
            }
        }
        Ok(out)
    }
}

/// Changes when the cover's source file does, so thumbnails can be cached.
pub fn cover_stamp(m: &Manga) -> String {
    let path = m.cover.as_ref().unwrap_or(&m.chapters[0].path);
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

pub fn cover_bytes(m: &Manga) -> Result<Vec<u8>, String> {
    match &m.cover {
        Some(p) => Page::File(p.clone()).read(),
        None => pages(&m.chapters[0].path)?[0].read(),
    }
}
