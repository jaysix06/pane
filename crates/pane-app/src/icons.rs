//! File icons: extracted on a background COM thread, published to the UI as
//! host images ("host:<name>"), in greys: the UI dithers them. Each name is
//! extracted once per run.
//!
//! Names are "<size>/<key>": size "s" (32 px, lists) or "l" (96 px, grid);
//! the key says what the icon depends on: "d" (a folder), "e:<ext>" (any file
//! of that type), or "f:<path>" for types whose icon is per file (programs,
//! shortcuts, icon files).

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc;

use futures_channel::mpsc::{UnboundedReceiver, unbounded};
use futures_util::StreamExt;
use zgx_script::ScriptHost;

use pane_fs::Entry;

/// Types whose icon differs per file.
const PER_FILE: &[&str] = &["exe", "lnk", "ico", "cur", "ani", "url", "scr", "msc", "cpl", "appref-ms"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    Small,
    Large,
}

impl Size {
    fn prefix(self) -> &'static str {
        match self {
            Size::Small => "s",
            Size::Large => "l",
        }
    }
    fn pixels(self) -> u32 {
        match self {
            Size::Small => 32,
            Size::Large => 96,
        }
    }
}

/// The icon key for an entry (see the module docs).
pub fn key_for(entry: &Entry, folder: &Path) -> String {
    if entry.is_dir {
        return "d".into();
    }
    let ext = entry.extension();
    if PER_FILE.contains(&ext.as_str()) {
        format!("f:{}", folder.join(&entry.name).display())
    } else {
        format!("e:{ext}")
    }
}

struct Job {
    name: String,
    path: PathBuf,
    size: Size,
}

struct Done {
    name: String,
    icon: Option<pane_shell::Icon>,
}

/// Owns the worker; cloned handles share it.
#[derive(Clone)]
pub struct Icons {
    jobs: mpsc::Sender<Job>,
    requested: Rc<RefCell<HashSet<String>>>,
}

impl Icons {
    /// Starts the worker. Spawn the returned future on the window's tasks:
    /// it publishes icons to `host` as they arrive.
    pub fn start(host: ScriptHost) -> (Icons, impl Future<Output = ()>) {
        let (jobs, rx) = mpsc::channel::<Job>();
        let (done_tx, done_rx) = unbounded::<Done>();
        std::thread::Builder::new()
            .name("pane-icons".into())
            .spawn(move || {
                pane_shell::init_com();
                while let Ok(job) = rx.recv() {
                    let icon = pane_shell::icon_rgba(&job.path, job.size.pixels());
                    if done_tx.unbounded_send(Done { name: job.name, icon }).is_err() {
                        break;
                    }
                }
            })
            .expect("icon thread");
        let icons = Icons { jobs, requested: Rc::new(RefCell::new(HashSet::new())) };
        (icons, publish(host, done_rx))
    }

    /// Asks for `key`'s icon at `size`, using `path` (a file or folder it
    /// stands for) to get it. Does nothing if already asked.
    pub fn request(&self, key: &str, path: &Path, size: Size) {
        let name = format!("{}/{key}", size.prefix());
        if self.requested.borrow_mut().insert(name.clone()) {
            let _ = self.jobs.send(Job { name, path: path.to_path_buf(), size });
        }
    }

    /// Asks for the icons a folder's entries need, one file per key.
    pub fn request_entries(&self, folder: &Path, entries: &[Entry], keys: &[String], size: Size) {
        let mut seen = HashSet::new();
        for (entry, key) in entries.iter().zip(keys) {
            if seen.insert(key.as_str()) {
                self.request(key, &folder.join(&entry.name), size);
            }
        }
    }
}

async fn publish(host: ScriptHost, mut done: UnboundedReceiver<Done>) {
    while let Some(Done { name, icon }) = done.next().await {
        let Some(mut icon) = icon else { continue };
        to_greys(&mut icon.rgba);
        if let Ok(image) = zgx::image::ImageData::new(icon.width, icon.height, icon.rgba) {
            host.image(&name, Some(Arc::new(image)));
        }
    }
}

/// Makes an icon grey, stretched from nearly black to white: a dark icon
/// would otherwise dither to nothing on Pane's black.
fn to_greys(rgba: &mut [u8]) {
    let light = |p: &[u8]| (p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000;
    let (mut lo, mut hi) = (255, 0);
    for p in rgba.chunks_exact(4).filter(|p| p[3] > 127) {
        lo = lo.min(light(p));
        hi = hi.max(light(p));
    }
    const FLOOR: u32 = 40;
    for p in rgba.chunks_exact_mut(4) {
        // One flat tone has nothing to stretch: it's drawn light.
        let v = match hi.checked_sub(lo) {
            Some(range) if range > 8 => FLOOR + (light(p).clamp(lo, hi) - lo) * (255 - FLOOR) / range,
            _ => 230,
        };
        p[..3].fill(v as u8);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, is_dir: bool) -> Entry {
        Entry { name: name.into(), is_dir, size: 0, modified: 0, hidden: false, system: false }
    }

    #[test]
    fn greys_run_from_nearly_black_to_white() {
        // Two dark colours and a transparent pixel, which doesn't count.
        let mut icon = [10, 0, 0, 255, 0, 60, 0, 255, 255, 255, 255, 0];
        to_greys(&mut icon);
        assert_eq!(&icon[..4], &[40, 40, 40, 255]);
        assert_eq!(&icon[4..8], &[255, 255, 255, 255]);
        assert_eq!(icon[11], 0, "alpha is left alone");
        let mut flat = [20, 20, 20, 255, 22, 22, 22, 255];
        to_greys(&mut flat);
        assert_eq!(flat[0], 230, "one flat tone is drawn light");
    }

    #[test]
    fn keys_group_by_type_except_per_file_types() {
        let folder = Path::new("C:\\x");
        assert_eq!(key_for(&entry("a.TXT", false), folder), "e:txt");
        assert_eq!(key_for(&entry("sub", true), folder), "d");
        assert_eq!(key_for(&entry("app.exe", false), folder), "f:C:\\x\\app.exe");
        assert_eq!(key_for(&entry("README", false), folder), "e:");
    }
}
