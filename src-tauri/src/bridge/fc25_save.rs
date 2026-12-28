//! Lector nativo de solo lectura para archivos `ManagerCareer*` de EA FC 25.
//!
//! Layout verificado sobre `ManagerCareer20261226142306090` (14.924.422 bytes):
//! - `compavg` (stride `50 B`): árbol de competiciones/fases/grupos (`C53`, `C223`, `C224`, `C226`, `C208`, ...).
//! - `stagadv` (stride `23 B`): filas de clasificación (`home`/`away` W/D/L/GF/GA + `pts`).
//! - `teams`   (stride `23 B`): calendario/fixtures con fecha, hora, índices de `stagadv`, goles y decisión.
//!
//! Principios de seguridad:
//! - **Solo lectura:** nunca escribe, mueve ni bloquea el save original (`FILE_SHARE_READ | WRITE | DELETE`).
//! - **Fail-closed:** si las cabeceras, strides o límites no cuadran, devuelve `Err` / `None` sin datos corruptos.
//! - **Validación coherente:** comprueba `PJ == G+E+P`, `pts <= 3*G+E`, `team_id > 0` y ausencia de duplicados.
//! - **Prioridad por competición:** `RAM (VT_B/TournamentStage) > Save > Simulación determinista`.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, UNIX_EPOCH};

