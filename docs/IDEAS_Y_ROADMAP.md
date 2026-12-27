# Touchline FC — Hoja de Ruta y Visión del Producto (Estilo Football Manager)

Este documento centraliza la arquitectura visual, las funcionalidades planificadas y los ajustes pendientes de **Touchline FC**, organizados por secciones y prioridad para ir implementándolos paso a paso.

> **Leyenda de estado:**
> - `[x]` Implementado y operativo
> - `[~]` Parcialmente implementado (falta ampliar o reenfocar)
> - `[ ]` Pendiente de implementar
> - **Prioridades:** `P1` (Esencial / Siguiente bloque) · `P2` (Importante) · `P3` (Pulido / Largo plazo)

---

## 1. Visión General y Estructura de Navegación (Estilo FM)

La aplicación evolucionará hacia una navegación por bloques inspirada directamente en **Football Manager**, separando claramente el trabajo diario, la plantilla, el mercado, la identidad del club y la trayectoria histórica:

1. **Inicio / HUB** *(Portada principal)*
2. **Buzón**
3. **Noticias** *(estilo FM, desde hechos reales; tercera pasada)*
4. **Plantilla** *(y Táctica, pizarra + stats en el mismo encuadre)*
5. **Fichajes** *(Mercado de la temporada actual)*
6. **Club** *(Identidad, directiva, afición y objetivos)*
7. **Carrera** *(Trayectoria histórica de tus temporadas)*
8. **Calendario** *(Agenda, próximos 5 partidos y ficha de partidos disputados)*
9. **Competiciones** *(Clasificaciones de ligas, Champions League, copas y partidos)*

---

## 2. Roadmap por Módulos (Pendiente y En Progreso)

### 🏠 Módulo A — Inicio / HUB Principal *(P1 · Reemplaza la vista simple actual de `Mi Club`)*
Primera pantalla al abrir el Modo Carrera, pensada como centro de mando rápido del mánager:
- [x] **Tarjetas resumen del club:** próximo partido (rival, competición, fecha y localía), posición actual en liga y presupuesto disponible.
- [x] **Calendario compacto en portada:** próximos 3–5 encuentros y cuenta atrás hacia cierres de ventana de mercado.
- [x] **Buzón rápido:** últimas conversaciones con jugadores/representantes y **ofertas entrantes** de traspaso o cesión pendientes de respuesta.
- [x] **Panel de alertas y problemas de plantilla:**
  - [x] **Apercibidos de sanción:** recuento de tarjetas amarillas acumuladas y aviso cuando a un futbolista le quede 1 tarjeta para cumplir ciclo.
  - [x] **Enfermería activa:** bajas médicas actuales con días restantes y fecha prevista de alta.
  - [x] **Alertas de contrato y vestuario:** jugadores en último año de contrato, promesas activas a punto de vencer y futbolistas descontentos.

---

### 🏟️ Módulo B — Club: Identidad, Directiva, Afición y Objetivos *(P1)*
Apartado propio para consultar la realidad institucional del club que diriges:
- [~] **Perfil e identidad del club:** presupuesto, masa salarial semanal/anual, competiciones, trofeos y últimas temporadas archivadas; estadio/capacidad «sin datos del bridge» (no expuesto por Lua). Pendiente de probar en el juego.
  - Resumen de las últimas temporadas del club, presupuesto de traspasos y masa salarial.
  - Estadio donde juega (nombre, capacidad), palmarés/trofeos ganados y competiciones que disputa esta temporada.
- [~] **Triángulo de confianza (Directiva · Afición · Plantilla):**
  - [~] **Ánimo de la Directiva + Objetivos mínimos:** metas obligatorias de liga, copa/Europa y economía. Si la confianza de la directiva cae demasiado, **tu puesto corre peligro** (aviso de cese).
  - [~] **Ánimo de la Afición + Objetivos de la grada:** metas secundarias (juego ofensivo, canteranos, resultados ante rivales históricos). Tienen menor peso directo sobre el despido, pero **si la afición está descontenta los jugadores rinden peor** (penalización en moral/gameplay).
  - [~] **Ánimo de la Plantilla:** cohesión general del vestuario. Si el vestuario se rompe, **los jugadores rinden por debajo de su nivel y la directiva cuestiona tu continuidad**.

---

