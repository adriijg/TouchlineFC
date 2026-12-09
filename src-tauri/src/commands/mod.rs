use std::path::PathBuf;
use std::sync::Mutex;
use rusqlite::Connection;
use serde::Serialize;
use tauri::State;

use crate::bridge::{self, AppUserConfig, BridgeCommand, BridgeStatus, LiveEditorInfo};
use crate::db::{
    self,
    importer::{self, ImportSummary},
    queries::{self, CareerOverview, CareerRules, LeagueSummary, PlayerFilter, PlayerRow, TeamSummary},
};
use crate::engine::transfers::{
    self, ClubNegotiationReply, ClubOfferInput, ContractNegotiationReply, ContractOfferInput,
};
use crate::error::AppError;

/// Estado global compartido entre los comandos de Tauri.
/// `Mutex<Option<Connection>>` garantiza acceso exclusivo y seguro entre hilos a SQLite.
pub struct AppState {
    pub db: Mutex<Option<Connection>>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            db: Mutex::new(None),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct DefaultPaths {
    pub base_dir: String,
    pub seed_dir: String,
    pub seed_ready: bool,
    pub careers_dir: String,
    pub bridge_dir: String,
}

#[derive(Debug, Serialize)]
pub struct CareerFileInfo {
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
}

pub fn user_touchline_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join("Documents").join("TouchlineFC")
}

pub fn default_bridge_dir() -> PathBuf {
    user_touchline_dir().join("bridge")
}

fn resolve_seed_dir() -> PathBuf {
    let docs_seed = user_touchline_dir().join("data-seed");
    if docs_seed.join("players.csv").exists() {
        return docs_seed;
    }
    let local_seed = PathBuf::from("data-seed");
    if local_seed.join("players.csv").exists() {
        return local_seed;
    }
    docs_seed
}

fn sanitize_filename(name: &str) -> String {
    let slug: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else if c.is_whitespace() {
                '_'
            } else {
                '-'
            }
        })
        .collect();
    if slug.is_empty() {
        "carrera".to_string()
    } else {
        slug.to_lowercase()
    }
}

#[tauri::command]
pub fn get_default_paths() -> DefaultPaths {
    let base = user_touchline_dir();
    let seed_dir = resolve_seed_dir();
    let careers_dir = base.join("careers");
    let bridge_dir = base.join("bridge");

    DefaultPaths {
        base_dir: base.to_string_lossy().to_string(),
        seed_ready: seed_dir.join("players.csv").exists(),
        seed_dir: seed_dir.to_string_lossy().to_string(),
        careers_dir: careers_dir.to_string_lossy().to_string(),
        bridge_dir: bridge_dir.to_string_lossy().to_string(),
    }
}

#[tauri::command]
pub fn list_careers() -> Result<Vec<CareerFileInfo>, AppError> {
    let careers_dir = user_touchline_dir().join("careers");
    if !careers_dir.exists() {
        return Ok(Vec::new());
    }

    let mut out = Vec::new();
    for entry in std::fs::read_dir(careers_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("db") {
            let meta = entry.metadata()?;
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("carrera")
                .to_string();
            out.push(CareerFileInfo {
                name,
                path: path.to_string_lossy().to_string(),
                size_bytes: meta.len(),
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

#[tauri::command]
pub fn delete_career(db_path: String) -> Result<(), AppError> {
    let path = PathBuf::from(&db_path);
    let careers_dir = user_touchline_dir().join("careers");
    if !path.starts_with(&careers_dir) || path.extension().and_then(|e| e.to_str()) != Some("db") {
        return Err(AppError::Message("Ruta de carrera no válida".to_string()));
    }
    if path.exists() {
        std::fs::remove_file(&path)?;
    }
    for suffix in ["-wal", "-shm"] {
        let aux = PathBuf::from(format!("{}{}", db_path, suffix));
        if aux.exists() {
            let _ = std::fs::remove_file(aux);
        }
    }
    Ok(())
}

#[tauri::command]
pub fn create_career(
    state: State<'_, AppState>,
    career_name: String,
    seed_dir: Option<String>,
) -> Result<ImportSummary, AppError> {
    let trimmed = career_name.trim();
    if trimmed.is_empty() {
        return Err(AppError::Message(
            "Introduce un nombre para la carrera.".to_string(),
        ));
    }

    let seed_path = seed_dir
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(resolve_seed_dir);

    let file_name = format!("{}.db", sanitize_filename(trimmed));
    let db_path = user_touchline_dir().join("careers").join(file_name);
    if db_path.exists() {
        return Err(AppError::Message(format!(
            "Ya existe una carrera en '{}'. Elige otro nombre.",
            db_path.display()
        )));
    }

    let mut conn = db::open_connection(&db_path)?;
    db::run_migrations(&conn)?;
    let summary = importer::import_seed_csvs(&mut conn, trimmed, &seed_path, &db_path)?;

    let mut guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    *guard = Some(conn);

    Ok(summary)
}

#[tauri::command]
pub fn open_career(
    state: State<'_, AppState>,
    db_path: String,
) -> Result<CareerOverview, AppError> {
    let path = PathBuf::from(&db_path);
    if !path.exists() {
        return Err(AppError::Message(format!(
            "No existe el archivo de carrera '{}'",
            path.display()
        )));
    }

    let conn = db::open_connection(&path)?;
    db::run_migrations(&conn)?;
    let overview = queries::get_career_overview(&conn)?;

    let mut guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    *guard = Some(conn);

    Ok(overview)
}

#[tauri::command]
pub fn get_career_overview(state: State<'_, AppState>) -> Result<CareerOverview, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    queries::get_career_overview(conn)
}

#[tauri::command]
pub fn list_leagues(
    state: State<'_, AppState>,
    gender: Option<i64>,
) -> Result<Vec<LeagueSummary>, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    queries::list_leagues(conn, gender)
}

#[tauri::command]
pub fn list_teams(
    state: State<'_, AppState>,
    league_id: Option<i64>,
    gender: Option<i64>,
) -> Result<Vec<TeamSummary>, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    queries::list_teams(conn, league_id, gender)
}

#[tauri::command]
pub fn list_players(
    state: State<'_, AppState>,
    filter: PlayerFilter,
) -> Result<Vec<PlayerRow>, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    queries::list_players(conn, filter)
}

#[tauri::command]
pub fn list_nationalities(state: State<'_, AppState>) -> Result<Vec<String>, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    queries::list_nationalities(conn)
}

#[tauri::command]
pub fn get_bridge_status() -> BridgeStatus {
    let bridge_dir = default_bridge_dir();
    BridgeStatus {
        bridge_dir: bridge_dir.to_string_lossy().to_string(),
        watching: true,
        last_state: bridge::read_career_state(&bridge_dir),
        pending_command: bridge::read_pending_command(&bridge_dir),
    }
}

#[tauri::command]
pub fn send_bridge_command(
    action: String,
    payload: Option<serde_json::Value>,
) -> Result<BridgeCommand, AppError> {
    let bridge_dir = default_bridge_dir();
    bridge::write_command(
        &bridge_dir,
        action.trim(),
        payload.unwrap_or_else(|| serde_json::json!({})),
    )
}

fn find_bridge_lua_source_dir() -> Result<PathBuf, AppError> {
    for candidate in [
        PathBuf::from("bridge-lua"),
        PathBuf::from("..\\bridge-lua"),
        PathBuf::from("..\\..\\bridge-lua"),
    ] {
        if candidate.join("touchline_bridge.lua").exists() {
            return Ok(candidate);
        }
    }
    Err(AppError::Message(
        "No se encontró la carpeta bridge-lua con touchline_bridge.lua".to_string(),
    ))
}

fn sync_lua_scripts_to_dir(le_dir: &PathBuf) -> Result<(PathBuf, PathBuf), AppError> {
    let lua_root = if le_dir.ends_with("scripts") {
        le_dir
            .parent()
            .map(PathBuf::from)
            .ok_or_else(|| AppError::Message("Ruta de Live Editor no válida".to_string()))?
    } else if le_dir.ends_with("lua") {
        le_dir.clone()
    } else {
        le_dir.join("lua")
    };

    let scripts_dir = lua_root.join("scripts");
    let autorun_dir = lua_root.join("autorun");
    if !lua_root.exists() {
        return Err(AppError::Message(format!(
            "No existe la carpeta '{}'. Revisa la ruta de Live Editor.",
            lua_root.display()
        )));
    }

    std::fs::create_dir_all(&scripts_dir)?;
    std::fs::create_dir_all(&autorun_dir)?;

    let src_dir = find_bridge_lua_source_dir()?;
    let bridge_dest = scripts_dir.join("touchline_bridge.lua");
    let autorun_dest = autorun_dir.join("touchline_autorun.lua");

    std::fs::copy(src_dir.join("touchline_bridge.lua"), &bridge_dest)?;
    std::fs::copy(src_dir.join("touchline_autorun.lua"), &autorun_dest)?;

    // Live Editor carga autoruns también desde LE.data (C:\FC 25 Live Editor\lua\autorun)
    let le_data_dir = PathBuf::from(r"C:\FC 25 Live Editor");
    if le_data_dir.exists() {
        let le_data_autorun = le_data_dir.join("lua").join("autorun");
        let _ = std::fs::create_dir_all(&le_data_autorun);
        let _ = std::fs::copy(
            src_dir.join("touchline_autorun.lua"),
            le_data_autorun.join("touchline_autorun.lua"),
        );
    }

    let bridge_dir = default_bridge_dir();
    std::fs::create_dir_all(&bridge_dir)?;
    std::fs::write(
        bridge_dir.join("bridge_script_path.txt"),
        bridge_dest.to_string_lossy().as_bytes(),
    )?;

    Ok((scripts_dir, autorun_dir))
}

#[tauri::command]
pub fn detect_live_editor() -> LiveEditorInfo {
    let base_dir = user_touchline_dir();
    let Some(le_dir) = bridge::autodetect_le_dir(&base_dir) else {
        return LiveEditorInfo {
            found: false,
            le_install_dir: None,
            launcher_exists: false,
            autorun_installed: false,
        };
    };

    // Sincronizar automáticamente los scripts y guardar la ruta en config.json
    let _ = sync_lua_scripts_to_dir(&le_dir);
    let _ = bridge::save_user_config(
        &base_dir,
        &AppUserConfig {
            le_install_dir: Some(le_dir.to_string_lossy().to_string()),
        },
    );

    LiveEditorInfo {
        found: true,
        le_install_dir: Some(le_dir.to_string_lossy().to_string()),
        launcher_exists: le_dir.join("Launcher.exe").exists(),
        autorun_installed: le_dir
            .join("lua")
            .join("autorun")
            .join("touchline_autorun.lua")
            .exists(),
    }
}

#[tauri::command]
pub fn install_lua_bridge(le_install_dir: String) -> Result<String, AppError> {
    let raw = le_install_dir.trim();
    if raw.is_empty() {
        return Err(AppError::Message(
            "Indica la carpeta donde está instalado EA FC 25 Live Editor.".to_string(),
        ));
    }

    let le_dir = PathBuf::from(raw);
    let (scripts_dir, autorun_dir) = sync_lua_scripts_to_dir(&le_dir)?;

    let base_dir = user_touchline_dir();
    let root_to_save = if le_dir.ends_with("scripts") {
        le_dir
            .parent()
            .and_then(|p| p.parent())
            .map(PathBuf::from)
            .unwrap_or(le_dir)
    } else if le_dir.ends_with("lua") {
        le_dir.parent().map(PathBuf::from).unwrap_or(le_dir)
    } else {
        le_dir
    };
    let _ = bridge::save_user_config(
        &base_dir,
        &AppUserConfig {
            le_install_dir: Some(root_to_save.to_string_lossy().to_string()),
        },
    );

    Ok(format!(
        "Scripts instalados en '{}' y '{}'.",
        scripts_dir.display(),
        autorun_dir.display()
    ))
}

#[derive(Debug, Serialize)]
pub struct AssetsStatus {
    pub assets_dir: String,
    pub renders_dir: String,
    pub crests_count: usize,
    pub flags_count: usize,
    pub renders_count: usize,
}

fn count_pngs(dir: &PathBuf) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| {
            e.path()
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.eq_ignore_ascii_case("png"))
                .unwrap_or(false)
        })
        .count()
}

