//! Background threads for files, decoding and the internet, so drawing never
//! waits.

use crate::bitmap::Bitmap;
use crate::library::{self, Manga, Page, Root, Scan};
use crate::source::{Found, Remote, Site, Title};
use crate::update::{self, Release};
use crate::web::{self, Web};
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::SystemTime;

pub const THUMB: (usize, usize) = (360, 540);
/// Fetched pages are kept for reading back and forth, up to this much.
const PAGES_LIMIT: u64 = 300 << 20;
const COVERS_LIMIT: u64 = 100 << 20;
/// Pages fetched at a time. More would split a slow connection so far that
/// the page being waited for comes last.
const PAGES_AT_ONCE: usize = 2;
/// Covers can be large, and must leave room for searches.
const COVERS_AT_ONCE: usize = 3;
/// Waiting pages further than this from the current one are forgotten, as the
/// reader does.
const NEAR: usize = 6;

pub struct PageJob {
    pub epoch: u64,
    pub index: usize,
    pub page: Page,
    /// Size the page is shown at; long strips only limit the width.
    pub fit: (usize, Option<usize>),
    /// Upright pages only get half the width, as two are shown side by side.
    pub half: bool,
    /// Plain margins are cut off.
    pub crop: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Download {
    pub site: Site,
    /// Address of the chapter within the site, and what stands for it here.
    pub url: String,
    pub id: PathBuf,
    /// Names of the folder and the file to make, without an extension.
    pub title: String,
    pub name: String,
}

/// What to do with a page.
#[derive(Clone, PartialEq, Debug)]
pub enum Keep {
    /// Save it as a picture of this name, without an extension.
    Save(String),
    /// Put it where another app can be given it.
    Share(String),
    /// Make it the cover of the title at this path.
    Cover(PathBuf),
}

pub enum Job {
    Scan(Option<Root>),
    Cover(Box<Manga>),
    Page(PageJob),
    /// The list of pages of an online chapter: its site, address and id.
    Pages(Site, String, PathBuf),
    /// Request number, site, text, whether the latest are wanted without one,
    /// and page of results.
    Search(u64, Site, String, bool, usize),
    Title(Site, String),
    /// Does something with the file of one page.
    Keep(Page, Keep),
    Download(Download),
    /// A list of sites or an index of Mihon extensions, by its address; what it
    /// said the last time, and whether sites for adults are wanted.
    Repo(String, Option<String>, bool),
    /// Looks for a newer version; true when the user asked.
    CheckUpdate(bool),
    /// Fetches a new version from this address and puts it in place.
    GetUpdate(String),
}

pub struct PageImage {
    pub w: usize,
    pub h: usize,
    /// At the size it has on the screen, unless that is the original's.
    pub fit: Option<Bitmap>,
    /// Original, kept for zooming or when it is shown as it is.
    pub full: Option<Bitmap>,
}

pub enum Done {
    Scan(Scan),
    Cover(PathBuf, Option<Bitmap>),
    Page(u64, usize, Result<PageImage, String>),
    Pages(PathBuf, Result<Vec<Page>, String>),
    Search(u64, Result<Found, String>),
    Title(Site, String, Result<Title, String>),
    /// How many pages of a download are there, and of how many.
    Progress(PathBuf, usize, usize),
    Download(PathBuf, Result<PathBuf, String>),
    /// How much of an index has been read, and how much there is.
    Reading(String, usize, usize),
    Repo(String, Result<String, String>),
    Kept(Keep, Result<PathBuf, String>),
    Update(bool, Result<Option<Release>, String>),
    /// The new version is in place, or, on Android, the package to install.
    Updated(Result<Option<PathBuf>, String>),
}

/// Slow servers must not keep local files waiting, nor downloads reading.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Disk,
    Net,
    Download,
}

