//! The window's state: tabs, each with a location, history, listing and
//! selection; the settings; and what the UI reads, published through
//! `ScriptHost::shared`. Folder listing runs on worker threads; results come
//! back to the UI thread through the window's task queue.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures_util::StreamExt;
use pane_fs::{Entry, SortKey, SortOptions};
use zgx_desktop::TaskSpawner;
use zgx_script::{ScriptHost, Shared, Value};

use crate::icons::{self, Icons, Size};
use crate::nav::{History, Location, parse_address};
use crate::selection::{Move, Selection};
use crate::session::{SavedTab, Session};
use crate::settings::{LoadNote, Settings};
use crate::preview::{self, Preview};
use crate::search;
use crate::sizes::Sizes;
use crate::thumbs::{self, Thumbs};

pub type AppRef = Rc<RefCell<App>>;

pub struct Tab {
    pub id: u64,
    pub history: History,
    pub entries: Vec<Entry>,
    /// For This PC: each row's drive root. Empty for folders.
    pub roots: Vec<PathBuf>,
    /// The published rows, kept to show the tab again at once.
    pub rows: Value,
    pub sort: SortKey,
    pub descending: bool,
    pub view: String,
    pub selection: Selection,
    /// Bumped per load so a slow listing that finishes late is dropped.
    pub generation: u64,
    pub error: Option<String>,
    pub loading: bool,
    /// A name to select once the next listing has it (a new or renamed item).
    pub pending_select: Option<String>,
    /// The search running for this tab, cancelled when it's replaced or the
    /// tab closes.
    pub search: Option<search::Cancel>,
    /// The person asked for a refresh (F5): subfolders are counted and
    /// measured again, not taken from what was measured before.
    pub fresh: bool,
    /// Typed in the search box: only rows whose name holds it show (the
    /// whole listing is kept in `full` meanwhile). Empty for none.
    pub filter: String,
    pub full: Option<Full>,
}

impl Drop for Tab {
    fn drop(&mut self) {
        self.cancel_search();
    }
}

impl Tab {
    fn new(id: u64, start: Location, view: &str) -> Tab {
        Tab {
            id,
            history: History::new(start),
            entries: Vec::new(),
            roots: Vec::new(),
            rows: empty_list(),
            sort: SortKey::Name,
            descending: false,
            view: view.into(),
            selection: Selection::default(),
            generation: 0,
            error: None,
            loading: false,
            pending_select: None,
            search: None,
            fresh: false,
            filter: String::new(),
            full: None,
        }
    }

    /// Every entry of the listing, filtered or not.
    pub fn all_entries(&self) -> &[Entry] {
        match &self.full {
            Some(f) => &f.entries,
            None => &self.entries,
        }
    }

    /// Every row's root (This PC, the Recycle Bin), filtered or not.
    pub fn all_roots(&self) -> &[PathBuf] {
        match &self.full {
            Some(f) => &f.roots,
            None => &self.roots,
        }
    }

    /// Puts the whole listing back on screen (no filter shows).
    fn unfilter(&mut self) {
        if let Some(full) = self.full.take() {
            let old: Vec<String> = self.entries.iter().map(|e| e.name.clone()).collect();
            let new: Vec<&str> = full.entries.iter().map(|e| e.name.as_str()).collect();
            self.selection = self.selection.remap(&old, &new);
            self.entries = full.entries;
            self.rows = Value::List(full.rows);
            self.roots = full.roots;
        }
    }

