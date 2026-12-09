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
