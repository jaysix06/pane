//! Folder sizes for the folder on screen, worked out on background threads
//! and published as `shared("sizes")`:
//!
//! `{ folder, done, total, items = { [name] = { count, size, share } } }`
//!
//! Two workers: one counts each subfolder's items ("9 items", quick), the
//! other adds up each one's size, all the way down (slow on big trees).
//! `share` is the folder's part of everything here, 0 to 1, once every size
//! is known (-1 before).
//!
//! They stay true as things change: the folder on screen is watched with
//! everything below it (app.rs), and a change inside a subfolder counts it
//! again and measures it again ([`Sizes::changed`]), as does one of Pane's
//! own operations ([`Sizes::invalidate`]). Measured sizes are kept a couple
//! of minutes, so going back and forth doesn't walk the same trees again,
//! but a change heard anywhere below one drops it. A subfolder that keeps
//! changing (AppData) is measured again at most every few times as long as
//! measuring it took.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures_util::StreamExt;
use zgx_script::{ScriptHost, Shared, Value};

/// How long a measured size is trusted when nothing says it changed.
const KEEP: Duration = Duration::from_secs(120);
/// How often the count worker sends what it has found.
const BATCH: Duration = Duration::from_millis(150);
/// The least time between two measures of the same subfolder, and how many
/// times as long as the last measure took it waits at least.
const REMEASURE_MIN: Duration = Duration::from_secs(2);
const REMEASURE_FACTOR: u32 = 4;
/// Publishing at most this often while results stream in.
const PUBLISH_EVERY: Duration = Duration::from_millis(100);

/// A size worked out before: when, how long it took, and whether a change
/// below it has made it untrustworthy since.
#[derive(Clone, Copy)]
struct Measured {
    bytes: u64,
    at: Instant,
    took: Duration,
    stale: bool,
}

impl Measured {
    fn usable(&self) -> bool {
        !self.stale && self.at.elapsed() < KEEP
    }

    /// The earliest it should be measured again.
    fn next_allowed(&self) -> Instant {
        let end = self.at;
        end + REMEASURE_MIN.max(self.took * REMEASURE_FACTOR)
    }
}

type Cache = Arc<Mutex<HashMap<PathBuf, Measured>>>;

/// Work for one worker: the folder, what to do in it, and since when.
/// `generation` names the folder: results of an older one are dropped.
struct Queue {
    generation: u64,
    folder: Option<PathBuf>,
    /// Names to do, each with when it may be done.
    pending: BTreeMap<String, Instant>,
    /// Set to stop a long walk of a folder that's no longer on screen.
    cancel: Arc<AtomicBool>,
}

impl Default for Queue {
    fn default() -> Self {
        Queue { generation: 0, folder: None, pending: BTreeMap::new(), cancel: Arc::new(AtomicBool::new(false)) }
    }
}

type Slot = Arc<(Mutex<Queue>, Condvar)>;

enum Found {
    Count(String, usize),
    Size(String, u64),
}

struct Batch {
    generation: u64,
    found: Vec<Found>,
}

#[derive(Default)]
struct Item {
    count: Option<usize>,
    bytes: Option<u64>,
}

/// The UI side: what's known about the folder being measured.
#[derive(Default)]
struct Local {
    generation: u64,
    folder: Option<PathBuf>,
    /// Names in listing order, and what's known of each.
    order: Vec<String>,
    items: HashMap<String, Item>,
    /// The files directly in the folder, added to the total.
    file_bytes: u64,
}

impl Local {
    /// Every subfolder's size is known.
    fn done(&self) -> bool {
        self.folder.is_some() && self.items.values().all(|i| i.bytes.is_some())
    }
}

pub struct Sizes {
    counts: Slot,
    sizes: Slot,
    cache: Cache,
    local: Rc<RefCell<Local>>,
    out: Shared,
    /// Says a folder's sizes changed, and whether every one is known now
    /// (a Size sort puts the folders in order then), for app.rs to take.
    done_rx: RefCell<Option<UnboundedReceiver<(PathBuf, bool)>>>,
}

