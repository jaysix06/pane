-- The block meter: Pane's signature data display. One WGSL fill shader draws
-- a grid of square blocks; columns light up in their category's pattern up
-- to how full the drive is, unlit blocks stay a dim grid, the bar fills in
-- through a dithered edge, and while scanning blocks scatter past that edge.
--
-- The shader reads 16 parameters (shaderParam0..15), animated with anime so
-- the bands grow smoothly without running the script per frame:
--   0..10  cumulative category boundaries (fraction of the drive, in order)
--   11     reveal (0..1: the fill animation)
--   12     highlighted category (1..11, 0 for none): the others dim
--   13     light theme (0 or 1)
--   14     scan phase (animated while scanning)
--   15     scanning (0 or 1)

local theme = require("../theme")
local dither = require("./dither")

local M = {}

local cache: { [string]: any } = {}

-- A shader for blocks `dot` points wide, `gap` apart.
local function shader(dot: number, gap: number)
	local key = `{dot}:{gap}`
	if cache[key] then
		return cache[key]
	end
	local src = string.format("const DOT: f32 = %.2f;\nconst GAP: f32 = %.2f;\n", dot, gap)
		.. dither.WGSL
		.. [[
fn param(i: u32, input: FillInput) -> f32 {
	var ps = input.params;
	return ps[i / 4u][i % 4u];
}

fn fill(input: FillInput) -> vec4<f32> {
	let ink = vec3<f32>(1.0 - param(13u, input));
	let pitch = DOT + GAP;
	let cols = max(floor((input.size.x + GAP) / pitch), 1.0);
	let rows = max(floor((input.size.y + GAP) / pitch), 1.0);
	let cell = floor(input.p / pitch);
	let q = input.p - cell * pitch;
	if (cell.x < 0.0 || cell.y < 0.0 || cell.x >= cols || cell.y >= rows || q.x >= DOT || q.y >= DOT) {
		return vec4<f32>(0.0);
	}
	let b = bayer(cell);

	// Which category this column belongs to, and whether it is lit. The
	// edge is dithered while the bar fills, and exact once it has.
	let x = (cell.x + 0.5) / cols;
	let reveal = param(11u, input);
	let used = param(10u, input);
	var cat = 10u;
	for (var i = 0u; i < 11u; i = i + 1u) {
		if (x <= param(i, input)) {
			cat = i;
			break;
		}
	}
	let front = used * reveal;
	let scanning = param(15u, input);
	let past = (x - front) * cols;
	let drift = fract(b + param(14u, input) * 2.0);
	let scattered = scanning > 0.5 && past > 0.0 && past < 14.0 && drift < 0.7 * (1.0 - past / 14.0);
	if (x + b * 0.3 * (1.0 - reveal) > front) {
		return vec4<f32>(ink, select(0.11, 0.7, scattered));
	}

	let look = category(cat, cell);
	var level = look.x;
	let hi = u32(param(12u, input));
	if (hi > 0u && hi - 1u != cat) {
		level = level * 0.25;
	}
	let frame = max(1.0, DOT * 0.2);
	let middle = q.x >= frame && q.x < DOT - frame && q.y >= frame && q.y < DOT - frame;
	if (look.y > 0.5 && middle && DOT >= 4.0) {
		level = 0.0;
	}
	return vec4<f32>(ink, level);
}
]]
	local s = ui.shader(src)
	cache[key] = s
	return s
end

export type MeterData = {
	-- Bytes per category, in theme.categories order (missing = 0).
	bytes: { [string]: number },
	total: number,
}

-- The 11 cumulative boundaries (fractions of the drive) for `data`.
-- `min_share`: the narrowest a non-empty band may be (a fraction of the
-- bar): at least one whole column, or a tiny category's band falls between
-- two columns' centres and no dot lights for it.
function M.boundaries(data: MeterData?, min_share: number?): { number }
	local out = table.create(11, 0)
	if not data or data.total <= 0 then
		return out
	end
	-- Every non-empty category gets at least one column so it stays
	-- visible; the extra is taken from the biggest band.
	local MIN = min_share or 0.02
	local shares = {}
	local biggest, big_i = 0, 1
	for i, c in theme.categories do
		local s = (data.bytes[c.id] or 0) / data.total
		shares[i] = s
		if s > biggest then
			biggest, big_i = s, i
		end
	end
	for i, s in shares do
		if s > 0 and s < MIN and i ~= big_i then
			shares[big_i] -= MIN - s
			shares[i] = MIN
		end
	end
	local acc = 0
	for i = 1, #theme.categories do
		acc += math.max(shares[i], 0)
		out[i] = math.min(acc, 1)
	end
	return out
end

