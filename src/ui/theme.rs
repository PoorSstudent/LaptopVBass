use crate::model::{HealthLevel, ThemePreference};
use egui::{
    Align, Color32, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, Pos2, Rect,
    Response, Rounding, Sense, Stroke, Ui, Vec2, Visuals,
};
use std::path::Path;

pub const DEFAULT_ACCENT: Color32 = Color32::from_rgb(0x3B, 0x82, 0xF6);

#[derive(Clone, Copy, Debug)]
pub struct ThemeColors {
    pub dark: bool,
    pub bg: Color32,
    pub card: Color32,
    pub card_alt: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub text_subtle: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub accent_text: Color32,
    pub track_off: Color32,
    pub green: Color32,
    pub green_bg: Color32,
    pub orange: Color32,
    pub orange_bg: Color32,
    pub red: Color32,
    pub red_bg: Color32,
}

impl ThemeColors {
    pub fn build(dark: bool, raw_accent: Color32) -> Self {
        let accent = if dark {
            lift_accent_for_dark_bg(raw_accent)
        } else {
            raw_accent
        };
        let accent_text = readable_text_on(accent);
        if dark {
            Self {
                dark: true,
                bg: Color32::from_rgb(17, 19, 24),
                card: Color32::from_rgb(25, 28, 36),
                card_alt: Color32::from_rgb(33, 37, 48),
                border: Color32::from_rgb(46, 51, 64),
                text: Color32::from_rgb(240, 243, 248),
                text_muted: Color32::from_rgb(156, 166, 184),
                text_subtle: Color32::from_rgb(112, 122, 140),
                accent,
                accent_soft: Color32::from_rgba_unmultiplied(
                    accent.r(),
                    accent.g(),
                    accent.b(),
                    42,
                ),
                accent_text,
                track_off: Color32::from_rgb(56, 62, 76),
                green: Color32::from_rgb(34, 197, 94),
                green_bg: Color32::from_rgba_unmultiplied(34, 197, 94, 34),
                orange: Color32::from_rgb(245, 158, 11),
                orange_bg: Color32::from_rgba_unmultiplied(245, 158, 11, 36),
                red: Color32::from_rgb(239, 68, 68),
                red_bg: Color32::from_rgba_unmultiplied(239, 68, 68, 38),
            }
        } else {
            Self {
                dark: false,
                bg: Color32::from_rgb(244, 246, 250),
                card: Color32::from_rgb(255, 255, 255),
                card_alt: Color32::from_rgb(246, 248, 252),
                border: Color32::from_rgb(224, 229, 238),
                text: Color32::from_rgb(22, 26, 36),
                text_muted: Color32::from_rgb(92, 102, 119),
                text_subtle: Color32::from_rgb(138, 148, 166),
                accent,
                accent_soft: Color32::from_rgba_unmultiplied(
                    accent.r(),
                    accent.g(),
                    accent.b(),
                    28,
                ),
                accent_text,
                track_off: Color32::from_rgb(203, 210, 222),
                green: Color32::from_rgb(22, 163, 74),
                green_bg: Color32::from_rgba_unmultiplied(22, 163, 74, 26),
                orange: Color32::from_rgb(217, 119, 6),
                orange_bg: Color32::from_rgba_unmultiplied(217, 119, 6, 28),
                red: Color32::from_rgb(220, 38, 38),
                red_bg: Color32::from_rgba_unmultiplied(220, 38, 38, 26),
            }
        }
    }

    pub fn health_colors(&self, level: HealthLevel) -> (Color32, Color32) {
        match level {
            HealthLevel::Green => (self.green, self.green_bg),
            HealthLevel::Orange => (self.orange, self.orange_bg),
            HealthLevel::Red => (self.red, self.red_bg),
        }
    }
}

fn readable_text_on(bg: Color32) -> Color32 {
    let luma = 0.299 * bg.r() as f32 + 0.587 * bg.g() as f32 + 0.114 * bg.b() as f32;
    if luma > 165.0 {
        Color32::from_rgb(18, 22, 28)
    } else {
        Color32::WHITE
    }
}

