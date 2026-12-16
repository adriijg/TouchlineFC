//! Motor puro de rueda de prensa (pre/post partido), estilo Football
//! Manager: la prensa pregunta citando solo datos que constan en
//! `PressContext`, el mánager responde en 3 decisiones eligiendo tono y
//! cada respuesta mueve tres frentes (directiva, afición, vestuario)
//! según el contexto real: clasificación propia y del rival, racha,
//! bajas, goleador, ventana de mercado y resultado si ya se jugó.
//!
//! Coherencias buscadas: proteger al vestuario tras una derrota sube el
//! vestuario pero puede sonar a excusa ante la afición; la arrogancia
//! ante un rival mejor clasificado o tras perder rebota; elogiar a la
//! afición sube la afición; criticar a la plantilla en público baja el
//! vestuario; la prudencia gusta a la directiva. Si un dato no consta,
//! la pregunta es genérica y no se afirma nada sobre él.
//! Determinista con `seed` (variantes de reacción de la prensa).

use serde::{Deserialize, Serialize};

use crate::engine::rng::Rng;
use crate::engine::talks::{ConversationLine, ConversationOption};

pub const PRESS_TURNS: i64 = 3;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PressContext {
    /// "pre" | "post"
    pub kind: String,
    pub season_label: String,
    pub in_game_date: String,
    pub match_date_int: i64,
    pub comp_name: String,
    pub opponent_name: String,
    pub is_home: bool,
    pub user_team_name: String,
    pub user_goals: Option<i64>,
    pub opp_goals: Option<i64>,
    pub league_position: Option<i64>,
    pub league_teams: Option<i64>,
    pub opponent_position: Option<i64>,
    /// Racha reciente tal como consta (p. ej. "VVEDE" o "WWDLL"); puede
    /// venir vacía si no consta.
    pub recent_form: String,
    pub injured_count: i64,
    pub top_scorer_name: String,
    pub top_scorer_goals: i64,
    /// `None` = no consta si la ventana está abierta.
    pub transfer_window_open: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PressResolution {
    /// "positive" | "neutral" | "negative"
    pub outcome: String,
    pub board_delta: i64,
    pub fans_delta: i64,
    pub squad_delta: i64,
    pub headline: String,
    pub context_note: String,
}

/// Estado completo de la rueda de prensa; se persiste en JSON para poder
/// reanudarla sin reroll.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PressState {
    pub ctx: PressContext,
    /// Siguiente decisión (0..3); 3 = resuelta.
    pub turn: i64,
    pub rapport: i64,
    pub board: i64,
    pub fans: i64,
    pub squad: i64,
    pub choices: Vec<String>,
    pub transcript: Vec<ConversationLine>,
    pub seed: u64,
    pub resolution: Option<PressResolution>,
}

// ---------------------------------------------------------------------------
// Lectura del contexto
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MatchResult {
    Win,
    Draw,
    Loss,
    Unknown,
}

struct Flags {
    post: bool,
    result: MatchResult,
    /// Diferencia de goles a favor (0 si no consta el marcador).
    margin: i64,
    good_form: bool,
    bad_form: bool,
    has_form: bool,
    many_injured: bool,
    opponent_stronger: bool,
    user_stronger: bool,
    /// Zona alta de la tabla (top 4 si consta posición).
    near_top: bool,
    /// Zona baja (últimos 3 si constan posición y nº de equipos).
    near_bottom: bool,
    has_scorer: bool,
}

fn form_wins_losses(form: &str) -> (i64, i64) {
    let upper: Vec<char> = form.chars().map(|c| c.to_ascii_uppercase()).collect();
    // Formato inglés (W/D/L) si aparece W o L; si no, español (V/E/D,
    // donde D es derrota).
    let english = upper.iter().any(|c| *c == 'W' || *c == 'L');
    let mut wins = 0;
    let mut losses = 0;
    for c in upper {
        match c {
            'V' | 'W' => wins += 1,
            'L' => losses += 1,
            'D' if !english => losses += 1,
            _ => {}
        }
    }
    (wins, losses)
}

fn flags(ctx: &PressContext) -> Flags {
    let (result, margin) = match (ctx.user_goals, ctx.opp_goals) {
        (Some(u), Some(o)) => (
            if u > o {
                MatchResult::Win
            } else if u < o {
                MatchResult::Loss
            } else {
                MatchResult::Draw
            },
            u - o,
        ),
        _ => (MatchResult::Unknown, 0),
    };
    let (wins, losses) = form_wins_losses(&ctx.recent_form);
    Flags {
        post: ctx.kind == "post",
        result,
        margin,
        good_form: wins >= 3 || wins - losses >= 2,
        bad_form: losses >= 3 || losses - wins >= 2,
        has_form: !ctx.recent_form.trim().is_empty(),
        many_injured: ctx.injured_count >= 3,
        opponent_stronger: match (ctx.league_position, ctx.opponent_position) {
            (Some(user), Some(opp)) => opp < user,
            _ => false,
        },
        user_stronger: match (ctx.league_position, ctx.opponent_position) {
            (Some(user), Some(opp)) => user < opp,
            _ => false,
        },
        near_top: ctx.league_position.map(|p| p <= 4).unwrap_or(false),
        near_bottom: match (ctx.league_position, ctx.league_teams) {
            (Some(p), Some(teams)) => teams > 0 && p > teams - 3,
            _ => false,
        },
        has_scorer: !ctx.top_scorer_name.trim().is_empty(),
    }
}

