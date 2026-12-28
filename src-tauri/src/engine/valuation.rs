//! Valoración única (valor de mercado y salario estimados).
//! Antes había tres copias con valores distintos: db/queries.rs (con POT y
//! edad), engine/inbox.rs (sin edad) y App.tsx (sin POT ni edad). Esta es la
//! fuente canónica; `src/data/selectors.ts` la replica en TypeScript con los
//! mismos coeficientes y redondeos (tests espejo en ambos lados).

/// Minutos estimados por partido cuando no hay minutos reales. Constante
/// única: antes convivían 65/76/78/82/86 según el sitio.
pub const ESTIMATED_MINUTES_PER_APP: i64 = 78;

pub fn estimate_minutes(apps: i64) -> i64 {
    apps.max(0).saturating_mul(ESTIMATED_MINUTES_PER_APP)
}

/// xG estimado a partir de producción y posición. SOLO para mostrar marcado como ≈;
/// no debe persistirse como xG real (ver columnas xg_estimated).
/// Un portero (`position_id == 0`) no acumula xG base por partido jugado.
pub fn estimate_xg(goals: i64, assists: i64, apps: i64, position_id: Option<i64>) -> f64 {
    let g = goals.max(0) as f64;
    let a = assists.max(0) as f64;
    let pj = apps.max(0) as f64;
    let base_per_app = match position_id {
        Some(0) => 0.0,
        Some(1..=8) => 0.02,
        Some(9..=19) => 0.06,
        Some(20..=27) => 0.12,
        _ => 0.05,
    };
    g * 0.85 + a * 0.22 + pj * base_per_app
}

pub fn estimate_market_value(ovr: i64, pot: i64, age: Option<i64>, is_free: bool) -> i64 {
    if is_free || ovr < 45 {
        return 0;
    }
    let eff = (ovr as f64) + ((pot - ovr).max(0) as f64) * 0.30;
    let base = 260_000.0 * 1.195_f64.powf(eff - 55.0);
    let age_factor = match age.unwrap_or(25) {
        a if a <= 21 => 1.2,
        a if a <= 25 => 1.05,
        a if a <= 28 => 0.95,
        a if a <= 31 => 0.68,
        _ => 0.38,
    };
    let val = ((base * age_factor) / 50_000.0).round() as i64 * 50_000;
    val.clamp(50_000, 350_000_000)
}

/// Mediana real `cláusula / valor` medida sobre jugadores de EA FC 25 con `mclp` y `mlvp`.
pub const EA_MEDIAN_CLAUSE_RATIO: f64 = 1.84;

/// Valoración calibrada con años de contrato y referencia de cláusula real (`mclp`).
/// Devuelve `(valor_euros, fuente)` donde `fuente` es `"clause_ref"` o `"estimated"`.
pub fn estimate_market_value_calibrated(
    ovr: i64,
    pot: i64,
    age: Option<i64>,
    is_free: bool,
    release_clause: i64,
    contract_until: i64,
    ref_year: i64,
) -> (i64, &'static str) {
    let base = estimate_market_value(ovr, pot, age, is_free);
    if base <= 0 {
        return (0, "estimated");
    }
    let years_left = if contract_until > 2000 && ref_year > 2000 {
        (contract_until - ref_year).clamp(0, 6)
    } else {
        2
    };
    let contract_adj = match years_left {
        0 => 0.62,
        1 => 0.85,
        _ => 1.0,
    };
    let adjusted = (((base as f64) * contract_adj) / 100_000.0).round() as i64 * 100_000;
    let adjusted = adjusted.clamp(50_000, 350_000_000);

    if release_clause > 0 {
        let ratio = (release_clause as f64) / (base as f64);
        // Solo usar la cláusula como ancla si cae dentro del rango habitual de EA (evita outliers 5x).
        if (1.15..=3.20).contains(&ratio) {
            let implied = (release_clause as f64) / EA_MEDIAN_CLAUSE_RATIO;
            let blended = (implied * 0.55 + (adjusted as f64) * 0.45) / 100_000.0;
            let val = (blended.round() as i64 * 100_000).clamp(50_000, 350_000_000);
            return (val, "clause_ref");
        }
    }
    (adjusted, "estimated")
}

pub fn estimate_weekly_wage(ovr: i64, is_free: bool) -> i64 {
    if is_free || ovr < 45 {
        return 0;
    }
    let w = (1_200.0 * 1.188_f64.powf((ovr - 55) as f64) / 500.0).round() as i64 * 500;
    w.clamp(500, 900_000)
}

/// Factor de precio según años de contrato restantes (compartido por la
/// negociación club↔club y las ofertas entrantes del buzón).
pub fn contract_factor(years_left: i64) -> f64 {
    match years_left.max(0) {
        0 => 0.55,
        1 => 0.78,
        2 => 0.98,
        3 => 1.12,
        _ => 1.26,
    }
}

/// Ventana de fichajes abierta: enero completo y 15/6–31/8.
pub fn is_transfer_window_open(month: i64, day: i64) -> bool {
    month == 1 || (month == 6 && day >= 15) || month == 7 || month == 8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valuation_matches_ts_mirror_fixtures() {
        // Mismos casos que src/data/selectors.test.ts: si cambian aquí,
        // deben cambiar allí (y viceversa).
        assert_eq!(estimate_market_value(88, 90, Some(26), false), 98_250_000);
        assert_eq!(estimate_market_value(80, 80, Some(25), false), 23_450_000);
        assert_eq!(estimate_market_value(70, 78, Some(20), false), 6_900_000);
        assert_eq!(estimate_market_value(85, 85, Some(33), false), 20_700_000);
        assert_eq!(estimate_market_value(60, 60, None, true), 0);
        assert_eq!(estimate_weekly_wage(80, false), 89_000);
        assert_eq!(estimate_weekly_wage(70, false), 16_000);
        assert_eq!(estimate_minutes(10), 780);
        assert!((estimate_xg(10, 5, 20, Some(25)) - 12.0).abs() < 1e-9);
        assert!((estimate_xg(0, 0, 20, Some(0)) - 0.0).abs() < 1e-9);
        assert!((estimate_xg(0, 0, 20, Some(5)) - 0.4).abs() < 1e-9);
    }

    #[test]
    fn calibrated_value_applies_contract_expiry_and_clause_band() {
        // Último año de contrato reduce sensiblemente el valor (caso tipo Semm Renders).
        let (v_exp, src_exp) = estimate_market_value_calibrated(87, 87, Some(34), false, 0, 2042, 2042);
        let (v_ok, _) = estimate_market_value_calibrated(87, 87, Some(34), false, 0, 2045, 2042);
        assert_eq!(src_exp, "estimated");
        assert!(v_exp < v_ok);

        // Cláusula normal (~1.84x) ancla y etiqueta como clause_ref.
        let (v_rc, src_rc) =
            estimate_market_value_calibrated(88, 90, Some(26), false, 190_000_000, 2046, 2042);
        assert_eq!(src_rc, "clause_ref");
        assert!(v_rc >= 95_000_000 && v_rc <= 110_000_000);

        // Cláusula extrema (> 3.2x) se ignora para no inflar el valor.
        let (v_out, src_out) =
            estimate_market_value_calibrated(88, 91, Some(26), false, 583_800_000, 2046, 2042);
        assert_eq!(src_out, "estimated");
        assert!(v_out < 130_000_000);
    }
}