### 👥 Módulo C — Plantilla y Táctica *(P1 · Ampliación de la vista actual)*
- [x] **Listado completo con estadísticas:** `PJ`, `MIN`, `G`, `A`, `xG`, `Nota media`, `TA/TR`, salario, fin de contrato y badges (`TRANSF.`, `CEDIBLE`, `ACORDADO`, lesión `+Xd`).
- [x] **Columnas de estado FM en tabla:** columnas ordenables **Forma** (estimada desde parte médico y minutos de los últimos 14 días) y **Moral** en Plantilla.
- [~] **Pizarra táctica e idea de juego:**
  - [~] Selección de formación y reordenación drag-and-drop del XI y suplentes.
  - [~] Poder probar distintos **sistemas/formaciones** sobre un campo táctico visual (4-3-3, 4-2-3-1, 3-5-2, etc.) y ajustar la **idea de juego / mentalidad** (presión, línea defensiva, estilo de pase) aplicando cambios al puente de EA FC 25 cuando sea compatible.

---

### 🧑‍💼 Módulo D — Ficha Detallada del Jugador *(P1 · Ampliación de la ficha actual)*
Al hacer clic en cualquier futbolista (propio o de otro club) se abre su perfil completo:
- [x] **Datos, atributos y rendimiento actual:** estadísticas de la temporada actual desglosadas por club y por competición (`player_competition_stats`: Liga, **UEFA Champions League**, **UEFA Europa League**, **UEFA Conference League**, etc.).
- [x] **Histórico por Temporada e Histórico de Clubes:** temporadas anteriores (`player_season_history`) e historial completo de movimientos con clubes de origen/destino, tipo de operación y precio (`player_movements`).
- [x] **Estado físico y anímico visible:** indicador claro de **estado de forma** y **ánimo/motivación**, y si está lesionado mostrar **tipo de lesión y fecha exacta hasta cuándo estará de baja**.
- [x] **Acciones rápidas existentes:** declarar transferible, declarar cedible, renovar contrato, cambiar dorsal, fichar o pedir cesión.
- [x] **Hablar con el jugador:** motor contextual (`engine/talks.rs`) con desenlace según forma/minutos/rol/lesión/transferible, enfriamiento 7/14 días, promesa escalada por rol y moral efectiva Touchline ≈ aplicada en Plantilla/ficha/alertas/ánimo (no se escribe al juego, sin validar). Pendiente de probar en el juego. botón en la ficha para conversar directamente (motivar, felicitar por rendimiento, advertir por entrenamientos/actitud, gestionar promesas de minutos o salidas).
- [x] **Editor de jugadores (`P2`):** modificar atributos, posiciones, edad, dorsal, pie hábil, filigranas, pierna mala, contrato y PlayStyles con sincronización hacia EA FC 25 y SQLite.

---

### 🤝 Módulo E — Fichajes (Mercado de la Temporada Actual) *(P1 · Reenfoque de `HUB de Fichajes`)*
- [x] **Buscador global de jugadores:** base de datos completa filtrable por posición, estadísticas/atributos, OVR, POT, edad, nacionalidad, valor y fin de contrato.
- [x] **Negociación y ventanas de mercado:** poder negociar en cualquier momento, cerrando **preacuerdos** fuera de ventana que se ejecutan automáticamente al abrir enero o verano.
- [x] **Actividad de mercado de la temporada actual (sin histórico multi-temporada):**
  - En esta sección solo deben mostrarse **los fichajes/ventas/cesiones realizados o acordados durante la temporada en curso** (tanto de tu club como entre clubes de la IA).
  - **Separación de históricos:** eliminar/sacar de aquí el historial de temporadas pasadas; el histórico de por qué clubes ha pasado un jugador y cuánto costó cada traspaso se consultará exclusivamente en la **Ficha del Jugador** (y el resumen económico por años en **Carrera**).

---

### 📅 Módulo F — Calendario y Detalle de Partidos *(P1)*
- [x] **Vista mensual del calendario:** calendario con marcadores visuales (escudo + resultado), eventos y cuenta atrás de cierre de mercado (`Deadline Day 24h`).
- [x] **Lectura completa de partidos de la temporada:** todos los partidos de **LaLiga** (380 partidos, J1–J38) y **UEFA Champions League** (144 partidos, 8 jornadas) leídos desde `MainHubManager` y persistidos en SQLite (`career_fixtures_cache`); lectura automática de **Copa del Rey** y **Supercopas** conforme avanzan en la partida, más creación/edición manual desde el menú contextual del calendario.
- [x] **Vista de lista con los próximos partidos** (priorizada arriba junto al calendario mensual) y actualización de marcadores en tiempo real al completar partidos.
- [~] **Ficha detallada de partido disputado:** al hacer clic o clic derecho (**Ver acta del partido**) en un encuentro ya jugado, mostrar:
  - [~] **Captura automática de posesión, tiros a puerta y minuto exacto de cada gol:** estructura SQLite/Rust/UI preparada (`match_detail`, `match_events`); el bridge no expone API conocida, queda pendiente de probar/descubrir en el juego. al finalizar partidos nuevos en vivo.
  - [~] **Guardar goles, asistencias, paradas del portero y MVP por partido en todos los encuentros históricos** (actualmente los partidos de jornadas pasadas reconstruidos sin captura en vivo solo guardan minutos y notas).
  - Onces titulares y sustituciones de ambos equipos.
