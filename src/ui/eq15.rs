use crate::apo::{generator::format_graphic_eq_string, importer::parse_graphic_eq_to_15};
use crate::i18n::t;
use crate::model::{AppState, EQ15_BUILTIN_PRESETS, EQ15_FREQS, EQ15_RANGE_DB};
use crate::ui::theme::{
    card_frame, chip_button, custom_hslider, primary_button, secondary_button,
    small_toggle_switch, ThemeColors,
};
use egui::{
    Align, Color32, FontId, Layout, Pos2, Rect, RichText, Rounding, Sense, Stroke, Ui, Vec2,
};

pub struct Eq15Snapshot {
    pub preamp_db: f32,
    pub gains_db: [f32; 15],
    pub active_preset_id: Option<String>,
}

pub struct Eq15UiState {
    pub compare_b: bool,
    pub snapshot_a: Option<Eq15Snapshot>,
    pub snapshot_b: Option<Eq15Snapshot>,
    pub last_drag_band: Option<(usize, f32)>,
    pub import_modal_open: bool,
    pub import_text: String,
    pub import_error: Option<String>,
    pub status_msg: Option<String>,
}

impl Default for Eq15UiState {
    fn default() -> Self {
        Self {
            compare_b: false,
            snapshot_a: None,
            snapshot_b: None,
            last_drag_band: None,
            import_modal_open: false,
            import_text: String::new(),
            import_error: None,
            status_msg: None,
        }
    }
}

pub enum Eq15Change {
    None,
    Debounce,
    Immediate,
}

