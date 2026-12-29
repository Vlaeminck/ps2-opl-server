use egui::{Color32, RichText, Ui};
use ps2opl_sys::fs_manager::open_in_explorer;
use ps2opl_sys::settings::ServerMode;

use crate::app::Ps2OplApp;
use crate::theme;

pub fn show(ui: &mut Ui, app: &mut Ps2OplApp) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        theme::card_frame().show(ui, |ui| {
            ui.label(
                RichText::new("CONFIGURACIÓN DE LA APLICACIÓN Y MOTORES DE RED")
                    .size(18.0)
                    .strong()
                    .color(theme::PS2_CYAN),
            );
            ui.label(
                RichText::new(
                    "Modo Dual ejecuta simultáneamente UDPFS (máxima velocidad sin configurar IP) y SMBv1 (compatible con cualquier OPL clásico).",
                )
                .color(theme::TEXT_MUTED),
            );
            ui.separator();

            egui::Grid::new("settings_form")
                .num_columns(2)
                .spacing([18.0, 10.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("Modo de servidor:").strong());
                    egui::ComboBox::from_id_salt("server_mode_combo")
                        .selected_text(app.draft_mode.label())
                        .width(340.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut app.draft_mode,
                                ServerMode::Dual,
                                ServerMode::Dual.label(),
                            );
                            ui.selectable_value(
                                &mut app.draft_mode,
                                ServerMode::UdpfsOnly,
                                ServerMode::UdpfsOnly.label(),
                            );
                            ui.selectable_value(
                                &mut app.draft_mode,
                                ServerMode::SmbOnly,
                                ServerMode::SmbOnly.label(),
                            );
                        });
                    ui.end_row();

                    ui.label(RichText::new("Puerto UDP UDPFS (Ultra-Rápido):").strong());
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut app.draft_udpfs_port).desired_width(100.0));
                        ui.label(
                            RichText::new("Estándar PS2 UDPFS: 62966 (0xF5F6, no cambiar salvo necesidad)")
                                .size(12.0)
                                .color(theme::TEXT_MUTED),
                        );
                    });
                    ui.end_row();

                    ui.label(RichText::new("Puerto TCP SMBv1:").strong());
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut app.draft_port).desired_width(100.0));
                        ui.label(
                            RichText::new("Predeterminado: 1024 (alternativa sugerida si está reservado: 1111)")
                                .size(12.0)
                                .color(theme::TEXT_MUTED),
                        );
                    });
                    ui.end_row();

                    ui.label(RichText::new("Nombre del recurso (Share):").strong());
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut app.draft_share).desired_width(160.0));
                        ui.label(
                            RichText::new("Debe coincidir exactamente con el campo Share de OPL (por defecto: games)")
                                .size(12.0)
                                .color(theme::TEXT_MUTED),
                        );
                    });
                    ui.end_row();

                    ui.label(RichText::new("Usuario mostrado en guía OPL:").strong());
                    ui.add(egui::TextEdit::singleline(&mut app.draft_user).desired_width(160.0));
                    ui.end_row();

                    ui.label(RichText::new("Restringir solo a red local (LAN):").strong());
                    ui.checkbox(
                        &mut app.draft_restrict_lan,
                        "Bloquear conexiones fuera de la subred local (recomendado por seguridad SMBv1)",
                    );
                    ui.end_row();

                    ui.label(RichText::new("Limitar a IP específica de PS2 (opcional):").strong());
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut app.draft_ps2_ip)
                                .hint_text("Ej. 192.168.0.10 (vacío = toda la subred LAN)")
                                .desired_width(240.0),
                        );
                    });
                    ui.end_row();

                    ui.label(RichText::new("Límite de líneas en consola:").strong());
                    ui.add(egui::TextEdit::singleline(&mut app.draft_max_lines).desired_width(100.0));
                    ui.end_row();
                });

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let save_btn = egui::Button::new(
                    RichText::new("Guardar y aplicar cambios")
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(theme::PS2_BLUE)
                .min_size(egui::vec2(220.0, 34.0));

                if ui.add(save_btn).clicked() {
                    let parsed_port = app.draft_port.trim().parse::<u16>();
                    let parsed_udpfs = app.draft_udpfs_port.trim().parse::<u16>();
                    let parsed_lines = app.draft_max_lines.trim().parse::<usize>();
                    let ps2_ip_clean = app.draft_ps2_ip.trim().to_string();
                    let ps2_ip_valid = ps2_ip_clean.is_empty()
                        || ps2_ip_clean.parse::<std::net::Ipv4Addr>().is_ok();

                    match (parsed_port, parsed_udpfs, parsed_lines, ps2_ip_valid) {
                        (Ok(port), Ok(uport), Ok(lines), true)
                            if port >= 1 && uport >= 1 && !app.draft_share.trim().is_empty() =>
                        {
                            let ports_changed = app.settings.smb_port != port
                                || app.settings.udpfs_port != uport
                                || app.settings.server_mode != app.draft_mode;
                            app.settings.server_mode = app.draft_mode;
                            app.settings.smb_port = port;
                            app.settings.udpfs_port = uport;
                            app.settings.share_name = app.draft_share.trim().to_string();
                            app.settings.username = if app.draft_user.trim().is_empty() {
                                "guest".to_string()
                            } else {
                                app.draft_user.trim().to_string()
                            };
                            app.settings.restrict_to_lan = app.draft_restrict_lan;
                            app.settings.allowed_ps2_ip = if ps2_ip_clean.is_empty() {
                                None
                            } else {
                                Some(ps2_ip_clean)
                            };
                            app.settings.max_log_lines = lines.clamp(100, 20000);

                            if let Err(e) = app.paths.save_settings(&app.settings) {
                                app.set_toast(format!("Error guardando configuración: {}", e), theme::COLOR_RED);
                            } else {
                                app.set_toast("Configuración guardada correctamente.", theme::COLOR_GREEN);
                                if ports_changed {
                                    app.trigger_firewall_check(true);
                                }
                                if app.is_server_running() {
                                    app.stop_server();
                                    app.start_server();
                                }
                            }
                        }
                        (_, _, _, false) => {
                            app.set_toast(
                                "La IP de PS2 ingresada no es una dirección IPv4 válida (ej. 192.168.0.10).",
                                theme::COLOR_RED,
                            );
                        }
                        _ => {
                            app.set_toast(
                                "Revisá que los puertos (1-65535), el nombre de recurso y el límite de líneas sean válidos.",
                                theme::COLOR_RED,
                            );
                        }
                    }
                }

                if ui.button("Configurar Firewall para este puerto (UAC)").clicked() {
                    app.trigger_configure_firewall();
                }
            });
        });

        ui.add_space(10.0);

        // Direct Ethernet Cable PC <-> PS2 (1-click UAC opt-in card)
        theme::card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("CABLE ETHERNET DIRECTO PC ↔ PS2 (1 CLIC · OPCIONAL)")
                        .strong()
                        .color(theme::PS2_CYAN),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Actualizar placas").clicked() {
                        app.trigger_network_refresh(false);
                        app.trigger_firewall_check(false);
                    }
                });
            });
            ui.label(
                RichText::new(
                    "Usá esta opción únicamente si conectás tu PS2 directo al puerto Ethernet de esta PC (sin router). Si conectás PS2 y PC a un router, no hace falta tocar nada.",
                )
                .size(12.5)
                .color(theme::TEXT_MUTED),
            );
            ui.separator();

            if app.physical_ethernets.is_empty() {
                ui.label(
                    RichText::new("No se detectó ninguna placa Ethernet física en esta PC.")
                        .color(theme::COLOR_YELLOW),
                );
            } else {
                let eths = app.physical_ethernets.clone();
                let current_name = app
                    .selected_direct_eth
                    .clone()
                    .unwrap_or_else(|| eths[0].friendly_name.clone());
                let current_eth = eths
                    .iter()
                    .find(|e| e.friendly_name == current_name)
                    .unwrap_or(&eths[0])
                    .clone();

                let mut newly_picked: Option<String> = None;

                egui::Grid::new("direct_eth_grid")
                    .num_columns(2)
                    .spacing([18.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Adaptador Ethernet:").strong());
                        egui::ComboBox::from_id_salt("direct_eth_combo")
                            .selected_text(current_eth.display_label())
                            .width(420.0)
                            .show_ui(ui, |ui| {
                                for e in &eths {
                                    let sel = e.friendly_name == current_eth.friendly_name;
                                    if ui.selectable_label(sel, e.display_label()).clicked() {
                                        newly_picked = Some(e.friendly_name.clone());
                                    }
                                }
                            });
                        ui.end_row();

                        ui.label(RichText::new("Hardware:").color(theme::TEXT_MUTED));
                        ui.label(
                            RichText::new(&current_eth.description)
                                .size(12.5)
                                .color(theme::TEXT_MUTED),
                        );
                        ui.end_row();

                        ui.label(RichText::new("Estado IP / Perfil:").strong());
                        let ip_ok = current_eth.has_direct_ps2_ip();
                        let fw_direct_ok = app.direct_fw_status.is_ok();
                        let cat_label = match app.eth_net_category.as_deref() {
                            Some("Private") => "Perfil Windows: Privada",
                            Some("Public") => "Perfil Windows: Pública (Red no identificada)",
                            Some("DomainAuthenticated") => "Perfil Windows: Dominio",
                            Some(other) => other,
                            None => "Sin enlace activo (PS2 apagada)",
                        };

                        if ip_ok && fw_direct_ok {
                            ui.label(
                                RichText::new(format!(
                                    "Listo para cable directo (192.168.0.2/24 + Firewall cable directo activo · {})",
                                    cat_label
                                ))
                                .strong()
                                .color(theme::COLOR_GREEN),
                            );
                        } else if ip_ok {
                            ui.label(
                                RichText::new(format!(
                                    "IP 192.168.0.2/24 lista · Falta regla de Firewall para Red Pública/No identificada ({})",
                                    cat_label
                                ))
                                .color(theme::COLOR_YELLOW),
                            );
                        } else {
                            ui.label(
                                RichText::new(format!(
                                    "{} · Necesita IP fija 192.168.0.2/24 para cable directo",
                                    current_eth.status_summary()
                                ))
                                .color(theme::COLOR_YELLOW),
                            );
                        }
                        ui.end_row();
                    });

                if let Some(name) = newly_picked {
                    app.selected_direct_eth = Some(name);
                    app.trigger_network_refresh(false);
                }

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let setup_btn = egui::Button::new(
                        RichText::new(if app.direct_eth_busy {
                            "Aplicando cambios..."
                        } else {
                            "Configurar cable directo (192.168.0.2 · UAC)"
                        })
                        .strong()
                        .color(Color32::WHITE),
                    )
                    .fill(theme::COLOR_GREEN_DARK)
                    .min_size(egui::vec2(310.0, 34.0));

                    if ui.add_enabled(!app.direct_eth_busy, setup_btn).clicked() {
                        app.trigger_configure_direct_ethernet(current_eth.friendly_name.clone());
                    }

                    let restore_btn = egui::Button::new("Restaurar DHCP (automático · UAC)")
                        .min_size(egui::vec2(230.0, 34.0));

                    if ui.add_enabled(!app.direct_eth_busy, restore_btn).clicked() {
                        app.trigger_restore_ethernet_dhcp(current_eth.friendly_name.clone());
                    }
                });

                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Qué hace este botón (1 solo permiso UAC): asigna IP fija 192.168.0.2 / 255.255.255.0 sin puerta de enlace al adaptador elegido, pasa el perfil a Red Privada si el cable está activo y crea reglas de Firewall estrictas (solo IP local 192.168.0.2 y subred 192.168.0.0/24) para que 'Red no identificada (Pública)' nunca bloquee a tu PS2. Nunca toca tu Wi-Fi.",
                    )
                    .size(12.0)
                    .color(theme::TEXT_MUTED),
                );
            }
        });

        ui.add_space(10.0);

        // Storage & Security Info Card
        theme::card_frame().show(ui, |ui| {
            ui.label(
                RichText::new("SEGURIDAD Y ARCHIVOS DE CONFIGURACIÓN")
                    .strong()
                    .color(theme::PS2_CYAN),
            );
            ui.separator();
            ui.label(format!(
                "Modo de almacenamiento: {}",
                if app.paths.is_portable {
                    "Portable (junto al ejecutable)"
                } else {
                    "Estándar de Windows (%APPDATA%)"
                }
            ));
            ui.label(
                RichText::new(format!("Archivo de configuración: {}", app.paths.config_file.display()))
                    .monospace()
                    .size(12.5)
                    .color(theme::TEXT_MUTED),
            );
            ui.label(
                RichText::new(format!("Archivo de logs actual: {}", app.log_mgr.log_file_path.display()))
                    .monospace()
                    .size(12.5)
                    .color(theme::TEXT_MUTED),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Garantías de seguridad: PS2 OPL Server NO habilita SMBv1 en Windows, NO desactiva el firewall, NO crea usuarios de Windows y bloquea cualquier acceso fuera de la carpeta compartida.",
                )
                .size(12.5)
                .color(theme::COLOR_GREEN),
            );
            ui.add_space(6.0);
            if ui.button("Abrir carpeta de configuración y logs").clicked() {
                open_in_explorer(&app.paths.data_dir);
            }
        });
    });
}
