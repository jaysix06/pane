//! Folder change notifications: a thread that waits for the folder to change
//! and calls back, until dropped.
//!
//! [`watch`] only says "something changed": the caller lists the folder
//! again (cheap, and never misses a change the way applying single events
//! can). [`watch_tree`] also watches everything below the folder and says
//! which subfolders had changes inside them, so their item counts and sizes
//! can be worked out again without listing the folder itself.

use std::collections::BTreeSet;
use std::io;
use std::path::Path;

/// What changed under a folder watched with [`watch_tree`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// Something directly in the folder: an item added, removed, renamed or
    /// written. The folder's listing is out of date.
    pub direct: bool,
    /// Subfolders (by name) that had an item added, removed or renamed
    /// directly in them: their item count may be different.
    pub counts: BTreeSet<String>,
    /// Subfolders (by name) with any change anywhere inside them: their size
    /// may be different. Holds every name in `counts`.
    pub sizes: BTreeSet<String>,
    /// More changed than Windows could report: assume anything did.
    pub overflow: bool,
}

impl Changes {
    /// Whether nothing changed.
    pub fn is_empty(&self) -> bool {
        !self.direct && !self.overflow && self.sizes.is_empty()
    }

    /// Adds `other`'s changes to these.
    pub fn merge(&mut self, other: Changes) {
        self.direct |= other.direct;
        self.overflow |= other.overflow;
        self.counts.extend(other.counts);
        self.sizes.extend(other.sizes);
    }

    /// One change at `relative` (a path below the folder, `\`-separated),
    /// `added_or_removed` when an item came, went or was renamed (not just
    /// written).
    pub fn note(&mut self, relative: &str, added_or_removed: bool) {
        let relative = relative.trim_matches('\\');
        if relative.is_empty() {
            return;
        }
        match relative.split_once('\\') {
            None => self.direct = true,
            Some((sub, rest)) => {
                if added_or_removed && !rest.contains('\\') {
                    self.counts.insert(sub.to_string());
                }
                self.sizes.insert(sub.to_string());
            }
        }
    }
}

/// Reads a buffer of `FILE_NOTIFY_INFORMATION` records, as
/// `ReadDirectoryChangesW` fills it.
pub fn parse_notifications(buf: &[u8]) -> Changes {
    // FILE_ACTION_ADDED, _REMOVED, _MODIFIED, _RENAMED_OLD_NAME, _RENAMED_NEW_NAME.
    const MODIFIED: u32 = 3;
    let mut out = Changes::default();
    let mut at = 0usize;
    loop {
        let Some(head) = buf.get(at..at + 12) else { break };
        let word = |i: usize| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
        let (next, action, len) = (word(0) as usize, word(4), word(8) as usize);
        let Some(name) = buf.get(at + 12..at + 12 + len) else { break };
        let units: Vec<u16> = name.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        out.note(&String::from_utf16_lossy(&units), action != MODIFIED);
        if next == 0 {
            break;
        }
        at += next;
    }
    out
}

#[cfg(windows)]
pub struct Watcher {
    stop: SendHandle,
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(windows)]
#[derive(Clone, Copy)]
struct SendHandle(windows::Win32::Foundation::HANDLE);
// SAFETY: kernel handles may be used from any thread.
#[cfg(windows)]
unsafe impl Send for SendHandle {}

#[cfg(windows)]
fn to_io(e: windows::core::Error) -> io::Error {
    io::Error::from_raw_os_error(e.code().0 & 0xFFFF)
}

#[cfg(windows)]
pub fn watch(path: &Path, on_change: impl Fn() + Send + 'static) -> io::Result<Watcher> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::WAIT_OBJECT_0;
    use windows::Win32::Storage::FileSystem::{
        FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
        FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FindCloseChangeNotification,
        FindFirstChangeNotificationW, FindNextChangeNotification,
    };
    use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForMultipleObjects};
    use windows::core::PCWSTR;

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let filter = FILE_NOTIFY_CHANGE_FILE_NAME
        | FILE_NOTIFY_CHANGE_DIR_NAME
        | FILE_NOTIFY_CHANGE_ATTRIBUTES
        | FILE_NOTIFY_CHANGE_SIZE
        | FILE_NOTIFY_CHANGE_LAST_WRITE;
    // SAFETY: `wide` is NUL-terminated; both handles are closed by the thread.
    let change = SendHandle(unsafe { FindFirstChangeNotificationW(PCWSTR(wide.as_ptr()), false, filter) }.map_err(to_io)?);
    let stop = match unsafe { CreateEventW(None, true, false, None) } {
        Ok(h) => SendHandle(h),
        Err(e) => {
            // SAFETY: closing the handle made above.
            unsafe { FindCloseChangeNotification(change.0).ok() };
            return Err(to_io(e));
        }
    };
    let thread = std::thread::Builder::new().name("pane-watch".into()).spawn(move || {
        let (change, stop) = (change, stop);
        loop {
            // SAFETY: both handles stay open until this loop ends.
            let woke = unsafe { WaitForMultipleObjects(&[change.0, stop.0], false, INFINITE) };
            if woke != WAIT_OBJECT_0 {
                break; // stop, or an error
            }
            on_change();
            // SAFETY: re-arms the live notification handle.
            if unsafe { FindNextChangeNotification(change.0) }.is_err() {
                break;
            }
        }
        // SAFETY: closed once, here (the stop event is the Watcher's).
        unsafe {
            let _ = FindCloseChangeNotification(change.0);
        }
    })?;
    Ok(Watcher { stop, thread: Some(thread) })
}

