use std::collections::HashMap;
use serde::{Deserialize, Serialize};

use crate::bridge::LiveSquadPlayer;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InboxMessage {
    pub id: i64,
    pub created_at: String,
    pub in_game_date: String,
    pub category: String,
    pub sender_name: String,
    pub sender_team_id: Option<i64>,
    pub ea_player_id: Option<i64>,
    pub player_name: Option<String>,
    pub subject: String,
    pub body: String,
    pub payload_json: String,
    pub status: String,
    pub requires_action: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerPromise {
    pub id: i64,
    pub ea_player_id: i64,
    pub player_name: String,
    pub promise_type: String,
    pub baseline_minutes: i64,
    pub baseline_matches: i64,
    pub target_delta_minutes: i64,
    pub created_date: String,
    pub deadline_date: String,
    pub status: String,
    pub resolved_date: String,
}

#[derive(Debug, Clone)]
pub struct NewInboxMessage {
    pub in_game_date: String,
    pub category: String,
    pub sender_name: String,
    pub sender_team_id: Option<i64>,
    pub ea_player_id: Option<i64>,
    pub player_name: Option<String>,
    pub subject: String,
    pub body: String,
    pub payload_json: String,
    pub requires_action: bool,
}

#[derive(Debug, Clone)]
pub struct CandidateClub {
    pub ea_team_id: i64,
    pub name: String,
    pub team_ovr: i64,
    pub budget: i64,
    pub league_name: String,
    /// position_id -> (cantidad en plantilla, mejor OVR actual en ese puesto)
    pub pos_profile: HashMap<i64, (i64, i64)>,
}

const FALLBACK_CLUBS: [(i64, &str, i64, i64); 8] = [
    (10, "Manchester City", 85, 160_000_000),
    (11, "Manchester United", 82, 110_000_000),
    (1, "Arsenal", 84, 130_000_000),
    (9, "Liverpool", 84, 125_000_000),
    (21, "FC Bayern München", 84, 135_000_000),
    (73, "Paris Saint-Germain", 84, 150_000_000),
    (44, "Inter", 83, 85_000_000),
    (45, "Juventus", 81, 75_000_000),
];

fn estimate_player_value(ovr: i64, pot: i64) -> i64 {
    let eff = (ovr as f64) + ((pot - ovr).max(0) as f64) * 0.30;
    let base = 260_000.0 * 1.195_f64.powf(eff - 55.0);
    let rounded = (base / 100_000.0).round() as i64 * 100_000;
    rounded.clamp(500_000, 220_000_000)
}

fn estimate_club_budget(club: &CandidateClub) -> i64 {
    if club.budget >= 1_000_000 {
        return club.budget;
    }
    match club.team_ovr {
        84..=99 => 120_000_000,
        80..=83 => 55_000_000,
        76..=79 => 24_000_000,
        72..=75 => 9_000_000,
        68..=71 => 4_000_000,
        _ => 1_500_000,
    }
}

fn format_eur_short(val: i64) -> String {
    if val >= 1_000_000 {
        format!("{:.1} M€", (val as f64) / 1_000_000.0)
    } else if val >= 1_000 {
        format!("{} K€", (val as f64 / 1_000.0).round() as i64)
    } else {
        format!("{val} €")
    }
}

fn pick_club_for_transfer(
    clubs: &[CandidateClub],
    user_team_id: Option<i64>,
    pos_id: i64,
    player_ovr: i64,
    base_val: i64,
    seed: usize,
) -> Option<(i64, String, i64, i64, String)> {
    let mut matches: Vec<(&CandidateClub, i64, String)> = clubs
        .iter()
        .filter(|c| Some(c.ea_team_id) != user_team_id)
        .filter_map(|c| {
            let eff_budget = estimate_club_budget(c);
            let min_needed = ((base_val as f64) * 0.90) as i64;
            if eff_budget < min_needed {
                return None;
            }
            // Nivel deportivo coherente: no fichan jugadores muy por debajo ni muy por encima de su nivel
            if player_ovr < c.team_ovr - 5 || player_ovr > c.team_ovr + 7 {
                return None;
            }
            let (pos_cnt, best_pos_ovr) = c.pos_profile.get(&pos_id).copied().unwrap_or((0, 0));
            let has_need = pos_cnt == 0 || player_ovr >= best_pos_ovr - 1 || (pos_cnt == 1 && player_ovr >= c.team_ovr - 3);
            if !has_need {
                return None;
            }
            let reason = if pos_cnt == 0 {
                format!("No tienen ningún especialista natural en esa posición ({}) y necesitan un titular inmediato.", c.league_name)
            } else if player_ovr > best_pos_ovr {
                format!("Buscan dar un salto de calidad en el puesto (su mejor efectivo actual es {best_pos_ovr} OVR).")
            } else {
                format!("Necesitan reforzar la rotación en esa demarcación (solo {pos_cnt} jugador(es), máx. {best_pos_ovr} OVR).")
            };
            Some((c, eff_budget, reason))
        })
        .collect();

    if !matches.is_empty() {
        matches.sort_by(|a, b| b.1.cmp(&a.1));
        let top_n = matches.len().min(8);
        let (c, eff_budget, reason) = &matches[seed % top_n];
        return Some((c.ea_team_id, c.name.clone(), c.team_ovr, *eff_budget, reason.clone()));
    }

    // Fallback si la BD local aún no tiene clubes cargados
    if clubs.is_empty() {
        let valid: Vec<_> = FALLBACK_CLUBS
            .iter()
            .filter(|(id, _, c_ovr, c_bud)| {
                Some(*id) != user_team_id
                    && *c_bud >= ((base_val as f64) * 0.85) as i64
                    && player_ovr >= *c_ovr - 5
            })
            .collect();
        if let Some((id, name, c_ovr, c_bud)) = valid.get(seed % valid.len().max(1)).copied() {
            return Some((
                *id,
                (*name).to_string(),
                *c_ovr,
                *c_bud,
                "Buscan reforzar esa demarcación con un perfil contrastado acorde a su presupuesto.".to_string(),
            ));
        }
    }
    None
}

fn pick_club_for_loan(
    clubs: &[CandidateClub],
    user_team_id: Option<i64>,
    pos_id: i64,
    player_ovr: i64,
    seed: usize,
) -> Option<(i64, String, i64, i64, String)> {
    let matches: Vec<(&CandidateClub, i64, String)> = clubs
        .iter()
        .filter(|c| Some(c.ea_team_id) != user_team_id)
        .filter_map(|c| {
            // Para cesiones, clubes donde pueda tener minutos reales (nivel similar o ligeramente inferior)
            if player_ovr < c.team_ovr - 3 || player_ovr > c.team_ovr + 6 {
                return None;
            }
            let (pos_cnt, best_pos_ovr) = c.pos_profile.get(&pos_id).copied().unwrap_or((0, 0));
            if pos_cnt >= 2 && best_pos_ovr > player_ovr + 1 {
                return None;
            }
            let eff_budget = estimate_club_budget(c);
            let reason = if pos_cnt == 0 {
                format!("No disponen de ningún jugador específico en esa zona y le garantizan titularidad en {}.", c.league_name)
            } else {
                format!("Buscan un cedido para cubrir esa posición (su mejor opción actual es {best_pos_ovr} OVR).")
            };
            Some((c, eff_budget, reason))
        })
        .collect();

    if !matches.is_empty() {
        let top_n = matches.len().min(10);
        let (c, eff_budget, reason) = &matches[seed % top_n];
        return Some((c.ea_team_id, c.name.clone(), c.team_ovr, *eff_budget, reason.clone()));
    }

    if clubs.is_empty() {
        let (id, name, c_ovr, c_bud) = FALLBACK_CLUBS[(seed + 3) % FALLBACK_CLUBS.len()];
        if Some(id) != user_team_id {
            return Some((
                id,
                name.to_string(),
                c_ovr,
                c_bud,
                "Buscan reforzar la plantilla con minutos garantizados para el jugador.".to_string(),
            ));
        }
    }
    None
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days_pub(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

fn parse_dd_mm_yyyy(date_str: &str) -> Option<(i64, i64, i64)> {
    let parts: Vec<&str> = date_str.trim().split('/').collect();
    if parts.len() != 3 {
        return None;
    }
    let d = parts[0].parse::<i64>().ok()?;
    let m = parts[1].parse::<i64>().ok()?;
    let y = parts[2].parse::<i64>().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || !(1900..=2200).contains(&y) {
        return None;
    }
    // Rechaza fechas imposibles (31/02) comprobando el viaje de ida y vuelta
    if civil_from_days_pub(days_from_civil(y, m, d)) != (y, m, d) {
        return None;
    }
    Some((y, m, d))
}

/// Suma `days` días reales (calendario gregoriano) a una fecha `dd/mm/yyyy`.
pub fn add_days_dd_mm_yyyy(date_str: &str, days: i64) -> String {
    let Some((y, m, d)) = parse_dd_mm_yyyy(date_str) else {
        return date_str.to_string();
    };
    let (ny, nm, nd) = civil_from_days_pub(days_from_civil(y, m, d) + days);
    format!("{nd}/{nm}/{ny}")
}

/// Calcula los días reales transcurridos entre dos fechas `dd/mm/yyyy`.
pub fn days_between_dd_mm_yyyy(from_str: &str, to_str: &str) -> Option<i64> {
    let (y1, m1, d1) = parse_dd_mm_yyyy(from_str)?;
    let (y2, m2, d2) = parse_dd_mm_yyyy(to_str)?;
    Some(days_from_civil(y2, m2, d2) - days_from_civil(y1, m1, d1))
}

#[derive(Debug, Clone, Deserialize)]
pub struct IncomingTransferOfferInput {
    pub initial_offer: i64,
    pub max_fee: i64,
    pub asked_fee: i64,
    pub sell_on_pct: i64,
    pub patience_left: i64,
    pub round: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct IncomingTransferReply {
    pub outcome: String, // "accepted" | "counter" | "rejected"
    pub club_offer: i64,
    pub patience_left: i64,
    pub message: String,
}

/// Evalúa la contraoferta del mánager ante una oferta entrante de traspaso.
pub fn negotiate_incoming_transfer(mut input: IncomingTransferOfferInput) -> IncomingTransferReply {
    input.initial_offer = input.initial_offer.max(0);
    input.max_fee = input.max_fee.max(input.initial_offer);
    input.asked_fee = input.asked_fee.max(0);
    input.sell_on_pct = input.sell_on_pct.clamp(0, 50);
    input.patience_left = input.patience_left.max(0);
    let sell_on_penalty = (input.sell_on_pct.clamp(0, 25) as f64) * 0.0045;
    let effective_max = ((input.max_fee as f64) * (1.0 - sell_on_penalty))
        .round()
        .max(input.initial_offer as f64) as i64;

    if input.asked_fee <= effective_max {
        return IncomingTransferReply {
            outcome: "accepted".to_string(),
            club_offer: input.asked_fee,
            patience_left: input.patience_left,
            message: format!(
                "Aceptamos tus condiciones: {} más {}% de futura venta. Cerramos el traspaso.",
                format_eur_short(input.asked_fee),
                input.sell_on_pct
            ),
        };
    }

    let over_ratio = (input.asked_fee as f64) / (effective_max.max(1) as f64);
    if over_ratio > 1.38 || input.patience_left <= 1 {
        return IncomingTransferReply {
            outcome: "rejected".to_string(),
            club_offer: input.initial_offer,
            patience_left: 0,
            message: "Las exigencias económicas superan nuestro límite presupuestario. Retiramos la oferta.".to_string(),
        };
    }

    let step_pct = match input.round {
        1 => 0.55,
        2 => 0.78,
        _ => 0.94,
    };
    let raw_counter = (input.initial_offer as f64)
        + ((effective_max - input.initial_offer).max(0) as f64) * step_pct;
    let counter_fee = ((raw_counter / 100_000.0).round() as i64 * 100_000)
        .max(input.initial_offer)
        .min(effective_max);

    IncomingTransferReply {
        outcome: "counter".to_string(),
        club_offer: counter_fee,
        patience_left: input.patience_left - 1,
        message: format!(
            "No llegamos a {}. Nuestro máximo esfuerzo ahora es {} (con {}% de futura venta).",
            format_eur_short(input.asked_fee),
            format_eur_short(counter_fee),
            input.sell_on_pct
        ),
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct IncomingLoanOfferInput {
    pub current_wage_split_pct: i64,
    pub asked_wage_split_pct: i64,
    pub max_wage_split_pct: i64,
    pub loan_months: i64,
    pub buy_option_type: String, // "none" | "optional" | "mandatory"
    pub buy_option_fee: i64,
    pub estimated_value: i64,
    pub patience_left: i64,
    pub round: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct IncomingLoanReply {
    pub outcome: String, // "accepted" | "counter" | "rejected"
    pub club_wage_split_pct: i64,
    pub patience_left: i64,
    pub message: String,
}

/// Evalúa la contraoferta del mánager en una negociación de cesión (por defecto más dura).
pub fn negotiate_incoming_loan(mut input: IncomingLoanOfferInput) -> IncomingLoanReply {
    input.current_wage_split_pct = input.current_wage_split_pct.clamp(0, 100);
    input.asked_wage_split_pct = input.asked_wage_split_pct.clamp(0, 100);
    input.max_wage_split_pct = input.max_wage_split_pct.clamp(0, 100);
    input.loan_months = input.loan_months.clamp(1, 36);
    input.buy_option_fee = input.buy_option_fee.max(0);
    input.estimated_value = input.estimated_value.max(0);
    input.patience_left = input.patience_left.max(0);
    let mut resistance_pct = 0_i64;
    if input.buy_option_type == "mandatory" {
        resistance_pct += 14;
        if input.buy_option_fee > ((input.estimated_value as f64) * 1.12) as i64 {
            return IncomingLoanReply {
                outcome: "rejected".to_string(),
                club_wage_split_pct: input.current_wage_split_pct,
                patience_left: 0,
                message: "No podemos aceptar una compra obligatoria tan por encima del valor de mercado. Rompemos conversaciones.".to_string(),
            };
        }
    } else if input.buy_option_type == "optional"
        && input.buy_option_fee > ((input.estimated_value as f64) * 1.55) as i64
    {
        resistance_pct += 8;
    }
    if input.loan_months >= 24 {
        resistance_pct -= 5; // 2 años les da estabilidad y ceden algo más en salario
    }

    let effective_max_split = (input.max_wage_split_pct.clamp(0, 100) - resistance_pct).clamp(0, 100);
    if input.asked_wage_split_pct <= effective_max_split {
        return IncomingLoanReply {
            outcome: "accepted".to_string(),
            club_wage_split_pct: input.asked_wage_split_pct,
            patience_left: input.patience_left,
            message: format!(
                "De acuerdo: asumimos el {}% de la ficha durante {} meses.",
                input.asked_wage_split_pct, input.loan_months
            ),
        };
    }

    let gap = input.asked_wage_split_pct - effective_max_split;
    if gap > 28 || input.patience_left <= 1 {
        return IncomingLoanReply {
            outcome: "rejected".to_string(),
            club_wage_split_pct: input.current_wage_split_pct,
            patience_left: 0,
            message: "Las condiciones salariales y de compra son demasiado exigentes para una cesión. Desistimos.".to_string(),
        };
    }

    let step = if input.round == 1 { 10 } else { 5 };
    let counter_split = (input.current_wage_split_pct + step).min(effective_max_split);
    IncomingLoanReply {
        outcome: "counter".to_string(),
        club_wage_split_pct: counter_split,
        patience_left: input.patience_left - 1,
        message: format!(
            "Las cesiones son operaciones ajustadas: podemos subir hasta el {}% del salario, no más.",
            counter_split
        ),
    }
}

/// Ventana de fichajes abierta: Invierno (enero completo) y Verano (15 de junio – 31 de agosto).
pub fn is_transfer_window_open(month: i64, day: i64) -> bool {
    month == 1 || (month == 6 && day >= 15) || month == 7 || month == 8
}

/// Genera mensajes realistas de buzón a partir de la plantilla en vivo (ofertas entrantes,
/// peticiones de renovación, quejas por minutos o informes del club) con ritmo realista en modo automático.
/// Si `is_national_team` es `true`, nunca se generan ofertas de fichaje/cesión ni renovaciones de club.
pub fn generate_inbox_batch(
    squad: &[LiveSquadPlayer],
    candidate_clubs: &[CandidateClub],
    user_team_id: Option<i64>,
    user_team_name: &str,
    in_game_date: &str,
    current_year: i64,
    seed: u64,
    manual: bool,
    is_national_team: bool,
) -> Vec<NewInboxMessage> {
    let mut out = Vec::new();
    if is_national_team {
        return out;
    }
    if squad.is_empty() {
        out.push(NewInboxMessage {
            in_game_date: in_game_date.to_string(),
            category: "board_report".to_string(),
            sender_name: format!("Directiva — {user_team_name}"),
            sender_team_id: user_team_id,
            ea_player_id: None,
            player_name: None,
            subject: "Informe inicial de planificación".to_string(),
            body: "Sincroniza tu Modo Carrera con EA FC 25 para que los clubes rivales, representantes y jugadores empiecen a enviarte ofertas y peticiones reales sobre tu plantilla.".to_string(),
            payload_json: "{}".to_string(),
            requires_action: false,
        });
        return out;
    }

    let (_, cur_month, cur_day) = parse_dd_mm_yyyy(in_game_date).unwrap_or((current_year, 8, 15));
    let in_transfer_window = is_transfer_window_open(cur_month, cur_day);
    let is_deadline_rush = matches!(cur_month, 1 | 8) && cur_day >= 28;
    let roll_permille = |salt: u64| -> u64 {
        let h = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(salt.wrapping_mul(1442695040888963407));
        (h >> 16) % 1000
    };
    let roll_pct = |salt: u64| -> u64 { roll_permille(salt) % 100 };

    // 1) Oferta de traspaso entrante: prioriza jugadores declarados transferibles y es muy rara fuera de ventana
    let listed_transfer: Vec<&LiveSquadPlayer> =
        squad.iter().filter(|p| p.transfer_listed).collect();
    let other_transfer: Vec<&LiveSquadPlayer> = squad
        .iter()
        .filter(|p| !p.transfer_listed && !p.loan_listed && p.ovr.unwrap_or(0) >= 76)
        .collect();

    let transfer_permille = if manual {
        1000
    } else if !listed_transfer.is_empty() {
        if !in_transfer_window {
            22 // ~2.2% diario si está en lista fuera de ventana
        } else if is_deadline_rush {
            550
        } else {
            300
        }
    } else if !in_transfer_window {
        4 // ~0.4% diario si NO está transferible y no hay mercado abierto
    } else if is_deadline_rush {
        220
    } else {
        100
    };

    let mut chosen_transfer: Vec<&LiveSquadPlayer> = Vec::new();
    if roll_permille(11) < transfer_permille {
        if !listed_transfer.is_empty() {
            let first = listed_transfer[(seed as usize) % listed_transfer.len()];
            chosen_transfer.push(first);
        } else if !other_transfer.is_empty() {
            chosen_transfer.push(other_transfer[(seed as usize) % other_transfer.len()]);
        }
    }

    for (idx, p) in chosen_transfer.into_iter().enumerate() {
        let ovr = p.ovr.unwrap_or(78);
        let pot = p.pot.unwrap_or(ovr);
        let pos_id = p.position_id.unwrap_or(14);
        let base_val = estimate_player_value(ovr, pot);

        if let Some((buyer_id, buyer_name, buyer_ovr, buyer_budget, need_reason)) =
            pick_club_for_transfer(
                candidate_clubs,
                user_team_id,
                pos_id,
                ovr,
                base_val,
                (seed as usize).wrapping_add(p.playerid as usize).wrapping_add(idx * 7),
            )
        {
            let factor = if p.transfer_listed { 0.90 } else { 1.06 };
            let offer = ((base_val as f64 * factor) / 100_000.0).round() as i64 * 100_000;
            let max_fee = (((base_val as f64 * if p.transfer_listed { 1.12 } else { 1.32 })
                / 100_000.0)
                .round() as i64
                * 100_000)
                .min((buyer_budget as f64 * 0.92) as i64)
                .max(offer);
            let pname = p
                .name
                .clone()
                .unwrap_or_else(|| format!("Jugador #{}", p.playerid));

            out.push(NewInboxMessage {
                in_game_date: in_game_date.to_string(),
                category: "transfer_offer".to_string(),
                sender_name: buyer_name.clone(),
                sender_team_id: Some(buyer_id),
                ea_player_id: Some(p.playerid),
                player_name: Some(pname.clone()),
                subject: format!("Oferta formal por {pname} ({})", format_eur_short(offer)),
                body: format!(
                    "Desde la dirección deportiva del {buyer_name} (OVR {buyer_ovr} · presupuesto {}) trasladamos una oferta inicial de {} por {pname} (OVR {ovr}). Motivo deportivo: {need_reason}",
                    format_eur_short(buyer_budget),
                    format_eur_short(offer)
                ),
                payload_json: serde_json::json!({
                    "offered_fee": offer,
                    "max_fee": max_fee,
                    "buyer_team_id": buyer_id,
                    "buyer_team_name": buyer_name,
                    "buyer_ovr": buyer_ovr,
                    "buyer_budget": buyer_budget,
                    "need_reason": need_reason,
                    "estimated_value": base_val,
                })
                .to_string(),
                requires_action: true,
            });
        }
    }

    // 2) Oferta de cesión entrante: prioriza fuertemente jugadores declarados cedibles
    let listed_loan: Vec<&LiveSquadPlayer> = squad.iter().filter(|p| p.loan_listed).collect();
    let other_loan: Vec<&LiveSquadPlayer> = squad
        .iter()
        .filter(|p| {
            !p.loan_listed
                && !p.transfer_listed
                && p.ovr.unwrap_or(80) <= 78
                && p.pot.unwrap_or(75) >= 77
                && p.apps.unwrap_or(0) <= 3
        })
        .collect();

    let loan_permille = if manual {
        1000
    } else if !listed_loan.is_empty() {
        if !in_transfer_window {
            20 // ~2.0% diario si está declarado cedible fuera de ventana
        } else if is_deadline_rush {
            500
        } else {
            280
        }
    } else if !in_transfer_window {
        4 // ~0.4% diario si NO es cedible y el mercado está cerrado
    } else if is_deadline_rush {
        160
    } else {
        80
    };

    let mut chosen_loan: Vec<&LiveSquadPlayer> = Vec::new();
    if roll_permille(29) < loan_permille {
        if !listed_loan.is_empty() {
            let first = listed_loan[(seed as usize) % listed_loan.len()];
            chosen_loan.push(first);
        } else if !other_loan.is_empty() {
            chosen_loan.push(other_loan[((seed as usize) + 1) % other_loan.len()]);
        }
    }

    for (idx, p) in chosen_loan.into_iter().enumerate() {
        let ovr = p.ovr.unwrap_or(75);
        let pot = p.pot.unwrap_or(ovr);
        let pos_id = p.position_id.unwrap_or(14);
        let base_val = estimate_player_value(ovr, pot);

        if let Some((buyer_id, buyer_name, buyer_ovr, _buyer_budget, need_reason)) =
            pick_club_for_loan(
                candidate_clubs,
                user_team_id,
                pos_id,
                ovr,
                (seed as usize).wrapping_add(3 + (p.playerid as usize)).wrapping_add(idx * 5),
            )
        {
            let pname = p
                .name
                .clone()
                .unwrap_or_else(|| format!("Jugador #{}", p.playerid));
            let months = if ((seed + idx as u64) % 2) == 0 { 12 } else { 6 };
            let init_split = if p.loan_listed { 50 } else { 60 };
            let max_split = if buyer_ovr >= 78 { 85 } else { 70 };
            out.push(NewInboxMessage {
                in_game_date: in_game_date.to_string(),
                category: "loan_offer".to_string(),
                sender_name: buyer_name.clone(),
                sender_team_id: Some(buyer_id),
                ea_player_id: Some(p.playerid),
                player_name: Some(pname.clone()),
                subject: format!("Solicitud de cesión por {pname} ({months} meses)"),
                body: format!(
                    "El {buyer_name} (OVR {buyer_ovr}) solicita la cesión de {pname} durante {months} meses cubriendo inicialmente el {init_split}% de su ficha. Motivo deportivo: {need_reason}"
                ),
                payload_json: serde_json::json!({
                    "loan_months": months,
                    "wage_split_pct": init_split,
                    "max_wage_split_pct": max_split,
                    "estimated_value": base_val,
                    "buyer_team_id": buyer_id,
                    "buyer_team_name": buyer_name,
                    "buyer_ovr": buyer_ovr,
                    "need_reason": need_reason,
                })
                .to_string(),
                requires_action: true,
            });
        }
    }

    // 3) Petición de renovación de contrato (espaciada en modo automático)
    let renewal_candidates: Vec<&LiveSquadPlayer> = squad
        .iter()
        .filter(|p| p.contract_until.unwrap_or(current_year + 5) <= current_year + 2)
        .collect();
    let renewal_target = if !renewal_candidates.is_empty() {
        Some(renewal_candidates[(seed as usize) % renewal_candidates.len()])
    } else {
        squad.iter().find(|p| p.ovr.unwrap_or(0) >= 82)
    };
    if (manual || roll_pct(47) < 7) && renewal_target.is_some() {
        let p = renewal_target.unwrap();
        let pname = p
            .name
            .clone()
            .unwrap_or_else(|| format!("Jugador #{}", p.playerid));
        let cur_wage = p.wage.unwrap_or(25_000).max(5_000);
        let asked_wage = ((cur_wage as f64 * 1.18) / 500.0).round() as i64 * 500;
        let years_left = p.contract_until.unwrap_or(current_year + 2) - current_year;
        out.push(NewInboxMessage {
            in_game_date: in_game_date.to_string(),
            category: "renewal_request".to_string(),
            sender_name: format!("Representante de {pname}"),
            sender_team_id: user_team_id,
            ea_player_id: Some(p.playerid),
            player_name: Some(pname.clone()),
            subject: format!("{pname} solicita revisar su contrato"),
            body: format!(
                "Buenas míster. Mi representado {pname} ({} años restantes de contrato) está muy comprometido con el {user_team_name}, pero cree que su rol actual merece una renovación acorde (alrededor de {}/sem). ¿Nos sentamos a negociar?",
                years_left.max(1),
                format_eur_short(asked_wage)
            ),
            payload_json: serde_json::json!({
                "requested_wage": asked_wage,
                "requested_years": 4,
            })
            .to_string(),
            requires_action: true,
        });
    }

    // 4) Queja por minutos / petición de salida si hay suplentes sin jugar
    if (manual || roll_pct(61) < 7)
        && squad
            .iter()
            .any(|p| p.apps.unwrap_or(0) == 0 && p.ovr.unwrap_or(0) >= 75 && !p.transfer_listed)
    {
        if let Some(p) = squad
            .iter()
            .find(|p| p.apps.unwrap_or(0) == 0 && p.ovr.unwrap_or(0) >= 75 && !p.transfer_listed)
        {
            let pname = p
                .name
                .clone()
                .unwrap_or_else(|| format!("Jugador #{}", p.playerid));
            out.push(NewInboxMessage {
                in_game_date: in_game_date.to_string(),
                category: "unhappy_player".to_string(),
                sender_name: pname.clone(),
                sender_team_id: user_team_id,
                ea_player_id: Some(p.playerid),
                player_name: Some(pname.clone()),
                subject: format!("{pname} pide más minutos o una cesión"),
                body: format!(
                    "Míster, todavía no he tenido minutos esta temporada y necesito continuidad para no estancar mi progresión (OVR {}). Si no voy a contar con oportunidades en el {user_team_name}, me gustaría salir cedido o buscar un traspaso.",
                    p.ovr.unwrap_or(75)
                ),
                payload_json: "{}".to_string(),
                requires_action: true,
            });
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::LivePlayerMorale;

    fn sample_player(id: i64, name: &str, ovr: i64, apps: i64, contract_until: i64) -> LiveSquadPlayer {
        LiveSquadPlayer {
            playerid: id,
            name: Some(name.to_string()),
            ovr: Some(ovr),
            pot: Some(ovr + 3),
            position_id: Some(14),
            jersey: Some(10),
            contract_until: Some(contract_until),
            wage: Some(80_000),
            release_clause: None,
            nationality_id: Some(45),
            transfer_listed: false,
            loan_listed: false,
            apps: Some(apps),
            minutes_played: None,
            recent_minutes_14d: None,
            match_minutes: vec![],
            goals: Some(1),
            assists: Some(0),
            avg_rating: Some(7.2),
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
    fn test_generate_inbox_batch_creates_actionable_messages() {
        let squad = vec![
            sample_player(101, "Ferran Mestres", 90, 4, 2042),
            sample_player(102, "Mikel Contreras", 77, 0, 2042),
        ];
        let msgs = generate_inbox_batch(&squad, &[], Some(240), "Atlético de Madrid", "31/8/2041", 2041, 1, true, false);
        assert!(msgs.iter().any(|m| m.category == "transfer_offer"));
        assert!(msgs.iter().any(|m| m.category == "renewal_request"));
        assert!(msgs.iter().any(|m| m.category == "unhappy_player"));

        // Una selección nacional nunca recibe ofertas de fichaje/cesión ni renovaciones de club
        let nat_msgs = generate_inbox_batch(&squad, &[], Some(1362), "España", "31/8/2041", 2041, 1, true, true);
        assert!(nat_msgs.is_empty());
    }

    #[test]
    fn test_realistic_club_selection_respects_need_and_budget() {
        let mut poor_club_pos = HashMap::new();
        poor_club_pos.insert(14, (2, 74));
        let mut rich_need_pos = HashMap::new();
        rich_need_pos.insert(14, (1, 79)); // necesita MC mejor que 79 OVR

        let clubs = vec![
            CandidateClub {
                ea_team_id: 500,
                name: "Club Modesto".to_string(),
                team_ovr: 72,
                budget: 3_000_000,
                league_name: "Segunda".to_string(),
                pos_profile: poor_club_pos,
            },
            CandidateClub {
                ea_team_id: 1,
                name: "Arsenal".to_string(),
                team_ovr: 84,
                budget: 140_000_000,
                league_name: "Premier League".to_string(),
                pos_profile: rich_need_pos,
            },
        ];

        let squad = vec![sample_player(101, "Ferran Mestres", 86, 4, 2042)];
        let msgs = generate_inbox_batch(&squad, &clubs, Some(240), "Atlético de Madrid", "31/8/2041", 2041, 1, true, false);
        let offer = msgs.iter().find(|m| m.category == "transfer_offer").unwrap();
        assert_eq!(offer.sender_team_id, Some(1));
        assert_eq!(offer.sender_name, "Arsenal");
    }

    #[test]
    fn test_incoming_transfer_and_loan_negotiations() {
        let tr_acc = negotiate_incoming_transfer(IncomingTransferOfferInput {
            initial_offer: 30_000_000,
            max_fee: 38_000_000,
            asked_fee: 35_000_000,
            sell_on_pct: 0,
            patience_left: 3,
            round: 1,
        });
        assert_eq!(tr_acc.outcome, "accepted");

        let tr_ctr = negotiate_incoming_transfer(IncomingTransferOfferInput {
            initial_offer: 30_000_000,
            max_fee: 38_000_000,
            asked_fee: 42_000_000,
            sell_on_pct: 10,
            patience_left: 3,
            round: 1,
        });
        assert_eq!(tr_ctr.outcome, "counter");
        assert!(tr_ctr.club_offer > 30_000_000);

        let ln_hard = negotiate_incoming_loan(IncomingLoanOfferInput {
            current_wage_split_pct: 50,
            asked_wage_split_pct: 90,
            max_wage_split_pct: 75,
            loan_months: 12,
            buy_option_type: "mandatory".to_string(),
            buy_option_fee: 10_000_000,
            estimated_value: 12_000_000,
            patience_left: 3,
            round: 1,
        });
        assert_eq!(ln_hard.outcome, "rejected");
    }

    #[test]
    fn test_promise_dates_calculation() {
        assert_eq!(add_days_dd_mm_yyyy("1/9/2041", 30), "1/10/2041");
        assert_eq!(days_between_dd_mm_yyyy("1/9/2041", "1/10/2041"), Some(30));
        assert_eq!(add_days_dd_mm_yyyy("31/8/2041", 1), "1/9/2041");
        assert_eq!(days_between_dd_mm_yyyy("31/8/2041", "1/9/2041"), Some(1));
    }

    #[test]
    fn test_auto_inbox_offers_much_more_frequent_in_window_than_midseason() {
        let squad = vec![
            sample_player(101, "Ferran Mestres", 90, 4, 2045),
            sample_player(102, "Mikel Contreras", 75, 1, 2045),
        ];
        let mut window_offers = 0_usize;
        let mut midseason_offers = 0_usize;
        for s in 1_u64..=600 {
            let w_msgs = generate_inbox_batch(
                &squad,
                &[],
                Some(240),
                "Atlético de Madrid",
                "15/8/2041",
                2041,
                s,
                false,
                false,
            );
            window_offers += w_msgs
                .iter()
                .filter(|m| m.category == "transfer_offer" || m.category == "loan_offer")
                .count();

            let m_msgs = generate_inbox_batch(
                &squad,
                &[],
                Some(240),
                "Atlético de Madrid",
                "15/10/2041",
                2041,
                s,
                false,
                false,
            );
            midseason_offers += m_msgs
                .iter()
                .filter(|m| m.category == "transfer_offer" || m.category == "loan_offer")
                .count();
        }
        assert!(midseason_offers > 0);
        assert!(window_offers > midseason_offers * 5);
    }
}
