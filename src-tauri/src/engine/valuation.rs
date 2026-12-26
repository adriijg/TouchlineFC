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
}
