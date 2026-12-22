<!-- What changed in each version, newest first. Pane carries this file and
shows it after an update (crates/pane-app/src/changelog.rs), so write it for
the people who use Pane. Each version is a "# number date" heading, a line
about it, then "## New", "## Changed", "## Fixed" with "- **Name.** What it
does." items. The same text makes the GitHub release's notes. A version above
the one being built isn't shown. -->

# 1.1.1 unreleased

Quick Look reads more kinds of files, and copes with very long lines.

## Changed
- **Easier to read.** Text and JSON wrap to the window in Quick Look and the preview pane, and JSON is laid out with one value a line.

## Fixed
- **WebP pictures** show in Quick Look, the preview pane and grid view, on any Windows. An animated one shows its first frame.
- Minified code and other files with very long lines show in the preview.

# 1.1.0 2026-12-22

Undo, two folders side by side, and a quick look inside files.

## New
- **Undo.** Ctrl+Z takes back the last move, copy, rename, delete to the Recycle Bin or new folder, up to 20 steps.
- **Split view.** Two folders side by side: the split button above the files, or Ctrl+\. Tab goes to the other side, F6 moves the selection there and Shift+F6 copies it. Dragging works too.
- **Quick Look.** Press Space to see a picture, text or code file large, without opening it. The arrow keys go through the folder, Space closes it.

# 1.0.0 2026-12-22

Pane in black and white, with everything redrawn in pixels and dither.

## New
- **A black and white Pane.** Pure black throughout, square corners and one typeface. Prefer black on white? Settings → Appearance → Theme.
- **Pixel icons.** Every icon is redrawn as dithered pixel art, with icons of their own for pictures, music, archives, code and more. They move when you point at them.
- **Dithered pictures.** Thumbnails and previews are drawn in black and white dots. Point at a preview to see its real colours, or switch it off in Settings → Appearance → Pictures.
- **Filter as you type.** The search box narrows the folder, or the Recycle Bin, at once. Enter searches the subfolders too.
- **A View menu** holds the layouts (Ctrl+Shift+1, 2 and 3) and everything you can show or hide.
- **More of Explorer.** Properties (Alt+Enter), Open with…, Open in Terminal, Invert selection (Ctrl+I) and New window (Ctrl+N).
- **More for tabs.** Right-click one to duplicate it or close the others, reopen a closed one with Ctrl+Shift+T, and drop files on a tab to put them in its folder.
- **What's new.** This window, after each update. Find it again in About Pane.

## Changed
- Storage categories are told apart by pattern instead of colour.
- Settings and About sit at the bottom of the sidebar.
- The accent colour, glow, corners and backdrop settings are gone.
- The preview pane makes way for file names in a narrow window.

## Fixed
- The Recycle Bin opens at once, and keeps itself up to date.
- A folder's item count and size change as its contents do.
- Fewer hitches while Pane starts.
- Error messages stay long enough to read.
- The Density setting works.

# 0.4.1 2026-11-27

A tidier top of the window: no more empty strip above the sidebar.

## Changed
- **The sidebar runs up to the navigation bar.** The row with New, Sort and the view switcher now sits over the folder view only, so the sidebar starts right under the address bar instead of below an empty strip.
- **The folder's name heads the view.** With nothing selected, that row shows the folder's name and how many items it holds (in search results, what you searched for). Select something and the selection and its commands take its place, as before.

# 0.4.0 2026-11-27

The Recycle Bin, inside Pane, and right-click menus that look like Pane.

