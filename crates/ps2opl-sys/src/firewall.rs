use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

pub const FIREWALL_RULE_NAME: &str = "PS2 OPL Server SMBv1";
pub const FIREWALL_UDPFS_RULE_NAME: &str = "PS2 OPL Server UDPFS";
pub const FIREWALL_DIRECT_SMB_RULE_NAME: &str = "PS2 OPL Server SMBv1 (Cable Directo)";
pub const FIREWALL_DIRECT_UDPFS_RULE_NAME: &str = "PS2 OPL Server UDPFS (Cable Directo)";

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FirewallStatus {
    Configured,
    Missing,
    PortMismatch { configured_ports: String },
    Disabled,
    Unknown(String),
}

impl FirewallStatus {
    pub fn is_ok(&self) -> bool {
        matches!(self, FirewallStatus::Configured)
    }

    pub fn label(&self) -> String {
        match self {
            FirewallStatus::Configured => "Permitido (Regla activa)".to_string(),
            FirewallStatus::Missing => "Regla no configurada".to_string(),
            FirewallStatus::PortMismatch { configured_ports } => {
                format!("Puerto distinto en regla ({})", configured_ports)
            }
            FirewallStatus::Disabled => "Regla deshabilitada".to_string(),
            FirewallStatus::Unknown(msg) => format!("No verificado ({})", msg),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FirewallScope {
    LocalSubnet,
    SpecificIp(Ipv4Addr),
}

impl FirewallScope {
    fn netsh_remoteip(&self) -> String {
        match self {
            FirewallScope::LocalSubnet => "localsubnet".to_string(),
            FirewallScope::SpecificIp(ip) => ip.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortStatus {
    Available,
    InUseByProcess { pid: u32, process_name: String },
    WindowsExcludedOrBlocked,
    Error(String),
}

/// Checks Windows Firewall rules for the active ServerMode (TCP SMBv1 and/or UDP UDPFS)
/// without requiring administrator privileges via `HNetCfg.FwPolicy2`.
pub fn check_firewall_rules(
    smb_port: u16,
    udpfs_port: u16,
    check_smb: bool,
    check_udpfs: bool,
) -> FirewallStatus {
    if check_smb {
        let st = check_single_rule(FIREWALL_RULE_NAME, 6, smb_port);
        if !st.is_ok() {
            return st;
        }
    }
    if check_udpfs {
        let st = check_single_rule(FIREWALL_UDPFS_RULE_NAME, 17, udpfs_port);
        if !st.is_ok() {
            return st;
        }
    }
    FirewallStatus::Configured
}

/// Checks whether the strictly-scoped direct-cable firewall rules
/// (`localip=192.168.0.2`, `remoteip=192.168.0.0/24`, `profile=private,public`) are active.
/// These rules ensure Windows' "Unidentified Network (Public)" never blocks a direct PS2 cable
/// without weakening security on Wi-Fi or public networks.
pub fn check_direct_cable_firewall_rules(
    smb_port: u16,
    udpfs_port: u16,
    check_smb: bool,
    check_udpfs: bool,
) -> FirewallStatus {
    if check_smb {
        let st = check_single_rule(FIREWALL_DIRECT_SMB_RULE_NAME, 6, smb_port);
        if !st.is_ok() {
            return st;
        }
    }
    if check_udpfs {
        let st = check_single_rule(FIREWALL_DIRECT_UDPFS_RULE_NAME, 17, udpfs_port);
        if !st.is_ok() {
            return st;
        }
    }
    FirewallStatus::Configured
}

/// Checks if the Windows Firewall rule `PS2 OPL Server SMBv1` exists and allows
/// inbound TCP on `port` (read-only, does NOT require administrator privileges).
pub fn check_firewall_rule(port: u16) -> FirewallStatus {
    check_single_rule(FIREWALL_RULE_NAME, 6, port)
}

fn check_single_rule(rule_name: &str, expected_proto: u8, port: u16) -> FirewallStatus {
    #[cfg(not(windows))]
    {
        let _ = (rule_name, expected_proto, port);
        return FirewallStatus::Unknown("Solo disponible en Windows".to_string());
    }

    #[cfg(windows)]
    {
        // Use HNetCfg.FwPolicy2 COM object: works WITHOUT administrator privileges
        // and returns numeric constants independent of Windows UI language.
        // Direction: 1 = Inbound, Action: 1 = Allow, Protocol: 6 = TCP, 17 = UDP.
        let script = format!(
            "$fw = New-Object -ComObject HNetCfg.FwPolicy2; \
             $r = $fw.Rules | Where-Object {{ $_.Name -eq '{}' }} | Select-Object -First 1; \
             if (-not $r) {{ Write-Output 'MISSING'; exit 0 }}; \
             Write-Output ('FOUND|' + $r.Enabled + '|' + $r.Direction + '|' + $r.Action + '|' + $r.Protocol + '|' + $r.LocalPorts)",
            rule_name
        );

        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
        cmd.creation_flags(CREATE_NO_WINDOW);

        match cmd.output() {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if stdout == "MISSING" || stdout.is_empty() {
                    return FirewallStatus::Missing;
                }
                if let Some(rest) = stdout.strip_prefix("FOUND|") {
                    let parts: Vec<&str> = rest.split('|').collect();
                    if parts.len() >= 5 {
                        let enabled = parts[0].eq_ignore_ascii_case("True");
                        let inbound = parts[1].trim() == "1";
                        let allow = parts[2].trim() == "1";
                        let proto_ok = parts[3].trim() == expected_proto.to_string();
                        let ports = parts[4].trim();

                        if !enabled || !inbound || !allow || !proto_ok {
                            return FirewallStatus::Disabled;
                        }
                        let port_str = port.to_string();
                        if ports == "*" || ports.split(',').any(|p| p.trim() == port_str) {
                            return FirewallStatus::Configured;
                        }
                        return FirewallStatus::PortMismatch {
                            configured_ports: ports.to_string(),
                        };
                    }
                }
                FirewallStatus::Unknown(stdout)
            }
            Err(e) => FirewallStatus::Unknown(e.to_string()),
        }
    }
}

/// Creates or updates both Windows Firewall rules (`PS2 OPL Server SMBv1` TCP and
/// `PS2 OPL Server UDPFS` UDP) requesting a single UAC prompt (`runas`).
/// Never disables the firewall and never enables Windows SMBv1.
pub fn configure_firewall_rules_elevated(
    smb_port: u16,
    udpfs_port: u16,
    scope: FirewallScope,
) -> Result<(), String> {
    #[cfg(not(windows))]
    {
        let _ = (smb_port, udpfs_port, scope);
        return Err("Solo disponible en Windows".to_string());
    }

    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

        let remote_ip = scope.netsh_remoteip();
        let cmd_args = format!(
            "/c netsh advfirewall firewall delete rule name=\"{smb_name}\" >nul 2>&1 & \
             netsh advfirewall firewall add rule name=\"{smb_name}\" dir=in action=allow protocol=TCP \
             localport={smb_port} profile=private remoteip={remote} \
             description=\"Permite conexiones SMBv1 de Open PS2 Loader desde la red local.\" & \
             netsh advfirewall firewall delete rule name=\"{udp_name}\" >nul 2>&1 & \
             netsh advfirewall firewall add rule name=\"{udp_name}\" dir=in action=allow protocol=UDP \
             localport={udp_port} profile=private remoteip={remote} \
             description=\"Permite conexiones UDPFS de alta velocidad para PlayStation 2 desde la red local.\"",
            smb_name = FIREWALL_RULE_NAME,
            udp_name = FIREWALL_UDPFS_RULE_NAME,
            smb_port = smb_port,
            udp_port = udpfs_port,
            remote = remote_ip
        );

        let verb = to_wide_null("runas");
        let file = to_wide_null("cmd.exe");
        let params = to_wide_null(&cmd_args);

        let res = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                params.as_ptr(),
                std::ptr::null(),
                SW_HIDE,
            )
        };

        if (res as isize) <= 32 {
            return Err(
                "No se completó la autorización UAC para configurar el Firewall de Windows."
                    .to_string(),
            );
        }
        Ok(())
    }
}

pub fn configure_firewall_rule_elevated(port: u16, scope: FirewallScope) -> Result<(), String> {
    configure_firewall_rules_elevated(port, crate::settings::DEFAULT_UDPFS_PORT, scope)
}

/// Escapes a string for safe inclusion inside a PowerShell single-quoted literal `'...'`.
fn escape_ps_single_quoted(s: &str) -> Result<String, String> {
    if s.trim().is_empty() {
        return Err("El nombre del adaptador Ethernet no puede estar vacío.".to_string());
    }
    if s.chars().any(|c| c.is_control()) {
        return Err("Nombre de adaptador Ethernet inválido.".to_string());
    }
    Ok(s.replace('\'', "''"))
}

/// Encodes a PowerShell script as UTF-16LE Base64 for `powershell.exe -EncodedCommand`.
/// Avoids all `cmd.exe` quoting issues and natively supports accented adapter names
/// (e.g. `Conexión de área local`).
pub fn encode_powershell_utf16le_base64(script: &str) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bytes = Vec::with_capacity(script.len() * 2);
    for unit in script.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i];
        let b1 = if i + 1 < bytes.len() { bytes[i + 1] } else { 0 };
        let b2 = if i + 2 < bytes.len() { bytes[i + 2] } else { 0 };
        let n = ((b0 as u32) << 16) | ((b1 as u32) << 8) | (b2 as u32);
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        if i + 1 < bytes.len() {
            out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < bytes.len() {
            out.push(TABLE[(n & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

/// Builds the elevated PowerShell script for 1-click Direct Ethernet PC <-> PS2 setup:
/// 1. Assigns static IPv4 192.168.0.2 / 255.255.255.0 (no gateway) on the selected Ethernet adapter.
/// 2. Switches its active NetConnectionProfile to Private if link is currently up.
/// 3. Creates/updates normal Private LAN firewall rules AND strictly-scoped direct-cable rules
///    (`localip=192.168.0.2`, `remoteip=192.168.0.0/24` or specific PS2 IP, `profile=private,public`)
///    so Windows "Unidentified Network (Public)" never blocks the PS2, while keeping Wi-Fi safe.
pub fn build_direct_ethernet_ps_script(
    interface_alias: &str,
    smb_port: u16,
    udpfs_port: u16,
    allowed_ps2_ip: Option<Ipv4Addr>,
) -> Result<String, String> {
    let safe_alias = escape_ps_single_quoted(interface_alias)?;
    let direct_remote = allowed_ps2_ip
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| crate::network::DIRECT_PS2_SUBNET.to_string());
    let lan_remote = allowed_ps2_ip
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| "localsubnet".to_string());
    let local_ip = crate::network::DIRECT_PS2_PC_IP;
    let mask = crate::network::DIRECT_PS2_MASK;

    Ok(format!(
        "$ifName = '{safe_alias}'\n\
         & netsh interface ipv4 set address name=\"$ifName\" source=static address={local_ip} mask={mask} gateway=none store=persistent | Out-Null\n\
         $prof = Get-NetConnectionProfile -InterfaceAlias $ifName -ErrorAction SilentlyContinue | Select-Object -First 1\n\
         if ($prof -and $prof.NetworkCategory -ne 'Private') {{\n\
             Set-NetConnectionProfile -InterfaceIndex $prof.InterfaceIndex -NetworkCategory Private -ErrorAction SilentlyContinue | Out-Null\n\
         }}\n\
         & netsh advfirewall firewall delete rule name='{smb_name}' | Out-Null\n\
         & netsh advfirewall firewall add rule name='{smb_name}' dir=in action=allow protocol=TCP localport={smb_port} profile=private remoteip={lan_remote} description='Permite conexiones SMBv1 de Open PS2 Loader desde la red local.' | Out-Null\n\
         & netsh advfirewall firewall delete rule name='{udp_name}' | Out-Null\n\
         & netsh advfirewall firewall add rule name='{udp_name}' dir=in action=allow protocol=UDP localport={udpfs_port} profile=private remoteip={lan_remote} description='Permite conexiones UDPFS de alta velocidad para PlayStation 2 desde la red local.' | Out-Null\n\
         & netsh advfirewall firewall delete rule name='{direct_smb}' | Out-Null\n\
         & netsh advfirewall firewall add rule name='{direct_smb}' dir=in action=allow protocol=TCP localport={smb_port} profile=private,public localip={local_ip} remoteip={direct_remote} description='Cable directo PS2 SMBv1 (restringido a 192.168.0.2 y subred LAN).' | Out-Null\n\
         & netsh advfirewall firewall delete rule name='{direct_udp}' | Out-Null\n\
         & netsh advfirewall firewall add rule name='{direct_udp}' dir=in action=allow protocol=UDP localport={udpfs_port} profile=private,public localip={local_ip} remoteip={direct_remote} description='Cable directo PS2 UDPFS (restringido a 192.168.0.2 y subred LAN).' | Out-Null\n",
        smb_name = FIREWALL_RULE_NAME,
        udp_name = FIREWALL_UDPFS_RULE_NAME,
        direct_smb = FIREWALL_DIRECT_SMB_RULE_NAME,
        direct_udp = FIREWALL_DIRECT_UDPFS_RULE_NAME,
    ))
}

/// Builds the elevated PowerShell script to restore an Ethernet adapter back to DHCP
/// and clean up the direct-cable firewall rules.
pub fn build_restore_dhcp_ps_script(interface_alias: &str) -> Result<String, String> {
    let safe_alias = escape_ps_single_quoted(interface_alias)?;
    Ok(format!(
        "$ifName = '{safe_alias}'\n\
         & netsh interface ipv4 set address name=\"$ifName\" source=dhcp | Out-Null\n\
         & netsh interface ipv4 set dnsservers name=\"$ifName\" source=dhcp | Out-Null\n\
         & netsh advfirewall firewall delete rule name='{direct_smb}' | Out-Null\n\
         & netsh advfirewall firewall delete rule name='{direct_udp}' | Out-Null\n",
        direct_smb = FIREWALL_DIRECT_SMB_RULE_NAME,
        direct_udp = FIREWALL_DIRECT_UDPFS_RULE_NAME,
    ))
}

#[cfg(windows)]
fn run_elevated_powershell(script: &str, cancel_err: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    let encoded = encode_powershell_utf16le_base64(script);
    let params = format!(
        "-NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -EncodedCommand {}",
        encoded
    );

    let verb = to_wide_null("runas");
    let file = to_wide_null("powershell.exe");
    let params_w = to_wide_null(&params);

    let res = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params_w.as_ptr(),
            std::ptr::null(),
            SW_HIDE,
        )
    };

    if (res as isize) <= 32 {
        return Err(cancel_err.to_string());
    }
    Ok(())
}

/// Configures the chosen physical Ethernet adapter for direct PC <-> PS2 cable
/// (`192.168.0.2/24`, no gateway) and adds strictly-scoped Firewall rules in ONE UAC prompt.
/// Always opt-in: never called automatically without explicit user action.
pub fn configure_direct_ethernet_elevated(
    interface_alias: &str,
    smb_port: u16,
    udpfs_port: u16,
    allowed_ps2_ip: Option<Ipv4Addr>,
) -> Result<(), String> {
    let script = build_direct_ethernet_ps_script(
        interface_alias,
        smb_port,
        udpfs_port,
        allowed_ps2_ip,
    )?;

    #[cfg(not(windows))]
    {
        let _ = script;
        return Err("Solo disponible en Windows".to_string());
    }

    #[cfg(windows)]
    {
        run_elevated_powershell(
            &script,
            "No se completó la autorización UAC para configurar el cable directo Ethernet.",
        )
    }
}

/// Restores the chosen Ethernet adapter back to automatic DHCP and removes direct-cable
/// firewall rules in ONE UAC prompt.
pub fn restore_ethernet_dhcp_elevated(interface_alias: &str) -> Result<(), String> {
    let script = build_restore_dhcp_ps_script(interface_alias)?;

    #[cfg(not(windows))]
    {
        let _ = script;
        return Err("Solo disponible en Windows".to_string());
    }

    #[cfg(windows)]
    {
        run_elevated_powershell(
            &script,
            "No se completó la autorización UAC para restaurar DHCP en el adaptador Ethernet.",
        )
    }
}

/// Checks if TCP `port` is occupied by another process (reporting PID and executable name),
/// blocked by Windows excluded port ranges, or available.
pub fn check_port_availability(bind_ip: Ipv4Addr, port: u16, server_is_running: bool) -> PortStatus {
    let my_pid = std::process::id();

    if let Some((pid, name)) = find_tcp_listener_pid(port) {
        if pid == my_pid && server_is_running {
            return PortStatus::Available;
        }
        return PortStatus::InUseByProcess {
            pid,
            process_name: name,
        };
    }

    if server_is_running {
        return PortStatus::Available;
    }

    // Attempt a quick real bind probe to detect Windows excluded port ranges (WSAEACCES = 10013)
    match TcpListener::bind((IpAddr::V4(bind_ip), port)) {
        Ok(listener) => {
            drop(listener);
            PortStatus::Available
        }
        Err(e) => match e.raw_os_error() {
            Some(10013) => PortStatus::WindowsExcludedOrBlocked,
            Some(10048) => PortStatus::InUseByProcess {
                pid: 0,
                process_name: "Otro proceso del sistema".to_string(),
            },
            _ => PortStatus::Error(e.to_string()),
        },
    }
}

#[cfg(windows)]
pub fn find_tcp_listener_pid(target_port: u16) -> Option<(u32, String)> {
    use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
    };
    use windows_sys::Win32::Networking::WinSock::AF_INET;

    let mut size: u32 = 0;
    unsafe {
        let ret = GetExtendedTcpTable(
            std::ptr::null_mut(),
            &mut size,
            0,
            AF_INET as u32,
            TCP_TABLE_OWNER_PID_LISTENER,
            0,
        );
        if ret != ERROR_INSUFFICIENT_BUFFER && ret != NO_ERROR {
            return None;
        }
        if size == 0 {
            return None;
        }

        let mut buf = vec![0u8; size as usize];
        let ret = GetExtendedTcpTable(
            buf.as_mut_ptr() as *mut _,
            &mut size,
            0,
            AF_INET as u32,
            TCP_TABLE_OWNER_PID_LISTENER,
            0,
        );
        if ret != NO_ERROR {
            return None;
        }

        let table = &*(buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID);
        let count = table.dwNumEntries as usize;
        let rows = std::slice::from_raw_parts(table.table.as_ptr(), count);

        for row in rows {
            let local_port = u16::from_be(row.dwLocalPort as u16);
            if local_port == target_port {
                let pid = row.dwOwningPid;
                let name = resolve_process_name(pid)
                    .unwrap_or_else(|| format!("Proceso PID {}", pid));
                return Some((pid, name));
            }
        }
    }
    None
}

#[cfg(not(windows))]
pub fn find_tcp_listener_pid(_target_port: u16) -> Option<(u32, String)> {
    None
}

#[cfg(windows)]
fn resolve_process_name(pid: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    if pid == 0 || pid == 4 {
        return Some("System (Windows)".to_string());
    }

    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        if ok == 0 || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        let exe = std::path::Path::new(&full)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or(full);
        Some(exe)
    }
}

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_powershell_utf16le_base64_encoding() {
        // "hi" in UTF-16LE is [0x68, 0x00, 0x69, 0x00] -> Base64 "aABpAA=="
        assert_eq!(encode_powershell_utf16le_base64("hi"), "aABpAA==");
        // "A" in UTF-16LE is [0x41, 0x00] -> Base64 "QQA="
        assert_eq!(encode_powershell_utf16le_base64("A"), "QQA=");
    }

    #[test]
    fn test_direct_ethernet_script_generation_and_escaping() {
        let script = build_direct_ethernet_ps_script(
            "Conexión de área local",
            1024,
            62966,
            None,
        )
        .unwrap();
        assert!(script.contains("$ifName = 'Conexión de área local'"));
        assert!(script.contains("address=192.168.0.2 mask=255.255.255.0 gateway=none"));
        assert!(script.contains("profile=private,public localip=192.168.0.2 remoteip=192.168.0.0/24"));
        assert!(script.contains(FIREWALL_DIRECT_UDPFS_RULE_NAME));
        assert!(script.contains(FIREWALL_DIRECT_SMB_RULE_NAME));
        assert!(script.contains("Set-NetConnectionProfile"));

        // Single quotes are safely doubled inside PowerShell literals
        let quoted = build_direct_ethernet_ps_script("Tom's Eth", 1024, 62966, Some(Ipv4Addr::new(192, 168, 0, 10))).unwrap();
        assert!(quoted.contains("$ifName = 'Tom''s Eth'"));
        assert!(quoted.contains("remoteip=192.168.0.10"));

        // Control chars and empty names are rejected
        assert!(build_direct_ethernet_ps_script("", 1024, 62966, None).is_err());
        assert!(build_direct_ethernet_ps_script("Eth\nwhoami", 1024, 62966, None).is_err());
    }

    #[test]
    fn test_restore_dhcp_script_generation() {
        let script = build_restore_dhcp_ps_script("Ethernet").unwrap();
        assert!(script.contains("source=dhcp"));
        assert!(script.contains("dnsservers"));
        assert!(script.contains(FIREWALL_DIRECT_UDPFS_RULE_NAME));
        assert!(script.contains(FIREWALL_DIRECT_SMB_RULE_NAME));
    }
}