    fn cancel_search(&mut self) {
        if let Some(cancel) = self.search.take() {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// The full path of row `i`.
    pub fn path_of(&self, i: usize) -> Option<PathBuf> {
        match &self.history.current {
            // The drive's root; in the bin, the item itself ($R...).
            Location::ThisPc | Location::RecycleBin => self.roots.get(i).cloned(),
            Location::Overview => None,
            // A search result's name is its path below the folder searched.
            Location::Folder(dir) | Location::Search { root: dir, .. } => {
                self.entries.get(i).map(|e| dir.join(&e.name))
            }
        }
    }

    pub fn selected_paths(&self) -> Vec<PathBuf> {
        self.selection.indices().filter_map(|i| self.path_of(i)).collect()
    }
}

/// A tab's whole listing, kept while a filter shows part of it.
pub struct Full {
    entries: Vec<Entry>,
    rows: Rc<[Value]>,
    roots: Vec<PathBuf>,
}

/// The name a row is known by, to filter on: a search result's own name
/// (not the path below the folder searched), a recycled item's old name.
fn filter_name(name: &str) -> &str {
    let name = name.split('\u{1}').next().unwrap_or(name);
    name.rsplit('\\').next().unwrap_or(name)
}

/// Whether `name` matches what was typed: every word of it, in any case.
/// `*` and `?` work as wildcards.
pub fn filter_matches(name: &str, typed_lower: &str) -> bool {
    let name = filter_name(name).to_lowercase();
    typed_lower.split_whitespace().all(|word| {
        if word.contains(['*', '?']) {
            pane_scan::find::wildcard(word, &name)
        } else {
            name.contains(word)
        }
    })
}

/// Shows only tab's rows that match its filter, keeping the whole listing.
fn show_filtered(tab: &mut Tab) {
    tab.unfilter();
    if tab.filter.trim().is_empty() {
        return;
    }
    let typed = tab.filter.to_lowercase();
    let Value::List(rows) = &tab.rows else { return };
    let rows = rows.clone();
    let keep: Vec<usize> = (0..tab.entries.len()).filter(|&i| filter_matches(&tab.entries[i].name, &typed)).collect();
    let old: Vec<String> = tab.entries.iter().map(|e| e.name.clone()).collect();
    let entries: Vec<Entry> = keep.iter().map(|&i| tab.entries[i].clone()).collect();
    let shown_rows: Vec<Value> = keep.iter().filter_map(|&i| rows.get(i).cloned()).collect();
    let roots: Vec<PathBuf> = keep.iter().filter_map(|&i| tab.roots.get(i).cloned()).collect();
    let new: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    tab.selection = tab.selection.remap(&old, &new);
    let full = Full { entries: std::mem::replace(&mut tab.entries, entries), rows, roots: std::mem::replace(&mut tab.roots, roots) };
    tab.rows = Value::List(Rc::from(shown_rows));
    tab.full = Some(full);
}

/// What the UI reads.
struct Out {
    tabs: Shared,
    active: Shared,
    /// What each side shows. Without a split only one is on screen.
    sides: [SideOut; 2],
    /// The side the active tab is on (1 left, 2 right), and whether the
    /// other one shows too.
    side: Shared,
    split: Shared,
    places: Shared,
    settings: Shared,
    toast: Shared,
    /// Files on the clipboard: { count, cut } ("Paste 2 items").
    clipboard: Shared,
}

/// A side's folder, as `rows1`, `nav1`... (left) and `rows2`... (right).
struct SideOut {
    rows: Shared,
    nav: Shared,
    sel: Shared,
    status: Shared,
    /// The details view's group headers: { folders, files, files_size }
    /// when folders come first in a folder, else nil.
    groups: Shared,
}

impl SideOut {
    fn new(host: &ScriptHost, side: usize) -> SideOut {
        let name = |n: &str| format!("{n}{}", side + 1);
        SideOut {
            rows: host.shared(&name("rows"), empty_list()),
            nav: host.shared(&name("nav"), Value::Nil),
            sel: host.shared(
                &name("sel"),
                Value::record([
                    ("ids", Value::record::<&str>([])),
                    ("count", Value::from(0.0)),
                    ("focus", Value::from(0.0)),
                ]),
            ),
            status: host.shared(&name("status"), Value::record::<&str>([])),
            groups: host.shared(&name("groups"), Value::Nil),
        }
    }
}

pub struct App {
    pub tabs: Vec<Tab>,
    pub active: usize,
    /// The side the active tab is on: 0 left, 1 right.
    side: usize,
    /// Split view: the tab on the other side (its id), and the tab made to
    /// fill it, which goes when the split does.
    split: Option<u64>,
    split_made: Option<u64>,
    /// Quick Look is open: the selection is previewed large.
    quick: bool,
    pub settings: Settings,
    settings_path: PathBuf,
    next_id: u64,
    out: Out,
    icons: Icons,
    pub thumbs: Thumbs,
    preview: Preview,
    /// Folder sizes for each side.
    sizes: [Sizes; 2],
    pub tasks: TaskSpawner,
    watchers: [Option<(PathBuf, pane_fs::Watcher)>; 2],
    watch_tx: UnboundedSender<(PathBuf, pane_fs::Changes)>,
    /// Where the tabs closed lately were, latest last (Ctrl+Shift+T).
    closed: Vec<Location>,
    /// The Recycle Bin, read in the background and kept current (bin.rs).
    pub bin: crate::bin::Bin,
    save_pending: bool,
    session_path: PathBuf,
    session_pending: bool,
    /// The clipboard's sequence number when it was last read.
    clip_seq: u32,
    pub home: PathBuf,
}

impl App {
    /// Builds the app, publishes its first state, and starts its background
    /// loops on `tasks`.
    pub fn start(host: &ScriptHost, tasks: &TaskSpawner, start: Option<PathBuf>) -> AppRef {
        let settings_path = Settings::default_path();
        let (settings, note) = Settings::load(&settings_path);
        let out = Out {
            tabs: host.shared("tabs", empty_list()),
            active: host.shared("active", 1.0),
            sides: [SideOut::new(host, 0), SideOut::new(host, 1)],
            side: host.shared("side", 1.0),
            split: host.shared("split", Value::from(false)),
            places: host.shared("places", Value::Nil),
            settings: host.shared("settings", json_to_value(&settings.to_json())),
            toast: host.shared("toast", Value::Nil),
            clipboard: host.shared(
                "clipboard",
                Value::record([("count", Value::from(0.0)), ("cut", Value::from(false))]),
            ),
        };
        let (icons, icon_loop) = Icons::start(host.clone());
        tasks.spawn(icon_loop);
        let (thumbs, thumb_loop) = Thumbs::start(host.clone(), settings.thumbnail_threads as usize);
        tasks.spawn(thumb_loop);
        let (preview, preview_loop) = Preview::start(host.clone());
        tasks.spawn(preview_loop);
        let (sizes1, sizes_loop) = Sizes::start(host, "sizes1");
        tasks.spawn(sizes_loop);
        let (sizes2, sizes_loop) = Sizes::start(host, "sizes2");
        tasks.spawn(sizes_loop);
        let (watch_tx, watch_rx) = unbounded();
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\"));

        let session_path = Session::path(&settings_path);
        // The tabs left open last time, unless Pane was asked to open a
        // folder (a folder opened with it, Win+E with a start folder).
        let restored = match &start {
            None if settings.restore_session => {
                Session::load(&session_path).and_then(|s| s.usable(|p| p.is_dir()))
            }
            _ => None,
        };
        let first = start.map(Location::Folder).unwrap_or_else(|| start_location(&settings, &home));
        let view = settings.default_view.clone();
        let (tabs, active, split, side) = match restored {
            Some(s) => {
                let tabs: Vec<Tab> = s
                    .tabs
                    .iter()
                    .enumerate()
                    .map(|(i, t)| {
                        let mut tab = Tab::new(i as u64 + 1, Location::from_ui(&t.location), &t.view);
                        tab.sort = sort_key(&t.sort);
                        tab.descending = t.descending;
                        tab
                    })
                    .collect();
                let active = s.active.min(tabs.len() - 1);
                let split = s.split.filter(|i| *i != active).and_then(|i| tabs.get(i)).map(|t| t.id);
                (tabs, active, split, usize::from(split.is_some() && s.active_right))
            }
            None => (vec![Tab::new(1, first, &view)], 0, None, 0),
        };
        let next_id = tabs.len() as u64 + 1;
        let app = Rc::new(RefCell::new(App {
            tabs,
            active,
            side,
            split,
            split_made: None,
            quick: false,
            settings,
            settings_path,
            next_id,
            out,
            icons,
            thumbs,
            preview,
            sizes: [sizes1, sizes2],
            tasks: tasks.clone(),
            watchers: [None, None],
            watch_tx,
            bin: crate::bin::Bin::default(),
            closed: Vec::new(),
            save_pending: false,
            session_path,
            session_pending: false,
            clip_seq: 0,
            home,
        }));
        crate::changelog::start(host, &app, note == LoadNote::Fresh);
        if let LoadNote::Recovered(backup) = note {
            app.borrow().toast(&format!(
                "Your settings file couldn't be read, so defaults are in use. The old file was kept as {}.",
                backup.display()
            ));
        }
        tasks.spawn(watch_loop(app.clone(), watch_rx));
        for side in 0..2 {
            let done = app.borrow().sizes[side].take_done();
            if let Some(rx) = done {
                tasks.spawn(sizes_done_loop(app.clone(), side, rx));
            }
        }
        tasks.spawn(midnight_loop(app.clone()));
        tasks.spawn(places_loop(app.clone()));
        tasks.spawn(crate::bin::bin_loop(app.clone()));
        publish_tabs(&app);
        publish_side(&app);
        load(&app, active, false);
        let other = app.borrow().other();
        if let Some(i) = other {
            load(&app, i, false);
        }
        app
    }

    /// The open tabs, to reopen next time. Search results reopen as the
    /// folder searched.
    fn session(&self) -> Session {
        let tabs = self
            .tabs
            .iter()
            .map(|t| {
                let location = match &t.history.current {
                    Location::Search { root, .. } => Location::Folder(root.clone()),
                    other => other.clone(),
                };
                SavedTab {
                    location: location.to_ui(),
                    view: t.view.clone(),
                    sort: sort_name(t.sort).into(),
                    descending: t.descending,
                }
            })
            .collect();
        Session { tabs, active: self.active, split: self.other(), active_right: self.other().is_some() && self.side == 1 }
    }

    /// The tab on the other side of a split.
    pub fn other(&self) -> Option<usize> {
        let id = self.split?;
        self.tabs.iter().position(|t| t.id == id)
    }

    /// The folder on the other side, if files can go there.
    pub fn other_folder(&self) -> Option<PathBuf> {
        match &self.tabs[self.other()?].history.current {
            Location::Folder(p) if pane_fs::zip::split(p).is_none() => Some(p.clone()),
            _ => None,
        }
    }

    /// The side tab `index` is on, if it's on screen.
    fn shown(&self, index: usize) -> Option<usize> {
        if index == self.active {
            Some(self.side)
        } else {
            (self.other() == Some(index)).then_some(1 - self.side)
        }
    }

    /// The tab on `side`, if one is.
    fn tab_on(&self, side: usize) -> Option<usize> {
        if side == self.side { Some(self.active) } else { self.other() }
    }

    /// Whether either side shows `place`.
    pub fn shows(&self, place: &Location) -> bool {
        (0..2).filter_map(|s| self.tab_on(s)).any(|i| self.tabs[i].history.current == *place)
    }

    pub fn invalidate_sizes(&self, paths: &[PathBuf]) {
        for s in &self.sizes {
            s.invalidate(paths);
        }
    }

    /// Makes tab `i` the active one. The one on the other side already:
    /// the sides trade places, neither moves.
    fn activate(&mut self, i: usize) {
        if self.other() == Some(i) {
            self.split = Some(self.tabs[self.active].id);
            self.side = 1 - self.side;
        }
        self.active = i;
    }

    /// After tabs went: a side whose tab is gone closes, as does one whose
    /// tab is now the active one.
    fn settle(&mut self) {
        match self.other() {
            None => self.split = None,
            Some(i) if i == self.active => {
                self.split = None;
                self.side = 1 - self.side;
            }
            Some(_) => {}
        }
        if self.split.is_none() {
            let off = 1 - self.side;
            self.sizes[off].clear();
            self.watchers[off] = None;
        }
    }

    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }
    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    pub fn toast(&self, message: &str) {
        self.out.toast.set(Value::record([
            ("message", Value::from(message)),
            ("at", Value::from(now_ms())),
        ]));
    }

    fn sort_options(&self, tab: &Tab) -> SortOptions {
        SortOptions {
            key: tab.sort,
            descending: tab.descending,
            folders_first: self.settings.folders_first,
            natural: self.settings.natural_sort,
        }
    }
}

// ---------------------------------------------------------------- loading

/// What a worker hands back: plain data (script values are not Send).
struct Listing {
    entries: Vec<Entry>,
    roots: Vec<PathBuf>,
    texts: Vec<RowText>,
    took: Duration,
}

struct RowText {
    id: String,
    name: String,
    dir: bool,
    kind: String,
    date: String,
    /// The full date and time, for the date's tooltip.
    date_full: String,
    /// Changed in the last hour (the date gets a mark).
    recent: bool,
    /// The extension, shown as a tag when names hide it ("" for none).
    ext: String,
    size: String,
    icon: String,
    /// The thumbnail's host image name, "" for none (see thumbs.rs).
    thumb: String,
}

impl RowText {
    fn value(&self) -> Value {
        Value::record([
            ("id", Value::from(self.id.as_str())),
            ("name", Value::from(self.name.as_str())),
            ("dir", Value::from(self.dir)),
            ("kind", Value::from(self.kind.as_str())),
            ("date", Value::from(self.date.as_str())),
            ("date_full", Value::from(self.date_full.as_str())),
            ("recent", Value::from(self.recent)),
            ("ext", Value::from(self.ext.as_str())),
            ("size", Value::from(self.size.as_str())),
            ("icon", Value::from(self.icon.as_str())),
            ("thumb", Value::from(self.thumb.as_str())),
        ])
    }
}

/// Options the worker needs, copied from the settings.
#[derive(Clone, Copy)]
struct ListOptions {
    sort: SortOptions,
    show_hidden: bool,
    show_system: bool,
    show_extensions: bool,
    /// Thumbnails for pictures and videos here (Settings: on, and on
    /// network drives too or not).
    thumbnails: bool,
    /// Dates as "Today 9:26 AM", seen from `now` (local) / `now_ft`.
    relative_dates: bool,
    now: Option<pane_fs::date::LocalTime>,
    now_ft: u64,
}

/// How tab `index` lists and shows its rows, as the settings are now.
fn list_options(a: &App, index: usize) -> ListOptions {
    ListOptions {
        sort: a.sort_options(&a.tabs[index]),
        show_hidden: a.settings.show_hidden,
        show_system: a.settings.show_system,
        show_extensions: a.settings.show_extensions,
        thumbnails: a.settings.thumbnails
            && (a.settings.thumbnails_network
                || !a.tabs[index].history.current.folder().is_some_and(pane_shell::is_network_path)),
        relative_dates: a.settings.relative_dates,
        now: pane_fs::date::local_time(pane_fs::date::now_filetime()),
        now_ft: pane_fs::date::now_filetime(),
    }
}

/// Builds tab `index`'s row texts again from its entries (dates seen from
/// now), publishing them if it's on screen. Folders and search results only.
fn rebuild_rows(app: &AppRef, index: usize) {
    {
        let mut a = app.borrow_mut();
        let opts = list_options(&a, index);
        let tab = &mut a.tabs[index];
        let (dir, search) = match &tab.history.current {
            Location::Folder(dir) => (dir.clone(), false),
            Location::Search { root, .. } => (root.clone(), true),
            _ => return,
        };
        if tab.loading {
            return;
        }
        // Built for the whole listing; a filter then shows its part again.
        tab.unfilter();
        let rows: Vec<Value> = tab.entries.iter().map(|e| row_text(e, &dir, &opts, search).value()).collect();
        tab.rows = Value::List(Rc::from(rows));
        show_filtered(tab);
    }
    let side = app.borrow().shown(index);
    if let Some(side) = side {
        publish_rows(app, side);
    }
}

/// Sorted by Size, a folder's subfolders go by what's inside them once
/// sizes.rs knows every one (a listing sees folders as 0 bytes).
fn sort_by_folder_sizes(app: &AppRef, side: usize) {
    let index = {
        let mut a = app.borrow_mut();
        let Some(index) = a.tab_on(side) else { return };
        let tab = &a.tabs[index];
        let Location::Folder(dir) = &tab.history.current else { return };
        if tab.sort != SortKey::Size || tab.loading {
            return;
        }
        let Some(known) = a.sizes[side].known(dir) else { return };
        let opts = a.sort_options(&a.tabs[index]);
        let tab = &mut a.tabs[index];
        tab.unfilter();
        let old: Vec<String> = tab.entries.iter().map(|e| e.name.clone()).collect();
        pane_fs::sort_entries_by_size(&mut tab.entries, opts, |e| {
            if e.is_dir { known.get(&e.name).copied().unwrap_or(0) } else { e.size }
        });
        let new: Vec<&str> = tab.entries.iter().map(|e| e.name.as_str()).collect();
        if new.iter().zip(&old).all(|(n, o)| *n == o.as_str()) {
            show_filtered(tab);
            return;
        }
        tab.selection = tab.selection.remap(&old, &new);
        index
    };
    rebuild_rows(app, index);
}

/// As subfolder sizes arrive: a selection holding folders shows its new
/// total, and once all are known a Size sort puts them in order.
async fn sizes_done_loop(app: AppRef, side: usize, mut rx: UnboundedReceiver<(PathBuf, bool)>) {
    while let Some((_, first)) = rx.next().await {
        let mut done = first;
        while let Ok((_, more)) = rx.try_recv() {
            done |= more;
        }
        if done {
            sort_by_folder_sizes(&app, side);
        }
        let folders = {
            let a = app.borrow();
            a.tab_on(side).map_or(0, |i| selection_summary(&a, side, i).folders)
        };
        if folders > 0 {
            publish_selection_on(&app, side);
        }
    }
}

/// Friendly dates ("Today", "Yesterday") change at midnight: every tab's
/// rows are built again then.
async fn midnight_loop(app: AppRef) {
    loop {
        let now = pane_fs::date::local_time(pane_fs::date::now_filetime());
        let minutes_left = now.map_or(60, |t| 24 * 60 - (t.hour as u64 * 60 + t.minute as u64));
        zgx::timer::sleep(Duration::from_secs(minutes_left.max(1) * 60 + 2)).await;
        let later = pane_fs::date::local_time(pane_fs::date::now_filetime());
        if now.map(|t| t.day) == later.map(|t| t.day) {
            // Early (the minute had seconds left): look again shortly.
            continue;
        }
        if !app.borrow().settings.relative_dates {
            continue;
        }
        let tabs = app.borrow().tabs.len();
        for i in 0..tabs {
            rebuild_rows(&app, i);
        }
    }
}

/// (Re)lists tab `index`'s location in the background. With
/// `keep_selection`, rows that still exist stay selected (a refresh or a
/// change on disk); otherwise the selection is cleared (a navigation).
pub fn load(app: &AppRef, index: usize, keep_selection: bool) {
    let (generation, tab_id, location, opts) = {
        let mut a = app.borrow_mut();
        let opts = list_options(&a, index);
        let tab = &mut a.tabs[index];
        tab.cancel_search();
        tab.generation += 1;
        tab.loading = true;
        if !keep_selection {
            tab.selection.clear();
            // A new place: what was typed to filter the last one goes.
            tab.filter.clear();
            tab.full = None;
        }
        (tab.generation, tab.id, tab.history.current.clone(), opts)
    };
    let side = app.borrow().shown(index);
    if let Some(side) = side {
        publish_nav(app, side);
        ensure_watch(app, side);
    }
    publish_tabs(app);

    if let Location::Search { root, query } = &location {
        start_search(app, index, generation, tab_id, root.clone(), query.clone(), opts);
        return;
    }

    let (tx, mut rx) = futures_channel::mpsc::unbounded::<Listed>();
    let worker_location = location.clone();
    // The bin as read ahead (bin.rs), when it has been: shown at once.
    let bin = if location == Location::RecycleBin { app.borrow().bin.items() } else { None };
    std::thread::spawn(move || {
        if let Some(items) = bin {
            let started = Instant::now();
            let _ = tx.unbounded_send(Listed::Done(Ok(recycle_listing(items.to_vec(), &opts, started))));
            return;
        }
        // A navigation into a huge folder shows its first rows while the
        // rest is read; a refresh keeps the rows on screen until it's done.
        let early_tx = tx.clone();
        let early = move |listing: Listing| {
            let _ = early_tx.unbounded_send(Listed::Early(listing));
        };
        let early: Option<&dyn Fn(Listing)> = if keep_selection { None } else { Some(&early) };
        let _ = tx.unbounded_send(Listed::Done(list_location(&worker_location, opts, early)));
    });

    let app = app.clone();
    let tasks = app.borrow().tasks.clone();
    tasks.spawn(async move {
        // Whether the first rows were shown (and could have been selected).
        let mut early_shown = false;
        let result = loop {
            let Some(listed) = rx.next().await else { return };
            let Some(index) = app.borrow().tabs.iter().position(|t| t.id == tab_id) else { return };
            if app.borrow().tabs[index].generation != generation {
                return;
            }
            match listed {
                Listed::Done(result) => break result,
                Listed::Early(listing) => {
                    show_early(&app, index, &location, listing);
                    early_shown = true;
                }
            }
        };
        let Some(index) = app.borrow().tabs.iter().position(|t| t.id == tab_id) else { return };
        let publish_start = Instant::now();
        let (count, took) = {
            let mut a = app.borrow_mut();
            let tab = &mut a.tabs[index];
            tab.loading = false;
            match result {
                Ok(listing) => {
                    let rows: Vec<Value> = listing.texts.iter().map(RowText::value).collect();
                    let old_names: Vec<String> = tab.entries.iter().map(|e| e.name.clone()).collect();
                    let new_names: Vec<&str> = listing.entries.iter().map(|e| e.name.as_str()).collect();
                    tab.selection = if keep_selection || early_shown {
                        tab.selection.remap(&old_names, &new_names)
                    } else {
                        Selection::default()
                    };
                    tab.rows = Value::List(Rc::from(rows));
                    tab.error = None;
                    let count = listing.entries.len();
                    tab.entries = listing.entries;
                    tab.roots = listing.roots;
                    tab.full = None;
                    // Still filtering: only the rows that match show.
                    if !tab.filter.is_empty() {
                        show_filtered(tab);
                    }
                    if let Some(name) = tab.pending_select.take() {
                        match tab.entries.iter().position(|e| e.name.eq_ignore_ascii_case(&name)) {
                            Some(i) => tab.selection.click(i, false, false),
                            None => tab.pending_select = Some(name), // not listed yet: next time
                        }
                    }
                    // Icons for what is shown, at the size the view needs.
                    let keys: Vec<String> = listing.texts.into_iter().map(|t| t.icon).collect();
                    let size = icon_size(&tab.view);
                    let folder = location.folder().map(Path::to_path_buf);
                    match folder {
                        Some(f) => a.icons.request_entries(&f, a.tabs[index].all_entries(), &keys, size),
                        None => {
                            for (root, key) in a.tabs[index].all_roots().iter().zip(&keys) {
                                a.icons.request(key, root, size);
                            }
                        }
                    }
                    (count, Some(listing.took))
                }
                Err(e) => {
                    tab.entries.clear();
                    tab.roots.clear();
                    tab.rows = empty_list();
                    tab.selection.clear();
                    tab.error = Some(e);
                    (0, None)
                }
            }
        };
        let side = app.borrow().shown(index);
        if let Some(side) = side {
            publish_rows(&app, side);
            publish_nav(&app, side);
            if let Some(took) = took {
                eprintln!(
                    "[pane] {}: {count} items · listed in {:.1} ms · published in {:.1} ms",
                    location.address(),
                    took.as_secs_f64() * 1e3,
                    publish_start.elapsed().as_secs_f64() * 1e3
                );
            }
        }
        publish_tabs(&app);
    });
}

/// What the listing worker sends: a huge folder's first rows, then all.
enum Listed {
    Early(Listing),
    Done(Result<Listing, String>),
}

/// How many entries a folder needs before its first rows are shown early.
const EARLY_ROWS: usize = 1000;

/// Shows a huge folder's first rows while the rest is still being read.
/// The tab stays loading: no folder sizes or group headers yet.
fn show_early(app: &AppRef, index: usize, location: &Location, listing: Listing) {
    let took = listing.took;
    let publish_start = Instant::now();
    {
        let mut a = app.borrow_mut();
        let tab = &mut a.tabs[index];
        tab.rows = Value::List(listing.texts.iter().map(RowText::value).collect());
        tab.error = None;
        tab.entries = listing.entries;
        tab.roots.clear();
        if let Some(folder) = location.folder() {
            let keys: Vec<String> = listing.texts.into_iter().map(|t| t.icon).collect();
            let size = icon_size(&a.tabs[index].view);
            a.icons.request_entries(folder, &a.tabs[index].entries, &keys, size);
        }
    }
    let side = app.borrow().shown(index);
    if let Some(side) = side {
        publish_rows(app, side);
        eprintln!(
            "[pane] {}: first {} rows · listed in {:.1} ms · published in {:.1} ms",
            location.address(),
            app.borrow().tabs[index].entries.len(),
            took.as_secs_f64() * 1e3,
            publish_start.elapsed().as_secs_f64() * 1e3
        );
    }
}

/// A folder's entries filtered, sorted and turned into row texts.
fn folder_listing(mut entries: Vec<Entry>, dir: &Path, opts: &ListOptions, started: Instant) -> Listing {
    entries.retain(|e| (opts.show_hidden || !e.hidden) && (opts.show_system || !(e.system && e.hidden)));
    pane_fs::sort_entries(&mut entries, opts.sort);
    let texts = entries.iter().map(|e| row_text(e, dir, opts, false)).collect();
    Listing { entries, roots: Vec::new(), texts, took: started.elapsed() }
}

/// Lists `location`. With `early`, a folder of more than [`EARLY_ROWS`]
/// entries also hands it its first ones, sorted, while the rest is read.
fn list_location(location: &Location, opts: ListOptions, early: Option<&dyn Fn(Listing)>) -> Result<Listing, String> {
    let started = Instant::now();
    match location {
        // The Overview has no listing: storage.rs publishes its contents.
        // The Overview has no listing (storage.rs publishes it); a search
        // streams its own (start_search).
        Location::Overview | Location::Search { .. } => {
            Ok(Listing { entries: Vec::new(), roots: Vec::new(), texts: Vec::new(), took: started.elapsed() })
        }
        Location::RecycleBin => Ok(recycle_listing(pane_shell::recycle::list(), &opts, started)),
        Location::ThisPc => {
            let drives = pane_shell::drives();
            let mut entries = Vec::new();
            let mut roots = Vec::new();
            let mut texts = Vec::new();
            for d in drives {
                let used = d.total.saturating_sub(d.free);
                entries.push(Entry {
                    name: d.label.clone(),
                    is_dir: true,
                    size: used,
                    modified: 0,
                    hidden: false,
                    system: false,
                });
                texts.push(RowText {
                    id: d.root.display().to_string(),
                    name: d.label.clone(),
                    dir: true,
                    // "Local Disk · 143 GB free": the size column keeps the total.
                    kind: if d.total > 0 {
                        format!("{} · {} free", drive_kind(d.kind), pane_fs::format_size(d.free))
                    } else {
                        drive_kind(d.kind).into()
                    },
                    date: String::new(),
                    date_full: String::new(),
                    recent: false,
                    ext: String::new(),
                    size: if d.total > 0 { pane_fs::format_size(d.total) } else { String::new() },
                    icon: format!("p:{}", d.root.display()),
                    thumb: String::new(),
                });
                roots.push(d.root);
            }
            Ok(Listing { entries, roots, texts, took: started.elapsed() })
        }
        // Inside a zip file: its entries, read-only (pane_fs::zip).
        Location::Folder(dir) if pane_fs::zip::split(dir).is_some() => {
            let (archive, inner) = pane_fs::zip::split(dir).ok_or_else(|| format!("{} is gone.", dir.display()))?;
            let entries = pane_fs::zip::list(&archive, &inner)
                .map_err(|e| format!("Pane can't read {}: {e}", archive.display()))?;
            Ok(folder_listing(entries, dir, &opts, started))
        }
        Location::Folder(dir) => {
            let first = if early.is_some() { EARLY_ROWS } else { usize::MAX };
            let entries = pane_fs::list_dir_early(dir, first, |first| {
                if let Some(early) = early {
                    early(folder_listing(first.to_vec(), dir, &opts, started));
                }
            })
            .map_err(|e| friendly_error(dir, &e))?;
            Ok(folder_listing(entries, dir, &opts, started))
        }
    }
}

/// The Recycle Bin's rows, sorted as the tab sorts: the name each item had,
/// the folder it was in (in Kind's place), when it was deleted (in Date
/// modified's) and its size. An entry's name is "<name>\u{1}<$R path>":
/// sorted and typed-to by its own name, unique however many share it.
/// `roots` holds the items themselves.
fn recycle_listing(items: Vec<pane_shell::recycle::Recycled>, opts: &ListOptions, started: Instant) -> Listing {
    let mut entries: Vec<Entry> = items
        .iter()
        .map(|r| Entry {
            name: format!("{}\u{1}{}", r.name(), r.data.display()),
            is_dir: r.is_dir,
            size: r.size,
            modified: r.deleted,
            hidden: false,
            system: false,
        })
        .collect();
    pane_fs::sort_entries(&mut entries, opts.sort);
    let by_data: std::collections::HashMap<String, &pane_shell::recycle::Recycled> =
        items.iter().map(|r| (r.data.display().to_string(), r)).collect();
    let mut roots = Vec::with_capacity(entries.len());
    let mut texts = Vec::with_capacity(entries.len());
    for e in &entries {
        let data = e.name.split_once('\u{1}').map(|(_, d)| d).unwrap_or_default();
        let Some(r) = by_data.get(data) else { continue };
        let shown = r.name();
        // Its type from its own name (the entry's also holds the bin's path,
        // whose "$Recycle.Bin" would read as an extension).
        let plain = Entry { name: shown.clone(), ..e.clone() };
        let ext = plain.extension();
        let hide_ext = !opts.show_extensions && !e.is_dir && !ext.is_empty() && shown.len() > ext.len() + 1;
        let local = pane_fs::date::local_time(r.deleted);
        let date_full = local.map(|t| pane_fs::date::absolute(&t)).unwrap_or_default();
        let date = match (local, opts.now) {
            (Some(then), Some(now)) if opts.relative_dates => pane_fs::date::relative(&then, &now),
            _ => date_full.clone(),
        };
        texts.push(RowText {
            id: e.name.clone(),
            name: if hide_ext { shown[..shown.len() - ext.len() - 1].to_string() } else { shown.clone() },
            dir: r.is_dir,
            kind: r.from().display().to_string(),
            date,
            date_full,
            recent: false,
            ext: if hide_ext { ext } else { String::new() },
            size: if r.is_dir && r.size == 0 { String::new() } else { pane_fs::format_size(r.size) },
            // By type, as in any folder (one icon per kind, not one per item).
            icon: recycled_icon_key(&plain, &r.data),
            thumb: String::new(),
        });
        roots.push(r.data.clone());
    }
    Listing { entries, roots, texts, took: started.elapsed() }
}

/// A recycled item's icon key: by type, as in any folder (one icon per
/// kind, not a shell call per item), but the item itself for types whose
/// icon is its own (a program, a shortcut).
fn recycled_icon_key(e: &Entry, data: &Path) -> String {
    let key = crate::icons::key_for(e, Path::new(""));
    if key.starts_with("f:") { format!("p:{}", data.display()) } else { key }
}

/// The items selected in the Recycle Bin, as last read (bin.rs), or read
/// again from their records if the bin hasn't been yet.
pub fn selected_recycled(app: &AppRef) -> Vec<pane_shell::recycle::Recycled> {
    let a = app.borrow();
    let tab = a.tab();
    if tab.history.current != Location::RecycleBin {
        return Vec::new();
    }
    let wanted: std::collections::HashSet<PathBuf> = tab.selected_paths().into_iter().collect();
    match a.bin.items() {
        Some(items) => items.iter().filter(|r| wanted.contains(&r.data)).cloned().collect(),
        None => pane_shell::recycle::list().into_iter().filter(|r| wanted.contains(&r.data)).collect(),
    }
}

/// A row's texts. `search`: the entry's name is a path below `dir`; the row
/// shows the file's own name, and where it is in place of its type.
fn row_text(e: &Entry, dir: &Path, opts: &ListOptions, search: bool) -> RowText {
    let ext = e.extension();
    let (shown, parent) = match e.name.rsplit_once('\\') {
        Some((parent, name)) if search => (name, parent),
        _ => (e.name.as_str(), ""),
    };
    let kind = if e.is_dir { "Folder".to_string() } else { kind_name(&ext, shown) };
    let hide_ext = !opts.show_extensions && !e.is_dir && !ext.is_empty();
    let name = if hide_ext { shown[..shown.len() - ext.len() - 1].to_string() } else { shown.to_string() };
    let local = pane_fs::date::local_time(e.modified);
    let date_full = local.map(|t| pane_fs::date::absolute(&t)).unwrap_or_default();
    let date = match (local, opts.now) {
        (Some(then), Some(now)) if opts.relative_dates => pane_fs::date::relative(&then, &now),
        _ => date_full.clone(),
    };
    let recent = e.modified != 0 && opts.now_ft >= e.modified && opts.now_ft - e.modified < pane_fs::date::HOUR;
    let kind = if search {
        let top = Location::Folder(dir.to_path_buf()).title();
        if parent.is_empty() { top } else { format!("{top}\\{parent}") }
    } else {
        kind
    };
    RowText {
        id: e.name.clone(),
        name,
        dir: e.is_dir,
        kind,
        date,
        date_full,
        recent,
        ext: if hide_ext { ext } else { String::new() },
        size: if e.is_dir { String::new() } else { pane_fs::format_size(e.size) },
        icon: icons::key_for(e, dir),
        thumb: if opts.thumbnails { thumbs::name_for(e, dir) } else { String::new() },
    }
}

/// A file's kind in words: "Markdown", "Rust source", or "PDF file" for
/// an extension without a name here.
fn kind_name(ext: &str, name: &str) -> String {
    let known = match ext {
        "" => match name.to_ascii_lowercase().as_str() {
            "license" | "licence" | "copying" => "License",
            ".gitignore" | ".gitattributes" | ".gitmodules" => "Git file",
            ".editorconfig" | ".env" => "Settings file",
            "makefile" => "Makefile",
            "dockerfile" => "Dockerfile",
            _ => "File",
        },
        "md" | "markdown" => "Markdown",
        "txt" | "text" => "Text",
        "log" => "Log",
        "rs" => "Rust source",
        "py" => "Python script",
        "js" | "mjs" | "cjs" => "JavaScript",
        "ts" | "mts" => "TypeScript",
        "tsx" | "jsx" => "React component",
        "lua" | "luau" => "Luau script",
        "c" | "h" => "C source",
        "cpp" | "cc" | "hpp" => "C++ source",
        "cs" => "C# source",
        "go" => "Go source",
        "java" => "Java source",
        "ps1" => "PowerShell script",
        "bat" | "cmd" => "Batch script",
        "sh" => "Shell script",
        "html" | "htm" => "Web page",
        "css" => "Stylesheet",
        "json" => "JSON",
        "toml" => "TOML",
        "yaml" | "yml" => "YAML",
        "xml" => "XML",
        "csv" => "CSV",
        "ini" | "cfg" | "conf" => "Settings file",
        "lock" => "Lockfile",
        "gitignore" | "gitattributes" => "Git file",
        "pdf" => "PDF",
        "doc" | "docx" => "Word document",
        "xls" | "xlsx" => "Excel workbook",
        "ppt" | "pptx" => "PowerPoint deck",
        "jpg" | "jpeg" | "jfif" => "JPEG image",
        "png" => "PNG image",
        "gif" => "GIF image",
        "webp" => "WebP image",
        "svg" => "SVG image",
        "bmp" => "Bitmap image",
        "ico" => "Icon",
        "heic" | "heif" => "HEIC image",
        "psd" => "Photoshop image",
        "mp4" | "m4v" => "MP4 video",
        "mov" => "QuickTime video",
        "mkv" => "MKV video",
        "webm" => "WebM video",
        "avi" => "AVI video",
        "mp3" => "MP3 audio",
        "wav" => "WAV audio",
        "flac" => "FLAC audio",
        "m4a" | "aac" => "AAC audio",
        "ogg" | "opus" => "Ogg audio",
        "zip" => "ZIP archive",
        "7z" => "7-Zip archive",
        "rar" => "RAR archive",
        "tar" | "gz" | "tgz" | "xz" => "Archive",
        "exe" => "Application",
        "msi" => "Installer",
        "dll" => "Library",
        "lnk" => "Shortcut",
        "url" => "Web shortcut",
        "iso" => "Disc image",
        "ttf" | "otf" | "woff" | "woff2" => "Font",
        "blend" => "Blender file",
        "fbx" | "obj" | "glb" | "gltf" => "3D model",
        // A long or numbered tail ("tmp.8540.29c7101d5650") isn't a type.
        _ if ext.len() > 6 || ext.bytes().any(|b| b.is_ascii_digit()) && ext.len() > 4 => "File",
        _ => return format!("{} file", ext.to_ascii_uppercase()),
    };
    known.to_string()
}

fn friendly_error(dir: &Path, e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(5) => format!("You don't have permission to open {}.", dir.display()),
        Some(2) | Some(3) => format!("{} doesn't exist anymore.", dir.display()),
        Some(21) => format!("{} isn't ready. Insert a disk and try again.", dir.display()),
        Some(53) | Some(67) => format!("Can't reach {}. Check your network connection.", dir.display()),
        _ => format!("Can't open {}: {e}", dir.display()),
    }
}

