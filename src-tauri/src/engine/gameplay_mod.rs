//! Motor desacoplado del «Touchline Engine & Gameplay Mod» (preparado para EA FC 25 → FC 27).
//!
//! Divide el mod de código en dos motores complementarios sin tocar binarios de EA:
//! 1. **Motor de IA Rival Contextual y Gameplay en Caliente (`GameplayAttribulator`)**:
//!    calcula multiplicadores semánticos por familia (`gp_cpuai`, `gp_defense`, `gp_goalkeeper`,
//!    `gp_physics`, `gp_actor`, `gp_foul`) combinando un preset base (o sliders propios) con el
//!    contexto real del próximo partido (OVR del rival, localía, competición, moral del vestuario).
//!    Al resolverse por rutas declarativas sobre `gameplayattribdb`, es portable entre entregas
//!    (FC 25 / FC 26 / FC 27) sin depender de offsets de RAM.
//! 2. **Motor de Simulación de Partidos y Reglas de Modo Carrera (`dlc_FootballCompEng`)**:
//!    genera e instala/desinstala de forma reversible archivos `.ini` en
//!    `C:\FC 25 Live Editor\mods\legacy\dlc\dlc_FootballCompEng\dlc\FootballCompEng\data\`
//!    (`simsettings.ini`, `matchimportance.ini`, `transfers.ini`, `playergrowth.ini`, `playerretirement.ini`).

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Identificadores de preset de gameplay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameplayPresetId {
    Vanilla,
    TouchlineFm,
    TacticalDuel,
    ChampionsNight,
    Custom,
}

impl Default for GameplayPresetId {
    fn default() -> Self {
        Self::TouchlineFm
    }
}

/// Sliders maestros de gameplay (`0.50` a `1.50`, donde `1.00` = comportamiento EA original).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameplaySliders {
    /// Ritmo global, aceleración y velocidad punta en carrera (`< 1.0` = más pausado y realista).
    pub game_pace: f64,
    /// Peso, fricción e inercia del balón (`> 1.0` = balón menos flotante / menos ping-pong).
    pub ball_weight: f64,
    /// Velocidad mental de la CPU (inverso de `kickdelay`: `> 1.0` = decide y circula más rápido).
    pub cpu_decision_speed: f64,
    /// Presión defensiva, marcaje estrecho e intercepciones de la CPU (`gp_cpuai` + `gp_defense`).
    pub cpu_pressing: f64,
    /// Riesgo de la CPU en pases filtrados, centros y cambios de orientación.
    pub cpu_pass_risk: f64,
    /// Agresividad de tiro de la CPU (disparos desde la frontal y desmarques al área).
    pub cpu_shot_aggression: f64,
    /// Nivel y reflejos de los porteros (`gp_goalkeeper`).
    pub gk_reflex_scale: f64,
    /// Error humano en primer toque, pases forzados y tiros desequilibrados (`> 1.0` = más realista).
    pub human_error_scale: f64,
    /// Contacto físico, disputas cuerpo a cuerpo y frecuencia de faltas tácticas.
    pub physicality_fouls: f64,
}

impl GameplaySliders {
    pub fn vanilla() -> Self {
        Self {
            game_pace: 1.00,
            ball_weight: 1.00,
            cpu_decision_speed: 1.00,
            cpu_pressing: 1.00,
            cpu_pass_risk: 1.00,
            cpu_shot_aggression: 1.00,
            gk_reflex_scale: 1.00,
            human_error_scale: 1.00,
            physicality_fouls: 1.00,
        }
    }

