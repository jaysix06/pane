-- Pane's window: tabs in the title bar, a toolbar, the sidebar beside the
-- folder view, and a status bar. Rust owns the model (state.luau says what
-- it publishes); this file lays it out and maps keys to actions.

local state = require("./state")
local theme = require("./theme")
local Tabs = require("./components/tabs")
local Toolbar = require("./components/toolbar")
local Sidebar = require("./components/sidebar")
local Views = require("./components/views")
local Overview = require("./components/overview")
local Preview = require("./components/preview")
local customize = require("./components/customize")
local confirm = require("./components/confirm")
local shortcuts = require("./shortcuts")
local settings_window = require("./settings")
local OpsPanel = require("./components/ops_panel")
local update_modal = require("./components/update_modal")
local about = require("./components/about")
local meter = require("./components/meter")
local icons = require("./components/icons")
local toast = require("./components/toast")
local whats_new = require("./components/whats_new")

-- Black or white as Settings say (theme.luau), and icons that move only if
-- motion is on.
theme.follow(state.setting)
icons.motion = theme.motion(state.setting)

-- Messages from Rust (an error, a recovered settings file) as toasts.
local last_toast = 0
ui.effect(function()
	local t = state.toast:get()
	if t and t.at ~= last_toast then
		last_toast = t.at
		toast.show(t.message)
	end
end)

-- Window-wide shortcuts, as Explorer has them.
local function on_key(e): boolean
	if e.editing then
		return false
	end
	-- A rename field has the keyboard; if its row is gone, let go.
	if state.renaming:peek() ~= nil then
		local id = state.renaming:peek()
		if state.rows:index_of("id", id) ~= nil then
			return false
		end
		state.renaming:set(nil)
	end
	local key = e.key
	local ctrl = e.ctrl or e.meta
	-- The person's keys (Settings → Keyboard shortcuts), then the fixed ones.
	local pressed = shortcuts.key_of(e)
	local command = if pressed then shortcuts.command_for(pressed) else nil
	if command then
		command.run()
	elseif key == "Enter" then
		if ui.now() - state.rename_ended_at < 400 then
			return true
		end
		if state.sel:peek().count > 0 then
			ui.invoke("open_selection")
		end
	elseif key == "Escape" then
		ui.invoke("select_none")
	elseif ctrl and #key == 1 and key >= "1" and key <= "9" then
		local n = tonumber(key) :: number
		ui.invoke("switch_tab", if n == 9 then #state.tabs:peek() else n)
	else
		return false
	end
	return true
end

-- The footer: running file operations (ops_panel.luau) and the drive's free
-- space with a mini meter (a click opens the Overview). How many items and
-- what's selected are in the command row already (the folder's title, the
-- selection chip), so the footer doesn't say them again. The operations
-- cell gives way first when the window narrows.

local function divider(show: (() -> boolean)?): Node
	local line = ui.div { w = 1, h = 14, shrink = 0, bg = "$border.subtle" }
	return if show then ui.show(show, line) else line
end

-- The drive the folder on screen is on, from the sidebar's places.
local current_drive = ui.computed(function(): state.Place?
	local n = state.nav:get()
	local p = state.places:get()
	if n == nil or p == nil or n.this_pc or n.overview or n.path == nil then
		return nil
	end
	local letter = string.lower(string.sub(n.path, 1, 2))
	if string.sub(letter, 2, 2) ~= ":" then
		return nil
	end
	for _, d in p.drives do
		if string.lower(string.sub(d.path, 1, 2)) == letter then
			return d
		end
	end
	return nil
end)

