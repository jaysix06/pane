-- The sidebar: Overview (the storage home), pinned folders, the user's
-- folders, and drives with small block meters. The current place gets the
-- dither of a selected item. Ctrl+click or middle click opens in a new tab.

local state = require("../state")
local theme = require("../theme")
local common = require("./common")
local icons = require("./icons")
local dither = require("./dither")
local meter = require("./meter")
local update_modal = require("./update_modal")
local about = require("./about")
local shortcuts = require("../shortcuts")

local function is_here(path: string): () -> boolean
	return function()
		local n = state.nav:get()
		return n ~= nil and string.lower(n.path) == string.lower(path)
	end
end

local function open_place(path: string)
	return function(e)
		if e and e.ctrl then
			ui.invoke("navigate_new_tab", path)
		else
			ui.invoke("navigate", path)
		end
	end
end

-- One row: icon and label.
local function row(props: {
	label: string,
	path: string,
	here: () -> boolean,
	icon: string,
	extra: Node?,
	-- Shown in place of the plain label (a drive's name and free space).
	title: Node?,
	menu: (() -> { Node })?,
	h: number?,
	-- A row that isn't a place to go (the Recycle Bin): what a click does,
	-- and what files dropped on it do.
	on_open: (() -> ())?,
	on_paths: ((paths: { string }) -> ())?,
}): Node
	local function take(paths: { string })
		if props.on_paths then
			props.on_paths(paths)
		elseif string.sub(props.path, 1, 2) ~= "::" then
			ui.invoke("drop", { paths = paths, target = props.path, copy = ui.modifiers.control:peek() })
		end
	end
	local glyph, alive = icons.live(props.icon, 16)
	return ui.row(dither.hover({
		role = "link",
		label = props.label,
		selected = props.here,
		relative = true,
		w_full = true,
		h = props.h or 32,
		pl = 12,
		pr = 8,
		gap = 10,
		items = "center",
		color = function()
			return if props.here() then "$text.primary" else "$text.secondary"
		end,
		hover = { color = "$text.primary" },
		on_click = if props.on_open
			then function()
				(props.on_open :: () -> ())()
			end
			else open_place(props.path),
		-- A place takes dropped files (moved within a drive, copied across)
		-- and opens when a drag rests on it.
		drop_when = function(payload: any)
			return type(payload) == "table"
				and payload.paths ~= nil
				and (props.on_paths ~= nil or string.sub(props.path, 1, 2) ~= "::")
		end,
		on_drop = function(payload: any)
			take(payload.paths)
		end,
		on_file_drop = function(files)
			local paths = {}
			for _, f in files do
				table.insert(paths, f.path)
			end
			take(paths)
		end,
		on_drag_spring = function()
			if props.on_open then
				return false
			end
			ui.invoke("navigate", props.path)
			return true
		end,
		on_aux_click = function(e)
			if e.button == "middle" and not props.on_open then
				ui.invoke("navigate_new_tab", props.path)
			end
		end,
		context_menu = props.menu,
		context_menu_style = common.menu_style,
		common.pip(props.here),
		glyph,
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 4,
			props.title or ui.text { props.label, literal = true, truncate = true },
			props.extra,
		},
	}, alive))
end

-- The person's own folders have icons of their own; a pinned one is a folder.
local FOLDER_ICONS: { [string]: string } = {
	Home = "home",
	Desktop = "desktop",
	Downloads = "download",
	Documents = "doc",
	Pictures = "image",
	Music = "music",
	Videos = "video",
}

local function place_row(place: state.Place): Node
	local here = is_here(place.path)
	return row {
		label = place.label,
		path = place.path,
		here = here,
		icon = FOLDER_ICONS[place.label] or "folder",
		menu = function()
			return {
				common.menu_entry("Open in new tab", function()
					ui.invoke("navigate_new_tab", place.path)
				end, { icon = "plus" }),
				common.menu_line(),
				if place.pinned
					then common.menu_entry("Unpin from Quick access", function()
						ui.invoke("unpin", place.path)
					end, { icon = "pin" })
					else common.menu_entry("Pin to Quick access", function()
						ui.invoke("pin", place.path)
					end, { icon = "pin" }),
			}
		end,
	}
end

-- Whether the folder on screen is on drive `place` (its root or below).
local function on_drive(place: state.Place): () -> boolean
	local letter = string.lower(string.sub(place.path, 1, 2))
	return function()
		local n = state.nav:get()
		return n ~= nil
			and not n.this_pc
			and not n.overview
			and n.path ~= nil
			and string.lower(string.sub(n.path, 1, 2)) == letter
	end
end

