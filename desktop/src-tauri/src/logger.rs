//! Tiny file logger: `<app_log_dir>\desktop.log`, epoch-ms timestamps, origin-only URLs (design B2.11).

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use url::Url;

static SINK: OnceLock<Mutex<File>> = OnceLock::new();

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Opens `<dir>\desktop.log` for appending. Later calls and failures are ignored; logging then
/// falls back to stderr.
pub fn init(dir: &Path) {
    let _ = fs::create_dir_all(dir);
    if let Ok(file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("desktop.log"))
    {
        let _ = SINK.set(Mutex::new(file));
    }
}

/// Reduces a URL to its origin so no secret in a path or query reaches the log.
pub fn origin_of(url: &str) -> String {
    match Url::parse(url) {
        Ok(parsed) => {
            let origin = parsed.origin().ascii_serialization();
            if origin == "null" {
                "<opaque>".to_string()
            } else {
                origin
            }
        }
        Err(_) => "<invalid url>".to_string(),
    }
}

fn write(level: &str, message: &str) {
    let line = format!("{} {} {}\n", now_ms(), level, message);
    match SINK.get() {
        Some(file) => {
            if let Ok(mut file) = file.lock() {
                let _ = file.write_all(line.as_bytes());
            }
        }
        None => {
            let _ = std::io::stderr().write_all(line.as_bytes());
        }
    }
}

pub fn info(message: impl AsRef<str>) {
    write("INFO", message.as_ref());
}

pub fn warn(message: impl AsRef<str>) {
    write("WARN", message.as_ref());
}

pub fn error(message: impl AsRef<str>) {
    write("ERROR", message.as_ref());
}
