# Changelog

Todos los cambios relevantes, nuevas funcionalidades y correcciones de errores de **Touchline FC** se documentan en este archivo siguiendo el formato [Keep a Changelog](https://keepachangelog.com/es-ES/1.0.0/) y versionado semántico.

## [Unreleased]

## [0.3.0-alpha] - 2026-12-04
### Añadido
- **UI HUB completo (`src/App.tsx`, `src/App.css`, `src/utils/media.ts`):** selector de carreras con creación, apertura y borrado con confirmación (botón papelera), barra lateral colapsable con modo `Masculino / Femenino`, vistas `Mi Club`, `Plantilla`, `HUB de Fichajes`, `Ligas y Equipos` y `Reglas y Assets`.
- **HUB de Fichajes con filtros avanzados tipo SoFIFA (`src-tauri/src/db/queries.rs`):** filtrado por nombre, liga, club (ordenados alfabéticamente + opción **Agentes Libres** excluyendo selecciones nacionales), rango de edad/OVR/potencial, multiposición, filigranas (1–5★), pierna mala (1–5★), pierna hábil y hasta 34 atributos técnicos/físicos/mentales/portero (`add-attribute` con chips).
- **Ficha completa del jugador y menús contextuales:** modal con 34 atributos, escudos, banderas, renders 3D y menú contextual (clic derecho) para ojeo, fichaje, cesión, renovación, lista de transferibles/cedibles, liberación y captura de caras.
- **Motor de negociación realista en 2 fases (`src-tauri/src/engine/transfers.rs`):**
  - Fase 1 (`Club ↔ Club`) con selector de precio por clics/slider y porcentaje de futura venta (omitida automáticamente para agentes libres, que negocian directamente con el jugador sin coste de traspaso).
  - Fase 2 (`Contrato Jugador`) con salario semanal, años de contrato, prima de fichaje y cláusula de rescisión.
  - Cooldown de **5 días** en SQLite (`negotiation_cooldowns`) cuando se rompen las negociaciones.
  - Descuento real del presupuesto de fichajes (`fee + signing_bonus`) en EA FC 25 mediante `bridge-lua/touchline_bridge.lua` y registro de traspaso en SQLite (`record_transfer_in_db`).
- **Modales de resultado y feedback (`NoticeModalState`):** modales diferenciados para **¡Fichaje realizado!**, **¡Cesión acordada!**, **Fichaje fallido**, **Negociaciones bloqueadas** (cooldown), confirmaciones del Bridge Lua, importación de assets y errores.

### Corregido
- **Asignación de clubes y agentes libres (`src-tauri/src/db/importer.rs`, `src-tauri/src/db/queries.rs`):** corregido el cruce de IDs de equipo en la importación CSV y filtrado de equipos internos de EA (`111592`, `131368`) y selecciones (`78`, `2136`, `383`).
- **Valor de mercado y salario semanal (`src-tauri/src/db/queries.rs`):** ajustadas las fórmulas de estimación de valor y salario en `list_players` para reflejar valores realistas acordes a OVR, potencial y edad.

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
