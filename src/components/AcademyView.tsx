import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { AcademyEvent, AcademyPlayer, PlayerRow } from "../types/career";

// Academia / cantera de Touchline.
//
// Límite honesto de EA FC 25: el juego no permite crear futbolistas nuevos
// desde el bridge. Los canteranos viven en Touchline (nombre, atributos y
// progresión propios) y solo entran en EA al promocionarlos, reutilizando un
// jugador ya existente en la partida (agente libre / regen sincronizado): el
// bridge lo transfiere al club y le edita nombre, OVR/POT, fecha de
// nacimiento, posición y atributos para convertirlo en el canterano. La UI lo
// explica así y nunca promete una creación en EA que no existe.
//
// CSS: reutiliza clases existentes de App.css (card, section-head,
// news-toolbar/news-pills/news-pill, table-wrap, compact-table, pos-pill +
// pos-gk/def/mid/att, badge-soft, muted, alert-error, modal-backdrop,
// modal/modal-wide, modal-actions, btn-secondary, btn-danger, form-stack,
// range-grid, news-empty, num, pot). No introduce clases nuevas; los pocos
// ajustes de layout van en style inline, como en App.tsx.

interface Props {
  inGameDate: string;
  seasonLabel: string;
  userTeamId: number | null;
  userTeamName: string;
  referenceYear: number;
  sendBridgeAction: (
    action: string,
    payload: Record<string, unknown>
  ) => Promise<boolean>;
}

const STATUS_FILTERS: { key: string; label: string }[] = [
  { key: "all", label: "Todos" },
  { key: "academy", label: "En cantera" },
  { key: "promoted", label: "Promocionados" },
  { key: "released", label: "Liberados" },
];

const STATUS_LABELS: Record<string, string> = {
  academy: "En cantera",
  promoted: "Promocionado",
  released: "Liberado",
};

const EVENT_LABELS: Record<string, string> = {
  intake: "Llegada a la cantera",
  joined: "Llegada a la cantera",
  progress: "Progresión",
  evaluation: "Evaluación",
  evaluated: "Evaluación",
  promoted: "Promoción al primer equipo",
  promotion: "Promoción al primer equipo",
  released: "Liberado",
  release: "Liberado",
};

type StepStatus = "pending" | "running" | "ok" | "error" | "skipped";

interface PromotionStep {
  key: string;
  label: string;
  status: StepStatus;
  detail: string;
}

interface PromotionState {
  youth: AcademyPlayer;
  candidates: PlayerRow[];
  candidatesLoading: boolean;
  candidatesError: string;
  search: string;
  selectedEaPlayerId: number | null;
  wage: number;
  years: number;
  steps: PromotionStep[];
  /** Pasos ya confirmados, para no repetirlos si se reintenta tras un fallo. */
  completed: string[];
  running: boolean;
  finished: boolean;
}

function posClass(positionId: number): string {
  if (positionId === 0) return "pos-pill pos-gk";
  if ([3, 5, 7].includes(positionId)) return "pos-pill pos-def";
  if ([23, 25, 27].includes(positionId)) return "pos-pill pos-att";
  return "pos-pill pos-mid";
}

function parseAttributes(json: string): Record<string, number> {
  try {
    const raw = JSON.parse(json || "{}") as Record<string, unknown>;
    const out: Record<string, number> = {};
    for (const [key, value] of Object.entries(raw)) {
      const n = Number(value);
      if (Number.isFinite(n)) out[key] = Math.max(1, Math.min(99, Math.round(n)));
    }
    return out;
  } catch {
    return {};
  }
}

/** Días EA desde 1582-10-15, misma fórmula que el editor de App.tsx. */
function eaBirthDays(birthDateIso: string): number {
  const [y, m, d] = birthDateIso.split("-").map((n) => Number(n) || 1);
  return Math.round((Date.UTC(y, m - 1, d) - Date.UTC(1582, 9, 15)) / 86_400_000);
}

