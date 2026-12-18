//! Simulador determinista de ligas extranjeras para Touchline FC.
//!
//! Genera calendario round-robin (ida y vuelta), resultados por xG/Poisson,
//! clasificación, goleadores, asistentes, porterías a cero, tarjetas y notas
//! usando los clubes y futbolistas reales de SQLite, con rachas individuales
//! buenas/malas para evitar que siempre marque el mismo jugador.

use std::collections::{BTreeMap, HashMap};

use crate::bridge::{
    LiveLeagueFixture, LiveLeagueLeaderItem, LiveLeagueLeaders, LiveLeagueStanding,
    LiveStandingTeam,
};
use crate::engine::rng::{hash_str, Rng};

#[derive(Debug, Clone)]
pub struct SimPlayerInput {
    pub ea_player_id: i64,
    pub name: String,
    pub ea_team_id: i64,
    pub ovr: i64,
    pub position_id: i64,
}

#[derive(Debug, Clone)]
pub struct SimTeamInput {
    pub ea_team_id: i64,
    pub name: String,
    pub fallback_ovr: i64,
    pub players: Vec<SimPlayerInput>,
}

#[derive(Debug, Clone)]
struct TeamStrength {
    attack: f64,
    defense: f64,
    xi: Vec<SimPlayerInput>,
    gk: Option<SimPlayerInput>,
}

fn pos_bucket(pos_id: i64) -> &'static str {
    match pos_id {
        0 => "GK",
        1..=8 => "DEF",
        9..=19 => "MID",
        _ => "ATT",
    }
}

fn compute_team_strength(team: &SimTeamInput) -> TeamStrength {
    let mut sorted = team.players.clone();
    sorted.sort_by(|a, b| b.ovr.cmp(&a.ovr));

    let gk = sorted
        .iter()
        .find(|p| pos_bucket(p.position_id) == "GK")
        .cloned();

    let mut xi: Vec<SimPlayerInput> = Vec::with_capacity(11);
    if let Some(ref g) = gk {
        xi.push(g.clone());
    }
    for p in &sorted {
        if xi.len() >= 11 {
            break;
        }
        if gk.as_ref().map(|g| g.ea_player_id) != Some(p.ea_player_id) {
            xi.push(p.clone());
        }
    }

    let avg_ovr = |bucket: &str, fallback: f64| -> f64 {
        let vals: Vec<f64> = xi
            .iter()
            .filter(|p| pos_bucket(p.position_id) == bucket)
            .map(|p| p.ovr as f64)
            .collect();
        if vals.is_empty() {
            fallback
        } else {
            vals.iter().sum::<f64>() / vals.len() as f64
        }
    };

    let fallback = (team.fallback_ovr as f64).clamp(55.0, 92.0);
    let overall_avg = if xi.is_empty() {
        fallback
    } else {
        let p_avg = xi.iter().map(|p| p.ovr as f64).sum::<f64>() / xi.len() as f64;
        if xi.len() >= 11 {
            p_avg * 0.80 + fallback * 0.20
        } else {
            let w = xi.len() as f64 / 11.0;
            p_avg * w + fallback * (1.0 - w)
        }
    };

    let att_raw = avg_ovr("ATT", overall_avg) * 0.65 + avg_ovr("MID", overall_avg) * 0.35;
    let def_raw = avg_ovr("DEF", overall_avg) * 0.55
        + gk.as_ref().map(|g| g.ovr as f64).unwrap_or(overall_avg) * 0.25
        + avg_ovr("MID", overall_avg) * 0.20;
    let att = (att_raw * 0.55 + overall_avg * 0.45).clamp(55.0, 95.0);
    let def = (def_raw * 0.55 + overall_avg * 0.45).clamp(55.0, 95.0);

    TeamStrength {
        attack: att,
        defense: def,
        xi,
        gk,
    }
}

/// Racha determinista por temporada + bloque de jornadas: permite temporadas flojas o explosivas.
fn player_streak_factor(season_label: &str, player_id: i64, matchday: i64) -> f64 {
    let season_h = hash_str(&format!("pseason:{season_label}:{player_id}"));
    let season_mult = 0.65 + ((season_h % 1000) as f64 / 1000.0) * 0.80; // 0.65..1.45
    let block = (matchday - 1) / 5;
    let h = hash_str(&format!("pstreak:{season_label}:{player_id}:{block}"));
    let u = (h % 1000) as f64 / 1000.0; // 0..1
    let block_mult = 0.55 + u * 1.00; // 0.55..1.55
    season_mult * block_mult
}

