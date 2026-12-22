-- The toolbar. A framed bar for getting about, across the window:
-- back / forward / up / refresh, the path pill (mono breadcrumbs, or a field
-- while editing), search and More. Under it, over the folder view only, a
-- command row: the folder's title and item count (or, with a selection, a
-- chip saying what's selected and its commands, labelled). New, Sort, the
-- view switcher and the preview toggle sit at its right.

local state = require("../state")
local common = require("./common")
local icons = require("./icons")
local dither = require("./dither")
local customize = require("./customize")
local commands = require("./commands")
local about = require("./about")
local shortcuts = require("../shortcuts")

local function nav_flag(name: string): () -> boolean
	return function()
		local n = state.nav:get()
		return n ~= nil and (n :: any)[name] == true
	end
end

local function start_editing()
	local n = state.nav:peek()
	if n and n.overview then
		return
	end
	state.address_text:set(if n then n.address else "")
	state.editing_address:set(true)
end

-- Long paths show their last parts; the rest fold into a "…" menu.
local SHOWN_CRUMBS = 3

local function hidden_crumbs_menu(hidden: any): Node
	local open = ui.state("crumbs_menu_open", false)
	return ui.show(
		function()
			return #hidden:get() > 0
		end,
		ui.menu(common.menu_props {
			open = open,
			label = "Earlier folders",
			anchor = ui.button {
				label = "Earlier folders",
				on_click = ui.toggle(open),
				px = 6,
				py = 3,
				bg = "#00000000",
				color = "$text.secondary",
				hover = { bg = "$hover", color = "$text.primary" },
				ui.text { "…", font = "$font.mono" },
			},
			ui.each(hidden, function(crumb: state.Crumb)
				return common.menu_entry(crumb.label, function()
					ui.invoke("navigate", crumb.path)
				end, { icon = "folder" })
			end),
		})
	)
end