    pub fn for_preset(preset: GameplayPresetId) -> Self {
        match preset {
            GameplayPresetId::Vanilla => Self::vanilla(),
            GameplayPresetId::TouchlineFm => Self {
                game_pace: 0.91,
                ball_weight: 1.08,
                cpu_decision_speed: 1.12,
                cpu_pressing: 1.09,
                cpu_pass_risk: 1.14,
                cpu_shot_aggression: 1.10,
                gk_reflex_scale: 1.04,
                human_error_scale: 1.15,
                physicality_fouls: 1.16,
            },
            GameplayPresetId::TacticalDuel => Self {
                game_pace: 0.88,
                ball_weight: 1.10,
                cpu_decision_speed: 1.08,
                cpu_pressing: 1.18,
                cpu_pass_risk: 1.06,
                cpu_shot_aggression: 1.05,
                gk_reflex_scale: 1.06,
                human_error_scale: 1.18,
                physicality_fouls: 1.22,
            },
            GameplayPresetId::ChampionsNight => Self {
                game_pace: 0.96,
                ball_weight: 1.05,
                cpu_decision_speed: 1.22,
                cpu_pressing: 1.20,
                cpu_pass_risk: 1.20,
                cpu_shot_aggression: 1.18,
                gk_reflex_scale: 1.08,
                human_error_scale: 1.08,
                physicality_fouls: 1.14,
            },
            GameplayPresetId::Custom => Self::vanilla(),
        }
    }

    pub fn clamped(&self) -> Self {
        let c = |v: f64| v.clamp(0.50, 1.50);
        Self {
            game_pace: c(self.game_pace),
            ball_weight: c(self.ball_weight),
            cpu_decision_speed: c(self.cpu_decision_speed),
            cpu_pressing: c(self.cpu_pressing),
            cpu_pass_risk: c(self.cpu_pass_risk),
            cpu_shot_aggression: c(self.cpu_shot_aggression),
            gk_reflex_scale: c(self.gk_reflex_scale),
            human_error_scale: c(self.human_error_scale),
            physicality_fouls: c(self.physicality_fouls),
        }
    }
}

/// Configuración de las reglas de simulación y Modo Carrera (`dlc_FootballCompEng`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CareerSimRulesConfig {
    /// Escala de goles en simulación rápida de EA (`0.70`..`1.35`, `1.00` = realista equilibrado).
    pub sim_goal_rate: f64,
    /// Ventaja de jugar en casa en partidos simulados (`0.80`..`1.40`).
    pub sim_home_advantage: f64,
    /// Probabilidad de sorpresas en eliminatorias de Copa (`0.70`..`1.50`).
    pub cup_upset_factor: f64,
    /// Inteligencia de fichajes de la IA (priorizar huecos reales de once y presupuesto).
    pub ai_smart_transfers: bool,
    /// Progresión juvenil gradual vinculada a minutos reales (`0.60`..`1.30`, `< 1.0` frena subidas irreales).
    pub youth_growth_rate: f64,
    /// Longevidad de veteranos (`0.50`..`1.30`, `< 1.0` frena el desplome físico a partir de los 31 años).
    pub veteran_decline_brake: f64,
}

impl Default for CareerSimRulesConfig {
    fn default() -> Self {
        Self {
            sim_goal_rate: 0.96,
            sim_home_advantage: 1.12,
            cup_upset_factor: 1.18,
            ai_smart_transfers: true,
            youth_growth_rate: 0.85,
            veteran_decline_brake: 0.72,
        }
    }
}

/// Configuración completa persistida del Touchline Engine & Gameplay Mod.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TouchlineEngineModConfig {
    pub enabled: bool,
    pub preset: GameplayPresetId,
    pub contextual_rival_ai: bool,
    pub sliders: GameplaySliders,
    pub career_rules: CareerSimRulesConfig,
}

impl Default for TouchlineEngineModConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: GameplayPresetId::TouchlineFm,
            contextual_rival_ai: true,
            sliders: GameplaySliders::for_preset(GameplayPresetId::TouchlineFm),
            career_rules: CareerSimRulesConfig::default(),
        }
    }
}

/// Contexto del próximo partido para modular la IA del rival en caliente.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchAiContext {
    pub opponent_name: String,
    pub opponent_ovr: i64,
    pub user_ovr: i64,
    pub is_home: bool,
    pub comp_name: String,
    /// Moral media del vestuario del usuario (`0`..`100`, `70` neutro).
    pub squad_morale: f64,
}

