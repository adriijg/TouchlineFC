use serde::{Deserialize, Serialize};

use crate::bridge::LiveSquadPlayer;
use crate::engine::inbox::{add_days_dd_mm_yyyy, days_between_dd_mm_yyyy};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerInjury {
    pub id: i64,
    pub ea_player_id: i64,
    pub player_name: String,
    pub injury_name: String,
    pub severity: String, // "mild" | "moderate" | "severe"
    pub cause: String,
    pub start_date: String,
    pub expected_return_date: String,
    pub duration_days: i64,
    pub status: String, // "active" | "recovered" | "rushed"
    pub resolved_date: String,
}

#[derive(Debug, Clone)]
pub struct GeneratedInjury {
    pub ea_player_id: i64,
    pub player_name: String,
    pub injury_name: String,
    pub severity: String,
    pub cause: String,
    pub start_date: String,
    pub expected_return_date: String,
    pub duration_days: i64,
}

const MILD_INJURIES: [(&str, i64, i64, &str); 4] = [
    ("Sobrecarga muscular en isquiotibiales", 3, 6, "Acumulación de minutos"),
    ("Contusión ósea tras lance de partido", 3, 5, "Golpe en partido"),
    ("Molestias en el aductor", 5, 8, "Carga competitiva alta"),
    ("Esguince leve de tobillo", 7, 10, "Torcedura en apoyo"),
];

const MODERATE_INJURIES: [(&str, i64, i64, &str); 3] = [
    ("Rotura fibrilar grado I en gemelo", 12, 18, "Esfuerzo explosivo / fatiga"),
    ("Distensión muscular en cuádriceps", 14, 21, "Sobrecarga muscular"),
    ("Esguince de tobillo grado II", 18, 28, "Entrada dura / mal apoyo"),
];

const SEVERE_INJURIES: [(&str, i64, i64, &str); 3] = [
    ("Rotura muscular grado II-III", 30, 45, "Fatiga extrema"),
    ("Lesión de menisco", 45, 65, "Giro de rodilla"),
    ("Fractura de estrés / ligamento", 60, 88, "Impacto grave"),
];

/// Estima la probabilidad (%) de sufrir una lesión en una sesión/post-partido según minutos y multiplicador.
pub fn compute_player_injury_risk_pct(p: &LiveSquadPlayer, fatigue_multiplier: f64) -> f64 {
    let apps = p.apps.unwrap_or(0).max(0);
    let mins = p.minutes_played.unwrap_or(apps * 68).max(0);
    let avg_mins = if apps > 0 { (mins as f64) / (apps as f64) } else { 0.0 };

    let load_factor = if apps == 0 {
        0.35 // solo riesgo mínimo de entrenamiento
    } else if avg_mins >= 80.0 {
        3.8
    } else if avg_mins >= 60.0 {
        2.5
    } else {
        1.4
    };

    let accum_bonus = ((mins as f64) / 600.0).min(2.0);
    ((load_factor + accum_bonus) * fatigue_multiplier.clamp(0.4, 2.5)).clamp(0.2, 18.0)
}

/// Simula lesiones realistas (más frecuentes que EA FC 25 por defecto, pero mayoritariamente cortas).
/// `guarantee_at_least_one`: si el usuario pulsa manualmente "Simular parte médico", garantiza detectar 1 baja realista.
pub fn simulate_realistic_injuries(
    squad: &[LiveSquadPlayer],
    active_injured_ids: &[i64],
    in_game_date: &str,
    fatigue_multiplier: f64,
    seed: u64,
    guarantee_at_least_one: bool,
) -> Vec<GeneratedInjury> {
    let mut out = Vec::new();
    let eligible: Vec<&LiveSquadPlayer> = squad
        .iter()
        .filter(|p| !active_injured_ids.contains(&p.playerid))
        .collect();
    if eligible.is_empty() {
        return out;
    }

    // Ordenar o ponderar por carga de minutos para que los más exigidos tengan más riesgo real
    for (idx, p) in eligible.iter().enumerate() {
        let risk_pct = compute_player_injury_risk_pct(p, fatigue_multiplier);
        let h = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add((p.playerid as u64).wrapping_mul(1442695040888963407))
            .wrapping_add(idx as u64);
        let roll = ((h >> 16) % 1000) as f64 / 10.0; // 0.0 .. 99.9

        if roll < risk_pct && out.len() < 2 {
            out.push(build_injury_for_player(p, in_game_date, h));
        }
    }

    if guarantee_at_least_one && out.is_empty() {
        // Elegir preferentemente entre los que más minutos acumulan
        let mut by_load = eligible.clone();
        by_load.sort_by(|a, b| {
            let ma = a.minutes_played.unwrap_or(a.apps.unwrap_or(0) * 65);
            let mb = b.minutes_played.unwrap_or(b.apps.unwrap_or(0) * 65);
            mb.cmp(&ma)
        });
        let top_pool = by_load.len().min(8);
        let picked = by_load[(seed as usize) % top_pool];
        out.push(build_injury_for_player(picked, in_game_date, seed));
    }

    out
}

