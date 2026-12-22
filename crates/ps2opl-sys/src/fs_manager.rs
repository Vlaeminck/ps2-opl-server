use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const STANDARD_FOLDERS: &[&str] = &["DVD", "CD", "VMC", "CFG", "ART"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiskStatus {
    Ready { drive_kind: String },
    Disconnected,
    DriveLetterChanged { detected_drive: Option<String> },
    FolderMissing,
}

impl DiskStatus {
    pub fn is_ok(&self) -> bool {
        matches!(self, DiskStatus::Ready { .. })
    }

    pub fn label(&self) -> String {
        match self {
            DiskStatus::Ready { drive_kind } => format!("Disponible ({})", drive_kind),
            DiskStatus::Disconnected => "Disco desconectado o unidad no disponible".to_string(),
            DiskStatus::DriveLetterChanged {
                detected_drive: Some(drv),
            } => format!(
                "El disco cambió de letra (detectado en {}). Seleccioná la carpeta nuevamente.",
                drv
            ),
            DiskStatus::DriveLetterChanged {
                detected_drive: None,
            } => "El disco externo cambió de letra o es otro volumen. Seleccioná la carpeta nuevamente."
                .to_string(),
            DiskStatus::FolderMissing => "La carpeta de juegos no existe".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct VolumeInfo {
    pub root_drive: String,
    pub serial_number: u32,
    pub label: String,
    pub drive_kind: String,
    pub free_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct GameEntry {
    pub name: String,
    pub media: &'static str, // "DVD" or "CD"
    pub size_bytes: u64,
    pub path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct LibrarySnapshot {
    pub root: PathBuf,
    pub disk_status: DiskStatus,
    pub volume_info: Option<VolumeInfo>,
    pub dvd_count: usize,
    pub cd_count: usize,
    pub total_games: usize,
    pub vmc_count: usize,
    pub cfg_count: usize,
    pub games_bytes: u64,
    pub games: Vec<GameEntry>,
}

/// Ensures `root` and the 5 standard OPL subfolders (`DVD`, `CD`, `VMC`, `CFG`, `ART`) exist.
/// Never deletes or modifies any existing file.
pub fn ensure_opl_structure(root: &Path) -> io::Result<Vec<String>> {
    let mut created = Vec::new();
    if !root.exists() {
        fs::create_dir_all(root)?;
        created.push(root.display().to_string());
    }
    for sub in STANDARD_FOLDERS {
        let p = root.join(sub);
        if !p.exists() {
            fs::create_dir_all(&p)?;
            created.push(sub.to_string());
        }
    }
    Ok(created)
}

pub fn scan_library(root: &Path, saved_serial: Option<u32>) -> LibrarySnapshot {
    let vol = query_volume_info(root);

    let disk_status = match (&vol, saved_serial) {
        (None, Some(serial)) => {
            let moved = find_drive_by_serial(serial);
            if moved.is_some() {
                DiskStatus::DriveLetterChanged {
                    detected_drive: moved,
                }
            } else {
                DiskStatus::Disconnected
            }
        }
        (None, None) => {
            if root.exists() {
                DiskStatus::Ready {
                    drive_kind: "Local".to_string(),
                }
            } else {
                DiskStatus::Disconnected
            }
        }
        (Some(v), Some(serial)) if v.serial_number != 0 && v.serial_number != serial => {
            let moved = find_drive_by_serial(serial);
            DiskStatus::DriveLetterChanged {
                detected_drive: moved,
            }
        }
        (Some(v), _) => {
            if root.is_dir() {
                DiskStatus::Ready {
                    drive_kind: v.drive_kind.clone(),
                }
            } else {
                DiskStatus::FolderMissing
            }
        }
    };

    if !root.is_dir() {
        return LibrarySnapshot {
            root: root.to_path_buf(),
            disk_status,
            volume_info: vol,
            dvd_count: 0,
            cd_count: 0,
            total_games: 0,
            vmc_count: 0,
            cfg_count: 0,
            games_bytes: 0,
            games: Vec::new(),
        };
    }

    let mut games = Vec::new();
    let dvd_games = scan_game_folder(&root.join("DVD"), "DVD");
    let cd_games = scan_game_folder(&root.join("CD"), "CD");
    let dvd_count = dvd_games.len();
    let cd_count = cd_games.len();
    games.extend(dvd_games);
    games.extend(cd_games);
    games.sort_by_key(|a| a.name.to_lowercase());

    let games_bytes: u64 = games.iter().map(|g| g.size_bytes).sum();
    let vmc_count = count_ext(&root.join("VMC"), &["bin"]);
    let cfg_count = count_ext(&root.join("CFG"), &["cfg"]);

    LibrarySnapshot {
        root: root.to_path_buf(),
        disk_status,
        volume_info: vol,
        dvd_count,
        cd_count,
        total_games: dvd_count + cd_count,
        vmc_count,
        cfg_count,
        games_bytes,
        games,
    }
}

fn scan_game_folder(folder: &Path, media: &'static str) -> Vec<GameEntry> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(folder) else {
        return out;
    };
    for ent in rd.flatten() {
        let path = ent.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if matches!(ext.as_str(), "iso" | "zso" | "ziso") {
            let size_bytes = ent.metadata().map(|m| m.len()).unwrap_or(0);
            let name = ent.file_name().to_string_lossy().into_owned();
            out.push(GameEntry {
                name,
                media,
                size_bytes,
                path,
            });
        }
    }
    out
}

fn count_ext(folder: &Path, exts: &[&str]) -> usize {
    let Ok(rd) = fs::read_dir(folder) else {
        return 0;
    };
    rd.flatten()
        .filter(|e| {
            let p = e.path();
            p.is_file()
                && p.extension()
                    .and_then(|x| x.to_str())
                    .map(|x| exts.iter().any(|want| x.eq_ignore_ascii_case(want)))
                    .unwrap_or(false)
        })
        .count()
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * KB;
    const GB: f64 = 1024.0 * MB;
    const TB: f64 = 1024.0 * GB;
    let b = bytes as f64;
    if b >= TB {
        format!("{:.2} TB", b / TB)
    } else if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

pub fn open_in_explorer(path: &Path) {
    let _ = Command::new("explorer.exe").arg(path).spawn();
}

pub fn extract_drive_root(path: &Path) -> Option<String> {
    let s = path.to_string_lossy();
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        Some(format!("{}:\\", (bytes[0] as char).to_ascii_uppercase()))
    } else {
        None
    }
}

#[cfg(windows)]
pub fn query_volume_info(path: &Path) -> Option<VolumeInfo> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeInformationW,
    };

    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_FIXED: u32 = 3;
    const DRIVE_REMOTE: u32 = 4;

    let drive_root = extract_drive_root(path)?;
    let wide_root: Vec<u16> = drive_root.encode_utf16().chain(std::iter::once(0)).collect();

    unsafe {
        let dtype = GetDriveTypeW(wide_root.as_ptr());
        if dtype <= 1 {
            return None;
        }
        let drive_kind = match dtype {
            DRIVE_REMOVABLE => "USB / Extraíble",
            DRIVE_FIXED => "Disco local / USB",
            DRIVE_REMOTE => "Unidad de red",
            _ => "Disco",
        }
        .to_string();

        let mut vol_name = [0u16; 261];
        let mut serial: u32 = 0;
        let mut max_comp: u32 = 0;
        let mut fs_flags: u32 = 0;
        let ok = GetVolumeInformationW(
            wide_root.as_ptr(),
            vol_name.as_mut_ptr(),
            vol_name.len() as u32,
            &mut serial,
            &mut max_comp,
            &mut fs_flags,
            std::ptr::null_mut(),
            0,
        );
        if ok == 0 {
            return None;
        }
        let label_len = vol_name
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(vol_name.len());
        let label = String::from_utf16_lossy(&vol_name[..label_len]);

        let mut free_avail: u64 = 0;
        let mut total_bytes: u64 = 0;
        let mut total_free: u64 = 0;
        let _ = GetDiskFreeSpaceExW(
            wide_root.as_ptr(),
            &mut free_avail,
            &mut total_bytes,
            &mut total_free,
        );

        Some(VolumeInfo {
            root_drive: drive_root,
            serial_number: serial,
            label,
            drive_kind,
            free_bytes: free_avail,
            total_bytes,
        })
    }
}

#[cfg(not(windows))]
pub fn query_volume_info(_path: &Path) -> Option<VolumeInfo> {
    None
}

#[cfg(windows)]
pub fn find_drive_by_serial(target_serial: u32) -> Option<String> {
    if target_serial == 0 {
        return None;
    }
    for letter in b'C'..=b'Z' {
        let root = format!("{}:\\", letter as char);
        if let Some(info) = query_volume_info(Path::new(&root)) {
            if info.serial_number == target_serial {
                return Some(root);
            }
        }
    }
    None
}

#[cfg(not(windows))]
pub fn find_drive_by_serial(_target_serial: u32) -> Option<String> {
    None
}
