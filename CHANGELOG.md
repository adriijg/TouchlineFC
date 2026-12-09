# Changelog

Todos los cambios relevantes, nuevas funcionalidades y correcciones de errores de **Touchline FC** se documentan en este archivo siguiendo el formato [Keep a Changelog](https://keepachangelog.com/es-ES/1.0.0/) y versionado semántico.

## [Unreleased]
### Añadido
- **Clasificaciones en Vivo e Histórico (`src/App.tsx`, `src/App.css`, `bridge-lua/touchline_bridge.lua`, `src-tauri/src/db/mod.rs`, `src-tauri/src/commands/mod.rs`):**
  - Exportación en vivo de las tablas de todas las ligas (`leagues` + `leagueteamlinks`), progreso de copas (`career_competitionprogress`) y líderes por liga desde `GetPlayersStats()` (`Goleadores`, `Asistentes`, `Porterías a Cero`, `Amarillas`, `Rojas`, `Mejor Nota`).
  - Pestaña **Ligas y Clasificaciones** renovada en 2 columnas (tabla clasificatoria con numeración limpia `1..N` + líderes estadísticos filtrables por liga) con modos **Clasificación en Vivo**, **Histórico** por temporada (guardado en SQLite `league_standings_history`), **Historial de Campeones / Palmarés** con escudo (`league_champions`, pre-cargado con los últimos 10 campeones de LALIGA) y **Directorio** de clubes.
- **Pestaña Calendario (`src/App.tsx`, `src/App.css`, `bridge-lua/touchline_bridge.lua`, `src-tauri/src/bridge/mod.rs`):** vista mensual sincronizada con la fecha de EA FC 25 (`GetCurrentDate`), cruces de `competitionmatchups`, navegación por meses y banner de **Último Día de Mercado (Deadline Day)** el `31 Ago` / `31 Ene` con reloj de 24h hasta las `00:00`.
- **Ordenación por columnas en Plantilla (`src/App.tsx`, `src/App.css`):** clic en cualquier cabecera (`Jugador`, `Pos`, `OVR`, `POT`, `PJ`, `MIN`, `G`, `A`, `xG`, `Nota`, `TA/TR`, `Salario`, `Fin`, `Estado`) para alternar orden ascendente/descendente, y clic en `Rol` (o `Auto-11`) para volver al orden de formación / arrastrar y soltar.

## [0.4.0-alpha] - 2026-12-04
### Añadido
- **Plantilla en Vivo ampliada (`src/App.tsx`, `bridge-lua/touchline_bridge.lua`, `src-tauri/src/bridge/mod.rs`):**
  - Estadísticas de temporada en vivo (`PJ`, `MIN`, `G`, `A`, `xG`, `Nota`, `TA/TR`) y salario semanal por jugador.
  - Menú contextual completo en Plantilla con posicionamiento inteligente (hacia abajo por defecto y hacia arriba si no cabe en el viewport): **Ver ficha**, **Cambiar dorsal**, **Transferible**, **Cedible**, **Renovar** (negociación interactiva con el representante, salario, años, prima y cláusula), **Capturar cara 3D**, **Bajar al B** (envío al equipo filial `112264`) y **Liberar jugador**.
  - Página dedicada de **Ficha del Jugador** (sustituyendo al modal emergente) con cabecera espaciosa en bloques (dorsal, edad, altura, pie hábil, estrellas amarillas 1–5 para filigranas y pierna mala, valor, salario y contrato), estadísticas en vivo, desglose por competición (`Liga`, `Champions`, etc. vía `GetCompetitionNameByObjID`), estado y moral del jugador con caras expresivas (`Muy feliz`, `Contento`, `Neutral`, `Descontento`), botones de acción rápida y los 34 atributos.
  - Ordenación por **formación** (`4-3-3`, `4-4-2`, `4-2-3-1`, `4-5-1`, `3-5-2`, `5-3-2`, `3-4-3`, `4-1-4-1`) y **reordenación por intercambio directo al arrastrar** (*drag & drop* con ratón compatible con WebView2) en **Plantilla** con etiquetas de `1·POR`..`11·DC`, `SUP` (9 suplentes), `1º EQ` y `RES`.
  - Gestión de dorsales con **Regla 1–25** (porteros en `1`, `13`, `25`; jugadores de campo nunca `1` ni `13`) desde el menú contextual (**Cambiar dorsal**) y el botón **Dorsales 1–25**, sincronizados con `teamplayerlinks` en EA FC 25.
- **Dorsal en el círculo de avatar (`src/App.tsx`):** sustituido el círculo de iniciales por el número de dorsal del jugador en todas las secciones (`Plantilla`, `HUB de Fichajes` y `Ficha del Jugador`) cuando no hay render 3D.

### Mejorado
- **Precios y sueldos calibrados a la escala real de EA FC 25 (`src-tauri/src/db/queries.rs`, `src/App.tsx`):** ajustadas las fórmulas de valoración (`estimate_market_value`) y salario semanal (`estimate_weekly_wage`) para reflejar cifras realistas (ej. OVR 85 ≈ 55–65 M€ y ~210 k€/sem), priorizando además `players.market_value` y `players.wage` guardados en SQLite cuando están disponibles.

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
