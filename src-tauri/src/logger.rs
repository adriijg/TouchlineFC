//! Sistema de logging persistente y telemetría de rendimiento de Touchline FC.
//!
//! Escribe en `%USERPROFILE%\Documents\TouchlineFC\logs\touchline.log` (con rotación automática
//! al superar 5 MB) tiempos en milisegundos de comandos, sincronizaciones, lector de RAM y errores.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;

pub fn default_log_dir() -> PathBuf {
    let base = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir());
    base.join("Documents").join("TouchlineFC").join("logs")
}

pub fn log_file_path() -> PathBuf {
    default_log_dir().join("touchline.log")
}

fn log_mutex() -> &'static Mutex<Option<File>> {
    static LOG_FILE: OnceLock<Mutex<Option<File>>> = OnceLock::new();
    LOG_FILE.get_or_init(|| Mutex::new(None))
}

fn format_timestamp_utc() -> String {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let total_secs = dur.as_secs() as i64;
    let millis = dur.subsec_millis();

    let days = total_secs.div_euclid(86_400);
    let secs_of_day = total_secs.rem_euclid(86_400);
    let hour = secs_of_day / 3600;
    let min = (secs_of_day % 3600) / 60;
    let sec = secs_of_day % 60;

    // Algoritmo civil_from_days (Howard Hinnant)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    format!("{year:04}-{m:02}-{d:02} {hour:02}:{min:02}:{sec:02}.{millis:03}Z")
}

fn open_or_rotate() -> Option<File> {
    let dir = default_log_dir();
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("touchline.log");
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > MAX_LOG_BYTES {
            let prev = dir.join("touchline.prev.log");
            let _ = fs::remove_file(&prev);
            let _ = fs::rename(&path, &prev);
        }
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .ok()
}

pub fn write_log(level: &str, scope: &str, msg: &str) {
    let ts = format_timestamp_utc();
    let tid = format!("{:?}", std::thread::current().id());
    let line = format!("[{ts}] [{level:<5}] [{tid}] [{scope}] {msg}\n");

    if let Ok(mut guard) = log_mutex().lock() {
        if guard.is_none() {
            *guard = open_or_rotate();
        }
        if let Some(f) = guard.as_mut() {
            if f.write_all(line.as_bytes()).is_err() {
                *guard = None;
            } else {
                let _ = f.flush();
            }
        }
    }
}

pub fn info(scope: &str, msg: impl AsRef<str>) {
    write_log("INFO", scope, msg.as_ref());
}

pub fn warn(scope: &str, msg: impl AsRef<str>) {
    write_log("WARN", scope, msg.as_ref());
}

#[allow(dead_code)]
pub fn error(scope: &str, msg: impl AsRef<str>) {
    write_log("ERROR", scope, msg.as_ref());
}

/// Guard RAII que mide automáticamente cuánto tarda un bloque o comando Tauri
/// y lo escribe en `touchline.log` al salir (marcando `WARN` si supera 250 ms).
pub struct PerfGuard {
    scope: &'static str,
    detail: String,
    started: Instant,
}

impl PerfGuard {
    pub fn new(scope: &'static str, detail: impl Into<String>) -> Self {
        Self {
            scope,
            detail: detail.into(),
            started: Instant::now(),
        }
    }
}

impl Drop for PerfGuard {
    fn drop(&mut self) {
        let ms = self.started.elapsed().as_secs_f64() * 1000.0;
        let level = if ms >= 250.0 { "WARN" } else { "PERF" };
        if self.detail.is_empty() {
            write_log(level, self.scope, &format!("done in {ms:.1} ms"));
        } else {
            write_log(level, self.scope, &format!("{} — {ms:.1} ms", self.detail));
        }
    }
}

/// Lee las últimas `max_lines` líneas de `touchline.log`.
pub fn read_log_tail(max_lines: usize) -> String {
    let path = log_file_path();
    let Ok(raw) = fs::read_to_string(path) else {
        return String::new();
    };
    let lines: Vec<&str> = raw.lines().collect();
    let start = lines.len().saturating_sub(max_lines.clamp(10, 2000));
    lines[start..].join("\n")
}
