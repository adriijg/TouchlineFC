use std::path::PathBuf;
use std::sync::Mutex;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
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

/// Bloqueo de BD tolerante a mutex envenenado: un panic en un comando no
/// debe dejar la app sin poder acceder a la carrera el resto de la sesión.
fn lock_db<'a>(
    state: &'a State<'_, AppState>,
) -> Result<std::sync::MutexGuard<'a, Option<Connection>>, AppError> {
    Ok(state
        .db
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()))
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
pub fn delete_career(state: State<'_, AppState>, db_path: String) -> Result<(), AppError> {
    let careers_dir = user_touchline_dir().join("careers");
    let canon_dir = careers_dir
        .canonicalize()
        .map_err(|_| AppError::Message("No existe la carpeta de carreras".to_string()))?;
    let path = PathBuf::from(&db_path);
    let canon_path = path
        .canonicalize()
        .map_err(|_| AppError::Message("Ruta de carrera no válida".to_string()))?;
    if canon_path.parent() != Some(canon_dir.as_path())
        || canon_path.extension().and_then(|e| e.to_str()) != Some("db")
    {
        return Err(AppError::Message("Ruta de carrera no válida".to_string()));
    }
    {
        let guard = lock_db(&state)?;
        if let Some(conn) = guard.as_ref() {
            if let Some(open_path) = conn.path() {
                if PathBuf::from(open_path)
                    .canonicalize()
                    .map(|c| c == canon_path)
                    .unwrap_or(false)
                {
                    return Err(AppError::Message(
                        "Esa carrera está abierta; ciérrala o abre otra antes de borrarla."
                            .to_string(),
                    ));
                }
            }
        }
    }
    std::fs::remove_file(&canon_path)?;
    for suffix in ["-wal", "-shm"] {
        let aux = PathBuf::from(format!("{}{}", canon_path.to_string_lossy(), suffix));
        if aux.exists() {
            let _ = std::fs::remove_file(aux);
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn create_career(
    state: State<'_, AppState>,
    career_name: String,
    seed_dir: Option<String>,
) -> Result<ImportSummary, AppError> {
    let _perf = crate::logger::PerfGuard::new("cmd", "create_career");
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
    let import_result = db::run_migrations(&conn)
        .and_then(|_| importer::import_seed_csvs(&mut conn, trimmed, &seed_path, &db_path));
    let summary = match import_result {
        Ok(summary) => summary,
        Err(e) => {
            drop(conn);
            let _ = std::fs::remove_file(&db_path);
            let _ = std::fs::remove_file(format!("{}-wal", db_path.to_string_lossy()));
            let _ = std::fs::remove_file(format!("{}-shm", db_path.to_string_lossy()));
            return Err(e);
        }
    };

    let mut guard = lock_db(&state)?;
    *guard = Some(conn);

    Ok(summary)
}

#[tauri::command]
pub async fn open_career(
    state: State<'_, AppState>,
    db_path: String,
) -> Result<CareerOverview, AppError> {
    let _perf = crate::logger::PerfGuard::new("cmd", "open_career");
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

    let mut guard = lock_db(&state)?;
    *guard = Some(conn);

    Ok(overview)
}

#[tauri::command]
pub fn get_career_overview(state: State<'_, AppState>) -> Result<CareerOverview, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    queries::get_career_overview(conn)
}

#[tauri::command]
pub fn list_leagues(
    state: State<'_, AppState>,
    gender: Option<i64>,
) -> Result<Vec<LeagueSummary>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    queries::list_leagues(conn, gender)
}

#[tauri::command]
pub fn list_teams(
    state: State<'_, AppState>,
    league_id: Option<i64>,
    gender: Option<i64>,
) -> Result<Vec<TeamSummary>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    queries::list_teams(conn, league_id, gender)
}

#[tauri::command]
pub async fn list_players(
    state: State<'_, AppState>,
    filter: PlayerFilter,
) -> Result<Vec<PlayerRow>, AppError> {
    let _perf = crate::logger::PerfGuard::new("cmd", "list_players");
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    queries::list_players(conn, filter)
}

#[tauri::command]
pub fn list_nationalities(state: State<'_, AppState>) -> Result<Vec<String>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    queries::list_nationalities(conn)
}

#[tauri::command]
pub fn list_nationality_options(
    state: State<'_, AppState>,
) -> Result<Vec<queries::NationalityOption>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    queries::list_nationality_options(conn)
}

#[tauri::command]
pub fn get_bridge_status() -> BridgeStatus {
    let bridge_dir = default_bridge_dir();
    BridgeStatus {
        bridge_dir: bridge_dir.to_string_lossy().to_string(),
        watching: true,
        last_state: bridge::read_career_state(&bridge_dir),
        pending_command: bridge::read_pending_command(&bridge_dir),
        last_match_result: bridge::read_match_result(&bridge_dir),
    }
}

#[tauri::command]
pub fn send_bridge_command(
    action: String,
    payload: Option<serde_json::Value>,
) -> Result<BridgeCommand, AppError> {
    const ALLOWED_ACTIONS: [&str; 20] = [
        "sync_state", "set_budget", "set_fitness", "set_fitness_batch",
        "transfer_list", "loan_list", "release_player", "renew_contract",
        "move_to_b_team", "set_jersey_number", "transfer_player", "loan_player",
        "sell_player", "capture_faces", "apply_injury_gameplay", "edit_player", "set_teamkit",
        "apply_gameplay_mod", "apply_ovr_batch", "ai_transfer_batch",
    ];
    let action = action.trim();
    if !ALLOWED_ACTIONS.contains(&action) {
        return Err(AppError::Message(format!(
            "Acción de bridge no permitida: {action}"
        )));
    }
    let bridge_dir = default_bridge_dir();
    bridge::write_command(
        &bridge_dir,
        action,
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

#[derive(Debug, Clone, Serialize)]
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
        if entry.file_type().map(|ft| ft.is_file()).unwrap_or(false)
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

static ASSETS_STATUS_CACHE: std::sync::OnceLock<std::sync::Mutex<Option<AssetsStatus>>> =
    std::sync::OnceLock::new();

fn compute_assets_status_full() -> AssetsStatus {
    let base = user_touchline_dir();
    let assets_dir = base.join("assets");
    let renders_dir = base.join("renders");
    let st = AssetsStatus {
        crests_count: count_pngs(&assets_dir.join("crest")),
        flags_count: count_pngs(&assets_dir.join("flags")),
        renders_count: count_pngs(&renders_dir),
        assets_dir: assets_dir.to_string_lossy().to_string(),
        renders_dir: renders_dir.to_string_lossy().to_string(),
    };
    let cache = ASSETS_STATUS_CACHE.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut g) = cache.lock() {
        *g = Some(st.clone());
    }
    st
}

fn dir_has_any_entry(dir: &PathBuf) -> usize {
    std::fs::read_dir(dir)
        .ok()
        .and_then(|mut it| it.next())
        .is_some() as usize
}

#[tauri::command]
pub async fn get_assets_status(include_counts: Option<bool>) -> Result<AssetsStatus, AppError> {
    let want_counts = include_counts.unwrap_or(false);
    if !want_counts {
        let cache = ASSETS_STATUS_CACHE.get_or_init(|| std::sync::Mutex::new(None));
        if let Ok(g) = cache.lock() {
            if let Some(cached) = g.as_ref() {
                return Ok(cached.clone());
            }
        }
        let base = user_touchline_dir();
        let assets_dir = base.join("assets");
        let renders_dir = base.join("renders");
        return Ok(AssetsStatus {
            crests_count: dir_has_any_entry(&assets_dir.join("crest")),
            flags_count: dir_has_any_entry(&assets_dir.join("flags")),
            renders_count: dir_has_any_entry(&renders_dir),
            assets_dir: assets_dir.to_string_lossy().to_string(),
            renders_dir: renders_dir.to_string_lossy().to_string(),
        });
    }
    tauri::async_runtime::spawn_blocking(compute_assets_status_full)
        .await
        .map_err(|e| AppError::Message(e.to_string()))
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

    Ok(compute_assets_status_full())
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
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    queries::get_career_rules(conn)
}

#[tauri::command]
pub fn update_career_rules(
    state: State<'_, AppState>,
    rules: CareerRules,
) -> Result<(), AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    queries::update_career_rules(conn, &rules)
}

/// Preferencias de UI de la carrera (formación, orden de plantilla, idea
/// táctica...) persistidas en la BD (`meta`, prefijo `ui_pref:`) en vez de
/// en localStorage: la BD de la carrera es la fuente única y las
/// preferencias viajan con el .db. Claves con lista blanca de prefijos y
/// valor acotado para que esto no se convierta en un cajón genérico.
fn validate_career_pref(key: &str, value: Option<&str>) -> Result<String, AppError> {
    let allowed_prefix = key.starts_with("touchline_team_")
        || key.starts_with("club_tactics_")
        || key == "touchline_tactical_idea";
    let valid_chars = key
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    if !allowed_prefix || !valid_chars || key.len() > 120 {
        return Err(AppError::Message(format!(
            "Clave de preferencia no válida: {key}"
        )));
    }
    if let Some(v) = value {
        if v.len() > 20_000 {
            return Err(AppError::Message(
                "Valor de preferencia demasiado grande".to_string(),
            ));
        }
    }
    Ok(format!("ui_pref:{key}"))
}

fn get_career_pref_inner(
    conn: &rusqlite::Connection,
    key: &str,
) -> Result<Option<String>, AppError> {
    let meta_key = validate_career_pref(key, None)?;
    Ok(meta_get(conn, &meta_key))
}

fn set_career_pref_inner(
    conn: &rusqlite::Connection,
    key: &str,
    value: &str,
) -> Result<(), AppError> {
    let meta_key = validate_career_pref(key, Some(value))?;
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        rusqlite::params![meta_key, value],
    )?;
    Ok(())
}

#[tauri::command]
pub fn get_career_pref(
    state: State<'_, AppState>,
    key: String,
) -> Result<Option<String>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    get_career_pref_inner(conn, &key)
}

#[tauri::command]
pub fn set_career_pref(
    state: State<'_, AppState>,
    key: String,
    value: String,
) -> Result<(), AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    set_career_pref_inner(conn, &key, &value)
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
    // Días civiles reales (Hinnant); antes year*365+month*30+day fallaba al cruzar meses.
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[tauri::command]
pub fn check_negotiation_cooldown(
    state: State<'_, AppState>,
    player_id: i64,
    year: i64,
    month: i64,
    day: i64,
) -> Result<i64, AppError> {
    let guard = lock_db(&state)?;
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
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let until = ymd_to_days(year, month, day) + days_blocked.clamp(1, 365);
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
    season_label: Option<String>,
) -> Result<(), AppError> {
    if fee < 0 || wage < 0 || !(2000..=2100).contains(&contract_until) {
        return Err(AppError::Message(
            "Importe, salario o año de contrato no válidos".to_string(),
        ));
    }
    if let Some(sl) = season_label.as_deref() {
        validate_season_label(sl)?;
    }
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;

    let to_team_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM teams WHERE ea_team_id = ?1 LIMIT 1",
            rusqlite::params![to_ea_team_id],
            |r| r.get(0),
        )
        .ok();

    let prev_info: Option<(Option<i64>, Option<i64>, String, Option<i64>, String)> = conn
        .query_row(
            "SELECT p.team_id, p.ea_player_id, p.full_name, t.ea_team_id, COALESCE(t.name, '')
             FROM players p
             LEFT JOIN teams t ON t.id = p.team_id
             WHERE p.id = ?1 LIMIT 1",
            rusqlite::params![player_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .ok();

    let from_team_id = prev_info.as_ref().and_then(|x| x.0);
    if let (Some(sl), Some((_, Some(ea_pid), pname, prev_ea_tid, prev_tname))) =
        (season_label.as_deref(), prev_info.as_ref())
    {
        if *prev_ea_tid != Some(to_ea_team_id) {
            let to_tname: String = conn
                .query_row(
                    "SELECT name FROM teams WHERE ea_team_id = ?1 LIMIT 1",
                    [to_ea_team_id],
                    |r| r.get(0),
                )
                .unwrap_or_else(|_| format!("Club #{to_ea_team_id}"));
            record_player_movement_inner(
                conn,
                sl,
                "",
                *ea_pid,
                pname,
                *prev_ea_tid,
                prev_tname,
                Some(to_ea_team_id),
                &to_tname,
                fee,
                "transfer",
                MovementDetails {
                    wage,
                    ..Default::default()
                },
            );
        }
    }

    // transfer_history era write-only (nadie la leía): ya no se escribe.
    let _ = from_team_id;
    if let Some(tid) = to_team_id {
        conn.execute(
            "UPDATE players SET team_id = ?1, wage = ?2, contract_until = ?3 WHERE id = ?4",
            rusqlite::params![tid, wage, contract_until, player_id],
        )?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdatePlayerDbInput {
    pub ea_player_id: i64,
    #[serde(default)]
    pub first_name: String,
    #[serde(default)]
    pub last_name: String,
    #[serde(default)]
    pub common_name: String,
    #[serde(default)]
    pub jersey_name: String,
    #[serde(default)]
    pub birth_date: String,
    pub ovr: i64,
    pub pot: i64,
    pub position_id: i64,
    pub position_label: String,
    #[serde(default)]
    pub secondary_positions: Option<String>,
    #[serde(default)]
    pub nationality_id: Option<i64>,
    #[serde(default)]
    pub nationality: Option<String>,
    pub height: i64,
    pub weight: i64,
    pub preferred_foot: i64,
    pub skill_moves: i64,
    pub weak_foot: i64,
    pub jersey_number: Option<i64>,
    pub wage: Option<i64>,
    pub contract_until: Option<i64>,
    pub attributes_json: String,
    pub ref_year: Option<i64>,
}

#[tauri::command]
pub fn update_player_in_db(
    state: State<'_, AppState>,
    input: UpdatePlayerDbInput,
) -> Result<Option<queries::PlayerRow>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let fn_t = input.first_name.trim();
    let ln_t = input.last_name.trim();
    let cn_t = input.common_name.trim();
    let jn_t = input.jersey_name.trim();
    let full_name = if !cn_t.is_empty() {
        cn_t.to_string()
    } else {
        format!("{fn_t} {ln_t}").trim().to_string()
    };
    let bd_t = input.birth_date.trim();
    let attributes_json = match serde_json::from_str::<serde_json::Value>(&input.attributes_json) {
        Ok(serde_json::Value::Object(map)) => {
            let clean: serde_json::Map<String, serde_json::Value> = map
                .into_iter()
                .filter_map(|(k, v)| {
                    v.as_i64()
                        .map(|n| (k, serde_json::Value::from(n.clamp(1, 99))))
                })
                .collect();
            serde_json::Value::Object(clean).to_string()
        }
        _ => "{}".to_string(),
    };
    conn.execute(
        "UPDATE players
         SET first_name = CASE WHEN ?1 != '' THEN ?1 ELSE first_name END,
             last_name = CASE WHEN ?2 != '' THEN ?2 ELSE last_name END,
             common_name = ?3,
             jersey_name = ?4,
             full_name = CASE WHEN ?5 != '' THEN ?5 ELSE full_name END,
             birth_date = CASE WHEN ?6 != '' THEN ?6 ELSE birth_date END,
             ovr = ?7,
             pot = ?8,
             position_id = ?9,
             position = ?10,
             secondary_positions = COALESCE(?11, secondary_positions),
             nationality_id = COALESCE(?12, nationality_id),
             nationality = COALESCE(NULLIF(?13, ''), nationality),
             height = ?14,
             weight = ?15,
             preferred_foot = ?16,
             skill_moves = ?17,
             weak_foot = ?18,
             jersey_number = COALESCE(?19, jersey_number),
             wage = COALESCE(?20, wage),
             contract_until = COALESCE(?21, contract_until),
             attributes_json = ?22
         WHERE ea_player_id = ?23",
        rusqlite::params![
            fn_t,
            ln_t,
            cn_t,
            jn_t,
            full_name,
            bd_t,
            input.ovr.clamp(1, 99),
            input.pot.clamp(1, 99),
            input.position_id.clamp(0, 27),
            input.position_label,
            input.secondary_positions.as_deref(),
            input.nationality_id.filter(|&id| id > 0),
            input.nationality.as_deref().map(str::trim),
            input.height.clamp(140, 225),
            input.weight.clamp(45, 130),
            input.preferred_foot.clamp(1, 2),
            input.skill_moves.clamp(1, 5),
            input.weak_foot.clamp(1, 5),
            input.jersey_number.filter(|&j| (1..=99).contains(&j)),
            input.wage.filter(|&w| w > 0),
            input.contract_until.filter(|&c| c > 2000),
            attributes_json,
            input.ea_player_id,
        ],
    )?;
    queries::get_player_by_ea_id(conn, input.ea_player_id, input.ref_year.unwrap_or(2025))
}

#[tauri::command]
pub fn get_player_by_ea_id(
    state: State<'_, AppState>,
    ea_player_id: i64,
    ref_year: Option<i64>,
) -> Result<Option<queries::PlayerRow>, AppError> {
    let guard = lock_db(&state)?;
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
    if wage < 0 || !(2000..=2100).contains(&contract_until) {
        return Err(AppError::Message("Renovación no válida".to_string()));
    }
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    conn.execute(
        "UPDATE players SET wage = ?1, contract_until = ?2 WHERE ea_player_id = ?3",
        rusqlite::params![wage, contract_until, ea_player_id],
    )?;
    // Si había promesa de renovación activa (p. ej. tras retenerle con la
    // cláusula pagada), queda cumplida.
    let _ = conn.execute(
        "UPDATE player_promises SET status = 'kept' WHERE ea_player_id = ?1 AND promise_type = 'renewal' AND status = 'active'",
        rusqlite::params![ea_player_id],
    );
    Ok(())
}

#[tauri::command]
pub fn save_standings_snapshot(
    state: State<'_, AppState>,
    season_label: String,
    standings: Vec<bridge::LiveLeagueStanding>,
) -> Result<usize, AppError> {
    validate_season_label(&season_label)?;
    let mut guard = lock_db(&state)?;
    let conn = guard.as_mut().ok_or(AppError::NoCareerOpen)?;
    let tx = conn.transaction()?;
    // Reemplazo de ausentes: al re-guardar una liga, los equipos que ya no
    // están en el payload dejan de figurar en el histórico de esa temporada.
    for lg in &standings {
        if lg.teams.len() >= 4 {
            let ids: Vec<String> = lg.teams.iter().map(|t| t.team_id.to_string()).collect();
            let _ = tx.execute(
                &format!(
                    "DELETE FROM league_standings_history
                     WHERE season_label = ?1 AND ea_league_id = ?2
                       AND ea_team_id NOT IN ({})",
                    ids.join(",")
                ),
                rusqlite::params![season_label, lg.league_id],
            );
        }
    }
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
    let guard = lock_db(&state)?;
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
    let guard = lock_db(&state)?;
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
                is_simulated: false,
                teams: Vec::new(),
                leaders: bridge::LiveLeagueLeaders::default(),
                fixtures: Vec::new(),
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
    let guard = lock_db(&state)?;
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
    validate_season_label(season_label.trim())?;
    if ea_team_id <= 0 || team_name.trim().is_empty() {
        return Err(AppError::Message("Datos de campeón no válidos".to_string()));
    }
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    conn.execute(
        "INSERT INTO league_champions (ea_league_id, season_label, ea_team_id, team_name)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(ea_league_id, season_label) DO UPDATE SET
            ea_team_id = excluded.ea_team_id,
            team_name = excluded.team_name",
        rusqlite::params![ea_league_id, season_label.trim(), ea_team_id, team_name.trim()],
    )?;
    let league_name: String = conn
        .query_row(
            "SELECT name FROM leagues WHERE ea_league_id = ?1 LIMIT 1",
            [ea_league_id],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "la competición".to_string());
    let end_year: i64 = season_label
        .trim()
        .split('/')
        .next()
        .and_then(|y| y.parse::<i64>().ok())
        .map(|y| y + 1)
        .unwrap_or(2026);
    insert_news_draft(
        conn,
        &crate::engine::news::champion_news(
            season_label.trim(),
            &format!("30/6/{end_year}"),
            &league_name,
            team_name.trim(),
            Some(ea_team_id),
        ),
    );
    Ok(())
}

#[tauri::command]
pub fn delete_league_champion(
    state: State<'_, AppState>,
    ea_league_id: i64,
    season_label: String,
) -> Result<(), AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    conn.execute(
        "DELETE FROM league_champions WHERE ea_league_id = ?1 AND season_label = ?2",
        rusqlite::params![ea_league_id, season_label],
    )?;
    Ok(())
}

fn is_known_national_team_id(ea_team_id: i64) -> bool {
    (1300..=1499).contains(&ea_team_id)
        || (113000..=113999).contains(&ea_team_id)
        || matches!(
            ea_team_id,
            110081 | 111111 | 111462 | 111473 | 111527 | 115682 | 116428 | 131124
        )
}

fn is_national_team_ea_id(conn: &rusqlite::Connection, ea_team_id: i64) -> bool {
    if ea_team_id <= 0 || ea_team_id == 111592 || ea_team_id == 131368 {
        return false;
    }
    if is_known_national_team_id(ea_team_id) {
        return true;
    }
    conn.query_row(
        "SELECT CASE
            WHEN t.is_national_team = 1 THEN 1
            WHEN l.ea_league_id IN (78, 2136) THEN 1
            ELSE 0
         END
         FROM teams t
         LEFT JOIN leagues l ON l.id = t.league_id
         WHERE t.ea_team_id = ?1
         LIMIT 1",
        [ea_team_id],
        |r| r.get::<_, i64>(0),
    )
    .map(|v| v != 0)
    .unwrap_or(false)
}

fn purge_national_team_inbox_offers(conn: &rusqlite::Connection) {
    let _ = conn.execute(
        "DELETE FROM inbox_messages
         WHERE category IN ('transfer_offer', 'loan_offer')
           AND sender_team_id IS NOT NULL
           AND (
               (sender_team_id BETWEEN 1300 AND 1499)
               OR (sender_team_id BETWEEN 113000 AND 113999)
               OR sender_team_id IN (110081, 111111, 111462, 111473, 111527, 115682, 116428, 131124)
               OR sender_team_id IN (
                   SELECT ea_team_id FROM teams
                   WHERE ea_team_id IS NOT NULL
                     AND is_national_team = 1
               )
           )",
        [],
    );
}

#[tauri::command]
pub fn is_team_national(
    state: State<'_, AppState>,
    ea_team_id: i64,
) -> Result<bool, AppError> {
    if is_known_national_team_id(ea_team_id) {
        return Ok(true);
    }
    let guard = lock_db(&state)?;
    let Some(conn) = guard.as_ref() else {
        return Ok(false);
    };
    Ok(is_national_team_ea_id(conn, ea_team_id))
}

#[tauri::command]
pub fn list_inbox_messages(
    state: State<'_, AppState>,
    include_archived: Option<bool>,
) -> Result<Vec<crate::engine::inbox::InboxMessage>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    // Sin purge en lectura: listar el buzón no debe borrar ofertas.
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

    let user_gender: i64 = user_team_id
        .and_then(|uid| {
            conn.query_row(
                "SELECT COALESCE(gender, 0) FROM teams WHERE ea_team_id = ?1 LIMIT 1",
                [uid],
                |r| r.get(0),
            )
            .ok()
        })
        .unwrap_or(0);

    if let Ok(mut stmt) = conn.prepare(
        "SELECT t.id, t.ea_team_id, t.name, t.ovr, t.budget, COALESCE(l.name, '')
         FROM teams t
         INNER JOIN leagues l ON l.id = t.league_id
         WHERE t.ea_team_id IS NOT NULL
           AND t.is_national_team = 0
           AND t.gender = ?1
           AND t.ovr >= 62
           AND t.ea_team_id NOT IN (111592, 131368)
           AND (t.ea_team_id < 1300 OR t.ea_team_id > 1499)
           AND (t.ea_team_id < 113000 OR t.ea_team_id > 113999)
           AND (l.ea_league_id IS NULL OR l.ea_league_id NOT IN (78, 2136, 383))
           AND LOWER(COALESCE(l.country, '')) NOT LIKE '%international%'
           AND LOWER(COALESCE(l.name, '')) NOT LIKE '%international%'
         ORDER BY t.ovr DESC
         LIMIT 250",
    ) {
        if let Ok(rows) = stmt.query_map([user_gender], |r| {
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
                if Some(ea_tid) == user_team_id || is_national_team_ea_id(conn, ea_tid) {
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

    let mut clubs: Vec<_> = clubs_map.into_values().collect();
    clubs.sort_by(|a, b| {
        b.team_ovr
            .cmp(&a.team_ovr)
            .then_with(|| a.ea_team_id.cmp(&b.ea_team_id))
    });
    clubs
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

    for (pid_row, ea_pid, pname, ptype, base_min, _base_apps, target_delta, created_date, deadline) in active {
        // Promesa de renovación: se cumple al registrar la renovación
        // (record_renewal_in_db); si vence sin renovar, se rompe aquí.
        if ptype == "renewal" {
            let still_here = squad.iter().any(|x| x.playerid == ea_pid);
            let expired = crate::engine::inbox::days_between_dd_mm_yyyy(&deadline, in_game_date)
                .map(|d| d > 0)
                .unwrap_or(false);
            if !still_here {
                conn.execute(
                    "UPDATE player_promises SET status = 'cancelled', resolved_date = ?1 WHERE id = ?2",
                    rusqlite::params![in_game_date, pid_row],
                )?;
            } else if expired {
                conn.execute(
                    "UPDATE player_promises SET status = 'broken', resolved_date = ?1 WHERE id = ?2",
                    rusqlite::params![in_game_date, pid_row],
                )?;
                conn.execute(
                    "INSERT INTO inbox_messages (
                        in_game_date, category, sender_name, sender_team_id,
                        ea_player_id, player_name, subject, body, payload_json, status, requires_action
                     ) VALUES (?1, 'broken_promise', ?2, NULL, ?3, ?2, ?4, ?5, ?6, 'unread', 1)",
                    rusqlite::params![
                        in_game_date,
                        pname,
                        ea_pid,
                        format!("Promesa de renovación incumplida: {pname}"),
                        format!("Míster, me quedé rechazando salir por mi cláusula a cambio de renovar, y la renovación no ha llegado. Has perdido mi confianza."),
                        serde_json::json!({ "promise_id": pid_row, "promise_type": "renewal" }).to_string(),
                    ],
                )?;
            }
            continue;
        }

        // Acuerdos de revisión (contrato a final de temporada / cesión):
        // al llegar la fecha toca volver a hablarlo; se marca cumplido el
        // acuerdo de revisar y el aviso reaparece si el tema sigue abierto.
        if ptype == "contract_review" || ptype == "loan_review" {
            let still_here = squad.iter().any(|x| x.playerid == ea_pid);
            let due = crate::engine::inbox::days_between_dd_mm_yyyy(&deadline, in_game_date)
                .map(|d| d >= 0)
                .unwrap_or(false);
            if !still_here {
                conn.execute(
                    "UPDATE player_promises SET status = 'cancelled', resolved_date = ?1 WHERE id = ?2",
                    rusqlite::params![in_game_date, pid_row],
                )?;
            } else if due {
                conn.execute(
                    "UPDATE player_promises SET status = 'kept', resolved_date = ?1 WHERE id = ?2",
                    rusqlite::params![in_game_date, pid_row],
                )?;
                let (subject, body) = if ptype == "contract_review" {
                    (
                        format!("Toca revisar el contrato de {pname}"),
                        format!("Míster, acordamos revisar mi contrato en esta fecha ({deadline}). Quiero saber si el club me renovará o si busco una salida."),
                    )
                } else {
                    (
                        format!("Toca revisar la cesión de {pname}"),
                        format!("Míster, acordamos revisar mi cesión en esta fecha ({deadline}). Necesito minutos o una solución."),
                    )
                };
                conn.execute(
                    "INSERT INTO inbox_messages (
                        in_game_date, category, sender_name, sender_team_id,
                        ea_player_id, player_name, subject, body, payload_json, status, requires_action
                     ) VALUES (?1, 'unhappy_player', ?2, NULL, ?3, ?2, ?4, ?5, ?6, 'unread', 1)",
                    rusqlite::params![
                        in_game_date,
                        pname,
                        ea_pid,
                        subject,
                        body,
                        serde_json::json!({ "promise_id": pid_row, "promise_type": ptype }).to_string(),
                    ],
                )?;
            }
            continue;
        }
        let Some(p) = squad.iter().find(|x| x.playerid == ea_pid) else {
            conn.execute(
                "UPDATE player_promises SET status = 'cancelled', resolved_date = ?1 WHERE id = ?2",
                rusqlite::params![in_game_date, pid_row],
            )?;
            continue;
        };
        let cur_min = p
            .minutes_played
            .unwrap_or_else(|| crate::engine::valuation::estimate_minutes(p.apps.unwrap_or(0)));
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
        } else if crate::engine::inbox::days_between_dd_mm_yyyy(&deadline, in_game_date)
            .map(|d| d > 0)
            .unwrap_or(days_elapsed >= 30)
        {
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
    let season = season_label_from_date_str(in_game_date);
    let active_g = active_gender_from_meta(conn);
    generate_news_backfill_inner(conn, &season, in_game_date, "Mi Club", active_g);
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
    manual: Option<bool>,
    is_national_team: Option<bool>,
) -> Result<Vec<crate::engine::inbox::InboxMessage>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;

    purge_national_team_inbox_offers(conn);

    let user_is_nat = is_national_team.unwrap_or(false)
        || user_team_id
            .map(|tid| is_national_team_ea_id(conn, tid))
            .unwrap_or(false);

    if user_is_nat {
        drop(guard);
        return list_inbox_messages(state, Some(false));
    }

    // Evaluar promesas activas frente a minutos actuales en vivo
    evaluate_promises_inner(conn, &squad, &in_game_date)?;

    let is_manual = manual.unwrap_or(false);
    // Semilla carrera+fecha (manual: contador persistido para variar).
    let manual_tick = if is_manual {
        let tick = meta_get(conn, "manual_inbox_tick")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0)
            + 1;
        meta_set(conn, "manual_inbox_tick", &tick.to_string());
        tick
    } else {
        0
    };
    let seed = crate::engine::rng::career_date_seed(
        &career_seed(conn).to_string(),
        &in_game_date,
        0x1B0C ^ manual_tick.wrapping_mul(0x9E37_79B9),
    );
    // Presupuesto de ofertas: conteo por jugador en la ventana actual.
    let inbox_ctx = {
        let (_, m_now, d_now) = {
            let mut pts = in_game_date.split('/');
            let d = pts.next().and_then(|x| x.parse::<i64>().ok()).unwrap_or(15);
            let m = pts.next().and_then(|x| x.parse::<i64>().ok()).unwrap_or(8);
            let y = pts.next().and_then(|x| x.parse::<i64>().ok()).unwrap_or(current_year);
            (y, m, d)
        };
        let window_start_int = if m_now == 1 || (2..=5).contains(&m_now) {
            current_year * 10000 + 101
        } else if m_now == 6 && d_now < 15 {
            current_year * 10000 + 101
        } else {
            current_year * 10000 + 615
        };
        let mut ctx = crate::engine::inbox::InboxContext::default();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT category, ea_player_id, in_game_date FROM inbox_messages
             WHERE category IN ('transfer_offer', 'loan_offer') AND ea_player_id IS NOT NULL",
        ) {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                ))
            }) {
                for (cat, pid, date) in rows.flatten() {
                    if crate::engine::news::date_int_from_es(&date) >= window_start_int {
                        if cat == "transfer_offer" {
                            *ctx.offers_by_player_window.entry(pid).or_insert(0) += 1;
                        } else {
                            *ctx.loans_by_player_window.entry(pid).or_insert(0) += 1;
                        }
                    }
                }
            }
        }
        ctx
    };
    let candidate_clubs = load_candidate_clubs(conn, user_team_id);

    let generated = crate::engine::inbox::generate_inbox_batch(
        &squad,
        &candidate_clubs,
        user_team_id,
        &user_team_name,
        &in_game_date,
        current_year,
        seed,
        is_manual,
        user_is_nat,
        &inbox_ctx,
    );

    let active_cat_count = |cat: &str| -> i64 {
        conn.query_row(
            "SELECT COUNT(*) FROM inbox_messages WHERE status IN ('unread', 'read') AND category = ?1",
            [cat],
            |r| r.get(0),
        )
        .unwrap_or(0)
    };
    let active_offers = active_cat_count("transfer_offer") + active_cat_count("loan_offer");

    for m in &generated {
        if !is_manual {
            if (m.category == "transfer_offer" || m.category == "loan_offer")
                && active_offers >= 6
            {
                continue;
            }
            if (m.category == "renewal_request" || m.category == "unhappy_player")
                && active_cat_count(&m.category) >= 1
            {
                continue;
            }
        }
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
    if !matches!(
        status.as_str(),
        "unread" | "read" | "archived" | "accepted" | "rejected"
    ) {
        return Err(AppError::Message(format!("Estado no válido: {status}")));
    }
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    conn.execute(
        "UPDATE inbox_messages SET status = ?1 WHERE id = ?2",
        rusqlite::params![status, id],
    )?;
    Ok(())
}

#[tauri::command]
pub fn delete_inbox_message(state: State<'_, AppState>, id: i64) -> Result<(), AppError> {
    let guard = lock_db(&state)?;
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
    let guard = lock_db(&state)?;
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
        let guard = lock_db(&state)?;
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
                "INSERT OR IGNORE INTO player_promises (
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
        let guard = lock_db(&state)?;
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
    pub medical_profiles: Vec<crate::engine::injuries::PlayerMedicalProfile>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RushRecoveryResponse {
    pub outcome: String, // "rushed" | "relapse"
    pub message: String,
    pub injuries: Vec<crate::engine::injuries::PlayerInjury>,
}

fn load_all_injuries_for_history(
    conn: &rusqlite::Connection,
    current_date: Option<&str>,
) -> Result<Vec<crate::engine::injuries::PlayerInjury>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT id, ea_player_id, player_name, injury_name, severity, cause,
                start_date, expected_return_date, duration_days, status, resolved_date,
                COALESCE(injury_zone, 'other'), COALESCE(fitness_impact, 5), COALESCE(fitness_restored, 0),
                COALESCE(is_infiltrated, 0), COALESCE(infiltrated_on_date, '')
         FROM player_injuries
         ORDER BY CASE status WHEN 'active' THEN 0 ELSE 1 END, id DESC",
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
            remaining_days: r.get(8)?,
            status: r.get(9)?,
            resolved_date: r.get(10)?,
            injury_zone: r.get(11)?,
            fitness_impact: r.get(12)?,
            fitness_restored: r.get::<_, i64>(13)? != 0,
            is_infiltrated: r.get::<_, i64>(14)? != 0,
            infiltrated_on_date: r.get(15)?,
        })
    })?;
    let mut list: Vec<crate::engine::injuries::PlayerInjury> =
        rows.collect::<Result<Vec<_>, _>>()?;
    if let Some(d) = current_date.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        for inj in &mut list {
            if inj.status == "active" {
                inj.remaining_days = crate::engine::injuries::remaining_injury_days(inj, d)
                    .min(inj.duration_days);
            } else {
                inj.remaining_days = 0;
            }
        }
    }
    Ok(list)
}

fn query_injuries_inner(
    conn: &rusqlite::Connection,
    current_date: Option<&str>,
) -> Result<Vec<crate::engine::injuries::PlayerInjury>, AppError> {
    let mut list = load_all_injuries_for_history(conn, current_date)?;
    if list.len() > 200 {
        list.truncate(200);
    }
    Ok(list)
}

#[tauri::command]
pub fn list_player_injuries(
    state: State<'_, AppState>,
    in_game_date: Option<String>,
) -> Result<Vec<crate::engine::injuries::PlayerInjury>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    query_injuries_inner(conn, in_game_date.as_deref())
}

fn build_medical_profiles(
    all_history: &[crate::engine::injuries::PlayerInjury],
    squad: &[bridge::LiveSquadPlayer],
) -> Vec<crate::engine::injuries::PlayerMedicalProfile> {
    let mut by_pid: std::collections::HashMap<i64, Vec<&crate::engine::injuries::PlayerInjury>> =
        std::collections::HashMap::new();
    for inj in all_history {
        by_pid.entry(inj.ea_player_id).or_default().push(inj);
    }
    squad
        .iter()
        .map(|p| {
            let hist = by_pid
                .get(&p.playerid)
                .map(|v| {
                    v.iter()
                        .map(|inj| (*inj).clone())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            crate::engine::injuries::build_medical_profile(
                p.playerid,
                p.apps.unwrap_or(0),
                &hist,
            )
        })
        .collect()
}

#[tauri::command]
pub fn get_squad_medical_profiles(
    state: State<'_, AppState>,
    squad: Vec<bridge::LiveSquadPlayer>,
) -> Result<Vec<crate::engine::injuries::PlayerMedicalProfile>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let all_hist = load_all_injuries_for_history(conn, None)?;
    Ok(build_medical_profiles(&all_hist, &squad))
}

#[tauri::command]
pub fn mark_injuries_fitness_restored(
    state: State<'_, AppState>,
    ea_player_ids: Vec<i64>,
) -> Result<(), AppError> {
    if ea_player_ids.is_empty() {
        return Ok(());
    }
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    for pid in ea_player_ids {
        conn.execute(
            "UPDATE player_injuries SET fitness_restored = 1 WHERE ea_player_id = ?1 AND status != 'active'",
            [pid],
        )?;
    }
    Ok(())
}

#[tauri::command]
pub async fn evaluate_or_simulate_injuries(
    state: State<'_, AppState>,
    squad: Vec<bridge::LiveSquadPlayer>,
    in_game_date: String,
    roll_new: bool,
    guarantee_one: bool,
) -> Result<InjurySyncResponse, AppError> {
    let _perf = crate::logger::PerfGuard::new("cmd", "evaluate_or_simulate_injuries");
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;

    let mut newly_recovered_ids = Vec::new();
    let mut newly_injured_ids = Vec::new();

    // 1) Comprobar altas médicas de lesiones activas cuya fecha de retorno ha llegado
    let all_history = load_all_injuries_for_history(conn, Some(&in_game_date))?;
    let mut active_pids = Vec::new();
    for inj in &all_history {
        if inj.status != "active" {
            continue;
        }
        let days_left = crate::engine::inbox::days_between_dd_mm_yyyy(
            &in_game_date,
            &inj.expected_return_date,
        )
        .unwrap_or(inj.duration_days);

        if days_left <= 0 {
            conn.execute(
                "UPDATE player_injuries SET status = 'recovered', resolved_date = ?1, fitness_restored = 0, is_infiltrated = 0 WHERE id = ?2",
                rusqlite::params![in_game_date, inj.id],
            )?;
            if !newly_recovered_ids.contains(&inj.ea_player_id) {
                newly_recovered_ids.push(inj.ea_player_id);
            }

            let subject = format!("Alta médica: {} vuelve a estar disponible", inj.player_name);
            let body = format!(
                "{} ha completado su recuperación de '{}' ({} días de baja) y recupera su estado físico competitivo.",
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
            if inj.is_infiltrated {
                let elapsed = crate::engine::inbox::days_between_dd_mm_yyyy(
                    &inj.infiltrated_on_date,
                    &in_game_date,
                )
                .unwrap_or(0);
                if elapsed >= 1 {
                    let _ = conn.execute(
                        "UPDATE player_injuries SET is_infiltrated = 0 WHERE id = ?1",
                        [inj.id],
                    );
                    if !newly_injured_ids.contains(&inj.ea_player_id) {
                        newly_injured_ids.push(inj.ea_player_id);
                    }
                }
            }
            active_pids.push(inj.ea_player_id);
        }
    }

    // Re-sincronizar fitness de cualquier jugador ya recuperado cuyo fitness_restored aún sea 0 (ej. Dani Moreno)
    for inj in &all_history {
        if inj.status != "active"
            && !inj.fitness_restored
            && !active_pids.contains(&inj.ea_player_id)
            && !newly_recovered_ids.contains(&inj.ea_player_id)
        {
            newly_recovered_ids.push(inj.ea_player_id);
        }
    }

    // 1.5) Detectar lesiones reales del motor de EA FC 25 (RAM externa 0% riesgo crash + fallback Lua)
    let cur_date_int_opt: Option<i64> = {
        let parts: Vec<&str> = in_game_date.trim().split('/').collect();
        if parts.len() == 3 {
            if let (Ok(d), Ok(m), Ok(y)) = (
                parts[0].parse::<i64>(),
                parts[1].parse::<i64>(),
                parts[2].parse::<i64>(),
            ) {
                if y > 2000 && (1..=12).contains(&m) && (1..=31).contains(&d) {
                    Some(y * 10000 + m * 100 + d)
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        }
    };
    let ea_mem_injuries = bridge::fc25_mem::read_live_injuries();
    let mut ea_active_by_pid: std::collections::HashMap<i64, (i64, i64, String)> =
        std::collections::HashMap::new();
    let ea_injury_type_name = |t: i64| -> String {
        match t {
            5 => "Golpe en el codo".to_string(),
            t if t > 0 => format!("Lesión en EA FC 25 (tipo #{t})"),
            _ => "Lesión en partido/entrenamiento (EA FC 25)".to_string(),
        }
    };
    if let Some(cur_d_int) = cur_date_int_opt {
        let cur_days = ymd_to_days(
            cur_d_int / 10000,
            (cur_d_int % 10000) / 100,
            cur_d_int % 100,
        );
        let squad_names: std::collections::HashMap<i64, String> = squad
            .iter()
            .filter_map(|p| p.name.clone().map(|n| (p.playerid, n)))
            .collect();
        let season_start_year = if (cur_d_int % 10000) / 100 >= 7 {
            cur_d_int / 10000
        } else {
            cur_d_int / 10000 - 1
        };
        let season_start_int = season_start_year * 10000 + 701;

        for mi in &ea_mem_injuries {
            let Some(pname) = squad_names.get(&mi.player_id) else {
                continue;
            };
            let ret_days = ymd_to_days(
                mi.return_date_int / 10000,
                (mi.return_date_int % 10000) / 100,
                mi.return_date_int % 100,
            );
            let rem_days = ret_days - cur_days;
            let ret_str = format_date_int_es(mi.return_date_int);
            let inj_name = ea_injury_type_name(mi.injury_type as i64);

            if rem_days > 0 {
                // Priorizar la lesión activa con fecha de alta más lejana
                let entry = ea_active_by_pid
                    .entry(mi.player_id)
                    .or_insert((mi.injury_type as i64, rem_days, ret_str.clone()));
                if rem_days > entry.1 {
                    *entry = (mi.injury_type as i64, rem_days, ret_str);
                }
            } else if mi.return_date_int >= season_start_int {
                // Historial real de lesiones de EA ya recuperadas esta temporada
                let already_saved = all_history.iter().any(|h| {
                    h.ea_player_id == mi.player_id && h.expected_return_date == ret_str
                });
                if !already_saved {
                    let est_dur = match mi.severity_raw {
                        3 => 28,
                        2 => 7,
                        _ => 4,
                    };
                    let start_str =
                        crate::engine::inbox::add_days_dd_mm_yyyy(&ret_str, -est_dur);
                    let sev = if est_dur <= 5 {
                        "mild"
                    } else if est_dur <= 25 {
                        "moderate"
                    } else {
                        "severe"
                    };
                    let _ = conn.execute(
                        "INSERT OR IGNORE INTO player_injuries (
                            ea_player_id, player_name, injury_name, severity, cause,
                            start_date, expected_return_date, duration_days, status, resolved_date,
                            injury_zone, fitness_impact, fitness_restored, is_infiltrated, infiltrated_on_date
                         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'recovered', ?7, 'other', 0, 1, 0, '')",
                        rusqlite::params![
                            mi.player_id,
                            pname,
                            inj_name,
                            sev,
                            "Motor EA FC 25 (partido / entrenamiento)",
                            start_str,
                            ret_str,
                            est_dur,
                        ],
                    );
                }
            }
        }
    }

    for p in &squad {
        let mem_hit = ea_active_by_pid.get(&p.playerid).cloned();
        if (!p.game_injured && mem_hit.is_none()) || active_pids.contains(&p.playerid) {
            continue;
        }
        let (inj_type, duration_days, expected_return_date) = if let Some((t, rem, ret_s)) = mem_hit
        {
            (Some(t), rem.clamp(1, 365), ret_s)
        } else {
            let d = p.game_recovery_days.unwrap_or(14).clamp(2, 365);
            (
                p.game_injury_type,
                d,
                crate::engine::inbox::add_days_dd_mm_yyyy(&in_game_date, d),
            )
        };
        let recently_healed_ea = all_history.iter().any(|inj| {
            inj.ea_player_id == p.playerid
                && inj.status != "active"
                && inj.cause.contains("Motor EA FC 25")
                && (inj.expected_return_date == expected_return_date
                    || crate::engine::inbox::days_between_dd_mm_yyyy(&inj.start_date, &in_game_date)
                        .map(|d| d >= 0 && d <= inj.duration_days.max(1))
                        .unwrap_or(false))
        });
        if recently_healed_ea {
            continue;
        }
        let (severity, sev_label, fitness_impact) = if duration_days <= 5 {
            ("mild", "Leve", 42_i64)
        } else if duration_days <= 25 {
            ("moderate", "Moderada", 20_i64)
        } else {
            ("severe", "Grave", 5_i64)
        };
        let pname = p
            .name
            .clone()
            .unwrap_or_else(|| format!("Jugador #{}", p.playerid));
        let inj_name = ea_injury_type_name(inj_type.unwrap_or(0));
        conn.execute(
            "INSERT OR IGNORE INTO player_injuries (
                ea_player_id, player_name, injury_name, severity, cause,
                start_date, expected_return_date, duration_days, status, resolved_date,
                injury_zone, fitness_impact, fitness_restored, is_infiltrated, infiltrated_on_date
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'active', '', 'other', ?9, 0, 0, '')",
            rusqlite::params![
                p.playerid,
                pname,
                inj_name,
                severity,
                "Motor EA FC 25 (partido / entrenamiento)",
                in_game_date,
                expected_return_date,
                duration_days,
                fitness_impact,
            ],
        )?;
        let inserted_injury_id = conn.last_insert_rowid();
        active_pids.push(p.playerid);
        newly_injured_ids.push(p.playerid);
        crate::logger::info(
            "injuries",
            format!("Lesión real EA detectada: {pname} — {inj_name} ({duration_days}d, alta {expected_return_date})"),
        );

        let subject = format!(
            "Parte médico (EA FC 25 · {sev_label}): {pname} ({duration_days} días)"
        );
        let body = format!(
            "{pname} ha sufrido una lesión en EA FC 25 durante un partido o entrenamiento. Tiempo estimado de baja según el juego: {duration_days} días (alta prevista el {expected_return_date})."
        );
        let payload_json = serde_json::json!({
            "injury_id": inserted_injury_id,
            "severity": severity,
            "duration_days": duration_days,
            "expected_return_date": expected_return_date,
            "allows_infiltration": severity != "severe",
            "fitness_impact": fitness_impact,
            "source": "eafc25",
        })
        .to_string();
        let req_action: i64 = if severity != "severe" { 1 } else { 0 };
        let _ = conn.execute(
            "INSERT INTO inbox_messages (
                in_game_date, category, sender_name, sender_team_id,
                ea_player_id, player_name, subject, body, payload_json, status, requires_action
             ) VALUES (?1, 'injury_report', 'Servicios Médicos', NULL, ?2, ?3, ?4, ?5, ?6, 'unread', ?7)",
            rusqlite::params![
                in_game_date,
                p.playerid,
                pname,
                subject,
                body,
                payload_json,
                req_action,
            ],
        );
    }

    // 2) Simular nuevas lesiones si toca por día/partido o petición manual
    if roll_new && !squad.is_empty() {
        let fatigue_mult: f64 = queries::get_career_rules(conn)
            .map(|rules| rules.fatigue_multiplier)
            .unwrap_or(1.0);

        // Exposición real: días y partidos desde la última evaluación.
        let last_eval = meta_get(conn, "last_injury_eval_date");
        let days_elapsed = last_eval
            .as_deref()
            .and_then(|prev| crate::engine::inbox::days_between_dd_mm_yyyy(prev, &in_game_date))
            .unwrap_or(1)
            .clamp(1, 120);
        let matches_elapsed: Option<i64> = last_eval.as_deref().map(|prev| {
            let prev_int = crate::engine::news::date_int_from_es(prev);
            let today_int = crate::engine::news::date_int_from_es(&in_game_date);
            conn.query_row(
                "SELECT COUNT(*) FROM played_matches WHERE match_date_int > ?1 AND match_date_int <= ?2",
                rusqlite::params![prev_int, today_int],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
        });
        let seed = crate::engine::rng::career_date_seed(
            &career_seed(conn).to_string(),
            &in_game_date,
            0x1A5EED ^ if guarantee_one {
                meta_get(conn, "manual_injury_tick")
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(0)
                    .wrapping_mul(0x9E37_79B9)
            } else {
                0
            },
        );
        if guarantee_one {
            let tick = meta_get(conn, "manual_injury_tick")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0)
                + 1;
            meta_set(conn, "manual_injury_tick", &tick.to_string());
        }

        let generated = crate::engine::injuries::simulate_realistic_injuries(
            &squad,
            &active_pids,
            &all_history,
            &in_game_date,
            fatigue_mult,
            seed,
            guarantee_one,
            days_elapsed,
            matches_elapsed,
        );
        meta_set(conn, "last_injury_eval_date", &in_game_date);

        for g in generated {
            conn.execute(
                "INSERT OR IGNORE INTO player_injuries (
                    ea_player_id, player_name, injury_name, severity, cause,
                    start_date, expected_return_date, duration_days, status, resolved_date,
                    injury_zone, fitness_impact, fitness_restored, is_infiltrated, infiltrated_on_date
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'active', '', ?9, ?10, 0, 0, '')",
                rusqlite::params![
                    g.ea_player_id,
                    g.player_name,
                    g.injury_name,
                    g.severity,
                    g.cause,
                    g.start_date,
                    g.expected_return_date,
                    g.duration_days,
                    g.injury_zone,
                    g.fitness_impact,
                ],
            )?;
            let inserted_injury_id = conn.last_insert_rowid();
            newly_injured_ids.push(g.ea_player_id);

            let sev_label = match g.severity.as_str() {
                "knock" => "Tocado",
                "mild" => "Leve",
                "moderate" => "Moderada",
                _ => "Grave",
            };
            let allows_infiltration = g.severity != "severe";
            let subject = format!(
                "Parte médico ({sev_label}): {} ({} días)",
                g.player_name, g.duration_days
            );
            let body = if g.severity == "knock" {
                format!(
                    "{} arrastra '{}'. Causa: {}. Queda tocado (~{}% de forma física) durante {} días (alta prevista el {}). Si tienes un partido importante puedes infiltrarlo para que juegue al 100%, aunque su recuperación se alargará tras el encuentro.",
                    g.player_name, g.injury_name, g.cause, g.fitness_impact, g.duration_days, g.expected_return_date
                )
            } else if allows_infiltration {
                format!(
                    "{} sufre '{}'. Causa probable: {}. Tiempo estimado de baja: {} días (regreso previsto el {}). En caso de necesidad urgente puedes aplicar infiltración para el próximo partido, asumiendo más días de recuperación posterior.",
                    g.player_name, g.injury_name, g.cause, g.duration_days, g.expected_return_date
                )
            } else {
                format!(
                    "{} sufre '{}'. Causa probable: {}. Tiempo estimado de baja: {} días (regreso previsto el {}). Requiere reposo médico completo.",
                    g.player_name, g.injury_name, g.cause, g.duration_days, g.expected_return_date
                )
            };
            conn.execute(
                "INSERT INTO inbox_messages (
                    in_game_date, category, sender_name, sender_team_id,
                    ea_player_id, player_name, subject, body, payload_json, status, requires_action
                 ) VALUES (?1, 'injury_report', 'Servicios Médicos', NULL, ?2, ?3, ?4, ?5, ?6, 'unread', ?7)",
                rusqlite::params![
                    in_game_date,
                    g.ea_player_id,
                    g.player_name,
                    subject,
                    body,
                    serde_json::json!({
                        "injury_id": inserted_injury_id,
                        "duration_days": g.duration_days,
                        "severity": g.severity,
                        "expected_return_date": g.expected_return_date,
                        "injury_zone": g.injury_zone,
                        "fitness_impact": g.fitness_impact,
                        "allows_infiltration": allows_infiltration,
                    })
                    .to_string(),
                    if allows_infiltration { 1 } else { 0 },
                ],
            )?;
        }
    }

    if !newly_injured_ids.is_empty() || !newly_recovered_ids.is_empty() {
        let season = season_label_from_date_str(&in_game_date);
        let active_g = active_gender_from_meta(conn);
        generate_news_backfill_inner(conn, &season, &in_game_date, "Mi Club", active_g);
    }
    let mut injuries = load_all_injuries_for_history(conn, Some(&in_game_date))?;
    let medical_profiles = build_medical_profiles(&injuries, &squad);
    if injuries.len() > 200 {
        injuries.truncate(200);
    }
    Ok(InjurySyncResponse {
        injuries,
        newly_injured_ids,
        newly_recovered_ids,
        medical_profiles,
    })
}

#[tauri::command]
pub fn heal_player_injury(
    state: State<'_, AppState>,
    injury_id: i64,
    in_game_date: String,
) -> Result<Vec<crate::engine::injuries::PlayerInjury>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    conn.execute(
        "UPDATE player_injuries SET status = 'recovered', resolved_date = ?1, fitness_restored = 0, is_infiltrated = 0 WHERE id = ?2 AND status = 'active'",
        rusqlite::params![in_game_date, injury_id],
    )?;
    let season = season_label_from_date_str(&in_game_date);
    let active_g = active_gender_from_meta(conn);
    generate_news_backfill_inner(conn, &season, &in_game_date, "Mi Club", active_g);
    query_injuries_inner(conn, Some(&in_game_date))
}

#[tauri::command]
pub fn infiltrate_player_injury(
    state: State<'_, AppState>,
    injury_id: i64,
    in_game_date: String,
) -> Result<RushRecoveryResponse, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;

    let (ea_pid, pname, severity, cause, cur_days, exp_ret, already_inf): (
        i64,
        String,
        String,
        String,
        i64,
        String,
        i64,
    ) = conn.query_row(
        "SELECT ea_player_id, player_name, severity, cause, duration_days, expected_return_date, COALESCE(is_infiltrated, 0)
         FROM player_injuries WHERE id = ?1 AND status = 'active'",
        [injury_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
    )?;

    if severity == "severe" {
        return Err(AppError::Message(
            "Una lesión grave requiere reposo obligatorio y no admite infiltración.".to_string(),
        ));
    }
    if already_inf != 0 {
        return Err(AppError::Message(format!(
            "{pname} ya tiene aplicada una infiltración para el próximo encuentro."
        )));
    }

    let extra_days: i64 = match severity.as_str() {
        "knock" => 4,
        "mild" => 7,
        _ => 11,
    };
    let new_duration = cur_days + extra_days;
    let new_return = crate::engine::inbox::add_days_dd_mm_yyyy(&exp_ret, extra_days);
    let new_cause = if cause.contains("infiltración") {
        cause
    } else {
        format!("{cause} · infiltración para partido")
    };

    conn.execute(
        "UPDATE player_injuries
         SET is_infiltrated = 1,
             infiltrated_on_date = ?1,
             duration_days = ?2,
             expected_return_date = ?3,
             cause = ?4,
             fitness_restored = 0
         WHERE id = ?5",
        rusqlite::params![in_game_date, new_duration, new_return, new_cause, injury_id],
    )?;

    let _ = conn.execute(
        "UPDATE inbox_messages
         SET status = 'accepted', requires_action = 0
         WHERE category = 'injury_report' AND ea_player_id = ?1 AND status IN ('unread', 'read')",
        [ea_pid],
    );

    let injuries = query_injuries_inner(conn, Some(&in_game_date))?;
    Ok(RushRecoveryResponse {
        outcome: "infiltrated".to_string(),
        message: format!(
            "{pname} jugará el próximo partido al 100% mediante infiltración. Después su recuperación se alargará +{extra_days} días (alta prevista: {new_return})."
        ),
        injuries,
    })
}

#[tauri::command]
pub fn rush_player_recovery(
    state: State<'_, AppState>,
    injury_id: i64,
    in_game_date: String,
) -> Result<RushRecoveryResponse, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;

    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(5);

    let (ea_pid, pname, inj_name, cur_days, exp_ret, severity): (i64, String, String, i64, String, String) = conn.query_row(
        "SELECT ea_player_id, player_name, injury_name, duration_days, expected_return_date, severity FROM player_injuries WHERE id = ?1 AND status = 'active'",
        [injury_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
    )?;
    if severity == "severe" {
        return Err(AppError::Message(
            "Una lesión grave no admite forzar la recuperación.".to_string(),
        ));
    }

    // 35% de riesgo de recaída si se fuerza con infiltración
    let is_relapse = (seed % 100) < 35;
    if is_relapse {
        let extra = 10 + (seed % 9) as i64;
        let rem = crate::engine::inbox::days_between_dd_mm_yyyy(&in_game_date, &exp_ret)
            .unwrap_or(cur_days)
            .max(1);
        let new_days = rem + extra;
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
        let injuries = query_injuries_inner(conn, Some(&in_game_date))?;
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
        "UPDATE player_injuries SET status = 'rushed', resolved_date = ?1, fitness_restored = 1 WHERE id = ?2",
        rusqlite::params![in_game_date, injury_id],
    )?;
    let injuries = query_injuries_inner(conn, Some(&in_game_date))?;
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

    #[cfg(target_os = "windows")]
    {
        // Launcher.exe de Live Editor suele requerir elevación (UAC).
        // Si `spawn()` directo falla con ERROR_ELEVATION_REQUIRED (740), usamos `Start-Process -Verb RunAs`.
        if let Err(err) = std::process::Command::new(&launcher)
            .current_dir(&le_dir)
            .spawn()
        {
            if err.raw_os_error() == Some(740) {
                let exe_esc = launcher.to_string_lossy().replace('\'', "''");
                let dir_esc = le_dir.to_string_lossy().replace('\'', "''");
                let ps_cmd = format!(
                    "Start-Process -FilePath '{exe_esc}' -WorkingDirectory '{dir_esc}' -Verb RunAs"
                );
                let status = std::process::Command::new("powershell")
                    .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_cmd])
                    .spawn()?;
                drop(status);
            } else {
                return Err(err.into());
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::Command::new(&launcher)
            .current_dir(&le_dir)
            .spawn()?;
    }

    Ok(format!(
        "Lanzando EA FC 25 con Live Editor desde '{}'.",
        le_dir.display()
    ))
}

fn find_fifa_mod_manager_exe() -> Option<PathBuf> {
    let mut roots = vec![
        PathBuf::from(r"F:\Programas"),
        PathBuf::from(r"E:\Programas"),
        PathBuf::from(r"C:\Program Files"),
        PathBuf::from(r"C:\Program Files (x86)"),
        PathBuf::from(r"C:\"),
        PathBuf::from(r"D:\"),
    ];
    if let Ok(up) = std::env::var("USERPROFILE") {
        roots.push(PathBuf::from(up).join("Downloads"));
    }
    fn walk_limited(dir: &std::path::Path, depth: usize) -> Option<PathBuf> {
        let entries = std::fs::read_dir(dir).ok()?;
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    let lower = name.to_ascii_lowercase();
                    if lower.contains("fifa mod manager") && lower.ends_with(".exe") {
                        return Some(p);
                    }
                }
            } else if depth > 0 && p.is_dir() {
                if let Some(dname) = p.file_name().and_then(|n| n.to_str()) {
                    let dl = dname.to_ascii_lowercase();
                    if depth == 0 || dl.contains("fifa") || dl.contains("mod") || dl.contains("program") {
                        if let Some(hit) = walk_limited(&p, depth - 1) {
                            return Some(hit);
                        }
                    }
                }
            }
        }
        None
    }
    for root in roots {
        if root.exists() {
            if let Some(hit) = walk_limited(&root, 2) {
                return Some(hit);
            }
        }
    }
    None
}

#[tauri::command]
pub fn launch_fifa_mod_manager(exe_path: Option<String>) -> Result<String, AppError> {
    let exe = match exe_path
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        Some(p) => PathBuf::from(p),
        None => find_fifa_mod_manager_exe().ok_or_else(|| {
            AppError::Message(
                "No se detectó FIFA Mod Manager.exe en el equipo.".to_string(),
            )
        })?,
    };
    if !exe.exists() {
        return Err(AppError::Message(format!(
            "No se encontró FIFA Mod Manager en '{}'.",
            exe.display()
        )));
    }
    let work_dir = exe
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    #[cfg(target_os = "windows")]
    {
        if let Err(err) = std::process::Command::new(&exe)
            .current_dir(&work_dir)
            .spawn()
        {
            if err.raw_os_error() == Some(740) {
                let exe_esc = exe.to_string_lossy().replace('\'', "''");
                let dir_esc = work_dir.to_string_lossy().replace('\'', "''");
                let ps_cmd = format!(
                    "Start-Process -FilePath '{exe_esc}' -WorkingDirectory '{dir_esc}' -Verb RunAs"
                );
                let status = std::process::Command::new("powershell")
                    .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_cmd])
                    .spawn()?;
                drop(status);
            } else {
                return Err(err.into());
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::Command::new(&exe)
            .current_dir(&work_dir)
            .spawn()?;
    }
    Ok(format!("Lanzando FIFA Mod Manager desde '{}'.", exe.display()))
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

struct RawSeasonStatInput {
    ea_player_id: i64,
    player_name: String,
    ea_team_id: i64,
    team_name: String,
    ovr: Option<i64>,
    apps: i64,
    minutes_played: i64,
    goals: i64,
    assists: i64,
    xg: f64,
    avg_rating: f64,
    yellow_cards: i64,
    red_cards: i64,
    clean_sheets: i64,
    xg_estimated: bool,
    minutes_estimated: bool,
}

fn upsert_club_scoped_season_stat(
    tx: &rusqlite::Transaction<'_>,
    season_label: &str,
    in_game_date: Option<&str>,
    raw: &RawSeasonStatInput,
) -> Result<bool, AppError> {
    if raw.ea_player_id <= 0 || raw.ea_team_id <= 0 {
        return Ok(false);
    }

    // Comprobar si hay un movimiento en esta temporada hacia ea_team_id cuyas stats previas no se han congelado aún
    let pending_mov: Option<(i64, i64, String, String)> = tx
        .query_row(
            "SELECT id, from_team_id, from_team_name, in_game_date
             FROM player_movements
             WHERE season_label = ?1
               AND ea_player_id = ?2
               AND to_team_id = ?3
               AND stats_attributed = 0
               AND from_team_id IS NOT NULL
               AND from_team_id > 0
               AND from_team_id NOT IN (111592, 131368)
             ORDER BY id DESC
             LIMIT 1",
            rusqlite::params![season_label, raw.ea_player_id, raw.ea_team_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .ok();

    if let Some((mov_id, from_tid, from_tname, mov_date)) = pending_mov {
        let has_from_apps: i64 = tx
            .query_row(
                "SELECT COALESCE(apps, 0) FROM player_season_history
                 WHERE season_label = ?1 AND ea_player_id = ?2 AND ea_team_id = ?3 LIMIT 1",
                rusqlite::params![season_label, raw.ea_player_id, from_tid],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let same_day_transfer = match in_game_date {
            Some(d) if !d.trim().is_empty() && !mov_date.trim().is_empty() => {
                d.trim() == mov_date.trim()
            }
            _ => false,
        };

        if has_from_apps == 0 && raw.apps > 0 && same_day_transfer {
            // El fichaje ocurrió en la fecha actual: las estadísticas acumuladas de EA pertenecen al club anterior
            let _ = tx.execute(
                "INSERT INTO player_season_history (
                    season_label, ea_player_id, player_name, ea_team_id, team_name,
                    ovr, apps, minutes_played, goals, assists, xg, avg_rating,
                    yellow_cards, red_cards, clean_sheets, xg_estimated, minutes_estimated
                 ) VALUES (
                    ?1, ?2, ?3, ?4, ?5,
                    COALESCE(?6, (SELECT ovr FROM players WHERE ea_player_id = ?2 LIMIT 1), 0),
                    ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17
                 )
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
                rusqlite::params![
                    season_label,
                    raw.ea_player_id,
                    raw.player_name,
                    from_tid,
                    from_tname,
                    raw.ovr,
                    raw.apps,
                    raw.minutes_played,
                    raw.goals,
                    raw.assists,
                    raw.xg,
                    raw.avg_rating,
                    raw.yellow_cards,
                    raw.red_cards,
                    raw.clean_sheets,
                    if raw.xg_estimated { 1 } else { 0 },
                    if raw.minutes_estimated { 1 } else { 0 },
                ],
            );
            let _ = tx.execute(
                "DELETE FROM player_season_history
                 WHERE season_label = ?1 AND ea_player_id = ?2 AND ea_team_id = ?3",
                rusqlite::params![season_label, raw.ea_player_id, raw.ea_team_id],
            );
        }

        let _ = tx.execute(
            "UPDATE player_movements SET stats_attributed = 1 WHERE id = ?1",
            [mov_id],
        );
    }

    let is_nt_row = is_national_team_ea_id(tx, raw.ea_team_id);

    // Restar estadísticas ya registradas en otros clubes dentro de la misma temporada (sin mezclar clubes con selecciones)
    let (prev_apps, prev_mins, prev_goals, prev_assists, prev_xg, prev_rating_weighted, prev_yc, prev_rc, prev_cs): (
        i64,
        i64,
        i64,
        i64,
        f64,
        f64,
        i64,
        i64,
        i64,
    ) = if is_nt_row {
        (0, 0, 0, 0, 0.0, 0.0, 0, 0, 0)
    } else {
        tx.query_row(
            "SELECT
                COALESCE(SUM(apps), 0),
                COALESCE(SUM(minutes_played), 0),
                COALESCE(SUM(goals), 0),
                COALESCE(SUM(assists), 0),
                COALESCE(SUM(xg), 0.0),
                COALESCE(SUM(avg_rating * apps), 0.0),
                COALESCE(SUM(yellow_cards), 0),
                COALESCE(SUM(red_cards), 0),
                COALESCE(SUM(clean_sheets), 0)
             FROM player_season_history
             WHERE season_label = ?1
               AND ea_player_id = ?2
               AND ea_team_id != ?3
               AND apps > 0
               AND ea_team_id NOT IN (SELECT ea_team_id FROM teams WHERE is_national_team = 1)",
            rusqlite::params![season_label, raw.ea_player_id, raw.ea_team_id],
            |r| {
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
            },
        )
        .unwrap_or((0, 0, 0, 0, 0.0, 0.0, 0, 0, 0))
    };

    let net_apps = (raw.apps - prev_apps).max(0);
    if net_apps <= 0 {
        // Un snapshot con apps ausente/0 no prueba que no haya jugado: no borrar histórico.
        return Ok(false);
    }

    let net_mins = {
        let m = (raw.minutes_played - prev_mins).max(0);
        if m > 0 { m } else { crate::engine::valuation::estimate_minutes(net_apps) }
    };
    let net_goals = (raw.goals - prev_goals).max(0);
    let net_assists = (raw.assists - prev_assists).max(0);
    let net_xg = (raw.xg - prev_xg).max(0.0);
    let net_yc = (raw.yellow_cards - prev_yc).max(0);
    let net_rc = (raw.red_cards - prev_rc).max(0);
    let net_cs = (raw.clean_sheets - prev_cs).max(0);
    let net_avg_rating = if prev_apps > 0 && raw.avg_rating > 0.0 {
        let total_weighted = raw.avg_rating * (raw.apps as f64);
        ((total_weighted - prev_rating_weighted) / (net_apps as f64)).max(0.0)
    } else {
        raw.avg_rating
    };

    tx.execute(
        "INSERT INTO player_season_history (
            season_label, ea_player_id, player_name, ea_team_id, team_name,
            ovr, apps, minutes_played, goals, assists, xg, avg_rating,
            yellow_cards, red_cards, clean_sheets, xg_estimated, minutes_estimated
         ) VALUES (
            ?1, ?2, ?3, ?4, ?5,
            COALESCE(?6, (SELECT ovr FROM players WHERE ea_player_id = ?2 LIMIT 1), 0),
            ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17
         )
         ON CONFLICT(season_label, ea_player_id, ea_team_id) DO UPDATE SET
            player_name = excluded.player_name,
            team_name = excluded.team_name,
            xg_estimated = CASE WHEN excluded.xg_estimated = 0 THEN 0 ELSE player_season_history.xg_estimated END,
            minutes_estimated = CASE WHEN excluded.minutes_estimated = 0 THEN 0 ELSE player_season_history.minutes_estimated END,
            ovr = CASE WHEN excluded.ovr > 0 THEN excluded.ovr ELSE player_season_history.ovr END,
            apps = MAX(player_season_history.apps, excluded.apps),
            minutes_played = CASE
                WHEN excluded.minutes_played > 0 AND excluded.apps >= player_season_history.apps
                    THEN excluded.minutes_played
                ELSE MAX(player_season_history.minutes_played, excluded.minutes_played)
            END,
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
            raw.ea_player_id,
            raw.player_name,
            raw.ea_team_id,
            raw.team_name,
            raw.ovr,
            net_apps,
            net_mins,
            net_goals,
            net_assists,
            net_xg,
            net_avg_rating,
            net_yc,
            net_rc,
            net_cs,
            if raw.xg_estimated { 1 } else { 0 },
            if raw.minutes_estimated { 1 } else { 0 },
        ],
    )?;
    Ok(true)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct PriorClubSeasonStat {
    pub ea_player_id: i64,
    pub apps: i64,
    pub minutes_played: i64,
    pub goals: i64,
    pub assists: i64,
    pub xg: f64,
    pub avg_rating_weighted: f64,
    pub yellow_cards: i64,
    pub red_cards: i64,
    pub clean_sheets: i64,
    pub team_names: String,
}

#[tauri::command]
pub fn list_prior_club_season_stats(
    state: State<'_, AppState>,
    season_label: String,
    current_ea_team_id: i64,
) -> Result<Vec<PriorClubSeasonStat>, AppError> {
    validate_season_label(&season_label)?;
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let mut stmt = conn.prepare(
        "SELECT
            ea_player_id,
            COALESCE(SUM(apps), 0),
            COALESCE(SUM(minutes_played), 0),
            COALESCE(SUM(goals), 0),
            COALESCE(SUM(assists), 0),
            COALESCE(SUM(xg), 0.0),
            COALESCE(SUM(avg_rating * apps), 0.0),
            COALESCE(SUM(yellow_cards), 0),
            COALESCE(SUM(red_cards), 0),
            COALESCE(SUM(clean_sheets), 0),
            COALESCE(GROUP_CONCAT(DISTINCT team_name), '')
         FROM player_season_history
         WHERE season_label = ?1 AND ea_team_id != ?2 AND apps > 0
         GROUP BY ea_player_id",
    )?;
    let rows = stmt.query_map(rusqlite::params![season_label, current_ea_team_id], |r| {
        Ok(PriorClubSeasonStat {
            ea_player_id: r.get(0)?,
            apps: r.get(1)?,
            minutes_played: r.get(2)?,
            goals: r.get(3)?,
            assists: r.get(4)?,
            xg: r.get(5)?,
            avg_rating_weighted: r.get(6)?,
            yellow_cards: r.get(7)?,
            red_cards: r.get(8)?,
            clean_sheets: r.get(9)?,
            team_names: r.get(10)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}


#[tauri::command]
pub async fn save_player_season_snapshot(
    state: State<'_, AppState>,
    squad: Vec<bridge::LiveSquadPlayer>,
    season_label: String,
    ea_team_id: i64,
    team_name: String,
    in_game_date: Option<String>,
) -> Result<usize, AppError> {
    let _perf = crate::logger::PerfGuard::new("cmd", "save_player_season_snapshot");
    validate_season_label(&season_label)?;
    let mut guard = lock_db(&state)?;
    let conn = guard.as_mut().ok_or(AppError::NoCareerOpen)?;

    let tx = conn.transaction()?;
    let mut count = 0_usize;
    {
        let mut stmt_mm = tx.prepare(
            "INSERT INTO player_match_minutes (season_label, ea_player_id, match_date_int, minsplayed, rating, position_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(season_label, ea_player_id, match_date_int) DO UPDATE SET
                minsplayed = MAX(player_match_minutes.minsplayed, excluded.minsplayed),
                rating = COALESCE(excluded.rating, player_match_minutes.rating),
                position_id = COALESCE(excluded.position_id, player_match_minutes.position_id)",
        )?;
        for p in &squad {
            for m in &p.match_minutes {
                if m.date_int > 0 && m.mins > 0 {
                    let _ = stmt_mm.execute(rusqlite::params![
                        season_label,
                        p.playerid,
                        m.date_int,
                        m.mins,
                        m.rating,
                        m.position,
                    ]);
                }
            }
        }
    }

    for p in &squad {
        let apps = p.apps.unwrap_or(0);
        if apps <= 0 {
            let _ = tx.execute(
                "DELETE FROM player_season_history
                 WHERE season_label = ?1 AND ea_player_id = ?2 AND ea_team_id = ?3",
                rusqlite::params![season_label, p.playerid, ea_team_id],
            );
            continue;
        }
        let pname = p
            .name
            .clone()
            .unwrap_or_else(|| format!("Jugador #{}", p.playerid));

        let (rec_count, rec_mins): (i64, i64) = tx
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(minsplayed), 0)
                 FROM player_match_minutes
                 WHERE season_label = ?1 AND ea_player_id = ?2",
                rusqlite::params![season_label, p.playerid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap_or((0, 0));

        // Constante única de minutos estimados (valuation::estimate_minutes).
        let minutes_estimated = p.minutes_played.filter(|&m| m > 0).is_none()
            && !(rec_count >= apps && rec_mins > 0);
        let mins = match p.minutes_played.filter(|&m| m > 0) {
            Some(real_m) => {
                if rec_count >= apps && rec_mins > real_m {
                    rec_mins
                } else {
                    real_m
                }
            }
            None => {
                if rec_count >= apps && rec_mins > 0 {
                    rec_mins
                } else if rec_count > 0 && rec_mins > 0 {
                    let avg = (rec_mins as f64) / (rec_count as f64);
                    rec_mins + ((avg * ((apps - rec_count) as f64)).round() as i64)
                } else {
                    crate::engine::valuation::estimate_minutes(apps)
                }
            }
        };
        let goals = p.goals.unwrap_or(0);
        let assists = p.assists.unwrap_or(0);
        // xG inventado NO se persiste como real: 0 + marca estimada.
        let xg_estimated = p.xg.is_none();
        let xg = p.xg.unwrap_or(0.0);
        let raw = RawSeasonStatInput {
            ea_player_id: p.playerid,
            player_name: pname,
            ea_team_id,
            team_name: team_name.clone(),
            ovr: p.ovr,
            apps,
            minutes_played: mins,
            goals,
            assists,
            xg,
            avg_rating: p.avg_rating.unwrap_or(0.0),
            yellow_cards: p.yellow_cards.unwrap_or(0),
            red_cards: p.red_cards.unwrap_or(0),
            clean_sheets: p.clean_sheets.unwrap_or(0),
            xg_estimated,
            minutes_estimated,
        };
        if upsert_club_scoped_season_stat(&tx, &season_label, in_game_date.as_deref(), &raw)? {
            count += 1;
        }
    }
    tx.commit()?;
    Ok(count)
}

#[tauri::command]
pub fn get_player_season_history(
    state: State<'_, AppState>,
    ea_player_id: i64,
) -> Result<Vec<PlayerSeasonHistoryRow>, AppError> {
    let guard = lock_db(&state)?;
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
    let mut list: Vec<PlayerSeasonHistoryRow> =
        rows.collect::<Result<Vec<_>, _>>()?;

    // Completar con clubes previos registrados en player_movements o club_transfer_history
    let mut mov_stmt = conn.prepare(
        "SELECT season_label, player_name, from_team_id, from_team_name
         FROM player_movements
         WHERE ea_player_id = ?1 AND from_team_id IS NOT NULL AND from_team_id > 0 AND from_team_name != ''
         UNION
         SELECT season_label, player_name, from_team_id, from_team_name
         FROM club_transfer_history
         WHERE ea_player_id = ?1 AND from_team_id IS NOT NULL AND from_team_id > 0 AND from_team_name != ''",
    )?;
    if let Ok(mov_rows) = mov_stmt.query_map([ea_player_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
        ))
    }) {
        let ovr: i64 = conn
            .query_row(
                "SELECT ovr FROM players WHERE ea_player_id = ?1 LIMIT 1",
                [ea_player_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let mut neg_id = -100_i64;
        for (sl, pname, ftid, fname) in mov_rows.flatten() {
            if fname.eq_ignore_ascii_case("Agente libre") {
                continue;
            }
            let already_has_club = list.iter().any(|x| x.ea_team_id == ftid);
            if !already_has_club {
                let prev_sl = previous_season_label(&sl);
                list.push(PlayerSeasonHistoryRow {
                    id: neg_id,
                    season_label: prev_sl,
                    ea_player_id,
                    player_name: pname,
                    ea_team_id: ftid,
                    team_name: fname,
                    ovr,
                    apps: 0,
                    minutes_played: 0,
                    goals: 0,
                    assists: 0,
                    xg: 0.0,
                    avg_rating: 0.0,
                    yellow_cards: 0,
                    red_cards: 0,
                    clean_sheets: 0,
                });
                neg_id -= 1;
            }
        }
    }

    list.sort_by(|a, b| b.season_label.cmp(&a.season_label).then_with(|| b.id.cmp(&a.id)));
    Ok(list)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct PlayerCompetitionStatRow {
    pub id: i64,
    pub season_label: String,
    pub ea_player_id: i64,
    pub player_name: String,
    pub ea_team_id: i64,
    pub team_name: String,
    pub ea_league_id: i64,
    pub league_name: String,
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

#[tauri::command]
pub fn get_player_competition_stats(
    state: State<'_, AppState>,
    ea_player_id: i64,
) -> Result<Vec<PlayerCompetitionStatRow>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let mut stmt = conn.prepare(
        "SELECT id, season_label, ea_player_id, player_name, ea_team_id, team_name,
                ea_league_id, league_name, apps, minutes_played, goals, assists, xg,
                avg_rating, yellow_cards, red_cards, clean_sheets
         FROM player_competition_stats
         WHERE ea_player_id = ?1
         ORDER BY season_label DESC, apps DESC, goals DESC",
    )?;
    let rows = stmt.query_map([ea_player_id], |r| {
        Ok(PlayerCompetitionStatRow {
            id: r.get(0)?,
            season_label: r.get(1)?,
            ea_player_id: r.get(2)?,
            player_name: r.get(3)?,
            ea_team_id: r.get(4)?,
            team_name: r.get(5)?,
            ea_league_id: r.get(6)?,
            league_name: r.get(7)?,
            apps: r.get(8)?,
            minutes_played: r.get(9)?,
            goals: r.get(10)?,
            assists: r.get(11)?,
            xg: r.get(12)?,
            avg_rating: r.get(13)?,
            yellow_cards: r.get(14)?,
            red_cards: r.get(15)?,
            clean_sheets: r.get(16)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct PlayerMovementRow {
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
    pub contract_years: i64,
    pub loan_months: i64,
    pub buy_option_type: String,
    pub buy_option_fee: i64,
    pub sell_on_pct: i64,
    pub movement_type: String,
    pub notes: String,
}

#[derive(Debug, Clone, Default)]
struct MovementDetails {
    wage: i64,
    contract_years: i64,
    loan_months: i64,
    buy_option_type: String,
    buy_option_fee: i64,
    sell_on_pct: i64,
    notes: String,
}

#[allow(clippy::too_many_arguments)]
fn record_player_movement_inner(
    conn: &rusqlite::Connection,
    season_label: &str,
    in_game_date: &str,
    ea_player_id: i64,
    player_name: &str,
    from_team_id: Option<i64>,
    from_team_name: &str,
    to_team_id: Option<i64>,
    to_team_name: &str,
    fee: i64,
    movement_type: &str,
    details: MovementDetails,
) {
    if from_team_id == to_team_id && from_team_id.is_some() {
        return;
    }
    let opt_type = if details.buy_option_type.is_empty() {
        "none".to_string()
    } else {
        details.buy_option_type
    };
    let existing_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM player_movements
             WHERE season_label = ?1
               AND ea_player_id = ?2
               AND COALESCE(from_team_id, -1) = COALESCE(?3, -1)
               AND COALESCE(to_team_id, -1) = COALESCE(?4, -1)
             LIMIT 1",
            rusqlite::params![season_label, ea_player_id, from_team_id, to_team_id],
            |r| r.get(0),
        )
        .ok();
    if let Some(id) = existing_id {
        if fee > 0
            || details.wage > 0
            || details.loan_months > 0
            || details.buy_option_fee > 0
            || details.sell_on_pct > 0
            || !details.notes.is_empty()
        {
            let _ = conn.execute(
                "UPDATE player_movements
                 SET in_game_date = CASE WHEN ?1 != '' THEN ?1 ELSE in_game_date END,
                     fee = CASE WHEN ?2 > 0 THEN ?2 ELSE fee END,
                     wage = CASE WHEN ?3 > 0 THEN ?3 ELSE wage END,
                     contract_years = CASE WHEN ?4 > 0 THEN ?4 ELSE contract_years END,
                     loan_months = CASE WHEN ?5 > 0 THEN ?5 ELSE loan_months END,
                     buy_option_type = CASE WHEN ?6 != 'none' THEN ?6 ELSE buy_option_type END,
                     buy_option_fee = CASE WHEN ?7 > 0 THEN ?7 ELSE buy_option_fee END,
                     sell_on_pct = CASE WHEN ?8 > 0 THEN ?8 ELSE sell_on_pct END,
                     movement_type = CASE WHEN movement_type IN ('sync_detected', 'transfer') THEN ?9 ELSE movement_type END,
                     notes = CASE WHEN ?10 != '' THEN ?10 ELSE notes END
                 WHERE id = ?11",
                rusqlite::params![
                    in_game_date,
                    fee,
                    details.wage,
                    details.contract_years,
                    details.loan_months,
                    opt_type,
                    details.buy_option_fee,
                    details.sell_on_pct,
                    movement_type,
                    details.notes,
                    id,
                ],
            );
        }
    } else {
        let _ = conn.execute(
            "INSERT INTO player_movements (
                season_label, in_game_date, ea_player_id, player_name,
                from_team_id, from_team_name, to_team_id, to_team_name,
                fee, wage, contract_years, loan_months, buy_option_type, buy_option_fee, sell_on_pct,
                movement_type, notes
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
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
                details.wage,
                details.contract_years,
                details.loan_months,
                opt_type,
                details.buy_option_fee,
                details.sell_on_pct,
                movement_type,
                details.notes,
            ],
        );
    }
    ensure_previous_club_in_history(
        conn,
        season_label,
        ea_player_id,
        player_name,
        from_team_id,
        from_team_name,
    );
}

#[tauri::command]
pub fn list_player_movements(
    state: State<'_, AppState>,
    ea_player_id: Option<i64>,
) -> Result<Vec<PlayerMovementRow>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;

    let sql = if ea_player_id.is_some() {
        "SELECT id, season_label, in_game_date, ea_player_id, player_name,
                from_team_id, from_team_name, to_team_id, to_team_name,
                fee, wage, contract_years, loan_months, buy_option_type, buy_option_fee, sell_on_pct,
                movement_type, notes
         FROM player_movements
         WHERE ea_player_id = ?1
         ORDER BY season_label DESC, id DESC"
    } else {
        "SELECT id, season_label, in_game_date, ea_player_id, player_name,
                from_team_id, from_team_name, to_team_id, to_team_name,
                fee, wage, contract_years, loan_months, buy_option_type, buy_option_fee, sell_on_pct,
                movement_type, notes
         FROM player_movements
         ORDER BY season_label DESC, id DESC
         LIMIT 250"
    };
    let mut stmt = conn.prepare(sql)?;
    let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<PlayerMovementRow> {
        Ok(PlayerMovementRow {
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
            contract_years: r.get(11)?,
            loan_months: r.get(12)?,
            buy_option_type: r.get(13)?,
            buy_option_fee: r.get(14)?,
            sell_on_pct: r.get(15)?,
            movement_type: r.get(16)?,
            notes: r.get(17)?,
        })
    };
    if let Some(pid) = ea_player_id {
        let rows = stmt.query_map([pid], map_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    } else {
        let rows = stmt.query_map([], map_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }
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

#[allow(clippy::too_many_arguments)]
fn add_transfer_history_entry_inner(
    conn: &rusqlite::Connection,
    season_label: &str,
    in_game_date: &str,
    ea_player_id: i64,
    player_name: &str,
    from_team_id: Option<i64>,
    from_team_name: &str,
    to_team_id: Option<i64>,
    to_team_name: &str,
    fee: i64,
    wage: i64,
    transfer_type: &str,
    notes: &str,
    details: MovementDetails,
) -> Result<bool, AppError> {
    // Dedupe: reintento del mismo movimiento (misma temporada/jugador/origen/
    // destino/cifra/tipo en ±14 días) no duplica ni contamina totales.
    let duplicate: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM club_transfer_history
             WHERE season_label = ?1 AND ea_player_id = ?2
               AND COALESCE(from_team_id, -1) = COALESCE(?3, -1)
               AND COALESCE(to_team_id, -1) = COALESCE(?4, -1)
               AND fee = ?5 AND transfer_type = ?6",
            rusqlite::params![
                season_label,
                ea_player_id,
                from_team_id,
                to_team_id,
                fee,
                transfer_type
            ],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if duplicate > 0 {
        // Ventana corta: solo es duplicado si la fecha está cerca (o no consta).
        let existing_dates: Vec<String> = conn
            .prepare(
                "SELECT in_game_date FROM club_transfer_history
                 WHERE season_label = ?1 AND ea_player_id = ?2
                   AND COALESCE(from_team_id, -1) = COALESCE(?3, -1)
                   AND COALESCE(to_team_id, -1) = COALESCE(?4, -1)
                   AND fee = ?5 AND transfer_type = ?6",
            )
            .and_then(|mut stmt| {
                let rows = stmt.query_map(
                    rusqlite::params![
                        season_label,
                        ea_player_id,
                        from_team_id,
                        to_team_id,
                        fee,
                        transfer_type
                    ],
                    |r| r.get::<_, String>(0),
                )?;
                Ok(rows.flatten().collect::<Vec<_>>())
            })
            .unwrap_or_default();
        let near = existing_dates.iter().any(|d| {
            d.is_empty()
                || in_game_date.is_empty()
                || crate::engine::inbox::days_between_dd_mm_yyyy(d, in_game_date)
                    .map(|diff| diff.abs() <= 14)
                    .unwrap_or(true)
        });
        if near {
            return Ok(false);
        }
    }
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
    let history_id = conn.last_insert_rowid();
    record_player_movement_inner(
        conn,
        season_label,
        in_game_date,
        ea_player_id,
        player_name,
        from_team_id,
        from_team_name,
        to_team_id,
        to_team_name,
        fee,
        transfer_type,
        details,
    );
    sync_player_team_in_db(conn, ea_player_id, to_team_id, wage);
    if !in_game_date.is_empty() {
        insert_news_draft(
            conn,
            &crate::engine::news::transfer_news(
                season_label,
                in_game_date,
                ea_player_id,
                player_name,
                if from_team_name.is_empty() { "su club anterior" } else { from_team_name },
                if to_team_name.is_empty() { "Mi Club" } else { to_team_name },
                fee,
                transfer_type,
                Some(history_id),
            ),
        );
    }
    Ok(true)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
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
    contract_years: Option<i64>,
    loan_months: Option<i64>,
    buy_option_type: Option<String>,
    buy_option_fee: Option<i64>,
    sell_on_pct: Option<i64>,
) -> Result<(), AppError> {
    validate_season_label(&season_label)?;
    if ea_player_id <= 0 || fee < 0 || wage < 0 {
        return Err(AppError::Message("Datos de movimiento no válidos".to_string()));
    }
    if from_team_id.is_some() && from_team_id == to_team_id {
        return Err(AppError::Message(
            "El club de origen y destino no pueden ser el mismo".to_string(),
        ));
    }
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    add_transfer_history_entry_inner(
        conn,
        &season_label,
        &in_game_date,
        ea_player_id,
        &player_name,
        from_team_id,
        &from_team_name,
        to_team_id,
        &to_team_name,
        fee,
        wage,
        &transfer_type,
        &notes,
        MovementDetails {
            wage,
            contract_years: contract_years.unwrap_or(0),
            loan_months: loan_months.unwrap_or(0),
            buy_option_type: buy_option_type.unwrap_or_else(|| "none".to_string()),
            buy_option_fee: buy_option_fee.unwrap_or(0),
            sell_on_pct: sell_on_pct.unwrap_or(0),
            notes: notes.clone(),
        },
    )?;
    Ok(())
}

#[tauri::command]
pub fn list_transfer_history(
    state: State<'_, AppState>,
    season_label: Option<String>,
) -> Result<Vec<ClubTransferHistoryRow>, AppError> {
    let guard = lock_db(&state)?;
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

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PendingTransferRow {
    pub id: i64,
    pub season_label: String,
    pub agreed_date: String,
    pub effective_date: String,
    pub effective_date_int: i64,
    pub action: String,
    pub transfer_type: String,
    pub ea_player_id: i64,
    pub db_player_id: Option<i64>,
    pub player_name: String,
    pub from_team_id: Option<i64>,
    pub from_team_name: String,
    pub to_team_id: Option<i64>,
    pub to_team_name: String,
    pub fee: i64,
    pub signing_bonus: i64,
    pub wage: i64,
    pub contract_years: i64,
    pub release_clause: i64,
    pub loan_months: i64,
    pub buy_option_type: String,
    pub buy_option_fee: i64,
    pub sell_on_pct: i64,
    pub notes: String,
    pub status: String,
    pub executed_date: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct SchedulePendingTransferInput {
    pub season_label: String,
    pub agreed_date: String,
    pub effective_date: String,
    pub effective_date_int: i64,
    pub action: String,
    pub transfer_type: String,
    pub ea_player_id: i64,
    pub db_player_id: Option<i64>,
    pub player_name: String,
    pub from_team_id: Option<i64>,
    pub from_team_name: String,
    pub to_team_id: Option<i64>,
    pub to_team_name: String,
    pub fee: i64,
    pub signing_bonus: i64,
    pub wage: i64,
    pub contract_years: i64,
    pub release_clause: i64,
    pub loan_months: i64,
    pub buy_option_type: String,
    pub buy_option_fee: i64,
    pub sell_on_pct: i64,
    pub notes: String,
}

fn query_pending_transfers_inner(
    conn: &rusqlite::Connection,
) -> Result<Vec<PendingTransferRow>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT id, season_label, agreed_date, effective_date, effective_date_int,
                action, transfer_type, ea_player_id, db_player_id, player_name,
                from_team_id, from_team_name, to_team_id, to_team_name,
                fee, signing_bonus, wage, contract_years, release_clause, loan_months,
                buy_option_type, buy_option_fee, sell_on_pct, notes, status, executed_date
         FROM pending_transfers
         WHERE status = 'pending'
         ORDER BY effective_date_int ASC, id DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(PendingTransferRow {
            id: r.get(0)?,
            season_label: r.get(1)?,
            agreed_date: r.get(2)?,
            effective_date: r.get(3)?,
            effective_date_int: r.get(4)?,
            action: r.get(5)?,
            transfer_type: r.get(6)?,
            ea_player_id: r.get(7)?,
            db_player_id: r.get(8)?,
            player_name: r.get(9)?,
            from_team_id: r.get(10)?,
            from_team_name: r.get(11)?,
            to_team_id: r.get(12)?,
            to_team_name: r.get(13)?,
            fee: r.get(14)?,
            signing_bonus: r.get(15)?,
            wage: r.get(16)?,
            contract_years: r.get(17)?,
            release_clause: r.get(18)?,
            loan_months: r.get(19)?,
            buy_option_type: r.get(20)?,
            buy_option_fee: r.get(21)?,
            sell_on_pct: r.get(22)?,
            notes: r.get(23)?,
            status: r.get(24)?,
            executed_date: r.get(25)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}


fn schedule_pending_transfer_inner(
    conn: &rusqlite::Connection,
    input: &SchedulePendingTransferInput,
) -> Result<Vec<PendingTransferRow>, AppError> {
    validate_season_label(&input.season_label)?;
    if input.ea_player_id <= 0
        || input.fee < 0
        || input.signing_bonus < 0
        || input.wage < 0
        || input.buy_option_fee < 0
        || !(0..=50).contains(&input.sell_on_pct)
        || !matches!(
            input.action.as_str(),
            "transfer_player" | "loan_player" | "sell_player"
        )
        || input.effective_date_int < 20000101
        || input.from_team_id.is_some() && input.from_team_id == input.to_team_id
    {
        return Err(AppError::Message(
            "Datos del acuerdo pendiente no válidos".to_string(),
        ));
    }
    if input
        .from_team_id
        .map(|tid| is_national_team_ea_id(conn, tid))
        .unwrap_or(false)
        || input
            .to_team_id
            .map(|tid| is_national_team_ea_id(conn, tid))
            .unwrap_or(false)
    {
        return Err(AppError::Message(
            "Las selecciones nacionales no participan en fichajes ni cesiones.".to_string(),
        ));
    }
    let exists: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pending_transfers WHERE status = 'pending' AND ea_player_id = ?1",
            [input.ea_player_id],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if exists > 0 {
        return Err(AppError::Message(format!(
            "Ya existe un acuerdo cerrado para {} pendiente de la próxima ventana de mercado.",
            input.player_name
        )));
    }

    conn.execute(
        "INSERT INTO pending_transfers (
            season_label, agreed_date, effective_date, effective_date_int,
            action, transfer_type, ea_player_id, db_player_id, player_name,
            from_team_id, from_team_name, to_team_id, to_team_name,
            fee, signing_bonus, wage, contract_years, release_clause, loan_months,
            buy_option_type, buy_option_fee, sell_on_pct, notes, status, executed_date
         ) VALUES (
            ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13,
            ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, 'pending', ''
         )",
        rusqlite::params![
            input.season_label,
            input.agreed_date,
            input.effective_date,
            input.effective_date_int,
            input.action,
            input.transfer_type,
            input.ea_player_id,
            input.db_player_id,
            input.player_name,
            input.from_team_id,
            input.from_team_name,
            input.to_team_id,
            input.to_team_name,
            input.fee,
            input.signing_bonus,
            input.wage,
            input.contract_years,
            input.release_clause,
            input.loan_months,
            input.buy_option_type,
            input.buy_option_fee,
            input.sell_on_pct,
            input.notes,
        ],
    )?;

    let op_label = match input.transfer_type.as_str() {
        "sale" => "Venta acordada",
        "loan_in" | "loan_out" => "Cesión acordada",
        _ => "Fichaje acordado",
    };
    let subject = format!(
        "{op_label} para {}: {}",
        input.effective_date, input.player_name
    );
    let body = format!(
        "Acuerdo cerrado entre {} y {} por {} ({}). El movimiento se ejecutará automáticamente al abrirse la ventana de mercado el {}.",
        if input.from_team_name.is_empty() { "Club origen" } else { &input.from_team_name },
        if input.to_team_name.is_empty() { "Club destino" } else { &input.to_team_name },
        input.player_name,
        if input.notes.is_empty() { "acuerdo cerrado" } else { &input.notes },
        input.effective_date
    );
    let _ = conn.execute(
        "INSERT INTO inbox_messages (
            in_game_date, category, sender_name, sender_team_id,
            ea_player_id, player_name, subject, body, payload_json, status, requires_action
         ) VALUES (?1, 'board_report', 'Dirección Deportiva', NULL, ?2, ?3, ?4, ?5, '{}', 'read', 0)",
        rusqlite::params![
            input.agreed_date,
            input.ea_player_id,
            input.player_name,
            subject,
            body,
        ],
    );

    query_pending_transfers_inner(conn)
}

#[tauri::command]
pub fn schedule_pending_transfer(
    state: State<'_, AppState>,
    input: SchedulePendingTransferInput,
) -> Result<Vec<PendingTransferRow>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    schedule_pending_transfer_inner(conn, &input)
}

#[tauri::command]
pub fn list_pending_transfers(
    state: State<'_, AppState>,
) -> Result<Vec<PendingTransferRow>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    query_pending_transfers_inner(conn)
}

#[tauri::command]
pub fn cancel_pending_transfer(
    state: State<'_, AppState>,
    id: i64,
) -> Result<Vec<PendingTransferRow>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    conn.execute(
        "UPDATE pending_transfers SET status = 'cancelled' WHERE id = ?1 AND status = 'pending'",
        [id],
    )?;
    query_pending_transfers_inner(conn)
}

fn process_due_pending_transfers_inner(
    conn: &mut rusqlite::Connection,
    current_date: &str,
    current_date_int: i64,
    season_label: &str,
    current_year: i64,
) -> Result<Vec<PendingTransferRow>, AppError> {
    let all_pending = query_pending_transfers_inner(conn)?;
    let due: Vec<PendingTransferRow> = all_pending
        .into_iter()
        .filter(|pt| pt.effective_date_int <= current_date_int)
        .collect();
    if due.is_empty() {
        return Ok(Vec::new());
    }

    let tx = conn.transaction()?;
    for pt in &due {
        tx.execute(
            "UPDATE pending_transfers SET status = 'executed', executed_date = ?1 WHERE id = ?2 AND status = 'pending'",
            rusqlite::params![current_date, pt.id],
        )?;
        let full_notes = if pt.notes.is_empty() {
            format!("Acordado el {}", pt.agreed_date)
        } else {
            format!("{} (acordado el {})", pt.notes, pt.agreed_date)
        };
        tx.execute(
            "INSERT INTO club_transfer_history (
                season_label, in_game_date, ea_player_id, player_name,
                from_team_id, from_team_name, to_team_id, to_team_name,
                fee, wage, transfer_type, notes
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            rusqlite::params![
                season_label,
                current_date,
                pt.ea_player_id,
                pt.player_name,
                pt.from_team_id,
                pt.from_team_name,
                pt.to_team_id,
                pt.to_team_name,
                pt.fee,
                pt.wage,
                pt.transfer_type,
                full_notes,
            ],
        )?;
        record_player_movement_inner(
            &tx,
            season_label,
            current_date,
            pt.ea_player_id,
            &pt.player_name,
            pt.from_team_id,
            &pt.from_team_name,
            pt.to_team_id,
            &pt.to_team_name,
            pt.fee,
            &pt.transfer_type,
            MovementDetails {
                wage: pt.wage,
                contract_years: pt.contract_years,
                loan_months: pt.loan_months,
                buy_option_type: pt.buy_option_type.clone(),
                buy_option_fee: pt.buy_option_fee,
                sell_on_pct: pt.sell_on_pct,
                notes: full_notes.clone(),
            },
        );
        sync_player_team_in_db(&tx, pt.ea_player_id, pt.to_team_id, pt.wage);
        if pt.transfer_type == "signing" && pt.contract_years > 0 {
            let _ = tx.execute(
                "UPDATE players SET contract_until = ?1 WHERE ea_player_id = ?2",
                rusqlite::params![current_year + pt.contract_years, pt.ea_player_id],
            );
        }

        let subject = format!("Oficial en apertura de mercado: {}", pt.player_name);
        let body = format!(
            "Se ha hecho efectivo el acuerdo cerrado el {}: {} pasa de {} a {} ({}).",
            pt.agreed_date, pt.player_name, pt.from_team_name, pt.to_team_name, full_notes
        );
        let _ = tx.execute(
            "INSERT INTO inbox_messages (
                in_game_date, category, sender_name, sender_team_id,
                ea_player_id, player_name, subject, body, payload_json, status, requires_action
             ) VALUES (?1, 'board_report', 'Dirección Deportiva', NULL, ?2, ?3, ?4, ?5, '{}', 'unread', 0)",
            rusqlite::params![current_date, pt.ea_player_id, pt.player_name, subject, body],
        );
    }
    tx.commit()?;
    Ok(due)
}

#[tauri::command]
pub async fn process_due_pending_transfers(
    state: State<'_, AppState>,
    current_date: String,
    current_date_int: i64,
    season_label: String,
    current_year: i64,
) -> Result<Vec<PendingTransferRow>, AppError> {
    let _perf = crate::logger::PerfGuard::new("cmd", "process_due_pending_transfers");
    validate_season_label(&season_label)?;
    // Primero se encolan las órdenes al bridge; solo si eso funciona se marcan
    // como ejecutados en BD. Antes se marcaban y el error de envío se tragaba,
    // perdiendo el fichaje acordado.
    let (due_preview, superseded_ids): (Vec<PendingTransferRow>, Vec<(PendingTransferRow, String)>) = {
        let guard = lock_db(&state)?;
        let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
        let mut valid = Vec::new();
        let mut cancelled = Vec::new();
        for pt in query_pending_transfers_inner(conn)?
            .into_iter()
            .filter(|pt| pt.effective_date_int <= current_date_int)
        {
            if (pt.action == "sell_player" || pt.action == "loan_player") && pt.from_team_id.is_some() {
                let cur_team: Option<(Option<i64>, String)> = conn
                    .query_row(
                        "SELECT t.ea_team_id, COALESCE(t.name, 'otro club')
                         FROM players p
                         LEFT JOIN teams t ON t.id = p.team_id
                         WHERE p.ea_player_id = ?1
                         LIMIT 1",
                        [pt.ea_player_id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .ok();
                if let Some((Some(cur_tid), cur_tname)) = cur_team {
                    if Some(cur_tid) != pt.from_team_id && Some(cur_tid) != pt.to_team_id {
                        cancelled.push((pt, cur_tname));
                        continue;
                    }
                }
            }
            valid.push(pt);
        }
        (valid, cancelled)
    };
    if !superseded_ids.is_empty() {
        let guard = lock_db(&state)?;
        let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
        for (pt, cur_tname) in &superseded_ids {
            let _ = conn.execute(
                "UPDATE pending_transfers SET status = 'cancelled' WHERE id = ?1 AND status = 'pending'",
                [pt.id],
            );
            let subj = format!("Preacuerdo anulado: {}", pt.player_name);
            let body = format!(
                "{} ya salió hacia {} antes de la apertura del mercado, por lo que queda sin efecto el preacuerdo con {}.",
                pt.player_name, cur_tname, pt.to_team_name
            );
            let _ = conn.execute(
                "INSERT INTO inbox_messages (
                    in_game_date, category, sender_name, sender_team_id,
                    ea_player_id, player_name, subject, body, payload_json, status, requires_action
                 ) VALUES (?1, 'board_report', 'Dirección Deportiva', NULL, ?2, ?3, ?4, ?5, '{}', 'unread', 0)",
                rusqlite::params![current_date, pt.ea_player_id, pt.player_name, subj, body],
            );
        }
    }
    let bridge_dir = default_bridge_dir();
    for pt in &due_preview {
        let payload = match pt.action.as_str() {
            "transfer_player" => serde_json::json!({
                "ea_player_id": pt.ea_player_id,
                "to_team_id": pt.to_team_id.unwrap_or(0),
                "from_team_id": pt.from_team_id.unwrap_or(0),
                "fee": pt.fee,
                "signing_bonus": pt.signing_bonus,
                "wage": pt.wage,
                "contract_years": pt.contract_years,
                "release_clause": pt.release_clause,
            }),
            "sell_player" => serde_json::json!({
                "ea_player_id": pt.ea_player_id,
                "to_team_id": pt.to_team_id.unwrap_or(0),
                "from_team_id": pt.from_team_id.unwrap_or(0),
                "fee": pt.fee,
                "wage": pt.wage,
                "contract_years": pt.contract_years.max(1),
            }),
            _ => serde_json::json!({
                "ea_player_id": pt.ea_player_id,
                "to_team_id": pt.to_team_id.unwrap_or(0),
                "from_team_id": pt.from_team_id.unwrap_or(0),
                "loan_months": pt.loan_months.max(6),
            }),
        };
        bridge::write_command(&bridge_dir, &pt.action, payload)?;
    }

    let mut guard = lock_db(&state)?;
    let conn = guard.as_mut().ok_or(AppError::NoCareerOpen)?;
    process_due_pending_transfers_inner(
        conn,
        &current_date,
        current_date_int,
        &season_label,
        current_year,
    )
}

#[tauri::command]
pub async fn sync_live_transfer_history(
    state: State<'_, AppState>,
    items: Vec<bridge::LiveTransferHistoryItem>,
    season_label: String,
    user_team_id: Option<i64>,
) -> Result<Vec<ClubTransferHistoryRow>, AppError> {
    let _perf = crate::logger::PerfGuard::new("cmd", "sync_live_transfer_history");
    validate_season_label(&season_label)?;
    {
        let mut guard = lock_db(&state)?;
        let conn = guard.as_mut().ok_or(AppError::NoCareerOpen)?;
        let tx = conn.transaction()?;
        let conn = &tx;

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

            // Eliminar posibles filas fantasma 'sync_detected' inversas o duplicadas sin precio
            let _ = conn.execute(
                "DELETE FROM player_movements
                 WHERE season_label = ?1
                   AND ea_player_id = ?2
                   AND movement_type = 'sync_detected'
                   AND fee = 0
                   AND COALESCE(from_team_id, -1) = COALESCE(?3, -1)
                   AND COALESCE(to_team_id, -1) = COALESCE(?4, -1)",
                rusqlite::params![
                    season_label,
                    item.ea_player_id,
                    item.to_team_id,
                    item.from_team_id,
                ],
            );

            let existing_cth: Option<(i64, i64, String)> = conn
                .query_row(
                    "SELECT id, fee, in_game_date FROM club_transfer_history
                     WHERE season_label = ?1
                       AND ea_player_id = ?2
                       AND COALESCE(from_team_id, -1) = COALESCE(?3, -1)
                       AND COALESCE(to_team_id, -1) = COALESCE(?4, -1)
                       AND (transfer_type = ?5 OR (transfer_type IN ('signing','sale','ai_transfer') AND ?5 IN ('signing','sale','ai_transfer')) OR (transfer_type IN ('loan_in','loan_out','ai_loan') AND ?5 IN ('loan_in','loan_out','ai_loan')))
                     LIMIT 1",
                    rusqlite::params![
                        season_label,
                        item.ea_player_id,
                        item.from_team_id,
                        item.to_team_id,
                        resolved_type,
                    ],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .ok();

            if let Some((cth_id, old_fee, old_date)) = existing_cth {
                if (old_fee == 0 && item.fee > 0) || (old_date.is_empty() && !item.in_game_date.is_empty()) {
                    let _ = conn.execute(
                        "UPDATE club_transfer_history
                         SET fee = CASE WHEN fee = 0 AND ?1 > 0 THEN ?1 ELSE fee END,
                             in_game_date = CASE WHEN in_game_date = '' AND ?2 != '' THEN ?2 ELSE in_game_date END
                         WHERE id = ?3",
                        rusqlite::params![item.fee, item.in_game_date, cth_id],
                    );
                }
            } else {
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
            record_player_movement_inner(
                conn,
                &season_label,
                &item.in_game_date,
                item.ea_player_id,
                &item.player_name,
                item.from_team_id,
                &item.from_team_name,
                item.to_team_id,
                &item.to_team_name,
                item.fee,
                resolved_type,
                MovementDetails::default(),
            );
            // No reescribir el equipo actual con un movimiento histórico si ya
            // existe otro posterior registrado para ese jugador.
            let item_key = {
                let parts: Vec<i64> = item
                    .in_game_date
                    .split('/')
                    .filter_map(|x| x.trim().parse::<i64>().ok())
                    .collect();
                if parts.len() == 3 {
                    parts[2] * 10000 + parts[1] * 100 + parts[0]
                } else {
                    0
                }
            };
            let has_later: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM player_movements
                     WHERE ea_player_id = ?1 AND in_game_date != ''
                       AND (CAST(substr(in_game_date, instr(in_game_date, '/') + 1) AS INTEGER) IS NOT NULL)
                       AND (
                         CAST(substr(in_game_date, -4) AS INTEGER) * 10000
                         + CAST(substr(substr(in_game_date, instr(in_game_date, '/') + 1), 1, instr(substr(in_game_date, instr(in_game_date, '/') + 1), '/') - 1) AS INTEGER) * 100
                         + CAST(substr(in_game_date, 1, instr(in_game_date, '/') - 1) AS INTEGER)
                       ) > ?2",
                    rusqlite::params![item.ea_player_id, item_key],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            if item_key == 0 || has_later == 0 {
                sync_player_team_in_db(conn, item.ea_player_id, item.to_team_id, 0);
                // Si el jugador ya tenía un preacuerdo de salida pendiente hacia otro club (p.ej. PSG)
                // y en el juego se marchó antes por cláusula o traspaso a otro club (p.ej. Chelsea),
                // anulamos el preacuerdo pendiente para evitar un movimiento duplicado en enero.
                if let Some(uid) = user_team_id {
                    if item.from_team_id == Some(uid) && item.to_team_id.is_some() {
                        let superseded: Option<(i64, String, String)> = conn
                            .query_row(
                                "SELECT id, player_name, to_team_name FROM pending_transfers
                                 WHERE status = 'pending'
                                   AND ea_player_id = ?1
                                   AND action IN ('sell_player', 'loan_player')
                                   AND COALESCE(to_team_id, -1) != COALESCE(?2, -1)
                                 LIMIT 1",
                                rusqlite::params![item.ea_player_id, item.to_team_id],
                                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                            )
                            .ok();
                        if let Some((pt_id, pname, pt_to)) = superseded {
                            let _ = conn.execute(
                                "UPDATE pending_transfers SET status = 'cancelled' WHERE id = ?1 AND status = 'pending'",
                                [pt_id],
                            );
                            let subj = format!("Preacuerdo anulado por traspaso previo: {pname}");
                            let body = format!(
                                "{pname} ha salido hacia {} dentro de EA FC 25 (ej. pago de cláusula), por lo que queda anulado automáticamente el preacuerdo pendiente con {pt_to}.",
                                item.to_team_name
                            );
                            let _ = conn.execute(
                                "INSERT INTO inbox_messages (
                                    in_game_date, category, sender_name, sender_team_id,
                                    ea_player_id, player_name, subject, body, payload_json, status, requires_action
                                 ) VALUES (?1, 'board_report', 'Dirección Deportiva', NULL, ?2, ?3, ?4, ?5, '{}', 'unread', 0)",
                                rusqlite::params![item.in_game_date, item.ea_player_id, pname, subj, body],
                            );
                        }
                    }
                }
            }
        }
        tx.commit()?;
    }
    list_transfer_history(state, None)
}

#[tauri::command]
pub async fn save_all_players_season_snapshot(
    state: State<'_, AppState>,
    entries: Vec<bridge::LiveSeasonStatEntry>,
    season_label: String,
    in_game_date: Option<String>,
    user_team_id: Option<i64>,
) -> Result<usize, AppError> {
    let _perf = crate::logger::PerfGuard::new("cmd", "save_all_players_season_snapshot");
    let mut guard = lock_db(&state)?;
    let conn = guard.as_mut().ok_or(AppError::NoCareerOpen)?;

    let tx = conn.transaction()?;
    let mut count = 0_usize;
    for e in &entries {
        if e.apps <= 0 || user_team_id == Some(e.ea_team_id) {
            continue;
        }
        let mins = crate::engine::valuation::estimate_minutes(e.apps);
        let xg = 0.0; // sin dato EA: no persistir xG inventado
        let raw = RawSeasonStatInput {
            ea_player_id: e.ea_player_id,
            player_name: e.player_name.clone(),
            ea_team_id: e.ea_team_id,
            team_name: e.team_name.clone(),
            ovr: None,
            apps: e.apps,
            minutes_played: mins,
            goals: e.goals,
            assists: e.assists,
            xg,
            avg_rating: e.avg_rating,
            yellow_cards: e.yellow_cards,
            red_cards: e.red_cards,
            clean_sheets: e.clean_sheets,
            xg_estimated: true,
            minutes_estimated: true,
        };
        if upsert_club_scoped_season_stat(&tx, &season_label, in_game_date.as_deref(), &raw)? {
            count += 1;
        }
    }
    tx.commit()?;
    Ok(count)
}

#[tauri::command]
pub fn update_player_jerseys_in_db(
    state: State<'_, AppState>,
    updates: Vec<(i64, i64)>,
) -> Result<(), AppError> {
    let mut guard = lock_db(&state)?;
    let conn = guard.as_mut().ok_or(AppError::NoCareerOpen)?;
    let tx = conn.transaction()?;
    {
        let mut stmt = tx.prepare(
            "UPDATE players SET jersey_number = ?1 WHERE ea_player_id = ?2",
        )?;
        for (ea_pid, jersey) in updates {
            if (1..=99).contains(&jersey) {
                stmt.execute(rusqlite::params![jersey, ea_pid])?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

#[tauri::command]
pub async fn sync_live_world_to_db(
    state: State<'_, AppState>,
    squad: Vec<bridge::LiveSquadPlayer>,
    player_links: Vec<bridge::LivePlayerLink>,
    user_team_id: Option<i64>,
    season_label: Option<String>,
    in_game_date: Option<String>,
) -> Result<usize, AppError> {
    let _perf = crate::logger::PerfGuard::new("cmd", "sync_live_world_to_db");
    use std::collections::HashMap;
    let mut guard = lock_db(&state)?;
    let conn = guard.as_mut().ok_or(AppError::NoCareerOpen)?;

    let mut team_map: HashMap<i64, i64> = HashMap::new();
    let mut db_to_ea_team: HashMap<i64, (i64, String)> = HashMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT ea_team_id, id, name FROM teams WHERE ea_team_id IS NOT NULL",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
        })?;
        for r in rows.flatten() {
            team_map.insert(r.0, r.1);
            db_to_ea_team.insert(r.1, (r.0, r.2));
        }
    }

    // Mapa actual de players en SQLite para detectar cambios de club automáticamente
    let mut current_player_team: HashMap<i64, (Option<i64>, String)> = HashMap::new();
    // Dorsal actual por jugador: permite saltar UPDATEs que no cambian nada (antes 23k escrituras por sync).
    let mut current_jersey: HashMap<i64, Option<i64>> = HashMap::new();
    if !player_links.is_empty() {
        let mut stmt = conn.prepare(
            "SELECT ea_player_id, team_id, full_name, jersey_number FROM players WHERE ea_player_id IS NOT NULL",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<i64>>(3)?,
            ))
        })?;
        for r in rows.flatten() {
            current_jersey.insert(r.0, r.3);
            current_player_team.insert(r.0, (r.1, r.2));
        }
    }
    // IDs de selecciones precargados una sola vez (antes: 1 SELECT por cada link, ~23k).
    let mut national_ids: std::collections::HashSet<i64> = std::collections::HashSet::new();
    {
        let mut seen: std::collections::HashSet<i64> = std::collections::HashSet::new();
        for link in &player_links {
            if link.ea_team_id > 0 && seen.insert(link.ea_team_id) && is_national_team_ea_id(conn, link.ea_team_id) {
                national_ids.insert(link.ea_team_id);
            }
        }
    }

    let mut cth_by_player: HashMap<(i64, i64, i64), (i64, i64, String, String)> = HashMap::new();
    let mut cth_reverse_set: std::collections::HashSet<(i64, i64, i64)> = std::collections::HashSet::new();
    if let Some(sl) = season_label.as_deref() {
        let mut stmt = conn.prepare(
            "SELECT ea_player_id, COALESCE(from_team_id, 0), COALESCE(to_team_id, 0), fee, wage, transfer_type, notes
             FROM club_transfer_history
             WHERE season_label = ?1",
        )?;
        let rows = stmt.query_map([sl], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?;
        for (pid, ft, tt, fee, wage, ttype, notes) in rows.flatten() {
            cth_by_player.insert((pid, ft, tt), (fee, wage, ttype, notes));
            cth_reverse_set.insert((pid, tt, ft));
        }
    }

    let tx = conn.transaction()?;
    let mut updated = 0_usize;

    if !player_links.is_empty() {
        let mut stmt_club = tx.prepare(
            "UPDATE players
             SET team_id = ?1,
                 jersey_number = CASE WHEN ?2 > 0 THEN ?2 ELSE jersey_number END
             WHERE ea_player_id = ?3",
        )?;
        let mut stmt_free = tx.prepare(
            "UPDATE players SET team_id = NULL WHERE ea_player_id = ?1",
        )?;
        for link in &player_links {
            if link.ea_team_id > 0 && national_ids.contains(&link.ea_team_id) {
                continue;
            }
            let new_db_tid = if link.ea_team_id == 0 {
                None
            } else {
                team_map.get(&link.ea_team_id).copied()
            };

            let mut skip_revert = false;
            if let (Some(sl), Some((old_db_tid, pname))) =
                (season_label.as_deref(), current_player_team.get(&link.ea_player_id))
            {
                if *old_db_tid != new_db_tid && (new_db_tid.is_some() || link.ea_team_id == 0) {
                    let (from_ea, from_name) = old_db_tid
                        .and_then(|id| db_to_ea_team.get(&id).cloned())
                        .map(|(ea, n)| (Some(ea), n))
                        .unwrap_or((None, "Agente libre".to_string()));
                    let (to_ea, to_name) = new_db_tid
                        .and_then(|id| db_to_ea_team.get(&id).cloned())
                        .map(|(ea, n)| (Some(ea), n))
                        .unwrap_or((None, "Agente libre".to_string()));
                    let f_key = from_ea.unwrap_or(0);
                    let t_key = to_ea.unwrap_or(0);

                    if cth_reverse_set.contains(&(link.ea_player_id, f_key, t_key)) {
                        // teamplayerlinks va por detrás de transfer_history: no revertir ni registrar movimiento fantasma
                        skip_revert = true;
                    } else if let Some((fee, wage, ttype, notes)) = cth_by_player.get(&(link.ea_player_id, f_key, t_key)) {
                        record_player_movement_inner(
                            &tx,
                            sl,
                            in_game_date.as_deref().unwrap_or(""),
                            link.ea_player_id,
                            pname,
                            from_ea,
                            &from_name,
                            to_ea,
                            &to_name,
                            *fee,
                            ttype,
                            MovementDetails {
                                wage: *wage,
                                notes: notes.clone(),
                                ..Default::default()
                            },
                        );
                    } else {
                        record_player_movement_inner(
                            &tx,
                            sl,
                            in_game_date.as_deref().unwrap_or(""),
                            link.ea_player_id,
                            pname,
                            from_ea,
                            &from_name,
                            to_ea,
                            &to_name,
                            0,
                            if to_ea.is_none() { "release" } else { "sync_detected" },
                            MovementDetails::default(),
                        );
                    }
                }
            }

            // Solo escribir si el club o el dorsal realmente cambian
            let (old_tid, _) = current_player_team
                .get(&link.ea_player_id)
                .cloned()
                .unwrap_or((None, String::new()));
            let old_jersey = current_jersey.get(&link.ea_player_id).copied().flatten();
            let jersey_changed = link.jersey > 0 && Some(link.jersey) != old_jersey;
            if !skip_revert {
                if link.ea_team_id == 0 {
                    if old_tid.is_some() {
                        updated += stmt_free.execute(rusqlite::params![link.ea_player_id])?;
                    }
                } else if let Some(db_tid) = new_db_tid {
                    if old_tid == Some(db_tid) && !jersey_changed {
                        continue;
                    }
                    updated += stmt_club.execute(rusqlite::params![
                        db_tid,
                        link.jersey,
                        link.ea_player_id
                    ])?;
                }
            }
        }
    }

    if !squad.is_empty() {
        let user_db_tid = user_team_id.and_then(|uid| team_map.get(&uid).copied());
        let mut stmt_sq = tx.prepare(
            "UPDATE players
             SET team_id = COALESCE(?1, team_id),
                 ovr = COALESCE(?2, ovr),
                 pot = COALESCE(?3, pot),
                 jersey_number = CASE WHEN ?4 > 0 THEN ?4 ELSE jersey_number END,
                 wage = CASE WHEN ?5 > 0 THEN ?5 ELSE wage END,
                 contract_until = CASE WHEN ?6 > 0 THEN ?6 ELSE contract_until END,
                 release_clause = CASE WHEN ?7 >= 0 THEN ?7 ELSE release_clause END,
                 squad_role = CASE WHEN ?8 > 0 THEN ?8 ELSE squad_role END
             WHERE ea_player_id = ?9",
        )?;
        for p in &squad {
            updated += stmt_sq.execute(rusqlite::params![
                user_db_tid,
                p.ovr.map(|v| v.clamp(1, 99)),
                p.pot.map(|v| v.clamp(1, 99)),
                p.jersey.unwrap_or(0),
                p.wage.unwrap_or(0),
                p.contract_until.unwrap_or(0),
                p.release_clause.unwrap_or(-1),
                p.squad_role.unwrap_or(0),
                p.playerid,
            ])?;
        }
    }

    tx.commit()?;
    Ok(updated)
}

fn default_user_side() -> String {
    "user".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayedMatchPlayerRow {
    pub id: i64,
    pub match_id: i64,
    pub ea_player_id: i64,
    pub player_name: String,
    pub position_id: Option<i64>,
    pub minutes_played: i64,
    pub goals: i64,
    pub assists: i64,
    pub yellow_cards: i64,
    pub red_cards: i64,
    pub clean_sheets: i64,
    pub saves: i64,
    pub rating: Option<f64>,
    pub is_motm: bool,
    #[serde(default = "default_user_side")]
    pub team_side: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayedMatchRow {
    pub id: i64,
    pub season_label: String,
    pub match_date_int: i64,
    pub match_date: String,
    pub comp_id: i64,
    pub comp_name: String,
    pub user_team_name: String,
    pub home_team_name: String,
    pub away_team_name: String,
    pub user_goals: Option<i64>,
    pub opp_goals: Option<i64>,
    pub is_home: Option<bool>,
    pub source: String,
    pub home_possession: Option<f64>,
    pub away_possession: Option<f64>,
    pub home_shots: Option<i64>,
    pub away_shots: Option<i64>,
    pub home_shots_on_target: Option<i64>,
    pub away_shots_on_target: Option<i64>,
    pub events: Vec<MatchEventRow>,
    pub players: Vec<PlayedMatchPlayerRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchEventRow {
    pub minute: Option<i64>,
    pub event_type: String,
    pub ea_player_id: Option<i64>,
    pub player_name: String,
    pub team_name: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerMatchMinuteRecord {
    pub match_date_int: i64,
    pub match_date: String,
    pub minsplayed: i64,
    pub rating: Option<f64>,
    pub position_id: Option<i64>,
    pub comp_id: Option<i64>,
    pub comp_name: Option<String>,
    pub score_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchResultStatPayload {
    pub playerid: i64,
    #[serde(default)]
    pub teamid: Option<i64>,
    #[serde(default)]
    pub compobjid: Option<i64>,
    #[serde(default)]
    pub tournamentid: Option<i64>,
    #[serde(default)]
    pub competitionid: Option<i64>,
    #[serde(default)]
    pub compid: Option<i64>,
    #[serde(default)]
    pub leagueid: Option<i64>,
    #[serde(default)]
    pub app: Option<i64>,
    #[serde(default)]
    pub goals: Option<i64>,
    #[serde(default)]
    pub assists: Option<i64>,
    #[serde(default)]
    pub yellow: Option<i64>,
    #[serde(default)]
    pub red: Option<i64>,
    #[serde(default)]
    pub clean_sheets: Option<i64>,
    #[serde(default)]
    pub cleansheets: Option<i64>,
    #[serde(default)]
    pub saves: Option<i64>,
    #[serde(default)]
    pub motm: Option<i64>,
    #[serde(default)]
    pub avg: Option<f64>,
    #[serde(default)]
    pub goals_conceded: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchResultMinEntry {
    pub playerid: i64,
    #[serde(default)]
    pub date_int: Option<i64>,
    pub minsplayed: i64,
    #[serde(default)]
    pub rating: Option<f64>,
    #[serde(default)]
    pub position: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchResultPayload {
    #[serde(default)]
    pub trigger_event: Option<String>,
    #[serde(default)]
    pub user_team_id: Option<i64>,
    #[serde(default)]
    pub user_team_name: Option<String>,
    #[serde(default)]
    pub opp_team_id: Option<i64>,
    #[serde(default)]
    pub career_date: Option<bridge::CareerDate>,
    #[serde(default)]
    pub comp_names: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub player_names: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub match_minutes: Vec<MatchResultMinEntry>,
    #[serde(default)]
    pub player_stats: Vec<MatchResultStatPayload>,
    #[serde(default)]
    pub opp_player_stats: Vec<MatchResultStatPayload>,
    /// Detalle colectivo si el bridge consigue capturarlo (posesión/tiros).
    /// Hoy EA/LE no lo expone de forma conocida: llega a None y el acta lo
    /// muestra como "sin datos", sin inventar cifras.
    #[serde(default)]
    pub match_detail: Option<MatchDetailPayload>,
    #[serde(default)]
    pub events: Vec<MatchEventPayload>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchDetailPayload {
    #[serde(default)]
    pub home_possession: Option<f64>,
    #[serde(default)]
    pub home_shots: Option<i64>,
    #[serde(default)]
    pub away_shots: Option<i64>,
    #[serde(default)]
    pub home_shots_on_target: Option<i64>,
    #[serde(default)]
    pub away_shots_on_target: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchEventPayload {
    #[serde(default)]
    pub minute: Option<i64>,
    pub event_type: String,
    #[serde(default)]
    pub ea_player_id: Option<i64>,
    #[serde(default)]
    pub player_name: String,
    #[serde(default)]
    pub team_name: String,
    #[serde(default)]
    pub detail: String,
}

fn validate_season_label(season_label: &str) -> Result<(), AppError> {
    let t = season_label.trim();
    let valid = (|| {
        let (y, yy) = t.split_once('/')?;
        if y.len() != 4 || yy.len() != 2 {
            return None;
        }
        let year: i64 = y.parse().ok()?;
        let next: i64 = yy.parse().ok()?;
        if (2000..=2100).contains(&year) && next == (year + 1) % 100 {
            Some(())
        } else {
            None
        }
    })()
    .is_some();
    if !valid {
        return Err(AppError::Message(format!(
            "Etiqueta de temporada no válida (formato YYYY/YY): {season_label}"
        )));
    }
    Ok(())
}

fn season_label_from_date_str(date: &str) -> String {
    let parts: Vec<&str> = date.trim().split('/').collect();
    if parts.len() == 3 {
        if let (Ok(m), Ok(y)) = (parts[1].parse::<i64>(), parts[2].parse::<i64>()) {
            let start = if m >= 7 { y } else { y - 1 };
            return format!("{start}/{:02}", (start + 1) % 100);
        }
    }
    "2025/26".to_string()
}

fn meta_get(conn: &rusqlite::Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| {
        r.get::<_, String>(0)
    })
    .ok()
}

fn meta_set(conn: &rusqlite::Connection, key: &str, value: &str) {
    // No propagar (muchos llamadores son best-effort), pero nunca tragar en
    // silencio: semilla/ticks que no persisten deben verse en el log.
    if let Err(e) = conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, value],
    ) {
        eprintln!("[touchline] meta_set({key}) falló: {e}");
    }
}

/// Semilla estable por carrera (persistida en meta): los motores ya no
/// dependen del reloj; mismo día in-game => misma tirada.
fn career_seed(conn: &rusqlite::Connection) -> u64 {
    if let Some(v) = meta_get(conn, "career_seed").and_then(|s| s.parse::<u64>().ok()) {
        return v;
    }
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0xC0FFEE);
    meta_set(conn, "career_seed", &seed.to_string());
    seed
}

fn insert_news_draft(conn: &rusqlite::Connection, draft: &crate::engine::news::NewsDraft) -> usize {
    conn.execute(
        "INSERT OR IGNORE INTO news_items (
            dedupe_key, season_label, in_game_date, date_int, category, importance,
            source_type, source_id, headline, body, payload_json, ea_player_id, ea_team_id
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        rusqlite::params![
            draft.dedupe_key,
            draft.season_label,
            draft.in_game_date,
            draft.date_int,
            draft.category,
            draft.importance.clamp(1, 3),
            draft.source_type,
            draft.source_id,
            draft.headline,
            draft.body,
            draft.payload_json,
            draft.ea_player_id,
            draft.ea_team_id,
        ],
    )
    .unwrap_or(0)
}

fn active_gender_from_meta(conn: &rusqlite::Connection) -> i64 {
    conn.query_row(
        "SELECT value FROM meta WHERE key = 'active_gender'",
        [],
        |r| r.get::<_, String>(0),
    )
    .ok()
    .and_then(|v| v.trim().parse::<i64>().ok())
    .map(|g| if g == 1 { 1 } else { 0 })
    .unwrap_or(0)
}

/// Persiste el género activo solo si cambia (evita escrituras redundantes en
/// lecturas frecuentes como list_news / generate_news_backfill).
fn set_active_gender_if_changed(conn: &rusqlite::Connection, norm: i64) {
    if active_gender_from_meta(conn) == norm {
        return;
    }
    let _ = conn.execute(
        "INSERT INTO meta (key, value) VALUES ('active_gender', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [norm.to_string()],
    );
}

fn is_women_league_name(name: &str) -> bool {
    let low = name.to_lowercase();
    low.contains("femenin")
        || low.contains("women")
        || low.contains("frauen")
        || low.contains("femminile")
        || low.contains("liga f")
        || low.contains("barclays wsl")
        || low.contains("nwsl")
        || low.contains("d1 arkema")
        || low.contains("première ligue")
        || low.contains("we league")
        || low.contains("damallsvenskan")
}

fn standing_matches_gender(
    conn: &rusqlite::Connection,
    league_id: i64,
    league_name: &str,
    is_women_flag: bool,
    target_gender: i64,
) -> bool {
    let db_gender: Option<i64> = conn
        .query_row(
            "SELECT gender FROM leagues WHERE ea_league_id = ?1 LIMIT 1",
            [league_id],
            |r| r.get(0),
        )
        .ok();
    let is_women = is_women_flag || db_gender == Some(1) || is_women_league_name(league_name);
    let lg_gender = if is_women { 1 } else { 0 };
    lg_gender == target_gender
}

/// Genera noticias desde las tablas existentes de la temporada (idempotente
/// por dedupe_key). Se llama en backfill y tras syncs/escrituras clave.
fn generate_news_backfill_inner(
    conn: &rusqlite::Connection,
    season_label: &str,
    in_game_date: &str,
    user_team_name: &str,
    target_gender: i64,
) -> usize {
    use crate::engine::news;
    let mut created = 0usize;
    let today_int = news::date_int_from_es(in_game_date);
    // Algunas llamadas internas pasan "Mi Club" como genérico: el nombre
    // real sale del último partido registrado, para no perder el filtro
    // de hitos propios ni la detección de tu liga.
    let resolved_team_name: String = if user_team_name.trim().is_empty() || user_team_name == "Mi Club" {
        conn.query_row(
            "SELECT user_team_name FROM played_matches
             WHERE user_team_name IS NOT NULL AND user_team_name != ''
             ORDER BY match_date_int DESC, id DESC LIMIT 1",
            [],
            |r| r.get::<_, String>(0),
        )
        .unwrap_or_else(|_| user_team_name.to_string())
    } else {
        user_team_name.to_string()
    };
    let user_team_name: &str = &resolved_team_name;

    // Resultados (con goleadores si constan y racha sin perder)
    if let Ok(mut stmt) = conn.prepare(
        "SELECT id, match_date, match_date_int, comp_name, home_team_name, away_team_name,
                user_goals, opp_goals, is_home
         FROM played_matches
         WHERE season_label = ?1 AND user_goals IS NOT NULL AND opp_goals IS NOT NULL
         ORDER BY match_date_int ASC, id ASC",
    ) {
        if let Ok(rows) = stmt.query_map([season_label], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, Option<i64>>(8)?,
            ))
        }) {
            let mut unbeaten = 0_i64;
            for row in rows.flatten() {
                let (id, date, date_int, comp, home, away, ug, og, is_home) = row;
                let (hg, ag) = if is_home.unwrap_or(1) != 0 { (ug, og) } else { (og, ug) };
                if ug >= og {
                    unbeaten += 1;
                } else {
                    unbeaten = 0;
                }
                let scorers: Vec<String> = conn
                    .prepare(
                        "SELECT player_name, goals FROM played_match_players
                         WHERE match_id = ?1 AND goals > 0 ORDER BY goals DESC",
                    )
                    .and_then(|mut st| {
                        let rs = st.query_map([id], |r| {
                            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                        })?;
                        Ok(rs
                            .flatten()
                            .map(|(n, g)| if g > 1 { format!("{n} x{g}") } else { n })
                            .collect::<Vec<_>>())
                    })
                    .unwrap_or_default();
                created += insert_news_draft(
                    conn,
                    &news::match_news(
                        season_label, &date, date_int, &comp, &home, &away, hg, ag,
                        &scorers, user_team_name, unbeaten, Some(id),
                    ),
                );
            }
        }
    }

    // Fichajes / cesiones / renovaciones registrados
    if let Ok(mut stmt) = conn.prepare(
        "SELECT id, in_game_date, ea_player_id, player_name, from_team_name, to_team_name, fee, transfer_type
         FROM club_transfer_history WHERE season_label = ?1 ORDER BY id ASC",
    ) {
        if let Ok(rows) = stmt.query_map([season_label], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, String>(7)?,
            ))
        }) {
            for (id, date, pid, pname, from, to, fee, ttype) in rows.flatten() {
                if date.is_empty() || (from.is_empty() && to.is_empty()) {
                    continue;
                }
                let involves_user = from == user_team_name || to == user_team_name || to.is_empty();
                // Filtrar movimientos menores de la IA para no inundar Noticias (siguen en Fichajes)
                if !involves_user && fee < 15_000_000 {
                    continue;
                }
                created += insert_news_draft(
                    conn,
                    &news::transfer_news(
                        season_label, &date, pid, &pname,
                        if from.is_empty() { "su club anterior" } else { &from },
                        if to.is_empty() { user_team_name } else { &to },
                        fee, &ttype, Some(id),
                    ),
                );
            }
        }
    }

    // Lesiones y altas (temporada actual por fecha de inicio)
    let season_start_year: i64 = season_label
        .split('/')
        .next()
        .and_then(|y| y.parse().ok())
        .unwrap_or(2025);
    let season_from_int = season_start_year * 10000 + 701;
    let season_to_int = (season_start_year + 1) * 10000 + 630;
    if let Ok(mut stmt) = conn.prepare(
        "SELECT id, ea_player_id, player_name, injury_name, severity, cause, start_date,
                expected_return_date, duration_days, status, resolved_date
         FROM player_injuries ORDER BY id ASC",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
            ))
        }) {
            for (id, pid, pname, iname, sev, cause, start, ret, dur, status, resolved) in rows.flatten() {
                let start_int = news::date_int_from_es(&start);
                if start_int < season_from_int || start_int > season_to_int {
                    continue;
                }
                created += insert_news_draft(
                    conn,
                    &news::injury_news(
                        season_label, &start, pid, &pname, &iname, &sev, dur, &ret,
                        cause.contains("Motor EA FC 25"), Some(id),
                    ),
                );
                if status != "active" && dur >= 14 {
                    let rec_date = if resolved.is_empty() { ret.clone() } else { resolved };
                    if news::date_int_from_es(&rec_date) <= today_int.max(season_to_int) {
                        created += insert_news_draft(
                            conn,
                            &news::recovery_news(season_label, &rec_date, pid, &pname, &iname, Some(id)),
                        );
                    }
                }
            }
        }
    }

    // Promesas cumplidas/rotas
    if let Ok(mut stmt) = conn.prepare(
        "SELECT id, ea_player_id, player_name, status, resolved_date, deadline_date
         FROM player_promises WHERE status IN ('kept', 'broken') AND promise_type != 'renewal'",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        }) {
            for (id, pid, pname, status, resolved, deadline) in rows.flatten() {
                let date = if resolved.is_empty() { deadline } else { resolved };
                if date.is_empty() {
                    continue;
                }
                created += insert_news_draft(
                    conn,
                    &news::promise_news(season_label, &date, pid, &pname, status == "kept", Some(id)),
                );
            }
        }
    }

    // Hitos: solo jugadores de tu club (cualquier umbral) o cifras
    // excepcionales (25+ goles) en el resto. Nada de inundar Noticias con
    // cada jugador de cualquier equipo que llega a 10 goles.
    if let Ok(mut stmt) = conn.prepare(
        "SELECT ea_player_id, player_name, MAX(apps), SUM(goals), MAX(team_name)
         FROM player_season_history WHERE season_label = ?1
         GROUP BY ea_player_id, player_name",
    ) {
        if let Ok(rows) = stmt.query_map([season_label], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
            ))
        }) {
            for (pid, pname, apps, goals, team_name) in rows.flatten() {
                let own = team_name == user_team_name;
                if own || goals >= 25 {
                    for threshold in [30_i64, 25, 20, 15, 10] {
                        if goals >= threshold && (own || threshold >= 25) {
                            created += insert_news_draft(
                                conn,
                                &news::milestone_news(season_label, in_game_date, pid, &pname, "goals", threshold),
                            );
                            break;
                        }
                    }
                }
                if own && apps >= 50 {
                    created += insert_news_draft(
                        conn,
                        &news::milestone_news(season_label, in_game_date, pid, &pname, "apps", 50),
                    );
                }
            }
        }
    }

    // Premios individuales (Balón de Oro, Bota de Oro, etc.) desde player_awards_cache
    if let Ok(mut stmt) = conn.prepare(
        "SELECT ea_player_id, player_name, team_id, team_name, award_type_id
         FROM player_awards_cache WHERE season_label = ?1",
    ) {
        if let Ok(rows) = stmt.query_map([season_label], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
            ))
        }) {
            for (pid, pname, tid, tname, atype) in rows.flatten() {
                let p_gender: i64 = conn
                    .query_row(
                        "SELECT COALESCE(gender, 0) FROM players WHERE ea_player_id = ?1 LIMIT 1",
                        [pid],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                if p_gender != target_gender {
                    continue;
                }
                created += insert_news_draft(
                    conn,
                    &news::award_news(
                        season_label,
                        in_game_date,
                        pid,
                        &pname,
                        tid,
                        &tname,
                        atype,
                    ),
                );
            }
        }
    }

    // Campeones registrados de la temporada (filtrados por género activo)
    if let Ok(mut stmt) = conn.prepare(
        "SELECT ea_team_id, team_name FROM league_champions WHERE season_label = ?1",
    ) {
        if let Ok(rows) = stmt.query_map([season_label], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        }) {
            for (tid, tname) in rows.flatten() {
                let team_gender: i64 = conn
                    .query_row(
                        "SELECT COALESCE(gender, 0) FROM teams WHERE ea_team_id = ?1 LIMIT 1",
                        [tid],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                if team_gender != target_gender {
                    continue;
                }
                created += insert_news_draft(
                    conn,
                    &news::champion_news(season_label, in_game_date, "la competición", &tname, Some(tid)),
                );
            }
        }
    }

    // Líder actual por liga desde la caché de clasificaciones (respetando género activo)
    if let Ok(mut stmt) = conn.prepare(
        "SELECT league_id, league_name, payload_json FROM live_standings_cache WHERE season_label = ?1",
    ) {
        if let Ok(rows) = stmt.query_map([season_label], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        }) {
            for (league_id, league_name, payload) in rows.flatten() {
                if let Ok(lg) = serde_json::from_str::<bridge::LiveLeagueStanding>(&payload) {
                    if !standing_matches_gender(
                        conn,
                        league_id,
                        &league_name,
                        lg.is_women,
                        target_gender,
                    ) {
                        // Eliminar noticia previa si existía de otro género
                        let _ = conn.execute(
                            "DELETE FROM news_items WHERE dedupe_key = ?1",
                            [format!("leader:{season_label}:{league_name}")],
                        );
                        continue;
                    }
                    // Solo tu competición o grandes ligas, con la temporada
                    // avanzada y como mucho una noticia de liderato por liga
                    // cada 28 días y solo si el líder cambió: nada de un
                    // "nuevo líder" cada semana.
                    let user_league = lg.teams.iter().any(|t| t.name == user_team_name);
                    let relevant_league = user_league
                        || matches!(
                            league_id,
                            53 | 13 | 19 | 31 | 16 | 308 | 10 | 223 | 224 | 225
                        );
                    if relevant_league {
                        if let Some(leader) = lg.teams.iter().filter(|t| t.played >= 8).min_by_key(|t| t.pos) {
                            let prefix = format!("leader:{season_label}:{league_name}:");
                            let last: Option<(String, i64)> = conn
                                .query_row(
                                    "SELECT dedupe_key, date_int FROM news_items
                                     WHERE substr(dedupe_key, 1, length(?1)) = ?1
                                     ORDER BY date_int DESC, id DESC LIMIT 1",
                                    [&prefix],
                                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
                                )
                                .ok();
                            let same_leader = last
                                .as_ref()
                                .map(|(k, _)| k == &format!("{prefix}{}", leader.name))
                                .unwrap_or(false);
                            let recent = last
                                .as_ref()
                                .map(|(_, d)| {
                                    // date_int YYYYMMDD -> días aprox. vía fecha ES
                                    let y = d / 10000;
                                    let m = (d / 100) % 100;
                                    let dd = d % 100;
                                    crate::engine::inbox::days_between_dd_mm_yyyy(
                                        &format!("{dd}/{m}/{y}"),
                                        in_game_date,
                                    )
                                    .map(|days| days < 28)
                                    .unwrap_or(false)
                                })
                                .unwrap_or(false);
                            if !same_leader && !recent {
                                created += insert_news_draft(
                                    conn,
                                    &news::leader_change_news(
                                        season_label, in_game_date, &league_name, &leader.name, leader.pts,
                                    ),
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    created
}

fn list_news_inner(
    conn: &rusqlite::Connection,
    season_label: Option<&str>,
    limit: i64,
    target_gender: i64,
) -> Result<Vec<crate::engine::news::NewsItem>, AppError> {
    // Género de equipo/jugador resuelto en la misma consulta (LEFT JOIN) en
    // lugar de un query_row por noticia. -1 = origen sin fila en BD: no filtra.
    let sql = if season_label.is_some() {
        "SELECT n.id, n.dedupe_key, n.season_label, n.in_game_date, n.date_int, n.category,
                n.importance, n.source_type, n.source_id, n.headline, n.body, n.payload_json,
                n.ea_player_id, n.ea_team_id, n.is_read, n.created_at,
                CASE WHEN nt.id IS NOT NULL THEN COALESCE(nt.gender, 0) ELSE -1 END,
                CASE WHEN np.id IS NOT NULL THEN COALESCE(np.gender, 0) ELSE -1 END
         FROM news_items n
         LEFT JOIN teams nt ON nt.ea_team_id = n.ea_team_id
         LEFT JOIN players np ON np.ea_player_id = n.ea_player_id
         WHERE n.season_label = ?1
         ORDER BY n.date_int DESC, n.importance DESC, n.id DESC LIMIT ?2"
    } else {
        "SELECT n.id, n.dedupe_key, n.season_label, n.in_game_date, n.date_int, n.category,
                n.importance, n.source_type, n.source_id, n.headline, n.body, n.payload_json,
                n.ea_player_id, n.ea_team_id, n.is_read, n.created_at,
                CASE WHEN nt.id IS NOT NULL THEN COALESCE(nt.gender, 0) ELSE -1 END,
                CASE WHEN np.id IS NOT NULL THEN COALESCE(np.gender, 0) ELSE -1 END
         FROM news_items n
         LEFT JOIN teams nt ON nt.ea_team_id = n.ea_team_id
         LEFT JOIN players np ON np.ea_player_id = n.ea_player_id
         ORDER BY n.date_int DESC, n.importance DESC, n.id DESC LIMIT ?1"
    };
    let mut stmt = conn.prepare(sql)?;
    let map_row = |r: &rusqlite::Row<'_>| {
        Ok((
            crate::engine::news::NewsItem {
                id: r.get(0)?,
                dedupe_key: r.get(1)?,
                season_label: r.get(2)?,
                in_game_date: r.get(3)?,
                date_int: r.get(4)?,
                category: r.get(5)?,
                importance: r.get(6)?,
                source_type: r.get(7)?,
                source_id: r.get(8)?,
                headline: r.get(9)?,
                body: r.get(10)?,
                payload_json: r.get(11)?,
                ea_player_id: r.get(12)?,
                ea_team_id: r.get(13)?,
                is_read: r.get::<_, i64>(14)? != 0,
                created_at: r.get(15)?,
            },
            r.get::<_, i64>(16)?,
            r.get::<_, i64>(17)?,
        ))
    };
    let rows = if let Some(sl) = season_label {
        stmt.query_map(rusqlite::params![sl, limit], map_row)?
            .collect::<Result<Vec<_>, _>>()?
    } else {
        stmt.query_map(rusqlite::params![limit], map_row)?
            .collect::<Result<Vec<_>, _>>()?
    };

    // Filtrar noticias cuyo origen pertenezca al género opuesto al seleccionado
    let filtered = rows
        .into_iter()
        .filter(|(item, team_gender, player_gender)| {
            if item.dedupe_key.starts_with("leader:") {
                let is_w = is_women_league_name(&item.headline)
                    || is_women_league_name(&item.body)
                    || is_women_league_name(&item.dedupe_key);
                if (if is_w { 1 } else { 0 }) != target_gender {
                    return false;
                }
            }
            if *team_gender >= 0 && *team_gender != target_gender {
                return false;
            }
            if *player_gender >= 0 && *player_gender != target_gender {
                return false;
            }
            true
        })
        .map(|(item, _, _)| item)
        .collect();
    Ok(filtered)
}

#[tauri::command]
pub async fn list_news(
    state: State<'_, AppState>,
    season_label: Option<String>,
    limit: Option<i64>,
    gender: Option<i64>,
) -> Result<Vec<crate::engine::news::NewsItem>, AppError> {
    let _perf = crate::logger::PerfGuard::new("cmd", "list_news");
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let target_gender = match gender {
        Some(g) => {
            let norm = if g == 1 { 1 } else { 0 };
            set_active_gender_if_changed(conn, norm);
            norm
        }
        None => active_gender_from_meta(conn),
    };
    list_news_inner(
        conn,
        season_label.as_deref(),
        limit.unwrap_or(120).clamp(1, 500),
        target_gender,
    )
}

#[tauri::command]
pub fn mark_news_read(
    state: State<'_, AppState>,
    ids: Option<Vec<i64>>,
    all: Option<bool>,
) -> Result<(), AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    if all.unwrap_or(false) {
        conn.execute("UPDATE news_items SET is_read = 1 WHERE is_read = 0", [])?;
    } else {
        for id in ids.unwrap_or_default() {
            conn.execute("UPDATE news_items SET is_read = 1 WHERE id = ?1", [id])?;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn generate_news_backfill(
    state: State<'_, AppState>,
    season_label: String,
    in_game_date: String,
    user_team_name: String,
    gender: Option<i64>,
) -> Result<Vec<crate::engine::news::NewsItem>, AppError> {
    let _perf = crate::logger::PerfGuard::new("cmd", "generate_news_backfill");
    validate_season_label(&season_label)?;
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let target_gender = match gender {
        Some(g) => {
            let norm = if g == 1 { 1 } else { 0 };
            set_active_gender_if_changed(conn, norm);
            norm
        }
        None => active_gender_from_meta(conn),
    };
    generate_news_backfill_inner(
        conn,
        &season_label,
        &in_game_date,
        &user_team_name,
        target_gender,
    );
    list_news_inner(conn, Some(&season_label), 120, target_gender)
}

#[tauri::command]
pub async fn sync_player_awards_cache(
    state: State<'_, AppState>,
    season_label: String,
    in_game_date: String,
    user_team_name: String,
    awards: Vec<bridge::LivePlayerAward>,
    gender: Option<i64>,
) -> Result<Vec<crate::engine::news::NewsItem>, AppError> {
    let _perf = crate::logger::PerfGuard::new("cmd", "sync_player_awards_cache");
    validate_season_label(&season_label)?;
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    if !awards.is_empty() {
        let mut stmt = conn.prepare(
            "INSERT INTO player_awards_cache (
                season_label, ea_player_id, player_name, team_id, team_name, award_type_id, award_count
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(season_label, ea_player_id, award_type_id) DO UPDATE SET
                player_name = CASE WHEN excluded.player_name != '' THEN excluded.player_name ELSE player_awards_cache.player_name END,
                team_id = COALESCE(excluded.team_id, player_awards_cache.team_id),
                team_name = CASE WHEN excluded.team_name != '' THEN excluded.team_name ELSE player_awards_cache.team_name END,
                award_count = MAX(player_awards_cache.award_count, excluded.award_count)",
        )?;
        for aw in &awards {
            let pname = aw
                .player_name
                .clone()
                .unwrap_or_else(|| format!("Jugador #{}", aw.playerid));
            let tname = aw.team_name.clone().unwrap_or_default();
            let _ = stmt.execute(rusqlite::params![
                season_label,
                aw.playerid,
                pname,
                aw.team_id,
                tname,
                aw.typeid,
                aw.count,
            ]);
        }
    }
    let target_gender = gender
        .map(|g| if g == 1 { 1 } else { 0 })
        .unwrap_or_else(|| active_gender_from_meta(conn));
    generate_news_backfill_inner(
        conn,
        &season_label,
        &in_game_date,
        &user_team_name,
        target_gender,
    );
    list_news_inner(conn, Some(&season_label), 120, target_gender)
}

fn date_int_to_days(d_int: i64) -> i64 {
    ymd_to_days(d_int / 10000, (d_int % 10000) / 100, d_int % 100)
}

fn format_date_int_es(d_int: i64) -> String {
    if d_int <= 0 {
        return String::new();
    }
    let y = d_int / 10000;
    let m = (d_int % 10000) / 100;
    let d = d_int % 100;
    format!("{d}/{m}/{y}")
}

fn career_date_parts(cd: Option<&bridge::CareerDate>) -> Option<(i64, String)> {
    let cd = cd?;
    if cd.year <= 0 || cd.month <= 0 || cd.day <= 0 {
        return None;
    }
    let d_int = cd.year * 10000 + cd.month * 100 + cd.day;
    Some((d_int, format!("{}/{}/{}", cd.day, cd.month, cd.year)))
}

#[derive(Debug, Clone)]
struct StatSnapRow {
    apps: i64,
    goals: i64,
    assists: i64,
    yellow_cards: i64,
    red_cards: i64,
    clean_sheets: i64,
    saves: i64,
    motm: i64,
    avg_sum: f64,
    goals_conceded: i64,
}

#[derive(Debug, Clone)]
struct StatSampleInput {
    ea_player_id: i64,
    player_name: String,
    position_id: Option<i64>,
    comp_id: i64,
    comp_name: String,
    apps: i64,
    goals: i64,
    assists: i64,
    yellow_cards: i64,
    red_cards: i64,
    clean_sheets: i64,
    saves: i64,
    motm: i64,
    avg_sum: f64,
    goals_conceded: i64,
}

fn query_played_matches_inner(
    conn: &rusqlite::Connection,
    season_label: Option<&str>,
) -> Result<Vec<PlayedMatchRow>, AppError> {
    let mut matches: Vec<PlayedMatchRow> = Vec::new();
    let sql = if season_label.is_some() {
        "SELECT id, season_label, match_date_int, match_date, comp_id, comp_name,
                user_team_name, home_team_name, away_team_name,
                user_goals, opp_goals, is_home, source,
                possession_home, shots_home, shots_away,
                shots_on_target_home, shots_on_target_away
         FROM played_matches
         WHERE season_label = ?1
         ORDER BY match_date_int DESC, id DESC"
    } else {
        "SELECT id, season_label, match_date_int, match_date, comp_id, comp_name,
                user_team_name, home_team_name, away_team_name,
                user_goals, opp_goals, is_home, source,
                possession_home, shots_home, shots_away,
                shots_on_target_home, shots_on_target_away
         FROM played_matches
         ORDER BY match_date_int DESC, id DESC"
    };
    {
        let mut stmt = conn.prepare(sql)?;
        let map_row = |r: &rusqlite::Row<'_>| {
            let is_h: Option<i64> = r.get(11)?;
            Ok(PlayedMatchRow {
                id: r.get(0)?,
                season_label: r.get(1)?,
                match_date_int: r.get(2)?,
                match_date: r.get(3)?,
                comp_id: r.get(4)?,
                comp_name: r.get(5)?,
                user_team_name: r.get(6)?,
                home_team_name: r.get(7)?,
                away_team_name: r.get(8)?,
                user_goals: r.get(9)?,
                opp_goals: r.get(10)?,
                is_home: is_h.map(|v| v != 0),
                source: r.get(12)?,
                home_possession: r.get(13)?,
                away_possession: r.get::<_, Option<f64>>(13)?.map(|v| (100.0 - v).clamp(0.0, 100.0)),
                home_shots: r.get(14)?,
                away_shots: r.get(15)?,
                home_shots_on_target: r.get(16)?,
                away_shots_on_target: r.get(17)?,
                events: Vec::new(),
                players: Vec::new(),
            })
        };
        if let Some(sl) = season_label {
            for row in stmt.query_map([sl], map_row)?.flatten() {
                matches.push(row);
            }
        } else {
            for row in stmt.query_map([], map_row)?.flatten() {
                matches.push(row);
            }
        }
    }

    if !matches.is_empty() {
        let mut by_id: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
        for (i, m) in matches.iter().enumerate() {
            by_id.insert(m.id, i);
        }
        // `position` de playermatchratinghistory a veces trae códigos de rol (28/29) que no son
        // posiciones reales de campo (0..=27). En ese caso se usa la posición habitual del jugador.
        let mut p_stmt = conn.prepare(
            "SELECT pmp.id, pmp.match_id, pmp.ea_player_id, pmp.player_name,
                    CASE WHEN pmp.position_id BETWEEN 0 AND 27 THEN pmp.position_id
                         ELSE COALESCE(pl.position_id, pmp.position_id) END,
                    pmp.minutes_played, pmp.goals, pmp.assists, pmp.yellow_cards, pmp.red_cards,
                    pmp.clean_sheets, pmp.saves, pmp.rating, pmp.is_motm,
                    COALESCE(pmp.team_side, 'user')
             FROM played_match_players pmp
             JOIN played_matches pm ON pm.id = pmp.match_id
             LEFT JOIN players pl ON pl.ea_player_id = pmp.ea_player_id
             WHERE (?1 IS NULL OR pm.season_label = ?1)
             ORDER BY pmp.minutes_played DESC, pmp.goals DESC, pmp.assists DESC, pmp.player_name ASC",
        )?;
        let p_rows = p_stmt.query_map(rusqlite::params![season_label], |r| {
            let motm_i: i64 = r.get(13)?;
            Ok(PlayedMatchPlayerRow {
                id: r.get(0)?,
                match_id: r.get(1)?,
                ea_player_id: r.get(2)?,
                player_name: r.get(3)?,
                position_id: r.get(4)?,
                minutes_played: r.get(5)?,
                goals: r.get(6)?,
                assists: r.get(7)?,
                yellow_cards: r.get(8)?,
                red_cards: r.get(9)?,
                clean_sheets: r.get(10)?,
                saves: r.get(11)?,
                rating: r.get(12)?,
                is_motm: motm_i != 0,
                team_side: r.get(14)?,
            })
        })?;
        for pr in p_rows.flatten() {
            if let Some(&idx) = by_id.get(&pr.match_id) {
                matches[idx].players.push(pr);
            }
        }
        // Índice (temporada, fecha) -> partidos para asociar eventos sin
        // recorrer toda la lista en cada fila (evita O(eventos × partidos)).
        let mut event_index: std::collections::HashMap<(String, i64), Vec<usize>> =
            std::collections::HashMap::new();
        for (idx, m) in matches.iter().enumerate() {
            event_index
                .entry((m.season_label.clone(), m.match_date_int))
                .or_default()
                .push(idx);
        }
        let mut e_stmt = conn.prepare(
            "SELECT season_label, match_date_int, home_team_name, away_team_name,
                    minute, event_type, ea_player_id, player_name, team_name, detail
             FROM match_events
             WHERE (?1 IS NULL OR season_label = ?1)
             ORDER BY minute ASC, id ASC",
        )?;
        let e_rows = e_stmt.query_map(rusqlite::params![season_label], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                MatchEventRow {
                    minute: r.get(4)?,
                    event_type: r.get(5)?,
                    ea_player_id: r.get(6)?,
                    player_name: r.get(7)?,
                    team_name: r.get(8)?,
                    detail: r.get(9)?,
                },
            ))
        })?;
        for (sl, d_int, hn, an, ev) in e_rows.flatten() {
            let key = (sl, d_int);
            let Some(candidates) = event_index.get(&key) else {
                continue;
            };
            let target = candidates.iter().copied().find(|&idx| {
                let m = &matches[idx];
                (hn.is_empty() || m.home_team_name == hn)
                    && (an.is_empty() || m.away_team_name == an)
            });
            if let Some(idx) = target {
                matches[idx].events.push(ev);
            }
        }
    }
    Ok(matches)
}

fn process_stat_samples_diff(
    conn: &mut rusqlite::Connection,
    season_label: &str,
    match_date_int: i64,
    match_date_str: &str,
    user_team_name: &str,
    source: &str,
    samples: &[StatSampleInput],
    fixture_hint: Option<(&str, &str, bool)>,
) -> Result<(), AppError> {
    use std::collections::HashMap;
    if samples.is_empty() {
        return Ok(());
    }

    let mut existing: HashMap<(i64, i64), StatSnapRow> = HashMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT ea_player_id, comp_id, apps, goals, assists, yellow_cards, red_cards,
                    clean_sheets, saves, motm, avg_sum, goals_conceded
             FROM match_stat_snapshots
             WHERE season_label = ?1",
        )?;
        let rows = stmt.query_map([season_label], |r| {
            Ok((
                (r.get::<_, i64>(0)?, r.get::<_, i64>(1)?),
                StatSnapRow {
                    apps: r.get(2)?,
                    goals: r.get(3)?,
                    assists: r.get(4)?,
                    yellow_cards: r.get(5)?,
                    red_cards: r.get(6)?,
                    clean_sheets: r.get(7)?,
                    saves: r.get(8)?,
                    motm: r.get(9)?,
                    avg_sum: r.get(10)?,
                    goals_conceded: r.get(11)?,
                },
            ))
        })?;
        for r in rows.flatten() {
            existing.insert(r.0, r.1);
        }
    }

    let had_snapshots = !existing.is_empty();
    let tx = conn.transaction()?;

    if had_snapshots && match_date_int > 0 {
        // Agrupar jugadores con incremento real de partidos (delta apps > 0) por competición
        let mut by_comp: HashMap<i64, Vec<(&StatSampleInput, i64, StatSnapRow)>> = HashMap::new();
        for s in samples {
            let prev = existing.get(&(s.ea_player_id, s.comp_id));
            // Jugador nuevo en el snapshot con varios partidos ya jugados:
            // sembrar su baseline, no atribuir toda la temporada a un partido.
            if prev.is_none() && s.apps > 1 {
                continue;
            }
            let prev_apps = prev.map(|p| p.apps).unwrap_or(0);
            let d_apps = s.apps - prev_apps;
            if d_apps > 0 {
                let zero = StatSnapRow {
                    apps: 0,
                    goals: 0,
                    assists: 0,
                    yellow_cards: 0,
                    red_cards: 0,
                    clean_sheets: 0,
                    saves: 0,
                    motm: 0,
                    avg_sum: 0.0,
                    goals_conceded: 0,
                };
                by_comp.entry(s.comp_id).or_default().push((
                    s,
                    d_apps,
                    prev.cloned().unwrap_or(zero),
                ));
            }
        }

        // Cargar minutos reales de player_match_minutes para esta fecha
        let mut mins_for_date: HashMap<i64, (i64, Option<f64>, Option<i64>)> = HashMap::new();
        {
            let mut m_stmt = tx.prepare(
                "SELECT ea_player_id, minsplayed, rating, position_id
                 FROM player_match_minutes
                 WHERE season_label = ?1 AND match_date_int = ?2",
            )?;
            let rows = m_stmt.query_map(rusqlite::params![season_label, match_date_int], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Option<f64>>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                ))
            })?;
            for r in rows.flatten() {
                mins_for_date.insert(r.0, (r.1, r.2, r.3));
            }
        }

        for (comp_id, items) in by_comp {
            let comp_name = items
                .first()
                .map(|(s, _, _)| s.comp_name.clone())
                .unwrap_or_else(|| "Competición".to_string());
            let total_user_goals: i64 = items
                .iter()
                .map(|(s, _, prev)| (s.goals - prev.goals).max(0))
                .sum();
            let max_conceded: i64 = items
                .iter()
                .map(|(s, _, prev)| (s.goals_conceded - prev.goals_conceded).max(0))
                .max()
                .unwrap_or(0);
            let any_cs = items
                .iter()
                .any(|(s, _, prev)| s.clean_sheets > prev.clean_sheets);
            let opp_goals = if any_cs && max_conceded == 0 {
                0
            } else {
                max_conceded
            };

            let (home_name, away_name, is_home_val) = if let Some((hn, an, ih)) = fixture_hint {
                (hn.to_string(), an.to_string(), Some(if ih { 1_i64 } else { 0_i64 }))
            } else {
                (
                    user_team_name.to_string(),
                    "Rival".to_string(),
                    Some(1_i64),
                )
            };

            // Si había un marcador placeholder de backfill en la misma fecha sin comp_id, reemplazarlo
            let _ = tx.execute(
                "DELETE FROM played_matches
                 WHERE season_label = ?1 AND match_date_int = ?2 AND comp_id = 0 AND source = 'pmrh_backfill'",
                rusqlite::params![season_label, match_date_int],
            );

            tx.execute(
                "INSERT INTO played_matches (
                    season_label, match_date_int, match_date, comp_id, comp_name,
                    user_team_name, home_team_name, away_team_name,
                    user_goals, opp_goals, is_home, source
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(season_label, match_date_int, comp_id) DO UPDATE SET
                    comp_name = CASE WHEN excluded.comp_name != '' THEN excluded.comp_name ELSE played_matches.comp_name END,
                    user_team_name = CASE WHEN excluded.user_team_name != '' THEN excluded.user_team_name ELSE played_matches.user_team_name END,
                    home_team_name = CASE WHEN played_matches.home_team_name = '' OR played_matches.home_team_name = 'Rival' THEN excluded.home_team_name ELSE played_matches.home_team_name END,
                    away_team_name = CASE WHEN played_matches.away_team_name = '' OR played_matches.away_team_name = 'Rival' THEN excluded.away_team_name ELSE played_matches.away_team_name END,
                    user_goals = COALESCE(played_matches.user_goals, 0) + COALESCE(excluded.user_goals, 0),
                    opp_goals = MAX(COALESCE(played_matches.opp_goals, 0), COALESCE(excluded.opp_goals, 0)),
                    source = excluded.source",
                rusqlite::params![
                    season_label,
                    match_date_int,
                    match_date_str,
                    comp_id,
                    comp_name,
                    user_team_name,
                    home_name,
                    away_name,
                    total_user_goals,
                    opp_goals,
                    is_home_val,
                    source,
                ],
            )?;

            let match_id: i64 = tx.query_row(
                "SELECT id FROM played_matches
                 WHERE season_label = ?1 AND match_date_int = ?2 AND comp_id = ?3",
                rusqlite::params![season_label, match_date_int, comp_id],
                |r| r.get(0),
            )?;

            let mut p_stmt = tx.prepare(
                "INSERT INTO played_match_players (
                    match_id, ea_player_id, player_name, position_id,
                    minutes_played, goals, assists, yellow_cards, red_cards,
                    clean_sheets, saves, rating, is_motm
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                 ON CONFLICT(match_id, ea_player_id) DO UPDATE SET
                    minutes_played = MAX(played_match_players.minutes_played, excluded.minutes_played),
                    goals = played_match_players.goals + excluded.goals,
                    assists = played_match_players.assists + excluded.assists,
                    yellow_cards = played_match_players.yellow_cards + excluded.yellow_cards,
                    red_cards = played_match_players.red_cards + excluded.red_cards,
                    clean_sheets = played_match_players.clean_sheets + excluded.clean_sheets,
                    saves = played_match_players.saves + excluded.saves,
                    rating = COALESCE(excluded.rating, played_match_players.rating),
                    position_id = COALESCE(excluded.position_id, played_match_players.position_id),
                    is_motm = MAX(played_match_players.is_motm, excluded.is_motm)",
            )?;

            for (s, d_apps, prev) in items {
                let mm = mins_for_date.get(&s.ea_player_id);
                let mins_val = mm.map(|x| x.0).unwrap_or(0);
                let pos_val = mm.and_then(|x| x.2).or(s.position_id);
                let rating_diff = if d_apps > 0 && s.avg_sum > prev.avg_sum {
                    let v = (s.avg_sum - prev.avg_sum) / (d_apps as f64);
                    if (1.0..=10.5).contains(&v) {
                        Some((v * 100.0).round() / 100.0)
                    } else {
                        None
                    }
                } else {
                    None
                };
                let rating_val = mm.and_then(|x| x.1).or(rating_diff);
                p_stmt.execute(rusqlite::params![
                    match_id,
                    s.ea_player_id,
                    s.player_name,
                    pos_val,
                    mins_val,
                    (s.goals - prev.goals).max(0),
                    (s.assists - prev.assists).max(0),
                    (s.yellow_cards - prev.yellow_cards).max(0),
                    (s.red_cards - prev.red_cards).max(0),
                    (s.clean_sheets - prev.clean_sheets).max(0),
                    (s.saves - prev.saves).max(0),
                    rating_val,
                    if s.motm > prev.motm { 1_i64 } else { 0_i64 },
                ])?;
            }
        }
    }

    // Actualizar snapshot de referencia (tanto tras seed inicial como tras delta)
    {
        let mut s_stmt = tx.prepare(
            "INSERT INTO match_stat_snapshots (
                season_label, ea_player_id, comp_id, apps, goals, assists,
                yellow_cards, red_cards, clean_sheets, saves, motm, avg_sum, goals_conceded
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT(season_label, ea_player_id, comp_id) DO UPDATE SET
                apps = MAX(match_stat_snapshots.apps, excluded.apps),
                goals = MAX(match_stat_snapshots.goals, excluded.goals),
                assists = MAX(match_stat_snapshots.assists, excluded.assists),
                yellow_cards = MAX(match_stat_snapshots.yellow_cards, excluded.yellow_cards),
                red_cards = MAX(match_stat_snapshots.red_cards, excluded.red_cards),
                clean_sheets = MAX(match_stat_snapshots.clean_sheets, excluded.clean_sheets),
                saves = MAX(match_stat_snapshots.saves, excluded.saves),
                motm = MAX(match_stat_snapshots.motm, excluded.motm),
                avg_sum = MAX(match_stat_snapshots.avg_sum, excluded.avg_sum),
                goals_conceded = MAX(match_stat_snapshots.goals_conceded, excluded.goals_conceded)",
        )?;
        for s in samples {
            s_stmt.execute(rusqlite::params![
                season_label,
                s.ea_player_id,
                s.comp_id,
                s.apps,
                s.goals,
                s.assists,
                s.yellow_cards,
                s.red_cards,
                s.clean_sheets,
                s.saves,
                s.motm,
                s.avg_sum,
                s.goals_conceded,
            ])?;
        }
    }

    tx.commit()?;
    Ok(())
}

fn backfill_matches_from_player_minutes(
    conn: &mut rusqlite::Connection,
    season_label: &str,
    user_team_name: &str,
    squad: &[bridge::LiveSquadPlayer],
    fixtures: &[bridge::LiveFixture],
) -> Result<(), AppError> {
    use std::collections::{BTreeMap, HashSet};
    let mut existing_dates: HashSet<i64> = HashSet::new();
    {
        let mut stmt = conn.prepare(
            "SELECT DISTINCT match_date_int FROM played_matches WHERE season_label = ?1",
        )?;
        let rows = stmt.query_map([season_label], |r| r.get::<_, i64>(0))?;
        for r in rows.flatten() {
            existing_dates.insert(r);
        }
    }

    let mut by_date: BTreeMap<i64, Vec<(&bridge::LiveSquadPlayer, &bridge::LiveMatchMinuteEntry)>> =
        BTreeMap::new();
    for p in squad {
        for mm in &p.match_minutes {
            if mm.date_int > 0 && mm.mins > 0 {
                by_date.entry(mm.date_int).or_default().push((p, mm));
            }
        }
    }
    if by_date.is_empty() {
        return Ok(());
    }

    let tx = conn.transaction()?;
    for (d_int, entries) in by_date {
        if existing_dates.contains(&d_int) {
            // Si el partido ya existe (pmrh_backfill o real), asegurar al menos los minutos de quienes faltasen
            if let Ok(match_id) = tx.query_row::<i64, _, _>(
                "SELECT id FROM played_matches
                 WHERE season_label = ?1 AND match_date_int = ?2
                 ORDER BY comp_id DESC LIMIT 1",
                rusqlite::params![season_label, d_int],
                |r| r.get(0),
            ) {
                let mut u_stmt = tx.prepare(
                    "UPDATE played_match_players
                     SET minutes_played = CASE WHEN minutes_played <= 0 THEN ?1 ELSE MAX(minutes_played, ?1) END,
                         rating = COALESCE(rating, ?2),
                         position_id = COALESCE(position_id, ?3)
                     WHERE match_id = ?4 AND ea_player_id = ?5",
                )?;
                for (p, mm) in entries {
                    let _ = u_stmt.execute(rusqlite::params![
                        mm.mins,
                        mm.rating,
                        mm.position.or(p.position_id),
                        match_id,
                        p.playerid,
                    ]);
                }
            }
            continue;
        }

        let date_str = format_date_int_es(d_int);
        let y = d_int / 10000;
        let m = (d_int % 10000) / 100;
        let d = d_int % 100;
        let fx_match = fixtures
            .iter()
            .find(|fx| fx.year == y && fx.month == m && fx.day == d);
        let (comp_name, home_name, away_name, is_home_val) = if let Some(fx) = fx_match {
            (
                fx.comp_name.clone(),
                fx.home_name.clone(),
                fx.away_name.clone(),
                Some(if fx.is_home { 1_i64 } else { 0_i64 }),
            )
        } else {
            (
                "Partido disputado".to_string(),
                user_team_name.to_string(),
                "Historial de minutos".to_string(),
                None,
            )
        };

        tx.execute(
            "INSERT OR IGNORE INTO played_matches (
                season_label, match_date_int, match_date, comp_id, comp_name,
                user_team_name, home_team_name, away_team_name,
                user_goals, opp_goals, is_home, source
             ) VALUES (?1, ?2, ?3, 0, ?4, ?5, ?6, ?7, NULL, NULL, ?8, 'pmrh_backfill')",
            rusqlite::params![
                season_label,
                d_int,
                date_str,
                comp_name,
                user_team_name,
                home_name,
                away_name,
                is_home_val,
            ],
        )?;
        let match_id: i64 = tx.query_row(
            "SELECT id FROM played_matches
             WHERE season_label = ?1 AND match_date_int = ?2 AND comp_id = 0",
            rusqlite::params![season_label, d_int],
            |r| r.get(0),
        )?;
        let mut p_stmt = tx.prepare(
            "INSERT OR IGNORE INTO played_match_players (
                match_id, ea_player_id, player_name, position_id,
                minutes_played, goals, assists, yellow_cards, red_cards,
                clean_sheets, saves, rating, is_motm
             ) VALUES (?1, ?2, ?3, ?4, ?5, 0, 0, 0, 0, 0, 0, ?6, 0)",
        )?;
        for (p, mm) in entries {
            let pname = p
                .name
                .clone()
                .unwrap_or_else(|| format!("Jugador #{}", p.playerid));
            let _ = p_stmt.execute(rusqlite::params![
                match_id,
                p.playerid,
                pname,
                mm.position.or(p.position_id),
                mm.mins,
                mm.rating,
            ]);
        }
    }
    tx.commit()?;
    Ok(())
}

fn sync_played_matches_from_state_inner(
    conn: &mut rusqlite::Connection,
    season_label: &str,
    user_team_name: &str,
    career_date: Option<&bridge::CareerDate>,
    squad: &[bridge::LiveSquadPlayer],
    fixtures: &[bridge::LiveFixture],
) -> Result<Vec<PlayedMatchRow>, AppError> {
    let derived_season = match career_date_parts(career_date) {
        Some((d, _)) if d > 20000101 => season_label_from_date_int(d),
        _ => season_label.to_string(),
    };
    let season_label = derived_season.as_str();
    {
        let tx_mm = conn.transaction()?;
        {
            let mut stmt_mm = tx_mm.prepare(
                "INSERT INTO player_match_minutes (season_label, ea_player_id, match_date_int, minsplayed, rating, position_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(season_label, ea_player_id, match_date_int) DO UPDATE SET
                    minsplayed = MAX(player_match_minutes.minsplayed, excluded.minsplayed),
                    rating = COALESCE(excluded.rating, player_match_minutes.rating),
                    position_id = COALESCE(excluded.position_id, player_match_minutes.position_id)",
            )?;
            for p in squad {
                for m in &p.match_minutes {
                    if m.date_int > 0 && m.mins > 0 {
                        let _ = stmt_mm.execute(rusqlite::params![
                            season_label,
                            p.playerid,
                            m.date_int,
                            m.mins,
                            m.rating,
                            m.position,
                        ]);
                    }
                }
            }
        }
        tx_mm.commit()?;
    }

    let mut samples: Vec<StatSampleInput> = Vec::new();
    for p in squad {
        let pname = p
            .name
            .clone()
            .unwrap_or_else(|| format!("Jugador #{}", p.playerid));
        for c in &p.comp_stats {
            if c.apps <= 0 && c.goals <= 0 && c.assists <= 0 {
                continue;
            }
            let cid = c.comp_id.unwrap_or(0);
            let avg_sum = c
                .avg_raw
                .unwrap_or_else(|| c.avg_rating.unwrap_or(0.0) * (c.apps as f64));
            samples.push(StatSampleInput {
                ea_player_id: p.playerid,
                player_name: pname.clone(),
                position_id: p.position_id,
                comp_id: cid,
                comp_name: c.comp_name.clone(),
                apps: c.apps,
                goals: c.goals,
                assists: c.assists,
                yellow_cards: c.yellow_cards,
                red_cards: c.red_cards,
                clean_sheets: c.clean_sheets,
                saves: c.saves.unwrap_or(0),
                motm: c.motm.unwrap_or(0),
                avg_sum,
                goals_conceded: c.goals_conceded.unwrap_or(0),
            });
        }
    }

    let (mut d_int, mut d_str) = career_date_parts(career_date).unwrap_or((0, String::new()));
    if d_int > 0 {
        let has_fixture_today = fixtures
            .iter()
            .any(|fx| fx.year * 10000 + fx.month * 100 + fx.day == d_int)
            || conn
                .query_row(
                    "SELECT COUNT(1) FROM career_fixtures_cache WHERE season_label = ?1 AND date_int = ?2",
                    rusqlite::params![season_label, d_int],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap_or(0)
                > 0;
        if !has_fixture_today {
            // Si avanzó al día siguiente tras el partido, usar la fecha reciente del último registro en player_match_minutes
            let recent_pmm: Option<i64> = conn
                .query_row(
                    "SELECT MAX(match_date_int) FROM player_match_minutes
                     WHERE season_label = ?1 AND match_date_int < ?2 AND match_date_int >= ?3
                       AND NOT EXISTS (
                         SELECT 1 FROM played_matches pm
                         WHERE pm.season_label = ?1 AND pm.match_date_int = player_match_minutes.match_date_int
                       )",
                    rusqlite::params![season_label, d_int, {
                        let (y, m, d) = crate::engine::inbox::civil_from_days_pub(ymd_to_days(d_int / 10000, (d_int % 10000) / 100, d_int % 100) - 3);
                        y * 10000 + m * 100 + d
                    }],
                    |r| r.get(0),
                )
                .ok()
                .flatten();
            if let Some(real_d) = recent_pmm.filter(|&v| v > 0) {
                d_int = real_d;
                d_str = format_date_int_es(real_d);
            }
        }
    }
    let cached_fx_hint: Option<(String, String, bool)> = if d_int > 0 {
        let live_hit = fixtures
            .iter()
            .find(|fx| fx.year * 10000 + fx.month * 100 + fx.day == d_int)
            .map(|fx| (fx.home_name.clone(), fx.away_name.clone(), fx.is_home));
        live_hit.or_else(|| {
            conn.query_row(
                "SELECT home_name, away_name, is_home FROM career_fixtures_cache
                 WHERE season_label = ?1 AND date_int = ?2 LIMIT 1",
                rusqlite::params![season_label, d_int],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)? != 0)),
            )
            .ok()
        })
    } else {
        None
    };
    let fx_hint = cached_fx_hint
        .as_ref()
        .map(|(hn, an, ih)| (hn.as_str(), an.as_str(), *ih));

    process_stat_samples_diff(
        conn,
        season_label,
        d_int,
        &d_str,
        user_team_name,
        "state_diff",
        &samples,
        fx_hint,
    )?;

    backfill_matches_from_player_minutes(conn, season_label, user_team_name, squad, fixtures)?;
    reconcile_orphan_state_diff_dates(conn, season_label, fixtures)?;
    let _ = sync_bg_mem_and_reconcile_db(conn, season_label, false);
    query_played_matches_inner(conn, None)
}

/// Reasigna registros `state_diff` que quedaron grabados al día siguiente de un partido
/// hacia la fecha real del `fixture` disputado (p. ej. del día 3 al día 2).
fn reconcile_orphan_state_diff_dates(
    conn: &mut rusqlite::Connection,
    season_label: &str,
    fixtures: &[bridge::LiveFixture],
) -> Result<(), AppError> {
    if fixtures.is_empty() {
        return Ok(());
    }
    let fixture_dates: std::collections::HashSet<i64> = fixtures
        .iter()
        .map(|fx| fx.year * 10000 + fx.month * 100 + fx.day)
        .filter(|&d| d > 0)
        .collect();

    let mut stmt = conn.prepare(
        "SELECT id, match_date_int, comp_id FROM played_matches
         WHERE season_label = ?1 AND source = 'state_diff'",
    )?;
    let orphans: Vec<(i64, i64, i64)> = stmt
        .query_map(rusqlite::params![season_label], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .filter_map(|r| r.ok())
        .filter(|(_, d_int, _)| *d_int > 0 && !fixture_dates.contains(d_int))
        .collect();
    drop(stmt);

    for (orphan_id, orphan_date, comp_id) in orphans {
        // Buscar un fixture disputado justo 1 o 2 días antes (cubre también cambio de mes aproximado)
        let target_fx = fixtures
            .iter()
            .filter(|fx| {
                let fd = fx.year * 10000 + fx.month * 100 + fx.day;
                fd > 0 && fd < orphan_date && date_int_to_days(orphan_date) - date_int_to_days(fd) <= 3 && fx.played
            })
            .max_by_key(|fx| fx.year * 10000 + fx.month * 100 + fx.day);

        let Some(fx) = target_fx else {
            continue;
        };
        let real_date = fx.year * 10000 + fx.month * 100 + fx.day;
        let real_date_str = format_date_int_es(real_date);
        let (ug, og) = match (fx.home_goals, fx.away_goals) {
            (Some(hg), Some(ag)) => {
                if fx.is_home { (Some(hg), Some(ag)) } else { (Some(ag), Some(hg)) }
            }
            _ => (None, None),
        };
        let is_home_i: i64 = if fx.is_home { 1 } else { 0 };

        let existing_target: Option<i64> = conn
            .query_row(
                "SELECT id FROM played_matches WHERE season_label = ?1 AND match_date_int = ?2 AND comp_id = ?3",
                rusqlite::params![season_label, real_date, comp_id],
                |r| r.get(0),
            )
            .ok();

        if let Some(target_id) = existing_target {
            if target_id != orphan_id {
                let _ = conn.execute(
                    "INSERT INTO played_match_players (
                        match_id, ea_player_id, player_name, position_id,
                        minutes_played, goals, assists, yellow_cards, red_cards,
                        clean_sheets, saves, rating, is_motm
                     )
                     SELECT ?1, ea_player_id, player_name, position_id,
                            minutes_played, goals, assists, yellow_cards, red_cards,
                            clean_sheets, saves, rating, is_motm
                     FROM played_match_players WHERE match_id = ?2
                     ON CONFLICT(match_id, ea_player_id) DO UPDATE SET
                        minutes_played = MAX(played_match_players.minutes_played, excluded.minutes_played),
                        goals = MAX(played_match_players.goals, excluded.goals),
                        assists = MAX(played_match_players.assists, excluded.assists),
                        yellow_cards = MAX(played_match_players.yellow_cards, excluded.yellow_cards),
                        red_cards = MAX(played_match_players.red_cards, excluded.red_cards),
                        clean_sheets = MAX(played_match_players.clean_sheets, excluded.clean_sheets),
                        saves = MAX(played_match_players.saves, excluded.saves),
                        rating = COALESCE(played_match_players.rating, excluded.rating),
                        is_motm = MAX(played_match_players.is_motm, excluded.is_motm)",
                    rusqlite::params![target_id, orphan_id],
                );
                let _ = conn.execute(
                    "UPDATE played_matches SET
                        home_team_name = ?2,
                        away_team_name = ?3,
                        is_home = ?4,
                        user_goals = COALESCE(user_goals, ?5),
                        opp_goals = COALESCE(opp_goals, ?6),
                        comp_name = CASE WHEN ?7 <> '' THEN ?7 ELSE comp_name END
                     WHERE id = ?1",
                    rusqlite::params![
                        target_id,
                        fx.home_name,
                        fx.away_name,
                        is_home_i,
                        ug,
                        og,
                        fx.comp_name,
                    ],
                );
                let _ = conn.execute(
                    "DELETE FROM played_matches WHERE id = ?1",
                    rusqlite::params![orphan_id],
                );
            }
        } else {
            let _ = conn.execute(
                "UPDATE played_matches SET
                    match_date_int = ?2,
                    match_date = ?3,
                    home_team_name = ?4,
                    away_team_name = ?5,
                    is_home = ?6,
                    user_goals = COALESCE(user_goals, ?7),
                    opp_goals = COALESCE(opp_goals, ?8),
                    comp_name = CASE WHEN ?9 <> '' THEN ?9 ELSE comp_name END
                 WHERE id = ?1",
                rusqlite::params![
                    orphan_id,
                    real_date,
                    real_date_str,
                    fx.home_name,
                    fx.away_name,
                    is_home_i,
                    ug,
                    og,
                    fx.comp_name,
                ],
            );
        }
    }

    // Fusionar si quedaron múltiples filas de played_matches en el mismo día (p.ej. pmrh_backfill comp_id=0 + state_diff comp_id>0)
    let mut dup_stmt = conn.prepare(
        "SELECT match_date_int FROM played_matches
         WHERE season_label = ?1
         GROUP BY match_date_int HAVING COUNT(*) > 1",
    )?;
    let dup_dates: Vec<i64> = dup_stmt
        .query_map(rusqlite::params![season_label], |r| r.get(0))?
        .filter_map(|r| r.ok())
        .collect();
    drop(dup_stmt);

    for d_int in dup_dates {
        let mut r_stmt = conn.prepare(
            "SELECT id, comp_id FROM played_matches
             WHERE season_label = ?1 AND match_date_int = ?2
             ORDER BY CASE WHEN comp_id > 0 THEN 0 ELSE 1 END, id ASC",
        )?;
        let ids: Vec<(i64, i64)> = r_stmt
            .query_map(rusqlite::params![season_label, d_int], |r| Ok((r.get(0)?, r.get(1)?)))?
            .filter_map(|r| r.ok())
            .collect();
        drop(r_stmt);
        // Solo fusionar placeholders pmrh_backfill (comp_id=0) en el acta real;
        // dos partidos reales el mismo día (liga + copa) no se fusionan.
        let has_real = ids.iter().any(|(_, c)| *c > 0);
        if ids.len() > 1 && has_real {
            let keep_id = ids[0].0;
            for (drop_id, drop_comp) in ids.into_iter().skip(1) {
                if drop_comp > 0 {
                    continue;
                }
                let _ = conn.execute(
                    "INSERT INTO played_match_players (
                        match_id, ea_player_id, player_name, position_id,
                        minutes_played, goals, assists, yellow_cards, red_cards,
                        clean_sheets, saves, rating, is_motm
                     )
                     SELECT ?1, ea_player_id, player_name, position_id,
                            minutes_played, goals, assists, yellow_cards, red_cards,
                            clean_sheets, saves, rating, is_motm
                     FROM played_match_players WHERE match_id = ?2
                     ON CONFLICT(match_id, ea_player_id) DO UPDATE SET
                        minutes_played = MAX(played_match_players.minutes_played, excluded.minutes_played),
                        goals = MAX(played_match_players.goals, excluded.goals),
                        assists = MAX(played_match_players.assists, excluded.assists),
                        yellow_cards = MAX(played_match_players.yellow_cards, excluded.yellow_cards),
                        red_cards = MAX(played_match_players.red_cards, excluded.red_cards),
                        clean_sheets = MAX(played_match_players.clean_sheets, excluded.clean_sheets),
                        saves = MAX(played_match_players.saves, excluded.saves),
                        rating = COALESCE(played_match_players.rating, excluded.rating),
                        is_motm = MAX(played_match_players.is_motm, excluded.is_motm)",
                    rusqlite::params![keep_id, drop_id],
                );
                let _ = conn.execute(
                    "UPDATE played_matches SET
                        user_goals = COALESCE(user_goals, (SELECT user_goals FROM played_matches WHERE id = ?2)),
                        opp_goals = COALESCE(opp_goals, (SELECT opp_goals FROM played_matches WHERE id = ?2)),
                        home_team_name = CASE WHEN home_team_name = '' THEN COALESCE((SELECT home_team_name FROM played_matches WHERE id = ?2), '') ELSE home_team_name END,
                        away_team_name = CASE WHEN away_team_name = '' THEN COALESCE((SELECT away_team_name FROM played_matches WHERE id = ?2), '') ELSE away_team_name END
                     WHERE id = ?1",
                    rusqlite::params![keep_id, drop_id],
                );
                let _ = conn.execute("DELETE FROM played_matches WHERE id = ?1", rusqlite::params![drop_id]);
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn sync_career_fixtures_cache(
    state: State<'_, AppState>,
    season_label: String,
    fixtures: Vec<bridge::LiveFixture>,
) -> Result<Vec<bridge::LiveFixture>, AppError> {
    let _perf = crate::logger::PerfGuard::new("cmd", "sync_career_fixtures_cache");
    validate_season_label(&season_label)?;
    let mut guard = lock_db(&state)?;
    let conn = guard.as_mut().ok_or(AppError::NoCareerOpen)?;
    upsert_and_reconcile_calendar_fixtures(conn, &season_label, &fixtures)?;
    let _ = sync_bg_mem_and_reconcile_db(conn, &season_label, false);
    let _ = reconcile_calendar_reschedules_and_aliases(conn, &season_label, None);
    query_career_fixtures_cache(conn, &season_label)
}

#[tauri::command]
pub fn update_calendar_fixture(
    state: State<'_, AppState>,
    season_label: String,
    old_date_int: i64,
    home_team_id: i64,
    away_team_id: i64,
    new_date_int: i64,
    match_time: Option<String>,
    comp_name: String,
    home_goals: Option<i64>,
    away_goals: Option<i64>,
    played: bool,
) -> Result<Vec<bridge::LiveFixture>, AppError> {
    validate_season_label(&season_label)?;
    let mut guard = lock_db(&state)?;
    let conn = guard.as_mut().ok_or(AppError::NoCareerOpen)?;

    let y = new_date_int / 10000;
    let m = (new_date_int % 10000) / 100;
    let d = new_date_int % 100;
    let hg = if played { home_goals } else { None };
    let ag = if played { away_goals } else { None };
    let played_i: i64 = if played { 1 } else { 0 };

    conn.execute(
        "UPDATE career_fixtures_cache
         SET date_int = ?5, day = ?6, month = ?7, year = ?8,
             match_time = ?9, comp_name = ?10,
             home_goals = ?11, away_goals = ?12, played = ?13, is_manual = 1
         WHERE season_label = ?1 AND date_int = ?2 AND home_team_id = ?3 AND away_team_id = ?4",
        rusqlite::params![
            season_label,
            old_date_int,
            home_team_id,
            away_team_id,
            new_date_int,
            d,
            m,
            y,
            match_time,
            comp_name,
            hg,
            ag,
            played_i,
        ],
    )?;

    // Sincronizar también en played_matches si existía un acta vinculada en esa fecha
    let fixture_row: Option<(i64, String, String)> = conn
        .query_row(
            "SELECT is_home, home_name, away_name FROM career_fixtures_cache
             WHERE season_label = ?1 AND date_int = ?2 AND home_team_id = ?3 AND away_team_id = ?4",
            rusqlite::params![season_label, new_date_int, home_team_id, away_team_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();
    if let Some((ih, home_name, away_name)) = fixture_row {
        let (ug, og) = if ih != 0 { (hg, ag) } else { (ag, hg) };
        let new_date_str = format_date_int_es(new_date_int);
        let _ = conn.execute(
            "UPDATE played_matches
             SET match_date_int = ?3, match_date = ?4, comp_name = ?5,
                 user_goals = COALESCE(?6, user_goals),
                 opp_goals = COALESCE(?7, opp_goals)
             WHERE season_label = ?1 AND match_date_int = ?2
               AND home_team_name = ?8 AND away_team_name = ?9",
            rusqlite::params![season_label, old_date_int, new_date_int, new_date_str, comp_name, ug, og, home_name, away_name],
        );
    }

    query_career_fixtures_cache(conn, &season_label)
}

#[derive(Debug, Deserialize)]
pub struct ManualFixturePlayerStat {
    pub playerid: i64,
    pub name: String,
    pub position_id: Option<i64>,
    pub minutes_played: i64,
    pub goals: i64,
    pub assists: i64,
    pub yellow_cards: i64,
    pub red_cards: i64,
    pub clean_sheets: i64,
    pub saves: i64,
    pub rating: Option<f64>,
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn add_manual_calendar_fixture(
    state: State<'_, AppState>,
    season_label: String,
    date_int: i64,
    match_time: Option<String>,
    comp_name: String,
    comp_id: i64,
    user_team_id: i64,
    user_team_name: String,
    rival_team_id: i64,
    rival_name: String,
    is_home: bool,
    home_goals: Option<i64>,
    away_goals: Option<i64>,
    played: bool,
    player_stats: Vec<ManualFixturePlayerStat>,
) -> Result<Vec<bridge::LiveFixture>, AppError> {
    validate_season_label(&season_label)?;
    let mut guard = lock_db(&state)?;
    let conn = guard.as_mut().ok_or(AppError::NoCareerOpen)?;

    let y = date_int / 10000;
    let m = (date_int % 10000) / 100;
    let d = date_int % 100;
    let (hid, hname, aid, aname) = if is_home {
        (user_team_id, user_team_name.clone(), rival_team_id, rival_name.clone())
    } else {
        (rival_team_id, rival_name.clone(), user_team_id, user_team_name.clone())
    };
    let hg = if played { home_goals } else { None };
    let ag = if played { away_goals } else { None };
    let played_i: i64 = if played { 1 } else { 0 };
    let is_home_i: i64 = if is_home { 1 } else { 0 };

    conn.execute(
        "INSERT INTO career_fixtures_cache (
            season_label, date_int, home_team_id, away_team_id,
            day, month, year, match_time, home_name, away_name,
            comp_name, is_home, home_goals, away_goals, played, is_manual
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, 1)
         ON CONFLICT(season_label, date_int, home_team_id, away_team_id) DO UPDATE SET
            match_time = COALESCE(excluded.match_time, career_fixtures_cache.match_time),
            home_name = excluded.home_name,
            away_name = excluded.away_name,
            comp_name = excluded.comp_name,
            is_home = excluded.is_home,
            home_goals = excluded.home_goals,
            away_goals = excluded.away_goals,
            played = excluded.played,
            is_manual = 1",
        rusqlite::params![
            season_label,
            date_int,
            hid,
            aid,
            d,
            m,
            y,
            match_time,
            hname,
            aname,
            comp_name,
            is_home_i,
            hg,
            ag,
            played_i,
        ],
    )?;

    if played {
        let (ug, og) = if is_home { (hg, ag) } else { (ag, hg) };
        let date_str = format_date_int_es(date_int);
        conn.execute(
            "INSERT INTO played_matches (
                season_label, match_date_int, match_date, comp_id, comp_name,
                user_team_name, home_team_name, away_team_name,
                user_goals, opp_goals, is_home, source
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'manual')
             ON CONFLICT(season_label, match_date_int, comp_id) DO UPDATE SET
                comp_name = excluded.comp_name,
                home_team_name = excluded.home_team_name,
                away_team_name = excluded.away_team_name,
                user_goals = COALESCE(excluded.user_goals, played_matches.user_goals),
                opp_goals = COALESCE(excluded.opp_goals, played_matches.opp_goals),
                is_home = excluded.is_home",
            rusqlite::params![
                season_label,
                date_int,
                date_str,
                comp_id,
                comp_name,
                user_team_name,
                hname,
                aname,
                ug,
                og,
                is_home_i,
            ],
        )?;
        let match_id: i64 = conn.query_row(
            "SELECT id FROM played_matches WHERE season_label = ?1 AND match_date_int = ?2 AND comp_id = ?3",
            rusqlite::params![season_label, date_int, comp_id],
            |r| r.get(0),
        )?;

        if !player_stats.is_empty() {
            let mut stmt_p = conn.prepare(
                "INSERT INTO played_match_players (
                    match_id, ea_player_id, player_name, position_id,
                    minutes_played, goals, assists, yellow_cards, red_cards,
                    clean_sheets, saves, rating, is_motm
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 0)
                 ON CONFLICT(match_id, ea_player_id) DO UPDATE SET
                    minutes_played = MAX(played_match_players.minutes_played, excluded.minutes_played),
                    goals = MAX(played_match_players.goals, excluded.goals),
                    assists = MAX(played_match_players.assists, excluded.assists),
                    yellow_cards = MAX(played_match_players.yellow_cards, excluded.yellow_cards),
                    red_cards = MAX(played_match_players.red_cards, excluded.red_cards),
                    clean_sheets = MAX(played_match_players.clean_sheets, excluded.clean_sheets),
                    saves = MAX(played_match_players.saves, excluded.saves),
                    rating = COALESCE(excluded.rating, played_match_players.rating)",
            )?;
            for ps in &player_stats {
                let _ = stmt_p.execute(rusqlite::params![
                    match_id,
                    ps.playerid,
                    ps.name,
                    ps.position_id,
                    ps.minutes_played,
                    ps.goals,
                    ps.assists,
                    ps.yellow_cards,
                    ps.red_cards,
                    ps.clean_sheets,
                    ps.saves,
                    ps.rating,
                ]);
            }
        }
    }

    query_career_fixtures_cache(conn, &season_label)
}

fn sanitize_euro_league_phase(lg: &mut bridge::LiveLeagueStanding) {
    if !matches!(lg.league_id, 223 | 224 | 226) || lg.fixtures.is_empty() {
        return;
    }
    let phase_fixtures: Vec<bridge::LiveLeagueFixture> = lg
        .fixtures
        .iter()
        .filter(|f| f.month >= 9 || f.month == 1)
        .cloned()
        .collect();
    if phase_fixtures.is_empty() {
        return;
    }
    let had_pre_qualifiers = phase_fixtures.len() < lg.fixtures.len();
    if had_pre_qualifiers || lg.teams.len() > 36 {
        use std::collections::HashMap;
        let mut by_tid: HashMap<i64, bridge::LiveStandingTeam> = HashMap::new();
        for f in &phase_fixtures {
            by_tid.entry(f.home_team_id).or_insert_with(|| bridge::LiveStandingTeam {
                team_id: f.home_team_id,
                name: f.home_name.clone(),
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
            by_tid.entry(f.away_team_id).or_insert_with(|| bridge::LiveStandingTeam {
                team_id: f.away_team_id,
                name: f.away_name.clone(),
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
            if f.played {
                if let (Some(hg), Some(ag)) = (f.home_goals, f.away_goals) {
                    if let Some(ht) = by_tid.get_mut(&f.home_team_id) {
                        ht.played += 1;
                        ht.gf += hg;
                        ht.ga += ag;
                        ht.gd = ht.gf - ht.ga;
                        if hg > ag {
                            ht.won += 1;
                            ht.pts += 3;
                        } else if hg == ag {
                            ht.drawn += 1;
                            ht.pts += 1;
                        } else {
                            ht.lost += 1;
                        }
                    }
                    if let Some(at) = by_tid.get_mut(&f.away_team_id) {
                        at.played += 1;
                        at.gf += ag;
                        at.ga += hg;
                        at.gd = at.gf - at.ga;
                        if ag > hg {
                            at.won += 1;
                            at.pts += 3;
                        } else if ag == hg {
                            at.drawn += 1;
                            at.pts += 1;
                        } else {
                            at.lost += 1;
                        }
                    }
                }
            }
        }
        let mut ranked: Vec<bridge::LiveStandingTeam> = by_tid.into_values().collect();
        ranked.sort_by(|a, b| {
            b.pts
                .cmp(&a.pts)
                .then_with(|| b.gd.cmp(&a.gd))
                .then_with(|| b.gf.cmp(&a.gf))
                .then_with(|| a.name.cmp(&b.name))
        });
        for (idx, t) in ranked.iter_mut().enumerate() {
            t.pos = (idx + 1) as i64;
        }
        lg.teams = ranked;
        lg.fixtures = phase_fixtures;
    }
}

fn fixture_merge_key(f: &bridge::LiveLeagueFixture) -> (i64, i64, i64) {
    if f.matchday > 0 {
        (f.matchday, f.home_team_id, f.away_team_id)
    } else {
        (f.date_int, f.home_team_id, f.away_team_id)
    }
}

/// Fusiona el buffer deslizante de partidos en RAM de EA FC 25 con los partidos
/// ya archivados en `live_standings_cache`, preservando las primeras jornadas
/// cuando salen del buffer de memoria y recalculando la tabla si hay más partidos.
fn merge_live_league_with_cache(
    prev: &bridge::LiveLeagueStanding,
    next: &mut bridge::LiveLeagueStanding,
) {
    use std::collections::HashMap;

    if !prev.fixtures.is_empty() && !next.fixtures.is_empty() {
        let mut by_key: HashMap<(i64, i64, i64), bridge::LiveLeagueFixture> =
            HashMap::with_capacity(prev.fixtures.len() + next.fixtures.len());
        for f in &prev.fixtures {
            by_key.insert(fixture_merge_key(f), f.clone());
        }
        for f in &next.fixtures {
            let k = fixture_merge_key(f);
            match by_key.get_mut(&k) {
                Some(existing) => {
                    if f.played || !existing.played {
                        *existing = f.clone();
                    } else if existing.date_int == 0 && f.date_int > 0 {
                        existing.date_int = f.date_int;
                    }
                }
                None => {
                    by_key.insert(k, f.clone());
                }
            }
        }
        let mut merged: Vec<bridge::LiveLeagueFixture> = by_key.into_values().collect();
        merged.sort_by_key(|f| (f.matchday, f.date_int, f.home_team_id, f.away_team_id));

        // Recalcular tabla acumulada a partir de todos los partidos jugados fusionados
        let mut acc: HashMap<i64, (i64, i64, i64, i64, i64, i64, i64)> = HashMap::new();
        for f in &merged {
            if !f.played {
                continue;
            }
            let (Some(hg), Some(ag)) = (f.home_goals, f.away_goals) else {
                continue;
            };
            let h = acc.entry(f.home_team_id).or_default();
            h.0 += 1;
            h.4 += hg;
            h.5 += ag;
            let a = acc.entry(f.away_team_id).or_default();
            a.0 += 1;
            a.4 += ag;
            a.5 += hg;
            if hg > ag {
                let h = acc.get_mut(&f.home_team_id).unwrap();
                h.1 += 1;
                h.6 += 3;
                let a = acc.get_mut(&f.away_team_id).unwrap();
                a.3 += 1;
            } else if hg < ag {
                let a = acc.get_mut(&f.away_team_id).unwrap();
                a.1 += 1;
                a.6 += 3;
                let h = acc.get_mut(&f.home_team_id).unwrap();
                h.3 += 1;
            } else {
                acc.get_mut(&f.home_team_id).unwrap().2 += 1;
                acc.get_mut(&f.home_team_id).unwrap().6 += 1;
                acc.get_mut(&f.away_team_id).unwrap().2 += 1;
                acc.get_mut(&f.away_team_id).unwrap().6 += 1;
            }
        }
        let recalc_max_played = acc.values().map(|v| v.0).max().unwrap_or(0);
        let next_max_played = next.teams.iter().map(|t| t.played).max().unwrap_or(0);
        let prev_max_played = prev.teams.iter().map(|t| t.played).max().unwrap_or(0);
        if recalc_max_played > 0 && recalc_max_played >= next_max_played && recalc_max_played >= prev_max_played {
            for tm in &mut next.teams {
                if let Some(&(p, w, d, l, gf, ga, pts)) = acc.get(&tm.team_id) {
                    tm.played = p;
                    tm.won = w;
                    tm.drawn = d;
                    tm.lost = l;
                    tm.gf = gf;
                    tm.ga = ga;
                    tm.gd = gf - ga;
                    tm.pts = pts;
                }
            }
            next.teams.sort_by(|a, b| {
                b.pts
                    .cmp(&a.pts)
                    .then_with(|| b.gd.cmp(&a.gd))
                    .then_with(|| b.gf.cmp(&a.gf))
                    .then_with(|| a.name.cmp(&b.name))
            });
            for (idx, tm) in next.teams.iter_mut().enumerate() {
                tm.pos = (idx + 1) as i64;
            }
        }
        next.fixtures = merged;
    } else if next.fixtures.is_empty() && !prev.fixtures.is_empty() {
        next.fixtures = prev.fixtures.clone();
    }

    // Si Lua devolvió teams en 0 (sin visitar Clasificación en EA), conservar la tabla
    // acumulada previa (que ya trae los PJ reales desde fc25_mem.rs) sin perder los
    // goleadores/líderes nuevos que SÍ llegaron actualizados en `next.leaders`.
    let next_max_pj = next.teams.iter().map(|t| t.played).max().unwrap_or(0);
    let prev_max_pj = prev.teams.iter().map(|t| t.played).max().unwrap_or(0);
    if next_max_pj == 0 && prev_max_pj > 0 {
        next.teams = prev.teams.clone();
    }

    if next.leaders.scorers.is_empty() && !prev.leaders.scorers.is_empty() {
        next.leaders = prev.leaders.clone();
    }
}

/// Resuelve el `ea_team_id` del club del usuario desde la propia base de datos SQLite.
fn resolve_user_team_id_in_db(conn: &rusqlite::Connection, season_label: &str) -> Option<i64> {
    conn.query_row(
        "SELECT CASE WHEN is_home = 1 THEN home_team_id ELSE away_team_id END AS utid
         FROM career_fixtures_cache
         WHERE season_label = ?1
         GROUP BY utid
         ORDER BY COUNT(*) DESC
         LIMIT 1",
        [season_label],
        |r| r.get::<_, i64>(0),
    )
    .ok()
    .filter(|&id| id > 0)
    .or_else(|| {
        conn.query_row(
            "SELECT t.ea_team_id
             FROM played_matches pm
             JOIN teams t ON lower(t.name) = lower(pm.user_team_name)
             WHERE pm.season_label = ?1 AND t.ea_team_id IS NOT NULL
             ORDER BY pm.match_date_int DESC, pm.id DESC
             LIMIT 1",
            [season_label],
            |r| r.get::<_, i64>(0),
        )
        .ok()
        .filter(|&id| id > 0)
    })
}

/// Etiqueta de temporada ("2041/42") calculada a partir de una fecha entera AAAAMMDD.
/// La fecha del juego es la fuente de verdad: el frontend puede enviar una etiqueta de respaldo errónea.
fn season_label_from_date_int(d: i64) -> String {
    let y = d / 10000;
    let m = (d % 10000) / 100;
    let start = if m >= 7 { y } else { y - 1 };
    format!("{start}/{:02}", (start + 1) % 100)
}

/// Repara datos guardados con una temporada errónea (p. ej. "2025/26" en una carrera de 2041):
/// reetiqueta los partidos según su fecha real y elimina los restos de estadísticas fantasma.
fn repair_wrong_season_labels(conn: &mut rusqlite::Connection) -> Result<(), AppError> {
    let tx = conn.transaction()?;
    let wrong: Vec<(i64, i64, String, i64, i64)> = {
        let mut stmt = tx.prepare(
            "SELECT id, match_date_int, season_label, comp_id, 0 FROM played_matches WHERE match_date_int > 20000101",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?;
        rows.flatten()
            .filter(|(_, d, sl, _, _)| season_label_from_date_int(*d) != *sl)
            .collect()
    };
    let mut fixed = 0usize;
    for (id, d, _sl, comp_id, _) in &wrong {
        let correct = season_label_from_date_int(*d);
        let dup: i64 = tx
            .query_row(
                "SELECT COUNT(1) FROM played_matches WHERE season_label = ?1 AND match_date_int BETWEEN ?2 - 2 AND ?2 AND comp_id = ?3",
                rusqlite::params![correct, d, comp_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if dup > 0 {
            // Ya existe ese partido (mismo d\u00eda o hasta 2 d\u00edas antes, por avance de fecha) con la etiqueta correcta: descartar el duplicado erróneo
            tx.execute("DELETE FROM played_match_players WHERE match_id = ?1", [id])?;
            tx.execute("DELETE FROM played_matches WHERE id = ?1", [id])?;
        } else {
            tx.execute("UPDATE played_matches SET season_label = ?1 WHERE id = ?2", rusqlite::params![correct, id])?;
        }
        fixed += 1;
    }
    // Si no queda ningún partido real de 2025/26 pero la carrera está muy por delante, limpiar sus restos
    let latest: Option<String> = tx
        .query_row("SELECT MAX(season_label) FROM played_matches", [], |r| r.get(0))
        .ok()
        .flatten();
    let stale_left: i64 = tx
        .query_row("SELECT COUNT(1) FROM played_matches WHERE season_label = '2025/26'", [], |r| r.get(0))
        .unwrap_or(0);
    if latest.as_deref().map(|l| l > "2026/27").unwrap_or(false) && stale_left == 0 {
        for table in [
            "player_competition_stats",
            "player_season_history",
            "match_stat_snapshots",
            "player_match_minutes",
        ] {
            let _ = tx.execute(&format!("DELETE FROM {table} WHERE season_label = '2025/26'"), []);
        }
    }
    tx.commit()?;
    if fixed > 0 {
        crate::logger::info("stats", format!("Reetiquetados {fixed} partidos con temporada errónea"));
    }
    Ok(())
}

/// Repara partidos europeos (`comp_id` 91/92/93) que quedaron asignados por error a la fecha
/// de un partido de liga anterior (p.ej. PSV 5/11 guardado en 2/11 o Chelsea 26/11 en 23/11)
/// usando `career_fixtures_cache` como fuente de verdad, y conserva los minutos reales del
/// `pmrh_backfill` de la fecha europea.
fn repair_misattributed_euro_matches(conn: &mut rusqlite::Connection, season_label: &str) -> Result<(), AppError> {
    let misattributed: Vec<(i64, i64, i64, i64, String, String, String, i64)> = {
        let mut stmt = conn.prepare(
            "SELECT pm.id, pm.match_date_int, pm.comp_id, fx_uefa.date_int,
                    fx_uefa.comp_name, fx_uefa.home_name, fx_uefa.away_name, fx_uefa.is_home
             FROM played_matches pm
             JOIN career_fixtures_cache fx_dom
               ON fx_dom.season_label = pm.season_label
              AND fx_dom.date_int = pm.match_date_int
              AND fx_dom.comp_name NOT LIKE '%UEFA%'
             JOIN career_fixtures_cache fx_uefa
               ON fx_uefa.season_label = pm.season_label
              AND fx_uefa.comp_name LIKE '%UEFA%'
              AND fx_uefa.date_int > pm.match_date_int
              AND fx_uefa.date_int <= pm.match_date_int + 5
             WHERE pm.season_label = ?1
               AND pm.comp_id IN (91, 92, 93)
               AND NOT EXISTS (
                   SELECT 1 FROM played_matches pm2
                   WHERE pm2.season_label = pm.season_label
                     AND pm2.match_date_int = fx_uefa.date_int
                     AND pm2.comp_id = pm.comp_id
               )",
        )?;
        let rows = stmt.query_map([season_label], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
            ))
        })?;
        rows.flatten().collect()
    };
    if misattributed.is_empty() {
        return Ok(());
    }

    let tx = conn.transaction()?;
    for (mid, old_d, _comp_id, real_d, cname, hn, an, ih) in misattributed {
        let real_d_str = format_date_int_es(real_d);
        tx.execute(
            "UPDATE played_matches
             SET match_date_int = ?1, match_date = ?2, comp_name = ?3,
                 home_team_name = ?4, away_team_name = ?5, is_home = ?6
             WHERE id = ?7",
            rusqlite::params![real_d, real_d_str, cname, hn, an, ih, mid],
        )?;
        // Si había un placeholder pmrh_backfill en la fecha real europea, copiar sus minutos/notas reales
        // (sobrescribiendo los minutos heredados por error del partido de liga anterior) y borrarlo.
        let bf_id: Option<i64> = tx
            .query_row(
                "SELECT id FROM played_matches
                 WHERE season_label = ?1 AND match_date_int = ?2 AND comp_id = 0
                 LIMIT 1",
                rusqlite::params![season_label, real_d],
                |r| r.get(0),
            )
            .ok();
        if let Some(bf) = bf_id {
            tx.execute(
                "UPDATE played_match_players
                 SET minutes_played = COALESCE((
                         SELECT b.minutes_played FROM played_match_players b
                         WHERE b.match_id = ?1 AND b.ea_player_id = played_match_players.ea_player_id
                     ), minutes_played),
                     rating = COALESCE((
                         SELECT b.rating FROM played_match_players b
                         WHERE b.match_id = ?1 AND b.ea_player_id = played_match_players.ea_player_id
                     ), rating)
                 WHERE match_id = ?2",
                rusqlite::params![bf, mid],
            )?;
            tx.execute("DELETE FROM played_match_players WHERE match_id = ?1", [bf])?;
            tx.execute("DELETE FROM played_matches WHERE id = ?1", [bf])?;
        }
        crate::logger::info(
            "stats",
            format!("Partido europeo #{mid} movido de {old_d} a {real_d} ({hn} vs {an} · {cname})"),
        );
    }
    tx.commit()?;
    Ok(())
}

/// Reconstruye las estadísticas por competición y por club de los jugadores del usuario
/// a partir de los partidos guardados (`played_matches` + `played_match_players`).
/// Es idempotente y nunca reduce un dato ya persistido (MAX), así que cada partido nuevo
/// actualiza automáticamente los perfiles sin depender de ninguna lectura en vivo.
fn refresh_player_stats_from_matches(
    conn: &mut rusqlite::Connection,
    season_label: &str,
) -> Result<usize, AppError> {
    use std::collections::HashMap;
    if season_label.trim().is_empty() {
        return Ok(0);
    }
    repair_wrong_season_labels(conn)?;
    let _ = consolidate_supercopa_stats(conn, season_label);
    let _ = repair_misattributed_euro_matches(conn, season_label);
    struct Agg {
        pid: i64,
        name: String,
        comp_id: i64,
        comp_name: String,
        team_ea: i64,
        team_name: String,
        apps: i64,
        mins: i64,
        goals: i64,
        assists: i64,
        yc: i64,
        rc: i64,
        cs: i64,
        rating: f64,
    }
    let mut rows: Vec<Agg> = Vec::new();
    {
        // Agrupamos por team_side para sumar también goles/asistencias/tarjetas de los rivales
        // a sus propias estadísticas en player_competition_stats y player_season_history.
        let mut stmt = conn.prepare(
            "SELECT pmp.ea_player_id, MAX(pmp.player_name), pm.comp_id, MAX(pm.comp_name),
                    COALESCE((SELECT t.ea_team_id FROM teams t
                              WHERE t.name = (CASE WHEN COALESCE(pmp.team_side, 'user') = 'opp'
                                                   THEN (CASE WHEN COALESCE(pm.is_home, 1) = 1 THEN pm.away_team_name ELSE pm.home_team_name END)
                                                   ELSE pm.user_team_name END)
                                AND t.is_national_team = 0
                                AND t.gender = 0 AND t.ea_team_id IS NOT NULL LIMIT 1), 0),
                    (CASE WHEN COALESCE(pmp.team_side, 'user') = 'opp'
                          THEN (CASE WHEN COALESCE(pm.is_home, 1) = 1 THEN pm.away_team_name ELSE pm.home_team_name END)
                          ELSE pm.user_team_name END) AS resolved_team,
                    COUNT(*), SUM(pmp.minutes_played), SUM(pmp.goals), SUM(pmp.assists),
                    SUM(pmp.yellow_cards), SUM(pmp.red_cards), SUM(pmp.clean_sheets),
                    COALESCE(AVG(CASE WHEN pmp.rating > 0 THEN pmp.rating END), 0)
             FROM played_match_players pmp
             JOIN played_matches pm ON pm.id = pmp.match_id
             WHERE pm.season_label = ?1 AND pm.comp_id > 0
             GROUP BY pmp.ea_player_id, pm.comp_id, resolved_team",
        )?;
        let it = stmt.query_map([season_label], |r| {
            Ok(Agg {
                pid: r.get(0)?,
                name: r.get(1)?,
                comp_id: r.get(2)?,
                comp_name: r.get(3)?,
                team_ea: r.get(4)?,
                team_name: r.get(5)?,
                apps: r.get(6)?,
                mins: r.get(7)?,
                goals: r.get(8)?,
                assists: r.get(9)?,
                yc: r.get(10)?,
                rc: r.get(11)?,
                cs: r.get(12)?,
                rating: r.get(13)?,
            })
        })?;
        rows.extend(it.flatten());
    }
    if rows.is_empty() {
        return Ok(0);
    }

    // Nombre de competición -> id de liga usado en las clasificaciones (evita filas duplicadas)
    let mut league_by_name: HashMap<String, i64> = HashMap::new();
    if let Ok(mut q) = conn.prepare(
        "SELECT league_name, league_id FROM live_standings_cache WHERE season_label = ?1",
    ) {
        if let Ok(it) = q.query_map([season_label], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))) {
            for (n, id) in it.flatten() {
                league_by_name.insert(n, id);
            }
        }
    }

    let tx = conn.transaction()?;
    let mut touched = 0usize;
    {
        let mut up_c = tx.prepare(
            "INSERT INTO player_competition_stats (
                season_label, ea_player_id, player_name, ea_team_id, team_name,
                ea_league_id, league_name, apps, minutes_played, goals, assists, xg,
                avg_rating, yellow_cards, red_cards, clean_sheets, saved_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, datetime('now'))
             ON CONFLICT(season_label, ea_player_id, ea_team_id, ea_league_id) DO UPDATE SET
                league_name = excluded.league_name,
                minutes_played = CASE WHEN excluded.apps >= player_competition_stats.apps
                                      THEN excluded.minutes_played
                                      ELSE MAX(player_competition_stats.minutes_played, excluded.minutes_played) END,
                avg_rating = CASE WHEN excluded.avg_rating > 0 AND excluded.apps >= player_competition_stats.apps
                                  THEN excluded.avg_rating ELSE player_competition_stats.avg_rating END,
                apps = MAX(player_competition_stats.apps, excluded.apps),
                goals = MAX(player_competition_stats.goals, excluded.goals),
                assists = MAX(player_competition_stats.assists, excluded.assists),
                xg = MAX(player_competition_stats.xg, excluded.xg),
                yellow_cards = MAX(player_competition_stats.yellow_cards, excluded.yellow_cards),
                red_cards = MAX(player_competition_stats.red_cards, excluded.red_cards),
                clean_sheets = MAX(player_competition_stats.clean_sheets, excluded.clean_sheets),
                saved_at = datetime('now')",
        )?;
        let mut by_club: HashMap<(i64, i64), (String, String, i64, i64, i64, i64, i64, i64, i64, f64, f64)> =
            HashMap::new();
        for a in &rows {
            if a.team_ea <= 0 {
                continue;
            }
            // Supercopa de España: un único id (90056) aunque EA la llame `Supercopa` (comp 1225) en partidos/RAM.
            let is_es_supercup = {
                let low = a.comp_name.to_lowercase();
                low.contains("supercopa") && !low.contains("europa") && !low.contains("uefa")
            };
            let lid = if is_es_supercup {
                90056
            } else {
                league_by_name.get(&a.comp_name).copied().unwrap_or(a.comp_id)
            };
            let comp_label: &str = if is_es_supercup { "Supercopa de España" } else { &a.comp_name };
            let xg = ((a.goals as f64 * 0.88 + a.assists as f64 * 0.14) * 100.0).round() / 100.0;
            up_c.execute(rusqlite::params![
                season_label, a.pid, a.name, a.team_ea, a.team_name, lid, comp_label,
                a.apps, a.mins, a.goals, a.assists, xg, a.rating, a.yc, a.rc, a.cs,
            ])?;
            touched += 1;
            let e = by_club.entry((a.pid, a.team_ea)).or_insert((
                a.name.clone(), a.team_name.clone(), 0, 0, 0, 0, 0, 0, 0, 0.0, 0.0,
            ));
            e.2 += a.apps;
            e.3 += a.mins;
            e.4 += a.goals;
            e.5 += a.assists;
            e.6 += a.yc;
            e.7 += a.rc;
            e.8 += a.cs;
            e.9 += a.rating * a.apps as f64; // nota ponderada por partidos
            e.10 += xg;
        }
        // Totales por club de la temporada (pestaña "Histórico en Clubes")
        let mut up_h = tx.prepare(
            "INSERT INTO player_season_history (
                season_label, ea_player_id, player_name, ea_team_id, team_name,
                ovr, apps, minutes_played, goals, assists, xg, avg_rating,
                yellow_cards, red_cards, clean_sheets, saved_at
             ) VALUES (?1, ?2, ?3, ?4, ?5,
                COALESCE((SELECT ovr FROM players WHERE ea_player_id = ?2 LIMIT 1), 0),
                ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, datetime('now'))
             ON CONFLICT(season_label, ea_player_id, ea_team_id) DO UPDATE SET
                minutes_played = CASE WHEN excluded.apps >= player_season_history.apps
                                      THEN excluded.minutes_played
                                      ELSE MAX(player_season_history.minutes_played, excluded.minutes_played) END,
                avg_rating = CASE WHEN excluded.avg_rating > 0 AND excluded.apps >= player_season_history.apps
                                  THEN excluded.avg_rating ELSE player_season_history.avg_rating END,
                apps = MAX(player_season_history.apps, excluded.apps),
                goals = MAX(player_season_history.goals, excluded.goals),
                assists = MAX(player_season_history.assists, excluded.assists),
                xg = MAX(player_season_history.xg, excluded.xg),
                yellow_cards = MAX(player_season_history.yellow_cards, excluded.yellow_cards),
                red_cards = MAX(player_season_history.red_cards, excluded.red_cards),
                clean_sheets = MAX(player_season_history.clean_sheets, excluded.clean_sheets),
                saved_at = datetime('now')",
        )?;
        for ((pid, team_ea), v) in by_club {
            let avg = if v.2 > 0 { v.9 / v.2 as f64 } else { 0.0 };
            up_h.execute(rusqlite::params![
                season_label, pid, v.0, team_ea, v.1, v.2, v.3, v.4, v.5, v.10, avg, v.6, v.7, v.8,
            ])?;
        }
    }
    tx.commit()?;
    let _ = consolidate_supercopa_stats(conn, season_label);
    crate::logger::info("stats", format!("Stats de jugadores reconstruidas desde partidos: {touched} filas"));
    Ok(touched)
}

/// Unifica la Supercopa de España en `player_competition_stats` y arregla la contaminación histórica:
/// - `ea_league_id = 225` con jugadores de clubes ajenos a la Supercopa era la Conference League mal mapeada → `226`.
/// - `225` de los 4 equipos de la Supercopa y `1225` (id de competición de EA) → `90056` con MAX por campo.
pub fn consolidate_supercopa_stats(
    conn: &mut rusqlite::Connection,
    season_label: &str,
) -> Result<(), AppError> {
    use std::collections::HashSet;
    let tx = conn.transaction()?;
    // Equipos que realmente juegan la Supercopa de España (clasificación 90056).
    // El payload de EA puede traer IDs duplicados/creados (116325-116328) para
    // Barça/Madrid/Atlético/Athletic; resolvemos también por nombre al club canónico.
    let mut sc_teams: HashSet<i64> = HashSet::new();
    let mut candidate_names: Vec<String> = Vec::new();
    if let Ok(raw) = tx.query_row::<String, _, _>(
        "SELECT payload_json FROM live_standings_cache WHERE season_label = ?1 AND league_id = 90056",
        [season_label],
        |r| r.get(0),
    ) {
        if let Ok(lg) = serde_json::from_str::<bridge::LiveLeagueStanding>(&raw) {
            sc_teams.extend(lg.teams.iter().map(|t| t.team_id));
            sc_teams.extend(lg.fixtures.iter().flat_map(|f| [f.home_team_id, f.away_team_id]));
            candidate_names.extend(lg.teams.iter().map(|t| t.name.clone()));
            for f in &lg.fixtures {
                candidate_names.push(f.home_name.clone());
                candidate_names.push(f.away_name.clone());
            }
        }
    }
    if let Ok(mut st) = tx.prepare(
        "SELECT ea_team_id FROM player_competition_stats
         WHERE season_label = ?1 AND ea_league_id = 90056 AND ea_team_id > 0",
    ) {
        if let Ok(rows) = st.query_map([season_label], |r| r.get::<_, i64>(0)) {
            sc_teams.extend(rows.flatten());
        }
    }
    if let Ok(mut st) = tx.prepare(
        "SELECT home_team_name, away_team_name, user_team_name
         FROM played_matches
         WHERE season_label = ?1
           AND (comp_id IN (225, 1225, 90056) OR LOWER(comp_name) LIKE '%supercopa%')",
    ) {
        if let Ok(rows) = st.query_map([season_label], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        }) {
            for (h, a, u) in rows.flatten() {
                candidate_names.push(h);
                candidate_names.push(a);
                candidate_names.push(u);
            }
        }
    }
    for name in candidate_names {
        if name.trim().is_empty() {
            continue;
        }
        if let Ok(Some(tid)) = tx.query_row(
            "SELECT ea_team_id FROM teams
             WHERE LOWER(TRIM(name)) = LOWER(TRIM(?1))
               AND is_national_team = 0 AND COALESCE(gender, 0) = 0
               AND ea_team_id IS NOT NULL AND ea_team_id > 0
             ORDER BY ea_team_id ASC LIMIT 1",
            [&name],
            |r| r.get::<_, Option<i64>>(0),
        ) {
            sc_teams.insert(tid);
        }
    }
    // 225 ajeno a la Supercopa -> Conference League (226), fusionando con MAX
    // para no perder filas cuando el jugador ya existía en 226.
    {
        let ids: Vec<i64> = sc_teams.iter().copied().collect();
        let ph = if ids.is_empty() {
            "-1".to_string()
        } else {
            ids.iter().map(|_| "?").collect::<Vec<_>>().join(",")
        };
        let mut params: Vec<rusqlite::types::Value> = vec![season_label.to_string().into()];
        params.extend(ids.iter().map(|i| rusqlite::types::Value::Integer(*i)));
        let sql_move = format!(
            "INSERT INTO player_competition_stats (
                season_label, ea_player_id, player_name, ea_team_id, team_name, ea_league_id, league_name,
                apps, minutes_played, goals, assists, xg, avg_rating, yellow_cards, red_cards, clean_sheets, saved_at
             )
             SELECT season_label, ea_player_id, player_name, ea_team_id, team_name, 226, 'UEFA Conference League',
                    apps, minutes_played, goals, assists, xg, avg_rating, yellow_cards, red_cards, clean_sheets, datetime('now')
             FROM player_competition_stats
             WHERE season_label = ?1 AND ea_league_id = 225 AND ea_team_id NOT IN ({ph})
             ON CONFLICT(season_label, ea_player_id, ea_team_id, ea_league_id) DO UPDATE SET
                league_name = 'UEFA Conference League',
                apps = MAX(player_competition_stats.apps, excluded.apps),
                minutes_played = MAX(player_competition_stats.minutes_played, excluded.minutes_played),
                goals = MAX(player_competition_stats.goals, excluded.goals),
                assists = MAX(player_competition_stats.assists, excluded.assists),
                xg = MAX(player_competition_stats.xg, excluded.xg),
                avg_rating = CASE WHEN excluded.avg_rating > 0 THEN excluded.avg_rating ELSE player_competition_stats.avg_rating END,
                yellow_cards = MAX(player_competition_stats.yellow_cards, excluded.yellow_cards),
                red_cards = MAX(player_competition_stats.red_cards, excluded.red_cards),
                clean_sheets = MAX(player_competition_stats.clean_sheets, excluded.clean_sheets),
                saved_at = datetime('now')"
        );
        tx.execute(&sql_move, rusqlite::params_from_iter(params.iter()))?;
        let sql_del = format!(
            "DELETE FROM player_competition_stats
             WHERE season_label = ?1 AND ea_league_id = 225 AND ea_team_id NOT IN ({ph})"
        );
        tx.execute(&sql_del, rusqlite::params_from_iter(params.iter()))?;
    }
    // Resto de 225 (equipos de la Supercopa) y todo 1225 -> 90056 (MAX por campo, sin duplicar)
    tx.execute(
        "INSERT INTO player_competition_stats (
            season_label, ea_player_id, player_name, ea_team_id, team_name, ea_league_id, league_name,
            apps, minutes_played, goals, assists, xg, avg_rating, yellow_cards, red_cards, clean_sheets, saved_at
         )
         SELECT season_label, ea_player_id, player_name, ea_team_id, team_name, 90056, 'Supercopa de España',
                apps, minutes_played, goals, assists, xg, avg_rating, yellow_cards, red_cards, clean_sheets, datetime('now')
         FROM player_competition_stats
         WHERE season_label = ?1 AND ea_league_id IN (225, 1225)
         ON CONFLICT(season_label, ea_player_id, ea_team_id, ea_league_id) DO UPDATE SET
            league_name = 'Supercopa de España',
            player_name = CASE WHEN excluded.player_name != '' THEN excluded.player_name ELSE player_competition_stats.player_name END,
            team_name = CASE WHEN excluded.team_name != '' THEN excluded.team_name ELSE player_competition_stats.team_name END,
            apps = MAX(player_competition_stats.apps, excluded.apps),
            minutes_played = MAX(player_competition_stats.minutes_played, excluded.minutes_played),
            goals = MAX(player_competition_stats.goals, excluded.goals),
            assists = MAX(player_competition_stats.assists, excluded.assists),
            xg = MAX(player_competition_stats.xg, excluded.xg),
            avg_rating = CASE WHEN excluded.avg_rating > 0 THEN excluded.avg_rating ELSE player_competition_stats.avg_rating END,
            yellow_cards = MAX(player_competition_stats.yellow_cards, excluded.yellow_cards),
            red_cards = MAX(player_competition_stats.red_cards, excluded.red_cards),
            clean_sheets = MAX(player_competition_stats.clean_sheets, excluded.clean_sheets),
            saved_at = datetime('now')",
        [season_label],
    )?;
    tx.execute(
        "DELETE FROM player_competition_stats WHERE season_label = ?1 AND ea_league_id IN (225, 1225)",
        [season_label],
    )?;
    tx.execute(
        "UPDATE played_matches SET comp_id = 90056, comp_name = 'Supercopa de España'
         WHERE season_label = ?1
           AND (comp_id IN (225, 1225, 90056) OR LOWER(comp_name) IN ('supercopa', 'supercopa de españa', 'supercopa de espana'))",
        [season_label],
    )?;
    tx.commit()?;
    Ok(())
}

/// Aplica al SQLite las cláusulas y valores REALES leídos del save (`mclp`/`mlvp`).
/// Solo si el save cambió (hash) y la lectura es coherente; escribe en una transacción.
pub fn apply_save_contract_data(
    conn: &mut rusqlite::Connection,
    parsed: &bridge::fc25_save::ParsedCareerSave,
) -> Result<(usize, usize), AppError> {
    if parsed.release_clauses.len() < 200 && parsed.player_values.is_empty() {
        return Ok((0, 0)); // formato dudoso: fail-closed
    }
    let prev: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key = 'save_contract_hash'", [], |r| r.get(0))
        .ok();
    if prev.as_deref() == Some(parsed.content_hash.as_str()) {
        return Ok((0, 0));
    }
    let tx = conn.transaction()?;
    let mut n_clause = 0usize;
    let mut n_value = 0usize;
    if parsed.release_clauses.len() >= 200 {
        tx.execute("UPDATE players SET release_clause = 0", [])?;
        let mut up = tx.prepare("UPDATE players SET release_clause = ?1 WHERE ea_player_id = ?2")?;
        for c in &parsed.release_clauses {
            n_clause += up.execute(rusqlite::params![c.amount, c.player_id])?;
        }
    }
    {
        let mut up = tx.prepare(
            "UPDATE players SET market_value = ?1, market_value_real = 1 WHERE ea_player_id = ?2",
        )?;
        for (pid, val) in &parsed.player_values {
            n_value += up.execute(rusqlite::params![val, pid])?;
        }
    }
    tx.execute(
        "INSERT INTO meta (key, value) VALUES ('save_contract_hash', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [&parsed.content_hash],
    )?;
    tx.commit()?;
    crate::logger::info(
        "save",
        format!("Contratos del save: {n_clause} cláusulas y {n_value} valores reales aplicados (hash {})", parsed.content_hash),
    );
    Ok((n_clause, n_value))
}
/// Consolida SQLite como única fuente de verdad para clasificaciones y calendario:
/// 1) Si `read_external_mem` es `true` y `FC25.exe` está abierto, lee en segundo plano
///    las tablas `TournamentStage` reales en RAM (Liga, Champions, UEL, UECL...) sin
///    necesidad de entrar en la pantalla de Clasificación.
/// 2) Vuelca a `career_fixtures_cache` todos los partidos (jugados y futuros) del club
///    del usuario almacenados en cualquier competición real de `live_standings_cache`.
/// 3) Reconcilia `played_matches` con `career_fixtures_cache` y `live_standings_cache`,
///    marcando partidos jugados, completando nombres de rivales y actualizando puntos
///    si algún partido recién terminado aún no estaba contabilizado en la tabla.
fn sync_bg_mem_and_reconcile_db(
    conn: &mut rusqlite::Connection,
    season_label: &str,
    read_external_mem: bool,
) -> Result<bool, AppError> {
    use std::collections::{HashMap, HashSet};

    if season_label.trim().is_empty() {
        return Ok(false);
    }

    let mut changed_any = false;

    // Mapa de nombres de clubes desde SQLite para resolver cualquier team_id de RAM
    let mut team_names: HashMap<i64, String> = HashMap::new();
    if let Ok(mut ts) = conn.prepare("SELECT ea_team_id, name FROM teams WHERE ea_team_id IS NOT NULL") {
        if let Ok(rows) = ts.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))) {
            for (tid, nm) in rows.flatten() {
                team_names.insert(tid, nm);
            }
        }
    }

    // Cargar todas las competiciones actuales de live_standings_cache
    let mut cached_leagues: HashMap<i64, (i64, bridge::LiveLeagueStanding)> = HashMap::new();
    if let Ok(mut q) = conn.prepare(
        "SELECT league_id, has_played_data, payload_json FROM live_standings_cache WHERE season_label = ?1",
    ) {
        if let Ok(rows) = q.query_map([season_label], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
        }) {
            for (lid, has_real, raw) in rows.flatten() {
                if let Ok(lg) = serde_json::from_str::<bridge::LiveLeagueStanding>(&raw) {
                    cached_leagues.insert(lid, (has_real, lg));
                }
            }
        }
    }

    // 0) Inyectar clasificaciones y fixtures reales desde el save ManagerCareer* (solo lectura).
    // Prioridad por competición: RAM (VT_B / TournamentStage) > Save > Simulación determinista.
    if read_external_mem {
        if let Some(save_data) = bridge::fc25_save::read_latest_career_save_cached() {
            if let Err(e) = apply_save_contract_data(conn, &save_data) {
                crate::logger::warn(
                    "save",
                    format!("No se pudieron aplicar cláusulas/valores del save: {e:?}"),
                );
            }
            for sl in save_data.leagues {
                // Mapeo de códigos internos del save de FC 25 a los IDs de Touchline:
                // - C226 -> 226 (UEFA Conference League; NO usar 225 porque en EA 225 es Supercopa)
                // - C225 -> 90056 (Supercopa de España: 2 semis + final)
                // - C232 -> 90226 (UEFA Super Cup)
                let lid = match sl.ea_league_id {
                    226 => 226,
                    225 => 90056,
                    232 => 90226,
                    other => other,
                };
                // Ignorar ligas no mapeadas a nuestro catálogo de competiciones (p. ej. C900/C901 internacionales)
                let is_known_target = cached_leagues.contains_key(&lid)
                    || matches!(lid, 53 | 208 | 223 | 224 | 226 | 90056 | 90226);
                if !is_known_target {
                    continue;
                }
                let save_played_fx = sl.fixtures.iter().filter(|f| f.played).count();
                let save_total_fx = sl.fixtures.len();
                let (existing_src, existing_max_pj, existing_played_fx, existing_total_fx) =
                    match cached_leagues.get(&lid) {
                        Some((has_real, lg)) if *has_real == 1 && !lg.is_simulated => (
                            bridge::fc25_save::StandingSource::Ram,
                            lg.teams.iter().map(|t| t.played).max().unwrap_or(0),
                            lg.fixtures.iter().filter(|f| f.played).count(),
                            lg.fixtures.len(),
                        ),
                        Some((_, lg)) => (
                            bridge::fc25_save::StandingSource::Simulation,
                            lg.teams.iter().map(|t| t.played).max().unwrap_or(0),
                            lg.fixtures.iter().filter(|f| f.played).count(),
                            lg.fixtures.len(),
                        ),
                        None => (bridge::fc25_save::StandingSource::Simulation, 0, 0, 0),
                    };
                if !bridge::fc25_save::should_apply_source(
                    existing_src,
                    existing_max_pj,
                    existing_played_fx,
                    existing_total_fx,
                    bridge::fc25_save::StandingSource::Save,
                    sl.max_played,
                    save_played_fx,
                    save_total_fx,
                ) {
                    continue;
                }
                let entry = cached_leagues.entry(lid).or_insert_with(|| {
                    let lname = match lid {
                        208 => "Copa de Espana".to_string(),
                        223 => "UEFA Champions League".to_string(),
                        224 => "UEFA Europa League".to_string(),
                        226 => "UEFA Conference League".to_string(),
                        53 => "LALIGA EA SPORTS".to_string(),
                        90056 => "Supercopa de España".to_string(),
                        90226 => "UEFA Super Cup".to_string(),
                        _ => format!("Competición #{lid}"),
                    };
                    (
                        1,
                        bridge::LiveLeagueStanding {
                            league_id: lid,
                            league_name: lname,
                            is_women: false,
                            is_simulated: false,
                            teams: Vec::new(),
                            leaders: bridge::LiveLeagueLeaders::default(),
                            fixtures: Vec::new(),
                        },
                    )
                });
                let prev_clone = entry.1.clone();
                let prev_names: HashMap<i64, String> = entry
                    .1
                    .teams
                    .iter()
                    .map(|t| (t.team_id, t.name.clone()))
                    .collect();
                let mut candidate = bridge::LiveLeagueStanding {
                    league_id: lid,
                    league_name: entry.1.league_name.clone(),
                    is_women: entry.1.is_women,
                    is_simulated: false,
                    teams: sl
                        .teams
                        .iter()
                        .enumerate()
                        .map(|(i, r)| {
                            let name = prev_names
                                .get(&r.team_id)
                                .cloned()
                                .or_else(|| team_names.get(&r.team_id).cloned())
                                .unwrap_or_else(|| format!("Club #{}", r.team_id));
                            bridge::LiveStandingTeam {
                                team_id: r.team_id,
                                name,
                                pos: (i + 1) as i64,
                                played: r.played,
                                won: r.won,
                                drawn: r.drawn,
                                lost: r.lost,
                                gf: r.gf,
                                ga: r.ga,
                                gd: r.gd,
                                pts: r.pts,
                            }
                        })
                        .collect(),
                    leaders: entry.1.leaders.clone(),
                    fixtures: sl
                        .fixtures
                        .iter()
                        .map(|fx| bridge::LiveLeagueFixture {
                            pen_home: fx.pen_home,
                            pen_away: fx.pen_away,
                            winner_team_id: fx.winner_team_id,
                            matchday: fx.matchday,
                            day: fx.day,
                            month: fx.month,
                            year: fx.year,
                            date_int: fx.date_int,
                            match_time: Some(fx.match_time.clone()),
                            home_team_id: fx.home_team_id,
                            away_team_id: fx.away_team_id,
                            home_name: team_names
                                .get(&fx.home_team_id)
                                .cloned()
                                .unwrap_or_else(|| format!("Club #{}", fx.home_team_id)),
                            away_name: team_names
                                .get(&fx.away_team_id)
                                .cloned()
                                .unwrap_or_else(|| format!("Club #{}", fx.away_team_id)),
                            home_goals: fx.home_goals,
                            away_goals: fx.away_goals,
                            played: fx.played,
                        })
                        .collect(),
                };
                if prev_clone.is_simulated {
                    // No mezclar fixtures simulados antiguos con fixtures reales del save
                    entry.1 = candidate;
                } else {
                    merge_live_league_with_cache(&prev_clone, &mut candidate);
                    entry.1 = candidate;
                }
                entry.0 = 1;
                entry.1.is_simulated = false;
                changed_any = true;
            }
        }
    }

    // 1) Inyectar clasificaciones reales leídas en segundo plano desde FC25.exe
    if read_external_mem {
        let bg_stages = bridge::fc25_mem::read_live_tournament_stages();
        for st in bg_stages {
            let st_tids: HashSet<i64> = st.teams.iter().map(|t| t.team_id).collect();
            let mut target_lid = st.league_id_hint.filter(|lid| {
                if matches!(lid, 223 | 224 | 226) {
                    return true;
                }
                cached_leagues
                    .get(lid)
                    .map(|(_, lg)| !lg.is_women)
                    .unwrap_or(true)
            });

            if target_lid.is_none() {
                let mut best: Option<(i64, usize)> = None;
                for (&lid, (_, lg)) in &cached_leagues {
                    if lg.is_women || lg.teams.is_empty() {
                        continue;
                    }
                    let diff = lg.teams.len().abs_diff(st.teams.len());
                    if diff > 2 {
                        continue;
                    }
                    let overlap = lg.teams.iter().filter(|t| st_tids.contains(&t.team_id)).count();
                    if overlap * 4 >= st.teams.len() * 3
                        && best.map(|(_, b_ov)| overlap > b_ov).unwrap_or(true)
                    {
                        best = Some((lid, overlap));
                    }
                }
                target_lid = best.map(|(lid, _)| lid);
            }

            let Some(lid) = target_lid else {
                continue;
            };

            let st_sum_pld: i64 = st.teams.iter().map(|t| t.played).sum();
            let entry = cached_leagues.entry(lid).or_insert_with(|| {
                let lname = match lid {
                    223 => "UEFA Champions League".to_string(),
                    224 => "UEFA Europa League".to_string(),
                    226 => "UEFA Conference League".to_string(),
                    53 => "LALIGA EA SPORTS".to_string(),
                    _ => format!("Competición #{lid}"),
                };
                (
                    1,
                    bridge::LiveLeagueStanding {
                        league_id: lid,
                        league_name: lname,
                        is_women: false,
                        is_simulated: false,
                        teams: Vec::new(),
                        leaders: bridge::LiveLeagueLeaders::default(),
                        fixtures: Vec::new(),
                    },
                )
            });

            let prev_sum_pld: i64 = entry.1.teams.iter().map(|t| t.played).sum();
            let prev_len = entry.1.teams.len();
            // Si un bloque VT_B devuelve 19 de 20 filas (p. ej. 1 slot centinela), fusionar por team_id
            // para no perder nunca al club que faltaba en la lectura.
            let is_partial_update = !entry.1.teams.is_empty()
                && st.teams.len() < prev_len
                && prev_len.abs_diff(st.teams.len()) <= 2;
            let should_apply = entry.1.is_simulated
                || entry.0 == 0
                || st_sum_pld >= prev_sum_pld
                || (is_partial_update
                    && st
                        .teams
                        .iter()
                        .map(|r| r.played)
                        .max()
                        .unwrap_or(0)
                        >= entry
                            .1
                            .teams
                            .iter()
                            .map(|t| t.played)
                            .max()
                            .unwrap_or(0));
            if should_apply {
                let prev_names: HashMap<i64, String> = entry
                    .1
                    .teams
                    .iter()
                    .map(|t| (t.team_id, t.name.clone()))
                    .collect();
                let mut new_teams: Vec<bridge::LiveStandingTeam> = st
                    .teams
                    .iter()
                    .enumerate()
                    .map(|(i, r)| {
                        let name = prev_names
                            .get(&r.team_id)
                            .cloned()
                            .or_else(|| team_names.get(&r.team_id).cloned())
                            .unwrap_or_else(|| format!("Club #{}", r.team_id));
                        bridge::LiveStandingTeam {
                            team_id: r.team_id,
                            name,
                            pos: (i + 1) as i64,
                            played: r.played,
                            won: r.won,
                            drawn: r.drawn,
                            lost: r.lost,
                            gf: r.gf,
                            ga: r.ga,
                            gd: r.gd,
                            pts: r.pts,
                        }
                    })
                    .collect();
                if is_partial_update {
                    let seen: HashSet<i64> = new_teams.iter().map(|t| t.team_id).collect();
                    for prev_t in &entry.1.teams {
                        if !seen.contains(&prev_t.team_id) {
                            new_teams.push(prev_t.clone());
                        }
                    }
                }
                new_teams.sort_by(|a, b| {
                    b.pts
                        .cmp(&a.pts)
                        .then_with(|| b.gd.cmp(&a.gd))
                        .then_with(|| b.gf.cmp(&a.gf))
                        .then_with(|| a.name.cmp(&b.name))
                });
                for (idx, t) in new_teams.iter_mut().enumerate() {
                    t.pos = (idx + 1) as i64;
                }
                entry.0 = 1;
                entry.1.is_simulated = false;
                entry.1.teams = new_teams;
                changed_any = true;
            }
        }
    }

    let user_tid = resolve_user_team_id_in_db(conn, season_label);

    // 2) Volcar a career_fixtures_cache todos los partidos del usuario presentes en live_standings_cache
    if let Some(utid) = user_tid {
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO career_fixtures_cache (
                    season_label, date_int, home_team_id, away_team_id,
                    day, month, year, match_time, home_name, away_name,
                    comp_name, is_home, home_goals, away_goals, pen_home, pen_away, winner_team_id, played
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
                 ON CONFLICT(season_label, date_int, home_team_id, away_team_id) DO UPDATE SET
                    match_time = COALESCE(NULLIF(excluded.match_time, ''), career_fixtures_cache.match_time),
                    comp_name = CASE WHEN excluded.comp_name <> '' AND excluded.comp_name <> 'Competición' THEN excluded.comp_name ELSE career_fixtures_cache.comp_name END,
                    home_goals = CASE
                        WHEN excluded.pen_home IS NOT NULL AND excluded.home_goals IS NOT NULL THEN excluded.home_goals
                        WHEN excluded.played = 1 AND excluded.home_goals IS NOT NULL THEN excluded.home_goals
                        ELSE career_fixtures_cache.home_goals END,
                    away_goals = CASE
                        WHEN excluded.pen_away IS NOT NULL AND excluded.away_goals IS NOT NULL THEN excluded.away_goals
                        WHEN excluded.played = 1 AND excluded.away_goals IS NOT NULL THEN excluded.away_goals
                        ELSE career_fixtures_cache.away_goals END,
                    pen_home = COALESCE(excluded.pen_home, career_fixtures_cache.pen_home),
                    pen_away = COALESCE(excluded.pen_away, career_fixtures_cache.pen_away),
                    winner_team_id = COALESCE(excluded.winner_team_id, career_fixtures_cache.winner_team_id),
                    played = MAX(career_fixtures_cache.played, excluded.played)",
            )?;
            for (has_real, lg) in cached_leagues.values() {
                if lg.is_simulated || *has_real == 0 || lg.is_women {
                    continue;
                }
                let canon_comp = canonicalize_comp_name(&lg.league_name);
                for fx in &lg.fixtures {
                    if fx.home_team_id != utid && fx.away_team_id != utid {
                        continue;
                    }
                    let d_int = if fx.date_int > 0 {
                        fx.date_int
                    } else {
                        fx.year * 10000 + fx.month * 100 + fx.day
                    };
                    if d_int <= 0 || fx.home_team_id <= 0 || fx.away_team_id <= 0 {
                        continue;
                    }
                    let _ = stmt.execute(rusqlite::params![
                        season_label,
                        d_int,
                        fx.home_team_id,
                        fx.away_team_id,
                        fx.day,
                        fx.month,
                        fx.year,
                        fx.match_time,
                        fx.home_name,
                        fx.away_name,
                        canon_comp,
                        if fx.home_team_id == utid { 1 } else { 0 },
                        fx.home_goals,
                        fx.away_goals,
                        fx.pen_home,
                        fx.pen_away,
                        fx.winner_team_id,
                        if fx.played { 1 } else { 0 },
                    ]);
                }
            }
        }
        tx.commit()?;
        let _ = reconcile_calendar_reschedules_and_aliases(conn, season_label, None);
    }

    // 3) Cruzar played_matches con career_fixtures_cache y live_standings_cache
    let mut pm_rows: Vec<(i64, i64, i64, String, i64, i64, Option<i64>, String, String)> = Vec::new();
    if let Ok(mut pq) = conn.prepare(
        "SELECT id, match_date_int, comp_id, comp_name, user_goals, opp_goals, is_home, home_team_name, away_team_name
         FROM played_matches
         WHERE season_label = ?1 AND user_goals IS NOT NULL AND opp_goals IS NOT NULL",
    ) {
        if let Ok(rows) = pq.query_map([season_label], |r| {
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
        }) {
            for r in rows.flatten() {
                pm_rows.push(r);
            }
        }
    }

    if !pm_rows.is_empty() {
        let tx = conn.transaction()?;
        for (pm_id, pm_date, _pm_cid, _pm_cname, ug, og, pm_is_home, pm_hname, pm_aname) in &pm_rows {
            // Buscar fixture coincidente en career_fixtures_cache (mismo día o +-1 día)
            let fx_match: Option<(i64, i64, i64, String, String, i64, i64)> = tx
                .query_row(
                    "SELECT date_int, home_team_id, away_team_id, home_name, away_name, is_home, played
                     FROM career_fixtures_cache
                     WHERE season_label = ?1 AND ABS(date_int - ?2) <= 1
                     ORDER BY ABS(date_int - ?2) ASC
                     LIMIT 1",
                    rusqlite::params![season_label, pm_date],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                            r.get(6)?,
                        ))
                    },
                )
                .ok();

            if let Some((fx_d, hid, aid, hname, aname, fx_is_home, fx_played)) = fx_match {
                let is_home_bool = fx_is_home != 0 || pm_is_home == &Some(1);
                let (hg, ag) = if is_home_bool { (*ug, *og) } else { (*og, *ug) };

                if fx_played == 0 {
                    let _ = tx.execute(
                        "UPDATE career_fixtures_cache
                         SET played = 1, home_goals = ?1, away_goals = ?2
                         WHERE season_label = ?3 AND date_int = ?4 AND home_team_id = ?5 AND away_team_id = ?6",
                        rusqlite::params![hg, ag, season_label, fx_d, hid, aid],
                    );
                }

                if pm_hname == "Rival"
                    || pm_aname == "Rival"
                    || pm_aname == "Historial de minutos"
                {
                    let _ = tx.execute(
                        "UPDATE played_matches
                         SET home_team_name = ?1, away_team_name = ?2, home_team_id = ?3, away_team_id = ?4, is_home = ?5
                         WHERE id = ?6",
                        rusqlite::params![hname, aname, hid, aid, if is_home_bool { 1 } else { 0 }, pm_id],
                    );
                }

                // Asegurar que el partido también conste como jugado en live_standings_cache
                for (has_real, lg) in cached_leagues.values_mut() {
                    if lg.is_simulated || *has_real == 0 {
                        continue;
                    }
                    let mut newly_marked = false;
                    let mut team_played_in_fx_home = 0i64;
                    let mut team_played_in_fx_away = 0i64;
                    for lfx in &mut lg.fixtures {
                        let ld = if lfx.date_int > 0 {
                            lfx.date_int
                        } else {
                            lfx.year * 10000 + lfx.month * 100 + lfx.day
                        };
                        if lfx.home_team_id == hid && lfx.away_team_id == aid && (ld - fx_d).abs() <= 1 {
                            if !lfx.played || lfx.home_goals.is_none() {
                                lfx.played = true;
                                lfx.home_goals = Some(hg);
                                lfx.away_goals = Some(ag);
                                newly_marked = true;
                                changed_any = true;
                            }
                        }
                        if lfx.played {
                            if lfx.home_team_id == hid || lfx.away_team_id == hid {
                                team_played_in_fx_home += 1;
                            }
                            if lfx.home_team_id == aid || lfx.away_team_id == aid {
                                team_played_in_fx_away += 1;
                            }
                        }
                    }

                    // Si el partido aún no estaba sumado a la fila del equipo (p. ej. con el juego cerrado), sumarlo
                    let home_needs_bump = lg
                        .teams
                        .iter()
                        .find(|t| t.team_id == hid)
                        .map(|t| newly_marked || (team_played_in_fx_home > t.played))
                        .unwrap_or(false);
                    if home_needs_bump {
                        for tm in &mut lg.teams {
                            if tm.team_id == hid && team_played_in_fx_home > tm.played {
                                tm.played += 1;
                                tm.gf += hg;
                                tm.ga += ag;
                                tm.gd = tm.gf - tm.ga;
                                if hg > ag {
                                    tm.won += 1;
                                    tm.pts += 3;
                                } else if hg == ag {
                                    tm.drawn += 1;
                                    tm.pts += 1;
                                } else {
                                    tm.lost += 1;
                                }
                                changed_any = true;
                            } else if tm.team_id == aid && team_played_in_fx_away > tm.played {
                                tm.played += 1;
                                tm.gf += ag;
                                tm.ga += hg;
                                tm.gd = tm.gf - tm.ga;
                                if ag > hg {
                                    tm.won += 1;
                                    tm.pts += 3;
                                } else if ag == hg {
                                    tm.drawn += 1;
                                    tm.pts += 1;
                                } else {
                                    tm.lost += 1;
                                }
                                changed_any = true;
                            }
                        }
                        lg.teams.sort_by(|a, b| {
                            b.pts
                                .cmp(&a.pts)
                                .then_with(|| b.gd.cmp(&a.gd))
                                .then_with(|| b.gf.cmp(&a.gf))
                                .then_with(|| a.name.cmp(&b.name))
                        });
                        for (idx, t) in lg.teams.iter_mut().enumerate() {
                            t.pos = (idx + 1) as i64;
                        }
                    }
                }
            }
        }
        tx.commit()?;
    }

    if changed_any {
        let tx = conn.transaction()?;
        {
            let mut up = tx.prepare(
                "INSERT INTO live_standings_cache (
                    season_label, league_id, league_name, payload_json, has_played_data, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, datetime('now'))
                 ON CONFLICT(season_label, league_id) DO UPDATE SET
                    league_name = excluded.league_name,
                    payload_json = excluded.payload_json,
                    has_played_data = MAX(live_standings_cache.has_played_data, excluded.has_played_data),
                    updated_at = datetime('now')",
            )?;
            for (lid, (has_real, lg)) in &cached_leagues {
                if *has_real == 1 && !lg.is_simulated {
                    if let Ok(json_str) = serde_json::to_string(lg) {
                        let _ = up.execute(rusqlite::params![
                            season_label,
                            lid,
                            lg.league_name,
                            json_str,
                            1,
                        ]);
                    }
                }
            }
        }
        tx.commit()?;
    }

    Ok(changed_any)
}

#[tauri::command]
pub async fn sync_live_standings_cache(
    state: State<'_, AppState>,
    season_label: String,
    standings: Vec<bridge::LiveLeagueStanding>,
    current_date_int: Option<i64>,
    user_league_id: Option<i64>,
    enable_simulation: Option<bool>,
) -> Result<Vec<bridge::LiveLeagueStanding>, AppError> {
    let _perf = crate::logger::PerfGuard::new("cmd", "sync_live_standings_cache");
    let mut guard = lock_db(&state)?;
    let conn = guard.as_mut().ok_or(AppError::NoCareerOpen)?;

    let season_label = if season_label.trim().is_empty() {
        let resolved: Option<String> = conn
            .query_row(
                "SELECT season_label FROM live_standings_cache
                 WHERE season_label != '2025/26'
                 ORDER BY season_label DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .ok()
            .or_else(|| {
                conn.query_row(
                    "SELECT season_label FROM played_matches ORDER BY match_date_int DESC LIMIT 1",
                    [],
                    |r| r.get(0),
                )
                .ok()
            })
            .or_else(|| {
                conn.query_row(
                    "SELECT season_label FROM live_standings_cache ORDER BY season_label DESC LIMIT 1",
                    [],
                    |r| r.get(0),
                )
                .ok()
            });
        match resolved {
            Some(s) => s,
            None => return Ok(Vec::new()),
        }
    } else {
        validate_season_label(&season_label)?;
        season_label
    };

    // Si la carrera está en una temporada muy posterior y no hay partidos reales en 2025/26,
    // limpiar filas residuales generadas por fallback antes de recibir career_date.
    if season_label.as_str() > "2026/27" {
        let real_2526: i64 = conn
            .query_row(
                "SELECT COUNT(1) FROM played_matches WHERE season_label = '2025/26'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if real_2526 == 0 {
            let _ = conn.execute("DELETE FROM player_season_history WHERE season_label = '2025/26'", []);
            let _ = conn.execute("DELETE FROM player_competition_stats WHERE season_label = '2025/26'", []);
            let _ = conn.execute("DELETE FROM league_standings_history WHERE season_label = '2025/26'", []);
            let _ = conn.execute("DELETE FROM live_standings_cache WHERE season_label = '2025/26'", []);
        }
    }

    // Limpiar cualquier residuo antiguo de lid=225 contaminado con UECL/Supercopa
    let _ = conn.execute(
        "DELETE FROM live_standings_cache
         WHERE season_label = ?1 AND league_id = 225
           AND (LOWER(league_name) LIKE '%supercopa%' OR LOWER(league_name) LIKE '%uecl%' OR length(payload_json) > 5000)",
        rusqlite::params![season_label],
    );

    if !standings.is_empty() {
        let mut prev_real_map: std::collections::HashMap<i64, bridge::LiveLeagueStanding> =
            std::collections::HashMap::new();
        if let Ok(mut pq) = conn.prepare(
            "SELECT league_id, payload_json FROM live_standings_cache
             WHERE season_label = ?1 AND has_played_data = 1",
        ) {
            if let Ok(rows) = pq.query_map(rusqlite::params![season_label], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            }) {
                for row in rows.flatten() {
                    if let Ok(lg) = serde_json::from_str::<bridge::LiveLeagueStanding>(&row.1) {
                        prev_real_map.insert(row.0, lg);
                    }
                }
            }
        }

        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO live_standings_cache (
                    season_label, league_id, league_name, payload_json, has_played_data, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, datetime('now'))
                 ON CONFLICT(season_label, league_id) DO UPDATE SET
                    league_name = excluded.league_name,
                    payload_json = CASE
                        WHEN excluded.has_played_data = 1 OR live_standings_cache.has_played_data = 0
                        THEN excluded.payload_json
                        ELSE live_standings_cache.payload_json
                    END,
                    has_played_data = MAX(live_standings_cache.has_played_data, excluded.has_played_data),
                    updated_at = datetime('now')",
            )?;
            for raw_lg in &standings {
                let mut lg_clean = raw_lg.clone();
                sanitize_euro_league_phase(&mut lg_clean);
                let has_pts = lg_clean.teams.iter().any(|t| t.pts > 0);
                let has_fx_or_leaders =
                    !lg_clean.fixtures.is_empty() || !lg_clean.leaders.scorers.is_empty();
                let is_user_or_euro =
                    Some(lg_clean.league_id) == user_league_id || matches!(lg_clean.league_id, 223 | 224 | 225);
                let has_real_data = !lg_clean.is_simulated
                    && ((has_pts && has_fx_or_leaders)
                        || (is_user_or_euro
                            && (lg_clean.teams.iter().any(|t| t.played > 0)
                                || lg_clean.fixtures.iter().any(|f| f.played)
                                || !lg_clean.leaders.scorers.is_empty())));
                if has_real_data {
                    if let Some(prev_lg) = prev_real_map.get(&lg_clean.league_id) {
                        merge_live_league_with_cache(prev_lg, &mut lg_clean);
                    }
                }
                let lg = &lg_clean;
                if let Ok(json_str) = serde_json::to_string(lg) {
                    let _ = stmt.execute(rusqlite::params![
                        season_label,
                        lg.league_id,
                        lg.league_name,
                        json_str,
                        if has_real_data { 1 } else { 0 },
                    ]);
                }
            }
        }
        tx.commit()?;
    }

    // Consolidar con las tablas reales de FC25.exe en segundo plano (sin entrar en Clasificación)
    // y sincronizar todos los partidos del usuario entre live_standings_cache, career_fixtures_cache y played_matches.
    let _ = sync_bg_mem_and_reconcile_db(conn, &season_label, true);
    let _ = refresh_player_stats_from_matches(conn, &season_label);

    // Resolver fecha de corte para simulación de otras ligas
    let effective_date_int = current_date_int.filter(|&d| d > 20000101).unwrap_or_else(|| {
        let from_played = conn
            .query_row(
                "SELECT COALESCE(MAX(match_date_int), 0) FROM played_matches WHERE season_label = ?1",
                [&season_label],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0);
        if from_played > 20000101 {
            return from_played;
        }
        let from_fx = conn
            .query_row(
                "SELECT COALESCE(MAX(date_int), 0) FROM career_fixtures_cache WHERE season_label = ?1 AND played = 1",
                [&season_label],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0);
        if from_fx > 20000101 {
            return from_fx;
        }
        let start_y: i64 = season_label.split('/').next().and_then(|s| s.parse().ok()).unwrap_or(2025);
        start_y * 10000 + 1015
    });

    // Leer caché actual para detectar qué ligas extranjeras necesitan simulación TouchlineFC
    let mut existing_rows: Vec<(i64, i64, bridge::LiveLeagueStanding)> = Vec::new();
    {
    let mut q = conn.prepare(
            "SELECT league_id, has_played_data, payload_json FROM live_standings_cache
             WHERE season_label = ?1
             ORDER BY league_name ASC",
        )?;
        let rows = q.query_map(rusqlite::params![season_label], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
        })?;
        for item in rows {
            let (lid, has_real, raw) = item?;
            if let Ok(lg) = serde_json::from_str::<bridge::LiveLeagueStanding>(&raw) {
                existing_rows.push((lid, has_real, lg));
            }
        }
    }

    let sim_enabled = enable_simulation.unwrap_or(true);
    // En arranque de solo lectura sin fecha en vivo aún, devolver la caché existente al instante.
    let skip_heavy_sim_on_boot =
        !sim_enabled || (standings.is_empty() && current_date_int.is_none() && !existing_rows.is_empty());

    // Simular todas las ligas masculinas extranjeras con >= 8 clubes cuando no tengan datos reales completos de EA
    let to_simulate: Vec<(i64, bridge::LiveLeagueStanding)> = if skip_heavy_sim_on_boot {
        Vec::new()
    } else {
        existing_rows
            .iter()
            .filter(|(lid, has_real, lg)| {
                // Una liga extranjera solo se considera completa si tiene puntos Y partidos reales;
                // si se abrió una vez en RAM (0 fixtures, congelada como Bundesliga en J16), dejamos
                // que el motor la simule para que siga avanzando con jornadas y estadísticas completas.
                let has_complete_real = !lg.is_simulated
                    && *has_real == 1
                    && lg.teams.iter().any(|t| t.pts > 0)
                    && !lg.fixtures.is_empty();
                !lg.is_women
                    && Some(*lid) != user_league_id
                    && !matches!(*lid, 223 | 224 | 225 | 226 | 1003 | 1014)
                    && (!has_complete_real || lg.is_simulated)
                    && lg.teams.len() >= 8
                    && effective_date_int > 20000101
            })
            .map(|(lid, _, lg)| (*lid, lg.clone()))
            .collect()
    };

    if !to_simulate.is_empty() {
        use std::collections::HashMap;
        use crate::engine::league_sim::{simulate_league_with_stats, SimPlayerInput, SimTeamInput};

        let mut team_ovrs: HashMap<i64, i64> = HashMap::new();
        if let Ok(mut ts) = conn.prepare(
            "SELECT ea_team_id, COALESCE(ovr, 70) FROM teams WHERE ea_team_id IS NOT NULL",
        ) {
            if let Ok(rows) = ts.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))) {
                for (tid, ovr) in rows.flatten() {
                    team_ovrs.insert(tid, ovr);
                }
            }
        }

        // Fechas efectivas de llegada al club actual esta temporada (evita que fichajes de invierno
        // acumulen 19 partidos simulados de agosto–diciembre con su nuevo equipo).
        let mut joined_dates: HashMap<(i64, i64), i64> = HashMap::new();
        if let Ok(mut js) = conn.prepare(
            "SELECT ea_player_id, to_team_id, in_game_date
             FROM club_transfer_history
             WHERE season_label = ?1 AND ea_player_id IS NOT NULL AND to_team_id IS NOT NULL",
        ) {
            if let Ok(rows) = js.query_map([&season_label], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
            }) {
                for (pid, to_tid, dstr) in rows.flatten() {
                    let parts: Vec<&str> = dstr.trim().split('/').collect();
                    if parts.len() == 3 {
                        if let (Ok(d), Ok(m), Ok(y)) = (
                            parts[0].parse::<i64>(),
                            parts[1].parse::<i64>(),
                            parts[2].parse::<i64>(),
                        ) {
                            // Un acuerdo cerrado fuera de ventana (sep–dic) se hace efectivo el 1 de enero.
                            let eff = if (9..=12).contains(&m) {
                                (y + 1) * 10000 + 101
                            } else {
                                y * 10000 + m * 100 + d
                            };
                            let entry = joined_dates.entry((pid, to_tid)).or_insert(eff);
                            if eff > *entry {
                                *entry = eff;
                            }
                        }
                    }
                }
            }
        }

        let mut players_by_team: HashMap<i64, Vec<SimPlayerInput>> = HashMap::new();
        if let Ok(mut ps) = conn.prepare(
            "SELECT p.ea_player_id, p.full_name, t.ea_team_id, COALESCE(p.ovr, 68), COALESCE(p.position_id, 14)
             FROM players p
             JOIN teams t ON t.id = p.team_id
             WHERE p.ea_player_id IS NOT NULL AND t.ea_team_id IS NOT NULL",
        ) {
            if let Ok(rows) = ps.query_map([], |r| {
                let pid: i64 = r.get(0)?;
                let tid: i64 = r.get(2)?;
                Ok(SimPlayerInput {
                    ea_player_id: pid,
                    name: r.get(1)?,
                    ea_team_id: tid,
                    ovr: r.get(3)?,
                    position_id: r.get(4)?,
                    joined_date_int: joined_dates.get(&(pid, tid)).copied(),
                })
            }) {
                for p in rows.flatten() {
                    players_by_team.entry(p.ea_team_id).or_default().push(p);
                }
            }
        }

        let tx = conn.transaction()?;
        {
            let mut upd = tx.prepare(
                "UPDATE live_standings_cache SET payload_json = ?1, has_played_data = 0, updated_at = datetime('now')
                 WHERE season_label = ?2 AND league_id = ?3",
            )?;
            let mut ups_p = tx.prepare(
                "INSERT INTO player_season_history (
                    season_label, ea_player_id, player_name, ea_team_id, team_name,
                    ovr, apps, minutes_played, goals, assists, xg, avg_rating,
                    yellow_cards, red_cards, clean_sheets, saved_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, datetime('now'))
                 ON CONFLICT(season_label, ea_player_id, ea_team_id) DO UPDATE SET
                    ovr = excluded.ovr,
                    apps = excluded.apps,
                    minutes_played = excluded.minutes_played,
                    goals = excluded.goals,
                    assists = excluded.assists,
                    xg = excluded.xg,
                    avg_rating = excluded.avg_rating,
                    yellow_cards = excluded.yellow_cards,
                    red_cards = excluded.red_cards,
                    clean_sheets = excluded.clean_sheets,
                    saved_at = datetime('now')",
            )?;
            let mut ups_c = tx.prepare(
                "INSERT INTO player_competition_stats (
                    season_label, ea_player_id, player_name, ea_team_id, team_name,
                    ea_league_id, league_name, apps, minutes_played, goals, assists, xg,
                    avg_rating, yellow_cards, red_cards, clean_sheets, saved_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, datetime('now'))
                 ON CONFLICT(season_label, ea_player_id, ea_team_id, ea_league_id) DO UPDATE SET
                    league_name = excluded.league_name,
                    apps = excluded.apps,
                    minutes_played = excluded.minutes_played,
                    goals = excluded.goals,
                    assists = excluded.assists,
                    xg = excluded.xg,
                    avg_rating = excluded.avg_rating,
                    yellow_cards = excluded.yellow_cards,
                    red_cards = excluded.red_cards,
                    clean_sheets = excluded.clean_sheets,
                    saved_at = datetime('now')",
            )?;
            for (lid, lg) in &to_simulate {
                let mut sim_teams: Vec<SimTeamInput> = lg
                    .teams
                    .iter()
                    .map(|t| SimTeamInput {
                        ea_team_id: t.team_id,
                        name: t.name.clone(),
                        fallback_ovr: *team_ovrs.get(&t.team_id).unwrap_or(&70),
                        players: players_by_team.get(&t.team_id).cloned().unwrap_or_default(),
                    })
                    .collect();
                // Ordenar por ea_team_id para que el calendario simulado sea 100 % determinista
                // y la clasificación no cambie de líder en cada sincronización.
                sim_teams.sort_by_key(|t| t.ea_team_id);
                if let Some(sim_res) = simulate_league_with_stats(
                    *lid,
                    &lg.league_name,
                    &season_label,
                    effective_date_int,
                    &sim_teams,
                ) {
                    if let Ok(json_str) = serde_json::to_string(&sim_res.standing) {
                        let _ = upd.execute(rusqlite::params![json_str, season_label, lid]);
                    }
                    // Limpiar filas obsoletas de esta liga simulada (p. ej. fichajes de invierno
                    // que antes tenían partidos simulados erróneos de la primera vuelta).
                    let _ = tx.execute(
                        "DELETE FROM player_competition_stats WHERE season_label = ?1 AND ea_league_id = ?2",
                        rusqlite::params![season_label, lid],
                    );
                    for ps in &sim_res.player_stats {
                        let _ = ups_p.execute(rusqlite::params![
                            season_label,
                            ps.ea_player_id,
                            ps.player_name,
                            ps.ea_team_id,
                            ps.team_name,
                            ps.ovr,
                            ps.apps,
                            ps.minutes_played,
                            ps.goals,
                            ps.assists,
                            ps.xg,
                            ps.avg_rating,
                            ps.yellow_cards,
                            ps.red_cards,
                            ps.clean_sheets,
                        ]);
                        let _ = ups_c.execute(rusqlite::params![
                            season_label,
                            ps.ea_player_id,
                            ps.player_name,
                            ps.ea_team_id,
                            ps.team_name,
                            lid,
                            lg.league_name,
                            ps.apps,
                            ps.minutes_played,
                            ps.goals,
                            ps.assists,
                            ps.xg,
                            ps.avg_rating,
                            ps.yellow_cards,
                            ps.red_cards,
                            ps.clean_sheets,
                        ]);
                    }
                    // Eliminar filas huérfanas en player_season_history de clubes de esta liga simulada
                    // que ya no tengan ninguna competición registrada para esa temporada/club.
                    for t in &sim_teams {
                        let _ = tx.execute(
                            "DELETE FROM player_season_history
                             WHERE season_label = ?1 AND ea_team_id = ?2
                               AND NOT EXISTS (
                                 SELECT 1 FROM player_competition_stats c
                                 WHERE c.season_label = player_season_history.season_label
                                   AND c.ea_player_id = player_season_history.ea_player_id
                                   AND c.ea_team_id = player_season_history.ea_team_id
                               )",
                            rusqlite::params![season_label, t.ea_team_id],
                        );
                    }
                }
            }
        }
        tx.commit()?;
    }

    // Simular UEFA Europa League (224) y UEFA Conference League (225) si no tienen datos reales de EA
    if effective_date_int > 20000101 {
        use std::collections::{HashMap, HashSet};
        use crate::engine::league_sim::{
            advance_league_phase_from_existing, simulate_conmebol_tournament,
            simulate_euro_league_phase, SimPlayerInput, SimTeamInput,
        };
        use crate::engine::rng::hash_str;

        // 1) Avanzar partidos pendientes de UEL (224) / UECL (225) si ya existen con calendario (ej. tras los 3 partidos reales)
        if effective_date_int > 20000101 {
            let mut to_advance: Vec<bridge::LiveLeagueStanding> = existing_rows
                .iter()
                .filter(|(lid, _, lg)| {
                    (*lid == 224 || *lid == 226)
                        && lg.fixtures.iter().any(|f| !f.played && f.date_int > 0 && f.date_int <= effective_date_int)
                })
                .map(|(_, _, lg)| lg.clone())
                .collect();

            if !to_advance.is_empty() {
                let mut team_ovrs_adv: HashMap<i64, i64> = HashMap::new();
                if let Ok(mut st) = conn.prepare("SELECT ea_team_id, COALESCE(ovr, 72) FROM teams WHERE ea_team_id IS NOT NULL") {
                    if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))) {
                        for (tid, ovr) in rows.flatten() { team_ovrs_adv.insert(tid, ovr); }
                    }
                }
                let mut joined_dates_adv: HashMap<(i64, i64), i64> = HashMap::new();
                if let Ok(mut js) = conn.prepare(
                    "SELECT ea_player_id, to_team_id, in_game_date
                     FROM club_transfer_history
                     WHERE season_label = ?1 AND ea_player_id IS NOT NULL AND to_team_id IS NOT NULL",
                ) {
                    if let Ok(rows) = js.query_map([&season_label], |r| {
                        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
                    }) {
                        for (pid, to_tid, dstr) in rows.flatten() {
                            let parts: Vec<&str> = dstr.trim().split('/').collect();
                            if parts.len() == 3 {
                                if let (Ok(d), Ok(m), Ok(y)) = (
                                    parts[0].parse::<i64>(),
                                    parts[1].parse::<i64>(),
                                    parts[2].parse::<i64>(),
                                ) {
                                    let eff = if (9..=12).contains(&m) {
                                        (y + 1) * 10000 + 101
                                    } else {
                                        y * 10000 + m * 100 + d
                                    };
                                    let entry = joined_dates_adv.entry((pid, to_tid)).or_insert(eff);
                                    if eff > *entry { *entry = eff; }
                                }
                            }
                        }
                    }
                }
                let mut players_adv: HashMap<i64, Vec<SimPlayerInput>> = HashMap::new();
                if let Ok(mut ps) = conn.prepare(
                    "SELECT p.ea_player_id, p.full_name, t.ea_team_id, COALESCE(p.ovr, 68), COALESCE(p.position_id, 14)
                     FROM players p JOIN teams t ON t.id = p.team_id
                     WHERE p.ea_player_id IS NOT NULL AND t.ea_team_id IS NOT NULL",
                ) {
                    if let Ok(rows) = ps.query_map([], |r| {
                        let pid: i64 = r.get(0)?;
                        let tid: i64 = r.get(2)?;
                        Ok(SimPlayerInput {
                            ea_player_id: pid, name: r.get(1)?, ea_team_id: tid, ovr: r.get(3)?, position_id: r.get(4)?,
                            joined_date_int: joined_dates_adv.get(&(pid, tid)).copied(),
                        })
                    }) {
                        for p in rows.flatten() { players_adv.entry(p.ea_team_id).or_default().push(p); }
                    }
                }
                let tx_adv = conn.transaction()?;
                {
                    let mut upd_lg = tx_adv.prepare(
                        "UPDATE live_standings_cache SET payload_json = ?1, updated_at = datetime('now')
                         WHERE season_label = ?2 AND league_id = ?3",
                    )?;
                    let mut ups_c = tx_adv.prepare(
                        "INSERT INTO player_competition_stats (
                            season_label, ea_player_id, player_name, ea_team_id, team_name,
                            ea_league_id, league_name, apps, minutes_played, goals, assists, xg,
                            avg_rating, yellow_cards, red_cards, clean_sheets, saved_at
                         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, datetime('now'))
                         ON CONFLICT(season_label, ea_player_id, ea_team_id, ea_league_id) DO UPDATE SET
                            league_name = excluded.league_name,
                            apps = excluded.apps, minutes_played = excluded.minutes_played,
                            goals = excluded.goals, assists = excluded.assists, xg = excluded.xg,
                            avg_rating = excluded.avg_rating, yellow_cards = excluded.yellow_cards,
                            red_cards = excluded.red_cards, clean_sheets = excluded.clean_sheets,
                            saved_at = datetime('now')",
                    )?;
                    for lg in &mut to_advance {
                        let sim_teams: Vec<SimTeamInput> = lg.teams.iter().map(|t| SimTeamInput {
                            ea_team_id: t.team_id,
                            name: t.name.clone(),
                            fallback_ovr: *team_ovrs_adv.get(&t.team_id).unwrap_or(&75),
                            players: players_adv.get(&t.team_id).cloned().unwrap_or_default(),
                        }).collect();
                        if let Some(pstats) = advance_league_phase_from_existing(lg, &season_label, effective_date_int, &sim_teams) {
                            if let Ok(json_str) = serde_json::to_string(&lg) {
                                let _ = upd_lg.execute(rusqlite::params![json_str, season_label, lg.league_id]);
                            }
                            for ps in &pstats {
                                let _ = ups_c.execute(rusqlite::params![
                                    season_label, ps.ea_player_id, ps.player_name, ps.ea_team_id, ps.team_name,
                                    lg.league_id, lg.league_name, ps.apps, ps.minutes_played, ps.goals, ps.assists, ps.xg,
                                    ps.avg_rating, ps.yellow_cards, ps.red_cards, ps.clean_sheets,
                                ]);
                            }
                        }
                    }
                }
                tx_adv.commit()?;
            }
        }

        // 2) Simular CONMEBOL Libertadores (1003) y Sudamericana (1014) con formato 8 grupos de 4 + KO
        if effective_date_int > 20000101 {
            let need_conmebol = existing_rows.iter().any(|(lid, has_real, lg)| {
                (*lid == 1003 || *lid == 1014)
                    && *has_real == 0
                    && (lg.teams.len() <= 26
                        || !lg.is_simulated
                        || lg.fixtures.iter().any(|f| !f.played && f.date_int > 0 && f.date_int <= effective_date_int))
            }) || !existing_rows.iter().any(|(lid, _, _)| *lid == 1003)
                || !existing_rows.iter().any(|(lid, _, _)| *lid == 1014);

            if need_conmebol {
                let mut lib_teams: Vec<SimTeamInput> = Vec::new();
                let mut sud_teams: Vec<SimTeamInput> = Vec::new();
                let mut sa_pool: Vec<SimTeamInput> = Vec::new();
                let mut used_sa: HashSet<i64> = HashSet::new();

                if let Ok(mut st) = conn.prepare(
                    "SELECT t.ea_team_id, t.name, COALESCE(t.ovr, 70), l.ea_league_id
                     FROM teams t JOIN leagues l ON l.id = t.league_id
                     WHERE t.ea_team_id IS NOT NULL AND t.is_national_team = 0 AND t.gender = 0 AND l.gender = 0
                       AND l.ea_league_id IN (1003, 1014, 353)
                     ORDER BY COALESCE(t.ovr, 70) DESC, t.name ASC",
                ) {
                    if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))) {
                        for (tid, tname, ovr, elid) in rows.flatten() {
                            let item = SimTeamInput { ea_team_id: tid, name: tname, fallback_ovr: ovr, players: Vec::new() };
                            if elid == 1003 && used_sa.insert(tid) { lib_teams.push(item); }
                            else if elid == 1014 && used_sa.insert(tid) { sud_teams.push(item); }
                            else if elid == 353 { sa_pool.push(item); }
                        }
                    }
                }
                for item in sa_pool {
                    if lib_teams.len() < 32 && used_sa.insert(item.ea_team_id) {
                        lib_teams.push(item);
                    } else if sud_teams.len() < 32 && used_sa.insert(item.ea_team_id) {
                        sud_teams.push(item);
                    }
                }

                let mut lib_3rds: Vec<SimTeamInput> = Vec::new();
                let mut conmebol_results: Vec<(i64, String, bridge::LiveLeagueStanding)> = Vec::new();
                if let Some((res_lib, thirds)) = simulate_conmebol_tournament(
                    1003, "Libertadores", &season_label, effective_date_int, &lib_teams, None,
                ) {
                    lib_3rds = thirds;
                    conmebol_results.push((1003, "Libertadores".to_string(), res_lib.standing));
                }
                if let Some((res_sud, _)) = simulate_conmebol_tournament(
                    1014, "Sudamericana", &season_label, effective_date_int, &sud_teams,
                    if lib_3rds.is_empty() { None } else { Some(&lib_3rds) },
                ) {
                    conmebol_results.push((1014, "Sudamericana".to_string(), res_sud.standing));
                }

                if !conmebol_results.is_empty() {
                    let tx_cm = conn.transaction()?;
                    {
                        let mut ins_cm = tx_cm.prepare(
                            "INSERT INTO live_standings_cache (season_label, league_id, league_name, payload_json, has_played_data, updated_at)
                             VALUES (?1, ?2, ?3, ?4, 0, datetime('now'))
                             ON CONFLICT(season_label, league_id) DO UPDATE SET
                                league_name = excluded.league_name,
                                payload_json = CASE WHEN live_standings_cache.has_played_data = 0 THEN excluded.payload_json ELSE live_standings_cache.payload_json END,
                                updated_at = datetime('now')",
                        )?;
                        for (lid, lname, st_obj) in conmebol_results {
                            if let Ok(json_str) = serde_json::to_string(&st_obj) {
                                let _ = ins_cm.execute(rusqlite::params![season_label, lid, lname, json_str]);
                            }
                        }
                    }
                    tx_cm.commit()?;
                }
            }
        }

        let has_real_euro = |target_lid: i64| -> bool {
            existing_rows.iter().any(|(lid, has_real, lg)| {
                *lid == target_lid
                    && (*has_real == 1 || !lg.fixtures.is_empty())
                    && lg.teams.iter().any(|t| t.pts > 0)
            })
        };
        let need_uel = !has_real_euro(224);
        let need_uecl = !has_real_euro(226);

        if need_uel || need_uecl {
            let mut ucl_tids: HashSet<i64> = HashSet::new();
            for (lid, _, lg) in &existing_rows {
                if *lid == 223 {
                    for t in &lg.teams {
                        ucl_tids.insert(t.team_id);
                    }
                }
            }

            // Selección por coeficientes UEFA desde el histórico de la temporada anterior si existe
            let start_y: i64 = season_label.split('/').next().and_then(|s| s.parse().ok()).unwrap_or(2025);
            let prev_season = format!("{}/{:02}", start_y - 1, start_y % 100);
            let mut coeff_uel: Vec<(i64, String, i64, f64)> = Vec::new();
            let mut coeff_uecl: Vec<(i64, String, i64, f64)> = Vec::new();
            let mut coeff_seen: HashSet<i64> = ucl_tids.clone();

            // Cupos UEFA por liga según coeficiente: (ea_league_id, ucl_slots, uel_slots, uecl_slots)
            let uefa_slots: &[(i64, usize, usize, usize)] = &[
                (13, 4, 2, 1), (53, 4, 2, 1), (19, 4, 2, 1), (31, 4, 2, 1),
                (16, 3, 2, 1), (308, 2, 1, 1), (10, 2, 1, 1),
                (4, 1, 1, 1), (68, 1, 1, 1), (50, 1, 1, 1), (80, 1, 1, 1),
                (189, 1, 1, 1), (1, 1, 1, 1), (41, 1, 1, 1), (56, 1, 1, 1),
                (66, 1, 1, 1), (330, 1, 1, 1), (65, 1, 1, 1),
            ];
            for &(elid, ucl_n, uel_n, uecl_n) in uefa_slots {
                if let Ok(mut qh) = conn.prepare(
                    "SELECT h.ea_team_id, h.team_name, COALESCE(t.ovr, 74)
                     FROM league_standings_history h
                     LEFT JOIN teams t ON t.ea_team_id = h.ea_team_id
                     WHERE h.season_label = ?1 AND h.ea_league_id = ?2
                     ORDER BY h.pos ASC, h.pts DESC",
                ) {
                    if let Ok(rows) = qh.query_map(rusqlite::params![prev_season, elid], |r| {
                        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
                    }) {
                        let list: Vec<(i64, String, i64)> = rows.flatten().collect();
                        let mut idx = 0usize;
                        // Saltar los ya clasificados a UCL (o los primeros ucl_n)
                        let mut ucl_skip = 0usize;
                        while idx < list.len() && ucl_skip < ucl_n {
                            coeff_seen.insert(list[idx].0);
                            ucl_skip += 1;
                            idx += 1;
                        }
                        let mut uel_added = 0usize;
                        while idx < list.len() && uel_added < uel_n {
                            let (tid, tname, ovr) = list[idx].clone();
                            idx += 1;
                            if coeff_seen.insert(tid) {
                                coeff_uel.push((tid, tname, ovr, ovr as f64));
                                uel_added += 1;
                            }
                        }
                        let mut uecl_added = 0usize;
                        while idx < list.len() && uecl_added < uecl_n {
                            let (tid, tname, ovr) = list[idx].clone();
                            idx += 1;
                            if coeff_seen.insert(tid) {
                                coeff_uecl.push((tid, tname, ovr, ovr as f64));
                                uecl_added += 1;
                            }
                        }
                    }
                }
            }

            let mut euro_candidates: Vec<(i64, String, i64, f64)> = Vec::new();
        if let Ok(mut st) = conn.prepare(
                "SELECT t.ea_team_id, t.name, COALESCE(t.ovr, 70), l.id, l.country
                 FROM teams t
                 JOIN leagues l ON l.id = t.league_id
                 WHERE t.ea_team_id IS NOT NULL AND t.is_national_team = 0 AND t.gender = 0 AND l.gender = 0",
            ) {
                if let Ok(rows) = st.query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, String>(4)?,
                    ))
                }) {
                    for (tid, tname, ovr, lid_db, country) in rows.flatten() {
                        if ucl_tids.contains(&tid) || coeff_seen.contains(&tid) {
                            continue;
                        }
                        let is_euro_country = matches!(
                            country.as_str(),
                            "España" | "Spain" | "Inglaterra" | "England" | "Alemania" | "Germany"
                                | "Italia" | "Italy" | "Francia" | "France" | "Portugal"
                                | "Países Bajos" | "Netherlands" | "Bélgica" | "Belgium"
                                | "Turquía" | "Turkey" | "Türkiye" | "Escocia" | "Scotland"
                                | "Dinamarca" | "Denmark" | "Suiza" | "Switzerland"
                                | "Austria" | "Noruega" | "Norway" | "Suecia" | "Sweden"
                                | "Polonia" | "Poland" | "Irlanda" | "Ireland" | "Rumanía" | "Romania"
                        ) || matches!(
                            lid_db,
                            53 | 54 | 13 | 14 | 19 | 20 | 31 | 32 | 16 | 17 | 308 | 10 | 4 | 68 | 50 | 1 | 189 | 80 | 41 | 56 | 66 | 65 | 330
                        );
                        if is_euro_country {
                            let jitter = ((hash_str(&format!("europick:{season_label}:{tid}")) % 100) as f64) / 25.0; // 0..4 pts
                            euro_candidates.push((tid, tname, ovr, (ovr as f64) + jitter));
                        }
                    }
                }
            }
            euro_candidates.sort_by(|a, b| b.3.partial_cmp(&a.3).unwrap_or(std::cmp::Ordering::Equal));

            if euro_candidates.len() >= 16 {
                let mut players_by_team: HashMap<i64, Vec<SimPlayerInput>> = HashMap::new();
                if let Ok(mut ps) = conn.prepare(
                    "SELECT p.ea_player_id, p.full_name, t.ea_team_id, COALESCE(p.ovr, 68), COALESCE(p.position_id, 14)
                     FROM players p
                     JOIN teams t ON t.id = p.team_id
                     WHERE p.ea_player_id IS NOT NULL AND t.ea_team_id IS NOT NULL",
                ) {
                    if let Ok(rows) = ps.query_map([], |r| {
                        Ok(SimPlayerInput {
                            ea_player_id: r.get(0)?,
                            name: r.get(1)?,
                            ea_team_id: r.get(2)?,
                            ovr: r.get(3)?,
                            position_id: r.get(4)?,
                            joined_date_int: None,
                        })
                    }) {
                        for p in rows.flatten() {
                            players_by_team.entry(p.ea_team_id).or_default().push(p);
                        }
                    }
                }

                let mut uel_list = coeff_uel;
                for item in &euro_candidates {
                    if uel_list.len() >= 36 { break; }
                    if coeff_seen.insert(item.0) { uel_list.push(item.clone()); }
                }
                let mut uecl_list = coeff_uecl;
                for item in &euro_candidates {
                    if uecl_list.len() >= 36 { break; }
                    if coeff_seen.insert(item.0) { uecl_list.push(item.clone()); }
                }
                let uel_slice = uel_list.as_slice();
                let uecl_slice = uecl_list.as_slice();

                let tx = conn.transaction()?;
                {
                    let mut ins_lg = tx.prepare(
                        "INSERT INTO live_standings_cache (
                            season_label, league_id, league_name, payload_json, has_played_data, updated_at
                         ) VALUES (?1, ?2, ?3, ?4, 0, datetime('now'))
                         ON CONFLICT(season_label, league_id) DO UPDATE SET
                            league_name = excluded.league_name,
                            payload_json = CASE WHEN live_standings_cache.has_played_data = 0 THEN excluded.payload_json ELSE live_standings_cache.payload_json END,
                            updated_at = datetime('now')",
                    )?;
                    let mut ups_p = tx.prepare(
                        "INSERT INTO player_season_history (
                            season_label, ea_player_id, player_name, ea_team_id, team_name,
                            ovr, apps, minutes_played, goals, assists, xg, avg_rating,
                            yellow_cards, red_cards, clean_sheets, saved_at
                         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, datetime('now'))
                         ON CONFLICT(season_label, ea_player_id, ea_team_id) DO NOTHING",
                    )?;

                    let mut ups_c = tx.prepare(
                        "INSERT INTO player_competition_stats (
                            season_label, ea_player_id, player_name, ea_team_id, team_name,
                            ea_league_id, league_name, apps, minutes_played, goals, assists, xg,
                            avg_rating, yellow_cards, red_cards, clean_sheets, saved_at
                         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, datetime('now'))
                         ON CONFLICT(season_label, ea_player_id, ea_team_id, ea_league_id) DO UPDATE SET
                            league_name = excluded.league_name,
                            apps = excluded.apps,
                            minutes_played = excluded.minutes_played,
                            goals = excluded.goals,
                            assists = excluded.assists,
                            xg = excluded.xg,
                            avg_rating = excluded.avg_rating,
                            yellow_cards = excluded.yellow_cards,
                            red_cards = excluded.red_cards,
                            clean_sheets = excluded.clean_sheets,
                            saved_at = datetime('now')",
                    )?;

                    for (need, lid, lname, slice) in [
                        (need_uel, 224_i64, "UEFA Europa League", uel_slice),
                        (need_uecl, 226_i64, "UEFA Conference League", uecl_slice),
                    ] {
                        if !need || slice.len() < 8 {
                            continue;
                        }
                        let sim_teams: Vec<SimTeamInput> = slice
                            .iter()
                            .map(|(tid, tname, ovr, _)| SimTeamInput {
                                ea_team_id: *tid,
                                name: tname.clone(),
                                fallback_ovr: *ovr,
                                players: players_by_team.get(tid).cloned().unwrap_or_default(),
                            })
                            .collect();
                        if let Some(res) = simulate_euro_league_phase(lid, lname, &season_label, effective_date_int, &sim_teams) {
                            if let Ok(json_str) = serde_json::to_string(&res.standing) {
                                let _ = ins_lg.execute(rusqlite::params![season_label, lid, lname, json_str]);
                            }
                            for ps in &res.player_stats {
                                let _ = ups_c.execute(rusqlite::params![
                                    season_label, ps.ea_player_id, ps.player_name, ps.ea_team_id, ps.team_name,
                                    lid, lname, ps.apps, ps.minutes_played, ps.goals, ps.assists, ps.xg,
                                    ps.avg_rating, ps.yellow_cards, ps.red_cards, ps.clean_sheets,
                                ]);
                                let _ = ups_p.execute(rusqlite::params![
                                    season_label, ps.ea_player_id, ps.player_name, ps.ea_team_id, ps.team_name,
                                    ps.ovr, ps.apps, ps.minutes_played, ps.goals, ps.assists, ps.xg,
                                    ps.avg_rating, ps.yellow_cards, ps.red_cards, ps.clean_sheets,
                                ]);
                            }
                        }
                    }
                }
                tx.commit()?;
            }
        }
    }

    // Sincronizar competiciones del KO (UEFA Super Cup, Copa del Rey, Supercopa de España) desde partidos reales
    {
        use std::collections::HashMap;
        #[derive(Clone)]
        struct KoRawFx {
            day: i64,
            month: i64,
            year: i64,
            date_int: i64,
            match_time: Option<String>,
            home_id: i64,
            away_id: i64,
            home_name: String,
            away_name: String,
            comp_name: String,
            hg: Option<i64>,
            ag: Option<i64>,
            played: bool,
        }
        let mut all_ko_fx: Vec<KoRawFx> = Vec::new();
        let mut team_id_by_name: HashMap<String, i64> = HashMap::new();
        if let Ok(mut ts) = conn.prepare("SELECT ea_team_id, name FROM teams WHERE ea_team_id IS NOT NULL") {
            if let Ok(rows) = ts.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))) {
                for (tid, nm) in rows.flatten() {
                    team_id_by_name.insert(nm.to_lowercase(), tid);
                }
            }
        }
        let resolve_tid = |raw_name: &str| -> i64 {
            let low = raw_name.trim().to_lowercase();
            if let Some(&id) = team_id_by_name.get(&low) {
                return id;
            }
            let first_tok = low.split_whitespace().next().unwrap_or("");
            if first_tok.len() >= 4 {
                if let Some((_, &id)) = team_id_by_name.iter().find(|(k, _)| k.contains(first_tok)) {
                    return id;
                }
            }
            0
        };
        if let Ok(mut st) = conn.prepare(
            "SELECT match_date, match_date_int, comp_name, home_team_name, away_team_name, user_goals, opp_goals, is_home, user_team_name
             FROM played_matches WHERE season_label = ?1 ORDER BY match_date_int ASC",
        ) {
            if let Ok(rows) = st.query_map([&season_label], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                    r.get::<_, Option<i64>>(6)?,
                    r.get::<_, Option<i64>>(7)?,
                    r.get::<_, String>(8)?,
                ))
            }) {
                for (mdate, d_int, cname, hname, aname, ug, og, is_h, _uname) in rows.flatten() {
                    let parts: Vec<&str> = mdate.split('/').collect();
                    let (d, m, y) = if parts.len() == 3 {
                        (
                            parts[0].parse().unwrap_or(d_int % 100),
                            parts[1].parse().unwrap_or((d_int / 100) % 100),
                            parts[2].parse().unwrap_or(d_int / 10000),
                        )
                    } else {
                        (d_int % 100, (d_int / 100) % 100, d_int / 10000)
                    };
                    let (hg, ag) = match (ug, og) {
                        (Some(u), Some(o)) => {
                            if is_h.unwrap_or(1) != 0 { (Some(u), Some(o)) } else { (Some(o), Some(u)) }
                        }
                        _ => (None, None),
                    };
                    let hid = resolve_tid(&hname);
                    let aid = resolve_tid(&aname);
                    all_ko_fx.push(KoRawFx {
                        day: d, month: m, year: y, date_int: d_int, match_time: None,
                        home_id: hid, away_id: aid, home_name: hname, away_name: aname,
                        comp_name: cname, hg, ag, played: hg.is_some() && ag.is_some(),
                    });
                }
            }
        }
        if let Ok(mut st) = conn.prepare(
            "SELECT day, month, year, date_int, match_time, home_team_id, away_team_id, home_name, away_name, comp_name, home_goals, away_goals, played
             FROM career_fixtures_cache WHERE season_label = ?1 ORDER BY date_int ASC",
        ) {
            if let Ok(rows) = st.query_map([&season_label], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, String>(9)?,
                    r.get::<_, Option<i64>>(10)?,
                    r.get::<_, Option<i64>>(11)?,
                    r.get::<_, i64>(12)?,
                ))
            }) {
                for (d, m, y, d_int, mtime, hid, aid, hname, aname, cname, hg, ag, pl) in rows.flatten() {
                    if !all_ko_fx.iter().any(|x| x.date_int == d_int && x.home_name.eq_ignore_ascii_case(&hname) && x.away_name.eq_ignore_ascii_case(&aname)) {
                        all_ko_fx.push(KoRawFx {
                            day: d, month: m, year: y, date_int: d_int, match_time: mtime,
                            home_id: hid, away_id: aid, home_name: hname, away_name: aname,
                            comp_name: cname, hg, ag, played: pl != 0,
                        });
                    }
                }
            }
        }

        // Incluir también las eliminatorias de otros clubes ya guardadas en live_standings_cache
        // desde el save/RAM: 208 (Copa del Rey), 90056 (Supercopa de España) y 90226 (UEFA Super Cup).
        // Nota: NO leer 90055 aquí para no realimentar partidos mezclados de sincronizaciones previas.
        if let Ok(mut st) = conn.prepare(
            "SELECT league_name, payload_json FROM live_standings_cache
             WHERE season_label = ?1
               AND (league_id IN (208, 90056, 90226)
                 OR (league_id < 90000
                   AND (LOWER(league_name) LIKE '%copa de espa%'
                     OR LOWER(league_name) LIKE '%copa del rey%'
                     OR LOWER(league_name) LIKE '%supercopa de espa%'
                     OR LOWER(league_name) LIKE '%uefa super%')))",
        ) {
            if let Ok(rows) = st.query_map([&season_label], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            }) {
                for (cname, payload) in rows.flatten() {
                    if let Ok(lg) = serde_json::from_str::<bridge::LiveLeagueStanding>(&payload) {
                        for fx in lg.fixtures {
                            let dup = all_ko_fx.iter().any(|x| {
                                x.date_int == fx.date_int
                                    && x.home_name.eq_ignore_ascii_case(&fx.home_name)
                                    && x.away_name.eq_ignore_ascii_case(&fx.away_name)
                            });
                            if !dup {
                                all_ko_fx.push(KoRawFx {
                                    day: fx.day,
                                    month: fx.month,
                                    year: fx.year,
                                    date_int: fx.date_int,
                                    match_time: fx.match_time,
                                    home_id: fx.home_team_id,
                                    away_id: fx.away_team_id,
                                    home_name: fx.home_name,
                                    away_name: fx.away_name,
                                    comp_name: cname.clone(),
                                    hg: fx.home_goals,
                                    ag: fx.away_goals,
                                    played: fx.played,
                                });
                            }
                        }
                    }
                }
            }
        }
        all_ko_fx.sort_by_key(|x| (x.date_int, x.home_name.clone()));

        let ko_specs: &[(i64, &str, &[&str])] = &[
            (90226, "UEFA Super Cup", &["uefa super", "supercopa de europa", "super cup"]),
            (90055, "Copa del Rey", &["copa del rey", "copa de espa"]),
            (90056, "Supercopa de España", &["supercopa de espa", "supercopa"]),
        ];
        let tx = conn.transaction()?;
        {
            let mut ins_ko = tx.prepare(
                "INSERT INTO live_standings_cache (
                    season_label, league_id, league_name, payload_json, has_played_data, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, datetime('now'))
                 ON CONFLICT(season_label, league_id) DO UPDATE SET
                    league_name = excluded.league_name,
                    payload_json = excluded.payload_json,
                    has_played_data = excluded.has_played_data,
                    updated_at = datetime('now')",
            )?;
            for &(klid, kname, pats) in ko_specs {
                let matched: Vec<&KoRawFx> = all_ko_fx
                    .iter()
                    .filter(|fx| {
                        let low = fx.comp_name.to_lowercase();
                        // CRÍTICO: "supercopa de españa" contiene la subcadena "copa de espa",
                        // así que Copa del Rey (90055) debe excluir siempre cualquier "supercopa".
                        if klid == 90055 && low.contains("supercopa") {
                            return false;
                        }
                        if klid == 90056 && (low.contains("europa") || low.contains("uefa") || low.contains("super cup")) {
                            return false;
                        }
                        pats.iter().any(|p| low.contains(p))
                    })
                    .collect();
                let mut by_t: HashMap<i64, bridge::LiveStandingTeam> = HashMap::new();
                let mut fixtures = Vec::new();
                let mut any_played = false;
                for (idx, fx) in matched.iter().enumerate() {
                    if fx.played { any_played = true; }
                    fixtures.push(bridge::LiveLeagueFixture {
                        pen_home: None,
                        pen_away: None,
                        winner_team_id: None,
                        matchday: (idx + 1) as i64,
                        day: fx.day, month: fx.month, year: fx.year, date_int: fx.date_int,
                        match_time: fx.match_time.clone(),
                        home_team_id: fx.home_id, away_team_id: fx.away_id,
                        home_name: fx.home_name.clone(), away_name: fx.away_name.clone(),
                        home_goals: fx.hg, away_goals: fx.ag, played: fx.played,
                    });
                    for (tid, tname) in [(fx.home_id, &fx.home_name), (fx.away_id, &fx.away_name)] {
                        if tid > 0 {
                            by_t.entry(tid).or_insert_with(|| bridge::LiveStandingTeam {
                                team_id: tid, name: tname.clone(), pos: 0,
                                played: 0, won: 0, drawn: 0, lost: 0, gf: 0, ga: 0, gd: 0, pts: 0,
                            });
                        }
                    }
                    if fx.played {
                        if let (Some(hg), Some(ag)) = (fx.hg, fx.ag) {
                            if let Some(ht) = by_t.get_mut(&fx.home_id) {
                                ht.played += 1; ht.gf += hg; ht.ga += ag; ht.gd = ht.gf - ht.ga;
                                if hg > ag { ht.won += 1; ht.pts += 3; } else if hg == ag { ht.drawn += 1; ht.pts += 1; } else { ht.lost += 1; }
                            }
                            if let Some(at) = by_t.get_mut(&fx.away_id) {
                                at.played += 1; at.gf += ag; at.ga += hg; at.gd = at.gf - at.ga;
                                if ag > hg { at.won += 1; at.pts += 3; } else if ag == hg { at.drawn += 1; at.pts += 1; } else { at.lost += 1; }
                            }
                        }
                    }
                }
                let mut teams: Vec<bridge::LiveStandingTeam> = by_t.into_values().collect();
                teams.sort_by(|a, b| b.pts.cmp(&a.pts).then_with(|| b.gd.cmp(&a.gd)).then_with(|| a.name.cmp(&b.name)));
                for (i, t) in teams.iter_mut().enumerate() { t.pos = (i + 1) as i64; }
                let ko_standing = bridge::LiveLeagueStanding {
                    league_id: klid,
                    league_name: kname.to_string(),
                    is_women: false,
                    is_simulated: false,
                    teams,
                    leaders: bridge::LiveLeagueLeaders::default(),
                    fixtures,
                };
                if let Ok(json_str) = serde_json::to_string(&ko_standing) {
                    let _ = ins_ko.execute(rusqlite::params![
                        season_label,
                        klid,
                        kname,
                        json_str,
                        if any_played || !ko_standing.fixtures.is_empty() { 1 } else { 0 },
                    ]);
                }
            }
        }
        tx.commit()?;
    }

    let mut q = conn.prepare(
        "SELECT payload_json FROM live_standings_cache
         WHERE season_label = ?1
         ORDER BY league_name ASC",
    )?;
    let rows = q.query_map(rusqlite::params![season_label], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for item in rows {
        let raw = item?;
        if let Ok(mut lg) = serde_json::from_str::<bridge::LiveLeagueStanding>(&raw) {
            sanitize_euro_league_phase(&mut lg);
            out.push(lg);
        }
    }
    drop(q);

    // Persistencia incremental automática en league_standings_history y detección de campeones.
    // En llamadas de solo lectura (standings.is_empty()) evitamos reescribir ~840 filas si ya existen.
    let hist_exists: i64 = conn
        .query_row(
            "SELECT COUNT(1) FROM league_standings_history WHERE season_label = ?1",
            rusqlite::params![season_label],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let pcs_exists: i64 = conn
        .query_row(
            "SELECT COUNT(1) FROM player_competition_stats WHERE season_label = ?1",
            rusqlite::params![season_label],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let should_persist_hist = !out.is_empty() && (!standings.is_empty() || hist_exists == 0 || pcs_exists == 0);
    if should_persist_hist {
        let tx_hist = conn.transaction()?;
        {
            let mut ins_hist = tx_hist.prepare(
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
            let mut ins_champ = tx_hist.prepare(
                "INSERT OR IGNORE INTO league_champions (ea_league_id, season_label, ea_team_id, team_name)
                 VALUES (?1, ?2, ?3, ?4)",
            )?;

            for lg in &out {
                for tm in &lg.teams {
                    if tm.team_id <= 0 { continue; }
                    let _ = ins_hist.execute(rusqlite::params![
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
                    ]);
                }

                // Auto-registro de campeón al completarse la competición
                let champ: Option<(i64, String)> = if lg.league_id == 90226 {
                    // UEFA Super Cup: partido único
                    lg.fixtures.iter().find_map(|fx| {
                        if !fx.played { return None; }
                        let (hg, ag) = (fx.home_goals?, fx.away_goals?);
                        if hg > ag && fx.home_team_id > 0 {
                            Some((fx.home_team_id, fx.home_name.clone()))
                        } else if ag > hg && fx.away_team_id > 0 {
                            Some((fx.away_team_id, fx.away_name.clone()))
                        } else {
                            None
                        }
                    })
                } else if lg.league_id == 90056 || lg.league_id == 90055 {
                    let all_done = !lg.fixtures.is_empty() && lg.fixtures.iter().all(|f| f.played);
                    if all_done {
                        lg.fixtures
                            .iter()
                            .filter(|f| f.played)
                            .max_by_key(|f| (f.year, f.month, f.day))
                            .and_then(|fx| {
                                if lg.league_id == 90055 && fx.month < 4 {
                                    return None;
                                }
                                let (hg, ag) = (fx.home_goals?, fx.away_goals?);
                                if hg > ag && fx.home_team_id > 0 {
                                    Some((fx.home_team_id, fx.home_name.clone()))
                                } else if ag > hg && fx.away_team_id > 0 {
                                    Some((fx.away_team_id, fx.away_name.clone()))
                                } else {
                                    None
                                }
                            })
                    } else {
                        None
                    }
                } else if ![223, 224, 225].contains(&lg.league_id) && lg.teams.len() >= 8 {
                    let expected_played = (lg.teams.len() as i64 - 1) * 2;
                    lg.teams.first().and_then(|leader| {
                        if leader.team_id > 0 && leader.played >= expected_played && leader.pts > 0 {
                            Some((leader.team_id, leader.name.clone()))
                        } else {
                            None
                        }
                    })
                } else {
                    None
                };

                if let Some((cid, cname)) = champ {
                    let _ = ins_champ.execute(rusqlite::params![
                        lg.league_id,
                        season_label,
                        cid,
                        cname,
                    ]);
                }
            }

            // Cargar estadísticas previas por (jugador, liga) desglosadas por club para que,
            // si un futbolista cambia de equipo a mitad de temporada dentro de la misma liga
            // (ej. UD Almería -> Atlético de Madrid en enero), los acumulados globales que reporta
            // EA en `leaders` se resten de lo que ya jugó en su club anterior y NUNCA se dupliquen
            // ni se atribuyan al club nuevo.
            let mut prior_by_player_league: std::collections::HashMap<(i64, i64), Vec<(i64, i64, i64, i64, i64, i64, i64)>> =
                std::collections::HashMap::new();
            if let Ok(mut q_prev) = tx_hist.prepare(
                "SELECT ea_player_id, ea_league_id, ea_team_id, apps, goals, assists, yellow_cards, red_cards, clean_sheets
                 FROM player_competition_stats
                 WHERE season_label = ?1 AND apps > 0",
            ) {
                if let Ok(rows_prev) = q_prev.query_map([&season_label], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, i64>(5)?,
                        r.get::<_, i64>(6)?,
                        r.get::<_, i64>(7)?,
                        r.get::<_, i64>(8)?,
                    ))
                }) {
                    for (pid, lid, tid, ap, gl, as_, yc, rc, cs) in rows_prev.flatten() {
                        prior_by_player_league
                            .entry((pid, lid))
                            .or_default()
                            .push((tid, ap, gl, as_, yc, rc, cs));
                    }
                }
            }

            // Conjunto de jugadores con traspaso en la temporada actual (para recalcular limpio su nuevo club)
            let mut transferred_in_season: std::collections::HashSet<(i64, i64)> =
                std::collections::HashSet::new();
            if let Ok(mut q_tr) = tx_hist.prepare(
                "SELECT ea_player_id, to_team_id FROM club_transfer_history
                 WHERE season_label = ?1 AND ea_player_id IS NOT NULL AND to_team_id IS NOT NULL",
            ) {
                if let Ok(rows_tr) = q_tr.query_map([&season_label], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
                }) {
                    for pair in rows_tr.flatten() {
                        transferred_in_season.insert(pair);
                    }
                }
            }

            // Sincronizar estadísticas por competición desde `leaders` (Champions, ligas en vivo, etc.)
            let mut ups_pcs = tx_hist.prepare(
                "INSERT INTO player_competition_stats (
                    season_label, ea_player_id, player_name, ea_team_id, team_name,
                    ea_league_id, league_name, apps, minutes_played, goals, assists, xg,
                    avg_rating, yellow_cards, red_cards, clean_sheets, saved_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, datetime('now'))
                 ON CONFLICT(season_label, ea_player_id, ea_team_id, ea_league_id) DO UPDATE SET
                    league_name = excluded.league_name,
                    apps = excluded.apps,
                    minutes_played = CASE
                        WHEN player_competition_stats.apps = excluded.apps AND player_competition_stats.minutes_played > 0
                        THEN player_competition_stats.minutes_played
                        ELSE excluded.minutes_played
                    END,
                    goals = excluded.goals,
                    assists = excluded.assists,
                    xg = excluded.xg,
                    avg_rating = CASE WHEN excluded.avg_rating > 0 THEN excluded.avg_rating ELSE player_competition_stats.avg_rating END,
                    yellow_cards = excluded.yellow_cards,
                    red_cards = excluded.red_cards,
                    clean_sheets = excluded.clean_sheets,
                    saved_at = datetime('now')",
            )?;
            let mut del_pcs = tx_hist.prepare(
                "DELETE FROM player_competition_stats
                 WHERE season_label = ?1 AND ea_player_id = ?2 AND ea_team_id = ?3 AND ea_league_id = ?4",
            )?;

            #[derive(Default)]
            struct AggLeader {
                name: String,
                team_id: i64,
                team_name: String,
                apps: i64,
                goals: i64,
                assists: i64,
                clean_sheets: i64,
                yellows: i64,
                reds: i64,
                rating: f64,
            }

            fn touch_leader<'a>(
                by_p: &'a mut std::collections::HashMap<i64, AggLeader>,
                it: &bridge::LiveLeagueLeaderItem,
            ) -> &'a mut AggLeader {
                let e = by_p.entry(it.player_id).or_insert_with(|| AggLeader {
                    name: it.name.clone(),
                    team_id: it.team_id,
                    team_name: it.team_name.clone(),
                    apps: it.apps,
                    ..Default::default()
                });
                if it.apps > e.apps { e.apps = it.apps; }
                if !it.name.is_empty() { e.name = it.name.clone(); }
                if it.team_id > 0 { e.team_id = it.team_id; }
                if !it.team_name.is_empty() { e.team_name = it.team_name.clone(); }
                e
            }

            for lg in &out {
                let mut by_p: std::collections::HashMap<i64, AggLeader> = std::collections::HashMap::new();
                for it in &lg.leaders.scorers { touch_leader(&mut by_p, it).goals = it.value.round() as i64; }
                for it in &lg.leaders.assisters { touch_leader(&mut by_p, it).assists = it.value.round() as i64; }
                for it in &lg.leaders.clean_sheets { touch_leader(&mut by_p, it).clean_sheets = it.value.round() as i64; }
                for it in &lg.leaders.yellows { touch_leader(&mut by_p, it).yellows = it.value.round() as i64; }
                for it in &lg.leaders.reds { touch_leader(&mut by_p, it).reds = it.value.round() as i64; }
                for it in &lg.leaders.ratings {
                    let norm_r = if it.value > 10.5 { it.value / 10.0 } else { it.value };
                    touch_leader(&mut by_p, it).rating = norm_r;
                }

                for (pid, st) in by_p {
                    if pid <= 0 || st.team_id <= 0 { continue; }

                    // Si la liga viene de EA (no simulada), `st` trae el acumulado total de la competición
                    // sin separar clubes: restamos lo que el jugador ya disputó en esta misma liga con otros clubes.
                    let (mut c_apps, mut c_goals, mut c_assists, mut c_yc, mut c_rc, mut c_cs) =
                        (st.apps, st.goals, st.assists, st.yellows, st.reds, st.clean_sheets);
                    if !lg.is_simulated {
                        if let Some(prev_clubs) = prior_by_player_league.get(&(pid, lg.league_id)) {
                            let mut p_apps = 0;
                            let mut p_goals = 0;
                            let mut p_assists = 0;
                            let mut p_yc = 0;
                            let mut p_rc = 0;
                            let mut p_cs = 0;
                            for &(ptid, pap, pgl, pas, pyc, prc, pcs) in prev_clubs {
                                if ptid != st.team_id {
                                    p_apps += pap;
                                    p_goals += pgl;
                                    p_assists += pas;
                                    p_yc += pyc;
                                    p_rc += prc;
                                    p_cs += pcs;
                                }
                            }
                            if p_apps > 0 {
                                c_apps = (c_apps - p_apps).max(0);
                                c_goals = (c_goals - p_goals).max(0);
                                c_assists = (c_assists - p_assists).max(0);
                                c_yc = (c_yc - p_yc).max(0);
                                c_rc = (c_rc - p_rc).max(0);
                                c_cs = (c_cs - p_cs).max(0);
                            }
                        }
                    }

                    if c_apps <= 0 {
                        let _ = del_pcs.execute(rusqlite::params![
                            season_label,
                            pid,
                            st.team_id,
                            lg.league_id,
                        ]);
                        continue;
                    }

                    let mins = c_apps * 84;
                    let xg = ((c_goals as f64 * 0.88 + c_assists as f64 * 0.14) * 100.0).round() / 100.0;
                    let _ = ups_pcs.execute(rusqlite::params![
                        season_label,
                        pid,
                        st.name,
                        st.team_id,
                        st.team_name,
                        lg.league_id,
                        lg.league_name,
                        c_apps,
                        mins,
                        c_goals,
                        c_assists,
                        xg,
                        st.rating,
                        c_yc,
                        c_rc,
                        c_cs,
                    ]);
                }
            }

            // Si un jugador traspasado esta temporada tenía un total inflado en player_season_history
            // en su club destino, recalcularlo exactamente desde la suma de sus competiciones en ese club.
            for (pid, to_tid) in &transferred_in_season {
                let _ = tx_hist.execute(
                    "DELETE FROM player_season_history
                     WHERE season_label = ?1 AND ea_player_id = ?2 AND ea_team_id = ?3
                       AND EXISTS (
                         SELECT 1 FROM player_competition_stats c
                         WHERE c.season_label = ?1 AND c.ea_player_id = ?2 AND c.ea_team_id != ?3 AND c.apps > 0
                       )",
                    rusqlite::params![season_label, pid, to_tid],
                );
            }

            // Consolidar totales multi-competición en player_season_history por (temporada, jugador, club)
            let _ = tx_hist.execute(
                "INSERT INTO player_season_history (
                    season_label, ea_player_id, player_name, ea_team_id, team_name,
                    ovr, apps, minutes_played, goals, assists, xg, avg_rating,
                    yellow_cards, red_cards, clean_sheets, saved_at
                 )
                 SELECT
                    c.season_label, c.ea_player_id, MAX(c.player_name), c.ea_team_id, MAX(c.team_name),
                    COALESCE((SELECT p.ovr FROM players p WHERE p.ea_player_id = c.ea_player_id LIMIT 1), 0),
                    SUM(c.apps), SUM(c.minutes_played), SUM(c.goals), SUM(c.assists),
                    ROUND(SUM(c.xg), 2),
                    COALESCE(ROUND(SUM(CASE WHEN c.avg_rating > 10.5 THEN c.avg_rating / 10.0 ELSE c.avg_rating END * c.apps) / NULLIF(SUM(CASE WHEN c.avg_rating > 0 THEN c.apps ELSE 0 END), 0), 2), 0.0),
                    SUM(c.yellow_cards), SUM(c.red_cards), SUM(c.clean_sheets), datetime('now')
                 FROM player_competition_stats c
                 WHERE c.season_label = ?1 AND c.apps > 0
                 GROUP BY c.season_label, c.ea_player_id, c.ea_team_id
                 ON CONFLICT(season_label, ea_player_id, ea_team_id) DO UPDATE SET
                    ovr = CASE WHEN player_season_history.ovr > 0 THEN player_season_history.ovr ELSE excluded.ovr END,
                    apps = MAX(player_season_history.apps, excluded.apps),
                    minutes_played = MAX(player_season_history.minutes_played, excluded.minutes_played),
                    goals = MAX(player_season_history.goals, excluded.goals),
                    assists = MAX(player_season_history.assists, excluded.assists),
                    xg = MAX(player_season_history.xg, excluded.xg),
                    avg_rating = CASE
                        WHEN player_season_history.avg_rating > 10.5 THEN ROUND(player_season_history.avg_rating / 10.0, 2)
                        WHEN excluded.avg_rating > 0 AND player_season_history.avg_rating <= 0 THEN excluded.avg_rating
                        ELSE player_season_history.avg_rating
                    END,
                    yellow_cards = MAX(player_season_history.yellow_cards, excluded.yellow_cards),
                    red_cards = MAX(player_season_history.red_cards, excluded.red_cards),
                    clean_sheets = MAX(player_season_history.clean_sheets, excluded.clean_sheets),
                    saved_at = datetime('now')",
                rusqlite::params![season_label],
            );
        }
        tx_hist.commit()?;
    }

    let _ = consolidate_supercopa_stats(conn, &season_label);
    Ok(out)
}

#[tauri::command]
pub async fn sync_team_sheets_cache(
    state: State<'_, AppState>,
    team_sheets: std::collections::HashMap<String, bridge::LiveTeamSheet>,
) -> Result<std::collections::HashMap<String, bridge::LiveTeamSheet>, AppError> {
    let _perf = crate::logger::PerfGuard::new("cmd", "sync_team_sheets_cache");
    let mut guard = lock_db(&state)?;
    let conn = guard.as_mut().ok_or(AppError::NoCareerOpen)?;

    if !team_sheets.is_empty() {
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO team_sheets_cache (ea_team_id, formation_id, starters_json, updated_at)
                 VALUES (?1, ?2, ?3, datetime('now'))
                 ON CONFLICT(ea_team_id) DO UPDATE SET
                    formation_id = COALESCE(excluded.formation_id, team_sheets_cache.formation_id),
                    starters_json = excluded.starters_json,
                    updated_at = datetime('now')",
            )?;
            for (tid_str, sheet) in &team_sheets {
                if let Ok(tid) = tid_str.parse::<i64>() {
                    if tid > 0 && sheet.starters.len() >= 11 {
                        if let Ok(json_str) = serde_json::to_string(&sheet.starters) {
                            let _ = stmt.execute(rusqlite::params![tid, sheet.formation_id, json_str]);
                        }
                    }
                }
            }
        }
        tx.commit()?;
    }

    let mut q = conn.prepare(
        "SELECT ea_team_id, formation_id, starters_json FROM team_sheets_cache",
    )?;
    let rows = q.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, Option<i64>>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    let mut out = std::collections::HashMap::new();
    for item in rows.flatten() {
        let (tid, fid, raw) = item;
        if let Ok(starters) = serde_json::from_str::<Vec<i64>>(&raw) {
            out.insert(
                tid.to_string(),
                bridge::LiveTeamSheet {
                    formation_id: fid,
                    starters,
                },
            );
        }
    }
    Ok(out)
}

fn record_match_result_payload_inner(
    conn: &mut rusqlite::Connection,
    season_label: &str,
    payload: &MatchResultPayload,
) -> Result<Vec<PlayedMatchRow>, AppError> {
    use std::collections::HashMap;
    let (mut d_int, mut d_str) =
        career_date_parts(payload.career_date.as_ref()).unwrap_or((0, String::new()));
    if d_int <= 0 {
        d_int = payload
            .match_minutes
            .iter()
            .filter_map(|m| m.date_int)
            .max()
            .unwrap_or(0);
        if d_int > 0 {
            d_str = format_date_int_es(d_int);
        }
    }

    // La fecha del partido manda sobre la etiqueta de temporada que envíe el frontend
    let derived_season = if d_int > 20000101 { season_label_from_date_int(d_int) } else { season_label.to_string() };
    let season_label = derived_season.as_str();

    if !payload.match_minutes.is_empty() {
        let tx = conn.transaction()?;
        {
            let mut stmt_mm = tx.prepare(
                "INSERT INTO player_match_minutes (season_label, ea_player_id, match_date_int, minsplayed, rating, position_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(season_label, ea_player_id, match_date_int) DO UPDATE SET
                    minsplayed = MAX(player_match_minutes.minsplayed, excluded.minsplayed),
                    rating = COALESCE(excluded.rating, player_match_minutes.rating),
                    position_id = COALESCE(excluded.position_id, player_match_minutes.position_id)",
            )?;
            for m in &payload.match_minutes {
                let row_d = m.date_int.filter(|&v| v > 0).unwrap_or(d_int);
                if row_d > 0 && m.minsplayed > 0 {
                    let _ = stmt_mm.execute(rusqlite::params![
                        season_label,
                        m.playerid,
                        row_d,
                        m.minsplayed,
                        m.rating,
                        m.position,
                    ]);
                }
            }
        }
        tx.commit()?;
    }

    // Resolver nombres de jugadores desde payload o tabla local players
    let mut name_map: HashMap<i64, String> = HashMap::new();
    for (k, v) in &payload.player_names {
        if let Ok(pid) = k.parse::<i64>() {
            name_map.insert(pid, v.clone());
        }
    }
    if let Ok(mut stmt) = conn.prepare(
        "SELECT ea_player_id, full_name FROM players WHERE ea_player_id IS NOT NULL",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))) {
            for r in rows.flatten() {
                name_map.entry(r.0).or_insert(r.1);
            }
        }
    }

    let pos_map: HashMap<i64, i64> = payload
        .match_minutes
        .iter()
        .filter_map(|m| m.position.map(|pos| (m.playerid, pos)))
        .collect();

    let mut samples: Vec<StatSampleInput> = Vec::new();
    for st in &payload.player_stats {
        if let (Some(ut), Some(st_t)) = (payload.user_team_id, st.teamid) {
            if ut != st_t {
                continue;
            }
        }
        let cid = st
            .compobjid
            .or(st.tournamentid)
            .or(st.competitionid)
            .or(st.compid)
            .or(st.leagueid)
            .unwrap_or(0);
        let cname = payload
            .comp_names
            .get(&cid.to_string())
            .cloned()
            .unwrap_or_else(|| {
                if cid > 0 {
                    format!("Competición #{cid}")
                } else {
                    "Competición".to_string()
                }
            });
        let pname = name_map
            .get(&st.playerid)
            .cloned()
            .unwrap_or_else(|| format!("Jugador #{}", st.playerid));
        samples.push(StatSampleInput {
            ea_player_id: st.playerid,
            player_name: pname,
            position_id: pos_map.get(&st.playerid).copied(),
            comp_id: cid,
            comp_name: cname,
            apps: st.app.unwrap_or(0),
            goals: st.goals.unwrap_or(0),
            assists: st.assists.unwrap_or(0),
            yellow_cards: st.yellow.unwrap_or(0),
            red_cards: st.red.unwrap_or(0),
            clean_sheets: st.clean_sheets.or(st.cleansheets).unwrap_or(0),
            saves: st.saves.unwrap_or(0),
            motm: st.motm.unwrap_or(0),
            avg_sum: st.avg.unwrap_or(0.0),
            goals_conceded: st.goals_conceded.unwrap_or(0),
        });
    }

    let team_name = payload
        .user_team_name
        .as_deref()
        .unwrap_or("Mi Club");
    let is_prematch = payload.trigger_event.as_deref() == Some("ABOUT_TO_ENTER_PREMATCH");
    if is_prematch {
        // En prematch solo sembramos el snapshot previo (usuario + rival) para el diff post-partido
        let tx = conn.transaction()?;
        {
            let mut s_stmt = tx.prepare(
                "INSERT INTO match_stat_snapshots (
                    season_label, ea_player_id, comp_id, apps, goals, assists,
                    yellow_cards, red_cards, clean_sheets, saves, motm, avg_sum, goals_conceded
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                 ON CONFLICT(season_label, ea_player_id, comp_id) DO UPDATE SET
                    apps = MAX(match_stat_snapshots.apps, excluded.apps),
                    goals = MAX(match_stat_snapshots.goals, excluded.goals),
                    assists = MAX(match_stat_snapshots.assists, excluded.assists),
                    yellow_cards = MAX(match_stat_snapshots.yellow_cards, excluded.yellow_cards),
                    red_cards = MAX(match_stat_snapshots.red_cards, excluded.red_cards),
                    clean_sheets = MAX(match_stat_snapshots.clean_sheets, excluded.clean_sheets),
                    saves = MAX(match_stat_snapshots.saves, excluded.saves),
                    motm = MAX(match_stat_snapshots.motm, excluded.motm),
                    avg_sum = MAX(match_stat_snapshots.avg_sum, excluded.avg_sum),
                    goals_conceded = MAX(match_stat_snapshots.goals_conceded, excluded.goals_conceded)",
            )?;
            for st in payload.player_stats.iter().chain(payload.opp_player_stats.iter()) {
                let cid = st
                    .compobjid
                    .or(st.tournamentid)
                    .or(st.competitionid)
                    .or(st.compid)
                    .or(st.leagueid)
                    .unwrap_or(0);
                let _ = s_stmt.execute(rusqlite::params![
                    season_label,
                    st.playerid,
                    cid,
                    st.app.unwrap_or(0),
                    st.goals.unwrap_or(0),
                    st.assists.unwrap_or(0),
                    st.yellow.unwrap_or(0),
                    st.red.unwrap_or(0),
                    st.clean_sheets.or(st.cleansheets).unwrap_or(0),
                    st.saves.unwrap_or(0),
                    st.motm.unwrap_or(0),
                    st.avg.unwrap_or(0.0),
                    st.goals_conceded.unwrap_or(0),
                ]);
            }
        }
        tx.commit()?;
        return query_played_matches_inner(conn, None);
    }

    process_stat_samples_diff(
        conn,
        season_label,
        d_int,
        &d_str,
        team_name,
        "match_result",
        &samples,
        None,
    )?;

    // Diff de goleadores/asistentes/tarjetas del equipo rival (team_side = 'opp')
    if !payload.opp_player_stats.is_empty() && d_int > 0 {
        let mut opp_existing: HashMap<(i64, i64), StatSnapRow> = HashMap::new();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT ea_player_id, comp_id, apps, goals, assists, yellow_cards, red_cards,
                    clean_sheets, saves, motm, avg_sum, goals_conceded
             FROM match_stat_snapshots WHERE season_label = ?1",
        ) {
            if let Ok(rows) = stmt.query_map([season_label], |r| {
                Ok((
                    (r.get::<_, i64>(0)?, r.get::<_, i64>(1)?),
                    StatSnapRow {
                        apps: r.get(2)?,
                        goals: r.get(3)?,
                        assists: r.get(4)?,
                        yellow_cards: r.get(5)?,
                        red_cards: r.get(6)?,
                        clean_sheets: r.get(7)?,
                        saves: r.get(8)?,
                        motm: r.get(9)?,
                        avg_sum: r.get(10)?,
                        goals_conceded: r.get(11)?,
                    },
                ))
            }) {
                for r in rows.flatten() {
                    opp_existing.insert(r.0, r.1);
                }
            }
        }

        let tx_opp = conn.transaction()?;
        {
            let mut p_stmt = tx_opp.prepare(
                "INSERT INTO played_match_players (
                    match_id, ea_player_id, player_name, position_id,
                    minutes_played, goals, assists, yellow_cards, red_cards,
                    clean_sheets, saves, rating, is_motm, team_side
                 ) VALUES (?1, ?2, ?3, NULL, 0, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'opp')
                 ON CONFLICT(match_id, ea_player_id) DO UPDATE SET
                    goals = played_match_players.goals + excluded.goals,
                    assists = played_match_players.assists + excluded.assists,
                    yellow_cards = played_match_players.yellow_cards + excluded.yellow_cards,
                    red_cards = played_match_players.red_cards + excluded.red_cards,
                    clean_sheets = played_match_players.clean_sheets + excluded.clean_sheets,
                    saves = played_match_players.saves + excluded.saves,
                    rating = COALESCE(excluded.rating, played_match_players.rating),
                    is_motm = MAX(played_match_players.is_motm, excluded.is_motm),
                    team_side = 'opp'",
            )?;
            let mut s_stmt = tx_opp.prepare(
                "INSERT INTO match_stat_snapshots (
                    season_label, ea_player_id, comp_id, apps, goals, assists,
                    yellow_cards, red_cards, clean_sheets, saves, motm, avg_sum, goals_conceded
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                 ON CONFLICT(season_label, ea_player_id, comp_id) DO UPDATE SET
                    apps = MAX(match_stat_snapshots.apps, excluded.apps),
                    goals = MAX(match_stat_snapshots.goals, excluded.goals),
                    assists = MAX(match_stat_snapshots.assists, excluded.assists),
                    yellow_cards = MAX(match_stat_snapshots.yellow_cards, excluded.yellow_cards),
                    red_cards = MAX(match_stat_snapshots.red_cards, excluded.red_cards),
                    clean_sheets = MAX(match_stat_snapshots.clean_sheets, excluded.clean_sheets),
                    saves = MAX(match_stat_snapshots.saves, excluded.saves),
                    motm = MAX(match_stat_snapshots.motm, excluded.motm),
                    avg_sum = MAX(match_stat_snapshots.avg_sum, excluded.avg_sum),
                    goals_conceded = MAX(match_stat_snapshots.goals_conceded, excluded.goals_conceded)",
            )?;

            for st in &payload.opp_player_stats {
                let cid = st
                    .compobjid
                    .or(st.tournamentid)
                    .or(st.competitionid)
                    .or(st.compid)
                    .or(st.leagueid)
                    .unwrap_or(0);
                let apps = st.app.unwrap_or(0);
                let goals = st.goals.unwrap_or(0);
                let assists = st.assists.unwrap_or(0);
                let yellow = st.yellow.unwrap_or(0);
                let red = st.red.unwrap_or(0);
                let cs = st.clean_sheets.or(st.cleansheets).unwrap_or(0);
                let saves = st.saves.unwrap_or(0);
                let motm = st.motm.unwrap_or(0);
                let avg = st.avg.unwrap_or(0.0);
                let gc = st.goals_conceded.unwrap_or(0);

                if let Some(prev) = opp_existing.get(&(st.playerid, cid)) {
                    let d_apps = apps - prev.apps;
                    let d_goals = (goals - prev.goals).max(0);
                    let d_assists = (assists - prev.assists).max(0);
                    let d_yc = (yellow - prev.yellow_cards).max(0);
                    let d_rc = (red - prev.red_cards).max(0);
                    if d_apps > 0 && (d_goals > 0 || d_assists > 0 || d_yc > 0 || d_rc > 0 || motm > prev.motm) {
                        let match_id_opt: Option<i64> = tx_opp
                            .query_row(
                                "SELECT id FROM played_matches
                                 WHERE season_label = ?1 AND match_date_int = ?2 AND comp_id = ?3
                                 LIMIT 1",
                                rusqlite::params![season_label, d_int, cid],
                                |r| r.get(0),
                            )
                            .ok()
                            .or_else(|| {
                                tx_opp
                                    .query_row(
                                        "SELECT id FROM played_matches
                                         WHERE season_label = ?1 AND match_date_int = ?2
                                         ORDER BY comp_id DESC LIMIT 1",
                                        rusqlite::params![season_label, d_int],
                                        |r| r.get(0),
                                    )
                                    .ok()
                            });
                        if let Some(mid) = match_id_opt {
                            let pname = name_map
                                .get(&st.playerid)
                                .cloned()
                                .unwrap_or_else(|| format!("Jugador #{}", st.playerid));
                            let r_diff = if d_apps > 0 && avg > prev.avg_sum {
                                let v = (avg - prev.avg_sum) / (d_apps as f64);
                                if (1.0..=10.5).contains(&v) { Some((v * 100.0).round() / 100.0) } else { None }
                            } else {
                                None
                            };
                            let _ = p_stmt.execute(rusqlite::params![
                                mid,
                                st.playerid,
                                pname,
                                d_goals,
                                d_assists,
                                d_yc,
                                d_rc,
                                (cs - prev.clean_sheets).max(0),
                                (saves - prev.saves).max(0),
                                r_diff,
                                if motm > prev.motm { 1_i64 } else { 0_i64 },
                            ]);
                        }
                    }
                }

                let _ = s_stmt.execute(rusqlite::params![
                    season_label,
                    st.playerid,
                    cid,
                    apps,
                    goals,
                    assists,
                    yellow,
                    red,
                    cs,
                    saves,
                    motm,
                    avg,
                    gc,
                ]);
            }
        }
        tx_opp.commit()?;
    }

    // Si POST_MATCH_REPORTS_DISPLAYED llega unos ms después con minutos recién escritos en pmrh,
    // actualizar minutos/nota/posición en played_match_players sin duplicar goles/asistencias.
    if !payload.match_minutes.is_empty() {
        let tx = conn.transaction()?;
        {
            let mut stmt_u = tx.prepare(
                "UPDATE played_match_players
                 SET minutes_played = CASE WHEN minutes_played <= 0 THEN ?1 ELSE MAX(minutes_played, ?1) END,
                     rating = COALESCE(rating, ?2),
                     position_id = COALESCE(position_id, ?3)
                 WHERE ea_player_id = ?4
                   AND match_id IN (
                       SELECT id FROM played_matches
                       WHERE season_label = ?5 AND match_date_int = ?6
                   )",
            )?;
            for m in &payload.match_minutes {
                let row_d = m.date_int.filter(|&v| v > 0).unwrap_or(d_int);
                if row_d > 0 && m.minsplayed > 0 {
                    let _ = stmt_u.execute(rusqlite::params![
                        m.minsplayed,
                        m.rating,
                        m.position,
                        m.playerid,
                        season_label,
                        row_d,
                    ]);
                }
            }
        }
        tx.commit()?;
    }

    if d_int > 0 {
        if let Some(detail) = &payload.match_detail {
            let _ = conn.execute(
                "UPDATE played_matches
                 SET possession_home = COALESCE(?1, possession_home),
                     shots_home = COALESCE(?2, shots_home),
                     shots_away = COALESCE(?3, shots_away),
                     shots_on_target_home = COALESCE(?4, shots_on_target_home),
                     shots_on_target_away = COALESCE(?5, shots_on_target_away)
                 WHERE season_label = ?6 AND match_date_int = ?7",
                rusqlite::params![
                    detail.home_possession.map(|v| v.clamp(0.0, 100.0)),
                    detail.home_shots.map(|v| v.max(0)),
                    detail.away_shots.map(|v| v.max(0)),
                    detail.home_shots_on_target.map(|v| v.max(0)),
                    detail.away_shots_on_target.map(|v| v.max(0)),
                    season_label,
                    d_int,
                ],
            );
        }
        for ev in &payload.events {
            if !matches!(
                ev.event_type.as_str(),
                "goal" | "assist" | "save" | "motm" | "yellow" | "red" | "substitution"
            ) {
                continue;
            }
            let _ = conn.execute(
                "INSERT OR IGNORE INTO match_events (
                    season_label, match_date_int, comp_name, home_team_name, away_team_name,
                    minute, event_type, ea_player_id, player_name, team_name, detail
                 ) VALUES (?1, ?2, '', '', '', ?3, ?4, ?5, ?6, ?7, ?8)",
                rusqlite::params![
                    season_label,
                    d_int,
                    ev.minute.map(|m| m.clamp(0, 130)),
                    ev.event_type,
                    ev.ea_player_id,
                    ev.player_name,
                    ev.team_name,
                    ev.detail,
                ],
            );
        }
        let _ = sync_bg_mem_and_reconcile_db(conn, season_label, false);
        let _ = refresh_player_stats_from_matches(conn, season_label);
        // Resumen automático post-partido en el buzón (una vez por fecha)
        if let Ok((home_name, away_name, ug, og, comp_name, is_home_opt)) = conn.query_row(
            "SELECT home_team_name, away_team_name, user_goals, opp_goals, comp_name, is_home
             FROM played_matches
             WHERE season_label = ?1 AND match_date_int = ?2 AND user_goals IS NOT NULL
             ORDER BY comp_id DESC LIMIT 1",
            rusqlite::params![season_label, d_int],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                ))
            },
        ) {
            if let (Some(ug), Some(og)) = (ug, og) {
                let is_home = is_home_opt.unwrap_or(1) != 0;
                let (home_g, away_g) = if is_home { (ug, og) } else { (og, ug) };
                let subject = format!("Resumen post-partido: {home_name} {home_g}-{away_g} {away_name}");
                let exists: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM inbox_messages WHERE category = 'match_summary' AND subject = ?1",
                        [&subject],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                if exists == 0 {
                    let _ = conn.execute(
                        "INSERT INTO inbox_messages (
                            in_game_date, category, sender_name, sender_team_id,
                            ea_player_id, player_name, subject, body, payload_json, status, requires_action
                         ) VALUES (?1, 'match_summary', 'Cuerpo técnico', NULL, NULL, NULL, ?2, ?3, '{}', 'unread', 0)",
                        rusqlite::params![
                            d_str,
                            subject,
                            format!("{comp_name}: {home_name} {home_g}-{away_g} {away_name}. Revisa el acta en Calendario para onces, minutos y notas."),
                        ],
                    );
                }
            }
        }
    }

    query_played_matches_inner(conn, None)
}

#[tauri::command]
pub async fn sync_played_matches_from_state(
    state: State<'_, AppState>,
    season_label: String,
    user_team_name: String,
    career_date: Option<bridge::CareerDate>,
    squad: Vec<bridge::LiveSquadPlayer>,
    fixtures: Vec<bridge::LiveFixture>,
) -> Result<Vec<PlayedMatchRow>, AppError> {
    let _perf = crate::logger::PerfGuard::new("cmd", "sync_played_matches_from_state");
    let mut guard = lock_db(&state)?;
    let conn = guard.as_mut().ok_or(AppError::NoCareerOpen)?;
    let rows = sync_played_matches_from_state_inner(
        conn,
        &season_label,
        &user_team_name,
        career_date.as_ref(),
        &squad,
        &fixtures,
    )?;
    let _ = refresh_player_stats_from_matches(conn, &season_label);
    Ok(rows)
}

#[tauri::command]
pub async fn record_match_result_payload(
    state: State<'_, AppState>,
    season_label: String,
    payload: MatchResultPayload,
) -> Result<Vec<PlayedMatchRow>, AppError> {
    let _perf = crate::logger::PerfGuard::new("cmd", "record_match_result_payload");
    let mut guard = lock_db(&state)?;
    let conn = guard.as_mut().ok_or(AppError::NoCareerOpen)?;
    let _ = record_match_result_payload_inner(conn, &season_label, &payload)?;
    let _ = sync_bg_mem_and_reconcile_db(conn, &season_label, true);
    query_played_matches_inner(conn, None)
}

#[tauri::command]
pub async fn list_played_matches(
    state: State<'_, AppState>,
    season_label: Option<String>,
) -> Result<Vec<PlayedMatchRow>, AppError> {
    let _perf = crate::logger::PerfGuard::new("cmd", "list_played_matches");
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    query_played_matches_inner(conn, season_label.as_deref())
}

#[tauri::command]
pub fn get_player_match_minutes_history(
    state: State<'_, AppState>,
    ea_player_id: i64,
    season_label: Option<String>,
) -> Result<Vec<PlayerMatchMinuteRecord>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let sql = if season_label.is_some() {
        "SELECT pmm.match_date_int, pmm.minsplayed, pmm.rating,
                CASE WHEN pmm.position_id BETWEEN 0 AND 27 THEN pmm.position_id
                     ELSE COALESCE(pl.position_id, pmm.position_id) END,
                pm.comp_id, pm.comp_name, pm.user_goals, pm.opp_goals
         FROM player_match_minutes pmm
         LEFT JOIN players pl ON pl.ea_player_id = pmm.ea_player_id
         LEFT JOIN played_matches pm
           ON pm.id = (
               SELECT id FROM played_matches
               WHERE season_label = pmm.season_label
                 AND match_date_int = pmm.match_date_int
               ORDER BY comp_id DESC, id DESC LIMIT 1
           )
         WHERE pmm.ea_player_id = ?1 AND pmm.season_label = ?2
         ORDER BY pmm.match_date_int DESC"
    } else {
        "SELECT pmm.match_date_int, pmm.minsplayed, pmm.rating,
                CASE WHEN pmm.position_id BETWEEN 0 AND 27 THEN pmm.position_id
                     ELSE COALESCE(pl.position_id, pmm.position_id) END,
                pm.comp_id, pm.comp_name, pm.user_goals, pm.opp_goals
         FROM player_match_minutes pmm
         LEFT JOIN players pl ON pl.ea_player_id = pmm.ea_player_id
         LEFT JOIN played_matches pm
           ON pm.id = (
               SELECT id FROM played_matches
               WHERE season_label = pmm.season_label
                 AND match_date_int = pmm.match_date_int
               ORDER BY comp_id DESC, id DESC LIMIT 1
           )
         WHERE pmm.ea_player_id = ?1
         ORDER BY pmm.match_date_int DESC"
    };
    let mut stmt = conn.prepare(sql)?;
    let map_row = |r: &rusqlite::Row<'_>| {
        let d_int: i64 = r.get(0)?;
        let ug: Option<i64> = r.get(6)?;
        let og: Option<i64> = r.get(7)?;
        let score_label = match (ug, og) {
            (Some(u), Some(o)) => Some(format!("{u} - {o}")),
            _ => None,
        };
        Ok(PlayerMatchMinuteRecord {
            match_date_int: d_int,
            match_date: format_date_int_es(d_int),
            minsplayed: r.get(1)?,
            rating: r.get(2)?,
            position_id: r.get(3)?,
            comp_id: r.get(4)?,
            comp_name: r.get(5)?,
            score_label,
        })
    };
    let mut out = Vec::new();
    if let Some(sl) = season_label.as_deref() {
        for row in stmt.query_map(rusqlite::params![ea_player_id, sl], map_row)?.flatten() {
            out.push(row);
        }
    } else {
        for row in stmt.query_map(rusqlite::params![ea_player_id], map_row)?.flatten() {
            out.push(row);
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
pub struct TalkResult {
    pub message: String,
    pub morale_delta: i64,
    pub reply: String,
    pub outcome: String, // positive|neutral|negative|blocked
    pub context_note: String,
    pub promise_target_minutes: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TalkDeltaRow {
    pub ea_player_id: i64,
    pub morale_delta: i64,
    pub days_ago: i64,
    pub talk_type: String,
    pub in_game_date: String,
}

/// Deltas de charlas recientes para la moral efectiva Touchline en la UI
/// (decaimiento vida media ~14 días, tope ±15; no se escribe al juego).
#[tauri::command]
pub fn list_talk_deltas(
    state: State<'_, AppState>,
    in_game_date: String,
) -> Result<Vec<TalkDeltaRow>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let mut stmt = conn.prepare(
        "SELECT ea_player_id, morale_delta, talk_type, in_game_date, outcome
         FROM player_talks ORDER BY id DESC LIMIT 300",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
        ))
    })?;
    let mut out = Vec::new();
    for (pid, delta, ttype, date, outcome) in rows.flatten() {
        let days_ago = crate::engine::inbox::days_between_dd_mm_yyyy(&date, &in_game_date)
            .unwrap_or(999);
        // in_progress (delta 0) también cuenta para el enfriamiento en la UI.
        if (0..=90).contains(&days_ago) && (delta != 0 || outcome == "in_progress") {
            out.push(TalkDeltaRow {
                ea_player_id: pid,
                morale_delta: delta,
                days_ago,
                talk_type: ttype,
                in_game_date: date,
            });
        }
    }
    Ok(out)
}

/// Hablar con el jugador: el frontend pasa el LiveSquadPlayer completo (y la
/// plantilla) y Rust extrae el contexto (forma, minutos, rol, lesión,
/// transferible, promesa). Enfriamiento 7 días cualquier charla / 14 mismo
/// tipo; rendimientos decrecientes; delta consumido en moral efectiva.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn talk_to_player(
    state: State<'_, AppState>,
    ea_player_id: i64,
    player_name: String,
    talk_type: String,
    in_game_date: String,
    player: Option<bridge::LiveSquadPlayer>,
    squad: Option<Vec<bridge::LiveSquadPlayer>>,
) -> Result<TalkResult, AppError> {
    if ea_player_id <= 0 {
        return Err(AppError::Message("Jugador no válido".to_string()));
    }
    if !matches!(
        talk_type.as_str(),
        "motivate" | "praise" | "warn" | "promise_minutes" | "discuss_exit" | "contract_future" | "request_exit" | "clause_discuss" | "loan_discuss"
    ) {
        return Err(AppError::Message(format!(
            "Tipo de charla no válido: {talk_type}"
        )));
    }
    let live = player.or_else(|| {
        squad
            .as_ref()
            .and_then(|sq| sq.iter().find(|p| p.playerid == ea_player_id).cloned())
    });
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;

    // Historial de charlas: enfriamiento + rendimientos decrecientes.
    let mut last_any: Option<i64> = None;
    let mut last_same: Option<i64> = None;
    let mut prior_30d = 0_i64;
    if let Ok(mut stmt) = conn.prepare(
        "SELECT talk_type, in_game_date FROM player_talks WHERE ea_player_id = ?1 ORDER BY id DESC",
    ) {
        if let Ok(rows) = stmt.query_map([ea_player_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        }) {
            for (ttype, date) in rows.flatten() {
                if let Some(days) =
                    crate::engine::inbox::days_between_dd_mm_yyyy(&date, &in_game_date)
                {
                    if days < 0 {
                        continue;
                    }
                    if last_any.is_none() {
                        last_any = Some(days);
                    }
                    if ttype == talk_type && last_same.is_none() {
                        last_same = Some(days);
                    }
                    if days <= 30 {
                        prior_30d += 1;
                    }
                }
            }
        }
    }
    if let Some(reason) = crate::engine::talks::cooldown_block(last_any, last_same) {
        return Ok(TalkResult {
            message: format!("Charla en enfriamiento con {player_name}"),
            morale_delta: 0,
            reply: reason.clone(),
            outcome: "blocked".to_string(),
            context_note: reason,
            promise_target_minutes: None,
        });
    }

    let (injured_severe, injured_any): (bool, bool) = conn
        .query_row(
            "SELECT
                COALESCE(MAX(CASE WHEN severity = 'severe' THEN 1 ELSE 0 END), 0),
                COUNT(*)
             FROM player_injuries WHERE ea_player_id = ?1 AND status = 'active'",
            [ea_player_id],
            |r| Ok((r.get::<_, i64>(0)? != 0, r.get::<_, i64>(1)? > 0)),
        )
        .unwrap_or((false, false));
    let has_active_promise: bool = conn
        .query_row(
            "SELECT COUNT(*) FROM player_promises WHERE ea_player_id = ?1 AND promise_type = 'minutes' AND status = 'active'",
            [ea_player_id],
            |r| r.get::<_, i64>(0),
        )
        .map(|n| n > 0)
        .unwrap_or(false);

    let current_year: i64 = in_game_date
        .split('/')
        .nth(2)
        .and_then(|y| y.parse().ok())
        .unwrap_or(2025);
    let ctx = match &live {
        Some(p) => crate::engine::talks::context_from_player(
            p,
            current_year,
            injured_severe,
            injured_any,
            has_active_promise,
        ),
        None => crate::engine::talks::TalkContext {
            player_name: player_name.clone(),
            current_year,
            injured_severe,
            injured_any,
            has_active_promise,
            ..Default::default()
        },
    };
    let seed = crate::engine::rng::career_date_seed(
        &career_seed(conn).to_string(),
        &in_game_date,
        (ea_player_id as u64) ^ crate::engine::rng::hash_str(&talk_type),
    );
    let outcome = crate::engine::talks::evaluate_talk(&ctx, &talk_type, prior_30d, seed);
    if outcome.outcome == "blocked" {
        let reason = outcome
            .blocked_reason
            .clone()
            .unwrap_or_else(|| "Charla no disponible ahora.".to_string());
        return Ok(TalkResult {
            message: format!("No puedes tener esta charla con {player_name} ahora"),
            morale_delta: 0,
            reply: reason.clone(),
            outcome: "blocked".to_string(),
            context_note: if outcome.context_note.is_empty() {
                reason
            } else {
                outcome.context_note.clone()
            },
            promise_target_minutes: None,
        });
    }

    let subject = match talk_type.as_str() {
        "motivate" => format!("Charla motivadora con {player_name}"),
        "praise" => format!("Felicitas a {player_name} por su rendimiento"),
        "warn" => format!("Advertencia a {player_name}"),
        "promise_minutes" => format!("Promesa de minutos a {player_name}"),
        "contract_future" => format!("Acuerdo de contrato con {player_name}"),
        "request_exit" => format!("{player_name} pide salir"),
        "clause_discuss" => format!("Hablas de la cláusula con {player_name}"),
        "loan_discuss" => format!("Hablas de una cesión con {player_name}"),
        _ => format!("Hablas de su futuro con {player_name}"),
    };
    conn.execute(
        "INSERT INTO player_talks (ea_player_id, player_name, talk_type, in_game_date, morale_delta, message, outcome, context_note)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        rusqlite::params![
            ea_player_id,
            player_name,
            talk_type,
            in_game_date,
            outcome.morale_delta,
            outcome.reply,
            outcome.outcome,
            outcome.context_note,
        ],
    )?;
    conn.execute(
        "INSERT INTO inbox_messages (
            in_game_date, category, sender_name, sender_team_id,
            ea_player_id, player_name, subject, body, payload_json, status, requires_action
         ) VALUES (?1, 'player_talk', ?2, NULL, ?3, ?2, ?4, ?5, ?6, 'unread', 0)",
        rusqlite::params![
            in_game_date,
            player_name,
            ea_player_id,
            subject,
            outcome.reply,
            serde_json::json!({
                "talk_type": talk_type,
                "morale_delta": outcome.morale_delta,
                "outcome": outcome.outcome,
                "context_note": outcome.context_note,
            })
            .to_string(),
        ],
    )?;
    if talk_type == "promise_minutes" {
        if let Some(target) = outcome.promise_target_minutes {
            let baseline_minutes = live
                .as_ref()
                .and_then(|p| p.minutes_played)
                .unwrap_or_else(|| {
                    crate::engine::valuation::estimate_minutes(
                        live.as_ref().and_then(|p| p.apps).unwrap_or(0),
                    )
                });
            let baseline_matches = live.as_ref().and_then(|p| p.apps).unwrap_or(0);
            let deadline = crate::engine::inbox::add_days_dd_mm_yyyy(&in_game_date, 30);
            conn.execute(
                "INSERT OR IGNORE INTO player_promises (
                    ea_player_id, player_name, promise_type, baseline_minutes,
                    baseline_matches, target_delta_minutes, created_date, deadline_date, status, resolved_date
                 ) VALUES (?1, ?2, 'minutes', ?3, ?4, ?5, ?6, ?7, 'active', '')",
                rusqlite::params![
                    ea_player_id,
                    player_name,
                    baseline_minutes.max(0),
                    baseline_matches.max(0),
                    target,
                    in_game_date,
                    deadline,
                ],
            )?;
        }
    }
    Ok(TalkResult {
        message: subject,
        morale_delta: outcome.morale_delta,
        reply: outcome.reply.clone(),
        outcome: outcome.outcome.clone(),
        context_note: outcome.context_note.clone(),
        promise_target_minutes: outcome.promise_target_minutes,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct ClauseStayResult {
    pub stays: bool,
    pub outcome: String,
    pub morale_delta: i64,
    pub reply: String,
    pub context_note: String,
    pub stay_score: i64,
    pub new_clause: i64,
    pub message: String,
}

/// Cláusula pagada: el club no puede bloquear la salida, pero el mánager
/// puede hablar con el jugador y ofrecerle renovar ahora o prometerle la
/// renovación. Reutiliza charlas (player_talks + moral efectiva), promesas
/// (player_promises tipo 'renewal'), Buzón y Noticias; sin sistemas nuevos.
/// Tirada determinista por carrera+jugador+comprador+cláusula: repetir la
/// misma oferta no rerollea y mejorarla solo puede ayudar.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn convince_player_to_stay(
    state: State<'_, AppState>,
    ea_player_id: i64,
    player_name: String,
    in_game_date: String,
    season_label: String,
    user_team_name: String,
    buyer_team_id: i64,
    buyer_team_name: String,
    buyer_ovr: Option<i64>,
    user_team_ovr: Option<i64>,
    clause_fee: i64,
    offer_kind: String,
    offered_wage: i64,
    offered_years: i64,
    new_clause: i64,
    player: Option<bridge::LiveSquadPlayer>,
    squad: Option<Vec<bridge::LiveSquadPlayer>>,
) -> Result<ClauseStayResult, AppError> {
    if ea_player_id <= 0 || clause_fee <= 0 || offered_wage <= 0 {
        return Err(AppError::Message("Oferta de retención no válida".to_string()));
    }
    if !matches!(offer_kind.as_str(), "renewal" | "promise_renewal") {
        return Err(AppError::Message(format!("Tipo de oferta no válido: {offer_kind}")));
    }
    let offered_years = offered_years.clamp(1, 6);
    let new_clause = new_clause.max(clause_fee);
    let live = player.or_else(|| {
        squad
            .as_ref()
            .and_then(|sq| sq.iter().find(|p| p.playerid == ea_player_id).cloned())
    });
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;

    let (injured_severe, injured_any): (bool, bool) = conn
        .query_row(
            "SELECT
                COALESCE(MAX(CASE WHEN severity = 'severe' THEN 1 ELSE 0 END), 0),
                COUNT(*)
             FROM player_injuries WHERE ea_player_id = ?1 AND status = 'active'",
            [ea_player_id],
            |r| Ok((r.get::<_, i64>(0)? != 0, r.get::<_, i64>(1)? > 0)),
        )
        .unwrap_or((false, false));
    let has_active_promise: bool = conn
        .query_row(
            "SELECT COUNT(*) FROM player_promises WHERE ea_player_id = ?1 AND promise_type = 'minutes' AND status = 'active'",
            [ea_player_id],
            |r| r.get::<_, i64>(0),
        )
        .map(|n| n > 0)
        .unwrap_or(false);
    let current_year: i64 = in_game_date
        .split('/')
        .nth(2)
        .and_then(|y| y.parse().ok())
        .unwrap_or(2025);
    let ctx = match &live {
        Some(p) => crate::engine::talks::context_from_player(
            p,
            current_year,
            injured_severe,
            injured_any,
            has_active_promise,
        ),
        None => crate::engine::talks::TalkContext {
            player_name: player_name.clone(),
            current_year,
            injured_severe,
            injured_any,
            has_active_promise,
            ..Default::default()
        },
    };
    let offer = crate::engine::talks::ClauseStayOffer {
        kind: offer_kind.clone(),
        offered_wage,
        offered_years,
        new_clause,
        clause_fee,
        buyer_name: buyer_team_name.clone(),
        buyer_ovr,
        user_team_ovr,
    };
    // Sin fecha ni salario en la semilla: anti-reroll y monotonía.
    let seed = crate::engine::rng::career_date_seed(
        &career_seed(conn).to_string(),
        "clause-stay",
        (ea_player_id as u64)
            ^ ((buyer_team_id as u64).wrapping_mul(0x9E37_79B9))
            ^ (clause_fee as u64),
    );
    let outcome = crate::engine::talks::evaluate_clause_stay(&ctx, &offer, seed);
    let renewed = outcome.stays && offer_kind == "renewal";
    let subject = if outcome.stays {
        if renewed {
            format!("{player_name} renueva y se queda pese a la cláusula pagada")
        } else {
            format!("{player_name} se queda con promesa de renovación")
        }
    } else {
        format!("{player_name} rechaza quedarse y sale por su cláusula")
    };
    conn.execute(
        "INSERT INTO player_talks (ea_player_id, player_name, talk_type, in_game_date, morale_delta, message, outcome, context_note)
         VALUES (?1, ?2, 'clause_stay', ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![
            ea_player_id,
            player_name,
            in_game_date,
            outcome.morale_delta,
            outcome.reply,
            outcome.outcome,
            outcome.context_note,
        ],
    )?;
    let talk_id = conn.last_insert_rowid();
    conn.execute(
        "INSERT INTO inbox_messages (
            in_game_date, category, sender_name, sender_team_id,
            ea_player_id, player_name, subject, body, payload_json, status, requires_action
         ) VALUES (?1, 'clause_stay', ?2, ?3, ?4, ?2, ?5, ?6, ?7, 'unread', ?8)",
        rusqlite::params![
            in_game_date,
            player_name,
            buyer_team_id,
            ea_player_id,
            subject,
            outcome.reply,
            serde_json::json!({
                "talk_type": "clause_stay",
                "offer_kind": offer_kind,
                "stays": outcome.stays,
                "stay_score": outcome.stay_score,
                "clause_fee": clause_fee,
                "buyer_team_name": buyer_team_name,
                "offered_wage": offered_wage,
                "offered_years": offered_years,
                "new_clause": outcome.new_clause,
                "morale_delta": outcome.morale_delta,
                "context_note": outcome.context_note,
            })
            .to_string(),
            if outcome.stays { 0 } else { 1 },
        ],
    )?;
    if outcome.stays && offer_kind == "promise_renewal" {
        // Promesa registrada (90 días): se cumple al renovar de verdad.
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM player_promises WHERE ea_player_id = ?1 AND promise_type = 'renewal' AND status = 'active'",
                [ea_player_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if exists == 0 {
            let deadline = crate::engine::inbox::add_days_dd_mm_yyyy(&in_game_date, 90);
            conn.execute(
                "INSERT OR IGNORE INTO player_promises (
                    ea_player_id, player_name, promise_type, baseline_minutes,
                    baseline_matches, target_delta_minutes, created_date, deadline_date, status, resolved_date
                 ) VALUES (?1, ?2, 'renewal', 0, 0, 0, ?3, ?4, 'active', '')",
                rusqlite::params![ea_player_id, player_name, in_game_date, deadline],
            )?;
        }
    }
    insert_news_draft(
        conn,
        &crate::engine::news::clause_stay_news(
            &season_label,
            &in_game_date,
            ea_player_id,
            &player_name,
            &user_team_name,
            &buyer_team_name,
            clause_fee,
            outcome.stays,
            renewed,
            Some(talk_id),
        ),
    );
    Ok(ClauseStayResult {
        stays: outcome.stays,
        outcome: outcome.outcome.clone(),
        morale_delta: outcome.morale_delta,
        reply: outcome.reply.clone(),
        context_note: outcome.context_note.clone(),
        stay_score: outcome.stay_score,
        new_clause: outcome.new_clause,
        message: subject,
    })
}


#[derive(Debug, Clone, Serialize)]
pub struct ConversationView {
    pub session_id: i64,
    pub player_name: String,
    pub topic: String,
    pub turn: i64,
    pub total_turns: i64,
    pub mood: String,
    pub transcript: Vec<crate::engine::talks::ConversationLine>,
    pub options: Vec<crate::engine::talks::ConversationOption>,
    pub blocked_reason: Option<String>,
    pub resolution: Option<crate::engine::talks::ConversationResolution>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ClauseConversationInput {
    pub buyer_team_id: i64,
    pub buyer_team_name: String,
    pub buyer_ovr: Option<i64>,
    pub user_team_ovr: Option<i64>,
    pub clause_fee: i64,
    pub offer_kind: String,
    pub offered_wage: i64,
    pub offered_years: i64,
    pub new_clause: i64,
}

fn conversation_view(
    session_id: i64,
    player_name: &str,
    state: &crate::engine::talks::ConversationState,
) -> ConversationView {
    ConversationView {
        session_id,
        player_name: player_name.to_string(),
        topic: state.topic.clone(),
        turn: state.turn,
        total_turns: crate::engine::talks::CONVERSATION_TURNS,
        mood: crate::engine::talks::conversation_mood(state).to_string(),
        transcript: state.transcript.clone(),
        options: crate::engine::talks::conversation_options(state),
        blocked_reason: None,
        resolution: state.resolution.clone(),
    }
}

fn blocked_conversation_view(player_name: &str, topic: &str, reason: String) -> ConversationView {
    ConversationView {
        session_id: 0,
        player_name: player_name.to_string(),
        topic: topic.to_string(),
        turn: 0,
        total_turns: crate::engine::talks::CONVERSATION_TURNS,
        mood: "neutral".to_string(),
        transcript: Vec::new(),
        options: Vec::new(),
        blocked_reason: Some(reason),
        resolution: None,
    }
}

fn build_talk_context(
    conn: &Connection,
    ea_player_id: i64,
    player_name: &str,
    in_game_date: &str,
    live: &Option<bridge::LiveSquadPlayer>,
) -> crate::engine::talks::TalkContext {
    let (injured_severe, injured_any): (bool, bool) = conn
        .query_row(
            "SELECT
                COALESCE(MAX(CASE WHEN severity = 'severe' THEN 1 ELSE 0 END), 0),
                COUNT(*)
             FROM player_injuries WHERE ea_player_id = ?1 AND status = 'active'",
            [ea_player_id],
            |r| Ok((r.get::<_, i64>(0)? != 0, r.get::<_, i64>(1)? > 0)),
        )
        .unwrap_or((false, false));
    let has_active_promise: bool = conn
        .query_row(
            "SELECT COUNT(*) FROM player_promises WHERE ea_player_id = ?1 AND promise_type = 'minutes' AND status = 'active'",
            [ea_player_id],
            |r| r.get::<_, i64>(0),
        )
        .map(|n| n > 0)
        .unwrap_or(false);
    let current_year: i64 = in_game_date
        .split('/')
        .nth(2)
        .and_then(|y| y.parse().ok())
        .unwrap_or(2025);
    match live {
        Some(p) => crate::engine::talks::context_from_player(
            p,
            current_year,
            injured_severe,
            injured_any,
            has_active_promise,
        ),
        None => crate::engine::talks::TalkContext {
            player_name: player_name.to_string(),
            current_year,
            injured_severe,
            injured_any,
            has_active_promise,
            ..Default::default()
        },
    }
}

/// Inicia (o reanuda) una conversación con decisiones con un jugador.
/// La sesión vive en `player_talks` (outcome='in_progress', estado en
/// `transcript_json`): abandonar y volver reanuda la misma conversación,
/// sin reroll. Enfriamientos y bloqueos igual que la charla clásica.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn start_player_conversation(
    state: State<'_, AppState>,
    ea_player_id: i64,
    player_name: String,
    topic: String,
    in_game_date: String,
    player: Option<bridge::LiveSquadPlayer>,
    squad: Option<Vec<bridge::LiveSquadPlayer>>,
    clause: Option<ClauseConversationInput>,
) -> Result<ConversationView, AppError> {
    if ea_player_id <= 0 {
        return Err(AppError::Message("Jugador no válido".to_string()));
    }
    if !matches!(
        topic.as_str(),
        "motivate" | "praise" | "warn" | "promise_minutes" | "discuss_exit" | "contract_future" | "request_exit" | "clause_discuss" | "loan_discuss" | "clause_stay"
    ) {
        return Err(AppError::Message(format!("Tema de conversación no válido: {topic}")));
    }
    if topic == "clause_stay" {
        let c = clause
            .as_ref()
            .ok_or_else(|| AppError::Message("Faltan los datos de la cláusula".to_string()))?;
        if c.clause_fee <= 0 || c.offered_wage <= 0 {
            return Err(AppError::Message("Oferta de retención no válida".to_string()));
        }
        if !matches!(c.offer_kind.as_str(), "renewal" | "promise_renewal") {
            return Err(AppError::Message(format!("Tipo de oferta no válido: {}", c.offer_kind)));
        }
    }
    let live = player.or_else(|| {
        squad
            .as_ref()
            .and_then(|sq| sq.iter().find(|p| p.playerid == ea_player_id).cloned())
    });
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;

    // Historial: enfriamiento, rendimientos decrecientes y sesiones previas.
    let mut last_any: Option<i64> = None;
    let mut last_same: Option<i64> = None;
    let mut prior_30d = 0_i64;
    let mut sessions: Vec<(i64, String, String, String)> = Vec::new(); // id, talk_type, outcome, transcript_json
    if let Ok(mut stmt) = conn.prepare(
        "SELECT id, talk_type, in_game_date, outcome, transcript_json
         FROM player_talks WHERE ea_player_id = ?1 ORDER BY id DESC",
    ) {
        if let Ok(rows) = stmt.query_map([ea_player_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        }) {
            for (id, ttype, date, outcome, transcript_json) in rows.flatten() {
                if !transcript_json.is_empty() {
                    sessions.push((id, ttype.clone(), outcome, transcript_json));
                }
                if let Some(days) =
                    crate::engine::inbox::days_between_dd_mm_yyyy(&date, &in_game_date)
                {
                    if days < 0 {
                        continue;
                    }
                    if last_any.is_none() {
                        last_any = Some(days);
                    }
                    if ttype == topic && last_same.is_none() {
                        last_same = Some(days);
                    }
                    if days <= 30 {
                        prior_30d += 1;
                    }
                }
            }
        }
    }

    // Reanudar sesión en curso (mismo tema; en cláusula, mismo comprador y
    // misma cláusula) o devolver la ya resuelta de cláusula si la oferta no
    // mejora: nada de reroll abandonando la conversación.
    for (id, ttype, outcome, transcript_json) in &sessions {
        if *ttype != topic {
            continue;
        }
        let Ok(prev) =
            serde_json::from_str::<crate::engine::talks::ConversationState>(transcript_json)
        else {
            continue;
        };
        if topic == "clause_stay" {
            let c = clause.as_ref().expect("cláusula validada");
            let same_clause = prev.buyer_team_id == Some(c.buyer_team_id)
                && prev
                    .clause_offer
                    .as_ref()
                    .map(|o| o.clause_fee == c.clause_fee)
                    .unwrap_or(false);
            if !same_clause {
                continue;
            }
            if outcome == "in_progress" {
                return Ok(conversation_view(*id, &player_name, &prev));
            }
            if prev.resolution.as_ref().and_then(|r| r.stays) == Some(true) {
                return Ok(conversation_view(*id, &player_name, &prev));
            }
            // Resuelta y se va: solo se puede reintentar mejorando la oferta.
            let old = prev.clause_offer.as_ref().expect("oferta previa");
            let better = c.offered_wage > old.offered_wage
                || (c.offer_kind == "renewal" && old.kind == "promise_renewal");
            if !better {
                return Ok(conversation_view(*id, &player_name, &prev));
            }
            break;
        } else if outcome == "in_progress" {
            return Ok(conversation_view(*id, &player_name, &prev));
        }
    }

    if topic != "clause_stay" {
        if let Some(reason) = crate::engine::talks::cooldown_block(last_any, last_same) {
            return Ok(blocked_conversation_view(&player_name, &topic, reason));
        }
    }

    let ctx = build_talk_context(conn, ea_player_id, &player_name, &in_game_date, &live);
    if topic == "promise_minutes" {
        if ctx.has_active_promise {
            return Ok(blocked_conversation_view(
                &player_name,
                &topic,
                "Ya tiene una promesa activa; cúmplela antes de prometer otra.".to_string(),
            ));
        }
        if ctx.injured_severe {
            return Ok(blocked_conversation_view(
                &player_name,
                &topic,
                "Está de baja grave: no puedes prometerle minutos ahora.".to_string(),
            ));
        }
    }

    let (clause_offer, buyer_team_id, seed) = if topic == "clause_stay" {
        let c = clause.as_ref().expect("cláusula validada");
        let offer = crate::engine::talks::ClauseStayOffer {
            kind: c.offer_kind.clone(),
            offered_wage: c.offered_wage,
            offered_years: c.offered_years.clamp(1, 6),
            new_clause: c.new_clause.max(c.clause_fee),
            clause_fee: c.clause_fee,
            buyer_name: c.buyer_team_name.clone(),
            buyer_ovr: c.buyer_ovr,
            user_team_ovr: c.user_team_ovr,
        };
        // Misma semilla anti-reroll que convince_player_to_stay.
        let seed = crate::engine::rng::career_date_seed(
            &career_seed(conn).to_string(),
            "clause-stay",
            (ea_player_id as u64)
                ^ ((c.buyer_team_id as u64).wrapping_mul(0x9E37_79B9))
                ^ (c.clause_fee as u64),
        );
        (Some(offer), Some(c.buyer_team_id), seed)
    } else {
        let seed = crate::engine::rng::career_date_seed(
            &career_seed(conn).to_string(),
            &in_game_date,
            (ea_player_id as u64) ^ crate::engine::rng::hash_str(&topic),
        );
        (None, None, seed)
    };
    let baseline_minutes = live
        .as_ref()
        .and_then(|p| p.minutes_played)
        .unwrap_or_else(|| {
            crate::engine::valuation::estimate_minutes(
                live.as_ref().and_then(|p| p.apps).unwrap_or(0),
            )
        })
        .max(0);
    let baseline_matches = live.as_ref().and_then(|p| p.apps).unwrap_or(0).max(0);
    let conv = crate::engine::talks::new_conversation(
        &topic,
        ctx,
        prior_30d,
        seed,
        clause_offer,
        buyer_team_id,
        baseline_minutes,
        baseline_matches,
    );
    conn.execute(
        "INSERT INTO player_talks (ea_player_id, player_name, talk_type, in_game_date, morale_delta, message, outcome, context_note, transcript_json)
         VALUES (?1, ?2, ?3, ?4, 0, '', 'in_progress', '', ?5)",
        rusqlite::params![
            ea_player_id,
            player_name,
            topic,
            in_game_date,
            serde_json::to_string(&conv).unwrap_or_default(),
        ],
    )?;
    let session_id = conn.last_insert_rowid();
    Ok(conversation_view(session_id, &player_name, &conv))
}

/// Responde a la decisión actual de la conversación. Al resolver (tercera
/// decisión) aplica consecuencias una sola vez: moral efectiva vía
/// player_talks, Buzón, promesas y, en cláusula, noticia. Repetir la
/// llamada sobre una sesión resuelta devuelve el mismo resultado.
#[tauri::command]
pub fn reply_player_conversation(
    state: State<'_, AppState>,
    session_id: i64,
    option_id: String,
    in_game_date: String,
    season_label: String,
    user_team_name: String,
) -> Result<ConversationView, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let (ea_player_id, player_name, _talk_type, outcome, transcript_json): (
        i64,
        String,
        String,
        String,
        String,
    ) = conn
        .query_row(
            "SELECT ea_player_id, player_name, talk_type, outcome, transcript_json
             FROM player_talks WHERE id = ?1",
            [session_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                ))
            },
        )
        .map_err(|_| AppError::Message("Conversación no encontrada".to_string()))?;
    let conv: crate::engine::talks::ConversationState = serde_json::from_str(&transcript_json)
        .map_err(|_| AppError::Message("Conversación corrupta o de una versión anterior".to_string()))?;
    if outcome != "in_progress" || conv.resolution.is_some() {
        return Ok(conversation_view(session_id, &player_name, &conv));
    }
    let conv = crate::engine::talks::conversation_reply(conv, &option_id)
        .map_err(AppError::Message)?;
    let transcript_json = serde_json::to_string(&conv).unwrap_or_default();
    let Some(resolution) = conv.resolution.clone() else {
        conn.execute(
            "UPDATE player_talks SET transcript_json = ?1 WHERE id = ?2",
            rusqlite::params![transcript_json, session_id],
        )?;
        return Ok(conversation_view(session_id, &player_name, &conv));
    };

    // Resolución: consecuencias una sola vez sobre la misma fila.
    conn.execute(
        "UPDATE player_talks
         SET morale_delta = ?1, message = ?2, outcome = ?3, context_note = ?4, transcript_json = ?5
         WHERE id = ?6 AND outcome = 'in_progress'",
        rusqlite::params![
            resolution.morale_delta,
            resolution.reply,
            resolution.outcome,
            resolution.context_note,
            transcript_json,
            session_id,
        ],
    )?;
    let is_clause = conv.topic == "clause_stay";
    let offer = conv.clause_offer.clone();
    let subject = if is_clause {
        let o = offer.as_ref().expect("oferta de cláusula");
        if resolution.stays == Some(true) {
            if o.kind == "renewal" {
                format!("{player_name} renueva y se queda pese a la cláusula pagada")
            } else {
                format!("{player_name} se queda con promesa de renovación")
            }
        } else {
            format!("{player_name} rechaza quedarse y sale por su cláusula")
        }
    } else {
        match conv.topic.as_str() {
            "motivate" => format!("Conversación motivadora con {player_name}"),
            "praise" => format!("Felicitas a {player_name} por su rendimiento"),
            "warn" => format!("Advertencia a {player_name}"),
            "promise_minutes" => format!("Promesa de minutos a {player_name}"),
            "contract_future" => format!("Acuerdo de contrato con {player_name}"),
            "request_exit" => format!("{player_name} pide salir"),
            "clause_discuss" => format!("Hablas de la cláusula con {player_name}"),
            "loan_discuss" => format!("Hablas de una cesión con {player_name}"),
            _ => format!("Hablas de su futuro con {player_name}"),
        }
    };
    conn.execute(
        "INSERT INTO inbox_messages (
            in_game_date, category, sender_name, sender_team_id,
            ea_player_id, player_name, subject, body, payload_json, status, requires_action
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?3, ?6, ?7, ?8, 'unread', ?9)",
        rusqlite::params![
            in_game_date,
            if is_clause { "clause_stay" } else { "player_talk" },
            player_name,
            conv.buyer_team_id,
            ea_player_id,
            subject,
            resolution.reply,
            serde_json::json!({
                "talk_type": conv.topic,
                "morale_delta": resolution.morale_delta,
                "outcome": resolution.outcome,
                "context_note": resolution.context_note,
                "rapport": conv.rapport,
                "choices": conv.choices,
                "transcript": conv.transcript,
                "stays": resolution.stays,
                "stay_score": resolution.stay_score,
                "offer_kind": offer.as_ref().map(|o| o.kind.clone()),
                "clause_fee": offer.as_ref().map(|o| o.clause_fee),
                "buyer_team_name": offer.as_ref().map(|o| o.buyer_name.clone()),
                "offered_wage": offer.as_ref().map(|o| o.offered_wage),
                "offered_years": offer.as_ref().map(|o| o.offered_years),
                "new_clause": resolution.new_clause,
            })
            .to_string(),
            if is_clause && resolution.stays != Some(true) { 1 } else { 0 },
        ],
    )?;
    if let Some(target) = resolution.promise_target_minutes {
        let deadline = crate::engine::inbox::add_days_dd_mm_yyyy(&in_game_date, 30);
        conn.execute(
            "INSERT OR IGNORE INTO player_promises (
                ea_player_id, player_name, promise_type, baseline_minutes,
                baseline_matches, target_delta_minutes, created_date, deadline_date, status, resolved_date
             ) VALUES (?1, ?2, 'minutes', ?3, ?4, ?5, ?6, ?7, 'active', '')",
            rusqlite::params![
                ea_player_id,
                player_name,
                conv.baseline_minutes,
                conv.baseline_matches,
                target,
                in_game_date,
                deadline,
            ],
        )?;
    }

    // Acuerdos de las charlas nuevas: quedan en player_promises con fecha,
    // para que el aviso se quite ahora y reaparezca cuando toque revisar.
    {
        let agreement: Option<(&str, String)> = match conv.topic.as_str() {
            "contract_future" if conv.choices.iter().any(|c| c == "acuerdo_renovar") => {
                Some(("renewal", crate::engine::inbox::add_days_dd_mm_yyyy(&in_game_date, 90)))
            }
            "contract_future" if conv.choices.iter().any(|c| c == "acuerdo_revisar") => {
                // Final de temporada: 30/6 del año en curso si aún no pasó,
                // si no el siguiente; mínimo 45 días para que no reaparezca ya.
                let parts: Vec<i64> = in_game_date.split('/').filter_map(|x| x.parse().ok()).collect();
                let (d, m, y) = if parts.len() == 3 { (parts[0], parts[1], parts[2]) } else { (1, 8, 2025) };
                let end_year = if m > 6 || (m == 6 && d > 30) { y + 1 } else { y };
                let mut deadline = format!("30/6/{end_year}");
                if crate::engine::inbox::days_between_dd_mm_yyyy(&in_game_date, &deadline)
                    .map(|days| days < 45)
                    .unwrap_or(true)
                {
                    deadline = crate::engine::inbox::add_days_dd_mm_yyyy(&in_game_date, 90);
                }
                Some(("contract_review", deadline))
            }
            "clause_discuss" if conv.choices.iter().any(|c| c == "subir_clausula") => {
                Some(("renewal", crate::engine::inbox::add_days_dd_mm_yyyy(&in_game_date, 90)))
            }
            "loan_discuss" if conv.choices.iter().any(|c| c == "cesion_con_minutos") => {
                Some(("loan_review", crate::engine::inbox::add_days_dd_mm_yyyy(&in_game_date, 45)))
            }
            _ => None,
        };
        if let Some((ptype, deadline)) = agreement {
            if resolution.outcome != "negative" {
                let exists: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM player_promises WHERE ea_player_id = ?1 AND promise_type = ?2 AND status = 'active'",
                        rusqlite::params![ea_player_id, ptype],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                if exists == 0 {
                    conn.execute(
                        "INSERT OR IGNORE INTO player_promises (
                            ea_player_id, player_name, promise_type, baseline_minutes,
                            baseline_matches, target_delta_minutes, created_date, deadline_date, status, resolved_date
                         ) VALUES (?1, ?2, ?3, 0, 0, 0, ?4, ?5, 'active', '')",
                        rusqlite::params![ea_player_id, player_name, ptype, in_game_date, deadline],
                    )?;
                }
            }
        }
    }
    if is_clause {
        let o = offer.as_ref().expect("oferta de cláusula");
        let stays = resolution.stays == Some(true);
        if stays && o.kind == "promise_renewal" {
            let exists: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM player_promises WHERE ea_player_id = ?1 AND promise_type = 'renewal' AND status = 'active'",
                    [ea_player_id],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            if exists == 0 {
                let deadline = crate::engine::inbox::add_days_dd_mm_yyyy(&in_game_date, 90);
                conn.execute(
                    "INSERT OR IGNORE INTO player_promises (
                        ea_player_id, player_name, promise_type, baseline_minutes,
                        baseline_matches, target_delta_minutes, created_date, deadline_date, status, resolved_date
                     ) VALUES (?1, ?2, 'renewal', 0, 0, 0, ?3, ?4, 'active', '')",
                    rusqlite::params![ea_player_id, player_name, in_game_date, deadline],
                )?;
            }
        }
        insert_news_draft(
            conn,
            &crate::engine::news::clause_stay_news(
                &season_label,
                &in_game_date,
                ea_player_id,
                &player_name,
                &user_team_name,
                &o.buyer_name,
                o.clause_fee,
                stays,
                stays && o.kind == "renewal",
                Some(session_id),
            ),
        );
    }
    Ok(conversation_view(session_id, &player_name, &conv))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeasonArchiveRow {
    pub season_label: String,
    pub user_team_name: String,
    pub league_name: String,
    pub league_pos: Option<i64>,
    pub played: i64,
    pub won: i64,
    pub drawn: i64,
    pub lost: i64,
    pub gf: i64,
    pub ga: i64,
    pub pts: i64,
    pub trophies: String,
}

/// Archiva (o actualiza) el resumen de una temporada. La UI lo llama
/// automáticamente al detectar cambio de temporada y también manualmente.
#[tauri::command]
pub fn archive_season(
    state: State<'_, AppState>,
    row: SeasonArchiveRow,
) -> Result<Vec<SeasonArchiveRow>, AppError> {
    validate_season_label(&row.season_label)?;
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    conn.execute(
        "INSERT INTO season_archive (
            season_label, user_team_name, league_name, league_pos,
            played, won, drawn, lost, gf, ga, pts, trophies, archived_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, datetime('now'))
         ON CONFLICT(season_label, user_team_name) DO UPDATE SET
            league_name = excluded.league_name,
            league_pos = COALESCE(excluded.league_pos, season_archive.league_pos),
            played = MAX(season_archive.played, excluded.played),
            won = MAX(season_archive.won, excluded.won),
            drawn = MAX(season_archive.drawn, excluded.drawn),
            lost = MAX(season_archive.lost, excluded.lost),
            gf = MAX(season_archive.gf, excluded.gf),
            ga = MAX(season_archive.ga, excluded.ga),
            pts = MAX(season_archive.pts, excluded.pts),
            trophies = CASE WHEN excluded.trophies != '' THEN excluded.trophies ELSE season_archive.trophies END,
            archived_at = datetime('now')",
        rusqlite::params![
            row.season_label,
            row.user_team_name,
            row.league_name,
            row.league_pos,
            row.played.max(0),
            row.won.max(0),
            row.drawn.max(0),
            row.lost.max(0),
            row.gf.max(0),
            row.ga.max(0),
            row.pts.max(0),
            row.trophies,
        ],
    )?;
    list_season_archive_inner(conn)
}

fn list_season_archive_inner(
    conn: &rusqlite::Connection,
) -> Result<Vec<SeasonArchiveRow>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT season_label, user_team_name, league_name, league_pos,
                played, won, drawn, lost, gf, ga, pts, trophies
         FROM season_archive ORDER BY season_label ASC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(SeasonArchiveRow {
            season_label: r.get(0)?,
            user_team_name: r.get(1)?,
            league_name: r.get(2)?,
            league_pos: r.get(3)?,
            played: r.get(4)?,
            won: r.get(5)?,
            drawn: r.get(6)?,
            lost: r.get(7)?,
            gf: r.get(8)?,
            ga: r.get(9)?,
            pts: r.get(10)?,
            trophies: r.get(11)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}


#[tauri::command]
pub fn list_season_archive(
    state: State<'_, AppState>,
) -> Result<Vec<SeasonArchiveRow>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    list_season_archive_inner(conn)
}

/// Avisos automáticos de sanción por acumulación: apercibidos con 4 amarillas
/// (ciclo habitual de 5) y sancionados al llegar a múltiplos de 5.
#[tauri::command]
pub fn generate_sanction_alerts(
    state: State<'_, AppState>,
    squad: Vec<bridge::LiveSquadPlayer>,
    in_game_date: String,
) -> Result<usize, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let mut created = 0usize;
    for p in &squad {
        let yellows = p.yellow_cards.unwrap_or(0);
        let (subject, body) = if yellows > 0 && yellows % 5 == 0 {
            (
                format!(
                    "Sanción por acumulación: {} ({} amarillas)",
                    p.name.as_deref().unwrap_or("Jugador"),
                    yellows
                ),
                "Cumple ciclo de tarjetas: revisa si está sancionado para el próximo partido de su competición.".to_string(),
            )
        } else if yellows % 5 == 4 {
            (
                format!(
                    "Apercibido de sanción: {} ({} amarillas)",
                    p.name.as_deref().unwrap_or("Jugador"),
                    yellows
                ),
                "Una amarilla más y cumplirá ciclo de sanción. Valora rotarlo o pedirle cautela.".to_string(),
            )
        } else {
            continue;
        };
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM inbox_messages WHERE category = 'sanction_alert' AND subject = ?1",
                [&subject],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if exists == 0 {
            if yellows > 0 && yellows % 5 == 0 {
                let season = season_label_from_date_str(&in_game_date);
                insert_news_draft(
                    conn,
                    &crate::engine::news::sanction_news(
                        &season,
                        &in_game_date,
                        p.playerid,
                        p.name.as_deref().unwrap_or("Jugador"),
                        yellows,
                    ),
                );
            }
            conn.execute(
                "INSERT INTO inbox_messages (
                    in_game_date, category, sender_name, sender_team_id,
                    ea_player_id, player_name, subject, body, payload_json, status, requires_action
                 ) VALUES (?1, 'sanction_alert', 'Competición', NULL, ?2, ?3, ?4, ?5, '{}', 'unread', 1)",
                rusqlite::params![
                    in_game_date,
                    p.playerid,
                    p.name.clone().unwrap_or_default(),
                    subject,
                    body,
                ],
            )?;
            created += 1;
        }
    }
    Ok(created)
}

#[tauri::command]
pub fn simulate_other_league_stats(
    players: Vec<crate::engine::simulation::SimPlayerInput>,
    matchdays: i64,
    seed: u64,
) -> Vec<crate::engine::simulation::SimPlayerStats> {
    crate::engine::simulation::simulate_other_league_stats(&players, matchdays, seed)
}

#[tauri::command]
pub fn preview_performance_ovr(
    players: Vec<crate::engine::simulation::PerformanceOvrInput>,
) -> Vec<crate::engine::simulation::PerformanceOvrResult> {
    players
        .iter()
        .map(crate::engine::simulation::performance_ovr)
        .collect()
}

#[derive(Debug, Clone, Deserialize)]
pub struct DynamicOvrUpdateInput {
    pub ea_player_id: i64,
    pub new_ovr: i64,
}

#[tauri::command]
pub fn apply_dynamic_ovr_updates(
    state: State<'_, AppState>,
    updates: Vec<DynamicOvrUpdateInput>,
) -> Result<usize, AppError> {
    let mut guard = lock_db(&state)?;
    let conn = guard.as_mut().ok_or(AppError::NoCareerOpen)?;
    let tx = conn.transaction()?;
    let mut updated = 0usize;
    {
        let mut stmt = tx.prepare(
            "UPDATE players
             SET ovr = ?1,
                 pot = MIN(96, MAX(pot, ?1))
             WHERE ea_player_id = ?2",
        )?;
        for u in &updates {
            let ovr = u.new_ovr.clamp(40, 97);
            if u.ea_player_id > 0 {
                updated += stmt.execute(rusqlite::params![ovr, u.ea_player_id])?;
            }
        }
    }
    tx.commit()?;
    Ok(updated)
}


// ---------------------------------------------------------------------------
// Sexta pasada: rueda de prensa, ojeo con informes y academia.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct PressView {
    pub session_id: i64,
    pub kind: String,
    pub title: String,
    pub turn: i64,
    pub total_turns: i64,
    pub mood: String,
    pub transcript: Vec<crate::engine::talks::ConversationLine>,
    pub options: Vec<crate::engine::talks::ConversationOption>,
    pub blocked_reason: Option<String>,
    pub resolution: Option<crate::engine::press::PressResolution>,
    pub dedupe_key: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PressDeltaRow {
    pub board_delta: i64,
    pub fans_delta: i64,
    pub squad_delta: i64,
    pub days_ago: i64,
    pub in_game_date: String,
    pub kind: String,
}

fn press_title(ctx: &crate::engine::press::PressContext) -> String {
    if ctx.kind == "post" {
        match (ctx.user_goals, ctx.opp_goals) {
            (Some(u), Some(o)) => format!(
                "Rueda de prensa post-partido: {} {u}-{o} {} ({})",
                ctx.user_team_name, ctx.opponent_name, ctx.comp_name
            ),
            _ => format!("Rueda de prensa post-partido ante {}", ctx.opponent_name),
        }
    } else {
        format!(
            "Rueda de prensa previa: {} vs {} ({})",
            ctx.user_team_name, ctx.opponent_name, ctx.comp_name
        )
    }
}

fn press_view(
    session_id: i64,
    dedupe_key: &str,
    state: &crate::engine::press::PressState,
) -> PressView {
    PressView {
        session_id,
        kind: state.ctx.kind.clone(),
        title: press_title(&state.ctx),
        turn: state.turn,
        total_turns: crate::engine::press::PRESS_TURNS,
        mood: crate::engine::press::press_mood(state).to_string(),
        transcript: state.transcript.clone(),
        options: crate::engine::press::press_options(state),
        blocked_reason: None,
        resolution: state.resolution.clone(),
        dedupe_key: dedupe_key.to_string(),
    }
}

/// Inicia (o reanuda) la rueda de prensa de un partido. Una por partido y
/// tipo (`dedupe_key` único): repetir no genera otra ni permite reroll.
#[tauri::command]
pub fn start_press_conference(
    state: State<'_, AppState>,
    input: crate::engine::press::PressContext,
) -> Result<PressView, AppError> {
    if !matches!(input.kind.as_str(), "pre" | "post") {
        return Err(AppError::Message(format!(
            "Tipo de rueda de prensa no válido: {}",
            input.kind
        )));
    }
    validate_season_label(&input.season_label)?;
    if input.opponent_name.trim().is_empty() || input.match_date_int <= 0 {
        return Err(AppError::Message(
            "Faltan el rival o la fecha del partido para la rueda de prensa".to_string(),
        ));
    }
    if input.kind == "post" && (input.user_goals.is_none() || input.opp_goals.is_none()) {
        return Err(AppError::Message(
            "La rueda post-partido necesita el resultado registrado".to_string(),
        ));
    }
    let dedupe_key = format!(
        "press:{}:{}:{}:{}",
        input.kind,
        input.season_label,
        input.match_date_int,
        input.opponent_name.trim().to_lowercase()
    );
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    if let Ok((id, transcript_json)) = conn.query_row(
        "SELECT id, transcript_json FROM press_conferences WHERE dedupe_key = ?1",
        [&dedupe_key],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
    ) {
        let prev: crate::engine::press::PressState = serde_json::from_str(&transcript_json)
            .map_err(|_| AppError::Message("Rueda de prensa corrupta".to_string()))?;
        return Ok(press_view(id, &dedupe_key, &prev));
    }
    let seed = crate::engine::rng::career_date_seed(
        &career_seed(conn).to_string(),
        &dedupe_key,
        crate::engine::rng::hash_str(&input.opponent_name),
    );
    let press = crate::engine::press::new_press(input.clone(), seed);
    conn.execute(
        "INSERT INTO press_conferences (
            dedupe_key, kind, season_label, in_game_date, match_date_int,
            comp_name, opponent_name, is_home, user_goals, opp_goals,
            outcome, transcript_json
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'in_progress', ?11)",
        rusqlite::params![
            dedupe_key,
            input.kind,
            input.season_label,
            input.in_game_date,
            input.match_date_int,
            input.comp_name,
            input.opponent_name,
            if input.is_home { 1 } else { 0 },
            input.user_goals,
            input.opp_goals,
            serde_json::to_string(&press).unwrap_or_default(),
        ],
    )?;
    let session_id = conn.last_insert_rowid();
    Ok(press_view(session_id, &dedupe_key, &press))
}

/// Responde a la pregunta actual. Al resolver aplica consecuencias una sola
/// vez: deltas Directiva/Afición/Vestuario (consumidos con decaimiento en
/// Club), mensaje en Buzón y noticia de club.
#[tauri::command]
pub fn reply_press_conference(
    state: State<'_, AppState>,
    session_id: i64,
    option_id: String,
    season_label: String,
    user_team_name: String,
) -> Result<PressView, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let (dedupe_key, outcome, transcript_json): (String, String, String) = conn
        .query_row(
            "SELECT dedupe_key, outcome, transcript_json FROM press_conferences WHERE id = ?1",
            [session_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|_| AppError::Message("Rueda de prensa no encontrada".to_string()))?;
    let press: crate::engine::press::PressState = serde_json::from_str(&transcript_json)
        .map_err(|_| AppError::Message("Rueda de prensa corrupta".to_string()))?;
    if outcome != "in_progress" || press.resolution.is_some() {
        return Ok(press_view(session_id, &dedupe_key, &press));
    }
    let press = crate::engine::press::press_reply(press, &option_id).map_err(AppError::Message)?;
    let transcript_json = serde_json::to_string(&press).unwrap_or_default();
    let Some(resolution) = press.resolution.clone() else {
        conn.execute(
            "UPDATE press_conferences SET transcript_json = ?1 WHERE id = ?2",
            rusqlite::params![transcript_json, session_id],
        )?;
        return Ok(press_view(session_id, &dedupe_key, &press));
    };
    conn.execute(
        "UPDATE press_conferences
         SET outcome = ?1, board_delta = ?2, fans_delta = ?3, squad_delta = ?4,
             headline = ?5, transcript_json = ?6
         WHERE id = ?7 AND outcome = 'in_progress'",
        rusqlite::params![
            resolution.outcome,
            resolution.board_delta,
            resolution.fans_delta,
            resolution.squad_delta,
            resolution.headline,
            transcript_json,
            session_id,
        ],
    )?;
    let transcript_text = press
        .transcript
        .iter()
        .map(|l| {
            format!(
                "{}: {}",
                if l.speaker == "manager" { "Tú" } else { "Prensa" },
                l.text
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    conn.execute(
        "INSERT INTO inbox_messages (
            in_game_date, category, sender_name, sender_team_id,
            ea_player_id, player_name, subject, body, payload_json, status, requires_action
         ) VALUES (?1, 'press_conference', 'Prensa', NULL, NULL, NULL, ?2, ?3, ?4, 'unread', 0)",
        rusqlite::params![
            press.ctx.in_game_date,
            resolution.headline,
            format!("{}\n\n{}", resolution.context_note, transcript_text),
            serde_json::json!({
                "kind": press.ctx.kind,
                "board_delta": resolution.board_delta,
                "fans_delta": resolution.fans_delta,
                "squad_delta": resolution.squad_delta,
                "outcome": resolution.outcome,
                "choices": press.choices,
            })
            .to_string(),
        ],
    )?;
    insert_news_draft(
        conn,
        &crate::engine::news::NewsDraft {
            dedupe_key: format!("press:{session_id}"),
            season_label: if season_label.trim().is_empty() {
                press.ctx.season_label.clone()
            } else {
                season_label
            },
            in_game_date: press.ctx.in_game_date.clone(),
            date_int: crate::engine::news::date_int_from_es(&press.ctx.in_game_date),
            category: "club".to_string(),
            importance: 2,
            source_type: "press_conference".to_string(),
            source_id: Some(session_id),
            headline: resolution.headline.clone(),
            body: format!(
                "{} {}",
                resolution.context_note,
                if user_team_name.trim().is_empty() {
                    String::new()
                } else {
                    format!("Declaraciones del mánager de {user_team_name} en rueda de prensa.")
                }
            ),
            payload_json: serde_json::json!({ "nav": "club_info" }).to_string(),
            ea_player_id: None,
            ea_team_id: None,
        },
    );
    Ok(press_view(session_id, &dedupe_key, &press))
}

/// Deltas recientes de ruedas de prensa para Directiva/Afición/Vestuario
/// (decaimiento en la UI, igual que la moral efectiva de las charlas).
#[tauri::command]
pub fn list_press_deltas(
    state: State<'_, AppState>,
    in_game_date: String,
) -> Result<Vec<PressDeltaRow>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let mut stmt = conn.prepare(
        "SELECT board_delta, fans_delta, squad_delta, in_game_date, kind
         FROM press_conferences WHERE outcome != 'in_progress' ORDER BY id DESC LIMIT 60",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
        ))
    })?;
    let mut out = Vec::new();
    for (board, fans, squad, date, kind) in rows.flatten() {
        let days_ago = crate::engine::inbox::days_between_dd_mm_yyyy(&date, &in_game_date)
            .unwrap_or(999);
        if (0..=90).contains(&days_ago) {
            out.push(PressDeltaRow {
                board_delta: board,
                fans_delta: fans,
                squad_delta: squad,
                days_ago,
                in_game_date: date,
                kind,
            });
        }
    }
    Ok(out)
}

// --- Ojeo con informes ---

#[derive(Debug, Clone, Serialize)]
pub struct ScoutRow {
    pub id: i64,
    pub name: String,
    pub focus_type: String,
    pub focus_value: String,
    pub judging_ability: i64,
    pub judging_potential: i64,
    pub status: String,
    pub created_date: String,
    pub last_report_date: String,
    pub reports_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScoutReportRow {
    pub id: i64,
    pub scout_id: i64,
    pub scout_name: String,
    pub ea_player_id: i64,
    pub player_name: String,
    pub team_name: String,
    pub league_name: String,
    pub position: String,
    pub age: Option<i64>,
    pub ovr: i64,
    pub pot: i64,
    pub observed_ovr: i64,
    pub observed_pot: i64,
    pub grade: String,
    pub score: i64,
    pub recommendation: String,
    pub summary: String,
    pub strengths: String,
    pub concerns: String,
    pub est_value: i64,
    pub est_wage: i64,
    pub contract_until: i64,
    pub in_game_date: String,
    pub season_label: String,
    pub status: String,
}

fn validate_scout_focus(focus_type: &str) -> Result<(), AppError> {
    if matches!(
        focus_type,
        "league" | "position" | "free_agents" | "prospects" | "expiring" | "any"
    ) {
        Ok(())
    } else {
        Err(AppError::Message(format!(
            "Foco de ojeo no válido: {focus_type}"
        )))
    }
}

fn scout_ratings(conn: &Connection, salt: &str) -> (i64, i64) {
    let mut rng = crate::engine::rng::Rng::new(crate::engine::rng::career_date_seed(
        &career_seed(conn).to_string(),
        "scout",
        crate::engine::rng::hash_str(salt),
    ));
    (8 + rng.below(10), 8 + rng.below(10))
}

fn list_scouts_inner(conn: &Connection) -> Result<Vec<ScoutRow>, AppError> {
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM scouts", [], |r| r.get(0))?;
    // Sembrar solo la primera vez: si Adri borra todos los ojeadores, no
    // deben resucitar en la siguiente lectura.
    if count > 0 && meta_get(conn, "scouts_seeded").is_none() {
        meta_set(conn, "scouts_seeded", "1");
    }
    if count == 0 && meta_get(conn, "scouts_seeded").is_none() {
        // Equipo de ojeo inicial de Touchline (editable/borrable).
        for (name, focus_type, focus_value) in [
            ("Ojeador jefe", "prospects", ""),
            ("Ojeador 2", "free_agents", ""),
            ("Ojeador 3", "any", ""),
        ] {
            let (ja, jp) = scout_ratings(conn, name);
            conn.execute(
                "INSERT INTO scouts (name, focus_type, focus_value, judging_ability, judging_potential)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![name, focus_type, focus_value, ja, jp],
            )?;
        }
        meta_set(conn, "scouts_seeded", "1");
    }
    let mut stmt = conn.prepare(
        "SELECT s.id, s.name, s.focus_type, s.focus_value, s.judging_ability,
                s.judging_potential, s.status, s.created_date, s.last_report_date,
                (SELECT COUNT(*) FROM scout_reports r WHERE r.scout_id = s.id)
         FROM scouts s ORDER BY s.id ASC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(ScoutRow {
            id: r.get(0)?,
            name: r.get(1)?,
            focus_type: r.get(2)?,
            focus_value: r.get(3)?,
            judging_ability: r.get(4)?,
            judging_potential: r.get(5)?,
            status: r.get(6)?,
            created_date: r.get(7)?,
            last_report_date: r.get(8)?,
            reports_count: r.get(9)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}


#[tauri::command]
pub fn list_scouts(state: State<'_, AppState>) -> Result<Vec<ScoutRow>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    list_scouts_inner(conn)
}

#[tauri::command]
pub fn create_scout(
    state: State<'_, AppState>,
    name: String,
    focus_type: String,
    focus_value: String,
    in_game_date: String,
) -> Result<Vec<ScoutRow>, AppError> {
    validate_scout_focus(&focus_type)?;
    let name = if name.trim().is_empty() {
        "Ojeador".to_string()
    } else {
        name.trim().to_string()
    };
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let (ja, jp) = scout_ratings(conn, &format!("{name}|{in_game_date}"));
    conn.execute(
        "INSERT INTO scouts (name, focus_type, focus_value, judging_ability, judging_potential, created_date)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![name, focus_type, focus_value.trim(), ja, jp, in_game_date],
    )?;
    list_scouts_inner(conn)
}

#[tauri::command]
pub fn update_scout_assignment(
    state: State<'_, AppState>,
    scout_id: i64,
    name: String,
    focus_type: String,
    focus_value: String,
) -> Result<Vec<ScoutRow>, AppError> {
    validate_scout_focus(&focus_type)?;
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    conn.execute(
        "UPDATE scouts SET name = CASE WHEN ?1 != '' THEN ?1 ELSE name END,
                focus_type = ?2, focus_value = ?3 WHERE id = ?4",
        rusqlite::params![name.trim(), focus_type, focus_value.trim(), scout_id],
    )?;
    list_scouts_inner(conn)
}

#[tauri::command]
pub fn delete_scout(
    state: State<'_, AppState>,
    scout_id: i64,
) -> Result<Vec<ScoutRow>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    conn.execute("DELETE FROM scouts WHERE id = ?1", [scout_id])?;
    list_scouts_inner(conn)
}

fn list_scout_reports_inner(
    conn: &Connection,
    status: Option<&str>,
) -> Result<Vec<ScoutReportRow>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT r.id, r.scout_id, COALESCE(s.name, ''), r.ea_player_id, r.player_name,
                r.team_name, r.league_name, r.position, r.age, r.ovr, r.pot,
                r.observed_ovr, r.observed_pot, r.grade, r.score, r.recommendation,
                r.summary, r.strengths, r.concerns, r.est_value, r.est_wage,
                r.contract_until, r.in_game_date, r.season_label, r.status
         FROM scout_reports r LEFT JOIN scouts s ON s.id = r.scout_id
         WHERE (?1 IS NULL OR r.status = ?1)
         ORDER BY CASE r.status WHEN 'shortlisted' THEN 0 WHEN 'new' THEN 1 ELSE 2 END,
                  r.score DESC, r.id DESC
         LIMIT 300",
    )?;
    let rows = stmt.query_map([status], |r| {
        Ok(ScoutReportRow {
            id: r.get(0)?,
            scout_id: r.get(1)?,
            scout_name: r.get(2)?,
            ea_player_id: r.get(3)?,
            player_name: r.get(4)?,
            team_name: r.get(5)?,
            league_name: r.get(6)?,
            position: r.get(7)?,
            age: r.get(8)?,
            ovr: r.get(9)?,
            pot: r.get(10)?,
            observed_ovr: r.get(11)?,
            observed_pot: r.get(12)?,
            grade: r.get(13)?,
            score: r.get(14)?,
            recommendation: r.get(15)?,
            summary: r.get(16)?,
            strengths: r.get(17)?,
            concerns: r.get(18)?,
            est_value: r.get(19)?,
            est_wage: r.get(20)?,
            contract_until: r.get(21)?,
            in_game_date: r.get(22)?,
            season_label: r.get(23)?,
            status: r.get(24)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}


#[tauri::command]
pub fn list_scout_reports(
    state: State<'_, AppState>,
    status: Option<String>,
) -> Result<Vec<ScoutReportRow>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    list_scout_reports_inner(conn, status.as_deref())
}

#[tauri::command]
pub fn set_scout_report_status(
    state: State<'_, AppState>,
    report_id: i64,
    status: String,
) -> Result<Vec<ScoutReportRow>, AppError> {
    if !matches!(status.as_str(), "new" | "shortlisted" | "dismissed") {
        return Err(AppError::Message(format!(
            "Estado de informe no válido: {status}"
        )));
    }
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    conn.execute(
        "UPDATE scout_reports SET status = ?1 WHERE id = ?2",
        rusqlite::params![status, report_id],
    )?;
    list_scout_reports_inner(conn, None)
}

/// Ejecuta la asignación de un ojeador sobre jugadores reales sincronizados
/// (BD de la carrera), excluyendo tu plantilla. Genera/actualiza hasta 12
/// informes; los marcados como objetivo/descartados conservan su estado.
#[tauri::command]
pub fn run_scout_assignment(
    state: State<'_, AppState>,
    scout_id: i64,
    in_game_date: String,
    season_label: String,
    user_team_id: Option<i64>,
    reference_year: i64,
) -> Result<Vec<ScoutReportRow>, AppError> {
    validate_season_label(&season_label)?;
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let (focus_type, focus_value, ja, jp): (String, String, i64, i64) = conn
        .query_row(
            "SELECT focus_type, focus_value, judging_ability, judging_potential FROM scouts WHERE id = ?1",
            [scout_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(|_| AppError::Message("Ojeador no encontrado".to_string()))?;

    // Género y nivel medio de tu plantilla desde la BD sincronizada.
    let (gender, squad_avg_ovr): (i64, Option<i64>) = match user_team_id {
        Some(tid) => {
            let g: i64 = conn
                .query_row(
                    "SELECT COALESCE(gender, 0) FROM teams WHERE ea_team_id = ?1",
                    [tid],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            let avg: Option<f64> = conn
                .query_row(
                    "SELECT AVG(p.ovr) FROM players p JOIN teams t ON t.id = p.team_id
                     WHERE t.ea_team_id = ?1 AND p.is_retired = 0",
                    [tid],
                    |r| r.get(0),
                )
                .unwrap_or(None);
            (g, avg.map(|v| v.round() as i64))
        }
        None => (0, None),
    };
    // Necesidad por posición: menos de 2 en tu plantilla.
    let mut position_counts: std::collections::HashMap<String, i64> =
        std::collections::HashMap::new();
    if let Some(tid) = user_team_id {
        if let Ok(mut stmt) = conn.prepare(
            "SELECT p.position, COUNT(*) FROM players p JOIN teams t ON t.id = p.team_id
             WHERE t.ea_team_id = ?1 AND p.is_retired = 0 GROUP BY p.position",
        ) {
            if let Ok(rows) = stmt.query_map([tid], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            }) {
                for (pos, n) in rows.flatten() {
                    position_counts.insert(pos, n);
                }
            }
        }
    }

    let free_cond = "(t.id IS NULL OR t.league_id IS NULL OR t.is_national_team = 1 \
                     OR t.ea_team_id IN (111592, 131368) OR l.ea_league_id IN (78, 2136, 383))";
    let mut sql = format!(
        "SELECT p.ea_player_id, p.full_name,
                CASE WHEN {free_cond} THEN 'Agente Libre' ELSE t.name END,
                COALESCE(l.name, ''), p.position, p.birth_date, p.ovr, p.pot,
                p.market_value, p.wage, p.contract_until, p.attributes_json,
                CASE WHEN {free_cond} THEN 1 ELSE 0 END
         FROM players p
         LEFT JOIN teams t ON t.id = p.team_id
         LEFT JOIN leagues l ON l.id = t.league_id
         WHERE p.ea_player_id IS NOT NULL AND p.ea_player_id > 0
           AND p.is_retired = 0 AND p.gender = ?1
           AND (?2 IS NULL OR t.ea_team_id IS NULL OR t.ea_team_id != ?2)"
    );
    let mut binds: Vec<rusqlite::types::Value> = vec![
        rusqlite::types::Value::Integer(gender),
        user_team_id.map(rusqlite::types::Value::Integer).unwrap_or(rusqlite::types::Value::Null),
    ];
    match focus_type.as_str() {
        "league" => {
            sql.push_str(" AND l.name = ?");
            binds.push(rusqlite::types::Value::Text(focus_value.clone()));
        }
        "position" => {
            sql.push_str(" AND (p.position = ? OR (',' || p.secondary_positions || ',') LIKE ?)");
            binds.push(rusqlite::types::Value::Text(focus_value.clone()));
            binds.push(rusqlite::types::Value::Text(format!("%,{},%", focus_value)));
        }
        "free_agents" => {
            sql.push_str(&format!(" AND {free_cond}"));
        }
        "prospects" => {
            sql.push_str(" AND p.birth_date != '' AND CAST(substr(p.birth_date, 1, 4) AS INTEGER) >= ? AND p.pot >= 76");
            binds.push(rusqlite::types::Value::Integer(reference_year - 21));
        }
        "expiring" => {
            sql.push_str(&format!(" AND NOT {free_cond} AND p.contract_until <= ?"));
            binds.push(rusqlite::types::Value::Integer(reference_year + 1));
        }
        _ => {
            sql.push_str(" AND p.ovr >= 70");
        }
    }
    sql.push_str(" ORDER BY p.pot DESC, p.ovr DESC LIMIT 160");

    struct Cand {
        ea_player_id: i64,
        name: String,
        team: String,
        league: String,
        position: String,
        birth_date: String,
        ovr: i64,
        pot: i64,
        market_value: i64,
        wage: i64,
        contract_until: i64,
        attributes_json: String,
        is_free: bool,
    }
    let mut candidates: Vec<Cand> = Vec::new();
    {
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(binds.iter()), |r| {
            Ok(Cand {
                ea_player_id: r.get(0)?,
                name: r.get(1)?,
                team: r.get(2)?,
                league: r.get(3)?,
                position: r.get(4)?,
                birth_date: r.get(5)?,
                ovr: r.get(6)?,
                pot: r.get(7)?,
                market_value: r.get(8)?,
                wage: r.get(9)?,
                contract_until: r.get(10)?,
                attributes_json: r.get(11)?,
                is_free: r.get::<_, i64>(12)? != 0,
            })
        })?;
        for row in rows.flatten() {
            candidates.push(row);
        }
    }
    if candidates.is_empty() {
        return Err(AppError::Message(
            "Sin candidatos para esa asignación: sincroniza la partida o cambia el foco del ojeador."
                .to_string(),
        ));
    }

    let profile = crate::engine::scouting::ScoutProfile {
        judging_ability: ja,
        judging_potential: jp,
    };
    let mut assessed: Vec<(i64, Cand, crate::engine::scouting::ScoutAssessment, Option<i64>, i64, i64)> =
        Vec::new();
    for cand in candidates {
        let age = cand
            .birth_date
            .get(0..4)
            .and_then(|y| y.parse::<i64>().ok())
            .map(|y| (reference_year - y).clamp(15, 55));
        let est_value = if cand.market_value > 0 {
            cand.market_value
        } else {
            crate::engine::valuation::estimate_market_value(cand.ovr, cand.pot, age, cand.is_free)
        };
        let est_wage = if cand.wage > 0 {
            cand.wage
        } else {
            crate::engine::valuation::estimate_weekly_wage(cand.ovr, false)
        };
        let attributes: Vec<(String, i64)> =
            serde_json::from_str::<serde_json::Value>(&cand.attributes_json)
                .ok()
                .and_then(|v| v.as_object().cloned())
                .map(|map| {
                    map.into_iter()
                        .filter_map(|(k, v)| v.as_i64().map(|n| (k, n)))
                        .collect()
                })
                .unwrap_or_default();
        let need = position_counts.get(&cand.position).copied().unwrap_or(0) < 2;
        let seed = crate::engine::rng::career_date_seed(
            &career_seed(conn).to_string(),
            &in_game_date,
            (scout_id as u64).wrapping_mul(1_000_003) ^ (cand.ea_player_id as u64),
        );
        let assessment = crate::engine::scouting::assess_candidate(
            &profile,
            &crate::engine::scouting::ScoutCandidate {
                ea_player_id: cand.ea_player_id,
                player_name: cand.name.clone(),
                team_name: cand.team.clone(),
                league_name: cand.league.clone(),
                position: cand.position.clone(),
                age,
                ovr: cand.ovr,
                pot: cand.pot,
                est_value,
                est_wage,
                contract_until: cand.contract_until,
                current_year: reference_year,
                attributes,
            },
            squad_avg_ovr,
            need,
            seed,
        );
        assessed.push((assessment.score, cand, assessment, age, est_value, est_wage));
    }
    assessed.sort_by(|a, b| b.0.cmp(&a.0));
    assessed.truncate(12);

    for (_, cand, a, age, est_value, est_wage) in &assessed {
        conn.execute(
            "INSERT INTO scout_reports (
                scout_id, ea_player_id, player_name, team_name, league_name, position,
                age, ovr, pot, observed_ovr, observed_pot, grade, score, recommendation,
                summary, strengths, concerns, est_value, est_wage, contract_until,
                in_game_date, season_label, status
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                       ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, 'new')
             ON CONFLICT(scout_id, ea_player_id, season_label) DO UPDATE SET
                player_name = excluded.player_name, team_name = excluded.team_name,
                league_name = excluded.league_name, position = excluded.position,
                age = excluded.age, ovr = excluded.ovr, pot = excluded.pot,
                observed_ovr = excluded.observed_ovr, observed_pot = excluded.observed_pot,
                grade = excluded.grade, score = excluded.score,
                recommendation = excluded.recommendation, summary = excluded.summary,
                strengths = excluded.strengths, concerns = excluded.concerns,
                est_value = excluded.est_value, est_wage = excluded.est_wage,
                contract_until = excluded.contract_until, in_game_date = excluded.in_game_date",
            rusqlite::params![
                scout_id,
                cand.ea_player_id,
                cand.name,
                cand.team,
                cand.league,
                cand.position,
                age,
                cand.ovr,
                cand.pot,
                a.observed_ovr,
                a.observed_pot,
                a.grade,
                a.score,
                a.recommendation,
                a.summary,
                a.strengths,
                a.concerns,
                est_value,
                est_wage,
                cand.contract_until,
                in_game_date,
                season_label,
            ],
        )?;
    }
    conn.execute(
        "UPDATE scouts SET last_report_date = ?1 WHERE id = ?2",
        rusqlite::params![in_game_date, scout_id],
    )?;
    list_scout_reports_inner(conn, None)
}

// --- Academia / canteranos ---

#[derive(Debug, Clone, Serialize)]
pub struct AcademyPlayerRow {
    pub id: i64,
    pub first_name: String,
    pub last_name: String,
    pub full_name: String,
    pub birth_date: String,
    pub age: i64,
    pub position: String,
    pub position_id: i64,
    pub nationality: String,
    pub height: i64,
    pub weight: i64,
    pub preferred_foot: i64,
    pub skill_moves: i64,
    pub weak_foot: i64,
    pub ovr: i64,
    pub pot: i64,
    pub attributes_json: String,
    pub trait_label: String,
    pub status: String,
    pub intake_season: String,
    pub joined_date: String,
    pub last_evaluated_date: String,
    pub ea_player_id: Option<i64>,
    pub promoted_date: String,
    pub coach_grade: String,
    pub coach_recommendation: String,
    pub progress_note: String,
    pub training_focus: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AcademyScoutMissionRow {
    pub id: i64,
    pub scout_label: String,
    pub country_name: String,
    pub position_focus: String,
    pub duration_months: i64,
    pub start_date: String,
    pub next_report_date: String,
    pub end_date: String,
    pub reports_done: i64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AcademyEventRow {
    pub id: i64,
    pub academy_player_id: i64,
    pub player_name: String,
    pub in_game_date: String,
    pub event_type: String,
    pub ovr_before: i64,
    pub ovr_after: i64,
    pub pot: i64,
    pub note: String,
}

fn academy_age(birth_date: &str, ref_date_es: &str) -> i64 {
    let birth_year = birth_date
        .get(0..4)
        .and_then(|y| y.parse::<i64>().ok())
        .unwrap_or(2008);
    let ref_year = ref_date_es
        .split('/')
        .nth(2)
        .and_then(|y| y.parse::<i64>().ok())
        .unwrap_or(birth_year + 16);
    (ref_year - birth_year).clamp(14, 30)
}

fn list_academy_inner(
    conn: &Connection,
    status: Option<&str>,
) -> Result<Vec<AcademyPlayerRow>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT id, first_name, last_name, full_name, birth_date, position, position_id,
                nationality, height, weight, preferred_foot, skill_moves, weak_foot,
                ovr, pot, attributes_json, trait_label, status, intake_season,
                joined_date, last_evaluated_date, ea_player_id, promoted_date,
                coach_grade, coach_recommendation, progress_note,
                COALESCE(training_focus, 'balanced')
         FROM academy_players
         WHERE (?1 IS NULL OR status = ?1)
         ORDER BY CASE status WHEN 'academy' THEN 0 WHEN 'scouted' THEN 1 WHEN 'promoted' THEN 2 ELSE 3 END,
                  pot DESC, ovr DESC",
    )?;
    let rows = stmt.query_map([status], |r| {
        let birth_date: String = r.get(4)?;
        let joined_date: String = r.get(19)?;
        let last_evaluated_date: String = r.get(20)?;
        let ref_date = if last_evaluated_date.is_empty() {
            joined_date.clone()
        } else {
            last_evaluated_date.clone()
        };
        Ok(AcademyPlayerRow {
            id: r.get(0)?,
            first_name: r.get(1)?,
            last_name: r.get(2)?,
            full_name: r.get(3)?,
            age: academy_age(&birth_date, &ref_date),
            birth_date,
            position: r.get(5)?,
            position_id: r.get(6)?,
            nationality: r.get(7)?,
            height: r.get(8)?,
            weight: r.get(9)?,
            preferred_foot: r.get(10)?,
            skill_moves: r.get(11)?,
            weak_foot: r.get(12)?,
            ovr: r.get(13)?,
            pot: r.get(14)?,
            attributes_json: r.get(15)?,
            trait_label: r.get(16)?,
            status: r.get(17)?,
            intake_season: r.get(18)?,
            joined_date,
            last_evaluated_date,
            ea_player_id: r.get(21)?,
            promoted_date: r.get(22)?,
            coach_grade: r.get(23)?,
            coach_recommendation: r.get(24)?,
            progress_note: r.get(25)?,
            training_focus: r.get(26)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}


#[tauri::command]
pub fn list_academy_players(
    state: State<'_, AppState>,
    status: Option<String>,
) -> Result<Vec<AcademyPlayerRow>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    list_academy_inner(conn, status.as_deref())
}

/// Nueva hornada de cantera de la temporada (una por temporada). Los
/// canteranos son ficticios de Touchline: EA no permite crear futbolistas
/// desde el bridge, así que viven en la BD propia hasta su promoción.
#[tauri::command]
pub fn generate_academy_intake(
    state: State<'_, AppState>,
    season_label: String,
    in_game_date: String,
) -> Result<Vec<AcademyPlayerRow>, AppError> {
    validate_season_label(&season_label)?;
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM academy_players WHERE intake_season = ?1",
        [&season_label],
        |r| r.get(0),
    )?;
    if exists > 0 {
        return Err(AppError::Message(format!(
            "Ya existe la hornada de cantera de {season_label}. La próxima llegará la temporada que viene."
        )));
    }
    let current_year = in_game_date
        .split('/')
        .nth(2)
        .and_then(|y| y.parse::<i64>().ok())
        .unwrap_or(2025);
    let seed = crate::engine::rng::career_date_seed(
        &career_seed(conn).to_string(),
        &format!("academy-intake:{season_label}"),
        0xACADE,
    );
    let count = 6 + (seed % 3) as i64;
    let youths = crate::engine::academy::generate_intake(seed, current_year, count);
    for youth in &youths {
        let (grade, recommendation) =
            crate::engine::academy::coach_assessment(youth.ovr, youth.pot, youth.age);
        let attributes_json = serde_json::Value::Object(
            youth
                .attributes
                .iter()
                .map(|(k, v)| (k.clone(), serde_json::Value::from(*v)))
                .collect(),
        )
        .to_string();
        conn.execute(
            "INSERT INTO academy_players (
                first_name, last_name, full_name, birth_date, position, position_id,
                nationality, height, weight, preferred_foot, skill_moves, weak_foot,
                ovr, pot, attributes_json, trait_label, status, intake_season,
                joined_date, last_evaluated_date, coach_grade, coach_recommendation,
                progress_note
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                       ?15, ?16, 'academy', ?17, ?18, ?18, ?19, ?20, ?21)",
            rusqlite::params![
                youth.first_name,
                youth.last_name,
                format!("{} {}", youth.first_name, youth.last_name).trim(),
                youth.birth_date,
                youth.position,
                youth.position_id,
                youth.nationality,
                youth.height,
                youth.weight,
                youth.preferred_foot,
                youth.skill_moves,
                youth.weak_foot,
                youth.ovr,
                youth.pot,
                attributes_json,
                youth.trait_label,
                season_label,
                in_game_date,
                grade,
                recommendation,
                format!("Llega a la academia: {}", youth.trait_label),
            ],
        )?;
        let id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO academy_events (academy_player_id, in_game_date, event_type, ovr_before, ovr_after, pot, note)
             VALUES (?1, ?2, 'intake', 0, ?3, ?4, ?5)",
            rusqlite::params![
                id,
                in_game_date,
                youth.ovr,
                youth.pot,
                format!("Hornada {season_label}: {}", youth.trait_label),
            ],
        )?;
    }
    insert_news_draft(
        conn,
        &crate::engine::news::NewsDraft {
            dedupe_key: format!("academy-intake:{season_label}"),
            season_label: season_label.clone(),
            in_game_date: in_game_date.clone(),
            date_int: crate::engine::news::date_int_from_es(&in_game_date),
            category: "club".to_string(),
            importance: 1,
            source_type: "academy".to_string(),
            source_id: None,
            headline: format!("Nueva hornada en la academia ({season_label})"),
            body: format!(
                "{} jóvenes se incorporan a la cantera. El cuerpo técnico seguirá su progresión en Touchline FC.",
                youths.len()
            ),
            payload_json: serde_json::json!({ "nav": "academy" }).to_string(),
            ea_player_id: None,
            ea_team_id: None,
        },
    );
    list_academy_inner(conn, None)
}

/// Evalúa la progresión de la cantera según los días in-game transcurridos
/// desde la última evaluación de cada jugador (mínimo 28 días).
#[tauri::command]
pub fn evaluate_academy_progress(
    state: State<'_, AppState>,
    in_game_date: String,
    season_label: String,
) -> Result<Vec<AcademyPlayerRow>, AppError> {
    validate_season_label(&season_label)?;
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let players = list_academy_inner(conn, Some("academy"))?;
    for p in &players {
        let from = if p.last_evaluated_date.is_empty() {
            p.joined_date.clone()
        } else {
            p.last_evaluated_date.clone()
        };
        let days = crate::engine::inbox::days_between_dd_mm_yyyy(&from, &in_game_date)
            .unwrap_or(0);
        if days < 28 {
            continue;
        }
        let seed = crate::engine::rng::career_date_seed(
            &career_seed(conn).to_string(),
            &in_game_date,
            (p.id as u64).wrapping_mul(0x9E37_79B9),
        );
        let age = academy_age(&p.birth_date, &in_game_date);
        let (mut new_ovr, mut note) =
            crate::engine::academy::progress_youth(p.ovr, p.pot, age, days, seed);
        if p.training_focus != "balanced" && new_ovr < p.pot {
            new_ovr = (new_ovr + 1).min(p.pot);
            note = format!("{note} · Plan {} (+1 OVR)", training_focus_label(&p.training_focus));
        }
        let (grade, recommendation) =
            crate::engine::academy::coach_assessment(new_ovr, p.pot, age);
        conn.execute(
            "UPDATE academy_players SET ovr = ?1, last_evaluated_date = ?2,
                    coach_grade = ?3, coach_recommendation = ?4, progress_note = ?5
             WHERE id = ?6 AND status = 'academy'",
            rusqlite::params![new_ovr, in_game_date, grade, recommendation, note, p.id],
        )?;
        conn.execute(
            "INSERT INTO academy_events (academy_player_id, in_game_date, event_type, ovr_before, ovr_after, pot, note)
             VALUES (?1, ?2, 'progress', ?3, ?4, ?5, ?6)",
            rusqlite::params![p.id, in_game_date, p.ovr, new_ovr, p.pot, note],
        )?;
    }
    list_academy_inner(conn, None)
}

#[tauri::command]
pub fn release_academy_player(
    state: State<'_, AppState>,
    academy_player_id: i64,
    in_game_date: String,
) -> Result<Vec<AcademyPlayerRow>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let changed = conn.execute(
        "UPDATE academy_players SET status = 'released' WHERE id = ?1 AND status = 'academy'",
        [academy_player_id],
    )?;
    if changed == 0 {
        return Err(AppError::Message(
            "Canterano no encontrado o ya no está en la academia".to_string(),
        ));
    }
    let (ovr, pot): (i64, i64) = conn
        .query_row(
            "SELECT ovr, pot FROM academy_players WHERE id = ?1",
            [academy_player_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((0, 0));
    conn.execute(
        "INSERT INTO academy_events (academy_player_id, in_game_date, event_type, ovr_before, ovr_after, pot, note)
         VALUES (?1, ?2, 'release', ?3, ?3, ?4, 'Sale de la academia')",
        rusqlite::params![academy_player_id, in_game_date, ovr, pot],
    )?;
    list_academy_inner(conn, None)
}

/// Registra la promoción tras reutilizar un jugador existente del juego vía
/// bridge (transfer_player + edit_player desde la UI). No crea ningún
/// futbolista en EA: enlaza el ea_player_id reutilizado con el canterano.
#[tauri::command]
pub fn mark_academy_promoted(
    state: State<'_, AppState>,
    academy_player_id: i64,
    ea_player_id: i64,
    in_game_date: String,
) -> Result<Vec<AcademyPlayerRow>, AppError> {
    if ea_player_id <= 0 {
        return Err(AppError::Message("Jugador del juego no válido".to_string()));
    }
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let already: i64 = conn.query_row(
        "SELECT COUNT(*) FROM academy_players WHERE ea_player_id = ?1 AND id != ?2",
        rusqlite::params![ea_player_id, academy_player_id],
        |r| r.get(0),
    )?;
    if already > 0 {
        return Err(AppError::Message(
            "Ese jugador del juego ya está enlazado a otro canterano".to_string(),
        ));
    }
    let (full_name, ovr, pot): (String, i64, i64) = conn
        .query_row(
            "SELECT full_name, ovr, pot FROM academy_players WHERE id = ?1 AND status = 'academy'",
            [academy_player_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|_| {
            AppError::Message("Canterano no encontrado o ya no está en la academia".to_string())
        })?;
    conn.execute(
        "UPDATE academy_players SET status = 'promoted', ea_player_id = ?1, promoted_date = ?2,
                progress_note = 'Promocionado al primer equipo'
         WHERE id = ?3",
        rusqlite::params![ea_player_id, in_game_date, academy_player_id],
    )?;
    conn.execute(
        "INSERT INTO academy_events (academy_player_id, in_game_date, event_type, ovr_before, ovr_after, pot, note)
         VALUES (?1, ?2, 'promotion', ?3, ?3, ?4, 'Sube al primer equipo (jugador del juego reutilizado vía bridge)')",
        rusqlite::params![academy_player_id, in_game_date, ovr, pot],
    )?;
    let season_label = season_label_from_date_str(&in_game_date);
    insert_news_draft(
        conn,
        &crate::engine::news::NewsDraft {
            dedupe_key: format!("academy-promotion:{academy_player_id}"),
            season_label,
            in_game_date: in_game_date.clone(),
            date_int: crate::engine::news::date_int_from_es(&in_game_date),
            category: "club".to_string(),
            importance: 2,
            source_type: "academy".to_string(),
            source_id: Some(academy_player_id),
            headline: format!("{full_name} sube al primer equipo desde la cantera"),
            body: format!(
                "El canterano {full_name} (OVR {ovr}, potencial {pot}) promociona al primer equipo."
            ),
            payload_json: serde_json::json!({ "nav": "academy", "ea_player_id": ea_player_id })
                .to_string(),
            ea_player_id: Some(ea_player_id),
            ea_team_id: None,
        },
    );
    conn.execute(
        "INSERT INTO inbox_messages (
            in_game_date, category, sender_name, sender_team_id,
            ea_player_id, player_name, subject, body, payload_json, status, requires_action
         ) VALUES (?1, 'academy', 'Academia', NULL, ?2, ?3, ?4, ?5, '{}', 'unread', 0)",
        rusqlite::params![
            in_game_date,
            ea_player_id,
            full_name,
            format!("{full_name} promociona al primer equipo"),
            "Sincroniza en EA FC 25 para verlo en tu plantilla con su nombre y atributos de canterano.",
        ],
    )?;
    list_academy_inner(conn, None)
}

#[tauri::command]
pub fn list_academy_events(
    state: State<'_, AppState>,
    academy_player_id: Option<i64>,
) -> Result<Vec<AcademyEventRow>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let mut stmt = conn.prepare(
        "SELECT e.id, e.academy_player_id, COALESCE(a.full_name, ''), e.in_game_date,
                e.event_type, e.ovr_before, e.ovr_after, e.pot, e.note
         FROM academy_events e
         LEFT JOIN academy_players a ON a.id = e.academy_player_id
         WHERE (?1 IS NULL OR e.academy_player_id = ?1)
         ORDER BY e.id DESC LIMIT 80",
    )?;
    let rows = stmt.query_map([academy_player_id], |r| {
        Ok(AcademyEventRow {
            id: r.get(0)?,
            academy_player_id: r.get(1)?,
            player_name: r.get(2)?,
            in_game_date: r.get(3)?,
            event_type: r.get(4)?,
            ovr_before: r.get(5)?,
            ovr_after: r.get(6)?,
            pot: r.get(7)?,
            note: r.get(8)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

fn training_focus_label(focus: &str) -> &'static str {
    match focus {
        "attack" => "Ataque / Definición",
        "playmaking" => "Creación / Pase",
        "physical" => "Físico / Ritmo",
        "defense" => "Defensa / Táctica",
        "goalkeeper" => "Portería",
        _ => "Equilibrado",
    }
}

fn list_academy_missions_inner(conn: &Connection) -> Result<Vec<AcademyScoutMissionRow>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT id, scout_label, country_name, position_focus, duration_months,
                start_date, next_report_date, end_date, reports_done, status
         FROM academy_scout_missions
         ORDER BY CASE status WHEN 'active' THEN 0 ELSE 1 END, id DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(AcademyScoutMissionRow {
            id: r.get(0)?,
            scout_label: r.get(1)?,
            country_name: r.get(2)?,
            position_focus: r.get(3)?,
            duration_months: r.get(4)?,
            start_date: r.get(5)?,
            next_report_date: r.get(6)?,
            end_date: r.get(7)?,
            reports_done: r.get(8)?,
            status: r.get(9)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

fn position_matches_focus(pos: &str, focus: &str) -> bool {
    match focus {
        "Portero" => pos == "POR",
        "Defensa" => matches!(pos, "LD" | "DFC" | "LI" | "CAD" | "CAI"),
        "Centrocampista" => matches!(pos, "MCD" | "MC" | "MCO"),
        "Extremo" => matches!(pos, "MD" | "MI" | "ED" | "EI"),
        "Delantero" => matches!(pos, "SD" | "DC"),
        _ => true,
    }
}

fn spawn_mission_prospects(
    conn: &Connection,
    mission_id: i64,
    scout_label: &str,
    country_name: &str,
    position_focus: &str,
    season_label: &str,
    in_game_date: &str,
    report_seq: i64,
) -> Result<Vec<String>, AppError> {
    let current_year = in_game_date
        .split('/')
        .nth(2)
        .and_then(|y| y.parse::<i64>().ok())
        .unwrap_or(2025);
    let seed = crate::engine::rng::career_date_seed(
        &career_seed(conn).to_string(),
        in_game_date,
        (mission_id as u64)
            .wrapping_mul(0x9E37_79B9)
            .wrapping_add(report_seq as u64 * 7919),
    );
    // Generar una hornada candidata y seleccionar 2-3 prospectos coherentes con el filtro
    let pool = crate::engine::academy::generate_intake(seed, current_year, 8);
    let mut picked: Vec<_> = pool
        .iter()
        .filter(|y| position_matches_focus(&y.position, position_focus))
        .take(3)
        .cloned()
        .collect();
    if picked.is_empty() {
        picked = pool.into_iter().take(2).collect();
    }
    let mut names = Vec::new();
    for mut y in picked {
        if country_name != "Cualquiera" && !country_name.trim().is_empty() {
            y.nationality = country_name.to_string();
        }
        let full_name = format!("{} {}", y.first_name, y.last_name);
        let attrs_map: serde_json::Map<String, serde_json::Value> = y
            .attributes
            .iter()
            .map(|(k, v)| (k.clone(), serde_json::json!(v)))
            .collect();
        let attrs_json = serde_json::Value::Object(attrs_map).to_string();
        let (grade, recommendation) =
            crate::engine::academy::coach_assessment(y.ovr, y.pot, y.age);
        conn.execute(
            "INSERT INTO academy_players (
                first_name, last_name, full_name, birth_date, position, position_id,
                nationality, height, weight, preferred_foot, skill_moves, weak_foot,
                ovr, pot, attributes_json, trait_label, status, intake_season,
                joined_date, last_evaluated_date, coach_grade, coach_recommendation, progress_note, training_focus
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, 'scouted', ?17, ?18, ?18, ?19, ?20, ?21, 'balanced')",
            rusqlite::params![
                y.first_name,
                y.last_name,
                full_name,
                y.birth_date,
                y.position,
                y.position_id,
                y.nationality,
                y.height,
                y.weight,
                y.preferred_foot,
                y.skill_moves,
                y.weak_foot,
                y.ovr,
                y.pot,
                attrs_json,
                y.trait_label,
                season_label,
                in_game_date,
                grade,
                recommendation,
                format!("Ojeado por {scout_label} ({country_name})"),
            ],
        )?;
        let inserted_id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO academy_events (academy_player_id, in_game_date, event_type, ovr_before, ovr_after, pot, note)
             VALUES (?1, ?2, 'scouted', ?3, ?3, ?4, ?5)",
            rusqlite::params![
                inserted_id,
                in_game_date,
                y.ovr,
                y.pot,
                format!("Informe de {scout_label} en {country_name}"),
            ],
        )?;
        names.push(format!("{full_name} ({}, {}/{})", y.position, y.ovr, y.pot));
    }
    if !names.is_empty() {
        let _ = conn.execute(
            "INSERT INTO inbox_messages (
                in_game_date, category, sender_name, sender_team_id,
                ea_player_id, player_name, subject, body, payload_json, status, requires_action
             ) VALUES (?1, 'board_report', ?2, NULL, NULL, '', ?3, ?4, '{}', 'unread', 0)",
            rusqlite::params![
                in_game_date,
                scout_label,
                format!("Informe de cantera ({country_name}): {} prospectos", names.len()),
                format!(
                    "{scout_label} ha enviado un informe de juveniles en {country_name} ({position_focus}): {}. Revísalos en la pestaña Academia para incorporarlos con clic derecho.",
                    names.join(" · ")
                ),
            ],
        );
    }
    Ok(names)
}

#[tauri::command]
pub fn list_academy_missions(state: State<'_, AppState>) -> Result<Vec<AcademyScoutMissionRow>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    list_academy_missions_inner(conn)
}

#[tauri::command]
pub fn start_academy_mission(
    state: State<'_, AppState>,
    scout_label: String,
    country_name: String,
    position_focus: String,
    duration_months: i64,
    in_game_date: String,
    season_label: String,
) -> Result<(Vec<AcademyScoutMissionRow>, Vec<AcademyPlayerRow>), AppError> {
    validate_season_label(&season_label)?;
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let months = duration_months.clamp(1, 12);
    let next_report = crate::engine::inbox::add_days_dd_mm_yyyy(&in_game_date, 30);
    let end_date = crate::engine::inbox::add_days_dd_mm_yyyy(&in_game_date, months * 30);
    conn.execute(
        "INSERT INTO academy_scout_missions (
            scout_label, country_name, position_focus, duration_months,
            start_date, next_report_date, end_date, reports_done, status
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, 'active')",
        rusqlite::params![
            scout_label,
            country_name,
            position_focus,
            months,
            in_game_date,
            next_report,
            end_date,
        ],
    )?;
    let mid = conn.last_insert_rowid();
    spawn_mission_prospects(
        conn,
        mid,
        &scout_label,
        &country_name,
        &position_focus,
        &season_label,
        &in_game_date,
        1,
    )?;
    Ok((list_academy_missions_inner(conn)?, list_academy_inner(conn, None)?))
}

#[tauri::command]
pub fn tick_academy_missions(
    state: State<'_, AppState>,
    in_game_date: String,
    season_label: String,
    force_report: Option<bool>,
) -> Result<(Vec<AcademyScoutMissionRow>, Vec<AcademyPlayerRow>), AppError> {
    validate_season_label(&season_label)?;
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let missions = list_academy_missions_inner(conn)?;
    let today_int = crate::engine::news::date_int_from_es(&in_game_date);
    let force = force_report.unwrap_or(false);
    for m in missions.into_iter().filter(|m| m.status == "active") {
        let next_int = crate::engine::news::date_int_from_es(&m.next_report_date);
        let end_int = crate::engine::news::date_int_from_es(&m.end_date);
        if force || (today_int > 0 && next_int > 0 && today_int >= next_int) {
            let seq = m.reports_done + 1;
            spawn_mission_prospects(
                conn,
                m.id,
                &m.scout_label,
                &m.country_name,
                &m.position_focus,
                &season_label,
                &in_game_date,
                seq,
            )?;
            let next_rep = crate::engine::inbox::add_days_dd_mm_yyyy(&in_game_date, 30);
            let done = end_int > 0 && today_int >= end_int || seq >= m.duration_months;
            conn.execute(
                "UPDATE academy_scout_missions
                 SET reports_done = ?1, next_report_date = ?2, status = ?3
                 WHERE id = ?4",
                rusqlite::params![
                    seq,
                    next_rep,
                    if done { "completed" } else { "active" },
                    m.id,
                ],
            )?;
        }
    }
    Ok((list_academy_missions_inner(conn)?, list_academy_inner(conn, None)?))
}

#[tauri::command]
pub fn recruit_academy_prospect(
    state: State<'_, AppState>,
    academy_player_id: i64,
    in_game_date: String,
) -> Result<Vec<AcademyPlayerRow>, AppError> {
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let changed = conn.execute(
        "UPDATE academy_players
         SET status = 'academy', joined_date = ?1, last_evaluated_date = ?1,
             progress_note = 'Incorporado a la Academia desde informe de ojeo'
         WHERE id = ?2 AND status = 'scouted'",
        rusqlite::params![in_game_date, academy_player_id],
    )?;
    if changed == 0 {
        return Err(AppError::Message(
            "El prospecto no está pendiente de incorporación".to_string(),
        ));
    }
    let (ovr, pot): (i64, i64) = conn
        .query_row(
            "SELECT ovr, pot FROM academy_players WHERE id = ?1",
            [academy_player_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((0, 0));
    conn.execute(
        "INSERT INTO academy_events (academy_player_id, in_game_date, event_type, ovr_before, ovr_after, pot, note)
         VALUES (?1, ?2, 'joined', ?3, ?3, ?4, 'Subido a la Academia desde informe')",
        rusqlite::params![academy_player_id, in_game_date, ovr, pot],
    )?;
    list_academy_inner(conn, None)
}

#[tauri::command]
pub fn set_academy_training_focus(
    state: State<'_, AppState>,
    academy_player_id: i64,
    training_focus: String,
    in_game_date: String,
) -> Result<Vec<AcademyPlayerRow>, AppError> {
    let valid = matches!(
        training_focus.as_str(),
        "balanced" | "attack" | "playmaking" | "physical" | "defense" | "goalkeeper"
    );
    if !valid {
        return Err(AppError::Message("Plan de entrenamiento no válido".to_string()));
    }
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let label = training_focus_label(&training_focus);
    let note = format!("Plan personalizado activo: {label}");
    conn.execute(
        "UPDATE academy_players SET training_focus = ?1, progress_note = ?2 WHERE id = ?3",
        rusqlite::params![training_focus, note, academy_player_id],
    )?;
    let (ovr, pot): (i64, i64) = conn
        .query_row(
            "SELECT ovr, pot FROM academy_players WHERE id = ?1",
            [academy_player_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((0, 0));
    conn.execute(
        "INSERT INTO academy_events (academy_player_id, in_game_date, event_type, ovr_before, ovr_after, pot, note)
         VALUES (?1, ?2, 'evaluation', ?3, ?3, ?4, ?5)",
        rusqlite::params![academy_player_id, in_game_date, ovr, pot, note],
    )?;
    list_academy_inner(conn, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_club_scoped_season_stats_splits_pre_transfer_and_debut() {
        let dir = std::env::temp_dir().join("touchline_stats_split_test.db");
        let _ = std::fs::remove_file(&dir);
        let mut conn = db::open_connection(&dir).expect("open temp db");
        db::run_migrations(&conn).expect("run migrations");

        record_player_movement_inner(
            &conn,
            "2041/42",
            "31/8/2041",
            482380,
            "José Luis López",
            Some(244),
            "Real Zaragoza",
            Some(240),
            "Atlético de Madrid",
            15_000_000,
            "signing",
            MovementDetails::default(),
        );

        let raw_on_transfer_day = RawSeasonStatInput {
            ea_player_id: 482380,
            player_name: "José Luis López".to_string(),
            ea_team_id: 240,
            team_name: "Atlético de Madrid".to_string(),
            ovr: Some(72),
            apps: 3,
            minutes_played: 228,
            goals: 1,
            assists: 0,
            xg: 1.15,
            avg_rating: 55.0,
            yellow_cards: 1,
            red_cards: 0,
            clean_sheets: 0,
            xg_estimated: false,
            minutes_estimated: false,
        };

        {
            let tx = conn.transaction().unwrap();
            let saved_new =
                upsert_club_scoped_season_stat(&tx, "2041/42", Some("31/8/2041"), &raw_on_transfer_day)
                    .unwrap();
            tx.commit().unwrap();
            assert!(!saved_new);
        }

        let zar_apps: i64 = conn
            .query_row(
                "SELECT apps FROM player_season_history WHERE ea_player_id = 482380 AND ea_team_id = 244",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(zar_apps, 3);

        let after_debut = RawSeasonStatInput {
            apps: 4,
            minutes_played: 304,
            goals: 2,
            xg: 2.10,
            avg_rating: 61.25,
            ..raw_on_transfer_day
        };
        {
            let tx = conn.transaction().unwrap();
            let saved_new =
                upsert_club_scoped_season_stat(&tx, "2041/42", Some("2/9/2041"), &after_debut)
                    .unwrap();
            tx.commit().unwrap();
            assert!(saved_new);
        }

        let (atleti_apps, atleti_goals, atleti_rating): (i64, i64, f64) = conn
            .query_row(
                "SELECT apps, goals, avg_rating FROM player_season_history WHERE ea_player_id = 482380 AND ea_team_id = 240",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(atleti_apps, 1);
        assert_eq!(atleti_goals, 1);
        assert!((atleti_rating - 80.0).abs() < 0.01);

        drop(conn);
        let _ = std::fs::remove_file(&dir);
    }

    #[test]
    fn test_pending_transfer_schedules_and_executes_on_window_open() {
        let dir = std::env::temp_dir().join("touchline_pending_transfer_test.db");
        let _ = std::fs::remove_file(&dir);
        let mut conn = db::open_connection(&dir).expect("open temp db");
        db::run_migrations(&conn).expect("run migrations");

        let pending = schedule_pending_transfer_inner(
            &conn,
            &SchedulePendingTransferInput {
                season_label: "2041/42".to_string(),
                agreed_date: "15/10/2041".to_string(),
                effective_date: "1/1/2042".to_string(),
                effective_date_int: 20420101,
                action: "transfer_player".to_string(),
                transfer_type: "signing".to_string(),
                ea_player_id: 482380,
                db_player_id: None,
                player_name: "José Luis López".to_string(),
                from_team_id: Some(244),
                from_team_name: "Real Zaragoza".to_string(),
                to_team_id: Some(240),
                to_team_name: "Atlético de Madrid".to_string(),
                fee: 15_000_000,
                signing_bonus: 500_000,
                wage: 35_000,
                contract_years: 4,
                release_clause: -1,
                loan_months: 0,
                buy_option_type: "none".to_string(),
                buy_option_fee: 0,
                sell_on_pct: 10,
                notes: "4 años · 10% futura venta".to_string(),
            },
        )
        .unwrap();
        assert_eq!(pending.len(), 1);

        // En noviembre todavía no vence el acuerdo
        let early = process_due_pending_transfers_inner(
            &mut conn,
            "15/11/2041",
            20411115,
            "2041/42",
            2041,
        )
        .unwrap();
        assert!(early.is_empty());

        // Al abrir el mercado de enero (1/1/2042), se ejecuta automáticamente y se registra
        let executed = process_due_pending_transfers_inner(
            &mut conn,
            "1/1/2042",
            20420101,
            "2041/42",
            2042,
        )
        .unwrap();
        assert_eq!(executed.len(), 1);
        assert!(query_pending_transfers_inner(&conn).unwrap().is_empty());
        let pm_fee: i64 = conn
            .query_row(
                "SELECT fee FROM player_movements WHERE ea_player_id = 482380",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pm_fee, 15_000_000);

        // Rechazar cualquier operación con selección nacional (ej. México = 1386 o 113010)
        let nat_err = schedule_pending_transfer_inner(
            &conn,
            &SchedulePendingTransferInput {
                season_label: "2041/42".to_string(),
                agreed_date: "15/10/2041".to_string(),
                effective_date: "1/1/2042".to_string(),
                effective_date_int: 20420101,
                action: "loan_player".to_string(),
                transfer_type: "loan_out".to_string(),
                ea_player_id: 999999,
                db_player_id: None,
                player_name: "Eduardo Ramírez".to_string(),
                from_team_id: Some(240),
                from_team_name: "Atlético de Madrid".to_string(),
                to_team_id: Some(113010),
                to_team_name: "México".to_string(),
                fee: 0,
                signing_bonus: 0,
                wage: 25_000,
                contract_years: 1,
                release_clause: -1,
                loan_months: 12,
                buy_option_type: "none".to_string(),
                buy_option_fee: 0,
                sell_on_pct: 0,
                notes: "".to_string(),
            },
        );
        assert!(nat_err.is_err());

        drop(conn);
        let _ = std::fs::remove_file(&dir);
    }

    #[test]
    fn test_match_recording_snapshot_diff_and_player_minutes_history() {
        let dir = std::env::temp_dir().join("touchline_played_matches_test.db");
        let _ = std::fs::remove_file(&dir);
        let mut conn = db::open_connection(&dir).expect("open temp db");
        db::run_migrations(&conn).expect("run migrations");

        // 1) Primera conexión: semilla snapshot con 2 partidos previos + backfill de minutos de 14/8
        let initial_squad = vec![bridge::LiveSquadPlayer {
            playerid: 1001,
            name: Some("Sigurd Bjarnason".to_string()),
            ovr: Some(83),
            pot: Some(92),
            position_id: Some(0),
            jersey: Some(1),
            contract_until: Some(2046),
            wage: Some(80_000),
            release_clause: None,
            nationality_id: None,
            transfer_listed: false,
            loan_listed: false,
            apps: Some(1),
            minutes_played: Some(120),
            recent_minutes_14d: Some(120),
            match_minutes: vec![bridge::LiveMatchMinuteEntry {
                date_int: 20410814,
                mins: 120,
                rating: Some(7.8),
                position: Some(0),
            }],
            goals: Some(0),
            assists: Some(0),
            xg: None,
            avg_rating: Some(7.8),
            yellow_cards: Some(0),
            red_cards: Some(0),
            clean_sheets: Some(0),
            morale: None,
            squad_role: Some(1),
            comp_stats: vec![bridge::LiveCompStat {
                comp_id: Some(88),
                comp_name: "UEFA Super Cup".to_string(),
                apps: 1,
                minutes_played: None,
                goals: 0,
                assists: 0,
                avg_rating: Some(7.8),
                avg_raw: Some(7.8),
                yellow_cards: 0,
                red_cards: 0,
                clean_sheets: 0,
                saves: Some(4),
                motm: Some(0),
                goals_conceded: Some(1),
                xg: None,
            }],
            game_injured: false,
            game_injury_type: None,
            game_recovery_days: None,
            game_suspended: false,
            game_suspension_games: None,
            game_suspension_comp: None,
            age: None,
        }];
        let seeded = sync_played_matches_from_state_inner(
            &mut conn,
            "2041/42",
            "Atlético de Madrid",
            Some(&bridge::CareerDate {
                day: 31,
                month: 8,
                year: 2041,
                hour: None,
                minute: None,
            }),
            &initial_squad,
            &[],
        )
        .unwrap();
        assert_eq!(seeded.len(), 1);
        assert_eq!(seeded[0].source, "pmrh_backfill");
        assert_eq!(seeded[0].players[0].minutes_played, 120);

        // 2) Se juega un nuevo partido (2/9/2041) en LALIGA (comp 1333): match_result captura el delta exacto
        let mut comp_names = std::collections::HashMap::new();
        comp_names.insert("1333".to_string(), "LALIGA EA SPORTS".to_string());
        let mut player_names = std::collections::HashMap::new();
        player_names.insert("1001".to_string(), "Sigurd Bjarnason".to_string());
        player_names.insert("1002".to_string(), "Valentino Fuchs".to_string());

        let after_match = record_match_result_payload_inner(
            &mut conn,
            "2041/42",
            &MatchResultPayload {
                trigger_event: None,
                user_team_id: Some(240),
                user_team_name: Some("Atlético de Madrid".to_string()),
                opp_team_id: None,
                career_date: Some(bridge::CareerDate {
                    day: 2,
                    month: 9,
                    year: 2041,
                    hour: None,
                    minute: None,
                }),
                comp_names,
                player_names,
                opp_player_stats: vec![],
                match_minutes: vec![
                    MatchResultMinEntry {
                        playerid: 1001,
                        date_int: Some(20410902),
                        minsplayed: 90,
                        rating: Some(8.4),
                        position: Some(0),
                    },
                    MatchResultMinEntry {
                        playerid: 1002,
                        date_int: Some(20410902),
                        minsplayed: 82,
                        rating: Some(9.2),
                        position: Some(23),
                    },
                ],
                player_stats: vec![
                    MatchResultStatPayload {
                        playerid: 1001,
                        teamid: Some(240),
                        compobjid: Some(1333),
                        tournamentid: None,
                        competitionid: None,
                        compid: None,
                        leagueid: None,
                        app: Some(1),
                        goals: Some(0),
                        assists: Some(0),
                        yellow: Some(0),
                        red: Some(0),
                        clean_sheets: Some(1),
                        cleansheets: None,
                        saves: Some(5),
                        motm: Some(0),
                        avg: Some(8.4),
                        goals_conceded: Some(0),
                    },
                    MatchResultStatPayload {
                        playerid: 1002,
                        teamid: Some(240),
                        compobjid: Some(1333),
                        tournamentid: None,
                        competitionid: None,
                        compid: None,
                        leagueid: None,
                        app: Some(1),
                        goals: Some(2),
                        assists: Some(1),
                        yellow: Some(1),
                        red: Some(0),
                        clean_sheets: Some(0),
                        cleansheets: None,
                        saves: Some(0),
                        motm: Some(1),
                        avg: Some(9.2),
                        goals_conceded: Some(0),
                    },
                ],
                match_detail: None,
                events: Vec::new(),
            },
        )
        .unwrap();

        assert_eq!(after_match.len(), 2);
        let latest = &after_match[0];
        assert_eq!(latest.match_date, "2/9/2041");
        assert_eq!(latest.comp_name, "LALIGA EA SPORTS");
        assert_eq!(latest.user_goals, Some(2));
        assert_eq!(latest.opp_goals, Some(0));
        assert_eq!(latest.players.len(), 2);

        // Verificar que la ficha del jugador muestra ambos partidos reales con sus minutos y competición
        let mut stmt = conn
            .prepare(
                "SELECT pmm.match_date_int, pmm.minsplayed, pm.comp_name
                 FROM player_match_minutes pmm
                 LEFT JOIN played_matches pm
                   ON pm.season_label = pmm.season_label
                  AND pm.match_date_int = pmm.match_date_int
                 WHERE pmm.ea_player_id = 1001
                 ORDER BY pmm.match_date_int DESC",
            )
            .unwrap();
        let rows: Vec<(i64, i64, Option<String>)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], (20410902, 90, Some("LALIGA EA SPORTS".to_string())));
        assert_eq!(rows[1], (20410814, 120, Some("Partido disputado".to_string())));

        drop(stmt);
        drop(conn);
        let _ = std::fs::remove_file(&dir);
    }
    #[test]
    fn test_transfer_history_dedupe_and_news_backfill_idempotent() {
        let dir = std::env::temp_dir().join("touchline_dedupe_news_test.db");
        let _ = std::fs::remove_file(&dir);
        let conn = db::open_connection(&dir).expect("open temp db");
        db::run_migrations(&conn).expect("run migrations");

        let add = |date: &str| {
            add_transfer_history_entry_inner(
                &conn,
                "2041/42",
                date,
                777,
                "Jugador Siete",
                Some(10),
                "Club Origen",
                Some(20),
                "Mi Club",
                12_000_000,
                40_000,
                "signing",
                "",
                MovementDetails::default(),
            )
            .unwrap()
        };
        assert!(add("15/8/2041"), "primer registro crea");
        assert!(!add("16/8/2041"), "reintento en ventana corta no duplica");
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM club_transfer_history", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1);

        // Backfill de noticias idempotente: dos pasadas, mismo total.
        generate_news_backfill_inner(&conn, "2041/42", "20/8/2041", "Mi Club", 0);
        let first = list_news_inner(&conn, Some("2041/42"), 120, 0).unwrap();
        generate_news_backfill_inner(&conn, "2041/42", "20/8/2041", "Mi Club", 0);
        let second = list_news_inner(&conn, Some("2041/42"), 120, 0).unwrap();
        assert!(!first.is_empty(), "debe nacer al menos la noticia del fichaje");
        assert_eq!(first.len(), second.len());
        assert!(first.iter().any(|n| n.category == "fichaje"));

        // Índice único parcial: un solo pending por jugador.
        conn.execute(
            "INSERT INTO pending_transfers (
                season_label, agreed_date, effective_date, effective_date_int, action,
                transfer_type, ea_player_id, player_name, from_team_name, to_team_name,
                fee, status
             ) VALUES ('2041/42', '15/10/2041', '1/1/2042', 20420101, 'transfer_player',
                       'signing', 777, 'Jugador Siete', 'Club Origen', 'Mi Club', 100, 'pending')",
            [],
        )
        .unwrap();
        let dup = conn.execute(
            "INSERT INTO pending_transfers (
                season_label, agreed_date, effective_date, effective_date_int, action,
                transfer_type, ea_player_id, player_name, from_team_name, to_team_name,
                fee, status
             ) VALUES ('2041/42', '16/10/2041', '1/1/2042', 20420101, 'transfer_player',
                       'signing', 777, 'Jugador Siete', 'Club Origen', 'Mi Club', 100, 'pending')",
            [],
        );
        assert!(dup.is_err(), "segundo pending del mismo jugador debe fallar");

        // season_label estricto
        assert!(validate_season_label("2041/42").is_ok());
        assert!(validate_season_label("2041/43").is_err());
        assert!(validate_season_label("temporada").is_err());

        drop(conn);
        let _ = std::fs::remove_file(&dir);
    }

    #[test]
    fn test_career_prefs_roundtrip_and_validation() {
        let dir = std::env::temp_dir().join("touchline_career_prefs_test.db");
        let _ = std::fs::remove_file(&dir);
        let conn = db::open_connection(&dir).expect("open temp db");
        db::run_migrations(&conn).expect("run migrations");

        assert_eq!(
            get_career_pref_inner(&conn, "touchline_team_240_formation").unwrap(),
            None
        );
        set_career_pref_inner(&conn, "touchline_team_240_formation", "4-2-3-1").unwrap();
        set_career_pref_inner(&conn, "touchline_team_240_formation", "3-5-2").unwrap();
        assert_eq!(
            get_career_pref_inner(&conn, "touchline_team_240_formation")
                .unwrap()
                .as_deref(),
            Some("3-5-2"),
            "upsert: una sola fila, último valor"
        );
        // Lista blanca: ni claves internas de meta ni inyección de prefijo.
        assert!(set_career_pref_inner(&conn, "career_seed", "1").is_err());
        assert!(set_career_pref_inner(&conn, "ui_pref:career_seed", "1").is_err());
        assert!(get_career_pref_inner(&conn, "active_gender").is_err());
        assert!(
            set_career_pref_inner(&conn, "club_tactics_240", &"x".repeat(20_001)).is_err(),
            "valor acotado"
        );

        drop(conn);
        let _ = std::fs::remove_file(&dir);
    }

    #[test]
    fn test_db_reconcile_unifies_ucl_fixtures_and_played_matches() {
        let dir = std::env::temp_dir().join("touchline_reconcile_ucl_test.db");
        let _ = std::fs::remove_file(&dir);
        let mut conn = db::open_connection(&dir).expect("open temp db");
        db::run_migrations(&conn).expect("run migrations");

        // 1) Calendario inicial solo con un partido de Liga (team 240 = local)
        conn.execute(
            "INSERT INTO career_fixtures_cache (
                season_label, date_int, home_team_id, away_team_id,
                day, month, year, match_time, home_name, away_name,
                comp_name, is_home, home_goals, away_goals, played
             ) VALUES ('2041/42', 20411123, 450, 240, 23, 11, 2041, '17:00', 'Celta', 'Atlético de Madrid', 'LALIGA EA SPORTS', 0, NULL, NULL, 0)",
            [],
        )
        .unwrap();

        // 2) Champions League en live_standings_cache con 3 PJ en teams, MD4 sin marcar jugado y MD5 futuro
        let ucl_json = serde_json::json!({
            "league_id": 223,
            "league_name": "UEFA Champions League",
            "is_women": false,
            "is_simulated": false,
            "teams": [
                { "team_id": 240, "name": "Atlético de Madrid", "pos": 1, "played": 3, "won": 3, "drawn": 0, "lost": 0, "gf": 9, "ga": 5, "gd": 4, "pts": 9 },
                { "team_id": 247, "name": "PSV", "pos": 2, "played": 3, "won": 0, "drawn": 1, "lost": 2, "gf": 1, "ga": 2, "gd": -1, "pts": 1 }
            ],
            "leaders": {},
            "fixtures": [
                { "matchday": 1, "day": 18, "month": 9, "year": 2041, "date_int": 20410918, "match_time": "20:00", "home_team_id": 240, "away_team_id": 10, "home_name": "Atlético de Madrid", "away_name": "Man City", "home_goals": 1, "away_goals": 0, "played": true },
                { "matchday": 2, "day": 2, "month": 10, "year": 2041, "date_int": 20411002, "match_time": "20:00", "home_team_id": 240, "away_team_id": 52, "home_name": "Atlético de Madrid", "away_name": "AS Roma", "home_goals": 5, "away_goals": 3, "played": true },
                { "matchday": 3, "day": 23, "month": 10, "year": 2041, "date_int": 20411023, "match_time": "20:00", "home_team_id": 240, "away_team_id": 65, "home_name": "Atlético de Madrid", "away_name": "Lille", "home_goals": 3, "away_goals": 2, "played": true },
                { "matchday": 4, "day": 5, "month": 11, "year": 2041, "date_int": 20411105, "match_time": "20:00", "home_team_id": 240, "away_team_id": 247, "home_name": "Atlético de Madrid", "away_name": "PSV", "home_goals": null, "away_goals": null, "played": false },
                { "matchday": 5, "day": 26, "month": 11, "year": 2041, "date_int": 20411126, "match_time": "17:55", "home_team_id": 5, "away_team_id": 240, "home_name": "Chelsea", "away_name": "Atlético de Madrid", "home_goals": null, "away_goals": null, "played": false }
            ]
        });
        conn.execute(
            "INSERT INTO live_standings_cache (season_label, league_id, league_name, payload_json, has_played_data)
             VALUES ('2041/42', 223, 'UEFA Champions League', ?1, 1)",
            [ucl_json.to_string()],
        )
        .unwrap();

        // 3) Partido MD4 jugado en played_matches con rival genérico 'Rival'
        conn.execute(
            "INSERT INTO played_matches (
                season_label, match_date_int, match_date, comp_id, comp_name,
                user_team_name, home_team_name, away_team_name, user_goals, opp_goals, is_home, source
             ) VALUES ('2041/42', 20411105, '5/11/2041', 91, 'UEFA Champions League', 'Atlético de Madrid', 'Atlético de Madrid', 'Rival', 3, 0, 1, 'state_diff')",
            [],
        )
        .unwrap();

        sync_bg_mem_and_reconcile_db(&mut conn, "2041/42", false).unwrap();

        // Verificar que las 5 jornadas de UCL se volcaron a career_fixtures_cache junto a la de Liga (total 6)
        let total_fx: i64 = conn
            .query_row("SELECT COUNT(*) FROM career_fixtures_cache WHERE season_label = '2041/42'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(total_fx, 6);

        // Verificar que MD4 quedó marcado como jugado 3-0 en career_fixtures_cache y resolvió 'PSV' en played_matches
        let (md4_played, md4_hg, md4_ag): (i64, i64, i64) = conn
            .query_row(
                "SELECT played, home_goals, away_goals FROM career_fixtures_cache WHERE date_int = 20411105",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((md4_played, md4_hg, md4_ag), (1, 3, 0));

        let away_resolved: String = conn
            .query_row("SELECT away_team_name FROM played_matches WHERE match_date_int = 20411105", [], |r| r.get(0))
            .unwrap();
        assert_eq!(away_resolved, "PSV");

        // Verificar que la tabla de Champions en SQLite subió a 4 PJ / 12 PTS para el Atlético
        let raw_after: String = conn
            .query_row("SELECT payload_json FROM live_standings_cache WHERE league_id = 223", [], |r| r.get(0))
            .unwrap();
        let after: bridge::LiveLeagueStanding = serde_json::from_str(&raw_after).unwrap();
        let atl = after.teams.iter().find(|t| t.team_id == 240).unwrap();
        assert_eq!((atl.played, atl.pts, atl.gf, atl.ga), (4, 12, 12, 5));

        drop(conn);
        let _ = std::fs::remove_file(&dir);
    }

    #[test]
    fn pending_sale_join_uses_teams_internal_id_not_ea_team_id() {
        let dir = std::env::temp_dir().join(format!(
            "touchline_ojeda_join_{}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&dir);
        let conn = db::open_connection(&dir).expect("open temp db");
        db::run_migrations(&conn).expect("run migrations");

        // Simula Atlético de Madrid: teams.id interno = 102, teams.ea_team_id = 240
        conn.execute(
            "INSERT INTO teams (id, ea_team_id, name, ovr) VALUES (102, 240, 'Atlético de Madrid', 83)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO players (ea_player_id, full_name, team_id, ovr, pot) VALUES (477234, 'Juan Ojeda', 102, 81, 84)",
            [],
        )
        .unwrap();

        let (resolved_ea_tid, resolved_name): (Option<i64>, String) = conn
            .query_row(
                "SELECT t.ea_team_id, COALESCE(t.name, 'otro club')
                 FROM players p
                 LEFT JOIN teams t ON t.id = p.team_id
                 WHERE p.ea_player_id = 477234
                 LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(resolved_ea_tid, Some(240));
        assert_eq!(resolved_name, "Atlético de Madrid");

        drop(conn);
        let _ = std::fs::remove_file(&dir);
    }

    #[test]
    fn calendar_reconciler_cleans_supercopa_reschedules_and_keeps_penalties() {
        let dir = std::env::temp_dir().join(format!(
            "touchline_cal_reconcile_{}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&dir);
        let mut conn = db::open_connection(&dir).expect("open temp db");
        db::run_migrations(&conn).expect("run migrations");

        // Simula el caso real de 12/01/2042:
        // 1) Atlético vs Valencia en LALIGA EA SPORTS estaba el 12/01 y EA lo reprogramó al 21/05 por la Supercopa.
        // 2) Final de Supercopa Atlético 1-1 Real Madrid (3-4 penaltis) el 12/01.
        // 3) Octavos de Copa Betis vs Atlético duplicado el 14/01 ('Copa de Espana') y el 15/01 ('Copa del Rey').
        let seed = vec![
            bridge::LiveFixture {
                day: 12, month: 1, year: 2042, match_time: Some("18:00".to_string()),
                home_team_id: 240, away_team_id: 461,
                home_name: "Atlético de Madrid".to_string(), away_name: "Valencia CF".to_string(),
                comp_name: "LALIGA EA SPORTS".to_string(), is_home: true,
                home_goals: Some(3), away_goals: Some(4),
                pen_home: None, pen_away: None, winner_team_id: None, played: true,
            },
            bridge::LiveFixture {
                day: 12, month: 1, year: 2042, match_time: Some("21:00".to_string()),
                home_team_id: 240, away_team_id: 243,
                home_name: "Atlético de Madrid".to_string(), away_name: "Real Madrid".to_string(),
                comp_name: "Supercopa".to_string(), is_home: true,
                home_goals: Some(1), away_goals: Some(1),
                pen_home: Some(3), pen_away: Some(4), winner_team_id: Some(243), played: true,
            },
            bridge::LiveFixture {
                day: 14, month: 1, year: 2042, match_time: Some("21:00".to_string()),
                home_team_id: 449, away_team_id: 240,
                home_name: "Real Betis".to_string(), away_name: "Atlético de Madrid".to_string(),
                comp_name: "Copa de Espana".to_string(), is_home: false,
                home_goals: None, away_goals: None,
                pen_home: None, pen_away: None, winner_team_id: None, played: false,
            },
            bridge::LiveFixture {
                day: 15, month: 1, year: 2042, match_time: Some("21:00".to_string()),
                home_team_id: 449, away_team_id: 240,
                home_name: "Real Betis".to_string(), away_name: "Atlético de Madrid".to_string(),
                comp_name: "Copa del Rey".to_string(), is_home: false,
                home_goals: None, away_goals: None,
                pen_home: None, pen_away: None, winner_team_id: None, played: false,
            },
            bridge::LiveFixture {
                day: 21, month: 5, year: 2042, match_time: Some("20:00".to_string()),
                home_team_id: 240, away_team_id: 461,
                home_name: "Atlético de Madrid".to_string(), away_name: "Valencia CF".to_string(),
                comp_name: "LALIGA EA SPORTS".to_string(), is_home: true,
                home_goals: None, away_goals: None,
                pen_home: None, pen_away: None, winner_team_id: None, played: false,
            },
        ];

        upsert_and_reconcile_calendar_fixtures(&mut conn, "2041/42", &seed).unwrap();
        let out = query_career_fixtures_cache(&conn, "2041/42").unwrap();

        // Deben quedar exactamente 3 partidos: Supercopa 12/01 (con penaltis 3-4), Copa 15/01 y Liga 21/05
        assert_eq!(out.len(), 3, "Partidos tras reconciliar: {:?}", out);
        assert_eq!(out[0].comp_name, "Supercopa de España");
        assert_eq!(out[0].pen_home, Some(3));
        assert_eq!(out[0].pen_away, Some(4));
        assert_eq!(out[0].winner_team_id, Some(243));
        assert_eq!(out[1].day, 15);
        assert_eq!(out[1].comp_name, "Copa del Rey");
        assert_eq!(out[2].month, 5);
        assert_eq!(out[2].away_team_id, 461);

        drop(conn);
        let _ = std::fs::remove_file(&dir);
    }

    #[test]
    fn copa_del_rey_dedupe_prevents_duplicate_fixtures() {
        let prev = bridge::LiveLeagueStanding {
            league_id: 208,
            league_name: "Copa de Espana".to_string(),
            is_women: false,
            is_simulated: false,
            teams: Vec::new(),
            leaders: bridge::LiveLeagueLeaders::default(),
            fixtures: vec![bridge::LiveLeagueFixture {
                        pen_home: None,
                        pen_away: None,
                        winner_team_id: None,
                matchday: 1,
                day: 5,
                month: 1,
                year: 2042,
                date_int: 20420105,
                match_time: Some("20:00".to_string()),
                home_team_id: 480,
                away_team_id: 240,
                home_name: "Rayo Vallecano".to_string(),
                away_name: "Atlético de Madrid".to_string(),
                home_goals: None,
                away_goals: None,
                played: false,
            }],
        };
        let mut next = prev.clone();
        next.fixtures.push(bridge::LiveLeagueFixture {
                        pen_home: None,
                        pen_away: None,
                        winner_team_id: None,
            matchday: 1,
            day: 4,
            month: 1,
            year: 2042,
            date_int: 20420104,
            match_time: Some("18:00".to_string()),
            home_team_id: 452,
            away_team_id: 481,
            home_name: "Girona FC".to_string(),
            away_name: "Sevilla FC".to_string(),
            home_goals: None,
            away_goals: None,
            played: false,
        });
        merge_live_league_with_cache(&prev, &mut next);
        assert_eq!(next.fixtures.len(), 2);
    }
}

/// Devuelve las últimas líneas de `touchline.log` para diagnosticar lentitud o fallos.
#[tauri::command]
pub fn get_app_logs(lines: Option<usize>) -> serde_json::Value {
    serde_json::json!({
        "path": crate::logger::log_file_path().to_string_lossy(),
        "content": crate::logger::read_log_tail(lines.unwrap_or(200)),
    })
}

/// Regla de redirección de equipación extra en `data/fifarna/lua/assets/player.lua`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerLuaKitOverride {
    pub target_team_id: i64,
    pub target_kit_type: i64,
    pub source_team_id: i64,
    pub source_kit_type: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerLuaKitState {
    pub path: String,
    pub exists: bool,
    pub overrides: Vec<PlayerLuaKitOverride>,
}

fn default_player_lua_path() -> std::path::PathBuf {
    std::path::PathBuf::from(r"C:\FC 25 Live Editor\mods\legacy\data\fifarna\lua\assets\player.lua")
}

fn parse_int_after_token(line: &str, token: &str) -> Option<i64> {
    let idx = line.find(token)?;
    let rest = line[idx + token.len()..].trim_start();
    let num_str: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    if num_str.is_empty() || num_str == "-" {
        return None;
    }
    num_str.parse::<i64>().ok()
}

/// Localiza bloques `if player.Kit == A and player.KitType == B ... player.Kit = C ... player.KitType = D ... end`
/// devolviendo `(start_line, end_line_inclusive, regla)`.
fn scan_player_lua_kit_blocks(lines: &[&str]) -> Vec<(usize, usize, PlayerLuaKitOverride)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.starts_with("if ")
            && trimmed.contains("player.Kit ==")
            && trimmed.contains("player.KitType ==")
        {
            if let (Some(t_kit), Some(t_kt)) = (
                parse_int_after_token(trimmed, "player.Kit =="),
                parse_int_after_token(trimmed, "player.KitType =="),
            ) {
                let mut end_idx = None;
                let mut s_kit = None;
                let mut s_kt = None;
                for j in (i + 1)..lines.len().min(i + 10) {
                    let lt = lines[j].trim();
                    if lt.starts_with("player.Kit =") && !lt.starts_with("player.Kit ==") {
                        s_kit = parse_int_after_token(lt, "player.Kit =");
                    } else if lt.starts_with("player.KitType =")
                        && !lt.starts_with("player.KitType ==")
                    {
                        s_kt = parse_int_after_token(lt, "player.KitType =");
                    } else if lt == "end" {
                        end_idx = Some(j);
                        break;
                    }
                }
                if let (Some(e), Some(sk), Some(skt)) = (end_idx, s_kit, s_kt) {
                    out.push((
                        i,
                        e,
                        PlayerLuaKitOverride {
                            target_team_id: t_kit,
                            target_kit_type: t_kt,
                            source_team_id: sk,
                            source_kit_type: skt,
                        },
                    ));
                    i = e + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

fn format_player_lua_block(r: &PlayerLuaKitOverride) -> Vec<String> {
    vec![
        format!(
            "\tif player.Kit == {} and player.KitType == {} then",
            r.target_team_id, r.target_kit_type
        ),
        format!("\t\tplayer.Kit = {}", r.source_team_id),
        format!("\t\tplayer.KitType = {}", r.source_kit_type),
        "\tend".to_string(),
    ]
}

fn read_player_lua_state(path: &std::path::Path) -> PlayerLuaKitState {
    let pstr = path.to_string_lossy().to_string();
    let Ok(content) = std::fs::read_to_string(path) else {
        return PlayerLuaKitState {
            path: pstr,
            exists: false,
            overrides: Vec::new(),
        };
    };
    let lines: Vec<&str> = content.lines().collect();
    let overrides = scan_player_lua_kit_blocks(&lines)
        .into_iter()
        .map(|(_, _, r)| r)
        .collect();
    PlayerLuaKitState {
        path: pstr,
        exists: true,
        overrides,
    }
}

fn write_player_lua_with_backup(path: &std::path::Path, content: &str) -> Result<(), AppError> {
    let bak = path.with_extension("lua.bak");
    if !bak.exists() && path.exists() {
        let _ = std::fs::copy(path, &bak);
    }
    std::fs::write(path, content)
        .map_err(|e| AppError::Message(format!("No se pudo escribir {}: {e}", path.display())))
}

#[tauri::command]
pub fn list_player_lua_kit_overrides() -> Result<PlayerLuaKitState, AppError> {
    Ok(read_player_lua_state(&default_player_lua_path()))
}

#[tauri::command]
pub fn save_player_lua_kit_override(
    rule: PlayerLuaKitOverride,
) -> Result<PlayerLuaKitState, AppError> {
    if rule.target_team_id <= 0
        || rule.source_team_id <= 0
        || !(0..=10).contains(&rule.target_kit_type)
        || !(0..=10).contains(&rule.source_kit_type)
    {
        return Err(AppError::Message(
            "IDs de club o tipo de equipación no válidos (usa slots 0–10).".to_string(),
        ));
    }
    let path = default_player_lua_path();
    let raw = std::fs::read_to_string(&path).map_err(|e| {
        AppError::Message(format!(
            "No existe {}: {e}. Exporta player.lua desde Live Editor primero.",
            path.display()
        ))
    })?;
    let eol = if raw.contains("\r\n") { "\r\n" } else { "\n" };
    let lines_owned: Vec<String> = raw.lines().map(|s| s.to_string()).collect();
    let line_refs: Vec<&str> = lines_owned.iter().map(|s| s.as_str()).collect();
    let blocks = scan_player_lua_kit_blocks(&line_refs);
    let new_block = format_player_lua_block(&rule);

    let mut out = lines_owned.clone();
    if let Some((start, end, _)) = blocks.iter().find(|(_, _, r)| {
        r.target_team_id == rule.target_team_id && r.target_kit_type == rule.target_kit_type
    }) {
        out.splice(*start..=*end, new_block);
    } else if let Some((_, last_end, _)) = blocks.last() {
        let insert_at = last_end + 1;
        out.insert(insert_at, String::new());
        for (offset, l) in new_block.into_iter().enumerate() {
            out.insert(insert_at + 1 + offset, l);
        }
    } else if let Some(anchor) = out
        .iter()
        .position(|l| l.contains("Faceproxyheadclass"))
    {
        let mut chunk = new_block;
        chunk.push(String::new());
        out.splice(anchor..anchor, chunk);
    } else {
        return Err(AppError::Message(
            "No se encontró el punto de inserción dentro de PlayerUpdate() en player.lua."
                .to_string(),
        ));
    }

    let mut next_content = out.join(eol);
    if raw.ends_with('\n') {
        next_content.push_str(eol);
    }
    write_player_lua_with_backup(&path, &next_content)?;
    Ok(read_player_lua_state(&path))
}

#[tauri::command]
pub fn delete_player_lua_kit_override(
    target_team_id: i64,
    target_kit_type: i64,
) -> Result<PlayerLuaKitState, AppError> {
    let path = default_player_lua_path();
    let raw = std::fs::read_to_string(&path).map_err(|e| {
        AppError::Message(format!("No se pudo leer {}: {e}", path.display()))
    })?;
    let eol = if raw.contains("\r\n") { "\r\n" } else { "\n" };
    let lines_owned: Vec<String> = raw.lines().map(|s| s.to_string()).collect();
    let line_refs: Vec<&str> = lines_owned.iter().map(|s| s.as_str()).collect();
    let blocks = scan_player_lua_kit_blocks(&line_refs);
    if let Some((start, end, _)) = blocks
        .iter()
        .find(|(_, _, r)| r.target_team_id == target_team_id && r.target_kit_type == target_kit_type)
    {
        let mut out = lines_owned;
        let mut del_end = *end;
        if del_end + 1 < out.len() && out[del_end + 1].trim().is_empty() {
            del_end += 1;
        }
        out.drain(*start..=del_end);
        let mut next_content = out.join(eol);
        if raw.ends_with('\n') {
            next_content.push_str(eol);
        }
        write_player_lua_with_backup(&path, &next_content)?;
    }
    Ok(read_player_lua_state(&path))
}

#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), AppError> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err(AppError::Message("URL no permitida (solo http/https).".to_string()));
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", trimmed])
            .spawn()?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::Command::new("xdg-open").arg(trimmed).spawn()?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Motor de equipaciones: .fifamod nativo (icono Touchline FC) y minikits legacy
// ---------------------------------------------------------------------------

fn touchline_kits_library_dir() -> PathBuf {
    let userprofile = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\Users\\Public".to_string());
    PathBuf::from(userprofile)
        .join("Documents")
        .join("TouchlineFC")
        .join("kits")
}

#[tauri::command]
pub fn inspect_fifamod_file(path: String) -> Result<bridge::fifamod::FifamodInspection, AppError> {
    bridge::fifamod::inspect_fifamod(std::path::Path::new(path.trim())).map_err(AppError::Message)
}

#[tauri::command]
pub fn build_touchline_fifamod(
    base_mod_path: String,
    output_filename: Option<String>,
    replacements: Vec<bridge::fifamod::TextureReplacement>,
    activate_in_mod_manager: Option<bool>,
) -> Result<bridge::fifamod::FifamodBuildResult, AppError> {
    let mm_root = bridge::fifamod::default_mod_manager_root().ok_or_else(|| {
        AppError::Message(
            "No se detectó FIFA Mod Manager instalado en el equipo para guardar el .fifamod."
                .to_string(),
        )
    })?;
    let fname = output_filename
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("touchline_kits.fifamod");
    let safe_name = if fname.to_lowercase().ends_with(".fifamod") {
        fname.to_string()
    } else {
        format!("{fname}.fifamod")
    };
    let out_path = mm_root.join("Mods").join("FC25").join(safe_name);
    let mm_json = mm_root.join("FIFA Mod Manager.json");
    bridge::fifamod::build_fifamod_from_base(
        std::path::Path::new(base_mod_path.trim()),
        &out_path,
        &replacements,
        activate_in_mod_manager.unwrap_or(true),
        Some(&mm_json),
    )
    .map_err(AppError::Message)
}

#[tauri::command]
pub fn export_kit_minikit(
    png_path: String,
    team_id: i64,
    kit_type: i64,
) -> Result<bridge::fifamod::MinikitExportResult, AppError> {
    if team_id <= 0 || !(0..=10).contains(&kit_type) {
        return Err(AppError::Message("team_id o kit_type fuera de rango.".to_string()));
    }
    let legacy_root = bridge::fifamod::default_le_legacy_root();
    let lib_dir = touchline_kits_library_dir();
    bridge::fifamod::export_legacy_minikit(
        std::path::Path::new(png_path.trim()),
        team_id,
        kit_type,
        &legacy_root,
        &lib_dir,
    )
    .map_err(AppError::Message)
}

#[derive(Debug, Clone, Serialize)]
pub struct SavedMinikitItem {
    pub team_id: i64,
    pub kit_type: i64,
    pub png_path: String,
    pub legacy_dds_exists: bool,
}

#[tauri::command]
pub fn list_saved_minikits(team_id: Option<i64>) -> Result<Vec<SavedMinikitItem>, AppError> {
    let lib_dir = touchline_kits_library_dir();
    let legacy_dir = bridge::fifamod::default_le_legacy_root()
        .join("data")
        .join("ui")
        .join("imgAssets")
        .join("kits");
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&lib_dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if let Some(rest) = name.strip_prefix("minikit_").and_then(|s| s.strip_suffix(".png")) {
                let parts: Vec<&str> = rest.split('_').collect();
                if parts.len() == 2 {
                    if let (Ok(tid), Ok(kt)) = (parts[0].parse::<i64>(), parts[1].parse::<i64>()) {
                        if team_id.map_or(true, |wanted| wanted == tid) {
                            let dds = legacy_dir.join(format!("j{kt}_{tid}_0.dds"));
                            out.push(SavedMinikitItem {
                                team_id: tid,
                                kit_type: kt,
                                png_path: path.display().to_string(),
                                legacy_dds_exists: dds.exists(),
                            });
                        }
                    }
                }
            }
        }
    }
    out.sort_by_key(|x| (x.team_id, x.kit_type));
    Ok(out)
}

#[tauri::command]
pub fn import_kit_zip_for_slot(
    zip_path: String,
    team_id: i64,
    kit_type: i64,
) -> Result<bridge::fifamod::ClubKitSlotState, AppError> {
    if team_id <= 0 || !(0..=10).contains(&kit_type) {
        return Err(AppError::Message("team_id o kit_type fuera de rango.".to_string()));
    }
    let userprofile = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\Users\\Public".to_string());
    let bridge_dir = PathBuf::from(&userprofile)
        .join("Documents")
        .join("TouchlineFC")
        .join("bridge");
    bridge::fifamod::import_kit_zip_slot(
        std::path::Path::new(zip_path.trim()),
        team_id,
        kit_type,
        &touchline_kits_library_dir(),
        &bridge::fifamod::default_le_legacy_root(),
        &bridge_dir,
    )
    .map_err(AppError::Message)
}

#[tauri::command]
pub fn list_club_kit_slots(team_id: i64) -> Result<Vec<bridge::fifamod::ClubKitSlotState>, AppError> {
    if team_id <= 0 {
        return Ok(Vec::new());
    }
    Ok(bridge::fifamod::list_club_kit_slots(
        team_id,
        &touchline_kits_library_dir(),
    ))
}

#[tauri::command]
pub fn clear_club_kit_slot(team_id: i64, kit_type: i64) -> Result<(), AppError> {
    let slot_dir = touchline_kits_library_dir()
        .join(format!("team_{team_id}"))
        .join(format!("slot_{kit_type}"));
    if slot_dir.exists() {
        let _ = std::fs::remove_dir_all(&slot_dir);
    }
    Ok(())
}

#[tauri::command]
pub fn build_club_fifamod_from_slots(
    team_id: i64,
    base_mod_path: Option<String>,
    output_filename: Option<String>,
    activate_in_mod_manager: Option<bool>,
) -> Result<bridge::fifamod::FifamodBuildResult, AppError> {
    let mm_root = bridge::fifamod::default_mod_manager_root().ok_or_else(|| {
        AppError::Message("No se detectó FIFA Mod Manager en el equipo.".to_string())
    })?;
    let mods_dir = mm_root.join("Mods").join("FC25");

    // Si el usuario no pasó un .fifamod base explícito, buscamos automáticamente el primer .fifamod
    // en Mods\FC25 que contenga texturas del club (p. ej. atm_mod.fifamod para team_id=240).
    let base_path: PathBuf = if let Some(explicit) = base_mod_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        PathBuf::from(explicit)
    } else {
        let mut auto_found: Option<PathBuf> = None;
        if let Ok(rd) = std::fs::read_dir(&mods_dir) {
            let mut candidates: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
                    name.ends_with(".fifamod") && !name.starts_with("touchline_")
                })
                .collect();
            candidates.sort();
            for cand in candidates {
                if let Ok(insp) = bridge::fifamod::inspect_fifamod(&cand) {
                    if insp
                        .texture_slots
                        .iter()
                        .any(|s| s.res_name.contains(&format!("_{team_id}/")) || s.res_name.contains(&format!("_{team_id}_")))
                    {
                        auto_found = Some(cand);
                        break;
                    }
                }
            }
        }
        auto_found.ok_or_else(|| {
            AppError::Message(format!(
                "No se encontró automáticamente un .fifamod base para el club #{team_id} en {}. Selecciónalo manualmente una vez.",
                mods_dir.display()
            ))
        })?
    };

    let fname = output_filename
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("touchline_kits.fifamod");
    let safe_name = if fname.to_lowercase().ends_with(".fifamod") {
        fname.to_string()
    } else {
        format!("{fname}.fifamod")
    };
    let out_path = mods_dir.join(safe_name);
    let mm_json = mm_root.join("FIFA Mod Manager.json");

    bridge::fifamod::build_club_fifamod_from_slots(
        team_id,
        &base_path,
        &out_path,
        &touchline_kits_library_dir(),
        activate_in_mod_manager.unwrap_or(true),
        Some(&mm_json),
    )
    .map_err(AppError::Message)
}

// ---------------------------------------------------------------------------
// Touchline Engine & Gameplay Mod (GameplayAttribulator + dlc_FootballCompEng)
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn get_engine_mod_config(
    state: State<'_, AppState>,
) -> Result<crate::engine::gameplay_mod::TouchlineEngineModConfig, AppError> {
    let guard = lock_db(&state)?;
    if let Some(conn) = guard.as_ref() {
        if let Ok(raw) = conn.query_row::<String, _, _>(
            "SELECT value FROM meta WHERE key = 'ui_pref:engine_mod_config'",
            [],
            |r| r.get(0),
        ) {
            if let Ok(cfg) = serde_json::from_str(&raw) {
                return Ok(cfg);
            }
        }
    }
    Ok(crate::engine::gameplay_mod::TouchlineEngineModConfig::default())
}

#[tauri::command]
pub fn save_and_resolve_engine_mod(
    state: State<'_, AppState>,
    config: crate::engine::gameplay_mod::TouchlineEngineModConfig,
    context: Option<crate::engine::gameplay_mod::MatchAiContext>,
) -> Result<crate::engine::gameplay_mod::ResolvedMatchGameplayProfile, AppError> {
    {
        let guard = lock_db(&state)?;
        if let Some(conn) = guard.as_ref() {
            if let Ok(json_cfg) = serde_json::to_string(&config) {
                let _ = conn.execute(
                    "INSERT INTO meta (key, value) VALUES ('ui_pref:engine_mod_config', ?1)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    rusqlite::params![json_cfg],
                );
            }
        }
    }
    let resolved = crate::engine::gameplay_mod::resolve_match_gameplay_profile(&config, context.as_ref());
    let bridge_dir = default_bridge_dir();
    let _ = std::fs::create_dir_all(&bridge_dir);
    if let Ok(payload) = serde_json::to_string_pretty(&resolved) {
        let _ = std::fs::write(bridge_dir.join("gameplay_mod_active.json"), payload);
    }
    Ok(resolved)
}

#[tauri::command]
pub fn get_career_rules_mod_status() -> Result<crate::engine::gameplay_mod::CareerRulesInstallStatus, AppError> {
    Ok(crate::engine::gameplay_mod::check_career_rules_status(
        &bridge::fifamod::default_le_legacy_root(),
    ))
}

#[tauri::command]
pub fn install_career_rules_mod_cmd(
    rules: crate::engine::gameplay_mod::CareerSimRulesConfig,
) -> Result<crate::engine::gameplay_mod::CareerRulesInstallStatus, AppError> {
    crate::engine::gameplay_mod::install_career_rules_mod(
        &bridge::fifamod::default_le_legacy_root(),
        &rules,
    )
    .map_err(AppError::Message)
}

#[tauri::command]
pub fn uninstall_career_rules_mod_cmd() -> Result<crate::engine::gameplay_mod::CareerRulesInstallStatus, AppError> {
    crate::engine::gameplay_mod::uninstall_career_rules_mod(
        &bridge::fifamod::default_le_legacy_root(),
    )
    .map_err(AppError::Message)
}

// ---------------------------------------------------------------------------
// Reconciliador de Calendario (Reprogramaciones, Alias, Penaltis y HTTP Sync)
// ---------------------------------------------------------------------------

pub fn canonicalize_comp_name(raw: &str) -> String {
    let t = raw.trim();
    let low = t.to_lowercase();
    if low == "copa de espana" || low == "copa de españa" {
        "Copa del Rey".to_string()
    } else if low == "supercopa" || low == "supercopa de espana" {
        "Supercopa de España".to_string()
    } else if low == "uecl" {
        "UEFA Conference League".to_string()
    } else if low == "uel" {
        "UEFA Europa League".to_string()
    } else if low == "ucl" {
        "UEFA Champions League".to_string()
    } else {
        t.to_string()
    }
}

fn is_cup_or_knockout_comp(comp_name: &str) -> bool {
    let low = comp_name.to_lowercase();
    low.contains("copa")
        || low.contains("cup")
        || low.contains("pokal")
        || low.contains("coupe")
        || low.contains("coppa")
        || low.contains("taça")
        || low.contains("supercopa")
        || low.contains("champions")
        || low.contains("europa")
        || low.contains("conference")
        || low.contains("libertadores")
        || low.contains("sudamericana")
}

pub fn query_career_fixtures_cache(
    conn: &rusqlite::Connection,
    season_label: &str,
) -> Result<Vec<bridge::LiveFixture>, AppError> {
    let mut q = conn.prepare(
        "SELECT day, month, year, match_time, home_team_id, away_team_id,
                home_name, away_name, comp_name, is_home, home_goals, away_goals,
                pen_home, pen_away, winner_team_id, played
         FROM career_fixtures_cache
         WHERE season_label = ?1
         ORDER BY date_int ASC, home_team_id ASC",
    )?;
    let rows = q.query_map(rusqlite::params![season_label], |r| {
        let hid: i64 = r.get(4)?;
        let aid: i64 = r.get(5)?;
        let hg: Option<i64> = r.get(10)?;
        let ag: Option<i64> = r.get(11)?;
        let ph: Option<i64> = r.get(12)?;
        let pa: Option<i64> = r.get(13)?;
        let w_db: Option<i64> = r.get(14)?;
        let played = r.get::<_, i64>(15)? != 0;
        let winner_team_id = w_db.or_else(|| {
            if !played {
                return None;
            }
            if let (Some(h), Some(a)) = (hg, ag) {
                if h > a {
                    return Some(hid);
                } else if a > h {
                    return Some(aid);
                }
            }
            if let (Some(p1), Some(p2)) = (ph, pa) {
                if p1 > p2 {
                    return Some(hid);
                } else if p2 > p1 {
                    return Some(aid);
                }
            }
            None
        });
        Ok(bridge::LiveFixture {
            day: r.get(0)?,
            month: r.get(1)?,
            year: r.get(2)?,
            match_time: r.get(3)?,
            home_team_id: hid,
            away_team_id: aid,
            home_name: r.get(6)?,
            away_name: r.get(7)?,
            comp_name: canonicalize_comp_name(&r.get::<_, String>(8)?),
            is_home: r.get::<_, i64>(9)? != 0,
            home_goals: hg,
            away_goals: ag,
            pen_home: ph,
            pen_away: pa,
            winner_team_id,
            played,
        })
    })?;
    let mut out = Vec::new();
    for item in rows {
        out.push(item?);
    }
    Ok(out)
}

pub fn upsert_and_reconcile_calendar_fixtures(
    conn: &mut rusqlite::Connection,
    season_label: &str,
    fixtures: &[bridge::LiveFixture],
) -> Result<(), AppError> {
    if !fixtures.is_empty() {
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO career_fixtures_cache (
                    season_label, date_int, home_team_id, away_team_id,
                    day, month, year, match_time, home_name, away_name,
                    comp_name, is_home, home_goals, away_goals, pen_home, pen_away, winner_team_id, played
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
                 ON CONFLICT(season_label, date_int, home_team_id, away_team_id) DO UPDATE SET
                    match_time = COALESCE(excluded.match_time, career_fixtures_cache.match_time),
                    home_name = excluded.home_name,
                    away_name = excluded.away_name,
                    comp_name = CASE WHEN excluded.comp_name <> '' AND excluded.comp_name <> 'Competición' AND excluded.comp_name <> 'Partido'
                                     THEN excluded.comp_name ELSE career_fixtures_cache.comp_name END,
                    home_goals = CASE WHEN excluded.played = 1 AND excluded.home_goals IS NOT NULL THEN excluded.home_goals ELSE career_fixtures_cache.home_goals END,
                    away_goals = CASE WHEN excluded.played = 1 AND excluded.away_goals IS NOT NULL THEN excluded.away_goals ELSE career_fixtures_cache.away_goals END,
                    pen_home = COALESCE(excluded.pen_home, career_fixtures_cache.pen_home),
                    pen_away = COALESCE(excluded.pen_away, career_fixtures_cache.pen_away),
                    winner_team_id = COALESCE(excluded.winner_team_id, career_fixtures_cache.winner_team_id),
                    played = MAX(career_fixtures_cache.played, excluded.played)",
            )?;
            for fx in fixtures {
                let d_int = fx.year * 10000 + fx.month * 100 + fx.day;
                if d_int <= 0 || fx.home_team_id <= 0 || fx.away_team_id <= 0 {
                    continue;
                }
                let canon_comp = canonicalize_comp_name(&fx.comp_name);
                let _ = stmt.execute(rusqlite::params![
                    season_label,
                    d_int,
                    fx.home_team_id,
                    fx.away_team_id,
                    fx.day,
                    fx.month,
                    fx.year,
                    fx.match_time,
                    fx.home_name,
                    fx.away_name,
                    canon_comp,
                    if fx.is_home { 1 } else { 0 },
                    fx.home_goals,
                    fx.away_goals,
                    fx.pen_home,
                    fx.pen_away,
                    fx.winner_team_id,
                    if fx.played { 1 } else { 0 },
                ]);
            }
        }
        tx.commit()?;
    }
    reconcile_calendar_reschedules_and_aliases(
        conn,
        season_label,
        if fixtures.is_empty() { None } else { Some(fixtures) },
    )
}

/// Limpia duplicados por alias de competición (`Copa de Espana` vs `Copa del Rey`, `Supercopa` vs `Supercopa de España`)
/// y elimina partidos aplazados/reprogramados por otras competiciones (ej. jornada de Liga del 12/01 movida a mayo por Supercopa).
pub fn reconcile_calendar_reschedules_and_aliases(
    conn: &mut rusqlite::Connection,
    season_label: &str,
    authoritative_snapshot: Option<&[bridge::LiveFixture]>,
) -> Result<(), AppError> {
    #[derive(Clone)]
    struct Row {
        date_int: i64,
        home_id: i64,
        away_id: i64,
        comp_name: String,
        played: bool,
        is_manual: bool,
    }

    // 1) Normalizar alias de competición existentes en la tabla
    let _ = conn.execute(
        "UPDATE career_fixtures_cache
         SET comp_name = CASE
            WHEN LOWER(TRIM(comp_name)) IN ('copa de espana', 'copa de españa') THEN 'Copa del Rey'
            WHEN LOWER(TRIM(comp_name)) IN ('supercopa', 'supercopa de espana') THEN 'Supercopa de España'
            WHEN LOWER(TRIM(comp_name)) = 'uecl' THEN 'UEFA Conference League'
            ELSE comp_name
         END
         WHERE season_label = ?1",
        rusqlite::params![season_label],
    );

    // 2) Si llega un snapshot vivo de EA con partidos pendientes reprogramados, retirar la fecha vieja no jugada
    //    (agrupando primero el propio snapshot para quedarnos con la fecha más reciente si vinieran dos alias juntos).
    if let Some(snap) = authoritative_snapshot {
        let mut latest_in_snap: std::collections::HashMap<(String, i64, i64), i64> =
            std::collections::HashMap::new();
        for fx in snap {
            if fx.played || fx.home_team_id <= 0 || fx.away_team_id <= 0 {
                continue;
            }
            let new_d = fx.year * 10000 + fx.month * 100 + fx.day;
            if new_d <= 0 {
                continue;
            }
            let canon = canonicalize_comp_name(&fx.comp_name);
            if canon.is_empty() || canon == "Competición" || canon == "Partido" {
                continue;
            }
            let e = latest_in_snap
                .entry((canon, fx.home_team_id, fx.away_team_id))
                .or_insert(new_d);
            if new_d > *e {
                *e = new_d;
            }
        }
        for ((canon, hid, aid), auth_d) in latest_in_snap {
            if is_cup_or_knockout_comp(&canon) {
                // En copa (ej. Betis-Atleti movido del 14/01 al 15/01), borrar no jugados cercanos distintos de auth_d
                let _ = conn.execute(
                    "DELETE FROM career_fixtures_cache
                     WHERE season_label = ?1 AND home_team_id = ?2 AND away_team_id = ?3
                       AND comp_name = ?4 AND played = 0 AND is_manual = 0
                       AND date_int <> ?5 AND ABS(date_int - ?5) <= 100",
                    rusqlite::params![season_label, hid, aid, canon, auth_d],
                );
            } else {
                // En liga doméstica solo existe 1 partido (home, away) por temporada: borrar cualquier fecha vieja no jugada
                let _ = conn.execute(
                    "DELETE FROM career_fixtures_cache
                     WHERE season_label = ?1 AND home_team_id = ?2 AND away_team_id = ?3
                       AND comp_name = ?4 AND played = 0 AND is_manual = 0
                       AND date_int <> ?5",
                    rusqlite::params![season_label, hid, aid, canon, auth_d],
                );
            }
        }
    }

    // 3) Reconciliación interna de la tabla:
    //    - Partidos de Copa duplicados sin jugar en días contiguos (ej. 14/01 Copa de Espana y 15/01 Copa del Rey)
    //    - Partidos de Liga duplicados donde la fecha vieja coincidía con otro partido real jugado (ej. Supercopa 12/01)
    //      y existe el partido reprogramado pendiente más adelante (ej. 21/05).
    let rows: Vec<Row> = {
        let mut st = conn.prepare(
            "SELECT date_int, home_team_id, away_team_id, comp_name, played, COALESCE(is_manual, 0)
             FROM career_fixtures_cache
             WHERE season_label = ?1
             ORDER BY date_int ASC",
        )?;
        let mapped = st.query_map(rusqlite::params![season_label], |r| {
            Ok(Row {
                date_int: r.get(0)?,
                home_id: r.get(1)?,
                away_id: r.get(2)?,
                comp_name: r.get(3)?,
                played: r.get::<_, i64>(4)? != 0,
                is_manual: r.get::<_, i64>(5)? != 0,
            })
        })?;
        mapped.flatten().collect()
    };

    // Fechas en las que ya hay un partido de copa/supercopa/Europa disputado
    let mut cup_dates: std::collections::HashSet<i64> = std::collections::HashSet::new();
    for r in &rows {
        if is_cup_or_knockout_comp(&r.comp_name) {
            cup_dates.insert(r.date_int);
        }
    }

    let mut by_matchup: std::collections::HashMap<(String, i64, i64), Vec<Row>> =
        std::collections::HashMap::new();
    for r in rows {
        by_matchup
            .entry((r.comp_name.clone(), r.home_id, r.away_id))
            .or_default()
            .push(r);
    }

    for ((comp, hid, aid), mut grp) in by_matchup {
        if grp.len() < 2 {
            continue;
        }
        grp.sort_by_key(|r| r.date_int);
        if is_cup_or_knockout_comp(&comp) {
            // Fusionar duplicados no jugados separados por pocos días (ej. 20420114 vs 20420115 -> quedarse con el más reciente)
            for win in grp.windows(2) {
                let a = &win[0];
                let b = &win[1];
                let days_apart = date_int_days_diff(a.date_int, b.date_int).abs();
                if days_apart <= 6 && !a.played && !a.is_manual {
                    let _ = conn.execute(
                        "DELETE FROM career_fixtures_cache
                         WHERE season_label = ?1 AND date_int = ?2 AND home_team_id = ?3 AND away_team_id = ?4 AND played = 0",
                        rusqlite::params![season_label, a.date_int, hid, aid],
                    );
                }
            }
        } else if !comp.is_empty() && comp != "Competición" && comp != "Partido" {
            // En liga regular solo se juega una vez (hid vs aid).
            // Si hay un partido pendiente reprogramado al futuro (ej. 21/05) y otro anterior:
            // - Si el anterior no se jugó -> borrar el anterior aplazado.
            // - Si el anterior cae exactamente el mismo día que un partido de Copa/Supercopa/Champions -> era el aplazado que colisionó, borrarlo.
            let has_future_unplayed = grp.iter().rev().find(|r| !r.played).map(|r| r.date_int);
            if let Some(rescheduled_date) = has_future_unplayed {
                for r in &grp {
                    if r.date_int == rescheduled_date {
                        continue;
                    }
                    if (!r.played && !r.is_manual) || cup_dates.contains(&r.date_int) {
                        let _ = conn.execute(
                            "DELETE FROM career_fixtures_cache
                             WHERE season_label = ?1 AND date_int = ?2 AND home_team_id = ?3 AND away_team_id = ?4 AND comp_name = ?5",
                            rusqlite::params![season_label, r.date_int, hid, aid, comp],
                        );
                    }
                }
            }
        }
    }

    Ok(())
}

fn date_int_days_diff(a: i64, b: i64) -> i64 {
    let to_serial = |d: i64| -> i64 {
        let y = d / 10000;
        let m = (d / 100) % 100;
        let day = d % 100;
        y * 365 + m * 30 + day
    };
    to_serial(b) - to_serial(a)
}

/// Aplica en segundo plano un tick HTTP de `/touchline/calendar_sync` enviado por Lua en `DAY_PASSED`.
pub fn apply_http_calendar_sync(
    app: &tauri::AppHandle,
    payload: bridge::spike1_http::Spike1CalendarSyncPayload,
) {
    use tauri::{Emitter, Manager};
    if payload.fixtures.is_empty() {
        return;
    }
    let state = app.state::<AppState>();
    let Ok(mut guard) = lock_db(&state) else {
        return;
    };
    let Some(conn) = guard.as_mut() else {
        return;
    };
    let season_label = payload
        .season_label
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            payload.career_date.as_ref().map(|cd| {
                let start_y = if cd.month >= 7 { cd.year } else { cd.year - 1 };
                format!("{}/{}", start_y, (start_y + 1) % 100)
            })
        })
        .unwrap_or_else(|| {
            conn.query_row(
                "SELECT year_start, year_end FROM seasons WHERE is_current = 1 ORDER BY id DESC LIMIT 1",
                [],
                |r| Ok(format!("{}/{}", r.get::<_, i64>(0)?, r.get::<_, i64>(1)? % 100)),
            )
            .unwrap_or_else(|_| "2024/25".to_string())
        });

    if upsert_and_reconcile_calendar_fixtures(conn, &season_label, &payload.fixtures).is_ok() {
        if let Ok(updated) = query_career_fixtures_cache(conn, &season_label) {
            let _ = app.emit("touchline://calendar-updated", &updated);
        }
    }
}

// ---------------------------------------------------------------------------
// Motores Globales: OVR Dinámico + Confianza/Rebeldía + Economía por Escalón + Mercado IA
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct GlobalDynamicOvrSummary {
    pub total_evaluated: usize,
    pub total_ovr_changed: usize,
    pub breakout_stars: Vec<crate::engine::squad_dynamics::GlobalDynamicOvrOutput>,
    pub user_squad_changes: Vec<crate::engine::squad_dynamics::GlobalDynamicOvrOutput>,
    pub unrest_alerts: Vec<crate::engine::squad_dynamics::SquadUnrestAlert>,
    pub pushed_to_ea: bool,
}

#[tauri::command]
pub fn run_global_dynamic_ovr_and_unrest(
    state: State<'_, AppState>,
    season_label: String,
    push_to_ea: bool,
) -> Result<GlobalDynamicOvrSummary, AppError> {
    validate_season_label(&season_label)?;
    let mut guard = lock_db(&state)?;
    let conn = guard.as_mut().ok_or(AppError::NoCareerOpen)?;

    let user_tid = resolve_user_team_id_in_db(conn, &season_label).unwrap_or(0);
    let cur_year: i64 = season_label
        .split('/')
        .next()
        .and_then(|y| y.parse().ok())
        .unwrap_or(2025);

    // Partidos jugados por equipo desde live_standings_cache
    let mut team_mp_map: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
    if let Ok(mut st_q) = conn.prepare(
        "SELECT payload_json FROM live_standings_cache WHERE season_label = ?1",
    ) {
        if let Ok(rows) = st_q.query_map([&season_label], |r| r.get::<_, String>(0)) {
            for raw in rows.flatten() {
                if let Ok(lg) = serde_json::from_str::<bridge::LiveLeagueStanding>(&raw) {
                    for tm in lg.teams {
                        let e = team_mp_map.entry(tm.team_id).or_insert(0);
                        *e = (*e).max(tm.played);
                    }
                }
            }
        }
    }

    // Estadísticas acumuladas en la temporada actual (reales + simuladas)
    let mut stats_map: std::collections::HashMap<(i64, i64), (i64, i64, i64, i64, i64, f64)> =
        std::collections::HashMap::new();
    if let Ok(mut sq) = conn.prepare(
        "SELECT ea_player_id, ea_team_id, apps, minutes_played, goals, assists, clean_sheets, avg_rating
         FROM player_season_history
         WHERE season_label = ?1",
    ) {
        if let Ok(rows) = sq.query_map([&season_label], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, f64>(7)?,
            ))
        }) {
            for (pid, tid, apps, mins, g, a, cs, rat) in rows.flatten() {
                stats_map.insert((pid, tid), (apps, mins, g, a, cs, rat));
            }
        }
    }

    // Cargar todos los jugadores con club activo y estadísticas en la temporada
    let mut inputs: Vec<(crate::engine::squad_dynamics::GlobalDynamicOvrInput, i64, i64)> = Vec::new();
    {
        let mut pq = conn.prepare(
            "SELECT p.ea_player_id, p.full_name, COALESCE(t.ea_team_id, 0), COALESCE(t.name, ''),
                    COALESCE(t.ovr, 72), p.position, p.birth_date, p.ovr, p.pot, p.morale,
                    COALESCE(p.confidence, 75), COALESCE(p.squad_role, 0), p.attributes_json,
                    p.wage, COALESCE(p.release_clause, 0)
             FROM players p
             JOIN teams t ON t.id = p.team_id
             WHERE p.is_retired = 0 AND p.gender = 0 AND p.ea_player_id > 0 AND COALESCE(t.is_national_team, 0) = 0",
        )?;
        let rows = pq.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, i64>(9)?,
                r.get::<_, i64>(10)?,
                r.get::<_, i64>(11)?,
                r.get::<_, String>(12)?,
                r.get::<_, i64>(13)?,
                r.get::<_, i64>(14)?,
            ))
        })?;
        for row in rows.flatten() {
            let (pid, name, tid, tname, tovr, pos, bdate, ovr, pot, morale, conf, role, attr_json, wage, rc) = row;
            if tid <= 0 {
                continue;
            }
            let team_mp = team_mp_map.get(&tid).copied().unwrap_or(0);
            let st = stats_map.get(&(pid, tid)).copied();
            if team_mp < 6 && st.is_none() && tid != user_tid {
                continue;
            }
            let (apps, mins, goals, assists, cs, avg_rating) = st.unwrap_or((0, 0, 0, 0, 0, 0.0));
            let birth_year: i64 = bdate
                .split(&['-', '/'][..])
                .find_map(|part| part.parse::<i64>().ok().filter(|y| *y >= 1970 && *y <= 2100))
                .unwrap_or(cur_year - 25);
            let age = (cur_year - birth_year).clamp(16, 45);
            let composure = serde_json::from_str::<serde_json::Value>(&attr_json)
                .ok()
                .and_then(|v| v.get("composure").and_then(|c| c.as_i64()));

            inputs.push((
                crate::engine::squad_dynamics::GlobalDynamicOvrInput {
                    ea_player_id: pid,
                    player_name: name,
                    ea_team_id: tid,
                    team_name: tname,
                    team_ovr: tovr,
                    team_matches_played: team_mp.max(apps).max(1),
                    position: pos,
                    age,
                    ovr,
                    pot,
                    current_morale: morale,
                    current_confidence: conf,
                    squad_role: role,
                    composure,
                    prev_season_minutes: None,
                    apps,
                    minutes: mins,
                    goals,
                    assists,
                    clean_sheets: cs,
                    avg_rating,
                },
                wage,
                rc,
            ));
        }
    }

    let mut all_evals = Vec::with_capacity(inputs.len());
    let mut user_evals = Vec::new();
    let mut user_inputs = Vec::new();
    let mut breakout_stars = Vec::new();
    let mut ea_batch = Vec::new();
    let mut total_ovr_changed = 0usize;

    let tx = conn.transaction()?;
    {
        let mut up_p = tx.prepare(
            "UPDATE players
             SET ovr = ?1, pot = ?2, morale = ?3, confidence = ?4,
                 market_value = CASE WHEN COALESCE(market_value_real, 0) = 1 THEN market_value ELSE ?5 END
             WHERE ea_player_id = ?6",
        )?;
        for (inp, wage, rc) in &inputs {
            let ev = crate::engine::squad_dynamics::evaluate_global_dynamic_ovr(inp);
            let new_val = crate::engine::economy::estimate_dynamic_ea_value(
                ev.new_ovr,
                ev.new_pot,
                inp.age,
                (*wage > 0).then_some(*wage),
                (*rc > 0).then_some(*rc),
                ev.ovr_delta,
                ev.new_confidence,
                false,
            );
            let _ = up_p.execute(rusqlite::params![
                ev.new_ovr,
                ev.new_pot,
                ev.new_morale,
                ev.new_confidence,
                new_val,
                ev.ea_player_id,
            ]);
            if ev.ovr_delta != 0 {
                total_ovr_changed += 1;
                ea_batch.push(serde_json::json!({
                    "playerid": ev.ea_player_id,
                    "ovr": ev.new_ovr,
                    "pot": ev.new_pot,
                    "morale": if ev.ea_team_id == user_tid { Some(ev.new_morale) } else { None },
                }));
            } else if ev.ea_team_id == user_tid && (ev.new_morale - inp.current_morale).abs() >= 4 {
                ea_batch.push(serde_json::json!({
                    "playerid": ev.ea_player_id,
                    "ovr": ev.new_ovr,
                    "pot": ev.new_pot,
                    "morale": ev.new_morale,
                }));
            }
            if ev.is_breakout_star {
                breakout_stars.push(ev.clone());
            }
            if ev.ea_team_id == user_tid {
                user_evals.push(ev.clone());
                user_inputs.push(inp.clone());
            }
            all_evals.push(ev);
        }
    }

    let unrest_alerts =
        crate::engine::squad_dynamics::evaluate_squad_unrest(&user_evals, &user_inputs, None);
    for alert in &unrest_alerts {
        let state_str = match alert.kind {
            crate::engine::squad_dynamics::UnrestKind::Rebellion => "rebellion",
            crate::engine::squad_dynamics::UnrestKind::ExitTemptation => "exit_wish",
            crate::engine::squad_dynamics::UnrestKind::TalkRequest => "talk_requested",
        };
        let _ = tx.execute(
            "UPDATE players SET unrest_state = ?1 WHERE ea_player_id = ?2",
            rusqlite::params![state_str, alert.ea_player_id],
        );
        // Insertar mensaje en el Buzón si no existe uno activo del mismo tipo para este jugador en la temporada
        let exists: i64 = tx
            .query_row(
                "SELECT COUNT(1) FROM inbox_messages
                 WHERE category = 'vestuario' AND ea_player_id = ?1 AND subject = ?2",
                rusqlite::params![alert.ea_player_id, alert.headline],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if exists == 0 {
            let _ = tx.execute(
                "INSERT INTO inbox_messages (
                    sender, role, subject, body, in_game_date, category, is_read,
                    action_type, ea_player_id, payload_json
                 ) VALUES (?1, 'Vestuario', ?2, ?3, ?4, 'vestuario', 0, ?5, ?6, '{}')",
                rusqlite::params![
                    alert.player_name,
                    alert.headline,
                    alert.body,
                    season_label,
                    if alert.demands_transfer { "rebellion" } else { "player_talk" },
                    alert.ea_player_id,
                ],
            );
        }
    }
    tx.commit()?;

    breakout_stars.sort_by(|a, b| b.ovr_delta.cmp(&a.ovr_delta).then_with(|| b.new_ovr.cmp(&a.new_ovr)));
    breakout_stars.truncate(25);
    user_evals.sort_by(|a, b| b.ovr_delta.abs().cmp(&a.ovr_delta.abs()));

    let mut pushed = false;
    if push_to_ea && !ea_batch.is_empty() {
        let bridge_dir = default_bridge_dir();
        let _ = bridge::write_command(
            &bridge_dir,
            "apply_ovr_batch",
            serde_json::json!({ "updates": ea_batch }),
        );
        pushed = true;
    }

    Ok(GlobalDynamicOvrSummary {
        total_evaluated: all_evals.len(),
        total_ovr_changed,
        breakout_stars,
        user_squad_changes: user_evals,
        unrest_alerts,
        pushed_to_ea: pushed,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct SeasonEconomyExecutionResult {
    pub club_reports: Vec<crate::engine::economy::ClubFinancialReport>,
    pub user_club_report: Option<crate::engine::economy::ClubFinancialReport>,
    pub ai_transfers: Vec<crate::engine::economy::PlannedAiTransfer>,
    pub pushed_to_ea: bool,
}

#[tauri::command]
pub fn evaluate_and_apply_season_economy(
    state: State<'_, AppState>,
    season_label: String,
    execute_ai_market: bool,
    push_to_ea: bool,
) -> Result<SeasonEconomyExecutionResult, AppError> {
    validate_season_label(&season_label)?;
    let mut guard = lock_db(&state)?;
    let conn = guard.as_mut().ok_or(AppError::NoCareerOpen)?;

    let user_tid = resolve_user_team_id_in_db(conn, &season_label).unwrap_or(0);
    let cur_year: i64 = season_label
        .split('/')
        .next()
        .and_then(|y| y.parse().ok())
        .unwrap_or(2025);

    // Leer posiciones actuales y participantes europeos desde live_standings_cache
    let mut league_pos_map: std::collections::HashMap<i64, (i64, i64)> = std::collections::HashMap::new();
    let mut ucl_teams: std::collections::HashSet<i64> = std::collections::HashSet::new();
    let mut uel_teams: std::collections::HashSet<i64> = std::collections::HashSet::new();
    let mut uecl_teams: std::collections::HashSet<i64> = std::collections::HashSet::new();

    if let Ok(mut q) = conn.prepare(
        "SELECT league_id, payload_json FROM live_standings_cache WHERE season_label = ?1",
    ) {
        if let Ok(rows) = q.query_map([&season_label], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))) {
            for (lid, raw) in rows.flatten() {
                let Ok(lg) = serde_json::from_str::<bridge::LiveLeagueStanding>(&raw) else {
                    continue;
                };
                match lid {
                    223 => {
                        for t in &lg.teams {
                            ucl_teams.insert(t.team_id);
                        }
                    }
                    224 => {
                        for t in &lg.teams {
                            uel_teams.insert(t.team_id);
                        }
                    }
                    226 => {
                        for t in &lg.teams {
                            uecl_teams.insert(t.team_id);
                        }
                    }
                    90055 | 90056 | 90226 | 208 | 225 => {}
                    _ if !lg.is_women && lg.teams.len() >= 10 => {
                        let total = lg.teams.len() as i64;
                        for t in &lg.teams {
                            league_pos_map.insert(t.team_id, (t.pos.max(1), total));
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    // Balance neto de traspasos en la temporada por club
    let mut net_sales_map: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
    if let Ok(mut tq) = conn.prepare(
        "SELECT COALESCE(from_team_id, 0), COALESCE(to_team_id, 0), COALESCE(fee, 0)
         FROM club_transfer_history
         WHERE season_label = ?1 AND fee > 0",
    ) {
        if let Ok(rows) = tq.query_map([&season_label], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
        }) {
            for (from_id, to_id, fee) in rows.flatten() {
                if from_id > 0 {
                    *net_sales_map.entry(from_id).or_insert(0) += fee;
                }
                if to_id > 0 {
                    *net_sales_map.entry(to_id).or_insert(0) -= fee;
                }
            }
        }
    }

    // Masa salarial anual por club
    let mut wage_bill_map: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
    if let Ok(mut wq) = conn.prepare(
        "SELECT t.ea_team_id, COALESCE(SUM(p.wage), 0) * 52
         FROM teams t
         LEFT JOIN players p ON p.team_id = t.id AND p.is_retired = 0
         WHERE t.ea_team_id IS NOT NULL AND t.gender = 0 AND COALESCE(t.is_national_team, 0) = 0
         GROUP BY t.ea_team_id",
    ) {
        if let Ok(rows) = wq.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))) {
            for (tid, wb) in rows.flatten() {
                wage_bill_map.insert(tid, wb);
            }
        }
    }

    let clubs_raw: Vec<(i64, i64, String, i64, i64, i64)> = {
        let mut cq = conn.prepare(
            "SELECT id, ea_team_id, name, ovr, reputation, budget
             FROM teams
             WHERE ea_team_id > 0 AND gender = 0 AND COALESCE(is_national_team, 0) = 0",
        )?;
        let rows = cq.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?;
        rows.flatten().collect()
    };

    let mut reports = Vec::new();
    let mut user_report = None;
    let mut ai_clubs = Vec::new();
    let mut db_id_by_ea_tid: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();

    let tx = conn.transaction()?;
    {
        let mut up_t = tx.prepare("UPDATE teams SET budget = ?1 WHERE ea_team_id = ?2")?;
        let mut up_l = tx.prepare(
            "INSERT INTO club_finance_ledger (
                season_label, ea_team_id, team_name, club_tier, outcome,
                league_pos, qualified_europe, prev_budget, delta_budget, new_budget, must_sell, summary, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, datetime('now'))
             ON CONFLICT(season_label, ea_team_id) DO UPDATE SET
                club_tier = excluded.club_tier,
                outcome = excluded.outcome,
                league_pos = excluded.league_pos,
                qualified_europe = excluded.qualified_europe,
                prev_budget = excluded.prev_budget,
                delta_budget = excluded.delta_budget,
                new_budget = excluded.new_budget,
                must_sell = excluded.must_sell,
                summary = excluded.summary,
                updated_at = datetime('now')",
        )?;

        for (db_id, ea_tid, name, ovr, rep, cur_budget) in &clubs_raw {
            db_id_by_ea_tid.insert(*ea_tid, *db_id);
            let Some(&(pos, total_teams)) = league_pos_map.get(ea_tid) else {
                continue;
            };
            let tier = crate::engine::economy::ClubTier::from_club(*ovr, *rep);
            let start_budget = if *cur_budget > 0 {
                *cur_budget
            } else {
                tier.sustainable_budget()
            };
            let played_euro = ucl_teams.contains(ea_tid)
                || uel_teams.contains(ea_tid)
                || uecl_teams.contains(ea_tid);
            let qual_euro = if pos <= 4 {
                crate::engine::economy::EuropeanQualification::ChampionsLeague
            } else if pos <= 6 {
                crate::engine::economy::EuropeanQualification::EuropaLeague
            } else if pos == 7 {
                crate::engine::economy::EuropeanQualification::ConferenceLeague
            } else {
                crate::engine::economy::EuropeanQualification::None
            };
            let fin_rep = crate::engine::economy::evaluate_club_season_finances(
                &crate::engine::economy::ClubFinancialInput {
                    ea_team_id: *ea_tid,
                    team_name: name.clone(),
                    team_ovr: *ovr,
                    reputation: *rep,
                    current_budget: start_budget,
                    annual_wage_bill: wage_bill_map.get(ea_tid).copied().unwrap_or(0),
                    league_pos: pos,
                    total_league_teams: total_teams,
                    won_major_trophy: pos == 1,
                    qualified_europe: qual_euro,
                    played_europe_this_year: played_euro,
                    net_transfer_balance: net_sales_map.get(ea_tid).copied().unwrap_or(0),
                },
            );
            let _ = up_t.execute(rusqlite::params![fin_rep.new_budget, ea_tid]);
            let _ = up_l.execute(rusqlite::params![
                season_label,
                ea_tid,
                name,
                fin_rep.tier_label,
                fin_rep.outcome_label,
                pos,
                qual_euro.code(),
                fin_rep.prev_budget,
                fin_rep.delta_budget,
                fin_rep.new_budget,
                if fin_rep.must_sell { 1 } else { 0 },
                fin_rep.summary,
            ]);
            ai_clubs.push(crate::engine::economy::AiMarketClub {
                ea_team_id: *ea_tid,
                name: name.clone(),
                ovr: *ovr,
                reputation: *rep,
                budget: fin_rep.new_budget,
                must_sell: fin_rep.must_sell,
                is_user_team: *ea_tid == user_tid,
            });
            if *ea_tid == user_tid {
                user_report = Some(fin_rep.clone());
            }
            reports.push(fin_rep);
        }
    }

    let mut planned_deals = Vec::new();
    if execute_ai_market && !ai_clubs.is_empty() {
        // Detectar goleadores revelación de media tabla esta temporada
        let mut breakout_pids: std::collections::HashSet<i64> = std::collections::HashSet::new();
        if let Ok(mut bq) = tx.prepare(
            "SELECT h.ea_player_id
             FROM player_season_history h
             JOIN teams t ON t.ea_team_id = h.ea_team_id
             WHERE h.season_label = ?1 AND COALESCE(t.ovr, 75) <= 80 AND (h.goals + h.assists) >= 14",
        ) {
            if let Ok(rows) = bq.query_map([&season_label], |r| r.get::<_, i64>(0)) {
                breakout_pids.extend(rows.flatten());
            }
        }

        let mut market_players = Vec::new();
        {
            let mut mp_q = tx.prepare(
                "SELECT p.ea_player_id, p.full_name, t.ea_team_id, t.name, p.position,
                        p.birth_date, p.ovr, p.pot, p.market_value, p.wage
                 FROM players p
                 JOIN teams t ON t.id = p.team_id
                 WHERE p.is_retired = 0 AND p.gender = 0 AND p.ea_player_id > 0
                   AND t.ea_team_id > 0 AND COALESCE(t.is_national_team, 0) = 0
                   AND p.ovr >= 73",
            )?;
            let rows = mp_q.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, i64>(8)?,
                    r.get::<_, i64>(9)?,
                ))
            })?;
            for (pid, pname, tid, tname, pos, bdate, ovr, pot, mv, wage) in rows.flatten() {
                let byear: i64 = bdate
                    .split(&['-', '/'][..])
                    .find_map(|part| part.parse::<i64>().ok().filter(|y| *y >= 1970 && *y <= 2100))
                    .unwrap_or(cur_year - 25);
                let age = (cur_year - byear).clamp(16, 45);
                let pgrp = match pos.as_str() {
                    "POR" => "GK",
                    "DFC" | "LD" | "LI" | "CAD" | "CAI" => "DEF",
                    "MCD" | "MC" | "MCO" | "MD" | "MI" => "MID",
                    _ => "ATT",
                }
                .to_string();
                let val = if mv > 0 {
                    mv
                } else {
                    crate::engine::valuation::estimate_market_value(ovr, pot, Some(age), false)
                };
                market_players.push(crate::engine::economy::AiMarketPlayer {
                    ea_player_id: pid,
                    name: pname,
                    ea_team_id: tid,
                    team_name: tname,
                    position_group: pgrp,
                    position: pos,
                    age,
                    ovr,
                    pot,
                    market_value: val,
                    wage,
                    is_breakout_star: breakout_pids.contains(&pid),
                    is_loaned: false,
                });
            }
        }

        planned_deals = crate::engine::economy::plan_smart_ai_transfers(&ai_clubs, &market_players, 14);
        let date_str = format!("1/7/{}", cur_year + 1);
        for d in &planned_deals {
            if let Some(&to_db_id) = db_id_by_ea_tid.get(&d.to_team_id) {
                let _ = tx.execute(
                    "UPDATE players SET team_id = ?1, wage = ?2 WHERE ea_player_id = ?3",
                    rusqlite::params![to_db_id, d.wage, d.ea_player_id],
                );
            }
            let _ = tx.execute(
                "UPDATE teams SET budget = MAX(0, budget - ?1) WHERE ea_team_id = ?2",
                rusqlite::params![d.fee, d.to_team_id],
            );
            let _ = tx.execute(
                "UPDATE teams SET budget = budget + ?1 WHERE ea_team_id = ?2",
                rusqlite::params![d.fee, d.from_team_id],
            );
            let _ = tx.execute(
                "INSERT OR IGNORE INTO club_transfer_history (
                    season_label, in_game_date, ea_player_id, player_name,
                    from_team_id, from_team_name, to_team_id, to_team_name,
                    fee, wage, transfer_type, notes
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'ai_transfer', ?11)",
                rusqlite::params![
                    season_label,
                    date_str,
                    d.ea_player_id,
                    d.player_name,
                    d.from_team_id,
                    d.from_team_name,
                    d.to_team_id,
                    d.to_team_name,
                    d.fee,
                    d.wage,
                    d.reason,
                ],
            );
        }
    }
    tx.commit()?;

    let mut pushed = false;
    if push_to_ea {
        let bridge_dir = default_bridge_dir();
        if let Some(ref ur) = user_report {
            let _ = bridge::write_command(
                &bridge_dir,
                "set_budget",
                serde_json::json!({ "budget": ur.new_budget }),
            );
            pushed = true;
        }
        if !planned_deals.is_empty() {
            let batch: Vec<_> = planned_deals
                .iter()
                .map(|d| {
                    serde_json::json!({
                        "playerid": d.ea_player_id,
                        "from_team_id": d.from_team_id,
                        "to_team_id": d.to_team_id,
                        "fee": d.fee,
                        "wage": d.wage,
                        "contract_months": d.contract_months,
                    })
                })
                .collect();
            let _ = bridge::write_command(
                &bridge_dir,
                "ai_transfer_batch",
                serde_json::json!({ "transfers": batch }),
            );
            pushed = true;
        }
    }

    reports.sort_by(|a, b| b.new_budget.cmp(&a.new_budget));
    Ok(SeasonEconomyExecutionResult {
        club_reports: reports,
        user_club_report: user_report,
        ai_transfers: planned_deals,
        pushed_to_ea: pushed,
    })
}

#[tauri::command]
pub fn list_club_finance_ledger(
    state: State<'_, AppState>,
    season_label: String,
) -> Result<Vec<crate::engine::economy::ClubFinancialReport>, AppError> {
    validate_season_label(&season_label)?;
    let guard = lock_db(&state)?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    let mut q = conn.prepare(
        "SELECT ea_team_id, team_name, club_tier, outcome, prev_budget, delta_budget, new_budget, must_sell, summary
         FROM club_finance_ledger
         WHERE season_label = ?1
         ORDER BY new_budget DESC",
    )?;
    let rows = q.query_map([&season_label], |r| {
        let tier_lbl: String = r.get(2)?;
        let out_lbl: String = r.get(3)?;
        let tier = match tier_lbl.as_str() {
            "Coloso Mundial" => crate::engine::economy::ClubTier::WorldGiant,
            "Élite Europea" => crate::engine::economy::ClubTier::EuropeanElite,
            "Aspirante Europeo" => crate::engine::economy::ClubTier::EuropeanContender,
            "Media Tabla" => crate::engine::economy::ClubTier::MidTable,
            _ => crate::engine::economy::ClubTier::Modest,
        };
        let outcome = match out_lbl.as_str() {
            "Pérdidas" => crate::engine::economy::FinancialOutcome::Loss,
            "Beneficios" => crate::engine::economy::FinancialOutcome::Profit,
            _ => crate::engine::economy::FinancialOutcome::BreakEven,
        };
        Ok(crate::engine::economy::ClubFinancialReport {
            ea_team_id: r.get(0)?,
            team_name: r.get(1)?,
            tier,
            tier_label: tier_lbl,
            outcome,
            outcome_label: out_lbl,
            prev_budget: r.get(4)?,
            delta_budget: r.get(5)?,
            new_budget: r.get(6)?,
            must_sell: r.get::<_, i64>(7)? != 0,
            summary: r.get(8)?,
        })
    })?;
    Ok(rows.flatten().collect())
}
