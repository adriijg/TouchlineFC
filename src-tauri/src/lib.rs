mod bridge;
mod commands;
mod db;
mod engine;
mod error;

use commands::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .setup(|app| {
            let bridge_dir = commands::default_bridge_dir();
            bridge::start_watcher(app.handle().clone(), bridge_dir);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_default_paths,
            commands::list_careers,
            commands::delete_career,
            commands::create_career,
            commands::open_career,
            commands::get_career_overview,
            commands::list_leagues,
            commands::list_teams,
            commands::list_players,
            commands::list_nationalities,
            commands::get_bridge_status,
            commands::send_bridge_command,
            commands::detect_live_editor,
            commands::install_lua_bridge,
            commands::launch_live_editor,
            commands::get_assets_status,
            commands::import_assets_pack,
            commands::sync_game_renders,
            commands::get_career_rules,
            commands::update_career_rules,
            commands::negotiate_club_offer,
            commands::negotiate_player_contract,
            commands::check_negotiation_cooldown,
            commands::set_negotiation_cooldown,
            commands::record_transfer_in_db,
            commands::get_player_by_ea_id,
            commands::record_renewal_in_db,
            commands::save_standings_snapshot,
            commands::list_standings_seasons,
            commands::get_standings_history,
            commands::list_league_champions,
            commands::add_league_champion,
            commands::delete_league_champion,
            commands::list_inbox_messages,
            commands::simulate_inbox_messages,
            commands::set_inbox_message_status,
            commands::delete_inbox_message,
            commands::negotiate_incoming_transfer,
            commands::negotiate_incoming_loan,
            commands::list_player_promises,
            commands::create_player_promise,
            commands::evaluate_player_promises,
            commands::list_player_injuries,
            commands::evaluate_or_simulate_injuries,
            commands::heal_player_injury,
            commands::rush_player_recovery,
            commands::save_player_season_snapshot,
            commands::save_all_players_season_snapshot,
            commands::get_player_season_history,
            commands::add_transfer_history_entry,
            commands::list_transfer_history,
            commands::sync_live_transfer_history,
        ])
        .run(tauri::generate_context!())
        .expect("error al iniciar Touchline FC");
}
