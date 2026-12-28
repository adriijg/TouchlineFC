pub mod importer;
pub mod queries;

use std::path::Path;
use rusqlite::Connection;
use crate::error::AppError;

/// Abre una conexión SQLite activando modo WAL (lecturas concurrentes rápidas) y claves foráneas.
pub fn open_connection(db_path: &Path) -> Result<Connection, AppError> {
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(db_path)?;
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        PRAGMA foreign_keys = ON;
        PRAGMA busy_timeout = 5000;
        ",
    )?;
    // Integridad al abrir: si la BD está corrupta, mejor saberlo aquí que
    // fallar a mitad de un sync.
    let integrity: String = conn
        .query_row("PRAGMA quick_check(1)", [], |r| r.get(0))
        .unwrap_or_else(|_| "error".to_string());
    if integrity != "ok" {
        return Err(AppError::Message(format!(
            "La base de datos de la carrera no supera la comprobación de integridad: {integrity}"
        )));
    }
    Ok(conn)
}

/// Ejecuta las migraciones iniciales de forma idempotente (`CREATE TABLE IF NOT EXISTS`).
pub fn run_migrations(conn: &Connection) -> Result<(), AppError> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS meta (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS leagues (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ea_league_id INTEGER UNIQUE,
            name TEXT NOT NULL,
            country TEXT NOT NULL DEFAULT '',
            tier INTEGER NOT NULL DEFAULT 1,
            reputation INTEGER NOT NULL DEFAULT 50,
            gender INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS teams (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ea_team_id INTEGER UNIQUE,
            league_id INTEGER REFERENCES leagues(id),
            name TEXT NOT NULL,
            budget INTEGER NOT NULL DEFAULT 0,
            wage_budget INTEGER NOT NULL DEFAULT 0,
            reputation INTEGER NOT NULL DEFAULT 50,
            ovr INTEGER NOT NULL DEFAULT 70,
            gender INTEGER NOT NULL DEFAULT 0,
            stadium_name TEXT NOT NULL DEFAULT '',
            is_national_team INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS players (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ea_player_id INTEGER UNIQUE,
            team_id INTEGER REFERENCES teams(id),
            first_name TEXT NOT NULL DEFAULT '',
            last_name TEXT NOT NULL DEFAULT '',
            full_name TEXT NOT NULL,
            birth_date TEXT NOT NULL DEFAULT '',
            nationality_id INTEGER,
            nationality TEXT NOT NULL DEFAULT '',
            position_id INTEGER NOT NULL DEFAULT 0,
            position TEXT NOT NULL DEFAULT '',
            secondary_positions TEXT NOT NULL DEFAULT '',
            jersey_number INTEGER,
            ovr INTEGER NOT NULL DEFAULT 50,
            pot INTEGER NOT NULL DEFAULT 50,
            pace INTEGER NOT NULL DEFAULT 50,
            skill_moves INTEGER NOT NULL DEFAULT 1,
            weak_foot INTEGER NOT NULL DEFAULT 1,
            preferred_foot INTEGER NOT NULL DEFAULT 1,
            height INTEGER NOT NULL DEFAULT 175,
            weight INTEGER NOT NULL DEFAULT 70,
            gender INTEGER NOT NULL DEFAULT 0,
            attributes_json TEXT NOT NULL DEFAULT '{}',
            stamina_fatigue REAL NOT NULL DEFAULT 0.0,
            morale INTEGER NOT NULL DEFAULT 75,
            market_value INTEGER NOT NULL DEFAULT 0,
            wage INTEGER NOT NULL DEFAULT 0,
            contract_until INTEGER NOT NULL DEFAULT 2026,
            is_retired INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS seasons (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            year_start INTEGER NOT NULL,
            year_end INTEGER NOT NULL,
            is_current INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS matches (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            season_id INTEGER NOT NULL REFERENCES seasons(id),
            league_id INTEGER REFERENCES leagues(id),
            matchday INTEGER NOT NULL DEFAULT 1,
            date TEXT NOT NULL DEFAULT '',
            home_team_id INTEGER NOT NULL REFERENCES teams(id),
            away_team_id INTEGER NOT NULL REFERENCES teams(id),
            home_goals INTEGER,
            away_goals INTEGER,
            is_played INTEGER NOT NULL DEFAULT 0,
            is_user_match INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS player_match_stats (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            match_id INTEGER NOT NULL REFERENCES matches(id),
            player_id INTEGER NOT NULL REFERENCES players(id),
            team_id INTEGER NOT NULL REFERENCES teams(id),
            minutes_played INTEGER NOT NULL DEFAULT 0,
            goals INTEGER NOT NULL DEFAULT 0,
            assists INTEGER NOT NULL DEFAULT 0,
            rating REAL NOT NULL DEFAULT 6.0,
            yellow_cards INTEGER NOT NULL DEFAULT 0,
            red_cards INTEGER NOT NULL DEFAULT 0,
            xg REAL NOT NULL DEFAULT 0.0,
            key_passes INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS player_season_stats (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            season_id INTEGER NOT NULL REFERENCES seasons(id),
            player_id INTEGER NOT NULL REFERENCES players(id),
            team_id INTEGER NOT NULL REFERENCES teams(id),
            appearances INTEGER NOT NULL DEFAULT 0,
            minutes_played INTEGER NOT NULL DEFAULT 0,
            goals INTEGER NOT NULL DEFAULT 0,
            assists INTEGER NOT NULL DEFAULT 0,
            avg_rating REAL NOT NULL DEFAULT 0.0,
            yellow_cards INTEGER NOT NULL DEFAULT 0,
            red_cards INTEGER NOT NULL DEFAULT 0,
            UNIQUE(season_id, player_id, team_id)
        );

        CREATE TABLE IF NOT EXISTS transfer_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            season_id INTEGER NOT NULL REFERENCES seasons(id),
            date TEXT NOT NULL DEFAULT '',
            player_id INTEGER NOT NULL REFERENCES players(id),
            from_team_id INTEGER REFERENCES teams(id),
            to_team_id INTEGER REFERENCES teams(id),
            fee INTEGER NOT NULL DEFAULT 0,
            transfer_type TEXT NOT NULL DEFAULT 'transfer'
        );

        CREATE TABLE IF NOT EXISTS career_rules (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            salary_cap_enabled INTEGER NOT NULL DEFAULT 1,
            dynamic_difficulty_enabled INTEGER NOT NULL DEFAULT 1,
            realism_preset TEXT NOT NULL DEFAULT 'simulador',
            fatigue_multiplier REAL NOT NULL DEFAULT 1.0,
            growth_multiplier REAL NOT NULL DEFAULT 1.0
        );

        CREATE TABLE IF NOT EXISTS negotiation_cooldowns (
            player_id INTEGER PRIMARY KEY,
            blocked_until_day INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS league_standings_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            season_label TEXT NOT NULL,
            ea_league_id INTEGER NOT NULL,
            league_name TEXT NOT NULL,
            is_women INTEGER NOT NULL DEFAULT 0,
            ea_team_id INTEGER NOT NULL,
            team_name TEXT NOT NULL,
            pos INTEGER NOT NULL,
            played INTEGER NOT NULL,
            won INTEGER NOT NULL,
            drawn INTEGER NOT NULL,
            lost INTEGER NOT NULL,
            gf INTEGER NOT NULL,
            ga INTEGER NOT NULL,
            gd INTEGER NOT NULL,
            pts INTEGER NOT NULL,
            saved_at TEXT NOT NULL DEFAULT (datetime('now')),
            UNIQUE(season_label, ea_league_id, ea_team_id)
        );

        CREATE INDEX IF NOT EXISTS idx_lsh_season ON league_standings_history(season_label, ea_league_id);

        CREATE TABLE IF NOT EXISTS inbox_messages (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            created_at TEXT NOT NULL DEFAULT (datetime('now')),
            in_game_date TEXT NOT NULL DEFAULT '',
            category TEXT NOT NULL,
            sender_name TEXT NOT NULL,
            sender_team_id INTEGER,
            ea_player_id INTEGER,
            player_name TEXT,
            subject TEXT NOT NULL,
            body TEXT NOT NULL,
            payload_json TEXT NOT NULL DEFAULT '{}',
            status TEXT NOT NULL DEFAULT 'unread',
            requires_action INTEGER NOT NULL DEFAULT 0
        );

        CREATE INDEX IF NOT EXISTS idx_inbox_status ON inbox_messages(status, id DESC);

        CREATE TABLE IF NOT EXISTS player_promises (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ea_player_id INTEGER NOT NULL,
            player_name TEXT NOT NULL,
            promise_type TEXT NOT NULL,
            baseline_minutes INTEGER NOT NULL DEFAULT 0,
            baseline_matches INTEGER NOT NULL DEFAULT 0,
            target_delta_minutes INTEGER NOT NULL DEFAULT 180,
            created_date TEXT NOT NULL DEFAULT '',
            deadline_date TEXT NOT NULL DEFAULT '',
            status TEXT NOT NULL DEFAULT 'active',
            resolved_date TEXT NOT NULL DEFAULT ''
        );

        CREATE INDEX IF NOT EXISTS idx_promises_player ON player_promises(ea_player_id, status);

        CREATE TABLE IF NOT EXISTS player_injuries (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ea_player_id INTEGER NOT NULL,
            player_name TEXT NOT NULL,
            injury_name TEXT NOT NULL,
            severity TEXT NOT NULL,
            cause TEXT NOT NULL DEFAULT 'Sobrecarga competitiva',
            start_date TEXT NOT NULL,
            expected_return_date TEXT NOT NULL,
            duration_days INTEGER NOT NULL,
            status TEXT NOT NULL DEFAULT 'active',
            resolved_date TEXT NOT NULL DEFAULT '',
            injury_zone TEXT NOT NULL DEFAULT 'other',
            fitness_impact INTEGER NOT NULL DEFAULT 5,
            fitness_restored INTEGER NOT NULL DEFAULT 0,
            is_infiltrated INTEGER NOT NULL DEFAULT 0,
            infiltrated_on_date TEXT NOT NULL DEFAULT ''
        );

        CREATE INDEX IF NOT EXISTS idx_injuries_player ON player_injuries(ea_player_id, status);

        CREATE TABLE IF NOT EXISTS player_season_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            season_label TEXT NOT NULL,
            ea_player_id INTEGER NOT NULL,
            player_name TEXT NOT NULL,
            ea_team_id INTEGER NOT NULL DEFAULT 0,
            team_name TEXT NOT NULL DEFAULT '',
            ovr INTEGER NOT NULL DEFAULT 0,
            apps INTEGER NOT NULL DEFAULT 0,
            minutes_played INTEGER NOT NULL DEFAULT 0,
            goals INTEGER NOT NULL DEFAULT 0,
            assists INTEGER NOT NULL DEFAULT 0,
            xg REAL NOT NULL DEFAULT 0.0,
            avg_rating REAL NOT NULL DEFAULT 0.0,
            yellow_cards INTEGER NOT NULL DEFAULT 0,
            red_cards INTEGER NOT NULL DEFAULT 0,
            clean_sheets INTEGER NOT NULL DEFAULT 0,
            saved_at TEXT NOT NULL DEFAULT (datetime('now')),
            UNIQUE(season_label, ea_player_id, ea_team_id)
        );

        CREATE INDEX IF NOT EXISTS idx_psh_player ON player_season_history(ea_player_id, season_label DESC);

        CREATE TABLE IF NOT EXISTS player_competition_stats (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            season_label TEXT NOT NULL,
            ea_player_id INTEGER NOT NULL,
            player_name TEXT NOT NULL,
            ea_team_id INTEGER NOT NULL DEFAULT 0,
            team_name TEXT NOT NULL DEFAULT '',
            ea_league_id INTEGER NOT NULL,
            league_name TEXT NOT NULL DEFAULT '',
            apps INTEGER NOT NULL DEFAULT 0,
            minutes_played INTEGER NOT NULL DEFAULT 0,
            goals INTEGER NOT NULL DEFAULT 0,
            assists INTEGER NOT NULL DEFAULT 0,
            xg REAL NOT NULL DEFAULT 0.0,
            avg_rating REAL NOT NULL DEFAULT 0.0,
            yellow_cards INTEGER NOT NULL DEFAULT 0,
            red_cards INTEGER NOT NULL DEFAULT 0,
            clean_sheets INTEGER NOT NULL DEFAULT 0,
            saved_at TEXT NOT NULL DEFAULT (datetime('now')),
            UNIQUE(season_label, ea_player_id, ea_team_id, ea_league_id)
        );

        CREATE INDEX IF NOT EXISTS idx_pcs_player ON player_competition_stats(ea_player_id, season_label DESC);

        CREATE TABLE IF NOT EXISTS club_transfer_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            season_label TEXT NOT NULL,
            in_game_date TEXT NOT NULL DEFAULT '',
            ea_player_id INTEGER NOT NULL,
            player_name TEXT NOT NULL,
            from_team_id INTEGER,
            from_team_name TEXT NOT NULL DEFAULT '',
            to_team_id INTEGER,
            to_team_name TEXT NOT NULL DEFAULT '',
            fee INTEGER NOT NULL DEFAULT 0,
            wage INTEGER NOT NULL DEFAULT 0,
            transfer_type TEXT NOT NULL DEFAULT 'signing',
            notes TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL DEFAULT (datetime('now'))
        );

        CREATE INDEX IF NOT EXISTS idx_cth_season ON club_transfer_history(season_label, id DESC);

        CREATE TABLE IF NOT EXISTS player_movements (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            season_label TEXT NOT NULL,
            in_game_date TEXT NOT NULL DEFAULT '',
            ea_player_id INTEGER NOT NULL,
            player_name TEXT NOT NULL,
            from_team_id INTEGER,
            from_team_name TEXT NOT NULL DEFAULT '',
            to_team_id INTEGER,
            to_team_name TEXT NOT NULL DEFAULT '',
            fee INTEGER NOT NULL DEFAULT 0,
            wage INTEGER NOT NULL DEFAULT 0,
            contract_years INTEGER NOT NULL DEFAULT 0,
            loan_months INTEGER NOT NULL DEFAULT 0,
            buy_option_type TEXT NOT NULL DEFAULT 'none',
            buy_option_fee INTEGER NOT NULL DEFAULT 0,
            sell_on_pct INTEGER NOT NULL DEFAULT 0,
            movement_type TEXT NOT NULL DEFAULT 'transfer',
            notes TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL DEFAULT (datetime('now'))
        );

        CREATE INDEX IF NOT EXISTS idx_pm_player ON player_movements(ea_player_id, id DESC);

        CREATE TABLE IF NOT EXISTS player_match_minutes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            season_label TEXT NOT NULL,
            ea_player_id INTEGER NOT NULL,
            match_date_int INTEGER NOT NULL,
            minsplayed INTEGER NOT NULL DEFAULT 0,
            rating REAL,
            position_id INTEGER,
            UNIQUE(season_label, ea_player_id, match_date_int)
        );

        CREATE INDEX IF NOT EXISTS idx_pmm_season_player ON player_match_minutes(season_label, ea_player_id);

        CREATE TABLE IF NOT EXISTS played_matches (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            season_label TEXT NOT NULL,
            match_date_int INTEGER NOT NULL,
            match_date TEXT NOT NULL,
            comp_id INTEGER NOT NULL DEFAULT 0,
            comp_name TEXT NOT NULL DEFAULT '',
            user_team_name TEXT NOT NULL DEFAULT '',
            home_team_name TEXT NOT NULL DEFAULT '',
            away_team_name TEXT NOT NULL DEFAULT '',
            user_goals INTEGER,
            opp_goals INTEGER,
            is_home INTEGER,
            source TEXT NOT NULL DEFAULT 'snapshot_diff',
            created_at TEXT NOT NULL DEFAULT (datetime('now')),
            UNIQUE(season_label, match_date_int, comp_id)
        );

        CREATE INDEX IF NOT EXISTS idx_played_matches_season_date ON played_matches(season_label, match_date_int DESC);

        CREATE TABLE IF NOT EXISTS career_fixtures_cache (
            season_label TEXT NOT NULL,
            date_int INTEGER NOT NULL,
            home_team_id INTEGER NOT NULL,
            away_team_id INTEGER NOT NULL,
            day INTEGER NOT NULL,
            month INTEGER NOT NULL,
            year INTEGER NOT NULL,
            match_time TEXT,
            home_name TEXT NOT NULL,
            away_name TEXT NOT NULL,
            comp_name TEXT NOT NULL,
            is_home INTEGER NOT NULL,
            home_goals INTEGER,
            away_goals INTEGER,
            played INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (season_label, date_int, home_team_id, away_team_id)
        );

        CREATE TABLE IF NOT EXISTS live_standings_cache (
            season_label TEXT NOT NULL,
            league_id INTEGER NOT NULL,
            league_name TEXT NOT NULL,
            payload_json TEXT NOT NULL,
            has_played_data INTEGER NOT NULL DEFAULT 0,
            updated_at TEXT NOT NULL DEFAULT (datetime('now')),
            PRIMARY KEY (season_label, league_id)
        );

        CREATE TABLE IF NOT EXISTS played_match_players (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            match_id INTEGER NOT NULL REFERENCES played_matches(id) ON DELETE CASCADE,
            ea_player_id INTEGER NOT NULL,
            player_name TEXT NOT NULL,
            position_id INTEGER,
            minutes_played INTEGER NOT NULL DEFAULT 0,
            goals INTEGER NOT NULL DEFAULT 0,
            assists INTEGER NOT NULL DEFAULT 0,
            yellow_cards INTEGER NOT NULL DEFAULT 0,
            red_cards INTEGER NOT NULL DEFAULT 0,
            clean_sheets INTEGER NOT NULL DEFAULT 0,
            saves INTEGER NOT NULL DEFAULT 0,
            rating REAL,
            is_motm INTEGER NOT NULL DEFAULT 0,
            team_side TEXT NOT NULL DEFAULT 'user',
            UNIQUE(match_id, ea_player_id)
        );

        CREATE INDEX IF NOT EXISTS idx_pmp_match ON played_match_players(match_id);
        CREATE INDEX IF NOT EXISTS idx_pmp_player ON played_match_players(ea_player_id);

        CREATE TABLE IF NOT EXISTS match_stat_snapshots (
            season_label TEXT NOT NULL,
            ea_player_id INTEGER NOT NULL,
            comp_id INTEGER NOT NULL DEFAULT 0,
            apps INTEGER NOT NULL DEFAULT 0,
            goals INTEGER NOT NULL DEFAULT 0,
            assists INTEGER NOT NULL DEFAULT 0,
            yellow_cards INTEGER NOT NULL DEFAULT 0,
            red_cards INTEGER NOT NULL DEFAULT 0,
            clean_sheets INTEGER NOT NULL DEFAULT 0,
            saves INTEGER NOT NULL DEFAULT 0,
            motm INTEGER NOT NULL DEFAULT 0,
            avg_sum REAL NOT NULL DEFAULT 0,
            goals_conceded INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(season_label, ea_player_id, comp_id)
        );

        CREATE TABLE IF NOT EXISTS pending_transfers (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            season_label TEXT NOT NULL,
            agreed_date TEXT NOT NULL,
            effective_date TEXT NOT NULL,
            effective_date_int INTEGER NOT NULL,
            action TEXT NOT NULL,
            transfer_type TEXT NOT NULL,
            ea_player_id INTEGER NOT NULL,
            db_player_id INTEGER,
            player_name TEXT NOT NULL,
            from_team_id INTEGER,
            from_team_name TEXT NOT NULL DEFAULT '',
            to_team_id INTEGER,
            to_team_name TEXT NOT NULL DEFAULT '',
            fee INTEGER NOT NULL DEFAULT 0,
            signing_bonus INTEGER NOT NULL DEFAULT 0,
            wage INTEGER NOT NULL DEFAULT 0,
            contract_years INTEGER NOT NULL DEFAULT 3,
            release_clause INTEGER NOT NULL DEFAULT -1,
            loan_months INTEGER NOT NULL DEFAULT 0,
            buy_option_type TEXT NOT NULL DEFAULT 'none',
            buy_option_fee INTEGER NOT NULL DEFAULT 0,
            sell_on_pct INTEGER NOT NULL DEFAULT 0,
            notes TEXT NOT NULL DEFAULT '',
            status TEXT NOT NULL DEFAULT 'pending',
            executed_date TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL DEFAULT (datetime('now'))
        );

        CREATE INDEX IF NOT EXISTS idx_pt_status_player ON pending_transfers(status, ea_player_id);

        CREATE TABLE IF NOT EXISTS league_champions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ea_league_id INTEGER NOT NULL,
            season_label TEXT NOT NULL,
            ea_team_id INTEGER NOT NULL,
            team_name TEXT NOT NULL,
            UNIQUE(ea_league_id, season_label)
        );

        CREATE INDEX IF NOT EXISTS idx_teams_league ON teams(league_id);
        CREATE INDEX IF NOT EXISTS idx_players_team ON players(team_id);
        CREATE INDEX IF NOT EXISTS idx_players_ea_id ON players(ea_player_id);
        CREATE INDEX IF NOT EXISTS idx_players_ovr ON players(ovr DESC);
        CREATE INDEX IF NOT EXISTS idx_pms_match ON player_match_stats(match_id);
        CREATE INDEX IF NOT EXISTS idx_pms_player ON player_match_stats(player_id);
        CREATE INDEX IF NOT EXISTS idx_pss_season_player ON player_season_stats(season_id, player_id);

        -- Detalle de acta: posesión/tiros y eventos (gol/asistencia/parada/MVP)
        -- capturados en vivo si el bridge los expone; si no, quedan a NULL.
        CREATE TABLE IF NOT EXISTS match_events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            season_label TEXT NOT NULL,
            match_date_int INTEGER NOT NULL,
            comp_name TEXT NOT NULL DEFAULT '',
            home_team_name TEXT NOT NULL DEFAULT '',
            away_team_name TEXT NOT NULL DEFAULT '',
            minute INTEGER,
            event_type TEXT NOT NULL,
            ea_player_id INTEGER,
            player_name TEXT NOT NULL DEFAULT '',
            team_name TEXT NOT NULL DEFAULT '',
            detail TEXT NOT NULL DEFAULT '',
            UNIQUE(season_label, match_date_int, home_team_name, away_team_name, event_type, minute, ea_player_id)
        );
        CREATE INDEX IF NOT EXISTS idx_match_events_match
            ON match_events(season_label, match_date_int);

        -- Archivo automático de fin de temporada (una fila por temporada/club)
        CREATE TABLE IF NOT EXISTS season_archive (
            season_label TEXT NOT NULL,
            user_team_name TEXT NOT NULL DEFAULT '',
            league_name TEXT NOT NULL DEFAULT '',
            league_pos INTEGER,
            played INTEGER NOT NULL DEFAULT 0,
            won INTEGER NOT NULL DEFAULT 0,
            drawn INTEGER NOT NULL DEFAULT 0,
            lost INTEGER NOT NULL DEFAULT 0,
            gf INTEGER NOT NULL DEFAULT 0,
            ga INTEGER NOT NULL DEFAULT 0,
            pts INTEGER NOT NULL DEFAULT 0,
            trophies TEXT NOT NULL DEFAULT '',
            archived_at TEXT NOT NULL DEFAULT (datetime('now')),
            PRIMARY KEY (season_label, user_team_name)
        );

        -- Registro de conversaciones con jugadores (hablar/motivar/advertir)
        CREATE TABLE IF NOT EXISTS player_talks (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ea_player_id INTEGER NOT NULL,
            player_name TEXT NOT NULL DEFAULT '',
            talk_type TEXT NOT NULL,
            in_game_date TEXT NOT NULL DEFAULT '',
            morale_delta INTEGER NOT NULL DEFAULT 0,
            message TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS idx_player_talks_player ON player_talks(ea_player_id, id DESC);

        -- Noticias estilo FM generadas desde hechos registrados (idempotentes
        -- por dedupe_key; INSERT OR IGNORE).
        CREATE TABLE IF NOT EXISTS news_items (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            dedupe_key TEXT NOT NULL UNIQUE,
            season_label TEXT NOT NULL,
            in_game_date TEXT NOT NULL DEFAULT '',
            date_int INTEGER NOT NULL DEFAULT 0,
            category TEXT NOT NULL,
            importance INTEGER NOT NULL DEFAULT 1,
            source_type TEXT NOT NULL DEFAULT '',
            source_id INTEGER,
            headline TEXT NOT NULL,
            body TEXT NOT NULL DEFAULT '',
            payload_json TEXT NOT NULL DEFAULT '{}',
            ea_player_id INTEGER,
            ea_team_id INTEGER,
            is_read INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS idx_news_season_date ON news_items(season_label, date_int DESC, id DESC);
        CREATE INDEX IF NOT EXISTS idx_news_unread ON news_items(is_read, importance);
        CREATE INDEX IF NOT EXISTS idx_news_category ON news_items(category, date_int DESC);

        -- Rueda de prensa pre/post partido (sexta pasada). Una por partido y
        -- tipo (dedupe_key); estado+transcripción JSON para reanudar sin
        -- reroll; deltas consumidos en Directiva/Afición/Vestuario con
        -- decaimiento, igual que la moral efectiva de las charlas.
        CREATE TABLE IF NOT EXISTS press_conferences (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            dedupe_key TEXT NOT NULL UNIQUE,
            kind TEXT NOT NULL,
            season_label TEXT NOT NULL,
            in_game_date TEXT NOT NULL DEFAULT '',
            match_date_int INTEGER NOT NULL DEFAULT 0,
            comp_name TEXT NOT NULL DEFAULT '',
            opponent_name TEXT NOT NULL DEFAULT '',
            is_home INTEGER NOT NULL DEFAULT 1,
            user_goals INTEGER,
            opp_goals INTEGER,
            outcome TEXT NOT NULL DEFAULT 'in_progress',
            board_delta INTEGER NOT NULL DEFAULT 0,
            fans_delta INTEGER NOT NULL DEFAULT 0,
            squad_delta INTEGER NOT NULL DEFAULT 0,
            headline TEXT NOT NULL DEFAULT '',
            transcript_json TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS idx_press_season ON press_conferences(season_label, match_date_int DESC);

        -- Ojeo con informes (sexta pasada): ojeadores asignables e informes
        -- sobre jugadores reales sincronizados; un informe por
        -- ojeador+jugador+temporada (se actualiza, conserva objetivo).
        CREATE TABLE IF NOT EXISTS scouts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            focus_type TEXT NOT NULL DEFAULT 'any',
            focus_value TEXT NOT NULL DEFAULT '',
            judging_ability INTEGER NOT NULL DEFAULT 10,
            judging_potential INTEGER NOT NULL DEFAULT 10,
            status TEXT NOT NULL DEFAULT 'active',
            created_date TEXT NOT NULL DEFAULT '',
            last_report_date TEXT NOT NULL DEFAULT ''
        );
        CREATE TABLE IF NOT EXISTS scout_reports (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            scout_id INTEGER NOT NULL REFERENCES scouts(id) ON DELETE CASCADE,
            ea_player_id INTEGER NOT NULL,
            player_name TEXT NOT NULL DEFAULT '',
            team_name TEXT NOT NULL DEFAULT '',
            league_name TEXT NOT NULL DEFAULT '',
            position TEXT NOT NULL DEFAULT '',
            age INTEGER,
            ovr INTEGER NOT NULL DEFAULT 0,
            pot INTEGER NOT NULL DEFAULT 0,
            observed_ovr INTEGER NOT NULL DEFAULT 0,
            observed_pot INTEGER NOT NULL DEFAULT 0,
            grade TEXT NOT NULL DEFAULT 'C',
            score INTEGER NOT NULL DEFAULT 0,
            recommendation TEXT NOT NULL DEFAULT '',
            summary TEXT NOT NULL DEFAULT '',
            strengths TEXT NOT NULL DEFAULT '',
            concerns TEXT NOT NULL DEFAULT '',
            est_value INTEGER NOT NULL DEFAULT 0,
            est_wage INTEGER NOT NULL DEFAULT 0,
            contract_until INTEGER NOT NULL DEFAULT 0,
            in_game_date TEXT NOT NULL DEFAULT '',
            season_label TEXT NOT NULL DEFAULT '',
            status TEXT NOT NULL DEFAULT 'new',
            UNIQUE(scout_id, ea_player_id, season_label)
        );
        CREATE INDEX IF NOT EXISTS idx_scout_reports_status ON scout_reports(status, score DESC);
        CREATE INDEX IF NOT EXISTS idx_scout_reports_player ON scout_reports(ea_player_id);

        -- Academia/canteranos (sexta pasada): viven SOLO en Touchline; EA no
        -- permite crear futbolistas desde el bridge. La promoción reutiliza
        -- un jugador existente del juego (agente libre/regen) editándolo vía
        -- transfer_player+edit_player y enlaza su ea_player_id aquí.
        CREATE TABLE IF NOT EXISTS academy_players (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            first_name TEXT NOT NULL DEFAULT '',
            last_name TEXT NOT NULL DEFAULT '',
            full_name TEXT NOT NULL,
            birth_date TEXT NOT NULL DEFAULT '',
            position TEXT NOT NULL DEFAULT '',
            position_id INTEGER NOT NULL DEFAULT 14,
            nationality TEXT NOT NULL DEFAULT '',
            height INTEGER NOT NULL DEFAULT 175,
            weight INTEGER NOT NULL DEFAULT 68,
            preferred_foot INTEGER NOT NULL DEFAULT 1,
            skill_moves INTEGER NOT NULL DEFAULT 2,
            weak_foot INTEGER NOT NULL DEFAULT 3,
            ovr INTEGER NOT NULL DEFAULT 55,
            pot INTEGER NOT NULL DEFAULT 75,
            attributes_json TEXT NOT NULL DEFAULT '{}',
            trait_label TEXT NOT NULL DEFAULT '',
            status TEXT NOT NULL DEFAULT 'academy',
            intake_season TEXT NOT NULL DEFAULT '',
            joined_date TEXT NOT NULL DEFAULT '',
            last_evaluated_date TEXT NOT NULL DEFAULT '',
            ea_player_id INTEGER,
            promoted_date TEXT NOT NULL DEFAULT '',
            coach_grade TEXT NOT NULL DEFAULT 'C',
            coach_recommendation TEXT NOT NULL DEFAULT '',
            progress_note TEXT NOT NULL DEFAULT ''
        );
        CREATE INDEX IF NOT EXISTS idx_academy_status ON academy_players(status, pot DESC);
        CREATE TABLE IF NOT EXISTS academy_events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            academy_player_id INTEGER NOT NULL REFERENCES academy_players(id) ON DELETE CASCADE,
            in_game_date TEXT NOT NULL DEFAULT '',
            event_type TEXT NOT NULL,
            ovr_before INTEGER NOT NULL DEFAULT 0,
            ovr_after INTEGER NOT NULL DEFAULT 0,
            pot INTEGER NOT NULL DEFAULT 0,
            note TEXT NOT NULL DEFAULT ''
        );
        CREATE INDEX IF NOT EXISTS idx_academy_events_player ON academy_events(academy_player_id, id DESC);
        CREATE TABLE IF NOT EXISTS academy_scout_missions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            scout_label TEXT NOT NULL DEFAULT 'Ojeador Juvenil',
            country_name TEXT NOT NULL DEFAULT 'Cualquiera',
            position_focus TEXT NOT NULL DEFAULT 'Cualquiera',
            duration_months INTEGER NOT NULL DEFAULT 3,
            start_date TEXT NOT NULL DEFAULT '',
            next_report_date TEXT NOT NULL DEFAULT '',
            end_date TEXT NOT NULL DEFAULT '',
            reports_done INTEGER NOT NULL DEFAULT 0,
            status TEXT NOT NULL DEFAULT 'active'
        );
        CREATE TABLE IF NOT EXISTS player_awards_cache (
            season_label TEXT NOT NULL,
            ea_player_id INTEGER NOT NULL,
            player_name TEXT NOT NULL,
            team_id INTEGER,
            team_name TEXT NOT NULL DEFAULT '',
            award_type_id INTEGER NOT NULL DEFAULT 0,
            award_count INTEGER NOT NULL DEFAULT 1,
            PRIMARY KEY (season_label, ea_player_id, award_type_id)
        );
        CREATE TABLE IF NOT EXISTS team_sheets_cache (
            ea_team_id INTEGER PRIMARY KEY,
            formation_id INTEGER,
            starters_json TEXT NOT NULL,
            updated_at TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE TABLE IF NOT EXISTS club_finance_ledger (
            season_label TEXT NOT NULL,
            ea_team_id INTEGER NOT NULL,
            team_name TEXT NOT NULL,
            club_tier TEXT NOT NULL,
            outcome TEXT NOT NULL,
            league_pos INTEGER NOT NULL DEFAULT 0,
            qualified_europe TEXT NOT NULL DEFAULT 'none',
            prev_budget INTEGER NOT NULL DEFAULT 0,
            delta_budget INTEGER NOT NULL DEFAULT 0,
            new_budget INTEGER NOT NULL DEFAULT 0,
            must_sell INTEGER NOT NULL DEFAULT 0,
            summary TEXT NOT NULL DEFAULT '',
            updated_at TEXT NOT NULL DEFAULT (datetime('now')),
            PRIMARY KEY (season_label, ea_team_id)
        );
        ",
    )?;

    // Migraciones aditivas idempotentes para carreras .db creadas antes de esta versión
    let _ = conn.execute("ALTER TABLE players ADD COLUMN nationality_id INTEGER", []);
    let _ = conn.execute(
        "ALTER TABLE players ADD COLUMN attributes_json TEXT NOT NULL DEFAULT '{}'",
        [],
    );
    let _ = conn.execute(
        "ALTER TABLE leagues ADD COLUMN gender INTEGER NOT NULL DEFAULT 0",
        [],
    );
    let _ = conn.execute(
        "ALTER TABLE teams ADD COLUMN gender INTEGER NOT NULL DEFAULT 0",
        [],
    );
    let _ = conn.execute(
        "ALTER TABLE players ADD COLUMN gender INTEGER NOT NULL DEFAULT 0",
        [],
    );
    let _ = conn.execute(
        "ALTER TABLE players ADD COLUMN secondary_positions TEXT NOT NULL DEFAULT ''",
        [],
    );
    let _ = conn.execute(
        "ALTER TABLE players ADD COLUMN skill_moves INTEGER NOT NULL DEFAULT 1",
        [],
    );
    let _ = conn.execute(
        "ALTER TABLE players ADD COLUMN weak_foot INTEGER NOT NULL DEFAULT 1",
        [],
    );
    let _ = conn.execute(
        "ALTER TABLE players ADD COLUMN preferred_foot INTEGER NOT NULL DEFAULT 1",
        [],
    );
    let _ = conn.execute(
        "ALTER TABLE players ADD COLUMN height INTEGER NOT NULL DEFAULT 175",
        [],
    );
    let _ = conn.execute(
        "ALTER TABLE players ADD COLUMN weight INTEGER NOT NULL DEFAULT 70",
        [],
    );
    for col_sql in [
        "ALTER TABLE player_movements ADD COLUMN wage INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE player_movements ADD COLUMN contract_years INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE player_movements ADD COLUMN loan_months INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE player_movements ADD COLUMN buy_option_type TEXT NOT NULL DEFAULT 'none'",
        "ALTER TABLE player_movements ADD COLUMN buy_option_fee INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE player_movements ADD COLUMN sell_on_pct INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE player_movements ADD COLUMN notes TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE player_movements ADD COLUMN stats_attributed INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE teams ADD COLUMN is_national_team INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE player_injuries ADD COLUMN injury_zone TEXT NOT NULL DEFAULT 'other'",
        "ALTER TABLE player_injuries ADD COLUMN fitness_impact INTEGER NOT NULL DEFAULT 5",
        "ALTER TABLE player_injuries ADD COLUMN fitness_restored INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE player_injuries ADD COLUMN is_infiltrated INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE player_injuries ADD COLUMN infiltrated_on_date TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE player_match_minutes ADD COLUMN rating REAL",
        "ALTER TABLE player_match_minutes ADD COLUMN position_id INTEGER",
        "ALTER TABLE players ADD COLUMN common_name TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE players ADD COLUMN jersey_name TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE played_matches ADD COLUMN possession_home REAL",
        "ALTER TABLE played_matches ADD COLUMN shots_home INTEGER",
        "ALTER TABLE played_matches ADD COLUMN shots_away INTEGER",
        "ALTER TABLE played_matches ADD COLUMN shots_on_target_home INTEGER",
        "ALTER TABLE played_matches ADD COLUMN shots_on_target_away INTEGER",
        "ALTER TABLE played_matches ADD COLUMN home_team_id INTEGER",
        "ALTER TABLE played_matches ADD COLUMN away_team_id INTEGER",
        // Procedencia: xG/minutos estimados no deben pasar por reales.
        "ALTER TABLE player_season_history ADD COLUMN xg_estimated INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE player_season_history ADD COLUMN minutes_estimated INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE played_match_players ADD COLUMN team_side TEXT NOT NULL DEFAULT 'user'",
        // Fixtures manuales: excluidos de la poda de fantasmas del sync.
        "ALTER TABLE career_fixtures_cache ADD COLUMN is_manual INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE career_fixtures_cache ADD COLUMN pen_home INTEGER",
        "ALTER TABLE career_fixtures_cache ADD COLUMN pen_away INTEGER",
        "ALTER TABLE career_fixtures_cache ADD COLUMN winner_team_id INTEGER",
        "ALTER TABLE players ADD COLUMN confidence INTEGER NOT NULL DEFAULT 75",
        "ALTER TABLE players ADD COLUMN release_clause INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE players ADD COLUMN market_value_real INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE players ADD COLUMN squad_role INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE players ADD COLUMN unrest_state TEXT NOT NULL DEFAULT 'normal'",
        "ALTER TABLE player_talks ADD COLUMN outcome TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE player_talks ADD COLUMN context_note TEXT NOT NULL DEFAULT ''",
        // Conversaciones con decisiones: estado+transcripción JSON de la
        // sesión (outcome='in_progress' hasta resolver; sin reroll).
        "ALTER TABLE player_talks ADD COLUMN transcript_json TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE academy_players ADD COLUMN training_focus TEXT NOT NULL DEFAULT 'balanced'",
    ] {
        let _ = conn.execute(col_sql, []);
    }

    // Migraciones destructivas/backfills: solo una vez (PRAGMA user_version).
    // Antes corrían en cada apertura: borraban ofertas del buzón y resucitaban
    // movimientos borrados por el usuario.
    let user_version: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap_or(0);
    if user_version < 1 {
    // Marcar selecciones nacionales en bases existentes y limpiar ofertas inválidas
    let _ = conn.execute(
        "UPDATE teams
         SET is_national_team = 1
         WHERE (ea_team_id BETWEEN 1300 AND 1499)
            OR (ea_team_id BETWEEN 113000 AND 113999)
            OR ea_team_id IN (110081, 111111, 111462, 111473, 111527, 115682, 116428, 131124)
            OR league_id IN (SELECT id FROM leagues WHERE ea_league_id IN (78, 2136))",
        [],
    );
    let _ = conn.execute(
        "DELETE FROM inbox_messages
         WHERE category IN ('transfer_offer', 'loan_offer')
           AND sender_team_id IN (
               SELECT ea_team_id FROM teams
               WHERE ea_team_id IS NOT NULL
                 AND (is_national_team = 1 OR league_id IS NULL)
           )",
        [],
    );
    let _ = conn.execute(
        "UPDATE player_injuries
         SET injury_zone = CASE
             WHEN LOWER(injury_name) LIKE '%cruzado%' OR LOWER(injury_name) LIKE '%menisco%' OR LOWER(injury_name) LIKE '%rodilla%' THEN 'knee'
             WHEN LOWER(injury_name) LIKE '%tobillo%' THEN 'ankle'
             WHEN LOWER(injury_name) LIKE '%isquio%' THEN 'hamstring'
             WHEN LOWER(injury_name) LIKE '%aductor%' THEN 'groin'
             WHEN LOWER(injury_name) LIKE '%gemelo%' THEN 'calf'
             WHEN LOWER(injury_name) LIKE '%cuádriceps%' OR LOWER(injury_name) LIKE '%cuadriceps%' THEN 'quad'
             ELSE injury_zone
         END
         WHERE injury_zone = 'other'",
        [],
    );

    // Limpiar movimientos fantasma inversos ('sync_detected' con fee = 0) que contradicen club_transfer_history
    let _ = conn.execute(
        "DELETE FROM player_movements
         WHERE movement_type = 'sync_detected'
           AND fee = 0
           AND EXISTS (
               SELECT 1 FROM club_transfer_history c
               WHERE c.season_label = player_movements.season_label
                 AND c.ea_player_id = player_movements.ea_player_id
                 AND (
                     (COALESCE(c.from_team_id, -1) = COALESCE(player_movements.to_team_id, -1)
                      AND COALESCE(c.to_team_id, -1) = COALESCE(player_movements.from_team_id, -1))
                     OR
                     (COALESCE(c.from_team_id, -1) = COALESCE(player_movements.from_team_id, -1)
                      AND COALESCE(c.to_team_id, -1) = COALESCE(player_movements.to_team_id, -1))
                 )
           )",
        [],
    );

    // Actualizar movimientos existentes con fee = 0 si club_transfer_history tiene el importe real
    let _ = conn.execute(
        "UPDATE player_movements
         SET fee = COALESCE((
                 SELECT c.fee FROM club_transfer_history c
                 WHERE c.season_label = player_movements.season_label
                   AND c.ea_player_id = player_movements.ea_player_id
                   AND COALESCE(c.from_team_id, -1) = COALESCE(player_movements.from_team_id, -1)
                   AND COALESCE(c.to_team_id, -1) = COALESCE(player_movements.to_team_id, -1)
                   AND c.fee > 0
                 ORDER BY c.id DESC LIMIT 1
             ), fee),
             wage = CASE
                 WHEN wage = 0 THEN COALESCE((
                     SELECT c.wage FROM club_transfer_history c
                     WHERE c.season_label = player_movements.season_label
                       AND c.ea_player_id = player_movements.ea_player_id
                       AND COALESCE(c.from_team_id, -1) = COALESCE(player_movements.from_team_id, -1)
                       AND COALESCE(c.to_team_id, -1) = COALESCE(player_movements.to_team_id, -1)
                       AND c.wage > 0
                     ORDER BY c.id DESC LIMIT 1
                 ), 0)
                 ELSE wage
             END
         WHERE fee = 0",
        [],
    );

    // Backfill idempotente desde club_transfer_history -> player_movements (con precio, fecha y notas)
    let _ = conn.execute(
        "INSERT INTO player_movements (
            season_label, in_game_date, ea_player_id, player_name,
            from_team_id, from_team_name, to_team_id, to_team_name,
            fee, wage, contract_years, loan_months, buy_option_type, buy_option_fee, sell_on_pct,
            movement_type, notes
         )
         SELECT
            c.season_label, c.in_game_date, c.ea_player_id, c.player_name,
            c.from_team_id, c.from_team_name, c.to_team_id, c.to_team_name,
            c.fee, c.wage, 0, 0, 'none', 0, 0,
            c.transfer_type, c.notes
         FROM club_transfer_history c
         WHERE c.ea_player_id > 0
           AND NOT EXISTS (
               SELECT 1 FROM player_movements pm
               WHERE pm.season_label = c.season_label
                 AND pm.ea_player_id = c.ea_player_id
                 AND COALESCE(pm.from_team_id, -1) = COALESCE(c.from_team_id, -1)
                 AND COALESCE(pm.to_team_id, -1) = COALESCE(c.to_team_id, -1)
           )",
        [],
    );

    // Campeones ficticios sembrados por versiones anteriores (2031/32-2040/41)
    let _ = conn.execute(
        "DELETE FROM league_champions
         WHERE ea_league_id = 53 AND season_label IN
           ('2031/32','2032/33','2033/34','2034/35','2035/36','2036/37','2037/38','2038/39','2039/40','2040/41')",
        [],
    );
    let _ = conn.execute("PRAGMA user_version = 1", []);
    }

    if user_version < 2 {
        // Dedupe previo a los índices únicos: pendientes duplicados (se
        // queda el más antiguo), eventos con NULL repetidos e historial de
        // fichajes exactamente duplicado (misma fecha/jugador/clubes/fee).
        let _ = conn.execute(
            "DELETE FROM pending_transfers WHERE status = 'pending' AND id NOT IN (
                SELECT MIN(id) FROM pending_transfers WHERE status = 'pending' GROUP BY ea_player_id
            )",
            [],
        );
        let _ = conn.execute(
            "DELETE FROM match_events WHERE id NOT IN (
                SELECT MIN(id) FROM match_events
                GROUP BY season_label, match_date_int, home_team_name, away_team_name,
                         event_type, COALESCE(minute, -1), COALESCE(ea_player_id, -1)
            )",
            [],
        );
        let _ = conn.execute(
            "DELETE FROM club_transfer_history WHERE id NOT IN (
                SELECT MIN(id) FROM club_transfer_history
                GROUP BY season_label, in_game_date, ea_player_id,
                         COALESCE(from_team_id, -1), COALESCE(to_team_id, -1), fee, transfer_type
            )",
            [],
        );
        let _ = conn.execute("PRAGMA user_version = 2", []);
    }

    if user_version < 3 {
        // Dedupe exacto previo a los índices únicos de historial/movimientos
        // y stats por partido. La fecha forma parte de la clave: un mismo
        // traspaso repetido en otra fecha (ida y vuelta) sigue siendo legal.
        let _ = conn.execute(
            "DELETE FROM club_transfer_history WHERE id NOT IN (
                SELECT MIN(id) FROM club_transfer_history
                GROUP BY season_label, in_game_date, ea_player_id,
                         COALESCE(from_team_id, -1), COALESCE(to_team_id, -1), fee, transfer_type
            )",
            [],
        );
        let _ = conn.execute(
            "DELETE FROM player_movements WHERE id NOT IN (
                SELECT MIN(id) FROM player_movements
                GROUP BY season_label, in_game_date, ea_player_id,
                         COALESCE(from_team_id, -1), COALESCE(to_team_id, -1),
                         fee, movement_type
            )",
            [],
        );
        let _ = conn.execute(
            "DELETE FROM player_match_stats WHERE id NOT IN (
                SELECT MIN(id) FROM player_match_stats GROUP BY match_id, player_id
            )",
            [],
        );
        // Una lesión activa y una promesa activa por tipo y jugador: el
        // dedupe vivía solo en código; ahora también en la BD.
        let _ = conn.execute(
            "DELETE FROM player_injuries WHERE status = 'active' AND id NOT IN (
                SELECT MIN(id) FROM player_injuries WHERE status = 'active' GROUP BY ea_player_id
            )",
            [],
        );
        let _ = conn.execute(
            "DELETE FROM player_promises WHERE status = 'active' AND id NOT IN (
                SELECT MIN(id) FROM player_promises WHERE status = 'active'
                GROUP BY ea_player_id, promise_type
            )",
            [],
        );
        let _ = conn.execute("PRAGMA user_version = 3", []);
    }

    // Índices (idempotentes) tras la limpieza de duplicados.
    let _ = conn.execute_batch(
        "
        CREATE UNIQUE INDEX IF NOT EXISTS idx_pending_one_per_player
            ON pending_transfers(ea_player_id) WHERE status = 'pending';
        CREATE UNIQUE INDEX IF NOT EXISTS idx_match_events_dedupe
            ON match_events(season_label, match_date_int, home_team_name, away_team_name,
                            event_type, COALESCE(minute, -1), COALESCE(ea_player_id, -1));
        CREATE INDEX IF NOT EXISTS idx_cth_player_season
            ON club_transfer_history(ea_player_id, season_label);
        CREATE INDEX IF NOT EXISTS idx_pm_season_player
            ON player_movements(season_label, ea_player_id);
        CREATE INDEX IF NOT EXISTS idx_inbox_category_player
            ON inbox_messages(category, ea_player_id, id DESC);
        CREATE INDEX IF NOT EXISTS idx_injuries_status
            ON player_injuries(status, ea_player_id);
        CREATE INDEX IF NOT EXISTS idx_promises_status
            ON player_promises(status, ea_player_id);
        CREATE INDEX IF NOT EXISTS idx_fixtures_season_date
            ON career_fixtures_cache(season_label, date_int);
        CREATE UNIQUE INDEX IF NOT EXISTS idx_cth_exact_dedupe
            ON club_transfer_history(season_label, in_game_date, ea_player_id,
                COALESCE(from_team_id, -1), COALESCE(to_team_id, -1), fee, transfer_type);
        CREATE UNIQUE INDEX IF NOT EXISTS idx_pm_exact_dedupe
            ON player_movements(season_label, in_game_date, ea_player_id,
                COALESCE(from_team_id, -1), COALESCE(to_team_id, -1), fee, movement_type);
        CREATE UNIQUE INDEX IF NOT EXISTS idx_pms_match_player
            ON player_match_stats(match_id, player_id);
        CREATE UNIQUE INDEX IF NOT EXISTS idx_injuries_one_active
            ON player_injuries(ea_player_id) WHERE status = 'active';
        CREATE UNIQUE INDEX IF NOT EXISTS idx_promises_one_active
            ON player_promises(ea_player_id, promise_type) WHERE status = 'active';
        ",
    );

    Ok(())
}