pub fn render_eq15_tab(
    ui: &mut Ui,
    ctx: &egui::Context,
    state: &mut AppState,
    eq_ui: &mut Eq15UiState,
    colors: &ThemeColors,
) -> Eq15Change {
    let mut change = Eq15Change::None;
    let lang = state.language;

    // ─── Top Toolbar Card ───────────────────────────────────────────────────
    card_frame(colors).show(ui, |ui| {
        ui.horizontal(|ui| {
            if small_toggle_switch(ui, &mut state.eq15.enabled, colors).changed() {
                change = Eq15Change::Immediate;
            }
            ui.label(
                RichText::new(t(lang, "15 段图形均衡器", "15-Band Graphic EQ"))
                    .size(14.5)
                    .color(colors.text)
                    .strong(),
            );

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;

                if chip_button(ui, t(lang, "导入/导出", "Import/Export"), false, colors).clicked() {
                    eq_ui.import_text = format_graphic_eq_string(&state.eq15);
                    eq_ui.import_error = None;
                    eq_ui.import_modal_open = true;
                }
                ui.add_enabled_ui(state.eq15.enabled, |ui| {
                    if chip_button(ui, t(lang, "重置", "Reset"), false, colors).clicked() {
                        state.eq15.reset();
                        change = Eq15Change::Immediate;
                    }
                    if chip_button(ui, t(lang, "平滑", "Smooth"), false, colors).clicked() {
                        state.eq15.smooth_curve();
                        change = Eq15Change::Immediate;
                    }
                });
                let ab_label = if eq_ui.compare_b { "A / [B]" } else { "[A] / B" };
                if chip_button(ui, ab_label, eq_ui.compare_b, colors)
                    .on_hover_text(t(lang, "切换 A/B 试听对比", "Toggle A/B comparison"))
                    .clicked()
                {
                    let cur = Eq15Snapshot {
                        preamp_db: state.eq15.preamp_db,
                        gains_db: state.eq15.gains_db,
                        active_preset_id: state.eq15.active_preset_id.clone(),
                    };
                    if !eq_ui.compare_b {
                        eq_ui.snapshot_a = Some(cur);
                        if let Some(b) = &eq_ui.snapshot_b {
                            state.eq15.preamp_db = b.preamp_db;
                            state.eq15.gains_db = b.gains_db;
                            state.eq15.active_preset_id = b.active_preset_id.clone();
                        }
                        eq_ui.compare_b = true;
                    } else {
                        eq_ui.snapshot_b = Some(cur);
                        if let Some(a) = &eq_ui.snapshot_a {
                            state.eq15.preamp_db = a.preamp_db;
                            state.eq15.gains_db = a.gains_db;
                            state.eq15.active_preset_id = a.active_preset_id.clone();
                        }
                        eq_ui.compare_b = false;
                    }
                    change = Eq15Change::Immediate;
                }
            });
        });

        ui.add_space(6.0);

        // Built-in presets row + Preamp slider
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(
                RichText::new(t(lang, "预设：", "Presets:"))
                    .size(11.5)
                    .color(colors.text_muted),
            );
            for preset in EQ15_BUILTIN_PRESETS.iter() {
                let active = state.eq15.active_preset_id.as_deref() == Some(preset.id);
                let label = t(lang, preset.name_zh, preset.name_en);
                if chip_button(ui, label, active, colors).clicked() {
                    state.eq15.apply_builtin(preset);
                    change = Eq15Change::Immediate;
                }
            }
        });

        ui.add_space(6.0);

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(t(lang, "前级增益 (Preamp)", "Preamp"))
                    .size(12.0)
                    .color(colors.text_muted),
            );
            ui.allocate_ui(Vec2::new(145.0, 22.0), |ui| {
                if custom_hslider(
                    ui,
                    &mut state.eq15.preamp_db,
                    -15.0..=15.0,
                    0.5,
                    0.0,
                    colors,
                    false,
                )
                .changed()
                {
                    change = Eq15Change::Debounce;
                }
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("{:+.1} dB", state.eq15.preamp_db))
                    .size(12.0)
                    .color(colors.accent)
                    .strong(),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(t(
                        lang,
                        "拖动曲线即可绘制（虚线叠加主页 ±4 dB 音色）",
                        "Drag curve to paint (dashed adds Home ±4 dB tone)",
                    ))
                    .size(11.0)
                    .color(colors.text_subtle),
                );
            });
        });
    });

    ui.add_space(8.0);

    // ─── Interactive Frequency Response Graph + 15 Sliders ──────────────────
    card_frame(colors).show(ui, |ui| {
        ui.add_enabled_ui(state.eq15.enabled, |ui| {
            if draw_interactive_eq_graph(ui, state, eq_ui, colors) {
                change = Eq15Change::Debounce;
            }

            ui.add_space(10.0);

            if draw_15_vertical_sliders(ui, state, colors) {
                change = Eq15Change::Debounce;
            }
        });
    });

    if let Some(msg) = &eq_ui.status_msg {
        ui.add_space(4.0);
        ui.label(RichText::new(msg).size(11.5).color(colors.green));
    }

    // ─── GraphicEQ Import/Export Modal ──────────────────────────────────────
    if eq_ui.import_modal_open {
        let mut keep_open = true;
        egui::Window::new(t(lang, "GraphicEQ 文本导入 / 导出", "GraphicEQ Import / Export"))
            .id(egui::Id::new("geq_import_modal"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(480.0, 0.0))
            .open(&mut keep_open)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(t(
                        lang,
                        "支持粘贴 Equalizer APO 的任意点数（含 31 段）GraphicEQ: 文本，自动按对数频率插值到 15 段。",
                        "Paste any Equalizer APO GraphicEQ: string (including 31-band); automatically log-interpolates to 15 bands.",
                    ))
                    .size(11.5)
                    .color(colors.text_muted),
                );

                ui.add_space(6.0);
                ui.add(
                    egui::TextEdit::multiline(&mut eq_ui.import_text)
                        .desired_rows(5)
                        .desired_width(f32::INFINITY)
                        .font(FontId::monospace(11.5)),
                );

                if let Some(err) = &eq_ui.import_error {
                    ui.label(RichText::new(err).size(11.5).color(colors.red));
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if secondary_button(ui, t(lang, "复制到剪贴板", "Copy"), colors).clicked() {
                        ctx.copy_text(eq_ui.import_text.clone());
                        eq_ui.status_msg = Some(
                            t(lang, "已复制 GraphicEQ 文本", "Copied GraphicEQ string")
                                .to_string(),
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(ui, t(lang, "导入并应用", "Import & Apply"), colors)
                            .clicked()
                        {
                            if let Some(bands) = parse_graphic_eq_to_15(&eq_ui.import_text) {
                                state.eq15.gains_db = bands;
                                state.eq15.active_preset_id = None;
                                eq_ui.import_error = None;
                                eq_ui.import_modal_open = false;
                                eq_ui.status_msg = Some(
                                    t(
                                        lang,
                                        "已成功导入并插值为 15 段均衡曲线",
                                        "Imported and log-interpolated to 15 bands",
                                    )
                                    .to_string(),
                                );
                                change = Eq15Change::Immediate;
                            } else {
                                eq_ui.import_error = Some(
                                    t(
                                        lang,
                                        "未识别到有效的频率/增益数据（示例：GraphicEQ: 25 0; 100 2; 1000 -1）",
                                        "No valid frequency/gain points found (e.g. GraphicEQ: 25 0; 100 2; 1000 -1)",
                                    )
                                    .to_string(),
                                );
                            }
                        }
                    });
                });
            });
        if !keep_open {
            eq_ui.import_modal_open = false;
        }
    }

    change
}

