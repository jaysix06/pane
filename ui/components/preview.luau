-- The preview pane beside the file list (Alt+P): the selected item's picture,
-- the start of a text or code file, or its icon, with its details below.
-- Rust publishes what to show (crates/pane-app/src/preview.rs). Quick Look
-- (Space) shows the same large, over the window.

local state = require("../state")
local common = require("./common")
local dither = require("./dither")
local theme = require("../theme")
local highlight = require("./highlight")

-- Its width is a setting, dragged at its left edge (double click: back
-- to the usual width).
local WIDTH = 320
local MIN_W, MAX_W = 220, 720
local dragging = ui.state("preview_drag", nil :: number?)

local function width(): number
	return dragging:get() or state.setting("preview_width") or WIDTH
end

local function edge(): Node
	local start: { x: number, w: number }? = nil
	local function save(w: number)
		ui.invoke("set_setting", { key = "preview_width", value = math.floor(w + 0.5) })
		ui.after(150, function()
			dragging:set(nil)
		end)
	end
	return ui.div {
		absolute = true,
		left = -4,
		top = 0,
		bottom = 0,
		w = 8,
		cursor = "col_resize",
		label = "Resize preview",
		on_press = function(e)
			start = { x = e.x, w = width() }
		end,
		on_pointer_move = function(e)
			local st = start
			if st then
				dragging:set(math.clamp(st.w - (e.x - st.x), MIN_W, MAX_W))
			end
		end,
		on_release = function()
			local w = dragging:peek()
			start = nil
			if w then
				save(w)
			end
		end,
		on_double_click = function()
			dragging:set(WIDTH)
			save(WIDTH)
		end,
	}
end

local function p(): any
	return state.preview:get()
end

local function field(name: string): () -> any
	return function()
		local x = p()
		return if x then x[name] else nil
	end
end

local function is_content(kind: string): () -> boolean
	return function()
		local x = p()
		return x ~= nil and x.state == "item" and x.content == kind
	end
end

-- A sentence in the middle of the pane: nothing selected, or several.
local function message(): Node
	return ui.column {
		grow = 1,
		w_full = true,
		items = "center",
		justify = "center",
		px = 24,
		ui.text {
			function()
				local x = p()
				if x and x.state == "many" then
					return `{x.count} items selected`
				end
				return "Select a file to preview."
			end,
			color = "$text.tertiary",
			align = "center",
			wrap = true,
		},
	}
end

-- The picture, one bit deep: white blocks where it's light. Each block turns
-- to the real picture as `layerParam0` passes its threshold, from the
-- pointer outwards (layerParam1, 2).
local one_bit = ui.layer_shader(dither.WGSL .. [[
fn layer(input: LayerInput) -> vec4<f32> {
	let cell = floor(input.p / 2.0);
	let b = bayer(cell);
	let origin = input.params[0].yz * input.size;
	let far = length(input.p - origin) / max(length(input.size), 1.0);
	let shown = clamp(input.params[0].x * 2.0 - far, 0.0, 1.0);
	if (b < shown) { return input.color; }
	let c = zgx_sample((cell + vec2<f32>(0.5)) * 2.0);
	let light = dot(c.rgb, vec3<f32>(0.299, 0.587, 0.114));
	// A little contrast, so greys don't all land on the same half-tone.
	let v = clamp((light - 0.5) * 1.25 + 0.5, 0.02, 1.0);
	return vec4<f32>(vec3<f32>(select(0.0, 1.0, b < v)), select(0.0, 1.0, c.a > 0.5));
}]])

local motion = theme.motion(state.setting)

-- `develop`: it starts dithered and turns to the real picture by itself
-- (Quick Look, where the picture is the point).
local function shown_picture(dots: boolean, develop: boolean?): Node
	local el: any = nil
	local props: { [any]: any } = {
		w_full = true,
		h_full = true,
		ui.image {
			src = function()
				local x = p()
				return if x and x.image then x.image else ""
			end,
			w_full = true,
			h_full = true,
			fit = "contain",
			on_load = if develop
				then function()
					if el and dots then
						anime.animate(el, {
							layerParam0 = { 0, 1 },
							delay = if motion() then 180 else 0,
							duration = if motion() then 700 else 0,
							ease = "linear",
						})
					end
				end
				else nil,
		},
	}
	if dots then
		props.layer_shader = one_bit
		props.layer_params = { { 0, 0.5, 0.5, 0 } }
		props.on_mount = function(e)
			el = e
		end
		props.on_hover = function(inside: boolean)
			if el and not develop then
				anime.animate(el, {
					layerParam0 = if inside then 1 else 0,
					duration = if motion() then 420 else 0,
					ease = "linear",
				})
			end
		end
	end
	return ui.div(props)
