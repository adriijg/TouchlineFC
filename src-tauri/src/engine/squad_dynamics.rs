//! Motor Global de OVR Dinámico, Confianza, Moral por Minutos y Rebeldía de Vestuario.
//!
//! Diseñado para evaluar **todos** los futbolistas de la carrera (tu club y todos los clubes IA):
//! 1. **Confianza (`0..100`) y Moral (`0..100`)**: si un jugador acostumbrado a ser titular
//!    pierde protagonismo (`actual_minutes_share << expected_minutes_share`), pierde confianza
//!    y moral en función de su personalidad/resiliencia (`Líder Resiliente`, `Profesional`,
//!    `Ambicioso`, `Temperamental`).
//! 2. **OVR Dinámico Global (`-4..+4`)**:
//!    - Estrellas de 88–95+ OVR con baja producción (ej. delantero de 91 OVR con solo 6 goles
//!      en media o final de temporada) pierden confianza y bajan de media (`-1` a `-3`).
//!    - Jugadores de mitad de tabla que explotan en goles/asistencias/nota suben (`+2` a `+4`)
//!      y quedan marcados como `is_breakout_star` para el mercado de los grandes.
//!    - Veteranos (`34–40+` años) sufren declive natural realista salvo rendimiento élite.
//! 3. **Vestuario Vivo y Rebeldía**: genera peticiones de charla por falta de minutos,
//!    deseos de salir ante proyectos/ofertas superiores y declaraciones en **rebeldía**
//!    cuando la moral y confianza colapsan sin respuesta del mánager.

use serde::{Deserialize, Serialize};

/// Arquetipo de personalidad del futbolista (determinista por jugador y edad/compostura).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerPersonality {
    /// Aguanta suplencias puntuales y malas rachas con mínima caída de nivel.
    ResilientLeader,
    /// Estable y cumplidor; requiere pérdida prolongada de puesto para quejarse.
    Professional,
    /// Quiere jugarlo todo y dar el salto a clubes mayores si destaca o no juega.
    Ambitious,
    /// Muy sensible a la confianza: vuela cuando es indiscutible, se hunde o rebela si lo sientan.
    Temperamental,
}

impl PlayerPersonality {
    pub fn label_es(self) -> &'static str {
        match self {
            Self::ResilientLeader => "Líder resiliente",
            Self::Professional => "Profesional",
            Self::Ambitious => "Ambicioso",
            Self::Temperamental => "Temperamental",
        }
    }

    /// Factor de amortiguación ante pérdida de minutos/mala racha (`< 1.0` = resiste mejor).
    pub fn drop_sensitivity(self) -> f64 {
        match self {
            Self::ResilientLeader => 0.50,
            Self::Professional => 0.78,
            Self::Ambitious => 1.12,
            Self::Temperamental => 1.35,
        }
    }
}