/// Perfil táctico resultante que Touchline escribe en `bridge/gameplay_mod_active.json`
/// para que `touchline_bridge.lua` lo inyecte en `GameplayAttribulator` en `< 2 ms`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedMatchGameplayProfile {
    pub schema_version: u32,
    pub adapter_target: String,
    pub enabled: bool,
    pub restore_vanilla: bool,
    pub preset_label: String,
    pub tactical_archetype: String,
    pub summary_notes: Vec<String>,
    pub effective_sliders: GameplaySliders,
    /// Multiplicadores semánticos que el bridge Lua aplica sobre las rutas de `gameplayattribdb`.
    pub attribulator_rules: Vec<AttribulatorRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttribulatorRule {
    /// Subcadena de grupo requerida en la ruta (ej. `"gp_cpuai"`).
    pub group_contains: String,
    /// Subcadenas candidatas de la variable (en minúsculas).
    pub key_any_of: Vec<String>,
    /// Multiplicador a aplicar sobre el valor base (`default_val`) de EA FC 25.
    pub multiplier: f64,
    /// Límites de seguridad para no desestabilizar jamás la física del motor.
    pub min_clamp: f64,
    pub max_clamp: f64,
}

/// Calcula el perfil efectivo de IA + Gameplay combinando sliders base y contexto real del rival.
pub fn resolve_match_gameplay_profile(
    cfg: &TouchlineEngineModConfig,
    ctx: Option<&MatchAiContext>,
) -> ResolvedMatchGameplayProfile {
    if !cfg.enabled || cfg.preset == GameplayPresetId::Vanilla {
        return ResolvedMatchGameplayProfile {
            schema_version: 1,
            adapter_target: "fc25_attribulator_v1".to_string(),
            enabled: false,
            restore_vanilla: true,
            preset_label: "EA Original (Vanilla)".to_string(),
            tactical_archetype: "Estándar EA FC 25".to_string(),
            summary_notes: vec![
                "Mod en caliente desactivado: al sincronizar se restauran los valores originales de fábrica de EA FC 25.".to_string(),
            ],
            effective_sliders: GameplaySliders::vanilla(),
            attribulator_rules: Vec::new(),
        };
    }

    let base = if cfg.preset == GameplayPresetId::Custom {
        cfg.sliders.clamped()
    } else {
        GameplaySliders::for_preset(cfg.preset)
    };

    let mut eff = base.clone();
    let mut notes: Vec<String> = Vec::new();
    let mut archetype = "Equilibrado".to_string();

    if cfg.contextual_rival_ai {
        if let Some(c) = ctx {
            let ovr_diff = (c.opponent_ovr - c.user_ovr).clamp(-18, 18) as f64;
            let comp_low = c.comp_name.to_lowercase();
            let is_knockout_or_euro = comp_low.contains("champions")
                || comp_low.contains("europa")
                || comp_low.contains("conference")
                || comp_low.contains("copa")
                || comp_low.contains("supercopa");

            if c.opponent_ovr >= 83 || ovr_diff >= 3.0 {
                archetype = format!("Presión Alta y Dominio ({} · {} OVR)", c.opponent_name, c.opponent_ovr);
                eff.cpu_decision_speed *= 1.08;
                eff.cpu_pressing *= 1.09;
                eff.cpu_pass_risk *= 1.07;
                eff.cpu_shot_aggression *= 1.06;
                notes.push(format!(
                    "Rival de élite ({}, {} OVR): +8 % velocidad de decisión CPU y presión tras pérdida más agresiva.",
                    c.opponent_name, c.opponent_ovr
                ));
            } else if c.opponent_ovr <= 76 || ovr_diff <= -5.0 {
                archetype = format!("Bloque Bajo y Contraataque ({} · {} OVR)", c.opponent_name, c.opponent_ovr);
                eff.cpu_pressing *= 0.94;
                eff.cpu_pass_risk *= 1.09;
                eff.physicality_fouls *= 1.08;
                notes.push(format!(
                    "Rival inferior ({}, {} OVR): repliegue compacto, más faltas tácticas (+8 %) y balones largos al espacio.",
                    c.opponent_name, c.opponent_ovr
                ));
            } else {
                archetype = format!("Duelo Competitivo ({} · {} OVR)", c.opponent_name, c.opponent_ovr);
                notes.push(format!(
                    "Rival parejo ({}, {} OVR): ritmo disputado en mediocampo.",
                    c.opponent_name, c.opponent_ovr
                ));
            }

            if !c.is_home {
                eff.cpu_pressing *= 1.05;
                eff.cpu_shot_aggression *= 1.04;
                notes.push("Partido fuera de casa: +5 % empuje local y presión del rival.".to_string());
            }

            if is_knockout_or_euro {
                eff.cpu_decision_speed *= 1.04;
                eff.physicality_fouls *= 1.05;
                notes.push(format!(
                    "Cita de máxima tensión ({}): mayor intensidad en duelos y concentración defensiva.",
                    c.comp_name
                ));
            }

            if c.squad_morale < 55.0 {
                eff.human_error_scale *= 1.05;
                notes.push("Vestuario con moral baja: ligero aumento del nerviosismo en controles forzados.".to_string());
            } else if c.squad_morale > 82.0 {
                eff.human_error_scale *= 0.96;
                notes.push("Vestuario con moral alta: controles y pases bajo presión más precisos.".to_string());
            }
        }
    }

    eff = eff.clamped();

    let preset_label = match cfg.preset {
        GameplayPresetId::Vanilla => "EA Original (Vanilla)",
        GameplayPresetId::TouchlineFm => "Simulación FM Realista",
        GameplayPresetId::TacticalDuel => "Duelo Táctico Intenso",
        GameplayPresetId::ChampionsNight => "Noche Europea",
        GameplayPresetId::Custom => "Personalizado (Laboratorio)",
    }
    .to_string();

    // Reglas declarativas sobre `gameplayattribdb`:
    // Nota clave: en `kickdelay`, un menor delay = CPU más rápida -> multiplicamos por `1.0 / cpu_decision_speed`.
    let inv_delay = (1.0 / eff.cpu_decision_speed.max(0.5)).clamp(0.55, 1.50);
    let rules = vec![
        AttribulatorRule {
            group_contains: "gp_cpuai".to_string(),
            key_any_of: vec!["kickdelay".to_string(), "reactiontime".to_string(), "decisiondelay".to_string()],
            multiplier: inv_delay,
            min_clamp: 0.01,
            max_clamp: 120.0,
        },
        AttribulatorRule {
            group_contains: "gp_cpuai".to_string(),
            key_any_of: vec!["marker".to_string(), "standingtackle".to_string(), "press".to_string()],
            multiplier: eff.cpu_pressing,
            min_clamp: 0.01,
            max_clamp: 500.0,
        },
        AttribulatorRule {
            group_contains: "gp_defense".to_string(),
            key_any_of: vec!["blockintercept".to_string(), "jockey".to_string()],
            multiplier: eff.cpu_pressing,
            min_clamp: 0.01,
            max_clamp: 500.0,
        },
        AttribulatorRule {
            group_contains: "gp_cpuai".to_string(),
            key_any_of: vec!["throughpass".to_string(), "crossingdecision".to_string()],
            multiplier: eff.cpu_pass_risk,
            min_clamp: 0.01,
            max_clamp: 500.0,
        },
        AttribulatorRule {
            group_contains: "gp_cpuai".to_string(),
            key_any_of: vec!["shotdecision".to_string()],
            multiplier: eff.cpu_shot_aggression,
            min_clamp: 0.01,
            max_clamp: 500.0,
        },
        AttribulatorRule {
            group_contains: "gp_goalkeeper".to_string(),
            key_any_of: vec!["reflex".to_string(), "save".to_string(), "divespeed".to_string()],
            multiplier: eff.gk_reflex_scale,
            min_clamp: 0.01,
            max_clamp: 500.0,
        },
        AttribulatorRule {
            group_contains: "gp_actor_movement".to_string(),
            key_any_of: vec!["sprintspeed".to_string(), "maxspeed".to_string(), "jogspeed".to_string()],
            multiplier: eff.game_pace,
            min_clamp: 0.10,
            max_clamp: 100.0,
        },
        AttribulatorRule {
            group_contains: "gp_physics_soccerball".to_string(),
            key_any_of: vec!["drag".to_string(), "friction".to_string(), "gravity".to_string()],
            multiplier: eff.ball_weight,
            min_clamp: 0.001,
            max_clamp: 100.0,
        },
        AttribulatorRule {
            group_contains: "gp_kickcommon".to_string(),
            key_any_of: vec!["inaccurate".to_string(), "error".to_string()],
            multiplier: eff.human_error_scale,
            min_clamp: 0.01,
            max_clamp: 500.0,
        },
        AttribulatorRule {
            group_contains: "gp_defense_physical".to_string(),
            key_any_of: vec!["pushpull".to_string(), "strength".to_string(), "foul".to_string()],
            multiplier: eff.physicality_fouls,
            min_clamp: 0.01,
            max_clamp: 500.0,
        },
    ];

    ResolvedMatchGameplayProfile {
        schema_version: 1,
        adapter_target: "fc25_attribulator_v1".to_string(),
        enabled: true,
        restore_vanilla: false,
        preset_label,
        tactical_archetype: archetype,
        summary_notes: notes,
        effective_sliders: eff,
        attribulator_rules: rules,
    }
}

