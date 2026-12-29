use std::net::Ipv4Addr;

pub const DIRECT_PS2_PC_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 0, 2);
pub const DIRECT_PS2_MASK: Ipv4Addr = Ipv4Addr::new(255, 255, 255, 0);
pub const DIRECT_PS2_SUBNET: &str = "192.168.0.0/24";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhysicalEthernetAdapter {
    pub id: String,
    pub friendly_name: String,
    pub description: String,
    pub current_ipv4: Option<Ipv4Addr>,
    pub subnet_mask: Option<Ipv4Addr>,
    pub gateway: Option<Ipv4Addr>,
    pub is_up: bool,
    pub dhcp_enabled: bool,
}

impl PhysicalEthernetAdapter {
    /// True when configured for direct PC <-> PS2 cable (192.168.0.2/24 without gateway).
    pub fn has_direct_ps2_ip(&self) -> bool {
        self.current_ipv4 == Some(DIRECT_PS2_PC_IP)
            && self.subnet_mask == Some(DIRECT_PS2_MASK)
            && self.gateway.is_none()
    }

    pub fn is_apipa(&self) -> bool {
        matches!(self.current_ipv4, Some(ip) if ip.octets()[0] == 169 && ip.octets()[1] == 254)
    }

    pub fn status_summary(&self) -> String {
        if self.has_direct_ps2_ip() {
            if self.is_up {
                "192.168.0.2/24 · Conectado (Listo para PS2)".to_string()
            } else {
                "192.168.0.2/24 · Sin enlace (PS2 apagada, listo)".to_string()
            }
        } else if self.is_apipa() {
            let ip = self.current_ipv4.unwrap();
            format!("{} (APIPA / DHCP sin router)", ip)
        } else if let Some(ip) = self.current_ipv4 {
            let mode = if self.dhcp_enabled { "DHCP" } else { "Estática" };
            if self.is_up {
                format!("{} ({} · Conectado)", ip, mode)
            } else {
                format!("{} ({} · Sin enlace)", ip, mode)
            }
        } else if self.dhcp_enabled {
            "Sin IP (DHCP · cable sin enlace)".to_string()
        } else {
            "Sin IP asignada".to_string()
        }
    }