/// Determina la personalidad del jugador de forma determinista y coherente con compostura/edad.
pub fn derive_personality(ea_player_id: i64, age: i64, composure: Option<i64>) -> PlayerPersonality {
    let comp = composure.unwrap_or(70);
    let hash = (ea_player_id.unsigned_abs().wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) % 100;
    if comp >= 84 && age >= 26 && hash < 55 {
        PlayerPersonality::ResilientLeader
    } else if comp < 65 && hash < 45 {
        PlayerPersonality::Temperamental
    } else if age <= 26 && hash >= 50 {
        PlayerPersonality::Ambitious
    } else if hash < 22 {
        PlayerPersonality::Temperamental
    } else if hash < 42 && age >= 27 {
        PlayerPersonality::ResilientLeader
    } else {
        PlayerPersonality::Professional
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlobalDynamicOvrInput {
    pub ea_player_id: i64,
    pub player_name: String,
    pub ea_team_id: i64,
    pub team_name: String,
    pub team_ovr: i64,
    /// Partidos disputados por su club hasta la fecha en la temporada (`8..=55`).
    pub team_matches_played: i64,
    pub position: String,
    pub age: i64,
    pub ovr: i64,
    pub pot: i64,
    pub current_morale: i64,
    pub current_confidence: i64,
    /// Rol de contrato en EA (`1` = Crucial, `2` = Importante, `3` = Rotación, `4` = Esporádico, `5` = Promesa, `0` = auto).
    #[serde(default)]
    pub squad_role: i64,
    #[serde(default)]
    pub composure: Option<i64>,
    /// Minutos de la temporada anterior si constan (detecta titulares indiscutibles desplazados).
    #[serde(default)]
    pub prev_season_minutes: Option<i64>,
    pub apps: i64,
    pub minutes: i64,
    pub goals: i64,
    pub assists: i64,
    pub clean_sheets: i64,
    pub avg_rating: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlobalDynamicOvrOutput {
    pub ea_player_id: i64,
    pub player_name: String,
    pub ea_team_id: i64,
    pub team_name: String,
    pub personality: PlayerPersonality,
    pub personality_label: String,
    pub old_ovr: i64,
    pub new_ovr: i64,
    pub ovr_delta: i64,
    pub new_pot: i64,
    pub new_confidence: i64,
    pub new_morale: i64,
    pub is_breakout_star: bool,
    pub lost_starter_spot: bool,
    pub reason: String,
}

fn is_attacker(pos: &str) -> bool {
    matches!(pos, "DC" | "SD" | "ED" | "EI")
}

fn is_creative_mid(pos: &str) -> bool {
    matches!(pos, "MCO" | "MD" | "MI" | "MC")
}

fn is_defensive_or_gk(pos: &str) -> bool {
    matches!(pos, "POR" | "DFC" | "LD" | "LI" | "CAD" | "CAI" | "MCD")
}

/// Cuota esperada de minutos (`0.05..0.92`) según estatus en la plantilla, rol y año previo.
pub fn expected_minutes_share(inp: &GlobalDynamicOvrInput) -> f64 {
    let ovr_gap = (inp.ovr - inp.team_ovr) as f64;
    let by_ovr = (0.58 + ovr_gap * 0.055).clamp(0.10, 0.90);
    let by_role = match inp.squad_role {
        1 => 0.84, // Crucial
        2 => 0.70, // Importante
        3 => 0.46, // Rotación
        4 => 0.22, // Esporádico
        5 => 0.25, // Promesa
        _ => by_ovr,
    };
    let prev_share = inp
        .prev_season_minutes
        .filter(|m| *m > 0)
        .map(|m| (m as f64 / 3200.0).clamp(0.15, 0.92))
        .unwrap_or(by_ovr);
    // Si venía de jugarlo todo la temporada pasada o tiene rol Crucial/OVR superior, espera seguir jugando.
    (by_ovr * 0.45 + by_role * 0.30 + prev_share * 0.25).clamp(0.10, 0.90)
}

/// Evalúa OVR dinámico, confianza y moral de un futbolista de cualquier club del juego.
pub fn evaluate_global_dynamic_ovr(inp: &GlobalDynamicOvrInput) -> GlobalDynamicOvrOutput {
    let ovr = inp.ovr.clamp(45, 97);
    let pot = inp.pot.clamp(ovr.min(96), 96);
    let personality = derive_personality(inp.ea_player_id, inp.age, inp.composure);
    let sens = personality.drop_sensitivity();
    let team_mp = inp.team_matches_played.max(1);
    let max_possible_mins = (team_mp * 90).max(90) as f64;
    let actual_share = (inp.minutes.max(0) as f64 / max_possible_mins).clamp(0.0, 1.0);
    let exp_share = expected_minutes_share(inp);

    let rating = if inp.avg_rating > 10.0 {
        inp.avg_rating / 10.0
    } else {
        inp.avg_rating
    };

    let mut reasons: Vec<String> = Vec::new();

    // 1. Pérdida de puesto de titular -> golpe directo a confianza y moral
    let lost_starter_spot = team_mp >= 8 && exp_share >= 0.62 && actual_share < exp_share * 0.52;
    let playtime_ratio = if exp_share > 0.05 {
        (actual_share / exp_share).clamp(0.0, 1.6)
    } else {
        1.0
    };

    // 2. Producción real vs expectativa para su OVR y posición
    let nineties = (inp.minutes.max(0) as f64 / 90.0).max(0.0);
    let goals_p90 = if nineties >= 3.0 { inp.goals.max(0) as f64 / nineties } else { 0.0 };
    let ga_p90 = if nineties >= 3.0 {
        (inp.goals.max(0) + inp.assists.max(0)) as f64 / nineties
    } else {
        0.0
    };

    let expected_ga_p90 = if matches!(inp.position.as_str(), "DC" | "SD") {
        (0.38 + (ovr as f64 - 75.0) * 0.022).clamp(0.22, 0.92)
    } else if is_attacker(&inp.position) {
        (0.32 + (ovr as f64 - 75.0) * 0.018).clamp(0.18, 0.78)
    } else if is_creative_mid(&inp.position) {
        (0.20 + (ovr as f64 - 75.0) * 0.013).clamp(0.10, 0.55)
    } else {
        0.06
    };

    let mut prod_score: f64 = 0.0;
    if nineties >= 5.0 && !is_defensive_or_gk(&inp.position) {
        let diff = ga_p90 - expected_ga_p90;
        prod_score = (diff * 2.6).clamp(-2.4, 2.8);
        // Caso explícito: estrella ofensiva (88+ OVR) con sequía goleadora severa
        if ovr >= 88
            && matches!(inp.position.as_str(), "DC" | "SD")
            && nineties >= 14.0
            && goals_p90 < 0.34
        {
            prod_score = prod_score.min(-1.65);
            reasons.push(format!(
                "sequía goleadora para un {} OVR ({} goles en {} PJ)",
                ovr, inp.goals, inp.apps
            ));
        } else if prod_score >= 1.1 {
            reasons.push(format!(
                "explosión ofensiva ({} G + {} A, {:.2}/90)",
                inp.goals, inp.assists, ga_p90
            ));
        } else if prod_score <= -0.9 {
            reasons.push(format!(
                "producción baja ({:.2} G+A/90 vs {:.2} esperados)",
                ga_p90, expected_ga_p90
            ));
        }
    } else if nineties >= 5.0 && is_defensive_or_gk(&inp.position) {
        let cs_rate = inp.clean_sheets.max(0) as f64 / nineties;
        let exp_cs = (0.26 + (ovr as f64 - 75.0) * 0.008).clamp(0.18, 0.45);
        prod_score = ((cs_rate - exp_cs) * 2.4).clamp(-1.2, 1.4);
    }

    // 3. Nota media vs expectativa por OVR
    let expected_rating = 6.62 + (ovr as f64 - 72.0) * 0.035;
    let rating_score = if rating > 4.0 && nineties >= 4.0 {
        ((rating - expected_rating) * 2.0).clamp(-1.8, 1.8)
    } else {
        0.0
    };
    if rating_score <= -0.75 {
        reasons.push(format!("nota {:.2} por debajo de su nivel ({:.2})", rating, expected_rating));
    } else if rating_score >= 0.75 {
        reasons.push(format!("rendimiento sobresaliente (nota {:.2})", rating));
    }

    // 4. Actualizar Confianza (0..100) y Moral (0..100)
    let mut conf_delta = 0.0;
    if lost_starter_spot {
        conf_delta -= 22.0 * sens;
        reasons.push(format!(
            "perdió el puesto ({:.0}% min vs {:.0}% esperado · {})",
            actual_share * 100.0,
            exp_share * 100.0,
            personality.label_es()
        ));
    } else if playtime_ratio >= 0.95 && team_mp >= 6 {
        conf_delta += 7.0;
    } else if playtime_ratio < 0.65 && team_mp >= 8 {
        conf_delta -= 11.0 * sens;
    }

    conf_delta += prod_score * 8.5 + rating_score * 6.5;
    if conf_delta < 0.0 {
        // Los líderes resilientes amortiguan parte de la pérdida de confianza
        conf_delta *= sens.clamp(0.50, 1.35);
    }

    let new_confidence = ((inp.current_confidence as f64) * 0.55 + 65.0 * 0.45 + conf_delta)
        .round()
        .clamp(10.0, 99.0) as i64;

    let morale_shift = if lost_starter_spot {
        (-16.0 * sens).round() as i64
    } else if new_confidence >= 82 {
        8
    } else if new_confidence <= 38 {
        (-10.0 * sens).round() as i64
    } else {
        0
    };
    let new_morale = (inp.current_morale + morale_shift).clamp(8, 99);

    // 5. Declive / progresión por edad gradual (evita caídas masivas en una sola pasada)
    let age_score = if inp.age <= 21 && nineties >= 8.0 {
        0.75 * (nineties / 20.0).clamp(0.35, 1.0)
    } else if inp.age <= 24 && nineties >= 8.0 {
        0.40 * (nineties / 20.0).clamp(0.35, 1.0)
    } else if inp.age >= 38 {
        let d = if rating >= 7.50 && nineties >= 18.0 { -1.0 } else { -2.0 };
        reasons.push(format!("declive físico veterano ({} años)", inp.age));
        d
    } else if inp.age >= 35 {
        let d = if rating >= 7.40 && nineties >= 16.0 { -0.4 } else { -1.2 };
        reasons.push(format!("declive veterano ({} años)", inp.age));
        d
    } else if inp.age >= 32 {
        if rating >= 7.25 && nineties >= 14.0 { 0.0 } else { -0.45 }
    } else {
        0.0
    };

    // 6. Impacto gradual de la confianza en el OVR efectivo
    let conf_ovr_bonus = if new_confidence <= 32 {
        -0.55 * sens.clamp(0.55, 1.25)
    } else if new_confidence >= 88 && prod_score > 0.7 {
        0.45
    } else {
        0.0
    };

    let mut raw_delta =
        prod_score * 0.45 + rating_score * 0.35 + age_score * 0.90 + conf_ovr_bonus;
    if lost_starter_spot && inp.minutes < 360 {
        raw_delta -= 0.45 * sens;
    }

    // Freno en 90+ para subidas, pero permite bajadas reales si una estrella fracasa
    if ovr >= 90 && raw_delta > 0.0 {
        raw_delta *= 0.35;
    } else if ovr >= 86 && raw_delta > 0.0 {
        raw_delta *= 0.60;
    }

    // Evolución gradual: zona muerta (<0.70 no cambia) y tope realista de -2..=+2 por pasada.
    let ovr_delta = if raw_delta.abs() < 0.70 {
        0
    } else {
        raw_delta.round().clamp(-2.0, 2.0) as i64
    };
    let new_ovr = (ovr + ovr_delta).clamp(45, 97);

    // Estrella emergente de mitad de tabla / club modesto
    let is_breakout_star = inp.team_ovr <= 80
        && inp.age <= 27
        && new_ovr >= 76
        && (ovr_delta >= 2 || (prod_score >= 1.25 && inp.goals + inp.assists >= 12));
    if is_breakout_star {
        reasons.push("objetivo prioritario de grandes clubes".to_string());
    }

    let new_pot = if is_breakout_star {
        pot.max((new_ovr + 2).min(95))
    } else {
        pot.max(new_ovr.min(96))
    };

    if reasons.is_empty() {
        reasons.push("rendimiento acorde a su rol y media".to_string());
    }

    GlobalDynamicOvrOutput {
        ea_player_id: inp.ea_player_id,
        player_name: inp.player_name.clone(),
        ea_team_id: inp.ea_team_id,
        team_name: inp.team_name.clone(),
        personality,
        personality_label: personality.label_es().to_string(),
        old_ovr: ovr,
        new_ovr,
        ovr_delta: new_ovr - ovr,
        new_pot,
        new_confidence,
        new_morale,
        is_breakout_star,
        lost_starter_spot,
        reason: reasons.join(" · "),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnrestKind {
    /// Pide hablar con el entrenador por pérdida de puesto / falta de minutos.
    TalkRequest,
    /// Quiere salir porque le tientan clubes de mayor escalón o mejor contrato.
    ExitTemptation,
    /// Declarado en rebeldía: exige traspaso inmediato, se niega a renovar y daña el vestuario.
    Rebellion,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SquadUnrestAlert {
    pub ea_player_id: i64,
    pub player_name: String,
    pub ovr: i64,
    pub kind: UnrestKind,
    pub headline: String,
    pub body: String,
    pub squad_morale_penalty: i64,
    pub demands_transfer: bool,
}

/// Evalúa conflictos de vestuario en la plantilla del mánager tras calcular la dinámica de minutos/confianza.
pub fn evaluate_squad_unrest(
    evaluations: &[GlobalDynamicOvrOutput],
    inputs: &[GlobalDynamicOvrInput],
    interested_giant_club: Option<&str>,
) -> Vec<SquadUnrestAlert> {
    let mut alerts = Vec::new();
    for (ev, inp) in evaluations.iter().zip(inputs.iter()) {
        // 1. Rebeldía abierta: moral crítica (< 30) + confianza hundida (< 36) en jugador con peso
        if ev.new_morale < 30 && ev.new_confidence < 38 && (ev.lost_starter_spot || inp.ovr >= inp.team_ovr - 1) {
            alerts.push(SquadUnrestAlert {
                ea_player_id: ev.ea_player_id,
                player_name: ev.player_name.clone(),
                ovr: ev.new_ovr,
                kind: UnrestKind::Rebellion,
                headline: format!("{} se declara en rebeldía y exige salir", ev.player_name),
                body: format!(
                    "{} ({}, {} OVR) considera rota su etapa en el club tras quedarse sin protagonismo (moral {}/100, confianza {}/100). Ha pedido a su agente forzar su traspaso en la próxima ventana y se niega a negociar renovación.",
                    ev.player_name, ev.personality_label, ev.new_ovr, ev.new_morale, ev.new_confidence
                ),
                squad_morale_penalty: -2,
                demands_transfer: true,
            });
            continue;
        }

        // 2. Tentado por salto a gigante europeo (ambicioso o estrella emergente en club no-coloso)
        if (ev.is_breakout_star || (ev.personality == PlayerPersonality::Ambitious && ev.new_ovr >= inp.team_ovr + 3))
            && inp.team_ovr <= 83
            && ev.new_morale < 78
        {
            let suitor = interested_giant_club.unwrap_or("un gigante de Champions League");
            alerts.push(SquadUnrestAlert {
                ea_player_id: ev.ea_player_id,
                player_name: ev.player_name.clone(),
                ovr: ev.new_ovr,
                kind: UnrestKind::ExitTemptation,
                headline: format!("{} pide escuchar ofertas para dar un salto en su carrera", ev.player_name),
                body: format!(
                    "El entorno de {} ({} OVR) transmite que el interés de {} es muy atractivo para su futuro y pide que el club no bloquee una oferta justa.",
                    ev.player_name, ev.new_ovr, suitor
                ),
                squad_morale_penalty: 0,
                demands_transfer: false,
            });
            continue;
        }

        // 3. Petición urgente de charla por pérdida de titularidad
        if ev.lost_starter_spot && ev.new_confidence <= 52 {
            alerts.push(SquadUnrestAlert {
                ea_player_id: ev.ea_player_id,
                player_name: ev.player_name.clone(),
                ovr: ev.new_ovr,
                kind: UnrestKind::TalkRequest,
                headline: format!("{} pide una reunión urgente por sus minutos", ev.player_name),
                body: format!(
                    "{} ({}) estaba acostumbrado a ser titular y ha visto caer su confianza a {}/100. Quiere saber si sigue entrando en tus planes antes de plantearse salir.",
                    ev.player_name, ev.personality_label, ev.new_confidence
                ),
                squad_morale_penalty: 0,
                demands_transfer: false,
            });
        }
    }
    alerts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_input() -> GlobalDynamicOvrInput {
        GlobalDynamicOvrInput {
            ea_player_id: 1001,
            player_name: "Jugador Test".to_string(),
            ea_team_id: 450,
            team_name: "RC Celta".to_string(),
            team_ovr: 78,
            team_matches_played: 26,
            position: "DC".to_string(),
            age: 26,
            ovr: 91,
            pot: 92,
            current_morale: 72,
            current_confidence: 70,
            squad_role: 1,
            composure: Some(78),
            prev_season_minutes: Some(2900),
            apps: 24,
            minutes: 2100,
            goals: 6,
            assists: 1,
            clean_sheets: 0,
            avg_rating: 6.45,
        }
    }

    #[test]
    fn superstar_striker_with_only_six_goals_drops_ovr_and_confidence() {
        let inp = base_input();
        let out = evaluate_global_dynamic_ovr(&inp);
        assert!(
            out.new_ovr < inp.ovr,
            "Un DC de 91 OVR con 6 goles en 24 PJ debe bajar su OVR dinámico: {:?}",
            out
        );
        assert!(out.new_confidence < inp.current_confidence);
    }

    #[test]
    fn midtable_breakout_scorer_rises_ovr_and_flags_market_target() {
        let mut inp = base_input();
        inp.ea_player_id = 2002;
        inp.ovr = 77;
        inp.pot = 80;
        inp.age = 22;
        inp.goals = 19;
        inp.assists = 5;
        inp.avg_rating = 7.62;
        let out = evaluate_global_dynamic_ovr(&inp);
        assert!(out.ovr_delta >= 2, "Debe subir al menos +2 OVR: {:?}", out);
        assert!(out.is_breakout_star);
        assert!(out.new_confidence >= 80);
    }

    #[test]
    fn sidelined_starter_loses_confidence_and_triggers_talk_or_rebellion() {
        let mut inp = base_input();
        inp.ea_player_id = 3003;
        inp.ovr = 84;
        inp.team_ovr = 82;
        inp.composure = Some(58); // Temperamental
        inp.prev_season_minutes = Some(3050);
        inp.team_matches_played = 20;
        inp.apps = 4;
        inp.minutes = 210;
        inp.goals = 0;
        inp.current_morale = 34;
        inp.current_confidence = 40;

        let out = evaluate_global_dynamic_ovr(&inp);
        assert!(out.lost_starter_spot);
        assert!(out.new_morale < 30);

        let alerts = evaluate_squad_unrest(&[out], &[inp], None);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].kind, UnrestKind::Rebellion);
        assert!(alerts[0].demands_transfer);
    }

    #[test]
    fn resilient_leader_loses_less_confidence_than_temperamental_when_benched() {
        let mut leader = base_input();
        leader.ea_player_id = 10; // con composure 90 y edad 30 -> ResilientLeader
        leader.age = 30;
        leader.ovr = 83;
        leader.team_ovr = 82;
        leader.composure = Some(92);
        leader.minutes = 350;
        leader.apps = 6;
        leader.goals = 1;

        let mut temp = leader.clone();
        temp.ea_player_id = 11;
        temp.age = 23;
        temp.composure = Some(55);

        let out_leader = evaluate_global_dynamic_ovr(&leader);
        let out_temp = evaluate_global_dynamic_ovr(&temp);
        assert!(out_leader.new_confidence > out_temp.new_confidence);
    }

    #[test]
    fn forty_year_old_starter_at_top_club_declines_sharply() {
        let mut vet = base_input();
        vet.age = 40;
        vet.ovr = 88;
        vet.team_ovr = 86;
        vet.goals = 7;
        vet.avg_rating = 6.85;
        let out = evaluate_global_dynamic_ovr(&vet);
        assert!(out.ovr_delta <= -2, "Un jugador de 40 años debe caer al menos -2 OVR: {:?}", out);
    }
}
