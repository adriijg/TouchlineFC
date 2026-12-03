--- Touchline FC - Test Inject (multi-BD): Lee bridge\match_setup.json, guarda backup incremental e inyecta en todas las BDs enlazadas.

local USERPROFILE = (os and os.getenv and os.getenv("USERPROFILE")) or "C:\\Users\\Public"
local BRIDGE_DIR = USERPROFILE .. "\\Documents\\TouchlineFC\\bridge"
local PROBES_DIR = BRIDGE_DIR .. "\\probes"
local SETUP_FILE = BRIDGE_DIR .. "\\match_setup.json"
local BACKUP_FILE = BRIDGE_DIR .. "\\inject_backup.json"
local REPORT_FILE = BRIDGE_DIR .. "\\inject_report.json"
local REPORT_PROBES_FILE = PROBES_DIR .. "\\inject_report.json"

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

local function clamp(val, min_v, max_v)
    if val < min_v then return min_v end
    if val > max_v then return max_v end
    return val
end

local function clamp_field(field, val)
    if field == "modifier" then
        return clamp(math.floor(val), -10, 10)
    end
    return clamp(math.floor(val), 1, 99)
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

local raw_setup = read_file(SETUP_FILE)
if not raw_setup or raw_setup == "" then
    pcall(MessageBox, "Touchline FC", "No se encontró o está vacío:\n" .. SETUP_FILE)
    return
end

local ok_dec, setup = pcall(json.decode, raw_setup)
if not ok_dec or type(setup) ~= "table" then
    pcall(MessageBox, "Touchline FC", "Error decodificando JSON:\n" .. SETUP_FILE)
    return
end

local in_cm = false
if IsInCM then
    local ok_cm, v = pcall(IsInCM)
    if ok_cm then in_cm = (v == true) end
end

local targets = {}
local target_pids = {}
local function collect_side(side_key)
    local side = setup[side_key]
    if type(side) ~= "table" or type(side.lineup) ~= "table" then return end
    local team_id = tonumber(side.ea_team_id)
    for _, item in ipairs(side.lineup) do
        local pid = tonumber(item.ea_player_id)
        if pid then
            table.insert(targets, {
                side = side_key,
                ea_team_id = team_id,
                ea_player_id = pid,
                jersey = item.jersey and tonumber(item.jersey) or nil,
                fitness = item.fitness and tonumber(item.fitness) or nil,
                attribute_set = type(item.attribute_set) == "table" and item.attribute_set or nil,
                attribute_mods = type(item.attribute_mods) == "table" and item.attribute_mods or nil,
            })
            target_pids[pid] = true
        end
    end
end

collect_side("home")
collect_side("away")

-- Cargar backup existente si es válido para actualización incremental sin perder originales
local backup = nil
local backup_is_new = false
local raw_backup = read_file(BACKUP_FILE)
if raw_backup and raw_backup ~= "" and raw_backup ~= "{}" then
    local ok_bdec, bdec = pcall(json.decode, raw_backup)
    if ok_bdec and type(bdec) == "table" then
        backup = bdec
    end
end
if not backup then
    backup = {
        match_id = setup.match_id,
        players = {},
        teamplayerlinks = {},
    }
    backup_is_new = true
end
backup.match_id = backup.match_id or setup.match_id
backup.players = backup.players or {}
backup.teamplayerlinks = backup.teamplayerlinks or {}
local backup_dirty = backup_is_new

local TARGET_TABLES = {
    players = true,
    temp_players = true,
    teamplayerlinks = true,
    temp_teamplayerlinks = true,
}

local instances, db_count = get_all_table_instances(TARGET_TABLES)

local player_instances = {}
local tpl_instances = {}
local instance_summaries = {}

for _, inst in ipairs(instances) do
    local tbl = inst.tbl
    local matched_count = 0
    if inst.name == "players" or inst.name == "temp_players" then
        local recs = {}
        local r = safe_first_record(tbl)
        while r > 0 do
            local ok_p, pid = pcall(function() return tonumber(tbl:GetRecordFieldValue(r, "playerid")) end)
            if ok_p and pid and target_pids[pid] then
                recs[pid] = r
                matched_count = matched_count + 1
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
                matched_count = matched_count + 1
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

    table.insert(instance_summaries, {
        db_index = inst.db_index,
        name = inst.name,
        written_records = type(tbl.written_records) == "number" and tbl.written_records or 0,
        matched_players = matched_count,
    })
end

local report = {
    match_id = setup.match_id,
    in_cm = in_cm,
    backup_created = false,
    backup_updated = false,
    db_instances = {
        db_count = db_count,
        instances = instance_summaries,
    },
    applied = {},
    not_found = {},
    verify_failed = {},
}

