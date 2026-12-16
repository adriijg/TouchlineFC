//! Motor puro de "hablar con el jugador".
//! Antes: delta fijo por tipo, respuesta enlatada, anti-spam solo mismo
//! tipo/día y el delta no se aplicaba a ningún estado. Ahora el desenlace
//! depende del contexto real (forma/nota, minutos 14d, rol, lesión,
//! transferible, promesa activa, contrato, moral) y el delta se consume en
//! la moral efectiva Touchline (decaimiento vida media ~14 días, ±15).
//! No se escribe moral al juego (sin validar en EA FC 25).

use serde::Serialize;

use crate::bridge::LiveSquadPlayer;
use crate::engine::rng::Rng;

#[derive(Debug, Clone, Default)]
pub struct TalkContext {
    pub player_name: String,
    /// Nota media reciente (últimos partidos con nota) o de temporada.
    pub recent_rating: Option<f64>,
    pub recent_goals: i64,
    pub minutes_14d: i64,
    pub apps: i64,
    pub squad_role: Option<i64>,
    pub morale: Option<f64>, // 0-100 normalizada
    pub yellow_cards: i64,
    pub red_cards: i64,
    pub transfer_listed: bool,
    pub loan_listed: bool,
    pub contract_until: Option<i64>,
    pub current_year: i64,
    pub injured_severe: bool,
    pub injured_any: bool,
    pub has_active_promise: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TalkOutcome {
    pub outcome: String, // "positive" | "neutral" | "negative" | "blocked"
    pub morale_delta: i64,
    pub reply: String,
    pub context_note: String,
    /// Objetivo de minutos si la charla crea promesa (escalado por rol).
    pub promise_target_minutes: Option<i64>,
    pub blocked_reason: Option<String>,
}

pub fn normalize_morale(raw: Option<i64>) -> Option<f64> {
    raw.map(|v| {
        let s = if v <= 5 { (v * 20) as f64 } else { v as f64 };
        s.clamp(0.0, 100.0)
    })
}

pub fn context_from_player(
    p: &LiveSquadPlayer,
    current_year: i64,
    injured_severe: bool,
    injured_any: bool,
    has_active_promise: bool,
) -> TalkContext {
    // Nota/goles recientes desde match_minutes (últimos 5 con nota).
    let mut entries: Vec<_> = p.match_minutes.iter().collect();
    entries.sort_by_key(|m| std::cmp::Reverse(m.date_int));
    let rated: Vec<f64> = entries
        .iter()
        .filter_map(|m| m.rating)
        .map(|r| if r > 10.0 { r / 10.0 } else { r })
        .filter(|r| *r > 0.0)
        .take(5)
        .collect();
    let recent_rating = if rated.is_empty() {
        p.avg_rating.map(|r| if r > 10.0 { r / 10.0 } else { r }).filter(|r| *r > 0.0)
    } else {
        Some(rated.iter().sum::<f64>() / rated.len() as f64)
    };
    TalkContext {
        player_name: p.name.clone().unwrap_or_else(|| format!("Jugador #{}", p.playerid)),
        recent_rating,
        recent_goals: p.goals.unwrap_or(0),
        minutes_14d: p.recent_minutes_14d.unwrap_or(0).max(0),
        apps: p.apps.unwrap_or(0).max(0),
        squad_role: p.squad_role,
        morale: normalize_morale(p.morale.as_ref().and_then(|m| m.morale)),
        yellow_cards: p.yellow_cards.unwrap_or(0),
        red_cards: p.red_cards.unwrap_or(0),
        transfer_listed: p.transfer_listed,
        loan_listed: p.loan_listed,
        contract_until: p.contract_until,
        current_year,
        injured_severe,
        injured_any,
        has_active_promise,
    }
}

/// Objetivo de promesa de minutos en 30 días según rol (crucial/importante/
/// rotación/esporádico-promesa).
pub fn promise_target_for_role(role: Option<i64>) -> i64 {
    match role {
        Some(0) | Some(1) => 270,
        Some(2) => 180,
        Some(3) => 120,
        _ => 60,
    }
}

fn pick<'a>(rng: &mut Rng, variants: &[&'a str]) -> &'a str {
    variants[(rng.below(variants.len() as i64) as usize).min(variants.len() - 1)]
}

fn blocked(reason: &str, note: String) -> TalkOutcome {
    TalkOutcome {
        outcome: "blocked".to_string(),
        morale_delta: 0,
        reply: String::new(),
        context_note: note,
        promise_target_minutes: None,
        blocked_reason: Some(reason.to_string()),
    }
}

