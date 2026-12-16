//! Motor puro de informes de ojeo estilo FM.
//!
//! El ojeador no ve el OVR/POT real: ve una estimación con error
//! determinista (misma semilla => mismo informe) cuya dispersión depende
//! de su capacidad de juzgar habilidad/potencial (1..20). El score valora
//! el nivel *observado* frente a la media de la plantilla, el margen de
//! mejora, la edad, la relación calidad/precio, la oportunidad de un
//! contrato que expira pronto y si la posición es una necesidad.
//! El resumen solo cita datos del candidato; no inventa hechos.

use crate::engine::rng::Rng;

#[derive(Debug, Clone)]
pub struct ScoutProfile {
    pub judging_ability: i64,   // 1..20
    pub judging_potential: i64, // 1..20
}

#[derive(Debug, Clone)]
pub struct ScoutCandidate {
    pub ea_player_id: i64,
    pub player_name: String,
    pub team_name: String,
    pub league_name: String,
    pub position: String,
    pub age: Option<i64>,
    pub ovr: i64,
    pub pot: i64,
    pub est_value: i64,
    pub est_wage: i64,
    pub contract_until: i64,
    pub current_year: i64,
    pub attributes: Vec<(String, i64)>,
}

#[derive(Debug, Clone)]
pub struct ScoutAssessment {
    pub score: i64, // 0..100
    pub grade: String,
    pub recommendation: String,
    pub summary: String,
    pub strengths: String,
    pub concerns: String,
    pub observed_ovr: i64,
    pub observed_pot: i64,
}

/// Desviación típica del error de observación según la capacidad (1..20):
/// un ojeador de 20 casi no se equivoca (σ≈0,18), uno de 1 dispersa mucho
/// (σ≈3,6). El error se redondea a entero y se acota a ±7.
fn observation_error(judging: i64, rng: &mut Rng) -> i64 {
    let j = judging.clamp(1, 20) as f64;
    let sigma = (21.0 - j) * 0.18;
    (rng.normal() * sigma).round() as i64
}

fn observed(real: i64, judging: i64, rng: &mut Rng) -> i64 {
    (real + observation_error(judging, rng).clamp(-7, 7)).clamp(40, 99)
}

fn grade_for(score: i64) -> &'static str {
    match score {
        s if s >= 80 => "A",
        s if s >= 65 => "B",
        s if s >= 50 => "C",
        s if s >= 35 => "D",
        _ => "E",
    }
}

fn recommendation_for(score: i64) -> &'static str {
    match score {
        s if s >= 75 => "Objetivo prioritario",
        s if s >= 60 => "Fichar si encaja el precio",
        s if s >= 45 => "Seguir observando",
        _ => "Descartar por ahora",
    }
}

/// Etiqueta en español de una clave de atributo EA (mismas claves que
/// `ALLOWED_ATTR_KEYS` en db/queries.rs y ATTRIBUTE_GROUPS en el front).
fn attr_label(key: &str) -> Option<&'static str> {
    Some(match key {
        "crossing" => "Centros",
        "finishing" => "Definición",
        "headingaccuracy" => "Precisión de cabeza",
        "shortpassing" => "Pase corto",
        "volleys" => "Voleas",
        "defensiveawareness" => "Capacidad defensiva",
        "standingtackle" => "Robo",
        "slidingtackle" => "Entrada",
        "dribbling" => "Regate",
        "curve" => "Efecto",
        "freekickaccuracy" => "Faltas",
        "longpassing" => "Pase largo",
        "ballcontrol" => "Control de balón",
        "shotpower" => "Potencia de tiro",
        "jumping" => "Salto",
        "stamina" => "Resistencia",
        "strength" => "Fuerza",
        "longshots" => "Tiros lejanos",
        "acceleration" => "Aceleración",
        "sprintspeed" => "Velocidad",
        "agility" => "Agilidad",
        "reactions" => "Reacciones",
        "balance" => "Equilibrio",
        "aggression" => "Agresividad",
        "composure" => "Compostura",
        "interceptions" => "Intercepciones",
        "positioning" => "Posicionamiento ofensivo",
        "vision" => "Visión",
        "penalties" => "Penaltis",
        "gkdiving" => "Estirada",
        "gkhandling" => "Paradas",
        "gkkicking" => "Saque",
        "gkpositioning" => "Colocación",
        "gkreflexes" => "Reflejos",
        _ => return None,
    })
}