/// Gently brighten dark Windows DWM accent colors in dark mode for crisp text/slider contrast.
fn lift_accent_for_dark_bg(c: Color32) -> Color32 {
    let luma = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    if luma >= 125.0 {
        return c;
    }
    let blend = ((135.0 - luma) / 135.0 * 0.42).clamp(0.0, 0.45);
    let mix = |v: u8| -> u8 { (v as f32 + (255.0 - v as f32) * blend).round().clamp(0.0, 255.0) as u8 };
    Color32::from_rgb(mix(c.r()), mix(c.g()), mix(c.b()))
}

/// Procedural crisp 32x32 RGBA window icon (minimalist rounded accent square with bass wave mark).
pub fn build_app_icon(accent: Color32) -> egui::IconData {
    let size: usize = 32;
    let mut rgba = vec![0u8; size * size * 4];
    let bg = lift_accent_for_dark_bg(accent);
    let fg = readable_text_on(bg);
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 + 0.5 - 16.0;
            let fy = y as f32 + 0.5 - 16.0;
            // Rounded square SDF (half-extent 13.5, corner radius 6.5)
            let qx = fx.abs() - 7.0;
            let qy = fy.abs() - 7.0;
            let dist = (qx.max(0.0).hypot(qy.max(0.0))) + qx.max(qy).min(0.0) - 6.5;
            let alpha = (0.5 - dist).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                continue;
            }
            // Crisp dual-bar minimalist bass pulse wave inside
            let nx = (x as f32 + 0.5) / 32.0;
            let wave_y = 16.0
                - 6.2 * ((nx - 0.18) * std::f32::consts::TAU * 1.45).sin()
                    * (-((nx - 0.50) * 3.2).powi(2)).exp();
            let on_wave = (nx >= 0.16 && nx <= 0.84) && ((y as f32 + 0.5) - wave_y).abs() <= 1.65;
            let c = if on_wave { fg } else { bg };
            let idx = (y * size + x) * 4;
            rgba[idx] = c.r();
            rgba[idx + 1] = c.g();
            rgba[idx + 2] = c.b();
            rgba[idx + 3] = (alpha * 255.0).round() as u8;
        }
    }
    egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}

pub fn resolve_accent_color() -> Color32 {
    if let Some((r, g, b)) = crate::audio::devices::detect_windows_accent_rgb() {
        // Avoid ultra-dark or ultra-washed accents that harm contrast.
        let luma = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
        if (35.0..=215.0).contains(&luma) {
            return Color32::from_rgb(r, g, b);
        }
    }
    DEFAULT_ACCENT
}

pub fn resolve_dark_mode(pref: ThemePreference) -> bool {
    match pref {
        ThemePreference::Dark => true,
        ThemePreference::Light => false,
        ThemePreference::System => crate::audio::devices::detect_windows_dark_mode(),
    }
}

