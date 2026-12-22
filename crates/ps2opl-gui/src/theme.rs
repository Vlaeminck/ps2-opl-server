use egui::{Color32, CornerRadius, FontFamily, FontId, Frame, Margin, Stroke, TextStyle, Visuals};

// PlayStation 2 inspired dark palette
pub const BG_CANVAS: Color32 = Color32::from_rgb(11, 15, 23);
pub const BG_CARD: Color32 = Color32::from_rgb(19, 26, 38);
pub const BG_CARD_ALT: Color32 = Color32::from_rgb(24, 33, 48);
pub const BG_CONSOLE: Color32 = Color32::from_rgb(7, 10, 16);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(38, 52, 74);

pub const PS2_BLUE: Color32 = Color32::from_rgb(0, 112, 209);
pub const PS2_CYAN: Color32 = Color32::from_rgb(0, 194, 255);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(236, 242, 248);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(148, 163, 184);

pub const COLOR_GREEN: Color32 = Color32::from_rgb(34, 197, 94);
pub const COLOR_GREEN_DARK: Color32 = Color32::from_rgb(21, 128, 61);
pub const COLOR_YELLOW: Color32 = Color32::from_rgb(245, 158, 11);
pub const COLOR_RED: Color32 = Color32::from_rgb(239, 68, 68);
pub const COLOR_RED_DARK: Color32 = Color32::from_rgb(185, 28, 28);
pub const COLOR_INFO: Color32 = Color32::from_rgb(56, 189, 248);
pub const COLOR_GRAY: Color32 = Color32::from_rgb(100, 116, 139);

pub fn apply_ps2_dark_theme(ctx: &egui::Context) {
    load_windows_fonts(ctx);

    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG_CANVAS;
    visuals.window_fill = BG_CARD;
    visuals.extreme_bg_color = BG_CONSOLE;
    visuals.faint_bg_color = BG_CARD_ALT;

    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = BG_CARD_ALT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(7);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(32, 46, 68);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, PS2_CYAN);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(7);

    visuals.widgets.active.bg_fill = PS2_BLUE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, PS2_CYAN);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(7);

    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(0, 112, 209, 120);
    visuals.selection.stroke = Stroke::new(1.0_f32, PS2_CYAN);

    ctx.options_mut(|o| o.theme_preference = egui::ThemePreference::Dark);
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Light, visuals.clone());
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 7.0);
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(20.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Body,
        FontId::new(14.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(14.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(12.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(13.0, FontFamily::Monospace),
    );
    ctx.set_style(style);
}

fn load_windows_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    if let Ok(segoe) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts.font_data.insert(
            "segoe_ui".to_owned(),
            std::sync::Arc::new(egui::FontData::from_owned(segoe)),
        );
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
            fam.insert(0, "segoe_ui".to_owned());
        }
    }
    if let Ok(consolas) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts.font_data.insert(
            "consolas".to_owned(),
            std::sync::Arc::new(egui::FontData::from_owned(consolas)),
        );
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
            fam.insert(0, "consolas".to_owned());
        }
    }
    ctx.set_fonts(fonts);
}

pub fn card_frame() -> Frame {
    Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
}

pub fn console_frame() -> Frame {
    Frame::new()
        .fill(BG_CONSOLE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
}

pub fn alert_frame(accent: Color32) -> Frame {
    let fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 26);
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, accent))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
}

pub fn build_window_icon() -> egui::IconData {
    let size = 64u32;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    let fsize = size as f32;
    for y in 0..size {
        for x in 0..size {
            let nx = (x as f32 + 0.5) / fsize;
            let ny = (y as f32 + 0.5) / fsize;
            let dx = (nx - 0.5).abs();
            let dy = (ny - 0.5).abs();
            let r = 0.22;
            let cx = (dx - (0.46 - r)).max(0.0);
            let cy = (dy - (0.46 - r)).max(0.0);
            let dist = cx.hypot(cy);
            if dist > r {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let alpha = if dist < r - 0.02 {
                255
            } else {
                (((r - dist) / 0.02).clamp(0.0, 1.0) * 255.0) as u8
            };
            let (cr, cg, cb) = if (0.20..=0.26).contains(&ny) && (0.18..=0.82).contains(&nx) {
                (0u8, 194u8, 255u8)
            } else if (0.74..=0.80).contains(&ny) && (0.18..=0.82).contains(&nx) {
                (0u8, 112u8, 209u8)
            } else {
                let d_center = (nx - 0.5).hypot(ny - 0.5);
                let in_ring = (0.19..=0.23).contains(&d_center);
                let in_tri = (0.42..=0.63).contains(&nx) && (ny - 0.5).abs() <= (0.63 - nx) * 0.62;
                if in_tri {
                    (240, 248, 255)
                } else if in_ring {
                    (0, 168, 255)
                } else {
                    (
                        (11.0 + 10.0 * ny) as u8,
                        (16.0 + 24.0 * ny) as u8,
                        (28.0 + 52.0 * ny) as u8,
                    )
                }
            };
            rgba.extend_from_slice(&[cr, cg, cb, alpha]);
        }
    }
    egui::IconData {
        rgba,
        width: size,
        height: size,
    }
}
