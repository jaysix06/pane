-- What's new: opens by itself after an update, on every version since the
-- one last run. The update banner opens it on the release it offers, and
-- About on all of them. Rust: crates/pane-app/src/changelog.rs.

local state = require("../state")
local dither = require("./dither")
local icons = require("./icons")

local M = {}

type Item = { name: string, text: string, depth: number }
type Entry = { version: string, date: string, intro: string, sections: { { title: string, items: { Item } } } }

M.open = ui.state("open", false)
-- "updated", "offer" or "history".
local mode = ui.state("mode", "history")
-- A script reload mustn't announce the update again.
local announced = ui.state("announced", false)

local function show(what: string)
	mode:set(what)
	M.open:set(true)
end

function M.history()
	show("history")
end

function M.offer()
	show("offer")
end

ui.effect(function()
	local log = state.changelog:get()
	if log and log.fresh > 0 and not announced:peek() then
		announced:set(true)
		-- Once the window has drawn.
		ui.after(500, function()
			show("updated")
		end)
	end
end)

local MONTHS = { "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec" }
local function nice_date(iso: string): string
	local y, m, d = string.match(iso, "^(%d+)-(%d+)-(%d+)$")
	local month = if m then MONTHS[tonumber(m) :: number] else nil
	return if month then `{month} {tonumber(d)}, {y}` else iso
end

local function item_row(item: Item): Node
	return ui.row {
		w_full = true,
		gap = 10,
		items = "start",
		pl = if item.depth > 1 then 18 else 0,
		ui.show(item.depth > 0, ui.div {
			w = 6,
			h = 6,
			mt = 6,
			shrink = 0,
			bg = if item.depth > 1 then "#00000000" else "$accent",
			border = 1,
			border_color = "$accent",
		}),
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 2,
			ui.show(item.name ~= "", ui.text { item.name, literal = true, weight = 600, wrap = true }),
			ui.show(item.text ~= "", ui.text {
				item.text,
				literal = true,
				wrap = true,
				color = "$text.secondary",
				text_size = 12.5,
			}),
		},
	}
end

local function entry_view(entry: Entry, heading: boolean): Node
	local col: { [any]: any } = { w_full = true, gap = 18 }
	if heading then
		table.insert(col, ui.row {
			w_full = true,
			gap = 10,
			items = "center",
			ui.text { entry.version, literal = true, weight = 700, text_size = 16 },
			ui.text { nice_date(entry.date), literal = true, color = "$text.tertiary", text_size = 11.5 },
			ui.div { grow = 1, h = 1, bg = "$border.subtle" },
		})
	end
	if entry.intro ~= "" then
		table.insert(col, ui.text { entry.intro, literal = true, wrap = true })
	end
	for _, s in entry.sections do
		local part: { [any]: any } = {
			w_full = true,
			gap = 12,
			ui.row {
				ui.text {
					string.upper(s.title),
					literal = true,
					px = 7,
					py = 2,
					bg = "$accent",
					color = "$accent.text",
					weight = 600,
					text_size = 10.5,
					letter_spacing = 1,
				},
			},
		}
		for _, item in s.items do
			table.insert(part, item_row(item))
		end
		table.insert(col, ui.column(part))
	end
	return ui.column(col)
end

local function body(): Node
	-- Read once: it doesn't change under someone reading it.
	local what = mode:peek()
	local log = state.changelog:peek() or { entries = {}, fresh = 0, from = "", current = "" }
	local update = state.update:peek()
	local entries: { Entry } = log.entries
	local title, sub = "What's new", `You have Pane {log.current}`
	if what == "updated" then
		entries = { table.unpack(log.entries, 1, log.fresh) }
		title = `Pane {log.current}`
		sub = if log.from ~= "" then `Updated from {log.from}` else "Pane has been updated"
	elseif what == "offer" and update then
		entries = { update.changes }
		title = `Pane {update.version}`
		sub = `What you get. You have {update.current}`
	end
	local list: { [any]: any } = { w_full = true, px = 24, py = 22, gap = 34 }
	for _, e in entries do
		table.insert(list, entry_view(e, #entries > 1))
	end
	local size = ui.window.size:peek()
	local room = if size and size.height then size.height - 80 else 560
	return ui.column {
		w = 560,
		h = math.clamp(room, 300, 640),
		relative = true,
		bg = "$surface.overlay",
		border = 1,
		border_color = "$border.strong",
		ui.column {
			w_full = true,
			relative = true,
			shrink = 0,
			h = 132,
			px = 24,
			pb = 18,
			gap = 4,
			justify = "end",
			border_sides = { 0, 0, 1, 0 },
			border_color = "$border.strong",
			dither.field(132, 0.75, 0.3),
			items = "start",
			-- On the background's colour, so no dots run through the words.
			ui.text { title, literal = true, weight = 700, text_size = 28, bg = "$surface.overlay", px = 8, ml = -8 },
			ui.text { sub, literal = true, color = "$text.secondary", text_size = 12.5, bg = "$surface.overlay", px = 8, py = 2, ml = -8 },
		},
		ui.scroll { w_full = true, grow = 1, min_h = 0, scrollbar = true, ui.column(list) },
		ui.row {
			w_full = true,
			shrink = 0,
			px = 24,
			py = 14,
			justify = "end",
			border_sides = { 1, 0, 0, 0 },
			border_color = "$border.subtle",
			ui.button {
				label = "Close",
				on_click = ui.set(M.open, false),
				on_mount = function(el)
					el:focus()
				end,
				px = 16,
				h = 32,
				gap = 8,
				items = "center",
				bg = "$accent",
				color = "$accent.text",
				hover = { bg = "$accent.hover" },
				icons.icon("check", 16),
				ui.text { if what == "updated" then "Got it" else "Close", weight = 600 },
			},
		},
		dither.reveal(nil, 6, 380),
	}
end

function M.dialog(): Node
	return ui.modal {
		open = M.open,
		label = "What's new",
		w = 560,
		p = 0,
		bg = "#00000000",
		build = body,
	}
end

return M
