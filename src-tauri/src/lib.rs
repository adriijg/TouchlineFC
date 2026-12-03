mod bridge;
mod commands;
mod db;
mod error;

use commands::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .setup(|app| {
            let bridge_dir = commands::default_bridge_dir();
            bridge::start_watcher(app.handle().clone(), bridge_dir);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_default_paths,
            commands::list_careers,
            commands::create_career,
            commands::open_career,
            commands::get_career_overview,
            commands::list_leagues,
            commands::list_teams,
            commands::list_players,
            commands::get_bridge_status,
            commands::send_bridge_command,
            commands::detect_live_editor,
            commands::install_lua_bridge,
            commands::launch_live_editor,
        ])
        .run(tauri::generate_context!())
        .expect("error al iniciar Touchline FC");
}