- [~] **Simulación de días desde Touchline FC (`P2`):** no aplicada al juego sin API segura; preparada/documentada, pendiente de probar en casa. avanzar fechas hacia EA FC 25 deteniéndose automáticamente ante mensajes críticos, ofertas o día de partido.

---

### 🏆 Módulo G — Competiciones (Clasificación y Partidos) *(P2 · Ampliación de `Ligas y Equipos`)*
- [x] **Clasificaciones de ligas en vivo**, jornadas (`‹ Jornada N ›`), selector de temporada `◀ Temporada ▶` en cabecera con campeón y líderes estadísticos (`Goleadores`, `Asistentes`, `P. a Cero`, `Amarillas`, `Rojas`, `Mejor Nota`) con caché persistente en SQLite (`live_standings_cache` y `league_standings_history` incremental).
- [x] **Filtro "Mis competiciones" vs "Otras competiciones" y botones clicables:** separación por defecto de las competiciones que disputa tu club (**LaLiga**, **UEFA Champions League**, **Copa del Rey**, **Supercopa**, **UEFA Super Cup**) frente a **Otras competiciones** organizadas en 5 categorías (`Ligas`, `Copas`, `Supercopas País`, `Competiciones Intercontinentales`, `UEFA SuperCup`) con banderas reales.
- [~] **Visor de Copas y Competiciones Europeas:** tarjetas de **Torneo del KO** agrupadas por ronda con escudos grandes y auto-registro de campeones al finalizar (`UEFA Super Cup`, `Copa del Rey`, `Supercopa de España` y ligas). Pendiente: cuadros eliminatorios a partir de febrero en UCL / UEL / UECL.
- [x] **Archivado automático en histórico y campeones:** persistencia incremental en `league_standings_history` y auto-registro de campeones en `league_champions` al completarse la competición.

---

### 📈 Módulo H — Carrera (Trayectoria del Mánager) *(P2 · Nuevo apartado)*
Sección dedicada al legado completo de tu partida:
- [~] **Resumen histórico de todas tus temporadas:** tabla cronológica con temporada, club entrenado, posición en liga, papel en copas/Europa, balance de goles, balance de fichajes y trofeos conquistados.
- [~] **Récords de la carrera:** fichaje más caro, mayor venta, jugador con más partidos/goles bajo tu mando, rachas y mejores campañas.

---

## 3. Motor de Simulación Realista y Bugs Conocidos

### ⚙️ Motores de Simulación Pendientes *(P2)*
- [x] **Simulación de estadísticas de otras ligas y competiciones europeas:** motor realista en Rust (`engine/league_sim.rs`) para todas las ligas extranjeras, **UEFA Europa League** (`224`) y **UEFA Conference League** (`225`), generando `PJ`, `MIN`, `G`, `A`, `xG`, `Nota`, `TA/TR` y `P.0` persistidos en `player_competition_stats` y `player_season_history`.
- [~] **Sistema realista de Overall (OVR) basado en rendimiento:** vista previa experimental apagable, no se aplica al juego/BD. Pendiente de probar en el juego. reducir el peso del **POT estático** para que los jóvenes no alcancen medias 88–94 automáticamente; hacer que el crecimiento y el declive dependan de minutos jugados, titularidad, nota media, goles/asistencias/porterías a cero y edad.