/// Load Windows native Latin (`segoeui.ttf`), Monospace (`consola.ttf`), Symbol (`seguisym.ttf`),
/// and optionally CJK (`msyh.ttc` ~20 MB) fonts into egui.
/// Skipping `msyh.ttc` on pure-English setups saves ~35 MB RAM; calling again with `load_cjk = true`
/// upgrades fonts cleanly on the fly whenever Chinese UI or CJK device names appear.
pub fn setup_native_fonts(ctx: &egui::Context, load_cjk: bool) {
    let mut fonts = FontDefinitions::default();

    let latin_candidates = [
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\segoeuisl.ttf",
    ];
    for p in latin_candidates {
        if Path::new(p).exists() {
            if let Ok(bytes) = std::fs::read(p) {
                fonts
                    .font_data
                    .insert("win_latin".to_owned(), FontData::from_owned(bytes).into());
                fonts
                    .families
                    .entry(FontFamily::Proportional)
                    .or_default()
                    .insert(0, "win_latin".to_owned());
                break;
            }
        }
    }

    if load_cjk {
        let cjk_candidates = [
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\msyh.ttf",
            r"C:\Windows\Fonts\simhei.ttf",
        ];
        for p in cjk_candidates {
            if Path::new(p).exists() {
                if let Ok(bytes) = std::fs::read(p) {
                    fonts
                        .font_data
                        .insert("win_cjk".to_owned(), FontData::from_owned(bytes).into());
                    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
                    let insert_idx = if prop.first().map(|s| s.as_str()) == Some("win_latin") {
                        1
                    } else {
                        0
                    };
                    prop.insert(insert_idx, "win_cjk".to_owned());
                    fonts
                        .families
                        .entry(FontFamily::Monospace)
                        .or_default()
                        .push("win_cjk".to_owned());
                    break;
                }
            }
        }
    }

    // Native monospace Latin font (`consola.ttf`) so numeric readouts & diagnostics stay aligned without default_fonts.
    let mono_candidates = [
        r"C:\Windows\Fonts\consola.ttf",
        r"C:\Windows\Fonts\lucon.ttf",
    ];
    for p in mono_candidates {
        if Path::new(p).exists() {
            if let Ok(bytes) = std::fs::read(p) {
                fonts
                    .font_data
                    .insert("win_mono".to_owned(), FontData::from_owned(bytes).into());
                fonts
                    .families
                    .entry(FontFamily::Monospace)
                    .or_default()
                    .insert(0, "win_mono".to_owned());
                break;
            }
        }
    }

    // Native symbol font fallback so UI glyphs (⚙ ▶ ■ ← → ● ★) stay razor-sharp without default_fonts.
    let sym_candidates = [
        r"C:\Windows\Fonts\seguisym.ttf",
        r"C:\Windows\Fonts\segmdl2.ttf",
    ];
    for p in sym_candidates {
        if Path::new(p).exists() {
            if let Ok(bytes) = std::fs::read(p) {
                fonts
                    .font_data
                    .insert("win_sym".to_owned(), FontData::from_owned(bytes).into());
                fonts
                    .families
                    .entry(FontFamily::Proportional)
                    .or_default()
                    .push("win_sym".to_owned());
                break;
            }
        }
    }

    ctx.set_fonts(fonts);
}

/// Synchronize Windows 10/11 native DWM titlebar dark/light mode with app theme.
#[cfg(windows)]
pub fn sync_win32_titlebar_dark_mode(title: &str, dark: bool) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;

    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_USE_IMMERSIVE_DARK_MODE_OLD: u32 = 19;

    let wide: Vec<u16> = std::ffi::OsStr::new(title)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let hwnd = unsafe { FindWindowW(std::ptr::null(), wide.as_ptr()) };
    if !hwnd.is_null() {
        let value: i32 = if dark { 1 } else { 0 };
        unsafe {
            let hr = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&value as *const i32).cast(),
                std::mem::size_of::<i32>() as u32,
            );
            if hr != 0 {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE_OLD,
                    (&value as *const i32).cast(),
                    std::mem::size_of::<i32>() as u32,
                );
            }
        }
    }
}

#[cfg(not(windows))]
pub fn sync_win32_titlebar_dark_mode(_title: &str, _dark: bool) {}