impl Sizes {
    /// `name`: the shared value it publishes, one for each side of a split.
    pub fn start(host: &ScriptHost, name: &str) -> (Sizes, impl Future<Output = ()> + use<>) {
        let counts: Slot = Arc::default();
        let sizes: Slot = Arc::default();
        let cache: Cache = Arc::default();
        let (tx, rx) = unbounded::<Batch>();
        {
            let (slot, tx) = (counts.clone(), tx.clone());
            std::thread::Builder::new()
                .name("pane-counts".into())
                .spawn(move || count_worker(&slot, &tx))
                .expect("item count thread");
        }
        {
            let (slot, cache) = (sizes.clone(), cache.clone());
            std::thread::Builder::new()
                .name("pane-sizes".into())
                .spawn(move || size_worker(&slot, &cache, &tx))
                .expect("folder size thread");
        }
        let (done_tx, done_rx) = unbounded::<(PathBuf, bool)>();
        let sizes = Sizes {
            counts,
            sizes,
            cache,
            local: Rc::default(),
            out: host.shared(name, Value::Nil),
            done_rx: RefCell::new(Some(done_rx)),
        };
        let publish = publish(sizes.out.clone(), sizes.local.clone(), rx, done_tx);
        (sizes, publish)
    }

    /// Measures `names` (subfolders of `folder`). `file_bytes` is the files
    /// beside them. The same folder with the same subfolders (in any order)
    /// carries on where it is: files that change all the time (a home
    /// folder's) must not restart a long walk. `fresh` (the person asked to
    /// refresh) counts and measures every subfolder again.
    pub fn measure(&self, folder: &Path, names: Vec<String>, file_bytes: u64, fresh: bool) {
        let same = {
            let mut local = self.local.borrow_mut();
            let same = local.folder.as_deref() == Some(folder)
                && local.order.len() == names.len()
                && names.iter().all(|n| local.items.contains_key(n));
            if same {
                // A new sort order: same subfolders, shown differently.
                local.order = names.clone();
                local.file_bytes = file_bytes;
            }
            same
        };
        if same {
            if fresh {
                self.forget_below(folder, &names);
                self.enqueue(&names, true, true);
            }
            publish_now(&self.out, &self.local.borrow());
            return;
        }
        if fresh {
            self.forget_below(folder, &names);
        }
        let generation = {
            let mut local = self.local.borrow_mut();
            local.generation += 1;
            local.folder = Some(folder.to_path_buf());
            local.items = names.iter().map(|n| (n.clone(), Item::default())).collect();
            local.order = names.clone();
            local.file_bytes = file_bytes;
            local.generation
        };
        // Sizes measured before (and not changed since) show at once.
        {
            let cache = self.cache.lock().expect("size cache");
            let mut local = self.local.borrow_mut();
            for name in &names {
                if let Some(m) = cache.get(&folder.join(name)).filter(|m| m.usable())
                    && let Some(item) = local.items.get_mut(name)
                {
                    item.bytes = Some(m.bytes);
                }
            }
        }
        publish_now(&self.out, &self.local.borrow());
        let now = Instant::now();
        for slot in [&self.counts, &self.sizes] {
            let (lock, wake) = &**slot;
            let mut q = lock.lock().expect("size queue");
            q.cancel.store(true, Ordering::Relaxed);
            *q = Queue {
                generation,
                folder: Some(folder.to_path_buf()),
                pending: names.iter().map(|n| (n.clone(), now)).collect(),
                cancel: Arc::new(AtomicBool::new(false)),
            };
            wake.notify_one();
        }
    }

    /// Something changed inside subfolders of `folder` (the watcher heard
    /// it): `counts` may hold a different number of items, `sizes` may be
    /// bigger or smaller. `all`: too much changed to say, so all of them.
    pub fn changed(&self, folder: &Path, counts: &BTreeSet<String>, sizes: &BTreeSet<String>, all: bool) {
        // Whatever was measured at or above the folder holds these changes.
        self.mark_stale(|p| folder.starts_with(p));
        let (counts, sizes): (Vec<String>, Vec<String>) = {
            let local = self.local.borrow();
            if local.folder.as_deref() != Some(folder) {
                return;
            }
            if all {
                (local.order.clone(), local.order.clone())
            } else {
                let known = |set: &BTreeSet<String>| {
                    set.iter().filter(|n| local.items.contains_key(*n)).cloned().collect::<Vec<_>>()
                };
                (known(counts), known(sizes))
            }
        };
        for name in &sizes {
            let below = folder.join(name);
            self.mark_stale(|p| p.starts_with(&below));
        }
        self.enqueue(&counts, true, false);
        self.enqueue(&sizes, false, true);
    }

