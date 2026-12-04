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

    local contracts = {}
    local cpc_tbl = LE and LE.db and LE.db:GetTable("career_playercontract")
    if cpc_tbl then
        local cf = cpc_tbl.fields or {}
        local f_wage = cf.wage and "wage" or nil
        local f_rc = (cf.release_clause and "release_clause")
            or (cf.releaseclause and "releaseclause")
            or (cf.buyoutclause and "buyoutclause")
            or nil
        local f_role = (cf.squadrole and "squadrole")
            or (cf.player_role and "player_role")
            or (cf.role and "role")
            or (cf.teamrole and "teamrole")
            or nil
        local r = safe_first_record(cpc_tbl)
        while r > 0 do
            local ok_p, pid = pcall(function() return tonumber(cpc_tbl:GetRecordFieldValue(r, "playerid")) end)
            if ok_p and pid and team_pids[pid] then
                local wage_val, rc_val, role_val = nil, nil, nil
                if f_wage then
                    local ok_w, v = pcall(function() return tonumber(cpc_tbl:GetRecordFieldValue(r, f_wage)) end)
                    if ok_w then wage_val = v end
                end
                if f_rc then
                    local ok_rc, v = pcall(function() return tonumber(cpc_tbl:GetRecordFieldValue(r, f_rc)) end)
                    if ok_rc then rc_val = v end
                end
                if f_role then
                    local ok_role, v = pcall(function() return tonumber(cpc_tbl:GetRecordFieldValue(r, f_role)) end)
                    if ok_role then role_val = v end
                end
                contracts[pid] = {
                    wage = wage_val,
                    release_clause = rc_val,
                    squad_role = role_val,
                }
            end
            r = cpc_tbl:GetNextValidRecord()
        end
    end

    local morales = {}
    local morale_tbl = LE and LE.db and LE.db:GetTable("career_playermorale")
    if morale_tbl then
        local mf = morale_tbl.fields or {}
        local f_morale = mf.morale and "morale" or (mf.overallmorale and "overallmorale") or nil
        local f_contract = mf.contract and "contract" or (mf.contractmorale and "contractmorale") or nil
        local f_playtime = mf.playtime and "playtime" or (mf.playtimemorale and "playtimemorale") or nil
        local f_teamperf = mf.teamperf and "teamperf" or (mf.teamperformancemorale and "teamperformancemorale") or nil
        local f_playerperf = mf.playerperf and "playerperf" or (mf.playerperformancemorale and "playerperformancemorale") or nil
        local r = safe_first_record(morale_tbl)
        while r > 0 do
            local ok_p, pid = pcall(function() return tonumber(morale_tbl:GetRecordFieldValue(r, "playerid")) end)
            if ok_p and pid and team_pids[pid] then
                local function rd(fname)
                    if not fname then return nil end
                    local ok_v, val = pcall(function() return tonumber(morale_tbl:GetRecordFieldValue(r, fname)) end)
                    return ok_v and val or nil
                end
                morales[pid] = {
                    morale = rd(f_morale),
                    contract = rd(f_contract),
                    playtime = rd(f_playtime),
                    team_perf = rd(f_teamperf),
                    player_perf = rd(f_playerperf),
                }
            end
            r = morale_tbl:GetNextValidRecord()
        end
    end

    local comp_names = {}
    local function add_comp_name(cid, name)
        if cid and cid > 0 and type(name) == "string" and name ~= "" and not name:match("^C%d+$") then
            comp_names[cid] = name
        end
    end

    local ltl_tbl = LE and LE.db and LE.db:GetTable("leaguestournamentlinks")
    if ltl_tbl and GetCompetitionNameByID then
        local lf = ltl_tbl.fields or {}
        local f_tid = lf.tournamentid and "tournamentid" or (lf.compobjid and "compobjid") or nil
        local f_lid = lf.leagueid and "leagueid" or nil
        if f_tid and f_lid then
            local r = safe_first_record(ltl_tbl)
            while r > 0 do
                local ok_t, tid = pcall(function() return tonumber(ltl_tbl:GetRecordFieldValue(r, f_tid)) end)
                local ok_l, lid = pcall(function() return tonumber(ltl_tbl:GetRecordFieldValue(r, f_lid)) end)
                if ok_t and ok_l and tid and lid and lid > 0 then
                    local ok_cn, cn = pcall(GetCompetitionNameByID, lid)
                    if ok_cn then add_comp_name(tid, cn) end
                end
                r = ltl_tbl:GetNextValidRecord()
            end
        end
    end

    for _, tbl_name in ipairs({ "compobj", "career_compdata", "tournaments" }) do
        local ctbl = LE and LE.db and LE.db:GetTable(tbl_name)
        if ctbl then
            local cf = ctbl.fields or {}
            local f_id = (cf.objid and "objid") or (cf.compobjid and "compobjid") or (cf.tournamentid and "tournamentid") or (cf.id and "id") or nil
            local f_lid = (cf.leagueid and "leagueid") or (cf.parentobjid and "parentobjid") or nil
            local f_name = (cf.name and "name") or (cf.shortname and "shortname") or (cf.compname and "compname") or nil
            if f_id then
                local r = safe_first_record(ctbl)
                while r > 0 do
                    local ok_id, cid = pcall(function() return tonumber(ctbl:GetRecordFieldValue(r, f_id)) end)
                    if ok_id and cid and not comp_names[cid] then
                        if f_lid and GetCompetitionNameByID then
                            local ok_l, lid = pcall(function() return tonumber(ctbl:GetRecordFieldValue(r, f_lid)) end)
                            if ok_l and lid and lid > 0 then
                                if comp_names[lid] then
                                    comp_names[cid] = comp_names[lid]
                                else
                                    local ok_cn, cn = pcall(GetCompetitionNameByID, lid)
                                    if ok_cn then add_comp_name(cid, cn) end
                                end
                            end
                        end
                        if not comp_names[cid] and f_name then
                            local ok_sn, sn = pcall(function() return tostring(ctbl:GetRecordFieldValue(r, f_name)) end)
                            if ok_sn and sn ~= "" and sn ~= "nil" then
                                add_comp_name(cid, sn)
                            end
                        end
                    end
                    r = ctbl:GetNextValidRecord()
                end
            end
        end
    end

    local logged_unknown_comps = {}

    local stats_by_pid = {}
    local comp_stats_by_pid = {}
    if GetPlayersStats then
        local ok_s, all_stats = pcall(GetPlayersStats)
        if ok_s and type(all_stats) == "table" then
            for _, st in ipairs(all_stats) do
                local pid = tonumber(st.playerid)
                if pid and team_pids[pid] then
                    local apps = tonumber(st.app) or 0
                    local goals = tonumber(st.goals) or 0
                    local assists = tonumber(st.assists) or 0
                    local yellow = tonumber(st.yellow) or 0
                    local red = tonumber(st.red) or 0
                    local cs = tonumber(st.cleansheets or st.clean_sheets) or 0
                    local mins = tonumber(st.minutes or st.min or st.minutes_played)
                    local xg_val = tonumber(st.xg)
                    local avg_raw = tonumber(st.avg) or 0
                    local avg_rating = nil
                    if apps > 0 and avg_raw > 0 then
                        avg_rating = math.floor((avg_raw / apps) * 100 + 0.5) / 100
                    end

                    local comp_id = tonumber(
                        st.compobjid or st.tournamentid or st.competitionid or st.compid or st.leagueid
                    )
                    local comp_name = nil
                    if comp_id and comp_id > 0 then
                        if GetCompetitionNameByObjID then
                            local ok_cn, cn = pcall(GetCompetitionNameByObjID, comp_id)
                            if ok_cn and type(cn) == "string" and cn ~= "" and not cn:match("^C%d+$") then
                                comp_name = cn
                            end
                        end
                        if not comp_name then
                            comp_name = comp_names[comp_id]
                        end
                        if not comp_name and GetCompetitionNameByID then
                            local ok_cn, cn = pcall(GetCompetitionNameByID, comp_id)
                            if ok_cn and type(cn) == "string" and cn ~= "" and not cn:match("^C%d+$") then
                                comp_name = cn
                            end
                        end
                    end
                    if not comp_name then
                        comp_name = (comp_id and comp_id > 0) and ("Competición #" .. tostring(comp_id)) or "Competición"
                        if comp_id and comp_id > 0 and not logged_unknown_comps[comp_id] then
                            logged_unknown_comps[comp_id] = true
                        end
                    end

                    comp_stats_by_pid[pid] = comp_stats_by_pid[pid] or {}
                    table.insert(comp_stats_by_pid[pid], {
                        comp_id = comp_id,
                        comp_name = comp_name,
                        apps = apps,
                        minutes_played = mins,
                        goals = goals,
                        assists = assists,
                        avg_rating = avg_rating,
                        yellow_cards = yellow,
                        red_cards = red,
                        clean_sheets = cs,
                        xg = xg_val,
                    })

                    local agg = stats_by_pid[pid]
                    if not agg then
                        agg = {
                            apps = 0,
                            goals = 0,
                            assists = 0,
                            avg_sum = 0,
                            avg_apps = 0,
                            yellow_cards = 0,
                            red_cards = 0,
                            clean_sheets = 0,
                            minutes_played = 0,
                            has_minutes = false,
                            xg = 0,
                            has_xg = false,
                        }
                        stats_by_pid[pid] = agg
                    end
                    agg.apps = agg.apps + apps
                    agg.goals = agg.goals + goals
                    agg.assists = agg.assists + assists
                    agg.yellow_cards = agg.yellow_cards + yellow
                    agg.red_cards = agg.red_cards + red
                    agg.clean_sheets = agg.clean_sheets + cs
                    if apps > 0 and avg_raw > 0 then
                        agg.avg_sum = agg.avg_sum + avg_raw
                        agg.avg_apps = agg.avg_apps + apps
                    end
                    if mins then
                        agg.minutes_played = agg.minutes_played + mins
                        agg.has_minutes = true
                    end
                    if xg_val then
                        agg.xg = agg.xg + xg_val
                        agg.has_xg = true
                    end
                end
            end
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
                local ok_con, con = pcall(function() return tonumber(players_tbl:GetRecordFieldValue(r, "contractvaliduntil")) end)
                local ok_nat, nat = pcall(function() return tonumber(players_tbl:GetRecordFieldValue(r, "nationality")) end)
                local tl, ll = false, false
                if IsPlayerTransferListed then
                    local ok_tl, v_tl = pcall(IsPlayerTransferListed, pid, user_team_id)
                    if ok_tl then tl = (v_tl == true) end
                end
                if IsPlayerLoanListed then
                    local ok_ll, v_ll = pcall(IsPlayerLoanListed, pid, user_team_id)
                    if ok_ll then ll = (v_ll == true) end
                end
                local st = stats_by_pid[pid]
                local agg_rating = nil
                if st and st.avg_apps and st.avg_apps > 0 then
                    agg_rating = math.floor((st.avg_sum / st.avg_apps) * 100 + 0.5) / 100
                end
                table.insert(squad, {
                    playerid = pid,
                    name = pname,
                    ovr = ok_o and ovr or nil,
                    pot = ok_pot and pot or nil,
                    position_id = ok_pos and pos or nil,
                    jersey = jerseys[pid],
                    contract_until = ok_con and con or nil,
                    wage = contracts[pid] and contracts[pid].wage or nil,
                    release_clause = contracts[pid] and contracts[pid].release_clause or nil,
                    squad_role = contracts[pid] and contracts[pid].squad_role or nil,
                    nationality_id = ok_nat and nat or nil,
                    transfer_listed = tl,
                    loan_listed = ll,
                    apps = st and st.apps or 0,
                    goals = st and st.goals or 0,
                    assists = st and st.assists or 0,
                    avg_rating = agg_rating,
                    yellow_cards = st and st.yellow_cards or 0,
                    red_cards = st and st.red_cards or 0,
                    clean_sheets = st and st.clean_sheets or 0,
                    minutes_played = (st and st.has_minutes) and st.minutes_played or nil,
                    xg = (st and st.has_xg) and st.xg or nil,
                    comp_stats = comp_stats_by_pid[pid] or {},
                    morale = morales[pid] or nil,
                })
            end
            r = players_tbl:GetNextValidRecord()
        end
    end

    if next(logged_unknown_comps) ~= nil and GetDBTablesNames then
        local ok_tn, tnames = pcall(GetDBTablesNames)
        local comp_tables = {}
        if ok_tn and type(tnames) == "table" then
            for _, tn in ipairs(tnames) do
                local low = tostring(tn):lower()
                if low:find("comp") or low:find("tourn") or low:find("leag") or low:find("cup") then
                    local tbl = LE.db:GetTable(tn)
                    local fields_list = {}
                    if tbl and tbl.fields then
                        for fk, _ in pairs(tbl.fields) do table.insert(fields_list, fk) end
                    end
                    comp_tables[tn] = fields_list
                end
            end
        end
        write_json_atomic(BRIDGE_DIR .. "\\comp_debug.json", {
            unknown_ids = logged_unknown_comps,
            tables = comp_tables,
        })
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
    elseif cmd.action == "transfer_list" then
        local pid = cmd.payload and tonumber(cmd.payload.ea_player_id)
        local listed = cmd.payload and cmd.payload.listed
        local tid = (GetUserTeamID and pcall(GetUserTeamID)) and GetUserTeamID() or 0
        if pid and IsInCM and IsInCM() then
            local fn = listed and AddPlayerToTransferList or RemovePlayerFromTransferList
            if fn then
                local ok_fn, err_fn = pcall(fn, pid, tid)
                ok_exec = ok_fn
                msg = ok_fn and (listed and "Añadido a transferibles" or "Quitado de transferibles") or tostring(err_fn)
                if ok_fn then export_career_state("transfer_list") end
            end
        else
            msg = "Requiere estar en Modo Carrera"
        end
    elseif cmd.action == "loan_list" then
        local pid = cmd.payload and tonumber(cmd.payload.ea_player_id)
        local listed = cmd.payload and cmd.payload.listed
        local tid = (GetUserTeamID and pcall(GetUserTeamID)) and GetUserTeamID() or 0
        if pid and IsInCM and IsInCM() then
            local fn = listed and AddPlayerToLoanList or RemovePlayerFromLoanList
            if fn then
                local ok_fn, err_fn = pcall(fn, pid, tid)
                ok_exec = ok_fn
                msg = ok_fn and (listed and "Añadido a cedibles" or "Quitado de cedibles") or tostring(err_fn)
                if ok_fn then export_career_state("loan_list") end
            end
        else
            msg = "Requiere estar en Modo Carrera"
        end
    elseif cmd.action == "release_player" then
        local pid = cmd.payload and tonumber(cmd.payload.ea_player_id)
        if pid and ReleasePlayerFromTeam and IsInCM and IsInCM() then
            local ok_rel, err_rel = pcall(ReleasePlayerFromTeam, pid)
            ok_exec = ok_rel
            msg = ok_rel and "Jugador liberado a agentes libres" or tostring(err_rel)
            if ok_rel then export_career_state("release_player") end
        else
            msg = "Requiere estar en Modo Carrera"
        end
    elseif cmd.action == "renew_contract" then
        local pid = cmd.payload and tonumber(cmd.payload.ea_player_id)
        local new_year = cmd.payload and tonumber(cmd.payload.contract_until)
        local new_wage = cmd.payload and tonumber(cmd.payload.wage)
        local new_rc = cmd.payload and tonumber(cmd.payload.release_clause)
        if pid and new_year and LE and LE.db then
            local players_tbl = LE.db:GetTable("players")
            if players_tbl then
                local r = safe_first_record(players_tbl)
                while r > 0 do
                    local ok_p, cur_pid = pcall(function() return tonumber(players_tbl:GetRecordFieldValue(r, "playerid")) end)
                    if ok_p and cur_pid == pid then
                        local ok_set = pcall(function() players_tbl:SetRecordFieldValue(r, "contractvaliduntil", math.floor(new_year)) end)
                        ok_exec = ok_set
                        msg = ok_set and ("Contrato renovado hasta " .. tostring(math.floor(new_year))) or "Error al renovar"
                        break
                    end
                    r = players_tbl:GetNextValidRecord()
                end
            end
            if ok_exec and (new_wage or new_rc) then
                local cpc_tbl = LE.db:GetTable("career_playercontract")
                if cpc_tbl then
                    local cf = cpc_tbl.fields or {}
                    local f_rc = (cf.release_clause and "release_clause")
                        or (cf.releaseclause and "releaseclause")
                        or (cf.buyoutclause and "buyoutclause")
                        or nil
                    local r = safe_first_record(cpc_tbl)
                    while r > 0 do
                        local ok_p, cur_pid = pcall(function() return tonumber(cpc_tbl:GetRecordFieldValue(r, "playerid")) end)
                        if ok_p and cur_pid == pid then
                            if new_wage and new_wage > 0 and cf.wage then
                                pcall(function() cpc_tbl:SetRecordFieldValue(r, "wage", math.floor(new_wage)) end)
                            end
                            if new_rc and new_rc >= 0 and f_rc then
                                pcall(function() cpc_tbl:SetRecordFieldValue(r, f_rc, math.floor(new_rc)) end)
                            end
                            break
                        end
                        r = cpc_tbl:GetNextValidRecord()
                    end
                end
            end
            if ok_exec then export_career_state("renew_contract") end
        else
            msg = "Datos de renovación inválidos"
        end
    elseif cmd.action == "move_to_b_team" then
        local pid = cmd.payload and tonumber(cmd.payload.ea_player_id)
        local b_tid = (cmd.payload and tonumber(cmd.payload.to_team_id)) or 112264
        local from_tid = (cmd.payload and tonumber(cmd.payload.from_team_id)) or 0
        local wage = (cmd.payload and tonumber(cmd.payload.wage)) or 1500
        if pid and TransferPlayer and IsInCM and IsInCM() then
            local ok_mv, err_mv = pcall(TransferPlayer, pid, b_tid, 0, math.floor(wage), 24, from_tid, -1)
            ok_exec = ok_mv
            msg = ok_mv and ("Jugador movido al equipo filial (#" .. tostring(b_tid) .. ")") or tostring(err_mv)
            if ok_mv then export_career_state("move_to_b_team") end
        else
            msg = "Requiere estar en Modo Carrera para bajar al filial"
        end
    elseif cmd.action == "set_jersey_number" then
        local updates = cmd.payload and cmd.payload.updates
        local tid = (GetUserTeamID and pcall(GetUserTeamID)) and GetUserTeamID() or 0
        if type(updates) == "table" and LE and LE.db then
            local by_pid = {}
            for _, u in ipairs(updates) do
                local pid = tonumber(u.ea_player_id)
                local num = tonumber(u.jersey)
                if pid and num then
                    by_pid[pid] = math.floor(num)
                end
            end
            local tpl_tbl = LE.db:GetTable("teamplayerlinks")
            local changed = 0
            if tpl_tbl then
                local r = safe_first_record(tpl_tbl)
                while r > 0 do
                    local ok_t, row_tid = pcall(function() return tonumber(tpl_tbl:GetRecordFieldValue(r, "teamid")) end)
                    local ok_p, row_pid = pcall(function() return tonumber(tpl_tbl:GetRecordFieldValue(r, "playerid")) end)
                    if ok_t and ok_p and row_pid and by_pid[row_pid] and (tid == 0 or row_tid == tid) then
                        local ok_set = pcall(function() tpl_tbl:SetRecordFieldValue(r, "jerseynumber", by_pid[row_pid]) end)
                        if ok_set then changed = changed + 1 end
                    end
                    r = tpl_tbl:GetNextValidRecord()
                end
            end
            ok_exec = changed > 0
            msg = ok_exec and ("Dorsales actualizados: " .. tostring(changed)) or "No se encontraron enlaces en teamplayerlinks"
            if ok_exec then export_career_state("set_jersey_number") end
        else
            msg = "Lista de dorsales inválida"
        end
    elseif cmd.action == "transfer_player" then
        local pid = cmd.payload and tonumber(cmd.payload.ea_player_id)
        local to_tid = cmd.payload and tonumber(cmd.payload.to_team_id)
        local fee = (cmd.payload and tonumber(cmd.payload.fee)) or 0
        local signing_bonus = (cmd.payload and tonumber(cmd.payload.signing_bonus)) or 0
        local wage = (cmd.payload and tonumber(cmd.payload.wage)) or 10000
        local years = (cmd.payload and tonumber(cmd.payload.contract_years)) or 3
        local from_tid = (cmd.payload and tonumber(cmd.payload.from_team_id)) or 0
        local release_clause = (cmd.payload and tonumber(cmd.payload.release_clause)) or -1
        if release_clause <= 0 then release_clause = -1 end

        if pid and to_tid and TransferPlayer and IsInCM and IsInCM() then
            local total_cost = math.max(0, math.floor(fee + signing_bonus))
            local cur_budget = nil
            if GetUserTransferBudget then
                local ok_gb, gb = pcall(GetUserTransferBudget)
                if ok_gb then cur_budget = tonumber(gb) end
            end

            if cur_budget and cur_budget < total_cost then
                ok_exec = false
                msg = "Presupuesto insuficiente en EA FC 25"
            else
                local ok_tr, err_tr = pcall(TransferPlayer, pid, to_tid, math.floor(fee), math.floor(wage), math.floor(years * 12), from_tid, math.floor(release_clause))
                ok_exec = ok_tr
                if ok_tr and cur_budget and SetUserTransferBudget then
                    local new_budget = math.max(0, cur_budget - total_cost)
                    pcall(SetUserTransferBudget, new_budget)
                end
                msg = ok_tr and ("Traspaso completado (-" .. tostring(total_cost) .. " € de presupuesto)") or tostring(err_tr)
                if ok_tr then export_career_state("transfer_player") end
            end
        else
            msg = "Requiere estar en Modo Carrera y destino válido"
        end
    elseif cmd.action == "loan_player" then
        local pid = cmd.payload and tonumber(cmd.payload.ea_player_id)
        local to_tid = cmd.payload and tonumber(cmd.payload.to_team_id)
        local months = (cmd.payload and tonumber(cmd.payload.loan_months)) or 12
        local from_tid = (cmd.payload and tonumber(cmd.payload.from_team_id)) or 0
        if pid and to_tid and LoanPlayer and IsInCM and IsInCM() then
            local ok_ln, err_ln = pcall(LoanPlayer, pid, to_tid, math.floor(months), -1, from_tid)
            ok_exec = ok_ln
            msg = ok_ln and "Cesión ejecutada en EA FC 25" or tostring(err_ln)
            if ok_ln then export_career_state("loan_player") end
        else
            msg = "Requiere estar en Modo Carrera y destino válido"
        end
    elseif cmd.action == "capture_faces" then
        local list = cmd.payload and cmd.payload.players
        if type(list) == "table" and PlayerCaptureStart and IsInCM and IsInCM() then
            if os and os.execute then pcall(os.execute, 'mkdir "TouchlineFC\\renders" 2>NUL') end
            pcall(PlayerCaptureSetOutputDirectory, "TouchlineFC\\renders")
            pcall(PlayerCaptureSetSize, 256, 256)
            pcall(PlayerCaptureSetType, 0)
            pcall(PlayerCaptureSetCamera, 1)
            local added = 0
            for _, item in ipairs(list) do
                local pid = tonumber(item.ea_player_id)
                local tid = tonumber(item.ea_team_id) or 0
                local is_gk = (item.is_gk == true)
                if pid then
                    pcall(PlayerCaptureAddPlayer, pid, tid, is_gk)
                    added = added + 1
                end
            end
            if added > 0 then
                local ok_cap, err_cap = pcall(PlayerCaptureStart)
                ok_exec = ok_cap
                msg = ok_cap and ("Captura 3D iniciada para " .. tostring(added) .. " jugador(es)") or tostring(err_cap)
            else
                msg = "No hay jugadores válidos para capturar"
            end
        else
            msg = "Requiere estar en Modo Carrera y PlayerCapture disponible"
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