fn drive_kind(kind: pane_shell::DriveKind) -> &'static str {
    match kind {
        pane_shell::DriveKind::Fixed => "Local Disk",
        pane_shell::DriveKind::Removable => "Removable Disk",
        pane_shell::DriveKind::Network => "Network Drive",
        pane_shell::DriveKind::Optical => "CD Drive",
        pane_shell::DriveKind::Other => "Drive",
    }
}

fn icon_size(view: &str) -> Size {
    if view == "grid" { Size::Large } else { Size::Small }
}

// ---------------------------------------------------------------- navigation

/// Moves the active tab to `to` (a new history step).
pub fn navigate(app: &AppRef, to: Location) {
    let active = {
        let mut a = app.borrow_mut();
        let i = a.active;
        a.tabs[i].history.go(to);
        i
    };
    load(app, active, false);
}

pub fn back(app: &AppRef) {
    let moved = app.borrow_mut().tab_mut().history.back();
    if moved {
        let i = app.borrow().active;
        load(app, i, false);
    }
}

pub fn forward(app: &AppRef) {
    let moved = app.borrow_mut().tab_mut().history.forward();
    if moved {
        let i = app.borrow().active;
        load(app, i, false);
    }
}

pub fn up(app: &AppRef) {
    let (parent, came_from) = {
        let a = app.borrow();
        let current = &a.tab().history.current;
        let name = match current {
            Location::Folder(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()),
            _ => None,
        };
        (current.parent(), name)
    };
    if let Some(parent) = parent {
        navigate(app, parent);
        // Select the folder we came out of, as Explorer does.
        if let Some(name) = came_from {
            select_name_after_load(app, &name);
        }
    }
}

