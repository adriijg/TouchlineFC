export interface DefaultPaths {
  base_dir: string;
  seed_dir: string;
  seed_ready: boolean;
  careers_dir: string;
  bridge_dir: string;
}

export interface CareerFileInfo {
  name: string;
  path: string;
  size_bytes: number;
}

export interface ImportSummary {
  db_path: string;
  leagues_imported: number;
  teams_imported: number;
  players_imported: number;
}

export interface CareerOverview {
  career_name: string;
  season_label: string;
  leagues_count: number;
  teams_count: number;
  players_count: number;
}

export interface LeagueSummary {
  id: number;
  name: string;
  country: string;
  tier: number;
  teams_count: number;
}

export interface TeamSummary {
  id: number;
  ea_team_id: number | null;
  name: string;
  league_id: number | null;
  ovr: number;
  players_count: number;
}

export interface AttrRangeFilter {
  key: string;
  min?: number | null;
  max?: number | null;
}

export interface PlayerFilter {
  search?: string;
  team_id?: number | null;
  only_free_agents?: boolean;
  league_id?: number | null;
  gender?: number | null;
  positions?: string[] | null;
  nationality?: string | null;
  min_ovr?: number | null;
  max_ovr?: number | null;
  min_pot?: number | null;
  max_pot?: number | null;
  min_age?: number | null;
  max_age?: number | null;
  min_skill_moves?: number | null;
  min_weak_foot?: number | null;
  preferred_foot?: number | null;
  min_height?: number | null;
  max_height?: number | null;
  min_weight?: number | null;
  max_weight?: number | null;
  max_contract_until?: number | null;
  attr_filters?: AttrRangeFilter[] | null;
  sort_by?: string | null;
  reference_year?: number | null;
  limit?: number;
}

export interface PlayerRow {
  id: number;
  ea_player_id: number | null;
  ea_team_id: number | null;
  first_name?: string;
  last_name?: string;
  common_name?: string;
  jersey_name?: string;
  full_name: string;
  team_name: string;
  position: string;
  secondary_positions: string;
  nationality_id: number | null;
  nationality: string;
  birth_date: string;
  age: number | null;
  ovr: number;
  pot: number;
  skill_moves: number;
  weak_foot: number;
  preferred_foot: number;
  height: number;
  weight: number;
  market_value_est: number;
  market_value_real?: boolean;
  market_value_source?: "real_save" | "clause_ref" | "estimated" | string;
  wage_est: number;
  release_clause?: number;
  squad_role?: number;
  jersey_number: number | null;
  contract_until: number;
  attributes_json: string;
}

export interface CareerRules {
  salary_cap_enabled: boolean;
  dynamic_difficulty_enabled: boolean;
  realism_preset: string;
  fatigue_multiplier: number;
  growth_multiplier: number;
}

export interface CareerDate {
  day: number;
  month: number;
  year: number;
  hour?: number | null;
  minute?: number | null;
}

export interface LiveFixture {
  day: number;
  month: number;
  year: number;
  match_time?: string | null;
  home_team_id: number;
  away_team_id: number;
  home_name: string;
  away_name: string;
  comp_name: string;
  is_home: boolean;
  home_goals?: number | null;
  away_goals?: number | null;
  pen_home?: number | null;
  pen_away?: number | null;
  winner_team_id?: number | null;
  played: boolean;
}

