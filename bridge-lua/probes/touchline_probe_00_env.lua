--- Touchline FC - Probe 00: Inspección del entorno Lua de Live Editor (solo lectura)
--- Ejecutar desde Lua Engine tanto fuera de Modo Carrera (menú) como dentro de Modo Carrera.

local USERPROFILE = (os and os.getenv and os.getenv("USERPROFILE")) or "C:\\Users\\Public"
local BRIDGE_DIR = USERPROFILE .. "\\Documents\\TouchlineFC\\bridge"
local PROBES_DIR = BRIDGE_DIR .. "\\probes"

local ok_json, json = pcall(require, 'imports/external/json')
pcall(require, 'imports/other/helpers')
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

local function collect_keys(obj)
    local keys = {}
    if type(obj) ~= "table" and type(obj) ~= "userdata" then
        return keys
    end
    local ok = pcall(function()
        for k, v in pairs(obj) do
            table.insert(keys, { key = tostring(k), kind = type(v) })
        end
    end)
    if not ok or #keys == 0 then
        local mt = getmetatable(obj)
        if type(mt) == "table" and type(mt.__index) == "table" then
            pcall(function()
                for k, v in pairs(mt.__index) do
                    table.insert(keys, { key = tostring(k), kind = type(v), via = "__index" })
                end
            end)
        end
    end
    table.sort(keys, function(a, b) return a.key < b.key end)
    return keys
end

local function safe_first_record(t)
    if not t then return 0 end
    if type(t.first_record) ~= "number" or t.first_record <= 0x10000 then return 0 end
    if type(t.record_size) ~= "number" or t.record_size <= 0 then return 0 end
    if type(t.written_records) ~= "number" or t.written_records <= 0 then return 0 end
    return t:GetFirstRecord()
end

local function count_rows(table_name)
    local ok, res = pcall(function()
        local t = LE.db:GetTable(table_name)
        if not t then return -1 end
        local n = 0
        local r = safe_first_record(t)
        while r > 0 do
            n = n + 1
            r = t:GetNextValidRecord()
        end
        return n
    end)
    if ok then return res else return -1 end
end

local in_cm = false
if IsInCM then
    local ok, v = pcall(IsInCM)
    if ok then in_cm = (v == true) end
end

local global_funcs = {}
local enum_globals = {}
for k, v in pairs(_G) do
    local ks = tostring(k)
    if type(v) == "function" then
        table.insert(global_funcs, ks)
    end
    if string.sub(ks, 1, 5) == "ENUM_" then
        enum_globals[ks] = v
    end
end
table.sort(global_funcs)

local players_tbl = nil
pcall(function() players_tbl = LE.db:GetTable("players") end)

local os_info = {
    has_io = (io ~= nil and io.open ~= nil),
    has_os = (os ~= nil),
    has_os_time = (os ~= nil and type(os.time) == "function"),
    has_os_clock = (os ~= nil and type(os.clock) == "function"),
    has_os_getenv = (os ~= nil and type(os.getenv) == "function"),
    has_os_execute = (os ~= nil and type(os.execute) == "function"),
    has_os_rename = (os ~= nil and type(os.rename) == "function"),
}

if os_info.has_os_time then
    local ok_t, tv = pcall(os.time)
    if ok_t then os_info.sample_time = tv end
end
if os_info.has_os_clock then
    local ok_c, cv = pcall(os.clock)
    if ok_c then os_info.sample_clock = cv end
end

local report = {
    in_cm = in_cm,
    le_version = LE and LE.version or nil,
    le_data = LE and LE.data or nil,
    runtime = os_info,
    global_functions = global_funcs,
    le_keys = collect_keys(LE),
    le_db_methods = LE and collect_keys(LE.db) or {},
    table_methods = players_tbl and collect_keys(players_tbl) or {},
    memory_methods = MEMORY and collect_keys(MEMORY) or {},
    enums = enum_globals,
    row_counts = {
        players = count_rows("players"),
        teams = count_rows("teams"),
        teamplayerlinks = count_rows("teamplayerlinks"),
        leagues = count_rows("leagues"),
    },
}

local suffix = in_cm and "cm" or "ko"
local out_path = PROBES_DIR .. "\\env_" .. suffix .. ".json"
local ok_w, err_w = write_json(out_path, report)

if ok_w then
    log("Probe 00 guardado en " .. out_path)
    pcall(MessageBox, "Touchline FC", "Probe 00 completado.\nGuardado en:\n" .. out_path)
else
    log("Error guardando Probe 00: " .. tostring(err_w))
    pcall(MessageBox, "Touchline FC", "Error al guardar Probe 00:\n" .. tostring(err_w))
end
