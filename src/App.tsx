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
  ClubTransferHistoryRow,
  CommandAckPayload,
  ContractNegotiationReply,
  DefaultPaths,
  ImportSummary,
  InboxMessage,
  IncomingLoanReply,
  IncomingTransferReply,
  InjurySyncResponse,
  LeagueChampionRow,
  LeagueSummary,
  LiveEditorInfo,
  LiveLeagueStanding,
  LiveSquadPlayer,
  PlayerInjury,
  PlayerPromise,
  PlayerRow,
  PlayerSeasonHistoryRow,
  RushRecoveryResponse,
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

type SquadSortKey =
  | "name"
  | "pos"
  | "ovr"
  | "pot"
  | "apps"
  | "min"
  | "goals"
  | "assists"
  | "xg"
  | "rating"
  | "cards"
  | "wage"
  | "contract"
  | "status";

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

type HubTab =
  | "club"
  | "inbox"
  | "squad"
  | "calendar"
  | "market"
  | "leagues"
  | "rules";

const MONTH_NAMES_ES = [
  "Enero",
  "Febrero",
  "Marzo",
  "Abril",
  "Mayo",
  "Junio",
  "Julio",
  "Agosto",
  "Septiembre",
  "Octubre",
  "Noviembre",
  "Diciembre",
];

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
  const [squadSort, setSquadSort] = useState<{
    key: SquadSortKey;
    dir: "asc" | "desc";
  } | null>(null);
  const [dragPlayerId, setDragPlayerId] = useState<number | null>(null);
  const [dragOverPlayerId, setDragOverPlayerId] = useState<number | null>(null);

  const [calViewYear, setCalViewYear] = useState<number>(2025);
  const [calViewMonth, setCalViewMonth] = useState<number>(8);
  const [calInitialized, setCalInitialized] = useState<boolean>(false);

  const [leaguesViewMode, setLeaguesViewMode] = useState<
    "standings" | "history" | "directory"
  >("standings");
  const [standingsLeagueId, setStandingsLeagueId] = useState<number | null>(null);
  const [leaderCategory, setLeaderCategory] = useState<
    "scorers" | "assisters" | "clean_sheets" | "yellows" | "reds" | "ratings"
  >("scorers");
  const [historySeasons, setHistorySeasons] = useState<string[]>([]);
  const [selectedHistorySeason, setSelectedHistorySeason] = useState<string>("");
  const [historyStandings, setHistoryStandings] = useState<LiveLeagueStanding[]>([]);
  const [leagueChampions, setLeagueChampions] = useState<LeagueChampionRow[]>([]);
  const [newChampSeason, setNewChampSeason] = useState<string>("2041/42");
  const [newChampTeamId, setNewChampTeamId] = useState<string>("");

  const [inboxMessages, setInboxMessages] = useState<InboxMessage[]>([]);
  const [selectedInboxId, setSelectedInboxId] = useState<number | null>(null);
  const [inboxFilter, setInboxFilter] = useState<
    "all" | "unread" | "offers" | "players"
  >("all");
  const [playerPromises, setPlayerPromises] = useState<PlayerPromise[]>([]);
  const [playerInjuries, setPlayerInjuries] = useState<PlayerInjury[]>([]);
  const [showInfirmary, setShowInfirmary] = useState<boolean>(false);
  const [detailSeasonHistory, setDetailSeasonHistory] = useState<PlayerSeasonHistoryRow[]>([]);
  const [transferHistory, setTransferHistory] = useState<ClubTransferHistoryRow[]>([]);
  const [marketViewMode, setMarketViewMode] = useState<"market" | "history">("market");
  const [transferHistorySeason, setTransferHistorySeason] = useState<string>("");
  const [transferHistoryScope, setTransferHistoryScope] = useState<"all" | "club">("all");
  const [marketRefreshTick, setMarketRefreshTick] = useState<number>(0);

  const activeInjuriesMap = useMemo(() => {
    const map = new Map<number, PlayerInjury>();
    for (const inj of playerInjuries) {
      if (inj.status === "active" && !map.has(inj.ea_player_id)) {
        map.set(inj.ea_player_id, inj);
      }
    }
    return map;
  }, [playerInjuries]);

  const [incomingTransferModal, setIncomingTransferModal] = useState<{
    msg: InboxMessage;
    buyerTeamId: number;
    buyerTeamName: string;
    playerName: string;
    eaPlayerId: number;
    playerWage: number;
    initialOffer: number;
    currentOffer: number;
    maxFee: number;
    askedFee: number;
    sellOnPct: number;
    patienceLeft: number;
    round: number;
    status: "negotiating" | "agreed" | "rejected";
    replyMessage: string;
  } | null>(null);

  const [incomingLoanModal, setIncomingLoanModal] = useState<{
    msg: InboxMessage;
    buyerTeamId: number;
    buyerTeamName: string;
    playerName: string;
    eaPlayerId: number;
    playerWage: number;
    estimatedValue: number;
    loanMonths: number;
    currentWageSplitPct: number;
    askedWageSplitPct: number;
    maxWageSplitPct: number;
    buyOptionType: "none" | "optional" | "mandatory";
    buyOptionFee: number;
    patienceLeft: number;
    round: number;
    status: "negotiating" | "agreed" | "rejected";
    replyMessage: string;
  } | null>(null);

  useEffect(() => {
    const cd = liveState?.career_date;
    if (cd && !calInitialized) {
      setCalViewYear(cd.year);
      setCalViewMonth(cd.month);
      setCalInitialized(true);
    }
  }, [liveState?.career_date, calInitialized]);

  async function refreshStandingsHistory(preferredSeason?: string) {
    if (!overview) return;
    try {
      const seasons = await invoke<string[]>("list_standings_seasons");
      setHistorySeasons(seasons);
      const target = preferredSeason ?? (selectedHistorySeason || seasons[0] || "");
      if (target) {
        setSelectedHistorySeason(target);
        const rows = await invoke<LiveLeagueStanding[]>("get_standings_history", {
          seasonLabel: target,
        });
        setHistoryStandings(rows);
      } else {
        setHistoryStandings([]);
      }
    } catch {
      // ignore
    }
  }

  async function refreshPromises() {
    if (!overview) return;
    try {
      const list = await invoke<PlayerPromise[]>("list_player_promises");
      setPlayerPromises(list);
    } catch {
      // ignore
    }
  }

  function getCurrentSeasonLabel(): string {
    const cd = liveState?.career_date;
    if (!cd) return `${refYear}/${String((refYear + 1) % 100).padStart(2, "0")}`;
    const startY = cd.month >= 7 ? cd.year : cd.year - 1;
    return `${startY}/${String((startY + 1) % 100).padStart(2, "0")}`;
  }

  async function refreshTransferHistory() {
    if (!overview) return;
    try {
      const list = await invoke<ClubTransferHistoryRow[]>("list_transfer_history", {
        seasonLabel: null,
      });
      setTransferHistory(list);
    } catch {
      // ignore
    }
  }

  async function recordClubTransfer(entry: {
    eaPlayerId: number;
    playerName: string;
    fromTeamId: number | null;
    fromTeamName: string;
    toTeamId: number | null;
    toTeamName: string;
    fee: number;
    wage: number;
    transferType: string;
    notes?: string;
  }) {
    if (!overview) return;
    const cd = liveState?.career_date;
    const inGameDate = cd ? `${cd.day}/${cd.month}/${cd.year}` : `${refYear}`;
    try {
      await invoke("add_transfer_history_entry", {
        seasonLabel: getCurrentSeasonLabel(),
        inGameDate,
        eaPlayerId: entry.eaPlayerId,
        playerName: entry.playerName,
        fromTeamId: entry.fromTeamId,
        fromTeamName: entry.fromTeamName,
        toTeamId: entry.toTeamId,
        toTeamName: entry.toTeamName,
        fee: entry.fee,
        wage: entry.wage,
        transferType: entry.transferType,
        notes: entry.notes ?? "",
      });
      await refreshTransferHistory();
      setMarketRefreshTick((t) => t + 1);
    } catch {
      // ignore
    }
  }

  async function toggleSquadListing(
    eaPlayerId: number,
    kind: "transfer_list" | "loan_list",
    listed: boolean
  ) {
    setLiveState((prev) =>
      prev
        ? {
            ...prev,
            squad: prev.squad.map((p) =>
              p.playerid === eaPlayerId
                ? {
                    ...p,
                    transfer_listed: kind === "transfer_list" ? listed : p.transfer_listed,
                    loan_listed: kind === "loan_list" ? listed : p.loan_listed,
                  }
                : p
            ),
          }
        : prev
    );
    await sendBridgeAction(kind, { ea_player_id: eaPlayerId, listed });
  }

  async function refreshInjuries() {
    if (!overview) return;
    try {
      const list = await invoke<PlayerInjury[]>("list_player_injuries");
      setPlayerInjuries(list);
    } catch {
      // ignore
    }
  }

  async function applyInjuryBridgeFitness(injuredIds: number[], recoveredIds: number[]) {
    const updates = [
      ...injuredIds.map((pid) => ({ ea_player_id: pid, fitness: 5 })),
      ...recoveredIds.map((pid) => ({ ea_player_id: pid, fitness: 95 })),
    ];
    if (updates.length === 0) return;
    await sendBridgeAction("set_fitness_batch", { updates });
  }

  async function refreshInbox() {
    if (!overview) return;
    try {
      const msgs = await invoke<InboxMessage[]>("list_inbox_messages", {
        includeArchived: false,
      });
      setInboxMessages(msgs);
      if (msgs.length > 0 && !msgs.some((m) => m.id === selectedInboxId)) {
        setSelectedInboxId(msgs[0].id);
      }
    } catch {
      // ignore
    }
  }

  useEffect(() => {
    if (overview) {
      refreshInbox();
      refreshPromises();
      refreshInjuries();
      refreshTransferHistory();
    } else {
      setInboxMessages([]);
      setSelectedInboxId(null);
      setPlayerPromises([]);
      setPlayerInjuries([]);
      setTransferHistory([]);
    }
  }, [overview]);

  useEffect(() => {
    if (!overview || !detailPlayer) {
      setDetailSeasonHistory([]);
      return;
    }
    invoke<PlayerSeasonHistoryRow[]>("get_player_season_history", {
      eaPlayerId: detailPlayer.ea_player_id,
    })
      .then(setDetailSeasonHistory)
      .catch(() => setDetailSeasonHistory([]));
  }, [overview, detailPlayer?.ea_player_id]);

  useEffect(() => {
    if (!overview || !liveState?.in_cm || liveState.squad.length === 0) return;
    const seasonLabel = getCurrentSeasonLabel();
    invoke("save_player_season_snapshot", {
      squad: liveState.squad,
      seasonLabel,
      eaTeamId: liveState.user_team_id ?? 0,
      teamName: liveState.user_team_name ?? overview.career_name ?? "Mi Club",
    }).catch(() => {});
  }, [overview, liveState?.in_cm, liveState?.squad, liveState?.career_date?.year, liveState?.career_date?.month]);

  useEffect(() => {
    if (!overview || !liveState?.in_cm || !liveState.all_player_stats?.length) return;
    invoke("save_all_players_season_snapshot", {
      entries: liveState.all_player_stats,
      seasonLabel: getCurrentSeasonLabel(),
    }).catch(() => {});
  }, [overview, liveState?.in_cm, liveState?.all_player_stats]);

  useEffect(() => {
    if (!overview || !liveState?.in_cm || !liveState.transfer_history?.length) return;
    invoke<ClubTransferHistoryRow[]>("sync_live_transfer_history", {
      items: liveState.transfer_history,
      seasonLabel: getCurrentSeasonLabel(),
      userTeamId: liveState.user_team_id ?? null,
    })
      .then((list) => {
        setTransferHistory(list);
        setMarketRefreshTick((t) => t + 1);
      })
      .catch(() => {});
  }, [overview, liveState?.in_cm, liveState?.transfer_history]);

  const lastInboxCareerDateRef = useRef<string | null>(null);

  useEffect(() => {
    if (!overview || !liveState?.in_cm || !liveState.career_date) {
      if (!overview) lastInboxCareerDateRef.current = null;
      return;
    }
    const cd = liveState.career_date;
    const dateKey = `${cd.day}/${cd.month}/${cd.year}`;
    if (lastInboxCareerDateRef.current === null) {
      lastInboxCareerDateRef.current = dateKey;
      // Al conectar, evaluamos promesas activas y altas médicas pendientes
      invoke<PlayerPromise[]>("evaluate_player_promises", {
        squad: liveState.squad ?? [],
        inGameDate: dateKey,
      })
        .then((list) => {
          setPlayerPromises(list);
          refreshInbox();
        })
        .catch(() => {});
      invoke<InjurySyncResponse>("evaluate_or_simulate_injuries", {
        squad: liveState.squad ?? [],
        inGameDate: dateKey,
        rollNew: false,
        guaranteeOne: false,
      })
        .then((res) => {
          setPlayerInjuries(res.injuries);
          const activeIds = res.injuries
            .filter((i) => i.status === "active")
            .map((i) => i.ea_player_id);
          if (activeIds.length > 0 || res.newly_recovered_ids.length > 0) {
            applyInjuryBridgeFitness(activeIds, res.newly_recovered_ids);
          }
          if (res.newly_recovered_ids.length > 0) refreshInbox();
        })
        .catch(() => {});
      return;
    }
    if (lastInboxCareerDateRef.current !== dateKey) {
      lastInboxCareerDateRef.current = dateKey;
      invoke<InboxMessage[]>("simulate_inbox_messages", {
        squad: liveState.squad ?? [],
        userTeamId: liveState.user_team_id ?? null,
        userTeamName: liveState.user_team_name ?? overview.career_name ?? "Mi Club",
        inGameDate: dateKey,
        currentYear: cd.year,
      })
        .then((msgs) => {
          setInboxMessages(msgs);
          refreshPromises();
        })
        .catch(() => {});
      invoke<InjurySyncResponse>("evaluate_or_simulate_injuries", {
        squad: liveState.squad ?? [],
        inGameDate: dateKey,
        rollNew: true,
        guaranteeOne: false,
      })
        .then((res) => {
          setPlayerInjuries(res.injuries);
          applyInjuryBridgeFitness(res.newly_injured_ids, res.newly_recovered_ids);
          if (res.newly_injured_ids.length > 0 || res.newly_recovered_ids.length > 0) {
            refreshInbox();
          }
        })
        .catch(() => {});
    }
  }, [overview, liveState?.in_cm, liveState?.career_date?.day, liveState?.career_date?.month, liveState?.career_date?.year]);

  async function handleSimulateInbox() {
    const cd = liveState?.career_date;
    const inGameDate = cd ? `${cd.day}/${cd.month}/${cd.year}` : `${refYear}`;
    try {
      const msgs = await invoke<InboxMessage[]>("simulate_inbox_messages", {
        squad: liveState?.squad ?? [],
        userTeamId: liveState?.user_team_id ?? null,
        userTeamName: liveState?.user_team_name ?? overview?.career_name ?? "Mi Club",
        inGameDate,
        currentYear: cd?.year ?? refYear,
      });
      setInboxMessages(msgs);
      if (msgs.length > 0) setSelectedInboxId(msgs[0].id);
      await refreshPromises();
    } catch (err) {
      setNoticeModal({
        tone: "error",
        title: "Error al simular mensajes",
        message: String(err),
      });
    }
  }

  function openIncomingTransferNegotiation(
    msg: InboxMessage,
    payload: Record<string, unknown>,
    linked?: LiveSquadPlayer
  ) {
    const offeredFee = Number(payload.offered_fee ?? 5_000_000);
    const maxFee = Number(payload.max_fee ?? Math.round(offeredFee * 1.25));
    const buyerTeamId = Number(payload.buyer_team_id ?? msg.sender_team_id ?? 0);
    const buyerTeamName = String(payload.buyer_team_name ?? msg.sender_name);
    setIncomingTransferModal({
      msg,
      buyerTeamId,
      buyerTeamName,
      playerName: msg.player_name ?? linked?.name ?? `Jugador #${msg.ea_player_id ?? ""}`,
      eaPlayerId: msg.ea_player_id ?? 0,
      playerWage: linked?.wage ?? 35_000,
      initialOffer: offeredFee,
      currentOffer: offeredFee,
      maxFee,
      askedFee: offeredFee,
      sellOnPct: 0,
      patienceLeft: 3,
      round: 1,
      status: "negotiating",
      replyMessage: `${buyerTeamName} ha puesto sobre la mesa ${formatMoney(offeredFee)}. Puedes aceptar directamente o contraofertar.`,
    });
  }

  function openIncomingLoanNegotiation(
    msg: InboxMessage,
    payload: Record<string, unknown>,
    linked?: LiveSquadPlayer
  ) {
    const loanMonths = Number(payload.loan_months ?? 12);
    const initSplit = Number(payload.wage_split_pct ?? 50);
    const maxSplit = Number(payload.max_wage_split_pct ?? 75);
    const estValue = Number(payload.estimated_value ?? 8_000_000);
    const buyerTeamId = Number(payload.buyer_team_id ?? msg.sender_team_id ?? 0);
    const buyerTeamName = String(payload.buyer_team_name ?? msg.sender_name);
    setIncomingLoanModal({
      msg,
      buyerTeamId,
      buyerTeamName,
      playerName: msg.player_name ?? linked?.name ?? `Jugador #${msg.ea_player_id ?? ""}`,
      eaPlayerId: msg.ea_player_id ?? 0,
      playerWage: linked?.wage ?? 25_000,
      estimatedValue: estValue,
      loanMonths,
      currentWageSplitPct: initSplit,
      askedWageSplitPct: initSplit,
      maxWageSplitPct: maxSplit,
      buyOptionType: "none",
      buyOptionFee: Math.round(estValue / 100_000) * 100_000,
      patienceLeft: 3,
      round: 1,
      status: "negotiating",
      replyMessage: `${buyerTeamName} propone ${loanMonths} meses asumiendo el ${initSplit}% del salario. Las cesiones son negociaciones duras: ajusta duración, reparto salarial o cláusula de compra.`,
    });
  }

  async function selectInboxMessage(m: InboxMessage) {
    setSelectedInboxId(m.id);
    if (m.status === "unread") {
      setInboxMessages((prev) =>
        prev.map((x) => (x.id === m.id ? { ...x, status: "read" } : x))
      );
      invoke("set_inbox_message_status", { id: m.id, status: "read" }).catch(() => {});
    }
  }

  async function updateInboxStatus(id: number, status: string) {
    setInboxMessages((prev) =>
      status === "archived"
        ? prev.filter((x) => x.id !== id)
        : prev.map((x) => (x.id === id ? { ...x, status } : x))
    );
    await invoke("set_inbox_message_status", { id, status }).catch(() => {});
  }

  const unreadInboxCount = useMemo(
    () => inboxMessages.filter((m) => m.status === "unread").length,
    [inboxMessages]
  );

  useEffect(() => {
    if (overview && activeTab === "leagues" && leaguesViewMode === "history") {
      refreshStandingsHistory();
    }
  }, [overview, activeTab, leaguesViewMode]);

  const activeStandingLeagueId = useMemo(() => {
    const liveLeagues = (liveState?.standings ?? []).filter(
      (l) => (l.is_women ? 1 : 0) === genderMode
    );
    const sourceLeagues =
      leaguesViewMode === "history"
        ? historyStandings.filter((l) => (l.is_women ? 1 : 0) === genderMode)
        : liveLeagues;
    const found =
      sourceLeagues.find((l) => l.league_id === standingsLeagueId) ??
      sourceLeagues.find((l) => l.league_id === liveState?.user_league_id) ??
      sourceLeagues[0];
    return found?.league_id ?? liveState?.user_league_id ?? 53;
  }, [
    liveState?.standings,
    liveState?.user_league_id,
    historyStandings,
    leaguesViewMode,
    standingsLeagueId,
    genderMode,
  ]);

  async function refreshLeagueChampions(lid: number) {
    if (!overview) return;
    try {
      const rows = await invoke<LeagueChampionRow[]>("list_league_champions", {
        eaLeagueId: lid,
      });
      setLeagueChampions(rows);
    } catch {
      setLeagueChampions([]);
    }
  }

  useEffect(() => {
    if (overview && activeTab === "leagues" && activeStandingLeagueId) {
      refreshLeagueChampions(activeStandingLeagueId);
    }
  }, [overview, activeTab, activeStandingLeagueId]);

  async function handleSaveStandingsSnapshot() {
    const st = liveState?.standings ?? [];
    if (st.length === 0) return;
    const cd = liveState?.career_date;
    const y = cd ? (cd.month >= 7 ? cd.year : cd.year - 1) : refYear;
    const seasonLabel = `${y}/${String((y + 1) % 100).padStart(2, "0")}`;
    try {
      const count = await invoke<number>("save_standings_snapshot", {
        seasonLabel,
        standings: st,
      });
      await refreshStandingsHistory(seasonLabel);
      setNoticeModal({
        tone: "success",
        title: "Clasificaciones guardadas",
        message: `Se han archivado ${st.length} ligas (${count} equipos) en la temporada ${seasonLabel}.`,
      });
    } catch (err) {
      setNoticeModal({
        tone: "error",
        title: "Error al guardar clasificaciones",
        message: String(err),
      });
    }
  }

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
        sell_player: "Venta de jugador",
        loan_player: "Cesión",
        release_player: "Jugador liberado",
        renew_contract: "Renovación de contrato",
        move_to_b_team: "Bajar al B (Filial)",
        set_jersey_number: "Dorsales actualizados",
        transfer_list: "Lista de transferibles",
        loan_list: "Lista de cedibles",
        capture_faces: "Renders 3D capturados",
        apply_injury_gameplay: "Sliders de lesiones en EA FC 25",
        set_fitness: "Forma física actualizada",
        set_fitness_batch: "Forma física actualizada",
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
    setSquadSort(null);
    const nextOrder = buildFormationOrder(liveState?.squad ?? [], nextForm);
    saveSquadOrder(nextOrder, nextForm);
  }

  function toggleSquadSort(key: SquadSortKey) {
    const defaultDir: "asc" | "desc" =
      key === "name" || key === "pos" || key === "contract" ? "asc" : "desc";
    setSquadSort((prev) => {
      if (!prev || prev.key !== key) return { key, dir: defaultDir };
      if (prev.dir === defaultDir) {
        return { key, dir: defaultDir === "desc" ? "asc" : "desc" };
      }
      return null;
    });
  }

  const displayedSquad = useMemo(() => {
    const items = orderedSquad.map((player, squadIdx) => ({ player, squadIdx }));
    if (!squadSort) return items;
    const { key, dir } = squadSort;
    const mult = dir === "asc" ? 1 : -1;
    return [...items].sort((a, b) => {
      const pa = a.player;
      const pb = b.player;
      let cmp = 0;
      switch (key) {
        case "name":
          cmp = (pa.name ?? "").localeCompare(pb.name ?? "", "es");
          break;
        case "pos":
          cmp = posIdToLabel(pa.position_id).localeCompare(
            posIdToLabel(pb.position_id),
            "es"
          );
          break;
        case "ovr":
          cmp = (pa.ovr ?? 0) - (pb.ovr ?? 0);
          break;
        case "pot":
          cmp = (pa.pot ?? 0) - (pb.pot ?? 0);
          break;
        case "apps":
          cmp = (pa.apps ?? 0) - (pb.apps ?? 0);
          break;
        case "min":
          cmp = getLiveMinutes(pa) - getLiveMinutes(pb);
          break;
        case "goals":
          cmp = (pa.goals ?? 0) - (pb.goals ?? 0);
          break;
        case "assists":
          cmp = (pa.assists ?? 0) - (pb.assists ?? 0);
          break;
        case "xg":
          cmp = Number(getLiveXg(pa)) - Number(getLiveXg(pb));
          break;
        case "rating": {
          const ra = pa.avg_rating ? (pa.avg_rating > 10 ? pa.avg_rating / 10 : pa.avg_rating) : 0;
          const rb = pb.avg_rating ? (pb.avg_rating > 10 ? pb.avg_rating / 10 : pb.avg_rating) : 0;
          cmp = ra - rb;
          break;
        }
        case "cards": {
          const ca = (pa.yellow_cards ?? 0) + (pa.red_cards ?? 0) * 3;
          const cb = (pb.yellow_cards ?? 0) + (pb.red_cards ?? 0) * 3;
          cmp = ca - cb;
          break;
        }
        case "wage":
          cmp = (pa.wage ?? 0) - (pb.wage ?? 0);
          break;
        case "contract":
          cmp = (pa.contract_until ?? 9999) - (pb.contract_until ?? 9999);
          break;
        case "status": {
          const sa = (pa.transfer_listed ? 2 : 0) + (pa.loan_listed ? 1 : 0);
          const sb = (pb.transfer_listed ? 2 : 0) + (pb.loan_listed ? 1 : 0);
          cmp = sa - sb;
          break;
        }
      }
      if (cmp !== 0) return cmp * mult;
      return a.squadIdx - b.squadIdx;
    });
  }, [orderedSquad, squadSort]);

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
    marketRefreshTick,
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
            className={activeTab === "inbox" ? "nav-item active" : "nav-item"}
            onClick={() => {
              setActiveTab("inbox");
              setDetailPlayer(null);
            }}
            title="Buzón de Mensajes"
          >
            {sidebarCollapsed
              ? "BZ"
              : unreadInboxCount > 0
                ? `Buzón (${unreadInboxCount})`
                : "Buzón"}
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
            className={activeTab === "calendar" ? "nav-item active" : "nav-item"}
            onClick={() => {
              setActiveTab("calendar");
              setDetailPlayer(null);
            }}
            title="Calendario"
          >
            {sidebarCollapsed ? "CL" : "Calendario"}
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
                    {liveDetail?.transfer_listed && (
                      <span className="squad-status-pill is-transfer">TRANSF.</span>
                    )}
                    {liveDetail?.loan_listed && (
                      <span className="squad-status-pill is-loan">CEDIBLE</span>
                    )}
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

                <div className="card">
                  <h3 className="profile-section-title">Histórico por Temporada</h3>
                  {detailSeasonHistory.length === 0 ? (
                    <p className="muted" style={{ margin: 0, fontSize: "0.85rem" }}>
                      Aún no hay temporadas archivadas para este jugador. Se registran automáticamente al sincronizar tu Modo Carrera.
                    </p>
                  ) : (() => {
                    const isGk =
                      detailPlayer.position === "POR" ||
                      detailPlayer.position === "GK" ||
                      liveDetail?.position_id === 0;
                    return (
                      <div className="table-wrap">
                        <table className="compact-table">
                          <thead>
                            <tr>
                              <th>Temp.</th>
                              <th>Club</th>
                              <th className="num">OVR</th>
                              <th className="num">PJ</th>
                              <th className="num">MIN</th>
                              <th className="num">G</th>
                              <th className="num">A</th>
                              <th className="num">xG</th>
                              <th className="num">Nota</th>
                              <th className="num">TA/TR</th>
                              {isGk && <th className="num">P.0</th>}
                            </tr>
                          </thead>
                          <tbody>
                            {detailSeasonHistory.map((row) => {
                              const crest = getCrestUrl(assets, row.ea_team_id);
                              return (
                                <tr key={row.id}>
                                  <td><strong>{row.season_label}</strong></td>
                                  <td>
                                    <div className="team-cell">
                                      {crest && (
                                        <img src={crest} alt="" className="club-crest-xs" />
                                      )}
                                      <span>{row.team_name || "Club"}</span>
                                    </div>
                                  </td>
                                  <td className="num">{row.ovr || "—"}</td>
                                  <td className="num">{row.apps > 0 ? row.apps : "—"}</td>
                                  <td className="num muted">
                                    {row.apps > 0 ? `${row.minutes_played}'` : "—"}
                                  </td>
                                  <td className="num">{row.apps > 0 ? row.goals : "—"}</td>
                                  <td className="num">{row.apps > 0 ? row.assists : "—"}</td>
                                  <td className="num">{row.apps > 0 ? row.xg.toFixed(2) : "—"}</td>
                                  <td className="num">
                                    {row.apps > 0 ? formatMatchRating(row.avg_rating) : "—"}
                                  </td>
                                  <td className="num muted">
                                    {row.apps > 0 ? `${row.yellow_cards}/${row.red_cards}` : "—"}
                                  </td>
                                  {isGk && (
                                    <td className="num muted">
                                      {row.apps > 0 ? row.clean_sheets : "—"}
                                    </td>
                                  )}
                                </tr>
                              );
                            })}
                          </tbody>
                        </table>
                      </div>
                    );
                  })()}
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

        {activeTab === "inbox" && (() => {
          const filteredMsgs = inboxMessages.filter((m) => {
            if (inboxFilter === "unread") return m.status === "unread";
            if (inboxFilter === "offers") {
              return m.category === "transfer_offer" || m.category === "loan_offer";
            }
            if (inboxFilter === "players") {
              return (
                m.category === "renewal_request" ||
                m.category === "unhappy_player" ||
                m.category === "broken_promise" ||
                m.category === "promise_kept" ||
                m.category === "injury_report" ||
                m.category === "recovery_report"
              );
            }
            return true;
          });
          const activeMsg =
            filteredMsgs.find((m) => m.id === selectedInboxId) ?? filteredMsgs[0] ?? null;
          let parsedPayload: Record<string, unknown> = {};
          if (activeMsg) {
            try {
              parsedPayload = JSON.parse(activeMsg.payload_json || "{}");
            } catch {
              parsedPayload = {};
            }
          }

          const categoryLabel = (cat: string) => {
            switch (cat) {
              case "transfer_offer":
                return "Oferta";
              case "loan_offer":
                return "Cesión";
              case "renewal_request":
                return "Renovación";
              case "unhappy_player":
                return "Jugador";
              case "broken_promise":
                return "Promesa rota";
              case "promise_kept":
                return "Promesa";
              case "injury_report":
                return "Parte médico";
              case "recovery_report":
                return "Alta médica";
              case "board_report":
                return "Directiva";
              default:
                return "Aviso";
            }
          };

          const linkedSquadPlayer = activeMsg?.ea_player_id
            ? liveState?.squad.find((s) => s.playerid === activeMsg.ea_player_id)
            : undefined;
          const activePromiseForPlayer = activeMsg?.ea_player_id
            ? playerPromises.find(
                (pr) => pr.ea_player_id === activeMsg.ea_player_id && pr.status === "active"
              )
            : undefined;
          const isPendingDecision =
            activeMsg &&
            activeMsg.requires_action &&
            activeMsg.status !== "accepted" &&
            activeMsg.status !== "rejected";

          return (
            <section className="panel-scroll form-stack" style={{ height: "100%" }}>
              <header className="section-head squad-toolbar">
                <div>
                  <h2>Buzón de Mensajes</h2>
                  <small className="muted">
                    Ofertas entrantes de otros clubes, peticiones de renovación y avisos de tu
                    plantilla.
                  </small>
                </div>
                <div className="squad-toolbar-group">
                  <button type="button" onClick={handleSimulateInbox}>
                    Simular mensajes
                  </button>
                </div>
              </header>

              <div className="inbox-split">
                <div className="inbox-list-pane">
                  <div className="pill-select">
                    {(
                      [
                        { id: "all", label: `Todos (${inboxMessages.length})` },
                        { id: "unread", label: `Sin leer (${unreadInboxCount})` },
                        { id: "offers", label: "Ofertas" },
                        { id: "players", label: "Jugadores" },
                      ] as const
                    ).map((f) => (
                      <button
                        key={f.id}
                        type="button"
                        className={inboxFilter === f.id ? "active" : ""}
                        onClick={() => setInboxFilter(f.id)}
                      >
                        {f.label}
                      </button>
                    ))}
                  </div>

                  <div className="inbox-scroll">
                    {filteredMsgs.length === 0 ? (
                      <div className="card">
                        <p className="muted" style={{ margin: 0, fontSize: "0.85rem" }}>
                          No hay mensajes en esta categoría. Pulsa{" "}
                          <strong>Simular mensajes</strong> para generar actividad realista de
                          mercado y vestuario.
                        </p>
                      </div>
                    ) : (
                      filteredMsgs.map((m) => {
                        const crest = getCrestUrl(assets, m.sender_team_id);
                        return (
                          <button
                            key={m.id}
                            type="button"
                            className={`inbox-item${activeMsg?.id === m.id ? " active" : ""}${
                              m.status === "unread" ? " is-unread" : ""
                            }`}
                            onClick={() => selectInboxMessage(m)}
                          >
                            <div className="inbox-item-top">
                              <span className={`inbox-cat-pill cat-${m.category}`}>
                                {categoryLabel(m.category)}
                              </span>
                              <span>{m.in_game_date || "Hoy"}</span>
                            </div>
                            <strong style={{ fontSize: "0.88rem" }}>{m.subject}</strong>
                            <div className="team-cell">
                              {crest && <img src={crest} alt="" className="club-crest-xs" />}
                              <small className="muted">{m.sender_name}</small>
                            </div>
                          </button>
                        );
                      })
                    )}
                  </div>
                </div>

                <div className="card inbox-reader-pane">
                  {!activeMsg ? (
                    <p className="muted" style={{ margin: 0 }}>
                      Selecciona un mensaje o pulsa <strong>Simular mensajes</strong> para recibir
                      ofertas de traspaso, cesiones y peticiones de tus jugadores.
                    </p>
                  ) : (
                    <>
                      <div className="squad-toolbar">
                        <div className="team-cell">
                          {getCrestUrl(assets, activeMsg.sender_team_id) && (
                            <img
                              src={getCrestUrl(assets, activeMsg.sender_team_id)!}
                              alt=""
                              className="club-crest-sm"
                            />
                          )}
                          <div>
                            <h3 style={{ margin: 0 }}>{activeMsg.subject}</h3>
                            <small className="muted">
                              De: <strong>{activeMsg.sender_name}</strong> ·{" "}
                              {activeMsg.in_game_date || "Fecha actual"}
                            </small>
                          </div>
                        </div>
                        <span className={`inbox-cat-pill cat-${activeMsg.category}`}>
                          {activeMsg.status === "accepted"
                            ? "Aceptada"
                            : activeMsg.status === "rejected"
                              ? "Rechazada"
                              : categoryLabel(activeMsg.category)}
                        </span>
                      </div>

                      <div className="inbox-reader-body">{activeMsg.body}</div>

                      {(typeof parsedPayload.offered_fee === "number" ||
                        typeof parsedPayload.loan_months === "number" ||
                        typeof parsedPayload.requested_wage === "number" ||
                        activePromiseForPlayer) && (
                        <div className="inbox-terms-box">
                          {typeof parsedPayload.offered_fee === "number" && (
                            <div>
                              <small className="muted" style={{ display: "block" }}>
                                Oferta económica
                              </small>
                              <strong style={{ color: "var(--accent)", fontSize: "1.05rem" }}>
                                +{formatMoney(parsedPayload.offered_fee)}
                              </strong>
                            </div>
                          )}
                          {typeof parsedPayload.loan_months === "number" && (
                            <div>
                              <small className="muted" style={{ display: "block" }}>
                                Duración cesión
                              </small>
                              <strong>{parsedPayload.loan_months} meses</strong>
                            </div>
                          )}
                          {typeof parsedPayload.wage_split_pct === "number" && (
                            <div>
                              <small className="muted" style={{ display: "block" }}>
                                Salario asumido
                              </small>
                              <strong>{parsedPayload.wage_split_pct}% club destino</strong>
                            </div>
                          )}
                          {typeof parsedPayload.requested_wage === "number" && (
                            <div>
                              <small className="muted" style={{ display: "block" }}>
                                Salario orientativo
                              </small>
                              <strong>{formatMoney(parsedPayload.requested_wage)}/sem</strong>
                            </div>
                          )}
                          {linkedSquadPlayer && (
                            <div>
                              <small className="muted" style={{ display: "block" }}>
                                Valoración actual
                              </small>
                              <strong>
                                OVR {linkedSquadPlayer.ovr ?? "—"} / POT{" "}
                                {linkedSquadPlayer.pot ?? "—"}
                              </strong>
                            </div>
                          )}
                          {activePromiseForPlayer && (
                            <div>
                              <small className="muted" style={{ display: "block" }}>
                                Promesa activa (hasta {activePromiseForPlayer.deadline_date})
                              </small>
                              <strong style={{ color: "#facc15" }}>
                                +{Math.max(0, (linkedSquadPlayer ? getLiveMinutes(linkedSquadPlayer) : activePromiseForPlayer.baseline_minutes) - activePromiseForPlayer.baseline_minutes)}&apos; / {activePromiseForPlayer.target_delta_minutes}&apos;
                              </strong>
                            </div>
                          )}
                        </div>
                      )}

                      <div className="modal-actions" style={{ justifyContent: "flex-start", flexWrap: "wrap" }}>
                        {isPendingDecision &&
                          activeMsg.category === "transfer_offer" &&
                          activeMsg.ea_player_id && (
                            <>
                              <button
                                type="button"
                                onClick={() =>
                                  openIncomingTransferNegotiation(
                                    activeMsg,
                                    parsedPayload,
                                    linkedSquadPlayer
                                  )
                                }
                              >
                                Negociar
                              </button>
                              <button
                                type="button"
                                className="btn-danger"
                                onClick={() => updateInboxStatus(activeMsg.id, "rejected")}
                              >
                                Rechazar oferta
                              </button>
                            </>
                          )}

                        {isPendingDecision &&
                          activeMsg.category === "loan_offer" &&
                          activeMsg.ea_player_id && (
                            <>
                              <button
                                type="button"
                                onClick={() =>
                                  openIncomingLoanNegotiation(
                                    activeMsg,
                                    parsedPayload,
                                    linkedSquadPlayer
                                  )
                                }
                              >
                                Negociar
                              </button>
                              <button
                                type="button"
                                className="btn-danger"
                                onClick={() => updateInboxStatus(activeMsg.id, "rejected")}
                              >
                                Rechazar cesión
                              </button>
                            </>
                          )}

                        {isPendingDecision &&
                          activeMsg.category === "renewal_request" &&
                          linkedSquadPlayer && (
                            <>
                              <button
                                type="button"
                                onClick={() => {
                                  updateInboxStatus(activeMsg.id, "accepted");
                                  startContractRenewal(linkedSquadPlayer);
                                }}
                              >
                                Negociar renovación
                              </button>
                              <button
                                type="button"
                                className="btn-secondary"
                                onClick={() => updateInboxStatus(activeMsg.id, "rejected")}
                              >
                                Posponer
                              </button>
                            </>
                          )}

                        {isPendingDecision &&
                          activeMsg.category === "unhappy_player" &&
                          activeMsg.ea_player_id && (
                            <>
                              <button
                                type="button"
                                onClick={async () => {
                                  await sendBridgeAction("loan_list", {
                                    ea_player_id: activeMsg.ea_player_id,
                                    listed: true,
                                  });
                                  await updateInboxStatus(activeMsg.id, "accepted");
                                }}
                              >
                                Declarar cedible
                              </button>
                              <button
                                type="button"
                                className="btn-secondary"
                                onClick={async () => {
                                  await sendBridgeAction("transfer_list", {
                                    ea_player_id: activeMsg.ea_player_id,
                                    listed: true,
                                  });
                                  await updateInboxStatus(activeMsg.id, "accepted");
                                }}
                              >
                                Declarar transferible
                              </button>
                              <button
                                type="button"
                                className="btn-secondary"
                                onClick={async () => {
                                  const cd = liveState?.career_date;
                                  const inGameDate = cd
                                    ? `${cd.day}/${cd.month}/${cd.year}`
                                    : `${refYear}`;
                                  const baseMin = linkedSquadPlayer
                                    ? getLiveMinutes(linkedSquadPlayer)
                                    : 0;
                                  const baseApps = linkedSquadPlayer?.apps ?? 0;
                                  try {
                                    const updatedPromises = await invoke<PlayerPromise[]>(
                                      "create_player_promise",
                                      {
                                        eaPlayerId: activeMsg.ea_player_id,
                                        playerName:
                                          activeMsg.player_name ??
                                          linkedSquadPlayer?.name ??
                                          "Jugador",
                                        promiseType: "playing_time",
                                        baselineMinutes: baseMin,
                                        baselineMatches: baseApps,
                                        targetDeltaMinutes: 180,
                                        inGameDate,
                                      }
                                    );
                                    setPlayerPromises(updatedPromises);
                                  } catch {
                                    // ignore
                                  }
                                  await updateInboxStatus(activeMsg.id, "accepted");
                                  setNoticeModal({
                                    tone: "info",
                                    title: "Promesa registrada",
                                    message: `Has prometido a ${
                                      activeMsg.player_name ?? "tu jugador"
                                    } más minutos (+180' en los próximos 30 días).`,
                                    details: [
                                      "Si cumples su objetivo de minutos, mejorará su compromiso con el club.",
                                      "Si pasa el plazo sin jugar lo prometido, perderá la confianza en ti y pedirá salir.",
                                    ],
                                  });
                                }}
                              >
                                Prometer minutos
                              </button>
                            </>
                          )}

                        {isPendingDecision &&
                          activeMsg.category === "broken_promise" &&
                          activeMsg.ea_player_id && (
                            <>
                              <button
                                type="button"
                                className="btn-danger"
                                onClick={async () => {
                                  await sendBridgeAction("transfer_list", {
                                    ea_player_id: activeMsg.ea_player_id,
                                    listed: true,
                                  });
                                  await updateInboxStatus(activeMsg.id, "accepted");
                                }}
                              >
                                Declarar transferible
                              </button>
                              <button
                                type="button"
                                className="btn-secondary"
                                onClick={async () => {
                                  await sendBridgeAction("loan_list", {
                                    ea_player_id: activeMsg.ea_player_id,
                                    listed: true,
                                  });
                                  await updateInboxStatus(activeMsg.id, "accepted");
                                }}
                              >
                                Declarar cedible
                              </button>
                            </>
                          )}

                        {linkedSquadPlayer && (
                          <button
                            type="button"
                            className="btn-secondary"
                            onClick={() => openSquadPlayerProfile(linkedSquadPlayer)}
                          >
                            Ver ficha
                          </button>
                        )}

                        <button
                          type="button"
                          className="btn-secondary"
                          onClick={() => updateInboxStatus(activeMsg.id, "archived")}
                        >
                          Archivar
                        </button>
                        <button
                          type="button"
                          className="btn-link"
                          onClick={async () => {
                            const id = activeMsg.id;
                            setInboxMessages((prev) => prev.filter((x) => x.id !== id));
                            await invoke("delete_inbox_message", { id }).catch(() => {});
                          }}
                        >
                          Eliminar
                        </button>
                      </div>
                    </>
                  )}
                </div>
              </div>
            </section>
          );
        })()}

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
                <button
                  type="button"
                  className={showInfirmary ? "" : "btn-secondary"}
                  onClick={() => setShowInfirmary((v) => !v)}
                  title="Ver partes médicos activos, rehabilitación e infiltraciones"
                >
                  Enfermería ({activeInjuriesMap.size})
                </button>
                <button type="button" onClick={() => sendBridgeAction("sync_state")}>
                  Refrescar plantilla
                </button>
              </div>
            </header>

            {showInfirmary && (
              <div className="card" style={{ marginBottom: 12 }}>
                <div className="squad-toolbar" style={{ marginBottom: 8 }}>
                  <div>
                    <h3 style={{ margin: 0 }}>Enfermería del Club ({activeInjuriesMap.size} bajas activas)</h3>
                    <small className="muted">
                      Las lesiones y altas médicas se gestionan automáticamente al avanzar días/partidos en EA FC 25 (forma física en 5 durante la baja y restaurada a 95 al recuperarse).
                    </small>
                  </div>
                </div>
                {playerInjuries.filter((i) => i.status === "active").length === 0 ? (
                  <p className="muted" style={{ margin: 0, fontSize: "0.86rem" }}>
                    No hay jugadores lesionados actualmente. Pulsa <strong>Simular parte médico</strong> o avanza días/partidos en EA FC 25.
                  </p>
                ) : (
                  <div className="form-stack" style={{ gap: 8 }}>
                    {playerInjuries
                      .filter((i) => i.status === "active")
                      .map((inj) => (
                        <div
                          key={inj.id}
                          className="inbox-terms-box"
                          style={{ alignItems: "center", justifyContent: "space-between", flexWrap: "wrap" }}
                        >
                          <div>
                            <div className="team-cell" style={{ gap: 8 }}>
                              <span className={`inbox-cat-pill ${inj.severity === "severe" ? "cat-broken_promise" : "cat-unhappy_player"}`}>
                                {inj.severity === "mild" ? "Leve" : inj.severity === "moderate" ? "Moderada" : "Grave"} · {inj.duration_days}d
                              </span>
                              <strong>{inj.player_name}</strong>
                            </div>
                            <small className="muted">
                              {inj.injury_name} · Causa: {inj.cause} · Alta prevista: <strong>{inj.expected_return_date}</strong>
                            </small>
                          </div>
                          <div className="input-row" style={{ gap: 8 }}>
                            <button
                              type="button"
                              className="btn-secondary"
                              onClick={async () => {
                                const cd = liveState?.career_date;
                                const d = cd ? `${cd.day}/${cd.month}/${cd.year}` : `${refYear}`;
                                const updated = await invoke<PlayerInjury[]>("heal_player_injury", {
                                  injuryId: inj.id,
                                  inGameDate: d,
                                });
                                setPlayerInjuries(updated);
                                await applyInjuryBridgeFitness([], [inj.ea_player_id]);
                              }}
                            >
                              Dar alta
                            </button>
                            <button
                              type="button"
                              className="btn-danger"
                              title="Riesgo del 35% de recaída; si funciona vuelve al instante con fitness 85"
                              onClick={async () => {
                                const cd = liveState?.career_date;
                                const d = cd ? `${cd.day}/${cd.month}/${cd.year}` : `${refYear}`;
                                const res = await invoke<RushRecoveryResponse>("rush_player_recovery", {
                                  injuryId: inj.id,
                                  inGameDate: d,
                                });
                                setPlayerInjuries(res.injuries);
                                if (res.outcome === "rushed") {
                                  await sendBridgeAction("set_fitness", {
                                    ea_player_id: inj.ea_player_id,
                                    fitness: 85,
                                  });
                                }
                                setNoticeModal({
                                  tone: res.outcome === "relapse" ? "warning" : "success",
                                  title: res.outcome === "relapse" ? "¡Recaída médica!" : "Infiltración aplicada",
                                  message: res.message,
                                });
                              }}
                            >
                              Infiltrar / Forzar
                            </button>
                          </div>
                        </div>
                      ))}
                  </div>
                )}
              </div>
            )}

            <div className={`table-wrap${dragPlayerId !== null ? " is-dragging-table" : ""}`}>
              <table className="compact-table">
                <thead>
                  <tr>
                    <th style={{ width: 26 }}></th>
                    <th
                      className={`sortable-th${squadSort === null ? " active-sort" : ""}`}
                      onClick={() => setSquadSort(null)}
                      title="Volver al orden de formación / XI inicial"
                    >
                      Rol{squadSort === null && <span className="sort-ind">●</span>}
                    </th>
                    {(
                      [
                        { key: "name", label: "Jugador" },
                        { key: "pos", label: "Pos" },
                        { key: "ovr", label: "OVR" },
                        { key: "pot", label: "POT" },
                        { key: "apps", label: "PJ" },
                        { key: "min", label: "MIN" },
                        { key: "goals", label: "G" },
                        { key: "assists", label: "A" },
                        { key: "xg", label: "xG" },
                        { key: "rating", label: "Nota" },
                        { key: "cards", label: "TA/TR" },
                        { key: "wage", label: "Salario" },
                        { key: "contract", label: "Fin" },
                        { key: "status", label: "Estado" },
                      ] as { key: SquadSortKey; label: string }[]
                    ).map((col) => {
                      const isActive = squadSort?.key === col.key;
                      return (
                        <th
                          key={col.key}
                          className={`sortable-th${isActive ? " active-sort" : ""}`}
                          onClick={() => toggleSquadSort(col.key)}
                          title={`Ordenar por ${col.label}`}
                        >
                          {col.label}
                          {isActive && (
                            <span className="sort-ind">
                              {squadSort.dir === "asc" ? "▲" : "▼"}
                            </span>
                          )}
                        </th>
                      );
                    })}
                  </tr>
                </thead>
                <tbody>
                  {displayedSquad.map(({ player: p, squadIdx: idx }) => {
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
                          style={
                            squadSort !== null
                              ? { opacity: 0.25, cursor: "not-allowed" }
                              : undefined
                          }
                          title={
                            squadSort !== null
                              ? "Pulsa en Rol o Auto-11 para volver al orden manual y arrastrar"
                              : "Mantén pulsado y arrastra para intercambiar posición"
                          }
                          onMouseDown={(e) => {
                            if (squadSort !== null) return;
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
                              <button
                                type="button"
                                className="face-placeholder face-thumb-xs"
                                style={{ padding: 0, border: "none", cursor: "pointer" }}
                                title="Clic para cambiar dorsal (disponibles 1–25 / 26–99)"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  setJerseyModal({
                                    player: p,
                                    value: String(p.jersey ?? ""),
                                  });
                                }}
                              >
                                {p.jersey ?? "—"}
                              </button>
                            )}
                            {face && (
                              <button
                                type="button"
                                className="btn-step"
                                style={{ padding: "1px 5px", fontSize: "0.7rem" }}
                                title="Clic para cambiar dorsal (disponibles 1–25 / 26–99)"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  setJerseyModal({
                                    player: p,
                                    value: String(p.jersey ?? ""),
                                  });
                                }}
                              >
                                #{p.jersey ?? "—"}
                              </button>
                            )}
                            <strong className="ellipsis">{p.name ?? `#${p.playerid}`}</strong>
                            {flag && <img src={flag} alt="" className="flag-icon" />}
                            {p.transfer_listed && (
                              <span
                                className="squad-status-pill is-transfer"
                                title="Declarado transferible"
                              >
                                TRANSF.
                              </span>
                            )}
                            {p.loan_listed && (
                              <span
                                className="squad-status-pill is-loan"
                                title="Declarado cedible"
                              >
                                CEDIBLE
                              </span>
                            )}
                            {activeInjuriesMap.get(p.playerid) && (
                              <span
                                className="inbox-cat-pill cat-broken_promise"
                                title={`${activeInjuriesMap.get(p.playerid)!.injury_name} (alta: ${activeInjuriesMap.get(p.playerid)!.expected_return_date})`}
                              >
                                +{activeInjuriesMap.get(p.playerid)!.duration_days}d
                              </span>
                            )}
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

        {activeTab === "market" && marketViewMode === "history" && (() => {
          const seasons = Array.from(new Set(transferHistory.map((t) => t.season_label)));
          const bySeason = transferHistory.filter(
            (t) => !transferHistorySeason || t.season_label === transferHistorySeason
          );
          const parseDateSortKey = (dStr: string) => {
            const parts = (dStr || "").trim().split("/");
            if (parts.length === 3) {
              const d = Number(parts[0]) || 0;
              const m = Number(parts[1]) || 0;
              const y = Number(parts[2]) || 0;
              return y * 10_000 + m * 100 + d;
            }
            return 0;
          };
          const visible = (
            transferHistoryScope === "club"
              ? bySeason.filter(
                  (t) => t.transfer_type !== "ai_transfer" && t.transfer_type !== "ai_loan"
                )
              : bySeason
          )
            .slice()
            .sort((a, b) => {
              const sCmp = b.season_label.localeCompare(a.season_label);
              if (sCmp !== 0) return sCmp;
              const dCmp = parseDateSortKey(b.in_game_date) - parseDateSortKey(a.in_game_date);
              if (dCmp !== 0) return dCmp;
              return b.id - a.id;
            });
          const totalSpent = bySeason
            .filter((t) => t.transfer_type === "signing")
            .reduce((acc, t) => acc + (t.fee ?? 0), 0);
          const totalEarned = bySeason
            .filter((t) => t.transfer_type === "sale")
            .reduce((acc, t) => acc + (t.fee ?? 0), 0);
          const netBalance = totalEarned - totalSpent;
          const typeLabel = (tp: string) => {
            switch (tp) {
              case "signing":
                return { text: "Fichaje", cls: "cat-renewal_request" };
              case "sale":
                return { text: "Venta", cls: "cat-transfer_offer" };
              case "loan_in":
                return { text: "Cesión (Entrada)", cls: "cat-loan_offer" };
              case "loan_out":
                return { text: "Cesión (Salida)", cls: "cat-unhappy_player" };
              case "free":
                return { text: "Agente libre", cls: "cat-promise_kept" };
              case "release":
                return { text: "Carta de libertad", cls: "cat-broken_promise" };
              case "ai_transfer":
                return { text: "Traspaso IA", cls: "cat-board_report" };
              case "ai_loan":
                return { text: "Cesión IA", cls: "cat-board_report" };
              default:
                return { text: tp, cls: "" };
            }
          };

          return (
            <section className="panel-scroll form-stack">
              <header className="section-head squad-toolbar">
                <div>
                  <h2>HUB de Fichajes · Historial</h2>
                  <small className="muted">
                    Lectura directa de memoria del Modo Carrera (tu club y mercado IA) junto con tus operaciones en Touchline FC.
                  </small>
                </div>
                <div className="squad-toolbar-group">
                  <div className="pill-select">
                    <button
                      type="button"
                      onClick={() => setMarketViewMode("market")}
                    >
                      Mercado de Jugadores
                    </button>
                    <button type="button" className="active">
                      Historial ({transferHistory.length})
                    </button>
                  </div>
                  <div className="pill-select">
                    <button
                      type="button"
                      className={transferHistoryScope === "all" ? "active" : ""}
                      onClick={() => setTransferHistoryScope("all")}
                    >
                      Todos (incl. IA)
                    </button>
                    <button
                      type="button"
                      className={transferHistoryScope === "club" ? "active" : ""}
                      onClick={() => setTransferHistoryScope("club")}
                    >
                      Solo mi club
                    </button>
                  </div>
                  <select
                    value={transferHistorySeason}
                    onChange={(e) => setTransferHistorySeason(e.target.value)}
                  >
                    <option value="">Todas las temporadas</option>
                    {seasons.map((s) => (
                      <option key={s} value={s}>
                        {s}
                      </option>
                    ))}
                  </select>
                </div>
              </header>

              <div className="live-stats-strip">
                <div className="live-stat-card">
                  <span>Movimientos</span>
                  <strong>{visible.length}</strong>
                </div>
                <div className="live-stat-card">
                  <span>Total gastado</span>
                  <strong style={{ color: "#f87171" }}>-{formatMoney(totalSpent)}</strong>
                </div>
                <div className="live-stat-card">
                  <span>Total ingresado</span>
                  <strong style={{ color: "#4ade80" }}>+{formatMoney(totalEarned)}</strong>
                </div>
                <div className="live-stat-card">
                  <span>Balance neto</span>
                  <strong style={{ color: netBalance >= 0 ? "#4ade80" : "#f87171" }}>
                    {netBalance >= 0 ? "+" : ""}
                    {formatMoney(netBalance)}
                  </strong>
                </div>
              </div>

              <div className="table-wrap">
                <table className="compact-table">
                  <thead>
                    <tr>
                      <th>Fecha / Temp.</th>
                      <th>Operación</th>
                      <th>Jugador</th>
                      <th>Origen</th>
                      <th>Destino</th>
                      <th className="num">Importe</th>
                      <th className="num">Salario</th>
                      <th>Detalles</th>
                    </tr>
                  </thead>
                  <tbody>
                    {visible.length === 0 ? (
                      <tr>
                        <td colSpan={8} className="muted">
                          Todavía no hay fichajes ni ventas registrados en esta carrera.
                        </td>
                      </tr>
                    ) : (
                      visible.map((t) => {
                        const tl = typeLabel(t.transfer_type);
                        return (
                          <tr key={t.id}>
                            <td className="muted">
                              {t.in_game_date || "—"} · <small>{t.season_label}</small>
                            </td>
                            <td>
                              <span className={`inbox-cat-pill ${tl.cls}`}>{tl.text}</span>
                            </td>
                            <td>
                              <strong>{t.player_name}</strong>
                            </td>
                            <td>
                              <div className="team-cell">
                                {getCrestUrl(assets, t.from_team_id) && (
                                  <img
                                    src={getCrestUrl(assets, t.from_team_id)!}
                                    alt=""
                                    className="club-crest-xs"
                                  />
                                )}
                                <span>{t.from_team_name || "Agente libre"}</span>
                              </div>
                            </td>
                            <td>
                              <div className="team-cell">
                                {getCrestUrl(assets, t.to_team_id) && (
                                  <img
                                    src={getCrestUrl(assets, t.to_team_id)!}
                                    alt=""
                                    className="club-crest-xs"
                                  />
                                )}
                                <span>{t.to_team_name || "Agente libre"}</span>
                              </div>
                            </td>
                            <td className="num">
                              {t.fee > 0 ? (
                                <strong
                                  style={{
                                    color: t.transfer_type === "sale" ? "#4ade80" : "#f87171",
                                  }}
                                >
                                  {t.transfer_type === "sale" ? "+" : "-"}
                                  {formatMoney(t.fee)}
                                </strong>
                              ) : (
                                "—"
                              )}
                            </td>
                            <td className="num muted">
                              {t.wage > 0 ? `${formatMoney(t.wage)}/sem` : "—"}
                            </td>
                            <td className="muted">{t.notes || "—"}</td>
                          </tr>
                        );
                      })
                    )}
                  </tbody>
                </table>
              </div>
            </section>
          );
        })()}

        {activeTab === "market" && marketViewMode === "market" && (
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
                <div className="squad-toolbar-group">
                  <div className="pill-select">
                    <button type="button" className="active">
                      Mercado
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        refreshTransferHistory();
                        setMarketViewMode("history");
                      }}
                    >
                      Historial ({transferHistory.length})
                    </button>
                  </div>
                  <span className="badge">{players.length} resultados</span>
                </div>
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

        {activeTab === "leagues" && (() => {
          const liveLeagues = (liveState?.standings ?? []).filter(
            (l) => (l.is_women ? 1 : 0) === genderMode
          );
          const sourceLeagues =
            leaguesViewMode === "history"
              ? historyStandings.filter((l) => (l.is_women ? 1 : 0) === genderMode)
              : liveLeagues;
          const activeStanding =
            sourceLeagues.find((l) => l.league_id === standingsLeagueId) ??
            sourceLeagues.find((l) => l.league_id === liveState?.user_league_id) ??
            sourceLeagues[0] ??
            null;

          return (
            <section className="panel-scroll form-stack">
              <header className="section-head squad-toolbar">
                <div>
                  <h2>Ligas y Clasificaciones</h2>
                  <small className="muted">
                    Consulta las tablas reales en vivo de EA FC 25, archívalas por temporada o
                    explora el directorio de clubes.
                  </small>
                </div>
                <div className="pill-select">
                  <button
                    type="button"
                    className={leaguesViewMode === "standings" ? "active" : ""}
                    onClick={() => setLeaguesViewMode("standings")}
                  >
                    Clasificación en Vivo
                  </button>
                  <button
                    type="button"
                    className={leaguesViewMode === "history" ? "active" : ""}
                    onClick={() => setLeaguesViewMode("history")}
                  >
                    Histórico ({historySeasons.length})
                  </button>
                  <button
                    type="button"
                    className={leaguesViewMode === "directory" ? "active" : ""}
                    onClick={() => setLeaguesViewMode("directory")}
                  >
                    Directorio
                  </button>
                </div>
              </header>

              {leaguesViewMode !== "directory" && (
                <>
                  <header className="toolbar squad-toolbar">
                    <div className="squad-toolbar-group">
                      {leaguesViewMode === "history" && (
                        <select
                          value={selectedHistorySeason}
                          onChange={async (e) => {
                            const s = e.target.value;
                            setSelectedHistorySeason(s);
                            await refreshStandingsHistory(s);
                          }}
                        >
                          {historySeasons.length === 0 ? (
                            <option value="">Sin temporadas guardadas</option>
                          ) : (
                            historySeasons.map((s) => (
                              <option key={s} value={s}>
                                Temporada {s}
                              </option>
                            ))
                          )}
                        </select>
                      )}
                      <select
                        value={activeStanding?.league_id ?? ""}
                        onChange={(e) =>
                          setStandingsLeagueId(e.target.value ? Number(e.target.value) : null)
                        }
                      >
                        {sourceLeagues.length === 0 ? (
                          <option value="">Sin ligas sincronizadas</option>
                        ) : (
                          sourceLeagues.map((l) => (
                            <option key={l.league_id} value={l.league_id}>
                              {l.league_name} ({l.teams.length})
                            </option>
                          ))
                        )}
                      </select>
                    </div>

                    {leaguesViewMode === "standings" && (
                      <div className="squad-toolbar-group">
                        <button
                          type="button"
                          className="btn-secondary"
                          onClick={handleSaveStandingsSnapshot}
                          disabled={liveLeagues.length === 0}
                        >
                          Guardar en Histórico
                        </button>
                        <button
                          type="button"
                          onClick={() => sendBridgeAction("sync_state")}
                        >
                          Sincronizar FC 25
                        </button>
                      </div>
                    )}
                  </header>

                  {!activeStanding ? (
                    <div className="card">
                      <p className="muted" style={{ margin: 0 }}>
                        {leaguesViewMode === "history"
                          ? "Aún no has guardado ninguna temporada en el histórico. Usa 'Guardar en Histórico' desde Clasificación en Vivo."
                          : "Carga tu Modo Carrera en EA FC 25 y pulsa 'Sincronizar FC 25' para ver las clasificaciones reales de todas las ligas."}
                      </p>
                    </div>
                  ) : (
                    <div className="league-hub-grid">
                      <div className="table-wrap">
                        <table className="compact-table">
                          <thead>
                            <tr>
                              <th style={{ width: 42 }}>Pos</th>
                              <th>Club</th>
                              <th>PJ</th>
                              <th>G</th>
                              <th>E</th>
                              <th>P</th>
                              <th>GF</th>
                              <th>GC</th>
                              <th>DG</th>
                              <th>Pts</th>
                            </tr>
                          </thead>
                          <tbody>
                            {activeStanding.teams.map((tm, idx) => {
                              const crest = getCrestUrl(assets, tm.team_id);
                              const isUser = tm.team_id === liveState?.user_team_id;
                              return (
                                <tr
                                  key={tm.team_id}
                                  className={isUser ? "user-club-row" : undefined}
                                >
                                  <td className="num standings-pos">{idx + 1}</td>
                                  <td>
                                    <div className="team-cell">
                                      {crest && (
                                        <img src={crest} alt="" className="club-crest-xs" />
                                      )}
                                      <strong>{tm.name}</strong>
                                    </div>
                                  </td>
                                  <td className="num">{tm.played}</td>
                                  <td className="num">{tm.won}</td>
                                  <td className="num muted">{tm.drawn}</td>
                                  <td className="num muted">{tm.lost}</td>
                                  <td className="num muted">{tm.gf}</td>
                                  <td className="num muted">{tm.ga}</td>
                                  <td className="num">
                                    {tm.gd > 0 ? `+${tm.gd}` : tm.gd}
                                  </td>
                                  <td className="num standings-pts">{tm.pts}</td>
                                </tr>
                              );
                            })}
                          </tbody>
                        </table>
                      </div>

                      <div className="card form-stack">
                        <h3 className="profile-section-title">
                          Estadísticas de {activeStanding.league_name}
                        </h3>
                        <div className="leader-tabs">
                          {(
                            [
                              { id: "scorers", label: "Goleadores" },
                              { id: "assisters", label: "Asistentes" },
                              { id: "clean_sheets", label: "P. a Cero" },
                              { id: "yellows", label: "Amarillas" },
                              { id: "reds", label: "Rojas" },
                              { id: "ratings", label: "Mejor Nota" },
                            ] as const
                          ).map((tab) => (
                            <button
                              key={tab.id}
                              type="button"
                              className={leaderCategory === tab.id ? "active" : ""}
                              onClick={() => setLeaderCategory(tab.id)}
                            >
                              {tab.label}
                            </button>
                          ))}
                        </div>

                        {(() => {
                          const list = activeStanding.leaders?.[leaderCategory] ?? [];
                          if (list.length === 0) {
                            return (
                              <p className="muted" style={{ margin: 0, fontSize: "0.84rem" }}>
                                Sin estadísticas registradas todavía en esta categoría para{" "}
                                {activeStanding.league_name}.
                              </p>
                            );
                          }
                          const valHeader =
                            leaderCategory === "scorers"
                              ? "Goles"
                              : leaderCategory === "assisters"
                                ? "Asist."
                                : leaderCategory === "clean_sheets"
                                  ? "P. Cero"
                                  : leaderCategory === "yellows"
                                    ? "TA"
                                    : leaderCategory === "reds"
                                      ? "TR"
                                      : "Nota";
                          return (
                            <div className="table-wrap">
                              <table className="compact-table">
                                <thead>
                                  <tr>
                                    <th style={{ width: 32 }}>#</th>
                                    <th>Jugador</th>
                                    <th>Club</th>
                                    <th>PJ</th>
                                    <th>{valHeader}</th>
                                  </tr>
                                </thead>
                                <tbody>
                                  {list.map((it, rIdx) => {
                                    const crest = getCrestUrl(assets, it.team_id);
                                    const isUser = it.team_id === liveState?.user_team_id;
                                    return (
                                      <tr
                                        key={`${it.player_id}-${rIdx}`}
                                        className={isUser ? "user-club-row" : undefined}
                                      >
                                        <td className="num muted">{rIdx + 1}</td>
                                        <td>
                                          <strong>{it.name}</strong>
                                        </td>
                                        <td>
                                          <div className="team-cell">
                                            {crest && (
                                              <img
                                                src={crest}
                                                alt=""
                                                className="club-crest-xs"
                                              />
                                            )}
                                            <span className="muted">{it.team_name}</span>
                                          </div>
                                        </td>
                                        <td className="num muted">{it.apps}</td>
                                        <td className="num leader-val">
                                          {leaderCategory === "ratings"
                                            ? formatMatchRating(it.value)
                                            : Math.round(it.value)}
                                        </td>
                                      </tr>
                                    );
                                  })}
                                </tbody>
                              </table>
                            </div>
                          );
                        })()}
                      </div>
                    </div>
                  )}

                  {activeStanding && (() => {
                    const tallyMap = new Map<
                      number,
                      { team_id: number; team_name: string; titles: number }
                    >();
                    for (const ch of leagueChampions) {
                      const cur = tallyMap.get(ch.ea_team_id) ?? {
                        team_id: ch.ea_team_id,
                        team_name: ch.team_name,
                        titles: 0,
                      };
                      cur.titles += 1;
                      tallyMap.set(ch.ea_team_id, cur);
                    }
                    const tally = Array.from(tallyMap.values()).sort(
                      (a, b) => b.titles - a.titles || a.team_name.localeCompare(b.team_name, "es")
                    );
                    return (
                      <div className="card form-stack">
                        <div className="squad-toolbar">
                          <div>
                            <h3 className="profile-section-title" style={{ marginBottom: 2 }}>
                              Historial de Campeones — {activeStanding.league_name}
                            </h3>
                            <small className="muted">
                              Palmarés histórico de clubes ganadores de la liga con su escudo.
                            </small>
                          </div>
                          <form
                            className="squad-toolbar-group"
                            onSubmit={async (e) => {
                              e.preventDefault();
                              const tid =
                                Number(newChampTeamId) ||
                                activeStanding.teams[0]?.team_id ||
                                0;
                              const tm = activeStanding.teams.find((t) => t.team_id === tid);
                              if (!tm || !newChampSeason.trim()) return;
                              await invoke("add_league_champion", {
                                eaLeagueId: activeStanding.league_id,
                                seasonLabel: newChampSeason.trim(),
                                eaTeamId: tm.team_id,
                                teamName: tm.name,
                              });
                              await refreshLeagueChampions(activeStanding.league_id);
                            }}
                          >
                            <input
                              type="text"
                              value={newChampSeason}
                              onChange={(e) => setNewChampSeason(e.target.value)}
                              placeholder="2041/42"
                              style={{ width: 88, padding: "6px 8px" }}
                            />
                            <select
                              value={newChampTeamId || String(activeStanding.teams[0]?.team_id ?? "")}
                              onChange={(e) => setNewChampTeamId(e.target.value)}
                            >
                              {activeStanding.teams.map((t) => (
                                <option key={t.team_id} value={t.team_id}>
                                  {t.name}
                                </option>
                              ))}
                            </select>
                            <button type="submit" className="btn-secondary">
                              + Añadir campeón
                            </button>
                          </form>
                        </div>

                        {tally.length > 0 && (
                          <div className="champions-tally">
                            {tally.map((t) => {
                              const crest = getCrestUrl(assets, t.team_id);
                              return (
                                <div key={t.team_id} className="champion-tally-chip">
                                  {crest && (
                                    <img src={crest} alt="" className="club-crest-xs" />
                                  )}
                                  <span>{t.team_name}</span>
                                  <strong>×{t.titles}</strong>
                                </div>
                              );
                            })}
                          </div>
                        )}

                        {leagueChampions.length === 0 ? (
                          <p className="muted" style={{ margin: 0, fontSize: "0.85rem" }}>
                            No hay campeones registrados todavía para {activeStanding.league_name}.
                            Añade el primer ganador arriba.
                          </p>
                        ) : (
                          <div className="champions-grid">
                            {leagueChampions.map((ch) => {
                              const crest = getCrestUrl(assets, ch.ea_team_id);
                              return (
                                <div
                                  key={`${ch.season_label}-${ch.ea_team_id}`}
                                  className="champion-season-card"
                                >
                                  <div className="team-cell">
                                    {crest && (
                                      <img src={crest} alt="" className="club-crest-xs" />
                                    )}
                                    <strong>{ch.team_name}</strong>
                                  </div>
                                  <div className="squad-toolbar-group">
                                    <span className="champion-season-badge">
                                      {ch.season_label}
                                    </span>
                                    <button
                                      type="button"
                                      className="btn-link"
                                      title="Eliminar registro"
                                      onClick={async () => {
                                        await invoke("delete_league_champion", {
                                          eaLeagueId: activeStanding.league_id,
                                          seasonLabel: ch.season_label,
                                        });
                                        await refreshLeagueChampions(activeStanding.league_id);
                                      }}
                                    >
                                      ✕
                                    </button>
                                  </div>
                                </div>
                              );
                            })}
                          </div>
                        )}
                      </div>
                    );
                  })()}
                </>
              )}

              {leaguesViewMode === "directory" && (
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
            </section>
          );
        })()}

        {activeTab === "calendar" && (() => {
          const cd = liveState?.career_date;
          const isSummerOpen = cd ? cd.month === 7 || cd.month === 8 : false;
          const isWinterOpen = cd ? cd.month === 1 : false;
          const isDeadlineDay = cd
            ? (cd.month === 8 && cd.day === 31) || (cd.month === 1 && cd.day === 31)
            : false;

          const daysInMonth = new Date(calViewYear, calViewMonth, 0).getDate();
          // Lunes = 0 ... Domingo = 6
          const firstJsDay = new Date(calViewYear, calViewMonth - 1, 1).getDay();
          const leadingEmpty = (firstJsDay + 6) % 7;

          const fixtures = liveState?.fixtures ?? [];
          const fixturesInMonth = fixtures.filter(
            (f) => f.year === calViewYear && f.month === calViewMonth
          );

          const shiftCalMonth = (delta: number) => {
            let m = calViewMonth + delta;
            let y = calViewYear;
            if (m < 1) {
              m = 12;
              y -= 1;
            } else if (m > 12) {
              m = 1;
              y += 1;
            }
            setCalViewYear(y);
            setCalViewMonth(m);
          };

          const hasExactHour = typeof cd?.hour === "number" && cd.hour >= 0 && cd.hour <= 24;
          const hoursLeft = hasExactHour ? Math.max(0, 24 - (cd!.hour as number)) : 24;
          const minsLeft =
            hasExactHour && typeof cd?.minute === "number" && cd.minute > 0
              ? 60 - cd.minute
              : 0;
          const clockText = hasExactHour
            ? `${String(minsLeft > 0 ? Math.max(0, hoursLeft - 1) : hoursLeft).padStart(2, "0")}:${String(minsLeft).padStart(2, "0")}`
            : "24:00 → 00:00";

          return (
            <section className="panel-scroll form-stack">
              <header className="section-head">
                <div>
                  <h2>Calendario del Modo Carrera</h2>
                  <small className="muted">
                    {cd
                      ? `Fecha actual en EA FC 25: ${cd.day} de ${MONTH_NAMES_ES[cd.month - 1] ?? cd.month} de ${cd.year}`
                      : "Carga tu Modo Carrera y pulsa Sincronizar FC 25 para ver la fecha actual."}
                  </small>
                </div>
                <div className="squad-toolbar-group">
                  {cd && (
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={() => {
                        setCalViewYear(cd.year);
                        setCalViewMonth(cd.month);
                      }}
                    >
                      Ir a hoy ({cd.day}/{cd.month}/{cd.year})
                    </button>
                  )}
                  <button type="button" onClick={() => sendBridgeAction("sync_state")}>
                    Sincronizar FC 25
                  </button>
                </div>
              </header>

              {isDeadlineDay && cd && (
                <div className="deadline-banner">
                  <div>
                    <strong style={{ color: "#fbbf24", fontSize: "1.02rem" }}>
                      ÚLTIMO DÍA DE MERCADO (DEADLINE DAY)
                    </strong>
                    <div className="muted" style={{ fontSize: "0.86rem", marginTop: 2 }}>
                      {cd.month === 8 ? "Cierre de mercado de verano" : "Cierre de mercado de invierno"} ·{" "}
                      El reloj corre hasta las <strong>00:00</strong>.
                    </div>
                  </div>
                  <div className="deadline-clock">
                    <span className="deadline-clock-digits">{clockText}</span>
                    <small className="muted">
                      {hasExactHour ? "Tiempo restante hasta 00:00" : "Ventana de 24h activa"}
                    </small>
                  </div>
                </div>
              )}

              {!isDeadlineDay && cd && (
                <div className="card" style={{ padding: "10px 14px" }}>
                  <strong>
                    {isSummerOpen
                      ? `Mercado de Verano abierto (${31 - cd.day} día(s) para el cierre)`
                      : isWinterOpen
                        ? `Mercado de Invierno abierto (${31 - cd.day} día(s) para el cierre)`
                        : "Mercado de fichajes cerrado"}
                  </strong>
                  <small className="muted" style={{ display: "block", marginTop: 2 }}>
                    {isSummerOpen
                      ? "El 31 de Agosto se activará el reloj de 24h hasta las 00:00."
                      : isWinterOpen
                        ? "El 31 de Enero se activará el reloj de 24h hasta las 00:00."
                        : cd.month < 7
                          ? "Próxima ventana: 1 de Julio (Mercado de Verano)."
                          : "Próxima ventana: 1 de Enero (Mercado de Invierno)."}
                  </small>
                </div>
              )}

              <div className="calendar-split">
                <div className="card">
                  <div className="cal-nav">
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={() => shiftCalMonth(-1)}
                    >
                      ← Mes anterior
                    </button>
                    <strong>
                      {MONTH_NAMES_ES[calViewMonth - 1] ?? calViewMonth} {calViewYear}
                    </strong>
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={() => shiftCalMonth(1)}
                    >
                      Mes siguiente →
                    </button>
                  </div>

                  <div className="cal-grid">
                    {["Lun", "Mar", "Mié", "Jue", "Vie", "Sáb", "Dom"].map((d) => (
                      <div key={d} className="cal-weekday">
                        {d}
                      </div>
                    ))}
                    {Array.from({ length: leadingEmpty }, (_, i) => (
                      <div key={`empty-${i}`} className="cal-day is-empty" />
                    ))}
                    {Array.from({ length: daysInMonth }, (_, i) => {
                      const dNum = i + 1;
                      const isToday =
                        cd?.year === calViewYear &&
                        cd?.month === calViewMonth &&
                        cd?.day === dNum;
                      const isDayDeadline =
                        (calViewMonth === 8 && dNum === 31) ||
                        (calViewMonth === 1 && dNum === 31);
                      const dayFixtures = fixturesInMonth.filter((f) => f.day === dNum);
                      const cls = [
                        "cal-day",
                        isToday ? "is-today" : "",
                        isDayDeadline ? "is-deadline" : "",
                      ]
                        .filter(Boolean)
                        .join(" ");
                      return (
                        <div key={dNum} className={cls}>
                          <div className="cal-day-head">
                            <span>{dNum}</span>
                            {isToday && <span className="cal-tag cal-tag-today">HOY</span>}
                          </div>
                          {isDayDeadline && (
                            <span className="cal-tag cal-tag-deadline">
                              DEADLINE 24h
                            </span>
                          )}
                          {dayFixtures.map((fx, fi) => {
                            const rival = fx.is_home ? fx.away_name : fx.home_name;
                            const prefix = fx.is_home ? "vs" : "@";
                            return (
                              <span
                                key={fi}
                                className="cal-tag cal-tag-match"
                                title={`${fx.comp_name}: ${fx.home_name} - ${fx.away_name}`}
                              >
                                {prefix} {rival}
                              </span>
                            );
                          })}
                        </div>
                      );
                    })}
                  </div>
                </div>

                <div className="card form-stack">
                  <h3 className="profile-section-title">Próximos Partidos</h3>
                  {fixtures.length === 0 ? (
                    <p className="muted" style={{ margin: 0, fontSize: "0.84rem" }}>
                      EA FC 25 no expone las fechas de los próximos partidos de Modo Carrera en{" "}
                      <code>LE.db</code>. Aquí aparecerán los cruces sorteados (abajo) y el
                      historial de partidos que vayas completando.
                    </p>
                  ) : (
                    <ul className="fixture-list">
                      {fixtures.slice(0, 10).map((fx, idx) => (
                        <li key={idx} className="fixture-item">
                          <div className="fixture-item-top">
                            <span>
                              {fx.day}/{fx.month}/{fx.year}
                              {fx.match_time ? ` · ${fx.match_time}` : ""}
                            </span>
                            <span>{fx.comp_name}</span>
                          </div>
                          <strong>
                            {fx.home_name}{" "}
                            {fx.played && fx.home_goals !== null && fx.away_goals !== null
                              ? `${fx.home_goals} - ${fx.away_goals}`
                              : "vs"}{" "}
                            {fx.away_name}
                          </strong>
                        </li>
                      ))}
                    </ul>
                  )}

                  {(liveState?.matchups?.length ?? 0) > 0 && (
                    <div style={{ borderTop: "1px solid var(--border)", paddingTop: 10 }}>
                      <h4 style={{ margin: "0 0 8px", fontSize: "0.85rem" }}>
                        Cruces de Competición (sin fecha asignada)
                      </h4>
                      <ul className="fixture-list">
                        {liveState!.matchups!.slice(0, 8).map((mx, idx) => (
                          <li key={idx} className="fixture-item">
                            <div className="fixture-item-top">
                              <span>{mx.is_home ? "Local" : "Visitante"}</span>
                              <span>{mx.comp_name}</span>
                            </div>
                            <strong>
                              {mx.home_name} vs {mx.away_name}
                            </strong>
                          </li>
                        ))}
                      </ul>
                    </div>
                  )}

                  <div style={{ borderTop: "1px solid var(--border)", paddingTop: 10 }}>
                    <h4 style={{ margin: "0 0 8px", fontSize: "0.85rem" }}>
                      Fechas clave de mercado
                    </h4>
                    <ul className="fixture-list">
                      <li className="fixture-item">
                        <div className="fixture-item-top">
                          <span>1 Jul – 31 Ago</span>
                          <span>Verano</span>
                        </div>
                        <small className="muted">
                          Último día (31 Ago): reloj de 24h hasta las 00:00.
                        </small>
                      </li>
                      <li className="fixture-item">
                        <div className="fixture-item-top">
                          <span>1 Ene – 31 Ene</span>
                          <span>Invierno</span>
                        </div>
                        <small className="muted">
                          Último día (31 Ene): reloj de 24h hasta las 00:00.
                        </small>
                      </li>
                    </ul>
                  </div>
                </div>
              </div>
            </section>
          );
        })()}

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
                  toggleSquadListing(p.playerid, "transfer_list", !p.transfer_listed);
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
                  toggleSquadListing(p.playerid, "loan_list", !p.loan_listed);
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
                  recordClubTransfer({
                    eaPlayerId: p.playerid,
                    playerName: p.name ?? `#${p.playerid}`,
                    fromTeamId: liveState?.user_team_id ?? null,
                    fromTeamName: liveState?.user_team_name ?? overview?.career_name ?? "Mi Club",
                    toTeamId: null,
                    toTeamName: "Agente libre",
                    fee: 0,
                    wage: p.wage ?? 0,
                    transferType: "release",
                    notes: "Carta de libertad",
                  });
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
                    <div className="input-row" style={{ alignItems: "center", gap: 8 }}>
                      <strong className="money-big">{formatMoney(transferModal.fee)}</strong>
                      <input
                        type="number"
                        min={100000}
                        step={100000}
                        value={transferModal.fee}
                        onChange={(e) =>
                          setTransferModal({
                            ...transferModal,
                            fee: Math.max(100_000, Number(e.target.value) || 100_000),
                          })
                        }
                        style={{ width: 130, textAlign: "right" }}
                        title="Escribir importe exacto en €"
                      />
                    </div>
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
                      { label: "+20 M€", delta: 20_000_000 },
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
                    <div className="input-row" style={{ alignItems: "center", gap: 8 }}>
                      <strong className="money-big">
                        {formatMoney(transferModal.wage)}/sem
                      </strong>
                      <input
                        type="number"
                        min={1000}
                        step={500}
                        value={transferModal.wage}
                        onChange={(e) =>
                          setTransferModal({
                            ...transferModal,
                            wage: Math.max(1_000, Number(e.target.value) || 1_000),
                          })
                        }
                        style={{ width: 115, textAlign: "right" }}
                        title="Escribir salario semanal exacto en €"
                      />
                    </div>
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
                      { label: "+50 K€", delta: 50_000 },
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
                      await recordClubTransfer({
                        eaPlayerId: m.player.ea_player_id ?? 0,
                        playerName: m.player.full_name,
                        fromTeamId: m.player.ea_team_id ?? null,
                        fromTeamName: m.player.team_name ?? "Agente libre",
                        toTeamId: liveState?.user_team_id ?? null,
                        toTeamName: liveState?.user_team_name ?? overview?.career_name ?? "Mi Club",
                        fee: m.fee,
                        wage: m.wage,
                        transferType: m.fee > 0 ? "signing" : "free",
                        notes: `${m.years} años${m.sellOnPct > 0 ? ` · ${m.sellOnPct}% futura venta` : ""}`,
                      });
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
                      await recordClubTransfer({
                        eaPlayerId: m.player.ea_player_id ?? 0,
                        playerName: m.player.full_name,
                        fromTeamId: m.player.ea_team_id ?? null,
                        fromTeamName: m.player.team_name ?? "Club origen",
                        toTeamId: liveState?.user_team_id ?? null,
                        toTeamName: liveState?.user_team_name ?? overview?.career_name ?? "Mi Club",
                        fee: 0,
                        wage: m.player.wage_est,
                        transferType: "loan_in",
                        notes: `Cesión ${m.loanMonths} meses`,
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
        const usedNumbers = new Set(
          orderedSquad
            .filter((o) => o.playerid !== jerseyModal.player.playerid && o.jersey)
            .map((o) => o.jersey!)
        );
        const available1to25: number[] = [];
        for (let n = 1; n <= 25; n++) {
          if (!isGk && (n === 1 || n === 13)) continue;
          if (!usedNumbers.has(n)) available1to25.push(n);
        }
        const available26to99: number[] = [];
        for (let n = 26; n <= 99; n++) {
          if (!usedNumbers.has(n)) available26to99.push(n);
        }
        const showingFallback26to99 = available1to25.length === 0;
        const displayedChoices = showingFallback26to99 ? available26to99 : available1to25;
        const conflict = orderedSquad.find(
          (o) =>
            o.playerid !== jerseyModal.player.playerid && o.jersey === parsedNum
        );
        return (
          <div className="modal-backdrop" onClick={() => setJerseyModal(null)}>
            <div className="card modal" onClick={(e) => e.stopPropagation()} style={{ maxWidth: 520 }}>
              <h3>
                Cambiar dorsal · {jerseyModal.player.name ?? `#${jerseyModal.player.playerid}`}
              </h3>
              <p className="muted">
                Posición:{" "}
                <strong>{posIdToLabel(jerseyModal.player.position_id)}</strong> ·{" "}
                {isGk
                  ? "Portero: dorsales recomendados 1, 13 o 25."
                  : "Jugador de campo: dorsales 2–25 (1 y 13 reservados a porteros)."}
              </p>

              <div style={{ marginBottom: 10 }}>
                <span className="filter-label" style={{ display: "block", marginBottom: 6 }}>
                  {showingFallback26to99
                    ? `Sin dorsales libres del 1–25 · Disponibles del 26–99 (${available26to99.length})`
                    : `Dorsales disponibles del 1–25 (${available1to25.length})`}
                </span>
                <div
                  className="pill-select"
                  style={{
                    flexWrap: "wrap",
                    maxHeight: 160,
                    overflowY: "auto",
                    gap: 6,
                  }}
                >
                  {displayedChoices.map((n) => (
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
              </div>

              <label>
                <span>Número manual (1–99)</span>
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
                    const pname = jerseyModal.player.name ?? `#${pid}`;
                    setJerseyModal(null);
                    setLiveState((prev) =>
                      prev
                        ? {
                            ...prev,
                            squad: prev.squad.map((sp) =>
                              sp.playerid === pid ? { ...sp, jersey: parsedNum } : sp
                            ),
                          }
                        : prev
                    );
                    const ok = await sendBridgeAction("set_jersey_number", {
                      updates: [{ ea_player_id: pid, jersey: parsedNum }],
                    });
                    if (ok) {
                      setNoticeModal({
                        tone: "success",
                        title: "Dorsal actualizado",
                        message: `Se ha asignado el dorsal #${parsedNum} a ${pname}.`,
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

      {incomingTransferModal && (
        <div className="modal-backdrop" onClick={() => setIncomingTransferModal(null)}>
          <div className="card modal" onClick={(e) => e.stopPropagation()} style={{ maxWidth: 540 }}>
            <div className="squad-toolbar" style={{ marginBottom: 10 }}>
              <div className="team-cell">
                {getCrestUrl(assets, incomingTransferModal.buyerTeamId) && (
                  <img
                    src={getCrestUrl(assets, incomingTransferModal.buyerTeamId)!}
                    alt=""
                    className="club-crest-sm"
                  />
                )}
                <div>
                  <h3 style={{ margin: 0 }}>Negociar venta · {incomingTransferModal.playerName}</h3>
                  <small className="muted">
                    Club comprador: <strong>{incomingTransferModal.buyerTeamName}</strong> · Paciencia:{" "}
                    {"●".repeat(Math.max(0, incomingTransferModal.patienceLeft))}
                    {"○".repeat(Math.max(0, 3 - incomingTransferModal.patienceLeft))}
                  </small>
                </div>
              </div>
            </div>

            <div className="inbox-terms-box" style={{ marginBottom: 12 }}>
              <div>
                <small className="muted" style={{ display: "block" }}>Oferta actual del club</small>
                <strong style={{ color: "var(--accent)", fontSize: "1.1rem" }}>
                  +{formatMoney(incomingTransferModal.currentOffer)}
                </strong>
              </div>
              <div>
                <small className="muted" style={{ display: "block" }}>Tu contraoferta</small>
                <strong style={{ fontSize: "1.1rem" }}>
                  +{formatMoney(incomingTransferModal.askedFee)}
                </strong>
              </div>
              <div>
                <small className="muted" style={{ display: "block" }}>Futura venta</small>
                <strong>{incomingTransferModal.sellOnPct}%</strong>
              </div>
            </div>

            <p className="muted" style={{ fontSize: "0.86rem", marginBottom: 12 }}>
              {incomingTransferModal.replyMessage}
            </p>

            {incomingTransferModal.status === "negotiating" && (
              <div className="form-stack" style={{ marginBottom: 14 }}>
                <div className="money-control">
                  <div className="money-head">
                    <span>Precio solicitado</span>
                    <div className="input-row" style={{ alignItems: "center", gap: 8 }}>
                      <strong className="money-big">
                        {formatMoney(incomingTransferModal.askedFee)}
                      </strong>
                      <input
                        type="number"
                        min={100000}
                        step={100000}
                        value={incomingTransferModal.askedFee}
                        onChange={(e) =>
                          setIncomingTransferModal((prev) =>
                            prev
                              ? {
                                  ...prev,
                                  askedFee: Math.max(100_000, Number(e.target.value) || 100_000),
                                }
                              : null
                          )
                        }
                        style={{ width: 135, textAlign: "right" }}
                        title="Escribir importe exacto en €"
                      />
                    </div>
                  </div>
                  <input
                    type="range"
                    min={Math.max(100_000, Math.round(incomingTransferModal.initialOffer * 0.5))}
                    max={Math.max(
                      incomingTransferModal.initialOffer + 40_000_000,
                      Math.round(incomingTransferModal.maxFee * 1.6)
                    )}
                    step={250000}
                    value={incomingTransferModal.askedFee}
                    onChange={(e) =>
                      setIncomingTransferModal((prev) =>
                        prev ? { ...prev, askedFee: Number(e.target.value) } : null
                      )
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
                      { label: "+20 M€", delta: 20_000_000 },
                    ].map((b) => (
                      <button
                        key={b.label}
                        type="button"
                        className="btn-step"
                        onClick={() =>
                          setIncomingTransferModal((prev) =>
                            prev
                              ? {
                                  ...prev,
                                  askedFee: Math.max(100_000, prev.askedFee + b.delta),
                                }
                              : null
                          )
                        }
                      >
                        {b.label}
                      </button>
                    ))}
                  </div>
                </div>

                <label>
                  Cláusula de futura venta (%)
                  <div className="pill-select">
                    {[0, 10, 15, 20].map((pct) => (
                      <button
                        key={pct}
                        type="button"
                        className={incomingTransferModal.sellOnPct === pct ? "active" : ""}
                        onClick={() =>
                          setIncomingTransferModal((prev) =>
                            prev ? { ...prev, sellOnPct: pct } : null
                          )
                        }
                      >
                        {pct}%
                      </button>
                    ))}
                  </div>
                </label>
              </div>
            )}

            <div className="modal-actions" style={{ flexWrap: "wrap" }}>
              {incomingTransferModal.status !== "rejected" && (
                <button
                  type="button"
                  onClick={async () => {
                    const m = incomingTransferModal;
                    const finalFee = m.status === "agreed" ? m.askedFee : m.currentOffer;
                    setIncomingTransferModal(null);
                    const ok = await sendBridgeAction("sell_player", {
                      ea_player_id: m.eaPlayerId,
                      to_team_id: m.buyerTeamId,
                      from_team_id: liveState?.user_team_id ?? 0,
                      fee: finalFee,
                      wage: m.playerWage,
                      contract_years: 4,
                    });
                    await updateInboxStatus(m.msg.id, "accepted");
                    await recordClubTransfer({
                      eaPlayerId: m.eaPlayerId,
                      playerName: m.playerName,
                      fromTeamId: liveState?.user_team_id ?? null,
                      fromTeamName: liveState?.user_team_name ?? overview?.career_name ?? "Mi Club",
                      toTeamId: m.buyerTeamId,
                      toTeamName: m.buyerTeamName,
                      fee: finalFee,
                      wage: m.playerWage,
                      transferType: "sale",
                      notes: m.sellOnPct > 0 ? `${m.sellOnPct}% futura venta` : "Traspaso definitivo",
                    });
                    if (ok) {
                      setNoticeModal({
                        tone: "success",
                        title: "¡Venta cerrada!",
                        message: `${m.playerName} jugará en el ${m.buyerTeamName}.`,
                        details: [
                          `Ingreso en presupuesto: +${formatMoney(finalFee)}`,
                          m.sellOnPct > 0
                            ? `Cláusula de futura venta acordada: ${m.sellOnPct}%`
                            : "Sin cláusula de futura venta",
                          "Orden enviada a EA FC 25: haz clic o navega en el juego para aplicarla.",
                        ],
                      });
                    }
                  }}
                >
                  Aceptar {formatMoney(
                    incomingTransferModal.status === "agreed"
                      ? incomingTransferModal.askedFee
                      : incomingTransferModal.currentOffer
                  )}
                </button>
              )}

              {incomingTransferModal.status === "negotiating" && (
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={async () => {
                    const m = incomingTransferModal;
                    const reply = await invoke<IncomingTransferReply>(
                      "negotiate_incoming_transfer",
                      {
                        input: {
                          initial_offer: m.currentOffer,
                          max_fee: m.maxFee,
                          asked_fee: m.askedFee,
                          sell_on_pct: m.sellOnPct,
                          patience_left: m.patienceLeft,
                          round: m.round,
                        },
                      }
                    );
                    if (reply.outcome === "rejected") {
                      await updateInboxStatus(m.msg.id, "rejected");
                    }
                    setIncomingTransferModal((prev) =>
                      prev
                        ? {
                            ...prev,
                            currentOffer: reply.club_offer,
                            patienceLeft: reply.patience_left,
                            round: prev.round + 1,
                            status:
                              reply.outcome === "accepted"
                                ? "agreed"
                                : reply.outcome === "rejected"
                                  ? "rejected"
                                  : "negotiating",
                            replyMessage: reply.message,
                          }
                        : null
                    );
                  }}
                >
                  Enviar contraoferta
                </button>
              )}

              <button
                type="button"
                className="btn-danger"
                onClick={async () => {
                  const id = incomingTransferModal.msg.id;
                  setIncomingTransferModal(null);
                  await updateInboxStatus(id, "rejected");
                }}
              >
                {incomingTransferModal.status === "rejected" ? "Cerrar" : "Romper y rechazar"}
              </button>
            </div>
          </div>
        </div>
      )}

      {incomingLoanModal && (
        <div className="modal-backdrop" onClick={() => setIncomingLoanModal(null)}>
          <div className="card modal" onClick={(e) => e.stopPropagation()} style={{ maxWidth: 560 }}>
            <div className="squad-toolbar" style={{ marginBottom: 10 }}>
              <div className="team-cell">
                {getCrestUrl(assets, incomingLoanModal.buyerTeamId) && (
                  <img
                    src={getCrestUrl(assets, incomingLoanModal.buyerTeamId)!}
                    alt=""
                    className="club-crest-sm"
                  />
                )}
                <div>
                  <h3 style={{ margin: 0 }}>Negociar cesión · {incomingLoanModal.playerName}</h3>
                  <small className="muted">
                    Club destino: <strong>{incomingLoanModal.buyerTeamName}</strong> · Paciencia:{" "}
                    {"●".repeat(Math.max(0, incomingLoanModal.patienceLeft))}
                    {"○".repeat(Math.max(0, 3 - incomingLoanModal.patienceLeft))}
                  </small>
                </div>
              </div>
            </div>

            <div className="inbox-terms-box" style={{ marginBottom: 12 }}>
              <div>
                <small className="muted" style={{ display: "block" }}>Duración</small>
                <strong>{incomingLoanModal.loanMonths} meses</strong>
              </div>
              <div>
                <small className="muted" style={{ display: "block" }}>Salario club destino</small>
                <strong style={{ color: "var(--accent)" }}>
                  {incomingLoanModal.askedWageSplitPct}% (
                  {formatMoney(
                    Math.round((incomingLoanModal.playerWage * incomingLoanModal.askedWageSplitPct) / 100)
                  )}
                  /sem)
                </strong>
              </div>
              <div>
                <small className="muted" style={{ display: "block" }}>Tu ahorro semanal</small>
                <strong>
                  {incomingLoanModal.currentWageSplitPct}% ofertado
                </strong>
              </div>
            </div>

            <p className="muted" style={{ fontSize: "0.86rem", marginBottom: 12 }}>
              {incomingLoanModal.replyMessage}
            </p>

            {incomingLoanModal.status === "negotiating" && (
              <div className="form-stack" style={{ marginBottom: 14 }}>
                <label>
                  Duración de la cesión
                  <div className="pill-select">
                    {[6, 12, 24].map((months) => (
                      <button
                        key={months}
                        type="button"
                        className={incomingLoanModal.loanMonths === months ? "active" : ""}
                        onClick={() =>
                          setIncomingLoanModal((prev) =>
                            prev ? { ...prev, loanMonths: months } : null
                          )
                        }
                      >
                        {months === 6 ? "6 meses" : months === 12 ? "1 año" : "2 años"}
                      </button>
                    ))}
                  </div>
                </label>

                <label>
                  Reparto salarial que paga el {incomingLoanModal.buyerTeamName}
                  <div className="input-row" style={{ flexWrap: "wrap" }}>
                    {[30, 50, 60, 70, 80, 100].map((pct) => (
                      <button
                        key={pct}
                        type="button"
                        className={
                          incomingLoanModal.askedWageSplitPct === pct ? "" : "btn-secondary"
                        }
                        onClick={() =>
                          setIncomingLoanModal((prev) =>
                            prev ? { ...prev, askedWageSplitPct: pct } : null
                          )
                        }
                      >
                        {pct}%
                      </button>
                    ))}
                  </div>
                </label>

                <label>
                  Opción de compra al terminar la cesión
                  <div className="pill-select">
                    {(
                      [
                        { id: "none", label: "Sin opción" },
                        { id: "optional", label: "Opción de compra" },
                        { id: "mandatory", label: "Compra obligatoria" },
                      ] as const
                    ).map((opt) => (
                      <button
                        key={opt.id}
                        type="button"
                        className={incomingLoanModal.buyOptionType === opt.id ? "active" : ""}
                        onClick={() =>
                          setIncomingLoanModal((prev) =>
                            prev ? { ...prev, buyOptionType: opt.id } : null
                          )
                        }
                      >
                        {opt.label}
                      </button>
                    ))}
                  </div>
                </label>

                {incomingLoanModal.buyOptionType !== "none" && (
                  <div className="money-control">
                    <div className="money-head">
                      <span>Importe de compra pactado</span>
                      <div className="input-row" style={{ alignItems: "center", gap: 8 }}>
                        <strong className="money-big">
                          {formatMoney(incomingLoanModal.buyOptionFee)}
                        </strong>
                        <input
                          type="number"
                          min={200000}
                          step={100000}
                          value={incomingLoanModal.buyOptionFee}
                          onChange={(e) =>
                            setIncomingLoanModal((prev) =>
                              prev
                                ? {
                                    ...prev,
                                    buyOptionFee: Math.max(
                                      200_000,
                                      Number(e.target.value) || 200_000
                                    ),
                                  }
                                : null
                            )
                          }
                          style={{ width: 135, textAlign: "right" }}
                          title="Escribir importe exacto en €"
                        />
                      </div>
                    </div>
                    <input
                      type="range"
                      min={200000}
                      max={Math.max(10_000_000, incomingLoanModal.estimatedValue * 2)}
                      step={250000}
                      value={incomingLoanModal.buyOptionFee}
                      onChange={(e) =>
                        setIncomingLoanModal((prev) =>
                          prev ? { ...prev, buyOptionFee: Number(e.target.value) } : null
                        )
                      }
                    />
                    <div className="step-btns">
                      {[
                        { label: "-5 M€", delta: -5_000_000 },
                        { label: "-1 M€", delta: -1_000_000 },
                        { label: "+1 M€", delta: 1_000_000 },
                        { label: "+5 M€", delta: 5_000_000 },
                        { label: "+20 M€", delta: 20_000_000 },
                      ].map((b) => (
                        <button
                          key={b.label}
                          type="button"
                          className="btn-step"
                          onClick={() =>
                            setIncomingLoanModal((prev) =>
                              prev
                                ? {
                                    ...prev,
                                    buyOptionFee: Math.max(
                                      200_000,
                                      prev.buyOptionFee + b.delta
                                    ),
                                  }
                                : null
                            )
                          }
                        >
                          {b.label}
                        </button>
                      ))}
                    </div>
                  </div>
                )}
              </div>
            )}

            <div className="modal-actions" style={{ flexWrap: "wrap" }}>
              {incomingLoanModal.status !== "rejected" && (
                <button
                  type="button"
                  onClick={async () => {
                    const m = incomingLoanModal;
                    const finalSplit =
                      m.status === "agreed" ? m.askedWageSplitPct : m.currentWageSplitPct;
                    setIncomingLoanModal(null);
                    const ok = await sendBridgeAction("loan_player", {
                      ea_player_id: m.eaPlayerId,
                      to_team_id: m.buyerTeamId,
                      from_team_id: liveState?.user_team_id ?? 0,
                      loan_months: m.loanMonths,
                    });
                    await updateInboxStatus(m.msg.id, "accepted");
                    await recordClubTransfer({
                      eaPlayerId: m.eaPlayerId,
                      playerName: m.playerName,
                      fromTeamId: liveState?.user_team_id ?? null,
                      fromTeamName: liveState?.user_team_name ?? overview?.career_name ?? "Mi Club",
                      toTeamId: m.buyerTeamId,
                      toTeamName: m.buyerTeamName,
                      fee: 0,
                      wage: m.playerWage,
                      transferType: "loan_out",
                      notes: `${m.loanMonths}m · ${finalSplit}% ficha${
                        m.buyOptionType !== "none" ? ` · ${m.buyOptionType === "mandatory" ? "Compra oblig." : "Opción compra"} ${formatMoney(m.buyOptionFee)}` : ""
                      }`,
                    });
                    if (ok) {
                      setNoticeModal({
                        tone: "success",
                        title: "¡Cesión acordada!",
                        message: `${m.playerName} saldrá cedido al ${m.buyerTeamName}.`,
                        details: [
                          `Duración: ${m.loanMonths} meses`,
                          `Reparto salarial: ${finalSplit}% asumido por ${m.buyerTeamName}`,
                          m.buyOptionType === "none"
                            ? "Sin opción de compra"
                            : `${m.buyOptionType === "mandatory" ? "Compra obligatoria" : "Opción de compra"}: ${formatMoney(m.buyOptionFee)}`,
                        ],
                      });
                    }
                  }}
                >
                  Aceptar cesión (
                  {incomingLoanModal.status === "agreed"
                    ? incomingLoanModal.askedWageSplitPct
                    : incomingLoanModal.currentWageSplitPct}
                  %)
                </button>
              )}

              {incomingLoanModal.status === "negotiating" && (
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={async () => {
                    const m = incomingLoanModal;
                    const reply = await invoke<IncomingLoanReply>("negotiate_incoming_loan", {
                      input: {
                        current_wage_split_pct: m.currentWageSplitPct,
                        asked_wage_split_pct: m.askedWageSplitPct,
                        max_wage_split_pct: m.maxWageSplitPct,
                        loan_months: m.loanMonths,
                        buy_option_type: m.buyOptionType,
                        buy_option_fee: m.buyOptionFee,
                        estimated_value: m.estimatedValue,
                        patience_left: m.patienceLeft,
                        round: m.round,
                      },
                    });
                    if (reply.outcome === "rejected") {
                      await updateInboxStatus(m.msg.id, "rejected");
                    }
                    setIncomingLoanModal((prev) =>
                      prev
                        ? {
                            ...prev,
                            currentWageSplitPct: reply.club_wage_split_pct,
                            patienceLeft: reply.patience_left,
                            round: prev.round + 1,
                            status:
                              reply.outcome === "accepted"
                                ? "agreed"
                                : reply.outcome === "rejected"
                                  ? "rejected"
                                  : "negotiating",
                            replyMessage: reply.message,
                          }
                        : null
                    );
                  }}
                >
                  Enviar propuesta
                </button>
              )}

              <button
                type="button"
                className="btn-danger"
                onClick={async () => {
                  const id = incomingLoanModal.msg.id;
                  setIncomingLoanModal(null);
                  await updateInboxStatus(id, "rejected");
                }}
              >
                {incomingLoanModal.status === "rejected" ? "Cerrar" : "Romper y rechazar"}
              </button>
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
