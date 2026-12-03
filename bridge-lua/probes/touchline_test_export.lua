--- Touchline FC - Test Export: Extrae estadísticas/actas disponibles tras un partido

local USERPROFILE = (os and os.getenv and os.getenv("USERPROFILE")) or "C:\\Users\\Public"
local BRIDGE_DIR = USERPROFILE .. "\\Documents\\TouchlineFC\\bridge"
local PROBES_DIR = BRIDGE_DIR .. "\\probes"
local SETUP_FILE = BRIDGE_DIR .. "\\match_setup.json"
local RESULT_FILE = BRIDGE_DIR .. "\\match_result.json"
local RESULT_PROBES_FILE = PROBES_DIR .. "\\match_result.json"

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

local function dump_table_rows(table_name, filter_fn, limit)
    local ok, res = pcall(function()
        local t = LE.db:GetTable(table_name)
        if not t then return nil, "missing_table" end
        local fields = {}
        if type(t.fields) == "table" then
            for fname, _ in pairs(t.fields) do
                table.insert(fields, tostring(fname))
            end
        end
        table.sort(fields)

        local rows = {}
        local total = 0
        local r = safe_first_record(t)
        while r > 0 do
            total = total + 1
            local row = {}
            for _, fname in ipairs(fields) do
                local ok_v, val = pcall(function() return t:GetRecordFieldValue(r, fname) end)
                if ok_v then row[fname] = val end
            end
            if not filter_fn or filter_fn(row) then
                table.insert(rows, row)
                if limit and #rows >= limit then
                    break
                end
            end
            r = t:GetNextValidRecord()
        end
        return { total_scanned = total, matched_count = #rows, rows = rows }, nil
    end)
    if ok then
        return res
    end
    return { error = tostring(res), matched_count = 0, rows = {} }
end

local setup = nil
local raw_setup = read_file(SETUP_FILE)
if raw_setup and raw_setup ~= "" then
    local ok_d, dec = pcall(json.decode, raw_setup)
    if ok_d and type(dec) == "table" then setup = dec end
end

local match_id = setup and setup.match_id or "unknown"
local home_tid = setup and setup.home and tonumber(setup.home.ea_team_id) or nil
local away_tid = setup and setup.away and tonumber(setup.away.ea_team_id) or nil

local team_set = {}
if home_tid then team_set[home_tid] = "home" end
if away_tid then team_set[away_tid] = "away" end

local player_set = {}
if setup then
    for _, side_key in ipairs({ "home", "away" }) do
        local side = setup[side_key]
        if type(side) == "table" and type(side.lineup) == "table" then
            for _, item in ipairs(side.lineup) do
                local pid = tonumber(item.ea_player_id)
                if pid then player_set[pid] = side_key end
            end
        end
    end
end

local in_cm = false
if IsInCM then
    local ok_cm, v = pcall(IsInCM)
    if ok_cm then in_cm = (v == true) end
end

local missing_fields = {}
local raw_data = {
    in_cm = in_cm,
    get_players_stats = {},
    career_playerlastmatchhistory = nil,
    career_playermatchratinghistory = nil,
    fixtures = nil,
}

local player_stats_out = {}

if in_cm and GetPlayersStats then
    local ok_s, all_stats = pcall(GetPlayersStats)
    if ok_s and type(all_stats) == "table" then
        for _, st in ipairs(all_stats) do
            local tid = tonumber(st.teamid)
            local pid = tonumber(st.playerid)
            if (tid and team_set[tid]) or (pid and player_set[pid]) or (next(team_set) == nil) then
                table.insert(raw_data.get_players_stats, st)
                local apps = tonumber(st.app) or 0
                local avg_raw = tonumber(st.avg) or 0
                table.insert(player_stats_out, {
                    ea_player_id = pid,
                    team = tid and team_set[tid] or tostring(tid),
                    minutes = nil,
                    goals = tonumber(st.goals) or 0,
                    assists = tonumber(st.assists) or 0,
                    rating = (apps > 0) and (avg_raw / apps) or nil,
                    yellow = tonumber(st.yellow) or 0,
                    red = tonumber(st.red) or 0,
                    injury = nil,
                })
            end
        end
    else
        table.insert(missing_fields, "get_players_stats_error")
    end
else
    table.insert(missing_fields, "get_players_stats_unavailable_outside_cm")
end

local function match_pid_or_all(row)
    local pid = tonumber(row.playerid)
    if next(player_set) == nil then return true end
    return pid ~= nil and player_set[pid] ~= nil
end

local function match_fixture_team(row)
    if next(team_set) == nil then return true end
    local h = tonumber(row.hometeamid)
    local a = tonumber(row.awayteamid)
    return (h and team_set[h] ~= nil) or (a and team_set[a] ~= nil)
end

raw_data.career_playerlastmatchhistory = dump_table_rows("career_playerlastmatchhistory", match_pid_or_all, 200)
if (raw_data.career_playerlastmatchhistory.matched_count or 0) == 0 then
    table.insert(missing_fields, "career_playerlastmatchhistory_empty")
end

raw_data.career_playermatchratinghistory = dump_table_rows("career_playermatchratinghistory", match_pid_or_all, 200)
if (raw_data.career_playermatchratinghistory.matched_count or 0) == 0 then
    table.insert(missing_fields, "career_playermatchratinghistory_empty")
end

raw_data.fixtures = dump_table_rows("fixtures", match_fixture_team, 200)
if (raw_data.fixtures.matched_count or 0) == 0 then
    table.insert(missing_fields, "fixtures_empty")
end

table.insert(missing_fields, "home_goals")
table.insert(missing_fields, "away_goals")
table.insert(missing_fields, "events")
table.insert(missing_fields, "minutes_played")

local result = {
    schema_version = 1,
    match_id = match_id,
    source = in_cm and "cm" or "kickoff",
    home_goals = nil,
    away_goals = nil,
    events = {},
    player_stats = player_stats_out,
    missing_fields = missing_fields,
    raw = raw_data,
}

local ok_w, err_w = write_json(RESULT_FILE, result)
write_json(RESULT_PROBES_FILE, result)
if ok_w then
    log("Test Export guardado en " .. RESULT_FILE)
    pcall(MessageBox, "Touchline FC", string.format(
        "Exportación completada (%s).\nStats: %d | Fixtures: %d\nArchivo:\n%s",
        result.source, #player_stats_out, raw_data.fixtures.matched_count or 0, RESULT_PROBES_FILE
    ))
else
    log("Error guardando match_result.json: " .. tostring(err_w))
    pcall(MessageBox, "Touchline FC", "Error al guardar match_result.json:\n" .. tostring(err_w))
end