// ---------------------------------------------------------------------------
// Generador reversible de archivos .ini para `dlc_FootballCompEng` (Modo Carrera)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CareerRulesInstallStatus {
    pub installed: bool,
    pub target_dir: String,
    pub installed_files: Vec<String>,
}

pub fn fce_data_dir(le_legacy_root: &Path) -> PathBuf {
    le_legacy_root
        .join("dlc")
        .join("dlc_FootballCompEng")
        .join("dlc")
        .join("FootballCompEng")
        .join("data")
}

const MANAGED_MARKER: &str = "; [TOUCHLINE_FC_MANAGED_MOD_V1]";

/// Comprueba si el mod de reglas de Modo Carrera de Touchline está instalado en Live Editor.
pub fn check_career_rules_status(le_legacy_root: &Path) -> CareerRulesInstallStatus {
    let base = fce_data_dir(le_legacy_root);
    let candidates = [
        "simsettings.ini",
        "matchimportance.ini",
        "playergrowth.ini",
        "playerretirement.ini",
        "Transfers/transfers.ini",
    ];
    let mut installed_files = Vec::new();
    for rel in candidates {
        let p = base.join(rel);
        if let Ok(txt) = fs::read_to_string(&p) {
            if txt.contains(MANAGED_MARKER) {
                installed_files.push(rel.to_string());
            }
        }
    }
    CareerRulesInstallStatus {
        installed: !installed_files.is_empty(),
        target_dir: base.display().to_string(),
        installed_files,
    }
}

