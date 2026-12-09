-- Probe autocontenido para inspeccionar calendario, hora de Deadline Day y partidos en EA FC 25
local ok_json, json = pcall(require, "imports/external/json")
if not ok_json or not json then
    pcall(MessageBox, "Touchline FC", "No se pudo cargar imports/external/json")
    return
end

local function safe_first_record(t)
    if not t then return 0 end
    if (t.first_record or 0) <= 0x10000 or (t.record_size or 0) <= 0 or (t.written_records or 0) <= 0 then
        return 0
    end
    return t:GetFirstRecord()
end

local home = os.getenv("USERPROFILE") or "C:\\Users\\Public"
local out_path = home .. "\\Documents\\TouchlineFC\\bridge\\calendar_debug.json"

local cur_date = nil
if GetCurrentDate then
    local ok_d, d = pcall(GetCurrentDate)
    if ok_d then cur_date = d end
end

local user_tid = nil
if GetUserTeamID then
    local ok_t, t = pcall(GetUserTeamID)
    if ok_t then user_tid = tonumber(t) end
end

local cal_tables = {}
if GetDBTablesNames and LE and LE.db then
    local ok_tn, tnames = pcall(GetDBTablesNames)
    if ok_tn and type(tnames) == "table" then
        for _, tn in ipairs(tnames) do
            local low = tostring(tn):lower()
            if low:find("career_") or low:find("cal") or low:find("sched") or low:find("fixt")
                or low:find("match") or low:find("date") or low:find("dead")
                or low:find("hour") or low:find("time") or low:find("game") then
                local tbl = LE.db:GetTable(tn)
                local fields_list = {}
                local sample_rows = {}
                if tbl and tbl.fields then
                    for fk, _ in pairs(tbl.fields) do table.insert(fields_list, fk) end
                    local r = safe_first_record(tbl)
                    local count = 0
                    while r > 0 and count < 8 do
                        local row = {}
                        for _, fk in ipairs(fields_list) do
                            local ok_v, val = pcall(function() return tbl:GetRecordFieldValue(r, fk) end)
                            if ok_v then row[fk] = val end
                        end
                        table.insert(sample_rows, row)
                        count = count + 1
                        r = tbl:GetNextValidRecord()
                    end
                end
                cal_tables[tn] = {
                    written = tbl and tbl.written_records or 0,
                    fields = fields_list,
                    samples = sample_rows,
                }
            end
        end
    end
end

local f = io.open(out_path, "w")
if f then
    f:write(json.encode({
        user_team_id = user_tid,
        get_current_date = cur_date,
        tables = cal_tables,
    }))
    f:close()
    pcall(MessageBox, "Touchline FC", "Volcado de calendario completado:\n" .. out_path)
else
    pcall(MessageBox, "Touchline FC", "Error escribiendo " .. out_path)
end
