//! Servidor HTTP local para conectividad baja latencia Lua <-> Touchline (`127.0.0.1:47831`).
//! Soporta:
//! - `GET /touchline/health`
//! - `POST /touchline/events` (eventos CM filtrados de Spike 1)
//! - `POST /touchline/calendar_sync` (sincronización diaria ligera de calendario y reprogramaciones en `DAY_PASSED`)

use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use super::{CareerDate, LiveFixture};

pub const SPIKE1_ADDR: &str = "127.0.0.1:47831";

type CalendarSyncCallback = Arc<dyn Fn(Spike1CalendarSyncPayload) + Send + Sync + 'static>;
static CALENDAR_SYNC_CB: OnceLock<CalendarSyncCallback> = OnceLock::new();

/// Registra el callback que persiste el calendario recibido por HTTP en SQLite y notifica a la UI.
pub fn register_calendar_sync_handler<F>(cb: F)
where
    F: Fn(Spike1CalendarSyncPayload) + Send + Sync + 'static,
{
    let _ = CALENDAR_SYNC_CB.set(Arc::new(cb));
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Spike1Event {
    pub protocol: u32,
    pub event_id: i64,
    pub event_name: String,
    #[serde(default)]
    pub save_uid: String,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Spike1CalendarSyncPayload {
    pub protocol: u32,
    #[serde(default)]
    pub season_label: Option<String>,
    #[serde(default)]
    pub career_date: Option<CareerDate>,
    #[serde(default)]
    pub user_team_id: i64,
    #[serde(default)]
    pub fixtures: Vec<LiveFixture>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Spike1Ack {
    pub ok: bool,
    pub event_id: i64,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Spike1CalendarAck {
    pub ok: bool,
    pub fixtures_received: usize,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Spike1Error {
    pub ok: bool,
    pub error: String,
}

/// Valida y deserializa el JSON de un evento enviado por Lua.
pub fn parse_and_validate_event(body: &str) -> Result<Spike1Event, String> {
    let ev: Spike1Event =
        serde_json::from_str(body).map_err(|e| format!("JSON inválido: {e}"))?;
    if ev.protocol != 1 {
        return Err(format!("protocol no soportado: {}", ev.protocol));
    }
    if ev.event_name.trim().is_empty() {
        return Err("event_name vacío".to_string());
    }
    Ok(ev)
}

/// Valida y deserializa el payload diario de calendario enviado por HTTP en `DAY_PASSED`.
pub fn parse_and_validate_calendar_sync(body: &str) -> Result<Spike1CalendarSyncPayload, String> {
    let payload: Spike1CalendarSyncPayload =
        serde_json::from_str(body).map_err(|e| format!("JSON calendario inválido: {e}"))?;
    if payload.protocol != 1 {
        return Err(format!("protocol no soportado: {}", payload.protocol));
    }
    if payload.fixtures.len() > 500 {
        return Err("demasiados fixtures en un solo tick".to_string());
    }
    Ok(payload)
}

fn bridge_dir_path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE")?;
    let mut p = PathBuf::from(home);
    p.push("Documents");
    p.push("TouchlineFC");
    p.push("bridge");
    let _ = std::fs::create_dir_all(&p);
    Some(p)
}

fn append_event_log(ev: &Spike1Event) {
    if let Some(mut path) = bridge_dir_path() {
        path.push("spike1_events_received.jsonl");
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            if let Ok(line) = serde_json::to_string(ev) {
                let _ = writeln!(file, "{line}");
            }
        }
    }
}

fn write_latest_calendar_snapshot(payload: &Spike1CalendarSyncPayload) {
    if let Some(mut path) = bridge_dir_path() {
        path.push("http_calendar_latest.json");
        if let Ok(json_bytes) = serde_json::to_vec(payload) {
            let _ = std::fs::write(path, json_bytes);
        }
    }
}

fn write_http_json(stream: &mut TcpStream, status: &str, json_body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json_body}",
        json_body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

/// Procesa una petición HTTP mínima (`GET /touchline/health`, `POST /touchline/events`, `POST /touchline/calendar_sync`).
pub fn handle_http_request(method: &str, path: &str, body: &str) -> (&'static str, String) {
    match (method, path) {
        ("GET", "/touchline/health") => (
            "200 OK",
            r#"{"ok":true,"service":"touchline-spike1","port":47831}"#.to_string(),
        ),
        ("POST", "/touchline/events") => match parse_and_validate_event(body) {
            Ok(ev) => {
                append_event_log(&ev);
                let ack = Spike1Ack {
                    ok: true,
                    event_id: ev.event_id,
                };
                (
                    "200 OK",
                    serde_json::to_string(&ack).unwrap_or_else(|_| r#"{"ok":true}"#.to_string()),
                )
            }
            Err(err) => {
                let resp = Spike1Error {
                    ok: false,
                    error: err,
                };
                (
                    "400 Bad Request",
                    serde_json::to_string(&resp)
                        .unwrap_or_else(|_| r#"{"ok":false,"error":"bad request"}"#.to_string()),
                )
            }
        },
        ("POST", "/touchline/calendar_sync") => match parse_and_validate_calendar_sync(body) {
            Ok(payload) => {
                let count = payload.fixtures.len();
                write_latest_calendar_snapshot(&payload);
                if let Some(cb) = CALENDAR_SYNC_CB.get() {
                    cb(payload);
                }
                let ack = Spike1CalendarAck {
                    ok: true,
                    fixtures_received: count,
                };
                (
                    "200 OK",
                    serde_json::to_string(&ack).unwrap_or_else(|_| r#"{"ok":true}"#.to_string()),
                )
            }
            Err(err) => {
                let resp = Spike1Error {
                    ok: false,
                    error: err,
                };
                (
                    "400 Bad Request",
                    serde_json::to_string(&resp)
                        .unwrap_or_else(|_| r#"{"ok":false,"error":"bad request"}"#.to_string()),
                )
            }
        },
        _ => (
            "404 Not Found",
            r#"{"ok":false,"error":"not found"}"#.to_string(),
        ),
    }
}

fn handle_connection(mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(800)));
    let Ok(cloned) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(cloned);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() || request_line.is_empty() {
        return;
    }

    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");

    let mut content_length: usize = 0;
    loop {
        let mut header_line = String::new();
        if reader.read_line(&mut header_line).is_err() || header_line == "\r\n" || header_line.is_empty() {
            break;
        }
        if let Some((k, v)) = header_line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse::<usize>().unwrap_or(0).min(256 * 1024);
            }
        }
    }

    let mut body_buf = vec![0u8; content_length];
    if content_length > 0 && reader.read_exact(&mut body_buf).is_err() {
        write_http_json(
            &mut stream,
            "400 Bad Request",
            r#"{"ok":false,"error":"incomplete body"}"#,
        );
        return;
    }
    let body = String::from_utf8_lossy(&body_buf);
    let (status, json_body) = handle_http_request(method, path, &body);
    write_http_json(&mut stream, status, &json_body);
}

/// Arranca el servidor HTTP local en un hilo en segundo plano (fail-safe).
pub fn start_server() {
    std::thread::spawn(|| {
        let Ok(listener) = TcpListener::bind(SPIKE1_ADDR) else {
            return;
        };
        for stream in listener.incoming().flatten() {
            handle_connection(stream);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spike1_valid_event_returns_ack() {
        let body = r#"{"protocol":1,"event_id":15,"event_name":"ENUM_CM_EVENT_MSG_DAY_PASSED","save_uid":"abc-123","timestamp":1735344000}"#;
        let (status, resp) = handle_http_request("POST", "/touchline/events", body);
        assert_eq!(status, "200 OK");
        let ack: Spike1Ack = serde_json::from_str(&resp).expect("ack json");
        assert!(ack.ok);
        assert_eq!(ack.event_id, 15);
    }

    #[test]
    fn spike1_calendar_sync_endpoint_validates_and_acks() {
        let body = r#"{
            "protocol": 1,
            "user_team_id": 240,
            "career_date": { "day": 15, "month": 1, "year": 2042 },
            "fixtures": [
                {
                    "day": 15, "month": 1, "year": 2042,
                    "match_time": "21:00",
                    "home_team_id": 449, "away_team_id": 240,
                    "home_name": "Real Betis", "away_name": "Atlético de Madrid",
                    "comp_name": "Copa del Rey",
                    "is_home": false,
                    "played": false
                }
            ]
        }"#;
        let (status, resp) = handle_http_request("POST", "/touchline/calendar_sync", body);
        assert_eq!(status, "200 OK");
        let ack: Spike1CalendarAck = serde_json::from_str(&resp).expect("calendar ack");
        assert!(ack.ok);
        assert_eq!(ack.fixtures_received, 1);
    }

    #[test]
    fn spike1_rejects_invalid_protocol_or_json() {
        let (s1, _) = handle_http_request("POST", "/touchline/events", r#"{"protocol":2,"event_id":15,"event_name":"X","timestamp":1}"#);
        assert_eq!(s1, "400 Bad Request");

        let (s2, _) = handle_http_request("POST", "/touchline/events", "{not-json");
        assert_eq!(s2, "400 Bad Request");
    }

    #[test]
    fn spike1_health_endpoint_ok() {
        let (status, resp) = handle_http_request("GET", "/touchline/health", "");
        assert_eq!(status, "200 OK");
        assert!(resp.contains(r#""ok":true"#));
    }

    #[test]
    fn spike1_lua_probe_is_strictly_readonly() {
        let lua = include_str!("../../../bridge-lua/touchline_spike1_probe.lua");
        let forbidden = [
            "SetRecordFieldValue",
            "AddRecord",
            "EditDBTableField",
            "Insert(",
            "Delete(",
            "GameplayAttribulatorSet",
            "SetFloatValue",
            "SetIntValue",
            "SetBoolValue",
            "SetVar(",
        ];
        for pat in forbidden {
            assert!(
                !lua.contains(pat),
                "La sonda Lua Spike 1 no debe contener llamadas de escritura: {pat}"
            );
        }
    }
}