    pub fn display_label(&self) -> String {
        format!("{} — {}", self.friendly_name, self.status_summary())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdapterKind {
    Ethernet,
    Wifi,
    Other,
}

impl AdapterKind {
    pub fn label(&self) -> &'static str {
        match self {
            AdapterKind::Ethernet => "Ethernet",
            AdapterKind::Wifi => "Wi-Fi",
            AdapterKind::Other => "Red",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkAdapter {
    pub id: String,
    pub friendly_name: String,
    pub description: String,
    pub kind: AdapterKind,
    pub ipv4: Ipv4Addr,
    pub subnet_mask: Ipv4Addr,
    pub gateway: Option<Ipv4Addr>,
    pub is_up: bool,
    pub link_speed_bps: Option<u64>,
    pub is_virtual: bool,
}

impl NetworkAdapter {
    pub fn speed_label(&self) -> String {
        match self.link_speed_bps {
            Some(bps) if bps >= 1_000_000_000 => {
                format!("{:.1} Gbps", bps as f64 / 1_000_000_000.0)
            }
            Some(bps) if bps >= 1_000_000 => format!("{} Mbps", bps / 1_000_000),
            Some(bps) if bps > 0 => format!("{} kbps", bps / 1_000),
            _ => "Desconocida".to_string(),
        }
    }

    pub fn display_title(&self) -> String {
        if self.is_up {
            format!(
                "{} ({}) - {}",
                self.friendly_name,
                self.kind.label(),
                self.ipv4
            )
        } else {
            format!(
                "{} ({}) - {} [Sin enlace / PS2 apagada]",
                self.friendly_name,
                self.kind.label(),
                self.ipv4
            )
        }
    }
}

const VIRTUAL_KEYWORDS: &[&str] = &[
    "virtualbox",
    "vbox",
    "vmware",
    "vmnet",
    "hyper-v",
    "vethernet",
    "wsl",
    "loopback",
    "tailscale",
    "wireguard",
    "zerotier",
    "hamachi",
    "tap-windows",
    "wintun",
    "openvpn",
    "nordlynx",
    "protonvpn",
    "radmin",
    "bluetooth",
    "npcap",
    "docker",
    "default switch",
    "host-only",
];

pub fn is_invalid_lan_ip(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    // 127.x.x.x loopback
    if ip.is_loopback() || ip.is_unspecified() {
        return true;
    }
    // 169.254.x.x APIPA
    if o[0] == 169 && o[1] == 254 {
        return true;
    }
    // 192.168.56.x default VirtualBox Host-Only subnet
    if o[0] == 192 && o[1] == 168 && o[2] == 56 {
        return true;
    }
    false
}

pub fn looks_virtual_name(friendly: &str, description: &str) -> bool {
    let combined = format!("{} {}", friendly, description).to_ascii_lowercase();
    VIRTUAL_KEYWORDS.iter().any(|kw| combined.contains(kw))
}

pub fn prefix_len_to_mask(prefix: u8) -> Ipv4Addr {
    if prefix == 0 {
        Ipv4Addr::new(0, 0, 0, 0)
    } else if prefix >= 32 {
        Ipv4Addr::new(255, 255, 255, 255)
    } else {
        let bits: u32 = !0u32 << (32 - prefix);
        Ipv4Addr::from(bits)
    }
}

/// Priority selection:
/// 1. Explicit user-preferred adapter (valid LAN IPv4 — even if Ethernet link is currently waiting for PS2 power-on)
/// 2. Connected physical Ethernet with gateway
/// 3. Connected physical Ethernet with private LAN IP (direct PC-to-PS2 Ethernet cable without gateway)
/// 4. Connected physical Wi-Fi with gateway
/// 5. Other connected non-virtual adapter with gateway or private LAN IP
/// 6. Configured physical Ethernet with private LAN IP (currently disconnected)
pub fn select_best_adapter<'a>(
    adapters: &'a [NetworkAdapter],
    preferred_id: Option<&str>,
) -> Option<&'a NetworkAdapter> {
    if let Some(pref) = preferred_id {
        if let Some(found) = adapters
            .iter()
            .find(|a| a.id == pref && !a.is_virtual && !is_invalid_lan_ip(a.ipv4))
        {
            return Some(found);
        }
    }

    let up_valid: Vec<&NetworkAdapter> = adapters
        .iter()
        .filter(|a| a.is_up && !a.is_virtual && !is_invalid_lan_ip(a.ipv4))
        .collect();

    // Priority 1: Connected Ethernet with gateway
    if let Some(a) = up_valid
        .iter()
        .copied()
        .find(|a| a.kind == AdapterKind::Ethernet && a.gateway.is_some())
    {
        return Some(a);
    }
    // Priority 2: Connected physical Ethernet with private LAN IP (direct PC-to-PS2 cable, no gateway)
    if let Some(a) = up_valid
        .iter()
        .copied()
        .find(|a| a.kind == AdapterKind::Ethernet && a.ipv4.is_private())
    {
        return Some(a);
    }
    // Priority 3: Connected Wi-Fi with gateway
    if let Some(a) = up_valid
        .iter()
        .copied()
        .find(|a| a.kind == AdapterKind::Wifi && a.gateway.is_some())
    {
        return Some(a);
    }
    // Priority 4: Other valid connected interface with gateway
    if let Some(a) = up_valid.iter().copied().find(|a| a.gateway.is_some()) {
        return Some(a);
    }
    // Priority 5: Any connected non-virtual interface with private IP
    if let Some(a) = up_valid.into_iter().find(|a| a.ipv4.is_private()) {
        return Some(a);
    }
    // Priority 6: Static physical Ethernet waiting for PS2 power-on
    adapters.iter().find(|a| {
        !a.is_virtual
            && a.kind == AdapterKind::Ethernet
            && !is_invalid_lan_ip(a.ipv4)
            && a.ipv4.is_private()
    })
}

/// Returns adapters suitable to show in the user interface selector:
/// - Connected physical adapters with valid LAN IPv4
/// - Physical Ethernet adapters with a configured private LAN IPv4 even if currently
///   disconnected (common when PS2 is wired directly to the PC and powered off).
pub fn list_lan_adapters() -> Vec<NetworkAdapter> {
    let mut all = enumerate_adapters_os();
    all.retain(|a| {
        if a.is_virtual || is_invalid_lan_ip(a.ipv4) {
            return false;
        }
        a.is_up || (a.kind == AdapterKind::Ethernet && a.ipv4.is_private())
    });
    all.sort_by_key(|a| {
        let up_rank = if a.is_up { 0 } else { 1 };
        let kind_rank = match a.kind {
            AdapterKind::Ethernet => 0,
            AdapterKind::Wifi => 1,
            AdapterKind::Other => 2,
        };
        let gw_rank = if a.gateway.is_some() { 0 } else { 1 };
        (kind_rank, up_rank, gw_rank, a.friendly_name.clone())
    });
    all
}

#[cfg(windows)]
fn enumerate_adapters_os() -> Vec<NetworkAdapter> {
    use std::ffi::CStr;
    use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_INCLUDE_PREFIX,
        IP_ADAPTER_ADDRESSES_LH,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    const IF_TYPE_ETHERNET_CSMACD: u32 = 6;
    const IF_TYPE_IEEE80211: u32 = 71;

    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_INCLUDE_PREFIX;
    let mut size: u32 = 16 * 1024;
    let mut buf: Vec<u8> = vec![0u8; size as usize];

    unsafe {
        let mut ret = GetAdaptersAddresses(
            AF_INET as u32,
            flags,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
            &mut size,
        );
        if ret == ERROR_BUFFER_OVERFLOW {
            buf.resize(size as usize, 0);
            ret = GetAdaptersAddresses(
                AF_INET as u32,
                flags,
                std::ptr::null_mut(),
                buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
                &mut size,
            );
        }
        if ret != NO_ERROR {
            return Vec::new();
        }

        let mut results = Vec::new();
        let mut cur = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !cur.is_null() {
            let a = &*cur;
            let is_up = a.OperStatus == IfOperStatusUp;

            let id = if !a.AdapterName.is_null() {
                CStr::from_ptr(a.AdapterName as *const i8)
                    .to_string_lossy()
                    .into_owned()
            } else {
                String::new()
            };
            let friendly_name = wide_ptr_to_string(a.FriendlyName);
            let description = wide_ptr_to_string(a.Description);

            let kind = match a.IfType {
                IF_TYPE_ETHERNET_CSMACD => AdapterKind::Ethernet,
                IF_TYPE_IEEE80211 => AdapterKind::Wifi,
                _ => AdapterKind::Other,
            };

            let link_speed_bps = if a.TransmitLinkSpeed > 0 && a.TransmitLinkSpeed != u64::MAX {
                Some(a.TransmitLinkSpeed)
            } else if a.ReceiveLinkSpeed > 0 && a.ReceiveLinkSpeed != u64::MAX {
                Some(a.ReceiveLinkSpeed)
            } else {
                None
            };

            // First IPv4 gateway if any
            let mut gateway: Option<Ipv4Addr> = None;
            let mut gw = a.FirstGatewayAddress;
            while !gw.is_null() {
                let g = &*gw;
                if !g.Address.lpSockaddr.is_null()
                    && (*g.Address.lpSockaddr).sa_family == AF_INET
                {
                    let sin = &*(g.Address.lpSockaddr as *const SOCKADDR_IN);
                    let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.S_un.S_addr));
                    if !ip.is_unspecified() {
                        gateway = Some(ip);
                        break;
                    }
                }
                gw = g.Next;
            }

            let is_virtual = looks_virtual_name(&friendly_name, &description);

            // Unicast IPv4 addresses
            let mut uni = a.FirstUnicastAddress;
            while !uni.is_null() {
                let u = &*uni;
                if !u.Address.lpSockaddr.is_null()
                    && (*u.Address.lpSockaddr).sa_family == AF_INET
                {
                    let sin = &*(u.Address.lpSockaddr as *const SOCKADDR_IN);
                    let ipv4 = Ipv4Addr::from(u32::from_be(sin.sin_addr.S_un.S_addr));
                    let subnet_mask = prefix_len_to_mask(u.OnLinkPrefixLength);

                    results.push(NetworkAdapter {
                        id: id.clone(),
                        friendly_name: friendly_name.clone(),
                        description: description.clone(),
                        kind,
                        ipv4,
                        subnet_mask,
                        gateway,
                        is_up,
                        link_speed_bps,
                        is_virtual: is_virtual || is_invalid_lan_ip(ipv4),
                    });
                }
                uni = u.Next;
            }

            cur = a.Next;
        }
        results
    }
}