impl Job {
    fn kind(&self) -> Kind {
        match self {
            Job::Page(PageJob { page: Page::Online(_), .. }) => Kind::Net,
            Job::Cover(m) if library::remote_cover(m).is_some() => Kind::Net,
            Job::Keep(Page::Online(_), _) => Kind::Net,
            Job::Scan(_) | Job::Cover(_) | Job::Page(_) | Job::Keep(..) => Kind::Disk,
            Job::Pages(..) | Job::Search(..) | Job::Title(..) | Job::Repo(..) | Job::CheckUpdate(_) | Job::GetUpdate(_) => Kind::Net,
            Job::Download(_) => Kind::Download,
        }
    }

    /// What the user is waiting for goes first, and of pages the nearest to
    /// the current one, with a preference for those ahead.
    fn rank(&self, current: usize) -> (u8, usize) {
        match self {
            Job::Page(j) if j.index >= current => (0, (j.index - current) * 2),
            Job::Page(j) => (0, (current - j.index) * 2 + 1),
            Job::Pages(..) | Job::Keep(..) => (1, 0),
            Job::Search(..) => (2, 0),
            Job::Title(..) | Job::Repo(..) => (3, 0),
            _ => (4, 0),
        }
    }
}

/// The app's own folders; without one, the respective files are not kept.
#[derive(Default, Clone)]
pub struct Places {
    pub covers: Option<PathBuf>,
    /// Covers the user has chosen.
    pub chosen: Option<PathBuf>,
    /// Where pages are saved as pictures.
    pub pictures: Option<PathBuf>,
    pub pages: Option<PathBuf>,
    /// Laid out like Mihon's folder, with `downloads` in it.
    pub library: Option<PathBuf>,
    /// Where a new version of the app is put before it is installed.
    pub updates: Option<PathBuf>,
}

impl Places {
    pub fn new(private: Option<&Path>, library: Option<PathBuf>) -> Places {
        let updates = private.map(|p| p.join("update"));
        let chosen = private.map(|p| p.join("chosen-covers"));
        Places { covers: private.map(|p| p.join("covers")), chosen, pictures: None, pages: private.map(|p| p.join("pages")), library, updates }
    }
}

#[derive(Default)]
struct Queue {
    jobs: Vec<Job>,
    /// Pages being fetched right now.
    fetching: usize,
    /// Covers being fetched right now.
    covering: usize,
    /// The page on the screen.
    current: usize,
}

impl Queue {
    fn take(&mut self, kind: Kind) -> Option<Job> {
        let current = self.current;
        self.jobs.retain(|j| !matches!(j, Job::Page(p) if p.index.abs_diff(current) > NEAR));
        let fetched = |j: &Job| matches!(j, Job::Page(_)) && j.kind() == Kind::Net;
        // Covers leave the connection to pages.
        let reading = self.fetching > 0 || self.jobs.iter().any(fetched);
        let may = |j: &Job| {
            j.kind() == kind
                && !(fetched(j) && self.fetching >= PAGES_AT_ONCE)
                && !(kind == Kind::Net
                    && matches!(j, Job::Cover(_))
                    && (reading || self.covering >= COVERS_AT_ONCE))
        };
        let ready = self.jobs.iter().enumerate().filter(|(_, j)| may(j));
        let (i, _) = ready.min_by_key(|(_, j)| j.rank(current))?;
        let job = self.jobs.remove(i);
        self.fetching += usize::from(fetched(&job));
        self.covering += usize::from(kind == Kind::Net && matches!(job, Job::Cover(_)));
        Some(job)
    }
}

struct Shared {
    jobs: Mutex<Queue>,
    ready: Condvar,
    epoch: AtomicU64,
    /// Changes with every search, so that covers for the last one stop.
    search: AtomicU64,
    /// Downloads that should stop, by chapter.
    cancelled: Mutex<HashSet<PathBuf>>,
    places: Places,
    web: Box<dyn Web>,
}

pub struct Loader {
    shared: Arc<Shared>,
    pub done: Receiver<Done>,
}