/// Atributos cuyo valor bajo sí es una preocupación según la posición.
/// Para un delantero no importa que sus reflejos de portero sean bajos.
fn relevant_low_attrs(position: &str) -> &'static [&'static str] {
    match position.trim().to_ascii_uppercase().as_str() {
        "POR" | "GK" => &[
            "gkdiving",
            "gkhandling",
            "gkkicking",
            "gkpositioning",
            "gkreflexes",
            "reactions",
        ],
        "DFC" | "CB" => &[
            "defensiveawareness",
            "standingtackle",
            "slidingtackle",
            "interceptions",
            "headingaccuracy",
            "strength",
            "jumping",
            "sprintspeed",
        ],
        "LD" | "LI" | "CAD" | "CAI" | "RB" | "LB" | "RWB" | "LWB" => &[
            "defensiveawareness",
            "standingtackle",
            "crossing",
            "sprintspeed",
            "acceleration",
            "stamina",
            "interceptions",
        ],
        "MCD" | "CDM" => &[
            "defensiveawareness",
            "standingtackle",
            "interceptions",
            "shortpassing",
            "strength",
            "stamina",
            "vision",
        ],
        "MC" | "CM" => &[
            "shortpassing",
            "longpassing",
            "vision",
            "ballcontrol",
            "stamina",
            "defensiveawareness",
            "composure",
        ],
        "MCO" | "CAM" => &[
            "vision",
            "shortpassing",
            "dribbling",
            "ballcontrol",
            "composure",
            "finishing",
        ],
        "MD" | "MI" | "ED" | "EI" | "RM" | "LM" | "RW" | "LW" => &[
            "crossing",
            "dribbling",
            "sprintspeed",
            "acceleration",
            "ballcontrol",
            "finishing",
            "vision",
        ],
        "DC" | "SD" | "ST" | "CF" => &[
            "finishing",
            "positioning",
            "composure",
            "dribbling",
            "sprintspeed",
            "headingaccuracy",
            "strength",
            "ballcontrol",
        ],
        // Posición desconocida: todo salvo atributos de portero y balón parado.
        _ => &[
            "finishing",
            "dribbling",
            "sprintspeed",
            "vision",
            "defensiveawareness",
            "standingtackle",
            "shortpassing",
            "ballcontrol",
            "stamina",
            "strength",
            "composure",
            "reactions",
        ],
    }
}

fn strengths_text(c: &ScoutCandidate) -> String {
    if c.attributes.is_empty() {
        return "Sin datos de atributos para destacar fortalezas.".to_string();
    }
    let mut top: Vec<(&str, i64)> = c
        .attributes
        .iter()
        .filter(|(_, v)| *v >= 75)
        .filter_map(|(k, v)| attr_label(k).map(|label| (label, *v)))
        .collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    top.truncate(3);
    if top.is_empty() {
        return "Sin atributos destacados (≥75) en los datos observados.".to_string();
    }
    top.iter()
        .map(|(label, v)| format!("{label} {v}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn concerns_text(
    c: &ScoutCandidate,
    observed_ovr: i64,
    observed_pot: i64,
    squad_avg: i64,
    value_score: f64,
) -> String {
    let mut items: Vec<String> = Vec::new();
    let relevant = relevant_low_attrs(&c.position);
    let mut lows: Vec<(&str, i64)> = c
        .attributes
        .iter()
        .filter(|(k, v)| *v < 55 && relevant.contains(&k.as_str()))
        .filter_map(|(k, v)| attr_label(k).map(|label| (label, *v)))
        .collect();
    lows.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(b.0)));
    for (label, v) in lows.into_iter().take(2) {
        items.push(format!("{label} bajo ({v})"));
    }
    if let Some(age) = c.age {
        if age >= 32 {
            items.push(format!("edad avanzada ({age} años)"));
        } else if age >= 28 && observed_pot <= observed_ovr {
            items.push("poco margen de mejora a su edad".to_string());
        }
    }
    if observed_ovr < squad_avg - 3 {
        items.push(format!(
            "nivel observado por debajo de la media de la plantilla ({squad_avg})"
        ));
    }
    if value_score <= -5.0 && c.est_value > 0 {
        items.push(format!(
            "precio estimado alto para su nivel ({})",
            format_eur(c.est_value)
        ));
    }
    if c.est_wage >= 150_000 {
        items.push(format!(
            "salario estimado elevado ({}/semana)",
            format_eur(c.est_wage)
        ));
    }
    if c.contract_until > c.current_year + 4 {
        items.push(format!(
            "contrato largo (hasta {}), difícil de sacar",
            c.contract_until
        ));
    }
    if items.is_empty() {
        return "Sin preocupaciones claras en los datos observados.".to_string();
    }
    items.truncate(4);
    let mut text = items.join("; ");
    if let Some(first) = text.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    text.push('.');
    text
}

