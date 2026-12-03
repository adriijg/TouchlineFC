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
    pub name: String,
    pub league_id: Option<i64>,
    pub ovr: i64,
    pub players_count: i64,
}

#[derive(Debug, Deserialize)]
pub struct PlayerFilter {
    pub search: Option<String>,
    pub team_id: Option<i64>,
    pub league_id: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct PlayerRow {
    pub id: i64,
    pub ea_player_id: Option<i64>,
    pub full_name: String,
    pub team_name: String,
    pub position: String,
    pub nationality: String,
    pub birth_date: String,
    pub ovr: i64,
    pub pot: i64,
    pub pace: i64,
    pub jersey_number: Option<i64>,
    pub contract_until: i64,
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

pub fn list_leagues(conn: &Connection) -> Result<Vec<LeagueSummary>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT l.id, l.name, l.country, l.tier, COUNT(t.id) AS teams_count
         FROM leagues l
         LEFT JOIN teams t ON t.league_id = l.id
         GROUP BY l.id
         HAVING teams_count > 0
         ORDER BY l.tier ASC, l.name ASC",
    )?;

    let rows = stmt.query_map([], |r| {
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

pub fn list_teams(conn: &Connection, league_id: Option<i64>) -> Result<Vec<TeamSummary>, AppError> {
    let sql = if league_id.is_some() {
        "SELECT t.id, t.name, t.league_id, t.ovr, COUNT(p.id) AS players_count
         FROM teams t
         LEFT JOIN players p ON p.team_id = t.id
         WHERE t.league_id = ?1
         GROUP BY t.id
         ORDER BY t.ovr DESC, t.name ASC"
    } else {
        "SELECT t.id, t.name, t.league_id, t.ovr, COUNT(p.id) AS players_count
         FROM teams t
         LEFT JOIN players p ON p.team_id = t.id
         GROUP BY t.id
         HAVING players_count > 0
         ORDER BY t.ovr DESC, t.name ASC"
    };

    let mut stmt = conn.prepare(sql)?;
    let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<TeamSummary> {
        Ok(TeamSummary {
            id: r.get(0)?,
            name: r.get(1)?,
            league_id: r.get(2)?,
            ovr: r.get(3)?,
            players_count: r.get(4)?,
        })
    };

    let rows = if let Some(lid) = league_id {
        stmt.query_map(params![lid], map_row)?
            .collect::<Result<Vec<_>, _>>()?
    } else {
        stmt.query_map([], map_row)?
            .collect::<Result<Vec<_>, _>>()?
    };

    Ok(rows)
}

pub fn list_players(conn: &Connection, filter: PlayerFilter) -> Result<Vec<PlayerRow>, AppError> {
    let mut sql = String::from(
        "SELECT p.id, p.ea_player_id, p.full_name, COALESCE(t.name, 'Agente Libre') AS team_name,
                p.position, p.nationality, p.birth_date, p.ovr, p.pot, p.pace,
                p.jersey_number, p.contract_until
         FROM players p
         LEFT JOIN teams t ON t.id = p.team_id
         WHERE 1 = 1",
    );

    let mut bind_values: Vec<Value> = Vec::new();

    if let Some(tid) = filter.team_id {
        sql.push_str(" AND p.team_id = ?");
        bind_values.push(Value::Integer(tid));
    }
    if let Some(lid) = filter.league_id {
        sql.push_str(" AND t.league_id = ?");
        bind_values.push(Value::Integer(lid));
    }
    if let Some(search) = filter.search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        sql.push_str(" AND p.full_name LIKE ?");
        bind_values.push(Value::Text(format!("%{search}%")));
    }

    let limit = filter.limit.unwrap_or(150).clamp(1, 500);
    sql.push_str(" ORDER BY p.ovr DESC, p.pot DESC, p.full_name ASC LIMIT ?");
    bind_values.push(Value::Integer(limit));

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(bind_values), |r| {
        Ok(PlayerRow {
            id: r.get(0)?,
            ea_player_id: r.get(1)?,
            full_name: r.get(2)?,
            team_name: r.get(3)?,
            position: r.get(4)?,
            nationality: r.get(5)?,
            birth_date: r.get(6)?,
            ovr: r.get(7)?,
            pot: r.get(8)?,
            pace: r.get(9)?,
            jersey_number: r.get(10)?,
            contract_until: r.get(11)?,
        })
    })?;

    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}