pub fn apply_theme(ctx: &egui::Context, colors: &ThemeColors) {
    let mut visuals = if colors.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.panel_fill = colors.bg;
    visuals.window_fill = colors.card;
    visuals.extreme_bg_color = colors.card_alt;
    visuals.faint_bg_color = colors.card_alt;
    visuals.override_text_color = Some(colors.text);

    visuals.window_rounding = Rounding::same(14.0);
    visuals.window_stroke = Stroke::new(1.0_f32, colors.border);
    visuals.menu_rounding = Rounding::same(10.0);

    visuals.selection.bg_fill = colors.accent;
    visuals.selection.stroke = Stroke::new(1.0_f32, colors.accent_text);

    visuals.widgets.noninteractive.bg_fill = colors.card;
    visuals.widgets.noninteractive.weak_bg_fill = colors.card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, colors.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, colors.text);
    visuals.widgets.noninteractive.rounding = Rounding::same(8.0);

    visuals.widgets.inactive.bg_fill = colors.card_alt;
    visuals.widgets.inactive.weak_bg_fill = colors.card_alt;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, colors.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, colors.text);
    visuals.widgets.inactive.rounding = Rounding::same(8.0);

    visuals.widgets.hovered.bg_fill = colors.accent_soft;
    visuals.widgets.hovered.weak_bg_fill = colors.accent_soft;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, colors.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.2_f32, colors.text);
    visuals.widgets.hovered.rounding = Rounding::same(8.0);

    visuals.widgets.active.bg_fill = colors.accent;
    visuals.widgets.active.weak_bg_fill = colors.accent;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, colors.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.2_f32, colors.accent_text);
    visuals.widgets.active.rounding = Rounding::same(8.0);

    visuals.widgets.open.bg_fill = colors.card_alt;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, colors.accent);
    visuals.widgets.open.rounding = Rounding::same(8.0);

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(10.0, 6.0);
    style.spacing.slider_rail_height = 6.0;
    style.spacing.interact_size = Vec2::new(36.0, 24.0);
    ctx.set_style(style);
}

/// Modern rounded card container (12px radius, subtle 1px hairline).
pub fn card_frame(colors: &ThemeColors) -> Frame {
    Frame::none()
        .fill(colors.card)
        .stroke(Stroke::new(1.0_f32, colors.border))
        .rounding(Rounding::same(12.0))
        .inner_margin(Margin::same(16.0))
}

pub fn compact_card_frame(colors: &ThemeColors) -> Frame {
    Frame::none()
        .fill(colors.card)
        .stroke(Stroke::new(1.0_f32, colors.border))
        .rounding(Rounding::same(12.0))
        .inner_margin(Margin::symmetric(14.0, 12.0))
}

pub fn subtle_panel_frame(colors: &ThemeColors) -> Frame {
    Frame::none()
        .fill(colors.card_alt)
        .stroke(Stroke::new(1.0_f32, colors.border))
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::symmetric(12.0, 8.0))
}

/// Tactile animated pill toggle switch.
pub fn toggle_switch(ui: &mut Ui, on: &mut bool, colors: &ThemeColors) -> Response {
    let desired_size = Vec2::new(44.0, 24.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }

    let how_on = ui.ctx().animate_bool_with_time(response.id, *on, 0.14);
    let radius = rect.height() * 0.5;
    let bg = lerp_color(colors.track_off, colors.accent, how_on);

    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(radius), bg);

    if response.hovered() {
        painter.rect_stroke(
            rect.expand(1.0),
            Rounding::same(radius + 1.0),
            Stroke::new(1.2_f32, colors.accent_soft),
        );
    }

    let knob_x = egui::lerp(rect.left() + radius..=rect.right() - radius, how_on);
    let knob_center = Pos2::new(knob_x, rect.center().y);
    let knob_r = radius - 3.0;
    painter.circle_filled(knob_center, knob_r, Color32::WHITE);
    painter.circle_stroke(
        knob_center,
        knob_r,
        Stroke::new(0.5_f32, Color32::from_black_alpha(28)),
    );

    response
}

/// Compact pill switch for toolbars.
pub fn small_toggle_switch(ui: &mut Ui, on: &mut bool, colors: &ThemeColors) -> Response {
    let desired_size = Vec2::new(36.0, 20.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }

    let how_on = ui.ctx().animate_bool_with_time(response.id, *on, 0.14);
    let radius = rect.height() * 0.5;
    let bg = lerp_color(colors.track_off, colors.accent, how_on);

    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(radius), bg);
    let knob_x = egui::lerp(rect.left() + radius..=rect.right() - radius, how_on);
    painter.circle_filled(Pos2::new(knob_x, rect.center().y), radius - 2.6, Color32::WHITE);
    response
}

