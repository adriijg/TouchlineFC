--- Touchline FC - Restore (multi-BD): Restaura valores originales desde bridge\inject_backup.json en todas las BDs enlazadas

local USERPROFILE = (os and os.getenv and os.getenv("USERPROFILE")) or "C:\\Users\\Public"
local BRIDGE_DIR = USERPROFILE .. "\\Documents\\TouchlineFC\\bridge"
local PROBES_DIR = BRIDGE_DIR .. "\\probes"
local BACKUP_FILE = BRIDGE_DIR .. "\\inject_backup.json"
local RESTORED_FILE = BRIDGE_DIR .. "\\inject_backup.restored.json"
local REPORT_FILE = BRIDGE_DIR .. "\\restore_report.json"
local REPORT_PROBES_FILE = PROBES_DIR .. "\\restore_report.json"

local ok_json, json = pcall(require, 'imports/external/json')
local ok_tbl_mod, TABLE = pcall(require, 'imports/t3db/table')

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

local function get_all_table_instances(names_set)
    local instances = {}
    local db_count = 0
    if ok_tbl_mod and TABLE and LE and LE.db then
        local ok_walk = pcall(function()
            LE.db:LoadMeta()
            local db = LE.db:GetDBFromService()
            while db and db > 0x10000 do
                db_count = db_count + 1
                local db_tbl = LE.db:GetTableFromDB(db)
                while db_tbl and db_tbl > 0x10000 do
                    local tname = LE.db:GetT3DBTableName(db_tbl)
                    if tname and names_set[tname] then
                        local tbl = TABLE:new()
                        tbl:Load(db_tbl, LE.db.meta)
                        table.insert(instances, {
                            db_index = db_count,
                            name = tname,
                            tbl = tbl,
                        })
                    end
                    db_tbl = LE.db:GetNextTable(db_tbl)
                end
                db = LE.db:GetNextDB(db)
            end
        end)
        if ok_walk and #instances > 0 then
            return instances, db_count
        end
    end

    for tname, _ in pairs(names_set) do
        local ok_g, tbl = pcall(function() return LE.db:GetTable(tname) end)
        if ok_g and tbl then
            table.insert(instances, {
                db_index = 1,
                name = tname,
                tbl = tbl,
            })
        end
    end
    return instances, 1
end

local raw_backup = read_file(BACKUP_FILE)
if not raw_backup or raw_backup == "" or raw_backup == "{}" then
    pcall(MessageBox, "Touchline FC", "No hay backup activo para restaurar en:\n" .. BACKUP_FILE)
    return
end

local ok_dec, backup = pcall(json.decode, raw_backup)
if not ok_dec or type(backup) ~= "table" then
    pcall(MessageBox, "Touchline FC", "Backup inválido en:\n" .. BACKUP_FILE)
    return
end

local target_pids = {}
for pid_str, _ in pairs(backup.players or {}) do
    local pid = tonumber(pid_str)
    if pid then target_pids[pid] = true end
end
for _, entry in pairs(backup.teamplayerlinks or {}) do
    if entry.playerid then target_pids[tonumber(entry.playerid)] = true end
end

local TARGET_TABLES = {
    players = true,
    temp_players = true,
    teamplayerlinks = true,
    temp_teamplayerlinks = true,
}

local instances, db_count = get_all_table_instances(TARGET_TABLES)
local player_instances = {}
local tpl_instances = {}

for _, inst in ipairs(instances) do
    local tbl = inst.tbl
    if inst.name == "players" or inst.name == "temp_players" then
        local recs = {}
        local r = safe_first_record(tbl)
        while r > 0 do
            local ok_p, pid = pcall(function() return tonumber(tbl:GetRecordFieldValue(r, "playerid")) end)
            if ok_p and pid and target_pids[pid] then
                recs[pid] = r
            end
            r = tbl:GetNextValidRecord()
        end
        table.insert(player_instances, {
            db_index = inst.db_index,
            name = inst.name,
            tbl = tbl,
            records = recs,
        })
    else
        local recs = {}
        local r = safe_first_record(tbl)
        while r > 0 do
            local ok_p, pid = pcall(function() return tonumber(tbl:GetRecordFieldValue(r, "playerid")) end)
            local ok_t, tid = pcall(function() return tonumber(tbl:GetRecordFieldValue(r, "teamid")) end)
            if ok_p and ok_t and pid and tid and target_pids[pid] then
                recs[pid .. ":" .. tid] = r
            end
            r = tbl:GetNextValidRecord()
        end
        table.insert(tpl_instances, {
            db_index = inst.db_index,
            name = inst.name,
            tbl = tbl,
            records = recs,
        })
    end
