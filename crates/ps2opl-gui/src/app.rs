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
    check_firewall_rule, check_port_availability, configure_firewall_rule_elevated, FirewallScope,
    FirewallStatus, PortStatus,
};
use ps2opl_sys::fs_manager::{ensure_opl_structure, query_volume_info, scan_library, LibrarySnapshot};
use ps2opl_sys::logging::{LogCategory, LogEntry, LogManager};
use ps2opl_sys::network::{list_lan_adapters, select_best_adapter, NetworkAdapter};
use ps2opl_sys::opl_assistant::OplConfigView;
use ps2opl_sys::settings::{AppPaths, AppSettings};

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
    Adapters(Vec<NetworkAdapter>),
    Firewall(FirewallStatus),
    Library(LibrarySnapshot),
    Diagnostics(DiagnosticReport),
}

pub struct Ps2OplApp {
    pub paths: AppPaths,
    pub settings: AppSettings,
    pub log_mgr: LogManager,

    pub active_tab: ActiveTab,
    pub server: Option<SmbServerHandle>,
    pub server_state: ServerState,
    pub allow_write_atomic: Arc<AtomicBool>,
    pub bound_ip: Option<Ipv4Addr>,

    // Network, Firewall, Library & Diagnostics
    pub adapters: Vec<NetworkAdapter>,
    pub firewall_status: FirewallStatus,
    pub library: Option<LibrarySnapshot>,
    pub diagnostics: Option<DiagnosticReport>,
    pub diagnostics_running: bool,
    pub last_net_poll: Instant,

    // Live metrics & rolling transfer speed
    pub last_metrics: Option<MetricsSnapshot>,
    pub last_speed_sample: Instant,
    pub prev_total_bytes: u64,
    pub transfer_speed_bps: f64,

    // Real-time log console state
    pub log_entries: VecDeque<LogEntry>,
    pub filter_category: Option<LogCategory>,
    pub search_query: String,
    pub auto_scroll: bool,
    pub show_debug_logs: bool,

