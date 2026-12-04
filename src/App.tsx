import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type {
  AssetsStatus,
  AttrRangeFilter,
  BridgeCommand,
  BridgeStatus,
  CareerFileInfo,
  CareerOverview,
  CareerRules,
  CareerStatePayload,
  ClubNegotiationReply,
  CommandAckPayload,
  ContractNegotiationReply,
  DefaultPaths,
  ImportSummary,
  LeagueSummary,
  LiveEditorInfo,
  LiveSquadPlayer,
  PlayerRow,
  TeamSummary,
} from "./types/career";
import {
  ATTRIBUTE_GROUPS,
  formatMoney,
  getCrestUrl,
  getFaceUrl,
  getFlagUrl,
  getPosLine,
  posIdToLabel,
} from "./utils/media";

const B_TEAM_EA_ID = 112_264;

const FORMATIONS: Record<string, string[]> = {
  "4-3-3": ["POR", "LD", "DFC", "DFC", "LI", "MCD", "MC", "MC", "ED", "DC", "EI"],
  "4-4-2": ["POR", "LD", "DFC", "DFC", "LI", "MD", "MC", "MC", "MI", "DC", "DC"],
  "4-2-3-1": ["POR", "LD", "DFC", "DFC", "LI", "MCD", "MCD", "ED", "MCO", "EI", "DC"],
  "4-5-1": ["POR", "LD", "DFC", "DFC", "LI", "MD", "MC", "MCO", "MC", "MI", "DC"],
  "3-5-2": ["POR", "DFC", "DFC", "DFC", "CAD", "MCD", "MC", "MCO", "CAI", "DC", "DC"],
  "5-3-2": ["POR", "CAD", "DFC", "DFC", "DFC", "CAI", "MC", "MC", "MC", "DC", "DC"],
  "3-4-3": ["POR", "DFC", "DFC", "DFC", "MD", "MC", "MC", "MI", "ED", "DC", "EI"],
  "4-1-4-1": ["POR", "LD", "DFC", "DFC", "LI", "MCD", "MD", "MC", "MC", "MI", "DC"],
};

function buildFormationOrder(
  squad: LiveSquadPlayer[],
  formationKey: string
): number[] {
  const slots = FORMATIONS[formationKey] ?? FORMATIONS["4-3-3"];
  const remaining = [...squad].sort((a, b) => (b.ovr ?? 0) - (a.ovr ?? 0));
  const picked: number[] = [];

  for (const slotPos of slots) {
    const slotLine = getPosLine(slotPos);
    let idx = remaining.findIndex((p) => posIdToLabel(p.position_id) === slotPos);
    if (idx === -1) {
      idx = remaining.findIndex((p) => getPosLine(posIdToLabel(p.position_id)) === slotLine);
    }
    if (idx === -1 && remaining.length > 0) idx = 0;
    if (idx !== -1) {
      picked.push(remaining[idx].playerid);
      remaining.splice(idx, 1);
    }
  }

  for (const r of remaining) {
    picked.push(r.playerid);
  }
  return picked;
}

function StarRating({ count }: { count: number }) {
  const clamped = Math.max(0, Math.min(5, Math.round(count)));
  return (
    <span className="stars-row" title={`${clamped} / 5 estrellas`}>
      {[1, 2, 3, 4, 5].map((i) => (
        <span key={i} className={i <= clamped ? "star-filled" : "star-empty"}>
          ★
        </span>
      ))}
    </span>
  );
}

const SQUAD_ROLE_LABELS: Record<number, string> = {
  0: "Crucial",
  1: "Importante",
  2: "Rotación",
  3: "Esporádico",
  4: "Promesa",
};

interface MoraleBadge {
  label: string;
  tone: "happy" | "ok" | "warn" | "unhappy";
}

function formatMatchRating(rating: number | null | undefined): string {
  if (!rating || rating <= 0) return "—";
  const normalized = rating > 10 ? rating / 10 : rating;
  return normalized.toFixed(2);
}

function MoraleFace({ tone }: { tone: MoraleBadge["tone"] }) {
  return (
    <span className={`morale-face tone-${tone}`} aria-hidden="true">
      <svg
        width="20"
        height="20"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
      >
        <circle cx="12" cy="12" r="9.5" />
        <circle cx="9" cy="9.5" r="0.9" fill="currentColor" stroke="none" />
        <circle cx="15" cy="9.5" r="0.9" fill="currentColor" stroke="none" />
        {tone === "happy" && <path d="M8 13.5c1 2.2 2.4 3.2 4 3.2s3-1 4-3.2" />}
        {tone === "ok" && <path d="M8.5 14c1 1.3 2.2 1.8 3.5 1.8s2.5-.5 3.5-1.8" />}
        {tone === "warn" && <line x1="8.5" y1="15" x2="15.5" y2="15" />}
        {tone === "unhappy" && <path d="M8.5 16.2c1-1.6 2.2-2.4 3.5-2.4s2.5.8 3.5 2.4" />}
      </svg>
    </span>
  );
}

function normalizeMoraleValue(raw: number | null | undefined, fallbackScore: number): MoraleBadge {
  const score =
    raw === null || raw === undefined
      ? fallbackScore
      : raw <= 5
        ? raw * 20
        : raw;
  if (score >= 80) return { label: "Muy feliz", tone: "happy" };
  if (score >= 60) return { label: "Contento", tone: "ok" };
  if (score >= 40) return { label: "Neutral", tone: "warn" };
  return { label: "Descontento", tone: "unhappy" };
}

function getLiveMinutes(p: LiveSquadPlayer): number {
  if (typeof p.minutes_played === "number" && p.minutes_played > 0) {
    return p.minutes_played;
  }
  const apps = p.apps ?? 0;
  return apps > 0 ? apps * 76 : 0;
}

function getLiveXg(p: LiveSquadPlayer): string {
  if (typeof p.xg === "number") {
    return p.xg.toFixed(2);
  }
  const apps = p.apps ?? 0;
  if (apps === 0) return "0.00";
  const goals = p.goals ?? 0;
  const assists = p.assists ?? 0;
  return (goals * 0.85 + assists * 0.22 + apps * 0.1).toFixed(2);
}

function livePlayerToFallbackRow(
  p: LiveSquadPlayer,
  userTeamId: number | null | undefined,
  userTeamName: string | null | undefined
): PlayerRow {
  const ovr = p.ovr ?? 65;
  const wage =
    p.wage && p.wage > 0
      ? p.wage
      : Math.max(1500, Math.round((1200 * Math.pow(1.188, Math.max(0, ovr - 55))) / 500) * 500);
  const marketVal =
    Math.round((260_000 * Math.pow(1.195, Math.max(0, ovr - 55))) / 50_000) * 50_000;
  return {
    id: 0,
    ea_player_id: p.playerid,
    ea_team_id: userTeamId ?? null,
    full_name: p.name ?? `Jugador #${p.playerid}`,
    team_name: userTeamName ?? "Mi Club",
    position: posIdToLabel(p.position_id),
    secondary_positions: "",
    nationality_id: p.nationality_id ?? null,
    nationality: "",
    birth_date: "",
    age: null,
    ovr,
    pot: p.pot ?? ovr,
    skill_moves: 3,
    weak_foot: 3,
    preferred_foot: 1,
    height: 180,
    weight: 75,
    market_value_est: marketVal,
    wage_est: wage,
    jersey_number: p.jersey ?? null,
    contract_until: p.contract_until ?? 2026,
    attributes_json: "{}",
  };
}

type HubTab = "club" | "squad" | "market" | "leagues" | "rules";

const POSITIONS = [
  "POR",
  "DFC",
  "LD",
  "LI",
  "CAD",
  "CAI",
  "MCD",
  "MC",
  "MCO",
  "MD",
  "MI",
  "ED",
  "EI",
  "DC",
  "SD",
];

interface ContextMenuState {
  x: number;
  y: number;
  kind: "squad" | "market";
  squadPlayer?: LiveSquadPlayer;
  marketPlayer?: PlayerRow;
}

interface TransferModalState {
  mode: "transfer" | "loan" | "renew";
  phase: "club" | "contract" | "ready" | "broken";
  player: PlayerRow;
  fee: number;
  sellOnPct: number;
  wage: number;
  years: number;
  signingBonus: number;
  releaseClause: number;
  loanMonths: number;
  round: number;
  patience: number;
  counterFee: number | null;
  counterWage: number | null;
  counterYears: number | null;
  counterBonus: number | null;
  lastMessage: string;
}

interface NoticeModalState {
  tone: "success" | "warning" | "error" | "info";
  title: string;
  message: string;
  details?: string[];
}

interface JerseyModalState {
  player: LiveSquadPlayer;
  value: string;
}