end

local report = {
    db_count = db_count,
    restored = {},
    not_found = {},
    verify_failed = {},
    backup_cleared_method = nil,
}

for pid_str, fields in pairs(backup.players or {}) do
    local pid = tonumber(pid_str)
    local found_any = false
    for _, pinst in ipairs(player_instances) do
        local rec = pid and pinst.records[pid] or nil
        if rec then
            found_any = true
            local tbl = pinst.tbl
            for field, orig_val in pairs(fields) do
                local ok_set, err_set = pcall(function() tbl:SetRecordFieldValue(rec, field, orig_val) end)
                local ok_read, cur_val = pcall(function() return tbl:GetRecordFieldValue(rec, field) end)
                if ok_set and ok_read and tostring(cur_val) == tostring(orig_val) then
                    table.insert(report.restored, {
                        db_index = pinst.db_index,
                        table = pinst.name,
                        ea_player_id = pid,
                        field = field,
                        value = cur_val,
                    })
                else
                    table.insert(report.verify_failed, {
                        db_index = pinst.db_index,
                        table = pinst.name,
                        ea_player_id = pid,
                        field = field,
                        expected = orig_val,
                        actual = ok_read and cur_val or nil,
                        error = not ok_set and tostring(err_set) or nil,
                    })
                end
            end
        end
    end
    if not found_any then
        table.insert(report.not_found, { table = "players", ea_player_id = pid })
    end
end

for tpl_key, entry in pairs(backup.teamplayerlinks or {}) do
    local found_any = false
    for _, tinst in ipairs(tpl_instances) do
        local rec = tinst.records[tpl_key]
        if rec then
            found_any = true
            local tbl = tinst.tbl
            local orig_j = entry.jerseynumber
            local ok_set, err_set = pcall(function() tbl:SetRecordFieldValue(rec, "jerseynumber", orig_j) end)
            local ok_read, cur_j = pcall(function() return tbl:GetRecordFieldValue(rec, "jerseynumber") end)
            if ok_set and ok_read and tostring(cur_j) == tostring(orig_j) then
                table.insert(report.restored, {
                    db_index = tinst.db_index,
                    table = tinst.name,
                    key = tpl_key,
                    field = "jerseynumber",
                    value = cur_j,
                })
            else
                table.insert(report.verify_failed, {
                    db_index = tinst.db_index,
                    table = tinst.name,
                    key = tpl_key,
                    field = "jerseynumber",
                    expected = orig_j,
                    actual = ok_read and cur_j or nil,
                    error = not ok_set and tostring(err_set) or nil,
                })
            end
        end
    end
    if not found_any then
        table.insert(report.not_found, { table = "teamplayerlinks", key = tpl_key })
    end
end

if os and type(os.rename) == "function" then
    local ok_ren = pcall(function()
        if read_file(RESTORED_FILE) and type(os.remove) == "function" then
            pcall(os.remove, RESTORED_FILE)
        end
        assert(os.rename(BACKUP_FILE, RESTORED_FILE))
    end)
    if ok_ren then
        report.backup_cleared_method = "renamed_to_restored"
    end
end

if not report.backup_cleared_method then
    write_file(RESTORED_FILE, raw_backup)
    write_file(BACKUP_FILE, "{}")
    report.backup_cleared_method = "overwritten_empty"
end

write_json(REPORT_FILE, report)
write_json(REPORT_PROBES_FILE, report)

log(string.format("Restore: dbs=%d, restored=%d, not_found=%d, verify_failed=%d (%s)",
    db_count, #report.restored, #report.not_found, #report.verify_failed, tostring(report.backup_cleared_method)))

pcall(MessageBox, "Touchline FC", string.format(
    "Restauración completada (BDs=%d).\nRestaurados: %d | Fallos: %d\nReporte:\n%s",
    db_count, #report.restored, #report.verify_failed, REPORT_PROBES_FILE
))