fn draw_interactive_eq_graph(
    ui: &mut Ui,
    state: &mut AppState,
    eq_ui: &mut Eq15UiState,
    colors: &ThemeColors,
) -> bool {
    let mut changed = false;
    let width = ui.available_width().max(260.0);
    let height = 165.0;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());

    let pad_l = 32.0;
    let pad_r = 10.0;
    let pad_t = 12.0;
    let pad_b = 20.0;
    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + pad_l, rect.top() + pad_t),
        Pos2::new(rect.right() - pad_r, rect.bottom() - pad_b),
    );

    let log_min = 20.0_f64.ln();
    let log_max = 20000.0_f64.ln();
    let freq_to_x = |f: f64| -> f32 {
        let t = ((f.ln() - log_min) / (log_max - log_min)).clamp(0.0, 1.0);
        plot.left() + t as f32 * plot.width()
    };
    let x_to_freq = |x: f32| -> f64 {
        let t = ((x - plot.left()) / plot.width().max(1.0)).clamp(0.0, 1.0) as f64;
        (log_min + t * (log_max - log_min)).exp()
    };
    let db_to_y = |db: f32| -> f32 {
        let t = ((EQ15_RANGE_DB - db) / (2.0 * EQ15_RANGE_DB)).clamp(0.0, 1.0);
        plot.top() + t * plot.height()
    };
    let y_to_db = |y: f32| -> f32 {
        let t = ((y - plot.top()) / plot.height().max(1.0)).clamp(0.0, 1.0);
        let raw = EQ15_RANGE_DB - t * 2.0 * EQ15_RANGE_DB;
        ((raw * 2.0).round() * 0.5).clamp(-EQ15_RANGE_DB, EQ15_RANGE_DB)
    };

    // Mouse drag-to-paint across all 15 bands (interpolates across fast drags + double-click resets band).
    if response.double_clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let f = x_to_freq(pos.x);
            let mut best_i = 0usize;
            let mut best_d = f64::MAX;
            for (i, &bf) in EQ15_FREQS.iter().enumerate() {
                let d = (f.ln() - bf.ln()).abs();
                if d < best_d {
                    best_d = d;
                    best_i = i;
                }
            }
            if state.eq15.gains_db[best_i].abs() > 1e-4 {
                state.eq15.gains_db[best_i] = 0.0;
                state.eq15.active_preset_id = None;
                changed = true;
            }
        }
        eq_ui.last_drag_band = None;
    } else if response.dragged() || response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let f = x_to_freq(pos.x);
            let target_db = y_to_db(pos.y);
            let mut best_i = 0usize;
            let mut best_d = f64::MAX;
            for (i, &bf) in EQ15_FREQS.iter().enumerate() {
                let d = (f.ln() - bf.ln()).abs();
                if d < best_d {
                    best_d = d;
                    best_i = i;
                }
            }
            if let Some((prev_i, prev_db)) = eq_ui.last_drag_band {
                if response.dragged() && prev_i != best_i {
                    let lo = prev_i.min(best_i);
                    let hi = prev_i.max(best_i);
                    for i in lo..=hi {
                        let t = (i as f32 - prev_i as f32) / (best_i as f32 - prev_i as f32);
                        let raw = prev_db + t * (target_db - prev_db);
                        let v = ((raw * 2.0).round() * 0.5).clamp(-EQ15_RANGE_DB, EQ15_RANGE_DB);
                        if (state.eq15.gains_db[i] - v).abs() > 1e-4 {
                            state.eq15.gains_db[i] = v;
                            state.eq15.active_preset_id = None;
                            changed = true;
                        }
                    }
                }
            }
            if (state.eq15.gains_db[best_i] - target_db).abs() > 1e-4 {
                state.eq15.gains_db[best_i] = target_db;
                state.eq15.active_preset_id = None;
                changed = true;
            }
            eq_ui.last_drag_band = Some((best_i, target_db));
        }
    } else {
        eq_ui.last_drag_band = None;
    }

    let painter = ui.painter();
    painter.rect_filled(plot, Rounding::same(8.0), colors.card_alt);
    painter.rect_stroke(plot, Rounding::same(8.0), Stroke::new(1.0_f32, colors.border));

    // Horizontal dB grid lines
    for db in [-12.0_f32, -6.0, 0.0, 6.0, 12.0] {
        let y = db_to_y(db);
        let stroke = if db.abs() < 0.01 {
            Stroke::new(1.0_f32, colors.text_subtle)
        } else {
            Stroke::new(0.6_f32, colors.border)
        };
        painter.line_segment([Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)], stroke);
        painter.text(
            Pos2::new(plot.left() - 6.0, y),
            egui::Align2::RIGHT_CENTER,
            format!("{:+.0}", db),
            FontId::proportional(10.0),
            colors.text_subtle,
        );
    }

    // Vertical frequency reference lines
    for &(f, label) in &[
        (31.5, "31"),
        (63.0, "63"),
        (125.0, "125"),
        (250.0, "250"),
        (500.0, "500"),
        (1000.0, "1k"),
        (2000.0, "2k"),
        (4000.0, "4k"),
        (8000.0, "8k"),
        (16000.0, "16k"),
    ] {
        let x = freq_to_x(f);
        painter.line_segment(
            [Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())],
            Stroke::new(0.6_f32, colors.border),
        );
        painter.text(
            Pos2::new(x, plot.bottom() + 9.0),
            egui::Align2::CENTER_CENTER,
            label,
            FontId::proportional(10.0),
            colors.text_subtle,
        );
    }

    // Sample curves cleanly in log-frequency space
    let samples = 110;
    let mut eq_pts = Vec::with_capacity(samples);
    let mut comb_pts = Vec::with_capacity(samples);
    for s in 0..samples {
        let frac = s as f64 / (samples - 1) as f64;
        let f = (log_min + frac * (log_max - log_min)).exp();
        let eq_db = interp_eq15_db(&state.eq15.gains_db, f);
        let tone_db = approx_home_tone_db(state, f);
        let x = freq_to_x(f);
        eq_pts.push(Pos2::new(x, db_to_y(eq_db)));
        comb_pts.push(Pos2::new(x, db_to_y((eq_db + tone_db).clamp(-15.0, 15.0))));
    }

    // Translucent fill under 15-band curve relative to 0 dB line
    let zero_y = db_to_y(0.0);
    let fill_col = Color32::from_rgba_unmultiplied(
        colors.accent.r(),
        colors.accent.g(),
        colors.accent.b(),
        32,
    );
    for i in 0..eq_pts.len().saturating_sub(1) {
        let p0 = eq_pts[i];
        let p1 = eq_pts[i + 1];
        let poly = vec![
            Pos2::new(p0.x, zero_y),
            p0,
            p1,
            Pos2::new(p1.x, zero_y),
        ];
        painter.add(egui::Shape::convex_polygon(poly, fill_col, Stroke::NONE));
    }

    // Dashed combined curve (15-band + Home ±4 dB Tone overlay)
    if !state.tone.is_flat() {
        let dash_col = colors.orange;
        let mut i = 0;
        while i + 2 < comb_pts.len() {
            painter.line_segment([comb_pts[i], comb_pts[i + 2]], Stroke::new(1.5_f32, dash_col));
            i += 4;
        }
    }

    // Solid 15-band curve
    painter.add(egui::Shape::line(
        eq_pts,
        Stroke::new(2.2_f32, colors.accent),
    ));

    // Band control dots + hover tooltip
    let hover_pos = response.hover_pos();
    for (i, &bf) in EQ15_FREQS.iter().enumerate() {
        let cx = freq_to_x(bf);
        let cy = db_to_y(state.eq15.gains_db[i]);
        let is_near = hover_pos
            .map(|p| (p.x - cx).abs() < 12.0 && plot.contains(p))
            .unwrap_or(false);
        let r = if is_near { 5.2 } else { 3.5 };
        painter.circle_filled(Pos2::new(cx, cy), r, Color32::WHITE);
        painter.circle_stroke(Pos2::new(cx, cy), r, Stroke::new(1.6_f32, colors.accent));
        if is_near {
            let txt = format!("{}  {:+.1} dB", fmt_freq_short(bf), state.eq15.gains_db[i]);
            let galley = painter.layout_no_wrap(txt, FontId::proportional(11.0), colors.text);
            let pill_size = galley.size() + Vec2::new(12.0, 6.0);
            let center_x = cx.clamp(
                plot.left() + pill_size.x * 0.5 + 4.0,
                plot.right() - pill_size.x * 0.5 - 4.0,
            );
            let center_y = if cy - pill_size.y - 8.0 >= plot.top() + 2.0 {
                cy - pill_size.y * 0.5 - 8.0
            } else {
                cy + pill_size.y * 0.5 + 8.0
            };
            let pill_rect = Rect::from_center_size(Pos2::new(center_x, center_y), pill_size);
            painter.rect_filled(pill_rect, Rounding::same(6.0), colors.card);
            painter.rect_stroke(pill_rect, Rounding::same(6.0), Stroke::new(1.0_f32, colors.accent));
            painter.galley(
                Pos2::new(
                    pill_rect.center().x - galley.size().x * 0.5,
                    pill_rect.center().y - galley.size().y * 0.5,
                ),
                galley,
                colors.text,
            );
        }
    }

    changed
}

