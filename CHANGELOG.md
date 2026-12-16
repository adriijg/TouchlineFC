# Changelog

Todos los cambios relevantes, nuevas funcionalidades y correcciones de errores de **Touchline FC** se documentan en este archivo siguiendo el formato [Keep a Changelog](https://keepachangelog.com/es-ES/1.0.0/) y versionado semántico.

## [Unreleased]
### Añadido (segunda pasada, pendiente de probar en EA FC 25)
- **Hablar con el jugador, perfil de club, eliminatorias, archivo de temporadas, récords corregidos y motores experimentales apagables** (simulación otras ligas y OVR por rendimiento, solo vista previa).
- **Avisos de buzón:** sanciones por acumulación, resumen post-partido y respuestas de charlas.
- **Actas:** estructura de posesión/tiros/eventos preparada; sin datos del bridge se muestra como tal, sin inventar.
- **Formaciones:** 3-4-2-1 y 4-3-1-2 añadidas; pizarra valida idea, avisa fuera de posición y resto de banquillo.

### Corregido (segunda pasada)
- **Bridge Lua:** `safe_first_record` antes de uso, comandos con `pcall`+ack de error, fitness sin capar a 80, escritura JSON atómica segura, links sin duplicar, validación de rangos/tipos y `is_played` unificado.
- **Rust:** migraciones versionadas (`user_version`), sin campeones ficticios, pendientes que no se marcan ejecutados si el bridge falla, IDs de comando únicos con lock, validación general y fechas civiles reales.
- **Frontend:** posiciones EA 0–27 completas, dorsales 1–25 sin duplicados, no registrar operaciones si el envío falla, sin doble aviso ACK, fuga de estado entre equipos/partidas, balance de carrera solo de tu club, mercado/próximos partidos unificados, buzón que no marca aceptado si falla, bloqueo de fichar/ceder a jugador propio o cesión de agente libre, xG estimado marcado ≈, editor que no inventa atributos, enlace de partidos por fecha+equipos+competición y modal con scroll.

### Añadido
- **Centro de mando estilo Football Manager en Inicio · HUB (`src/App.tsx`, `src/App.css`, `src/utils/managerInsights.ts`):** tarjetas de próximo partido, posición, presupuesto/mercado y alertas; agenda con los próximos 5 partidos; estado y cuenta atrás de la ventana de fichajes; panel de problemas con apercibidos, contratos por expirar, descontentos, lesiones y promesas por vencer.
- **Objetivos y confianza del Club (`src/App.tsx`, `src/App.css`, `src/utils/managerInsights.ts`):** barras de confianza de Directiva, Afición y Vestuario y objetivos calculados desde clasificación, economía, promesas y moral sincronizadas. Son una capa de Touchline FC y no sustituyen a los objetivos internos de EA FC 25.
- **Forma y Moral en Plantilla (`src/App.tsx`, `src/App.css`):** columnas ordenables separadas; la forma se estima con el parte médico activo y la carga de minutos de los últimos 14 días.
- **Pizarra táctica e idea de juego (`src/components/TacticalPitch.tsx`, `src/App.tsx`, `src/App.css`):** campo visual con el XI y banquillo según el orden actual, caras 3D cuando existen, acceso directo a la ficha y controles persistentes por club de mentalidad, presión, línea defensiva, estilo de pase y ritmo. Aplicar automáticamente esa idea a los sliders de EA FC 25 queda pendiente de validar en el juego.
- **Mercado centrado en la temporada actual y récords de Carrera (`src/App.tsx`, `src/App.css`):** la actividad de fichajes abre por defecto en la temporada en curso, manteniendo el histórico completo en el selector; Carrera añade balance V/E/D, goles, mayor victoria registrada, líderes actuales de partidos/goles/asistencias y trofeos sincronizados.
- **Tests de lógica de mánager (`src/utils/managerInsights.test.ts`, `package.json`):** `npm test` cubre agenda, ventanas de mercado, alertas, forma estimada y objetivos.

## [0.5.0] - 2026-12-16
### Añadido
- **Calendario completo de temporada, UEFA Champions League en vivo y caché persistente en SQLite (`bridge-lua/touchline_bridge.lua`, `src-tauri/src/db/mod.rs`, `src-tauri/src/commands/mod.rs`, `src/App.tsx`, `src/App.css`):**
  - Lectura directa desde `MainHubManager (59) + 0xE8` (380 partidos de LaLiga J1–J38) y `MainHubManager (59) + 0x160` (144 partidos de fase liga de **UEFA Champions League** con sus 36 equipos y 8 jornadas).
  - Nueva arquitectura con SQLite como capa intermedia (`career_fixtures_cache` y `live_standings_cache`) para que nunca se pierdan clasificaciones ni partidos al cambiar de día o menú en EA FC 25.
  - Reconciliación automática de actas post-partido (`reconcile_orphan_state_diff_dates`) y fusión de duplicados en el mismo día, evitando desfases al avanzar de fecha.
  - Menú contextual con clic derecho en el **Calendario**: **Ver acta del partido**, **Editar información del partido** (`update_calendar_fixture`) y **Añadir partido en este día** (`add_manual_calendar_fixture` con enlace automático de minutos, goles, asistencias y notas reales de EA FC 25).
  - Rediseño visual del Calendario: tarjetas con escudo grande, marcador **Local - Visitante** (`CASA` / `FUERA`), código de color y badge por competición (`LIGA`, `UCL`, `COPA`, `SUP`), **Próximos Partidos** arriba, leyenda y fechas clave de mercado al pie.
- **Competiciones con botones horizontales y filtro Mis competiciones / Otras competiciones (`src/App.tsx`, `src/App.css`):**
  - Navegación por botones clicables horizontales (`.comp-pills-bar`), separación de **Mis competiciones** vs **Otras competiciones**, visor **Jornada a Jornada** (`‹ Jornada N ›`) y listas completas de líderes estadísticos (hasta 600 jugadores con scroll interno).
- **Carga masiva de caras 3D en Plantilla (`src/App.tsx`):**
  - Nuevo botón **Cargar caras** en la barra de **Plantilla en Vivo** y actualización en **Mi Club** para capturar los renders 3D de toda la plantilla completa de una vez.
- **Clasificaciones en tiempo real, calendario real de la temporada y escritura real de nombres en EA FC 25 (`bridge-lua/touchline_bridge.lua`, `src/App.tsx`):**
  - Lectura directa en RAM desde `StandingsViewManager + 0x30 → +0x28` (stride `0x140`) de los partidos reales de la temporada (fecha, hora, local, visitante, competición, marcador y estado jugado/pendiente), alimentando el **Calendario** y calculando en tiempo real las **clasificaciones de liga** (`PJ, G, E, P, GF, GC, DG, PTS`).
  - Corregida la llamada a `MEMORY:WriteBytes` (ahora pasa tabla de bytes `{0, ...}`) en `safe_set_string_field` y en el `AddRecord` T3DB de `editedplayernames`, habilitando la edición real en vivo de nombre, apellido, apodo y nombre en camiseta dentro de EA FC 25.
- **Editor de Jugador en la Ficha (`bridge-lua/touchline_bridge.lua`, `src-tauri/src/commands/mod.rs`, `src-tauri/src/lib.rs`, `src/App.tsx`, `src/App.css`):**
  - Nuevo botón **Editar jugador** en la cabecera de la ficha de cualquier futbolista con modal de 3 pestañas: **Información** (OVR, POT, posición, pie hábil, altura, peso, filigranas, pierna mala, dorsal, contrato, salario), **Estadísticas** (los 34 atributos agrupados con ajuste rápido `-3/+3` por bloque) y **Aspecto físico** (preparado para edición visual 3D en el juego con campos numéricos ya habilitados en Lua).
  - Persistencia inmediata en SQLite (`update_player_in_db`) y aplicación en caliente en **EA FC 25** mediante la acción `edit_player`.
  - Corregido el error de serialización JSON (`known_comps` con claves de texto) en `touchline_probe_memory_comps.lua`.
- **Optimización drástica del autorun/bridge Lua, barra lateral más compacta y sonda segura de memoria (`bridge-lua/touchline_autorun.lua`, `bridge-lua/touchline_bridge.lua`, `bridge-lua/probes/touchline_probe_memory_comps.lua`, `src-tauri/src/bridge/mod.rs`, `src/types/career.ts`, `src/App.tsx`, `src/App.css`):**
  - `touchline_autorun.lua` ahora carga `touchline_bridge.lua` una sola vez en RAM (`TOUCHLINE_RUN`) en lugar de ejecutar `dofile` desde disco en cada evento, e introduce sincronización en dos niveles: **sync ligero (`fast_sync`, ~35 KB)** en cambios de día/prepartido y **sync completo** solo al entrar al HUB, tras completar partidos (`POST_MATCH_REPORTS_DISPLAYED`), al pulsar manualmente o cada 10 días / ≥90s; en `SCREEN_HAS_DONE_LOADING` solo comprueba `command.json` sin re-exportar.
  - Fusión incremental en `App.tsx` cuando llega `partial: true`, conservando `standings`, `all_player_stats`, `player_links` y `transfer_history` en memoria.
  - Reorganización de la barra lateral: **Masculino / Femenino** movido dentro de **Ajustes**, y **⚙ Ajustes** + **⇄ Partida** integrados dentro del recuadro **Puente EA FC 25**.
  - Sonda de solo lectura `touchline_probe_memory_comps.lua` para localizar vectores `eastl::vector` de clasificaciones en tiempo real y calendario real de partidos en los managers de Modo Carrera.
- **Registro real de minutos partido a partido y archivo de Partidos Disputados en el Calendario (`bridge-lua/touchline_bridge.lua`, `src-tauri/src/db/mod.rs`, `src-tauri/src/commands/mod.rs`, `src-tauri/src/lib.rs`, `src/types/career.ts`, `src/App.tsx`, `src/App.css`):**
  - Persistencia en `player_match_minutes` de la fecha, minutos reales jugados, nota y posición de cada encuentro desde `career_playermatchratinghistory`, mostrando en la **Ficha del Jugador** el listado **Registro real por partido** enlazable con el partido.
  - Tablas SQLite `played_matches`, `played_match_players` y `match_stat_snapshots` (`sync_played_matches_from_state`, `record_match_result_payload`, `list_played_matches`, `get_player_match_minutes_history`) para capturar automáticamente al finalizar cada partido en **EA FC 25** (`USER_MATCH_COMPLETED_IN_TOURNAMENT` / `match_result.json` y diffs de `GetPlayersStats`) el marcador (`user_goals - opp_goals`), competición, goleadores, asistentes, tarjetas, paradas, MVP y minutos exactos, además de reconstruir partidos previos ya presentes en `career_playermatchratinghistory`.
  - Nuevo bloque **Partidos Disputados** y etiquetas clicables en las celdas del **Calendario** que abren el modal **Detalle del Partido**.
  - Eliminado el reparto proporcional estimado en **Rendimiento y Competiciones** cuando el jugador disputa 2 o más competiciones (muestra `—` salvo minutos reales capturados por competición, conservando el `MIN` total exacto).
- **Separación estricta de Selecciones Nacionales vs Clubes (`src-tauri/src/db/mod.rs`, `src-tauri/src/db/importer.rs`, `src-tauri/src/db/queries.rs`, `src-tauri/src/commands/mod.rs`, `bridge-lua/touchline_bridge.lua`, `src/App.tsx`):**
  - Columna `is_national_team` en `teams` con detección automática de ligas internacionales (`78`, `2136`) y selecciones masculinas/femeninas (`1300–1499`, `113000–113999`, etc.), excluyéndolas totalmente de `load_candidate_clubs`, `inbox_messages`, `pending_transfers` y traspasos en Lua.
  - Detección en vivo (`is_national_team`) si el mánager dirige una selección: se permite gestionar la selección y jugar partidos pero se bloquean fichajes, cesiones y ofertas de clubes.
- **Perfil médico, molestias ("tocado") e infiltración táctica (`src-tauri/src/engine/injuries.rs`, `src-tauri/src/commands/mod.rs`, `bridge-lua/touchline_bridge.lua`, `src/App.tsx`):**
  - Curva realista menos frecuente (enfriamiento mínimo entre partes y menor tasa base), predominio de molestias leves (`knock` al 55–70% de fitness) en pretemporada/arranque y pico de carga entre febrero y abril.
  - **Infiltración para partido (`infiltrate_player_injury`):** desde el **Buzón** o **Enfermería**, permite alinear al 100% de forma al jugador en un encuentro importante asumiendo más días de recuperación tras el partido (`+4` a `+11` días).
  - Control estricto de ofertas entrantes fuera de ventana de fichajes (enfriamiento de 9 días si hay transferibles/cedibles y 18 días si no).
  - Perfil médico persistente (`get_squad_medical_profiles`) basado en carga de minutos, partidos e historial completo de `player_injuries` (`Resistente · Rara vez se lesiona`, `Propenso a lesiones` y secuelas de rodilla tras cruzado/menisco), visible en la **Ficha del Jugador**.
  - Reparado el reparto proporcional de minutos reales por competición (`compRows`) eliminando el cálculo de `76'` por partido en copas/Supercopa, limpieza de estados duplicados en **Plantilla** y evolución de portada a **Inicio · HUB**.
- **Acuerdos diferidos y ejecución exclusiva en ventanas de mercado (`src-tauri/src/db/mod.rs`, `src-tauri/src/commands/mod.rs`, `src-tauri/src/lib.rs`, `src/types/career.ts`, `src/App.tsx`):**
  - Se permite negociar fichajes, ventas y cesiones en cualquier momento de la temporada, pero las operaciones entre clubes fuera de ventana (`15/6–31/8` en verano y `1/1–31/1` en enero) quedan registradas como **preacuerdos** en SQLite (`pending_transfers`) para la siguiente apertura oficial (`15/6` o `1/1`), salvo agentes libres o renovaciones de contrato.
  - Al alcanzarse la fecha de apertura de ventana en **EA FC 25**, `process_due_pending_transfers` ejecuta automáticamente en cola los traspasos/cesiones pendientes (`transfer_player`, `sell_player`, `loan_player`), actualiza `players.team_id`, registra el movimiento en `club_transfer_history` y `player_movements`, y envía confirmación al **Buzón**.
  - Badges `ACORDADO → fecha` en **Plantilla** y bloque **Acuerdos cerrados para el próximo mercado** en **HUB de Fichajes → Historial** con opción de cancelación antes de su fecha efectiva.
- **Histórico por Temporada de Jugadores, Historial de Fichajes y Badges en Plantilla (`src-tauri/src/db/mod.rs`, `src-tauri/src/commands/mod.rs`, `src/App.tsx`, `src/App.css`):**
  - Badges visuales `TRANSF.` y `CEDIBLE` junto al nombre del jugador en **Plantilla** y en la cabecera de su **Ficha**, con actualización optimista instantánea (`toggleSquadListing`) al marcar/desmarcar desde el menú contextual.
  - Tabla SQLite `player_season_history` y archivado automático (`save_player_season_snapshot`) por temporada (`YYYY/YY`), con bloque **Histórico por Temporada** dentro de la **Ficha del Jugador**.
  - Tabla SQLite `club_transfer_history` y nueva vista **Historial** dentro de **HUB de Fichajes** con lectura directa de memoria de `FCECareerModeTransferManager` (fichajes y cesiones de tu club y de clubes de la IA en EA FC 25, con filtro **Todos (incl. IA)** / **Solo mi club**), además de registro automático de operaciones en Touchline FC, filtros por temporada y balance económico (`Total gastado`, `Total ingresado`, `Balance neto`).
- **Simulador Realista de Lesiones y Enfermería (`src-tauri/src/engine/injuries.rs`, `src-tauri/src/db/mod.rs`, `src-tauri/src/commands/mod.rs`, `src/App.tsx`):**
  - Motor realista de lesiones (`simulate_realistic_injuries`) ponderado por carga de minutos jugados y `fatigue_multiplier`: más frecuentes que EA FC 25 por defecto pero mayoritariamente cortas (62% leves de 3–10 días, 28% moderadas de 11–28 días y 10% graves de 30–88 días).
  - Persistencia en SQLite (`player_injuries`), evaluación automática diaria al avanzar fecha y sincronización en vivo con EA FC 25 (`set_fitness` a `15` durante la baja y restauración automática a `95` al recibir el alta médica).
  - Panel de **Enfermería** y botón **Simular parte médico** en **Plantilla**, con avisos en **Buzón** (`injury_report`, `recovery_report`), badge de baja en la tabla y opción **Infiltrar / Forzar** (con 35% de riesgo de recaída).
  - Ajuste en caliente de parámetros de lesiones del motor de partidos de EA FC 25 (`apply_injury_gameplay` vía `GameplayAttribulator` en `bridge-lua/touchline_bridge.lua`) con controles de **Frecuencia** y **Gravedad** en **Enfermería**.
- **Negociación de ofertas entrantes, cesiones y Sistema de Promesas (`src-tauri/src/engine/inbox.rs`, `src-tauri/src/db/mod.rs`, `src-tauri/src/commands/mod.rs`, `src/App.tsx`, `src/App.css`):**
  - Selección realista de clubes compradores/cesionarios desde SQLite comprobando **necesidad táctica en la posición** (cantidad y mejor OVR en ese puesto) y **capacidad presupuestaria/nivel deportivo** real, excluyendo selecciones nacionales.
  - Sustitución de los botones directos por **Negociar** con modales interactivos:
    - **Oferta de traspaso entrante** (`negotiate_incoming_transfer`): ajuste por porcentajes de contraoferta, cláusula de futura venta (%) y medidor de paciencia del club comprador.
    - **Oferta de cesión entrante** (`negotiate_incoming_loan`): negociación más exigente con duración (6 meses / 1 año / 2 años), reparto salarial (%) y opción de compra (sin opción / opcional / obligatoria + importe).
  - **Sistema de Promesas (`player_promises`):** al prometer minutos a un jugador descontento se registra su línea base de minutos con un plazo de 30 días; al simular o evaluar promesas, si cumple los minutos agradece el cumplimiento (`promise_kept`), y si expira el plazo sin jugar pierde la confianza en el mánager y pide salir del club (`broken_promise`).
### Corregido
- **Sincronización integral SQLite ↔ EA FC 25 (`bridge-lua/touchline_bridge.lua`, `src-tauri/src/bridge/mod.rs`, `src-tauri/src/commands/mod.rs`, `src/App.tsx`):**
  - Exportación completa de `player_links` (`teamplayerlinks`: `ea_player_id`, `ea_team_id`, `jersey`) en `career_state.json` y sincronización transaccional (`sync_live_world_to_db`) hacia SQLite (`team_id`, `jersey_number`, `ovr`, `pot`, `wage`, `contract_until`).
  - Actualización inmediata de dorsales en SQLite (`update_player_jerseys_in_db`) al usar **Cambiar dorsal** o **Dorsales 1–25**, y visualización del dorsal y club en vivo en la cabecera de la **Ficha del Jugador**.
  - Registro automático del club de procedencia en `player_season_history` también desde `record_transfer_in_db` y recarga reactiva del **Histórico por Temporada** y **HUB de Fichajes**.
  - Tabla SQLite `player_movements` (**Movimientos de mercado**) que registra cualquier traspaso, cesión, cláusula (duración, opción/obligación de compra, % futura venta, salario) o cambio de club detectado al sincronizar, fichar o vender, con backfill automático de precios desde `club_transfer_history` y limpieza de detecciones fantasma.
  - Atribución de estadísticas por club dentro de la misma temporada (`upsert_club_scoped_season_stat`, `list_prior_club_season_stats`, fix de alcance de `all_players_agg` en `touchline_bridge.lua`): las estadísticas previas a un traspaso se congelan en el club de origen y tanto **Plantilla** como **Rendimiento y Competiciones** y el **Histórico por Temporada** muestran únicamente el rendimiento neto por cada club.
- **Estabilidad del puente Lua y prevención de cierres al cargar Modo Carrera (`bridge-lua/touchline_autorun.lua`, `bridge-lua/touchline_bridge.lua`):**
  - Diagnóstico de `CrashDump` (`0xC0000005` en `FCLiveEditor.DLL`): múltiples hilos de `FC25.exe` entraban simultáneamente en `post__CareerModeEvent` sobre el mismo `lua_State`. Se añade whitelist estricta de eventos seguros (`ENTERED_HUB_FIRST_TIME`, `DAY_PASSED`, `ABOUT_TO_ENTER_PREMATCH`, `USER_MATCH_COMPLETED_IN_TOURNAMENT`, `SCREEN_HAS_DONE_LOADING`), guardia de reentrada `TOUCHLINE_AUTORUN_BUSY`, eliminación de closures por fila en `teamplayerlinks` y exportación bajo demanda de `player_links`.
- **Calibrado de lesiones, ofertas del buzón y cuenta atrás diaria de bajas (`src-tauri/src/engine/injuries.rs`, `src-tauri/src/engine/inbox.rs`, `src-tauri/src/commands/mod.rs`, `src/App.tsx`):**
  - Fechas reales de calendario gregoriano en `add_days_dd_mm_yyyy` y `days_between_dd_mm_yyyy` (corrige saltos de mes como `31/8` → `1/9`) y cálculo dinámico de días restantes (`remaining_days` / `getRemainingInjuryDays`) tanto en los badges de **Plantilla** como en **Enfermería**, con alta automática al llegar la fecha prevista.
  - Reducción realista de frecuencia diaria de lesiones automáticas (~1 cada ~19 días, máx. 1 diaria y tope de 3 bajas activas simultáneas; ajuste en juego `1.15x`) dependientes de la carga real de minutos (temporada + últimos 14 días) y del momento de la temporada (pretemporada, invierno europeo y tramo final), junto con equilibrio del ritmo de ofertas del buzón.
  - Lectura real de minutos jugados desde `career_playermatchratinghistory` y `career_playerlastmatchhistory` en [touchline_bridge.lua](file:///e:/Proyectos/TouchlineFC/bridge-lua/touchline_bridge.lua) con persistencia acumulada por partido en SQLite (`player_match_minutes`), evitando estimar 76' por partido cuando el jugador disputa los 90'.
- **Estabilidad en renovaciones y traspasos en vivo (`bridge-lua/touchline_bridge.lua`):**
  - Comprobación obligatoria de `IsInCM()` y acotación segura (`safe_set_int_field` dentro del rango `min`/`depth` de `fld_desc`) en `renew_contract` para evitar corrupción de bitfields y cuelgues del juego al renovar contratos.
  - Resolución en vivo del club real desde `teamplayerlinks` y limpieza previa (`DeletePresignedContract` / `TerminateLoan`) antes de ejecutar `TransferPlayer` o `LoanPlayer`.
### Añadido (anterior)
- **Sistema de Mensajería / Buzón (`src-tauri/src/engine/inbox.rs`, `src-tauri/src/db/mod.rs`, `src-tauri/src/commands/mod.rs`, `bridge-lua/touchline_bridge.lua`, `src/App.tsx`, `src/App.css`):**
  - Generador contextual de mensajes (`generate_inbox_batch`) a partir de la plantilla en vivo y el presupuesto del club: ofertas entrantes de traspaso (`transfer_offer`), ofertas de cesión (`loan_offer`), solicitudes de renovación (`renewal_request`), avisos de jugadores descontentos (`unhappy_player`) e informes de directiva/ojeo (`board_report`).
  - Persistencia en SQLite (`inbox_messages`) con estado (`unread`, `read`, `accepted`, `rejected`, `archived`), filtros por estado y contador de no leídos en la barra lateral.
  - Vista **Buzón** en 2 paneles con acciones reales conectadas al puente de EA FC 25: aceptar venta (`sell_player`, que ejecuta `TransferPlayer` y suma el ingreso al presupuesto de fichajes), aceptar cesión (`loan_player`), abrir negociación de renovación, declarar transferible/cedible, prometer minutos o ir a la ficha del jugador.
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
