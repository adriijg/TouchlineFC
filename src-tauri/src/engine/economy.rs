//! Motor Económico por Escalón y Objetivos (Pérdidas / Mantenerse / Beneficios),
//! Valoración Dinámica Calibrada con EA FC 25 e IA de Mercado por Necesidades y Edad.
//!
//! Principios de diseño:
//! 1. **Fin de la inflación infinita**: cumplir objetivos = `Mantenerse` (`BreakEven`).
//!    Un club de media tabla jamás acumula 100M€ en la temporada 7 por inercia.
//! 2. **Riesgo financiero real**:
//!    - Si un `Coloso Mundial` (ej. Real Madrid) o `Élite Europea` cae fuera de Champions o
//!      fracasa estrepitosamente en Liga, sufre **pérdidas severas** (`Loss`).
//!    - Si un `Aspirante Europeo` entra un año en Europa gana un plus moderado (`+8M..+22M€`),
//!      pero si al año siguiente queda fuera de Europa con masa salarial inflada, entra en pérdidas
//!      y queda **obligado a vender** (`must_sell = true`).
//! 3. **IA de fichajes inteligente**:
//!    - Los clubes top reemplazan titulares envejecidos (`35–40` años) por talento joven (`19–26`)
//!      o estrellas emergentes de media tabla (`is_breakout_star`), respetando su presupuesto real.

use serde::{Deserialize, Serialize};

use crate::engine::valuation;

/// Escalón estructural del club en el fútbol profesional.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClubTier {
    /// OVR >= 85 (Real Madrid, Man City, Bayern...): obligados a luchar títulos y semifinales UCL.
    WorldGiant,
    /// OVR 81..=84 (Atlético, Arsenal, Inter, Dortmund...): su economía exige Champions anual.
    EuropeanElite,
    /// OVR 77..=80 (Villarreal, Betis, Brighton, Eintracht...): luchan plazas europeas; sensibles a caerse de Europa.
    EuropeanContender,
    /// OVR 73..=76 (Media tabla de grandes ligas): presupuesto contenido y techo duro anti-inflación.
    MidTable,
    /// OVR <= 72 (Permanencia / Segunda división): economía de supervivencia y formación.
    Modest,
}

impl ClubTier {
    pub fn from_club(team_ovr: i64, reputation: i64) -> Self {
        let score = team_ovr.max(reputation.min(88));
        match score {
            s if s >= 85 => Self::WorldGiant,
            81..=84 => Self::EuropeanElite,
            77..=80 => Self::EuropeanContender,
            73..=76 => Self::MidTable,
            _ => Self::Modest,
        }
    }

    pub fn label_es(self) -> &'static str {
        match self {
            Self::WorldGiant => "Coloso Mundial",
            Self::EuropeanElite => "Élite Europea",
            Self::EuropeanContender => "Aspirante Europeo",
            Self::MidTable => "Media Tabla",
            Self::Modest => "Club Modesto",
        }
    }

    /// Presupuesto estructural sostenible cuando el club cumple exactamente su objetivo (`BreakEven`).
    pub fn sustainable_budget(self) -> i64 {
        match self {
            Self::WorldGiant => 115_000_000,
            Self::EuropeanElite => 68_000_000,
            Self::EuropeanContender => 32_000_000,
            Self::MidTable => 15_000_000,
            Self::Modest => 4_500_000,
        }
    }

    /// Techo duro de presupuesto acumulado para impedir inflación irreal en temporadas avanzadas
    /// (ej. ningún club de media tabla tendrá 100M€ en la temporada 7 salvo venta extraordinaria ese mismo verano).
    pub fn hard_budget_ceiling(self) -> i64 {
        match self {
            Self::WorldGiant => 210_000_000,
            Self::EuropeanElite => 125_000_000,
            Self::EuropeanContender => 58_000_000,
            Self::MidTable => 32_000_000,
            Self::Modest => 12_000_000,
        }
    }

    /// Oferta máxima por un único futbolista según escalón.
    pub fn max_single_signing_fee(self) -> i64 {
        match self {
            Self::WorldGiant => 155_000_000,
            Self::EuropeanElite => 85_000_000,
            Self::EuropeanContender => 36_000_000,
            Self::MidTable => 18_000_000,
            Self::Modest => 6_000_000,
        }
    }

    /// Posición liguera mínima esperada por la directiva.
    pub fn expected_league_pos(self) -> i64 {
        match self {
            Self::WorldGiant => 2,
            Self::EuropeanElite => 4,
            Self::EuropeanContender => 7,
            Self::MidTable => 13,
            Self::Modest => 17,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EuropeanQualification {
    ChampionsLeague,
    EuropaLeague,
    ConferenceLeague,
    None,
}

impl EuropeanQualification {
    pub fn code(self) -> &'static str {
        match self {
            Self::ChampionsLeague => "ucl",
            Self::EuropaLeague => "uel",
            Self::ConferenceLeague => "uecl",
            Self::None => "none",
        }
    }
}

/// Los 3 únicos estados financieros posibles al cierre de ejercicio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinancialOutcome {
    Loss,
    BreakEven,
    Profit,
}

