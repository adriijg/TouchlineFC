--- Touchline FC - Sonda segura para localizar lesiones reales en EA FC 25
local json = require 'imports/external/json'

local USERPROFILE = (os and os.getenv and os.getenv("USERPROFILE")) or "C:\\Users\\Public"
local OUT_FILE = USERPROFILE .. "\\Documents\\TouchlineFC\\bridge\\probes\\game_injuries_probe.json"

local result = {
    in_cm = (IsInCM and IsInCM()) or false,
    le_injury_funcs = {},
    squad_matches = {},
}

-- Listar funciones globales de Live Editor relacionadas con lesiones, fitness o estado de jugador
for k, v in pairs(_G) do
    local ks = tostring(k)
    local low = string.lower(ks)
    if type(v) == "function" and (
        string.find(low, "injur", 1, true)
        or string.find(low, "fitness", 1, true)
        or string.find(low, "recover", 1, true)
        or string.find(low, "stamina", 1, true)
    ) then
        table.insert(result.le_injury_funcs, ks)
    end
end
table.sort(result.le_injury_funcs)

if result.in_cm and GetUserTeamID and GetPlayerIDSForTeam then
    local ok_tid, tid = pcall(GetUserTeamID)
    if ok_tid and tid then
        local ok_ids, pids = pcall(GetPlayerIDSForTeam, tid)
        if ok_ids and type(pids) == "table" then
            for pid, flag in pairs(pids) do
                if flag then
                    local pname = ""
                    if GetPlayerName then
                        local ok_n, n = pcall(GetPlayerName, pid)
                        if ok_n and n then pname = tostring(n) end
                    end
                    local fit = nil
                    if GetPlayerFitness then
                        local ok_f, f = pcall(GetPlayerFitness, pid)
                        if ok_f then fit = f end
                    end
                    local low_n = string.lower(pname)
                    if string.find(low_n, "sierra", 1, true) or (type(fit) == "number" and fit < 85) then
                        table.insert(result.squad_matches, {
                            playerid = pid,
                            name = pname,
                            fitness = fit,
                        })
                    end
                end
            end
        end
    end
end

local f = io.open(OUT_FILE, "w")
if f then
    f:write(json.encode(result))
    f:close()
    pcall(MessageBox, "Touchline FC", "Sonda de lesiones exportada en:\n" .. OUT_FILE)
end
