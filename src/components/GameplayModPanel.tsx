import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

export type GameplayPresetId =
  | "vanilla"
  | "touchline_fm"
  | "tactical_duel"
  | "champions_night"
  | "custom";

export interface GameplaySliders {
  game_pace: number;
  ball_weight: number;
  cpu_decision_speed: number;
  cpu_pressing: number;
  cpu_pass_risk: number;
  cpu_shot_aggression: number;
  gk_reflex_scale: number;
  human_error_scale: number;
  physicality_fouls: number;
}

export interface CareerSimRulesConfig {
  sim_goal_rate: number;
  sim_home_advantage: number;
  cup_upset_factor: number;
  ai_smart_transfers: boolean;
  youth_growth_rate: number;
  veteran_decline_brake: number;
}

export interface TouchlineEngineModConfig {
  enabled: boolean;
  preset: GameplayPresetId;
  contextual_rival_ai: boolean;
  sliders: GameplaySliders;
  career_rules: CareerSimRulesConfig;
}

export interface MatchAiContext {
  opponent_name: string;
  opponent_ovr: number;
  user_ovr: number;
  is_home: boolean;
  comp_name: string;
  squad_morale: number;
}

interface ResolvedMatchGameplayProfile {
  enabled: boolean;
  restore_vanilla: boolean;
  preset_label: string;
  tactical_archetype: string;
  summary_notes: string[];
  effective_sliders: GameplaySliders;
}

interface CareerRulesInstallStatus {
  installed: boolean;
  target_dir: string;
  installed_files: string[];
}

interface GameplayModPanelProps {
  nextMatchContext: MatchAiContext | null;
  inCareerMode: boolean;
  onApplyGameplayLive: () => void;
}

const PRESET_SLIDERS: Record<Exclude<GameplayPresetId, "custom">, GameplaySliders> = {
  vanilla: {
    game_pace: 1.0,
    ball_weight: 1.0,
    cpu_decision_speed: 1.0,
    cpu_pressing: 1.0,
    cpu_pass_risk: 1.0,
    cpu_shot_aggression: 1.0,
    gk_reflex_scale: 1.0,
    human_error_scale: 1.0,
    physicality_fouls: 1.0,
  },
  touchline_fm: {
    game_pace: 0.91,
    ball_weight: 1.08,
    cpu_decision_speed: 1.12,
    cpu_pressing: 1.09,
    cpu_pass_risk: 1.14,
    cpu_shot_aggression: 1.1,
    gk_reflex_scale: 1.04,
    human_error_scale: 1.15,
    physicality_fouls: 1.16,
  },
  tactical_duel: {
    game_pace: 0.88,
    ball_weight: 1.1,
    cpu_decision_speed: 1.08,
    cpu_pressing: 1.18,
    cpu_pass_risk: 1.06,
    cpu_shot_aggression: 1.05,
    gk_reflex_scale: 1.06,
    human_error_scale: 1.18,
    physicality_fouls: 1.22,
  },
  champions_night: {
    game_pace: 0.96,
    ball_weight: 1.05,
    cpu_decision_speed: 1.22,
    cpu_pressing: 1.2,
    cpu_pass_risk: 1.2,
    cpu_shot_aggression: 1.18,
    gk_reflex_scale: 1.08,
    human_error_scale: 1.08,
    physicality_fouls: 1.14,
  },
};

const SLIDER_META: Array<{
  key: keyof GameplaySliders;
  label: string;
  hint: string;
}> = [
  { key: "game_pace", label: "Ritmo de partido", hint: "< 1.00 = carrera más pausada y menos arcade" },
  { key: "ball_weight", label: "Peso y fricción de balón", hint: "> 1.00 = balón con más inercia real" },
  { key: "cpu_decision_speed", label: "Velocidad mental CPU", hint: "> 1.00 = reduce el kickdelay rival" },
  { key: "cpu_pressing", label: "Presión y marcaje CPU", hint: "Intensidad defensiva e intercepciones" },
  { key: "cpu_pass_risk", label: "Riesgo de pase CPU", hint: "Pases filtrados al hueco y centros" },
  { key: "cpu_shot_aggression", label: "Agresividad de tiro CPU", hint: "Disparos desde frontal y remates" },
  { key: "gk_reflex_scale", label: "Reflejos de porteros", hint: "Velocidad de estirada y blocaje" },
  { key: "human_error_scale", label: "Error bajo presión", hint: "> 1.00 = fallos reales en controles forzados" },
  { key: "physicality_fouls", label: "Contacto y faltas tácticas", hint: "Disputas cuerpo a cuerpo y faltas" },
];

