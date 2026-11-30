//! Foreground decoding and speculative decoding use separate workers.
//! Navigation supersedes pending requests; stale results never replace the selected file.
use crate::backend::{self, Loaded};
use eframe::egui;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc, Condvar, Mutex,
    },
    time::SystemTime,
};

const MAX_ENTRIES: usize = 8;
const MIB: u64 = 1024 * 1024;

/// Cache size for decoded images: an eighth of the installed memory, between 256 MiB and 2 GiB.
/// A fixed 256 MiB held one or two 24 MP photos, so neighbours prefetched for them were evicted
/// before they were shown.
fn cache_budget(total_memory: Option<u64>) -> usize {
    total_memory.map_or(256 * MIB, |total| (total / 8).clamp(256 * MIB, 2048 * MIB)) as usize
}

/// Memory a decoded image will take in the cache, from its header; `None` when the header cannot
/// be read without decoding (formats handled by ImageMagick, comic pages not yet extracted).
fn estimated_bytes(path: &Path, limit: u32) -> Option<usize> {
    let (width, height) =
        image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_dimensions().ok()?;
    let display = if width > limit || height > limit { limit * limit } else { width * height };
    Some((width as usize * height as usize + display as usize) * 4)
}
static SERIAL: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, PartialEq, Eq)]
struct Key {
    path: PathBuf,
    len: u64,
    modified: Option<SystemTime>,
    revision: u64,
    limit: u32,
}
impl Key {
    fn new(path: PathBuf, revision: u64, limit: u32) -> Self {
        let meta = crate::comic::metadata(&path).or_else(|| std::fs::metadata(&path).ok());
        Self {
            path,
            len: meta.as_ref().map(|m| m.len()).unwrap_or(0),
            modified: meta.and_then(|m| m.modified().ok()),
            revision,
            limit,
        }
    }
}

pub struct Prepared {
    pub serial: u64,
    pub file_bytes: Option<u64>,
    pub created: Option<SystemTime>,
    pub has_alpha: bool,
    pub loaded: Loaded,
    pub display: Arc<egui::ColorImage>,
}
impl Prepared {
    pub fn new(loaded: Loaded, limit: u32) -> Self {
        Self::prepare_if(loaded, limit, || true).unwrap()
    }
    fn prepare_if(loaded: Loaded, limit: u32, mut current: impl FnMut() -> bool) -> Option<Self> {
        if !current() {
            return None;
        }
        let (display, has_alpha) = crate::pixels::display_image(&loaded.pixels, limit);
        if !current() {
            return None;
        }
        Some(Self {
            serial: SERIAL.fetch_add(1, Ordering::Relaxed),
            file_bytes: None,
            created: None,
            has_alpha,
            loaded,
            display: Arc::new(display),
        })
    }
    fn bytes(&self) -> usize {
        self.loaded.pixels.as_raw().len() + self.display.pixels.len() * 4
    }
}
/// Decoding of the image named on the command line, started before the window exists so that
/// it overlaps window and GPU setup. The loader uses it for its first request of that file.
pub struct Preload {
    path: PathBuf,
    result: mpsc::Receiver<backend::Result<Loaded>>,
}
impl Preload {
    /// `None` for paths the loader does not decode directly (missing files, comic books).
    pub fn start(path: &Path) -> Option<Self> {
        if !path.is_file() || crate::comic::supported(path) {
            return None;
        }
        let path = std::path::absolute(path).ok()?;
        let (tx, result) = mpsc::channel();
        let file = path.clone();
        std::thread::spawn(move || {
            let r = backend::load(&file);
            let _ = tx.send(r);
        });
        Some(Self { path, result })
    }
    /// The decoded image, when this preload is for `path`.
    fn take(self, path: &Path) -> Option<backend::Result<Loaded>> {
        (self.path == path).then(|| self.result.recv().ok()).flatten()
    }
}

