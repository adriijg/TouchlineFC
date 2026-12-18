import { useEffect, useState } from "react";
import type {
  LiveYouthMission,
  LiveYouthPlayer,
  LiveYouthScout,
} from "../types/career";
import { posIdToLabel } from "../utils/media";

interface Props {
  inGameDate: string;
  seasonLabel: string;
  userTeamId: number | null;
  userTeamName: string;
  referenceYear: number;
  youthAcademy?: LiveYouthPlayer[];
  youthScouts?: LiveYouthScout[];
  youthMissions?: LiveYouthMission[];
  sendBridgeAction: (
    action: string,
    payload: Record<string, unknown>
  ) => Promise<boolean>;
}

const NATION_OPTIONS: { id: number; label: string }[] = [
  { id: 45, label: "España" },
  { id: 52, label: "Argentina" },
  { id: 54, label: "Brasil" },
  { id: 18, label: "Francia" },
  { id: 14, label: "Inglaterra" },
  { id: 21, label: "Alemania" },
  { id: 27, label: "Italia" },
  { id: 38, label: "Portugal" },
  { id: 34, label: "Países Bajos" },
];

const PLAYER_TYPE_OPTIONS: { id: number; label: string }[] = [
  { id: 0, label: "Cualquiera" },
  { id: 1, label: "Técnicamente dotado" },
  { id: 2, label: "Físicamente fuerte" },
  { id: 3, label: "Extremo" },
  { id: 4, label: "Defensivo" },
  { id: 5, label: "Portero" },
  { id: 6, label: "Creador de juego" },
  { id: 7, label: "Atacante" },
];

const TRAINING_PLANS: { key: string; label: string }[] = [
  { key: "balanced", label: "Equilibrado" },
  { key: "attack", label: "Ataque / Definición (+2)" },
  { key: "playmaking", label: "Creación / Pase (+2)" },
  { key: "physical", label: "Físico / Ritmo (+2)" },
  { key: "defense", label: "Defensa / Táctica (+2)" },
  { key: "goalkeeper", label: "Portería (+2)" },
];

function posClass(positionId: number): string {
  if (positionId === 0) return "pos-pill pos-gk";
  if ([2, 3, 4, 5, 6, 7, 8].includes(positionId)) return "pos-pill pos-def";
  if ([20, 21, 22, 23, 24, 25, 26, 27].includes(positionId)) return "pos-pill pos-att";
  return "pos-pill pos-mid";
}

