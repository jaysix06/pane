-- Pane's design language: monochrome. Black (or, in the light theme, white)
-- all the way through, hairlines, square corners, and nothing in colour.
-- What colour used to say is said another way: selection and hover are
-- dither (components/dither.luau), what matters most is inverted, and the
-- storage categories are patterns.

local M = {}

-- Storage categories: id, label, icon. Order is the meter's order, and each
-- one's pattern (`category` in components/dither.luau) goes by its place here.
M.categories = {
	{ id = "apps", label = "Apps", icon = "apps" },
	{ id = "games", label = "Games", icon = "games" },
	{ id = "developer", label = "Developer", icon = "code" },
	{ id = "photos", label = "Photos", icon = "image" },
	{ id = "videos", label = "Videos", icon = "video" },
	{ id = "music", label = "Music", icon = "music" },
	{ id = "documents", label = "Documents", icon = "doc" },
	{ id = "caches", label = "Caches", icon = "broom" },
	{ id = "system", label = "System", icon = "chip" },
	{ id = "recycle", label = "Recycle Bin", icon = "trash" },
	{ id = "other", label = "Other", icon = "dots" },
}
M.category_index = {}
for i, c in M.categories do
	M.category_index[c.id] = i
end

-- Themes -----------------------------------------------------------------

-- Pane's own tokens, with defaults in standard terms, so any theme styles
-- them (and the design lint knows them).
ui.theme.tokens {
	app = {
		-- The dots of a dither wash (hover, selection): faint, as text is
		-- read over them.
		dots = "alpha({text.primary}, 0.15)",
		-- An unlit block of a meter.
		led_off = "alpha({text.primary}, 0.12)",
	},
	-- Code in the preview pane (components/highlight.luau): told apart by
	-- brightness.
	code = {
		keyword = "{text.primary}",
		string = "{text.secondary}",
		comment = "{text.tertiary}",
		number = "{text.secondary}",
		type = "{text.primary}",
	},
}

local NO_SHADOW = "0 0 0 0 #00000000"

ui.theme.register {
	name = "pane-dark",
	type = "dark",
	extends = "zgx-dark",
	tokens = {
		-- One monospaced face throughout (it runs wide, so a size smaller).
		font = {
			mono = "Geist Mono",
			sans = "Geist Mono",
			size = { xs = 10.5, sm = 12, md = 13, lg = 16, xl = 20, xxl = 26 },
			line = { xs = 15, sm = 17, md = 19, lg = 22, xl = 26, xxl = 32 },
		},
		radius = { sm = 0, md = 0, lg = 0, xl = 0, full = 0 },
		shadow = { sm = NO_SHADOW, md = NO_SHADOW, lg = NO_SHADOW },
		background = "#000000",
		surface = { sunken = "#000000", base = "#000000", raised = "#101010", overlay = "#000000" },
		text = { primary = "#FFFFFF", secondary = "#ABABAB", tertiary = "#7D7D7D", disabled = "#4C4C4C" },
		border = "#3C3C3C",
		["border.subtle"] = "#292929",
		["border.strong"] = "#8C8C8C",
		accent = "#FFFFFF",
		["accent.hover"] = "#D2D2D2",
		["accent.text"] = "#000000",
		danger = "#FFFFFF",
		success = "#FFFFFF",
		warning = "#FFFFFF",
		info = "#FFFFFF",
		hover = "#FFFFFF1F",
		pressed = "#FFFFFF3D",
		button = { bg = "#101010", hover = "#262626", pressed = "#3A3A3A" },
		input = { bg = "#000000" },
		menu = { bg = "#101010", hover = "#3A3A3A" },
		popover = { bg = "#000000" },
		backdrop = "#000000B0",
		selection = "#5A5A5A",
		["selection.radius"] = 0,
		["selection.item"] = "#FFFFFF29",
		["focus.ring"] = "#FFFFFF",
		scrollbar = { thumb = "#4A4A4A", ["thumb.active"] = "#FFFFFF", track = "#000000" },
	},
}

ui.theme.register {
	name = "pane-light",
	type = "light",
	extends = "zgx-light",
	tokens = {
		-- One monospaced face throughout (it runs wide, so a size smaller).
		font = {
			mono = "Geist Mono",
			sans = "Geist Mono",
			size = { xs = 10.5, sm = 12, md = 13, lg = 16, xl = 20, xxl = 26 },
			line = { xs = 15, sm = 17, md = 19, lg = 22, xl = 26, xxl = 32 },
		},
		radius = { sm = 0, md = 0, lg = 0, xl = 0, full = 0 },
		shadow = { sm = NO_SHADOW, md = NO_SHADOW, lg = NO_SHADOW },
		background = "#FFFFFF",
		surface = { sunken = "#FFFFFF", base = "#FFFFFF", raised = "#F0F0F0", overlay = "#FFFFFF" },
		text = { primary = "#000000", secondary = "#4A4A4A", tertiary = "#707070", disabled = "#B0B0B0" },
		border = "#BDBDBD",
		["border.subtle"] = "#D6D6D6",
		["border.strong"] = "#6B6B6B",
		accent = "#000000",
		["accent.hover"] = "#333333",
		["accent.text"] = "#FFFFFF",
		danger = "#000000",
		success = "#000000",
		warning = "#000000",
		info = "#000000",
		hover = "#0000001A",
		pressed = "#00000033",
		button = { bg = "#F0F0F0", hover = "#DCDCDC", pressed = "#C8C8C8" },
		input = { bg = "#FFFFFF" },
		menu = { bg = "#F0F0F0", hover = "#CFCFCF" },
		popover = { bg = "#FFFFFF" },
		backdrop = "#000000B0",
		selection = "#B4B4B4",
		["selection.radius"] = 0,
		["selection.item"] = "#00000024",
		["focus.ring"] = "#000000",
		scrollbar = { thumb = "#B0B0B0", ["thumb.active"] = "#000000", track = "#FFFFFF" },
	},
}

-- Settings ----------------------------------------------------------------

-- Applies dark / light / system from Settings.
function M.follow(setting: (name: string) -> any)
	ui.effect(function()
		local choice = setting("theme")
		if choice == "light" then
			ui.theme.set("pane-light")
		elseif choice == "system" then
			ui.theme.follow_system { dark = "pane-dark", light = "pane-light" }
		else
			ui.theme.set("pane-dark")
		end
	end)
end

-- Motion: off when the system or Settings say so.
function M.motion(setting: (name: string) -> any): () -> boolean
	return function()
		local a = setting("animations")
		if a == "off" then
			return false
		elseif a == "on" then
			return true
		end
		return not ui.prefers.reduced_motion:get()
	end
end

return M
