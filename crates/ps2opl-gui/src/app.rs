use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{unbounded, Receiver, Sender};
use egui::{Color32, RichText};
use ps2opl_smb::{MetricsSnapshot, SmbServerConfig, SmbServerHandle};
use ps2opl_sys::diagnostics::{run_diagnostics, DiagnosticReport};
use ps2opl_sys::firewall::{
    check_direct_cable_firewall_rules, check_firewall_rules, check_port_availability,
    configure_direct_ethernet_elevated, configure_firewall_rules_elevated,
    restore_ethernet_dhcp_elevated, FirewallScope, FirewallStatus, PortStatus,
};
use ps2opl_sys::fs_manager::{ensure_opl_structure, query_volume_info, scan_library, LibrarySnapshot};
use ps2opl_sys::logging::{LogCategory, LogEntry, LogManager};
use ps2opl_sys::network::{
    list_lan_adapters, list_physical_ethernet_adapters, query_adapter_network_category,
    select_best_adapter, NetworkAdapter, PhysicalEthernetAdapter,
};
use ps2opl_sys::opl_assistant::OplConfigView;
use ps2opl_sys::settings::{AppPaths, AppSettings, ServerMode};
use ps2opl_udpfs::{UdpfsServerConfig, UdpfsServerHandle};

use crate::{theme, views};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Dashboard,
    Diagnostics,
    OplGuide,
    Settings,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerState {
    Stopped,
    Starting,
    Listening,
    Ps2Connected(String),
    Error(String),
}

pub enum BgResult {
    Adapters {
        lan: Vec<NetworkAdapter>,
        physical_ethernets: Vec<PhysicalEthernetAdapter>,
        eth_net_category: Option<String>,
    },
    Firewall {
        base: FirewallStatus,
        direct: FirewallStatus,
    },
    DirectEthernetDone {
        ok: bool,
        message: String,
    },
    Library(LibrarySnapshot),
    Diagnostics(DiagnosticReport),
}

pub struct Ps2OplApp {
    pub paths: AppPaths,
    pub settings: AppSettings,
    pub log_mgr: LogManager,

    pub active_tab: ActiveTab,
    pub server: Option<SmbServerHandle>,
    pub udpfs_server: Option<UdpfsServerHandle>,
    pub server_state: ServerState,
    pub active_protocol: Option<&'static str>,
    pub allow_write_atomic: Arc<AtomicBool>,
    pub bound_ip: Option<Ipv4Addr>,

    // Network, Firewall, Library & Diagnostics
    pub adapters: Vec<NetworkAdapter>,
    pub physical_ethernets: Vec<PhysicalEthernetAdapter>,
    pub selected_direct_eth: Option<String>,
    pub eth_net_category: Option<String>,
    pub firewall_status: FirewallStatus,
    pub direct_fw_status: FirewallStatus,
    pub direct_eth_busy: bool,
    pub library: Option<LibrarySnapshot>,
    pub diagnostics: Option<DiagnosticReport>,
    pub diagnostics_running: bool,
    pub last_net_poll: Instant,

    // Live metrics & rolling transfer speed + Peak speed
    pub last_metrics: Option<MetricsSnapshot>,
    pub last_speed_sample: Instant,
    pub prev_total_bytes: u64,
    pub transfer_speed_bps: f64,
    pub peak_speed_bps: f64,

    // Real-time log console state
    pub log_entries: VecDeque<LogEntry>,
    pub filter_category: Option<LogCategory>,
    pub search_query: String,
    pub auto_scroll: bool,
    pub show_debug_logs: bool,

    // Settings editor draft fields
    pub draft_mode: ServerMode,
    pub draft_port: String,
    pub draft_udpfs_port: String,
    pub draft_share: String,
    pub draft_user: String,
    pub draft_ps2_ip: String,
    pub draft_max_lines: String,
    pub draft_restrict_lan: bool,

    // Transient UI toast & banners
    pub toast: Option<(String, Color32, Instant)>,
    pub ip_changed_banner: Option<String>,
    pub show_first_run_banner: bool,

    bg_tx: Sender<BgResult>,
    bg_rx: Receiver<BgResult>,
}

