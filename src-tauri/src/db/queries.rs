use rusqlite::{params, params_from_iter, types::Value, Connection};
use serde::{Deserialize, Serialize};

use crate::error::AppError;

#[derive(Debug, Serialize)]
pub struct CareerOverview {
    pub career_name: String,
    pub season_label: String,
    pub leagues_count: i64,
    pub teams_count: i64,
    pub players_count: i64,
}

#[derive(Debug, Serialize)]
pub struct LeagueSummary {
    pub id: i64,
    pub name: String,
    pub country: String,
    pub tier: i64,
    pub teams_count: i64,
}

#[derive(Debug, Serialize)]
pub struct TeamSummary {
    pub id: i64,
    pub ea_team_id: Option<i64>,
    pub name: String,
    pub league_id: Option<i64>,
    pub ovr: i64,
    pub players_count: i64,
}

#[derive(Debug, Deserialize)]
pub struct AttrRangeFilter {
    pub key: String,
    pub min: Option<i64>,
    pub max: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct PlayerFilter {
    pub search: Option<String>,
    pub team_id: Option<i64>,
    pub only_free_agents: Option<bool>,
    pub league_id: Option<i64>,
    pub gender: Option<i64>,
    pub positions: Option<Vec<String>>,
    pub nationality: Option<String>,
    pub min_ovr: Option<i64>,
    pub max_ovr: Option<i64>,
    pub min_pot: Option<i64>,
    pub max_pot: Option<i64>,
    pub min_age: Option<i64>,
    pub max_age: Option<i64>,
    pub min_skill_moves: Option<i64>,
    pub min_weak_foot: Option<i64>,
    pub preferred_foot: Option<i64>,
    pub min_height: Option<i64>,
    pub max_height: Option<i64>,
    pub min_weight: Option<i64>,
    pub max_weight: Option<i64>,
    pub max_contract_until: Option<i64>,
    pub attr_filters: Option<Vec<AttrRangeFilter>>,
    pub sort_by: Option<String>,
    pub reference_year: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct PlayerRow {
    pub id: i64,
    pub ea_player_id: Option<i64>,
    pub ea_team_id: Option<i64>,
    pub first_name: String,
    pub last_name: String,
    pub common_name: String,
    pub jersey_name: String,
    pub full_name: String,
    pub team_name: String,
    pub position: String,
    pub secondary_positions: String,
    pub nationality_id: Option<i64>,
    pub nationality: String,
    pub birth_date: String,
    pub age: Option<i64>,
    pub ovr: i64,
    pub pot: i64,
    pub skill_moves: i64,
    pub weak_foot: i64,
    pub preferred_foot: i64,
    pub height: i64,
    pub weight: i64,
    pub market_value_est: i64,
    pub market_value_real: bool,
    pub market_value_source: String,
    pub wage_est: i64,
    pub release_clause: i64,
    pub squad_role: i64,
    pub jersey_number: Option<i64>,
    pub contract_until: i64,
    pub attributes_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CareerRules {
    pub salary_cap_enabled: bool,
    pub dynamic_difficulty_enabled: bool,
    pub realism_preset: String,
    pub fatigue_multiplier: f64,
    pub growth_multiplier: f64,
}

pub fn get_career_overview(conn: &Connection) -> Result<CareerOverview, AppError> {
    let career_name: String = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'career_name'",
            [],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "Touchline FC".to_string());

    let season_label: String = conn
        .query_row(
            "SELECT printf('%d/%02d', year_start, year_end % 100) FROM seasons WHERE is_current = 1 LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "2024/25".to_string());

    let leagues_count: i64 =
        conn.query_row("SELECT COUNT(*) FROM leagues", [], |r| r.get(0))?;
    let teams_count: i64 = conn.query_row("SELECT COUNT(*) FROM teams", [], |r| r.get(0))?;
    let players_count: i64 =
        conn.query_row("SELECT COUNT(*) FROM players", [], |r| r.get(0))?;

    Ok(CareerOverview {
        career_name,
        season_label,
        leagues_count,
        teams_count,
        players_count,
    })
}

pub fn list_leagues(conn: &Connection, gender: Option<i64>) -> Result<Vec<LeagueSummary>, AppError> {
    let g = gender.unwrap_or(0);
    let mut stmt = conn.prepare(
        "SELECT l.id, l.name, l.country, l.tier, COUNT(t.id) AS teams_count
         FROM leagues l
         LEFT JOIN teams t ON t.league_id = l.id AND t.gender = ?1
         WHERE l.gender = ?1
           AND (l.ea_league_id IS NULL OR l.ea_league_id NOT IN (78, 2136, 383))
         GROUP BY l.id
         HAVING teams_count > 0
         ORDER BY l.tier ASC, l.name ASC",
    )?;

    let rows = stmt.query_map(params![g], |r| {
        Ok(LeagueSummary {
            id: r.get(0)?,
            name: r.get(1)?,
            country: r.get(2)?,
            tier: r.get(3)?,
            teams_count: r.get(4)?,
        })
    })?;

    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

pub fn list_teams(
    conn: &Connection,
    league_id: Option<i64>,
    gender: Option<i64>,
) -> Result<Vec<TeamSummary>, AppError> {
    let g = gender.unwrap_or(0);
    let sql = if league_id.is_some() {
        "SELECT t.id, t.ea_team_id, t.name, t.league_id, t.ovr, COUNT(p.id) AS players_count
         FROM teams t
         LEFT JOIN leagues l ON l.id = t.league_id
         LEFT JOIN players p ON p.team_id = t.id AND p.gender = ?2
         WHERE t.league_id = ?1 AND t.gender = ?2
           AND t.is_national_team = 0
           AND (l.ea_league_id IS NULL OR l.ea_league_id NOT IN (78, 2136, 383))
           AND (t.ea_team_id IS NULL OR t.ea_team_id NOT IN (111592, 131368))
         GROUP BY t.id
         ORDER BY t.ovr DESC, t.name ASC"
    } else {
        "SELECT t.id, t.ea_team_id, t.name, t.league_id, t.ovr, COUNT(p.id) AS players_count
         FROM teams t
         LEFT JOIN leagues l ON l.id = t.league_id
         LEFT JOIN players p ON p.team_id = t.id AND p.gender = ?1
         WHERE t.gender = ?1
           AND t.league_id IS NOT NULL
           AND t.is_national_team = 0
           AND (l.ea_league_id IS NULL OR l.ea_league_id NOT IN (78, 2136, 383))
           AND (t.ea_team_id IS NULL OR t.ea_team_id NOT IN (111592, 131368))
         GROUP BY t.id
         HAVING players_count > 0
         ORDER BY t.ovr DESC, t.name ASC"
    };

    let mut stmt = conn.prepare(sql)?;
    let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<TeamSummary> {
        Ok(TeamSummary {
            id: r.get(0)?,
            ea_team_id: r.get(1)?,
            name: r.get(2)?,
            league_id: r.get(3)?,
            ovr: r.get(4)?,
            players_count: r.get(5)?,
        })
    };

    let rows = if let Some(lid) = league_id {
        stmt.query_map(params![lid, g], map_row)?
            .collect::<Result<Vec<_>, _>>()?
    } else {
        stmt.query_map(params![g], map_row)?
            .collect::<Result<Vec<_>, _>>()?
    };

    Ok(rows)
}

fn calc_age_from_iso(birth_date: &str, ref_year: i64) -> Option<i64> {
    let y = birth_date.get(0..4)?.parse::<i64>().ok()?;
    Some((ref_year - y).clamp(15, 55))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NationalityOption {
    pub id: i64,
    pub name: String,
}

pub fn list_nationalities(conn: &Connection) -> Result<Vec<String>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT DISTINCT nationality FROM players WHERE nationality != '' ORDER BY nationality ASC",
    )?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

pub fn list_nationality_options(conn: &Connection) -> Result<Vec<NationalityOption>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT nationality_id, MIN(nationality) AS name
         FROM players
         WHERE nationality_id IS NOT NULL AND nationality_id > 0 AND nationality != ''
         GROUP BY nationality_id
         ORDER BY name ASC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(NationalityOption {
            id: r.get(0)?,
            name: r.get(1)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

const ALLOWED_ATTR_KEYS: [&str; 34] = [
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

fn escape_like(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

pub fn list_players(conn: &Connection, filter: PlayerFilter) -> Result<Vec<PlayerRow>, AppError> {
    let ref_year = filter.reference_year.unwrap_or(2025);

    let mut sql = String::from(
        "SELECT p.id, p.ea_player_id,
                CASE
                    WHEN t.id IS NULL OR t.league_id IS NULL OR t.is_national_team = 1 OR t.ea_team_id IN (111592, 131368) OR l.ea_league_id IN (78, 2136, 383)
                    THEN NULL
                    ELSE t.ea_team_id
                END AS club_ea_team_id,
                p.full_name,
                CASE
                    WHEN t.id IS NULL OR t.league_id IS NULL OR t.is_national_team = 1 OR t.ea_team_id IN (111592, 131368) OR l.ea_league_id IN (78, 2136, 383)
                    THEN 'Agente Libre'
                    ELSE t.name
                END AS team_name,
                p.position, p.secondary_positions, p.nationality_id, p.nationality, p.birth_date, p.ovr, p.pot,
                p.skill_moves, p.weak_foot, p.preferred_foot, p.height, p.weight,
                p.jersey_number, p.contract_until, p.attributes_json,
                p.market_value, p.wage,
                p.first_name, p.last_name, p.common_name, p.jersey_name,
                COALESCE(p.release_clause, 0), COALESCE(p.squad_role, 0),
                COALESCE(p.market_value_real, 0)
         FROM players p
         LEFT JOIN teams t ON t.id = p.team_id
         LEFT JOIN leagues l ON l.id = t.league_id
         WHERE 1 = 1",
    );

    let mut bind_values: Vec<Value> = Vec::new();

    if filter.only_free_agents == Some(true) {
        sql.push_str(
            " AND (t.id IS NULL OR t.league_id IS NULL OR t.is_national_team = 1 OR t.ea_team_id IN (111592, 131368) OR l.ea_league_id IN (78, 2136, 383))",
        );
    } else if let Some(tid) = filter.team_id {
        sql.push_str(" AND p.team_id = ?");
        bind_values.push(Value::Integer(tid));
    }
    if let Some(lid) = filter.league_id {
        sql.push_str(" AND t.league_id = ?");
        bind_values.push(Value::Integer(lid));
    }
    if let Some(g) = filter.gender {
        sql.push_str(" AND p.gender = ?");
        bind_values.push(Value::Integer(g));
    }
    if let Some(positions) = filter.positions.as_ref().filter(|v| !v.is_empty()) {
        let mut parts = Vec::new();
        for pos in positions {
            let trimmed = pos.trim();
            if !trimmed.is_empty() {
                parts.push("p.position = ? OR (',' || p.secondary_positions || ',') LIKE ? ESCAPE '\\'");
                bind_values.push(Value::Text(trimmed.to_string()));
                bind_values.push(Value::Text(format!("%,{},%", escape_like(trimmed))));
            }
        }
        if !parts.is_empty() {
            sql.push_str(" AND (");
            sql.push_str(&parts.join(" OR "));
            sql.push(')');
        }
    }
    if let Some(nat) = filter.nationality.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        sql.push_str(" AND p.nationality = ?");
        bind_values.push(Value::Text(nat.to_string()));
    }
    if let Some(min_ovr) = filter.min_ovr {
        sql.push_str(" AND p.ovr >= ?");
        bind_values.push(Value::Integer(min_ovr));
    }
    if let Some(max_ovr) = filter.max_ovr {
        sql.push_str(" AND p.ovr <= ?");
        bind_values.push(Value::Integer(max_ovr));
    }
    if let Some(min_pot) = filter.min_pot {
        sql.push_str(" AND p.pot >= ?");
        bind_values.push(Value::Integer(min_pot));
    }
    if let Some(max_pot) = filter.max_pot {
        sql.push_str(" AND p.pot <= ?");
        bind_values.push(Value::Integer(max_pot));
    }
    if let Some(min_sm) = filter.min_skill_moves {
        sql.push_str(" AND p.skill_moves >= ?");
        bind_values.push(Value::Integer(min_sm));
    }
    if let Some(min_wf) = filter.min_weak_foot {
        sql.push_str(" AND p.weak_foot >= ?");
        bind_values.push(Value::Integer(min_wf));
    }
    if let Some(foot) = filter.preferred_foot {
        sql.push_str(" AND p.preferred_foot = ?");
        bind_values.push(Value::Integer(foot));
    }
    if let Some(min_h) = filter.min_height {
        sql.push_str(" AND p.height >= ?");
        bind_values.push(Value::Integer(min_h));
    }
    if let Some(max_h) = filter.max_height {
        sql.push_str(" AND p.height <= ?");
        bind_values.push(Value::Integer(max_h));
    }
    if let Some(min_w) = filter.min_weight {
        sql.push_str(" AND p.weight >= ?");
        bind_values.push(Value::Integer(min_w));
    }
    if let Some(max_w) = filter.max_weight {
        sql.push_str(" AND p.weight <= ?");
        bind_values.push(Value::Integer(max_w));
    }
    if let Some(max_con) = filter.max_contract_until {
        sql.push_str(" AND p.contract_until <= ?");
        bind_values.push(Value::Integer(max_con));
    }
    if let Some(min_age) = filter.min_age {
        let max_birth_year = ref_year - min_age;
        sql.push_str(" AND p.birth_date != '' AND CAST(substr(p.birth_date, 1, 4) AS INTEGER) <= ?");
        bind_values.push(Value::Integer(max_birth_year));
    }
    if let Some(max_age) = filter.max_age {
        let min_birth_year = ref_year - max_age;
        sql.push_str(" AND p.birth_date != '' AND CAST(substr(p.birth_date, 1, 4) AS INTEGER) >= ?");
        bind_values.push(Value::Integer(min_birth_year));
    }
    if let Some(attr_filters) = filter.attr_filters.as_ref() {
        for af in attr_filters {
            if ALLOWED_ATTR_KEYS.contains(&af.key.as_str()) {
                if let Some(min_v) = af.min {
                    sql.push_str(&format!(
                        " AND COALESCE(CASE WHEN json_valid(p.attributes_json) THEN json_extract(p.attributes_json, '$.{}') END, 0) >= ?",
                        af.key
                    ));
                    bind_values.push(Value::Integer(min_v));
                }
                if let Some(max_v) = af.max {
                    sql.push_str(&format!(
                        " AND COALESCE(CASE WHEN json_valid(p.attributes_json) THEN json_extract(p.attributes_json, '$.{}') END, 0) <= ?",
                        af.key
                    ));
                    bind_values.push(Value::Integer(max_v));
                }
            }
        }
    }
    if let Some(search) = filter.search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        sql.push_str(" AND p.full_name LIKE ? ESCAPE '\\'");
        bind_values.push(Value::Text(format!("%{}%", escape_like(search))));
    }

    let order_clause = match filter.sort_by.as_deref() {
        Some("pot") => " ORDER BY p.pot DESC, p.ovr DESC, p.full_name ASC",
        Some("age_asc") => " ORDER BY p.birth_date DESC, p.ovr DESC",
        Some("age_desc") => " ORDER BY p.birth_date ASC, p.ovr DESC",
        Some("contract") => " ORDER BY p.contract_until ASC, p.ovr DESC",
        _ => " ORDER BY p.ovr DESC, p.pot DESC, p.full_name ASC",
    };
    sql.push_str(order_clause);

    let limit = filter.limit.unwrap_or(150).clamp(1, 500);
    sql.push_str(" LIMIT ?");
    bind_values.push(Value::Integer(limit));

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(bind_values), |r| {
        let club_ea_team_id: Option<i64> = r.get(2)?;
        let team_name: String = r.get(4)?;
        let is_free = club_ea_team_id.is_none();
        let birth_date: String = r.get(9)?;
        let ovr: i64 = r.get(10)?;
        let pot: i64 = r.get(11)?;
        let age = calc_age_from_iso(&birth_date, ref_year);
        let stored_value: i64 = r.get(20)?;
        let stored_wage: i64 = r.get(21)?;
        let release_clause = r.get::<_, i64>(26).unwrap_or(0);
        let is_real_value = r.get::<_, i64>(28).unwrap_or(0) == 1;
        let contract_until: i64 = r.get(18)?;
        let (market_value_est, market_value_real, market_value_source) =
            if !is_free && is_real_value && stored_value > 0 {
                (stored_value, true, "real_save".to_string())
            } else if !is_free && release_clause > 0 {
                let (v, src) = crate::engine::valuation::estimate_market_value_calibrated(
                    ovr, pot, age, is_free, release_clause, contract_until, ref_year,
                );
                (v, false, src.to_string())
            } else if !is_free && stored_value > 0 {
                (stored_value, false, "estimated".to_string())
            } else {
                let (v, src) = crate::engine::valuation::estimate_market_value_calibrated(
                    ovr, pot, age, is_free, release_clause, contract_until, ref_year,
                );
                (v, false, src.to_string())
            };
        let wage_est = if !is_free && stored_wage > 0 {
            stored_wage
        } else {
            crate::engine::valuation::estimate_weekly_wage(ovr, is_free)
        };
        Ok(PlayerRow {
            id: r.get(0)?,
            ea_player_id: r.get(1)?,
            ea_team_id: club_ea_team_id,
            first_name: r.get::<_, String>(22).unwrap_or_default(),
            last_name: r.get::<_, String>(23).unwrap_or_default(),
            common_name: r.get::<_, String>(24).unwrap_or_default(),
            jersey_name: r.get::<_, String>(25).unwrap_or_default(),
            full_name: r.get(3)?,
            team_name,
            position: r.get(5)?,
            secondary_positions: r.get(6)?,
            nationality_id: r.get(7)?,
            nationality: r.get(8)?,
            birth_date,
            age,
            ovr,
            pot,
            skill_moves: r.get(12)?,
            weak_foot: r.get(13)?,
            preferred_foot: r.get(14)?,
            height: r.get(15)?,
            weight: r.get(16)?,
            market_value_est,
            market_value_real,
            market_value_source,
            wage_est,
            release_clause,
            squad_role: r.get::<_, i64>(27).unwrap_or(0),
            jersey_number: r.get(17)?,
            contract_until,
            attributes_json: r.get(19)?,
        })
    })?;

    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

pub fn get_player_by_ea_id(
    conn: &Connection,
    ea_player_id: i64,
    ref_year: i64,
) -> Result<Option<PlayerRow>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT p.id, p.ea_player_id,
                CASE
                    WHEN t.id IS NULL OR t.league_id IS NULL OR t.is_national_team = 1 OR t.ea_team_id IN (111592, 131368) OR l.ea_league_id IN (78, 2136, 383) THEN NULL
                    ELSE t.ea_team_id
                END AS club_ea_team_id,
                p.full_name,
                CASE
                    WHEN t.id IS NULL OR t.league_id IS NULL OR t.is_national_team = 1 OR t.ea_team_id IN (111592, 131368) OR l.ea_league_id IN (78, 2136, 383) THEN 'Agente Libre'
                    ELSE t.name
                END AS team_name,
                p.position, p.secondary_positions, p.nationality_id, p.nationality, p.birth_date,
                p.ovr, p.pot, p.skill_moves, p.weak_foot, p.preferred_foot, p.height, p.weight,
                p.jersey_number, p.contract_until, p.attributes_json,
                p.market_value, p.wage,
                p.first_name, p.last_name, p.common_name, p.jersey_name,
                COALESCE(p.release_clause, 0), COALESCE(p.squad_role, 0),
                COALESCE(p.market_value_real, 0)
         FROM players p
         LEFT JOIN teams t ON t.id = p.team_id
         LEFT JOIN leagues l ON l.id = t.league_id
         WHERE p.ea_player_id = ?1
         LIMIT 1",
    )?;
    let mut rows = stmt.query_map([ea_player_id], |r| {
        let club_ea_team_id: Option<i64> = r.get(2)?;
        let team_name: String = r.get(4)?;
        let is_free = club_ea_team_id.is_none();
        let birth_date: String = r.get(9)?;
        let ovr: i64 = r.get(10)?;
        let pot: i64 = r.get(11)?;
        let age = calc_age_from_iso(&birth_date, ref_year);
        let stored_value: i64 = r.get(20)?;
        let stored_wage: i64 = r.get(21)?;
        let release_clause = r.get::<_, i64>(26).unwrap_or(0);
        let is_real_value = r.get::<_, i64>(28).unwrap_or(0) == 1;
        let contract_until: i64 = r.get(18)?;
        let (market_value_est, market_value_real, market_value_source) =
            if !is_free && is_real_value && stored_value > 0 {
                (stored_value, true, "real_save".to_string())
            } else if !is_free && release_clause > 0 {
                let (v, src) = crate::engine::valuation::estimate_market_value_calibrated(
                    ovr, pot, age, is_free, release_clause, contract_until, ref_year,
                );
                (v, false, src.to_string())
            } else if !is_free && stored_value > 0 {
                (stored_value, false, "estimated".to_string())
            } else {
                let (v, src) = crate::engine::valuation::estimate_market_value_calibrated(
                    ovr, pot, age, is_free, release_clause, contract_until, ref_year,
                );
                (v, false, src.to_string())
            };
        let wage_est = if !is_free && stored_wage > 0 {
            stored_wage
        } else {
            crate::engine::valuation::estimate_weekly_wage(ovr, is_free)
        };
        Ok(PlayerRow {
            id: r.get(0)?,
            ea_player_id: r.get(1)?,
            ea_team_id: club_ea_team_id,
            first_name: r.get::<_, String>(22).unwrap_or_default(),
            last_name: r.get::<_, String>(23).unwrap_or_default(),
            common_name: r.get::<_, String>(24).unwrap_or_default(),
            jersey_name: r.get::<_, String>(25).unwrap_or_default(),
            full_name: r.get(3)?,
            team_name,
            position: r.get(5)?,
            secondary_positions: r.get(6)?,
            nationality_id: r.get(7)?,
            nationality: r.get(8)?,
            birth_date,
            age,
            ovr,
            pot,
            skill_moves: r.get(12)?,
            weak_foot: r.get(13)?,
            preferred_foot: r.get(14)?,
            height: r.get(15)?,
            weight: r.get(16)?,
            market_value_est,
            market_value_real,
            market_value_source,
            wage_est,
            release_clause,
            squad_role: r.get::<_, i64>(27).unwrap_or(0),
            jersey_number: r.get(17)?,
            contract_until,
            attributes_json: r.get(19)?,
        })
    })?;
    Ok(rows.next().transpose()?)
}

pub fn get_career_rules(conn: &Connection) -> Result<CareerRules, AppError> {
    let row = conn.query_row(
        "SELECT salary_cap_enabled, dynamic_difficulty_enabled, realism_preset, fatigue_multiplier, growth_multiplier
         FROM career_rules WHERE id = 1",
        [],
        |r| {
            Ok(CareerRules {
                salary_cap_enabled: r.get::<_, i64>(0)? != 0,
                dynamic_difficulty_enabled: r.get::<_, i64>(1)? != 0,
                realism_preset: r.get(2)?,
                fatigue_multiplier: r.get(3)?,
                growth_multiplier: r.get(4)?,
            })
        },
    );
    match row {
        Ok(rules) => Ok(rules),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(CareerRules {
            salary_cap_enabled: true,
            dynamic_difficulty_enabled: true,
            realism_preset: "simulador".to_string(),
            fatigue_multiplier: 1.0,
            growth_multiplier: 1.0,
        }),
        Err(e) => Err(AppError::from(e)),
    }
}

pub fn update_career_rules(conn: &Connection, rules: &CareerRules) -> Result<(), AppError> {
    let fatigue = if rules.fatigue_multiplier.is_finite() {
        rules.fatigue_multiplier.clamp(0.0, 3.0)
    } else {
        1.0
    };
    let growth = if rules.growth_multiplier.is_finite() {
        rules.growth_multiplier.clamp(0.0, 3.0)
    } else {
        1.0
    };
    conn.execute(
        "INSERT INTO career_rules (id, salary_cap_enabled, dynamic_difficulty_enabled, realism_preset, fatigue_multiplier, growth_multiplier)
         VALUES (1, ?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(id) DO UPDATE SET
             salary_cap_enabled = excluded.salary_cap_enabled,
             dynamic_difficulty_enabled = excluded.dynamic_difficulty_enabled,
             realism_preset = excluded.realism_preset,
             fatigue_multiplier = excluded.fatigue_multiplier,
             growth_multiplier = excluded.growth_multiplier",
        params![
            i64::from(rules.salary_cap_enabled),
            i64::from(rules.dynamic_difficulty_enabled),
            rules.realism_preset,
            fatigue,
            growth,
        ],
    )?;
    Ok(())
}
