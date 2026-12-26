use std::collections::HashSet;
use std::fs;
use std::net::{Ipv4Addr, UdpSocket};
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::Command;

pub const OPL_SUBDIRS: [&str; 5] = ["DVD", "CD", "VMC", "CFG", "ART"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageOrigin {
    UsbOrExternal,
    Local,
}

impl StorageOrigin {
    pub fn label(&self) -> &'static str {
        match self {
            StorageOrigin::UsbOrExternal => "USB / Externo",
            StorageOrigin::Local => "Local",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LibraryCandidate {
    pub path: PathBuf,
    pub origin: StorageOrigin,
    pub dvd_count: usize,
    pub cd_count: usize,
    pub vmc_count: usize,
    pub has_opl_layout: bool,
    pub exists: bool,
}

impl LibraryCandidate {
    pub fn total_games(&self) -> usize {
        self.dvd_count + self.cd_count
    }

    pub fn summary(&self) -> String {
        if !self.exists {
            return format!("{} · crear carpeta nueva", self.origin.label());
        }
        if self.total_games() > 0 {
            format!(
                "{} · {} juegos ({} DVD, {} CD{})",
                self.origin.label(),
                self.total_games(),
                self.dvd_count,
                self.cd_count,
                if self.vmc_count > 0 {
                    format!(", {} VMC", self.vmc_count)
                } else {
                    String::new()
                }
            )
        } else if self.has_opl_layout {
            format!("{} · estructura OPL lista (0 juegos)", self.origin.label())
        } else {
            format!("{} · carpeta disponible (0 juegos)", self.origin.label())
        }
    }
}

/// Sanitize a path pasted or dragged into a Linux/Windows terminal.
/// Strips surrounding single/double quotes, leading/trailing spaces,
/// and expands a leading `~` on Unix.
pub fn sanitize_user_path(raw: &str) -> PathBuf {
    let mut s = raw.trim();
    if (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
        || (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
    {
        s = &s[1..s.len() - 1];
    }
    // Unescape common shell-escaped spaces when dragging folders into Linux terminals
    let unescaped = s.replace("\\ ", " ");
    let trimmed = unescaped.trim();

    #[cfg(unix)]
    if let Some(rest) = trimmed.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(rest);
        }
    } else if trimmed == "~" {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home);
        }
    }

    PathBuf::from(trimmed)
}

/// Inspect a directory for PS2 OPL game files (`DVD/`, `CD/`, `VMC/`).
pub fn inspect_candidate(path: PathBuf, origin: StorageOrigin) -> LibraryCandidate {
    let exists = path.is_dir();
    if !exists {
        return LibraryCandidate {
            path,
            origin,
            dvd_count: 0,
            cd_count: 0,
            vmc_count: 0,
            has_opl_layout: false,
            exists: false,
        };
    }

    let dvd_dir = find_child_ci(&path, "DVD");
    let cd_dir = find_child_ci(&path, "CD");
    let vmc_dir = find_child_ci(&path, "VMC");
    let cfg_dir = find_child_ci(&path, "CFG");

    let has_opl_layout = dvd_dir.is_some() || cd_dir.is_some() || cfg_dir.is_some();
    let dvd_count = dvd_dir
        .as_deref()
        .map(|d| count_files_with_exts(d, &["iso", "zso"]))
        .unwrap_or(0);
    let cd_count = cd_dir
        .as_deref()
        .map(|d| count_files_with_exts(d, &["iso", "zso", "bin", "cue"]))
        .unwrap_or(0);
    let vmc_count = vmc_dir
        .as_deref()
        .map(|d| count_files_with_exts(d, &["bin"]))
        .unwrap_or(0);

    LibraryCandidate {
        path,
        origin,
        dvd_count,
        cd_count,
        vmc_count,
        has_opl_layout,
        exists: true,
    }
}

fn find_child_ci(parent: &Path, name: &str) -> Option<PathBuf> {
    let direct = parent.join(name);
    if direct.is_dir() {
        return Some(direct);
    }
    let rd = fs::read_dir(parent).ok()?;
    for entry in rd.flatten() {
        if entry.file_name().to_string_lossy().eq_ignore_ascii_case(name) {
            let p = entry.path();
            if p.is_dir() {
                return Some(p);
            }
        }
    }
    None
}

fn count_files_with_exts(dir: &Path, exts: &[&str]) -> usize {
    let Ok(rd) = fs::read_dir(dir) else {
        return 0;
    };
    rd.flatten()
        .filter(|e| {
            let p = e.path();
            if !p.is_file() {
                return false;
            }
            p.extension()
                .and_then(|s| s.to_str())
                .map(|ext| exts.iter().any(|wanted| ext.eq_ignore_ascii_case(wanted)))
                .unwrap_or(false)
        })
        .count()
}

/// Ensure the standard OPL subfolder structure (`DVD`, `CD`, `VMC`, `CFG`, `ART`) exists.
/// Never deletes or overwrites existing files.
pub fn ensure_opl_folders(root: &Path) -> std::io::Result<Vec<&'static str>> {
    fs::create_dir_all(root)?;
    let mut created = Vec::new();
    for sub in OPL_SUBDIRS {
        if find_child_ci(root, sub).is_none() {
            fs::create_dir_all(root.join(sub))?;
            created.push(sub);
        }
    }
    Ok(created)
}

