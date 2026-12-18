//! 极简日志：同时写 stderr 与 `%APPDATA%\QuickCaps\logs\quickcaps.log`
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

use log::{Level, LevelFilter, Metadata, Record};

static LOG_FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);
static LEVEL: Mutex<LevelFilter> = Mutex::new(LevelFilter::Info);

struct SimpleLogger;

impl log::Log for SimpleLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= *LEVEL.lock().unwrap()
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let level = match record.level() {
            Level::Error => "ERROR",
            Level::Warn => " WARN",
            Level::Info => " INFO",
            Level::Debug => "DEBUG",
            Level::Trace => "TRACE",
        };
        let line = format!("{now} {level} [{}] {}\n", record.target(), record.args());
        eprint!("{line}");
        if let Some(file) = LOG_FILE.lock().unwrap().as_mut() {
            let _ = file.write_all(line.as_bytes());
            let _ = file.flush();
        }
    }

    fn flush(&self) {}
}

pub fn init(log_dir: PathBuf, level: &str) {
    std::fs::create_dir_all(&log_dir).ok();
    let path = log_dir.join("quickcaps.log");
    // 超过 2MB 轮转一次
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 2 * 1024 * 1024 {
            let _ = std::fs::rename(&path, log_dir.join("quickcaps.old.log"));
        }
    }
    if let Ok(file) = OpenOptions::new().create(true).append(true).open(&path) {
        *LOG_FILE.lock().unwrap() = Some(file);
    }
    let lf = match level.to_ascii_lowercase().as_str() {
        "trace" => LevelFilter::Trace,
        "debug" => LevelFilter::Debug,
        "warn" => LevelFilter::Warn,
        "error" => LevelFilter::Error,
        _ => LevelFilter::Info,
    };
    *LEVEL.lock().unwrap() = lf;
    let _ = log::set_logger(&SimpleLogger);
    log::set_max_level(lf);
}
