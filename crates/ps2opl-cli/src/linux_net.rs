#[cfg(unix)]
use std::process::Command;

/// Snapshot of Linux NetworkManager Ethernet/Wi-Fi state for Plug & Play PS2 direct cable setup.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct LinuxNetInfo {
    pub has_nmcli: bool,
    pub ethernet_dev: Option<String>,
    pub ethernet_state: String,
    pub ps2_profile_exists: bool,
    pub ethernet_has_192_168_0_2: bool,
    pub wifi_in_same_subnet: Option<(String, String)>, // (iface, ip)
}

#[cfg(unix)]
pub fn inspect_linux_network(local_ips: &[(String, std::net::Ipv4Addr)]) -> LinuxNetInfo {
    let mut info = LinuxNetInfo {
        has_nmcli: false,
        ethernet_dev: None,
        ethernet_state: String::new(),
        ps2_profile_exists: false,
        ethernet_has_192_168_0_2: false,
        wifi_in_same_subnet: None,
    };

    // 1. Check nmcli availability & find Ethernet device
    if let Ok(out) = Command::new("nmcli")
        .args(["-t", "-f", "DEVICE,TYPE,STATE", "dev"])
        .output()
    {
        if out.status.success() {
            info.has_nmcli = true;
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                let parts: Vec<&str> = line.split(':').collect();
                if parts.len() >= 3 && parts[1] == "ethernet" {
                    info.ethernet_dev = Some(parts[0].to_string());
                    info.ethernet_state = parts[2].to_string();
                    break;
                }
            }
        }
    }

    if !info.has_nmcli {
        return info;
    }

    // 2. Check if PS2-OPL connection profile already exists
    if let Ok(out) = Command::new("nmcli")
        .args(["-t", "-f", "NAME", "con", "show"])
        .output()
    {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            info.ps2_profile_exists = text.lines().any(|l| l.trim() == "PS2-OPL");
        }
    }

    // 3. Inspect current IPv4 addresses for Ethernet 192.168.0.2 & Wi-Fi 192.168.0.x conflict
    for (iface, ip) in local_ips {
        let oct = ip.octets();
        let low = iface.to_lowercase();
        let is_eth = info
            .ethernet_dev
            .as_deref()
            .map(|e| e == iface)
            .unwrap_or_else(|| {
                low.starts_with("eth")
                    || low.starts_with("enp")
                    || low.starts_with("eno")
                    || low.starts_with("ens")
            });
        let is_wifi = low.starts_with("wl");

        if is_eth && oct == [192, 168, 0, 2] {
            info.ethernet_has_192_168_0_2 = true;
        }
        if is_wifi && oct[0] == 192 && oct[1] == 168 && oct[2] == 0 {
            info.wifi_in_same_subnet = Some((iface.clone(), ip.to_string()));
        }
    }

    info
}

#[cfg(not(unix))]
pub fn inspect_linux_network(_local_ips: &[(String, std::net::Ipv4Addr)]) -> LinuxNetInfo {
    LinuxNetInfo {
        has_nmcli: false,
        ethernet_dev: None,
        ethernet_state: String::new(),
        ps2_profile_exists: false,
        ethernet_has_192_168_0_2: false,
        wifi_in_same_subnet: None,
    }
}

#[cfg(unix)]
fn run_nmcli_with_sudo_fallback(args: &[&str]) -> Result<String, String> {
    // Try direct nmcli first (works without sudo for desktop NetworkManager sessions)
    if let Ok(out) = Command::new("nmcli").args(args).output() {
        if out.status.success() {
            return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
        }
    }
    // Fallback to interactive sudo (inherits terminal so user can enter password cleanly)
    let status = Command::new("sudo")
        .arg("nmcli")
        .args(args)
        .status()
        .map_err(|e| format!("No se pudo ejecutar nmcli: {}", e))?;
    if status.success() {
        Ok(String::new())
    } else {
        Err(format!("nmcli falló con código {:?}", status.code()))
    }
}

/// Create (if needed) and activate the persistent `PS2-OPL` Ethernet profile (192.168.0.2/24).
/// Returns Ok(true) if active now, Ok(false) if profile was saved and waits for PS2 link-up.
#[cfg(unix)]
pub fn setup_ps2_ethernet_profile(eth_dev: &str, profile_exists: bool) -> Result<bool, String> {
    if !profile_exists {
        run_nmcli_with_sudo_fallback(&[
            "con",
            "add",
            "type",
            "ethernet",
            "ifname",
            eth_dev,
            "con-name",
            "PS2-OPL",
            "ipv4.method",
            "manual",
            "ipv4.addresses",
            "192.168.0.2/24",
            "ipv4.never-default",
            "yes",
            "autoconnect",
            "yes",
        ])?;
    } else {
        let _ = run_nmcli_with_sudo_fallback(&[
            "con",
            "mod",
            "PS2-OPL",
            "connection.interface-name",
            eth_dev,
            "ipv4.method",
            "manual",
            "ipv4.addresses",
            "192.168.0.2/24",
            "ipv4.never-default",
            "yes",
            "autoconnect",
            "yes",
        ]);
    }

    // Try activating right away (if PS2 isn't inside OPL yet, link may not have carrier yet)
    match run_nmcli_with_sudo_fallback(&["con", "up", "PS2-OPL"]) {
        Ok(_) => Ok(true),
        Err(_) => Ok(false),
    }
}

#[cfg(not(unix))]
#[allow(dead_code)]
pub fn setup_ps2_ethernet_profile(_eth_dev: &str, _profile_exists: bool) -> Result<bool, String> {
    Err("Solo disponible en Linux".to_string())
}

#[cfg(unix)]
pub fn set_linux_wifi_enabled(enabled: bool) -> Result<(), String> {
    let state = if enabled { "on" } else { "off" };
    run_nmcli_with_sudo_fallback(&["radio", "wifi", state]).map(|_| ())
}

#[cfg(not(unix))]
#[allow(dead_code)]
pub fn set_linux_wifi_enabled(_enabled: bool) -> Result<(), String> {
    Ok(())
}
