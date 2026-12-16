--- Touchline FC - Sonda v14 (0% riesgo: solo lista las direcciones base de los Managers 1..154)
local ok_json, json = pcall(require, "imports/external/json")
if not ok_json or not json then
    pcall(MessageBox, "Touchline FC", "No se pudo cargar imports/external/json")
    return
end
pcall(require, "imports/career_mode/enums")
pcall(require, "imports/career_mode/helpers")

if not (IsInCM and IsInCM()) then
    pcall(MessageBox, "Touchline FC", "Carga primero tu partida de Modo Carrera.")
    return
end

local mgrs = {}
for id = 1, 154 do
    local ok_m, ptr = pcall(GetManagerObjByTypeId, id)
    if ok_m and type(ptr) == "number" and ptr > 0x1000000 then
        table.insert(mgrs, { id = id, ptr = string.format("0x%X", ptr) })
    end
end

local home = (os and os.getenv and os.getenv("USERPROFILE")) or "C:\\Users\\Public"
local out_path = home .. "\\Documents\\TouchlineFC\\bridge\\probes\\memory_comps_probe.json"
local ok_f, f = pcall(io.open, out_path, "w")
if ok_f and f then
    f:write(json.encode({ probe_version = 14, managers = mgrs }))
    f:close()
    pcall(MessageBox, "Touchline FC - Sonda v14",
        string.format("Volcado v14 completado (%d managers).\nArchivo:\n%s", #mgrs, out_path))
end
