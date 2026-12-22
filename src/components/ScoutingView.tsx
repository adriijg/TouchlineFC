import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { invalidateInvokeCache, invokeCached } from "../data/invokeCache";
import type { LeagueSummary, Scout, ScoutReport } from "../types/career";

// Vista de ojeadores estilo FM: asignaciones (liga/posición/agentes libres/
// promesas/contratos que expiran/general), informes con nota y recomendación
// y lista de objetivos. Sin clases CSS nuevas: reutiliza card, badge,
// badge-soft, btn-secondary, btn-danger, btn-link, news-pills/news-pill,
// pos-pill, ovr-box/pot-box, fm-confidence-bar, alert-error, news-empty,
// neg-msg y muted de App.css; el layout va con estilos inline.

const FOCUS_TYPES: { key: string; label: string }[] = [
  { key: "league", label: "Liga" },
  { key: "position", label: "Posición" },
  { key: "free_agents", label: "Agentes libres" },
  { key: "prospects", label: "Promesas" },
  { key: "expiring", label: "Contratos que expiran" },
  { key: "any", label: "General" },
];

const POSITIONS = [
  "POR", "DFC", "LD", "LI", "CAD", "CAI", "MCD", "MC",
  "MCO", "MD", "MI", "ED", "EI", "DC", "SD",
];

const STATUS_FILTERS: { key: string; label: string }[] = [
  { key: "all", label: "Todos" },
  { key: "new", label: "Nuevos" },
  { key: "shortlisted", label: "Objetivos" },
  { key: "dismissed", label: "Descartados" },
];

const STATUS_LABELS: Record<string, string> = {
  new: "Nuevo",
  shortlisted: "Objetivo",
  dismissed: "Descartado",
};

const GRADE_COLORS: Record<string, string> = {
  A: "#22c55e",
  B: "#84cc16",
  C: "#eab308",
  D: "#f97316",
  E: "#ef4444",
};

interface Props {
  inGameDate: string;
  seasonLabel: string;
  userTeamId: number | null;
  referenceYear: number;
  leagues: LeagueSummary[];
  onOpenPlayer: (eaPlayerId: number, playerName: string) => void;
}

const eur = new Intl.NumberFormat("es-ES", {
  style: "currency",
  currency: "EUR",
  maximumFractionDigits: 0,
});

function formatMoney(amount: number): string {
  return eur.format(amount);
}

function posClass(position: string): string {
  const p = position.trim().toUpperCase();
  if (p === "POR") return "pos-pill pos-gk";
  if (["DFC", "LD", "LI", "CAD", "CAI"].includes(p)) return "pos-pill pos-def";
  if (["DC", "SD", "ED", "EI"].includes(p)) return "pos-pill pos-att";
  return "pos-pill pos-mid";
}

function defaultFocusValue(focusType: string, leagues: LeagueSummary[]): string {
  if (focusType === "league") return leagues[0]?.name ?? "";
  if (focusType === "position") return "MC";
  return "";
}

function FocusSelects({
  focusType,
  focusValue,
  leagues,
  disabled,
  onChange,
}: {
  focusType: string;
  focusValue: string;
  leagues: LeagueSummary[];
  disabled?: boolean;
  onChange: (focusType: string, focusValue: string) => void;
}) {
  const valueOptions =
    focusType === "league"
      ? leagues.map((l) => l.name)
      : focusType === "position"
        ? POSITIONS
        : [];
  // Conserva un valor guardado que ya no esté entre las opciones (p. ej.
  // una liga renombrada) para no perderlo al abrir la vista.
  const options =
    focusValue && !valueOptions.includes(focusValue)
      ? [focusValue, ...valueOptions]
      : valueOptions;
  return (
    <>
      <label>
        Foco
        <select
          value={focusType}
          disabled={disabled}
          onChange={(e) =>
            onChange(e.target.value, defaultFocusValue(e.target.value, leagues))
          }
        >
          {FOCUS_TYPES.map((f) => (
            <option key={f.key} value={f.key}>
              {f.label}
            </option>
          ))}
        </select>
      </label>
      <label>
        {focusType === "league"
          ? "Liga"
          : focusType === "position"
            ? "Posición"
            : "Detalle"}
        {options.length > 0 ? (
          <select
            value={focusValue}
            disabled={disabled}
            onChange={(e) => onChange(focusType, e.target.value)}
          >
            {options.map((o) => (
              <option key={o} value={o}>
                {o}
              </option>
            ))}
          </select>
        ) : (
          <select value="" disabled>
            <option value="">
              {focusType === "league"
                ? "Sin ligas disponibles"
                : "Sin valor específico"}
            </option>
          </select>
        )}
      </label>
    </>
  );
}

