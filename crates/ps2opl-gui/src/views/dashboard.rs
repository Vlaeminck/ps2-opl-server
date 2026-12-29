use egui::{Color32, RichText, Ui};
use ps2opl_sys::fs_manager::{format_bytes, open_in_explorer};

use crate::app::{ActiveTab, Ps2OplApp, ServerState};
use crate::{theme, views};

pub fn show(ui: &mut Ui, app: &mut Ps2OplApp) {
    // 1. Contextual Alerts (First-run Plug & Play, IP Change, Server Error, Disk Disconnected)
    if app.show_first_run_banner {
        theme::alert_frame(theme::PS2_CYAN).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("¡Bienvenido a PS2 OPL Server! Todo listo en 3 pasos:")
                            .strong()
                            .color(theme::PS2_CYAN),
                    );
                    ui.label(
                        "1) Verificá que el Firewall esté permitido · 2) Cargá los datos de 'Configuración OPL' en tu PS2 una sola vez · 3) Presioná INICIAR SERVIDOR.",
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Entendido").clicked() {
                        app.show_first_run_banner = false;
                    }
                });
            });
        });
        ui.add_space(6.0);
    }

    if let Some(banner) = app.ip_changed_banner.clone() {
        theme::alert_frame(theme::COLOR_YELLOW).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(banner).strong().color(theme::COLOR_YELLOW));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Cerrar aviso").clicked() {
                        app.ip_changed_banner = None;
                    }
                });
            });
        });
        ui.add_space(6.0);
    }

    if let ServerState::Error(err) = app.server_state.clone() {
        theme::alert_frame(theme::COLOR_RED).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Error: {}", err)).strong().color(theme::COLOR_RED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Ir a Diagnóstico").clicked() {
                        app.active_tab = ActiveTab::Diagnostics;
                        app.trigger_diagnostics();
                    }
                });
            });
        });
        ui.add_space(6.0);
    }

    if let Some(ref lib) = app.library {
        if !lib.disk_status.is_ok() {
            let msg = lib.disk_status.label();
            theme::alert_frame(theme::COLOR_RED).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Disco de juegos: {}", msg)).strong().color(theme::COLOR_RED));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Seleccionar carpeta de juegos").clicked() {
                            app.pick_games_folder();
                        }
                    });
                });
            });
            ui.add_space(6.0);
        }
    }

    // Direct-cable helper banner (ONLY shown on fresh Windows PCs with APIPA 169.254.x.x Ethernet
    // or when an active direct cable is classified as Public without direct-cable Firewall rules)
    let needs_direct_eth_help = app.physical_ethernets.iter().any(|e| e.is_apipa())
        || (app.eth_net_category.as_deref() == Some("Public")
            && app
                .physical_ethernets
                .iter()
                .any(|e| e.is_up && e.has_direct_ps2_ip())
            && !app.direct_fw_status.is_ok());

    if needs_direct_eth_help {
        theme::alert_frame(theme::COLOR_YELLOW).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(
                        "¿Conectás la PS2 por cable Ethernet directo? Tu placa Ethernet está en DHCP/APIPA o en Red Pública (Red no identificada).",
                    )
                    .strong()
                    .color(theme::COLOR_YELLOW),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Preparar cable directo (1 clic)").clicked() {
                        app.active_tab = ActiveTab::Settings;
                    }
                });
            });
        });
        ui.add_space(6.0);
    }

    // 2. Main 3-Column Cards: Conexión | Biblioteca | Configuración OPL
    ui.columns(3, |cols| {
        show_connection_card(&mut cols[0], app);
        show_library_card(&mut cols[1], app);
        show_opl_card(&mut cols[2], app);
    });

    ui.add_space(8.0);

    // 3. Write Mode Toggle + Quick Controls Strip
    theme::card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Escritura (CFG / VMC):").strong());

            let allow = app.settings.allow_write;
            let toggle_btn = egui::Button::new(
                RichText::new(if allow { "ACTIVADO" } else { "DESACTIVADO" })
                    .strong()
                    .color(Color32::WHITE),
            )
            .fill(if allow {
                theme::COLOR_GREEN_DARK
            } else {
                theme::COLOR_YELLOW
            });

            if ui.add(toggle_btn).clicked() {
                app.apply_write_toggle(!allow);
            }

            if !allow {
                ui.label(
                    RichText::new("[!] Solo lectura: sin CFG ni VMC.")
                        .size(12.0)
                        .color(theme::COLOR_YELLOW),
                );
            } else {
                ui.label(
                    RichText::new("OPL puede guardar CFG y VMC.")
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                );
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Logs").clicked() {
                    open_in_explorer(&app.log_mgr.log_file_path);
                }
                if ui.button("Diagnóstico").clicked() {
                    app.active_tab = ActiveTab::Diagnostics;
                    app.trigger_diagnostics();
                }
                if ui.button("Carpeta VMC").clicked() {
                    open_in_explorer(&app.settings.games_root.join("VMC"));
                }
                if ui.button("Carpeta juegos").clicked() {
                    open_in_explorer(&app.settings.games_root);
                }
            });
        });
    });

    ui.add_space(8.0);

    // 4. Real-Time Integrated Log Console
    views::console::show(ui, app);
}

