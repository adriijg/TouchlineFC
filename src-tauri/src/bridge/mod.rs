use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use notify::{Config, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::error::AppError;

pub mod fc25_mem;
pub mod fc25_save;
pub mod fifamod;
pub mod spike1_http;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CareerDate {
    pub day: i64,
    pub month: i64,
    pub year: i64,
    #[serde(default)]
    pub hour: Option<i64>,
    #[serde(default)]
    pub minute: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveFixture {
    pub day: i64,
    pub month: i64,
    pub year: i64,
    #[serde(default)]
    pub match_time: Option<String>,
    pub home_team_id: i64,
    pub away_team_id: i64,
    pub home_name: String,
    pub away_name: String,
    pub comp_name: String,
    pub is_home: bool,
    #[serde(default)]
    pub home_goals: Option<i64>,
    #[serde(default)]
    pub away_goals: Option<i64>,
    #[serde(default)]
    pub pen_home: Option<i64>,
    #[serde(default)]
    pub pen_away: Option<i64>,
    #[serde(default)]
    pub winner_team_id: Option<i64>,
    #[serde(default)]
    pub played: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveStandingTeam {
    pub team_id: i64,
    pub name: String,
    pub pos: i64,
    pub played: i64,
    pub won: i64,
    pub drawn: i64,
    pub lost: i64,
    pub gf: i64,
    pub ga: i64,
    pub gd: i64,
    pub pts: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveLeagueLeaderItem {
    pub player_id: i64,
    pub name: String,
    pub team_id: i64,
    pub team_name: String,
    pub apps: i64,
    pub value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LiveLeagueLeaders {
    #[serde(default)]
    pub scorers: Vec<LiveLeagueLeaderItem>,
    #[serde(default)]
    pub assisters: Vec<LiveLeagueLeaderItem>,
    #[serde(default)]
    pub clean_sheets: Vec<LiveLeagueLeaderItem>,
    #[serde(default)]
    pub yellows: Vec<LiveLeagueLeaderItem>,
    #[serde(default)]
    pub reds: Vec<LiveLeagueLeaderItem>,
    #[serde(default)]
    pub ratings: Vec<LiveLeagueLeaderItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveLeagueFixture {
    #[serde(default)]
    pub matchday: i64,
    pub day: i64,
    pub month: i64,
    pub year: i64,
    #[serde(default)]
    pub date_int: i64,
    #[serde(default)]
    pub match_time: Option<String>,
    pub home_team_id: i64,
    pub away_team_id: i64,
    pub home_name: String,
    pub away_name: String,
    #[serde(default)]
    pub home_goals: Option<i64>,
    #[serde(default)]
    pub away_goals: Option<i64>,
    #[serde(default)]
    pub pen_home: Option<i64>,
    #[serde(default)]
    pub pen_away: Option<i64>,
    #[serde(default)]
    pub winner_team_id: Option<i64>,
    #[serde(default)]
    pub played: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveLeagueStanding {
    pub league_id: i64,
    pub league_name: String,
    #[serde(default)]
    pub is_women: bool,
    #[serde(default)]
    pub is_simulated: bool,
    pub teams: Vec<LiveStandingTeam>,
    #[serde(default)]
    pub leaders: LiveLeagueLeaders,
    #[serde(default)]
    pub fixtures: Vec<LiveLeagueFixture>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveCompProgress {
    pub season: i64,
    pub comp_name: String,
    #[serde(default)]
    pub won_trophy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveMatchup {
    pub home_team_id: i64,
    pub away_team_id: i64,
    pub home_name: String,
    pub away_name: String,
    pub comp_name: String,
    pub is_home: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveCompStat {
    pub comp_id: Option<i64>,
    pub comp_name: String,
    pub apps: i64,
    pub minutes_played: Option<i64>,
    pub goals: i64,
    pub assists: i64,
    pub avg_rating: Option<f64>,
    #[serde(default)]
    pub avg_raw: Option<f64>,
    pub yellow_cards: i64,
    pub red_cards: i64,
    pub clean_sheets: i64,
    #[serde(default)]
    pub saves: Option<i64>,
    #[serde(default)]
    pub motm: Option<i64>,
    #[serde(default)]
    pub goals_conceded: Option<i64>,
    pub xg: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LivePlayerMorale {
    pub morale: Option<i64>,
    pub contract: Option<i64>,
    pub playtime: Option<i64>,
    pub team_perf: Option<i64>,
    pub player_perf: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveMatchMinuteEntry {
    pub date_int: i64,
    pub mins: i64,
    #[serde(default)]
    pub rating: Option<f64>,
    #[serde(default)]
    pub position: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveSquadPlayer {
    pub playerid: i64,
    pub name: Option<String>,
    pub ovr: Option<i64>,
    pub pot: Option<i64>,
    pub position_id: Option<i64>,
    pub jersey: Option<i64>,
    pub contract_until: Option<i64>,
    pub wage: Option<i64>,
    pub release_clause: Option<i64>,
    pub nationality_id: Option<i64>,
    #[serde(default)]
    pub transfer_listed: bool,
    #[serde(default)]
    pub loan_listed: bool,
    #[serde(default)]
    pub apps: Option<i64>,
    #[serde(default)]
    pub minutes_played: Option<i64>,
    #[serde(default)]
    pub recent_minutes_14d: Option<i64>,
    #[serde(default)]
    pub match_minutes: Vec<LiveMatchMinuteEntry>,
    #[serde(default)]
    pub goals: Option<i64>,
    #[serde(default)]
    pub assists: Option<i64>,
    #[serde(default)]
    pub avg_rating: Option<f64>,
    #[serde(default)]
    pub yellow_cards: Option<i64>,
    #[serde(default)]
    pub red_cards: Option<i64>,
    #[serde(default)]
    pub clean_sheets: Option<i64>,
    #[serde(default)]
    pub xg: Option<f64>,
    #[serde(default)]
    pub squad_role: Option<i64>,
    #[serde(default)]
    pub morale: Option<LivePlayerMorale>,
    #[serde(default)]
    pub comp_stats: Vec<LiveCompStat>,
    #[serde(default)]
    pub game_injured: bool,
    #[serde(default)]
    pub game_injury_type: Option<i64>,
    #[serde(default)]
    pub game_recovery_days: Option<i64>,
    #[serde(default)]
    pub game_suspended: bool,
    #[serde(default)]
    pub game_suspension_games: Option<i64>,
    #[serde(default)]
    pub game_suspension_comp: Option<String>,
    /// Edad si el bridge la expone; None en payloads antiguos.
    #[serde(default)]
    pub age: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveTransferHistoryItem {
    pub ea_player_id: i64,
    pub player_name: String,
    pub from_team_id: Option<i64>,
    pub from_team_name: String,
    pub to_team_id: Option<i64>,
    pub to_team_name: String,
    #[serde(default)]
    pub fee: i64,
    #[serde(default)]
    pub transfer_type: String,
    #[serde(default)]
    pub in_game_date: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveSeasonStatEntry {
    pub ea_player_id: i64,
    pub player_name: String,
    pub ea_team_id: i64,
    pub team_name: String,
    #[serde(default)]
    pub apps: i64,
    #[serde(default)]
    pub goals: i64,
    #[serde(default)]
    pub assists: i64,
    #[serde(default)]
    pub clean_sheets: i64,
    #[serde(default)]
    pub yellow_cards: i64,
    #[serde(default)]
    pub red_cards: i64,
    #[serde(default)]
    pub avg_rating: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LivePlayerLink {
    pub ea_player_id: i64,
    pub ea_team_id: i64,
    #[serde(default)]
    pub jersey: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveYouthPlayer {
    pub playerid: i64,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub ovr: Option<i64>,
    #[serde(default)]
    pub pot: Option<i64>,
    #[serde(default)]
    pub position_id: Option<i64>,
    #[serde(default)]
    pub nationality_id: Option<i64>,
    #[serde(default)]
    pub age: Option<i64>,
    #[serde(default)]
    pub height: Option<i64>,
    #[serde(default)]
    pub weight: Option<i64>,
    #[serde(default)]
    pub preferred_foot: Option<i64>,
    #[serde(default)]
    pub skill_moves: Option<i64>,
    #[serde(default)]
    pub weak_foot: Option<i64>,
    #[serde(default)]
    pub months_in_squad: i64,
    #[serde(default)]
    pub player_tier: Option<i64>,
    #[serde(default)]
    pub player_type: Option<i64>,
    #[serde(default)]
    pub potential_variance: Option<i64>,
    #[serde(default)]
    pub swing_low_potential: Option<i64>,
    #[serde(default)]
    pub appearances: i64,
    #[serde(default)]
    pub goals: i64,
    #[serde(default)]
    pub attributes: std::collections::HashMap<String, i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveYouthScout {
    pub scoutid: i64,
    #[serde(default)]
    pub experience: i64,
    #[serde(default)]
    pub knowledge: i64,
    #[serde(default)]
    pub nationality_id: Option<i64>,
    #[serde(default)]
    pub region_id: Option<i64>,
    #[serde(default)]
    pub state: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveYouthMission {
    pub scoutid: i64,
    #[serde(default)]
    pub nationality_id: Option<i64>,
    #[serde(default)]
    pub player_position: Option<i64>,
    #[serde(default)]
    pub player_type: Option<i64>,
    #[serde(default)]
    pub duration_id: Option<i64>,
    #[serde(default)]
    pub mission_cost: Option<i64>,
    #[serde(default)]
    pub returning_date: Option<i64>,
    #[serde(default)]
    pub preferred_position1: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LivePlayerAward {
    pub playerid: i64,
    #[serde(default)]
    pub player_name: Option<String>,
    #[serde(default)]
    pub team_id: Option<i64>,
    #[serde(default)]
    pub team_name: Option<String>,
    #[serde(default)]
    pub season: Option<i64>,
    #[serde(default)]
    pub typeid: i64,
    #[serde(default)]
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LiveTeamSheet {
    #[serde(default)]
    pub formation_id: Option<i64>,
    #[serde(default)]
    pub starters: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LiveTeamKit {
    #[serde(default)]
    pub teamid: i64,
    #[serde(default)]
    pub teamkittypeid: i64,
    #[serde(default)]
    pub fields: std::collections::HashMap<String, i64>,
    #[serde(default)]
    pub has_comp_override: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CareerStatePayload {
    pub schema_version: Option<i64>,
    pub in_cm: bool,
    #[serde(default)]
    pub partial: bool,
    pub user_team_id: Option<i64>,
    pub user_team_name: Option<String>,
    #[serde(default)]
    pub user_league_id: Option<i64>,
    #[serde(default)]
    pub is_national_team: bool,
    pub transfer_budget: Option<i64>,
    pub career_date: Option<CareerDate>,
    pub trigger_event: Option<String>,
    pub updated_at: Option<i64>,
    #[serde(default)]
    pub squad: Vec<LiveSquadPlayer>,
    #[serde(default)]
    pub fixtures: Vec<LiveFixture>,
    #[serde(default)]
    pub matchups: Vec<LiveMatchup>,
    #[serde(default)]
    pub standings: Vec<LiveLeagueStanding>,
    #[serde(default)]
    pub comp_progress: Vec<LiveCompProgress>,
    #[serde(default)]
    pub transfer_history: Vec<LiveTransferHistoryItem>,
    #[serde(default)]
    pub all_player_stats: Vec<LiveSeasonStatEntry>,
    #[serde(default)]
    pub player_links: Vec<LivePlayerLink>,
    #[serde(default)]
    pub youth_academy: Vec<LiveYouthPlayer>,
    #[serde(default)]
    pub youth_scouts: Vec<LiveYouthScout>,
    #[serde(default)]
    pub youth_missions: Vec<LiveYouthMission>,
    #[serde(default)]
    pub player_awards: Vec<LivePlayerAward>,
    #[serde(default)]
    pub board_confidence: Option<i64>,
    #[serde(default)]
    pub manager_prestige: Option<i64>,
    #[serde(default)]
    pub team_sheets: std::collections::HashMap<String, LiveTeamSheet>,
    #[serde(default)]
    pub team_kits: Vec<LiveTeamKit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeCommand {
    pub id: String,
    pub action: String,
    pub payload: serde_json::Value,
    pub created_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandAckPayload {
    pub id: String,
    pub action: String,
    pub ok: bool,
    pub message: Option<String>,
    pub executed_at: Option<i64>,
    #[serde(default)]
    pub processed_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BridgeStatus {
    pub bridge_dir: String,
    pub watching: bool,
    pub last_state: Option<CareerStatePayload>,
    pub pending_command: Option<BridgeCommand>,
    #[serde(default)]
    pub last_match_result: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AppUserConfig {
    pub le_install_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveEditorInfo {
    pub found: bool,
    pub le_install_dir: Option<String>,
    pub launcher_exists: bool,
    pub autorun_installed: bool,
}

pub fn load_user_config(base_dir: &Path) -> AppUserConfig {
    let path = base_dir.join("config.json");
    let Ok(raw) = std::fs::read_to_string(path) else {
        return AppUserConfig::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_user_config(base_dir: &Path, cfg: &AppUserConfig) -> Result<(), AppError> {
    std::fs::create_dir_all(base_dir)?;
    let path = base_dir.join("config.json");
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| AppError::Message(format!("Error serializando config: {e}")))?;
    std::fs::write(path, json)?;
    Ok(())
}

fn is_valid_le_dir(dir: &Path) -> bool {
    dir.join("FCLiveEditor.DLL").exists() || dir.join("Launcher.exe").exists()
}

/// Busca automáticamente la carpeta de EA FC 25 Live Editor sin rutas personales fijas:
/// 1) Configuración guardada (`config.json`), 2) Variable `FC25_LE_SCRIPTS_DIR`, 3) Rutas comunes en unidades C..G.
pub fn autodetect_le_dir(base_dir: &Path) -> Option<PathBuf> {
    let cfg = load_user_config(base_dir);
    if let Some(saved) = cfg.le_install_dir {
        let p = PathBuf::from(saved);
        if is_valid_le_dir(&p) {
            return Some(p);
        }
    }

    if let Some(env_scripts) = std::env::var_os("FC25_LE_SCRIPTS_DIR") {
        let p = PathBuf::from(env_scripts);
        if let Some(le_root) = p.parent().and_then(|lua_dir| lua_dir.parent()) {
            if is_valid_le_dir(le_root) {
                return Some(le_root.to_path_buf());
            }
        }
    }

    let sub_roots = ["", "Programas", "Program Files", "Program Files (x86)", "Games"];
    for drive in ["C:", "D:", "E:", "F:", "G:"] {
        for sub in sub_roots {
            let parent = if sub.is_empty() {
                PathBuf::from(format!("{drive}\\"))
            } else {
                PathBuf::from(format!("{drive}\\{sub}"))
            };
            let Ok(entries) = std::fs::read_dir(&parent) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if (name.contains("fc 25") || name.contains("fc25"))
                    && (name.contains("live editor") || name.contains("le "))
                    && is_valid_le_dir(&path)
                {
                    return Some(path);
                }
            }
        }
    }
    None
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn read_career_state(bridge_dir: &Path) -> Option<CareerStatePayload> {
    let path = bridge_dir.join("career_state.json");
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn read_match_result(bridge_dir: &Path) -> Option<serde_json::Value> {
    let path = bridge_dir.join("match_result.json");
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn read_pending_command(bridge_dir: &Path) -> Option<BridgeCommand> {
    let path = bridge_dir.join("command.json");
    let raw = std::fs::read_to_string(path).ok()?;
    if raw.trim().is_empty() || raw.trim() == "{}" {
        return None;
    }
    serde_json::from_str(&raw).ok()
}

static COMMAND_SEQ: AtomicU64 = AtomicU64::new(0);
static COMMAND_WRITE_LOCK: Mutex<()> = Mutex::new(());

pub fn write_command(
    bridge_dir: &Path,
    action: &str,
    payload: serde_json::Value,
) -> Result<BridgeCommand, AppError> {
    // Serializa el read-modify-write de la cola: dos comandos en el mismo
    // segundo no deben pisarse ni compartir id/tmp.
    let _lock = COMMAND_WRITE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    std::fs::create_dir_all(bridge_dir)?;
    let ts = now_unix_secs();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let seq = COMMAND_SEQ.fetch_add(1, Ordering::SeqCst);
    let cmd = BridgeCommand {
        id: format!("cmd-{ts}-{nanos:09}-{seq}"),
        action: action.to_string(),
        payload,
        created_at: ts,
    };
    let final_path = bridge_dir.join("command.json");
    let mut queue: Vec<BridgeCommand> = Vec::new();
    if let Ok(raw) = std::fs::read_to_string(&final_path) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && trimmed != "{}" {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
                if let Some(arr) = val.get("queue").and_then(|q| q.as_array()) {
                    for item in arr {
                        if let Ok(existing) = serde_json::from_value::<BridgeCommand>(item.clone()) {
                            queue.push(existing);
                        }
                    }
                } else if let Ok(existing) = serde_json::from_value::<BridgeCommand>(val) {
                    queue.push(existing);
                }
            }
        }
    }
    queue.push(cmd.clone());

    let out_val = if queue.len() == 1 {
        serde_json::to_value(&cmd)
    } else {
        Ok(serde_json::json!({ "queue": queue }))
    }
    .map_err(|e| AppError::Message(format!("Error serializando comando: {e}")))?;

    let json = serde_json::to_string_pretty(&out_val)
        .map_err(|e| AppError::Message(format!("Error serializando comando: {e}")))?;

    let tmp_path = bridge_dir.join(format!("command.json.{seq}.tmp"));
    std::fs::write(&tmp_path, json)?;
    std::fs::rename(&tmp_path, &final_path)?;
    Ok(cmd)
}

/// Inicia un hilo en segundo plano con `notify` para vigilar `bridge_dir`.
/// Cada vez que EA FC 25 actualiza `career_state.json`, `match_result.json` o `command_ack.json`,
/// emite un evento hacia React para actualizar la interfaz en tiempo real.
pub fn start_watcher(app_handle: AppHandle, bridge_dir: PathBuf) {
    std::thread::spawn(move || {
        if std::fs::create_dir_all(&bridge_dir).is_err() {
            return;
        }

        let (tx, rx) = mpsc::channel();
        let Ok(mut watcher) = RecommendedWatcher::new(tx, Config::default()) else {
            return;
        };

        if watcher
            .watch(&bridge_dir, RecursiveMode::NonRecursive)
            .is_err()
        {
            return;
        }

        // Deduplicar ráfagas de eventos Create/Modify/Rename que Windows emite al guardar de forma atómica
        let mut last_career_sig: Option<(i64, u64)> = None;
        let mut last_match_sig: Option<(i64, u64)> = None;

        for res in rx {
            let Ok(event) = res else { continue };
            match event.kind {
                EventKind::Create(_) | EventKind::Modify(_) => {
                    // Pequeña pausa para asegurar que Lua terminó de cerrar el archivo
                    std::thread::sleep(Duration::from_millis(60));
                    for path in event.paths {
                        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
                            continue;
                        };
                        match fname {
                            "career_state.json" => {
                                let file_len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                                match read_career_state(&bridge_dir) {
                                    Some(state) => {
                                        let sig = (state.updated_at.unwrap_or(0), file_len);
                                        if sig.0 > 0 && last_career_sig == Some(sig) {
                                            continue;
                                        }
                                        last_career_sig = Some(sig);
                                        crate::logger::info("bridge", "career_state.json actualizado");
                                        let _ = app_handle.emit("bridge:career_state", state);
                                    }
                                    None => crate::logger::warn("bridge", "career_state.json no se pudo leer/parsear"),
                                }
                            }
                            "command_ack.json" => {
                                if let Ok(raw) = std::fs::read_to_string(&path) {
                                    if let Ok(ack) = serde_json::from_str::<CommandAckPayload>(&raw) {
                                        let _ = app_handle.emit("bridge:command_ack", ack);
                                    }
                                }
                            }
                            "match_result.json" => {
                                if let Ok(raw) = std::fs::read_to_string(&path) {
                                    let raw_len = raw.len() as u64;
                                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                                        let upd = val.get("updated_at").and_then(|v| v.as_i64()).unwrap_or(0);
                                        let sig = (upd, raw_len);
                                        if upd > 0 && last_match_sig == Some(sig) {
                                            continue;
                                        }
                                        last_match_sig = Some(sig);
                                        crate::logger::info("bridge", "match_result.json recibido");
                                        let _ = app_handle.emit("bridge:match_result", val);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    });
}