#[cfg(not(windows))]
fn enumerate_adapters_os() -> Vec<NetworkAdapter> {
    Vec::new()
}

/// Lists ALL physical (non-virtual) Ethernet adapters on Windows, INCLUDING adapters
/// that currently have DHCP without an IP, APIPA (169.254.x.x), or disconnected media.
/// Used by the 1-click "Cable Ethernet Directo PC <-> PS2" assistant.
pub fn list_physical_ethernet_adapters() -> Vec<PhysicalEthernetAdapter> {
    let mut list = enumerate_physical_ethernet_os();
    list.sort_by_key(|a| {
        let ps2_rank = if a.has_direct_ps2_ip() { 0 } else { 1 };
        let up_rank = if a.is_up { 0 } else { 1 };
        (ps2_rank, up_rank, a.friendly_name.clone())
    });
    list
}

#[cfg(windows)]
fn enumerate_physical_ethernet_os() -> Vec<PhysicalEthernetAdapter> {
    use std::ffi::CStr;
    use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_INCLUDE_PREFIX,
        IP_ADAPTER_ADDRESSES_LH, IP_ADAPTER_DHCP_ENABLED,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    const IF_TYPE_ETHERNET_CSMACD: u32 = 6;

    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_INCLUDE_PREFIX;
    let mut size: u32 = 16 * 1024;
    let mut buf: Vec<u8> = vec![0u8; size as usize];

    unsafe {
        let mut ret = GetAdaptersAddresses(
            AF_INET as u32,
            flags,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
            &mut size,
        );
        if ret == ERROR_BUFFER_OVERFLOW {
            buf.resize(size as usize, 0);
            ret = GetAdaptersAddresses(
                AF_INET as u32,
                flags,
                std::ptr::null_mut(),
                buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
                &mut size,
            );
        }
        if ret != NO_ERROR {
            return Vec::new();
        }

        let mut results = Vec::new();
        let mut cur = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !cur.is_null() {
            let a = &*cur;
            if a.IfType == IF_TYPE_ETHERNET_CSMACD {
                let friendly_name = wide_ptr_to_string(a.FriendlyName);
                let description = wide_ptr_to_string(a.Description);
                if !looks_virtual_name(&friendly_name, &description) {
                    let is_up = a.OperStatus == IfOperStatusUp;
                    let dhcp_enabled = (a.Anonymous2.Flags & IP_ADAPTER_DHCP_ENABLED) != 0;
                    let id = if !a.AdapterName.is_null() {
                        CStr::from_ptr(a.AdapterName as *const i8)
                            .to_string_lossy()
                            .into_owned()
                    } else {
                        String::new()
                    };

                    let mut gateway: Option<Ipv4Addr> = None;
                    let mut gw = a.FirstGatewayAddress;
                    while !gw.is_null() {
                        let g = &*gw;
                        if !g.Address.lpSockaddr.is_null()
                            && (*g.Address.lpSockaddr).sa_family == AF_INET
                        {
                            let sin = &*(g.Address.lpSockaddr as *const SOCKADDR_IN);
                            let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.S_un.S_addr));
                            if !ip.is_unspecified() {
                                gateway = Some(ip);
                                break;
                            }
                        }
                        gw = g.Next;
                    }

                    let mut current_ipv4: Option<Ipv4Addr> = None;
                    let mut subnet_mask: Option<Ipv4Addr> = None;
                    let mut uni = a.FirstUnicastAddress;
                    while !uni.is_null() {
                        let u = &*uni;
                        if !u.Address.lpSockaddr.is_null()
                            && (*u.Address.lpSockaddr).sa_family == AF_INET
                        {
                            let sin = &*(u.Address.lpSockaddr as *const SOCKADDR_IN);
                            let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.S_un.S_addr));
                            if !ip.is_unspecified() && !ip.is_loopback() {
                                current_ipv4 = Some(ip);
                                subnet_mask = Some(prefix_len_to_mask(u.OnLinkPrefixLength));
                                break;
                            }
                        }
                        uni = u.Next;
                    }

                    results.push(PhysicalEthernetAdapter {
                        id,
                        friendly_name,
                        description,
                        current_ipv4,
                        subnet_mask,
                        gateway,
                        is_up,
                        dhcp_enabled,
                    });
                }
            }
            cur = a.Next;
        }
        results
    }
}