fn show_connection_card(ui: &mut Ui, app: &mut Ps2OplApp) {
    theme::card_frame().show(ui, |ui| {
        ui.set_min_height(242.0);
        let card_inner_w = ui.available_width();
        ui.horizontal(|ui| {
            ui.label(RichText::new("CONEXIÓN Y RED").strong().color(theme::PS2_CYAN));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Actualizar red").clicked() {
                    app.trigger_network_refresh(true);
                    app.trigger_firewall_check(false);
                }
            });
        });
        ui.separator();

        // Adapter Selector
        let selected_label = app
            .selected_adapter()
            .map(|a| a.display_title())
            .unwrap_or_else(|| "Sin adaptador LAN".to_string());

        let adapters_clone = app.adapters.clone();
        let mut chosen_id: Option<Option<String>> = None;

        egui::ComboBox::from_id_salt("adapter_selector")
            .selected_text(selected_label)
            .width((card_inner_w - 4.0).max(160.0))
            .show_ui(ui, |ui| {
                let is_auto = app.settings.preferred_adapter_id.is_none();
                if ui
                    .selectable_label(is_auto, "Automático (Prioridad: Ethernet -> Wi-Fi)")
                    .clicked()
                {
                    chosen_id = Some(None);
                }
                for a in &adapters_clone {
                    let is_sel = app.settings.preferred_adapter_id.as_deref() == Some(&a.id);
                    if ui.selectable_label(is_sel, a.display_title()).clicked() {
                        chosen_id = Some(Some(a.id.clone()));
                    }
                }
            });

        if let Some(new_pref) = chosen_id {
            app.settings.preferred_adapter_id = new_pref;
            let _ = app.paths.save_settings(&app.settings);
            if app.is_server_running() {
                app.stop_server();
                app.start_server();
            }
        }

        ui.add_space(4.0);

        let (conn_type, ip_str) = match app.selected_adapter() {
            Some(a) if a.is_up => (
                format!("{} (Conectado · {})", a.kind.label(), a.speed_label()),
                a.ipv4.to_string(),
            ),
            Some(a) => (
                format!("{} (Sin enlace / PS2 apagada)", a.kind.label()),
                a.ipv4.to_string(),
            ),
            None => ("Desconectado".to_string(), "-".to_string()),
        };

        let motor_summary = match app.settings.server_mode {
            ps2opl_sys::settings::ServerMode::Dual => format!(
                "Dual (UDP {} + TCP {})",
                app.settings.udpfs_port, app.settings.smb_port
            ),
            ps2opl_sys::settings::ServerMode::UdpfsOnly => {
                format!("Solo UDPFS (UDP {})", app.settings.udpfs_port)
            }
            ps2opl_sys::settings::ServerMode::SmbOnly => {
                format!("Solo SMBv1 (TCP {})", app.settings.smb_port)
            }
        };

        let val_col_w = (card_inner_w - 102.0).max(120.0);

        egui::Grid::new("conn_grid")
            .num_columns(2)
            .spacing([10.0, 4.0])
            .max_col_width(val_col_w)
            .show(ui, |ui| {
                ui.label(RichText::new("Conexión:").color(theme::TEXT_MUTED));
                ui.add(egui::Label::new(RichText::new(conn_type).strong()).truncate());
                ui.end_row();

                ui.label(RichText::new("IP de la PC:").color(theme::TEXT_MUTED));
                ui.label(RichText::new(ip_str).monospace().strong().color(theme::PS2_CYAN));
                ui.end_row();

                ui.label(RichText::new("Motor / Puertos:").color(theme::TEXT_MUTED));
                ui.add(egui::Label::new(motor_summary).truncate());
                ui.end_row();

                ui.label(RichText::new("Firewall:").color(theme::TEXT_MUTED));
                let fw_ok = app.firewall_status.is_ok();
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(app.firewall_status.label()).color(if fw_ok {
                            theme::COLOR_GREEN
                        } else {
                            theme::COLOR_YELLOW
                        }),
                    );
                    if !fw_ok && ui.small_button("Configurar").clicked() {
                        app.trigger_configure_firewall();
                    }
                });
                ui.end_row();

                ui.label(RichText::new("Estado PS2:").color(theme::TEXT_MUTED));
                match &app.server_state {
                    ServerState::Ps2Connected(ip) => {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("Conectada ({})", ip))
                                    .strong()
                                    .color(theme::COLOR_GREEN),
                            )
                            .truncate(),
                        );
                    }
                    ServerState::Listening => {
                        ui.label(RichText::new("Esperando conexión OPL").color(theme::TEXT_MUTED));
                    }
                    _ => {
                        ui.label(RichText::new("Servidor detenido").color(theme::COLOR_GRAY));
                    }
                }
                ui.end_row();
            });

        // Live transfer metrics + Peak MB/s when running (clean 2-line layout, never overflows)
        if let Some(ref m) = app.last_metrics {
            ui.add_space(6.0);
            ui.separator();
            let secs = m.uptime.as_secs();
            let uptime_str = format!("{:02}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{:.2} MB/s  ·  Pico: {:.2} MB/s",
                        app.transfer_speed_bps / 1_048_576.0,
                        app.peak_speed_bps / 1_048_576.0,
                    ))
                    .size(11.5)
                    .monospace()
                    .strong()
                    .color(theme::PS2_CYAN),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if app.peak_speed_bps > 0.0 && ui.small_button("Reset pico").clicked() {
                        app.peak_speed_bps = 0.0;
                    }
                });
            });
            ui.add(
                egui::Label::new(
                    RichText::new(format!(
                        "Leído: {} · Escrito: {} · Req: {} · {}",
                        format_bytes(m.bytes_read),
                        format_bytes(m.bytes_written),
                        m.requests_processed,
                        uptime_str
                    ))
                    .size(11.0)
                    .monospace()
                    .color(theme::TEXT_MUTED),
                )
                .truncate(),
            );
        }
    });
}