function JudgingBar({ label, value }: { label: string; value: number }) {
  const clamped = Math.max(0, Math.min(20, value));
  return (
    <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
      <span className="muted" style={{ minWidth: 128, fontSize: "0.82rem" }}>
        {label}
      </span>
      <div className="fm-confidence-bar" style={{ flex: 1 }}>
        <span style={{ width: `${(clamped / 20) * 100}%` }} />
      </div>
      <strong style={{ minWidth: 44, textAlign: "right" }}>{clamped}/20</strong>
    </div>
  );
}

function ScoutCard({
  scout,
  leagues,
  busy,
  onSave,
  onDelete,
  onRun,
}: {
  scout: Scout;
  leagues: LeagueSummary[];
  busy: string | null;
  onSave: (scout: Scout, name: string, focusType: string, focusValue: string) => void;
  onDelete: (scout: Scout) => void;
  onRun: (scout: Scout) => void;
}) {
  const [name, setName] = useState(scout.name);
  const [focusType, setFocusType] = useState(scout.focus_type);
  const [focusValue, setFocusValue] = useState(scout.focus_value);
  const dirty =
    name.trim() !== scout.name ||
    focusType !== scout.focus_type ||
    focusValue !== scout.focus_value;
  const running = busy === `run-${scout.id}`;
  const saving = busy === `save-${scout.id}`;
  const deleting = busy === `delete-${scout.id}`;

  return (
    <div className="card" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
      <div className="section-head">
        <input
          value={name}
          aria-label="Nombre del ojeador"
          disabled={busy !== null}
          onChange={(e) => setName(e.target.value)}
          style={{ fontWeight: 700, flex: 1, marginRight: 8 }}
        />
        <span className="badge-soft">{scout.reports_count} informes</span>
      </div>
      <JudgingBar label="Juzgar habilidad" value={scout.judging_ability} />
      <JudgingBar label="Juzgar potencial" value={scout.judging_potential} />
      <div
        style={{
          display: "grid",
          gridTemplateColumns: "1fr 1fr",
          gap: 10,
        }}
      >
        <FocusSelects
          focusType={focusType}
          focusValue={focusValue}
          leagues={leagues}
          disabled={busy !== null}
          onChange={(t, v) => {
            setFocusType(t);
            setFocusValue(v);
          }}
        />
      </div>
      <p className="muted" style={{ margin: 0, fontSize: "0.82rem" }}>
        {scout.last_report_date
          ? `Último informe: ${scout.last_report_date}`
          : "Todavía no ha entregado informes"}
        {scout.created_date ? ` · Incorporado el ${scout.created_date}` : ""}
      </p>
      <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
        <button
          type="button"
          disabled={busy !== null}
          onClick={() => onRun(scout)}
        >
          {running ? "Ojeando…" : "Enviar a ojear"}
        </button>
        {dirty && (
          <button
            type="button"
            className="btn-secondary"
            disabled={busy !== null || !name.trim()}
            onClick={() => onSave(scout, name.trim(), focusType, focusValue)}
          >
            {saving ? "Guardando…" : "Guardar asignación"}
          </button>
        )}
        <button
          type="button"
          className="btn-danger"
          disabled={busy !== null}
          onClick={() => onDelete(scout)}
        >
          {deleting ? "Borrando…" : "Borrar"}
        </button>
      </div>
      {dirty && (
        <p className="muted" style={{ margin: 0, fontSize: "0.82rem" }}>
          Cambios sin guardar: se aplicarán al guardar la asignación.
        </p>
      )}
    </div>
  );
}

