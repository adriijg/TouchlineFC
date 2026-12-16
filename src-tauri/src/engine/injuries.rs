use std::collections::HashMap;
use serde::{Deserialize, Serialize};

use crate::bridge::LiveSquadPlayer;
use crate::engine::inbox::{add_days_dd_mm_yyyy, days_between_dd_mm_yyyy};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerInjury {
    pub id: i64,
    pub ea_player_id: i64,
    pub player_name: String,
    pub injury_name: String,
    pub severity: String, // "knock" | "mild" | "moderate" | "severe"
    pub cause: String,
    pub start_date: String,
    pub expected_return_date: String,
    pub duration_days: i64,
    #[serde(default)]
    pub remaining_days: i64,
    pub status: String, // "active" | "recovered" | "rushed"
    pub resolved_date: String,
    #[serde(default = "default_zone")]
    pub injury_zone: String, // "hamstring" | "groin" | "calf" | "quad" | "ankle" | "knee" | "other"
    #[serde(default = "default_fitness_impact")]
    pub fitness_impact: i64, // 55-70 para "tocado", 38-45 leve, 20-25 moderada, 5 grave
    #[serde(default)]
    pub fitness_restored: bool,
    #[serde(default)]
    pub is_infiltrated: bool,
    #[serde(default)]
    pub infiltrated_on_date: String,
}

fn default_zone() -> String {
    "other".to_string()
}