export function AcademyView({
  inGameDate,
  seasonLabel,
  userTeamName,
  youthAcademy = [],
  youthScouts = [],
  youthMissions = [],
  sendBridgeAction,
}: Props) {
  const [busyId, setBusyId] = useState<number | null>(null);
  const [busyMission, setBusyMission] = useState(false);
  const [scoutIdSel, setScoutIdSel] = useState<number>(youthScouts[0]?.scoutid ?? 0);
  const [nationIdSel, setNationIdSel] = useState<number>(45);
  const [playerTypeSel, setPlayerTypeSel] = useState<number>(0);
  const [durationSel, setDurationSel] = useState<number>(0);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [contextMenu, setContextMenu] = useState<{
    x: number;
    y: number;
    player: LiveYouthPlayer;
  } | null>(null);
  const [detailPlayer, setDetailPlayer] = useState<LiveYouthPlayer | null>(null);

  useEffect(() => {
    if (!contextMenu) return;
    const close = () => setContextMenu(null);
    window.addEventListener("click", close);
    return () => window.removeEventListener("click", close);
  }, [contextMenu]);

  async function handleTrainYouth(player: LiveYouthPlayer, plan: string) {
    setBusyId(player.playerid);
    setError("");
    setNotice("");
    try {
      const ok = await sendBridgeAction("train_youth_player", {
        ea_player_id: player.playerid,
        plan,
      });
      if (ok) {
        const label = TRAINING_PLANS.find((t) => t.key === plan)?.label ?? plan;
        setNotice(
          `Entrenamiento «${label}» aplicado en EA FC 25 a ${
            player.name || `Juvenil #${player.playerid}`
          }.`
        );
      } else {
        setError("No se pudo aplicar el entrenamiento en EA FC 25.");
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyId(null);
    }
  }

  async function handleUpgradeScout(scoutid: number, field: "experience" | "knowledge") {
    setBusyMission(true);
    setError("");
    setNotice("");
    try {
      const ok = await sendBridgeAction("upgrade_youth_scout", { scoutid, field });
      if (ok) {
        setNotice(`Ojeador #${scoutid} mejorado en EA FC 25.`);
      } else {
        setError("No se pudo actualizar el ojeador en EA FC 25.");
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyMission(false);
    }
  }

  async function handleLaunchGameMission() {
    const sid = youthScouts.some((s) => s.scoutid === scoutIdSel)
      ? scoutIdSel
      : youthScouts[0]?.scoutid;
    if (sid === undefined || sid === null) {
      setError("No hay ningún ojeador sincronizado desde EA FC 25.");
      return;
    }
    setBusyMission(true);
    setError("");
    setNotice("");
    try {
      const ok = await sendBridgeAction("launch_game_scout_mission", {
        scoutid: sid,
        nationality_id: nationIdSel,
        player_type: playerTypeSel,
        player_position: 0,
        duration_id: durationSel,
      });
      if (ok) {
        setNotice(
          `Misión inyectada en career_scoutmission para Ojeador #${sid}. Avanza días en el juego para comprobar la respuesta del motor.`
        );
      } else {
        setError("No se pudo inyectar la misión en career_scoutmission.");
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyMission(false);
    }
  }

  return (
    <div className="news-view">
      {error && <div className="alert-error">{error}</div>}
      {notice && (
        <div className="card" style={{ padding: "12px 16px" }}>
          {notice}
        </div>
      )}

      <div className="card">
        <div className="section-head">
          <div>
            <h3 style={{ margin: 0 }}>Ojeadores y Misiones en EA FC 25</h3>
            <p className="muted" style={{ margin: "4px 0 0" }}>
              Lectura e inyección directa sobre <code>career_scouts</code> ({youthScouts.length}) y{" "}
              <code>career_scoutmission</code> ({youthMissions.length} activas).
            </p>
          </div>
        </div>
        {youthScouts.length > 0 && (
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap", marginTop: 10 }}>
            {youthScouts.map((sc) => (
              <div
                key={`ysc-ctrl-${sc.scoutid}`}
                className="inbox-terms-box"
                style={{ gap: 8, alignItems: "center" }}
              >
                <span>
                  <strong>Ojeador #{sc.scoutid}</strong> · Exp {sc.experience}★ · Conoc{" "}
                  {sc.knowledge}★ · {sc.state > 0 ? "En misión" : "Libre"}
                </span>
                {sc.experience < 5 && (
                  <button
                    type="button"
                    className="btn-secondary"
                    style={{ padding: "3px 7px", fontSize: "0.74rem" }}
                    disabled={busyMission}
                    onClick={() => handleUpgradeScout(sc.scoutid, "experience")}
                  >
                    +1★ Exp
                  </button>
                )}
                {sc.knowledge < 5 && (
                  <button
                    type="button"
                    className="btn-secondary"
                    style={{ padding: "3px 7px", fontSize: "0.74rem" }}
                    disabled={busyMission}
                    onClick={() => handleUpgradeScout(sc.scoutid, "knowledge")}
                  >
                    +1★ Conoc
                  </button>
                )}
              </div>
            ))}
          </div>
        )}
        <div
          style={{
            display: "flex",
            gap: 10,
            flexWrap: "wrap",
            alignItems: "flex-end",
            marginTop: 12,
          }}
        >
          <label className="form-stack" style={{ gap: 4 }}>
            <small className="muted">Ojeador</small>
            <select
              value={String(
                youthScouts.some((s) => s.scoutid === scoutIdSel)
                  ? scoutIdSel
                  : (youthScouts[0]?.scoutid ?? "")
              )}
              onChange={(e) => setScoutIdSel(Number(e.target.value))}
            >
              {youthScouts.map((sc) => (
                <option key={sc.scoutid} value={sc.scoutid}>
                  Ojeador #{sc.scoutid} ({sc.experience}★/{sc.knowledge}★)
                </option>
              ))}
            </select>
          </label>
          <label className="form-stack" style={{ gap: 4 }}>
            <small className="muted">País</small>
            <select
              value={nationIdSel}
              onChange={(e) => setNationIdSel(Number(e.target.value))}
            >
              {NATION_OPTIONS.map((n) => (
                <option key={n.id} value={n.id}>
                  {n.label}
                </option>
              ))}
            </select>
          </label>
          <label className="form-stack" style={{ gap: 4 }}>
            <small className="muted">Tipo de jugador</small>
            <select
              value={playerTypeSel}
              onChange={(e) => setPlayerTypeSel(Number(e.target.value))}
            >
              {PLAYER_TYPE_OPTIONS.map((pt) => (
                <option key={pt.id} value={pt.id}>
                  {pt.label}
                </option>
              ))}
            </select>
          </label>
          <label className="form-stack" style={{ gap: 4 }}>
            <small className="muted">Duración</small>
            <select
              value={durationSel}
              onChange={(e) => setDurationSel(Number(e.target.value))}
            >
              <option value={0}>3 meses</option>
              <option value={1}>6 meses</option>
              <option value={2}>9 meses</option>
            </select>
          </label>
          <button
            type="button"
            disabled={busyMission || youthScouts.length === 0}
            onClick={handleLaunchGameMission}
          >
            {busyMission ? "Enviando…" : "Enviar ojeador a EA FC 25"}
          </button>
        </div>
        {youthMissions.length > 0 && (
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap", marginTop: 10 }}>
            {youthMissions.map((m) => (
              <span key={`ym-${m.scoutid}`} className="badge-soft">
                Misión Ojeador #{m.scoutid} · País #{m.nationality_id ?? "—"} · Tipo #
                {m.player_type ?? 0}
              </span>
            ))}
          </div>
        )}
      </div>

      <div className="card">
        <div className="section-head">
          <div>
            <h3 style={{ margin: 0 }}>Cantera real en EA FC 25</h3>
            <p className="muted" style={{ margin: "4px 0 0" }}>
              {userTeamName || "Tu club"} · Temporada {seasonLabel} · {inGameDate} ·{" "}
              {youthAcademy.length} canteranos reales · {youthScouts.length} ojeadores
              juveniles. Haz clic derecho sobre cualquier jugador para entrenarlo o ver
              sus atributos reales.
            </p>
          </div>
          {youthScouts.length > 0 && (
            <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
              {youthScouts.map((sc) => (
                <span key={`ysc-${sc.scoutid}`} className="badge-soft">
                  Ojeador #{sc.scoutid} · Exp {sc.experience}★ · Conoc {sc.knowledge}★
                  {sc.state > 0 ? " · En misión" : " · Libre"}
                </span>
              ))}
            </div>
          )}
        </div>

        {youthAcademy.length === 0 ? (
          <div className="news-empty" style={{ marginTop: 12 }}>
            <strong>Sin canteranos sincronizados desde EA FC 25.</strong>
            <span>
              Abre tu Modo Carrera en EA FC 25 y pulsa «Sincronizar FC 25» para ver aquí
              tu academia real.
            </span>
          </div>
        ) : (
          <div className="table-wrap" style={{ marginTop: 12 }}>
            <table className="compact-table">
              <thead>
                <tr>
                  <th>Canterano</th>
                  <th>Pos</th>
                  <th>Edad</th>
                  <th>OVR</th>
                  <th>POT (rango)</th>
                  <th>Meses</th>
                  <th>PJ / Goles</th>
                  <th>Pie / Filigr.</th>
                </tr>
              </thead>
              <tbody>
                {youthAcademy.map((yp) => {
                  const posId = yp.position_id ?? 14;
                  const potBase = yp.pot ?? null;
                  const lowSwing = yp.swing_low_potential ?? 0;
                  const highVar = yp.potential_variance ?? 0;
                  const potRange =
                    potBase != null && (lowSwing !== 0 || highVar !== 0)
                      ? `${Math.max(40, potBase - Math.abs(lowSwing))}–${Math.min(
                          99,
                          potBase + Math.abs(highVar)
                        )}`
                      : null;
                  return (
                    <tr
                      key={`ea-yp-${yp.playerid}`}
                      onContextMenu={(e) => {
                        e.preventDefault();
                        setContextMenu({
                          x: Math.min(e.clientX, window.innerWidth - 260),
                          y: Math.min(e.clientY, window.innerHeight - 320),
                          player: yp,
                        });
                      }}
                      title="Clic derecho para entrenamiento personalizado en EA FC 25 o ver atributos"
                    >
                      <td>
                        <strong>{yp.name || `Juvenil #${yp.playerid}`}</strong>
                        <div className="muted">
                          ID #{yp.playerid}
                          {yp.height ? ` · ${yp.height} cm` : ""}
                          {busyId === yp.playerid ? " · Aplicando entrenamiento…" : ""}
                        </div>
                      </td>
                      <td>
                        <span className={posClass(posId)}>{posIdToLabel(posId)}</span>
                      </td>
                      <td className="num">{yp.age ?? "—"}</td>
                      <td className="num">{yp.ovr ?? "—"}</td>
                      <td className="num pot">
                        {potBase ?? "—"}
                        {potRange ? <span className="muted"> ({potRange})</span> : null}
                      </td>
                      <td className="num">{yp.months_in_squad}</td>
                      <td className="num">
                        {yp.appearances} / {yp.goals}
                      </td>
                      <td className="num">
                        {yp.preferred_foot === 2 ? "Zurdo" : "Diestro"} ·{" "}
                        {yp.skill_moves ?? "—"}★
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </div>

      {contextMenu && (
        <div
          className="card"
          style={{
            position: "fixed",
            left: contextMenu.x,
            top: contextMenu.y,
            zIndex: 1200,
            minWidth: 245,
            padding: 8,
            display: "flex",
            flexDirection: "column",
            gap: 4,
            boxShadow: "0 14px 36px rgba(0,0,0,0.65)",
          }}
          onClick={(e) => e.stopPropagation()}
        >
          <div style={{ padding: "4px 8px", borderBottom: "1px solid var(--border)" }}>
            <strong style={{ fontSize: "0.84rem" }}>
              {contextMenu.player.name || `Juvenil #${contextMenu.player.playerid}`}
            </strong>
            <div className="muted" style={{ fontSize: "0.74rem" }}>
              {posIdToLabel(contextMenu.player.position_id ?? 14)} · OVR{" "}
              {contextMenu.player.ovr ?? "—"} / POT {contextMenu.player.pot ?? "—"}
            </div>
          </div>
          <button
            type="button"
            className="btn-secondary"
            onClick={() => {
              const p = contextMenu.player;
              setContextMenu(null);
              setDetailPlayer(p);
            }}
          >
            Ver atributos reales en EA FC 25
          </button>
          <button
            type="button"
            className="btn-secondary"
            onClick={() => {
              const p = contextMenu.player;
              setContextMenu(null);
              setNotice(
                `Para ascender a ${
                  p.name || `Juvenil #${p.playerid}`
                } al primer equipo sin corromper la academia de EA FC 25, promuévelo desde la pantalla de Academia dentro del juego; Live Editor no permite eliminar registros de career_youthplayers desde Lua. En cuanto lo asciendas en el juego, pulsa «Sincronizar FC 25» y aparecerá automáticamente en tu Plantilla.`
              );
              void sendBridgeAction("sync_state", {});
            }}
          >
            Subir al primer equipo (info)
          </button>
          <div style={{ paddingTop: 4, borderTop: "1px solid var(--border)" }}>
            <small className="muted" style={{ display: "block", padding: "2px 6px" }}>
              Entrenamiento personalizado (aplica en EA FC 25)
            </small>
            <div style={{ display: "flex", flexDirection: "column", gap: 3 }}>
              {TRAINING_PLANS.map((tp) => (
                <button
                  key={tp.key}
                  type="button"
                  className="btn-secondary"
                  disabled={busyId != null}
                  style={{ textAlign: "left", padding: "4px 8px", fontSize: "0.78rem" }}
                  onClick={() => {
                    const p = contextMenu.player;
                    setContextMenu(null);
                    void handleTrainYouth(p, tp.key);
                  }}
                >
                  {tp.label}
                </button>
              ))}
            </div>
          </div>
        </div>
      )}

      {detailPlayer && (
        <div
          className="modal-backdrop"
          role="dialog"
          aria-modal="true"
          onClick={() => setDetailPlayer(null)}
        >
          <div className="modal modal-wide" onClick={(e) => e.stopPropagation()}>
            <h3>
              {detailPlayer.name || `Juvenil #${detailPlayer.playerid}`} (
              {posIdToLabel(detailPlayer.position_id ?? 14)})
            </h3>
            <p className="muted" style={{ marginTop: 4 }}>
              Edad {detailPlayer.age ?? "—"} · OVR {detailPlayer.ovr ?? "—"} / POT{" "}
              {detailPlayer.pot ?? "—"} · {detailPlayer.height ?? "—"} cm ·{" "}
              {detailPlayer.skill_moves ?? "—"}★ Filigranas ·{" "}
              {detailPlayer.weak_foot ?? "—"}★ Pierna mala
            </p>
            {detailPlayer.attributes && Object.keys(detailPlayer.attributes).length > 0 ? (
              <div
                style={{
                  display: "grid",
                  gridTemplateColumns: "repeat(auto-fill, minmax(170px, 1fr))",
                  gap: 6,
                  marginTop: 10,
                  maxHeight: 340,
                  overflowY: "auto",
                }}
              >
                {Object.entries(detailPlayer.attributes).map(([k, v]) => (
                  <div
                    key={k}
                    className="inbox-terms-box"
                    style={{ justifyContent: "space-between", padding: "5px 8px" }}
                  >
                    <span style={{ fontSize: "0.78rem" }}>{k}</span>
                    <strong>{v}</strong>
                  </div>
                ))}
              </div>
            ) : (
              <p className="muted" style={{ marginTop: 10 }}>
                Pulsa «Sincronizar FC 25» para cargar los 34 atributos de este canterano.
              </p>
            )}
            <div className="modal-actions">
              <button
                type="button"
                className="btn-secondary"
                onClick={() => setDetailPlayer(null)}
              >
                Cerrar
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
