import { useEffect, useMemo, useState } from "react";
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
  getInitials,
  getPosLine,
  posIdToLabel,
} from "./utils/media";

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
  mode: "transfer" | "loan";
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
  const [transferModal, setTransferModal] = useState<TransferModalState | null>(null);
  const [noticeModal, setNoticeModal] = useState<NoticeModalState | null>(null);
  const [detailPlayer, setDetailPlayer] = useState<PlayerRow | null>(null);
  const [confirmDeletePath, setConfirmDeletePath] = useState<string | null>(null);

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
            1000,
            Math.round((500 * Math.pow(1.16, Math.max(0, p.ovr - 55))) / 500) * 500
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
            onClick={() => setActiveTab("club")}
            title="Mi Club"
          >
            {sidebarCollapsed ? "MC" : "Mi Club"}
          </button>
          <button
            type="button"
            className={activeTab === "squad" ? "nav-item active" : "nav-item"}
            onClick={() => setActiveTab("squad")}
            title="Plantilla"
          >
            {sidebarCollapsed ? "PL" : `Plantilla (${liveState?.squad.length ?? 0})`}
          </button>
          <button
            type="button"
            className={activeTab === "market" ? "nav-item active" : "nav-item"}
            onClick={() => setActiveTab("market")}
            title="HUB de Fichajes"
          >
            {sidebarCollapsed ? "FJ" : "HUB de Fichajes"}
          </button>
          <button
            type="button"
            className={activeTab === "leagues" ? "nav-item active" : "nav-item"}
            onClick={() => setActiveTab("leagues")}
            title="Ligas y Equipos"
          >
            {sidebarCollapsed ? "LG" : "Ligas y Equipos"}
          </button>
          <button
            type="button"
            className={activeTab === "rules" ? "nav-item active" : "nav-item"}
            onClick={() => setActiveTab("rules")}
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
            <header className="section-head">
              <div>
                <h2>Plantilla en Vivo</h2>
                <small className="muted">
                  Haz <strong>clic derecho</strong> sobre cualquier jugador para transferibles,
                  cedibles, renovar, liberar o capturar cara 3D.
                </small>
              </div>
              <button type="button" onClick={() => sendBridgeAction("sync_state")}>
                Refrescar plantilla
              </button>
            </header>

            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>#</th>
                    <th>Jugador</th>
                    <th>Pos</th>
                    <th>OVR</th>
                    <th>POT</th>
                    <th>Contrato</th>
                    <th>Estado</th>
                  </tr>
                </thead>
                <tbody>
                  {(liveState?.squad ?? []).map((p) => {
                    const posLabel = posIdToLabel(p.position_id);
                    const line = getPosLine(posLabel);
                    const face = getFaceUrl(assets, p.playerid);
                    const flag = getFlagUrl(assets, p.nationality_id);
                    return (
                      <tr
                        key={p.playerid}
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
                        <td className="num muted">{p.jersey ?? "—"}</td>
                        <td>
                          <div className="player-cell">
                            {face ? (
                              <img src={face} alt="" className="face-thumb" />
                            ) : (
                              <div className="face-placeholder">{getInitials(p.name)}</div>
                            )}
                            <div>
                              <strong>{p.name ?? `#${p.playerid}`}</strong>
                              {flag && <img src={flag} alt="" className="flag-icon" />}
                            </div>
                          </div>
                        </td>
                        <td>
                          <span className={`pos-pill pos-${line}`}>{posLabel}</span>
                        </td>
                        <td className="num">{p.ovr ?? "—"}</td>
                        <td className="num pot">{p.pot ?? "—"}</td>
                        <td>{p.contract_until ?? "—"}</td>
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
                  {(liveState?.squad.length ?? 0) === 0 && (
                    <tr>
                      <td colSpan={7} className="muted">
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
                                  {getInitials(p.full_name)}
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
      </main>

      {ctxMenu && (
        <div
          className="context-menu"
          style={{ top: ctxMenu.y, left: ctxMenu.x }}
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
                  sendBridgeAction("transfer_list", {
                    ea_player_id: p.playerid,
                    listed: !p.transfer_listed,
                  });
                }}
              >
                {ctxMenu.squadPlayer.transfer_listed
                  ? "Quitar de transferibles"
                  : "Añadir a transferibles"}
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
                {ctxMenu.squadPlayer.loan_listed
                  ? "Quitar de cedibles"
                  : "Añadir a cedibles"}
              </button>
              <button
                type="button"
                onClick={() => {
                  const p = ctxMenu.squadPlayer!;
                  setCtxMenu(null);
                  const nextYear = (p.contract_until ?? 2026) + 2;
                  sendBridgeAction("renew_contract", {
                    ea_player_id: p.playerid,
                    contract_until: nextYear,
                  });
                }}
              >
                Renovar contrato (+2 años)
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

      {detailPlayer && (
        <div className="modal-backdrop" onClick={() => setDetailPlayer(null)}>
          <div className="card modal modal-wide" onClick={(e) => e.stopPropagation()}>
            <div className="detail-header">
              <div className="player-cell">
                {getFaceUrl(assets, detailPlayer.ea_player_id) ? (
                  <img
                    src={getFaceUrl(assets, detailPlayer.ea_player_id)!}
                    alt=""
                    className="face-lg"
                  />
                ) : (
                  <div className="face-placeholder face-lg">
                    {getInitials(detailPlayer.full_name)}
                  </div>
                )}
                <div>
                  <h3>{detailPlayer.full_name}</h3>
                  <div className="team-cell">
                    {getCrestUrl(assets, detailPlayer.ea_team_id) && (
                      <img
                        src={getCrestUrl(assets, detailPlayer.ea_team_id)!}
                        alt=""
                        className="club-crest-xs"
                      />
                    )}
                    <span className="muted">
                      {detailPlayer.team_name} ·{" "}
                      <span className={`pos-pill pos-${getPosLine(detailPlayer.position)}`}>
                        {detailPlayer.position}
                      </span>
                      {detailPlayer.secondary_positions
                        ? ` (${detailPlayer.secondary_positions})`
                        : ""}{" "}
                      · {detailPlayer.age ?? "—"} años · {detailPlayer.height} cm ·{" "}
                      {detailPlayer.preferred_foot === 2 ? "Zurdo" : "Diestro"} · Fil.{" "}
                      {detailPlayer.skill_moves}★ · PM {detailPlayer.weak_foot}★ · Valor{" "}
                      <strong>{formatMoney(detailPlayer.market_value_est)}</strong> · Fin{" "}
                      {detailPlayer.contract_until}
                    </span>
                  </div>
                </div>
              </div>
              <div className="detail-badges">
                <span className="ovr-box">{detailPlayer.ovr}</span>
                <span className="ovr-box pot-box">{detailPlayer.pot}</span>
              </div>
            </div>

            {Object.keys(parsedAttributes).length === 0 ? (
              <p className="muted">
                Esta carrera fue importada antes de guardar atributos detallados. Crea una nueva
                carrera con tus CSVs para ver los 34 atributos aquí.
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

            <div className="modal-actions">
              <button
                type="button"
                className="btn-secondary"
                onClick={() => setDetailPlayer(null)}
              >
                Cerrar
              </button>
              <button
                type="button"
                onClick={() => {
                  const p = detailPlayer;
                  setDetailPlayer(null);
                  startTransferNegotiation(p);
                }}
              >
                Fichar para mi club
              </button>
            </div>
          </div>
        </div>
      )}

      {transferModal && (
        <div className="modal-backdrop" onClick={() => setTransferModal(null)}>
          <div className="card modal" onClick={(e) => e.stopPropagation()}>
            <h3>
              {transferModal.mode === "loan"
                ? `Pedir cesión de ${transferModal.player.full_name}`
                : `Negociación por ${transferModal.player.full_name}`}
            </h3>
            <p className="muted">
              Club actual: {transferModal.player.team_name} · Destino:{" "}
              <strong>{liveState?.user_team_name ?? "Sin club sincronizado"}</strong>
            </p>

            {transferModal.mode === "transfer" && (
              <>
                <div className="neg-steps">
                  <span className={transferModal.phase === "club" ? "active" : "done"}>
                    1. Club ↔ Club
                  </span>
                  <span
                    className={
                      transferModal.phase === "contract"
                        ? "active"
                        : transferModal.phase === "ready"
                          ? "done"
                          : ""
                    }
                  >
                    2. Contrato Jugador
                  </span>
                  <span className={transferModal.phase === "ready" ? "active" : ""}>
                    3. Firma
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

            {transferModal.mode === "transfer" && transferModal.phase === "contract" && (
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

            {transferModal.mode === "transfer" && transferModal.phase === "ready" && (
              <div className="card" style={{ background: "var(--surface-2)" }}>
                <p>
                  <strong>Acuerdo total cerrado:</strong>
                </p>
                <small className="muted">
                  Traspaso: <strong>{formatMoney(transferModal.fee)}</strong> (+{" "}
                  {transferModal.sellOnPct}% futura venta)
                  <br />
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

              {transferModal.mode === "transfer" && transferModal.phase === "contract" && (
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
                        title: "Fichaje fallido",
                        message: reply.message,
                        details: [
                          `Jugador: ${m.player.full_name}`,
                          "El jugador y su agente han dado por terminadas las conversaciones. Bloqueado 5 días.",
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
                  Enviar oferta al jugador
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