impl Ps2OplApp {
    pub fn new() -> Self {
        let paths = AppPaths::resolve();
        let (mut settings, is_brand_new) = paths.load_settings();
        let log_mgr = LogManager::start(&paths.logs_dir);

        let allow_write_atomic = Arc::new(AtomicBool::new(settings.allow_write));
        let (bg_tx, bg_rx) = unbounded();

        log_mgr
            .logger
            .info(LogCategory::System, "PS2 OPL Server iniciado.");

        if paths.is_portable {
            log_mgr.logger.info(
                LogCategory::System,
                format!("Modo portable activo ({}).", paths.data_dir.display()),
            );
        }

        // First-run Plug & Play preparation: create C:\PS2SMB\{DVD,CD,VMC,CFG,ART} if missing
        let show_first_run_banner = is_brand_new || !settings.first_run_completed;
        if show_first_run_banner {
            match ensure_opl_structure(&settings.games_root) {
                Ok(created) => {
                    if !created.is_empty() {
                        log_mgr.logger.success(
                            LogCategory::Files,
                            format!(
                                "Estructura OPL preparada en {} ({}).",
                                settings.games_root.display(),
                                created.join(", ")
                            ),
                        );
                    }
                    if let Some(vol) = query_volume_info(&settings.games_root) {
                        settings.games_volume_serial = Some(vol.serial_number);
                        settings.games_volume_label = Some(vol.label);
                    }
                }
                Err(e) => {
                    log_mgr.logger.warn(
                        LogCategory::Files,
                        format!(
                            "No se pudo preparar la carpeta predeterminada {}: {}",
                            settings.games_root.display(),
                            e
                        ),
                    );
                }
            }
            settings.first_run_completed = true;
            let _ = paths.save_settings(&settings);
        }

        let mut app = Self {
            draft_mode: settings.server_mode,
            draft_port: settings.smb_port.to_string(),
            draft_udpfs_port: settings.udpfs_port.to_string(),
            draft_share: settings.share_name.clone(),
            draft_user: settings.username.clone(),
            draft_ps2_ip: settings.allowed_ps2_ip.clone().unwrap_or_default(),
            draft_max_lines: settings.max_log_lines.to_string(),
            draft_restrict_lan: settings.restrict_to_lan,
            paths,
            settings,
            log_mgr,
            active_tab: ActiveTab::Dashboard,
            server: None,
            udpfs_server: None,
            server_state: ServerState::Stopped,
            active_protocol: None,
            allow_write_atomic,
            bound_ip: None,
            adapters: Vec::new(),
            physical_ethernets: Vec::new(),
            selected_direct_eth: None,
            eth_net_category: None,
            firewall_status: FirewallStatus::Unknown("Comprobando...".to_string()),
            direct_fw_status: FirewallStatus::Missing,
            direct_eth_busy: false,
            library: None,
            diagnostics: None,
            diagnostics_running: false,
            last_net_poll: Instant::now(),
            last_metrics: None,
            last_speed_sample: Instant::now(),
            prev_total_bytes: 0,
            transfer_speed_bps: 0.0,
            peak_speed_bps: 0.0,
            log_entries: VecDeque::with_capacity(2048),
            filter_category: None,
            search_query: String::new(),
            auto_scroll: true,
            show_debug_logs: false,
            toast: None,
            ip_changed_banner: None,
            show_first_run_banner,
            bg_tx,
            bg_rx,
        };

        app.trigger_network_refresh(true);
        app.trigger_firewall_check(true);
        app.trigger_library_scan(true);
        app
    }

    pub fn is_server_running(&self) -> bool {
        self.server.is_some() || self.udpfs_server.is_some()
    }

    pub fn selected_adapter(&self) -> Option<&NetworkAdapter> {
        select_best_adapter(&self.adapters, self.settings.preferred_adapter_id.as_deref())
    }

    pub fn opl_view(&self) -> OplConfigView {
        let ip = self.selected_adapter().map(|a| a.ipv4);
        OplConfigView::build(
            ip,
            self.settings.smb_port,
            &self.settings.share_name,
            &self.settings.username,
        )
    }

    pub fn set_toast(&mut self, msg: impl Into<String>, color: Color32) {
        self.toast = Some((msg.into(), color, Instant::now()));
    }

    pub fn copy_to_clipboard(&mut self, text: &str, label: &str) {
        match arboard::Clipboard::new().and_then(|mut cb| cb.set_text(text.to_string())) {
            Ok(()) => self.set_toast(format!("{} copiado al portapapeles.", label), theme::COLOR_GREEN),
            Err(e) => self.set_toast(format!("No se pudo copiar: {}", e), theme::COLOR_RED),
        }
    }

    pub fn trigger_network_refresh(&mut self, log_result: bool) {
        let tx = self.bg_tx.clone();
        let logger = self.log_mgr.logger.clone();
        let pref = self.settings.preferred_adapter_id.clone();
        let sel_eth = self.selected_direct_eth.clone();
        thread::spawn(move || {
            let adapters = list_lan_adapters();
            let physical_ethernets = list_physical_ethernet_adapters();
            let eth_net_category = sel_eth
                .as_deref()
                .and_then(|name| physical_ethernets.iter().find(|e| e.friendly_name == name))
                .or_else(|| physical_ethernets.first())
                .filter(|e| e.is_up)
                .and_then(|e| query_adapter_network_category(&e.friendly_name));

            if log_result {
                if let Some(best) = select_best_adapter(&adapters, pref.as_deref()) {
                    logger.success(
                        LogCategory::Network,
                        format!(
                            "Adaptador {} detectado ({}).",
                            best.kind.label(),
                            best.friendly_name
                        ),
                    );
                    logger.info(
                        LogCategory::Network,
                        format!("IP local: {}", best.ipv4),
                    );
                } else {
                    logger.warn(
                        LogCategory::Network,
                        "No se detectó una interfaz de red LAN activa.",
                    );
                }
            }
            let _ = tx.send(BgResult::Adapters {
                lan: adapters,
                physical_ethernets,
                eth_net_category,
            });
        });
    }

