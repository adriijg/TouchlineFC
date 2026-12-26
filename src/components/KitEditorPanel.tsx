import { useEffect, useMemo, useState } from "react";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import type { LiveTeamKit } from "../types/career";

interface ClubKitSlotState {
  team_id: number;
  kit_type: number;
  source_zip_name: string;
  jersey_color: string | null;
  shorts_color: string | null;
  socks_color: string | null;
  crest_color: string | null;
  crest_shorts_color: string | null;
  brand_jersey_color: string | null;
  brand_shorts_color: string | null;
  blank_png: string | null;
  minikit_png: string | null;
  minikit_legacy_dds: string | null;
  teamkit_fields: Record<string, number>;
}

interface FifamodTextureSlot {
  res_name: string;
  short_label: string;
  res_index: number;
  chunk_index: number;
  width: number;
  height: number;
  mip_count: number;
  logical_size: number;
  bpp_hint: string;
  chunk_guid: string;
}

interface FifamodInspection {
  path: string;
  version: number;
  game: string;
  title: string;
  author: string;
  total_entries: number;
  texture_slots: FifamodTextureSlot[];
}

interface FifamodBuildResult {
  output_path: string;
  size_bytes: number;
  replaced_count: number;
  icon_replaced: boolean;
  mod_manager_activated: boolean;
  warnings: string[];
}

interface SavedMinikitItem {
  team_id: number;
  kit_type: number;
  png_path: string;
  legacy_dds_exists: boolean;
}

