use serde::{Deserialize, Serialize};

use crate::engine::rng::Rng;
use crate::engine::valuation;

#[derive(Debug, Deserialize)]
pub struct ClubOfferInput {
    #[allow(dead_code)]
    pub player_ovr: i64,
    #[allow(dead_code)]
    pub player_pot: i64,
    pub player_age: i64,
    pub contract_until: i64,
    pub current_year: i64,
    pub market_value_est: i64,
    pub seller_team_name: String,
    pub offered_fee: i64,
    pub sell_on_pct: i64,
    pub round: u8,
    pub patience: i64,
    /// Cláusula de rescisión: ofrecerla o superarla = aceptación automática.
    #[serde(default)]
    pub release_clause: Option<i64>,
    #[serde(default)]
    pub seller_team_id: Option<i64>,
    #[serde(default)]
    pub ea_player_id: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct ClubNegotiationReply {
    pub status: String, // "accepted" | "counter" | "rejected"
    pub counter_fee: Option<i64>,
    pub patience_left: i64,
    pub message: String,
}

#[derive(Debug, Deserialize)]
pub struct ContractOfferInput {
    pub player_name: String,
    #[allow(dead_code)]
    pub player_ovr: i64,
    #[allow(dead_code)]
    pub player_pot: i64,
    pub player_age: i64,
    pub base_wage_est: i64,
    pub offered_wage: i64,
    pub offered_years: i64,
    pub signing_bonus: i64,
    pub release_clause: Option<i64>,
    pub round: u8,
    pub patience: i64,
}

#[derive(Debug, Serialize)]
pub struct ContractNegotiationReply {
    pub status: String, // "accepted" | "counter" | "rejected"
    pub counter_wage: Option<i64>,
    pub counter_years: Option<i64>,
    pub counter_bonus: Option<i64>,
    pub patience_left: i64,
    pub message: String,
}

fn round_to_50k(v: f64) -> i64 {
    ((v / 50_000.0).round() as i64 * 50_000).max(100_000)
}

fn round_to_500(v: f64) -> i64 {
    ((v / 500.0).round() as i64 * 500).max(1_000)
}

/// Evalúa la oferta Club ↔ Club teniendo en cuenta contrato restante, potencial y % de futura venta.
pub fn evaluate_club_offer(mut input: ClubOfferInput) -> ClubNegotiationReply {
    input.offered_fee = input.offered_fee.max(0);
    input.market_value_est = input.market_value_est.max(0);
    input.sell_on_pct = input.sell_on_pct.clamp(0, 50);
    input.patience = input.patience.clamp(0, 100);
    input.player_age = input.player_age.clamp(15, 50);
    // Cláusula pagada: el club vendedor no puede negarse.
    if let Some(clause) = input.release_clause.filter(|c| *c > 0) {
        if input.offered_fee >= clause {
            return ClubNegotiationReply {
                status: "accepted".to_string(),
                counter_fee: None,
                patience_left: input.patience,
                message: format!(
                    "Has pagado la cláusula de rescisión ({} €): {} no puede bloquear la salida.",
                    clause, input.seller_team_name
                ),
            };
        }
    }
    let years_left = (input.contract_until - input.current_year).max(0);
    let contract_factor = valuation::contract_factor(years_left);

    let pot_gap = (input.player_pot - input.player_ovr).max(0);
    let youth_premium = if input.player_age <= 22 && pot_gap >= 4 {
        1.0 + (pot_gap as f64 * 0.03).min(0.28)
    } else {
        1.0
    };

    let sell_on_discount = 1.0 - (input.sell_on_pct.clamp(0, 30) as f64 * 0.006);
    let fair_asking =
        (input.market_value_est as f64) * contract_factor * youth_premium * sell_on_discount;

    // A medida que avanzan las rondas, el club cede ligeramente (hasta un 8 %)
    let round_flex = match input.round {
        1 => 1.0,
        2 => 0.96,
        3 => 0.93,
        _ => 0.91,
    };
    // Ruido de umbral por club/jugador (±8%): no hay un precio exacto
    // deducible de la contraoferta.
    let noise_seed = crate::engine::rng::hash_str(&format!(
        "clubneg:{}:{}",
        input.seller_team_id.unwrap_or(0),
        input.ea_player_id.unwrap_or(0)
    ));
    let noise = 0.92 + Rng::new(noise_seed).next_f64() * 0.16;
    let min_acceptable = round_to_50k(fair_asking * round_flex * noise);

    if input.offered_fee >= min_acceptable {
        return ClubNegotiationReply {
            status: "accepted".to_string(),
            counter_fee: None,
            patience_left: input.patience,
            message: format!(
                "{} acepta la oferta de {} €. Ya puedes negociar el contrato con el jugador.",
                input.seller_team_name,
                input.offered_fee
            ),
        };
    }

    let ratio = (input.offered_fee as f64) / (min_acceptable as f64);
    let patience_drop = if ratio < 0.6 {
        45
    } else if ratio < 0.8 {
        28
    } else {
        15
    };
    let next_patience = (input.patience - patience_drop).max(0);

    if next_patience == 0 || input.round >= 4 {
        return ClubNegotiationReply {
            status: "rejected".to_string(),
            counter_fee: None,
            patience_left: 0,
            message: format!(
                "{} ha roto las negociaciones por considerarlo insuficiente.",
                input.seller_team_name
            ),
        };
    }

    // Contraoferta por encima del umbral real (con margen), sin revelarlo.
    let counter = round_to_50k((min_acceptable as f64) * 1.12);
    ClubNegotiationReply {
        status: "counter".to_string(),
        counter_fee: Some(counter),
        patience_left: next_patience,
        message: if ratio < 0.65 {
            format!(
                "{} considera la oferta muy baja; su precio de salida ronda los {} €.",
                input.seller_team_name, counter
            )
        } else {
            format!(
                "{} acerca posturas: pide {} € (cláusula de venta: {}%).",
                input.seller_team_name, counter, input.sell_on_pct
            )
        },
    }
}

/// Evalúa la oferta contractual Jugador ↔ Club (salario semanal, prima, años y cláusula).
pub fn evaluate_player_contract(mut input: ContractOfferInput) -> ContractNegotiationReply {
    input.offered_wage = input.offered_wage.max(0);
    input.base_wage_est = input.base_wage_est.max(0);
    input.signing_bonus = input.signing_bonus.max(0);
    input.release_clause = input.release_clause.map(|c| c.max(0));
    input.patience = input.patience.clamp(0, 100);
    input.player_age = input.player_age.clamp(15, 50);
    let preferred_years = if input.player_age >= 32 {
        2
    } else if input.player_age >= 29 {
        3
    } else {
        4
    };

    let year_diff = (input.offered_years - preferred_years).abs();
    let year_penalty = 1.0 + (year_diff as f64 * 0.06);

    // Una prima de fichaje ayuda a rebajar el salario semanal requerido
    let weekly_bonus_equiv = (input.signing_bonus as f64) / ((input.offered_years.max(1) * 52) as f64);
    let effective_wage = (input.offered_wage as f64) + weekly_bonus_equiv;

    let clause_factor = match input.release_clause {
        Some(c) if c < input.base_wage_est.saturating_mul(400) => 0.94,
        Some(_) => 1.0,
        None => 1.05,
    };

    let round_flex = match input.round {
        1 => 1.05,
        2 => 1.0,
        3 => 0.96,
        _ => 0.94,
    };
    let required_wage =
        round_to_500((input.base_wage_est as f64) * year_penalty * clause_factor * round_flex);

    if effective_wage >= required_wage as f64 && input.offered_years >= 1 && input.offered_years <= 5
    {
        return ContractNegotiationReply {
            status: "accepted".to_string(),
            counter_wage: None,
            counter_years: None,
            counter_bonus: None,
            patience_left: input.patience,
            message: format!(
                "{} y su agente aceptan el contrato ({} €/sem, {} años).",
                input.player_name, input.offered_wage, input.offered_years
            ),
        };
    }

    let ratio = effective_wage / (required_wage as f64);
    let patience_drop = if ratio < 0.7 {
        45
    } else if ratio < 0.88 {
        25
    } else {
        15
    };
    let next_patience = (input.patience - patience_drop).max(0);

    if next_patience == 0 || input.round >= 4 {
        return ContractNegotiationReply {
            status: "rejected".to_string(),
            counter_wage: None,
            counter_years: None,
            counter_bonus: None,
            patience_left: 0,
            message: format!(
                "El agente de {} da por terminadas las conversaciones.",
                input.player_name
            ),
        };
    }

    let counter_wage = round_to_500(required_wage as f64);
    let counter_bonus = round_to_50k(counter_wage.saturating_mul(10) as f64);
    ContractNegotiationReply {
        status: "counter".to_string(),
        counter_wage: Some(counter_wage),
        counter_years: Some(preferred_years),
        counter_bonus: Some(counter_bonus),
        patience_left: next_patience,
        message: format!(
            "El agente de {} pide {} €/sem, {} años y {} € de prima de fichaje.",
            input.player_name, counter_wage, preferred_years, counter_bonus
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_club_negotiation_low_and_fair_offers() {
        let low = evaluate_club_offer(ClubOfferInput {
            player_ovr: 85,
            player_pot: 91,
            player_age: 20,
            contract_until: 2029,
            current_year: 2025,
            market_value_est: 50_000_000,
            seller_team_name: "Villarreal CF".to_string(),
            offered_fee: 10_000_000,
            sell_on_pct: 0,
            round: 1,
            patience: 100,
            release_clause: None,
            seller_team_id: Some(244),
            ea_player_id: Some(101),
        });
        assert_eq!(low.status, "counter");
        assert!(low.counter_fee.unwrap() > 50_000_000);

        let accepted = evaluate_club_offer(ClubOfferInput {
            player_ovr: 85,
            player_pot: 85,
            player_age: 27,
            contract_until: 2026,
            current_year: 2025,
            market_value_est: 40_000_000,
            seller_team_name: "FC Porto".to_string(),
            offered_fee: 35_000_000,
            sell_on_pct: 10,
            round: 1,
            patience: 100,
            release_clause: None,
            seller_team_id: Some(244),
            ea_player_id: Some(101),
        });
        assert_eq!(accepted.status, "accepted");
    }

    #[test]
    fn test_release_clause_auto_accepts() {
        let res = evaluate_club_offer(ClubOfferInput {
            player_ovr: 85,
            player_pot: 85,
            player_age: 27,
            contract_until: 2029,
            current_year: 2025,
            market_value_est: 90_000_000,
            seller_team_name: "FC Porto".to_string(),
            offered_fee: 50_000_000,
            sell_on_pct: 0,
            round: 1,
            patience: 100,
            release_clause: Some(50_000_000),
            seller_team_id: Some(244),
            ea_player_id: Some(101),
        });
        assert_eq!(res.status, "accepted");
    }

    #[test]
    fn test_player_contract_negotiation() {
        let res = evaluate_player_contract(ContractOfferInput {
            player_name: "Samuel Sosa".to_string(),
            player_ovr: 88,
            player_pot: 90,
            player_age: 24,
            base_wage_est: 120_000,
            offered_wage: 130_000,
            offered_years: 4,
            signing_bonus: 500_000,
            release_clause: Some(120_000_000),
            round: 1,
            patience: 100,
        });
        assert_eq!(res.status, "accepted");
    }
}
