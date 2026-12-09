--- Touchline FC - Probe completo de tablas career_* y campos de players
local json = require 'imports/external/json'

local USERPROFILE = (os and os.getenv and os.getenv("USERPROFILE")) or "C:\\Users\\Public"
local OUT_FILE = USERPROFILE .. "\\Documents\\TouchlineFC\\bridge\\probes\\injuries_probe.json"

local result = {
    in_cm = (IsInCM and IsInCM()) or false,
    all_tables = {},
    career_tables = {},
    players_fields = {},
}

if GetDBTablesNames and LE and LE.db then
    local ok_names, names = pcall(GetDBTablesNames)
    if ok_names and type(names) == "table" then
        table.sort(names)
        for _, tname in ipairs(names) do
            local tbl = LE.db:GetTable(tname)
            local wr = tbl and tonumber(tbl.written_records) or 0
            table.insert(result.all_tables, { name = tostring(tname), rows = wr })
            local low = string.lower(tostring(tname))
            if string.sub(low, 1, 7) == "career_" or string.find(low, "player", 1, true) then
                local fnames = {}
                if tbl and tbl.fields then
                    for k, _ in pairs(tbl.fields) do table.insert(fnames, tostring(k)) end
                    table.sort(fnames)
                end
                result.career_tables[tostring(tname)] = { rows = wr, fields = fnames }
            end
        end
    end

    local ptbl = LE.db:GetTable("players")
    if ptbl and ptbl.fields then
        for k, _ in pairs(ptbl.fields) do
            table.insert(result.players_fields, tostring(k))
        end
        table.sort(result.players_fields)
    end
end

local f = io.open(OUT_FILE, "w")
if f then
    f:write(json.encode(result))
    f:close()
    pcall(MessageBox, "Touchline FC", "Tablas exportadas en:\n" .. OUT_FILE)
end