fn copy_pngs_into(src: &PathBuf, dst: &PathBuf) -> Result<usize, AppError> {
    if !src.exists() {
        return Ok(0);
    }
    std::fs::create_dir_all(dst)?;
    let mut copied = 0usize;
    for entry in std::fs::read_dir(src)?.flatten() {
        let p = entry.path();
        if p.is_file()
            && p.extension()
                .and_then(|s| s.to_str())
                .map(|s| s.eq_ignore_ascii_case("png"))
                .unwrap_or(false)
        {
            if let Some(fname) = p.file_name() {
                std::fs::copy(&p, dst.join(fname))?;
                copied += 1;
            }
        }
    }
    Ok(copied)
}

#[tauri::command]
pub fn get_assets_status() -> AssetsStatus {
    let base = user_touchline_dir();
    let assets_dir = base.join("assets");
    let renders_dir = base.join("renders");
    AssetsStatus {
        crests_count: count_pngs(&assets_dir.join("crest")),
        flags_count: count_pngs(&assets_dir.join("flags")),
        renders_count: count_pngs(&renders_dir),
        assets_dir: assets_dir.to_string_lossy().to_string(),
        renders_dir: renders_dir.to_string_lossy().to_string(),
    }
}

#[tauri::command]
pub fn import_assets_pack(source_dir: String) -> Result<AssetsStatus, AppError> {
    let src_root = PathBuf::from(source_dir.trim());
    if !src_root.exists() {
        return Err(AppError::Message(format!(
            "No existe la carpeta '{}'",
            src_root.display()
        )));
    }

    let base = user_touchline_dir();
    let assets_dir = base.join("assets");

    let crest_src = if src_root.join("crest").join("dark").exists() {
        src_root.join("crest").join("dark")
    } else if src_root.join("crest").exists() {
        src_root.join("crest")
    } else {
        src_root.clone()
    };

    let flags_src = if src_root.join("flags").join("dark").exists() {
        src_root.join("flags").join("dark")
    } else {
        src_root.join("flags")
    };

    copy_pngs_into(&crest_src, &assets_dir.join("crest"))?;
    copy_pngs_into(&flags_src, &assets_dir.join("flags"))?;

    Ok(get_assets_status())
}

#[tauri::command]
pub fn sync_game_renders(game_dir: Option<String>) -> Result<usize, AppError> {
    let base = user_touchline_dir();
    let renders_dest = base.join("renders");

    let mut candidates = Vec::new();
    if let Some(g) = game_dir.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        candidates.push(PathBuf::from(g).join("TouchlineFC").join("renders"));
    }
    for drive in ["C:", "D:", "E:", "F:"] {
        for sub in [
            "Games\\EA Games\\EA SPORTS FC 25",
            "Program Files\\EA Games\\EA SPORTS FC 25",
            "EA SPORTS FC 25",
        ] {
            candidates.push(
                PathBuf::from(format!("{drive}\\{sub}"))
                    .join("TouchlineFC")
                    .join("renders"),
            );
        }
    }

    let mut total = 0usize;
    for c in candidates {
        if c.exists() {
            total += copy_pngs_into(&c, &renders_dest)?;
        }
    }
    Ok(total)
}

#[tauri::command]
pub fn get_career_rules(state: State<'_, AppState>) -> Result<CareerRules, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    queries::get_career_rules(conn)
}

#[tauri::command]
pub fn update_career_rules(
    state: State<'_, AppState>,
    rules: CareerRules,
) -> Result<(), AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    queries::update_career_rules(conn, &rules)
}

