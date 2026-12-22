-- Messages in the window's bottom corner: what went wrong, what was done.
-- Pane's own rather than `ui.toast`, whose corners are always round.

local icons = require("./icons")
local dither = require("./dither")

local M = {}

type Toast = { id: number, title: string }
local shown = ui.state("shown", {} :: { Toast })
-- How long one stays, and how many show at once (older ones make way).
local STAY_MS = 6000
local MOST = 4
local made = 0

local function dismiss(id: number)
	shown:update(function(list: { Toast })
		local out = {}
		for _, t in list do
			if t.id ~= id then
				table.insert(out, t)
			end
		end
		return out
	end)
end

function M.show(title: string)
	made += 1
	local id = ui.now() + made
	shown:update(function(list: { Toast })
		local out = { table.unpack(list, math.max(1, #list - MOST + 2)) }
		table.insert(out, { id = id, title = title })
		return out
	end)
end

-- Put it once in the window.
function M.host(): Node
	return ui.layer {
		label = "Messages",
		placement = { x = "end", y = "end", inset = { 0, 16, 16, 0 } },
		ui.column {
			gap = 8,
			items = "end",
			ui.each(shown, function(t: Toast)
				-- The row's own timer: one made in `show` would go with
				-- whatever effect called it.
				ui.after(STAY_MS, function()
					dismiss(t.id)
				end)
				return ui.row {
					role = "status",
					label = t.title,
					relative = true,
					max_w = 420,
					pl = 12,
					pr = 6,
					py = 8,
					gap = 10,
					items = "center",
					bg = "$surface.overlay",
					border = 1,
					border_color = "$border.strong",
					icons.icon("info", 16),
					ui.text { t.title, literal = true, wrap = true, shrink = 1, min_w = 0 },
					ui.button {
						label = "Dismiss",
						on_click = function()
							dismiss(t.id)
						end,
						w = 24,
						h = 24,
						p = 0,
						shrink = 0,
						bg = "#00000000",
						color = "$text.secondary",
						hover = { bg = "$accent", color = "$accent.text" },
						items = "center",
						justify = "center",
						icons.icon("close", 12),
					},
					dither.reveal(nil, 4, 220),
				}
			end, {
				key = function(t: Toast)
					return t.id
				end,
			}),
		},
	}
end

return M
