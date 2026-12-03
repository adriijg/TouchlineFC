# Changelog

Todos los cambios relevantes, nuevas funcionalidades y correcciones de errores de **Touchline FC** se documentan en este archivo siguiendo el formato [Keep a Changelog](https://keepachangelog.com/es-ES/1.0.0/) y versionado semántico.

## [Unreleased]
### En progreso
- Fase 2 / UI: HUB completo (Mi Club, Plantilla con menú contextual clic derecho, Mercado/Fichajes, Ligas, Reglas), colores por posición, escudos y caras 3D (`feature/ui-hub-y-assets`).

## [0.2.0-alpha] - 2026-12-03
### Añadido
- Aplicación de escritorio **Tauri v2 + React + TypeScript** con tema oscuro.
- Base de datos **SQLite** embebida (`rusqlite` en modo WAL) con migraciones e índices compuestos en `src-tauri/src/db/mod.rs`.
- Importador CSV transaccional (`src-tauri/src/db/importer.rs`) para crear carreras `.db` portables a partir de los datos semilla.
- Puente en vivo bidireccional (`src-tauri/src/bridge/mod.rs`, `bridge-lua/touchline_bridge.lua`, `bridge-lua/touchline_autorun.lua`) con *file watcher* (`notify`), cola de órdenes `command.json` e instalador/autodetector + lanzador de Live Editor.

## [0.1.0-alpha] - 2026-12-03
### Añadido
- Scripts de validación y puente Lua (`bridge-lua/probes/touchline_*.lua`) con rutas portables basadas en `%USERPROFILE%`.
- Esquemas base `match_setup` y `match_result` en `bridge-lua/schemas/`.
- Exportador directo de tablas semilla a CSV (`touchline_export_seed.lua`) con resolución de nombres localizados (`GetPlayerName`, `GetTeamName`, `GetCompetitionNameByID`).
- Utilidades de despliegue (`tools/deploy-lua.ps1`) y comparación de snapshots (`tools/diff-snapshots.ps1`).
- Documentación de arquitectura definitiva orientada a Modo Carrera (`docs/ARQUITECTURA.md`).

### Corregido
- **Crash nativo en Live Editor (`TABLE:GetFirstRecord()`):** añadida la guarda `safe_first_record(t)` (`first_record > 0x10000`, `record_size > 0`, `written_records > 0`) en todos los scripts Lua para evitar Access Violations en tablas sin buffer asignado en memoria.
- **Inyección multi-BD y backup incremental:** `touchline_test_inject.lua` y `touchline_restore.lua` recorren todas las instancias enlazadas de `LE.db` y conservan los valores originales ya respaldados.