    pub fn trigger_firewall_check(&mut self, log_result: bool) {
        let tx = self.bg_tx.clone();
        let logger = self.log_mgr.logger.clone();
        let smb_port = self.settings.smb_port;
        let udpfs_port = self.settings.udpfs_port;
        let check_smb = self.settings.server_mode.uses_smb();
        let check_udpfs = self.settings.server_mode.uses_udpfs();
        thread::spawn(move || {
            let base = check_firewall_rules(smb_port, udpfs_port, check_smb, check_udpfs);
            let direct =
                check_direct_cable_firewall_rules(smb_port, udpfs_port, check_smb, check_udpfs);
            if log_result {
                match &base {
                    FirewallStatus::Configured => logger.success(
                        LogCategory::Firewall,
                        format!(
                            "Reglas de entrada verificadas (TCP {} / UDP {}).",
                            smb_port, udpfs_port
                        ),
                    ),
                    other => logger.warn(
                        LogCategory::Firewall,
                        format!("Estado del firewall: {}.", other.label()),
                    ),
                }
            }
            let _ = tx.send(BgResult::Firewall { base, direct });
        });
    }

    pub fn trigger_configure_direct_ethernet(&mut self, iface_name: String) {
        if self.direct_eth_busy {
            return;
        }
        let smb_port = self.settings.smb_port;
        let udpfs_port = self.settings.udpfs_port;
        let check_smb = self.settings.server_mode.uses_smb();
        let check_udpfs = self.settings.server_mode.uses_udpfs();
        let allowed_ps2 = self.settings.parsed_allowed_ps2_ip();

        self.log_mgr.logger.info(
            LogCategory::Network,
            format!(
                "Solicitando autorización UAC para configurar '{}' en cable directo (192.168.0.2/24 + Firewall)...",
                iface_name
            ),
        );

        match configure_direct_ethernet_elevated(&iface_name, smb_port, udpfs_port, allowed_ps2) {
            Ok(()) => {
                self.direct_eth_busy = true;
                self.set_toast(
                    format!("Aplicando configuración de cable directo en '{}'...", iface_name),
                    theme::COLOR_INFO,
                );
                let tx = self.bg_tx.clone();
                let logger = self.log_mgr.logger.clone();
                thread::spawn(move || {
                    for wait_ms in [1800u64, 2500, 3500] {
                        thread::sleep(Duration::from_millis(wait_ms));
                        let lan = list_lan_adapters();
                        let physical_ethernets = list_physical_ethernet_adapters();
                        let eth_net_category = physical_ethernets
                            .iter()
                            .find(|e| e.friendly_name == iface_name)
                            .filter(|e| e.is_up)
                            .and_then(|e| query_adapter_network_category(&e.friendly_name));
                        let base =
                            check_firewall_rules(smb_port, udpfs_port, check_smb, check_udpfs);
                        let direct = check_direct_cable_firewall_rules(
                            smb_port,
                            udpfs_port,
                            check_smb,
                            check_udpfs,
                        );
                        let ip_ok = physical_ethernets
                            .iter()
                            .find(|e| e.friendly_name == iface_name)
                            .map(|e| e.has_direct_ps2_ip())
                            .unwrap_or(false);

                        let _ = tx.send(BgResult::Adapters {
                            lan,
                            physical_ethernets,
                            eth_net_category,
                        });
                        let _ = tx.send(BgResult::Firewall {
                            base,
                            direct: direct.clone(),
                        });

                        if ip_ok && direct.is_ok() {
                            let msg = format!(
                                "Cable directo listo en '{}': IP 192.168.0.2/24 + Firewall cable directo activo.",
                                iface_name
                            );
                            logger.success(LogCategory::Network, msg.clone());
                            let _ = tx.send(BgResult::DirectEthernetDone {
                                ok: true,
                                message: msg,
                            });
                            return;
                        }
                    }

                    let msg = format!(
                        "Se ejecutó el ajuste en '{}'. Revisá arriba si ya figura 192.168.0.2/24 y las reglas de Firewall.",
                        iface_name
                    );
                    logger.warn(LogCategory::Network, msg.clone());
                    let _ = tx.send(BgResult::DirectEthernetDone {
                        ok: false,
                        message: msg,
                    });
                });
            }
            Err(e) => {
                self.log_mgr.logger.error(LogCategory::Network, e.clone());
                self.set_toast(e, theme::COLOR_RED);
            }
        }
    }