#[cfg(not(windows))]
fn enumerate_physical_ethernet_os() -> Vec<PhysicalEthernetAdapter> {
    Vec::new()
}

/// Queries the active Windows Network Category (`Private`, `Public`, or `DomainAuthenticated`)
/// for a given adapter friendly name without administrator privileges.
/// Returns `None` when the adapter has no active link (e.g. PS2 is powered off).
pub fn query_adapter_network_category(friendly_name: &str) -> Option<String> {
    #[cfg(not(windows))]
    {
        let _ = friendly_name;
        None
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if friendly_name.is_empty() || friendly_name.chars().any(|c| c.is_control()) {
            return None;
        }
        let escaped = friendly_name.replace('\'', "''");
        let script = format!(
            "$p = Get-NetConnectionProfile -InterfaceAlias '{}' -ErrorAction SilentlyContinue | Select-Object -First 1; \
             if ($p) {{ Write-Output $p.NetworkCategory }}",
            escaped
        );

        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
        cmd.creation_flags(CREATE_NO_WINDOW);

        let out = cmd.output().ok()?;
        let val = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if val.is_empty() {
            None
        } else {
            Some(val)
        }
    }
}

#[cfg(windows)]
unsafe fn wide_ptr_to_string(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *ptr.add(len) != 0 {
        len += 1;
    }
    let slice = std::slice::from_raw_parts(ptr, len);
    String::from_utf16_lossy(slice)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(
        id: &str,
        name: &str,
        kind: AdapterKind,
        ip: Ipv4Addr,
        gw: Option<Ipv4Addr>,
        virt: bool,
    ) -> NetworkAdapter {
        NetworkAdapter {
            id: id.to_string(),
            friendly_name: name.to_string(),
            description: name.to_string(),
            kind,
            ipv4: ip,
            subnet_mask: Ipv4Addr::new(255, 255, 255, 0),
            gateway: gw,
            is_up: true,
            link_speed_bps: Some(1_000_000_000),
            is_virtual: virt,
        }
    }

    #[test]
    fn test_adapter_priority_and_virtual_filtering() {
        let adapters = vec![
            mk("vbox", "VirtualBox Host-Only", AdapterKind::Ethernet, Ipv4Addr::new(192, 168, 56, 1), None, true),
            mk("apipa", "Ethernet 2", AdapterKind::Ethernet, Ipv4Addr::new(169, 254, 12, 34), None, false),
            mk("wifi", "Wi-Fi", AdapterKind::Wifi, Ipv4Addr::new(192, 168, 0, 234), Some(Ipv4Addr::new(192, 168, 0, 1)), false),
            mk("eth", "Ethernet", AdapterKind::Ethernet, Ipv4Addr::new(192, 168, 0, 2), Some(Ipv4Addr::new(192, 168, 0, 1)), false),
        ];

        // Ethernet beats Wi-Fi and ignores VirtualBox/APIPA
        let best = select_best_adapter(&adapters, None).unwrap();
        assert_eq!(best.id, "eth");

        // User explicit Wi-Fi preference is respected
        let pref = select_best_adapter(&adapters, Some("wifi")).unwrap();
        assert_eq!(pref.id, "wifi");
    }

    #[test]
    fn test_direct_ethernet_without_gateway_beats_wifi_and_allows_disconnected_selection() {
        let mut eth_direct = mk(
            "eth-direct",
            "Ethernet",
            AdapterKind::Ethernet,
            Ipv4Addr::new(192, 168, 0, 2),
            None,
            false,
        );
        let wifi = mk(
            "wifi",
            "Wi-Fi 2",
            AdapterKind::Wifi,
            Ipv4Addr::new(192, 168, 0, 234),
            Some(Ipv4Addr::new(192, 168, 0, 1)),
            false,
        );

        // When PS2 is powered on (Ethernet Up, no gateway), Ethernet still beats Wi-Fi
        let list_up = [wifi.clone(), eth_direct.clone()];
        let best_up = select_best_adapter(&list_up, None).unwrap();
        assert_eq!(best_up.id, "eth-direct");

        // When PS2 is powered off (Ethernet Down), auto falls back to Wi-Fi,
        // but explicitly selecting Ethernet still returns 192.168.0.2!
        eth_direct.is_up = false;
        let list_down = [wifi, eth_direct];
        let auto_down = select_best_adapter(&list_down, None).unwrap();
        assert_eq!(auto_down.id, "wifi");
        let explicit_down = select_best_adapter(&list_down, Some("eth-direct")).unwrap();
        assert_eq!(explicit_down.id, "eth-direct");
        assert_eq!(explicit_down.ipv4, Ipv4Addr::new(192, 168, 0, 2));

        // Verify live OS enumeration on this host
        for a in list_lan_adapters() {
            println!("LIVE ADAPTER: {} (up={}, gw={:?})", a.display_title(), a.is_up, a.gateway);
        }
    }

    #[test]
    fn test_prefix_mask_conversion() {
        assert_eq!(prefix_len_to_mask(24), Ipv4Addr::new(255, 255, 255, 0));
        assert_eq!(prefix_len_to_mask(16), Ipv4Addr::new(255, 255, 0, 0));
    }

    #[test]
    fn test_physical_ethernet_status_helpers() {
        let ready = PhysicalEthernetAdapter {
            id: "1".into(),
            friendly_name: "Ethernet".into(),
            description: "Realtek PCIe GbE".into(),
            current_ipv4: Some(DIRECT_PS2_PC_IP),
            subnet_mask: Some(DIRECT_PS2_MASK),
            gateway: None,
            is_up: false,
            dhcp_enabled: false,
        };
        assert!(ready.has_direct_ps2_ip());
        assert!(!ready.is_apipa());
        assert!(ready.status_summary().contains("192.168.0.2/24"));

        let apipa = PhysicalEthernetAdapter {
            id: "2".into(),
            friendly_name: "Ethernet 2".into(),
            description: "Intel Ethernet".into(),
            current_ipv4: Some(Ipv4Addr::new(169, 254, 10, 20)),
            subnet_mask: Some(Ipv4Addr::new(255, 255, 0, 0)),
            gateway: None,
            is_up: true,
            dhcp_enabled: true,
        };
        assert!(!apipa.has_direct_ps2_ip());
        assert!(apipa.is_apipa());
        assert!(apipa.status_summary().contains("APIPA"));

        let fresh_dhcp = PhysicalEthernetAdapter {
            id: "3".into(),
            friendly_name: "Ethernet".into(),
            description: "USB LAN".into(),
            current_ipv4: None,
            subnet_mask: None,
            gateway: None,
            is_up: false,
            dhcp_enabled: true,
        };
        assert!(!fresh_dhcp.has_direct_ps2_ip());
        assert!(fresh_dhcp.status_summary().contains("DHCP"));

        // Non-destructive live physical Ethernet check on this Windows host
        for eth in list_physical_ethernet_adapters() {
            println!("LIVE PHYS ETH: {} ({})", eth.display_label(), eth.description);
        }
    }
}
