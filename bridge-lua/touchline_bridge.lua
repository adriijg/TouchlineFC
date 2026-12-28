--- Touchline FC - Bridge principal de Modo Carrera (v0.2)
--- Autocontenido, sin bucles bloqueantes, usando safe_first_record(t) en toda lectura de LE.db.

local USERPROFILE = (os and os.getenv and os.getenv("USERPROFILE")) or "C:\\Users\\Public"
local BRIDGE_DIR = USERPROFILE .. "\\Documents\\TouchlineFC\\bridge"
local STATE_FILE = BRIDGE_DIR .. "\\career_state.json"
local MATCH_RESULT_FILE = BRIDGE_DIR .. "\\match_result.json"
local COMMAND_FILE = BRIDGE_DIR .. "\\command.json"
local COMMAND_ACK_FILE = BRIDGE_DIR .. "\\command_ack.json"
local ACTIVE_INJURIES_FILE = BRIDGE_DIR .. "\\active_injuries.json"
local KIT_OVERRIDES_FILE = BRIDGE_DIR .. "\\kit_overrides.json"
local GAMEPLAY_MOD_FILE = BRIDGE_DIR .. "\\gameplay_mod_active.json"
local GAMEPLAY_CATALOG_FILE = BRIDGE_DIR .. "\\probes\\gameplay_attrib_catalog.json"

local ok_json, json = pcall(require, 'imports/external/json')
pcall(require, 'imports/other/helpers')
pcall(require, 'imports/career_mode/helpers')

local function log(msg)
    local text = "[Touchline Bridge] " .. tostring(msg)
    if LOGGER and LOGGER.LogInfo then
        pcall(function() LOGGER:LogInfo(text) end)
    end
end

local function is_known_national_tid(tid)
    local n = tonumber(tid)
    if not n or n <= 0 then return false end
    if (n >= 1300 and n <= 1499) or (n >= 113000 and n <= 113999) then
        return true
    end
    return n == 110081 or n == 111111 or n == 111462 or n == 111473
        or n == 111527 or n == 115682 or n == 116428 or n == 131124
end

local function clamp_num(v, lo, hi)
    local n = tonumber(v)
    if not n then return nil end
    if n < lo then return lo end
    if n > hi then return hi end
    return n
end

local function nonneg_int(v, default)
    local n = tonumber(v)
    if not n or n < 0 then return default or 0 end
    return math.floor(n)
end

-- DESACTIVADO en Lua por seguridad (evita Access Violation nativo en FC25.exe al entrar en Modo Carrera).
-- Las cláusulas de rescisión reales se leen de forma segura desde el save en Rust (fc25_save.rs).
local function rlc_manager_range()
    return nil
end

-- Criterio único de partido jugado (standings, MainHub y Europa):
-- fecha no futura (si se conoce la fecha actual) y marcador plausible 0-30.
-- Sin fecha actual conocida se acepta el marcador: es el comportamiento
-- histórico de MainHub/UCL y evita perder resultados al cargar la partida.
local function is_played_fixture(hg, ag, date_int, cur_date_int)
    if type(hg) ~= "number" or type(ag) ~= "number" then return false end
    if hg < 0 or ag < 0 or hg > 30 or ag > 30 then return false end
    if cur_date_int and cur_date_int > 0 and date_int and date_int > cur_date_int then
        return false
    end
    return true
end

local function safe_first_record(t)
    if not t then return 0 end
    if type(t.first_record) ~= "number" or t.first_record <= 0x10000 then return 0 end
    if type(t.record_size) ~= "number" or t.record_size <= 0 then return 0 end
    if type(t.written_records) ~= "number" or t.written_records <= 0 then return 0 end
    return t:GetFirstRecord()
end

local function collect_national_teams_map()
    local intl_leagues = { [78] = true, [2136] = true, [383] = true }
    local intl_teams = {}
    if not (LE and LE.db) then return intl_teams, intl_leagues end
    local lg_tbl = LE.db:GetTable("leagues")
    if lg_tbl and lg_tbl.fields and lg_tbl.fields.leagueid and lg_tbl.fields.isinternationalleague then
        local r = safe_first_record(lg_tbl)
        while r > 0 do
            local ok_l, lid = pcall(function() return tonumber(lg_tbl:GetRecordFieldValue(r, "leagueid")) end)
            local ok_i, iv = pcall(function() return tonumber(lg_tbl:GetRecordFieldValue(r, "isinternationalleague")) end)
            if ok_l and lid and lid > 0 and ok_i and iv == 1 then
                intl_leagues[lid] = true
            end
            r = lg_tbl:GetNextValidRecord()
        end
    end
    local ltl_tbl = LE.db:GetTable("leagueteamlinks")
    if ltl_tbl and ltl_tbl.fields and ltl_tbl.fields.leagueid and ltl_tbl.fields.teamid then
        local r = safe_first_record(ltl_tbl)
        while r > 0 do
            local ok_l, lid = pcall(function() return tonumber(ltl_tbl:GetRecordFieldValue(r, "leagueid")) end)
            local ok_t, tid = pcall(function() return tonumber(ltl_tbl:GetRecordFieldValue(r, "teamid")) end)
            if ok_l and ok_t and tid and tid > 0 and intl_leagues[lid] then
                intl_teams[tid] = true
            end
            r = ltl_tbl:GetNextValidRecord()
        end
    end
    return intl_teams, intl_leagues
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
        -- os.rename devuelve nil,error si falla (pcall no basta) y en Windows
        -- no sobrescribe: apartamos el destino a .bak y lo restauramos si
        -- el renombrado del tmp falla, para no dejar el destino borrado.
        local bak = path .. ".bak"
        local had_dest = false
        local ok_bak, bak_res = pcall(os.rename, path, bak)
        had_dest = ok_bak and bak_res ~= nil
        local ok_r, ren_res, ren_err = pcall(os.rename, tmp, path)
        if ok_r and ren_res ~= nil then
            if had_dest and type(os.remove) == "function" then pcall(os.remove, bak) end
            return true
        end
        if had_dest then pcall(os.rename, bak, path) end
        log("write_json_atomic: rename falló (" .. tostring(ren_err) .. "), escritura directa")
    end
    local ok_w2, err2 = write_file(path, encoded, "w")
    if ok_w2 and os and type(os.remove) == "function" then pcall(os.remove, tmp) end
    return ok_w2, err2
end

local function safe_time()
    if os and type(os.time) == "function" then
        local ok, v = pcall(os.time)
        if ok then return v end
    end
    return 0
end

local function get_current_cdate()
    if not GetCurrentDate then return nil end
    local ok_d, d = pcall(GetCurrentDate)
    if ok_d and type(d) == "table" then
        return {
            day = d.day,
            month = d.month,
            year = d.year,
            hour = tonumber(d.hour or d.hours),
            minute = tonumber(d.minute or d.minutes),
        }
    end
    return nil
end

local function resolve_comp_names_map()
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
    return comp_names
end

local function collect_user_squad(user_team_id, cdate)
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
        local f_role = (cf.playerrole and "playerrole")
            or (cf.squadrole and "squadrole")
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

    -- Cláusulas reales en vivo desde PlayerContractManager (solo lectura, jugadores de tu club)
    pcall(function()
        local s, e = rlc_manager_range()
        if not s then return end
        local a = s
        while a < e do
            local pid = MEMORY:ReadInt(a)
            if pid and team_pids[pid] then
                local v = MEMORY:ReadInt(a + 8)
                if v and v > 0 and v < 2000000000 then
                    contracts[pid] = contracts[pid] or {}
                    contracts[pid].release_clause = v
                end
            end
            a = a + 12
        end
    end)

    local morales = {}
    local morale_tbl = LE and LE.db and LE.db:GetTable("career_playermorale")
    if morale_tbl then
        local mf = morale_tbl.fields or {}
        local f_morale = mf.morale and "morale"
            or (mf.overallmorale and "overallmorale")
            or (mf.currentmorale and "currentmorale")
            or (mf.player_morale and "player_morale")
            or (mf.moralelevel and "moralelevel")
            or nil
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

    local comp_names = resolve_comp_names_map()


    local stats_by_pid = {}
    local comp_stats_by_pid = {}
    if GetPlayersStats then
        local ok_s, all_stats = pcall(GetPlayersStats)
        if ok_s and type(all_stats) == "table" then
            for _, st in ipairs(all_stats) do
                local pid = tonumber(st.playerid)
                local st_tid = tonumber(st.teamid)
                if pid and team_pids[pid] and (not user_team_id or not st_tid or st_tid == user_team_id) then
                    local apps = tonumber(st.app) or 0
                    local goals = tonumber(st.goals) or 0
                    local assists = tonumber(st.assists) or 0
                    local yellow = tonumber(st.yellow) or 0
                    local red = tonumber(st.red) or 0
                    local cs = tonumber(st.cleansheets or st.clean_sheets) or 0
                    local saves = tonumber(st.saves) or 0
                    local motm = tonumber(st.motm) or 0
                    local goals_conceded = tonumber(st.goals_conceded) or 0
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
                        avg_raw = avg_raw,
                        yellow_cards = yellow,
                        red_cards = red,
                        clean_sheets = cs,
                        saves = saves,
                        motm = motm,
                        goals_conceded = goals_conceded,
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

    -- Minutos reales por partido desde career_playermatchratinghistory y career_playerlastmatchhistory
    local match_hist_by_pid = {}
    local last_match_mins_by_pid = {}
    local season_start_int = nil
    local cutoff_14d_int = nil
    if cdate and cdate.year and cdate.month and cdate.day then
        local cy, cm, cd = tonumber(cdate.year), tonumber(cdate.month), tonumber(cdate.day)
        if cy and cm and cd then
            local s_year = (cm >= 7) and cy or (cy - 1)
            season_start_int = s_year * 10000 + 701
            local t_cur = os and os.time and os.time({ year = cy, month = cm, day = cd, hour = 12 }) or nil
            if t_cur then
                local dt14 = os.date("*t", t_cur - (14 * 86400))
                if dt14 then
                    cutoff_14d_int = dt14.year * 10000 + dt14.month * 100 + dt14.day
                end
            end
        end
    end

    if LE and LE.db then
        local pmrh_tbl = LE.db:GetTable("career_playermatchratinghistory")
        if pmrh_tbl and pmrh_tbl.fields and pmrh_tbl.fields.playerid and pmrh_tbl.fields.minsplayed then
            local has_date = pmrh_tbl.fields.date ~= nil
            local has_rating = pmrh_tbl.fields.rating ~= nil
            local has_pos = pmrh_tbl.fields.position ~= nil
            local get_m = pmrh_tbl.GetRecordFieldValue
            local r = safe_first_record(pmrh_tbl)
            while r > 0 do
                local ok_p, pid_raw = pcall(get_m, pmrh_tbl, r, "playerid")
                local pid = ok_p and tonumber(pid_raw) or nil
                if pid and team_pids[pid] then
                    local ok_mp, mp_raw = pcall(get_m, pmrh_tbl, r, "minsplayed")
                    local mp = ok_mp and tonumber(mp_raw) or 0
                    local d_int = 0
                    if has_date then
                        local ok_d, d_raw = pcall(get_m, pmrh_tbl, r, "date")
                        d_int = (ok_d and tonumber(d_raw)) or 0
                    end
                    local rat = nil
                    if has_rating then
                        local ok_r, r_raw = pcall(get_m, pmrh_tbl, r, "rating")
                        if ok_r then rat = tonumber(r_raw) end
                    end
                    local pos = nil
                    if has_pos then
                        local ok_pos, pos_raw = pcall(get_m, pmrh_tbl, r, "position")
                        if ok_pos then pos = tonumber(pos_raw) end
                    end
                    if mp and mp > 0 and (not season_start_int or d_int == 0 or d_int >= season_start_int) then
                        local entry = match_hist_by_pid[pid]
                        if not entry then
                            entry = { mins = 0, count = 0, recent_14d = 0, logs = {} }
                            match_hist_by_pid[pid] = entry
                        end
                        entry.mins = entry.mins + mp
                        entry.count = entry.count + 1
                        if cutoff_14d_int and d_int >= cutoff_14d_int then
                            entry.recent_14d = entry.recent_14d + mp
                        end
                        if d_int > 0 then
                            table.insert(entry.logs, {
                                date_int = d_int,
                                mins = mp,
                                rating = rat,
                                position = pos,
                            })
                        end
                    end
                end
                r = pmrh_tbl:GetNextValidRecord()
            end
        end

        local lm_tbl = LE.db:GetTable("career_playerlastmatchhistory")
        if lm_tbl and lm_tbl.fields and lm_tbl.fields.playerid and lm_tbl.fields.minsplayed then
            local get_l = lm_tbl.GetRecordFieldValue
            local r = safe_first_record(lm_tbl)
            while r > 0 do
                local ok_p, pid_raw = pcall(get_l, lm_tbl, r, "playerid")
                local pid = ok_p and tonumber(pid_raw) or nil
                if pid and team_pids[pid] then
                    local ok_mp, mp_raw = pcall(get_l, lm_tbl, r, "minsplayed")
                    local mp = ok_mp and tonumber(mp_raw) or 0
                    if mp and mp > 0 then
                        last_match_mins_by_pid[pid] = mp
                    end
                end
                r = lm_tbl:GetNextValidRecord()
            end
        end
    end

    -- Lesiones reales en Modo Carrera: teamplayerlinks.injury + career_playerlastgrowth (injurydate/injuryduration)
    local tpl_injury_by_pid = {}
    local lg_inj_by_pid = {}
    if LE and LE.db then
        local tpl_inj_tbl = LE.db:GetTable("teamplayerlinks")
        if tpl_inj_tbl and tpl_inj_tbl.fields and tpl_inj_tbl.fields.playerid and tpl_inj_tbl.fields.injury then
            local get_t = tpl_inj_tbl.GetRecordFieldValue
            local r = safe_first_record(tpl_inj_tbl)
            while r > 0 do
                local ok_p, pid_raw = pcall(get_t, tpl_inj_tbl, r, "playerid")
                local pid = ok_p and tonumber(pid_raw) or nil
                if pid and team_pids[pid] then
                    local ok_iv, iv_raw = pcall(get_t, tpl_inj_tbl, r, "injury")
                    local iv = ok_iv and tonumber(iv_raw) or 0
                    if iv and iv > 0 then
                        tpl_injury_by_pid[pid] = iv
                    end
                end
                r = tpl_inj_tbl:GetNextValidRecord()
            end
        end
        local ttpl_inj_tbl = LE.db:GetTable("temp_teamplayerlinks")
        if ttpl_inj_tbl and ttpl_inj_tbl.fields and ttpl_inj_tbl.fields.playerid and ttpl_inj_tbl.fields.injury then
            local get_t = ttpl_inj_tbl.GetRecordFieldValue
            local r = safe_first_record(ttpl_inj_tbl)
            while r > 0 do
                local ok_p, pid_raw = pcall(get_t, ttpl_inj_tbl, r, "playerid")
                local pid = ok_p and tonumber(pid_raw) or nil
                if pid and team_pids[pid] then
                    local ok_iv, iv_raw = pcall(get_t, ttpl_inj_tbl, r, "injury")
                    local iv = ok_iv and tonumber(iv_raw) or 0
                    if iv and iv > 0 and not tpl_injury_by_pid[pid] then
                        tpl_injury_by_pid[pid] = iv
                    end
                end
                r = ttpl_inj_tbl:GetNextValidRecord()
            end
        end

        local cplg_tbl = LE.db:GetTable("career_playerlastgrowth")
        if cplg_tbl and cplg_tbl.fields and cplg_tbl.fields.playerid and cplg_tbl.fields.injuryduration then
            local get_g = cplg_tbl.GetRecordFieldValue
            local has_idate = cplg_tbl.fields.injurydate ~= nil
            local r = safe_first_record(cplg_tbl)
            while r > 0 do
                local ok_p, pid_raw = pcall(get_g, cplg_tbl, r, "playerid")
                local pid = ok_p and tonumber(pid_raw) or nil
                if pid and team_pids[pid] then
                    local ok_dur, dur_raw = pcall(get_g, cplg_tbl, r, "injuryduration")
                    local dur = ok_dur and tonumber(dur_raw) or 0
                    local idate = 0
                    if has_idate then
                        local ok_d, d_raw = pcall(get_g, cplg_tbl, r, "injurydate")
                        idate = (ok_d and tonumber(d_raw)) or 0
                    end
                    if dur and dur > 0 then
                        lg_inj_by_pid[pid] = { date = idate, dur = dur }
                    end
                end
                r = cplg_tbl:GetNextValidRecord()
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
                local pf = players_tbl.fields or {}
                local game_inj = false
                local game_inj_type = nil
                local game_rec_days = nil
                if pf.isinjured then
                    local ok_i, iv = pcall(function() return tonumber(players_tbl:GetRecordFieldValue(r, "isinjured")) end)
                    if ok_i and iv and iv > 0 then game_inj = true end
                end
                if pf.injurytype then
                    local ok_it, itv = pcall(function() return tonumber(players_tbl:GetRecordFieldValue(r, "injurytype")) end)
                    if ok_it and itv and itv > 0 then game_inj_type = itv end
                end
                if pf.recoverytime then
                    local ok_rt, rtv = pcall(function() return tonumber(players_tbl:GetRecordFieldValue(r, "recoverytime")) end)
                    if ok_rt and rtv and rtv > 0 then
                        game_inj = true
                        if rtv >= 20000101 and cdate and cdate.year and cdate.month and cdate.day then
                            local ry = math.floor(rtv / 10000)
                            local rm = math.floor((rtv % 10000) / 100)
                            local rd = rtv % 100
                            local t_ret = os.time({ year = ry, month = rm, day = rd, hour = 12 })
                            local t_cur = os.time({ year = cdate.year, month = cdate.month, day = cdate.day, hour = 12 })
                            if t_ret and t_cur then
                                local diff = math.floor((t_ret - t_cur) / 86400 + 0.5)
                                if diff > 0 then game_rec_days = diff end
                            end
                        elseif rtv <= 400 then
                            game_rec_days = rtv
                        end
                    end
                end
                local tpl_inj = tpl_injury_by_pid[pid]
                if tpl_inj and tpl_inj > 0 then
                    game_inj = true
                    game_inj_type = game_inj_type or tpl_inj
                end
                local lg_inj = lg_inj_by_pid[pid]
                if lg_inj and lg_inj.dur and lg_inj.dur > 0 then
                    local rem = lg_inj.dur
                    local iy, im, id = nil, nil, nil
                    if lg_inj.date >= 20000101 then
                        iy = math.floor(lg_inj.date / 10000)
                        im = math.floor((lg_inj.date % 10000) / 100)
                        id = lg_inj.date % 100
                    elseif lg_inj.date >= 100000 and lg_inj.date <= 250000 then
                        -- Fecha EA (días desde 1582-10-15 -> JDN 2299161)
                        local jdn = math.floor(lg_inj.date) + 2299161
                        local a = jdn + 32044
                        local b = math.floor((4 * a + 3) / 146097)
                        local c = a - math.floor((146097 * b) / 4)
                        local d = math.floor((4 * c + 3) / 1461)
                        local e = c - math.floor((1461 * d) / 4)
                        local m = math.floor((5 * e + 2) / 153)
                        id = e - math.floor((153 * m + 2) / 5) + 1
                        im = m + 3 - 12 * math.floor(m / 10)
                        iy = 100 * b + d - 4800 + math.floor(m / 10)
                    end
                    if iy and im and id and cdate and cdate.year and cdate.month and cdate.day then
                        local t_inj = os.time({ year = iy, month = im, day = id, hour = 12 })
                        local t_cur = os.time({ year = cdate.year, month = cdate.month, day = cdate.day, hour = 12 })
                        if t_inj and t_cur then
                            local elapsed = math.floor((t_cur - t_inj) / 86400 + 0.5)
                            rem = lg_inj.dur - elapsed
                        end
                    end
                    if rem > 0 and (game_inj or iy ~= nil) then
                        game_inj = true
                        game_rec_days = game_rec_days or rem
                    elseif game_inj and not game_rec_days then
                        game_rec_days = lg_inj.dur
                    end
                end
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
                local mh = match_hist_by_pid[pid]
                local lmm = last_match_mins_by_pid[pid]
                local real_mins = (st and st.has_minutes) and st.minutes_played or nil
                local apps_n = (st and st.apps) or 0
                if not real_mins and apps_n > 0 then
                    if mh and mh.count > 0 and mh.mins > 0 then
                        if mh.count >= apps_n then
                            real_mins = mh.mins
                        else
                            local avg_m = mh.mins / mh.count
                            real_mins = mh.mins + math.floor(avg_m * (apps_n - mh.count) + 0.5)
                        end
                    elseif lmm and lmm > 0 then
                        real_mins = lmm * apps_n
                    end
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
                    apps = apps_n,
                    goals = st and st.goals or 0,
                    assists = st and st.assists or 0,
                    avg_rating = agg_rating,
                    yellow_cards = st and st.yellow_cards or 0,
                    red_cards = st and st.red_cards or 0,
                    clean_sheets = st and st.clean_sheets or 0,
                    minutes_played = real_mins,
                    recent_minutes_14d = (mh and mh.recent_14d) or lmm or 0,
                    match_minutes = (mh and mh.logs) or {},
                    xg = (st and st.has_xg) and st.xg or nil,
                    comp_stats = comp_stats_by_pid[pid] or {},
                    morale = morales[pid] or nil,
                    game_injured = game_inj,
                    game_injury_type = game_inj_type,
                    game_recovery_days = game_rec_days,
                })
            end
            r = players_tbl:GetNextValidRecord()
        end
    end

    table.sort(squad, function(a, b) return (a.ovr or 0) > (b.ovr or 0) end)
    return squad
