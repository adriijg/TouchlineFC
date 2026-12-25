use std::collections::HashMap;
use serde::{Deserialize, Serialize};

use crate::bridge::LiveSquadPlayer;
use crate::engine::inbox::{add_days_dd_mm_yyyy, days_between_dd_mm_yyyy};
use crate::engine::rng::Rng;
use crate::engine::valuation;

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
    ("Rotura muscular grado II-III", 35, 80, "Fatiga extrema", "hamstring", 5),
    ("Lesión de menisco en rodilla", 45, 100, "Giro forzado de rodilla", "knee", 5),
    ("Rotura de ligamento cruzado anterior", 240, 365, "Torsión grave de rodilla", "knee", 5),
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
        7 | 8 => 0.95, // Arranque: molestias por puesta a punto
        9 | 10 => 0.90,
        11 | 12 => 1.0,
        1 => 1.08,
        2 => 1.18, // Febrero-abril: máxima carga competitiva
        3 => 1.25,
        4 => 1.28,
        5 => 1.05,
        6 => 0.35, // Descanso fin de curso
        _ => 1.0,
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
    let mins = p.minutes_played.unwrap_or_else(|| valuation::estimate_minutes(apps)).max(0);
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

/// Incidencia objetivo: lesiones por partido del equipo (real ~0,6-0,9).
pub const INJURIES_PER_MATCH: f64 = 0.75;
/// Incidencia de entrenamiento por día (equipo completo).
pub const TRAINING_INJURIES_PER_DAY: f64 = 0.012;
/// Tope blando de bajas simultáneas.
pub const SOFT_CAP_ACTIVE: usize = 7;

fn position_factor(position_id: Option<i64>) -> f64 {
    match position_id {
        Some(0) => 0.45,                    // POR
        Some(2 | 3 | 7 | 8 | 12 | 16 | 23 | 27) => 1.15, // laterales/extremos: muscular
        Some(25) => 1.05,                  // DC
        Some(5) => 0.92,                   // DFC
        _ => 1.0,
    }
}

fn age_factor(age: Option<i64>) -> f64 {
    match age {
        Some(a) if a >= 32 => 1.35,
        Some(a) if a >= 29 => 1.18,
        Some(a) if a <= 20 => 0.85,
        _ => 1.0,
    }
}

/// Zona de recaída: lesión recuperada hace <=60 días (riesgo x2,5 misma zona).
fn relapse_zone(history: &[PlayerInjury], in_game_date: &str) -> Option<String> {
    history
        .iter()
        .filter(|inj| inj.status != "active" && inj.injury_zone != "other")
        .filter(|inj| {
            let ret = if inj.resolved_date.is_empty() {
                inj.expected_return_date.as_str()
            } else {
                inj.resolved_date.as_str()
            };
            days_between_dd_mm_yyyy(ret, in_game_date)
                .map(|d| (0..=60).contains(&d))
                .unwrap_or(false)
        })
        .max_by_key(|inj| inj.id)
        .map(|inj| inj.injury_zone.clone())
}

fn exposure_weight(
    p: &LiveSquadPlayer,
    profile: &PlayerMedicalProfile,
    relapse: bool,
) -> f64 {
    let recent = p.recent_minutes_14d.unwrap_or(0).max(0) as f64;
    let apps = p.apps.unwrap_or(0).max(0) as f64;
    // Exposición: quien juega acumula riesgo; quien no juega, solo entreno.
    let exposure = 0.22 + (recent / 270.0).clamp(0.0, 1.2) + (apps / 60.0).clamp(0.0, 0.35);
    exposure
        * position_factor(p.position_id)
        * age_factor(p.age)
        * profile.proneness_factor
        * if relapse { 2.5 } else { 1.0 }
}

