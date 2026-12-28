import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

interface GlobalDynamicOvrOutput {
  ea_player_id: number;
  player_name: string;
  ea_team_id: number;
  team_name: string;
  personality: string;
  personality_label: string;
  old_ovr: number;
  new_ovr: number;
  ovr_delta: number;
  new_pot: number;
  new_confidence: number;
  new_morale: number;
  is_breakout_star: boolean;
  lost_starter_spot: boolean;
  reason: string;
}

interface SquadUnrestAlert {
  ea_player_id: number;
  player_name: string;
  ovr: number;
  kind: "talk_request" | "exit_temptation" | "rebellion";
  headline: string;
  body: string;
  squad_morale_penalty: number;
  demands_transfer: boolean;
}

interface GlobalDynamicOvrSummary {
  total_evaluated: number;
  total_ovr_changed: number;
  breakout_stars: GlobalDynamicOvrOutput[];
  user_squad_changes: GlobalDynamicOvrOutput[];
  unrest_alerts: SquadUnrestAlert[];
  pushed_to_ea: boolean;
}

interface ClubFinancialReport {
  ea_team_id: number;
  team_name: string;
  tier: string;
  tier_label: string;
  outcome: "loss" | "break_even" | "profit";
  outcome_label: string;
  prev_budget: number;
  delta_budget: number;
  new_budget: number;
  must_sell: boolean;
  summary: string;
}

interface PlannedAiTransfer {
  ea_player_id: number;
  player_name: string;
  player_age: number;
  player_ovr: number;
  from_team_id: number;
  from_team_name: string;
  to_team_id: number;
  to_team_name: string;
  fee: number;
  wage: number;
  contract_months: number;
  reason: string;
}

interface SeasonEconomyExecutionResult {
  club_reports: ClubFinancialReport[];
  user_club_report: ClubFinancialReport | null;
  ai_transfers: PlannedAiTransfer[];
  pushed_to_ea: boolean;
}

interface Props {
  seasonLabel: string;
  inCareerMode: boolean;
  onAfterApply?: () => void;
}

function fmtMoney(v: number): string {
  const abs = Math.abs(v);
  const sign = v < 0 ? "-" : v > 0 ? "+" : "";
  if (abs >= 1_000_000) {
    return `${sign}${(abs / 1_000_000).toFixed(1)} M€`;
  }
  if (abs >= 1_000) {
    return `${sign}${Math.round(abs / 1_000)} K€`;
  }
  return `${v} €`;
}

function fmtAbsMoney(v: number): string {
  if (v >= 1_000_000) return `${(v / 1_000_000).toFixed(1)} M€`;
  if (v >= 1_000) return `${Math.round(v / 1_000)} K€`;
  return `${v} €`;
}