end

local function collect_youth_academy(cdate)
    local out = {}
    if not (LE and LE.db) then return out end
    local y_tbl = LE.db:GetTable("career_youthplayers")
    if not (y_tbl and y_tbl.fields and y_tbl.fields.playerid) then return out end

    local youth_map = {}
    local yr = safe_first_record(y_tbl)
    while yr > 0 do
        local ok_p, pid_raw = pcall(y_tbl.GetRecordFieldValue, y_tbl, yr, "playerid")
        local pid = ok_p and tonumber(pid_raw) or nil
        if pid and pid > 0 then
            local function rd_num(fname)
                if not y_tbl.fields[fname] then return nil end
                local ok_v, v = pcall(y_tbl.GetRecordFieldValue, y_tbl, yr, fname)
                return ok_v and tonumber(v) or nil
            end
            youth_map[pid] = {
                playerid = pid,
                months_in_squad = rd_num("monthsinsquad") or 0,
                player_tier = rd_num("playertier"),
                player_type = rd_num("playertype"),
                potential_variance = rd_num("potentialvariance"),
                swing_low_potential = rd_num("swinglowpotential"),
                appearances = 0,
                goals = 0,
            }
        end
        yr = y_tbl:GetNextValidRecord()
    end

    if not next(youth_map) then return out end

    -- Historial juvenil (partidos y goles en academia)
    local yh_tbl = LE.db:GetTable("career_youthplayerhistory")
    if yh_tbl and yh_tbl.fields and yh_tbl.fields.playerid then
        local hr = safe_first_record(yh_tbl)
        while hr > 0 do
            local ok_p, pid_raw = pcall(yh_tbl.GetRecordFieldValue, yh_tbl, hr, "playerid")
            local pid = ok_p and tonumber(pid_raw) or nil
            if pid and youth_map[pid] then
                local ok_a, a_raw = pcall(yh_tbl.GetRecordFieldValue, yh_tbl, hr, "appearances")
                local ok_g, g_raw = pcall(yh_tbl.GetRecordFieldValue, yh_tbl, hr, "goals")
                if ok_a and tonumber(a_raw) then youth_map[pid].appearances = tonumber(a_raw) end
                if ok_g and tonumber(g_raw) then youth_map[pid].goals = tonumber(g_raw) end
            end
            hr = yh_tbl:GetNextValidRecord()
        end
    end

    -- Datos base desde tabla players + GetPlayerName
    local p_tbl = LE.db:GetTable("players")
    if p_tbl and p_tbl.fields and p_tbl.fields.playerid then
        local ref_year = (cdate and tonumber(cdate.year)) or 2025
        local pr = safe_first_record(p_tbl)
        while pr > 0 do
            local ok_p, pid_raw = pcall(p_tbl.GetRecordFieldValue, p_tbl, pr, "playerid")
            local pid = ok_p and tonumber(pid_raw) or nil
            if pid and youth_map[pid] then
                local item = youth_map[pid]
                local function rdp(fname)
                    if not p_tbl.fields[fname] then return nil end
                    local ok_v, v = pcall(p_tbl.GetRecordFieldValue, p_tbl, pr, fname)
                    return ok_v and tonumber(v) or nil
                end
                item.ovr = rdp("overallrating")
                item.pot = rdp("potential")
                item.position_id = rdp("preferredposition1")
                item.nationality_id = rdp("nationality")
                item.height = rdp("height")
                item.weight = rdp("weight")
                item.preferred_foot = rdp("preferredfoot")
                item.skill_moves = rdp("skillmoves")
                item.weak_foot = rdp("weakfootabilitytypecode")
                local bd = rdp("birthdate")
                if bd and bd > 0 then
                    -- EA days desde 1582-10-15 -> aproximación segura de año nacimiento
                    local birth_year = 1582 + math.floor((bd + 288) / 365.2425)
                    local est_age = ref_year - birth_year
                    if est_age >= 13 and est_age <= 22 then
                        item.age = est_age
                    end
                end
                local YOUTH_ATTR_KEYS = {
                    "acceleration","sprintspeed","agility","balance","reactions","stamina","strength","jumping",
                    "finishing","shotpower","longshots","volleys","penalties","positioning","headingaccuracy",
                    "shortpassing","longpassing","vision","crossing","curve","dribbling","ballcontrol","freekickaccuracy",
                    "interceptions","defensiveawareness","standingtackle","slidingtackle","aggression","composure",
                    "gkdiving","gkhandling","gkkicking","gkpositioning","gkreflexes",
                }
                local attrs = {}
                for _, ak in ipairs(YOUTH_ATTR_KEYS) do
                    local av = rdp(ak)
                    if av ~= nil then attrs[ak] = av end
                end
                item.attributes = attrs
            end
            pr = p_tbl:GetNextValidRecord()
        end
    end

    for pid, item in pairs(youth_map) do
        if GetPlayerName then
            local ok_n, pn = pcall(GetPlayerName, pid)
            if ok_n and type(pn) == "string" and pn ~= "" then
                item.name = pn
            end
        end
        table.insert(out, item)
    end
    table.sort(out, function(a, b)
        return (a.pot or 0) > (b.pot or 0) or ((a.pot or 0) == (b.pot or 0) and (a.ovr or 0) > (b.ovr or 0))
    end)
    return out
end

local function collect_youth_scouts()
    local out = {}
    if not (LE and LE.db) then return out end
    local s_tbl = LE.db:GetTable("career_scouts")
    if not (s_tbl and s_tbl.fields and s_tbl.fields.scoutid) then return out end
    local sr = safe_first_record(s_tbl)
    while sr > 0 do
        local function rds(fname)
            if not s_tbl.fields[fname] then return nil end
            local ok_v, v = pcall(s_tbl.GetRecordFieldValue, s_tbl, sr, fname)
            return ok_v and tonumber(v) or nil
        end
        local sid = rds("scoutid")
        if sid then
            table.insert(out, {
                scoutid = sid,
                experience = rds("experience") or 0,
                knowledge = rds("knowledge") or 0,
                nationality_id = rds("nationality"),
                region_id = rds("regionid"),
                state = rds("state") or 0,
            })
        end
        sr = s_tbl:GetNextValidRecord()
    end
    return out
end

local function collect_youth_missions()
    local out = {}
    if not (LE and LE.db) then return out end
    local m_tbl = LE.db:GetTable("career_scoutmission")
    if not (m_tbl and m_tbl.fields and m_tbl.fields.scoutid) then return out end
    local mr = safe_first_record(m_tbl)
    while mr > 0 do
        local function rdm(fname)
            if not m_tbl.fields[fname] then return nil end
            local ok_v, v = pcall(m_tbl.GetRecordFieldValue, m_tbl, mr, fname)
            return ok_v and tonumber(v) or nil
        end
        local sid = rdm("scoutid")
        if sid then
            table.insert(out, {
                scoutid = sid,
                nationality_id = rdm("nationality"),
                player_position = rdm("playerposition"),
                player_type = rdm("playertype"),
                duration_id = rdm("durationid"),
                mission_cost = rdm("missioncost"),
                returning_date = rdm("returningdate"),
                preferred_position1 = rdm("preferredposition1"),
            })
        end
        mr = m_tbl:GetNextValidRecord()
    end
    return out
end

local function collect_player_awards()
    local out = {}
    if not (LE and LE.db) then return out end
    local a_tbl = LE.db:GetTable("career_playerawards")
    if not (a_tbl and a_tbl.fields and a_tbl.fields.playerid) then return out end
    local ar = safe_first_record(a_tbl)
    while ar > 0 do
        local function rda(fname)
            if not a_tbl.fields[fname] then return nil end
            local ok_v, v = pcall(a_tbl.GetRecordFieldValue, a_tbl, ar, fname)
            return ok_v and tonumber(v) or nil
        end
        local pid = rda("playerid")
        if pid and pid > 0 then
            local tid = rda("teamid")
            local pname = nil
            if GetPlayerName then
                local ok_n, pn = pcall(GetPlayerName, pid)
                if ok_n and type(pn) == "string" and pn ~= "" then pname = pn end
            end
            local tname = nil
            if tid and tid > 0 and GetTeamName then
                local ok_t, tn = pcall(GetTeamName, tid)
                if ok_t and type(tn) == "string" and tn ~= "" then tname = tn end
            end
            table.insert(out, {
                playerid = pid,
                player_name = pname,
                team_id = tid,
                team_name = tname,
                season = rda("season"),
                typeid = rda("typeid") or 0,
                count = rda("count") or 1,
            })
        end
        ar = a_tbl:GetNextValidRecord()
    end
    return out
end

-- Aplica campos numéricos sobre teamkits (y competitionkits si apply_comp ~= false).
local function apply_teamkit_entry(tid, ktype, fields, apply_comp)
    if not (tid and tid > 0 and ktype ~= nil and ktype >= 0 and ktype <= 10 and type(fields) == "table" and LE and LE.db) then
        return 0, 0
    end
    local tables = (apply_comp ~= false) and { "teamkits", "competitionkits" } or { "teamkits" }
    local updated_rows = 0
    local updated_fields = 0
    for _, tbl_name in ipairs(tables) do
        local tk_tbl = LE.db:GetTable(tbl_name)
        if tk_tbl and tk_tbl.fields then
            local f = tk_tbl.fields
            local tid_col = (f.teamtechid and "teamtechid") or (f.teamid and "teamid") or nil
            local kt_col = (f.teamkittypetechid and "teamkittypetechid") or (f.teamkittypeid and "teamkittypeid") or (f.kittypeid and "kittypeid") or (f.kitid and "kitid") or nil
            if tid_col and kt_col then
                local r = safe_first_record(tk_tbl)
                while r > 0 do
                    local ok_t, cur_tid = pcall(function() return tonumber(tk_tbl:GetRecordFieldValue(r, tid_col)) end)
                    local ok_k, cur_kt = pcall(function() return tonumber(tk_tbl:GetRecordFieldValue(r, kt_col)) end)
                    if ok_t and ok_k and cur_tid == math.floor(tid) and cur_kt == math.floor(ktype) then
                        local row_touched = false
                        for fn, val in pairs(fields) do
                            local n = tonumber(val)
                            if n and f[fn] then
                                local ok_s = pcall(function()
                                    tk_tbl:SetRecordFieldValue(r, fn, math.floor(n))
                                end)
                                if ok_s then
                                    updated_fields = updated_fields + 1
                                    row_touched = true
                                end
                            end
                        end
                        if row_touched then updated_rows = updated_rows + 1 end
                    end
                    r = tk_tbl:GetNextValidRecord()
                end
            end
        end
    end
    return updated_fields, updated_rows
end

local function read_kit_overrides()
    if not ok_json or not json or not json.decode then return {} end
    local ok_f, fh = pcall(io.open, KIT_OVERRIDES_FILE, "r")
    if not ok_f or not fh then return {} end
    local raw = fh:read("*a")
    pcall(fh.close, fh)
    if not raw or raw == "" then return {} end
    local ok_d, parsed = pcall(json.decode, raw)
    if ok_d and type(parsed) == "table" then return parsed end
    return {}
end

local function save_kit_override(tid, ktype, fields, apply_comp)
    local overrides = read_kit_overrides()
    local key = string.format("%d_%d", math.floor(tid), math.floor(ktype))
    overrides[key] = {
        teamid = math.floor(tid),
        teamkittypeid = math.floor(ktype),
        apply_competitionkits = (apply_comp ~= false),
        fields = fields,
        updated_at = safe_time(),
    }
    write_json_atomic(KIT_OVERRIDES_FILE, overrides)
end

local function reapply_saved_kit_overrides()
    local overrides = read_kit_overrides()
    local total_applied = 0
    for _, entry in pairs(overrides) do
        if type(entry) == "table" and entry.teamid and entry.teamkittypeid ~= nil and type(entry.fields) == "table" then
            local nf = apply_teamkit_entry(entry.teamid, entry.teamkittypeid, entry.fields, entry.apply_competitionkits)
            if nf > 0 then total_applied = total_applied + 1 end
        end
    end
    if total_applied > 0 then
        log(string.format("Reaplicados %d overrides persistentes de teamkits/competitionkits", total_applied))
    end
end