#[tauri::command]
pub fn negotiate_club_offer(input: ClubOfferInput) -> ClubNegotiationReply {
    transfers::evaluate_club_offer(input)
}

#[tauri::command]
pub fn negotiate_player_contract(input: ContractOfferInput) -> ContractNegotiationReply {
    transfers::evaluate_player_contract(input)
}

fn ymd_to_days(year: i64, month: i64, day: i64) -> i64 {
    year * 365 + month * 30 + day
}

#[tauri::command]
pub fn check_negotiation_cooldown(
    state: State<'_, AppState>,
    player_id: i64,
    year: i64,
    month: i64,
    day: i64,
) -> Result<i64, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let today = ymd_to_days(year, month, day);
    let blocked_until: Option<i64> = conn
        .query_row(
            "SELECT blocked_until_day FROM negotiation_cooldowns WHERE player_id = ?1",
            rusqlite::params![player_id],
            |r| r.get(0),
        )
        .ok();
    match blocked_until {
        Some(until) if until > today => Ok(until - today),
        _ => Ok(0),
    }
}

#[tauri::command]
pub fn set_negotiation_cooldown(
    state: State<'_, AppState>,
    player_id: i64,
    year: i64,
    month: i64,
    day: i64,
    days_blocked: i64,
) -> Result<(), AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let until = ymd_to_days(year, month, day) + days_blocked.max(1);
    conn.execute(
        "INSERT OR REPLACE INTO negotiation_cooldowns (player_id, blocked_until_day) VALUES (?1, ?2)",
        rusqlite::params![player_id, until],
    )?;
    Ok(())
}

#[tauri::command]
pub fn record_transfer_in_db(
    state: State<'_, AppState>,
    player_id: i64,
    to_ea_team_id: i64,
    fee: i64,
    wage: i64,
    contract_until: i64,
) -> Result<(), AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;

    let to_team_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM teams WHERE ea_team_id = ?1 LIMIT 1",
            rusqlite::params![to_ea_team_id],
            |r| r.get(0),
        )
        .ok();

    let from_team_id: Option<i64> = conn
        .query_row(
            "SELECT team_id FROM players WHERE id = ?1 LIMIT 1",
            rusqlite::params![player_id],
            |r| r.get(0),
        )
        .ok()
        .flatten();

    let season_id: i64 = conn
        .query_row(
            "SELECT id FROM seasons WHERE is_current = 1 LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or(1);

    if let Some(tid) = to_team_id {
        conn.execute(
            "UPDATE players SET team_id = ?1, wage = ?2, contract_until = ?3 WHERE id = ?4",
            rusqlite::params![tid, wage, contract_until, player_id],
        )?;
        conn.execute(
            "INSERT INTO transfer_history (season_id, player_id, from_team_id, to_team_id, fee, transfer_type)
             VALUES (?1, ?2, ?3, ?4, ?5, 'transfer')",
            rusqlite::params![season_id, player_id, from_team_id, tid, fee],
        )?;
    }
    Ok(())
}

#[tauri::command]
pub fn get_player_by_ea_id(
    state: State<'_, AppState>,
    ea_player_id: i64,
    ref_year: Option<i64>,
) -> Result<Option<queries::PlayerRow>, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    queries::get_player_by_ea_id(conn, ea_player_id, ref_year.unwrap_or(2025))
}

#[tauri::command]
pub fn record_renewal_in_db(
    state: State<'_, AppState>,
    ea_player_id: i64,
    wage: i64,
    contract_until: i64,
) -> Result<(), AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    conn.execute(
        "UPDATE players SET wage = ?1, contract_until = ?2 WHERE ea_player_id = ?3",
        rusqlite::params![wage, contract_until, ea_player_id],
    )?;
    Ok(())
}

#[tauri::command]
pub fn save_standings_snapshot(
    state: State<'_, AppState>,
    season_label: String,
    standings: Vec<bridge::LiveLeagueStanding>,
) -> Result<usize, AppError> {
    let mut guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_mut().ok_or(AppError::NoCareerOpen)?;
    let tx = conn.transaction()?;
    let mut total = 0usize;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO league_standings_history (
                season_label, ea_league_id, league_name, is_women,
                ea_team_id, team_name, pos, played, won, drawn, lost, gf, ga, gd, pts
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
             ON CONFLICT(season_label, ea_league_id, ea_team_id) DO UPDATE SET
                league_name = excluded.league_name,
                team_name = excluded.team_name,
                pos = excluded.pos,
                played = excluded.played,
                won = excluded.won,
                drawn = excluded.drawn,
                lost = excluded.lost,
                gf = excluded.gf,
                ga = excluded.ga,
                gd = excluded.gd,
                pts = excluded.pts,
                saved_at = datetime('now')",
        )?;
        for lg in &standings {
            for tm in &lg.teams {
                stmt.execute(rusqlite::params![
                    season_label,
                    lg.league_id,
                    lg.league_name,
                    if lg.is_women { 1 } else { 0 },
                    tm.team_id,
                    tm.name,
                    tm.pos,
                    tm.played,
                    tm.won,
                    tm.drawn,
                    tm.lost,
                    tm.gf,
                    tm.ga,
                    tm.gd,
                    tm.pts,
                ])?;
                total += 1;
            }
        }
    }
    tx.commit()?;
    Ok(total)
}

#[tauri::command]
pub fn list_standings_seasons(state: State<'_, AppState>) -> Result<Vec<String>, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let mut stmt = conn.prepare(
        "SELECT DISTINCT season_label FROM league_standings_history ORDER BY season_label DESC",
    )?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

#[tauri::command]
pub fn get_standings_history(
    state: State<'_, AppState>,
    season_label: String,
) -> Result<Vec<bridge::LiveLeagueStanding>, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let mut stmt = conn.prepare(
        "SELECT ea_league_id, league_name, is_women,
                ea_team_id, team_name, pos, played, won, drawn, lost, gf, ga, gd, pts
         FROM league_standings_history
         WHERE season_label = ?1
         ORDER BY league_name ASC, pos ASC, pts DESC, gd DESC",
    )?;
    let mut by_lid: std::collections::BTreeMap<i64, bridge::LiveLeagueStanding> =
        std::collections::BTreeMap::new();
    let mut rows = stmt.query([season_label])?;
    while let Some(r) = rows.next()? {
        let lid: i64 = r.get(0)?;
        let lname: String = r.get(1)?;
        let is_women = r.get::<_, i64>(2)? != 0;
        let team = bridge::LiveStandingTeam {
            team_id: r.get(3)?,
            name: r.get(4)?,
            pos: r.get(5)?,
            played: r.get(6)?,
            won: r.get(7)?,
            drawn: r.get(8)?,
            lost: r.get(9)?,
            gf: r.get(10)?,
            ga: r.get(11)?,
            gd: r.get(12)?,
            pts: r.get(13)?,
        };
        by_lid
            .entry(lid)
            .or_insert_with(|| bridge::LiveLeagueStanding {
                league_id: lid,
                league_name: lname,
                is_women,
                teams: Vec::new(),
                leaders: bridge::LiveLeagueLeaders::default(),
            })
            .teams
            .push(team);
    }
    let mut out: Vec<bridge::LiveLeagueStanding> = by_lid.into_values().collect();
    out.sort_by(|a, b| a.league_name.cmp(&b.league_name));
    Ok(out)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct LeagueChampionRow {
    pub season_label: String,
    pub ea_team_id: i64,
    pub team_name: String,
}