/// Automatically scan mounted USB drives, external disks, and standard local PS2SMB folders.
pub fn discover_candidates() -> Vec<LibraryCandidate> {
    let mut raw: Vec<(PathBuf, StorageOrigin)> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    let mut push_unique = |p: PathBuf, origin: StorageOrigin| {
        let key = fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
        if seen.insert(key) {
            raw.push((p, origin));
        }
    };

    #[cfg(unix)]
    {
        // 1. Scan mounted USB / removable drives on standard Linux desktop & Raspberry Pi paths:
        //    /media/<user>/*, /run/media/<user>/*, /media/*, /mnt/*
        let mut mount_roots: Vec<PathBuf> = Vec::new();
        for base in ["/media", "/run/media"] {
            if let Ok(rd) = fs::read_dir(base) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    if !p.is_dir() {
                        continue;
                    }
                    // Could be /media/<user>/<drive> or direct /media/<drive>
                    let mut had_subdirs = false;
                    if let Ok(sub_rd) = fs::read_dir(&p) {
                        for sub in sub_rd.flatten() {
                            let sp = sub.path();
                            if sp.is_dir() {
                                // Check if parent looks like a user dir (not an OPL root itself)
                                if find_child_ci(&p, "DVD").is_none()
                                    && find_child_ci(&p, "CD").is_none()
                                {
                                    had_subdirs = true;
                                    mount_roots.push(sp);
                                }
                            }
                        }
                    }
                    if !had_subdirs {
                        mount_roots.push(p);
                    }
                }
            }
        }
        if let Ok(rd) = fs::read_dir("/mnt") {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    mount_roots.push(p);
                }
            }
        }

        for mnt in mount_roots {
            // Check both <mount>/PS2SMB and <mount> directly
            if let Some(sub) = find_child_ci(&mnt, "PS2SMB") {
                push_unique(sub, StorageOrigin::UsbOrExternal);
            }
            push_unique(mnt, StorageOrigin::UsbOrExternal);
        }

        // 2. Default local folder ~/PS2SMB
        if let Ok(home) = std::env::var("HOME") {
            push_unique(PathBuf::from(home).join("PS2SMB"), StorageOrigin::Local);
        }
    }

    #[cfg(windows)]
    {
        // Scan all drive letters C:\ through Z:\
        for letter in b'C'..=b'Z' {
            let root = PathBuf::from(format!("{}:\\", letter as char));
            if !root.is_dir() {
                continue;
            }
            let origin = if letter == b'C' {
                StorageOrigin::Local
            } else {
                StorageOrigin::UsbOrExternal
            };
            let ps2smb = root.join("PS2SMB");
            if ps2smb.is_dir() {
                push_unique(ps2smb, origin.clone());
            } else if letter == b'C' {
                // Always offer default C:\PS2SMB even if not created yet
                push_unique(ps2smb, StorageOrigin::Local);
            }
            if letter != b'C' {
                if find_child_ci(&root, "DVD").is_some() || find_child_ci(&root, "CD").is_some() {
                    push_unique(root, StorageOrigin::UsbOrExternal);
                } else if !root.join("PS2SMB").is_dir() {
                    push_unique(root.join("PS2SMB"), StorageOrigin::UsbOrExternal);
                }
            }
        }
    }

    let mut candidates: Vec<LibraryCandidate> = raw
        .into_iter()
        .map(|(p, o)| inspect_candidate(p, o))
        .collect();

    // Rank candidates:
    // 1) Most games found first
    // 2) Existing OPL folder layout (DVD/CD/CFG)
    // 3) Existing directory
    // 4) USB / external before empty local
    candidates.sort_by(|a, b| {
        b.total_games()
            .cmp(&a.total_games())
            .then_with(|| b.has_opl_layout.cmp(&a.has_opl_layout))
            .then_with(|| b.exists.cmp(&a.exists))
            .then_with(|| {
                let a_usb = matches!(a.origin, StorageOrigin::UsbOrExternal);
                let b_usb = matches!(b.origin, StorageOrigin::UsbOrExternal);
                b_usb.cmp(&a_usb)
            })
            .then_with(|| a.path.cmp(&b.path))
    });

    candidates
}

