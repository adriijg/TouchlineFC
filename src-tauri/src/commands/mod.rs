use std::path::PathBuf;
use std::sync::Mutex;
use rusqlite::Connection;
use serde::Serialize;
use tauri::State;

use crate::bridge::{self, AppUserConfig, BridgeCommand, BridgeStatus, LiveEditorInfo};
use crate::db::{
    self,
    importer::{self, ImportSummary},
    queries::{self, CareerOverview, LeagueSummary, PlayerFilter, PlayerRow, TeamSummary},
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
pub fn list_leagues(state: State<'_, AppState>) -> Result<Vec<LeagueSummary>, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    queries::list_leagues(conn)
}

#[tauri::command]
pub fn list_teams(
    state: State<'_, AppState>,
    league_id: Option<i64>,
) -> Result<Vec<TeamSummary>, AppError> {
    let guard = state
        .db
        .lock()
        .map_err(|_| AppError::Message("Error interno de bloqueo de BD".to_string()))?;
    let conn = guard.as_ref().ok_or(AppError::NoCareerOpen)?;
    queries::list_teams(conn, league_id)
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