## New
- **The Recycle Bin in Pane.** The sidebar's Recycle Bin opens in a tab. It shows each item's name, where it was deleted from, and when. **Restore** puts items back. If the name is taken, the restored item gets a number ("name (2)"), and a folder that's gone is made again. **Delete permanently** removes items for good, after asking. **Empty Recycle Bin** clears the whole bin. You can also drop files on the sidebar row or into the bin's view to delete them. "Open in File Explorer" is still in the row's right-click menu.
- **Pane's own right-click menus.** Right-clicking a file, a folder or empty space opens a menu in Pane's look, with each shortcut key shown beside its command:
  - **On items:** Open, Open in new tab, Cut, Copy, Copy path, Paste into folder, Rename, Delete, Pin to Quick access.
  - **On empty space:** View, Sort by, Paste, New, Select all, Refresh, Pin to Quick access.
  - **Show more options** opens Explorer's menu, with Open with, Properties and what other apps add.
- **Copy path** (Ctrl+Shift+C) puts the full paths of the selected items on the clipboard as text.
- The toolbar's and sidebar's menus have the same look.

## Fixed
- Double-clicking a row's date, kind or size to open a folder no longer starts a selection rectangle that follows the mouse afterwards.

# 0.3.0 2026-11-27

Selecting, sizing and searching, plus zip files.

## New
- **Drag to select.** Press on empty space and drag a rectangle over items to select them. In details view you can start anywhere on a row except its icon and name, as in Explorer. Hold Ctrl or Shift to add to what's already selected. The list scrolls when you drag past its top or bottom.
- **Resizable columns and preview pane.** Drag the line to the left of Date modified, Kind or Size, or the preview pane's left edge. Pane remembers the widths; double-click a line to put it back.
- **Item checkboxes.** Settings → Files & folders → **Item checkboxes**. Each item gets a box to click, and details view gets a select-all box in its header.
- **A New menu** beside New folder: Folder, Text document and Markdown document.
- **Instant search of whole drives.** A search started at a drive's top folder (C:\) uses the instant scan service. The first search reads the drive in a few seconds; searches right after it take a fraction of a second. You only see files your account can open, and nothing in other people's profiles. Settings → Search → **Instant search of whole drives**.
- **Zip files open as folders**, read-only. Opening a file inside one, or copying it, takes it out to a temporary folder first. You can't delete, rename or add files inside a zip yet.
- **Code previews in colour**: Rust, C, C++, C#, Java, JavaScript, TypeScript, Go, Python, PowerShell and shell, Lua, SQL, JSON, TOML, INI and YAML.
- **A log file** for bug reports: Settings → Advanced → **Log file**.

## Improved
- Sorting by Size puts folders in order once their sizes are measured.
- "Today" and "Yesterday" change at midnight without listing the folder again.
- A USB drive shows in the sidebar as soon as you plug it in.
- Long names without spaces wrap to two lines in grid view.

## Instant scan users: turn it on again
Updating Pane doesn't update the instant scan service, and whole-drive search needs the new one. Until you update it, Pane searches drives the slower way. To update it: in the toolbar's **More** menu choose **Turn off instant scan…**, then choose **Enable instant scan** on the Overview. Windows asks for permission each time.

# 0.2.1 2026-11-27

A fix for tabs.

## Fixed
- **Closing a tab before others.** Closing a tab to the left of other tabs could move the amber underline to the wrong tab and leave the tabs after it impossible to close or switch to. Fixed.
- **Reordering pins.** In Settings → Sidebar, pressing Up or Down a second time after moving a pin could move the wrong one. Fixed.

# 0.2.0 2026-11-27

Settings, folder search, a list you can read at a glance, a footer that knows about space, and a quicker, quieter Pane.