/// Clickable health status pill with solid Green / Orange / Red dot.
pub fn health_pill(
    ui: &mut Ui,
    level: HealthLevel,
    label: &str,
    colors: &ThemeColors,
) -> Response {
    let (dot_col, bg_col) = colors.health_colors(level);
    let font_id = FontId::proportional(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_id, dot_col);
    let pad_x = 9.0;
    let dot_r = 3.8;
    let gap = 6.0;
    let width = pad_x * 2.0 + dot_r * 2.0 + gap + galley.size().x;
    let height = 24.0;

    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(height * 0.5), bg_col);
    let stroke_col = if response.hovered() {
        dot_col
    } else {
        Color32::from_rgba_unmultiplied(dot_col.r(), dot_col.g(), dot_col.b(), 80)
    };
    painter.rect_stroke(rect, Rounding::same(height * 0.5), Stroke::new(1.0_f32, stroke_col));

    let dot_center = Pos2::new(rect.left() + pad_x + dot_r, rect.center().y);
    painter.circle_filled(dot_center, dot_r, dot_col);

    let text_pos = Pos2::new(
        dot_center.x + dot_r + gap,
        rect.center().y - galley.size().y * 0.5,
    );
    painter.galley(text_pos, galley, dot_col);

    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Sleek horizontal labeled slider with double-click-to-reset and accent track fill.
pub fn labeled_slider(
    ui: &mut Ui,
    label: &str,
    subtitle: Option<&str>,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    default_val: f32,
    value_text: String,
    colors: &ThemeColors,
) -> bool {
    let mut changed = false;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(label)
                    .size(13.0)
                    .color(colors.text)
                    .strong(),
            );
            if let Some(sub) = subtitle {
                ui.label(
                    egui::RichText::new(sub)
                        .size(11.5)
                        .color(colors.text_subtle),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(value_text)
                        .size(12.5)
                        .color(colors.accent)
                        .strong(),
                );
            });
        });

        let resp = custom_hslider(ui, value, range, step, default_val, colors, false);
        if resp.changed() {
            changed = true;
        }
    });
    changed
}

/// Custom modern flat horizontal slider with filled accent rail & double-click reset.
pub fn custom_hslider(
    ui: &mut Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    default_val: f32,
    colors: &ThemeColors,
    reversed: bool,
) -> Response {
    let width = ui.available_width().max(80.0);
    let height = 22.0;
    let (rect, mut response) =
        ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());

    let min = *range.start();
    let max = *range.end();
    let span = (max - min).abs().max(1e-6);

    let track_left = rect.left() + 8.0;
    let track_right = rect.right() - 8.0;
    let track_w = (track_right - track_left).max(1.0);
    let cy = rect.center().y;

    let set_from_x = |x: f32, val: &mut f32| -> bool {
        let mut t = ((x - track_left) / track_w).clamp(0.0, 1.0);
        if reversed {
            t = 1.0 - t;
        }
        let raw = min + t * (max - min);
        let stepped = if step > 0.0 {
            ((raw - min) / step).round() * step + min
        } else {
            raw
        };
        let clamped = stepped.clamp(min.min(max), min.max(max));
        if (clamped - *val).abs() > 1e-5 {
            *val = clamped;
            true
        } else {
            false
        }
    };

    if response.double_clicked() {
        let clamped = default_val.clamp(min.min(max), min.max(max));
        if (*value - clamped).abs() > 1e-5 {
            *value = clamped;
            response.mark_changed();
        }
    } else if response.dragged() || response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            if set_from_x(pos.x, value) {
                response.mark_changed();
            }
        }
    } else if response.hovered() {
        let (scroll_y, shift) = ui.input(|i| (i.raw_scroll_delta.y, i.modifiers.shift));
        if scroll_y.abs() > 0.1 {
            let base_step = if step > 0.0 { step } else { span / 100.0 };
            let delta_step = if shift { base_step * 0.5 } else { base_step };
            let dir = if scroll_y > 0.0 { 1.0 } else { -1.0 };
            let next = (*value + dir * delta_step).clamp(min.min(max), min.max(max));
            if (next - *value).abs() > 1e-5 {
                *value = next;
                response.mark_changed();
            }
        }
    }

    let mut frac = ((*value - min) / (max - min)).clamp(0.0, 1.0);
    if reversed {
        frac = 1.0 - frac;
    }
    let thumb_x = track_left + frac * track_w;

    let painter = ui.painter();
    let rail_h = 5.0;
    let rail_rect = Rect::from_min_max(
        Pos2::new(track_left, cy - rail_h * 0.5),
        Pos2::new(track_right, cy + rail_h * 0.5),
    );
    painter.rect_filled(rail_rect, Rounding::same(rail_h * 0.5), colors.track_off);

    // Center tick if bipolar (negative to positive range)
    let is_bipolar = min < -0.01 && max > 0.01;
    if is_bipolar {
        let zero_frac = ((0.0 - min) / span).clamp(0.0, 1.0);
        let zero_x = track_left + if reversed { 1.0 - zero_frac } else { zero_frac } * track_w;
        painter.line_segment(
            [Pos2::new(zero_x, cy - 6.0), Pos2::new(zero_x, cy + 6.0)],
            Stroke::new(1.0_f32, colors.text_subtle),
        );
        let fill_rect = Rect::from_min_max(
            Pos2::new(zero_x.min(thumb_x), cy - rail_h * 0.5),
            Pos2::new(zero_x.max(thumb_x), cy + rail_h * 0.5),
        );
        painter.rect_filled(fill_rect, Rounding::same(rail_h * 0.5), colors.accent);
    } else {
        let fill_rect = Rect::from_min_max(
            Pos2::new(track_left, cy - rail_h * 0.5),
            Pos2::new(thumb_x, cy + rail_h * 0.5),
        );
        painter.rect_filled(fill_rect, Rounding::same(rail_h * 0.5), colors.accent);
    }

    let thumb_r = if response.dragged() {
        8.5
    } else if response.hovered() {
        8.0
    } else {
        7.0
    };
    if response.hovered() || response.dragged() {
        painter.circle_filled(Pos2::new(thumb_x, cy), thumb_r + 4.5, colors.accent_soft);
    }
    painter.circle_filled(Pos2::new(thumb_x, cy), thumb_r, Color32::WHITE);
    painter.circle_stroke(Pos2::new(thumb_x, cy), thumb_r, Stroke::new(2.0_f32, colors.accent));

    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Reversed logarithmic frequency slider (left = `high_hz`, right = `low_hz`).
