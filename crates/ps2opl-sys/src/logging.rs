use std::fs::{self, OpenOptions};
use std::io::Write;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::thread;

use chrono::{DateTime, Local};
use crossbeam_channel::{unbounded, Receiver, Sender};
use ps2opl_smb::{EventCategory, EventLevel, SmbEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Success,
    Info,
    Warn,
    Error,
    Debug,
}

impl LogLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            LogLevel::Success => "OK",
            LogLevel::Info => "INFO",
            LogLevel::Warn => "WARN",
            LogLevel::Error => "ERROR",
            LogLevel::Debug => "DEBUG",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogCategory {
    System,
    Network,
    Firewall,
    Smb,
    Files,
    Diag,
}

impl LogCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            LogCategory::System => "SYSTEM",
            LogCategory::Network => "NETWORK",
            LogCategory::Firewall => "FIREWALL",
            LogCategory::Smb => "SMB",
            LogCategory::Files => "FILES",
            LogCategory::Diag => "DIAG",
        }
    }

    pub const ALL: &'static [LogCategory] = &[
        LogCategory::System,
        LogCategory::Network,
        LogCategory::Firewall,
        LogCategory::Smb,
        LogCategory::Files,
        LogCategory::Diag,
    ];
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub timestamp: DateTime<Local>,
    pub level: LogLevel,
    pub category: LogCategory,
    pub message: String,
    pub remote_ip: Option<IpAddr>,
    pub smb_op: Option<String>,
    pub file_path: Option<String>,
    pub result: Option<String>,
}

impl LogEntry {
    pub fn new(level: LogLevel, category: LogCategory, message: impl Into<String>) -> Self {
        Self {
            timestamp: Local::now(),
            level,
            category,
            message: message.into(),
            remote_ip: None,
            smb_op: None,
            file_path: None,
            result: None,
        }
    }

    pub fn from_smb_event(ev: SmbEvent) -> Self {
        let level = match ev.level {
            EventLevel::Success => LogLevel::Success,
            EventLevel::Info => LogLevel::Info,
            EventLevel::Warn => LogLevel::Warn,
            EventLevel::Error => LogLevel::Error,
            EventLevel::Debug => LogLevel::Debug,
        };
        let category = match ev.category {
            EventCategory::Smb => LogCategory::Smb,
            EventCategory::Files => LogCategory::Files,
        };
        Self {
            timestamp: ev.timestamp,
            level,
            category,
            message: ev.message,
            remote_ip: ev.remote_ip,
            smb_op: ev.smb_op,
            file_path: ev.file_path,
            result: ev.result,
        }
    }

    /// Console line matching the requested real-time display style.
    pub fn format_console_line(&self) -> String {
        format!(
            "[{}] [{}] {}",
            self.timestamp.format("%H:%M:%S"),
            self.category.as_str(),
            self.message
        )
    }

    /// Structured full line for persistent daily log files and exports.
    pub fn format_file_line(&self) -> String {
        let mut line = format!(
            "[{}] [{}] [{}] {}",
            self.timestamp.format("%Y-%m-%d %H:%M:%S"),
            self.level.as_str(),
            self.category.as_str(),
            self.message
        );
        if let Some(ip) = self.remote_ip {
            line.push_str(&format!(" | ip={}", ip));
        }
        if let Some(ref op) = self.smb_op {
            line.push_str(&format!(" | op={}", op));
        }
        if let Some(ref fp) = self.file_path {
            line.push_str(&format!(" | file={}", fp));
        }
        if let Some(ref res) = self.result {
            line.push_str(&format!(" | result={}", res));
        }
        line
    }
}

#[derive(Clone)]
pub struct Logger {
    tx: Sender<LogEntry>,
}

impl Logger {
    pub fn log(&self, entry: LogEntry) {
        let _ = self.tx.try_send(entry);
    }

    pub fn info(&self, cat: LogCategory, msg: impl Into<String>) {
        self.log(LogEntry::new(LogLevel::Info, cat, msg));
    }

    pub fn success(&self, cat: LogCategory, msg: impl Into<String>) {
        self.log(LogEntry::new(LogLevel::Success, cat, msg));
    }

    pub fn warn(&self, cat: LogCategory, msg: impl Into<String>) {
        self.log(LogEntry::new(LogLevel::Warn, cat, msg));
    }

    pub fn error(&self, cat: LogCategory, msg: impl Into<String>) {
        self.log(LogEntry::new(LogLevel::Error, cat, msg));
    }

    pub fn debug(&self, cat: LogCategory, msg: impl Into<String>) {
        self.log(LogEntry::new(LogLevel::Debug, cat, msg));
    }
}

pub struct LogManager {
    pub logger: Logger,
    pub ui_rx: Receiver<LogEntry>,
    pub log_file_path: PathBuf,
    pub smb_tx: Sender<SmbEvent>,
}

impl LogManager {
    pub fn start(logs_dir: &Path) -> Self {
        let _ = fs::create_dir_all(logs_dir);
        let filename = format!("ps2oplserver-{}.log", Local::now().format("%Y-%m-%d"));
        let log_file_path = logs_dir.join(filename);

        let (in_tx, in_rx) = unbounded::<LogEntry>();
        let (ui_tx, ui_rx) = unbounded::<LogEntry>();
        let (smb_tx, smb_rx) = unbounded::<SmbEvent>();

        // Bridge SMB server events into the unified structured log pipeline
        let bridge_tx = in_tx.clone();
        let _ = thread::Builder::new()
            .name("ps2opl-smb-log-bridge".to_string())
            .spawn(move || {
                while let Ok(ev) = smb_rx.recv() {
                    let _ = bridge_tx.send(LogEntry::from_smb_event(ev));
                }
            });

        // Dedicated non-blocking disk writer + UI fan-out thread
        let file_path_clone = log_file_path.clone();
        let _ = thread::Builder::new()
            .name("ps2opl-log-writer".to_string())
            .spawn(move || {
                let mut file = OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&file_path_clone)
                    .ok();

                while let Ok(entry) = in_rx.recv() {
                    if let Some(ref mut f) = file {
                        let _ = writeln!(f, "{}", entry.format_file_line());
                        let _ = f.flush();
                    }
                    let _ = ui_tx.try_send(entry);
                }
            });

        Self {
            logger: Logger { tx: in_tx },
            ui_rx,
            log_file_path,
            smb_tx,
        }
    }

    pub fn export_entries(path: &Path, entries: &[LogEntry]) -> std::io::Result<()> {
        let mut out = String::new();
        for e in entries {
            out.push_str(&e.format_file_line());
            out.push('\n');
        }
        fs::write(path, out)
    }
}