export function GameplayModPanel({
  nextMatchContext,
  inCareerMode,
  onApplyGameplayLive,
}: GameplayModPanelProps) {
  const [cfg, setCfg] = useState<TouchlineEngineModConfig | null>(null);
  const [resolved, setResolved] = useState<ResolvedMatchGameplayProfile | null>(null);
  const [rulesStatus, setRulesStatus] = useState<CareerRulesInstallStatus | null>(null);
  const [statusMsg, setStatusMsg] = useState<string>("");
  const [rulesMsg, setRulesMsg] = useState<string>("");

  useEffect(() => {
    invoke<TouchlineEngineModConfig>("get_engine_mod_config")
      .then((loaded) => {
        setCfg(loaded);
        return invoke<ResolvedMatchGameplayProfile>("save_and_resolve_engine_mod", {
          config: loaded,
          context: nextMatchContext,
        });
      })
      .then(setResolved)
      .catch(() => {});

    invoke<CareerRulesInstallStatus>("get_career_rules_mod_status")
      .then(setRulesStatus)
      .catch(() => {});
  }, []);

  useEffect(() => {
    if (!cfg) return;
    invoke<ResolvedMatchGameplayProfile>("save_and_resolve_engine_mod", {
      config: cfg,
      context: nextMatchContext,
    })
      .then(setResolved)
      .catch(() => {});
  }, [nextMatchContext?.opponent_name, nextMatchContext?.opponent_ovr, nextMatchContext?.is_home]);

  const persistAndResolve = async (next: TouchlineEngineModConfig, pushToGame = false) => {
    setCfg(next);
    try {
      const prof = await invoke<ResolvedMatchGameplayProfile>("save_and_resolve_engine_mod", {
        config: next,
        context: nextMatchContext,
      });
      setResolved(prof);
      if (pushToGame) {
        onApplyGameplayLive();
        setStatusMsg(
          next.enabled && next.preset !== "vanilla"
            ? `Orden enviada a EA FC 25 (${prof.preset_label} · ${prof.tactical_archetype}). También se aplicará sola antes de cada partido.`
            : "Orden enviada a EA FC 25 para restaurar todos los parámetros originales (Vanilla)."
        );
      } else {
        setStatusMsg("Perfil guardado en gameplay_mod_active.json (listo para el próximo partido).");
      }
    } catch (err) {
      setStatusMsg(`Error guardando perfil: ${String(err)}`);
    }
  };

  if (!cfg) {
    return (
      <div className="card">
        <p className="muted" style={{ margin: 0 }}>Cargando motores de Gameplay y Simulación…</p>
      </div>
    );
  }

  const handleSelectPreset = (preset: GameplayPresetId) => {
    const nextSliders =
      preset === "custom" ? cfg.sliders : { ...PRESET_SLIDERS[preset] };
    void persistAndResolve({
      ...cfg,
      enabled: preset !== "vanilla" ? true : cfg.enabled,
      preset,
      sliders: nextSliders,
    });
  };

  const handleSliderChange = (key: keyof GameplaySliders, val: number) => {
    const next: TouchlineEngineModConfig = {
      ...cfg,
      enabled: true,
      preset: "custom",
      sliders: {
        ...cfg.sliders,
        [key]: Number(val.toFixed(2)),
      },
    };
    void persistAndResolve(next);
  };

  const handleUninstallRules = async () => {
    setRulesMsg("");
    try {
      const st = await invoke<CareerRulesInstallStatus>("uninstall_career_rules_mod_cmd");
      setRulesStatus(st);
      setRulesMsg("✓ Reglas desinstaladas: EA FC 25 volverá a usar su simulación y fichajes originales.");
    } catch (err) {
      setRulesMsg(`Error restaurando reglas: ${String(err)}`);
    }
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 14, width: "100%" }}>
      {/* Cabecera del Motor de Gameplay e IA */}
      <div className="card" style={{ display: "flex", flexDirection: "column", gap: 12 }}>
        <div
          style={{
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
            flexWrap: "wrap",
            gap: 12,
          }}
        >
          <div>
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <h2 style={{ margin: 0, fontSize: "1.05rem" }}>
                Touchline Engine &amp; Gameplay Mod
              </h2>
              <span className="badge-soft">
                {cfg.enabled && cfg.preset !== "vanilla" ? "ACTIVO" : "EA ORIGINAL"}
              </span>
            </div>
            <p className="muted" style={{ margin: "4px 0 0", fontSize: "0.83rem" }}>
              Ajusta la IA del rival, física de balón y ritmo en caliente mediante{" "}
              <code>GameplayAttribulator</code> (sin reiniciar el juego y arquitectura desacoplada lista para futuras entregas).
            </p>
          </div>
          <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
            <label style={{ display: "inline-flex", alignItems: "center", gap: 6, cursor: "pointer", fontSize: "0.83rem" }}>
              <input
                type="checkbox"
                checked={cfg.enabled}
                onChange={(e) => void persistAndResolve({ ...cfg, enabled: e.target.checked })}
              />
              <strong>Activar Gameplay en caliente</strong>
            </label>
            <label style={{ display: "inline-flex", alignItems: "center", gap: 6, cursor: "pointer", fontSize: "0.83rem" }}>
              <input
                type="checkbox"
                checked={cfg.contextual_rival_ai}
                onChange={(e) =>
                  void persistAndResolve({ ...cfg, contextual_rival_ai: e.target.checked })
                }
              />
              <span>IA dinámica según rival/contexto</span>
            </label>
            <button
              type="button"
              disabled={!inCareerMode}
              onClick={() => void persistAndResolve(cfg, true)}
              title={inCareerMode ? "Inyectar ahora en EA FC 25" : "Abre tu Modo Carrera en EA FC 25 para aplicar en vivo"}
            >
              Aplicar ahora en EA FC 25
            </button>
          </div>
        </div>

        {/* Presets */}
        <div className="pill-select" style={{ alignSelf: "flex-start", flexWrap: "wrap" }}>
          {(
            [
              { id: "touchline_fm", label: "Simulación FM Realista" },
              { id: "tactical_duel", label: "Duelo Táctico Intenso" },
              { id: "champions_night", label: "Noche Europea" },
              { id: "custom", label: "Personalizado" },
              { id: "vanilla", label: "EA Original (Vanilla)" },
            ] as Array<{ id: GameplayPresetId; label: string }>
          ).map((p) => (
            <button
              key={p.id}
              type="button"
              className={cfg.preset === p.id ? "active" : ""}
              onClick={() => handleSelectPreset(p.id)}
            >
              {p.label}
            </button>
          ))}
        </div>

        {statusMsg && (
          <small className="muted" style={{ fontSize: "0.79rem" }}>
            {statusMsg}
          </small>
        )}
      </div>

      {/* Tarjeta de IA Contextual del Próximo Rival */}
      {resolved && (
        <div className="card" style={{ display: "flex", flexDirection: "column", gap: 8 }}>
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: 8 }}>
            <div>
              <h3 style={{ margin: 0, fontSize: "0.94rem" }}>
                Perfil Táctico de IA para tu Próximo Partido
              </h3>
              <small className="muted">
                {nextMatchContext
                  ? `${nextMatchContext.comp_name} · ${nextMatchContext.is_home ? "En casa" : "Fuera"} vs ${nextMatchContext.opponent_name} (${nextMatchContext.opponent_ovr} OVR)`
                  : "Sincroniza tu calendario para detectar automáticamente el próximo rival"}
              </small>
            </div>
            <span className="badge">{resolved.tactical_archetype}</span>
          </div>
          {resolved.summary_notes.length > 0 && (
            <ul style={{ margin: 0, paddingLeft: 18, fontSize: "0.81rem", display: "flex", flexDirection: "column", gap: 3 }}>
              {resolved.summary_notes.map((n, idx) => (
                <li key={idx} className="muted">
                  {n}
                </li>
              ))}
            </ul>
          )}
        </div>
      )}

      {/* Laboratorio de Gameplay (9 Sliders) */}
      <div className="card" style={{ display: "flex", flexDirection: "column", gap: 12 }}>
        <h3 style={{ margin: 0, fontSize: "0.95rem" }}>
          Laboratorio de Gameplay y Comportamiento CPU (1.00x = EA Original)
        </h3>
        <div
          style={{
            display: "grid",
            gridTemplateColumns: "repeat(auto-fill, minmax(265px, 1fr))",
            gap: 10,
          }}
        >
          {SLIDER_META.map((item) => {
            const baseVal = cfg.sliders[item.key];
            const effVal = resolved?.effective_sliders?.[item.key] ?? baseVal;
            return (
              <div
                key={item.key}
                style={{
                  padding: "10px 12px",
                  borderRadius: 10,
                  background: "rgba(255,255,255,0.025)",
                  border: "1px solid rgba(255,255,255,0.07)",
                  display: "flex",
                  flexDirection: "column",
                  gap: 6,
                }}
              >
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                  <strong style={{ fontSize: "0.82rem" }}>{item.label}</strong>
                  <span style={{ fontSize: "0.78rem", fontWeight: 700, color: "var(--accent)" }}>
                    {baseVal.toFixed(2)}x
                    {Math.abs(effVal - baseVal) >= 0.01 ? ` (→ ${effVal.toFixed(2)}x)` : ""}
                  </span>
                </div>
                <input
                  type="range"
                  min={0.65}
                  max={1.35}
                  step={0.01}
                  value={baseVal}
                  onChange={(e) => handleSliderChange(item.key, Number(e.target.value))}
                />
                <small className="muted" style={{ fontSize: "0.72rem" }}>
                  {item.hint}
                </small>
              </div>
            );
          })}
        </div>
      </div>

      {/* Mod de Simulación de Partidos y Reglas de Modo Carrera (dlc_FootballCompEng) */}
      <div className="card" style={{ display: "flex", flexDirection: "column", gap: 12 }}>
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: 10 }}>
          <div>
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <h3 style={{ margin: 0, fontSize: "0.95rem" }}>
                Mod de Simulación y Reglas de Modo Carrera (<code>dlc_FootballCompEng</code>)
              </h3>
              <span className="badge-soft">
                {rulesStatus?.installed
                  ? `Instalado (${rulesStatus.installed_files.length} archivos .ini)`
                  : "No instalado (EA Original)"}
              </span>
            </div>
            <small className="muted">
              Modifica <code>simsettings.ini</code>, <code>matchimportance.ini</code>, <code>transfers.ini</code>,{" "}
              <code>playergrowth.ini</code> y <code>playerretirement.ini</code> en{" "}
              <code>mods\legacy\dlc\</code> con restauración limpia en 1 clic.
            </small>
          </div>
          <div style={{ display: "flex", gap: 8 }}>
            <button
              type="button"
              disabled
              title="Desactivado por seguridad: evita crashes en FC25.exe hasta usar los .ini vanilla reales de EA"
            >
              Desactivado (en revisión)
            </button>
            {rulesStatus?.installed && (
              <button type="button" className="btn-secondary" onClick={handleUninstallRules}>
                Restaurar EA Original
              </button>
            )}
          </div>
        </div>

        <div
          style={{
            padding: "8px 12px",
            borderRadius: 8,
            background: "rgba(245,158,11,0.10)",
            border: "1px solid rgba(245,158,11,0.35)",
            fontSize: "0.79rem",
            color: "#fbbf24",
          }}
        >
          Instalación de archivos <code>.ini</code> en <code>dlc_FootballCompEng</code> desactivada temporalmente
          por seguridad: reemplazar los originales de EA por plantillas incompletas provoca cierre de{" "}
          <code>FC25.exe</code> al entrar en Modo Carrera. El <strong>GameplayAttribulator en caliente</strong> de arriba
          sigue funcionando con normalidad.
        </div>

        <div
          style={{
            display: "grid",
            gridTemplateColumns: "repeat(auto-fill, minmax(245px, 1fr))",
            gap: 10,
          }}
        >
          {[
            {
              key: "sim_goal_rate" as const,
              label: "Tasa de goles en simulación",
              min: 0.75,
              max: 1.3,
              hint: "0.96x evita marcadores tenis irreales",
            },
            {
              key: "sim_home_advantage" as const,
              label: "Ventaja de jugar en casa",
              min: 0.85,
              max: 1.35,
              hint: "> 1.00x refuerza los estadios difíciles",
            },
            {
              key: "cup_upset_factor" as const,
              label: "Sorpresas en Copa (Giant Killing)",
              min: 0.8,
              max: 1.45,
              hint: "Probabilidad de campanadas a partido único",
            },
            {
              key: "youth_growth_rate" as const,
              label: "Ritmo de crecimiento juvenil",
              min: 0.65,
              max: 1.25,
              hint: "0.85x exige jugar minutos reales para subir OVR",
            },
            {
              key: "veteran_decline_brake" as const,
              label: "Velocidad de declive (+31 años)",
              min: 0.55,
              max: 1.2,
              hint: "0.72x alarga la vida útil de veteranos en forma",
            },
          ].map((r) => (
            <div
              key={r.key}
              style={{
                padding: "10px 12px",
                borderRadius: 10,
                background: "rgba(255,255,255,0.025)",
                border: "1px solid rgba(255,255,255,0.07)",
                display: "flex",
                flexDirection: "column",
                gap: 6,
              }}
            >
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                <strong style={{ fontSize: "0.82rem" }}>{r.label}</strong>
                <span style={{ fontSize: "0.78rem", fontWeight: 700, color: "var(--accent)" }}>
                  {cfg.career_rules[r.key].toFixed(2)}x
                </span>
              </div>
              <input
                type="range"
                min={r.min}
                max={r.max}
                step={0.01}
                value={cfg.career_rules[r.key]}
                onChange={(e) =>
                  setCfg({
                    ...cfg,
                    career_rules: {
                      ...cfg.career_rules,
                      [r.key]: Number(Number(e.target.value).toFixed(2)),
                    },
                  })
                }
              />
              <small className="muted" style={{ fontSize: "0.72rem" }}>
                {r.hint}
              </small>
            </div>
          ))}

          <div
            style={{
              padding: "10px 12px",
              borderRadius: 10,
              background: "rgba(255,255,255,0.025)",
              border: "1px solid rgba(255,255,255,0.07)",
              display: "flex",
              flexDirection: "column",
              justifyContent: "center",
              gap: 6,
            }}
          >
            <label style={{ display: "flex", alignItems: "center", gap: 8, cursor: "pointer" }}>
              <input
                type="checkbox"
                checked={cfg.career_rules.ai_smart_transfers}
                onChange={(e) =>
                  setCfg({
                    ...cfg,
                    career_rules: {
                      ...cfg.career_rules,
                      ai_smart_transfers: e.target.checked,
                    },
                  })
                }
              />
              <strong style={{ fontSize: "0.82rem" }}>IA inteligente en fichajes</strong>
            </label>
            <small className="muted" style={{ fontSize: "0.72rem" }}>
              Prioriza reforzar el puesto más débil del once y ceder jóvenes suplentes.
            </small>
          </div>
        </div>

        {rulesMsg && (
          <small className="muted" style={{ fontSize: "0.79rem" }}>
            {rulesMsg}
          </small>
        )}
      </div>
    </div>
  );
}