-- A drive: its name with the free space right-aligned, a row of blocks
-- (its category breakdown once the Overview has scanned it), and
-- "352 of 476 GB used". The drive the folder on screen is on gets a
-- bold name and brighter free space.
local function drive_row(place: state.Place): Node
	local here = is_here(place.path)
	local current = on_drive(place)
	return row {
		label = place.label,
		path = place.path,
		here = here,
		h = 62,
		icon = "drive",
		title = ui.row {
			w_full = true,
			gap = 8,
			items = "center",
			ui.text {
				place.label,
				literal = true,
				truncate = true,
				grow = 1,
				min_w = 0,
				weight = function()
					return if current() then 600 else 400
				end,
			},
			-- "123 GB" (the line below says "used"): the name keeps its letter.
			ui.text {
				(string.gsub(place.free_text or "", " free$", "")),
				literal = true,
				font = "$font.mono",
				text_size = 10.5,
				shrink = 0,
				color = function()
					return if current() then "$accent" else "$text.tertiary"
				end,
			},
		},
		extra = ui.column {
			gap = 4,
			w_full = true,
			meter.meter {
				data = function()
					return meter.drive_data(state.storage:get(), string.sub(place.path, 1, 2), place.used or 0)
				end,
				motion = theme.motion(state.setting),
				dot = 4,
				gap = 2,
				w_full = true,
				h = 10,
				label = `{place.label}: {math.floor((place.used or 0) * 100)}% used`,
			},
			ui.text {
				place.used_of or place.detail or "",
				literal = true,
				font = "$font.mono",
				text_size = 10.5,
				color = "$text.tertiary",
				truncate = true,
			},
		},
	}
end

-- The Recycle Bin: how full it is; a click opens it in a tab (restore or
-- delete for good there), files dropped on it go there.
local function recycle_info(): any
	local p = state.places:get()
	return if p then (p :: any).recycle else nil
end

local function recycle_row(): Node
	return ui.show(
		function()
			return recycle_info() ~= nil
		end,
		ui.column {
			w_full = true,
			pb = 12,
			row {
				label = "Recycle Bin",
				path = "::recycle",
				here = state.in_recycle,
				icon = "trash",
				h = 44,
				extra = ui.text {
					function()
						local r = recycle_info()
						return if r then r.detail else ""
					end,
					font = "$font.mono",
					text_size = 10.5,
					color = "$text.tertiary",
					truncate = true,
				},
				on_open = function()
					ui.invoke("navigate", "::recycle")
				end,
				on_paths = function(paths: { string })
					ui.invoke("recycle", { paths = paths })
				end,
				menu = function()
					local items = {
						common.menu_entry("Open in new tab", function()
							ui.invoke("navigate_new_tab", "::recycle")
						end, { icon = "plus" }),
						common.menu_entry("Open in File Explorer", function()
							ui.invoke("open_recycle_bin")
						end, { icon = "external" }),
					}
					local r = recycle_info()
					if r and r.count > 0 then
						table.insert(items, common.menu_line())
						table.insert(
							items,
							common.menu_entry("Empty Recycle Bin", function()
								ui.invoke("empty_recycle_bin")
							end, { icon = "trash", danger = true })
						)
					end
					return items
				end,
			},
		}
	)
end

local function section(title: string, list: () -> { state.Place }, build: (state.Place) -> Node): Node
	local items = ui.computed(list)
	return ui.show(
		function()
			return #items:get() > 0
		end,
		ui.column {
			w_full = true,
			gap = 1,
			pb = 12,
			ui.div { px = 12, pt = 2, pb = 6, common.caption(title) },
			ui.each(items, function(place: state.Place)
				return build(place)
			end),
		}
	)
end

local function places_field(name: string): () -> { state.Place }
	return function()
		local p = state.places:get()
		if p == nil or (name == "drives" and p.show_drives == false) then
			return {}
		end
		return (p :: any)[name]
	end
end

-- The update card: anchored at the sidebar's foot inverted
-- while a newer release is out. It follows the update's phase: available
-- ("Get the update" downloads it and shows the dialog), downloading (its
-- progress; click to see the dialog), ready ("Update now"), or failed.
-- Rust: crates/pane-app/src/updates.rs.
local function card_button(label: string, icon: string, on_click: () -> ()): Node
	return ui.button {
		label = label,
		on_click = on_click,
		w_full = true,
		h = 30,
		gap = 6,
		bg = "$accent.text",
		color = "$accent",
		hover = { opacity = 0.8 },
		items = "center",
		justify = "center",
		icons.icon(icon, 16),
		ui.text { label, weight = 600, text_size = 12.5 },
	}
end