    pub fn trigger_restore_ethernet_dhcp(&mut self, iface_name: String) {
        if self.direct_eth_busy {
            return;
        }
        let smb_port = self.settings.smb_port;
        let udpfs_port = self.settings.udpfs_port;
        let check_smb = self.settings.server_mode.uses_smb();
        let check_udpfs = self.settings.server_mode.uses_udpfs();

        self.log_mgr.logger.info(
            LogCategory::Network,
            format!(
                "Solicitando autorización UAC para restaurar DHCP automático en '{}'...",
                iface_name
            ),
        );

        match restore_ethernet_dhcp_elevated(&iface_name) {
            Ok(()) => {
                self.direct_eth_busy = true;
                self.set_toast(
                    format!("Restaurando DHCP en '{}'...", iface_name),
                    theme::COLOR_INFO,
                );
                let tx = self.bg_tx.clone();
                let logger = self.log_mgr.logger.clone();
                thread::spawn(move || {
                    for wait_ms in [1800u64, 2500] {
                        thread::sleep(Duration::from_millis(wait_ms));
                        let lan = list_lan_adapters();
                        let physical_ethernets = list_physical_ethernet_adapters();
                        let eth_net_category = physical_ethernets
                            .iter()
                            .find(|e| e.friendly_name == iface_name)
                            .filter(|e| e.is_up)
                            .and_then(|e| query_adapter_network_category(&e.friendly_name));
                        let base =
                            check_firewall_rules(smb_port, udpfs_port, check_smb, check_udpfs);
                        let direct = check_direct_cable_firewall_rules(
                            smb_port,
                            udpfs_port,
                            check_smb,
                            check_udpfs,
                        );
                        let dhcp_ok = physical_ethernets
                            .iter()
                            .find(|e| e.friendly_name == iface_name)
                            .map(|e| e.dhcp_enabled)
                            .unwrap_or(false);

                        let _ = tx.send(BgResult::Adapters {
                            lan,
                            physical_ethernets,
                            eth_net_category,
                        });
                        let _ = tx.send(BgResult::Firewall {
                            base,
                            direct: direct.clone(),
                        });

                        if dhcp_ok && !direct.is_ok() {
                            let msg = format!(
                                "Adaptador '{}' restaurado a DHCP automático y reglas de cable directo eliminadas.",
                                iface_name
                            );
                            logger.success(LogCategory::Network, msg.clone());
                            let _ = tx.send(BgResult::DirectEthernetDone {
                                ok: true,
                                message: msg,
                            });
                            return;
                        }
                    }

                    let msg = format!(
                        "Solicitud de restauración DHCP enviada a '{}'.",
                        iface_name
                    );
                    logger.info(LogCategory::Network, msg.clone());
                    let _ = tx.send(BgResult::DirectEthernetDone {
                        ok: true,
                        message: msg,
                    });
                });
            }
            Err(e) => {
                self.log_mgr.logger.error(LogCategory::Network, e.clone());
                self.set_toast(e, theme::COLOR_RED);
            }
        }
    }

    pub fn trigger_configure_firewall(&mut self) {
        let scope = match self.settings.parsed_allowed_ps2_ip() {
            Some(ip) => FirewallScope::SpecificIp(ip),
            None => FirewallScope::LocalSubnet,
        };
        let smb_port = self.settings.smb_port;
        let udpfs_port = self.settings.udpfs_port;
        let check_smb = self.settings.server_mode.uses_smb();
        let check_udpfs = self.settings.server_mode.uses_udpfs();
        self.log_mgr.logger.info(
            LogCategory::Firewall,
            format!(
                "Solicitando autorización UAC para crear reglas TCP {} + UDP {} (perfil Privado)...",
                smb_port, udpfs_port
            ),
        );
        match configure_firewall_rules_elevated(smb_port, udpfs_port, scope) {
            Ok(()) => {
                self.set_toast(
                    "Reglas de Firewall enviadas (SMBv1 + UDPFS). Verificando...",
                    theme::COLOR_INFO,
                );
                let tx = self.bg_tx.clone();
                let logger = self.log_mgr.logger.clone();
                thread::spawn(move || {
                    let mut final_st = FirewallStatus::Missing;
                    for wait_ms in [1800u64, 2500, 3500] {
                        thread::sleep(Duration::from_millis(wait_ms));
                        let base = check_firewall_rules(smb_port, udpfs_port, check_smb, check_udpfs);
                        let direct = check_direct_cable_firewall_rules(
                            smb_port,
                            udpfs_port,
                            check_smb,
                            check_udpfs,
                        );
                        final_st = base.clone();
                        let _ = tx.send(BgResult::Firewall { base, direct });
                        if final_st.is_ok() {
                            logger.success(
                                LogCategory::Firewall,
                                format!(
                                    "Reglas 'PS2 OPL Server' aplicadas para TCP {} y UDP {}.",
                                    smb_port, udpfs_port
                                ),
                            );
                            return;
                        }
                    }
                    logger.warn(
                        LogCategory::Firewall,
                        format!("Resultado de verificación del firewall: {}.", final_st.label()),
                    );
                });
            }
            Err(e) => {
                self.log_mgr.logger.error(LogCategory::Firewall, e.clone());
                self.set_toast(e, theme::COLOR_RED);
            }
        }
    }

    pub fn trigger_library_scan(&mut self, log_result: bool) {
        let tx = self.bg_tx.clone();
        let logger = self.log_mgr.logger.clone();
        let root = self.settings.games_root.clone();
        let serial = self.settings.games_volume_serial;
        thread::spawn(move || {
            let snap = scan_library(&root, serial);
            if log_result {
                if snap.disk_status.is_ok() {
                    logger.info(
                        LogCategory::Files,
                        format!(
                            "Biblioteca actualizada: {} juegos ({} DVD, {} CD), {} VMC en {}.",
                            snap.total_games,
                            snap.dvd_count,
                            snap.cd_count,
                            snap.vmc_count,
                            root.display()
                        ),
                    );
                } else {
                    logger.warn(
                        LogCategory::Files,
                        format!("Estado de carpeta de juegos: {}", snap.disk_status.label()),
                    );
                }
            }
            let _ = tx.send(BgResult::Library(snap));
        });
    }

