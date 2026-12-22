use egui::{Color32, RichText, Ui};
use ps2opl_sys::logging::{LogCategory, LogLevel, LogManager};

use crate::app::Ps2OplApp;
use crate::theme;

pub fn show(ui: &mut Ui, app: &mut Ps2OplApp) {
    theme::card_frame().show(ui, |ui| {
        // Console Header & Controls
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("CONSOLA EN TIEMPO REAL")
                    .strong()
                    .color(theme::PS2_CYAN),
            );
            ui.label(
                RichText::new(format!("({} líneas)", app.log_entries.len()))
                    .size(12.0)
                    .color(theme::TEXT_MUTED),
            );

            ui.separator();

            // Category filter dropdown
            let cat_label = app
                .filter_category
                .map(|c| c.as_str())
                .unwrap_or("TODAS");
            egui::ComboBox::from_id_salt("log_cat_filter")
                .selected_text(format!("Filtro: {}", cat_label))
                .width(120.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut app.filter_category, None, "TODAS");
                    for &cat in LogCategory::ALL {
                        ui.selectable_value(&mut app.filter_category, Some(cat), cat.as_str());
                    }
                });

            // Search box
            ui.add(
                egui::TextEdit::singleline(&mut app.search_query)
                    .hint_text("Buscar en logs...")
                    .desired_width(170.0),
            );

            ui.checkbox(&mut app.auto_scroll, "Auto-scroll");
            ui.checkbox(&mut app.show_debug_logs, "Debug");

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Exportar").clicked() {
                    if let Some(dest) = rfd::FileDialog::new()
                        .set_title("Exportar logs de PS2 OPL Server")
                        .set_file_name("ps2oplserver-logs.log")
                        .save_file()
                    {
                        let all: Vec<_> = app.log_entries.iter().cloned().collect();
                        match LogManager::export_entries(&dest, &all) {
                            Ok(()) => app.set_toast("Logs exportados correctamente.", theme::COLOR_GREEN),
                            Err(e) => app.set_toast(format!("Error exportando logs: {}", e), theme::COLOR_RED),
                        }
                    }
                }
                if ui.small_button("Copiar").clicked() {
                    let text: String = app
                        .log_entries
                        .iter()
                        .filter(|e| matches_filter(e, app.filter_category, &app.search_query, app.show_debug_logs))
                        .map(|e| e.format_file_line())
                        .collect::<Vec<_>>()
                        .join("\n");
                    app.copy_to_clipboard(&text, "Logs");
                }
                if ui.small_button("Limpiar").clicked() {
                    app.log_entries.clear();
                }
            });
        });

        ui.add_space(6.0);

        // Terminal-style scrollable log area
        let avail_h = ui.available_height().max(170.0);
        theme::console_frame().show(ui, |ui| {
            ui.set_min_height(avail_h - 20.0);
            egui::ScrollArea::vertical()
                .id_salt("realtime_console_scroll")
                .auto_shrink([false, false])
                .stick_to_bottom(app.auto_scroll)
                .show(ui, |ui| {
                    let query_lower = app.search_query.to_lowercase();
                    let mut shown = 0usize;
                    for entry in &app.log_entries {
                        if !matches_filter(entry, app.filter_category, &query_lower, app.show_debug_logs) {
                            continue;
                        }
                        shown += 1;
                        let color = level_color(entry.level);
                        ui.label(
                            RichText::new(entry.format_console_line())
                                .monospace()
                                .size(12.5)
                                .color(color),
                        );
                    }
                    if shown == 0 {
                        ui.label(
                            RichText::new("Sin eventos que coincidan con el filtro actual.")
                                .monospace()
                                .size(12.5)
                                .color(theme::COLOR_GRAY),
                        );
                    }
                });
        });
    });
}

fn matches_filter(
    entry: &ps2opl_sys::logging::LogEntry,
    cat: Option<LogCategory>,
    query_lower: &str,
    show_debug: bool,
) -> bool {
    if !show_debug && entry.level == LogLevel::Debug {
        return false;
    }
    if let Some(c) = cat {
        if entry.category != c {
            return false;
        }
    }
    if !query_lower.is_empty() {
        let line = entry.format_console_line().to_lowercase();
        if !line.contains(query_lower) {
            return false;
        }
    }
    true
}

fn level_color(level: LogLevel) -> Color32 {
    match level {
        LogLevel::Success => theme::COLOR_GREEN,
        LogLevel::Warn => theme::COLOR_YELLOW,
        LogLevel::Error => theme::COLOR_RED,
        LogLevel::Info => theme::COLOR_INFO,
        LogLevel::Debug => theme::COLOR_GRAY,
    }
}