-- What a drive's meter shows: its category breakdown when an Overview scan
-- knows it (`storage`: state.storage's value), else just how full it is.
-- `letter` is "C:", `used` the used fraction.
function M.drive_data(storage: any, letter: string, used: number): MeterData
	if storage and storage.drives then
		for _, d in storage.drives do
			if string.lower(d.letter) == string.lower(letter) and d.categories then
				return { bytes = d.categories, total = d.total }
			end
		end
	end
	return { bytes = { apps = used }, total = 1 }
end

-- A meter node.
--   data       () -> MeterData?   what to show
--   scanning   () -> boolean
--   highlight  () -> number       category index to keep bright (0: all)
--   motion     () -> boolean      animate (false: jump)
--   dot, gap   points; h height; any other layout props pass through.
function M.meter(props: { [string]: any }): Node
	local dot = props.dot or 6
	local gap = props.gap or 2
	local el_ref = ui.ref()
	local scan_anim: any = nil
	-- The bands last animated to.
	local last: { number }? = nil
	-- Only a change of these restarts an animation (progress arrives every
	-- 100 ms with the same flags).
	local scanning = ui.computed(function()
		return props.scanning and props.scanning() or false
	end)
	local moving = ui.computed(function()
		return if props.motion then props.motion() else true
	end)

	local function apply(duration: number)
		local el = el_ref:peek()
		if not el then
			return
		end
		-- Columns this meter shows, from its laid-out width. Before layout
		-- (width 0) assume a typical bar; on_resize applies again once the
		-- real width is known.
		local width = el.width or 0
		local min_share = if width > (dot + gap) * 4
			then 1.1 / math.floor((width + gap) / (dot + gap))
			else 0.02
		local b = M.boundaries(props.data(), min_share)
		-- The highlighted category is an index, not an amount: it switches
		-- at once (easing it would pass through the categories between, or
		-- through "none", and the highlight would flicker or vanish).
		anime.utils.set(el, { shaderParam12 = props.highlight and props.highlight() or 0 })
		-- The same bands as last time: nothing to animate (drives
		-- are read every minute, and the sidebar's meters again on every
		-- navigation, mostly unchanged).
		local target = table.clone(b)
		if last then
			local same = true
			for i = 1, 11 do
				if math.abs((last[i] or 0) - (target[i] or 0)) > 1e-6 then
					same = false
					break
				end
			end
			if same then
				return
			end
		end
		last = target
		local params: { [string]: any } = {
			duration = duration,
			ease = "out(4)",
		}
		for i = 1, 11 do
			params[`shaderParam{i - 1}`] = b[i]
		end
		anime.animate(el, params)
	end

	-- Data or highlight changed: ease the bands to their new places.
	ui.effect(function()
		props.data()
		if props.highlight then
			props.highlight()
		end
		-- While scanning, bands follow the live totals quickly; otherwise ease.
		apply(if not moving:peek() then 0 elseif scanning:peek() then 90 else 700)
	end)

	-- Scanning: run the shimmer; stop it when done so an idle meter costs nothing.
	ui.effect(function()
		local is_scanning = scanning:get()
		local is_moving = moving:get()
		local el = el_ref:peek()
		if not el then
			return
		end
		if scan_anim then
			scan_anim:cancel()
			scan_anim = nil
		end
		if is_scanning and is_moving then
			anime.animate(el, { shaderParam15 = 1, duration = 200 })
			scan_anim = anime.animate(el, { shaderParam14 = { 0, 1 }, duration = 1400, loop = true, ease = "linear" })
		else
			anime.animate(el, { shaderParam15 = 0, duration = 300 })
		end
	end)

	local node = table.clone(props)
	node.data = nil
	node.scanning = nil
	node.highlight = nil
	node.motion = nil
	node.dot = nil
	node.gap = nil
	node.ref = el_ref
	node.bg_shader = shader(dot, gap)
	ui.effect(function()
		local light = if ui.theme.kind() == "light" then 1 else 0
		local el = el_ref:get()
		if el then
			anime.utils.set(el, { shaderParam13 = light })
		end
	end)
	node.label = props.label or "Storage meter"
	node.role = "img"
	-- The column count depends on the width: re-fit the bands when it changes.
	local last_width = -1
	node.on_resize = function(size)
		if math.abs(size.w - last_width) >= 1 then
			last_width = size.w
			apply(0)
		end
	end
	node.on_mount = function(el)
		-- Start empty, then grow in: the reveal is the entrance.
		local start = { duration = 0, shaderParam11 = 0 }
		anime.animate(el, start)
		apply(0)
		anime.animate(el, { shaderParam11 = 1, duration = if moving:peek() then 1200 else 0, ease = "out(3)" })
	end
	return ui.div(node)
end

return M
