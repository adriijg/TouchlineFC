# Touchline FC — Ideas y Hoja de Ruta Futura

Este documento recoge las funcionalidades pendientes e ideas de diseño propuestas para próximas versiones de **Touchline FC**.

---

## 1. Histórico de clasificaciones y competiciones *(Parcialmente implementado)*
- ✅ Clasificaciones en vivo de todas las ligas (`leagueteamlinks`) y progreso de copas del club (`career_competitionprogress`), con archivado manual por temporada en SQLite (`league_standings_history`) y visor de **Histórico** en **Ligas y Equipos**.
- Pendiente: archivado automático al cierre de temporada y clasificaciones completas de eliminatorias europeas/copas.

## 2. Histórico de estadísticas de cada jugador (todos los equipos) *(Implementado para tu plantilla)*
- ✅ Archivado automático por temporada (`player_season_history`) con `PJ`, `MIN`, `G`, `A`, `xG`, `Nota media`, `TA/TR` y porterías a cero, visible en el bloque **Histórico por Temporada** de la **Ficha del Jugador**.
- ✅ Historial completo de movimientos del club (`club_transfer_history`) en **HUB de Fichajes → Historial** (fichajes, ventas, cesiones, agentes libres y cartas de libertad con balance económico).
- Pendiente: archivar automáticamente también estadísticas simuladas de jugadores de otros clubes.

## 3. Simulación de estadísticas de otros jugadores y otras ligas
- **Problema actual:** EA FC 25 solo detalla en tiempo real las estadísticas de las competiciones que disputa el club del usuario.
- **Solución:** Motor de simulación en paralelo (Rust + `rayon`) que simule las estadísticas individuales (`PJ`, `MIN`, `G`, `A`, `xG`, `Nota`) de los jugadores de las demás ligas según su OVR, posición, rol, reputación del equipo y resultados de su liga.

## 4. Sistema de mensajería (Buzón / Inbox) *(Implementado)*
- Buzón interactivo estilo *Football Manager* donde **jugadores, representantes y otros clubes** puedan contactar con el mánager:
  - Ofertas entrantes de traspaso (`sell_player`) o cesión (`loan_player`) por jugadores de tu plantilla.
  - Peticiones de renovación, mejora salarial o avisos de descontento (`unhappy_player`) con respuesta directa (negociar renovación, prometer minutos, declarar transferible/cedible).
  - Informes de directiva y ojeo (`board_report`) persistidos en SQLite (`inbox_messages`). *(Pendiente en futuras iteraciones: avisos automáticos de lesiones, sanciones y resúmenes post-partido).*

## 5. Simulador realista de lesiones *(Implementado)*
- Ajustar la frecuencia y duración de las lesiones frente al comportamiento por defecto de EA FC 25:
  - **Más frecuentes** (sobrecargas musculares, golpes, roturas leves por acumulación de minutos/fatiga y `fatigue_multiplier`).
  - **Menos longevas** (62% leves de 3–10 días, 28% moderadas de 11–28 días, reservando las bajas largas a casos excepcionales).
- Persistencia en SQLite (`player_injuries`), evaluación automática diaria, parte médico en **Plantilla** (**Enfermería**) y **Buzón**, opción de infiltración con riesgo de recaída y sincronización de fitness (`set_fitness`) con EA FC 25.

## 6. Sistema realista de Overall basado en estadísticas y rendimiento
- Reducir el peso del **potencial (POT) estático** para evitar que prácticamente todos los jóvenes alcancen medias de 88–94 de forma automática.
- Hacer que el crecimiento y el declive del **OVR** dependan principalmente de:
  - **Minutos jugados** y titularidad real.
  - **Rendimiento en el campo** (`Nota media`, `G`, `A`, `xG`, porterías a cero).
  - **Edad y contexto competitivo** (categoría de la liga y nivel del rival).

## 7. Calendario y simulación de días desde el HUB
- Vista de **Calendario** con los próximos partidos, competiciones, cierres de mercado y eventos clave de la temporada (`career_schedule`, `career_calendar`).
- Posibilidad de **simular días / avanzar fechas** directamente desde Touchline FC hacia EA FC 25, deteniéndose automáticamente ante mensajes importantes, ofertas o días de partido.

## 8. Editor de jugadores
- Editor integrado en Touchline FC (estilo Live Editor / FM) para modificar atributos, posiciones, edad, dorsal, pie hábil, filigranas, pierna mala, contrato y rasgos/PlayStyles de cualquier jugador, sincronizando los cambios en vivo con EA FC 25 y SQLite.

## 9. Bugs conocidos / Pendientes de revisar
- **Sincronización de clubes en HUB de Fichajes tras ventas o traspasos en vivo:** tras vender o traspasar a un jugador (p. ej. desde Buzón o dentro de EA FC 25), puede seguir apareciendo en SQLite bajo su club anterior hasta sincronizar toda la tabla `teamplayerlinks` desde `LE.db`. Solución prevista: exportar/sincronizar el mapa completo `playerid -> teamid` en `career_state.json` (o delta de bajas de `liveState.squad`) y actualizar `players.team_id` en bloque en SQLite.