fn opponent_label(ctx: &PressContext) -> String {
    if ctx.opponent_name.trim().is_empty() {
        "el rival".to_string()
    } else {
        ctx.opponent_name.clone()
    }
}

fn team_label(ctx: &PressContext) -> String {
    if ctx.user_team_name.trim().is_empty() {
        "el equipo".to_string()
    } else {
        ctx.user_team_name.clone()
    }
}

fn position_phrase(ctx: &PressContext) -> Option<String> {
    ctx.league_position.map(|pos| match ctx.league_teams {
        Some(teams) if teams > 0 => format!("{pos}º de {teams}"),
        _ => format!("{pos}º"),
    })
}

fn score_phrase(ctx: &PressContext) -> Option<String> {
    match (ctx.user_goals, ctx.opp_goals) {
        (Some(u), Some(o)) => Some(format!("{u}-{o}")),
        _ => None,
    }
}

fn scorer_phrase(ctx: &PressContext) -> String {
    if ctx.top_scorer_goals > 0 {
        format!(
            "{} ({} gol{})",
            ctx.top_scorer_name,
            ctx.top_scorer_goals,
            if ctx.top_scorer_goals == 1 { "" } else { "es" }
        )
    } else {
        ctx.top_scorer_name.clone()
    }
}

// ---------------------------------------------------------------------------
// Preguntas de la prensa (solo datos que constan)
// ---------------------------------------------------------------------------