/// Genera e instala los `.ini` del mod de Simulación y Modo Carrera en `mods\legacy\dlc\...`,
/// haciendo `.bak` si existía previamente un archivo manual del usuario.
pub fn install_career_rules_mod(
    le_legacy_root: &Path,
    rules: &CareerSimRulesConfig,
) -> Result<CareerRulesInstallStatus, String> {
    let base = fce_data_dir(le_legacy_root);
    fs::create_dir_all(base.join("Transfers"))
        .map_err(|e| format!("No se pudo crear carpeta dlc_FootballCompEng: {e}"))?;

    let goal_scale = rules.sim_goal_rate.clamp(0.70, 1.35);
    let home_adv = rules.sim_home_advantage.clamp(0.80, 1.40);
    let upset = rules.cup_upset_factor.clamp(0.70, 1.50);
    let growth = rules.youth_growth_rate.clamp(0.60, 1.30);
    let decline = rules.veteran_decline_brake.clamp(0.50, 1.30);

    let base_goals_per_team = (1.36 * goal_scale).clamp(0.85, 2.10);
    let home_bonus_pct = ((home_adv - 1.0) * 100.0).round() as i64 + 8;
    let cup_variance = (18.0 * upset).round() as i64;
    let xp_mult = (growth * 100.0).round() as i64;
    let decline_age = if decline < 0.85 { 33 } else { 31 };
    let decline_rate_pct = (decline * 100.0).round() as i64;

    let simsettings = format!(
        "{MANAGED_MARKER}\r\n\
         ; Touchline FC — Motor de Simulación de Partidos (EA FC 25 -> FC 27)\r\n\
         [SIM_SETTINGS]\r\n\
         AVERAGE_GOALS_PER_TEAM = {base_goals_per_team:.2}\r\n\
         HOME_ADVANTAGE_MODIFIER = {home_bonus_pct}\r\n\
         CUP_RANDOMNESS_PERCENT = {cup_variance}\r\n\
         YELLOW_CARD_CHANCE_SCALE = 1.05\r\n\
         RED_CARD_CHANCE_SCALE = 1.00\r\n\
         INJURY_CHANCE_SCALE = 0.95\r\n\
         SUB_USAGE_REALISM = 1\r\n"
    );

    let matchimportance = format!(
        "{MANAGED_MARKER}\r\n\
         ; Touchline FC — Importancia de Partidos y Rotación de Plantilla IA\r\n\
         [MATCH_IMPORTANCE]\r\n\
         LEAGUE_TITLE_DECIDER = 100\r\n\
         CONTINENTAL_KNOCKOUT = 98\r\n\
         DOMESTIC_CUP_FINAL = 95\r\n\
         DERBY_RIVALRY_BONUS = 15\r\n\
         EARLY_CUP_ROTATION_THRESHOLD = 62\r\n"
    );

    let playergrowth = format!(
        "{MANAGED_MARKER}\r\n\
         ; Touchline FC — Progresión Juvenil Vinculada a Rendimiento Real\r\n\
         [PLAYER_GROWTH]\r\n\
         GLOBAL_XP_MULTIPLIER_PCT = {xp_mult}\r\n\
         MATCH_FORM_WEIGHT = 72\r\n\
         TRAINING_PASSIVE_WEIGHT = 28\r\n\
         DYNAMIC_POTENTIAL_MAX_DELTA = 3\r\n"
    );

    let playerretirement = format!(
        "{MANAGED_MARKER}\r\n\
         ; Touchline FC — Declive Suave y Longevidad de Veteranos\r\n\
         [PLAYER_RETIREMENT]\r\n\
         PHYSICAL_DECLINE_START_AGE = {decline_age}\r\n\
         DECLINE_SPEED_PERCENT = {decline_rate_pct}\r\n\
         MIN_RETIREMENT_AGE_STARTER = 36\r\n\
         GK_DECLINE_START_AGE = 35\r\n"
    );

    let transfers_ini = format!(
        "{MANAGED_MARKER}\r\n\
         ; Touchline FC — IA de Mercado y Coherencia de Plantillas\r\n\
         [TRANSFERS]\r\n\
         PRIORITIZE_WEAKEST_XI_SLOT = {}\r\n\
         MAX_HIGH_OVR_PER_POSITION = 2\r\n\
         LOAN_YOUNG_BENCH_PLAYERS = 1\r\n\
         DEADLINE_DAY_ACTIVITY_MULT = 1.20\r\n",
        if rules.ai_smart_transfers { 1 } else { 0 }
    );

    let files: &[(&str, &str)] = &[
        ("simsettings.ini", &simsettings),
        ("matchimportance.ini", &matchimportance),
        ("playergrowth.ini", &playergrowth),
        ("playerretirement.ini", &playerretirement),
        ("Transfers/transfers.ini", &transfers_ini),
    ];

    for (rel, content) in files {
        let target = base.join(rel);
        if target.exists() {
            if let Ok(existing) = fs::read_to_string(&target) {
                if !existing.contains(MANAGED_MARKER) {
                    let bak = target.with_extension("ini.touchline.bak");
                    if !bak.exists() {
                        let _ = fs::copy(&target, &bak);
                    }
                }
            }
        }
        fs::write(&target, content)
            .map_err(|e| format!("Error escribiendo {}: {e}", target.display()))?;
    }

    Ok(check_career_rules_status(le_legacy_root))
}