/// F5 or the Refresh button: the folder is read again, and its subfolders
/// are counted and measured again too (nothing remembered is trusted).
pub fn refresh(app: &AppRef) {
    let i = app.borrow().active;
    app.borrow_mut().tabs[i].fresh = true;
    if app.borrow().tab().history.current == Location::RecycleBin {
        crate::bin::read(app);
    }
    load(app, i, true);
}

/// Reads what's on screen again (both sides of a split), keeping what's
/// selected, after an operation. Sizes known stay, unless the watcher or
/// the operation said they changed.
pub fn reload(app: &AppRef) {
    let (i, other) = {
        let a = app.borrow();
        (a.active, a.other())
    };
    load(app, i, true);
    if let Some(other) = other {
        load(app, other, true);
    }
}

/// A typed address. Unknown places get a message instead of a step.
pub fn go_to_address(app: &AppRef, text: &str) {
    let parsed = {
        let a = app.borrow();
        parse_address(text, &a.tab().history.current, &a.home)
    };
    match parsed {
        // Into a zip file, or a folder in one.
        Some(Location::Folder(p)) if pane_fs::zip::split(&p).is_some() => navigate(app, Location::Folder(p)),
        Some(Location::Folder(p)) if !p.is_dir() => {
            if p.is_file() {
                pane_shell::open_path(pane_shell::active_window(), &p);
            } else {
                app.borrow().toast(&format!("Windows can't find '{}'. Check the spelling and try again.", text.trim()));
            }
        }
        Some(loc) => navigate(app, loc),
        None => {}
    }
}

/// Opens row `i`: a folder or drive in this tab (or a new one), a file
/// with its app.
pub fn open_row(app: &AppRef, i: usize, new_tab: bool) {
    if app.borrow().tab().history.current == Location::RecycleBin {
        app.borrow().toast("Restore it to open it.");
        return;
    }
    let (path, is_dir) = {
        let a = app.borrow();
        let tab = a.tab();
        let Some(path) = tab.path_of(i) else { return };
        let is_dir = matches!(tab.history.current, Location::ThisPc) || tab.entries.get(i).is_some_and(|e| e.is_dir);
        (path, is_dir)
    };
    // A zip file opens as a folder, as Explorer's compressed folders do.
    let is_dir = is_dir || (pane_fs::zip::is_zip_name(&path) && !in_zip(&path) && path.is_file());
    if is_dir {
        if new_tab || app.borrow().settings.open_folders_in_new_tab {
            new_tab_at(app, Location::Folder(path), !new_tab);
        } else {
            navigate(app, Location::Folder(path));
        }
    } else if in_zip(&path) {
        // A file in a zip: taken out to a temporary folder, then opened.
        match extract_from_zip(&path) {
            Ok(out) => {
                if !pane_shell::open_path(pane_shell::active_window(), &out) {
                    app.borrow().toast(&format!("Couldn't open {}.", out.display()));
                }
            }
            Err(e) => app.borrow().toast(&e),
        }
    } else if !pane_shell::open_path(pane_shell::active_window(), &path) {
        app.borrow().toast(&format!("Couldn't open {}.", path.display()));
    }
}

/// Opens every selected row (Enter with several selected).
pub fn open_selection(app: &AppRef) {
    let rows: Vec<usize> = app.borrow().tab().selection.indices().collect();
    if rows.len() == 1 {
        open_row(app, rows[0], false);
        return;
    }
    // Several: files open with their apps, folders in new background tabs.
    for i in rows {
        let is_dir = app.borrow().tab().entries.get(i).is_some_and(|e| e.is_dir);
        if is_dir {
            let path = app.borrow().tab().path_of(i);
            if let Some(path) = path {
                new_tab_at(app, Location::Folder(path), false);
            }
        } else {
            open_row(app, i, false);
        }
    }
}

// ---------------------------------------------------------------- tabs

pub fn new_tab_at(app: &AppRef, at: Location, switch: bool) {
    let index = {
        let mut a = app.borrow_mut();
        let id = a.next_id;
        a.next_id += 1;
        let view = a.settings.default_view.clone();
        let insert_at = a.active + 1;
        a.tabs.insert(insert_at, Tab::new(id, at, &view));
        if switch {
            a.active = insert_at;
        }
        insert_at
    };
    load(app, index, false);
    if switch {
        show_active(app);
    }
}