/// Watches `path` (and, with `subtree`, everything below it), calling
/// `on_change` with what changed as Windows reports it, until dropped.
/// Notifications come in bursts; the caller gathers them.
#[cfg(windows)]
pub fn watch_tree(path: &Path, subtree: bool, on_change: impl Fn(Changes) + Send + 'static) -> io::Result<Watcher> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY,
        FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
        FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING, ReadDirectoryChangesW,
    };
    use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows::Win32::System::Threading::{CreateEventW, INFINITE, ResetEvent, WaitForMultipleObjects};
    use windows::core::PCWSTR;

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is NUL-terminated; the handle is closed by the thread
    // (or below, if the thread can't start).
    let dir = SendHandle(
        unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                FILE_LIST_DIRECTORY.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                None,
            )
        }
        .map_err(to_io)?,
    );
    let make_event = || unsafe { CreateEventW(None, true, false, None) }.map(SendHandle).map_err(to_io);
    let close = |h: SendHandle| unsafe {
        let _ = CloseHandle(h.0);
    };
    let ready = match make_event() {
        Ok(h) => h,
        Err(e) => {
            close(dir);
            return Err(e);
        }
    };
    let stop = match make_event() {
        Ok(h) => h,
        Err(e) => {
            close(dir);
            close(ready);
            return Err(e);
        }
    };
    let filter = FILE_NOTIFY_CHANGE_FILE_NAME
        | FILE_NOTIFY_CHANGE_DIR_NAME
        | FILE_NOTIFY_CHANGE_ATTRIBUTES
        | FILE_NOTIFY_CHANGE_SIZE
        | FILE_NOTIFY_CHANGE_LAST_WRITE;
    // Windows only gathers changes once the first read is started: the
    // caller waits for that, so nothing done right after is missed.
    let (armed_tx, armed_rx) = std::sync::mpsc::channel::<()>();
    let spawned = std::thread::Builder::new().name("pane-watch-tree".into()).spawn(move || {
        let (dir, ready, stop) = (dir, ready, stop);
        let mut armed = Some(armed_tx);
        // 64 KB, DWORD-aligned as ReadDirectoryChangesW needs.
        let mut buf = vec![0u32; 16 * 1024];
        loop {
            let mut ov = OVERLAPPED { hEvent: ready.0, ..Default::default() };
            // SAFETY: `buf` and `ov` stay alive until the read completes or
            // is cancelled and waited for, below.
            let started = unsafe {
                let _ = ResetEvent(ready.0);
                ReadDirectoryChangesW(
                    dir.0,
                    buf.as_mut_ptr().cast(),
                    (buf.len() * 4) as u32,
                    subtree,
                    filter,
                    None,
                    Some(&mut ov),
                    None,
                )
            };
            if started.is_err() {
                break;
            }
            if let Some(tx) = armed.take() {
                let _ = tx.send(());
            }
            // SAFETY: both events are open until this loop ends.
            let woke = unsafe { WaitForMultipleObjects(&[ready.0, stop.0], false, INFINITE) };
            let mut bytes = 0u32;
            if woke != WAIT_OBJECT_0 {
                // Stop (or an error): cancel the read and wait for it to end,
                // so the kernel no longer writes to `buf` or `ov`.
                // SAFETY: the read was started on `dir` with `ov`.
                unsafe {
                    let _ = CancelIoEx(dir.0, Some(&ov));
                    let _ = GetOverlappedResult(dir.0, &ov, &mut bytes, true);
                }
                break;
            }
            // SAFETY: the read completed (its event is set).
            if unsafe { GetOverlappedResult(dir.0, &ov, &mut bytes, false) }.is_err() {
                break; // the folder was deleted, or the drive went
            }
            let changes = if bytes == 0 {
                Changes { overflow: true, ..Default::default() }
            } else {
                // SAFETY: the kernel wrote `bytes` bytes into `buf`.
                let raw = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), bytes as usize) };
                parse_notifications(raw)
            };
            if !changes.is_empty() {
                on_change(changes);
            }
        }
        close(dir);
        close(ready);
    });
    match spawned {
        Ok(thread) => {
            // Started, or failed at once (the sender dropped): either way on.
            let _ = armed_rx.recv();
            Ok(Watcher { stop, thread: Some(thread) })
        }
        Err(e) => {
            close(dir);
            close(ready);
            close(stop);
            Err(e)
        }
    }
}

