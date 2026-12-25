import { useEffect, useMemo, useRef, useState } from "react";
import type { AssetsStatus, LiveSquadPlayer } from "../types/career";
import { getFaceUrl, getInitials, posIdToLabel } from "../utils/media";
import { loadCareerPref, saveCareerPref } from "../data/prefs";

interface TacticalPitchProps {
  formation: string;
  slots: string[];
  players: LiveSquadPlayer[];
  assets: AssetsStatus | null;
  storageKey: string;
  onPlayerClick: (player: LiveSquadPlayer) => void;
}

interface TacticalIdea {
  mentality: string;
  pressing: string;
  defensiveLine: string;
  passing: string;
  tempo: string;
}

const DEFAULT_IDEA: TacticalIdea = {
  mentality: "Equilibrada",
  pressing: "Tras pérdida",
  defensiveLine: "Media",
  passing: "Combinativo",
  tempo: "Normal",
};

const BASE_COORDS: Record<string, { x: number; y: number }> = {
  POR: { x: 50, y: 91 },
  LD: { x: 84, y: 76 },
  CAD: { x: 88, y: 68 },
  DFC: { x: 50, y: 78 },
  LI: { x: 16, y: 76 },
  CAI: { x: 12, y: 68 },
  MCD: { x: 50, y: 61 },
  MD: { x: 84, y: 49 },
  MC: { x: 50, y: 49 },
  MI: { x: 16, y: 49 },
  MCO: { x: 50, y: 36 },
  ED: { x: 84, y: 24 },
  EI: { x: 16, y: 24 },
  SD: { x: 50, y: 25 },
  DC: { x: 50, y: 14 },
};

function slotCoords(slots: string[]): { x: number; y: number }[] {
  const seen = new Map<string, number>();
  const totals = slots.reduce<Map<string, number>>((acc, slot) => {
    acc.set(slot, (acc.get(slot) ?? 0) + 1);
    return acc;
  }, new Map());

  return slots.map((slot) => {
    const base = BASE_COORDS[slot] ?? { x: 50, y: 50 };
    const total = totals.get(slot) ?? 1;
    const index = seen.get(slot) ?? 0;
    seen.set(slot, index + 1);
    if (total === 1) return base;
    const spread = Math.min(42, 18 * (total - 1));
    const x = base.x - spread / 2 + (spread / Math.max(1, total - 1)) * index;
    return { x: Math.max(8, Math.min(92, x)), y: base.y };
  });
}

const IDEA_OPTIONS: Record<keyof TacticalIdea, string[]> = {
  mentality: ["Muy defensiva", "Defensiva", "Equilibrada", "Ofensiva", "Muy ofensiva"],
  pressing: ["Replegar", "Bloque medio", "Tras pérdida", "Presión alta", "Presión constante"],
  defensiveLine: ["Baja", "Media-baja", "Media", "Alta", "Muy alta"],
  passing: ["Directo", "Combinativo", "Posesión", "Por bandas", "Contraataque"],
  tempo: ["Lento", "Normal", "Alto", "Muy alto"],
};

function parseIdea(raw: string | null): TacticalIdea {
  if (!raw) return DEFAULT_IDEA;
  try {
    const parsed = JSON.parse(raw) as Partial<TacticalIdea>;
    const out = { ...DEFAULT_IDEA };
    (Object.keys(IDEA_OPTIONS) as (keyof TacticalIdea)[]).forEach((k) => {
      if (parsed[k] && IDEA_OPTIONS[k].includes(parsed[k] as string)) out[k] = parsed[k] as string;
    });
    return out;
  } catch {
    return DEFAULT_IDEA;
  }
}

