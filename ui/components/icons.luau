-- Pane's icon set: pixel art on a 16 by 16 grid, drawn for Pane. A solid
-- outline ("#") with dithered shading ("o"), lit from the top left like the
-- app icon. Tinted by the text colour around them, so an icon follows its
-- button's hover. File types have icons here too (`for_file`).
--
-- Art may be smaller than the grid: it's centred. One art pixel is one
-- point, so an icon is crisp at 16 (and at 32, 48, 64...).

local M = {}

local art: { [string]: string } = {
	back = [[
.....#......
....##......
...#o#......
..#oo#######
.#ooooooooo#
#oooooooooo#
.#ooooooooo#
..#oo#######
...#o#......
....##......
.....#......]],
	refresh = [[
....#####....
..##ooooo##.#
.#oo#####o###
.#o#.....####
#o#.....#####
#o#..........
#o#..........
#o#.......#o#
.#o#.....#o#.
.#oo#####oo#.
..##ooooo##..
....#####....]],
	plus = [[
....####....
....#oo#....
....#oo#....
....#oo#....
#####oo#####
#oooooooooo#
#oooooooooo#
#####oo#####
....#oo#....
....#oo#....
....#oo#....
....####....]],
	close = [[
##......##
###....###
.###..###.
..######..
...####...
...####...
..######..
.###..###.
###....###
##......##]],
	more = [[
###.###.###
#o#.#o#.#o#
###.###.###]],
	details = [[
####.#########
#oo#.#ooooooo#
####.#########
..............
####.#########
#oo#.#ooooooo#
####.#########
..............
####.#########
#oo#.#ooooooo#
####.#########]],
	list = [[
##..#########
##..ooooooooo
.............
##..#########
##..ooooooooo
.............
##..#########
##..ooooooooo
.............
##..#########
##..ooooooooo]],
	grid = [[
######.######
#oooo#.#oooo#
#oooo#.#oooo#
#oooo#.#oooo#
#oooo#.#oooo#
######.######
.............
######.######
#oooo#.#oooo#
#oooo#.#oooo#
#oooo#.#oooo#
#oooo#.#oooo#
######.######]],
	command = [[
##############
#oooooooooooo#
##############
#............#
#.##.........#
#..##........#
#...##.......#
#..##........#
#.##..#####..#
#............#
##############]],
	settings = [[
.....####.....
..##.#oo#.##..
.#oo##oo##oo#.
.#oooooooooo#.
..#ooo##ooo#..
.##oo#..#oo##.
#ooo#....#ooo#
#ooo#....#ooo#
.##oo#..#oo##.
..#ooo##ooo#..
.#oooooooooo#.
.#oo##oo##oo#.
..##.#oo#.##..
.....####.....]],
	info = [[
....#####....
..##.....##..
.#...##....#.
.#...##...o#.
#.........oo#
#...###...oo#
#....##...oo#
#....##..ooo#
#....##..ooo#
.#..####.oo#.
.#......ooo#.
..##ooooo##..
....#####....]],
	preview = [[
##############
#.......#oooo#
#.####..#oooo#
#.......#oooo#
#.#####.#oooo#
#.......#oooo#
#.###...#oooo#
#.......#oooo#
#.......#oooo#
##############]],
	undo = [[
...#.........
..##.........
.#o#######...
#oooooooo##..
.#o#####ooo#.
..##....##oo#
...#......#o#
..........#o#
........##oo#
..#######oo#.
..#oooooo##..
..#######....]],
	split = [[
##############
#......##oooo#
#......##oooo#
#......##oooo#
#......##oooo#
#......##oooo#
#......##oooo#
#......##oooo#
#......##oooo#
##############]],
	sort = [[
..##..........
..##..########
..##..########
..##..........
..##..######..
..##..oooooo..
..##..........
######........
.####.####....
..##..oooo....]],
	search = [[
...#####.....
..#.....#....
.#..oo...#...
#..oo.....#..
#.oo......#..
#.o.......#..
#........o#..
#.......oo#..
.#.....oo#...
..#..ooo##...
...#####.###.
.........####
..........###]],
	pin = [[
..#######..
...#..o#...
...#..o#...
...#..o#...
..#...oo#..
.#....ooo#.
###########
....###....
.....#.....
.....#.....
.....#.....
.....#.....]],
	home = [[
......##......
.....####.....
....##oo##....
...##oooo##...
..##oooooo##..
.##........##.
####......####
..#..####..#..
..#..#oo#..#..
..#..#oo#.o#..
..#..#oo#.o#..
..#..#oo#oo#..
..##########..]],
	overview = [[
..........###
..........#o#
..........#o#
.....###..#o#
.....#o#..#o#
.....#o#..#o#
.....#o#..#o#
###..#o#..#o#
#o#..#o#..#o#
#o#..#o#..#o#
###..###..###]],
	drive = [[
..##########..
.#..........#.
.#..........#.
##############
#oooooooooooo#
#ooooooooo##o#
#ooooooooo##o#
##############]],
	computer = [[
##############
#............#
#...........o#
#..........oo#
#.........ooo#
#........oooo#
#.......ooooo#
##############
.....####.....
.....#oo#.....
...########...]],
	folder = [[
.#####........
#.....#.......
#......######.
#............#
##############
#............#
#...........o#
#..........oo#
#........oooo#
#......oooooo#
#oooooooooooo#
.############.]],
	desktop = [[
##############
#............#
#.##.........#
#.##.........#
#............#
#.##........o#
#.##.......oo#
#.........ooo#
##############
#o#oooooooooo#
##############]],
	download = [[
....####....
....#oo#....
....#oo#....
....#oo#....
..###oo###..
...#oooo#...
....#oo#....
.....##.....
............
#..........#
#..........#
############]],
	doc = [[
########...
#......##..
#......#.#.
#......####
#.........#
#.######..#
#.........#
#.#######.#
#........o#
#.#####.oo#
#......ooo#
#....ooooo#
###########]],
	image = [[
##############
#............#
#..###.......#
#..###.......#
#..###...#...#
#.......#o#..#
#...#..#ooo#.#
#..#o##ooooo##
#.#oooooooooo#
##ooooooooooo#
##############]],
	video = [[
##############
#.#........#.#
###..#.....###
#.#..##....#.#
###..#.#...###
#.#..#oo#..#.#
###..#.#...###
#.#..##....#.#
###..#.....###
#.#........#.#
##############]],
	music = [[
....########
....#oooooo#
....########
....#......#
....#......#
....#......#
....#......#
..###....###
.#oo#...#oo#
#ooo#..#ooo#
#oo#...#oo#.
.##.....##..]],
	apps = [[
######.######
#oooo#.#....#
#oooo#.#....#
#oooo#.#....#
#oooo#.#....#
######.######
.............
######...##..
#....#...##..
#....#.######
#....#.######
#....#...##..
######...##..]],
	games = [[
..##########..
.#..........#.
#..#......##.#
#.###.....##.#
#..#...##...o#
#......##..oo#
#.........ooo#
#ooo######ooo#
#oo#......#oo#
.##........##.]],
	code = [[
...##....##...
..##..oo..##..
.##...oo...##.
##...oo.....##
##...oo.....##
.##.oo.....##.
..##oo....##..
...##....##...]],
	broom = [[
..........##
.........##.
........##..
.......##...
..#####.....
.#ooooo#....
#ooooooo#...
#ooooooo#...
#o#oo#oo#...
#o#oo#oo#...
#########...]],
	chip = [[
...#.#..#.#...
...#.#..#.#...
..##########..
###........###
..#.oooooo.#..
###.oooooo.###
..#.oooooo.#..
..#.oooooo.#..
###.oooooo.###
..#.oooooo.#..
###........###
..##########..
...#.#..#.#...
...#.#..#.#...]],
	trash = [[
....####....
############
............
.##########.
.#..#..#.o#.
.#..#..#.o#.
.#..#..#.o#.
.#..#..#.o#.
.#..#..#.o#.
.#..#..#.o#.
.#.......o#.
.##########.]],
	sparkle = [[
......#......
......#......
.....#o#.....
.....#o#.....
....#ooo#....
..##ooooo##..
##ooooooooo##
..##ooooo##..
....#ooo#....
.....#o#.....
.....#o#.....
......#......
......#......]],
	-- Half light, half dither: how Pane looks.
	palette = [[
....#####....
..##..#oo##..
.#....#oooo#.
.#....#oooo#.
#.....#ooooo#
#.....#ooooo#
#.....#ooooo#
#.....#ooooo#
#.....#ooooo#
.#....#oooo#.
.#....#oooo#.
..##..#oo##..
....#####....]],
	bolt = [[
.....####.
....#oo#..
...#oo#...
..#oo#....
.#oo#####.
#ooooooo#.
####ooo#..
...#oo#...
..#oo#....
..#o#.....
.#o#......
.##.......]],
	shield = [[
############
#.....ooooo#
#.....ooooo#
#.....ooooo#
#.....ooooo#
#.....ooooo#
.#....oooo#.
.#....oooo#.
..#...ooo#..
...#..oo#...
....#.o#....
.....##.....]],
	check = [[
..........##
.........###
........###.
##.....###..
###...###...
.###.###....
..#####.....
...###......
....#.......]],
	chevron = [[
##....
###...
.###..
..###.
...###
..###.
.###..
###...
##....]],
	link = [[
.#####..#####.
#.....##.....#
#.####..####.#
#.#..####..#.#
#.#..####..#.#
#.####..####.#
#.....##.....#
.#####..#####.]],
	external = [[
.......######
.........####
........#####
######.###.##
#.....###..##
#....###...##
#...###......
#..###...#...
#.......o#...
#......oo#...
#....oooo#...
##########...]],
	cut = [[
.#........#.
.##......##.
..##....##..
...##..##...
....####....
.....##.....
....####....
.####..####.
#oo#....#oo#
#oo#....#oo#
#oo#....#oo#
.##......##.]],
	copy = [[
########.....
#......#.....
#......#.....
#..##########
#..#........#
#..#........#
#..#.......o#
####......oo#
...#.....ooo#
...#....oooo#
...#..oooooo#
...##########]],
	paste = [[
....####....
.####oo####.
.#..####..#.
.#........#.
.#.######.#.
.#........#.
.#.#####.o#.
.#......oo#.
.#.####ooo#.
.#....oooo#.
.#..oooooo#.
.##########.]],
	rename = [[
..........##..
.........#oo#.
........#oooo#
.......#oooo#.
......#oooo#..
.....#oooo#...
....#oooo#....
...#oooo#.....
..##ooo#......
..#.##........
..##..........
##############]],
	folder_plus = [[
.#####........
#.....#.......
#......######.
#............#
##############
#............#
#....##......#
#....##.....o#
#..######..oo#
#..######.ooo#
#....##..oooo#
#....##.ooooo#
.############.]],
	warning = [[
......##......
.....#..#.....
.....#..#.....
....#....#....
....#.##.#....
...#..##..#...
...#..##.o#...
..#...##.oo#..
..#......oo#..
.#....##.ooo#.
.#....##.ooo#.
#.......ooooo#
##############]],
	pause = [[
####..####
#oo#..#oo#
#oo#..#oo#
#oo#..#oo#
#oo#..#oo#
#oo#..#oo#
#oo#..#oo#
#oo#..#oo#
#oo#..#oo#
####..####]],
	play = [[
##........
#o##......
#ooo##....
#ooooo##..
#ooooooo##
#ooooooo##
#ooooo##..
#ooo##....
#o##......
##........]],
	-- File types ------------------------------------------------------------
	file = [[
########...
#......##..
#......#.#.
#......####
#.........#
#.........#
#.........#
#........o#
#.......oo#
#......ooo#
#.....oooo#
#...oooooo#
###########]],
	archive = [[
###########
#...##....#
#...oo....#
#...##....#
#...oo....#
#...##....#
#...oo...o#
#..####..o#
#..#oo#.oo#
#..#oo#.oo#
#..####ooo#
#....ooooo#
###########]],
	sheet = [[
#############
#ooo#ooo#ooo#
#############
#...#...#...#
#...#...#...#
#############
#...#...#..o#
#...#...#.oo#
#############
#...#..o#ooo#
#...#.oo#ooo#
#############]],
	app = [[
##############
#oooooooo#.#.#
##############
#............#
#...........o#
#..........oo#
#.........ooo#
#.......ooooo#
#....oooooooo#
##############]],
	config = [[
.###......###.
.#.#......#.#.
##########.###
.#.#......#.#.
.###......###.
..............
......###.....
......#.#.....
#######.######
......#.#.....
......###.....]],
}

-- The grid -----------------------------------------------------------------

type Grid = { { string } }
local SIDE = 16

local function parse(text: string): Grid
	local lines = string.split(text, "\n")
	local w = 0
	for _, l in lines do
		w = math.max(w, #l)
	end
	local left, top = math.floor((SIDE - w) / 2), math.floor((SIDE - #lines) / 2)
	local g: Grid = {}
	for y = 1, SIDE do
		local row = table.create(SIDE, ".")
		local l = lines[y - top]
		if l then
			for x = 1, #l do
				row[left + x] = string.sub(l, x, x)
			end
		end
		g[y] = row
	end
	return g
end

local grids: { [string]: Grid } = {}
for name, text in art do
	grids[name] = parse(text)
end

-- The same art, turned: forward is back mirrored, up is back on its side.
local function turned(g: Grid, at: (x: number, y: number) -> (number, number)): Grid
	local out: Grid = {}
	for y = 1, SIDE do
		out[y] = {}
		for x = 1, SIDE do
			local sx, sy = at(x, y)
			out[y][x] = g[sy][sx]
		end
	end
	return out
end
grids.forward = turned(grids.back, function(x, y)
	return SIDE + 1 - x, y
end)
grids.up = turned(grids.back, function(x, y)
	return y, x
end)
grids.dots = grids.more

-- Drawing -------------------------------------------------------------------

-- 4 by 4 ordered-dither thresholds, as the app icon and the shaders use.
local BAYER = { 0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5 }
local function bayer(x: number, y: number): number
	return (BAYER[(y % 4) * 4 + x % 4 + 1] + 0.5) / 16
end

-- An SVG of `n` by `n` unit squares where `lit(x, y)` (from 0), each row's
-- runs as one rectangle.
local function squares(n: number, box: string, lit: (x: number, y: number) -> boolean): string
	local d = {}
	for y = 0, n - 1 do
		local x = 0
		while x < n do
			if lit(x, y) then
				local from = x
				while x < n and lit(x, y) do
					x += 1
				end
				table.insert(d, `M{from} {y}h{x - from}v1h{from - x}z`)
			else
				x += 1
			end
		end
	end
	return `code:<svg xmlns='http://www.w3.org/2000/svg' viewBox='{box}' shape-rendering='crispEdges'><path fill='white' d='{table.concat(d)}'/></svg>`
end

-- The hover animation: a wave of light runs through the shading. Frame 0 is
-- the icon at rest, an even checker.
local FRAMES = 8
local FRAME_MS = 70

local cache: { [string]: string } = {}

local function source(name: string, frame: number, small: boolean): string
	local key = `{name}:{frame}:{small}`
	local hit = cache[key]
	if hit then
		return hit
	end
	local g = grids[name] or grids.dots
	-- Small icons (a tab's ×) show the middle 12 of the grid, pixels as large.
	local out = squares(SIDE, if small then "2 2 12 12" else "0 0 16 16", function(x, y)
		local c = g[y + 1][x + 1]
		if c == "#" then
			return true
		elseif c ~= "o" then
			return false
		elseif frame == 0 then
			return (x + y) % 2 == 0
		end
		local wave = math.sin(((x + y) / 14 - frame / FRAMES) * math.pi * 2)
		return bayer(x, y) < 0.5 + 0.5 * wave
	end)
	cache[key] = out
	return out
end

-- The icon large (a grid tile, the preview pane): the outline in big
-- pixels, the shading dithered finer and fading to the bottom right.
local function big_source(name: string): string
	local key = `big:{name}`
	local hit = cache[key]
	if hit then
		return hit
	end
	local g = grids[name] or grids.file
	local n = SIDE * 2
	local out = squares(n, `0 0 {n} {n}`, function(x, y)
		local c = g[y // 2 + 1][x // 2 + 1]
		if c == "o" then
			return bayer(x, y) < 0.2 + 0.6 * (x + y) / (n * 2)
		end
		return c == "#"
	end)
	cache[key] = out
	return out
end

function M.exists(name: string): boolean
	return grids[name] ~= nil
end

-- Whether icons may move (Settings → Appearance → Motion). Set by app.luau:
-- this module can't reach the settings itself.
M.motion = function(): boolean
	return true
end

-- Only one thing is hovered at a time, so one clock runs them all: which
-- icon moves, and its frame. The rest don't follow the clock.
local live_id = ui.state("live_id", 0)
local live_frame = ui.state("live_frame", 0)
local next_id = 0
local stop: (() -> ())? = nil

local function side_of(size: number?): (number, boolean)
	local s = size or 16
	return if s <= 13 then 12 elseif s >= 28 then 32 else 16, s <= 13
end

-- An icon that comes alive while what it's in is hovered: the node, and
-- what to call from that element's `on_hover`.
function M.live(name: string, size: number?, color: any?): (Node, (inside: boolean) -> ())
	local side, small = side_of(size)
	next_id += 1
	local id = next_id
	local function hover(inside: boolean)
		if not inside and live_id:peek() ~= id then
			-- The next one's enter came before this leave.
			return
		end
		if stop then
			stop()
			stop = nil
		end
		live_frame:set(0)
		live_id:set(if inside then id else 0)
		if inside and M.motion() then
			stop = ui.every(FRAME_MS, function()
				live_frame:set(live_frame:peek() % FRAMES + 1)
			end)
		end
	end
	return ui.svg {
		src = function()
			return source(name, if live_id:get() == id then live_frame:get() else 0, small)
		end,
		w = side,
		h = side,
		shrink = 0,
		tint = color or "currentColor",
		aria_hidden = true,
	},
		hover
end

-- An icon node, tinted `color` (default: the text colour). It draws at 12,
-- 16 or 32 points, whichever `size` is nearest, so its pixels stay whole.
function M.icon(name: string, size: number?, color: any?): Node
	local side, small = side_of(size)
	return ui.svg {
		src = source(name, 0, small),
		w = side,
		h = side,
		shrink = 0,
		tint = color or "currentColor",
		aria_hidden = true,
	}
end

-- Files ---------------------------------------------------------------------

local TYPES: { [string]: string } = {
	image = "png jpg jpeg gif bmp webp tif tiff ico heic avif svg psd ai raw cr2 nef",
	video = "mp4 mkv mov avi webm wmv m4v mpg mpeg flv",
	music = "mp3 wav flac ogg m4a aac wma opus mid midi",
	archive = "zip 7z rar tar gz bz2 xz zst cab iso jar apk",
	code = "rs c h cpp hpp cs js ts jsx tsx go py rb php java kt swift lua luau sh ps1 bat cmd sql html htm css scss vue json xml",
	sheet = "xls xlsx csv tsv ods",
	doc = "txt md pdf doc docx rtf odt log ppt pptx epub",
	config = "ini toml yaml yml cfg conf env lock reg inf sys dll",
	app = "exe msi msix appx com scr lnk url",
}
local by_ext: { [string]: string } = {}
for kind, exts in TYPES do
	for ext in string.gmatch(exts, "%S+") do
		by_ext[ext] = kind
	end
end

-- The icon for one of Rust's icon keys (crates/pane-app/src/icons.rs): "d"
-- a folder, "e:<ext>" a type, "p:C:\\" a drive. nil when the file has an icon
-- of its own.
function M.for_file(key: string, dir: boolean): string?
	if string.match(key, "^p:%a:[/\\]?$") then
		return "drive"
	elseif dir then
		return "folder"
	elseif string.sub(key, 1, 2) == "e:" then
		return by_ext[string.lower(string.sub(key, 3))] or "file"
	end
	return nil
end

-- The icon for a place, by its path as Rust tells it (nav.rs).
function M.for_place(path: string): string
	local special = ({ ["::overview"] = "overview", ["::thispc"] = "computer", ["::recycle"] = "trash" } :: { [string]: string })[path]
	if special then
		return special
	elseif string.sub(path, 1, 9) == "::search|" then
		return "search"
	end
	return if string.match(path, "^%a:[/\\]?$") then "drive" else "folder"
end

function M.src(name: string): string
	return source(name, 0, false)
end

function M.big_src(name: string): string
	return big_source(name)
end

return M
