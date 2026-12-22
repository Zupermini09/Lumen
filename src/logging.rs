//! A small log for bug reports. Starts afresh each time, and never holds a token.

use std::fs::{self, File};
use std::io::Write;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use log::{Level, LevelFilter, Log, Metadata, Record};

use crate::config::log_file;
use crate::player::redact;

const LIMIT: usize = 4 << 20;

struct Logger {
    file: Mutex<(Option<File>, usize)>,
    print: bool,
}

pub fn start() {
    let path = log_file();
    let _ = path.parent().map(fs::create_dir_all);
    // The previous one is kept: after a crash that is the interesting one.
    let _ = fs::rename(&path, path.with_extension("old.log"));
    let verbose = std::env::var_os("LUMEN_DEBUG").is_some();
    let logger = Logger { file: Mutex::new((File::create(&path).ok(), 0)), print: verbose || std::env::args().any(|a| a == "--probe") };
    if log::set_boxed_logger(Box::new(logger)).is_ok() {
        log::set_max_level(if verbose { LevelFilter::Debug } else { LevelFilter::Info });
    }
    log::info!("Lumen {} on {} {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("{info}");
        default(info);
    }));
}

impl Log for Logger {
    fn enabled(&self, meta: &Metadata) -> bool {
        meta.target().starts_with("lumen") || meta.level() <= Level::Error
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let day = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO).as_secs() % 86_400;
        let line = format!("{:02}:{:02}:{:02} {:5} {}\n", day / 3600, day / 60 % 60, day % 60, record.level(), redact(&record.args().to_string()));
        if self.print {
            eprint!("{line}");
        }
        let mut file = self.file.lock().unwrap_or_else(|e| e.into_inner());
        if file.1 < LIMIT {
            file.1 += line.len();
            if let Some(file) = &mut file.0 {
                let _ = file.write_all(line.as_bytes());
            }
        }
    }

    fn flush(&self) {}
}