end

local function picture(): Node
	return ui.div {
		w_full = true,
		h = 240,
		shrink = 0,
		items = "center",
		justify = "center",
		bg = "$surface.sunken",
		overflow = "hidden",
		ui.switch(function()
			local x = p()
			return if x and x.content == "image" then "image" else "icon"
		end, {
			image = ui.show(function()
				return state.setting("dither_pictures") ~= false
			end, shown_picture(true), shown_picture(false)),
			icon = common.file_icon(function()
				return field("icon")() or ""
			end, function()
				return field("dir")() == true
			end, 96, true),
		}),
	}
end

-- The file's text, coloured by its language when it's code (a textarea
-- made per language: its highlighter is fixed for its life). Plain text and
-- JSON wrap; code keeps its lines, and scrolls.
local function code_box(lang: string?): Node
	return ui.textarea {
		label = "File contents",
		value = function()
			return field("text")() or ""
		end,
		read_only = true,
		line_numbers = true,
		wrap = lang == nil or lang == "json",
		font = "$font.mono",
		text_size = 12,
		w_full = true,
		grow = 1,
		min_h = 0,
		bg = "$surface.sunken",
		overscroll = "contain",
		highlight = highlight.for_language(lang),
	}
end

local LANG_NAMES = { "rust", "c", "cs", "js", "go", "python", "shell", "lua", "sql", "config", "json" }

local function text_view(): Node
	local cases: { [string]: Node } = { plain = code_box(nil) }
	for _, l in LANG_NAMES do
		cases[l] = code_box(l)
	end
	return ui.column {
		w_full = true,
		grow = 1,
		min_h = 120,
		gap = 4,
		ui.switch(function()
			return highlight.language(field("name")() or "") or "plain"
		end, cases),
		ui.show(function()
			return field("truncated")() == true
		end, ui.text {
			function()
				return `Showing the first {state.setting("preview_max_kb") or 1024} KB.`
			end,
			color = "$text.tertiary",
			text_size = "$font.size.sm",
		}),
	}
end

local function details(): Node
	local rows = ui.computed(function(): { any }
		local x = p()
		return if x and x.details then x.details else {}
	end)
	return ui.column {
		w_full = true,
		gap = 6,
		shrink = 0,
		ui.text {
			function()
				return field("name")() or ""
			end,
			literal = true,
			weight = 600,
			wrap = true,
			w_full = true,
		},
		ui.each(rows, function(row: any)
			return ui.row {
				w_full = true,
				gap = 8,
				items = "start",
				ui.text { row.label, w = 76, shrink = 0, color = "$text.tertiary", text_size = "$font.size.sm" },
				ui.text {
					row.value,
					literal = true,
					grow = 1,
					min_w = 0,
					wrap = true,
					color = "$text.secondary",
					text_size = "$font.size.sm",
				},
			}
		end),
	}
end

local function item(): Node
	return ui.column {
		grow = 1,
		w_full = true,
		min_h = 0,
		p = 14,
		gap = 14,
		ui.show(function()
			return not is_content("text")()
		end, picture()),
		ui.show(is_content("text"), text_view()),
		details(),
	}
end

-- In a narrow window (one snapped to half the screen) the pane gives way
-- before the file list does, down to its smallest width.
local function pane(): Node
	return ui.column {
		w = width,
		shrink = 1,
		min_w = MIN_W,
		relative = true,
		h_full = true,
		min_h = 0,
		role = "group",
		label = "Preview",
		border_sides = { 0, 0, 0, 1 },
		border_color = "$border.subtle",
		ui.show(function()
			local x = p()
			return x ~= nil and x.state == "item"
		end, item(), message()),
		-- What it shows materializes as the selection moves.
		dither.reveal(function()
			local x = p()
			return if x and x.state == "item" then x.name else nil
		end, 4, 200),
		edge(),
	}
end

-- Quick Look ------------------------------------------------------------------

-- Rust makes large previews while it's open. (Told a moment later: an
-- effect mustn't call Rust.)
ui.effect(function()
	local on = state.quick:get()
	ui.after(0, function()
		ui.invoke("quick_look", on)
	end)
end)

local function close_quick()
	state.quick:set(false)