/// Simula lesiones por exposición: el número esperado depende de los
/// partidos y días transcurridos desde la última evaluación (saltar 3
/// semanas ya no equivale a una sola tirada). Sin cooldown global; tope
/// blando de bajas simultáneas. RNG SplitMix64 con semilla de carrera+fecha.
#[allow(clippy::too_many_arguments)]
pub fn simulate_realistic_injuries(
    squad: &[LiveSquadPlayer],
    active_injured_ids: &[i64],
    all_history: &[PlayerInjury],
    in_game_date: &str,
    fatigue_multiplier: f64,
    seed: u64,
    guarantee_at_least_one: bool,
    days_elapsed: i64,
    matches_elapsed: Option<i64>,
) -> Vec<GeneratedInjury> {
    let mut out = Vec::new();
    let month = in_game_date
        .trim()
        .split('/')
        .nth(1)
        .and_then(|m| m.parse::<i64>().ok())
        .unwrap_or(9);
    let mut rng = Rng::new(seed);

    let eligible: Vec<&LiveSquadPlayer> = squad
        .iter()
        .filter(|p| !active_injured_ids.contains(&p.playerid))
        .collect();
    if eligible.is_empty() {
        return out;
    }

    let mut by_pid_history: HashMap<i64, Vec<PlayerInjury>> = HashMap::new();
    for inj in all_history {
        by_pid_history.entry(inj.ea_player_id).or_default().push(inj.clone());
    }

    let days = days_elapsed.clamp(1, 120) as f64;
    let matches = matches_elapsed
        .map(|m| m.clamp(0, 40) as f64)
        .unwrap_or(days / 7.0);
    let mut lambda = (INJURIES_PER_MATCH * matches + TRAINING_INJURIES_PER_DAY * days)
        * season_phase_multiplier(month)
        * fatigue_multiplier.clamp(0.4, 2.5);
    // Tope blando: con la enfermería llena, la incidencia se amortigua.
    let active_now = active_injured_ids.len();
    if active_now >= SOFT_CAP_ACTIVE {
        lambda = 0.0;
    } else if active_now >= 5 {
        lambda *= 0.45;
    } else if active_now >= 4 {
        lambda *= 0.7;
    }

    let mut count = if guarantee_at_least_one {
        1
    } else {
        rng.poisson(lambda)
    };
    count = count.min((SOFT_CAP_ACTIVE.saturating_sub(active_now)) as i64);
    if count <= 0 {
        return out;
    }

    // Pesos por jugador; muestreo ponderado sin reemplazo (orden barajado
    // por el propio RNG: sin sesgo al primer jugador de la lista).
    let mut pool: Vec<(&LiveSquadPlayer, PlayerMedicalProfile, Option<String>, f64)> = eligible
        .iter()
        .map(|p| {
            let hist = by_pid_history.get(&p.playerid).map(|v| v.as_slice()).unwrap_or(&[]);
            let profile = build_medical_profile(p.playerid, p.apps.unwrap_or(0), hist);
            let relapse = relapse_zone(hist, in_game_date);
            let weight = exposure_weight(p, &profile, relapse.is_some());
            (*p, profile, relapse, weight)
        })
        .collect();

    for _ in 0..count {
        if pool.is_empty() {
            break;
        }
        let total: f64 = pool.iter().map(|x| x.3).sum();
        let mut roll = rng.next_f64() * total;
        let mut idx = pool.len() - 1;
        for (i, item) in pool.iter().enumerate() {
            roll -= item.3;
            if roll <= 0.0 {
                idx = i;
                break;
            }
        }
        let (player, profile, relapse, _w) = pool.remove(idx);
        // Fecha de inicio dentro del periodo transcurrido.
        let offset = if days_elapsed > 1 && !guarantee_at_least_one {
            rng.below(days_elapsed)
        } else {
            0
        };
        let start_date = add_days_dd_mm_yyyy(in_game_date, -offset);
        let injury = build_injury_for_player(
            player,
            &profile,
            relapse.as_deref(),
            &start_date,
            month,
            &mut rng,
        );
        // Si ya se habría recuperado antes de hoy, no aparece como baja.
        if days_between_dd_mm_yyyy(in_game_date, &injury.expected_return_date)
            .map(|d| d > 0)
            .unwrap_or(true)
        {
            out.push(injury);
        }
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
    relapse_zone: Option<&str>,
    start_date: &str,
    month: i64,
    rng: &mut Rng,
) -> GeneratedInjury {
    // Mezcla objetivo: knock 35 / mild 35 / moderate 22 / severe 8.
    // En pretemporada predominan las molestias.
    let roll = rng.next_f64() * 100.0;
    let (severity, specs): (&str, &[InjurySpec]) = if matches!(month, 7 | 8) {
        if roll < 50.0 {
            ("knock", &KNOCK_INJURIES)
        } else if roll < 82.0 {
            ("mild", &MILD_INJURIES)
        } else if roll < 97.0 {
            ("moderate", &MODERATE_INJURIES)
        } else {
            ("severe", &SEVERE_INJURIES)
        }
    } else if roll < 35.0 {
        ("knock", &KNOCK_INJURIES)
    } else if roll < 70.0 {
        ("mild", &MILD_INJURIES)
    } else if roll < 92.0 {
        ("moderate", &MODERATE_INJURIES)
    } else {
        ("severe", &SEVERE_INJURIES)
    };

    // Recaída: misma zona con alta probabilidad.
    let spec = if let Some(zone) = relapse_zone {
        let matching: Vec<&InjurySpec> = specs.iter().filter(|sp| sp.4 == zone).collect();
        if !matching.is_empty() && rng.bernoulli(0.65) {
            matching[(rng.below(matching.len() as i64) as usize).min(matching.len() - 1)]
        } else {
            pick_spec_with_vulnerability(specs, profile, rng.next_u64())
        }
    } else {
        pick_spec_with_vulnerability(specs, profile, rng.next_u64())
    };

    let (name, _min_d, _max_d, cause, zone, fitness_impact) = *spec;
    let is_acl = name.contains("cruzado");
    // Duraciones lognormales (medianas 3/10/24/45; LCA 240-365).
    let duration_days = if is_acl {
        240 + rng.below(126)
    } else {
        match severity {
            "knock" => rng.lognormal_days(3.0, 0.55, 1, 10),
            "mild" => rng.lognormal_days(10.0, 0.60, 4, 35),
            "moderate" => rng.lognormal_days(24.0, 0.55, 10, 90),
            _ => rng.lognormal_days(45.0, 0.70, 20, 180),
        }
    };
    let expected_return_date = add_days_dd_mm_yyyy(start_date, duration_days);
    let player_name = p
        .name
        .clone()
        .unwrap_or_else(|| format!("Jugador #{}", p.playerid));

    let full_cause = if relapse_zone == Some(zone) {
        format!("{cause} (recaída en la misma zona)")
    } else if profile.severe_knee_history && zone == "knee" {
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
            game_suspended: false,
            game_suspension_games: None,
            game_suspension_comp: None,
            age: None,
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
                > compute_player_injury_risk_pct(&overworked, None, 1.0, "15/10/2041") * 1.25
        );
        assert!(
            compute_player_injury_risk_pct(&overworked, None, 1.0, "15/2/2042")
                > compute_player_injury_risk_pct(&overworked, None, 1.0, "15/8/2041")
        );
        assert!(
            compute_player_injury_risk_pct(&overworked, None, 1.0, "15/4/2042")
                > compute_player_injury_risk_pct(&overworked, None, 1.0, "15/6/2042") * 3.0
        );
    }

    #[test]
    fn test_early_season_produces_knocks_with_55_to_70_fitness() {
        let squad = vec![sample_player(10, 4, 340), sample_player(11, 2, 180)];
        let mut knocks = 0;
        for seed in 1_u64..=200 {
            let inj = simulate_realistic_injuries(&squad, &[], &[], "20/8/2041", 1.0, seed, true, 1, Some(0));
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
        assert!(knocks >= 80, "En agosto deberían predominar las molestias/tocado (got {knocks}/200)");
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
    fn test_season_incidence_is_realistic() {
        // Monte Carlo semilla fija: temporada de 43 partidos en 300 días,
        // plantilla de 25. Objetivo real ~30-45 lesiones/temporada.
        let squad: Vec<LiveSquadPlayer> = (1..=25)
            .map(|id| {
                let mut p = sample_player(id, 20, 1600);
                p.recent_minutes_14d = Some(if id <= 14 { 240 } else { 60 });
                p.position_id = Some(if id == 1 { 0 } else { 14 });
                p
            })
            .collect();
        let seasons = 60;
        let mut total = 0usize;
        for season in 0..seasons {
            let mut active: Vec<(i64, i64)> = Vec::new(); // (pid, return_day)
            let mut history: Vec<PlayerInjury> = Vec::new();
            let mut count = 0usize;
            for day in 0..300_i64 {
                active.retain(|(_, ret)| *ret > day);
                let active_ids: Vec<i64> = active.iter().map(|(pid, _)| *pid).collect();
                let matches = if day % 7 == 3 { 1 } else { 0 };
                let seed = 500_000 + (season as u64) * 100_000 + (day as u64) * 977;
                let date = add_days_dd_mm_yyyy("1/8/2041", day);
                let gen = simulate_realistic_injuries(
                    &squad, &active_ids, &history, &date, 1.0, seed, false, 1, Some(matches),
                );
                for g in gen {
                    count += 1;
                    active.push((g.ea_player_id, day + g.duration_days));
                    history.push(PlayerInjury {
                        id: count as i64,
                        ea_player_id: g.ea_player_id,
                        player_name: g.player_name.clone(),
                        injury_name: g.injury_name.clone(),
                        severity: g.severity.clone(),
                        cause: g.cause.clone(),
                        start_date: g.start_date.clone(),
                        expected_return_date: g.expected_return_date.clone(),
                        duration_days: g.duration_days,
                        remaining_days: g.duration_days,
                        status: "active".to_string(),
                        resolved_date: String::new(),
                        injury_zone: g.injury_zone.clone(),
                        fitness_impact: g.fitness_impact,
                        fitness_restored: false,
                        is_infiltrated: false,
                        infiltrated_on_date: String::new(),
                    });
                }
                assert!(active.len() <= SOFT_CAP_ACTIVE + 2);
            }
            total += count;
        }
        let mean = total as f64 / seasons as f64;
        assert!((22.0..=52.0).contains(&mean), "lesiones/temporada media {mean}");
    }

    #[test]
    fn test_severity_mix_and_durations() {
        let squad: Vec<LiveSquadPlayer> = (1..=25).map(|id| sample_player(id, 20, 1600)).collect();
        let (mut knock, mut mild, mut moderate, mut severe) = (0, 0, 0, 0);
        let mut durations: Vec<i64> = Vec::new();
        for seed in 1..=400_u64 {
            let gen = simulate_realistic_injuries(
                &squad, &[], &[], "15/11/2041", 1.0, seed * 7919, true, 1, Some(1),
            );
            assert_eq!(gen.len(), 1);
            match gen[0].severity.as_str() {
                "knock" => knock += 1,
                "mild" => mild += 1,
                "moderate" => moderate += 1,
                _ => severe += 1,
            }
            if !gen[0].injury_name.contains("cruzado") {
                durations.push(gen[0].duration_days);
            } else {
                assert!((240..=365).contains(&gen[0].duration_days));
            }
        }
        // Mezcla objetivo 35/35/22/8 con tolerancia amplia.
        assert!((90..=190).contains(&knock), "knock {knock}");
        assert!((90..=190).contains(&mild), "mild {mild}");
        assert!((45..=135).contains(&moderate), "moderate {moderate}");
        assert!((8..=70).contains(&severe), "severe {severe}");
        durations.sort();
        let median = durations[durations.len() / 2];
        assert!((5..=22).contains(&median), "mediana duración {median}");
    }

    #[test]
    fn test_jump_of_three_weeks_rolls_more_than_one_day() {
        let squad: Vec<LiveSquadPlayer> = (1..=25).map(|id| sample_player(id, 20, 1600)).collect();
        let mut one_day = 0usize;
        let mut three_weeks = 0usize;
        for seed in 1..=300_u64 {
            one_day += simulate_realistic_injuries(
                &squad, &[], &[], "15/11/2041", 1.0, seed * 31, false, 1, Some(0),
            )
            .len();
            three_weeks += simulate_realistic_injuries(
                &squad, &[], &[], "6/12/2041", 1.0, seed * 31, false, 21, Some(3),
            )
            .len();
        }
        assert!(three_weeks > one_day * 4, "1 día {one_day} vs 21 días {three_weeks}");
    }
}
