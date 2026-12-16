//! Motores P2 de lógica pura y testeable (sin tocar EA FC 25):
//! - Simulación de estadísticas de otras ligas a partir de OVR/posición/edad.
//! - OVR por rendimiento: crecimiento/declive según minutos, nota y producción,
//!   en vez de depender solo del POT estático.
//! Son deterministas con semilla para poder probarlos y apagarlos en la UI.

use serde::{Deserialize, Serialize};

fn hash01(seed: u64, salt: u64) -> f64 {
    let mut h = seed ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h = h.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    h ^= h >> 33;
    ((h % 100_000) as f64) / 100_000.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimPlayerInput {
    pub ea_player_id: i64,
    pub name: String,
    pub team_name: String,
    pub position: String,
    pub ovr: i64,
    pub age: i64,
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
    players
        .iter()
        .map(|p| {
            let ovr = p.ovr.clamp(40, 99) as f64;
            let starter_p = ((ovr - 58.0) / 34.0).clamp(0.05, 0.97);
            let apps = (md * starter_p * (0.85 + hash01(seed, p.ea_player_id as u64) * 0.3))
                .round()
                .clamp(0.0, md) as i64;
            let mins_per_app = 45.0 + starter_p * 45.0;
            let minutes = (apps as f64 * mins_per_app).round() as i64;
            let (goal_rate, assist_rate) = match p.position.as_str() {
                "DC" | "SD" => (0.52, 0.20),
                "ED" | "EI" => (0.30, 0.32),
                "MCO" => (0.26, 0.34),
                "MD" | "MI" => (0.16, 0.26),
                "MC" => (0.13, 0.20),
                "MCD" => (0.06, 0.10),
                "LD" | "LI" | "CAD" | "CAI" => (0.05, 0.16),
                "DFC" => (0.05, 0.04),
                _ => (0.0, 0.01),
            };
            let quality = ((ovr - 62.0) / 30.0).clamp(0.25, 1.45);
            let jitter = |salt: u64| 0.7 + hash01(seed, (p.ea_player_id as u64) ^ salt) * 0.6;
            let goals = (apps as f64 * goal_rate * quality * jitter(11)).round() as i64;
            let assists = (apps as f64 * assist_rate * quality * jitter(23)).round() as i64;
            let xg = ((goals as f64) * 0.92 + apps as f64 * 0.06 * quality * 10.0 / 10.0)
                .max(0.0);
            let avg_rating = (6.15 + (ovr - 65.0) * 0.035 + (hash01(seed, (p.ea_player_id as u64) ^ 37) - 0.5) * 0.5)
                .clamp(5.8, 8.6);
            let clean_sheets = if matches!(p.position.as_str(), "POR" | "DFC" | "LD" | "LI") {
                (apps as f64 * 0.30 * quality * jitter(41)).round() as i64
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
    let ovr = input.ovr.clamp(40, 99);
    let pot = input.pot.clamp(ovr, 99);
    let minutes = input.minutes.max(0);
    let mut delta: f64 = 0.0;
    let mut reasons: Vec<String> = Vec::new();

    if minutes < 450 {
        if input.age >= 31 {
            delta -= 1.0;
            reasons.push("veterano sin minutos".to_string());
        } else {
            reasons.push("sin minutos suficientes para crecer".to_string());
        }
    } else {
        let rating = if input.avg_rating > 10.0 {
            input.avg_rating / 10.0
        } else {
            input.avg_rating
        };
        if rating >= 7.4 {
            delta += 2.0;
            reasons.push(format!("nota alta ({rating:.2})"));
        } else if rating >= 7.0 {
            delta += 1.0;
            reasons.push(format!("buena nota ({rating:.2})"));
        } else if rating > 0.0 && rating < 6.4 {
            delta -= 1.0;
            reasons.push(format!("nota baja ({rating:.2})"));
        }
        let production = input.goals.max(0) + input.assists.max(0);
        if !input.is_goalkeeper_or_defender && production >= 18 {
            delta += 1.0;
            reasons.push(format!("{production} participaciones de gol"));
        }
        if input.is_goalkeeper_or_defender && input.clean_sheets >= 12 {
            delta += 1.0;
            reasons.push(format!("{} porterías a cero", input.clean_sheets));
        }
        if input.age <= 21 && minutes >= 1800 {
            delta += 1.0;
            reasons.push("joven con muchos minutos".to_string());
        }
        if input.age >= 33 {
            delta -= 1.0;
            reasons.push("declive por edad".to_string());
        } else if input.age >= 31 && rating < 7.0 {
            delta -= 1.0;
            reasons.push("veterano sin nota alta".to_string());
        }
    }

    let mut suggested = ovr + delta.round() as i64;
    // Techo: no superar POT salvo rendimiento excepcional ya reflejado (+1)
    if suggested > pot + 1 {
        suggested = pot + 1;
    }
    suggested = suggested.clamp(40, 99);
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
            SimPlayerInput { ea_player_id: 1, name: "DC".into(), team_name: "A".into(), position: "DC".into(), ovr: 88, age: 26 },
            SimPlayerInput { ea_player_id: 2, name: "POR".into(), team_name: "A".into(), position: "POR".into(), ovr: 80, age: 30 },
        ];
        let a = simulate_other_league_stats(&players, 30, 42);
        let b = simulate_other_league_stats(&players, 30, 42);
        assert_eq!(a[0].goals, b[0].goals);
        assert!(a[0].apps > 20 && a[0].goals > 5);
        assert_eq!(a[1].goals, 0);
        assert!(a[1].clean_sheets > 0);
    }

    #[test]
    fn young_without_minutes_does_not_grow() {
        let r = performance_ovr(&PerformanceOvrInput {
            ea_player_id: 1, name: "Joven".into(), ovr: 74, pot: 92, age: 19,
            apps: 2, minutes: 90, avg_rating: 7.8, goals: 1, assists: 0,
            clean_sheets: 0, is_goalkeeper_or_defender: false,
        });
        assert_eq!(r.delta, 0);
    }

    #[test]
    fn starter_with_high_rating_grows_but_capped() {
        let r = performance_ovr(&PerformanceOvrInput {
            ea_player_id: 1, name: "Estrella".into(), ovr: 85, pot: 87, age: 24,
            apps: 34, minutes: 2900, avg_rating: 7.6, goals: 20, assists: 8,
            clean_sheets: 0, is_goalkeeper_or_defender: false,
        });
        assert!(r.delta >= 2 && r.suggested_ovr <= 88);
    }
}