pub fn new_tab(app: &AppRef) {
    let start = {
        let a = app.borrow();
        start_location(&a.settings, &a.home)
    };
    new_tab_at(app, start, true);
}

/// Closes tab `i`; false if it was the last one (the window should close).
pub fn close_tab(app: &AppRef, i: usize) -> bool {
    {
        let mut a = app.borrow_mut();
        if a.tabs.len() <= 1 {
            return false;
        }
        if i >= a.tabs.len() {
            return true;
        }
        let gone = a.tabs.remove(i);
        remember_closed(&mut a, gone);
        if a.active > i || a.active >= a.tabs.len() {
            a.active = a.active.saturating_sub(1);
        }
        a.settle();
    }
    show_active(app);
    true
}

/// Keeps where a closed tab was, to reopen (the last 20).
fn remember_closed(a: &mut App, tab: Tab) {
    let at = match &tab.history.current {
        Location::Search { root, .. } => Location::Folder(root.clone()),
        other => other.clone(),
    };
    a.closed.push(at);
    if a.closed.len() > 20 {
        a.closed.remove(0);
    }
}

/// Opens the tab closed last again (Ctrl+Shift+T).
pub fn reopen_closed_tab(app: &AppRef) {
    let Some(at) = app.borrow_mut().closed.pop() else { return };
    new_tab_at(app, at, true);
}

/// A second tab at tab `i`'s place, beside it.
pub fn duplicate_tab(app: &AppRef, i: usize) {
    let at = {
        let mut a = app.borrow_mut();
        let Some(tab) = a.tabs.get(i) else { return };
        let at = tab.history.current.clone();
        a.activate(i);
        at
    };
    new_tab_at(app, at, true);
}

/// Closes every tab but `i` (`right_only`: only those after it).
pub fn close_other_tabs(app: &AppRef, i: usize, right_only: bool) {
    {
        let mut a = app.borrow_mut();
        if i >= a.tabs.len() {
            return;
        }
        let tabs = std::mem::take(&mut a.tabs);
        let mut kept = Vec::new();
        for (n, tab) in tabs.into_iter().enumerate() {
            if n == i || (right_only && n < i) {
                kept.push(tab);
            } else {
                remember_closed(&mut a, tab);
            }
        }
        a.active = if right_only { i } else { 0 };
        a.tabs = kept;
        a.settle();
    }
    show_active(app);
}

/// Ctrl+I: selects what wasn't, and deselects what was.
pub fn invert_selection(app: &AppRef) {
    {
        let mut a = app.borrow_mut();
        let len = a.tab().entries.len();
        a.tab_mut().selection.invert(len);
    }
    publish_selection(app);
}

/// Opens or closes the split view (Ctrl+\). It opens with this folder on
/// both sides; the tab made for that closes with it.
pub fn toggle_split(app: &AppRef) {
    let opened = {
        let mut a = app.borrow_mut();
        if let Some(other) = a.other() {
            if a.split_made == Some(a.tabs[other].id) {
                let gone = a.tabs.remove(other);
                remember_closed(&mut a, gone);
                if a.active > other {
                    a.active -= 1;
                }
            }
            a.split = None;
            a.split_made = None;
            a.settle();
            None
        } else {
            let id = a.next_id;
            a.next_id += 1;
            let now = a.tab();
            // The Overview is one page: beside it, the home folder.
            let at = match &now.history.current {
                Location::Overview => Location::Folder(a.home.clone()),
                here => here.clone(),
            };
            let mut tab = Tab::new(id, at, &now.view);
            tab.sort = now.sort;
            tab.descending = now.descending;
            let at = a.active + 1;
            a.tabs.insert(at, tab);
            // This folder on the left, the new one on the right.
            a.side = 0;
            a.split = Some(id);
            a.split_made = Some(id);
            Some(at)
        }
    };
    show_active(app);
    if let Some(i) = opened {
        load(app, i, false);
    }
}

/// Moves to `side` of a split: the keyboard, the toolbar and the commands
/// act there from now on.
pub fn focus_side(app: &AppRef, side: usize) {
    {
        let mut a = app.borrow_mut();
        let Some(other) = a.other().filter(|_| side != a.side) else { return };
        a.activate(other);
    }
    publish_tabs(app);
    publish_side(app);
    publish_selection(app);
}

/// Closes `side` of a split; the other one gets the window.
pub fn close_side(app: &AppRef, side: usize) {
    if app.borrow().other().is_none() {
        return;
    }
    focus_side(app, 1 - side);
    toggle_split(app);
}

/// Quick Look opens or closes.
pub fn quick_look(app: &AppRef, on: bool) {
    app.borrow_mut().quick = on;
    update_preview(app);
}

fn publish_side(app: &AppRef) {
    let a = app.borrow();
    a.out.side.set(Value::from((a.side + 1) as f64));
    a.out.split.set(Value::from(a.other().is_some()));
}

pub fn switch_tab(app: &AppRef, i: usize) {
    let side = {
        let a = app.borrow();
        if i >= a.tabs.len() || i == a.active {
            return;
        }
        a.shown(i)
    };
    // On the other side already: go there.
    if let Some(side) = side {
        focus_side(app, side);
        return;
    }
    app.borrow_mut().active = i;
    show_active(app);
    // Fresh contents, keeping what was selected.
    load(app, i, true);
}

/// Moves to the next (`+1`) or previous (`-1`) tab, wrapping.
pub fn cycle_tab(app: &AppRef, by: isize) {
    let i = {
        let a = app.borrow();
        let n = a.tabs.len() as isize;
        ((a.active as isize + by).rem_euclid(n)) as usize
    };
    switch_tab(app, i);
}

/// Shows the active tab's cached state at once, listing it if it never was
/// (a tab reopened from last session, shown for the first time).
fn show_active(app: &AppRef) {
    publish_tabs(app);
    let side = app.borrow().side;
    publish_rows(app, side);
    publish_nav(app, side);
    publish_side(app);
    ensure_watch(app, side);
    let (never_listed, i) = {
        let a = app.borrow();
        (a.tab().generation == 0, a.active)
    };
    if never_listed {
        load(app, i, false);
    }
}

// ---------------------------------------------------------------- selection

pub fn click(app: &AppRef, i: usize, ctrl: bool, shift: bool) {
    {
        let mut a = app.borrow_mut();
        let len = a.tab().entries.len();
        if i >= len {
            return;
        }
        a.tab_mut().selection.click(i, ctrl, shift);
    }
    publish_selection(app);
}

/// Selects `name` in the active tab once it is listed (after a rename or a
/// new folder, whose listing arrives a moment later).
pub fn select_name_after_load(app: &AppRef, name: &str) {
    app.borrow_mut().tab_mut().pending_select = Some(name.to_string());
}

/// Goes to the folder row `i` (a search result) is in, and selects it there.
pub fn open_location(app: &AppRef, i: usize) {
    let Some(path) = app.borrow().tab().path_of(i) else { return };
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else { return };
    let name = name.to_string_lossy().into_owned();
    navigate(app, Location::Folder(parent.to_path_buf()));
    select_name_after_load(app, &name);
}

pub fn ensure_selected(app: &AppRef, i: usize) {
    app.borrow_mut().tab_mut().selection.ensure(i);
    publish_selection(app);
}

pub fn select_all(app: &AppRef) {
    {
        let mut a = app.borrow_mut();
        let len = a.tab().entries.len();
        a.tab_mut().selection.select_all(len);
    }
    publish_selection(app);
}

/// Drag-select: `begin` with whether to keep the selection, then each
/// change of the rows the rectangle covers, then its end.
pub fn marquee_begin(app: &AppRef, keep: bool) {
    app.borrow_mut().tab_mut().selection.begin_marquee(keep);
    publish_selection(app);
}

pub fn marquee(app: &AppRef, ranges: &[(usize, usize)]) {
    {
        let mut a = app.borrow_mut();
        let len = a.tab().entries.len();
        a.tab_mut().selection.marquee(ranges, len);
    }
    publish_selection(app);
}

pub fn marquee_end(app: &AppRef) {
    app.borrow_mut().tab_mut().selection.end_marquee();
}

pub fn select_none(app: &AppRef) {
    app.borrow_mut().tab_mut().selection.clear();
    publish_selection(app);
}

pub fn move_focus(app: &AppRef, by: Move, shift: bool, page: usize) {
    {
        let mut a = app.borrow_mut();
        let len = a.tab().entries.len();
        a.tab_mut().selection.move_focus(by, shift, len, page);
    }
    publish_selection(app);
}

pub fn jump(app: &AppRef, prefix: &str) {
    {
        let mut a = app.borrow_mut();
        let tab = a.tab();
        let names: Vec<&str> = tab.entries.iter().map(|e| e.name.as_str()).collect();
        let Some(to) = crate::selection::jump(&names, prefix, tab.selection.focus()) else { return };
        a.tab_mut().selection.click(to, false, false);
    }
    publish_selection(app);
}

// ---------------------------------------------------------------- sort, view, settings

/// A column header click: the same key flips the direction.
pub fn sort_by(app: &AppRef, key: SortKey) {
    {
        let mut a = app.borrow_mut();
        let tab = a.tab_mut();
        if tab.sort == key {
            tab.descending = !tab.descending;
        } else {
            tab.sort = key;
            tab.descending = matches!(key, SortKey::Modified | SortKey::Size);
        }
    }
    let i = app.borrow().active;
    load(app, i, true);
}

pub fn set_view(app: &AppRef, view: &str) {
    if !matches!(view, "details" | "list" | "grid") {
        return;
    }
    {
        let mut a = app.borrow_mut();
        a.tab_mut().view = view.into();
    }
    let side = app.borrow().side;
    publish_nav(app, side);
    // The grid wants bigger icons: ask for those of what is shown.
    if view == "grid" {
        let a = app.borrow();
        let tab = a.tab();
        match &tab.history.current {
            Location::Folder(dir) | Location::Search { root: dir, .. } => {
                let keys: Vec<String> = tab.entries.iter().map(|e| icons::key_for(e, dir)).collect();
                a.icons.request_entries(dir, &tab.entries, &keys, Size::Large);
            }
            Location::ThisPc | Location::Overview | Location::RecycleBin => {
                for root in &tab.roots {
                    a.icons.request(&format!("p:{}", root.display()), root, Size::Large);
                }
            }
        }
    }
}

/// One settings field from the UI. Applies it live and saves soon after.
pub fn set_setting(app: &AppRef, key: &str, value: serde_json::Value) {
    let result = app.borrow_mut().settings.set_field(key, value);
    match result {
        Ok(()) => settings_changed(app, &[key]),
        Err(e) => app.borrow().toast(&e),
    }
}

pub fn reset_settings(app: &AppRef, keys: &[&str]) {
    if keys.is_empty() {
        let mut a = app.borrow_mut();
        // Not a preference: what's new shouldn't show again.
        let seen_version = std::mem::take(&mut a.settings.seen_version);
        a.settings = Settings { seen_version, ..Settings::default() };
    } else {
        app.borrow_mut().settings.reset_fields(keys);
    }
    settings_changed(app, keys);
}

/// Gives Pane's windows square corners and a title bar in the theme's colour.
pub fn dress_windows(app: &AppRef) {
    pane_shell::dress_windows(match app.borrow().settings.theme.as_str() {
        "dark" => Some(true),
        "light" => Some(false),
        // Following Windows: so does the title bar.
        _ => None,
    });
}

fn settings_changed(app: &AppRef, keys: &[&str]) {
    dress_windows(app);
    {
        let a = app.borrow();
        a.out.settings.set(json_to_value(&a.settings.to_json()));
    }
    // Settings that change what a listing shows: list again.
    const RELIST: &[&str] = &[
        "show_hidden",
        "show_system",
        "show_extensions",
        "folders_first",
        "natural_sort",
        "relative_dates",
        "folder_sizes",
        "thumbnails",
        "thumbnails_network",
    ];
    if keys.is_empty() || keys.iter().any(|k| RELIST.contains(k)) {
        let n = app.borrow().tabs.len();
        for i in 0..n {
            load(app, i, true);
        }
    }
    if keys.is_empty() || keys.iter().any(|k| k.starts_with("sidebar_") || *k == "pinned") {
        refresh_places(app);
    }
    if keys.is_empty() || keys.iter().any(|k| k.starts_with("preview_")) {
        update_preview(app);
    }
    schedule_save(app);
}

