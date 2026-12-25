-- ATC IA : liaison avec X-Plane par FlyWithLua (sans le réseau UDP d'X-Plane).
-- Installé et mis à jour par ATC IA. Nécessite FlyWithLua NG.
--
-- Pourquoi : sous Linux avec Proton, le réseau UDP d'X-Plane peut tomber en panne
-- (« Échec de l'initialisation de la connectivité réseau UDP (RAKNET) »). Ce script lit
-- lui-même les valeurs de l'avion et les échange avec ATC IA par trois petits fichiers
-- du dossier Output d'X-Plane :
--   atc_ia_abonnement.txt  (écrit par ATC IA)  : les valeurs à lire, une par ligne « D|n|dataref »
--   atc_ia_donnees.txt     (écrit ici)         : « N|numéro|abonnement » puis « V|v0|v1|... », 10 fois par seconde
--   atc_ia_ordres.txt      (écrit par ATC IA)  : « O|n|C|commande » ou « O|n|S|dataref|valeur »
-- Chaque fichier se termine par une ligne « Z » : un fichier sans elle est en cours d'écriture et attend.
-- Le script ne fait rien tant qu'ATC IA ne l'a pas abonné.

local DIR = SYSTEM_DIRECTORY .. "Output/"
local SUB_FILE = DIR .. "atc_ia_abonnement.txt"
local DATA_FILE = DIR .. "atc_ia_donnees.txt"
local ORDERS_FILE = DIR .. "atc_ia_ordres.txt"

atcl_sub_id = nil        -- abonnement en cours (nil : ATC IA absent)
atcl_refs = {}           -- valeurs à lire, dans l'ordre de l'abonnement (false : absente de cet avion)
atcl_count = 0
atcl_set_refs = {}       -- datarefs déjà ouvertes pour les ordres « S »
atcl_seq = 0
atcl_last_order = nil    -- dernier ordre exécuté (nil : pas encore lu le fichier)
atcl_last_write = -1
atcl_last_sub = -1
atcl_often_time = -1
atcl_err_logged = false

dataref("ATCL_TIME", "sim/time/total_running_time_sec", "readonly")

local function note_error(where, err)
    if not atcl_err_logged then
        logMsg("ATC IA liaison : erreur (" .. where .. ") : " .. tostring(err))
        atcl_err_logged = true
    end
end

-- « chemin[3] » → « chemin », 3
local function split_index(path)
    local base, i = string.match(path, "^(.-)%[(%d+)%]$")
    if base then return base, tonumber(i) end
    return path, 0
end

-- valeurs calculées par ce script (relief sondé), demandées comme des datarefs « atcia/… »
atcl_relief = { ok = 0, max_ft = 0, ahead_ft = 0 }

local function open_ref(path)
    local key = string.match(path, "^atcia/relief_(.+)$")
    if key then return { pseudo = key } end
    local base, i = split_index(path)
    if XPLMFindDataRef ~= nil then
        local ok, h = pcall(XPLMFindDataRef, base)
        if ok and h == nil then return nil end
    end
    local ok, t = pcall(dataref_table, base)
    if not ok or t == nil then return nil end
    return { t = t, i = i }
end

local function read_ref(r)
    if not r then return 0 end
    if r.pseudo then return atcl_relief[r.pseudo] or 0 end
    local ok, v = pcall(function() return r.t[r.i] end)
    if not ok or v == nil then return 0 end
    if type(v) == "number" then return v end
    if type(v) == "boolean" then return v and 1 or 0 end
    if type(v) == "string" then
        -- tableau d'octets (texte, ex. indicatif de la balise) : code du caractère demandé.
        -- Selon la version de FlyWithLua, t[i] rend le texte entier ou la fin du texte à partir de i :
        -- on relit donc le texte entier (t[0]) et on y prend le caractère i (évite « IP » pour « IGPE »).
        local okf, full = pcall(function() return r.t[0] end)
        if okf and type(full) == "string" and #full > 1 then return string.byte(full, r.i + 1) or 0 end
        if #v == 1 then return string.byte(v) or 0 end
        return string.byte(v, 1) or 0
    end
    return tonumber(v) or 0
end

local function read_file(path)
    local f = io.open(path, "r")
    if f == nil then return nil end
    local c = f:read("*a")
    f:close()
    return c
end

local function complete(c)
    return c ~= nil and (string.find(c, "\nZ") ~= nil or string.sub(c, 1, 1) == "Z")
end

function atcl_read_sub()
    local c = read_file(SUB_FILE)
    if c == nil then
        if atcl_sub_id ~= nil then logMsg("ATC IA liaison : ATC IA arrêté, plus d'envoi") end
        atcl_sub_id, atcl_refs, atcl_count = nil, {}, 0
        return
    end
    if not complete(c) then return end
    local id = string.match(c, "^A|(%d+)")
    if id == nil or id == atcl_sub_id then return end
    local paths, n = {}, 0
    for i, p in string.gmatch(c, "D|(%d+)|([^\n]+)") do
        local k = tonumber(i) + 1
        paths[k] = p
        if k > n then n = k end
    end
    local refs, missing = {}, 0
    for k = 1, n do
        local r = paths[k] and open_ref(paths[k]) or nil
        if r == nil then missing = missing + 1 end
        refs[k] = r or false
    end
    atcl_sub_id, atcl_refs, atcl_count = id, refs, n
    logMsg(string.format("ATC IA liaison : abonnement %s, %d valeurs (%d absentes de cet avion)", id, n, missing))
end

function atcl_write_data()
    if atcl_sub_id == nil then return end
    atcl_seq = atcl_seq + 1
    local parts = {}
    for k = 1, atcl_count do
        parts[k] = string.format("%.10g", read_ref(atcl_refs[k]))
    end
    -- écriture directe (pas de renommage : sous Windows il échoue si le fichier existe) ;
    -- ATC IA ignore un fichier sans la ligne finale « Z »
    local f = io.open(DATA_FILE, "w")
    if f == nil then return end
    f:write("N|" .. atcl_seq .. "|" .. atcl_sub_id .. "\nV|" .. table.concat(parts, "|") .. "\nZ\n")
    f:close()
end

local function exec_order(kind, rest)
    if kind == "C" then
        local ok, err = pcall(command_once, rest)
        if not ok then note_error("commande " .. rest, err) end
    elseif kind == "S" then
        local path, val = string.match(rest, "^(.-)|([^|]*)$")
        local v = tonumber(val)
        if path == nil or v == nil then return end
        local r = atcl_set_refs[path]
        if r == nil then
            r = open_ref(path) or false
            atcl_set_refs[path] = r
        end
        if not r then
            note_error("dataref absente", path)
            return
        end
        local ok, err = pcall(function() r.t[r.i] = v end)
        if not ok then note_error("ecriture " .. path, err) end
    end
end

function atcl_run_orders()
    local c = read_file(ORDERS_FILE)
    if c == nil then
        if atcl_last_order == nil then atcl_last_order = 0 end
        return
    end
    if not complete(c) then return end
    local first = (atcl_last_order == nil)
    local maxn = atcl_last_order or 0
    for line in string.gmatch(c, "[^\n]+") do
        local n, kind, rest = string.match(line, "^O|(%d+)|(%a)|(.*)$")
        n = tonumber(n)
        if n ~= nil and n > (atcl_last_order or 0) then
            -- au démarrage du script : les ordres déjà présents sont anciens, on ne les rejoue pas
            if not first then exec_order(kind, rest) end
            if n > maxn then maxn = n end
        end
    end
    atcl_last_order = maxn
end

local function cycle(sub)
    if sub then
        local ok, err = pcall(atcl_read_sub)
        if not ok then note_error("abonnement", err) end
    end
    local ok, err = pcall(atcl_run_orders)
    if not ok then note_error("ordres", err) end
    ok, err = pcall(atcl_write_data)
    if not ok then note_error("donnees", err) end
end

-- 10 fois par seconde (temps réel du simulateur)
function atcl_frame()
    local now = ATCL_TIME or 0
    if now < atcl_last_write or now - atcl_last_write >= 0.1 then
        local sub = (now < atcl_last_sub or now - atcl_last_sub >= 1)
        if sub then atcl_last_sub = now end
        atcl_last_write = now
        cycle(sub)
    end
end

-- secours : au moins une fois par seconde si le temps du simulateur ne bouge plus
function atcl_often()
    local now = ATCL_TIME or 0
    if now == atcl_often_time then cycle(true) end
    atcl_often_time = now
end

-- ---------------------------------------------------------------- relief (3.6.9)
-- X-Plane connaît le relief du paysage chargé autour de l'avion : on le sonde (XPLMProbeTerrainXYZ) toutes les
-- 5 secondes sur des cercles de 2 à 25 NM et devant l'avion (15 NM). ATC IA en tire une altitude minimale de
-- sécurité pour le guidage radar. En cas d'échec (bibliothèque introuvable…), relief_ok reste à 0 et ATC IA s'en passe.
local probe = { ready = false, failed = false, last = -100 }

-- cap vrai de l'avion (lu à la demande : une dataref absente ne doit pas arrêter le script)
local function heading_true()
    if probe.psi == nil then
        local ok, t = pcall(dataref_table, "sim/flightmodel/position/psi")
        probe.psi = ok and t or false
    end
    if not probe.psi then return 0 end
    local ok, v = pcall(function() return probe.psi[0] end)
    return (ok and tonumber(v)) or 0
end

local function probe_init()
    local ok, err = pcall(function()
        local ffi = require("ffi")
        ffi.cdef[[
            typedef void * XPLMProbeRef;
            typedef struct { int structSize; float locationX; float locationY; float locationZ;
                float normalX; float normalY; float normalZ; float velocityX; float velocityY; float velocityZ;
                int is_wet; } XPLMProbeInfo_t;
            XPLMProbeRef XPLMCreateProbe(int inProbeType);
            int XPLMProbeTerrainXYZ(XPLMProbeRef inProbe, float inX, float inY, float inZ, XPLMProbeInfo_t * outInfo);
            void XPLMWorldToLocal(double inLatitude, double inLongitude, double inAltitude, double * outX, double * outY, double * outZ);
            void XPLMLocalToWorld(double inX, double inY, double inZ, double * outLatitude, double * outLongitude, double * outAltitude);
        ]]
        local lib
        if SYSTEM == "IBM" then lib = ffi.load("XPLM_64")
        elseif SYSTEM == "LIN" then lib = ffi.load("Resources/plugins/XPLM_64.so")
        else lib = ffi.load("Resources/plugins/XPLM.framework/XPLM") end
        probe.ffi, probe.lib = ffi, lib
        probe.ref = lib.XPLMCreateProbe(0)
        probe.info = ffi.new("XPLMProbeInfo_t[1]")
        probe.info[0].structSize = ffi.sizeof("XPLMProbeInfo_t")
        probe.x, probe.y, probe.z = ffi.new("double[1]"), ffi.new("double[1]"), ffi.new("double[1]")
        probe.la, probe.lo, probe.al = ffi.new("double[1]"), ffi.new("double[1]"), ffi.new("double[1]")
    end)
    if ok then probe.ready = true
    else
        probe.failed = true
        logMsg("ATC IA liaison : sonde du relief indisponible (" .. tostring(err) .. ")")
    end
end

-- altitude du sol (ft) au point lat/lon, ou nil hors du paysage chargé
local function ground_ft(lat, lon)
    local l = probe.lib
    l.XPLMWorldToLocal(lat, lon, 0, probe.x, probe.y, probe.z)
    if l.XPLMProbeTerrainXYZ(probe.ref, probe.x[0], probe.y[0], probe.z[0], probe.info) ~= 0 then return nil end
    local i = probe.info[0]
    l.XPLMLocalToWorld(i.locationX, i.locationY, i.locationZ, probe.la, probe.lo, probe.al)
    return probe.al[0] * 3.28084
end

local function offset(lat, lon, nm, brg)
    local r = math.rad(brg)
    return lat + nm * math.cos(r) / 60, lon + nm * math.sin(r) / (60 * math.max(0.05, math.cos(math.rad(lat))))
end

function atcl_relief_tick()
    if atcl_sub_id == nil or probe.failed then return end
    local now = ATCL_TIME or 0
    if now - probe.last < 5 and now >= probe.last then return end
    probe.last = now
    if not probe.ready then probe_init() if not probe.ready then return end end
    local ok, err = pcall(function()
        local lat, lon = LATITUDE, LONGITUDE
        local maxf, ahead, n = -1000, -1000, 0
        for _, d in ipairs({ 0, 2, 5, 10, 15, 20, 25 }) do
            for b = 0, 330, 30 do
                local la, lo = offset(lat, lon, d, b)
                local g = ground_ft(la, lo)
                if g then n = n + 1 if g > maxf then maxf = g end end
                if d == 0 then break end
            end
        end
        for d = 1, 15 do
            for _, db in ipairs({ -10, 0, 10 }) do
                local la, lo = offset(lat, lon, d, heading_true() + db)
                local g = ground_ft(la, lo)
                if g and g > ahead then ahead = g end
            end
        end
        if n > 10 then
            atcl_relief.ok, atcl_relief.max_ft, atcl_relief.ahead_ft = 1, math.floor(maxf), math.floor(math.max(ahead, 0))
        else
            atcl_relief.ok = 0
        end
    end)
    if not ok then
        probe.failed = true
        atcl_relief.ok = 0
        logMsg("ATC IA liaison : sonde du relief en erreur (" .. tostring(err) .. ")")
    end
end

do_often("atcl_relief_tick()")
do_every_frame("atcl_frame()")
do_often("atcl_often()")
logMsg("ATC IA liaison : script charge, en attente d'ATC IA")