fn default_fitness_impact() -> i64 {
    5
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerMedicalProfile {
    pub ea_player_id: i64,
    /// "Propenso a lesiones" | "Normal" | "Resistente · Rara vez se lesiona"
    pub label: String,
    pub proneness_factor: f64,
    pub total_injuries: i64,
    pub severe_knee_history: bool,
    pub weak_zone: Option<String>,
    pub note: String,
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
    pub injury_zone: String,
    pub fitness_impact: i64,
}

// (nombre, min_dias, max_dias, causa, zona, fitness_en_juego)
type InjurySpec = (&'static str, i64, i64, &'static str, &'static str, i64);

const KNOCK_INJURIES: [InjurySpec; 5] = [
    ("Sobrecarga leve en isquiotibiales (tocado)", 2, 4, "Carga de arranque / minutos", "hamstring", 65),
    ("Molestias en el aductor (tocado)", 2, 5, "Sobreesfuerzo muscular", "groin", 60),
    ("Sobrecarga en gemelo (tocado)", 2, 4, "Desgaste acumulado", "calf", 68),
    ("Contusión leve tras golpe (tocado)", 2, 3, "Choque en partido", "other", 70),
    ("Molestias leves en la rodilla (tocado)", 3, 5, "Sobrecarga articular", "knee", 55),
];

const MILD_INJURIES: [InjurySpec; 5] = [
    ("Elongación en isquiotibiales", 6, 9, "Acumulación de minutos", "hamstring", 42),
    ("Distensión leve en el aductor", 7, 10, "Carga competitiva alta", "groin", 40),
    ("Esguince leve de tobillo", 7, 11, "Torcedura en apoyo", "ankle", 38),
    ("Tendinitis rotuliana leve", 7, 12, "Sobrecarga de rodilla", "knee", 45),
    ("Contractura en cuádriceps", 6, 9, "Ritmo intenso de partidos", "quad", 45),
];

const MODERATE_INJURIES: [InjurySpec; 4] = [
    ("Rotura fibrilar grado I en gemelo", 14, 20, "Esfuerzo explosivo / fatiga", "calf", 22),
    ("Distensión muscular en cuádriceps", 15, 22, "Sobrecarga muscular", "quad", 22),
    ("Esguince de tobillo grado II", 18, 28, "Entrada dura / mal apoyo", "ankle", 20),
    ("Esguince leve en ligamento de rodilla", 20, 28, "Giro de rodilla", "knee", 20),
];

const SEVERE_INJURIES: [InjurySpec; 3] = [
    ("Rotura muscular grado II-III", 32, 48, "Fatiga extrema", "hamstring", 5),
    ("Lesión de menisco en rodilla", 48, 72, "Giro forzado de rodilla", "knee", 5),
    ("Rotura de ligamento cruzado anterior", 145, 205, "Torsión grave de rodilla", "knee", 5),
];

pub fn zone_label_es(zone: &str) -> &'static str {
    match zone {
        "knee" => "rodilla",
        "ankle" => "tobillo",
        "hamstring" => "isquiotibiales",
        "groin" => "aductor",
        "calf" => "gemelo",
        "quad" => "cuádriceps",
        _ => "zona muscular",
    }
}

/// Rasgo innato determinista de fragilidad/resistencia por ID de jugador (~20% resistente, ~60% normal, ~20% propenso).
fn base_genetic_proneness(ea_player_id: i64) -> f64 {
    let h = (ea_player_id as u64)
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    let bucket = (h >> 16) % 100;
    if bucket < 20 {
        0.58 // Muy resistente
    } else if bucket >= 80 {
        1.32 // Tendencia natural algo más frágil
    } else {
        1.0
    }
}

/// Construye el perfil médico real del jugador combinando rasgo base, historial completo y secuelas (ej. rodilla).
pub fn build_medical_profile(
    ea_player_id: i64,
    apps: i64,
    history: &[PlayerInjury],
) -> PlayerMedicalProfile {
    let base = base_genetic_proneness(ea_player_id);
    let total = history.len() as i64;
    let mut zone_counts: HashMap<&str, i64> = HashMap::new();
    let mut severe_knee = false;

    for inj in history {
        let z = inj.injury_zone.as_str();
        let entry = zone_counts.entry(z).or_insert(0);
        *entry += 1;
        let low_name = inj.injury_name.to_lowercase();
        if (z == "knee" || low_name.contains("cruzado") || low_name.contains("menisco") || low_name.contains("rodilla"))
            && (inj.severity == "severe" || low_name.contains("cruzado") || low_name.contains("menisco"))
        {
            severe_knee = true;
        }
    }

    let mut weak_candidates: Vec<(&str, i64)> = zone_counts
        .into_iter()
        .filter(|(z, cnt)| *z != "other" && (*cnt >= 2 || (*z == "knee" && severe_knee)))
        .collect();
    // Orden determinista: más casos primero, desempate alfabético (antes dependía del HashMap)
    weak_candidates.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let weak_zone = weak_candidates.first().map(|(z, _)| z.to_string());

    // Aprendizaje real a partir del historial de la carrera
    let history_mult = if total == 0 {
        if apps >= 15 {
            0.78 // Ha demostrado aguantar muchos partidos sin romperse
        } else {
            1.0
        }
    } else if total == 1 {
        1.05
    } else if total == 2 {
        1.24
    } else {
        (1.38 + ((total - 3) as f64) * 0.14).min(1.85)
    };

    let sequela_mult = if severe_knee { 1.28 } else { 1.0 };
    let factor = (base * history_mult * sequela_mult).clamp(0.45, 2.15);

    let (label, note) = if severe_knee {
        (
            "Propenso · Secuela en rodilla".to_string(),
            format!(
                "Antecedente grave de rodilla ({total} baja(s) registradas): mayor propensión a molestias articulares y recaídas."
            ),
        )
    } else if total >= 3 || factor >= 1.32 {
        (
            "Propenso a lesiones".to_string(),
            match weak_zone.as_deref() {
                Some(z) => format!(
                    "Historial recurrente ({total} bajas). Zona más castigada: {}.",
                    zone_label_es(z)
                ),
                None => format!(
                    "Tiende a sufrir molestias con frecuencia ({total} bajas registradas)."
                ),
            },
        )
    } else if factor <= 0.72 || (total == 0 && base < 0.8) {
        (
            "Resistente · Rara vez se lesiona".to_string(),
            "Jugador muy fiable físicamente que rara vez cae lesionado.".to_string(),
        )
    } else {
        (
            "Estándar".to_string(),
            if total == 0 {
                "Sin historial médico relevante hasta la fecha.".to_string()
            } else {
                format!("{total} incidencia(s) médica(s) previa(s) en la carrera.")
            },
        )
    };

    PlayerMedicalProfile {
        ea_player_id,
        label,
        proneness_factor: factor,
        total_injuries: total,
        severe_knee_history: severe_knee,
        weak_zone,
        note,
    }
}

/// Curva estacional según el mes del año (1..12):
/// - Inicio (julio-agosto): tono bajo, mayormente molestias ("tocado") al 55–70%.
/// - Otoño-invierno temprano (septiembre-enero): moderado-bajo.
/// - Meses clave (febrero-abril): pico de carga y lesiones musculares.
pub fn season_phase_multiplier(month: i64) -> f64 {
    match month {
        7 | 8 => 0.85,  // Arranque: molestias leves por puesta a punto
        9 | 10 => 0.55, // Inicio de liga fresco
        11 | 12 => 0.72,
        1 => 0.88,
        2 => 1.45, // Febrero-Abril: meses clave con máxima carga competitiva
        3 => 1.60,
        4 => 1.65,
        5 => 1.05,
        6 => 0.25, // Descanso fin de curso
        _ => 0.75,
    }
}

/// Calcula el riesgo diario (%) de sufrir una incidencia médica según minutos reales, partidos jugados,
/// momento del calendario, perfil histórico/propensión del jugador y multiplicador de fatiga.
pub fn compute_player_injury_risk_pct(
    p: &LiveSquadPlayer,
    profile: Option<&PlayerMedicalProfile>,
    fatigue_multiplier: f64,
    in_game_date: &str,
) -> f64 {
    let apps = p.apps.unwrap_or(0).max(0);
    let mins = p.minutes_played.unwrap_or_else(|| apps.saturating_mul(78)).max(0);
    let avg_mins = if apps > 0 { (mins as f64) / (apps as f64) } else { 0.0 };

    // Base diaria muy contenida: si no juega apenas hay riesgo; si lo juega todo sube de forma realista
    let load_factor = if apps == 0 {
        0.004
    } else if avg_mins >= 82.0 {
        0.088
    } else if avg_mins >= 65.0 {
        0.056
    } else {
        0.024
    };

    // Desgaste acumulado en temporada (minutos + número de partidos)
    let accum_bonus = ((mins as f64) / 3400.0).min(0.055) + if apps >= 32 { 0.025 } else { 0.0 };

    // Congestión reciente en últimos 14 días
    let recent_14d = p.recent_minutes_14d.unwrap_or(0).max(0);
    let recent_factor = if apps == 0 {
        1.0
    } else if recent_14d >= 270 {
        1.45 // 3+ partidos completos en 14 días
    } else if recent_14d >= 180 {
        1.18 // Carga alta reciente
    } else if recent_14d == 0 {
        0.65 // Descanso / rotación
    } else {
        1.0
    };

    let month = in_game_date
        .trim()
        .split('/')
        .nth(1)
        .and_then(|m| m.parse::<i64>().ok())
        .unwrap_or(9);
    let phase_factor = season_phase_multiplier(month);

    let proneness = profile
        .map(|pr| pr.proneness_factor)
        .unwrap_or_else(|| base_genetic_proneness(p.playerid));

    ((load_factor + accum_bonus)
        * recent_factor
        * phase_factor
        * proneness
        * fatigue_multiplier.clamp(0.4, 2.5))
    .clamp(0.002, 1.45)
}

/// Simula lesiones realistas evitando plagas semanales:
/// - Fuera de peticiones manuales, respeta un enfriamiento mínimo de 10 días desde el último parte
///   y un tope de bajas activas simultáneas (3 en feb–abr, 2 el resto del año).
pub fn simulate_realistic_injuries(
    squad: &[LiveSquadPlayer],
    active_injured_ids: &[i64],
    all_history: &[PlayerInjury],
    in_game_date: &str,
    fatigue_multiplier: f64,
    seed: u64,
    guarantee_at_least_one: bool,
) -> Vec<GeneratedInjury> {
    let mut out = Vec::new();
    let month = in_game_date
        .trim()
        .split('/')
        .nth(1)
        .and_then(|m| m.parse::<i64>().ok())
        .unwrap_or(9);
    let is_peak_months = matches!(month, 2 | 3 | 4);
    let max_concurrent = if is_peak_months { 3 } else { 2 };

    if !guarantee_at_least_one {
        if active_injured_ids.len() >= max_concurrent {
            return out;
        }
        // Evitar que aparezcan lesiones prácticamente todas las semanas
        let min_days_cooldown = if is_peak_months { 7 } else { 11 };
        let too_recent = all_history.iter().any(|inj| {
            if let Some(d) = days_between_dd_mm_yyyy(&inj.start_date, in_game_date) {
                d >= 0 && d < min_days_cooldown
            } else {
                false
            }
        });
        if too_recent {
            return out;
        }
    }

    let eligible: Vec<&LiveSquadPlayer> = squad
        .iter()
        .filter(|p| !active_injured_ids.contains(&p.playerid))
        .collect();
    if eligible.is_empty() {
        return out;
    }

    let mut by_pid_history: HashMap<i64, Vec<PlayerInjury>> = HashMap::new();
    for inj in all_history {
        by_pid_history
            .entry(inj.ea_player_id)
            .or_default()
            .push(inj.clone());
    }

    for (idx, p) in eligible.iter().enumerate() {
        let hist = by_pid_history
            .get(&p.playerid)
            .map(|v| v.as_slice())
            .unwrap_or(&[]);
        let profile = build_medical_profile(p.playerid, p.apps.unwrap_or(0), hist);
        let risk_pct = compute_player_injury_risk_pct(p, Some(&profile), fatigue_multiplier, in_game_date);

        let h = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add((p.playerid as u64).wrapping_mul(1442695040888963407))
            .wrapping_add(idx as u64);
        let roll = ((h >> 16) % 10000) as f64 / 100.0; // 0.00 .. 99.99

        if roll < risk_pct {
            out.push(build_injury_for_player(p, &profile, in_game_date, month, h));
            break;
        }
    }

    if guarantee_at_least_one && out.is_empty() {
        // En simulación manual, ponderamos por carga real de minutos + propensión histórica
        let mut by_load = eligible.clone();
        by_load.sort_by(|a, b| {
            let ha = by_pid_history.get(&a.playerid).map(|v| v.len() as i64).unwrap_or(0);
            let hb = by_pid_history.get(&b.playerid).map(|v| v.len() as i64).unwrap_or(0);
            let la = a.recent_minutes_14d.unwrap_or(0).saturating_mul(3)
                .saturating_add(a.minutes_played.unwrap_or_else(|| a.apps.unwrap_or(0).saturating_mul(78)))
                .saturating_add(ha.saturating_mul(180));
            let lb = b.recent_minutes_14d.unwrap_or(0).saturating_mul(3)
                .saturating_add(b.minutes_played.unwrap_or_else(|| b.apps.unwrap_or(0).saturating_mul(78)))
                .saturating_add(hb.saturating_mul(180));
            lb.cmp(&la)
        });
        let top_pool = by_load.len().min(6);
        let picked = by_load[(seed as usize) % top_pool];
        let hist = by_pid_history
            .get(&picked.playerid)
            .map(|v| v.as_slice())
            .unwrap_or(&[]);
        let profile = build_medical_profile(picked.playerid, picked.apps.unwrap_or(0), hist);
        out.push(build_injury_for_player(picked, &profile, in_game_date, month, seed));
    }

    out
}

fn pick_spec_with_vulnerability<'a>(
    specs: &'a [InjurySpec],
    profile: &PlayerMedicalProfile,
    hash: u64,
) -> &'a InjurySpec {
    // Si tiene antecedente grave de rodilla o zona débil marcada, favorecemos incidencias de esa zona
    let target_zone = if profile.severe_knee_history {
        Some("knee")
    } else {
        profile.weak_zone.as_deref()
    };
    if let Some(z) = target_zone {
        if ((hash >> 5) % 100) < 55 {
            let matching: Vec<&InjurySpec> = specs.iter().filter(|s| s.4 == z).collect();
            if !matching.is_empty() {
                return matching[((hash >> 11) as usize) % matching.len()];
            }
        }
    }
    &specs[((hash >> 4) as usize) % specs.len()]
}