/// Saves the settings 300 ms after the last change (a slider dragged saves once).
fn schedule_save(app: &AppRef) {
    if std::mem::replace(&mut app.borrow_mut().save_pending, true) {
        return;
    }
    let app2 = app.clone();
    let tasks = app.borrow().tasks.clone();
    tasks.spawn(async move {
        zgx::timer::sleep(Duration::from_millis(300)).await;
        let mut a = app2.borrow_mut();
        a.save_pending = false;
        if let Err(e) = a.settings.save(&a.settings_path) {
            a.toast(&format!("Couldn't save settings: {e}"));
        }
    });
}

/// Settings → Advanced → Clear caches: thumbnails are made again.
pub fn clear_caches(app: &AppRef, host: &ScriptHost) {
    app.borrow().thumbs.clear(host);
    app.borrow().toast("Caches cleared.");
}

/// Settings → Advanced: the folder with settings.json and session.json.
pub fn open_settings_folder(app: &AppRef) {
    let a = app.borrow();
    if let Some(dir) = a.settings_path.parent() {
        let _ = std::fs::create_dir_all(dir);
        pane_shell::open_path(pane_shell::active_window(), dir);
    }
}

/// Where a release build writes its messages: beside the settings.
pub fn log_path() -> PathBuf {
    crate::settings::Settings::default_path().with_file_name("pane.log")
}

/// Settings → Advanced → Log file: opens it (a debug build writes to the
/// console instead, so there may be none).
pub fn open_log() {
    let path = log_path();
    if path.exists() {
        pane_shell::open_path(pane_shell::active_window(), &path);
    } else if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
        pane_shell::open_path(pane_shell::active_window(), dir);
    }
}

/// Settings → Advanced → Export: the settings, to a file the person chose.
pub fn export_settings(app: &AppRef, path: &Path) {
    let a = app.borrow();
    match a.settings.save(path) {
        Ok(()) => a.toast(&format!("Settings exported to {}.", path.display())),
        Err(e) => a.toast(&format!("Couldn't export settings: {e}")),
    }
}

/// Settings → Advanced → Import: settings from a file exported before.
pub fn import_settings(app: &AppRef, path: &Path) {
    let loaded = std::fs::read_to_string(path).ok().and_then(|t| Settings::from_text(&t));
    match loaded {
        Some(mut s) => {
            s.seen_version = app.borrow().settings.seen_version.clone();
            app.borrow_mut().settings = s;
            settings_changed(app, &[]);
            app.borrow().toast("Settings imported.");
        }
        None => app.borrow().toast(&format!("{} isn't a Pane settings file.", path.display())),
    }
}

/// Saves now (the window is closing).
pub fn save_now(app: &AppRef) {
    let a = app.borrow();
    let _ = a.settings.save(&a.settings_path);
    let _ = a.session().save(&a.session_path);
}

/// Saves the open tabs a second after they last changed, so a crash or a
/// power cut still reopens them.
fn schedule_session_save(app: &AppRef) {
    if std::mem::replace(&mut app.borrow_mut().session_pending, true) {
        return;
    }
    let app2 = app.clone();
    let tasks = app.borrow().tasks.clone();
    tasks.spawn(async move {
        zgx::timer::sleep(Duration::from_secs(1)).await;
        let mut a = app2.borrow_mut();
        a.session_pending = false;
        let _ = a.session().save(&a.session_path);
    });
}

fn sort_name(key: SortKey) -> &'static str {
    match key {
        SortKey::Name => "name",
        SortKey::Modified => "date",
        SortKey::Type => "type",
        SortKey::Size => "size",
    }
}

fn sort_key(name: &str) -> SortKey {
    match name {
        "date" => SortKey::Modified,
        "type" => SortKey::Type,
        "size" => SortKey::Size,
        _ => SortKey::Name,
    }
}

pub fn pin(app: &AppRef, path: &str) {
    let mut pinned = app.borrow().settings.pinned.clone();
    if !pinned.iter().any(|p| p.eq_ignore_ascii_case(path)) {
        pinned.push(path.to_string());
        set_setting(app, "pinned", serde_json::json!(pinned));
    }
}

pub fn unpin(app: &AppRef, path: &str) {
    let mut pinned = app.borrow().settings.pinned.clone();
    pinned.retain(|p| !p.eq_ignore_ascii_case(path));
    set_setting(app, "pinned", serde_json::json!(pinned));
}

// ---------------------------------------------------------------- watching

/// Whether `path` is inside a zip file (not the zip file itself): a
/// read-only folder of the archive's.
pub fn in_zip(path: &Path) -> bool {
    pane_fs::zip::split(path).is_some_and(|(archive, _)| archive != path)
}

/// Whether the active tab shows a folder inside a zip file.
pub fn showing_zip(app: &AppRef) -> bool {
    match &app.borrow().tab().history.current {
        Location::Folder(p) => pane_fs::zip::split(p).is_some(),
        _ => false,
    }
}

/// Takes `path` (inside a zip) out to a temporary folder; where it went.
pub fn extract_from_zip(path: &Path) -> Result<PathBuf, String> {
    let (archive, inner) = pane_fs::zip::split(path).ok_or("It's not in a zip file.")?;
    let dir = pane_fs::zip::temp_dir().map_err(|e| format!("Couldn't make a temporary folder: {e}"))?;
    pane_fs::zip::extract(&archive, &inner, &dir).map_err(|e| format!("Couldn't take {} out of the zip: {e}", inner))
}

/// Watches the folder on `side` (and only it).
fn ensure_watch(app: &AppRef, side: usize) {
    let mut a = app.borrow_mut();
    let Some(index) = a.tab_on(side) else { return };
    let wanted = match &a.tabs[index].history.current {
        // A zip's folders aren't on disk to watch.
        Location::Folder(p) if pane_fs::zip::split(p).is_some() => None,
        Location::Folder(p) => Some(p.clone()),
        Location::ThisPc | Location::Overview | Location::Search { .. } | Location::RecycleBin => None,
    };
    if a.watchers[side].as_ref().map(|(p, _)| p) == wanted.as_ref() {
        return;
    }
    a.watchers[side] = None;
    if let Some(path) = wanted {
        let tx = a.watch_tx.clone();
        let sent = path.clone();
        // The whole tree below, so a folder emptied or filled shows its new
        // count and size; a network share only for the folder itself (a
        // server's subtree can be huge, and some refuse it).
        let subtree = !pane_shell::is_network_path(&path);
        if let Ok(w) = pane_fs::watch_tree(&path, subtree, move |changes| {
            let _ = tx.unbounded_send((sent.clone(), changes));
        }) {
            a.watchers[side] = Some((path, w));
        }
    }
}

/// Re-lists a folder on screen when its own items change on disk, and
/// counts or measures again the subfolders whose insides changed, at most
/// every 250 ms.
async fn watch_loop(app: AppRef, mut rx: UnboundedReceiver<(PathBuf, pane_fs::Changes)>) {
    while let Some((path, first)) = rx.next().await {
        zgx::timer::sleep(Duration::from_millis(250)).await;
        // Gather the burst that came meanwhile (a copy of many files),
        // folder by folder: each side of a split watches its own.
        let mut bursts = vec![(path, first)];
        while let Ok((p, more)) = rx.try_recv() {
            match bursts.iter_mut().find(|(q, _)| *q == p) {
                Some((_, changes)) => changes.merge(more),
                None => bursts.push((p, more)),
            }
        }
        for (path, changes) in bursts {
            let here = Location::Folder(path.clone());
            for side in 0..2 {
                let index = {
                    let a = app.borrow();
                    a.tab_on(side).filter(|i| a.tabs[*i].history.current == here)
                };
                let Some(i) = index else { continue };
                if changes.direct || changes.overflow {
                    load(&app, i, true);
                }
                if !changes.counts.is_empty() || !changes.sizes.is_empty() || changes.overflow {
                    app.borrow().sizes[side].changed(&path, &changes.counts, &changes.sizes, changes.overflow);
                }
            }
        }
    }
}

// ---------------------------------------------------------------- sidebar

/// Refreshes the sidebar's drives as one arrives or goes (a USB stick
/// plugged in: `WM_DEVICECHANGE`), and every minute for free space that
/// other apps change (Pane's own copies read it again as they end).
async fn places_loop(app: AppRef) {
    let (tx, mut rx) = unbounded::<()>();
    pane_shell::watch_devices(move || {
        let _ = tx.unbounded_send(());
    });
    loop {
        refresh_places(&app);
        let timer = Box::pin(zgx::timer::sleep(Duration::from_secs(60)));
        if let futures_util::future::Either::Right(_) = futures_util::future::select(timer, rx.next()).await {
            // A device arrives as a burst of messages, and its volume
            // mounts a moment after: wait, then read once.
            zgx::timer::sleep(Duration::from_millis(800)).await;
            while rx.try_recv().is_ok() {}
            // A new drive may bring its own bin.
            crate::bin::read(&app);
        }
    }
}

/// Reads the places and drives again (free space changes after a copy).
pub fn refresh_places(app: &AppRef) {
    let (tx, rx) = futures_channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send((pane_shell::known_folders(), pane_shell::drives()));
    });
    let app = app.clone();
    let tasks = app.borrow().tasks.clone();
    tasks.spawn(async move {
        let Ok((known, drives)) = rx.await else { return };
        let a = app.borrow();
        // The bin's count from its own read (bin.rs): none shown until then.
        let recycle = a.bin.totals();
        let s = &a.settings;
        let place = |label: &str, path: &Path, extra: Vec<(&str, Value)>| {
            let key = format!("p:{}", path.display());
            a.icons.request(&key, path, Size::Small);
            let mut fields = vec![
                ("label", Value::from(label)),
                ("path", Value::from(path.display().to_string().as_str())),
                ("icon", Value::from(key.as_str())),
            ];
            fields.extend(extra);
            Value::record(fields)
        };
        let pinned: Vec<Value> = if s.sidebar_quick_access {
            s.pinned
                .iter()
                .map(PathBuf::from)
                .map(|p| {
                    let label = Location::Folder(p.clone()).title();
                    place(&label, &p, vec![("pinned", Value::from(true))])
                })
                .collect()
        } else {
            Vec::new()
        };
        let known: Vec<Value> = if s.sidebar_known_folders {
            known.iter().map(|k| place(k.label, &k.path, vec![("id", Value::from(k.id))])).collect()
        } else {
            Vec::new()
        };
        // Every drive, even with the sidebar's hidden (the footer shows the
        // current one's free space).
        let drives: Vec<Value> = drives
            .iter()
            .map(|d| {
                let used = used_share(d.total.saturating_sub(d.free), d.total);
                let (detail, free, of) = if d.total > 0 {
                    (
                        format!("{} free of {}", pane_fs::format_size(d.free), pane_fs::format_size(d.total)),
                        format!("{} free", pane_fs::format_size(d.free)),
                        used_of(d.total - d.free, d.total),
                    )
                } else {
                    Default::default()
                };
                place(
                    &d.label,
                    &d.root,
                    vec![
                        ("used", Value::from(used)),
                        ("detail", Value::from(detail.as_str())),
                        ("free_text", Value::from(free.as_str())),
                        ("used_of", Value::from(of.as_str())),
                    ],
                )
            })
            .collect();
        a.out.places.set(Value::record([
            ("pinned", Value::List(Rc::from(pinned))),
            ("known", Value::List(Rc::from(known))),
            ("drives", Value::List(Rc::from(drives))),
            ("show_drives", Value::from(s.sidebar_drives)),
            ("recycle", recycle_value(recycle, s.sidebar_recycle_bin)),
        ]));
    });
}