impl Loader {
    /// `wake` runs after each result.
    pub fn new(places: Places, web: impl Web + 'static, wake: impl Fn() + Send + Sync + 'static) -> Loader {
        for dir in [&places.covers, &places.pages].into_iter().flatten() {
            let _ = fs::create_dir_all(dir);
        }
        let old = places.clone();
        std::thread::spawn(move || {
            for (dir, limit) in [(old.covers, COVERS_LIMIT), (old.pages, PAGES_LIMIT)] {
                if let Some(dir) = dir {
                    prune(&dir, limit);
                }
            }
        });
        let shared = Arc::new(Shared {
            jobs: Mutex::default(),
            ready: Condvar::new(),
            epoch: AtomicU64::new(0),
            search: AtomicU64::new(0),
            cancelled: Mutex::default(),
            places,
            web: Box::new(web),
        });
        let (tx, done) = channel();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let disk = [Kind::Disk; 3];
        for kind in disk.into_iter().chain([Kind::Net; 6]).chain([Kind::Download]) {
            let (shared, tx, wake) = (shared.clone(), tx.clone(), wake.clone());
            std::thread::spawn(move || work(kind, &shared, &tx, &*wake));
        }
        Loader { shared, done }
    }

    /// Where pages can be saved.
    pub fn pictures(&self) -> Option<&Path> {
        self.shared.places.pictures.as_deref()
    }

    /// The file of the cover the user has chosen for a title, if any.
    pub fn chosen_cover(&self, manga: &Path) -> Option<PathBuf> {
        chosen_cover(&self.shared.places, manga).filter(|f| f.is_file())
    }

    /// Where the app keeps its downloads.
    pub fn library(&self) -> Option<&Path> {
        self.shared.places.library.as_deref()
    }

    pub fn push(&self, job: Job) {
        if let Job::Download(d) = &job {
            self.shared.cancelled.lock().unwrap().remove(&d.id);
        }
        self.shared.jobs.lock().unwrap().jobs.push(job);
        self.shared.ready.notify_all();
    }

    /// Stops a download that is waiting or running.
    pub fn cancel(&self, id: &Path) {
        self.shared.cancelled.lock().unwrap().insert(id.into());
        self.shared.jobs.lock().unwrap().jobs.retain(|j| !matches!(j, Job::Download(d) if d.id == id));
    }

    /// Starts a new chapter: page jobs queued for older ones are dropped.
    pub fn next_epoch(&self) -> u64 {
        let epoch = self.shared.epoch.fetch_add(1, Ordering::Relaxed) + 1;
        self.shared.jobs.lock().unwrap().jobs.retain(|j| !matches!(j, Job::Page(_)));
        epoch
    }

    /// Tells which page is on the screen.
    pub fn look_at(&self, page: usize) {
        self.shared.jobs.lock().unwrap().current = page;
    }

    /// Forgets covers of titles outside the library that have not arrived.
    pub fn drop_covers(&self) {
        self.shared.search.fetch_add(1, Ordering::Relaxed);
        let mut queue = self.shared.jobs.lock().unwrap();
        queue.jobs.retain(|j| !matches!(j, Job::Cover(m) if m.online.as_ref().is_some_and(|o| !o.kept)));
    }
}

fn work(kind: Kind, shared: &Shared, tx: &Sender<Done>, wake: &(dyn Fn() + Sync)) {
    if let (Kind::Download, Some(dir)) = (kind, &shared.places.library) {
        remove_parts(&dir.join("downloads"));
    }
    // Unpacking the next pages must not hold up the turning of this one.
    #[cfg(target_os = "android")]
    // SAFETY: only changes how this thread is scheduled.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
    loop {
        let job = {
            let mut jobs = shared.jobs.lock().unwrap();
            loop {
                if let Some(job) = jobs.take(kind) {
                    break job;
                }
                jobs = shared.ready.wait(jobs).unwrap();
            }
        };
        let fetched = kind == Kind::Net && matches!(job, Job::Page(_));
        let covered = kind == Kind::Net && matches!(job, Job::Cover(_));
        let done = run(job, shared, tx, wake);
        if fetched || covered {
            let mut jobs = shared.jobs.lock().unwrap();
            jobs.fetching -= usize::from(fetched);
            jobs.covering -= usize::from(covered);
            drop(jobs);
            // Whatever had to wait for this may go on.
            shared.ready.notify_all();
        }
        let Some(done) = done else { continue };
        if tx.send(done).is_err() {
            return;
        }
        wake();
    }
}