fn show_library_card(ui: &mut Ui, app: &mut Ps2OplApp) {
    theme::card_frame().show(ui, |ui| {
        ui.set_min_height(242.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("BIBLIOTECA DE JUEGOS").strong().color(theme::PS2_CYAN));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Actualizar").clicked() {
                    app.trigger_library_scan(true);
                }
            });
        });
        ui.separator();

        ui.add(
            egui::Label::new(
                RichText::new(app.settings.games_root.display().to_string())
                    .monospace()
                    .size(12.5)
                    .color(theme::TEXT_PRIMARY),
            )
            .truncate(),
        );

        ui.add_space(4.0);

        if let Some(ref lib) = app.library {
            let disk_color = if lib.disk_status.is_ok() {
                theme::COLOR_GREEN
            } else {
                theme::COLOR_RED
            };
            ui.label(RichText::new(format!("Disco: {}", lib.disk_status.label())).size(12.5).color(disk_color));

            ui.add_space(6.0);
            egui::Grid::new("lib_stats_grid")
                .num_columns(2)
                .spacing([14.0, 4.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("Juegos totales:").color(theme::TEXT_MUTED));
                    ui.label(RichText::new(lib.total_games.to_string()).strong().size(15.0));
                    ui.end_row();

                    ui.label(RichText::new("ISO DVD / CD:").color(theme::TEXT_MUTED));
                    ui.label(format!("{} DVD  ·  {} CD", lib.dvd_count, lib.cd_count));
                    ui.end_row();

                    ui.label(RichText::new("VMC / CFG:").color(theme::TEXT_MUTED));
                    ui.label(format!("{} tarjetas VMC  ·  {} CFG", lib.vmc_count, lib.cfg_count));
                    ui.end_row();

                    ui.label(RichText::new("Espacio juegos:").color(theme::TEXT_MUTED));
                    let free_str = lib
                        .volume_info
                        .as_ref()
                        .map(|v| format!(" (Libre: {})", format_bytes(v.free_bytes)))
                        .unwrap_or_default();
                    ui.label(format!("{}{}", format_bytes(lib.games_bytes), free_str));
                    ui.end_row();
                });
        } else {
            ui.label(RichText::new("Escaneando biblioteca...").color(theme::TEXT_MUTED));
        }

        ui.add_space(8.0);
        if ui
            .add(
                egui::Button::new("Seleccionar carpeta de juegos")
                    .min_size(egui::vec2(ui.available_width(), 30.0)),
            )
            .clicked()
        {
            app.pick_games_folder();
        }
    });
}

