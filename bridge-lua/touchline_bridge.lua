--- Touchline FC - Bridge principal de Modo Carrera (v0.2)
--- Autocontenido, sin bucles bloqueantes, usando safe_first_record(t) en toda lectura de LE.db.

local USERPROFILE = (os and os.getenv and os.getenv("USERPROFILE")) or "C:\\Users\\Public"
local BRIDGE_DIR = USERPROFILE .. "\\Documents\\TouchlineFC\\bridge"
local STATE_FILE = BRIDGE_DIR .. "\\career_state.json"
local MATCH_RESULT_FILE = BRIDGE_DIR .. "\\match_result.json"
local COMMAND_FILE = BRIDGE_DIR .. "\\command.json"
local COMMAND_ACK_FILE = BRIDGE_DIR .. "\\command_ack.json"

local ok_json, json = pcall(require, 'imports/external/json')
pcall(require, 'imports/other/helpers')
pcall(require, 'imports/career_mode/helpers')

local function log(msg)
    local text = "[Touchline Bridge] " .. tostring(msg)
    if LOGGER and LOGGER.LogInfo then
        pcall(function() LOGGER:LogInfo(text) end)
    end
end

local function safe_first_record(t)
    if not t then return 0 end
    if type(t.first_record) ~= "number" or t.first_record <= 0x10000 then return 0 end
    if type(t.record_size) ~= "number" or t.record_size <= 0 then return 0 end
    if type(t.written_records) ~= "number" or t.written_records <= 0 then return 0 end
    return t:GetFirstRecord()
end

local function read_file(path)
    local ok, f = pcall(io.open, path, "r")
    if not ok or not f then return nil end
    local content = f:read("*a")
    pcall(function() f:close() end)
    return content
end

local function write_file(path, s, mode)
    local ok, f = pcall(io.open, path, mode or "w")
    if not ok or not f then return false, tostring(f) end
    local ok_w, err = pcall(function() f:write(s) end)
    pcall(function() f:close() end)
    return ok_w, err
end

local function write_json_atomic(path, tbl)
    if not ok_json or not json then return false, "json module missing" end
    local ok_e, encoded = pcall(json.encode, tbl)
    if not ok_e then return false, tostring(encoded) end
    local tmp = path .. ".tmp"
    local ok_w, err = write_file(tmp, encoded, "w")
    if not ok_w then return false, err end
    if os and type(os.rename) == "function" then
        if type(os.remove) == "function" then pcall(os.remove, path) end
        local ok_r = pcall(os.rename, tmp, path)
        if ok_r then return true end
    end
    return write_file(path, encoded, "w")
end

local function safe_time()
    if os and type(os.time) == "function" then
        local ok, v = pcall(os.time)
        if ok then return v end
    end
    return 0
end

local function collect_user_squad(user_team_id)
    local squad = {}
    if not user_team_id or user_team_id <= 0 then return squad end

    local team_pids = {}
    if GetPlayerIDSForTeam then
        local ok_ids, res = pcall(GetPlayerIDSForTeam, user_team_id)
        if ok_ids and type(res) == "table" then
            team_pids = res
        end
    end

    local jerseys = {}
    local tpl_tbl = LE and LE.db and LE.db:GetTable("teamplayerlinks")
    if tpl_tbl then
        local r = safe_first_record(tpl_tbl)
        while r > 0 do
            local ok_t, tid = pcall(function() return tonumber(tpl_tbl:GetRecordFieldValue(r, "teamid")) end)
            local ok_p, pid = pcall(function() return tonumber(tpl_tbl:GetRecordFieldValue(r, "playerid")) end)
            if ok_t and ok_p and tid == user_team_id and pid then
                team_pids[pid] = true
                local ok_j, j = pcall(function() return tonumber(tpl_tbl:GetRecordFieldValue(r, "jerseynumber")) end)
                if ok_j and j then jerseys[pid] = j end
            end
            r = tpl_tbl:GetNextValidRecord()
        end
    end

    local players_tbl = LE and LE.db and LE.db:GetTable("players")
    if players_tbl then
        local r = safe_first_record(players_tbl)
        while r > 0 do
            local ok_p, pid = pcall(function() return tonumber(players_tbl:GetRecordFieldValue(r, "playerid")) end)
            if ok_p and pid and team_pids[pid] then
                local pname = nil
                if GetPlayerName then
                    local ok_n, n = pcall(GetPlayerName, pid)
                    if ok_n then pname = n end
                end
                local ok_o, ovr = pcall(function() return tonumber(players_tbl:GetRecordFieldValue(r, "overallrating")) end)
                local ok_pot, pot = pcall(function() return tonumber(players_tbl:GetRecordFieldValue(r, "potential")) end)
                local ok_pos, pos = pcall(function() return tonumber(players_tbl:GetRecordFieldValue(r, "preferredposition1")) end)
                table.insert(squad, {
                    playerid = pid,
                    name = pname,
                    ovr = ok_o and ovr or nil,
                    pot = ok_pot and pot or nil,
                    position_id = ok_pos and pos or nil,
                    jersey = jerseys[pid],
                })
            end
            r = players_tbl:GetNextValidRecord()
        end
    end

    table.sort(squad, function(a, b) return (a.ovr or 0) > (b.ovr or 0) end)
    return squad
end