const MAX_SAVE_BYTES: u64 = 64 * 1024 * 1024;
const COMPAVG_STRIDE: usize = 50;
const STAGADV_STRIDE: usize = 23;
const FIXTURE_STRIDE: usize = 23;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveSection {
    pub name: String,
    pub offset: usize,
    pub data_start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveCompNode {
    pub id: u16,
    pub level: u8,
    pub parent_id: Option<u16>,
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveStandingRow {
    pub index: u16,
    pub group_id: u16,
    pub team_id: i64,
    pub played: i64,
    pub won: i64,
    pub drawn: i64,
    pub lost: i64,
    pub gf: i64,
    pub ga: i64,
    pub gd: i64,
    pub pts: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveFixture {
    pub comp_obj_id: u16,
    pub group_id: Option<u16>,
    pub matchday: i64,
    pub date_int: i64,
    pub day: i64,
    pub month: i64,
    pub year: i64,
    pub match_time: String,
    pub home_team_id: i64,
    pub away_team_id: i64,
    pub home_goals: Option<i64>,
    pub away_goals: Option<i64>,
    pub pen_home: Option<i64>,
    pub pen_away: Option<i64>,
    pub winner_team_id: Option<i64>,
    pub played: bool,
}

#[derive(Debug, Clone)]
pub struct SaveLeagueStanding {
    pub ea_league_id: i64,
    #[allow(dead_code)]
    pub comp_code: String,
    #[allow(dead_code)]
    pub comp_obj_id: u16,
    #[allow(dead_code)]
    pub group_id: u16,
    pub max_played: i64,
    pub teams: Vec<SaveStandingRow>,
    pub fixtures: Vec<SaveFixture>,
}

/// Cláusula de rescisión real persistida por EA FC 25 en la sección `mclp` del save
/// (registro de 14 B: `01 01 | player_id i32 | team_id i32 | importe i32`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveReleaseClause {
    pub player_id: i64,
    pub team_id: i64,
    pub amount: i64,
}

#[derive(Debug, Clone)]
pub struct ParsedCareerSave {
    #[allow(dead_code)]
    pub path: PathBuf,
    #[allow(dead_code)]
    pub size_bytes: u64,
    #[allow(dead_code)]
    pub mtime_unix: u64,
    pub content_hash: String,
    pub leagues: Vec<SaveLeagueStanding>,
    pub rejected_reasons: Vec<String>,
    /// Cláusulas reales de TODOS los clubes (sección `mclp`). Vacío si el formato no cuadra.
    pub release_clauses: Vec<SaveReleaseClause>,
    /// Valores de mercado reales `(player_id, valor)` que EA persiste (sección `mlvp`, solo jugadores monitorizados).
    pub player_values: Vec<(i64, i64)>,
}

const CLAUSE_REC: usize = 14;

fn clause_rec_at(bytes: &[u8], o: usize) -> Option<SaveReleaseClause> {
    if o + CLAUSE_REC > bytes.len() || bytes[o] != 0x01 || bytes[o + 1] != 0x01 {
        return None;
    }
    let pid = i32::from_le_bytes(bytes[o + 2..o + 6].try_into().ok()?) as i64;
    let tid = i32::from_le_bytes(bytes[o + 6..o + 10].try_into().ok()?) as i64;
    let amt = i32::from_le_bytes(bytes[o + 10..o + 14].try_into().ok()?) as i64;
    if (1..=700_000).contains(&pid) && (1..=300_000).contains(&tid) && (50_000..=2_000_000_000).contains(&amt) {
        Some(SaveReleaseClause { player_id: pid, team_id: tid, amount: amt })
    } else {
        None
    }
}

/// Lee el array de cláusulas tras la etiqueta `mclp`. Defensivo: exige una racha de >=20 registros
/// válidos consecutivos; si no, devuelve vacío (no importar nada).
pub fn parse_release_clauses(bytes: &[u8]) -> Vec<SaveReleaseClause> {
    let tag = b"\x04\x00\x00\x00mclp";
    let Some(tag_pos) = bytes.windows(tag.len()).position(|w| w == tag) else {
        return Vec::new();
    };
    let scan_end = (tag_pos + 4096).min(bytes.len());
    let mut start = None;
    let mut o = tag_pos + tag.len();
    while o < scan_end && o + CLAUSE_REC * 20 <= bytes.len() {
        if (0..20).all(|i| clause_rec_at(bytes, o + i * CLAUSE_REC).is_some()) {
            start = Some(o);
            break;
        }
        o += 1;
    }
    let Some(mut pos) = start else { return Vec::new() };
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    while let Some(rec) = clause_rec_at(bytes, pos) {
        if seen.insert(rec.player_id) {
            out.push(rec);
        }
        pos += CLAUSE_REC;
        if out.len() > 30_000 {
            break;
        }
    }
    out
}

/// Lee los valores de mercado persistidos (`mlvp`): `01 01 01 <count u32>` + `count × (01 | pid i32 | valor i32)`.
pub fn parse_player_values(bytes: &[u8]) -> Vec<(i64, i64)> {
    let tag = b"\x04\x00\x00\x00mlvp";
    let Some(tag_pos) = bytes.windows(tag.len()).position(|w| w == tag) else {
        return Vec::new();
    };
    let base = tag_pos + tag.len();
    if base + 7 > bytes.len() || bytes[base..base + 3] != [0x01, 0x01, 0x01] {
        return Vec::new();
    }
    let count = u32::from_le_bytes(bytes[base + 3..base + 7].try_into().unwrap()) as usize;
    if count == 0 || count > 5_000 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(count);
    let mut o = base + 7;
    for _ in 0..count {
        if o + 9 > bytes.len() || bytes[o] != 0x01 {
            return Vec::new(); // fail-closed
        }
        let pid = i32::from_le_bytes(bytes[o + 1..o + 5].try_into().unwrap()) as i64;
        let val = i32::from_le_bytes(bytes[o + 5..o + 9].try_into().unwrap()) as i64;
        if !(1..=700_000).contains(&pid) || !(10_000..=1_000_000_000).contains(&val) {
            return Vec::new();
        }
        out.push((pid, val));
        o += 9;
    }
    out
}

/// Fuente de verdad para decidir qué datos sobrescriben a cuáles por competición.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StandingSource {
    Simulation,
    Save,
    Ram,
}

/// Devuelve `true` si la fuente `candidate` debe sustituir a `existing` para una competición concreta.
///
/// Reglas estrictas:
/// - `Save` con `max_played == 0` y `played_fixtures == 0` **nunca** pisa datos reales (`Ram`) ni convierte
///   una simulación en real.
/// - `Ram` manda sobre `Save` si tiene igual o más partidos jugados (datos en vivo).
/// - `Save` manda sobre `Ram` **solo** si el save es estrictamente más avanzado (`candidate_max_pj > existing_max_pj`),
///   trae más partidos jugados con detalle (`played_fixtures`), o aporta más partidos programados
///   en una copa/competición (`total_fixtures`, p. ej. Dieciseisavos de Copa del Rey aún sin jugar).
/// - `Save` real (`max_played > 0 || played_fixtures > 0`) siempre manda sobre `Simulation`.
pub fn should_apply_source(
    existing_source: StandingSource,
    existing_max_pj: i64,
    existing_played_fx: usize,
    existing_total_fx: usize,
    candidate_source: StandingSource,
    candidate_max_pj: i64,
    candidate_played_fx: usize,
    candidate_total_fx: usize,
) -> bool {
    let candidate_has_real = candidate_max_pj > 0 || candidate_played_fx > 0;
    if candidate_source == StandingSource::Save && !candidate_has_real {
        return false;
    }
    match (existing_source, candidate_source) {
        (StandingSource::Simulation, StandingSource::Save | StandingSource::Ram) => candidate_has_real,
        (StandingSource::Save, StandingSource::Ram) => {
            candidate_max_pj >= existing_max_pj || candidate_played_fx > existing_played_fx
        }
        (StandingSource::Ram, StandingSource::Save) => {
            candidate_max_pj > existing_max_pj
                || candidate_played_fx > existing_played_fx
                || (candidate_max_pj >= existing_max_pj
                    && candidate_played_fx >= existing_played_fx
                    && candidate_total_fx > existing_total_fx)
        }
        (StandingSource::Save, StandingSource::Save) => {
            candidate_max_pj >= existing_max_pj
                && candidate_played_fx >= existing_played_fx
                && candidate_total_fx >= existing_total_fx
        }
        (StandingSource::Ram, StandingSource::Ram) => {
            candidate_max_pj >= existing_max_pj
        }
        (_, StandingSource::Simulation) => false,
    }
}

fn fnv1a_64_hex(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016X}")
}

fn is_ascii_lower(slice: &[u8]) -> bool {
    !slice.is_empty() && slice.iter().all(|&b| (b'a'..=b'z').contains(&b))
}