function ReportCard({
  report,
  referenceYear,
  busy,
  onOpenPlayer,
  onSetStatus,
}: {
  report: ScoutReport;
  referenceYear: number;
  busy: string | null;
  onOpenPlayer: (eaPlayerId: number, playerName: string) => void;
  onSetStatus: (report: ScoutReport, status: string) => void;
}) {
  const acting = busy === `report-${report.id}`;
  const expiringSoon =
    report.contract_until > 0 && report.contract_until <= referenceYear + 1;
  return (
    <div className="card" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
      <div style={{ display: "flex", gap: 12, alignItems: "flex-start" }}>
        <span
          className="badge"
          title={`Nota ${report.grade} · ${report.score}/100`}
          style={{
            background: GRADE_COLORS[report.grade] ?? "var(--surface-2)",
            color: "#041d0c",
            fontSize: "1rem",
            padding: "6px 12px",
          }}
        >
          {report.grade} · {report.score}
        </span>
        <div style={{ flex: 1, minWidth: 0 }}>
          <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
            <button
              type="button"
              className="btn-link"
              style={{ fontSize: "1.05rem", fontWeight: 700, padding: 0 }}
              onClick={() => onOpenPlayer(report.ea_player_id, report.player_name)}
            >
              {report.player_name}
            </button>
            <span className={posClass(report.position)}>{report.position}</span>
            {report.age !== null && <span className="badge-soft">{report.age} años</span>}
            <span className="badge-soft">
              {STATUS_LABELS[report.status] ?? report.status}
            </span>
          </div>
          <p className="muted" style={{ margin: "4px 0 0", fontSize: "0.85rem" }}>
            {report.team_name || "Sin equipo registrado"}
            {report.league_name ? ` · ${report.league_name}` : ""}
            {report.scout_name ? ` · Informe de ${report.scout_name}` : ""}
            {report.in_game_date ? ` · ${report.in_game_date}` : ""}
          </p>
        </div>
        <div style={{ display: "flex", gap: 8 }}>
          <div className="ovr-box" title="OVR observado por el ojeador (estimado)">
            <small>OVR ≈</small>
            <strong>{report.observed_ovr}</strong>
          </div>
          <div className="ovr-box pot-box" title="Potencial observado por el ojeador (estimado)">
            <small>POT ≈</small>
            <strong>{report.observed_pot}</strong>
          </div>
        </div>
      </div>

      <div>
        <span className="badge">{report.recommendation}</span>
      </div>
      {report.summary && <p style={{ margin: 0 }}>{report.summary}</p>}
      {report.strengths && (
        <p style={{ margin: 0 }}>
          <strong>Fortalezas:</strong> {report.strengths}
        </p>
      )}
      {report.concerns && (
        <p style={{ margin: 0 }}>
          <strong>Preocupaciones:</strong> {report.concerns}
        </p>
      )}
      <p className="muted" style={{ margin: 0, fontSize: "0.88rem" }}>
        Valor estimado {formatMoney(report.est_value)} · Salario estimado{" "}
        {formatMoney(report.est_wage)}/semana ·{" "}
        {report.contract_until > 0
          ? `Contrato hasta ${report.contract_until}`
          : "Contrato no registrado"}
        {expiringSoon ? " · Expira pronto" : ""}
      </p>
      <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
        {report.status !== "shortlisted" && (
          <button
            type="button"
            disabled={busy !== null}
            onClick={() => onSetStatus(report, "shortlisted")}
          >
            {acting ? "Guardando…" : "Añadir a objetivos"}
          </button>
        )}
        {report.status !== "new" && (
          <button
            type="button"
            className="btn-secondary"
            disabled={busy !== null}
            onClick={() => onSetStatus(report, "new")}
          >
            Reabrir
          </button>
        )}
        {report.status !== "dismissed" && (
          <button
            type="button"
            className="btn-secondary"
            disabled={busy !== null}
            onClick={() => onSetStatus(report, "dismissed")}
          >
            Descartar
          </button>
        )}
      </div>
    </div>
  );
}