fn format_eq_gain_label(g: f32) -> String {
    if g.abs() < 0.05 {
        "0".to_string()
    } else if (g - g.round()).abs() < 0.05 {
        format!("{:+.0}", g)
    } else {
        format!("{:+.1}", g)
    }
}

fn draw_15_vertical_sliders(ui: &mut Ui, state: &mut AppState, colors: &ThemeColors) -> bool {
    let mut changed = false;
    let total_w = ui.available_width();
    let col_w = (total_w / 15.0).floor().max(28.0);
    let slider_h = 128.0;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for i in 0..15 {
            ui.allocate_ui(Vec2::new(col_w, slider_h + 36.0), |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.label(
                        RichText::new(format_eq_gain_label(state.eq15.gains_db[i]))
                            .size(10.0)
                            .color(if state.eq15.gains_db[i].abs() > 0.05 {
                                colors.accent
                            } else {
                                colors.text_subtle
                            }),
                    );

                    let (rect, mut resp) = ui.allocate_exact_size(
                        Vec2::new(col_w.min(34.0), slider_h),
                        Sense::click_and_drag(),
                    );
                    let top = rect.top() + 6.0;
                    let bot = rect.bottom() - 6.0;
                    let span_h = (bot - top).max(1.0);
                    let cx = rect.center().x;

                    if resp.double_clicked() {
                        if state.eq15.gains_db[i].abs() > 1e-4 {
                            state.eq15.gains_db[i] = 0.0;
                            state.eq15.active_preset_id = None;
                            resp.mark_changed();
                            changed = true;
                        }
                    } else if resp.dragged() || resp.clicked() {
                        if let Some(pos) = resp.interact_pointer_pos() {
                            let t = ((pos.y - top) / span_h).clamp(0.0, 1.0);
                            let raw = EQ15_RANGE_DB - t * 2.0 * EQ15_RANGE_DB;
                            let v = ((raw * 2.0).round() * 0.5).clamp(-EQ15_RANGE_DB, EQ15_RANGE_DB);
                            if (v - state.eq15.gains_db[i]).abs() > 1e-4 {
                                state.eq15.gains_db[i] = v;
                                state.eq15.active_preset_id = None;
                                resp.mark_changed();
                                changed = true;
                            }
                        }
                    } else if resp.hovered() {
                        let scroll_y = ui.input(|inp| inp.raw_scroll_delta.y);
                        if scroll_y.abs() > 0.1 {
                            let dir = if scroll_y > 0.0 { 0.5 } else { -0.5 };
                            let v = (state.eq15.gains_db[i] + dir)
                                .clamp(-EQ15_RANGE_DB, EQ15_RANGE_DB);
                            if (v - state.eq15.gains_db[i]).abs() > 1e-4 {
                                state.eq15.gains_db[i] = v;
                                state.eq15.active_preset_id = None;
                                resp.mark_changed();
                                changed = true;
                            }
                        }
                    }

                    let painter = ui.painter();
                    let rail_rect = Rect::from_min_max(
                        Pos2::new(cx - 2.0, top),
                        Pos2::new(cx + 2.0, bot),
                    );
                    painter.rect_filled(rail_rect, Rounding::same(2.0), colors.track_off);

                    let mid_y = (top + bot) * 0.5;
                    painter.line_segment(
                        [Pos2::new(cx - 5.0, mid_y), Pos2::new(cx + 5.0, mid_y)],
                        Stroke::new(0.8_f32, colors.text_subtle),
                    );

                    let frac = ((EQ15_RANGE_DB - state.eq15.gains_db[i]) / (2.0 * EQ15_RANGE_DB))
                        .clamp(0.0, 1.0);
                    let thumb_y = top + frac * span_h;

                    let fill_rect = Rect::from_min_max(
                        Pos2::new(cx - 2.0, mid_y.min(thumb_y)),
                        Pos2::new(cx + 2.0, mid_y.max(thumb_y)),
                    );
                    painter.rect_filled(fill_rect, Rounding::same(2.0), colors.accent);

                    let r = if resp.hovered() || resp.dragged() { 6.0 } else { 5.2 };
                    painter.circle_filled(Pos2::new(cx, thumb_y), r, Color32::WHITE);
                    painter.circle_stroke(
                        Pos2::new(cx, thumb_y),
                        r,
                        Stroke::new(1.8_f32, colors.accent),
                    );

                    ui.label(
                        RichText::new(fmt_freq_short(EQ15_FREQS[i]))
                            .size(9.5)
                            .color(colors.text_muted),
                    );
                });
            });
        }
    });

    changed
}