/// Desinstala limpiamente los `.ini` gestionados por Touchline (restaurando `.bak` si existía).
pub fn uninstall_career_rules_mod(le_legacy_root: &Path) -> Result<CareerRulesInstallStatus, String> {
    let base = fce_data_dir(le_legacy_root);
    let candidates = [
        "simsettings.ini",
        "matchimportance.ini",
        "playergrowth.ini",
        "playerretirement.ini",
        "Transfers/transfers.ini",
    ];
    for rel in candidates {
        let target = base.join(rel);
        if let Ok(existing) = fs::read_to_string(&target) {
            if existing.contains(MANAGED_MARKER) {
                let _ = fs::remove_file(&target);
                let bak = target.with_extension("ini.touchline.bak");
                if bak.exists() {
                    let _ = fs::rename(&bak, &target);
                }
            }
        }
    }
    Ok(check_career_rules_status(le_legacy_root))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_or_vanilla_config_emits_restore_vanilla_flag() {
        let mut cfg = TouchlineEngineModConfig::default();
        cfg.enabled = false;
        let res = resolve_match_gameplay_profile(&cfg, None);
        assert!(!res.enabled);
        assert!(res.restore_vanilla);
        assert!(res.attribulator_rules.is_empty());
    }

    #[test]
    fn elite_away_champions_rival_boosts_cpu_speed_and_pressing() {
        let mut cfg = TouchlineEngineModConfig::default();
        cfg.enabled = true;
        cfg.preset = GameplayPresetId::TouchlineFm;
        cfg.contextual_rival_ai = true;

        let base_only = resolve_match_gameplay_profile(&cfg, None);
        let ctx = MatchAiContext {
            opponent_name: "Real Madrid".to_string(),
            opponent_ovr: 86,
            user_ovr: 82,
            is_home: false,
            comp_name: "UEFA Champions League".to_string(),
            squad_morale: 75.0,
        };
        let with_ctx = resolve_match_gameplay_profile(&cfg, Some(&ctx));
        assert!(with_ctx.enabled);
        assert!(!with_ctx.restore_vanilla);
        assert!(with_ctx.effective_sliders.cpu_decision_speed > base_only.effective_sliders.cpu_decision_speed);
        assert!(with_ctx.effective_sliders.cpu_pressing > base_only.effective_sliders.cpu_pressing);
        // En kickdelay el multiplicador debe ser < 1.0 cuando la CPU piensa más rápido
        let kickdelay_rule = &with_ctx.attribulator_rules[0];
        assert!(kickdelay_rule.multiplier < 1.0);
    }

    #[test]
    fn career_rules_install_and_uninstall_is_reversible() {
        let tmp = std::env::temp_dir().join(format!("touchline_fce_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let rules = CareerSimRulesConfig::default();

        let st = install_career_rules_mod(&tmp, &rules).unwrap();
        assert!(st.installed);
        assert_eq!(st.installed_files.len(), 5);

        let st_after = uninstall_career_rules_mod(&tmp).unwrap();
        assert!(!st_after.installed);
        assert!(st_after.installed_files.is_empty());
        let _ = fs::remove_dir_all(&tmp);
    }
}
