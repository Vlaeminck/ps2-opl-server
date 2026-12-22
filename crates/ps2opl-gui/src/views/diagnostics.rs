use egui::{Color32, RichText, Ui};
use ps2opl_sys::diagnostics::CheckState;

use crate::app::Ps2OplApp;
use crate::theme;

pub fn show(ui: &mut Ui, app: &mut Ps2OplApp) {
    theme::card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("DIAGNÓSTICO AUTOMÁTICO DE CONEXIÓN")
                        .size(18.0)
                        .strong()
                        .color(theme::PS2_CYAN),
                );
                ui.label(
                    RichText::new(
                        "Comprueba red, IPv4, carpeta de juegos, lectura/escritura, puerto TCP, firewall, servidor SMBv1, lectura de ISO y estado real de la PS2.",
                    )
                    .color(theme::TEXT_MUTED),
                );
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let run_btn = egui::Button::new(
                    RichText::new(if app.diagnostics_running {
                        "Analizando..."
                    } else {
                        "DIAGNOSTICAR CONEXIÓN"
                    })
                    .strong()
                    .color(Color32::WHITE),
                )
                .fill(theme::PS2_BLUE)
                .min_size(egui::vec2(210.0, 36.0));

                if ui.add_enabled(!app.diagnostics_running, run_btn).clicked() {
                    app.trigger_diagnostics();
                }

                if let Some(ref rep) = app.diagnostics {
                    let txt = rep.format_text();
                    if ui.button("Copiar informe").clicked() {
                        app.copy_to_clipboard(&txt, "Informe de diagnóstico");
                    }
                }
            });
        });
    });

    ui.add_space(10.0);

    egui::ScrollArea::vertical().show(ui, |ui| {
        let Some(report) = app.diagnostics.clone() else {
            theme::card_frame().show(ui, |ui| {
                ui.label(
                    RichText::new("Presioná 'DIAGNOSTICAR CONEXIÓN' para ejecutar las 11 comprobaciones reales.")
                        .color(theme::TEXT_MUTED),
                );
            });
            return;
        };

        for item in &report.items {
            let color = match item.state {
                CheckState::Ok => theme::COLOR_GREEN,
                CheckState::Warning => theme::COLOR_YELLOW,
                CheckState::Error => theme::COLOR_RED,
                CheckState::Waiting => theme::COLOR_INFO,
            };

            theme::card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(item.state.tag())
                            .monospace()
                            .strong()
                            .size(14.0)
                            .color(color),
                    );
                    ui.label(RichText::new(&item.title).strong().size(14.5));
                });
                ui.label(&item.detail);

                if let Some(ref sol) = item.solution {
                    ui.add_space(4.0);
                    theme::alert_frame(color).show(ui, |ui| {
                        ui.label(RichText::new(format!("Solución: {}", sol)).size(13.0));
                    });
                }

                // Helpful 1-click actions for common issues
                if item.state == CheckState::Error && item.title.contains("Firewall") {
                    ui.add_space(4.0);
                    if ui.button("Configurar Firewall ahora (UAC)").clicked() {
                        app.trigger_configure_firewall();
                    }
                }
                if item.state == CheckState::Error && item.title.contains("Carpeta") {
                    ui.add_space(4.0);
                    if ui.button("Seleccionar carpeta de juegos").clicked() {
                        app.pick_games_folder();
                    }
                }
            });
            ui.add_space(6.0);
        }
    });
}
