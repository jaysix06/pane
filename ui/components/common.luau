-- Shared building blocks in Pane's design language.

local state = require("../state")
local icons = require("./icons")
local dither = require("./dither")

local M = {}

-- A square ghost button with one of Pane's icons.
function M.icon_button(props: {
	label: string,
	icon: string,
	on_click: any,
	enabled: (() -> boolean)?,
	active: (() -> boolean)?,
	size: number?,
	icon_size: number?,
}): Node
	local size = props.size or 32
	local glyph, alive = icons.live(props.icon, props.icon_size or 16)
	return ui.button(dither.hover({
		tooltip = props.label,
		-- Below: above would cover the tab strip.
		tooltip_placement = { side = "bottom", align = "center", offset = 6 },
		label = props.label,
		disabled = if props.enabled
			then function()
				return not (props.enabled :: () -> boolean)()
			end
			else false,
		on_click = props.on_click,
		w = size,
		h = size,
		p = 0,
		bg = if props.active
			then function()
				return if (props.active :: () -> boolean)() then "$surface.raised" else "#00000000"
			end
			else "#00000000",
		color = if props.active
			then function()
				return if (props.active :: () -> boolean)() then "$accent" else "$text.secondary"
			end
			else "$text.secondary",
		hover = { color = "$text.primary" },
		active = { bg = "$accent", color = "$accent.text" },
		items = "center",
		justify = "center",
		shrink = 0,
		glyph,
	}, alive))
end

-- One of Pane's icons at a file's size, by a name that may change.
local function drawn(size: number, name: () -> string): Node
	return ui.svg {
		src = function()
			return if size >= 28 then icons.big_src(name()) else icons.src(name())
		end,
		w = size,
		h = size,
		shrink = 0,
		tint = "$text.primary",
		aria_hidden = true,
	}
end

-- A file's icon: Pane's own for folders and file types, the program's own,
-- dithered, for what has one (programs, shortcuts, icon files), from Rust's
-- icon service. `size` is 16, or the size of a tile (48, 64, 96, 128).
function M.file_icon(icon: () -> string, dir: () -> boolean, size: number, large: boolean?): Node
	local function own(): string?
		return icons.for_file(icon(), dir())
	end
	return ui.show(
		function()
			return own() ~= nil
		end,
		drawn(size, function()
			return own() or "file"
		end),
		ui.image {
			src = function()
				return (if large then "host:l/" else "host:s/") .. icon()
			end,
			w = size,
			h = size,
			fit = "contain",
			shrink = 0,
			dither = 1,
			fallback = drawn(size, function()
				return "app"
			end),
		}
	)
end

-- A grid tile's picture: the file's thumbnail once it is made (host:t/...),
-- dithered unless Settings → Thumbnails says otherwise; its icon until then
-- and for files without one.
function M.thumbnail(thumb: () -> string, icon: () -> string, dir: () -> boolean, size: number): Node
	-- The thumbnail that has loaded: Windows can't make one for every file,
	-- and one that never comes draws nothing.
	local loaded = ui.use_state("")
	local function picture(dots: number?): Node
		return ui.image {
			src = function()
				local t = thumb()
				return if t ~= "" then "host:" .. t else ""
			end,
			on_load = function()
				loaded:set(thumb())
			end,
			absolute = true,
			left = 0,
			top = 0,
			w = size,
			h = size,
			fit = "contain",
			dither = dots,
			saturate = if dots then 0 else 1,
		}
	end
	return ui.div {
		relative = true,
		w = size,
		h = size,
		shrink = 0,
		ui.show(function()
			local t = thumb()
			return t == "" or loaded:get() ~= t
		end, M.file_icon(icon, dir, size, true)),
		ui.show(function()
			return state.setting("dither_pictures") ~= false
		end, picture(1), picture(nil)),
	}
end

-- A menu entry with a check column (drawn as every menu row: menu_entry).
function M.check_item(label: string, checked: () -> boolean, on_click: () -> ()): Node
	return M.menu_entry(label, on_click, { checked = checked })
end

-- A plain menu entry, lined up with check items (an icon in their column).
function M.menu_item(label: string, on_click: () -> (), icon: string?): Node
	return M.menu_entry(label, on_click, { icon = icon })
end

-- A line between groups in a `ui.menu`.
function M.separator(): Node
	return ui.div { h = 1, my = 4, mx = 6, bg = "$border.subtle" }
end

-- Menus -------------------------------------------------------------------
-- Every menu in Pane (right-click, the toolbar's, the sidebar's) is drawn
-- the same way: a framed black panel, rows with an icon column, the label
-- and the key that does it. The row under the pointer is inverted.

