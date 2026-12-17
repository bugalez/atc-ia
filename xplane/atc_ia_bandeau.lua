-- ATC IA : bandeau des derniers messages du contrôleur, sur l'écran ou dans le casque VR.
-- Installé par ATC IA (Configuration → Bandeau X-Plane). Nécessite FlyWithLua NG.
-- Menu Plugins → FlyWithLua → FlyWithLua Macros → « ATC IA : bandeau » pour l'afficher ou le masquer,
-- ou la commande FlyWithLua/ATC_IA/bandeau à associer à une touche ou un bouton.
-- Le script ne fait que lire le fichier Output/atc_ia_bandeau.txt écrit par ATC IA.

if not SUPPORTS_FLOATING_WINDOWS then
    logMsg("ATC IA : cette version de FlyWithLua ne gere pas les fenetres, bandeau indisponible")
    return
end

local FILE = SYSTEM_DIRECTORY .. "Output/atc_ia_bandeau.txt"
local WIDTH, HEIGHT = 620, 170
local COLORS = {
    collationner = 0xFF2FA5FF, -- orange : à collationner
    correction   = 0xFF5050FF, -- rouge : correction
    correct      = 0xFF66DD66, -- vert : collationnement correct
    info         = 0xFFE0E0E0, -- blanc : information
}
local FREQ_COLOR, REPLY_COLOR, CONS_COLOR, TAXI_COLOR = 0xFFFFDD66, 0xFFFF99CC, 0xFF66FFFF, 0xFF4DD3FF
local CHECK_COLOR, CHECK_NOTE_COLOR = 0xFF99FF99, 0xFFCCCCCC
local MAP_FILE = SYSTEM_DIRECTORY .. "Output/atc_ia_roulage.txt"

atcia_wnd = nil
atcia_seq = ""
atcia_lines = {}
atcia_vr_last = -1
dataref("ATCIA_VR", "sim/graphics/VR/enabled", "readonly")
-- position et cap vrais lus à chaque image : le plan de roulage suit l'avion sans décalage
dataref("ATCIA_LAT", "sim/flightmodel/position/latitude", "readonly")
dataref("ATCIA_LON", "sim/flightmodel/position/longitude", "readonly")
dataref("ATCIA_PSI", "sim/flightmodel/position/psi", "readonly")