/// Matches human pitch perception (equal horizontal distance per octave).
pub fn custom_log_freq_slider(
    ui: &mut Ui,
    freq_hz: &mut f32,
    low_hz: f32,
    high_hz: f32,
    default_hz: f32,
    colors: &ThemeColors,
) -> Response {
    let width = ui.available_width().max(80.0);
    let height = 22.0;
    let (rect, mut response) =
        ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());

    let l_lo = low_hz.log2();
    let l_hi = high_hz.log2();
    let track_left = rect.left() + 8.0;
    let track_right = rect.right() - 8.0;
    let track_w = (track_right - track_left).max(1.0);
    let cy = rect.center().y;

    let set_from_x = |x: f32, val: &mut f32| -> bool {
        let t = ((x - track_left) / track_w).clamp(0.0, 1.0);
        // left (t=0) = high_hz, right (t=1) = low_hz
        let f = (l_hi - t * (l_hi - l_lo)).exp2().round().clamp(low_hz, high_hz);
        if (f - *val).abs() > 1e-4 {
            *val = f;
            true
        } else {
            false
        }
    };

    if response.double_clicked() {
        let f = default_hz.clamp(low_hz, high_hz);
        if (*freq_hz - f).abs() > 1e-4 {
            *freq_hz = f;
            response.mark_changed();
        }
    } else if response.dragged() || response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            if set_from_x(pos.x, freq_hz) {
                response.mark_changed();
            }
        }
    } else if response.hovered() {
        let (scroll_y, shift) = ui.input(|i| (i.raw_scroll_delta.y, i.modifiers.shift));
        if scroll_y.abs() > 0.1 {
            let step = if shift { 1.0 } else { 2.0 };
            let dir = if scroll_y > 0.0 { 1.0 } else { -1.0 };
            let next = (*freq_hz + dir * step).clamp(low_hz, high_hz);
            if (next - *freq_hz).abs() > 1e-4 {
                *freq_hz = next;
                response.mark_changed();
            }
        }
    }

    let frac = ((l_hi - freq_hz.clamp(low_hz, high_hz).log2()) / (l_hi - l_lo)).clamp(0.0, 1.0);
    let thumb_x = track_left + frac * track_w;

    let painter = ui.painter();
    let rail_h = 5.0;
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(track_left, cy - rail_h * 0.5),
            Pos2::new(track_right, cy + rail_h * 0.5),
        ),
        Rounding::same(rail_h * 0.5),
        colors.track_off,
    );
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(track_left, cy - rail_h * 0.5),
            Pos2::new(thumb_x, cy + rail_h * 0.5),
        ),
        Rounding::same(rail_h * 0.5),
        colors.accent,
    );

    let thumb_r = if response.dragged() {
        8.5
    } else if response.hovered() {
        8.0
    } else {
        7.0
    };
    if response.hovered() || response.dragged() {
        painter.circle_filled(Pos2::new(thumb_x, cy), thumb_r + 4.5, colors.accent_soft);
    }
    painter.circle_filled(Pos2::new(thumb_x, cy), thumb_r, Color32::WHITE);
    painter.circle_stroke(Pos2::new(thumb_x, cy), thumb_r, Stroke::new(2.0_f32, colors.accent));

    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn primary_button(ui: &mut Ui, label: &str, colors: &ThemeColors) -> Response {
    let btn = egui::Button::new(
        egui::RichText::new(label)
            .size(13.0)
            .color(colors.accent_text)
            .strong(),
    )
    .fill(colors.accent)
    .stroke(Stroke::NONE)
    .rounding(Rounding::same(9.0))
    .min_size(Vec2::new(0.0, 34.0));
    ui.add(btn)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn secondary_button(ui: &mut Ui, label: &str, colors: &ThemeColors) -> Response {
    let btn = egui::Button::new(
        egui::RichText::new(label)
            .size(13.0)
            .color(colors.text),
    )
    .fill(colors.card_alt)
    .stroke(Stroke::new(1.0_f32, colors.border))
    .rounding(Rounding::same(9.0))
    .min_size(Vec2::new(0.0, 34.0));
    ui.add(btn)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn danger_button(ui: &mut Ui, label: &str, colors: &ThemeColors) -> Response {
    let btn = egui::Button::new(
        egui::RichText::new(label)
            .size(12.5)
            .color(colors.red)
            .strong(),
    )
    .fill(colors.red_bg)
    .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(colors.red.r(), colors.red.g(), colors.red.b(), 100)))
    .rounding(Rounding::same(9.0))
    .min_size(Vec2::new(0.0, 32.0));
    ui.add(btn)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn chip_button(ui: &mut Ui, label: &str, active: bool, colors: &ThemeColors) -> Response {
    let (fill, stroke, text_col) = if active {
        (colors.accent_soft, Stroke::new(1.0_f32, colors.accent), colors.accent)
    } else {
        (colors.card_alt, Stroke::new(1.0_f32, colors.border), colors.text_muted)
    };
    let btn = egui::Button::new(
        egui::RichText::new(label)
            .size(12.0)
            .color(text_col)
            .strong(),
    )
    .fill(fill)
    .stroke(stroke)
    .rounding(Rounding::same(7.0))
    .min_size(Vec2::new(0.0, 26.0));
    ui.add(btn)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn badge(ui: &mut Ui, label: &str, colors: &ThemeColors) {
    Frame::none()
        .fill(colors.card_alt)
        .stroke(Stroke::new(1.0_f32, colors.border))
        .rounding(Rounding::same(6.0))
        .inner_margin(Margin::symmetric(6.0, 2.0))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(label)
                    .size(10.5)
                    .color(colors.text_muted),
            );
        });
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 * inv + b.r() as f32 * t).round() as u8,
        (a.g() as f32 * inv + b.g() as f32 * t).round() as u8,
        (a.b() as f32 * inv + b.b() as f32 * t).round() as u8,
        (a.a() as f32 * inv + b.a() as f32 * t).round() as u8,
    )
}


