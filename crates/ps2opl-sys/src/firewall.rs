use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

pub const FIREWALL_RULE_NAME: &str = "PS2 OPL Server SMBv1";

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

/// Checks if the Windows Firewall rule `PS2 OPL Server SMBv1` exists and allows
/// inbound TCP on `port` (read-only, does NOT require administrator privileges).
pub fn check_firewall_rule(port: u16) -> FirewallStatus {
    #[cfg(not(windows))]
    {
        let _ = port;
        return FirewallStatus::Unknown("Solo disponible en Windows".to_string());
    }

    #[cfg(windows)]
    {
        // Use HNetCfg.FwPolicy2 COM object: works WITHOUT administrator privileges
        // and returns numeric constants independent of Windows UI language.
        // Direction: 1 = Inbound, Action: 1 = Allow, Protocol: 6 = TCP.
        let script = format!(
            "$fw = New-Object -ComObject HNetCfg.FwPolicy2; \
             $r = $fw.Rules | Where-Object {{ $_.Name -eq '{}' }} | Select-Object -First 1; \
             if (-not $r) {{ Write-Output 'MISSING'; exit 0 }}; \
             Write-Output ('FOUND|' + $r.Enabled + '|' + $r.Direction + '|' + $r.Action + '|' + $r.Protocol + '|' + $r.LocalPorts)",
            FIREWALL_RULE_NAME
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
                        let tcp = parts[3].trim() == "6";
                        let ports = parts[4].trim();

                        if !enabled || !inbound || !allow || !tcp {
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

/// Creates or updates the identifiable Windows Firewall rule `PS2 OPL Server SMBv1`
/// requesting UAC elevation (`runas`) ONLY for this action.
/// Never disables the firewall and never enables Windows SMBv1.
pub fn configure_firewall_rule_elevated(port: u16, scope: FirewallScope) -> Result<(), String> {
    #[cfg(not(windows))]
    {
        let _ = (port, scope);
        return Err("Solo disponible en Windows".to_string());
    }

    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

        let remote_ip = scope.netsh_remoteip();
        // Delete any old rule with the same name and create a clean inbound Private TCP Allow rule
        let cmd_args = format!(
            "/c netsh advfirewall firewall delete rule name=\"{name}\" >nul 2>&1 & \
             netsh advfirewall firewall add rule name=\"{name}\" dir=in action=allow protocol=TCP \
             localport={port} profile=private remoteip={remote} \
             description=\"Permite conexiones SMBv1 de Open PS2 Loader desde la red local.\"",
            name = FIREWALL_RULE_NAME,
            port = port,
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

        // ShellExecuteW returns > 32 on success
        if (res as isize) <= 32 {
            return Err(
                "No se completó la autorización UAC para configurar el Firewall de Windows."
                    .to_string(),
            );
        }
        Ok(())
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