fn team_form_delta(season_label: &str, team_id: i64, matchday: i64) -> f64 {
    let season_h = hash_str(&format!("tseason:{season_label}:{team_id}"));
    let season_u = (season_h % 1000) as f64 / 1000.0;
    let season_bias = (season_u - 0.5) * 0.08;
    let block = (matchday - 1) / 4;
    let h = hash_str(&format!("tform:{season_label}:{team_id}:{block}"));
    let u = (h % 1000) as f64 / 1000.0;
    season_bias + (u - 0.5) * 0.10
}

/// Convierte un día offset desde el 16 de agosto de `season_start_year` en (day, month, year, date_int).
fn season_day_to_date(season_start_year: i64, day_offset: i64) -> (i64, i64, i64, i64) {
    // Calendario simple sin bisiestos complejos (suficiente y exacto para jornadas)
    let mut y = season_start_year;
    let mut m = 8_i64;
    let mut d = 16_i64 + day_offset;
    let days_in_month = |year: i64, month: i64| -> i64 {
        match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => {
                if (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0) {
                    29
                } else {
                    28
                }
            }
            _ => 30,
        }
    };
    loop {
        let dim = days_in_month(y, m);
        if d <= dim {
            break;
        }
        d -= dim;
        m += 1;
        if m > 12 {
            m = 1;
            y += 1;
        }
    }
    (d, m, y, y * 10000 + m * 100 + d)
}

/// Genera calendario round-robin (método Berger) para `N` equipos.
fn generate_round_robin(teams: &[SimTeamInput], season_label: &str) -> Vec<(i64, usize, usize)> {
    let mut idxs: Vec<usize> = (0..teams.len()).collect();
    // Barajar orden inicial de forma determinista por temporada+liga
    let mut rng = Rng::new(hash_str(&format!("sched:{season_label}:{}", teams.len())));
    for i in (1..idxs.len()).rev() {
        let j = (rng.next_u64() as usize) % (i + 1);
        idxs.swap(i, j);
    }
    let has_bye = idxs.len() % 2 == 1;
    if has_bye {
        idxs.push(usize::MAX);
    }
    let n = idxs.len();
    let rounds_half = n - 1;
    let mut pairs: Vec<(i64, usize, usize)> = Vec::new();

    let mut rot = idxs;
    for r in 0..rounds_half {
        let md1 = (r + 1) as i64;
        let md2 = (r + 1 + rounds_half) as i64;
        for i in 0..(n / 2) {
            let a = rot[i];
            let b = rot[n - 1 - i];
            if a == usize::MAX || b == usize::MAX {
                continue;
            }
            let (home, away) = if (r + i) % 2 == 0 { (a, b) } else { (b, a) };
            pairs.push((md1, home, away));
            pairs.push((md2, away, home));
        }
        // Rotar manteniendo fijo rot[0]
        let last = rot.pop().unwrap();
        rot.insert(1, last);
    }
    pairs.sort_by_key(|x| x.0);
    pairs
}

fn pick_weighted<'a>(
    candidates: &[(&'a SimPlayerInput, f64)],
    rng: &mut Rng,
) -> Option<&'a SimPlayerInput> {
    let total: f64 = candidates.iter().map(|(_, w)| (*w).max(0.0)).sum();
    if total <= 0.0 {
        return candidates.first().map(|(p, _)| *p);
    }
    let mut roll = rng.next_f64() * total;
    for (p, w) in candidates {
        let wt = (*w).max(0.0);
        if roll <= wt {
            return Some(*p);
        }
        roll -= wt;
    }
    candidates.last().map(|(p, _)| *p)
}

#[derive(Debug, Clone)]
pub struct SimPlayerSeasonStat {
    pub ea_player_id: i64,
    pub player_name: String,
    pub ea_team_id: i64,
    pub team_name: String,
    pub ovr: i64,
    pub apps: i64,
    pub minutes_played: i64,
    pub goals: i64,
    pub assists: i64,
    pub xg: f64,
    pub avg_rating: f64,
    pub yellow_cards: i64,
    pub red_cards: i64,
    pub clean_sheets: i64,
}

#[derive(Debug, Clone)]
pub struct SimLeagueResult {
    pub standing: LiveLeagueStanding,
    pub player_stats: Vec<SimPlayerSeasonStat>,
}

