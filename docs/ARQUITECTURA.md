# Touchline FC — Arquitectura y Hoja de Ruta

## 1. Visión General
**Touchline FC** es una aplicación de escritorio portátil para Windows (estilo *Football Manager*) que convierte el **Modo Carrera de EA FC 25** en un simulador de fútbol más denso, realista y personalizable.

**EA FC 25** actúa como motor de partidos, competiciones y generación visual (*regens*, caras, gráficos de liga/Europa), mientras que **Touchline FC** gobierna desde fuera:
- **Dificultad dinámica por rival y contexto** (ajustando parámetros del motor en caliente con `GameplayAttribulator` y fatiga/atributos pre-partido).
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
- **Flujo Pre-Partido (`ABOUT_TO_ENTER_PREMATCH`):**
  1. Rust calcula fatiga acumulada, moral y modificadores de dificultad dinámica según rival, localía e importancia del encuentro, escribiendo `match_setup.json`.
  2. El puente Lua lee `match_setup.json` e inyecta en memoria ajustes de `GameplayAttribulator`, `SetPlayerFitness(pid, val)` y modificadores temporales de atributos.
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
- `career_rules`: configuración personalizable de realismo por partida.

---

## 5. Hoja de Ruta (Roadmap)

### Fase 0: Validación del Bridge *(Completada)*
- Validación de lectura/escritura en `LE.db` con guarda `safe_first_record(t)`.
- Confirmación de eventos `ABOUT_TO_ENTER_PREMATCH`, `USER_MATCH_COMPLETED_IN_TOURNAMENT` y `DAY_PASSED`.
- Exportador semilla CSV directo desde memoria (`touchline_export_seed.lua`) sin depender de herramientas externas.

### Fase 1: Esqueleto Tauri + SQLite + Importador *(Siguiente)*
1. Inicializar proyecto **Tauri v2 + React + TypeScript**.
2. Configurar `rusqlite` con migraciones iniciales y modo WAL.
3. Implementar en Rust el importador de CSVs semilla (`Nueva Carrera` → genera archivo `.db`).
4. Implementar el *file watcher* en Rust sobre `%USERPROFILE%\Documents\TouchlineFC\bridge\`.

### Fase 2: Motor de Simulación, Economía y Dificultad Dinámica
1. Simulador en paralelo (Rust + `rayon`) para estadísticas detalladas de ligas IA.
2. Sistema de fatiga, moral, lesiones, economía/FFP y curvas de desarrollo.
3. Generador de `match_setup.json` con sliders `GameplayAttribulator` dinámicos.

### Fase 3: Interfaz de Mánager (React)
1. Dashboard principal (próximo partido, clasificación, finanzas, noticias).
2. Gestión de Plantilla, Tácticas y Plan de Desarrollo realista.
3. Centro de Estadísticas Históricas y Ojeo / Mercado de Fichajes.