local function crumbs_view(): Node
	local all = ui.computed(function(): { state.Crumb }
		local n = state.nav:get()
		return if n then n.crumbs else {}
	end)
	local crumbs = ui.computed(function(): { state.Crumb }
		local c = all:get()
		if #c <= SHOWN_CRUMBS + 1 then
			return c
		end
		return { table.unpack(c, #c - SHOWN_CRUMBS + 1) }
	end)
	local hidden = ui.computed(function(): { state.Crumb }
		local c = all:get()
		if #c <= SHOWN_CRUMBS + 1 then
			return {}
		end
		return { table.unpack(c, 1, #c - SHOWN_CRUMBS) }
	end)
	return ui.row {
		grow = 1,
		min_w = 0,
		h_full = true,
		items = "center",
		overflow = "hidden",
		ui.row {
			shrink = 1,
			min_w = 0,
			items = "center",
			hidden_crumbs_menu(hidden),
			ui.each(crumbs, function(crumb: state.Crumb, index: number)
				local last = function()
					return index == #crumbs:get()
				end
				return ui.row {
					items = "center",
					shrink = 0,
					ui.show(function()
						return index > 1 or #hidden:get() > 0
					end, ui.div { px = 1, color = "$text.tertiary", icons.icon("chevron", 12) }),
					ui.button {
						label = crumb.label,
						on_click = ui.action("navigate", crumb.path),
				-- A place takes dropped files (moved within a drive, copied across)
				-- and opens when a drag rests on it.
				drop_when = function(payload: any)
					return type(payload) == "table" and payload.paths ~= nil and string.sub(crumb.path, 1, 2) ~= "::"
				end,
				on_drop = function(payload: any)
					ui.invoke("drop", { paths = payload.paths, target = crumb.path, copy = ui.modifiers.control:peek() })
				end,
				on_file_drop = function(files)
					local paths = {}
					for _, f in files do
						table.insert(paths, f.path)
					end
					if string.sub(crumb.path, 1, 2) ~= "::" then
						ui.invoke("drop", { paths = paths, target = crumb.path, copy = ui.modifiers.control:peek() })
					end
				end,
				on_drag_spring = function()
					ui.invoke("navigate", crumb.path)
					return true
				end,
						on_aux_click = function(e)
							if e.button == "middle" then
								ui.invoke("navigate_new_tab", crumb.path)
							end
						end,
						px = 6,
						py = 3,
						bg = "#00000000",
						color = function()
							return if last() then "$text.primary" else "$text.secondary"
						end,
						hover = { bg = "$hover", color = "$text.primary" },
						ui.text { crumb.label, literal = true, font = "$font.mono", text_size = 12.5 },
					},
				}
			end),
		},
		-- Clicking past the crumbs edits the path, as in Explorer.
		ui.div { grow = 1, h_full = true, min_w = 24, on_click = start_editing },
	}
end

local function address_input(): Node
	return ui.input {
		value = state.address_text,
		label = "Address",
		select_on_focus = true,
		w_full = true,
		h = 30,
		bg = "#00000000",
		px = 6,
		font = "$font.mono",
		text_size = 12.5,
		caret_color = "$accent",
		placeholder_color = "$text.tertiary",
		-- The path pill around it draws the border and the focus.
		border = 0,
		focus = { border = 0 },
		on_mount = function(el)
			el:focus()
		end,
		on_commit = function(text: string)
			if state.editing_address:peek() then
				state.editing_address:set(false)
				ui.invoke("address", text)
			end
		end,
		on_blur = function()
			state.editing_address:set(false)
		end,
		on_key = function(e)
			if e.key == "Escape" then
				state.editing_address:set(false)
				return true
			end
			return false
		end,
	}
end

-- Typing filters the folder (or the Recycle Bin) on screen at once; Enter
-- searches its subfolders too. Escape or × clears either.
local function clear_search()
	state.search_text:set("")
	ui.invoke("filter", "")
	local n = state.nav:peek()
	if n and n.search then
		ui.invoke("search", "")
	end
end

local function search_box(): Node
	-- Show the query of the results on screen, or what filters the folder.
	ui.effect(function()
		local n = state.nav:get()
		state.search_text:set(if n and n.search then n.search elseif n and n.filter then n.filter else "")
	end)
	local focused = ui.state("search_focused", false)
	return ui.row {
		w = 280,
		shrink = 0,
		h = 34,
		pl = 10,
		pr = 4,
		gap = 6,
		items = "center",
		bg = "$surface.sunken",
		border = 1,
		border_color = function()
			local n = state.nav:get()
			return if focused:get() or (n and n.search) then "$accent" else "$border.subtle"
		end,
		color = "$text.tertiary",
		icons.icon("search", 16),
		ui.input {
			ref = state.search_ref,
			value = function()
				return state.search_text:get()
			end,
			on_change = function(text: string)
				state.search_text:set(text)
				ui.invoke("filter", text)
			end,
			label = "Filter this folder, Enter to search its subfolders",
			placeholder = function()
				local n = state.nav:get()
				if n and n.recycle then
					return "Filter the Recycle Bin"
				end
				if n and n.crumbs and #n.crumbs > 0 and not n.search then
					return `Filter · Enter: subfolders too`
				end
				return "Search"
			end,
			select_on_focus = true,
			grow = 1,
			min_w = 0,
			h = 30,
			px = 2,
			bg = "#00000000",
			text_size = 12.5,
			caret_color = "$accent",
			placeholder_color = "$text.tertiary",
			-- The box around it draws the border, white while focused.
			border = 0,
			focus = { border = 0 },
			on_focus = function()
				focused:set(true)
			end,
			on_blur = function()
				focused:set(false)
			end,
			on_key = function(e)
				if e.key == "Enter" then
					ui.invoke("search", state.search_text:peek())
					return true
				elseif e.key == "Escape" then
					clear_search()
					return true
				end
				return false
			end,
		},
		ui.show(function()
			return state.search_text:get() ~= ""
		end, ui.button {
			label = "Clear search",
			on_click = clear_search,
			w = 24,
			h = 24,
			p = 0,
			bg = "#00000000",
			color = "$text.tertiary",
			hover = { bg = "$hover", color = "$text.primary" },
			items = "center",
			justify = "center",
			icons.icon("close", 12),
		}),
	}
end

local function path_pill(): Node
	return ui.row {
		grow = 1,
		min_w = 0,
		h = 34,
		pl = 10,
		pr = 4,
		gap = 6,
		items = "center",
		bg = "$surface.sunken",
		border = 1,
		border_color = function()
			return if state.editing_address:get() then "$accent" else "$border.subtle"
		end,
		ui.div {
			color = "$accent",
			ui.switch(function()
				local n = state.nav:get()
				return if n and n.overview
					then "overview"
					elseif n and n.this_pc then "computer"
					elseif n and n.recycle then "trash"
					else "folder"
			end, {
				trash = icons.icon("trash", 16),
				overview = icons.icon("overview", 16),
				computer = icons.icon("computer", 16),
				folder = icons.icon("folder", 16),
			}),
		},
		ui.switch(function()
			return if state.editing_address:get() then "edit" else "crumbs"
		end, {
			edit = address_input(),
			crumbs = crumbs_view(),
		}),
	}
end

-- Details / List / Grid as three icon buttons in a well.
-- View: the layout (Details, List, Grid) and what shows, in one menu, as
-- Explorer's View menu: hidden items, extensions, check boxes, folders
-- first, folder sizes and the preview pane were scattered over More, the
-- settings and three buttons before.
local function view_menu(): Node
	local open = ui.state("view_menu_open", false)
	local entry, line = common.menu_entry, common.menu_line
	local function layout(view: string, label: string, id: string): Node
		return entry(label, function()
			ui.invoke("set_view", view)
		end, {
			checked = function()
				return state.view() == view
			end,
			key = function()
				return shortcuts.key(id)
			end,
		})
	end
	local function shown(label: string, setting: string, id: string?): Node
		return entry(label, function()
			ui.invoke("set_setting", { key = setting, value = not state.setting(setting) })
		end, {
			checked = function()
				return state.setting(setting) == true
			end,
			key = if id
				then function()
					return shortcuts.key(id)
				end
				else nil,
		})
	end
	return ui.menu(common.menu_props {
		open = open,
		label = "View",
		anchor = ui.button {
			label = "View",
			on_click = ui.toggle(open),
			h = 30,
			px = 9,
			gap = 6,
			items = "center",
			shrink = 0,
			bg = "#00000000",
			color = "$text.secondary",
			hover = { bg = "$hover", color = "$text.primary" },
			active = { bg = "$accent", color = "$accent.text" },
			-- The layout on screen, at a glance.
			ui.switch(function()
				return state.view()
			end, {
				details = icons.icon("details", 16),
				list = icons.icon("list", 16),
				grid = icons.icon("grid", 16),
			}),
			ui.text { "View", text_size = 12.5 },
		},
		layout("details", "Details", "view_details"),
		layout("list", "List", "view_list"),
		layout("grid", "Grid", "view_grid"),
		line(),
		entry("Split view", function()
			ui.invoke("toggle_split")
		end, {
			checked = function()
				return state.split:get()
			end,
			key = function()
				return shortcuts.key("split")
			end,
		}),
		shown("Preview pane", "preview_pane", "preview"),
		shown("Hidden items", "show_hidden"),
		shown("File name extensions", "show_extensions"),
		shown("Item check boxes", "item_checkboxes"),
		shown("Folders first", "folders_first"),
		shown("Folder sizes", "folder_sizes"),
	})
end

-- A button with an icon and a word: the command row's buttons. `primary`
-- is the inverted one.
local function text_button(props: {
	label: string | () -> string,
	name: string?,
	icon: string,
	on_click: () -> (),
	tooltip: (() -> string)?,
	primary: boolean?,
}): Node
	local primary = props.primary == true
	local glyph, alive = icons.live(props.icon, 16)
	local look: { [any]: any } = {
		label = props.name or props.label,
		-- A node, so a rebound key shows without a reload.
		tooltip = if props.tooltip then ui.text { props.tooltip } else nil,
		tooltip_placement = { side = "bottom", align = "center", offset = 6 },
		on_click = props.on_click,
		h = 30,
		pl = 9,
		pr = 11,
		gap = 7,
		items = "center",
		shrink = 0,
		bg = if primary then "$accent" else "#00000000",
		color = if primary then "$accent.text" else "$text.primary",
		hover = if primary then { bg = "$accent.hover" } else nil,
		active = { bg = "$accent", color = "$accent.text" },
		glyph,
		ui.text { props.label, text_size = 13, weight = if primary then 600 else 400 },
	}
	if primary then
		look.on_hover = alive
		return ui.button(look)
	end
	return ui.button(dither.hover(look, alive))
end

local function hint(id: string): () -> string
	return function()
		return shortcuts.hint(id)
	end
end

-- What's selected, after its count: "files · 13 KB".
local function selection_words(): string
	local sel = state.sel:get()
	local files, folders = sel.files or 0, sel.folders or 0
	local one = sel.count == 1
	local noun = if folders == 0
		then (if one then "file" else "files")
		elseif files == 0 then (if one then "folder" else "folders")
		else "items"
	local size = sel.size or ""
	return if size ~= "" then `{noun} · {size}` else noun
end

-- The selection as a chip: its count, what and how big, and an
-- × that clears it (as Esc does).
local function selection_chip(): Node
	return ui.row {
		h = 30,
		pl = 10,
		pr = 3,
		gap = 5,
		items = "center",
		shrink = 0,
		bg = "$accent",
		color = "$accent.text",
		ui.text {
			function()
				return tostring(state.sel:get().count)
			end,
			font = "$font.mono",
			text_size = 12,
			weight = 600,
		},
		ui.text { selection_words, font = "$font.mono", text_size = 12 },
		ui.button {
			label = "Select none",
			tooltip = "Select none (Esc)",
			tooltip_placement = { side = "bottom", align = "center", offset = 6 },
			on_click = ui.action("select_none"),
			w = 22,
			h = 22,
			p = 0,
			ml = 2,
			bg = "#00000000",
			color = "$accent.text",
			hover = { opacity = 0.6 },
			items = "center",
			justify = "center",
			icons.icon("close", 12),
		},
	}
end

-- Commands for what's selected. Nothing on the row is ever disabled: what
-- doesn't apply isn't shown.
-- More for the selection, as Explorer's "…": what Windows itself does with
-- files (Open with, Properties), a terminal in a folder, its path. Inside a
-- zip only the path: nothing there is on disk for Windows.
local function selection_more(): Node
	local open = ui.state("selection_more_open", false)
	local entry, line = common.menu_entry, common.menu_line
	local function on_disk(): boolean
		local n = state.nav:get()
		return n ~= nil and not n.zip
	end
	local function one(kind: string): () -> boolean
		return function()
			local sel = state.sel:get()
			return on_disk() and sel.count == 1 and (sel[kind] or 0) == 1
		end
	end
	return ui.menu(common.menu_props {
		open = open,
		label = "More for the selection",
		anchor = common.icon_button { label = "More for the selection", icon = "more", size = 30, on_click = ui.toggle(open) },
		entry("Quick Look", commands.quick_look, { icon = "preview", key = function()
			return shortcuts.key("quick_look")
		end }),
		ui.show(function()
			return state.split:get() and on_disk()
		end, entry("Move to the other side", commands.move_across, { icon = "forward", key = function()
			return shortcuts.key("move_across")
		end })),
		ui.show(function()
			return state.split:get()
		end, entry("Copy to the other side", commands.copy_across, { icon = "copy", key = function()
			return shortcuts.key("copy_across")
		end })),
		ui.show(one("files"), entry("Open with…", function()
			ui.invoke("open_with")
		end, { icon = "external" })),
		ui.show(one("folders"), entry("Open in new tab", function()
			ui.invoke("open_new_tab", state.sel:peek().focus)
		end, { icon = "plus" })),
		ui.show(one("folders"), entry("Open in Terminal", function()
			ui.invoke("open_terminal")
		end, { icon = "command" })),
		ui.show(function()
			local n = state.nav:get()
			return n ~= nil and n.search ~= nil and state.sel:get().count == 1
		end, entry("Open file location", function()
			ui.invoke("open_location", state.sel:peek().focus)
		end, { icon = "folder" })),
		entry("Copy path", commands.copy_path, { icon = "link", key = function()
			return shortcuts.key("copy_path")
		end }),
		entry("Invert selection", function()
			ui.invoke("invert_selection")
		end, { icon = "check", key = function()
			return shortcuts.key("invert_selection")
		end }),
		ui.show(on_disk, line()),
		ui.show(on_disk, entry("Properties", function()
			ui.invoke("properties")
		end, { icon = "info", key = function()
			return shortcuts.key("properties")
		end })),
	})
end

local function selection_commands(): Node
	return ui.row {
		gap = 2,
		items = "center",
		selection_chip(),
		ui.div { w = 1, h = 18, bg = "$border.subtle", mx = 6 },
		text_button {
			label = "Open",
			icon = "external",
			tooltip = function()
				return "Open (Enter)"
			end,
			on_click = function()
				ui.invoke("open_selection")
			end,
		},
		text_button { label = "Copy", icon = "copy", tooltip = hint("copy"), on_click = commands.copy },
		text_button { label = "Cut", icon = "cut", tooltip = hint("cut"), on_click = commands.cut },
		ui.show(function()
			return state.sel:get().count == 1
		end, text_button { label = "Rename", icon = "rename", tooltip = hint("rename"), on_click = commands.rename }),
		text_button {
			label = "Delete",
			icon = "trash",
			tooltip = function()
				return shortcuts.hint("delete") .. ". Hold Shift to delete permanently"
			end,
			on_click = function()
				commands.delete(ui.modifiers.shift:peek())
			end,
		},
		selection_more(),
	}
end

-- Everything to make in the folder: a folder (Ctrl+Shift+N), or a file of
-- a few kinds. On the command row's right, beside Sort, in folders only.
local function new_menu(): Node
	local open = ui.state("new_menu_open", false)
	local function item(label: string, icon: string, run: () -> (), key: (() -> string)?): Node
		return common.menu_entry(label, function()
			open:set(false)
			run()
		end, { icon = icon, key = key })
	end
	return ui.menu(common.menu_props {
		open = open,
		label = "New",
		anchor = ui.button {
			label = "New",
			tooltip = ui.text { "New folder or file" },
			tooltip_placement = { side = "bottom", align = "center", offset = 6 },
			on_click = ui.toggle(open),
			h = 30,
			px = 9,
			gap = 6,
			items = "center",
			shrink = 0,
			bg = "#00000000",
			color = "$text.primary",
			hover = { bg = "$hover" },
			active = { bg = "$accent", color = "$accent.text" },
			icons.icon("plus", 16),
			ui.text { "New", text_size = 13 },
		},
		item("Folder", "folder_plus", commands.new_folder, function()
			return shortcuts.key("new_folder")
		end),
		item("Text document", "doc", function()
			commands.new_file("text")
		end),
		item("Markdown document", "doc", function()
			commands.new_file("markdown")
		end),
	})
end

-- Commands for the folder itself, with nothing selected: pasting what's
-- on the clipboard (only while it holds files). New is on the right.
local function folder_commands(): Node
	return ui.row {
		gap = 6,
		items = "center",
		ui.show(
			function()
				return state.clipboard:get().count > 0
			end,
			text_button {
				name = "Paste",
				label = function()
					local c = state.clipboard:get()
					local what = if c.count == 1 then "1 item" else `{c.count} items`
					return if c.cut then `Move {what} here` else `Paste {what}`
				end,
				icon = "paste",
				tooltip = hint("paste"),
				on_click = commands.paste,
			}
		),
	}
end

-- In the Recycle Bin: Restore and Delete permanently for the selection
-- (Empty Recycle Bin is on the right).
local function recycle_commands(): Node
	return ui.row {
		gap = 6,
		items = "center",
		ui.show(function()
			return state.sel:get().count > 0
		end, ui.row {
			gap = 2,
			items = "center",
			selection_chip(),
			ui.div { w = 1, h = 18, bg = "$border.subtle", mx = 6 },
			text_button {
				label = "Restore",
				icon = "back",
				primary = true,
				tooltip = function()
					return "Put back where it was deleted from"
				end,
				on_click = commands.restore,
			},
			text_button {
				label = "Delete permanently",
				icon = "trash",
				tooltip = function()
					return "Delete for good (Delete)"
				end,
				on_click = commands.purge,
			},
		}),
	}
end

-- The Recycle Bin's own command, on the command row's right beside Sort
-- (nothing goes above the sidebar): while it holds anything and nothing is
-- selected.
local function empty_bin_button(): Node
	return ui.show(function()
		local n = state.nav:get()
		-- Anything in the bin, shown or filtered away (the sidebar's count).
		local p = state.places:get() :: any
		local held = (p and p.recycle and p.recycle.count or 0) > 0 or state.rows:len() > 0
		return n ~= nil and n.recycle == true and state.sel:get().count == 0 and held
	end, text_button {
		label = "Empty Recycle Bin",
		icon = "trash",
		tooltip = function()
			return "Delete everything in it for good"
		end,
		on_click = commands.empty_bin,
	})
end

local command_row_commands: () -> Node

-- The folder's name and how many items it holds: the command row's heading
-- while nothing is selected (a selection puts its chip there instead).
local function folder_title(): Node
	local function name(): string
		local n = state.nav:get()
		if n == nil then
			return ""
		elseif n.search then
			return `"{n.search}"`
		elseif n.crumbs and #n.crumbs > 0 then
			return n.crumbs[#n.crumbs].label
		end
		return ""
	end
	return ui.row {
		gap = 10,
		items = "center",
		min_w = 0,
		shrink = 1,
		ui.text { name, literal = true, text_size = 15, weight = 600, color = "$text.primary", truncate = true, min_w = 0, shrink = 1 },
		ui.text {
			function()
				return (state.status:get() :: any).items or ""
			end,
			font = "$font.mono",
			text_size = 11.5,
			color = "$text.tertiary",
			shrink = 0,
		},
	}
end

local function selecting(): boolean
	local n = state.nav:get()
	return n ~= nil and not n.this_pc and state.sel:get().count > 0
end

-- The command row's left side: the selection's commands, or the folder's
-- title and commands.
local function command_row_left(): Node
	return ui.row {
		gap = 12,
		items = "center",
		min_w = 0,
		shrink = 1,
		ui.show(function()
			return not selecting()
		end, folder_title()),
		command_row_commands(),
	}
end

function command_row_commands(): Node
	return ui.switch(function()
		local n = state.nav:get()
		if n == nil or n.this_pc then
			return "none"
		elseif n.recycle then
			return "recycle"
		elseif state.sel:get().count > 0 then
			return "selection"
		elseif n.search then
			-- Search results aren't a folder: nothing to make or paste there.
			return "none"
		end
		return "folder"
	end, {
		selection = selection_commands(),
		folder = folder_commands(),
		recycle = recycle_commands(),
		none = ui.div {},
	})
end

local function sort_menu(): Node
	local open = ui.state("sort_menu_open", false)
	local function sort_is(key: string): () -> boolean
		return function()
			local n = state.nav:get()
			return n ~= nil and n.sort == key
		end
	end
	local function by(key: string): () -> ()
		return function()
			ui.invoke("sort", key)
		end
	end
	local function direction(descending: boolean): () -> boolean
		return function()
			local n = state.nav:get()
			return n ~= nil and n.descending == descending
		end
	end
	local function flip_to(descending: boolean): () -> ()
		return function()
			local n = state.nav:peek()
			if n and n.descending ~= descending then
				ui.invoke("sort", n.sort)
			end
		end
	end
	return ui.menu(common.menu_props {
		open = open,
		label = "Sort",
		-- Says what it sorts by, so the order on screen is never a guess.
		anchor = ui.button {
			label = "Sort",
			on_click = ui.toggle(open),
			h = 30,
			px = 9,
			gap = 6,
			items = "center",
			shrink = 0,
			bg = "#00000000",
			color = "$text.secondary",
			hover = { bg = "$hover", color = "$text.primary" },
			active = { bg = "$accent", color = "$accent.text" },
			icons.icon("sort", 16),
			ui.text { "Sort", text_size = 12.5 },
			ui.text {
				function()
					local n = state.nav:get()
					local key = if n then n.sort else "name"
					return ({ name = "Name", date = "Date", type = "Type", size = "Size" } :: { [string]: string })[key] or "Name"
				end,
				text_size = 12.5,
				weight = 600,
			},
		},
		common.check_item("Name", sort_is("name"), by("name")),
		common.check_item("Date modified", sort_is("date"), by("date")),
		common.check_item("Type", sort_is("type"), by("type")),
		common.check_item("Size", sort_is("size"), by("size")),
		common.separator(),
		common.check_item("Ascending", direction(false), flip_to(false)),
		common.check_item("Descending", direction(true), flip_to(true)),
	})
end

local function more_menu(): Node
	local open = ui.state("more_menu_open", false)
	return ui.menu(common.menu_props {
		open = open,
		label = "More",
		anchor = common.icon_button { label = "More", icon = "more", on_click = ui.toggle(open) },
		common.menu_item("Customize look…", function()
			customize.open:set(true)
		end, "palette"),
		common.separator(),
		ui.show(function()
			return state.undo:get() ~= nil
		end, common.menu_entry("Undo", commands.undo, { icon = "undo", key = function()
			return shortcuts.key("undo")
		end })),
		common.menu_item("Pin to Quick access", function()
			ui.invoke("pin_current")
		end, "pin"),
		common.menu_item("Select all", function()
			ui.invoke("select_all")
		end, "check"),
		common.menu_entry("Invert selection", function()
			ui.invoke("invert_selection")
		end, { icon = "check", key = function()
			return shortcuts.key("invert_selection")
		end }),
		common.menu_entry("New window", function()
			ui.invoke("new_window")
		end, { icon = "plus", key = function()
			return shortcuts.key("new_window")
		end }),
		ui.show(
			function()
				local s = state.storage:get()
				return s ~= nil and s.instant == true
			end,
			common.menu_item("Turn off instant scan…", function()
				ui.invoke("remove_instant_scan")
			end, "bolt")
		),
		common.separator(),
		common.menu_entry("Settings", function()
			shortcuts.open_settings()
		end, { icon = "settings", key = function()
			return shortcuts.key("settings")
		end }),
		common.menu_item("About Pane", about.show, "info"),
	})
end

local function nav_bar(): Node
	return ui.column {
		w_full = true,
		px = 8,
		pt = 2,
		pb = 6,
		-- Getting about: navigation, the path, search, and More.
		ui.row {
			w_full = true,
			h = 46,
			px = 6,
			gap = 4,
			items = "center",
			bg = "$surface.base",
			border = 1,
			border_color = "$border",
			common.icon_button { label = "Back (Alt+Left)", icon = "back", on_click = ui.action("back"), enabled = nav_flag("can_back") },
			common.icon_button {
				label = "Forward (Alt+Right)",
				icon = "forward",
				on_click = ui.action("forward"),
				enabled = nav_flag("can_forward"),
			},
			common.icon_button { label = "Up (Alt+Up)", icon = "up", on_click = ui.action("up"), enabled = nav_flag("can_up") },
			common.icon_button { label = "Refresh (F5)", icon = "refresh", on_click = ui.action("refresh") },
			ui.div { w = 4 },
			path_pill(),
			ui.show(function()
				local n = state.nav:get()
				return n ~= nil and not n.overview and not n.this_pc
			end, search_box()),
			more_menu(),
		},
	}
end

-- Acting: the folder's title or the selection's commands on the left, how
-- the folder shows on the right. It sits over the folder view only, so the
-- sidebar runs up to the navigation bar (nothing goes above the sidebar).
local function command_row(): Node
	return ui.show(
		function()
			local n = state.nav:get()
			return n ~= nil and not n.overview
		end,
		ui.row {
			w_full = true,
			h = 34,
			pl = 15,
			pr = 12,
			mb = 6,
			gap = 4,
			items = "center",
			command_row_left(),
			ui.div { grow = 1, min_w = 8 },
			-- New: in a folder (not This PC or search results).
			ui.show(function()
				local n = state.nav:get()
				return n ~= nil and not n.this_pc and not n.search and not n.recycle
			end, new_menu()),
			empty_bin_button(),
			sort_menu(),
			view_menu(),
			common.icon_button {
				label = "Split view (Ctrl+\\)",
				icon = "split",
				on_click = ui.action("toggle_split"),
				active = function()
					return state.split:get()
				end,
			},
			-- A split takes the preview pane's room (Quick Look still works).
			ui.show(function()
				return not state.split:get()
			end, common.icon_button {
				label = "Preview pane (Alt+P)",
				icon = "preview",
				on_click = function()
					ui.invoke("set_setting", { key = "preview_pane", value = not state.setting("preview_pane") })
				end,
				active = function()
					return state.setting("preview_pane") == true
				end,
			}),
		}
	)
end

return { nav = nav_bar, commands = command_row }
