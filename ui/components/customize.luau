-- Customize look: Pane's appearance. Theme, dithered pictures, density and
-- motion. Every change applies live and is saved by Rust (set_setting).
-- Settings → Appearance shows the same `panel()`.

local state = require("../state")
local icons = require("./icons")
local common = require("./common")

local M = {}

M.open = ui.state("customize_open", false)
-- The settings here, for "Reset".
M.KEYS = { "theme", "dither_pictures", "density", "animations" }

local function set(key: string, value: any)
	ui.invoke("set_setting", { key = key, value = value })
end

local function section(title: string, hint: string?, body: Node): Node
	return ui.column {
		w_full = true,
		gap = 10,
		ui.column {
			w_full = true,
			gap = 2,
			ui.text { title, weight = 600 },
			ui.show(hint ~= nil, ui.text { hint or "", color = "$text.tertiary", text_size = "$font.size.sm", wrap = true }),
		},
		body,
	}
end

local function segmented(key: string, label: string, options: { { label: string, value: any } }): Node
	return common.segmented {
		label = label,
		options = options,
		value = function()
			return state.setting(key)
		end,
		on_change = function(v)
			set(key, v)
		end,
	}
end

-- The customizer's controls (no frame): reused by Settings → Appearance.
function M.panel(): Node
	return ui.column {
		w_full = true,
		gap = 22,
		section(
			"Theme",
			"White on black, or black on white. System follows Windows.",
			segmented("theme", "Theme", {
				{ label = "Black", value = "dark" },
				{ label = "White", value = "light" },
				{ label = "System", value = "system" },
			})
		),
		section(
			"Pictures",
			"Thumbnails and previews. A dithered preview shows its real colours while the pointer is over it.",
			segmented("dither_pictures", "Pictures", {
				{ label = "Dithered", value = true },
				{ label = "Original", value = false },
			})
		),
		section(
			"Density",
			"How tall the rows of a folder are.",
			segmented("density", "Density", {
				{ label = "Comfortable", value = "comfortable" },
				{ label = "Compact", value = "compact" },
			})
		),
		section(
			"Motion",
			"System follows Windows' animation effects setting.",
			segmented("animations", "Motion", {
				{ label = "System", value = "system" },
				{ label = "On", value = "on" },
				{ label = "Off", value = "off" },
			})
		),
	}
end

-- The customizer as a side sheet.
function M.sheet(): Node
	return ui.modal {
		open = M.open,
		label = "Customize look",
		placement = { x = "end", y = "start", inset = 12 },
		w = 420,
		p = 0,
		bg = "#00000000",
		build = function()
			return ui.column {
				w = 420,
				-- As tall as the window allows (less the inset); the controls
				-- scroll inside. A modal's panel doesn't take a percentage
				-- height, so this reads the window's size.
				-- (read once as it opens: no script runs while resizing).
				h = (function()
					local size = ui.window.size:peek()
					return if size and size.height then math.max(320, size.height - 24) else 600
				end)(),
				p = 22,
				gap = 20,
				bg = "$surface.overlay",
				border = 1,
				border_color = "$border.strong",
				ui.row {
					w_full = true,
					items = "center",
					gap = 10,
					icons.icon("palette", 16),
					ui.text { "Customize look", text_size = "$font.size.lg", weight = 600, grow = 1 },
					ui.button {
						label = "Reset look",
						on_click = function()
							ui.invoke("reset_settings", {
								keys = M.KEYS,
							})
						end,
						px = 10,
						h = 28,
						bg = "#00000000",
						hover = { bg = "$hover" },
						ui.text { "Reset", color = "$text.secondary", text_size = "$font.size.sm" },
					},
					ui.button {
						label = "Close",
						on_click = ui.set(M.open, false),
						w = 28,
						h = 28,
						p = 0,
						bg = "#00000000",
						hover = { bg = "$hover" },
						items = "center",
						justify = "center",
						icons.icon("close", 12),
					},
				},
				ui.scroll { w_full = true, grow = 1, gap = 0, M.panel() },
			}
		end,
	}
end

return M