fn build_injury_for_player(p: &LiveSquadPlayer, start_date: &str, hash: u64) -> GeneratedInjury {
    let tier_roll = (hash >> 8) % 100;
    let (severity, name, min_d, max_d, cause) = if tier_roll < 62 {
        let (n, a, b, c) = MILD_INJURIES[((hash >> 4) as usize) % MILD_INJURIES.len()];
        ("mild", n, a, b, c)
    } else if tier_roll < 90 {
        let (n, a, b, c) = MODERATE_INJURIES[((hash >> 4) as usize) % MODERATE_INJURIES.len()];
        ("moderate", n, a, b, c)
    } else {
        let (n, a, b, c) = SEVERE_INJURIES[((hash >> 4) as usize) % SEVERE_INJURIES.len()];
        ("severe", n, a, b, c)
    };

    let span = (max_d - min_d).max(1);
    let duration_days = min_d + ((hash >> 20) as i64 % (span + 1));
    let expected_return_date = add_days_dd_mm_yyyy(start_date, duration_days);
    let player_name = p
        .name
        .clone()
        .unwrap_or_else(|| format!("Jugador #{}", p.playerid));

    GeneratedInjury {
        ea_player_id: p.playerid,
        player_name,
        injury_name: name.to_string(),
        severity: severity.to_string(),
        cause: cause.to_string(),
        start_date: start_date.to_string(),
        expected_return_date,
        duration_days,
    }
}

/// Calcula cuántos días faltan para el alta médica según la fecha actual del juego.
pub fn remaining_injury_days(injury: &PlayerInjury, current_date: &str) -> i64 {
    days_between_dd_mm_yyyy(current_date, &injury.expected_return_date)
        .unwrap_or(injury.duration_days)
        .max(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::LivePlayerMorale;

    fn sample_player(id: i64, apps: i64, mins: i64) -> LiveSquadPlayer {
        LiveSquadPlayer {
            playerid: id,
            name: Some(format!("Jugador {id}")),
            ovr: Some(82),
            pot: Some(86),
            position_id: Some(14),
            jersey: Some(8),
            contract_until: Some(2044),
            wage: Some(65_000),
            release_clause: None,
            nationality_id: Some(45),
            transfer_listed: false,
            loan_listed: false,
            apps: Some(apps),
            minutes_played: Some(mins),
            goals: Some(1),
            assists: Some(1),
            avg_rating: Some(7.1),
            yellow_cards: Some(0),
            red_cards: Some(0),
            clean_sheets: Some(0),
            xg: None,
            squad_role: Some(1),
            morale: None::<LivePlayerMorale>,
            comp_stats: vec![],
        }
    }

    #[test]
    fn test_heavy_load_increases_injury_risk() {
        let overworked = sample_player(1, 10, 890);
        let rested = sample_player(2, 0, 0);
        assert!(
            compute_player_injury_risk_pct(&overworked, 1.0)
                > compute_player_injury_risk_pct(&rested, 1.0) * 5.0
        );
    }

    #[test]
    fn test_manual_injury_simulation_returns_realistic_duration() {
        let squad = vec![sample_player(10, 8, 700), sample_player(11, 2, 90)];
        let inj = simulate_realistic_injuries(&squad, &[], "10/9/2041", 1.0, 42, true);
        assert_eq!(inj.len(), 1);
        assert!(inj[0].duration_days >= 3 && inj[0].duration_days <= 90);
    }
}
