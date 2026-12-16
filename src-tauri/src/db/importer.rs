use std::collections::HashMap;
use std::path::Path;
use csv::StringRecord;
use rusqlite::{params, Connection};
use serde::Serialize;

use crate::error::AppError;

#[derive(Debug, Serialize)]
pub struct ImportSummary {
    pub db_path: String,
    pub leagues_imported: usize,
    pub teams_imported: usize,
    pub players_imported: usize,
}

/// Índice de columnas por nombre para acceder a campos CSV sin depender del orden de columnas.
fn header_index(headers: &StringRecord) -> HashMap<String, usize> {
    headers
        .iter()
        .enumerate()
        .map(|(i, h)| (h.trim().to_string(), i))
        .collect()
}

fn get_str<'a>(rec: &'a StringRecord, idx: &HashMap<String, usize>, col: &str) -> &'a str {
    idx.get(col)
        .and_then(|&i| rec.get(i))
        .map(str::trim)
        .unwrap_or("")
}

fn get_i64(rec: &StringRecord, idx: &HashMap<String, usize>, col: &str) -> Option<i64> {
    let raw = get_str(rec, idx, col);
    if raw.is_empty() {
        None
    } else {
        raw.parse::<i64>().ok()
    }
}

/// Convierte la fecha de EA (días desde el 15/10/1582, inicio del calendario gregoriano) a `YYYY-MM-DD`.
fn ea_days_to_iso(days: i64) -> String {
    if days <= 0 {
        return String::new();
    }
    // JDN de 1582-10-14 = 2299160 (epoch de EA FC para que 145757 sea 1981-11-08)
    let j = days + 2_299_160;
    let f = j + 1401 + (((4 * j + 274_277) / 146_097) * 3) / 4 - 38;
    let e = 4 * f + 3;
    let g = (e % 1461) / 4;
    let h = 5 * g + 2;
    let day = (h % 153) / 5 + 1;
    let month = ((h / 153 + 2) % 12) + 1;
    let year = e / 1461 - 4716 + (12 + 2 - month) / 12;
    format!("{year:04}-{month:02}-{day:02}")
}

/// Mapa completo de IDs de posición EA (0-27). Los IDs laterales
/// (4/6 DFC, 9/11 MCD, 13/15 MC, 17/19 MCO, 20/22 SD, 24/26 DC) antes
/// caían en "MED" y rompían filtros y pizarra.
pub fn position_code_to_label(pos: i64) -> &'static str {
    match pos {
        0 => "POR",
        1 => "DFC", // líbero
        2 => "CAD",
        3 => "LD",
        4 | 5 | 6 => "DFC",
        7 => "LI",
        8 => "CAI",
        9 | 10 | 11 => "MCD",
        12 => "MD",
        13 | 14 | 15 => "MC",
        16 => "MI",
        17 | 18 | 19 => "MCO",
        20 | 21 | 22 => "SD",
        23 => "ED",
        24 | 25 | 26 => "DC",
        27 => "EI",
        _ => "MED",
    }
}

fn split_name(full_name: &str) -> (String, String) {
    let trimmed = full_name.trim();
    match trimmed.rsplit_once(' ') {
        Some((first, last)) => (first.to_string(), last.to_string()),
        None => (String::new(), trimmed.to_string()),
    }
}

