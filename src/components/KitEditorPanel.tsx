import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { LiveTeamKit } from "../types/career";

interface PlayerLuaKitOverride {
  target_team_id: number;
  target_kit_type: number;
  source_team_id: number;
  source_kit_type: number;
}

interface PlayerLuaKitState {
  path: string;
  exists: boolean;
  overrides: PlayerLuaKitOverride[];
}

interface KitEditorPanelProps {
  teamId: number | null;
  teamName: string;
  teamKits: LiveTeamKit[];
  inCareerMode: boolean;
  onApplyKit: (
    teamId: number,
    teamKitTypeId: number,
    fields: Record<string, number>,
    applyCompetitionKits: boolean
  ) => void;
}

interface CreateKitPanelProps {
  teamId: number | null;
  teamName: string;
  allTeams?: { ea_team_id: number | null; name: string }[];
  onLaunchModManager?: () => void;
}

const KIT_LABELS: Record<number, string> = {
  0: "Local",
  1: "Visitante",
  2: "Portero",
  3: "Tercera",
  4: "Cuarta",
  5: "Quinta",
  6: "Sexta",
};

function clampByte(n: number): number {
  if (!Number.isFinite(n)) return 0;
  return Math.max(0, Math.min(255, Math.round(n)));
}

function rgbToHex(r: number, g: number, b: number): string {
  const toH = (v: number) => clampByte(v).toString(16).padStart(2, "0");
  return `#${toH(r)}${toH(g)}${toH(b)}`;
}

function hexToRgb(hex: string): [number, number, number] {
  const clean = hex.replace("#", "").trim();
  if (clean.length !== 6) return [0, 0, 0];
  const r = parseInt(clean.slice(0, 2), 16);
  const g = parseInt(clean.slice(2, 4), 16);
  const b = parseInt(clean.slice(4, 6), 16);
  return [clampByte(r), clampByte(g), clampByte(b)];
}

function HexTextInput({
  value,
  onCommit,
  width = 74,
}: {
  value: string;
  onCommit: (hex: string) => void;
  width?: number;
}) {
  const [text, setText] = useState(value);
  useEffect(() => {
    setText(value);
  }, [value]);

  const applyIfValid = (raw: string) => {
    const clean = raw.replace("#", "").trim();
    if (/^[0-9a-fA-F]{6}$/.test(clean)) {
      onCommit(`#${clean.toLowerCase()}`);
    }
  };

  return (
    <input
      type="text"
      value={text}
      maxLength={7}
      spellCheck={false}
      onChange={(e) => {
        const next = e.target.value;
        setText(next);
        applyIfValid(next);
      }}
      onBlur={() => {
        const clean = text.replace("#", "").trim();
        if (/^[0-9a-fA-F]{6}$/.test(clean)) {
          const norm = `#${clean.toLowerCase()}`;
          setText(norm);
          onCommit(norm);
        } else {
          setText(value);
        }
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          e.currentTarget.blur();
        }
      }}
      style={{
        width,
        padding: "3px 6px",
        fontSize: "0.74rem",
        fontFamily: "monospace",
        textTransform: "lowercase",
      }}
      title="Escribe un código hex (#rrggbb)"
    />
  );
}

