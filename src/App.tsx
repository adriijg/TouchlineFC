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
  ClauseStayResult,
  ConversationView,
  InjurySyncResponse,
  LeagueChampionRow,
  LeagueSummary,
  LiveEditorInfo,
  LiveFixture,
  LiveLeagueStanding,
  LiveSquadPlayer,
  PendingTransferRow,
  PlayerInjury,
  PlayerMatchMinuteRecord,
  PlayerMedicalProfile,
  PlayerMovementRow,
  PlayerPromise,
  PlayerRow,
  PlayerCompetitionStatRow,
  PlayerSeasonHistoryRow,
  PlayedMatchRow,
  PriorClubSeasonStat,
  PerformanceOvrResult,
  RushRecoveryResponse,
  SeasonArchiveRow,
  NewsItem,
  PressContextInput,
  PressDeltaRow,
  PressView,
  SimPlayerStats,
  TalkDeltaRow,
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
import { TacticalPitch } from "./components/TacticalPitch";
import { HubNewsCarousel, NewsView, newsNavTarget } from "./components/NewsView";
import { TeamCrest } from "./components/TeamCrest";
import { PlayerConversation } from "./components/PlayerConversation";
import { PressConference } from "./components/PressConference";
import { ScoutingView } from "./components/ScoutingView";
import { AcademyView } from "./components/AcademyView";
import { CreateKitPanel, KitEditorPanel } from "./components/KitEditorPanel";
import { GameplayModPanel } from "./components/GameplayModPanel";
import { WorldSimulationEnginesPanel } from "./components/WorldSimulationEnginesPanel";
import {
  effectiveMorale,
  estimateMinutes,
  estimateSalary,
  estimateValue,
  estimateXg,
  getNextTransferWindow as nextTransferWindow,
  moraleBadge,
  normalizeMorale,
  seasonLabelFromDate,
  selectFixtures,
  selectStandings,
} from "./data/selectors";
import {
  assignJerseys1To25,
  buildCareerRecords,
  FORMATIONS,
  isValidFormation,
} from "./utils/footballLogic";
import { clearCareerPrefCache, loadCareerPref, saveCareerPref } from "./data/prefs";
import { invalidateInvokeCache, invokeCached } from "./data/invokeCache";
import {
  buildClubObjectives,
  buildSquadAlerts,
  estimatePlayerCondition,
  getTransferWindowStatus,
  getUpcomingFixtures,
} from "./utils/managerInsights";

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
  | "condition"
  | "morale"
  | "status";

const B_TEAM_EA_ID = 112_264;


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
  // Fuente única: src/data/selectors.ts (normalizeMorale + moraleBadge).
  return moraleBadge(normalizeMorale(raw) ?? fallbackScore);
}

function getLiveMinutes(p: LiveSquadPlayer): number {
  const exactSum = (p.match_minutes ?? []).reduce((acc, m) => acc + (m.mins || 0), 0);
  if (typeof p.minutes_played === "number" && p.minutes_played > 0) {
    return (p.match_minutes?.length ?? 0) >= (p.apps ?? 0) && exactSum > p.minutes_played
      ? exactSum
      : p.minutes_played;
  }
  if (exactSum > 0) {
    return exactSum;
  }
  const apps = p.apps ?? 0;
  if (apps <= 0) return 0;
  return estimateMinutes(apps);
}

function getLiveXg(p: LiveSquadPlayer): string {
  if (typeof p.xg === "number") {
    return p.xg.toFixed(2);
  }
  const apps = p.apps ?? 0;
  if (apps === 0) return "0.00";
  const goals = p.goals ?? 0;
  const assists = p.assists ?? 0;
  // xG estimado solo para mostrar (≈), misma fórmula que Rust (0 base para porteros).
  return estimateXg(goals, assists, apps, p.position_id).toFixed(2);
}

function livePlayerToFallbackRow(
  p: LiveSquadPlayer,
  userTeamId: number | null | undefined,
  userTeamName: string | null | undefined
): PlayerRow {
  const ovr = p.ovr ?? 65;
  const wage = p.wage && p.wage > 0 ? p.wage : estimateSalary(ovr);
  const marketVal = estimateValue(ovr, p.pot ?? ovr, p.age);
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
    age: p.age ?? null,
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
  | "news"
  | "squad"
  | "market"
  | "club_info"
  | "career"
  | "calendar"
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
  const [clubInfoSubTab, setClubInfoSubTab] = useState<"summary" | "kits" | "create_kit">("summary");
  const [settingsSubTab, setSettingsSubTab] = useState<"general" | "world_sim" | "gameplay_mod">("general");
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
  const [assetsReady, setAssetsReady] = useState(false);
  const [crestsDecoded, setCrestsDecoded] = useState(false);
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
  const [leaguesScope, setLeaguesScope] = useState<"mine" | "others">("mine");
  const [otherCompsSection, setOtherCompsSection] = useState<
    "leagues" | "cups" | "supercups" | "intercontinental" | "uefa_supercup"
  >("leagues");
  const [leaderCategory, setLeaderCategory] = useState<
    "scorers" | "assisters" | "clean_sheets" | "yellows" | "reds" | "ratings"
  >("scorers");
  const [selectedMatchday, setSelectedMatchday] = useState<number | null>(null);
  const [standingsSplit, setStandingsSplit] = useState<"all" | "home" | "away">("all");
  const [uefaPhase, setUefaPhase] = useState<"league" | "knockout">("league");
  const [enableLeagueSim, setEnableLeagueSim] = useState<boolean>(true);
  useEffect(() => {
    if (!overview) return;
    let cancelled = false;
    loadCareerPref("enable_league_sim").then((val) => {
      if (!cancelled && (val === "0" || val === "1")) {
        setEnableLeagueSim(val === "1");
      }
    });
    return () => {
      cancelled = true;
    };
  }, [overview]);
  const [historySeasons, setHistorySeasons] = useState<string[]>([]);
  const [selectedHistorySeason, setSelectedHistorySeason] = useState<string>("");
  const [compSeason, setCompSeason] = useState<string>("");
  const [historyStandings, setHistoryStandings] = useState<LiveLeagueStanding[]>([]);
  const [leagueChampions, setLeagueChampions] = useState<LeagueChampionRow[]>([]);

  const [inboxMessages, setInboxMessages] = useState<InboxMessage[]>([]);
  const [selectedInboxId, setSelectedInboxId] = useState<number | null>(null);
  const [inboxFilter, setInboxFilter] = useState<
    "all" | "unread" | "offers" | "players"
  >("all");
  const [playerPromises, setPlayerPromises] = useState<PlayerPromise[]>([]);
  const [playerInjuries, setPlayerInjuries] = useState<PlayerInjury[]>([]);
  const [medicalProfilesMap, setMedicalProfilesMap] = useState<Map<number, PlayerMedicalProfile>>(
    () => new Map()
  );
  const [isDbTeamNational, setIsDbTeamNational] = useState<boolean>(false);
  const isManagingNationalTeam = Boolean(liveState?.is_national_team) || isDbTeamNational;
  const [showInfirmary, setShowInfirmary] = useState<boolean>(false);
  const [detailSeasonHistory, setDetailSeasonHistory] = useState<PlayerSeasonHistoryRow[]>([]);
  const [detailCompStats, setDetailCompStats] = useState<PlayerCompetitionStatRow[]>([]);
  const [dynamicOvrOpen, setDynamicOvrOpen] = useState(false);
  const [talkMenuOpen, setTalkMenuOpen] = useState(false);
  const [dynamicOvrRows, setDynamicOvrRows] = useState<PerformanceOvrResult[]>([]);
  const [dynamicOvrSelected, setDynamicOvrSelected] = useState<Set<number>>(() => new Set());
  const [dynamicOvrBusy, setDynamicOvrBusy] = useState(false);
  const [detailMovements, setDetailMovements] = useState<PlayerMovementRow[]>([]);
  const [detailMatchMinutes, setDetailMatchMinutes] = useState<PlayerMatchMinuteRecord[]>([]);
  const [playedMatches, setPlayedMatches] = useState<PlayedMatchRow[]>([]);
  const [cachedFixtures, setCachedFixtures] = useState<LiveFixture[]>([]);
  const [cachedStandings, setCachedStandings] = useState<LiveLeagueStanding[]>([]);
  const [cachedTeamSheets, setCachedTeamSheets] = useState<
    Record<string, { formation_id?: number | null; starters: number[] }>
  >({});
  const [selectedPlayedMatch, setSelectedPlayedMatch] = useState<PlayedMatchRow | null>(null);
  const [clubProfile, setClubProfile] = useState<{
    eaTeamId: number;
    name: string;
    leagueName?: string;
    pos?: number;
    pts?: number;
    played?: number;
    players: PlayerRow[];
    loading: boolean;
  } | null>(null);
  const [clubJobInterest, setClubJobInterest] = useState<{
    teamId: number;
    status: "interested" | "neutral" | "rejected";
    headline: string;
    reasons: string[];
  } | null>(null);

  type NavSnap = {
    tab: typeof activeTab;
    player: PlayerRow | null;
    club: typeof clubProfile;
    match: PlayedMatchRow | null;
  };
  const navHistoryRef = useRef<NavSnap[]>([]);
  const navIdxRef = useRef<number>(-1);
  const isRestoringNavRef = useRef<boolean>(false);
  const clubRosterCacheRef = useRef<Map<number, PlayerRow[]>>(new Map());
  const [navCanGo, setNavCanGo] = useState<{ back: boolean; forward: boolean }>({
    back: false,
    forward: false,
  });

  function syncNavFlags() {
    setNavCanGo({
      back: navIdxRef.current > 0,
      forward: navIdxRef.current >= 0 && navIdxRef.current < navHistoryRef.current.length - 1,
    });
  }

  function applyNavSnap(snap: NavSnap) {
    isRestoringNavRef.current = true;
    setActiveTab(snap.tab);
    setDetailPlayer(snap.player);
    setClubProfile(snap.club);
    setSelectedPlayedMatch(snap.match);
    syncNavFlags();
  }

  function goNavBack() {
    if (navIdxRef.current <= 0) return;
    navIdxRef.current -= 1;
    applyNavSnap(navHistoryRef.current[navIdxRef.current]);
  }

  function goNavForward() {
    if (navIdxRef.current >= navHistoryRef.current.length - 1) return;
    navIdxRef.current += 1;
    applyNavSnap(navHistoryRef.current[navIdxRef.current]);
  }

  useEffect(() => {
    if (!overview) {
      navHistoryRef.current = [];
      navIdxRef.current = -1;
      setNavCanGo({ back: false, forward: false });
      return;
    }
    if (isRestoringNavRef.current) {
      isRestoringNavRef.current = false;
      return;
    }
    if (clubProfile?.loading) {
      return;
    }
    const snap: NavSnap = {
      tab: activeTab,
      player: detailPlayer,
      club: clubProfile,
      match: selectedPlayedMatch,
    };
    const cur = navHistoryRef.current[navIdxRef.current];
    if (
      cur &&
      cur.tab === snap.tab &&
      (cur.player?.id ?? null) === (snap.player?.id ?? null) &&
      (cur.club?.eaTeamId ?? null) === (snap.club?.eaTeamId ?? null) &&
      (cur.match?.id ?? null) === (snap.match?.id ?? null)
    ) {
      return;
    }
    const nextList = navHistoryRef.current.slice(0, navIdxRef.current + 1);
    nextList.push(snap);
    if (nextList.length > 60) nextList.shift();
    navHistoryRef.current = nextList;
    navIdxRef.current = nextList.length - 1;
    syncNavFlags();
  }, [overview, activeTab, detailPlayer, clubProfile, selectedPlayedMatch]);

  useEffect(() => {
    const onMouseUp = (e: MouseEvent) => {
      if (e.button === 3) {
        e.preventDefault();
        goNavBack();
      } else if (e.button === 4) {
        e.preventDefault();
        goNavForward();
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.altKey && e.key === "ArrowLeft") {
        e.preventDefault();
        goNavBack();
      } else if (e.altKey && e.key === "ArrowRight") {
        e.preventDefault();
        goNavForward();
      }
    };
    window.addEventListener("mouseup", onMouseUp);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("mouseup", onMouseUp);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, []);
  const [seasonArchive, setSeasonArchive] = useState<SeasonArchiveRow[]>([]);
  const [talkBusy, setTalkBusy] = useState(false);
  const [conversation, setConversation] = useState<{
    view: ConversationView;
    clause: boolean;
  } | null>(null);
  const [newsItems, setNewsItems] = useState<NewsItem[]>([]);
  const [talkDeltas, setTalkDeltas] = useState<TalkDeltaRow[]>([]);
  const [pressDeltas, setPressDeltas] = useState<PressDeltaRow[]>([]);
  const [pressView, setPressView] = useState<PressView | null>(null);
  const [pressBusy, setPressBusy] = useState(false);
  const [enginesEnabled, setEnginesEnabled] = useState(false);
  const [simStats, setSimStats] = useState<SimPlayerStats[]>([]);
  const [perfOvr, setPerfOvr] = useState<PerformanceOvrResult[]>([]);
  const lastTeamIdRef = useRef<number | null>(null);
  const [calCtxMenu, setCalCtxMenu] = useState<{
    x: number;
    y: number;
    fx: LiveFixture;
    pm: PlayedMatchRow | null;
  } | null>(null);
  const [editingFixture, setEditingFixture] = useState<{
    oldDateInt: number;
    homeTeamId: number;
    awayTeamId: number;
    homeName: string;
    awayName: string;
    dateStr: string;
    matchTime: string;
    compName: string;
    homeGoals: string;
    awayGoals: string;
    played: boolean;
  } | null>(null);
  const [addingFixture, setAddingFixture] = useState<{
    dateStr: string;
    matchTime: string;
    compName: string;
    rivalSearch: string;
    rivalTeamId: number;
    rivalName: string;
    isHome: boolean;
    homeGoals: string;
    awayGoals: string;
    played: boolean;
    linkLiveStats: boolean;
  } | null>(null);
  const [calDayMenu, setCalDayMenu] = useState<{
    x: number;
    y: number;
    dateStr: string;
  } | null>(null);
  const [nationalityOptions, setNationalityOptions] = useState<Array<{ id: number; name: string }>>([]);
  const [editPlayerModal, setEditPlayerModal] = useState<{
    player: PlayerRow;
    isOwnSquad: boolean;
    tab: "info" | "stats" | "appearance";
    firstName: string;
    lastName: string;
    commonName: string;
    jerseyName: string;
    birthYear: number;
    birthMonthDay: string;
    nationalityId: number | null;
    nationalityName: string;
    ovr: number;
    pot: number;
    positionId: number;
    secondaryPositions: number[];
    height: number;
    weight: number;
    preferredFoot: number;
    skillMoves: number;
    weakFoot: number;
    jersey: number;
    wage: number;
    contractUntil: number;
    attrs: Record<string, number>;
    saving: boolean;
  } | null>(null);
  const careerOpenRef = useRef<boolean>(false);
  const matchSyncSeasonRef = useRef<string>("");
  const lastMatchResultUpdatedRef = useRef<number>(0);
  const lastSyncedHeavyRef = useRef<{
    transferHistory?: unknown;
    playerLinks?: unknown;
    allPlayerStats?: unknown;
    teamSheets?: unknown;
    standings?: unknown;
    playerAwards?: unknown;
  }>({});
  const [pendingTransfers, setPendingTransfers] = useState<PendingTransferRow[]>([]);
  const pendingTransferByPid = useMemo(() => {
    const map = new Map<number, PendingTransferRow>();
    for (const pt of pendingTransfers) {
      if (!map.has(pt.ea_player_id)) {
        map.set(pt.ea_player_id, pt);
      }
    }
    return map;
  }, [pendingTransfers]);
  const [priorClubStatsMap, setPriorClubStatsMap] = useState<Map<number, PriorClubSeasonStat>>(
    () => new Map()
  );

  function getClubScopedStats(p: LiveSquadPlayer) {
    const prior = priorClubStatsMap.get(p.playerid);
    const rawApps = p.apps ?? 0;
    const rawMins = getLiveMinutes(p);
    const rawGoals = p.goals ?? 0;
    const rawAssists = p.assists ?? 0;
    const rawXg = Number(getLiveXg(p));
    const rawYc = p.yellow_cards ?? 0;
    const rawRc = p.red_cards ?? 0;
    if (!prior || prior.apps <= 0) {
      return {
        apps: rawApps,
        minutes: rawMins,
        goals: rawGoals,
        assists: rawAssists,
        xg: rawXg,
        avgRating: p.avg_rating ?? null,
        yellowCards: rawYc,
        redCards: rawRc,
        prior: null as PriorClubSeasonStat | null,
      };
    }
    const apps = Math.max(0, rawApps - prior.apps);
    const minutes = apps > 0 ? Math.max(0, rawMins - prior.minutes_played) : 0;
    const goals = Math.max(0, rawGoals - prior.goals);
    const assists = Math.max(0, rawAssists - prior.assists);
    const xg = apps > 0 ? Math.max(0, rawXg - prior.xg) : 0;
    const yellowCards = Math.max(0, rawYc - prior.yellow_cards);
    const redCards = Math.max(0, rawRc - prior.red_cards);
    const rawWeighted = (p.avg_rating ?? 0) * rawApps;
    const avgRating =
      apps > 0 && p.avg_rating
        ? Math.max(0, (rawWeighted - prior.avg_rating_weighted) / apps)
        : null;
    return {
      apps,
      minutes,
      goals,
      assists,
      xg,
      avgRating,
      yellowCards,
      redCards,
      prior,
    };
  }
  const [transferHistory, setTransferHistory] = useState<ClubTransferHistoryRow[]>([]);
  const [marketViewMode, setMarketViewMode] = useState<"market" | "history" | "scouting" | "watchlist">("market");
  const [watchlist, setWatchlist] = useState<
    Array<{
      ea_player_id: number;
      full_name: string;
      team_name: string;
      position: string;
      ovr: number;
      pot: number;
      age: number | null;
      market_value: number;
      contract_until: number | null;
    }>
  >([]);
  useEffect(() => {
    if (!overview) return;
    let cancelled = false;
    loadCareerPref("watchlist_players").then((raw) => {
      if (cancelled || !raw) return;
      try {
        const parsed = JSON.parse(raw);
        if (Array.isArray(parsed)) setWatchlist(parsed);
      } catch {
        // Ignorar preferencia corrupta
      }
    });
    return () => {
      cancelled = true;
    };
  }, [overview]);

  const toggleWatchlistPlayer = (p: PlayerRow) => {
    const pid = p.ea_player_id;
    if (!pid || pid <= 0) return;
    setWatchlist((prev) => {
      const exists = prev.some((w) => w.ea_player_id === pid);
      const next = exists
        ? prev.filter((w) => w.ea_player_id !== pid)
        : [
            {
              ea_player_id: pid,
              full_name: p.full_name,
              team_name: p.team_name ?? "Agente libre",
              position: p.position ?? "",
              ovr: p.ovr,
              pot: p.pot,
              age: p.age ?? null,
              market_value: p.market_value_est ?? 0,
              contract_until: p.contract_until ?? null,
            },
            ...prev,
          ];
      void saveCareerPref("watchlist_players", JSON.stringify(next));
      return next;
    });
  };
  const [squadViewMode, setSquadViewMode] = useState<"squad" | "academy">("squad");
  const [transferHistorySeason, setTransferHistorySeason] = useState<string>("__current__");
  const [transferHistoryScope, setTransferHistoryScope] = useState<"all" | "club">("all");
  const [marketRefreshTick, setMarketRefreshTick] = useState<number>(0);
  const playersLoadedRef = useRef(false);
  const playersQueryRef = useRef("");

  function getRemainingInjuryDays(inj: PlayerInjury): number {
    const cd = liveState?.career_date;
    if (cd && inj.expected_return_date) {
      const parts = inj.expected_return_date.trim().split("/");
      if (parts.length === 3) {
        const rd = Number(parts[0]);
        const rm = Number(parts[1]);
        const ry = Number(parts[2]);
        if (rd > 0 && rm > 0 && ry > 0) {
          const curUtc = Date.UTC(cd.year, cd.month - 1, cd.day);
          const retUtc = Date.UTC(ry, rm - 1, rd);
          const diff = Math.round((retUtc - curUtc) / 86_400_000);
          return Math.max(0, Math.min(inj.duration_days, diff));
        }
      }
    }
    return Math.max(0, inj.remaining_days ?? inj.duration_days);
  }

  const activeInjuriesMap = useMemo(() => {
    const map = new Map<number, PlayerInjury>();
    for (const inj of playerInjuries) {
      if (inj.status === "active" && !map.has(inj.ea_player_id)) {
        const rem = getRemainingInjuryDays(inj);
        if (rem > 0) {
          map.set(inj.ea_player_id, { ...inj, remaining_days: rem });
        }
      }
    }
    return map;
  }, [playerInjuries, liveState?.career_date?.day, liveState?.career_date?.month, liveState?.career_date?.year]);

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
    releaseClause: number | null;
    buyerOvr: number | null;
    clauseKind: "renewal" | "promise_renewal";
    clauseWage: number;
    clauseYears: number;
    clauseNewClause: number;
    clauseResult: ClauseStayResult | null;
    clauseApplied: boolean;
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
      const seasons = await invokeCached<string[]>("list_standings_seasons", undefined, {
        ttlMs: 60_000,
      });
      setHistorySeasons(seasons);
      const currentSeason = getCurrentSeasonLabel();
      const defaultSeason = seasons.includes(currentSeason)
        ? currentSeason
        : seasons[0] || "";
      const target = preferredSeason ?? (selectedHistorySeason || defaultSeason);
      if (target) {
        setSelectedHistorySeason(target);
        const rows = await invokeCached<LiveLeagueStanding[]>(
          "get_standings_history",
          { seasonLabel: target },
          { ttlMs: 60_000 }
        );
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
      const list = await invokeCached<PlayerPromise[]>("list_player_promises", undefined, {
        ttlMs: 0,
      });
      setPlayerPromises(list);
    } catch {
      // ignore
    }
  }

  function getCurrentSeasonLabel(): string {
    // Fuente única: seasonLabelFromDate (selectors.ts).
    return seasonLabelFromDate(liveState?.career_date, refYear);
  }

  function getNextTransferWindow(
    cd?: { day: number; month: number; year: number } | null
  ) {
    return nextTransferWindow(cd);
  }

  async function refreshPendingTransfers() {
    if (!overview) return;
    try {
      const list = await invokeCached<PendingTransferRow[]>("list_pending_transfers", undefined, {
        ttlMs: 0,
      });
      setPendingTransfers(list);
    } catch {
      // ignore
    }
  }

  async function refreshTransferHistory() {
    if (!overview) return;
    try {
      const list = await invokeCached<ClubTransferHistoryRow[]>(
        "list_transfer_history",
        { seasonLabel: null },
        { ttlMs: 0 }
      );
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
    contractYears?: number;
    loanMonths?: number;
    buyOptionType?: string;
    buyOptionFee?: number;
    sellOnPct?: number;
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
        contractYears: entry.contractYears ?? null,
        loanMonths: entry.loanMonths ?? null,
        buyOptionType: entry.buyOptionType ?? null,
        buyOptionFee: entry.buyOptionFee ?? null,
        sellOnPct: entry.sellOnPct ?? null,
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
      const list = await invokeCached<PlayerInjury[]>("list_player_injuries", undefined, {
        ttlMs: 0,
      });
      setPlayerInjuries(list);
    } catch {
      // ignore
    }
  }

  function applyMedicalProfiles(profs: PlayerMedicalProfile[]) {
    const map = new Map<number, PlayerMedicalProfile>();
    for (const pr of profs) map.set(pr.ea_player_id, pr);
    setMedicalProfilesMap(map);
  }

  async function refreshMedicalProfiles(squadList?: LiveSquadPlayer[]) {
    if (!overview) return;
    const targetSquad = squadList ?? liveState?.squad ?? [];
    if (targetSquad.length === 0) return;
    try {
      const profs = await invokeCached<PlayerMedicalProfile[]>(
        "get_squad_medical_profiles",
        { squad: targetSquad },
        { ttlMs: 5_000 }
      );
      applyMedicalProfiles(profs);
    } catch {
      // ignore
    }
  }

  async function applyInjuryBridgeFitness(
    activeInjuries: PlayerInjury[],
    recoveredIds: number[],
    overrideUpdates?: Array<{ ea_player_id: number; fitness: number }>
  ) {
    const nonInfiltratedActive = activeInjuries.filter((inj) => !inj.is_infiltrated);
    const infiltratedIds = activeInjuries
      .filter((inj) => inj.is_infiltrated)
      .map((inj) => inj.ea_player_id);
    const toReturnInt = (d: string) => {
      const m = /^\s*(\d{1,2})\/(\d{1,2})\/(\d{4})\s*$/.exec(d ?? "");
      return m ? Number(m[3]) * 10000 + Number(m[2]) * 100 + Number(m[1]) : 0;
    };
    const stillActive = nonInfiltratedActive.filter(
      (inj) => inj.fitness_impact > 0 && inj.fitness_impact < 80
    );
    const updates = overrideUpdates ?? [
      ...stillActive.map((inj) => ({
        ea_player_id: inj.ea_player_id,
        fitness: Math.max(5, Math.min(95, inj.fitness_impact)),
      })),
      ...infiltratedIds.map((pid) => ({ ea_player_id: pid, fitness: 95 })),
      ...recoveredIds.map((pid) => ({ ea_player_id: pid, fitness: 95 })),
    ];
    if (updates.length === 0 && stillActive.length === 0) return;
    const ok = await sendBridgeAction("set_fitness_batch", {
      updates,
      active_injuries: stillActive.map((inj) => ({
        ea_player_id: inj.ea_player_id,
        fitness: Math.max(5, Math.min(95, inj.fitness_impact)),
        return_date_int: toReturnInt(inj.expected_return_date),
      })),
    });
    if (ok && recoveredIds.length > 0) {
      await invoke("mark_injuries_fitness_restored", { eaPlayerIds: recoveredIds }).catch(() => {});
    }
  }

  async function refreshInbox() {
    if (!overview) return;
    try {
      const msgs = await invokeCached<InboxMessage[]>(
        "list_inbox_messages",
        { includeArchived: false },
        { ttlMs: 0 }
      );
      setInboxMessages(msgs);
      if (msgs.length > 0 && !msgs.some((m) => m.id === selectedInboxId)) {
        setSelectedInboxId(msgs[0].id);
      }
    } catch {
      // ignore
    }
  }

  async function refreshNews(gender: 0 | 1 = genderMode) {
    if (!overview) return;
    try {
      const cd = liveState?.career_date;
      const items = await invokeCached<NewsItem[]>(
        "generate_news_backfill",
        {
          seasonLabel: getCurrentSeasonLabel(),
          inGameDate: cd ? `${cd.day}/${cd.month}/${cd.year}` : `1/8/${refYear}`,
          userTeamName: liveState?.user_team_name ?? overview.career_name ?? "Mi Club",
          gender,
        },
        { ttlMs: 0 }
      );
      setNewsItems(items);
    } catch {
      try {
        const items = await invokeCached<NewsItem[]>(
          "list_news",
          { seasonLabel: null, limit: 120, gender },
          { ttlMs: 0 }
        );
        setNewsItems(items);
      } catch {
        // ignore
      }
    }
  }

  async function refreshTalkDeltas() {
    if (!overview) return;
    try {
      const cd = liveState?.career_date;
      const rows = await invokeCached<TalkDeltaRow[]>(
        "list_talk_deltas",
        { inGameDate: cd ? `${cd.day}/${cd.month}/${cd.year}` : `1/8/${refYear}` },
        { ttlMs: 0 }
      );
      setTalkDeltas(rows);
    } catch {
      // ignore
    }
  }

  async function refreshPressDeltas() {
    if (!overview) return;
    try {
      const cd = liveState?.career_date;
      const rows = await invokeCached<PressDeltaRow[]>(
        "list_press_deltas",
        { inGameDate: cd ? `${cd.day}/${cd.month}/${cd.year}` : `1/8/${refYear}` },
        { ttlMs: 0 }
      );
      setPressDeltas(rows);
    } catch {
      // ignore
    }
  }

  // Contexto real para la rueda de prensa: próximo partido (pre) o último
  // resultado registrado (post), racha, bajas, goleador y clasificación.
  function buildPressContext(kind: "pre" | "post"): PressContextInput | null {
    const cd = liveState?.career_date;
    const inGameDate = cd ? `${cd.day}/${cd.month}/${cd.year}` : `1/8/${refYear}`;
    const userTeamName = liveState?.user_team_name ?? overview?.career_name ?? "Mi Club";
    const fixtures = selectFixtures(cachedFixtures, liveState?.fixtures);
    const upcoming = getUpcomingFixtures(fixtures, liveState?.career_date, 1)[0];
    const played = [...playedMatches]
      .filter((m) => m.user_goals != null && m.opp_goals != null)
      .sort((a, b) => b.match_date_int - a.match_date_int);
    const last = played[0];
    const recentForm = played
      .slice(0, 5)
      .map((m) =>
        (m.user_goals ?? 0) > (m.opp_goals ?? 0)
          ? "V"
          : (m.user_goals ?? 0) < (m.opp_goals ?? 0)
            ? "D"
            : "E"
      )
      .reverse()
      .join("");
    const userLeague = selectStandings(cachedStandings, liveState?.standings).find(
      (l) => l.league_id === liveState?.user_league_id
    );
    const userRow = userLeague?.teams.find((t) => t.team_id === liveState?.user_team_id);
    const topScorer = [...(liveState?.squad ?? [])].sort(
      (a, b) => (b.goals ?? 0) - (a.goals ?? 0)
    )[0];
    const base = {
      kind,
      season_label: getCurrentSeasonLabel(),
      in_game_date: inGameDate,
      user_team_name: userTeamName,
      league_position: userRow?.pos ?? null,
      league_teams: userLeague?.teams.length ?? null,
      recent_form: recentForm,
      injured_count: playerInjuries.filter(
        (i) => i.status === "active" && getRemainingInjuryDays(i) > 0
      ).length,
      top_scorer_name: topScorer?.name ?? "",
      top_scorer_goals: topScorer?.goals ?? 0,
      transfer_window_open: liveState?.career_date
        ? getTransferWindowStatus(liveState.career_date).isOpen
        : null,
    };
    if (kind === "pre") {
      if (!upcoming) return null;
      const opponentName = upcoming.is_home ? upcoming.away_name : upcoming.home_name;
      const oppRow = userLeague?.teams.find((t) => t.name === opponentName);
      return {
        ...base,
        match_date_int: upcoming.year * 10000 + upcoming.month * 100 + upcoming.day,
        comp_name: upcoming.comp_name,
        opponent_name: opponentName,
        is_home: upcoming.is_home,
        user_goals: null,
        opp_goals: null,
        opponent_position: oppRow?.pos ?? null,
      };
    }
    if (!last) return null;
    const opponentName =
      last.home_team_name === userTeamName ? last.away_team_name : last.home_team_name;
    const oppRow = userLeague?.teams.find((t) => t.name === opponentName);
    return {
      ...base,
      match_date_int: last.match_date_int,
      comp_name: last.comp_name,
      opponent_name: opponentName,
      is_home: last.is_home ?? last.home_team_name === userTeamName,
      user_goals: last.user_goals,
      opp_goals: last.opp_goals,
      opponent_position: oppRow?.pos ?? null,
    };
  }

  async function startPressConference(kind: "pre" | "post") {
    const input = buildPressContext(kind);
    if (!input) {
      setNoticeModal({
        tone: "info",
        title: "Rueda de prensa",
        message:
          kind === "pre"
            ? "Sincroniza el calendario en EA FC 25 para tener un próximo partido sobre el que hablar."
            : "Todavía no hay un resultado registrado sobre el que hacer la rueda post-partido.",
      });
      return;
    }
    setPressBusy(true);
    try {
      const view = await invoke<PressView>("start_press_conference", { input });
      setPressView(view);
    } catch (err) {
      setNoticeModal({
        tone: "error",
        title: "No se pudo abrir la rueda de prensa",
        message: String(err),
      });
    } finally {
      setPressBusy(false);
    }
  }

  useEffect(() => {
    careerOpenRef.current = Boolean(overview);
    matchSyncSeasonRef.current = getCurrentSeasonLabel();
    if (overview) {
      const hasLiveDate = Boolean(liveState?.in_cm && liveState?.career_date);
      if (!hasLiveDate) {
        refreshInbox();
        refreshNews();
        refreshPromises();
        refreshInjuries();
        refreshMedicalProfiles(liveState?.squad ?? []);
      }
      if (!liveState?.standings?.length) {
        const liveCd = liveState?.career_date;
        const liveCdInt = liveCd ? liveCd.year * 10000 + liveCd.month * 100 + liveCd.day : undefined;
        invoke<LiveLeagueStanding[]>("sync_live_standings_cache", {
          seasonLabel: liveState?.career_date ? getCurrentSeasonLabel() : "",
          standings: [],
          currentDateInt: liveCdInt,
          userLeagueId: liveState?.user_league_id ?? undefined,
          enableSimulation: enableLeagueSim,
        })
          .then((rows) => {
            setCachedStandings(rows);
            return invoke<LiveFixture[]>("sync_career_fixtures_cache", {
              seasonLabel: getCurrentSeasonLabel(),
              fixtures: [],
            });
          })
          .then(setCachedFixtures)
          .catch(() => {
            invoke<LiveFixture[]>("sync_career_fixtures_cache", {
              seasonLabel: getCurrentSeasonLabel(),
              fixtures: [],
            })
              .then(setCachedFixtures)
              .catch(() => {});
          });
      }

      const deferTimer = window.setTimeout(() => {
        refreshTalkDeltas();
        refreshPressDeltas();
        refreshTransferHistory();
        refreshPendingTransfers();
        if (!(liveState?.in_cm && (liveState?.squad?.length ?? 0) > 0)) {
          invoke<PlayedMatchRow[]>("list_played_matches", { seasonLabel: null })
            .then(setPlayedMatches)
            .catch(() => setPlayedMatches([]));
        }
        invoke<Record<string, { formation_id?: number | null; starters: number[] }>>(
          "sync_team_sheets_cache",
          { teamSheets: {} }
        )
          .then(setCachedTeamSheets)
          .catch(() => {});
        invokeCached<SeasonArchiveRow[]>("list_season_archive", undefined, { ttlMs: 30_000 })
          .then(setSeasonArchive)
          .catch(() => setSeasonArchive([]));
        invokeCached<string[]>("list_standings_seasons", undefined, { ttlMs: 60_000 })
          .then(setHistorySeasons)
          .catch(() => {});
      }, 120);

      if (liveState?.squad?.length) {
        const cd = liveState.career_date;
        invoke<number>("generate_sanction_alerts", {
          squad: liveState.squad,
          inGameDate: cd ? `${cd.day}/${cd.month}/${cd.year}` : `${refYear}`,
        })
          .then((n) => { if (n > 0) refreshInbox(); })
          .catch(() => {});
      }
      return () => window.clearTimeout(deferTimer);
    } else {
      setInboxMessages([]);
      setSelectedInboxId(null);
      setPlayerPromises([]);
      setPlayerInjuries([]);
      setTransferHistory([]);
      setPendingTransfers([]);
      setPlayedMatches([]);
      setCachedFixtures([]);
      setCachedStandings([]);
      setSelectedPlayedMatch(null);
      setSeasonArchive([]);
      setDetailPlayer(null);
      setSquadOrder([]);
      setFormation("4-3-3");
      setSimStats([]);
      setPerfOvr([]);
      setNewsItems([]);
      setTalkDeltas([]);
      setPressDeltas([]);
      setPressView(null);
      setPriorClubStatsMap(new Map());
      setMedicalProfilesMap(new Map());
      lastTeamIdRef.current = null;
    }
  }, [overview, liveState?.career_date?.year, liveState?.career_date?.month]);

  useEffect(() => {
    if (!overview || !detailPlayer) {
      setDetailSeasonHistory([]);
      setDetailCompStats([]);
      setDetailMovements([]);
      setDetailMatchMinutes([]);
      return;
    }
    invokeCached<PlayerSeasonHistoryRow[]>(
      "get_player_season_history",
      { eaPlayerId: detailPlayer.ea_player_id },
      { ttlMs: 2_000 }
    )
      .then(setDetailSeasonHistory)
      .catch(() => setDetailSeasonHistory([]));
    invokeCached<PlayerCompetitionStatRow[]>(
      "get_player_competition_stats",
      { eaPlayerId: detailPlayer.ea_player_id },
      { ttlMs: 2_000 }
    )
      .then(setDetailCompStats)
      .catch(() => setDetailCompStats([]));
    invokeCached<PlayerMovementRow[]>(
      "list_player_movements",
      { eaPlayerId: detailPlayer.ea_player_id },
      { ttlMs: 2_000 }
    )
      .then(setDetailMovements)
      .catch(() => setDetailMovements([]));
    invokeCached<PlayerMatchMinuteRecord[]>(
      "get_player_match_minutes_history",
      { eaPlayerId: detailPlayer.ea_player_id, seasonLabel: null },
      { ttlMs: 2_000 }
    )
      .then(setDetailMatchMinutes)
      .catch(() => setDetailMatchMinutes([]));
  }, [overview, detailPlayer?.ea_player_id, transferHistory.length, marketRefreshTick, playedMatches.length]);

  useEffect(() => {
    if (!overview || !liveState?.in_cm) return;
    let cancelled = false;
    const seasonLabel = getCurrentSeasonLabel();
    const cd = liveState.career_date;
    const inGameDate = cd ? `${cd.day}/${cd.month}/${cd.year}` : `${refYear}`;

    const runSync = async () => {
      const heavy = lastSyncedHeavyRef.current;
      if (liveState.transfer_history?.length && liveState.transfer_history !== heavy.transferHistory) {
        heavy.transferHistory = liveState.transfer_history;
        try {
          const list = await invoke<ClubTransferHistoryRow[]>("sync_live_transfer_history", {
            items: liveState.transfer_history,
            seasonLabel,
            userTeamId: liveState.user_team_id ?? null,
          });
          if (!cancelled) {
            setTransferHistory(list);
          }
        } catch {
          // ignore
        }
      }
      const linksChanged =
        (liveState.player_links?.length ?? 0) > 0 && liveState.player_links !== heavy.playerLinks;
      if (liveState.squad.length > 0 || linksChanged) {
        if (linksChanged) heavy.playerLinks = liveState.player_links;
        try {
          await invoke("sync_live_world_to_db", {
            squad: liveState.squad ?? [],
            playerLinks: linksChanged ? (liveState.player_links ?? []) : [],
            userTeamId: liveState.user_team_id ?? null,
            seasonLabel,
            inGameDate,
          });
        } catch {
          // ignore
        }
      }
      if (liveState.all_player_stats?.length && liveState.all_player_stats !== heavy.allPlayerStats) {
        heavy.allPlayerStats = liveState.all_player_stats;
        try {
          await invoke("save_all_players_season_snapshot", {
            entries: liveState.all_player_stats,
            seasonLabel,
            inGameDate,
            userTeamId: liveState.user_team_id ?? null,
          });
        } catch {
          // ignore
        }
      }
      if (liveState.squad.length > 0) {
        try {
          await invoke("save_player_season_snapshot", {
            squad: liveState.squad,
            seasonLabel,
            eaTeamId: liveState.user_team_id ?? 0,
            teamName: liveState.user_team_name ?? overview.career_name ?? "Mi Club",
            inGameDate,
          });
        } catch {
          // ignore
        }
        let mergedFixtures = liveState.fixtures ?? [];
        try {
          const cached = await invoke<LiveFixture[]>("sync_career_fixtures_cache", {
            seasonLabel,
            fixtures: mergedFixtures,
          });
          if (!cancelled && cached.length > 0) {
            mergedFixtures = cached;
            setCachedFixtures(cached);
          }
        } catch {
          // ignore
        }
        if (
          liveState.team_sheets &&
          Object.keys(liveState.team_sheets).length > 0 &&
          liveState.team_sheets !== heavy.teamSheets
        ) {
          heavy.teamSheets = liveState.team_sheets;
          try {
            const persistedSheets = await invoke<
              Record<string, { formation_id?: number | null; starters: number[] }>
            >("sync_team_sheets_cache", { teamSheets: liveState.team_sheets });
            if (!cancelled) {
              setCachedTeamSheets(persistedSheets);
            }
          } catch {
            // ignore
          }
        }
        if ((liveState.standings ?? []).length > 0 && liveState.standings !== heavy.standings) {
          heavy.standings = liveState.standings;
          try {
            const cachedSt = await invoke<LiveLeagueStanding[]>("sync_live_standings_cache", {
              seasonLabel,
              standings: liveState.standings ?? [],
              currentDateInt: liveState.career_date
                ? liveState.career_date.year * 10000 +
                  liveState.career_date.month * 100 +
                  liveState.career_date.day
                : undefined,
              userLeagueId: liveState.user_league_id ?? undefined,
              enableSimulation: enableLeagueSim,
            });
            if (!cancelled && cachedSt.length > 0) {
              setCachedStandings(cachedSt);
              invoke<LiveFixture[]>("sync_career_fixtures_cache", {
                seasonLabel,
                fixtures: [],
              })
                .then((fxRows) => {
                  if (!cancelled && fxRows.length > 0) setCachedFixtures(fxRows);
                })
                .catch(() => {});
              invokeCached<string[]>("list_standings_seasons", undefined, { ttlMs: 60_000 })
                .then((seasons) => {
                  if (!cancelled) setHistorySeasons(seasons);
                })
                .catch(() => {});
              if (activeStandingLeagueId > 0) {
                void refreshLeagueChampions(activeStandingLeagueId);
              }
            }
          } catch {
            // ignore
          }
          if (liveState.player_awards?.length) {
            try {
              const newsUpdated = await invoke<NewsItem[]>("sync_player_awards_cache", {
                seasonLabel,
                inGameDate: liveState.career_date
                  ? `${liveState.career_date.day}/${liveState.career_date.month}/${liveState.career_date.year}`
                  : `1/8/${refYear}`,
                userTeamName: liveState.user_team_name ?? overview.career_name ?? "Mi Club",
                awards: liveState.player_awards,
                gender: genderMode,
              });
              if (!cancelled) setNewsItems(newsUpdated);
            } catch {
              // ignore
            }
          }
        }
        try {
          const matches = await invoke<PlayedMatchRow[]>("sync_played_matches_from_state", {
            seasonLabel,
            userTeamName: liveState.user_team_name ?? overview.career_name ?? "Mi Club",
            careerDate: liveState.career_date ?? null,
            squad: liveState.squad,
            fixtures: mergedFixtures,
          });
          if (!cancelled) {
            setPlayedMatches(matches);
          }
        } catch {
          // ignore
        }
      }
      if ((liveState.user_team_id ?? 0) > 0) {
        try {
          const priorRows = await invoke<PriorClubSeasonStat[]>(
            "list_prior_club_season_stats",
            {
              seasonLabel,
              currentEaTeamId: liveState.user_team_id ?? 0,
            }
          );
          if (!cancelled) {
            const map = new Map<number, PriorClubSeasonStat>();
            for (const row of priorRows) {
              map.set(row.ea_player_id, row);
            }
            setPriorClubStatsMap(map);
          }
        } catch {
          // ignore
        }
      }
      if (!cancelled) {
        setMarketRefreshTick((t) => t + 1);
        refreshNews();
        refreshTalkDeltas();
      }
    };

    runSync();
    return () => {
      cancelled = true;
    };
  }, [
    overview,
    liveState?.in_cm,
    liveState?.squad,
    liveState?.player_links,
    liveState?.transfer_history,
    liveState?.all_player_stats,
    liveState?.user_team_id,
    liveState?.career_date?.year,
    liveState?.career_date?.month,
    liveState?.career_date?.day,
  ]);

  const lastInboxCareerDateRef = useRef<string | null>(null);

  useEffect(() => {
    if (!overview || !liveState?.in_cm || !liveState.career_date) {
      if (!overview) lastInboxCareerDateRef.current = null;
      return;
    }
    const cd = liveState.career_date;
    const dateKey = `${cd.day}/${cd.month}/${cd.year}`;
    const currentDateInt = cd.year * 10000 + cd.month * 100 + cd.day;

    const runDuePendingTransfers = () => {
      invoke<PendingTransferRow[]>("process_due_pending_transfers", {
        currentDate: dateKey,
        currentDateInt,
        seasonLabel: getCurrentSeasonLabel(),
        currentYear: cd.year,
      })
        .then((executed) => {
          if (executed.length > 0) {
            refreshPendingTransfers();
            refreshTransferHistory();
            refreshInbox();
            setNoticeModal({
              tone: "success",
              title:
                executed.length === 1
                  ? "¡Mercado abierto: operación oficial!"
                  : `¡Mercado abierto: ${executed.length} operaciones oficiales!`,
              message: `Se ha alcanzado la apertura de ventana (${dateKey}) y se han ejecutado en EA FC 25 los acuerdos previos pendientes.`,
              details: [
                ...executed.slice(0, 6).map(
                  (pt) =>
                    `${pt.player_name}: ${pt.from_team_name} → ${pt.to_team_name}${
                      pt.fee > 0 ? ` (${formatMoney(pt.fee)})` : ""
                    }`
                ),
                "Órdenes enviadas a EA FC 25: haz clic o navega en el juego para aplicarlas.",
              ],
            });
          }
        })
        .catch(() => {});
    };

    if (lastInboxCareerDateRef.current === null) {
      lastInboxCareerDateRef.current = dateKey;
      runDuePendingTransfers();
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
          if (res.medical_profiles?.length) applyMedicalProfiles(res.medical_profiles);
          const activeInjs = res.injuries.filter((i) => i.status === "active");
          if (activeInjs.length > 0 || res.newly_recovered_ids.length > 0) {
            applyInjuryBridgeFitness(activeInjs, res.newly_recovered_ids);
          }
          if (res.newly_recovered_ids.length > 0) refreshInbox();
        })
        .catch(() => {});
      // Reintento único a los 5.5 s para recoger las lesiones cacheadas tras terminar el escaneo inicial de RAM (~4 s)
      window.setTimeout(() => {
        if (!careerOpenRef.current) return;
        invoke<InjurySyncResponse>("evaluate_or_simulate_injuries", {
          squad: liveState.squad ?? [],
          inGameDate: dateKey,
          rollNew: false,
          guaranteeOne: false,
        })
          .then((res) => {
            setPlayerInjuries(res.injuries);
            if (res.medical_profiles?.length) applyMedicalProfiles(res.medical_profiles);
            if (res.newly_injured_ids.length > 0 || res.newly_recovered_ids.length > 0) {
              refreshInbox();
            }
          })
          .catch(() => {});
      }, 5500);
      return;
    }
    if (lastInboxCareerDateRef.current !== dateKey) {
      lastInboxCareerDateRef.current = dateKey;
      runDuePendingTransfers();
      invoke<InboxMessage[]>("simulate_inbox_messages", {
        squad: liveState.squad ?? [],
        userTeamId: liveState.user_team_id ?? null,
        userTeamName: liveState.user_team_name ?? overview.career_name ?? "Mi Club",
        inGameDate: dateKey,
        currentYear: cd.year,
        manual: false,
        isNationalTeam: isManagingNationalTeam,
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
          if (res.medical_profiles?.length) applyMedicalProfiles(res.medical_profiles);
          const activeInjs = res.injuries.filter((i) => i.status === "active");
          if (res.newly_injured_ids.length > 0 || res.newly_recovered_ids.length > 0) {
            const changedSet = new Set(res.newly_injured_ids);
            const changedUpdates = [
              ...activeInjs
                .filter((i) => !i.is_infiltrated && changedSet.has(i.ea_player_id))
                .map((i) => ({ ea_player_id: i.ea_player_id, fitness: i.fitness_impact || 5 })),
              ...res.newly_recovered_ids.map((pid) => ({ ea_player_id: pid, fitness: 95 })),
            ];
            applyInjuryBridgeFitness(activeInjs, res.newly_recovered_ids, changedUpdates);
            refreshInbox();
          }
        })
        .catch(() => {});
      return;
    }
    // Aunque no haya cambiado el día, sincronizar posibles lesiones nuevas del motor de EA FC 25
    invoke<InjurySyncResponse>("evaluate_or_simulate_injuries", {
      squad: liveState.squad ?? [],
      inGameDate: dateKey,
      rollNew: false,
      guaranteeOne: false,
    })
      .then((res) => {
        setPlayerInjuries(res.injuries);
        if (res.medical_profiles?.length) applyMedicalProfiles(res.medical_profiles);
        if (res.newly_injured_ids.length > 0 || res.newly_recovered_ids.length > 0) {
          refreshInbox();
        }
      })
      .catch(() => {});
  }, [overview, liveState?.in_cm, liveState?.career_date?.day, liveState?.career_date?.month, liveState?.career_date?.year, isManagingNationalTeam]);

  useEffect(() => {
    if (!overview || !liveState?.user_team_id) {
      setIsDbTeamNational(false);
      return;
    }
    invoke<boolean>("is_team_national", { eaTeamId: liveState.user_team_id })
      .then(setIsDbTeamNational)
      .catch(() => setIsDbTeamNational(false));
  }, [overview, liveState?.user_team_id]);

  async function handleSimulateInbox() {
    if (isManagingNationalTeam) {
      setNoticeModal({
        tone: "info",
        title: "Selección Nacional",
        message: "Mientras diriges una selección nacional no hay ofertas de fichajes ni cesiones de clubes.",
      });
      return;
    }
    const cd = liveState?.career_date;
    const inGameDate = cd ? `${cd.day}/${cd.month}/${cd.year}` : `${refYear}`;
    try {
      const msgs = await invoke<InboxMessage[]>("simulate_inbox_messages", {
        squad: liveState?.squad ?? [],
        userTeamId: liveState?.user_team_id ?? null,
        userTeamName: liveState?.user_team_name ?? overview?.career_name ?? "Mi Club",
        inGameDate,
        currentYear: cd?.year ?? refYear,
        manual: true,
        isNationalTeam: isManagingNationalTeam,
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
    const releaseClauseRaw = Number(linked?.release_clause ?? payload.release_clause ?? 0);
    const releaseClause = releaseClauseRaw > 0 ? releaseClauseRaw : null;
    const wageNow = linked?.wage ?? 35_000;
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
      replyMessage:
        releaseClause && offeredFee >= releaseClause
          ? `${buyerTeamName} ha pagado la cláusula de rescisión (${formatMoney(releaseClause)}): no puedes bloquear la venta, pero puedes hablar con el jugador para convencerle de quedarse.`
          : `${buyerTeamName} ha puesto sobre la mesa ${formatMoney(offeredFee)}. Puedes aceptar directamente o contraofertar.`,
      releaseClause,
      buyerOvr: payload.buyer_ovr != null ? Number(payload.buyer_ovr) : null,
      clauseKind: "renewal",
      clauseWage: Math.round((wageNow * 1.2) / 500) * 500,
      clauseYears: 4,
      clauseNewClause: releaseClause
        ? Math.round((releaseClause * 1.5) / 1_000_000) * 1_000_000
        : 0,
      clauseResult: null,
      clauseApplied: false,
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
  const unreadImportantNews = useMemo(
    () => newsItems.filter((n) => n.importance >= 2 && !n.is_read).length,
    [newsItems]
  );

  useEffect(() => {
    if (overview && activeTab === "leagues" && leaguesViewMode === "history") {
      refreshStandingsHistory();
    }
  }, [overview, activeTab, leaguesViewMode]);

  const activeStandingLeagueId = useMemo(() => {
    const baseSt = selectStandings(cachedStandings, liveState?.standings);
    const liveLeagues = baseSt.filter(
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
    return found?.league_id ?? liveState?.user_league_id ?? 0;
  }, [
    cachedStandings,
    liveState?.standings,
    liveState?.user_league_id,
    historyStandings,
    leaguesViewMode,
    standingsLeagueId,
    genderMode,
  ]);

  // Liga real del equipo del usuario según la sincronización (standings por
  // user_league_id); null si aún no consta: la UI usa genéricos neutros.
  const userLeagueName =
    selectStandings(cachedStandings, liveState?.standings).find(
      (st) => st.league_id === liveState?.user_league_id
    )?.league_name?.trim() || null;
  // Competiciones reales de la partida para selectores (sin hardcodear ligas).
  const knownCompetitionNames = Array.from(
    new Set(
      [
        userLeagueName,
        ...selectStandings(cachedStandings, liveState?.standings).map((st) => st.league_name),
        ...(liveState?.comp_progress ?? []).map((c) => c.comp_name),
        ...selectFixtures(cachedFixtures, liveState?.fixtures).map((fx) => fx.comp_name),
      ]
        .map((n) => n?.trim())
        .filter((n): n is string => Boolean(n))
    )
  );

  async function refreshLeagueChampions(lid: number) {
    if (!overview) return;
    try {
      const rows = await invokeCached<LeagueChampionRow[]>(
        "list_league_champions",
        { eaLeagueId: lid },
        { ttlMs: 60_000 }
      );
      setLeagueChampions(rows);
    } catch {
      setLeagueChampions([]);
    }
  }

  useEffect(() => {
    setCompSeason("");
    if (overview && activeTab === "leagues" && activeStandingLeagueId) {
      refreshLeagueChampions(activeStandingLeagueId);
    }
  }, [overview, activeTab, activeStandingLeagueId]);

  async function handleSaveStandingsSnapshot() {
    const st = selectStandings(cachedStandings, liveState?.standings);
    if (st.length === 0) return;
    const cd = liveState?.career_date;
    const y = cd ? (cd.month >= 7 ? cd.year : cd.year - 1) : refYear;
    const seasonLabel = `${y}/${String((y + 1) % 100).padStart(2, "0")}`;
    try {
      const count = await invoke<number>("save_standings_snapshot", {
        seasonLabel,
        standings: st,
      });
      invalidateInvokeCache("list_standings_seasons");
      invalidateInvokeCache("get_standings_history");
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

  async function refreshAssets(includeCounts = false) {
    try {
      const a = await invoke<AssetsStatus>("get_assets_status", { includeCounts });
      setAssets(a);
      if (includeCounts) setAssetsReady(true);
    } catch {
      if (includeCounts) setAssetsReady(true);
    }
  }

  useEffect(() => {
    if (!assets || !assetsReady) return;
    if (crestsDecoded) return;
    let cancelled = false;
    const urls = new Set<string>();
    const uid = liveState?.user_team_id;
    if (uid) {
      const u = getCrestUrl(assets, uid);
      if (u) urls.add(u);
    }
    for (const fx of selectFixtures(cachedFixtures, liveState?.fixtures).slice(0, 8)) {
      const hu = getCrestUrl(assets, fx.home_team_id);
      const au = getCrestUrl(assets, fx.away_team_id);
      if (hu) urls.add(hu);
      if (au) urls.add(au);
    }
    const list = Array.from(urls);
    if (list.length === 0) {
      setCrestsDecoded(true);
      return;
    }
    const safety = window.setTimeout(() => {
      if (!cancelled) setCrestsDecoded(true);
    }, 3500);
    Promise.all(
      list.map(
        (src) =>
          new Promise<void>((resolve) => {
            const img = new Image();
            img.onload = () => {
              if (typeof img.decode === "function") {
                img.decode().then(resolve).catch(resolve);
              } else {
                resolve();
              }
            };
            img.onerror = () => resolve();
            img.src = src;
          })
      )
    ).then(() => {
      window.clearTimeout(safety);
      if (!cancelled) setCrestsDecoded(true);
    });
    return () => {
      cancelled = true;
      window.clearTimeout(safety);
    };
  }, [assets, assetsReady, crestsDecoded, liveState?.user_team_id, liveState?.fixtures, cachedFixtures]);

  useEffect(() => {
    refreshLauncher();
    void refreshAssets(true);

    invoke<BridgeStatus>("get_bridge_status")
      .then((st) => {
        setBridgeStatus(st);
        if (st.last_state) setLiveState(st.last_state);
        const mr = (st as BridgeStatus & { last_match_result?: Record<string, unknown> | null }).last_match_result;
        const mrUpd = Number(mr?.updated_at ?? 0);
        if (mr && mrUpd > 0 && mrUpd !== lastMatchResultUpdatedRef.current && careerOpenRef.current) {
          lastMatchResultUpdatedRef.current = mrUpd;
          const payloadDate = mr.career_date as { day: number; month: number; year: number } | undefined;
          const seasonLabel =
            matchSyncSeasonRef.current ||
            seasonLabelFromDate(payloadDate, new Date().getFullYear());
          invoke<PlayedMatchRow[]>("record_match_result_payload", {
            seasonLabel,
            payload: mr,
          })
            .then((rows) => setPlayedMatches(rows))
            .catch(() => {});
        }
      })
      .catch(() => {});

    invoke<LiveEditorInfo>("detect_live_editor")
      .then((info) => {
        setLeInfo(info);
        if (info.le_install_dir) setLeInstallDir(info.le_install_dir);
      })
      .catch(() => {});

    const unlistenState = listen<CareerStatePayload>("bridge:career_state", (ev) => {
      const next = ev.payload;
      setLiveState((prev) => {
        // Ignorar duplicados exactos emitidos por ráfagas del watcher de archivos
        if (
          prev &&
          next.updated_at &&
          prev.updated_at === next.updated_at &&
          Boolean(prev.partial) === Boolean(next.partial) &&
          (prev.standings?.length ?? 0) === (next.standings?.length ?? 0)
        ) {
          return prev;
        }
        // Preservar team_kits y team_sheets del mismo club incluso en eventos completos
        // si el nuevo volcado llega transitoriamente vacío (p. ej. recarga o transición de menú).
        const sameTeam = Boolean(prev && prev.user_team_id && prev.user_team_id === next.user_team_id);
        const keptTeamSheets =
          next.team_sheets && Object.keys(next.team_sheets).length > 0
            ? next.team_sheets
            : sameTeam
              ? prev?.team_sheets
              : next.team_sheets;
        const keptTeamKits =
          next.team_kits?.length
            ? next.team_kits
            : sameTeam
              ? prev?.team_kits
              : next.team_kits;

        if (next.partial && prev && prev.in_cm && next.in_cm) {
          return {
            ...prev,
            ...next,
            user_league_id: next.user_league_id ?? prev.user_league_id,
            standings: next.standings?.length ? next.standings : prev.standings,
            comp_progress: next.comp_progress?.length ? next.comp_progress : prev.comp_progress,
            youth_academy: next.youth_academy?.length ? next.youth_academy : prev.youth_academy,
            youth_scouts: next.youth_scouts?.length ? next.youth_scouts : prev.youth_scouts,
            youth_missions: next.youth_missions?.length ? next.youth_missions : prev.youth_missions,
            transfer_history: next.transfer_history?.length
              ? next.transfer_history
              : prev.transfer_history,
            all_player_stats: next.all_player_stats?.length
              ? next.all_player_stats
              : prev.all_player_stats,
            player_links: next.player_links?.length ? next.player_links : prev.player_links,
            team_sheets: keptTeamSheets,
            team_kits: keptTeamKits,
          };
        }
        return {
          ...next,
          team_sheets: keptTeamSheets,
          team_kits: keptTeamKits,
        };
      });
      setBridgeFeedback(
        next.in_cm
          ? `Sincronizado (${next.trigger_event ?? "auto"}): ${next.user_team_name ?? "Modo Carrera"}`
          : "EA FC 25 fuera de Modo Carrera"
      );
    });

    const unlistenMatch = listen<Record<string, unknown>>("bridge:match_result", (ev) => {
      if (!careerOpenRef.current) return;
      const upd = Number(ev.payload.updated_at ?? 0);
      if (upd > 0 && upd === lastMatchResultUpdatedRef.current) return;
      if (upd > 0) lastMatchResultUpdatedRef.current = upd;
      const payloadDate = ev.payload.career_date as
        | { day: number; month: number; year: number }
        | undefined;
      const seasonLabel =
        matchSyncSeasonRef.current ||
        seasonLabelFromDate(payloadDate, new Date().getFullYear());
      invoke<PlayedMatchRow[]>("record_match_result_payload", {
        seasonLabel,
        payload: ev.payload,
      })
        .then((rows) => {
          setPlayedMatches(rows);
          const curDateInt = payloadDate
            ? payloadDate.year * 10000 + payloadDate.month * 100 + payloadDate.day
            : undefined;
          return invoke<LiveLeagueStanding[]>("sync_live_standings_cache", {
            seasonLabel,
            standings: [],
            currentDateInt: curDateInt,
            userLeagueId: undefined,
            enableSimulation: enableLeagueSim,
          });
        })
        .then((stRows) => {
          if (stRows.length > 0) setCachedStandings(stRows);
          return invoke<LiveFixture[]>("sync_career_fixtures_cache", {
            seasonLabel,
            fixtures: [],
          });
        })
        .then((fxRows) => {
          if (fxRows.length > 0) setCachedFixtures(fxRows);
        })
        .catch(() => {});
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
        edit_player: "Jugador editado en EA FC 25",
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
        } // éxito: solo feedback del bridge, sin doble aviso modal
      }
    });

    const unlistenCalHttp = listen<LiveFixture[]>("touchline://calendar-updated", (ev) => {
      if (!careerOpenRef.current) return;
      if (Array.isArray(ev.payload) && ev.payload.length > 0) {
        setCachedFixtures(ev.payload);
      }
    });

    const closeCtx = () => setCtxMenu(null);
    window.addEventListener("click", closeCtx);

    return () => {
      unlistenState.then((fn) => fn());
      unlistenMatch.then((fn) => fn());
      unlistenAck.then((fn) => fn());
      unlistenCalHttp.then((fn) => fn());
      window.removeEventListener("click", closeCtx);
    };
  }, []);

  // Reset de todo el estado ligado a la BD abierta: sin esto, el liveState y
  // las cachés de la carrera anterior contaminan la nueva al abrir otra BD.
  function resetCareerScopedState() {
    invalidateInvokeCache();
    clearCareerPrefCache();
    setLiveState(null);
    setCachedFixtures([]);
    setCachedStandings([]);
    setPriorClubStatsMap(new Map());
    setInboxMessages([]);
    setSelectedInboxId(null);
    setPlayerPromises([]);
    setPlayerInjuries([]);
    setMedicalProfilesMap(new Map());
    setPlayedMatches([]);
    setSelectedPlayedMatch(null);
    setTransferHistory([]);
    setPendingTransfers([]);
    setSeasonArchive([]);
    setNewsItems([]);
    setTalkDeltas([]);
    setPressDeltas([]);
    setPressView(null);
    setDetailPlayer(null);
    setSquadOrder([]);
    setFormation("4-3-3");
    setSimStats([]);
    setPerfOvr([]);
    setHistorySeasons([]);
    setSelectedHistorySeason("");
    setHistoryStandings([]);
    setLeagueChampions([]);
    setCalInitialized(false);
    setActiveTab("club");
    lastTeamIdRef.current = null;
    lastInboxCareerDateRef.current = null;
    matchSyncSeasonRef.current = "";
    playersLoadedRef.current = false;
    playersQueryRef.current = "";
  }

  async function loadCareerData() {
    const [ov, nats, rl, st] = await Promise.all([
      invoke<CareerOverview>("get_career_overview"),
      invokeCached<string[]>("list_nationalities", undefined, {
        ttlMs: 5 * 60_000,
        persist: true,
      }),
      invokeCached<CareerRules>("get_career_rules", undefined, {
        ttlMs: 5 * 60_000,
        persist: true,
      }),
      // Se pide a la vez que la carga inicial para que overview + liveState
      // entren en el mismo lote de render y los efectos no hagan una primera
      // pasada offline seguida de la pasada online (lecturas duplicadas).
      invoke<BridgeStatus>("get_bridge_status").catch(() => null),
    ]);
    setOverview(ov);
    careerOpenRef.current = true;
    if (st) {
      setBridgeStatus(st);
      if (st.last_state) setLiveState(st.last_state);
      const mr = (st as BridgeStatus & { last_match_result?: Record<string, unknown> | null }).last_match_result;
      const mrUpd = Number(mr?.updated_at ?? 0);
      if (mr && mrUpd > 0 && mrUpd !== lastMatchResultUpdatedRef.current) {
        lastMatchResultUpdatedRef.current = mrUpd;
        const payloadDate = mr.career_date as { day: number; month: number; year: number } | undefined;
        const seasonLabel =
          matchSyncSeasonRef.current ||
          seasonLabelFromDate(payloadDate, new Date().getFullYear());
        invoke<PlayedMatchRow[]>("record_match_result_payload", {
          seasonLabel,
          payload: mr,
        })
          .then((rows) => setPlayedMatches(rows))
          .catch(() => {});
      }
    }
    // Las ligas, equipos y jugadores los cargan sus efectos reactivos con
    // clave de filtros (y caché), evitando lecturas duplicadas al abrir.
    setNationalities(nats);
    invokeCached<Array<{ id: number; name: string }>>(
      "list_nationality_options",
      undefined,
      { ttlMs: 5 * 60_000, persist: true }
    )
      .then(setNationalityOptions)
      .catch(() => {});
    setRules(rl);
  }

  async function handleCreateCareer(e: React.FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    resetCareerScopedState();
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
    resetCareerScopedState();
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
      if (action === "sync_state" && careerOpenRef.current) {
        const sLabel = getCurrentSeasonLabel();
        const cdNow = liveState?.career_date;
        const cdInt = cdNow ? cdNow.year * 10000 + cdNow.month * 100 + cdNow.day : undefined;
        invoke<LiveLeagueStanding[]>("sync_live_standings_cache", {
          seasonLabel: sLabel,
          standings: [],
          currentDateInt: cdInt,
          userLeagueId: liveState?.user_league_id ?? undefined,
          enableSimulation: enableLeagueSim,
        })
          .then((stRows) => {
            if (stRows.length > 0) setCachedStandings(stRows);
            return invoke<LiveFixture[]>("sync_career_fixtures_cache", {
              seasonLabel: sLabel,
              fixtures: [],
            });
          })
          .then((fxRows) => {
            if (fxRows.length > 0) setCachedFixtures(fxRows);
          })
          .catch(() => {});
      }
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
      invalidateInvokeCache("get_career_rules");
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
    const tid = liveState?.user_team_id ?? null;
    if (tid !== lastTeamIdRef.current) {
      lastTeamIdRef.current = tid;
      setSquadOrder([]);
      setFormation("4-3-3");
      setDetailPlayer(null);
      setSelectedPlayedMatch(null);
      setSquadSort(null);
    }
    if (!teamStorageKey) return;
    // Formación y orden viven en la BD de la carrera (meta), no en
    // localStorage; loadCareerPref migra la copia local antigua si existe.
    let cancelled = false;
    const squadIds = new Set((liveState?.squad ?? []).map((pl) => pl.playerid));
    void (async () => {
      const [savedForm, savedOrder] = await Promise.all([
        loadCareerPref(`${teamStorageKey}_formation`),
        loadCareerPref(`${teamStorageKey}_order`),
      ]);
      if (cancelled) return;
      if (savedForm && isValidFormation(savedForm)) setFormation(savedForm);
      if (savedOrder) {
        try {
          const parsed = JSON.parse(savedOrder);
          if (Array.isArray(parsed)) {
            const clean = [...new Set(parsed.filter((x) => Number.isInteger(x) && squadIds.has(x)))];
            if (clean.length > 0) setSquadOrder(clean);
          }
        } catch {
          // Orden corrupto en BD: se ignora y manda el orden automático.
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [teamStorageKey, liveState?.squad]);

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
    void saveCareerPref(`${teamStorageKey}_order`, JSON.stringify(nextOrder));
    void saveCareerPref(`${teamStorageKey}_formation`, nextFormation);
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
          cmp = getClubScopedStats(pa).apps - getClubScopedStats(pb).apps;
          break;
        case "min":
          cmp = getClubScopedStats(pa).minutes - getClubScopedStats(pb).minutes;
          break;
        case "goals":
          cmp = getClubScopedStats(pa).goals - getClubScopedStats(pb).goals;
          break;
        case "assists":
          cmp = getClubScopedStats(pa).assists - getClubScopedStats(pb).assists;
          break;
        case "xg":
          cmp = getClubScopedStats(pa).xg - getClubScopedStats(pb).xg;
          break;
        case "rating": {
          const sa = getClubScopedStats(pa).avgRating;
          const sb = getClubScopedStats(pb).avgRating;
          const ra = sa ? (sa > 10 ? sa / 10 : sa) : 0;
          const rb = sb ? (sb > 10 ? sb / 10 : sb) : 0;
          cmp = ra - rb;
          break;
        }
        case "cards": {
          const sa = getClubScopedStats(pa);
          const sb = getClubScopedStats(pb);
          const ca = sa.yellowCards + sa.redCards * 3;
          const cb = sb.yellowCards + sb.redCards * 3;
          cmp = ca - cb;
          break;
        }
        case "wage":
          cmp = (pa.wage ?? 0) - (pb.wage ?? 0);
          break;
        case "contract":
          cmp = (pa.contract_until ?? 9999) - (pb.contract_until ?? 9999);
          break;
        case "condition":
          cmp =
            estimatePlayerCondition(pa, activeInjuriesMap.get(pa.playerid)).score -
            estimatePlayerCondition(pb, activeInjuriesMap.get(pb.playerid)).score;
          break;
        case "morale": {
          const ma = effectiveMorale(pa, talkDeltas).score ?? 72;
          const mb = effectiveMorale(pb, talkDeltas).score ?? 72;
          cmp = ma - mb;
          break;
        }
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
  }, [orderedSquad, squadSort, activeInjuriesMap, priorClubStatsMap, talkDeltas]);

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
    const first25 = assignJerseys1To25(orderedSquad);
    const used = new Set(first25.values());
    const updates: { ea_player_id: number; jersey: number }[] = [...first25.entries()].map(
      ([ea_player_id, jersey]) => ({ ea_player_id, jersey })
    );
    let resNum = 26;
    for (const pl of orderedSquad) {
      if (first25.has(pl.playerid)) continue;
      while (used.has(resNum)) resNum += 1;
      used.add(resNum);
      updates.push({ ea_player_id: pl.playerid, jersey: resNum });
      resNum += 1;
    }
    const ok = await sendBridgeAction("set_jersey_number", { updates });
    if (!ok) return;
    const mapById = new Map(updates.map((u) => [u.ea_player_id, u.jersey]));
    setLiveState((prev) =>
      prev
        ? { ...prev, squad: prev.squad.map((sp) => mapById.has(sp.playerid) ? { ...sp, jersey: mapById.get(sp.playerid)! } : sp) }
        : prev
    );
    await invoke("update_player_jerseys_in_db", {
      updates: updates.map((u) => [u.ea_player_id, u.jersey]),
    }).catch(() => {});
    setMarketRefreshTick((t) => t + 1);
    setNoticeModal({
      tone: "success",
      title: "Dorsales 1–25: orden enviada",
      message: `Orden enviada a EA FC 25 con ${updates.length} dorsales (25 fichas sin duplicados, resto desde el 26). Haz clic o navega en el juego para aplicarla; el aviso del bridge confirmará el resultado.`,
    });
  }

  async function openPlayerProfileByEaId(eaPlayerId: number, fallbackName?: string) {
    try {
      const row = await invoke<PlayerRow | null>("get_player_by_ea_id", {
        eaPlayerId,
        refYear,
      });
      if (row) {
        setDetailPlayer(row);
        return;
      }
    } catch {
      // ignore
    }
    if (fallbackName) {
      setSearch(fallbackName);
      setActiveTab("market");
    }
  }

  async function openClubProfile(eaTeamId: number, name: string, leagueHint?: string) {
    if (!eaTeamId || eaTeamId === 111592 || eaTeamId === 131368) return;
    setDetailPlayer(null);
    setSelectedPlayedMatch(null);
    setClubJobInterest(null);
    const baseSt = selectStandings(cachedStandings, liveState?.standings);
    let foundLeague = leagueHint;
    let pos: number | undefined;
    let pts: number | undefined;
    let played: number | undefined;
    for (const lg of baseSt) {
      if ((lg.is_women ? 1 : 0) !== genderMode) continue;
      const row = lg.teams.find((t) => t.team_id === eaTeamId);
      if (row) {
        if (!foundLeague) foundLeague = lg.league_name;
        pos = row.pos;
        pts = row.pts;
        played = row.played;
        break;
      }
    }
    const dbTeam = teams.find((t) => t.ea_team_id === eaTeamId);
    const cachedRoster = clubRosterCacheRef.current.get(eaTeamId);
    if (cachedRoster) {
      setClubProfile({
        eaTeamId,
        name,
        leagueName: foundLeague,
        pos,
        pts,
        played,
        players: cachedRoster,
        loading: false,
      });
      return;
    }
    setClubProfile({
      eaTeamId,
      name,
      leagueName: foundLeague,
      pos,
      pts,
      played,
      players: [],
      loading: true,
    });
    if (!dbTeam) {
      setClubProfile((prev) => (prev ? { ...prev, loading: false } : prev));
      return;
    }
    try {
      const roster = await invoke<PlayerRow[]>("list_players", {
        filter: {
          team_id: dbTeam.id,
          gender: genderMode,
          sort_by: "ovr",
          reference_year: refYear,
          limit: 100,
        },
      });
      clubRosterCacheRef.current.set(eaTeamId, roster);
      setClubProfile((prev) =>
        prev && prev.eaTeamId === eaTeamId ? { ...prev, players: roster, loading: false } : prev
      );
    } catch {
      setClubProfile((prev) => (prev ? { ...prev, loading: false } : prev));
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

  async function handleTalkToPlayer(eaPlayerId: number, playerName: string, talkType: string) {
    const cd = liveState?.career_date;
    const player = (liveState?.squad ?? []).find((p) => p.playerid === eaPlayerId) ?? null;
    setTalkBusy(true);
    try {
      const view = await invoke<ConversationView>("start_player_conversation", {
        eaPlayerId,
        playerName,
        topic: talkType,
        inGameDate: cd ? `${cd.day}/${cd.month}/${cd.year}` : `${refYear}`,
        player,
        squad: liveState?.squad ?? [],
        clause: null,
      });
      if (view.blocked_reason) {
        setNoticeModal({
          tone: "warning",
          title: `Charla no disponible con ${playerName}`,
          message: view.blocked_reason,
          details: ["No se ha registrado charla ni cambia la moral."],
        });
        return;
      }
      setConversation({ view, clause: false });
    } catch (err) {
      setNoticeModal({ tone: "error", title: "No se pudo hablar con el jugador", message: String(err) });
    } finally {
      setTalkBusy(false);
    }
  }

  // Enfriamiento de charlas según deltas recientes (7 días cualquier charla,
  // 14 mismo tipo): para deshabilitar botones con motivo.
  function talkCooldownReason(eaPlayerId: number, talkType: string): string | null {
    const mine = talkDeltas.filter((t) => t.ea_player_id === eaPlayerId);
    const same = mine.filter((t) => t.talk_type === talkType).sort((a, b) => a.days_ago - b.days_ago)[0];
    if (same && same.days_ago < 14) {
      return `Mismo tipo de charla hace ${same.days_ago} día(s): espera ${14 - same.days_ago} más.`;
    }
    const any = [...mine].sort((a, b) => a.days_ago - b.days_ago)[0];
    if (any && any.days_ago < 7) {
      return `Ya hablaste con él hace ${any.days_ago} día(s): espera ${7 - any.days_ago} más.`;
    }
    return null;
  }

  async function startTransferNegotiation(p: PlayerRow) {
    if (
      (liveState?.user_team_id && p.ea_team_id === liveState.user_team_id) ||
      (p.ea_player_id && (liveState?.squad ?? []).some((sp) => sp.playerid === p.ea_player_id))
    ) {
      setNoticeModal({
        tone: "warning",
        title: "Jugador de tu plantilla",
        message: `${p.full_name} ya es de tu club: no puedes ficharlo ni pedir su cesión. Para renovarle usa «Renovar» desde Plantilla.`,
      });
      return;
    }
    if (isManagingNationalTeam) {
      setNoticeModal({
        tone: "warning",
        title: "Modo Selección Nacional",
        message: "Las selecciones nacionales no pueden fichar ni solicitar cesiones de futbolistas.",
      });
      return;
    }
    if (p.ea_player_id && pendingTransferByPid.has(p.ea_player_id)) {
      const existing = pendingTransferByPid.get(p.ea_player_id)!;
      setNoticeModal({
        tone: "warning",
        title: "Acuerdo ya cerrado",
        message: `Ya existe un preacuerdo cerrado por ${p.full_name}.`,
        details: [
          `Se hará oficial el ${existing.effective_date} (${existing.from_team_name} → ${existing.to_team_name}).`,
          "Puedes revisarlo o cancelarlo desde HUB de Fichajes → Historial.",
        ],
      });
      return;
    }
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
      releaseClause: isFreeAgent
        ? 0
        : (p.release_clause && p.release_clause > 0 ? p.release_clause : 0),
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
    invokeCached<LeagueSummary[]>(
      "list_leagues",
      { gender: genderMode },
      { ttlMs: 5 * 60_000, persist: true }
    )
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
    invokeCached<TeamSummary[]>(
      "list_teams",
      { leagueId: selectedLeague, gender: genderMode },
      { ttlMs: 20_000 }
    )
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
    const queryKey = JSON.stringify([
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
    // Fuera de Mercado no se relanza la consulta por cada tick de refresco
    // (sincronizaciones de partido, fichajes, etc.): los datos ya cargados
    // siguen siendo válidos para Noticias/Club. Al entrar en Mercado o
    // cambiar los filtros sí se vuelve a consultar.
    if (
      playersLoadedRef.current &&
      playersQueryRef.current === queryKey &&
      activeTab !== "market"
    ) {
      return;
    }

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
        .then((res) => {
          playersLoadedRef.current = true;
          playersQueryRef.current = queryKey;
          setPlayers(res);
        })
        .catch((err) => setError(String(err)));
    }, 150);
    return () => clearTimeout(timer);
  }, [
    overview,
    activeTab,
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
    const ovrs = sq.map((p) => p.ovr).filter((v): v is number => typeof v === "number" && v > 0);
    const pots = sq.map((p) => p.pot).filter((v): v is number => typeof v === "number" && v > 0);
    return {
      avgOvr: ovrs.length ? Math.round((ovrs.reduce((a, b) => a + b, 0) / ovrs.length) * 10) / 10 : 0,
      avgPot: pots.length ? Math.round((pots.reduce((a, b) => a + b, 0) / pots.length) * 10) / 10 : 0,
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
        {(busy || (!paths && !error) || !assetsReady) && (
          <div className="app-loading-overlay" role="status" aria-live="polite">
            <div className="app-loading-card">
              <div className="app-spinner" aria-hidden="true" />
              <strong>
                {busy
                  ? "Cargando carrera…"
                  : !assetsReady
                    ? "Cargando escudos, banderas y caras…"
                    : "Iniciando Touchline FC…"}
              </strong>
              <small className="muted">
                {busy
                  ? "Abriendo base de datos SQLite y sincronizando plantilla y competiciones."
                  : "Preparando los assets locales del juego para mostrar la interfaz."}
              </small>
            </div>
          </div>
        )}
        <header className="launcher-header">
          <span className="badge">v0.11.0 · Modo Carrera Simulador</span>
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
      {(busy || !assetsReady || !assets || !crestsDecoded) && (
        <div className="app-loading-overlay" role="status" aria-live="polite">
          <div className="app-loading-card">
            <div className="app-spinner" aria-hidden="true" />
            <strong>
              {busy ? "Cargando carrera…" : "Cargando escudos, banderas y caras…"}
            </strong>
            <small className="muted">
              {busy
                ? "Sincronizando plantilla, competiciones y base de datos."
                : "Esperando a que los assets gráficos estén listos."}
            </small>
          </div>
        </div>
      )}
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
          {(
            [
              {
                id: "club",
                short: "HB",
                label: "Inicio · HUB",
                title: "Inicio · HUB del Mánager",
              },
              {
                id: "inbox",
                short: "BZ",
                label: "Buzón",
                badge: unreadInboxCount > 0 ? unreadInboxCount : null,
                title: "Buzón de Mensajes",
              },
              {
                id: "news",
                short: "NT",
                label: "Noticias",
                badge: unreadImportantNews > 0 ? unreadImportantNews : null,
                title: "Noticias del Club",
              },
              {
                id: "squad",
                short: "PL",
                label: "Plantilla",
                badge: liveState?.squad.length ?? 0,
                title: "Plantilla y Enfermería",
              },
              {
                id: "market",
                short: "FJ",
                label: "Fichajes",
                badge: pendingTransfers.length > 0 ? pendingTransfers.length : null,
                title: "HUB de Fichajes y Mercado",
              },
              {
                id: "leagues",
                short: "CP",
                label: "Competiciones",
                title: "Ligas, Clasificaciones y Estadísticas",
              },
              {
                id: "calendar",
                short: "AG",
                label: "Calendario",
                title: "Calendario y Próximos Partidos",
              },
              {
                id: "club_info",
                short: "CL",
                label: "Club",
                title: "Club, Economía y Directiva",
              },
              {
                id: "career",
                short: "CR",
                label: "Carrera",
                title: "Trayectoria Histórica",
              },
            ] as Array<{
              id: HubTab;
              short: string;
              label: string;
              badge?: number | null;
              title: string;
            }>
          ).map((item) => (
            <button
              key={item.id}
              type="button"
              className={activeTab === item.id ? "nav-item active" : "nav-item"}
              onClick={() => {
                setActiveTab(item.id);
                setDetailPlayer(null);
                setClubProfile(null);
                setSelectedPlayedMatch(null);
                setClubJobInterest(null);
              }}
              title={item.title}
            >
              {sidebarCollapsed ? (
                <span>{item.short}</span>
              ) : (
                <span className="nav-item-inner">
                  <span>{item.label}</span>
                  {item.badge !== undefined && item.badge !== null && (
                    <span className="nav-pill-count">{item.badge}</span>
                  )}
                </span>
              )}
            </button>
          ))}
        </nav>

        {!sidebarCollapsed ? (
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
              <button
                type="button"
                className="btn-secondary full-btn"
                style={{ fontSize: "0.78rem", padding: "5px 8px" }}
                onClick={() => {
                  invoke<string>("launch_fifa_mod_manager", { exePath: null })
                    .then((msg) => setBridgeFeedback(msg))
                    .catch((err) => setBridgeFeedback(String(err)));
                }}
              >
                Lanzar Mod Manager
              </button>

              <div className="bridge-mini-actions" role="toolbar" aria-label="Configuración y partida">
                <button
                  type="button"
                  className={activeTab === "rules" ? "bridge-mini-btn active" : "bridge-mini-btn"}
                  title="Ajustes: Masculino/Femenino, Reglas, Escudos y Assets"
                  onClick={() => {
                    setActiveTab("rules");
                    setDetailPlayer(null);
                    void refreshAssets(true);
                  }}
                >
                  ⚙ Ajustes
                </button>
                <button
                  type="button"
                  className="bridge-mini-btn"
                  title="Cambiar de partida"
                  onClick={() => {
                    resetCareerScopedState();
                    setOverview(null);
                    refreshLauncher();
                  }}
                >
                  ⇄ Partida
                </button>
              </div>

              {bridgeFeedback && <small className="bridge-feedback">{bridgeFeedback}</small>}
            </div>
          </>
        ) : (
          <div className="sidebar-utility-collapsed">
            <button
              type="button"
              className={activeTab === "rules" ? "dock-icon-btn active" : "dock-icon-btn"}
              title="Configuración: Reglas, Escudos y Assets"
              onClick={() => {
                setActiveTab("rules");
                setDetailPlayer(null);
              }}
            >
              ⚙
            </button>
            <button
              type="button"
              className="dock-icon-btn"
              title="Cambiar de partida"
              onClick={() => {
                setOverview(null);
                refreshLauncher();
              }}
            >
              ⇄
            </button>
          </div>
        )}
      </aside>

      <main className="hub-main">
        <div
          style={{
            display: "flex",
            alignItems: "center",
            gap: 6,
            padding: "6px 14px 0",
          }}
        >
          <button
            type="button"
            className="btn-secondary"
            style={{ padding: "3px 9px", fontSize: "0.78rem" }}
            disabled={!navCanGo.back}
            title="Atrás (Alt + ← o botón lateral del ratón)"
            onClick={goNavBack}
          >
            ← Atrás
          </button>
          <button
            type="button"
            className="btn-secondary"
            style={{ padding: "3px 9px", fontSize: "0.78rem" }}
            disabled={!navCanGo.forward}
            title="Adelante (Alt + → o botón lateral del ratón)"
            onClick={goNavForward}
          >
            →
          </button>
        </div>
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
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={() => {
                        const baseAttrs: Record<string, number> = {};
                        for (const grp of ATTRIBUTE_GROUPS) {
                          for (const it of grp.items) {
                            const v = parsedAttributes[it.key];
                            if (typeof v === "number") baseAttrs[it.key] = v;
                          }
                        }
                        const labelToPosId: Record<string, number> = {
                          POR: 0, CAD: 2, LD: 3, DFC: 5, LI: 7, CAI: 8, MCD: 10,
                          MD: 12, MC: 14, MI: 16, MCO: 18, SD: 21, ED: 23, DC: 25, EI: 27,
                        };
                        const nameParts = (detailPlayer.full_name || "").trim().split(/\s+/);
                        const initFirst =
                          detailPlayer.first_name?.trim() ||
                          (nameParts.length > 1 ? nameParts.slice(0, -1).join(" ") : nameParts[0] || "");
                        const initLast =
                          detailPlayer.last_name?.trim() ||
                          (nameParts.length > 1 ? nameParts[nameParts.length - 1] : "");
                        const bdMatch = (detailPlayer.birth_date || "").match(/^(\d{4})-(\d{2}-\d{2})$/);
                        const initBirthYear = bdMatch
                          ? Number(bdMatch[1])
                          : detailPlayer.age
                            ? refYear - detailPlayer.age
                            : refYear - 22;
                        const initMonthDay = bdMatch ? bdMatch[2] : "06-15";
                        const initPosId =
                          liveDetail?.position_id ??
                          labelToPosId[(detailPlayer.position || "").toUpperCase()] ??
                          14;
                        const initSecPos = (detailPlayer.secondary_positions || "")
                          .split(",")
                          .map((s) => labelToPosId[s.trim().toUpperCase()])
                          .filter((id): id is number => typeof id === "number" && id !== initPosId)
                          .slice(0, 3);
                        setEditPlayerModal({
                          player: detailPlayer,
                          isOwnSquad: Boolean(liveDetail),
                          tab: "info",
                          firstName: initFirst,
                          lastName: initLast,
                          commonName: detailPlayer.common_name ?? "",
                          jerseyName: detailPlayer.jersey_name || initLast || detailPlayer.full_name,
                          birthYear: initBirthYear,
                          birthMonthDay: initMonthDay,
                          nationalityId: detailPlayer.nationality_id ?? null,
                          nationalityName: detailPlayer.nationality ?? "",
                          ovr: liveDetail?.ovr ?? detailPlayer.ovr,
                          pot: liveDetail?.pot ?? detailPlayer.pot,
                          positionId: initPosId,
                          secondaryPositions: initSecPos,
                          height: detailPlayer.height || 180,
                          weight: detailPlayer.weight || 75,
                          preferredFoot: detailPlayer.preferred_foot || 1,
                          skillMoves: detailPlayer.skill_moves || 3,
                          weakFoot: detailPlayer.weak_foot || 3,
                          jersey: liveDetail?.jersey ?? detailPlayer.jersey_number ?? 0,
                          wage: liveDetail?.wage ?? detailPlayer.wage_est ?? 25000,
                          contractUntil: liveDetail?.contract_until ?? detailPlayer.contract_until ?? refYear + 3,
                          attrs: baseAttrs,
                          saving: false,
                        });
                      }}
                    >
                      Editar jugador
                    </button>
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
                          disabled={talkBusy}
                          onClick={() => setTalkMenuOpen(true)}
                        >
                          Hablar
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
                          onClick={() => {
                            if (window.confirm(`¿Liberar a ${liveDetail.name ?? detailPlayer.full_name}? Se enviará la orden a EA FC 25.`)) {
                              sendBridgeAction("release_player", {
                                ea_player_id: liveDetail.playerid,
                              });
                            }
                          }}
                        >
                          Liberar jugador
                        </button>
                      </>
                    ) : (
                      <>
                        <button
                          type="button"
                          className={
                            detailPlayer.ea_player_id &&
                            watchlist.some((w) => w.ea_player_id === detailPlayer.ea_player_id)
                              ? ""
                              : "btn-secondary"
                          }
                          disabled={!detailPlayer.ea_player_id}
                          onClick={() => toggleWatchlistPlayer(detailPlayer)}
                        >
                          {detailPlayer.ea_player_id &&
                          watchlist.some((w) => w.ea_player_id === detailPlayer.ea_player_id)
                            ? "★ En lista de interés"
                            : "☆ Añadir a lista de interés"}
                        </button>
                        <button
                          type="button"
                          disabled={isManagingNationalTeam}
                          title={isManagingNationalTeam ? "Las selecciones nacionales no realizan fichajes" : undefined}
                          onClick={() => startTransferNegotiation(detailPlayer)}
                        >
                          Fichar para mi club
                        </button>
                        <button
                          type="button"
                          className="btn-secondary"
                          disabled={isManagingNationalTeam}
                          title={isManagingNationalTeam ? "Las selecciones nacionales no realizan cesiones" : undefined}
                          onClick={() => {
                            if (isManagingNationalTeam) return;
                            if (
                              detailPlayer.ea_player_id &&
                              pendingTransferByPid.has(detailPlayer.ea_player_id)
                            ) {
                              const existing = pendingTransferByPid.get(detailPlayer.ea_player_id)!;
                              setNoticeModal({
                                tone: "warning",
                                title: "Acuerdo ya cerrado",
                                message: `Ya existe un preacuerdo cerrado por ${detailPlayer.full_name}.`,
                                details: [
                                  `Fecha efectiva: ${existing.effective_date} (${existing.from_team_name} → ${existing.to_team_name}).`,
                                  "Puedes revisarlo o cancelarlo desde HUB de Fichajes → Historial.",
                                ],
                              });
                              return;
                            }
                            if (!detailPlayer.ea_team_id || detailPlayer.ea_team_id === 111592 || detailPlayer.ea_team_id === 131368 || detailPlayer.team_name.toLowerCase().includes("agente")) {
                              setNoticeModal({ tone: "warning", title: "Agente libre", message: "Un agente libre no se puede pedir cedido: fíchalo directamente." });
                              return;
                            }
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
                            });
                          }}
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
                        {liveDetail?.jersey ?? detailPlayer.jersey_number ?? "—"}
                      </div>
                    )}
                    <div className="detail-main-info">
                      <div className="detail-title-row">
                        <h2 style={{ margin: 0, fontSize: "1.2rem" }}>
                          {detailPlayer.full_name}
                        </h2>
                        {(liveDetail?.jersey ?? detailPlayer.jersey_number) ? (
                          <span className="badge">
                            #{liveDetail?.jersey ?? detailPlayer.jersey_number}
                          </span>
                        ) : null}
                        {getFlagUrl(assets, detailPlayer.nationality_id) && (
                          <img
                            src={getFlagUrl(assets, detailPlayer.nationality_id)!}
                            alt=""
                            className="flag-icon"
                          />
                        )}
                      </div>
                      <div className="detail-club-row">
                        {getCrestUrl(
                          assets,
                          liveDetail ? liveState?.user_team_id : detailPlayer.ea_team_id
                        ) && (
                          <img
                            src={
                              getCrestUrl(
                                assets,
                                liveDetail ? liveState?.user_team_id : detailPlayer.ea_team_id
                              )!
                            }
                            alt=""
                            className="club-crest-xs"
                          />
                        )}
                        <button
                          type="button"
                          className="entity-link"
                          style={{ fontWeight: 700 }}
                          onClick={() => {
                            const tid = liveDetail
                              ? liveState?.user_team_id
                              : detailPlayer.ea_team_id;
                            const tname = liveDetail
                              ? (liveState?.user_team_name ?? detailPlayer.team_name)
                              : detailPlayer.team_name;
                            if (tid) void openClubProfile(tid, tname);
                          }}
                        >
                          {liveDetail
                            ? (liveState?.user_team_name ?? detailPlayer.team_name)
                            : detailPlayer.team_name}
                        </button>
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
                    <div
                      className="detail-chip span-2"
                      title={
                        detailPlayer.market_value_source === "real_save"
                          ? "Valor real cacheado por EA en el save (mlvp). Puede ir ligeramente atrasado respecto a cambios recientes de contrato o mercado en vivo."
                          : detailPlayer.market_value_source === "clause_ref"
                            ? "Estimación calibrada con la cláusula real de EA (mclp, mediana 1,84x) y años restantes de contrato."
                            : "Estimación calculada por Touchline según OVR, potencial, edad y años de contrato."
                      }
                    >
                      <span>
                        Valor{" "}
                        <small style={{ opacity: 0.72, fontWeight: 500 }}>
                          {detailPlayer.market_value_source === "real_save"
                            ? "· Save EA"
                            : detailPlayer.market_value_source === "clause_ref"
                              ? "· Ref. cláusula"
                              : "· Est."}
                        </small>
                      </span>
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
                    <div className="detail-chip span-2">
                      <span>Cláusula</span>
                      <strong>
                        {(() => {
                          const rc =
                            liveDetail?.release_clause && liveDetail.release_clause > 0
                              ? liveDetail.release_clause
                              : detailPlayer.release_clause && detailPlayer.release_clause > 0
                                ? detailPlayer.release_clause
                                : 0;
                          return rc > 0 ? formatMoney(rc) : "Sin cláusula";
                        })()}
                      </strong>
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

                  const effMorale = effectiveMorale(liveDetail, talkDeltas);
                  const overallStatus =
                    effMorale.score !== null
                      ? moraleBadge(effMorale.score)
                      : normalizeMoraleValue(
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

                  const scopedLive = getClubScopedStats(liveDetail);
                  // Datos persistidos en la BD (se reconstruyen desde los partidos guardados):
                  // nunca mostramos menos que lo ya almacenado aunque el bridge vaya por detrás.
                  const dbCurRows = detailCompStats.filter(
                    (r) =>
                      r.season_label === getCurrentSeasonLabel() &&
                      r.ea_team_id === (liveState?.user_team_id ?? r.ea_team_id) &&
                      r.apps > 0
                  );
                  const dbSum = (f: (r: PlayerCompetitionStatRow) => number) =>
                    dbCurRows.reduce((s, r) => s + f(r), 0);
                  const scoped = {
                    ...scopedLive,
                    apps: Math.max(scopedLive.apps, dbSum((r) => r.apps)),
                    minutes: Math.max(scopedLive.minutes ?? 0, dbSum((r) => r.minutes_played)),
                    goals: Math.max(scopedLive.goals, dbSum((r) => r.goals)),
                    assists: Math.max(scopedLive.assists, dbSum((r) => r.assists)),
                    yellowCards: Math.max(scopedLive.yellowCards, dbSum((r) => r.yellow_cards)),
                    redCards: Math.max(scopedLive.redCards, dbSum((r) => r.red_cards)),
                  };
                  const canonComp = (n?: string | null, id?: number | null) => {
                    const low = (n ?? "").trim().toLowerCase();
                    if (id === 1225 || low === "supercopa" || low === "supercopa de espana") return "Supercopa de España";
                    if (low === "uecl") return "UEFA Conference League";
                    if (low === "copa de espana") return "Copa del Rey";
                    return n ?? "";
                  };
                  const rawComps = (liveDetail.comp_stats ?? []).map((c) => ({
                    ...c,
                    comp_name: canonComp(c.comp_name, c.comp_id),
                  }));
                  const hasNonZeroComp = rawComps.some((c) => c.apps > 0);
                  const nonZeroComps = rawComps.filter((c) => !hasNonZeroComp || c.apps > 0);

                  // Combinar registro persistido + minutos en vivo de career_playermatchratinghistory
                  const matchLogMap = new Map<number, PlayerMatchMinuteRecord>();
                  for (const rec of detailMatchMinutes) {
                    matchLogMap.set(rec.match_date_int, rec);
                  }
                  for (const mm of liveDetail.match_minutes ?? []) {
                    if (mm.date_int > 0 && mm.mins > 0) {
                      const prev = matchLogMap.get(mm.date_int);
                      if (!prev || mm.mins > prev.minsplayed) {
                        const y = Math.floor(mm.date_int / 10000);
                        const m = Math.floor((mm.date_int % 10000) / 100);
                        const d = mm.date_int % 100;
                        const linkedPm = playedMatches.find(
                          (pm) => pm.match_date_int === mm.date_int
                        );
                        matchLogMap.set(mm.date_int, {
                          match_date_int: mm.date_int,
                          match_date: `${d}/${m}/${y}`,
                          minsplayed: mm.mins,
                          rating: mm.rating ?? prev?.rating ?? null,
                          position_id: mm.position ?? prev?.position_id ?? null,
                          comp_id: linkedPm?.comp_id ?? prev?.comp_id ?? null,
                          comp_name: linkedPm?.comp_name ?? prev?.comp_name ?? null,
                          score_label:
                            linkedPm &&
                            linkedPm.user_goals !== null &&
                            linkedPm.opp_goals !== null
                              ? `${linkedPm.user_goals} - ${linkedPm.opp_goals}`
                              : prev?.score_label ?? null,
                        });
                      }
                    }
                  }
                  const realMatchLogs = Array.from(matchLogMap.values()).sort(
                    (a, b) => b.match_date_int - a.match_date_int
                  );
                  const recordedCompMinutes = new Map<number, number>();
                  for (const lg of realMatchLogs) {
                    if (lg.comp_id && lg.comp_id > 0) {
                      recordedCompMinutes.set(
                        lg.comp_id,
                        (recordedCompMinutes.get(lg.comp_id) ?? 0) + lg.minsplayed
                      );
                    }
                  }

                  const compRowsLive = (() => {
                    if (scoped.apps <= 0) return [];
                    if (nonZeroComps.length === 0) {
                      return [
                        {
                          comp_name: "Competición 1",
                          apps: scoped.apps,
                          minutes_played: scoped.minutes as number | null,
                          goals: scoped.goals,
                          assists: scoped.assists,
                          avg_rating: scoped.avgRating,
                          yellow_cards: scoped.yellowCards,
                          red_cards: scoped.redCards,
                          xg: scoped.xg,
                        },
                      ];
                    }
                    if (nonZeroComps.length === 1) {
                      const c = nonZeroComps[0];
                      return [
                        {
                          comp_name:
                            c.comp_name && c.comp_name !== "Temporada"
                              ? c.comp_name
                              : "Competición 1",
                          apps: scoped.prior ? scoped.apps : c.apps,
                          minutes_played: scoped.minutes as number | null,
                          goals: scoped.prior ? scoped.goals : c.goals,
                          assists: scoped.prior ? scoped.assists : c.assists,
                          avg_rating: scoped.prior ? scoped.avgRating : (c.avg_rating ?? null),
                          yellow_cards: scoped.prior ? scoped.yellowCards : c.yellow_cards,
                          red_cards: scoped.prior ? scoped.redCards : c.red_cards,
                          xg: scoped.prior
                            ? scoped.xg
                            : typeof c.xg === "number"
                              ? c.xg
                              : estimateXg(c.goals, c.assists, c.apps, liveDetail?.position_id),
                        },
                      ];
                    }
                    // Con 2+ competiciones, restamos por competición lo que el jugador ya disputó en otros clubes
                    // esta temporada (EA acumula `comp_stats` sin separar club cuando cambia de equipo en la misma liga).
                    const curS = getCurrentSeasonLabel();
                    const uTid = liveState?.user_team_id ?? 0;
                    return nonZeroComps
                      .map((c, idx) => {
                        const priorRows = detailCompStats.filter(
                          (r) =>
                            r.season_label === curS &&
                            uTid > 0 &&
                            r.ea_team_id !== uTid &&
                            ((c.comp_id && c.comp_id > 0 && r.ea_league_id === c.comp_id) ||
                              (c.comp_name && r.league_name === c.comp_name))
                        );
                        const pApps = priorRows.reduce((s, r) => s + r.apps, 0);
                        const pGoals = priorRows.reduce((s, r) => s + r.goals, 0);
                        const pAssists = priorRows.reduce((s, r) => s + r.assists, 0);
                        const pYc = priorRows.reduce((s, r) => s + r.yellow_cards, 0);
                        const pRc = priorRows.reduce((s, r) => s + r.red_cards, 0);
                        const pMins = priorRows.reduce((s, r) => s + r.minutes_played, 0);

                        const clubApps = Math.max(0, c.apps - pApps);
                        const clubGoals = Math.max(0, c.goals - pGoals);
                        const clubAssists = Math.max(0, c.assists - pAssists);
                        const clubYc = Math.max(0, c.yellow_cards - pYc);
                        const clubRc = Math.max(0, c.red_cards - pRc);

                        const recorded =
                          c.comp_id && c.comp_id > 0
                            ? (recordedCompMinutes.get(c.comp_id) ?? 0)
                            : 0;
                        const rawExactMins =
                          c.minutes_played && c.minutes_played > 0
                            ? Math.max(0, c.minutes_played - pMins)
                            : recorded > 0
                              ? recorded
                              : null;
                        const exactMins = clubApps > 0 ? rawExactMins : 0;
                        return {
                          comp_name:
                            c.comp_name && c.comp_name !== "Temporada"
                              ? c.comp_name
                              : `Competición ${idx + 1}`,
                          apps: clubApps,
                          minutes_played: exactMins,
                          goals: clubGoals,
                          assists: clubAssists,
                          avg_rating:
                            pApps > 0 && clubApps === 0 ? null : (c.avg_rating ?? null),
                          yellow_cards: clubYc,
                          red_cards: clubRc,
                          xg:
                            pApps === 0 && typeof c.xg === "number"
                              ? c.xg
                              : estimateXg(clubGoals, clubAssists, clubApps, liveDetail?.position_id),
                        };
                      })
                      .filter((row) => row.apps > 0);
                  })();

                  // Fusionar con lo persistido por competición (BD) para no perder partidos recientes
                  const compRows = (() => {
                    const out = compRowsLive.map((c) => ({ ...c }));
                    for (const d of dbCurRows) {
                      const row = out.find((c) => canonComp(c.comp_name) === canonComp(d.league_name));
                      if (row) {
                        row.apps = Math.max(row.apps, d.apps);
                        row.goals = Math.max(row.goals, d.goals);
                        row.assists = Math.max(row.assists, d.assists);
                        row.yellow_cards = Math.max(row.yellow_cards, d.yellow_cards);
                        row.red_cards = Math.max(row.red_cards, d.red_cards);
                        if (d.minutes_played > (row.minutes_played ?? 0)) row.minutes_played = d.minutes_played;
                        if (d.avg_rating > 0 && d.apps >= row.apps) row.avg_rating = d.avg_rating;
                        row.xg = Math.max(row.xg, d.xg);
                      } else {
                        out.push({
                          comp_name: d.league_name,
                          apps: d.apps,
                          minutes_played: d.minutes_played,
                          goals: d.goals,
                          assists: d.assists,
                          avg_rating: d.avg_rating > 0 ? d.avg_rating : null,
                          yellow_cards: d.yellow_cards,
                          red_cards: d.red_cards,
                          xg: d.xg,
                        });
                      }
                    }
                    return out;
                  })();

                  return (
                    <div className="profile-mid-grid">
                      <div className="card">
                        <h3 className="profile-section-title">
                          Rendimiento y Competiciones
                        </h3>
                        <div className="live-stats-strip">
                          <div className="live-stat-card">
                            <span>PJ</span>
                            <strong>{scoped.apps}</strong>
                          </div>
                          <div className="live-stat-card">
                            <span>MIN</span>
                            <strong>{scoped.minutes}&apos;</strong>
                          </div>
                          <div className="live-stat-card">
                            <span>Goles</span>
                            <strong>{scoped.goals}</strong>
                          </div>
                          <div className="live-stat-card">
                            <span>Asist.</span>
                            <strong>{scoped.assists}</strong>
                          </div>
                          <div className="live-stat-card">
                            <span>xG</span>
                            <strong>{typeof liveDetail?.xg === "number" ? scoped.xg.toFixed(2) : `≈${scoped.xg.toFixed(2)}`}</strong>
                          </div>
                          <div className="live-stat-card">
                            <span>Nota</span>
                            <strong>{formatMatchRating(scoped.avgRating)}</strong>
                          </div>
                          <div className="live-stat-card">
                            <span>TA/TR</span>
                            <strong>
                              {scoped.yellowCards}/{scoped.redCards}
                            </strong>
                          </div>
                        </div>

                        {scoped.prior && (
                          <p
                            className="muted"
                            style={{ margin: "0 0 10px 0", fontSize: "0.78rem" }}
                          >
                            Estadísticas en tu club · Antes de llegar jugó{" "}
                            <strong>{scoped.prior.apps} PJ</strong> ({scoped.prior.goals} G,{" "}
                            {scoped.prior.assists} A) en{" "}
                            <strong>{scoped.prior.team_names}</strong> esta temporada.
                          </p>
                        )}

                        {(() => {
                          const curSeason = getCurrentSeasonLabel();
                          const isNtId = (tid: number) =>
                            (tid >= 1300 && tid <= 1499) ||
                            (tid >= 113000 && tid <= 113999) ||
                            [110081, 111111, 111462, 111473, 111527, 115682, 116428, 131124].includes(tid);
                          const ntCurRows = detailSeasonHistory.filter(
                            (r) => r.season_label === curSeason && isNtId(r.ea_team_id) && r.apps > 0
                          );
                          return (
                            <>
                              {compRows.length === 0 ? (
                                <p className="muted" style={{ margin: 0, fontSize: "0.85rem" }}>
                                  {scoped.prior
                                    ? "Todavía no ha debutado con tu club en partidos oficiales."
                                    : "Todavía no ha disputado partidos oficiales esta temporada."}
                                </p>
                              ) : (
                                <div className="table-wrap">
                                  <table className="compact-table">
                                    <thead>
                                      <tr>
                                        <th>Competición (Clubes)</th>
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
                                          <td><strong>{c.comp_name}</strong></td>
                                          <td className="num">{c.apps}</td>
                                          <td
                                            className="num muted"
                                            title={
                                              c.minutes_played === null
                                                ? "EA FC 25 no separa los minutos por competición en memoria; revisa el registro real partido a partido abajo."
                                                : undefined
                                            }
                                          >
                                            {c.minutes_played !== null ? `${c.minutes_played}'` : "—"}
                                          </td>
                                          <td className="num">{c.goals}</td>
                                          <td className="num">{c.assists}</td>
                                          <td className="num">{c.xg.toFixed(2)}</td>
                                          <td className="num">{formatMatchRating(c.avg_rating)}</td>
                                          <td className="num muted">{c.yellow_cards}/{c.red_cards}</td>
                                        </tr>
                                      ))}
                                    </tbody>
                                  </table>
                                </div>
                              )}
                              {ntCurRows.length > 0 && (
                                <div style={{ marginTop: 12, paddingTop: 10, borderTop: "1px solid var(--border)" }}>
                                  <small className="muted" style={{ display: "block", fontWeight: 700, marginBottom: 6 }}>
                                    Selección Nacional ({curSeason})
                                  </small>
                                  <div className="table-wrap">
                                    <table className="compact-table">
                                      <thead>
                                        <tr>
                                          <th>Selección</th>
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
                                        {ntCurRows.map((nt) => {
                                          const crest = getCrestUrl(assets, nt.ea_team_id);
                                          return (
                                            <tr key={`nt-cur-${nt.ea_team_id}`}>
                                              <td>
                                                <span className="team-cell">
                                                  {crest && <img src={crest} alt="" className="club-crest-xs" />}
                                                  <strong>{nt.team_name}</strong>
                                                </span>
                                              </td>
                                              <td className="num">{nt.apps}</td>
                                              <td className="num muted">{nt.minutes_played > 0 ? `${nt.minutes_played}'` : "—"}</td>
                                              <td className="num">{nt.goals}</td>
                                              <td className="num">{nt.assists}</td>
                                              <td className="num">{nt.xg.toFixed(2)}</td>
                                              <td className="num">{nt.avg_rating > 0 ? formatMatchRating(nt.avg_rating) : "—"}</td>
                                              <td className="num muted">{nt.yellow_cards}/{nt.red_cards}</td>
                                            </tr>
                                          );
                                        })}
                                      </tbody>
                                    </table>
                                  </div>
                                </div>
                              )}
                            </>
                          );
                        })()}

                        {realMatchLogs.length > 0 && (
                          <div style={{ marginTop: 14, borderTop: "1px solid var(--border)", paddingTop: 10 }}>
                            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 6 }}>
                              <strong style={{ fontSize: "0.82rem" }}>
                                Registro real por partido ({realMatchLogs.length})
                              </strong>
                              <small className="muted">
                                Total acumulado exacto:{" "}
                                <strong>
                                  {realMatchLogs.reduce((acc, r) => acc + r.minsplayed, 0)}&apos;
                                </strong>
                              </small>
                            </div>
                            <div className="table-wrap" style={{ maxHeight: 190, overflowY: "auto" }}>
                              <table className="compact-table">
                                <thead>
                                  <tr>
                                    <th>Fecha</th>
                                    <th>Competición</th>
                                    <th>Marcador</th>
                                    <th>Pos</th>
                                    <th>Min</th>
                                    <th>Nota</th>
                                  </tr>
                                </thead>
                                <tbody>
                                  {realMatchLogs.map((rec) => {
                                    const linked = playedMatches.find(
                                      (pm) => pm.match_date_int === rec.match_date_int
                                    );
                                    const calList = selectFixtures(cachedFixtures, liveState?.fixtures);
                                    const calFx = calList.find(
                                      (fx) =>
                                        fx.year * 10000 + fx.month * 100 + fx.day ===
                                        rec.match_date_int
                                    );
                                    const realCompName =
                                      calFx?.comp_name ??
                                      (rec.comp_name && rec.comp_name !== "Partido disputado"
                                        ? rec.comp_name
                                        : null) ??
                                      linked?.comp_name ??
                                      "Partido registrado";
                                    const hasCalScore =
                                      calFx &&
                                      calFx.played &&
                                      calFx.home_goals != null &&
                                      calFx.away_goals != null;
                                    const rivalName = calFx
                                      ? calFx.is_home
                                        ? calFx.away_name
                                        : calFx.home_name
                                      : null;
                                    const scoreText = hasCalScore
                                      ? `${calFx!.home_goals}-${calFx!.away_goals}${rivalName ? ` (${calFx!.is_home ? "C" : "F"} · ${rivalName})` : ""}`
                                      : (rec.score_label ?? "—");
                                    const openLogMatch = () => {
                                      if (linked) {
                                        setSelectedPlayedMatch(
                                          calFx
                                            ? {
                                                ...linked,
                                                comp_name: realCompName,
                                                home_team_name: calFx.home_name,
                                                away_team_name: calFx.away_name,
                                                is_home: calFx.is_home,
                                                user_goals: hasCalScore
                                                  ? (calFx!.is_home
                                                      ? calFx!.home_goals
                                                      : calFx!.away_goals) ?? linked.user_goals
                                                  : linked.user_goals,
                                                opp_goals: hasCalScore
                                                  ? (calFx!.is_home
                                                      ? calFx!.away_goals
                                                      : calFx!.home_goals) ?? linked.opp_goals
                                                  : linked.opp_goals,
                                              }
                                            : linked
                                        );
                                      } else if (calFx && hasCalScore) {
                                        setSelectedPlayedMatch({
                                          id: -rec.match_date_int,
                                          season_label: getCurrentSeasonLabel(),
                                          match_date_int: rec.match_date_int,
                                          match_date: rec.match_date,
                                          comp_id: 0,
                                          comp_name: realCompName,
                                          user_team_name: liveState?.user_team_name ?? "Mi Club",
                                          home_team_name: calFx.home_name,
                                          away_team_name: calFx.away_name,
                                          user_goals: (calFx.is_home ? calFx.home_goals : calFx.away_goals) ?? null,
                                          opp_goals: (calFx.is_home ? calFx.away_goals : calFx.home_goals) ?? null,
                                          is_home: calFx.is_home,
                                          source: "fixture_mem",
                                          players: [],
                                        });
                                      }
                                    };
                                    const canOpen = Boolean(linked || (calFx && hasCalScore));
                                    return (
                                      <tr
                                        key={rec.match_date_int}
                                        className={canOpen ? "clickable-row" : undefined}
                                        onClick={canOpen ? openLogMatch : undefined}
                                        title={canOpen ? "Clic para ver el detalle completo del partido" : undefined}
                                      >
                                        <td className="num">{rec.match_date}</td>
                                        <td>{realCompName}</td>
                                        <td className="num">{scoreText}</td>
                                        <td>
                                          {rec.position_id !== null && rec.position_id !== undefined
                                            ? posIdToLabel(rec.position_id)
                                            : "—"}
                                        </td>
                                        <td className="num">
                                          <strong>{rec.minsplayed}&apos;</strong>
                                        </td>
                                        <td className="num">{formatMatchRating(rec.rating)}</td>
                                      </tr>
                                    );
                                  })}
                                </tbody>
                              </table>
                            </div>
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
                                {effMorale.score !== null ? ` ≈${Math.round(effMorale.score)}` : ""}
                              </span>
                              {Math.abs(effMorale.talkBonus) >= 0.5 && (
                                <small className="muted">
                                  Incluye {effMorale.talkBonus >= 0 ? "+" : ""}
                                  {effMorale.talkBonus.toFixed(1)} de charlas (estimado Touchline)
                                </small>
                              )}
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

                <div
                  style={{
                    display: "grid",
                    gridTemplateColumns: "minmax(0, 1.75fr) minmax(300px, 1fr)",
                    gap: 16,
                    alignItems: "start",
                  }}
                >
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
                  <h3 className="profile-section-title">Perfil Médico e Historial de Lesiones</h3>
                  {(() => {
                    const pid = detailPlayer.ea_player_id ?? 0;
                    const medProf = medicalProfilesMap.get(pid);
                    const pInjuries = playerInjuries.filter((i) => i.ea_player_id === pid);
                    const activeInj = pInjuries.find(
                      (i) => i.status === "active" && getRemainingInjuryDays(i) > 0
                    );
                    const sevText = (sev: string) =>
                      sev === "knock"
                        ? "Tocado"
                        : sev === "mild"
                          ? "Leve"
                          : sev === "moderate"
                            ? "Moderada"
                            : "Grave";
                    return (
                      <div className="form-stack" style={{ gap: 10 }}>
                        <div className="inbox-terms-box" style={{ justifyContent: "space-between", flexWrap: "wrap" }}>
                          <div>
                            <small className="muted" style={{ display: "block" }}>
                              Perfil médico
                            </small>
                            <strong>{medProf?.label ?? "Estándar"}</strong>
                            <div className="muted" style={{ fontSize: "0.78rem" }}>
                              {medProf?.note ?? "Sin incidencias registradas."}
                            </div>
                          </div>
                          {activeInj ? (
                            <span
                              className="inbox-cat-pill cat-broken_promise"
                              style={
                                activeInj.severity === "knock"
                                  ? {
                                      background: "rgba(245, 158, 11, 0.16)",
                                      borderColor: "rgba(245, 158, 11, 0.45)",
                                      color: "#fbbf24",
                                    }
                                  : undefined
                              }
                            >
                              {activeInj.severity === "knock"
                                ? `TOCADO (~${activeInj.fitness_impact}% forma) · hasta ${activeInj.expected_return_date}`
                                : `LESIONADO · Alta: ${activeInj.expected_return_date} (${getRemainingInjuryDays(activeInj)}d)`}
                            </span>
                          ) : (
                            <span className="inbox-cat-pill cat-promise_kept">Disponible</span>
                          )}
                        </div>
                        {pInjuries.length === 0 ? (
                          <p className="muted" style={{ margin: 0, fontSize: "0.84rem" }}>
                            Sin lesiones registradas en esta carrera.
                          </p>
                        ) : (
                          <div className="table-wrap">
                            <table className="compact-table">
                              <thead>
                                <tr>
                                  <th>Fecha</th>
                                  <th>Lesión</th>
                                  <th>Nivel</th>
                                  <th>Causa</th>
                                  <th>Duración</th>
                                  <th>Alta</th>
                                </tr>
                              </thead>
                              <tbody>
                                {pInjuries.map((inj) => (
                                  <tr key={inj.id}>
                                    <td className="muted">{inj.start_date}</td>
                                    <td><strong>{inj.injury_name}</strong></td>
                                    <td>{sevText(inj.severity)}</td>
                                    <td className="muted">{inj.cause}</td>
                                    <td>{inj.duration_days}d</td>
                                    <td className="muted">
                                      {inj.status === "active"
                                        ? `${inj.expected_return_date} (en curso)`
                                        : inj.resolved_date || inj.expected_return_date}
                                    </td>
                                  </tr>
                                ))}
                              </tbody>
                            </table>
                          </div>
                        )}
                      </div>
                    );
                  })()}
                </div>
                </div>

                <div className="card">
                  {(() => {
                    const curSeason = getCurrentSeasonLabel();
                    const curTeamId = liveDetail
                      ? (liveState?.user_team_id ?? 0)
                      : (detailPlayer.ea_team_id ?? 0);
                    const curTeamName = liveDetail
                      ? (liveState?.user_team_name ?? detailPlayer.team_name)
                      : detailPlayer.team_name;
                    const liveCompEntries = (() => {
                      const items: PlayerCompetitionStatRow[] = [];
                      if (!detailPlayer.ea_player_id) return items;
                      const pid = detailPlayer.ea_player_id;
                      const baseList = selectStandings(cachedStandings, liveState?.standings);
                      for (const lg of baseList) {
                        if (lg.is_women !== (genderMode === 1)) continue;
                        const ld = lg.leaders;
                        if (!ld) continue;
                        const sc = ld.scorers.find((x) => x.player_id === pid);
                        const as = ld.assisters.find((x) => x.player_id === pid);
                        const cs = ld.clean_sheets.find((x) => x.player_id === pid);
                        const yl = ld.yellows.find((x) => x.player_id === pid);
                        const rd = ld.reds.find((x) => x.player_id === pid);
                        const rt = ld.ratings.find((x) => x.player_id === pid);
                        const anyItem = rt ?? sc ?? as ?? cs ?? yl ?? rd;
                        if (anyItem) {
                          const priorOtherClubs = !lg.is_simulated
                            ? detailCompStats.filter(
                                (r) =>
                                  r.season_label === curSeason &&
                                  r.ea_league_id === lg.league_id &&
                                  r.ea_team_id !== anyItem.team_id
                              )
                            : [];
                          const pApps = priorOtherClubs.reduce((s, r) => s + r.apps, 0);
                          const pGoals = priorOtherClubs.reduce((s, r) => s + r.goals, 0);
                          const pAssists = priorOtherClubs.reduce((s, r) => s + r.assists, 0);
                          const pYl = priorOtherClubs.reduce((s, r) => s + r.yellow_cards, 0);
                          const pRd = priorOtherClubs.reduce((s, r) => s + r.red_cards, 0);
                          const pCs = priorOtherClubs.reduce((s, r) => s + r.clean_sheets, 0);

                          const remApps = Math.max(0, anyItem.apps - pApps);
                          if (remApps > 0) {
                            const goals = Math.max(0, Math.round(sc?.value ?? 0) - pGoals);
                            const assists = Math.max(0, Math.round(as?.value ?? 0) - pAssists);
                            const rawRt = rt?.value ?? 0;
                            const normRt = rawRt > 10.5 ? rawRt / 10 : rawRt;
                            items.push({
                              id: -lg.league_id,
                              season_label: curSeason,
                              ea_player_id: pid,
                              player_name: detailPlayer.full_name,
                              ea_team_id: anyItem.team_id,
                              team_name: anyItem.team_name,
                              ea_league_id: lg.league_id,
                              league_name: lg.league_name,
                              apps: remApps,
                              minutes_played: remApps * 84,
                              goals,
                              assists,
                              xg: Number((goals * 0.88 + assists * 0.14).toFixed(2)),
                              avg_rating: normRt,
                              yellow_cards: Math.max(0, Math.round(yl?.value ?? 0) - pYl),
                              red_cards: Math.max(0, Math.round(rd?.value ?? 0) - pRd),
                              clean_sheets: Math.max(0, Math.round(cs?.value ?? 0) - pCs),
                            });
                          }
                        }
                      }
                      return items;
                    })();
                    // Clave obligatoria (temporada + CLUB + competición) para no pisar el club anterior
                    const mergedCompStats = (() => {
                      const byKey = new Map<string, PlayerCompetitionStatRow>();
                      for (const r of detailCompStats) {
                        if (r.apps <= 0) continue;
                        const norm = r.avg_rating > 10.5 ? { ...r, avg_rating: r.avg_rating / 10 } : r;
                        byKey.set(`${r.season_label}:${r.ea_team_id}:${r.ea_league_id}`, norm);
                      }
                      for (const r of liveCompEntries) {
                        if (r.apps <= 0) continue;
                        const k = `${r.season_label}:${r.ea_team_id}:${r.ea_league_id}`;
                        if (!byKey.has(k)) byKey.set(k, r);
                      }
                      return Array.from(byKey.values()).sort(
                        (a, b) =>
                          b.season_label.localeCompare(a.season_label) ||
                          b.apps - a.apps ||
                          b.goals - a.goals
                      );
                    })();
                    const cachedStMatch = (() => {
                      if (liveCompEntries.length === 0) return null;
                      const totApps = liveCompEntries.reduce((s, r) => s + r.apps, 0);
                      const totGoals = liveCompEntries.reduce((s, r) => s + r.goals, 0);
                      const totAssists = liveCompEntries.reduce((s, r) => s + r.assists, 0);
                      const totCs = liveCompEntries.reduce((s, r) => s + r.clean_sheets, 0);
                      const totYl = liveCompEntries.reduce((s, r) => s + r.yellow_cards, 0);
                      const totRd = liveCompEntries.reduce((s, r) => s + r.red_cards, 0);
                      const rated = liveCompEntries.filter((r) => r.apps > 0 && r.avg_rating > 0);
                      const rApps = rated.reduce((s, r) => s + r.apps, 0);
                      const avgRating =
                        rApps > 0
                          ? rated.reduce((s, r) => s + r.avg_rating * r.apps, 0) / rApps
                          : 0;
                      const first = liveCompEntries[0];
                      return {
                        apps: totApps,
                        goals: totGoals,
                        assists: totAssists,
                        clean_sheets: totCs,
                        yellow_cards: totYl,
                        red_cards: totRd,
                        avg_rating: avgRating,
                        team_id: first.ea_team_id,
                        team_name: first.team_name,
                      };
                    })();
                    const existingCurrentRow = detailSeasonHistory.find(
                      (r) => r.season_label === curSeason && (curTeamId === 0 || r.ea_team_id === curTeamId)
                    );
                    // Evitar duplicar una fila ya archivada del club anterior (ej. tras un traspaso):
                    // `cachedStMatch` solo se usa si NO existe ya una fila real (>0 PJ) para ese mismo (season, team_id).
                    const cachedTeamId = cachedStMatch ? cachedStMatch.team_id || curTeamId : 0;
                    const existingCachedTeamRow =
                      cachedStMatch != null
                        ? detailSeasonHistory.find(
                            (r) =>
                              r.season_label === curSeason &&
                              r.ea_team_id === cachedTeamId &&
                              r.apps > 0
                          )
                        : undefined;
                    const historyRows: PlayerSeasonHistoryRow[] =
                      existingCurrentRow && existingCurrentRow.apps > 0
                        ? detailSeasonHistory
                        : cachedStMatch && !existingCachedTeamRow
                          ? [
                              {
                                id: -1,
                                season_label: curSeason,
                                ea_player_id: detailPlayer.ea_player_id ?? 0,
                                player_name: detailPlayer.full_name,
                                ea_team_id: cachedTeamId,
                                team_name: cachedStMatch.team_name || curTeamName,
                                ovr: liveDetail?.ovr ?? detailPlayer.ovr,
                                apps: cachedStMatch.apps,
                                minutes_played: cachedStMatch.apps * 86,
                                goals: cachedStMatch.goals,
                                assists: cachedStMatch.assists,
                                xg: Number((cachedStMatch.goals * 0.88 + cachedStMatch.assists * 0.14).toFixed(2)),
                                avg_rating: cachedStMatch.avg_rating,
                                yellow_cards: cachedStMatch.yellow_cards,
                                red_cards: cachedStMatch.red_cards,
                                clean_sheets: cachedStMatch.clean_sheets,
                              },
                              ...detailSeasonHistory.filter((r) => r.id !== existingCurrentRow?.id),
                            ]
                          : !existingCurrentRow && curTeamId > 0
                            ? [
                                {
                                  id: -1,
                                  season_label: curSeason,
                                  ea_player_id: detailPlayer.ea_player_id ?? 0,
                                  player_name: detailPlayer.full_name,
                                  ea_team_id: curTeamId,
                                  team_name: curTeamName,
                                  ovr: liveDetail?.ovr ?? detailPlayer.ovr,
                                  apps: 0,
                                  minutes_played: 0,
                                  goals: 0,
                                  assists: 0,
                                  xg: 0,
                                  avg_rating: 0,
                                  yellow_cards: 0,
                                  red_cards: 0,
                                  clean_sheets: 0,
                                },
                                ...detailSeasonHistory,
                              ]
                            : detailSeasonHistory;

                    if (historyRows.length === 0) {
                      return (
                        <>
                          <h3 className="profile-section-title">Histórico por Temporada</h3>
                          <p className="muted" style={{ margin: 0, fontSize: "0.85rem" }}>
                            Aún no hay temporadas archivadas para este jugador. Se registran automáticamente al sincronizar tu Modo Carrera.
                          </p>
                        </>
                      );
                    }

                    const isNtRow = (r: PlayerSeasonHistoryRow): boolean => {
                      const tid = r.ea_team_id ?? 0;
                      if ((tid >= 1300 && tid <= 1499) || (tid >= 113000 && tid <= 113999)) {
                        return true;
                      }
                      return [110081, 111111, 111462, 111473, 111527, 115682, 116428, 131124].includes(
                        tid
                      );
                    };

                    const clubRows = historyRows.filter((r) => !isNtRow(r));
                    const ntRows = historyRows.filter((r) => isNtRow(r));

                    const isGk =
                      detailPlayer.position === "POR" ||
                      detailPlayer.position === "GK" ||
                      liveDetail?.position_id === 0;

                    const normRating = (val: number): number => {
                      let v = val;
                      while (v > 10.5) v = v / 10;
                      return v;
                    };

                    const renderHistoryTable = (
                      title: string,
                      colLabel: string,
                      totalLabel: string,
                      rows: PlayerSeasonHistoryRow[]
                    ) => {
                      const totApps = rows.reduce((s, r) => s + (r.apps || 0), 0);
                      const totMins = rows.reduce((s, r) => s + (r.minutes_played || 0), 0);
                      const totGoals = rows.reduce((s, r) => s + (r.goals || 0), 0);
                      const totAssists = rows.reduce((s, r) => s + (r.assists || 0), 0);
                      const totXg = rows.reduce((s, r) => s + (r.xg || 0), 0);
                      const totYc = rows.reduce((s, r) => s + (r.yellow_cards || 0), 0);
                      const totRc = rows.reduce((s, r) => s + (r.red_cards || 0), 0);
                      const totCs = rows.reduce((s, r) => s + (r.clean_sheets || 0), 0);
                      const ratedRows = rows.filter((r) => r.apps > 0 && r.avg_rating > 0);
                      const ratedApps = ratedRows.reduce((s, r) => s + r.apps, 0);
                      const weightedRating =
                        ratedApps > 0
                          ? ratedRows.reduce(
                              (s, r) => s + normRating(r.avg_rating) * r.apps,
                              0
                            ) / ratedApps
                          : 0;

                      return (
                        <div>
                          <h3 className="profile-section-title">{title}</h3>
                          <div className="table-wrap">
                            <table className="compact-table">
                              <thead>
                                <tr>
                                  <th>Temp.</th>
                                  <th>{colLabel}</th>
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
                                {rows.map((row) => {
                                  const crest = getCrestUrl(assets, row.ea_team_id);
                                  const rNorm = row.avg_rating > 0 ? normRating(row.avg_rating) : 0;
                                  return (
                                    <tr key={row.id}>
                                      <td><strong>{row.season_label}</strong></td>
                                      <td>
                                        <button
                                          type="button"
                                          className="team-cell entity-link"
                                          onClick={() => {
                                            if (row.ea_team_id > 0) {
                                              setDetailPlayer(null);
                                              void openClubProfile(
                                                row.ea_team_id,
                                                row.team_name || colLabel
                                              );
                                            }
                                          }}
                                        >
                                          {crest && (
                                            <img src={crest} alt="" className="club-crest-xs" />
                                          )}
                                          <span>{row.team_name || colLabel}</span>
                                        </button>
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
                                        {row.apps > 0 && rNorm > 0 ? formatMatchRating(rNorm) : "—"}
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
                              {totApps > 0 && (
                                <tfoot>
                                  <tr style={{ borderTop: "1px solid var(--border)", fontWeight: 700 }}>
                                    <td colSpan={3}>{totalLabel}</td>
                                    <td className="num">{totApps}</td>
                                    <td className="num muted">{totMins}'</td>
                                    <td className="num">{totGoals}</td>
                                    <td className="num">{totAssists}</td>
                                    <td className="num">{totXg.toFixed(2)}</td>
                                    <td className="num">
                                      {weightedRating > 0 ? formatMatchRating(weightedRating) : "—"}
                                    </td>
                                    <td className="num muted">{totYc}/{totRc}</td>
                                    {isGk && <td className="num muted">{totCs}</td>}
                                  </tr>
                                </tfoot>
                              )}
                            </table>
                          </div>
                        </div>
                      );
                    };

                    return (
                      <div
                        style={{
                          display: "grid",
                          gridTemplateColumns: mergedCompStats.length > 0 ? "1fr 1fr" : "1fr",
                          gap: 16,
                          alignItems: "start",
                        }}
                      >
                      {mergedCompStats.length > 0 && (
                        <div>
                          <h3 className="profile-section-title">Desglose por Competición</h3>
                          <div className="table-wrap">
                            <table className="compact-table">
                              <thead>
                                <tr>
                                  <th>Temp.</th>
                                  <th>Competición</th>
                                  <th>Club</th>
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
                                {mergedCompStats.map((row) => {
                                  const crest = getCrestUrl(assets, row.ea_team_id);
                                  const rNorm = row.avg_rating > 0 ? normRating(row.avg_rating) : 0;
                                  return (
                                    <tr key={`${row.season_label}-${row.ea_league_id}-${row.ea_team_id}`}>
                                      <td><strong>{row.season_label}</strong></td>
                                      <td><strong>{row.league_name}</strong></td>
                                      <td>
                                        <span className="team-cell">
                                          {crest && <img src={crest} alt="" className="club-crest-xs" />}
                                          <span className="muted">{row.team_name}</span>
                                        </span>
                                      </td>
                                      <td className="num">{row.apps}</td>
                                      <td className="num muted">{row.minutes_played > 0 ? `${row.minutes_played}'` : "—"}</td>
                                      <td className="num"><strong>{row.goals}</strong></td>
                                      <td className="num">{row.assists}</td>
                                      <td className="num muted">{row.xg > 0 ? row.xg.toFixed(2) : "—"}</td>
                                      <td className="num">{rNorm > 0 ? formatMatchRating(rNorm) : "—"}</td>
                                      <td className="num muted">{row.yellow_cards}/{row.red_cards}</td>
                                      {isGk && <td className="num">{row.clean_sheets}</td>}
                                    </tr>
                                  );
                                })}
                              </tbody>
                            </table>
                          </div>
                        </div>
                      )}
                      <div className="form-stack" style={{ gap: 14 }}>
                        {renderHistoryTable(
                          "Histórico en Clubes",
                          "Club",
                          "Total Clubes",
                          clubRows
                        )}
                        {ntRows.length > 0 &&
                          renderHistoryTable(
                            "Histórico con Selección",
                            "Selección",
                            "Total Selección",
                            ntRows
                          )}
                      </div>
                      </div>
                    );
                  })()}
                </div>

                <div className="card">
                  <h3 className="profile-section-title">Movimientos de mercado</h3>
                  {detailMovements.length === 0 ? (
                    <p className="muted" style={{ margin: 0, fontSize: "0.85rem" }}>
                      Sin traspasos ni cesiones registrados durante esta carrera para este jugador.
                    </p>
                  ) : (
                    <div className="table-wrap">
                      <table className="compact-table">
                        <thead>
                          <tr>
                            <th>Temp. / Fecha</th>
                            <th>Origen</th>
                            <th>Destino</th>
                            <th>Tipo</th>
                            <th className="num">Importe</th>
                            <th>Condiciones / Cláusulas</th>
                          </tr>
                        </thead>
                        <tbody>
                          {detailMovements.map((mv) => {
                            const condParts: string[] = [];
                            if (mv.loan_months > 0) condParts.push(`${mv.loan_months} meses`);
                            if (mv.contract_years > 0) condParts.push(`${mv.contract_years} años`);
                            if (mv.buy_option_type !== "none" && mv.buy_option_fee > 0) {
                              condParts.push(
                                `${mv.buy_option_type === "mandatory" ? "Compra oblig." : "Opción compra"}: ${formatMoney(mv.buy_option_fee)}`
                              );
                            }
                            if (mv.sell_on_pct > 0) {
                              condParts.push(`${mv.sell_on_pct}% futura venta`);
                            }
                            if (mv.wage > 0) condParts.push(`${formatMoney(mv.wage)}/sem`);
                            const condStr =
                              condParts.length > 0 ? condParts.join(" · ") : (mv.notes || "—");

                            return (
                            <tr key={mv.id}>
                              <td className="muted">
                                <strong>{mv.season_label}</strong>
                                {mv.in_game_date ? ` · ${mv.in_game_date}` : ""}
                              </td>
                              <td>
                                <button
                                  type="button"
                                  className="team-cell entity-link"
                                  onClick={() => {
                                    if (mv.from_team_id && mv.from_team_id > 0) {
                                      setDetailPlayer(null);
                                      void openClubProfile(mv.from_team_id, mv.from_team_name);
                                    }
                                  }}
                                >
                                  {getCrestUrl(assets, mv.from_team_id) && (
                                    <img
                                      src={getCrestUrl(assets, mv.from_team_id)!}
                                      alt=""
                                      className="club-crest-xs"
                                    />
                                  )}
                                  <span>{mv.from_team_name || "Agente libre"}</span>
                                </button>
                              </td>
                              <td>
                                <button
                                  type="button"
                                  className="team-cell entity-link"
                                  onClick={() => {
                                    if (mv.to_team_id && mv.to_team_id > 0) {
                                      setDetailPlayer(null);
                                      void openClubProfile(mv.to_team_id, mv.to_team_name);
                                    }
                                  }}
                                >
                                  {getCrestUrl(assets, mv.to_team_id) && (
                                    <img
                                      src={getCrestUrl(assets, mv.to_team_id)!}
                                      alt=""
                                      className="club-crest-xs"
                                    />
                                  )}
                                  <span>{mv.to_team_name || "Agente libre"}</span>
                                </button>
                              </td>
                              <td>
                                <span className="inbox-cat-pill">
                                  {mv.movement_type === "loan" || mv.movement_type === "loan_in" || mv.movement_type === "loan_out" || mv.movement_type === "ai_loan"
                                    ? "Cesión"
                                    : mv.movement_type === "release"
                                      ? "Carta de libertad"
                                      : mv.movement_type === "free"
                                        ? "Agente libre"
                                        : "Traspaso"}
                                </span>
                              </td>
                              <td className="num">
                                {mv.fee > 0 ? (
                                  <strong
                                    style={{
                                      color:
                                        mv.movement_type === "sale"
                                          ? "#4ade80"
                                          : mv.movement_type === "signing"
                                            ? "#60a5fa"
                                            : "#f8fafc",
                                    }}
                                  >
                                    {formatMoney(mv.fee)}
                                  </strong>
                                ) : mv.movement_type === "free" || mv.movement_type === "release" ? (
                                  <span className="muted">Libre</span>
                                ) : (
                                  "—"
                                )}
                              </td>
                              <td className="muted">{condStr}</td>
                            </tr>
                            );
                          })}
                        </tbody>
                      </table>
                    </div>
                  )}
                </div>
              </section>
            );
          })()
        ) : clubProfile ? (
          (() => {
            const dbTeam = teams.find((t) => t.ea_team_id === clubProfile.eaTeamId);
            const dbLeague = dbTeam?.league_id
              ? leagues.find((l) => l.id === dbTeam.league_id)
              : undefined;
            const baseSt = selectStandings(cachedStandings, liveState?.standings).filter(
              (l) => (l.is_women ? 1 : 0) === genderMode
            );
            const clubLeagueObj =
              baseSt.find(
                (l) =>
                  (!clubProfile.leagueName || l.league_name === clubProfile.leagueName) &&
                  l.teams.some((t) => t.team_id === clubProfile.eaTeamId)
              ) ?? baseSt.find((l) => l.teams.some((t) => t.team_id === clubProfile.eaTeamId));
            const clubStRow = clubLeagueObj?.teams.find(
              (t) => t.team_id === clubProfile.eaTeamId
            );
            const clubFixtures = (clubLeagueObj?.fixtures ?? []).filter(
              (fx) =>
                fx.home_team_id === clubProfile.eaTeamId ||
                fx.away_team_id === clubProfile.eaTeamId
            );
            const playedFx = clubFixtures.filter((fx) => fx.played).slice(-6).reverse();
            const upcomingFx = clubFixtures.filter((fx) => !fx.played).slice(0, 5);
            const totalSquadVal = clubProfile.players.reduce(
              (acc, pl) => acc + (pl.market_value_est || 0),
              0
            );
            const avgOvr =
              clubProfile.players.length > 0
                ? (
                    clubProfile.players.reduce((acc, pl) => acc + pl.ovr, 0) /
                    clubProfile.players.length
                  ).toFixed(1)
                : dbTeam?.ovr
                  ? String(dbTeam.ovr)
                  : "—";
            const clubTitles = leagueChampions.filter(
              (c) =>
                c.ea_team_id === clubProfile.eaTeamId ||
                c.team_name.toLowerCase() === clubProfile.name.toLowerCase()
            );
            const isUserClub = clubProfile.eaTeamId === liveState?.user_team_id;

            const handleEvaluateClubOffer = () => {
              const userLeague = baseSt.find(
                (l) => l.league_id === liveState?.user_league_id || l.teams.some((t) => t.team_id === liveState?.user_team_id)
              );
              const userRow = userLeague?.teams.find((t) => t.team_id === liveState?.user_team_id);
              const userTitlesCount =
                leagueChampions.filter((c) => c.ea_team_id === liveState?.user_team_id).length +
                (liveState?.comp_progress?.filter((c) => c.won_trophy).length ?? 0);
              const targetAvgOvr = Number(avgOvr) || 75;
              const targetPos = clubStRow?.pos ?? 10;
              const expectedPos = targetAvgOvr >= 83 ? 3 : targetAvgOvr >= 80 ? 5 : targetAvgOvr >= 76 ? 9 : 13;
              const underperforming = clubStRow ? targetPos > expectedPos + 2 : false;
              const recentLosses = playedFx.filter((fx) => {
                const isH = fx.home_team_id === clubProfile.eaTeamId;
                const gf = isH ? (fx.home_goals ?? 0) : (fx.away_goals ?? 0);
                const ga = isH ? (fx.away_goals ?? 0) : (fx.home_goals ?? 0);
                return gf < ga;
              }).length;

              let score = 0;
              const reasons: string[] = [];
              if (userTitlesCount >= 2) {
                score += 3;
                reasons.push(`Tu palmarés (${userTitlesCount} títulos) aporta garantías de campeón.`);
              } else if (userTitlesCount === 1) {
                score += 2;
                reasons.push("Ya cuentas con 1 título en tu trayectoria reciente.");
              } else {
                reasons.push("Aún no registras títulos oficiales en la partida.");
              }
              if (userRow && userRow.pos <= 3) {
                score += 2;
                reasons.push(`Tu gran campaña actual (#${userRow.pos}º con ${userRow.pts} pts) atrae a la directiva.`);
              } else if (userRow && userRow.pos <= 8) {
                score += 1;
                reasons.push(`Mantienes al equipo en zona competitiva (#${userRow.pos}º).`);
              }
              if (underperforming || recentLosses >= 3) {
                score += 2;
                reasons.push(
                  clubStRow
                    ? `El ${clubProfile.name} está por debajo de su objetivo (#${targetPos}º frente a un nivel de ${avgOvr} OVR) y busca un revulsivo.`
                    : `La mala racha reciente (${recentLosses} derrotas) abre la puerta en el banquillo.`
                );
              } else if (clubStRow && targetPos <= 2 && recentLosses <= 1) {
                score -= 2;
                reasons.push(`El club está satisfecho con su técnico actual (#${targetPos}º en liga).`);
              }
              if (targetAvgOvr >= 82 && userTitlesCount === 0) {
                score -= 1;
                reasons.push(`Al ser un club de élite (${avgOvr} OVR), suelen exigir títulos previos.`);
              }

              const status: "interested" | "neutral" | "rejected" =
                score >= 4 ? "interested" : score >= 2 ? "neutral" : "rejected";
              const headline =
                status === "interested"
                  ? `El ${clubProfile.name} estaría interesado en ficharte`
                  : status === "neutral"
                    ? `El ${clubProfile.name} valora tu perfil con reservas`
                    : `El ${clubProfile.name} no contempla un cambio ahora`;
              setClubJobInterest({ teamId: clubProfile.eaTeamId, status, headline, reasons });
            };

            return (
              <section className="player-profile-page panel-scroll">
                <div className="profile-topbar" style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 10 }}>
                  <button
                    type="button"
                    className="btn-secondary"
                    onClick={() => setClubProfile(null)}
                  >
                    ← Volver
                  </button>
                  {!isUserClub && (
                    <button
                      type="button"
                      className="btn-primary"
                      onClick={handleEvaluateClubOffer}
                    >
                      Fichar por el club
                    </button>
                  )}
                </div>

                <div className="card detail-header">
                  <div className="detail-identity">
                    {getCrestUrl(assets, clubProfile.eaTeamId) ? (
                      <img
                        src={getCrestUrl(assets, clubProfile.eaTeamId)!}
                        alt=""
                        className="club-crest-lg"
                      />
                    ) : (
                      <div className="crest-placeholder">FC</div>
                    )}
                    <div className="detail-main-info">
                      <div className="detail-title-row">
                        <h2 style={{ margin: 0, fontSize: "1.3rem" }}>{clubProfile.name}</h2>
                        {clubStRow && (
                          <span className="badge">
                            #{clubStRow.pos} · {clubStRow.pts} pts
                          </span>
                        )}
                        {isUserClub && <span className="badge-soft">Tu Club</span>}
                      </div>
                      <div className="detail-club-row">
                        <strong>
                          {clubLeagueObj?.league_name ??
                            dbLeague?.name ??
                            clubProfile.leagueName ??
                            "Club"}
                        </strong>
                        {dbLeague?.country && (
                          <span className="muted">· {dbLeague.country}</span>
                        )}
                      </div>
                    </div>
                  </div>

                  <div className="detail-meta-grid">
                    <div className="detail-chip">
                      <span>Estadio</span>
                      <strong>
                        {(dbTeam as { stadium_name?: string } | undefined)?.stadium_name || "—"}
                      </strong>
                    </div>
                    <div className="detail-chip">
                      <span>País</span>
                      <strong>{dbLeague?.country || "—"}</strong>
                    </div>
                    <div className="detail-chip">
                      <span>Ciudad</span>
                      <strong>—</strong>
                    </div>
                    <div className="detail-chip">
                      <span>Año fundación</span>
                      <strong>—</strong>
                    </div>
                    <div className="detail-chip">
                      <span>Presidente</span>
                      <strong>—</strong>
                    </div>
                    <div className="detail-chip">
                      <span>Entrenador</span>
                      <strong>{isUserClub ? "Mánager (Tú)" : "—"}</strong>
                    </div>
                    <div className="detail-chip">
                      <span>OVR medio</span>
                      <strong>{avgOvr}</strong>
                    </div>
                    <div className="detail-chip">
                      <span>Valor plantilla</span>
                      <strong>{totalSquadVal > 0 ? formatMoney(totalSquadVal) : "—"}</strong>
                    </div>
                  </div>
                </div>

                {clubJobInterest && clubJobInterest.teamId === clubProfile.eaTeamId && (
                  <div
                    className="card"
                    style={{
                      padding: "10px 14px",
                      borderColor:
                        clubJobInterest.status === "interested"
                          ? "rgba(34, 197, 94, 0.55)"
                          : clubJobInterest.status === "neutral"
                            ? "rgba(245, 158, 11, 0.55)"
                            : "rgba(239, 68, 68, 0.5)",
                    }}
                  >
                    <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8 }}>
                      <strong>{clubJobInterest.headline}</strong>
                      <button
                        type="button"
                        className="btn-ghost"
                        style={{ padding: "2px 8px", fontSize: "0.75rem" }}
                        onClick={() => setClubJobInterest(null)}
                      >
                        Cerrar
                      </button>
                    </div>
                    <ul style={{ margin: "6px 0 0", paddingLeft: 18, fontSize: "0.82rem" }} className="muted">
                      {clubJobInterest.reasons.map((r, i) => (
                        <li key={`cji-${i}`}>{r}</li>
                      ))}
                    </ul>
                  </div>
                )}

                {clubTitles.length > 0 && (
                  <div className="card">
                    <h3 className="profile-section-title">Títulos registrados en la carrera</h3>
                    <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                      {clubTitles.map((t, i) => (
                        <span key={`ct-${i}`} className="badge-soft">
                          🏆 {t.season_label}
                        </span>
                      ))}
                    </div>
                  </div>
                )}

                <div
                  style={{
                    display: "grid",
                    gridTemplateColumns: clubLeagueObj ? "1.1fr 0.9fr" : "1fr",
                    gap: 16,
                    alignItems: "start",
                  }}
                >
                  {clubLeagueObj && (
                    <div className="card">
                      <h3 className="profile-section-title">
                        Clasificación · {clubLeagueObj.league_name}
                      </h3>
                      <div className="table-wrap" style={{ maxHeight: 340, overflowY: "auto" }}>
                        <table className="compact-table">
                          <thead>
                            <tr>
                              <th style={{ width: 34 }}>#</th>
                              <th>Club</th>
                              <th className="num">PJ</th>
                              <th className="num">DG</th>
                              <th className="num">Pts</th>
                            </tr>
                          </thead>
                          <tbody>
                            {[...clubLeagueObj.teams]
                              .sort((a, b) => (a.pos || 999) - (b.pos || 999) || b.pts - a.pts)
                              .map((tm, idx) => {
                                const crest = getCrestUrl(assets, tm.team_id);
                                const isSelf = tm.team_id === clubProfile.eaTeamId;
                                return (
                                  <tr
                                    key={`cp-st-${tm.team_id}`}
                                    className={isSelf ? "user-club-row" : undefined}
                                  >
                                    <td className="num">{idx + 1}</td>
                                    <td>
                                      <button
                                        type="button"
                                        className="team-cell entity-link"
                                        onClick={() =>
                                          void openClubProfile(
                                            tm.team_id,
                                            tm.name,
                                            clubLeagueObj.league_name
                                          )
                                        }
                                      >
                                        {crest && (
                                          <img src={crest} alt="" className="club-crest-xs" />
                                        )}
                                        <strong>{tm.name}</strong>
                                      </button>
                                    </td>
                                    <td className="num">{tm.played}</td>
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
                    </div>
                  )}

                  <div className="card form-stack" style={{ gap: 10 }}>
                    <h3 className="profile-section-title" style={{ margin: 0 }}>
                      Resultados y Próximos partidos
                    </h3>
                    {playedFx.length === 0 && upcomingFx.length === 0 ? (
                      <p className="muted" style={{ margin: 0, fontSize: "0.84rem" }}>
                        Sin partidos registrados en caché para este club.
                      </p>
                    ) : (
                      <>
                        {playedFx.length > 0 && (
                          <div className="league-round-list">
                            {playedFx.map((fx, fi) => {
                              const hc = getCrestUrl(assets, fx.home_team_id);
                              const ac = getCrestUrl(assets, fx.away_team_id);
                              return (
                                <div
                                  key={`cp-pf-${fx.date_int}-${fi}`}
                                  className="league-round-row"
                                >
                                  <div className="lr-team lr-home">
                                    <button
                                      type="button"
                                      className="entity-link lr-name"
                                      onClick={() =>
                                        void openClubProfile(fx.home_team_id, fx.home_name)
                                      }
                                    >
                                      {fx.home_name}
                                    </button>
                                    {hc && <img src={hc} alt="" className="club-crest-xs" />}
                                  </div>
                                  <span className="lr-score">
                                    {fx.home_goals} - {fx.away_goals}
                                  </span>
                                  <div className="lr-team lr-away">
                                    {ac && <img src={ac} alt="" className="club-crest-xs" />}
                                    <button
                                      type="button"
                                      className="entity-link lr-name"
                                      onClick={() =>
                                        void openClubProfile(fx.away_team_id, fx.away_name)
                                      }
                                    >
                                      {fx.away_name}
                                    </button>
                                  </div>
                                </div>
                              );
                            })}
                          </div>
                        )}
                        {upcomingFx.length > 0 && (
                          <div className="league-round-list">
                            {upcomingFx.map((fx, fi) => {
                              const hc = getCrestUrl(assets, fx.home_team_id);
                              const ac = getCrestUrl(assets, fx.away_team_id);
                              return (
                                <div
                                  key={`cp-uf-${fx.date_int}-${fi}`}
                                  className="league-round-row"
                                >
                                  <div className="lr-team lr-home">
                                    <button
                                      type="button"
                                      className="entity-link lr-name"
                                      onClick={() =>
                                        void openClubProfile(fx.home_team_id, fx.home_name)
                                      }
                                    >
                                      {fx.home_name}
                                    </button>
                                    {hc && <img src={hc} alt="" className="club-crest-xs" />}
                                  </div>
                                  <span className="lr-score">
                                    {fx.day}/{fx.month}
                                  </span>
                                  <div className="lr-team lr-away">
                                    {ac && <img src={ac} alt="" className="club-crest-xs" />}
                                    <button
                                      type="button"
                                      className="entity-link lr-name"
                                      onClick={() =>
                                        void openClubProfile(fx.away_team_id, fx.away_name)
                                      }
                                    >
                                      {fx.away_name}
                                    </button>
                                  </div>
                                </div>
                              );
                            })}
                          </div>
                        )}
                      </>
                    )}
                  </div>
                </div>

                <div className="card">
                  <h3 className="profile-section-title">
                    Plantilla ({clubProfile.players.length})
                  </h3>
                  {clubProfile.loading ? (
                    <p className="muted" style={{ margin: 0 }}>
                      Cargando plantilla del club…
                    </p>
                  ) : clubProfile.players.length === 0 ? (
                    <p className="muted" style={{ margin: 0 }}>
                      No se encontraron futbolistas registrados para este club en la base de datos.
                    </p>
                  ) : (
                    (() => {
                      const CLUB_POS_ORDER: Record<string, number> = {
                        POR: 0, LD: 1, CAD: 2, DFC: 3, LI: 4, CAI: 5,
                        MCD: 6, MD: 7, MC: 8, MI: 9, MCO: 10,
                        ED: 11, SD: 12, DC: 13, EI: 14,
                      };
                      const sortPos = (a: PlayerRow, b: PlayerRow) =>
                        (CLUB_POS_ORDER[a.position] ?? 99) - (CLUB_POS_ORDER[b.position] ?? 99) ||
                        b.ovr - a.ovr;
                      const FORMATIONS: { name: string; slots: string[] }[] = [
                        { name: "4-3-3", slots: ["POR", "LD", "DFC", "DFC", "LI", "MCD", "MC", "MC", "ED", "DC", "EI"] },
                        { name: "4-2-3-1", slots: ["POR", "LD", "DFC", "DFC", "LI", "MCD", "MCD", "ED", "MCO", "EI", "DC"] },
                        { name: "4-4-2", slots: ["POR", "LD", "DFC", "DFC", "LI", "MD", "MC", "MC", "MI", "DC", "DC"] },
                        { name: "3-5-2", slots: ["POR", "DFC", "DFC", "DFC", "CAD", "MCD", "MC", "MCO", "CAI", "DC", "DC"] },
                        { name: "3-4-3", slots: ["POR", "DFC", "DFC", "DFC", "MD", "MC", "MC", "MI", "ED", "DC", "EI"] },
                        { name: "5-3-2", slots: ["POR", "CAD", "DFC", "DFC", "DFC", "CAI", "MC", "MCD", "MC", "DC", "DC"] },
                      ];
                      const pool = [...clubProfile.players].sort((a, b) => b.ovr - a.ovr);
                      const eaSheet =
                        liveState?.team_sheets?.[String(clubProfile.eaTeamId)] ??
                        cachedTeamSheets[String(clubProfile.eaTeamId)];
                      const scoreFormation = (slots: string[], sourceList: PlayerRow[]) => {
                        const used = new Set<number>();
                        const picked: PlayerRow[] = [];
                        let total = 0;
                        for (const slot of slots) {
                          const exact = sourceList.find((p) => !used.has(p.id) && p.position === slot);
                          const sameLine = !exact
                            ? sourceList.find((p) => !used.has(p.id) && getPosLine(p.position) === getPosLine(slot))
                            : undefined;
                          const anyPl = !exact && !sameLine ? sourceList.find((p) => !used.has(p.id)) : undefined;
                          const match = exact ?? sameLine ?? anyPl;
                          if (match) {
                            used.add(match.id);
                            picked.push(match);
                            total += match.ovr + (exact ? 2.5 : sameLine ? -3.5 : -11.0);
                          }
                        }
                        return { total, used, picked };
                      };
                      let xiRows: PlayerRow[] = [];
                      let usedIds = new Set<number>();
                      if (eaSheet && eaSheet.starters.length >= 11) {
                        const byEaPid = new Map<number, PlayerRow>();
                        for (const p of pool) {
                          if (p.ea_player_id) byEaPid.set(p.ea_player_id, p);
                        }
                        const matched = eaSheet.starters
                          .map((pid) => byEaPid.get(pid))
                          .filter((p): p is PlayerRow => Boolean(p));
                        if (matched.length >= 8) {
                          const sheetUsed = new Set(matched.map((p) => p.id));
                          const filled = [...matched];
                          for (const p of pool) {
                            if (filled.length >= 11) break;
                            if (!sheetUsed.has(p.id)) {
                              sheetUsed.add(p.id);
                              filled.push(p);
                            }
                          }
                          xiRows = filled.slice(0, 11);
                          usedIds = sheetUsed;
                        }
                      }
                      const evalSource = xiRows.length >= 11 ? xiRows : pool;
                      let best = FORMATIONS[0];
                      let bestEval = scoreFormation(best.slots, evalSource);
                      for (const f of FORMATIONS.slice(1)) {
                        const ev = scoreFormation(f.slots, evalSource);
                        if (ev.total > bestEval.total) {
                          best = f;
                          bestEval = ev;
                        }
                      }
                      if (xiRows.length < 11) {
                        xiRows = bestEval.picked;
                        usedIds = bestEval.used;
                      }
                      const starters = [...xiRows].sort(sortPos);
                      const subs = pool.filter((p) => !usedIds.has(p.id)).sort(sortPos);
                      const POS_TO_EA_ID: Record<string, number> = {
                        POR: 0, CAD: 2, LD: 3, DFC: 5, LI: 7, CAI: 8,
                        MCD: 10, MD: 12, MC: 14, MI: 16, MCO: 18,
                        SD: 21, ED: 23, DC: 25, EI: 27,
                      };
                      const pitchPlayers: LiveSquadPlayer[] = xiRows.map((pl) => ({
                        playerid: pl.ea_player_id ?? pl.id,
                        name: pl.full_name,
                        ovr: pl.ovr,
                        pot: pl.pot,
                        age: pl.age ?? null,
                        position_id: POS_TO_EA_ID[pl.position] ?? 14,
                        jersey: pl.jersey_number ?? null,
                        contract_until: pl.contract_until ?? null,
                        wage: pl.wage_est ?? null,
                        nationality_id: null,
                        transfer_listed: false,
                        loan_listed: false,
                      }));
                      const renderSquadRows = (list: PlayerRow[]) =>
                        list.map((pl) => {
                          const faceUrl = pl.ea_player_id ? getFaceUrl(assets, pl.ea_player_id) : null;
                          const inWl = pl.ea_player_id
                            ? watchlist.some((w) => w.ea_player_id === pl.ea_player_id)
                            : false;
                          return (
                            <tr
                              key={`cp-pl-${pl.id}`}
                              onContextMenu={(e) => {
                                if (isUserClub) return;
                                e.preventDefault();
                                setCtxMenu({
                                  x: e.clientX,
                                  y: e.clientY,
                                  kind: "market",
                                  marketPlayer: pl,
                                });
                              }}
                            >
                              <td>
                                <button
                                  type="button"
                                  className="team-cell entity-link"
                                  style={{ fontWeight: 700 }}
                                  onClick={() => setDetailPlayer(pl)}
                                >
                                  {faceUrl && (
                                    <img src={faceUrl} alt="" className="club-crest-xs" style={{ borderRadius: "50%" }} />
                                  )}
                                  <span>{pl.full_name}</span>
                                  {inWl && (
                                    <span title="En lista de interés" style={{ color: "#facc15", fontSize: "0.82rem" }}>
                                      ★
                                    </span>
                                  )}
                                </button>
                              </td>
                              <td>
                                <span className={`pos-pill pos-${getPosLine(pl.position)}`}>
                                  {pl.position}
                                </span>
                              </td>
                              <td className="num">{pl.age ?? "—"}</td>
                              <td className="num">
                                <strong>{pl.ovr}</strong>
                              </td>
                              <td className="num pot">{pl.pot}</td>
                              <td className="num">{formatMoney(pl.market_value_est)}</td>
                              <td className="num muted">{formatMoney(pl.wage_est)}/sem</td>
                              <td className="num muted">{pl.contract_until}</td>
                            </tr>
                          );
                        });
                      return (
                        <div className="form-stack" style={{ gap: 16 }}>
                          {pitchPlayers.length > 0 && (
                            <TacticalPitch
                              formation={best.name}
                              slots={best.slots}
                              players={pitchPlayers}
                              assets={assets}
                              storageKey={`club_tactics_${clubProfile.eaTeamId}`}
                              onPlayerClick={(lp) => {
                                const found = clubProfile.players.find(
                                  (p) => (p.ea_player_id ?? p.id) === lp.playerid
                                );
                                if (found) setDetailPlayer(found);
                              }}
                            />
                          )}
                          <div>
                            <h4 style={{ margin: "0 0 8px", fontSize: "0.86rem" }}>
                              Once titular ({starters.length})
                            </h4>
                            <div className="table-wrap">
                              <table className="compact-table">
                                <thead>
                                  <tr>
                                    <th>Jugador</th>
                                    <th>Pos</th>
                                    <th className="num">Edad</th>
                                    <th className="num">OVR</th>
                                    <th className="num">POT</th>
                                    <th className="num">Valor</th>
                                    <th className="num">Salario</th>
                                    <th className="num">Contrato</th>
                                  </tr>
                                </thead>
                                <tbody>{renderSquadRows(starters)}</tbody>
                              </table>
                            </div>
                          </div>
                          {subs.length > 0 && (
                            <div>
                              <h4 style={{ margin: "0 0 8px", fontSize: "0.86rem" }} className="muted">
                                Suplentes y reservas ({subs.length})
                              </h4>
                              <div className="table-wrap">
                                <table className="compact-table">
                                  <thead>
                                    <tr>
                                      <th>Jugador</th>
                                      <th>Pos</th>
                                      <th className="num">Edad</th>
                                      <th className="num">OVR</th>
                                      <th className="num">POT</th>
                                      <th className="num">Valor</th>
                                      <th className="num">Salario</th>
                                      <th className="num">Contrato</th>
                                    </tr>
                                  </thead>
                                  <tbody>{renderSquadRows(subs)}</tbody>
                                </table>
                              </div>
                            </div>
                          )}
                        </div>
                      );
                    })()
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
                    const list = (liveState?.squad ?? []).map((p) => ({
                      ea_player_id: p.playerid,
                      ea_team_id: liveState?.user_team_id ?? 0,
                      is_gk: p.position_id === 0,
                    }));
                    sendBridgeAction("capture_faces", { players: list });
                  }}
                  disabled={!liveState?.in_cm || (liveState?.squad.length ?? 0) === 0}
                >
                  Capturar Caras 3D ({liveState?.squad.length ?? 0})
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
                <span>Enfermería / Acuerdos</span>
                <strong>
                  {activeInjuriesMap.size} / {pendingTransfers.length}
                </strong>
              </div>
            </div>

            {(() => {
              const squad = liveState?.squad ?? [];
              const activeInjs = playerInjuries.filter(
                (i) => i.status === "active" && getRemainingInjuryDays(i) > 0
              );
              const expiringContracts = squad.filter(
                (p) => p.contract_until && p.contract_until <= refYear + 1
              );
              const cardWarnings = squad.filter((p) => (p.yellow_cards ?? 0) >= 4);
              const userLeague = (selectStandings(cachedStandings, liveState?.standings)).find(
                (s) => s.league_id === liveState?.user_league_id
              );
              const userStandingRow = userLeague?.teams.find(
                (t) => t.team_id === liveState?.user_team_id
              );
              const upcomingFixtures = getUpcomingFixtures(
                selectFixtures(cachedFixtures, liveState?.fixtures),
                liveState?.career_date,
                5
              );
              const transferWindow = getTransferWindowStatus(liveState?.career_date);
              const managerAlerts = buildSquadAlerts({
                // Moral efectiva Touchline para que las alertas reflejen charlas.
                squad: squad.map((p) => {
                  const eff = effectiveMorale(p, talkDeltas);
                  return eff.score === null
                    ? p
                    : { ...p, morale: { ...(p.morale ?? {}), morale: eff.score } };
                }),
                injuries: playerInjuries,
                promises: playerPromises,
                currentDate: liveState?.career_date,
                referenceYear: refYear,
                recentTalks: talkDeltas,
              });
              const unreadOffers = inboxMessages.filter(
                (m) =>
                  (m.status === "unread" || m.status === "read") &&
                  (m.category === "transfer_offer" ||
                    m.category === "loan_offer" ||
                    m.category === "injury_report" ||
                    m.category === "unhappy_player")
              );

              return (
                <>
                <div className="fm-command-strip" aria-label="Centro de mando">
                  <div className="fm-command-card is-primary">
                    <span>Próximo partido</span>
                    {upcomingFixtures[0] && (
                      <div className="next-match-crests" aria-hidden="true">
                        <TeamCrest assets={assets} teamId={upcomingFixtures[0].home_team_id} name={upcomingFixtures[0].home_name} size={44} />
                        <span className="next-match-vs">vs</span>
                        <TeamCrest assets={assets} teamId={upcomingFixtures[0].away_team_id} name={upcomingFixtures[0].away_name} size={44} />
                      </div>
                    )}
                    <strong>{upcomingFixtures[0] ? `${upcomingFixtures[0].home_name} vs ${upcomingFixtures[0].away_name}` : "Sin partido sincronizado"}</strong>
                    <small>{upcomingFixtures[0] ? `${upcomingFixtures[0].comp_name} · ${upcomingFixtures[0].day}/${upcomingFixtures[0].month}/${upcomingFixtures[0].year}${upcomingFixtures[0].match_time ? ` · ${upcomingFixtures[0].match_time}` : ""} · ${upcomingFixtures[0].is_home ? "Casa" : "Fuera"}` : "Sincroniza el calendario en EA FC 25."}</small>
                  </div>
                  <div className="fm-command-card">
                    <span>Posición en liga</span>
                    <strong>{userStandingRow ? `#${userStandingRow.pos}` : "—"}</strong>
                    <small>{userStandingRow ? `${userStandingRow.pts} pts · ${userStandingRow.played} PJ` : "Sin clasificación sincronizada"}</small>
                  </div>
                  <div className="fm-command-card">
                    <span>Presupuesto</span>
                    <strong>{liveState?.transfer_budget != null ? formatMoney(liveState.transfer_budget) : "—"}</strong>
                    <small>{transferWindow.label}</small>
                  </div>
                  <div className={`fm-command-card${managerAlerts.some((a) => a.tone === "danger") ? " is-danger" : ""}`}>
                    <span>Alertas del mánager</span>
                    <strong>{managerAlerts.length}</strong>
                    <small>{managerAlerts[0]?.title ?? "Plantilla sin problemas urgentes"}</small>
                  </div>
                </div>
                <div className="profile-mid-grid" style={{ marginTop: 14 }}>
                  <div className="card form-stack">
                    <div className="squad-toolbar">
                      <h3 className="profile-section-title" style={{ margin: 0 }}>
                        Estado y Alertas de Plantilla
                      </h3>
                      <button
                        type="button"
                        className="btn-secondary"
                        onClick={() => setActiveTab("squad")}
                      >
                        Ver Plantilla
                      </button>
                    </div>
                    <div className="form-stack" style={{ gap: 8 }}>
                      <div className="inbox-terms-box" style={{ justifyContent: "space-between" }}>
                        <span>Partes médicos activos</span>
                        <strong style={{ color: activeInjs.length > 0 ? "#fbbf24" : "#4ade80" }}>
                          {activeInjs.length === 0
                            ? "Sin bajas médicas"
                            : `${activeInjs.length} jugador(es)`}
                        </strong>
                      </div>
                      <div className="inbox-terms-box" style={{ justifyContent: "space-between" }}>
                        <span>Contratos por expirar ({refYear}–{refYear + 1})</span>
                        <strong>{expiringContracts.length}</strong>
                      </div>
                      <div className="inbox-terms-box" style={{ justifyContent: "space-between" }}>
                        <span>Acumulación de tarjetas (4+ TA)</span>
                        <strong style={{ color: cardWarnings.length > 0 ? "#fbbf24" : undefined }}>
                          {cardWarnings.length} jugador(es)
                        </strong>
                      </div>
                      <div className="inbox-terms-box" style={{ justifyContent: "space-between" }}>
                        <span>Preacuerdos pendientes de ventana</span>
                        <strong>{pendingTransfers.length}</strong>
                      </div>
                    </div>
                  </div>

                  <div className="card form-stack">
                    <div className="squad-toolbar">
                      <h3 className="profile-section-title" style={{ margin: 0 }}>
                        Buzón y Situación en Competición
                      </h3>
                      <button
                        type="button"
                        className="btn-secondary"
                        onClick={() => setActiveTab("inbox")}
                      >
                        Abrir Buzón ({unreadInboxCount})
                      </button>
                    </div>
                    {userStandingRow && userLeague && (() => {
                      const sortedTeams = [...userLeague.teams].sort((a, b) => a.pos - b.pos);
                      const userIdx = sortedTeams.findIndex((t) => t.team_id === userStandingRow.team_id);
                      const total = sortedTeams.length;
                      let start = 0;
                      let end = Math.min(total, 5);
                      if (total > 5 && userIdx >= 0) {
                        start = Math.max(0, Math.min(userIdx - 2, total - 5));
                        end = start + 5;
                      }
                      const windowTeams = sortedTeams.slice(start, end);
                      return (
                        <div className="hub-standings-carousel">
                          <div className="hub-standings-head">
                            <span>{userLeague.league_name}</span>
                            <button
                              type="button"
                              className="btn-link"
                              style={{ fontSize: "0.76rem" }}
                              onClick={() => setActiveTab("leagues")}
                            >
                              Ver tabla completa →
                            </button>
                          </div>
                          <div className="hub-standings-stack">
                            {windowTeams.map((t, idx) => {
                              const absIdx = start + idx;
                              const dist = userIdx >= 0 ? Math.abs(absIdx - userIdx) : idx;
                              const isUser = t.team_id === userStandingRow.team_id;
                              const zIndex = isUser ? 10 : Math.max(1, 8 - dist * 3);
                              const scale = isUser ? 1 : dist === 1 ? 0.955 : 0.91;
                              const opacity = isUser ? 1 : dist === 1 ? 0.9 : 0.74;
                              const crest = getCrestUrl(assets, t.team_id);
                              return (
                                <button
                                  key={`hub-st-${t.team_id}`}
                                  type="button"
                                  className={`hub-standing-card${isUser ? " is-user" : ""}`}
                                  style={{
                                    zIndex,
                                    transform: `scale(${scale})`,
                                    opacity,
                                  }}
                                  onClick={() => setActiveTab("leagues")}
                                >
                                  <span className="hub-standing-pos">#{t.pos}</span>
                                  {crest ? (
                                    <img src={crest} alt="" className="hub-standing-crest" />
                                  ) : (
                                    <TeamCrest assets={assets} teamId={t.team_id} name={t.name} size={26} />
                                  )}
                                  <span className="hub-standing-name ellipsis">{t.name}</span>
                                  <span className="hub-standing-meta">
                                    {t.played} PJ · <strong>{t.pts} pts</strong>
                                  </span>
                                </button>
                              );
                            })}
                          </div>
                        </div>
                      );
                    })()}
                    {(liveState?.matchups?.length ?? 0) > 0 && (
                      <div className="inbox-terms-box" style={{ justifyContent: "space-between" }}>
                        <span>Próximo cruce ({liveState!.matchups![0].comp_name})</span>
                        <strong>
                          {liveState!.matchups![0].home_name} vs {liveState!.matchups![0].away_name}
                        </strong>
                      </div>
                    )}
                    {unreadOffers.length === 0 ? (
                      <p className="muted" style={{ margin: 0, fontSize: "0.85rem" }}>
                        No hay ofertas ni avisos pendientes en el buzón ahora mismo.
                      </p>
                    ) : (
                      <div className="form-stack" style={{ gap: 6 }}>
                        {unreadOffers.slice(0, 4).map((m) => (
                          <button
                            key={m.id}
                            type="button"
                            className="btn-secondary"
                            style={{ textAlign: "left", justifyContent: "space-between", display: "flex" }}
                            onClick={() => {
                              setSelectedInboxId(m.id);
                              setActiveTab("inbox");
                            }}
                          >
                            <span className="ellipsis">{m.subject}</span>
                            <small className="muted">{m.in_game_date}</small>
                          </button>
                        ))}
                      </div>
                    )}
                  </div>
                </div>
                <div className="profile-mid-grid" style={{ marginTop: 14 }}>
                  <div className="card form-stack">
                    <div className="squad-toolbar">
                      <h3 className="profile-section-title" style={{ margin: 0 }}>Agenda inmediata</h3>
                      <button type="button" className="btn-secondary" onClick={() => setActiveTab("calendar")}>Ver calendario</button>
                    </div>
                    <div className={`fm-window-banner${transferWindow.isOpen ? " is-open" : ""}`}>
                      <strong>{transferWindow.label}</strong><span>{transferWindow.detail}</span>
                    </div>
                    {upcomingFixtures.length === 0 ? (
                      <p className="muted" style={{ margin: 0 }}>No hay próximos partidos sincronizados.</p>
                    ) : (
                      <ul className="fm-agenda-list">
                        {upcomingFixtures.map((fixture, idx) => (
                          <li key={`${fixture.year}-${fixture.month}-${fixture.day}-${fixture.home_team_id}-${fixture.away_team_id}-${idx}`}>
                            <span className="fm-agenda-date">{fixture.day}/{fixture.month}</span>
                            <span className="fm-agenda-teams">
                              <TeamCrest assets={assets} teamId={fixture.home_team_id} name={fixture.home_name} size={24} />
                              <strong>{fixture.home_name}</strong>
                              <span className="muted" style={{ fontSize: "0.78rem", flexShrink: 0 }}>vs</span>
                              <TeamCrest assets={assets} teamId={fixture.away_team_id} name={fixture.away_name} size={24} />
                              <strong>{fixture.away_name}</strong>
                            </span>
                            <small>{fixture.comp_name} · {fixture.is_home ? "Casa" : "Fuera"}</small>
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>
                  <div className="card form-stack">
                    <div className="squad-toolbar">
                      <h3 className="profile-section-title" style={{ margin: 0 }}>Problemas y decisiones</h3>
                      <button type="button" className="btn-secondary" onClick={() => setActiveTab("squad")}>Gestionar</button>
                    </div>
                    {managerAlerts.length === 0 ? (
                      <p className="muted" style={{ margin: 0 }}>Sin apercibidos, contratos críticos, promesas por vencer ni descontentos.</p>
                    ) : (
                      <ul className="fm-alert-list">
                        {managerAlerts.slice(0, 6).map((alert) => {
                          const faceUrl = alert.playerId ? getFaceUrl(assets, alert.playerId) : null;
                          const clubCrest = getCrestUrl(assets, liveState?.user_team_id);
                          const hasPlayer =
                            alert.playerId != null && squad.some((p) => p.playerid === alert.playerId);
                          return (
                            <li key={alert.id} className={`tone-${alert.tone}`}>
                              <div className="fm-alert-avatar">
                                {faceUrl ? (
                                  <img src={faceUrl} alt="" className="fm-alert-face" />
                                ) : clubCrest ? (
                                  <img src={clubCrest} alt="" className="fm-alert-crest" />
                                ) : (
                                  <span className="fm-alert-glyph">!</span>
                                )}
                              </div>
                              <div className="fm-alert-body">
                                <strong>{alert.title}</strong>
                                <span>{alert.detail}</span>
                              </div>
                              {hasPlayer && (
                                <button
                                  type="button"
                                  className="btn-secondary fm-alert-action"
                                  disabled={talkBusy}
                                  onClick={() => {
                                    const pl = squad.find((p) => p.playerid === alert.playerId);
                                    if (pl) {
                                      handleTalkToPlayer(
                                        pl.playerid,
                                        pl.name ?? alert.title,
                                        alert.talkTopic ?? "motivate"
                                      );
                                    }
                                  }}
                                >
                                  Hablar con él
                                </button>
                              )}
                            </li>
                          );
                        })}
                      </ul>
                    )}
                  </div>
                </div>
                <div className="card form-stack hub-news-card" style={{ marginTop: 14 }}>
                  <div className="squad-toolbar">
                    <h3 className="profile-section-title" style={{ margin: 0 }}>Últimas noticias</h3>
                    <button type="button" className="btn-secondary" onClick={() => setActiveTab("news")}>Ver Noticias</button>
                  </div>
                  {newsItems.length === 0 ? (
                    <p className="muted" style={{ margin: 0 }}>Sin noticias todavía: se generan desde resultados, fichajes, lesiones e hitos al sincronizar.</p>
                  ) : (
                    <HubNewsCarousel items={newsItems} onOpen={() => setActiveTab("news")} />
                  )}
                </div>
                <div className="card form-stack" style={{ marginTop: 14 }}>
                  <div className="squad-toolbar">
                    <h3 className="profile-section-title" style={{ margin: 0 }}>🎙 Rueda de prensa</h3>
                    <span className="muted" style={{ fontSize: "0.82rem" }}>
                      {pressDeltas.length > 0
                        ? `Última: Directiva ${pressDeltas[0].board_delta >= 0 ? "+" : ""}${pressDeltas[0].board_delta} · Afición ${pressDeltas[0].fans_delta >= 0 ? "+" : ""}${pressDeltas[0].fans_delta} · Vestuario ${pressDeltas[0].squad_delta >= 0 ? "+" : ""}${pressDeltas[0].squad_delta}`
                        : "Tus respuestas mueven Directiva, Afición y Vestuario."}
                    </span>
                  </div>
                  <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                    <button type="button" disabled={pressBusy} onClick={() => startPressConference("pre")}>
                      Previa del próximo partido
                    </button>
                    <button type="button" className="btn-secondary" disabled={pressBusy} onClick={() => startPressConference("post")}>
                      Post-partido (último resultado)
                    </button>
                  </div>
                  <small className="muted">
                    Una por partido y tipo: las preguntas salen de tu rival, racha, bajas y clasificación reales.
                  </small>
                </div>
                </>
              );
            })()}
          </section>
        )}

        {activeTab === "club_info" && (() => {
          const squad = liveState?.squad ?? [];
          const weeklyWages = squad.reduce((acc, p) => acc + (p.wage ?? 0), 0);
          const userLeague = (selectStandings(cachedStandings, liveState?.standings)).find(
            (s) => s.league_id === liveState?.user_league_id
          );
          const userStanding = userLeague?.teams.find(
            (t) => t.team_id === liveState?.user_team_id
          );
          const brokenCount = playerPromises.filter((pr) => pr.status === "broken").length;
          const keptCount = playerPromises.filter((pr) => pr.status === "kept").length;
          // Ánimo con moral efectiva Touchline (viva + charlas, estimada).
          const moraleScores = squad
            .map((p) => effectiveMorale(p, talkDeltas).score)
            .filter((v): v is number => typeof v === "number");
          const avgMorale =
            moraleScores.length > 0
              ? Math.round(moraleScores.reduce((a, b) => a + b, 0) / moraleScores.length)
              : 74;
          // Deltas de rueda de prensa con decaimiento (vida media ~14 días).
          const pressEffect = (pick: (d: PressDeltaRow) => number) =>
            Math.max(
              -8,
              Math.min(
                8,
                Math.round(
                  pressDeltas.reduce(
                    (acc, d) => acc + pick(d) * Math.pow(0.5, d.days_ago / 14),
                    0
                  )
                )
              )
            );
          const squadMood = Math.max(
            20,
            Math.min(99, avgMorale - brokenCount * 6 + keptCount * 3 + pressEffect((d) => d.squad_delta))
          );
          const leagueScoreBonus = userStanding
            ? userStanding.pos <= 2
              ? 14
              : userStanding.pos <= 5
                ? 6
                : userStanding.pos >= 14
                  ? -12
                  : 0
            : 0;
          const boardMood = Math.max(
            20,
            Math.min(99, 72 + leagueScoreBonus - brokenCount * 4 + pressEffect((d) => d.board_delta))
          );
          const fansMood = Math.max(
            20,
            Math.min(
              99,
              Math.round((squadMood * 0.45 + boardMood * 0.55)) + pressEffect((d) => d.fans_delta)
            )
          );
          const avgSquadOvr =
            squad.length > 0
              ? Math.round(
                  squad.reduce((acc, p) => acc + (p.ovr ?? 75), 0) / squad.length
                )
              : null;
          const hasEuroFootball = (cachedStandings.length > 0 ? cachedStandings : liveState?.standings ?? []).some(
            (lg) =>
              (lg.league_id === 223 || lg.league_id === 224 || lg.league_id === 226) &&
              lg.teams.some((t) => t.team_id === (liveState?.user_team_id ?? -1))
          );
          const clubObjectives = buildClubObjectives({
            leaguePosition: userStanding?.pos,
            leagueTeams: userLeague?.teams.length,
            boardMood,
            fansMood,
            squadMood,
            weeklyWages,
            transferBudget: liveState?.transfer_budget,
            clubOvr: avgSquadOvr,
            hasEuropeanFootball: hasEuroFootball,
          });
          const moodLabel = (v: number) =>
            v >= 78 ? "Muy alta" : v >= 60 ? "Favorable" : v >= 45 ? "Inquieta" : "Crítica";

          return (
            <section className="panel-scroll">
              <header className="club-hero card">
                <div className="club-hero-left">
                  {userCrest ? (
                    <img src={userCrest} alt="" className="club-crest-lg" />
                  ) : (
                    <div className="crest-placeholder">FC</div>
                  )}
                  <div>
                    <span className="badge">
                      {isManagingNationalTeam ? "Selección Nacional" : userLeague?.league_name ?? "Club en Modo Carrera"}
                    </span>
                    <h1>{liveState?.user_team_name ?? overview.career_name}</h1>
                    <p className="muted">
                      Temporada {getCurrentSeasonLabel()} · {squad.length} futbolistas en plantilla activa
                    </p>
                  </div>
                </div>
                <div className="hero-actions">
                  <button type="button" onClick={() => setActiveTab("squad")}>
                    Gestionar Plantilla
                  </button>
                  <button
                    type="button"
                    className="btn-secondary"
                    onClick={() => setActiveTab("rules")}
                  >
                    ⚙ Reglas y Assets
                  </button>
                </div>
              </header>

              <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                <button
                  type="button"
                  className={clubInfoSubTab === "summary" ? "" : "btn-secondary"}
                  onClick={() => setClubInfoSubTab("summary")}
                >
                  Resumen del Club
                </button>
                <button
                  type="button"
                  className={clubInfoSubTab === "kits" ? "" : "btn-secondary"}
                  onClick={() => setClubInfoSubTab("kits")}
                >
                  Equipaciones ({liveState?.team_kits?.length ?? 0})
                </button>
                <button
                  type="button"
                  className={clubInfoSubTab === "create_kit" ? "" : "btn-secondary"}
                  onClick={() => setClubInfoSubTab("create_kit")}
                >
                  Crear nueva equipación
                </button>
              </div>

              {clubInfoSubTab === "kits" ? (
                <KitEditorPanel
                  teamId={liveState?.user_team_id ?? null}
                  teamName={liveState?.user_team_name ?? overview.career_name}
                  teamKits={liveState?.team_kits ?? []}
                  inCareerMode={Boolean(liveState?.in_cm)}
                  onApplyKit={(teamId, teamKitTypeId, fields, applyCompetitionKits) => {
                    sendBridgeAction("set_teamkit", {
                      teamid: teamId,
                      teamkittypeid: teamKitTypeId,
                      fields,
                      apply_competitionkits: applyCompetitionKits,
                    });
                  }}
                />
              ) : clubInfoSubTab === "create_kit" ? (
                <CreateKitPanel
                  teamId={liveState?.user_team_id ?? null}
                  teamName={liveState?.user_team_name ?? overview.career_name}
                  allTeams={teams}
                  onLaunchModManager={() => {
                    invoke<string>("launch_fifa_mod_manager", { exePath: null })
                      .then((msg) => setBridgeFeedback(msg))
                      .catch((err) => setBridgeFeedback(String(err)));
                  }}
                />
              ) : (
                <>

              <div className="kpi-grid">
                <div className="card kpi">
                  <span>Presupuesto de fichajes</span>
                  <strong>
                    {liveState?.transfer_budget !== null && liveState?.transfer_budget !== undefined
                      ? formatMoney(liveState.transfer_budget)
                      : "—"}
                  </strong>
                </div>
                <div className="card kpi">
                  <span>Masa salarial semanal</span>
                  <strong>{weeklyWages > 0 ? `${formatMoney(weeklyWages)}/sem` : "—"}</strong>
                </div>
                <div className="card kpi">
                  <span>Nivel medio plantilla</span>
                  <strong>
                    {squadStats.avgOvr || "—"} <small className="pot">({squadStats.avgPot || "—"} POT)</small>
                  </strong>
                </div>
                <div className="card kpi">
                  <span>Posición en Liga</span>
                  <strong>
                    {userStanding ? `#${userStanding.pos} (${userStanding.pts} pts)` : "—"}
                  </strong>
                </div>
              </div>

              <div className="card form-stack">
                <h3 className="profile-section-title" style={{ margin: 0 }}>
                  Directiva, Afición y Vestuario
                </h3>
                <div className="morale-grid">
                  <div className="morale-card">
                    <span className="morale-label">Confianza Directiva</span>
                    <strong>
                      {boardMood}% · {moodLabel(boardMood)}
                      {liveState?.board_confidence != null ? ` (EA: ${liveState.board_confidence}%)` : ""}
                    </strong>
                    <div className="fm-confidence-bar"><span style={{ width: `${boardMood}%` }} /></div>
                    <small className="muted">
                      {userStanding
                        ? `Clasificación actual: #${userStanding.pos} en ${userLeague?.league_name}`
                        : "Sincroniza la clasificación para calibrar objetivos."}
                    </small>
                  </div>
                  <div className="morale-card">
                    <span className="morale-label">Ánimo Afición</span>
                    <strong>{fansMood}% · {moodLabel(fansMood)}</strong>
                    <div className="fm-confidence-bar"><span style={{ width: `${fansMood}%` }} /></div>
                    <small className="muted">
                      Influye en la moral colectiva y empuje del equipo en casa.
                    </small>
                  </div>
                  <div className="morale-card">
                    <span className="morale-label">Ánimo Plantilla</span>
                    <strong>{squadMood}% · {moodLabel(squadMood)}</strong>
                    <div className="fm-confidence-bar"><span style={{ width: `${squadMood}%` }} /></div>
                    <small className="muted">
                      Promesas cumplidas: {keptCount} · Rotas: {brokenCount}
                    </small>
                  </div>
                </div>
              </div>

              <div className="card form-stack">
                <h3 className="profile-section-title" style={{ margin: 0 }}>Objetivos del club</h3>
                <div className="fm-objectives-grid">
                  {clubObjectives.map((objective) => (
                    <article key={`${objective.area}-${objective.title}`} className={`fm-objective status-${objective.status.replace(" ", "-")}`}>
                      <div className="fm-objective-head"><span>{objective.area}</span><strong>{objective.status}</strong></div>
                      <h4>{objective.title}</h4>
                      <p>{objective.detail}</p>
                      <div className="fm-confidence-bar"><span style={{ width: `${objective.progress}%` }} /></div>
                    </article>
                  ))}
                </div>
                <small className="muted">Objetivos calculados con clasificación, economía, promesas y moral sincronizadas; no sustituyen a los objetivos internos de EA FC 25.</small>
              </div>

              <div className="card form-stack">
                <h3 className="profile-section-title" style={{ margin: 0 }}>Perfil e identidad del club</h3>
                <div className="fm-records-grid">
                  <div><span>Estadio / capacidad</span><strong>Sin datos del bridge</strong><small>El bridge Lua no expone estadio ni aforo; no se inventan.</small></div>
                  <div><span>Masa salarial anual aprox.</span><strong>{weeklyWages > 0 ? formatMoney(weeklyWages * 52) : "—"}</strong><small>{weeklyWages > 0 ? `${formatMoney(weeklyWages)}/semana sincronizada` : "Sin salarios sincronizados"}</small></div>
                  <div><span>Trofeos (sync actual)</span><strong>{liveState?.comp_progress?.filter((c) => c.won_trophy).length ?? 0}</strong><small>{liveState?.comp_progress?.filter((c) => c.won_trophy).map((c) => c.comp_name).join(" · ") || "Sin trofeos en la sincronización"}</small></div>
                  <div><span>Últimas temporadas archivadas</span><strong>{seasonArchive.length}</strong><small>{seasonArchive.slice(0, 3).map((r) => `${r.season_label}: ${r.league_pos ? `#${r.league_pos}` : "—"}`).join(" · ") || "Archiva desde Carrera"}</small></div>
                </div>
              </div>

              <div className="card form-stack">
                <h3 className="profile-section-title" style={{ margin: 0 }}>
                  Competiciones en Curso ({liveState?.comp_progress?.length ?? 0})
                </h3>
                {!liveState?.comp_progress?.length ? (
                  <p className="muted" style={{ margin: 0, fontSize: "0.85rem" }}>
                    Sincroniza en EA FC 25 para listar las competiciones activas y trofeos conseguidos esta temporada.
                  </p>
                ) : (
                  <div className="champions-grid">
                    {liveState.comp_progress.map((cp, idx) => (
                      <div key={`${cp.comp_name}-${idx}`} className="champion-season-card">
                        <strong>{cp.comp_name}</strong>
                        <span className={cp.won_trophy ? "inbox-cat-pill cat-promise_kept" : "inbox-cat-pill"}>
                          {cp.won_trophy ? "Campeón" : `Temp. ${cp.season}`}
                        </span>
                      </div>
                    ))}
                  </div>
                )}
              </div>
                </>
              )}
            </section>
          );
        })()}

        {activeTab === "career" && (() => {
          const uid = liveState?.user_team_id ?? null;
          const records = buildCareerRecords({
            transfers: transferHistory,
            matches: playedMatches,
            userTeamId: uid,
            userTeamName: liveState?.user_team_name ?? overview.career_name,
          });
          const clubOps = transferHistory.filter(
            (t) =>
              (uid !== null && (t.from_team_id === uid || t.to_team_id === uid)) ||
              t.from_team_name === (liveState?.user_team_name ?? overview.career_name) ||
              t.to_team_name === (liveState?.user_team_name ?? overview.career_name)
          );
          const seasonMap = new Map<
            string,
            { season: string; signings: number; sales: number; loans: number; spent: number; earned: number }
          >();
          for (const op of clubOps) {
            const cur = seasonMap.get(op.season_label) ?? {
              season: op.season_label,
              signings: 0,
              sales: 0,
              loans: 0,
              spent: 0,
              earned: 0,
            };
            if (op.transfer_type === "signing" || op.transfer_type === "free") {
              cur.signings += 1;
              cur.spent += op.fee ?? 0;
            } else if (op.transfer_type === "sale") {
              cur.sales += 1;
              cur.earned += op.fee ?? 0;
            } else if (op.transfer_type === "loan_in" || op.transfer_type === "loan_out") {
              cur.loans += 1;
            }
            seasonMap.set(op.season_label, cur);
          }
          const seasonRows = Array.from(seasonMap.values()).sort((a, b) =>
            b.season.localeCompare(a.season)
          );
          const totalSpent = seasonRows.reduce((a, r) => a + r.spent, 0);
          const totalEarned = seasonRows.reduce((a, r) => a + r.earned, 0);
          const netCareer = totalEarned - totalSpent;
          const topSignings = [...clubOps]
            .filter((o) => o.transfer_type === "signing" && o.fee > 0)
            .sort((a, b) => b.fee - a.fee)
            .slice(0, 5);
          const squadForRecords = liveState?.squad ?? [];
          const mostApps = [...squadForRecords].sort((a, b) => (b.apps ?? 0) - (a.apps ?? 0))[0];
          const mostGoals = [...squadForRecords].sort((a, b) => (b.goals ?? 0) - (a.goals ?? 0))[0];
          const mostAssists = [...squadForRecords].sort((a, b) => (b.assists ?? 0) - (a.assists ?? 0))[0];
          const scoredMatches = playedMatches.filter(
            (match) => match.user_goals != null && match.opp_goals != null
          );
          const biggestWin = records.biggestWin;
          const wins = scoredMatches.filter((match) => match.user_goals! > match.opp_goals!).length;
          const draws = scoredMatches.filter((match) => match.user_goals === match.opp_goals).length;
          const losses = scoredMatches.filter((match) => match.user_goals! < match.opp_goals!).length;
          const goalsFor = scoredMatches.reduce((acc, match) => acc + (match.user_goals ?? 0), 0);
          const goalsAgainst = scoredMatches.reduce((acc, match) => acc + (match.opp_goals ?? 0), 0);
          const topSales = [...clubOps]
            .filter((o) => o.transfer_type === "sale" && o.fee > 0)
            .sort((a, b) => b.fee - a.fee)
            .slice(0, 5);

          return (
            <section className="panel-scroll">
              <header className="section-head">
                <div>
                  <h2>Carrera del Mánager</h2>
                  <small className="muted">
                    Trayectoria acumulada en {overview.career_name} · Temporada actual {getCurrentSeasonLabel()}
                  </small>
                </div>
              </header>

              <div className="kpi-grid">
                <div className="card kpi">
                  <span>Temporadas con actividad</span>
                  <strong>{Math.max(1, seasonRows.length)}</strong>
                </div>
                <div className="card kpi">
                  <span>Inversión en fichajes</span>
                  <strong style={{ color: "#f87171" }}>-{formatMoney(totalSpent)}</strong>
                </div>
                <div className="card kpi">
                  <span>Ingresos por ventas</span>
                  <strong style={{ color: "#4ade80" }}>+{formatMoney(totalEarned)}</strong>
                </div>
                <div className="card kpi">
                  <span>Balance histórico neto</span>
                  <strong style={{ color: netCareer >= 0 ? "#4ade80" : "#f87171" }}>
                    {netCareer >= 0 ? "+" : ""}
                    {formatMoney(netCareer)}
                  </strong>
                </div>
              </div>

              <div className="card form-stack">
                <h3 className="profile-section-title" style={{ margin: 0 }}>
                  Balance Económico y Movimientos por Temporada
                </h3>
                <div className="table-wrap">
                  <table className="compact-table">
                    <thead>
                      <tr>
                        <th>Temporada</th>
                        <th className="num">Altas</th>
                        <th className="num">Bajas</th>
                        <th className="num">Cesiones</th>
                        <th className="num">Gastado</th>
                        <th className="num">Ingresado</th>
                        <th className="num">Balance</th>
                      </tr>
                    </thead>
                    <tbody>
                      {seasonRows.length === 0 ? (
                        <tr>
                          <td colSpan={7} className="muted">
                            Aún no hay movimientos registrados en temporadas anteriores o en curso.
                          </td>
                        </tr>
                      ) : (
                        seasonRows.map((sr) => {
                          const bal = sr.earned - sr.spent;
                          return (
                            <tr key={sr.season}>
                              <td><strong>{sr.season}</strong></td>
                              <td className="num">{sr.signings}</td>
                              <td className="num">{sr.sales}</td>
                              <td className="num">{sr.loans}</td>
                              <td className="num" style={{ color: "#f87171" }}>-{formatMoney(sr.spent)}</td>
                              <td className="num" style={{ color: "#4ade80" }}>+{formatMoney(sr.earned)}</td>
                              <td className="num" style={{ color: bal >= 0 ? "#4ade80" : "#f87171" }}>
                                {bal >= 0 ? "+" : ""}
                                {formatMoney(bal)}
                              </td>
                            </tr>
                          );
                        })
                      )}
                    </tbody>
                  </table>
                </div>
              </div>

              <div className="profile-mid-grid">
                <div className="card form-stack">
                  <h3 className="profile-section-title" style={{ margin: 0 }}>
                    Mayores Fichajes de la Carrera
                  </h3>
                  {topSignings.length === 0 ? (
                    <p className="muted" style={{ margin: 0, fontSize: "0.84rem" }}>Sin fichajes con traspaso pagado todavía.</p>
                  ) : (
                    <ul className="fixture-list">
                      {topSignings.map((t) => (
                        <li key={t.id} className="fixture-item">
                          <div className="fixture-item-top">
                            <span>{t.season_label} · desde {t.from_team_name}</span>
                            <strong style={{ color: "#f87171" }}>-{formatMoney(t.fee)}</strong>
                          </div>
                          <strong>{t.player_name}</strong>
                        </li>
                      ))}
                    </ul>
                  )}
                </div>

                <div className="card form-stack">
                  <h3 className="profile-section-title" style={{ margin: 0 }}>
                    Mayores Ventas de la Carrera
                  </h3>
                  {topSales.length === 0 ? (
                    <p className="muted" style={{ margin: 0, fontSize: "0.84rem" }}>Sin ventas registradas todavía.</p>
                  ) : (
                    <ul className="fixture-list">
                      {topSales.map((t) => (
                        <li key={t.id} className="fixture-item">
                          <div className="fixture-item-top">
                            <span>{t.season_label} · hacia {t.to_team_name}</span>
                            <strong style={{ color: "#4ade80" }}>+{formatMoney(t.fee)}</strong>
                          </div>
                          <strong>{t.player_name}</strong>
                        </li>
                      ))}
                    </ul>
                  )}
                </div>
              </div>

              <div className="card form-stack">
                <h3 className="profile-section-title" style={{ margin: 0 }}>Récords y balance deportivo</h3>
                <div className="fm-records-grid">
                  <div><span>Balance registrado</span><strong>{wins}V · {draws}E · {losses}D</strong><small>{goalsFor} GF · {goalsAgainst} GC en {scoredMatches.length} partidos con acta</small></div>
                  <div><span>Mayor victoria registrada</span><strong>{biggestWin ? `${biggestWin.user_goals}-${biggestWin.opp_goals}` : "—"}</strong><small>{biggestWin ? `${biggestWin.home_team_name} vs ${biggestWin.away_team_name} · ${biggestWin.match_date}` : "Aún sin partidos archivados"}</small></div>
                  <div><span>Más partidos (plantilla actual)</span><strong>{mostApps?.name ?? "—"}</strong><small>{mostApps ? `${mostApps.apps ?? 0} PJ esta temporada` : "Sincroniza la plantilla"}</small></div>
                  <div><span>Máximo goleador actual</span><strong>{mostGoals?.name ?? "—"}</strong><small>{mostGoals ? `${mostGoals.goals ?? 0} goles esta temporada` : "Sincroniza la plantilla"}</small></div>
                  <div><span>Máximo asistente actual</span><strong>{mostAssists?.name ?? "—"}</strong><small>{mostAssists ? `${mostAssists.assists ?? 0} asistencias esta temporada` : "Sincroniza la plantilla"}</small></div>
                  <div><span>Trofeos sincronizados</span><strong>{liveState?.comp_progress?.filter((comp) => comp.won_trophy).length ?? 0}</strong><small>{liveState?.comp_progress?.filter((comp) => comp.won_trophy).map((comp) => comp.comp_name).join(" · ") || "Sin trofeos registrados en la sincronización actual"}</small></div>
                  <div><span>Mayor derrota</span><strong>{records.heaviestDefeat ? `${records.heaviestDefeat.user_goals}-${records.heaviestDefeat.opp_goals}` : "—"}</strong><small>{records.heaviestDefeat ? `${records.heaviestDefeat.home_team_name} vs ${records.heaviestDefeat.away_team_name}` : "Sin derrotas con acta"}</small></div>
                  <div><span>Racha sin perder</span><strong>{records.longestUnbeaten}</strong><small>partidos con acta</small></div>
                  <div><span>Fichaje récord</span><strong>{records.biggestSigning?.player_name ?? "—"}</strong><small>{records.biggestSigning ? formatMoney(records.biggestSigning.fee) : "Sin fichajes de tu club"}</small></div>
                  <div><span>Venta récord</span><strong>{records.biggestSale?.player_name ?? "—"}</strong><small>{records.biggestSale ? formatMoney(records.biggestSale.fee) : "Sin ventas de tu club"}</small></div>
                </div>
              </div>
              <div className="card form-stack">
                <h3 className="profile-section-title" style={{ margin: 0 }}>Archivo de temporadas</h3>
                <p className="muted" style={{ margin: 0 }}>Archiva la temporada actual con la clasificación sincronizada; al cambiar de temporada vuelve a archivar para cerrar el histórico. Pendiente de probar en el juego.</p>
                <div className="squad-toolbar-group">
                  <button type="button" onClick={async () => {
                    const lg = selectStandings(cachedStandings, liveState?.standings).find((x) => x.league_id === liveState?.user_league_id);
                    const st = lg?.teams.find((t) => t.team_id === liveState?.user_team_id);
                    try {
                      const rows = await invoke<SeasonArchiveRow[]>("archive_season", { row: {
                        season_label: getCurrentSeasonLabel(), user_team_name: liveState?.user_team_name ?? overview.career_name,
                        league_name: lg?.league_name ?? "", league_pos: st?.pos ?? null,
                        played: st?.played ?? 0, won: st?.won ?? 0, drawn: st?.drawn ?? 0, lost: st?.lost ?? 0,
                        gf: st?.gf ?? 0, ga: st?.ga ?? 0, pts: st?.pts ?? 0,
                        trophies: (liveState?.comp_progress ?? []).filter((c) => c.won_trophy).map((c) => c.comp_name).join(", "),
                      }});
                      setSeasonArchive(rows);
                      invalidateInvokeCache("list_season_archive");
                      setNoticeModal({ tone: "success", title: "Temporada archivada", message: `Archivo actualizado para ${getCurrentSeasonLabel()}.` });
                    } catch (err) { setNoticeModal({ tone: "error", title: "No se pudo archivar", message: String(err) }); }
                  }}>Archivar temporada actual</button>
                </div>
                {seasonArchive.length === 0 ? <p className="muted">Sin temporadas archivadas todavía.</p> : (
                  <div className="table-wrap"><table className="compact-table"><thead><tr><th>Temporada</th><th>Club</th><th>Liga</th><th className="num">Pos</th><th className="num">PJ</th><th className="num">V-E-D</th><th className="num">Pts</th><th>Trofeos</th></tr></thead>
                  <tbody>{seasonArchive.map((r) => <tr key={r.season_label}><td><strong>{r.season_label}</strong></td><td>{r.user_team_name}</td><td>{r.league_name || "—"}</td><td className="num">{r.league_pos ?? "—"}</td><td className="num">{r.played}</td><td className="num">{r.won}-{r.drawn}-{r.lost}</td><td className="num">{r.pts}</td><td>{r.trophies || "—"}</td></tr>)}</tbody></table></div>
                )}
              </div>
              <div className="card form-stack">
                <h3 className="profile-section-title" style={{ margin: 0 }}>Motores experimentales (apagados por defecto)</h3>
                <label><input type="checkbox" checked={enginesEnabled} onChange={(e) => setEnginesEnabled(e.target.checked)} /> Activar simulación de otras ligas y OVR por rendimiento (solo vista previa, no se aplica al juego ni a la BD)</label>
                {enginesEnabled && <>
                  <div className="squad-toolbar-group">
                    <button type="button" className="btn-secondary" onClick={async () => {
                      try {
                        // Datos reales de la plantilla (antes se enviaba {squad}
                        // y Rust espera {players}: estaba roto).
                        const perfPlayers = (liveState?.squad ?? []).map((pl) => ({
                          ea_player_id: pl.playerid,
                          name: pl.name ?? `Jugador #${pl.playerid}`,
                          ovr: pl.ovr ?? 65,
                          pot: pl.pot ?? pl.ovr ?? 65,
                          age: pl.age ?? 25,
                          apps: pl.apps ?? 0,
                          minutes: getLiveMinutes(pl),
                          avg_rating: pl.avg_rating ?? 0,
                          goals: pl.goals ?? 0,
                          assists: pl.assists ?? 0,
                          clean_sheets: pl.clean_sheets ?? 0,
                          is_goalkeeper_or_defender: ["POR", "DFC", "LD", "LI", "CAD", "CAI"].includes(posIdToLabel(pl.position_id)),
                        }));
                        setPerfOvr(await invoke<PerformanceOvrResult[]>("preview_performance_ovr", { players: perfPlayers }));
                      }
                      catch (err) { setNoticeModal({ tone: "error", title: "Motor OVR", message: String(err) }); }
                    }}>OVR por rendimiento (plantilla)</button>
                    <button type="button" className="btn-secondary" onClick={async () => {
                      try {
                        // Jugadores reales de la BD (posición/OVR/edad/equipo),
                        // jornadas desde la clasificación y semilla estable.
                        const teamOvr = new Map<string, { sum: number; n: number }>();
                        for (const pl of players) {
                          const key = pl.team_name ?? "";
                          const cur = teamOvr.get(key) ?? { sum: 0, n: 0 };
                          cur.sum += pl.ovr;
                          cur.n += 1;
                          teamOvr.set(key, cur);
                        }
                        const simPlayers = players
                          .filter((pl) => pl.ea_player_id && pl.team_name && pl.team_name !== (liveState?.user_team_name ?? ""))
                          .slice(0, 300)
                          .map((pl) => {
                            const t = teamOvr.get(pl.team_name ?? "");
                            return {
                              ea_player_id: pl.ea_player_id as number,
                              name: pl.full_name,
                              team_name: pl.team_name as string,
                              position: (pl.position || "MC").toUpperCase(),
                              ovr: pl.ovr,
                              age: pl.age ?? 25,
                              team_ovr: t ? Math.round(t.sum / Math.max(1, t.n)) : null,
                            };
                          });
                        const standings = selectStandings(cachedStandings, liveState?.standings);
                        const matchdays = Math.max(
                          1,
                          ...standings.flatMap((lg) => lg.teams.map((t) => t.played)),
                          playedMatches.length
                        );
                        const cd = liveState?.career_date;
                        const seed = cd ? cd.year * 10000 + cd.month * 100 + cd.day : refYear;
                        setSimStats(await invoke<SimPlayerStats[]>("simulate_other_league_stats", { players: simPlayers, matchdays, seed }));
                      } catch (err) { setNoticeModal({ tone: "error", title: "Simulación otras ligas", message: String(err) }); }
                    }}>Simular stats otras ligas</button>
                  </div>
                  {perfOvr.length > 0 && <ul className="fixture-list">{perfOvr.slice(0, 15).map((r) => <li key={r.ea_player_id} className="fixture-item"><div className="fixture-item-top"><span>{r.reason}</span><strong>{r.current_ovr} → {r.suggested_ovr} ({r.delta >= 0 ? "+" : ""}{r.delta})</strong></div><strong>{r.name}</strong></li>)}</ul>}
                  {simStats.length > 0 && <ul className="fixture-list">{simStats.slice(0, 15).map((r) => <li key={r.ea_player_id} className="fixture-item"><div className="fixture-item-top"><span>{r.team_name} · {r.apps} PJ · ≈{r.xg.toFixed(2)} xG simulado</span><strong>{r.goals}G {r.assists}A · {r.avg_rating.toFixed(2)}</strong></div><strong>{r.name}</strong></li>)}</ul>}
                  <small className="muted">Datos simulados/experimentales: no son estadísticas reales del bridge.</small>
                </>}
              </div>
            </section>
          );
        })()}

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
                m.category === "recovery_report" ||
                m.category === "sanction_alert" ||
                m.category === "match_summary" ||
                m.category === "player_talk" ||
                m.category === "clause_stay"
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
              case "sanction_alert":
                return "Sanción";
              case "match_summary":
                return "Resumen partido";
              case "player_talk":
                return "Charla";
              case "clause_stay":
                return "Cláusula";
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
                  {isManagingNationalTeam && (
                    <span
                      className="inbox-cat-pill cat-unhappy_player"
                      title="En selección nacional no se generan ofertas de fichajes de clubes"
                    >
                      Selección Nacional · Sin mercado de clubes
                    </span>
                  )}
                  <button
                    type="button"
                    onClick={handleSimulateInbox}
                    disabled={isManagingNationalTeam}
                  >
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
                                {activePromiseForPlayer.promise_type === "renewal"
                                  ? "Renovación prometida"
                                  : `+${Math.max(0, (linkedSquadPlayer ? getLiveMinutes(linkedSquadPlayer) : activePromiseForPlayer.baseline_minutes) - activePromiseForPlayer.baseline_minutes)}' / ${activePromiseForPlayer.target_delta_minutes}'`}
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
                                  if (await sendBridgeAction("loan_list", {
                                    ea_player_id: activeMsg.ea_player_id,
                                    listed: true,
                                  })) await updateInboxStatus(activeMsg.id, "accepted");
                                }}
                              >
                                Declarar cedible
                              </button>
                              <button
                                type="button"
                                className="btn-secondary"
                                onClick={async () => {
                                  if (await sendBridgeAction("transfer_list", {
                                    ea_player_id: activeMsg.ea_player_id,
                                    listed: true,
                                  })) await updateInboxStatus(activeMsg.id, "accepted");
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
                                  } catch (err) {
                                    setNoticeModal({ tone: "error", title: "No se pudo registrar la promesa", message: String(err) });
                                    return;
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

                        {activeMsg.category === "injury_report" && activeMsg.ea_player_id && (() => {
                          const payloadInjId =
                            typeof parsedPayload.injury_id === "number"
                              ? parsedPayload.injury_id
                              : null;
                          const matchedActive = playerInjuries.find(
                            (i) =>
                              i.status === "active" &&
                              ((payloadInjId && i.id === payloadInjId) ||
                                i.ea_player_id === activeMsg.ea_player_id)
                          );
                          if (!matchedActive) return null;
                          if (matchedActive.is_infiltrated) {
                            return (
                              <span
                                className="inbox-cat-pill cat-loan_offer"
                                title="Jugará el próximo partido al 100%; tras ello cumplirá su recuperación ampliada"
                              >
                                Infiltración aplicada (100% para partido)
                              </span>
                            );
                          }
                          if (matchedActive.severity === "severe") return null;
                          const extraDays =
                            matchedActive.severity === "knock"
                              ? 4
                              : matchedActive.severity === "mild"
                                ? 7
                                : 11;
                          return (
                            <button
                              type="button"
                              className="btn-danger"
                              title={`Permite jugar el próximo partido al 100%, alargando después la recuperación +${extraDays} días`}
                              onClick={async () => {
                                const cd = liveState?.career_date;
                                const d = cd ? `${cd.day}/${cd.month}/${cd.year}` : `${refYear}`;
                                try {
                                  const res = await invoke<RushRecoveryResponse>(
                                    "infiltrate_player_injury",
                                    {
                                      injuryId: matchedActive.id,
                                      inGameDate: d,
                                    }
                                  );
                                  setPlayerInjuries(res.injuries);
                                  await refreshInbox();
                                  const remActive = res.injuries.filter((x) => x.status === "active");
                                  await applyInjuryBridgeFitness(remActive, [], [
                                    { ea_player_id: matchedActive.ea_player_id, fitness: 95 },
                                  ]);
                                  setNoticeModal({
                                    tone: "success",
                                    title: "Infiltración aplicada para el partido",
                                    message: res.message,
                                  });
                                } catch (err) {
                                  setNoticeModal({
                                    tone: "warning",
                                    title: "No se pudo aplicar infiltración",
                                    message: String(err),
                                  });
                                }
                              }}
                            >
                              Infiltrar para el partido (100% · +{extraDays}d recup.)
                            </button>
                          );
                        })()}

                        {isPendingDecision &&
                          activeMsg.category === "broken_promise" &&
                          activeMsg.ea_player_id && (
                            <>
                              <button
                                type="button"
                                className="btn-danger"
                                onClick={async () => {
                                  if (await sendBridgeAction("transfer_list", {
                                    ea_player_id: activeMsg.ea_player_id,
                                    listed: true,
                                  })) await updateInboxStatus(activeMsg.id, "accepted");
                                }}
                              >
                                Declarar transferible
                              </button>
                              <button
                                type="button"
                                className="btn-secondary"
                                onClick={async () => {
                                  if (await sendBridgeAction("loan_list", {
                                    ea_player_id: activeMsg.ea_player_id,
                                    listed: true,
                                  })) await updateInboxStatus(activeMsg.id, "accepted");
                                }}
                              >
                                Declarar cedible
                              </button>
                            </>
                          )}

                        {linkedSquadPlayer &&
                          (activeMsg.category === "unhappy_player" ||
                            activeMsg.category === "broken_promise" ||
                            activeMsg.category === "renewal_request") && (
                            <>
                              {(
                                [
                                  ["motivate", "Motivar"],
                                  ["promise_minutes", "Prometer minutos"],
                                  ["contract_future", "Acordar contrato"],
                                  ["request_exit", "Hablar de su salida"],
                                  ["clause_discuss", "Hablar de su cláusula"],
                                  ["loan_discuss", "Hablar de cesión"],
                                ] as const
                              ).map(([kind, label]) => (
                                <button
                                  key={kind}
                                  type="button"
                                  className="btn-secondary"
                                  disabled={talkBusy || talkCooldownReason(linkedSquadPlayer.playerid, kind) !== null}
                                  title={talkCooldownReason(linkedSquadPlayer.playerid, kind) ?? `${label} · conversación con decisiones`}
                                  onClick={() =>
                                    handleTalkToPlayer(
                                      linkedSquadPlayer.playerid,
                                      linkedSquadPlayer.name ?? activeMsg.player_name ?? "Jugador",
                                      kind
                                    )
                                  }
                                >
                                  {label}
                                </button>
                              ))}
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

        {activeTab === "news" && (
          <section className="panel-scroll">
            <header className="squad-header">
              <div>
                <h2>Noticias</h2>
                <p className="muted">
                  Generadas desde hechos reales de tu partida: resultados, fichajes,
                  lesiones, sanciones, promesas e hitos. Sin declaraciones inventadas.
                </p>
              </div>
            </header>
            <NewsView
              items={newsItems}
              teams={teams}
              players={players}
              standings={selectStandings(cachedStandings, liveState?.standings)}
              assets={assets}
              onOpenClub={(eaTeamId, name, leagueName) =>
                void openClubProfile(eaTeamId, name, leagueName)
              }
              onOpenPlayer={(eaPlayerId, name) =>
                void openPlayerProfileByEaId(eaPlayerId, name)
              }
              onSelect={(item) => {
                if (!item.is_read) {
                  setNewsItems((prev) =>
                    prev.map((n) => (n.id === item.id ? { ...n, is_read: true } : n))
                  );
                  invoke("mark_news_read", { ids: [item.id], all: false }).catch(() => {});
                }
              }}
              onMarkAllRead={() => {
                setNewsItems((prev) => prev.map((n) => ({ ...n, is_read: true })));
                invoke("mark_news_read", { ids: null, all: true }).catch(() => {});
              }}
              onNavigate={(item) => {
                const nav = newsNavTarget(item);
                if (nav === "academy") { setSquadViewMode("academy"); setActiveTab("squad"); }
                else if (nav === "club_info") setActiveTab("club_info");
                else if (nav === "calendar") setActiveTab("calendar");
                else if (nav === "market") setActiveTab("market");
                else if (nav === "leagues") {
                  const allSt = selectStandings(cachedStandings, liveState?.standings);
                  const txt = `${item.headline} ${item.body}`.toLowerCase();
                  const matched = [...allSt]
                    .filter((lg) => lg.league_name && txt.includes(lg.league_name.toLowerCase()))
                    .sort((a, b) => b.league_name.length - a.league_name.length)[0];
                  setLeaguesViewMode("standings");
                  if (matched) {
                    const isMine =
                      matched.league_id === liveState?.user_league_id ||
                      (liveState?.user_team_id != null &&
                        matched.teams.some((t) => t.team_id === liveState.user_team_id));
                    setLeaguesScope(isMine ? "mine" : "others");
                    setStandingsLeagueId(matched.league_id);
                  }
                  setActiveTab("leagues");
                }
                else if (item.ea_player_id) {
                  void openPlayerProfileByEaId(item.ea_player_id);
                }
              }}
            />
          </section>
        )}

        {activeTab === "market" && marketViewMode === "scouting" && (
          <section className="panel-scroll">
            <header className="squad-header">
              <div>
                <h2>Fichajes · Ojeo e informes</h2>
                <p className="muted">
                  Asigna ojeadores por liga, posición, agentes libres, promesas o contratos
                  por expirar. Los informes salen de jugadores reales sincronizados y alimentan
                  tu lista de objetivos.
                </p>
                <div className="pill-select" style={{ marginTop: 8 }}>
                  <button type="button" onClick={() => setMarketViewMode("market")}>Mercado</button>
                  <button type="button" onClick={() => { refreshTransferHistory(); refreshPendingTransfers(); setMarketViewMode("history"); }}>Historial</button>
                  <button type="button" className="active">Ojeo</button>
                  <button type="button" onClick={() => setMarketViewMode("watchlist")}>Lista de interés ({watchlist.length})</button>
                </div>
              </div>
            </header>
            <ScoutingView
              inGameDate={
                liveState?.career_date
                  ? `${liveState.career_date.day}/${liveState.career_date.month}/${liveState.career_date.year}`
                  : `1/8/${refYear}`
              }
              seasonLabel={getCurrentSeasonLabel()}
              userTeamId={liveState?.user_team_id ?? null}
              referenceYear={refYear}
              leagues={leagues}
              onOpenPlayer={async (eaPlayerId, playerName) => {
                try {
                  const row = await invoke<PlayerRow | null>("get_player_by_ea_id", {
                    eaPlayerId,
                    refYear,
                  });
                  if (row) {
                    setDetailPlayer(row);
                    return;
                  }
                } catch {
                  // fallback al buscador de mercado si no está en la BD local
                }
                setSearch(playerName);
                setMarketViewMode("market");
                setActiveTab("market");
              }}
            />
          </section>
        )}

        {activeTab === "squad" && squadViewMode === "academy" && (
          <section className="panel-scroll">
            <header className="squad-header">
              <div>
                <h2>Plantilla · Academia</h2>
                <p className="muted">
                  Cantera real en EA FC 25, ojeadores juveniles e informes.
                </p>
                <div className="pill-select" style={{ marginTop: 8 }}>
                  <button type="button" onClick={() => setSquadViewMode("squad")}>Plantilla</button>
                  <button type="button" className="active">Academia</button>
                </div>
              </div>
            </header>
            <AcademyView
              inGameDate={
                liveState?.career_date
                  ? `${liveState.career_date.day}/${liveState.career_date.month}/${liveState.career_date.year}`
                  : `1/8/${refYear}`
              }
              seasonLabel={getCurrentSeasonLabel()}
              userTeamId={liveState?.user_team_id ?? null}
              userTeamName={liveState?.user_team_name ?? overview.career_name ?? "Mi Club"}
              referenceYear={refYear}
              youthAcademy={liveState?.youth_academy ?? []}
              youthScouts={liveState?.youth_scouts ?? []}
              youthMissions={liveState?.youth_missions ?? []}
              sendBridgeAction={sendBridgeAction}
            />
          </section>
        )}

        {activeTab === "squad" && squadViewMode === "squad" && (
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
                  onClick={async () => {
                    const perfPlayers = (liveState?.squad ?? []).map((pl) => ({
                      ea_player_id: pl.playerid,
                      name: pl.name ?? `Jugador #${pl.playerid}`,
                      ovr: pl.ovr ?? 65,
                      pot: pl.pot ?? pl.ovr ?? 65,
                      age: pl.age ?? 25,
                      apps: pl.apps ?? 0,
                      minutes: getLiveMinutes(pl),
                      avg_rating: pl.avg_rating ?? 0,
                      goals: pl.goals ?? 0,
                      assists: pl.assists ?? 0,
                      clean_sheets: pl.clean_sheets ?? 0,
                      is_goalkeeper_or_defender: ["POR", "DFC", "LD", "LI", "CAD", "CAI"].includes(
                        posIdToLabel(pl.position_id)
                      ),
                    }));
                    const res = await invoke<PerformanceOvrResult[]>("preview_performance_ovr", {
                      players: perfPlayers,
                    });
                    setDynamicOvrRows(res);
                    setDynamicOvrSelected(
                      new Set(res.filter((r) => r.delta !== 0).map((r) => r.ea_player_id))
                    );
                    setDynamicOvrOpen(true);
                  }}
                  disabled={!liveState?.in_cm || orderedSquad.length === 0}
                  title="Evalúa y aplica subidas/bajadas de OVR por rendimiento real (superando el POT estático)"
                >
                  Overall Dinámico
                </button>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={handleAutoAssignJerseys125}
                  disabled={!liveState?.in_cm || orderedSquad.length === 0}
                  title="Dorsales 1–25: 1, 13 y 25 para porteros; campo 2–25 sin 1 ni 13"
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
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => setSquadViewMode("academy")}
                  title="Cantera real de EA FC 25 dentro de Plantilla"
                >
                  Academia
                </button>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => {
                    const list = (liveState?.squad ?? []).map((p) => ({
                      ea_player_id: p.playerid,
                      ea_team_id: liveState?.user_team_id ?? 0,
                      is_gk: p.position_id === 0,
                    }));
                    sendBridgeAction("capture_faces", { players: list });
                  }}
                  disabled={!liveState?.in_cm || (liveState?.squad.length ?? 0) === 0}
                  title="Capturar los renders 3D de todos los futbolistas de la plantilla en EA FC 25"
                >
                  Cargar caras ({liveState?.squad.length ?? 0})
                </button>
                <button type="button" onClick={() => sendBridgeAction("sync_state")}>
                  Refrescar plantilla
                </button>
              </div>
            </header>

            {/* Pizarra + stats en el mismo encuadre (>=1200px dos columnas) */}
            <div className="squad-layout">
              <div className="squad-pitch-column">
                <TacticalPitch
                  formation={formation}
                  slots={FORMATIONS[formation] ?? FORMATIONS["4-3-3"]}
                  players={orderedSquad}
                  assets={assets}
                  storageKey={`${teamStorageKey ?? "touchline"}_tactical_idea`}
                  onPlayerClick={openSquadPlayerProfile}
                />
              </div>
              <div className="squad-stats-column">
            {showInfirmary && (
              <div className="card" style={{ marginBottom: 12 }}>
                <div className="squad-toolbar" style={{ marginBottom: 8 }}>
                  <div>
                    <h3 style={{ margin: 0 }}>Enfermería del Club ({activeInjuriesMap.size} incidencias activas)</h3>
                    <small className="muted">
                      Las molestias ("tocado") reducen la forma a 55–70%; las lesiones graves fijan la forma en 5 y se restauran a 95 al recibir el alta.
                    </small>
                  </div>
                </div>
                {playerInjuries.filter((i) => i.status === "active" && getRemainingInjuryDays(i) > 0).length === 0 ? (
                  <p className="muted" style={{ margin: 0, fontSize: "0.86rem" }}>
                    No hay jugadores lesionados actualmente. Pulsa <strong>Simular parte médico</strong> o avanza días/partidos en EA FC 25.
                  </p>
                ) : (
                  <div className="cards-grid" style={{ gap: 8 }}>
                    {playerInjuries
                      .filter((i) => i.status === "active" && getRemainingInjuryDays(i) > 0)
                      .map((inj) => {
                        const remDays = getRemainingInjuryDays(inj);
                        return (
                        <div
                          key={inj.id}
                          className="inbox-terms-box"
                          style={{ alignItems: "center", justifyContent: "space-between", flexWrap: "wrap" }}
                        >
                          <div>
                            <div className="team-cell" style={{ gap: 8 }}>
                              <span
                                className={`inbox-cat-pill ${
                                  inj.is_infiltrated
                                    ? "cat-promise_kept"
                                    : inj.severity === "severe"
                                      ? "cat-broken_promise"
                                      : inj.severity === "knock"
                                        ? "cat-loan_offer"
                                        : "cat-unhappy_player"
                                }`}
                              >
                                {inj.is_infiltrated
                                  ? "Infiltrado (100% partido)"
                                  : inj.severity === "knock"
                                    ? `Tocado (~${inj.fitness_impact}% forma)`
                                    : inj.severity === "mild"
                                      ? "Leve"
                                      : inj.severity === "moderate"
                                        ? "Moderada"
                                        : "Grave"}{" "}
                                · {remDays}d restantes
                              </span>
                              <strong>{inj.player_name}</strong>
                            </div>
                            <small className="muted">
                              {inj.injury_name} · Causa: {inj.cause} · Duración: {inj.duration_days}d · Alta prevista: <strong>{inj.expected_return_date}</strong>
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
                                const remainingActive = updated.filter(
                                  (x) => x.status === "active" && x.ea_player_id !== inj.ea_player_id
                                );
                                await applyInjuryBridgeFitness(remainingActive, [inj.ea_player_id]);
                              }}
                            >
                              Dar alta
                            </button>
                            {!inj.is_infiltrated && inj.severity !== "severe" && (
                              <button
                                type="button"
                                className="btn-danger"
                                title="Juega el próximo partido al 100% de forma, pero su recuperación posterior se alargará"
                                onClick={async () => {
                                  const cd = liveState?.career_date;
                                  const d = cd ? `${cd.day}/${cd.month}/${cd.year}` : `${refYear}`;
                                  try {
                                    const res = await invoke<RushRecoveryResponse>(
                                      "infiltrate_player_injury",
                                      {
                                        injuryId: inj.id,
                                        inGameDate: d,
                                      }
                                    );
                                    setPlayerInjuries(res.injuries);
                                    await refreshInbox();
                                    const remainingActive = res.injuries.filter(
                                      (x) => x.status === "active"
                                    );
                                    await applyInjuryBridgeFitness(remainingActive, [], [
                                      { ea_player_id: inj.ea_player_id, fitness: 95 },
                                    ]);
                                    setNoticeModal({
                                      tone: "success",
                                      title: "Infiltración aplicada",
                                      message: res.message,
                                    });
                                  } catch (err) {
                                    setNoticeModal({
                                      tone: "warning",
                                      title: "No se pudo infiltrar",
                                      message: String(err),
                                    });
                                  }
                                }}
                              >
                                Infiltrar (100% · +{inj.severity === "knock" ? 4 : inj.severity === "mild" ? 7 : 11}d)
                              </button>
                            )}
                          </div>
                        </div>
                        );
                      })}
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
                        { key: "condition", label: "Forma" },
                        { key: "morale", label: "Moral" },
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
                    const scopedStats = getClubScopedStats(p);
                    const minPlayed = scopedStats.minutes;
                    const xg = `${typeof p.xg === "number" ? "" : "≈"}${scopedStats.xg.toFixed(2)}`;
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
                            {activeInjuriesMap.has(p.playerid) && (
                              <span
                                title={`Lesionado: ${activeInjuriesMap.get(p.playerid)?.injury_name ?? "Baja médica"}`}
                                style={{
                                  display: "inline-flex",
                                  alignItems: "center",
                                  justifyContent: "center",
                                  width: 15,
                                  height: 15,
                                  borderRadius: 3,
                                  background: "rgba(239, 68, 68, 0.18)",
                                  border: "1px solid rgba(239, 68, 68, 0.55)",
                                  color: "#ef4444",
                                  fontSize: "0.72rem",
                                  fontWeight: 900,
                                  lineHeight: 1,
                                  flexShrink: 0,
                                }}
                              >
                                +
                              </span>
                            )}
                            {p.game_suspended && (
                              <span
                                className="card-rect is-red"
                                style={{ flexShrink: 0 }}
                                title={[
                                  "Sancionado",
                                  p.game_suspension_comp || null,
                                  p.game_suspension_games
                                    ? `(${p.game_suspension_games} partido${p.game_suspension_games > 1 ? "s" : ""})`
                                    : null,
                                ]
                                  .filter(Boolean)
                                  .join(" · ")}
                              />
                            )}
                            {flag && <img src={flag} alt="" className="flag-icon" />}
                          </div>
                        </td>
                        <td>
                          <span className={`pos-pill pos-${line}`}>{posLabel}</span>
                        </td>
                        <td className="num">{p.ovr ?? "—"}</td>
                        <td className="num pot">{p.pot ?? "—"}</td>
                        <td className="num">{scopedStats.apps}</td>
                        <td className="num muted">{minPlayed}&apos;</td>
                        <td className="num">{scopedStats.goals}</td>
                        <td className="num">{scopedStats.assists}</td>
                        <td className="num">{xg}</td>
                        <td className="num">
                          {formatMatchRating(scopedStats.avgRating)}
                        </td>
                        <td className="num muted">
                          {scopedStats.yellowCards}/{scopedStats.redCards}
                        </td>
                        <td className="num muted">
                          {p.wage && p.wage > 0 ? formatMoney(p.wage) : "—"}
                        </td>
                        <td className="num muted">{p.contract_until ?? "—"}</td>
                        <td>
                          {(() => {
                            const condition = estimatePlayerCondition(p, activeInjuriesMap.get(p.playerid));
                            return (
                              <span className={`fm-condition tone-${condition.tone}`} title={condition.detail}>
                                <strong>{condition.score}%</strong><small>{condition.label}</small>
                              </span>
                            );
                          })()}
                        </td>
                        <td>
                          {(() => {
                            const eff = effectiveMorale(p, talkDeltas);
                            const moraleInfo =
                              eff.score !== null ? moraleBadge(eff.score) : normalizeMoraleValue(p.morale?.morale, 72);
                            return (
                              <span
                                className={`morale-pill ${moraleInfo.tone}`}
                                title={
                                  Math.abs(eff.talkBonus) >= 0.5
                                    ? `Moral efectiva Touchline ≈${Math.round(eff.score ?? 0)} (charlas ${eff.talkBonus >= 0 ? "+" : ""}${eff.talkBonus.toFixed(1)}, estimada)`
                                    : "Moral viva EA"
                                }
                              >
                                {moraleInfo.label}
                                {eff.score !== null ? ` ≈${Math.round(eff.score)}` : ""}
                              </span>
                            );
                          })()}
                        </td>
                        <td>
                          <div className="status-pills">
                            {(() => {
                              const inj = activeInjuriesMap.get(p.playerid);
                              const pt = pendingTransferByPid.get(p.playerid);
                              const effStatus = effectiveMorale(p, talkDeltas);
                              const moraleInfo =
                                effStatus.score !== null
                                  ? moraleBadge(effStatus.score)
                                  : normalizeMoraleValue(p.morale?.morale, 72);
                              return (
                                <>
                                  {!inj && !pt && !p.transfer_listed && !p.loan_listed && (
                                    <span className={`morale-pill ${moraleInfo.tone}`} style={{ fontSize: "0.7rem", padding: "2px 6px" }}>
                                      {moraleInfo.label}
                                    </span>
                                  )}
                                  {inj && (
                                    <span
                                      className="inbox-cat-pill cat-broken_promise"
                                      style={
                                        inj.is_infiltrated
                                          ? {
                                              background: "rgba(74, 222, 128, 0.15)",
                                              borderColor: "rgba(74, 222, 128, 0.4)",
                                              color: "#4ade80",
                                            }
                                          : inj.severity === "knock"
                                            ? {
                                                background: "rgba(245, 158, 11, 0.16)",
                                                borderColor: "rgba(245, 158, 11, 0.45)",
                                                color: "#fbbf24",
                                              }
                                            : undefined
                                      }
                                      title={`${inj.injury_name} · Alta: ${inj.expected_return_date}`}
                                    >
                                      {inj.is_infiltrated
                                        ? "Infiltrado 100%"
                                        : inj.severity === "knock"
                                          ? `Tocado ~${inj.fitness_impact}%`
                                          : `Lesionado (${inj.remaining_days}d)`}
                                    </span>
                                  )}
                                  {p.game_suspended && (
                                    <span
                                      className="squad-status-pill"
                                      style={{
                                        background: "rgba(239, 68, 68, 0.18)",
                                        borderColor: "rgba(239, 68, 68, 0.55)",
                                        color: "#f87171",
                                        display: "inline-flex",
                                        alignItems: "center",
                                        gap: 4,
                                      }}
                                      title={[
                                        "Sancionado en EA FC 25",
                                        p.game_suspension_comp || null,
                                        p.game_suspension_games
                                          ? `(${p.game_suspension_games} partido${p.game_suspension_games > 1 ? "s" : ""})`
                                          : null,
                                      ]
                                        .filter(Boolean)
                                        .join(" · ")}
                                    >
                                      <span className="card-rect is-red" style={{ width: 7, height: 10 }} />
                                      {p.game_suspension_games
                                        ? `Sancionado (${p.game_suspension_games}p)`
                                        : "Sancionado"}
                                    </span>
                                  )}
                                  {pt && (
                                    <span
                                      className="squad-status-pill"
                                      style={{
                                        background: "rgba(245, 158, 11, 0.16)",
                                        borderColor: "rgba(245, 158, 11, 0.45)",
                                        color: "#fbbf24",
                                      }}
                                      title={`Acuerdo cerrado → ${pt.to_team_name} (efectivo el ${pt.effective_date})`}
                                    >
                                      Acordado {pt.effective_date}
                                    </span>
                                  )}
                                  {p.transfer_listed && (
                                    <span className="tag tag-transfer">Transferible</span>
                                  )}
                                  {p.loan_listed && <span className="tag tag-loan">Cedible</span>}
                                </>
                              );
                            })()}
                          </div>
                        </td>
                      </tr>
                    );
                  })}
                  {orderedSquad.length === 0 && (
                    <tr>
                      <td colSpan={18} className="muted">
                        Carga tu Modo Carrera en EA FC 25 y pulsa "Sincronizar FC 25".
                      </td>
                    </tr>
                  )}
                </tbody>
              </table>
            </div>
              </div>
            </div>
          </>
        )}

        {activeTab === "market" && marketViewMode === "history" && (() => {
          const seasons = Array.from(new Set(transferHistory.map((t) => t.season_label)));
          const currentSeasonLabel = getCurrentSeasonLabel();
          const selectedSeason =
            transferHistorySeason === "__current__" ? currentSeasonLabel : transferHistorySeason;
          const bySeason = transferHistory.filter(
            (t) => !selectedSeason || t.season_label === selectedSeason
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
                  <h2>Fichajes · {transferHistorySeason === "__current__" ? `Actividad ${currentSeasonLabel}` : "Historial"}</h2>
                  <small className="muted">
                    Por defecto se muestra solo la temporada actual. El histórico completo sigue disponible en el selector; el recorrido de cada jugador está en su ficha.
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
                      Historial ({transferHistory.length}
                      {pendingTransfers.length > 0 ? ` · ${pendingTransfers.length} acord.` : ""})
                    </button>
                    <button type="button" onClick={() => setMarketViewMode("scouting")}>
                      Ojeo
                    </button>
                    <button type="button" onClick={() => setMarketViewMode("watchlist")}>
                      Lista de interés ({watchlist.length})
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
                    <option value="__current__">Temporada actual ({currentSeasonLabel})</option>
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

              {pendingTransfers.length > 0 && (
                <div
                  className="card"
                  style={{
                    borderColor: "rgba(245, 158, 11, 0.4)",
                    background: "rgba(245, 158, 11, 0.06)",
                  }}
                >
                  <div className="squad-toolbar" style={{ marginBottom: 10 }}>
                    <div>
                      <h3 style={{ margin: 0, color: "#fbbf24" }}>
                        Acuerdos cerrados para el próximo mercado ({pendingTransfers.length})
                      </h3>
                      <small className="muted">
                        Se ejecutarán automáticamente en EA FC 25 cuando el calendario alcance su fecha de apertura de ventana.
                      </small>
                    </div>
                  </div>
                  <div className="table-wrap">
                    <table className="compact-table">
                      <thead>
                        <tr>
                          <th>Ventana efectiva</th>
                          <th>Operación</th>
                          <th>Jugador</th>
                          <th>Origen</th>
                          <th>Destino</th>
                          <th className="num">Importe / Condiciones</th>
                          <th></th>
                        </tr>
                      </thead>
                      <tbody>
                        {pendingTransfers.map((pt) => {
                          const tl = typeLabel(pt.transfer_type);
                          return (
                            <tr key={pt.id}>
                              <td>
                                <strong style={{ color: "#fbbf24" }}>{pt.effective_date}</strong>
                                <div className="muted" style={{ fontSize: "0.75rem" }}>
                                  Acordado: {pt.agreed_date}
                                </div>
                              </td>
                              <td>
                                <span className={`inbox-cat-pill ${tl.cls}`}>{tl.text}</span>
                              </td>
                              <td>
                                <button
                                  type="button"
                                  className="entity-link"
                                  style={{ fontWeight: 700 }}
                                  onClick={() =>
                                    void openPlayerProfileByEaId(pt.ea_player_id, pt.player_name)
                                  }
                                >
                                  {pt.player_name}
                                </button>
                              </td>
                              <td>
                                <button
                                  type="button"
                                  className="team-cell entity-link"
                                  onClick={() =>
                                    pt.from_team_id &&
                                    void openClubProfile(pt.from_team_id, pt.from_team_name)
                                  }
                                >
                                  {getCrestUrl(assets, pt.from_team_id) && (
                                    <img
                                      src={getCrestUrl(assets, pt.from_team_id)!}
                                      alt=""
                                      className="club-crest-xs"
                                    />
                                  )}
                                  <span>{pt.from_team_name || "—"}</span>
                                </button>
                              </td>
                              <td>
                                <button
                                  type="button"
                                  className="team-cell entity-link"
                                  onClick={() =>
                                    pt.to_team_id &&
                                    void openClubProfile(pt.to_team_id, pt.to_team_name)
                                  }
                                >
                                  {getCrestUrl(assets, pt.to_team_id) && (
                                    <img
                                      src={getCrestUrl(assets, pt.to_team_id)!}
                                      alt=""
                                      className="club-crest-xs"
                                    />
                                  )}
                                  <span>{pt.to_team_name || "—"}</span>
                                </button>
                              </td>
                              <td className="num">
                                {pt.fee > 0 ? (
                                  <strong>{formatMoney(pt.fee)}</strong>
                                ) : (
                                  <span className="muted">Cesión</span>
                                )}
                                {pt.notes && (
                                  <div className="muted" style={{ fontSize: "0.74rem" }}>
                                    {pt.notes}
                                  </div>
                                )}
                              </td>
                              <td className="num">
                                <button
                                  type="button"
                                  className="btn-secondary"
                                  style={{ padding: "4px 8px", fontSize: "0.75rem" }}
                                  onClick={async () => {
                                    try {
                                      const updated = await invoke<PendingTransferRow[]>(
                                        "cancel_pending_transfer",
                                        { id: pt.id }
                                      );
                                      setPendingTransfers(updated);
                                    } catch {
                                      // ignore
                                    }
                                  }}
                                >
                                  Cancelar
                                </button>
                              </td>
                            </tr>
                          );
                        })}
                      </tbody>
                    </table>
                  </div>
                </div>
              )}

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
                              <button
                                type="button"
                                className="entity-link"
                                style={{ fontWeight: 700 }}
                                onClick={() =>
                                  void openPlayerProfileByEaId(t.ea_player_id, t.player_name)
                                }
                              >
                                {t.player_name}
                              </button>
                            </td>
                            <td>
                              <button
                                type="button"
                                className="team-cell entity-link"
                                onClick={() =>
                                  t.from_team_id &&
                                  void openClubProfile(t.from_team_id, t.from_team_name)
                                }
                              >
                                {getCrestUrl(assets, t.from_team_id) && (
                                  <img
                                    src={getCrestUrl(assets, t.from_team_id)!}
                                    alt=""
                                    className="club-crest-xs"
                                  />
                                )}
                                <span>{t.from_team_name || "Agente libre"}</span>
                              </button>
                            </td>
                            <td>
                              <button
                                type="button"
                                className="team-cell entity-link"
                                onClick={() =>
                                  t.to_team_id &&
                                  void openClubProfile(t.to_team_id, t.to_team_name)
                                }
                              >
                                {getCrestUrl(assets, t.to_team_id) && (
                                  <img
                                    src={getCrestUrl(assets, t.to_team_id)!}
                                    alt=""
                                    className="club-crest-xs"
                                  />
                                )}
                                <span>{t.to_team_name || "Agente libre"}</span>
                              </button>
                            </td>
                            <td className="num">
                              {t.fee > 0 ? (
                                <strong
                                  style={{
                                    color:
                                      t.transfer_type === "sale"
                                        ? "#4ade80"
                                        : t.transfer_type === "signing"
                                          ? "#f87171"
                                          : "#f8fafc",
                                  }}
                                >
                                  {t.transfer_type === "sale"
                                    ? "+"
                                    : t.transfer_type === "signing"
                                      ? "-"
                                      : ""}
                                  {formatMoney(t.fee)}
                                </strong>
                              ) : t.transfer_type === "free" || t.transfer_type === "release" ? (
                                <span className="muted">Libre</span>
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

        {activeTab === "market" && marketViewMode === "watchlist" && (
          <section className="panel-scroll">
            <header className="section-head">
              <div>
                <h2>Fichajes · Lista de interés</h2>
                <small className="muted">
                  Jugadores guardados para seguir y fichar más adelante en esta carrera.
                </small>
              </div>
              <div className="pill-select">
                <button type="button" onClick={() => setMarketViewMode("market")}>Mercado</button>
                <button
                  type="button"
                  onClick={() => {
                    refreshTransferHistory();
                    refreshPendingTransfers();
                    setMarketViewMode("history");
                  }}
                >
                  Historial ({transferHistory.length}
                  {pendingTransfers.length > 0 ? ` · ${pendingTransfers.length} acord.` : ""})
                </button>
                <button type="button" onClick={() => setMarketViewMode("scouting")}>Ojeo</button>
                <button type="button" className="active">
                  Lista de interés ({watchlist.length})
                </button>
              </div>
            </header>

            {watchlist.length === 0 ? (
              <div className="card">
                <p className="muted" style={{ margin: 0 }}>
                  Tu lista de interés está vacía. Abre la ficha de cualquier futbolista y pulsa{" "}
                  <strong>☆ Añadir a lista de interés</strong>.
                </p>
              </div>
            ) : (
              <div className="table-wrap">
                <table className="compact-table">
                  <thead>
                    <tr>
                      <th>Jugador</th>
                      <th>Club</th>
                      <th>Pos</th>
                      <th className="num">OVR</th>
                      <th className="num">POT</th>
                      <th className="num">Edad</th>
                      <th className="num">Valor</th>
                      <th className="num">Contrato</th>
                      <th style={{ width: 160 }}>Acciones</th>
                    </tr>
                  </thead>
                  <tbody>
                    {watchlist.map((w) => {
                      const face = getFaceUrl(assets, w.ea_player_id);
                      return (
                        <tr key={w.ea_player_id}>
                          <td>
                            <button
                              type="button"
                              className="team-cell entity-link"
                              onClick={() => void openPlayerProfileByEaId(w.ea_player_id)}
                            >
                              {face && <img src={face} alt="" className="avatar-xs" />}
                              <strong>{w.full_name}</strong>
                            </button>
                          </td>
                          <td className="muted">{w.team_name}</td>
                          <td>{w.position || "—"}</td>
                          <td className="num"><strong>{w.ovr}</strong></td>
                          <td className="num pot">{w.pot}</td>
                          <td className="num">{w.age ?? "—"}</td>
                          <td className="num">{w.market_value > 0 ? formatMoney(w.market_value) : "—"}</td>
                          <td className="num">{w.contract_until ?? "—"}</td>
                          <td>
                            <div style={{ display: "flex", gap: 6 }}>
                              <button
                                type="button"
                                className="btn-tiny"
                                onClick={() => void openPlayerProfileByEaId(w.ea_player_id)}
                              >
                                Ver
                              </button>
                              <button
                                type="button"
                                className="btn-tiny"
                                onClick={() => {
                                  setWatchlist((prev) => {
                                    const next = prev.filter((x) => x.ea_player_id !== w.ea_player_id);
                                    void saveCareerPref("watchlist_players", JSON.stringify(next));
                                    return next;
                                  });
                                }}
                              >
                                Quitar
                              </button>
                            </div>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            )}
          </section>
        )}

        {activeTab === "market" && marketViewMode === "market" && (
          <div className="market-split">
            <div className="market-main">
              <header className="section-head">
                <div>
                  <h2>HUB de Fichajes</h2>
                  <small className="muted">
                    Clic en un jugador para ver su ficha completa de atributos ·{" "}
                    <strong>Clic derecho</strong> para fichar, pedir cesión o añadir a lista de interés.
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
                        refreshPendingTransfers();
                        setMarketViewMode("history");
                      }}
                    >
                      Historial ({transferHistory.length}
                      {pendingTransfers.length > 0 ? ` · ${pendingTransfers.length} acord.` : ""})
                    </button>
                    <button type="button" onClick={() => setMarketViewMode("scouting")}>
                      Ojeo
                    </button>
                    <button type="button" onClick={() => setMarketViewMode("watchlist")}>
                      Lista de interés ({watchlist.length})
                    </button>
                  </div>
                  <span className="badge">{players.length >= 150 ? "primeros 150 resultados" : `${players.length} resultados`}</span>
                </div>
              </header>

              {isManagingNationalTeam && (
                <div
                  className="card"
                  style={{
                    marginBottom: 12,
                    borderColor: "rgba(245, 158, 11, 0.45)",
                    background: "rgba(245, 158, 11, 0.08)",
                  }}
                >
                  <strong style={{ color: "#fbbf24" }}>
                    Modo Selección Nacional ({liveState?.user_team_name})
                  </strong>
                  <p className="muted" style={{ margin: "4px 0 0", fontSize: "0.85rem" }}>
                    Puedes dirigir la selección, organizar la convocatoria y disputar partidos, pero las selecciones nacionales no realizan fichajes ni cesiones.
                  </p>
                </div>
              )}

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
                              {p.ea_player_id &&
                                watchlist.some((w) => w.ea_player_id === p.ea_player_id) && (
                                  <span
                                    title="En lista de interés"
                                    style={{ color: "#facc15", fontSize: "0.82rem", flexShrink: 0 }}
                                  >
                                    ★
                                  </span>
                                )}
                              {flag && <img src={flag} alt="" className="flag-icon" />}
                            </div>
                          </td>
                          <td>
                            <button
                              type="button"
                              className="team-cell compact-cell entity-link"
                              onClick={(e) => {
                                e.stopPropagation();
                                if (p.ea_team_id) void openClubProfile(p.ea_team_id, p.team_name);
                              }}
                            >
                              {crest && <img src={crest} alt="" className="club-crest-xs" />}
                              <span className="ellipsis">{p.team_name}</span>
                            </button>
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

                  <div className="cal-footer-bar">
                    <div className="cal-legend-row">
                      <strong>Leyenda:</strong>
                      <span>
                        <i className="cal-legend-dot" style={{ background: "#10b981" }} />
                        {userLeagueName ?? "Liga"}
                      </span>
                      <span>
                        <i className="cal-legend-dot" style={{ background: "#38bdf8" }} />
                        Europa
                      </span>
                      <span>
                        <i className="cal-legend-dot" style={{ background: "#f59e0b" }} />
                        Copa
                      </span>
                      <span>
                        <i className="cal-legend-dot" style={{ background: "#a855f7" }} />
                        Supercopa
                      </span>
                    </div>
                    <div className="cal-legend-row">
                      <strong>Fechas clave de mercado:</strong>
                      <span>Verano: 15 Jun – 31 Ago (Deadline 24h)</span>
                      <span>·</span>
                      <span>Invierno: 1 Ene – 31 Ene (Deadline 24h)</span>
                    </div>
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
          const allLiveLeagues = (selectStandings(cachedStandings, liveState?.standings)).filter(
            (l) => (l.is_women ? 1 : 0) === genderMode
          );
          const userTid = liveState?.user_team_id ?? 0;
          const userLid =
            liveState?.user_league_id && liveState.user_league_id > 0
              ? liveState.user_league_id
              : (allLiveLeagues.find(
                  (l) =>
                    ![223, 224, 226, 90226, 90055, 90056].includes(l.league_id) &&
                    userTid > 0 &&
                    l.teams.some((t) => t.team_id === userTid)
                )?.league_id ?? 0);
          const userTeamNameLow = (liveState?.user_team_name ?? "").toLowerCase();
          const isMyComp = (l: LiveLeagueStanding) =>
            (userLid > 0 && l.league_id === userLid) ||
            (userTid > 0 && l.teams.some((t) => t.team_id === userTid)) ||
            (userTid > 0 &&
              (l.fixtures ?? []).some(
                (fx) =>
                  fx.home_team_id === userTid ||
                  fx.away_team_id === userTid ||
                  (userTeamNameLow &&
                    (fx.home_name.toLowerCase() === userTeamNameLow ||
                      fx.away_name.toLowerCase() === userTeamNameLow))
              )) ||
            ((userLid === 53 || userLid === 54) && (l.league_id === 90055 || l.league_id === 90056));
          const hasMergedCopaDelRey = allLiveLeagues.some((l) => l.league_id === 90055);
          const hasMergedSupercopa = allLiveLeagues.some((l) => l.league_id === 90056);
          const visibleLiveLeagues = allLiveLeagues
            .filter((l) => !(hasMergedCopaDelRey && l.league_id === 208))
            .filter((l) => !(hasMergedSupercopa && l.league_id === 225))
            .map((l) =>
              l.league_id === 226 && l.league_name.trim().toUpperCase() === "UECL"
                ? { ...l, league_name: "UEFA Conference League" }
                : l
            );
          const myLeagues = visibleLiveLeagues.filter(isMyComp);
          const LEAGUE_NATION_BY_COUNTRY: Record<string, number> = {
            "España": 45, "Spain": 45,
            "Inglaterra": 14, "England": 14, "Reino Unido": 14,
            "Alemania": 21, "Germany": 21,
            "Italia": 27, "Italy": 27,
            "Francia": 18, "France": 18,
            "Portugal": 38,
            "Países Bajos": 34, "Netherlands": 34, "Holanda": 34,
            "Bélgica": 7, "Belgium": 7,
            "Turquía": 48, "Turkey": 48, "Türkiye": 48,
            "Escocia": 42, "Scotland": 42,
            "Dinamarca": 13, "Denmark": 13,
            "Suiza": 47, "Switzerland": 47,
            "Austria": 4,
            "Argentina": 52,
            "Estados Unidos": 95, "USA": 95, "United States": 95,
            "Arabia Saudí": 183, "Arabia Saudita": 183, "Saudi Arabia": 183,
            "Noruega": 36, "Norway": 36,
            "Suecia": 46, "Sweden": 46,
            "Polonia": 37, "Poland": 37,
            "Irlanda": 25, "Ireland": 25,
            "Australia": 195,
            "India": 159,
            "Corea del Sur": 167, "Korea Republic": 167,
            "China": 155,
            "Rumanía": 39, "Romania": 39,
          };
          const LEAGUE_NATION_BY_ID: Record<number, number> = {
            53: 45, 54: 45, 90055: 45, 90056: 45,
            13: 14, 14: 14, 60: 14, 61: 14,
            19: 21, 20: 21, 2076: 21,
            31: 27, 32: 27, 16: 18, 17: 18,
            308: 38, 10: 34, 4: 7, 68: 48, 50: 42, 1: 13, 189: 47, 80: 4,
            353: 52, 39: 95, 350: 183, 41: 36, 56: 46, 66: 37, 65: 25, 351: 195, 2149: 159,
            83: 167, 2012: 155, 330: 39,
          };
          const getLeagueNationId = (lid: number, lname: string): number | null => {
            if (LEAGUE_NATION_BY_ID[lid]) return LEAGUE_NATION_BY_ID[lid];
            const dbLg = leagues.find((x) => x.id === lid || x.name === lname);
            if (dbLg?.country && LEAGUE_NATION_BY_COUNTRY[dbLg.country]) {
              return LEAGUE_NATION_BY_COUNTRY[dbLg.country];
            }
            return null;
          };
          const renderLeagueIcon = (lid: number, lname: string) => {
            const nid = getLeagueNationId(lid, lname);
            const flagUrl = nid ? getFlagUrl(assets, nid) : null;
            if (flagUrl) {
              return <img src={flagUrl} alt="" className="flag-icon" />;
            }
            if (lid === 223 || lid === 224 || lid === 226 || lid === 90226 || /champions|europa|conference|uecl|uefa super/i.test(lname)) {
              return <span className="badge-soft" style={{ fontSize: "0.68rem", padding: "1px 5px" }}>UEFA</span>;
            }
            return null;
          };

          type OtherCompCat = "leagues" | "cups" | "supercups" | "intercontinental" | "uefa_supercup";
          const classifyOtherComp = (l: LiveLeagueStanding): OtherCompCat => {
            const low = l.league_name.toLowerCase();
            if (low.includes("uefa super") || low.includes("supercopa de europa")) {
              return "uefa_supercup";
            }
            if (
              matchesEuroComp(l.league_id, l.league_name) ||
              low.includes("libertadores") ||
              low.includes("sudamericana")
            ) {
              return "intercontinental";
            }
            if (
              low.includes("supercopa") ||
              low.includes("supercup") ||
              low.includes("super cup") ||
              low.includes("community shield") ||
              low.includes("trophée des champions") ||
              low.includes("supercoppa")
            ) {
              return "supercups";
            }
            if (
              low.includes("copa") ||
              low.includes("cup") ||
              low.includes("pokal") ||
              low.includes("coupe") ||
              low.includes("coppa") ||
              low.includes("taça") ||
              low.includes("beker")
            ) {
              return "cups";
            }
            return "leagues";
          };
          function matchesEuroComp(lid: number, lname: string): boolean {
            if (lid === 223 || lid === 224 || lid === 225) return true;
            return /champions league|europa league|conference league/i.test(lname);
          }

          const LEAGUE_PRIORITY: Record<number, number> = {
            223: 1, 224: 2, 225: 3,
            53: 10, 13: 11, 19: 12, 31: 13, 16: 14,
            308: 20, 10: 21, 54: 22, 14: 23, 4: 24, 68: 25, 50: 26, 1: 27, 189: 28, 80: 29,
            353: 35, 39: 36, 350: 37, 41: 38, 56: 39, 66: 40,
          };
          const otherLeagues = visibleLiveLeagues
            .filter((l) => !isMyComp(l))
            .sort((a, b) => {
              const pa = LEAGUE_PRIORITY[a.league_id] ?? 999;
              const pb = LEAGUE_PRIORITY[b.league_id] ?? 999;
              if (pa !== pb) return pa - pb;
              return a.league_name.localeCompare(b.league_name, "es");
            });
          const otherByCat: Record<OtherCompCat, LiveLeagueStanding[]> = {
            leagues: otherLeagues.filter((l) => classifyOtherComp(l) === "leagues"),
            cups: otherLeagues.filter((l) => classifyOtherComp(l) === "cups"),
            supercups: otherLeagues.filter((l) => classifyOtherComp(l) === "supercups"),
            intercontinental: otherLeagues.filter((l) => classifyOtherComp(l) === "intercontinental"),
            uefa_supercup: otherLeagues.filter((l) => classifyOtherComp(l) === "uefa_supercup"),
          };
          const liveLeagues =
            leaguesScope === "mine"
              ? myLeagues.length > 0
                ? myLeagues
                : allLiveLeagues
              : otherByCat[otherCompsSection];
          const sourceLeagues =
            leaguesViewMode === "history"
              ? historyStandings.filter((l) => (l.is_women ? 1 : 0) === genderMode)
              : liveLeagues;
          const activeStandingBase =
            sourceLeagues.find((l) => l.league_id === standingsLeagueId) ??
            sourceLeagues.find((l) => l.league_id === liveState?.user_league_id) ??
            sourceLeagues[0] ??
            null;
          const curSeasonLabel = getCurrentSeasonLabel();
          const activeCompSeason =
            leaguesViewMode === "history"
              ? selectedHistorySeason || curSeasonLabel
              : compSeason || curSeasonLabel;
          const compSeasonOptions = Array.from(
            new Set([
              curSeasonLabel,
              ...historySeasons,
              ...leagueChampions.map((c) => c.season_label),
            ])
          )
            .filter(Boolean)
            .sort((a, b) => b.localeCompare(a));
          const activeStanding =
            leaguesViewMode === "standings" &&
            activeStandingBase &&
            activeCompSeason !== curSeasonLabel
              ? historyStandings.find(
                  (h) => h.league_id === activeStandingBase.league_id
                ) ?? {
                  ...activeStandingBase,
                  teams: [],
                  fixtures: [],
                  leaders: {
                    scorers: [],
                    assisters: [],
                    clean_sheets: [],
                    yellows: [],
                    reds: [],
                    ratings: [],
                  },
                }
              : activeStandingBase;
          const seasonChampion = activeStanding
            ? leagueChampions.find((c) => c.season_label === activeCompSeason) ?? null
            : null;
          const renderSeasonPager = () => {
            const idx = compSeasonOptions.indexOf(activeCompSeason);
            const hasPrev = idx >= 0 && idx < compSeasonOptions.length - 1;
            const hasNext = idx > 0;
            const goToSeason = async (s: string) => {
              if (!s) return;
              if (leaguesViewMode === "history") {
                setSelectedHistorySeason(s);
                await refreshStandingsHistory(s);
              } else {
                setCompSeason(s === curSeasonLabel ? "" : s);
                if (s !== curSeasonLabel) {
                  await refreshStandingsHistory(s);
                }
              }
            };
            return (
              <div
                style={{
                  display: "inline-flex",
                  alignItems: "center",
                  gap: 4,
                  background: "rgba(15, 23, 42, 0.55)",
                  border: "1px solid var(--border)",
                  borderRadius: 8,
                  padding: "2px 6px",
                }}
              >
                <button
                  type="button"
                  className="btn-link"
                  title="Temporada anterior"
                  disabled={!hasPrev}
                  style={{
                    padding: "2px 6px",
                    fontWeight: 800,
                    opacity: hasPrev ? 1 : 0.3,
                    textDecoration: "none",
                    cursor: hasPrev ? "pointer" : "default",
                  }}
                  onClick={() => void goToSeason(compSeasonOptions[idx + 1])}
                >
                  ◀
                </button>
                <span style={{ fontSize: "0.8rem", fontWeight: 700, minWidth: 62, textAlign: "center" }}>
                  {activeCompSeason}
                </span>
                <button
                  type="button"
                  className="btn-link"
                  title="Temporada siguiente"
                  disabled={!hasNext}
                  style={{
                    padding: "2px 6px",
                    fontWeight: 800,
                    opacity: hasNext ? 1 : 0.3,
                    textDecoration: "none",
                    cursor: hasNext ? "pointer" : "default",
                  }}
                  onClick={() => void goToSeason(compSeasonOptions[idx - 1])}
                >
                  ▶
                </button>
              </div>
            );
          };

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
                    className={leaguesViewMode === "standings" && leaguesScope === "mine" ? "active" : ""}
                    onClick={() => {
                      setLeaguesViewMode("standings");
                      setLeaguesScope("mine");
                    }}
                  >
                    Mis competiciones ({myLeagues.length})
                  </button>
                  <button
                    type="button"
                    className={leaguesViewMode === "standings" && leaguesScope === "others" ? "active" : ""}
                    onClick={() => {
                      setLeaguesViewMode("standings");
                      setLeaguesScope("others");
                    }}
                  >
                    Otras competiciones ({otherLeagues.length})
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
                      {leaguesViewMode === "history" && (() => {
                        const curIdx = historySeasons.indexOf(selectedHistorySeason);
                        const hasPrev = curIdx >= 0 && curIdx < historySeasons.length - 1;
                        const hasNext = curIdx > 0;
                        const goSeason = async (s: string) => {
                          if (!s) return;
                          setSelectedHistorySeason(s);
                          await refreshStandingsHistory(s);
                        };
                        return (
                          <div style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
                            <button
                              type="button"
                              className="btn-secondary"
                              title="Temporada anterior"
                              disabled={!hasPrev}
                              style={{ padding: "6px 10px", fontWeight: 700 }}
                              onClick={() => void goSeason(historySeasons[curIdx + 1])}
                            >
                              ←
                            </button>
                            <select
                              value={selectedHistorySeason}
                              onChange={(e) => void goSeason(e.target.value)}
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
                            <button
                              type="button"
                              className="btn-secondary"
                              title="Temporada siguiente"
                              disabled={!hasNext}
                              style={{ padding: "6px 10px", fontWeight: 700 }}
                              onClick={() => void goSeason(historySeasons[curIdx - 1])}
                            >
                              →
                            </button>
                          </div>
                        );
                      })()}
                      {leaguesViewMode === "standings" && leaguesScope === "others" ? (
                        <div className="form-stack" style={{ gap: 8, width: "100%" }}>
                          <div className="comp-pills-bar">
                            {(
                              [
                                { id: "leagues", label: "Ligas" },
                                { id: "cups", label: "Copas" },
                                { id: "supercups", label: "Supercopas País" },
                                { id: "intercontinental", label: "Competiciones Intercontinentales" },
                                { id: "uefa_supercup", label: "UEFA SuperCup" },
                              ] as Array<{ id: OtherCompCat; label: string }>
                            ).map((sec) => (
                              <button
                                key={sec.id}
                                type="button"
                                className={`comp-pill${otherCompsSection === sec.id ? " active" : ""}`}
                                onClick={() => {
                                  setOtherCompsSection(sec.id);
                                  const first = otherByCat[sec.id][0];
                                  if (first) setStandingsLeagueId(first.league_id);
                                  setSelectedMatchday(null);
                                }}
                              >
                                {sec.label} ({otherByCat[sec.id].length})
                              </button>
                            ))}
                          </div>
                          <div className="other-leagues-list-wrap" style={{ display: "flex", alignItems: "center", gap: 8 }}>
                            {activeStanding && renderLeagueIcon(activeStanding.league_id, activeStanding.league_name)}
                            {sourceLeagues.length === 0 ? (
                              <span className="muted" style={{ fontSize: "0.84rem" }}>
                                Sin competiciones en esta sección todavía.
                              </span>
                            ) : (
                              <select
                                className="other-leagues-select"
                                aria-label="Seleccionar competición"
                                value={activeStanding?.league_id ?? ""}
                                onChange={(e) => {
                                  const lid = Number(e.target.value);
                                  if (lid > 0) {
                                    setStandingsLeagueId(lid);
                                    setSelectedMatchday(null);
                                  }
                                }}
                                style={{ minWidth: 320 }}
                              >
                                {sourceLeagues.map((l) => (
                                  <option key={l.league_id} value={l.league_id}>
                                    {l.league_name}{l.is_simulated ? " · Simulada" : ""}
                                  </option>
                                ))}
                              </select>
                            )}
                          </div>
                        </div>
                      ) : (
                        <div className="comp-pills-bar">
                          {sourceLeagues.length === 0 ? (
                            <span className="muted" style={{ fontSize: "0.84rem" }}>
                              Sin competiciones sincronizadas en esta categoría
                            </span>
                          ) : (
                            sourceLeagues.map((l) => {
                              const isActive = activeStanding?.league_id === l.league_id;
                              return (
                                <button
                                  key={l.league_id}
                                  type="button"
                                  className={`comp-pill${isActive ? " active" : ""}`}
                                  style={{ display: "inline-flex", alignItems: "center", gap: 6 }}
                                  onClick={() => {
                                    setStandingsLeagueId(l.league_id);
                                    setSelectedMatchday(null);
                                  }}
                                >
                                  {renderLeagueIcon(l.league_id, l.league_name)}
                                  <span>{l.league_name}</span>
                                </button>
                              );
                            })
                          )}
                        </div>
                      )}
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
                    <>
                      {(() => {
                        const koCat = classifyOtherComp(activeStanding);
                        const isKnockoutComp =
                          activeStanding.league_id === 90226 ||
                          activeStanding.league_id === 90055 ||
                          activeStanding.league_id === 90056 ||
                          koCat === "cups" ||
                          koCat === "supercups" ||
                          koCat === "uefa_supercup";
                        if (isKnockoutComp) {
                          const rawKoFixtures = [...(activeStanding.fixtures ?? [])].sort(
                            (a, b) => a.date_int - b.date_int
                          );
                          // Deduplicar emparejamientos idénticos en la misma fase/mes (evita filas duplicadas por alias de ID/fecha).
                          const koByPair = new Map<string, (typeof rawKoFixtures)[number]>();
                          for (const fx of rawKoFixtures) {
                            const key = `${fx.year}-${fx.month}|${fx.home_name.trim().toLowerCase()}|${fx.away_name.trim().toLowerCase()}`;
                            const prev = koByPair.get(key);
                            if (!prev) {
                              koByPair.set(key, fx);
                            } else {
                              const preferNew =
                                (fx.played && !prev.played) ||
                                (fx.pen_home != null && prev.pen_home == null);
                              if (preferNew) {
                                koByPair.set(key, {
                                  ...prev,
                                  ...fx,
                                  pen_home: fx.pen_home ?? prev.pen_home,
                                  pen_away: fx.pen_away ?? prev.pen_away,
                                  winner_team_id: fx.winner_team_id ?? prev.winner_team_id,
                                });
                              } else {
                                koByPair.set(key, {
                                  ...prev,
                                  pen_home: prev.pen_home ?? fx.pen_home,
                                  pen_away: prev.pen_away ?? fx.pen_away,
                                  winner_team_id: prev.winner_team_id ?? fx.winner_team_id,
                                });
                              }
                            }
                          }
                          const koFixtures = Array.from(koByPair.values()).sort(
                            (a, b) => a.date_int - b.date_int
                          );
                          const isSupercopaDeEspana =
                            activeStanding.league_id === 90056 ||
                            activeStanding.league_name.toLowerCase().includes("supercopa de espa");
                          const isCopaDelRey =
                            !isSupercopaDeEspana &&
                            (activeStanding.league_id === 90055 ||
                              activeStanding.league_id === 208 ||
                              activeStanding.league_name.toLowerCase().includes("copa del rey") ||
                              activeStanding.league_name.toLowerCase().includes("copa de espa"));

                          type KoRoundGroup = {
                            label: string;
                            items: typeof koFixtures;
                            placeholders: number;
                          };
                          const roundGroups: KoRoundGroup[] = [];

                          if (isCopaDelRey) {
                            const phases: Array<{
                              label: string;
                              expected: number;
                              match: (fx: (typeof koFixtures)[number]) => boolean;
                            }> = [
                              {
                                label: "Ronda 1",
                                expected: 10,
                                match: (fx) => fx.month === 10 || fx.month === 11 || fx.month === 12,
                              },
                              {
                                label: "Dieciseisavos de final",
                                expected: 16,
                                match: (fx) => fx.month === 1 && fx.day <= 12,
                              },
                              {
                                label: "Octavos de final",
                                expected: 8,
                                match: (fx) => fx.month === 1 && fx.day > 12,
                              },
                              {
                                label: "Cuartos de final",
                                expected: 4,
                                match: (fx) => fx.month === 2 && fx.day <= 14,
                              },
                              {
                                label: "Semifinales",
                                expected: 2,
                                match: (fx) => (fx.month === 2 && fx.day > 14) || fx.month === 3,
                              },
                              {
                                label: "Final",
                                expected: 1,
                                match: (fx) => fx.month >= 4 && fx.month <= 6,
                              },
                            ];
                            for (const ph of phases) {
                              const items = koFixtures.filter(ph.match);
                              const placeholders =
                                items.length === 0 ? Math.min(ph.expected, 4) : 0;
                              roundGroups.push({ label: ph.label, items, placeholders });
                            }
                          } else if (isSupercopaDeEspana) {
                            // Supercopa de España: 2 semifinales + 1 final (3 partidos).
                            // Si solo tenemos 1 semifinal desde el calendario, mostramos un hueco para la otra.
                            const semis =
                              koFixtures.length >= 3
                                ? koFixtures.slice(0, 2)
                                : koFixtures.slice(0, Math.min(koFixtures.length, 2));
                            const finals = koFixtures.length >= 3 ? koFixtures.slice(2, 3) : [];
                            roundGroups.push({
                              label: "Semifinales",
                              items: semis,
                              placeholders: Math.max(0, 2 - semis.length),
                            });
                            roundGroups.push({
                              label: "Final",
                              items: finals,
                              placeholders: finals.length === 0 ? 1 : 0,
                            });
                          } else {
                            const byDate = new Map<string, typeof koFixtures>();
                            for (const fx of koFixtures) {
                              const key = `${fx.day}/${fx.month}/${fx.year}`;
                              const arr = byDate.get(key) ?? [];
                              arr.push(fx);
                              byDate.set(key, arr);
                            }
                            const dateEntries = Array.from(byDate.entries());
                            const isSingleMatchCup =
                              activeStanding.league_id === 90226 ||
                              koCat === "uefa_supercup";
                            dateEntries.forEach(([dateStr, items], idx) => {
                              let label = `Ronda ${idx + 1} · ${dateStr}`;
                              if (isSingleMatchCup) {
                                label = `Final · ${dateStr}`;
                              } else if (items.length === 4) {
                                label = `Cuartos de final · ${dateStr}`;
                              } else if (items.length === 2) {
                                label = `Semifinales · ${dateStr}`;
                              } else if (
                                activeStanding.league_id === 90056 &&
                                idx === dateEntries.length - 1 &&
                                items.length === 1
                              ) {
                                label = `Final · ${dateStr}`;
                              }
                              roundGroups.push({ label, items, placeholders: 0 });
                            });
                          }
                          // Mostrar solo fases que ya tienen partidos (existen, pero ocultas hasta jugarse/programarse)
                          // y ordenar de la más reciente a la más lejana.
                          const visibleRoundGroups = roundGroups
                            .filter((g) => g.items.length > 0)
                            .reverse();
                          return (
                            <div className="card form-stack" style={{ gap: 14 }}>
                              <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 10, flexWrap: "wrap" }}>
                                <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                                  {renderLeagueIcon(activeStanding.league_id, activeStanding.league_name)}
                                  <h3 className="profile-section-title" style={{ margin: 0 }}>
                                    Eliminatorias · {activeStanding.league_name}
                                  </h3>
                                </div>
                                <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                                  {renderSeasonPager()}
                                  <span className="badge-soft">Torneo del KO</span>
                                </div>
                              </div>
                              {seasonChampion && (
                                <div
                                  style={{
                                    display: "flex",
                                    alignItems: "center",
                                    gap: 10,
                                    padding: "8px 12px",
                                    borderRadius: 8,
                                    background: "rgba(234, 179, 8, 0.1)",
                                    border: "1px solid rgba(234, 179, 8, 0.35)",
                                  }}
                                >
                                  <span style={{ fontSize: "0.8rem", fontWeight: 700, color: "#facc15" }}>
                                    Campeón {activeCompSeason}:
                                  </span>
                                  {getCrestUrl(assets, seasonChampion.ea_team_id) && (
                                    <img
                                      src={getCrestUrl(assets, seasonChampion.ea_team_id)!}
                                      alt=""
                                      className="club-crest-xs"
                                    />
                                  )}
                                  <button
                                    type="button"
                                    className="entity-link"
                                    style={{ fontWeight: 800, color: "#fef08a" }}
                                    onClick={() =>
                                      void openClubProfile(
                                        seasonChampion.ea_team_id,
                                        seasonChampion.team_name,
                                        activeStanding.league_name
                                      )
                                    }
                                  >
                                    {seasonChampion.team_name}
                                  </button>
                                </div>
                              )}
                              {koFixtures.length === 0 && !isCopaDelRey && !isSupercopaDeEspana ? (
                                <p className="muted" style={{ margin: 0, fontSize: "0.86rem" }}>
                                  Esta competición del KO aún no ha comenzado en tu calendario actual. En cuanto se disputen o programen sus eliminatorias aparecerán aquí.
                                </p>
                              ) : (
                                <div className="form-stack" style={{ gap: 14 }}>
                                  {visibleRoundGroups.map((grp) => (
                                    <div key={grp.label} className="form-stack" style={{ gap: 8 }}>
                                      <div
                                        style={{
                                          fontSize: "0.78rem",
                                          fontWeight: 700,
                                          textTransform: "uppercase",
                                          letterSpacing: "0.04em",
                                          color: "var(--muted)",
                                        }}
                                      >
                                        {grp.label}
                                      </div>
                                      <div className="league-round-list" style={{ gap: 8 }}>
                                        {grp.items.map((fx, fi) => {
                                          const hc = getCrestUrl(assets, fx.home_team_id);
                                          const ac = getCrestUrl(assets, fx.away_team_id);
                                          const calPenFx =
                                            fx.pen_home == null || fx.pen_away == null
                                              ? cachedFixtures.find(
                                                  (cf) =>
                                                    cf.year * 10000 + cf.month * 100 + cf.day === fx.date_int &&
                                                    cf.pen_home != null &&
                                                    cf.pen_away != null &&
                                                    cf.home_name.toLowerCase() === fx.home_name.toLowerCase() &&
                                                    cf.away_name.toLowerCase() === fx.away_name.toLowerCase()
                                                )
                                              : undefined;
                                          const penHome = fx.pen_home ?? calPenFx?.pen_home ?? null;
                                          const penAway = fx.pen_away ?? calPenFx?.pen_away ?? null;
                                          const hasPens = fx.played && penHome != null && penAway != null;
                                          const hWon =
                                            fx.played &&
                                            ((fx.home_goals ?? 0) > (fx.away_goals ?? 0) ||
                                              (hasPens && penHome > penAway));
                                          const aWon =
                                            fx.played &&
                                            ((fx.away_goals ?? 0) > (fx.home_goals ?? 0) ||
                                              (hasPens && penAway > penHome));
                                          const uTid = liveState?.user_team_id ?? 0;
                                          const uNameLow = (liveState?.user_team_name ?? "").toLowerCase();
                                          const isHomeUser =
                                            (uTid > 0 && fx.home_team_id === uTid) ||
                                            (uNameLow !== "" && fx.home_name.toLowerCase() === uNameLow);
                                          const isAwayUser =
                                            (uTid > 0 && fx.away_team_id === uTid) ||
                                            (uNameLow !== "" && fx.away_name.toLowerCase() === uNameLow);
                                          const isUserMatch = isHomeUser || isAwayUser;
                                          const linkedPm =
                                            isUserMatch && fx.played
                                              ? playedMatches.find(
                                                  (pm) => pm.match_date_int === fx.date_int
                                                ) ?? null
                                              : null;
                                          return (
                                            <div
                                              key={`ko-${fx.date_int}-${fi}`}
                                              className="league-round-row"
                                              style={{
                                                padding: "12px 16px",
                                                display: "grid",
                                                gridTemplateColumns: "1fr auto 1fr",
                                                alignItems: "center",
                                                gap: 14,
                                                ...(isUserMatch
                                                  ? {
                                                      background: "rgba(16, 185, 129, 0.12)",
                                                      border: "1px solid rgba(16, 185, 129, 0.45)",
                                                      boxShadow: "inset 3px 0 0 #22c55e",
                                                    }
                                                  : {}),
                                              }}
                                            >
                                              <div
                                                style={{
                                                  display: "flex",
                                                  alignItems: "center",
                                                  justifyContent: "flex-end",
                                                  gap: 10,
                                                  minWidth: 0,
                                                }}
                                              >
                                                <button
                                                  type="button"
                                                  className="entity-link"
                                                  style={{
                                                    fontWeight: hWon || isHomeUser ? 800 : 600,
                                                    fontSize: "0.98rem",
                                                    textAlign: "right",
                                                    color: isHomeUser ? "#4ade80" : undefined,
                                                  }}
                                                  onClick={() => void openClubProfile(fx.home_team_id, fx.home_name)}
                                                >
                                                  {fx.home_name}
                                                </button>
                                                {hc && (
                                                  <img
                                                    src={hc}
                                                    alt=""
                                                    style={{ width: 28, height: 28, objectFit: "contain", flexShrink: 0 }}
                                                  />
                                                )}
                                              </div>

                                              {linkedPm ? (
                                                <button
                                                  type="button"
                                                  onClick={() => {
                                                    setSelectedPlayedMatch(linkedPm);
                                                    syncNavFlags();
                                                  }}
                                                  title="Ver acta del partido"
                                                  style={{
                                                    display: "flex",
                                                    flexDirection: "column",
                                                    alignItems: "center",
                                                    minWidth: 74,
                                                    padding: "4px 10px",
                                                    borderRadius: 8,
                                                    border: "1px solid rgba(74, 222, 128, 0.35)",
                                                    background: "rgba(34, 197, 94, 0.1)",
                                                    cursor: "pointer",
                                                  }}
                                                >
                                                  <span
                                                    style={{
                                                      fontSize: "1.08rem",
                                                      fontWeight: 800,
                                                      letterSpacing: "0.03em",
                                                      color: "#4ade80",
                                                    }}
                                                  >
                                                    {fx.home_goals} - {fx.away_goals}
                                                  </span>
                                                  {hasPens && (
                                                    <small style={{ fontSize: "0.72rem", color: "#fbbf24", fontWeight: 700 }}>
                                                      ({penHome}-{penAway} pen.)
                                                    </small>
                                                  )}
                                                </button>
                                              ) : (
                                                <div
                                                  style={{
                                                    display: "flex",
                                                    flexDirection: "column",
                                                    alignItems: "center",
                                                    minWidth: 74,
                                                  }}
                                                >
                                                  <span
                                                    style={{
                                                      fontSize: "1.08rem",
                                                      fontWeight: 800,
                                                      letterSpacing: "0.03em",
                                                      color: fx.played ? "#e2e8f0" : "#94a3b8",
                                                    }}
                                                  >
                                                    {fx.played ? `${fx.home_goals} - ${fx.away_goals}` : "vs"}
                                                  </span>
                                                  {hasPens && (
                                                    <small style={{ fontSize: "0.72rem", color: "#fbbf24", fontWeight: 700 }}>
                                                      ({penHome}-{penAway} pen.)
                                                    </small>
                                                  )}
                                                  {!fx.played && fx.match_time && (
                                                    <small className="muted" style={{ fontSize: "0.7rem" }}>
                                                      {fx.match_time}
                                                    </small>
                                                  )}
                                                </div>
                                              )}

                                              <div
                                                style={{
                                                  display: "flex",
                                                  alignItems: "center",
                                                  justifyContent: "flex-start",
                                                  gap: 10,
                                                  minWidth: 0,
                                                }}
                                              >
                                                {ac && (
                                                  <img
                                                    src={ac}
                                                    alt=""
                                                    style={{ width: 28, height: 28, objectFit: "contain", flexShrink: 0 }}
                                                  />
                                                )}
                                                <button
                                                  type="button"
                                                  className="entity-link"
                                                  style={{
                                                    fontWeight: aWon || isAwayUser ? 800 : 600,
                                                    fontSize: "0.98rem",
                                                    textAlign: "left",
                                                    color: isAwayUser ? "#4ade80" : undefined,
                                                  }}
                                                  onClick={() => void openClubProfile(fx.away_team_id, fx.away_name)}
                                                >
                                                  {fx.away_name}
                                                </button>
                                              </div>
                                            </div>
                                          );
                                        })}
                                        {grp.placeholders > 0 &&
                                          Array.from({ length: grp.placeholders }).map((_, pi) => (
                                            <div
                                              key={`${grp.label}-tbd-${pi}`}
                                              style={{
                                                display: "grid",
                                                gridTemplateColumns: "1fr auto 1fr",
                                                alignItems: "center",
                                                gap: 10,
                                                padding: "8px 12px",
                                                borderRadius: 8,
                                                background: "rgba(255,255,255,0.02)",
                                                border: "1px dashed rgba(255,255,255,0.12)",
                                                fontSize: "0.82rem",
                                                opacity: 0.65,
                                              }}
                                            >
                                              <span style={{ textAlign: "right" }} className="muted">
                                                Por definir
                                              </span>
                                              <span className="muted" style={{ fontSize: "0.75rem" }}>
                                                Sin disputar
                                              </span>
                                              <span className="muted">Por definir</span>
                                            </div>
                                          ))}
                                      </div>
                                    </div>
                                  ))}
                                </div>
                              )}
                            </div>
                          );
                        }
                        return null;
                      })()}
                      {!([90226, 90055, 90056].includes(activeStanding.league_id) ||
                        ["cups", "supercups", "uefa_supercup"].includes(classifyOtherComp(activeStanding))) && (
                        <>
                      {activeStanding.is_simulated && (
                        <div
                          className="card"
                          style={{
                            padding: "9px 14px",
                            borderColor: "rgba(234, 88, 12, 0.55)",
                            background: "rgba(234, 88, 12, 0.11)",
                            color: "#fdba74",
                          }}
                        >
                          <small style={{ color: "#fed7aa", lineHeight: 1.45, display: "block" }}>
                            <strong style={{ color: "#fb923c" }}>Simulación TouchlineFC:</strong> Estos datos son simulados por TouchlineFC a partir de las plantillas reales de la partida. No son iguales a los simulados por el motor de EA Sports.
                          </small>
                        </div>
                      )}
                      {activeStanding.teams.every((t) => t.played === 0 && t.pts === 0) && (
                        <div className="card" style={{ padding: "10px 14px", borderColor: "rgba(245, 158, 11, 0.35)" }}>
                          <small className="muted">
                            <strong>Nota técnica de EA FC 25:</strong> el juego mantiene la tabla{" "}
                            <code>leagueteamlinks</code> a <strong>0</strong> en memoria durante esta competición
                            (los puntos de ligas en curso los calcula internamente en C++ fuera del alcance de Lua).
                            Las estadísticas de goleadores, asistentes, tarjetas y notas de la derecha sí se leen en directo.
                          </small>
                        </div>
                      )}
                      {(() => {
                        const lgFixtures = activeStanding.fixtures ?? [];
                        const mdSet = new Set<number>();
                        let latestPlayedMd = 0;
                        for (const fx of lgFixtures) {
                          if (fx.matchday > 0) {
                            mdSet.add(fx.matchday);
                            if (fx.played && fx.matchday > latestPlayedMd) {
                              latestPlayedMd = fx.matchday;
                            }
                          }
                        }
                        const allMds = Array.from(mdSet).sort((a, b) => a - b);
                        const currentMd =
                          selectedMatchday !== null && mdSet.has(selectedMatchday)
                            ? selectedMatchday
                            : latestPlayedMd > 0
                              ? latestPlayedMd
                              : allMds[0] ?? 1;
                        const isHistoricalMd =
                          allMds.length > 0 && latestPlayedMd > 0 && currentMd < latestPlayedMd;

                        const hasPlayedFixtures = lgFixtures.some(
                          (fx) =>
                            fx.played &&
                            fx.home_goals !== null &&
                            fx.home_goals !== undefined &&
                            fx.away_goals !== null &&
                            fx.away_goals !== undefined
                        );
                        const splitActive = standingsSplit !== "all" && hasPlayedFixtures;

                        const displayTeams = (() => {
                          if (!isHistoricalMd && !splitActive) {
                            return [...activeStanding.teams].sort(
                              (a, b) => (a.pos || 999) - (b.pos || 999) || b.pts - a.pts
                            );
                          }
                          const map = new Map<
                            number,
                            {
                              team_id: number;
                              name: string;
                              pos: number;
                              played: number;
                              won: number;
                              drawn: number;
                              lost: number;
                              gf: number;
                              ga: number;
                              gd: number;
                              pts: number;
                            }
                          >();
                          for (const t of activeStanding.teams) {
                            map.set(t.team_id, {
                              team_id: t.team_id,
                              name: t.name,
                              pos: 0,
                              played: 0,
                              won: 0,
                              drawn: 0,
                              lost: 0,
                              gf: 0,
                              ga: 0,
                              gd: 0,
                              pts: 0,
                            });
                          }
                          for (const fx of lgFixtures) {
                            if (
                              fx.played &&
                              fx.matchday > 0 &&
                              fx.matchday <= currentMd &&
                              fx.home_goals !== null &&
                              fx.home_goals !== undefined &&
                              fx.away_goals !== null &&
                              fx.away_goals !== undefined
                            ) {
                              const ht = map.get(fx.home_team_id);
                              const at = map.get(fx.away_team_id);
                              if (ht && at) {
                                const includeHome = standingsSplit !== "away";
                                const includeAway = standingsSplit !== "home";
                                if (includeHome) {
                                  ht.played += 1;
                                  ht.gf += fx.home_goals;
                                  ht.ga += fx.away_goals;
                                }
                                if (includeAway) {
                                  at.played += 1;
                                  at.gf += fx.away_goals;
                                  at.ga += fx.home_goals;
                                }
                                if (fx.home_goals > fx.away_goals) {
                                  if (includeHome) {
                                    ht.won += 1;
                                    ht.pts += 3;
                                  }
                                  if (includeAway) at.lost += 1;
                                } else if (fx.away_goals > fx.home_goals) {
                                  if (includeAway) {
                                    at.won += 1;
                                    at.pts += 3;
                                  }
                                  if (includeHome) ht.lost += 1;
                                } else {
                                  if (includeHome) {
                                    ht.drawn += 1;
                                    ht.pts += 1;
                                  }
                                  if (includeAway) {
                                    at.drawn += 1;
                                    at.pts += 1;
                                  }
                                }
                              }
                            }
                          }
                          const arr = Array.from(map.values()).map((t) => ({
                            ...t,
                            gd: t.gf - t.ga,
                          }));
                          arr.sort(
                            (a, b) =>
                              b.pts - a.pts ||
                              b.gd - a.gd ||
                              b.gf - a.gf ||
                              a.name.localeCompare(b.name, "es")
                          );
                          return arr;
                        })();

                        const isUefaLeague =
                          activeStanding.league_id === 223 ||
                          activeStanding.league_id === 224 ||
                          activeStanding.league_id === 225;

                        const uefaKoPhases = isUefaLeague
                          ? [
                              {
                                label: "Play-offs (9.º–24.º)",
                                expected: 8,
                                match: (fx: (typeof lgFixtures)[number]) =>
                                  fx.month === 2 && fx.day <= 26,
                              },
                              {
                                label: "Octavos de final",
                                expected: 8,
                                match: (fx: (typeof lgFixtures)[number]) => fx.month === 3,
                              },
                              {
                                label: "Cuartos de final",
                                expected: 4,
                                match: (fx: (typeof lgFixtures)[number]) =>
                                  fx.month === 4 && fx.day <= 24,
                              },
                              {
                                label: "Semifinales",
                                expected: 2,
                                match: (fx: (typeof lgFixtures)[number]) =>
                                  (fx.month === 4 && fx.day > 24) ||
                                  (fx.month === 5 && fx.day <= 15),
                              },
                              {
                                label: "Final",
                                expected: 1,
                                match: (fx: (typeof lgFixtures)[number]) =>
                                  (fx.month === 5 && fx.day > 15) || fx.month === 6,
                              },
                            ]
                          : [];

                        return (
                      <>
                      <div className="card" style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 10, padding: "10px 14px", flexWrap: "wrap" }}>
                        <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
                          {renderLeagueIcon(activeStanding.league_id, activeStanding.league_name)}
                          <strong style={{ fontSize: "0.95rem" }}>{activeStanding.league_name}</strong>
                          {isUefaLeague && (
                            <div style={{ display: "inline-flex", gap: 6, marginLeft: 4 }} role="tablist" aria-label="Fase UEFA">
                              {(
                                [
                                  { id: "league", label: "Fase Liga" },
                                  { id: "knockout", label: "Fase Eliminatoria" },
                                ] as const
                              ).map((ph) => (
                                <button
                                  key={ph.id}
                                  type="button"
                                  className={uefaPhase === ph.id ? "" : "btn-secondary"}
                                  style={{
                                    padding: "4px 12px",
                                    fontSize: "0.8rem",
                                    fontWeight: uefaPhase === ph.id ? 700 : 500,
                                    borderRadius: 8,
                                  }}
                                  onClick={() => setUefaPhase(ph.id)}
                                >
                                  {ph.label}
                                </button>
                              ))}
                            </div>
                          )}
                          {seasonChampion && (
                            <span
                              style={{
                                display: "inline-flex",
                                alignItems: "center",
                                gap: 6,
                                padding: "2px 9px",
                                borderRadius: 999,
                                background: "rgba(234, 179, 8, 0.12)",
                                border: "1px solid rgba(234, 179, 8, 0.35)",
                                fontSize: "0.78rem",
                                fontWeight: 700,
                                color: "#fde047",
                              }}
                            >
                              Campeón:
                              {getCrestUrl(assets, seasonChampion.ea_team_id) && (
                                <img
                                  src={getCrestUrl(assets, seasonChampion.ea_team_id)!}
                                  alt=""
                                  className="club-crest-xs"
                                />
                              )}
                              {seasonChampion.team_name}
                            </span>
                          )}
                        </div>
                        <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                          <div style={{ display: "inline-flex", gap: 4 }} role="tablist" aria-label="Filtro de clasificación">
                            {(
                              [
                                { id: "all", label: "General" },
                                { id: "home", label: "Casa" },
                                { id: "away", label: "Fuera" },
                              ] as const
                            ).map((sp) => (
                              <button
                                key={sp.id}
                                type="button"
                                className={standingsSplit === sp.id ? "btn-tiny active" : "btn-tiny"}
                                style={{
                                  background:
                                    standingsSplit === sp.id
                                      ? "rgba(34, 197, 94, 0.22)"
                                      : undefined,
                                  borderColor:
                                    standingsSplit === sp.id
                                      ? "rgba(34, 197, 94, 0.55)"
                                      : undefined,
                                  fontWeight: standingsSplit === sp.id ? 700 : 500,
                                }}
                                onClick={() => setStandingsSplit(sp.id)}
                              >
                                {sp.label}
                              </button>
                            ))}
                          </div>
                          {renderSeasonPager()}
                        </div>
                      </div>
                      {isUefaLeague && uefaPhase === "knockout" ? (
                        <div className="card form-stack" style={{ gap: 14 }}>
                          <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8, flexWrap: "wrap" }}>
                            <strong style={{ fontSize: "0.92rem" }}>
                              Cuadro eliminatorio · {activeStanding.league_name}
                            </strong>
                            <span className="badge-soft">Play-offs → Final</span>
                          </div>
                          {uefaKoPhases.map((ph) => {
                            const items = lgFixtures
                              .filter(ph.match)
                              .sort((a, b) => a.date_int - b.date_int);
                            const placeholders = items.length === 0 ? Math.min(ph.expected, 4) : 0;
                            return (
                              <div key={ph.label} className="form-stack" style={{ gap: 8 }}>
                                <div
                                  style={{
                                    fontSize: "0.78rem",
                                    fontWeight: 700,
                                    textTransform: "uppercase",
                                    letterSpacing: "0.04em",
                                    color: "var(--muted)",
                                  }}
                                >
                                  {ph.label}
                                </div>
                                <div className="league-round-list" style={{ gap: 8 }}>
                                  {items.length === 0 &&
                                    Array.from({ length: placeholders }).map((_, pi) => (
                                      <div
                                        key={`${ph.label}-tbd-${pi}`}
                                        style={{
                                          display: "grid",
                                          gridTemplateColumns: "1fr auto 1fr",
                                          alignItems: "center",
                                          gap: 10,
                                          padding: "8px 12px",
                                          borderRadius: 8,
                                          background: "rgba(255,255,255,0.02)",
                                          border: "1px dashed rgba(255,255,255,0.12)",
                                          fontSize: "0.82rem",
                                          opacity: 0.65,
                                        }}
                                      >
                                        <span style={{ textAlign: "right" }} className="muted">
                                          Por definir
                                        </span>
                                        <span className="muted" style={{ fontSize: "0.75rem" }}>
                                          Sin disputar
                                        </span>
                                        <span className="muted">Por definir</span>
                                      </div>
                                    ))}
                                  {items.map((fx, fi) => {
                                    const hCrest = getCrestUrl(assets, fx.home_team_id);
                                    const aCrest = getCrestUrl(assets, fx.away_team_id);
                                    return (
                                      <div
                                        key={`${ph.label}-${fx.date_int}-${fx.home_team_id}-${fx.away_team_id}-${fi}`}
                                        className="league-round-row"
                                      >
                                        <span className="team-cell home">
                                          <strong>{fx.home_name}</strong>
                                          {hCrest && <img src={hCrest} alt="" className="club-crest-xs" />}
                                        </span>
                                        <span className="score-pill">
                                          {fx.played && fx.home_goals != null && fx.away_goals != null
                                            ? `${fx.home_goals} - ${fx.away_goals}`
                                            : `${fx.day}/${fx.month}`}
                                        </span>
                                        <span className="team-cell away">
                                          {aCrest && <img src={aCrest} alt="" className="club-crest-xs" />}
                                          <strong>{fx.away_name}</strong>
                                        </span>
                                      </div>
                                    );
                                  })}
                                </div>
                              </div>
                            );
                          })}
                        </div>
                      ) : (
                      <div className="league-hub-grid">
                      <div className="table-wrap">
                        {standingsSplit !== "all" && !hasPlayedFixtures && (
                          <div style={{ padding: "6px 10px", background: "rgba(234, 179, 8, 0.1)", borderBottom: "1px solid var(--border)", fontSize: "0.78rem" }}>
                            Esta competición aún no tiene partidos detallados guardados para desglosar <strong>{standingsSplit === "home" ? "Casa" : "Fuera"}</strong>; mostrando la tabla general.
                          </div>
                        )}
                        {isHistoricalMd && (
                          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", padding: "6px 10px", background: "rgba(16, 185, 129, 0.1)", borderBottom: "1px solid var(--border)", fontSize: "0.78rem" }}>
                            <span>
                              Viendo clasificación acumulada hasta <strong>Jornada {currentMd}</strong>
                            </span>
                            <button
                              type="button"
                              className="btn-tiny"
                              onClick={() => setSelectedMatchday(latestPlayedMd)}
                            >
                              Volver a actual (J{latestPlayedMd})
                            </button>
                          </div>
                        )}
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
                            {displayTeams.map((tm, idx) => {
                              const crest = getCrestUrl(assets, tm.team_id);
                              const isUser = tm.team_id === liveState?.user_team_id;
                              return (
                                <tr
                                  key={tm.team_id}
                                  className={isUser ? "user-club-row" : undefined}
                                >
                                  <td className="num standings-pos">{idx + 1}</td>
                                  <td>
                                    <button
                                      type="button"
                                      className="team-cell entity-link"
                                      onClick={() =>
                                        void openClubProfile(
                                          tm.team_id,
                                          tm.name,
                                          activeStanding.league_name
                                        )
                                      }
                                    >
                                      {crest && (
                                        <img src={crest} alt="" className="club-crest-xs" />
                                      )}
                                      <strong>{tm.name}</strong>
                                    </button>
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

                      <div className="league-right-col">
                        <div className="card league-round-card">
                          {(() => {
                            const lgFixtures = activeStanding.fixtures ?? [];
                            const mdSet = new Set<number>();
                            let latestPlayedMd = 1;
                            for (const fx of lgFixtures) {
                              if (fx.matchday > 0) {
                                mdSet.add(fx.matchday);
                                if (fx.played && fx.matchday > latestPlayedMd) {
                                  latestPlayedMd = fx.matchday;
                                }
                              }
                            }
                            const allMds = Array.from(mdSet).sort((a, b) => a - b);
                            const currentMd =
                              selectedMatchday !== null && mdSet.has(selectedMatchday)
                                ? selectedMatchday
                                : mdSet.has(latestPlayedMd)
                                  ? latestPlayedMd
                                  : allMds[0] ?? 1;
                            const curIdx = allMds.indexOf(currentMd);
                            const mdFixtures = lgFixtures.filter((fx) => fx.matchday === currentMd);

                            return (
                              <>
                                <div className="league-round-head">
                                  <h3 className="profile-section-title" style={{ margin: 0 }}>
                                    Jornadas
                                  </h3>
                                  {allMds.length > 0 && (
                                    <div className="league-round-nav">
                                      <button
                                        type="button"
                                        className="btn-tiny"
                                        disabled={curIdx <= 0}
                                        onClick={() =>
                                          curIdx > 0 && setSelectedMatchday(allMds[curIdx - 1])
                                        }
                                      >
                                        ‹
                                      </button>
                                      <select
                                        className="league-round-select"
                                        value={currentMd}
                                        onChange={(e) => setSelectedMatchday(Number(e.target.value))}
                                      >
                                        {allMds.map((md) => (
                                          <option key={md} value={md}>
                                            Jornada {md}
                                          </option>
                                        ))}
                                      </select>
                                      <button
                                        type="button"
                                        className="btn-tiny"
                                        disabled={curIdx < 0 || curIdx >= allMds.length - 1}
                                        onClick={() =>
                                          curIdx >= 0 &&
                                          curIdx < allMds.length - 1 &&
                                          setSelectedMatchday(allMds[curIdx + 1])
                                        }
                                      >
                                        ›
                                      </button>
                                    </div>
                                  )}
                                </div>

                                {mdFixtures.length === 0 ? (
                                  <p className="muted" style={{ margin: 0, fontSize: "0.8rem" }}>
                                    Sin partidos de jornada registrados para {activeStanding.league_name}.
                                  </p>
                                ) : (
                                  <div className="league-round-list">
                                    {mdFixtures.map((fx, fi) => {
                                      const hCrest = getCrestUrl(assets, fx.home_team_id);
                                      const aCrest = getCrestUrl(assets, fx.away_team_id);
                                      const isUserRow =
                                        fx.home_team_id === liveState?.user_team_id ||
                                        fx.away_team_id === liveState?.user_team_id;
                                      return (
                                        <div
                                          key={`${fx.date_int}-${fx.home_team_id}-${fi}`}
                                          className={
                                            isUserRow
                                              ? "league-round-row is-user"
                                              : "league-round-row"
                                          }
                                        >
                                          <div className="lr-team lr-home">
                                            <button
                                              type="button"
                                              className="entity-link lr-name"
                                              onClick={() =>
                                                void openClubProfile(
                                                  fx.home_team_id,
                                                  fx.home_name,
                                                  activeStanding.league_name
                                                )
                                              }
                                            >
                                              {fx.home_name}
                                            </button>
                                            {hCrest && (
                                              <img src={hCrest} alt="" className="club-crest-xs" />
                                            )}
                                          </div>
                                          <span className="lr-score">
                                            {fx.played &&
                                            fx.home_goals !== null &&
                                            fx.home_goals !== undefined &&
                                            fx.away_goals !== null &&
                                            fx.away_goals !== undefined
                                              ? `${fx.home_goals} - ${fx.away_goals}`
                                              : fx.match_time ?? "vs"}
                                          </span>
                                          <div className="lr-team lr-away">
                                            {aCrest && (
                                              <img src={aCrest} alt="" className="club-crest-xs" />
                                            )}
                                            <button
                                              type="button"
                                              className="entity-link lr-name"
                                              onClick={() =>
                                                void openClubProfile(
                                                  fx.away_team_id,
                                                  fx.away_name,
                                                  activeStanding.league_name
                                                )
                                              }
                                            >
                                              {fx.away_name}
                                            </button>
                                          </div>
                                        </div>
                                      );
                                    })}
                                  </div>
                                )}
                              </>
                            );
                          })()}
                        </div>

                        <div className="card league-stats-card">
                          <h3 className="profile-section-title" style={{ marginBottom: 6 }}>
                            Estadísticas de {activeStanding.league_name}
                          </h3>
                          <div className="leader-tabs">
                            {(
                              [
                                { id: "scorers", label: "Goleadores" },
                                { id: "assisters", label: "Asistentes" },
                                { id: "clean_sheets", label: "P. a Cero" },
                                { id: "yellows", label: "Amarillas" },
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
                              <div className="table-wrap league-stats-scroll">
                                <table className="compact-table">
                                  <thead>
                                    <tr>
                                      <th style={{ width: 32 }}>#</th>
                                      <th>Jugador ({list.length})</th>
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
                                            <button
                                              type="button"
                                              className="entity-link"
                                              style={{ fontWeight: 700 }}
                                              onClick={() =>
                                                void openPlayerProfileByEaId(it.player_id, it.name)
                                              }
                                            >
                                              {it.name}
                                            </button>
                                          </td>
                                          <td>
                                            <button
                                              type="button"
                                              className="team-cell entity-link"
                                              onClick={() =>
                                                void openClubProfile(
                                                  it.team_id,
                                                  it.team_name,
                                                  activeStanding.league_name
                                                )
                                              }
                                            >
                                              {crest && (
                                                <img
                                                  src={crest}
                                                  alt=""
                                                  className="club-crest-xs"
                                                />
                                              )}
                                              <span className="muted">{it.team_name}</span>
                                            </button>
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
                    </div>
                      )}
                      </>
                        );
                      })()}
                        </>
                      )}
                    </>
                  )}

                  {activeStanding && leagueChampions.length > 0 && (() => {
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
                      <div className="card form-stack" style={{ gap: 8 }}>
                        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
                          <h3 className="profile-section-title" style={{ margin: 0 }}>
                            Palmarés — {activeStanding.league_name}
                          </h3>
                          <small className="muted">Usa las flechas ◀ ▶ arriba para navegar por temporada</small>
                        </div>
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
          const windowStatus = getTransferWindowStatus(cd);
          const isSummerOpen = windowStatus.isOpen && windowStatus.label.toLowerCase().includes("verano");
          const isWinterOpen = windowStatus.isOpen && !isSummerOpen;
          const isDeadlineDay = cd
            ? (cd.month === 8 && cd.day === 31) || (cd.month === 1 && cd.day === 31)
            : false;

          const daysInMonth = new Date(calViewYear, calViewMonth, 0).getDate();
          // Lunes = 0 ... Domingo = 6
          const firstJsDay = new Date(calViewYear, calViewMonth - 1, 1).getDay();
          const leadingEmpty = (firstJsDay + 6) % 7;

          const fixtures =
            selectFixtures(cachedFixtures, liveState?.fixtures);
          const fixturesInMonth = fixtures.filter(
            (f) => f.year === calViewYear && f.month === calViewMonth
          );
          const playedMatchesInMonth = playedMatches.filter((pm) => {
            const y = Math.floor(pm.match_date_int / 10000);
            const m = Math.floor((pm.match_date_int % 10000) / 100);
            return y === calViewYear && m === calViewMonth;
          });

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
                    {windowStatus.isOpen
                      ? `${windowStatus.label} (${windowStatus.daysRemaining} día(s) para el cierre)`
                      : "Mercado de fichajes cerrado"}
                  </strong>
                  <small className="muted" style={{ display: "block", marginTop: 2 }}>
                    {isSummerOpen
                      ? "El 31 de Agosto se activará el reloj de 24h hasta las 00:00."
                      : isWinterOpen
                        ? "El 31 de Enero se activará el reloj de 24h hasta las 00:00."
                        : windowStatus.detail}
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
                      const dayPlayed = playedMatchesInMonth.filter(
                        (pm) => pm.match_date_int % 100 === dNum
                      );
                      const cls = [
                        "cal-day",
                        isToday ? "is-today" : "",
                        isDayDeadline ? "is-deadline" : "",
                      ]
                        .filter(Boolean)
                        .join(" ");
                      return (
                        <div
                          key={dNum}
                          className={cls}
                          onContextMenu={(e) => {
                            if ((e.target as HTMLElement).closest(".cal-match-card")) return;
                            e.preventDefault();
                            const dStr = `${calViewYear}-${String(calViewMonth).padStart(2, "0")}-${String(dNum).padStart(2, "0")}`;
                            setCalDayMenu({ x: e.clientX, y: e.clientY, dateStr: dStr });
                          }}
                        >
                          <div className="cal-day-head">
                            <span>{dNum}</span>
                            {isToday && <span className="cal-tag cal-tag-today">HOY</span>}
                          </div>
                          {isDayDeadline && (
                            <span className="cal-tag cal-tag-deadline">
                              DEADLINE 24h
                            </span>
                          )}
                          {(() => {
                            // Unificar fixtures reales (con escudo y resultado) + playedMatches (con stats/goleadores/minutos)
                            const matchedPmIds = new Set<number>();
                            const cards: React.ReactNode[] = [];

                            for (let fi = 0; fi < dayFixtures.length; fi++) {
                              const fx = dayFixtures[fi];
                              const rivalId = fx.is_home ? fx.away_team_id : fx.home_team_id;
                              const rivalName = fx.is_home ? fx.away_name : fx.home_name;
                              const crest = getCrestUrl(assets, rivalId);
                              const linkedPm = dayPlayed.find(
                                (pm) =>
                                  !matchedPmIds.has(pm.id) &&
                                  ((pm.home_team_name === fx.home_name && pm.away_team_name === fx.away_name) ||
                                    pm.comp_name === fx.comp_name)
                              );
                              if (linkedPm) matchedPmIds.add(linkedPm.id);

                              const hasScore =
                                fx.played && fx.home_goals !== null && fx.away_goals !== null;
                              const uGoals = hasScore
                                ? fx.is_home
                                  ? fx.home_goals!
                                  : fx.away_goals!
                                : linkedPm?.user_goals ?? null;
                              const oGoals = hasScore
                                ? fx.is_home
                                  ? fx.away_goals!
                                  : fx.home_goals!
                                : linkedPm?.opp_goals ?? null;
                              const hasPens =
                                fx.played && fx.pen_home != null && fx.pen_away != null;
                              const uPen = hasPens ? (fx.is_home ? fx.pen_home! : fx.pen_away!) : null;
                              const oPen = hasPens ? (fx.is_home ? fx.pen_away! : fx.pen_home!) : null;
                              const resTone =
                                uGoals !== null && oGoals !== null
                                  ? uGoals > oGoals || (uGoals === oGoals && uPen !== null && oPen !== null && uPen > oPen)
                                    ? "win"
                                    : uGoals < oGoals || (uGoals === oGoals && uPen !== null && oPen !== null && uPen < oPen)
                                      ? "loss"
                                      : "draw"
                                  : "upcoming";

                              const openMatch = () => {
                                if (linkedPm) {
                                  setSelectedPlayedMatch({
                                    ...linkedPm,
                                    comp_name:
                                      linkedPm.comp_name && linkedPm.comp_name !== "Partido disputado"
                                        ? linkedPm.comp_name
                                        : fx.comp_name,
                                    home_team_name: fx.home_name,
                                    away_team_name: fx.away_name,
                                    is_home: fx.is_home,
                                    user_goals: uGoals ?? null,
                                    opp_goals: oGoals ?? null,
                                  });
                                } else if (hasScore) {
                                  setSelectedPlayedMatch({
                                    id: -(fx.year * 10000 + fx.month * 100 + fx.day),
                                    season_label: getCurrentSeasonLabel(),
                                    match_date_int: fx.year * 10000 + fx.month * 100 + fx.day,
                                    match_date: `${fx.day}/${fx.month}/${fx.year}`,
                                    comp_id: 0,
                                    comp_name: fx.comp_name,
                                    user_team_name: liveState?.user_team_name ?? "Mi Club",
                                    home_team_name: fx.home_name,
                                    away_team_name: fx.away_name,
                                    user_goals: uGoals ?? null,
                                    opp_goals: oGoals ?? null,
                                    is_home: fx.is_home,
                                    source: "fixture_mem",
                                    players: [],
                                  });
                                }
                              };

                              const penSuffix =
                                hasPens && fx.pen_home != null && fx.pen_away != null
                                  ? ` (${fx.pen_home}-${fx.pen_away}p)`
                                  : "";
                              const displayScore =
                                uGoals !== null && oGoals !== null
                                  ? fx.is_home
                                    ? `${uGoals}-${oGoals}${penSuffix}`
                                    : `${oGoals}-${uGoals}${penSuffix}`
                                  : fx.match_time ?? (fx.is_home ? "CASA" : "FUERA");

                              const compLow = (fx.comp_name || "").toLowerCase();
                              const compMeta = compLow.includes("champions")
                                ? { cls: "comp-ucl", label: "UCL" }
                                : compLow.includes("europa") || compLow.includes("conference")
                                  ? { cls: "comp-ucl", label: "UEL" }
                                  : compLow.includes("super") || compLow.includes("community shield")
                                    ? { cls: "comp-super", label: "SUP" }
                                    : /copa|cup|pokal|coupe|coppa|taça/.test(compLow)
                                      ? { cls: "comp-cup", label: "COPA" }
                                      : { cls: "comp-liga", label: "LIGA" };

                              cards.push(
                                <button
                                  key={`fx-${fi}`}
                                  type="button"
                                  className={`cal-match-card tone-${resTone} ${compMeta.cls}`}
                                  disabled={!linkedPm && !hasScore}
                                  onClick={openMatch}
                                  onContextMenu={(e) => {
                                    e.preventDefault();
                                    setCalCtxMenu({
                                      x: e.clientX,
                                      y: e.clientY,
                                      fx,
                                      pm: linkedPm ?? null,
                                    });
                                  }}
                                  title={`${fx.comp_name} · ${fx.home_name} vs ${fx.away_name} (${fx.is_home ? "En casa" : "Fuera de casa"})${fx.match_time ? ` · ${fx.match_time}` : ""} · Clic derecho para opciones`}
                                >
                                  <span className={`cal-comp-tag ${compMeta.cls}`}>{compMeta.label}</span>
                                  <div className="cal-match-top">
                                    {crest ? (
                                      <img src={crest} alt="" className="cal-match-crest" />
                                    ) : (
                                      <span className="cal-match-loc">{fx.is_home ? "L" : "V"}</span>
                                    )}
                                    <span
                                      className={`cal-match-score${uGoals === null || oGoals === null ? " is-time" : ""}`}
                                    >
                                      {displayScore}
                                    </span>
                                  </div>
                                  <span className="cal-match-rival">
                                    {fx.is_home ? "CASA" : "FUERA"} · {rivalName}
                                  </span>
                                </button>
                              );
                            }

                            if (dayFixtures.length === 0) {
                              for (const pm of dayPlayed) {
                                if (matchedPmIds.has(pm.id)) continue;
                                const hasScore = pm.user_goals !== null && pm.opp_goals !== null;
                                const resTone = hasScore
                                  ? pm.user_goals! > pm.opp_goals!
                                    ? "win"
                                    : pm.user_goals! < pm.opp_goals!
                                      ? "loss"
                                      : "draw"
                                  : "played";
                                cards.push(
                                  <button
                                    key={`pm-${pm.id}`}
                                    type="button"
                                    className={`cal-match-card tone-${resTone}`}
                                    onClick={() => setSelectedPlayedMatch(pm)}
                                    title={`${pm.match_date} · ${pm.comp_name} (clic para ver estadísticas y minutos)`}
                                  >
                                    <span className="cal-match-rival">{pm.comp_name}</span>
                                    <span className="cal-match-score">
                                      {hasScore ? `${pm.user_goals}-${pm.opp_goals}` : `${pm.players.length}j`}
                                    </span>
                                  </button>
                                );
                              }
                            }
                            return cards;
                          })()}
                        </div>
                      );
                    })}
                  </div>

                  <div className="cal-footer-bar">
                    <div className="cal-legend-row">
                      <strong>Leyenda:</strong>
                      <span>
                        <i className="cal-legend-dot" style={{ background: "#10b981" }} />
                        {userLeagueName ?? "Liga"}
                      </span>
                      <span>
                        <i className="cal-legend-dot" style={{ background: "#38bdf8" }} />
                        Europa
                      </span>
                      <span>
                        <i className="cal-legend-dot" style={{ background: "#f59e0b" }} />
                        Copa
                      </span>
                      <span>
                        <i className="cal-legend-dot" style={{ background: "#a855f7" }} />
                        Supercopa
                      </span>
                    </div>
                    <div className="cal-legend-row">
                      <strong>Fechas clave de mercado:</strong>
                      <span>Verano: 15 Jun – 31 Ago (Deadline 24h)</span>
                      <span>·</span>
                      <span>Invierno: 1 Ene – 31 Ene (Deadline 24h)</span>
                    </div>
                  </div>
                </div>

                <div className="card form-stack">
                  <div style={{ borderBottom: "1px solid var(--border)", paddingBottom: 10 }}>
                    <h3 className="profile-section-title" style={{ marginBottom: 6 }}>
                      Próximos Partidos
                    </h3>
                    {(() => {
                      const upcoming = getUpcomingFixtures(fixtures, cd ?? null, 12);
                      if (upcoming.length === 0) {
                        return (
                          <p className="muted" style={{ margin: 0, fontSize: "0.84rem" }}>
                            Pulsa <strong>Sincronizar FC 25</strong> en tu Modo Carrera para cargar los
                            próximos partidos reales de la temporada.
                          </p>
                        );
                      }
                      return (
                        <ul className="fixture-list" style={{ maxHeight: 320, overflowY: "auto" }}>
                          {upcoming.map((fx, idx) => {
                            const rId = fx.is_home ? fx.away_team_id : fx.home_team_id;
                            const rCrest = getCrestUrl(assets, rId);
                            return (
                              <li
                                key={idx}
                                className="fixture-item"
                                onContextMenu={(e) => {
                                  e.preventDefault();
                                  setCalCtxMenu({ x: e.clientX, y: e.clientY, fx, pm: null });
                                }}
                              >
                                <div className="fixture-item-top">
                                  <span>
                                    {fx.day}/{fx.month}/{fx.year}
                                    {fx.match_time ? ` · ${fx.match_time}` : ""}
                                  </span>
                                  <span>{fx.comp_name}</span>
                                </div>
                                <div className="team-cell">
                                  {rCrest && <img src={rCrest} alt="" className="club-crest-xs" />}
                                  <strong>
                                    {fx.home_name} vs {fx.away_name}
                                  </strong>
                                </div>
                              </li>
                            );
                          })}
                        </ul>
                      );
                    })()}
                  </div>

                  <div>
                    <h3 className="profile-section-title" style={{ marginBottom: 6 }}>
                      Partidos Disputados ({playedMatches.length})
                    </h3>
                    {playedMatches.length === 0 ? (
                      <p className="muted" style={{ margin: 0, fontSize: "0.84rem" }}>
                        Cada partido que completes en EA FC 25 se guardará aquí automáticamente con su
                        marcador, goleadores, asistentes y minutos reales.
                      </p>
                    ) : (
                      <ul className="fixture-list" style={{ maxHeight: 320, overflowY: "auto" }}>
                        {playedMatches.map((pm) => {
                          const linkedFx = fixtures.find(
                            (fx) =>
                              fx.year * 10000 + fx.month * 100 + fx.day === pm.match_date_int &&
                              ((fx.home_name === pm.home_team_name && fx.away_name === pm.away_team_name) ||
                                fx.comp_name === pm.comp_name)
                          );
                          const uGoals =
                            pm.user_goals !== null
                              ? pm.user_goals
                              : linkedFx && linkedFx.played && linkedFx.home_goals !== null && linkedFx.away_goals !== null
                                ? linkedFx.is_home
                                  ? linkedFx.home_goals
                                  : linkedFx.away_goals
                                : null;
                          const oGoals =
                            pm.opp_goals !== null
                              ? pm.opp_goals
                              : linkedFx && linkedFx.played && linkedFx.home_goals !== null && linkedFx.away_goals !== null
                                ? linkedFx.is_home
                                  ? linkedFx.away_goals
                                  : linkedFx.home_goals
                                : null;
                          const hasScore = uGoals !== null && oGoals !== null;
                          const isBackfill = pm.source === "pmrh_backfill";
                          const rivalId = linkedFx
                            ? linkedFx.is_home
                              ? linkedFx.away_team_id
                              : linkedFx.home_team_id
                            : null;
                          const rivalCrest = getCrestUrl(assets, rivalId);
                          const scorers = pm.players.filter((p) => p.goals > 0);
                          const isHomeFlag = linkedFx ? linkedFx.is_home : pm.is_home !== false;
                          const scoreLabel = hasScore
                            ? isHomeFlag
                              ? `${uGoals} - ${oGoals}`
                              : `${oGoals} - ${uGoals}`
                            : `${pm.players.length} jug.`;
                          return (
                            <li
                              key={pm.id}
                              className="fixture-item is-clickable"
                              onClick={() =>
                                setSelectedPlayedMatch(
                                  linkedFx
                                    ? {
                                        ...pm,
                                        comp_name:
                                          pm.comp_name !== "Partido disputado"
                                            ? pm.comp_name
                                            : linkedFx.comp_name,
                                        home_team_name: linkedFx.home_name,
                                        away_team_name: linkedFx.away_name,
                                        is_home: linkedFx.is_home,
                                        user_goals: uGoals ?? null,
                                        opp_goals: oGoals ?? null,
                                      }
                                    : pm
                                )
                              }
                            >
                              <div className="fixture-item-top">
                                <span>
                                  {pm.match_date} · {isHomeFlag ? "Casa" : "Fuera"}
                                </span>
                                <span>
                                  {linkedFx ? linkedFx.comp_name : isBackfill ? "Histórico · Min/Nota" : pm.comp_name}
                                </span>
                              </div>
                              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8 }}>
                                <div className="team-cell">
                                  {rivalCrest && <img src={rivalCrest} alt="" className="club-crest-xs" />}
                                  <strong>
                                    {linkedFx
                                      ? `${linkedFx.home_name} vs ${linkedFx.away_name}`
                                      : pm.home_team_name && pm.away_team_name
                                        ? `${pm.home_team_name} vs ${pm.away_team_name}`
                                        : pm.user_team_name}
                                  </strong>
                                </div>
                                <span
                                  className={
                                    hasScore
                                      ? `cal-score-pill tone-${uGoals! > oGoals! ? "win" : uGoals! < oGoals! ? "loss" : "draw"}`
                                      : "badge-soft"
                                  }
                                >
                                  {scoreLabel}
                                </span>
                              </div>
                              {scorers.length > 0 && (
                                <small className="muted" style={{ display: "block", marginTop: 3 }}>
                                  Goles:{" "}
                                  {scorers
                                    .map((s) =>
                                      s.goals > 1 ? `${s.player_name} (${s.goals})` : s.player_name
                                    )
                                    .join(", ")}
                                </small>
                              )}
                            </li>
                          );
                        })}
                      </ul>
                    )}
                  </div>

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

                </div>
              </div>
            </section>
          );
        })()}

        {activeTab === "rules" && (
          <section
            className="panel-scroll"
            style={{ display: "flex", flexDirection: "column", gap: 18, maxWidth: 1120, width: "100%", margin: "0 auto" }}
          >
            <div
              className="card"
              style={{
                display: "flex",
                alignItems: "center",
                justifyContent: "space-between",
                flexWrap: "wrap",
                gap: 12,
                padding: "14px 18px",
              }}
            >
              <div>
                <h2 style={{ margin: 0 }}>Ajustes de Touchline FC</h2>
                <small className="muted">
                  Configuración general, simulación de ligas y motor de gameplay en caliente.
                </small>
              </div>
              <div className="pill-select" role="tablist" aria-label="Secciones de ajustes">
                <button
                  type="button"
                  role="tab"
                  aria-selected={settingsSubTab === "general"}
                  className={settingsSubTab === "general" ? "active" : ""}
                  onClick={() => setSettingsSubTab("general")}
                >
                  ⚙️ General y Puente
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={settingsSubTab === "world_sim"}
                  className={settingsSubTab === "world_sim" ? "active" : ""}
                  onClick={() => setSettingsSubTab("world_sim")}
                >
                  🌍 OVR, Vestuario & Economía
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={settingsSubTab === "gameplay_mod"}
                  className={settingsSubTab === "gameplay_mod" ? "active" : ""}
                  onClick={() => setSettingsSubTab("gameplay_mod")}
                >
                  🎮 Motor & Gameplay Mod
                </button>
              </div>
            </div>

            {settingsSubTab === "gameplay_mod" ? (
              (() => {
                const cd = liveState?.career_date;
                const cdInt = cd ? cd.year * 10000 + cd.month * 100 + cd.day : 0;
                const allFx = selectFixtures(cachedFixtures, liveState?.fixtures);
                const fxDateInt = (f: (typeof allFx)[number]) =>
                  f.year * 10000 + f.month * 100 + f.day;
                const nextFx =
                  allFx
                    .filter((f) => !f.played && (cdInt === 0 || fxDateInt(f) >= cdInt))
                    .sort((a, b) => fxDateInt(a) - fxDateInt(b))[0] ?? null;
                const uTid = liveState?.user_team_id ?? 0;
                const uNameLow = (liveState?.user_team_name ?? "").toLowerCase();
                const isHome = nextFx
                  ? nextFx.home_team_id === uTid ||
                    (uNameLow !== "" && nextFx.home_name.toLowerCase() === uNameLow)
                  : true;
                const oppId = nextFx ? (isHome ? nextFx.away_team_id : nextFx.home_team_id) : 0;
                const oppName = nextFx ? (isHome ? nextFx.away_name : nextFx.home_name) : "";
                const oppOvr =
                  (oppId ? teams.find((t) => t.ea_team_id === oppId)?.ovr : undefined) ??
                  (oppName
                    ? teams.find((t) => t.name.toLowerCase() === oppName.toLowerCase())?.ovr
                    : undefined) ??
                  78;
                const userOvr = Number(squadStats.avgOvr) || 80;
                const morales = (liveState?.squad ?? [])
                  .map((p) => Number(p.morale))
                  .filter((m) => Number.isFinite(m) && m > 0);
                const avgSquadMorale =
                  morales.length > 0
                    ? Math.round(morales.reduce((a, b) => a + b, 0) / morales.length)
                    : 75;
                const nextCtx = nextFx
                  ? {
                      opponent_name: oppName || "Rival",
                      opponent_ovr: oppOvr,
                      user_ovr: Math.round(userOvr),
                      is_home: isHome,
                      comp_name: nextFx.comp_name || "Partido oficial",
                      squad_morale: avgSquadMorale,
                    }
                  : null;
                return (
                  <GameplayModPanel
                    nextMatchContext={nextCtx}
                    inCareerMode={Boolean(liveState?.in_cm)}
                    onApplyGameplayLive={() => {
                      void sendBridgeAction("apply_gameplay_mod");
                    }}
                  />
                );
              })()
            ) : settingsSubTab === "world_sim" ? (
              <WorldSimulationEnginesPanel
                seasonLabel={getCurrentSeasonLabel()}
                inCareerMode={Boolean(liveState?.in_cm)}
                onAfterApply={() => {
                  setMarketRefreshTick((t) => t + 1);
                  void invoke<InboxMessage[]>("list_inbox_messages")
                    .then((msgs) => setInboxMessages(msgs))
                    .catch(() => {});
                }}
              />
            ) : (
              <div className="cards-grid">
                <div className="card form-stack">
                  <h3>Preferencias Generales</h3>
              <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", flexWrap: "wrap", gap: 12 }}>
                <div>
                  <strong>Rama de Competición (Base de Datos y Ligas)</strong>
                  <small className="muted" style={{ display: "block", marginTop: 2 }}>
                    Cambia entre fútbol masculino y femenino en el mercado, directorio y clasificaciones.
                  </small>
                </div>
                <div className="pill-select" role="group" aria-label="Rama de competición">
                  <button
                    type="button"
                    className={genderMode === 0 ? "active" : ""}
                    onClick={() => {
                      setGenderMode(0);
                      setSelectedLeague(null);
                      setSelectedTeam(null);
                      void refreshNews(0);
                    }}
                  >
                    ♂ Fútbol Masculino
                  </button>
                  <button
                    type="button"
                    className={genderMode === 1 ? "active" : ""}
                    onClick={() => {
                      setGenderMode(1);
                      setSelectedLeague(null);
                      setSelectedTeam(null);
                      void refreshNews(1);
                    }}
                  >
                    ♀ Fútbol Femenino
                  </button>
                </div>
              </div>

              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  flexWrap: "wrap",
                  gap: 12,
                  paddingTop: 10,
                  borderTop: "1px solid var(--border)",
                }}
              >
                <div>
                  <strong>Simular ligas</strong>
                  <small className="muted" style={{ display: "block", marginTop: 2 }}>
                    Si está activado, Touchline FC simula de forma determinista las ligas extranjeras y estadísticas que EA FC 25 no tenga cargadas en RAM ni en el save.
                  </small>
                </div>
                <div className="pill-select" role="group" aria-label="Simular ligas">
                  <button
                    type="button"
                    className={enableLeagueSim ? "active" : ""}
                    onClick={() => {
                      setEnableLeagueSim(true);
                      void saveCareerPref("enable_league_sim", "1");
                      const cd = liveState?.career_date;
                      const cdInt = cd ? cd.year * 10000 + cd.month * 100 + cd.day : undefined;
                      invoke<LiveLeagueStanding[]>("sync_live_standings_cache", {
                        seasonLabel: getCurrentSeasonLabel(),
                        standings: [],
                        currentDateInt: cdInt,
                        userLeagueId: liveState?.user_league_id ?? undefined,
                        enableSimulation: true,
                      })
                        .then((rows) => {
                          if (rows.length > 0) setCachedStandings(rows);
                        })
                        .catch(() => {});
                    }}
                  >
                    Activado
                  </button>
                  <button
                    type="button"
                    className={!enableLeagueSim ? "active" : ""}
                    onClick={() => {
                      setEnableLeagueSim(false);
                      void saveCareerPref("enable_league_sim", "0");
                    }}
                  >
                    Desactivado
                  </button>
                </div>
              </div>
            </div>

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
              </div>
            )}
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
                onClick={async () => {
                  const p = ctxMenu.squadPlayer!;
                  setCtxMenu(null);
                  if (!window.confirm(`¿Liberar a ${p.name ?? p.playerid}?`)) return;
                  const ok = await sendBridgeAction("release_player", { ea_player_id: p.playerid });
                  if (!ok) return;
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
                disabled={isManagingNationalTeam}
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
                disabled={isManagingNationalTeam}
                onClick={() => {
                  const p = ctxMenu.marketPlayer!;
                  setCtxMenu(null);
                  if (isManagingNationalTeam) return;
                  if (p.ea_player_id && pendingTransferByPid.has(p.ea_player_id)) {
                    const existing = pendingTransferByPid.get(p.ea_player_id)!;
                    setNoticeModal({
                      tone: "warning",
                      title: "Acuerdo ya cerrado",
                      message: `Ya existe un preacuerdo cerrado por ${p.full_name}.`,
                      details: [
                        `Fecha efectiva: ${existing.effective_date} (${existing.from_team_name} → ${existing.to_team_name}).`,
                        "Puedes revisarlo o cancelarlo desde HUB de Fichajes → Historial.",
                      ],
                    });
                    return;
                  }
                  if (!p.ea_team_id || p.ea_team_id === 111592 || p.ea_team_id === 131368 || p.team_name.toLowerCase().includes("agente")) {
                    setNoticeModal({ tone: "warning", title: "Agente libre", message: "Un agente libre no se puede pedir cedido: fíchalo directamente." });
                    return;
                  }
                  if (liveState?.user_team_id && p.ea_team_id === liveState.user_team_id) {
                    setNoticeModal({ tone: "warning", title: "Jugador de tu plantilla", message: "Ya es de tu club." });
                    return;
                  }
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
              {ctxMenu.marketPlayer.ea_player_id &&
                (!liveState?.user_team_id ||
                  ctxMenu.marketPlayer.ea_team_id !== liveState.user_team_id) &&
                (() => {
                  const inWl = watchlist.some(
                    (w) => w.ea_player_id === ctxMenu.marketPlayer!.ea_player_id
                  );
                  return (
                    <button
                      type="button"
                      onClick={() => {
                        const p = ctxMenu.marketPlayer!;
                        setCtxMenu(null);
                        toggleWatchlistPlayer(p);
                      }}
                    >
                      {inWl ? "★ Quitar de lista de interés" : "☆ Añadir a lista de interés"}
                    </button>
                  );
                })()}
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
            {(() => {
              const win = getNextTransferWindow(liveState?.career_date);
              const isFreeOrigin =
                !transferModal.player.ea_team_id ||
                transferModal.player.ea_team_id === 111592 ||
                transferModal.player.ea_team_id === 131368 ||
                transferModal.player.team_name.toLowerCase().includes("agente");
              if (transferModal.mode !== "renew" && !win.open && !isFreeOrigin) {
                return (
                  <div
                    className="neg-msg"
                    style={{
                      marginBottom: 10,
                      borderColor: "rgba(245, 158, 11, 0.45)",
                      color: "#fbbf24",
                    }}
                  >
                    Ventana de fichajes cerrada · Puedes cerrar el acuerdo hoy y se ejecutará en EA FC 25 el{" "}
                    <strong>{win.effectiveDate}</strong>.
                  </div>
                );
              }
              return null;
            })()}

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

                {transferModal.releaseClause > 0 && (
                  <div
                    className="card"
                    style={{
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "space-between",
                      flexWrap: "wrap",
                      gap: 10,
                      padding: "10px 14px",
                      borderColor: "rgba(251, 191, 36, 0.5)",
                      background: "rgba(251, 191, 36, 0.08)",
                    }}
                  >
                    <div>
                      <strong>Cláusula de rescisión activa: {formatMoney(transferModal.releaseClause)}</strong>
                      <small className="muted" style={{ display: "block" }}>
                        Si la abonas, {transferModal.player.team_name} no puede bloquear el traspaso.
                      </small>
                    </div>
                    <button
                      type="button"
                      onClick={() =>
                        setTransferModal({
                          ...transferModal,
                          fee: transferModal.releaseClause,
                          sellOnPct: 0,
                        })
                      }
                    >
                      Pagar cláusula ({formatMoney(transferModal.releaseClause)})
                    </button>
                  </div>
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
                    <span>Cláusula de rescisión</span>
                    <div className="input-row" style={{ alignItems: "center", gap: 8 }}>
                      <strong className="money-big">
                        {transferModal.releaseClause > 0
                          ? formatMoney(transferModal.releaseClause)
                          : "Sin cláusula"}
                      </strong>
                      <input
                        type="number"
                        min={0}
                        step={500000}
                        value={transferModal.releaseClause}
                        onChange={(e) =>
                          setTransferModal({
                            ...transferModal,
                            releaseClause: Math.max(0, Number(e.target.value) || 0),
                          })
                        }
                        style={{ width: 135, textAlign: "right" }}
                        title="Escribir cláusula exacta en € (0 = sin cláusula)"
                      />
                    </div>
                  </div>
                  <input
                    type="range"
                    min={0}
                    max={Math.max(20_000_000, transferModal.player.market_value_est * 5)}
                    step={500000}
                    value={Math.min(
                      transferModal.releaseClause,
                      Math.max(20_000_000, transferModal.player.market_value_est * 5)
                    )}
                    onChange={(e) =>
                      setTransferModal({
                        ...transferModal,
                        releaseClause: Number(e.target.value),
                      })
                    }
                  />
                  <div className="step-btns">
                    {[
                      { label: "-10 M€", delta: -10_000_000 },
                      { label: "-2 M€", delta: -2_000_000 },
                      { label: "+2 M€", delta: 2_000_000 },
                      { label: "+10 M€", delta: 10_000_000 },
                      { label: "+25 M€", delta: 25_000_000 },
                    ].map((b) => (
                      <button
                        key={b.label}
                        type="button"
                        className="btn-step"
                        onClick={() =>
                          setTransferModal({
                            ...transferModal,
                            releaseClause: Math.max(0, transferModal.releaseClause + b.delta),
                          })
                        }
                      >
                        {b.label}
                      </button>
                    ))}
                  </div>
                  <div className="pill-select" style={{ marginTop: 6 }}>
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
                        Atajo {c.label}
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
                          release_clause: m.releaseClause > 0 ? m.releaseClause : null,
                          seller_team_id: m.player.ea_team_id ?? null,
                          ea_player_id: m.player.ea_player_id ?? null,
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
                    const win = getNextTransferWindow(liveState?.career_date);
                    const isFreeOrigin =
                      !m.player.ea_team_id ||
                      m.player.ea_team_id === 111592 ||
                      m.player.ea_team_id === 131368 ||
                      m.player.team_name.toLowerCase().includes("agente");
                    if (m.mode !== "renew" && !win.hasDate && !isFreeOrigin) {
                      setNoticeModal({
                        tone: "warning",
                        title: "Sincronización requerida",
                        message: "Sincroniza EA FC 25 para comprobar si la ventana de fichajes está abierta.",
                      });
                      return;
                    }
                    setTransferModal(null);
                    if (m.mode === "transfer") {
                      if (!win.open && !isFreeOrigin) {
                        try {
                          const updatedPending = await invoke<PendingTransferRow[]>(
                            "schedule_pending_transfer",
                            {
                              input: {
                                season_label: getCurrentSeasonLabel(),
                                agreed_date: win.agreedDate,
                                effective_date: win.effectiveDate,
                                effective_date_int: win.effectiveDateInt,
                                action: "transfer_player",
                                transfer_type: "signing",
                                ea_player_id: m.player.ea_player_id ?? 0,
                                db_player_id: m.player.id > 0 ? m.player.id : null,
                                player_name: m.player.full_name,
                                from_team_id: m.player.ea_team_id ?? null,
                                from_team_name: m.player.team_name ?? "Club origen",
                                to_team_id: liveState?.user_team_id ?? null,
                                to_team_name:
                                  liveState?.user_team_name ?? overview?.career_name ?? "Mi Club",
                                fee: m.fee,
                                signing_bonus: m.signingBonus,
                                wage: m.wage,
                                contract_years: m.years,
                                release_clause: m.releaseClause > 0 ? m.releaseClause : -1,
                                loan_months: 0,
                                buy_option_type: "none",
                                buy_option_fee: 0,
                                sell_on_pct: m.sellOnPct,
                                notes: `${m.years} años${
                                  m.sellOnPct > 0 ? ` · ${m.sellOnPct}% futura venta` : ""
                                }`,
                              },
                            }
                          );
                          setPendingTransfers(updatedPending);
                          setNoticeModal({
                            tone: "success",
                            title: "¡Acuerdo cerrado para el próximo mercado!",
                            message: `${m.player.full_name} se incorporará a ${
                              liveState?.user_team_name ?? "tu club"
                            } el ${win.effectiveDate}.`,
                            details: [
                              `Traspaso pactado: ${formatMoney(m.fee)}`,
                              `Salario: ${formatMoney(m.wage)}/sem · ${m.years} años`,
                              `El mercado está cerrado: seguirá en ${m.player.team_name} hasta el ${win.effectiveDate} y se ejecutará automáticamente al abrirse la ventana.`,
                            ],
                          });
                        } catch (err) {
                          setNoticeModal({
                            tone: "warning",
                            title: "No se pudo cerrar el preacuerdo",
                            message: String(err),
                          });
                        }
                        return;
                      }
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
                      if (!ok) return;
                      await invoke("record_transfer_in_db", {
                        playerId: m.player.id,
                        toEaTeamId: liveState?.user_team_id,
                        fee: m.fee,
                        wage: m.wage,
                        contractUntil: refYear + m.years,
                        seasonLabel: getCurrentSeasonLabel(),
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
                        contractYears: m.years,
                        sellOnPct: m.sellOnPct,
                        notes: `${m.years} años${m.sellOnPct > 0 ? ` · ${m.sellOnPct}% futura venta` : ""}`,
                      });
                      if (ok) {
                        setNoticeModal({
                          tone: "success",
                          title: "Fichaje: orden enviada a EA FC 25",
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
                      if (!ok) return;
                      await invoke("record_renewal_in_db", {
                        eaPlayerId: m.player.ea_player_id,
                        wage: m.wage,
                        contractUntil: nextYear,
                      }).catch(() => {});
                      if (ok) {
                        setNoticeModal({
                          tone: "success",
                          title: "Renovación: orden enviada a EA FC 25",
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
                      if (!win.open && !isFreeOrigin) {
                        try {
                          const updatedPending = await invoke<PendingTransferRow[]>(
                            "schedule_pending_transfer",
                            {
                              input: {
                                season_label: getCurrentSeasonLabel(),
                                agreed_date: win.agreedDate,
                                effective_date: win.effectiveDate,
                                effective_date_int: win.effectiveDateInt,
                                action: "loan_player",
                                transfer_type: "loan_in",
                                ea_player_id: m.player.ea_player_id ?? 0,
                                db_player_id: m.player.id > 0 ? m.player.id : null,
                                player_name: m.player.full_name,
                                from_team_id: m.player.ea_team_id ?? null,
                                from_team_name: m.player.team_name ?? "Club origen",
                                to_team_id: liveState?.user_team_id ?? null,
                                to_team_name:
                                  liveState?.user_team_name ?? overview?.career_name ?? "Mi Club",
                                fee: 0,
                                signing_bonus: 0,
                                wage: m.player.wage_est,
                                contract_years: 1,
                                release_clause: -1,
                                loan_months: m.loanMonths,
                                buy_option_type: "none",
                                buy_option_fee: 0,
                                sell_on_pct: 0,
                                notes: `Cesión ${m.loanMonths} meses`,
                              },
                            }
                          );
                          setPendingTransfers(updatedPending);
                          setNoticeModal({
                            tone: "success",
                            title: "¡Cesión acordada para el próximo mercado!",
                            message: `${m.player.full_name} llegará cedido a ${
                              liveState?.user_team_name ?? "tu club"
                            } el ${win.effectiveDate}.`,
                            details: [
                              `Duración de la cesión: ${m.loanMonths} meses`,
                              `Mercado cerrado: permanecerá en ${m.player.team_name} hasta el ${win.effectiveDate}.`,
                            ],
                          });
                        } catch (err) {
                          setNoticeModal({
                            tone: "warning",
                            title: "No se pudo cerrar el preacuerdo",
                            message: String(err),
                          });
                        }
                        return;
                      }
                      const ok = await sendBridgeAction("loan_player", {
                        ea_player_id: m.player.ea_player_id,
                        to_team_id: liveState?.user_team_id,
                        from_team_id: m.player.ea_team_id ?? 0,
                        loan_months: m.loanMonths,
                      });
                      if (!ok) return;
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
                        loanMonths: m.loanMonths,
                        notes: `Cesión ${m.loanMonths} meses`,
                      });
                      if (ok) {
                        setNoticeModal({
                          tone: "success",
                          title: "Cesión: orden enviada a EA FC 25",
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
                  {(() => {
                    if (
                      transferModal.mode === "transfer" &&
                      liveState?.transfer_budget !== null &&
                      liveState?.transfer_budget !== undefined &&
                      transferModal.fee + transferModal.signingBonus >
                        liveState.transfer_budget
                    ) {
                      return "Presupuesto insuficiente";
                    }
                    const win = getNextTransferWindow(liveState?.career_date);
                    const isFreeOrigin =
                      !transferModal.player.ea_team_id ||
                      transferModal.player.ea_team_id === 111592 ||
                      transferModal.player.ea_team_id === 131368 ||
                      transferModal.player.team_name.toLowerCase().includes("agente");
                    if (transferModal.mode !== "renew" && !win.open && !isFreeOrigin) {
                      return `Acordar para ${win.effectiveDate}`;
                    }
                    return "Firmar y Ejecutar en EA FC 25";
                  })()}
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
            <div className="card modal" onClick={(e) => e.stopPropagation()} style={{ width: 520 }}>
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
                    if (detailPlayer?.ea_player_id === pid) {
                      setDetailPlayer((prev) =>
                        prev ? { ...prev, jersey_number: parsedNum } : prev
                      );
                    }
                    await invoke("update_player_jerseys_in_db", {
                      updates: [[pid, parsedNum]],
                    }).catch(() => {});
                    setMarketRefreshTick((t) => t + 1);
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
          <div className="card modal" onClick={(e) => e.stopPropagation()} style={{ width: 540 }}>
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

            {(() => {
              const win = getNextTransferWindow(liveState?.career_date);
              if (!win.open) {
                return (
                  <div
                    className="neg-msg"
                    style={{
                      marginBottom: 10,
                      borderColor: "rgba(245, 158, 11, 0.45)",
                      color: "#fbbf24",
                    }}
                  >
                    Ventana de fichajes cerrada · El acuerdo se ejecutará en EA FC 25 al abrirse el mercado el{" "}
                    <strong>{win.effectiveDate}</strong>.
                  </div>
                );
              }
              return null;
            })()}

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

            {(() => {
              const m = incomingTransferModal;
              const clausePaid =
                m.releaseClause != null &&
                m.releaseClause > 0 &&
                (m.currentOffer >= m.releaseClause ||
                  (m.status === "agreed" && m.askedFee >= m.releaseClause));
              if (!clausePaid) return null;
              const res = m.clauseResult;
              return (
                <div
                  className="neg-msg"
                  style={{
                    marginBottom: 12,
                    borderColor: "rgba(245, 158, 11, 0.55)",
                    color: "#fde68a",
                  }}
                >
                  <strong>⚠ Cláusula pagada ({formatMoney(m.releaseClause!)}).</strong>{" "}
                  No puedes bloquear la venta, pero aún puedes hablar con {m.playerName} para
                  convencerle de quedarse: renovándole ahora o prometiéndole la renovación.
                  Él decide según su moral, minutos, rol y la mejora que le ofrezcas.
                  {!res && (
                    <div className="form-stack" style={{ marginTop: 10 }}>
                      <div className="pill-select">
                        <button
                          type="button"
                          className={m.clauseKind === "renewal" ? "active" : ""}
                          onClick={() =>
                            setIncomingTransferModal((prev) =>
                              prev ? { ...prev, clauseKind: "renewal" } : null
                            )
                          }
                        >
                          Renovar ahora
                        </button>
                        <button
                          type="button"
                          className={m.clauseKind === "promise_renewal" ? "active" : ""}
                          onClick={() =>
                            setIncomingTransferModal((prev) =>
                              prev ? { ...prev, clauseKind: "promise_renewal" } : null
                            )
                          }
                        >
                          Prometer renovación
                        </button>
                      </div>
                      <label>
                        Salario ofrecido ({formatMoney(m.clauseWage)}/sem · ahora{" "}
                        {formatMoney(m.playerWage)}/sem)
                        <input
                          type="range"
                          min={Math.max(1000, Math.round(m.playerWage * 0.8))}
                          max={Math.round(m.playerWage * 2)}
                          step={500}
                          value={m.clauseWage}
                          onChange={(e) =>
                            setIncomingTransferModal((prev) =>
                              prev ? { ...prev, clauseWage: Number(e.target.value) } : null
                            )
                          }
                        />
                      </label>
                      <div className="input-row" style={{ flexWrap: "wrap", gap: 12 }}>
                        <label>
                          Años{" "}
                          <select
                            value={m.clauseYears}
                            onChange={(e) =>
                              setIncomingTransferModal((prev) =>
                                prev ? { ...prev, clauseYears: Number(e.target.value) } : null
                              )
                            }
                          >
                            {[2, 3, 4, 5, 6].map((y) => (
                              <option key={y} value={y}>
                                {y}
                              </option>
                            ))}
                          </select>
                        </label>
                        {m.clauseKind === "renewal" && (
                          <label>
                            Nueva cláusula{" "}
                            <input
                              type="number"
                              min={m.releaseClause!}
                              step={1000000}
                              value={m.clauseNewClause}
                              style={{ width: 140, textAlign: "right" }}
                              onChange={(e) =>
                                setIncomingTransferModal((prev) =>
                                  prev
                                    ? {
                                        ...prev,
                                        clauseNewClause: Math.max(
                                          prev.releaseClause ?? 0,
                                          Number(e.target.value) || 0
                                        ),
                                      }
                                    : null
                                )
                              }
                            />
                          </label>
                        )}
                      </div>
                      <button
                        type="button"
                        onClick={async () => {
                          const cd = liveState?.career_date;
                          const squadNow = liveState?.squad ?? [];
                          const topOvrs = squadNow
                            .map((p) => p.ovr ?? 0)
                            .filter((o) => o > 0)
                            .sort((x, y) => y - x)
                            .slice(0, 11);
                          try {
                            const view = await invoke<ConversationView>(
                              "start_player_conversation",
                              {
                                eaPlayerId: m.eaPlayerId,
                                playerName: m.playerName,
                                topic: "clause_stay",
                                inGameDate: cd
                                  ? `${cd.day}/${cd.month}/${cd.year}`
                                  : `1/8/${refYear}`,
                                player:
                                  squadNow.find((p) => p.playerid === m.eaPlayerId) ?? null,
                                squad: squadNow,
                                clause: {
                                  buyerTeamId: m.buyerTeamId,
                                  buyerTeamName: m.buyerTeamName,
                                  buyerOvr: m.buyerOvr,
                                  userTeamOvr: topOvrs.length
                                    ? Math.round(
                                        topOvrs.reduce((acc, o) => acc + o, 0) / topOvrs.length
                                      )
                                    : null,
                                  clauseFee: m.releaseClause,
                                  offerKind: m.clauseKind,
                                  offeredWage: m.clauseWage,
                                  offeredYears: m.clauseYears,
                                  newClause: m.clauseNewClause,
                                },
                              }
                            );
                            setConversation({ view, clause: true });
                          } catch (err) {
                            setNoticeModal({
                              tone: "warning",
                              title: "No se pudo hablar con el jugador",
                              message: String(err),
                            });
                          }
                        }}
                      >
                        Hablar con {m.playerName} para que se quede
                      </button>
                    </div>
                  )}
                  {res && (
                    <div style={{ marginTop: 10 }}>
                      <p style={{ margin: "0 0 6px" }}>
                        <strong>{res.stays ? "✅ Se queda." : "❌ Se va."}</strong> «{res.reply}»
                      </p>
                      <small className="muted">
                        {res.context_note} Probabilidad estimada de quedarse: {res.stay_score}%.
                      </small>
                      {res.stays && (
                        <div style={{ marginTop: 10 }}>
                          <button
                            type="button"
                            onClick={async () => {
                              if (m.clauseKind === "renewal" && !m.clauseApplied) {
                                const nextYear = refYear + m.clauseYears;
                                const ok = await sendBridgeAction("renew_contract", {
                                  ea_player_id: m.eaPlayerId,
                                  contract_until: nextYear,
                                  wage: m.clauseWage,
                                  release_clause: res.new_clause,
                                });
                                if (!ok) return;
                                await invoke("record_renewal_in_db", {
                                  eaPlayerId: m.eaPlayerId,
                                  wage: m.clauseWage,
                                  contractUntil: nextYear,
                                }).catch(() => {});
                              }
                              await updateInboxStatus(m.msg.id, "rejected");
                              setIncomingTransferModal(null);
                              setNoticeModal({
                                tone: "success",
                                title:
                                  m.clauseKind === "renewal"
                                    ? "Renovación: orden enviada a EA FC 25"
                                    : "Se queda con promesa de renovación",
                                message:
                                  m.clauseKind === "renewal"
                                    ? `${m.playerName} renueva hasta ${refYear + m.clauseYears} con cláusula de ${formatMoney(res.new_clause)} y no sale al ${m.buyerTeamName}.`
                                    : `${m.playerName} rechaza salir al ${m.buyerTeamName}; promesa de renovación registrada (90 días para cumplirla).`,
                              });
                              refreshInbox();
                              refreshNews();
                              refreshPromises();
                            }}
                          >
                            {m.clauseKind === "renewal"
                              ? "Aplicar renovación y cerrar"
                              : "Cerrar: se queda"}
                          </button>
                        </div>
                      )}
                      {!res.stays && (
                        <p className="muted" style={{ marginTop: 8 }}>
                          No ha aceptado quedarse: la salida por cláusula sigue adelante si
                          aceptas abajo.
                        </p>
                      )}
                    </div>
                  )}
                </div>
              );
            })()}


            {incomingTransferModal.status === "negotiating" &&
              !(incomingTransferModal.releaseClause && incomingTransferModal.currentOffer >= incomingTransferModal.releaseClause) && (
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
              {incomingTransferModal.status !== "rejected" && !incomingTransferModal.clauseResult?.stays && (
                <button
                  type="button"
                  onClick={async () => {
                    const m = incomingTransferModal;
                    const finalFee =
                      m.releaseClause && m.currentOffer >= m.releaseClause
                        ? m.releaseClause
                        : m.status === "agreed"
                          ? m.askedFee
                          : m.currentOffer;
                    const win = getNextTransferWindow(liveState?.career_date);
                    if (!win.hasDate) {
                      setNoticeModal({
                        tone: "warning",
                        title: "Sincronización requerida",
                        message: "Sincroniza EA FC 25 para comprobar si la ventana de mercado está abierta.",
                      });
                      return;
                    }
                    setIncomingTransferModal(null);
                    if (!win.open) {
                      try {
                        const updatedPending = await invoke<PendingTransferRow[]>(
                          "schedule_pending_transfer",
                          {
                            input: {
                              season_label: getCurrentSeasonLabel(),
                              agreed_date: win.agreedDate,
                              effective_date: win.effectiveDate,
                              effective_date_int: win.effectiveDateInt,
                              action: "sell_player",
                              transfer_type: "sale",
                              ea_player_id: m.eaPlayerId,
                              db_player_id: null,
                              player_name: m.playerName,
                              from_team_id: liveState?.user_team_id ?? null,
                              from_team_name:
                                liveState?.user_team_name ?? overview?.career_name ?? "Mi Club",
                              to_team_id: m.buyerTeamId,
                              to_team_name: m.buyerTeamName,
                              fee: finalFee,
                              signing_bonus: 0,
                              wage: m.playerWage,
                              contract_years: 4,
                              release_clause: -1,
                              loan_months: 0,
                              buy_option_type: "none",
                              buy_option_fee: 0,
                              sell_on_pct: m.sellOnPct,
                              notes:
                                m.sellOnPct > 0
                                  ? `${m.sellOnPct}% futura venta`
                                  : "Traspaso definitivo",
                            },
                          }
                        );
                        setPendingTransfers(updatedPending);
                        await updateInboxStatus(m.msg.id, "accepted");
                        setNoticeModal({
                          tone: "success",
                          title: "¡Venta acordada para el próximo mercado!",
                          message: `${m.playerName} saldrá rumbo al ${m.buyerTeamName} el ${win.effectiveDate}.`,
                          details: [
                            `Ingreso pactado: +${formatMoney(finalFee)}`,
                            m.sellOnPct > 0
                              ? `Cláusula de futura venta acordada: ${m.sellOnPct}%`
                              : "Sin cláusula de futura venta",
                            `El mercado está cerrado: seguirá en tu plantilla hasta el ${win.effectiveDate}.`,
                          ],
                        });
                      } catch (err) {
                        setNoticeModal({
                          tone: "warning",
                          title: "No se pudo cerrar el acuerdo",
                          message: String(err),
                        });
                      }
                      return;
                    }
                    const ok = await sendBridgeAction("sell_player", {
                      ea_player_id: m.eaPlayerId,
                      to_team_id: m.buyerTeamId,
                      from_team_id: liveState?.user_team_id ?? 0,
                      fee: finalFee,
                      wage: m.playerWage,
                      contract_years: 4,
                    });
                    if (!ok) return;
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
                      contractYears: 4,
                      sellOnPct: m.sellOnPct,
                      notes: m.sellOnPct > 0 ? `${m.sellOnPct}% futura venta` : "Traspaso definitivo",
                    });
                    if (ok) {
                      setNoticeModal({
                        tone: "success",
                        title: "Venta: orden enviada a EA FC 25",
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
                  {(() => {
                    const win = getNextTransferWindow(liveState?.career_date);
                    const amount = formatMoney(
                      incomingTransferModal.status === "agreed"
                        ? incomingTransferModal.askedFee
                        : incomingTransferModal.currentOffer
                    );
                    return win.open
                      ? `Aceptar ${amount}`
                      : `Acordar venta (${win.effectiveDate}) · ${amount}`;
                  })()}
                </button>
              )}

              {incomingTransferModal.status === "negotiating" && !(incomingTransferModal.releaseClause && incomingTransferModal.currentOffer >= incomingTransferModal.releaseClause) && (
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
                          release_clause:
                            (liveState?.squad ?? []).find((p) => p.playerid === m.eaPlayerId)
                              ?.release_clause ?? null,
                          buyer_team_id: m.buyerTeamId,
                          ea_player_id: m.eaPlayerId,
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
          <div className="card modal" onClick={(e) => e.stopPropagation()} style={{ width: 560 }}>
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

            {(() => {
              const win = getNextTransferWindow(liveState?.career_date);
              if (!win.open) {
                return (
                  <div
                    className="neg-msg"
                    style={{
                      marginBottom: 10,
                      borderColor: "rgba(245, 158, 11, 0.45)",
                      color: "#fbbf24",
                    }}
                  >
                    Ventana de fichajes cerrada · La cesión se ejecutará en EA FC 25 al abrirse el mercado el{" "}
                    <strong>{win.effectiveDate}</strong>.
                  </div>
                );
              }
              return null;
            })()}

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
                    const win = getNextTransferWindow(liveState?.career_date);
                    if (!win.hasDate) {
                      setNoticeModal({
                        tone: "warning",
                        title: "Sincronización requerida",
                        message: "Sincroniza EA FC 25 para comprobar si la ventana de mercado está abierta.",
                      });
                      return;
                    }
                    setIncomingLoanModal(null);
                    if (!win.open) {
                      try {
                        const loanNotes = `${m.loanMonths}m · ${finalSplit}% ficha${
                          m.buyOptionType !== "none"
                            ? ` · ${
                                m.buyOptionType === "mandatory" ? "Compra oblig." : "Opción compra"
                              } ${formatMoney(m.buyOptionFee)}`
                            : ""
                        }`;
                        const updatedPending = await invoke<PendingTransferRow[]>(
                          "schedule_pending_transfer",
                          {
                            input: {
                              season_label: getCurrentSeasonLabel(),
                              agreed_date: win.agreedDate,
                              effective_date: win.effectiveDate,
                              effective_date_int: win.effectiveDateInt,
                              action: "loan_player",
                              transfer_type: "loan_out",
                              ea_player_id: m.eaPlayerId,
                              db_player_id: null,
                              player_name: m.playerName,
                              from_team_id: liveState?.user_team_id ?? null,
                              from_team_name:
                                liveState?.user_team_name ?? overview?.career_name ?? "Mi Club",
                              to_team_id: m.buyerTeamId,
                              to_team_name: m.buyerTeamName,
                              fee: 0,
                              signing_bonus: 0,
                              wage: m.playerWage,
                              contract_years: 1,
                              release_clause: -1,
                              loan_months: m.loanMonths,
                              buy_option_type: m.buyOptionType,
                              buy_option_fee: m.buyOptionType !== "none" ? m.buyOptionFee : 0,
                              sell_on_pct: 0,
                              notes: loanNotes,
                            },
                          }
                        );
                        setPendingTransfers(updatedPending);
                        await updateInboxStatus(m.msg.id, "accepted");
                        setNoticeModal({
                          tone: "success",
                          title: "¡Cesión acordada para el próximo mercado!",
                          message: `${m.playerName} saldrá cedido al ${m.buyerTeamName} el ${win.effectiveDate}.`,
                          details: [
                            `Duración: ${m.loanMonths} meses`,
                            `Reparto salarial: ${finalSplit}% asumido por ${m.buyerTeamName}`,
                            m.buyOptionType === "none"
                              ? "Sin opción de compra"
                              : `${
                                  m.buyOptionType === "mandatory"
                                    ? "Compra obligatoria"
                                    : "Opción de compra"
                                }: ${formatMoney(m.buyOptionFee)}`,
                            `El mercado está cerrado: seguirá en tu plantilla hasta el ${win.effectiveDate}.`,
                          ],
                        });
                      } catch (err) {
                        setNoticeModal({
                          tone: "warning",
                          title: "No se pudo cerrar el preacuerdo",
                          message: String(err),
                        });
                      }
                      return;
                    }
                    const ok = await sendBridgeAction("loan_player", {
                      ea_player_id: m.eaPlayerId,
                      to_team_id: m.buyerTeamId,
                      from_team_id: liveState?.user_team_id ?? 0,
                      loan_months: m.loanMonths,
                    });
                    if (!ok) return;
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
                      loanMonths: m.loanMonths,
                      buyOptionType: m.buyOptionType,
                      buyOptionFee: m.buyOptionType !== "none" ? m.buyOptionFee : 0,
                      notes: `${m.loanMonths}m · ${finalSplit}% ficha${
                        m.buyOptionType !== "none" ? ` · ${m.buyOptionType === "mandatory" ? "Compra oblig." : "Opción compra"} ${formatMoney(m.buyOptionFee)}` : ""
                      }`,
                    });
                    if (ok) {
                      setNoticeModal({
                        tone: "success",
                        title: "Cesión: orden enviada a EA FC 25",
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
                  {(() => {
                    const win = getNextTransferWindow(liveState?.career_date);
                    const pct =
                      incomingLoanModal.status === "agreed"
                        ? incomingLoanModal.askedWageSplitPct
                        : incomingLoanModal.currentWageSplitPct;
                    return win.open
                      ? `Aceptar cesión (${pct}%)`
                      : `Acordar cesión (${win.effectiveDate}) · ${pct}%`;
                  })()}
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

      {calDayMenu && (
        <div
          className="modal-backdrop"
          style={{ background: "transparent" }}
          onClick={() => setCalDayMenu(null)}
          onContextMenu={(e) => {
            e.preventDefault();
            setCalDayMenu(null);
          }}
        >
          <div
            className="context-menu"
            style={{ top: calDayMenu.y, left: calDayMenu.x }}
            onClick={(e) => e.stopPropagation()}
          >
            <button
              type="button"
              onClick={() => {
                const dStr = calDayMenu.dateStr;
                setCalDayMenu(null);
                setAddingFixture({
                  dateStr: dStr,
                  matchTime: "20:00",
                  compName: "Amistoso",
                  rivalSearch: "",
                  rivalTeamId: 0,
                  rivalName: "",
                  isHome: true,
                  homeGoals: "",
                  awayGoals: "",
                  played: false,
                  linkLiveStats: true,
                });
              }}
            >
              Añadir partido en este día
            </button>
          </div>
        </div>
      )}

      {addingFixture && (() => {
        const qLow = addingFixture.rivalSearch.trim().toLowerCase();
        const rivalMatches = qLow
          ? teams.filter((t) => t.name.toLowerCase().includes(qLow)).slice(0, 8)
          : [];
        return (
          <div className="modal-backdrop" onClick={() => setAddingFixture(null)}>
            <div className="card modal" onClick={(e) => e.stopPropagation()}>
              <h3 style={{ marginTop: 0 }}>Añadir partido al calendario</h3>
              <div className="form-stack">
                <label>
                  Competición
                  <select
                    value={addingFixture.compName}
                    onChange={(e) =>
                      setAddingFixture({ ...addingFixture, compName: e.target.value })
                    }
                  >
                    <option value="Amistoso">Amistoso</option>
                    {knownCompetitionNames.map((name) => (
                      <option key={name} value={name}>
                        {name}
                      </option>
                    ))}
                    {knownCompetitionNames.length === 0 && (
                      <option value="Liga">Liga (sincroniza para ver su nombre)</option>
                    )}
                  </select>
                </label>
                <label>
                  Buscar club rival (actual: {addingFixture.rivalName} #{addingFixture.rivalTeamId})
                  <input
                    type="text"
                    placeholder="Ej: Villarreal, Real Madrid, FC Barcelona..."
                    value={addingFixture.rivalSearch}
                    onChange={(e) =>
                      setAddingFixture({ ...addingFixture, rivalSearch: e.target.value })
                    }
                  />
                </label>
                {rivalMatches.length > 0 && (
                  <div className="comp-pills-bar">
                    {rivalMatches.map((tm) => {
                      const tmEaId = tm.ea_team_id ?? tm.id;
                      return (
                        <button
                          key={tm.id}
                          type="button"
                          className={`comp-pill${addingFixture.rivalTeamId === tmEaId ? " active" : ""}`}
                          onClick={() =>
                            setAddingFixture({
                              ...addingFixture,
                              rivalTeamId: tmEaId,
                              rivalName: tm.name,
                              rivalSearch: "",
                            })
                          }
                        >
                          {tm.name}
                        </button>
                      );
                    })}
                  </div>
                )}
                <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 10 }}>
                  <label>
                    Fecha
                    <input
                      type="date"
                      value={addingFixture.dateStr}
                      onChange={(e) =>
                        setAddingFixture({ ...addingFixture, dateStr: e.target.value })
                      }
                    />
                  </label>
                  <label>
                    Hora
                    <input
                      type="text"
                      value={addingFixture.matchTime}
                      onChange={(e) =>
                        setAddingFixture({ ...addingFixture, matchTime: e.target.value })
                      }
                    />
                  </label>
                </div>
                <div style={{ display: "flex", gap: 16, flexWrap: "wrap" }}>
                  <label style={{ display: "flex", alignItems: "center", gap: 6, flexDirection: "row" }}>
                    <input
                      type="checkbox"
                      checked={addingFixture.isHome}
                      onChange={(e) =>
                        setAddingFixture({ ...addingFixture, isHome: e.target.checked })
                      }
                    />
                    Jugamos en casa (Local)
                  </label>
                  <label style={{ display: "flex", alignItems: "center", gap: 6, flexDirection: "row" }}>
                    <input
                      type="checkbox"
                      checked={addingFixture.played}
                      onChange={(e) =>
                        setAddingFixture({ ...addingFixture, played: e.target.checked })
                      }
                    />
                    Partido disputado
                  </label>
                </div>
                {addingFixture.played && (
                  <>
                    <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 10 }}>
                      <label>
                        Goles Local ({addingFixture.isHome ? liveState?.user_team_name ?? "Mi Club" : addingFixture.rivalName})
                        <input
                          type="number"
                          min={0}
                          max={30}
                          value={addingFixture.homeGoals}
                          onChange={(e) =>
                            setAddingFixture({ ...addingFixture, homeGoals: e.target.value })
                          }
                        />
                      </label>
                      <label>
                        Goles Visitante ({addingFixture.isHome ? addingFixture.rivalName : liveState?.user_team_name ?? "Mi Club"})
                        <input
                          type="number"
                          min={0}
                          max={30}
                          value={addingFixture.awayGoals}
                          onChange={(e) =>
                            setAddingFixture({ ...addingFixture, awayGoals: e.target.value })
                          }
                        />
                      </label>
                    </div>
                    <label style={{ display: "flex", alignItems: "center", gap: 6, flexDirection: "row" }}>
                      <input
                        type="checkbox"
                        checked={addingFixture.linkLiveStats}
                        onChange={(e) =>
                          setAddingFixture({ ...addingFixture, linkLiveStats: e.target.checked })
                        }
                      />
                      Enlazar estadísticas reales de EA FC 25 (minutos del día, goles y notas)
                    </label>
                  </>
                )}
              </div>
              <div className="squad-toolbar-group" style={{ marginTop: 14, justifyContent: "flex-end" }}>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => setAddingFixture(null)}
                >
                  Cancelar
                </button>
                <button
                  type="button"
                  onClick={async () => {
                    if (!addingFixture.rivalName || addingFixture.rivalTeamId <= 0) {
                      setNoticeModal({ tone: "warning", title: "Elige el rival", message: "Busca y selecciona el club rival antes de guardar." });
                      return;
                    }
                    const parts = addingFixture.dateStr.split("-").map(Number);
                    if (parts.length !== 3 || parts.some((n) => !Number.isFinite(n))) return;
                    const dateInt = parts[0] * 10000 + parts[1] * 100 + parts[2];
                    const compLow = addingFixture.compName.toLowerCase();
                    // IDs EA solo para competiciones UEFA conocidas por nombre;
                    // la liga del usuario sale de sus datos, sin asumir ninguna.
                    const compId = compLow.includes("super cup")
                      ? 88
                      : compLow.includes("champions")
                        ? 91
                        : compLow.includes("europa league")
                          ? 92
                          : 0;
                    const playerStats: Array<{
                      playerid: number;
                      name: string;
                      position_id: number | null;
                      minutes_played: number;
                      goals: number;
                      assists: number;
                      yellow_cards: number;
                      red_cards: number;
                      clean_sheets: number;
                      saves: number;
                      rating: number | null;
                    }> = [];

                    if (addingFixture.played && addingFixture.linkLiveStats && liveState?.squad) {
                      for (const p of liveState.squad) {
                        const mm = (p.match_minutes ?? []).find((x) => x.date_int === dateInt);
                        const cs = (p.comp_stats ?? []).find(
                          (c) =>
                            c.comp_id === compId ||
                            (c.comp_name ?? "").toLowerCase().includes(compLow.split(" ")[0] ?? "")
                        );
                        const appsSingle = cs && cs.apps === 1;
                        if (mm || appsSingle) {
                          const rawRating = cs?.avg_rating ?? mm?.rating ?? null;
                          const normRating =
                            rawRating !== null
                              ? rawRating > 10
                                ? Number((rawRating * 0.1).toFixed(1))
                                : rawRating
                              : null;
                          playerStats.push({
                            playerid: p.playerid,
                            name: p.name ?? `Jugador #${p.playerid}`,
                            position_id: mm?.position ?? p.position_id ?? null,
                            minutes_played: mm?.mins ?? (appsSingle ? 90 : 0),
                            goals: appsSingle ? cs!.goals : 0,
                            assists: appsSingle ? cs!.assists : 0,
                            yellow_cards: appsSingle ? cs!.yellow_cards : 0,
                            red_cards: appsSingle ? cs!.red_cards : 0,
                            clean_sheets: appsSingle ? cs!.clean_sheets : 0,
                            saves: appsSingle ? cs!.saves ?? 0 : 0,
                            rating: normRating,
                          });
                        }
                      }
                    }

                    try {
                      const updated = await invoke<LiveFixture[]>("add_manual_calendar_fixture", {
                        seasonLabel: getCurrentSeasonLabel(),
                        dateInt,
                        matchTime: addingFixture.matchTime.trim() || null,
                        compName: addingFixture.compName,
                        compId,
                        userTeamId: liveState?.user_team_id ?? 240,
                        userTeamName: liveState?.user_team_name ?? overview?.career_name ?? "Mi Club",
                        rivalTeamId: addingFixture.rivalTeamId,
                        rivalName: addingFixture.rivalName,
                        isHome: addingFixture.isHome,
                        homeGoals:
                          addingFixture.played && addingFixture.homeGoals.trim() !== ""
                            ? Number(addingFixture.homeGoals)
                            : null,
                        awayGoals:
                          addingFixture.played && addingFixture.awayGoals.trim() !== ""
                            ? Number(addingFixture.awayGoals)
                            : null,
                        played: addingFixture.played,
                        playerStats,
                      });
                      setCachedFixtures(updated);
                      const pmRows = await invoke<PlayedMatchRow[]>("list_played_matches", {
                        seasonLabel: null,
                      });
                      setPlayedMatches(pmRows);
                      setAddingFixture(null);
                    } catch (err) {
                      setNoticeModal({ tone: "error", title: "No se pudo guardar el partido", message: String(err) });
                    }
                  }}
                >
                  Guardar partido
                </button>
              </div>
            </div>
          </div>
        );
      })()}

      {calCtxMenu && (
        <div
          className="modal-backdrop"
          style={{ background: "transparent" }}
          onClick={() => setCalCtxMenu(null)}
          onContextMenu={(e) => {
            e.preventDefault();
            setCalCtxMenu(null);
          }}
        >
          <div
            className="context-menu"
            style={{ top: calCtxMenu.y, left: calCtxMenu.x }}
            onClick={(e) => e.stopPropagation()}
          >
            <button
              type="button"
              onClick={() => {
                const { fx, pm } = calCtxMenu;
                setCalCtxMenu(null);
                if (pm) {
                  setSelectedPlayedMatch({
                    ...pm,
                    comp_name:
                      pm.comp_name && pm.comp_name !== "Partido disputado"
                        ? pm.comp_name
                        : fx.comp_name,
                    home_team_name: fx.home_name,
                    away_team_name: fx.away_name,
                    is_home: fx.is_home,
                    user_goals:
                      fx.played && fx.home_goals != null && fx.away_goals != null
                        ? (fx.is_home
                            ? fx.home_goals
                            : fx.away_goals) ?? null
                        : pm.user_goals,
                    opp_goals:
                      fx.played && fx.home_goals != null && fx.away_goals != null
                        ? (fx.is_home
                            ? fx.away_goals
                            : fx.home_goals) ?? null
                        : pm.opp_goals,
                  });
                } else {
                  setSelectedPlayedMatch({
                    id: -(fx.year * 10000 + fx.month * 100 + fx.day),
                    season_label: getCurrentSeasonLabel(),
                    match_date_int: fx.year * 10000 + fx.month * 100 + fx.day,
                    match_date: `${fx.day}/${fx.month}/${fx.year}`,
                    comp_id: 0,
                    comp_name: fx.comp_name,
                    user_team_name: liveState?.user_team_name ?? "Mi Club",
                    home_team_name: fx.home_name,
                    away_team_name: fx.away_name,
                    user_goals:
                      fx.played && fx.home_goals != null && fx.away_goals != null
                        ? (fx.is_home
                            ? fx.home_goals
                            : fx.away_goals) ?? null
                        : null,
                    opp_goals:
                      fx.played && fx.home_goals != null && fx.away_goals != null
                        ? (fx.is_home
                            ? fx.away_goals
                            : fx.home_goals) ?? null
                        : null,
                    is_home: fx.is_home,
                    source: "fixture_mem",
                    players: [],
                  });
                }
              }}
            >
              Ver acta del partido
            </button>
            <button
              type="button"
              onClick={() => {
                const { fx } = calCtxMenu;
                setCalCtxMenu(null);
                const dateStr = `${fx.year}-${String(fx.month).padStart(2, "0")}-${String(fx.day).padStart(2, "0")}`;
                setEditingFixture({
                  oldDateInt: fx.year * 10000 + fx.month * 100 + fx.day,
                  homeTeamId: fx.home_team_id,
                  awayTeamId: fx.away_team_id,
                  homeName: fx.home_name,
                  awayName: fx.away_name,
                  dateStr,
                  matchTime: fx.match_time ?? "",
                  compName: fx.comp_name,
                  homeGoals: fx.home_goals !== null && fx.home_goals !== undefined ? String(fx.home_goals) : "",
                  awayGoals: fx.away_goals !== null && fx.away_goals !== undefined ? String(fx.away_goals) : "",
                  played: fx.played,
                });
              }}
            >
              Editar información del partido
            </button>
          </div>
        </div>
      )}

      {editingFixture && (
        <div className="modal-backdrop" onClick={() => setEditingFixture(null)}>
          <div className="card modal" onClick={(e) => e.stopPropagation()}>
            <h3 style={{ marginTop: 0 }}>Editar partido</h3>
            <p className="muted" style={{ marginTop: 0, fontSize: "0.86rem" }}>
              {editingFixture.homeName} vs {editingFixture.awayName}
            </p>
            <div className="form-stack">
              <label>
                Competición
                <input
                  type="text"
                  value={editingFixture.compName}
                  onChange={(e) =>
                    setEditingFixture({ ...editingFixture, compName: e.target.value })
                  }
                />
              </label>
              <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 10 }}>
                <label>
                  Fecha
                  <input
                    type="date"
                    value={editingFixture.dateStr}
                    onChange={(e) =>
                      setEditingFixture({ ...editingFixture, dateStr: e.target.value })
                    }
                  />
                </label>
                <label>
                  Hora
                  <input
                    type="text"
                    placeholder="20:00"
                    value={editingFixture.matchTime}
                    onChange={(e) =>
                      setEditingFixture({ ...editingFixture, matchTime: e.target.value })
                    }
                  />
                </label>
              </div>
              <label style={{ display: "flex", alignItems: "center", gap: 8, flexDirection: "row" }}>
                <input
                  type="checkbox"
                  checked={editingFixture.played}
                  onChange={(e) =>
                    setEditingFixture({ ...editingFixture, played: e.target.checked })
                  }
                />
                Partido disputado
              </label>
              {editingFixture.played && (
                <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 10 }}>
                  <label>
                    Goles {editingFixture.homeName}
                    <input
                      type="number"
                      min={0}
                      max={30}
                      value={editingFixture.homeGoals}
                      onChange={(e) =>
                        setEditingFixture({ ...editingFixture, homeGoals: e.target.value })
                      }
                    />
                  </label>
                  <label>
                    Goles {editingFixture.awayName}
                    <input
                      type="number"
                      min={0}
                      max={30}
                      value={editingFixture.awayGoals}
                      onChange={(e) =>
                        setEditingFixture({ ...editingFixture, awayGoals: e.target.value })
                      }
                    />
                  </label>
                </div>
              )}
            </div>
            <div className="squad-toolbar-group" style={{ marginTop: 14, justifyContent: "flex-end" }}>
              <button
                type="button"
                className="btn-secondary"
                onClick={() => setEditingFixture(null)}
              >
                Cancelar
              </button>
              <button
                type="button"
                onClick={async () => {
                  const parts = editingFixture.dateStr.split("-").map(Number);
                  if (parts.length !== 3 || parts.some((n) => !Number.isFinite(n))) return;
                  const newDateInt = parts[0] * 10000 + parts[1] * 100 + parts[2];
                  const hg =
                    editingFixture.played && editingFixture.homeGoals.trim() !== ""
                      ? Number(editingFixture.homeGoals)
                      : null;
                  const ag =
                    editingFixture.played && editingFixture.awayGoals.trim() !== ""
                      ? Number(editingFixture.awayGoals)
                      : null;
                  try {
                    const updated = await invoke<LiveFixture[]>("update_calendar_fixture", {
                      seasonLabel: getCurrentSeasonLabel(),
                      oldDateInt: editingFixture.oldDateInt,
                      homeTeamId: editingFixture.homeTeamId,
                      awayTeamId: editingFixture.awayTeamId,
                      newDateInt,
                      matchTime: editingFixture.matchTime.trim() || null,
                      compName: editingFixture.compName.trim() || "Competición",
                      homeGoals: hg,
                      awayGoals: ag,
                      played: editingFixture.played,
                    });
                    setCachedFixtures(updated);
                    const pmRows = await invoke<PlayedMatchRow[]>("list_played_matches", {
                      seasonLabel: null,
                    });
                    setPlayedMatches(pmRows);
                    setEditingFixture(null);
                  } catch (err) {
                    setNoticeModal({ tone: "error", title: "No se pudo guardar el cambio", message: String(err) });
                  }
                }}
              >
                Guardar cambios
              </button>
            </div>
          </div>
        </div>
      )}

      {selectedPlayedMatch && (() => {
        const pm = selectedPlayedMatch;
        const hasScore = pm.user_goals !== null && pm.opp_goals !== null;
        const isBackfill = pm.source === "pmrh_backfill";
        const userPlayers = pm.players.filter((p) => p.team_side !== "opp");
        const oppPlayers = pm.players.filter((p) => p.team_side === "opp");
        const motmPlayer = pm.players.find((p) => p.is_motm);

        // Orden exacto pedido: portero, lateral derecho, defensas, lateral izquierdo,
        // centrocampistas, banda derecha, delantero centro y banda izquierda
        const tacticalRoleOrder = (pid: number | null | undefined): number => {
          switch (pid) {
            case 0: return 10; // POR (Portero)
            case 2: case 3: return 20; // CAD / LD (Lateral derecho)
            case 4: case 5: case 6: return 30; // DFC (Defensas)
            case 7: case 8: return 40; // LI / CAI (Lateral izquierdo)
            case 9: case 10: case 11: return 50; // MCD (Centrocampistas)
            case 13: case 14: case 15: return 51; // MC
            case 17: case 18: case 19: return 52; // MCO
            case 12: return 60; // MD (Banda derecha)
            case 23: return 61; // ED
            case 20: case 21: case 22: return 70; // SD (Delantero centro)
            case 24: case 25: case 26: return 71; // DC
            case 16: return 80; // MI (Banda izquierda)
            case 27: return 81; // EI
            default: return 99;
          }
        };
        const hasExplicitStarters = userPlayers.some((p) => p.is_starter);
        let starters: typeof pm.players = [];
        let bench: typeof pm.players = [];
        if (hasExplicitStarters) {
          starters = userPlayers
            .filter((p) => p.is_starter)
            .sort((a, b) => tacticalRoleOrder(a.position_id) - tacticalRoleOrder(b.position_id));
          bench = userPlayers
            .filter((p) => !p.is_starter)
            .sort((a, b) => tacticalRoleOrder(a.position_id) - tacticalRoleOrder(b.position_id));
        } else {
          const sortedByMins = [...userPlayers].sort((a, b) => {
            if (a.position_id === 0 && b.position_id !== 0) return -1;
            if (b.position_id === 0 && a.position_id !== 0) return 1;
            if (b.minutes_played !== a.minutes_played) return b.minutes_played - a.minutes_played;
            return tacticalRoleOrder(a.position_id) - tacticalRoleOrder(b.position_id);
          });
          starters = sortedByMins
            .slice(0, 11)
            .sort((a, b) => tacticalRoleOrder(a.position_id) - tacticalRoleOrder(b.position_id));
          const starterIds = new Set(starters.map((s) => s.ea_player_id));
          bench = userPlayers
            .filter((p) => !starterIds.has(p.ea_player_id))
            .sort((a, b) => tacticalRoleOrder(a.position_id) - tacticalRoleOrder(b.position_id));
        }

        // Calcular coordenadas (x%, y%) en campo vertical para el XI titular sin solapes
        const baseCoord = (pid: number | null | undefined): [number, number] => {
          switch (pid) {
            case 0: return [50, 88]; // POR
            case 2: case 3: return [84, 70]; // CAD / LD
            case 4: case 5: case 6: return [50, 72]; // DFC
            case 7: case 8: return [16, 70]; // LI / CAI
            case 9: case 10: case 11: return [50, 56]; // MCD
            case 12: return [84, 43]; // MD
            case 13: case 14: case 15: return [50, 44]; // MC
            case 16: return [16, 43]; // MI
            case 17: case 18: case 19: return [50, 31]; // MCO
            case 20: case 21: case 22: return [50, 23]; // SD
            case 23: return [82, 20]; // ED
            case 27: return [18, 20]; // EI
            case 24: case 25: case 26: return [50, 14]; // DC
            default: return [50, 48];
          }
        };
        const zoneGroup = (pid: number | null | undefined): string => {
          if (pid === 0) return "gk";
          if (pid === 4 || pid === 5 || pid === 6) return "cb";
          if (pid === 9 || pid === 10 || pid === 11) return "cdm";
          if (pid === 13 || pid === 14 || pid === 15) return "cm";
          if (pid === 17 || pid === 18 || pid === 19) return "cam";
          if (pid === 24 || pid === 25 || pid === 26) return "st";
          return `p-${pid ?? "x"}`;
        };
        const groupCounts = new Map<string, number>();
        for (const s of starters) {
          const g = zoneGroup(s.position_id);
          groupCounts.set(g, (groupCounts.get(g) ?? 0) + 1);
        }
        const groupSeen = new Map<string, number>();
        const pitchNodes = starters.map((s) => {
          const [bx, by] = baseCoord(s.position_id);
          const g = zoneGroup(s.position_id);
          const total = groupCounts.get(g) ?? 1;
          const idx = groupSeen.get(g) ?? 0;
          groupSeen.set(g, idx + 1);
          let x = bx;
          if (total === 2) {
            x = idx === 0 ? 34 : 66;
          } else if (total === 3) {
            x = idx === 0 ? 26 : idx === 1 ? 50 : 74;
          } else if (total >= 4) {
            x = 18 + (idx * 64) / (total - 1);
          }
          return { player: s, x, y: by };
        });

        const homeScore =
          hasScore ? (pm.is_home !== false ? pm.user_goals : pm.opp_goals) : null;
        const awayScore =
          hasScore ? (pm.is_home !== false ? pm.opp_goals : pm.user_goals) : null;
        const hasValidTeams =
          pm.home_team_name &&
          pm.away_team_name &&
          pm.away_team_name !== "Historial de minutos" &&
          pm.away_team_name !== "Rival";

        const renderCardRects = (yc: number, rc: number) => {
          if (yc <= 0 && rc <= 0) return null;
          if (yc >= 2 && rc >= 1) {
            return (
              <span className="card-icon-group" title="Doble amarilla y roja">
                <span className="card-rect is-yellow is-stacked-1" />
                <span className="card-rect is-yellow is-stacked-2" />
                <span className="card-rect is-red is-stacked-3" />
              </span>
            );
          }
          return (
            <span
              className="card-icon-group"
              title={[yc > 0 ? `${yc} amarilla${yc > 1 ? "s" : ""}` : "", rc > 0 ? `${rc} roja${rc > 1 ? "s" : ""}` : ""].filter(Boolean).join(" · ")}
            >
              {Array.from({ length: Math.min(yc, 2) }).map((_, i) => (
                <span key={`y-${i}`} className="card-rect is-yellow" />
              ))}
              {Array.from({ length: Math.min(rc, 1) }).map((_, i) => (
                <span key={`r-${i}`} className="card-rect is-red" />
              ))}
            </span>
          );
        };

        // Emparejar goleadores con asistentes solo cuando sea determinista (sin inventar datos)
        const buildTeamEventRows = (teamList: typeof pm.players) => {
          const teamScorers = teamList.filter((p) => p.goals > 0);
          const teamAssisters = teamList.filter((p) => p.assists > 0);
          const teamCards = teamList.filter((p) => p.yellow_cards > 0 || p.red_cards > 0);
          const totalAssists = teamAssisters.reduce((s, p) => s + p.assists, 0);
          const goalRows: Array<{ key: string; name: string; eaId: number; count: number; assistText: string | null }> = [];
          let assistsLinked = false;

          if (totalAssists === 1 && teamAssisters.length === 1) {
            const ast = teamAssisters[0];
            const candidates = teamScorers.filter((s) => s.ea_player_id !== ast.ea_player_id);
            if (candidates.length === 1 && candidates[0].goals === 1) {
              assistsLinked = true;
              for (const s of teamScorers) {
                goalRows.push({
                  key: `sc-${s.ea_player_id}`,
                  name: s.player_name,
                  eaId: s.ea_player_id,
                  count: s.goals,
                  assistText: s.ea_player_id === candidates[0].ea_player_id ? ast.player_name : null,
                });
              }
            }
          }
          if (!assistsLinked) {
            for (const s of teamScorers) {
              goalRows.push({
                key: `sc-${s.ea_player_id}`,
                name: s.player_name,
                eaId: s.ea_player_id,
                count: s.goals,
                assistText: null,
              });
            }
          }
          return { goalRows, teamAssisters, teamCards, assistsLinked };
        };

        const renderTeamEventsColumn = (side: "home" | "away") => {
          const isUserSide =
            (side === "home" && pm.is_home !== false) ||
            (side === "away" && pm.is_home === false);
          if (isBackfill) {
            return <div className={`scoreboard-events is-${side}`} />;
          }
          const list = isUserSide ? userPlayers : oppPlayers;
          const { goalRows, teamAssisters, teamCards, assistsLinked } = buildTeamEventRows(list);
          if (goalRows.length === 0 && teamCards.length === 0 && (assistsLinked || teamAssisters.length === 0)) {
            return <div className={`scoreboard-events is-${side}`} />;
          }
          return (
            <div className={`scoreboard-events is-${side}`}>
              {goalRows.map((g) => (
                <div key={g.key} className="sb-event-row is-goal">
                  <span className="sb-event-icon" aria-hidden="true">⚽</span>
                  <button
                    type="button"
                    className="entity-link sb-event-name"
                    onClick={() => {
                      setSelectedPlayedMatch(null);
                      void openPlayerProfileByEaId(g.eaId, g.name);
                    }}
                  >
                    {g.name}
                  </button>
                  {g.count > 1 && <span className="sb-event-mult">×{g.count}</span>}
                  {g.assistText && (
                    <span className="sb-event-assist">({g.assistText})</span>
                  )}
                </div>
              ))}
              {!assistsLinked && teamAssisters.length > 0 && (
                <div className="sb-event-row is-assist-summary">
                  <span className="sb-assist-label">Asist.:</span>
                  <span>
                    {teamAssisters
                      .map((a) => `${a.player_name}${a.assists > 1 ? ` ×${a.assists}` : ""}`)
                      .join(", ")}
                  </span>
                </div>
              )}
              {teamCards.map((c) => (
                <div key={`sb-c-${c.ea_player_id}`} className="sb-event-row is-card">
                  {renderCardRects(c.yellow_cards, c.red_cards)}
                  <button
                    type="button"
                    className="entity-link sb-event-name"
                    onClick={() => {
                      setSelectedPlayedMatch(null);
                      void openPlayerProfileByEaId(c.ea_player_id, c.player_name);
                    }}
                  >
                    {c.player_name}
                  </button>
                </div>
              ))}
            </div>
          );
        };

        const renderPlayerRows = (list: typeof pm.players) =>
          list.map((pl) => (
            <tr key={pl.ea_player_id}>
              <td>
                <button
                  type="button"
                  className="entity-link"
                  style={{ fontWeight: 700 }}
                  onClick={() => {
                    setSelectedPlayedMatch(null);
                    void openPlayerProfileByEaId(pl.ea_player_id, pl.player_name);
                  }}
                >
                  {pl.player_name}
                </button>
                {pl.is_motm && (
                  <span className="badge-soft" style={{ marginLeft: 6 }}>
                    MVP
                  </span>
                )}
              </td>
              <td>
                {pl.position_id !== null && pl.position_id !== undefined
                  ? posIdToLabel(pl.position_id)
                  : "—"}
              </td>
              <td className="num">
                <strong>{pl.minutes_played > 0 ? `${pl.minutes_played}'` : "—"}</strong>
              </td>
              <td className="num">{isBackfill ? "—" : pl.goals}</td>
              <td className="num">{isBackfill ? "—" : pl.assists}</td>
              <td className="num muted">
                {isBackfill ? "—" : pl.saves > 0 ? pl.saves : "—"}
              </td>
              <td className="num">
                {isBackfill ? "—" : renderCardRects(pl.yellow_cards, pl.red_cards) ?? <span className="muted">—</span>}
              </td>
              <td className="num">{formatMatchRating(pl.rating)}</td>
            </tr>
          ));

        return (
          <div className="modal-backdrop" onClick={() => setSelectedPlayedMatch(null)}>
            <div
              className="card modal match-detail-modal"
              onClick={(e) => e.stopPropagation()}
            >
              <div className="match-detail-header">
                <div style={{ flex: 1 }}>
                  <span className="notice-badge">{pm.comp_name}</span>
                  {(() => {
                    // Resolver escudos por nombre de club desde clasificaciones y calendario en caché
                    const norm = (s: string) => s.trim().toLowerCase();
                    const idByName = new Map<string, number>();
                    for (const lg of cachedStandings) {
                      for (const t of lg.teams) idByName.set(norm(t.name), t.team_id);
                    }
                    for (const fx of cachedFixtures) {
                      idByName.set(norm(fx.home_name), fx.home_team_id);
                      idByName.set(norm(fx.away_name), fx.away_team_id);
                    }
                    const homeName = (hasValidTeams ? pm.home_team_name : pm.user_team_name) || "Mi Club";
                    const awayName = hasValidTeams ? pm.away_team_name : "";
                    const homeCrest = getCrestUrl(assets, idByName.get(norm(homeName)));
                    const awayCrest = awayName ? getCrestUrl(assets, idByName.get(norm(awayName))) : null;
                    const crestBox = (url: string | null | undefined, name: string) =>
                      url ? (
                        <img className="scoreboard-crest" src={url} alt={name} />
                      ) : (
                        <span className="scoreboard-crest scoreboard-crest-fallback">
                          {name.slice(0, 2).toUpperCase()}
                        </span>
                      );
                    return (
                      <div className="match-scoreboard-wrap">
                        <div className="match-scoreboard">
                          <div className="scoreboard-team">
                            {crestBox(homeCrest, homeName)}
                            <strong>{homeName}</strong>
                          </div>
                          <div className="scoreboard-center">
                            <div className="scoreboard-score">
                              {hasScore ? (
                                <>
                                  <span>{hasValidTeams ? homeScore : pm.user_goals}</span>
                                  <em>-</em>
                                  <span>{hasValidTeams ? awayScore : pm.opp_goals}</span>
                                </>
                              ) : (
                                <span style={{ fontSize: "1rem" }}>vs</span>
                              )}
                            </div>
                            {(() => {
                              const penFx = cachedFixtures.find(
                                (cf) =>
                                  cf.year * 10000 + cf.month * 100 + cf.day === pm.match_date_int &&
                                  cf.pen_home != null &&
                                  cf.pen_away != null
                              );
                              if (!penFx) return null;
                              return (
                                <small style={{ fontSize: "0.82rem", color: "#fbbf24", fontWeight: 800 }}>
                                  ({penFx.pen_home}-{penFx.pen_away} pen.)
                                </small>
                              );
                            })()}
                            <small className="muted">
                              {pm.match_date} · Temporada {pm.season_label}
                            </small>
                            {motmPlayer && (
                              <span className="scoreboard-mvp">
                                ★ MVP: <strong>{motmPlayer.player_name}</strong>
                              </span>
                            )}
                          </div>
                          <div className="scoreboard-team">
                            {awayName ? (
                              <>
                                {crestBox(awayCrest, awayName)}
                                <strong>{awayName}</strong>
                              </>
                            ) : (
                              <strong className="muted">Rival</strong>
                            )}
                          </div>
                        </div>
                        <div className="scoreboard-events-grid">
                          {renderTeamEventsColumn("home")}
                          <div className="scoreboard-events-spacer" />
                          {renderTeamEventsColumn("away")}
                        </div>
                      </div>
                    );
                  })()}
                </div>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => setSelectedPlayedMatch(null)}
                >
                  Cerrar
                </button>
              </div>

              <div className="match-acta-grid">
                <div className="form-stack" style={{ gap: 10 }}>
                  <div>
                    <h4 style={{ margin: "0 0 6px", fontSize: "0.88rem" }}>
                      Once Titular ({starters.length})
                    </h4>
                    <div className="table-wrap" style={{ maxHeight: 330, overflowY: "auto" }}>
                      <table className="compact-table">
                        <thead>
                          <tr>
                            <th>Jugador</th>
                            <th>Pos</th>
                            <th>Min</th>
                            <th>G</th>
                            <th>A</th>
                            <th>Par.</th>
                            <th>TA/TR</th>
                            <th>Nota</th>
                          </tr>
                        </thead>
                        <tbody>{renderPlayerRows(starters)}</tbody>
                      </table>
                    </div>
                  </div>

                  {bench.length > 0 && (
                    <div>
                      <h4 style={{ margin: "0 0 6px", fontSize: "0.88rem" }}>
                        Suplentes ({bench.length})
                      </h4>
                      <div className="table-wrap" style={{ maxHeight: 190, overflowY: "auto" }}>
                        <table className="compact-table">
                          <thead>
                            <tr>
                              <th>Jugador</th>
                              <th>Pos</th>
                              <th>Min</th>
                              <th>G</th>
                              <th>A</th>
                              <th>Par.</th>
                              <th>TA/TR</th>
                              <th>Nota</th>
                            </tr>
                          </thead>
                          <tbody>{renderPlayerRows(bench)}</tbody>
                        </table>
                      </div>
                    </div>
                  )}
                </div>

                <div className="form-stack" style={{ gap: 10 }}>
                  <div className="pitch-card">
                    <svg className="pitch-svg" viewBox="0 0 400 460" preserveAspectRatio="none">
                      <rect x="14" y="14" width="372" height="432" fill="none" stroke="rgba(255,255,255,0.28)" strokeWidth="2" />
                      <line x1="14" y1="230" x2="386" y2="230" stroke="rgba(255,255,255,0.25)" strokeWidth="2" />
                      <circle cx="200" cy="230" r="46" fill="none" stroke="rgba(255,255,255,0.25)" strokeWidth="2" />
                      <circle cx="200" cy="230" r="3" fill="rgba(255,255,255,0.35)" />
                      <rect x="108" y="14" width="184" height="68" fill="none" stroke="rgba(255,255,255,0.25)" strokeWidth="2" />
                      <rect x="150" y="14" width="100" height="26" fill="none" stroke="rgba(255,255,255,0.22)" strokeWidth="1.5" />
                      <rect x="108" y="378" width="184" height="68" fill="none" stroke="rgba(255,255,255,0.25)" strokeWidth="2" />
                      <rect x="150" y="420" width="100" height="26" fill="none" stroke="rgba(255,255,255,0.22)" strokeWidth="1.5" />
                    </svg>
                    {pitchNodes.map(({ player, x, y }) => {
                      const faceUrl = getFaceUrl(assets, player.ea_player_id);
                      const shortName =
                        player.player_name.split(" ").slice(-1)[0] || player.player_name;
                      return (
                        <div
                          key={`pitch-${player.ea_player_id}`}
                          className="pitch-player"
                          style={{ left: `${x}%`, top: `${y}%` }}
                          title={`${player.player_name} (${posIdToLabel(player.position_id ?? 0)}) · ${player.minutes_played}'`}
                        >
                          <div style={{ position: "relative" }}>
                            <div className="pitch-avatar-wrap">
                              {faceUrl ? (
                                <img src={faceUrl} alt="" />
                              ) : (
                                <span>{posIdToLabel(player.position_id ?? 0)}</span>
                              )}
                            </div>
                            {player.rating != null && (
                              <span className="pitch-rating-badge">
                                {formatMatchRating(player.rating)}
                              </span>
                            )}
                            {player.goals > 0 && (
                              <span className="pitch-goal-badge">
                                {player.goals > 1 ? `⚽${player.goals}` : "⚽"}
                              </span>
                            )}
                            {(player.yellow_cards > 0 || player.red_cards > 0) && (
                              <span className="pitch-card-badge">
                                {renderCardRects(player.yellow_cards, player.red_cards)}
                              </span>
                            )}
                            {player.is_motm && (
                              <span className="pitch-mvp-badge" title="MVP del partido">★</span>
                            )}
                          </div>
                          <span className="pitch-player-name">{shortName}</span>
                        </div>
                      );
                    })}
                  </div>

                  <div className="card" style={{ padding: "10px 12px" }}>
                    <h4 style={{ margin: "0 0 8px", fontSize: "0.86rem" }}>
                      Estadísticas del partido
                    </h4>
                    {(() => {
                      const statRows: Array<{ label: string; h: string | number; a: string | number; pctH: number }> = [];
                      const addPair = (
                        label: string,
                        hv: number | null | undefined,
                        av: number | null | undefined,
                        suffix = ""
                      ) => {
                        if (hv === null || hv === undefined || av === null || av === undefined) return;
                        const sum = hv + av;
                        const pctH = sum > 0 ? Math.round((hv / sum) * 100) : 50;
                        statRows.push({
                          label,
                          h: `${hv}${suffix}`,
                          a: `${av}${suffix}`,
                          pctH,
                        });
                      };
                      addPair("Posesión", pm.home_possession, pm.away_possession, "%");
                      addPair("Tiros totales", pm.home_shots, pm.away_shots);
                      addPair("Tiros a puerta", pm.home_shots_on_target, pm.away_shots_on_target);
                      addPair("Faltas", pm.home_fouls, pm.away_fouls);
                      addPair("Córners", pm.home_corners, pm.away_corners);
                      addPair("Tarjetas amarillas", pm.home_yellow_cards, pm.away_yellow_cards);
                      addPair("Tarjetas rojas", pm.home_red_cards, pm.away_red_cards);
                      if (pm.home_xg !== null && pm.home_xg !== undefined && pm.away_xg !== null && pm.away_xg !== undefined) {
                        const sum = pm.home_xg + pm.away_xg;
                        statRows.push({
                          label: "Goles esperados (xG)",
                          h: pm.home_xg.toFixed(2),
                          a: pm.away_xg.toFixed(2),
                          pctH: sum > 0 ? Math.round((pm.home_xg / sum) * 100) : 50,
                        });
                      }
                      if (statRows.length === 0) {
                        return (
                          <small className="muted">
                            Sin estadísticas colectivas (posesión, tiros, faltas) registradas para este encuentro.
                          </small>
                        );
                      }
                      return (
                        <div className="match-team-stats">
                          {statRows.map((sr) => (
                            <div key={sr.label} className="match-stat-row">
                              <div className="match-stat-nums">
                                <strong>{sr.h}</strong>
                                <span>{sr.label}</span>
                                <strong>{sr.a}</strong>
                              </div>
                              <div className="match-stat-bar">
                                <div className="match-stat-bar-home" style={{ width: `${sr.pctH}%` }} />
                              </div>
                            </div>
                          ))}
                        </div>
                      );
                    })()}
                  </div>

                  {(pm.events?.length ?? 0) > 0 && (
                    <div className="card" style={{ padding: "10px 12px" }}>
                      <h4 style={{ margin: "0 0 8px", fontSize: "0.86rem" }}>Minuto a minuto</h4>
                      <ul className="fixture-list">
                        {pm.events!.map((ev, i) => (
                          <li key={i} className="fixture-item">
                            <div className="fixture-item-top">
                              <span>{ev.minute != null ? `${ev.minute}'` : "—"} · {ev.event_type}</span>
                              <span>{ev.team_name}</span>
                            </div>
                            <strong>{ev.player_name || ev.detail}</strong>
                            {ev.detail && ev.player_name && <small className="muted">{ev.detail}</small>}
                          </li>
                        ))}
                      </ul>
                    </div>
                  )}
                </div>
              </div>
            </div>
          </div>
        );
      })()}

      {editPlayerModal && (() => {
        const em = editPlayerModal;
        const POS_SELECT_OPTIONS: Array<{ id: number; label: string }> = [
          { id: 0, label: "POR (Portero)" },
          { id: 3, label: "LD (Lateral derecho)" },
          { id: 2, label: "CAD (Carrilero derecho)" },
          { id: 5, label: "DFC (Defensa central)" },
          { id: 7, label: "LI (Lateral izquierdo)" },
          { id: 8, label: "CAI (Carrilero izquierdo)" },
          { id: 10, label: "MCD (Mediocentro defensivo)" },
          { id: 14, label: "MC (Mediocentro)" },
          { id: 12, label: "MD (Medio derecho)" },
          { id: 16, label: "MI (Medio izquierdo)" },
          { id: 18, label: "MCO (Mediapunta)" },
          { id: 23, label: "ED (Extremo derecho)" },
          { id: 27, label: "EI (Extremo izquierdo)" },
          { id: 21, label: "SD (Segundo delantero)" },
          { id: 25, label: "DC (Delantero centro)" },
        ];
        const handleSaveEditedPlayer = async () => {
          if (em.saving) return;
          setEditPlayerModal((prev) => (prev ? { ...prev, saving: true } : null));
          try {
            const clampedAttrs: Record<string, number> = {};
            for (const [k, v] of Object.entries(em.attrs)) {
              clampedAttrs[k] = Math.max(1, Math.min(99, Math.round(v)));
            }
            const clampedBirthYear = Math.max(1970, Math.min(refYear - 14, Math.round(em.birthYear || refYear - 20)));
            const birthDateIso = `${clampedBirthYear}-${em.birthMonthDay || "06-15"}`;
            const [bm, bd] = (em.birthMonthDay || "06-15").split("-").map((n) => Number(n) || 1);
            const eaBirthDays = Math.round(
              (Date.UTC(clampedBirthYear, bm - 1, bd) - Date.UTC(1582, 9, 15)) / 86_400_000
            );
            const uniqueSecIds = Array.from(
              new Set(em.secondaryPositions.filter((id) => id >= 0 && id !== em.positionId))
            ).slice(0, 3);
            const secondaryPositionsCsv = uniqueSecIds.map((id) => posIdToLabel(id)).join(",");
            const updated = await invoke<PlayerRow | null>("update_player_in_db", {
              input: {
                ea_player_id: em.player.ea_player_id,
                first_name: em.firstName.trim(),
                last_name: em.lastName.trim(),
                common_name: em.commonName.trim(),
                jersey_name: em.jerseyName.trim(),
                birth_date: birthDateIso,
                ovr: Math.max(1, Math.min(99, Math.round(em.ovr))),
                pot: Math.max(1, Math.min(99, Math.round(em.pot))),
                position_id: em.positionId,
                position_label: posIdToLabel(em.positionId),
                secondary_positions: secondaryPositionsCsv,
                nationality_id: em.nationalityId,
                nationality: em.nationalityName,
                height: Math.max(140, Math.min(225, Math.round(em.height))),
                weight: Math.max(45, Math.min(130, Math.round(em.weight))),
                preferred_foot: em.preferredFoot,
                skill_moves: Math.max(1, Math.min(5, Math.round(em.skillMoves))),
                weak_foot: Math.max(1, Math.min(5, Math.round(em.weakFoot))),
                jersey_number: em.jersey >= 1 && em.jersey <= 99 ? Math.round(em.jersey) : null,
                wage: em.wage > 0 ? Math.round(em.wage) : null,
                contract_until: em.contractUntil > 2000 ? Math.round(em.contractUntil) : null,
                attributes_json: JSON.stringify(clampedAttrs),
                ref_year: refYear,
              },
            });
            if (updated) {
              setDetailPlayer(updated);
            }
            const luaFields: Record<string, number> = {
              overallrating: Math.max(1, Math.min(99, Math.round(em.ovr))),
              potential: Math.max(1, Math.min(99, Math.round(em.pot))),
              birthdate: eaBirthDays,
              preferredposition1: em.positionId,
              preferredposition2: uniqueSecIds[0] ?? -1,
              preferredposition3: uniqueSecIds[1] ?? -1,
              preferredposition4: uniqueSecIds[2] ?? -1,
              ...(em.nationalityId && em.nationalityId > 0 ? { nationality: em.nationalityId } : {}),
              height: Math.max(140, Math.min(225, Math.round(em.height))),
              weight: Math.max(45, Math.min(130, Math.round(em.weight))),
              preferredfoot: em.preferredFoot,
              // En EA FC 25, skillmoves es 0..4 (0 = 1★, 4 = 5★); weakfootabilitytypecode es 1..5
              skillmoves: Math.max(0, Math.min(4, Math.round(em.skillMoves) - 1)),
              weakfootabilitytypecode: Math.max(1, Math.min(5, Math.round(em.weakFoot))),
              contractvaliduntil: Math.round(em.contractUntil),
              ...clampedAttrs,
            };
            await sendBridgeAction("edit_player", {
              ea_player_id: em.player.ea_player_id,
              fields: luaFields,
              names: {
                firstname: em.firstName.trim(),
                surname: em.lastName.trim(),
                commonname: em.commonName.trim(),
                playerjerseyname: em.jerseyName.trim(),
              },
              jersey: em.isOwnSquad && em.jersey >= 1 && em.jersey <= 99 ? Math.round(em.jersey) : null,
              wage: em.isOwnSquad && em.wage > 0 ? Math.round(em.wage) : null,
            });
            const nameChanged =
              em.firstName.trim() !== (em.player.first_name ?? "").trim() ||
              em.lastName.trim() !== (em.player.last_name ?? "").trim() ||
              em.commonName.trim() !== (em.player.common_name ?? "").trim() ||
              em.jerseyName.trim() !== (em.player.jersey_name ?? "").trim();
            setMarketRefreshTick((t) => t + 1);
            setEditPlayerModal(null);
            if (nameChanged) {
              setNoticeModal({
                tone: "success",
                title: "Nombre guardado en EA FC 25",
                message:
                  "Nombre aplicado en EA FC 25 (tabla editedplayernames). Guarda y recarga la partida para que aparezca en el juego.",
              });
            }
          } catch (err) {
            setEditPlayerModal((prev) => (prev ? { ...prev, saving: false } : null));
            setNoticeModal({
              tone: "error",
              title: "Error al guardar jugador",
              message: String(err),
            });
          }
        };

        return (
          <div className="modal-backdrop" onClick={() => !em.saving && setEditPlayerModal(null)}>
            <div
              className="card modal player-editor-modal"
              onClick={(e) => e.stopPropagation()}
            >
              <div className="match-detail-header">
                <div>
                  <span className="notice-badge">Editor de Jugador</span>
                  <h3 style={{ margin: "6px 0 2px" }}>{em.player.full_name}</h3>
                  <small className="muted">
                    Los cambios se guardan en Touchline FC y se aplican en caliente en EA FC 25 (solo campos numéricos seguros).
                  </small>
                </div>
                <button
                  type="button"
                  className="btn-secondary"
                  disabled={em.saving}
                  onClick={() => setEditPlayerModal(null)}
                >
                  Cerrar
                </button>
              </div>

              <div className="pill-select" role="tablist" aria-label="Secciones del editor">
                <button
                  type="button"
                  className={em.tab === "info" ? "active" : ""}
                  onClick={() => setEditPlayerModal((p) => (p ? { ...p, tab: "info" } : null))}
                >
                  Información
                </button>
                <button
                  type="button"
                  className={em.tab === "stats" ? "active" : ""}
                  onClick={() => setEditPlayerModal((p) => (p ? { ...p, tab: "stats" } : null))}
                >
                  Estadísticas (34)
                </button>
                <button
                  type="button"
                  className={em.tab === "appearance" ? "active" : ""}
                  onClick={() => setEditPlayerModal((p) => (p ? { ...p, tab: "appearance" } : null))}
                >
                  Aspecto físico (próximamente)
                </button>
              </div>

              {em.tab === "info" && (
                <div className="form-stack" style={{ gap: 10 }}>
                  <div className="editor-info-grid">
                    <label>
                      Nombre
                      <input
                        type="text"
                        value={em.firstName}
                        placeholder="Nombre"
                        onChange={(e) =>
                          setEditPlayerModal((p) => (p ? { ...p, firstName: e.target.value } : null))
                        }
                      />
                    </label>
                    <label>
                      Apellido
                      <input
                        type="text"
                        value={em.lastName}
                        placeholder="Apellido"
                        onChange={(e) =>
                          setEditPlayerModal((p) => (p ? { ...p, lastName: e.target.value } : null))
                        }
                      />
                    </label>
                    <label>
                      Apodo (opcional)
                      <input
                        type="text"
                        value={em.commonName}
                        placeholder="Ej. Pedri, Rodri..."
                        onChange={(e) =>
                          setEditPlayerModal((p) => (p ? { ...p, commonName: e.target.value } : null))
                        }
                      />
                    </label>
                    <label>
                      Nombre en camiseta
                      <input
                        type="text"
                        value={em.jerseyName}
                        placeholder="Ej. GRIEZMANN"
                        onChange={(e) =>
                          setEditPlayerModal((p) => (p ? { ...p, jerseyName: e.target.value } : null))
                        }
                      />
                    </label>
                    <label>
                      Año de nacimiento ({Math.max(14, refYear - (em.birthYear || refYear - 20))} años)
                      <input
                        type="number"
                        min={1970}
                        max={refYear - 14}
                        value={em.birthYear}
                        onChange={(e) =>
                          setEditPlayerModal((p) => (p ? { ...p, birthYear: Number(e.target.value) || refYear - 20 } : null))
                        }
                      />
                    </label>
                    <label>
                      Nacionalidad
                      <select
                        value={em.nationalityId ?? ""}
                        onChange={(e) => {
                          const nid = e.target.value ? Number(e.target.value) : null;
                          const found = nationalityOptions.find((n) => n.id === nid);
                          setEditPlayerModal((p) =>
                            p
                              ? {
                                  ...p,
                                  nationalityId: nid,
                                  nationalityName: found?.name ?? p.nationalityName,
                                }
                              : null
                          );
                        }}
                      >
                        <option value="">Sin especificar</option>
                        {em.nationalityId &&
                          !nationalityOptions.some((n) => n.id === em.nationalityId) && (
                            <option value={em.nationalityId}>
                              {em.nationalityName || `País #${em.nationalityId}`}
                            </option>
                          )}
                        {nationalityOptions.map((n) => (
                          <option key={n.id} value={n.id}>
                            {n.name}
                          </option>
                        ))}
                      </select>
                    </label>
                    <label>
                      Pie hábil
                      <select
                        value={em.preferredFoot}
                        onChange={(e) =>
                          setEditPlayerModal((p) => (p ? { ...p, preferredFoot: Number(e.target.value) } : null))
                        }
                      >
                        <option value={1}>Derecho</option>
                        <option value={2}>Zurdo</option>
                      </select>
                    </label>
                    <label>
                      Altura (cm)
                      <input
                        type="number"
                        min={140}
                        max={225}
                        value={em.height}
                        onChange={(e) =>
                          setEditPlayerModal((p) => (p ? { ...p, height: Number(e.target.value) || 175 } : null))
                        }
                      />
                    </label>
                    <label>
                      Peso (kg)
                      <input
                        type="number"
                        min={45}
                        max={130}
                        value={em.weight}
                        onChange={(e) =>
                          setEditPlayerModal((p) => (p ? { ...p, weight: Number(e.target.value) || 70 } : null))
                        }
                      />
                    </label>
                    <label>
                      Dorsal (1–99)
                      <input
                        type="number"
                        min={0}
                        max={99}
                        value={em.jersey}
                        disabled={!em.isOwnSquad}
                        title={!em.isOwnSquad ? "El dorsal solo se edita en jugadores de tu club" : undefined}
                        onChange={(e) =>
                          setEditPlayerModal((p) => (p ? { ...p, jersey: Number(e.target.value) || 0 } : null))
                        }
                      />
                    </label>
                    <label>
                      Fin de contrato (año)
                      <input
                        type="number"
                        min={2025}
                        max={2060}
                        value={em.contractUntil}
                        onChange={(e) =>
                          setEditPlayerModal((p) => (p ? { ...p, contractUntil: Number(e.target.value) || refYear + 2 } : null))
                        }
                      />
                    </label>
                    <label>
                      Salario semanal (€)
                      <input
                        type="number"
                        min={500}
                        step={500}
                        value={em.wage}
                        disabled={!em.isOwnSquad}
                        title={!em.isOwnSquad ? "El salario en vivo solo se edita en jugadores de tu club" : undefined}
                        onChange={(e) =>
                          setEditPlayerModal((p) => (p ? { ...p, wage: Number(e.target.value) || 500 } : null))
                        }
                      />
                    </label>
                  </div>
                  <small className="muted" style={{ fontSize: "0.76rem" }}>
                    Todos los cambios (incluido nombre, apodo, camiseta y año de nacimiento) se guardan en Touchline FC
                    y se envían directamente a EA FC 25. Navega por un menú del juego para que los aplique al instante.
                  </small>
                </div>
              )}

              {em.tab === "stats" && (
                <div className="form-stack" style={{ gap: 10 }}>
                  <div className="editor-stats-summary-bar">
                    <label>
                      Media (OVR)
                      <input
                        type="number"
                        min={1}
                        max={99}
                        value={em.ovr}
                        onChange={(e) =>
                          setEditPlayerModal((p) => (p ? { ...p, ovr: Number(e.target.value) || 1 } : null))
                        }
                      />
                    </label>
                    <label>
                      Potencial (POT)
                      <input
                        type="number"
                        min={1}
                        max={99}
                        value={em.pot}
                        onChange={(e) =>
                          setEditPlayerModal((p) => (p ? { ...p, pot: Number(e.target.value) || 1 } : null))
                        }
                      />
                    </label>
                    <label>
                      Posición principal
                      <select
                        value={em.positionId}
                        onChange={(e) =>
                          setEditPlayerModal((p) => (p ? { ...p, positionId: Number(e.target.value) } : null))
                        }
                      >
                        {POS_SELECT_OPTIONS.map((opt) => (
                          <option key={opt.id} value={opt.id}>
                            {opt.label}
                          </option>
                        ))}
                      </select>
                    </label>
                    <label>
                      Filigranas (★)
                      <select
                        value={em.skillMoves}
                        onChange={(e) =>
                          setEditPlayerModal((p) => (p ? { ...p, skillMoves: Number(e.target.value) } : null))
                        }
                      >
                        {[1, 2, 3, 4, 5].map((n) => (
                          <option key={n} value={n}>
                            {"★".repeat(n)} ({n})
                          </option>
                        ))}
                      </select>
                    </label>
                    <label>
                      Pierna mala (★)
                      <select
                        value={em.weakFoot}
                        onChange={(e) =>
                          setEditPlayerModal((p) => (p ? { ...p, weakFoot: Number(e.target.value) } : null))
                        }
                      >
                        {[1, 2, 3, 4, 5].map((n) => (
                          <option key={n} value={n}>
                            {"★".repeat(n)} ({n})
                          </option>
                        ))}
                      </select>
                    </label>
                  </div>

                  <div className="editor-stats-summary-bar" style={{ gridTemplateColumns: "repeat(3, minmax(0, 1fr))" }}>
                    {[0, 1, 2].map((slotIdx) => {
                      const val = em.secondaryPositions[slotIdx] ?? -1;
                      return (
                        <label key={slotIdx}>
                          Posición secundaria {slotIdx + 1}
                          <select
                            value={val}
                            onChange={(e) => {
                              const nextVal = Number(e.target.value);
                              setEditPlayerModal((p) => {
                                if (!p) return null;
                                const next = [...p.secondaryPositions];
                                while (next.length <= slotIdx) next.push(-1);
                                next[slotIdx] = nextVal;
                                return {
                                  ...p,
                                  secondaryPositions: next.filter(
                                    (id, idx) => id >= 0 && id !== p.positionId && next.indexOf(id) === idx
                                  ),
                                };
                              });
                            }}
                          >
                            <option value={-1}>Ninguna</option>
                            {POS_SELECT_OPTIONS.filter(
                              (opt) =>
                                opt.id !== em.positionId &&
                                (opt.id === val || !em.secondaryPositions.includes(opt.id))
                            ).map((opt) => (
                              <option key={opt.id} value={opt.id}>
                                {opt.label}
                              </option>
                            ))}
                          </select>
                        </label>
                      );
                    })}
                  </div>

                  <div className="editor-attrs-grid">
                    {ATTRIBUTE_GROUPS.map((grp) => {
                      const vals = grp.items.map((it) => em.attrs[it.key] ?? 50);
                      const avg = Math.round(vals.reduce((a, b) => a + b, 0) / Math.max(1, vals.length));
                      const bumpGroup = (delta: number) => {
                        setEditPlayerModal((prev) => {
                          if (!prev) return null;
                          const nextAttrs = { ...prev.attrs };
                          for (const it of grp.items) {
                            nextAttrs[it.key] = Math.max(1, Math.min(99, (nextAttrs[it.key] ?? 50) + delta));
                          }
                          return { ...prev, attrs: nextAttrs };
                        });
                      };
                      return (
                        <div key={grp.title} className="editor-attr-group">
                          <div className="editor-attr-group-head">
                            <strong>
                              {grp.title} <span className="muted">({avg})</span>
                            </strong>
                            <div style={{ display: "flex", gap: 3 }}>
                              <button type="button" className="btn-tiny" onClick={() => bumpGroup(-3)}>
                                -3
                              </button>
                              <button type="button" className="btn-tiny" onClick={() => bumpGroup(3)}>
                                +3
                              </button>
                            </div>
                          </div>
                          <div className="editor-attr-list">
                            {grp.items.map((it) => {
                              const curVal = em.attrs[it.key] ?? 50;
                              const valTone =
                                curVal >= 85 ? "attr-elite" : curVal >= 75 ? "attr-good" : curVal >= 60 ? "attr-mid" : "attr-low";
                              return (
                                <label key={it.key} className="editor-attr-row">
                                  <span>{it.label}</span>
                                  <input
                                    type="number"
                                    min={1}
                                    max={99}
                                    className={valTone}
                                    value={curVal}
                                    onChange={(e) => {
                                      const v = Number(e.target.value) || 1;
                                      setEditPlayerModal((prev) =>
                                        prev
                                          ? { ...prev, attrs: { ...prev.attrs, [it.key]: v } }
                                          : null
                                      );
                                    }}
                                  />
                                </label>
                              );
                            })}
                          </div>
                        </div>
                      );
                    })}
                  </div>

                  <div className="cal-footer-bar">
                    <div className="cal-legend-row">
                      <strong>Leyenda:</strong>
                      <span>
                        <i className="cal-legend-dot" style={{ background: "#10b981" }} />
                        {userLeagueName ?? "Liga"}
                      </span>
                      <span>
                        <i className="cal-legend-dot" style={{ background: "#38bdf8" }} />
                        Europa
                      </span>
                      <span>
                        <i className="cal-legend-dot" style={{ background: "#f59e0b" }} />
                        Copa
                      </span>
                      <span>
                        <i className="cal-legend-dot" style={{ background: "#a855f7" }} />
                        Supercopa
                      </span>
                    </div>
                    <div className="cal-legend-row">
                      <strong>Fechas clave de mercado:</strong>
                      <span>Verano: 15 Jun – 31 Ago (Deadline 24h)</span>
                      <span>·</span>
                      <span>Invierno: 1 Ene – 31 Ene (Deadline 24h)</span>
                    </div>
                  </div>
                </div>
              )}

              {em.tab === "appearance" && (
                <div className="card form-stack" style={{ background: "rgba(15, 23, 42, 0.55)" }}>
                  <h4 style={{ margin: 0 }}>Editor de Aspecto Físico en el Juego (Próximamente)</h4>
                  <p className="muted" style={{ margin: 0, fontSize: "0.86rem", lineHeight: 1.45 }}>
                    El bridge Lua (<code>edit_player</code>) ya tiene preparados los campos numéricos seguros en
                    EA FC 25 para modificar <strong>peinado y barba</strong>, <strong>botas y guantes</strong>,{" "}
                    <strong>mangas, medias y ajuste de camiseta</strong> y <strong>tatuajes</strong>. En una
                    próxima actualización añadiremos aquí el catálogo visual con vista previa en vivo.
                  </p>
                  <div className="editor-appearance-roadmap">
                    <span className="badge-soft">Peinado y Barba</span>
                    <span className="badge-soft">Botas y Guantes</span>
                    <span className="badge-soft">Equipación (Mangas / Medias)</span>
                    <span className="badge-soft">Tatuajes</span>
                  </div>
                </div>
              )}

              <div className="modal-actions">
                <button
                  type="button"
                  className="btn-secondary"
                  disabled={em.saving}
                  onClick={() => setEditPlayerModal(null)}
                >
                  Cancelar
                </button>
                <button
                  type="button"
                  disabled={em.saving || em.tab === "appearance"}
                  onClick={handleSaveEditedPlayer}
                >
                  {em.saving ? "Guardando..." : "Guardar cambios en BD y EA FC 25"}
                </button>
              </div>
            </div>
          </div>
        );
      })()}

      {conversation && (
        <PlayerConversation
          initialView={conversation.view}
          inGameDate={
            liveState?.career_date
              ? `${liveState.career_date.day}/${liveState.career_date.month}/${liveState.career_date.year}`
              : `1/8/${refYear}`
          }
          seasonLabel={getCurrentSeasonLabel()}
          userTeamName={liveState?.user_team_name ?? overview?.career_name ?? "Mi Club"}
          onClose={() => setConversation(null)}
          onResolved={(view) => {
            refreshInbox();
            refreshNews();
            refreshPromises();
            refreshTalkDeltas();
            const res = view.resolution;
            if (conversation.clause && res && res.stays !== null) {
              setIncomingTransferModal((prev) =>
                prev
                  ? {
                      ...prev,
                      clauseResult: {
                        stays: res.stays ?? false,
                        outcome: res.outcome,
                        morale_delta: res.morale_delta,
                        reply: res.reply,
                        context_note: res.context_note,
                        stay_score: res.stay_score ?? 0,
                        new_clause: res.new_clause ?? prev.clauseNewClause,
                        message: "",
                      },
                    }
                  : null
              );
            }
          }}
        />
      )}

      {pressView && (
        <PressConference
          initialView={pressView}
          seasonLabel={getCurrentSeasonLabel()}
          userTeamName={liveState?.user_team_name ?? overview?.career_name ?? "Mi Club"}
          onClose={() => setPressView(null)}
          onResolved={() => {
            refreshPressDeltas();
            refreshInbox();
            refreshNews();
          }}
        />
      )}

      {talkMenuOpen && detailPlayer && (() => {
        const liveDetail = liveState?.squad.find((s) => s.playerid === detailPlayer.ea_player_id);
        if (!liveDetail) return null;
        const topics = [
          ["motivate", "Motivar"],
          ["praise", "Felicitar"],
          ["warn", "Advertir"],
          ["promise_minutes", "Prometer minutos"],
          ["contract_future", "Acordar contrato"],
          ["request_exit", "Pide salir"],
          ["clause_discuss", "Hablar de su cláusula"],
          ["loan_discuss", "Hablar de cesión"],
          ["discuss_exit", "Hablar de su salida"],
        ] as const;
        return (
          <div className="modal-backdrop" onClick={() => setTalkMenuOpen(false)}>
            <div className="card modal modal-wide" onClick={(e) => e.stopPropagation()} style={{ maxWidth: 680 }}>
              <div className="section-head">
                <div>
                  <h3 style={{ margin: 0 }}>Hablar con {liveDetail.name ?? detailPlayer.full_name}</h3>
                  <small className="muted">Elige el tema de la conversación privada.</small>
                </div>
                <button type="button" className="btn-secondary" onClick={() => setTalkMenuOpen(false)}>
                  Cerrar
                </button>
              </div>
              <div
                style={{
                  display: "grid",
                  gridTemplateColumns: "repeat(auto-fill, minmax(195px, 1fr))",
                  gap: 10,
                  marginTop: 14,
                }}
              >
                {topics.map(([kind, label]) => {
                  const cooldown = talkCooldownReason(liveDetail.playerid, kind);
                  const hasPromise = playerPromises.some(
                    (pr) => pr.ea_player_id === liveDetail.playerid && pr.status === "active"
                  );
                  const severeInjury = playerInjuries.some(
                    (inj) =>
                      inj.ea_player_id === liveDetail.playerid &&
                      inj.status === "active" &&
                      inj.severity === "severe"
                  );
                  const blockedReason =
                    cooldown ??
                    (kind === "promise_minutes" && hasPromise
                      ? "Ya tiene una promesa activa."
                      : kind === "promise_minutes" && severeInjury
                        ? "Lesión grave: no prometas minutos ahora."
                        : null);
                  const eff = effectiveMorale(liveDetail, talkDeltas);
                  const contextHint =
                    kind === "praise"
                      ? liveDetail.avg_rating
                        ? `nota ${formatMatchRating(liveDetail.avg_rating)}`
                        : "sin nota aún"
                      : kind === "promise_minutes"
                        ? `${liveDetail.recent_minutes_14d ?? 0}' últimos 14 días`
                        : kind === "contract_future"
                          ? liveDetail.contract_until
                            ? `contrato hasta ${liveDetail.contract_until}`
                            : "sin contrato sincronizado"
                          : kind === "clause_discuss"
                            ? liveDetail.release_clause
                              ? `cláusula ${formatMoney(liveDetail.release_clause)}`
                              : "sin cláusula sincronizada"
                            : kind === "loan_discuss"
                              ? liveDetail.loan_listed
                                ? "cedible"
                                : `${liveDetail.recent_minutes_14d ?? 0}' últimos 14 días`
                              : kind === "request_exit" || kind === "discuss_exit"
                                ? liveDetail.transfer_listed
                                  ? "transferible"
                                  : "no transferible"
                                : eff.score !== null
                                  ? `moral ≈${Math.round(eff.score)}`
                                  : "moral sin dato";
                  return (
                    <button
                      key={kind}
                      type="button"
                      className="btn-secondary talk-btn"
                      style={{ textAlign: "left", padding: "10px 12px" }}
                      disabled={talkBusy || blockedReason !== null}
                      title={blockedReason ?? `${label} · ${contextHint}`}
                      onClick={() => {
                        setTalkMenuOpen(false);
                        handleTalkToPlayer(liveDetail.playerid, liveDetail.name ?? detailPlayer.full_name, kind);
                      }}
                    >
                      {label}
                      <small>{blockedReason ? blockedReason : contextHint}</small>
                    </button>
                  );
                })}
              </div>
            </div>
          </div>
        );
      })()}

      {dynamicOvrOpen && (
        <div className="modal-backdrop" onClick={() => !dynamicOvrBusy && setDynamicOvrOpen(false)}>
          <div className="card modal modal-wide" onClick={(e) => e.stopPropagation()} style={{ maxWidth: 880 }}>
            <div className="section-head">
              <div>
                <h3 style={{ margin: 0 }}>Motor de Overall Dinámico</h3>
                <small className="muted">
                  Evalúa rendimiento real (nota media, goles/asistencias/porterías a cero, minutos y edad) reduciendo el límite estático del POT.
                </small>
              </div>
              <button
                type="button"
                className="btn-secondary"
                disabled={dynamicOvrBusy}
                onClick={() => setDynamicOvrOpen(false)}
              >
                Cerrar
              </button>
            </div>
            <div className="table-wrap" style={{ maxHeight: 420, overflowY: "auto", marginTop: 10 }}>
              <table className="compact-table">
                <thead>
                  <tr>
                    <th style={{ width: 32 }}>Sel.</th>
                    <th>Jugador</th>
                    <th className="num">OVR</th>
                    <th className="num">Sugerido</th>
                    <th className="num">Δ</th>
                    <th>Motivo</th>
                  </tr>
                </thead>
                <tbody>
                  {dynamicOvrRows.map((row) => {
                    const checked = dynamicOvrSelected.has(row.ea_player_id);
                    const deltaColor =
                      row.delta > 0 ? "#4ade80" : row.delta < 0 ? "#f87171" : "var(--muted)";
                    return (
                      <tr key={row.ea_player_id}>
                        <td>
                          <input
                            type="checkbox"
                            checked={checked}
                            disabled={dynamicOvrBusy || row.delta === 0}
                            onChange={(e) => {
                              setDynamicOvrSelected((prev) => {
                                const next = new Set(prev);
                                if (e.target.checked) next.add(row.ea_player_id);
                                else next.delete(row.ea_player_id);
                                return next;
                              });
                            }}
                          />
                        </td>
                        <td><strong>{row.name}</strong></td>
                        <td className="num">{row.current_ovr}</td>
                        <td className="num"><strong>{row.suggested_ovr}</strong></td>
                        <td className="num" style={{ color: deltaColor, fontWeight: 700 }}>
                          {row.delta > 0 ? `+${row.delta}` : row.delta}
                        </td>
                        <td className="muted" style={{ fontSize: "0.78rem" }}>{row.reason}</td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
            <div className="modal-actions" style={{ marginTop: 12 }}>
              <button
                type="button"
                className="btn-secondary"
                disabled={dynamicOvrBusy}
                onClick={() => setDynamicOvrOpen(false)}
              >
                Cancelar
              </button>
              <button
                type="button"
                disabled={dynamicOvrBusy || dynamicOvrSelected.size === 0}
                onClick={async () => {
                  const chosen = dynamicOvrRows.filter(
                    (r) => dynamicOvrSelected.has(r.ea_player_id) && r.delta !== 0
                  );
                  if (chosen.length === 0) return;
                  setDynamicOvrBusy(true);
                  try {
                    await invoke<number>("apply_dynamic_ovr_updates", {
                      updates: chosen.map((r) => ({
                        ea_player_id: r.ea_player_id,
                        new_ovr: r.suggested_ovr,
                      })),
                    });
                    for (const r of chosen) {
                      await sendBridgeAction("edit_player", {
                        ea_player_id: r.ea_player_id,
                        fields: {
                          overallrating: r.suggested_ovr,
                        },
                      });
                    }
                    await sendBridgeAction("sync_state");
                    setDynamicOvrOpen(false);
                    setNoticeModal({
                      tone: "success",
                      title: "Overall Dinámico aplicado",
                      message: `Se han actualizado ${chosen.length} jugadores en TouchlineFC y enviado la actualización a EA FC 25.`,
                      details: chosen.map(
                        (r) => `${r.name}: ${r.current_ovr} → ${r.suggested_ovr} (${r.delta > 0 ? `+${r.delta}` : r.delta})`
                      ),
                    });
                  } catch (err) {
                    setNoticeModal({
                      tone: "error",
                      title: "Error al aplicar Overall Dinámico",
                      message: String(err),
                    });
                  } finally {
                    setDynamicOvrBusy(false);
                  }
                }}
              >
                {dynamicOvrBusy
                  ? "Aplicando..."
                  : `Aplicar (${dynamicOvrSelected.size}) en TouchlineFC y EA FC 25`}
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