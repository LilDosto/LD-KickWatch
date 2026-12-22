use crate::error::AppError;
use log::{Level, LevelFilter, Metadata, Record};
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

const MAX_LOG_SIZE_BYTES: u64 = 5 * 1024 * 1024; // 5 MB
const RING_BUFFER_CAPACITY: usize = 200;

pub struct AppLogger {
    file_mutex: Mutex<Option<File>>,
    log_dir: PathBuf,
    recent_logs: Mutex<VecDeque<String>>,
}

static LOGGER: Mutex<Option<&'static AppLogger>> = Mutex::new(None);

impl AppLogger {
    pub fn init() -> Result<&'static AppLogger, AppError> {
        let mut dir = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
        dir.push("LDKickWatch");
        let _ = fs::create_dir_all(&dir);

        let log_file_path = dir.join("app.log");

        // Rotate if existing log file exceeds max size
        if let Ok(meta) = fs::metadata(&log_file_path) {
            if meta.len() > MAX_LOG_SIZE_BYTES {
                let backup_path = dir.join("app.log.old");
                let _ = fs::rename(&log_file_path, backup_path);
            }
        }

        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_file_path)
            .ok();

        let logger = Box::leak(Box::new(Self {
            file_mutex: Mutex::new(file),
            log_dir: dir,
            recent_logs: Mutex::new(VecDeque::with_capacity(RING_BUFFER_CAPACITY)),
        }));

        if log::set_logger(logger).is_ok() {
            log::set_max_level(LevelFilter::Info);
        }

        if let Ok(mut global) = LOGGER.lock() {
            *global = Some(logger);
        }

        log::info!(
            "=== LD KickWatch v{} Günlük Kaydı Başlatıldı ===",
            env!("CARGO_PKG_VERSION")
        );
        Ok(logger)
    }

    pub fn get_instance() -> Option<&'static AppLogger> {
        LOGGER.lock().ok().and_then(|g| *g)
    }

    pub fn get_recent_logs(&self) -> Vec<String> {
        if let Ok(buf) = self.recent_logs.lock() {
            buf.iter().cloned().collect()
        } else {
            Vec::new()
        }
    }

    pub fn clear_logs(&self) -> Result<(), AppError> {
        if let Ok(mut buf) = self.recent_logs.lock() {
            buf.clear();
        }

        let log_file_path = self.log_dir.join("app.log");
        if let Ok(mut file_guard) = self.file_mutex.lock() {
            *file_guard = None;
            let _ = fs::remove_file(&log_file_path);
            *file_guard = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&log_file_path)
                .ok();
        }

        log::info!("Günlük kayıtları temizlendi.");
        Ok(())
    }

    pub fn get_log_dir(&self) -> PathBuf {
        self.log_dir.clone()
    }
}

impl log::Log for AppLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= Level::Info
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }

        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let line = format!(
            "[{}] [{:<5}] [{}] {}\n",
            now,
            record.level(),
            record.target(),
            record.args()
        );

        // Update in-memory ring buffer
        if let Ok(mut buf) = self.recent_logs.lock() {
            if buf.len() >= RING_BUFFER_CAPACITY {
                buf.pop_front();
            }
            buf.push_back(line.trim_end().to_string());
        }

        // Write to log file with automatic size rotation
        if let Ok(mut file_opt) = self.file_mutex.lock() {
            if let Some(ref mut file) = *file_opt {
                let _ = file.write_all(line.as_bytes());
                let _ = file.flush();

                if let Ok(meta) = file.metadata() {
                    if meta.len() > MAX_LOG_SIZE_BYTES {
                        let log_file_path = self.log_dir.join("app.log");
                        let backup_path = self.log_dir.join("app.log.old");
                        drop(file_opt); // Release lock before rename

                        if let Ok(mut re_lock) = self.file_mutex.lock() {
                            *re_lock = None;
                            let _ = fs::rename(&log_file_path, backup_path);
                            *re_lock = OpenOptions::new()
                                .create(true)
                                .append(true)
                                .open(&log_file_path)
                                .ok();
                        }
                    }
                }
            }
        }
    }

    fn flush(&self) {
        if let Ok(mut file_opt) = self.file_mutex.lock() {
            if let Some(ref mut file) = *file_opt {
                let _ = file.flush();
            }
        }
    }
}