### 🐛 Bugs y Ajustes de Jugabilidad Pendientes *(P1)*
- [~] **Velocidad / ritmo del equipo frente a la CPU:** fitness ya no se capa a 80 (clamp 5–95, recuperados ≥80 salen de `active_injuries`); pendiente de probar en el juego. investigar por qué los jugadores del usuario se sienten más lentos que los rivales de la CPU durante los partidos (revisar `GameplayAttribulator` / fitness / parámetros de sprint o aceleración en el bridge Lua).
- [x] **Lectura robusta del calendario completo de EA FC 25:** resuelto sin bloqueos/crashes mediante lectura segura de `MainHubManager` + `StandingsViewManager` + caché SQLite (`career_fixtures_cache`).
- [x] **Avisos automáticos extra en Buzón:** sanciones por acumulación y resumen post-partido. Pendiente de probar en el juego. sanciones por acumulación de tarjetas y resúmenes automáticos post-partido.

---

## 4. Base Ya Implementada (Resumen)

*(El detalle técnico por versión se mantiene en [CHANGELOG.md](../CHANGELOG.md)).*
- [x] **Arquitectura base Tauri v2 + Rust + SQLite WAL + React + Bridge Lua** (`1 partida = 1 .db` portátil, importación CSV desde memoria del juego).
- [x] **Sistema de Mensajería (Buzón):** ofertas entrantes realistas por necesidad táctica y presupuesto, negociación interactiva de traspasos y cesiones (duración, reparto salarial, opción/obligación de compra), renovaciones y sistema de promesas de minutos.
- [x] **Preacuerdos y ejecución exclusiva por ventanas de mercado:** negociación abierta todo el año con ejecución automática en EA FC 25 al abrirse la ventana de **Enero (1/1)** o **Verano (1/7–31/8)**, salvo agentes libres y renovaciones.
- [x] **Simulador realista de lesiones y Enfermería:** bajas frecuentes pero mayoritariamente cortas, cuenta atrás real en días de calendario, infiltración con riesgo de recaída y sincronización de fitness en EA FC 25.
- [x] **Histórico por temporada y movimientos de mercado:** atribución de estadísticas por club dentro de la misma temporada, lectura real de minutos jugados (`career_playermatchratinghistory`), tabla `player_movements` y cambio de dorsales (`1–25` / `26–99`).


---

## Tercera pasada (2026-12-16, rama `muse`, pendiente de probar en EA FC 25)

- [x] **Noticias estilo FM:** pestaña entre Buzón y Plantilla, badge de importantes sin leer, últimas 3 en HUB, `news_items` idempotente por `dedupe_key`, backfill de temporada y generación desde resultados/fichajes/lesiones/sanciones/promesas/hitos/campeones/líder. Sin declaraciones inventadas.
- [x] **Plantilla:** pizarra sticky + tabla de stats en dos columnas ≥1200px, idea de juego horizontal, banquillo en chips, mini-stats en pizarra.
- [x] **Fuente única/dedupe:** `src/data/selectors.ts` + `engine/valuation.rs` espejo con tests; reset entre carreras; integridad BD, índices únicos, poda de fantasmas/ausentes, fixtures manuales protegidos, xG/minutos con procedencia.
- [x] **Motores calibrados:** lesiones por exposición, presupuesto de ofertas/ventana, precio por contrato, negociación con ruido y cláusula automática, condición continua, otras ligas Poisson y OVR continuo. Tests Monte Carlo con semilla fija.
- [~] **Pendientes honestos:** aplicar la idea táctica a los sliders de EA FC 25 (sin validar); escribir moral al juego (sin validar, no se hace); clave de fixtures sin competición en la PK (mitigado con poda + manuales); filas antiguas de xG sin procedencia distinguible; calibración fina de motores tras probarlos en partida real.

## Quinta pasada (2026-12-16, rama `muse`, pendiente de probar en EA FC 25)

- [x] **Conversaciones con decisiones:** diálogos por turnos estilo FM para charlas y cláusula pagada; el jugador responde según contexto real y el mánager elige tono en 3 decisiones, con rapport que modula moral efectiva y probabilidad de quedarse. Sesión persistida en `player_talks` (reanudar sin reroll), transcripción en Buzón, promesas/noticias reutilizadas.
- [x] **Liga sin hardcodear:** nombre de la liga del usuario desde la sincronización en HUB/leyendas/selectores; genérico neutro si no consta.
## Cuarta pasada (2026-12-16, rama `muse`, pendiente de probar en EA FC 25)

- [x] **Retener tras cláusula pagada:** hablar con el jugador ofreciéndole renovación inmediata (nueva cláusula incluida) o promesa de renovación registrada (90 días); decide según moral/minutos/rol/transferible/contrato/mejora salarial/edad-ambición/salto al comprador, sin reroll. Buzón + noticia + moral efectiva reutilizando sistemas existentes.


## Sexta pasada (2026-12-16, rama `muse`, pendiente de probar en EA FC 25)