    /// One of Pane's own operations changed `paths` (copied there, moved
    /// from or to there, deleted, renamed): sizes holding them are measured
    /// again, and a subfolder of the folder on screen that holds one is
    /// counted again too.
    pub fn invalidate(&self, paths: &[PathBuf]) {
        if paths.is_empty() {
            return;
        }
        self.mark_stale(|p| paths.iter().any(|changed| changed.starts_with(p)));
        let names: Vec<String> = {
            let local = self.local.borrow();
            let Some(folder) = local.folder.as_deref() else { return };
            local
                .order
                .iter()
                .filter(|n| {
                    let sub = folder.join(n);
                    paths.iter().any(|p| p.starts_with(&sub))
                })
                .cloned()
                .collect()
        };
        self.enqueue(&names, true, true);
    }

    /// Takes the stream of folders whose sizes changed (once): with true
    /// when that made every one known.
    pub fn take_done(&self) -> Option<UnboundedReceiver<(PathBuf, bool)>> {
        self.done_rx.borrow_mut().take()
    }

    /// Every subfolder's size in bytes, once all of `folder`'s are known.
    pub fn known(&self, folder: &Path) -> Option<HashMap<String, u64>> {
        let l = self.local.borrow();
        if !l.done() || l.folder.as_deref() != Some(folder) {
            return None;
        }
        Some(l.items.iter().filter_map(|(n, i)| Some((n.clone(), i.bytes?))).collect())
    }

    /// What's known of subfolder `name`'s size (the selection's total).
    pub fn bytes_of(&self, folder: &Path, name: &str) -> Option<u64> {
        let l = self.local.borrow();
        if l.folder.as_deref() != Some(folder) {
            return None;
        }
        l.items.get(name)?.bytes
    }

    /// Stops measuring and shows no sizes (a place that isn't a folder, or
    /// sizes turned off).
    pub fn clear(&self) {
        for slot in [&self.counts, &self.sizes] {
            let (lock, _) = &**slot;
            let mut q = lock.lock().expect("size queue");
            q.cancel.store(true, Ordering::Relaxed);
            q.folder = None;
            q.pending.clear();
        }
        let mut local = self.local.borrow_mut();
        local.generation += 1;
        local.folder = None;
        local.order.clear();
        local.items.clear();
        self.out.set(Value::Nil);
    }

    /// Sizes measured at the paths `under` says, no longer trusted (kept for
    /// their timing, so a subfolder that changes all the time isn't walked
    /// over and over).
    fn mark_stale(&self, under: impl Fn(&Path) -> bool) {
        let mut cache = self.cache.lock().expect("size cache");
        for (path, m) in cache.iter_mut() {
            if under(path) {
                m.stale = true;
            }
        }
    }

    /// Forgets what was measured below `folder` (`names`): a refresh.
    fn forget_below(&self, folder: &Path, names: &[String]) {
        let mut cache = self.cache.lock().expect("size cache");
        let subs: Vec<PathBuf> = names.iter().map(|n| folder.join(n)).collect();
        cache.retain(|p, _| !subs.iter().any(|s| p.starts_with(s)) && !folder.starts_with(p));
    }

    /// Asks the workers to count (`count`) and measure (`size`) `names` of
    /// the folder they're working on, as soon as each may be.
    fn enqueue(&self, names: &[String], count: bool, size: bool) {
        if names.is_empty() {
            return;
        }
        let now = Instant::now();
        let folder = self.local.borrow().folder.clone();
        let Some(folder) = folder else { return };
        if count {
            let (lock, wake) = &*self.counts;
            let mut q = lock.lock().expect("size queue");
            if q.folder.as_deref() == Some(folder.as_path()) {
                for n in names {
                    q.pending.insert(n.clone(), now);
                }
                wake.notify_one();
            }
        }
        if size {
            let earliest: Vec<(String, Instant)> = {
                let cache = self.cache.lock().expect("size cache");
                names
                    .iter()
                    .map(|n| {
                        let at = cache.get(&folder.join(n)).map_or(now, |m| m.next_allowed().max(now));
                        (n.clone(), at)
                    })
                    .collect()
            };
            let (lock, wake) = &*self.sizes;
            let mut q = lock.lock().expect("size queue");
            if q.folder.as_deref() == Some(folder.as_path()) {
                for (n, at) in earliest {
                    // Already waiting: keep the earlier time.
                    let slot = q.pending.entry(n).or_insert(at);
                    if at < *slot {
                        *slot = at;
                    }
                }
                wake.notify_one();
            }
        }
    }
}

