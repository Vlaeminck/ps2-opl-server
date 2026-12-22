pub mod handlers;
pub mod protocol;
pub mod server;
pub mod session;
pub mod share;

use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};

pub use server::{SmbServerConfig, SmbServerHandle};
pub use share::Share;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventLevel {
    Success,
    Info,
    Warn,
    Error,
    Debug,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventCategory {
    Smb,
    Files,
}

#[derive(Debug, Clone)]
pub struct SmbEvent {
    pub timestamp: DateTime<Local>,
    pub level: EventLevel,
    pub category: EventCategory,
    pub remote_ip: Option<IpAddr>,
    pub smb_op: Option<String>,
    pub file_path: Option<String>,
    pub message: String,
    pub result: Option<String>,
}

impl SmbEvent {
    pub fn smb(
        level: EventLevel,
        remote_ip: Option<IpAddr>,
        smb_op: Option<&str>,
        file_path: Option<String>,
        message: impl Into<String>,
        result: Option<&str>,
    ) -> Self {
        Self {
            timestamp: Local::now(),
            level,
            category: EventCategory::Smb,
            remote_ip,
            smb_op: smb_op.map(str::to_string),
            file_path,
            message: message.into(),
            result: result.map(str::to_string),
        }
    }

    pub fn files(
        level: EventLevel,
        remote_ip: Option<IpAddr>,
        smb_op: Option<&str>,
        file_path: Option<String>,
        message: impl Into<String>,
        result: Option<&str>,
    ) -> Self {
        Self {
            timestamp: Local::now(),
            level,
            category: EventCategory::Files,
            remote_ip,
            smb_op: smb_op.map(str::to_string),
            file_path,
            message: message.into(),
            result: result.map(str::to_string),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConnectedClient {
    pub addr: SocketAddr,
    pub connected_at: Instant,
    pub last_activity: Instant,
    pub last_file: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MetricsSnapshot {
    pub bytes_read: u64,
    pub bytes_written: u64,
    pub requests_processed: u64,
    pub errors: u64,
    pub active_connections: u64,
    pub uptime: Duration,
    pub connected_clients: Vec<ConnectedClient>,
}