- [x] **Rueda de prensa pre/post partido:** conversaciones por turnos con la prensa desde contexto real (rival, clasificación, racha, bajas, goleador, mercado); deltas Directiva/Afición/Vestuario con decaimiento en Club, Buzón + titular en Noticias, una por partido y tipo, reanudable sin reroll.
- [x] **Ojeo con informes:** ojeadores asignables por liga/posición/agentes libres/promesas/contratos por expirar; informes sobre jugadores reales sincronizados con OVR/POT estimados según capacidad del ojeador, nota A–E, recomendación y lista de objetivos enlazada al mercado.
- [x] **Academia/canteranos:** hornada por temporada en BD propia con progresión e informes del entrenador. Límite honesto: EA no permite crear futbolistas desde el bridge; la promoción reutiliza un agente libre/regen existente editando su identidad vía `transfer_player` + `edit_player` (a probar en casa).
- [~] **Pendientes honestos:** probar en EA FC 25 la promoción de canteranos (transfer+edit sobre agente libre), calibrar deltas de prensa y error de ojeo en partida real, y enlace completo `cargo test` en máquina con librerías GTK/WebKit.
- [ ] **Eliminatorias europeas simuladas (UCL / UEL / UECL):** generar cuadros de Play-offs (9.º–24.º), Octavos, Cuartos, Semifinales y Final a partir de febrero cuando avance la fecha de la partida, más registro automático del campeón en `league_champions`.
## Pasada merge develop + grids + integridad (2026-12-18, rama `muse`, pendiente de probar en EA FC 25)

- [x] **Merge `develop` → `muse`** reconciliando la divergencia local/GitHub sin perder el commit extra (perfil de clubes/Champions en vivo/escáner RAM) ni lo nuevo de develop (motor europeo/multicompetición); fast-forward sin conflictos.
- [x] **UI en grids:** editor de stats 2 por fila y grupos en rejilla, ficha 2 atributos por fila, `.cards-grid`/`.form-grid` en Ajustes/enfermería/ojeo/academia, noticias HUB/partidos/opciones de diálogo en grid; bugs visuales de moral/modales/clases sin CSS corregidos.
- [x] **BD fuente única:** formación/orden/idea táctica de `localStorage` a `meta` (`ui_pref:`) con migración; migración v3 con dedupe + índices únicos exactos en historial/movimientos/stats por partido.
- [~] **Fuera de BD por límite del bridge:** posesión/tiros/minuto de gol (sin API Lua conocida), moral no escribible al juego, simulación de días sin vía segura. Sin datos inventados.


## Pasada pantalla por pantalla (2026-12-18, rama `muse`, pendiente de probar en EA FC 25)

- [x] **HUB visual:** escudos reales del proyecto o fallback de iniciales/color en próximo partido, agenda inmediata y mini clasificación; últimas noticias en carrusel con arte grande y controles.
- [x] **Problemas y decisiones con memoria:** tras hablar, el aviso se quita temporalmente; acuerdos de renovar/revisar contrato/subir cláusula/revisar cesión persisten en BD y el aviso reaparece cuando toca revisar.
- [x] **Más interacciones con jugadores:** acordar contrato, el jugador pide salir, hablar de su cláusula y hablar de una cesión, reutilizando conversaciones con decisiones y Buzón.
- [x] **Noticias con criterio:** hitos menores solo de tu club, otros equipos solo 25+ goles; liderato solo tu liga/grandes ligas, cambio real y espaciamiento mínimo; derbis de tus partidos destacan. Arte por defecto SVG/CSS por tipo, sin hotlinks; estructura `payload_json.image_url` lista para fotos futuras.
- [x] **Navegación:** Ojeo dentro de Fichajes y Academia dentro de Plantilla como subpáginas; Academia UI con cantera real de EA, sin reintroducir simulación de canteranos en la interfaz (motor simulado antiguo inerte en backend).
- [ ] **Misión técnica — captura de datos de partido:** investigar con el escáner RAM de `develop` (u otra fuente real) posesión, tiros, tiros a puerta y minuto de gol/eventos; al capturarlos, guardarlos en BD asociados al partido (`match_detail`/`match_events`) y mostrar histórico de partidos anteriores. Sin datos inventados mientras no exista captura.

---

## Próximas implementaciones (2026-12-26)