    // Settings editor draft fields
    pub draft_port: String,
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
            draft_port: settings.smb_port.to_string(),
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
            server_state: ServerState::Stopped,
            allow_write_atomic,
            bound_ip: None,
            adapters: Vec::new(),
            firewall_status: FirewallStatus::Unknown("Comprobando...".to_string()),
            library: None,
            diagnostics: None,
            diagnostics_running: false,
            last_net_poll: Instant::now(),
            last_metrics: None,
            last_speed_sample: Instant::now(),
            prev_total_bytes: 0,
            transfer_speed_bps: 0.0,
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
        thread::spawn(move || {
            let adapters = list_lan_adapters();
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
            let _ = tx.send(BgResult::Adapters(adapters));
        });
    }

    pub fn trigger_firewall_check(&mut self, log_result: bool) {
        let tx = self.bg_tx.clone();
        let logger = self.log_mgr.logger.clone();
        let port = self.settings.smb_port;
        thread::spawn(move || {
            let status = check_firewall_rule(port);
            if log_result {
                match &status {
                    FirewallStatus::Configured => logger.success(
                        LogCategory::Firewall,
                        format!("Regla de entrada verificada para TCP {}.", port),
                    ),
                    other => logger.warn(
                        LogCategory::Firewall,
                        format!("Estado del firewall: {}.", other.label()),
                    ),
                }
            }
            let _ = tx.send(BgResult::Firewall(status));
        });
    }

    pub fn trigger_configure_firewall(&mut self) {
        let scope = match self.settings.parsed_allowed_ps2_ip() {
            Some(ip) => FirewallScope::SpecificIp(ip),
            None => FirewallScope::LocalSubnet,
        };
        self.log_mgr.logger.info(
            LogCategory::Firewall,
            format!(
                "Solicitando autorización UAC para crear regla TCP {} (perfil Privado)...",
                self.settings.smb_port
            ),
        );
        match configure_firewall_rule_elevated(self.settings.smb_port, scope) {
            Ok(()) => {
                self.set_toast(
                    "Regla de Firewall enviada. Verificando en unos segundos...",
                    theme::COLOR_INFO,
                );
                // Poll several times in case the user takes a few seconds to accept the UAC prompt
                let tx = self.bg_tx.clone();
                let logger = self.log_mgr.logger.clone();
                let port = self.settings.smb_port;
                thread::spawn(move || {
                    let mut final_st = FirewallStatus::Missing;
                    for wait_ms in [1800u64, 2500, 3500] {
                        thread::sleep(Duration::from_millis(wait_ms));
                        let st = check_firewall_rule(port);
                        final_st = st.clone();
                        let _ = tx.send(BgResult::Firewall(st));
                        if final_st.is_ok() {
                            logger.success(
                                LogCategory::Firewall,
                                format!("Regla 'PS2 OPL Server SMBv1' aplicada para TCP {}.", port),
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
        let running = self.server.is_some();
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
        let was_running = self.server.is_some();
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
        if self.server.is_some() {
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

        // If the chosen Ethernet adapter is currently disconnected (e.g. PS2 powered off on direct cable),
        // bind on 0.0.0.0 (still restricted to adapter's LAN subnet!) so OPL connects immediately upon power-on.
        let bind_ip = if adapter.is_up {
            adapter.ipv4
        } else {
            self.log_mgr.logger.info(
                LogCategory::Network,
                format!(
                    "Adaptador {} ({}) sin enlace aún (PS2 apagada). Escuchando en 0.0.0.0:{} listo para cuando enciendas la PS2.",
                    adapter.friendly_name, adapter.ipv4, self.settings.smb_port
                ),
            );
            Ipv4Addr::UNSPECIFIED
        };

        // Check port conflict before binding to give a human-friendly PID explanation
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

        self.allow_write_atomic
            .store(self.settings.allow_write, Ordering::SeqCst);

        let cfg = SmbServerConfig {
            bind_ip: IpAddr::V4(bind_ip),
            port: self.settings.smb_port,
            share_name: self.settings.share_name.clone(),
            share_root: self.settings.games_root.clone(),
            allow_write: Arc::clone(&self.allow_write_atomic),
            restrict_to_lan: self.settings.restrict_to_lan,
            lan_subnet: Some((adapter.ipv4, adapter.subnet_mask)),
            allowed_client_ip: self.settings.parsed_allowed_ps2_ip(),
            credentials: None, // OPL guest mode with empty password
        };

        match SmbServerHandle::start(cfg, Some(self.log_mgr.smb_tx.clone())) {
            Ok(handle) => {
                self.bound_ip = Some(adapter.ipv4);
                self.server = Some(handle);
                self.server_state = ServerState::Listening;
                self.prev_total_bytes = 0;
                self.transfer_speed_bps = 0.0;
                self.last_speed_sample = Instant::now();
                self.ip_changed_banner = None;
                self.set_toast(
                    format!(
                        "Servidor SMBv1 activo en {}:{}",
                        adapter.ipv4, self.settings.smb_port
                    ),
                    theme::COLOR_GREEN,
                );
            }
            Err(e) => {
                let msg = format!(
                    "No se pudo iniciar el servidor en {}:{}: {}",
                    bind_ip, self.settings.smb_port, e
                );
                self.server_state = ServerState::Error(msg.clone());
                self.log_mgr.logger.error(LogCategory::Smb, msg.clone());
                self.set_toast(msg, theme::COLOR_RED);
            }
        }
    }

    pub fn stop_server(&mut self) {
        if let Some(handle) = self.server.take() {
            handle.stop();
        }
        self.bound_ip = None;
        self.last_metrics = None;
        self.transfer_speed_bps = 0.0;
        self.server_state = ServerState::Stopped;
        self.set_toast("Servidor SMBv1 detenido.", theme::COLOR_GRAY);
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
                BgResult::Adapters(adapters) => {
                    let prev_ip = self.bound_ip;
                    self.adapters = adapters;
                    let new_ip = self.selected_adapter().map(|a| a.ipv4);

                    // Detect IP change while server is active and restart listener cleanly
                    if self.server.is_some() && prev_ip != new_ip {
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
                BgResult::Firewall(status) => {
                    self.firewall_status = status;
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

        // 4. Update live server metrics & PS2 real connection state
        if let Some(ref handle) = self.server {
            let snap = handle.metrics();
            let elapsed = self.last_speed_sample.elapsed().as_secs_f64();
            if elapsed >= 0.5 {
                let total = snap.bytes_read.saturating_add(snap.bytes_written);
                let delta = total.saturating_sub(self.prev_total_bytes);
                self.transfer_speed_bps = delta as f64 / elapsed;
                self.prev_total_bytes = total;
                self.last_speed_sample = Instant::now();
            }

            if let Some(client) = snap.connected_clients.first() {
                self.server_state = ServerState::Ps2Connected(client.addr.ip().to_string());
            } else {
                self.server_state = ServerState::Listening;
            }
            self.last_metrics = Some(snap);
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
                                RichText::new("SMBv1 Nativo")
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
                        let is_running = self.server.is_some();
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