local function space_cell(): Node
	local function d(): any
		return current_drive:get()
	end
	return ui.button {
		label = "Storage",
		tooltip = ui.text {
			function()
				local x = d()
				return if x then `{x.label}: {x.used_of or ""}. Click for the Storage Overview.` else ""
			end,
			literal = true,
		},
		on_click = function()
			local x = d()
			if x then
				ui.invoke("navigate", "::overview")
				ui.invoke("storage_select", string.upper(string.sub(x.path, 1, 2)))
			end
		end,
		h = 22,
		px = 8,
		gap = 8,
		items = "center",
		shrink = 0,
		bg = "#00000000",
		color = "$text.tertiary",
		hover = { bg = "$hover", color = "$text.secondary" },
		ui.text {
			function()
				local x = d()
				return if x then string.upper(string.sub(x.path, 1, 2)) else ""
			end,
			font = "$font.mono",
			text_size = 11.5,
			color = "$text.secondary",
		},
		meter.meter {
			data = function()
				local x = d()
				return meter.drive_data(state.storage:get(), if x then string.sub(x.path, 1, 2) else "", if x then x.used or 0 else 0)
			end,
			motion = theme.motion(state.setting),
			dot = 4,
			gap = 1,
			w = 64,
			h = 9,
			shrink = 0,
			label = "Drive space",
		},
		ui.text {
			function()
				local x = d()
				return if x then x.free_text or "" else ""
			end,
			font = "$font.mono",
			text_size = 11.5,
		},
	}
end

local function status_bar(): Node
	local function has_drive(): boolean
		return current_drive:get() ~= nil
	end
	return ui.row {
		h = 28,
		w_full = true,
		pl = 14,
		pr = 6,
		gap = 6,
		items = "center",
		border_sides = { 1, 0, 0, 0 },
		border_color = "$border.subtle",
		ui.show(OpsPanel.active, ui.row {
			gap = 6,
			min_w = 0,
			max_w = 520,
			shrink = 100,
			items = "center",
			OpsPanel.cell("folder"),
		}),
		ui.div { grow = 1 },
		divider(function()
			return has_drive() and OpsPanel.active()
		end),
		ui.show(has_drive, space_cell()),
	}
end

-- On the Overview the footer only shows file operations (its cleanup runs one).
local function overview_footer(): Node
	return ui.show(OpsPanel.active, ui.row {
		h = 28,
		w_full = true,
		px = 6,
		items = "center",
		justify = "end",
		border_sides = { 1, 0, 0, 0 },
		border_color = "$border.subtle",
		OpsPanel.cell("overview"),
	})
end

-- Split view ------------------------------------------------------------------
-- Each side has its own folder view (views.luau); without a split only the
-- active one shows. A bar over each says where it is, inverted on the side
-- the commands act on. The line between them drags.

-- The left side's part of the width.
local left_part = ui.state("split_left", 0.5)
local sides_ref = ui.ref()

