# Touchline FC — Arquitectura y Hoja de Ruta

## 1. Visión General
**Touchline FC** es una aplicación de escritorio portátil para Windows (estilo *Football Manager*) que convierte el **Modo Carrera de EA FC 25** en un simulador de fútbol más denso, realista y personalizable.

**EA FC 25** actúa como motor de partidos, competiciones y generación visual (*regens*, caras, gráficos de liga/Europa), mientras que **Touchline FC** gobierna desde fuera:
- **Dificultad dinámica por rival y contexto** *(diseño futuro, no implementado)*: ajustaría parámetros con `GameplayAttribulator` y fatiga pre-partido cuando exista API validada en el juego.
- **Economía y Fair Play Financiero reales** (contabilidad propia en SQLite que sincroniza presupuestos en el juego).
- **Progresión y declive controlados** (curvas realistas por minutos, rendimiento y edad frente al crecimiento arcade nativo).
- **Historial ilimitado y mundo vivo completo** (registro permanente en SQLite de temporadas, traspasos, premios y simulación en paralelo de las ligas que el juego no detalla).

### Requisitos Clave
- **100 % Portátil:** ejecutable ligero sin servidores externos (`1 partida = 1 archivo .db` SQLite).
- **Datos Masivos e Infinitos:** soporte para decenas de miles de jugadores y décadas de historial sin pérdida de rendimiento.
- **Reglas Personalizables:** configuración de realismo por partida (tope salarial, severidad de fatiga/lesiones, dificultad dinámica y restricciones de mercado).

---

## 2. Stack Tecnológico
- **Framework de Escritorio:** Tauri v2 (bajo consumo de RAM para convivir con EA FC 25).
- **Backend / Motor de Simulación:** Rust + `rayon` (paralelismo nativo) + `notify` (*file watcher*).
- **Frontend:** React + TypeScript.
- **Base de Datos:** SQLite embebido (`rusqlite`, modo WAL activado).
- **Puente con EA FC 25:** Scripts Lua en **EA FC 25 Live Editor** comunicados mediante JSON en `%USERPROFILE%\Documents\TouchlineFC\bridge\`.

---

## 3. Arquitectura del Puente (Modo Carrera ↔ Touchline FC)
La comunicación es **File-based IPC (JSON compartidos)** acoplada a los eventos nativos de `CareerModeEvent` validados en Fase 0:

- **Directorio compartido:** `%USERPROFILE%\Documents\TouchlineFC\bridge\`
- **Flujo Pre-Partido (`ABOUT_TO_ENTER_PREMATCH`):** hoy el bridge reaplica fitness de lesionados activos (clamp 5–95) y parámetros de lesión validados. `match_setup.json` y la dificultad dinámica son **diseño futuro no implementado**: existen schemas de ejemplo en `bridge-lua/schemas/`, pero ningún flujo los genera ni los consume en producción.
- **Flujo Post-Partido (`USER_MATCH_COMPLETED_IN_TOURNAMENT` / `DAY_PASSED`):**
  1. Lua extrae automáticamente estadísticas (`GetPlayersStats()`, `career_playerlastmatchhistory`, `career_playermatchratinghistory`), contratos y estado del club, escribiendo `match_result.json` y `career_state.json`.
  2. Rust detecta los cambios en `bridge/`, ingesta las actas en SQLite, simula las estadísticas de las ligas IA y actualiza presupuestos/desarrollo para el siguiente bloque.

---

## 4. Diseño de Base de Datos (SQLite)
Regla fundamental: **Desacoplar los IDs internos de Touchline FC de los IDs de EA** para mantener continuidad histórica ilimitada.

### Tablas Principales
- `leagues`: `id`, `ea_league_id`, `name`, `country`, `tier`, `reputation`.
- `teams`: `id`, `ea_team_id`, `league_id`, `name`, `budget`, `wage_budget`, `reputation`, `stadium_name`.
- `players`: `id` (PK), `ea_player_id` (nullable), `team_id`, `first_name`, `last_name`, `birth_date`, `nationality`, `position`, `ovr`, `pot`, `stamina_fatigue`, `morale`, `market_value`, `wage`, `contract_until`, `is_retired`.
- `seasons`: `id`, `year_start`, `year_end`, `is_current`.
- `matches`: `id`, `season_id`, `league_id`, `matchday`, `date`, `home_team_id`, `away_team_id`, `home_goals`, `away_goals`, `is_played`, `is_user_match`.
- `player_match_stats`: `id`, `match_id`, `player_id`, `team_id`, `minutes_played`, `goals`, `assists`, `rating`, `yellow_cards`, `red_cards`, `xg`, `key_passes`.
- `player_season_stats`: agregados por `(season_id, player_id, team_id)` con índices compuestos `(season_id, player_id)` y `(match_id)`.
- `transfer_history`: `id`, `season_id`, `date`, `player_id`, `from_team_id`, `to_team_id`, `fee`, `transfer_type`.
- `negotiation_cooldowns`: bloqueo temporal (`days_blocked`, por defecto 5 días) cuando se rompen conversaciones con un jugador o club.
- `career_rules`: configuración personalizable de realismo por partida.

---

## 5. Hoja de Ruta (Roadmap)

### Fase 0: Validación del Bridge *(Completada)*
- Validación de lectura/escritura en `LE.db` con guarda `safe_first_record(t)`.
- Confirmación de eventos `ABOUT_TO_ENTER_PREMATCH`, `USER_MATCH_COMPLETED_IN_TOURNAMENT` y `DAY_PASSED`.
- Exportador semilla CSV directo desde memoria (`touchline_export_seed.lua`) sin depender de herramientas externas.

### Fase 1: Esqueleto Tauri + SQLite + Importador *(Completada — `v0.2.0-alpha`)*
1. Proyecto **Tauri v2 + React + TypeScript** inicializado.
2. `rusqlite` configurado con migraciones iniciales y modo WAL.
3. Importador transaccional en Rust de CSVs semilla (`Nueva Carrera` → genera archivo `.db`).
4. *File watcher* en Rust (`notify`) sobre `%USERPROFILE%\Documents\TouchlineFC\bridge\` e instalador/lanzador de Live Editor.

### Fase 2: UI HUB, Mercado y Motor de Negociación *(En progreso — `v0.3.0-alpha`)*
1. HUB principal completo (`Mi Club`, `Plantilla`, `HUB de Fichajes` con filtros tipo SoFIFA, `Ligas y Equipos`, `Reglas y Assets`) y gestión de carreras.
2. Motor de negociación realista en 2 fases (`src-tauri/src/engine/transfers.rs`) con cooldown de 5 días, agentes libres sin coste de traspaso y descuento real del presupuesto en EA FC 25.
3. Pendiente en Fase 2: simulador en paralelo (Rust + `rayon`) para ligas IA, curvas de desarrollo/declive, fatiga/lesiones y generador dinámico de `match_setup.json` *(diseño futuro)*.

### Fase 3: Pulido Avanzado de Mánager
1. Dashboard táctico y de finanzas con historial multi-temporada.
2. Plan de desarrollo realista y centro de estadísticas históricas.