export function ScoutingView({
  inGameDate,
  seasonLabel,
  userTeamId,
  referenceYear,
  leagues,
  onOpenPlayer,
}: Props) {
  const [scouts, setScouts] = useState<Scout[]>([]);
  const [reports, setReports] = useState<ScoutReport[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [filter, setFilter] = useState("all");
  const [newName, setNewName] = useState("");
  const [newFocusType, setNewFocusType] = useState("any");
  const [newFocusValue, setNewFocusValue] = useState("");

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const [scoutList, reportList] = await Promise.all([
        invokeCached<Scout[]>("list_scouts", undefined, { ttlMs: 30_000 }),
        invokeCached<ScoutReport[]>("list_scout_reports", { status: null }, { ttlMs: 30_000 }),
      ]);
      setScouts(scoutList);
      setReports(reportList);
    } catch (e) {
      setError(`No se pudieron cargar los ojeadores: ${String(e)}`);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const runAction = async (key: string, action: () => Promise<void>) => {
    setBusy(key);
    setError(null);
    setNotice(null);
    try {
      await action();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(null);
    }
  };

  const createScout = () =>
    runAction("create", async () => {
      const updated = await invoke<Scout[]>("create_scout", {
        name: newName.trim(),
        focusType: newFocusType,
        focusValue: newFocusValue,
        inGameDate,
      });
      setScouts(updated);
      invalidateInvokeCache("list_scouts");
      setNewName("");
      setNotice("Ojeador incorporado. Envíalo a ojear cuando quieras.");
    });

  const saveScout = (scout: Scout, name: string, focusType: string, focusValue: string) =>
    runAction(`save-${scout.id}`, async () => {
      const updated = await invoke<Scout[]>("update_scout_assignment", {
        scoutId: scout.id,
        name,
        focusType,
        focusValue,
      });
      setScouts(updated);
      invalidateInvokeCache("list_scouts");
      setNotice(`Asignación de ${name} guardada.`);
    });

  const deleteScout = (scout: Scout) => {
    if (!window.confirm(`¿Borrar al ojeador ${scout.name}?`)) return;
    void runAction(`delete-${scout.id}`, async () => {
      const updated = await invoke<Scout[]>("delete_scout", { scoutId: scout.id });
      setScouts(updated);
      invalidateInvokeCache("list_scouts");
      setNotice(`Ojeador ${scout.name} borrado.`);
    });
  };

  const runScout = (scout: Scout) =>
    runAction(`run-${scout.id}`, async () => {
      const knownIds = new Set(reports.map((r) => r.id));
      const reportList = await invoke<ScoutReport[]>("run_scout_assignment", {
        scoutId: scout.id,
        inGameDate,
        seasonLabel,
        userTeamId,
        referenceYear,
      });
      setReports(reportList);
      setScouts((prev) =>
        prev.map((s) =>
          s.id === scout.id
            ? {
                ...s,
                last_report_date: inGameDate,
                reports_count: reportList.filter((r) => r.scout_id === scout.id).length,
              }
            : s
        )
      );
      invalidateInvokeCache("list_scout_reports");
      invalidateInvokeCache("list_scouts");
      const fresh = reportList.filter((r) => !knownIds.has(r.id)).length;
      setFilter("new");
      setNotice(
        fresh > 0
          ? `${scout.name} ha entregado ${fresh} informe${fresh === 1 ? "" : "s"} nuevo${fresh === 1 ? "" : "s"}.`
          : `${scout.name} ha vuelto sin informes nuevos.`,
      );
    });

  const setReportStatus = (report: ScoutReport, status: string) =>
    runAction(`report-${report.id}`, async () => {
      const updated = await invoke<ScoutReport[]>("set_scout_report_status", {
        reportId: report.id,
        status,
      });
      // El comando puede devolver solo el informe tocado o la lista entera:
      // fusionar por id cubre ambos casos.
      setReports((prev) => {
        const byId = new Map(prev.map((r) => [r.id, r]));
        for (const r of updated) byId.set(r.id, r);
        if (updated.length === 0) {
          const current = byId.get(report.id);
          if (current) byId.set(report.id, { ...current, status });
        }
        return [...byId.values()];
      });
      invalidateInvokeCache("list_scout_reports");
      setNotice(
        status === "shortlisted"
          ? `${report.player_name} añadido a objetivos.`
          : status === "dismissed"
            ? `Informe de ${report.player_name} descartado.`
            : `Informe de ${report.player_name} reabierto.`,
      );
    });

  const counts = useMemo(() => {
    const byStatus: Record<string, number> = {
      all: reports.filter((r) => r.status !== "dismissed").length,
    };
    for (const r of reports) byStatus[r.status] = (byStatus[r.status] ?? 0) + 1;
    return byStatus;
  }, [reports]);

  const visibleReports = useMemo(
    () =>
      reports
        .filter((r) =>
          filter === "all" ? r.status !== "dismissed" : r.status === filter
        )
        .sort((a, b) => b.score - a.score || b.id - a.id),
    [reports, filter],
  );

  const shortlisted = useMemo(
    () => reports.filter((r) => r.status === "shortlisted"),
    [reports],
  );

  if (loading) {
    return (
      <div className="card">
        <p className="muted" style={{ margin: 0 }}>
          Cargando ojeadores e informes…
        </p>
      </div>
    );
  }

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 16 }}>
      <div className="section-head">
        <div>
          <h2 style={{ margin: 0 }}>Ojeadores</h2>
          <p className="muted" style={{ margin: "4px 0 0" }}>
            Asigna un foco a cada ojeador y envíalo a ojear: sus informes
            estiman OVR y potencial (≈) según su capacidad de juzgar.
          </p>
        </div>
        <span className="badge-soft">
          Objetivos: {counts.shortlisted ?? 0}
        </span>
      </div>

      {error && (
        <div className="alert-error" role="alert">
          {error}{" "}
          <button type="button" className="btn-secondary btn-tiny" onClick={() => void load()}>
            Reintentar
          </button>
        </div>
      )}
      {notice && <div className="neg-msg">{notice}</div>}
      {userTeamId === null && (
        <p className="muted" style={{ margin: 0 }}>
          Sin equipo de usuario detectado: los informes se generarán sin
          comparar con la media de tu plantilla.
        </p>
      )}

      {scouts.length === 0 ? (
        <div className="news-empty">
          <strong>Todavía no tienes ojeadores.</strong>
          <span>Crea el primero abajo y asígnale un foco de búsqueda.</span>
        </div>
      ) : (
        <div
          style={{
            display: "grid",
            gridTemplateColumns: "repeat(auto-fill, minmax(340px, 1fr))",
            gap: 14,
          }}
        >
          {scouts.map((scout) => (
            <ScoutCard
              key={scout.id}
              scout={scout}
              leagues={leagues}
              busy={busy}
              onSave={(s, n, t, v) => void saveScout(s, n, t, v)}
              onDelete={deleteScout}
              onRun={(s) => void runScout(s)}
            />
          ))}
        </div>
      )}

      <div className="card">
        <h3>Nuevo ojeador</h3>
        <div
          style={{
            display: "grid",
            gridTemplateColumns: "repeat(auto-fit, minmax(180px, 1fr))",
            gap: 10,
            alignItems: "end",
          }}
        >
          <label>
            Nombre
            <input
              value={newName}
              placeholder="Nombre del ojeador"
              disabled={busy !== null}
              onChange={(e) => setNewName(e.target.value)}
            />
          </label>
          <FocusSelects
            focusType={newFocusType}
            focusValue={newFocusValue}
            leagues={leagues}
            disabled={busy !== null}
            onChange={(t, v) => {
              setNewFocusType(t);
              setNewFocusValue(v);
            }}
          />
          <button
            type="button"
            disabled={busy !== null || !newName.trim()}
            onClick={() => void createScout()}
          >
            {busy === "create" ? "Creando…" : "Crear ojeador"}
          </button>
        </div>
      </div>

      <div className="section-head">
        <h2 style={{ margin: 0 }}>Informes de ojeo</h2>
        <span className="muted">
          {counts.new ?? 0} nuevos · {counts.shortlisted ?? 0} objetivos ·{" "}
          {counts.dismissed ?? 0} descartados
        </span>
      </div>

      {shortlisted.length > 0 && filter !== "shortlisted" && (
        <div className="card" style={{ padding: "12px 16px" }}>
          <strong>Objetivos ({shortlisted.length}): </strong>
          {shortlisted.map((r, i) => (
            <span key={r.id}>
              {i > 0 ? ", " : ""}
              <button
                type="button"
                className="btn-link"
                style={{ padding: 0 }}
                onClick={() => onOpenPlayer(r.ea_player_id, r.player_name)}
              >
                {r.player_name}
              </button>{" "}
              <span className="muted">
                ({r.position}, nota {r.grade})
              </span>
            </span>
          ))}
        </div>
      )}

      <div className="news-pills" role="tablist" aria-label="Filtrar informes">
        {STATUS_FILTERS.map((f) => (
          <button
            key={f.key}
            type="button"
            className={`news-pill${filter === f.key ? " active" : ""}`}
            onClick={() => setFilter(f.key)}
          >
            {f.label} ({counts[f.key] ?? 0})
          </button>
        ))}
      </div>

      {reports.length === 0 ? (
        <div className="news-empty">
          <strong>Todavía no hay informes.</strong>
          <span>
            Envía a un ojeador a ojear y sus informes aparecerán aquí con
            nota, recomendación y nivel observado.
          </span>
        </div>
      ) : visibleReports.length === 0 ? (
        <div className="news-empty">Ningún informe en este filtro todavía.</div>
      ) : (
        <div className="cards-grid" style={{ gridTemplateColumns: "repeat(auto-fill, minmax(430px, 1fr))" }}>
          {visibleReports.map((report) => (
            <ReportCard
              key={report.id}
              report={report}
              referenceYear={referenceYear}
              busy={busy}
              onOpenPlayer={onOpenPlayer}
              onSetStatus={(r, s) => void setReportStatus(r, s)}
            />
          ))}
        </div>
      )}
    </div>
  );
}