local function export_career_state(trigger_event)
    local in_cm = false
    if IsInCM then
        local ok_cm, v = pcall(IsInCM)
        if ok_cm then in_cm = (v == true) end
    end

    if not in_cm then
        write_json_atomic(STATE_FILE, {
            schema_version = 1,
            in_cm = false,
            trigger_event = trigger_event or "manual",
            updated_at = safe_time(),
            squad = {},
        })
        return true
    end

    local user_team_id = nil
    if GetUserTeamID then
        local ok_t, tid = pcall(GetUserTeamID)
        if ok_t then user_team_id = tonumber(tid) end
    end

    local user_team_name = nil
    if user_team_id and GetTeamName then
        local ok_tn, tn = pcall(GetTeamName, user_team_id)
        if ok_tn then user_team_name = tn end
    end

    local transfer_budget = nil
    if GetUserTransferBudget then
        local ok_b, b = pcall(GetUserTransferBudget)
        if ok_b then transfer_budget = tonumber(b) end
    end

    local cdate = nil
    if GetCurrentDate then
        local ok_d, d = pcall(GetCurrentDate)
        if ok_d and type(d) == "table" then
            cdate = { day = d.day, month = d.month, year = d.year }
        end
    end

    local squad = collect_user_squad(user_team_id)

    local ok_w, err_w = write_json_atomic(STATE_FILE, {
        schema_version = 1,
        in_cm = true,
        user_team_id = user_team_id,
        user_team_name = user_team_name,
        transfer_budget = transfer_budget,
        career_date = cdate,
        trigger_event = trigger_event or "manual",
        updated_at = safe_time(),
        squad = squad,
    })

    if ok_w then
        log(string.format("Estado exportado (%s): %s (%d jugadores)", tostring(trigger_event), tostring(user_team_name), #squad))
    else
        log("Error exportando career_state.json: " .. tostring(err_w))
    end
    return ok_w
end

local function export_match_result(trigger_event)
    local in_cm = false
    if IsInCM then
        local ok_cm, v = pcall(IsInCM)
        if ok_cm then in_cm = (v == true) end
    end
    if not in_cm then return false end

    local user_team_id = nil
    if GetUserTeamID then
        local ok_t, tid = pcall(GetUserTeamID)
        if ok_t then user_team_id = tonumber(tid) end
    end

    local player_stats = {}
    if GetPlayersStats then
        local ok_s, all_stats = pcall(GetPlayersStats)
        if ok_s and type(all_stats) == "table" then
            for _, st in ipairs(all_stats) do
                if not user_team_id or tonumber(st.teamid) == user_team_id then
                    table.insert(player_stats, st)
                end
            end
        end
    end

    local ok_w = write_json_atomic(MATCH_RESULT_FILE, {
        schema_version = 1,
        source = "cm",
        trigger_event = trigger_event or "USER_MATCH_COMPLETED",
        user_team_id = user_team_id,
        updated_at = safe_time(),
        player_stats = player_stats,
    })
    if ok_w then
        log(string.format("Match result exportado (%d stats)", #player_stats))
    end
    return ok_w
end

local function process_pending_command()
    local raw = read_file(COMMAND_FILE)
    if not raw or raw == "" or raw == "{}" then return false end
    if not ok_json or not json then return false end

    local ok_dec, cmd = pcall(json.decode, raw)
    if not ok_dec or type(cmd) ~= "table" or not cmd.action then
        write_file(COMMAND_FILE, "", "w")
        return false
    end

    local ok_exec = false
    local msg = "Acción desconocida: " .. tostring(cmd.action)

    if cmd.action == "sync_state" then
        ok_exec = export_career_state("ui_command")
        msg = ok_exec and "Estado sincronizado con Touchline FC" or "Error al sincronizar"
    elseif cmd.action == "set_budget" then
        local amount = cmd.payload and tonumber(cmd.payload.amount)
        if amount and SetUserTransferBudget and IsInCM and IsInCM() then
            local ok_b, err_b = pcall(SetUserTransferBudget, math.floor(amount))
            ok_exec = ok_b
            msg = ok_b and ("Presupuesto actualizado a " .. tostring(math.floor(amount))) or tostring(err_b)
            if ok_b then export_career_state("set_budget") end
        else
            msg = "Requiere estar en Modo Carrera y cantidad válida"
        end
    elseif cmd.action == "set_fitness" then
        local pid = cmd.payload and tonumber(cmd.payload.ea_player_id)
        local val = cmd.payload and tonumber(cmd.payload.fitness)
        if pid and val and SetPlayerFitness and IsInCM and IsInCM() then
            local clamped = math.max(5, math.min(95, math.floor(val)))
            local ok_f, err_f = pcall(SetPlayerFitness, pid, clamped)
            ok_exec = ok_f
            msg = ok_f and "Fitness actualizado" or tostring(err_f)
        else
            msg = "Requiere estar en Modo Carrera y jugador/fitness válidos"
        end
    end

    -- Limpiar command.json y escribir acuse de recibo
    if os and type(os.remove) == "function" then
        pcall(os.remove, COMMAND_FILE)
    else
        write_file(COMMAND_FILE, "", "w")
    end

    write_json_atomic(COMMAND_ACK_FILE, {
        id = tostring(cmd.id or ""),
        action = tostring(cmd.action),
        ok = ok_exec,
        message = msg,
        executed_at = safe_time(),
    })

    return true
end

-- Punto de entrada según modo de invocación (desde autorun o manual en Lua Engine)
local mode = TOUCHLINE_BRIDGE_MODE or "manual"
local ev_name = TOUCHLINE_TRIGGER_EVENT or "manual"

if mode == "command_check" then
    process_pending_command()
elseif mode == "match_completed" then
    export_match_result(ev_name)
    export_career_state(ev_name)
else
    process_pending_command()
    export_career_state(ev_name)
end

if mode == "manual" and not TOUCHLINE_SILENT then
    pcall(MessageBox, "Touchline FC", "Sincronización completada.\nArchivo:\n" .. STATE_FILE)
end