function errorText(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export function AcademyView({
  inGameDate,
  seasonLabel,
  userTeamId,
  userTeamName,
  referenceYear,
  sendBridgeAction,
}: Props) {
  const [players, setPlayers] = useState<AcademyPlayer[]>([]);
  const [events, setEvents] = useState<AcademyEvent[]>([]);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [statusFilter, setStatusFilter] = useState("all");
  const [promotion, setPromotion] = useState<PromotionState | null>(null);

  const refreshEvents = useCallback(async () => {
    const rows = await invoke<AcademyEvent[]>("list_academy_events", {
      academyPlayerId: null,
    });
    setEvents(rows);
  }, []);

  const refresh = useCallback(async () => {
    const rows = await invoke<AcademyPlayer[]>("list_academy_players", {
      status: null,
    });
    setPlayers(rows);
    await refreshEvents();
  }, [refreshEvents]);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    refresh()
      .catch((err) => {
        if (!cancelled) setError(errorText(err));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [refresh]);

  const visible = useMemo(() => {
    const rows =
      statusFilter === "all"
        ? players
        : players.filter((p) => p.status === statusFilter);
    return [...rows].sort(
      (a, b) => b.pot - a.pot || b.ovr - a.ovr || a.age - b.age
    );
  }, [players, statusFilter]);

  const inAcademy = players.filter((p) => p.status === "academy").length;

  async function runAction(
    key: string,
    action: () => Promise<AcademyPlayer[]>,
    success: string
  ) {
    if (busy) return;
    setBusy(key);
    setError("");
    setNotice("");
    try {
      const rows = await action();
      setPlayers(rows);
      await refreshEvents().catch(() => {});
      setNotice(success);
    } catch (err) {
      // El backend devuelve error, p. ej. si ya hay hornada esta temporada:
      // se muestra tal cual, sin dar la acción por hecha.
      setError(errorText(err));
    } finally {
      setBusy(null);
    }
  }

  const handleIntake = () =>
    runAction(
      "intake",
      () =>
        invoke<AcademyPlayer[]>("generate_academy_intake", {
          seasonLabel,
          inGameDate,
        }),
      `Nueva hornada de canteranos generada para la temporada ${seasonLabel}. Viven en Touchline hasta que los promociones.`
    );

  const handleEvaluate = () =>
    runAction(
      "evaluate",
      () =>
        invoke<AcademyPlayer[]>("evaluate_academy_progress", {
          inGameDate,
          seasonLabel,
        }),
      "Progreso evaluado según el tiempo transcurrido en el juego."
    );

  async function handleRelease(youth: AcademyPlayer) {
    if (busy) return;
    if (
      !window.confirm(
        `¿Liberar a ${youth.full_name} de la cantera? Dejará de progresar en Touchline. No afecta a ningún jugador de EA FC 25.`
      )
    ) {
      return;
    }
    await runAction(
      `release-${youth.id}`,
      () =>
        invoke<AcademyPlayer[]>("release_academy_player", {
          academyPlayerId: youth.id,
          inGameDate,
        }),
      `${youth.full_name} ha sido liberado de la cantera.`
    );
  }

  async function openPromotion(youth: AcademyPlayer) {
    setError("");
    setNotice("");
    setPromotion({
      youth,
      candidates: [],
      candidatesLoading: true,
      candidatesError: "",
      search: "",
      selectedEaPlayerId: null,
      wage: 1500,
      years: 3,
      steps: [],
      completed: [],
      running: false,
      finished: false,
    });
    try {
      const rows = await invoke<PlayerRow[]>("list_players", {
        filter: {
          only_free_agents: true,
          max_age: 24,
          reference_year: referenceYear,
          limit: 200,
        },
      });
      // Sin ea_player_id no hay jugador del juego que reutilizar.
      const usable = rows.filter((r) => r.ea_player_id != null);
      setPromotion((prev) =>
        prev && prev.youth.id === youth.id
          ? { ...prev, candidates: usable, candidatesLoading: false }
          : prev
      );
    } catch (err) {
      setPromotion((prev) =>
        prev && prev.youth.id === youth.id
          ? { ...prev, candidatesLoading: false, candidatesError: errorText(err) }
          : prev
      );
    }
  }

  function setStep(key: string, status: StepStatus, detail: string) {
    setPromotion((prev) =>
      prev
        ? {
            ...prev,
            steps: prev.steps.map((s) =>
              s.key === key ? { ...s, status, detail } : s
            ),
          }
        : prev
    );
  }

  async function confirmPromotion() {
    const state = promotion;
    if (!state || state.running || state.finished) return;
    const { youth } = state;
    const candidate = state.candidates.find(
      (c) => c.ea_player_id === state.selectedEaPlayerId
    );
    if (!candidate || candidate.ea_player_id == null) {
      setPromotion({ ...state, candidatesError: "Elige primero el jugador del juego que se va a reutilizar." });
      return;
    }
    if (userTeamId == null) {
      setPromotion({
        ...state,
        candidatesError:
          "Touchline no conoce tu equipo en la partida (sin sincronizar), así que no se puede enviar la promoción al bridge.",
      });
      return;
    }
    const eaPlayerId = candidate.ea_player_id;
    const wage = Math.max(0, Math.round(state.wage) || 0);
    const years = Math.max(1, Math.min(5, Math.round(state.years) || 3));
    const completed = new Set(state.completed);

    const stepDefs: { key: string; label: string }[] = [
      { key: "transfer", label: `1. Fichar a ${candidate.full_name} (agente libre) para ${userTeamName || "tu club"} vía bridge` },
      { key: "edit", label: `2. Convertirlo en ${youth.full_name} (nombre, OVR/POT, nacimiento, posición y atributos) vía bridge` },
      { key: "db", label: "3. Actualizar el jugador en la base de datos de Touchline" },
      { key: "mark", label: "4. Marcar el canterano como promocionado" },
    ];
    setPromotion({
      ...state,
      wage,
      years,
      candidatesError: "",
      running: true,
      steps: stepDefs.map((s) => ({
        ...s,
        status: completed.has(s.key) ? "ok" : "pending",
        detail: completed.has(s.key) ? "Ya confirmado en el intento anterior." : "",
      })),
    });

    const fail = (key: string, detail: string) => {
      setStep(key, "error", detail);
      setPromotion((prev) =>
        prev ? { ...prev, running: false, completed: [...completed] } : prev
      );
    };

    // 1) Transferencia del agente libre a tu club.
    if (!completed.has("transfer")) {
      setStep("transfer", "running", "Enviando orden al bridge…");
      let ok = false;
      try {
        ok = await sendBridgeAction("transfer_player", {
          ea_player_id: eaPlayerId,
          to_team_id: userTeamId,
          from_team_id: candidate.ea_team_id ?? 0,
          fee: 0,
          signing_bonus: 0,
          wage,
          contract_years: years,
          release_clause: -1,
        });
      } catch (err) {
        fail("transfer", `Error al enviar la orden: ${errorText(err)}. No se ha hecho nada más.`);
        return;
      }
      if (!ok) {
        fail(
          "transfer",
          "No se pudo enviar la orden de fichaje al bridge. Se aborta: el canterano sigue en la cantera y no se ha tocado ningún jugador."
        );
        return;
      }
      completed.add("transfer");
      setStep("transfer", "ok", "Orden de fichaje enviada al bridge. Navega en EA FC 25 para que se aplique y compruébalo en tu plantilla.");
    }

    // 2) Edición del jugador reutilizado para convertirlo en el canterano.
    if (!completed.has("edit")) {
      setStep("edit", "running", "Enviando edición al bridge…");
      const attributes = parseAttributes(youth.attributes_json);
      let ok = false;
      try {
        ok = await sendBridgeAction("edit_player", {
          ea_player_id: eaPlayerId,
          fields: {
            overallrating: youth.ovr,
            potential: youth.pot,
            birthdate: eaBirthDays(youth.birth_date),
            preferredposition1: youth.position_id,
            height: youth.height,
            weight: youth.weight,
            preferredfoot: youth.preferred_foot,
            skillmoves: youth.skill_moves,
            weakfootabilitytypecode: youth.weak_foot,
            contractvaliduntil: referenceYear + years,
            ...attributes,
          },
          names: {
            firstname: youth.first_name,
            surname: youth.last_name,
            commonname: "",
            playerjerseyname: youth.last_name.toUpperCase(),
          },
          jersey: null,
          wage,
        });
      } catch (err) {
        fail(
          "edit",
          `Error al enviar la edición: ${errorText(err)}. Ojo: la orden de fichaje del paso 1 sí se envió, así que ${candidate.full_name} puede entrar en tu club sin convertir. Puedes reintentar desde aquí (no se repetirá el fichaje).`
        );
        return;
      }
      if (!ok) {
        fail(
          "edit",
          `El bridge no confirmó la edición. Ojo: el fichaje del paso 1 sí se confirmó, así que ${candidate.full_name} puede estar ya en tu club con su nombre y atributos originales. El canterano NO se marca como promocionado. Puedes reintentar desde aquí (no se repetirá el fichaje) y comprobarlo en el juego.`
        );
        return;
      }
      completed.add("edit");
      setStep("edit", "ok", "Orden de edición enviada al bridge. Navega en EA FC 25 para que se aplique y verifica nombre y atributos en el juego.");
    }

    // 3) Reflejar el canterano en la base de datos de Touchline.
    if (!completed.has("db")) {
      setStep("db", "running", "Guardando en Touchline…");
      try {
        await invoke("update_player_in_db", {
          input: {
            ea_player_id: eaPlayerId,
            first_name: youth.first_name,
            last_name: youth.last_name,
            common_name: "",
            jersey_name: youth.last_name.toUpperCase(),
            birth_date: youth.birth_date,
            ovr: youth.ovr,
            pot: youth.pot,
            position_id: youth.position_id,
            position_label: youth.position,
            height: youth.height,
            weight: youth.weight,
            preferred_foot: youth.preferred_foot,
            skill_moves: youth.skill_moves,
            weak_foot: youth.weak_foot,
            jersey_number: null,
            wage,
            contract_until: referenceYear + years,
            attributes_json: youth.attributes_json,
            ref_year: referenceYear,
          },
        });
      } catch (err) {
        fail(
          "db",
          `No se pudo actualizar la base de datos de Touchline: ${errorText(err)}. Las órdenes de fichaje y edición ya se enviaron al bridge, pero el canterano aún no se marca como promocionado. Puedes reintentar desde aquí.`
        );
        return;
      }
      completed.add("db");
      setStep("db", "ok", "Jugador actualizado en Touchline.");
    }

    // 4) Cerrar el ciclo en la academia.
    setStep("mark", "running", "Marcando como promocionado…");
    try {
      const rows = await invoke<AcademyPlayer[]>("mark_academy_promoted", {
        academyPlayerId: youth.id,
        eaPlayerId,
        inGameDate,
      });
      setPlayers(rows);
      await refreshEvents().catch(() => {});
    } catch (err) {
      fail(
        "mark",
        `No se pudo marcar como promocionado: ${errorText(err)}. El resto de pasos sí se confirmaron; reintenta para cerrar el registro.`
      );
      return;
    }
    setStep("mark", "ok", "Canterano marcado como promocionado.");
    setPromotion((prev) =>
      prev ? { ...prev, running: false, finished: true, completed: [...completed, "mark"] } : prev
    );
    setNotice(
      `${youth.full_name} promocionado reutilizando a ${candidate.full_name}. Entra en EA FC 25 y comprueba en tu plantilla que aparece con su nombre, edad y atributos: Touchline solo puede confirmar lo que el bridge responde, no lo que el juego muestra.`
    );
  }

  const promotionCandidates = useMemo(() => {
    if (!promotion) return [];
    const q = promotion.search.trim().toLowerCase();
    const rows = q
      ? promotion.candidates.filter(
          (c) =>
            c.full_name.toLowerCase().includes(q) ||
            c.position.toLowerCase().includes(q)
        )
      : promotion.candidates;
    return [...rows].sort((a, b) => a.ovr - b.ovr || a.full_name.localeCompare(b.full_name));
  }, [promotion]);

  return (
    <div className="news-view">
      <div className="card">
        <div className="section-head">
          <div>
            <h2>Academia</h2>
            <p className="muted" style={{ margin: "4px 0 0" }}>
              Canteranos de {userTeamName || "tu club"} · Temporada {seasonLabel} ·{" "}
              {inGameDate} · {inAcademy} en cantera
            </p>
          </div>
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            <button type="button" disabled={busy != null} onClick={handleIntake}>
              {busy === "intake" ? "Generando…" : "Nueva hornada"}
            </button>
            <button
              type="button"
              className="btn-secondary"
              disabled={busy != null}
              onClick={handleEvaluate}
            >
              {busy === "evaluate" ? "Evaluando…" : "Evaluar progreso"}
            </button>
          </div>
        </div>
        <p className="muted" style={{ margin: "12px 0 0", lineHeight: 1.5 }}>
          <strong>Cómo funciona (y su límite):</strong> EA FC 25 no permite crear
          futbolistas nuevos desde fuera del juego, así que la academia{" "}
          <strong>no genera jugadores en EA</strong>. Los canteranos viven en
          Touchline, progresan aquí con el paso de los días y, al promocionarlos
          (desde los 16 años), se reutiliza un jugador que ya existe en tu
          partida —un agente libre joven—: se ficha para tu club y se le editan
          nombre, edad, posición, OVR/POT y atributos para convertirlo en el
          canterano. Solo puede entrar una hornada por temporada.
        </p>
      </div>

      {error && <div className="alert-error">{error}</div>}
      {notice && (
        <div className="card" style={{ padding: "12px 16px" }}>
          {notice}
        </div>
      )}

      <div className="news-toolbar">
        <div className="news-pills" role="tablist" aria-label="Filtrar canteranos por estado">
          {STATUS_FILTERS.map((f) => (
            <button
              key={f.key}
              type="button"
              className={`news-pill${statusFilter === f.key ? " active" : ""}`}
              onClick={() => setStatusFilter(f.key)}
            >
              {f.label}
              {f.key !== "all"
                ? ` (${players.filter((p) => p.status === f.key).length})`
                : ` (${players.length})`}
            </button>
          ))}
        </div>
        <span className="muted">Ordenados por potencial</span>
      </div>

      {loading ? (
        <div className="news-empty">Cargando cantera…</div>
      ) : players.length === 0 ? (
        <div className="news-empty">
          <strong>Todavía no hay canteranos.</strong>
          <span>
            Pulsa «Nueva hornada» para que llegue la primera promoción de
            juveniles de la temporada {seasonLabel}.
          </span>
        </div>
      ) : visible.length === 0 ? (
        <div className="news-empty">Ningún canterano en este estado todavía.</div>
      ) : (
        <div className="table-wrap">
          <table className="compact-table">
            <thead>
              <tr>
                <th>Canterano</th>
                <th>Pos</th>
                <th>Edad</th>
                <th>OVR</th>
                <th>POT</th>
                <th>Nota</th>
                <th>Rasgo</th>
                <th>Recomendación del entrenador</th>
                <th>Estado</th>
                <th aria-label="Acciones" />
              </tr>
            </thead>
            <tbody>
              {visible.map((youth) => (
                <tr key={youth.id}>
                  <td>
                    <strong>{youth.full_name}</strong>
                    <div className="muted">
                      {youth.nationality} · {youth.height} cm ·{" "}
                      {youth.preferred_foot === 2 ? "Zurdo" : "Diestro"} · Hornada{" "}
                      {youth.intake_season}
                    </div>
                    {youth.progress_note && (
                      <div className="muted">{youth.progress_note}</div>
                    )}
                  </td>
                  <td>
                    <span className={posClass(youth.position_id)}>{youth.position}</span>
                  </td>
                  <td className="num">{youth.age}</td>
                  <td className="num">{youth.ovr}</td>
                  <td className="num pot">{youth.pot}</td>
                  <td>
                    <span className="badge-soft">{youth.coach_grade || "—"}</span>
                  </td>
                  <td>{youth.trait_label}</td>
                  <td>{youth.coach_recommendation}</td>
                  <td>
                    <span className="badge-soft">
                      {STATUS_LABELS[youth.status] ?? youth.status}
                    </span>
                    {youth.status === "promoted" && youth.promoted_date && (
                      <div className="muted">{youth.promoted_date}</div>
                    )}
                  </td>
                  <td>
                    {youth.status === "academy" && (
                      <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                        <button
                          type="button"
                          disabled={busy != null || youth.age < 16}
                          title={
                            youth.age < 16
                              ? "Todavía no puede promocionar: mínimo 16 años"
                              : "Promocionar reutilizando un agente libre del juego"
                          }
                          onClick={() => openPromotion(youth)}
                        >
                          Promocionar
                        </button>
                        <button
                          type="button"
                          className="btn-danger"
                          disabled={busy != null}
                          onClick={() => handleRelease(youth)}
                        >
                          {busy === `release-${youth.id}` ? "Liberando…" : "Liberar"}
                        </button>
                      </div>
                    )}
                    {youth.status === "academy" && youth.age < 16 && (
                      <div className="muted">Promocionable a los 16</div>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      <div className="card">
        <h3 style={{ marginTop: 0 }}>Historial reciente de la cantera</h3>
        {events.length === 0 ? (
          <p className="muted" style={{ margin: 0 }}>
            Sin eventos todavía: llegadas, progresiones, promociones y bajas
            aparecerán aquí.
          </p>
        ) : (
          <div className="table-wrap" style={{ maxHeight: 320 }}>
            <table className="compact-table">
              <thead>
                <tr>
                  <th>Fecha</th>
                  <th>Canterano</th>
                  <th>Evento</th>
                  <th>OVR</th>
                  <th>Nota</th>
                </tr>
              </thead>
              <tbody>
                {events.slice(0, 30).map((event) => (
                  <tr key={event.id}>
                    <td>{event.in_game_date}</td>
                    <td>{event.player_name}</td>
                    <td>{EVENT_LABELS[event.event_type] ?? event.event_type}</td>
                    <td className="num">
                      {event.ovr_before === event.ovr_after
                        ? event.ovr_after
                        : `${event.ovr_before} → ${event.ovr_after}`}
                    </td>
                    <td className="muted">{event.note}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>

      {promotion && (
        <div
          className="modal-backdrop"
          onClick={() => !promotion.running && setPromotion(null)}
        >
          <div
            className="card modal modal-wide"
            onClick={(e) => e.stopPropagation()}
            role="dialog"
            aria-label={`Promocionar a ${promotion.youth.full_name}`}
          >
            <div className="section-head">
              <div>
                <span className="badge-soft">Promoción al primer equipo</span>
                <h3 style={{ margin: "6px 0 2px" }}>
                  {promotion.youth.full_name} · {promotion.youth.position} ·{" "}
                  {promotion.youth.age} años · OVR {promotion.youth.ovr} / POT{" "}
                  {promotion.youth.pot}
                </h3>
                <small className="muted">{promotion.youth.trait_label}</small>
              </div>
              <button
                type="button"
                className="btn-secondary"
                disabled={promotion.running}
                onClick={() => setPromotion(null)}
              >
                Cerrar
              </button>
            </div>

            <div className="alert-error" style={{ marginBottom: 0 }}>
              <strong>Lee esto antes de confirmar:</strong> EA FC 25 no crea un
              futbolista nuevo. El jugador del juego que elijas abajo{" "}
              <strong>pasará a ser {promotion.youth.full_name}</strong>: se
              fichará para {userTeamName || "tu club"} y se le editarán nombre,
              fecha de nacimiento, posición, OVR/POT y atributos. Su identidad
              original desaparecerá de tu partida. Es un agente libre, así que
              no se lo quitas a ningún club, pero conviene que sea alguien que
              no te importe perder. Después hay que{" "}
              <strong>comprobarlo dentro del juego</strong>: Touchline solo sabe
              lo que el bridge confirma.
            </div>

            {userTeamId == null && (
              <div className="alert-error" style={{ marginBottom: 0 }}>
                Touchline no conoce tu equipo en la partida (sin sincronizar):
                sincroniza antes de promocionar.
              </div>
            )}
            {promotion.candidatesError && (
              <div className="alert-error" style={{ marginBottom: 0 }}>
                {promotion.candidatesError}
              </div>
            )}

            <div className="range-grid">
              <label>
                Salario
                <input
                  type="number"
                  min={0}
                  step={100}
                  value={promotion.wage}
                  disabled={promotion.running || promotion.finished}
                  onChange={(e) =>
                    setPromotion({ ...promotion, wage: Number(e.target.value) })
                  }
                />
              </label>
              <label>
                Años de contrato (1-5)
                <input
                  type="number"
                  min={1}
                  max={5}
                  value={promotion.years}
                  disabled={promotion.running || promotion.finished}
                  onChange={(e) =>
                    setPromotion({ ...promotion, years: Number(e.target.value) })
                  }
                />
              </label>
            </div>

            <label>
              Buscar agente libre a reutilizar (máx. 24 años, sincronizados)
              <input
                type="text"
                placeholder="Nombre o posición…"
                value={promotion.search}
                disabled={promotion.running || promotion.finished}
                onChange={(e) =>
                  setPromotion({ ...promotion, search: e.target.value })
                }
              />
            </label>

            {promotion.candidatesLoading ? (
              <div className="news-empty">Buscando agentes libres sincronizados…</div>
            ) : promotion.candidates.length === 0 ? (
              <div className="news-empty">
                <strong>No hay agentes libres jóvenes sincronizados.</strong>
                <span>
                  Sincroniza la partida para que Touchline conozca los agentes
                  libres del juego; sin uno de ellos no hay jugador que
                  reutilizar y la promoción no es posible.
                </span>
              </div>
            ) : (
              <div className="table-wrap" style={{ maxHeight: 340 }}>
                <table className="compact-table">
                  <thead>
                    <tr>
                      <th aria-label="Elegir" />
                      <th>Jugador actual en EA</th>
                      <th>Pos</th>
                      <th>Edad</th>
                      <th>OVR</th>
                      <th>POT</th>
                      <th>Nacionalidad</th>
                    </tr>
                  </thead>
                  <tbody>
                    {promotionCandidates.map((candidate) => {
                      const selected =
                        promotion.selectedEaPlayerId === candidate.ea_player_id;
                      return (
                        <tr
                          key={candidate.id}
                          className="clickable-row"
                          style={
                            selected
                              ? { background: "rgba(34, 197, 94, 0.12)" }
                              : undefined
                          }
                          onClick={() =>
                            !promotion.running &&
                            !promotion.finished &&
                            setPromotion({
                              ...promotion,
                              selectedEaPlayerId: candidate.ea_player_id,
                            })
                          }
                        >
                          <td>
                            <input
                              type="radio"
                              name="academy-promotion-candidate"
                              checked={selected}
                              disabled={promotion.running || promotion.finished}
                              onChange={() =>
                                setPromotion({
                                  ...promotion,
                                  selectedEaPlayerId: candidate.ea_player_id,
                                })
                              }
                            />
                          </td>
                          <td>
                            <strong>{candidate.full_name}</strong>
                            <div className="muted">
                              Pasará a ser {promotion.youth.full_name}
                            </div>
                          </td>
                          <td>{candidate.position}</td>
                          <td className="num">{candidate.age ?? "—"}</td>
                          <td className="num">{candidate.ovr}</td>
                          <td className="num pot">{candidate.pot}</td>
                          <td>{candidate.nationality}</td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            )}

            {promotion.steps.length > 0 && (
              <div className="form-stack" style={{ gap: 8 }}>
                {promotion.steps.map((step) => (
                  <div key={step.key}>
                    <strong>
                      {step.status === "ok"
                        ? "✓ "
                        : step.status === "error"
                          ? "✗ "
                          : step.status === "running"
                            ? "… "
                            : "· "}
                      {step.label}
                    </strong>
                    {step.detail && (
                      <div className={step.status === "error" ? "" : "muted"}>
                        {step.detail}
                      </div>
                    )}
                  </div>
                ))}
              </div>
            )}

            <div className="modal-actions">
              <button
                type="button"
                className="btn-secondary"
                disabled={promotion.running}
                onClick={() => setPromotion(null)}
              >
                {promotion.finished ? "Cerrar" : "Cancelar"}
              </button>
              {!promotion.finished && (
                <button
                  type="button"
                  disabled={
                    promotion.running ||
                    promotion.candidatesLoading ||
                    promotion.selectedEaPlayerId == null ||
                    userTeamId == null
                  }
                  onClick={confirmPromotion}
                >
                  {promotion.running
                    ? "Promocionando…"
                    : promotion.completed.length > 0
                      ? "Reintentar promoción"
                      : "Confirmar promoción"}
                </button>
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
