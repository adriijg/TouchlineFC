//! Motores P2 de lógica pura y testeable (sin tocar EA FC 25):
//! - Simulación de estadísticas de otras ligas a partir de OVR/posición/edad.
//! - OVR por rendimiento: crecimiento/declive según minutos, nota y producción,
//!   en vez de depender solo del POT estático.
//! Son deterministas con semilla para poder probarlos y apagarlos en la UI.

use serde::{Deserialize, Serialize};

use crate::engine::rng::Rng;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimPlayerInput {
    pub ea_player_id: i64,
    pub name: String,
    pub team_name: String,
    pub position: String,
    pub ovr: i64,
    pub age: i64,
    /// OVR medio del equipo: la titularidad es relativa, no absoluta.
    #[serde(default)]
    pub team_ovr: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SimPlayerStats {
    pub ea_player_id: i64,
    pub name: String,
    pub team_name: String,
    pub position: String,
    pub apps: i64,
    pub minutes: i64,
    pub goals: i64,
    pub assists: i64,
    pub xg: f64,
    pub avg_rating: f64,
    pub clean_sheets: i64,
}

/// Genera una temporada coherente para jugadores de ligas que EA no detalla.
/// `matchdays` = jornadas disputadas (0..=38 aprox.). No escribe en BD:
/// la UI lo muestra como estimación experimental.
pub fn simulate_other_league_stats(
    players: &[SimPlayerInput],
    matchdays: i64,
    seed: u64,
) -> Vec<SimPlayerStats> {
    let md = matchdays.clamp(0, 46) as f64;
    // OVR medio por equipo si no viene dado: media de sus jugadores.
    let mut team_sum: std::collections::HashMap<&str, (i64, i64)> = std::collections::HashMap::new();
    for p in players {
        let e = team_sum.entry(p.team_name.as_str()).or_insert((0, 0));
        e.0 += p.ovr;
        e.1 += 1;
    }
    players
        .iter()
        .map(|p| {
            let mut rng = Rng::new(seed ^ (p.ea_player_id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let ovr = p.ovr.clamp(40, 99) as f64;
            let team_ovr = p
                .team_ovr
                .map(|t| t as f64)
                .unwrap_or_else(|| {
                    team_sum
                        .get(p.team_name.as_str())
                        .map(|(sum, n)| *sum as f64 / (*n).max(1) as f64)
                        .unwrap_or(ovr)
                });
            // Titularidad vs OVR medio del equipo (logística), no absoluta:
            // un 78 en un equipo de 72 es titular; en uno de 86, suplente.
            let starter_p = 1.0 / (1.0 + (-(ovr - team_ovr) / 3.5).exp());
            // El portero rota mucho menos: si es el titular, juega casi todo.
            let starter_p = if p.position == "POR" {
                (starter_p + 0.30).clamp(0.05, 0.97)
            } else {
                starter_p.clamp(0.03, 0.97)
            };
            let apps = rng.poisson(md * starter_p).clamp(0, md as i64);
            let mins_per_app = 38.0 + starter_p * 52.0;
            let minutes = ((apps as f64) * mins_per_app * (0.92 + rng.next_f64() * 0.16)).round() as i64;
            let (goal_rate, assist_rate) = match p.position.as_str() {
                "DC" | "SD" => (0.62, 0.22),
                "ED" | "EI" => (0.34, 0.36),
                "MCO" => (0.30, 0.38),
                "MD" | "MI" => (0.18, 0.28),
                "MC" => (0.14, 0.22),
                "MCD" => (0.07, 0.11),
                "LD" | "LI" | "CAD" | "CAI" => (0.06, 0.18),
                "DFC" => (0.06, 0.05),
                _ => (0.0, 0.01),
            };
            // Calidad relativa al equipo + nivel absoluto suave.
            let quality = (1.0 + (ovr - team_ovr) * 0.045 + (ovr - 75.0) * 0.012).clamp(0.3, 1.9);
            let exposure = minutes as f64 / 90.0;
            // xG como λ previo (expectativa), goles Poisson(λ): ya no circular.
            let xg_lambda = exposure * goal_rate * quality;
            let goals = rng.poisson(xg_lambda);
            let assists = rng.poisson(exposure * assist_rate * quality);
            let xg = xg_lambda * (0.9 + rng.next_f64() * 0.2);
            let avg_rating = (6.35 + (ovr - team_ovr) * 0.05 + (ovr - 72.0) * 0.018
                + rng.normal() * 0.22)
                .clamp(5.8, 8.6);
            let clean_sheets = if matches!(p.position.as_str(), "POR" | "DFC" | "LD" | "LI" | "CAD" | "CAI") {
                rng.poisson(apps as f64 * 0.34 * quality.clamp(0.6, 1.4)).min(apps)
            } else {
                0
            };
            SimPlayerStats {
                ea_player_id: p.ea_player_id,
                name: p.name.clone(),
                team_name: p.team_name.clone(),
                position: p.position.clone(),
                apps,
                minutes,
                goals: goals.max(0),
                assists: assists.max(0),
                xg: (xg * 100.0).round() / 100.0,
                avg_rating: (avg_rating * 100.0).round() / 100.0,
                clean_sheets: clean_sheets.max(0),
            }
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerformanceOvrInput {
    pub ea_player_id: i64,
    pub name: String,
    pub ovr: i64,
    pub pot: i64,
    pub age: i64,
    pub apps: i64,
    pub minutes: i64,
    pub avg_rating: f64,
    pub goals: i64,
    pub assists: i64,
    pub clean_sheets: i64,
    pub is_goalkeeper_or_defender: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PerformanceOvrResult {
    pub ea_player_id: i64,
    pub name: String,
    pub current_ovr: i64,
    pub suggested_ovr: i64,
    pub delta: i64,
    pub reason: String,
}

/// OVR sugerido por rendimiento de temporada. El POT solo actúa como techo
/// blando para jóvenes con minutos; sin minutos no hay crecimiento automático
/// (evita jóvenes a 88-94 sin jugar) y los veteranos declinan si no rinden.
pub fn performance_ovr(input: &PerformanceOvrInput) -> PerformanceOvrResult {
    let ovr = input.ovr.clamp(40, 97);
    let pot = input.pot.clamp(ovr.min(96), 96);
    let minutes = input.minutes.max(0);
    let rating_raw = if input.avg_rating > 10.0 {
        input.avg_rating / 10.0
    } else {
        input.avg_rating
    };
    let mut reasons: Vec<String> = Vec::new();

    if minutes < 450 {
        let delta = if minutes == 0 && input.age >= 28 {
            -2
        } else {
            -1
        };
        reasons.push(if input.age >= 31 {
            "veterano sin minutos (mantiene potencial)".to_string()
        } else {
            "sin minutos / apartado (mantiene potencial)".to_string()
        });
        let suggested = (ovr + delta).clamp(40, 97);
        return PerformanceOvrResult {
            ea_player_id: input.ea_player_id,
            name: input.name.clone(),
            current_ovr: ovr,
            suggested_ovr: suggested,
            delta: suggested - ovr,
            reason: reasons.join(" · "),
        };
    }

    // Continuo vs expectativa: nota esperada según OVR (un 88 debe rendir
    // ~7.3; un 70, ~6.6). Sin escalones absolutos.
    let expected_rating = 6.6 + (ovr as f64 - 70.0) * 0.04;
    let rating_delta = if rating_raw > 0.0 {
        (rating_raw - expected_rating) * 2.2
    } else {
        0.0
    };
    if rating_delta.abs() >= 0.4 {
        reasons.push(format!(
            "nota {rating_raw:.2} vs esperada {expected_rating:.2} para su OVR"
        ));
    }
    // Producción por 90 vs expectativa por nivel.
    let per90 = (input.goals.max(0) + input.assists.max(0)) as f64 / (minutes as f64 / 90.0);
    let expected_per90 = if input.is_goalkeeper_or_defender {
        0.08
    } else {
        0.25 + (ovr as f64 - 70.0) * 0.02
    };
    let production_delta = ((per90 - expected_per90) * 1.6).clamp(-1.2, 1.6);
    if production_delta.abs() >= 0.4 && !input.is_goalkeeper_or_defender {
        reasons.push(format!("{per90:.2} participaciones/90 vs {expected_per90:.2} esperadas"));
    }
    let cs_delta = if input.is_goalkeeper_or_defender {
        let cs_rate = input.clean_sheets.max(0) as f64 / (minutes as f64 / 90.0);
        ((cs_rate - 0.30) * 2.0).clamp(-0.8, 1.0)
    } else {
        0.0
    };
    if cs_delta.abs() >= 0.4 {
        reasons.push(format!("{} porterías a cero", input.clean_sheets));
    }
    // Edad continua: jóvenes con minutos crecen, veteranos declinan (salvo alto rendimiento).
    let minutes_factor = (minutes as f64 / 2700.0).clamp(0.2, 1.0);
    let age_delta = if input.age <= 21 {
        1.2 * minutes_factor
    } else if input.age <= 24 {
        0.6 * minutes_factor
    } else if input.age >= 34 {
        if rating_raw >= 7.4 && minutes >= 1800 { -0.5 } else { -1.3 }
    } else if input.age >= 32 {
        if rating_raw >= 7.4 && minutes >= 1800 { -0.3 } else { -0.9 }
    } else if input.age >= 30 {
        if rating_raw >= 7.3 && minutes >= 1800 { -0.1 } else { -0.45 }
    } else {
        0.0
    };
    if age_delta.abs() >= 0.4 {
        reasons.push(if age_delta > 0.0 {
            "joven con minutos".to_string()
        } else {
            "declive por edad".to_string()
        });
    }
    // Penalización por mal rendimiento sostenido independientemente de la edad.
    let flop_penalty = if rating_raw > 0.0 && rating_raw < 6.3 && minutes >= 900 {
        reasons.push("bajo rendimiento sostenido".to_string());
        -0.8
    } else {
        0.0
    };
    // Freno realista en la élite (90+): muy pocos futbolistas deben superar 90,
    // y el techo absoluto queda en 97 OVR / 96 POT.
    let elite_drag = if ovr >= 94 {
        -0.9
    } else if ovr >= 90 {
        -0.5
    } else if ovr >= 87 {
        -0.25
    } else {
        0.0
    };
    let delta_f = (rating_delta + production_delta + cs_delta + age_delta + flop_penalty + elite_drag).clamp(-3.0, 4.0);
    let mut suggested = ovr + delta_f.round() as i64;
    // El POT estático (tope 96) puede superarse ligeramente solo en campañas históricas, máximo 97 OVR.
    let pot_ceiling = if delta_f >= 1.5 && rating_raw >= 7.5 && minutes >= 1800 {
        (pot + 2).min(97)
    } else {
        (pot + 1).min(97)
    };
    if suggested > pot_ceiling {
        suggested = pot_ceiling;
    }
    suggested = suggested.clamp(40, 97);
    PerformanceOvrResult {
        ea_player_id: input.ea_player_id,
        name: input.name.clone(),
        current_ovr: ovr,
        suggested_ovr: suggested,
        delta: suggested - ovr,
        reason: if reasons.is_empty() {
            "rendimiento acorde a su nivel".to_string()
        } else {
            reasons.join(" · ")
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sim_is_deterministic_and_coherent() {
        let players = vec![
            SimPlayerInput { ea_player_id: 1, name: "DC".into(), team_name: "A".into(), position: "DC".into(), ovr: 88, age: 26, team_ovr: Some(82) },
            SimPlayerInput { ea_player_id: 2, name: "POR".into(), team_name: "A".into(), position: "POR".into(), ovr: 80, age: 30, team_ovr: Some(82) },
        ];
        let a = simulate_other_league_stats(&players, 30, 42);
        let b = simulate_other_league_stats(&players, 30, 42);
        assert_eq!(a[0].goals, b[0].goals);
        assert!(a[0].apps > 20 && a[0].goals > 5);
        assert_eq!(a[1].goals, 0);
        assert!(a[1].clean_sheets > 0);
    }

    #[test]
    fn elite_striker_scores_like_elite() {
        // DC 88 titular en equipo 82, 38 jornadas: media de goles 20-30.
        let players = vec![SimPlayerInput {
            ea_player_id: 9, name: "DC".into(), team_name: "A".into(),
            position: "DC".into(), ovr: 88, age: 26, team_ovr: Some(82),
        }];
        let mut total = 0;
        for seed in 0..200_u64 {
            total += simulate_other_league_stats(&players, 38, seed * 104729)[0].goals;
        }
        let mean = total as f64 / 200.0;
        assert!((17.0..=32.0).contains(&mean), "goles DC élite media {mean}");
    }

    #[test]
    fn young_without_minutes_drops_ovr_without_losing_pot() {
        let r = performance_ovr(&PerformanceOvrInput {
            ea_player_id: 1, name: "Joven apartado".into(), ovr: 74, pot: 92, age: 19,
            apps: 0, minutes: 0, avg_rating: 0.0, goals: 0, assists: 0,
            clean_sheets: 0, is_goalkeeper_or_defender: false,
        });
        assert_eq!(r.delta, -1);
        assert_eq!(r.suggested_ovr, 73);
    }

    #[test]
    fn elite_ovr_caps_at_97_and_pot_at_96() {
        let r = performance_ovr(&PerformanceOvrInput {
            ea_player_id: 99, name: "Balon de Oro".into(), ovr: 96, pot: 99, age: 25,
            apps: 38, minutes: 3300, avg_rating: 8.2, goals: 35, assists: 15,
            clean_sheets: 0, is_goalkeeper_or_defender: false,
        });
        assert!(r.suggested_ovr <= 97);
    }

    #[test]
    fn starter_with_high_rating_grows_but_capped() {
        let r = performance_ovr(&PerformanceOvrInput {
            ea_player_id: 1, name: "Estrella".into(), ovr: 85, pot: 87, age: 24,
            apps: 34, minutes: 2900, avg_rating: 7.6, goals: 20, assists: 8,
            clean_sheets: 0, is_goalkeeper_or_defender: false,
        });
        assert!(r.delta >= 2 && r.suggested_ovr <= 90);
    }

    #[test]
    fn dynamic_ovr_breaks_static_pot_when_elite_and_penalizes_flop() {
        let breakout = performance_ovr(&PerformanceOvrInput {
            ea_player_id: 10, name: "Revelación".into(), ovr: 76, pot: 77, age: 22,
            apps: 32, minutes: 2600, avg_rating: 7.8, goals: 18, assists: 9,
            clean_sheets: 0, is_goalkeeper_or_defender: false,
        });
        assert!(breakout.suggested_ovr > 77 && breakout.suggested_ovr <= 80);

        let flop = performance_ovr(&PerformanceOvrInput {
            ea_player_id: 11, name: "Bajo nivel".into(), ovr: 84, pot: 86, age: 26,
            apps: 20, minutes: 1500, avg_rating: 6.0, goals: 1, assists: 0,
            clean_sheets: 0, is_goalkeeper_or_defender: false,
        });
        assert!(flop.delta < 0);
    }
}