fn u16_le(bytes: &[u8], off: usize) -> Option<u16> {
    let s = bytes.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn u32_le(bytes: &[u8], off: usize) -> Option<u32> {
    let s = bytes.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn i32_le(bytes: &[u8], off: usize) -> Option<i32> {
    let s = bytes.get(off..off + 4)?;
    Some(i32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_cstr(bytes: &[u8], off: usize, len: usize) -> String {
    let Some(s) = bytes.get(off..off + len) else {
        return String::new();
    };
    let end = s.iter().position(|&b| b == 0).unwrap_or(s.len());
    String::from_utf8_lossy(&s[..end]).trim().to_string()
}

pub fn find_career_sections(bytes: &[u8]) -> Vec<SaveSection> {
    let mut raw: Vec<(String, usize, usize)> = Vec::new();
    let mut offset = 0usize;
    while offset + 8 < bytes.len() {
        let len = bytes[offset] as usize;
        if (4..=16).contains(&len)
            && bytes[offset + 1] == 0
            && bytes[offset + 2] == 0
            && bytes[offset + 3] == 0
        {
            let name_start = offset + 4;
            let name_end = name_start + len;
            if name_end < bytes.len()
                && bytes[name_end] == 0x01
                && is_ascii_lower(&bytes[name_start..name_end])
            {
                let name = String::from_utf8_lossy(&bytes[name_start..name_end]).to_string();
                raw.push((name, offset, name_end));
                offset = name_end;
                continue;
            }
        }
        offset += 1;
    }
    raw.iter()
        .enumerate()
        .map(|(i, (name, off, data_start))| SaveSection {
            name: name.clone(),
            offset: *off,
            data_start: *data_start,
            end: raw.get(i + 1).map(|x| x.1).unwrap_or(bytes.len()),
        })
        .collect()
}

fn parse_compavg(bytes: &[u8], sec: &SaveSection) -> HashMap<u16, SaveCompNode> {
    let mut map = HashMap::new();
    let mut o = sec.data_start;
    while o + COMPAVG_STRIDE <= sec.end {
        if bytes[o] != 0x01 || bytes[o + 1] != 0x01 || bytes[o + 4] != 0xff {
            break;
        }
        let Some(id) = u16_le(bytes, o + 5) else { break };
        let level = bytes[o + 7];
        let Some(parent_raw) = u16_le(bytes, o + 8) else { break };
        let parent_id = if parent_raw == 0xffff { None } else { Some(parent_raw) };
        let code = read_cstr(bytes, o + 10, 7);
        map.insert(id, SaveCompNode { id, level, parent_id, code });
        o += COMPAVG_STRIDE;
    }
    map
}

fn parse_stagadv(bytes: &[u8], sec: &SaveSection) -> (Vec<SaveStandingRow>, HashMap<u16, SaveStandingRow>) {
    let mut rows = Vec::new();
    let mut by_idx = HashMap::new();
    let mut o = sec.data_start;
    while o + STAGADV_STRIDE <= sec.end {
        if bytes[o] != 0x01 || bytes[o + 1] != 0x01 || bytes[o + 4] != 0xff {
            break;
        }
        let Some(index) = u16_le(bytes, o + 2) else { break };
        let Some(group_id) = u16_le(bytes, o + 5) else { break };
        let Some(team_raw) = i32_le(bytes, o + 7) else { break };
        let hw = bytes[o + 12] as i64;
        let hd = bytes[o + 13] as i64;
        let hl = bytes[o + 14] as i64;
        let hgf = bytes[o + 15] as i64;
        let hga = bytes[o + 16] as i64;
        let aw = bytes[o + 17] as i64;
        let ad = bytes[o + 18] as i64;
        let al = bytes[o + 19] as i64;
        let agf = bytes[o + 20] as i64;
        let aga = bytes[o + 21] as i64;
        let pts = bytes[o + 22] as i64;

        if team_raw > 0 && team_raw < 500_000 {
            let won = hw + aw;
            let drawn = hd + ad;
            let lost = hl + al;
            let played = won + drawn + lost;
            let gf = hgf + agf;
            let ga = hga + aga;
            // Validar coherencia básica de la fila antes de aceptarla
            if played <= 60 && pts <= won * 3 + drawn && gf <= 250 && ga <= 250 {
                let row = SaveStandingRow {
                    index,
                    group_id,
                    team_id: team_raw as i64,
                    played,
                    won,
                    drawn,
                    lost,
                    gf,
                    ga,
                    gd: gf - ga,
                    pts,
                };
                by_idx.insert(index, row.clone());
                rows.push(row);
            }
        }
        o += STAGADV_STRIDE;
    }
    (rows, by_idx)
}

fn parse_fixtures(
    bytes: &[u8],
    sec: &SaveSection,
    standings_by_idx: &HashMap<u16, SaveStandingRow>,
) -> Vec<SaveFixture> {
    let mut out = Vec::new();
    let mut o = sec.data_start;
    while o + FIXTURE_STRIDE <= sec.end {
        if bytes[o] != 0x01 || bytes[o + 1] != 0x01 || bytes[o + 4] != 0xff {
            break;
        }
        let Some(comp_obj_id) = u16_le(bytes, o + 5) else { break };
        let round = bytes[o + 7] as i64;
        let Some(date_raw) = u32_le(bytes, o + 8) else { break };
        let Some(time_raw) = u16_le(bytes, o + 12) else { break };
        let Some(h_idx) = u16_le(bytes, o + 14) else { break };
        let hg_raw = bytes[o + 16];
        let ph_raw = bytes[o + 17];
        let Some(a_idx) = u16_le(bytes, o + 18) else { break };
        let ag_raw = bytes[o + 20];
        let pa_raw = bytes[o + 21];
        let dec_code = bytes[o + 22];

        let date_int = date_raw as i64;
        let year = date_int / 10_000;
        let month = (date_int / 100) % 100;
        let day = date_int % 100;
        if (2020..=2099).contains(&year)
            && (1..=12).contains(&month)
            && (1..=31).contains(&day)
            && time_raw < 2400
            && time_raw % 100 < 60
            && dec_code <= 3
        {
            let h_row = standings_by_idx.get(&h_idx);
            let a_row = standings_by_idx.get(&a_idx);
            if let (Some(hr), Some(ar)) = (h_row, a_row) {
                let played = dec_code > 0 && hg_raw != 0xff && ag_raw != 0xff && hg_raw <= 25 && ag_raw <= 25;
                let has_pens = played && dec_code == 3 && ph_raw != 0xff && pa_raw != 0xff && ph_raw <= 30 && pa_raw <= 30;
                let pen_home = has_pens.then_some(ph_raw as i64);
                let pen_away = has_pens.then_some(pa_raw as i64);
                let winner_team_id = if !played {
                    None
                } else if hg_raw > ag_raw {
                    Some(hr.team_id)
                } else if ag_raw > hg_raw {
                    Some(ar.team_id)
                } else if has_pens && ph_raw > pa_raw {
                    Some(hr.team_id)
                } else if has_pens && pa_raw > ph_raw {
                    Some(ar.team_id)
                } else {
                    None
                };
                out.push(SaveFixture {
                    comp_obj_id,
                    group_id: Some(hr.group_id),
                    matchday: round.max(1),
                    date_int,
                    day,
                    month,
                    year,
                    match_time: format!("{:02}:{:02}", time_raw / 100, time_raw % 100),
                    home_team_id: hr.team_id,
                    away_team_id: ar.team_id,
                    home_goals: played.then_some(hg_raw as i64),
                    away_goals: played.then_some(ag_raw as i64),
                    pen_home,
                    pen_away,
                    winner_team_id,
                    played,
                });
            }
        }
        o += FIXTURE_STRIDE;
    }
    out
}

fn find_ancestor_comp<'a>(
    node_id: u16,
    comp_map: &'a HashMap<u16, SaveCompNode>,
) -> Option<&'a SaveCompNode> {
    let mut cur = comp_map.get(&node_id)?;
    for _ in 0..6 {
        if cur.level == 3 {
            return Some(cur);
        }
        cur = comp_map.get(&cur.parent_id?)?;
    }
    None
}

fn parse_ea_league_id_from_code(code: &str) -> Option<i64> {
    let digits = code.strip_prefix('C')?;
    digits.parse::<i64>().ok().filter(|&id| id > 0)
}

/// Parsea en memoria los bytes de un save de EA FC 25 con validación estricta (fail-closed).
pub fn parse_career_save_bytes(bytes: &[u8], path: PathBuf, size_bytes: u64, mtime_unix: u64) -> Result<ParsedCareerSave, String> {
    if bytes.len() as u64 > MAX_SAVE_BYTES {
        return Err(format!("El save excede el límite seguro ({} bytes).", bytes.len()));
    }
    let sections = find_career_sections(bytes);
    let comp_sec = sections
        .iter()
        .find(|s| s.name == "compavg")
        .ok_or_else(|| "Sección 'compavg' no encontrada en el save.".to_string())?;
    let stag_sec = sections
        .iter()
        .find(|s| s.name == "stagadv")
        .ok_or_else(|| "Sección 'stagadv' no encontrada en el save.".to_string())?;
    let fx_sec = sections
        .iter()
        .find(|s| s.name == "teams")
        .ok_or_else(|| "Sección 'teams' no encontrada en el save.".to_string())?;

    let comp_map = parse_compavg(bytes, comp_sec);
    let (standing_rows, standings_by_idx) = parse_stagadv(bytes, stag_sec);
    if comp_map.is_empty() || standing_rows.is_empty() {
        return Err("Cabecera o stride no coincide con EA FC 25 (compavg/stagadv vacíos).".to_string());
    }
    let all_fixtures = parse_fixtures(bytes, fx_sec, &standings_by_idx);

    let mut groups: HashMap<u16, Vec<SaveStandingRow>> = HashMap::new();
    for row in standing_rows {
        groups.entry(row.group_id).or_default().push(row);
    }

    let mut fx_by_comp: HashMap<u16, Vec<SaveFixture>> = HashMap::new();
    for fx in all_fixtures {
        fx_by_comp.entry(fx.comp_obj_id).or_default().push(fx);
    }

    let mut leagues = Vec::new();
    let mut rejected_reasons = Vec::new();

    for (group_id, mut rows) in groups {
        let Some(comp_node) = find_ancestor_comp(group_id, &comp_map) else {
            continue;
        };
        let Some(ea_league_id) = parse_ea_league_id_from_code(&comp_node.code) else {
            continue;
        };
        // Solo nos interesan las tablas principales de liga/fase liga (>= 8 clubes)
        // o las copas/supercopas conocidas con fixtures reales:
        // C208 = Copa del Rey, C225 = Supercopa de España, C232 = UEFA Super Cup.
        let is_known_cup = matches!(ea_league_id, 208 | 225 | 232);
        let max_played = rows.iter().map(|r| r.played).max().unwrap_or(0);
        let comp_fx = fx_by_comp.get(&comp_node.id).cloned().unwrap_or_default();
        let played_fx = comp_fx.iter().filter(|f| f.played).count();

        if !is_known_cup && (rows.len() < 8 || (max_played == 0 && played_fx == 0)) {
            continue;
        }
        if is_known_cup && comp_fx.is_empty() {
            continue;
        }

        // Comprobar que no haya team_id duplicados dentro del mismo grupo
        let mut seen = HashSet::with_capacity(rows.len());
        let mut has_dup = false;
        for r in &rows {
            if !seen.insert(r.team_id) {
                has_dup = true;
                break;
            }
        }
        if has_dup {
            rejected_reasons.push(format!(
                "{} (grp={group_id}): team_id duplicado",
                comp_node.code
            ));
            continue;
        }

        rows.sort_by(|a, b| {
            b.pts
                .cmp(&a.pts)
                .then_with(|| b.gd.cmp(&a.gd))
                .then_with(|| b.gf.cmp(&a.gf))
                .then_with(|| a.team_id.cmp(&b.team_id))
        });

        // Filtrar fixtures de este grupo (o toda la copa si es C208)
        let league_fixtures: Vec<SaveFixture> = if is_known_cup {
            comp_fx
        } else {
            comp_fx
                .into_iter()
                .filter(|f| f.group_id == Some(group_id) || rows.len() == 36)
                .collect()
        };

        leagues.push(SaveLeagueStanding {
            ea_league_id,
            comp_code: comp_node.code.clone(),
            comp_obj_id: comp_node.id,
            group_id,
            max_played,
            teams: rows,
            fixtures: league_fixtures,
        });
    }

    // Deduplicar si una misma competición (p. ej. UEFA C223/C224/C226) tiene varios grupos:
    // nos quedamos con la fase liga (mayor max_played y mayor número de equipos).
    let mut best_by_lid: HashMap<i64, SaveLeagueStanding> = HashMap::new();
    for lg in leagues {
        match best_by_lid.get(&lg.ea_league_id) {
            Some(existing)
                if existing.max_played > lg.max_played
                    || (existing.max_played == lg.max_played
                        && existing.teams.len() >= lg.teams.len()) => {}
            _ => {
                best_by_lid.insert(lg.ea_league_id, lg);
            }
        }
    }

    let mut final_leagues: Vec<SaveLeagueStanding> = best_by_lid.into_values().collect();
    final_leagues.sort_by_key(|l| l.ea_league_id);

    Ok(ParsedCareerSave {
        path,
        size_bytes,
        mtime_unix,
        content_hash: fnv1a_64_hex(bytes),
        leagues: final_leagues,
        rejected_reasons,
        release_clauses: parse_release_clauses(bytes),
        player_values: parse_player_values(bytes),
    })
}

/// Carpeta por defecto de guardados de EA FC 25 en Windows (`%LOCALAPPDATA%\EA SPORTS FC 25\settings`).
pub fn find_latest_career_save() -> Option<(PathBuf, u64, u64)> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    let dir = PathBuf::from(local).join("EA SPORTS FC 25").join("settings");
    let entries = fs::read_dir(&dir).ok()?;
    let mut best: Option<(PathBuf, u64, u64)> = None;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !fname.starts_with("ManagerCareer") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let size = meta.len();
        if size == 0 || size > MAX_SAVE_BYTES {
            continue;
        }
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if best.as_ref().map(|b| mtime > b.2).unwrap_or(true) {
            best = Some((p, size, mtime));
        }
    }
    best
}

