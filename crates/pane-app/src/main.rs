//! Pane: the window, the Luau UI host, and the actions the UI calls.
//! State and logic live in `app`; this file wires them together.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about;
mod app;
mod bin;
mod changelog;
mod icons;
mod nav;
mod ops;
mod preview;
mod pretty;
mod search;
mod selection;
mod session;
mod service;
mod settings;
mod sizes;
mod storage;
mod thumbs;
mod undo;
mod updates;
mod windows;

use std::path::{Path, PathBuf};
use std::time::Duration;

use pane_fs::SortKey;
use zgx_desktop::{Application, Titlebar, WindowOptions};
use zgx_script::{ScriptHost, Value};

use crate::app::AppRef;
use crate::nav::Location;
use crate::selection::Move;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // The uninstaller: give folders back to what had them before Pane.
    if std::env::args_os().nth(1).is_some_and(|a| a == "--restore-file-manager") {
        std::process::exit(about::restore_from_command_line());
    }
    let start = std::env::args_os().nth(1).map(PathBuf::from).filter(|p| p.is_dir());
    // A release build has no console: its messages go to the log file
    // (Settings, Advanced, "Log file"). A debug build keeps the console.
    #[cfg(not(debug_assertions))]
    pane_shell::log_to_file(&app::log_path());

    let mut application = Application::new();
    // Geist Mono (SIL OFL, assets/fonts) for readouts, paths and numbers.
    for bytes in [
        &include_bytes!("../../../assets/fonts/GeistMono-Regular.ttf")[..],
        &include_bytes!("../../../assets/fonts/GeistMono-Medium.ttf")[..],
        &include_bytes!("../../../assets/fonts/GeistMono-SemiBold.ttf")[..],
    ] {
        match zgx_desktop::FontData::new(bytes) {
            Ok(font) => application = application.font(font),
            Err(e) => eprintln!("bundled font failed to load: {e}"),
        }
    }
    application
        .window(WindowOptions {
            title: "Pane".into(),
            width: 1240.,
            height: 780.,
            min_size: Some((720., 460.)),
            titlebar: Titlebar::Inset,
            frame_autosave: Some("main".into()),
            ..Default::default()
        })
        .run(move |cx| {
            pane_shell::init_com();
            let host = script_host(&cx.ui.runtime).app_id("pane");
            // `ui.window.titlebar_area` / `controls`: the tab strip stays clear
            // of Windows' caption buttons under the inset title bar.
            host.window_chrome(cx.window_info.titlebar_area.clone(), cx.window_info.controls.clone());
            host.window_state(&cx.ui);
            host.window_size(cx.viewport.clone());

            let app = app::App::start(&host, &cx.tasks, start.clone());
            let storage = storage::Storage::start(&host, &cx.tasks);
            let ops = ops::Ops::start(&host, &cx.tasks);
            let updates = updates::start(&host, &cx.tasks, &app);
            {
                let (u, a) = (updates.clone(), app.clone());
                host.action("update_check", move |_| updates::check(&u, &a, true));
                let u = updates.clone();
                host.action("update_open", move |_| updates::open(&u));
                let u = updates.clone();
                host.action("update_download", move |_| updates::download(&u));
                let (u, w) = (updates.clone(), cx.window.clone());
                host.action("update_install", move |_| updates::install(&u, &w));
                let u = updates.clone();
                host.action("update_retry", move |_| updates::reset_error(&u));
                let (u, a) = (updates.clone(), app.clone());
                host.action("update_dismiss", move |_| updates::dismiss(&u, &a));
            }
            register_actions(&host, &app, cx.window.clone());
            register_about_actions(&host);
            {
                let (a, h) = (app.clone(), host.clone());
                host.action("clear_caches", move |_| app::clear_caches(&a, &h));
            }
            register_storage_actions(&host, &app, &storage, &ops);
            register_ops_actions(&host, &app, &ops);

            if let Err(e) = host.reload() {
                eprintln!("script error: {e}");
            }
            cx.tasks.spawn(host.watch(Duration::from_millis(250)));
            // The Settings window (ui/settings.luau declares it).
            let dress = {
                let a = app.clone();
                move || app::dress_windows(&a)
            };
            let follow = windows::follow(&host, cx, dress.clone());
            cx.tasks.spawn(windows::dress_when_made(dress.clone()));
            // Files copied in another app: "Paste N items" when Pane comes back.
            let clipboard_watch = {
                let (a, active, runtime) = (app.clone(), cx.ui.observe_window_active(), cx.ui.runtime.clone());
                cx.ui.runtime.effect(move || {
                    if active.get() {
                        dress();
                        runtime.untracked(|| app::refresh_clipboard(&a));
                    }
                })
            };
            cx.render(host.view());
            cx.on_closed(move || {
                drop(follow);
                drop(clipboard_watch);
                app::save_now(&app);
                host.save();
            });
        })
}