local function side_bar(i: number): Node
	local side = state.for_side(i)
	local function here(): boolean
		return state.side:get() == i
	end
	local function place(): any
		local n = side.nav:get()
		return n
	end
	return ui.row {
		role = "button",
		label = function()
			local n = place()
			return if n then n.address else ""
		end,
		on_click = function()
			ui.invoke("focus_side", i)
		end,
		w_full = true,
		shrink = 0,
		h = 26,
		pl = 12,
		pr = 2,
		gap = 8,
		items = "center",
		bg = function()
			return if here() then "$accent" else "$surface.raised"
		end,
		color = function()
			return if here() then "$accent.text" else "$text.secondary"
		end,
		border_sides = { 0, 0, 1, 0 },
		border_color = "$border",
		ui.text {
			function()
				local n = place()
				if n == nil then
					return ""
				elseif n.search then
					return `Results for "{n.search}"`
				end
				-- The last few folders: a long path would be cut to "C:…".
				local parts = {}
				local from = math.max(1, #n.crumbs - 2)
				for k = from, #n.crumbs do
					table.insert(parts, n.crumbs[k].label)
				end
				return (if from > 1 then "… › " else "") .. table.concat(parts, " › ")
			end,
			literal = true,
			truncate = true,
			grow = 1,
			min_w = 0,
			text_size = 12,
		},
		ui.text {
			function()
				local n = place()
				return if n and n.overview then "" else (side.status:get() :: any).items or ""
			end,
			text_size = 11,
			opacity = 0.7,
			shrink = 0,
		},
		ui.button {
			label = "Close this side",
			tooltip = "Close this side",
			on_click = function()
				ui.invoke("close_side", i)
			end,
			w = 22,
			h = 22,
			p = 0,
			shrink = 0,
			bg = "#00000000",
			color = "currentColor",
			hover = { bg = "#00000000", opacity = 0.5 },
			items = "center",
			justify = "center",
			icons.icon("close", 12),
		},
	}
end

local function side_pane(i: number): Node
	local side = state.for_side(i)
	return ui.show(
		function()
			return state.split:get() or state.side:get() == i
		end,
		ui.column {
			basis = 0,
			grow = function()
				if not state.split:get() then
					return 1
				end
				return if i == 1 then left_part:get() else 1 - left_part:get()
			end,
			-- Room for names before the preview pane takes more.
			min_w = function()
				return if state.split:get() then 220 else 360
			end,
			h_full = true,
			ui.show(function()
				return state.split:get()
			end, side_bar(i)),
			ui.show(function()
				local n = side.nav:get()
				return n ~= nil and n.overview == true
			end, Overview(i), Views(i)),
		}
	)
end

local function split_line(): Node
	local from: { x: number, part: number }? = nil
	return ui.show(
		function()
			return state.split:get()
		end,
		ui.div {
			w = 5,
			h_full = true,
			shrink = 0,
			bg = "$surface.base",
			border_sides = { 0, 1, 0, 1 },
			border_color = "$border",
			hover = { bg = "$accent" },
			cursor = "col_resize",
			label = "Resize the sides",
			on_press = function(e)
				from = { x = e.x, part = left_part:peek() }
			end,
			on_pointer_move = function(e)
				local el = sides_ref:peek()
				if from and el and el.width > 0 then
					left_part:set(math.clamp(from.part + (e.x - from.x) / el.width, 0.2, 0.8))
				end
			end,
			on_release = function()
				from = nil
			end,
			on_double_click = function()
				left_part:set(0.5)
			end,
		}
	)
end

local function is_overview(): boolean
	local n = state.nav:get()
	return n ~= nil and n.overview == true
end

return ui.column {
	w_full = true,
	h_full = true,
	bg = "$surface.base",
	on_key = on_key,
	-- Drag-select keeps following the pointer outside the folder view.
	on_pointer_move = function(e)
		local f = state.root_pointer.move
		if f then
			f(e)
		end
	end,
	on_release = function(e)
		local f = state.root_pointer.release
		if f then
			f(e)
		end
	end,
	on_hover = function(inside: boolean)
		local f = state.root_pointer.release
		if not inside and f then
			f(nil)
		end
	end,
	-- The mouse's back and forward buttons.
	on_aux_click = function(e)
		if e.button == 4 then
			ui.invoke("back")
		elseif e.button == 5 then
			ui.invoke("forward")
		end
	end,
	Tabs(),
	ui.column {
		grow = 1,
		w_full = true,
		min_h = 0,
		Toolbar.nav(),
		ui.row {
			grow = 1,
			w_full = true,
			min_h = 0,
			Sidebar(),
			ui.column {
				grow = 1,
				min_w = 0,
				h_full = true,
				Toolbar.commands(),
				ui.column {
					grow = 1,
					w_full = true,
					min_h = 0,
					bg = "$surface.base",
					border_sides = { 1, 0, 0, 1 },
					border_color = "$border.subtle",
					overflow = "hidden",
					relative = true,
					ui.row {
						grow = 1,
						w_full = true,
						min_h = 0,
						ui.row {
							ref = sides_ref,
							grow = 1,
							min_w = 0,
							h_full = true,
							side_pane(1),
							split_line(),
							side_pane(2),
						},
						ui.show(function()
							return state.setting("preview_pane") == true and not state.split:get() and not is_overview()
						end, Preview.pane()),
					},
					ui.show(is_overview, overview_footer(), status_bar()),
				},
			},
		},
	},
	customize.sheet(),
	confirm.dialog(),
	update_modal.dialog(),
	about.dialog(),
	whats_new.dialog(),
	Preview.quick_look(),
	toast.host(),
}
