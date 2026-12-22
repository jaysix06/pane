-- What Rust publishes (crates/pane-app/src/app.rs) and the UI's own state.
-- Rust owns the model; the UI reads it and calls actions (ui.invoke).
-- Rule: never ui.invoke from inside ui.effect / ui.computed (Rust may be
-- publishing at that moment); invoke from event handlers only.

export type Row = {
	id: string,
	name: string,
	dir: boolean,
	kind: string,
	date: string,
	-- The full date for the tooltip, changed in the last hour, and the
	-- extension as a tag when names hide it ("").
	date_full: string,
	recent: boolean,
	ext: string,
	size: string,
	icon: string,
	-- The thumbnail's host image name (pictures and videos), "" for none.
	thumb: string,
}
export type Crumb = { label: string, path: string }
export type Nav = {
	can_back: boolean,
	can_forward: boolean,
	can_up: boolean,
	crumbs: { Crumb },
	address: string,
	path: string,
	this_pc: boolean,
	overview: boolean,
	-- The Recycle Bin: its items can be restored or deleted for good.
	recycle: boolean?,
	-- A folder inside a zip file: read-only.
	zip: boolean?,
	sort: string,
	descending: boolean,
	view: string,
	loading: boolean,
	error: string?,
	-- Search results: the query (path is the folder searched).
	search: string?,
	-- What filters the folder on screen, typed in the search box.
	filter: string?,
}
-- `beside`: the tab on the other side of a split.
export type Tab = { id: number, title: string, path: string, loading: boolean, beside: boolean? }
-- A drive also has `used` (a fraction), `detail` ("124 GB free of 476 GB"),
-- `free_text` ("124 GB free") and `used_of` ("352 of 476 GB used").
export type Place = {
	label: string,
	path: string,
	icon: string,
	id: string?,
	used: number?,
	detail: string?,
	free_text: string?,
	used_of: string?,
	pinned: boolean?,
}
-- Drives are always listed (the footer needs them); `show_drives` says
-- whether the sidebar shows them.
export type Places = {
	pinned: { Place },
	known: { Place },
	drives: { Place },
	show_drives: boolean?,
	-- The Recycle Bin row: { count, detail } ("12 items · 340 MB"), nil when hidden.
	recycle: { count: number, detail: string }?,
}
-- The footer's selection cell: "14 items", "3 selected", "13 KB" ("" when not shown).
export type Status = { items: string?, selected: string?, size: string? }
-- The selection: ids, how many, the focused row, files and folders among
-- them, and the files' total size ("13 KB", "" when not known).
export type Sel = {
	ids: { [string]: boolean },
	count: number,
	focus: number,
	files: number?,
	folders: number?,
	size: string?,
}

local M = {}

-- What each side of a split shows (left, right); without one, only the
-- side `M.side` says is on screen.
type SideState = {
	rows: any,
	nav: any,
	sel: any,
	status: any,
	-- Subfolder sizes (crates/pane-app/src/sizes.rs): { folder, done, total,
	-- folders_total, items = { [name] = { count, size, share } } }, or nil.
	-- `share` is -1 until every size is known.
	sizes: any,
	-- Details view's group headers: { folders, files, files_size }, or nil.
	groups: any,
}
local sides: { SideState } = {}
for i = 1, 2 do
	sides[i] = {
		rows = ui.shared(`rows{i}`, {} :: { Row }),
		nav = ui.shared(`nav{i}`, nil :: Nav?),
		sel = ui.shared(`sel{i}`, { ids = {}, count = 0, focus = 0 } :: Sel),
		status = ui.shared(`status{i}`, {} :: Status),
		sizes = ui.shared(`sizes{i}`, nil :: any),
		groups = ui.shared(`groups{i}`, nil :: any),
	}
end
-- The side with the active tab (1 left, 2 right), and whether both show.
M.side = ui.shared("side", 1)
M.split = ui.shared("split", false)

-- The active side's, whichever that is: what the toolbar, the sidebar, the
-- footer and the commands read. Each side's own is `for_side`.
local function active(name: string): any
	return {
		get = function(_self: any): any
			return (sides[M.side:get()] :: any)[name]:get()
		end,
		peek = function(_self: any): any
			return (sides[M.side:peek()] :: any)[name]:peek()
		end,
		len = function(_self: any): number
			return (sides[M.side:get()] :: any)[name]:len()
		end,
		at = function(_self: any, i: number): any
			return (sides[M.side:get()] :: any)[name]:at(i)
		end,
		index_of = function(_self: any, field: string, value: any): number?
			return (sides[M.side:get()] :: any)[name]:index_of(field, value)
		end,
	}
end
M.rows = active("rows")
M.nav = active("nav")
M.sel = active("sel")
M.status = active("status")
M.sizes = active("sizes")
M.groups = active("groups")
M.tabs = ui.shared("tabs", {} :: { Tab })
M.active = ui.shared("active", 1)
M.places = ui.shared("places", nil :: Places?)
M.settings = ui.shared("settings", {} :: { [string]: any })
M.toast = ui.shared("toast", nil :: { message: string, at: number }?)
-- The Storage Overview (crates/pane-app/src/storage.rs).
M.storage = ui.shared("storage", nil :: any)
-- The preview pane's content (crates/pane-app/src/preview.rs): nil while it
-- is closed; { state = "empty" | "many" | "item", ... }.
M.preview = ui.shared("preview", nil :: any)