#[cfg(windows)]
impl Drop for Watcher {
    fn drop(&mut self) {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::SetEvent;
        // SAFETY: the event is the Watcher's own: open until closed here,
        // once the thread (which may have ended already) is joined.
        unsafe {
            let _ = SetEvent(self.stop.0);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        // SAFETY: no thread uses it any more.
        unsafe {
            let _ = CloseHandle(self.stop.0);
        }
    }
}

#[cfg(test)]
mod parse_tests {
    use super::*;

    fn record(action: u32, name: &str, last: bool) -> Vec<u8> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let len = units.len() * 2;
        // Records are DWORD-aligned.
        let size = (12 + len).div_ceil(4) * 4;
        let mut b = Vec::new();
        b.extend((if last { 0 } else { size as u32 }).to_le_bytes());
        b.extend(action.to_le_bytes());
        b.extend((len as u32).to_le_bytes());
        for u in units {
            b.extend(u.to_le_bytes());
        }
        b.resize(size, 0);
        b
    }

    #[test]
    fn sorts_changes_by_where_they_are() {
        let mut buf = Vec::new();
        buf.extend(record(1, "new.txt", false)); // added, directly here
        buf.extend(record(2, r"photos\old.jpg", false)); // removed inside photos
        buf.extend(record(3, r"music\albums\a\track.mp3", false)); // written deep inside music
        buf.extend(record(3, r"docs\notes.md", true)); // written inside docs
        let c = parse_notifications(&buf);
        assert!(c.direct);
        assert!(!c.overflow);
        assert_eq!(c.counts.iter().collect::<Vec<_>>(), ["photos"]);
        assert_eq!(c.sizes.iter().collect::<Vec<_>>(), ["docs", "music", "photos"]);
    }

    #[test]
    fn a_change_inside_only_is_not_direct() {
        let c = parse_notifications(&record(1, r"sub\inner\file", true));
        assert!(!c.direct);
        assert!(c.counts.is_empty(), "two levels down: sub's own count is unchanged");
        assert!(c.sizes.contains("sub"));
    }

    #[test]
    fn merges() {
        let mut a = parse_notifications(&record(1, r"a\x", true));
        a.merge(parse_notifications(&record(2, "b", true)));
        assert!(a.direct);
        assert!(a.counts.contains("a"));
        assert!(!a.is_empty());
        assert!(Changes::default().is_empty());
        assert!(parse_notifications(&[]).is_empty(), "nothing to read");
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    #[test]
    fn hears_a_new_file_and_stops_on_drop() {
        let dir = std::env::temp_dir().join(format!("pane-watch-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, rx) = mpsc::channel();
        let watcher = watch(&dir, move || {
            let _ = tx.send(());
        })
        .unwrap();
        std::fs::write(dir.join("new.txt"), b"x").unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok());
        drop(watcher); // must return: the thread is stopped and joined
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Gathers what the watcher reports for up to `wait`, or until `done` says so.
    fn gather(rx: &mpsc::Receiver<Changes>, wait: Duration, done: impl Fn(&Changes) -> bool) -> Changes {
        let mut all = Changes::default();
        let until = Instant::now() + wait;
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            match rx.recv_timeout(left) {
                Ok(c) => {
                    all.merge(c);
                    if done(&all) {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        all
    }

    #[test]
    fn tree_watch_names_the_subfolder_that_changed() {
        let dir = std::env::temp_dir().join(format!("pane-watch-tree-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("photos").join("2026")).unwrap();
        std::fs::write(dir.join("photos").join("a.jpg"), b"x").unwrap();
        let (tx, rx) = mpsc::channel();
        let watcher = watch_tree(&dir, true, move |c| {
            let _ = tx.send(c);
        })
        .unwrap();

        // Emptying a subfolder: its count changes, the folder's own listing doesn't.
        std::fs::remove_file(dir.join("photos").join("a.jpg")).unwrap();
        let c = gather(&rx, Duration::from_secs(5), |c| c.counts.contains("photos"));
        assert!(c.counts.contains("photos"), "{c:?}");
        assert!(c.sizes.contains("photos"));

        // Deeper still: only its size.
        std::fs::write(dir.join("photos").join("2026").join("b.jpg"), b"xy").unwrap();
        let c = gather(&rx, Duration::from_secs(5), |c| c.sizes.contains("photos"));
        assert!(c.sizes.contains("photos"), "{c:?}");

        // Directly in the folder.
        std::fs::write(dir.join("top.txt"), b"x").unwrap();
        let c = gather(&rx, Duration::from_secs(5), |c| c.direct);
        assert!(c.direct, "{c:?}");

        drop(watcher); // must return: the read is cancelled and the thread joined
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn tree_watch_lets_the_folder_be_deleted() {
        let dir = std::env::temp_dir().join(format!("pane-watch-tree-del-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let watcher = watch_tree(&dir, true, |_| {}).unwrap();
        // The watch's handle shares delete: the folder can go while it's watched.
        std::fs::remove_dir_all(&dir).unwrap();
        drop(watcher);
        assert!(!dir.exists());
    }
}
