use crate::i18n::t;
use crate::model::{
    AppState, HealthLevel, Language, APP_NAME, APP_VERSION, TONE_RANGE_DB, TONE_STEP_DB,
};
use crate::ui::theme::{
    badge, card_frame, chip_button, health_pill, labeled_slider, toggle_switch, ThemeColors,
};
use egui::{Align, Layout, RichText, Rounding, Ui, Vec2};

pub struct HomeActions {
    pub open_settings: bool,
    pub open_repair: bool,
    pub open_calibration: bool,
    pub toggle_language: bool,
    pub immediate_flush: bool,
    pub schedule_debounce: bool,
}

impl Default for HomeActions {
    fn default() -> Self {
        Self {
            open_settings: false,
            open_repair: false,
            open_calibration: false,
            toggle_language: false,
            immediate_flush: false,
            schedule_debounce: false,
        }
    }
}

pub fn render_home(
    ui: &mut Ui,
    state: &mut AppState,
    health_level: HealthLevel,
    health_label: &str,
    colors: &ThemeColors,
) -> HomeActions {
    let mut act = HomeActions::default();
    let lang = state.language;

    // ─── Top Bar ────────────────────────────────────────────────────────────
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(
            RichText::new(APP_NAME)
                .size(17.5)
                .color(colors.text)
                .strong(),
        );
        badge(ui, &format!("v{}", APP_VERSION), colors);

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;

            let gear_btn = egui::Button::new(
                RichText::new(t(lang, "⚙ 设置", "⚙ Settings"))
                    .size(11.5)
                    .color(colors.text),
            )
            .fill(colors.card)
            .stroke(egui::Stroke::new(1.0_f32, colors.border))
            .rounding(egui::Rounding::same(8.0))
            .min_size(Vec2::new(0.0, 26.0));
            if ui
                .add(gear_btn)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                act.open_settings = true;
            }

            let lang_label = match lang {
                Language::Zh => "EN",
                Language::En => "中",
            };
            if chip_button(ui, lang_label, false, colors).clicked() {
                act.toggle_language = true;
            }

            if health_pill(ui, health_level, health_label, colors)
                .on_hover_text(t(
                    lang,
                    "点击查看状态与排障修复",
                    "Click to view status & repair",
                ))
                .clicked()
            {
                act.open_repair = true;
            }
        });
    });

    ui.add_space(12.0);

    // ─── Card 1: Virtual Bass Master + Strength ─────────────────────────────
    card_frame(colors).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    RichText::new(t(lang, "虚拟低音", "Virtual Bass"))
                        .size(16.0)
                        .color(colors.text)
                        .strong(),
                );
                let sub = if state.vb.enabled {
                    t(
                        lang,
                        "增强笔记本扬声器低频下潜与弹性",
                        "Enhances laptop speaker bass depth & punch",
                    )
                } else {
                    t(
                        lang,
                        "已停用低音合成；音色、15段EQ与过载保护仍生效",
                        "Synthesis off; Tone, 15-band EQ & Post-EQ stay active",
                    )
                };
                ui.label(RichText::new(sub).size(11.5).color(colors.text_muted));
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if toggle_switch(ui, &mut state.vb.enabled, colors).changed() {
                    act.immediate_flush = true;
                }
            });
        });

        ui.add_space(14.0);

        ui.add_enabled_ui(state.vb.enabled, |ui| {
            let max_bass = if state.vb.expert_unlock_300 {
                300.0
            } else {
                200.0
            };
            let suffix = if state.vb.expert_unlock_300 {
                t(lang, "（已解锁 300%）", "(300% unlocked)")
            } else {
                t(lang, "双击重置为 100%", "Double-click to reset")
            };
            let bass_txt = format!("{:.0}%", state.vb.bass_pct);
            let changed = labeled_slider(
                ui,
                t(lang, "虚拟低音强度", "Bass Strength"),
                Some(suffix),
                &mut state.vb.bass_pct,
                0.0..=max_bass,
                1.0,
                100.0,
                bass_txt,
                colors,
            );
            if changed {
                act.schedule_debounce = true;
            }
        });

        if !state.calibrated {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let cal_hint = egui::Button::new(
                    RichText::new(t(
                        lang,
                        "尚未完成扬声器低频校准（当前默认 120 Hz）· 点击立即校准 →",
                        "Not calibrated yet (default 120 Hz) · Click to calibrate →",
                    ))
                    .size(11.0)
                    .color(colors.orange),
                )
                .fill(colors.orange_bg)
                .stroke(egui::Stroke::NONE)
                .rounding(Rounding::same(6.0));
                if ui
                    .add(cal_hint)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    act.open_calibration = true;
                }
            });
        }
    });

    ui.add_space(10.0);

    // ─── Card 2: Foolproof Home 3-Band Tone Overlay (±4.0 dB) ───────────────
    card_frame(colors).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    RichText::new(t(lang, "快捷音色调节", "Quick Tone"))
                        .size(16.0)
                        .color(colors.text)
                        .strong(),
                );
                ui.label(
                    RichText::new(t(
                        lang,
                        "独立叠加于 15 段均衡器之上（±4.0 dB 安全范围）",
                        "Stacks cleanly over 15-band EQ (±4.0 dB safe range)",
                    ))
                    .size(11.5)
                    .color(colors.text_muted),
                );
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let can_reset = !state.tone.is_flat();
                ui.add_enabled_ui(can_reset, |ui| {
                    if chip_button(ui, t(lang, "重置", "Reset"), false, colors).clicked() {
                        state.tone.reset();
                        act.immediate_flush = true;
                    }
                });
            });
        });

        ui.add_space(14.0);

        let bass_db_txt = format_signed_db(state.tone.bass_db);
        if labeled_slider(
            ui,
            t(lang, "低音", "Bass"),
            Some("120 Hz"),
            &mut state.tone.bass_db,
            -TONE_RANGE_DB..=TONE_RANGE_DB,
            TONE_STEP_DB,
            0.0,
            bass_db_txt,
            colors,
        ) {
            act.schedule_debounce = true;
        }

        ui.add_space(10.0);

        let mid_db_txt = format_signed_db(state.tone.mid_db);
        if labeled_slider(
            ui,
            t(lang, "中音", "Mid"),
            Some("1 kHz"),
            &mut state.tone.mid_db,
            -TONE_RANGE_DB..=TONE_RANGE_DB,
            TONE_STEP_DB,
            0.0,
            mid_db_txt,
            colors,
        ) {
            act.schedule_debounce = true;
        }

        ui.add_space(10.0);

        let treble_db_txt = format_signed_db(state.tone.treble_db);
        if labeled_slider(
            ui,
            t(lang, "高音", "Treble"),
            Some("6 kHz"),
            &mut state.tone.treble_db,
            -TONE_RANGE_DB..=TONE_RANGE_DB,
            TONE_STEP_DB,
            0.0,
            treble_db_txt,
            colors,
        ) {
            act.schedule_debounce = true;
        }
    });

    ui.add_space(12.0);

    // ─── Bottom Action Bar ──────────────────────────────────────────────────
    let avail = ui.available_width();
    let gap = 10.0;
    let btn_w = ((avail - gap) * 0.5).max(80.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let cal_btn = egui::Button::new(
            RichText::new(t(lang, "扬声器低频校准", "Speaker Calibration"))
                .size(13.0)
                .color(colors.text),
        )
        .fill(colors.card_alt)
        .stroke(egui::Stroke::new(1.0_f32, colors.border))
        .rounding(egui::Rounding::same(9.0));
        if ui
            .add_sized(Vec2::new(btn_w, 38.0), cal_btn)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            act.open_calibration = true;
        }

        let adv_btn = egui::Button::new(
            RichText::new(t(lang, "高级设置 →", "Advanced →"))
                .size(13.0)
                .color(colors.accent_text)
                .strong(),
        )
        .fill(colors.accent)
        .stroke(egui::Stroke::NONE)
        .rounding(Rounding::same(9.0));
        if ui
            .add_sized(Vec2::new(btn_w, 38.0), adv_btn)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            act.open_settings = true;
        }
    });

    act
}

fn format_signed_db(v: f32) -> String {
    if v.abs() < 0.05 {
        "0.0 dB".to_string()
    } else {
        format!("{:+.1} dB", v)
    }
}