/// Euros con separador de miles es-ES: 12.500.000 €.
fn format_eur(amount: i64) -> String {
    let sign = if amount < 0 { "-" } else { "" };
    let digits = amount.unsigned_abs().to_string();
    let mut grouped = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(ch);
    }
    format!("{sign}{grouped} €")
}

/// Valor "justo" de referencia para juzgar la relación calidad/precio a
/// partir de lo observado (no del nivel real, que el ojeador no conoce).
fn fair_value(observed_ovr: i64, observed_pot: i64, age: Option<i64>) -> f64 {
    let eff = observed_ovr as f64 + (observed_pot - observed_ovr).max(0) as f64 * 0.30;
    let base = 260_000.0 * 1.195_f64.powf(eff - 55.0);
    let age_factor = match age.unwrap_or(25) {
        a if a <= 21 => 1.2,
        a if a <= 25 => 1.05,
        a if a <= 28 => 0.95,
        a if a <= 31 => 0.68,
        _ => 0.38,
    };
    (base * age_factor).max(50_000.0)
}

pub fn assess_candidate(
    scout: &ScoutProfile,
    c: &ScoutCandidate,
    squad_avg_ovr: Option<i64>,
    position_need: bool,
    seed: u64,
) -> ScoutAssessment {
    // Semilla mezclada con el jugador: dos candidatos con la misma semilla
    // de asignación no comparten el mismo error.
    let mixed = seed ^ (c.ea_player_id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut rng_ovr = Rng::new(mixed);
    let mut rng_pot = Rng::new(mixed ^ 0xA076_1D64_78BD_642F);
    let observed_ovr = observed(c.ovr, scout.judging_ability, &mut rng_ovr);
    let observed_pot = observed(c.pot, scout.judging_potential, &mut rng_pot).max(observed_ovr);

    let squad_avg = squad_avg_ovr.unwrap_or(75).clamp(40, 99);
    let headroom = (observed_pot - observed_ovr).max(0) as f64;

    // Nivel actual frente a la plantilla: ±25 como máximo.
    let level_score = ((observed_ovr - squad_avg) as f64 * 2.2).clamp(-25.0, 25.0);
    // Margen de mejora observado.
    let potential_score = (headroom * 1.2).min(15.0);
    // Edad: prima la juventud, penaliza la veteranía.
    let age_score = match c.age {
        None => 0.0,
        Some(a) if a <= 20 => 8.0,
        Some(a) if a <= 23 => 6.0,
        Some(a) if a <= 26 => 3.0,
        Some(a) if a <= 29 => 0.0,
        Some(a) if a <= 32 => -5.0,
        Some(_) => -9.0,
    };
    // Relación calidad/precio frente al valor justo de lo observado.
    let value_score = if c.est_value <= 0 {
        10.0 // sin coste de traspaso estimado
    } else {
        let ratio = c.est_value as f64 / fair_value(observed_ovr, observed_pot, c.age);
        (-ratio.ln() * 6.0).clamp(-10.0, 10.0)
    };
    // Contrato que expira pronto = oportunidad; contrato largo = freno.
    let contract_score = if c.contract_until <= 0 {
        0.0 // sin dato de contrato
    } else {
        match c.contract_until - c.current_year {
            y if y <= 0 => 8.0,
            1 => 5.0,
            2 => 2.0,
            3 | 4 => 0.0,
            _ => -2.0,
        }
    };
    let need_score = if position_need { 7.0 } else { 0.0 };

    let raw = 50.0
        + level_score
        + potential_score
        + age_score
        + value_score
        + contract_score
        + need_score;
    let score = (raw.round() as i64).clamp(0, 100);
    let grade = grade_for(score).to_string();
    let recommendation = recommendation_for(score).to_string();

    let strengths = strengths_text(c);
    let concerns = concerns_text(c, observed_ovr, observed_pot, squad_avg, value_score);
    let summary = summary_text(
        c,
        observed_ovr,
        observed_pot,
        squad_avg,
        position_need,
        &recommendation,
    );

    ScoutAssessment {
        score,
        grade,
        recommendation,
        summary,
        strengths,
        concerns,
        observed_ovr,
        observed_pot,
    }
}

fn summary_text(
    c: &ScoutCandidate,
    observed_ovr: i64,
    observed_pot: i64,
    squad_avg: i64,
    position_need: bool,
    recommendation: &str,
) -> String {
    let mut head = format!("{} ({})", c.player_name, c.position);
    if !c.team_name.trim().is_empty() {
        head.push_str(&format!(" del {}", c.team_name));
        if !c.league_name.trim().is_empty() {
            head.push_str(&format!(" ({})", c.league_name));
        }
    } else {
        head.push_str(", sin equipo registrado");
    }
    if let Some(age) = c.age {
        head.push_str(&format!(", {age} años"));
    }

    let vs_squad = match observed_ovr.cmp(&squad_avg) {
        std::cmp::Ordering::Greater => {
            format!("por encima de la media de la plantilla ({squad_avg})")
        }
        std::cmp::Ordering::Less => {
            format!("por debajo de la media de la plantilla ({squad_avg})")
        }
        std::cmp::Ordering::Equal => {
            format!("en la media de la plantilla ({squad_avg})")
        }
    };

    let contract = if c.contract_until > 0 {
        let years = c.contract_until - c.current_year;
        if years <= 1 {
            format!(
                "Contrato hasta {}: expira pronto, posible oportunidad",
                c.contract_until
            )
        } else {
            format!("Contrato hasta {}", c.contract_until)
        }
    } else {
        "Contrato no registrado".to_string()
    };

    let need = if position_need {
        " Cubre una posición que el equipo necesita reforzar."
    } else {
        ""
    };

    format!(
        "{head}. Nivel observado ≈{observed_ovr} OVR con potencial ≈{observed_pot}, \
         {vs_squad}. {contract}; valor estimado {} y salario estimado {}/semana.\
         {need} Recomendación: {}.",
        format_eur(c.est_value),
        format_eur(c.est_wage),
        recommendation.to_lowercase()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate() -> ScoutCandidate {
        ScoutCandidate {
            ea_player_id: 12345,
            player_name: "Jugador Ejemplo".to_string(),
            team_name: "Equipo Ejemplo".to_string(),
            league_name: "Liga Ejemplo".to_string(),
            position: "DC".to_string(),
            age: Some(24),
            ovr: 80,
            pot: 85,
            est_value: 20_000_000,
            est_wage: 60_000,
            contract_until: 2028,
            current_year: 2026,
            attributes: vec![
                ("finishing".to_string(), 86),
                ("dribbling".to_string(), 82),
                ("sprintspeed".to_string(), 88),
                ("vision".to_string(), 70),
                ("defensiveawareness".to_string(), 40),
                ("gkreflexes".to_string(), 20),
            ],
        }
    }

    fn scout(judging: i64) -> ScoutProfile {
        ScoutProfile {
            judging_ability: judging,
            judging_potential: judging,
        }
    }

    #[test]
    fn assessment_is_deterministic_for_same_seed() {
        let c = candidate();
        let a = assess_candidate(&scout(12), &c, Some(76), true, 42);
        let b = assess_candidate(&scout(12), &c, Some(76), true, 42);
        assert_eq!(a.score, b.score);
        assert_eq!(a.observed_ovr, b.observed_ovr);
        assert_eq!(a.observed_pot, b.observed_pot);
        assert_eq!(a.summary, b.summary);
        assert_eq!(a.grade, b.grade);
        assert_eq!(a.recommendation, b.recommendation);
    }

    #[test]
    fn better_scout_has_smaller_mean_observation_error() {
        let c = candidate();
        let mean_error = |judging: i64| -> f64 {
            let n = 2_000u64;
            let total: i64 = (0..n)
                .map(|seed| {
                    let a = assess_candidate(&scout(judging), &c, Some(76), false, seed);
                    (a.observed_ovr - c.ovr).abs() + (a.observed_pot - c.pot).abs()
                })
                .sum();
            total as f64 / n as f64
        };
        let elite = mean_error(20);
        let poor = mean_error(4);
        assert!(
            elite < poor,
            "ojeador 20 error medio {elite} debería ser < ojeador 4 {poor}"
        );
        assert!(elite < 1.0, "ojeador 20 casi no debería fallar: {elite}");
    }

    #[test]
    fn young_prospect_scores_above_similar_veteran() {
        let mut young = candidate();
        young.age = Some(19);
        young.ovr = 74;
        young.pot = 88;
        let mut veteran = candidate();
        veteran.age = Some(34);
        veteran.ovr = 74;
        veteran.pot = 74;
        // Mismo precio/contrato/semilla y ojeador perfecto: solo cambian
        // edad y potencial.
        let y = assess_candidate(&scout(20), &young, Some(75), false, 7);
        let v = assess_candidate(&scout(20), &veteran, Some(75), false, 7);
        assert!(
            y.score > v.score,
            "joven {} debería puntuar más que veterano {}",
            y.score,
            v.score
        );
    }

    #[test]
    fn grade_and_recommendation_are_coherent_with_score() {
        for ovr in (55..=95).step_by(5) {
            let mut c = candidate();
            c.ovr = ovr;
            c.pot = (ovr + 4).min(99);
            let a = assess_candidate(&scout(20), &c, Some(75), false, 3);
            assert!((0..=100).contains(&a.score));
            assert_eq!(a.grade, grade_for(a.score));
            assert_eq!(a.recommendation, recommendation_for(a.score));
            // Monotonía: una nota alta nunca se descarta y viceversa.
            if a.score >= 75 {
                assert_eq!(a.recommendation, "Objetivo prioritario");
                assert!(["A", "B"].contains(&a.grade.as_str()));
            }
            if a.score < 45 {
                assert_eq!(a.recommendation, "Descartar por ahora");
                assert!(["D", "E"].contains(&a.grade.as_str()));
            }
        }
        // Extremos: estrella joven barata y necesaria vs veterano flojo caro.
        let mut star = candidate();
        star.age = Some(21);
        star.ovr = 88;
        star.pot = 93;
        star.est_value = 15_000_000;
        star.contract_until = 2026;
        let a = assess_candidate(&scout(20), &star, Some(75), true, 1);
        assert_eq!(a.grade, "A");
        assert_eq!(a.recommendation, "Objetivo prioritario");

        let mut weak = candidate();
        weak.age = Some(35);
        weak.ovr = 62;
        weak.pot = 62;
        weak.est_value = 30_000_000;
        weak.contract_until = 2031;
        let b = assess_candidate(&scout(20), &weak, Some(75), false, 1);
        assert_eq!(b.grade, "E");
        assert_eq!(b.recommendation, "Descartar por ahora");
    }

    #[test]
    fn observed_values_are_bounded_and_pot_not_below_ovr() {
        for seed in 0..500u64 {
            let mut c = candidate();
            c.ovr = 97;
            c.pot = 97;
            let a = assess_candidate(&scout(1), &c, None, false, seed);
            assert!((40..=99).contains(&a.observed_ovr));
            assert!((40..=99).contains(&a.observed_pot));
            assert!(a.observed_pot >= a.observed_ovr);
        }
    }

    #[test]
    fn strengths_and_concerns_use_spanish_labels_and_relevance() {
        let a = assess_candidate(&scout(20), &candidate(), Some(76), false, 9);
        // Top 3 ≥75 en español, ordenados de mayor a menor.
        assert_eq!(a.strengths, "Velocidad 88, Definición 86, Regate 82");
        // Un DC no debe preocupar por reflejos de portero ni capacidad
        // defensiva; sin otros problemas, no hay preocupaciones claras.
        assert!(
            !a.concerns.contains("Reflejos") && !a.concerns.contains("defensiva"),
            "preocupaciones irrelevantes para un DC: {}",
            a.concerns
        );
        assert!(a.summary.contains("Jugador Ejemplo"));
        assert!(a.summary.contains("≈80 OVR"));
        assert!(a.summary.contains("20.000.000 €"));
    }
}