export function App() {
  const [paths, setPaths] = useState<DefaultPaths | null>(null);
  const [careers, setCareers] = useState<CareerFileInfo[]>([]);
  const [overview, setOverview] = useState<CareerOverview | null>(null);
  const [activeTab, setActiveTab] = useState<HubTab>("club");
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);

  const [newCareerName, setNewCareerName] = useState("Mi Carrera Realista");
  const [customSeedDir, setCustomSeedDir] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [leagues, setLeagues] = useState<LeagueSummary[]>([]);
  const [teams, setTeams] = useState<TeamSummary[]>([]);
  const [nationalities, setNationalities] = useState<string[]>([]);
  const [players, setPlayers] = useState<PlayerRow[]>([]);

  // Filtros avanzados del HUB de Fichajes
  const [genderMode, setGenderMode] = useState<0 | 1>(0);
  const [search, setSearch] = useState("");
  const [selectedLeague, setSelectedLeague] = useState<number | null>(null);
  const [selectedTeam, setSelectedTeam] = useState<number | null>(null);
  const [onlyFreeAgents, setOnlyFreeAgents] = useState(false);
  const [selectedPositions, setSelectedPositions] = useState<string[]>([]);
  const [selectedNat, setSelectedNat] = useState("");
  const [minOvr, setMinOvr] = useState("");
  const [maxOvr, setMaxOvr] = useState("");
  const [minPot, setMinPot] = useState("");
  const [maxPot, setMaxPot] = useState("");
  const [minAge, setMinAge] = useState("");
  const [maxAge, setMaxAge] = useState("");
  const [minSkillMoves, setMinSkillMoves] = useState("");
  const [minWeakFoot, setMinWeakFoot] = useState("");
  const [preferredFoot, setPreferredFoot] = useState("");
  const [minHeight, setMinHeight] = useState("");
  const [maxHeight, setMaxHeight] = useState("");
  const [minWeight, setMinWeight] = useState("");
  const [maxWeight, setMaxWeight] = useState("");
  const [maxContract, setMaxContract] = useState("");
  const [sortBy, setSortBy] = useState("ovr");
  const [attrRanges, setAttrRanges] = useState<
    Record<string, { min: string; max: string }>
  >({});
  const [openAttrGroups, setOpenAttrGroups] = useState<Record<string, boolean>>({
    Ataque: true,
    Movimiento: true,
  });

  const [bridgeStatus, setBridgeStatus] = useState<BridgeStatus | null>(null);
  const [liveState, setLiveState] = useState<CareerStatePayload | null>(null);
  const [leInfo, setLeInfo] = useState<LiveEditorInfo | null>(null);
  const [assets, setAssets] = useState<AssetsStatus | null>(null);
  const [rules, setRules] = useState<CareerRules | null>(null);
  const [bridgeFeedback, setBridgeFeedback] = useState<string | null>(null);
  const [leInstallDir, setLeInstallDir] = useState("");
  const [assetsSourceDir, setAssetsSourceDir] = useState("");

  const [ctxMenu, setCtxMenu] = useState<ContextMenuState | null>(null);
  const ctxMenuRef = useRef<HTMLDivElement | null>(null);
  const [ctxMenuPos, setCtxMenuPos] = useState<{ top: number; left: number }>({
    top: 0,
    left: 0,
  });

  useLayoutEffect(() => {
    if (!ctxMenu) return;
    const el = ctxMenuRef.current;
    const pad = 8;
    const h = el ? el.offsetHeight : 280;
    const w = el ? el.offsetWidth : 220;
    const top =
      ctxMenu.y + h > window.innerHeight - pad
        ? Math.max(pad, ctxMenu.y - h)
        : Math.max(pad, ctxMenu.y);
    const left =
      ctxMenu.x + w > window.innerWidth - pad
        ? Math.max(pad, window.innerWidth - w - pad)
        : Math.max(pad, ctxMenu.x);
    setCtxMenuPos({ top, left });
  }, [ctxMenu]);
  const [transferModal, setTransferModal] = useState<TransferModalState | null>(null);
  const [noticeModal, setNoticeModal] = useState<NoticeModalState | null>(null);
  const [jerseyModal, setJerseyModal] = useState<JerseyModalState | null>(null);
  const [detailPlayer, setDetailPlayer] = useState<PlayerRow | null>(null);
  const [confirmDeletePath, setConfirmDeletePath] = useState<string | null>(null);

  const [formation, setFormation] = useState<string>("4-3-3");
  const [squadOrder, setSquadOrder] = useState<number[]>([]);
  const [dragPlayerId, setDragPlayerId] = useState<number | null>(null);
  const [dragOverPlayerId, setDragOverPlayerId] = useState<number | null>(null);

  async function refreshLauncher() {
    try {
      const [p, c] = await Promise.all([
        invoke<DefaultPaths>("get_default_paths"),
        invoke<CareerFileInfo[]>("list_careers"),
      ]);
      setPaths(p);
      setCustomSeedDir(p.seed_dir);
      setCareers(c);
    } catch (err) {
      setError(String(err));
    }
  }

  async function refreshAssets() {
    try {
      const a = await invoke<AssetsStatus>("get_assets_status");
      setAssets(a);
    } catch {
      // ignore
    }
  }

  useEffect(() => {
    refreshLauncher();
    refreshAssets();

    invoke<BridgeStatus>("get_bridge_status")
      .then((st) => {
        setBridgeStatus(st);
        if (st.last_state) setLiveState(st.last_state);
      })
      .catch(() => {});

    invoke<LiveEditorInfo>("detect_live_editor")
      .then((info) => {
        setLeInfo(info);
        if (info.le_install_dir) setLeInstallDir(info.le_install_dir);
      })
      .catch(() => {});

    const unlistenState = listen<CareerStatePayload>("bridge:career_state", (ev) => {
      setLiveState(ev.payload);
      setBridgeFeedback(
        ev.payload.in_cm
          ? `Sincronizado (${ev.payload.trigger_event ?? "auto"}): ${ev.payload.user_team_name ?? "Modo Carrera"}`
          : "EA FC 25 fuera de Modo Carrera"
      );
    });

    const unlistenAck = listen<CommandAckPayload>("bridge:command_ack", (ev) => {
      setBridgeFeedback(
        `${ev.payload.ok ? "OK" : "Error"} (${ev.payload.action}): ${ev.payload.message ?? ""}`
      );
      if (ev.payload.action === "capture_faces" && ev.payload.ok) {
        invoke<number>("sync_game_renders", { gameDir: null })
          .then(() => refreshAssets())
          .catch(() => {});
      }
      const actionLabels: Record<string, string> = {
        transfer_player: "Fichaje",
        loan_player: "Cesión",
        release_player: "Jugador liberado",
        renew_contract: "Renovación de contrato",
        move_to_b_team: "Bajar al B (Filial)",
        set_jersey_number: "Dorsales actualizados",
        transfer_list: "Lista de transferibles",
        loan_list: "Lista de cedibles",
        capture_faces: "Renders 3D capturados",
      };
      const label = actionLabels[ev.payload.action];
      if (label) {
        if (!ev.payload.ok) {
          setNoticeModal({
            tone: "error",
            title:
              ev.payload.action === "transfer_player" || ev.payload.action === "loan_player"
                ? "Fichaje fallido en EA FC 25"
                : `Error: ${label}`,
            message: ev.payload.message ?? "EA FC 25 no pudo completar la operación.",
          });
        } else if (
          ev.payload.action !== "transfer_player" &&
          ev.payload.action !== "loan_player"
        ) {
          setNoticeModal({
            tone: "success",
            title: label,
            message: ev.payload.message ?? "Operación completada en EA FC 25.",
          });
        }
      }
    });

    const closeCtx = () => setCtxMenu(null);
    window.addEventListener("click", closeCtx);

    return () => {
      unlistenState.then((fn) => fn());
      unlistenAck.then((fn) => fn());
      window.removeEventListener("click", closeCtx);
    };
  }, []);

  async function loadCareerData(gender: 0 | 1 = genderMode) {
    const [ov, lg, tm, nats, pl, rl] = await Promise.all([
      invoke<CareerOverview>("get_career_overview"),
      invoke<LeagueSummary[]>("list_leagues", { gender }),
      invoke<TeamSummary[]>("list_teams", { leagueId: null, gender }),
      invoke<string[]>("list_nationalities"),
      invoke<PlayerRow[]>("list_players", { filter: { gender, limit: 150 } }),
      invoke<CareerRules>("get_career_rules"),
    ]);
    setOverview(ov);
    setLeagues(lg);
    setTeams(tm);
    setNationalities(nats);
    setPlayers(pl);
    setRules(rl);
  }

  async function handleCreateCareer(e: React.FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await invoke<ImportSummary>("create_career", {
        careerName: newCareerName,
        seedDir: customSeedDir || null,
      });
      await loadCareerData();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleOpenCareer(dbPath: string) {
    setBusy(true);
    setError(null);
    try {
      await invoke<CareerOverview>("open_career", { dbPath });
      await loadCareerData();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function sendBridgeAction(
    action: string,
    payload: Record<string, unknown> = {},
    options?: { silent?: boolean }
  ): Promise<boolean> {
    setBridgeFeedback(null);
    try {
      const cmd = await invoke<BridgeCommand>("send_bridge_command", {
        action,
        payload,
      });
      setBridgeFeedback(
        `Orden '${cmd.action}' enviada. Haz clic o navega en EA FC 25 para aplicarla.`
      );
      return true;
    } catch (err) {
      const msg = String(err);
      setBridgeFeedback(msg);
      if (!options?.silent) {
        setNoticeModal({
          tone: "error",
          title: "Error de comunicación con EA FC 25",
          message: msg,
        });
      }
      return false;
    }
  }

  async function handleInstallBridge(e: React.FormEvent) {
    e.preventDefault();
    setBridgeFeedback(null);
    try {
      const msg = await invoke<string>("install_lua_bridge", { leInstallDir });
      setBridgeFeedback(msg);
      setNoticeModal({
        tone: "success",
        title: "Bridge Lua instalado",
        message: msg,
      });
      const info = await invoke<LiveEditorInfo>("detect_live_editor");
      setLeInfo(info);
    } catch (err) {
      const msg = String(err);
      setBridgeFeedback(msg);
      setNoticeModal({
        tone: "error",
        title: "Error al instalar Bridge",
        message: msg,
      });
    }
  }

  async function handleLaunchGame() {
    setBridgeFeedback(null);
    try {
      const msg = await invoke<string>("launch_live_editor", {
        leInstallDir: leInstallDir || null,
      });
      setBridgeFeedback(msg);
    } catch (err) {
      const msg = String(err);
      setBridgeFeedback(msg);
      setNoticeModal({
        tone: "error",
        title: "No se pudo lanzar EA FC 25 + LE",
        message: msg,
      });
    }
  }

  async function pickFolder(title: string): Promise<string | null> {
    const selected = await open({
      directory: true,
      multiple: false,
      title,
    });
    return typeof selected === "string" ? selected : null;
  }

  async function importAssetsFromPath(dir: string) {
    setBridgeFeedback(null);
    setBusy(true);
    try {
      const st = await invoke<AssetsStatus>("import_assets_pack", {
        sourceDir: dir,
      });
      setAssets(st);
      const msg = `Assets importados: ${st.crests_count} escudos y ${st.flags_count} banderas.`;
      setBridgeFeedback(msg);
      setNoticeModal({
        tone: "success",
        title: "Pack de assets importado",
        message: msg,
      });
    } catch (err) {
      const msg = String(err);
      setBridgeFeedback(msg);
      setNoticeModal({
        tone: "error",
        title: "Error al importar assets",
        message: msg,
      });
    } finally {
      setBusy(false);
    }
  }

  async function handleImportAssets(e: React.FormEvent) {
    e.preventDefault();
    let dir = assetsSourceDir.trim();
    if (!dir) {
      const picked = await pickFolder("Selecciona la carpeta del pack de escudos y banderas");
      if (!picked) return;
      dir = picked;
      setAssetsSourceDir(picked);
    }
    await importAssetsFromPath(dir);
  }

  async function handleSyncRenders() {
    try {
      const n = await invoke<number>("sync_game_renders", { gameDir: null });
      await refreshAssets();
      const msg = `Renders 3D sincronizados: ${n} archivos.`;
      setBridgeFeedback(msg);
      setNoticeModal({
        tone: "success",
        title: "Renders 3D sincronizados",
        message: msg,
      });
    } catch (err) {
      const msg = String(err);
      setBridgeFeedback(msg);
      setNoticeModal({
        tone: "error",
        title: "Error al sincronizar renders",
        message: msg,
      });
    }
  }

  async function handleSaveRules(nextRules: CareerRules) {
    setRules(nextRules);
    try {
      await invoke("update_career_rules", { rules: nextRules });
      setBridgeFeedback("Reglas de realismo guardadas en SQLite.");
      setNoticeModal({
        tone: "success",
        title: "Reglas guardadas",
        message: "Las reglas de realismo se han guardado correctamente en la carrera.",
      });
    } catch (err) {
      const msg = String(err);
      setError(msg);
      setNoticeModal({
        tone: "error",
        title: "Error al guardar reglas",
        message: msg,
      });
    }
  }

  function clearMarketFilters() {
    setSearch("");
    setSelectedLeague(null);
    setSelectedTeam(null);
    setOnlyFreeAgents(false);
    setSelectedPositions([]);
    setSelectedNat("");
    setMinOvr("");
    setMaxOvr("");
    setMinPot("");
    setMaxPot("");
    setMinAge("");
    setMaxAge("");
    setMinSkillMoves("");
    setMinWeakFoot("");
    setPreferredFoot("");
    setMinHeight("");
    setMaxHeight("");
    setMinWeight("");
    setMaxWeight("");
    setMaxContract("");
    setSortBy("ovr");
    setAttrRanges({});
  }

  function setAttrBound(key: string, bound: "min" | "max", value: string) {
    setAttrRanges((prev) => {
      const cur = prev[key] ?? { min: "", max: "" };
      return { ...prev, [key]: { ...cur, [bound]: value } };
    });
  }

  const teamStorageKey = liveState?.user_team_id
    ? `touchline_team_${liveState.user_team_id}`
    : null;

  useEffect(() => {
    if (!teamStorageKey) return;
    try {
      const savedForm = localStorage.getItem(`${teamStorageKey}_formation`);
      if (savedForm && FORMATIONS[savedForm]) setFormation(savedForm);
      const savedOrder = localStorage.getItem(`${teamStorageKey}_order`);
      if (savedOrder) {
        const parsed = JSON.parse(savedOrder);
        if (Array.isArray(parsed)) setSquadOrder(parsed);
      }
    } catch {
      // ignore storage error
    }
  }, [teamStorageKey]);

  const orderedSquad = useMemo(() => {
    const raw = liveState?.squad ?? [];
    if (raw.length === 0) return [];
    if (squadOrder.length === 0) {
      const auto = buildFormationOrder(raw, formation);
      const map = new Map(raw.map((p) => [p.playerid, p]));
      return auto.map((id) => map.get(id)).filter((p): p is LiveSquadPlayer => !!p);
    }
    const map = new Map(raw.map((p) => [p.playerid, p]));
    const seen = new Set<number>();
    const out: LiveSquadPlayer[] = [];
    for (const id of squadOrder) {
      const p = map.get(id);
      if (p) {
        out.push(p);
        seen.add(id);
      }
    }
    for (const p of raw) {
      if (!seen.has(p.playerid)) out.push(p);
    }
    return out;
  }, [liveState?.squad, squadOrder, formation]);

  function saveSquadOrder(nextOrder: number[], nextFormation = formation) {
    setSquadOrder(nextOrder);
    if (!teamStorageKey) return;
    try {
      localStorage.setItem(`${teamStorageKey}_order`, JSON.stringify(nextOrder));
      localStorage.setItem(`${teamStorageKey}_formation`, nextFormation);
    } catch {
      // ignore
    }
  }

  function handleFormationChange(nextForm: string) {
    setFormation(nextForm);
    const nextOrder = buildFormationOrder(liveState?.squad ?? [], nextForm);
    saveSquadOrder(nextOrder, nextForm);
  }

  function handleDropPlayer(targetPid: number) {
    if (dragPlayerId === null || dragPlayerId === targetPid) {
      setDragPlayerId(null);
      setDragOverPlayerId(null);
      return;
    }
    const ids = orderedSquad.map((p) => p.playerid);
    const fromIdx = ids.indexOf(dragPlayerId);
    const toIdx = ids.indexOf(targetPid);
    if (fromIdx === -1 || toIdx === -1) return;
    const next = [...ids];
    const tmp = next[fromIdx];
    next[fromIdx] = next[toIdx];
    next[toIdx] = tmp;
    saveSquadOrder(next);
    setDragPlayerId(null);
    setDragOverPlayerId(null);
  }

  useEffect(() => {
    if (dragPlayerId === null) return;
    const onMouseUp = () => {
      if (dragOverPlayerId !== null && dragOverPlayerId !== dragPlayerId) {
        handleDropPlayer(dragOverPlayerId);
      } else {
        setDragPlayerId(null);
        setDragOverPlayerId(null);
      }
    };
    window.addEventListener("mouseup", onMouseUp);
    return () => window.removeEventListener("mouseup", onMouseUp);
  }, [dragPlayerId, dragOverPlayerId, orderedSquad]);

  async function handleAutoAssignJerseys125() {
    if (orderedSquad.length === 0) return;
    const first25 = orderedSquad.slice(0, 25);
    const reserves = orderedSquad.slice(25);
    const gkSlots = [1, 13, 25];
    const used = new Set<number>();
    const updates: { ea_player_id: number; jersey: number }[] = [];

    for (const p of first25) {
      if (posIdToLabel(p.position_id) === "POR") {
        const num = gkSlots.find((n) => !used.has(n));
        if (num !== undefined) {
          used.add(num);
          updates.push({ ea_player_id: p.playerid, jersey: num });
        }
      }
    }

    const outfieldPool = Array.from({ length: 25 }, (_, i) => i + 1).filter(
      (n) => n !== 1 && n !== 13 && !used.has(n)
    );
    for (const p of first25) {
      if (!updates.some((u) => u.ea_player_id === p.playerid)) {
        const num = outfieldPool.shift();
        if (num !== undefined) {
          used.add(num);
          updates.push({ ea_player_id: p.playerid, jersey: num });
        }
      }
    }

    let resNum = 26;
    for (const p of reserves) {
      while (used.has(resNum)) resNum += 1;
      used.add(resNum);
      updates.push({ ea_player_id: p.playerid, jersey: resNum });
      resNum += 1;
    }

    const ok = await sendBridgeAction("set_jersey_number", { updates });
    if (ok) {
      setNoticeModal({
        tone: "success",
        title: "Dorsales asignados (Regla 1–25)",
        message: `Se han asignado ${updates.length} dorsales respetando las 25 fichas del primer equipo.`,
        details: [
          "Porteros del primer equipo: 1, 13 (y 25 si hay 3.º portero).",
          "Jugadores de campo: dorsales 2–25 (nunca 1 ni 13).",
          "Resto de plantilla: dorsales desde el 26 en adelante.",
        ],
      });
    }
  }

  async function openSquadPlayerProfile(p: LiveSquadPlayer) {
    try {
      const row = await invoke<PlayerRow | null>("get_player_by_ea_id", {
        eaPlayerId: p.playerid,
        refYear,
      });
      if (row) {
        setDetailPlayer(row);
        return;
      }
    } catch {
      // fallback to live squad data
    }
    setDetailPlayer(
      livePlayerToFallbackRow(p, liveState?.user_team_id, liveState?.user_team_name)
    );
  }

  async function startContractRenewal(p: LiveSquadPlayer) {
    let row: PlayerRow | null = null;
    try {
      row = await invoke<PlayerRow | null>("get_player_by_ea_id", {
        eaPlayerId: p.playerid,
        refYear,
      });
    } catch {
      // ignore
    }
    const playerRow =
      row ??
      livePlayerToFallbackRow(p, liveState?.user_team_id, liveState?.user_team_name);
    const currentWage =
      p.wage && p.wage > 0
        ? p.wage
        : playerRow.wage_est > 0
          ? playerRow.wage_est
          : 5000;
    setTransferModal({
      mode: "renew",
      phase: "contract",
      player: playerRow,
      fee: 0,
      sellOnPct: 0,
      wage: currentWage,
      years: 3,
      signingBonus: Math.round(currentWage * 4),
      releaseClause:
        p.release_clause && p.release_clause > 0
          ? p.release_clause
          : Math.round(playerRow.market_value_est * 2),
      loanMonths: 12,
      round: 1,
      patience: 100,
      counterFee: null,
      counterWage: null,
      counterYears: null,
      counterBonus: null,
      lastMessage: `Negocia la renovación de contrato directamente con ${playerRow.full_name} y su representante.`,
    });
  }

  async function handleMoveToBTeam(p: LiveSquadPlayer) {
    const ok = await sendBridgeAction("move_to_b_team", {
      ea_player_id: p.playerid,
      to_team_id: B_TEAM_EA_ID,
      from_team_id: liveState?.user_team_id ?? 0,
      wage: p.wage ?? 1500,
    });
    if (ok) {
      setNoticeModal({
        tone: "success",
        title: "Jugador bajado al B (Filial)",
        message: `${p.name ?? `#${p.playerid}`} se ha enviado al equipo filial (*TeamName_${B_TEAM_EA_ID}).`,
        details: [
          "Orden enviada a EA FC 25: haz clic o navega en el juego para aplicarla.",
        ],
      });
    }
  }

  async function startTransferNegotiation(p: PlayerRow) {
    const cd = liveState?.career_date;
    const year = cd?.year ?? refYear;
    const month = cd?.month ?? 1;
    const day = cd?.day ?? 1;
    try {
      const daysLeft = await invoke<number>("check_negotiation_cooldown", {
        playerId: p.id,
        year,
        month,
        day,
      });
      if (daysLeft > 0) {
        setNoticeModal({
          tone: "warning",
          title: "Negociaciones bloqueadas",
          message: `Las negociaciones con ${p.full_name} se rompieron recientemente.`,
          details: [`Podrás volver a negociar en ${daysLeft} día(s).`],
        });
        return;
      }
    } catch {
      // ignore cooldown check error
    }

    const isFreeAgent =
      !p.ea_team_id ||
      p.ea_team_id === 111592 ||
      p.ea_team_id === 131368 ||
      p.team_name.toLowerCase().includes("agente");
    const askingWage =
      p.wage_est > 0
        ? p.wage_est
        : Math.max(
            1500,
            Math.round((1200 * Math.pow(1.188, Math.max(0, p.ovr - 55))) / 500) * 500
          );
    setTransferModal({
      mode: "transfer",
      phase: isFreeAgent ? "contract" : "club",
      player: p,
      fee: isFreeAgent ? 0 : p.market_value_est,
      sellOnPct: 0,
      wage: askingWage,
      years: 4,
      signingBonus: Math.round(askingWage * 5),
      releaseClause: isFreeAgent ? 0 : Math.round(p.market_value_est * 2),
      loanMonths: 12,
      round: 1,
      patience: 100,
      counterFee: null,
      counterWage: null,
      counterYears: null,
      counterBonus: null,
      lastMessage: isFreeAgent
        ? `Agente libre: negocia directamente las condiciones con ${p.full_name} y su agente.`
        : `Inicia las conversaciones con ${p.team_name} por ${p.full_name}.`,
    });
  }

  function togglePosition(pos: string) {
    setSelectedPositions((prev) =>
      prev.includes(pos) ? prev.filter((p) => p !== pos) : [...prev, pos]
    );
  }

  useEffect(() => {
    if (!overview) return;
    let active = true;
    invoke<LeagueSummary[]>("list_leagues", { gender: genderMode })
      .then((res) => {
        if (active) setLeagues(res);
      })
      .catch((err) => setError(String(err)));
    return () => {
      active = false;
    };
  }, [overview, genderMode]);

  useEffect(() => {
    if (!overview) return;
    let active = true;
    invoke<TeamSummary[]>("list_teams", { leagueId: selectedLeague, gender: genderMode })
      .then((res) => {
        if (active) setTeams(res);
      })
      .catch((err) => setError(String(err)));
    return () => {
      active = false;
    };
  }, [overview, selectedLeague, genderMode]);

  const refYear = liveState?.career_date?.year ?? 2025;

  useEffect(() => {
    if (!overview) return;
    const toNum = (v: string) => (v.trim() === "" ? null : Number(v));
    const activeAttrFilters: AttrRangeFilter[] = Object.entries(attrRanges)
      .map(([key, r]) => ({
        key,
        min: toNum(r.min),
        max: toNum(r.max),
      }))
      .filter((f) => f.min !== null || f.max !== null);

    const timer = setTimeout(() => {
      invoke<PlayerRow[]>("list_players", {
        filter: {
          search: search || null,
          league_id: onlyFreeAgents ? null : selectedLeague,
          team_id: onlyFreeAgents ? null : selectedTeam,
          only_free_agents: onlyFreeAgents,
          gender: genderMode,
          positions: selectedPositions.length > 0 ? selectedPositions : null,
          nationality: selectedNat || null,
          min_ovr: toNum(minOvr),
          max_ovr: toNum(maxOvr),
          min_pot: toNum(minPot),
          max_pot: toNum(maxPot),
          min_age: toNum(minAge),
          max_age: toNum(maxAge),
          min_skill_moves: toNum(minSkillMoves),
          min_weak_foot: toNum(minWeakFoot),
          preferred_foot: toNum(preferredFoot),
          min_height: toNum(minHeight),
          max_height: toNum(maxHeight),
          min_weight: toNum(minWeight),
          max_weight: toNum(maxWeight),
          max_contract_until: toNum(maxContract),
          attr_filters: activeAttrFilters.length > 0 ? activeAttrFilters : null,
          sort_by: sortBy,
          reference_year: refYear,
          limit: 150,
        },
      })
        .then(setPlayers)
        .catch((err) => setError(String(err)));
    }, 150);
    return () => clearTimeout(timer);
  }, [
    overview,
    genderMode,
    search,
    selectedLeague,
    selectedTeam,
    onlyFreeAgents,
    selectedPositions,
    selectedNat,
    minOvr,
    maxOvr,
    minPot,
    maxPot,
    minAge,
    maxAge,
    minSkillMoves,
    minWeakFoot,
    preferredFoot,
    minHeight,
    maxHeight,
    minWeight,
    maxWeight,
    maxContract,
    attrRanges,
    sortBy,
    refYear,
  ]);

  const squadStats = useMemo(() => {
    const sq = liveState?.squad ?? [];
    if (sq.length === 0) return { avgOvr: 0, avgPot: 0, transferListed: 0, loanListed: 0 };
    const sumOvr = sq.reduce((acc, p) => acc + (p.ovr ?? 0), 0);
    const sumPot = sq.reduce((acc, p) => acc + (p.pot ?? 0), 0);
    return {
      avgOvr: Math.round((sumOvr / sq.length) * 10) / 10,
      avgPot: Math.round((sumPot / sq.length) * 10) / 10,
      transferListed: sq.filter((p) => p.transfer_listed).length,
      loanListed: sq.filter((p) => p.loan_listed).length,
    };
  }, [liveState]);

  const parsedAttributes = useMemo<Record<string, number>>(() => {
    if (!detailPlayer?.attributes_json) return {};
    try {
      return JSON.parse(detailPlayer.attributes_json) as Record<string, number>;
    } catch {
      return {};
    }
  }, [detailPlayer]);

  if (!overview) {
    return (
      <main className="launcher">
        <header className="launcher-header">
          <span className="badge">v0.2.0-alpha · Modo Carrera Simulador</span>
          <h1>Touchline FC</h1>
          <p>HUB externo y simulador realista para EA FC 25</p>
        </header>

        {error && <div className="alert-error">{error}</div>}

        <div className="launcher-grid">
          <section className="card">
            <h2>Nueva Carrera</h2>
            <form onSubmit={handleCreateCareer} className="form-stack">
              <label>
                Nombre de la partida
                <input
                  type="text"
                  value={newCareerName}
                  onChange={(e) => setNewCareerName(e.target.value)}
                  required
                />
              </label>

              <label>
                Carpeta de CSVs semilla
                <div className="input-row">
                  <input
                    type="text"
                    value={customSeedDir}
                    onChange={(e) => setCustomSeedDir(e.target.value)}
                  />
                  <button
                    type="button"
                    className="btn-secondary"
                    onClick={async () => {
                      const picked = await pickFolder("Selecciona la carpeta de CSVs semilla");
                      if (picked) setCustomSeedDir(picked);
                    }}
                  >
                    Examinar...
                  </button>
                </div>
              </label>

              <div className="seed-status">
                {paths?.seed_ready ? (
                  <span className="ok">CSVs semilla detectados y listos</span>
                ) : (
                  <span className="warn">
                    No se detectó players.csv en esa ruta (ejecuta touchline_export_seed.lua)
                  </span>
                )}
              </div>

              <button type="submit" disabled={busy}>
                {busy ? "Importando base de datos..." : "Crear carrera e importar CSVs"}
              </button>
            </form>
          </section>

          <section className="card">
            <h2>Cargar Carrera Existente</h2>
            {careers.length === 0 ? (
              <p className="muted">
                Aún no hay partidas guardadas en <code>{paths?.careers_dir}</code>.
              </p>
            ) : (
              <ul className="career-list">
                {careers.map((c) => (
                  <li key={c.path}>
                    <div>
                      <strong>{c.name}</strong>
                      <small>{(c.size_bytes / (1024 * 1024)).toFixed(2)} MB</small>
                    </div>
                    <div className="career-actions">
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => handleOpenCareer(c.path)}
                      >
                        Abrir
                      </button>
                      {confirmDeletePath === c.path ? (
                        <button
                          type="button"
                          className="btn-danger"
                          disabled={busy}
                          onClick={async () => {
                            setConfirmDeletePath(null);
                            try {
                              await invoke("delete_career", { dbPath: c.path });
                              await refreshLauncher();
                            } catch (err) {
                              setError(String(err));
                            }
                          }}
                        >
                          ¿Borrar?
                        </button>
                      ) : (
                        <button
                          type="button"
                          className="btn-trash"
                          title="Eliminar carrera"
                          disabled={busy}
                          onClick={() => setConfirmDeletePath(c.path)}
                        >
                          🗑
                        </button>
                      )}
                    </div>
                  </li>
                ))}
              </ul>
            )}
          </section>
        </div>
      </main>
    );
  }

  const userCrest = getCrestUrl(assets, liveState?.user_team_id);

  return (
    <div className={sidebarCollapsed ? "hub-layout collapsed" : "hub-layout"}>
      <aside className={sidebarCollapsed ? "sidebar collapsed" : "sidebar"}>
        <div className="brand">
          <div className="brand-row">
            {!sidebarCollapsed && userCrest && (
              <img src={userCrest} alt="" className="club-crest-sm" />
            )}
            {!sidebarCollapsed && (
              <div className="brand-title">
                <h2>Touchline FC</h2>
                <span className="badge">
                  {liveState?.career_date
                    ? `${liveState.career_date.day}/${liveState.career_date.month}/${liveState.career_date.year}`
                    : overview.season_label}
                </span>
              </div>
            )}
            <button
              type="button"
              className="collapse-btn"
              title={sidebarCollapsed ? "Expandir menú" : "Contraer menú"}
              onClick={() => setSidebarCollapsed((v) => !v)}
            >
              {sidebarCollapsed ? "▶" : "◀"}
            </button>
          </div>
        </div>

        <nav className="nav-menu">
          <button
            type="button"
            className={activeTab === "club" ? "nav-item active" : "nav-item"}
            onClick={() => {
              setActiveTab("club");
              setDetailPlayer(null);
            }}
            title="Mi Club"
          >
            {sidebarCollapsed ? "MC" : "Mi Club"}
          </button>
          <button
            type="button"
            className={activeTab === "squad" ? "nav-item active" : "nav-item"}
            onClick={() => {
              setActiveTab("squad");
              setDetailPlayer(null);
            }}
            title="Plantilla"
          >
            {sidebarCollapsed ? "PL" : `Plantilla (${liveState?.squad.length ?? 0})`}
          </button>
          <button
            type="button"
            className={activeTab === "market" ? "nav-item active" : "nav-item"}
            onClick={() => {
              setActiveTab("market");
              setDetailPlayer(null);
            }}
            title="HUB de Fichajes"
          >
            {sidebarCollapsed ? "FJ" : "HUB de Fichajes"}
          </button>
          <button
            type="button"
            className={activeTab === "leagues" ? "nav-item active" : "nav-item"}
            onClick={() => {
              setActiveTab("leagues");
              setDetailPlayer(null);
            }}
            title="Ligas y Equipos"
          >
            {sidebarCollapsed ? "LG" : "Ligas y Equipos"}
          </button>
          <button
            type="button"
            className={activeTab === "rules" ? "nav-item active" : "nav-item"}
            onClick={() => {
              setActiveTab("rules");
              setDetailPlayer(null);
            }}
            title="Reglas y Assets"
          >
            {sidebarCollapsed ? "RG" : "Reglas y Assets"}
          </button>
        </nav>

        {!sidebarCollapsed && (
          <>
            <div className="bridge-box">
              <div className="bridge-head">
                <span>Puente EA FC 25</span>
                <span className={liveState?.in_cm ? "dot online" : "dot"} />
              </div>
              {liveState?.in_cm ? (
                <div className="bridge-info">
                  <strong>
                    {liveState.user_team_name ?? `Equipo #${liveState.user_team_id}`}
                  </strong>
                  {liveState.transfer_budget !== null && (
                    <small>
                      Presupuesto: {liveState.transfer_budget.toLocaleString("es-ES")} €
                    </small>
                  )}
                  <small>Plantilla en vivo: {liveState.squad.length}</small>
                </div>
              ) : (
                <small className="muted">
                  {bridgeStatus?.watching
                    ? "Escuchando eventos de Modo Carrera..."
                    : "Watcher inactivo"}
                </small>
              )}

              <button type="button" onClick={() => sendBridgeAction("sync_state")}>
                Sincronizar FC 25
              </button>

              <button
                type="button"
                className="btn-secondary"
                onClick={handleLaunchGame}
                disabled={leInfo ? !leInfo.launcher_exists && !leInstallDir : false}
              >
                Lanzar FC 25 + LE
              </button>

              {bridgeFeedback && <small className="bridge-feedback">{bridgeFeedback}</small>}
            </div>

            <div className="gender-toggle" role="group" aria-label="Modo de competición">
              <button
                type="button"
                className={genderMode === 0 ? "active" : ""}
                onClick={() => {
                  setGenderMode(0);
                  setSelectedLeague(null);
                  setSelectedTeam(null);
                }}
              >
                Masculino
              </button>
              <button
                type="button"
                className={genderMode === 1 ? "active" : ""}
                onClick={() => {
                  setGenderMode(1);
                  setSelectedLeague(null);
                  setSelectedTeam(null);
                }}
              >
                Femenino
              </button>
            </div>

            <button
              type="button"
              className="btn-secondary"
              onClick={() => {
                setOverview(null);
                refreshLauncher();
              }}
            >
              Cambiar de partida
            </button>
          </>
        )}
      </aside>

      <main className="hub-main">
        {error && <div className="alert-error">{error}</div>}

        {detailPlayer ? (
          (() => {
            const liveDetail = liveState?.squad.find(
              (s) => s.playerid === detailPlayer.ea_player_id
            );
            return (
              <section className="player-profile-page panel-scroll">
                <div className="profile-topbar">
                  <button
                    type="button"
                    className="btn-secondary"
                    onClick={() => setDetailPlayer(null)}
                  >
                    ← Volver
                  </button>
                  <div className="profile-actions">
                    {liveDetail ? (
                      <>
                        <button
                          type="button"
                          onClick={() => startContractRenewal(liveDetail)}
                        >
                          Renovar
                        </button>
                        <button
                          type="button"
                          className="btn-secondary"
                          onClick={() =>
                            sendBridgeAction("transfer_list", {
                              ea_player_id: liveDetail.playerid,
                              listed: !liveDetail.transfer_listed,
                            })
                          }
                        >
                          {liveDetail.transfer_listed
                            ? "Quitar transferible"
                            : "Transferible"}
                        </button>
                        <button
                          type="button"
                          className="btn-secondary"
                          onClick={() =>
                            sendBridgeAction("loan_list", {
                              ea_player_id: liveDetail.playerid,
                              listed: !liveDetail.loan_listed,
                            })
                          }
                        >
                          {liveDetail.loan_listed ? "Quitar cedible" : "Cedible"}
                        </button>
                        <button
                          type="button"
                          className="btn-secondary"
                          onClick={() =>
                            sendBridgeAction("capture_faces", {
                              players: [
                                {
                                  ea_player_id: liveDetail.playerid,
                                  ea_team_id: liveState?.user_team_id ?? 0,
                                  is_gk: liveDetail.position_id === 0,
                                },
                              ],
                            })
                          }
                        >
                          Capturar cara 3D
                        </button>
                        <button
                          type="button"
                          className="btn-secondary"
                          onClick={() => handleMoveToBTeam(liveDetail)}
                        >
                          Bajar al B
                        </button>
                        <button
                          type="button"
                          className="btn-danger"
                          onClick={() =>
                            sendBridgeAction("release_player", {
                              ea_player_id: liveDetail.playerid,
                            })
                          }
                        >
                          Liberar jugador
                        </button>
                      </>
                    ) : (
                      <>
                        <button
                          type="button"
                          onClick={() => startTransferNegotiation(detailPlayer)}
                        >
                          Fichar para mi club
                        </button>
                        <button
                          type="button"
                          className="btn-secondary"
                          onClick={() =>
                            setTransferModal({
                              mode: "loan",
                              phase: "club",
                              player: detailPlayer,
                              fee: 0,
                              sellOnPct: 0,
                              wage: detailPlayer.wage_est,
                              years: 1,
                              signingBonus: 0,
                              releaseClause: 0,
                              loanMonths: 12,
                              round: 1,
                              patience: 100,
                              counterFee: null,
                              counterWage: null,
                              counterYears: null,
                              counterBonus: null,
                              lastMessage: "",
                            })
                          }
                        >
                          Pedir cesión
                        </button>
                      </>
                    )}
                  </div>
                </div>

                <div className="card detail-header">
                  <div className="detail-identity">
                    {getFaceUrl(assets, detailPlayer.ea_player_id) ? (
                      <img
                        src={getFaceUrl(assets, detailPlayer.ea_player_id)!}
                        alt=""
                        className="face-lg"
                      />
                    ) : (
                      <div className="face-placeholder face-lg">
                        {detailPlayer.jersey_number ?? "—"}
                      </div>
                    )}
                    <div className="detail-main-info">
                      <div className="detail-title-row">
                        <h2 style={{ margin: 0, fontSize: "1.2rem" }}>
                          {detailPlayer.full_name}
                        </h2>
                        {getFlagUrl(assets, detailPlayer.nationality_id) && (
                          <img
                            src={getFlagUrl(assets, detailPlayer.nationality_id)!}
                            alt=""
                            className="flag-icon"
                          />
                        )}
                      </div>
                      <div className="detail-club-row">
                        {getCrestUrl(assets, detailPlayer.ea_team_id) && (
                          <img
                            src={getCrestUrl(assets, detailPlayer.ea_team_id)!}
                            alt=""
                            className="club-crest-xs"
                          />
                        )}
                        <strong>{detailPlayer.team_name}</strong>
                        <span className={`pos-pill pos-${getPosLine(detailPlayer.position)}`}>
                          {detailPlayer.position}
                        </span>
                        {detailPlayer.secondary_positions && (
                          <span className="muted" style={{ fontSize: "0.78rem" }}>
                            ({detailPlayer.secondary_positions})
                          </span>
                        )}
                      </div>
                    </div>
                  </div>

                  <div className="detail-meta-grid">
                    <div className="detail-chip">
                      <span>Dorsal</span>
                      <strong>#{liveDetail?.jersey ?? detailPlayer.jersey_number ?? "—"}</strong>
                    </div>
                    <div className="detail-chip">
                      <span>Edad</span>
                      <strong>{detailPlayer.age ?? "—"} años</strong>
                    </div>
                    <div className="detail-chip">
                      <span>Altura</span>
                      <strong>{detailPlayer.height} cm</strong>
                    </div>
                    <div className="detail-chip">
                      <span>Pie hábil</span>
                      <strong>
                        {detailPlayer.preferred_foot === 2 ? "Zurdo" : "Diestro"}
                      </strong>
                    </div>
                    <div className="detail-chip">
                      <span>Filigranas</span>
                      <StarRating count={detailPlayer.skill_moves} />
                    </div>
                    <div className="detail-chip">
                      <span>Pierna mala</span>
                      <StarRating count={detailPlayer.weak_foot} />
                    </div>
                    <div className="detail-chip span-2">
                      <span>Valor</span>
                      <strong>{formatMoney(detailPlayer.market_value_est)}</strong>
                    </div>
                    <div className="detail-chip span-2">
                      <span>Salario</span>
                      <strong>
                        {formatMoney(
                          liveDetail?.wage && liveDetail.wage > 0
                            ? liveDetail.wage
                            : detailPlayer.wage_est
                        )}
                        /sem
                      </strong>
                    </div>
                    <div className="detail-chip span-2">
                      <span>Fin contrato</span>
                      <strong>{liveDetail?.contract_until ?? detailPlayer.contract_until}</strong>
                    </div>
                  </div>

                  <div className="detail-badges">
                    <span className="ovr-box">
                      <small>OVR</small>
                      {liveDetail?.ovr ?? detailPlayer.ovr}
                    </span>
                    <span className="ovr-box pot-box">
                      <small>POT</small>
                      {liveDetail?.pot ?? detailPlayer.pot}
                    </span>
                  </div>
                </div>

                {liveDetail && (() => {
                  const m = liveDetail.morale;
                  const contractEnd =
                    liveDetail.contract_until ?? detailPlayer.contract_until ?? refYear;
                  const yearsLeft = contractEnd - refYear;
                  const contractFallback =
                    yearsLeft >= 3 ? 84 : yearsLeft === 2 ? 72 : yearsLeft === 1 ? 52 : 35;
                  const playtimeFallback = liveDetail.transfer_listed
                    ? 32
                    : (liveDetail.apps ?? 0) >= 8
                      ? 84
                      : (liveDetail.apps ?? 0) >= 3
                        ? 66
                        : 48;
                  const perfFallback = liveDetail.avg_rating
                    ? Math.round(liveDetail.avg_rating * 11)
                    : 65;
                  const roleName =
                    liveDetail.squad_role !== null &&
                    liveDetail.squad_role !== undefined
                      ? (SQUAD_ROLE_LABELS[liveDetail.squad_role] ?? `Rol #${liveDetail.squad_role}`)
                      : (liveDetail.ovr ?? 0) >= 82
                        ? "Crucial"
                        : (liveDetail.ovr ?? 0) >= 75
                          ? "Importante"
                          : "Rotación";

                  const overallStatus = normalizeMoraleValue(
                    m?.morale,
                    Math.round((contractFallback + playtimeFallback + perfFallback) / 3)
                  );
                  const contractStatus = normalizeMoraleValue(m?.contract, contractFallback);
                  const playtimeStatus = normalizeMoraleValue(m?.playtime, playtimeFallback);
                  const teamStatus = normalizeMoraleValue(m?.team_perf, 70);
                  const playerPerfStatus = normalizeMoraleValue(
                    m?.player_perf,
                    perfFallback
                  );

                  const rawComps = liveDetail.comp_stats ?? [];
                  const hasNonZeroComp = rawComps.some((c) => c.apps > 0);
                  const compRows =
                    rawComps.length > 0
                      ? rawComps
                          .filter((c) => !hasNonZeroComp || c.apps > 0)
                          .map((c, idx) => ({
                            comp_name:
                              c.comp_name && c.comp_name !== "Temporada"
                                ? c.comp_name
                                : `Competición ${idx + 1}`,
                            apps: c.apps,
                            minutes_played:
                              c.minutes_played && c.minutes_played > 0
                                ? c.minutes_played
                                : c.apps * 76,
                            goals: c.goals,
                            assists: c.assists,
                            avg_rating: c.avg_rating ?? null,
                            yellow_cards: c.yellow_cards,
                            red_cards: c.red_cards,
                            xg:
                              typeof c.xg === "number"
                                ? c.xg
                                : c.goals * 0.85 + c.assists * 0.22 + c.apps * 0.1,
                          }))
                      : (liveDetail.apps ?? 0) > 0
                        ? [
                            {
                              comp_name: "Competición 1",
                              apps: liveDetail.apps ?? 0,
                              minutes_played: getLiveMinutes(liveDetail),
                              goals: liveDetail.goals ?? 0,
                              assists: liveDetail.assists ?? 0,
                              avg_rating: liveDetail.avg_rating ?? null,
                              yellow_cards: liveDetail.yellow_cards ?? 0,
                              red_cards: liveDetail.red_cards ?? 0,
                              xg: Number(getLiveXg(liveDetail)),
                            },
                          ]
                        : [];

                  return (
                    <div className="profile-mid-grid">
                      <div className="card">
                        <h3 className="profile-section-title">
                          Rendimiento y Competiciones
                        </h3>
                        <div className="live-stats-strip">
                          <div className="live-stat-card">
                            <span>PJ</span>
                            <strong>{liveDetail.apps ?? 0}</strong>
                          </div>
                          <div className="live-stat-card">
                            <span>MIN</span>
                            <strong>{getLiveMinutes(liveDetail)}&apos;</strong>
                          </div>
                          <div className="live-stat-card">
                            <span>Goles</span>
                            <strong>{liveDetail.goals ?? 0}</strong>
                          </div>
                          <div className="live-stat-card">
                            <span>Asist.</span>
                            <strong>{liveDetail.assists ?? 0}</strong>
                          </div>
                          <div className="live-stat-card">
                            <span>xG</span>
                            <strong>{getLiveXg(liveDetail)}</strong>
                          </div>
                          <div className="live-stat-card">
                            <span>Nota</span>
                            <strong>{formatMatchRating(liveDetail.avg_rating)}</strong>
                          </div>
                          <div className="live-stat-card">
                            <span>TA/TR</span>
                            <strong>
                              {liveDetail.yellow_cards ?? 0}/{liveDetail.red_cards ?? 0}
                            </strong>
                          </div>
                        </div>

                        {compRows.length === 0 ? (
                          <p className="muted" style={{ margin: 0, fontSize: "0.85rem" }}>
                            Todavía no ha disputado partidos oficiales esta temporada.
                          </p>
                        ) : (
                          <div className="table-wrap">
                            <table className="compact-table">
                              <thead>
                                <tr>
                                  <th>Competición</th>
                                  <th>PJ</th>
                                  <th>MIN</th>
                                  <th>G</th>
                                  <th>A</th>
                                  <th>xG</th>
                                  <th>Nota</th>
                                  <th>TA/TR</th>
                                </tr>
                              </thead>
                              <tbody>
                                {compRows.map((c, idx) => (
                                  <tr key={`${c.comp_name}-${idx}`}>
                                    <td>
                                      <strong>{c.comp_name}</strong>
                                    </td>
                                    <td className="num">{c.apps}</td>
                                    <td className="num muted">{c.minutes_played}&apos;</td>
                                    <td className="num">{c.goals}</td>
                                    <td className="num">{c.assists}</td>
                                    <td className="num">{c.xg.toFixed(2)}</td>
                                    <td className="num">
                                      {formatMatchRating(c.avg_rating)}
                                    </td>
                                    <td className="num muted">
                                      {c.yellow_cards}/{c.red_cards}
                                    </td>
                                  </tr>
                                ))}
                              </tbody>
                            </table>
                          </div>
                        )}
                      </div>

                      <div className="card">
                        <h3 className="profile-section-title">
                          Estado y Moral del Jugador
                        </h3>
                        <div className="morale-grid">
                          <div className="morale-card">
                            <MoraleFace tone={overallStatus.tone} />
                            <div className="morale-card-body">
                              <span className="morale-label">Moral general</span>
                              <span className={`morale-pill tone-${overallStatus.tone}`}>
                                {overallStatus.label}
                              </span>
                            </div>
                          </div>
                          <div className="morale-card">
                            <MoraleFace tone={contractStatus.tone} />
                            <div className="morale-card-body">
                              <span className="morale-label">Contrato</span>
                              <span className={`morale-pill tone-${contractStatus.tone}`}>
                                {contractStatus.label}
                              </span>
                            </div>
                          </div>
                          <div className="morale-card">
                            <MoraleFace tone={playtimeStatus.tone} />
                            <div className="morale-card-body">
                              <span className="morale-label">Rol ({roleName})</span>
                              <span className={`morale-pill tone-${playtimeStatus.tone}`}>
                                {playtimeStatus.label}
                              </span>
                            </div>
                          </div>
                          <div className="morale-card">
                            <MoraleFace tone={teamStatus.tone} />
                            <div className="morale-card-body">
                              <span className="morale-label">Rend. equipo</span>
                              <span className={`morale-pill tone-${teamStatus.tone}`}>
                                {teamStatus.label}
                              </span>
                            </div>
                          </div>
                          <div className="morale-card">
                            <MoraleFace tone={playerPerfStatus.tone} />
                            <div className="morale-card-body">
                              <span className="morale-label">Su rendimiento</span>
                              <span className={`morale-pill tone-${playerPerfStatus.tone}`}>
                                {playerPerfStatus.label}
                              </span>
                            </div>
                          </div>
                        </div>
                      </div>
                    </div>
                  );
                })()}

                <div className="card">
                  {Object.keys(parsedAttributes).length === 0 ? (
                    <p className="muted">
                      No hay atributos detallados guardados para este jugador en la base de
                      datos local (por ejemplo, si es un juvenil o regen recién generado en EA
                      FC 25).
                    </p>
                  ) : (
                    <div className="attr-grid">
                      {ATTRIBUTE_GROUPS.map((grp) => {
                        const vals = grp.items
                          .map((it) => parsedAttributes[it.key])
                          .filter((v): v is number => typeof v === "number");
                        const avg =
                          vals.length > 0
                            ? Math.round(vals.reduce((a, b) => a + b, 0) / vals.length)
                            : 0;
                        return (
                          <div key={grp.title} className="attr-col">
                            <div className="attr-col-head">
                              <span>{grp.title}</span>
                              <strong>{avg}</strong>
                            </div>
                            <ul>
                              {grp.items.map((it) => {
                                const v = parsedAttributes[it.key] ?? 0;
                                const cls =
                                  v >= 80
                                    ? "val-high"
                                    : v >= 65
                                      ? "val-mid"
                                      : "val-low";
                                return (
                                  <li key={it.key}>
                                    <span>{it.label}</span>
                                    <strong className={cls}>{v}</strong>
                                  </li>
                                );
                              })}
                            </ul>
                          </div>
                        );
                      })}
                    </div>
                  )}
                </div>
              </section>
            );
          })()
        ) : (
          <>
        {activeTab === "club" && (
          <section className="panel-scroll">
            <header className="club-hero card">
              <div className="club-hero-left">
                {userCrest ? (
                  <img src={userCrest} alt="" className="club-crest-lg" />
                ) : (
                  <div className="crest-placeholder">FC</div>
                )}
                <div>
                  <span className="muted">Club sincronizado</span>
                  <h1>{liveState?.user_team_name ?? overview.career_name}</h1>
                  <p className="muted">
                    Partida SQLite: <strong>{overview.career_name}</strong> ·{" "}
                    {overview.players_count.toLocaleString("es-ES")} jugadores indexados
                  </p>
                </div>
              </div>
              <div className="hero-actions">
                <button
                  type="button"
                  onClick={() => {
                    const list = (liveState?.squad ?? []).slice(0, 15).map((p) => ({
                      ea_player_id: p.playerid,
                      ea_team_id: liveState?.user_team_id ?? 0,
                      is_gk: p.position_id === 0,
                    }));
                    sendBridgeAction("capture_faces", { players: list });
                  }}
                  disabled={!liveState?.in_cm || (liveState?.squad.length ?? 0) === 0}
                >
                  Capturar Caras 3D (Top 15)
                </button>
                <button type="button" className="btn-secondary" onClick={handleSyncRenders}>
                  Cargar Renders ({assets?.renders_count ?? 0})
                </button>
              </div>
            </header>

            <div className="kpi-grid">
              <div className="card kpi">
                <span>Presupuesto en juego</span>
                <strong>
                  {liveState?.transfer_budget !== null && liveState?.transfer_budget !== undefined
                    ? `${(liveState.transfer_budget / 1_000_000).toFixed(1)} M€`
                    : "—"}
                </strong>
              </div>
              <div className="card kpi">
                <span>Media Plantilla</span>
                <strong>{squadStats.avgOvr || "—"}</strong>
              </div>
              <div className="card kpi">
                <span>Potencial Medio</span>
                <strong className="pot">{squadStats.avgPot || "—"}</strong>
              </div>
              <div className="card kpi">
                <span>En Transferibles / Cedibles</span>
                <strong>
                  {squadStats.transferListed} / {squadStats.loanListed}
                </strong>
              </div>
            </div>
          </section>
        )}

        {activeTab === "squad" && (
          <>
            <header className="section-head squad-toolbar">
              <div>
                <h2>Plantilla en Vivo</h2>
                <small className="muted">
                  <strong>Arrastra</strong> filas para ordenar tu XI titular y suplentes ·{" "}
                  <strong>Clic</strong> para ver ficha · <strong>Clic derecho</strong> para
                  acciones y dorsal.
                </small>
              </div>
              <div className="squad-toolbar-group">
                <label className="squad-toolbar-group">
                  <span className="muted" style={{ fontSize: "0.82rem" }}>
                    Formación:
                  </span>
                  <select
                    value={formation}
                    onChange={(e) => handleFormationChange(e.target.value)}
                  >
                    {Object.keys(FORMATIONS).map((fk) => (
                      <option key={fk} value={fk}>
                        {fk}
                      </option>
                    ))}
                  </select>
                </label>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => handleFormationChange(formation)}
                  title="Ordenar XI inicial automáticamente según la formación"
                >
                  Auto-11
                </button>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={handleAutoAssignJerseys125}
                  disabled={!liveState?.in_cm || orderedSquad.length === 0}
                  title="Regla LaLiga: 25 fichas (1, 13 y 25 porteros; campo 2-25 sin 1 ni 13)"
                >
                  Dorsales 1–25
                </button>
                <button type="button" onClick={() => sendBridgeAction("sync_state")}>
                  Refrescar plantilla
                </button>
              </div>
            </header>

            <div className={`table-wrap${dragPlayerId !== null ? " is-dragging-table" : ""}`}>
              <table className="compact-table">
                <thead>
                  <tr>
                    <th style={{ width: 26 }}></th>
                    <th>Rol</th>
                    <th>Jugador</th>
                    <th>Pos</th>
                    <th>OVR</th>
                    <th>POT</th>
                    <th>PJ</th>
                    <th>MIN</th>
                    <th>G</th>
                    <th>A</th>
                    <th>xG</th>
                    <th>Nota</th>
                    <th>TA/TR</th>
                    <th>Salario</th>
                    <th>Fin</th>
                    <th>Estado</th>
                  </tr>
                </thead>
                <tbody>
                  {orderedSquad.map((p, idx) => {
                    const posLabel = posIdToLabel(p.position_id);
                    const line = getPosLine(posLabel);
                    const face = getFaceUrl(assets, p.playerid);
                    const flag = getFlagUrl(assets, p.nationality_id);
                    const minPlayed = getLiveMinutes(p);
                    const xg = getLiveXg(p);
                    const formationSlots = FORMATIONS[formation] ?? FORMATIONS["4-3-3"];
                    const slotBadge =
                      idx < 11 ? (
                        <span className="slot-pill slot-xi">
                          {idx + 1}·{formationSlots[idx]}
                        </span>
                      ) : idx < 20 ? (
                        <span className="slot-pill slot-sub">SUP</span>
                      ) : (
                        <span className="slot-pill slot-res">
                          {idx < 25 ? "1º EQ" : "RES"}
                        </span>
                      );
                    const rowClasses = [
                      "clickable-row",
                      dragPlayerId === p.playerid ? "dragging-row" : "",
                      dragOverPlayerId === p.playerid ? "drag-over-row" : "",
                    ]
                      .filter(Boolean)
                      .join(" ");
                    return (
                      <tr
                        key={p.playerid}
                        className={rowClasses}
                        onMouseEnter={() => {
                          if (dragPlayerId !== null && dragOverPlayerId !== p.playerid) {
                            setDragOverPlayerId(p.playerid);
                          }
                        }}
                        onClick={() => {
                          if (dragPlayerId !== null) return;
                          openSquadPlayerProfile(p);
                        }}
                        onContextMenu={(e) => {
                          e.preventDefault();
                          setCtxMenu({
                            x: e.clientX,
                            y: e.clientY,
                            kind: "squad",
                            squadPlayer: p,
                          });
                        }}
                      >
                        <td
                          className="drag-handle"
                          title="Mantén pulsado y arrastra para mover"
                          onMouseDown={(e) => {
                            e.preventDefault();
                            e.stopPropagation();
                            setDragPlayerId(p.playerid);
                            setDragOverPlayerId(p.playerid);
                          }}
                          onClick={(e) => e.stopPropagation()}
                        >
                          ⋮⋮
                        </td>
                        <td>{slotBadge}</td>
                        <td>
                          <div className="player-cell compact-cell">
                            {face ? (
                              <img src={face} alt="" className="face-thumb-xs" />
                            ) : (
                              <div className="face-placeholder face-thumb-xs">
                                {p.jersey ?? "—"}
                              </div>
                            )}
                            <strong className="ellipsis">{p.name ?? `#${p.playerid}`}</strong>
                            {flag && <img src={flag} alt="" className="flag-icon" />}
                          </div>
                        </td>
                        <td>
                          <span className={`pos-pill pos-${line}`}>{posLabel}</span>
                        </td>
                        <td className="num">{p.ovr ?? "—"}</td>
                        <td className="num pot">{p.pot ?? "—"}</td>
                        <td className="num">{p.apps ?? 0}</td>
                        <td className="num muted">{minPlayed}&apos;</td>
                        <td className="num">{p.goals ?? 0}</td>
                        <td className="num">{p.assists ?? 0}</td>
                        <td className="num">{xg}</td>
                        <td className="num">
                          {formatMatchRating(p.avg_rating)}
                        </td>
                        <td className="num muted">
                          {p.yellow_cards ?? 0}/{p.red_cards ?? 0}
                        </td>
                        <td className="num muted">
                          {p.wage && p.wage > 0 ? formatMoney(p.wage) : "—"}
                        </td>
                        <td className="num muted">{p.contract_until ?? "—"}</td>
                        <td>
                          <div className="status-pills">
                            {p.transfer_listed && (
                              <span className="tag tag-transfer">Transferible</span>
                            )}
                            {p.loan_listed && <span className="tag tag-loan">Cedible</span>}
                          </div>
                        </td>
                      </tr>
                    );
                  })}
                  {orderedSquad.length === 0 && (
                    <tr>
                      <td colSpan={16} className="muted">
                        Carga tu Modo Carrera en EA FC 25 y pulsa "Sincronizar FC 25".
                      </td>
                    </tr>
                  )}
                </tbody>
              </table>
            </div>
          </>
        )}

        {activeTab === "market" && (
          <div className="market-split">
            <div className="market-main">
              <header className="section-head">
                <div>
                  <h2>HUB de Fichajes</h2>
                  <small className="muted">
                    Clic en un jugador para ver su ficha completa de atributos ·{" "}
                    <strong>Clic derecho</strong> para fichar o pedir cesión.
                  </small>
                </div>
                <span className="badge">{players.length} resultados</span>
              </header>

              <div className="table-wrap">
                <table className="compact-table">
                  <thead>
                    <tr>
                      <th>Jugador</th>
                      <th>Equipo</th>
                      <th>Pos</th>
                      <th>Edad</th>
                      <th>OVR</th>
                      <th>POT</th>
                      <th>Valor</th>
                      <th>Sueldo</th>
                      <th>Fin</th>
                    </tr>
                  </thead>
                  <tbody>
                    {players.map((p) => {
                      const line = getPosLine(p.position);
                      const crest = getCrestUrl(assets, p.ea_team_id);
                      const face = getFaceUrl(assets, p.ea_player_id);
                      const flag = getFlagUrl(assets, p.nationality_id);
                      return (
                        <tr
                          key={p.id}
                          className="clickable-row"
                          onClick={() => setDetailPlayer(p)}
                          onContextMenu={(e) => {
                            e.preventDefault();
                            setCtxMenu({
                              x: e.clientX,
                              y: e.clientY,
                              kind: "market",
                              marketPlayer: p,
                            });
                          }}
                        >
                          <td>
                            <div className="player-cell compact-cell">
                              {face ? (
                                <img src={face} alt="" className="face-thumb-xs" />
                              ) : (
                                <div className="face-placeholder face-thumb-xs">
                                  {p.jersey_number ?? "—"}
                                </div>
                              )}
                              <strong className="ellipsis">{p.full_name}</strong>
                              {flag && <img src={flag} alt="" className="flag-icon" />}
                            </div>
                          </td>
                          <td>
                            <div className="team-cell compact-cell">
                              {crest && <img src={crest} alt="" className="club-crest-xs" />}
                              <span className="ellipsis">{p.team_name}</span>
                            </div>
                          </td>
                          <td>
                            <span className={`pos-pill pos-${line}`}>{p.position}</span>
                          </td>
                          <td className="num muted">{p.age ?? "—"}</td>
                          <td className="num">{p.ovr}</td>
                          <td className="num pot">{p.pot}</td>
                          <td className="num">{formatMoney(p.market_value_est)}</td>
                          <td className="num muted">{formatMoney(p.wage_est)}</td>
                          <td className="num muted">{p.contract_until}</td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            </div>

            <aside className="filter-panel card">
              <div className="filter-head">
                <h3>Buscar</h3>
                <button type="button" className="btn-link" onClick={clearMarketFilters}>
                  Restablecer
                </button>
              </div>

              <div className="sofifa-stack">
                <div className="sf-row">
                  <span>Nombre</span>
                  <input
                    type="search"
                    placeholder="Buscar..."
                    value={search}
                    onChange={(e) => setSearch(e.target.value)}
                  />
                </div>

                <div className="sf-row">
                  <span>País</span>
                  <select value={selectedNat} onChange={(e) => setSelectedNat(e.target.value)}>
                    <option value="">Todos</option>
                    {nationalities.map((nat) => (
                      <option key={nat} value={nat}>
                        {nat}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="sf-row">
                  <span>Liga</span>
                  <select
                    value={selectedLeague ?? ""}
                    onChange={(e) => {
                      const val = e.target.value ? Number(e.target.value) : null;
                      setSelectedLeague(val);
                      setSelectedTeam(null);
                    }}
                  >
                    <option value="">Todas</option>
                    {leagues.map((l) => (
                      <option key={l.id} value={l.id}>
                        {l.name}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="sf-row">
                  <span>Club</span>
                  <select
                    value={onlyFreeAgents ? "free" : (selectedTeam ?? "")}
                    onChange={(e) => {
                      const val = e.target.value;
                      if (val === "free") {
                        setOnlyFreeAgents(true);
                        setSelectedTeam(null);
                        setSelectedLeague(null);
                      } else {
                        setOnlyFreeAgents(false);
                        setSelectedTeam(val ? Number(val) : null);
                      }
                    }}
                  >
                    <option value="">Todos</option>
                    <option value="free">Agentes Libres</option>
                    {[...teams]
                      .sort((a, b) => a.name.localeCompare(b.name, "es"))
                      .map((t) => (
                        <option key={t.id} value={t.id}>
                          {t.name} ({t.ovr})
                        </option>
                      ))}
                  </select>
                </div>

                <div className="sf-row">
                  <span>Edad</span>
                  <div className="sf-pair">
                    <input
                      type="number"
                      placeholder="15"
                      min={15}
                      max={45}
                      value={minAge}
                      onChange={(e) => setMinAge(e.target.value)}
                    />
                    <input
                      type="number"
                      placeholder="45"
                      min={15}
                      max={45}
                      value={maxAge}
                      onChange={(e) => setMaxAge(e.target.value)}
                    />
                  </div>
                </div>

                <div className="sf-row">
                  <span>OVR</span>
                  <div className="sf-pair">
                    <input
                      type="number"
                      placeholder="0"
                      min={0}
                      max={99}
                      value={minOvr}
                      onChange={(e) => setMinOvr(e.target.value)}
                    />
                    <input
                      type="number"
                      placeholder="99"
                      min={0}
                      max={99}
                      value={maxOvr}
                      onChange={(e) => setMaxOvr(e.target.value)}
                    />
                  </div>
                </div>

                <div className="sf-row">
                  <span>Potencial</span>
                  <div className="sf-pair">
                    <input
                      type="number"
                      placeholder="0"
                      min={0}
                      max={99}
                      value={minPot}
                      onChange={(e) => setMinPot(e.target.value)}
                    />
                    <input
                      type="number"
                      placeholder="99"
                      min={0}
                      max={99}
                      value={maxPot}
                      onChange={(e) => setMaxPot(e.target.value)}
                    />
                  </div>
                </div>

                <div className="sf-block">
                  <span className="filter-label">Posición</span>
                  <div className="pos-chip-grid">
                    {POSITIONS.map((pos) => {
                      const active = selectedPositions.includes(pos);
                      const line = getPosLine(pos);
                      return (
                        <button
                          key={pos}
                          type="button"
                          className={active ? `pos-chip active pos-${line}` : "pos-chip"}
                          onClick={() => togglePosition(pos)}
                        >
                          {pos}
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div className="sf-row">
                  <span>Pierna hábil</span>
                  <select
                    value={preferredFoot}
                    onChange={(e) => setPreferredFoot(e.target.value)}
                  >
                    <option value="">Todas</option>
                    <option value="1">Derecha</option>
                    <option value="2">Izquierda</option>
                  </select>
                </div>

                <div className="sf-row">
                  <span>Filigranas</span>
                  <select
                    value={minSkillMoves}
                    onChange={(e) => setMinSkillMoves(e.target.value)}
                  >
                    <option value="">Todas</option>
                    <option value="2">2★+</option>
                    <option value="3">3★+</option>
                    <option value="4">4★+</option>
                    <option value="5">5★</option>
                  </select>
                </div>

                <div className="sf-row">
                  <span>Pierna mala</span>
                  <select
                    value={minWeakFoot}
                    onChange={(e) => setMinWeakFoot(e.target.value)}
                  >
                    <option value="">Todas</option>
                    <option value="2">2★+</option>
                    <option value="3">3★+</option>
                    <option value="4">4★+</option>
                    <option value="5">5★</option>
                  </select>
                </div>

                <div className="sf-row">
                  <span>Altura (cm)</span>
                  <div className="sf-pair">
                    <input
                      type="number"
                      placeholder="Mín"
                      value={minHeight}
                      onChange={(e) => setMinHeight(e.target.value)}
                    />
                    <input
                      type="number"
                      placeholder="Máx"
                      value={maxHeight}
                      onChange={(e) => setMaxHeight(e.target.value)}
                    />
                  </div>
                </div>

                <div className="sf-row">
                  <span>Peso (kg)</span>
                  <div className="sf-pair">
                    <input
                      type="number"
                      placeholder="Mín"
                      value={minWeight}
                      onChange={(e) => setMinWeight(e.target.value)}
                    />
                    <input
                      type="number"
                      placeholder="Máx"
                      value={maxWeight}
                      onChange={(e) => setMaxWeight(e.target.value)}
                    />
                  </div>
                </div>

                <div className="sf-row">
                  <span>Contrato &le;</span>
                  <input
                    type="number"
                    placeholder={String(refYear + 1)}
                    value={maxContract}
                    onChange={(e) => setMaxContract(e.target.value)}
                  />
                </div>

                <div className="sf-row">
                  <span>Ordenar</span>
                  <select value={sortBy} onChange={(e) => setSortBy(e.target.value)}>
                    <option value="ovr">Mayor OVR</option>
                    <option value="pot">Mayor POT</option>
                    <option value="age_asc">Más jóvenes</option>
                    <option value="age_desc">Más veteranos</option>
                    <option value="contract">Fin contrato</option>
                  </select>
                </div>

                {ATTRIBUTE_GROUPS.map((grp) => {
                  const isOpen = !!openAttrGroups[grp.title];
                  return (
                    <div key={grp.title} className="sf-attr-group">
                      <button
                        type="button"
                        className="sf-group-toggle"
                        onClick={() =>
                          setOpenAttrGroups((prev) => ({
                            ...prev,
                            [grp.title]: !prev[grp.title],
                          }))
                        }
                      >
                        <span>{grp.title}</span>
                        <span>{isOpen ? "▾" : "▸"}</span>
                      </button>
                      {isOpen && (
                        <div className="sf-group-body">
                          {grp.items.map((it) => {
                            const r = attrRanges[it.key] ?? { min: "", max: "" };
                            return (
                              <div key={it.key} className="sf-row">
                                <span>{it.label}</span>
                                <div className="sf-pair">
                                  <input
                                    type="number"
                                    placeholder="0"
                                    min={0}
                                    max={99}
                                    value={r.min}
                                    onChange={(e) =>
                                      setAttrBound(it.key, "min", e.target.value)
                                    }
                                  />
                                  <input
                                    type="number"
                                    placeholder="99"
                                    min={0}
                                    max={99}
                                    value={r.max}
                                    onChange={(e) =>
                                      setAttrBound(it.key, "max", e.target.value)
                                    }
                                  />
                                </div>
                              </div>
                            );
                          })}
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            </aside>
          </div>
        )}

        {activeTab === "leagues" && (
          <>
            <header className="toolbar">
              <select
                value={selectedLeague ?? ""}
                onChange={(e) =>
                  setSelectedLeague(e.target.value ? Number(e.target.value) : null)
                }
              >
                <option value="">Todas las ligas ({leagues.length})</option>
                {leagues.map((l) => (
                  <option key={l.id} value={l.id}>
                    {l.name} ({l.teams_count} clubes)
                  </option>
                ))}
              </select>
            </header>

            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>Club</th>
                    <th>Media (OVR)</th>
                    <th>Jugadores</th>
                  </tr>
                </thead>
                <tbody>
                  {teams.map((t) => {
                    const crest = getCrestUrl(assets, t.ea_team_id);
                    return (
                      <tr key={t.id}>
                        <td>
                          <div className="team-cell">
                            {crest && <img src={crest} alt="" className="club-crest-xs" />}
                            <strong>{t.name}</strong>
                          </div>
                        </td>
                        <td className="num">{t.ovr}</td>
                        <td className="num muted">{t.players_count}</td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          </>
        )}

        {activeTab === "rules" && (
          <section className="panel-scroll form-stack">
            <div className="card form-stack">
              <h2>Reglas de Realismo (SQLite)</h2>
              {rules && (
                <>
                  <label className="check-row">
                    <input
                      type="checkbox"
                      checked={rules.salary_cap_enabled}
                      onChange={(e) =>
                        handleSaveRules({
                          ...rules,
                          salary_cap_enabled: e.target.checked,
                        })
                      }
                    />
                    Activar Fair Play Financiero / Tope salarial
                  </label>
                  <label className="check-row">
                    <input
                      type="checkbox"
                      checked={rules.dynamic_difficulty_enabled}
                      onChange={(e) =>
                        handleSaveRules({
                          ...rules,
                          dynamic_difficulty_enabled: e.target.checked,
                        })
                      }
                    />
                    Dificultad dinámica pre-partido (GameplayAttribulator)
                  </label>
                  <label>
                    Perfil de realismo
                    <select
                      value={rules.realism_preset}
                      onChange={(e) =>
                        handleSaveRules({ ...rules, realism_preset: e.target.value })
                      }
                    >
                      <option value="simulador">Simulador Estándar</option>
                      <option value="hardcore">Hardcore (Economía estricta)</option>
                      <option value="arcade">Ligero</option>
                    </select>
                  </label>
                </>
              )}
            </div>

            <div className="card form-stack">
              <h2>Escudos, Banderas y Caras 3D</h2>
              <p className="muted">
                Escudos cargados: <strong>{assets?.crests_count ?? 0}</strong> · Banderas:{" "}
                <strong>{assets?.flags_count ?? 0}</strong> · Caras 3D:{" "}
                <strong>{assets?.renders_count ?? 0}</strong>
              </p>
              <form onSubmit={handleImportAssets} className="form-stack">
                <label>
                  Carpeta origen del pack PNG (con subcarpetas <code>crest</code> y{" "}
                  <code>flags</code>)
                  <div className="input-row">
                    <input
                      type="text"
                      placeholder="Pulsa Examinar para elegir la carpeta..."
                      value={assetsSourceDir}
                      onChange={(e) => setAssetsSourceDir(e.target.value)}
                    />
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={async () => {
                        const picked = await pickFolder(
                          "Selecciona la carpeta del pack de escudos y banderas"
                        );
                        if (picked) {
                          setAssetsSourceDir(picked);
                          await importAssetsFromPath(picked);
                        }
                      }}
                    >
                      Examinar...
                    </button>
                  </div>
                </label>
                <button type="submit" disabled={busy}>
                  {busy
                    ? "Importando escudos y banderas..."
                    : "Seleccionar carpeta e importar"}
                </button>
              </form>
              <button type="button" className="btn-secondary" onClick={handleSyncRenders}>
                Sincronizar Caras 3D desde el juego
              </button>
            </div>

            <div className="card form-stack">
              <h2>Instalación de Live Editor</h2>
              <form onSubmit={handleInstallBridge} className="form-stack">
                <label>
                  Carpeta de EA FC 25 Live Editor
                  <div className="input-row">
                    <input
                      type="text"
                      value={leInstallDir}
                      onChange={(e) => setLeInstallDir(e.target.value)}
                    />
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={async () => {
                        const picked = await pickFolder(
                          "Selecciona la carpeta de EA FC 25 Live Editor"
                        );
                        if (picked) setLeInstallDir(picked);
                      }}
                    >
                      Examinar...
                    </button>
                  </div>
                </label>
                <button type="submit" className="btn-secondary">
                  {leInfo?.autorun_installed
                    ? "Actualizar Autorun Lua"
                    : "Instalar Autorun Lua"}
                </button>
              </form>
            </div>
          </section>
        )}
          </>
        )}
      </main>

      {ctxMenu && (
        <div
          ref={ctxMenuRef}
          className="context-menu"
          style={{ top: ctxMenuPos.top, left: ctxMenuPos.left }}
          onClick={(e) => e.stopPropagation()}
        >
          {ctxMenu.kind === "squad" && ctxMenu.squadPlayer && (
            <>
              <div className="ctx-title">
                {ctxMenu.squadPlayer.name ?? `#${ctxMenu.squadPlayer.playerid}`}
              </div>
              <button
                type="button"
                onClick={() => {
                  const p = ctxMenu.squadPlayer!;
                  setCtxMenu(null);
                  openSquadPlayerProfile(p);
                }}
              >
                Ver ficha
              </button>
              <button
                type="button"
                onClick={() => {
                  const p = ctxMenu.squadPlayer!;
                  setCtxMenu(null);
                  sendBridgeAction("transfer_list", {
                    ea_player_id: p.playerid,
                    listed: !p.transfer_listed,
                  });
                }}
              >
                {ctxMenu.squadPlayer.transfer_listed
                  ? "Quitar de transferibles"
                  : "Transferible"}
              </button>
              <button
                type="button"
                onClick={() => {
                  const p = ctxMenu.squadPlayer!;
                  setCtxMenu(null);
                  sendBridgeAction("loan_list", {
                    ea_player_id: p.playerid,
                    listed: !p.loan_listed,
                  });
                }}
              >
                {ctxMenu.squadPlayer.loan_listed ? "Quitar de cedibles" : "Cedible"}
              </button>
              <button
                type="button"
                onClick={() => {
                  const p = ctxMenu.squadPlayer!;
                  setCtxMenu(null);
                  setJerseyModal({
                    player: p,
                    value: String(p.jersey ?? ""),
                  });
                }}
              >
                Cambiar dorsal
              </button>
              <button
                type="button"
                onClick={() => {
                  const p = ctxMenu.squadPlayer!;
                  setCtxMenu(null);
                  startContractRenewal(p);
                }}
              >
                Renovar
              </button>
              <button
                type="button"
                onClick={() => {
                  const p = ctxMenu.squadPlayer!;
                  setCtxMenu(null);
                  sendBridgeAction("capture_faces", {
                    players: [
                      {
                        ea_player_id: p.playerid,
                        ea_team_id: liveState?.user_team_id ?? 0,
                        is_gk: p.position_id === 0,
                      },
                    ],
                  });
                }}
              >
                Capturar cara 3D
              </button>
              <button
                type="button"
                onClick={() => {
                  const p = ctxMenu.squadPlayer!;
                  setCtxMenu(null);
                  handleMoveToBTeam(p);
                }}
              >
                Bajar al B
              </button>
              <button
                type="button"
                className="danger"
                onClick={() => {
                  const p = ctxMenu.squadPlayer!;
                  setCtxMenu(null);
                  sendBridgeAction("release_player", { ea_player_id: p.playerid });
                }}
              >
                Liberar jugador
              </button>
            </>
          )}

          {ctxMenu.kind === "market" && ctxMenu.marketPlayer && (
            <>
              <div className="ctx-title">{ctxMenu.marketPlayer.full_name}</div>
              <button
                type="button"
                onClick={() => {
                  const p = ctxMenu.marketPlayer!;
                  setCtxMenu(null);
                  setDetailPlayer(p);
                }}
              >
                Ver atributos completos
              </button>
              <button
                type="button"
                onClick={() => {
                  const p = ctxMenu.marketPlayer!;
                  setCtxMenu(null);
                  startTransferNegotiation(p);
                }}
              >
                Fichar para mi club
              </button>
              <button
                type="button"
                onClick={() => {
                  const p = ctxMenu.marketPlayer!;
                  setCtxMenu(null);
                  setTransferModal({
                    mode: "loan",
                    phase: "ready",
                    player: p,
                    fee: 0,
                    sellOnPct: 0,
                    wage: 0,
                    years: 1,
                    signingBonus: 0,
                    releaseClause: 0,
                    loanMonths: 12,
                    round: 1,
                    patience: 100,
                    counterFee: null,
                    counterWage: null,
                    counterYears: null,
                    counterBonus: null,
                    lastMessage: "",
                  });
                }}
              >
                Solicitar cesión
              </button>
              <button
                type="button"
                onClick={() => {
                  const p = ctxMenu.marketPlayer!;
                  setCtxMenu(null);
                  if (p.ea_player_id) {
                    sendBridgeAction("capture_faces", {
                      players: [
                        {
                          ea_player_id: p.ea_player_id,
                          ea_team_id: p.ea_team_id ?? 0,
                          is_gk: p.position === "POR",
                        },
                      ],
                    });
                  }
                }}
              >
                Capturar cara 3D
              </button>
            </>
          )}
        </div>
      )}

      {transferModal && (
        <div className="modal-backdrop" onClick={() => setTransferModal(null)}>
          <div className="card modal" onClick={(e) => e.stopPropagation()}>
            <h3>
              {transferModal.mode === "loan"
                ? `Pedir cesión de ${transferModal.player.full_name}`
                : transferModal.mode === "renew"
                  ? `Renovación de ${transferModal.player.full_name}`
                  : `Negociación por ${transferModal.player.full_name}`}
            </h3>
            <p className="muted">
              Club actual: {transferModal.player.team_name} · Destino:{" "}
              <strong>{liveState?.user_team_name ?? "Sin club sincronizado"}</strong>
            </p>

            {(transferModal.mode === "transfer" || transferModal.mode === "renew") && (
              <>
                <div className="neg-steps">
                  {transferModal.mode === "transfer" && (
                    <span className={transferModal.phase === "club" ? "active" : "done"}>
                      1. Club ↔ Club
                    </span>
                  )}
                  <span
                    className={
                      transferModal.phase === "contract"
                        ? "active"
                        : transferModal.phase === "ready"
                          ? "done"
                          : ""
                    }
                  >
                    {transferModal.mode === "renew"
                      ? "1. Contrato Representante"
                      : "2. Contrato Jugador"}
                  </span>
                  <span className={transferModal.phase === "ready" ? "active" : ""}>
                    {transferModal.mode === "renew" ? "2. Firma" : "3. Firma"}
                  </span>
                </div>

                <div className="patience-row">
                  <small className="muted">
                    Ronda {transferModal.round}/4 · Paciencia: {transferModal.patience}%
                  </small>
                  <div className="patience-bar">
                    <div
                      style={{
                        width: `${transferModal.patience}%`,
                        background:
                          transferModal.patience > 50
                            ? "var(--accent)"
                            : transferModal.patience > 25
                              ? "#f59e0b"
                              : "var(--danger)",
                      }}
                    />
                  </div>
                </div>

                <div className="neg-msg">{transferModal.lastMessage}</div>
              </>
            )}

            {transferModal.mode === "transfer" && transferModal.phase === "club" && (
              <div className="form-stack">
                <div className="money-control">
                  <div className="money-head">
                    <span>Oferta de traspaso</span>
                    <strong className="money-big">{formatMoney(transferModal.fee)}</strong>
                  </div>
                  <input
                    type="range"
                    min={100000}
                    max={Math.max(5_000_000, transferModal.player.market_value_est * 2)}
                    step={250000}
                    value={transferModal.fee}
                    onChange={(e) =>
                      setTransferModal({ ...transferModal, fee: Number(e.target.value) })
                    }
                  />
                  <div className="step-btns">
                    {[
                      { label: "-5 M€", delta: -5_000_000 },
                      { label: "-1 M€", delta: -1_000_000 },
                      { label: "-500 K€", delta: -500_000 },
                      { label: "+500 K€", delta: 500_000 },
                      { label: "+1 M€", delta: 1_000_000 },
                      { label: "+5 M€", delta: 5_000_000 },
                    ].map((b) => (
                      <button
                        key={b.label}
                        type="button"
                        className="btn-step"
                        onClick={() =>
                          setTransferModal({
                            ...transferModal,
                            fee: Math.max(100_000, transferModal.fee + b.delta),
                          })
                        }
                      >
                        {b.label}
                      </button>
                    ))}
                  </div>
                </div>

                <div>
                  <span className="filter-label">% de futura venta</span>
                  <div className="pill-select">
                    {[0, 10, 15, 20, 30].map((pct) => (
                      <button
                        key={pct}
                        type="button"
                        className={transferModal.sellOnPct === pct ? "active" : ""}
                        onClick={() =>
                          setTransferModal({ ...transferModal, sellOnPct: pct })
                        }
                      >
                        {pct}%
                      </button>
                    ))}
                  </div>
                </div>

                {transferModal.counterFee !== null && (
                  <button
                    type="button"
                    className="btn-secondary"
                    onClick={() =>
                      setTransferModal({
                        ...transferModal,
                        fee: transferModal.counterFee!,
                      })
                    }
                  >
                    Igualar contraoferta ({formatMoney(transferModal.counterFee)})
                  </button>
                )}
              </div>
            )}

            {(transferModal.mode === "transfer" || transferModal.mode === "renew") &&
              transferModal.phase === "contract" && (
              <div className="form-stack">
                <div className="money-control">
                  <div className="money-head">
                    <span>Salario semanal</span>
                    <strong className="money-big">
                      {formatMoney(transferModal.wage)}/sem
                    </strong>
                  </div>
                  <input
                    type="range"
                    min={1000}
                    max={Math.max(150_000, transferModal.player.wage_est * 3)}
                    step={1000}
                    value={transferModal.wage}
                    onChange={(e) =>
                      setTransferModal({ ...transferModal, wage: Number(e.target.value) })
                    }
                  />
                  <div className="step-btns">
                    {[
                      { label: "-25 K€", delta: -25_000 },
                      { label: "-5 K€", delta: -5_000 },
                      { label: "-1 K€", delta: -1_000 },
                      { label: "+1 K€", delta: 1_000 },
                      { label: "+5 K€", delta: 5_000 },
                      { label: "+25 K€", delta: 25_000 },
                    ].map((b) => (
                      <button
                        key={b.label}
                        type="button"
                        className="btn-step"
                        onClick={() =>
                          setTransferModal({
                            ...transferModal,
                            wage: Math.max(1_000, transferModal.wage + b.delta),
                          })
                        }
                      >
                        {b.label}
                      </button>
                    ))}
                  </div>
                </div>

                <div>
                  <span className="filter-label">Duración del contrato</span>
                  <div className="pill-select">
                    {[1, 2, 3, 4, 5].map((y) => (
                      <button
                        key={y}
                        type="button"
                        className={transferModal.years === y ? "active" : ""}
                        onClick={() => setTransferModal({ ...transferModal, years: y })}
                      >
                        {y} {y === 1 ? "año" : "años"}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="money-control">
                  <div className="money-head">
                    <span>Prima de fichaje</span>
                    <strong>{formatMoney(transferModal.signingBonus)}</strong>
                  </div>
                  <div className="step-btns">
                    {[
                      { label: "0 €", val: 0 },
                      { label: "-500 K€", delta: -500_000 },
                      { label: "-100 K€", delta: -100_000 },
                      { label: "+100 K€", delta: 100_000 },
                      { label: "+500 K€", delta: 500_000 },
                    ].map((b) => (
                      <button
                        key={b.label}
                        type="button"
                        className="btn-step"
                        onClick={() =>
                          setTransferModal({
                            ...transferModal,
                            signingBonus:
                              b.val !== undefined
                                ? b.val
                                : Math.max(0, transferModal.signingBonus + (b.delta ?? 0)),
                          })
                        }
                      >
                        {b.label}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="money-control">
                  <div className="money-head">
                    <span>Cláusula de rescisión</span>
                    <strong>
                      {transferModal.releaseClause > 0
                        ? formatMoney(transferModal.releaseClause)
                        : "Sin cláusula"}
                    </strong>
                  </div>
                  <div className="pill-select">
                    {[
                      { label: "Sin", val: 0 },
                      {
                        label: "1.5x",
                        val: Math.round(transferModal.player.market_value_est * 1.5),
                      },
                      {
                        label: "2x",
                        val: Math.round(transferModal.player.market_value_est * 2),
                      },
                      {
                        label: "3x",
                        val: Math.round(transferModal.player.market_value_est * 3),
                      },
                    ].map((c) => (
                      <button
                        key={c.label}
                        type="button"
                        className={transferModal.releaseClause === c.val ? "active" : ""}
                        onClick={() =>
                          setTransferModal({ ...transferModal, releaseClause: c.val })
                        }
                      >
                        {c.label}
                      </button>
                    ))}
                  </div>
                </div>

                {transferModal.counterWage !== null && (
                  <button
                    type="button"
                    className="btn-secondary"
                    onClick={() =>
                      setTransferModal({
                        ...transferModal,
                        wage: transferModal.counterWage!,
                        years: transferModal.counterYears ?? transferModal.years,
                        signingBonus:
                          transferModal.counterBonus ?? transferModal.signingBonus,
                      })
                    }
                  >
                    Aceptar exigencias del agente ({formatMoney(transferModal.counterWage)}
                    /sem)
                  </button>
                )}
              </div>
            )}

            {(transferModal.mode === "transfer" || transferModal.mode === "renew") &&
              transferModal.phase === "ready" && (
              <div className="card" style={{ background: "var(--surface-2)" }}>
                <p>
                  <strong>Acuerdo total cerrado:</strong>
                </p>
                <small className="muted">
                  {transferModal.mode === "transfer" && (
                    <>
                      Traspaso: <strong>{formatMoney(transferModal.fee)}</strong> (+{" "}
                      {transferModal.sellOnPct}% futura venta)
                      <br />
                    </>
                  )}
                  Salario: <strong>{formatMoney(transferModal.wage)}/sem</strong> ·{" "}
                  {transferModal.years} años · Prima:{" "}
                  {formatMoney(transferModal.signingBonus)}
                </small>
              </div>
            )}

            {transferModal.mode === "loan" && (
              <div>
                <span className="filter-label">Duración de la cesión</span>
                <div className="pill-select">
                  {[6, 12, 18, 24].map((m) => (
                    <button
                      key={m}
                      type="button"
                      className={transferModal.loanMonths === m ? "active" : ""}
                      onClick={() =>
                        setTransferModal({ ...transferModal, loanMonths: m })
                      }
                    >
                      {m} meses
                    </button>
                  ))}
                </div>
              </div>
            )}

            <div className="modal-actions">
              <button
                type="button"
                className="btn-secondary"
                onClick={() => setTransferModal(null)}
              >
                {transferModal.phase === "broken" ? "Cerrar" : "Cancelar"}
              </button>

              {transferModal.mode === "transfer" && transferModal.phase === "club" && (
                <button
                  type="button"
                  onClick={async () => {
                    const m = transferModal;
                    const reply = await invoke<ClubNegotiationReply>(
                      "negotiate_club_offer",
                      {
                        input: {
                          player_ovr: m.player.ovr,
                          player_pot: m.player.pot,
                          player_age: m.player.age ?? 24,
                          contract_until: m.player.contract_until,
                          current_year: refYear,
                          market_value_est: m.player.market_value_est,
                          seller_team_name: m.player.team_name,
                          offered_fee: m.fee,
                          sell_on_pct: m.sellOnPct,
                          round: m.round,
                          patience: m.patience,
                        },
                      }
                    );
                    if (reply.status === "accepted") {
                      setTransferModal({
                        ...m,
                        phase: "contract",
                        round: 1,
                        patience: 100,
                        counterFee: null,
                        lastMessage: reply.message,
                      });
                    } else if (reply.status === "rejected") {
                      const cd = liveState?.career_date;
                      invoke("set_negotiation_cooldown", {
                        playerId: m.player.id,
                        year: cd?.year ?? refYear,
                        month: cd?.month ?? 1,
                        day: cd?.day ?? 1,
                        daysBlocked: 5,
                      }).catch(() => {});
                      setTransferModal(null);
                      setNoticeModal({
                        tone: "error",
                        title: "Fichaje fallido",
                        message: reply.message,
                        details: [
                          `Jugador: ${m.player.full_name}`,
                          `Club: ${m.player.team_name}`,
                          "Las negociaciones se han roto. Podrás volver a intentarlo en 5 días.",
                        ],
                      });
                    } else {
                      setTransferModal({
                        ...m,
                        round: m.round + 1,
                        patience: reply.patience_left,
                        counterFee: reply.counter_fee,
                        lastMessage: reply.message,
                      });
                    }
                  }}
                >
                  Enviar oferta al club
                </button>
              )}

              {(transferModal.mode === "transfer" || transferModal.mode === "renew") &&
                transferModal.phase === "contract" && (
                <button
                  type="button"
                  onClick={async () => {
                    const m = transferModal;
                    const reply = await invoke<ContractNegotiationReply>(
                      "negotiate_player_contract",
                      {
                        input: {
                          player_name: m.player.full_name,
                          player_ovr: m.player.ovr,
                          player_pot: m.player.pot,
                          player_age: m.player.age ?? 24,
                          base_wage_est:
                            m.player.wage_est > 0 ? m.player.wage_est : m.wage,
                          offered_wage: m.wage,
                          offered_years: m.years,
                          signing_bonus: m.signingBonus,
                          release_clause: m.releaseClause > 0 ? m.releaseClause : null,
                          round: m.round,
                          patience: m.patience,
                        },
                      }
                    );
                    if (reply.status === "accepted") {
                      setTransferModal({
                        ...m,
                        phase: "ready",
                        lastMessage: reply.message,
                      });
                    } else if (reply.status === "rejected") {
                      const cd = liveState?.career_date;
                      invoke("set_negotiation_cooldown", {
                        playerId: m.player.id,
                        year: cd?.year ?? refYear,
                        month: cd?.month ?? 1,
                        day: cd?.day ?? 1,
                        daysBlocked: 5,
                      }).catch(() => {});
                      setTransferModal(null);
                      setNoticeModal({
                        tone: "error",
                        title: m.mode === "renew" ? "Renovación fallida" : "Fichaje fallido",
                        message: reply.message,
                        details: [
                          `Jugador: ${m.player.full_name}`,
                          "El jugador y su representante han dado por terminadas las conversaciones. Bloqueado 5 días.",
                        ],
                      });
                    } else {
                      setTransferModal({
                        ...m,
                        round: m.round + 1,
                        patience: reply.patience_left,
                        counterWage: reply.counter_wage,
                        counterYears: reply.counter_years,
                        counterBonus: reply.counter_bonus,
                        lastMessage: reply.message,
                      });
                    }
                  }}
                >
                  Enviar oferta al representante
                </button>
              )}

              {(transferModal.mode === "loan" || transferModal.phase === "ready") && (
                <button
                  type="button"
                  disabled={
                    !liveState?.user_team_id ||
                    !transferModal.player.ea_player_id ||
                    (transferModal.mode === "transfer" &&
                      liveState?.transfer_budget !== null &&
                      liveState?.transfer_budget !== undefined &&
                      transferModal.fee + transferModal.signingBonus >
                        liveState.transfer_budget)
                  }
                  onClick={async () => {
                    const m = transferModal;
                    setTransferModal(null);
                    if (m.mode === "transfer") {
                      const ok = await sendBridgeAction("transfer_player", {
                        ea_player_id: m.player.ea_player_id,
                        to_team_id: liveState?.user_team_id,
                        from_team_id: m.player.ea_team_id ?? 0,
                        fee: m.fee,
                        signing_bonus: m.signingBonus,
                        wage: m.wage,
                        contract_years: m.years,
                        release_clause: m.releaseClause > 0 ? m.releaseClause : -1,
                      });
                      await invoke("record_transfer_in_db", {
                        playerId: m.player.id,
                        toEaTeamId: liveState?.user_team_id,
                        fee: m.fee,
                        wage: m.wage,
                        contractUntil: refYear + m.years,
                      }).catch(() => {});
                      if (ok) {
                        setNoticeModal({
                          tone: "success",
                          title: "¡Fichaje realizado!",
                          message: `${m.player.full_name} ya es nuevo jugador de ${
                            liveState?.user_team_name ?? "tu club"
                          }.`,
                          details: [
                            m.fee > 0
                              ? `Traspaso: ${formatMoney(m.fee)}`
                              : "Agente libre (coste de traspaso: 0 €)",
                            `Salario: ${formatMoney(m.wage)}/sem · ${m.years} años`,
                            `Prima de fichaje: ${formatMoney(m.signingBonus)}`,
                            "Orden enviada a EA FC 25: haz clic o navega en el juego para aplicarla.",
                          ],
                        });
                      }
                    } else if (m.mode === "renew") {
                      const nextYear = refYear + m.years;
                      const ok = await sendBridgeAction("renew_contract", {
                        ea_player_id: m.player.ea_player_id,
                        contract_until: nextYear,
                        wage: m.wage,
                        release_clause: m.releaseClause > 0 ? m.releaseClause : -1,
                      });
                      await invoke("record_renewal_in_db", {
                        eaPlayerId: m.player.ea_player_id,
                        wage: m.wage,
                        contractUntil: nextYear,
                      }).catch(() => {});
                      if (ok) {
                        setNoticeModal({
                          tone: "success",
                          title: "¡Contrato renovado!",
                          message: `${m.player.full_name} ha renovado su compromiso con ${
                            liveState?.user_team_name ?? "tu club"
                          }.`,
                          details: [
                            `Nuevo salario: ${formatMoney(m.wage)}/sem`,
                            `Contrato hasta: ${nextYear}`,
                            `Prima de renovación: ${formatMoney(m.signingBonus)}`,
                            "Orden enviada a EA FC 25: haz clic o navega en el juego para aplicarla.",
                          ],
                        });
                      }
                    } else {
                      const ok = await sendBridgeAction("loan_player", {
                        ea_player_id: m.player.ea_player_id,
                        to_team_id: liveState?.user_team_id,
                        from_team_id: m.player.ea_team_id ?? 0,
                        loan_months: m.loanMonths,
                      });
                      if (ok) {
                        setNoticeModal({
                          tone: "success",
                          title: "¡Cesión acordada!",
                          message: `${m.player.full_name} llegará cedido a ${
                            liveState?.user_team_name ?? "tu club"
                          }.`,
                          details: [
                            `Duración de la cesión: ${m.loanMonths} meses`,
                            "Orden enviada a EA FC 25: haz clic o navega en el juego para aplicarla.",
                          ],
                        });
                      }
                    }
                  }}
                >
                  {transferModal.mode === "transfer" &&
                  liveState?.transfer_budget !== null &&
                  liveState?.transfer_budget !== undefined &&
                  transferModal.fee + transferModal.signingBonus >
                    liveState.transfer_budget
                    ? "Presupuesto insuficiente"
                    : "Firmar y Ejecutar en EA FC 25"}
                </button>
              )}
            </div>
          </div>
        </div>
      )}

      {jerseyModal && (() => {
        const isGk = posIdToLabel(jerseyModal.player.position_id) === "POR";
        const parsedNum = Number(jerseyModal.value);
        const invalidOutfieldGkNum = !isGk && (parsedNum === 1 || parsedNum === 13);
        const invalidRange =
          !Number.isInteger(parsedNum) || parsedNum < 1 || parsedNum > 99;
        const conflict = orderedSquad.find(
          (o) =>
            o.playerid !== jerseyModal.player.playerid && o.jersey === parsedNum
        );
        return (
          <div className="modal-backdrop" onClick={() => setJerseyModal(null)}>
            <div className="card modal" onClick={(e) => e.stopPropagation()}>
              <h3>
                Dorsal de {jerseyModal.player.name ?? `#${jerseyModal.player.playerid}`}
              </h3>
              <p className="muted">
                Posición:{" "}
                <strong>{posIdToLabel(jerseyModal.player.position_id)}</strong> ·{" "}
                {isGk
                  ? "Portero: dorsales recomendados 1, 13 o 25."
                  : "Jugador de campo: dorsales 2–25 (1 y 13 reservados a porteros)."}
              </p>
              <label>
                <span>Número de dorsal (1–99)</span>
                <input
                  type="number"
                  min={1}
                  max={99}
                  value={jerseyModal.value}
                  onChange={(e) =>
                    setJerseyModal({ ...jerseyModal, value: e.target.value })
                  }
                />
              </label>
              {isGk && (
                <div className="pill-select">
                  {[1, 13, 25].map((n) => (
                    <button
                      key={n}
                      type="button"
                      className={parsedNum === n ? "active" : ""}
                      onClick={() =>
                        setJerseyModal({ ...jerseyModal, value: String(n) })
                      }
                    >
                      #{n}
                    </button>
                  ))}
                </div>
              )}
              {invalidOutfieldGkNum && (
                <small style={{ color: "#f87171" }}>
                  Regla de liga: un jugador de campo no puede llevar el dorsal 1 ni el 13.
                </small>
              )}
              {!invalidRange && !invalidOutfieldGkNum && conflict && (
                <small style={{ color: "#fbbf24" }}>
                  Aviso: el dorsal {parsedNum} lo lleva actualmente{" "}
                  {conflict.name ?? `#${conflict.playerid}`}.
                </small>
              )}
              <div className="modal-actions">
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => setJerseyModal(null)}
                >
                  Cancelar
                </button>
                <button
                  type="button"
                  disabled={invalidRange || invalidOutfieldGkNum}
                  onClick={async () => {
                    const pid = jerseyModal.player.playerid;
                    setJerseyModal(null);
                    const ok = await sendBridgeAction("set_jersey_number", {
                      updates: [{ ea_player_id: pid, jersey: parsedNum }],
                    });
                    if (ok) {
                      setNoticeModal({
                        tone: "success",
                        title: "Dorsal actualizado",
                        message: `Se ha asignado el dorsal #${parsedNum} a ${
                          jerseyModal.player.name ?? `#${pid}`
                        }.`,
                      });
                    }
                  }}
                >
                  Guardar dorsal
                </button>
              </div>
            </div>
          </div>
        );
      })()}

      {noticeModal && (
        <div className="modal-backdrop" onClick={() => setNoticeModal(null)}>
          <div
            className={`card modal notice-modal tone-${noticeModal.tone}`}
            onClick={(e) => e.stopPropagation()}
          >
            <span className="notice-badge">
              {noticeModal.tone === "success"
                ? "Completado"
                : noticeModal.tone === "warning"
                  ? "Aviso"
                  : noticeModal.tone === "error"
                    ? "Error"
                    : "Información"}
            </span>
            <h3>{noticeModal.title}</h3>
            <p>{noticeModal.message}</p>
            {noticeModal.details && noticeModal.details.length > 0 && (
              <ul className="notice-details">
                {noticeModal.details.map((d, idx) => (
                  <li key={idx}>{d}</li>
                ))}
              </ul>
            )}
            <div className="modal-actions">
              <button type="button" onClick={() => setNoticeModal(null)}>
                Aceptar
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

export default App;