#[tauri::command]
pub fn list_league_champions(
    state: State<'_, AppState>,
    ea_league_id: i64,
) -> Result<Vec<LeagueChampionRow>, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let mut stmt = conn.prepare(
        "SELECT season_label, ea_team_id, team_name
         FROM league_champions
         WHERE ea_league_id = ?1
         ORDER BY season_label DESC",
    )?;
    let rows = stmt.query_map([ea_league_id], |r| {
        Ok(LeagueChampionRow {
            season_label: r.get(0)?,
            ea_team_id: r.get(1)?,
            team_name: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

#[tauri::command]
pub fn add_league_champion(
    state: State<'_, AppState>,
    ea_league_id: i64,
    season_label: String,
    ea_team_id: i64,
    team_name: String,
) -> Result<(), AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    conn.execute(
        "INSERT INTO league_champions (ea_league_id, season_label, ea_team_id, team_name)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(ea_league_id, season_label) DO UPDATE SET
            ea_team_id = excluded.ea_team_id,
            team_name = excluded.team_name",
        rusqlite::params![ea_league_id, season_label.trim(), ea_team_id, team_name.trim()],
    )?;
    Ok(())
}

#[tauri::command]
pub fn delete_league_champion(
    state: State<'_, AppState>,
    ea_league_id: i64,
    season_label: String,
) -> Result<(), AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    conn.execute(
        "DELETE FROM league_champions WHERE ea_league_id = ?1 AND season_label = ?2",
        rusqlite::params![ea_league_id, season_label],
    )?;
    Ok(())
}

#[tauri::command]
pub fn list_inbox_messages(
    state: State<'_, AppState>,
    include_archived: Option<bool>,
) -> Result<Vec<crate::engine::inbox::InboxMessage>, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let sql = if include_archived.unwrap_or(false) {
        "SELECT id, created_at, in_game_date, category, sender_name, sender_team_id,
                ea_player_id, player_name, subject, body, payload_json, status, requires_action
         FROM inbox_messages
         ORDER BY id DESC LIMIT 100"
    } else {
        "SELECT id, created_at, in_game_date, category, sender_name, sender_team_id,
                ea_player_id, player_name, subject, body, payload_json, status, requires_action
         FROM inbox_messages
         WHERE status != 'archived'
         ORDER BY id DESC LIMIT 100"
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([], |r| {
        Ok(crate::engine::inbox::InboxMessage {
            id: r.get(0)?,
            created_at: r.get(1)?,
            in_game_date: r.get(2)?,
            category: r.get(3)?,
            sender_name: r.get(4)?,
            sender_team_id: r.get(5)?,
            ea_player_id: r.get(6)?,
            player_name: r.get(7)?,
            subject: r.get(8)?,
            body: r.get(9)?,
            payload_json: r.get(10)?,
            status: r.get(11)?,
            requires_action: r.get::<_, i64>(12)? != 0,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

fn load_candidate_clubs(
    conn: &rusqlite::Connection,
    user_team_id: Option<i64>,
) -> Vec<crate::engine::inbox::CandidateClub> {
    use std::collections::HashMap;
    let mut clubs_map: HashMap<i64, crate::engine::inbox::CandidateClub> = HashMap::new();
    let mut team_id_to_ea: HashMap<i64, i64> = HashMap::new();

    if let Ok(mut stmt) = conn.prepare(
        "SELECT t.id, t.ea_team_id, t.name, t.ovr, t.budget, COALESCE(l.name, '')
         FROM teams t
         LEFT JOIN leagues l ON l.id = t.league_id
         WHERE t.ea_team_id IS NOT NULL
           AND t.ovr >= 62
           AND (t.ea_team_id < 1300 OR t.ea_team_id > 1499)
           AND LOWER(COALESCE(l.country, '')) NOT LIKE '%international%'
           AND LOWER(COALESCE(l.name, '')) NOT LIKE '%international%'
         ORDER BY t.ovr DESC
         LIMIT 250",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
            ))
        }) {
            for row in rows.flatten() {
                let (db_tid, ea_tid, name, ovr, budget, league_name) = row;
                if Some(ea_tid) == user_team_id {
                    continue;
                }
                team_id_to_ea.insert(db_tid, ea_tid);
                clubs_map.insert(
                    ea_tid,
                    crate::engine::inbox::CandidateClub {
                        ea_team_id: ea_tid,
                        name,
                        team_ovr: ovr,
                        budget,
                        league_name,
                        pos_profile: HashMap::new(),
                    },
                );
            }
        }
    }

    if let Ok(mut stmt) = conn.prepare(
        "SELECT team_id, position_id, COUNT(*), MAX(ovr)
         FROM players
         WHERE team_id IS NOT NULL
         GROUP BY team_id, position_id",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        }) {
            for row in rows.flatten() {
                let (db_tid, pos_id, cnt, max_ovr) = row;
                if let Some(ea_tid) = team_id_to_ea.get(&db_tid) {
                    if let Some(c) = clubs_map.get_mut(ea_tid) {
                        c.pos_profile.insert(pos_id, (cnt, max_ovr));
                    }
                }
            }
        }
    }

    clubs_map.into_values().collect()
}

fn evaluate_promises_inner(
    conn: &rusqlite::Connection,
    squad: &[bridge::LiveSquadPlayer],
    in_game_date: &str,
) -> Result<(), AppError> {
    let mut stmt = conn.prepare(
        "SELECT id, ea_player_id, player_name, promise_type, baseline_minutes,
                baseline_matches, target_delta_minutes, created_date, deadline_date
         FROM player_promises
         WHERE status = 'active'",
    )?;
    let active: Vec<(i64, i64, String, String, i64, i64, i64, String, String)> = stmt
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    for (pid_row, ea_pid, pname, _ptype, base_min, _base_apps, target_delta, created_date, _deadline) in active {
        let Some(p) = squad.iter().find(|x| x.playerid == ea_pid) else {
            continue;
        };
        let cur_min = p
            .minutes_played
            .unwrap_or_else(|| p.apps.unwrap_or(0) * 65);
        let gained = (cur_min - base_min).max(0);
        let days_elapsed = crate::engine::inbox::days_between_dd_mm_yyyy(&created_date, in_game_date)
            .unwrap_or(0);

        if gained >= target_delta {
            conn.execute(
                "UPDATE player_promises SET status = 'kept', resolved_date = ?1 WHERE id = ?2",
                rusqlite::params![in_game_date, pid_row],
            )?;
            let subject = format!("{pname} agradece los minutos prometidos");
            let body = format!(
                "Míster, has cumplido tu palabra dándome protagonismo (+{gained}' desde nuestra charla). Estoy muy motivado y comprometido con el equipo."
            );
            conn.execute(
                "INSERT INTO inbox_messages (
                    in_game_date, category, sender_name, sender_team_id,
                    ea_player_id, player_name, subject, body, payload_json, status, requires_action
                 ) VALUES (?1, 'promise_kept', ?2, NULL, ?3, ?2, ?4, ?5, ?6, 'unread', 0)",
                rusqlite::params![
                    in_game_date,
                    pname,
                    ea_pid,
                    subject,
                    body,
                    serde_json::json!({ "promise_id": pid_row, "gained_minutes": gained }).to_string(),
                ],
            )?;
        } else if days_elapsed >= 30 {
            conn.execute(
                "UPDATE player_promises SET status = 'broken', resolved_date = ?1 WHERE id = ?2",
                rusqlite::params![in_game_date, pid_row],
            )?;
            let subject = format!("Promesa incumplida: {pname} pide salir del club");
            let body = format!(
                "Míster, hace {days_elapsed} días me prometiste más minutos y apenas he jugado (+{gained}' de los {target_delta}' acordados). Has perdido mi confianza y quiero salir del club cuanto antes."
            );
            conn.execute(
                "INSERT INTO inbox_messages (
                    in_game_date, category, sender_name, sender_team_id,
                    ea_player_id, player_name, subject, body, payload_json, status, requires_action
                 ) VALUES (?1, 'broken_promise', ?2, NULL, ?3, ?2, ?4, ?5, ?6, 'unread', 1)",
                rusqlite::params![
                    in_game_date,
                    pname,
                    ea_pid,
                    subject,
                    body,
                    serde_json::json!({
                        "promise_id": pid_row,
                        "gained_minutes": gained,
                        "target_minutes": target_delta,
                        "days_elapsed": days_elapsed
                    })
                    .to_string(),
                ],
            )?;
        }
    }
    Ok(())
}