fn open_shared_readonly(path: &Path) -> std::io::Result<File> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE = 0x07
        // Garantiza no bloquear nunca al juego si guarda mientras leemos.
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0x07)
            .open(path)
    }
    #[cfg(not(target_os = "windows"))]
    {
        File::open(path)
    }
}

struct SaveCache {
    path: PathBuf,
    size_bytes: u64,
    mtime_unix: u64,
    parsed: ParsedCareerSave,
}

fn cache() -> &'static Mutex<Option<SaveCache>> {
    static CACHE: OnceLock<Mutex<Option<SaveCache>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

/// Lee (con caché por ruta/tamaño/fecha) el `ManagerCareer*` más reciente de EA FC 25 en solo lectura.
/// Reintenta una vez si el juego está escribiendo el archivo en ese instante.
pub fn read_latest_career_save_cached() -> Option<ParsedCareerSave> {
    let (path, size, mtime) = find_latest_career_save()?;
    if let Ok(guard) = cache().lock() {
        if let Some(c) = guard.as_ref() {
            if c.path == path && c.size_bytes == size && c.mtime_unix == mtime {
                return Some(c.parsed.clone());
            }
        }
    }

    let mut bytes = Vec::with_capacity(size as usize);
    let mut read_ok = false;
    for attempt in 0..3 {
        bytes.clear();
        let before = fs::metadata(&path).ok().map(|m| {
            let mt = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            (m.len(), mt)
        });
        if let Ok(mut f) = open_shared_readonly(&path) {
            if f.read_to_end(&mut bytes).is_ok() && !bytes.is_empty() {
                let after = fs::metadata(&path).ok().map(|m| {
                    let mt = m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    (m.len(), mt)
                });
                // Descartar y reintentar si EA FC 25 modificó el archivo durante la lectura.
                if before.is_some() && before == after && Some(bytes.len() as u64) == before.map(|b| b.0) {
                    read_ok = true;
                    break;
                }
            }
        }
        if attempt < 2 {
            std::thread::sleep(Duration::from_millis(150));
        }
    }
    if !read_ok {
        crate::logger::info("fc25_save", format!("no se pudo abrir {} en solo lectura", path.display()));
        return None;
    }

    match parse_career_save_bytes(&bytes, path.clone(), size, mtime) {
        Ok(parsed) => {
            crate::logger::info(
                "fc25_save",
                format!(
                    "save leído {} (hash={} mtime={mtime}): {} competiciones reales, {} rechazadas",
                    path.file_name().and_then(|n| n.to_str()).unwrap_or("?"),
                    parsed.content_hash,
                    parsed.leagues.len(),
                    parsed.rejected_reasons.len(),
                ),
            );
            if let Ok(mut guard) = cache().lock() {
                *guard = Some(SaveCache {
                    path,
                    size_bytes: size,
                    mtime_unix: mtime,
                    parsed: parsed.clone(),
                });
            }
            Some(parsed)
        }
        Err(err) => {
            crate::logger::info(
                "fc25_save",
                format!("save rechazado (fail-closed) {}: {err}", path.display()),
            );
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_section_hdr(out: &mut Vec<u8>, name: &str) {
        out.extend_from_slice(&(name.len() as u32).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
    }

    fn push_comp_rec(out: &mut Vec<u8>, idx: u16, id: u16, level: u8, parent: u16, code: &str) {
        let mut rec = [0u8; COMPAVG_STRIDE];
        rec[0] = 0x01;
        rec[1] = 0x01;
        rec[2..4].copy_from_slice(&idx.to_le_bytes());
        rec[4] = 0xff;
        rec[5..7].copy_from_slice(&id.to_le_bytes());
        rec[7] = level;
        rec[8..10].copy_from_slice(&parent.to_le_bytes());
        let cb = code.as_bytes();
        rec[10..10 + cb.len().min(7)].copy_from_slice(&cb[..cb.len().min(7)]);
        out.extend_from_slice(&rec);
    }

    fn push_standing_rec(
        out: &mut Vec<u8>,
        idx: u16,
        group_id: u16,
        team_id: i32,
        hw: u8,
        hd: u8,
        hl: u8,
        hgf: u8,
        hga: u8,
        aw: u8,
        ad: u8,
        al: u8,
        agf: u8,
        aga: u8,
        pts: u8,
    ) {
        let mut rec = [0u8; STAGADV_STRIDE];
        rec[0] = 0x01;
        rec[1] = 0x01;
        rec[2..4].copy_from_slice(&idx.to_le_bytes());
        rec[4] = 0xff;
        rec[5..7].copy_from_slice(&group_id.to_le_bytes());
        rec[7..11].copy_from_slice(&team_id.to_le_bytes());
        rec[12] = hw;
        rec[13] = hd;
        rec[14] = hl;
        rec[15] = hgf;
        rec[16] = hga;
        rec[17] = aw;
        rec[18] = ad;
        rec[19] = al;
        rec[20] = agf;
        rec[21] = aga;
        rec[22] = pts;
        out.extend_from_slice(&rec);
    }

    fn push_fixture_rec(
        out: &mut Vec<u8>,
        idx: u16,
        comp_id: u16,
        round: u8,
        date: u32,
        time: u16,
        h_idx: u16,
        hg: u8,
        a_idx: u16,
        ag: u8,
        dec: u8,
    ) {
        let mut rec = [0u8; FIXTURE_STRIDE];
        rec[0] = 0x01;
        rec[1] = 0x01;
        rec[2..4].copy_from_slice(&idx.to_le_bytes());
        rec[4] = 0xff;
        rec[5..7].copy_from_slice(&comp_id.to_le_bytes());
        rec[7] = round;
        rec[8..12].copy_from_slice(&date.to_le_bytes());
        rec[12..14].copy_from_slice(&time.to_le_bytes());
        rec[14..16].copy_from_slice(&h_idx.to_le_bytes());
        rec[16] = hg;
        rec[17] = 0xff;
        rec[18..20].copy_from_slice(&a_idx.to_le_bytes());
        rec[20] = ag;
        rec[21] = 0xff;
        rec[22] = dec;
        out.extend_from_slice(&rec);
    }

    #[test]
    fn parses_synthetic_fc25_save_and_ignores_zero_played_league() {
        let mut buf = Vec::new();
        push_section_hdr(&mut buf, "compavg");
        push_comp_rec(&mut buf, 0, 100, 3, 0xffff, "C53");
        push_comp_rec(&mut buf, 1, 101, 5, 100, "G1");
        push_comp_rec(&mut buf, 2, 200, 3, 0xffff, "C19");
        push_comp_rec(&mut buf, 3, 201, 5, 200, "G1");

        push_section_hdr(&mut buf, "stagadv");
        for i in 0..8u16 {
            push_standing_rec(&mut buf, i, 101, 240 + i as i32, 1, 0, 0, 2, 0, 0, 1, 0, 1, 1, 4);
        }
        // Liga C19 sin partidos jugados (maxPJ=0) -> NO debe devolverse
        for i in 0..8u16 {
            push_standing_rec(&mut buf, 10 + i, 201, 21 + i as i32, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0);
        }

        push_section_hdr(&mut buf, "teams");
        push_fixture_rec(&mut buf, 0, 100, 1, 20411222, 1800, 0, 2, 1, 1, 1);

        let parsed = parse_career_save_bytes(&buf, PathBuf::from("synthetic"), buf.len() as u64, 100)
            .expect("should parse synthetic save");
        assert_eq!(parsed.leagues.len(), 1);
        let lg = &parsed.leagues[0];
        assert_eq!(lg.ea_league_id, 53);
        assert_eq!(lg.teams.len(), 8);
        assert_eq!(lg.max_played, 2);
        assert_eq!(lg.fixtures.len(), 1);
        assert_eq!(lg.fixtures[0].home_goals, Some(2));
        assert_eq!(lg.fixtures[0].away_goals, Some(1));
    }

    #[test]
    fn rejects_corrupt_and_truncated_bytes_without_panic() {
        assert!(parse_career_save_bytes(b"", PathBuf::from("empty"), 0, 0).is_err());
        assert!(parse_career_save_bytes(b"random garbage bytes", PathBuf::from("bad"), 20, 0).is_err());
        let mut buf = Vec::new();
        push_section_hdr(&mut buf, "compavg");
        push_section_hdr(&mut buf, "stagadv");
        push_section_hdr(&mut buf, "teams");
        assert!(parse_career_save_bytes(&buf, PathBuf::from("empty_secs"), buf.len() as u64, 0).is_err());
    }

    #[test]
    fn source_priority_ram_over_save_over_sim_and_zero_played_never_overwrites() {
        // Save con maxPJ=0 nunca pisa datos reales ni simulación
        assert!(!should_apply_source(StandingSource::Ram, 16, 160, 160, StandingSource::Save, 0, 0, 0));
        assert!(!should_apply_source(StandingSource::Simulation, 15, 150, 150, StandingSource::Save, 0, 0, 0));
        // Save real sí pisa simulación
        assert!(should_apply_source(StandingSource::Simulation, 15, 150, 150, StandingSource::Save, 6, 130, 211));
        // RAM más reciente pisa save viejo
        assert!(should_apply_source(StandingSource::Save, 17, 170, 380, StandingSource::Ram, 18, 0, 0));
        // Save más antiguo NO pisa RAM más reciente
        assert!(!should_apply_source(StandingSource::Ram, 18, 180, 380, StandingSource::Save, 17, 170, 380));
        // Save con más partidos jugados con detalle SÍ completa RAM
        assert!(should_apply_source(StandingSource::Ram, 18, 177, 380, StandingSource::Save, 18, 180, 380));
        // Save con misma ronda jugada pero más partidos programados (ej. Dieciseisavos Copa del Rey) SÍ completa RAM
        assert!(should_apply_source(StandingSource::Ram, 1, 10, 10, StandingSource::Save, 1, 10, 43));
    }

    #[test]
    fn copa_del_rey_16_round_of_32_fixtures_are_kept_without_duplicates() {
        let mut buf = Vec::new();
        push_section_hdr(&mut buf, "compavg");
        push_comp_rec(&mut buf, 0, 1233, 3, 0xffff, "C208");
        push_comp_rec(&mut buf, 1, 1250, 5, 1233, "G1");
        push_comp_rec(&mut buf, 2, 1263, 5, 1233, "G2");

        push_section_hdr(&mut buf, "stagadv");
        // Ronda 1 (2 equipos, 1 PJ) + 32 equipos para 16 Dieciseisavos (0 PJ)
        push_standing_rec(&mut buf, 0, 1250, 500, 1, 0, 0, 2, 1, 0, 0, 0, 0, 0, 3);
        push_standing_rec(&mut buf, 1, 1250, 501, 0, 0, 0, 0, 0, 0, 0, 1, 1, 2, 0);
        for i in 0..32u16 {
            push_standing_rec(&mut buf, 2 + i, 1263, 600 + i as i32, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0);
        }

        push_section_hdr(&mut buf, "teams");
        // 1 partido jugado de Ronda 1 (diciembre)
        push_fixture_rec(&mut buf, 0, 1233, 1, 20411203, 1900, 0, 2, 1, 1, 1);
        // 16 partidos sin jugar de Dieciseisavos (enero)
        for i in 0..16u16 {
            push_fixture_rec(
                &mut buf,
                1 + i,
                1233,
                1,
                20420105,
                2000,
                2 + i * 2,
                0xff,
                3 + i * 2,
                0xff,
                0,
            );
        }

        let parsed = parse_career_save_bytes(&buf, PathBuf::from("synthetic_copa"), buf.len() as u64, 200)
            .expect("should parse synthetic copa save");
        let copa = parsed.leagues.iter().find(|l| l.ea_league_id == 208).expect("C208 present");
        let jan_r32: Vec<_> = copa
            .fixtures
            .iter()
            .filter(|f| f.date_int == 20420105)
            .collect();
        assert_eq!(copa.fixtures.len(), 17);
        assert_eq!(jan_r32.len(), 16);
    }

    #[test]
    fn parses_release_clauses_and_player_values_defensively() {
        let mut buf = vec![0u8; 64];
        buf.extend_from_slice(b"\x04\x00\x00\x00mclp");
        buf.extend_from_slice(&[0x01, 0x01, 0x01, 0x0a, 0, 0, 0]); // cabecera ruidosa previa
        for i in 0..25i32 {
            buf.extend_from_slice(&[0x01, 0x01]);
            buf.extend_from_slice(&(463_590 + i).to_le_bytes());
            buf.extend_from_slice(&240i32.to_le_bytes());
            buf.extend_from_slice(&(119_900_000 + i * 1000).to_le_bytes());
        }
        buf.extend_from_slice(&[0x01, 0x01, 0, 0, 0, 0]); // fin de racha
        buf.extend_from_slice(b"\x04\x00\x00\x00mlvp\x01\x01\x01");
        buf.extend_from_slice(&2u32.to_le_bytes());
        for (pid, val) in [(463_590i32, 65_000_000i32), (30_001, 124_000_000)] {
            buf.push(0x01);
            buf.extend_from_slice(&pid.to_le_bytes());
            buf.extend_from_slice(&val.to_le_bytes());
        }
        let clauses = parse_release_clauses(&buf);
        assert_eq!(clauses.len(), 25);
        assert_eq!(clauses[0], SaveReleaseClause { player_id: 463_590, team_id: 240, amount: 119_900_000 });
        assert_eq!(parse_player_values(&buf), vec![(463_590, 65_000_000), (30_001, 124_000_000)]);
        // Datos corruptos/truncados: vacío, sin panics
        assert!(parse_release_clauses(&buf[..90]).is_empty());
        assert!(parse_player_values(&buf[..buf.len() - 4]).is_empty());
        assert!(parse_release_clauses(&[]).is_empty());
    }

    #[test]
    fn parses_penalty_shootout_supercopa_final_dec_code_3() {
        let mut buf = Vec::new();
        push_section_hdr(&mut buf, "compavg");
        push_comp_rec(&mut buf, 0, 1225, 3, 0xffff, "C225");
        push_comp_rec(&mut buf, 1, 1226, 5, 1225, "G1");

        push_section_hdr(&mut buf, "stagadv");
        push_standing_rec(&mut buf, 0, 1226, 240, 0, 1, 0, 1, 1, 0, 0, 0, 0, 0, 1);
        push_standing_rec(&mut buf, 1, 1226, 243, 0, 0, 0, 0, 0, 0, 1, 0, 1, 1, 1);

        push_section_hdr(&mut buf, "teams");
        // Final Supercopa 12/01/2042: Atlético (240) 1-1 Real Madrid (243), penaltis 3-4 (dec_code = 3)
        let mut rec = [0u8; FIXTURE_STRIDE];
        rec[0] = 0x01;
        rec[1] = 0x01;
        rec[2..4].copy_from_slice(&0u16.to_le_bytes());
        rec[4] = 0xff;
        rec[5..7].copy_from_slice(&1225u16.to_le_bytes());
        rec[7] = 1;
        rec[8..12].copy_from_slice(&20420112u32.to_le_bytes());
        rec[12..14].copy_from_slice(&2100u16.to_le_bytes());
        rec[14..16].copy_from_slice(&0u16.to_le_bytes());
        rec[16] = 1; // home_goals = 1
        rec[17] = 3; // pen_home = 3
        rec[18..20].copy_from_slice(&1u16.to_le_bytes());
        rec[20] = 1; // away_goals = 1
        rec[21] = 4; // pen_away = 4
        rec[22] = 3; // dec_code = 3 (penalties)
        buf.extend_from_slice(&rec);

        let parsed = parse_career_save_bytes(&buf, PathBuf::from("synthetic_supercopa"), buf.len() as u64, 300)
            .expect("should parse supercopa shootout");
        let sc = parsed.leagues.iter().find(|l| l.ea_league_id == 225).expect("C225 present");
        assert_eq!(sc.fixtures.len(), 1);
        let fx = &sc.fixtures[0];
        assert_eq!(fx.home_goals, Some(1));
        assert_eq!(fx.away_goals, Some(1));
        assert_eq!(fx.pen_home, Some(3));
        assert_eq!(fx.pen_away, Some(4));
        assert_eq!(fx.winner_team_id, Some(243));
    }
}