fn run(job: Job, shared: &Shared, tx: &Sender<Done>, wake: &(dyn Fn() + Sync)) -> Option<Done> {
    let web = &*shared.web;
    Some(match job {
        Job::Scan(root) => Done::Scan(library::scan_all(root.as_ref(), shared.places.library.as_deref())),
        Job::Cover(m) => {
            let passing = m.online.as_ref().is_some_and(|o| !o.kept);
            let search = shared.search.load(Ordering::Relaxed);
            let stale = || passing && search != shared.search.load(Ordering::Relaxed);
            let b = guarded(|| cover(shared, &m, &stale)).ok();
            if b.is_none() && stale() {
                return None;
            }
            Done::Cover(m.path, b)
        }
        Job::Page(j) => {
            if j.epoch != shared.epoch.load(Ordering::Relaxed) {
                return None;
            }
            Done::Page(j.epoch, j.index, guarded(|| {
                load_page(shared, &j, &|| j.epoch != shared.epoch.load(Ordering::Relaxed))
            }))
        }
        Job::Pages(site, url, id) => {
            let pages = guarded(|| site.pages(web, &url));
            Done::Pages(id, pages.map(|p| p.into_iter().map(Page::Online).collect()))
        }
        Job::Keep(page, keep) => {
            let result = guarded(|| keep_page(shared, &page, &keep));
            Done::Kept(keep, result)
        }
        Job::Repo(url, old, adult) => {
            let tell = |n, all| {
                let _ = tx.send(Done::Reading(url.clone(), n, all));
                wake();
            };
            let known = |id| Site::by_mihon_id(id).map(|s| s.domain().to_string());
            let text = guarded(|| crate::catalog::read(web, &url, old.as_deref(), adult, &known, &tell));
            Done::Repo(url, text)
        }
        Job::CheckUpdate(asked) => {
            let found = web.text(update::RELEASES, web::Send::Nothing);
            Done::Update(asked, found.and_then(|j| update::parse(&j, env!("CARGO_PKG_VERSION"), update::wanted())))
        }
        Job::GetUpdate(url) => Done::Updated(guarded(|| get_update(shared, &url))),
        Job::Search(n, site, query, latest, page) => Done::Search(n, guarded(|| site.search(web, &query, latest, page))),
        Job::Title(site, url) => {
            let title = guarded(|| site.title(web, &url));
            Done::Title(site, url, title)
        }
        Job::Download(d) => {
            let progress = |done, total| {
                let _ = tx.send(Done::Progress(d.id.clone(), done, total));
                wake();
            };
            let file = guarded(|| download(shared, &d, &progress));
            Done::Download(d.id, file)
        }
    })
}

/// Downloads a new version. Android installs the package by itself, and so does
/// the installer for Windows; else the program is replaced, to start next time.
fn get_update(shared: &Shared, url: &str) -> Result<Option<PathBuf>, String> {
    let data = shared.web.fetch(url, web::Send::Nothing, "", &|| false)?;
    if cfg!(target_os = "android") {
        let dir = shared.places.updates.as_ref().ok_or("Nowhere to keep the download")?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let file = dir.join("RustManga.apk");
        std::fs::write(&file, data).map_err(|e| e.to_string())?;
        Ok(Some(file))
    } else if let Some(kind) = update::package() {
        if !data.starts_with(kind.magic()) {
            return Err("The download is damaged".into());
        }
        let dir = shared.places.updates.as_ref().ok_or("Nowhere to keep the download")?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let file = dir.join(kind.file_name());
        std::fs::write(&file, data).map_err(|e| e.to_string())?;
        let done = update::install_package(kind, &file);
        let _ = std::fs::remove_file(&file);
        done.map(|_| None)
    } else if update::installed() {
        if !data.starts_with(b"MZ") {
            return Err("The download is damaged".into());
        }
        let dir = shared.places.updates.as_ref().ok_or("Nowhere to keep the download")?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let file = dir.join("setup.exe");
        std::fs::write(&file, data).map_err(|e| e.to_string())?;
        Ok(Some(file))
    } else {
        let exe = update::program().map_err(|e| e.to_string())?;
        update::replace(&exe, &data).map(|_| None)
    }
}