#[tauri::command]
pub fn simulate_inbox_messages(
    state: State<'_, AppState>,
    squad: Vec<bridge::LiveSquadPlayer>,
    user_team_id: Option<i64>,
    user_team_name: String,
    in_game_date: String,
    current_year: i64,
) -> Result<Vec<crate::engine::inbox::InboxMessage>, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;

    // Evaluar promesas activas frente a minutos actuales en vivo
    evaluate_promises_inner(conn, &squad, &in_game_date)?;

    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1);

    let candidate_clubs = load_candidate_clubs(conn, user_team_id);

    let generated = crate::engine::inbox::generate_inbox_batch(
        &squad,
        &candidate_clubs,
        user_team_id,
        &user_team_name,
        &in_game_date,
        current_year,
        seed,
    );

    for m in &generated {
        // Evitar duplicar una oferta/aviso activo del mismo remitente y jugador
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM inbox_messages
                 WHERE status IN ('unread', 'read')
                   AND (subject = ?1 OR (category = ?2 AND ea_player_id IS ?3 AND sender_team_id IS ?4))",
                rusqlite::params![m.subject, m.category, m.ea_player_id, m.sender_team_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if exists == 0 {
            conn.execute(
                "INSERT INTO inbox_messages (
                    in_game_date, category, sender_name, sender_team_id,
                    ea_player_id, player_name, subject, body, payload_json, status, requires_action
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'unread', ?10)",
                rusqlite::params![
                    m.in_game_date,
                    m.category,
                    m.sender_name,
                    m.sender_team_id,
                    m.ea_player_id,
                    m.player_name,
                    m.subject,
                    m.body,
                    m.payload_json,
                    if m.requires_action { 1 } else { 0 },
                ],
            )?;
        }
    }

    drop(guard);
    list_inbox_messages(state, Some(false))
}

#[tauri::command]
pub fn set_inbox_message_status(
    state: State<'_, AppState>,
    id: i64,
    status: String,
) -> Result<(), AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    conn.execute(
        "UPDATE inbox_messages SET status = ?1 WHERE id = ?2",
        rusqlite::params![status, id],
    )?;
    Ok(())
}

#[tauri::command]
pub fn delete_inbox_message(state: State<'_, AppState>, id: i64) -> Result<(), AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    conn.execute("DELETE FROM inbox_messages WHERE id = ?1", [id])?;
    Ok(())
}

#[tauri::command]
pub fn negotiate_incoming_transfer(
    input: crate::engine::inbox::IncomingTransferOfferInput,
) -> crate::engine::inbox::IncomingTransferReply {
    crate::engine::inbox::negotiate_incoming_transfer(input)
}

#[tauri::command]
pub fn negotiate_incoming_loan(
    input: crate::engine::inbox::IncomingLoanOfferInput,
) -> crate::engine::inbox::IncomingLoanReply {
    crate::engine::inbox::negotiate_incoming_loan(input)
}

#[tauri::command]
pub fn list_player_promises(
    state: State<'_, AppState>,
) -> Result<Vec<crate::engine::inbox::PlayerPromise>, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let mut stmt = conn.prepare(
        "SELECT id, ea_player_id, player_name, promise_type, baseline_minutes,
                baseline_matches, target_delta_minutes, created_date, deadline_date, status, resolved_date
         FROM player_promises
         ORDER BY CASE status WHEN 'active' THEN 0 WHEN 'broken' THEN 1 ELSE 2 END, id DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(crate::engine::inbox::PlayerPromise {
            id: r.get(0)?,
            ea_player_id: r.get(1)?,
            player_name: r.get(2)?,
            promise_type: r.get(3)?,
            baseline_minutes: r.get(4)?,
            baseline_matches: r.get(5)?,
            target_delta_minutes: r.get(6)?,
            created_date: r.get(7)?,
            deadline_date: r.get(8)?,
            status: r.get(9)?,
            resolved_date: r.get(10)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

#[tauri::command]
pub fn create_player_promise(
    state: State<'_, AppState>,
    ea_player_id: i64,
    player_name: String,
    promise_type: String,
    baseline_minutes: i64,
    baseline_matches: i64,
    target_delta_minutes: Option<i64>,
    in_game_date: String,
) -> Result<Vec<crate::engine::inbox::PlayerPromise>, AppError> {
    {
        let guard = state
            .db
            .lock()
            .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
        let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;

        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM player_promises WHERE ea_player_id = ?1 AND promise_type = ?2 AND status = 'active'",
                rusqlite::params![ea_player_id, promise_type],
                |r| r.get(0),
            )
            .unwrap_or(0);

        if exists == 0 {
            let target = target_delta_minutes.unwrap_or(180).max(45);
            let deadline = crate::engine::inbox::add_days_dd_mm_yyyy(&in_game_date, 30);
            conn.execute(
                "INSERT INTO player_promises (
                    ea_player_id, player_name, promise_type, baseline_minutes,
                    baseline_matches, target_delta_minutes, created_date, deadline_date, status, resolved_date
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'active', '')",
                rusqlite::params![
                    ea_player_id,
                    player_name,
                    promise_type,
                    baseline_minutes,
                    baseline_matches,
                    target,
                    in_game_date,
                    deadline,
                ],
            )?;
        }
    }
    list_player_promises(state)
}

#[tauri::command]
pub fn evaluate_player_promises(
    state: State<'_, AppState>,
    squad: Vec<bridge::LiveSquadPlayer>,
    in_game_date: String,
) -> Result<Vec<crate::engine::inbox::PlayerPromise>, AppError> {
    {
        let guard = state
            .db
            .lock()
            .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
        let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
        evaluate_promises_inner(conn, &squad, &in_game_date)?;
    }
    list_player_promises(state)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct InjurySyncResponse {
    pub injuries: Vec<crate::engine::injuries::PlayerInjury>,
    pub newly_injured_ids: Vec<i64>,
    pub newly_recovered_ids: Vec<i64>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RushRecoveryResponse {
    pub outcome: String, // "rushed" | "relapse"
    pub message: String,
    pub injuries: Vec<crate::engine::injuries::PlayerInjury>,
}

fn query_injuries_inner(
    conn: &rusqlite::Connection,
) -> Result<Vec<crate::engine::injuries::PlayerInjury>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT id, ea_player_id, player_name, injury_name, severity, cause,
                start_date, expected_return_date, duration_days, status, resolved_date
         FROM player_injuries
         ORDER BY CASE status WHEN 'active' THEN 0 ELSE 1 END, id DESC
         LIMIT 50",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(crate::engine::injuries::PlayerInjury {
            id: r.get(0)?,
            ea_player_id: r.get(1)?,
            player_name: r.get(2)?,
            injury_name: r.get(3)?,
            severity: r.get(4)?,
            cause: r.get(5)?,
            start_date: r.get(6)?,
            expected_return_date: r.get(7)?,
            duration_days: r.get(8)?,
            status: r.get(9)?,
            resolved_date: r.get(10)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

#[tauri::command]
pub fn list_player_injuries(
    state: State<'_, AppState>,
) -> Result<Vec<crate::engine::injuries::PlayerInjury>, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    query_injuries_inner(conn)
}

#[tauri::command]
pub fn evaluate_or_simulate_injuries(
    state: State<'_, AppState>,
    squad: Vec<bridge::LiveSquadPlayer>,
    in_game_date: String,
    roll_new: bool,
    guarantee_one: bool,
) -> Result<InjurySyncResponse, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;

    let mut newly_recovered_ids = Vec::new();
    let mut newly_injured_ids = Vec::new();

    // 1) Comprobar altas médicas de lesiones activas cuya fecha de retorno ha llegado
    let current_injuries = query_injuries_inner(conn)?;
    let mut active_pids = Vec::new();
    for inj in &current_injuries {
        if inj.status != "active" {
            continue;
        }
        let days_left = crate::engine::inbox::days_between_dd_mm_yyyy(
            &in_game_date,
            &inj.expected_return_date,
        )
        .unwrap_or(1);

        if days_left <= 0 {
            conn.execute(
                "UPDATE player_injuries SET status = 'recovered', resolved_date = ?1 WHERE id = ?2",
                rusqlite::params![in_game_date, inj.id],
            )?;
            newly_recovered_ids.push(inj.ea_player_id);

            let subject = format!("Alta médica: {} vuelve a estar disponible", inj.player_name);
            let body = format!(
                "{} ha completado su recuperación de '{}' ({} días de baja) y vuelve a estar disponible para competir.",
                inj.player_name, inj.injury_name, inj.duration_days
            );
            conn.execute(
                "INSERT INTO inbox_messages (
                    in_game_date, category, sender_name, sender_team_id,
                    ea_player_id, player_name, subject, body, payload_json, status, requires_action
                 ) VALUES (?1, 'recovery_report', 'Servicios Médicos', NULL, ?2, ?3, ?4, ?5, '{}', 'unread', 0)",
                rusqlite::params![in_game_date, inj.ea_player_id, inj.player_name, subject, body],
            )?;
        } else {
            active_pids.push(inj.ea_player_id);
        }
    }

    // 2) Simular nuevas lesiones si toca por día/partido o petición manual
    if roll_new && !squad.is_empty() {
        let fatigue_mult: f64 = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'career_rules'",
                [],
                |r| r.get::<_, String>(0),
            )
            .ok()
            .and_then(|raw| serde_json::from_str::<CareerRules>(&raw).ok())
            .map(|rules| rules.fatigue_multiplier)
            .unwrap_or(1.0);

        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(17);

        let generated = crate::engine::injuries::simulate_realistic_injuries(
            &squad,
            &active_pids,
            &in_game_date,
            fatigue_mult,
            seed,
            guarantee_one,
        );

        for g in generated {
            conn.execute(
                "INSERT INTO player_injuries (
                    ea_player_id, player_name, injury_name, severity, cause,
                    start_date, expected_return_date, duration_days, status, resolved_date
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'active', '')",
                rusqlite::params![
                    g.ea_player_id,
                    g.player_name,
                    g.injury_name,
                    g.severity,
                    g.cause,
                    g.start_date,
                    g.expected_return_date,
                    g.duration_days,
                ],
            )?;
            newly_injured_ids.push(g.ea_player_id);

            let sev_label = match g.severity.as_str() {
                "mild" => "Leve",
                "moderate" => "Moderada",
                _ => "Grave",
            };
            let subject = format!(
                "Parte médico ({sev_label}): {} ({} días)",
                g.player_name, g.duration_days
            );
            let body = format!(
                "{} sufre '{}'. Causa probable: {}. Tiempo estimado de baja: {} días (regreso previsto el {}).",
                g.player_name, g.injury_name, g.cause, g.duration_days, g.expected_return_date
            );
            conn.execute(
                "INSERT INTO inbox_messages (
                    in_game_date, category, sender_name, sender_team_id,
                    ea_player_id, player_name, subject, body, payload_json, status, requires_action
                 ) VALUES (?1, 'injury_report', 'Servicios Médicos', NULL, ?2, ?3, ?4, ?5, ?6, 'unread', 0)",
                rusqlite::params![
                    in_game_date,
                    g.ea_player_id,
                    g.player_name,
                    subject,
                    body,
                    serde_json::json!({
                        "duration_days": g.duration_days,
                        "severity": g.severity,
                        "expected_return_date": g.expected_return_date
                    })
                    .to_string(),
                ],
            )?;
        }
    }

    let injuries = query_injuries_inner(conn)?;
    Ok(InjurySyncResponse {
        injuries,
        newly_injured_ids,
        newly_recovered_ids,
    })
}