fn question(ctx: &PressContext, turn: i64) -> String {
    let f = flags(ctx);
    let rival = opponent_label(ctx);
    let equipo = team_label(ctx);
    let comp = if ctx.comp_name.trim().is_empty() {
        String::new()
    } else {
        format!(" de {}", ctx.comp_name)
    };
    if !f.post {
        match turn {
            0 => {
                let venue = if ctx.is_home { "en casa" } else { "fuera de casa" };
                let mut q = format!(
                    "Se viene el partido{comp} contra {rival}, {venue}. ¿Con qué ambición afronta {equipo} el encuentro?"
                );
                if let (Some(pos), Some(opp_pos)) =
                    (position_phrase(ctx), ctx.opponent_position)
                {
                    q.push_str(&format!(
                        " Vais {pos} y {rival} va {opp_pos}º."
                    ));
                } else if let Some(pos) = position_phrase(ctx) {
                    q.push_str(&format!(" Vais {pos} en la clasificación."));
                }
                q
            }
            1 => {
                if ctx.injured_count > 0 {
                    format!(
                        "Tenéis {} baja{} por lesión. ¿Hasta qué punto condiciona eso el partido contra {rival}?",
                        ctx.injured_count,
                        if ctx.injured_count == 1 { "" } else { "s" }
                    )
                } else if f.has_form {
                    format!(
                        "Vuestra racha reciente es {} (de más antiguo a más reciente). ¿Cómo llega el equipo de confianza?",
                        ctx.recent_form.trim()
                    )
                } else {
                    "¿Cómo llega la plantilla a este partido, en lo físico y en lo anímico?"
                        .to_string()
                }
            }
            _ => match ctx.transfer_window_open {
                Some(true) => "La ventana de fichajes está abierta. ¿Necesita la plantilla refuerzos o confía en lo que tiene?".to_string(),
                Some(false) => "La ventana de fichajes está cerrada. ¿Está contento con la plantilla que tiene hasta la próxima ventana?".to_string(),
                None => {
                    if let Some(pos) = position_phrase(ctx) {
                        format!(
                            "Vais {pos}. ¿Qué objetivo se marca {equipo} y qué le dice a la afición?"
                        )
                    } else {
                        format!(
                            "¿Qué objetivo se marca {equipo} y qué mensaje le manda a la afición?"
                        )
                    }
                }
            },
        }
    } else {
        match turn {
            0 => match (score_phrase(ctx), f.result) {
                (Some(score), MatchResult::Win) => format!(
                    "Victoria {score} ante {rival}{comp}. ¿Qué lectura hace del partido?"
                ),
                (Some(score), MatchResult::Loss) => format!(
                    "Derrota {score} ante {rival}{comp}. ¿Qué ha fallado hoy?"
                ),
                (Some(score), _) => format!(
                    "Empate {score} ante {rival}{comp}. ¿Sabe a poco o a mucho?"
                ),
                (None, _) => format!(
                    "Acaba de terminar el partido{comp} contra {rival}. ¿Qué lectura hace del encuentro?"
                ),
            },
            1 => {
                if f.has_scorer {
                    format!(
                        "{} es vuestro máximo goleador. ¿Cuánto depende {equipo} de su acierto?",
                        scorer_phrase(ctx)
                    )
                } else if f.has_form {
                    format!(
                        "Con la racha reciente que lleváis ({}), ¿en qué punto está el equipo?",
                        ctx.recent_form.trim()
                    )
                } else {
                    "¿Cómo valora la actuación del equipo más allá del marcador?".to_string()
                }
            }
            _ => {
                if let Some(pos) = position_phrase(ctx) {
                    format!(
                        "Vais {pos}. ¿Cuál es el siguiente paso y qué le dice a la afición?"
                    )
                } else {
                    "¿Cuál es el siguiente paso del equipo y qué mensaje le manda a la afición?"
                        .to_string()
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Opciones del mánager y sus efectos
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct Effect {
    rapport: i64,
    board: i64,
    fans: i64,
    squad: i64,
}

fn effect(rapport: i64, board: i64, fans: i64, squad: i64) -> Effect {
    Effect {
        rapport,
        board,
        fans,
        squad,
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

/// Opciones (con su efecto) para el turno actual. Ids estables por turno.
fn options_with_effects(state: &PressState) -> Vec<(ConversationOption, Effect)> {
    if state.resolution.is_some() || state.turn >= PRESS_TURNS {
        return Vec::new();
    }
    let ctx = &state.ctx;
    let f = flags(ctx);
    let rival = opponent_label(ctx);
    if !f.post {
        match state.turn {
            0 => vec![
                (
                    opt(
                        "pre_t0_ambicioso",
                        format!("Salimos a ganar a {rival}. Este equipo no se achica ante nadie."),
                        "Ambicioso",
                        "Confianza máxima en público",
                    ),
                    // Arrogancia ante un rival mejor clasificado rebota;
                    // con la tabla o la racha a favor, la afición lo compra.
                    if f.opponent_stronger {
                        effect(-2, -1, -1, 1)
                    } else if f.user_stronger || f.good_form {
                        effect(2, 0, 2, 1)
                    } else {
                        effect(1, 0, 1, 1)
                    },
                ),
                (
                    opt(
                        "pre_t0_prudente",
                        format!(
                            "Respeto máximo a {rival}. Será un partido muy exigente y hay que hacerlo todo bien."
                        ),
                        "Prudente",
                        "Respeto al rival, sin vender humo",
                    ),
                    // La prudencia gusta a la directiva; si vais por
                    // delante del rival, a la afición le sabe a poco.
                    if f.opponent_stronger {
                        effect(2, 2, 0, 1)
                    } else if f.user_stronger {
                        effect(1, 1, -1, 0)
                    } else {
                        effect(1, 2, 0, 1)
                    },
                ),
                (
                    opt(
                        "pre_t0_desviar_presion",
                        "La presión es para ellos. Nosotros, a lo nuestro: competir y proteger a los nuestros."
                            .to_string(),
                        "Desviar presión",
                        "Quita foco a la plantilla",
                    ),
                    if f.bad_form {
                        // Con mala racha suena a excusa anticipada.
                        effect(0, 1, -1, 2)
                    } else {
                        effect(1, 1, 0, 2)
                    },
                ),
            ],
            1 => {
                let protector_label = if ctx.injured_count > 0 {
                    "Las bajas duelen, pero confío plenamente en los que están. No busco excusas y el vestuario lo sabe."
                        .to_string()
                } else if f.bad_form {
                    "La racha no refleja el trabajo del vestuario. Confío en mis jugadores y saldremos de esta juntos."
                        .to_string()
                } else {
                    "El vestuario está unido y convencido. Confío plenamente en mis jugadores."
                        .to_string()
                };
                vec![
                    (
                        opt(
                            "pre_t1_protector",
                            protector_label,
                            "Protector del vestuario",
                            "Defiende a la plantilla en público",
                        ),
                        if f.many_injured || f.bad_form {
                            // Protege al grupo, pero parte de la afición
                            // lo lee como excusa.
                            effect(1, 0, -1, 2)
                        } else {
                            effect(2, 0, 1, 2)
                        },
                    ),
                    (
                        opt(
                            "pre_t1_exigente",
                            "No hay excusas: los que salgan tienen que dar mucho más. El nivel tiene que subir ya."
                                .to_string(),
                            "Exigente",
                            "Toque público a la plantilla",
                        ),
                        // Criticar a la plantilla en público baja el
                        // vestuario, más con bajas o mala racha; la
                        // afición agradece la mano dura.
                        if f.many_injured || f.bad_form {
                            effect(0, 0, 1, -2)
                        } else {
                            effect(1, 1, 1, -1)
                        },
                    ),
                    (
                        opt(
                            "pre_t1_prudente",
                            "Sabemos dónde estamos y trabajamos con un plan claro, partido a partido, sin dramatizar."
                                .to_string(),
                            "Prudente",
                            "Plan y calma ante la prensa",
                        ),
                        if f.bad_form {
                            effect(1, 2, 0, 1)
                        } else {
                            effect(2, 2, 1, 1)
                        },
                    ),
                ]
            }
            _ => match ctx.transfer_window_open {
                Some(open) => vec![
                    (
                        opt(
                            "pre_t2_pedir_refuerzos",
                            "Necesitamos refuerzos si queremos competir de verdad. El club tiene que dar un paso."
                                .to_string(),
                            "Exigente con el club",
                            "Presión pública por fichajes",
                        ),
                        if open {
                            // La afición lo celebra; la directiva y la
                            // plantilla actual, no tanto.
                            effect(1, -2, 2, -1)
                        } else {
                            // Pedir fichajes con la ventana cerrada solo
                            // genera ruido.
                            effect(-2, -2, -1, -1)
                        },
                    ),
                    (
                        opt(
                            "pre_t2_confianza_plantilla",
                            "Confío en esta plantilla. Con los que estamos podemos competir y no miro fuera."
                                .to_string(),
                            "Protector del vestuario",
                            "Cierra la puerta al mercado",
                        ),
                        if f.bad_form || f.many_injured {
                            effect(0, 1, -1, 2)
                        } else {
                            effect(1, 1, 0, 2)
                        },
                    ),
                    (
                        opt(
                            "pre_t2_prudente_mercado",
                            "Solo incorporaremos si mejora lo que hay y encaja en el plan del club. Sin prisas ni locuras."
                                .to_string(),
                            "Prudente",
                            "Mercado con cabeza",
                        ),
                        if open {
                            effect(2, 2, 1, 1)
                        } else {
                            effect(1, 2, 0, 1)
                        },
                    ),
                ],
                None => vec![
                    (
                        opt(
                            "pre_t2_elogiar_aficion",
                            if ctx.is_home {
                                "Nuestra afición en casa es un jugador más. Con su empuje, este equipo compite contra cualquiera."
                                    .to_string()
                            } else {
                                "A la afición que nos sigue fuera de casa solo puedo darle las gracias. Jugamos también por ellos."
                                    .to_string()
                            },
                            "Elogiar a la afición",
                            "Guiño directo a la grada",
                        ),
                        effect(2, 0, 2, 1),
                    ),
                    (
                        opt(
                            "pre_t2_ambicion_objetivo",
                            "El objetivo es ambicioso y no lo escondo: queremos estar arriba y pelear por todo lo que podamos."
                                .to_string(),
                            "Ambicioso",
                            "Sube el listón en público",
                        ),
                        if f.near_bottom || f.bad_form {
                            // Prometer arriba desde abajo o en mala
                            // racha suena a humo.
                            effect(-2, -1, -1, -1)
                        } else if f.near_top || f.good_form {
                            effect(2, 0, 2, 1)
                        } else {
                            effect(1, -1, 1, 1)
                        },
                    ),
                    (
                        opt(
                            "pre_t2_prudente_objetivo",
                            "El objetivo se construye partido a partido. Prometo trabajo y compromiso, no titulares."
                                .to_string(),
                            "Prudente",
                            "Sin promesas grandilocuentes",
                        ),
                        if f.near_top {
                            // Arriba, la afición quiere algo más de ambición.
                            effect(1, 2, 0, 1)
                        } else {
                            effect(2, 2, 1, 1)
                        },
                    ),
                ],
            },
        }
    } else {
        match state.turn {
            0 => {
                let (protector_label, protector_effect) = match f.result {
                    MatchResult::Win => (
                        "El mérito es de los jugadores. Han hecho un partido enorme y estoy orgulloso de ellos."
                            .to_string(),
                        effect(2, 1, 1, 2),
                    ),
                    MatchResult::Draw => (
                        "El equipo ha competido y ha dado la cara. Me quedo con la actitud del vestuario."
                            .to_string(),
                        effect(1, 1, 0, 2),
                    ),
                    MatchResult::Loss => (
                        "La responsabilidad es mía. Los jugadores han dado lo que tenían y no voy a señalar a nadie."
                            .to_string(),
                        // Proteger tras perder sube el vestuario; si la
                        // derrota es dura, la afición lo lee como excusa.
                        if f.margin <= -3 {
                            effect(0, 1, -2, 2)
                        } else {
                            effect(1, 1, -1, 2)
                        },
                    ),
                    MatchResult::Unknown => (
                        "Me quedo con la actitud del vestuario. Este grupo compite siempre."
                            .to_string(),
                        effect(1, 1, 0, 2),
                    ),
                };
                let (exigente_label, exigente_effect) = match f.result {
                    MatchResult::Win => (
                        "Hemos ganado, pero hay cosas que corregir. No podemos conformarnos con esto."
                            .to_string(),
                        effect(0, 1, 0, -1),
                    ),
                    MatchResult::Loss => (
                        "Esto no es aceptable. Hay jugadores que tienen que dar mucho más si quieren seguir contando."
                            .to_string(),
                        // Mano dura: la afición la compra, el vestuario
                        // se resiente por la crítica pública.
                        effect(0, 0, 1, -2),
                    ),
                    _ => (
                        "No me vale con competir: hay que dar un paso más y ser más exigentes con nosotros mismos."
                            .to_string(),
                        effect(0, 1, 1, -2),
                    ),
                };
                let (ambicioso_label, ambicioso_effect) = match f.result {
                    MatchResult::Win => (
                        format!(
                            "Hoy se ha visto de lo que es capaz este equipo. Que {rival} y los demás tomen nota."
                        ),
                        effect(1, -1, 2, 1),
                    ),
                    MatchResult::Loss => (
                        format!(
                            "Seguimos siendo mejor equipo que {rival}. Esto ha sido un accidente y lo corregiremos."
                        ),
                        // Arrogancia tras una derrota: rebota en los
                        // tres frentes.
                        effect(-3, -2, -2, -1),
                    ),
                    _ => (
                        "Este equipo está para más. Hoy se nos ha escapado, pero vamos a por todas."
                            .to_string(),
                        effect(0, -1, 1, 1),
                    ),
                };
                vec![
                    (
                        opt(
                            "post_t0_protector",
                            protector_label,
                            "Protector del vestuario",
                            "Asume y defiende a los suyos",
                        ),
                        protector_effect,
                    ),
                    (
                        opt(
                            "post_t0_exigente",
                            exigente_label,
                            "Exigente",
                            "Toque público a la plantilla",
                        ),
                        exigente_effect,
                    ),
                    (
                        opt(
                            "post_t0_ambicioso",
                            ambicioso_label,
                            "Ambicioso",
                            "Mensaje de superioridad",
                        ),
                        ambicioso_effect,
                    ),
                ]
            }
            1 => {
                let elogio_label = if f.has_scorer {
                    format!(
                        "{} está haciendo una temporada enorme, pero el gol es trabajo de todo el equipo.",
                        ctx.top_scorer_name
                    )
                } else if f.good_form {
                    "La racha es fruto del trabajo diario del vestuario. Están creyendo y se nota."
                        .to_string()
                } else {
                    "El vestuario trabaja bien aunque los resultados no siempre lo reflejen. Confío en ellos."
                        .to_string()
                };
                vec![
                    (
                        opt(
                            "post_t1_elogiar",
                            elogio_label,
                            "Elogiar al vestuario",
                            "Reconocimiento público",
                        ),
                        if f.has_scorer || f.good_form {
                            effect(2, 0, 1, 2)
                        } else if f.bad_form || f.result == MatchResult::Loss {
                            // Elogiar en mala racha protege al grupo pero
                            // la afición pide otra cosa.
                            effect(0, 0, -1, 2)
                        } else {
                            effect(1, 0, 1, 2)
                        },
                    ),
                    (
                        opt(
                            "post_t1_exigente",
                            "No podemos depender de rachas ni de un solo jugador. El nivel colectivo tiene que subir."
                                .to_string(),
                            "Exigente",
                            "Sube el listón en público",
                        ),
                        if f.bad_form || f.result == MatchResult::Loss {
                            effect(1, 1, 1, -2)
                        } else {
                            // Exigir tras ganar o en buena racha enfría
                            // al vestuario y a la grada.
                            effect(-1, 0, -1, -2)
                        },
                    ),
                    (
                        opt(
                            "post_t1_prudente",
                            "Ni euforia ni drama: analizamos, corregimos y seguimos el plan marcado."
                                .to_string(),
                            "Prudente",
                            "Equilibrio ante la prensa",
                        ),
                        if f.result == MatchResult::Loss {
                            effect(1, 2, 0, 1)
                        } else {
                            effect(2, 2, 1, 1)
                        },
                    ),
                ]
            }
            _ => vec![
                (
                    opt(
                        "post_t2_ambicion",
                        "El siguiente paso es mirar hacia arriba. Este equipo no se pone techo."
                            .to_string(),
                        "Ambicioso",
                        "Objetivo alto en público",
                    ),
                    match f.result {
                        MatchResult::Win => effect(2, -1, 2, 1),
                        MatchResult::Loss => {
                            if f.near_bottom || f.bad_form {
                                effect(-2, -2, -2, -1)
                            } else {
                                effect(-1, -1, -1, 0)
                            }
                        }
                        _ => effect(1, 0, 1, 1),
                    },
                ),
                (
                    opt(
                        "post_t2_prudente",
                        "El siguiente paso es el próximo partido. Partido a partido, sin vender humo a nadie."
                            .to_string(),
                        "Prudente",
                        "Plan y calma",
                    ),
                    effect(2, 2, 1, 1),
                ),
                (
                    opt(
                        "post_t2_elogiar_aficion",
                        if f.result == MatchResult::Loss {
                            "A la afición, gracias por estar incluso en días así. Les debemos una alegría y trabajaremos para dársela."
                                .to_string()
                        } else {
                            "La afición ha estado de diez otra vez. Este equipo juega también para ellos."
                                .to_string()
                        },
                        "Elogiar a la afición",
                        "Guiño directo a la grada",
                    ),
                    if f.result == MatchResult::Loss && f.margin <= -3 {
                        effect(1, 0, 1, 1)
                    } else {
                        effect(2, 0, 2, 1)
                    },
                ),
            ],
        }
    }
}

/// Opciones de respuesta para el turno actual; vacío si ya está resuelta.
pub fn press_options(state: &PressState) -> Vec<ConversationOption> {
    options_with_effects(state)
        .into_iter()
        .map(|(option, _)| option)
        .collect()
}

/// Ánimo visible de la sala de prensa según el rapport acumulado.
pub fn press_mood(state: &PressState) -> &'static str {
    match state.rapport {
        4.. => "receptivo",
        2..=3 => "abierto",
        -1..=1 => "neutral",
        -4..=-2 => "escéptico",
        _ => "molesto",
    }
}

// ---------------------------------------------------------------------------
// Flujo
// ---------------------------------------------------------------------------

fn pick<'a>(rng: &mut Rng, variants: &[&'a str]) -> &'a str {
    variants[(rng.below(variants.len() as i64) as usize).min(variants.len() - 1)]
}

fn reaction_line(rapport_points: i64, rng: &mut Rng) -> String {
    if rapport_points >= 2 {
        pick(
            rng,
            &[
                "Mensaje claro, míster.",
                "Se agradece la claridad.",
                "Titular hecho, míster.",
            ],
        )
        .to_string()
    } else if rapport_points == 1 {
        pick(
            rng,
            &[
                "Entendido, míster.",
                "Vale, tomamos nota.",
                "De acuerdo.",
            ],
        )
        .to_string()
    } else if rapport_points == 0 {
        pick(
            rng,
            &[
                "Ya... pero la afición querrá algo más concreto.",
                "No sé si eso convencerá a la grada, míster.",
                "Respuesta de manual, míster.",
            ],
        )
        .to_string()
    } else if rapport_points == -1 {
        pick(
            rng,
            &[
                "Eso puede no sentar bien en el vestuario, míster.",
                "Palabras que pueden volverse en su contra.",
                "La grada puede no comprarlo, míster.",
            ],
        )
        .to_string()
    } else {
        pick(
            rng,
            &[
                "Eso va a dar que hablar, y no precisamente bien.",
                "Titular polémico, míster. Veremos cómo cae.",
                "La sala se queda fría con esa respuesta.",
            ],
        )
        .to_string()
    }
}

fn headline(state: &PressState, outcome: &str) -> String {
    let ctx = &state.ctx;
    let f = flags(ctx);
    let equipo = team_label(ctx);
    let rival = opponent_label(ctx);
    let score = score_phrase(ctx);
    match (f.post, outcome) {
        (false, "positive") => {
            format!("Mensaje de confianza de {equipo} antes de medirse a {rival}")
        }
        (false, "negative") => {
            format!("Ruido en la sala de prensa de {equipo} antes de {rival}")
        }
        (false, _) => format!("{equipo} mide sus palabras antes de {rival}"),
        (true, "positive") => match (score, f.result) {
            (Some(s), MatchResult::Win) => {
                format!("{equipo} celebra el {s} ante {rival} y mira hacia arriba")
            }
            (Some(s), _) => format!("{equipo} cierra filas tras el {s} ante {rival}"),
            (None, _) => format!("Buen ambiente en {equipo} tras medirse a {rival}"),
        },
        (true, "negative") => match score {
            Some(s) => format!("Tensión en {equipo} tras el {s} ante {rival}"),
            None => format!("Tensión en la sala de prensa de {equipo}"),
        },
        (true, _) => match score {
            Some(s) => format!("{equipo} pasa página tras el {s} ante {rival}"),
            None => format!("{equipo} pasa página tras medirse a {rival}"),
        },
    }
}

fn context_note(state: &PressState) -> String {
    let ctx = &state.ctx;
    let f = flags(ctx);
    let mut datos: Vec<String> = Vec::new();
    if let Some(score) = score_phrase(ctx) {
        if f.post {
            datos.push(format!("marcador {score} ante {}", opponent_label(ctx)));
        }
    }
    if let Some(pos) = position_phrase(ctx) {
        datos.push(format!("posición {pos}"));
    }
    if let Some(opp_pos) = ctx.opponent_position {
        datos.push(format!("rival {opp_pos}º"));
    }
    if f.has_form {
        datos.push(format!("racha {}", ctx.recent_form.trim()));
    }
    if ctx.injured_count > 0 {
        datos.push(format!("{} baja(s) por lesión", ctx.injured_count));
    }
    if f.has_scorer {
        datos.push(format!("goleador {}", scorer_phrase(ctx)));
    }
    if let Some(open) = ctx.transfer_window_open {
        datos.push(
            if open {
                "ventana abierta".to_string()
            } else {
                "ventana cerrada".to_string()
            },
        );
    }
    let contexto = if datos.is_empty() {
        "sin datos de contexto registrados".to_string()
    } else {
        datos.join(", ")
    };
    format!(
        "Rueda de prensa {} con rapport {:+} ({}). Contexto: {}. Efectos estimados en directiva, afición y vestuario, con decaimiento en el tiempo.",
        if f.post { "post-partido" } else { "pre-partido" },
        state.rapport,
        press_mood(state),
        contexto
    )
}

fn resolve(state: &PressState) -> PressResolution {
    let board_delta = state.board.clamp(-6, 6);
    let fans_delta = state.fans.clamp(-6, 6);
    let squad_delta = state.squad.clamp(-6, 6);
    let total = board_delta + fans_delta + squad_delta;
    let outcome = if total >= 4 {
        "positive"
    } else if total <= -3 {
        "negative"
    } else {
        "neutral"
    };
    PressResolution {
        outcome: outcome.to_string(),
        board_delta,
        fans_delta,
        squad_delta,
        headline: headline(state, outcome),
        context_note: context_note(state),
    }
}

/// Crea la rueda de prensa: la transcripción abre con la primera pregunta
/// de la prensa, citando solo datos del contexto.
pub fn new_press(ctx: PressContext, seed: u64) -> PressState {
    let opening = question(&ctx, 0);
    PressState {
        ctx,
        turn: 0,
        rapport: 0,
        board: 0,
        fans: 0,
        squad: 0,
        choices: Vec::new(),
        transcript: vec![ConversationLine {
            speaker: "press".to_string(),
            text: opening,
        }],
        seed,
        resolution: None,
    }
}

/// Aplica la respuesta del mánager: añade su línea, la reacción de la
/// prensa (con la siguiente pregunta si la hay) y acumula los deltas;
/// al tercer turno resuelve con los totales acotados a -6..=+6.
pub fn press_reply(mut state: PressState, option_id: &str) -> Result<PressState, String> {
    if state.resolution.is_some() || state.turn >= PRESS_TURNS {
        return Err("La rueda de prensa ya está resuelta.".to_string());
    }
    let (chosen, eff) = options_with_effects(&state)
        .into_iter()
        .find(|(option, _)| option.id == option_id)
        .ok_or_else(|| "Esa respuesta no está entre las opciones ofrecidas.".to_string())?;

    state.rapport += eff.rapport;
    state.board += eff.board;
    state.fans += eff.fans;
    state.squad += eff.squad;
    state.choices.push(option_id.to_string());
    state.transcript.push(ConversationLine {
        speaker: "manager".to_string(),
        text: chosen.label,
    });

    let mut rng = Rng::new(state.seed ^ ((state.turn as u64 + 1).wrapping_mul(0x9E37_79B9)));
    let reaction = reaction_line(eff.rapport, &mut rng);
    state.turn += 1;

    if state.turn >= PRESS_TURNS {
        // Los totales persistidos coinciden con los de la resolución.
        state.board = state.board.clamp(-6, 6);
        state.fans = state.fans.clamp(-6, 6);
        state.squad = state.squad.clamp(-6, 6);
        let resolution = resolve(&state);
        state.transcript.push(ConversationLine {
            speaker: "press".to_string(),
            text: format!("{reaction} Gracias, míster. Eso es todo por hoy."),
        });
        state.resolution = Some(resolution);
    } else {
        let next_question = question(&state.ctx, state.turn);
        state.transcript.push(ConversationLine {
            speaker: "press".to_string(),
            text: format!("{reaction} {next_question}"),
        });
    }
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pre_ctx() -> PressContext {
        PressContext {
            kind: "pre".into(),
            season_label: "2026/27".into(),
            in_game_date: "2026-12-18".into(),
            match_date_int: 20261219,
            comp_name: "Liga".into(),
            opponent_name: "Rival FC".into(),
            is_home: true,
            user_team_name: "Mi Equipo".into(),
            league_position: Some(6),
            league_teams: Some(20),
            opponent_position: Some(3),
            recent_form: "VVEDE".into(),
            injured_count: 2,
            top_scorer_name: "Delantero".into(),
            top_scorer_goals: 9,
            transfer_window_open: None,
            ..Default::default()
        }
    }

    fn post_ctx(user_goals: i64, opp_goals: i64) -> PressContext {
        PressContext {
            kind: "post".into(),
            user_goals: Some(user_goals),
            opp_goals: Some(opp_goals),
            ..pre_ctx()
        }
    }

    fn play(mut state: PressState, choices: [&str; 3]) -> PressState {
        for choice in choices {
            assert_eq!(press_options(&state).len(), 3, "3 opciones por turno");
            state = press_reply(state, choice).expect("opción válida");
        }
        state
    }

    #[test]
    fn pre_flow_completes_with_questions_citing_context() {
        let state = new_press(pre_ctx(), 11);
        assert_eq!(state.transcript.len(), 1);
        assert_eq!(state.transcript[0].speaker, "press");
        assert!(state.transcript[0].text.contains("Rival FC"));
        assert!(state.transcript[0].text.contains("6º de 20"));
        assert_eq!(press_mood(&state), "neutral");

        let done = play(
            state,
            ["pre_t0_prudente", "pre_t1_prudente", "pre_t2_elogiar_aficion"],
        );
        assert_eq!(done.turn, PRESS_TURNS);
        // Apertura + 3 respuestas con su reacción/pregunta.
        assert_eq!(done.transcript.len(), 7);
        assert!(press_options(&done).is_empty());
        let res = done.resolution.clone().expect("resuelta al 3er turno");
        assert_eq!(res.outcome, "positive");
        assert!(res.board_delta > 0, "la prudencia gusta a la directiva");
        assert!(res.fans_delta > 0, "elogiar a la afición sube la afición");
        assert!(res.headline.contains("Rival FC"));
        // La segunda pregunta citó las bajas que constan.
        assert!(done.transcript[2].text.contains("2 bajas"));
    }

    #[test]
    fn post_flow_protecting_after_loss_beats_arrogance() {
        let protect = play(
            new_press(post_ctx(0, 2), 5),
            ["post_t0_protector", "post_t1_prudente", "post_t2_elogiar_aficion"],
        );
        let arrogant = play(
            new_press(post_ctx(0, 2), 5),
            ["post_t0_ambicioso", "post_t1_exigente", "post_t2_ambicion"],
        );
        let p = protect.resolution.clone().unwrap();
        let a = arrogant.resolution.clone().unwrap();
        assert!(p.squad_delta > a.squad_delta, "proteger sube el vestuario");
        assert!(p.fans_delta > a.fans_delta, "la arrogancia tras perder rebota");
        assert_eq!(a.outcome, "negative");
        assert!(a.headline.contains("0-2"), "titular con el marcador que consta");
        assert!(protect.transcript[0].text.contains("Derrota 0-2"));
        // La segunda pregunta citó al goleador que consta.
        assert!(protect.transcript[2].text.contains("Delantero (9 goles)"));
    }

    #[test]
    fn arrogance_rebounds_against_stronger_opponent_and_criticism_hurts_squad() {
        // Rival 3º, nosotros 18º y en mala racha: la arrogancia rebota.
        let mut ctx = pre_ctx();
        ctx.league_position = Some(18);
        ctx.recent_form = "DDDVE".into();
        let arrogant = play(
            new_press(ctx.clone(), 3),
            ["pre_t0_ambicioso", "pre_t1_exigente", "pre_t2_ambicion_objetivo"],
        );
        let measured = play(
            new_press(ctx, 3),
            ["pre_t0_prudente", "pre_t1_protector", "pre_t2_prudente_objetivo"],
        );
        let a = arrogant.resolution.clone().unwrap();
        let m = measured.resolution.clone().unwrap();
        assert!(a.fans_delta < m.fans_delta);
        assert!(a.board_delta < m.board_delta);
        assert!(
            a.squad_delta < m.squad_delta,
            "criticar en público baja el vestuario frente a protegerlo"
        );
        assert_eq!(press_mood(&arrogant), "escéptico");
    }

    #[test]
    fn all_paths_stay_bounded_and_offer_three_options() {
        // Recorre las 27 combinaciones en pre y post (victoria y derrota).
        fn walk(state: PressState, depth: i64) {
            if depth == PRESS_TURNS {
                let res = state.resolution.clone().expect("resuelta");
                for delta in [res.board_delta, res.fans_delta, res.squad_delta] {
                    assert!((-6..=6).contains(&delta), "delta acotado: {delta}");
                }
                assert!(["positive", "neutral", "negative"].contains(&res.outcome.as_str()));
                assert!(!res.headline.is_empty() && !res.context_note.is_empty());
                assert!(press_options(&state).is_empty());
                return;
            }
            let options = press_options(&state);
            assert_eq!(options.len(), 3);
            let mut ids: Vec<&str> = options.iter().map(|o| o.id.as_str()).collect();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), 3, "ids únicos por turno");
            for option in options {
                let next = press_reply(state.clone(), &option.id).expect("opción ofrecida");
                walk(next, depth + 1);
            }
        }
        walk(new_press(pre_ctx(), 1), 0);
        let mut market = pre_ctx();
        market.transfer_window_open = Some(true);
        walk(new_press(market, 1), 0);
        walk(new_press(post_ctx(3, 0), 1), 0);
        walk(new_press(post_ctx(0, 4), 1), 0);
        // Contexto vacío: preguntas genéricas, sin inventar datos.
        walk(new_press(PressContext::default(), 1), 0);
    }

    #[test]
    fn invalid_option_and_replay_are_errors() {
        let state = new_press(pre_ctx(), 9);
        assert!(press_reply(state.clone(), "post_t0_protector").is_err());
        assert!(press_reply(state.clone(), "no_existe").is_err());
        let done = play(
            state,
            ["pre_t0_prudente", "pre_t1_protector", "pre_t2_prudente_objetivo"],
        );
        assert!(press_reply(done, "pre_t0_prudente").is_err(), "resuelta no se rejuega");
    }

    #[test]
    fn deterministic_with_seed_and_market_question_only_when_window_known() {
        let choices = ["pre_t0_prudente", "pre_t1_protector", "pre_t2_prudente_mercado"];
        let mut market = pre_ctx();
        market.transfer_window_open = Some(true);
        let a = play(new_press(market.clone(), 42), choices);
        let b = play(new_press(market, 42), choices);
        let texts = |s: &PressState| {
            s.transcript
                .iter()
                .map(|l| format!("{}:{}", l.speaker, l.text))
                .collect::<Vec<_>>()
        };
        assert_eq!(texts(&a), texts(&b), "misma semilla y elecciones, misma rueda");
        assert_eq!(
            a.resolution.clone().unwrap().headline,
            b.resolution.clone().unwrap().headline
        );
        // Con ventana abierta consta, la tercera pregunta es de mercado.
        assert!(a.transcript[4].text.contains("ventana de fichajes está abierta"));
        // Sin dato de ventana, la tercera pregunta es de afición/objetivo.
        let no_window = play(
            new_press(pre_ctx(), 42),
            ["pre_t0_prudente", "pre_t1_protector", "pre_t2_elogiar_aficion"],
        );
        assert!(no_window.transcript[4].text.contains("afición"));
        assert!(!no_window.transcript[4].text.contains("ventana"));
    }
}
