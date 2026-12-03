--- Touchline FC - Probe 02 (v3 whitelist cerrada + safe_first_record): Snapshot rápido y seguro de LE.db
--- Evita GetDBTablesNames() y protege contra tablas sin buffer asignado (first_record == 0 / written_records <= 0).

local USERPROFILE = (os and os.getenv and os.getenv("USERPROFILE")) or "C:\\Users\\Public"
local BRIDGE_DIR = USERPROFILE .. "\\Documents\\TouchlineFC\\bridge"
local PROBES_DIR = BRIDGE_DIR .. "\\probes"
local MAX_DETAIL_ROWS = 1500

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

local function safe_first_record(t)
    if not t then return 0 end
    if type(t.first_record) ~= "number" or t.first_record <= 0x10000 then return 0 end
    if type(t.record_size) ~= "number" or t.record_size <= 0 then return 0 end
    if type(t.written_records) ~= "number" or t.written_records <= 0 then return 0 end
    return t:GetFirstRecord()
end

local DETAIL_TABLES = {
    fixtures = true,
    career_calendar = true,
    career_competitionprogress = true,
    career_playerlastmatchhistory = true,
    career_playermatchratinghistory = true,
    career_teamofweek = true,
    career_managerhistory = true,
    career_users = true,
    playersuspensions = true,
    playerformdiff = true,
    teamformdiff = true,
    cm_teamsheets = true,
    editedplayernames = true,
    transfers = true,
}

local COUNT_ONLY_TABLES = {
    players = true,
    teams = true,
    teamplayerlinks = true,
    leagueteamlinks = true,
    leagues = true,
    default_teamsheets = true,
}

local TARGET_TABLES = {}
for tname, _ in pairs(DETAIL_TABLES) do table.insert(TARGET_TABLES, tname) end
for tname, _ in pairs(COUNT_ONLY_TABLES) do table.insert(TARGET_TABLES, tname) end
table.sort(TARGET_TABLES)

local function next_snapshot_path(prefix)
    local n = 1
    while n <= 999 do
        local candidate = string.format("%s\\snapshot_%s_%d.json", PROBES_DIR, prefix, n)
        local exists = read_file(candidate)
        if not exists then
            return candidate, n
        end
        n = n + 1
    end
    return string.format("%s\\snapshot_%s_overflow.json", PROBES_DIR, prefix), 999
end

local t0 = nil
if os and type(os.clock) == "function" then
    local ok_c, cv = pcall(os.clock)
    if ok_c then t0 = cv end
end

local in_cm = false
if IsInCM then
    local ok_cm, v = pcall(IsInCM)
    if ok_cm then in_cm = (v == true) end
end

local tables_out = {}
for _, tname in ipairs(TARGET_TABLES) do
    local is_detail = (DETAIL_TABLES[tname] == true)
    local ok_tbl, tbl_data_or_err = pcall(function()
        local t = LE.db:GetTable(tname)
        if not t then
            return {
                row_count = 0,
                written_records = 0,
                unallocated = true,
                rows = is_detail and {} or nil,
            }
        end

        local fields = nil
        if is_detail then
            fields = {}
            if type(t.fields) == "table" then
                for fname, _ in pairs(t.fields) do
                    table.insert(fields, tostring(fname))
                end
            end
            table.sort(fields)
        end

        local r = safe_first_record(t)
        if r == 0 then
            local entry = {
                row_count = 0,
                written_records = type(t.written_records) == "number" and t.written_records or 0,
                unallocated = (type(t.first_record) ~= "number" or t.first_record <= 0x10000),
            }
            if is_detail then
                entry.fields = fields
                entry.rows = {}
            end
            return entry
        end

        local rows_buffer = is_detail and {} or nil
        local truncated = false
        local row_count = 0

        while r > 0 do
            row_count = row_count + 1
            if is_detail then
                if row_count <= MAX_DETAIL_ROWS then
                    local row_obj = {}
                    for _, fname in ipairs(fields) do
                        local ok_val, val = pcall(function() return t:GetRecordFieldValue(r, fname) end)
                        if ok_val then
                            row_obj[fname] = val
                        end
                    end
                    table.insert(rows_buffer, row_obj)
                else
                    truncated = true
                end
            end
            r = t:GetNextValidRecord()
        end

        local entry = {
            row_count = row_count,
        }
        if is_detail then
            entry.fields = fields
            entry.rows = rows_buffer
            if truncated then
                entry.truncated = true
            end
        end
        return entry
    end)

    if ok_tbl then
        tables_out[tname] = tbl_data_or_err
    else
        tables_out[tname] = { error = tostring(tbl_data_or_err) }
    end
end

local elapsed = nil
if t0 and os and type(os.clock) == "function" then
    local ok_c, cv = pcall(os.clock)
    if ok_c then elapsed = cv - t0 end
end

local prefix = in_cm and "cm" or "ko"
local out_path, snap_num = next_snapshot_path(prefix)

local snapshot = {
    in_cm = in_cm,
    mode_prefix = prefix,
    snapshot_index = snap_num,
    elapsed = elapsed,
    tables = tables_out,
}

local ok_w, err_w = write_json(out_path, snapshot)
if ok_w then
    log(string.format("Snapshot v3 %s guardado (%d tablas, elapsed=%s)", out_path, #TARGET_TABLES, tostring(elapsed)))
    local elapsed_str = elapsed and string.format("%.2f s", elapsed) or "n/d"
    pcall(MessageBox, "Touchline FC", string.format(
        "Snapshot #%d (%s) guardado.\nTablas: %d | Tiempo: %s\nArchivo:\n%s",
        snap_num, prefix, #TARGET_TABLES, elapsed_str, out_path
    ))
else
    log("Error guardando snapshot: " .. tostring(err_w))
    pcall(MessageBox, "Touchline FC", "Error al guardar snapshot:\n" .. tostring(err_w))
end