local function wrap(text, width)
    local out, line = {}, ""
    for word in string.gmatch(text, "%S+") do
        if #line + #word + 1 > width and #line > 0 then
            table.insert(out, line)
            line = word
        else
            line = (#line > 0) and (line .. " " .. word) or word
        end
    end
    if #line > 0 then table.insert(out, line) end
    return out
end

function atcia_read()
    local f = io.open(FILE, "r")
    if f == nil then return end
    local content = f:read("*a")
    f:close()
    local seq = string.match(content, "^N|(%d+)")
    if seq == nil or seq == atcia_seq then return end
    atcia_seq = seq
    local lines = {}
    for l in string.gmatch(content, "[^\n]+") do
        local kind, station, text = string.match(l, "^M|([^|]*)|([^|]*)|(.*)$")
        if kind then
            -- l'ATIS est séparé des autres messages par une ligne vide, avant et après
            local atis = string.upper(station) == "ATIS"
            table.insert(lines, { color = COLORS[kind] or COLORS.info, text = string.upper(station) .. " : " .. text, gap = atis })
        end
        local freq = string.match(l, "^F|(.*)$")
        if freq then table.insert(lines, { color = FREQ_COLOR, text = "Frequence suivante : " .. freq }) end
        local cons = string.match(l, "^C|(.*)$")
        if cons then table.insert(lines, { color = CONS_COLOR, text = "Prochaine contrainte : " .. cons }) end
        local reply = string.match(l, "^R|(.*)$")
        if reply then table.insert(lines, { color = REPLY_COLOR, text = "A transmettre : " .. reply }) end
        local taxi = string.match(l, "^T|(.*)$")
        if taxi then table.insert(lines, 1, { color = TAXI_COLOR, text = "ROULAGE : " .. taxi }) end
        -- check-list en cours : element lu, reponse attendue, explication
        local ck, cr, cx = string.match(l, "^K|([^|]*)|([^|]*)|(.*)$")
        if ck then
            table.insert(lines, 1, { color = CHECK_COLOR, text = "CHECK-LIST " .. ck .. " -> " .. cr })
            if cx ~= "" then table.insert(lines, 2, { color = CHECK_NOTE_COLOR, text = "   " .. cx }) end
        end
    end
    atcia_lines = lines
end

function atcia_build(wnd, x, y)
    if #atcia_lines == 0 then
        imgui.TextUnformatted("En attente des messages d'ATC IA...")
        return
    end
    for k, item in ipairs(atcia_lines) do
        if item.gap and k > 1 then imgui.TextUnformatted(" ") end
        imgui.PushStyleColor(imgui.constant.Col.Text, item.color)
        for _, l in ipairs(wrap(item.text, 78)) do imgui.TextUnformatted(l) end
        imgui.PopStyleColor()
        if item.gap and k < #atcia_lines then imgui.TextUnformatted(" ") end
    end
end

local function place()
    if atcia_wnd == nil then return end
    if ATCIA_VR == 1 then
        float_wnd_set_positioning_mode(atcia_wnd, 4, -1) -- fenêtre dans le casque VR
    else
        float_wnd_set_positioning_mode(atcia_wnd, 0, -1)
    end
    atcia_vr_last = ATCIA_VR
end

function atcia_show()
    if atcia_wnd ~= nil then return end
    atcia_wnd = float_wnd_create(WIDTH, HEIGHT, 1, true)
    float_wnd_set_title(atcia_wnd, "ATC IA")
    float_wnd_set_imgui_builder(atcia_wnd, "atcia_build")
    float_wnd_set_onclose(atcia_wnd, "atcia_closed")
    place()
end

function atcia_closed(wnd)
    atcia_wnd = nil
end

function atcia_hide()
    if atcia_wnd ~= nil then
        float_wnd_destroy(atcia_wnd)
        atcia_wnd = nil
    end
end

function atcia_toggle()
    if atcia_wnd == nil then atcia_show() else atcia_hide() end
end

function atcia_often()
    atcia_read()
    atcia_map_read()
    if atcia_wnd ~= nil and ATCIA_VR ~= atcia_vr_last then place() end
end

-- ---------------------------------------------------------------- plan de roulage (écran, hors VR)
-- Dessiné dans un coin de l'écran pendant le roulage : prochain virage en gros, consigne, itinéraire en jaune,
-- avion au centre nez en haut, noms des taxiways (ceux de l'itinéraire en jaune), point d'arrivée, échelle.
-- Données : Output/atc_ia_roulage.txt (écrit par ATC IA chaque seconde).
-- Réglages : coin de l'écran ("bas_droite", "bas_gauche", "haut_droite", "haut_gauche") et taille en pixels.
ATCIA_MAP_CORNER = ATCIA_MAP_CORNER or "bas_droite"
ATCIA_MAP_SIZE = ATCIA_MAP_SIZE or 360
-- position choisie à la souris (coin bas gauche du plan, en pixels) : gardée d'un vol à l'autre
local MAP_PREF = SYSTEM_DIRECTORY .. "Output/preferences/atc_ia_plan.txt"
ATCIA_MAP_X, ATCIA_MAP_Y = nil, nil
do
    local f = io.open(MAP_PREF, "r")
    if f ~= nil then
        local t = f:read("*a") or ""
        f:close()
        local px, py, ps, pon = string.match(t, "^(%-?%d+) (%-?%d+) (%d+) ?(%d?)")
        if px then
            ATCIA_MAP_X, ATCIA_MAP_Y, ATCIA_MAP_SIZE = tonumber(px), tonumber(py), tonumber(ps)
            if pon == "0" then atcia_map_hidden_pref = true end
        end
    end
end
local function atcia_map_save()
    local f = io.open(MAP_PREF, "w")
    if f == nil then return end
    f:write(string.format("%d %d %d %d\n", math.floor(ATCIA_MAP_X or -1), math.floor(ATCIA_MAP_Y or -1), ATCIA_MAP_SIZE,
        atcia_map_on and 1 or 0))
    f:close()
end
dataref("ATCIA_GS", "sim/flightmodel/position/groundspeed", "readonly")
-- le poste marque la roue avant : distance mesurée depuis le train avant (pas le centre de l'avion)
dataref("ATCIA_NOSEZ", "sim/aircraft/parts/acf_gear_znodef", "readonly", 0)
atcia_map_on = not atcia_map_hidden_pref
atcia_map = nil
atcia_map_vseq = nil   -- dernier « V| » lu (bouton de la page)
atcia_map_goal = nil   -- but du roulage affiché (nouveau roulage : le plan réapparaît)
atcia_map_box = nil    -- cadre dessiné et boutons, pour la souris
atcia_drag = nil
atcia_map_seq = ""
atcia_map_age = 0
atcia_zoom = 300

function atcia_map_read()
    local f = io.open(MAP_FILE, "r")
    if f == nil then atcia_map = nil return end
    local content = f:read("*a")
    f:close()
    local seq = string.match(content, "^N|(%d+)")
    if seq == nil then return end
    if seq == atcia_map_seq then
        atcia_map_age = atcia_map_age + 1
        if atcia_map_age > 4 then atcia_map = nil end -- plus mis à jour : ATC IA arrêté ou roulage fini
        return
    end
    atcia_map_seq, atcia_map_age = seq, 0
    local m = { hdg = 0, lat0 = nil, lon0 = nil, edges = {}, labels = {}, route = {}, text = "", stand = nil,
                turn = nil, finish = nil, rest = nil, goal = "" }
    for l in string.gmatch(content, "[^\n]+") do
        local h = string.match(l, "^H|(.*)$")
        if h then m.hdg = tonumber(h) or 0 end
        local la, lo = string.match(l, "^O|([^|]*)|([^|]*)$")
        if la then m.lat0, m.lon0 = tonumber(la), tonumber(lo) end
        local t = string.match(l, "^T|(.*)$")
        if t then m.text = t end
        local x1, y1, x2, y2, k = string.match(l, "^E|([^|]*)|([^|]*)|([^|]*)|([^|]*)|([^|]*)$")
        if x1 then table.insert(m.edges, { tonumber(x1), tonumber(y1), tonumber(x2), tonumber(y2), tonumber(k) }) end
        local lx, ly, n, onr = string.match(l, "^L|([^|]*)|([^|]*)|([^|]*)|?(%d?)$")
        if lx then table.insert(m.labels, { tonumber(lx), tonumber(ly), n, onr == "1" }) end
        local rx, ry = string.match(l, "^R|([^|]*)|([^|]*)$")
        if rx then table.insert(m.route, { tonumber(rx), tonumber(ry) }) end
        local gs, go, gd = string.match(l, "^G|([^|]*)|([^|]*)|([^|]*)$")
        if gs then m.turn = { side = gs, onto = go, dist = tonumber(gd) or 0 } end
        local fx, fy = string.match(l, "^X|([^|]*)|([^|]*)$")
        if fx then m.finish = { tonumber(fx), tonumber(fy) } end
        local dr, dg = string.match(l, "^D|([^|]*)|(.*)$")
        if dr then m.rest, m.goal = tonumber(dr), dg end
        local v = string.match(l, "^V|(%d+)$")
        if v then m.vseq = v end
        local sn, sla, slo, sh = string.match(l, "^S|([^|]*)|([^|]*)|([^|]*)|([^|]*)$")
        if sn then m.stand = { name = sn, lat = tonumber(sla), lon = tonumber(slo), hdg = tonumber(sh) } end
    end
    -- bouton « Plan dans X-Plane » de la page : afficher / masquer
    if m.vseq ~= nil then
        if atcia_map_vseq ~= nil and m.vseq ~= atcia_map_vseq then atcia_map_on = not atcia_map_on atcia_map_save() end
        atcia_map_vseq = m.vseq
    end
    -- nouveau roulage (autre but : point d'arrêt, poste) : le plan réapparaît
    if m.goal ~= nil and m.goal ~= "" and m.goal ~= atcia_map_goal then
        if atcia_map_goal ~= nil then atcia_map_on = true end
        atcia_map_goal = m.goal
    end
    atcia_map = m
end

local function try(f, ...) pcall(f, ...) end

-- segment coupé au bord du cadre (Liang-Barsky) : un taxiway qui sort du plan reste dessiné jusqu'au bord
local function clip(ax, ay, bx, by, x0, y0, x1, y1)
    local dx, dy = bx - ax, by - ay
    local t0, t1 = 0, 1
    local p = { -dx, dx, -dy, dy }
    local q = { ax - x0, x1 - ax, ay - y0, y1 - ay }
    for i = 1, 4 do
        if p[i] == 0 then
            if q[i] < 0 then return nil end
        else
            local r = q[i] / p[i]
            if p[i] < 0 then if r > t1 then return nil elseif r > t0 then t0 = r end
            else if r < t0 then return nil elseif r < t1 then t1 = r end end
        end
    end
    return ax + t0 * dx, ay + t0 * dy, ax + t1 * dx, ay + t1 * dy
end

-- texte coupé en lignes d'au plus n caractères (aux espaces)
local function wrap(text, n)
    local lines, cur = {}, ""
    for w in string.gmatch(text, "%S+") do
        if cur == "" then cur = w
        elseif #cur + 1 + #w <= n then cur = cur .. " " .. w
        else table.insert(lines, cur) cur = w end
    end
    if cur ~= "" then table.insert(lines, cur) end
    return lines
end

local function line(ax, ay, bx, by, w, r, g, b, a)
    try(graphics.set_color, r, g, b, a or 1)
    try(graphics.set_width, w)
    try(graphics.draw_line, ax, ay, bx, by)
end

-- triangle plein dessiné en traits horizontaux (graphics.draw_triangle manque dans certaines versions de FlyWithLua)
local function fill_tri(ax, ay, bx, by, cx2, cy2, r, g, b, a)
    try(graphics.set_color, r, g, b, a or 1)
    try(graphics.set_width, 2)
    local pts = { { ax, ay }, { bx, by }, { cx2, cy2 } }
    table.sort(pts, function(p, q) return p[2] < q[2] end)
    local function xat(p, q, y)
        if q[2] == p[2] then return p[1] end
        return p[1] + (q[1] - p[1]) * (y - p[2]) / (q[2] - p[2])
    end
    local y = pts[1][2]
    while y <= pts[3][2] do
        local xa = xat(pts[1], pts[3], y)
        local xb = (y < pts[2][2]) and xat(pts[1], pts[2], y) or xat(pts[2], pts[3], y)
        try(graphics.draw_line, xa, y, xb, y)
        y = y + 1.5
    end
end

-- distance restante au poste mesurée depuis la roue avant, et écart latéral (comme le guide d'accostage)
local function nose_ahead()
    local v = math.abs(ATCIA_NOSEZ or 0)
    if v > 50 then v = v * 0.3048 end
    if v < 2 or v > 45 then v = 25 end
    return v
end
local function stand_rem(st)
    local n, ph = nose_ahead(), math.rad(ATCIA_PSI)
    local x = (ATCIA_LON - st.lon) * math.cos(math.rad(st.lat)) * 111320 + n * math.sin(ph)
    local y = (ATCIA_LAT - st.lat) * 110540 + n * math.cos(ph)
    local h = math.rad(st.hdg)
    local dx, dy = math.sin(h), math.cos(h)
    return -(x * dx + y * dy), x * dy - y * dx
end

function atcia_map_draw()
    if not atcia_map_on or atcia_map == nil or ATCIA_VR == 1 then return end
    local m = atcia_map
    local size = ATCIA_MAP_SIZE
    local head = 74 -- bandeau du haut : prochain virage et consigne
    local sh = SCREEN_HIGHT or 1080
    local left = string.find(ATCIA_MAP_CORNER, "gauche") ~= nil
    local top = string.find(ATCIA_MAP_CORNER, "haut") ~= nil
    local x0 = left and 20 or (SCREEN_WIDTH - size - 20)
    local y0 = top and (sh - size - head - 60) or 20
    if ATCIA_MAP_X ~= nil and ATCIA_MAP_X >= 0 then
        x0 = math.max(0, math.min(ATCIA_MAP_X, SCREEN_WIDTH - size))
        y0 = math.max(0, math.min(ATCIA_MAP_Y, sh - size - head))
    end
    local x1, y1 = x0 + size, y0 + size
    local cx, cy = x0 + size / 2, y0 + size * 0.33
    -- zoom : plus près à l'arrêt et avant un virage, plus loin en ligne droite (adouci)
    local gs_kt = (ATCIA_GS or 0) * 1.944
    local want = 330
    if gs_kt < 6 or (m.turn ~= nil and m.turn.dist < 150) then want = 200 end
    atcia_zoom = atcia_zoom + (want - atcia_zoom) * 0.03
    local k = (size * 0.67) / atcia_zoom -- mètres → pixels (atcia_zoom mètres devant l'avion)
    -- décalage de l'avion depuis l'écriture du fichier (mètres est / nord) et cap de cette image
    local ox, oy, hdg = 0, 0, m.hdg
    if m.lat0 ~= nil then
        ox = (ATCIA_LON - m.lon0) * math.cos(math.rad(m.lat0)) * 111320
        oy = (ATCIA_LAT - m.lat0) * 110540
        hdg = ATCIA_PSI
        -- fichier trop ancien ou avion déplacé : on n'affiche pas un plan faux
        if math.abs(ox) > 400 or math.abs(oy) > 400 then return end
    end
    local h = math.rad(hdg)
    local c, s = math.cos(h), math.sin(h)
    local function P(x, y) x, y = x - ox, y - oy return cx + (x * c - y * s) * k, cy + (x * s + y * c) * k end
    local function inside(x, y) return x > x0 + 4 and x < x1 - 4 and y > y0 + 4 and y < y1 - 4 end
    XPLMSetGraphicsState(0, 0, 0, 1, 1, 0, 0)
    -- fond et cadre
    try(graphics.set_color, 0.04, 0.06, 0.09, 0.85)
    try(graphics.draw_rectangle, x0, y0, x1, y1 + head)
    line(x0, y1, x1, y1, 1, 0.35, 0.40, 0.48, 1)
    line(x0, y0, x1, y0, 1, 0.35, 0.40, 0.48, 1) line(x0, y0, x0, y1 + head, 1, 0.35, 0.40, 0.48, 1)
    line(x1, y0, x1, y1 + head, 1, 0.35, 0.40, 0.48, 1) line(x0, y1 + head, x1, y1 + head, 1, 0.35, 0.40, 0.48, 1)
    -- réseau : taxiways gris, pistes rouges, zones sensibles orangées (coupés au bord)
    for _, e in ipairs(m.edges) do
        local ax, ay = P(e[1], e[2])
        local bx, by = P(e[3], e[4])
        local px, py, qx, qy = clip(ax, ay, bx, by, x0 + 2, y0 + 2, x1 - 2, y1 - 2)
        if px then
            if e[5] == 2 then line(px, py, qx, qy, 9, 0.70, 0.18, 0.18, 1)
            elseif e[5] == 3 then line(px, py, qx, qy, 4, 0.90, 0.40, 0.25, 1)
            else line(px, py, qx, qy, 4, 0.42, 0.47, 0.55, 1) end
        end
    end
    -- itinéraire restant : liseré sombre puis jaune vif
    for pass = 1, 2 do
        for i = 2, #m.route do
            local ax, ay = P(m.route[i - 1][1], m.route[i - 1][2])
            local bx, by = P(m.route[i][1], m.route[i][2])
            local px, py, qx, qy = clip(ax, ay, bx, by, x0 + 2, y0 + 2, x1 - 2, y1 - 2)
            if px then
                if pass == 1 then line(px, py, qx, qy, 10, 0.05, 0.05, 0.05, 0.9)
                else line(px, py, qx, qy, 6, 1.0, 0.83, 0.25, 1) end
            end
        end
    end
    -- point d'arrivée : barre rouge (point d'arrêt) ou carré jaune (poste)
    if m.finish then
        local fx, fy = P(m.finish[1], m.finish[2])
        if inside(fx, fy) then
            local hold = string.find(string.lower(m.goal or ""), "arr") ~= nil
            if hold then
                try(graphics.set_color, 0.95, 0.15, 0.15, 1)
                try(graphics.draw_rectangle, fx - 14, fy - 4, fx + 14, fy + 4)
            else
                try(graphics.set_color, 1.0, 0.83, 0.25, 1)
                try(graphics.draw_rectangle, fx - 7, fy - 7, fx + 7, fy + 7)
            end
        end
    end
    -- noms : étiquette sombre, en jaune pour l'itinéraire ; pas deux étiquettes l'une sur l'autre
    local placed = {}
    for pass = 1, 2 do
        for _, l in ipairs(m.labels) do
            if (pass == 1) == (l[4] == true) then
                local lx, ly = P(l[1], l[2])
                local w = 11 * #l[3] + 10
                local free = inside(lx - w / 2, ly - 10) and inside(lx + w / 2, ly + 12)
                for _, q in ipairs(placed) do
                    if math.abs(q[1] - lx) < (q[3] + w) / 2 and math.abs(q[2] - ly) < 24 then free = false end
                end
                if free then
                    table.insert(placed, { lx, ly, w })
                    try(graphics.set_color, 0.02, 0.03, 0.05, 0.85)
                    try(graphics.draw_rectangle, lx - w / 2, ly - 9, lx + w / 2, ly + 13)
                    if l[4] then try(graphics.set_color, 1.0, 0.85, 0.30, 1) else try(graphics.set_color, 0.85, 0.88, 0.92, 1) end
                    try(draw_string_Helvetica_18, lx - w / 2 + 5, ly - 5, l[3])
                end
            end
        end
    end
    -- avion au centre, nez en haut : triangle jaune bordé de noir
    fill_tri(cx, cy + 22, cx - 15, cy - 15, cx + 15, cy - 15, 0.02, 0.02, 0.02, 1)
    fill_tri(cx, cy + 16, cx - 10, cy - 11, cx + 10, cy - 11, 1.0, 0.86, 0.10, 1)
    -- nord : triangle blanc « N » au bord du plan, pointé vers le nord (le plan tourne avec l'avion)
    do
        local nx, ny = -s, c
        local mx, my = x0 + size / 2, y0 + size / 2
        local rr = size / 2 - 22
        local px, py = mx + nx * rr, my + ny * rr
        local qx, qy = -ny, nx
        fill_tri(px + nx * 12, py + ny * 12, px - nx * 8 + qx * 9, py - ny * 8 + qy * 9, px - nx * 8 - qx * 9, py - ny * 8 - qy * 9,
            0.02, 0.02, 0.02, 0.9)
        fill_tri(px + nx * 9, py + ny * 9, px - nx * 6 + qx * 7, py - ny * 6 + qy * 7, px - nx * 6 - qx * 7, py - ny * 6 - qy * 7,
            1, 1, 1, 1)
        try(graphics.set_color, 1, 1, 1, 1)
        try(draw_string_Helvetica_12, px - nx * 22 - 4, py - ny * 22 - 4, "N")
    end
    -- échelle : 100 m
    local sx, sy = x0 + 12, y0 + 12
    line(sx, sy, sx + 100 * k, sy, 2, 0.85, 0.88, 0.92, 1)
    line(sx, sy - 4, sx, sy + 4, 2, 0.85, 0.88, 0.92, 1) line(sx + 100 * k, sy - 4, sx + 100 * k, sy + 4, 2, 0.85, 0.88, 0.92, 1)
    try(draw_string_Helvetica_12, sx + 100 * k + 6, sy - 4, "100 m")
    -- bandeau du haut : prochain virage en gros (flèche + taxiway + distance), puis la consigne sur deux lignes
    local ty = y1 + head - 26
    if m.turn ~= nil and m.turn.side ~= "" then
        local ax, ay = x0 + 26, ty + 6
        local right = string.find(m.turn.side, "droite") ~= nil
        try(graphics.set_color, 1.0, 0.83, 0.25, 1)
        line(ax, ay - 12, ax, ay + 4, 4, 1.0, 0.83, 0.25, 1)
        if right then
            line(ax, ay + 4, ax + 12, ay + 4, 4, 1.0, 0.83, 0.25, 1)
            fill_tri(ax + 20, ay + 4, ax + 11, ay + 11, ax + 11, ay - 3, 1.0, 0.83, 0.25, 1)
        else
            line(ax, ay + 4, ax - 12, ay + 4, 4, 1.0, 0.83, 0.25, 1)
            fill_tri(ax - 20, ay + 4, ax - 11, ay + 11, ax - 11, ay - 3, 1.0, 0.83, 0.25, 1)
        end
        local onto = (m.turn.onto ~= "" and (" sur " .. m.turn.onto)) or ""
        local d = m.turn.dist < 40 and "maintenant" or string.format("dans %d m", math.floor(m.turn.dist / 10 + 0.5) * 10)
        try(graphics.set_color, 1.0, 0.85, 0.30, 1)
        try(draw_string_Helvetica_18, x0 + 52, ty, string.upper(m.turn.side) .. onto .. "  " .. d)
    elseif m.stand ~= nil then
        -- au poste : même distance que le guide d'accostage (roue avant), « STOP » sur la marque
        local rem = stand_rem(m.stand)
        try(graphics.set_color, 1.0, 0.85, 0.30, 1)
        if math.abs(rem) <= 1.0 then try(draw_string_Helvetica_18, x0 + 14, ty, "STOP  " .. (m.stand.name or ""))
        elseif rem < -1.0 then try(draw_string_Helvetica_18, x0 + 14, ty, string.format("TROP LOIN  %.0f m", -rem))
        else try(draw_string_Helvetica_18, x0 + 14, ty, string.format("%s  %.0f m", m.goal or "", rem)) end
    elseif m.rest ~= nil then
        try(graphics.set_color, 1.0, 0.85, 0.30, 1)
        try(draw_string_Helvetica_18, x0 + 14, ty, string.format("%s  %d m", m.goal or "", math.floor(m.rest / 10 + 0.5) * 10))
    end
    -- boutons du bandeau : − + × (taille, masquer) ; le bandeau se saisit à la souris pour déplacer le plan
    local by = y1 + head - 24
    local bx = { x1 - 76, x1 - 52, x1 - 28 }
    local lab = { "-", "+", "x" }
    for i = 1, 3 do
        try(graphics.set_color, 0.16, 0.20, 0.26, 1)
        try(graphics.draw_rectangle, bx[i], by, bx[i] + 20, by + 20)
        try(graphics.set_color, 0.90, 0.93, 0.96, 1)
        try(draw_string_Helvetica_12, bx[i] + 7, by + 5, lab[i])
    end
    atcia_map_box = { x0 = x0, y0 = y0, x1 = x1, y1 = y1, head = head, by = by, bx = bx }
    try(graphics.set_color, 0.85, 0.90, 0.95, 1)
    local tl = wrap(m.text or "", math.floor((size - 20) / 7))
    for i = 1, math.min(2, #tl) do try(draw_string_Helvetica_12, x0 + 10, ty - 8 - 16 * i, tl[i]) end
end

function atcia_map_toggle() atcia_map_on = not atcia_map_on atcia_map_save() end

-- souris : saisir le bandeau du plan pour le déplacer ; − + pour la taille ; x pour le masquer
function atcia_map_mouse()
    local b = atcia_map_box
    if not atcia_map_on or atcia_map == nil or b == nil then atcia_drag = nil return end
    local mx, my = MOUSE_X, MOUSE_Y
    if MOUSE_STATUS == "down" then
        if my >= b.by and my <= b.by + 20 then
            for i = 1, 3 do
                if mx >= b.bx[i] and mx <= b.bx[i] + 20 then
                    if i == 1 then ATCIA_MAP_SIZE = math.max(240, ATCIA_MAP_SIZE - 40)
                    elseif i == 2 then ATCIA_MAP_SIZE = math.min(640, ATCIA_MAP_SIZE + 40)
                    else atcia_map_on = false end
                    ATCIA_MAP_X, ATCIA_MAP_Y = b.x0, b.y0
                    atcia_map_save()
                    RESUME_MOUSE_CLICK = true
                    return
                end
            end
        end
        if mx >= b.x0 and mx <= b.x1 and my >= b.y1 and my <= b.y1 + b.head then
            atcia_drag = { dx = mx - b.x0, dy = my - b.y0 }
            RESUME_MOUSE_CLICK = true
        end
    elseif MOUSE_STATUS == "drag" and atcia_drag ~= nil then
        ATCIA_MAP_X, ATCIA_MAP_Y = mx - atcia_drag.dx, my - atcia_drag.dy
        RESUME_MOUSE_CLICK = true
    elseif MOUSE_STATUS == "up" and atcia_drag ~= nil then
        atcia_drag = nil
        atcia_map_save()
        RESUME_MOUSE_CLICK = true
    end
end
do_on_mouse_click("atcia_map_mouse()")
-- coin suivant : bas droite → bas gauche → haut gauche → haut droite
function atcia_map_corner()
    local order = { "bas_droite", "bas_gauche", "haut_gauche", "haut_droite" }
    for i, c in ipairs(order) do
        if c == ATCIA_MAP_CORNER then
            ATCIA_MAP_CORNER = order[i % 4 + 1]
            ATCIA_MAP_X, ATCIA_MAP_Y = nil, nil
            atcia_map_save()
            return
        end
    end
    ATCIA_MAP_CORNER = "bas_droite"
end

-- Guide d'accostage (comme les panneaux lumineux au bout des postes) : à moins de 70 m du poste, en haut de
-- l'écran ; distance restante et écart calculés à chaque image avec la position réelle de l'avion.
function atcia_vdgs_draw()
    if atcia_map == nil or atcia_map.stand == nil or ATCIA_VR == 1 then return end
    local st = atcia_map.stand
    local rem, lat = stand_rem(st)
    if rem > 70 or rem < -15 or math.abs(lat) > 35 then return end
    local w, hh = 280, 170
    local sh = SCREEN_HIGHT or 1080
    local x0, y0 = SCREEN_WIDTH / 2 - w / 2, sh - hh - 90
    try(graphics.set_color, 0.02, 0.02, 0.02, 0.88)
    try(graphics.draw_rectangle, x0, y0, x0 + w, y0 + hh)
    try(graphics.set_color, 1.0, 0.83, 0.30, 1)
    try(draw_string_Helvetica_18, x0 + 12, y0 + hh - 26, "POSTE " .. st.name)
    local cx = x0 + w / 2
    if rem <= 1.0 and rem >= -1.0 then
        try(graphics.set_color, 0.95, 0.15, 0.15, 1)
        try(graphics.draw_rectangle, x0 + 40, y0 + 40, x0 + w - 40, y0 + 100)
        try(graphics.set_color, 1, 1, 1, 1)
        try(draw_string_Helvetica_18, cx - 22, y0 + 63, "STOP")
        return
    end
    if rem < -1.0 then
        try(graphics.set_color, 0.95, 0.15, 0.15, 1)
        try(draw_string_Helvetica_18, cx - 50, y0 + 70, "TROP LOIN")
        try(draw_string_Helvetica_18, cx - 30, y0 + 40, string.format("%.0f m", -rem))
        return
    end
    -- barre de rapprochement : pleine à 30 m et plus, vide à l'arrêt
    local frac = math.min(rem, 30) / 30
    try(graphics.set_color, 0.25, 0.85, 0.35, 1)
    try(graphics.draw_rectangle, cx - 12, y0 + 30, cx + 12, y0 + 30 + 90 * frac)
    try(graphics.set_color, 1, 1, 1, 1)
    try(draw_string_Helvetica_18, cx + 24, y0 + 60, rem < 10 and string.format("%.1f m", rem) or string.format("%.0f m", rem))
    -- écart : flèche vers le côté où il faut tourner (avion à droite de l'axe = tourner à gauche)
    if math.abs(lat) > 0.8 then
        try(graphics.set_color, 1.0, 0.83, 0.30, 1)
        local ay = y0 + 75
        if lat > 0 then
            fill_tri(x0 + 20, ay, x0 + 55, ay + 22, x0 + 55, ay - 22, 1.0, 0.83, 0.30, 1)
            try(draw_string_Helvetica_18, x0 + 18, ay - 50, string.format("%.1f m", lat))
        else
            fill_tri(x0 + w - 20, ay, x0 + w - 55, ay + 22, x0 + w - 55, ay - 22, 1.0, 0.83, 0.30, 1)
            try(draw_string_Helvetica_18, x0 + w - 70, ay - 50, string.format("%.1f m", -lat))
        end
    else
        try(graphics.set_color, 0.25, 0.85, 0.35, 1)
        try(draw_string_Helvetica_18, x0 + 14, y0 + 8, "dans l'axe")
    end
end
do_every_draw("atcia_vdgs_draw()")

do_every_draw("atcia_map_draw()")
add_macro("ATC IA : plan de roulage", "atcia_map_on = true", "atcia_map_on = false", "activate")
create_command("FlyWithLua/ATC_IA/plan_roulage", "ATC IA : afficher ou masquer le plan de roulage", "atcia_map_toggle()", "", "")
create_command("FlyWithLua/ATC_IA/plan_roulage_coin", "ATC IA : changer le coin du plan de roulage", "atcia_map_corner()", "", "")
add_macro("ATC IA : plan de roulage, coin suivant", "atcia_map_corner()")

add_macro("ATC IA : bandeau", "atcia_show()", "atcia_hide()", "activate")
create_command("FlyWithLua/ATC_IA/bandeau", "ATC IA : afficher ou masquer le bandeau", "atcia_toggle()", "", "")
do_often("atcia_often()")