    pub fn trigger_diagnostics(&mut self) {
        if self.diagnostics_running {
            return;
        }
        self.diagnostics_running = true;
        self.log_mgr
            .logger
            .info(LogCategory::Diag, "Ejecutando diagnóstico completo de conexión...");
        let tx = self.bg_tx.clone();
        let logger = self.log_mgr.logger.clone();
        let settings = self.settings.clone();
        let adapter = self.selected_adapter().cloned();
        let running = self.is_server_running();
        let metrics = self.last_metrics.clone();

        thread::spawn(move || {
            let report = run_diagnostics(&settings, adapter.as_ref(), running, metrics.as_ref());
            if report.has_errors() {
                logger.warn(
                    LogCategory::Diag,
                    "Diagnóstico finalizado con errores detectados. Revisá las soluciones sugeridas.",
                );
            } else {
                logger.success(
                    LogCategory::Diag,
                    "Diagnóstico finalizado sin errores críticos.",
                );
            }
            let _ = tx.send(BgResult::Diagnostics(report));
        });
    }

    pub fn pick_games_folder(&mut self) {
        if let Some(folder) = rfd::FileDialog::new()
            .set_title("Seleccionar carpeta de juegos PS2 (PS2SMB)")
            .pick_folder()
        {
            self.set_games_folder(folder);
        }
    }

    pub fn set_games_folder(&mut self, folder: PathBuf) {
        let was_running = self.is_server_running();
        if was_running {
            self.stop_server();
        }
        if let Err(e) = ensure_opl_structure(&folder) {
            self.log_mgr.logger.error(
                LogCategory::Files,
                format!("No se pudo preparar la estructura en {}: {}", folder.display(), e),
            );
            self.set_toast(format!("Error creando subcarpetas: {}", e), theme::COLOR_RED);
            return;
        }
        self.settings.games_root = folder.clone();
        if let Some(vol) = query_volume_info(&folder) {
            self.settings.games_volume_serial = Some(vol.serial_number);
            self.settings.games_volume_label = Some(vol.label);
        } else {
            self.settings.games_volume_serial = None;
            self.settings.games_volume_label = None;
        }
        let _ = self.paths.save_settings(&self.settings);
        self.log_mgr.logger.success(
            LogCategory::Files,
            format!("Carpeta de juegos actualizada a {}.", folder.display()),
        );
        self.set_toast("Carpeta de juegos actualizada.", theme::COLOR_GREEN);
        self.trigger_library_scan(true);
        if was_running {
            self.start_server();
        }
    }