/// Takes the next name that may be done now, waiting for one. Returns the
/// folder's generation and path, the name, and the walk's cancel flag.
fn next_job(slot: &(Mutex<Queue>, Condvar)) -> (u64, PathBuf, String, Arc<AtomicBool>) {
    let (lock, wake) = slot;
    let mut q = lock.lock().expect("size queue");
    loop {
        if let Some(folder) = q.folder.clone() {
            let now = Instant::now();
            // The name that may go first (soonest allowed).
            let soonest = q.pending.iter().min_by_key(|(_, at)| **at).map(|(n, at)| (n.clone(), *at));
            match soonest {
                Some((name, at)) if at <= now => {
                    q.pending.remove(&name);
                    return (q.generation, folder, name, q.cancel.clone());
                }
                Some((_, at)) => {
                    q = wake.wait_timeout(q, at - now).expect("size queue").0;
                    continue;
                }
                None => {}
            }
        }
        q = wake.wait(q).expect("size queue");
    }
}

fn count_worker(slot: &(Mutex<Queue>, Condvar), tx: &UnboundedSender<Batch>) {
    pane_fs::background_priority();
    let mut found: Vec<Found> = Vec::new();
    let mut generation = 0;
    let mut sent = Instant::now();
    loop {
        // Send what's gathered before waiting for more.
        let idle = slot.0.lock().expect("size queue").pending.is_empty();
        if idle && !found.is_empty() {
            let _ = tx.unbounded_send(Batch { generation, found: std::mem::take(&mut found) });
        }
        let (gen_now, folder, name, cancel) = next_job(slot);
        if gen_now != generation && !found.is_empty() {
            let _ = tx.unbounded_send(Batch { generation, found: std::mem::take(&mut found) });
        }
        generation = gen_now;
        if cancel.load(Ordering::Relaxed) {
            continue;
        }
        if let Some(n) = pane_fs::item_count(&folder.join(&name)) {
            found.push(Found::Count(name, n));
        }
        if sent.elapsed() >= BATCH {
            let _ = tx.unbounded_send(Batch { generation, found: std::mem::take(&mut found) });
            sent = Instant::now();
        }
    }
}

fn size_worker(slot: &(Mutex<Queue>, Condvar), cache: &Cache, tx: &UnboundedSender<Batch>) {
    pane_fs::background_priority();
    let mut walked = 0usize;
    let mut started_at: Option<(PathBuf, Instant)> = None;
    loop {
        let (generation, folder, name, cancel) = next_job(slot);
        if cancel.load(Ordering::Relaxed) {
            continue;
        }
        if started_at.as_ref().is_none_or(|(f, _)| *f != folder) {
            started_at = Some((folder.clone(), Instant::now()));
            walked = 0;
        }
        let path = folder.join(&name);
        let known = cache.lock().expect("size cache").get(&path).filter(|m| m.usable()).map(|m| m.bytes);
        let bytes = match known {
            Some(b) => Some(b),
            None => {
                let began = Instant::now();
                pane_fs::folder_size(&path, &cancel).map(|s| {
                    let m = Measured { bytes: s.bytes, at: Instant::now(), took: began.elapsed(), stale: false };
                    cache.lock().expect("size cache").insert(path.clone(), m);
                    walked += 1;
                    s.bytes
                })
            }
        };
        if let Some(bytes) = bytes {
            let _ = tx.unbounded_send(Batch { generation, found: vec![Found::Size(name, bytes)] });
        }
        let idle = slot.0.lock().expect("size queue").pending.is_empty();
        if idle && walked > 0 {
            if let Some((f, at)) = &started_at {
                eprintln!("[pane] sizes of {walked} folders in {}: {:.1} s", f.display(), at.elapsed().as_secs_f64());
            }
            walked = 0;
            started_at = None;
        }
    }
}

