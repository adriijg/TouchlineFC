--- Touchline FC - Probe 01: Registro de eventos de Live Editor / Modo Carrera
--- Registra handlers en pre/post CareerModeEvent y post__LEInitDoneEvent sin bloquear el juego.

local USERPROFILE = (os and os.getenv and os.getenv("USERPROFILE")) or "C:\\Users\\Public"
local BRIDGE_DIR = USERPROFILE .. "\\Documents\\TouchlineFC\\bridge"
local EVENTS_LOG = BRIDGE_DIR .. "\\probes\\events.jsonl"

local ok_json, json = pcall(require, 'imports/external/json')
pcall(require, 'imports/career_mode/enums')
pcall(require, 'imports/career_mode/helpers')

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

local function safe_clock()
    if os and type(os.clock) == "function" then
        local ok, v = pcall(os.clock)
        if ok then return v end
    end
    return nil
end

local function safe_time()
    if os and type(os.time) == "function" then
        local ok, v = pcall(os.time)
        if ok then return v end
    end
    return nil
end

local function append_event(entry)
    if not ok_json or not json then return end
    local ok_e, line = pcall(json.encode, entry)
    if ok_e and line then
        write_file(EVENTS_LOG, line .. "\n", "a")
    end
end

local function make_cm_handler(phase)
    return function(events_manager, event_id, event)
        local ev_name = nil
        if GetCMEventNameByID then
            local ok_n, n = pcall(GetCMEventNameByID, event_id)
            if ok_n then ev_name = n end
        end
        append_event({
            phase = phase,
            event_id = event_id,
            name = ev_name,
            clock = safe_clock(),
            time = safe_time(),
        })
    end
end

if TOUCHLINE_EVENTS_REGISTERED then
    log("Probe 01 ya estaba registrado en esta sesion.")
    pcall(MessageBox, "Touchline FC", "Probe 01 ya estaba activo.\nLos eventos se registran en:\n" .. EVENTS_LOG)
    return
end

local ok_reg = true
if AddEventHandler then
    local ok1 = pcall(AddEventHandler, "pre__CareerModeEvent", make_cm_handler("pre__CareerModeEvent"))
    local ok2 = pcall(AddEventHandler, "post__CareerModeEvent", make_cm_handler("post__CareerModeEvent"))
    local ok3 = pcall(AddEventHandler, "post__LEInitDoneEvent", function(...)
        append_event({
            phase = "post__LEInitDoneEvent",
            event_id = -1,
            name = "LE_INIT_DONE",
            clock = safe_clock(),
            time = safe_time(),
        })
    end)
    ok_reg = ok1 and ok2 and ok3
else
    ok_reg = false
end

if ok_reg then
    TOUCHLINE_EVENTS_REGISTERED = true
    append_event({
        phase = "probe_01_armed",
        event_id = 0,
        name = "TOUCHLINE_PROBE_ARMED",
        clock = safe_clock(),
        time = safe_time(),
    })
    log("Probe 01 registrado. Escribiendo eventos en " .. EVENTS_LOG)
    pcall(MessageBox, "Touchline FC", "Probe 01 activado.\nLos eventos se guardarán en:\n" .. EVENTS_LOG)
else
    log("Error registrando handlers de eventos en Probe 01.")
    pcall(MessageBox, "Touchline FC", "Error al registrar AddEventHandler en Probe 01.")
end
