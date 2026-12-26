--- Touchline FC - Autorun de Modo Carrera para EA FC 25 Live Editor
--- Se instala en <LE_INSTALL_DIR>\lua\autorun\touchline_autorun.lua

pcall(require, 'imports/career_mode/enums')
pcall(require, 'imports/career_mode/helpers')

local USERPROFILE = (os and os.getenv and os.getenv("USERPROFILE")) or "C:\\Users\\Public"
local BRIDGE_DIR = USERPROFILE .. "\\Documents\\TouchlineFC\\bridge"
local COMMAND_FILE = BRIDGE_DIR .. "\\command.json"
local PATH_HINT_FILE = BRIDGE_DIR .. "\\bridge_script_path.txt"
local RELOAD_FLAG_FILE = BRIDGE_DIR .. "\\reload_bridge.flag"

local cached_script_path = nil

local function resolve_bridge_script()
    if cached_script_path then return cached_script_path end
    local ok_f, f = pcall(io.open, PATH_HINT_FILE, "r")
    if ok_f and f then
        local p = f:read("*l")
        pcall(f.close, f)
        if p then
            -- Quitar BOM UTF-8 (\xEF\xBB\xBF) y espacios/saltos si existieran
            p = p:gsub("^\239\187\191", ""):gsub("^%s+", ""):gsub("%s+$", "")
            if p ~= "" then
                cached_script_path = p
                return p
            end
        end
    end
    if LE and LE.data and LE.data ~= "" then
        local candidate = LE.data .. "\\lua\\scripts\\touchline_bridge.lua"
        local ok_c, fc = pcall(io.open, candidate, "r")
        if ok_c and fc then
            pcall(fc.close, fc)
            cached_script_path = candidate
            return candidate
        end
    end
    cached_script_path = "lua\\scripts\\touchline_bridge.lua"
    return cached_script_path
end

local function ensure_bridge_loaded()
    local need_reload = false
    local ok_rf, rf = pcall(io.open, RELOAD_FLAG_FILE, "r")
    if ok_rf and rf then
        pcall(rf.close, rf)
        pcall(os.remove, RELOAD_FLAG_FILE)
        need_reload = true
    end
    if not need_reload and type(TOUCHLINE_RUN) == "function" then return true end
    local script_path = resolve_bridge_script()
    TOUCHLINE_SILENT = true
    TOUCHLINE_AUTORUN_LOAD_ONLY = true
    local ok, err = pcall(dofile, script_path)
    TOUCHLINE_AUTORUN_LOAD_ONLY = nil
    TOUCHLINE_SILENT = false
    if not ok and LOGGER and LOGGER.LogError then
        pcall(LOGGER.LogError, LOGGER, "[Touchline Autorun] Error cargando bridge: " .. tostring(err))
    end
    return ok and type(TOUCHLINE_RUN) == "function"
end

local function run_bridge(mode, trigger_name)
    if not ensure_bridge_loaded() then return end
    TOUCHLINE_SILENT = true
    local ok, err = pcall(TOUCHLINE_RUN, mode, trigger_name)
    TOUCHLINE_SILENT = false
    if not ok and LOGGER and LOGGER.LogError then
        pcall(LOGGER.LogError, LOGGER, "[Touchline Autorun] " .. tostring(err))
    end
end

local last_cmd_check = 0
local last_fast_sync = 0
local last_full_sync = 0
local last_match_export = 0
local last_match_transition = 0
local day_counter = 0
-- Tras cada partido del usuario, hacemos sync completo al avanzar los siguientes 2 días
-- para capturar partidos tardíos de la misma jornada sin frenar días vacíos de calendario.
local pending_post_match_syncs = 0

-- Whitelist estricta por ID numérico para no entrar en Lua desde eventos/hilos de carga o simulación IA
-- 7 = USER_MATCH_COMPLETED, 8 = USER_MATCH_COMPLETED_IN_TOURNAMENT, 10 = USER_INTERNATIONAL_MATCH_COMPLETED,
-- 15 = DAY_PASSED, 26 = ENTERED_HUB_FIRST_TIME, 36 = ABOUT_TO_ENTER_PREMATCH,
-- 38 = POST_MATCH_REPORTS_DISPLAYED, 67 = SCREEN_HAS_DONE_LOADING
local SAFE_EVENT_IDS = {
    [7] = "USER_MATCH_COMPLETED",
    [8] = "USER_MATCH_COMPLETED_IN_TOURNAMENT",
    [10] = "USER_INTERNATIONAL_MATCH_COMPLETED",
    [15] = "DAY_PASSED",
    [26] = "ENTERED_HUB_FIRST_TIME",
    [36] = "ABOUT_TO_ENTER_PREMATCH",
    [38] = "POST_MATCH_REPORTS_DISPLAYED",
    [67] = "SCREEN_HAS_DONE_LOADING",
}