export function KitEditorPanel({
  teamId,
  teamName,
  teamKits,
  inCareerMode,
  onApplyKit,
}: KitEditorPanelProps) {
  const availableTypes = useMemo(() => {
    const ids = teamKits.map((k) => k.teamkittypeid).sort((a, b) => a - b);
    return ids.length > 0 ? ids : [0, 1, 2];
  }, [teamKits]);

  const [selectedType, setSelectedType] = useState<number>(0);
  const [draft, setDraft] = useState<Record<string, number>>({});
  const [applyCompKits, setApplyCompKits] = useState(true);
  const [previewNumber, setPreviewNumber] = useState("10");
  const [previewName, setPreviewName] = useState("TOUCHLINE");

  const activeKit = useMemo(
    () => teamKits.find((k) => k.teamkittypeid === selectedType) ?? null,
    [teamKits, selectedType]
  );

  useEffect(() => {
    if (!availableTypes.includes(selectedType)) {
      setSelectedType(availableTypes[0] ?? 0);
    }
  }, [availableTypes, selectedType]);

  useEffect(() => {
    setDraft(activeKit ? { ...activeKit.fields } : {});
  }, [activeKit]);

  const getNum = (key: string, fallback = 0) =>
    typeof draft[key] === "number" ? draft[key] : fallback;

  const setNum = (key: string, val: number) => {
    setDraft((prev) => ({ ...prev, [key]: Math.round(val) }));
  };

  const getColor = (prefix: string, fallback: [number, number, number] = [255, 255, 255]) =>
    rgbToHex(
      getNum(`${prefix}r`, fallback[0]),
      getNum(`${prefix}g`, fallback[1]),
      getNum(`${prefix}b`, fallback[2])
    );

  const setColor = (prefix: string, hex: string) => {
    const [r, g, b] = hexToRgb(hex);
    setDraft((prev) => ({
      ...prev,
      [`${prefix}r`]: r,
      [`${prefix}g`]: g,
      [`${prefix}b`]: b,
    }));
  };

  const changedFields = useMemo(() => {
    if (!activeKit) return {};
    const out: Record<string, number> = {};
    for (const [k, v] of Object.entries(draft)) {
      if (activeKit.fields[k] !== v) {
        out[k] = v;
      }
    }
    return out;
  }, [activeKit, draft]);

  const changedCount = Object.keys(changedFields).length;

  const primHex = getColor("teamcolorprim", [200, 30, 45]);
  const secHex = getColor("teamcolorsec", [245, 245, 245]);
  const terHex = getColor("teamcolorter", [20, 40, 110]);
  const nameHex = getColor("jerseynamecolor", [255, 255, 255]);
  const nameOutHex = getColor("jerseynameoutlinecolor", [15, 23, 42]);
  const numPrimHex = getColor("jerseynumbercolorprim", [255, 255, 255]);
  const shortsNumHex = getColor("shortsnumbercolorprim", [255, 255, 255]);

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 14, width: "100%" }}>
      <div className="card" style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: 12 }}>
        <div>
          <h2 style={{ margin: 0, fontSize: "1.05rem" }}>Editor de Equipaciones — {teamName}</h2>
          <p className="muted" style={{ margin: "4px 0 0", fontSize: "0.84rem" }}>
            Lee y modifica directamente <code>teamkits</code> y <code>competitionkits</code> en EA FC 25 (sin RDBM 25).
          </p>
        </div>
        <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
          {availableTypes.map((kt) => {
            const exists = teamKits.some((k) => k.teamkittypeid === kt);
            const isSel = kt === selectedType;
            return (
              <button
                key={kt}
                type="button"
                className={isSel ? "" : "btn-secondary"}
                onClick={() => setSelectedType(kt)}
                title={exists ? `Equipación ${KIT_LABELS[kt] ?? `#${kt}`}` : "Aún sin leer del bridge"}
              >
                {KIT_LABELS[kt] ?? `Kit #${kt}`}
              </button>
            );
          })}
        </div>
      </div>

      {!activeKit ? (
        <div className="card">
          <p className="muted" style={{ margin: 0 }}>
            Aún no se han recibido datos de <code>teamkits</code> desde el puente Lua. Despliega el bridge actualizado y pulsa{" "}
            <strong>Sincronizar FC 25</strong> en el Modo Carrera.
          </p>
        </div>
      ) : (
        <div
          style={{
            display: "grid",
            gridTemplateColumns: "minmax(250px, 310px) 1fr",
            gap: 14,
            alignItems: "start",
            width: "100%",
            maxWidth: 1060,
          }}
        >
          {/* Vista previa 2D */}
          <div className="card" style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: 12 }}>
            <div style={{ width: "100%", display: "flex", justifyContent: "space-between", alignItems: "center" }}>
              <strong style={{ fontSize: "0.9rem" }}>
                {KIT_LABELS[selectedType] ?? `Kit #${selectedType}`} (ID {selectedType})
              </strong>
              {activeKit.has_comp_override && (
                <span
                  style={{
                    fontSize: "0.72rem",
                    padding: "2px 8px",
                    borderRadius: 999,
                    background: "rgba(34, 197, 94, 0.16)",
                    color: "#4ade80",
                    border: "1px solid rgba(34, 197, 94, 0.3)",
                  }}
                  title="Este club también tiene filas en competitionkits para este tipo de equipación"
                >
                  competitionkits
                </span>
              )}
            </div>

            <svg viewBox="0 0 220 260" width="210" height="248" aria-label="Vista previa de equipación">
              <path
                d="M66 28 L34 46 L18 86 L48 100 L58 76 L58 164 L162 164 L162 76 L172 100 L202 86 L186 46 L154 28 L130 22 Q110 38 90 22 Z"
                fill={primHex}
                stroke="rgba(255,255,255,0.22)"
                strokeWidth="2"
              />
              <rect x="92" y="34" width="12" height="128" fill={secHex} opacity="0.45" />
              <rect x="116" y="34" width="12" height="128" fill={secHex} opacity="0.45" />
              <path
                d="M90 22 Q110 42 130 22 Q110 30 90 22 Z"
                fill={terHex}
                stroke={secHex}
                strokeWidth="1.5"
              />
              <line x1="18" y1="86" x2="48" y2="100" stroke={terHex} strokeWidth="6" />
              <line x1="202" y1="86" x2="172" y2="100" stroke={terHex} strokeWidth="6" />
              <text
                x="110"
                y="68"
                textAnchor="middle"
                fontSize="14"
                fontWeight="800"
                letterSpacing="1.2"
                fill={nameHex}
                stroke={nameOutHex}
                strokeWidth="1.2"
                paintOrder="stroke"
              >
                {previewName.toUpperCase().slice(0, 12)}
              </text>
              <text
                x="110"
                y="136"
                textAnchor="middle"
                fontSize="58"
                fontWeight="900"
                fill={numPrimHex}
                stroke={terHex}
                strokeWidth="2"
                paintOrder="stroke"
              >
                {previewNumber.slice(0, 2)}
              </text>
              <path
                d="M64 176 L156 176 L166 244 L118 244 L110 210 L102 244 L54 244 Z"
                fill={terHex}
                stroke="rgba(255,255,255,0.2)"
                strokeWidth="2"
              />
              <text
                x="136"
                y="228"
                textAnchor="middle"
                fontSize="18"
                fontWeight="800"
                fill={shortsNumHex}
              >
                {previewNumber.slice(0, 2)}
              </text>
            </svg>

            <div style={{ display: "grid", gridTemplateColumns: "1fr 64px", gap: 8, width: "100%" }}>
              <input
                type="text"
                value={previewName}
                onChange={(e) => setPreviewName(e.target.value)}
                placeholder="Nombre vista previa"
                style={{ fontSize: "0.82rem" }}
              />
              <input
                type="text"
                value={previewNumber}
                onChange={(e) => setPreviewNumber(e.target.value)}
                placeholder="#"
                style={{ fontSize: "0.82rem", textAlign: "center" }}
              />
            </div>

            <label
              style={{
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
                gap: 8,
                width: "100%",
                fontSize: "0.82rem",
                cursor: "pointer",
              }}
            >
              <input
                type="checkbox"
                checked={applyCompKits}
                onChange={(e) => setApplyCompKits(e.target.checked)}
                style={{ width: "auto", margin: 0, accentColor: "#22c55e" }}
              />
              <span>
                Aplicar también en <code>competitionkits</code>
              </span>
            </label>

            <div style={{ display: "flex", gap: 8, width: "100%" }}>
              <button
                type="button"
                style={{ flex: 1 }}
                disabled={!inCareerMode || !teamId || changedCount === 0}
                onClick={() => {
                  if (teamId) onApplyKit(teamId, selectedType, changedFields, applyCompKits);
                }}
              >
                Aplicar en EA FC 25 {changedCount > 0 ? `(${changedCount})` : ""}
              </button>
              <button
                type="button"
                className="btn-secondary"
                disabled={changedCount === 0}
                onClick={() => setDraft({ ...activeKit.fields })}
              >
                Deshacer
              </button>
            </div>
          </div>

          {/* Controles de metadatos */}
          <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
            <div className="card">
              <h3 style={{ margin: "0 0 10px", fontSize: "0.92rem" }}>Colores del equipo</h3>
              <div
                style={{
                  display: "grid",
                  gridTemplateColumns: "repeat(auto-fit, minmax(220px, 1fr))",
                  gap: 10,
                }}
              >
                {[
                  { label: "Primario", prefix: "teamcolorprim", pct: "teamcolorprimpercent", fb: [200, 30, 45] as [number, number, number] },
                  { label: "Secundario", prefix: "teamcolorsec", pct: "teamcolorsecpercent", fb: [245, 245, 245] as [number, number, number] },
                  { label: "Terciario", prefix: "teamcolorter", pct: "teamcolortertpercent", fb: [20, 40, 110] as [number, number, number] },
                ].map((c) => (
                  <div
                    key={c.prefix}
                    style={{
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "space-between",
                      gap: 10,
                      padding: "8px 12px",
                      borderRadius: 10,
                      background: "rgba(255,255,255,0.03)",
                      border: "1px solid rgba(255,255,255,0.07)",
                    }}
                  >
                    <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                      <input
                        type="color"
                        value={getColor(c.prefix, c.fb)}
                        onChange={(e) => setColor(c.prefix, e.target.value)}
                        style={{
                          width: 34,
                          height: 28,
                          padding: 0,
                          border: "1px solid rgba(255,255,255,0.18)",
                          borderRadius: 6,
                          background: "transparent",
                          cursor: "pointer",
                        }}
                      />
                      <div style={{ display: "flex", flexDirection: "column", gap: 3, lineHeight: 1.15 }}>
                        <span style={{ fontSize: "0.8rem", fontWeight: 600 }}>{c.label}</span>
                        <HexTextInput
                          value={getColor(c.prefix, c.fb)}
                          onCommit={(hex) => setColor(c.prefix, hex)}
                        />
                      </div>
                    </div>
                    <div style={{ display: "flex", alignItems: "center", gap: 4 }}>
                      <input
                        type="number"
                        min={0}
                        max={100}
                        value={getNum(c.pct, 0)}
                        onChange={(e) => setNum(c.pct, Number(e.target.value))}
                        style={{ width: 54, padding: "4px 6px", textAlign: "center", fontSize: "0.82rem" }}
                        title="Porcentaje"
                      />
                      <span className="muted" style={{ fontSize: "0.78rem" }}>%</span>
                    </div>
                  </div>
                ))}
              </div>
            </div>

            <div className="card">
              <h3 style={{ margin: "0 0 10px", fontSize: "0.92rem" }}>Dorsal y nombre (camiseta y pantalón)</h3>
              <div
                style={{
                  display: "grid",
                  gridTemplateColumns: "repeat(auto-fill, minmax(175px, 1fr))",
                  gap: 8,
                }}
              >
                {[
                  { label: "Nombre", prefix: "jerseynamecolor" },
                  { label: "Borde nombre", prefix: "jerseynameoutlinecolor" },
                  { label: "Dorsal cam. 1", prefix: "jerseynumbercolorprim" },
                  { label: "Dorsal cam. 2", prefix: "jerseynumbercolorsec" },
                  { label: "Dorsal cam. 3", prefix: "jerseynumbercolorter" },
                  { label: "Dorsal pant. 1", prefix: "shortsnumbercolorprim" },
                  { label: "Dorsal pant. 2", prefix: "shortsnumbercolorsec" },
                  { label: "Dorsal pant. 3", prefix: "shortsnumbercolorter" },
                ].map((c) => (
                  <label
                    key={c.prefix}
                    style={{
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "space-between",
                      gap: 8,
                      padding: "6px 10px",
                      borderRadius: 8,
                      background: "rgba(255,255,255,0.03)",
                      border: "1px solid rgba(255,255,255,0.06)",
                      fontSize: "0.8rem",
                      cursor: "pointer",
                    }}
                  >
                    <span className="muted">{c.label}</span>
                    <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                      <HexTextInput
                        value={getColor(c.prefix)}
                        onCommit={(hex) => setColor(c.prefix, hex)}
                        width={68}
                      />
                      <input
                        type="color"
                        value={getColor(c.prefix)}
                        onChange={(e) => setColor(c.prefix, e.target.value)}
                        style={{
                          width: 28,
                          height: 22,
                          padding: 0,
                          border: "1px solid rgba(255,255,255,0.18)",
                          borderRadius: 4,
                          background: "transparent",
                          cursor: "pointer",
                        }}
                      />
                    </div>
                  </label>
                ))}
              </div>
            </div>

            <div className="card">
              <h3 style={{ margin: "0 0 10px", fontSize: "0.92rem" }}>Cuello, pantalón y fuentes (IDs numéricos EA)</h3>
              <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(150px, 1fr))", gap: 10 }}>
                {[
                  { label: "Geometría cuello", key: "jerseycollargeometrytype" },
                  { label: "Estilo cuello", key: "jerseycollarstyletype" },
                  { label: "Estilo pantalón", key: "shortstyle" },
                  { label: "Fuente dorsal", key: "numberfonttype" },
                  { label: "Fuente nombre", key: "jerseynamefonttype" },
                ].map((f) => (
                  <label key={f.key} style={{ display: "flex", flexDirection: "column", gap: 4, fontSize: "0.8rem" }}>
                    <span className="muted">{f.label}</span>
                    <input
                      type="number"
                      value={getNum(f.key, 0)}
                      onChange={(e) => setNum(f.key, Number(e.target.value))}
                    />
                  </label>
                ))}
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

