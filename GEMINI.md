# Touchline FC — Guía para Agentes

## Idioma y comunicación
- Todo el texto orientado al usuario, documentación, mensajes de UI y comentarios de explicación deben estar en **español**.

## Aprendizaje de Rust
> El desarrollador tiene experiencia sólida en programación web (React/TypeScript) y está aprendiendo Rust con este proyecto. Prioriza código Rust idiomático, limpio, bien tipado y con comentarios breves en decisiones clave (ownership, manejo de errores con `Result`/`Option`, paralelismo).

## Rutas del entorno
- Workspace del proyecto: raíz del repositorio.
- Scripts de EA FC 25 Live Editor (v25.4.1): `<LE_INSTALL_DIR>\lua\scripts\` (configurar vía variable de entorno `FC25_LE_SCRIPTS_DIR` o parámetro `-LeScriptsDir` en `tools/deploy-lua.ps1`).
- Datos de Live Editor (`LE.data`): `C:\FC 25 Live Editor` (ruta por defecto de Live Editor).
- Directorio compartido de IPC (Bridge): `%USERPROFILE%\Documents\TouchlineFC\bridge\`

## Reglas para scripts Lua (EA FC 25 Live Editor)
- Los scripts Lua deben ser **autocontenidos** (sin `require` de ficheros propios externos al paquete de Live Editor) y **nunca bloquear el juego en bucles** (nada de `while true` ni esperas activas).
- No usar rutas absolutas personales de usuario; resolver siempre mediante `os.getenv("USERPROFILE")`.
- Envolver operaciones de E/S, llamadas al juego y escrituras en tablas con `pcall`.
- **Regla obligatoria `safe_first_record(t)`:** nunca llamar directamente a `t:GetFirstRecord()`. `TABLE:GetFirstRecord()` en `imports/t3db/table.lua` no valida `first_record == 0` ni `written_records <= 0`, y provoca un Access Violation nativo en tablas sin buffer asignado en memoria (no capturable por `pcall`). Comprobar siempre `t.first_record > 0x10000`, `t.record_size > 0` y `t.written_records > 0` antes de iterar.
- **Evitar `SetRecordFieldValue` sobre campos string:** `FIELD:SetString()` en `imports/t3db/field.lua` referencia una variable global `addr` no declarada en lugar de `record_addr + self.offset`.

## Hechos confirmados de la API Lua (LE v25.4.1 / Lua 5.4)
- Imports disponibles:
  - `json = require 'imports/external/json'` (`json.encode`, `json.decode`)
  - `require 'imports/other/helpers'` (`GetPlayerIDSForTeam(teamid)` -> mapa `ids[pid] = true`)
  - `require 'imports/career_mode/enums'`
  - `require 'imports/career_mode/helpers'` (`GetCMEventNameByID(id)`, `UserTeamSetPlayersFitness`)
- E/S de archivos y entorno: `io.open`, `os.getenv`, `os.time`, `os.clock`, `os.rename`, `os.execute`.
- Utilidades y estado: `LE.version`, `LE.data`, `LOGGER:LogInfo`, `LOGGER:LogError`, `MessageBox(title, text)`, `IsInCM()`, `GetUserTeamID()`, `GetPlayerName(pid)`, `GetTeamName(tid)`, `GetCompetitionNameByID(lid)`, `GetDBTablesNames()`.
- Nombres localizados: fuera de Modo Carrera la tabla `playernames` solo tiene 1 fila; los nombres reales de jugadores, equipos y ligas se resuelven con `GetPlayerName(pid)`, `GetTeamName(tid)` y `GetCompetitionNameByID(lid)`.
- Gameplay en caliente: `GameplayAttribulatorSetFloat`, `GameplayAttribulatorSetInt`, `GameplayAttribulatorSetBool` (`imports/gameplay/gp_attribulator_manager.lua`) permiten ajustar parámetros del motor de gameplay en caliente.
- Funciones de Modo Carrera (CM): `GetPlayersStats()`, `GetPlayerStats(pid)` (solo CM), `SetPlayerFitness(pid, val)` (solo CM, rango 5–95), `SetUserTransferBudget` / `SetCPUTransferBudget`, `PlayerSetValueInDevelopementPlan`.
- Memoria y managers: `MEMORY:ReadInt`, `MEMORY:ReadQword`, `GetManagerObjByTypeId(n)`.
- Acceso a base de datos en memoria:
  - `local t = LE.db:GetTable("nombre")`
  - `t.fields` (tabla con nombres de campo como claves)
  - Iteración segura: `local r = safe_first_record(t); while r > 0 do ... t:GetRecordFieldValue(r, "campo") ... r = t:GetNextValidRecord() end`
  - Escritura (solo campos numéricos): `t:SetRecordFieldValue(r, campo, valor)`, `t:AddRecord()`
- Eventos del DLL: únicamente `pre__CareerModeEvent`, `post__CareerModeEvent`, `pre__LEInitDoneEvent`, `post__LEInitDoneEvent` mediante `AddEventHandler(nombre, fn(events_manager, event_id, event))`.
- Eventos CM relevantes: `ENUM_CM_EVENT_MSG_ABOUT_TO_ENTER_PREMATCH`, `ENUM_CM_EVENT_MSG_DAY_PASSED`, `ENUM_CM_EVENT_MSG_POST_LOAD_PREPARE`, `USER_MATCH_COMPLETED_IN_TOURNAMENT`.

## Lectura externa segura de memoria RAM (sin crashes)
- Nunca ejecutar sondas Lua ciegas con `MEMORY:ReadQword` / `MEMORY:ReadInt` sobre punteros no verificados dentro de `FC25.exe` (un Access Violation nativo tumba el juego).
- Usar siempre `tools/mem_scan.py` (Python + `ctypes` + `VirtualQueryEx` / `ReadProcessMemory` sobre `FC25.exe`), que lee la memoria desde fuera del proceso con 0 % riesgo de crash para localizar offsets/structs antes de integrarlos en `touchline_bridge.lua`.

## Versionado Semántico estricto (`MAJOR.MINOR.PATCH`)
- `MAJOR` (`0.x.x`): se mantiene en `0` mientras la aplicación no salga a producción (`1.0.0` = primera release de producción).
- `MINOR` (`0.MINOR.0`): sube en cada bloque de funcionalidades o motores nuevos y reinicia `PATCH` a `0` (ej. `0.9.1` -> `0.10.0`).
- `PATCH` (`0.MINOR.PATCH`): sube exclusivamente en correcciones de bugs / hotfixes sin funcionalidades nuevas (ej. `0.10.0` -> `0.10.1`).
- Sincronizar siempre la versión en `package.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json` (`version` y `title`), `index.html`, badge de `src/App.tsx`, `README.md` y `CHANGELOG.md`.