#[derive(Default)]
struct PlayerAcc {
    name: String,
    team_id: i64,
    team_name: String,
    ovr: i64,
    apps: i64,
    goals: i64,
    assists: i64,
    clean_sheets: i64,
    yellows: i64,
    reds: i64,
    rating_sum: f64,
}

pub fn simulate_league(
    league_id: i64,
    league_name: &str,
    season_label: &str,
    current_date_int: i64,
    teams: &[SimTeamInput],
) -> Option<LiveLeagueStanding> {
    simulate_league_with_stats(league_id, league_name, season_label, current_date_int, teams)
        .map(|r| r.standing)
}

pub fn simulate_league_with_stats(
    league_id: i64,
    league_name: &str,
    season_label: &str,
    current_date_int: i64,
    teams: &[SimTeamInput],
) -> Option<SimLeagueResult> {
    if teams.len() < 4 {
        return None;
    }
    let season_start_year: i64 = season_label
        .split('/')
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(2025);

    let strengths: HashMap<i64, TeamStrength> = teams
        .iter()
        .map(|t| (t.ea_team_id, compute_team_strength(t)))
        .collect();

    let total_rounds = (teams.len() - 1 + (teams.len() % 2)) * 2;
    let total_days_span = 280.0_f64; // mediados de agosto a finales de mayo

    let schedule = generate_round_robin(teams, &format!("{season_label}:{league_id}"));

    let mut table: BTreeMap<i64, LiveStandingTeam> = teams
        .iter()
        .map(|t| {
            (
                t.ea_team_id,
                LiveStandingTeam {
                    team_id: t.ea_team_id,
                    name: t.name.clone(),
                    pos: 0,
                    played: 0,
                    won: 0,
                    drawn: 0,
                    lost: 0,
                    gf: 0,
                    ga: 0,
                    gd: 0,
                    pts: 0,
                },
            )
        })
        .collect();

    let mut p_acc: HashMap<i64, PlayerAcc> = HashMap::new();
    let mut fixtures: Vec<LiveLeagueFixture> = Vec::with_capacity(schedule.len());

    for (idx, &(md, h_idx, a_idx)) in schedule.iter().enumerate() {
        let home = &teams[h_idx];
        let away = &teams[a_idx];
        let day_offset = (((md - 1) as f64 / (total_rounds.max(2) - 1) as f64) * total_days_span)
            .round() as i64;
        let (day, month, year, date_int) = season_day_to_date(season_start_year, day_offset);
        let played = current_date_int > 0 && date_int <= current_date_int;

        if !played {
            fixtures.push(LiveLeagueFixture {
                matchday: md,
                day,
                month,
                year,
                date_int,
                match_time: Some("16:00".to_string()),
                home_team_id: home.ea_team_id,
                away_team_id: away.ea_team_id,
                home_name: home.name.clone(),
                away_name: away.name.clone(),
                home_goals: None,
                away_goals: None,
                played: false,
            });
            continue;
        }

        let hs = &strengths[&home.ea_team_id];
        let aws = &strengths[&away.ea_team_id];
        let diff_h = hs.attack - aws.defense;
        let diff_a = aws.attack - hs.defense;
        let lam_h = (1.58 + diff_h / 4.8
            + team_form_delta(season_label, home.ea_team_id, md))
        .clamp(0.45, 4.4);
        let lam_a = (1.32 + diff_a / 4.8
            + team_form_delta(season_label, away.ea_team_id, md))
        .clamp(0.38, 4.0);

        let seed = hash_str(&format!(
            "simfx:{season_label}:{league_id}:{md}:{}:{}:{idx}",
            home.ea_team_id, away.ea_team_id
        ));
        let mut rng = Rng::new(seed);
        let hg = rng.poisson(lam_h).min(7);
        let ag = rng.poisson(lam_a).min(7);

        // Actualizar clasificación
        if let Some(ht) = table.get_mut(&home.ea_team_id) {
            ht.played += 1;
            ht.gf += hg;
            ht.ga += ag;
            ht.gd = ht.gf - ht.ga;
            if hg > ag {
                ht.won += 1;
                ht.pts += 3;
            } else if hg == ag {
                ht.drawn += 1;
                ht.pts += 1;
            } else {
                ht.lost += 1;
            }
        }
        if let Some(at) = table.get_mut(&away.ea_team_id) {
            at.played += 1;
            at.gf += ag;
            at.ga += hg;
            at.gd = at.gf - at.ga;
            if ag > hg {
                at.won += 1;
                at.pts += 3;
            } else if ag == hg {
                at.drawn += 1;
                at.pts += 1;
            } else {
                at.lost += 1;
            }
        }

        // Simular estadísticas individuales para ambos equipos
        for (team_ref, tstr, gf, ga) in [
            (home, hs, hg, ag),
            (away, aws, ag, hg),
        ] {
            let mut match_goals: HashMap<i64, i64> = HashMap::new();
            let mut match_assists: HashMap<i64, i64> = HashMap::new();

            let goal_weights: Vec<(&SimPlayerInput, f64)> = tstr
                .xi
                .iter()
                .map(|p| {
                    let b = pos_bucket(p.position_id);
                    let base = match b {
                        "ATT" => 5.2,
                        "MID" => 1.7,
                        "DEF" => 0.32,
                        _ => 0.0,
                    };
                    let ovr_factor = ((p.ovr - 55).max(5) as f64 / 20.0).powf(1.55);
                    let streak = player_streak_factor(season_label, p.ea_player_id, md);
                    (p, base * ovr_factor * streak)
                })
                .collect();

            let assist_weights: Vec<(&SimPlayerInput, f64)> = tstr
                .xi
                .iter()
                .map(|p| {
                    let b = pos_bucket(p.position_id);
                    let base = match p.position_id {
                        18 | 23 | 27 => 4.2, // MCO / ED / EI
                        14 | 12 | 16 => 3.0, // MC / MD / MI
                        _ if b == "ATT" => 2.3,
                        _ if b == "DEF" => 0.85,
                        _ => 0.0,
                    };
                    let ovr_factor = ((p.ovr - 55).max(5) as f64 / 20.0).powf(1.35);
                    let streak = player_streak_factor(season_label, p.ea_player_id + 17, md);
                    (p, base * ovr_factor * streak)
                })
                .collect();

            for _ in 0..gf {
                if let Some(scorer) = pick_weighted(&goal_weights, &mut rng) {
                    *match_goals.entry(scorer.ea_player_id).or_insert(0) += 1;
                    if rng.next_f64() < 0.72 {
                        let filtered: Vec<(&SimPlayerInput, f64)> = assist_weights
                            .iter()
                            .copied()
                            .filter(|(p, _)| p.ea_player_id != scorer.ea_player_id)
                            .collect();
                        if let Some(assister) = pick_weighted(&filtered, &mut rng) {
                            *match_assists.entry(assister.ea_player_id).or_insert(0) += 1;
                        }
                    }
                }
            }

            let gk_id = tstr.gk.as_ref().map(|g| g.ea_player_id);
            for p in &tstr.xi {
                let acc = p_acc.entry(p.ea_player_id).or_insert_with(|| PlayerAcc {
                    name: p.name.clone(),
                    team_id: team_ref.ea_team_id,
                    team_name: team_ref.name.clone(),
                    ovr: p.ovr,
                    ..Default::default()
                });
                acc.apps += 1;
                let g = *match_goals.get(&p.ea_player_id).unwrap_or(&0);
                let a = *match_assists.get(&p.ea_player_id).unwrap_or(&0);
                acc.goals += g;
                acc.assists += a;
                if ga == 0 && gk_id == Some(p.ea_player_id) {
                    acc.clean_sheets += 1;
                }
                let card_roll = rng.next_f64();
                let y_prob = match pos_bucket(p.position_id) {
                    "DEF" => 0.17,
                    "MID" => 0.14,
                    "ATT" => 0.08,
                    _ => 0.02,
                };
                if card_roll < 0.004 {
                    acc.reds += 1;
                } else if card_roll < y_prob {
                    acc.yellows += 1;
                }

                let base_rat = if gf > ga {
                    6.95
                } else if gf == ga {
                    6.55
                } else {
                    6.15
                };
                let cs_bonus = if ga == 0 && matches!(pos_bucket(p.position_id), "GK" | "DEF") {
                    0.45
                } else {
                    0.0
                };
                let rat = (base_rat
                    + (g as f64) * 0.85
                    + (a as f64) * 0.55
                    + cs_bonus
                    + (rng.next_f64() - 0.5) * 0.7)
                    .clamp(5.0, 9.8);
                acc.rating_sum += rat;
            }
        }

        fixtures.push(LiveLeagueFixture {
            matchday: md,
            day,
            month,
            year,
            date_int,
            match_time: Some("16:00".to_string()),
            home_team_id: home.ea_team_id,
            away_team_id: away.ea_team_id,
            home_name: home.name.clone(),
            away_name: away.name.clone(),
            home_goals: Some(hg),
            away_goals: Some(ag),
            played: true,
        });
    }

    let mut ranked: Vec<LiveStandingTeam> = table.into_values().collect();
    ranked.sort_by(|a, b| {
        b.pts
            .cmp(&a.pts)
            .then_with(|| b.gd.cmp(&a.gd))
            .then_with(|| b.gf.cmp(&a.gf))
            .then_with(|| a.name.cmp(&b.name))
    });
    for (idx, t) in ranked.iter_mut().enumerate() {
        t.pos = (idx + 1) as i64;
    }

    let build_list = |extract: fn(&PlayerAcc) -> Option<f64>| -> Vec<LiveLeagueLeaderItem> {
        let mut items: Vec<LiveLeagueLeaderItem> = p_acc
            .iter()
            .filter_map(|(&pid, acc)| {
                let v = extract(acc)?;
                Some(LiveLeagueLeaderItem {
                    player_id: pid,
                    name: acc.name.clone(),
                    team_id: acc.team_id,
                    team_name: acc.team_name.clone(),
                    apps: acc.apps,
                    value: v,
                })
            })
            .collect();
        items.sort_by(|a, b| {
            b.value
                .partial_cmp(&a.value)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.apps.cmp(&b.apps))
                .then_with(|| a.name.cmp(&b.name))
        });
        items
    };

    let leaders = LiveLeagueLeaders {
        scorers: build_list(|a| (a.goals > 0).then_some(a.goals as f64)),
        assisters: build_list(|a| (a.assists > 0).then_some(a.assists as f64)),
        clean_sheets: build_list(|a| (a.clean_sheets > 0).then_some(a.clean_sheets as f64)),
        yellows: build_list(|a| (a.yellows > 0).then_some(a.yellows as f64)),
        reds: build_list(|a| (a.reds > 0).then_some(a.reds as f64)),
        ratings: build_list(|a| {
            if a.apps > 0 {
                Some(((a.rating_sum / a.apps as f64) * 100.0).round() / 100.0)
            } else {
                None
            }
        }),
    };

    let player_stats: Vec<SimPlayerSeasonStat> = p_acc
        .iter()
        .filter(|(_, acc)| acc.apps > 0)
        .map(|(&pid, acc)| {
            let avg_rat = ((acc.rating_sum / acc.apps as f64) * 100.0).round() / 100.0;
            let xg = (((acc.goals as f64) * 0.88 + (acc.assists as f64) * 0.14) * 100.0).round() / 100.0;
            SimPlayerSeasonStat {
                ea_player_id: pid,
                player_name: acc.name.clone(),
                ea_team_id: acc.team_id,
                team_name: acc.team_name.clone(),
                ovr: acc.ovr,
                apps: acc.apps,
                minutes_played: acc.apps * 86,
                goals: acc.goals,
                assists: acc.assists,
                xg,
                avg_rating: avg_rat,
                yellow_cards: acc.yellows,
                red_cards: acc.reds,
                clean_sheets: acc.clean_sheets,
            }
        })
        .collect();

    Some(SimLeagueResult {
        standing: LiveLeagueStanding {
            league_id,
            league_name: league_name.to_string(),
            is_women: false,
            is_simulated: true,
            teams: ranked,
            leaders,
            fixtures,
        },
        player_stats,
    })
}