/// A damaged file must not take the app down, even if a decoder panics.
fn guarded<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err("Damaged data".into()))
}

/// Fetches a page, or takes it from the cache.
fn fetch(shared: &Shared, page: &Remote, stale: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
    let file = shared.places.pages.as_ref().map(|d| d.join(format!("{:x}", md5::compute(&page.url))));
    if let Some(data) = file.as_ref().and_then(|f| fs::read(f).ok()).filter(|d| !d.is_empty()) {
        return Ok(data);
    }
    let data = page.fetch(&*shared.web, stale)?;
    if image::guess_format(&data).is_err() {
        return Err("The site sent something that is not an image".into());
    }
    if let Some(f) = file {
        // Written aside first: several threads may want the same page.
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let part = f.with_extension(format!("part{}", NEXT.fetch_add(1, Ordering::Relaxed)));
        if fs::write(&part, &data).and_then(|_| fs::rename(&part, &f)).is_err() {
            let _ = fs::remove_file(&part);
        }
    }
    Ok(data)
}

/// Pages are not kept enlarged to more pixels than this, as long strips would
/// take too much memory.
const ENLARGED: usize = 8_000_000;

fn load_page(shared: &Shared, j: &PageJob, stale: &dyn Fn() -> bool) -> Result<PageImage, String> {
    let full = match &j.page {
        Page::Online(r) => Bitmap::decode(&fetch(shared, r, stale)?)?,
        page => page.decode(stale)?,
    };
    let full = if j.crop { full.crop_borders().unwrap_or(full) } else { full };
    let (w, h) = (full.w, full.h);
    let width = if j.half && w <= h { j.fit.0 / 2 } else { j.fit.0 };
    let mut scale = width as f32 / w as f32;
    if let Some(max_h) = j.fit.1 {
        scale = scale.min(max_h as f32 / h as f32);
    }
    let (fw, fh) = ((w as f32 * scale).round() as usize, (h as f32 * scale).round() as usize);
    let fit = if scale < 1.0 {
        Some(full.shrink(fw, fh))
    } else if (fw, fh) != (w, h) && fw * fh <= ENLARGED {
        // Done here once, and not in every frame that shows the page.
        Some(full.enlarge(fw, fh))
    } else {
        None
    };
    // Strips ask again when zoomed, as their originals can be very large.
    let keep = fit.is_none() || j.fit.1.is_some();
    Ok(PageImage { w, h, fit, full: keep.then_some(full) })
}

fn chosen_cover(places: &Places, manga: &Path) -> Option<PathBuf> {
    Some(places.chosen.as_ref()?.join(format!("{:x}.jpg", md5::compute(manga.to_string_lossy().as_bytes()))))
}

fn keep_page(shared: &Shared, page: &Page, keep: &Keep) -> Result<PathBuf, String> {
    let data = match page {
        Page::Online(r) => Arc::new(fetch(shared, r, &|| false)?),
        page => page.read(&|| false)?,
    };
    let write = |file: PathBuf, data: &[u8]| {
        let dir = file.parent().ok_or("Nowhere to save the page")?;
        fs::create_dir_all(dir).and_then(|_| fs::write(&file, data)).map_err(|e| e.to_string())?;
        Ok(file)
    };
    let (dir, name) = match keep {
        Keep::Cover(manga) => {
            let thumb = Bitmap::decode(&data)?.thumbnail(THUMB.0, THUMB.1).to_jpeg().ok_or("Damaged data")?;
            return write(chosen_cover(&shared.places, manga).ok_or("Nowhere to save the page")?, &thumb);
        }
        Keep::Save(name) => (&shared.places.pictures, name),
        Keep::Share(name) => (&shared.places.updates, name),
    };
    let kind = image::guess_format(&data).map_err(|_| "Damaged data")?;
    let file = format!("{}.{}", library::file_name(name), kind.extensions_str()[0]);
    write(dir.as_ref().ok_or("Nowhere to save the page")?.join(file), &data)
}

