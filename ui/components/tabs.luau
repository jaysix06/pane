-- The tab strip, in the title bar: Pane's mark, the tabs (the active one
-- inverted), a new-tab button, and the rest of the strip as a window drag
-- region.

local state = require("../state")
local common = require("./common")
local icons = require("./icons")
local dither = require("./dither")

-- Where the tab with `id` is in the strip now (1-based), or nil. A row is
-- kept while its tab stays open, so the index it was built with goes stale
-- when a tab before it closes: look it up when it's needed.
local function index_of(id: number): number?
	for i, t in state.tabs:get() do
		if t.id == id then
			return i
		end
	end
	return nil
end

-- The tab menu's look: wide enough for "Reopen closed tab  Ctrl+Shift+T".
local tab_menu_style = table.clone(common.menu_style)
tab_menu_style.min_w = 270

local function tab_view(tab: state.Tab): Node
	local active = ui.computed(function()
		return index_of(tab.id) == state.active:get()
	end)
	-- Runs `action` with this tab's current index.
	local function on_tab(action: string): () -> ()
		return function()
			local i = index_of(tab.id)
			if i then
				ui.invoke(action, i)
			end
		end
	end
	local glyph, alive = icons.live(icons.for_place(tab.path), 16)
	return ui.row(dither.hover({
		role = "tab",
		label = tab.title,
		selected = function()
			return active:get()
		end,
		relative = true,
		h = 34,
		mt = 6,
		pl = 9,
		pr = 4,
		gap = 8,
		items = "center",
		w = 210,
		min_w = 96,
		shrink = 1,
		bg = function()
			return if active:get() then "$accent" else "#00000000"
		end,
		color = function()
			return if active:get() then "$accent.text" else "$text.secondary"
		end,
		on_click = on_tab("switch_tab"),
		-- The one on the other side of a split is framed.
		border = if tab.beside then 1 else 0,
		border_color = "$border.strong",
		-- Its own menu, as a browser's tabs have.
		context_menu = function()
			local entry, line = common.menu_entry, common.menu_line
			local count = #state.tabs:peek()
			local i = index_of(tab.id) or 0
			local items: { Node } = {
				entry("Duplicate tab", on_tab("duplicate_tab"), { icon = "copy" }),
				entry("New tab", function()
					ui.invoke("new_tab")
				end, { icon = "plus", key = function()
					return "Ctrl+T"
				end }),
				line(),
				entry("Close tab", on_tab("close_tab"), { icon = "close", key = function()
					return "Ctrl+W"
				end }),
			}
			if count > 1 then
				table.insert(items, entry("Close other tabs", on_tab("close_other_tabs")))
			end
			if i < count then
				table.insert(items, entry("Close tabs to the right", on_tab("close_tabs_right")))
			end
			table.insert(items, line())
			table.insert(items, entry("Reopen closed tab", function()
				ui.invoke("reopen_tab")
			end, { icon = "back", key = function()
				return "Ctrl+Shift+T"
			end }))
			return items
		end,
		context_menu_style = tab_menu_style,
		-- Files dropped on a tab go to its folder; a drag resting on a tab
		-- switches to it, so it can go on to a folder there.
		drop_when = function(payload: any)
			return type(payload) == "table" and payload.paths ~= nil and string.sub(tab.path, 1, 2) ~= "::"
		end,
		on_drop = function(payload: any)
			ui.invoke("drop", { paths = payload.paths, target = tab.path, copy = ui.modifiers.control:peek() })
		end,
		on_file_drop = function(files)
			if string.sub(tab.path, 1, 2) == "::" then
				return
			end
			local paths = {}
			for _, f in files do
				table.insert(paths, f.path)
			end
			ui.invoke("drop", { paths = paths, target = tab.path, copy = ui.modifiers.control:peek() })
		end,
		on_drag_spring = function()
			on_tab("switch_tab")()
			return true
		end,
		-- Middle click closes, as in a browser.
		on_aux_click = function(e)
			if e.button == "middle" then
				on_tab("close_tab")()
			end
		end,
		glyph,
		ui.text { tab.title, literal = true, truncate = true, grow = 1, min_w = 0 },
		ui.show(tab.loading, ui.div { w = 6, h = 6, bg = "currentColor" }),
		ui.button {
			label = "Close tab",
			tooltip = "Close tab (Ctrl+W)",
			on_click = on_tab("close_tab"),
			w = 22,
			h = 22,
			p = 0,
			bg = "#00000000",
			color = "currentColor",
			opacity = 0.6,
			hover = { opacity = 1 },
			items = "center",
			justify = "center",
			shrink = 0,
			icons.icon("close", 12),
		},
	}, alive))
end

-- Pane's mark: the app icon's stack of drives on its black tile. Flat greys
-- stand in for the icon's dither, as in the smallest sizes of pane.ico
-- (scripts/make_icon.py). Black in the light theme too, as the icon is.
local MARK = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'>"
	.. "<path fill='#FFFFFF' d='M12 3L20 7L12 11L4 7Z"
	.. "M4 11L5 10.5L12 14L19 10.5L20 11L12 15ZM4 15L5 14.5L12 18L19 14.5L20 15L12 19Z'/>"
	.. "<path fill='#A6A6A4' d='M4 7L12 11V13.2L4 9.2ZM4 11L12 15V17.2L4 13.2ZM4 15L12 19V21.2L4 17.2Z'/>"
	.. "<path fill='#605F5F' d='M20 7L12 11V13.2L20 9.2ZM20 11L12 15V17.2L20 13.2ZM20 15L12 19V21.2L20 17.2Z'/>"
	.. "</svg>"

local function mark(): Node
	return ui.row {
		h = 40,
		pl = 6,
		pr = 4,
		gap = 8,
		items = "center",
		shrink = 0,
		ui.div {
			w = 22,
			h = 22,
			bg = "#000000",
			items = "center",
			justify = "center",
			ui.svg { code = MARK, w = 22, h = 22, aria_hidden = true },
		},
	}
end

return function(): Node
	return ui.row {
		role = "tablist",
		h = 40,
		w_full = true,
		window_drag = true,
		items = "end",
		gap = 2,
		pl = 8,
		-- Clear of Windows' minimize / maximize / close at the top right.
		pr = function()
			local area, buttons = ui.window.titlebar_area:get(), ui.window.controls:get()
			return if area and buttons and buttons.x >= area.x + area.width then buttons.width + 16 else 16
		end,
		mark(),
		ui.row {
			shrink = 1,
			min_w = 0,
			gap = 2,
			items = "end",
			h_full = true,
			ui.each(state.tabs, function(tab: state.Tab)
				return tab_view(tab)
			end, {
				key = function(tab: state.Tab)
					return tab.id
				end,
			}),
		},
		ui.row {
			shrink = 0,
			h = 40,
			items = "center",
			pl = 4,
			common.icon_button { label = "New tab (Ctrl+T)", icon = "plus", on_click = ui.action("new_tab"), size = 28 },
		},
		-- The rest of the strip: empty, so it drags the window.
		ui.div { grow = 1, h_full = true },
	}
end