-- A newer release on GitHub: { version, current, name, url, notes }, or nil.
M.update = ui.shared("update", nil :: any)
-- What changed in each version (crates/pane-app/src/changelog.rs).
M.changelog = ui.shared("changelog", nil :: any)
-- The last update check: "checking", "current", "available" or "error".
M.update_check = ui.shared("update_check", nil :: string?)
-- The About dialog (crates/pane-app/src/about.rs): version, windows,
-- default_fm (Pane opens folders), default_error.
M.about = ui.shared("about", nil :: any)
-- File operations in progress (crates/pane-app/src/ops.rs).
M.ops = ui.shared("ops", {} :: { any })
-- Files on the clipboard: { count, cut } ("Paste 2 items").
M.clipboard = ui.shared("clipboard", { count = 0, cut = false } :: { count: number, cut: boolean })
-- Cut items: { folder, ids }, dimmed while that folder shows.
M.cut = ui.shared("cut", {} :: any)
-- Rust asks a row to start renaming: { id, at }.
M.rename_request = ui.shared("rename", nil :: { id: string, at: number }?)

-- What Ctrl+Z would take back ("move of 3 items"), or nil.
M.undo = ui.shared("undo", nil :: string?)

-- UI-only state.
-- Quick Look (Space) is open.
M.quick = ui.state("quick", false)
-- The row being renamed in place (its id), or nil.
M.renaming = ui.state("renaming", nil :: string?)
-- When a rename last ended (ui.now()), so its Enter isn't taken as "open".
M.rename_ended_at = 0
M.editing_address = ui.state("editing_address", false)
M.address_text = ui.state("address_text", "")
-- The search box's text, and its element (Ctrl+F focuses it).
M.search_text = ui.state("search_text", "")
M.search_ref = ui.ref()
-- Pointer moves and releases anywhere in the window, heard on the app's
-- root: a drag-select follows the pointer past the list's edges.
M.root_pointer = {
	move = nil :: ((e: any) -> ())?,
	release = nil :: ((e: any) -> ())?,
}

-- Small readers of what a side shows, for the active one (M) and each.
local function add_readers(T: any)
	-- What's known of subfolder `id` of the folder on screen: { count, size,
	-- share }, or nil.
	function T.folder_info(id: string): any
		local s = T.sizes:get()
		local n = T.nav:get()
		if s == nil or n == nil or n.search or s.folder ~= n.path then
			return nil
		end
		return s.items[id]
	end

	-- Whether the tab shows the Recycle Bin.
	function T.in_recycle(): boolean
		local n = T.nav:get()
		return n ~= nil and n.recycle == true
	end

	function T.view(): string
		local n = T.nav:get()
		return if n then n.view else "details"
	end

	function T.is_selected(id: string): boolean
		local ids = T.sel:get().ids
		return ids ~= nil and ids[id] == true
	end

	function T.is_cut(id: string): boolean
		local c = M.cut:get()
		local n = T.nav:get()
		return c ~= nil and c.ids ~= nil and c.ids[id] == true and n ~= nil and c.folder == n.path
	end

	-- The full path of an item in the current folder.
	function T.path_of(id: string): string
		local n = T.nav:peek()
		local dir = if n then n.path else ""
		if string.sub(dir, -1) == "\\" then
			return dir .. id
		end
		return dir .. "\\" .. id
	end
end
add_readers(M)

-- A row's name as people know it: in the Recycle Bin an id is
-- "<name>\u{1}<where it's kept>".
function M.display_name(id: string): string
	local cut = string.find(id, "\u{1}", 1, true)
	return if cut then string.sub(id, 1, cut - 1) else id
end

-- How many tiles a row of the active side's grid has.
function M.quick_cols(): number
	return ui.state(`grid_cols{M.side:peek()}`, 6):peek()
end

function M.setting(name: string): any
	return (M.settings:get() :: any)[name]
end

-- This module as the folder view on side `i` sees it: its own rows, place
-- and selection, whichever side is active. The rest is shared.
function M.for_side(i: number): any
	local T: any = {}
	for name, value in sides[i] :: any do
		T[name] = value
	end
	T.grid_cols = ui.state(`grid_cols{i}`, 6)
	-- The folder view's width: details drops columns as it narrows.
	T.view_w = ui.state(`view_w{i}`, 1000)
	T.list_ref = ui.ref()
	add_readers(T)
	return setmetatable(T, { __index = M, __newindex = M })
end

-- Host images for file icons: "host:s/<key>" (32 px) or "host:l/<key>" (96 px).
function M.icon_src(key: string, large: boolean?): string
	return (if large then "host:l/" else "host:s/") .. key
end

return M