export function WorldSimulationEnginesPanel({ seasonLabel, inCareerMode, onAfterApply }: Props) {
  const [pushToEa, setPushToEa] = useState(true);
  const [runAiMarket, setRunAiMarket] = useState(true);
  const [busyOvr, setBusyOvr] = useState(false);
  const [busyEco, setBusyEco] = useState(false);
  const [ovrSummary, setOvrSummary] = useState<GlobalDynamicOvrSummary | null>(null);
  const [ecoResult, setEcoResult] = useState<SeasonEconomyExecutionResult | null>(null);
  const [savedLedger, setSavedLedger] = useState<ClubFinancialReport[]>([]);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  useEffect(() => {
    invoke<ClubFinancialReport[]>("list_club_finance_ledger", { seasonLabel })
      .then((rows) => setSavedLedger(rows))
      .catch(() => {});
  }, [seasonLabel]);

  async function handleRunGlobalOvr() {
    setBusyOvr(true);
    setErrorMsg(null);
    try {
      const res = await invoke<GlobalDynamicOvrSummary>("run_global_dynamic_ovr_and_unrest", {
        seasonLabel,
        pushToEa: pushToEa && inCareerMode,
      });
      setOvrSummary(res);
      onAfterApply?.();
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setBusyOvr(false);
    }
  }

  async function handleRunEconomy() {
    setBusyEco(true);
    setErrorMsg(null);
    try {
      const res = await invoke<SeasonEconomyExecutionResult>("evaluate_and_apply_season_economy", {
        seasonLabel,
        executeAiMarket: runAiMarket,
        pushToEa: pushToEa && inCareerMode,
      });
      setEcoResult(res);
      setSavedLedger(res.club_reports);
      onAfterApply?.();
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setBusyEco(false);
    }
  }

  const activeLedger = ecoResult?.club_reports ?? savedLedger;

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 16 }}>
      {errorMsg && (
        <div
          className="card"
          style={{ borderColor: "#ef4444", background: "rgba(239,68,68,0.08)", color: "#fca5a5" }}
        >
          <strong>Error en motor de simulación:</strong> {errorMsg}
        </div>
      )}

      {/* Barra global de sincronización con EA FC 25 */}
      <div
        className="card"
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          flexWrap: "wrap",
          gap: 14,
          padding: "14px 18px",
        }}
      >
        <div>
          <strong>Sincronización Tangible con EA FC 25 ({seasonLabel})</strong>
          <small className="muted" style={{ display: "block", marginTop: 2 }}>
            Cuando está activo y estás en Modo Carrera, los cambios de OVR, moral, presupuesto y fichajes IA se envían también al motor de EA FC 25 vía Lua.
          </small>
        </div>
        <div className="pill-select" role="group" aria-label="Sincronizar a EA FC 25">
          <button
            type="button"
            className={pushToEa ? "active" : ""}
            onClick={() => setPushToEa(true)}
          >
            Inyectar en EA FC 25
          </button>
          <button
            type="button"
            className={!pushToEa ? "active" : ""}
            onClick={() => setPushToEa(false)}
          >
            Solo Touchline DB
          </button>
        </div>
      </div>

      {/* Motor 1: OVR Dinámico Global, Confianza y Rebeldía */}
      <div className="card form-stack">
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "flex-start", gap: 12, flexWrap: "wrap" }}>
          <div>
            <h3 style={{ margin: 0 }}>1. OVR Dinámico Global, Confianza y Gestión de Vestuario</h3>
            <small className="muted" style={{ display: "block", marginTop: 4 }}>
              Evalúa a todos los jugadores del mundo según minutos acostumbrados, personalidad, goles/nota frente a su media y edad (penaliza estrellas en sequía y veteranos de 36–40 años; impulsa revelaciones de media tabla y detecta rebeldías en tu vestuario).
            </small>
          </div>
          <button type="button" disabled={busyOvr} onClick={() => void handleRunGlobalOvr()}>
            {busyOvr ? "Evaluando mundo..." : "Ejecutar OVR Dinámico y Vestuario"}
          </button>
        </div>

        {ovrSummary && (
          <div style={{ display: "flex", flexDirection: "column", gap: 14, marginTop: 8 }}>
            <div className="kpi-grid">
              <div className="card kpi">
                <span>Futbolistas evaluados</span>
                <strong>{ovrSummary.total_evaluated}</strong>
              </div>
              <div className="card kpi">
                <span>Medias OVR ajustadas</span>
                <strong>{ovrSummary.total_ovr_changed}</strong>
              </div>
              <div className="card kpi">
                <span>Revelaciones de mercado</span>
                <strong>{ovrSummary.breakout_stars.length}</strong>
              </div>
              <div className="card kpi">
                <span>Conflictos en tu vestuario</span>
                <strong style={{ color: ovrSummary.unrest_alerts.length > 0 ? "#f59e0b" : "#22c55e" }}>
                  {ovrSummary.unrest_alerts.length}
                </strong>
              </div>
            </div>

            {ovrSummary.unrest_alerts.length > 0 && (
              <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                <strong>Alertas de Vestuario y Rebeldía (enviadas también al Buzón)</strong>
                {ovrSummary.unrest_alerts.map((al) => (
                  <div
                    key={al.ea_player_id}
                    style={{
                      padding: "10px 14px",
                      borderRadius: 8,
                      border: `1px solid ${al.kind === "rebellion" ? "#ef4444" : "#f59e0b"}`,
                      background: al.kind === "rebellion" ? "rgba(239,68,68,0.10)" : "rgba(245,158,11,0.08)",
                    }}
                  >
                    <div style={{ fontWeight: 700 }}>
                      {al.kind === "rebellion" ? "🔥 REBELDÍA: " : al.kind === "exit_temptation" ? "✈️ TENTADO POR OFERTA: " : "💬 PIDE HABLAR: "}
                      {al.headline}
                    </div>
                    <small style={{ display: "block", marginTop: 3, opacity: 0.9 }}>{al.body}</small>
                  </div>
                ))}
              </div>
            )}

            {ovrSummary.breakout_stars.length > 0 && (
              <div>
                <strong>Top Estrellas Emergentes (objetivos de clubes grandes)</strong>
                <div style={{ maxHeight: 220, overflowY: "auto", marginTop: 6 }}>
                  <table className="data-table">
                    <thead>
                      <tr>
                        <th>Jugador</th>
                        <th>Club</th>
                        <th>OVR</th>
                        <th>Confianza</th>
                        <th>Motivo</th>
                      </tr>
                    </thead>
                    <tbody>
                      {ovrSummary.breakout_stars.slice(0, 10).map((p) => (
                        <tr key={p.ea_player_id}>
                          <td><strong>{p.player_name}</strong></td>
                          <td>{p.team_name}</td>
                          <td style={{ color: "#22c55e", fontWeight: 700 }}>
                            {p.old_ovr} → {p.new_ovr} (+{p.ovr_delta})
                          </td>
                          <td>{p.new_confidence}/100</td>
                          <td><small className="muted">{p.reason}</small></td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </div>
            )}
          </div>
        )}
      </div>

      {/* Motor 2: Economía por Escalón y Mercado IA */}
      <div className="card form-stack">
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "flex-start", gap: 12, flexWrap: "wrap" }}>
          <div>
            <h3 style={{ margin: 0 }}>2. Control Económico por Escalón (Pérdidas / Equilibrio / Beneficios) y Mercado IA</h3>
            <small className="muted" style={{ display: "block", marginTop: 4 }}>
              Elimina la inflación infinita: cumplir objetivos mantiene presupuesto; fracasar en Champions o caer de Europa genera pérdidas severas y obliga a vender. La IA rejuvenece plantillas top (sustituyendo titulares de 35–40 años) según su presupuesto real.
            </small>
          </div>
          <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
            <label style={{ display: "flex", alignItems: "center", gap: 6, fontSize: "0.86rem", cursor: "pointer" }}>
              <input
                type="checkbox"
                checked={runAiMarket}
                onChange={(e) => setRunAiMarket(e.target.checked)}
              />
              Ejecutar fichajes IA por necesidad
            </label>
            <button type="button" disabled={busyEco} onClick={() => void handleRunEconomy()}>
              {busyEco ? "Calculando cierre..." : "Aplicar Balance Económico y Mercado IA"}
            </button>
          </div>
        </div>

        {ecoResult?.user_club_report && (
          <div
            style={{
              padding: "12px 16px",
              borderRadius: 10,
              border: "1px solid var(--border)",
              background: "rgba(255,255,255,0.03)",
            }}
          >
            <div style={{ display: "flex", justifyContent: "space-between", flexWrap: "wrap", gap: 8 }}>
              <strong>
                Tu Club: {ecoResult.user_club_report.team_name} ({ecoResult.user_club_report.tier_label})
              </strong>
              <span
                style={{
                  fontWeight: 700,
                  color:
                    ecoResult.user_club_report.outcome === "profit"
                      ? "#22c55e"
                      : ecoResult.user_club_report.outcome === "loss"
                        ? "#ef4444"
                        : "#94a3b8",
                }}
              >
                {ecoResult.user_club_report.outcome_label} ({fmtMoney(ecoResult.user_club_report.delta_budget)}) → Presupuesto:{" "}
                {fmtAbsMoney(ecoResult.user_club_report.new_budget)}
              </span>
            </div>
            <small className="muted" style={{ display: "block", marginTop: 4 }}>
              {ecoResult.user_club_report.summary}
            </small>
          </div>
        )}

        {ecoResult && ecoResult.ai_transfers.length > 0 && (
          <div>
            <strong>Traspasos IA ejecutados (Relevo generacional y estrellas emergentes)</strong>
            <div style={{ maxHeight: 220, overflowY: "auto", marginTop: 6 }}>
              <table className="data-table">
                <thead>
                  <tr>
                    <th>Jugador</th>
                    <th>Origen</th>
                    <th>Destino</th>
                    <th>Traspaso</th>
                    <th>Motivo táctico / económico</th>
                  </tr>
                </thead>
                <tbody>
                  {ecoResult.ai_transfers.map((tr) => (
                    <tr key={`${tr.ea_player_id}-${tr.to_team_id}`}>
                      <td>
                        <strong>{tr.player_name}</strong> ({tr.player_age}a · {tr.player_ovr} OVR)
                      </td>
                      <td>{tr.from_team_name}</td>
                      <td><strong>{tr.to_team_name}</strong></td>
                      <td style={{ color: "#22c55e", fontWeight: 700 }}>{fmtAbsMoney(tr.fee)}</td>
                      <td><small className="muted">{tr.reason}</small></td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        )}

        {activeLedger.length > 0 && (
          <div>
            <strong>Auditoría Financiera de Clubes ({activeLedger.length} clubes evaluados)</strong>
            <div style={{ maxHeight: 240, overflowY: "auto", marginTop: 6 }}>
              <table className="data-table">
                <thead>
                  <tr>
                    <th>Club</th>
                    <th>Escalón</th>
                    <th>Resultado</th>
                    <th>Variación</th>
                    <th>Nuevo Presupuesto</th>
                    <th>Estado</th>
                  </tr>
                </thead>
                <tbody>
                  {activeLedger.slice(0, 30).map((c) => (
                    <tr key={c.ea_team_id}>
                      <td><strong>{c.team_name}</strong></td>
                      <td>{c.tier_label}</td>
                      <td
                        style={{
                          fontWeight: 700,
                          color:
                            c.outcome === "profit"
                              ? "#22c55e"
                              : c.outcome === "loss"
                                ? "#ef4444"
                                : "#cbd5e1",
                        }}
                      >
                        {c.outcome_label}
                      </td>
                      <td>{fmtMoney(c.delta_budget)}</td>
                      <td><strong>{fmtAbsMoney(c.new_budget)}</strong></td>
                      <td>
                        {c.must_sell ? (
                          <span style={{ color: "#ef4444", fontWeight: 700 }}>Obligado a vender</span>
                        ) : (
                          <small className="muted">Saneado</small>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