fn cover(shared: &Shared, m: &Manga, stale: &dyn Fn() -> bool) -> Result<Bitmap, String> {
    let chosen = chosen_cover(&shared.places, &m.path).and_then(|f| fs::read(f).ok());
    if let Some(b) = chosen.and_then(|b| Bitmap::decode(&b).ok()) {
        return Ok(b);
    }
    let file = shared.places.covers.as_ref().map(|d| d.join(library::cover_stamp(m) + ".jpg"));
    if let Some(b) = file.as_ref().and_then(|f| fs::read(f).ok()).and_then(|b| Bitmap::decode(&b).ok()) {
        return Ok(b);
    }
    let thumb = Bitmap::decode(&library::cover_bytes(m, &*shared.web, stale)?)?.thumbnail(THUMB.0, THUMB.1);
    if let (Some(f), Some(jpeg)) = (file, thumb.to_jpeg()) {
        let _ = fs::write(f, jpeg);
    }
    Ok(thumb)
}

/// Saves a chapter as a CBZ file, named and placed as Mihon would.
fn download(shared: &Shared, d: &Download, progress: &dyn Fn(usize, usize)) -> Result<PathBuf, String> {
    let dir = shared.places.library.as_ref().ok_or("There is no folder for downloads")?;
    let dir = dir.join("downloads").join(d.site.folder()).join(library::file_name(&d.title));
    let file = dir.join(format!("{}.cbz", d.name));
    if file.is_file() {
        return Ok(file);
    }
    let stale = || shared.cancelled.lock().unwrap().contains(&d.id);
    if stale() {
        return Err("Cancelled".into());
    }
    let pages = d.site.pages(&*shared.web, &d.url)?;
    progress(0, pages.len());
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot make a folder: {e}"))?;
    // Scans skip this name, so a half-finished chapter never shows up.
    let part = dir.join(format!("{}.cbz.part", d.name));
    let result = (|| {
        let failed = |e: std::io::Error| format!("Cannot save: {e}");
        let mut zip = zip::ZipWriter::new(fs::File::create(&part).map_err(failed)?);
        // Images do not get smaller by packing.
        let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (i, page) in pages.iter().enumerate() {
            let data = fetch(shared, page, &stale)?;
            let ending = image::guess_format(&data).ok().and_then(|f| f.extensions_str().first()).unwrap_or(&"jpg");
            zip.start_file(format!("{:03}.{ending}", i + 1), stored).map_err(|e| format!("Cannot save: {e}"))?;
            zip.write_all(&data).map_err(failed)?;
            progress(i + 1, pages.len());
            if stale() {
                return Err("Cancelled".into());
            }
        }
        zip.finish().map_err(|e| format!("Cannot save: {e}"))?.sync_all().map_err(failed)?;
        fs::rename(&part, &file).map_err(failed)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result.map(|_| file)
}

/// Removes what downloads left behind when the app was closed meanwhile.
fn remove_parts(downloads: &Path) {
    for title in library::subdirs(downloads).iter().flat_map(|site| library::subdirs(site)) {
        for file in library::entries(&title) {
            if file.to_string_lossy().ends_with(".cbz.part") {
                let _ = fs::remove_file(file);
            }
        }
    }
}

/// Deletes the oldest files of a cache folder until it is small enough.
fn prune(dir: &Path, limit: u64) {
    let Ok(read) = fs::read_dir(dir) else { return };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = read
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok().filter(|m| m.is_file())?;
            Some((m.modified().ok()?, m.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, size, path) in files {
        if total <= limit {
            return;
        }
        if fs::remove_file(path).is_ok() {
            total -= size;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caches_stay_small() {
        let dir = std::env::temp_dir().join(format!("rustmanga-prune-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for (i, name) in ["old", "middle", "new"].iter().enumerate() {
            let f = fs::File::create(dir.join(name)).unwrap();
            (&f).write_all(&[0; 10]).unwrap();
            f.set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(i as u64 * 100)).unwrap();
        }
        prune(&dir, 25);
        assert!(!dir.join("old").exists() && dir.join("middle").exists() && dir.join("new").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