-- The panel's look: `context_menu_style` on whatever opens one.
M.menu_style = {
	min_w = 220,
	p = 4,
	gap = 0,
	items = "stretch",
	bg = "$surface.overlay",
	border = 1,
	border_color = "$border.strong",
}

-- The same look as props for a `ui.menu` / `ui.submenu`.
function M.menu_props(props: { [any]: any }): { [any]: any }
	for k, v in M.menu_style do
		if props[k] == nil then
			props[k] = v
		end
	end
	return props
end

-- One row's look: its height, padding and hover.
local function entry_look(props: { [any]: any }): { [any]: any }
	props.h = 28
	props.px = 8
	props.text_size = 13
	props.color = "$text.primary"
	props.bg = "#00000000"
	props.hover = { bg = "$accent", color = "$accent.text" }
	props.focus = { bg = "$accent", color = "$accent.text", border = 0 }
	return props
end

export type EntryOptions = {
	-- One of Pane's icons, in the icon column.
	icon: string?,
	-- A check in the icon column while true (instead of the icon).
	checked: (() -> boolean)?,
	-- The key that does it ("Ctrl+C"), shown at the end.
	key: (() -> string)?,
	-- Destructive: its label is bold.
	danger: boolean?,
	-- Ends in a "›" (a submenu's row).
	more: boolean?,
}

-- A menu row: [icon] label ........ key
function M.menu_entry(label: string, on_click: (() -> ())?, opts: EntryOptions?): Node
	local o: EntryOptions = opts or {}
	local mark: Node = if o.checked
		then ui.div {
			w = 16,
			ui.show(o.checked, icons.icon("check", 16)),
		}
		else ui.div {
			w = 16,
			ui.show(o.icon ~= nil, icons.icon(o.icon or "dots", 16)),
		}
	return ui.menu_item(entry_look {
		label = label,
		on_click = on_click,
		ui.row {
			gap = 9,
			items = "center",
			w_full = true,
			mark,
			ui.text { label, grow = 1, weight = if o.danger then 600 else 400 },
			if o.key
				then ui.text {
					o.key,
					text_size = 11,
					opacity = 0.6,
					pl = 20,
				}
				else nil,
			if o.more then ui.div { pl = 12, icons.icon("chevron", 12) } else nil,
		},
	})
end

-- A submenu: a row with "›" that opens `items` beside it. `open` is a
-- state the menu writes back as it closes.
function M.menu_sub(label: string, open: any, items: { Node }, icon: string?): Node
	local props = M.menu_props {
		open = open,
		label = label,
		trigger = M.menu_entry(label, nil, { icon = icon, more = true }),
	}
	for _, it in items do
		table.insert(props, it)
	end
	return ui.submenu(props)
end

-- A line between groups of rows.
function M.menu_line(): Node
	return ui.separator { h = 1, my = 4, mx = 6, bg = "$border.subtle" }
end

-- One of a few options side by side, the chosen one inverted. (zgx's own
-- segmented control has rounded corners that can't be turned off.)
function M.segmented(props: {
	label: string,
	options: { { label: string, value: any } },
	value: () -> any,
	on_change: (value: any) -> (),
}): Node
	local row: { [any]: any } = {
		role = "radiogroup",
		label = props.label,
		focus_group = "horizontal",
		border = 1,
		border_color = "$border.strong",
		shrink = 0,
		self = "start",
	}
	for i, o in props.options do
		local function chosen(): boolean
			return props.value() == o.value
		end
		row[i] = ui.row(dither.hover({
			role = "radio",
			focusable = true,
			label = o.label,
			checked = chosen,
			on_click = function()
				props.on_change(o.value)
			end,
			h = 28,
			px = 14,
			items = "center",
			border_sides = { 0, 0, 0, if i > 1 then 1 else 0 },
			border_color = "$border.strong",
			bg = function()
				return if chosen() then "$accent" else "#00000000"
			end,
			color = function()
				return if chosen() then "$accent.text" else "$text.secondary"
			end,
			ui.text { o.label },
		}))
	end
	return ui.row(row)
end

-- A framed card.
function M.card(props: { [string]: any }): Node
	local node = table.clone(props)
	node.bg = node.bg or "$surface.base"
	node.border = node.border or 1
	node.border_color = node.border_color or "$border.subtle"
	return ui.column(node)
end

-- A small mono caption ("LABEL" style) for section headers.
function M.caption(text: string): Node
	return ui.text {
		string.upper(text),
		font = "$font.mono",
		text_size = 10.5,
		letter_spacing = 1.2,
		color = "$text.tertiary",
	}
end

-- The mark of the current place or a selected item: put it first in a
-- relative row.
M.pip = dither.selected

return M
