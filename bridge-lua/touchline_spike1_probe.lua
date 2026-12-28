-- ============================================================================
-- Touchline FC — Spike 1: Sonda de solo lectura (Lua API v2 / Live Editor)
-- ============================================================================
-- Archivo separado del puente principal (no sustituye touchline_bridge.lua).
-- Objetivo:
--   1. Verificar conectividad HTTP localhost (POST /touchline/events) en
--      eventos CM filtrados (DAY_PASSED, POST_LOAD_PREPARE, ABOUT_TO_ENTER_PREMATCH).
--   2. Diagnosticar tablas DB accesibles en solo lectura y comprobar si existen
--      datos de ligas extranjeras no abiertas en pantalla.
--   3. Exportar gameplayattribdb.json con SaveToFile sin modificar valores.
-- ============================================================================

local json = require 'imports/external/json'
require 'imports/career_mode/enums'
require 'imports/career_mode/helpers'
require 'imports/http/enums'

local ENDPOINT_URL = "http://127.0.0.1:47831/touchline/events"
local HTTP_TIMEOUT_MS = 1000
local TARGET_FOREIGN_LEAGUE_ID = 13 -- Premier League (liga extranjera de prueba)

local USERPROFILE = os.getenv("USERPROFILE") or "C:\\Users\\Public"
local BRIDGE_DIR = USERPROFILE .. "\\Documents\\TouchlineFC\\bridge"
local LOG_PATH = BRIDGE_DIR .. "\\spike1_probe.log"
local DIAG_JSON_PATH = BRIDGE_DIR .. "\\spike1_diag.json"
local ATTRIB_EXPORT_PATH = BRIDGE_DIR .. "\\spike1_gameplayattribdb.json"

-- Eventos filtrados (verificados en v2/imports/career_mode/enums.lua)
local FILTERED_EVENTS = {
    [ENUM_CM_EVENT_MSG_DAY_PASSED] = "ENUM_CM_EVENT_MSG_DAY_PASSED",               -- 15
    [ENUM_CM_EVENT_MSG_POST_LOAD_PREPARE] = "ENUM_CM_EVENT_MSG_POST_LOAD_PREPARE", -- 29
    [ENUM_CM_EVENT_MSG_ABOUT_TO_ENTER_PREMATCH] = "ENUM_CM_EVENT_MSG_ABOUT_TO_ENTER_PREMATCH", -- 36
}

local function append_log(line)
    local ts = os.date("%Y-%m-%d %H:%M:%S")
    local msg = string.format("[%s] %s", ts, tostring(line))
    pcall(function()
        if LOGGER and LOGGER.LogInfo then
            LOGGER:LogInfo("[Spike1] " .. tostring(line))
        end
    end)
    pcall(function()
        local f = io.open(LOG_PATH, "a")
        if f then
            f:write(msg .. "\n")
            f:close()
        end
    end)
end

-- Regla obligatoria safe_first_record(t): evita Access Violation en tablas sin buffer
local function safe_first_record(t)
    if not t then return 0 end
    if (t.first_record or 0) <= 0x10000 then return 0 end
    if (t.record_size or 0) <= 0 then return 0 end
    if (t.written_records or 0) <= 0 then return 0 end
    return t:GetFirstRecord() or 0
end

local function safe_save_uid()
    local ok_cm, in_cm = pcall(IsInCM)
    if not ok_cm or not in_cm then
        return ""
    end
    local ok_uid, uid = pcall(GetSaveUID)
    if ok_uid and uid ~= nil then
        return tostring(uid)
    end
    return ""
end

local function post_event_http(event_id, event_name)
    local payload = {
        protocol = 1,
        event_id = event_id,
        event_name = event_name,
        save_uid = safe_save_uid(),
        timestamp = os.time(),
    }
    local body_str = json.encode(payload)
    local t0 = os.clock()

    local ok, resp_or_err = pcall(function()
        local req = REQUEST:new({
            method = HTTP_POST_REQUEST,
            url = ENDPOINT_URL,
            body = body_str,
            headers = {
                ["Content-Type"] = "application/json",
            },
            timeout = HTTP_TIMEOUT_MS,
        })
        return HTTP:send(req)
    end)

    local latency_ms = math.floor((os.clock() - t0) * 1000 + 0.5)

    if not ok then
        append_log(string.format(
            "HTTP POST FAIL event=%s(%d) latency=%dms err=%s",
            event_name, event_id, latency_ms, tostring(resp_or_err)
        ))
        return
    end

    local status = resp_or_err and resp_or_err.status_code or -1
    local text = resp_or_err and resp_or_err.text or ""
    append_log(string.format(
        "HTTP POST event=%s(%d) status=%s latency=%dms resp=%s",
        event_name, event_id, tostring(status), latency_ms, tostring(text)
    ))
end

-- Handler de eventos CM (filtrado estricto, nunca durante partido)
local function on_cm_event(events_manager, event_id, event)
    local event_name = FILTERED_EVENTS[event_id]
    if not event_name then
        return
    end
    post_event_http(event_id, event_name)