fn interp_eq15_db(gains: &[f32; 15], freq_hz: f64) -> f32 {
    let lf = freq_hz.ln();
    if lf <= EQ15_FREQS[0].ln() {
        return gains[0];
    }
    if lf >= EQ15_FREQS[14].ln() {
        return gains[14];
    }
    for i in 0..14 {
        let l0 = EQ15_FREQS[i].ln();
        let l1 = EQ15_FREQS[i + 1].ln();
        if lf >= l0 && lf <= l1 {
            let t = ((lf - l0) / (l1 - l0)) as f32;
            return gains[i] * (1.0 - t) + gains[i + 1] * t;
        }
    }
    0.0
}

/// Exact RBJ Audio EQ Cookbook biquad magnitude response (dB) at `fs = 48000 Hz`.
/// Matches Equalizer APO's `Filter: ON LSC 120 / PK 1000 / HSC 6000 Q 0.707` to 0.00 dB!
fn approx_home_tone_db(state: &AppState, freq_hz: f64) -> f32 {
    const FS: f64 = 48_000.0;
    const Q: f64 = 0.707;
    let mut sum = 0.0_f64;
    if state.tone.bass_db.abs() > 0.01 {
        sum += rbj_low_shelf_db(freq_hz, 120.0, Q, state.tone.bass_db as f64, FS);
    }
    if state.tone.mid_db.abs() > 0.01 {
        sum += rbj_peaking_db(freq_hz, 1000.0, Q, state.tone.mid_db as f64, FS);
    }
    if state.tone.treble_db.abs() > 0.01 {
        sum += rbj_high_shelf_db(freq_hz, 6000.0, Q, state.tone.treble_db as f64, FS);
    }
    sum as f32
}