/// The sidebar's Recycle Bin row: `{ count, detail }` ("12 items · 340 MB",
/// "Empty"), or nil when it's hidden.
fn recycle_value(info: Option<(u64, u64)>, shown: bool) -> Value {
    if !shown {
        return Value::Nil;
    }
    let detail = match info {
        Some((0, _)) => "Empty".to_string(),
        Some((1, bytes)) => format!("1 item · {}", pane_fs::format_size(bytes)),
        Some((n, bytes)) => format!("{n} items · {}", pane_fs::format_size(bytes)),
        None => String::new(),
    };
    Value::record([
        ("count", Value::from(info.map_or(0.0, |(n, _)| n as f64))),
        ("detail", Value::from(detail.as_str())),
    ])
}

// ---------------------------------------------------------------- publishing

fn publish_tabs(app: &AppRef) {
    let a = app.borrow();
    let other = a.other();
    let tabs: Vec<Value> = a
        .tabs
        .iter()
        .enumerate()
        .map(|(i, t)| {
            Value::record([
                ("id", Value::from(t.id as f64)),
                ("title", Value::from(t.history.current.title().as_str())),
                ("path", Value::from(t.history.current.to_ui().as_str())),
                ("loading", Value::from(t.loading)),
                // On the other side of a split.
                ("beside", Value::from(other == Some(i))),
            ])
        })
        .collect();
    a.out.tabs.set(Value::List(Rc::from(tabs)));
    a.out.active.set(Value::from((a.active + 1) as f64));
    drop(a);
    schedule_session_save(app);
}

fn publish_rows(app: &AppRef, side: usize) {
    let a = app.borrow();
    let Some(i) = a.tab_on(side) else { return };
    a.out.sides[side].rows.set(a.tabs[i].rows.clone());
    publish_groups(&a, side, i);
    drop(a);
    request_sizes(app, side, i);
    publish_selection_on(app, side);
    // Sizes already known (a refresh of a measured folder): in order now.
    sort_by_folder_sizes(app, side);
}

/// Folders and files as two groups in details view, when folders come
/// first in a folder (not search results, This PC or the Overview).
fn publish_groups(a: &App, side: usize, index: usize) {
    let tab = &a.tabs[index];
    let grouped = a.settings.folders_first
        && matches!(tab.history.current, Location::Folder(_))
        && !tab.entries.is_empty()
        && !tab.loading;
    if !grouped {
        a.out.sides[side].groups.set(Value::Nil);
        return;
    }
    let folders = tab.entries.iter().filter(|e| e.is_dir).count();
    let files = tab.entries.len() - folders;
    let file_bytes: u64 = tab.entries.iter().filter(|e| !e.is_dir).map(|e| e.size).sum();
    a.out.sides[side].groups.set(Value::record([
        ("folders", Value::from(folders as f64)),
        ("files", Value::from(files as f64)),
        ("files_size", Value::from(pane_fs::format_size(file_bytes).as_str())),
    ]));
}

/// Sizes of the subfolders on `side` (tab `i`), worked out in the background
/// (sizes.rs): in folders on local drives, when the setting is on.
fn request_sizes(app: &AppRef, side: usize, i: usize) {
    let mut a = app.borrow_mut();
    let fresh = std::mem::take(&mut a.tabs[i].fresh);
    let tab = &a.tabs[i];
    let folder = match &tab.history.current {
        Location::Folder(dir)
            if a.settings.folder_sizes
                && !tab.loading
                && !pane_shell::is_network_path(dir)
                && pane_fs::zip::split(dir).is_none() =>
        {
            dir
        }
        _ => {
            a.sizes[side].clear();
            return;
        }
    };
    let entries = tab.all_entries();
    let names: Vec<String> = entries.iter().filter(|e| e.is_dir).map(|e| e.name.clone()).collect();
    let file_bytes = entries.iter().filter(|e| !e.is_dir).map(|e| e.size).sum();
    a.sizes[side].measure(folder, names, file_bytes, fresh);
}

fn publish_nav(app: &AppRef, side: usize) {
    let a = app.borrow();
    let Some(i) = a.tab_on(side) else { return };
    let tab = &a.tabs[i];
    let crumbs: Vec<Value> = tab
        .history
        .current
        .crumbs()
        .into_iter()
        .map(|(label, loc)| {
            Value::record([("label", Value::from(label.as_str())), ("path", Value::from(loc.to_ui().as_str()))])
        })
        .collect();
    let sort = sort_name(tab.sort);
    let location = &tab.history.current;
    a.out.sides[side].nav.set(Value::record([
        ("can_back", Value::from(tab.history.can_back())),
        ("can_forward", Value::from(tab.history.can_forward())),
        ("can_up", Value::from(location.parent().is_some())),
        ("crumbs", Value::List(Rc::from(crumbs))),
        ("address", Value::from(location.address().as_str())),
        // A search's folder: rows' ids are paths below it.
        (
            "path",
            Value::from(
                match location {
                    Location::Search { root, .. } => root.display().to_string(),
                    _ => location.to_ui(),
                }
                .as_str(),
            ),
        ),
        (
            "search",
            match location {
                Location::Search { query, .. } => Value::from(query.as_str()),
                _ => Value::Nil,
            },
        ),
        // What filters the folder on screen (typed in the search box).
        ("filter", if tab.filter.is_empty() { Value::Nil } else { Value::from(tab.filter.as_str()) }),
        ("this_pc", Value::from(matches!(location, Location::ThisPc))),
        ("overview", Value::from(matches!(location, Location::Overview))),
        ("recycle", Value::from(matches!(location, Location::RecycleBin))),
        // Inside a zip file: read-only, nothing on disk for the shell.
        ("zip", Value::from(matches!(location, Location::Folder(p) if pane_fs::zip::split(p).is_some()))),
        ("sort", Value::from(sort)),
        ("descending", Value::from(tab.descending)),
        ("view", Value::from(tab.view.as_str())),
        ("loading", Value::from(tab.loading)),
        ("error", tab.error.as_deref().map_or(Value::Nil, Value::from)),
    ]));
}

fn publish_selection(app: &AppRef) {
    let side = app.borrow().side;
    publish_selection_on(app, side);
}

fn publish_selection_on(app: &AppRef, side: usize) {
    let a = app.borrow();
    let Some(i) = a.tab_on(side) else { return };
    let tab = &a.tabs[i];
    let ids: Vec<(Rc<str>, Value)> = tab
        .selection
        .indices()
        .filter_map(|i| tab.entries.get(i))
        .map(|e| (Rc::from(e.name.as_str()), Value::from(true)))
        .collect();
    let focus = tab.selection.focus().map_or(0.0, |f| (f + 1) as f64);
    let summary = selection_summary(&a, side, i);
    a.out.sides[side].sel.set(Value::record([
        ("ids", Value::record(ids)),
        ("count", Value::from(tab.selection.len() as f64)),
        ("focus", Value::from(focus)),
        ("files", Value::from(summary.files as f64)),
        ("folders", Value::from(summary.folders as f64)),
        ("size", summary.size.map_or(Value::from(""), |b| Value::from(pane_fs::format_size(b).as_str()))),
    ]));
    a.out.sides[side].status.set(status_value(&a, side, i));
    let active = side == a.side;
    drop(a);
    if active {
        update_preview(app);
        refresh_clipboard(app);
    }
}

/// How many files and folders are selected, and their total size (in a
/// folder: the files', with the folders' once every one is measured).
struct SelectionSummary {
    files: usize,
    folders: usize,
    size: Option<u64>,
}

fn selection_summary(a: &App, side: usize, index: usize) -> SelectionSummary {
    let tab = &a.tabs[index];
    let selected: Vec<&Entry> = tab.selection.indices().filter_map(|i| tab.entries.get(i)).collect();
    let files: Vec<&&Entry> = selected.iter().filter(|e| !e.is_dir).collect();
    let file_bytes: u64 = files.iter().map(|e| e.size).sum();
    let size = match &tab.history.current {
        Location::Folder(dir) => {
            let folder_bytes: Option<u64> =
                selected.iter().filter(|e| e.is_dir).map(|e| a.sizes[side].bytes_of(dir, &e.name)).sum();
            match folder_bytes {
                Some(b) if !selected.is_empty() => Some(file_bytes + b),
                // A folder not measured yet: the files alone, as before.
                _ => (!files.is_empty()).then_some(file_bytes),
            }
        }
        _ => None,
    };
    SelectionSummary { files: files.len(), folders: selected.len() - files.len(), size }
}

/// Publishes how many files are on the clipboard, when it has changed since
/// it was last read (any app may change it: checked as the selection
/// changes, after copy and cut, and when the window comes to the front).
pub fn refresh_clipboard(app: &AppRef) {
    let seq = pane_shell::clipboard::sequence();
    if std::mem::replace(&mut app.borrow_mut().clip_seq, seq) == seq {
        return;
    }
    let (count, cut) = pane_shell::clipboard::get_files(pane_shell::active_window().0 as isize)
        .map_or((0, false), |(files, cut)| (files.len(), cut));
    app.borrow().out.clipboard.set(Value::record([
        ("count", Value::from(count as f64)),
        ("cut", Value::from(cut)),
    ]));
}

/// Shows the selection in the preview pane or Quick Look, if one is open:
/// one item, or how many are selected.
fn update_preview(app: &AppRef) {
    let a = app.borrow();
    if !a.settings.preview_pane && !a.quick {
        a.preview.clear();
        return;
    }
    let tab = a.tab();
    let target = match tab.selection.len() {
        0 => preview::Target::Nothing,
        1 => {
            let i = tab.selection.indices().next().expect("one selected");
            match preview_item(tab, i) {
                // The pane shows the large icon while loading, and for files
                // without a picture or text: the list may only have the small.
                Some(item) => {
                    a.icons.request(&item.icon, &item.path, Size::Large);
                    preview::Target::Item(item)
                }
                None => preview::Target::Nothing,
            }
        }
        n => preview::Target::Many(n),
    };
    a.preview.show(target, a.settings.preview_max_kb, a.quick);
}

fn preview_item(tab: &Tab, i: usize) -> Option<preview::Item> {
    let entry = tab.entries.get(i)?;
    let path = match &tab.history.current {
        Location::Folder(dir) | Location::Search { root: dir, .. } => dir.join(&entry.name),
        Location::ThisPc => tab.roots.get(i)?.clone(),
        Location::Overview | Location::RecycleBin => return None,
    };
    let Value::List(rows) = &tab.rows else { return None };
    let row = rows.get(i)?;
    let text = |name: &str| match row.field(name) {
        Some(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    };
    Some(preview::Item {
        name: text("name"),
        dir: entry.is_dir,
        kind: text("kind"),
        size: text("size"),
        date: text("date"),
        icon: text("icon"),
        picture: !text("thumb").is_empty(),
        modified: entry.modified,
        path,
    })
}

/// The footer's selection cell: `{ items, selected, size }` ("14 items",
/// "3 selected", "13 KB"; "" when not shown).
fn status_value(a: &App, side: usize, index: usize) -> Value {
    let tab = &a.tabs[index];
    let n = tab.entries.len();
    let items = match (&tab.history.current, tab.loading) {
        (Location::Search { .. }, true) => format!("Searching… {n} found"),
        (Location::Search { .. }, false) if n == 1 => "1 result".to_string(),
        (Location::Search { .. }, false) => format!("{n} results"),
        // Filtered: how many of the whole listing show.
        _ if tab.full.is_some() => format!("{n} of {} items", tab.all_entries().len()),
        _ if n == 1 => "1 item".to_string(),
        _ => format!("{n} items"),
    };
    let selected = tab.selection.len();
    let (selected_text, size) = if selected == 0 {
        (String::new(), String::new())
    } else {
        (format!("{selected} selected"), selection_summary(a, side, index).size.map(pane_fs::format_size).unwrap_or_default())
    };
    Value::record([
        ("items", Value::from(items.as_str())),
        ("selected", Value::from(selected_text.as_str())),
        ("size", Value::from(size.as_str())),
    ])
}

/// "352 of 476 GB used" (one unit when both share it), else
/// "820 MB of 1.5 GB used".
fn used_of(used: u64, total: u64) -> String {
    let (u, t) = (pane_fs::format_size(used), pane_fs::format_size(total));
    match (u.rsplit_once(' '), t.rsplit_once(' ')) {
        (Some((un, uu)), Some((_, tu))) if uu == tu => format!("{un} of {t} used"),
        _ => format!("{u} of {t} used"),
    }
}

/// How full a drive is, 0..1, in thousandths: free space moves by a few
/// bytes all the time, and the sidebar's drives are read again every 15 s.
/// Rounded, a reading that changes nothing visible publishes nothing, so
/// the meters don't animate (and the window doesn't draw) while idle.
fn used_share(used: u64, total: u64) -> f64 {
    if total == 0 {
        return 0.0;
    }
    (used as f64 / total as f64 * 1000.0).round() / 1000.0
}

// ---------------------------------------------------------------- helpers

pub fn start_location(settings: &Settings, home: &Path) -> Location {
    match settings.start_folder.as_str() {
        "overview" => Location::Overview,
        "home" => Location::Folder(home.to_path_buf()),
        "this_pc" => Location::ThisPc,
        "downloads" => {
            let d = home.join("Downloads");
            Location::Folder(if d.is_dir() { d } else { home.to_path_buf() })
        }
        path if Path::new(path).is_dir() => Location::Folder(PathBuf::from(path)),
        _ => Location::Folder(home.to_path_buf()),
    }
}

fn empty_list() -> Value {
    Value::List(Rc::from(Vec::new()))
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64)
}