pub struct Ready {
    pub id: u64,
    pub path: PathBuf,
    pub result: backend::Result<Arc<Prepared>>,
}
#[derive(Clone)]
struct Job {
    id: u64,
    key: Key,
}
#[derive(Default)]
struct State {
    revision: u64,
    next_id: u64,
    target: Option<Job>,
    foreground: Option<Job>,
    prefetch: VecDeque<Job>,
    speculative_keys: Vec<Key>,
    cache: VecDeque<(Key, Arc<Prepared>)>,
    preload: Option<Preload>,
    budget: usize,
    stopped: bool,
}
impl State {
    fn needs(&self, key: &Key, foreground: bool) -> bool {
        !self.stopped
            && self.revision == key.revision
            && (self.target.as_ref().is_some_and(|j| &j.key == key)
                || (!foreground && self.speculative_keys.contains(key)))
    }
    fn cached(&mut self, key: &Key) -> Option<Arc<Prepared>> {
        let n = self.cache.iter().position(|(k, _)| k == key)?;
        let entry = self.cache.remove(n)?;
        let value = entry.1.clone();
        self.cache.push_back(entry);
        Some(value)
    }
    /// Eviction rank, lowest kept longest: the selected file, then the prefetched neighbours in
    /// the order they were requested, then everything else.
    fn rank(&self, key: &Key) -> usize {
        if self.target.as_ref().is_some_and(|j| &j.key == key) {
            0
        } else {
            self.speculative_keys.iter().position(|k| k == key).map_or(usize::MAX, |i| i + 1)
        }
    }
    /// Whether an image of `bytes` for `key` fits beside the cached entries that outrank it.
    fn has_room(&self, key: &Key, bytes: usize) -> bool {
        let rank = self.rank(key);
        let kept: usize =
            self.cache.iter().filter(|(k, _)| self.rank(k) < rank).map(|(_, v)| v.bytes()).sum();
        kept + bytes <= self.budget
    }
    fn insert(&mut self, key: Key, value: Arc<Prepared>) {
        self.cache.retain(|(k, _)| k != &key);
        self.cache.push_back((key, value));
        while self.cache.len() > 1
            && (self.cache.len() > MAX_ENTRIES
                || self.cache.iter().map(|(_, v)| v.bytes()).sum::<usize>() > self.budget)
        {
            // The highest rank goes first; among equals the least recently used.
            let victim = (0..self.cache.len())
                .max_by_key(|&i| (self.rank(&self.cache[i].0), std::cmp::Reverse(i)))
                .expect("the cache is not empty");
            self.cache.remove(victim);
        }
    }
}
pub struct Loader {
    shared: Arc<(Mutex<State>, Condvar)>,
    pub ready: mpsc::Receiver<Ready>,
    ctx: egui::Context,
    limit: u32,
}
impl Loader {
    pub fn new(ctx: egui::Context, preload: Option<Preload>) -> Self {
        let budget = cache_budget(crate::platform::total_memory());
        let shared = Arc::new((Mutex::new(State { preload, budget, ..State::default() }), Condvar::new()));
        let (tx, ready) = mpsc::channel();
        for foreground in [true, false] {
            let shared = shared.clone();
            let tx = tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || loop {
                let (job, preload) = {
                    let (mut state, cv) = (shared.0.lock().unwrap(), &shared.1);
                    loop {
                        if state.stopped {
                            return;
                        }
                        let next =
                            if foreground { state.foreground.take() } else { state.prefetch.pop_front() };
                        if let Some(job) = next {
                            if let Some(value) = state.cached(&job.key) {
                                if let Some(target) = &state.target {
                                    if target.key == job.key {
                                        let _ = tx.send(Ready {
                                            id: target.id,
                                            path: job.key.path.clone(),
                                            result: Ok(value),
                                        });
                                        ctx.request_repaint();
                                    }
                                }
                                continue;
                            }
                            let preload = if foreground { state.preload.take() } else { None };
                            break (job, preload);
                        }
                        state = cv.wait(state).unwrap();
                    }
                };
                // A neighbour that cannot stay cached beside the images that outrank it would be
                // decoded only to be evicted.
                if !foreground {
                    if let Some(bytes) = estimated_bytes(&job.key.path, job.key.limit) {
                        if !shared.0.lock().unwrap().has_room(&job.key, bytes) {
                            continue;
                        }
                    }
                }
                let decoded = preload
                    .and_then(|preload| preload.take(&job.key.path))
                    .unwrap_or_else(|| backend::load(&job.key.path));
                if !shared.0.lock().unwrap().needs(&job.key, foreground) {
                    continue;
                }
                let result = match decoded {
                    Ok(im) => {
                        let Some(mut prepared) = Prepared::prepare_if(im, job.key.limit, || {
                            shared.0.lock().unwrap().needs(&job.key, foreground)
                        }) else {
                            continue;
                        };
                        prepared.file_bytes = Some(job.key.len);
                        prepared.created = crate::comic::metadata(&job.key.path)
                            .or_else(|| std::fs::metadata(&job.key.path).ok())
                            .and_then(|m| m.created().ok());
                        Ok(Arc::new(prepared))
                    }
                    Err(error) => Err(error),
                };
                let mut state = shared.0.lock().unwrap();
                // Refresh/rename/delete invalidate even an in-flight decode.
                if !state.needs(&job.key, foreground) {
                    continue;
                }
                if let Ok(im) = &result {
                    state.insert(job.key.clone(), im.clone());
                }
                if let Some(target) = &state.target {
                    if target.key == job.key {
                        let _ = tx.send(Ready { id: target.id, path: job.key.path, result });
                        ctx.request_repaint();
                    }
                }
            });
        }
        let limit = ctx.input(|i| i.max_texture_side) as u32;
        Self { shared, ready, ctx, limit }
    }
    pub fn request(&mut self, path: PathBuf) -> (u64, Option<Arc<Prepared>>) {
        let mut state = self.shared.0.lock().unwrap();
        state.next_id += 1;
        let id = state.next_id;
        let key = Key::new(path, state.revision, self.limit);
        let job = Job { id, key: key.clone() };
        state.target = Some(job.clone());
        state.prefetch.clear();
        state.speculative_keys.clear();
        let cached = state.cached(&key);
        state.foreground = if cached.is_none() { Some(job) } else { None };
        self.shared.1.notify_all();
        (id, cached)
    }
    pub fn prefetch(&mut self, paths: Vec<PathBuf>) {
        let mut state = self.shared.0.lock().unwrap();
        state.prefetch.clear();
        state.speculative_keys.clear();
        for path in paths {
            let key = Key::new(path, state.revision, self.limit);
            // In a two-file folder the next and the previous file are the same.
            if state.cache.iter().any(|(k, _)| k == &key)
                || state.target.as_ref().map(|j| j.key == key).unwrap_or(false)
                || state.speculative_keys.contains(&key)
            {
                continue;
            }
            state.speculative_keys.push(key.clone());
            state.prefetch.push_back(Job { id: 0, key });
        }
        self.shared.1.notify_all();
    }
    pub fn invalidate(&mut self) {
        let mut state = self.shared.0.lock().unwrap();
        state.revision += 1;
        state.cache.clear();
        state.prefetch.clear();
        state.foreground = None;
        state.target = None;
    }
    pub fn cancel(&mut self) {
        let mut state = self.shared.0.lock().unwrap();
        state.target = None;
        state.foreground = None;
        state.prefetch.clear();
    }
    pub fn context(&self) -> egui::Context {
        self.ctx.clone()
    }
    pub fn prepare(&self, loaded: Loaded) -> Arc<Prepared> {
        Arc::new(Prepared::new(loaded, self.limit))
    }
}
impl Drop for Loader {
    fn drop(&mut self) {
        self.shared.0.lock().unwrap().stopped = true;
        self.shared.1.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    fn image() -> Arc<Prepared> {
        Arc::new(Prepared::new(
            Loaded {
                pixels: Arc::new(image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255]))),
                jpeg: None,
            },
            4096,
        ))
    }
    #[test]
    fn obsolete_jobs_skip_preparation() {
        let a = Key::new(Path::new("a.png").into(), 0, 4096);
        let b = Key::new(Path::new("b.png").into(), 0, 4096);
        let mut state = State { target: Some(Job { id: 2, key: b.clone() }), ..Default::default() };
        assert!(!state.needs(&a, true));
        assert!(state.needs(&b, true));
        state.speculative_keys.push(a.clone());
        assert!(state.needs(&a, false));
        state.speculative_keys.clear();
        assert!(!state.needs(&a, false));
        let loaded = image().loaded.clone();
        assert!(Prepared::prepare_if(loaded, 4096, || false).is_none());
    }
    #[test]
    fn cache_shares_pixels_and_checks_file_version() {
        let mut state = State::default();
        let key = Key::new(Path::new("a.jpg").into(), 0, 4096);
        let value = image();
        state.insert(key.clone(), value.clone());
        assert!(Arc::ptr_eq(&state.cached(&key).unwrap(), &value));
        let mut changed = key.clone();
        changed.len += 1;
        assert!(state.cached(&changed).is_none());
        let mut refreshed = key;
        refreshed.revision += 1;
        assert!(state.cached(&refreshed).is_none());
    }
    #[test]
    fn latest_request_wins_and_refresh_invalidates_cache() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.png");
        let b = dir.path().join("b.png");
        image::RgbaImage::from_pixel(20, 10, image::Rgba([255, 0, 0, 255])).save(&a).unwrap();
        image::RgbaImage::from_pixel(10, 20, image::Rgba([0, 0, 255, 255])).save(&b).unwrap();
        let mut loader = Loader::new(egui::Context::default(), None);
        let (_, first) = loader.request(a);
        assert!(first.is_none());
        let (latest, cached) = loader.request(b.clone());
        assert!(cached.is_none());
        let result = loop {
            let ready = loader.ready.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            if ready.id == latest {
                break ready;
            }
        };
        assert_eq!(result.path, b);
        let prepared = result.result.unwrap();
        assert_eq!(prepared.loaded.pixels.dimensions(), (10, 20));
        let (_, hit) = loader.request(b.clone());
        assert!(Arc::ptr_eq(&prepared, &hit.unwrap()));
        loader.invalidate();
        assert!(loader.request(b).1.is_none());
    }

    #[test]
    fn preload_serves_only_its_own_file() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.png"), dir.path().join("b.png"));
        image::RgbaImage::from_pixel(3, 2, image::Rgba([1, 2, 3, 255])).save(&a).unwrap();
        assert!(Preload::start(&b).is_none(), "missing file");
        let book = dir.path().join("pages.cbz");
        std::fs::write(&book, b"").unwrap();
        assert!(Preload::start(&book).is_none(), "comic books open through comic::Book");
        let decoded = Preload::start(&a).unwrap().take(&a).unwrap().unwrap();
        assert_eq!(decoded.pixels.dimensions(), (3, 2));
        assert!(Preload::start(&a).unwrap().take(&b).is_none());
    }

    fn sized(pixels: u32) -> Arc<Prepared> {
        let image = image::RgbaImage::new(pixels, 1);
        Arc::new(Prepared::new(Loaded { pixels: Arc::new(image), jpeg: None }, 4096))
    }

    #[test]
    fn budget_follows_installed_memory() {
        assert_eq!(cache_budget(None), 256 << 20);
        assert_eq!(cache_budget(Some(1 << 30)), 256 << 20);
        assert_eq!(cache_budget(Some(8 << 30)), 1 << 30);
        assert_eq!(cache_budget(Some(64 << 30)), 2 << 30);
    }

    #[test]
    fn eviction_keeps_the_selected_file_and_the_nearest_neighbours() {
        let key = |name: &str| Key::new(Path::new(name).into(), 0, 4096);
        let (current, next, previous, after_next) = (key("2.png"), key("3.png"), key("1.png"), key("4.png"));
        // Each entry takes 800 bytes (pixels plus display copy); room for three.
        let mut state = State {
            target: Some(Job { id: 1, key: current.clone() }),
            speculative_keys: vec![next.clone(), previous.clone(), after_next.clone()],
            budget: 2400,
            ..Default::default()
        };
        state.insert(current.clone(), sized(100));
        for neighbour in [&next, &previous] {
            state.insert(neighbour.clone(), sized(100));
        }
        assert!(!state.has_room(&after_next, 800), "would push out a nearer neighbour");
        state.insert(after_next.clone(), sized(100));
        assert!(state.has_room(&next, 800));
        let kept: Vec<_> = state.cache.iter().map(|(k, _)| k.path.clone()).collect();
        assert_eq!(kept, [current.path, next.path, previous.path]);
    }

    #[test]
    fn images_no_longer_wanted_are_evicted_before_neighbours() {
        let key = |name: &str| Key::new(Path::new(name).into(), 0, 4096);
        let (old, current, next) = (key("old.png"), key("a.png"), key("b.png"));
        let mut state = State { budget: 1600, ..Default::default() };
        state.insert(old.clone(), sized(100));
        state.target = Some(Job { id: 1, key: current.clone() });
        state.speculative_keys = vec![next.clone()];
        state.insert(current.clone(), sized(100));
        state.insert(next.clone(), sized(100));
        let kept: Vec<_> = state.cache.iter().map(|(k, _)| k.path.clone()).collect();
        assert_eq!(kept, [current.path, next.path]);
    }

    #[test]
    fn header_estimate_counts_pixels_and_display_copy() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("wide.png");
        image::RgbaImage::new(300, 20).save(&file).unwrap();
        assert_eq!(estimated_bytes(&file, 4096), Some(2 * 300 * 20 * 4));
        assert_eq!(estimated_bytes(&file, 100), Some((300 * 20 + 100 * 100) * 4));
        assert_eq!(estimated_bytes(&dir.path().join("missing.png"), 4096), None);
    }

    #[test]
    fn a_neighbour_is_queued_once() {
        let mut loader = Loader::new(egui::Context::default(), None);
        loader.cancel();
        loader.prefetch(vec!["b.png".into(), "b.png".into(), "c.png".into()]);
        let state = loader.shared.0.lock().unwrap();
        let queued: Vec<_> = state.speculative_keys.iter().map(|k| k.path.clone()).collect();
        assert_eq!(queued, [PathBuf::from("b.png"), PathBuf::from("c.png")]);
    }
}