    pub fn start_server(&mut self) {
        if self.is_server_running() {
            return;
        }
        self.server_state = ServerState::Starting;

        let Some(adapter) = self.selected_adapter().cloned() else {
            let msg = "No hay una interfaz de red LAN activa para iniciar el servidor.".to_string();
            self.server_state = ServerState::Error(msg.clone());
            self.log_mgr.logger.error(LogCategory::Network, msg.clone());
            self.set_toast(msg, theme::COLOR_RED);
            return;
        };

        if !self.settings.games_root.is_dir() {
            if let Err(e) = ensure_opl_structure(&self.settings.games_root) {
                let msg = format!(
                    "La carpeta de juegos '{}' no está disponible ({}).",
                    self.settings.games_root.display(),
                    e
                );
                self.server_state = ServerState::Error(msg.clone());
                self.log_mgr.logger.error(LogCategory::Files, msg.clone());
                self.set_toast(msg, theme::COLOR_RED);
                return;
            }
        }

        let bind_ip = if adapter.is_up {
            adapter.ipv4
        } else {
            self.log_mgr.logger.info(
                LogCategory::Network,
                format!(
                    "Adaptador {} ({}) sin enlace aún (PS2 apagada). Escuchando en 0.0.0.0 listo para cuando enciendas la PS2.",
                    adapter.friendly_name, adapter.ipv4
                ),
            );
            Ipv4Addr::UNSPECIFIED
        };

        self.allow_write_atomic
            .store(self.settings.allow_write, Ordering::SeqCst);

        // 1. Start SMBv1 engine if enabled
        if self.settings.server_mode.uses_smb() {
            match check_port_availability(bind_ip, self.settings.smb_port, false) {
                PortStatus::Available => {}
                PortStatus::InUseByProcess { pid, process_name } => {
                    let msg = format!(
                        "Puerto TCP {} ocupado por '{}' (PID {}). Cerralo o elegí otro puerto en Configuración.",
                        self.settings.smb_port, process_name, pid
                    );
                    self.server_state = ServerState::Error(msg.clone());
                    self.log_mgr.logger.error(LogCategory::Smb, msg.clone());
                    self.set_toast(msg, theme::COLOR_RED);
                    return;
                }
                PortStatus::WindowsExcludedOrBlocked => {
                    let msg = format!(
                        "Windows tiene reservado el puerto {} (rango excluido). Cambiá el puerto a 1111 en Configuración.",
                        self.settings.smb_port
                    );
                    self.server_state = ServerState::Error(msg.clone());
                    self.log_mgr.logger.error(LogCategory::Smb, msg.clone());
                    self.set_toast(msg, theme::COLOR_RED);
                    return;
                }
                PortStatus::Error(e) => {
                    let msg = format!("No se pudo verificar el puerto {}: {}", self.settings.smb_port, e);
                    self.server_state = ServerState::Error(msg.clone());
                    self.log_mgr.logger.error(LogCategory::Smb, msg.clone());
                    self.set_toast(msg, theme::COLOR_RED);
                    return;
                }
            }

            let cfg = SmbServerConfig {
                bind_ip: IpAddr::V4(bind_ip),
                port: self.settings.smb_port,
                share_name: self.settings.share_name.clone(),
                share_root: self.settings.games_root.clone(),
                allow_write: Arc::clone(&self.allow_write_atomic),
                restrict_to_lan: self.settings.restrict_to_lan,
                lan_subnet: Some((adapter.ipv4, adapter.subnet_mask)),
                allowed_client_ip: self.settings.parsed_allowed_ps2_ip(),
                credentials: None,
            };

            match SmbServerHandle::start(cfg, Some(self.log_mgr.smb_tx.clone())) {
                Ok(handle) => self.server = Some(handle),
                Err(e) => {
                    let msg = format!(
                        "No se pudo iniciar SMBv1 en {}:{}: {}",
                        bind_ip, self.settings.smb_port, e
                    );
                    self.server_state = ServerState::Error(msg.clone());
                    self.log_mgr.logger.error(LogCategory::Smb, msg.clone());
                    self.set_toast(msg, theme::COLOR_RED);
                    return;
                }
            }
        }

        // 2. Start UDPFS ultra-speed engine if enabled (binds 0.0.0.0 so broadcast DISCOVERY arrives)
        if self.settings.server_mode.uses_udpfs() {
            let ucfg = UdpfsServerConfig {
                bind_ip: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
                port: self.settings.udpfs_port,
                share_root: self.settings.games_root.clone(),
                allow_write: Arc::clone(&self.allow_write_atomic),
                restrict_to_lan: self.settings.restrict_to_lan,
                lan_subnet: Some((adapter.ipv4, adapter.subnet_mask)),
                allowed_client_ip: self.settings.parsed_allowed_ps2_ip(),
            };
            match UdpfsServerHandle::start(ucfg, Some(self.log_mgr.smb_tx.clone())) {
                Ok(handle) => self.udpfs_server = Some(handle),
                Err(e) => {
                    self.stop_server();
                    let msg = format!(
                        "No se pudo iniciar UDPFS en UDP {}: {}",
                        self.settings.udpfs_port, e
                    );
                    self.server_state = ServerState::Error(msg.clone());
                    self.log_mgr.logger.error(LogCategory::Smb, msg.clone());
                    self.set_toast(msg, theme::COLOR_RED);
                    return;
                }
            }
        }

        self.bound_ip = Some(adapter.ipv4);
        self.server_state = ServerState::Listening;
        self.active_protocol = None;
        self.prev_total_bytes = 0;
        self.transfer_speed_bps = 0.0;
        self.peak_speed_bps = 0.0;
        self.last_speed_sample = Instant::now();
        self.ip_changed_banner = None;
        self.set_toast(
            format!(
                "Servidor activo ({}) en {}",
                self.settings.server_mode.short_label(),
                adapter.ipv4
            ),
            theme::COLOR_GREEN,
        );
    }

    pub fn stop_server(&mut self) {
        if let Some(handle) = self.server.take() {
            handle.stop();
        }
        if let Some(handle) = self.udpfs_server.take() {
            handle.stop();
        }
        self.bound_ip = None;
        self.active_protocol = None;
        self.last_metrics = None;
        self.transfer_speed_bps = 0.0;
        self.peak_speed_bps = 0.0;
        self.server_state = ServerState::Stopped;
        self.set_toast("Servidor detenido.", theme::COLOR_GRAY);
    }

    pub fn apply_write_toggle(&mut self, allow: bool) {
        self.settings.allow_write = allow;
        self.allow_write_atomic.store(allow, Ordering::SeqCst);
        let _ = self.paths.save_settings(&self.settings);
        self.log_mgr.logger.info(
            LogCategory::System,
            if allow {
                "Modo escritura ACTIVADO (OPL puede guardar CFG y usar VMC)."
            } else {
                "Modo escritura DESACTIVADO (solo lectura: CFG y VMC en SMB no podrán escribirse)."
            },
        );
    }

