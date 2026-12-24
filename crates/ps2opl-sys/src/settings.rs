use std::fs;
use std::io;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DEFAULT_GAMES_ROOT: &str = r"C:\PS2SMB";
pub const DEFAULT_SMB_PORT: u16 = 1024;
pub const DEFAULT_UDPFS_PORT: u16 = 62966; // 0xF5F6
pub const DEFAULT_SHARE_NAME: &str = "games";
pub const DEFAULT_USERNAME: &str = "guest";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ServerMode {
    #[default]
    Dual,
    UdpfsOnly,
    SmbOnly,
}

impl ServerMode {
    pub fn label(&self) -> &'static str {
        match self {
            ServerMode::Dual => "Dual: UDPFS (Ultra-Rápido) + SMBv1 (Clásico)",
            ServerMode::UdpfsOnly => "Solo UDPFS (Máxima velocidad · UDP 62966)",
            ServerMode::SmbOnly => "Solo SMBv1 (OPL clásico · TCP 1024)",
        }
    }

    pub fn short_label(&self) -> &'static str {
        match self {
            ServerMode::Dual => "Dual (UDPFS + SMBv1)",
            ServerMode::UdpfsOnly => "UDPFS",
            ServerMode::SmbOnly => "SMBv1",
        }
    }

    pub fn uses_smb(&self) -> bool {
        matches!(self, ServerMode::Dual | ServerMode::SmbOnly)
    }

    pub fn uses_udpfs(&self) -> bool {
        matches!(self, ServerMode::Dual | ServerMode::UdpfsOnly)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub games_root: PathBuf,
    pub games_volume_serial: Option<u32>,
    pub games_volume_label: Option<String>,
    pub server_mode: ServerMode,
    pub smb_port: u16,
    pub udpfs_port: u16,
    pub share_name: String,
    pub username: String,
    pub allow_write: bool,
    pub preferred_adapter_id: Option<String>,
    pub restrict_to_lan: bool,
    pub allowed_ps2_ip: Option<String>,
    pub max_log_lines: usize,
    pub first_run_completed: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            games_root: PathBuf::from(DEFAULT_GAMES_ROOT),
            games_volume_serial: None,
            games_volume_label: None,
            server_mode: ServerMode::Dual,
            smb_port: DEFAULT_SMB_PORT,
            udpfs_port: DEFAULT_UDPFS_PORT,
            share_name: DEFAULT_SHARE_NAME.to_string(),
            username: DEFAULT_USERNAME.to_string(),
            allow_write: true,
            preferred_adapter_id: None,
            restrict_to_lan: true,
            allowed_ps2_ip: None,
            max_log_lines: 2000,
            first_run_completed: false,
        }
    }
}

impl AppSettings {
    pub fn parsed_allowed_ps2_ip(&self) -> Option<Ipv4Addr> {
        self.allowed_ps2_ip
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|s| s.parse::<Ipv4Addr>().ok())
    }
}

/// Resolves whether the app runs in Portable mode (`portable.flag` or local `config.toml`)
/// or standard Windows AppData mode (`%APPDATA%\PS2OPLServer`).
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub config_file: PathBuf,
    pub logs_dir: PathBuf,
    pub is_portable: bool,
}

impl AppPaths {
    pub fn resolve() -> Self {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(exe_dir) = exe.parent() {
                if exe_dir.join("portable.flag").exists() || exe_dir.join("config.toml").exists() {
                    return Self {
                        config_file: exe_dir.join("config.toml"),
                        logs_dir: exe_dir.join("logs"),
                        data_dir: exe_dir.to_path_buf(),
                        is_portable: true,
                    };
                }
            }
        }

        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("PS2OPLServer");

        Self {
            config_file: base.join("config.toml"),
            logs_dir: base.join("logs"),
            data_dir: base,
            is_portable: false,
        }
    }

    pub fn load_settings(&self) -> (AppSettings, bool) {
        if !self.config_file.exists() {
            return (AppSettings::default(), true);
        }
        match fs::read_to_string(&self.config_file) {
            Ok(text) => match toml::from_str::<AppSettings>(&text) {
                Ok(cfg) => (cfg, false),
                Err(_) => (AppSettings::default(), false),
            },
            Err(_) => (AppSettings::default(), false),
        }
    }

    pub fn save_settings(&self, settings: &AppSettings) -> io::Result<()> {
        fs::create_dir_all(&self.data_dir)?;
        let content = toml::to_string_pretty(settings)
            .map_err(|e| io::Error::other(e.to_string()))?;
        atomic_write(&self.config_file, content.as_bytes())
    }
}

fn atomic_write(path: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, data)?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path)
}
