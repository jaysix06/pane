//! The Recycle Bin, read ahead: a moment after Pane starts, its items are
//! read in the background and kept, and a watcher on each drive's bin
//! folder reads them again when anything is deleted, restored or emptied
//! (by Pane or any other app). Opening the bin then shows it at once, and
//! the sidebar's "12 items · 340 MB" comes from the same read rather than
//! the shell's own count (SHQueryRecycleBin), which is slow.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_channel::mpsc::{UnboundedSender, unbounded};
use futures_util::StreamExt;
use pane_shell::recycle::Recycled;

use crate::app::{self, AppRef};
use crate::nav::Location;

#[derive(Default)]
pub struct Bin {
    /// What's in it, as last read (None until the first read is done).
    items: Option<Arc<Vec<Recycled>>>,
    /// The bin folders watched, one per drive that has one.
    folders: Vec<PathBuf>,
    watchers: Vec<pane_fs::Watcher>,
    reading: bool,
    /// A change came while reading: read again once done.
    again: bool,
    changed_tx: Option<UnboundedSender<()>>,
}

impl Bin {
    pub fn items(&self) -> Option<Arc<Vec<Recycled>>> {
        self.items.clone()
    }

    /// How many items, and their bytes; None until read.
    pub fn totals(&self) -> Option<(u64, u64)> {
        self.items.as_deref().map(|items| pane_shell::recycle::totals(items))
    }
}

/// Reads the bin again in the background, then shows what changed: the
/// sidebar's count, and the bin's rows if it's on screen.
pub fn read(app: &AppRef) {
    {
        let mut a = app.borrow_mut();
        if a.bin.reading {
            a.bin.again = true;
            return;
        }
        a.bin.reading = true;
    }
    let (tx, rx) = futures_channel::oneshot::channel();
    let spawned = std::thread::Builder::new().name("pane-bin".into()).spawn(move || {
        let started = Instant::now();
        let folders = pane_shell::recycle::bin_folders();
        let items = pane_shell::recycle::list_in(&folders);
        let _ = tx.send((folders, items, started.elapsed()));
    });
    if spawned.is_err() {
        app.borrow_mut().bin.reading = false;
        return;
    }
    let app = app.clone();
    let tasks = app.borrow().tasks.clone();
    tasks.spawn(async move {
        let Ok((folders, items, took)) = rx.await else {
            app.borrow_mut().bin.reading = false;
            return;
        };
        eprintln!("[pane] Recycle Bin: {} items · read in {:.1} ms", items.len(), took.as_secs_f64() * 1e3);
        let (again, on_screen) = {
            let mut a = app.borrow_mut();
            a.bin.items = Some(Arc::new(items));
            a.bin.reading = false;
            if a.bin.folders != folders {
                watch(&mut a.bin, folders);
            }
            (std::mem::take(&mut a.bin.again), a.tab().history.current == Location::RecycleBin)
        };
        app::refresh_places(&app);
        if on_screen {
            app::reload(&app);
        }
        if again {
            read(&app);
        }
    });
}

/// Watches `folders` (each drive's bin) in place of those watched before.
fn watch(bin: &mut Bin, folders: Vec<PathBuf>) {
    bin.watchers.clear();
    if let Some(tx) = &bin.changed_tx {
        for folder in &folders {
            let tx = tx.clone();
            // The bin folder itself: an item deleted, restored or purged is
            // a `$R`/`$I` pair appearing or going there.
            if let Ok(w) = pane_fs::watch_tree(folder, false, move |_| {
                let _ = tx.unbounded_send(());
            }) {
                bin.watchers.push(w);
            }
        }
    }
    bin.folders = folders;
}

/// Reads the bin a moment after startup (so the first window and folder
/// come first), then again whenever its folders change, at most every 300 ms.
pub async fn bin_loop(app: AppRef) {
    let (tx, mut rx) = unbounded::<()>();
    app.borrow_mut().bin.changed_tx = Some(tx);
    zgx::timer::sleep(Duration::from_millis(1500)).await;
    read(&app);
    while rx.next().await.is_some() {
        zgx::timer::sleep(Duration::from_millis(300)).await;
        while rx.try_recv().is_ok() {}
        read(&app);
    }
}
