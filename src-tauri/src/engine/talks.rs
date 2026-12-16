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
    pub age: Option<i64>,
    pub wage: Option<i64>,
    pub ovr: Option<i64>,
    pub pot: Option<i64>,
    pub release_clause: Option<i64>,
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
        age: p.age,
        wage: p.wage,
        ovr: p.ovr,
        pot: p.pot,
        release_clause: p.release_clause,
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

/// Oferta del mánager para retener a un jugador cuya cláusula han pagado.
/// Pagar la cláusula = el club no puede bloquear la salida, pero el jugador
/// aún decide: puede quedarse si le convence la renovación (o la promesa).
#[derive(Debug, Clone)]
pub struct ClauseStayOffer {
    /// "renewal" (renueva ahora) | "promise_renewal" (promesa de renovar)
    pub kind: String,
    pub offered_wage: i64,
    pub offered_years: i64,
    pub new_clause: i64,
    pub clause_fee: i64,
    pub buyer_name: String,
    pub buyer_ovr: Option<i64>,
    pub user_team_ovr: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClauseStayOutcome {
    pub stays: bool,
    pub outcome: String, // "stays" | "leaves"
    pub morale_delta: i64,
    pub reply: String,
    pub context_note: String,
    /// Probabilidad estimada de quedarse (0-100) según el contexto real.
    pub stay_score: i64,
    pub new_clause: i64,
}

/// Puntuación 5-95 de quedarse, solo con datos reales de la partida:
/// moral, minutos/rol, transferible, años de contrato, mejora salarial
/// ofrecida, edad/ambición (POT-OVR si consta) y salto deportivo al
/// comprador (OVR comprador vs OVR medio de tu equipo, si constan).
pub fn clause_stay_score(ctx: &TalkContext, offer: &ClauseStayOffer) -> i64 {
    let morale = ctx.morale.unwrap_or(65.0);
    let mut score = 50.0 + (morale - 65.0) * 0.35;
    // Minutos y rol: quien juega y cuenta se queda más fácil.
    score += if ctx.minutes_14d >= 240 {
        10.0
    } else if ctx.minutes_14d >= 90 {
        6.0
    } else if ctx.minutes_14d < 30 {
        -12.0
    } else {
        0.0
    };
    score += match ctx.squad_role {
        Some(0) | Some(1) => 6.0,
        Some(2) => 2.0,
        Some(r) if r >= 4 => -6.0,
        _ => 0.0,
    };
    if ctx.transfer_listed {
        score -= 25.0; // el club ya le enseñó la puerta
    } else if ctx.loan_listed {
        score -= 10.0;
    }
    if let Some(until) = ctx.contract_until {
        let years_left = until - ctx.current_year;
        if years_left <= 1 {
            score -= 8.0;
        } else if years_left >= 4 {
            score += 5.0;
        }
    }
    // Mejora salarial ofrecida frente a su ficha actual (si consta).
    let uplift = match ctx.wage.filter(|w| *w > 0) {
        Some(w) => offer.offered_wage as f64 / w as f64,
        None => 1.0,
    };
    let wage_points = if uplift >= 1.30 {
        18.0
    } else if uplift >= 1.15 {
        12.0
    } else if uplift >= 1.05 {
        6.0
    } else if uplift < 1.0 {
        -10.0
    } else {
        0.0
    };
    if offer.kind == "promise_renewal" {
        // Palabras, no contrato: vale la mitad y parte con desventaja.
        score += wage_points * 0.5 - 8.0;
    } else {
        score += wage_points;
        if offer.offered_years >= 4 {
            score += 3.0;
        }
        // Una cláusula nueva desorbitada le hace sentirse atrapado.
        if let Some(old) = ctx.release_clause.filter(|c| *c > 0) {
            if offer.new_clause > old.saturating_mul(5) / 2 {
                score -= 5.0;
            }
        }
    }
    // Edad y ambición: joven con techo por explotar mira fuera; veterano,
    // estabilidad.
    match ctx.age {
        Some(a) if a >= 32 => score += 6.0,
        Some(a) if a >= 28 => score += 3.0,
        Some(a) if a <= 23 => {
            let headroom = match (ctx.ovr, ctx.pot) {
                (Some(o), Some(p)) => p - o,
                _ => 0,
            };
            score -= if headroom >= 5 { 8.0 } else { 3.0 };
        }
        _ => {}
    }
    // Salto deportivo al comprador, solo si constan ambos OVR.
    if let (Some(buyer), Some(user)) = (offer.buyer_ovr, offer.user_team_ovr) {
        let diff = buyer - user;
        if diff >= 3 {
            score -= (diff as f64 * 2.0).min(12.0);
        } else if diff <= -3 {
            score += 6.0;
        }
    }
    score.round().clamp(5.0, 95.0) as i64
}

/// Decide si se queda. La tirada es determinista con `seed` (semilla de
/// carrera+jugador+comprador+cláusula en el comando): repetir la misma
/// oferta da el mismo resultado y mejorarla solo puede ayudar, sin reroll.
pub fn evaluate_clause_stay(ctx: &TalkContext, offer: &ClauseStayOffer, seed: u64) -> ClauseStayOutcome {
    let score = clause_stay_score(ctx, offer);
    let mut rng = Rng::new(seed);
    let roll = rng.next_f64() * 100.0;
    let stays = roll < score as f64;
    let uplift_pct = match ctx.wage.filter(|w| *w > 0) {
        Some(w) => ((offer.offered_wage as f64 / w as f64) - 1.0) * 100.0,
        None => 0.0,
    };
    let dato = if ctx.minutes_14d >= 90 {
        format!("tus {}' en los últimos 14 días", ctx.minutes_14d)
    } else if ctx.minutes_14d < 30 {
        format!("tus escasos {}' en los últimos 14 días", ctx.minutes_14d)
    } else {
        format!("tu moral del {:.0}%", ctx.morale.unwrap_or(65.0))
    };
    let (reply, note, delta) = if stays {
        if offer.kind == "promise_renewal" {
            (
                pick(&mut rng, &[
                    "Vale, míster. Me quedo, pero quiero esa renovación firmada pronto, no solo de palabra.",
                    "Confío en ti. Rechazo salir ahora a cambio de la renovación prometida; no me falles.",
                    "De acuerdo, sigo aquí. Espero que la renovación llegue en las próximas semanas.",
                ]).to_string(),
                format!("Se queda con promesa de renovación (+{uplift_pct:.0}% salarial prometido); pesaron {dato}."),
                6,
            )
        } else {
            (
                pick(&mut rng, &[
                    "Me quedo, míster. Con la renovación firmada no necesito irme a ningún sitio.",
                    "Firmo y sigo. Este es mi sitio; a por todas esta temporada.",
                    "Vale, renuevo. Que el club apueste así por mí me convence.",
                ]).to_string(),
                format!("Renueva y se queda (+{uplift_pct:.0}% salarial, {} años); pesaron {dato}.", offer.offered_years),
                10,
            )
        }
    } else {
        (
            pick(&mut rng, &[
                "Lo siento, míster. Han pagado mi cláusula y quiero probar en el nuevo club.",
                "Agradezco la oferta, pero mi decisión está tomada: salgo ahora.",
                "Necesito un cambio. Ni la renovación me hace cambiar de idea.",
            ]).to_string(),
            format!(
                "Rechaza quedarse pese a la {} y sale al {}; pesaron {}.",
                if offer.kind == "promise_renewal" { "promesa de renovación" } else { "renovación ofrecida" },
                offer.buyer_name,
                dato
            ),
            -4,
        )
    };
    ClauseStayOutcome {
        stays,
        outcome: if stays { "stays".to_string() } else { "leaves".to_string() },
        morale_delta: delta,
        reply,
        context_note: note,
        stay_score: score,
        new_clause: offer.new_clause,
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
    fn clause_offer(kind: &str) -> ClauseStayOffer {
        ClauseStayOffer {
            kind: kind.into(),
            offered_wage: 100_000,
            offered_years: 4,
            new_clause: 75_000_000,
            clause_fee: 50_000_000,
            buyer_name: "Comprador FC".into(),
            buyer_ovr: None,
            user_team_ovr: None,
        }
    }

    #[test]
    fn clause_stay_score_rewards_happy_starter_and_renewal() {
        let mut happy = ctx();
        happy.morale = Some(90.0);
        happy.minutes_14d = 270;
        happy.squad_role = Some(1);
        happy.wage = Some(80_000);
        happy.age = Some(29);
        let renewal = clause_stay_score(&happy, &clause_offer("renewal"));
        let promise = clause_stay_score(&happy, &clause_offer("promise_renewal"));
        assert!(renewal >= 85, "titular feliz renovando: {renewal}");
        assert!(promise < renewal, "la promesa vale menos que firmar");
        let stays = (0..50).filter(|seed| evaluate_clause_stay(&happy, &clause_offer("renewal"), *seed).stays).count();
        assert!(stays >= 40, "debería quedarse casi siempre: {stays}/50");
    }

    #[test]
    fn clause_stay_score_punishes_listed_bench_and_stronger_buyer() {
        let mut unhappy = ctx();
        unhappy.morale = Some(35.0);
        unhappy.minutes_14d = 0;
        unhappy.squad_role = Some(4);
        unhappy.transfer_listed = true;
        unhappy.wage = Some(80_000);
        unhappy.age = Some(21);
        unhappy.ovr = Some(80);
        unhappy.pot = Some(88);
        let mut offer = clause_offer("promise_renewal");
        offer.offered_wage = 80_000; // sin mejora
        offer.buyer_ovr = Some(88);
        offer.user_team_ovr = Some(80);
        let score = clause_stay_score(&unhappy, &offer);
        assert!(score <= 15, "transferible sin minutos: {score}");
        let stays = (0..50).filter(|seed| evaluate_clause_stay(&unhappy, &offer, *seed).stays).count();
        assert!(stays <= 12, "debería salir casi siempre: {stays}/50");
    }

    #[test]
    fn clause_stay_is_deterministic_and_better_offer_never_hurts() {
        let mut c = ctx();
        c.morale = Some(65.0);
        c.minutes_14d = 120;
        c.wage = Some(80_000);
        let weak = clause_offer("promise_renewal");
        let mut strong = clause_offer("renewal");
        strong.offered_wage = 120_000;
        for seed in 0..100_u64 {
            let a = evaluate_clause_stay(&c, &weak, seed);
            let b = evaluate_clause_stay(&c, &weak, seed);
            assert_eq!(a.stays, b.stays, "misma oferta, mismo resultado");
            if a.stays {
                assert!(evaluate_clause_stay(&c, &strong, seed).stays, "mejorar la oferta no puede empeorar");
            }
        }
    }

}
