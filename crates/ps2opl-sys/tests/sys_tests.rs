use std::fs;
use std::net::{Ipv4Addr, TcpListener};
use std::time::{SystemTime, UNIX_EPOCH};

use ps2opl_sys::diagnostics::{run_diagnostics, CheckState};
use ps2opl_sys::firewall::{check_port_availability, PortStatus};
use ps2opl_sys::fs_manager::{ensure_opl_structure, scan_library, DiskStatus};
use ps2opl_sys::logging::{LogCategory, LogManager};
use ps2opl_sys::network::{list_lan_adapters, AdapterKind, NetworkAdapter};
use ps2opl_sys::settings::AppSettings;

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let p = std::env::temp_dir().join(format!("ps2opl_sys_{}_{}", tag, nanos));
    fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn test_opl_folder_structure_and_library_scan() {
    let root = temp_dir("lib");
    let created = ensure_opl_structure(&root).unwrap();
    assert_eq!(created.len(), 5);
    assert!(root.join("DVD").is_dir());
    assert!(root.join("CD").is_dir());
    assert!(root.join("VMC").is_dir());
    assert!(root.join("CFG").is_dir());
    assert!(root.join("ART").is_dir());

    // Place sample DVD, CD, VMC, CFG
    fs::write(root.join("DVD").join("Game1.iso"), vec![0u8; 2048]).unwrap();
    fs::write(root.join("DVD").join("Game2.zso"), vec![0u8; 1024]).unwrap();
    fs::write(root.join("CD").join("CdGame.iso"), vec![0u8; 512]).unwrap();
    fs::write(root.join("VMC").join("generic_0.bin"), vec![0u8; 4096]).unwrap();
    fs::write(root.join("CFG").join("SLUS_200.62.cfg"), b"CfgVersion=8\n").unwrap();

    // Ensure re-running structure creation never touches existing files
    let created2 = ensure_opl_structure(&root).unwrap();
    assert!(created2.is_empty());

    let snap = scan_library(&root, None);
    assert!(matches!(snap.disk_status, DiskStatus::Ready { .. }));
    assert_eq!(snap.dvd_count, 2);
    assert_eq!(snap.cd_count, 1);
    assert_eq!(snap.total_games, 3);
    assert_eq!(snap.vmc_count, 1);
    assert_eq!(snap.cfg_count, 1);
    assert_eq!(snap.games_bytes, 2048 + 1024 + 512);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_port_conflict_detection_identifies_live_listener() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();

    // Passing server_is_running = false forces conflict reporting even for our own PID
    let status = check_port_availability(Ipv4Addr::LOCALHOST, port, false);
    match status {
        PortStatus::InUseByProcess { pid, process_name } => {
            assert_eq!(pid, std::process::id());
            assert!(!process_name.is_empty());
        }
        other => panic!("Expected InUseByProcess for bound port, got {:?}", other),
    }
    drop(listener);
}

#[test]
fn test_log_manager_persists_to_disk_and_forwards_to_ui() {
    let dir = temp_dir("logs");
    let mgr = LogManager::start(&dir);
    mgr.logger.info(LogCategory::System, "PS2 OPL Server iniciado.");
    mgr.logger.success(LogCategory::Network, "Adaptador Ethernet detectado.");

    let e1 = mgr.ui_rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
    let e2 = mgr.ui_rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
    assert!(e1.format_console_line().contains("[SYSTEM] PS2 OPL Server iniciado."));
    assert!(e2.format_console_line().contains("[NETWORK] Adaptador Ethernet detectado."));

    let file_text = fs::read_to_string(&mgr.log_file_path).unwrap();
    assert!(file_text.contains("PS2 OPL Server iniciado."));
    assert!(file_text.contains("Adaptador Ethernet detectado."));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_diagnostics_11_checks_and_no_fake_ps2_connection() {
    let root = temp_dir("diag");
    ensure_opl_structure(&root).unwrap();
    fs::write(root.join("DVD").join("Sample.iso"), vec![1u8; 1024]).unwrap();

    let settings = AppSettings {
        games_root: root.clone(),
        smb_port: 18999,
        ..AppSettings::default()
    };

    let fake_adapter = NetworkAdapter {
        id: "eth-test".to_string(),
        friendly_name: "Ethernet".to_string(),
        description: "Realtek PCIe".to_string(),
        kind: AdapterKind::Ethernet,
        ipv4: Ipv4Addr::new(192, 168, 0, 2),
        subnet_mask: Ipv4Addr::new(255, 255, 255, 0),
        gateway: Some(Ipv4Addr::new(192, 168, 0, 1)),
        is_up: true,
        link_speed_bps: Some(1_000_000_000),
        is_virtual: false,
    };

    let report = run_diagnostics(&settings, Some(&fake_adapter), false, None);
    assert_eq!(report.items.len(), 11);
    // Last check MUST be Waiting (never claim PS2 connected without an actual SMB session!)
    assert_eq!(report.items[10].state, CheckState::Waiting);

    // Also verify real Windows adapter enumeration runs cleanly without panicking
    let _adapters = list_lan_adapters();

    let _ = fs::remove_dir_all(&root);
}