for _, tgt in ipairs(targets) do
    local pid = tgt.ea_player_id
    local pid_key = tostring(pid)
    local found_any_player = false

    for _, pinst in ipairs(player_instances) do
        local rec = pinst.records[pid]
        if rec then
            found_any_player = true
            local tbl = pinst.tbl

            if not backup.players[pid_key] then
                backup.players[pid_key] = {}
                backup_dirty = true
            end

            local desired = {}
            if tgt.attribute_set then
                for field, val in pairs(tgt.attribute_set) do
                    local n = tonumber(val)
                    if n then desired[field] = clamp_field(field, n) end
                end
            end
            if tgt.attribute_mods then
                for field, delta in pairs(tgt.attribute_mods) do
                    local d = tonumber(delta)
                    if d then
                        local base = desired[field]
                        if base == nil then
                            local ok_cur, cur = pcall(function() return tonumber(tbl:GetRecordFieldValue(rec, field)) end)
                            if ok_cur and cur then base = cur end
                        end
                        if base ~= nil then
                            desired[field] = clamp_field(field, base + d)
                        end
                    end
                end
            end

            for field, target_val in pairs(desired) do
                local ok_old, old_val = pcall(function() return tbl:GetRecordFieldValue(rec, field) end)
                if ok_old then
                    if backup.players[pid_key][field] == nil then
                        backup.players[pid_key][field] = old_val
                        backup_dirty = true
                    end
                    local ok_set, err_set = pcall(function() tbl:SetRecordFieldValue(rec, field, target_val) end)
                    local ok_read, new_val = pcall(function() return tonumber(tbl:GetRecordFieldValue(rec, field)) end)
                    if ok_set and ok_read and new_val == target_val then
                        table.insert(report.applied, {
                            db_index = pinst.db_index,
                            table = pinst.name,
                            ea_player_id = pid,
                            field = field,
                            before = old_val,
                            after = new_val,
                        })
                    else
                        table.insert(report.verify_failed, {
                            db_index = pinst.db_index,
                            table = pinst.name,
                            ea_player_id = pid,
                            field = field,
                            expected = target_val,
                            actual = ok_read and new_val or nil,
                            error = not ok_set and tostring(err_set) or nil,
                        })
                    end
                else
                    table.insert(report.verify_failed, {
                        db_index = pinst.db_index,
                        table = pinst.name,
                        ea_player_id = pid,
                        field = field,
                        error = "campo ilegible: " .. tostring(old_val),
                    })
                end
            end
        end
    end

    if not found_any_player then
        table.insert(report.not_found, { table = "players", ea_player_id = pid })
    end

    if tgt.jersey and tgt.ea_team_id then
        local tpl_key = pid .. ":" .. tgt.ea_team_id
        local found_any_tpl = false
        for _, tinst in ipairs(tpl_instances) do
            local tpl_rec = tinst.records[tpl_key]
            if tpl_rec then
                found_any_tpl = true
                local tbl = tinst.tbl
                local ok_old, old_j = pcall(function() return tbl:GetRecordFieldValue(tpl_rec, "jerseynumber") end)
                if ok_old then
                    if not backup.teamplayerlinks[tpl_key] then
                        backup.teamplayerlinks[tpl_key] = {
                            playerid = pid,
                            teamid = tgt.ea_team_id,
                            jerseynumber = old_j,
                        }
                        backup_dirty = true
                    end
                    local target_j = clamp(math.floor(tgt.jersey), 1, 99)
                    local ok_set, err_set = pcall(function() tbl:SetRecordFieldValue(tpl_rec, "jerseynumber", target_j) end)
                    local ok_read, new_j = pcall(function() return tonumber(tbl:GetRecordFieldValue(tpl_rec, "jerseynumber")) end)
                    if ok_set and ok_read and new_j == target_j then
                        table.insert(report.applied, {
                            db_index = tinst.db_index,
                            table = tinst.name,
                            ea_player_id = pid,
                            ea_team_id = tgt.ea_team_id,
                            field = "jerseynumber",
                            before = old_j,
                            after = new_j,
                        })
                    else
                        table.insert(report.verify_failed, {
                            db_index = tinst.db_index,
                            table = tinst.name,
                            ea_player_id = pid,
                            ea_team_id = tgt.ea_team_id,
                            field = "jerseynumber",
                            expected = target_j,
                            actual = ok_read and new_j or nil,
                            error = not ok_set and tostring(err_set) or nil,
                        })
                    end
                end
            end
        end
        if not found_any_tpl then
            table.insert(report.not_found, { table = "teamplayerlinks", ea_player_id = pid, ea_team_id = tgt.ea_team_id })
        end
    end

    if in_cm and tgt.fitness and SetPlayerFitness then
        local fit_val = clamp(math.floor(tgt.fitness), 5, 95)
        local ok_f, err_f = pcall(SetPlayerFitness, pid, fit_val)
        if ok_f then
            table.insert(report.applied, {
                table = "cm_api",
                ea_player_id = pid,
                field = "fitness",
                after = fit_val,
            })
        else
            table.insert(report.verify_failed, {
                table = "cm_api",
                ea_player_id = pid,
                field = "fitness",
                error = tostring(err_f),
            })
        end
    end
end

if backup_dirty then
    local ok_b = write_json(BACKUP_FILE, backup)
    report.backup_created = backup_is_new and ok_b
    report.backup_updated = ok_b
end

write_json(REPORT_FILE, report)
write_json(REPORT_PROBES_FILE, report)

log(string.format("Test Inject: dbs=%d, applied=%d, not_found=%d, verify_failed=%d",
    db_count, #report.applied, #report.not_found, #report.verify_failed))

pcall(MessageBox, "Touchline FC", string.format(
    "Inyección completada (BDs=%d).\nAplicados: %d | No encontrados: %d | Fallos: %d\nReporte:\n%s",
    db_count, #report.applied, #report.not_found, #report.verify_failed, REPORT_PROBES_FILE
))
