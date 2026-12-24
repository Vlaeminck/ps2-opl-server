use egui::{Color32, RichText, Ui};
use ps2opl_sys::opl_assistant::opl_setup_steps;

use crate::app::Ps2OplApp;
use crate::theme;

pub fn show(ui: &mut Ui, app: &mut Ps2OplApp) {
    let opl = app.opl_view();

    egui::ScrollArea::vertical().show(ui, |ui| {
        theme::card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("GUÍA DE CONFIGURACIÓN INICIAL DE OPEN PS2 LOADER (OPL)")
                            .size(18.0)
                            .strong()
                            .color(theme::PS2_CYAN),
                    );
                    ui.label(
                        RichText::new(
                            "Esta configuración se realiza una sola vez en tu PlayStation 2. El programa nunca modifica tu consola automáticamente.",
                        )
                        .color(theme::TEXT_MUTED),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                        egui::Button::new(
                            RichText::new("Copiar datos OPL").color(Color32::WHITE),
                        )
                        .fill(theme::PS2_BLUE),
                        )
                        .clicked()
                    {
                        app.copy_to_clipboard(&opl.full_clipboard_text(), "Datos OPL");
                    }
                });
            });
        });

        ui.add_space(10.0);

        // Ultra-Speed UDPFS Mode Callout
        theme::alert_frame(theme::COLOR_GREEN).show(ui, |ui| {
            ui.label(
                RichText::new("MODO ULTRA-RÁPIDO UDPFS (5.5 a 10 MB/s — Sin configurar IP)")
                    .strong()
                    .size(15.0)
                    .color(theme::COLOR_GREEN),
            );
            ui.label(
                "Si usás nuestra compilación OPNPS2LD-PS2OPLServer.ELF (o RiptOPL / Neutrino con UDPFS), solo activá UDPFS en Settings de OPL y presioná INICIAR SERVIDOR en esta PC: la PS2 descubre el servidor automáticamente por broadcast en UDP 62966 y carga directo desde C:\\PS2SMB con hasta 3x-5x más velocidad y menos RAM del IOP que SMBv1.",
            );
        });

        ui.add_space(10.0);

        // Visual Mock of OPL Network Config Screen with THIS PC's live values
        theme::card_frame().show(ui, |ui| {
            ui.label(
                RichText::new("VISTA DE REFERENCIA — PANTALLA 'NETWORK CONFIG' EN OPL")
                    .strong()
                    .color(theme::PS2_CYAN),
            );
            ui.separator();

            theme::console_frame().show(ui, |ui| {
                let preview = format!(
                    "  ┌───────────────────────────────────────────────────────────┐\n\
                     │                 OPL — Network config                      │\n\
                     ├───────────────────────────────────────────────────────────┤\n\
                     │  - PS2 -                                                  │\n\
                     │    IP address type :  Static (ej. 192.168.0.10) o DHCP    │\n\
                     │    Mask            :  255.255.255.0                       │\n\
                     │    Gateway         :  IP de tu router (ej. 192.168.0.1)   │\n\
                     │                                                           │\n\
                     │  - SMB Server -                                           │\n\
                     │    Address type    :  IP                                  │\n\
                     │    Address         :  {:<35} │\n\
                     │    Port            :  {:<35} │\n\
                     │    Share           :  {:<35} │\n\
                     │    User            :  {:<35} │\n\
                     │    Password        :  {:<35} │\n\
                     └───────────────────────────────────────────────────────────┘",
                    opl.server_ip,
                    opl.smb_port,
                    opl.share,
                    opl.username,
                    "(dejar completamente vacío)"
                );
                ui.label(RichText::new(preview).monospace().size(13.0).color(theme::TEXT_PRIMARY));
            });
        });

        ui.add_space(10.0);

        for step in opl_setup_steps() {
            theme::card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    egui::Frame::new()
                        .fill(theme::PS2_BLUE)
                        .corner_radius(egui::CornerRadius::same(14))
                        .inner_margin(egui::Margin::symmetric(10, 4))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("Paso {}", step.number))
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                        });
                    ui.label(RichText::new(step.title).strong().size(15.0));
                });
                ui.add_space(4.0);
                ui.label(step.details);
            });
            ui.add_space(6.0);
        }
    });
}
