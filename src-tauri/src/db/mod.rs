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
        ",
    )?;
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
            stadium_name TEXT NOT NULL DEFAULT ''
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
            resolved_date TEXT NOT NULL DEFAULT ''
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

        CREATE TABLE IF NOT EXISTS league_champions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ea_league_id INTEGER NOT NULL,
            season_label TEXT NOT NULL,
            ea_team_id INTEGER NOT NULL,
            team_name TEXT NOT NULL,
            UNIQUE(ea_league_id, season_label)
        );

        INSERT OR IGNORE INTO league_champions (ea_league_id, season_label, ea_team_id, team_name) VALUES
            (53, '2031/32', 243, 'Real Madrid'),
            (53, '2032/33', 240, 'Atlético de Madrid'),
            (53, '2033/34', 240, 'Atlético de Madrid'),
            (53, '2034/35', 241, 'FC Barcelona'),
            (53, '2035/36', 240, 'Atlético de Madrid'),
            (53, '2036/37', 240, 'Atlético de Madrid'),
            (53, '2037/38', 240, 'Atlético de Madrid'),
            (53, '2038/39', 241, 'FC Barcelona'),
            (53, '2039/40', 241, 'FC Barcelona'),
            (53, '2040/41', 243, 'Real Madrid');

        CREATE INDEX IF NOT EXISTS idx_teams_league ON teams(league_id);
        CREATE INDEX IF NOT EXISTS idx_players_team ON players(team_id);
        CREATE INDEX IF NOT EXISTS idx_players_ea_id ON players(ea_player_id);
        CREATE INDEX IF NOT EXISTS idx_players_ovr ON players(ovr DESC);
        CREATE INDEX IF NOT EXISTS idx_pms_match ON player_match_stats(match_id);
        CREATE INDEX IF NOT EXISTS idx_pms_player ON player_match_stats(player_id);
        CREATE INDEX IF NOT EXISTS idx_pss_season_player ON player_season_stats(season_id, player_id);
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

    Ok(())
}