/// Simula una competición europea en formato Fase Liga (hasta 36 equipos, 8 jornadas).
pub fn simulate_euro_league_phase(
    league_id: i64,
    league_name: &str,
    season_label: &str,
    current_date_int: i64,
    teams: &[SimTeamInput],
) -> Option<SimLeagueResult> {
    if teams.len() < 8 {
        return None;
    }
    let season_start_year: i64 = season_label
        .split('/')
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(2025);

    // 8 fechas europeas desde mediados de septiembre hasta finales de enero (offset desde 16 Ago)
    const EURO_DAY_OFFSETS: [i64; 8] = [34, 48, 69, 83, 104, 118, 160, 167];
    let full_sched = generate_round_robin(teams, &format!("euro:{season_label}:{league_id}"));
    let max_rounds = 8_i64;
    let schedule: Vec<(i64, usize, usize)> = full_sched
        .into_iter()
        .filter(|(md, _, _)| *md <= max_rounds)
        .collect();

    let strengths: HashMap<i64, TeamStrength> = teams
        .iter()
        .map(|t| (t.ea_team_id, compute_team_strength(t)))
        .collect();

    let mut table: BTreeMap<i64, LiveStandingTeam> = teams
        .iter()
        .map(|t| {
            (
                t.ea_team_id,
                LiveStandingTeam {
                    team_id: t.ea_team_id,
                    name: t.name.clone(),
                    pos: 0,
                    played: 0,
                    won: 0,
                    drawn: 0,
                    lost: 0,
                    gf: 0,
                    ga: 0,
                    gd: 0,
                    pts: 0,
                },
            )
        })
        .collect();

    let mut p_acc: HashMap<i64, PlayerAcc> = HashMap::new();
    let mut fixtures: Vec<LiveLeagueFixture> = Vec::with_capacity(schedule.len());

    for (idx, &(md, h_idx, a_idx)) in schedule.iter().enumerate() {
        let home = &teams[h_idx];
        let away = &teams[a_idx];
        let day_offset = EURO_DAY_OFFSETS[(md as usize - 1).min(7)];
        let (day, month, year, date_int) = season_day_to_date(season_start_year, day_offset);
        let played = current_date_int > 0 && date_int <= current_date_int;

        if !played {
            fixtures.push(LiveLeagueFixture {
                matchday: md,
                day,
                month,
                year,
                date_int,
                match_time: Some("21:00".to_string()),
                home_team_id: home.ea_team_id,
                away_team_id: away.ea_team_id,
                home_name: home.name.clone(),
                away_name: away.name.clone(),
                home_goals: None,
                away_goals: None,
                played: false,
            });
            continue;
        }

        let hs = &strengths[&home.ea_team_id];
        let aws = &strengths[&away.ea_team_id];
        let diff_h = hs.attack - aws.defense;
        let diff_a = aws.attack - hs.defense;
        let lam_h = (1.58 + diff_h / 4.8 + team_form_delta(season_label, home.ea_team_id, md))
            .clamp(0.45, 4.4);
        let lam_a = (1.32 + diff_a / 4.8 + team_form_delta(season_label, away.ea_team_id, md))
            .clamp(0.38, 4.0);

        let seed = hash_str(&format!(
            "simeuro:{season_label}:{league_id}:{md}:{}:{}:{idx}",
            home.ea_team_id, away.ea_team_id
        ));
        let mut rng = Rng::new(seed);
        let hg = rng.poisson(lam_h).min(7);
        let ag = rng.poisson(lam_a).min(7);

        if let Some(ht) = table.get_mut(&home.ea_team_id) {
            ht.played += 1;
            ht.gf += hg;
            ht.ga += ag;
            ht.gd = ht.gf - ht.ga;
            if hg > ag { ht.won += 1; ht.pts += 3; }
            else if hg == ag { ht.drawn += 1; ht.pts += 1; }
            else { ht.lost += 1; }
        }
        if let Some(at) = table.get_mut(&away.ea_team_id) {
            at.played += 1;
            at.gf += ag;
            at.ga += hg;
            at.gd = at.gf - at.ga;
            if ag > hg { at.won += 1; at.pts += 3; }
            else if ag == hg { at.drawn += 1; at.pts += 1; }
            else { at.lost += 1; }
        }

        for (team_ref, tstr, gf, ga) in [(home, hs, hg, ag), (away, aws, ag, hg)] {
            let mut match_goals: HashMap<i64, i64> = HashMap::new();
            let mut match_assists: HashMap<i64, i64> = HashMap::new();
            let goal_weights: Vec<(&SimPlayerInput, f64)> = tstr.xi.iter().map(|p| {
                let base = match pos_bucket(p.position_id) {
                    "ATT" => 5.2, "MID" => 1.7, "DEF" => 0.32, _ => 0.0,
                };
                let ovr_factor = ((p.ovr - 55).max(5) as f64 / 20.0).powf(1.55);
                let streak = player_streak_factor(season_label, p.ea_player_id, md);
                (p, base * ovr_factor * streak)
            }).collect();
            let assist_weights: Vec<(&SimPlayerInput, f64)> = tstr.xi.iter().map(|p| {
                let b = pos_bucket(p.position_id);
                let base = match p.position_id {
                    18 | 23 | 27 => 4.2, 14 | 12 | 16 => 3.0,
                    _ if b == "ATT" => 2.3, _ if b == "DEF" => 0.85, _ => 0.0,
                };
                let ovr_factor = ((p.ovr - 55).max(5) as f64 / 20.0).powf(1.35);
                let streak = player_streak_factor(season_label, p.ea_player_id + 17, md);
                (p, base * ovr_factor * streak)
            }).collect();

            for _ in 0..gf {
                if let Some(scorer) = pick_weighted(&goal_weights, &mut rng) {
                    *match_goals.entry(scorer.ea_player_id).or_insert(0) += 1;
                    if rng.next_f64() < 0.72 {
                        let filtered: Vec<(&SimPlayerInput, f64)> = assist_weights.iter().copied()
                            .filter(|(p, _)| p.ea_player_id != scorer.ea_player_id).collect();
                        if let Some(assister) = pick_weighted(&filtered, &mut rng) {
                            *match_assists.entry(assister.ea_player_id).or_insert(0) += 1;
                        }
                    }
                }
            }
            let gk_id = tstr.gk.as_ref().map(|g| g.ea_player_id);
            for p in &tstr.xi {
                let acc = p_acc.entry(p.ea_player_id).or_insert_with(|| PlayerAcc {
                    name: p.name.clone(), team_id: team_ref.ea_team_id,
                    team_name: team_ref.name.clone(), ovr: p.ovr, ..Default::default()
                });
                acc.apps += 1;
                let g = *match_goals.get(&p.ea_player_id).unwrap_or(&0);
                let a = *match_assists.get(&p.ea_player_id).unwrap_or(&0);
                acc.goals += g;
                acc.assists += a;
                if ga == 0 && gk_id == Some(p.ea_player_id) { acc.clean_sheets += 1; }
                let card_roll = rng.next_f64();
                let y_prob = match pos_bucket(p.position_id) {
                    "DEF" => 0.17, "MID" => 0.14, "ATT" => 0.08, _ => 0.02,
                };
                if card_roll < 0.004 { acc.reds += 1; } else if card_roll < y_prob { acc.yellows += 1; }
                let base_rat = if gf > ga { 6.95 } else if gf == ga { 6.55 } else { 6.15 };
                let cs_bonus = if ga == 0 && matches!(pos_bucket(p.position_id), "GK" | "DEF") { 0.45 } else { 0.0 };
                acc.rating_sum += (base_rat + (g as f64) * 0.85 + (a as f64) * 0.55 + cs_bonus + (rng.next_f64() - 0.5) * 0.7).clamp(5.0, 9.8);
            }
        }

        fixtures.push(LiveLeagueFixture {
            matchday: md,
            day,
            month,
            year,
            date_int,
            match_time: Some("21:00".to_string()),
            home_team_id: home.ea_team_id,
            away_team_id: away.ea_team_id,
            home_name: home.name.clone(),
            away_name: away.name.clone(),
            home_goals: Some(hg),
            away_goals: Some(ag),
            played: true,
        });
    }

    let mut ranked: Vec<LiveStandingTeam> = table.into_values().collect();
    ranked.sort_by(|a, b| {
        b.pts.cmp(&a.pts).then_with(|| b.gd.cmp(&a.gd)).then_with(|| b.gf.cmp(&a.gf)).then_with(|| a.name.cmp(&b.name))
    });
    for (idx, t) in ranked.iter_mut().enumerate() {
        t.pos = (idx + 1) as i64;
    }

    let build_list = |extract: fn(&PlayerAcc) -> Option<f64>| -> Vec<LiveLeagueLeaderItem> {
        let mut items: Vec<LiveLeagueLeaderItem> = p_acc.iter().filter_map(|(&pid, acc)| {
            let v = extract(acc)?;
            Some(LiveLeagueLeaderItem {
                player_id: pid, name: acc.name.clone(), team_id: acc.team_id,
                team_name: acc.team_name.clone(), apps: acc.apps, value: v,
            })
        }).collect();
        items.sort_by(|a, b| b.value.partial_cmp(&a.value).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.apps.cmp(&b.apps)).then_with(|| a.name.cmp(&b.name)));
        items
    };

    let leaders = LiveLeagueLeaders {
        scorers: build_list(|a| (a.goals > 0).then_some(a.goals as f64)),
        assisters: build_list(|a| (a.assists > 0).then_some(a.assists as f64)),
        clean_sheets: build_list(|a| (a.clean_sheets > 0).then_some(a.clean_sheets as f64)),
        yellows: build_list(|a| (a.yellows > 0).then_some(a.yellows as f64)),
        reds: build_list(|a| (a.reds > 0).then_some(a.reds as f64)),
        ratings: build_list(|a| if a.apps > 0 { Some(((a.rating_sum / a.apps as f64) * 100.0).round() / 100.0) } else { None }),
    };

    let player_stats: Vec<SimPlayerSeasonStat> = p_acc.iter().filter(|(_, acc)| acc.apps > 0).map(|(&pid, acc)| {
        let avg_rat = ((acc.rating_sum / acc.apps as f64) * 100.0).round() / 100.0;
        let xg = (((acc.goals as f64) * 0.88 + (acc.assists as f64) * 0.14) * 100.0).round() / 100.0;
        SimPlayerSeasonStat {
            ea_player_id: pid, player_name: acc.name.clone(), ea_team_id: acc.team_id,
            team_name: acc.team_name.clone(), ovr: acc.ovr, apps: acc.apps,
            minutes_played: acc.apps * 86, goals: acc.goals, assists: acc.assists,
            xg, avg_rating: avg_rat, yellow_cards: acc.yellows, red_cards: acc.reds, clean_sheets: acc.clean_sheets,
        }
    }).collect();

    Some(SimLeagueResult {
        standing: LiveLeagueStanding {
            league_id, league_name: league_name.to_string(), is_women: false, is_simulated: true,
            teams: ranked, leaders, fixtures,
        },
        player_stats,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_team(id: i64, name: &str, ovr: i64) -> SimTeamInput {
        let players = vec![
            SimPlayerInput { ea_player_id: id * 100 + 1, name: format!("GK {name}"), ea_team_id: id, ovr, position_id: 0 },
            SimPlayerInput { ea_player_id: id * 100 + 2, name: format!("CB1 {name}"), ea_team_id: id, ovr, position_id: 5 },
            SimPlayerInput { ea_player_id: id * 100 + 3, name: format!("CB2 {name}"), ea_team_id: id, ovr, position_id: 5 },
            SimPlayerInput { ea_player_id: id * 100 + 4, name: format!("LB {name}"), ea_team_id: id, ovr, position_id: 7 },
            SimPlayerInput { ea_player_id: id * 100 + 5, name: format!("RB {name}"), ea_team_id: id, ovr, position_id: 3 },
            SimPlayerInput { ea_player_id: id * 100 + 6, name: format!("CM1 {name}"), ea_team_id: id, ovr, position_id: 14 },
            SimPlayerInput { ea_player_id: id * 100 + 7, name: format!("CM2 {name}"), ea_team_id: id, ovr, position_id: 14 },
            SimPlayerInput { ea_player_id: id * 100 + 8, name: format!("CAM {name}"), ea_team_id: id, ovr, position_id: 18 },
            SimPlayerInput { ea_player_id: id * 100 + 9, name: format!("LW {name}"), ea_team_id: id, ovr, position_id: 27 },
            SimPlayerInput { ea_player_id: id * 100 + 10, name: format!("RW {name}"), ea_team_id: id, ovr, position_id: 23 },
            SimPlayerInput { ea_player_id: id * 100 + 11, name: format!("ST {name}"), ea_team_id: id, ovr: ovr + 2, position_id: 25 },
        ];
        SimTeamInput {
            ea_team_id: id,
            name: name.to_string(),
            fallback_ovr: ovr,
            players,
        }
    }

    #[test]
    fn simulation_is_deterministic_and_tracks_scorers() {
        let teams = vec![
            fake_team(1, "Arsenal", 85),
            fake_team(2, "Liverpool", 85),
            fake_team(3, "Aston Villa", 80),
            fake_team(4, "Everton", 75),
        ];
        let sim1 = simulate_league(13, "Premier League", "2041/42", 20411120, &teams).unwrap();
        let sim2 = simulate_league(13, "Premier League", "2041/42", 20411120, &teams).unwrap();
        assert_eq!(sim1.teams[0].pts, sim2.teams[0].pts);
        assert_eq!(sim1.fixtures.len(), 12);
        assert!(sim1.is_simulated);
        assert!(sim1.teams.iter().all(|t| t.played > 0));
        assert!(!sim1.leaders.scorers.is_empty());
    }

    #[test]
    fn euro_league_phase_caps_at_8_matchdays() {
        let teams: Vec<SimTeamInput> = (1..=12)
            .map(|i| fake_team(i, &format!("EuroClub {i}"), 78 + (i % 5)))
            .collect();
        let res = simulate_euro_league_phase(224, "UEFA Europa League", "2041/42", 20411108, &teams).unwrap();
        assert_eq!(res.standing.teams.len(), 12);
        assert_eq!(res.standing.fixtures.len(), 48); // 8 jornadas * 6 partidos
        assert!(res.standing.teams.iter().all(|t| t.played <= 8));
        assert!(res.standing.is_simulated);
    }
}