async fn publish(
    out: Shared,
    local: Rc<RefCell<Local>>,
    mut rx: UnboundedReceiver<Batch>,
    done_tx: UnboundedSender<(PathBuf, bool)>,
) {
    while let Some(first) = rx.next().await {
        let mut batches = vec![first];
        while let Ok(more) = rx.try_recv() {
            batches.push(more);
        }
        {
            let mut l = local.borrow_mut();
            let was_done = l.done();
            let mut changed = false;
            for batch in batches {
                if batch.generation != l.generation {
                    continue;
                }
                for f in batch.found {
                    let (name, set): (String, Box<dyn FnOnce(&mut Item) -> bool>) = match f {
                        Found::Count(name, n) => (name, Box::new(move |i: &mut Item| i.count.replace(n) != Some(n))),
                        Found::Size(name, b) => (name, Box::new(move |i: &mut Item| i.bytes.replace(b) != Some(b))),
                    };
                    if let Some(item) = l.items.get_mut(&name) {
                        changed |= set(item);
                    }
                }
            }
            if changed {
                publish_now(&out, &l);
                if let Some(folder) = &l.folder {
                    let _ = done_tx.unbounded_send((folder.clone(), l.done() && !was_done));
                }
            }
        }
        // Results stream in fast during a walk: let a few gather.
        zgx::timer::sleep(PUBLISH_EVERY).await;
    }
}

fn items_text(n: usize) -> String {
    match n {
        0 => "Empty".into(),
        1 => "1 item".into(),
        _ => format!("{n} items"),
    }
}

fn publish_now(out: &Shared, l: &Local) {
    let Some(folder) = &l.folder else {
        out.set(Value::Nil);
        return;
    };
    let done = l.done();
    let folder_bytes: u64 = l.items.values().filter_map(|i| i.bytes).sum();
    let total: u64 = l.file_bytes + folder_bytes;
    let items: Vec<(Rc<str>, Value)> = l
        .order
        .iter()
        .filter_map(|name| {
            let item = l.items.get(name)?;
            let share = match item.bytes {
                Some(b) if done && total > 0 => b as f64 / total as f64,
                _ => -1.0,
            };
            Some((
                Rc::from(name.as_str()),
                Value::record([
                    ("count", Value::from(item.count.map(items_text).unwrap_or_default().as_str())),
                    ("size", Value::from(item.bytes.map(pane_fs::format_size).unwrap_or_default().as_str())),
                    ("share", Value::from(share)),
                ]),
            ))
        })
        .collect();
    out.set(Value::record([
        ("folder", Value::from(folder.display().to_string().as_str())),
        ("done", Value::from(done)),
        ("total", Value::from(if done { pane_fs::format_size(total) } else { String::new() }.as_str())),
        ("folders_total", Value::from(if done { pane_fs::format_size(folder_bytes) } else { String::new() }.as_str())),
        ("items", Value::record(items)),
    ]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_folder_waits_longer_before_measuring_again() {
        let quick = Measured { bytes: 1, at: Instant::now(), took: Duration::from_millis(10), stale: true };
        assert_eq!(quick.next_allowed() - quick.at, REMEASURE_MIN);
        let slow = Measured { took: Duration::from_secs(5), ..quick };
        assert_eq!(slow.next_allowed() - slow.at, Duration::from_secs(20));
        assert!(!quick.usable(), "a stale size isn't shown");
        assert!(Measured { stale: false, ..quick }.usable());
    }

    #[test]
    fn next_job_takes_what_may_go_now_first() {
        let slot: Slot = Arc::default();
        {
            let mut q = slot.0.lock().unwrap();
            q.generation = 7;
            q.folder = Some(PathBuf::from(r"C:\x"));
            q.pending.insert("later".into(), Instant::now() + Duration::from_millis(80));
            q.pending.insert("now".into(), Instant::now());
        }
        let (generation, folder, name, _) = next_job(&slot);
        assert_eq!((generation, folder, name.as_str()), (7, PathBuf::from(r"C:\x"), "now"));
        let began = Instant::now();
        let (_, _, name, _) = next_job(&slot);
        assert_eq!(name, "later");
        assert!(began.elapsed() >= Duration::from_millis(50), "waited until it was allowed");
    }
}
