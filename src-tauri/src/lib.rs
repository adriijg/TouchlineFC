mod bridge;
mod commands;
mod db;
mod engine;
mod error;
pub mod logger;

use commands::AppState;
use tauri::Manager;

#[cfg(target_os = "windows")]
fn start_f7_hotkey_listener(handle: tauri::AppHandle) {
    #[repr(C)]
    struct Msg {
        hwnd: isize,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        pt_x: i32,
        pt_y: i32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn RegisterHotKey(hwnd: isize, id: i32, fs_modifiers: u32, vk: u32) -> i32;
        fn GetMessageW(lp_msg: *mut Msg, hwnd: isize, min: u32, max: u32) -> i32;
    }

    std::thread::spawn(move || {
        const MOD_NOREPEAT: u32 = 0x4000;
        const VK_F7: u32 = 0x76;
        const WM_HOTKEY: u32 = 0x0312;
        unsafe {
            if RegisterHotKey(0, 1, MOD_NOREPEAT, VK_F7) == 0 {
                return;
            }
            let mut msg = std::mem::zeroed::<Msg>();
            while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                if msg.message == WM_HOTKEY && msg.wparam == 1 {
                    if let Some(win) = handle.get_webview_window("main") {
                        let is_min = win.is_minimized().unwrap_or(false);
                        let is_focused = win.is_focused().unwrap_or(false);
                        if is_min || !is_focused {
                            let _ = win.unminimize();
                            let _ = win.show();
                            let _ = win.set_focus();
                        } else {
                            let _ = win.minimize();
                        }
                    }
                }
            }
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    bridge::spike1_http::start_server();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .setup(|app| {
            logger::info("app", format!("Touchline FC iniciado — log: {}", logger::log_file_path().display()));
            let bridge_dir = commands::default_bridge_dir();
            bridge::start_watcher(app.handle().clone(), bridge_dir);
            let http_handle = app.handle().clone();
            bridge::spike1_http::register_calendar_sync_handler(move |payload| {
                commands::apply_http_calendar_sync(&http_handle, payload);
            });
            #[cfg(target_os = "windows")]
            start_f7_hotkey_listener(app.handle().clone());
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
            commands::list_nationality_options,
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
            commands::get_career_pref,
            commands::set_career_pref,
            commands::negotiate_club_offer,
            commands::negotiate_player_contract,
            commands::check_negotiation_cooldown,
            commands::set_negotiation_cooldown,
            commands::record_transfer_in_db,
            commands::get_player_by_ea_id,
            commands::update_player_in_db,
            commands::record_renewal_in_db,
            commands::save_standings_snapshot,
            commands::list_standings_seasons,
            commands::get_standings_history,
            commands::list_league_champions,
            commands::add_league_champion,
            commands::delete_league_champion,
            commands::list_inbox_messages,
            commands::simulate_inbox_messages,
            commands::is_team_national,
            commands::set_inbox_message_status,
            commands::delete_inbox_message,
            commands::negotiate_incoming_transfer,
            commands::negotiate_incoming_loan,
            commands::list_player_promises,
            commands::create_player_promise,
            commands::evaluate_player_promises,
            commands::list_player_injuries,
            commands::get_squad_medical_profiles,
            commands::mark_injuries_fitness_restored,
            commands::evaluate_or_simulate_injuries,
            commands::heal_player_injury,
            commands::infiltrate_player_injury,
            commands::rush_player_recovery,
            commands::save_player_season_snapshot,
            commands::save_all_players_season_snapshot,
            commands::list_prior_club_season_stats,
            commands::sync_live_world_to_db,
            commands::update_player_jerseys_in_db,
            commands::list_player_movements,
            commands::get_player_season_history,
            commands::get_player_competition_stats,
            commands::add_transfer_history_entry,
            commands::list_transfer_history,
            commands::sync_live_transfer_history,
            commands::schedule_pending_transfer,
            commands::list_pending_transfers,
            commands::cancel_pending_transfer,
            commands::process_due_pending_transfers,
            commands::sync_played_matches_from_state,
            commands::sync_career_fixtures_cache,
            commands::update_calendar_fixture,
            commands::add_manual_calendar_fixture,
            commands::sync_live_standings_cache,
            commands::record_match_result_payload,
            commands::list_played_matches,
            commands::get_player_match_minutes_history,
            commands::talk_to_player,
            commands::convince_player_to_stay,
            commands::start_player_conversation,
            commands::reply_player_conversation,
            commands::list_talk_deltas,
            commands::list_news,
            commands::mark_news_read,
            commands::generate_news_backfill,
            commands::sync_player_awards_cache,
            commands::archive_season,
            commands::list_season_archive,
            commands::generate_sanction_alerts,
            commands::simulate_other_league_stats,
            commands::preview_performance_ovr,
            commands::apply_dynamic_ovr_updates,
            commands::start_press_conference,
            commands::reply_press_conference,
            commands::list_press_deltas,
            commands::list_scouts,
            commands::create_scout,
            commands::update_scout_assignment,
            commands::delete_scout,
            commands::run_scout_assignment,
            commands::list_scout_reports,
            commands::set_scout_report_status,
            commands::list_academy_players,
            commands::generate_academy_intake,
            commands::evaluate_academy_progress,
            commands::release_academy_player,
            commands::mark_academy_promoted,
            commands::list_academy_events,
            commands::list_academy_missions,
            commands::start_academy_mission,
            commands::tick_academy_missions,
            commands::recruit_academy_prospect,
            commands::set_academy_training_focus,
            commands::sync_team_sheets_cache,
            commands::get_app_logs,
            commands::list_player_lua_kit_overrides,
            commands::save_player_lua_kit_override,
            commands::delete_player_lua_kit_override,
            commands::launch_fifa_mod_manager,
            commands::open_external_url,
            commands::inspect_fifamod_file,
            commands::build_touchline_fifamod,
            commands::export_kit_minikit,
            commands::list_saved_minikits,
            commands::import_kit_zip_for_slot,
            commands::list_club_kit_slots,
            commands::clear_club_kit_slot,
            commands::build_club_fifamod_from_slots,
            commands::get_engine_mod_config,
            commands::save_and_resolve_engine_mod,
            commands::get_career_rules_mod_status,
            commands::install_career_rules_mod_cmd,
            commands::uninstall_career_rules_mod_cmd,
            commands::run_global_dynamic_ovr_and_unrest,
            commands::evaluate_and_apply_season_economy,
            commands::list_club_finance_ledger,
        ])
        .run(tauri::generate_context!())
        .expect("error al iniciar Touchline FC");
}
