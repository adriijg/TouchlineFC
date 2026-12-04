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
  wage_est: number;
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
}

export interface LiveCompStat {
  comp_id?: number | null;
  comp_name: string;
  apps: number;
  minutes_played?: number | null;
  goals: number;
  assists: number;
  avg_rating?: number | null;
  yellow_cards: number;
  red_cards: number;
  clean_sheets: number;
  xg?: number | null;
}

export interface LivePlayerMorale {
  morale?: number | null;
  contract?: number | null;
  playtime?: number | null;
  team_perf?: number | null;
  player_perf?: number | null;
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
  goals?: number;
  assists?: number;
  avg_rating?: number | null;
  yellow_cards?: number;
  red_cards?: number;
  clean_sheets?: number;
  xg?: number | null;
  squad_role?: number | null;
  morale?: LivePlayerMorale | null;
  comp_stats?: LiveCompStat[];
}

export interface CareerStatePayload {
  schema_version: number | null;
  in_cm: boolean;
  user_team_id: number | null;
  user_team_name: string | null;
  transfer_budget: number | null;
  career_date: CareerDate | null;
  trigger_event: string | null;
  updated_at: number | null;
  squad: LiveSquadPlayer[];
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