export function TacticalPitch({
  formation,
  slots,
  players,
  assets,
  storageKey,
  onPlayerClick,
}: TacticalPitchProps) {
  const [idea, setIdea] = useState<TacticalIdea>(DEFAULT_IDEA);
  const coords = useMemo(() => slotCoords(slots), [slots]);
  const starters = players.slice(0, 11);
  const bench = players.slice(11, 20);
  // La idea vive en la BD de la carrera (meta), no en localStorage.
  // loadedKeyRef evita guardar el default antes de que llegue el valor de BD.
  const loadedKeyRef = useRef<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    loadedKeyRef.current = null;
    void loadCareerPref(storageKey).then((raw) => {
      if (cancelled) return;
      setIdea(parseIdea(raw));
      loadedKeyRef.current = storageKey;
    });
    return () => {
      cancelled = true;
    };
  }, [storageKey]);

  function updateIdea(patch: Partial<TacticalIdea>) {
    setIdea((current) => {
      const next = { ...current, ...patch };
      if (loadedKeyRef.current === storageKey) {
        void saveCareerPref(storageKey, JSON.stringify(next));
      }
      return next;
    });
  }

  const controls: {
    key: keyof TacticalIdea;
    label: string;
    options: string[];
  }[] = [
    { key: "mentality", label: "Mentalidad", options: ["Muy defensiva", "Defensiva", "Equilibrada", "Ofensiva", "Muy ofensiva"] },
    { key: "pressing", label: "Presión", options: ["Replegar", "Bloque medio", "Tras pérdida", "Presión alta", "Presión constante"] },
    { key: "defensiveLine", label: "Línea defensiva", options: ["Baja", "Media-baja", "Media", "Alta", "Muy alta"] },
    { key: "passing", label: "Estilo de pase", options: ["Directo", "Combinativo", "Posesión", "Por bandas", "Contraataque"] },
    { key: "tempo", label: "Ritmo", options: ["Lento", "Normal", "Alto", "Muy alto"] },
  ];

  return (
    <section className="card fm-tactics" aria-label="Pizarra táctica">
      <header className="squad-toolbar">
        <div>
          <h3 className="profile-section-title" style={{ margin: 0 }}>
            Pizarra táctica · {formation}
          </h3>
          <small className="muted">
            XI según tu orden actual. Arrastra en la tabla para intercambiar jugadores; pulsa una ficha para abrir su perfil.
          </small>
        </div>
        <span className="badge">Idea guardada en este equipo</span>
      </header>

      <div className="fm-tactics-layout">
        <div className="fm-pitch" role="list" aria-label={`Once inicial ${formation}`}>
          <div className="fm-pitch-halfway" />
          <div className="fm-pitch-circle" />
          <div className="fm-pitch-box fm-pitch-box-top" />
          <div className="fm-pitch-box fm-pitch-box-bottom" />
          {starters.map((player, index) => {
            const face = getFaceUrl(assets, player.playerid);
            const coord = coords[index] ?? { x: 50, y: 50 };
            return (
              <button
                key={player.playerid}
                type="button"
                role="listitem"
                className="fm-pitch-player"
                style={{ left: `${coord.x}%`, top: `${coord.y}%` }}
                onClick={() => onPlayerClick(player)}
                title={`${slots[index] ?? ""} · ${player.name ?? player.playerid} · OVR ${player.ovr ?? "—"}`}
              >
                <span className="fm-pitch-avatar">
                  {face ? <img src={face} alt="" /> : getInitials(player.name)}
                </span>
                <span className="fm-pitch-name">{player.name ?? `#${player.playerid}`}</span>
                <small>{slots[index]} · {player.ovr ?? "—"}{posIdToLabel(player.position_id) !== slots[index] ? ` · fuera de posición (${posIdToLabel(player.position_id)})` : ""}</small>
                <small className="fm-pitch-mini-stats">
                  {player.avg_rating
                    ? `Nota ${(player.avg_rating > 10 ? player.avg_rating / 10 : player.avg_rating).toFixed(2)}`
                    : `${player.goals ?? 0}G · ${player.assists ?? 0}A`}
                </small>
              </button>
            );
          })}
          {starters.length === 0 && (
            <p className="fm-pitch-empty">Sincroniza tu Modo Carrera para ver el XI en la pizarra.</p>
          )}
        </div>

        <div className="fm-tactics-side">
          <h4>Idea de juego</h4>
          <div className="fm-tactics-controls-row">
          {controls.map((control) => (
            <label key={control.key} className="fm-tactic-control">
              <span>{control.label}</span>
              <select
                value={idea[control.key]}
                onChange={(event) => updateIdea({ [control.key]: event.target.value })}
              >
                {control.options.map((option) => (
                  <option key={option} value={option}>{option}</option>
                ))}
              </select>
            </label>
          ))}
          </div>
          <p className="muted fm-tactics-note">
            De momento esta idea se guarda en Touchline FC. Aplicarla automáticamente a los sliders de EA FC 25 queda pendiente de validar en el juego.
          </p>
          <h4>Banquillo ({bench.length})</h4>
          {bench.length === 0 ? (
            <p className="muted">Sin suplentes sincronizados.</p>
          ) : (
            <ol className="fm-bench-grid">
              {bench.map((player) => {
                const face = getFaceUrl(assets, player.playerid);
                const pos = posIdToLabel(player.position_id);
                const lineClass =
                  pos === "POR"
                    ? "gk"
                    : ["DFC", "LD", "LI", "CAD", "CAI"].includes(pos)
                      ? "def"
                      : ["MCD", "MC", "MCO", "MD", "MI"].includes(pos)
                        ? "mid"
                        : "att";
                const parts = (player.name ?? String(player.playerid)).trim().split(/\s+/);
                const displayName =
                  parts.length >= 2 && parts[0].length + parts[parts.length - 1].length > 13
                    ? `${parts[0][0]}. ${parts[parts.length - 1]}`
                    : (player.name ?? String(player.playerid));
                return (
                  <li key={player.playerid}>
                    <button
                      type="button"
                      className="fm-bench-card"
                      onClick={() => onPlayerClick(player)}
                      title={`#${player.jersey ?? "—"} ${player.name ?? player.playerid} · ${pos} · OVR ${player.ovr ?? "—"}`}
                    >
                      <div className="fm-bench-avatar-wrap">
                        {face ? (
                          <img src={face} alt="" className="fm-bench-avatar" />
                        ) : (
                          <span className="fm-bench-avatar fm-bench-avatar-fallback">
                            {getInitials(player.name ?? String(player.playerid))}
                          </span>
                        )}
                        {player.game_injured && (
                          <span className="fm-bench-status-dot is-injured" title="Lesionado">+</span>
                        )}
                        {!player.game_injured && player.game_suspended && (
                          <span className="fm-bench-status-dot is-suspended" title="Sancionado" />
                        )}
                      </div>
                      <div className="fm-bench-info">
                        <span className="fm-bench-name">{displayName}</span>
                        <span className="fm-bench-meta">
                          <span className={`pos-pill pos-${lineClass} fm-bench-pos`}>{pos}</span>
                          <span className="fm-bench-jersey">#{player.jersey ?? "—"}</span>
                        </span>
                      </div>
                      <strong className="fm-bench-ovr">{player.ovr ?? "—"}</strong>
                    </button>
                  </li>
                );
              })}
            </ol>
          )}
          {players.length > 20 && (
            <p className="muted fm-bench-more">
              +{players.length - 20} jugadores más en plantilla fuera del banquillo
            </p>
          )}
        </div>
      </div>
    </section>
  );
}