fn build_injury_for_player(
    p: &LiveSquadPlayer,
    profile: &PlayerMedicalProfile,
    start_date: &str,
    month: i64,
    hash: u64,
) -> GeneratedInjury {
    let tier_roll = (hash >> 8) % 100;
    // Al iniciar temporada (jul-ago) predominan ampliamente las molestias/sobrecargas ("tocado": fitness 55–70%)
    let (severity, spec) = if matches!(month, 7 | 8) {
        if tier_roll < 85 {
            ("knock", pick_spec_with_vulnerability(&KNOCK_INJURIES, profile, hash))
        } else if tier_roll < 97 {
            ("mild", pick_spec_with_vulnerability(&MILD_INJURIES, profile, hash))
        } else {
            ("moderate", pick_spec_with_vulnerability(&MODERATE_INJURIES, profile, hash))
        }
    } else if matches!(month, 2 | 3 | 4) {
        // Meses de máxima exigencia: algo más de probabilidad de lesiones musculares moderadas/graves
        if tier_roll < 42 {
            ("knock", pick_spec_with_vulnerability(&KNOCK_INJURIES, profile, hash))
        } else if tier_roll < 74 {
            ("mild", pick_spec_with_vulnerability(&MILD_INJURIES, profile, hash))
        } else if tier_roll < 92 {
            ("moderate", pick_spec_with_vulnerability(&MODERATE_INJURIES, profile, hash))
        } else {
            ("severe", pick_spec_with_vulnerability(&SEVERE_INJURIES, profile, hash))
        }
    } else if tier_roll < 55 {
        ("knock", pick_spec_with_vulnerability(&KNOCK_INJURIES, profile, hash))
    } else if tier_roll < 82 {
        ("mild", pick_spec_with_vulnerability(&MILD_INJURIES, profile, hash))
    } else if tier_roll < 94 {
        ("moderate", pick_spec_with_vulnerability(&MODERATE_INJURIES, profile, hash))
    } else {
        ("severe", pick_spec_with_vulnerability(&SEVERE_INJURIES, profile, hash))
    };

    let (name, min_d, max_d, cause, zone, fitness_impact) = *spec;
    let span = (max_d - min_d).max(1);
    let duration_days = min_d + ((hash >> 20) as i64 % (span + 1));
    let expected_return_date = add_days_dd_mm_yyyy(start_date, duration_days);
    let player_name = p
        .name
        .clone()
        .unwrap_or_else(|| format!("Jugador #{}", p.playerid));

    let full_cause = if profile.severe_knee_history && zone == "knee" {
        format!("{cause} (secuela de rodilla previa)")
    } else if profile.total_injuries >= 3 {
        format!("{cause} (alta tendencia previa)")
    } else {
        cause.to_string()
    };

    GeneratedInjury {
        ea_player_id: p.playerid,
        player_name,
        injury_name: name.to_string(),
        severity: severity.to_string(),
        cause: full_cause,
        start_date: start_date.to_string(),
        expected_return_date,
        duration_days,
        injury_zone: zone.to_string(),
        fitness_impact,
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
            recent_minutes_14d: Some(mins.min(270)),
            match_minutes: vec![],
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
            game_injured: false,
            game_injury_type: None,
            game_recovery_days: None,
        }
    }

    #[test]
    fn test_remaining_injury_days_counts_down() {
        let inj = PlayerInjury {
            id: 1,
            ea_player_id: 477561,
            player_name: "Jesús González".to_string(),
            injury_name: "Rotura fibrilar".to_string(),
            severity: "moderate".to_string(),
            cause: "Fatiga".to_string(),
            start_date: "31/8/2041".to_string(),
            expected_return_date: "13/9/2041".to_string(),
            duration_days: 13,
            remaining_days: 13,
            status: "active".to_string(),
            resolved_date: String::new(),
            injury_zone: "calf".to_string(),
            fitness_impact: 22,
            fitness_restored: false,
            is_infiltrated: false,
            infiltrated_on_date: String::new(),
        };
        assert_eq!(remaining_injury_days(&inj, "1/9/2041"), 12);
        assert_eq!(remaining_injury_days(&inj, "10/9/2041"), 3);
        assert_eq!(remaining_injury_days(&inj, "13/9/2041"), 0);
        assert_eq!(remaining_injury_days(&inj, "15/9/2041"), 0);
    }

    #[test]
    fn test_heavy_load_and_feb_to_apr_peak_increase_injury_risk() {
        let overworked = sample_player(1, 28, 2480);
        let rested = sample_player(2, 0, 0);
        assert!(
            compute_player_injury_risk_pct(&overworked, None, 1.0, "15/3/2042")
                > compute_player_injury_risk_pct(&rested, None, 1.0, "15/3/2042") * 5.0
        );
        // Febrero-abril tiene claramente más carga de riesgo que octubre, agosto o junio
        assert!(
            compute_player_injury_risk_pct(&overworked, None, 1.0, "15/3/2042")
                > compute_player_injury_risk_pct(&overworked, None, 1.0, "15/10/2041") * 2.0
        );
        assert!(
            compute_player_injury_risk_pct(&overworked, None, 1.0, "15/2/2042")
                > compute_player_injury_risk_pct(&overworked, None, 1.0, "15/8/2041")
        );
        assert!(
            compute_player_injury_risk_pct(&overworked, None, 1.0, "15/4/2042")
                > compute_player_injury_risk_pct(&overworked, None, 1.0, "15/6/2042") * 4.0
        );
    }

    #[test]
    fn test_early_season_produces_knocks_with_55_to_70_fitness() {
        let squad = vec![sample_player(10, 4, 340), sample_player(11, 2, 180)];
        let mut knocks = 0;
        for seed in 1_u64..=40 {
            let inj = simulate_realistic_injuries(&squad, &[], &[], "20/8/2041", 1.0, seed, true);
            assert_eq!(inj.len(), 1);
            if inj[0].severity == "knock" {
                knocks += 1;
                assert!(
                    (50..=75).contains(&inj[0].fitness_impact),
                    "Un jugador tocado debe conservar fitness 50-75, fue {}",
                    inj[0].fitness_impact
                );
            }
        }
        assert!(knocks >= 25, "En agosto deberían predominar las molestias/tocado (got {knocks}/40)");
    }

    #[test]
    fn test_acl_history_raises_knee_vulnerability_and_proneness() {
        let acl_history = vec![PlayerInjury {
            id: 99,
            ea_player_id: 777,
            player_name: "Jugador 777".to_string(),
            injury_name: "Rotura de ligamento cruzado anterior".to_string(),
            severity: "severe".to_string(),
            cause: "Torsión".to_string(),
            start_date: "10/2/2041".to_string(),
            expected_return_date: "15/8/2041".to_string(),
            duration_days: 186,
            remaining_days: 0,
            status: "recovered".to_string(),
            resolved_date: "15/8/2041".to_string(),
            injury_zone: "knee".to_string(),
            fitness_impact: 5,
            fitness_restored: true,
            is_infiltrated: false,
            infiltrated_on_date: String::new(),
        }];
        let p = sample_player(777, 25, 2100);
        let prof_acl = build_medical_profile(777, 25, &acl_history);
        let prof_clean = build_medical_profile(777, 25, &[]);

        assert!(prof_acl.severe_knee_history);
        assert_eq!(prof_acl.weak_zone.as_deref(), Some("knee"));
        assert!(prof_acl.proneness_factor > prof_clean.proneness_factor);
        assert!(
            compute_player_injury_risk_pct(&p, Some(&prof_acl), 1.0, "10/3/2042")
                > compute_player_injury_risk_pct(&p, Some(&prof_clean), 1.0, "10/3/2042")
        );
    }

    #[test]
    fn test_cooldown_prevents_weekly_injury_spam() {
        let squad: Vec<LiveSquadPlayer> = (1..=25).map(|id| sample_player(id, 15, 1300)).collect();
        let recent_history = vec![PlayerInjury {
            id: 1,
            ea_player_id: 999,
            player_name: "Otro".to_string(),
            injury_name: "Sobrecarga".to_string(),
            severity: "knock".to_string(),
            cause: "Carga".to_string(),
            start_date: "5/10/2041".to_string(),
            expected_return_date: "8/10/2041".to_string(),
            duration_days: 3,
            remaining_days: 0,
            status: "recovered".to_string(),
            resolved_date: "8/10/2041".to_string(),
            injury_zone: "hamstring".to_string(),
            fitness_impact: 65,
            fitness_restored: true,
            is_infiltrated: false,
            infiltrated_on_date: String::new(),
        }];
        let res = simulate_realistic_injuries(&squad, &[], &recent_history, "10/10/2041", 1.0, 123, false);
        assert!(res.is_empty(), "No debe generar otra baja automática 5 días después");
    }
}