fn register_actions(host: &ScriptHost, app: &AppRef, window: zgx_desktop::WindowHandle) {
    // A helper: register `name` with a closure given the app and the argument.
    let on = |name: &str, f: fn(&AppRef, &Value)| {
        let app = app.clone();
        host.action(name, move |arg| f(&app, &arg));
    };

    // Navigation
    on("back", |a, _| app::back(a));
    on("forward", |a, _| app::forward(a));
    on("up", |a, _| app::up(a));
    on("refresh", |a, _| app::refresh(a));
    on("navigate", |a, arg| {
        if let Some(s) = str_arg(arg) {
            app::navigate(a, Location::from_ui(s));
        }
    });
    on("navigate_new_tab", |a, arg| {
        if let Some(s) = str_arg(arg) {
            app::new_tab_at(a, Location::from_ui(s), false);
        }
    });
    on("address", |a, arg| {
        if let Some(s) = str_arg(arg) {
            app::go_to_address(a, s);
        }
    });
    on("open", |a, arg| {
        if let Some(i) = index_arg(arg) {
            app::open_row(a, i, false);
        }
    });
    on("open_new_tab", |a, arg| {
        if let Some(i) = index_arg(arg) {
            app::open_row(a, i, true);
        }
    });
    on("open_selection", |a, _| app::open_selection(a));

    // Tabs
    on("new_tab", |a, _| app::new_tab(a));
    on("switch_tab", |a, arg| {
        if let Some(i) = index_arg(arg) {
            app::switch_tab(a, i);
        }
    });
    // The tab strip's own menu, and Ctrl+Shift+T. { index } from 1.
    on("reopen_tab", |a, _| app::reopen_closed_tab(a));
    on("duplicate_tab", |a, arg| {
        let i = index_arg(arg).unwrap_or_else(|| a.borrow().active);
        app::duplicate_tab(a, i);
    });
    on("close_other_tabs", |a, arg| {
        let i = index_arg(arg).unwrap_or_else(|| a.borrow().active);
        app::close_other_tabs(a, i, false);
    });
    on("close_tabs_right", |a, arg| {
        let i = index_arg(arg).unwrap_or_else(|| a.borrow().active);
        app::close_other_tabs(a, i, true);
    });
    // Ctrl+N: another Pane window at the folder on screen.
    on("new_window", |a, _| {
        let folder = a.borrow().tab().history.current.folder().map(Path::to_path_buf);
        let Ok(exe) = std::env::current_exe() else { return };
        let mut cmd = std::process::Command::new(exe);
        if let Some(f) = folder.filter(|f| pane_fs::zip::split(f).is_none()) {
            cmd.arg(f);
        }
        if cmd.spawn().is_err() {
            a.borrow().toast("Couldn't open another window.");
        }
    });
    // Split view: open or close it, go to a side (1 or 2), close a side.
    on("toggle_split", |a, _| app::toggle_split(a));
    on("focus_side", |a, arg| {
        if let Some(side) = index_arg(arg).filter(|s| *s < 2) {
            app::focus_side(a, side);
        }
    });
    on("close_side", |a, arg| {
        if let Some(side) = index_arg(arg).filter(|s| *s < 2) {
            app::close_side(a, side);
        }
    });
    on("quick_look", |a, arg| app::quick_look(a, matches!(arg, Value::Bool(true))));
    on("next_tab", |a, _| app::cycle_tab(a, 1));
    on("prev_tab", |a, _| app::cycle_tab(a, -1));
    {
        let (app, window) = (app.clone(), window.clone());
        host.action("close_tab", move |arg| {
            let i = index_arg(&arg).unwrap_or_else(|| app.borrow().active);
            if !app::close_tab(&app, i) {
                window.close();
            }
        });
    }

    // Selection: { index, ctrl, shift }
    on("click", |a, arg| {
        if let Some(i) = arg.field("index").and_then(index_arg) {
            app::click(a, i, flag(arg, "ctrl"), flag(arg, "shift"));
        }
    });
    on("select_all", |a, _| app::select_all(a));
    on("invert_selection", |a, _| app::invert_selection(a));
    on("select_none", |a, _| app::select_none(a));
    // Drag-select: { keep } to start, { ranges = { {from, to}, ... } } (rows
    // from 1) as it moves, nothing at the end.
    on("marquee_begin", |a, arg| app::marquee_begin(a, flag(arg, "keep")));
    on("marquee", |a, arg| {
        let ranges: Vec<(usize, usize)> = match arg.field("ranges") {
            Some(Value::List(items)) => items
                .iter()
                .filter_map(|r| match r {
                    Value::List(p) if p.len() == 2 => Some((index_arg(&p[0])?, index_arg(&p[1])?)),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        app::marquee(a, &ranges);
    });
    on("marquee_end", |a, _| app::marquee_end(a));
    on("move", |a, arg| {
        let by = match arg.field("key").and_then(str_arg) {
            Some("ArrowUp") => Move::Up,
            Some("ArrowDown") => Move::Down,
            Some("PageUp") => Move::PageUp,
            Some("PageDown") => Move::PageDown,
            Some("Home") => Move::Home,
            Some("End") => Move::End,
            _ => return,
        };
        let page = arg.field("page").and_then(num_arg).unwrap_or(10.0) as usize;
        app::move_focus(a, by, flag(arg, "shift"), page);
    });
    // Thumbnails: the grid's cells say which they show, as a list of names.
    on("thumbs_show", |a, arg| a.borrow().thumbs.show(&str_list(arg)));
    on("thumbs_hide", |a, arg| a.borrow().thumbs.hide(&str_list(arg)));
    on("search", |a, arg| {
        if let Some(q) = str_arg(arg) {
            app::search(a, q);
        }
    });
    on("filter", |a, arg| app::filter(a, str_arg(arg).unwrap_or("")));
    on("jump", |a, arg| {
        if let Some(s) = str_arg(arg) {
            app::jump(a, s);
        }
    });


    // Sort and view
    on("sort", |a, arg| {
        let key = match str_arg(arg) {
            Some("name") => SortKey::Name,
            Some("date") => SortKey::Modified,
            Some("type") => SortKey::Type,
            Some("size") => SortKey::Size,
            _ => return,
        };
        app::sort_by(a, key);
    });
    on("set_view", |a, arg| {
        if let Some(v) = str_arg(arg) {
            app::set_view(a, v);
        }
    });

    // Settings: { key, value } / { keys = {...} } (none: all)
    on("set_setting", |a, arg| {
        if let (Some(key), Some(value)) = (arg.field("key").and_then(str_arg), arg.field("value")) {
            app::set_setting(a, key, app::value_to_json(value));
        }
    });
    on("reset_settings", |a, arg| {
        let keys: Vec<String> = match arg.field("keys") {
            Some(Value::List(items)) => items.iter().filter_map(str_arg).map(String::from).collect(),
            _ => Vec::new(),
        };
        let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
        app::reset_settings(a, &refs);
    });
    on("open_settings_folder", |a, _| app::open_settings_folder(a));
    on("open_log", |_, _| app::open_log());
    on("export_settings", |a, arg| {
        if let Some(p) = str_arg(arg) {
            app::export_settings(a, std::path::Path::new(p));
        }
    });
    on("import_settings", |a, arg| {
        if let Some(p) = str_arg(arg) {
            app::import_settings(a, std::path::Path::new(p));
        }
    });
    on("pin", |a, arg| {
        if let Some(s) = str_arg(arg) {
            app::pin(a, s);
        }
    });
    on("unpin", |a, arg| {
        if let Some(s) = str_arg(arg) {
            app::unpin(a, s);
        }
    });
    on("pin_current", |a, _| {
        let loc = a.borrow().tab().history.current.clone();
        if let Location::Folder(p) = loc {
            app::pin(a, &p.display().to_string());
        }
    });
}

/// The About dialog: refresh its facts, the default file manager, links.
fn register_about_actions(host: &ScriptHost) {
    let about = about::start(host);
    let a = about.clone();
    host.action("about_refresh", move |_| about::publish(&a));
    let a = about.clone();
    host.action("set_default_fm", move |arg| about::set_default(&a, matches!(arg, Value::Bool(true))));
    // Only Pane's own pages: the script names one, never a URL.
    host.action("open_link", |arg| {
        let page = match str_arg(&arg) {
            Some("repo") => "",
            Some("issues") => "/issues",
            Some("releases") => "/releases",
            Some("license") => "/blob/main/LICENSE",
            _ => return,
        };
        let url = format!("https://github.com/{}{page}", updates::REPO);
        pane_shell::open_path(pane_shell::active_window(), std::path::Path::new(&url));
    });
}

/// The Overview's actions.
/// File operations, the clipboard, and the shell's menus.
fn register_ops_actions(host: &ScriptHost, app: &AppRef, ops: &ops::OpsRef) {
    let on = |name: &str, f: fn(&AppRef, &ops::OpsRef, &Value)| {
        let (app, ops) = (app.clone(), ops.clone());
        host.action(name, move |arg| f(&app, &ops, &arg));
    };
    on("copy", |a, o, _| ops::copy(o, a, false));
    on("cut", |a, o, _| ops::copy(o, a, true));
    on("paste", |a, o, _| ops::paste(o, a));
    // The menu's "Paste into folder": the folder at the index.
    on("paste_into", |a, o, arg| {
        let Some(i) = index_arg(arg) else { return };
        if app::showing_zip(a) {
            return;
        }
        let dest = {
            let app = a.borrow();
            let tab = app.tab();
            match (&tab.history.current, tab.entries.get(i)) {
                (Location::Folder(_) | Location::Search { .. }, Some(e)) if e.is_dir => tab.path_of(i),
                _ => None,
            }
        };
        if let Some(dest) = dest {
            ops::paste_to(o, a, dest);
        }
    });
    on("undo", |a, o, _| ops::undo(o, a));
    // The selection to the other side of a split: true copies, else moves.
    on("to_other_side", |a, o, arg| ops::to_other_side(o, a, matches!(arg, Value::Bool(true))));
    // { permanent, confirmed }
    on("delete", |a, o, arg| ops::delete(o, a, flag(arg, "permanent"), flag(arg, "confirmed")));
    // { index, name }
    on("rename", |a, o, arg| {
        if let (Some(i), Some(name)) = (arg.field("index").and_then(index_arg), arg.field("name").and_then(str_arg)) {
            ops::rename(o, a, i, name);
        }
    });
    on("start_rename", |a, o, _| {
        let name = {
            let app = a.borrow();
            let tab = app.tab();
            tab.selection.focus().or_else(|| tab.selection.indices().next()).and_then(|i| tab.entries.get(i)).map(|e| e.name.clone())
        };
        if let Some(name) = name {
            ops::request_rename(o, &name);
        }
    });
    on("new_folder", |a, o, _| ops::new_folder(o, a));
    // The New menu: "text" or "markdown".
    on("new_file", |a, o, arg| {
        if let Some(kind) = str_arg(arg) {
            ops::new_file(o, a, kind);
        }
    });
    // The footer's operations: { id, paused }, an id, nothing.
    on("op_pause", |_, o, arg| {
        if let Some(id) = arg.field("id").and_then(num_arg) {
            ops::set_paused(o, id as u64, flag(arg, "paused"));
        }
    });
    on("op_cancel", |_, o, arg| {
        if let Some(id) = num_arg(arg) {
            ops::cancel(o, id as u64);
        }
    });
    on("ops_clear", |_, o, _| ops::clear_finished(o));
    // { paths = { ... }, target, copy }: files dropped on a folder.
    on("drop", |a, o, arg| {
        let paths: Vec<PathBuf> = match arg.field("paths") {
            Some(Value::List(items)) => items.iter().filter_map(str_arg).map(PathBuf::from).collect(),
            _ => Vec::new(),
        };
        let target = match arg.field("target").and_then(str_arg) {
            Some(t) => PathBuf::from(t),
            None => match &a.borrow().tab().history.current {
                Location::Folder(p) => p.clone(),
                _ => return,
            },
        };
        ops::drop_files(o, a, paths, target, flag(arg, "copy"));
    });
    // The sidebar's Recycle Bin: opened in File Explorer, and files dropped
    // on it ({ paths }) go there, as Delete sends them.
    // In the Recycle Bin: put the selection back, or delete it for good
    // (after the UI asked).
    on("restore", |a, _, _| ops::restore(a));
    on("purge", |a, o, _| ops::purge(o, a));
    on("open_recycle_bin", |a, _, _| {
        if !pane_shell::open_recycle_bin() {
            a.borrow().toast("File Explorer couldn't open the Recycle Bin.");
        }
    });
    on("recycle", |a, o, arg| {
        let paths: Vec<PathBuf> = match arg.field("paths") {
            Some(Value::List(items)) => items.iter().filter_map(str_arg).map(PathBuf::from).collect(),
            _ => Vec::new(),
        };
        ops::recycle(o, a, paths);
    });
    // Pane's own right-click menu (views.luau): the row right-clicked is
    // selected first (kept with the rest when it is part of the selection),
    // and the menu acts on the selection.
    on("menu_select", |a, _, arg| {
        if let Some(i) = index_arg(arg) {
            app::ensure_selected(a, i);
        }
    });
    // Windows' Properties for the selection, or the folder when nothing
    // is selected (Alt+Enter); Open with for one file.
    on("properties", |a, _, _| shell_verb(a, "properties", true));
    on("open_with", |a, _, _| shell_verb(a, "openas", false));
    // A terminal in the folder selected, or the one on screen.
    on("open_terminal", |a, _, _| {
        let folder = {
            let app = a.borrow();
            let tab = app.tab();
            let picked = tab.selected_paths();
            match picked.as_slice() {
                [one] if one.is_dir() => Some(one.clone()),
                _ => tab.history.current.folder().map(Path::to_path_buf),
            }
        };
        let Some(folder) = folder.filter(|f| f.is_dir()) else { return };
        if !open_terminal(&folder) {
            a.borrow().toast("Couldn't open a terminal there.");
        }
    });
    // A search result's own folder, with it selected. { index } from 1.
    on("open_location", |a, _, arg| {
        if let Some(i) = index_arg(arg) {
            app::open_location(a, i);
        }
    });
    // The selection's full paths on the clipboard as text, one per line.
    on("copy_path", |a, _, _| {
        let paths = a.borrow().tab().selected_paths();
        if paths.is_empty() {
            return;
        }
        let text = paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\r\n");
        let hwnd = pane_shell::active_window().0 as isize;
        if !pane_shell::clipboard::set_text(hwnd, &text) {
            a.borrow().toast("Couldn't use the clipboard; another app may be holding it.");
        }
    });
    // "Show more options": Explorer's own menu for the selection, with the
    // entries other apps add (Open with, 7-Zip, Properties, …).
    on("shell_menu", |a, o, _| {
        // Inside a zip there is nothing on disk for the shell's menu; the
        // Recycle Bin's items have Pane's menu only.
        if app::showing_zip(a) || a.borrow().tab().history.current == Location::RecycleBin {
            return;
        }
        after_a_frame(a, o, |a, o| {
            let (paths, folder) = {
                let app = a.borrow();
                let tab = app.tab();
                (tab.selected_paths(), tab.history.current.clone())
            };
            match pane_shell::show_context_menu(pane_shell::active_window(), &paths) {
                Ok(pane_shell::MenuOutcome::Rename) => {
                    if let Some(name) = paths.first().and_then(|p| p.file_name()) {
                        ops::request_rename(o, &name.to_string_lossy());
                    }
                }
                Ok(pane_shell::MenuOutcome::Invoked(_)) if matches!(folder, Location::Folder(_)) => app::reload(a),
                Ok(_) => {}
                Err(e) => a.borrow().toast(&format!("The menu couldn't open: {e}")),
            }
        });
    });
    // "Show more options" on empty space: the folder's own shell menu.
    on("shell_background_menu", |a, o, _| {
        if !matches!(a.borrow().tab().history.current, Location::Folder(_)) || app::showing_zip(a) {
            return;
        }
        app::select_none(a);
        after_a_frame(a, o, |a, _| {
            let folder = match &a.borrow().tab().history.current {
                Location::Folder(p) => p.clone(),
                _ => return,
            };
            match pane_shell::show_background_menu(pane_shell::active_window(), &folder) {
                Ok(pane_shell::MenuOutcome::Invoked(_)) => app::reload(a),
                Ok(_) => {}
                Err(e) => a.borrow().toast(&format!("The menu couldn't open: {e}")),
            }
        });
    });
}

thread_local! {
    /// The newest menu asked for: an older one still waiting doesn't open.
    static MENU_ASKED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Runs `show` (which opens a shell menu) once the window has drawn the
/// selection it just got. The menu runs its own message loop and the
/// window doesn't repaint under it, so opened at once it would sit over
/// the old highlight.
fn after_a_frame(a: &AppRef, o: &ops::OpsRef, show: fn(&AppRef, &ops::OpsRef)) {
    let asked = MENU_ASKED.with(|m| {
        m.set(m.get() + 1);
        m.get()
    });
    let (a, o) = (a.clone(), o.clone());
    let tasks = a.borrow().tasks.clone();
    tasks.spawn(async move {
        zgx::timer::sleep(Duration::from_millis(40)).await;
        if MENU_ASKED.with(std::cell::Cell::get) == asked {
            show(&a, &o);
        }
    });
}

fn register_storage_actions(host: &ScriptHost, app: &AppRef, storage: &storage::StorageRef, ops: &ops::OpsRef) {
    let on = |name: &str, f: fn(&AppRef, &storage::StorageRef, &Value)| {
        let (app, storage) = (app.clone(), storage.clone());
        host.action(name, move |arg| f(&app, &storage, &arg));
    };
    on("storage_scan", |_, s, _| storage::rescan(s));
    on("storage_select", |_, s, arg| {
        if let Some(v) = str_arg(arg) {
            storage::select(s, v);
        }
    });
    on("storage_drill", |_, s, arg| storage::drill(s, str_arg(arg)));
    // A folder or file from the Overview: opens in a new tab (a file's folder).
    on("storage_open", |a, _, arg| {
        if let Some(p) = str_arg(arg) {
            open_in_new_tab(a, p);
        }
    });
    on("cleanup_review", |a, s, arg| {
        if let Some(target) = str_arg(arg).and_then(|id| storage::cleanup_target(s, id)) {
            open_in_new_tab(a, &target);
        }
    });
    on("enable_instant_scan", |_, s, _| storage::set_instant(s, true));
    on("remove_instant_scan", |_, s, _| storage::set_instant(s, false));
    // Temporary files, cleared for good after the UI confirmed.
    {
        let (app, storage, ops) = (app.clone(), storage.clone(), ops.clone());
        host.action("clean_temp", move |arg| {
            if !flag(&arg, "confirmed") {
                return;
            }
            let folders = storage::cleanup_folders(&storage, "temp");
            let s2 = storage.clone();
            ops::purge_contents(&ops, &app, folders, Box::new(move |_| storage::rescan(&s2)));
        });
    }
    on("empty_recycle_bin", |a, s, _| {
        if pane_shell::empty_recycle_bin(pane_shell::active_window()) {
            storage::recycle_bin_emptied(s);
            crate::bin::read(a);
            app::refresh_places(a);
            app::reload(a);
        }
    });
}

fn open_in_new_tab(app: &AppRef, path: &str) {
    let p = PathBuf::from(path);
    let folder = if p.is_dir() { Some(p) } else { p.parent().map(PathBuf::from) };
    if let Some(folder) = folder {
        app::new_tab_at(app, Location::Folder(folder), true);
    }
}

fn str_arg(v: &Value) -> Option<&str> {
    match v {
        Value::Str(s) => Some(s),
        _ => None,
    }
}

fn str_list(v: &Value) -> Vec<&str> {
    match v {
        Value::List(items) => items.iter().filter_map(str_arg).collect(),
        _ => Vec::new(),
    }
}

fn num_arg(v: &Value) -> Option<f64> {
    match v {
        Value::Num(n) => Some(*n),
        _ => None,
    }
}

/// Lua indexes from 1; Rust from 0.
fn index_arg(v: &Value) -> Option<usize> {
    num_arg(v).filter(|n| *n >= 1.0).map(|n| n as usize - 1)
}

fn flag(arg: &Value, name: &str) -> bool {
    matches!(arg.field(name), Some(Value::Bool(true)))
}

/// The Luau UI: beside the executable in a release, the source tree in development.
/// The interface. A release build carries it (build.rs compiles ui/ into
/// the exe); a debug build reads ui/ and reloads a script when it's saved.
#[cfg(not(debug_assertions))]
fn script_host(runtime: &zgx::reactive::Runtime) -> ScriptHost {
    static UI: zgx_script::Bundle = zgx_script::include_bundle!("ui");
    ScriptHost::bundled(runtime, &UI, "app.luau")
}

#[cfg(debug_assertions)]
fn script_host(runtime: &zgx::reactive::Runtime) -> ScriptHost {
    ScriptHost::new(runtime, ui_dir().join("app.luau"))
}

#[cfg(debug_assertions)]
fn ui_dir() -> PathBuf {
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("ui")))
        && dir.join("app.luau").exists()
    {
        return dir;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ui")
}

/// Runs a shell verb on the selection (`or_folder`: on the folder on screen
/// when nothing is selected). Not inside a zip or the Recycle Bin, whose
/// items aren't where the shell would look.
fn shell_verb(app: &AppRef, verb: &str, or_folder: bool) {
    if app::showing_zip(app) || app.borrow().tab().history.current == Location::RecycleBin {
        return;
    }
    let paths = {
        let a = app.borrow();
        let tab = a.tab();
        let mut paths = tab.selected_paths();
        if paths.is_empty() && or_folder {
            paths.extend(tab.history.current.folder().map(Path::to_path_buf));
        }
        paths
    };
    if let Err(e) = pane_shell::invoke_verb(pane_shell::active_window(), &paths, verb) {
        eprintln!("[pane] {verb}: {e}");
    }
}

/// Windows Terminal at `folder`, or PowerShell where Terminal isn't
/// installed. PowerShell goes through `start` so it gets a console of its
/// own rather than Pane's output handles (a debug run's log, say).
fn open_terminal(folder: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let wt = Command::new("wt.exe").arg("-d").arg(folder).spawn();
    wt.is_ok()
        || Command::new("cmd.exe")
            .args(["/c", "start", "", "powershell.exe"])
            .current_dir(folder)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .is_ok()
}