## New
- **Settings (Ctrl+,).** A Settings window in the Windows 11 style, with a search box and "Reset this page": start folder, single or double click, hidden files and extensions, sidebar sections and pins, thumbnails and preview, search options, rebindable keyboard shortcuts, and export / import / reset under Advanced.
- **Search this folder (Ctrl+F).** Matches from the folder and its subfolders stream in as they're found, with `*` and `?` wildcards. Cancel it any time.
- **Reopen your tabs.** Pane opens the tabs you had open last time.
- **A command row that follows the selection.** With nothing selected: New folder, and Paste while the clipboard holds files. With a selection: how many items and their size, then Open, Copy, Cut, Rename and Delete. No greyed-out buttons.
- **Friendly dates.** "Today 9:26 AM", "Yesterday", "Mon 10:37 PM", then "Nov 12", with the full date on hover and a dot on anything changed in the last hour. Switch it off in Settings → Files & folders.
- **Kind column.** Folders show how many items they hold; files show a readable kind ("Markdown", "Lockfile").
- **Folder sizes.** Each folder's size, measured in the background, with a bar showing its share of the folder you're in. Group headers separate folders and files.
- **A footer that knows about space.** The selection, the copy or move in progress (progress bar, time left, pause and stop), and the drive's free space. The sidebar's drives show how full they are.

## Faster
- Huge folders show their first rows at once while the rest loads (100,000 files: the first rows are there in the first frame).
- Pane sits at about 0% CPU when you're not using it.
- The interface is built into pane.exe, and Pane ships Microsoft's shader compiler for a quicker first start.

# 0.1.3 2026-11-26

Thumbnails, a preview pane, an About page, and Pane as your default file manager.

## New
- **Thumbnails in grid view.** Pictures and videos show what's in them, the same thumbnails File Explorer shows. They're made only for what's on screen, so big folders stay quick.
- **Preview pane (Alt+P).** Shows the selected picture, the start of a text or code file, or its icon, with type, size, dates, location, and how many items a folder holds. Turn it on with the new toolbar button.
- **Open folders in Pane.** In **More → About Pane**, switch on "Open folders in Pane": folders, drives and Win+E open in Pane instead of File Explorer. Switch it off to give them back to whatever had them before (File Explorer, or another file manager). Uninstalling Pane does that too.
- **About Pane.** Version and "Copy version info", a "Check for updates" button that tells you the result, links, and the open-source software Pane is built on.

## Changed
- Details view drops the Type column, then Date modified, when the view is narrow, so names stay readable with the preview pane open.

# 0.1.2 2026-11-24

In-app updates, and two fixes for the storage bar.

## New
- **Updates install themselves.** When a new version is out, "Get the update" in the sidebar downloads it with a progress bar, checks it against the release's SHA-256, and offers **Update now** (Pane closes, updates and opens again) or **Update later** (the sidebar keeps an "Update now" button). Works from 0.1.2 on.

## Fixed
- The storage bar could show as solid amber right after launch (0.1.1).
- Moving between categories on the Overview could light the wrong category or none.

# 0.1.1 2026-11-24

A bug-fix release.

## Fixed
- **Hovering a small category on the Overview darkened the whole storage bar.** Small categories (Music, Videos, sometimes Photos) could fall between two dot columns, so none lit up for them. Every category with data now always gets at least one column of its own.
- Hovering a category that holds nothing on the drive you're viewing no longer dims the bar.
- Moving quickly between legend items can no longer drop the highlight.

# 0.1.0 2026-11-24

The first release of Pane: a fast, light file explorer for Windows 11, built with Rust and zgx.

## Highlights
- **Storage Overview home**: an animated LED dot-matrix breakdown of your drive by category (apps, games, developer files, photos, caches…), with drill-down to the biggest folders and "things you can clear" cards.
- **Instant scans** (optional): enable the helper service once and Pane reads the drive's master file table, a full scan of a big drive in seconds. Without it, Pane walks folders with your own rights.
- **Browsing**: tabs, back/forward, editable path bar, sidebar with pinned folders and drives, details / list / grid views, Explorer-style selection and keyboard shortcuts, live updates when files change.
- **File operations** through Windows' own engine: copy, cut, paste (works with Explorer's clipboard), rename in place, new folder, delete to the Recycle Bin or permanently, drag and drop with spring-loaded folders, the real right-click menus.
- **Pane's own look**: warm-charcoal theme with an amber signature colour, light theme, and a customizer for accent colour, glow, corners, density and motion.
- **Update checks**: Pane tells you in the sidebar when a newer release is out.