fn biquad_mag_db(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64, freq: f64, fs: f64) -> f64 {
    let w = std::f64::consts::TAU * freq / fs;
    let cos1 = w.cos();
    let sin1 = w.sin();
    let cos2 = (2.0 * w).cos();
    let sin2 = (2.0 * w).sin();
    let num_re = b0 + b1 * cos1 + b2 * cos2;
    let num_im = -b1 * sin1 - b2 * sin2;
    let den_re = a0 + a1 * cos1 + a2 * cos2;
    let den_im = -a1 * sin1 - a2 * sin2;
    let mag2 = (num_re * num_re + num_im * num_im) / (den_re * den_re + den_im * den_im).max(1e-24);
    10.0 * mag2.max(1e-24).log10()
}

fn rbj_peaking_db(freq: f64, f0: f64, q: f64, gain_db: f64, fs: f64) -> f64 {
    let a = 10.0_f64.powf(gain_db / 40.0);
    let w0 = std::f64::consts::TAU * f0 / fs;
    let cos_w0 = w0.cos();
    let alpha = w0.sin() / (2.0 * q);
    let b0 = 1.0 + alpha * a;
    let b1 = -2.0 * cos_w0;
    let b2 = 1.0 - alpha * a;
    let a0 = 1.0 + alpha / a;
    let a1 = -2.0 * cos_w0;
    let a2 = 1.0 - alpha / a;
    biquad_mag_db(b0, b1, b2, a0, a1, a2, freq, fs)
}