export function CreateKitPanel({
  teamId,
  teamName,
  allTeams = [],
  onLaunchModManager,
}: CreateKitPanelProps) {
  const [luaState, setLuaState] = useState<PlayerLuaKitState | null>(null);
  const [luaMsg, setLuaMsg] = useState<string | null>(null);
  const [newTargetTeam, setNewTargetTeam] = useState<string>(teamId ? String(teamId) : "");
  const [newTargetKt, setNewTargetKt] = useState<number>(4);
  const [newSourceTeam, setNewSourceTeam] = useState<string>("");
  const [newSourceKt, setNewSourceKt] = useState<number>(0);

  const teamNameById = useMemo(() => {
    const map = new Map<number, string>();
    for (const t of allTeams) {
      if (typeof t.ea_team_id === "number" && t.ea_team_id > 0) {
        map.set(t.ea_team_id, t.name);
      }
    }
    if (teamId && teamName) map.set(teamId, teamName);
    return map;
  }, [allTeams, teamId, teamName]);

  const formatClubLabel = (id: number) => {
    const name = teamNameById.get(id);
    return name ? `${name} (${id})` : `Club #${id}`;
  };

  useEffect(() => {
    if (teamId) setNewTargetTeam(String(teamId));
  }, [teamId]);

  useEffect(() => {
    invoke<PlayerLuaKitState>("list_player_lua_kit_overrides")
      .then((st) => setLuaState(st))
      .catch(() => {});
  }, []);

  const handleSaveLuaRule = () => {
    const tTeam = Number(newTargetTeam);
    const sTeam = Number(newSourceTeam);
    if (!Number.isFinite(tTeam) || tTeam <= 0 || !Number.isFinite(sTeam) || sTeam <= 0) {
      setLuaMsg("Introduce IDs de club válidos.");
      return;
    }
    setLuaMsg(null);
    invoke<PlayerLuaKitState>("save_player_lua_kit_override", {
      rule: {
        target_team_id: Math.round(tTeam),
        target_kit_type: newTargetKt,
        source_team_id: Math.round(sTeam),
        source_kit_type: newSourceKt,
      },
    })
      .then((st) => {
        setLuaState(st);
        setLuaMsg("Regla guardada en player.lua (se aplica al reiniciar/recargar EA FC 25).");
        setNewSourceTeam("");
      })
      .catch((err) => setLuaMsg(String(err)));
  };

  const handleDeleteLuaRule = (tTeam: number, tKt: number) => {
    setLuaMsg(null);
    invoke<PlayerLuaKitState>("delete_player_lua_kit_override", {
      targetTeamId: tTeam,
      targetKitType: tKt,
    })
      .then((st) => {
        setLuaState(st);
        setLuaMsg(`Regla ${formatClubLabel(tTeam)} · ${KIT_LABELS[tKt] ?? tKt} eliminada.`);
      })
      .catch((err) => setLuaMsg(String(err)));
  };

  const openKitCreator = () => {
    invoke("open_external_url", { url: "https://fifakitcreator.com/" }).catch(() => {});
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 14, width: "100%" }}>
      {/* Acceso directo a FIFA Kit Creator */}
      <div
        className="card"
        style={{
          display: "flex",
          justifyContent: "space-between",
          alignItems: "center",
          flexWrap: "wrap",
          gap: 12,
        }}
      >
        <div>
          <h2 style={{ margin: 0, fontSize: "1.05rem" }}>Crear nueva equipación</h2>
          <p className="muted" style={{ margin: "4px 0 0", fontSize: "0.84rem" }}>
            Diseña las texturas en 3D con <strong>FIFA Kit Creator</strong> y vincula aquí los huecos extra (3.ª, 4.ª, 5.ª…) en <code>player.lua</code>.
          </p>
        </div>
        <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
          <button type="button" onClick={openKitCreator}>
            Abrir FIFA Kit Creator
          </button>
          {onLaunchModManager && (
            <button type="button" className="btn-secondary" onClick={onLaunchModManager}>
              Lanzar Mod Manager
            </button>
          )}
        </div>
      </div>

      {/* Gestor global de player.lua */}
      <div className="card" style={{ display: "flex", flexDirection: "column", gap: 12, maxWidth: 1060, width: "100%" }}>
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: 8 }}>
          <div>
            <h3 style={{ margin: 0, fontSize: "0.95rem" }}>
              Equipaciones extra globales (<code>player.lua</code>)
            </h3>
            <p className="muted" style={{ margin: "2px 0 0", fontSize: "0.78rem" }}>
              {luaState?.exists
                ? `Override activo en ${luaState.path}`
                : "Exporta player.lua a C:\\FC 25 Live Editor\\mods\\legacy\\data\\fifarna\\lua\\assets\\player.lua"}
            </p>
          </div>
          {luaState?.exists && (
            <span className="muted" style={{ fontSize: "0.78rem" }}>
              {luaState.overrides.length} {luaState.overrides.length === 1 ? "regla" : "reglas"}
            </span>
          )}
        </div>

        {luaState?.overrides && luaState.overrides.length > 0 && (
          <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
            {luaState.overrides.map((r) => {
              const isMine = teamId != null && r.target_team_id === teamId;
              return (
                <div
                  key={`${r.target_team_id}-${r.target_kit_type}`}
                  style={{
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    gap: 10,
                    padding: "8px 12px",
                    borderRadius: 8,
                    background: isMine ? "rgba(34, 197, 94, 0.09)" : "rgba(255,255,255,0.03)",
                    border: isMine
                      ? "1px solid rgba(34, 197, 94, 0.32)"
                      : "1px solid rgba(255,255,255,0.06)",
                    fontSize: "0.82rem",
                  }}
                >
                  <span>
                    <strong>{formatClubLabel(r.target_team_id)}</strong> ·{" "}
                    {KIT_LABELS[r.target_kit_type] ?? `Kit ${r.target_kit_type}`} ({r.target_kit_type}) →{" "}
                    <span className="muted">
                      {formatClubLabel(r.source_team_id)} · {KIT_LABELS[r.source_kit_type] ?? `Kit ${r.source_kit_type}`} ({r.source_kit_type})
                    </span>
                  </span>
                  <button
                    type="button"
                    className="btn-secondary"
                    style={{ padding: "3px 10px", fontSize: "0.75rem" }}
                    onClick={() => handleDeleteLuaRule(r.target_team_id, r.target_kit_type)}
                  >
                    Quitar
                  </button>
                </div>
              );
            })}
          </div>
        )}

        {luaState?.exists && (
          <div style={{ display: "flex", flexWrap: "wrap", alignItems: "end", gap: 8, paddingTop: 4 }}>
            <label style={{ display: "flex", flexDirection: "column", gap: 3, fontSize: "0.76rem" }}>
              <span className="muted">Club destino (ID)</span>
              <input
                type="number"
                value={newTargetTeam}
                onChange={(e) => setNewTargetTeam(e.target.value)}
                style={{ width: 96 }}
              />
            </label>
            <label style={{ display: "flex", flexDirection: "column", gap: 3, fontSize: "0.76rem" }}>
              <span className="muted">Slot destino</span>
              <select
                value={newTargetKt}
                onChange={(e) => setNewTargetKt(Number(e.target.value))}
                style={{ width: 112 }}
              >
                {[3, 4, 5, 6, 7].map((k) => (
                  <option key={k} value={k}>
                    {k} ({KIT_LABELS[k] ?? `Kit ${k}`})
                  </option>
                ))}
              </select>
            </label>
            <label style={{ display: "flex", flexDirection: "column", gap: 3, fontSize: "0.76rem" }}>
              <span className="muted">Club origen (ID)</span>
              <input
                type="number"
                placeholder="1473"
                value={newSourceTeam}
                onChange={(e) => setNewSourceTeam(e.target.value)}
                style={{ width: 96 }}
              />
            </label>
            <label style={{ display: "flex", flexDirection: "column", gap: 3, fontSize: "0.76rem" }}>
              <span className="muted">Kit origen</span>
              <select
                value={newSourceKt}
                onChange={(e) => setNewSourceKt(Number(e.target.value))}
                style={{ width: 112 }}
              >
                {[0, 1, 2, 3].map((k) => (
                  <option key={k} value={k}>
                    {k} ({KIT_LABELS[k] ?? `Kit ${k}`})
                  </option>
                ))}
              </select>
            </label>
            <button type="button" onClick={handleSaveLuaRule}>
              Guardar en player.lua
            </button>
          </div>
        )}

        {luaMsg && (
          <p className="muted" style={{ margin: 0, fontSize: "0.78rem" }}>
            {luaMsg}
          </p>
        )}
      </div>
    </div>
  );
}