/// Evalúa una charla. `prior_talks_30d` = charlas previas con el jugador en
/// 30 días (rendimientos decrecientes). Determinista con `seed`.
pub fn evaluate_talk(ctx: &TalkContext, talk_type: &str, prior_talks_30d: i64, seed: u64) -> TalkOutcome {
    let mut rng = Rng::new(seed);
    let rating = ctx.recent_rating;
    let playing = ctx.minutes_14d >= 90 || ctx.apps >= 3;
    let morale = ctx.morale.unwrap_or(65.0);

    let (outcome, base_delta, reply, note, promise_target): (&str, i64, String, String, Option<i64>) =
        match talk_type {
            "praise" => {
                if rating.map(|r| r >= 7.0).unwrap_or(false) || ctx.recent_goals >= 5 {
                    let dato = rating
                        .map(|r| format!("tu nota media reciente de {r:.2}"))
                        .unwrap_or_else(|| format!("tus {} goles esta temporada", ctx.recent_goals));
                    (
                        "positive",
                        8,
                        pick(&mut rng, &[
                            "Se agradece el reconocimiento, míster. Seguiré trabajando igual.",
                            "Gracias, míster. Saber que valoras mi rendimiento me da confianza.",
                            "Me alegra que lo veas así. Quiero mantener este nivel.",
                        ])
                        .to_string(),
                        format!("Felicitación respaldada por {dato}."),
                        None,
                    )
                } else if !playing {
                    (
                        "negative",
                        -3,
                        pick(&mut rng, &[
                            "¿Felicitarme? Apenas he jugado últimamente, míster. Necesito minutos, no palabras.",
                            "Suena a cumplido vacío si luego no cuento en el once.",
                            "Agradezco la intención, pero lo que necesito es jugar.",
                        ])
                        .to_string(),
                        format!("Solo {}' en los últimos 14 días: la felicitación suena vacía.", ctx.minutes_14d),
                        None,
                    )
                } else {
                    (
                        "neutral",
                        2,
                        pick(&mut rng, &[
                            "Gracias, míster. Sé que puedo dar más.",
                            "Se agradece. A seguir trabajando.",
                            "Vale, míster. Intentaré subir el nivel.",
                        ])
                        .to_string(),
                        "Rendimiento correcto sin brillar: efecto leve.".to_string(),
                        None,
                    )
                }
            }
            "warn" => {
                let low_form = rating.map(|r| r < 6.5).unwrap_or(false);
                let cards = ctx.yellow_cards >= 4 || ctx.red_cards >= 1;
                if morale < 35.0 {
                    (
                        "negative",
                        -6,
                        pick(&mut rng, &[
                            "Ya estoy bastante tocado anímicamente, míster. Esto no ayuda.",
                            "Si no confías en mí, dímelo claro y busco salida.",
                            "Advertirme ahora solo empeora las cosas.",
                        ])
                        .to_string(),
                        format!("Moral por los suelos ({morale:.0}%): la advertencia rebota."),
                        None,
                    )
                } else if rating.map(|r| r >= 7.2).unwrap_or(false) && !cards {
                    (
                        "negative",
                        -4,
                        pick(&mut rng, &[
                            "¿Advertirme con el nivel que estoy dando? No lo entiendo, míster.",
                            "Creo que mi rendimiento habla por mí. Esto me deja frío.",
                            "Si rindo así y aun así me adviertes, algo no encaja.",
                        ])
                        .to_string(),
                        format!("Está rindiendo (nota {:.2}): la advertencia es injusta.", rating.unwrap_or(0.0)),
                        None,
                    )
                } else if low_form || cards {
                    let dato = if cards {
                        format!("tus {} amarillas", ctx.yellow_cards)
                    } else {
                        format!("tu nota reciente de {:.2}", rating.unwrap_or(0.0))
                    };
                    (
                        "positive",
                        4,
                        pick(&mut rng, &[
                            "Entendido, míster. Subiré el nivel en los entrenamientos.",
                            "Tienes razón, tengo que dar más. Me pongo a ello.",
                            "Vale. Sé que no estoy a mi nivel; lo corrijo.",
                        ])
                        .to_string(),
                        format!("Advertencia justificada por {dato}."),
                        None,
                    )
                } else {
                    (
                        "neutral",
                        0,
                        pick(&mut rng, &[
                            "Entendido, míster.",
                            "Vale, tomo nota.",
                            "De acuerdo, a trabajar.",
                        ])
                        .to_string(),
                        "Sin motivo claro ni injusticia evidente.".to_string(),
                        None,
                    )
                }
            }
            "motivate" => {
                if ctx.injured_any {
                    (
                        "positive",
                        5,
                        pick(&mut rng, &[
                            "Gracias por estar pendiente, míster. Volveré más fuerte.",
                            "Se agradece el apoyo durante la baja. Cuento los días para volver.",
                            "Eso me ayuda a llevar la recuperación. Gracias.",
                        ])
                        .to_string(),
                        "Apoyo durante la lesión: bien recibido.".to_string(),
                        None,
                    )
                } else if morale < 45.0 {
                    (
                        "positive",
                        7,
                        pick(&mut rng, &[
                            "Gracias, míster. Necesitaba escuchar eso.",
                            "Me viene bien tu confianza ahora mismo. A responder en el campo.",
                            "Vale, míster. Salgo con otra actitud.",
                        ])
                        .to_string(),
                        format!("Moral baja ({morale:.0}%): la motivación cala."),
                        None,
                    )
                } else if morale > 85.0 {
                    (
                        "neutral",
                        1,
                        pick(&mut rng, &[
                            "Estoy bien, míster, no te preocupes por mí.",
                            "Confianza a tope. A seguir así.",
                            "Gracias, pero ya estoy enchufado.",
                        ])
                        .to_string(),
                        format!("Moral ya alta ({morale:.0}%): poco margen de mejora."),
                        None,
                    )
                } else {
                    (
                        "positive",
                        4,
                        pick(&mut rng, &[
                            "Gracias, míster. Salgo con más confianza.",
                            "Entendido. Quiero responder en el campo.",
                            "Vale, míster. A por el próximo partido.",
                        ])
                        .to_string(),
                        format!("Moral media ({morale:.0}%): buen momento para motivar."),
                        None,
                    )
                }
            }
            "promise_minutes" => {
                if ctx.has_active_promise {
                    return blocked(
                        "Ya tiene una promesa de minutos activa; cúmplela antes de prometer otra.",
                        "Promesa activa en curso.".to_string(),
                    );
                }
                if ctx.injured_severe {
                    return blocked(
                        "Está de baja grave: no puedes prometerle minutos ahora.",
                        "Lesión grave activa.".to_string(),
                    );
                }
                let target = promise_target_for_role(ctx.squad_role);
                if playing && ctx.minutes_14d >= 240 {
                    (
                        "neutral",
                        2,
                        pick(&mut rng, &[
                            "Ya estoy jugando, míster, pero se agradece la confianza.",
                            "Vale, aunque últimamente ya cuento bastante.",
                            "De acuerdo. A mantener el sitio.",
                        ])
                        .to_string(),
                        format!("Ya suma {}' en 14 días; promesa de {target}' en 30 días.", ctx.minutes_14d),
                        Some(target),
                    )
                } else {
                    (
                        "positive",
                        6,
                        pick(&mut rng, &[
                            "Confío en tu palabra, míster. Espero mi oportunidad.",
                            "Eso es lo que necesitaba oír. Estaré listo.",
                            "Perfecto. Cuando me des minutos, responderé.",
                        ])
                        .to_string(),
                        format!("Promesa de {target}' en 30 días según su rol; solo {}' en los últimos 14.", ctx.minutes_14d),
                        Some(target),
                    )
                }
            }
            "discuss_exit" => {
                let expiring = ctx.contract_until.map(|c| c <= ctx.current_year + 1).unwrap_or(false);
                if ctx.transfer_listed || ctx.loan_listed {
                    (
                        "positive",
                        3,
                        pick(&mut rng, &[
                            "Agradezco la sinceridad. Si llega una oferta buena para todos, la valoraremos.",
                            "Vale, míster. Mejor hablarlo claro que estar en el limbo.",
                            "Entendido. Mi agente estará atento a opciones.",
                        ])
                        .to_string(),
                        "Ya está en lista de salida: la conversación ordena su futuro.".to_string(),
                        None,
                    )
                } else if !playing || expiring {
                    (
                        "neutral",
                        0,
                        pick(&mut rng, &[
                            "No es lo que esperaba oír, pero prefiero saberlo.",
                            "Si no voy a contar, mejor buscar una salida. Hablemos de opciones.",
                            "Vale... Lo pensaré con mi agente.",
                        ])
                        .to_string(),
                        if expiring {
                            "Contrato por expirar: salida plausible.".to_string()
                        } else {
                            format!("Pocos minutos ({}' en 14 días): entiende la conversación.", ctx.minutes_14d)
                        },
                        None,
                    )
                } else {
                    (
                        "negative",
                        -7,
                        pick(&mut rng, &[
                            "¿Salida? Estoy jugando y rindiendo, míster. Esto me deja tocado.",
                            "No entiendo que me empujes fuera contando como cuento.",
                            "Si el club no me quiere, que lo diga claro. Me duele.",
                        ])
                        .to_string(),
                        "Titular sin estar transferible: la charla de salida daña la confianza.".to_string(),
                        None,
                    )
                }
            }
            _ => {
                return blocked("Tipo de charla no válido.", String::new());
            }
        };

    // Rendimientos decrecientes: repetir charlas en 30 días diluye el efecto.
    let factor = match prior_talks_30d {
        i64::MIN..=0 => 1.0,
        1 => 0.7,
        2 => 0.45,
        _ => 0.25,
    };
    let delta = (base_delta as f64 * factor).round() as i64;
    TalkOutcome {
        outcome: outcome.to_string(),
        morale_delta: delta,
        reply,
        context_note: note,
        promise_target_minutes: promise_target,
        blocked_reason: None,
    }
}