export interface LiveStandingTeam {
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

export interface LiveLeagueLeaderItem {
  player_id: number;
  name: string;
  team_id: number;
  team_name: string;
  apps: number;
  value: number;
}

export interface LiveLeagueLeaders {
  scorers: LiveLeagueLeaderItem[];
  assisters: LiveLeagueLeaderItem[];
  clean_sheets: LiveLeagueLeaderItem[];
  yellows: LiveLeagueLeaderItem[];
  reds: LiveLeagueLeaderItem[];
  ratings: LiveLeagueLeaderItem[];
}

export interface LiveLeagueFixture {
  matchday: number;
  day: number;
  month: number;
  year: number;
  date_int: number;
  match_time?: string | null;
  home_team_id: number;
  away_team_id: number;
  home_name: string;
  away_name: string;
  home_goals?: number | null;
  away_goals?: number | null;
  pen_home?: number | null;
  pen_away?: number | null;
  winner_team_id?: number | null;
  played: boolean;
}

export interface LiveLeagueStanding {
  league_id: number;
  league_name: string;
  is_women: boolean;
  is_simulated?: boolean;
  teams: LiveStandingTeam[];
  leaders?: LiveLeagueLeaders;
  fixtures?: LiveLeagueFixture[];
}

export interface LiveCompProgress {
  season: number;
  comp_name: string;
  won_trophy: boolean;
}

export interface InboxMessage {
  id: number;
  created_at: string;
  in_game_date: string;
  category: string;
  sender_name: string;
  sender_team_id: number | null;
  ea_player_id: number | null;
  player_name: string | null;
  subject: string;
  body: string;
  payload_json: string;
  status: string;
  requires_action: boolean;
}

export interface PlayerPromise {
  id: number;
  ea_player_id: number;
  player_name: string;
  promise_type: string;
  baseline_minutes: number;
  baseline_matches: number;
  target_delta_minutes: number;
  created_date: string;
  deadline_date: string;
  status: "active" | "kept" | "broken" | string;
  resolved_date: string;
}

export interface IncomingTransferReply {
  outcome: "accepted" | "counter" | "rejected" | string;
  club_offer: number;
  patience_left: number;
  message: string;
}

export interface ClauseStayResult {
  stays: boolean;
  outcome: "stays" | "leaves" | string;
  morale_delta: number;
  reply: string;
  context_note: string;
  stay_score: number;
  new_clause: number;
  message: string;
}

export interface IncomingLoanReply {
  outcome: "accepted" | "counter" | "rejected" | string;
  club_wage_split_pct: number;
  patience_left: number;
  message: string;
}

export interface PlayerInjury {
  id: number;
  ea_player_id: number;
  player_name: string;
  injury_name: string;
  severity: "knock" | "mild" | "moderate" | "severe" | string;
  cause: string;
  start_date: string;
  expected_return_date: string;
  duration_days: number;
  remaining_days: number;
  status: "active" | "recovered" | "rushed" | string;
  resolved_date: string;
  injury_zone: string;
  fitness_impact: number;
  fitness_restored: boolean;
  is_infiltrated?: boolean;
  infiltrated_on_date?: string;
}

export interface PlayerMedicalProfile {
  ea_player_id: number;
  label: string;
  proneness_factor: number;
  total_injuries: number;
  severe_knee_history: boolean;
  weak_zone: string | null;
  note: string;
}

export interface InjurySyncResponse {
  injuries: PlayerInjury[];
  newly_injured_ids: number[];
  newly_recovered_ids: number[];
  medical_profiles: PlayerMedicalProfile[];
}

export interface RushRecoveryResponse {
  outcome: "rushed" | "relapse" | string;
  message: string;
  injuries: PlayerInjury[];
}

export interface PlayerSeasonHistoryRow {
  id: number;
  season_label: string;
  ea_player_id: number;
  player_name: string;
  ea_team_id: number;
  team_name: string;
  ovr: number;
  apps: number;
  minutes_played: number;
  goals: number;
  assists: number;
  xg: number;
  avg_rating: number;
  yellow_cards: number;
  red_cards: number;
  clean_sheets: number;
}

export interface PlayerCompetitionStatRow {
  id: number;
  season_label: string;
  ea_player_id: number;
  player_name: string;
  ea_team_id: number;
  team_name: string;
  ea_league_id: number;
  league_name: string;
  apps: number;
  minutes_played: number;
  goals: number;
  assists: number;
  xg: number;
  avg_rating: number;
  yellow_cards: number;
  red_cards: number;
  clean_sheets: number;
}

export interface PriorClubSeasonStat {
  ea_player_id: number;
  apps: number;
  minutes_played: number;
  goals: number;
  assists: number;
  xg: number;
  avg_rating_weighted: number;
  yellow_cards: number;
  red_cards: number;
  clean_sheets: number;
  team_names: string;
}

export interface ClubTransferHistoryRow {
  id: number;
  season_label: string;
  in_game_date: string;
  ea_player_id: number;
  player_name: string;
  from_team_id: number | null;
  from_team_name: string;
  to_team_id: number | null;
  to_team_name: string;
  fee: number;
  wage: number;
  transfer_type: "signing" | "sale" | "loan_in" | "loan_out" | "free" | "release" | string;
  notes: string;
}

export interface PlayerMovementRow {
  id: number;
  season_label: string;
  in_game_date: string;
  ea_player_id: number;
  player_name: string;
  from_team_id: number | null;
  from_team_name: string;
  to_team_id: number | null;
  to_team_name: string;
  fee: number;
  wage: number;
  contract_years: number;
  loan_months: number;
  buy_option_type: "none" | "optional" | "mandatory" | string;
  buy_option_fee: number;
  sell_on_pct: number;
  movement_type: string;
  notes: string;
}

export interface LeagueChampionRow {
  season_label: string;
  ea_team_id: number;
  team_name: string;
}

export interface PendingTransferRow {
  id: number;
  season_label: string;
  agreed_date: string;
  effective_date: string;
  effective_date_int: number;
  action: "transfer_player" | "sell_player" | "loan_player" | string;
  transfer_type: "signing" | "sale" | "loan_in" | "loan_out" | string;
  ea_player_id: number;
  db_player_id: number | null;
  player_name: string;
  from_team_id: number | null;
  from_team_name: string;
  to_team_id: number | null;
  to_team_name: string;
  fee: number;
  signing_bonus: number;
  wage: number;
  contract_years: number;
  release_clause: number;
  loan_months: number;
  buy_option_type: string;
  buy_option_fee: number;
  sell_on_pct: number;
  notes: string;
  status: string;
  executed_date: string;
}

export interface LiveMatchup {
  home_team_id: number;
  away_team_id: number;
  home_name: string;
  away_name: string;
  comp_name: string;
  is_home: boolean;
}

export interface LiveCompStat {
  comp_id?: number | null;
  comp_name: string;
  apps: number;
  minutes_played?: number | null;
  goals: number;
  assists: number;
  avg_rating?: number | null;
  avg_raw?: number | null;
  yellow_cards: number;
  red_cards: number;
  clean_sheets: number;
  saves?: number | null;
  motm?: number | null;
  goals_conceded?: number | null;
  xg?: number | null;
}

export interface LivePlayerMorale {
  morale?: number | null;
  contract?: number | null;
  playtime?: number | null;
  team_perf?: number | null;
  player_perf?: number | null;
}

export interface LiveMatchMinuteEntry {
  date_int: number;
  mins: number;
  rating?: number | null;
  position?: number | null;
}

export interface LiveSquadPlayer {
  playerid: number;
  name: string | null;
  ovr: number | null;
  pot: number | null;
  position_id: number | null;
  jersey: number | null;
  contract_until: number | null;
  wage?: number | null;
  release_clause?: number | null;
  nationality_id: number | null;
  transfer_listed: boolean;
  loan_listed: boolean;
  apps?: number;
  minutes_played?: number | null;
  recent_minutes_14d?: number | null;
  match_minutes?: LiveMatchMinuteEntry[];
  goals?: number;
  assists?: number;
  avg_rating?: number | null;
  yellow_cards?: number;
  red_cards?: number;
  clean_sheets?: number;
  xg?: number | null;
  squad_role?: number | null;
  age?: number | null;
  morale?: LivePlayerMorale | null;
  comp_stats?: LiveCompStat[];
  game_injured?: boolean;
  game_injury_type?: number | null;
  game_recovery_days?: number | null;
  game_suspended?: boolean;
  game_suspension_games?: number | null;
  game_suspension_comp?: string | null;
}

export interface LiveYouthPlayer {
  playerid: number;
  name?: string | null;
  ovr?: number | null;
  pot?: number | null;
  position_id?: number | null;
  nationality_id?: number | null;
  age?: number | null;
  height?: number | null;
  weight?: number | null;
  preferred_foot?: number | null;
  skill_moves?: number | null;
  weak_foot?: number | null;
  months_in_squad: number;
  player_tier?: number | null;
  player_type?: number | null;
  potential_variance?: number | null;
  swing_low_potential?: number | null;
  appearances: number;
  goals: number;
  attributes?: Record<string, number>;
}

export interface LiveYouthScout {
  scoutid: number;
  experience: number;
  knowledge: number;
  nationality_id?: number | null;
  region_id?: number | null;
  state: number;
}

export interface LiveYouthMission {
  scoutid: number;
  nationality_id?: number | null;
  player_position?: number | null;
  player_type?: number | null;
  duration_id?: number | null;
  mission_cost?: number | null;
  returning_date?: number | null;
  preferred_position1?: number | null;
}

export interface LivePlayerAward {
  playerid: number;
  player_name?: string | null;
  team_id?: number | null;
  team_name?: string | null;
  season?: number | null;
  typeid: number;
  count: number;
}

export interface LiveTeamKit {
  teamid: number;
  teamkittypeid: number;
  fields: Record<string, number>;
  has_comp_override?: boolean;
}

export interface CareerStatePayload {
  schema_version: number | null;
  in_cm: boolean;
  partial?: boolean;
  user_team_id: number | null;
  user_team_name: string | null;
  user_league_id?: number | null;
  is_national_team?: boolean;
  transfer_budget: number | null;
  career_date: CareerDate | null;
  trigger_event: string | null;
  updated_at: number | null;
  squad: LiveSquadPlayer[];
  fixtures?: LiveFixture[];
  matchups?: LiveMatchup[];
  standings?: LiveLeagueStanding[];
  comp_progress?: LiveCompProgress[];
  transfer_history?: LiveTransferHistoryItem[];
  all_player_stats?: LiveSeasonStatEntry[];
  player_links?: LivePlayerLink[];
  youth_academy?: LiveYouthPlayer[];
  youth_scouts?: LiveYouthScout[];
  youth_missions?: LiveYouthMission[];
  player_awards?: LivePlayerAward[];
  board_confidence?: number | null;
  manager_prestige?: number | null;
  team_sheets?: Record<string, { formation_id?: number | null; starters: number[] }>;
  team_kits?: LiveTeamKit[];
}

export interface LivePlayerLink {
  ea_player_id: number;
  ea_team_id: number;
  jersey: number;
}

export interface LiveSeasonStatEntry {
  ea_player_id: number;
  player_name: string;
  ea_team_id: number;
  team_name: string;
  apps: number;
  goals: number;
  assists: number;
  clean_sheets: number;
  yellow_cards: number;
  red_cards: number;
  avg_rating: number;
}

export interface LiveTransferHistoryItem {
  ea_player_id: number;
  player_name: string;
  from_team_id: number | null;
  from_team_name: string;
  to_team_id: number | null;
  to_team_name: string;
  fee: number;
  transfer_type: string;
  in_game_date: string;
}

export interface BridgeCommand {
  id: string;
  action: string;
  created_at: number;
}

export interface CommandAckPayload {
  id: string;
  action: string;
  ok: boolean;
  message: string | null;
  executed_at: number | null;
  processed_ids?: string[];
}

export interface BridgeStatus {
  bridge_dir: string;
  watching: boolean;
  last_state: CareerStatePayload | null;
  pending_command: BridgeCommand | null;
}

export interface LiveEditorInfo {
  found: boolean;
  le_install_dir: string | null;
  launcher_exists: boolean;
  autorun_installed: boolean;
}

export interface AssetsStatus {
  assets_dir: string;
  renders_dir: string;
  crests_count: number;
  flags_count: number;
  renders_count: number;
}

export interface ClubNegotiationReply {
  status: "accepted" | "counter" | "rejected";
  counter_fee: number | null;
  patience_left: number;
  message: string;
}

export interface ContractNegotiationReply {
  status: "accepted" | "counter" | "rejected";
  counter_wage: number | null;
  counter_years: number | null;
  counter_bonus: number | null;
  patience_left: number;
  message: string;
}

export interface PlayedMatchPlayerRow {
  id: number;
  match_id: number;
  ea_player_id: number;
  player_name: string;
  position_id: number | null;
  minutes_played: number;
  goals: number;
  assists: number;
  yellow_cards: number;
  red_cards: number;
  clean_sheets: number;
  saves: number;
  rating: number | null;
  is_motm: boolean;
  is_starter?: boolean;
  team_side?: string;
}

export interface PlayedMatchRow {
  id: number;
  season_label: string;
  match_date_int: number;
  match_date: string;
  comp_id: number;
  comp_name: string;
  user_team_name: string;
  home_team_name: string;
  away_team_name: string;
  user_goals: number | null;
  opp_goals: number | null;
  is_home: boolean | null;
  source: string;
  home_possession?: number | null;
  away_possession?: number | null;
  home_shots?: number | null;
  away_shots?: number | null;
  home_shots_on_target?: number | null;
  away_shots_on_target?: number | null;
  home_fouls?: number | null;
  away_fouls?: number | null;
  home_corners?: number | null;
  away_corners?: number | null;
  home_yellow_cards?: number | null;
  away_yellow_cards?: number | null;
  home_red_cards?: number | null;
  away_red_cards?: number | null;
  home_xg?: number | null;
  away_xg?: number | null;
  events?: MatchEventRow[];
  players: PlayedMatchPlayerRow[];
}

export interface PlayerMatchMinuteRecord {
  match_date_int: number;
  match_date: string;
  minsplayed: number;
  rating: number | null;
  position_id: number | null;
  comp_id: number | null;
  comp_name: string | null;
  score_label: string | null;
}

export interface MatchEventRow {
  minute: number | null;
  event_type: string;
  ea_player_id: number | null;
  player_name: string;
  team_name: string;
  detail: string;
}

export interface TalkResult {
  message: string;
  morale_delta: number;
  reply: string;
  outcome: "positive" | "neutral" | "negative" | "blocked";
  context_note: string;
  promise_target_minutes: number | null;
}

export interface ConversationLine {
  speaker: "player" | "manager" | string;
  text: string;
}

export interface ConversationOption {
  id: string;
  label: string;
  tone: string;
  hint: string;
}

export interface ConversationResolution {
  outcome: string;
  morale_delta: number;
  reply: string;
  context_note: string;
  promise_target_minutes: number | null;
  stays: boolean | null;
  stay_score: number | null;
  new_clause: number | null;
}

export interface ConversationView {
  session_id: number;
  player_name: string;
  topic: string;
  turn: number;
  total_turns: number;
  mood: string;
  transcript: ConversationLine[];
  options: ConversationOption[];
  blocked_reason: string | null;
  resolution: ConversationResolution | null;
}

export interface TalkDeltaRow {
  ea_player_id: number;
  morale_delta: number;
  days_ago: number;
  talk_type: string;
  in_game_date: string;
}

export type NewsCategory =
  | "resultado"
  | "fichaje"
  | "lesion"
  | "sancion"
  | "hito"
  | "club"
  | "competicion";

export interface NewsItem {
  id: number;
  dedupe_key: string;
  season_label: string;
  in_game_date: string;
  date_int: number;
  category: NewsCategory | string;
  importance: number;
  source_type: string;
  source_id: number | null;
  headline: string;
  body: string;
  payload_json: string;
  ea_player_id: number | null;
  ea_team_id: number | null;
  is_read: boolean;
  created_at: string;
}

export interface SeasonArchiveRow {
  season_label: string;
  user_team_name: string;
  league_name: string;
  league_pos: number | null;
  played: number;
  won: number;
  drawn: number;
  lost: number;
  gf: number;
  ga: number;
  pts: number;
  trophies: string;
}

export interface SimPlayerStats {
  ea_player_id: number;
  name: string;
  team_name: string;
  position: string;
  apps: number;
  minutes: number;
  goals: number;
  assists: number;
  xg: number;
  avg_rating: number;
  clean_sheets: number;
}

export interface PerformanceOvrResult {
  ea_player_id: number;
  name: string;
  current_ovr: number;
  suggested_ovr: number;
  delta: number;
  reason: string;
}

// --- Sexta pasada: rueda de prensa, ojeo y academia ---

export interface PressContextInput {
  kind: "pre" | "post" | string;
  season_label: string;
  in_game_date: string;
  match_date_int: number;
  comp_name: string;
  opponent_name: string;
  is_home: boolean;
  user_team_name: string;
  user_goals: number | null;
  opp_goals: number | null;
  league_position: number | null;
  league_teams: number | null;
  opponent_position: number | null;
  recent_form: string;
  injured_count: number;
  top_scorer_name: string;
  top_scorer_goals: number;
  transfer_window_open: boolean | null;
}

export interface PressResolution {
  outcome: string;
  board_delta: number;
  fans_delta: number;
  squad_delta: number;
  headline: string;
  context_note: string;
}

export interface PressView {
  session_id: number;
  kind: string;
  title: string;
  turn: number;
  total_turns: number;
  mood: string;
  transcript: ConversationLine[];
  options: ConversationOption[];
  blocked_reason: string | null;
  resolution: PressResolution | null;
  dedupe_key: string;
}

export interface PressDeltaRow {
  board_delta: number;
  fans_delta: number;
  squad_delta: number;
  days_ago: number;
  in_game_date: string;
  kind: string;
}

export interface Scout {
  id: number;
  name: string;
  focus_type: string; // league|position|free_agents|prospects|expiring|any
  focus_value: string;
  judging_ability: number;
  judging_potential: number;
  status: string;
  created_date: string;
  last_report_date: string;
  reports_count: number;
}

export interface ScoutReport {
  id: number;
  scout_id: number;
  scout_name: string;
  ea_player_id: number;
  player_name: string;
  team_name: string;
  league_name: string;
  position: string;
  age: number | null;
  ovr: number;
  pot: number;
  observed_ovr: number;
  observed_pot: number;
  grade: string;
  score: number;
  recommendation: string;
  summary: string;
  strengths: string;
  concerns: string;
  est_value: number;
  est_wage: number;
  contract_until: number;
  in_game_date: string;
  season_label: string;
  status: string; // new|shortlisted|dismissed
}

export interface AcademyPlayer {
  id: number;
  first_name: string;
  last_name: string;
  full_name: string;
  birth_date: string;
  age: number;
  position: string;
  position_id: number;
  nationality: string;
  height: number;
  weight: number;
  preferred_foot: number;
  skill_moves: number;
  weak_foot: number;
  ovr: number;
  pot: number;
  attributes_json: string;
  trait_label: string;
  status: string; // academy|scouted|promoted|released
  intake_season: string;
  joined_date: string;
  last_evaluated_date: string;
  ea_player_id: number | null;
  promoted_date: string;
  coach_grade: string;
  coach_recommendation: string;
  progress_note: string;
  training_focus: string;
}

export interface AcademyScoutMission {
  id: number;
  scout_label: string;
  country_name: string;
  position_focus: string;
  duration_months: number;
  start_date: string;
  next_report_date: string;
  end_date: string;
  reports_done: number;
  status: string; // active|completed
}

export interface AcademyEvent {
  id: number;
  academy_player_id: number;
  player_name: string;
  in_game_date: string;
  event_type: string;
  ovr_before: number;
  ovr_after: number;
  pot: number;
  note: string;
}
