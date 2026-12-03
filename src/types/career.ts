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
  name: string;
  league_id: number | null;
  ovr: number;
  players_count: number;
}

export interface PlayerFilter {
  search?: string;
  team_id?: number | null;
  league_id?: number | null;
  limit?: number;
}

export interface PlayerRow {
  id: number;
  ea_player_id: number | null;
  full_name: string;
  team_name: string;
  position: string;
  nationality: string;
  birth_date: string;
  ovr: number;
  pot: number;
  pace: number;
  jersey_number: number | null;
  contract_until: number;
}

export interface CareerDate {
  day: number;
  month: number;
  year: number;
}

export interface LiveSquadPlayer {
  playerid: number;
  name: string | null;
  ovr: number | null;
  pot: number | null;
  position_id: number | null;
  jersey: number | null;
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