local function has_pending_command(now)
    if (now - last_cmd_check) < 1.2 then
        return false
    end
    last_cmd_check = now
    local ok, f = pcall(io.open, COMMAND_FILE, "r")
    if not ok or not f then return false end
    local content = f:read("*a")
    pcall(f.close, f)
    return content ~= nil and content ~= "" and content ~= "{}"
end

if not TOUCHLINE_AUTORUN_REGISTERED then

    local function on_career_event(events_manager, event_id, event)
        -- Guardia de reentrada: Live Editor comparte un único lua_State entre hilos de FC25
        if TOUCHLINE_AUTORUN_BUSY then return end
        local ev_name = SAFE_EVENT_IDS[event_id]
        if not ev_name then return end
        if not (IsInCM and IsInCM()) then return end

        TOUCHLINE_AUTORUN_BUSY = true
        local ok_ev, err_ev = pcall(function()
            local now = (os and type(os.clock) == "function") and os.clock() or 0

            if ev_name == "ENTERED_HUB_FIRST_TIME" then
                last_full_sync = now
                last_fast_sync = now
                day_counter = 0
                run_bridge("sync", ev_name)

            elseif ev_name == "DAY_PASSED" then
                day_counter = day_counter + 1
                local safe_from_match_unload = (now - last_match_transition) >= 15
                if safe_from_match_unload and has_pending_command(now) then
                    run_bridge("command_check", ev_name)
                end
                -- Durante simulación rápida de calendario y especialmente durante la descarga
                -- del motor 3D al salir de un partido hacia el menú (<15 s), evitar volcados
                -- pesados de 2.3 MB (24k teamplayerlinks + competitionkits) que congelan el hilo
                -- principal de Frostbite (sobre todo con speedhack_menu activo).
                if (now - last_fast_sync) >= 2.2 then
                    last_fast_sync = now
                    local needs_post_match = safe_from_match_unload and (pending_post_match_syncs > 0) and ((now - last_full_sync) >= 12)
                    local needs_weekly = safe_from_match_unload and (day_counter >= 7) and ((now - last_full_sync) >= 30)
                    if needs_post_match or needs_weekly then
                        if pending_post_match_syncs > 0 then
                            pending_post_match_syncs = pending_post_match_syncs - 1
                        end
                        day_counter = 0
                        last_full_sync = now
                        run_bridge("sync", ev_name)
                    else
                        run_bridge("fast_sync", ev_name)
                    end
                else
                    run_bridge("fitness_only", ev_name)
                end

            elseif ev_name == "ABOUT_TO_ENTER_PREMATCH" then
                -- Nunca exportar tablas pesadas al cargar el motor de partido: solo asegurar fitness de lesionados (<1ms)
                last_match_transition = now
                run_bridge("fitness_only", ev_name)

            elseif ev_name == "USER_MATCH_COMPLETED"
                or ev_name == "USER_MATCH_COMPLETED_IN_TOURNAMENT"
                or ev_name == "USER_INTERNATIONAL_MATCH_COMPLETED" then
                last_match_transition = now
                if (now - last_match_export) >= 1.5 then
                    last_match_export = now
                    last_fast_sync = now
                    pending_post_match_syncs = 2
                    run_bridge("match_completed", ev_name)
                end

            elseif ev_name == "POST_MATCH_REPORTS_DISPLAYED" then
                -- Al salir del partido hacia el menú Frostbite está liberando la escena 3D:
                -- hacemos fast_sync ligero en lugar de sync completo de 2.3 MB.
                last_match_transition = now
                last_match_export = now
                last_fast_sync = now
                pending_post_match_syncs = 2
                run_bridge("fast_sync", ev_name)

            elseif ev_name == "SCREEN_HAS_DONE_LOADING" then
                -- En navegación normal de menús solo atendemos órdenes pendientes cuando ya terminó
                -- por completo la transición post-partido (>= 5 s).
                if (now - last_match_transition) >= 5 and has_pending_command(now) then
                    run_bridge("command_check", ev_name)
                end
            end
        end)
        TOUCHLINE_AUTORUN_BUSY = false

        if not ok_ev and LOGGER and LOGGER.LogError then
            pcall(LOGGER.LogError, LOGGER, "[Touchline Autorun] " .. tostring(err_ev))
        end
    end

    if AddEventHandler then
        local ok_reg, reg_res = pcall(AddEventHandler, "post__CareerModeEvent", on_career_event)
        -- Solo marcar registrado si el registro no explotó ni devolvió false/nil explícito de error
        if ok_reg and reg_res ~= false then
            TOUCHLINE_AUTORUN_REGISTERED = true
        elseif LOGGER and LOGGER.LogError then
            pcall(LOGGER.LogError, LOGGER, "[Touchline Autorun] AddEventHandler falló: " .. tostring(reg_res))
        end
    end
end

if IsInCM and IsInCM() and not TOUCHLINE_AUTORUN_BUSY then
    TOUCHLINE_AUTORUN_BUSY = true
    pcall(run_bridge, "sync", "autorun_init")
    TOUCHLINE_AUTORUN_BUSY = false
end
