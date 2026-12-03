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

fn position_code_to_label(pos: i64) -> &'static str {
    match pos {
        0 => "POR",
        2 => "CAD",
        3 => "LD",
        5 => "DFC",
        7 => "LI",
        8 => "CAI",
        10 => "MCD",
        12 => "MD",
        14 => "MC",
        16 => "MI",
        18 => "MCO",
        21 => "SD",
        23 => "ED",
        25 => "DC",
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

    // 2. Cargar vínculo equipo -> liga (ea_team_id -> ea_league_id)
    let mut team_to_ea_league: HashMap<i64, i64> = HashMap::new();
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
                team_to_ea_league.insert(tid, lid);
            }
        }
    }

    // 3. Cargar vínculo jugador -> equipo + dorsal (ea_player_id -> (ea_team_id, jersey))
    // Priorizamos ligas de clubes frente a selecciones nacionales (equipos presentes en leagueteamlinks).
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
                let jersey = get_i64(&rec, &idx, "jerseynumber");
                let is_club = team_to_ea_league.contains_key(&tid);
                player_to_ea_team
                    .entry(pid)
                    .and_modify(|existing| {
                        if is_club && !team_to_ea_league.contains_key(&existing.0) {
                            *existing = (tid, jersey);
                        }
                    })
                    .or_insert((tid, jersey));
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
            "INSERT INTO leagues (ea_league_id, name, country, tier, reputation)
             VALUES (?1, ?2, ?3, ?4, ?5)",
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

            stmt.execute(params![ea_lid, name, country, tier, 60])?;
            ea_league_to_internal.insert(ea_lid, tx.last_insert_rowid());
            leagues_imported += 1;
        }
    }

    // 4b. Importar equipos
    let mut ea_team_to_internal: HashMap<i64, i64> = HashMap::new();
    let mut teams_imported = 0usize;
    {
        let mut rdr = csv::Reader::from_path(&teams_csv)?;
        let idx = header_index(rdr.headers()?);
        let mut stmt = tx.prepare(
            "INSERT INTO teams (ea_team_id, league_id, name, budget, wage_budget, reputation, ovr)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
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
            let worth = get_i64(&rec, &idx, "clubworth").unwrap_or(10_000) * 1_000;
            let rep = get_i64(&rec, &idx, "internationalprestige").unwrap_or(5) * 10;

            stmt.execute(params![
                ea_tid,
                internal_league_id,
                name,
                worth / 5,
                worth / 40,
                rep,
                ovr
            ])?;
            ea_team_to_internal.insert(ea_tid, tx.last_insert_rowid());
            teams_imported += 1;
        }
    }

    // 4c. Importar jugadores
    let mut players_imported = 0usize;
    {
        let mut rdr = csv::Reader::from_path(&players_csv)?;
        let idx = header_index(rdr.headers()?);
        let mut stmt = tx.prepare(
            "INSERT INTO players (
                ea_player_id, team_id, first_name, last_name, full_name,
                birth_date, nationality, position_id, position, jersey_number,
                ovr, pot, pace, contract_until, is_retired
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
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
            let nationality = get_i64(&rec, &idx, "nationality")
                .and_then(|nid| nations_map.get(&nid))
                .cloned()
                .unwrap_or_default();
            let pos_id = get_i64(&rec, &idx, "preferredposition1").unwrap_or(0);
            let pos_label = position_code_to_label(pos_id);
            let ovr = get_i64(&rec, &idx, "overallrating").unwrap_or(50);
            let pot = get_i64(&rec, &idx, "potential").unwrap_or(ovr);
            let sprint = get_i64(&rec, &idx, "sprintspeed").unwrap_or(50);
            let accel = get_i64(&rec, &idx, "acceleration").unwrap_or(50);
            let pace = (sprint + accel) / 2;
            let contract_until = get_i64(&rec, &idx, "contractvaliduntil").unwrap_or(2026);
            let is_retired = get_i64(&rec, &idx, "isretiring").unwrap_or(0);

            stmt.execute(params![
                ea_pid,
                internal_team_id,
                first_name,
                last_name,
                display_name,
                birth_date,
                nationality,
                pos_id,
                pos_label,
                jersey,
                ovr,
                pot,
                pace,
                contract_until,
                is_retired
            ])?;
            players_imported += 1;
        }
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
                league_id: None,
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