/// Best-effort LAN IPv4 detection without external dependencies.
pub fn detect_local_ipv4s() -> Vec<(String, Ipv4Addr)> {
    let mut found: Vec<(String, Ipv4Addr)> = Vec::new();
    let mut seen: HashSet<Ipv4Addr> = HashSet::new();

    #[cfg(unix)]
    {
        // Parse `ip -4 -o addr show` if available (standard on almost all Linux distros)
        if let Ok(out) = Command::new("ip").args(["-4", "-o", "addr", "show"]).output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    if parts.len() >= 4 {
                        let iface = parts[1];
                        if iface == "lo"
                            || iface.starts_with("docker")
                            || iface.starts_with("br-")
                            || iface.starts_with("veth")
                            || iface.starts_with("virbr")
                        {
                            continue;
                        }
                        if let Some(ip_str) = parts[3].split('/').next() {
                            if let Ok(ip) = ip_str.parse::<Ipv4Addr>() {
                                if !ip.is_loopback() && !ip.is_link_local() && seen.insert(ip) {
                                    found.push((iface.to_string(), ip));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Universal fallback via UDP route probe (doesn't actually send packets)
    if found.is_empty() {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect("192.168.0.1:80").is_ok() || sock.connect("8.8.8.8:80").is_ok() {
                if let Ok(local) = sock.local_addr() {
                    if let std::net::IpAddr::V4(v4) = local.ip() {
                        if !v4.is_loopback() && seen.insert(v4) {
                            found.push(("LAN".to_string(), v4));
                        }
                    }
                }
            }
        }
    }

    // Prefer Ethernet-like names first (eth*, enp*, eno*, ens*)
    found.sort_by_key(|(iface, _)| {
        let low = iface.to_lowercase();
        if low.starts_with("eth")
            || low.starts_with("enp")
            || low.starts_with("eno")
            || low.starts_with("ens")
        {
            0
        } else if low.starts_with("wl") {
            1
        } else {
            2
        }
    });

    found
}

/// On Linux, check whether `ufw` is active and suggest exact allow commands if needed.
#[cfg(unix)]
pub fn check_linux_firewall_hint(udpfs_port: Option<u16>, smb_port: Option<u16>) -> Option<String> {
    let out = Command::new("ufw").arg("status").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    if !text.to_lowercase().contains("status: active") {
        return None;
    }

    let mut missing = Vec::new();
    if let Some(p) = udpfs_port {
        let needle = format!("{}/udp", p);
        if !text.contains(&needle) {
            missing.push(format!("sudo ufw allow {}", needle));
        }
    }
    if let Some(p) = smb_port {
        let needle = format!("{}/tcp", p);
        if !text.contains(&needle) {
            missing.push(format!("sudo ufw allow {}", needle));
        }
    }

    if missing.is_empty() {
        None
    } else {
        Some(missing.join(" && "))
    }
}

#[cfg(not(unix))]
pub fn check_linux_firewall_hint(_udpfs_port: Option<u16>, _smb_port: Option<u16>) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let p = std::env::temp_dir().join(format!("ps2opl_cli_{}_{}", tag, nanos));
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn test_sanitize_user_path_strips_quotes_and_escaped_spaces() {
        assert_eq!(
            sanitize_user_path("  '/media/tom/MI USB/PS2SMB'  "),
            PathBuf::from("/media/tom/MI USB/PS2SMB")
        );
        assert_eq!(
            sanitize_user_path("\"/media/tom/PS2\""),
            PathBuf::from("/media/tom/PS2")
        );
        assert_eq!(
            sanitize_user_path("/media/tom/MI\\ USB/PS2SMB"),
            PathBuf::from("/media/tom/MI USB/PS2SMB")
        );
    }

    #[test]
    fn test_inspect_and_ensure_opl_folders() {
        let root = tmp_dir("inspect");
        let created = ensure_opl_folders(&root).unwrap();
        assert_eq!(created.len(), 5);

        fs::write(root.join("DVD").join("Game1.iso"), b"iso").unwrap();
        fs::write(root.join("DVD").join("Game2.zso"), b"zso").unwrap();
        fs::write(root.join("CD").join("Game3.iso"), b"cd").unwrap();
        fs::write(root.join("VMC").join("card1.bin"), b"vmc").unwrap();

        let cand = inspect_candidate(root.clone(), StorageOrigin::UsbOrExternal);
        assert!(cand.exists);
        assert!(cand.has_opl_layout);
        assert_eq!(cand.dvd_count, 2);
        assert_eq!(cand.cd_count, 1);
        assert_eq!(cand.vmc_count, 1);
        assert_eq!(cand.total_games(), 3);

        // Second call creates nothing and preserves files
        let created2 = ensure_opl_folders(&root).unwrap();
        assert!(created2.is_empty());
        assert!(root.join("DVD").join("Game1.iso").is_file());

        let _ = fs::remove_dir_all(&root);
    }
}