/// serde_json to a script value (settings go to the UI this way).
pub fn json_to_value(v: &serde_json::Value) -> Value {
    match v {
        serde_json::Value::Null => Value::Nil,
        serde_json::Value::Bool(b) => Value::from(*b),
        serde_json::Value::Number(n) => Value::from(n.as_f64().unwrap_or(0.0)),
        serde_json::Value::String(s) => Value::from(s.as_str()),
        serde_json::Value::Array(a) => Value::List(a.iter().map(json_to_value).collect::<Vec<_>>().into()),
        serde_json::Value::Object(m) => {
            Value::record(m.iter().map(|(k, v)| (k.as_str(), json_to_value(v))).collect::<Vec<_>>())
        }
    }
}

/// A script value to serde_json; whole numbers become integers so they fit
/// integer settings.
pub fn value_to_json(v: &Value) -> serde_json::Value {
    match v {
        Value::Bool(b) => serde_json::Value::Bool(*b),
        Value::Num(n) if n.fract() == 0.0 && n.abs() < 9.0e15 => serde_json::json!(*n as i64),
        Value::Num(n) => serde_json::json!(*n),
        Value::Str(s) => serde_json::Value::String(s.to_string()),
        Value::List(items) => serde_json::Value::Array(items.iter().map(value_to_json).collect()),
        Value::Map(fields) => serde_json::Value::Object(
            fields.iter().map(|(k, v)| (k.to_string(), value_to_json(v))).collect(),
        ),
        _ => serde_json::Value::Null,
    }
}

// ---------------------------------------------------------------- search

/// Searches the active tab's folder (or the folder its results came from)
/// for `query`, showing the results in the tab. An empty query leaves the
/// results.
pub fn search(app: &AppRef, query: &str) {
    let (root, current) = {
        let a = app.borrow();
        let current = a.tab().history.current.clone();
        (current.folder().map(Path::to_path_buf), current)
    };
    let Some(root) = root else { return };
    let query = query.trim();
    if query.is_empty() {
        if matches!(current, Location::Search { .. }) {
            navigate(app, Location::Folder(root));
        }
        return;
    }
    navigate(app, Location::Search { root, query: query.to_string() });
}

/// What's typed in the search box, as it's typed: the folder (or the
/// Recycle Bin) on screen shows only the items whose names hold it. Enter
/// then searches the subfolders too (`search`).
pub fn filter(app: &AppRef, text: &str) {
    {
        let mut a = app.borrow_mut();
        let tab = a.tab_mut();
        if !matches!(tab.history.current, Location::Folder(_) | Location::RecycleBin) || tab.filter == text {
            return;
        }
        tab.filter = text.to_string();
        if tab.loading {
            // The listing in flight is filtered as it lands.
            return;
        }
        show_filtered(tab);
    }
    let side = app.borrow().side;
    publish_rows(app, side);
}

/// Runs tab `index`'s search, streaming matches into it as they're found.
fn start_search(app: &AppRef, index: usize, generation: u64, tab_id: u64, root: PathBuf, query: String, list: ListOptions) {
    let (opts, cancel) = {
        let mut a = app.borrow_mut();
        let opts = search::Options {
            case_sensitive: a.settings.search_case_sensitive,
            whole_name: a.settings.search_whole_name,
            hidden: a.settings.search_hidden,
            max_depth: a.settings.search_max_depth,
            instant_drives: a.settings.search_instant_drives,
        };
        let cancel: search::Cancel = Default::default();
        let tab = &mut a.tabs[index];
        tab.search = Some(cancel.clone());
        tab.entries.clear();
        tab.roots.clear();
        tab.rows = empty_list();
        tab.error = None;
        (opts, cancel)
    };
    let side = app.borrow().shown(index);
    if let Some(side) = side {
        publish_rows(app, side);
    }
    let (tx, mut rx) = unbounded::<search::Event>();
    {
        let (root, query) = (root.clone(), query.clone());
        std::thread::spawn(move || {
            search::run(&root, &query, &opts, &cancel, |event| tx.unbounded_send(event).is_ok());
        });
    }
    let app = app.clone();
    let tasks = app.borrow().tasks.clone();
    let started = Instant::now();
    tasks.spawn(async move {
        let mut rows: Vec<Value> = Vec::new();
        while let Some(event) = rx.next().await {
            let Some(index) = app.borrow().tabs.iter().position(|t| t.id == tab_id) else { return };
            if app.borrow().tabs[index].generation != generation {
                return;
            }
            let done = matches!(event, search::Event::Done { .. });
            {
                let mut a = app.borrow_mut();
                let size = icon_size(&a.tabs[index].view);
                match event {
                    search::Event::Found(batch) => {
                        let texts: Vec<RowText> =
                            batch.iter().map(|e| row_text(e, &root, &list, true)).collect();
                        let keys: Vec<String> = texts.iter().map(|t| t.icon.clone()).collect();
                        a.icons.request_entries(&root, &batch, &keys, size);
                        rows.extend(texts.iter().map(RowText::value));
                        let tab = &mut a.tabs[index];
                        tab.entries.extend(batch);
                        tab.rows = Value::List(Rc::from(rows.clone()));
                    }
                    search::Event::Done { folders } => {
                        // Finished: sort as the tab sorts, keeping the selection.
                        let tab = &mut a.tabs[index];
                        let old: Vec<String> = tab.entries.iter().map(|e| e.name.clone()).collect();
                        // By the file's own name (then where it is), not by
                        // its path: "file name\u{1}sub\file name" while sorting.
                        for e in &mut tab.entries {
                            let file = e.name.rsplit('\\').next().unwrap_or(&e.name).to_string();
                            e.name = format!("{file}\u{1}{}", e.name);
                        }
                        pane_fs::sort_entries(&mut tab.entries, list.sort);
                        for e in &mut tab.entries {
                            if let Some((_, path)) = e.name.split_once('\u{1}') {
                                e.name = path.to_string();
                            }
                        }
                        let new: Vec<&str> = tab.entries.iter().map(|e| e.name.as_str()).collect();
                        tab.selection = tab.selection.remap(&old, &new);
                        rows = tab
                            .entries
                            .iter()
                            .map(|e| row_text(e, &root, &list, true).value())
                            .collect();
                        tab.rows = Value::List(Rc::from(rows.clone()));
                        tab.loading = false;
                        tab.search = None;
                        eprintln!(
                            "[pane] search {query:?} in {}: {} found in {folders} folders, {:.0} ms",
                            root.display(),
                            tab.entries.len(),
                            started.elapsed().as_secs_f64() * 1e3
                        );
                    }
                }
            }
            let side = app.borrow().shown(index);
            if let Some(side) = side {
                publish_rows(&app, side);
                if done {
                    publish_nav(&app, side);
                }
            }
            if done {
                publish_tabs(&app);
                return;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_read_as_words() {
        assert_eq!(kind_name("md", "README.md"), "Markdown");
        assert_eq!(kind_name("lock", "Cargo.lock"), "Lockfile");
        assert_eq!(kind_name("", "LICENSE"), "License");
        assert_eq!(kind_name("", ".gitignore"), "Git file");
        assert_eq!(kind_name("", "notes"), "File");
        assert_eq!(kind_name("xyz", "a.xyz"), "XYZ file");
        assert_eq!(kind_name("29c7101d5650", "a.tmp.29c7101d5650"), "File");
    }

    #[test]
    fn used_share_ignores_small_changes() {
        const GB: u64 = 1 << 30;
        assert_eq!(used_share(0, 0), 0.0);
        assert_eq!(used_share(300 * GB, 476 * GB), 0.63);
        // A few megabytes written meanwhile: the same share.
        assert_eq!(used_share(300 * GB + (5 << 20), 476 * GB), 0.63);
        assert_eq!(used_share(476 * GB, 476 * GB), 1.0);
    }

    #[test]
    fn used_of_shares_a_unit() {
        const GB: u64 = 1 << 30;
        assert_eq!(used_of(352 * GB, 476 * GB), "352 of 476 GB used");
        assert_eq!(used_of(820 << 20, 3 * GB / 2), "820 MB of 1.5 GB used");
    }
}

#[cfg(test)]
mod filter_tests {
    use super::*;

    fn entry(name: &str) -> Entry {
        Entry { name: name.into(), is_dir: false, size: 0, modified: 0, hidden: false, system: false }
    }

    #[test]
    fn matches_every_word_in_any_case() {
        assert!(filter_matches("Annual Report 2026.pdf", "report"));
        assert!(filter_matches("Annual Report 2026.pdf", "2026 annual"));
        assert!(!filter_matches("Annual Report 2026.pdf", "report 2025"));
        assert!(filter_matches("photo.JPG", "*.jpg"));
        assert!(!filter_matches("photo.png", "*.jpg"));
        // A search result: its own name, not the folders above it.
        assert!(!filter_matches(r"work\notes.txt", "work"));
        // A recycled item: the name it had, not the bin's path.
        assert!(!filter_matches("notes.txt\u{1}C:\\$Recycle.Bin\\S-1\\$RAB.txt", "recycle"));
        assert!(filter_matches("notes.txt\u{1}C:\\$Recycle.Bin\\S-1\\$RAB.txt", "notes"));
    }

    #[test]
    fn a_filter_shows_part_and_gives_back_the_whole() {
        let mut tab = Tab::new(1, Location::Folder(PathBuf::from(r"C:\x")), "details");
        tab.entries = ["apple.txt", "banana.txt", "cherry.txt"].map(entry).to_vec();
        tab.rows = Value::List(Rc::from(["a", "b", "c"].map(Value::from).to_vec()));
        tab.selection.click(1, false, false); // banana

        tab.filter = "an".into();
        show_filtered(&mut tab);
        let names: Vec<&str> = tab.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["banana.txt"]);
        assert_eq!(tab.all_entries().len(), 3);
        assert_eq!(tab.selection.indices().collect::<Vec<_>>(), [0], "banana stays selected");

        tab.filter = "zzz".into();
        show_filtered(&mut tab);
        assert!(tab.entries.is_empty());

        tab.filter.clear();
        show_filtered(&mut tab);
        assert_eq!(tab.entries.len(), 3);
        assert!(tab.full.is_none());
        let Value::List(rows) = &tab.rows else { panic!() };
        assert_eq!(rows.len(), 3);
    }
}
