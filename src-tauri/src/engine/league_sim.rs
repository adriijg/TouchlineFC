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
    /// Fecha efectiva (`YYYYMMDD`) en la que llegó al club actual esta temporada.
    /// Si existe, no jugará jornadas simuladas anteriores a esa fecha.
    pub joined_date_int: Option<i64>,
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
    let mut home_counts = vec![0usize; n];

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
            // Balancear estrictamente local/visitante en la primera vuelta
            let (home, away) = if home_counts[a] < home_counts[b] {
                (a, b)
            } else if home_counts[b] < home_counts[a] {
                (b, a)
            } else if (r + i) % 2 == 0 {
                (a, b)
            } else {
                (b, a)
            };
            home_counts[home] += 1;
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
                pen_home: None,
                pen_away: None,
                winner_team_id: None,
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
            let eligible_xi: Vec<&SimPlayerInput> = tstr
                .xi
                .iter()
                .filter(|p| p.joined_date_int.map_or(true, |jd| date_int >= jd))
                .collect();
            let mut match_goals: HashMap<i64, i64> = HashMap::new();
            let mut match_assists: HashMap<i64, i64> = HashMap::new();

            let goal_weights: Vec<(&SimPlayerInput, f64)> = eligible_xi
                .iter()
                .copied()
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

            let assist_weights: Vec<(&SimPlayerInput, f64)> = eligible_xi
                .iter()
                .copied()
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
            for p in &eligible_xi {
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
            pen_home: None,
            pen_away: None,
            winner_team_id: None,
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
                pen_home: None,
                pen_away: None,
                winner_team_id: None,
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
            let eligible_xi: Vec<&SimPlayerInput> = tstr
                .xi
                .iter()
                .filter(|p| p.joined_date_int.map_or(true, |jd| date_int >= jd))
                .collect();
            let mut match_goals: HashMap<i64, i64> = HashMap::new();
            let mut match_assists: HashMap<i64, i64> = HashMap::new();
            let goal_weights: Vec<(&SimPlayerInput, f64)> = eligible_xi.iter().copied().map(|p| {
                let base = match pos_bucket(p.position_id) {
                    "ATT" => 5.2, "MID" => 1.7, "DEF" => 0.32, _ => 0.0,
                };
                let ovr_factor = ((p.ovr - 55).max(5) as f64 / 20.0).powf(1.55);
                let streak = player_streak_factor(season_label, p.ea_player_id, md);
                (p, base * ovr_factor * streak)
            }).collect();
            let assist_weights: Vec<(&SimPlayerInput, f64)> = eligible_xi.iter().copied().map(|p| {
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
            for p in &eligible_xi {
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
            pen_home: None,
            pen_away: None,
            winner_team_id: None,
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

/// Avanza los partidos pendientes (`!played && date_int <= current_date_int`) de una fase liga
/// existente (ej. UEL/UECL) conservando intactos todos los resultados ya disputados.
pub fn advance_league_phase_from_existing(
    standing: &mut LiveLeagueStanding,
    season_label: &str,
    current_date_int: i64,
    teams: &[SimTeamInput],
) -> Option<Vec<SimPlayerSeasonStat>> {
    if current_date_int <= 0 || standing.fixtures.is_empty() {
        return None;
    }
    let has_due_unplayed = standing
        .fixtures
        .iter()
        .any(|f| !f.played && f.date_int > 0 && f.date_int <= current_date_int);
    if !has_due_unplayed {
        return None;
    }

    let team_map: HashMap<i64, &SimTeamInput> = teams.iter().map(|t| (t.ea_team_id, t)).collect();
    let strengths: HashMap<i64, TeamStrength> = teams
        .iter()
        .map(|t| (t.ea_team_id, compute_team_strength(t)))
        .collect();
    let default_strength = TeamStrength { attack: 75.0, defense: 75.0, gk: None, xi: Vec::new() };

    let mut table: BTreeMap<i64, LiveStandingTeam> = standing
        .teams
        .iter()
        .map(|t| {
            (
                t.team_id,
                LiveStandingTeam {
                    team_id: t.team_id,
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

    for (idx, fx) in standing.fixtures.iter_mut().enumerate() {
        if !fx.played && fx.date_int > 0 && fx.date_int <= current_date_int {
            let hs = strengths.get(&fx.home_team_id).unwrap_or(&default_strength);
            let aws = strengths.get(&fx.away_team_id).unwrap_or(&default_strength);
            let diff_h = hs.attack - aws.defense;
            let diff_a = aws.attack - hs.defense;
            let lam_h = (1.58 + diff_h / 4.8 + team_form_delta(season_label, fx.home_team_id, fx.matchday))
                .clamp(0.45, 4.4);
            let lam_a = (1.32 + diff_a / 4.8 + team_form_delta(season_label, fx.away_team_id, fx.matchday))
                .clamp(0.38, 4.0);
            let seed = hash_str(&format!(
                "adveuro:{season_label}:{}:{}:{}:{}:{idx}",
                standing.league_id, fx.matchday, fx.home_team_id, fx.away_team_id
            ));
            let mut rng = Rng::new(seed);
            fx.home_goals = Some(rng.poisson(lam_h).min(7));
            fx.away_goals = Some(rng.poisson(lam_a).min(7));
            fx.played = true;
        }

        if fx.played {
            let hg = fx.home_goals.unwrap_or(0);
            let ag = fx.away_goals.unwrap_or(0);
            let ht = table.entry(fx.home_team_id).or_insert_with(|| LiveStandingTeam {
                team_id: fx.home_team_id,
                name: fx.home_name.clone(),
                pos: 0, played: 0, won: 0, drawn: 0, lost: 0, gf: 0, ga: 0, gd: 0, pts: 0,
            });
            ht.played += 1; ht.gf += hg; ht.ga += ag; ht.gd = ht.gf - ht.ga;
            if hg > ag { ht.won += 1; ht.pts += 3; } else if hg == ag { ht.drawn += 1; ht.pts += 1; } else { ht.lost += 1; }

            let at = table.entry(fx.away_team_id).or_insert_with(|| LiveStandingTeam {
                team_id: fx.away_team_id,
                name: fx.away_name.clone(),
                pos: 0, played: 0, won: 0, drawn: 0, lost: 0, gf: 0, ga: 0, gd: 0, pts: 0,
            });
            at.played += 1; at.gf += ag; at.ga += hg; at.gd = at.gf - at.ga;
            if ag > hg { at.won += 1; at.pts += 3; } else if ag == hg { at.drawn += 1; at.pts += 1; } else { at.lost += 1; }

            if let (Some(home_in), Some(away_in)) = (team_map.get(&fx.home_team_id), team_map.get(&fx.away_team_id)) {
                let seed = hash_str(&format!(
                    "adveuro_stats:{season_label}:{}:{}:{}:{}",
                    standing.league_id, fx.matchday, fx.home_team_id, fx.away_team_id
                ));
                let mut rng = Rng::new(seed);
                for (team_in, gf, ga) in [(home_in, hg, ag), (away_in, ag, hg)] {
                    if team_in.players.is_empty() { continue; }
                    let mut lineup: Vec<&SimPlayerInput> = team_in.players.iter().collect();
                    lineup.sort_by(|a, b| b.ovr.cmp(&a.ovr));
                    lineup.truncate(14);
                    let clean = ga == 0;
                    let won = gf > ga;
                    let drawn = gf == ga;
                    for (slot, p) in lineup.iter().enumerate() {
                        if slot >= 11 && rng.next_f64() > 0.55 { continue; }
                        let acc = p_acc.entry(p.ea_player_id).or_insert_with(|| PlayerAcc {
                            name: p.name.clone(),
                            team_id: team_in.ea_team_id,
                            team_name: team_in.name.clone(),
                            ovr: p.ovr,
                            ..Default::default()
                        });
                        acc.apps += 1;
                        if clean && (p.position_id == 0 || matches!(p.position_id, 2..=8)) { acc.clean_sheets += 1; }
                        if rng.next_f64() < 0.14 { acc.yellows += 1; }
                        if rng.next_f64() < 0.008 { acc.reds += 1; }
                        let base_rat = 6.35
                            + if won { 0.45 } else if drawn { 0.08 } else { -0.32 }
                            + (gf as f64 - ga as f64).clamp(-3.0, 3.0) * 0.10
                            + (rng.next_f64() - 0.5) * 0.9;
                        acc.rating_sum += base_rat.clamp(5.1, 9.6);
                    }
                    let mut atk_weights: Vec<(&SimPlayerInput, f64)> = lineup.iter().map(|p| {
                        let w = match p.position_id {
                            25 | 24 | 26 => 3.6,
                            23 | 27 | 21 | 20 | 22 => 2.3,
                            18 | 19 | 17 => 1.9,
                            14 | 13 | 15 | 16 | 12 => 0.85,
                            _ => 0.20,
                        };
                        (*p, w * ((p.ovr as f64 - 55.0).max(5.0) / 25.0))
                    }).collect();
                    let w_sum: f64 = atk_weights.iter().map(|(_, w)| *w).sum();
                    if w_sum > 0.0 {
                        for _ in 0..gf {
                            let mut pick = rng.next_f64() * w_sum;
                            let mut scorer = atk_weights[0].0;
                            for (p, w) in &atk_weights {
                                pick -= *w;
                                if pick <= 0.0 { scorer = *p; break; }
                            }
                            if let Some(acc) = p_acc.get_mut(&scorer.ea_player_id) {
                                acc.goals += 1;
                                acc.rating_sum += 0.55;
                            }
                            if rng.next_f64() < 0.72 && atk_weights.len() > 1 {
                                let mut pick_a = rng.next_f64() * w_sum;
                                let mut assister = atk_weights[0].0;
                                for (p, w) in &atk_weights {
                                    pick_a -= *w;
                                    if pick_a <= 0.0 { assister = *p; break; }
                                }
                                if assister.ea_player_id != scorer.ea_player_id {
                                    if let Some(acc) = p_acc.get_mut(&assister.ea_player_id) {
                                        acc.assists += 1;
                                        acc.rating_sum += 0.30;
                                    }
                                }
                            }
                        }
                    }
                    atk_weights.clear();
                }
            }
        }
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
        ratings: build_list(|a| if a.apps > 0 { Some(((a.rating_sum / a.apps as f64) * 100.0).round() / 100.0) } else { None }),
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

    standing.teams = ranked;
    if !leaders.scorers.is_empty() || !leaders.ratings.is_empty() {
        standing.leaders = leaders;
    }
    standing.is_simulated = true;
    Some(player_stats)
}

/// Simula Copa Libertadores (1003) o Copa Sudamericana (1014) con formato CONMEBOL:
/// 8 grupos de 4 (6 jornadas ida/vuelta) + eliminatorias (Play-offs en Sudamericana con
/// los 3.º de Libertadores, Octavos, Cuartos, Semifinales y Final).
/// Devuelve `(SimLeagueResult, Vec<SimTeamInput>)` donde el segundo vector son los 3.º de grupo.
pub fn simulate_conmebol_tournament(
    league_id: i64,
    league_name: &str,
    season_label: &str,
    current_date_int: i64,
    teams: &[SimTeamInput],
    libertadores_3rd_teams: Option<&[SimTeamInput]>,
) -> Option<(SimLeagueResult, Vec<SimTeamInput>)> {
    if teams.len() < 8 {
        return None;
    }
    let season_start_year: i64 = season_label
        .split('/')
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(2025);

    let max_teams = teams.len().min(32);
    let num_groups = (max_teams / 4).clamp(2, 8);
    let used_teams = &teams[..num_groups * 4];
    let strengths: HashMap<i64, TeamStrength> = used_teams
        .iter()
        .chain(libertadores_3rd_teams.unwrap_or(&[]).iter())
        .map(|t| (t.ea_team_id, compute_team_strength(t)))
        .collect();
    let team_by_id: HashMap<i64, &SimTeamInput> = used_teams
        .iter()
        .chain(libertadores_3rd_teams.unwrap_or(&[]).iter())
        .map(|t| (t.ea_team_id, t))
        .collect();

    // 6 jornadas de fase de grupos (marzo a mayo del año fin de temporada: offsets desde 16 Ago)
    const GROUP_OFFSETS: [i64; 6] = [205, 219, 233, 247, 261, 275];
    let mut fixtures: Vec<LiveLeagueFixture> = Vec::new();
    let mut table: BTreeMap<i64, LiveStandingTeam> = used_teams
        .iter()
        .map(|t| {
            (
                t.ea_team_id,
                LiveStandingTeam {
                    team_id: t.ea_team_id, name: t.name.clone(),
                    pos: 0, played: 0, won: 0, drawn: 0, lost: 0, gf: 0, ga: 0, gd: 0, pts: 0,
                },
            )
        })
        .collect();

    let mut group_winners: Vec<SimTeamInput> = Vec::with_capacity(num_groups);
    let mut group_runners: Vec<SimTeamInput> = Vec::with_capacity(num_groups);
    let mut group_thirds: Vec<SimTeamInput> = Vec::with_capacity(num_groups);

    // Emparejamientos estándar para grupo de 4 en 6 jornadas
    const G4_PAIRS: [(i64, usize, usize); 12] = [
        (1, 0, 1), (1, 2, 3),
        (2, 0, 2), (2, 3, 1),
        (3, 0, 3), (3, 1, 2),
        (4, 1, 0), (4, 3, 2),
        (5, 2, 0), (5, 1, 3),
        (6, 3, 0), (6, 2, 1),
    ];

    for g in 0..num_groups {
        let g_teams: Vec<&SimTeamInput> = (0..4).map(|k| &used_teams[g + k * num_groups]).collect();
        let mut g_table: BTreeMap<i64, LiveStandingTeam> = g_teams
            .iter()
            .map(|t| {
                (
                    t.ea_team_id,
                    LiveStandingTeam {
                        team_id: t.ea_team_id, name: t.name.clone(),
                        pos: 0, played: 0, won: 0, drawn: 0, lost: 0, gf: 0, ga: 0, gd: 0, pts: 0,
                    },
                )
            })
            .collect();

        for &(md, hi, ai) in &G4_PAIRS {
            let home = g_teams[hi];
            let away = g_teams[ai];
            let (day, month, year, date_int) = season_day_to_date(season_start_year, GROUP_OFFSETS[(md - 1) as usize]);
            let played = current_date_int > 0 && date_int <= current_date_int;
            if !played {
                fixtures.push(LiveLeagueFixture {
                    pen_home: None,
                    pen_away: None,
                    winner_team_id: None,
                    matchday: md, day, month, year, date_int,
                    match_time: Some("21:30".to_string()),
                    home_team_id: home.ea_team_id, away_team_id: away.ea_team_id,
                    home_name: home.name.clone(), away_name: away.name.clone(),
                    home_goals: None, away_goals: None, played: false,
                });
                continue;
            }
            let hs = &strengths[&home.ea_team_id];
            let aws = &strengths[&away.ea_team_id];
            let lam_h = (1.58 + (hs.attack - aws.defense) / 4.8).clamp(0.45, 4.2);
            let lam_a = (1.28 + (aws.attack - hs.defense) / 4.8).clamp(0.35, 3.8);
            let seed = hash_str(&format!("conmebol:{season_label}:{league_id}:g{g}:m{md}:{}:{}", home.ea_team_id, away.ea_team_id));
            let mut rng = Rng::new(seed);
            let hg = rng.poisson(lam_h).min(6);
            let ag = rng.poisson(lam_a).min(6);

            for (tid, gf, ga) in [(home.ea_team_id, hg, ag), (away.ea_team_id, ag, hg)] {
                for map_ref in [&mut table, &mut g_table].into_iter() {
                    if let Some(st) = map_ref.get_mut(&tid) {
                        st.played += 1; st.gf += gf; st.ga += ga; st.gd = st.gf - st.ga;
                        if gf > ga { st.won += 1; st.pts += 3; } else if gf == ga { st.drawn += 1; st.pts += 1; } else { st.lost += 1; }
                    }
                }
            }
            fixtures.push(LiveLeagueFixture {
                pen_home: None,
                pen_away: None,
                winner_team_id: None,
                matchday: md, day, month, year, date_int,
                match_time: Some("21:30".to_string()),
                home_team_id: home.ea_team_id, away_team_id: away.ea_team_id,
                home_name: home.name.clone(), away_name: away.name.clone(),
                home_goals: Some(hg), away_goals: Some(ag), played: true,
            });
        }

        let mut g_ranked: Vec<LiveStandingTeam> = g_table.into_values().collect();
        g_ranked.sort_by(|a, b| b.pts.cmp(&a.pts).then_with(|| b.gd.cmp(&a.gd)).then_with(|| b.gf.cmp(&a.gf)));
        if let Some(w) = g_ranked.get(0).and_then(|t| team_by_id.get(&t.team_id)) { group_winners.push((*w).clone()); }
        if let Some(r) = g_ranked.get(1).and_then(|t| team_by_id.get(&t.team_id)) { group_runners.push((*r).clone()); }
        if let Some(th) = g_ranked.get(2).and_then(|t| team_by_id.get(&t.team_id)) { group_thirds.push((*th).clone()); }
    }

    // Fase eliminatoria si el calendario ya llegó a julio-noviembre del año siguiente
    let mut play_tie = |md: i64, offset: i64, a: &SimTeamInput, b: &SimTeamInput| -> SimTeamInput {
        let (day, month, year, date_int) = season_day_to_date(season_start_year, offset);
        let played = current_date_int > 0 && date_int <= current_date_int;
        if !played {
            fixtures.push(LiveLeagueFixture {
                pen_home: None,
                pen_away: None,
                winner_team_id: None,
                matchday: md, day, month, year, date_int,
                match_time: Some("21:30".to_string()),
                home_team_id: a.ea_team_id, away_team_id: b.ea_team_id,
                home_name: a.name.clone(), away_name: b.name.clone(),
                home_goals: None, away_goals: None, played: false,
            });
            return if a.fallback_ovr >= b.fallback_ovr { a.clone() } else { b.clone() };
        }
        let sa = &strengths[&a.ea_team_id];
        let sb = &strengths[&b.ea_team_id];
        let seed = hash_str(&format!("conmebol_ko:{season_label}:{league_id}:m{md}:{}:{}", a.ea_team_id, b.ea_team_id));
        let mut rng = Rng::new(seed);
        let hg = rng.poisson((1.55 + (sa.attack - sb.defense) / 5.0).clamp(0.5, 3.8)).min(5);
        let ag = rng.poisson((1.30 + (sb.attack - sa.defense) / 5.0).clamp(0.4, 3.5)).min(5);
        fixtures.push(LiveLeagueFixture {
            pen_home: None,
            pen_away: None,
            winner_team_id: None,
            matchday: md, day, month, year, date_int,
            match_time: Some("21:30".to_string()),
            home_team_id: a.ea_team_id, away_team_id: b.ea_team_id,
            home_name: a.name.clone(), away_name: b.name.clone(),
            home_goals: Some(hg), away_goals: Some(ag), played: true,
        });
        if hg > ag { a.clone() } else if ag > hg { b.clone() } else if rng.next_f64() < 0.52 { a.clone() } else { b.clone() }
    };

    let mut r16_second_half = group_runners.clone();
    if league_id == 1014 {
        if let Some(lib_3rd) = libertadores_3rd_teams {
            if lib_3rd.len() == group_runners.len() {
                r16_second_half = group_runners
                    .iter()
                    .zip(lib_3rd.iter())
                    .map(|(s2, l3)| play_tie(7, 330, s2, l3))
                    .collect();
            }
        }
    }

    let mut qf_teams: Vec<SimTeamInput> = Vec::new();
    let pairs_n = group_winners.len().min(r16_second_half.len());
    for i in 0..pairs_n {
        let opp = r16_second_half.len() - 1 - i;
        qf_teams.push(play_tie(8, 355, &group_winners[i], &r16_second_half[opp]));
    }
    let mut sf_teams: Vec<SimTeamInput> = Vec::new();
    for pair in qf_teams.chunks_exact(2) {
        sf_teams.push(play_tie(9, 385, &pair[0], &pair[1]));
    }
    let mut fin_teams: Vec<SimTeamInput> = Vec::new();
    for pair in sf_teams.chunks_exact(2) {
        fin_teams.push(play_tie(10, 415, &pair[0], &pair[1]));
    }
    if fin_teams.len() >= 2 {
        let _ = play_tie(11, 445, &fin_teams[0], &fin_teams[1]);
    }

    let mut ranked: Vec<LiveStandingTeam> = table.into_values().collect();
    ranked.sort_by(|a, b| b.pts.cmp(&a.pts).then_with(|| b.gd.cmp(&a.gd)).then_with(|| b.gf.cmp(&a.gf)).then_with(|| a.name.cmp(&b.name)));
    for (idx, t) in ranked.iter_mut().enumerate() { t.pos = (idx + 1) as i64; }

    Some((
        SimLeagueResult {
            standing: LiveLeagueStanding {
                league_id,
                league_name: league_name.to_string(),
                is_women: false,
                is_simulated: true,
                teams: ranked,
                leaders: LiveLeagueLeaders::default(),
                fixtures,
            },
            player_stats: Vec::new(),
        },
        group_thirds,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_team(id: i64, name: &str, ovr: i64) -> SimTeamInput {
        let players = vec![
            SimPlayerInput { ea_player_id: id * 100 + 1, name: format!("GK {name}"), ea_team_id: id, ovr, position_id: 0, joined_date_int: None },
            SimPlayerInput { ea_player_id: id * 100 + 2, name: format!("CB1 {name}"), ea_team_id: id, ovr, position_id: 5, joined_date_int: None },
            SimPlayerInput { ea_player_id: id * 100 + 3, name: format!("CB2 {name}"), ea_team_id: id, ovr, position_id: 5, joined_date_int: None },
            SimPlayerInput { ea_player_id: id * 100 + 4, name: format!("LB {name}"), ea_team_id: id, ovr, position_id: 7, joined_date_int: None },
            SimPlayerInput { ea_player_id: id * 100 + 5, name: format!("RB {name}"), ea_team_id: id, ovr, position_id: 3, joined_date_int: None },
            SimPlayerInput { ea_player_id: id * 100 + 6, name: format!("CM1 {name}"), ea_team_id: id, ovr, position_id: 14, joined_date_int: None },
            SimPlayerInput { ea_player_id: id * 100 + 7, name: format!("CM2 {name}"), ea_team_id: id, ovr, position_id: 14, joined_date_int: None },
            SimPlayerInput { ea_player_id: id * 100 + 8, name: format!("CAM {name}"), ea_team_id: id, ovr, position_id: 18, joined_date_int: None },
            SimPlayerInput { ea_player_id: id * 100 + 9, name: format!("LW {name}"), ea_team_id: id, ovr, position_id: 27, joined_date_int: None },
            SimPlayerInput { ea_player_id: id * 100 + 10, name: format!("RW {name}"), ea_team_id: id, ovr, position_id: 23, joined_date_int: None },
            SimPlayerInput { ea_player_id: id * 100 + 11, name: format!("ST {name}"), ea_team_id: id, ovr: ovr + 2, position_id: 25, joined_date_int: None },
        ];
        SimTeamInput {
            ea_team_id: id,
            name: name.to_string(),
            fallback_ovr: ovr,
            players,
        }
    }

    #[test]
    fn winter_transfer_only_plays_matches_after_arrival_date() {
        let mut teams = vec![
            fake_team(1, "Chelsea", 85),
            fake_team(2, "Liverpool", 85),
            fake_team(3, "Aston Villa", 80),
            fake_team(4, "Everton", 75),
        ];
        // Fichaje de invierno que llega el 1/1/2042
        let winter_pid = teams[0].players[3].ea_player_id;
        teams[0].players[3].joined_date_int = Some(20420101);

        let before = simulate_league_with_stats(13, "Premier League", "2041/42", 20420101 - 1, &teams).unwrap();
        assert!(
            before.player_stats.iter().all(|ps| ps.ea_player_id != winter_pid),
            "Un jugador fichado el 1/1/2042 no puede tener partidos simulados antes de enero"
        );

        let later = simulate_league_with_stats(13, "Premier League", "2041/42", 20420530, &teams).unwrap();
        let later_stat = later.player_stats.iter().find(|ps| ps.ea_player_id == winter_pid).unwrap();
        let teammate_stat = later.player_stats.iter().find(|ps| ps.ea_player_id == teams[0].players[1].ea_player_id).unwrap();
        assert!(
            later_stat.apps < teammate_stat.apps,
            "Un fichaje de invierno debe tener menos partidos ({}) que un titular de toda la temporada ({})",
            later_stat.apps,
            teammate_stat.apps
        );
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
