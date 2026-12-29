/// Snapshot of Windows physical Ethernet & direct-cable Firewall state for Plug & Play PS2 setup.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct WinNetInfo {
    pub ethernet_name: Option<String>,
    pub ethernet_status: String,
    pub has_192_168_0_2: bool,
    pub direct_fw_ready: bool,
    pub net_category: Option<String>,
}

#[cfg(windows)]
pub fn inspect_windows_network(smb_port: u16, udpfs_port: u16) -> WinNetInfo {
    let eths = ps2opl_sys::network::list_physical_ethernet_adapters();
    let Some(eth) = eths.first() else {
        return WinNetInfo {
            ethernet_name: None,
            ethernet_status: String::new(),
            has_192_168_0_2: false,
            direct_fw_ready: false,
            net_category: None,
        };
    };

    let direct_fw_ready =
        ps2opl_sys::firewall::check_direct_cable_firewall_rules(smb_port, udpfs_port, true, true)
            .is_ok();
    let net_category = if eth.is_up {
        ps2opl_sys::network::query_adapter_network_category(&eth.friendly_name)
    } else {
        None
    };

    WinNetInfo {
        ethernet_name: Some(eth.friendly_name.clone()),
        ethernet_status: eth.status_summary(),
        has_192_168_0_2: eth.has_direct_ps2_ip(),
        direct_fw_ready,
        net_category,
    }
}

#[cfg(not(windows))]
pub fn inspect_windows_network(_smb_port: u16, _udpfs_port: u16) -> WinNetInfo {
    WinNetInfo {
        ethernet_name: None,
        ethernet_status: String::new(),
        has_192_168_0_2: false,
        direct_fw_ready: false,
        net_category: None,
    }
}

#[cfg(windows)]
pub fn setup_windows_direct_ethernet(
    iface_name: &str,
    smb_port: u16,
    udpfs_port: u16,
) -> Result<(), String> {
    ps2opl_sys::firewall::configure_direct_ethernet_elevated(iface_name, smb_port, udpfs_port, None)
}

#[cfg(not(windows))]
#[allow(dead_code)]
pub fn setup_windows_direct_ethernet(
    _iface_name: &str,
    _smb_port: u16,
    _udpfs_port: u16,
) -> Result<(), String> {
    Err("Solo disponible en Windows".to_string())
}