/// Importa los CSV semilla exportados desde EA FC 25 dentro de una única transacción SQLite.
/// Usar una transacción única reduce el tiempo de inserción de ~21.000 filas de minutos a < 1 segundo.
pub fn import_seed_csvs(
    conn: &mut Connection,
    career_name: &str,
    seed_dir: &Path,
    db_path: &Path,
) -> Result<ImportSummary, AppError> {
    let leagues_csv = seed_dir.join("leagues.csv");
    let teams_csv = seed_dir.join("teams.csv");
    let players_csv = seed_dir.join("players.csv");

    if !leagues_csv.exists() || !teams_csv.exists() || !players_csv.exists() {
        return Err(AppError::Message(format!(
            "Faltan CSVs semilla en '{}'. Ejecuta primero touchline_export_seed.lua en EA FC 25.",
            seed_dir.display()
        )));
    }

    // 1. Cargar mapa opcional de naciones (nationid -> nombre)
    let mut nations_map: HashMap<i64, String> = HashMap::new();
    let nations_csv = seed_dir.join("nations.csv");
    if nations_csv.exists() {
        let mut rdr = csv::Reader::from_path(&nations_csv)?;
        let idx = header_index(rdr.headers()?);
        for rec in rdr.records() {
            let rec = rec?;
            if let Some(nid) = get_i64(&rec, &idx, "nationid") {
                let name = get_str(&rec, &idx, "nationname");
                if !name.is_empty() {
                    nations_map.insert(nid, name.to_string());
                }
            }
        }
    }

    // 2. Cargar vínculo equipo -> liga (ea_team_id -> ea_league_id), separando selecciones/especiales
    const IGNORED_LEAGUES: [i64; 3] = [78, 2136, 383];
    const FREE_AGENT_TEAMS: [i64; 2] = [111592, 131368];
    let mut team_to_ea_league: HashMap<i64, i64> = HashMap::new();
    let mut non_club_teams: std::collections::HashSet<i64> =
        FREE_AGENT_TEAMS.into_iter().collect();
    let mut national_teams: std::collections::HashSet<i64> = std::collections::HashSet::new();
    let ltl_csv = seed_dir.join("leagueteamlinks.csv");
    if ltl_csv.exists() {
        let mut rdr = csv::Reader::from_path(&ltl_csv)?;
        let idx = header_index(rdr.headers()?);
        for rec in rdr.records() {
            let rec = rec?;
            if let (Some(tid), Some(lid)) = (
                get_i64(&rec, &idx, "teamid"),
                get_i64(&rec, &idx, "leagueid"),
            ) {
                if IGNORED_LEAGUES.contains(&lid) {
                    non_club_teams.insert(tid);
                    if lid == 78 || lid == 2136 {
                        national_teams.insert(tid);
                    }
                } else {
                    team_to_ea_league.insert(tid, lid);
                }
            }
        }
    }

    // 3. Cargar vínculo jugador -> club real + dorsal (ignorando selecciones y agentes libres)
    let mut player_to_ea_team: HashMap<i64, (i64, Option<i64>)> = HashMap::new();
    let tpl_csv = seed_dir.join("teamplayerlinks.csv");
    if tpl_csv.exists() {
        let mut rdr = csv::Reader::from_path(&tpl_csv)?;
        let idx = header_index(rdr.headers()?);
        for rec in rdr.records() {
            let rec = rec?;
            if let (Some(pid), Some(tid)) = (
                get_i64(&rec, &idx, "playerid"),
                get_i64(&rec, &idx, "teamid"),
            ) {
                if non_club_teams.contains(&tid) || !team_to_ea_league.contains_key(&tid) {
                    continue;
                }
                let jersey = get_i64(&rec, &idx, "jerseynumber");
                player_to_ea_team.entry(pid).or_insert((tid, jersey));
            }
        }
    }

    // 4. Transacción única de escritura en SQLite
    let tx = conn.transaction()?;

    tx.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('career_name', ?1)",
        params![career_name],
    )?;
    tx.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('schema_version', '1')",
        [],
    )?;
    tx.execute(
        "INSERT INTO seasons (year_start, year_end, is_current) VALUES (2024, 2025, 1)",
        [],
    )?;
    tx.execute("INSERT OR IGNORE INTO career_rules (id) VALUES (1)", [])?;

    // 4a. Importar ligas
    let mut ea_league_to_internal: HashMap<i64, i64> = HashMap::new();
    let mut leagues_imported = 0usize;
    {
        let mut rdr = csv::Reader::from_path(&leagues_csv)?;
        let idx = header_index(rdr.headers()?);
        let mut stmt = tx.prepare(
            "INSERT OR IGNORE INTO leagues (ea_league_id, name, country, tier, reputation, gender)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for rec in rdr.records() {
            let rec = rec?;
            let Some(ea_lid) = get_i64(&rec, &idx, "leagueid") else {
                continue;
            };
            let resolved = get_str(&rec, &idx, "resolved_name");
            let fallback = get_str(&rec, &idx, "leaguename");
            let name = if !resolved.is_empty() { resolved } else { fallback };
            let country = get_i64(&rec, &idx, "countryid")
                .and_then(|cid| nations_map.get(&cid))
                .cloned()
                .unwrap_or_default();
            let tier = get_i64(&rec, &idx, "level").unwrap_or(1).max(1);
            let gender = get_i64(&rec, &idx, "iswomencompetition").unwrap_or(0);

            if stmt.execute(params![ea_lid, name, country, tier, 60, gender])? > 0 {
                ea_league_to_internal.insert(ea_lid, tx.last_insert_rowid());
                leagues_imported += 1;
            }
        }
    }

    // 4b. Importar equipos
    let mut ea_team_to_internal: HashMap<i64, i64> = HashMap::new();
    let mut teams_imported = 0usize;
    {
        let mut rdr = csv::Reader::from_path(&teams_csv)?;
        let idx = header_index(rdr.headers()?);
        let mut stmt = tx.prepare(
            "INSERT OR IGNORE INTO teams (ea_team_id, league_id, name, budget, wage_budget, reputation, ovr, gender, is_national_team)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )?;
        for rec in rdr.records() {
            let rec = rec?;
            let Some(ea_tid) = get_i64(&rec, &idx, "teamid") else {
                continue;
            };
            let resolved = get_str(&rec, &idx, "resolved_name");
            let fallback = get_str(&rec, &idx, "teamname");
            let name = if !resolved.is_empty() { resolved } else { fallback };
            let internal_league_id = team_to_ea_league
                .get(&ea_tid)
                .and_then(|ea_lid| ea_league_to_internal.get(ea_lid))
                .copied();
            let ovr = get_i64(&rec, &idx, "overallrating").unwrap_or(70);
            let worth = get_i64(&rec, &idx, "clubworth").unwrap_or(10_000).max(0).saturating_mul(1_000);
            let rep = get_i64(&rec, &idx, "internationalprestige").unwrap_or(5).clamp(0, 10) * 10;
            let gender = get_i64(&rec, &idx, "gender").unwrap_or(0);
            let is_nat = if national_teams.contains(&ea_tid)
                || (1300..=1499).contains(&ea_tid)
                || (113000..=113999).contains(&ea_tid)
            {
                1_i64
            } else {
                0_i64
            };

            let inserted = stmt.execute(params![
                ea_tid,
                internal_league_id,
                name,
                worth / 5,
                worth / 40,
                rep,
                ovr,
                gender,
                is_nat
            ])?;
            if inserted > 0 {
                ea_team_to_internal.insert(ea_tid, tx.last_insert_rowid());
                teams_imported += 1;
            }
        }
    }

    // 4c. Importar jugadores
    const ATTR_COLS: [&str; 34] = [
        "crossing",
        "finishing",
        "headingaccuracy",
        "shortpassing",
        "volleys",
        "defensiveawareness",
        "standingtackle",
        "slidingtackle",
        "dribbling",
        "curve",
        "freekickaccuracy",
        "longpassing",
        "ballcontrol",
        "shotpower",
        "jumping",
        "stamina",
        "strength",
        "longshots",
        "acceleration",
        "sprintspeed",
        "agility",
        "reactions",
        "balance",
        "aggression",
        "composure",
        "interceptions",
        "positioning",
        "vision",
        "penalties",
        "gkdiving",
        "gkhandling",
        "gkkicking",
        "gkpositioning",
        "gkreflexes",
    ];

    let mut players_imported = 0usize;
    {
        let mut rdr = csv::Reader::from_path(&players_csv)?;
        let idx = header_index(rdr.headers()?);
        let mut stmt = tx.prepare(
            "INSERT OR IGNORE INTO players (
                ea_player_id, team_id, first_name, last_name, full_name,
                birth_date, nationality_id, nationality, position_id, position, secondary_positions,
                jersey_number, ovr, pot, pace, skill_moves, weak_foot, preferred_foot,
                height, weight, gender, attributes_json, contract_until, is_retired
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24)",
        )?;
        for rec in rdr.records() {
            let rec = rec?;
            let Some(ea_pid) = get_i64(&rec, &idx, "playerid") else {
                continue;
            };
            let full_name = get_str(&rec, &idx, "resolved_name");
            let display_name = if full_name.is_empty() {
                format!("Jugador #{ea_pid}")
            } else {
                full_name.to_string()
            };
            let (first_name, last_name) = split_name(&display_name);

            let (internal_team_id, jersey) = match player_to_ea_team.get(&ea_pid) {
                Some((ea_tid, j)) => (ea_team_to_internal.get(ea_tid).copied(), *j),
                None => (None, None),
            };

            let birth_date = get_i64(&rec, &idx, "birthdate")
                .map(ea_days_to_iso)
                .unwrap_or_default();
            let nat_id = get_i64(&rec, &idx, "nationality");
            let nationality = nat_id
                .and_then(|nid| nations_map.get(&nid))
                .cloned()
                .unwrap_or_default();
            let pos_id = get_i64(&rec, &idx, "preferredposition1").unwrap_or(0);
            let pos_label = position_code_to_label(pos_id);
            let mut sec_labels: Vec<&'static str> = Vec::new();
            for col in ["preferredposition2", "preferredposition3", "preferredposition4"] {
                if let Some(sp) = get_i64(&rec, &idx, col).filter(|&v| v >= 0) {
                    let lbl = position_code_to_label(sp);
                    if lbl != pos_label && !sec_labels.contains(&lbl) {
                        sec_labels.push(lbl);
                    }
                }
            }
            let secondary_positions = sec_labels.join(",");

            let ovr = get_i64(&rec, &idx, "overallrating").unwrap_or(50);
            let pot = get_i64(&rec, &idx, "potential").unwrap_or(ovr);
            let sprint = get_i64(&rec, &idx, "sprintspeed").unwrap_or(50);
            let accel = get_i64(&rec, &idx, "acceleration").unwrap_or(50);
            let pace = (sprint.clamp(1, 99) + accel.clamp(1, 99)) / 2;
            // En EA CSV, skillmoves va de 0..4 (0 = 1 estrella, 4 = 5 estrellas)
            let skill_moves = (get_i64(&rec, &idx, "skillmoves").unwrap_or(0) + 1).clamp(1, 5);
            let weak_foot = get_i64(&rec, &idx, "weakfootabilitytypecode")
                .unwrap_or(3)
                .clamp(1, 5);
            let preferred_foot = get_i64(&rec, &idx, "preferredfoot").unwrap_or(1);
            let height = get_i64(&rec, &idx, "height").unwrap_or(175);
            let weight = get_i64(&rec, &idx, "weight").unwrap_or(70);
            let gender = get_i64(&rec, &idx, "gender").unwrap_or(0);

            let mut attrs_map = serde_json::Map::new();
            for col in ATTR_COLS {
                if let Some(val) = get_i64(&rec, &idx, col) {
                    attrs_map.insert(col.to_string(), serde_json::Value::from(val));
                }
            }
            let attributes_json = serde_json::Value::Object(attrs_map).to_string();

            let contract_until = get_i64(&rec, &idx, "contractvaliduntil").unwrap_or(2026);
            let is_retired = get_i64(&rec, &idx, "isretiring").unwrap_or(0);

            players_imported += stmt.execute(params![
                ea_pid,
                internal_team_id,
                first_name,
                last_name,
                display_name,
                birth_date,
                nat_id,
                nationality,
                pos_id,
                pos_label,
                secondary_positions,
                jersey,
                ovr,
                pot,
                pace,
                skill_moves,
                weak_foot,
                preferred_foot,
                height,
                weight,
                gender,
                attributes_json,
                contract_until,
                is_retired
            ])?;
        }
    }

    if players_imported == 0 || teams_imported == 0 {
        return Err(AppError::Message(
            "Los CSV semilla no contenían equipos/jugadores válidos; no se creó la carrera."
                .to_string(),
        ));
    }
    tx.commit()?;

    Ok(ImportSummary {
        db_path: db_path.to_string_lossy().to_string(),
        leagues_imported,
        teams_imported,
        players_imported,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{open_connection, queries, run_migrations};

    #[test]
    fn test_ea_days_to_iso() {
        assert_eq!(ea_days_to_iso(145757), "1981-11-08");
        assert_eq!(ea_days_to_iso(0), "");
    }

    #[test]
    fn test_migrations_and_csv_import() {
        let tmp = std::env::temp_dir().join("touchline_fc_test_import");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        std::fs::write(
            tmp.join("leagues.csv"),
            "leagueid,countryid,level,leaguename,resolved_name\n13,45,1,Primera,LaLiga EA Sports\n",
        )
        .unwrap();
        std::fs::write(
            tmp.join("teams.csv"),
            "teamid,overallrating,clubworth,internationalprestige,teamname,resolved_name\n243,86,500000,10,Real Madrid,Real Madrid\n",
        )
        .unwrap();
        std::fs::write(
            tmp.join("leagueteamlinks.csv"),
            "leagueid,teamid\n13,243\n",
        )
        .unwrap();
        std::fs::write(
            tmp.join("teamplayerlinks.csv"),
            "teamid,playerid,jerseynumber\n243,238794,7\n",
        )
        .unwrap();
        std::fs::write(
            tmp.join("nations.csv"),
            "nationid,nationname\n54,Brazil\n",
        )
        .unwrap();
        std::fs::write(
            tmp.join("players.csv"),
            "playerid,resolved_name,birthdate,nationality,preferredposition1,overallrating,potential,sprintspeed,acceleration,contractvaliduntil,isretiring\n238794,Vini Jr.,153300,54,27,90,94,95,95,2027,0\n",
        )
        .unwrap();

        let db_path = tmp.join("test_career.db");
        let mut conn = open_connection(&db_path).unwrap();
        run_migrations(&conn).unwrap();

        let summary = import_seed_csvs(&mut conn, "Test Career", &tmp, &db_path).unwrap();
        assert_eq!(summary.leagues_imported, 1);
        assert_eq!(summary.teams_imported, 1);
        assert_eq!(summary.players_imported, 1);

        let ov = queries::get_career_overview(&conn).unwrap();
        assert_eq!(ov.career_name, "Test Career");
        assert_eq!(ov.players_count, 1);

        let players = queries::list_players(
            &conn,
            queries::PlayerFilter {
                search: Some("Vini".to_string()),
                team_id: None,
                only_free_agents: None,
                league_id: None,
                gender: Some(0),
                positions: Some(vec!["EI".to_string()]),
                nationality: None,
                min_ovr: None,
                max_ovr: None,
                min_pot: None,
                max_pot: None,
                min_age: None,
                max_age: None,
                min_skill_moves: None,
                min_weak_foot: None,
                preferred_foot: None,
                min_height: None,
                max_height: None,
                min_weight: None,
                max_weight: None,
                max_contract_until: None,
                attr_filters: None,
                sort_by: None,
                reference_year: Some(2025),
                limit: Some(10),
            },
        )
        .unwrap();
        assert_eq!(players.len(), 1);
        assert_eq!(players[0].team_name, "Real Madrid");
        assert_eq!(players[0].position, "EI");

        drop(conn);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
