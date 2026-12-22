-- Dither, Pane's one effect: patterns of whole blocks, switched on by a 4 by
-- 4 ordered-dither (Bayer) threshold, as the app icon is shaded. Hover and
-- selection washes, content materializing block by block, the storage
-- categories' patterns, and the field behind the Overview's heading.
--
-- All of it is WGSL fills over plain boxes, animated by parameters on the
-- compositor: no script runs per frame, and nothing runs once it has settled.

local state = require("../state")
local theme = require("../theme")

local M = {}

local motion = theme.motion(state.setting)

-- Shared by every shader here and by meter.luau.
M.WGSL = [[
const BAYER = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
fn bayer(cell: vec2<f32>) -> f32 {
	var table = BAYER;
	let c = vec2<u32>(abs(cell)) % vec2<u32>(4u);
	return (table[c.y * 4u + c.x] + 0.5) / 16.0;
}
// How a storage category's block looks: x its brightness, y 1 when only its
// frame is drawn. Told apart by pattern first, brightness second.
fn category(id: u32, cell: vec2<f32>) -> vec2<f32> {
	let c = vec2<i32>(cell);
	let checker = (c.x + c.y) % 2 == 0;
	switch id {
		case 0u: { return vec2<f32>(1.0, 0.0); }
		case 1u: { return vec2<f32>(select(0.2, 1.0, checker), 0.0); }
		case 2u: { return vec2<f32>(select(0.14, 1.0, c.x % 2 == 0), 0.0); }
		case 3u: { return vec2<f32>(0.55, 0.0); }
		case 4u: { return vec2<f32>(select(0.14, 1.0, c.y % 2 == 0), 0.0); }
		case 5u: { return vec2<f32>(select(0.22, 1.0, (c.x + c.y) % 3 == 0), 0.0); }
		case 6u: { return vec2<f32>(1.0, 1.0); }
		case 7u: { return vec2<f32>(select(0.12, 0.6, checker), 0.0); }
		case 8u: { return vec2<f32>(0.32, 0.0); }
		case 9u: { return vec2<f32>(select(0.14, 1.0, c.x % 2 == 0 && c.y % 2 == 0), 0.0); }
		default: { return vec2<f32>(0.5, 1.0); }
	}
}
]]

-- Washes --------------------------------------------------------------------
-- params[0] the dots' colour; params[1]: hover (0..1), selected (0..1).

local wash = ui.shader(M.WGSL .. [[
fn fill(input: FillInput) -> vec4<f32> {
	let b = bayer(floor(input.p / 2.0));
	let x = input.p.x / max(input.size.x, 1.0);
	// Hover runs in from the left; selection is dense there and thins out.
	let hover = clamp(input.params[1].x * 1.7 - x * 0.7, 0.0, 1.0) * 0.25;
	let picked = clamp(input.params[1].y * 1.7 - x * 0.7, 0.0, 1.0) * mix(1.0, 0.13, sqrt(x));
	return vec4<f32>(input.params[0].rgb, select(0.0, input.params[0].a, b < max(hover, picked)));
}]])

