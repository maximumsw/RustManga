//! Background threads for scanning and decoding, so drawing never waits.

use crate::bitmap::Bitmap;
use crate::library::{self, Manga, Page, Root, Scan};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};

pub const THUMB: (usize, usize) = (360, 540);

pub struct PageJob {
    pub epoch: u64,
    pub index: usize,
    pub page: Page,
    /// Size the page is shown at; long strips only limit the width.
    pub fit: (usize, Option<usize>),
    /// Upright pages only get half the width, as two are shown side by side.
    pub half: bool,
}

pub enum Job {
    Scan(Root),
    Cover(Box<Manga>),
    Page(PageJob),
}

pub struct PageImage {
    pub w: usize,
    pub h: usize,
    /// Reduced to screen size, when the original is larger than that.
    pub fit: Option<Bitmap>,
    /// Original, kept for zooming or when no reduction was needed.
    pub full: Option<Bitmap>,
}

pub enum Done {
    Scan(Scan),
    Cover(PathBuf, Option<Bitmap>),
    Page(u64, usize, Result<PageImage, String>),
}

struct Shared {
    jobs: Mutex<Vec<Job>>,
    ready: Condvar,
    epoch: AtomicU64,
    covers: Option<PathBuf>,
}

pub struct Loader {
    shared: Arc<Shared>,
    pub done: Receiver<Done>,
}

impl Loader {
    /// `covers` is the thumbnail cache folder, `wake` runs after each result.
    pub fn new(covers: Option<PathBuf>, wake: impl Fn() + Send + Sync + 'static) -> Loader {
        if let Some(c) = &covers {
            let _ = std::fs::create_dir_all(c);
        }
        let shared = Arc::new(Shared {
            jobs: Mutex::new(Vec::new()),
            ready: Condvar::new(),
            epoch: AtomicU64::new(0),
            covers,
        });
        let (tx, done) = channel();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        for _ in 0..3 {
            let (shared, tx, wake) = (shared.clone(), tx.clone(), wake.clone());
            std::thread::spawn(move || work(&shared, &tx, &*wake));
        }
        Loader { shared, done }
    }

    pub fn push(&self, job: Job) {
        self.shared.jobs.lock().unwrap().push(job);
        self.shared.ready.notify_one();
    }

    /// Starts a new chapter: page jobs queued for older ones are dropped.
    pub fn next_epoch(&self) -> u64 {
        let epoch = self.shared.epoch.fetch_add(1, Ordering::Relaxed) + 1;
        self.shared.jobs.lock().unwrap().retain(|j| !matches!(j, Job::Page(_)));
        epoch
    }
}

fn work(shared: &Shared, tx: &Sender<Done>, wake: &dyn Fn()) {
    loop {
        let job = {
            let mut jobs = shared.jobs.lock().unwrap();
            loop {
                if !jobs.is_empty() {
                    // Pages first, then the rest in order.
                    let i = jobs.iter().position(|j| matches!(j, Job::Page(_))).unwrap_or(0);
                    break jobs.remove(i);
                }
                jobs = shared.ready.wait(jobs).unwrap();
            }
        };
        let done = match job {
            Job::Scan(root) => Done::Scan(library::scan(&root)),
            Job::Cover(m) => {
                let b = guarded(|| cover(shared, &m)).ok();
                Done::Cover(m.path, b)
            }
            Job::Page(j) => {
                if j.epoch != shared.epoch.load(Ordering::Relaxed) {
                    continue;
                }
                Done::Page(j.epoch, j.index, guarded(|| {
                    load_page(&j, &|| j.epoch != shared.epoch.load(Ordering::Relaxed))
                }))
            }
        };
        if tx.send(done).is_err() {
            return;
        }
        wake();
    }
}

/// A damaged file must not take the app down, even if a decoder panics.
fn guarded<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err("Damaged image".into()))
}

fn load_page(j: &PageJob, stale: &dyn Fn() -> bool) -> Result<PageImage, String> {
    let full = Bitmap::decode(&j.page.read(stale)?)?;
    let (w, h) = (full.w, full.h);
    let width = if j.half && w <= h { j.fit.0 / 2 } else { j.fit.0 };
    let mut scale = width as f32 / w as f32;
    if let Some(max_h) = j.fit.1 {
        scale = scale.min(max_h as f32 / h as f32);
    }
    let fit = (scale < 1.0)
        .then(|| full.shrink((w as f32 * scale).round() as usize, (h as f32 * scale).round() as usize));
    // Long strips do not zoom, and their originals can be very large.
    let keep = fit.is_none() || j.fit.1.is_some();
    Ok(PageImage { w, h, fit, full: keep.then_some(full) })
}

fn cover(shared: &Shared, m: &Manga) -> Result<Bitmap, String> {
    let file = shared.covers.as_ref().map(|d| d.join(library::cover_stamp(m) + ".jpg"));
    if let Some(b) = file.as_ref().and_then(|f| std::fs::read(f).ok()).and_then(|b| Bitmap::decode(&b).ok()) {
        return Ok(b);
    }
    let thumb = Bitmap::decode(&library::cover_bytes(m)?)?.thumbnail(THUMB.0, THUMB.1);
    if let (Some(f), Some(jpeg)) = (file, thumb.to_jpeg()) {
        let _ = std::fs::write(f, jpeg);
    }
    Ok(thumb)
}