    fn poll_background(&mut self) {
        // 1. Drain log entries from non-blocking LogManager channel
        let max_lines = self.settings.max_log_lines.max(100);
        while let Ok(entry) = self.log_mgr.ui_rx.try_recv() {
            self.log_entries.push_back(entry);
            while self.log_entries.len() > max_lines {
                self.log_entries.pop_front();
            }
        }

        // 2. Drain background worker results
        while let Ok(res) = self.bg_rx.try_recv() {
            match res {
                BgResult::Adapters {
                    lan,
                    physical_ethernets,
                    eth_net_category,
                } => {
                    let prev_ip = self.bound_ip;
                    self.adapters = lan;
                    self.physical_ethernets = physical_ethernets;
                    self.eth_net_category = eth_net_category;
                    // Keep selected direct Ethernet valid (default to first physical Ethernet)
                    let still_exists = self.selected_direct_eth.as_deref().is_some_and(|name| {
                        self.physical_ethernets.iter().any(|e| e.friendly_name == name)
                    });
                    if !still_exists {
                        self.selected_direct_eth = self
                            .physical_ethernets
                            .first()
                            .map(|e| e.friendly_name.clone());
                    }
                    let new_ip = self.selected_adapter().map(|a| a.ipv4);

                    // Detect IP change while server is active and restart listener cleanly
                    if self.is_server_running() && prev_ip != new_ip {
                        if let Some(ip) = new_ip {
                            let notice = format!(
                                "Cambio de IP detectado ({} -> {}). Servidor reiniciado en la nueva dirección. Actualizá la IP en OPL si corresponde.",
                                prev_ip.map(|v| v.to_string()).unwrap_or_else(|| "N/A".into()),
                                ip
                            );
                            self.log_mgr
                                .logger
                                .warn(LogCategory::Network, notice.clone());
                            self.ip_changed_banner = Some(notice);
                            self.stop_server();
                            self.start_server();
                        } else {
                            let notice =
                                "Se perdió la conexión de red local. El servidor fue detenido.".to_string();
                            self.log_mgr
                                .logger
                                .error(LogCategory::Network, notice.clone());
                            self.ip_changed_banner = Some(notice);
                            self.stop_server();
                            self.server_state = ServerState::Error("Sin red local".to_string());
                        }
                    }
                }
                BgResult::Firewall { base, direct } => {
                    self.firewall_status = base;
                    self.direct_fw_status = direct;
                }
                BgResult::DirectEthernetDone { ok, message } => {
                    self.direct_eth_busy = false;
                    self.set_toast(
                        message,
                        if ok {
                            theme::COLOR_GREEN
                        } else {
                            theme::COLOR_YELLOW
                        },
                    );
                }
                BgResult::Library(snap) => {
                    self.library = Some(snap);
                }
                BgResult::Diagnostics(report) => {
                    self.diagnostics = Some(report);
                    self.diagnostics_running = false;
                }
            }
        }

        // 3. Periodic network change watcher every 4s
        if self.last_net_poll.elapsed() >= Duration::from_secs(4) {
            self.last_net_poll = Instant::now();
            self.trigger_network_refresh(false);
        }

        // 4. Update combined live metrics from SMBv1 and/or UDPFS engines
        if self.is_server_running() {
            let smb_m = self.server.as_ref().map(|h| h.metrics());
            let udp_m = self.udpfs_server.as_ref().map(|h| h.metrics());

            let mut combined = MetricsSnapshot {
                bytes_read: 0,
                bytes_written: 0,
                requests_processed: 0,
                errors: 0,
                active_connections: 0,
                uptime: Duration::ZERO,
                connected_clients: Vec::new(),
            };

            let mut connected_label: Option<(String, &'static str)> = None;

            if let Some(u) = udp_m {
                combined.bytes_read = combined.bytes_read.saturating_add(u.bytes_read);
                combined.bytes_written = combined.bytes_written.saturating_add(u.bytes_written);
                combined.requests_processed = combined
                    .requests_processed
                    .saturating_add(u.requests_processed);
                combined.errors = combined.errors.saturating_add(u.errors);
                combined.active_connections = combined
                    .active_connections
                    .saturating_add(u.active_connections);
                combined.uptime = combined.uptime.max(u.uptime);
                if let Some(c) = u.connected_clients.first() {
                    connected_label = Some((c.addr.ip().to_string(), "UDPFS"));
                }
                combined.connected_clients.extend(u.connected_clients);
            }
            if let Some(s) = smb_m {
                combined.bytes_read = combined.bytes_read.saturating_add(s.bytes_read);
                combined.bytes_written = combined.bytes_written.saturating_add(s.bytes_written);
                combined.requests_processed = combined
                    .requests_processed
                    .saturating_add(s.requests_processed);
                combined.errors = combined.errors.saturating_add(s.errors);
                combined.active_connections = combined
                    .active_connections
                    .saturating_add(s.active_connections);
                combined.uptime = combined.uptime.max(s.uptime);
                if connected_label.is_none() {
                    if let Some(c) = s.connected_clients.first() {
                        connected_label = Some((c.addr.ip().to_string(), "SMBv1"));
                    }
                }
                combined.connected_clients.extend(s.connected_clients);
            }

            let elapsed = self.last_speed_sample.elapsed().as_secs_f64();
            if elapsed >= 0.5 {
                let total = combined.bytes_read.saturating_add(combined.bytes_written);
                let delta = total.saturating_sub(self.prev_total_bytes);
                self.transfer_speed_bps = delta as f64 / elapsed;
                if self.transfer_speed_bps > self.peak_speed_bps {
                    self.peak_speed_bps = self.transfer_speed_bps;
                }
                self.prev_total_bytes = total;
                self.last_speed_sample = Instant::now();
            }

            if let Some((ip, proto)) = connected_label {
                self.active_protocol = Some(proto);
                self.server_state = ServerState::Ps2Connected(format!("{} · {}", ip, proto));
            } else {
                self.active_protocol = None;
                self.server_state = ServerState::Listening;
            }
            self.last_metrics = Some(combined);
        }

        // 5. Clear expired toast after 4 seconds
        if let Some((_, _, t)) = &self.toast {
            if t.elapsed() >= Duration::from_secs(4) {
                self.toast = None;
            }
        }
    }
}

impl eframe::App for Ps2OplApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_background();

