# Touchline FC — Ideas y Hoja de Ruta Futura

Este documento recoge las funcionalidades pendientes e ideas de diseño propuestas para próximas versiones de **Touchline FC**.

---

## 1. Histórico de clasificaciones y competiciones *(Parcialmente implementado)*
- ✅ Clasificaciones en vivo de todas las ligas (`leagueteamlinks`) y progreso de copas del club (`career_competitionprogress`), con archivado manual por temporada en SQLite (`league_standings_history`) y visor de **Histórico** en **Ligas y Equipos**.
- Pendiente: archivado automático al cierre de temporada y clasificaciones completas de eliminatorias europeas/copas.

## 2. Histórico de estadísticas de cada jugador (todos los equipos)
- Archivar temporada a temporada las estadísticas de **todos** los jugadores de la base de datos en `player_season_stats` (`PJ`, `MIN`, `G`, `A`, `xG`, `Nota media`, `TA/TR`, porterías a cero, premios/MVP).
- Añadir una pestaña o bloque **Histórico por Temporada** dentro de la **Ficha del Jugador** para ver toda su trayectoria club a club.

## 3. Simulación de estadísticas de otros jugadores y otras ligas
- **Problema actual:** EA FC 25 solo detalla en tiempo real las estadísticas de las competiciones que disputa el club del usuario.
- **Solución:** Motor de simulación en paralelo (Rust + `rayon`) que simule las estadísticas individuales (`PJ`, `MIN`, `G`, `A`, `xG`, `Nota`) de los jugadores de las demás ligas según su OVR, posición, rol, reputación del equipo y resultados de su liga.

## 4. Sistema de mensajería (Buzón / Inbox)
- Buzón interactivo estilo *Football Manager* donde **jugadores, representantes y otros clubes** puedan contactar con el mánager:
  - Ofertas entrantes de traspaso o cesión por jugadores de tu plantilla.
  - Peticiones de renovación, mejora salarial o solicitud de traspaso por falta de minutos / descontento.
  - Avisos de lesiones, sanciones, fin de cesiones y resúmenes post-partido.

## 5. Simulador realista de lesiones
- Ajustar la frecuencia y duración de las lesiones frente al comportamiento por defecto de EA FC 25:
  - **Más frecuentes** (sobrecargas musculares, golpes, roturas leves por acumulación de minutos/fatiga).
  - **Menos longevas** (bajas realistas de días o pocas semanas en lugar de meses constantes, reservando las bajas largas a casos excepcionales).
- Integración con fatiga acumulada en SQLite y aplicación en caliente mediante el puente Lua / `GameplayAttribulator`.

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