-- Gives an element (its props) a dither wash while hovered. `also` is told
-- of the hover too (an icon's: icons.live).
function M.hover(props: { [any]: any }, also: ((inside: boolean) -> ())?): { [any]: any }
	local el: any = nil
	local mounted, hovered = props.on_mount, props.on_hover
	props.bg_shader = wash
	props.shader_params = { "$app.dots", { 0, 0, 0, 0 } }
	props.on_mount = function(e)
		el = e
		if mounted then
			mounted(e)
		end
	end
	props.on_hover = function(inside: boolean)
		if el then
			local still = not motion()
			anime.animate(el, {
				shaderParam4 = if inside then 1 else 0,
				duration = if still then 0 elseif inside then 140 else 320,
				ease = "linear",
			})
		end
		if also then
			also(inside)
		end
		if hovered then
			hovered(inside)
		end
	end
	return props
end

-- The selected look, laid inside a (relative) row or tile: a solid block at
-- its left edge and dither thinning out from it.
function M.selected(on: () -> boolean, bar: boolean?): Node
	return ui.show(on, ui.div {
		absolute = true,
		left = 0,
		top = 0,
		right = 0,
		bottom = 0,
		pointer_events = "none",
		bg_shader = wash,
		shader_params = { "$app.dots", { 0, 1, 0, 0 } },
		on_mount = function(el)
			if motion() then
				anime.animate(el, { shaderParam5 = { 0, 1 }, duration = 180, ease = "linear" })
			end
		end,
		ui.show(bar ~= false, ui.div { absolute = true, left = 0, top = 0, bottom = 0, w = 3, bg = "$accent" }),
	})
end

-- Materialize ---------------------------------------------------------------
-- A cover in the background's colour whose blocks drop away from the top
-- left. params[0] the cover's colour; params[1]: how far along, block size.

local cover = ui.shader(M.WGSL .. [[
fn fill(input: FillInput) -> vec4<f32> {
	let b = bayer(floor(input.p / max(input.params[1].y, 1.0)));
	let uv = input.p / max(input.size, vec2<f32>(1.0));
	let along = clamp(input.params[1].x * 1.7 - (uv.x * 0.25 + uv.y * 0.75) * 0.7, 0.0, 1.0);
	return vec4<f32>(input.params[0].rgb, select(0.0, 1.0, b >= along));
}]])

-- Lay this over content (last, in a relative box) and it materializes as
-- it first shows, and again whenever `changed` gives something new.
function M.reveal(changed: (() -> any)?, block: number?, ms: number?): Node
	local el: any = nil
	local function play()
		if not el or not motion() then
			return
		end
		anime.animate(el, {
			opacity = { 1, 1 },
			shaderParam4 = { 0, 1 },
			duration = ms or 260,
			ease = "linear",
			onComplete = function()
				-- Out of the way: nothing to draw over what's under it.
				anime.utils.set(el, { opacity = 0 })
			end,
		})
	end
	if changed then
		local last: any = nil
		ui.effect(function()
			local now = changed()
			if now ~= last then
				last = now
				-- Apart from this effect, which should follow `changed` alone.
				ui.after(0, play)
			end
		end)
	end
	return ui.div {
		absolute = true,
		left = 0,
		top = 0,
		right = 0,
		bottom = 0,
		opacity = 0,
		pointer_events = "none",
		aria_hidden = true,
		bg_shader = cover,
		shader_params = { "$surface.base", { 1, block or 4, 0, 0 } },
		on_mount = function(e)
			el = e
			play()
		end,
	}
end

-- Patterns ------------------------------------------------------------------

local swatch = ui.shader(M.WGSL .. [[
fn fill(input: FillInput) -> vec4<f32> {
	let cell = floor(input.p / 4.0);
	let q = input.p - cell * 4.0;
	if (q.x >= 3.0 || q.y >= 3.0) { return vec4<f32>(0.0); }
	let look = category(u32(input.params[1].x), cell);
	let middle = q.x >= 1.0 && q.x < 2.0 && q.y >= 1.0 && q.y < 2.0;
	return vec4<f32>(input.params[0].rgb, select(look.x, 0.0, look.y > 0.5 && middle));
}]])

-- A category's pattern, as the meter draws it: the legend's key.
function M.swatch(index: number, w: number?, h: number?): Node
	return ui.div {
		w = w or 23,
		h = h or 23,
		shrink = 0,
		aria_hidden = true,
		bg_shader = swatch,
		shader_params = { "$text.primary", { index - 1, 0, 0, 0 } },
	}
end

-- The field -----------------------------------------------------------------
-- Slow clouds of blocks, fading downwards. params[1]: strength, time,
-- how much denser.

local clouds = ui.shader(M.WGSL .. [[
fn fill(input: FillInput) -> vec4<f32> {
	let cell = floor(input.p / 4.0);
	let q = input.p - cell * 4.0;
	if (q.x >= 2.0 || q.y >= 2.0) { return vec4<f32>(0.0); }
	let t = input.params[1].y;
	let p = cell * 0.045;
	let n = sin(p.x + t) + sin(p.y * 1.7 - t * 0.7) + sin((p.x + p.y) * 0.8 + t * 0.5) + sin(length(p - vec2<f32>(6.0, 1.0)) * 1.3 - t);
	let fade = 1.0 - clamp(input.p.y / max(input.size.y, 1.0), 0.0, 1.0);
	let level = clamp(n * 0.2 + 0.25 + input.params[1].z, 0.0, 1.0) * fade;
	return vec4<f32>(input.params[0].rgb, select(0.0, input.params[1].x, bayer(cell) < level));
}]])

-- Behind a page's heading. It drifts, at 12 frames a second, only while
-- the window is in front.
function M.field(h: number, strength: number?, denser: number?): Node
	local el: any = nil
	local drift: any = nil
	local function follow(): ()
		local moving = motion() and ui.window.active:get()
		if drift then
			drift:pause()
			drift = nil
		end
		if el and moving then
			drift = anime.animate(el, {
				shaderParam5 = "+=30",
				duration = 60000,
				ease = "linear",
				onComplete = follow,
				frameRate = 12,
			})
		end
	end
	return ui.div {
		absolute = true,
		left = 0,
		right = 0,
		top = 0,
		h = h,
		pointer_events = "none",
		aria_hidden = true,
		bg_shader = clouds,
		shader_params = { "$text.primary", { strength or 0.3, 0, denser or 0, 0 } },
		on_mount = function(e)
			el = e
			ui.effect(follow)
		end,
	}
end

return M