interface MinikitExportResult {
  legacy_dds_path: string;
  library_png_path: string;
  width: number;
  height: number;
  dds_bytes: number;
}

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

  // Estado del importador de texturas (.fifamod nativo) y minikits legacy (.dds)
  const [baseModInfo, setBaseModInfo] = useState<FifamodInspection | null>(null);
  const [pendingPngs, setPendingPngs] = useState<Record<string, string>>({});
  const [outModName, setOutModName] = useState<string>("touchline_kits.fifamod");
  const [activateInMm, setActivateInMm] = useState<boolean>(true);
  const [modBuildBusy, setModBuildBusy] = useState<boolean>(false);
  const [modBuildMsg, setModBuildMsg] = useState<string>("");
  const [minikitSlot, setMinikitSlot] = useState<number>(0);
  const [savedMinikits, setSavedMinikits] = useState<SavedMinikitItem[]>([]);
  const [minikitMsg, setMinikitMsg] = useState<string>("");

  // Slots de ZIPs de FIFA Kit Creator (arrastrar y soltar por equipación)
  const [clubSlots, setClubSlots] = useState<ClubKitSlotState[]>([]);
  const [hoveredZipSlot, setHoveredZipSlot] = useState<number | null>(null);
  const [zipBusySlot, setZipBusySlot] = useState<number | null>(null);
  const [zipMsg, setZipMsg] = useState<string>("");
  const [slotsBuildBusy, setSlotsBuildBusy] = useState<boolean>(false);

  const refreshClubSlots = () => {
    if (!teamId) {
      setClubSlots([]);
      return;
    }
    invoke<ClubKitSlotState[]>("list_club_kit_slots", { teamId })
      .then(setClubSlots)
      .catch(() => {});
  };

  useEffect(() => {
    refreshClubSlots();
  }, [teamId]);

  const importZipIntoSlot = async (zipPath: string, slotType: number) => {
    if (!teamId) {
      setZipMsg("Sincroniza primero tu club en EA FC 25 para identificar su team_id.");
      return;
    }
    if (!zipPath.toLowerCase().endsWith(".zip")) {
      setZipMsg("Arrastra un archivo .zip descargado desde FIFA Kit Creator.");
      return;
    }
    setZipBusySlot(slotType);
    setZipMsg(`Importando ZIP en ${KIT_LABELS[slotType] ?? `Kit ${slotType}`}...`);
    try {
      const st = await invoke<ClubKitSlotState>("import_kit_zip_for_slot", {
        zipPath,
        teamId,
        kitType: slotType,
      });
      refreshClubSlots();
      refreshMinikits();
      const tkCount = Object.keys(st.teamkit_fields ?? {}).length;
      setZipMsg(
        `✓ ${KIT_LABELS[slotType] ?? `Kit ${slotType}`} importada (${st.source_zip_name})${st.minikit_legacy_dds ? " · Minikit Legacy DDS ✓" : ""}${tkCount > 0 ? ` · ${tkCount} metadatos TeamKits guardados` : ""}`
      );
    } catch (err) {
      setZipMsg(`Error importando ZIP: ${String(err)}`);
    } finally {
      setZipBusySlot(null);
    }
  };

  const handlePickZipForSlot = async (slotType: number) => {
    try {
      const picked = await openDialog({
        multiple: false,
        title: `Seleccionar ZIP de FIFA Kit Creator para ${KIT_LABELS[slotType] ?? `Kit ${slotType}`}`,
        filters: [{ name: "Archivo ZIP", extensions: ["zip"] }],
      });
      if (!picked || Array.isArray(picked)) return;
      await importZipIntoSlot(picked, slotType);
    } catch (err) {
      setZipMsg(`Error seleccionando ZIP: ${String(err)}`);
    }
  };

  const handleClearSlot = async (slotType: number) => {
    if (!teamId) return;
    await invoke("clear_club_kit_slot", { teamId, kitType: slotType }).catch(() => {});
    refreshClubSlots();
  };

  const handleBuildFromSlots = async () => {
    if (!teamId) return;
    setSlotsBuildBusy(true);
    setZipMsg("Compilando .fifamod con el icono de Touchline FC e instalando en Mod Manager...");
    try {
      const res = await invoke<FifamodBuildResult>("build_club_fifamod_from_slots", {
        teamId,
        baseModPath: baseModInfo?.path ?? null,
        outputFilename: outModName,
        activateInModManager: activateInMm,
      });
      const mb = (res.size_bytes / (1024 * 1024)).toFixed(2);
      setZipMsg(
        `✓ Mod listo en FIFA Mod Manager: ${res.output_path} (${mb} MB · ${res.replaced_count} texturas · icono Touchline ${res.icon_replaced ? "✓" : "original"}${res.mod_manager_activated ? " · activado automáticamente" : ""})`
      );
    } catch (err) {
      setZipMsg(`Error compilando mod desde ZIPs: ${String(err)}`);
    } finally {
      setSlotsBuildBusy(false);
    }
  };

  // Drag & Drop nativo de Tauri: detecta sobre qué tarjeta [data-kit-slot] cae el .zip
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    const findSlotAt = (pos?: { x: number; y: number }): number | null => {
      if (!pos) return null;
      const dpr = window.devicePixelRatio || 1;
      const tryPoints: Array<[number, number]> = [
        [pos.x / dpr, pos.y / dpr],
        [pos.x, pos.y],
      ];
      for (const [cx, cy] of tryPoints) {
        const el = document.elementFromPoint(cx, cy) as HTMLElement | null;
        const card = el?.closest?.("[data-kit-slot]") as HTMLElement | null;
        if (card) {
          const val = Number(card.getAttribute("data-kit-slot"));
          if (Number.isFinite(val)) return val;
        }
      }
      return null;
    };
    getCurrentWebview()
      .onDragDropEvent((event) => {
        const p = event.payload;
        if (p.type === "over" || p.type === "enter") {
          setHoveredZipSlot(findSlotAt(p.position));
        } else if (p.type === "leave") {
          setHoveredZipSlot(null);
        } else if (p.type === "drop") {
          const slotHit = findSlotAt(p.position);
          setHoveredZipSlot(null);
          const zipFile = (p.paths ?? []).find((fp) => fp.toLowerCase().endsWith(".zip"));
          if (zipFile && slotHit !== null) {
            void importZipIntoSlot(zipFile, slotHit);
          }
        }
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      if (unlisten) unlisten();
    };
  }, [teamId]);

  const refreshMinikits = () => {
    invoke<SavedMinikitItem[]>("list_saved_minikits", { teamId: teamId ?? null })
      .then(setSavedMinikits)
      .catch(() => {});
  };

  useEffect(() => {
    refreshMinikits();
  }, [teamId]);

  const handlePickBaseFifamod = async () => {
    setModBuildMsg("");
    try {
      const picked = await openDialog({
        multiple: false,
        title: "Seleccionar .fifamod base (solo lectura)",
        filters: [{ name: "EA FC 25 Mod", extensions: ["fifamod"] }],
      });
      if (!picked || Array.isArray(picked)) return;
      const info = await invoke<FifamodInspection>("inspect_fifamod_file", { path: picked });
      setBaseModInfo(info);
      setPendingPngs({});
      setModBuildMsg(
        `Mod cargado (${info.title} · ${info.texture_slots.length} texturas detectadas). El archivo base nunca se modifica.`
      );
    } catch (err) {
      setModBuildMsg(`Error al inspeccionar .fifamod: ${String(err)}`);
    }
  };

  const handlePickSlotPng = async (resName: string) => {
    try {
      const picked = await openDialog({
        multiple: false,
        title: `Seleccionar textura PNG para ${resName}`,
        filters: [{ name: "Imagen", extensions: ["png", "jpg", "jpeg", "webp"] }],
      });
      if (!picked || Array.isArray(picked)) return;
      setPendingPngs((prev) => ({ ...prev, [resName]: picked }));
    } catch (err) {
      setModBuildMsg(`Error seleccionando imagen: ${String(err)}`);
    }
  };

  const handleCompileFifamod = async () => {
    if (!baseModInfo) return;
    const replacements = Object.entries(pendingPngs).map(([res_name, png_path]) => ({
      res_name,
      png_path,
    }));
    setModBuildBusy(true);
    setModBuildMsg("Compilando texturas BC1/BC3 + icono Touchline FC...");
    try {
      const res = await invoke<FifamodBuildResult>("build_touchline_fifamod", {
        baseModPath: baseModInfo.path,
        outputFilename: outModName,
        replacements,
        activateInModManager: activateInMm,
      });
      const mb = (res.size_bytes / (1024 * 1024)).toFixed(2);
      setModBuildMsg(
        `✓ Generado ${res.output_path} (${mb} MB · ${res.replaced_count} texturas · icono Touchline ${res.icon_replaced ? "OK" : "original"}${res.mod_manager_activated ? " · activado en Mod Manager" : ""})`
      );
    } catch (err) {
      setModBuildMsg(`Error compilando .fifamod: ${String(err)}`);
    } finally {
      setModBuildBusy(false);
    }
  };

  const handleImportMinikit = async () => {
    if (!teamId) {
      setMinikitMsg("Sincroniza primero tu club en EA FC 25 para saber su team_id.");
      return;
    }
    setMinikitMsg("");
    try {
      const picked = await openDialog({
        multiple: false,
        title: `Seleccionar minikit PNG (con fondo transparente) para ${KIT_LABELS[minikitSlot] ?? `Kit ${minikitSlot}`}`,
        filters: [{ name: "Imagen PNG", extensions: ["png", "webp"] }],
      });
      if (!picked || Array.isArray(picked)) return;
      const res = await invoke<MinikitExportResult>("export_kit_minikit", {
        pngPath: picked,
        teamId,
        kitType: minikitSlot,
      });
      setMinikitMsg(
        `✓ Minikit exportado a Legacy (${res.width}×${res.height} DXT5): ${res.legacy_dds_path}`
      );
      refreshMinikits();
    } catch (err) {
      setMinikitMsg(`Error exportando minikit: ${String(err)}`);
    }
  };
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
          <h2 style={{ margin: 0, fontSize: "1.05rem" }}>Gestor de Equipaciones (.zip → .fifamod)</h2>
          <p className="muted" style={{ margin: "4px 0 0", fontSize: "0.84rem" }}>
            Descarga el <strong>.zip</strong> desde <strong>FIFA Kit Creator</strong>, arrástralo sobre la equipación que quieras (Local, Visitante, Portero, 3.ª o 4.ª) y Touchline extrae texturas, minikit Legacy y <code>teamkits</code> para generar tu mod listo en FIFA Mod Manager.
          </p>
        </div>
        <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
          <button type="button" onClick={openKitCreator}>
            Abrir FIFA Kit Creator
          </button>
          <button
            type="button"
            disabled={slotsBuildBusy || clubSlots.length === 0}
            onClick={handleBuildFromSlots}
            style={{ background: "var(--accent)", color: "#04130b", fontWeight: 700 }}
          >
            {slotsBuildBusy
              ? "Compilando .fifamod..."
              : `Compilar e instalar en Mod Manager (${clubSlots.length})`}
          </button>
          {onLaunchModManager && (
            <button type="button" className="btn-secondary" onClick={onLaunchModManager}>
              Lanzar Mod Manager
            </button>
          )}
        </div>
      </div>

      {/* Tarjetas Drag & Drop por slot de equipación */}
      <div className="card" style={{ display: "flex", flexDirection: "column", gap: 12 }}>
        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", flexWrap: "wrap", gap: 8 }}>
          <div>
            <h3 style={{ margin: 0, fontSize: "0.95rem" }}>
              Equipaciones de {teamName} — Arrastra tus .zip de FIFA Kit Creator
            </h3>
            <small className="muted">
              Al soltar un <code>.zip</code>, Touchline instala el minikit en Legacy (<code>.dds</code>) y guarda los metadatos en <code>kit_overrides.json</code> (persistentes al recargar carrera).
            </small>
          </div>
          <label style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: "0.8rem" }}>
            <span className="muted">Nombre del mod:</span>
            <input
              type="text"
              value={outModName}
              onChange={(e) => setOutModName(e.target.value)}
              style={{ width: 190, padding: "4px 8px", fontSize: "0.8rem" }}
            />
          </label>
        </div>

        <div
          style={{
            display: "grid",
            gridTemplateColumns: "repeat(auto-fill, minmax(220px, 1fr))",
            gap: 10,
          }}
        >
          {[
            { slot: 0, title: "1.ª Equipación (Local)" },
            { slot: 1, title: "2.ª Equipación (Visitante)" },
            { slot: 2, title: "Equipación Portero" },
            { slot: 3, title: "3.ª Equipación" },
            { slot: 4, title: "4.ª Equipación (Extra)" },
          ].map(({ slot, title }) => {
            const assigned = clubSlots.find((s) => s.kit_type === slot) ?? null;
            const isOver = hoveredZipSlot === slot;
            const isBusy = zipBusySlot === slot;
            const tkCount = assigned ? Object.keys(assigned.teamkit_fields ?? {}).length : 0;
            return (
              <div
                key={slot}
                data-kit-slot={slot}
                style={{
                  display: "flex",
                  flexDirection: "column",
                  justifyContent: "space-between",
                  gap: 10,
                  padding: 12,
                  borderRadius: 12,
                  background: isOver
                    ? "rgba(34, 197, 94, 0.16)"
                    : assigned
                      ? "rgba(34, 197, 94, 0.06)"
                      : "rgba(255,255,255,0.025)",
                  border: isOver
                    ? "2px dashed #4ade80"
                    : assigned
                      ? "1px solid rgba(34, 197, 94, 0.35)"
                      : "1px dashed rgba(255,255,255,0.16)",
                  transition: "border-color 0.15s, background 0.15s",
                  minHeight: 190,
                }}
              >
                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 6 }}>
                  <strong style={{ fontSize: "0.84rem" }}>{title}</strong>
                  <span className="badge-soft" style={{ fontSize: "0.68rem" }}>Slot {slot}</span>
                </div>

                {assigned ? (
                  <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: 6 }}>
                    {assigned.minikit_png ? (
                      <img
                        src={convertFileSrc(assigned.minikit_png)}
                        alt={title}
                        style={{ width: 84, height: 84, objectFit: "contain" }}
                      />
                    ) : (
                      <div
                        style={{
                          width: 72,
                          height: 72,
                          borderRadius: 10,
                          background: "rgba(255,255,255,0.05)",
                          display: "flex",
                          alignItems: "center",
                          justifyContent: "center",
                          fontSize: "0.72rem",
                        }}
                        className="muted"
                      >
                        ZIP cargado
                      </div>
                    )}
                    <small
                      className="muted"
                      style={{
                        fontSize: "0.72rem",
                        maxWidth: "100%",
                        overflow: "hidden",
                        textOverflow: "ellipsis",
                        whiteSpace: "nowrap",
                      }}
                      title={assigned.source_zip_name}
                    >
                      {assigned.source_zip_name}
                    </small>
                    <div style={{ display: "flex", flexWrap: "wrap", justifyContent: "center", gap: 4, fontSize: "0.68rem" }}>
                      {assigned.jersey_color && <span className="badge-soft">Camiseta ✓</span>}
                      {assigned.shorts_color && <span className="badge-soft">Pantalón ✓</span>}
                      {assigned.socks_color && <span className="badge-soft">Medias ✓</span>}
                      {assigned.minikit_legacy_dds && <span className="badge-soft">Minikit ✓</span>}
                      {tkCount > 0 && <span className="badge-soft">TeamKits ({tkCount})</span>}
                    </div>
                  </div>
                ) : (
                  <div
                    style={{
                      flex: 1,
                      display: "flex",
                      flexDirection: "column",
                      alignItems: "center",
                      justifyContent: "center",
                      textAlign: "center",
                      gap: 4,
                      padding: "10px 4px",
                    }}
                  >
                    <span style={{ fontSize: "1.25rem", opacity: 0.7 }}>📦</span>
                    <span className="muted" style={{ fontSize: "0.76rem" }}>
                      {isOver ? "Suelta aquí el .zip" : "Arrastra aquí un .zip"}
                    </span>
                  </div>
                )}

                <div style={{ display: "flex", gap: 6 }}>
                  <button
                    type="button"
                    className="btn-secondary"
                    disabled={isBusy}
                    style={{ flex: 1, padding: "5px 8px", fontSize: "0.75rem" }}
                    onClick={() => handlePickZipForSlot(slot)}
                  >
                    {isBusy ? "Extrayendo..." : assigned ? "Cambiar .zip" : "Elegir .zip"}
                  </button>
                  {assigned && (
                    <button
                      type="button"
                      className="btn-secondary"
                      style={{ padding: "5px 8px", fontSize: "0.75rem" }}
                      onClick={() => handleClearSlot(slot)}
                      title="Quitar slot"
                    >
                      ✕
                    </button>
                  )}
                </div>
              </div>
            );
          })}
        </div>

        {zipMsg && (
          <p className="muted" style={{ margin: 0, fontSize: "0.8rem" }}>
            {zipMsg}
          </p>
        )}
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

      {/* Importador nativo de texturas (.fifamod con icono Touchline FC) */}
      <div className="card" style={{ display: "flex", flexDirection: "column", gap: 12 }}>
        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", flexWrap: "wrap", gap: 10 }}>
          <div>
            <h3 style={{ margin: 0, fontSize: "0.95rem" }}>Compilador de texturas .fifamod (Touchline FC)</h3>
            <small className="muted">
              Carga un <code>.fifamod</code> base en solo lectura, sustituye las texturas PNG (camiseta, pantalón, medias) y genera un mod nuevo con el icono de Touchline FC listo para EA FC 25.
            </small>
          </div>
          <button type="button" onClick={handlePickBaseFifamod}>
            {baseModInfo ? "Cambiar .fifamod base" : "Cargar .fifamod base"}
          </button>
        </div>

        {baseModInfo && (
          <>
            <div style={{ display: "flex", flexWrap: "wrap", alignItems: "center", gap: 10, fontSize: "0.8rem" }}>
              <span className="badge-soft">{baseModInfo.game} · v{baseModInfo.version}</span>
              <span className="muted">
                Base: <strong>{baseModInfo.title}</strong> ({baseModInfo.texture_slots.length} ranuras de textura)
              </span>
              <label style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
                <span className="muted">Archivo destino:</span>
                <input
                  type="text"
                  value={outModName}
                  onChange={(e) => setOutModName(e.target.value)}
                  style={{ width: 210, padding: "4px 8px", fontSize: "0.8rem" }}
                />
              </label>
              <label style={{ display: "inline-flex", alignItems: "center", gap: 6, cursor: "pointer" }}>
                <input
                  type="checkbox"
                  checked={activateInMm}
                  onChange={(e) => setActivateInMm(e.target.checked)}
                />
                <span>Activar en FIFA Mod Manager.json</span>
              </label>
              <button
                type="button"
                disabled={modBuildBusy}
                onClick={handleCompileFifamod}
              >
                {modBuildBusy
                  ? "Compilando..."
                  : `Generar .fifamod (${Object.keys(pendingPngs).length} cambios)`}
              </button>
            </div>

            <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(310px, 1fr))", gap: 8, maxHeight: 280, overflowY: "auto" }}>
              {baseModInfo.texture_slots
                .filter((s) => s.res_name.endsWith("_color"))
                .map((slot) => {
                  const chosen = pendingPngs[slot.res_name];
                  return (
                    <div
                      key={slot.res_name}
                      style={{
                        display: "flex",
                        alignItems: "center",
                        justifyContent: "space-between",
                        gap: 8,
                        padding: "7px 10px",
                        borderRadius: 8,
                        background: chosen ? "rgba(34, 197, 94, 0.1)" : "rgba(255,255,255,0.03)",
                        border: chosen ? "1px solid rgba(34, 197, 94, 0.35)" : "1px solid rgba(255,255,255,0.07)",
                        fontSize: "0.78rem",
                      }}
                    >
                      <div style={{ minWidth: 0 }}>
                        <div style={{ fontWeight: 600, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                          {slot.short_label}
                        </div>
                        <small className="muted">
                          {slot.width}×{slot.height} · {slot.bpp_hint}
                          {chosen ? ` · PNG listo` : ""}
                        </small>
                      </div>
                      <button
                        type="button"
                        className="btn-secondary"
                        style={{ padding: "4px 8px", fontSize: "0.74rem", flexShrink: 0 }}
                        onClick={() => handlePickSlotPng(slot.res_name)}
                      >
                        {chosen ? "Cambiar PNG" : "Elegir PNG"}
                      </button>
                    </div>
                  );
                })}
            </div>
          </>
        )}

        {modBuildMsg && (
          <p className="muted" style={{ margin: 0, fontSize: "0.78rem" }}>
            {modBuildMsg}
          </p>
        )}
      </div>

      {/* Minikits en Legacy Explorer (DXT5 .dds + biblioteca local) */}
      <div className="card" style={{ display: "flex", flexDirection: "column", gap: 12 }}>
        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", flexWrap: "wrap", gap: 10 }}>
          <div>
            <h3 style={{ margin: 0, fontSize: "0.95rem" }}>Minikits en Legacy Explorer ({teamName})</h3>
            <small className="muted">
              Convierte un PNG transparente a <code>DXT5 (.dds)</code> y lo instala directamente en{" "}
              <code>C:\FC 25 Live Editor\mods\legacy\data\ui\imgAssets\kits\</code> sin FIFA Editor Tool.
            </small>
          </div>
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <select
              value={minikitSlot}
              onChange={(e) => setMinikitSlot(Number(e.target.value))}
              style={{ width: 130 }}
            >
              {[0, 1, 2, 3, 4].map((k) => (
                <option key={k} value={k}>
                  {KIT_LABELS[k] ?? `Kit ${k}`} ({k})
                </option>
              ))}
            </select>
            <button type="button" onClick={handleImportMinikit}>
              Importar minikit PNG → DDS
            </button>
          </div>
        </div>

        {savedMinikits.length > 0 && (
          <div style={{ display: "flex", flexWrap: "wrap", gap: 10 }}>
            {savedMinikits.map((mk) => (
              <div
                key={`${mk.team_id}-${mk.kit_type}`}
                style={{
                  display: "flex",
                  flexDirection: "column",
                  alignItems: "center",
                  gap: 4,
                  padding: "8px 10px",
                  borderRadius: 10,
                  background: "rgba(255,255,255,0.03)",
                  border: "1px solid rgba(255,255,255,0.08)",
                  width: 112,
                }}
              >
                <img
                  src={convertFileSrc(mk.png_path)}
                  alt=""
                  style={{ width: 76, height: 76, objectFit: "contain" }}
                />
                <span style={{ fontSize: "0.75rem", fontWeight: 600 }}>
                  {KIT_LABELS[mk.kit_type] ?? `Kit ${mk.kit_type}`}
                </span>
                <small className="muted" style={{ fontSize: "0.68rem" }}>
                  {mk.legacy_dds_exists ? "Legacy DDS ✓" : "Solo local"}
                </small>
              </div>
            ))}
          </div>
        )}

        {minikitMsg && (
          <p className="muted" style={{ margin: 0, fontSize: "0.78rem" }}>
            {minikitMsg}
          </p>
        )}
      </div>
    </div>
  );
}