- [x] **Editor de Equipaciones — Fase 1 (`Club → Equipaciones` y `Club → Crear nueva equipación`):** metadatos en vivo de `teamkits` y `competitionkits` (`teamtechid` + `teamkittypetechid`, slots `0..10`), hex editable, vista previa 2D SVG, gestor global de `player.lua` con nombres reales de clubes (`mods\legacy\data\fifarna\lua\assets\player.lua`), acceso directo a **FIFA Kit Creator** y botón **«Lanzar Mod Manager»**.
- [x] **Editor de Equipaciones — Fase 2 (importador Drag & Drop `.zip`, minikits Legacy `.dds` y compilador `.fifamod` nativo en Rust):** validado en EA FC 25 real (`FIFATOOL v29`, codificación BC1/BC3 + mipmaps, icono oficial de Touchline FC en Entry 0, minikits `DXT5 .dds` en `mods\legacy\data\ui\imgAssets\kits\`, persistencia automática de `teamkits`/`competitionkits` en `kit_overrides.json` al recargar carrera y activación en `FIFA Mod Manager.json`).
- [ ] **Editor de Equipaciones — Fase 3 (Launcher propio sin Mod Manager + visor 3D):**
  - **Launcher nativo de mods en Touchline FC:** montar directamente `FIFAModData` / catálogo de mods desde Touchline FC para no depender de FIFA Mod Manager como paso intermedio al reiniciar EA FC 25.
  - **Catálogo de GUIDs de kits sin `.fifamod` base:** poder generar equipaciones para cualquier club desde cero sin requerir un `.fifamod` base previo.
  - **Visor 3D interactivo (Three.js)** de las equipaciones dentro de Touchline FC + investigación de `player_kit.lua` y `ball.lua`.
- [~] **Lectura de otras ligas y competiciones activas (`fc25_save.rs` + `fc25_mem.rs`):**
  - El análisis del save `ManagerCareer*` (PoC en `tools/diagnose-career-save.mjs` + lector nativo Rust en `src-tauri/src/bridge/fc25_save.rs`, `65 ms`, solo lectura) confirmó y validó en el juego **UEFA Europa League (`C224`)** y **UEFA Conference League (`C226 → 225`)**, además de importar **LALIGA EA SPORTS (`C53`, `180/380`)**, **Copa del Rey (`C208`, `43` eliminatorias incl. los 16 Dieciseisavos)** y **UCL (`C223`)**, además de **Supercopa de España (`C225 → 90056`, 2 semifinales + final)** y **UEFA Super Cup (`C232 → 90226`)**.
  - Las ligas extranjeras no abiertas en *Otras ligas* (`C13`, `C19`, `C31`, `C16`, `C10`, `C308`) siguen teniendo `maxPJ=0` y `fx=0/0` **tanto en RAM como en el save** (necesitan simulación determinista o captura al abrirlas).
  - **Prioridad activa por competición:** `RAM (VT_B / TournamentStage) > Save > Simulación determinista` (comparando `maxPJ`, `played_fixtures` y `total_fixtures`).
  - `[ ]` **Experimento pendiente para otro día:** abrir Premier League en *Otras ligas*, guardar, avanzar 1 jornada sin volver a abrirla y volver a guardar para comprobar si se actualiza sola en el save o si queda congelada.
- [ ] **Cuadros eliminatorios UEFA (UCL / UEL / UECL):** generar cuadros de Play-offs (9.º–24.º), Octavos, Cuartos, Semifinales y Final a partir de febrero cuando avance la fecha de la partida, con registro automático del campeón en `league_champions`.


---

## Touchline Engine & Gameplay Mod (2026-12-27 · `v0.10.0`)

- [x] **Fase 1 — IA Rival Contextual + Laboratorio de Gameplay en caliente (`GameplayAttribulator`):** presets, 9 sliders maestros, adaptación automática al próximo rival (OVR, localía, competición, moral) y restauración 100 % reversible a EA Original (`Club → Motor & Gameplay Mod`).
- [x] **Fase 2 — Generador reversible de Reglas de Simulación y Modo Carrera (`dlc_FootballCompEng`):** instalación/desinstalación en 1 clic de `simsettings.ini`, `matchimportance.ini`, `transfers.ini`, `playergrowth.ini` y `playerretirement.ini` en `mods\legacy\dlc\`.
- [ ] **Fase 3 — Empaquetador `.fifamod` de Gameplay + IPC v2 por deltas (`< 1 ms`) + Adaptador FC 27:** exportar perfiles personalizados de gameplay como `.fifamod` independiente y aislar adaptadores de versión para futuras entregas de EA Sports FC.
