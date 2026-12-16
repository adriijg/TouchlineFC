//! RNG determinista compartido por los motores (SplitMix64).
//! Sustituye las semillas de reloj y los bits correlacionados de LCG caseros:
//! misma semilla => misma secuencia, reproducible en tests Monte Carlo.

#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniforme en [0, 1).
    pub fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) / ((1_u64 << 53) as f64)
    }

    /// Entero en [0, n). n<=0 => 0.
    pub fn below(&mut self, n: i64) -> i64 {
        if n <= 0 {
            return 0;
        }
        (self.next_u64() % (n as u64)) as i64
    }

    pub fn bernoulli(&mut self, p: f64) -> bool {
        self.next_f64() < p.clamp(0.0, 1.0)
    }

    /// Normal estándar (Box-Muller).
    pub fn normal(&mut self) -> f64 {
        let u1 = self.next_f64().max(1e-12);
        let u2 = self.next_f64();
        (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
    }

    /// Duración lognormal con mediana y sigma dados, acotada a [min, max].
    pub fn lognormal_days(&mut self, median: f64, sigma: f64, min: i64, max: i64) -> i64 {
        let v = (median.ln() + sigma * self.normal()).exp();
        (v.round() as i64).clamp(min, max)
    }

    /// Poisson(lambda) por método de Knuth (lambda moderado, < 100).
    pub fn poisson(&mut self, lambda: f64) -> i64 {
        if lambda <= 0.0 {
            return 0;
        }
        let l = (-lambda.min(100.0)).exp();
        let mut k = 0_i64;
        let mut p = 1.0_f64;
        loop {
            k += 1;
            p *= self.next_f64().max(1e-12);
            if p <= l || k > 500 {
                return k - 1;
            }
        }
    }

    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.below((i + 1) as i64) as usize;
            items.swap(i, j);
        }
    }
}

/// Hash estable de una cadena (FNV-1a + finalizador SplitMix) para semillas
/// derivadas de carrera+fecha o variantes por dedupe_key.
pub fn hash_str(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let mut rng = Rng::new(h);
    rng.next_u64()
}

/// Semilla de carrera+fecha: estable entre reaperturas el mismo día in-game,
/// distinta al avanzar la fecha (sin depender del reloj real).
pub fn career_date_seed(career_key: &str, in_game_date: &str, salt: u64) -> u64 {
    hash_str(&format!("{career_key}|{in_game_date}")) ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitmix_is_deterministic_and_uniformish() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        let mut sum = 0.0;
        for _ in 0..10_000 {
            let (x, y) = (a.next_f64(), b.next_f64());
            assert_eq!(x, y);
            assert!((0.0..1.0).contains(&x));
            sum += x;
        }
        let mean = sum / 10_000.0;
        assert!((0.47..0.53).contains(&mean), "media {mean}");
    }

    #[test]
    fn poisson_mean_matches_lambda() {
        let mut rng = Rng::new(7);
        let n = 20_000;
        let total: i64 = (0..n).map(|_| rng.poisson(12.0)).sum();
        let mean = total as f64 / n as f64;
        assert!((11.5..12.5).contains(&mean), "media poisson {mean}");
    }
}