#[tauri::command]
pub fn heal_player_injury(
    state: State<'_, AppState>,
    injury_id: i64,
    in_game_date: String,
) -> Result<Vec<crate::engine::injuries::PlayerInjury>, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    conn.execute(
        "UPDATE player_injuries SET status = 'recovered', resolved_date = ?1 WHERE id = ?2",
        rusqlite::params![in_game_date, injury_id],
    )?;
    query_injuries_inner(conn)
}

#[tauri::command]
pub fn rush_player_recovery(
    state: State<'_, AppState>,
    injury_id: i64,
    in_game_date: String,
) -> Result<RushRecoveryResponse, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;

    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(5);

    let (ea_pid, pname, inj_name, cur_days): (i64, String, String, i64) = conn.query_row(
        "SELECT ea_player_id, player_name, injury_name, duration_days FROM player_injuries WHERE id = ?1",
        [injury_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;

    // 35% de riesgo de recaída si se fuerza con infiltración
    let is_relapse = (seed % 100) < 35;
    if is_relapse {
        let extra = 10 + (seed % 9) as i64;
        let new_days = cur_days + extra;
        let new_return = crate::engine::inbox::add_days_dd_mm_yyyy(&in_game_date, new_days);
        conn.execute(
            "UPDATE player_injuries
             SET severity = 'moderate',
                 injury_name = ?1,
                 duration_days = ?2,
                 expected_return_date = ?3
             WHERE id = ?4",
            rusqlite::params![format!("Recaída: {inj_name}"), new_days, new_return, injury_id],
        )?;
        let injuries = query_injuries_inner(conn)?;
        return Ok(RushRecoveryResponse {
            outcome: "relapse".to_string(),
            message: format!(
                "{pname} ha sufrido una recaída al forzar su regreso (+{extra} días de baja, hasta el {new_return})."
            ),
            injuries,
        });
    }

    let _ = ea_pid;
    conn.execute(
        "UPDATE player_injuries SET status = 'rushed', resolved_date = ?1 WHERE id = ?2",
        rusqlite::params![in_game_date, injury_id],
    )?;
    let injuries = query_injuries_inner(conn)?;
    Ok(RushRecoveryResponse {
        outcome: "rushed".to_string(),
        message: format!(
            "{pname} recibe infiltración médica y vuelve a estar disponible de inmediato (fitness restaurado)."
        ),
        injuries,
    })
}

#[tauri::command]
pub fn launch_live_editor(le_install_dir: Option<String>) -> Result<String, AppError> {
    let base_dir = user_touchline_dir();
    let le_dir = match le_install_dir
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        Some(dir) => PathBuf::from(dir),
        None => bridge::autodetect_le_dir(&base_dir).ok_or_else(|| {
            AppError::Message(
                "No se detectó EA FC 25 Live Editor. Indica su carpeta primero.".to_string(),
            )
        })?,
    };

    let launcher = le_dir.join("Launcher.exe");
    if !launcher.exists() {
        return Err(AppError::Message(format!(
            "No se encontró Launcher.exe en '{}'.",
            le_dir.display()
        )));
    }

    // Asegurar que los scripts Lua están actualizados antes de lanzar el juego
    sync_lua_scripts_to_dir(&le_dir)?;
    let _ = bridge::save_user_config(
        &base_dir,
        &AppUserConfig {
            le_install_dir: Some(le_dir.to_string_lossy().to_string()),
        },
    );

    std::process::Command::new(&launcher)
        .current_dir(&le_dir)
        .spawn()?;

    Ok(format!(
        "Lanzando EA FC 25 con Live Editor desde '{}'.",
        le_dir.display()
    ))
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct PlayerSeasonHistoryRow {
    pub id: i64,
    pub season_label: String,
    pub ea_player_id: i64,
    pub player_name: String,
    pub ea_team_id: i64,
    pub team_name: String,
    pub ovr: i64,
    pub apps: i64,
    pub minutes_played: i64,
    pub goals: i64,
    pub assists: i64,
    pub xg: f64,
    pub avg_rating: f64,
    pub yellow_cards: i64,
    pub red_cards: i64,
    pub clean_sheets: i64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ClubTransferHistoryRow {
    pub id: i64,
    pub season_label: String,
    pub in_game_date: String,
    pub ea_player_id: i64,
    pub player_name: String,
    pub from_team_id: Option<i64>,
    pub from_team_name: String,
    pub to_team_id: Option<i64>,
    pub to_team_name: String,
    pub fee: i64,
    pub wage: i64,
    pub transfer_type: String,
    pub notes: String,
}

#[tauri::command]
pub fn save_player_season_snapshot(
    state: State<'_, AppState>,
    squad: Vec<bridge::LiveSquadPlayer>,
    season_label: String,
    ea_team_id: i64,
    team_name: String,
) -> Result<usize, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;

    let mut count = 0_usize;
    for p in &squad {
        let pname = p
            .name
            .clone()
            .unwrap_or_else(|| format!("Jugador #{}", p.playerid));
        let apps = p.apps.unwrap_or(0);
        let mins = p.minutes_played.unwrap_or(apps * 72);
        let goals = p.goals.unwrap_or(0);
        let assists = p.assists.unwrap_or(0);
        let xg = p
            .xg
            .unwrap_or_else(|| (goals as f64) * 0.85 + (assists as f64) * 0.22 + (apps as f64) * 0.1);
        let avg_rating = p.avg_rating.unwrap_or(0.0);

        conn.execute(
            "INSERT INTO player_season_history (
                season_label, ea_player_id, player_name, ea_team_id, team_name,
                ovr, apps, minutes_played, goals, assists, xg, avg_rating,
                yellow_cards, red_cards, clean_sheets
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
             ON CONFLICT(season_label, ea_player_id, ea_team_id) DO UPDATE SET
                player_name = excluded.player_name,
                team_name = excluded.team_name,
                ovr = excluded.ovr,
                apps = MAX(player_season_history.apps, excluded.apps),
                minutes_played = MAX(player_season_history.minutes_played, excluded.minutes_played),
                goals = MAX(player_season_history.goals, excluded.goals),
                assists = MAX(player_season_history.assists, excluded.assists),
                xg = MAX(player_season_history.xg, excluded.xg),
                avg_rating = CASE WHEN excluded.avg_rating > 0 THEN excluded.avg_rating ELSE player_season_history.avg_rating END,
                yellow_cards = MAX(player_season_history.yellow_cards, excluded.yellow_cards),
                red_cards = MAX(player_season_history.red_cards, excluded.red_cards),
                clean_sheets = MAX(player_season_history.clean_sheets, excluded.clean_sheets),
                saved_at = datetime('now')",
            rusqlite::params![
                season_label,
                p.playerid,
                pname,
                ea_team_id,
                team_name,
                p.ovr.unwrap_or(0),
                apps,
                mins,
                goals,
                assists,
                xg,
                avg_rating,
                p.yellow_cards.unwrap_or(0),
                p.red_cards.unwrap_or(0),
                p.clean_sheets.unwrap_or(0),
            ],
        )?;
        count += 1;
    }
    Ok(count)
}

#[tauri::command]
pub fn get_player_season_history(
    state: State<'_, AppState>,
    ea_player_id: i64,
) -> Result<Vec<PlayerSeasonHistoryRow>, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let mut stmt = conn.prepare(
        "SELECT id, season_label, ea_player_id, player_name, ea_team_id, team_name,
                ovr, apps, minutes_played, goals, assists, xg, avg_rating,
                yellow_cards, red_cards, clean_sheets
         FROM player_season_history
         WHERE ea_player_id = ?1
         ORDER BY season_label DESC, id DESC",
    )?;
    let rows = stmt.query_map([ea_player_id], |r| {
        Ok(PlayerSeasonHistoryRow {
            id: r.get(0)?,
            season_label: r.get(1)?,
            ea_player_id: r.get(2)?,
            player_name: r.get(3)?,
            ea_team_id: r.get(4)?,
            team_name: r.get(5)?,
            ovr: r.get(6)?,
            apps: r.get(7)?,
            minutes_played: r.get(8)?,
            goals: r.get(9)?,
            assists: r.get(10)?,
            xg: r.get(11)?,
            avg_rating: r.get(12)?,
            yellow_cards: r.get(13)?,
            red_cards: r.get(14)?,
            clean_sheets: r.get(15)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

fn previous_season_label(season_label: &str) -> String {
    if let Some((y_str, _)) = season_label.split_once('/') {
        if let Ok(y) = y_str.trim().parse::<i64>() {
            let py = y - 1;
            return format!("{py}/{:02}", (py + 1).rem_euclid(100));
        }
    }
    season_label.to_string()
}

fn sync_player_team_in_db(
    conn: &rusqlite::Connection,
    ea_player_id: i64,
    to_ea_team_id: Option<i64>,
    wage: i64,
) {
    match to_ea_team_id.filter(|&id| id > 0) {
        Some(tid) => {
            if let Ok(Some(team_db_id)) = conn.query_row(
                "SELECT id FROM teams WHERE ea_team_id = ?1 LIMIT 1",
                [tid],
                |r| r.get::<_, Option<i64>>(0),
            ) {
                let _ = conn.execute(
                    "UPDATE players SET team_id = ?1 WHERE ea_player_id = ?2",
                    rusqlite::params![team_db_id, ea_player_id],
                );
            }
            if wage > 0 {
                let _ = conn.execute(
                    "UPDATE players SET wage = ?1 WHERE ea_player_id = ?2",
                    rusqlite::params![wage, ea_player_id],
                );
            }
        }
        None => {
            let _ = conn.execute(
                "UPDATE players SET team_id = NULL, wage = 0 WHERE ea_player_id = ?1",
                [ea_player_id],
            );
        }
    }
}

fn ensure_previous_club_in_history(
    conn: &rusqlite::Connection,
    season_label: &str,
    ea_player_id: i64,
    player_name: &str,
    from_team_id: Option<i64>,
    from_team_name: &str,
) {
    let Some(tid) = from_team_id.filter(|&id| id > 0) else {
        return;
    };
    let clean_name = from_team_name.trim();
    if clean_name.is_empty() || clean_name.eq_ignore_ascii_case("Agente libre") {
        return;
    }
    let prev_season = previous_season_label(season_label);
    let _ = conn.execute(
        "INSERT OR IGNORE INTO player_season_history (
            season_label, ea_player_id, player_name, ea_team_id, team_name,
            ovr, apps, minutes_played, goals, assists, xg, avg_rating,
            yellow_cards, red_cards, clean_sheets
         ) VALUES (
            ?1, ?2, ?3, ?4, ?5,
            COALESCE((SELECT ovr FROM players WHERE ea_player_id = ?2 LIMIT 1), 0),
            0, 0, 0, 0, 0.0, 0.0, 0, 0, 0
         )",
        rusqlite::params![prev_season, ea_player_id, player_name, tid, clean_name],
    );
}

#[tauri::command]
pub fn add_transfer_history_entry(
    state: State<'_, AppState>,
    season_label: String,
    in_game_date: String,
    ea_player_id: i64,
    player_name: String,
    from_team_id: Option<i64>,
    from_team_name: String,
    to_team_id: Option<i64>,
    to_team_name: String,
    fee: i64,
    wage: i64,
    transfer_type: String,
    notes: String,
) -> Result<(), AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    conn.execute(
        "INSERT INTO club_transfer_history (
            season_label, in_game_date, ea_player_id, player_name,
            from_team_id, from_team_name, to_team_id, to_team_name,
            fee, wage, transfer_type, notes
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        rusqlite::params![
            season_label,
            in_game_date,
            ea_player_id,
            player_name,
            from_team_id,
            from_team_name,
            to_team_id,
            to_team_name,
            fee,
            wage,
            transfer_type,
            notes,
        ],
    )?;
    ensure_previous_club_in_history(
        conn,
        &season_label,
        ea_player_id,
        &player_name,
        from_team_id,
        &from_team_name,
    );
    sync_player_team_in_db(conn, ea_player_id, to_team_id, wage);
    Ok(())
}

#[tauri::command]
pub fn list_transfer_history(
    state: State<'_, AppState>,
    season_label: Option<String>,
) -> Result<Vec<ClubTransferHistoryRow>, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;

    let filter = season_label.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let sql = if filter.is_some() {
        "SELECT id, season_label, in_game_date, ea_player_id, player_name,
                from_team_id, from_team_name, to_team_id, to_team_name,
                fee, wage, transfer_type, notes
         FROM club_transfer_history
         WHERE season_label = ?1
         ORDER BY id DESC"
    } else {
        "SELECT id, season_label, in_game_date, ea_player_id, player_name,
                from_team_id, from_team_name, to_team_id, to_team_name,
                fee, wage, transfer_type, notes
         FROM club_transfer_history
         ORDER BY id DESC"
    };

    let mut stmt = conn.prepare(sql)?;
    let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<ClubTransferHistoryRow> {
        Ok(ClubTransferHistoryRow {
            id: r.get(0)?,
            season_label: r.get(1)?,
            in_game_date: r.get(2)?,
            ea_player_id: r.get(3)?,
            player_name: r.get(4)?,
            from_team_id: r.get(5)?,
            from_team_name: r.get(6)?,
            to_team_id: r.get(7)?,
            to_team_name: r.get(8)?,
            fee: r.get(9)?,
            wage: r.get(10)?,
            transfer_type: r.get(11)?,
            notes: r.get(12)?,
        })
    };

    let mut list: Vec<ClubTransferHistoryRow> = if let Some(s) = filter {
        let rows = stmt.query_map([s], map_row)?;
        rows.collect::<Result<Vec<_>, _>>()?
    } else {
        let rows = stmt.query_map([], map_row)?;
        rows.collect::<Result<Vec<_>, _>>()?
    };

    let parse_date_key = |s: &str| -> i64 {
        let parts: Vec<&str> = s.trim().split('/').collect();
        if parts.len() == 3 {
            let d = parts[0].parse::<i64>().unwrap_or(0);
            let m = parts[1].parse::<i64>().unwrap_or(0);
            let y = parts[2].parse::<i64>().unwrap_or(0);
            return y * 10_000 + m * 100 + d;
        }
        0
    };
    list.sort_by(|a, b| {
        b.season_label
            .cmp(&a.season_label)
            .then_with(|| parse_date_key(&b.in_game_date).cmp(&parse_date_key(&a.in_game_date)))
            .then_with(|| b.id.cmp(&a.id))
    });
    Ok(list)
}

#[tauri::command]
pub fn sync_live_transfer_history(
    state: State<'_, AppState>,
    items: Vec<bridge::LiveTransferHistoryItem>,
    season_label: String,
    user_team_id: Option<i64>,
) -> Result<Vec<ClubTransferHistoryRow>, AppError> {
    {
        let guard = state
            .db
            .lock()
            .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
        let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;

        for item in &items {
            let is_loan = item.transfer_type == "loan";
            let resolved_type = match (user_team_id, item.to_team_id, item.from_team_id, is_loan) {
                (Some(uid), Some(to_id), _, false) if to_id == uid => "signing",
                (Some(uid), _, Some(from_id), false) if from_id == uid => "sale",
                (Some(uid), Some(to_id), _, true) if to_id == uid => "loan_in",
                (Some(uid), _, Some(from_id), true) if from_id == uid => "loan_out",
                (_, _, _, true) => "ai_loan",
                _ => "ai_transfer",
            };

            let exists: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM club_transfer_history
                     WHERE season_label = ?1
                       AND ea_player_id = ?2
                       AND COALESCE(from_team_id, -1) = COALESCE(?3, -1)
                       AND COALESCE(to_team_id, -1) = COALESCE(?4, -1)
                       AND (transfer_type = ?5 OR (transfer_type IN ('signing','sale','ai_transfer') AND ?5 IN ('signing','sale','ai_transfer')) OR (transfer_type IN ('loan_in','loan_out','ai_loan') AND ?5 IN ('loan_in','loan_out','ai_loan')))",
                    rusqlite::params![
                        season_label,
                        item.ea_player_id,
                        item.from_team_id,
                        item.to_team_id,
                        resolved_type,
                    ],
                    |r| r.get(0),
                )
                .unwrap_or(0);

            if exists == 0 {
                let notes = if resolved_type == "ai_transfer" || resolved_type == "ai_loan" {
                    "Mercado IA (EA FC 25)".to_string()
                } else {
                    "Sincronizado desde EA FC 25".to_string()
                };
                conn.execute(
                    "INSERT INTO club_transfer_history (
                        season_label, in_game_date, ea_player_id, player_name,
                        from_team_id, from_team_name, to_team_id, to_team_name,
                        fee, wage, transfer_type, notes
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10, ?11)",
                    rusqlite::params![
                        season_label,
                        item.in_game_date,
                        item.ea_player_id,
                        item.player_name,
                        item.from_team_id,
                        item.from_team_name,
                        item.to_team_id,
                        item.to_team_name,
                        item.fee,
                        resolved_type,
                        notes,
                    ],
                )?;
            }
            ensure_previous_club_in_history(
                conn,
                &season_label,
                item.ea_player_id,
                &item.player_name,
                item.from_team_id,
                &item.from_team_name,
            );
            sync_player_team_in_db(conn, item.ea_player_id, item.to_team_id, 0);
        }
    }
    list_transfer_history(state, None)
}