fn show_opl_card(ui: &mut Ui, app: &mut Ps2OplApp) {
    let opl = app.opl_view();
    theme::card_frame().show(ui, |ui| {
        ui.set_min_height(242.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("CONFIGURACIÓN OPL").strong().color(theme::PS2_CYAN));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Guía paso a paso").clicked() {
                    app.active_tab = ActiveTab::OplGuide;
                }
            });
        });
        ui.separator();

        if app.settings.server_mode.uses_udpfs() {
            ui.add(
                egui::Label::new(
                    RichText::new(format!(
                        "UDPFS Ultra-Rápido: Auto-descubrimiento en UDP {} (sin IP)",
                        app.settings.udpfs_port
                    ))
                    .size(12.0)
                    .strong()
                    .color(theme::COLOR_GREEN),
                )
                .wrap(),
            );
            ui.add_space(3.0);
        }

        let mut copy_req: Option<(String, &'static str)> = None;

        egui::Grid::new("opl_params_grid")
            .num_columns(3)
            .spacing([8.0, 5.0])
            .show(ui, |ui| {
                let rows = [
                    ("PS2 Server IP:", opl.server_ip.clone(), "IP del servidor"),
                    ("SMB Port:", opl.smb_port.to_string(), "Puerto SMB"),
                    ("Share:", opl.share.clone(), "Recurso compartido"),
                    ("Username:", opl.username.clone(), "Usuario"),
                    ("Password:", opl.password_display.clone(), "Password"),
                ];
                for (label, value, copy_label) in rows {
                    ui.label(RichText::new(label).color(theme::TEXT_MUTED));
                    ui.label(RichText::new(&value).monospace().strong());
                    if label != "Password:" {
                        if ui.small_button("Copiar").clicked() {
                            copy_req = Some((value, copy_label));
                        }
                    } else {
                        ui.label(RichText::new("Dejar vacío").size(11.5).color(theme::TEXT_MUTED));
                    }
                    ui.end_row();
                }
            });

        ui.add_space(6.0);
        if ui
            .add(
                egui::Button::new(
                    RichText::new("Copiar toda la configuración OPL").color(Color32::WHITE),
                )
                .fill(theme::PS2_BLUE)
                .min_size(egui::vec2(ui.available_width(), 30.0)),
            )
            .clicked()
        {
            copy_req = Some((opl.full_clipboard_text(), "Configuración OPL completa"));
        }

        if let Some((text, label)) = copy_req {
            app.copy_to_clipboard(&text, label);
        }
    });
}
