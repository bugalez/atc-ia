-- Faux FlyWithLua pour tester xplane/atc_ia_liaison.lua sans X-Plane (lua5.1).
--   lua5.1 tests/lua/faux_flywithlua.lua <dossier X-Plane factice> <script> <secondes>
-- Simule quelques datarefs, exécute le script image par image (20 images par seconde)
-- et note les commandes reçues dans <dossier>/Output/faux_commandes.txt.
local base, script, seconds = arg[1], arg[2], tonumber(arg[3] or "2")

SYSTEM_DIRECTORY = base .. "/"
local store = {
    ["sim/time/total_running_time_sec"] = { [0] = 100 },
    ["sim/flightmodel/position/latitude"] = { [0] = 33.9425123 },
    ["sim/flightmodel/position/longitude"] = { [0] = -118.4080567 },
    ["sim/cockpit2/gauges/indicators/altitude_ft_pilot"] = { [0] = 125 },
    ["sim/cockpit2/radios/actuators/com1_frequency_hz_833"] = { [0] = 121650 },
    ["sim/flightmodel/engine/ENGN_running"] = { [0] = 1, [1] = 1 },
    ["sim/cockpit2/radios/indicators/nav1_nav_id"] = { [0] = "ILAX" },
}
local commands = {}

function logMsg(s) io.stderr:write("[FWL] " .. s .. "\n") end

function dataref_table(path)
    local d = store[path]
    if d == nil then error("dataref introuvable : " .. path) end
    return setmetatable({}, {
        __index = function(_, i)
            local v = d[i]
            -- texte : entier, ou la fin à partir de i (FAUX_FWL_SUFFIXE=1, comme certaines versions de FlyWithLua)
            if type(d[0]) == "string" then
                if os.getenv("FAUX_FWL_SUFFIXE") == "1" then return string.sub(d[0], i + 1) end
                return d[0]
            end
            return v
        end,
        __newindex = function(_, i, v) d[i] = v end,
    })
end

function dataref(var, path, mode, idx)
    local t = dataref_table(path)
    _G[var] = t[idx or 0]
    table.insert(bindings, { var = var, t = t, i = idx or 0 })
end
bindings = {}

function command_once(path) table.insert(commands, path) end

local frame_fns, often_fns = {}, {}
function do_every_frame(s) table.insert(frame_fns, s) end
function do_often(s) table.insert(often_fns, s) end

dofile(script)

local frames = math.floor(seconds * 20)
for f = 1, frames do
    store["sim/time/total_running_time_sec"][0] = 100 + f * 0.05
    for _, b in ipairs(bindings) do _G[b.var] = b.t[b.i] end
    for _, s in ipairs(frame_fns) do assert(loadstring(s))() end
    if f % 20 == 0 then for _, s in ipairs(often_fns) do assert(loadstring(s))() end end
    os.execute("sleep 0.05") -- au rythme réel, pour qu'ATC IA puisse écrire pendant ce temps
end

local out = io.open(base .. "/Output/faux_commandes.txt", "w")
for _, c in ipairs(commands) do out:write(c .. "\n") end
out:write("COM1=" .. tostring(store["sim/cockpit2/radios/actuators/com1_frequency_hz_833"][0]) .. "\n")
out:close()