end

-- The arrows go through the folder behind it.
local function quick_key(e): boolean
	local key = e.key
	local grid = state.view() == "grid"
	if key == " " or key == "Escape" then
		close_quick()
	elseif key == "Enter" then
		close_quick()
		ui.invoke("open_selection")
	elseif key == "ArrowLeft" or key == "ArrowRight" or (not grid and (key == "ArrowUp" or key == "ArrowDown")) then
		local back = key == "ArrowLeft" or key == "ArrowUp"
		ui.invoke("move", { key = if back then "ArrowUp" else "ArrowDown", shift = false, page = 1 })
	elseif key == "ArrowUp" or key == "ArrowDown" then
		local cols = state.quick_cols()
		ui.invoke("move", { key = if key == "ArrowUp" then "PageUp" else "PageDown", shift = false, page = cols })
	else
		return false
	end
	return true
end

-- It leaves a margin of the window round it, and follows its size.
local function quick_w(): number
	local size = ui.window.size:get()
	return math.clamp((if size and size.width then size.width else 1200) - 80, 320, 1400)
end
local function quick_h(): number
	local size = ui.window.size:get()
	return math.max(280, (if size and size.height then size.height else 800) - 80)
end

local function quick_body(): Node
	local function facts(): string
		local x = p()
		if x == nil or x.state ~= "item" then
			return ""
		end
		local out = {}
		for _, row in x.details or {} do
			if row.label ~= "Location" and row.label ~= "Created" then
				table.insert(out, row.value)
			end
		end
		return table.concat(out, "  ·  ")
	end
	local function kind(): string
		local x = p()
		if x == nil or x.state ~= "item" then
			return "message"
		end
		return if x.content == "image" then "image" elseif x.content == "text" then "text" else "icon"
	end
	return ui.column {
		w = quick_w,
		h = quick_h,
		relative = true,
		focusable = true,
		label = "Quick Look",
		focus = { border_color = "$border.strong" },
		on_mount = function(el)
			el:focus()
		end,
		on_key = quick_key,
		bg = "$surface.overlay",
		border = 1,
		border_color = "$border.strong",
		ui.row {
			w_full = true,
			shrink = 0,
			h = 44,
			pl = 16,
			pr = 6,
			gap = 14,
			items = "center",
			border_sides = { 0, 0, 1, 0 },
			border_color = "$border",
			ui.text {
				function()
					return field("name")() or ""
				end,
				literal = true,
				weight = 700,
				text_size = 14,
				truncate = true,
				min_w = 0,
				shrink = 1,
			},
			ui.text { facts, literal = true, color = "$text.secondary", text_size = 12, grow = 1, min_w = 0, truncate = true },
			common.icon_button { label = "Open (Enter)", icon = "external", on_click = function()
				close_quick()
				ui.invoke("open_selection")
			end },
			common.icon_button { label = "Close (Space)", icon = "close", icon_size = 12, on_click = close_quick },
		},
		ui.div {
			relative = true,
			w_full = true,
			grow = 1,
			min_h = 0,
			ui.switch(kind, {
				image = ui.div {
					w_full = true,
					h_full = true,
					p = 16,
					ui.show(function()
						return state.setting("dither_pictures") ~= false
					end, shown_picture(true, true), shown_picture(false)),
				},
				text = ui.column { w_full = true, h_full = true, p = 12, text_view() },
				icon = ui.column {
					w_full = true,
					h_full = true,
					items = "center",
					justify = "center",
					gap = 20,
					common.file_icon(function()
						return field("icon")() or ""
					end, function()
						return field("dir")() == true
					end, 128, true),
					ui.text { facts, literal = true, color = "$text.secondary" },
				},
				message = message(),
			}),
			dither.reveal(function()
				local x = p()
				return if x and x.state == "item" then x.path else nil
			end, 6, 240),
		},
		ui.row {
			w_full = true,
			shrink = 0,
			h = 30,
			px = 16,
			items = "center",
			border_sides = { 1, 0, 0, 0 },
			border_color = "$border.subtle",
			ui.text {
				"Arrows: next and previous   Enter: open   Space: close",
				color = "$text.tertiary",
				text_size = 11.5,
			},
		},
	}
end

local function quick_look(): Node
	return ui.modal {
		open = state.quick,
		label = "Quick Look",
		w = quick_w,
		p = 0,
		bg = "#00000000",
		build = quick_body,
	}
end

return { pane = pane, quick_look = quick_look }