/// Enfriamiento: cualquier charla bloquea 7 días in-game; el mismo tipo, 14.
/// Devuelve Some(motivo) si está en enfriamiento.
pub fn cooldown_block(last_any_days_ago: Option<i64>, last_same_type_days_ago: Option<i64>) -> Option<String> {
    if let Some(d) = last_same_type_days_ago {
        if (0..14).contains(&d) {
            return Some(format!(
                "Ya tuviste esta misma charla hace {d} día(s); espera {} más para repetirla.",
                14 - d
            ));
        }
    }
    if let Some(d) = last_any_days_ago {
        if (0..7).contains(&d) {
            return Some(format!(
                "Ya hablaste con él hace {d} día(s); dale {} día(s) antes de otra charla.",
                7 - d
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> TalkContext {
        TalkContext {
            player_name: "Test".into(),
            current_year: 2025,
            contract_until: Some(2028),
            morale: Some(65.0),
            ..Default::default()
        }
    }

    #[test]
    fn praise_depends_on_form_and_minutes() {
        let mut c = ctx();
        c.recent_rating = Some(7.6);
        c.minutes_14d = 180;
        assert_eq!(evaluate_talk(&c, "praise", 0, 1).morale_delta, 8);
        let mut bench = ctx();
        bench.minutes_14d = 0;
        bench.apps = 0;
        assert!(evaluate_talk(&bench, "praise", 0, 1).morale_delta < 0);
    }

    #[test]
    fn warn_works_when_low_form_backfires_when_flying_or_low_morale() {
        let mut low = ctx();
        low.recent_rating = Some(6.1);
        low.minutes_14d = 180;
        assert!(evaluate_talk(&low, "warn", 0, 2).morale_delta > 0);
        let mut flying = ctx();
        flying.recent_rating = Some(7.8);
        flying.minutes_14d = 270;
        assert!(evaluate_talk(&flying, "warn", 0, 2).morale_delta < 0);
        let mut sad = ctx();
        sad.morale = Some(25.0);
        sad.recent_rating = Some(6.0);
        assert!(evaluate_talk(&sad, "warn", 0, 2).morale_delta < 0);
    }

    #[test]
    fn promise_scales_by_role_and_blocks() {
        let mut c = ctx();
        c.squad_role = Some(0);
        assert_eq!(evaluate_talk(&c, "promise_minutes", 0, 3).promise_target_minutes, Some(270));
        c.squad_role = Some(4);
        assert_eq!(evaluate_talk(&c, "promise_minutes", 0, 3).promise_target_minutes, Some(60));
        c.has_active_promise = true;
        assert_eq!(evaluate_talk(&c, "promise_minutes", 0, 3).outcome, "blocked");
        c.has_active_promise = false;
        c.injured_severe = true;
        assert_eq!(evaluate_talk(&c, "promise_minutes", 0, 3).outcome, "blocked");
    }

    #[test]
    fn diminishing_returns_and_cooldowns() {
        let mut c = ctx();
        c.morale = Some(40.0);
        let first = evaluate_talk(&c, "motivate", 0, 4).morale_delta;
        let fourth = evaluate_talk(&c, "motivate", 3, 4).morale_delta;
        assert!(first > fourth && fourth >= 0);
        assert!(cooldown_block(Some(3), None).is_some());
        assert!(cooldown_block(Some(10), Some(10)).is_some());
        assert!(cooldown_block(Some(10), Some(20)).is_none());
        assert!(cooldown_block(None, None).is_none());
    }

    #[test]
    fn exit_talk_depends_on_listing_and_minutes() {
        let mut listed = ctx();
        listed.transfer_listed = true;
        assert!(evaluate_talk(&listed, "discuss_exit", 0, 5).morale_delta >= 0);
        let mut starter = ctx();
        starter.minutes_14d = 270;
        starter.apps = 12;
        assert!(evaluate_talk(&starter, "discuss_exit", 0, 5).morale_delta < 0);
    }
}