fn rbj_low_shelf_db(freq: f64, f0: f64, q: f64, gain_db: f64, fs: f64) -> f64 {
    let a = 10.0_f64.powf(gain_db / 40.0);
    let w0 = std::f64::consts::TAU * f0 / fs;
    let cos_w0 = w0.cos();
    let alpha = w0.sin() / (2.0 * q);
    let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
    let b0 = a * ((a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
    let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0);
    let b2 = a * ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
    let a0 = (a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
    let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cos_w0);
    let a2 = (a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha;
    biquad_mag_db(b0, b1, b2, a0, a1, a2, freq, fs)
}

fn rbj_high_shelf_db(freq: f64, f0: f64, q: f64, gain_db: f64, fs: f64) -> f64 {
    let a = 10.0_f64.powf(gain_db / 40.0);
    let w0 = std::f64::consts::TAU * f0 / fs;
    let cos_w0 = w0.cos();
    let alpha = w0.sin() / (2.0 * q);
    let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
    let b0 = a * ((a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
    let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0);
    let b2 = a * ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
    let a0 = (a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
    let a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cos_w0);
    let a2 = (a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha;
    biquad_mag_db(b0, b1, b2, a0, a1, a2, freq, fs)
}

fn fmt_freq_short(f: f64) -> String {
    if f >= 1000.0 {
        let k = f / 1000.0;
        if (k - k.round()).abs() < 0.05 {
            format!("{:.0}k", k)
        } else {
            format!("{:.1}k", k)
        }
    } else {
        format!("{:.0}", f)
    }
}
