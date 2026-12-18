//! Motor puro de "hablar con el jugador".
//! Antes: delta fijo por tipo, respuesta enlatada, anti-spam solo mismo
//! tipo/día y el delta no se aplicaba a ningún estado. Ahora el desenlace
//! depende del contexto real (forma/nota, minutos 14d, rol, lesión,
//! transferible, promesa activa, contrato, moral) y el delta se consume en
//! la moral efectiva Touchline (decaimiento vida media ~14 días, ±15).
//! No se escribe moral al juego (sin validar en EA FC 25).

use serde::{Deserialize, Serialize};

use crate::bridge::LiveSquadPlayer;
use crate::engine::rng::Rng;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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

            "contract_future" => {
                let expiring = ctx.contract_until.map(|c| c <= ctx.current_year + 1).unwrap_or(false);
                if expiring {
                    (
                        "positive",
                        5,
                        pick(&mut rng, &[
                            "Me tranquiliza que lo hablemos ahora, míster. Quiero saber dónde estoy.",
                            "Vale: renovar o revisar a final de temporada, pero con un acuerdo claro.",
                            "Agradezco la sinceridad. No quiero llegar al verano sin saber mi futuro.",
                        ])
                        .to_string(),
                        format!("Contrato hasta {}: acuerdo concreto sobre renovar o revisar.", ctx.contract_until.unwrap_or(ctx.current_year)),
                        None,
                    )
                } else if morale < 45.0 {
                    (
                        "neutral",
                        1,
                        "Mi contrato no es el problema ahora, míster; necesito sentirme importante.".to_string(),
                        "Contrato largo pero moral baja: el acuerdo ayuda poco si no hay rol.".to_string(),
                        None,
                    )
                } else {
                    (
                        "neutral",
                        2,
                        "Tengo contrato y estoy a gusto, míster. Hablamos cuando toque.".to_string(),
                        "Sin urgencia contractual.".to_string(),
                        None,
                    )
                }
            }
            "request_exit" => {
                if ctx.transfer_listed || ctx.loan_listed {
                    (
                        "positive",
                        3,
                        "Gracias por no cerrarme la puerta, míster. Si llega algo bueno, lo valoramos.".to_string(),
                        "Ya está en lista de salida: petición alineada con el club.".to_string(),
                        None,
                    )
                } else if !playing || morale < 45.0 {
                    (
                        "neutral",
                        1,
                        pick(&mut rng, &[
                            "Necesito jugar, míster. Si aquí no puedo, prefiero salir.",
                            "No es nada personal: mi carrera no puede esperar en el banquillo.",
                            "Quiero salir si no voy a contar. Hablemos de opciones reales.",
                        ])
                        .to_string(),
                        format!("Petición de salida con {}' en 14 días y moral {morale:.0}%.", ctx.minutes_14d),
                        None,
                    )
                } else {
                    (
                        "negative",
                        -4,
                        "Estoy jugando, míster, pero quiero un salto. Entiendo que no te guste oírlo.".to_string(),
                        "Titular que pide salir: tensión inevitable.".to_string(),
                        None,
                    )
                }
            }
            "clause_discuss" => {
                match ctx.release_clause {
                    Some(clause) if clause > 0 => (
                        "neutral",
                        2,
                        format!(
                            "Mi cláusula es de {} €. Si el club quiere subirla, tendrá que mejorar mi contrato.",
                            clause
                        ),
                        "Cláusula conocida: subirla exige renovación con mejora.".to_string(),
                        None,
                    ),
                    _ => (
                        "neutral",
                        0,
                        "No tengo una cláusula clara en mi contrato, míster. Habrá que revisarlo.".to_string(),
                        "Sin cláusula sincronizada: no se inventa una cifra.".to_string(),
                        None,
                    ),
                }
            }
            "loan_discuss" => {
                if ctx.loan_listed {
                    (
                        "positive",
                        4,
                        "Una cesión con minutos me vendría bien, míster. Quiero volver más hecho.".to_string(),
                        "Ya está cedible: la cesión encaja.".to_string(),
                        None,
                    )
                } else if !playing {
                    (
                        "positive",
                        4,
                        pick(&mut rng, &[
                            "Salir cedido y jugar cada semana me ayudaría mucho, míster.",
                            "Prefiero una cesión con minutos a seguir sin jugar aquí.",
                            "Vale, busquemos un destino donde sea importante.",
                        ])
                        .to_string(),
                        format!("Solo {}' en 14 días: cesión plausible.", ctx.minutes_14d),
                        None,
                    )
                } else {
                    (
                        "negative",
                        -5,
                        "¿Cedido yo, míster? Estoy contando en el equipo. No lo entiendo.".to_string(),
                        "Jugador con minutos: proponer cesión daña la confianza.".to_string(),
                        None,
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
#[derive(Debug, Clone, Serialize, Deserialize)]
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
    evaluate_clause_stay_with_score(ctx, offer, seed, clause_stay_score(ctx, offer))
}

/// Igual que `evaluate_clause_stay` pero con la puntuación ya ajustada
/// (p. ej. por cómo ha ido la conversación con el jugador). La tirada sigue
/// siendo la misma semilla: mejorar la conversación/oferta solo ayuda.
pub fn evaluate_clause_stay_with_score(
    ctx: &TalkContext,
    offer: &ClauseStayOffer,
    seed: u64,
    score: i64,
) -> ClauseStayOutcome {
    let score = score.clamp(5, 95);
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


// ---------------------------------------------------------------------------
// Conversaciones con decisiones (estilo Football Manager)
//
// Diálogo por turnos: el jugador abre citando su situación real, el mánager
// elige respuesta (tono) en 3 decisiones y el jugador reacciona según el
// contexto de la partida (moral, minutos, rol, forma, contrato, promesas,
// lesión, transferible). La suma de aciertos (`rapport`) modula el desenlace
// del motor de charlas existente y, en la cláusula, la probabilidad de
// quedarse. Sin datos inventados: cada línea cita un dato que consta o es
// una reacción genérica al tono elegido. Determinista con `seed`.
// ---------------------------------------------------------------------------

pub const CONVERSATION_TURNS: i64 = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationLine {
    pub speaker: String, // "player" | "manager"
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationOption {
    pub id: String,
    pub label: String,
    pub tone: String,
    pub hint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationResolution {
    pub outcome: String, // positive|neutral|negative|stays|leaves
    pub morale_delta: i64,
    pub reply: String,
    pub context_note: String,
    pub promise_target_minutes: Option<i64>,
    pub stays: Option<bool>,
    pub stay_score: Option<i64>,
    pub new_clause: Option<i64>,
}

/// Estado completo de la conversación; se persiste en
/// `player_talks.transcript_json` para poder reanudarla sin reroll.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationState {
    pub topic: String,
    /// Siguiente decisión (0..3); 3 = resuelta.
    pub turn: i64,
    pub rapport: i64,
    pub choices: Vec<String>,
    pub transcript: Vec<ConversationLine>,
    pub ctx: TalkContext,
    pub prior_talks_30d: i64,
    pub seed: u64,
    pub clause_offer: Option<ClauseStayOffer>,
    pub buyer_team_id: Option<i64>,
    pub baseline_minutes: i64,
    pub baseline_matches: i64,
    pub resolution: Option<ConversationResolution>,
}

fn fmt_money_short(v: i64) -> String {
    if v >= 1_000_000 {
        format!("{:.1} M€", v as f64 / 1_000_000.0).replace('.', ",")
    } else if v >= 1_000 {
        format!("{} K€", v / 1_000)
    } else {
        format!("{v} €")
    }
}

fn role_label(role: Option<i64>) -> &'static str {
    match role {
        Some(0) => "jugador crucial",
        Some(1) => "titular importante",
        Some(2) => "jugador de rotación",
        Some(3) => "suplente",
        Some(_) => "jugador esporádico",
        None => "jugador de la plantilla",
    }
}

struct CtxFlags {
    playing: bool,
    bench: bool,
    flying: bool,
    low_form: bool,
    cards: bool,
    morale: f64,
    expiring: bool,
    young_ambitious: bool,
    veteran: bool,
}

fn flags(ctx: &TalkContext) -> CtxFlags {
    let headroom = match (ctx.ovr, ctx.pot) {
        (Some(o), Some(p)) => p - o,
        _ => 0,
    };
    CtxFlags {
        playing: ctx.minutes_14d >= 90 || ctx.apps >= 3,
        bench: ctx.minutes_14d < 30,
        flying: ctx.recent_rating.map(|r| r >= 7.2).unwrap_or(false) || ctx.recent_goals >= 5,
        low_form: ctx.recent_rating.map(|r| r < 6.5).unwrap_or(false),
        cards: ctx.yellow_cards >= 4 || ctx.red_cards >= 1,
        morale: ctx.morale.unwrap_or(65.0),
        expiring: ctx.contract_until.map(|c| c <= ctx.current_year + 1).unwrap_or(false),
        young_ambitious: ctx.age.map(|a| a <= 23).unwrap_or(false) && headroom >= 5,
        veteran: ctx.age.map(|a| a >= 32).unwrap_or(false),
    }
}

fn opening_line(ctx: &TalkContext, topic: &str, offer: Option<&ClauseStayOffer>) -> String {
    let f = flags(ctx);
    let rating = ctx.recent_rating.map(|r| format!("{r:.2}")).unwrap_or_default();
    match topic {
        "praise" => {
            if f.flying {
                format!(
                    "Míster, me han dicho que querías hablar conmigo. Llevo una nota media reciente de {rating} y {}' en los últimos 14 días, así que espero que sea algo bueno.",
                    ctx.minutes_14d
                )
            } else if f.bench {
                format!(
                    "¿Hablar conmigo, míster? Apenas he jugado {}' en los últimos 14 días. Espero que no sea un cumplido vacío.",
                    ctx.minutes_14d
                )
            } else {
                "Dime, míster. ¿De qué querías hablar?".to_string()
            }
        }
        "warn" => {
            if f.flying && !f.cards {
                format!(
                    "¿Pasa algo, míster? Creo que estoy rindiendo: nota media reciente de {rating} y {}' en dos semanas.",
                    ctx.minutes_14d
                )
            } else if f.cards {
                format!(
                    "Supongo que es por las tarjetas, míster. Llevo {} amarillas esta temporada.",
                    ctx.yellow_cards
                )
            } else if f.low_form {
                format!(
                    "Sé que no estoy a mi nivel, míster. Mi nota media reciente es {rating} y no me escondo.",
                )
            } else {
                "Te escucho, míster.".to_string()
            }
        }
        "motivate" => {
            if ctx.injured_any {
                "Gracias por venir a verme, míster. La baja se hace larga sin jugar.".to_string()
            } else if f.morale < 45.0 {
                format!(
                    "No estoy en mi mejor momento, míster. Mi moral está por los suelos y se nota en el campo."
                )
            } else if f.bench {
                format!(
                    "Míster, necesito confianza y minutos: solo {}' en los últimos 14 días.",
                    ctx.minutes_14d
                )
            } else {
                "¿Qué necesitas, míster? Estoy enchufado.".to_string()
            }
        }
        "promise_minutes" => {
            if f.bench {
                format!(
                    "Necesito saber si voy a contar, míster. Solo he jugado {}' en los últimos 14 días y soy {}.",
                    ctx.minutes_14d,
                    role_label(ctx.squad_role)
                )
            } else if ctx.minutes_14d >= 240 {
                format!(
                    "Estoy jugando mucho, {}' en dos semanas. ¿De qué querías hablar?",
                    ctx.minutes_14d
                )
            } else {
                format!(
                    "Quiero saber mi rol real, míster. Llevo {}' en los últimos 14 días.",
                    ctx.minutes_14d
                )
            }
        }

        "contract_future" => {
            if f.expiring {
                format!(
                    "Mi contrato acaba en {}, míster. Necesito saber si el club quiere renovarme o si lo dejamos para final de temporada.",
                    ctx.contract_until.unwrap_or(ctx.current_year)
                )
            } else {
                "¿Mi contrato, míster? Todavía tengo años firmados, pero te escucho.".to_string()
            }
        }
        "request_exit" => {
            if ctx.transfer_listed || ctx.loan_listed {
                "Míster, quiero hablar de mi salida. Sé que estoy en la lista y necesito una solución.".to_string()
            } else if f.bench {
                format!(
                    "Míster, te lo digo claro: quiero salir. Solo he jugado {}' en los últimos 14 días.",
                    ctx.minutes_14d
                )
            } else {
                "Míster, quiero pedirte salir. Creo que necesito un cambio de aires.".to_string()
            }
        }
        "clause_discuss" => match ctx.release_clause {
            Some(clause) if clause > 0 => format!(
                "¿Mi cláusula, míster? Está en {}. Si un club la paga, el club no podrá bloquear mi salida.",
                fmt_money_short(clause)
            ),
            _ => "¿Mi cláusula, míster? No tengo claro que mi contrato tenga una cifra cerrada.".to_string(),
        },
        "loan_discuss" => {
            if ctx.loan_listed {
                "Sé que estoy cedible, míster. ¿Hay algún destino donde vaya a jugar de verdad?".to_string()
            } else if f.bench {
                format!(
                    "Míster, solo he jugado {}' en 14 días. Una cesión con minutos me ayudaría.",
                    ctx.minutes_14d
                )
            } else {
                "¿Una cesión, míster? Estoy jugando aquí, no sé si me conviene salir.".to_string()
            }
        }
        "discuss_exit" => {
            if ctx.transfer_listed || ctx.loan_listed {
                "Sé que estoy en la lista de salida, míster. ¿Hay novedades sobre mi futuro?".to_string()
            } else if f.playing && !f.expiring {
                format!(
                    "¿Mi futuro, míster? Estoy jugando {}' cada dos semanas y cuento en el equipo. No entiendo esta conversación.",
                    ctx.minutes_14d
                )
            } else if f.expiring {
                format!(
                    "Mi contrato acaba en {}. Supongo que quieres hablar de eso.",
                    ctx.contract_until.unwrap_or(ctx.current_year)
                )
            } else {
                format!(
                    "Apenas juego, {}' en 14 días. Si es para hablar de mi futuro, prefiero sinceridad.",
                    ctx.minutes_14d
                )
            }
        }
        "clause_stay" => {
            let o = offer.expect("clause_stay requiere oferta");
            let base = format!(
                "Míster, el {} ha pagado mi cláusula de {}. Tengo que decidir si me voy o me quedo.",
                o.buyer_name,
                fmt_money_short(o.clause_fee)
            );
            if ctx.transfer_listed {
                format!("{base} Y el club ya me había enseñado la puerta poniéndome transferible.")
            } else if f.bench {
                format!("{base} Aquí apenas juego: {}' en los últimos 14 días.", ctx.minutes_14d)
            } else if f.morale >= 75.0 && f.playing {
                format!(
                    "{base} Estoy a gusto aquí, juego {}' cada dos semanas, pero la oferta está sobre la mesa.",
                    ctx.minutes_14d
                )
            } else {
                base
            }
        }
        _ => "Dime, míster.".to_string(),
    }
}

fn opt(id: &str, label: String, tone: &str, hint: &str) -> ConversationOption {
    ConversationOption {
        id: id.to_string(),
        label,
        tone: tone.to_string(),
        hint: hint.to_string(),
    }
}

/// Opciones de respuesta del mánager para la decisión `turn` (0, 1 o 2).
pub fn conversation_options(state: &ConversationState) -> Vec<ConversationOption> {
    if state.resolution.is_some() || state.turn >= CONVERSATION_TURNS {
        return Vec::new();
    }
    let ctx = &state.ctx;
    let f = flags(ctx);
    let target = promise_target_for_role(ctx.squad_role);
    let rating = ctx.recent_rating.map(|r| format!("{r:.2}")).unwrap_or_default();
    match (state.topic.as_str(), state.turn) {
        ("praise", 0) => vec![
            opt(
                "reconocer_dato",
                if f.flying {
                    format!("Tu nota media reciente de {rating} y tus {}' hablan por ti. Sigue así.", ctx.minutes_14d)
                } else {
                    format!("Valoro tu trabajo: {}' en los últimos 14 días y a seguir sumando.", ctx.minutes_14d)
                },
                "Reconocimiento concreto",
                "Elogio respaldado por un dato real",
            ),
            opt("elogio_general", "Estoy contento con tu actitud en el día a día.".into(), "Elogio general", "Cálido, sin concretar"),
            opt("exigir_mas", "Bien, pero sé que puedes dar todavía más.".into(), "Elogio exigente", "Sube el listón"),
        ],
        ("warn", 0) => vec![
            opt(
                "directo_dato",
                if f.cards {
                    format!("Llevas {} amarillas: tienes que controlarte o nos dejarás con diez.", ctx.yellow_cards)
                } else {
                    format!("Tu nota reciente de {rating} no está a tu nivel. Necesito más de ti.")
                },
                "Directo con dato",
                "Advertencia justificada por el dato",
            ),
            opt("escuchar", "Te noto por debajo de tu nivel. ¿Qué está pasando?".into(), "Escuchar", "Pregunta antes de juzgar"),
            opt("presion", "Si no subes el nivel, perderás tu sitio en el once.".into(), "Presión", "Amenaza suave con el banquillo"),
        ],
        ("motivate", 0) => vec![
            opt("confianza", "Confío en ti. Eres importante para este equipo.".into(), "Confianza", "Refuerzo positivo"),
            opt("reto", "Quiero que des un paso adelante y lideres al equipo.".into(), "Reto", "Exigencia con ambición"),
            opt(
                "apoyo",
                if ctx.injured_any {
                    "Estamos contigo en la recuperación, sin prisas.".into()
                } else {
                    "Estoy aquí para lo que necesites, dentro y fuera del campo.".into()
                },
                "Apoyo personal",
                "Cercanía",
            ),
        ],
        ("promise_minutes", 0) => vec![
            opt(
                "compromiso_concreto",
                format!("Te prometo al menos {target}' en los próximos 30 días. Quedará registrado."),
                "Compromiso concreto",
                "Promesa medible según tu rol",
            ),
            opt("oportunidad_pronto", "Tu oportunidad llegará pronto, estate listo.".into(), "Vago", "Sin compromiso medible"),
            opt("ganatelo", "Los minutos se ganan entrenando: demuéstrame que los mereces.".into(), "Exigente", "Sin promesa, solo reto"),
        ],

        ("contract_future", 0) => vec![
            opt("acuerdo_renovar", "Te renovaremos: queda acordado y registrado, con fecha límite.".into(), "Acordar renovar", "Promesa de renovación en BD"),
            opt("acuerdo_revisar", "Lo revisamos a final de temporada, con acuerdo registrado para volver a hablarlo.".into(), "Revisar a final de temporada", "Pendiente con fecha, no clavado"),
            opt("sin_compromiso", "Ya veremos según rindas; hoy no te prometo nada.".into(), "Sin compromiso", "Frío"),
        ],
        ("request_exit", 0) => vec![
            opt("escuchar_salida", "Cuéntame por qué quieres salir y lo resolvemos hablando.".into(), "Escuchar", "Su postura primero"),
            opt("convencer_quedarse", "Quiero que te quedes: eres importante y te daré continuidad.".into(), "Convencerle", "Proyecto y minutos"),
            opt("aceptar_salida", "Si llega una oferta justa, no pondré trabas a tu salida.".into(), "Aceptar salida", "Puerta abierta"),
        ],
        ("clause_discuss", 0) => vec![
            opt("subir_clausula", "Renovamos con mejora y subimos tu cláusula para proteger al club.".into(), "Subir cláusula", "Renovación registrada"),
            opt("mantener_clausula", "La cláusula se queda como está; si la pagan, hablaremos contigo.".into(), "Mantener", "Sin cambios"),
            opt("presion_clausula", "No aceptaré que uses la cláusula para forzar tu salida.".into(), "Presión", "Tensión"),
        ],
        ("loan_discuss", 0) => vec![
            opt("cesion_con_minutos", "Buscaremos una cesión donde juegues cada semana; queda acordado revisarlo.".into(), "Cesión con minutos", "Acuerdo registrado"),
            opt("quedarte_competir", "Prefiero que te quedes y compitas por tu sitio aquí.".into(), "Quedarte", "Confianza"),
            opt("cesion_presion", "Si no sales cedido, aquí lo tendrás muy difícil para jugar.".into(), "Presión", "Empujón"),
        ],
        ("discuss_exit", 0) => vec![
            opt("sinceridad", "Quiero ser sincero contigo sobre tu futuro aquí.".into(), "Sinceridad", "Cartas sobre la mesa"),
            opt("escuchar_postura", "¿Cómo ves tú tu futuro en el club?".into(), "Escuchar", "Su postura primero"),
            opt("presion_salida", "Lo mejor para todos es que busques una salida.".into(), "Presión", "Empujón a salir"),
        ],
        ("clause_stay", 0) => {
            let o = state.clause_offer.as_ref().expect("oferta de cláusula");
            vec![
                opt(
                    "proyecto",
                    format!(
                        "Eres {} de este proyecto y quiero construir contigo, no sin ti.",
                        role_label(ctx.squad_role)
                    ),
                    "Apelar al proyecto",
                    "Rol y futuro deportivo",
                ),
                opt(
                    "oferta_economica",
                    if o.kind == "promise_renewal" {
                        format!(
                            "Te prometo renovarte con mejora salarial ({}€/sem) en 90 días si te quedas.",
                            o.offered_wage
                        )
                    } else {
                        format!(
                            "Te renuevo ahora: {}€/sem, {} años y cláusula de {}.",
                            o.offered_wage,
                            o.offered_years,
                            fmt_money_short(o.new_clause)
                        )
                    },
                    "Oferta económica",
                    if o.kind == "promise_renewal" { "Promesa, no firma" } else { "Firma inmediata" },
                ),
                opt(
                    "presion_contractual",
                    match ctx.contract_until {
                        Some(y) => format!("Tienes contrato hasta {y}. Piénsalo bien antes de irte así."),
                        None => "Piénsalo bien antes de irte así.".into(),
                    },
                    "Presión contractual",
                    "Recordatorio del contrato",
                ),
            ]
        }
        // Segunda decisión: compromiso / apoyo / presión, con sabor por tema.
        (_, 1) => {
            let (compromiso, apoyo, presion) = match state.topic.as_str() {
                "praise" => (
                    "Mantén este nivel y seguirás siendo importante en el once.",
                    "Cuenta conmigo si necesitas algo para seguir así.",
                    "No te relajes: hay competencia fuerte por tu puesto.",
                ),
                "warn" => (
                    "Trabajaremos un plan concreto esta semana para recuperar tu nivel.",
                    "Si hay algo fuera del campo que te afecta, dímelo y lo resolvemos.",
                    "La próxima vez que bajes el nivel, vas directo al banquillo.",
                ),
                "motivate" => (
                    if ctx.injured_any {
                        "Cuando vuelvas, tendrás tu sitio y minutos para coger ritmo."
                    } else {
                        "Te daré continuidad para que cojas confianza partido a partido."
                    },
                    "El vestuario y yo estamos contigo, no estás solo en esto.",
                    "Necesito que reacciones ya: el equipo no puede esperar.",
                ),
                "promise_minutes" => (
                    // Etiqueta dinámica abajo.
                    "",
                    "Confío en ti y quiero que lo notes en el día a día.",
                    "Si entrenas bien, jugarás; si no, no habrá promesa que valga.",
                ),
                "contract_future" => (
                    "El acuerdo queda registrado con fecha: si no lo cumplimos, podrás pedirme cuentas.",
                    "Mientras tanto, cuenta conmigo y con el vestuario.",
                    "Si bajas el nivel, la renovación se complicará.",
                ),
                "request_exit" => (
                    "Si te quedas, tendrás continuidad; si sales, será a un sitio que te convenga.",
                    "No quiero que te sientas atrapado aquí.",
                    "Si fuerzas tu salida, saldrás peor parado.",
                ),
                "clause_discuss" => (
                    "La renovación con cláusula nueva queda prometida y registrada.",
                    "Quiero que estés tranquilo aquí, sin rumores cada semana.",
                    "Si un club paga la cláusula, no esperes que te retenga a cualquier precio.",
                ),
                "loan_discuss" => (
                    "Revisaremos el destino juntos antes de cerrar ninguna cesión.",
                    "Seguirás siendo jugador de este club mientras estés fuera.",
                    "Sin minutos fuera, tu progresión se estancará.",
                ),
                "discuss_exit" => (
                    "Si llega una oferta buena para ti, no pondré trabas a tu salida.",
                    "Mientras estés aquí, contarás como uno más de la plantilla.",
                    "Si te quedas sin jugar, tu valor caerá y saldrás peor parado.",
                ),
                "clause_stay" => ("", "Aquí tienes un vestuario que te respeta y una afición que te quiere.", "Si te vas ahora, cierras la puerta a volver algún día."),
                _ => ("Me comprometo a ayudarte en lo que esté en mi mano.", "Cuenta conmigo.", "Necesito una respuesta clara."),
            };
            let compromiso_label = match state.topic.as_str() {
                "promise_minutes" => format!("Queda registrado: {target}' en 30 días, palabra de míster."),
                "clause_stay" => {
                    let o = state.clause_offer.as_ref().expect("oferta de cláusula");
                    if o.kind == "promise_renewal" {
                        "La renovación queda prometida y registrada: 90 días para firmarla.".to_string()
                    } else {
                        format!(
                            "Firmamos hoy la renovación y tu cláusula sube a {}.",
                            fmt_money_short(o.new_clause)
                        )
                    }
                }
                _ => compromiso.to_string(),
            };
            vec![
                opt("t1_compromiso", compromiso_label, "Compromiso", "Palabra concreta del mánager"),
                opt("t1_apoyo", apoyo.into(), "Apoyo", "Cercanía y confianza"),
                opt("t1_presion", presion.into(), "Presión", "Amenaza suave"),
            ]
        }
        // Tercera decisión: cierre.
        (_, 2) => {
            if state.topic == "clause_stay" {
                vec![
                    opt("cierre_cercano", "Quédate y hacemos historia aquí, juntos.".into(), "Cierre cercano", "Apelación emocional"),
                    opt("cierre_exigente", "Decide ya: el club necesita saberlo hoy mismo.".into(), "Ultimátum", "Presión por decidir"),
                    opt("cierre_breve", "La decisión es tuya; la oferta está sobre la mesa.".into(), "Respeto", "Sin presión"),
                ]
            } else {
                vec![
                    opt("cierre_cercano", "Cuento contigo. Hablamos cuando lo necesites.".into(), "Cierre cercano", "Puerta abierta"),
                    opt("cierre_exigente", "Ahora a demostrarlo en el campo.".into(), "Cierre exigente", "A rendir"),
                    opt("cierre_breve", "Eso es todo. A trabajar.".into(), "Cierre breve", "Frío y directo"),
                ]
            }
        }
        _ => Vec::new(),
    }
}

/// Puntos de rapport (-3..+3) de una elección según el contexto real.
fn score_choice(state: &ConversationState, option_id: &str) -> i64 {
    let ctx = &state.ctx;
    let f = flags(ctx);
    let uplift = match (&state.clause_offer, ctx.wage.filter(|w| *w > 0)) {
        (Some(o), Some(w)) => o.offered_wage as f64 / w as f64,
        _ => 1.0,
    };
    let points = match option_id {
        // Apertura
        "reconocer_dato" => {
            if f.flying { 3 } else if f.bench { -2 } else { 1 }
        }
        "elogio_general" => {
            if f.bench { 0 } else { 1 }
        }
        "exigir_mas" => {
            if f.flying && f.morale >= 60.0 { 1 } else if f.morale < 45.0 { -2 } else { 0 }
        }
        "directo_dato" => {
            if f.morale < 35.0 { -3 } else if f.flying && !f.cards { -3 } else if f.low_form || f.cards { 3 } else { 0 }
        }
        "escuchar" | "escuchar_postura" => {
            if f.morale < 45.0 { 3 } else if f.low_form || f.bench { 2 } else { 1 }
        }
        "presion" => {
            if f.morale < 45.0 || (f.flying && !f.cards) { -3 } else if f.low_form || f.cards { 1 } else { -1 }
        }
        "confianza" => {
            if f.morale < 45.0 || ctx.injured_any { 3 } else if f.morale > 85.0 { 1 } else { 2 }
        }
        "reto" => {
            if matches!(ctx.squad_role, Some(0) | Some(1)) && f.morale >= 55.0 {
                2
            } else if f.morale < 45.0 || f.bench {
                -1
            } else {
                1
            }
        }
        "apoyo" => {
            if ctx.injured_any { 3 } else if f.morale < 45.0 { 2 } else { 1 }
        }
        "compromiso_concreto" => {
            if f.bench { 3 } else if ctx.minutes_14d >= 240 { 1 } else { 2 }
        }
        "oportunidad_pronto" => {
            if f.bench { 0 } else { 1 }
        }
        "ganatelo" => {
            if f.bench && f.morale < 50.0 { -2 } else if f.young_ambitious { 1 } else { 0 }
        }

        "acuerdo_renovar" => {
            if f.expiring { 3 } else { 1 }
        }
        "acuerdo_revisar" => {
            if f.expiring { 2 } else { 1 }
        }
        "sin_compromiso" => {
            if f.expiring { -3 } else { -1 }
        }
        "escuchar_salida" => 2,
        "convencer_quedarse" => {
            if f.bench { -1 } else if f.morale >= 55.0 { 2 } else { 0 }
        }
        "aceptar_salida" => {
            if ctx.transfer_listed || f.bench { 3 } else { 1 }
        }
        "subir_clausula" => {
            if ctx.release_clause.map(|c| c > 0).unwrap_or(false) { 2 } else { 0 }
        }
        "mantener_clausula" => 1,
        "presion_clausula" => -3,
        "cesion_con_minutos" => {
            if ctx.loan_listed || f.bench { 3 } else { -2 }
        }
        "quedarte_competir" => {
            if f.playing { 2 } else { -1 }
        }
        "cesion_presion" => {
            if f.morale < 45.0 { -3 } else { -1 }
        }
        "sinceridad" => {
            if ctx.transfer_listed || ctx.loan_listed {
                3
            } else if f.bench || f.expiring {
                2
            } else {
                -2
            }
        }
        "presion_salida" => {
            if f.playing && !ctx.transfer_listed {
                -3
            } else if f.morale < 40.0 {
                -2
            } else if ctx.transfer_listed {
                1
            } else {
                0
            }
        }
        "proyecto" => {
            if ctx.transfer_listed || f.bench {
                -2
            } else if matches!(ctx.squad_role, Some(0) | Some(1)) && f.playing {
                3
            } else {
                1
            }
        }
        "oferta_economica" => {
            let base = if uplift >= 1.15 {
                3
            } else if uplift >= 1.05 {
                2
            } else if uplift < 1.0 {
                -2
            } else {
                0
            };
            let promise_penalty = match &state.clause_offer {
                Some(o) if o.kind == "promise_renewal" => 1,
                _ => 0,
            };
            base - promise_penalty
        }
        "presion_contractual" => {
            if f.young_ambitious {
                -3
            } else if f.morale < 45.0 {
                -2
            } else if f.veteran {
                0
            } else {
                -1
            }
        }
        // Segunda decisión
        "t1_compromiso" => match state.topic.as_str() {
            "promise_minutes" => {
                if f.bench { 3 } else { 2 }
            }
            "clause_stay" => match &state.clause_offer {
                Some(o) if o.kind == "promise_renewal" => 1,
                _ => 2,
            },
            "discuss_exit" => {
                if ctx.transfer_listed || f.bench { 2 } else { 0 }
            }
            "warn" => 2,
            _ => 2,
        },
        "t1_apoyo" => {
            if ctx.injured_any || f.morale < 45.0 { 2 } else { 1 }
        }
        "t1_presion" => match state.topic.as_str() {
            "clause_stay" => {
                if f.young_ambitious { -3 } else { -2 }
            }
            "warn" | "motivate" => {
                if f.morale < 45.0 || (f.flying && !f.cards) { -3 } else if f.low_form { 1 } else { -1 }
            }
            "promise_minutes" => {
                if f.bench && f.morale < 50.0 { -2 } else { 0 }
            }
            _ => -1,
        },
        // Cierre
        "cierre_cercano" => {
            if f.morale < 45.0 || state.rapport < 0 { 2 } else { 1 }
        }
        "cierre_exigente" => {
            if state.topic == "clause_stay" {
                if f.morale >= 75.0 { 0 } else { -1 }
            } else if ctx.injured_any || f.bench {
                -2
            } else if f.playing {
                2
            } else {
                0
            }
        }
        "cierre_breve" => {
            if state.topic == "clause_stay" {
                1 // respeto a su decisión
            } else if state.rapport < 0 {
                -1
            } else {
                0
            }
        }
        _ => 0,
    };
    points.clamp(-3, 3)
}

fn reaction_line(state: &ConversationState, points: i64, rng: &mut Rng) -> String {
    let ctx = &state.ctx;
    let f = flags(ctx);
    let dato = if f.bench {
        format!("solo he jugado {}' en 14 días", ctx.minutes_14d)
    } else if let Some(r) = ctx.recent_rating {
        format!("mi nota media reciente es {r:.2}")
    } else {
        format!("llevo {} partidos esta temporada", ctx.apps)
    };
    if points >= 2 {
        pick(rng, &[
            "Eso es lo que necesitaba escuchar, míster.",
            "Vale, así sí. Me gusta que lo hablemos claro.",
            "De acuerdo, míster. Me convence tu planteamiento.",
        ])
        .to_string()
    } else if points == 1 {
        pick(rng, &[
            "Vale, míster. Lo tengo en cuenta.",
            "De acuerdo. Sigamos hablando.",
            "Entendido. ¿Y qué más?",
        ])
        .to_string()
    } else if points == 0 {
        format!("Ya... pero ten en cuenta que {dato}. Necesito algo más concreto.")
    } else if points == -1 {
        format!("No me convence del todo, míster. Al fin y al cabo, {dato}.")
    } else {
        pick(rng, &[
            "Eso no me ayuda nada, míster. Así no vamos a entendernos.",
            "Sinceramente, esperaba otra cosa de esta conversación.",
            "Si esa es tu postura, tendré que pensar en mi futuro.",
        ])
        .to_string()
    }
}

/// Ánimo visible del jugador durante la conversación.
pub fn conversation_mood(state: &ConversationState) -> &'static str {
    if state.turn == 0 && state.choices.is_empty() {
        let morale = state.ctx.morale.unwrap_or(65.0);
        if morale >= 70.0 {
            "abierto"
        } else if morale >= 45.0 {
            "neutral"
        } else {
            "molesto"
        }
    } else if state.rapport >= 4 {
        "receptivo"
    } else if state.rapport >= 1 {
        "abierto"
    } else if state.rapport >= -2 {
        "escéptico"
    } else {
        "molesto"
    }
}

pub fn new_conversation(
    topic: &str,
    ctx: TalkContext,
    prior_talks_30d: i64,
    seed: u64,
    clause_offer: Option<ClauseStayOffer>,
    buyer_team_id: Option<i64>,
    baseline_minutes: i64,
    baseline_matches: i64,
) -> ConversationState {
    let opening = opening_line(&ctx, topic, clause_offer.as_ref());
    ConversationState {
        topic: topic.to_string(),
        turn: 0,
        rapport: 0,
        choices: Vec::new(),
        transcript: vec![ConversationLine {
            speaker: "player".to_string(),
            text: opening,
        }],
        ctx,
        prior_talks_30d,
        seed,
        clause_offer,
        buyer_team_id,
        baseline_minutes,
        baseline_matches,
        resolution: None,
    }
}

fn resolve_conversation(state: &ConversationState) -> ConversationResolution {
    let ctx = &state.ctx;
    if state.topic == "clause_stay" {
        let offer = state.clause_offer.as_ref().expect("oferta de cláusula");
        // La conversación modula la probabilidad (±12) sobre la base de
        // contexto+oferta; la tirada es la misma semilla anti-reroll.
        let adj = (state.rapport * 2).clamp(-12, 12);
        let score = clause_stay_score(ctx, offer) + adj;
        let out = evaluate_clause_stay_with_score(ctx, offer, state.seed, score);
        let delta = (out.morale_delta + (state.rapport as f64 / 3.0).round() as i64).clamp(-8, 14);
        return ConversationResolution {
            outcome: out.outcome,
            morale_delta: delta,
            reply: out.reply,
            context_note: format!(
                "{} Conversación: rapport {:+} ({} a la probabilidad de quedarse).",
                out.context_note,
                state.rapport,
                if adj >= 0 { format!("+{adj}") } else { format!("{adj}") }
            ),
            promise_target_minutes: None,
            stays: Some(out.stays),
            stay_score: Some(out.stay_score),
            new_clause: Some(out.new_clause),
        };
    }
    let base = evaluate_talk(ctx, &state.topic, state.prior_talks_30d, state.seed);
    let adj = (state.rapport as f64 / 2.0).round() as i64;
    let delta = (base.morale_delta + adj).clamp(-12, 12);
    let outcome = if delta >= 3 {
        "positive"
    } else if delta <= -3 {
        "negative"
    } else {
        "neutral"
    };
    // La promesa de minutos solo queda registrada si el mánager se
    // comprometió de verdad en la conversación y no salió mal.
    let committed = state
        .choices
        .iter()
        .any(|c| c == "compromiso_concreto" || c == "t1_compromiso");
    let (promise_target, promise_note) = if state.topic == "promise_minutes" {
        if committed && delta > -3 {
            (base.promise_target_minutes, String::new())
        } else if committed {
            (None, " La conversación salió mal: no se registra promesa.".to_string())
        } else {
            (None, " No te comprometiste con minutos concretos: no queda promesa registrada.".to_string())
        }
    } else {
        (None, String::new())
    };
    ConversationResolution {
        outcome: outcome.to_string(),
        morale_delta: delta,
        reply: base.reply,
        context_note: format!(
            "{} Conversación: rapport {:+} ({} a la moral).{}",
            base.context_note,
            state.rapport,
            if adj >= 0 { format!("+{adj}") } else { format!("{adj}") },
            promise_note
        ),
        promise_target_minutes: promise_target,
        stays: None,
        stay_score: None,
        new_clause: None,
    }
}

/// Aplica la elección del mánager: añade su línea, la reacción del jugador
/// y, tras la tercera decisión, la resolución con consecuencias.
pub fn conversation_reply(
    mut state: ConversationState,
    option_id: &str,
) -> Result<ConversationState, String> {
    if state.resolution.is_some() {
        return Err("La conversación ya está resuelta.".to_string());
    }
    let options = conversation_options(&state);
    let chosen = options
        .iter()
        .find(|o| o.id == option_id)
        .ok_or_else(|| "Esa respuesta no está entre las opciones ofrecidas.".to_string())?
        .clone();
    let points = score_choice(&state, option_id);
    state.rapport += points;
    state.choices.push(option_id.to_string());
    state.transcript.push(ConversationLine {
        speaker: "manager".to_string(),
        text: chosen.label,
    });
    let mut rng = Rng::new(state.seed ^ ((state.turn as u64 + 1).wrapping_mul(0x9E37_79B9)));
    let reaction = reaction_line(&state, points, &mut rng);
    state.turn += 1;
    if state.turn >= CONVERSATION_TURNS {
        let resolution = resolve_conversation(&state);
        state.transcript.push(ConversationLine {
            speaker: "player".to_string(),
            text: format!("{} {}", reaction, resolution.reply),
        });
        state.resolution = Some(resolution);
    } else {
        state.transcript.push(ConversationLine {
            speaker: "player".to_string(),
            text: reaction,
        });
    }
    Ok(state)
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

    fn play_conversation(mut st: ConversationState, choices: [&str; 3]) -> ConversationState {
        for c in choices {
            st = conversation_reply(st, c).expect("opción válida");
        }
        st
    }

    #[test]
    fn conversation_good_path_beats_bad_path_for_bench_player() {
        let mut bench = ctx();
        bench.minutes_14d = 0;
        bench.apps = 1;
        bench.morale = Some(40.0);
        bench.squad_role = Some(3);
        let good = play_conversation(
            new_conversation("promise_minutes", bench.clone(), 0, 7, None, None, 100, 2),
            ["compromiso_concreto", "t1_compromiso", "cierre_cercano"],
        );
        let bad = play_conversation(
            new_conversation("promise_minutes", bench, 0, 7, None, None, 100, 2),
            ["ganatelo", "t1_presion", "cierre_exigente"],
        );
        let g = good.resolution.clone().unwrap();
        let b = bad.resolution.clone().unwrap();
        assert!(g.morale_delta > b.morale_delta, "buen camino {g:?} vs malo {b:?}");
        assert_eq!(g.promise_target_minutes, Some(120), "compromiso registra promesa por rol");
        assert_eq!(b.promise_target_minutes, None, "sin compromiso no hay promesa");
        assert_eq!(good.transcript.len(), 7, "apertura + 3 decisiones con reacción");
        assert!(conversation_options(&good).is_empty());
    }

    #[test]
    fn conversation_warn_listening_beats_pressure_when_morale_low() {
        let mut sad = ctx();
        sad.morale = Some(30.0);
        sad.recent_rating = Some(6.0);
        sad.minutes_14d = 180;
        let listen = play_conversation(
            new_conversation("warn", sad.clone(), 0, 8, None, None, 0, 0),
            ["escuchar", "t1_apoyo", "cierre_cercano"],
        );
        let pressure = play_conversation(
            new_conversation("warn", sad, 0, 8, None, None, 0, 0),
            ["presion", "t1_presion", "cierre_breve"],
        );
        assert!(
            listen.resolution.unwrap().morale_delta > pressure.resolution.unwrap().morale_delta,
            "escuchar a un jugador tocado debe salir mejor que presionarle"
        );
    }

    #[test]
    fn conversation_rejects_unoffered_option_and_replay() {
        let st = new_conversation("motivate", ctx(), 0, 9, None, None, 0, 0);
        assert!(conversation_reply(st.clone(), "presion_contractual").is_err());
        let done = play_conversation(st, ["confianza", "t1_apoyo", "cierre_cercano"]);
        assert!(conversation_reply(done, "confianza").is_err(), "resuelta no se rejugada");
    }

    #[test]
    fn clause_conversation_rapport_moves_stay_score_deterministically() {
        let mut happy = ctx();
        happy.morale = Some(80.0);
        happy.minutes_14d = 270;
        happy.squad_role = Some(1);
        happy.wage = Some(80_000);
        happy.age = Some(28);
        let offer = clause_offer("renewal");
        let base_score = clause_stay_score(&happy, &offer);
        let good = play_conversation(
            new_conversation("clause_stay", happy.clone(), 0, 42, Some(offer.clone()), Some(241), 0, 0),
            ["proyecto", "t1_compromiso", "cierre_cercano"],
        );
        let bad = play_conversation(
            new_conversation("clause_stay", happy.clone(), 0, 42, Some(offer.clone()), Some(241), 0, 0),
            ["presion_contractual", "t1_presion", "cierre_exigente"],
        );
        let g = good.resolution.clone().unwrap();
        let b = bad.resolution.clone().unwrap();
        assert!(g.stay_score.unwrap() > base_score, "buena conversación sube la probabilidad");
        assert!(b.stay_score.unwrap() < base_score, "presionar baja la probabilidad");
        // Determinista: repetir las mismas decisiones da el mismo desenlace.
        let again = play_conversation(
            new_conversation("clause_stay", happy, 0, 42, Some(offer), Some(241), 0, 0),
            ["proyecto", "t1_compromiso", "cierre_cercano"],
        );
        assert_eq!(again.resolution.unwrap().stays, g.stays);
        assert!(g.reply.len() > 10 && b.reply.len() > 10);
    }

    #[test]
    fn clause_conversation_cannot_save_listed_bench_with_pressure() {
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
        offer.offered_wage = 80_000;
        offer.buyer_ovr = Some(88);
        offer.user_team_ovr = Some(80);
        let mut stays = 0;
        for seed in 0..50_u64 {
            let st = play_conversation(
                new_conversation("clause_stay", unhappy.clone(), 0, seed, Some(offer.clone()), Some(241), 0, 0),
                ["presion_contractual", "t1_presion", "cierre_exigente"],
            );
            if st.resolution.unwrap().stays == Some(true) {
                stays += 1;
            }
        }
        assert!(stays <= 5, "transferible sin minutos presionado sale casi siempre: {stays}/50");
    }

    #[test]
    fn new_talk_topics_use_context() {
        let mut expiring = ctx();
        expiring.contract_until = Some(2026);
        assert!(evaluate_talk(&expiring, "contract_future", 0, 1).morale_delta > 0);
        let mut bench = ctx();
        bench.minutes_14d = 0;
        bench.apps = 0;
        bench.morale = Some(38.0);
        assert!(evaluate_talk(&bench, "loan_discuss", 0, 1).morale_delta > 0);
        assert_eq!(evaluate_talk(&bench, "request_exit", 0, 1).outcome, "neutral");
        let mut clause = ctx();
        clause.release_clause = Some(80_000_000);
        assert!(evaluate_talk(&clause, "clause_discuss", 0, 1).reply.contains("80000000"));
        for topic in ["contract_future", "request_exit", "clause_discuss", "loan_discuss"] {
            let st = new_conversation(topic, bench.clone(), 0, 5, None, None, 0, 0);
            assert_eq!(conversation_options(&st).len(), 3, "{topic}");
        }
    }

}
