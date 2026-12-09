--- Touchline FC - Autorun de Modo Carrera para EA FC 25 Live Editor
--- Se instala en <LE_INSTALL_DIR>\lua\autorun\touchline_autorun.lua

pcall(require, 'imports/career_mode/enums')
pcall(require, 'imports/career_mode/helpers')

local USERPROFILE = (os and os.getenv and os.getenv("USERPROFILE")) or "C:\\Users\\Public"
local BRIDGE_DIR = USERPROFILE .. "\\Documents\\TouchlineFC\\bridge"
local COMMAND_FILE = BRIDGE_DIR .. "\\command.json"
local PATH_HINT_FILE = BRIDGE_DIR .. "\\bridge_script_path.txt"

local function resolve_bridge_script()
    local ok_f, f = pcall(io.open, PATH_HINT_FILE, "r")
    if ok_f and f then
        local p = f:read("*l")
        pcall(function() f:close() end)
        if p then
            -- Quitar BOM UTF-8 (\xEF\xBB\xBF) y espacios/saltos si existieran
            p = p:gsub("^\239\187\191", ""):gsub("^%s+", ""):gsub("%s+$", "")
            if p ~= "" then return p end
        end
    end
    if LE and LE.data and LE.data ~= "" then
        local candidate = LE.data .. "\\lua\\scripts\\touchline_bridge.lua"
        local ok_c, fc = pcall(io.open, candidate, "r")
        if ok_c and fc then
            pcall(function() fc:close() end)
            return candidate
        end
    end
    return "lua\\scripts\\touchline_bridge.lua"
end

local function run_bridge(mode, trigger_name)
    local script_path = resolve_bridge_script()
    TOUCHLINE_SILENT = true
    TOUCHLINE_BRIDGE_MODE = mode
    TOUCHLINE_TRIGGER_EVENT = trigger_name
    local ok, err = pcall(dofile, script_path)
    TOUCHLINE_SILENT = false
    TOUCHLINE_BRIDGE_MODE = nil
    TOUCHLINE_TRIGGER_EVENT = nil
    if not ok and LOGGER and LOGGER.LogError then
        pcall(function() LOGGER:LogError("[Touchline Autorun] " .. tostring(err)) end)
    end
end

local last_cmd_check = 0
local last_auto_sync = 0

local function has_pending_command()
    local now = (os and type(os.clock) == "function") and os.clock() or 0
    if (now - last_cmd_check) < 0.8 then
        return false
    end
    last_cmd_check = now
    local ok, f = pcall(io.open, COMMAND_FILE, "r")
    if not ok or not f then return false end
    local content = f:read("*a")
    pcall(function() f:close() end)
    return content ~= nil and content ~= "" and content ~= "{}"
end

if not TOUCHLINE_AUTORUN_REGISTERED then
    TOUCHLINE_AUTORUN_REGISTERED = true

    local function on_career_event(events_manager, event_id, event)
        local ev_name = tostring(event_id)
        if GetCMEventNameByID then
            local ok_n, n = pcall(GetCMEventNameByID, event_id)
            if ok_n and n then ev_name = n end
        end

        local now = (os and type(os.clock) == "function") and os.clock() or 0
        if ev_name == "POST_LOAD_PREPARE"
            or ev_name == "ENTERED_HUB_FIRST_TIME"
            or ev_name == "DAY_PASSED"
            or ev_name == "ABOUT_TO_ENTER_PREMATCH" then
            last_auto_sync = now
            run_bridge("sync", ev_name)
        elseif ev_name == "USER_MATCH_COMPLETED_IN_TOURNAMENT" then
            last_auto_sync = now
            run_bridge("match_completed", ev_name)
        elseif has_pending_command() then
            run_bridge("command_check", ev_name)
        elseif (now - last_auto_sync) >= 12 then
            last_auto_sync = now
            run_bridge("sync", ev_name)
        end
    end

    if AddEventHandler then
        pcall(AddEventHandler, "post__CareerModeEvent", on_career_event)
    end
end

if IsInCM and IsInCM() then
    run_bridge("sync", "autorun_init")
end
