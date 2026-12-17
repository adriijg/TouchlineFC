//! Motor puro de noticias estilo FM: plantillas a partir de hechos reales
//! registrados (resultados, fichajes, lesiones, promesas, hitos, títulos).
//! Sin citas inventadas de medios reales ni declaraciones que no consten:
//! el tono es de crónica del club/competición, no de prensa externa.
//! La variante de plantilla se elige por hash del dedupe_key (estable).

use serde::Serialize;

use crate::engine::rng::hash_str;

#[derive(Debug, Clone, Serialize)]
pub struct NewsItem {
    pub id: i64,
    pub dedupe_key: String,
    pub season_label: String,
    pub in_game_date: String,
    pub date_int: i64,
    pub category: String, // resultado|fichaje|lesion|sancion|hito|club|competicion
    pub importance: i64,  // 1-3
    pub source_type: String,
    pub source_id: Option<i64>,
    pub headline: String,
    pub body: String,
    pub payload_json: String,
    pub ea_player_id: Option<i64>,
    pub ea_team_id: Option<i64>,
    pub is_read: bool,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct NewsDraft {
    pub dedupe_key: String,
    pub season_label: String,
    pub in_game_date: String,
    pub date_int: i64,
    pub category: String,
    pub importance: i64,
    pub source_type: String,
    pub source_id: Option<i64>,
    pub headline: String,
    pub body: String,
    pub payload_json: String,
    pub ea_player_id: Option<i64>,
    pub ea_team_id: Option<i64>,
}

fn variant(dedupe_key: &str, n: usize) -> usize {
    (hash_str(dedupe_key) % (n.max(1) as u64)) as usize
}

pub fn date_int_from_es(date: &str) -> i64 {
    let parts: Vec<&str> = date.trim().split('/').collect();
    if parts.len() != 3 {
        return 0;
    }
    let (d, m, y) = (
        parts[0].parse::<i64>().unwrap_or(0),
        parts[1].parse::<i64>().unwrap_or(0),
        parts[2].parse::<i64>().unwrap_or(0),
    );
    if d <= 0 || m <= 0 || y <= 0 {
        0
    } else {
        y * 10000 + m * 100 + d
    }
}

fn money_short(val: i64) -> String {
    if val >= 1_000_000 {
        format!("{:.1} M€", val as f64 / 1_000_000.0)
    } else if val >= 1_000 {
        format!("{} K€", (val as f64 / 1_000.0).round() as i64)
    } else {
        format!("{val} €")
    }
}

#[allow(clippy::too_many_arguments)]
pub fn match_news(
    season_label: &str,
    match_date: &str,
    match_date_int: i64,
    comp_name: &str,
    home_name: &str,
    away_name: &str,
    home_goals: i64,
    away_goals: i64,
    scorers: &[String],
    user_team_name: &str,
    unbeaten_streak: i64,
    source_id: Option<i64>,
) -> NewsDraft {
    let dedupe_key = format!("match:{season_label}:{match_date_int}:{home_name}:{away_name}");
    let margin = (home_goals - away_goals).abs();
    let user_won = (home_name == user_team_name && home_goals > away_goals)
        || (away_name == user_team_name && away_goals > home_goals);
    let user_lost = (home_name == user_team_name && home_goals < away_goals)
        || (away_name == user_team_name && away_goals < home_goals);
    let importance = if margin >= 4 || (user_won && margin >= 3) {
        3
    } else if margin >= 2 || user_won || user_lost {
        2
    } else {
        1
    };
    let score = format!("{home_name} {home_goals}-{away_goals} {away_name}");
    let headline = match variant(&dedupe_key, 3) {
        0 if margin >= 4 => format!("Goleada: {score}"),
        0 if user_won => format!("Victoria del {user_team_name}: {score}"),
        0 if user_lost => format!("Derrota del {user_team_name}: {score}"),
        0 => format!("{score} en {comp_name}"),
        1 => format!("{comp_name}: {score}"),
        _ if home_goals == away_goals => format!("Reparto de puntos: {score}"),
        _ => format!("Final en {comp_name}: {score}"),
    };
    let mut body = format!("Resultado registrado en {comp_name} el {match_date}: {score}.");
    if !scorers.is_empty() {
        body.push_str(&format!(" Goleadores: {}.", scorers.join(", ")));
    }
    if unbeaten_streak >= 5 && !user_lost {
        body.push_str(&format!(
            " El {user_team_name} encadena {unbeaten_streak} partidos sin perder."
        ));
    }
    NewsDraft {
        dedupe_key,
        season_label: season_label.to_string(),
        in_game_date: match_date.to_string(),
        date_int: match_date_int,
        category: "resultado".to_string(),
        importance,
        source_type: "played_match".to_string(),
        source_id,
        headline,
        body,
        payload_json: serde_json::json!({ "nav": "calendar", "comp_name": comp_name }).to_string(),
        ea_player_id: None,
        ea_team_id: None,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn transfer_news(
    season_label: &str,
    in_game_date: &str,
    ea_player_id: i64,
    player_name: &str,
    from_team_name: &str,
    to_team_name: &str,
    fee: i64,
    transfer_type: &str,
    source_id: Option<i64>,
) -> NewsDraft {
    let dedupe_key = format!(
        "transfer:{season_label}:{ea_player_id}:{from_team_name}:{to_team_name}:{transfer_type}:{}",
        date_int_from_es(in_game_date)
    );
    let is_loan = transfer_type.contains("loan");
    let is_renewal = transfer_type.contains("renew");
    let fee_txt = if fee > 0 {
        format!(" por {}", money_short(fee))
    } else {
        String::new()
    };
    let (headline, importance) = if is_renewal {
        (
            match variant(&dedupe_key, 2) {
                0 => format!("{player_name} renueva con el {to_team_name}"),
                _ => format!("Renovación oficial: {player_name} sigue en el {to_team_name}"),
            },
            2,
        )
    } else if is_loan {
        (
            match variant(&dedupe_key, 2) {
                0 => format!("{player_name}, cedido al {to_team_name}"),
                _ => format!("Cesión oficial: {player_name} jugará en el {to_team_name}"),
            },
            2,
        )
    } else {
        (
            match variant(&dedupe_key, 3) {
                0 => format!("Oficial: {player_name} ficha por el {to_team_name}{fee_txt}"),
                1 => format!("{to_team_name} anuncia la llegada de {player_name}{fee_txt}"),
                _ => format!("Movimiento cerrado: {player_name}, del {from_team_name} al {to_team_name}{fee_txt}"),
            },
            if fee >= 30_000_000 { 3 } else { 2 },
        )
    };
    let body = if is_renewal {
        format!("El {to_team_name} ha registrado la renovación de {player_name} el {in_game_date}.")
    } else if fee > 0 {
        format!(
            "Operación registrada el {in_game_date}: {player_name} pasa del {from_team_name} al {to_team_name}{fee_txt}."
        )
    } else {
        // Sin cifra si no consta fee: no se inventa importe.
        format!(
            "Operación registrada el {in_game_date}: {player_name} pasa del {from_team_name} al {to_team_name}."
        )
    };
    NewsDraft {
        dedupe_key,
        season_label: season_label.to_string(),
        in_game_date: in_game_date.to_string(),
        date_int: date_int_from_es(in_game_date),
        category: "fichaje".to_string(),
        importance,
        source_type: "club_transfer_history".to_string(),
        source_id,
        headline,
        body,
        payload_json: serde_json::json!({ "nav": "market" }).to_string(),
        ea_player_id: Some(ea_player_id),
        ea_team_id: None,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn injury_news(
    season_label: &str,
    in_game_date: &str,
    ea_player_id: i64,
    player_name: &str,
    injury_name: &str,
    severity: &str,
    duration_days: i64,
    expected_return: &str,
    from_ea_engine: bool,
    source_id: Option<i64>,
) -> NewsDraft {
    let dedupe_key = format!(
        "injury:{}:{ea_player_id}:{}",
        source_id.map(|i| i.to_string()).unwrap_or_else(|| date_int_from_es(in_game_date).to_string()),
        injury_name
    );
    let importance = match severity {
        "severe" => 3,
        "moderate" => 2,
        _ => 1,
    };
    let headline = match variant(&dedupe_key, 3) {
        0 => format!("Parte médico: {player_name}, baja {duration_days} días"),
        1 => format!("{player_name} se pierde los próximos partidos ({duration_days} días)"),
        _ => format!("Lesión de {player_name}: {injury_name}"),
    };
    // Distinguir hecho EA de parte médico Touchline (simulado).
    let origin = if from_ea_engine {
        "Lesión registrada en EA FC 25."
    } else {
        "Parte médico de Touchline FC (capa de realismo; no consta como lesión del motor de EA FC 25)."
    };
    NewsDraft {
        dedupe_key,
        season_label: season_label.to_string(),
        in_game_date: in_game_date.to_string(),
        date_int: date_int_from_es(in_game_date),
        category: "lesion".to_string(),
        importance,
        source_type: "player_injury".to_string(),
        source_id,
        headline,
        body: format!(
            "{player_name} sufre {injury_name}. Baja estimada de {duration_days} días, alta prevista el {expected_return}. {origin}"
        ),
        payload_json: serde_json::json!({ "nav": "squad" }).to_string(),
        ea_player_id: Some(ea_player_id),
        ea_team_id: None,
    }
}

pub fn recovery_news(
    season_label: &str,
    in_game_date: &str,
    ea_player_id: i64,
    player_name: &str,
    injury_name: &str,
    source_id: Option<i64>,
) -> NewsDraft {
    let dedupe_key = format!(
        "recovery:{}:{ea_player_id}",
        source_id.map(|i| i.to_string()).unwrap_or_else(|| date_int_from_es(in_game_date).to_string())
    );
    NewsDraft {
        headline: match variant(&dedupe_key, 2) {
            0 => format!("Alta médica: {player_name} vuelve a estar disponible"),
            _ => format!("{player_name} supera su lesión y regresa al grupo"),
        },
        body: format!(
            "{player_name} ha completado su recuperación de {injury_name} y vuelve a estar disponible el {in_game_date}."
        ),
        dedupe_key,
        season_label: season_label.to_string(),
        in_game_date: in_game_date.to_string(),
        date_int: date_int_from_es(in_game_date),
        category: "lesion".to_string(),
        importance: 1,
        source_type: "player_injury".to_string(),
        source_id,
        payload_json: serde_json::json!({ "nav": "squad" }).to_string(),
        ea_player_id: Some(ea_player_id),
        ea_team_id: None,
    }
}

pub fn promise_news(
    season_label: &str,
    in_game_date: &str,
    ea_player_id: i64,
    player_name: &str,
    kept: bool,
    source_id: Option<i64>,
) -> NewsDraft {
    let dedupe_key = format!(
        "promise:{}:{ea_player_id}:{}",
        source_id.map(|i| i.to_string()).unwrap_or_else(|| date_int_from_es(in_game_date).to_string()),
        if kept { "kept" } else { "broken" }
    );
    NewsDraft {
        headline: if kept {
            format!("{player_name} agradece los minutos prometidos")
        } else {
            format!("Tensión en el vestuario: promesa incumplida a {player_name}")
        },
        body: if kept {
            format!("El cuerpo técnico cumplió su palabra con {player_name}, que ha sumado los minutos acordados.")
        } else {
            format!("{player_name} no ha recibido los minutos prometidos en el plazo acordado y ha perdido confianza en el cuerpo técnico.")
        },
        dedupe_key,
        season_label: season_label.to_string(),
        in_game_date: in_game_date.to_string(),
        date_int: date_int_from_es(in_game_date),
        category: "club".to_string(),
        importance: if kept { 1 } else { 2 },
        source_type: "player_promise".to_string(),
        source_id,
        payload_json: serde_json::json!({ "nav": "player" }).to_string(),
        ea_player_id: Some(ea_player_id),
        ea_team_id: None,
    }
}

pub fn milestone_news(
    season_label: &str,
    in_game_date: &str,
    ea_player_id: i64,
    player_name: &str,
    kind: &str, // "goals" | "apps"
    value: i64,
) -> NewsDraft {
    let dedupe_key = format!("milestone:{season_label}:{ea_player_id}:{kind}:{value}");
    let (headline, body) = if kind == "goals" {
        (
            format!("{player_name} alcanza los {value} goles esta temporada"),
            format!("{player_name} suma ya {value} goles en la temporada {season_label} según las estadísticas sincronizadas."),
        )
    } else {
        (
            format!("{player_name} llega a los {value} partidos esta temporada"),
            format!("{player_name} acumula {value} partidos disputados en la temporada {season_label}."),
        )
    };
    NewsDraft {
        dedupe_key,
        season_label: season_label.to_string(),
        in_game_date: in_game_date.to_string(),
        date_int: date_int_from_es(in_game_date),
        category: "hito".to_string(),
        importance: 2,
        source_type: "season_stats".to_string(),
        source_id: None,
        headline,
        body,
        payload_json: serde_json::json!({ "nav": "player" }).to_string(),
        ea_player_id: Some(ea_player_id),
        ea_team_id: None,
    }
}

pub fn champion_news(
    season_label: &str,
    in_game_date: &str,
    comp_name: &str,
    team_name: &str,
    ea_team_id: Option<i64>,
) -> NewsDraft {
    let dedupe_key = format!("champion:{season_label}:{comp_name}:{team_name}");
    NewsDraft {
        headline: match variant(&dedupe_key, 2) {
            0 => format!("{team_name}, campeón de {comp_name}"),
            _ => format!("Título para el {team_name} en {comp_name} ({season_label})"),
        },
        body: format!("El {team_name} se proclama campeón de {comp_name} en la temporada {season_label}, según el registro de campeones."),
        dedupe_key,
        season_label: season_label.to_string(),
        in_game_date: in_game_date.to_string(),
        date_int: date_int_from_es(in_game_date),
        category: "competicion".to_string(),
        importance: 3,
        source_type: "league_champion".to_string(),
        source_id: None,
        payload_json: serde_json::json!({ "nav": "leagues" }).to_string(),
        ea_player_id: None,
        ea_team_id,
    }
}

pub fn leader_change_news(
    season_label: &str,
    in_game_date: &str,
    league_name: &str,
    leader_name: &str,
    pts: i64,
) -> NewsDraft {
    let dedupe_key = format!(
        "leader:{season_label}:{league_name}:{leader_name}:{}",
        date_int_from_es(in_game_date)
    );
    NewsDraft {
        headline: format!("El {leader_name} lidera {league_name} con {pts} puntos"),
        body: format!(
            "Tras la última sincronización de clasificaciones, el {leader_name} encabeza {league_name} con {pts} puntos."
        ),
        dedupe_key,
        season_label: season_label.to_string(),
        in_game_date: in_game_date.to_string(),
        date_int: date_int_from_es(in_game_date),
        category: "competicion".to_string(),
        importance: 1,
        source_type: "standings".to_string(),
        source_id: None,
        payload_json: serde_json::json!({ "nav": "leagues" }).to_string(),
        ea_player_id: None,
        ea_team_id: None,
    }
}

pub fn sanction_news(
    season_label: &str,
    in_game_date: &str,
    ea_player_id: i64,
    player_name: &str,
    yellows: i64,
) -> NewsDraft {
    let dedupe_key = format!("sanction:{season_label}:{ea_player_id}:{yellows}");
    NewsDraft {
        headline: format!("{player_name} cumple ciclo de sanción ({yellows} amarillas)"),
        body: format!(
            "{player_name} acumula {yellows} tarjetas amarillas y cumple ciclo: revisa su disponibilidad para el próximo partido de su competición."
        ),
        dedupe_key,
        season_label: season_label.to_string(),
        in_game_date: in_game_date.to_string(),
        date_int: date_int_from_es(in_game_date),
        category: "sancion".to_string(),
        importance: 1,
        source_type: "sanction".to_string(),
        source_id: None,
        payload_json: serde_json::json!({ "nav": "player" }).to_string(),
        ea_player_id: Some(ea_player_id),
        ea_team_id: None,
    }
}

/// Noticia de cláusula pagada: el jugador se queda (renueva/promesa) o sale.
#[allow(clippy::too_many_arguments)]
pub fn clause_stay_news(
    season_label: &str,
    in_game_date: &str,
    ea_player_id: i64,
    player_name: &str,
    user_team_name: &str,
    buyer_name: &str,
    clause_fee: i64,
    stays: bool,
    renewed: bool,
    source_id: Option<i64>,
) -> NewsDraft {
    let dedupe_key = format!(
        "clause:{}:{ea_player_id}:{}:{}",
        date_int_from_es(in_game_date),
        buyer_name,
        if stays { "stays" } else { "leaves" }
    );
    let fee_txt = if clause_fee > 0 {
        format!(" ({})", money_short(clause_fee))
    } else {
        String::new()
    };
    let (headline, body) = if stays && renewed {
        (
            format!("{player_name} renueva y rechaza salir pese a la cláusula pagada"),
            format!(
                "El {buyer_name} pagó la cláusula de rescisión de {player_name}{fee_txt}, pero el jugador ha aceptado renovar con el {user_team_name} y se queda. La operación queda anulada el {in_game_date}."
            ),
        )
    } else if stays {
        (
            format!("{player_name} se queda en el {user_team_name} tras la cláusula pagada"),
            format!(
                "El {buyer_name} pagó la cláusula de rescisión de {player_name}{fee_txt}, pero el jugador ha aceptado quedarse en el {user_team_name} con una promesa de renovación registrada el {in_game_date}."
            ),
        )
    } else {
        (
            format!("{player_name} sale al {buyer_name} por su cláusula"),
            format!(
                "El {buyer_name} pagó la cláusula de rescisión de {player_name}{fee_txt} y el jugador ha decidido salir del {user_team_name}, pese al intento del club de retenerle el {in_game_date}."
            ),
        )
    };
    NewsDraft {
        dedupe_key,
        season_label: season_label.to_string(),
        in_game_date: in_game_date.to_string(),
        date_int: date_int_from_es(in_game_date),
        category: "fichaje".to_string(),
        importance: 3,
        source_type: "clause_stay".to_string(),
        source_id,
        headline,
        body,
        payload_json: serde_json::json!({ "nav": "market", "ea_player_id": ea_player_id }).to_string(),
        ea_player_id: Some(ea_player_id),
        ea_team_id: None,
    }
}

pub fn award_news(
    season_label: &str,
    in_game_date: &str,
    ea_player_id: i64,
    player_name: &str,
    team_id: Option<i64>,
    team_name: &str,
    award_type_id: i64,
) -> NewsDraft {
    let award_label = match award_type_id {
        1 | 2 => "Balón de Oro / Mejor Jugador del Año",
        3 | 4 => "Bota de Oro / Máximo Goleador",
        5 | 6 => "Mejor Jugador Joven",
        _ => "Premio individual de la temporada",
    };
    let dedupe_key = format!("award:{season_label}:{ea_player_id}:{award_type_id}");
    let club_txt = if team_name.trim().is_empty() {
        String::new()
    } else {
        format!(" ({team_name})")
    };
    NewsDraft {
        dedupe_key,
        season_label: season_label.to_string(),
        in_game_date: in_game_date.to_string(),
        date_int: date_int_from_es(in_game_date),
        category: "hito".to_string(),
        importance: 3,
        source_type: "award".to_string(),
        source_id: Some(ea_player_id),
        headline: format!("{player_name}{club_txt} conquista el {award_label}"),
        body: format!(
            "{player_name}{club_txt} ha sido galardonado con el {award_label} en la temporada {season_label}."
        ),
        payload_json: serde_json::json!({ "nav": "news", "ea_player_id": ea_player_id }).to_string(),
        ea_player_id: Some(ea_player_id),
        ea_team_id: team_id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_news_importance_and_scorers() {
        let goleada = match_news(
            "2025/26", "10/12/2025", 20251210, "Copa", "Real", "Otro", 5, 0,
            &["Delantero".to_string()], "Real", 6, Some(1),
        );
        assert_eq!(goleada.importance, 3);
        assert!(goleada.body.contains("Delantero"));
        assert!(goleada.body.contains("sin perder"));
        let empate = match_news(
            "2025/26", "11/12/2025", 20251211, "Liga", "Real", "Otro", 1, 1,
            &[], "Real", 0, Some(2),
        );
        assert_eq!(empate.importance, 1);
        // Variante estable por dedupe_key
        let again = match_news(
            "2025/26", "10/12/2025", 20251210, "Copa", "Real", "Otro", 5, 0,
            &["Delantero".to_string()], "Real", 6, Some(1),
        );
        assert_eq!(goleada.headline, again.headline);
        assert_eq!(goleada.dedupe_key, again.dedupe_key);
    }

    #[test]
    fn transfer_news_only_shows_fee_when_known() {
        let con = transfer_news("2025/26", "1/8/2025", 9, "Delantero", "Otro", "Real", 30_000_000, "signing", Some(1));
        assert!(con.headline.contains("30.0 M€") || con.body.contains("30.0 M€"));
        assert_eq!(con.importance, 3);
        let sin = transfer_news("2025/26", "1/8/2025", 9, "Delantero", "Otro", "Real", 0, "signing", Some(2));
        assert!(!sin.headline.contains('€'));
        assert!(!sin.body.contains('€'));
    }

    #[test]
    fn injury_news_distinguishes_touchline_from_ea() {
        let t = injury_news("2025/26", "14/12/2025", 3, "Central", "Molestia", "mild", 10, "24/12/2025", false, Some(5));
        assert!(t.body.contains("Touchline"));
        let ea = injury_news("2025/26", "14/12/2025", 3, "Central", "Lesión EA", "severe", 60, "12/2/2026", true, Some(6));
        assert!(ea.body.contains("EA FC 25"));
        assert_eq!(ea.importance, 3);
    }

    #[test]
    fn award_news_ballon_dor() {
        let n = award_news("2041/42", "15/12/2041", 99, "Valentino Fuchs", Some(240), "Atlético de Madrid", 1);
        assert!(n.headline.contains("Valentino Fuchs"));
        assert!(n.headline.contains("Balón de Oro"));
        assert_eq!(n.importance, 3);
    }
}