local function export_career_state(trigger_event, full_sync)
    local in_cm = false
    if IsInCM then
        local ok_cm, v = pcall(IsInCM)
        if ok_cm then in_cm = (v == true) end
    end

    if not in_cm then
        write_json_atomic(STATE_FILE, {
            schema_version = 1,
            in_cm = false,
            partial = false,
            trigger_event = trigger_event or "manual",
            updated_at = safe_time(),
            squad = {},
        })
        return true
    end

    local is_full = (full_sync == true)
        or (trigger_event == "ENTERED_HUB_FIRST_TIME")
        or (trigger_event == "autorun_init")
        or (trigger_event == "ui_command")
        or (trigger_event == "sync_state")
        or (trigger_event == "transfer_player")
        or (trigger_event == "sell_player")
        or (trigger_event == "loan_player")
        or (trigger_event == "manual")

    -- Reaplicar automáticamente los metadatos de teamkits/competitionkits guardados por Touchline FC
    -- al cargar carrera o arrancar, ya que EA FC 25 no persiste ediciones en RAM de teamkits en el save.
    if trigger_event == "ENTERED_HUB_FIRST_TIME" or trigger_event == "autorun_init" then
        pcall(function()
            if type(reapply_saved_kit_overrides) == "function" then
                reapply_saved_kit_overrides()
            end
        end)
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
    local fn_get_budget = GetTransferBudget or GetUserTransferBudget
    if fn_get_budget then
        local ok_b, b = pcall(fn_get_budget)
        if ok_b then transfer_budget = tonumber(b) end
    end

    local cdate = get_current_cdate()

    local fixtures = {}
    if user_team_id and user_team_id > 0 and LE and LE.db then
        local function ea_days_to_ymd(days)
            -- 1582-10-15 -> Julian Day Number 2299161
            local jdn = math.floor(days) + 2299161
            local a = jdn + 32044
            local b = math.floor((4 * a + 3) / 146097)
            local c = a - math.floor((146097 * b) / 4)
            local d = math.floor((4 * c + 3) / 1461)
            local e = c - math.floor((1461 * d) / 4)
            local m = math.floor((5 * e + 2) / 153)
            local day = e - math.floor((153 * m + 2) / 5) + 1
            local month = m + 3 - 12 * math.floor(m / 10)
            local year = 100 * b + d - 4800 + math.floor(m / 10)
            return { year = year, month = month, day = day }
        end

        local function unpack_ea_date(raw_val)
            local n = tonumber(raw_val)
            if not n or n <= 0 then return nil end
            if n >= 19000101 and n <= 21001231 then
                local y = math.floor(n / 10000)
                local m = math.floor((n % 10000) / 100)
                local day = n % 100
                return { year = y, month = m, day = day }
            end
            if n >= 100000 and n <= 250000 then
                return ea_days_to_ymd(n)
            end
            return nil
        end

        local ftbl = LE.db:GetTable("fixtures")
        if ftbl and ftbl.fields then
            local ff = ftbl.fields
            local f_h = ff.hometeamid and "hometeamid" or nil
            local f_a = ff.awayteamid and "awayteamid" or nil
            if f_h and f_a then
                local r = safe_first_record(ftbl)
                while r > 0 and #fixtures < 40 do
                    local ok_h, hid = pcall(function() return tonumber(ftbl:GetRecordFieldValue(r, f_h)) end)
                    local ok_a, aid = pcall(function() return tonumber(ftbl:GetRecordFieldValue(r, f_a)) end)
                    if ok_h and ok_a and (hid == user_team_id or aid == user_team_id) then
                        local fd, fm, fy = nil, nil, nil
                        if ff.fixturedate then
                            local ok_dt, dt_raw = pcall(function() return ftbl:GetRecordFieldValue(r, "fixturedate") end)
                            if ok_dt then
                                local u = unpack_ea_date(dt_raw)
                                if u then fd, fm, fy = u.day, u.month, u.year end
                            end
                        end
                        local mtime = nil
                        if ff.fixturetime then
                            local ok_tm, tm_raw = pcall(function() return tonumber(ftbl:GetRecordFieldValue(r, "fixturetime")) end)
                            if ok_tm and tm_raw and tm_raw >= 0 then
                                local hh = math.floor(tm_raw / 3600) % 24
                                local mm = math.floor((tm_raw % 3600) / 60)
                                mtime = string.format("%02d:%02d", hh, mm)
                            end
                        end
                        local hname = (GetTeamName and pcall(GetTeamName, hid)) and GetTeamName(hid) or ("Equipo #" .. tostring(hid))
                        local aname = (GetTeamName and pcall(GetTeamName, aid)) and GetTeamName(aid) or ("Equipo #" .. tostring(aid))
                        local cname = "Partido"
                        if ff.competitionid then
                            local ok_c, cid = pcall(function() return tonumber(ftbl:GetRecordFieldValue(r, "competitionid")) end)
                            if ok_c and cid and cid > 0 then
                                if GetCompetitionNameByID then
                                    local ok_cn, cn = pcall(GetCompetitionNameByID, cid)
                                    if ok_cn and type(cn) == "string" and cn ~= "" and not cn:match("^C%d+$") then
                                        cname = cn
                                    end
                                end
                                if cname == "Partido" and GetCompetitionNameByObjID then
                                    local ok_cn, cn = pcall(GetCompetitionNameByObjID, cid)
                                    if ok_cn and type(cn) == "string" and cn ~= "" then cname = cn end
                                end
                            end
                        end
                        if fd and fm and fy then
                            table.insert(fixtures, {
                                day = fd,
                                month = fm,
                                year = fy,
                                match_time = mtime,
                                home_team_id = hid,
                                away_team_id = aid,
                                home_name = hname,
                                away_name = aname,
                                comp_name = cname,
                                is_home = (hid == user_team_id),
                                played = false,
                            })
                        end
                    end
                    r = ftbl:GetNextValidRecord()
                end
            end
        end

        local matchups = {}
        local cmtbl = LE.db:GetTable("competitionmatchups")
        if cmtbl and cmtbl.fields and cmtbl.fields.hometeamid and cmtbl.fields.awayteamid then
            local r = safe_first_record(cmtbl)
            while r > 0 and #matchups < 20 do
                local ok_h, hid = pcall(function() return tonumber(cmtbl:GetRecordFieldValue(r, "hometeamid")) end)
                local ok_a, aid = pcall(function() return tonumber(cmtbl:GetRecordFieldValue(r, "awayteamid")) end)
                if ok_h and ok_a and (hid == user_team_id or aid == user_team_id) then
                    local hname = (GetTeamName and pcall(GetTeamName, hid)) and GetTeamName(hid) or ("Equipo #" .. tostring(hid))
                    local aname = (GetTeamName and pcall(GetTeamName, aid)) and GetTeamName(aid) or ("Equipo #" .. tostring(aid))
                    local cname = "Competición"
                    if cmtbl.fields.competitionid then
                        local ok_c, cid = pcall(function() return tonumber(cmtbl:GetRecordFieldValue(r, "competitionid")) end)
                        if ok_c and cid and cid > 0 and GetCompetitionNameByID then
                            local ok_cn, cn = pcall(GetCompetitionNameByID, cid)
                            if ok_cn and type(cn) == "string" and cn ~= "" and not cn:match("^C%d+$") then
                                cname = cn
                            end
                        end
                    end
                    table.insert(matchups, {
                        home_team_id = hid,
                        away_team_id = aid,
                        home_name = hname,
                        away_name = aname,
                        comp_name = cname,
                        is_home = (hid == user_team_id),
                    })
                end
                r = cmtbl:GetNextValidRecord()
            end
        end
        TOUCHLINE_MATCHUPS_TMP = matchups
    end

    local matchups = TOUCHLINE_MATCHUPS_TMP or {}
    TOUCHLINE_MATCHUPS_TMP = nil

    -- Lectura real en tiempo real del calendario completo y resultados desde StandingsViewManager+0x30 -> +0x28 (stride 0x140)
    -- y del calendario completo de la temporada desde MainHubManager (59) + FixtureManager (48)
    local mem_league_table = {}
    local mem_league_fixtures = {}
    local mem_user_fixtures = {}
    if MEMORY and GetManagerObjByTypeId then
        local cur_date_int = 0
        if cdate and cdate.year and cdate.month and cdate.day then
            cur_date_int = (tonumber(cdate.year) or 0) * 10000 + (tonumber(cdate.month) or 0) * 100 + (tonumber(cdate.day) or 0)
        end
        local comp_names_map = resolve_comp_names_map()
        local tname_cache = {}
        local function get_tn(tid)
            if not tname_cache[tid] then
                tname_cache[tid] = (GetTeamName and pcall(GetTeamName, tid)) and GetTeamName(tid) or ("Equipo #" .. tostring(tid))
            end
            return tname_cache[tid]
        end
        local function get_cn(cid, lid)
            if cid and cid > 0 then
                if GetCompetitionNameByObjID then
                    local ok_c, cn = pcall(GetCompetitionNameByObjID, cid)
                    if ok_c and type(cn) == "string" and cn ~= "" and not cn:match("^C%d+$") then return cn end
                end
                if comp_names_map[cid] then return comp_names_map[cid] end
            end
            if lid and lid > 0 and GetCompetitionNameByID then
                local ok_l, ln = pcall(GetCompetitionNameByID, lid)
                if ok_l and type(ln) == "string" and ln ~= "" and not ln:match("^C%d+$") then return ln end
            end
            return "Competición"
        end

        pcall(function()
            -- No leer StandingsViewManager durante transiciones de menú (ui_command / SCREEN_HAS_DONE_LOADING)
            -- para evitar punteros en reconstrucción al cambiar entre ligas y Champions League.
            if trigger_event == "ui_command" or trigger_event == "SCREEN_HAS_DONE_LOADING" then return end
            local function valid_ptr(p)
                return type(p) == "number" and p >= 0x10000000 and p <= 0x7FFFFFFFFFFF and (p % 8) == 0
            end
            local ok_st, st_mgr = pcall(GetManagerObjByTypeId, 108)
            if not ok_st or not valid_ptr(st_mgr) then return end
            local st_p = MEMORY:ReadQword(st_mgr + 0x30) or 0
            if not valid_ptr(st_p) then return end
            local p28 = MEMORY:ReadQword(st_p + 0x28) or 0
            if not valid_ptr(p28) then return end

            local max_scan = 2400
        for i = 0, max_scan - 1 do
            local rec = p28 + (i * 0x140)
            local date_int = MEMORY:ReadInt(rec + 0x38) or 0
            local compobjid = MEMORY:ReadInt(rec + 0x2C) or 0
            local time_raw = MEMORY:ReadInt(rec + 0x3C) or -1
            if date_int >= 20200101 and date_int <= 20991231 and compobjid > 0 and compobjid < 100000 and time_raw >= 0 and time_raw <= 2400 then
                local hid = MEMORY:ReadInt(rec + 0x138) or 0
                local aid = MEMORY:ReadInt(rec + 0x13C) or 0
                if hid > 0 and aid > 0 and hid < 500000 and aid < 500000 then
                    local matchday = MEMORY:ReadInt(rec + 0x00) or 0
                    local hg = MEMORY:ReadInt(rec + 0x08) or -1
                    local ag = MEMORY:ReadInt(rec + 0x14) or -1
                    local lid = MEMORY:ReadInt(rec + 0xE0) or 0
                    local is_played = matchday >= 0 and is_played_fixture(hg, ag, date_int, cur_date_int)

                    -- Guardar el partido en las jornadas de su liga
                    if lid > 0 and lid < 10000 then
                        mem_league_fixtures[lid] = mem_league_fixtures[lid] or {}
                        local fy = math.floor(date_int / 10000)
                        local fm = math.floor((date_int % 10000) / 100)
                        local fd = date_int % 100
                        local hh = math.floor(time_raw / 100)
                        local mm = time_raw % 100
                        table.insert(mem_league_fixtures[lid], {
                            matchday = matchday,
                            day = fd,
                            month = fm,
                            year = fy,
                            date_int = date_int,
                            match_time = string.format("%02d:%02d", hh, mm),
                            home_team_id = hid,
                            away_team_id = aid,
                            home_name = get_tn(hid),
                            away_name = get_tn(aid),
                            home_goals = is_played and hg or nil,
                            away_goals = is_played and ag or nil,
                            played = is_played,
                        })
                    end

                    -- Acumular clasificación real de la liga para partidos ya jugados
                    if is_played and lid > 0 and lid < 10000 then
                        mem_league_table[lid] = mem_league_table[lid] or {}
                        local lt = mem_league_table[lid]
                        local function ensure_tm(tid)
                            if not lt[tid] then
                                lt[tid] = { played = 0, won = 0, drawn = 0, lost = 0, gf = 0, ga = 0, pts = 0 }
                            end
                            return lt[tid]
                        end
                        local ht = ensure_tm(hid)
                        local at = ensure_tm(aid)
                        ht.played = ht.played + 1
                        at.played = at.played + 1
                        ht.gf = ht.gf + hg
                        ht.ga = ht.ga + ag
                        at.gf = at.gf + ag
                        at.ga = at.ga + hg
                        if hg > ag then
                            ht.won = ht.won + 1
                            ht.pts = ht.pts + 3
                            at.lost = at.lost + 1
                        elseif ag > hg then
                            at.won = at.won + 1
                            at.pts = at.pts + 3
                            ht.lost = ht.lost + 1
                        else
                            ht.drawn = ht.drawn + 1
                            at.drawn = at.drawn + 1
                            ht.pts = ht.pts + 1
                            at.pts = at.pts + 1
                        end
                    end

                    -- Guardar todos los partidos reales del club del usuario
                    if user_team_id and (hid == user_team_id or aid == user_team_id) then
                        local fy = math.floor(date_int / 10000)
                        local fm = math.floor((date_int % 10000) / 100)
                        local fd = date_int % 100
                        local hh = math.floor(time_raw / 100)
                        local mm = time_raw % 100
                        local mtime = string.format("%02d:%02d", hh, mm)
                        table.insert(mem_user_fixtures, {
                            day = fd,
                            month = fm,
                            year = fy,
                            date_int = date_int,
                            match_time = mtime,
                            home_team_id = hid,
                            away_team_id = aid,
                            home_name = get_tn(hid),
                            away_name = get_tn(aid),
                            comp_name = get_cn(compobjid, lid),
                            is_home = (hid == user_team_id),
                            home_goals = is_played and hg or nil,
                            away_goals = is_played and ag or nil,
                            played = is_played,
                        })
                    end
                end
            else
                break
            end
        end
        end)

        -- Añadir también el calendario completo de toda la temporada del club del usuario
        -- desde MainHubManager (59) -> +0xE8 -> +0x18 -> (+0x40 = count, +0x48 = array stride 0x140)
        pcall(function()
            local function valid_ptr(p)
                return type(p) == "number" and p >= 0x10000000 and p <= 0x7FFFFFFFFFFF and (p % 8) == 0
            end
            local ok_mh, mh_mgr = pcall(GetManagerObjByTypeId, 59)
            if not ok_mh or not valid_ptr(mh_mgr) then return end
            local p_e8 = MEMORY:ReadQword(mh_mgr + 0xE8) or 0
            if not valid_ptr(p_e8) then return end
            local p_sched = MEMORY:ReadQword(p_e8 + 0x18) or 0
            if not valid_ptr(p_sched) then return end
            local cnt = MEMORY:ReadInt(p_sched + 0x40) or 0
            local arr_ptr = MEMORY:ReadQword(p_sched + 0x48) or 0
            if cnt <= 0 or cnt > 2400 or not valid_ptr(arr_ptr) then return end

            local seen = {}
            for _, existing_fx in ipairs(mem_user_fixtures) do
                local k = string.format("%d_%d_%d", existing_fx.date_int or 0, existing_fx.home_team_id or 0, existing_fx.away_team_id or 0)
                seen[k] = true
            end
            local seen_league_fx = {}
            for lid_k, lf_list in pairs(mem_league_fixtures) do
                seen_league_fx[lid_k] = {}
                for _, lf in ipairs(lf_list) do
                    local lk = string.format("%d_%d_%d", lf.date_int or 0, lf.home_team_id or 0, lf.away_team_id or 0)
                    seen_league_fx[lid_k][lk] = true
                end
            end

            for idx = 0, cnt - 1 do
                local rec = arr_ptr + idx * 0x140
                local matchday = MEMORY:ReadInt(rec + 0x00) or 0
                local hg = MEMORY:ReadInt(rec + 0x08) or -1
                local ag = MEMORY:ReadInt(rec + 0x14) or -1
                local compobjid = MEMORY:ReadInt(rec + 0x2C) or 0
                local date_int = MEMORY:ReadInt(rec + 0x38) or 0
                local time_raw = MEMORY:ReadInt(rec + 0x3C) or -1
                local lid = MEMORY:ReadInt(rec + 0xE0) or 0
                local hid = MEMORY:ReadInt(rec + 0x138) or 0
                local aid = MEMORY:ReadInt(rec + 0x13C) or 0

                if date_int >= 20200101 and date_int <= 20991231 and hid > 0 and aid > 0 and hid < 500000 and aid < 500000 then
                    local is_played = is_played_fixture(hg, ag, date_int, cur_date_int)
                    local fy = math.floor(date_int / 10000)
                    local fm = math.floor((date_int % 10000) / 100)
                    local fd = date_int % 100
                    local mtime = (time_raw >= 0 and time_raw <= 2400)
                        and string.format("%02d:%02d", math.floor(time_raw / 100), time_raw % 100)
                        or nil

                    -- Alimentar jornadas y clasificación de la liga si aún no estaban cargadas por StandingsViewManager
                    if lid > 0 and lid < 10000 then
                        mem_league_fixtures[lid] = mem_league_fixtures[lid] or {}
                        seen_league_fx[lid] = seen_league_fx[lid] or {}
                        local lk = string.format("%d_%d_%d", date_int, hid, aid)
                        if not seen_league_fx[lid][lk] then
                            seen_league_fx[lid][lk] = true
                            table.insert(mem_league_fixtures[lid], {
                                matchday = matchday,
                                day = fd,
                                month = fm,
                                year = fy,
                                date_int = date_int,
                                match_time = mtime or "",
                                home_team_id = hid,
                                away_team_id = aid,
                                home_name = get_tn(hid),
                                away_name = get_tn(aid),
                                home_goals = is_played and hg or nil,
                                away_goals = is_played and ag or nil,
                                played = is_played,
                            })
                            if is_played then
                                mem_league_table[lid] = mem_league_table[lid] or {}
                                local tbl = mem_league_table[lid]
                                if not tbl[hid] then tbl[hid] = { played = 0, won = 0, drawn = 0, lost = 0, gf = 0, ga = 0, pts = 0 } end
                                if not tbl[aid] then tbl[aid] = { played = 0, won = 0, drawn = 0, lost = 0, gf = 0, ga = 0, pts = 0 } end
                                local ht, at = tbl[hid], tbl[aid]
                                ht.played = ht.played + 1
                                at.played = at.played + 1
                                ht.gf = ht.gf + hg
                                ht.ga = ht.ga + ag
                                at.gf = at.gf + ag
                                at.ga = at.ga + hg
                                if hg > ag then
                                    ht.won = ht.won + 1
                                    ht.pts = ht.pts + 3
                                    at.lost = at.lost + 1
                                elseif ag > hg then
                                    at.won = at.won + 1
                                    at.pts = at.pts + 3
                                    ht.lost = ht.lost + 1
                                else
                                    ht.drawn = ht.drawn + 1
                                    at.drawn = at.drawn + 1
                                    ht.pts = ht.pts + 1
                                    at.pts = at.pts + 1
                                end
                            end
                        end
                    end

                    if not user_team_id or hid == user_team_id or aid == user_team_id then
                        local k = string.format("%d_%d_%d", date_int, hid, aid)
                        if not seen[k] then
                            seen[k] = true
                            table.insert(mem_user_fixtures, {
                                day = fd,
                                month = fm,
                                year = fy,
                                date_int = date_int,
                                match_time = mtime,
                                home_team_id = hid,
                                away_team_id = aid,
                                home_name = get_tn(hid),
                                away_name = get_tn(aid),
                                comp_name = get_cn(compobjid, lid),
                                is_home = (hid == user_team_id),
                                home_goals = is_played and hg or nil,
                                away_goals = is_played and ag or nil,
                                played = is_played,
                            })
                        end
                    end
                end
            end
        end)

        -- Leer UEFA Champions League (y fase liga europea) desde MainHubManager (59) + 0x160 -> +0xC0 -> +0x98 -> +0x20
        pcall(function()
            local function valid_ptr(p)
                return type(p) == "number" and p >= 0x10000000 and p <= 0x7FFFFFFFFFFF and (p % 8) == 0
            end
            local ok_mh, mh_mgr = pcall(GetManagerObjByTypeId, 59)
            if not ok_mh or not valid_ptr(mh_mgr) then return end
            local p1 = MEMORY:ReadQword(mh_mgr + 0x160) or 0
            if not valid_ptr(p1) then return end
            local p2 = MEMORY:ReadQword(p1 + 0xC0) or 0
            if not valid_ptr(p2) then return end
            local p3 = MEMORY:ReadQword(p2 + 0x98) or 0
            if not valid_ptr(p3) then return end
            local arr_base = p3 + 0x20

            local seen = {}
            for _, existing_fx in ipairs(mem_user_fixtures) do
                local k = string.format("%d_%d_%d", existing_fx.date_int or 0, existing_fx.home_team_id or 0, existing_fx.away_team_id or 0)
                seen[k] = true
            end
            local seen_league_fx = {}
            for lid_k, lf_list in pairs(mem_league_fixtures) do
                seen_league_fx[lid_k] = {}
                for _, lf in ipairs(lf_list) do
                    local lk = string.format("%d_%d_%d", lf.date_int or 0, lf.home_team_id or 0, lf.away_team_id or 0)
                    seen_league_fx[lid_k][lk] = true
                end
            end

            for idx = 0, 220 do
                local rec = arr_base + idx * 0x140
                local matchday = MEMORY:ReadInt(rec + 0x00) or 0
                local hg = MEMORY:ReadInt(rec + 0x08) or -1
                local ag = MEMORY:ReadInt(rec + 0x14) or -1
                local compobjid = MEMORY:ReadInt(rec + 0x2C) or 0
                local date_int = MEMORY:ReadInt(rec + 0x38) or 0
                local time_raw = MEMORY:ReadInt(rec + 0x3C) or -1
                local lid = MEMORY:ReadInt(rec + 0xE0) or 0
                local hid = MEMORY:ReadInt(rec + 0x138) or 0
                local aid = MEMORY:ReadInt(rec + 0x13C) or 0

                if date_int < 20200101 or date_int > 20991231 or compobjid <= 0 or compobjid > 10000 then
                    break
                end
                if lid <= 0 or lid >= 10000 then
                    if compobjid == 91 or compobjid == 223 then lid = 223
                    elseif compobjid == 92 or compobjid == 224 then lid = 224
                    elseif compobjid == 93 or compobjid == 225 then lid = 225
                    end
                end
                if hid > 0 and aid > 0 and hid < 500000 and aid < 500000 then
                    local is_played = is_played_fixture(hg, ag, date_int, cur_date_int)
                    local fy = math.floor(date_int / 10000)
                    local fm = math.floor((date_int % 10000) / 100)
                    local fd = date_int % 100
                    local mtime = (time_raw >= 0 and time_raw <= 2400)
                        and string.format("%02d:%02d", math.floor(time_raw / 100), time_raw % 100)
                        or nil

                    local is_euro_league_phase = not (lid == 223 or lid == 224 or lid == 225)
                        or (fm >= 9 or fm == 1)
                    if lid > 0 and lid < 10000 and is_euro_league_phase then
                        mem_league_fixtures[lid] = mem_league_fixtures[lid] or {}
                        seen_league_fx[lid] = seen_league_fx[lid] or {}
                        local lk = string.format("%d_%d_%d", date_int, hid, aid)
                        if not seen_league_fx[lid][lk] then
                            seen_league_fx[lid][lk] = true
                            table.insert(mem_league_fixtures[lid], {
                                matchday = matchday,
                                day = fd,
                                month = fm,
                                year = fy,
                                date_int = date_int,
                                match_time = mtime or "",
                                home_team_id = hid,
                                away_team_id = aid,
                                home_name = get_tn(hid),
                                away_name = get_tn(aid),
                                home_goals = is_played and hg or nil,
                                away_goals = is_played and ag or nil,
                                played = is_played,
                            })
                            mem_league_table[lid] = mem_league_table[lid] or {}
                                local tbl = mem_league_table[lid]
                                if not tbl[hid] then tbl[hid] = { played = 0, won = 0, drawn = 0, lost = 0, gf = 0, ga = 0, pts = 0 } end
                                if not tbl[aid] then tbl[aid] = { played = 0, won = 0, drawn = 0, lost = 0, gf = 0, ga = 0, pts = 0 } end
                                if is_played then
                                    local ht, at = tbl[hid], tbl[aid]
                                    ht.played = ht.played + 1
                                    at.played = at.played + 1
                                    ht.gf = ht.gf + hg
                                    ht.ga = ht.ga + ag
                                    at.gf = at.gf + ag
                                    at.ga = at.ga + hg
                                    if hg > ag then
                                        ht.won = ht.won + 1
                                        ht.pts = ht.pts + 3
                                        at.lost = at.lost + 1
                                    elseif ag > hg then
                                        at.won = at.won + 1
                                        at.pts = at.pts + 3
                                        ht.lost = ht.lost + 1
                                    else
                                        ht.drawn = ht.drawn + 1
                                        at.drawn = at.drawn + 1
                                        ht.pts = ht.pts + 1
                                        at.pts = at.pts + 1
                                    end
                                end
                        end
                    end

                    if not user_team_id or hid == user_team_id or aid == user_team_id then
                        local k = string.format("%d_%d_%d", date_int, hid, aid)
                        if not seen[k] then
                            seen[k] = true
                            table.insert(mem_user_fixtures, {
                                day = fd,
                                month = fm,
                                year = fy,
                                date_int = date_int,
                                match_time = mtime,
                                home_team_id = hid,
                                away_team_id = aid,
                                home_name = get_tn(hid),
                                away_name = get_tn(aid),
                                comp_name = get_cn(compobjid, lid),
                                is_home = (hid == user_team_id),
                                home_goals = is_played and hg or nil,
                                away_goals = is_played and ag or nil,
                                played = is_played,
                            })
                        end
                    end
                end
            end
        end)

        -- Añadir también el próximo partido real en directo desde FixtureManager (48) si no está en el array de jugados
        pcall(function()
            local ok_fx, fx_mgr = pcall(GetManagerObjByTypeId, 48)
            if not ok_fx or type(fx_mgr) ~= "number" or fx_mgr <= 0x10000 then return end
            local nxt_comp = MEMORY:ReadInt(fx_mgr + 0x74) or 0
            local nxt_date = MEMORY:ReadInt(fx_mgr + 0x80) or 0
            local nxt_time = MEMORY:ReadInt(fx_mgr + 0x84) or -1
            local nxt_home = MEMORY:ReadInt(fx_mgr + 0x180) or 0
            local nxt_away = MEMORY:ReadInt(fx_mgr + 0x184) or 0
            if nxt_date >= 20200101 and nxt_date <= 20991231 and nxt_home > 0 and nxt_away > 0
                and nxt_home < 500000 and nxt_away < 500000
                and user_team_id and (nxt_home == user_team_id or nxt_away == user_team_id) then
                local dup = false
                for _, existing_fx in ipairs(mem_user_fixtures) do
                    if existing_fx.date_int == nxt_date and existing_fx.home_team_id == nxt_home and existing_fx.away_team_id == nxt_away then
                        dup = true
                        break
                    end
                end
                if not dup then
                    local fy = math.floor(nxt_date / 10000)
                    local fm = math.floor((nxt_date % 10000) / 100)
                    local fd = nxt_date % 100
                    local mtime = (nxt_time >= 0 and nxt_time <= 2400)
                        and string.format("%02d:%02d", math.floor(nxt_time / 100), nxt_time % 100)
                        or nil
                    table.insert(mem_user_fixtures, {
                        day = fd,
                        month = fm,
                        year = fy,
                        date_int = nxt_date,
                        match_time = mtime,
                        home_team_id = nxt_home,
                        away_team_id = nxt_away,
                        home_name = get_tn(nxt_home),
                        away_name = get_tn(nxt_away),
                        comp_name = get_cn(nxt_comp, 0),
                        is_home = (nxt_home == user_team_id),
                        home_goals = nil,
                        away_goals = nil,
                        played = false,
                    })
                end
            end
        end)

        if #mem_user_fixtures > 0 then
            table.sort(mem_user_fixtures, function(a, b) return (a.date_int or 0) < (b.date_int or 0) end)
            fixtures = mem_user_fixtures
            matchups = {}
        end
    end

    local squad = collect_user_squad(user_team_id, cdate)

    -- Clasificaciones en vivo de todas las ligas (leagues + leagueteamlinks) — solo en sync completo
    local standings = {}
    local all_players_agg = {}
    local user_league_id = nil
    local intl_teams = {}
    local is_national_team = is_known_national_tid(user_team_id)
    if is_full and LE and LE.db then
        local league_meta = {}
        local intl_leagues = { [78] = true, [2136] = true, [383] = true }
        local lg_tbl = LE.db:GetTable("leagues")
        if lg_tbl and lg_tbl.fields and lg_tbl.fields.leagueid then
            local lf = lg_tbl.fields
            local r = safe_first_record(lg_tbl)
            while r > 0 do
                local ok_l, lid = pcall(function() return tonumber(lg_tbl:GetRecordFieldValue(r, "leagueid")) end)
                if ok_l and lid and lid > 0 then
                    local is_intl = false
                    if lf.isinternationalleague then
                        local ok_i, iv = pcall(function() return tonumber(lg_tbl:GetRecordFieldValue(r, "isinternationalleague")) end)
                        if ok_i and iv == 1 then is_intl = true end
                    end
                    if is_intl then
                        intl_leagues[lid] = true
                    else
                        local lname = nil
                        if GetCompetitionNameByID then
                            local ok_cn, cn = pcall(GetCompetitionNameByID, lid)
                            if ok_cn and type(cn) == "string" and cn ~= "" and not cn:match("^C%d+$") then
                                lname = cn
                            end
                        end
                        if (not lname or lname == "") and lf.leaguename then
                            local ok_ln, ln = pcall(function() return tostring(lg_tbl:GetRecordFieldValue(r, "leaguename")) end)
                            if ok_ln and ln ~= "" and ln ~= "nil" then lname = ln end
                        end
                        local is_women = false
                        if lf.iswomencompetition then
                            local ok_w, wv = pcall(function() return tonumber(lg_tbl:GetRecordFieldValue(r, "iswomencompetition")) end)
                            if ok_w and wv == 1 then is_women = true end
                        end
                        league_meta[lid] = {
                            name = lname or ("Liga #" .. tostring(lid)),
                            is_women = is_women,
                        }
                    end
                end
                r = lg_tbl:GetNextValidRecord()
            end
        end

        local standings_by_lid = {}
        local team_to_lid = {}
        local ltl_tbl = LE.db:GetTable("leagueteamlinks")
        if ltl_tbl and ltl_tbl.fields and ltl_tbl.fields.leagueid and ltl_tbl.fields.teamid then
            local tf = ltl_tbl.fields
            local function rnum(rec, fname)
                if not fname or not tf[fname] then return 0 end
                local ok_v, v = pcall(function() return tonumber(ltl_tbl:GetRecordFieldValue(rec, fname)) end)
                return (ok_v and v) and v or 0
            end
            local r = safe_first_record(ltl_tbl)
            while r > 0 do
                local lid = rnum(r, "leagueid")
                local tid = rnum(r, "teamid")
                if lid > 0 and tid > 0 and intl_leagues[lid] then
                    intl_teams[tid] = true
                    if user_team_id and tid == user_team_id then
                        is_national_team = true
                    end
                elseif lid > 0 and tid > 0 and not intl_leagues[lid] and tid ~= 111592 and tid ~= 131368 and tid ~= 112264 then
                    team_to_lid[tid] = lid
                    if not standings_by_lid[lid] then
                        local meta = league_meta[lid]
                        standings_by_lid[lid] = {
                            league_id = lid,
                            league_name = (meta and meta.name) or ("Liga #" .. tostring(lid)),
                            is_women = (meta and meta.is_women) or false,
                            teams = {},
                            leaders = {
                                scorers = {},
                                assisters = {},
                                clean_sheets = {},
                                yellows = {},
                                reds = {},
                                ratings = {},
                            },
                        }
                    end
                    local w = rnum(r, "homewins") + rnum(r, "awaywins")
                    local d = rnum(r, "homedraws") + rnum(r, "awaydraws")
                    local l = rnum(r, "homelosses") + rnum(r, "awaylosses")
                    local gf = rnum(r, "homegf") + rnum(r, "awaygf")
                    local ga = rnum(r, "homega") + rnum(r, "awayga")
                    local nmp = rnum(r, "nummatchesplayed")
                    local played = (nmp > 0) and nmp or (w + d + l)
                    local pos = rnum(r, "currenttableposition")
                    local pts = rnum(r, "points")
                    local tname = (GetTeamName and pcall(GetTeamName, tid)) and GetTeamName(tid) or ("Equipo #" .. tostring(tid))
                    table.insert(standings_by_lid[lid].teams, {
                        team_id = tid,
                        name = tname,
                        pos = pos,
                        played = played,
                        won = w,
                        drawn = d,
                        lost = l,
                        gf = gf,
                        ga = ga,
                        gd = gf - ga,
                        pts = pts,
                    })
                    if user_team_id and tid == user_team_id then
                        user_league_id = lid
                    end
                end
                r = ltl_tbl:GetNextValidRecord()
            end
        end

        -- Líderes estadísticos por liga desde GetPlayersStats()
        if GetPlayersStats then
            local gk_pids = {}
            local pl_tbl = LE.db:GetTable("players")
            if pl_tbl and pl_tbl.fields and pl_tbl.fields.playerid and pl_tbl.fields.preferredposition1 then
                local get_pl_val = pl_tbl.GetRecordFieldValue
                local pr = safe_first_record(pl_tbl)
                while pr > 0 do
                    local ok_p, pid_raw = pcall(get_pl_val, pl_tbl, pr, "playerid")
                    local ok_pos, pos_raw = pcall(get_pl_val, pl_tbl, pr, "preferredposition1")
                    local ppid = ok_p and tonumber(pid_raw) or nil
                    local ppos = ok_pos and tonumber(pos_raw) or nil
                    if ppid and ppos == 0 then
                        gk_pids[ppid] = true
                    end
                    pr = pl_tbl:GetNextValidRecord()
                end
            end

            local ok_gs, all_ps = pcall(GetPlayersStats)
            if ok_gs and type(all_ps) == "table" then
                local per_league_rows = {}
                local team_names_cache = {}
                local function get_tname(tid)
                    if not team_names_cache[tid] then
                        team_names_cache[tid] = (GetTeamName and pcall(GetTeamName, tid)) and GetTeamName(tid) or ("Equipo #" .. tostring(tid))
                    end
                    return team_names_cache[tid]
                end

                for euro_lid, mem_teams in pairs(mem_league_table) do
                    if (euro_lid == 223 or euro_lid == 224 or euro_lid == 225) and not standings_by_lid[euro_lid] then
                        local cname_e = (GetCompetitionNameByID and pcall(GetCompetitionNameByID, euro_lid)) and GetCompetitionNameByID(euro_lid) or nil
                        if not cname_e or cname_e == "" or cname_e:match("^C%d+$") then
                            cname_e = (euro_lid == 223 and "UEFA Champions League")
                                or (euro_lid == 224 and "UEFA Europa League")
                                or "UEFA Conference League"
                        end
                        local built_teams = {}
                        for etid, _ in pairs(mem_teams) do
                            table.insert(built_teams, {
                                team_id = etid,
                                name = get_tname(etid),
                                pos = 0, played = 0, won = 0, drawn = 0, lost = 0, gf = 0, ga = 0, gd = 0, pts = 0,
                            })
                        end
                        standings_by_lid[euro_lid] = {
                            league_id = euro_lid,
                            league_name = cname_e,
                            is_women = false,
                            teams = built_teams,
                            leaders = nil,
                            fixtures = {},
                        }
                    end
                end

                for _, st in ipairs(all_ps) do
                    local tid = tonumber(st.teamid)
                    local pid = tonumber(st.playerid)
                    local cid = tonumber(st.compobjid or st.competitionid or st.tournamentid)
                    local cname = nil
                    if cid and cid > 0 and GetCompetitionNameByObjID then
                        local ok_cn, cn = pcall(GetCompetitionNameByObjID, cid)
                        if ok_cn and type(cn) == "string" and cn ~= "" then cname = cn end
                    end
                    local lid = nil
                    local is_euro = false
                    if cid == 91 or cid == 223 or (cname and cname:find("Champions League", 1, true)) then
                        lid = 223
                        is_euro = true
                    elseif cid == 92 or cid == 224 or (cname and cname:find("Europa League", 1, true)) then
                        lid = 224
                        is_euro = true
                    elseif cid == 93 or cid == 225 or (cname and cname:find("Conference League", 1, true)) then
                        lid = 225
                        is_euro = true
                    else
                        lid = tid and team_to_lid[tid] or nil
                    end
                    if lid and pid and standings_by_lid[lid] then
                        local lg = standings_by_lid[lid]
                        -- Si conocemos el nombre de competición y no coincide con el de la liga (ej. Copa), omitir de la tabla liguera
                        local is_same_league = is_euro or (not cname) or (cname == lg.league_name) or cname:match("^C%d+$")
                        if is_same_league then
                            local apps = tonumber(st.app) or 0
                            local goals = tonumber(st.goals) or 0
                            local assists = tonumber(st.assists) or 0
                            local cs = tonumber(st.clean_sheets or st.cleansheets) or 0
                            local yc = tonumber(st.yellow) or 0
                            local rc = tonumber(st.red) or 0
                            local avg_raw = tonumber(st.avg) or 0
                            local rating = (apps > 0 and avg_raw > 0) and (math.floor((avg_raw / apps) * 100 + 0.5) / 100) or 0
                            if apps > 0 or goals > 0 or assists > 0 or yc > 0 or rc > 0 or cs > 0 then
                                per_league_rows[lid] = per_league_rows[lid] or {}
                                local pname = (GetPlayerName and pcall(GetPlayerName, pid)) and GetPlayerName(pid) or ("Jugador #" .. tostring(pid))
                                table.insert(per_league_rows[lid], {
                                    player_id = pid,
                                    name = pname,
                                    team_id = tid,
                                    team_name = get_tname(tid),
                                    is_gk = (gk_pids[pid] == true),
                                    apps = apps,
                                    goals = goals,
                                    assists = assists,
                                    clean_sheets = cs,
                                    yellow_cards = yc,
                                    red_cards = rc,
                                    avg_rating = rating,
                                })
                            end
                        end
                    end

                    -- Acumular también estadísticas globales de todos los jugadores (cualquier competición)
                    if pid and tid and tid > 0 then
                        local apps_g = tonumber(st.app) or 0
                        if apps_g > 0 then
                            local key = tostring(pid) .. ":" .. tostring(tid)
                            local cur = all_players_agg[key]
                            if not cur then
                                local pname = (GetPlayerName and pcall(GetPlayerName, pid)) and GetPlayerName(pid) or ("Jugador #" .. tostring(pid))
                                cur = {
                                    ea_player_id = pid,
                                    player_name = pname,
                                    ea_team_id = tid,
                                    team_name = get_tname(tid),
                                    apps = 0,
                                    goals = 0,
                                    assists = 0,
                                    clean_sheets = 0,
                                    yellow_cards = 0,
                                    red_cards = 0,
                                    rating_sum = 0,
                                }
                                all_players_agg[key] = cur
                            end
                            cur.apps = cur.apps + apps_g
                            cur.goals = cur.goals + (tonumber(st.goals) or 0)
                            cur.assists = cur.assists + (tonumber(st.assists) or 0)
                            cur.clean_sheets = cur.clean_sheets + (tonumber(st.clean_sheets or st.cleansheets) or 0)
                            cur.yellow_cards = cur.yellow_cards + (tonumber(st.yellow) or 0)
                            cur.red_cards = cur.red_cards + (tonumber(st.red) or 0)
                            cur.rating_sum = cur.rating_sum + (tonumber(st.avg) or 0)
                        end
                    end
                end

                local function top_n(rows, field, min_val, limit, only_gk)
                    local filtered = {}
                    for _, r in ipairs(rows) do
                        if (r[field] or 0) >= min_val and (not only_gk or r.is_gk) then
                            table.insert(filtered, r)
                        end
                    end
                    table.sort(filtered, function(a, b)
                        if a[field] ~= b[field] then return a[field] > b[field] end
                        if a.apps ~= b.apps then return a.apps < b.apps end
                        return a.name < b.name
                    end)
                    local out = {}
                    for i = 1, math.min(limit, #filtered) do
                        local item = filtered[i]
                        table.insert(out, {
                            player_id = item.player_id,
                            name = item.name,
                            team_id = item.team_id,
                            team_name = item.team_name,
                            apps = item.apps,
                            value = item[field],
                        })
                    end
                    return out
                end

                for lid, rows in pairs(per_league_rows) do
                    local lg = standings_by_lid[lid]
                    lg.leaders = {
                        scorers = top_n(rows, "goals", 1, 600, false),
                        assisters = top_n(rows, "assists", 1, 600, false),
                        clean_sheets = top_n(rows, "clean_sheets", 1, 600, true),
                        yellows = top_n(rows, "yellow_cards", 1, 600, false),
                        reds = top_n(rows, "red_cards", 1, 600, false),
                        ratings = top_n(rows, "avg_rating", 1, 600, false),
                    }
                end
            end
        end

        -- Sobrescribir con clasificaciones reales en vivo calculadas desde el array de partidos en RAM
        -- Si la competición (p.ej. UEFA Champions League lid=223) no existe en leagueteamlinks, crearla dinámicamente
        for lid, mem_teams in pairs(mem_league_table) do
            if not standings_by_lid[lid] then
                local cname = (GetCompetitionNameByID and pcall(GetCompetitionNameByID, lid)) and GetCompetitionNameByID(lid) or nil
                if not cname or cname == "" or cname:match("^C%d+$") then
                    cname = (lid == 223 and "UEFA Champions League")
                        or (lid == 224 and "UEFA Europa League")
                        or (lid == 225 and "UEFA Conference League")
                        or ("Competición #" .. tostring(lid))
                end
                local built_teams = {}
                for tid, _ in pairs(mem_teams) do
                    local tname = (GetTeamName and pcall(GetTeamName, tid)) and GetTeamName(tid) or ("Equipo #" .. tostring(tid))
                    table.insert(built_teams, {
                        team_id = tid,
                        name = tname,
                        pos = 0,
                        played = 0,
                        won = 0,
                        drawn = 0,
                        lost = 0,
                        gf = 0,
                        ga = 0,
                        gd = 0,
                        pts = 0,
                    })
                end
                standings_by_lid[lid] = {
                    league_id = lid,
                    league_name = cname,
                    is_women = false,
                    teams = built_teams,
                    leaders = nil,
                    fixtures = {},
                }
            end
            local lg = standings_by_lid[lid]
            if lg and lg.teams then
                local has_any_played = false
                for _, st_t in pairs(mem_teams) do
                    if st_t.played > 0 then has_any_played = true break end
                end
                if has_any_played then
                    for _, tm in ipairs(lg.teams) do
                        local mt = mem_teams[tm.team_id]
                        if mt then
                            tm.played = mt.played
                            tm.won = mt.won
                            tm.drawn = mt.drawn
                            tm.lost = mt.lost
                            tm.gf = mt.gf
                            tm.ga = mt.ga
                            tm.gd = mt.gf - mt.ga
                            tm.pts = mt.pts
                        end
                    end
                end
            end
        end

        -- Adjuntar jornadas completas de cada liga
        for lid, lfix in pairs(mem_league_fixtures) do
            local lg = standings_by_lid[lid]
            if lg then
                table.sort(lfix, function(a, b)
                    if (a.matchday or 0) ~= (b.matchday or 0) then return (a.matchday or 0) < (b.matchday or 0) end
                    return (a.date_int or 0) < (b.date_int or 0)
                end)
                lg.fixtures = lfix
            end
        end

        for _, lg in pairs(standings_by_lid) do
            if #lg.teams >= 2 then
                table.sort(lg.teams, function(a, b)
                    if a.pts ~= b.pts then return a.pts > b.pts end
                    if a.gd ~= b.gd then return a.gd > b.gd end
                    if a.gf ~= b.gf then return a.gf > b.gf end
                    if a.pos > 0 and b.pos > 0 and a.pos ~= b.pos then return a.pos < b.pos end
                    return a.name < b.name
                end)
                for idx, tm in ipairs(lg.teams) do
                    tm.pos = idx
                end
                table.insert(standings, lg)
            end
        end
        table.sort(standings, function(a, b) return a.league_name < b.league_name end)
    end

    local comp_progress = {}
    if is_full and user_team_id and user_team_id > 0 and LE and LE.db then
        local cp_tbl = LE.db:GetTable("career_competitionprogress")
        if cp_tbl and cp_tbl.fields and cp_tbl.fields.teamid then
            local cpf = cp_tbl.fields
            local r = safe_first_record(cp_tbl)
            while r > 0 do
                local ok_t, tid = pcall(function() return tonumber(cp_tbl:GetRecordFieldValue(r, "teamid")) end)
                if ok_t and tid == user_team_id then
                    local objid = cpf.compobjid and (pcall(function() return tonumber(cp_tbl:GetRecordFieldValue(r, "compobjid")) end) and tonumber(cp_tbl:GetRecordFieldValue(r, "compobjid")) or 0) or 0
                    local season = cpf.season and (tonumber(cp_tbl:GetRecordFieldValue(r, "season")) or 1) or 1
                    local won = cpf.hasteamwon and (tonumber(cp_tbl:GetRecordFieldValue(r, "hasteamwon")) == 1) or false
                    local cname = nil
                    if objid > 0 and GetCompetitionNameByObjID then
                        local ok_cn, cn = pcall(GetCompetitionNameByObjID, objid)
                        if ok_cn and type(cn) == "string" and cn ~= "" and not cn:match("^C%d+$") then cname = cn end
                    end
                    if not cname and cpf.compshortname then
                        local ok_sn, sn = pcall(function() return tostring(cp_tbl:GetRecordFieldValue(r, "compshortname")) end)
                        if ok_sn and sn ~= "" and sn ~= "nil" then
                            local stripped = sn:match("^C(%d+)$")
                            if stripped and GetCompetitionNameByID then
                                local ok_cn, cn = pcall(GetCompetitionNameByID, tonumber(stripped))
                                if ok_cn and type(cn) == "string" and cn ~= "" then cname = cn end
                            end
                            if not cname then cname = sn end
                        end
                    end
                    if cname then
                        table.insert(comp_progress, {
                            season = season,
                            comp_name = cname,
                            won_trophy = won,
                        })
                    end
                end
                r = cp_tbl:GetNextValidRecord()
            end
        end
    end

    local transfer_history = {}
    local ok_th, err_th = pcall(function()
        if not is_full then return end
        if not (MEMORY and GetManagerObjByTypeId) then return end
        local mgr_id = ENUM_FCEGameModesFCECareerModeTransferManager or 127
        local ok_tm, transfer_mgr = pcall(GetManagerObjByTypeId, mgr_id)
        if not ok_tm or not transfer_mgr or transfer_mgr <= 0x10000 then return end
        local ptr1 = MEMORY:ReadPointer(transfer_mgr + 0x1DB0)
        if not ptr1 or ptr1 <= 0x10000 then return end
        local neg_storage = MEMORY:ReadPointer(ptr1 + 0x8)
        if not neg_storage or neg_storage <= 0x10000 then return end

        local function valid_ptr(p)
            return type(p) == "number" and p > 0x10000 and p < 0x7FFFFFFFFFFF
        end

        local function valid_vec(off, obj_size)
            local vec = MEMORY:ReadPointer(neg_storage + off)
            if not valid_ptr(vec) then return nil, nil end
            local mBegin = MEMORY:ReadPointer(vec + 0x0)
            local mEnd = MEMORY:ReadPointer(vec + 0x8)
            if not valid_ptr(mBegin) or not valid_ptr(mEnd) or mEnd <= mBegin then return nil, nil end
            if (mEnd - mBegin) > (obj_size * 2500) then return nil, nil end
            if ((mEnd - mBegin) % obj_size) ~= 0 then return nil, nil end
            return mBegin, mEnd
        end

        local club_fees = {}
        -- AI club transfers (0x8, size 0xB8)
        do
            local obj_size = 0xB8
            local cur, mEnd = valid_vec(0x8, obj_size)
            while cur and cur < mEnd do
                local pid = (MEMORY:ReadInt(cur + 0x0) or 0)
                local bt = (MEMORY:ReadInt(cur + 0x4) or 0)
                local st = (MEMORY:ReadInt(cur + 0x8) or 0)
                if pid > 0 and bt > 0 and st > 0 then
                    local sa = (MEMORY:ReadBool(cur + 0x6E) or false)
                    local ba = (MEMORY:ReadBool(cur + 0x6F) or false)
                    if sa or ba then
                        local fee = 0
                        if sa then
                            local p_off = MEMORY:ReadPointer(cur + 0x28)
                            if p_off and p_off > 0x10000 then fee = (MEMORY:ReadInt(p_off - 0xC) or 0) end
                        else
                            local p_req = MEMORY:ReadPointer(cur + 0x48)
                            if p_req and p_req > 0x10000 then fee = (MEMORY:ReadInt(p_req - 0x14) or 0) end
                        end
                        club_fees[string.format("T%d-%d-%d", pid, bt, st)] = math.max(0, fee or 0)
                    end
                end
                cur = cur + obj_size
            end
        end

        -- User club transfers (0x28, size 0xA0)
        do
            local obj_size = 0xA0
            local cur, mEnd = valid_vec(0x28, obj_size)
            while cur and cur < mEnd do
                local pid = (MEMORY:ReadInt(cur + 0x0) or 0)
                local bt = (MEMORY:ReadInt(cur + 0x4) or 0)
                local st = (MEMORY:ReadInt(cur + 0x8) or 0)
                if pid > 0 and bt > 0 and st > 0 then
                    local aBegin = MEMORY:ReadPointer(cur + 0x58)
                    local aEnd = MEMORY:ReadPointer(cur + 0x60)
                    if valid_ptr(aBegin) and valid_ptr(aEnd) and aEnd > aBegin and (aEnd - aBegin) >= 0xC and (aEnd - aBegin) <= 0x2000 then
                        local la = (MEMORY:ReadChar(aEnd - 0xC + 0x8) or 0)
                        if la == 0 or la == 4 then
                            local ptr_arr = (la == 0) and MEMORY:ReadPointer(cur + 0x20) or MEMORY:ReadPointer(cur + 0x40)
                            local fee = valid_ptr(ptr_arr) and MEMORY:ReadInt(ptr_arr - 0x28 + 0xC) or 0
                            club_fees[string.format("T%d-%d-%d", pid, bt, st)] = math.max(0, fee or 0)
                        end
                    end
                end
                cur = cur + obj_size
            end
        end

        local raw_items = {}
        local function add_item(key, pid, bt, st, date_int, ttype)
            if not raw_items[key] then
                raw_items[key] = {
                    playerid = pid,
                    buying_team = bt,
                    selling_team = st,
                    date_int = date_int or 0,
                    transfer_type = ttype,
                }
            end
        end

        -- AI player transfers (0x10, 0xA8) and exchanges (0x40, 0xA8)
        for _, vec_off in ipairs({ 0x10, 0x40 }) do
            local obj_size = 0xA8
            local cur, mEnd = valid_vec(vec_off, obj_size)
            while cur and cur < mEnd do
                local pid = (MEMORY:ReadInt(cur + 0x0) or 0)
                local bt = (MEMORY:ReadInt(cur + 0x4) or 0)
                local st = (MEMORY:ReadInt(cur + 0x8) or 0)
                if pid > 0 and bt > 0 and st > 0 and (MEMORY:ReadBool(cur + 0x67) or false) then
                    local idx = (MEMORY:ReadChar(cur + 0x6B) or 0)
                    local adj = (vec_off == 0x40) and (idx - 1) or idx
                    local d = (adj >= 0 and adj < 12) and (MEMORY:ReadInt(cur + 0x6C + (0xC * adj) or 0)) or 0
                    add_item(string.format("T%d-%d-%d", pid, bt, st), pid, bt, st, d, "transfer")
                end
                cur = cur + obj_size
            end
        end

        -- User player transfers (0x38, 0x98) and exchanges (0x48, 0x98)
        for _, vec_off in ipairs({ 0x38, 0x48 }) do
            local obj_size = 0x98
            local cur, mEnd = valid_vec(vec_off, obj_size)
            while cur and cur < mEnd do
                local pid = (MEMORY:ReadInt(cur + 0x0) or 0)
                local bt = (MEMORY:ReadInt(cur + 0x4) or 0)
                local st = (MEMORY:ReadInt(cur + 0x8) or 0)
                if pid > 0 and bt > 0 and st > 0 then
                    local aBegin = MEMORY:ReadPointer(cur + 0x50)
                    local aEnd = MEMORY:ReadPointer(cur + 0x58)
                    if valid_ptr(aBegin) and valid_ptr(aEnd) and aEnd > aBegin and (aEnd - aBegin) >= 0xC and (aEnd - aBegin) <= 0x2000 then
                        local la = (MEMORY:ReadChar(aEnd - 0xC + 0x8) or 0)
                        if la == 0 or la == 4 then
                            local d = (MEMORY:ReadInt(aEnd - 0xC + 0x0) or 0)
                            add_item(string.format("T%d-%d-%d", pid, bt, st), pid, bt, st, d, "transfer")
                        end
                    end
                end
                cur = cur + obj_size
            end
        end

        -- AI player loans (0x20, 0x98)
        do
            local obj_size = 0x98
            local cur, mEnd = valid_vec(0x20, obj_size)
            while cur and cur < mEnd do
                local pid = (MEMORY:ReadInt(cur + 0x0) or 0)
                local bt = (MEMORY:ReadInt(cur + 0x4) or 0)
                local st = (MEMORY:ReadInt(cur + 0x8) or 0)
                if pid > 0 and bt > 0 and st > 0 and (MEMORY:ReadBool(cur + 0x52) or false) then
                    local idx = (MEMORY:ReadChar(cur + 0x57) or 0)
                    local d = (idx >= 1 and idx < 12) and (MEMORY:ReadInt(cur + 0x58 + (0xC * (idx - 1) or 0))) or 0
                    add_item(string.format("L%d-%d-%d", pid, bt, st), pid, bt, st, d, "loan")
                end
                cur = cur + obj_size
            end
        end

        local function format_ea_date(di)
            if not di or di < 19000101 then return "" end
            local y = math.floor(di / 10000)
            local m = math.floor((di % 10000) / 100)
            local d = di % 100
            return string.format("%d/%d/%d", d, m, y)
        end

        local function resolve_tname(tid)
            if not tid or tid <= 0 then return "Agente libre" end
            if GetTeamName then
                local ok_tn, tn = pcall(GetTeamName, tid)
                if ok_tn and type(tn) == "string" and tn ~= "" then return tn end
            end
            return "Club #" .. tostring(tid)
        end

        for key, item in pairs(raw_items) do
            local pname = (GetPlayerName and pcall(GetPlayerName, item.playerid)) and GetPlayerName(item.playerid) or ("Jugador #" .. tostring(item.playerid))
            table.insert(transfer_history, {
                ea_player_id = item.playerid,
                player_name = pname,
                from_team_id = item.selling_team,
                from_team_name = resolve_tname(item.selling_team),
                to_team_id = item.buying_team,
                to_team_name = resolve_tname(item.buying_team),
                fee = club_fees[key] or 0,
                transfer_type = item.transfer_type,
                in_game_date = format_ea_date(item.date_int),
                date_int = item.date_int,
            })
        end
        table.sort(transfer_history, function(a, b) return (a.date_int or 0) > (b.date_int or 0) end)
    end)
    if not ok_th then
        log("Error leyendo transfer_history en memoria: " .. tostring(err_th))
    end

    local all_player_stats = {}
    if all_players_agg then
        for _, item in pairs(all_players_agg) do
            local avg_r = (item.apps > 0 and item.rating_sum > 0)
                and (math.floor((item.rating_sum / item.apps) * 100 + 0.5) / 100)
                or 0
            table.insert(all_player_stats, {
                ea_player_id = item.ea_player_id,
                player_name = item.player_name,
                ea_team_id = item.ea_team_id,
                team_name = item.team_name,
                apps = item.apps,
                goals = item.goals,
                assists = item.assists,
                clean_sheets = item.clean_sheets,
                yellow_cards = item.yellow_cards,
                red_cards = item.red_cards,
                avg_rating = avg_r,
            })
        end
    end

    -- Solo exportar player_links (24k registros) en sync completo o tras traspasos
    local now_clock = (os and type(os.clock) == "function") and os.clock() or 0
    local force_links = is_full and (
        trigger_event == "ENTERED_HUB_FIRST_TIME"
        or trigger_event == "ui_command"
        or trigger_event == "sync_state"
        or trigger_event == "autorun_init"
        or trigger_event == "transfer_player"
        or trigger_event == "sell_player"
        or trigger_event == "loan_player"
        or trigger_event == "manual"
        or (not TOUCHLINE_LAST_LINKS_CLOCK or (now_clock - TOUCHLINE_LAST_LINKS_CLOCK) >= 120)
    )
    local player_links = nil
    if force_links and LE and LE.db then
        TOUCHLINE_LAST_LINKS_CLOCK = now_clock
        player_links = {}
        local tpl_all = LE.db:GetTable("teamplayerlinks")
        if tpl_all and tpl_all.fields and tpl_all.fields.playerid and tpl_all.fields.teamid then
            local has_jersey = tpl_all.fields.jerseynumber ~= nil
            local get_val = tpl_all.GetRecordFieldValue
            local seen_pid = {} -- pid -> índice en player_links
            local r = safe_first_record(tpl_all)
            while r > 0 do
                local ok_p, pid_raw = pcall(get_val, tpl_all, r, "playerid")
                local ok_t, tid_raw = pcall(get_val, tpl_all, r, "teamid")
                local pid = ok_p and tonumber(pid_raw) or nil
                local tid = ok_t and tonumber(tid_raw) or nil
                if pid and tid and pid > 0 then
                    -- Ignorar selecciones nacionales; 111592 = agentes libres
                    if not is_known_national_tid(tid) and not intl_teams[tid] then
                        local norm_tid = (tid == 111592) and 0 or tid
                        local jnum = 0
                        if has_jersey and norm_tid > 0 then
                            local ok_j, j_raw = pcall(get_val, tpl_all, r, "jerseynumber")
                            local j = ok_j and tonumber(j_raw) or nil
                            if j and j > 0 then jnum = j end
                        end
                        local prev_idx = seen_pid[pid]
                        if not prev_idx then
                            table.insert(player_links, {
                                ea_player_id = pid,
                                ea_team_id = norm_tid,
                                jersey = jnum,
                            })
                            seen_pid[pid] = #player_links
                        elseif player_links[prev_idx].ea_team_id == 0 and norm_tid > 0 then
                            -- Un solo link por jugador: el club manda sobre agente libre
                            player_links[prev_idx].ea_team_id = norm_tid
                            player_links[prev_idx].jersey = jnum
                        end
                    end
                end
                r = tpl_all:GetNextValidRecord()
            end
        end
    end

    local TK_FIELDS = {
        "jerseycollargeometrytype", "jerseycollarstyletype", "shortstyle",
        "numberfonttype", "jerseynamefonttype",
        "teamcolorprimr", "teamcolorprimg", "teamcolorprimb", "teamcolorprimpercent",
        "teamcolorsecr", "teamcolorsecg", "teamcolorsecb", "teamcolorsecpercent",
        "teamcolorterr", "teamcolorterg", "teamcolorterb", "teamcolortertpercent",
        "jerseynamecolorr", "jerseynamecolorg", "jerseynamecolorb",
        "jerseynameoutlinecolorr", "jerseynameoutlinecolorg", "jerseynameoutlinecolorb",
        "jerseynumbercolorprimr", "jerseynumbercolorprimg", "jerseynumbercolorprimb",
        "jerseynumbercolorsecr", "jerseynumbercolorsecg", "jerseynumbercolorsecb",
        "jerseynumbercolorterr", "jerseynumbercolorterg", "jerseynumbercolorterb",
        "shortsnumbercolorprimr", "shortsnumbercolorprimg", "shortsnumbercolorprimb",
        "shortsnumbercolorsecr", "shortsnumbercolorsecg", "shortsnumbercolorsecb",
        "shortsnumbercolorterr", "shortsnumbercolorterg", "shortsnumbercolorterb",
    }

    local function collect_team_kits(tid_target)
        local kits = {}
        local by_type = {}
        local diag = { tid_target = tid_target, tbl_exists = false, written = 0, tid_col = nil, kt_col = nil, sample = nil, matched_any = false }
        if not LE or not LE.db or not tid_target or tid_target <= 0 then return kits, diag end
        local tk_tbl = LE.db:GetTable("teamkits")
        if tk_tbl and tk_tbl.fields then
            diag.tbl_exists = true
            diag.written = tonumber(tk_tbl.written_records) or 0
            local f = tk_tbl.fields
            local tid_col = (f.teamtechid and "teamtechid") or (f.teamid and "teamid") or nil
            local kt_col = (f.teamkittypetechid and "teamkittypetechid") or (f.teamkittypeid and "teamkittypeid") or (f.kittypeid and "kittypeid") or (f.kitid and "kitid") or nil
            diag.tid_col = tid_col
            diag.kt_col = kt_col
            if not tid_col or not kt_col then
                local names = {}
                for k, _ in pairs(f) do
                    local ks = tostring(k)
                    if ks:find("kit") or ks:find("team") or ks:find("type") then
                        table.insert(names, ks)
                    end
                end
                table.sort(names)
                diag.sample_fields = names
            else
                local r = safe_first_record(tk_tbl)
                while r > 0 do
                    local ok_t, tid_raw = pcall(function() return tonumber(tk_tbl:GetRecordFieldValue(r, tid_col)) end)
                    local ok_k, kt_raw = pcall(function() return tonumber(tk_tbl:GetRecordFieldValue(r, kt_col)) end)
                    if not diag.sample then
                        diag.sample = { tid = ok_t and tid_raw or nil, kt = ok_k and kt_raw or nil }
                    end
                    if ok_t and ok_k and tid_raw == tid_target and kt_raw and kt_raw >= 0 and kt_raw <= 10 then
                        diag.matched_any = true
                        local fields = {}
                        for _, fn in ipairs(TK_FIELDS) do
                            if f[fn] then
                                local ok_v, v = pcall(function() return tonumber(tk_tbl:GetRecordFieldValue(r, fn)) end)
                                if ok_v and v ~= nil then fields[fn] = math.floor(v) end
                            end
                        end
                        local item = {
                            teamid = math.floor(tid_raw),
                            teamkittypeid = math.floor(kt_raw),
                            fields = fields,
                            has_comp_override = false,
                        }
                        by_type[item.teamkittypeid] = item
                        table.insert(kits, item)
                    end
                    r = tk_tbl:GetNextValidRecord()
                end
            end
        end
        local ck_tbl = LE.db:GetTable("competitionkits")
        if ck_tbl and ck_tbl.fields then
            local cf = ck_tbl.fields
            local tid_col = (cf.teamtechid and "teamtechid") or (cf.teamid and "teamid") or nil
            local kt_col = (cf.teamkittypetechid and "teamkittypetechid") or (cf.teamkittypeid and "teamkittypeid") or (cf.kittypeid and "kittypeid") or (cf.kitid and "kitid") or nil
            if tid_col and kt_col then
                local r = safe_first_record(ck_tbl)
                while r > 0 do
                    local ok_t, tid_raw = pcall(function() return tonumber(ck_tbl:GetRecordFieldValue(r, tid_col)) end)
                    local ok_k, kt_raw = pcall(function() return tonumber(ck_tbl:GetRecordFieldValue(r, kt_col)) end)
                    if ok_t and ok_k and tid_raw == tid_target and kt_raw and by_type[math.floor(kt_raw)] then
                        by_type[math.floor(kt_raw)].has_comp_override = true
                    end
                    r = ck_tbl:GetNextValidRecord()
                end
            end
        end
        table.sort(kits, function(a, b) return a.teamkittypeid < b.teamkittypeid end)
        return kits, diag
    end

    local function collect_team_sheets()
        local sheets = {}
        if not LE or not LE.db then return sheets end
        local function read_sheet_table(tbl_name)
            local tbl = LE.db:GetTable(tbl_name)
            if not tbl or not tbl.fields or not tbl.fields.teamid then return end
            local f = tbl.fields
            local form_col = f.formationid and "formationid" or (f.formation and "formation" or nil)
            local pid_cols = {}
            if f.playerid0 then
                for i = 0, 10 do
                    local cname = "playerid" .. tostring(i)
                    if f[cname] then table.insert(pid_cols, cname) end
                end
            elseif f.playerid1 then
                for i = 1, 11 do
                    local cname = "playerid" .. tostring(i)
                    if f[cname] then table.insert(pid_cols, cname) end
                end
            end
            if #pid_cols < 11 then return end
            local get_v = tbl.GetRecordFieldValue
            local r = safe_first_record(tbl)
            while r > 0 do
                local ok_t, tid_raw = pcall(get_v, tbl, r, "teamid")
                local tid = ok_t and tonumber(tid_raw) or 0
                if tid and tid > 0 and tid < 500000 then
                    local fid = nil
                    if form_col then
                        local ok_f, f_raw = pcall(get_v, tbl, r, form_col)
                        if ok_f then fid = tonumber(f_raw) end
                    end
                    local starters = {}
                    for _, cname in ipairs(pid_cols) do
                        local ok_p, p_raw = pcall(get_v, tbl, r, cname)
                        local pid = ok_p and tonumber(p_raw) or 0
                        if pid and pid > 0 then
                            table.insert(starters, pid)
                        end
                    end
                    if #starters >= 11 then
                        sheets[tostring(tid)] = {
                            formation_id = fid,
                            starters = starters,
                        }
                    end
                end
                r = tbl:GetNextValidRecord()
            end
        end
        pcall(read_sheet_table, "default_teamsheets")
        pcall(read_sheet_table, "cm_teamsheets")
        return sheets
    end

    local board_confidence = nil
    local manager_prestige = nil
    if LE and LE.db then
        local mi_tbl = LE.db:GetTable("career_managerinfo")
        if mi_tbl and mi_tbl.fields then
            local mr = safe_first_record(mi_tbl)
            if mr > 0 then
                local mf = mi_tbl.fields
                local bc_col = (mf.boardconfidence and "boardconfidence")
                    or (mf.confidence and "confidence")
                    or (mf.boardrating and "boardrating")
                    or (mf.manager_rating and "manager_rating")
                    or nil
                local mp_col = (mf.managerprestige and "managerprestige")
                    or (mf.prestige and "prestige")
                    or (mf.reputation and "reputation")
                    or nil
                if bc_col then
                    local ok_bc, v_bc = pcall(mi_tbl.GetRecordFieldValue, mi_tbl, mr, bc_col)
                    if ok_bc and tonumber(v_bc) then board_confidence = tonumber(v_bc) end
                end
                if mp_col then
                    local ok_mp, v_mp = pcall(mi_tbl.GetRecordFieldValue, mi_tbl, mr, mp_col)
                    if ok_mp and tonumber(v_mp) then manager_prestige = tonumber(v_mp) end
                end
            end
        end
    end
    local payload = {
        schema_version = 2,
        in_cm = true,
        partial = not is_full,
        user_team_id = user_team_id,
        user_team_name = user_team_name,
        user_league_id = user_league_id,
        is_national_team = is_national_team,
        transfer_budget = transfer_budget,
        board_confidence = board_confidence,
        manager_prestige = manager_prestige,
        career_date = cdate,
        trigger_event = trigger_event or "manual",
        updated_at = safe_time(),
        squad = squad,
        fixtures = fixtures,
        matchups = matchups,
    }
    if is_full then
        payload.standings = standings
        payload.comp_progress = comp_progress
        payload.transfer_history = transfer_history
        payload.all_player_stats = all_player_stats
        payload.player_links = player_links
        payload.youth_academy = collect_youth_academy(cdate)
        payload.youth_scouts = collect_youth_scouts()
        payload.youth_missions = collect_youth_missions()
        payload.player_awards = collect_player_awards()
        payload.team_sheets = collect_team_sheets()
        local tk_list, tk_diag = collect_team_kits(user_team_id)
        payload.team_kits = tk_list
        payload.team_kits_diag = tk_diag
    end
    -- Guardar calendario en memoria para que export_match_result identifique siempre al rival real
    -- (Se omite HTTP:send síncrono dentro de post__CareerModeEvent para no bloquear ni colgar FC25.exe)
    if type(fixtures) == "table" and #fixtures > 0 then
        TOUCHLINE_LAST_FIXTURES = fixtures
    end
    local ok_w, err_w = write_json_atomic(STATE_FILE, payload)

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

    local user_team_name = nil
    if user_team_id and GetTeamName then
        local ok_tn, tn = pcall(GetTeamName, user_team_id)
        if ok_tn then user_team_name = tn end
    end

    local cdate = get_current_cdate()
    local cur_date_int = 0
    if cdate and cdate.year and cdate.month and cdate.day then
        local cy, cm, cd = tonumber(cdate.year), tonumber(cdate.month), tonumber(cdate.day)
        if cy and cm and cd then
            cur_date_int = cy * 10000 + cm * 100 + cd
        end
    end

    local team_pids = {}
    if user_team_id and GetPlayerIDSForTeam then
        local ok_ids, res = pcall(GetPlayerIDSForTeam, user_team_id)
        if ok_ids and type(res) == "table" then
            team_pids = res
        end
    end

    -- Detectar rival del partido actual/inminente usando TOUCHLINE_LAST_FIXTURES (caché de export_career_state)
    local opp_team_id = nil
    local fx_source = TOUCHLINE_LAST_FIXTURES
    if (type(fx_source) ~= "table" or #fx_source == 0) and ok_json and json then
        local raw_st = read_file(STATE_FILE)
        if raw_st and raw_st ~= "" then
            local ok_st, dec_st = pcall(json.decode, raw_st)
            if ok_st and type(dec_st) == "table" and type(dec_st.fixtures) == "table" then
                fx_source = dec_st.fixtures
            end
        end
    end
    if user_team_id and cur_date_int > 0 and type(fx_source) == "table" then
        local best_diff = 999999
        for _, fx in ipairs(fx_source) do
            local fd = (tonumber(fx.year) or 0) * 10000 + (tonumber(fx.month) or 0) * 100 + (tonumber(fx.day) or 0)
            local diff = math.abs(fd - cur_date_int)
            if fd > 0 and diff <= 4 and diff < best_diff then
                local hid, aid = tonumber(fx.home_team_id), tonumber(fx.away_team_id)
                if hid == user_team_id and aid and aid > 0 then
                    opp_team_id = aid
                    best_diff = diff
                elseif aid == user_team_id and hid and hid > 0 then
                    opp_team_id = hid
                    best_diff = diff
                end
            end
        end
    end

    local player_stats = {}
    local opp_player_stats = {}
    local player_names = {}
    if GetPlayersStats then
        local ok_s, all_stats = pcall(GetPlayersStats)
        if ok_s and type(all_stats) == "table" then
            for _, st in ipairs(all_stats) do
                local st_tid = tonumber(st.teamid)
                local is_user = not user_team_id or st_tid == user_team_id
                local is_opp = opp_team_id and opp_team_id > 0 and st_tid == opp_team_id
                if is_user then
                    table.insert(player_stats, st)
                elseif is_opp then
                    table.insert(opp_player_stats, st)
                end
                if is_user or is_opp then
                    local pid = tonumber(st.playerid)
                    if pid and GetPlayerName and not player_names[tostring(pid)] then
                        local ok_n, pn = pcall(GetPlayerName, pid)
                        if ok_n and type(pn) == "string" and pn ~= "" then
                            player_names[tostring(pid)] = pn
                        end
                    end
                end
            end
        end
    end

    local comp_names_raw = resolve_comp_names_map()
    local comp_names = {}
    for cid, cname in pairs(comp_names_raw) do
        comp_names[tostring(cid)] = cname
    end
    for _, st in ipairs(player_stats) do
        local cid = tonumber(st.compobjid or st.tournamentid or st.competitionid or st.compid or st.leagueid)
        if cid and cid > 0 and not comp_names[tostring(cid)] then
            local cn = nil
            if GetCompetitionNameByObjID then
                local ok_cn, v = pcall(GetCompetitionNameByObjID, cid)
                if ok_cn and type(v) == "string" and v ~= "" and not v:match("^C%d+$") then cn = v end
            end
            if not cn and GetCompetitionNameByID then
                local ok_cn, v = pcall(GetCompetitionNameByID, cid)
                if ok_cn and type(v) == "string" and v ~= "" and not v:match("^C%d+$") then cn = v end
            end
            if cn then comp_names[tostring(cid)] = cn end
        end
    end

    local match_minutes = {}
    local max_pmrh_date = 0
    if LE and LE.db then
        local pmrh_tbl = LE.db:GetTable("career_playermatchratinghistory")
        if pmrh_tbl and pmrh_tbl.fields and pmrh_tbl.fields.playerid and pmrh_tbl.fields.minsplayed then
            local has_date = pmrh_tbl.fields.date ~= nil
            local has_rating = pmrh_tbl.fields.rating ~= nil
            local has_pos = pmrh_tbl.fields.position ~= nil
            local get_m = pmrh_tbl.GetRecordFieldValue
            local all_rows = {}
            local r = safe_first_record(pmrh_tbl)
            while r > 0 do
                local ok_p, pid_raw = pcall(get_m, pmrh_tbl, r, "playerid")
                local pid = ok_p and tonumber(pid_raw) or nil
                if pid and (not next(team_pids) or team_pids[pid]) then
                    local ok_mp, mp_raw = pcall(get_m, pmrh_tbl, r, "minsplayed")
                    local mp = ok_mp and tonumber(mp_raw) or 0
                    local d_int = 0
                    if has_date then
                        local ok_d, d_raw = pcall(get_m, pmrh_tbl, r, "date")
                        d_int = (ok_d and tonumber(d_raw)) or 0
                    end
                    local rat = nil
                    if has_rating then
                        local ok_r, r_raw = pcall(get_m, pmrh_tbl, r, "rating")
                        if ok_r then rat = tonumber(r_raw) end
                    end
                    local pos = nil
                    if has_pos then
                        local ok_pos, pos_raw = pcall(get_m, pmrh_tbl, r, "position")
                        if ok_pos then pos = tonumber(pos_raw) end
                    end
                    if mp and mp > 0 then
                        if d_int > max_pmrh_date then max_pmrh_date = d_int end
                        table.insert(all_rows, {
                            playerid = pid,
                            date_int = d_int,
                            minsplayed = mp,
                            rating = rat,
                            position = pos,
                        })
                    end
                end
                r = pmrh_tbl:GetNextValidRecord()
            end
            local target_d = (cur_date_int > 0 and max_pmrh_date == cur_date_int) and cur_date_int or max_pmrh_date
            for _, row in ipairs(all_rows) do
                if target_d == 0 or row.date_int == target_d then
                    table.insert(match_minutes, row)
                    local k = tostring(row.playerid)
                    if GetPlayerName and not player_names[k] then
                        local ok_n, pn = pcall(GetPlayerName, row.playerid)
                        if ok_n and type(pn) == "string" and pn ~= "" then
                            player_names[k] = pn
                        end
                    end
                end
            end
        end
    end

    local ok_w = write_json_atomic(MATCH_RESULT_FILE, {
        schema_version = 2,
        source = "cm",
        trigger_event = trigger_event or "USER_MATCH_COMPLETED",
        user_team_id = user_team_id,
        user_team_name = user_team_name,
        opp_team_id = opp_team_id,
        career_date = cdate,
        updated_at = safe_time(),
        comp_names = comp_names,
        player_names = player_names,
        match_minutes = match_minutes,
        player_stats = player_stats,
        opp_player_stats = opp_player_stats,
    })
    if ok_w then
        log(string.format("Match result exportado (%d stats, %d rival, %d mins)", #player_stats, #opp_player_stats, #match_minutes))
    end
    return ok_w
end

local function apply_injury_gameplay_params(freq_scale, sev_scale)
    freq_scale = clamp_num(freq_scale, 0, 3) or 1
    sev_scale = clamp_num(sev_scale, 0, 3) or 1
    if not (GameplayAttribulatorSetFloat and GameplayAttribulatorGetVarType and ok_json and json) then
        return false, "GameplayAttribulator no disponible"
    end
    local defaults_file = BRIDGE_DIR .. "\\probes\\injury_attrib_defaults.json"
    local attrib_dump = BRIDGE_DIR .. "\\probes\\gameplayattribdb.json"
    local defaults = nil

    local raw_def = read_file(defaults_file)
    if raw_def and raw_def ~= "" then
        local ok_d, parsed_d = pcall(json.decode, raw_def)
        if ok_d and type(parsed_d) == "table" and #parsed_d > 0 then
            defaults = parsed_d
        end
    end

    if not defaults and GameplayAttribulatorSaveToFile then
        pcall(GameplayAttribulatorSaveToFile, attrib_dump)
        local raw_db = read_file(attrib_dump)
        if raw_db and raw_db ~= "" then
            local ok_db, parsed_db = pcall(json.decode, raw_db)
            if ok_db and type(parsed_db) == "table" then
                defaults = {}
                local function walk_attrib(node, prefix)
                    if type(node) ~= "table" then return end
                    for k, v in pairs(node) do
                        local key_s = tostring(k)
                        local full = (prefix == "" and key_s) or (prefix .. "/" .. key_s)
                        if type(v) == "table" then
                            walk_attrib(v, full)
                        elseif type(v) == "number" then
                            local low = string.lower(full)
                            if string.find(low, "injur", 1, true) then
                                local ok_vt, vt = pcall(GameplayAttribulatorGetVarType, full)
                                if ok_vt and (vt == "float" or vt == "__int32" or vt == "int") then
                                    table.insert(defaults, {
                                        path = full,
                                        vtype = tostring(vt),
                                        default_val = v,
                                    })
                                end
                            end
                        end
                    end
                end
                walk_attrib(parsed_db, "")
                if #defaults > 0 then
                    write_json_atomic(defaults_file, defaults)
                end
            end
        end
    end

    if defaults and #defaults > 0 then
        local updated = 0
        for _, item in ipairs(defaults) do
            local low = string.lower(tostring(item.path))
            local target = tonumber(item.default_val)
            if target then
                if string.find(low, "sever", 1, true)
                    or string.find(low, "dur", 1, true)
                    or string.find(low, "time", 1, true)
                    or string.find(low, "day", 1, true) then
                    target = target * sev_scale
                elseif string.find(low, "freq", 1, true)
                    or string.find(low, "chance", 1, true)
                    or string.find(low, "prob", 1, true)
                    or string.find(low, "rate", 1, true) then
                    target = target * freq_scale
                else
                    target = nil
                end
                if target and target >= 0 then
                    if item.vtype == "float" then
                        local ok_s = pcall(GameplayAttribulatorSetFloat, item.path, target)
                        if ok_s then updated = updated + 1 end
                    elseif GameplayAttribulatorSetInt then
                        local ok_s = pcall(GameplayAttribulatorSetInt, item.path, math.floor(target + 0.5))
                        if ok_s then updated = updated + 1 end
                    end
                end
            end
        end
        if updated > 0 then
            return true, "Motor de lesiones actualizado (" .. tostring(updated) .. " parámetros)"
        end
        return false, "Sin parámetros ajustables de lesiones"
    end
    return false, "No se encontraron rutas de lesiones en GameplayAttribulator"
end

-- Aplica el perfil activo del Touchline Engine & Gameplay Mod (`gameplay_mod_active.json`)
-- sobre `GameplayAttribulator` en caliente (IA rival contextual, física de balón, ritmo y porteros),
-- cacheando siempre los valores de fábrica de EA FC 25 para poder restaurar Vanilla al 100 %.
local function apply_touchline_gameplay_mod(allow_dump)
    if not (GameplayAttribulatorSetFloat and GameplayAttribulatorGetVarType and ok_json and json) then
        return false, "GameplayAttribulator no disponible"
    end
    local raw_prof = read_file(GAMEPLAY_MOD_FILE)
    if not raw_prof or raw_prof == "" then
        return false, "Sin perfil gameplay_mod_active.json"
    end
    local ok_p, prof = pcall(json.decode, raw_prof)
    if not ok_p or type(prof) ~= "table" then
        return false, "gameplay_mod_active.json inválido"
    end

    local catalog = nil
    local raw_cat = read_file(GAMEPLAY_CATALOG_FILE)
    if raw_cat and raw_cat ~= "" then
        local ok_c, parsed_c = pcall(json.decode, raw_cat)
        if ok_c and type(parsed_c) == "table" and #parsed_c > 0 then
            catalog = parsed_c
        end
    end

    if not catalog and allow_dump and GameplayAttribulatorSaveToFile then
        local attrib_dump = BRIDGE_DIR .. "\\probes\\gameplayattribdb.json"
        local raw_db = read_file(attrib_dump)
        if not raw_db or raw_db == "" then
            pcall(GameplayAttribulatorSaveToFile, attrib_dump)
            raw_db = read_file(attrib_dump)
        end
        if raw_db and raw_db ~= "" then
            local ok_db, parsed_db = pcall(json.decode, raw_db)
            if ok_db and type(parsed_db) == "table" then
                catalog = {}
                local TARGET_GROUPS = {
                    "gp_cpuai", "gp_defense", "gp_goalkeeper",
                    "gp_actor_movement", "gp_physics_soccerball", "gp_kickcommon",
                }
                local function matches_target_group(low_path)
                    for _, g in ipairs(TARGET_GROUPS) do
                        if string.find(low_path, g, 1, true) then return true end
                    end
                    return false
                end
                local function walk_gp(node, prefix)
                    if type(node) ~= "table" then return end
                    for k, v in pairs(node) do
                        local key_s = tostring(k)
                        local full = (prefix == "" and key_s) or (prefix .. "/" .. key_s)
                        if type(v) == "table" then
                            walk_gp(v, full)
                        elseif type(v) == "number" and v > 0 then
                            local low = string.lower(full)
                            if matches_target_group(low) then
                                local ok_vt, vt = pcall(GameplayAttribulatorGetVarType, full)
                                if ok_vt and (vt == "float" or vt == "__int32" or vt == "int") then
                                    table.insert(catalog, {
                                        path = full,
                                        low_path = low,
                                        vtype = tostring(vt),
                                        default_val = v,
                                    })
                                end
                            end
                        end
                    end
                end
                walk_gp(parsed_db, "")
                if #catalog > 0 then
                    write_json_atomic(GAMEPLAY_CATALOG_FILE, catalog)
                end
            end
        end
    end

    if not catalog or #catalog == 0 then
        return false, "Catálogo GameplayAttribulator pendiente de volcar"
    end

    -- Si el usuario desactivó el mod o eligió Vanilla, restaurar todos los valores de fábrica
    if prof.restore_vanilla == true or prof.enabled == false then
        local restored = 0
        for _, item in ipairs(catalog) do
            if type(item) == "table" and item.path and type(item.default_val) == "number" then
                if item.vtype == "float" then
                    if pcall(GameplayAttribulatorSetFloat, item.path, item.default_val) then
                        restored = restored + 1
                    end
                elseif GameplayAttribulatorSetInt then
                    if pcall(GameplayAttribulatorSetInt, item.path, math.floor(item.default_val + 0.5)) then
                        restored = restored + 1
                    end
                end
            end
        end
        return true, string.format("Gameplay restaurado a EA Original (%d variables)", restored)
    end

    local rules = type(prof.attribulator_rules) == "table" and prof.attribulator_rules or {}
    if #rules == 0 then
        return false, "Sin reglas activas en el perfil de gameplay"
    end

    local touched = 0
    for _, item in ipairs(catalog) do
        if type(item) == "table" and item.path and type(item.default_val) == "number" then
            local lp = item.low_path or string.lower(item.path)
            local mult = nil
            local lo_c, hi_c = 0.001, 1000.0
            for _, rule in ipairs(rules) do
                if type(rule) == "table" and type(rule.group_contains) == "string" and string.find(lp, rule.group_contains, 1, true) then
                    if type(rule.key_any_of) == "table" then
                        for _, kw in ipairs(rule.key_any_of) do
                            if type(kw) == "string" and string.find(lp, kw, 1, true) then
                                mult = tonumber(rule.multiplier)
                                lo_c = tonumber(rule.min_clamp) or lo_c
                                hi_c = tonumber(rule.max_clamp) or hi_c
                                break
                            end
                        end
                    end
                end
                if mult then break end
            end
            if mult and mult > 0 then
                local target = clamp_num(item.default_val * mult, lo_c, hi_c)
                if target then
                    if item.vtype == "float" then
                        if pcall(GameplayAttribulatorSetFloat, item.path, target) then
                            touched = touched + 1
                        end
                    elseif GameplayAttribulatorSetInt then
                        if pcall(GameplayAttribulatorSetInt, item.path, math.floor(target + 0.5)) then
                            touched = touched + 1
                        end
                    end
                end
            end
        end
    end

    return true, string.format(
        "Gameplay Mod aplicado (%s · %d variables ajustadas en caliente)",
        tostring(prof.preset_label or "Touchline"),
        touched
    )
end

local function execute_single_command(cmd)
    if type(cmd) ~= "table" or not cmd.action then return end

    local ok_exec = false
    local msg = "Acción desconocida: " .. tostring(cmd.action)

    if cmd.action == "sync_state" then
        ok_exec = export_career_state("ui_command", true)
        msg = ok_exec and "Estado sincronizado con Touchline FC" or "Error al sincronizar"
    elseif cmd.action == "set_budget" then
        local amount = cmd.payload and tonumber(cmd.payload.amount)
        if amount and amount >= 0 and SetUserTransferBudget and IsInCM and IsInCM() then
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
            if ok_f and clamped >= 80 and ok_json and json then
                local raw_inj = read_file(ACTIVE_INJURIES_FILE)
                if raw_inj and raw_inj ~= "" then
                    local ok_i, parsed_i = pcall(json.decode, raw_inj)
                    if ok_i and type(parsed_i) == "table" then
                        local filtered = {}
                        for _, entry in ipairs(parsed_i) do
                            local epid = (type(entry) == "table") and tonumber(entry.ea_player_id or entry.id) or tonumber(entry)
                            if epid and epid ~= pid then
                                if type(entry) == "table" then table.insert(filtered, entry) end
                            end
                        end
                        write_json_atomic(ACTIVE_INJURIES_FILE, filtered)
                    end
                end
            end
            ok_exec = ok_f
            msg = ok_f and ("Fitness actualizado a " .. tostring(clamped)) or tostring(err_f)
            if ok_f then pcall(export_career_state, "set_fitness") end
        else
            msg = "Requiere estar en Modo Carrera y jugador/fitness válidos"
        end
    elseif cmd.action == "set_fitness_batch" then
        local updates = cmd.payload and cmd.payload.updates
        local active_list = cmd.payload and cmd.payload.active_injuries
        if type(updates) == "table" and SetPlayerFitness and IsInCM and IsInCM() then
            local dedup = {}
            for _, item in ipairs(updates) do
                local pid = (type(item) == "table") and tonumber(item.ea_player_id) or nil
                local val = (type(item) == "table") and tonumber(item.fitness) or nil
                if pid and val then
                    dedup[pid] = val
                end
            end
            local count = 0
            for pid, val in pairs(dedup) do
                local clamped = math.max(5, math.min(95, math.floor(val)))
                local ok_f = pcall(SetPlayerFitness, pid, clamped)
                if ok_f then
                    count = count + 1
                end
            end

            if ok_json and json then
                if type(active_list) == "table" then
                    -- Lista autoritativa completa desde Touchline FC: elimina automáticamente cualquier jugador ya recuperado
                    local list_out = {}
                    for _, entry in ipairs(active_list) do
                        if type(entry) == "table" then
                            local epid = tonumber(entry.ea_player_id or entry.id)
                            local efit = tonumber(entry.fitness)
                            -- Sin fitness no se inventa un 5; >=80 = recuperado, sale de la lista
                            if epid and epid > 0 and efit and efit < 80 then
                                table.insert(list_out, {
                                    ea_player_id = epid,
                                    fitness = math.max(5, math.min(95, math.floor(efit))),
                                    return_date_int = tonumber(entry.return_date_int) or nil,
                                })
                            end
                        end
                    end
                    write_json_atomic(ACTIVE_INJURIES_FILE, list_out)
                else
                    local inj_map = {}
                    local raw_inj = read_file(ACTIVE_INJURIES_FILE)
                    if raw_inj and raw_inj ~= "" then
                        local ok_i, parsed_i = pcall(json.decode, raw_inj)
                        if ok_i and type(parsed_i) == "table" then
                            for _, entry in ipairs(parsed_i) do
                                if type(entry) == "table" then
                                    local epid = tonumber(entry.ea_player_id or entry.id)
                                    local efit = tonumber(entry.fitness)
                                    if epid and efit and efit < 80 then inj_map[epid] = efit end
                                end
                            end
                        end
                    end
                    for pid, val in pairs(dedup) do
                        local clamped = math.max(5, math.min(95, math.floor(val)))
                        if clamped < 80 then
                            inj_map[pid] = clamped
                        else
                            inj_map[pid] = nil
                        end
                    end
                    local list_out = {}
                    for k, v in pairs(inj_map) do
                        if v then table.insert(list_out, { ea_player_id = k, fitness = v }) end
                    end
                    write_json_atomic(ACTIVE_INJURIES_FILE, list_out)
                end
            end

            ok_exec = count > 0 or type(active_list) == "table"
            msg = ok_exec and ("Fitness actualizado en " .. tostring(count) .. " jugador(es)") or "Sin cambios de fitness"
            if ok_exec then pcall(export_career_state, "set_fitness_batch") end
        else
            msg = "Requiere estar en Modo Carrera y lista válida"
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
        local function safe_set_int_field(tbl, rec, fname, raw_val)
            if not (tbl and rec and rec > 0 and fname and raw_val) then return false end
            local f = tbl.fields and tbl.fields[fname]
            if not f then return false end
            local v = math.floor(raw_val)
            if f.fld_desc and f.fld_desc.min ~= nil and f.fld_desc.depth and f.fld_desc.depth > 0 and f.fld_desc.depth < 31 then
                local min_v = tonumber(f.fld_desc.min) or 0
                local max_v = min_v + (1 << f.fld_desc.depth) - 1
                if v < min_v then v = min_v end
                if v > max_v then v = max_v end
            end
            local ok_w = pcall(function() tbl:SetRecordFieldValue(rec, fname, v) end)
            return ok_w
        end

        if pid and new_year and LE and LE.db and IsInCM and IsInCM() then
            local players_tbl = LE.db:GetTable("players")
            if players_tbl then
                local r = safe_first_record(players_tbl)
                while r > 0 do
                    local ok_p, cur_pid = pcall(function() return tonumber(players_tbl:GetRecordFieldValue(r, "playerid")) end)
                    if ok_p and cur_pid == pid then
                        local ok_set = safe_set_int_field(players_tbl, r, "contractvaliduntil", new_year)
                        ok_exec = ok_set
                        msg = ok_set and ("Contrato renovado hasta " .. tostring(math.floor(new_year))) or "Error al renovar"
                        break
                    end
                    r = players_tbl:GetNextValidRecord()
                end
            end
            if ok_exec and (new_wage or (new_rc and new_rc >= 0)) then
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
                                safe_set_int_field(cpc_tbl, r, "wage", new_wage)
                            end
                            if new_rc and new_rc >= 0 and f_rc then
                                safe_set_int_field(cpc_tbl, r, f_rc, new_rc)
                            end
                            break
                        end
                        r = cpc_tbl:GetNextValidRecord()
                    end
                end
            end
            if ok_exec and new_rc and new_rc > 0 then
                -- La cláusula vive en PlayerContractManager: actualizar la entrada existente del jugador
                pcall(function()
                    local s, e = rlc_manager_range()
                    if not s then return end
                    local a = s
                    while a < e do
                        if MEMORY:ReadInt(a) == pid then
                            MEMORY:WriteInt(a + 8, math.min(2000000000, math.floor(new_rc)))
                            msg = msg .. " · cláusula " .. tostring(math.floor(new_rc))
                            break
                        end
                        a = a + 12
                    end
                end)
            end
            if ok_exec then pcall(export_career_state, "renew_contract") end
        else
            msg = (not (IsInCM and IsInCM())) and "Requiere estar en Modo Carrera para renovar" or "Datos de renovación inválidos"
        end
    elseif cmd.action == "move_to_b_team" then
        local pid = cmd.payload and tonumber(cmd.payload.ea_player_id)
        local b_tid = (cmd.payload and tonumber(cmd.payload.to_team_id)) or 112264
        local from_tid = (cmd.payload and tonumber(cmd.payload.from_team_id)) or 0
        local wage = math.max(0, (cmd.payload and tonumber(cmd.payload.wage)) or 1500)
        if pid and pid > 0 and b_tid > 0 and TransferPlayer and IsInCM and IsInCM() then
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
                if type(u) == "table" then
                    local pid = tonumber(u.ea_player_id)
                    local num = clamp_num(u.jersey, 1, 99)
                    if pid and pid > 0 and num then
                        by_pid[pid] = math.floor(num)
                    end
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
    elseif cmd.action == "transfer_player" or cmd.action == "loan_player" or cmd.action == "sell_player" then
        local intl_teams = collect_national_teams_map()
        local function is_nat(tid)
            return is_known_national_tid(tid) or (tid and intl_teams[tonumber(tid)] == true) or false
        end
        local function resolve_live_player_team(pid, fallback_tid)
            local found_tid = (fallback_tid and not is_nat(fallback_tid)) and fallback_tid or 0
            local tpl_tbl = LE and LE.db and LE.db:GetTable("teamplayerlinks")
            if tpl_tbl then
                local r = safe_first_record(tpl_tbl)
                while r > 0 do
                    local ok_p, cur_pid = pcall(function() return tonumber(tpl_tbl:GetRecordFieldValue(r, "playerid")) end)
                    if ok_p and cur_pid == pid then
                        local ok_t, tid = pcall(function() return tonumber(tpl_tbl:GetRecordFieldValue(r, "teamid")) end)
                        if ok_t and tid and tid > 0 and tid ~= 111592 and not is_nat(tid) then
                            found_tid = tid
                            break
                        end
                    end
                    r = tpl_tbl:GetNextValidRecord()
                end
            end
            return found_tid
        end
        local function prepare_player_for_move(pid)
            if DeletePresignedContract then pcall(DeletePresignedContract, pid) end
            if IsPlayerLoanedOut and TerminateLoan then
                local ok_l, is_l = pcall(IsPlayerLoanedOut, pid)
                if ok_l and is_l then pcall(TerminateLoan, pid) end
            end
        end

        if cmd.action == "transfer_player" then
            local pid = cmd.payload and tonumber(cmd.payload.ea_player_id)
            local to_tid = cmd.payload and tonumber(cmd.payload.to_team_id)
            local fee = nonneg_int(cmd.payload and cmd.payload.fee, 0)
            local signing_bonus = nonneg_int(cmd.payload and cmd.payload.signing_bonus, 0)
            local wage = nonneg_int(cmd.payload and cmd.payload.wage, 10000)
            local years = clamp_num(cmd.payload and cmd.payload.contract_years, 1, 10) or 3
            local from_tid = resolve_live_player_team(pid, (cmd.payload and tonumber(cmd.payload.from_team_id)) or 0)
            local release_clause = (cmd.payload and tonumber(cmd.payload.release_clause)) or -1
            if release_clause <= 0 then release_clause = -1 end

            if is_nat(to_tid) or is_nat(from_tid) then
                ok_exec = false
                msg = "Las selecciones nacionales no participan en traspasos ni cesiones."
            elseif pid and pid > 0 and to_tid and to_tid > 0 and TransferPlayer and IsInCM and IsInCM() then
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
                    prepare_player_for_move(pid)
                    local ok_tr, err_tr = pcall(TransferPlayer, pid, to_tid, math.floor(fee), math.floor(wage), math.floor(years * 12), from_tid, math.floor(release_clause))
                    ok_exec = ok_tr
                    if ok_tr and cur_budget and SetUserTransferBudget then
                        local new_budget = math.max(0, cur_budget - total_cost)
                        pcall(SetUserTransferBudget, new_budget)
                    end
                    msg = ok_tr and ("Traspaso completado (-" .. tostring(total_cost) .. " € de presupuesto)") or tostring(err_tr)
                    if ok_tr then pcall(export_career_state, "transfer_player") end
                end
            else
                msg = "Requiere estar en Modo Carrera y destino válido"
            end
        elseif cmd.action == "loan_player" then
            local pid = cmd.payload and tonumber(cmd.payload.ea_player_id)
            local to_tid = cmd.payload and tonumber(cmd.payload.to_team_id)
            local months = clamp_num(cmd.payload and cmd.payload.loan_months, 1, 36) or 12
            local from_tid = resolve_live_player_team(pid, (cmd.payload and tonumber(cmd.payload.from_team_id)) or 0)
            if is_nat(to_tid) or is_nat(from_tid) then
                ok_exec = false
                msg = "Las selecciones nacionales no participan en cesiones."
            elseif pid and pid > 0 and to_tid and to_tid > 0 and LoanPlayer and IsInCM and IsInCM() then
                prepare_player_for_move(pid)
                local ok_ln, err_ln = pcall(LoanPlayer, pid, to_tid, math.floor(months), -1, from_tid)
                ok_exec = ok_ln
                msg = ok_ln and "Cesión ejecutada en EA FC 25" or tostring(err_ln)
                if ok_ln then pcall(export_career_state, "loan_player") end
            else
                msg = "Requiere estar en Modo Carrera y destino válido"
            end
        elseif cmd.action == "sell_player" then
            local pid = cmd.payload and tonumber(cmd.payload.ea_player_id)
            local to_tid = cmd.payload and tonumber(cmd.payload.to_team_id)
            local from_tid = resolve_live_player_team(pid, (cmd.payload and tonumber(cmd.payload.from_team_id)) or 0)
            local fee = nonneg_int(cmd.payload and cmd.payload.fee, 0)
            local wage = nonneg_int(cmd.payload and cmd.payload.wage, 25000)
            local years = clamp_num(cmd.payload and cmd.payload.contract_years, 1, 10) or 4
            if is_nat(to_tid) or is_nat(from_tid) then
                ok_exec = false
                msg = "Las selecciones nacionales no participan en traspasos."
            elseif pid and pid > 0 and to_tid and to_tid > 0 and TransferPlayer and IsInCM and IsInCM() then
                local cur_budget = nil
                if GetUserTransferBudget then
                    local ok_gb, gb = pcall(GetUserTransferBudget)
                    if ok_gb then cur_budget = tonumber(gb) end
                end
                prepare_player_for_move(pid)
                local ok_tr, err_tr = pcall(TransferPlayer, pid, to_tid, math.floor(fee), math.floor(wage), math.floor(years * 12), from_tid, -1)
                ok_exec = ok_tr
                if ok_tr and cur_budget and SetUserTransferBudget and fee > 0 then
                    pcall(SetUserTransferBudget, cur_budget + math.floor(fee))
                end
                msg = ok_tr and ("Venta completada (+" .. tostring(math.floor(fee)) .. " € en presupuesto)") or tostring(err_tr)
                if ok_tr then pcall(export_career_state, "sell_player") end
            else
                msg = "Requiere estar en Modo Carrera y destino válido"
            end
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
                local pid = (type(item) == "table") and tonumber(item.ea_player_id) or nil
                local tid = (type(item) == "table") and (tonumber(item.ea_team_id) or 0) or 0
                local is_gk = (type(item) == "table" and item.is_gk == true)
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
    elseif cmd.action == "apply_injury_gameplay" then
        local freq_scale = (cmd.payload and tonumber(cmd.payload.frequency_scale)) or 1.5
        local sev_scale = (cmd.payload and tonumber(cmd.payload.severity_scale)) or 0.45
        local ok_inj, msg_inj = apply_injury_gameplay_params(freq_scale, sev_scale)
        ok_exec = ok_inj
        msg = msg_inj
    elseif cmd.action == "upgrade_youth_scout" then
        local sid = cmd.payload and tonumber(cmd.payload.scoutid)
        local field = tostring((cmd.payload and cmd.payload.field) or "experience")
        if sid and (field == "experience" or field == "knowledge") and LE and LE.db then
            local s_tbl = LE.db:GetTable("career_scouts")
            if s_tbl and s_tbl.fields and s_tbl.fields.scoutid and s_tbl.fields[field] then
                local sr = safe_first_record(s_tbl)
                while sr > 0 do
                    local ok_s, cur_sid = pcall(s_tbl.GetRecordFieldValue, s_tbl, sr, "scoutid")
                    if ok_s and tonumber(cur_sid) == sid then
                        local ok_v, cur_v = pcall(s_tbl.GetRecordFieldValue, s_tbl, sr, field)
                        local nv = tonumber(cur_v) or 1
                        local next_v = math.min(5, nv + 1)
                        ok_exec = pcall(s_tbl.SetRecordFieldValue, s_tbl, sr, field, next_v)
                        msg = ok_exec and ("Ojeador #" .. tostring(sid) .. " mejorado (" .. field .. " = " .. tostring(next_v) .. "★)") or "No se pudo actualizar el ojeador"
                        break
                    end
                    sr = s_tbl:GetNextValidRecord()
                end
            end
            if ok_exec then pcall(export_career_state, "upgrade_youth_scout") end
        else
            msg = "Ojeador o campo no válido"
        end
    elseif cmd.action == "launch_game_scout_mission" then
        local sid = cmd.payload and tonumber(cmd.payload.scoutid)
        local nat_id = (cmd.payload and tonumber(cmd.payload.nationality_id)) or 45
        local ptype = (cmd.payload and tonumber(cmd.payload.player_type)) or 0
        local ppos = (cmd.payload and tonumber(cmd.payload.player_position)) or 0
        local dur_id = (cmd.payload and tonumber(cmd.payload.duration_id)) or 0
        local ret_date = (cmd.payload and tonumber(cmd.payload.returning_date)) or 0
        if sid and LE and LE.db then
            local m_tbl = LE.db:GetTable("career_scoutmission")
            if m_tbl and m_tbl.fields and m_tbl.fields.scoutid then
                local target_rec = 0
                local mr = safe_first_record(m_tbl)
                while mr > 0 do
                    local ok_s, cur_sid = pcall(m_tbl.GetRecordFieldValue, m_tbl, mr, "scoutid")
                    if ok_s and tonumber(cur_sid) == sid then
                        target_rec = mr
                        break
                    end
                    mr = m_tbl:GetNextValidRecord()
                end
                if target_rec == 0 and m_tbl.AddRecord then
                    local ok_add, new_r = pcall(m_tbl.AddRecord, m_tbl)
                    if ok_add and tonumber(new_r) and tonumber(new_r) > 0 then
                        target_rec = tonumber(new_r)
                    end
                end
                if target_rec > 0 then
                    local function setm(fname, val)
                        if m_tbl.fields[fname] and val ~= nil then
                            pcall(m_tbl.SetRecordFieldValue, m_tbl, target_rec, fname, val)
                        end
                    end
                    setm("scoutid", sid)
                    setm("nationality", nat_id)
                    setm("playertype", ptype)
                    setm("playerposition", ppos)
                    setm("durationid", dur_id)
                    setm("missioncost", 0)
                    if ret_date > 0 then setm("returningdate", ret_date) end
                    setm("preferredposition1", ppos)
                    -- Actualizar state = 1 en career_scouts
                    local s_tbl = LE.db:GetTable("career_scouts")
                    if s_tbl and s_tbl.fields and s_tbl.fields.scoutid and s_tbl.fields.state then
                        local sr = safe_first_record(s_tbl)
                        while sr > 0 do
                            local ok_cs, cur_cs = pcall(s_tbl.GetRecordFieldValue, s_tbl, sr, "scoutid")
                            if ok_cs and tonumber(cur_cs) == sid then
                                pcall(s_tbl.SetRecordFieldValue, s_tbl, sr, "state", 1)
                                break
                            end
                            sr = s_tbl:GetNextValidRecord()
                        end
                    end
                    ok_exec = true
                    msg = "Misión inyectada en career_scoutmission para Ojeador #" .. tostring(sid)
                else
                    msg = "No se pudo crear o localizar registro en career_scoutmission"
                end
            else
                msg = "Tabla career_scoutmission no disponible"
            end
            if ok_exec then pcall(export_career_state, "launch_game_scout_mission") end
        else
            msg = "Ojeador no válido"
        end
    elseif cmd.action == "train_youth_player" then
        local pid = cmd.payload and tonumber(cmd.payload.ea_player_id)
        local plan = tostring((cmd.payload and cmd.payload.plan) or "balanced")
        local PLAN_ATTRS = {
            attack = { "finishing", "shotpower", "positioning", "volleys", "longshots", "headingaccuracy" },
            playmaking = { "shortpassing", "longpassing", "vision", "ballcontrol", "dribbling", "crossing" },
            physical = { "acceleration", "sprintspeed", "agility", "stamina", "strength", "jumping" },
            defense = { "defensiveawareness", "standingtackle", "slidingtackle", "interceptions", "aggression", "composure" },
            goalkeeper = { "gkdiving", "gkhandling", "gkkicking", "gkpositioning", "gkreflexes", "reactions" },
            balanced = { "reactions", "composure", "ballcontrol", "shortpassing", "stamina", "dribbling" },
        }
        local targets = PLAN_ATTRS[plan] or PLAN_ATTRS.balanced
        if pid and pid > 0 and LE and LE.db then
            local p_tbl = LE.db:GetTable("players")
            if p_tbl and p_tbl.fields and p_tbl.fields.playerid then
                local r = safe_first_record(p_tbl)
                while r > 0 do
                    local ok_p, cur_pid = pcall(p_tbl.GetRecordFieldValue, p_tbl, r, "playerid")
                    if ok_p and tonumber(cur_pid) == pid then
                        local boosted = 0
                        for _, fname in ipairs(targets) do
                            if p_tbl.fields[fname] then
                                local ok_v, cur_v = pcall(p_tbl.GetRecordFieldValue, p_tbl, r, fname)
                                local nv = tonumber(cur_v)
                                if ok_v and nv then
                                    local next_v = math.min(99, nv + 2)
                                    if pcall(p_tbl.SetRecordFieldValue, p_tbl, r, fname, next_v) then
                                        boosted = boosted + 1
                                    end
                                end
                            end
                        end
                        if p_tbl.fields.overallrating and p_tbl.fields.potential then
                            local ok_o, cur_o = pcall(p_tbl.GetRecordFieldValue, p_tbl, r, "overallrating")
                            local ok_pot, cur_pot = pcall(p_tbl.GetRecordFieldValue, p_tbl, r, "potential")
                            local no = tonumber(cur_o)
                            local np = tonumber(cur_pot) or 99
                            if ok_o and no and no < np then
                                pcall(p_tbl.SetRecordFieldValue, p_tbl, r, "overallrating", math.min(np, no + 1))
                            end
                        end
                        ok_exec = (boosted > 0)
                        msg = ok_exec and ("Entrenamiento aplicado en EA FC 25 (" .. plan .. ")") or "No se pudieron actualizar atributos"
                        break
                    end
                    r = p_tbl:GetNextValidRecord()
                end
            end
            if ok_exec then pcall(export_career_state, "train_youth_player") end
        else
            msg = "Jugador no válido o base de datos no disponible"
        end
    elseif cmd.action == "edit_player" then
        local pid = cmd.payload and tonumber(cmd.payload.ea_player_id)
        local fields = cmd.payload and cmd.payload.fields
        local names = cmd.payload and cmd.payload.names
        local jersey = cmd.payload and tonumber(cmd.payload.jersey)
        local wage = cmd.payload and tonumber(cmd.payload.wage)
        if wage and wage < 0 then wage = nil end
        local function safe_set_string_field(tbl, record_addr, field_name, new_value)
            if not (tbl and tbl.fields and MEMORY and MEMORY.WriteBytes) then return false, "sin WriteBytes" end
            local fld = tbl.fields[field_name]
            if not fld or not fld.fld_desc or not fld.fld_desc.depth then return false, "campo no existe" end
            local addr = record_addr + (fld.offset or 0)
            if addr <= 0x10000 then return false, "addr invalida" end
            local max_len = math.floor(fld.fld_desc.depth / 8)
            if max_len <= 1 then return false, "max_len<=1" end
            local s = tostring(new_value or "")
            if #s >= max_len then
                s = s:sub(1, max_len - 1)
            end
            -- Escribir bytes UTF-8 + terminadores null en una sola llamada (formato tabla verificado en LE v25.4.1)
            local buf = {}
            for i = 1, #s do buf[i] = string.byte(s, i) end
            for i = #s + 1, max_len do buf[i] = 0 end
            local ok_w, err_w = pcall(function()
                MEMORY:WriteBytes(addr, buf)
            end)
            if not ok_w then return false, tostring(err_w) end
            return true, nil
        end
        local ALLOWED_PLAYER_NUM_FIELDS = {
            overallrating = true, potential = true, birthdate = true, modifier = true, nationality = true,
            preferredposition1 = true, preferredposition2 = true, preferredposition3 = true, preferredposition4 = true,
            height = true, weight = true, preferredfoot = true, skillmoves = true, weakfootabilitytypecode = true,
            contractvaliduntil = true,
            crossing = true, finishing = true, headingaccuracy = true, shortpassing = true, volleys = true,
            defensiveawareness = true, standingtackle = true, slidingtackle = true,
            dribbling = true, curve = true, freekickaccuracy = true, longpassing = true, ballcontrol = true,
            shotpower = true, jumping = true, stamina = true, strength = true, longshots = true,
            acceleration = true, sprintspeed = true, agility = true, reactions = true, balance = true,
            aggression = true, interceptions = true, positioning = true, vision = true, penalties = true, composure = true,
            gkdiving = true, gkhandling = true, gkkicking = true, gkpositioning = true, gkreflexes = true,
            -- Campos de aspecto físico (preparados para edición visual futura)
            hairtypecode = true, haircolorcode = true, hairstylecode = true,
            facialhairtypecode = true, facialhaircolorcode = true,
            shoetypecode = true, shoecolorcode1 = true, shoecolorcode2 = true, gkglovetypecode = true,
            socklengthcode = true, jerseystylecode = true, jerseysleevelengthcode = true, jerseyfit = true, shortstyle = true,
            tattoohead = true, tattoofront = true, tattooback = true,
            tattooleftarm = true, tattoorightarm = true, tattooleftleg = true, tattoorightleg = true,
        }
        if pid and pid > 0 and LE and LE.db then
            local applied_fields = 0
            local pl_tbl = LE.db:GetTable("players")
            if pl_tbl and pl_tbl.fields and type(fields) == "table" then
                local r = safe_first_record(pl_tbl)
                while r > 0 do
                    local ok_p, cur_pid = pcall(function() return tonumber(pl_tbl:GetRecordFieldValue(r, "playerid")) end)
                    if ok_p and cur_pid == pid then
                        local ATTR_1_99 = {
                            overallrating = true, potential = true,
                            crossing = true, finishing = true, headingaccuracy = true, shortpassing = true, volleys = true,
                            defensiveawareness = true, standingtackle = true, slidingtackle = true,
                            dribbling = true, curve = true, freekickaccuracy = true, longpassing = true, ballcontrol = true,
                            shotpower = true, jumping = true, stamina = true, strength = true, longshots = true,
                            acceleration = true, sprintspeed = true, agility = true, reactions = true, balance = true,
                            aggression = true, interceptions = true, positioning = true, vision = true, penalties = true, composure = true,
                            gkdiving = true, gkhandling = true, gkkicking = true, gkpositioning = true, gkreflexes = true,
                        }
                        for k, v in pairs(fields) do
                            local num_v = tonumber(v)
                            if ALLOWED_PLAYER_NUM_FIELDS[k] and pl_tbl.fields[k] and num_v ~= nil then
                                if ATTR_1_99[k] then
                                    num_v = clamp_num(num_v, 1, 99)
                                elseif k == "preferredposition1" then
                                    num_v = clamp_num(num_v, 0, 27)
                                elseif k:sub(1, 17) == "preferredposition" then
                                    local fdesc = pl_tbl.fields[k] and pl_tbl.fields[k].fld_desc
                                    local min_v = (fdesc and tonumber(fdesc.min)) or -1
                                    if num_v < 0 then
                                        num_v = min_v
                                    else
                                        num_v = clamp_num(num_v, min_v, 27)
                                    end
                                elseif k == "nationality" then
                                    num_v = clamp_num(num_v, 1, 300)
                                elseif k == "skillmoves" then
                                    num_v = clamp_num(num_v, 0, 4)
                                elseif k == "weakfootabilitytypecode" then
                                    num_v = clamp_num(num_v, 1, 5)
                                elseif k == "preferredfoot" then
                                    num_v = clamp_num(num_v, 1, 2)
                                elseif num_v < 0 then
                                    num_v = 0
                                end
                                local ok_s = pcall(function() pl_tbl:SetRecordFieldValue(r, k, math.floor(num_v)) end)
                                if ok_s then applied_fields = applied_fields + 1 end
                            end
                        end
                        if fields.overallrating and pl_tbl.fields.modifier then
                            pcall(function() pl_tbl:SetRecordFieldValue(r, "modifier", 0) end)
                        end
                        break
                    end
                    r = pl_tbl:GetNextValidRecord()
                end
            end
            -- Escribir nombre, apellido, apodo y nombre en camiseta en editedplayernames sin usar FIELD:SetString (bugueado en LE)
            local name_diag = ""
            if type(names) == "table" then
                local has_any_name = (type(names.firstname) == "string" and names.firstname ~= "")
                    or (type(names.surname) == "string" and names.surname ~= "")
                    or (type(names.commonname) == "string" and names.commonname ~= "")
                    or (type(names.playerjerseyname) == "string" and names.playerjerseyname ~= "")
                if has_any_name then
                    local epn_tbl = LE.db:GetTable("editedplayernames")
                    if epn_tbl and epn_tbl.fields and epn_tbl.fields.playerid then
                        local target_r = 0
                        local r = safe_first_record(epn_tbl)
                        while r > 0 do
                            local ok_p, cur_pid = pcall(function() return tonumber(epn_tbl:GetRecordFieldValue(r, "playerid")) end)
                            if ok_p and cur_pid == pid then
                                target_r = r
                                break
                            end
                            r = epn_tbl:GetNextValidRecord()
                        end
                        if target_r == 0 and epn_tbl.first_record > 0x10000 and epn_tbl.record_size >= 32 and epn_tbl.written_records > 0 then
                            -- Reutilizar primero cualquier slot marcado como borrado (bit 0x80 en último byte)
                            for idx = 0, epn_tbl.written_records - 1 do
                                local cand = epn_tbl.first_record + (epn_tbl.record_size * idx)
                                local ok_lb, lb = pcall(function() return MEMORY:ReadBytes(cand + epn_tbl.record_size - 1, 1) end)
                                if ok_lb and lb and lb[1] and (lb[1] & 0x80) ~= 0 then
                                    local zeros = {}
                                    for bi = 1, epn_tbl.record_size do zeros[bi] = 0 end
                                    local ok_z = pcall(function() MEMORY:WriteBytes(cand, zeros) end)
                                    if ok_z then
                                        target_r = cand
                                        pcall(function() epn_tbl:SetRecordFieldValue(target_r, "playerid", pid) end)
                                        name_diag = "slot_reutilizado"
                                        break
                                    end
                                end
                            end
                        end
                        if target_r == 0 and LE and LE.db and MEMORY and MEMORY.WriteShort and MEMORY.WriteBytes then
                            -- Replicar AddRecord en T3DB: localizar cabecera de editedplayernames y usar el siguiente slot libre
                            local epn_hdr_addr = 0
                            pcall(function()
                                LE.db:LoadMeta()
                                local db = LE.db:GetDBFromService()
                                while db and db > 0x10000 do
                                    local cur_tbl = LE.db:GetTableFromDB(db)
                                    while cur_tbl and cur_tbl > 0x10000 do
                                        if LE.db:GetT3DBTableName(cur_tbl) == "editedplayernames" then
                                            epn_hdr_addr = cur_tbl
                                            break
                                        end
                                        cur_tbl = LE.db:GetNextTable(cur_tbl)
                                    end
                                    if epn_hdr_addr > 0x10000 then break end
                                    db = LE.db:GetNextDB(db)
                                end
                            end)
                            if epn_hdr_addr > 0x10000 then
                                local first_rec = MEMORY:ReadQword(epn_hdr_addr + 0x30) or 0
                                local rec_size = MEMORY:ReadInt(epn_hdr_addr + 0x44) or 0
                                local cap = MEMORY:ReadShort(epn_hdr_addr + 0x78) or 0
                                local written = MEMORY:ReadShort(epn_hdr_addr + 0x7C) or 0
                                if first_rec > 0x10000 and rec_size >= 32 and rec_size <= 512 and written >= 0 and written < cap then
                                    local new_r = first_rec + (rec_size * written)
                                    local ok_init = pcall(function()
                                        local zeros = {}
                                        for bi = 1, rec_size do zeros[bi] = 0 end
                                        MEMORY:WriteBytes(new_r, zeros)
                                        MEMORY:WriteShort(epn_hdr_addr + 0x7C, written + 1)
                                    end)
                                    if ok_init then
                                        target_r = new_r
                                        pcall(function() epn_tbl:SetRecordFieldValue(target_r, "playerid", pid) end)
                                        name_diag = string.format("slot_nuevo(%d/%d)", written + 1, cap)
                                    else
                                        name_diag = string.format("err_init_slot(%d/%d)", written, cap)
                                    end
                                else
                                    name_diag = string.format("sin_capacidad(written=%d,cap=%d,rs=%d)", written, cap, rec_size)
                                end
                            else
                                name_diag = "sin_hdr_epn"
                            end
                        end
                        if target_r > 0x10000 then
                            local nw = 0
                            local nerr = nil
                            for _, fn_key in ipairs({ "firstname", "surname", "commonname", "playerjerseyname" }) do
                                if type(names[fn_key]) == "string" then
                                    local ok_f, err_f = safe_set_string_field(epn_tbl, target_r, fn_key, names[fn_key])
                                    if ok_f then
                                        nw = nw + 1
                                        applied_fields = applied_fields + 1
                                    else
                                        nerr = fn_key .. ":" .. tostring(err_f)
                                    end
                                end
                            end
                            local read_back = ""
                            pcall(function()
                                local fn_r = epn_tbl:GetRecordFieldValue(target_r, "firstname") or ""
                                local sn_r = epn_tbl:GetRecordFieldValue(target_r, "surname") or ""
                                read_back = tostring(fn_r) .. " " .. tostring(sn_r)
                            end)
                            name_diag = string.format("nombres=%d/4 %s [%s]%s", nw, name_diag ~= "" and name_diag or "existente", read_back, nerr and (" err=" .. nerr) or "")
                        end
                    else
                        name_diag = "sin_tabla_epn"
                    end
                    log("edit_player names pid=" .. tostring(pid) .. ": " .. name_diag)
                end
            end
            if jersey and jersey >= 1 and jersey <= 99 then
                local user_tid = (GetUserTeamID and tonumber(GetUserTeamID())) or 0
                local tpl = LE.db:GetTable("teamplayerlinks")
                if tpl and tpl.fields and tpl.fields.playerid and tpl.fields.jerseynumber then
                    local r = safe_first_record(tpl)
                    while r > 0 do
                        local ok_p, cur_pid = pcall(function() return tonumber(tpl:GetRecordFieldValue(r, "playerid")) end)
                        local ok_t, cur_tid = pcall(function() return tonumber(tpl:GetRecordFieldValue(r, "teamid")) end)
                        if ok_p and cur_pid == pid and (user_tid <= 0 or (ok_t and cur_tid == user_tid)) then
                            local ok_j = pcall(function() tpl:SetRecordFieldValue(r, "jerseynumber", math.floor(jersey)) end)
                            if ok_j then applied_fields = applied_fields + 1 end
                            break
                        end
                        r = tpl:GetNextValidRecord()
                    end
                end
            end
            if wage and wage > 0 then
                local cpc = LE.db:GetTable("career_playercontract")
                if cpc and cpc.fields and cpc.fields.playerid then
                    local f_w = cpc.fields.wage and "wage" or (cpc.fields.weeklywage and "weeklywage") or nil
                    if f_w then
                        local r = safe_first_record(cpc)
                        while r > 0 do
                            local ok_p, cur_pid = pcall(function() return tonumber(cpc:GetRecordFieldValue(r, "playerid")) end)
                            if ok_p and cur_pid == pid then
                                local ok_w = pcall(function() cpc:SetRecordFieldValue(r, f_w, math.floor(wage)) end)
                                if ok_w then applied_fields = applied_fields + 1 end
                                break
                            end
                            r = cpc:GetNextValidRecord()
                        end
                    end
                end
            end
            ok_exec = applied_fields > 0
            msg = ok_exec
                and string.format("Jugador #%d editado (%d campos aplicados en EA FC 25)%s", pid, applied_fields, name_diag ~= "" and (" · " .. name_diag) or "")
                or "No se pudo localizar el jugador o ningún campo modificable"
            if ok_exec then
                pcall(export_career_state, "edit_player", false)
            end
        else
            msg = "Falta ea_player_id o LE.db no está disponible"
        end
    elseif cmd.action == "set_teamkit" then
        local tid = cmd.payload and tonumber(cmd.payload.teamid)
        local ktype = cmd.payload and tonumber(cmd.payload.teamkittypeid)
        local fields = cmd.payload and cmd.payload.fields
        local apply_comp = not (cmd.payload and cmd.payload.apply_competitionkits == false)
        if tid and tid > 0 and ktype ~= nil and ktype >= 0 and ktype <= 10 and type(fields) == "table" and LE and LE.db then
            local updated_fields, updated_rows = apply_teamkit_entry(tid, ktype, fields, apply_comp)
            ok_exec = (updated_fields > 0)
            msg = ok_exec
                and string.format("Equipación %d actualizada (%d campos en %d filas) y guardada en kit_overrides.json", math.floor(ktype), updated_fields, updated_rows)
                or "No se encontraron registros de equipación para ese club/tipo"
            if ok_exec then
                pcall(save_kit_override, tid, ktype, fields, apply_comp)
                pcall(export_career_state, "set_teamkit")
            end
        else
            msg = "Parámetros de equipación inválidos o LE.db no disponible"
        end
    elseif cmd.action == "apply_gameplay_mod" then
        local ok_gp, gp_msg = apply_touchline_gameplay_mod(true)
        ok_exec = (ok_gp == true)
        msg = tostring(gp_msg or "Error aplicando Gameplay Mod")
    elseif cmd.action == "apply_ovr_batch" then
        local updates = type(p.updates) == "table" and p.updates or {}
        local p_tbl = LE and LE.db and LE.db:GetTable("players")
        if p_tbl and p_tbl.fields and p_tbl.fields.playerid and #updates > 0 then
            local by_pid = {}
            for _, u in ipairs(updates) do
                local pid = tonumber(u.playerid)
                if pid and pid > 0 then by_pid[pid] = u end
            end
            local applied = 0
            local r = safe_first_record(p_tbl)
            while r > 0 do
                local ok_id, pid = pcall(function() return tonumber(p_tbl:GetRecordFieldValue(r, "playerid")) end)
                local u = ok_id and pid and by_pid[pid] or nil
                if u then
                    local new_ovr = clamp_num(u.ovr, 40, 97)
                    local new_pot = clamp_num(u.pot, 40, 97)
                    if new_ovr and p_tbl.fields.overallrating then
                        pcall(function() p_tbl:SetRecordFieldValue(r, "overallrating", math.floor(new_ovr)) end)
                    end
                    if new_pot and p_tbl.fields.potential then
                        pcall(function() p_tbl:SetRecordFieldValue(r, "potential", math.floor(new_pot)) end)
                    end
                    if u.morale and SetPlayerMorale then
                        local m_val = clamp_num(u.morale, 5, 99)
                        if m_val then pcall(SetPlayerMorale, pid, math.floor(m_val)) end
                    end
                    applied = applied + 1
                end
                r = p_tbl:GetNextValidRecord()
            end
            ok_exec = true
            msg = string.format("OVR dinámico aplicado en EA FC 25 a %d jugadores", applied)
        else
            msg = "Sin actualizaciones de OVR o LE.db no disponible"
        end
    elseif cmd.action == "ai_transfer_batch" then
        local list = type(p.transfers) == "table" and p.transfers or {}
        if TransferPlayer and IsInCM and IsInCM() and #list > 0 then
            local done = 0
            for _, tr in ipairs(list) do
                local pid = tonumber(tr.playerid)
                local to_tid = tonumber(tr.to_team_id)
                local from_tid = tonumber(tr.from_team_id) or 0
                local fee = math.max(0, math.floor(tonumber(tr.fee) or 0))
                local wage = math.max(500, math.floor(tonumber(tr.wage) or 10000))
                local months = math.max(12, math.min(60, math.floor(tonumber(tr.contract_months) or 48)))
                local loaned = false
                if IsPlayerLoanedOut and pid then
                    local ok_l, lv = pcall(IsPlayerLoanedOut, pid)
                    if ok_l and lv == true then loaned = true end
                end
                if pid and pid > 0 and to_tid and to_tid > 0 and not loaned then
                    local ok_tr = pcall(TransferPlayer, pid, to_tid, fee, wage, months, from_tid, -1)
                    if ok_tr then done = done + 1 end
                end
            end
            ok_exec = true
            msg = string.format("Mercado IA ejecutado en EA FC 25: %d traspasos", done)
        else
            msg = "TransferPlayer no disponible o fuera de Modo Carrera"
        end
    end

    -- Ack compatible con el lector Rust (un objeto); incluye los ids ya
    -- procesados en esta cola para que un ack sobrescrito no pierda el rastro.
    TOUCHLINE_ACK_IDS = TOUCHLINE_ACK_IDS or {}
    table.insert(TOUCHLINE_ACK_IDS, tostring(cmd.id or ""))
    write_json_atomic(COMMAND_ACK_FILE, {
        id = tostring(cmd.id or ""),
        action = tostring(cmd.action),
        ok = ok_exec,
        message = msg,
        executed_at = safe_time(),
        processed_ids = TOUCHLINE_ACK_IDS,
    })

    return true
end

local function process_pending_command()
    local raw = read_file(COMMAND_FILE)
    if not raw or raw == "" or raw == "{}" then return false end
    if not ok_json or not json then return false end

    local ok_dec, decoded = pcall(json.decode, raw)
    if not ok_dec or type(decoded) ~= "table" then
        write_file(COMMAND_FILE, "{}", "w")
        return false
    end

    -- Consumir command.json ANTES de ejecutar para evitar bucles de crash al cargar partida
    if os and type(os.remove) == "function" then
        pcall(os.remove, COMMAND_FILE)
    else
        write_file(COMMAND_FILE, "{}", "w")
    end

    TOUCHLINE_ACK_IDS = {}
    local function run_one(item)
        if type(item) ~= "table" or not item.action then
            write_json_atomic(COMMAND_ACK_FILE, {
                id = tostring((type(item) == "table" and item.id) or ""),
                action = "invalid",
                ok = false,
                message = "Comando mal formado en la cola",
                executed_at = safe_time(),
                processed_ids = TOUCHLINE_ACK_IDS,
            })
            return false
        end
        local ok_cmd, err_cmd = pcall(execute_single_command, item)
        if not ok_cmd then
            table.insert(TOUCHLINE_ACK_IDS, tostring(item.id or ""))
            write_json_atomic(COMMAND_ACK_FILE, {
                id = tostring(item.id or ""),
                action = tostring(item.action),
                ok = false,
                message = "Error interno ejecutando comando: " .. tostring(err_cmd),
                executed_at = safe_time(),
                processed_ids = TOUCHLINE_ACK_IDS,
            })
            log("Error ejecutando comando " .. tostring(item.action) .. ": " .. tostring(err_cmd))
            return false
        end
        return true
    end
    if type(decoded.queue) == "table" and #decoded.queue > 0 then
        for _, item in ipairs(decoded.queue) do
            run_one(item)
        end
        return true
    elseif decoded.action then
        return run_one(decoded)
    end
    return false
end

local function apply_active_injuries_fitness()
    if not (SetPlayerFitness and IsInCM and IsInCM() and ok_json and json) then return end
    local raw_inj = read_file(ACTIVE_INJURIES_FILE)
    if not raw_inj or raw_inj == "" or raw_inj == "[]" then return end
    local ok_i, parsed_i = pcall(json.decode, raw_inj)
    if not ok_i or type(parsed_i) ~= "table" then return end
    local cdate = get_current_cdate()
    local cur_int = 0
    if cdate and cdate.year and cdate.month and cdate.day then
        cur_int = (tonumber(cdate.year) or 0) * 10000 + (tonumber(cdate.month) or 0) * 100 + (tonumber(cdate.day) or 0)
    end
    local kept = {}
    local changed = false
    for _, entry in ipairs(parsed_i) do
        if type(entry) == "table" then
            local pid = tonumber(entry.ea_player_id or entry.id)
            local fit = tonumber(entry.fitness)
            local ret = tonumber(entry.return_date_int)
            if pid and pid > 0 and fit then
                if fit >= 80 or (ret and cur_int > 0 and ret < cur_int) then
                    -- Recuperado o lesión caducada: restaurar a 95 y salir de la lista.
                    -- (La lista la genera Touchline desde sus lesiones activas; las
                    -- lesiones simuladas no constan como isinjured en EA, así que no
                    -- se usa ese campo para retirar a nadie.)
                    pcall(SetPlayerFitness, pid, 95)
                    changed = true
                else
                    pcall(SetPlayerFitness, pid, math.max(5, math.min(95, math.floor(fit))))
                    table.insert(kept, entry)
                end
            else
                -- Entrada sin fitness válido: no tocar al jugador y retirarla
                changed = true
            end
        else
            changed = true
        end
    end
    if changed then
        write_json_atomic(ACTIVE_INJURIES_FILE, kept)
    end
end

-- Entrada cacheable en RAM para evitar releer/recompilar touchline_bridge.lua desde disco en cada evento
function TOUCHLINE_RUN(mode, ev_name)
    mode = mode or "manual"
    ev_name = ev_name or "manual"

    if mode == "command_check" then
        process_pending_command()
    elseif mode == "fitness_only" then
        apply_active_injuries_fitness()
        if ev_name == "ABOUT_TO_ENTER_PREMATCH" then
            pcall(apply_touchline_gameplay_mod, false)
        end
    elseif mode == "calendar_tick" then
        -- Desactivada la lectura directa de RAM y HTTP síncrono en cada día para evitar crashes/bloqueos.
        apply_active_injuries_fitness()
    elseif mode == "match_completed" then
        export_match_result(ev_name)
        export_career_state(ev_name, false)
    elseif mode == "match_completed_full" then
        export_match_result(ev_name)
        export_career_state(ev_name, true)
    elseif mode == "fast_sync" then
        process_pending_command()
        if ev_name == "DAY_PASSED" or ev_name == "ABOUT_TO_ENTER_PREMATCH" then
            apply_active_injuries_fitness()
        end
        export_career_state(ev_name, false)
    else
        -- Modo completo ("sync", "manual", "autorun_init", etc.)
        if ev_name ~= "autorun_init" then
            process_pending_command()
        end
        if (ev_name == "ENTERED_HUB_FIRST_TIME" or ev_name == "DAY_PASSED") and not TOUCHLINE_INJURY_TUNED then
            local ok_tune, tuned = pcall(apply_injury_gameplay_params, 1.15, 0.50)
            if ok_tune and tuned then
                TOUCHLINE_INJURY_TUNED = true
            end
            pcall(apply_touchline_gameplay_mod, true)
        end
        if ev_name == "DAY_PASSED" or ev_name == "ABOUT_TO_ENTER_PREMATCH" then
            apply_active_injuries_fitness()
        end
        export_career_state(ev_name, true)
    end
end

if not TOUCHLINE_AUTORUN_LOAD_ONLY then
    local mode = TOUCHLINE_BRIDGE_MODE or "manual"
    local ev_name = TOUCHLINE_TRIGGER_EVENT or "manual"
    TOUCHLINE_RUN(mode, ev_name)
    if mode == "manual" and not TOUCHLINE_SILENT then
        pcall(MessageBox, "Touchline FC", "Sincronización completada.\nArchivo:\n" .. STATE_FILE)
    end
end