impl FinancialOutcome {
    pub fn label_es(self) -> &'static str {
        match self {
            Self::Loss => "Pérdidas",
            Self::BreakEven => "Equilibrio (Mantenerse)",
            Self::Profit => "Beneficios",
        }
    }
}

/// Calcula el valor de mercado dinámico de un futbolista combinando:
/// 1) Curva base OVR/POT/Edad calibrada con EA FC 25.
/// 2) Ancla real leída de `career_playercontract` en EA (`release_clause` y `wage`) si existe.
/// 3) Multiplicador de rendimiento actual y confianza (`-28%` en año pésimo, `+38%` en explosión).
pub fn estimate_dynamic_ea_value(
    ovr: i64,
    pot: i64,
    age: i64,
    ea_wage_weekly: Option<i64>,
    ea_release_clause: Option<i64>,
    ovr_perf_delta: i64,
    confidence: i64,
    is_free: bool,
) -> i64 {
    if is_free || ovr < 45 {
        return 0;
    }
    let base = valuation::estimate_market_value(ovr, pot, Some(age), false) as f64;

    // En EA FC 25 la mediana real `cláusula / valor` medida es ~1.84x.
    let ea_anchor = if let Some(rc) = ea_release_clause.filter(|c| *c >= 500_000) {
        let implied = (rc as f64) / valuation::EA_MEDIAN_CLAUSE_RATIO;
        if implied >= base * 0.55 && implied <= base * 1.85 {
            Some(implied)
        } else {
            None
        }
    } else if let Some(w) = ea_wage_weekly.filter(|w| *w >= 1_500) {
        // Sueldo semanal en EA: ~52 semanas * ~4.5..6.5x según edad
        let mult = if age <= 24 { 6.2 } else if age <= 29 { 5.0 } else { 2.8 };
        let implied = (w as f64) * 52.0 * mult;
        if implied >= base * 0.60 && implied <= base * 1.65 {
            Some(implied)
        } else {
            None
        }
    } else {
        None
    };

    let anchored = match ea_anchor {
        Some(a) => base * 0.65 + a * 0.35,
        None => base,
    };

    // Factor por forma/rendimiento de temporada y confianza
    let perf_factor = (1.0 + (ovr_perf_delta as f64) * 0.085 + ((confidence - 65) as f64) * 0.0025)
        .clamp(0.72, 1.38);

    // Penalización adicional para veteranos 35-40+ años en mercado real
    let vet_factor = if age >= 38 {
        0.35
    } else if age >= 35 {
        0.58
    } else {
        1.0
    };

    let val = ((anchored * perf_factor * vet_factor) / 50_000.0).round() as i64 * 50_000;
    val.clamp(50_000, 350_000_000)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClubFinancialInput {
    pub ea_team_id: i64,
    pub team_name: String,
    pub team_ovr: i64,
    pub reputation: i64,
    pub current_budget: i64,
    pub annual_wage_bill: i64,
    pub league_pos: i64,
    pub total_league_teams: i64,
    pub won_major_trophy: bool,
    pub qualified_europe: EuropeanQualification,
    pub played_europe_this_year: bool,
    pub net_transfer_balance: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClubFinancialReport {
    pub ea_team_id: i64,
    pub team_name: String,
    pub tier: ClubTier,
    pub tier_label: String,
    pub outcome: FinancialOutcome,
    pub outcome_label: String,
    pub prev_budget: i64,
    pub delta_budget: i64,
    pub new_budget: i64,
    pub must_sell: bool,
    pub summary: String,
}

/// Evalúa el ejercicio económico del club sin inflación artificial: Pérdidas, Mantenerse o Beneficios.
pub fn evaluate_club_season_finances(inp: &ClubFinancialInput) -> ClubFinancialReport {
    let tier = ClubTier::from_club(inp.team_ovr, inp.reputation);
    let exp_pos = tier.expected_league_pos();
    let sustainable = tier.sustainable_budget();
    let ceiling = tier.hard_budget_ceiling();
    let prev = inp.current_budget.max(0);

    let (outcome, operational_delta, mut must_sell, reason) = match tier {
        ClubTier::WorldGiant => {
            if inp.qualified_europe != EuropeanQualification::ChampionsLeague {
                let severe_debt = prev < (sustainable as f64 * 0.85) as i64;
                (
                    FinancialOutcome::Loss,
                    -36_000_000,
                    severe_debt,
                    if severe_debt {
                        "Varias malas campañas sin Champions agotan el salvavidas del coloso: pérdidas graves y obligación de vender."
                    } else {
                        "Pérdidas por quedarse fuera de Champions. El salvavidas de coloso absorbe parte del golpe este año, pero repetirlo obligará a vender."
                    },
                )
            } else if !inp.won_major_trophy && inp.league_pos > 2 {
                (
                    FinancialOutcome::Loss,
                    -15_000_000,
                    false,
                    "Temporada discreta sin títulos ni liderato: leve ajuste en pérdidas sin desmantelar la plantilla.",
                )
            } else if inp.won_major_trophy && inp.league_pos == 1 {
                (
                    FinancialOutcome::Profit,
                    22_000_000,
                    false,
                    "Superávit por títulos y premios UEFA: margen extra para rejuvenecer la plantilla.",
                )
            } else {
                (
                    FinancialOutcome::BreakEven,
                    0,
                    false,
                    "Objetivos cumplidos: cuentas en equilibrio y presupuesto estable sin inflación artificial.",
                )
            }
        }
        ClubTier::EuropeanElite => {
            if inp.qualified_europe != EuropeanQualification::ChampionsLeague {
                (
                    FinancialOutcome::Loss,
                    -32_000_000,
                    true,
                    "Pérdidas estructurales por no entrar en Champions League; el club necesita vender antes de fichar.",
                )
            } else if inp.won_major_trophy || inp.league_pos <= 2 {
                (
                    FinancialOutcome::Profit,
                    16_000_000,
                    false,
                    "Beneficio deportivo por superar objetivos en Liga/Europa.",
                )
            } else {
                (
                    FinancialOutcome::BreakEven,
                    0,
                    false,
                    "Clasificación Champions asegurada: estabilidad presupuestaria.",
                )
            }
        }
        ClubTier::EuropeanContender => {
            if inp.qualified_europe == EuropeanQualification::ChampionsLeague {
                (
                    FinancialOutcome::Profit,
                    20_000_000,
                    false,
                    "Inyección histórica por clasificarse a Champions League.",
                )
            } else if matches!(
                inp.qualified_europe,
                EuropeanQualification::EuropaLeague | EuropeanQualification::ConferenceLeague
            ) {
                (
                    FinancialOutcome::Profit,
                    9_500_000,
                    false,
                    "Beneficio moderado por clasificación europea para reinvertir con cabeza.",
                )
            } else if inp.played_europe_this_year && inp.league_pos > exp_pos + 2 {
                (
                    FinancialOutcome::Loss,
                    -16_500_000,
                    true,
                    "Resaca europea: tras jugar en Europa, quedarse fuera este año dispara el déficit salarial y obliga a vender.",
                )
            } else if inp.league_pos > exp_pos + 4 {
                (
                    FinancialOutcome::Loss,
                    -10_000_000,
                    true,
                    "Temporada muy por debajo de objetivos: recorte presupuestario.",
                )
            } else {
                (
                    FinancialOutcome::BreakEven,
                    0,
                    false,
                    "Temporada dentro del guion del club: presupuesto mantenido.",
                )
            }
        }
        ClubTier::MidTable => {
            if inp.qualified_europe != EuropeanQualification::None {
                (
                    FinancialOutcome::Profit,
                    12_000_000,
                    false,
                    "Clasificación europea inesperada: beneficio moderado y realista para reforzar el equipo.",
                )
            } else if inp.played_europe_this_year {
                (
                    FinancialOutcome::Loss,
                    -9_500_000,
                    true,
                    "Caída de ingresos tras salir de Europa: toca ajustar sueldos y vender.",
                )
            } else if inp.league_pos >= inp.total_league_teams.saturating_sub(2) {
                (
                    FinancialOutcome::Loss,
                    -7_500_000,
                    true,
                    "Golpe económico por descenso / borde del abismo.",
                )
            } else {
                (
                    FinancialOutcome::BreakEven,
                    0,
                    false,
                    "Permanencia cumplida: economía equilibrada sin crecimiento artificial.",
                )
            }
        }
        ClubTier::Modest => {
            if inp.league_pos <= 8 {
                (
                    FinancialOutcome::Profit,
                    3_500_000,
                    false,
                    "Gran campaña para un club modesto: pequeño superávit para fichajes.",
                )
            } else if inp.league_pos >= inp.total_league_teams.saturating_sub(2) {
                (
                    FinancialOutcome::Loss,
                    -2_500_000,
                    true,
                    "Pérdidas por zona de descenso: venta necesaria de activos.",
                )
            } else {
                (
                    FinancialOutcome::BreakEven,
                    0,
                    false,
                    "Supervivencia lograda: cuentas en equilibrio.",
                )
            }
        }
    };

    // Regresión gradual (sin confiscaciones bruscas): 1 mala temporada de un coloso no borra 300M€;
    // 2-3 malas campañas seguidas sí lo acercan al suelo sostenible.
    let base_anchor = if prev > sustainable && outcome == FinancialOutcome::BreakEven {
        prev
    } else {
        ((prev as f64) * 0.80 + (sustainable as f64) * 0.20).round() as i64
    };
    let net_sales_reinvest = if inp.net_transfer_balance > 0 {
        (inp.net_transfer_balance as f64 * 0.55).round() as i64
    } else {
        (inp.net_transfer_balance as f64 * 0.35).round() as i64
    };

    let raw_new = (base_anchor + operational_delta + net_sales_reinvest).max(500_000);
    // Tope anti-inflación suave: si el club ya superaba el techo (ej. ahorro previo en EA),
    // recorta como máximo un 15% por ejercicio en vez de confiscar cientos de millones de golpe.
    let effective_ceiling = if inp.net_transfer_balance > 20_000_000 {
        ceiling + (inp.net_transfer_balance / 3).min(25_000_000)
    } else {
        ceiling
    };
    let capped_budget = if raw_new > effective_ceiling {
        if prev > effective_ceiling {
            let max_drop = (prev as f64 * 0.85).round() as i64;
            raw_new.min(max_drop.max(effective_ceiling))
        } else {
            effective_ceiling
        }
    } else {
        raw_new
    };
    let new_budget = capped_budget.max(500_000);
    if outcome == FinancialOutcome::Loss && new_budget < sustainable / 2 {
        must_sell = true;
    }
    let summary = if prev > effective_ceiling && new_budget < prev && outcome == FinancialOutcome::BreakEven {
        format!("{reason} (ajuste gradual de tesorería hacia el techo sostenible de {} M€).", effective_ceiling / 1_000_000)
    } else {
        reason.to_string()
    };

    ClubFinancialReport {
        ea_team_id: inp.ea_team_id,
        team_name: inp.team_name.clone(),
        tier,
        tier_label: tier.label_es().to_string(),
        outcome,
        outcome_label: outcome.label_es().to_string(),
        prev_budget: prev,
        delta_budget: new_budget - prev,
        new_budget,
        must_sell,
        summary,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiMarketPlayer {
    pub ea_player_id: i64,
    pub name: String,
    pub ea_team_id: i64,
    pub team_name: String,
    pub position_group: String, // "GK" | "DEF" | "MID" | "ATT"
    pub position: String,
    pub age: i64,
    pub ovr: i64,
    pub pot: i64,
    pub market_value: i64,
    pub wage: i64,
    pub is_breakout_star: bool,
    pub is_loaned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiMarketClub {
    pub ea_team_id: i64,
    pub name: String,
    pub ovr: i64,
    pub reputation: i64,
    pub budget: i64,
    pub must_sell: bool,
    pub is_user_team: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannedAiTransfer {
    pub ea_player_id: i64,
    pub player_name: String,
    pub player_age: i64,
    pub player_ovr: i64,
    pub from_team_id: i64,
    pub from_team_name: String,
    pub to_team_id: i64,
    pub to_team_name: String,
    pub fee: i64,
    pub wage: i64,
    pub contract_months: i64,
    pub reason: String,
}

/// Planifica movimientos inteligentes de mercado para clubes IA:
/// 1) Relevo generacional obligatorio en clubes `WorldGiant`/`EuropeanElite` cuando un titular tiene `>= 35` años.
/// 2) Caza de estrellas emergentes (`is_breakout_star`) de media tabla por parte de clubes grandes con liquidez.
/// 3) Respeto estricto al presupuesto real y al techo de oferta por escalón (cero ofertas de 100M€ de media tabla).
pub fn plan_smart_ai_transfers(
    clubs: &[AiMarketClub],
    players: &[AiMarketPlayer],
    max_deals: usize,
) -> Vec<PlannedAiTransfer> {
    let mut deals = Vec::new();
    if max_deals == 0 {
        return deals;
    }

    let mut budgets: std::collections::HashMap<i64, i64> =
        clubs.iter().map(|c| (c.ea_team_id, c.budget)).collect();
    let club_map: std::collections::HashMap<i64, &AiMarketClub> =
        clubs.iter().map(|c| (c.ea_team_id, c)).collect();
    let mut moved_players: std::collections::HashSet<i64> = std::collections::HashSet::new();

    // Ordenar compradores: primero gigantes y élites con presupuesto real
    let mut buyers: Vec<&AiMarketClub> = clubs
        .iter()
        .filter(|c| !c.is_user_team && !c.must_sell && c.budget >= 8_000_000)
        .collect();
    buyers.sort_by(|a, b| b.ovr.cmp(&a.ovr).then_with(|| b.budget.cmp(&a.budget)));

    for buyer in buyers {
        if deals.len() >= max_deals {
            break;
        }
        let tier = ClubTier::from_club(buyer.ovr, buyer.reputation);
        let avail_budget = *budgets.get(&buyer.ea_team_id).unwrap_or(&0);
        let max_fee = avail_budget.min(tier.max_single_signing_fee());
        if max_fee < 6_000_000 {
            continue;
        }

        let squad: Vec<&AiMarketPlayer> = players
            .iter()
            .filter(|p| p.ea_team_id == buyer.ea_team_id && !moved_players.contains(&p.ea_player_id))
            .collect();
        if squad.is_empty() {
            continue;
        }

        // Detectar necesidad prioritaria:
        // A) Titular envejecido (>= 35 años, especialmente 37-40) en club top/élite
        // B) Línea más débil respecto al OVR del club
        let mut target_group: Option<(String, String)> = None;

        if matches!(tier, ClubTier::WorldGiant | ClubTier::EuropeanElite) {
            let mut aging: Vec<&&AiMarketPlayer> = squad
                .iter()
                .filter(|p| p.age >= 35 && p.ovr >= buyer.ovr - 4)
                .collect();
            aging.sort_by(|a, b| b.age.cmp(&a.age).then_with(|| b.ovr.cmp(&a.ovr)));
            if let Some(vet) = aging.first() {
                target_group = Some((
                    vet.position_group.clone(),
                    format!("Relevo generacional de {} ({} años)", vet.name, vet.age),
                ));
            }
        }

        if target_group.is_none() {
            for grp in ["ATT", "MID", "DEF", "GK"] {
                let best_in_grp = squad
                    .iter()
                    .filter(|p| p.position_group == grp)
                    .map(|p| p.ovr)
                    .max()
                    .unwrap_or(0);
                if best_in_grp < buyer.ovr - 2 {
                    target_group = Some((
                        grp.to_string(),
                        format!("Refuerzo titular en línea {}", grp),
                    ));
                    break;
                }
            }
        }

        let Some((needed_grp, reason_prefix)) = target_group else {
            continue;
        };

        // Buscar candidato joven (18..=26) o estrella emergente (<= 27) de un club vendedor (no del usuario)
        let min_target_ovr = (buyer.ovr - 3).max(73);
        let mut candidates: Vec<&AiMarketPlayer> = players
            .iter()
            .filter(|p| {
                p.ea_team_id != buyer.ea_team_id
                    && !p.is_loaned
                    && !moved_players.contains(&p.ea_player_id)
                    && p.position_group == needed_grp
                    && p.age <= 27
                    && p.ovr >= min_target_ovr
                    && p.market_value > 0
                    && p.market_value <= max_fee
                    && club_map
                        .get(&p.ea_team_id)
                        .map(|seller| {
                            !seller.is_user_team
                                && (seller.must_sell || seller.ovr < buyer.ovr || p.is_breakout_star)
                        })
                        .unwrap_or(false)
            })
            .collect();

        // Priorizar estrellas emergentes (`is_breakout_star`), clubes obligados a vender (`must_sell`), juventud y POT
        candidates.sort_by(|a, b| {
            let sa = club_map.get(&a.ea_team_id).map(|s| s.must_sell).unwrap_or(false);
            let sb = club_map.get(&b.ea_team_id).map(|s| s.must_sell).unwrap_or(false);
            let score_a = a.ovr * 3 + a.pot * 2 - a.age * 2
                + if a.is_breakout_star { 14 } else { 0 }
                + if sa { 8 } else { 0 };
            let score_b = b.ovr * 3 + b.pot * 2 - b.age * 2
                + if b.is_breakout_star { 14 } else { 0 }
                + if sb { 8 } else { 0 };
            score_b.cmp(&score_a)
        });

        if let Some(chosen) = candidates.first() {
            let seller_must_sell = club_map
                .get(&chosen.ea_team_id)
                .map(|s| s.must_sell)
                .unwrap_or(false);
            let fee_mult = if seller_must_sell {
                0.90
            } else if chosen.is_breakout_star {
                1.12
            } else {
                1.02
            };
            let fee = (((chosen.market_value as f64 * fee_mult) / 50_000.0).round() as i64 * 50_000)
                .clamp(500_000, max_fee);
            let contract_months = if chosen.age <= 24 { 60 } else { 48 };
            let reason = if chosen.is_breakout_star {
                format!("{reason_prefix} · explosión goleadora en {}", chosen.team_name)
            } else if seller_must_sell {
                format!("{reason_prefix} · venta por necesidad económica de {}", chosen.team_name)
            } else {
                reason_prefix
            };

            *budgets.entry(buyer.ea_team_id).or_insert(0) -= fee;
            *budgets.entry(chosen.ea_team_id).or_insert(0) += fee;
            moved_players.insert(chosen.ea_player_id);

            deals.push(PlannedAiTransfer {
                ea_player_id: chosen.ea_player_id,
                player_name: chosen.name.clone(),
                player_age: chosen.age,
                player_ovr: chosen.ovr,
                from_team_id: chosen.ea_team_id,
                from_team_name: chosen.team_name.clone(),
                to_team_id: buyer.ea_team_id,
                to_team_name: buyer.name.clone(),
                fee,
                wage: chosen.wage.max(valuation::estimate_weekly_wage(chosen.ovr, false)),
                contract_months,
                reason,
            });
        }
    }

    deals
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn giant_missing_champions_uses_safety_net_first_then_must_sell() {
        let base = ClubFinancialInput {
            ea_team_id: 243,
            team_name: "Real Madrid".to_string(),
            team_ovr: 86,
            reputation: 90,
            current_budget: 140_000_000,
            annual_wage_bill: 240_000_000,
            league_pos: 5,
            total_league_teams: 20,
            won_major_trophy: false,
            qualified_europe: EuropeanQualification::EuropaLeague,
            played_europe_this_year: true,
            net_transfer_balance: 0,
        };
        // 1ª mala temporada con caja saneada: pérdidas, pero el salvavidas evita venta forzada.
        let rep1 = evaluate_club_season_finances(&base);
        assert_eq!(rep1.tier, ClubTier::WorldGiant);
        assert_eq!(rep1.outcome, FinancialOutcome::Loss);
        assert!(rep1.new_budget < rep1.prev_budget);
        assert!(!rep1.must_sell);

        // Varias malas temporadas con caja tocada: ahora sí obligación de vender.
        let mut strained = base;
        strained.current_budget = 85_000_000;
        let rep2 = evaluate_club_season_finances(&strained);
        assert_eq!(rep2.outcome, FinancialOutcome::Loss);
        assert!(rep2.must_sell);
    }

    #[test]
    fn midtable_club_never_inflates_to_100m_over_seven_seasons() {
        let mut budget = 18_000_000;
        for _season in 1..=7 {
            let rep = evaluate_club_season_finances(&ClubFinancialInput {
                ea_team_id: 479,
                team_name: "CA Osasuna".to_string(),
                team_ovr: 75,
                reputation: 74,
                current_budget: budget,
                annual_wage_bill: 28_000_000,
                league_pos: 10,
                total_league_teams: 20,
                won_major_trophy: false,
                qualified_europe: EuropeanQualification::None,
                played_europe_this_year: false,
                net_transfer_balance: 0,
            });
            assert_eq!(rep.outcome, FinancialOutcome::BreakEven);
            budget = rep.new_budget;
        }
        assert!(
            budget <= 32_000_000,
            "Un club de media tabla nunca debe inflarse hacia 100M€ en la temporada 7: budget={budget}"
        );
    }

    #[test]
    fn contender_dropping_out_of_europe_suffers_loss_and_must_sell() {
        let rep = evaluate_club_season_finances(&ClubFinancialInput {
            ea_team_id: 449,
            team_name: "Real Betis".to_string(),
            team_ovr: 79,
            reputation: 79,
            current_budget: 35_000_000,
            annual_wage_bill: 65_000_000,
            league_pos: 12,
            total_league_teams: 20,
            won_major_trophy: false,
            qualified_europe: EuropeanQualification::None,
            played_europe_this_year: true,
            net_transfer_balance: 0,
        });
        assert_eq!(rep.outcome, FinancialOutcome::Loss);
        assert!(rep.must_sell);
    }

    #[test]
    fn top_club_replaces_40_year_old_starter_with_young_breakout_star() {
        let clubs = vec![
            AiMarketClub {
                ea_team_id: 243,
                name: "Real Madrid".to_string(),
                ovr: 86,
                reputation: 92,
                budget: 110_000_000,
                must_sell: false,
                is_user_team: false,
            },
            AiMarketClub {
                ea_team_id: 450,
                name: "RC Celta".to_string(),
                ovr: 77,
                reputation: 76,
                budget: 16_000_000,
                must_sell: false,
                is_user_team: false,
            },
        ];
        let players = vec![
            AiMarketPlayer {
                ea_player_id: 901,
                name: "Veterano 40".to_string(),
                ea_team_id: 243,
                team_name: "Real Madrid".to_string(),
                position_group: "ATT".to_string(),
                position: "DC".to_string(),
                age: 40,
                ovr: 85,
                pot: 85,
                market_value: 8_000_000,
                wage: 180_000,
                is_breakout_star: false,
                is_loaned: false,
            },
            AiMarketPlayer {
                ea_player_id: 902,
                name: "Goleador Revelación".to_string(),
                ea_team_id: 450,
                team_name: "RC Celta".to_string(),
                position_group: "ATT".to_string(),
                position: "DC".to_string(),
                age: 22,
                ovr: 83,
                pot: 89,
                market_value: 52_000_000,
                wage: 45_000,
                is_breakout_star: true,
                is_loaned: false,
            },
        ];
        let deals = plan_smart_ai_transfers(&clubs, &players, 3);
        assert_eq!(deals.len(), 1);
        assert_eq!(deals[0].ea_player_id, 902);
        assert_eq!(deals[0].to_team_id, 243);
        assert!(deals[0].reason.contains("Relevo generacional"));
    }
}
