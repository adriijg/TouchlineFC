--- Touchline FC - Export Seed: Exporta tablas base a CSV en data-seed\ (sustituye RDBM 25)
--- Ejecutar preferiblemente fuera de Modo Carrera (menú principal). Solo lectura.

local USERPROFILE = (os and os.getenv and os.getenv("USERPROFILE")) or "C:\\Users\\Public"
local BRIDGE_DIR = USERPROFILE .. "\\Documents\\TouchlineFC\\bridge"
local SEED_DIR = USERPROFILE .. "\\Documents\\TouchlineFC\\data-seed"
local PROGRESS_FILE = BRIDGE_DIR .. "\\probes\\seed_progress.log"

if os and type(os.execute) == "function" then
    pcall(os.execute, 'mkdir "' .. SEED_DIR .. '" 2>NUL')
    pcall(os.execute, 'mkdir "' .. BRIDGE_DIR .. '\\probes" 2>NUL')
end

local ok_json, json = pcall(require, 'imports/external/json')

local function log(msg)
    local text = "[Touchline] " .. tostring(msg)
    if LOGGER and LOGGER.LogInfo then
        pcall(function() LOGGER:LogInfo(text) end)
    end
end

local function read_file(path)
    local ok, f = pcall(io.open, path, "r")
    if not ok or not f then return nil end
    local content = f:read("*a")
    f:close()
    return content
end

local function write_file(path, s, mode)
    local ok, f = pcall(io.open, path, mode or "w")
    if not ok or not f then return false, tostring(f) end
    local ok_w, err = pcall(function() f:write(s) end)
    pcall(function() f:close() end)
    return ok_w, err
end

local function write_json(path, tbl, mode)
    if not ok_json or not json then return false, "json module missing" end
    local ok_e, encoded = pcall(json.encode, tbl)
    if not ok_e then return false, tostring(encoded) end
    return write_file(path, encoded, mode)
end

local function csv_escape(val)
    if val == nil then return "" end
    local s = tostring(val)
    if string.find(s, '[,"\r\n]') then
        s = '"' .. string.gsub(s, '"', '""') .. '"'
    end
    return s
end

local function safe_first_record(t)
    if not t then return 0 end
    if type(t.first_record) ~= "number" or t.first_record <= 0x10000 then return 0 end
    if type(t.record_size) ~= "number" or t.record_size <= 0 then return 0 end
    if type(t.written_records) ~= "number" or t.written_records <= 0 then return 0 end
    return t:GetFirstRecord()
end

local RESOLVED_NAME_CONFIG = {
    players = {
        id_field = "playerid",
        resolver = function(id) return GetPlayerName(id) end,
    },
    teams = {
        id_field = "teamid",
        resolver = function(id) return GetTeamName(id) end,
    },
    leagues = {
        id_field = "leagueid",
        resolver = function(id) return GetCompetitionNameByID(id) end,
    },
}

local SEED_TABLES = {
    "players",
    "teams",
    "leagues",
    "leagueteamlinks",
    "teamplayerlinks",
    "playernames",
    "dcplayernames",
    "editedplayernames",
    "nations",
}

local summary = {}
local errors = {}

write_file(PROGRESS_FILE, "", "w")

for _, tname in ipairs(SEED_TABLES) do
    write_file(PROGRESS_FILE, "START " .. tname .. "\n", "a")
    local ok_t, err_or_count = pcall(function()
        local t = LE.db:GetTable(tname)
        if not t then error("GetTable devolvió nil") end

        local fields = {}
        if type(t.fields) == "table" then
            for fname, _ in pairs(t.fields) do
                table.insert(fields, tostring(fname))
            end
        end
        table.sort(fields)
        if #fields == 0 then error("sin campos") end

        local name_cfg = RESOLVED_NAME_CONFIG[tname]
        local header = {}
        for i, fname in ipairs(fields) do
            header[i] = fname
        end
        if name_cfg then
            table.insert(header, "resolved_name")
        end

        local out_path = SEED_DIR .. "\\" .. tname .. ".csv"
        local f, ferr = io.open(out_path, "w")
        if not f then error("no se pudo abrir " .. out_path .. ": " .. tostring(ferr)) end

        f:write(table.concat(header, ",") .. "\n")

        local count = 0
        local r = safe_first_record(t)
        while r > 0 do
            count = count + 1
            local row_vals = {}
            local id_val = nil
            for i, fname in ipairs(fields) do
                local ok_v, val = pcall(function() return t:GetRecordFieldValue(r, fname) end)
                row_vals[i] = ok_v and csv_escape(val) or ""
                if name_cfg and fname == name_cfg.id_field and ok_v then
                    id_val = tonumber(val)
                end
            end
            if name_cfg then
                local resolved = ""
                if id_val then
                    local ok_rn, rname = pcall(name_cfg.resolver, id_val)
                    if ok_rn and rname ~= nil then
                        resolved = rname
                    end
                end
                table.insert(row_vals, csv_escape(resolved))
            end
            f:write(table.concat(row_vals, ",") .. "\n")
            r = t:GetNextValidRecord()
        end
        f:close()
        return count
    end)

    if ok_t then
        summary[tname] = err_or_count
        write_file(PROGRESS_FILE, "END " .. tname .. " " .. tostring(err_or_count) .. "\n", "a")
        log(string.format("Seed %s.csv exportado (%d filas)", tname, err_or_count))
    else
        errors[tname] = tostring(err_or_count)
        write_file(PROGRESS_FILE, "END " .. tname .. " err\n", "a")
        log(string.format("Error exportando %s: %s", tname, tostring(err_or_count)))
    end
end

write_file(PROGRESS_FILE, "DONE\n", "a")

local report_path = BRIDGE_DIR .. "\\probes\\seed_export_report.json"
write_json(report_path, { summary = summary, errors = errors })

local lines = {}
for _, tname in ipairs(SEED_TABLES) do
    if summary[tname] ~= nil then
        table.insert(lines, tname .. ": " .. tostring(summary[tname]))
    else
        table.insert(lines, tname .. ": ERROR (" .. tostring(errors[tname]) .. ")")
    end
end

pcall(MessageBox, "Touchline FC", "Exportación seed finalizada en:\n" .. SEED_DIR .. "\n\n" .. table.concat(lines, "\n"))