#[tauri::command]
pub fn save_all_players_season_snapshot(
    state: State<'_, AppState>,
    entries: Vec<bridge::LiveSeasonStatEntry>,
    season_label: String,
) -> Result<usize, AppError> {
    let mut guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_mut().ok_or(AppError::NoCareerOpen)?;

    let tx = conn.transaction()?;
    let mut count = 0_usize;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO player_season_history (
                season_label, ea_player_id, player_name, ea_team_id, team_name,
                ovr, apps, minutes_played, goals, assists, xg, avg_rating,
                yellow_cards, red_cards, clean_sheets
             ) VALUES (?1, ?2, ?3, ?4, ?5, COALESCE((SELECT ovr FROM players WHERE ea_player_id = ?2 LIMIT 1), 0), ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT(season_label, ea_player_id, ea_team_id) DO UPDATE SET
                player_name = excluded.player_name,
                team_name = excluded.team_name,
                apps = MAX(player_season_history.apps, excluded.apps),
                minutes_played = MAX(player_season_history.minutes_played, excluded.minutes_played),
                goals = MAX(player_season_history.goals, excluded.goals),
                assists = MAX(player_season_history.assists, excluded.assists),
                xg = MAX(player_season_history.xg, excluded.xg),
                avg_rating = CASE WHEN excluded.avg_rating > 0 THEN excluded.avg_rating ELSE player_season_history.avg_rating END,
                yellow_cards = MAX(player_season_history.yellow_cards, excluded.yellow_cards),
                red_cards = MAX(player_season_history.red_cards, excluded.red_cards),
                clean_sheets = MAX(player_season_history.clean_sheets, excluded.clean_sheets),
                saved_at = datetime('now')",
        )?;

        for e in &entries {
            let mins = e.apps * 72;
            let xg = (e.goals as f64) * 0.85 + (e.assists as f64) * 0.22 + (e.apps as f64) * 0.1;
            stmt.execute(rusqlite::params![
                season_label,
                e.ea_player_id,
                e.player_name,
                e.ea_team_id,
                e.team_name,
                e.apps,
                mins,
                e.goals,
                e.assists,
                xg,
                e.avg_rating,
                e.yellow_cards,
                e.red_cards,
                e.clean_sheets,
            ])?;
            count += 1;
        }
    }
    tx.commit()?;
    Ok(count)
}