local function update_card(): Node
	local function u(): any
		return state.update:get() or {}
	end
	local function phase(): string
		return u().phase or "available"
	end
	local titles = {
		available = "Update available",
		downloading = "Downloading update",
		ready = "Update ready",
		error = "Update failed",
	}
	return ui.show(
		function()
			return state.update:get() ~= nil
		end,
		ui.column {
			w_full = true,
			p = 12,
			gap = 10,
			bg = "$accent",
			color = "$accent.text",
			role = "status",
			label = function()
				return `{titles[phase()] or ""}: Pane {u().version or ""}`
			end,
			on_mount = function(el)
				if theme.motion(state.setting)() then
					anime.animate(el, { opacity = { 0, 1 }, translateY = { 12, 0 }, duration = 420, ease = "out(4)" })
				end
			end,
			ui.row {
				w_full = true,
				gap = 8,
				items = "center",
				ui.switch(phase, {
					available = icons.icon("sparkle", 16, "$accent.text"),
					downloading = icons.icon("download", 16, "$accent.text"),
					ready = icons.icon("check", 16, "$accent.text"),
					error = icons.icon("warning", 16, "$accent.text"),
				}),
				ui.text {
					function()
						return titles[phase()] or ""
					end,
					weight = 700,
					grow = 1,
				},
				-- Only an update that is merely available can be put off.
				ui.show(
					function()
						return phase() == "available"
					end,
					ui.button {
						label = "Later",
						tooltip = "Not now (hides this version)",
						on_click = ui.action("update_dismiss"),
						w = 22,
						h = 22,
						p = 0,
						bg = "#00000000",
						color = "$accent.text",
						hover = { opacity = 0.6 },
						items = "center",
						justify = "center",
						icons.icon("close", 12, "$accent.text"),
					}
				),
			},
			ui.text {
				function()
					local x = u()
					local p = phase()
					if p == "downloading" then
						return `{x.done_text or ""} of {x.total_text or ""}`
					elseif p == "ready" then
						return `Pane {x.version} is downloaded. Restart to finish.`
					elseif p == "error" then
						return "The download didn't finish."
					end
					return `Pane {x.version} is out. You have {x.current}.`
				end,
				text_size = 12,
				wrap = true,
				opacity = 0.85,
			},
			ui.show(
				function()
					return phase() == "downloading"
				end,
				ui.div {
					w_full = true,
					h = 6,
					border = 1,
					border_color = "$accent.text",
					overflow = "hidden",
					ui.div {
						h_full = true,
						w = function()
							return `{math.max(2, math.floor((u().progress or 0) * 100))}%`
						end,
						bg = "$accent.text",
					},
				}
			),
			ui.switch(phase, {
				available = card_button("Get the update", "download", update_modal.start),
				downloading = card_button("Show progress", "download", function()
					update_modal.open:set(true)
				end),
				ready = card_button("Update now", "refresh", function()
					ui.invoke("update_install")
				end),
				error = card_button("Try again", "refresh", update_modal.start),
			}),
		}
	)
end

-- The sidebar's foot, as in Windows 11's own apps: Settings always one
-- click away (it was only in More), and About beside it.
local function footer(): Node
	local gear, gear_alive = icons.live("settings", 16)
	return ui.row {
		w_full = true,
		px = 8,
		pt = 4,
		pb = 8,
		gap = 2,
		items = "center",
		ui.button(dither.hover({
			label = "Settings",
			tooltip = shortcuts.hint("settings"),
			on_click = function()
				shortcuts.open_settings()
			end,
			grow = 1,
			h = 32,
			px = 12,
			gap = 10,
			items = "center",
			bg = "#00000000",
			color = "$text.secondary",
			hover = { color = "$text.primary" },
			active = { bg = "$accent", color = "$accent.text" },
			gear,
			ui.text { "Settings", text_size = 13, grow = 1 },
		}, gear_alive)),
		common.icon_button { label = "About Pane", icon = "info", on_click = about.show, size = 32 },
	}
end

return function(): Node
	return ui.column {
		w = 240,
		h_full = true,
		shrink = 0,
		ui.scroll {
		w_full = true,
		grow = 1,
		min_h = 0,
		px = 8,
		pb = 8,
		gap = 0,
		ui.column {
			w_full = true,
			pb = 12,
			row {
				label = "Overview",
				path = "::overview",
				here = function()
					local n = state.nav:get()
					return n ~= nil and n.overview == true
				end,
				icon = "overview",
			},
		},
		section("Quick access", places_field("pinned"), place_row),
		section("Folders", places_field("known"), place_row),
		recycle_row(),
		ui.column {
			w_full = true,
			gap = 1,
			ui.div { px = 12, pt = 2, pb = 6, common.caption("This PC") },
			row {
				label = "All drives",
				path = "::thispc",
				here = function()
					local n = state.nav:get()
					return n ~= nil and n.this_pc == true
				end,
				icon = "computer",
			},
			ui.each(ui.computed(places_field("drives")), function(place: state.Place)
				return drive_row(place)
			end),
		},
	},
		ui.div { w_full = true, px = 8, pb = 4, update_card() },
		ui.div { h = 1, mx = 16, bg = "$border.subtle", shrink = 0 },
		footer(),
	}
end
