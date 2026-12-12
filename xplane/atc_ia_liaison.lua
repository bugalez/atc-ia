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

local function open_ref(path)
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

do_every_frame("atcl_frame()")
do_often("atcl_often()")
logMsg("ATC IA liaison : script charge, en attente d'ATC IA")
