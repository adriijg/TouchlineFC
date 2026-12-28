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
    /// Rutas exactas verificadas en `gameplayattribdb.json` (Spike 1) con su valor objetivo calculado.
    #[serde(default)]
    pub exact_overrides: Vec<ExactAttribOverride>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExactAttribOverride {
    pub path: String,
    pub value_type: String,
    pub target_value: f64,
    pub vanilla_value: f64,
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
        // Ruta exacta vacía cuando está en Vanilla para no tocar nada
            attribulator_rules: Vec::new(),
            exact_overrides: Vec::new(),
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

    let gk_inv = (1.0 / eff.gk_reflex_scale.max(0.5)).clamp(0.5, 1.5);
    let exact_overrides = vec![
        ExactAttribOverride {
            path: "gameplayattribdb/gp_cpuai/gp_cpuai_cpuaimarker/CPUAI_TeamPressGeneral[0]".to_string(),
            value_type: "float".to_string(),
            target_value: (60.0 * eff.cpu_pressing).clamp(15.0, 100.0),
            vanilla_value: 60.0,
        },
        ExactAttribOverride {
            path: "gameplayattribdb/gp_cpuai/gp_cpuai_cpuaimarker/CPUAI_TeamPressLosing[0]".to_string(),
            value_type: "float".to_string(),
            target_value: (45.0 * eff.cpu_pressing).clamp(10.0, 100.0),
            vanilla_value: 45.0,
        },
        ExactAttribOverride {
            path: "gameplayattribdb/gp_cpuai/gp_cpuai_cpuaiballhandler/SlideTackleProbability".to_string(),
            value_type: "float".to_string(),
            target_value: (0.77 * eff.cpu_pressing).clamp(0.15, 0.98),
            vanilla_value: 0.77,
        },
        ExactAttribOverride {
            path: "gameplayattribdb/gp_evaluation/gp_evaluation_evaluation/EVAL_KeeperOutOfPositionAngle".to_string(),
            value_type: "float".to_string(),
            target_value: (25.0 * gk_inv).clamp(10.0, 45.0),
            vanilla_value: 25.0,
        },
        ExactAttribOverride {
            path: "gameplayattribdb/gp_evaluation/gp_evaluation_evaluation/EVAL_MinKeeperTooFarDistanceInYards".to_string(),
            value_type: "float".to_string(),
            target_value: (5.0 * gk_inv).clamp(2.0, 10.0),
            vanilla_value: 5.0,
        },
        ExactAttribOverride {
            path: "gameplayattribdb/gp_physics/gp_physics_soccerball/Soccerball_Mass".to_string(),
            value_type: "float".to_string(),
            target_value: (0.454 * eff.ball_weight).clamp(0.30, 0.70),
            vanilla_value: 0.454,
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
        exact_overrides,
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

/// BLOQUEADO POR SEGURIDAD: los `.ini` sintéticos incompletos en `dlc_FootballCompEng`
/// provocan un Access Violation nativo (`0xc0000005` en `FC25.exe+0x05f0b598`) al entrar en Modo Carrera.
/// No se reactivará hasta parchear plantillas vanilla reales exportadas de EA FC 25.
pub fn install_career_rules_mod(
    _le_legacy_root: &Path,
    _rules: &CareerSimRulesConfig,
) -> Result<CareerRulesInstallStatus, String> {
    Err("Instalación de reglas .ini desactivada por seguridad: escribir archivos sintéticos incompletos en dlc_FootballCompEng provoca crash en FC25.exe (0xc0000005) al entrar en Modo Carrera. Usa plantillas vanilla reales de EA o el GameplayAttribulator en caliente.".to_string())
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
    fn career_rules_install_is_blocked_and_uninstall_cleans_legacy() {
        let tmp = std::env::temp_dir().join(format!("touchline_fce_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let rules = CareerSimRulesConfig::default();

        // Debe fallar cerrado y NO escribir .ini sintéticos que tumben FC25.exe
        let err = install_career_rules_mod(&tmp, &rules).unwrap_err();
        assert!(err.contains("desactivada"));
        assert!(!check_career_rules_status(&tmp).installed);

        // Si existía un .ini antiguo gestionado por Touchline, uninstall lo limpia y restaura .bak
        let target = fce_data_dir(&tmp).join("simsettings.ini");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, format!("{MANAGED_MARKER}\r\n[SIM_SETTINGS]\r\n")).unwrap();
        fs::write(target.with_extension("ini.touchline.bak"), "; vanilla backup\r\n").unwrap();
        assert!(check_career_rules_status(&tmp).installed);

        let st_after = uninstall_career_rules_mod(&tmp).unwrap();
        assert!(!st_after.installed);
        assert!(st_after.installed_files.is_empty());
        assert_eq!(fs::read_to_string(&target).unwrap(), "; vanilla backup\r\n");
        let _ = fs::remove_dir_all(&tmp);
    }
}