end

-- Evitar registros duplicados si se recarga el script
if not _G.__TOUCHLINE_SPIKE1_REGISTERED then
    local ok_reg, err_reg = pcall(function()
        AddEventHandler("post__CareerModeEvent", on_cm_event)
    end)
    if ok_reg then
        _G.__TOUCHLINE_SPIKE1_REGISTERED = true
        append_log("Handler post__CareerModeEvent registrado (solo eventos filtrados).")
    else
        append_log("ERROR registrando post__CareerModeEvent: " .. tostring(err_reg))
    end
end

-- ============================================================================
-- Diagnóstico manual de solo lectura (tablas DB + export Attribulator)
-- ============================================================================
local function is_comp_related_table(name)
    local lower = string.lower(name)
    return string.find(lower, "league", 1, true) ~= nil
        or string.find(lower, "standings", 1, true) ~= nil
        or string.find(lower, "comp", 1, true) ~= nil
        or string.find(lower, "fixture", 1, true) ~= nil
        or string.find(lower, "schedule", 1, true) ~= nil
        or string.find(lower, "calendar", 1, true) ~= nil
        or string.find(lower, "match", 1, true) ~= nil
end

local function inspect_table_readonly(table_name)
    local info = {
        name = table_name,
        fields = {},
        row_count = 0,
        foreign_league_rows = {},
    }
    local ok, err = pcall(function()
        local t = LE.db:GetTable(table_name)
        if not t then return end
        if type(t.fields) == "table" then
            for fname, _ in pairs(t.fields) do
                table.insert(info.fields, tostring(fname))
            end
            table.sort(info.fields)
        end

        local has_leagueid = type(t.fields) == "table" and t.fields["leagueid"] ~= nil
        local r = safe_first_record(t)
        local count = 0
        while r > 0 do
            count = count + 1
            if has_leagueid then
                local ok_lid, lid = pcall(function() return t:GetRecordFieldValue(r, "leagueid") end)
                if ok_lid and tonumber(lid) == TARGET_FOREIGN_LEAGUE_ID and #info.foreign_league_rows < 25 then
                    local row_obj = {}
                    for _, fname in ipairs(info.fields) do
                        local ok_v, val = pcall(function() return t:GetRecordFieldValue(r, fname) end)
                        if ok_v then
                            row_obj[fname] = val
                        end
                    end
                    table.insert(info.foreign_league_rows, row_obj)
                end
            end
            r = t:GetNextValidRecord() or 0
        end
        info.row_count = count
    end)
    if not ok then
        info.error = tostring(err)
    end
    return info
end

local function run_spike1_diagnostic()
    append_log("Iniciando diagnóstico manual de solo lectura...")
    local ok_cm, in_cm = pcall(IsInCM)
    local diag = {
        le_version = LE and LE.version or "unknown",
        is_in_cm = ok_cm and in_cm or false,
        save_uid = safe_save_uid(),
        target_foreign_league_id = TARGET_FOREIGN_LEAGUE_ID,
        timestamp = os.time(),
        db_tables = {},
        competition_tables = {},
        attribulator_export = {
            gameplayattribdb_path = ATTRIB_EXPORT_PATH,
            gameplayattribdb_ok = false,
            simulation_supported = false,
        },
    }

    local ok_names, names = pcall(GetDBTablesNames)
    if ok_names and type(names) == "table" then
        for _, tname in ipairs(names) do
            local sname = tostring(tname)
            table.insert(diag.db_tables, sname)
            if is_comp_related_table(sname) then
                table.insert(diag.competition_tables, inspect_table_readonly(sname))
            end
        end
        table.sort(diag.db_tables)
    else
        diag.db_tables_error = tostring(names)
    end

    -- Exportar gameplayattribdb sin modificar ningún valor
    local ok_attr, err_attr = pcall(function()
        LE.gameplay_attribulator_manager:SaveToFile(ATTRIB_EXPORT_PATH)
    end)
    -- Si la ruta personalizada falla en C++ (Can't open file), probar ruta por defecto ""
    local f_check = io.open(ATTRIB_EXPORT_PATH, "r")
    if not f_check then
        pcall(function()
            LE.gameplay_attribulator_manager:SaveToFile("")
        end)
        diag.attribulator_export.fallback_default_used = true
    else
        f_check:close()
    end
    diag.attribulator_export.gameplayattribdb_ok = ok_attr
    if not ok_attr then
        diag.attribulator_export.gameplayattribdb_error = tostring(err_attr)
    end

    local ok_write, err_write = pcall(function()
        local f = assert(io.open(DIAG_JSON_PATH, "w"))
        f:write(json.encode(diag))
        f:close()
    end)
    if ok_write then
        append_log("Diagnóstico guardado en " .. DIAG_JSON_PATH)
    else
        append_log("ERROR guardando diagnóstico: " .. tostring(err_write))
    end
end

-- Ejecutar diagnóstico al lanzar manualmente el script
run_spike1_diagnostic()