        // Keep live UI responsive (speed, uptime, real-time console logs) without burning CPU
        ctx.request_repaint_after(Duration::from_millis(200));

        // Top Navigation & Control Header
        egui::TopBottomPanel::top("top_header")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_CARD)
                    .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(16, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    // Brand + PS2 accent bar
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("■")
                                    .size(18.0)
                                    .color(theme::PS2_CYAN),
                            );
                            ui.label(
                                RichText::new("PS2 OPL SERVER")
                                    .size(20.0)
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );
                            ui.label(
                                RichText::new("v2.0 · UDPFS + SMBv1")
                                    .size(12.0)
                                    .color(theme::PS2_CYAN),
                            );
                        });
                        ui.label(
                            RichText::new("Servidor Plug & Play para PlayStation 2 · Open PS2 Loader")
                                .size(11.5)
                                .color(theme::TEXT_MUTED),
                        );
                    });

                    ui.add_space(18.0);

                    // Navigation Tabs
                    let tabs = [
                        (ActiveTab::Dashboard, "Panel Principal"),
                        (ActiveTab::Diagnostics, "Diagnóstico"),
                        (ActiveTab::OplGuide, "Guía OPL"),
                        (ActiveTab::Settings, "Configuración"),
                    ];
                    for (tab, label) in tabs {
                        let selected = self.active_tab == tab;
                        let btn = egui::Button::new(
                            RichText::new(label)
                                .size(13.5)
                                .color(if selected {
                                    Color32::WHITE
                                } else {
                                    theme::TEXT_MUTED
                                }),
                        )
                        .fill(if selected {
                            theme::PS2_BLUE
                        } else {
                            theme::BG_CARD_ALT
                        });
                        if ui.add(btn).clicked() {
                            self.active_tab = tab;
                            if tab == ActiveTab::Diagnostics && self.diagnostics.is_none() {
                                self.trigger_diagnostics();
                            }
                        }
                    }

                    // Right side: Live Status Indicator + Big Primary Start/Stop Button
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let is_running = self.is_server_running();
                        let main_btn = if is_running {
                            egui::Button::new(
                                RichText::new("DETENER SERVIDOR")
                                    .size(14.5)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(theme::COLOR_RED_DARK)
                            .min_size(egui::vec2(190.0, 38.0))
                        } else {
                            egui::Button::new(
                                RichText::new("INICIAR SERVIDOR")
                                    .size(14.5)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(theme::COLOR_GREEN_DARK)
                            .min_size(egui::vec2(190.0, 38.0))
                        };

                        if ui.add(main_btn).clicked() {
                            if is_running {
                                self.stop_server();
                            } else {
                                self.start_server();
                            }
                        }

                        ui.add_space(10.0);

                        // Status Pill
                        let (badge_text, badge_color) = match &self.server_state {
                            ServerState::Stopped => ("● Detenido".to_string(), theme::COLOR_GRAY),
                            ServerState::Starting => ("● Iniciando...".to_string(), theme::COLOR_YELLOW),
                            ServerState::Listening => ("● Escuchando".to_string(), theme::COLOR_GREEN),
                            ServerState::Ps2Connected(ip) => {
                                (format!("● PS2 conectada ({})", ip), theme::PS2_CYAN)
                            }
                            ServerState::Error(_) => ("● Error".to_string(), theme::COLOR_RED),
                        };

                        egui::Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(
                                badge_color.r(),
                                badge_color.g(),
                                badge_color.b(),
                                32,
                            ))
                            .stroke(egui::Stroke::new(1.0_f32, badge_color))
                            .corner_radius(egui::CornerRadius::same(16))
                            .inner_margin(egui::Margin::symmetric(12, 6))
                            .show(ui, |ui| {
                                ui.label(RichText::new(badge_text).strong().color(badge_color));
                            });
                    });
                });
            });

        // Bottom toast bar when active
        if let Some((msg, color, _)) = self.toast.clone() {
            egui::TopBottomPanel::bottom("toast_bar")
                .frame(theme::alert_frame(color))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(msg).strong().color(color));
                    });
                });
        }

        // Central Body
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_CANVAS)
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(ctx, |ui| match self.active_tab {
                ActiveTab::Dashboard => views::dashboard::show(ui, self),
                ActiveTab::Diagnostics => views::diagnostics::show(ui, self),
                ActiveTab::OplGuide => views::opl_guide::show(ui, self),
                ActiveTab::Settings => views::settings::show(ui, self),
            });
    }
}
