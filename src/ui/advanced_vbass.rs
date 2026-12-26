use crate::i18n::t;
use crate::model::{AppState, CustomPreset, PluginTopology};
use crate::ui::theme::{
    card_frame, chip_button, danger_button, labeled_slider, primary_button, secondary_button,
    small_toggle_switch, subtle_panel_frame, ThemeColors,
};
use egui::{Align, Layout, RichText, Ui};

pub struct AdvancedVbUiState {
    pub new_preset_name: String,
    pub status_msg: Option<String>,
}

impl Default for AdvancedVbUiState {
    fn default() -> Self {
        Self {
            new_preset_name: String::new(),
            status_msg: None,
        }
    }
}

pub enum AdvancedVbAction {
    None,
    Debounce,
    Immediate,
    OpenCalibration,
}

pub fn render_advanced_vbass_tab(
    ui: &mut Ui,
    state: &mut AppState,
    vb_ui: &mut AdvancedVbUiState,
    colors: &ThemeColors,
) -> AdvancedVbAction {
    let mut act = AdvancedVbAction::None;
    let lang = state.language;

    egui::ScrollArea::vertical()
        .id_salt("adv_vbass_scroll")
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;

            // ─── Topology & Calibration Card ────────────────────────────────
            card_frame(colors).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(t(lang, "插件挂载拓扑", "Plugin Topology"))
                            .size(14.5)
                            .color(colors.text)
                            .strong(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_button(
                            ui,
                            t(lang, "扬声器低频校准", "Speaker Calibration"),
                            colors,
                        )
                        .clicked()
                        {
                            act = AdvancedVbAction::OpenCalibration;
                        }
                    });
                });
                ui.add_space(6.0);

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for &(topo, zh, en) in &[
                        (
                            PluginTopology::PrePostSandwich,
                            "Pre+Post 三明治（推荐）",
                            "Pre+Post Sandwich (Rec.)",
                        ),
                        (PluginTopology::AllInOne, "单实例 All-in-One", "All-in-One"),
                        (PluginTopology::PreOnly, "仅 Pre-EQ", "Pre-EQ Only"),
                        (PluginTopology::PostOnly, "仅 Post-EQ", "Post-EQ Only"),
                    ] {
                        let active = state.vb.topology == topo;
                        if chip_button(ui, t(lang, zh, en), active, colors).clicked() {
                            state.vb.topology = topo;
                            act = AdvancedVbAction::Immediate;
                        }
                    }
                });

                ui.add_space(4.0);
                let topo_desc = match state.vb.topology {
                    PluginTopology::PrePostSandwich => t(
                        lang,
                        "低音合成置于 EQ 前，音色/15段EQ 在中间，过载保护置于末尾（最佳音质与安全性）。",
                        "Synthesis before EQ, Tone/15-band EQ in middle, excursion protection last (best quality & safety).",
                    ),
                    PluginTopology::AllInOne => t(
                        lang,
                        "单实例完成全部处理（Mode 0.0），适合轻量配置。",
                        "Single plugin instance (Mode 0.0) for minimal chains.",
                    ),
                    PluginTopology::PreOnly => t(
                        lang,
                        "仅启用前置虚拟低音合成（Mode 0.5），无后置冲程保护。",
                        "Pre-EQ synthesis only (Mode 0.5), no post-EQ excursion protection.",
                    ),
                    PluginTopology::PostOnly => t(
                        lang,
                        "仅启用后置扬声器保护与真峰值限幅（Mode 1.0）。",
                        "Post-EQ speaker protection & true-peak limiter only (Mode 1.0).",
                    ),
                };
                ui.label(RichText::new(topo_desc).size(11.5).color(colors.text_muted));
            });

            // ─── Core 8-Parameter Panel ─────────────────────────────────────
            card_frame(colors).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(t(lang, "虚拟低音完整参数（8 项）", "Full Virtual Bass Parameters (8)"))
                            .size(14.5)
                            .color(colors.text)
                            .strong(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if chip_button(ui, t(lang, "恢复默认", "Defaults"), false, colors).clicked()
                        {
                            let enabled = state.vb.enabled;
                            state.vb = crate::model::VbParams::default();
                            state.vb.enabled = enabled;
                            act = AdvancedVbAction::Immediate;
                        }
                    });
                });
                ui.add_space(8.0);

                // Cutoff
                let cutoff_txt = format!("{:.0} Hz", state.vb.cutoff_hz);
                if labeled_slider(
                    ui,
                    t(lang, "分频截止频率 (Cutoff)", "Cutoff Frequency"),
                    Some("80 – 220 Hz"),
                    &mut state.vb.cutoff_hz,
                    80.0..=220.0,
                    1.0,
                    120.0,
                    cutoff_txt,
                    colors,
                ) {
                    act = AdvancedVbAction::Debounce;
                }
                ui.add_space(6.0);

                // Bass + Expert Unlock 300%
                let max_bass = if state.vb.expert_unlock_300 {
                    300.0
                } else {
                    200.0
                };
                let bass_txt = format!("{:.0}%", state.vb.bass_pct);
                if labeled_slider(
                    ui,
                    t(lang, "虚拟低音强度 (Bass)", "Bass Strength"),
                    Some(if state.vb.expert_unlock_300 {
                        "0 – 300%"
                    } else {
                        "0 – 200%"
                    }),
                    &mut state.vb.bass_pct,
                    0.0..=max_bass,
                    1.0,
                    100.0,
                    bass_txt,
                    colors,
                ) {
                    act = AdvancedVbAction::Debounce;
                }
                ui.horizontal(|ui| {
                    if small_toggle_switch(ui, &mut state.vb.expert_unlock_300, colors).changed() {
                        state.vb.clamp_all();
                        act = AdvancedVbAction::Immediate;
                    }
                    ui.label(
                        RichText::new(t(
                            lang,
                            "解锁 300%（专家模式，过高可能增大听感失真）",
                            "Unlock 300% (expert; extreme levels may add distortion)",
                        ))
                        .size(11.5)
                        .color(if state.vb.expert_unlock_300 {
                            colors.orange
                        } else {
                            colors.text_muted
                        }),
                    );
                });
                ui.add_space(8.0);

                // Warmth
                let warmth_txt = format!("{:.0}%", state.vb.warmth_pct);
                if labeled_slider(
                    ui,
                    t(lang, "谐波温暖度 (Warmth)", "Harmonic Warmth"),
                    Some(t(lang, "低值更清亮，高值更厚暖", "Lower = crisp, higher = warm")),
                    &mut state.vb.warmth_pct,
                    0.0..=100.0,
                    1.0,
                    50.0,
                    warmth_txt,
                    colors,
                ) {
                    act = AdvancedVbAction::Debounce;
                }
                ui.add_space(6.0);

                // IsoAdpt
                let iso_txt = format!("{:.0}%", state.vb.iso_adpt_pct);
                if labeled_slider(
                    ui,
                    t(lang, "等响度自适应 (IsoAdpt)", "ISO 226 Adaptation"),
                    Some(t(lang, "小音量下自动保持低频丰满度", "Preserves bass fullness at low volume")),
                    &mut state.vb.iso_adpt_pct,
                    0.0..=100.0,
                    1.0,
                    60.0,
                    iso_txt,
                    colors,
                ) {
                    act = AdvancedVbAction::Debounce;
                }
                ui.add_space(8.0);

                // BoxF0 + Independent Post-EQ BoxF0
                let box_f0_txt = format!("{:.0} Hz", state.vb.box_f0_hz);
                if labeled_slider(
                    ui,
                    t(lang, "腔体谐振频率 (BoxF0)", "Enclosure Resonance (BoxF0)"),
                    Some("120 – 650 Hz"),
                    &mut state.vb.box_f0_hz,
                    120.0..=650.0,
                    1.0,
                    240.0,
                    box_f0_txt,
                    colors,
                ) {
                    act = AdvancedVbAction::Debounce;
                }
                ui.horizontal(|ui| {
                    if small_toggle_switch(ui, &mut state.vb.post_box_f0_independent, colors)
                        .changed()
                    {
                        if state.vb.post_box_f0_independent {
                            state.vb.post_box_f0_hz = state.vb.box_f0_hz;
                        }
                        act = AdvancedVbAction::Immediate;
                    }
                    ui.label(
                        RichText::new(t(
                            lang,
                            "为 Post-EQ 单独设置 BoxF0",
                            "Independent Post-EQ BoxF0",
                        ))
                        .size(11.5)
                        .color(colors.text_muted),
                    );
                });
                if state.vb.post_box_f0_independent {
                    subtle_panel_frame(colors).show(ui, |ui| {
                        let post_f0_txt = format!("{:.0} Hz", state.vb.post_box_f0_hz);
                        if labeled_slider(
                            ui,
                            t(lang, "Post-EQ BoxF0", "Post-EQ BoxF0"),
                            Some("120 – 650 Hz"),
                            &mut state.vb.post_box_f0_hz,
                            120.0..=650.0,
                            1.0,
                            240.0,
                            post_f0_txt,
                            colors,
                        ) {
                            act = AdvancedVbAction::Debounce;
                        }
                    });
                }
                ui.add_space(8.0);

                // Protect + Independent Post-EQ Protect
                let prot_txt = format!("{:.1} dBFS", state.vb.protect_db);
                if labeled_slider(
                    ui,
                    t(lang, "冲程保护阈值 (Protect)", "Excursion Protect"),
                    Some(t(lang, "越低越保守保护扬声器", "Lower = stricter speaker protection")),
                    &mut state.vb.protect_db,
                    -18.0..=0.0,
                    0.5,
                    -4.0,
                    prot_txt,
                    colors,
                ) {
                    act = AdvancedVbAction::Debounce;
                }
                ui.horizontal(|ui| {
                    if small_toggle_switch(ui, &mut state.vb.post_protect_independent, colors)
                        .changed()
                    {
                        if state.vb.post_protect_independent {
                            state.vb.post_protect_db = state.vb.protect_db;
                        }
                        act = AdvancedVbAction::Immediate;
                    }
                    ui.label(
                        RichText::new(t(
                            lang,
                            "为 Post-EQ 单独设置 Protect",
                            "Independent Post-EQ Protect",
                        ))
                        .size(11.5)
                        .color(colors.text_muted),
                    );
                });
                if state.vb.post_protect_independent {
                    subtle_panel_frame(colors).show(ui, |ui| {
                        let post_prot_txt = format!("{:.1} dBFS", state.vb.post_protect_db);
                        if labeled_slider(
                            ui,
                            t(lang, "Post-EQ Protect", "Post-EQ Protect"),
                            Some("-18 – 0 dBFS"),
                            &mut state.vb.post_protect_db,
                            -18.0..=0.0,
                            0.5,
                            -4.0,
                            post_prot_txt,
                            colors,
                        ) {
                            act = AdvancedVbAction::Debounce;
                        }
                    });
                }
                ui.add_space(8.0);

                // Ceiling
                let ceil_txt = format!("{:.1} dBTP", state.vb.ceiling_dbtp);
                if labeled_slider(
                    ui,
                    t(lang, "真峰值上限 (Ceiling)", "True-Peak Ceiling"),
                    Some("-3.0 – -0.3 dBTP (4× Polyphase)"),
                    &mut state.vb.ceiling_dbtp,
                    -3.0..=-0.3,
                    0.1,
                    -1.0,
                    ceil_txt,
                    colors,
                ) {
                    act = AdvancedVbAction::Debounce;
                }
            });

            // ─── Custom Presets Save / Load / Delete ────────────────────────
            card_frame(colors).show(ui, |ui| {
                ui.label(
                    RichText::new(t(lang, "自定义预设", "Custom Presets"))
                        .size(14.5)
                        .color(colors.text)
                        .strong(),
                );
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    let hint = t(lang, "输入预设名称…", "Preset name...");
                    ui.add(
                        egui::TextEdit::singleline(&mut vb_ui.new_preset_name)
                            .hint_text(hint)
                            .desired_width(240.0),
                    );
                    if primary_button(ui, t(lang, "保存当前预设", "Save Current"), colors).clicked()
                    {
                        let trimmed = vb_ui.new_preset_name.trim().to_string();
                        if !trimmed.is_empty() {
                            state.custom_presets.retain(|p| p.name != trimmed);
                            state.custom_presets.push(CustomPreset {
                                name: trimmed.clone(),
                                vb: state.vb.clone(),
                                tone: state.tone,
                                eq15: state.eq15.clone(),
                            });
                            vb_ui.new_preset_name.clear();
                            vb_ui.status_msg = Some(format!(
                                "{}{}",
                                t(lang, "已保存预设：", "Saved preset: "),
                                trimmed
                            ));
                            act = AdvancedVbAction::Immediate;
                        }
                    }
                });

                if let Some(msg) = &vb_ui.status_msg {
                    ui.label(RichText::new(msg).size(11.5).color(colors.green));
                }

                if state.custom_presets.is_empty() {
                    ui.label(
                        RichText::new(t(
                            lang,
                            "暂无自定义预设。保存时会同时记录虚拟低音、主页音色与 15 段均衡器。",
                            "No custom presets yet. Saving captures VBass, Quick Tone, and 15-band EQ.",
                        ))
                        .size(11.5)
                        .color(colors.text_subtle),
                    );
                } else {
                    ui.add_space(4.0);
                    let mut load_idx: Option<usize> = None;
                    let mut del_idx: Option<usize> = None;
                    for (idx, preset) in state.custom_presets.iter().enumerate() {
                        subtle_panel_frame(colors).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&preset.name)
                                        .size(13.0)
                                        .color(colors.text)
                                        .strong(),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{:.0} Hz · {:.0}%",
                                        preset.vb.cutoff_hz, preset.vb.bass_pct
                                    ))
                                    .size(11.5)
                                    .color(colors.text_muted),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if danger_button(ui, t(lang, "删除", "Delete"), colors).clicked()
                                    {
                                        del_idx = Some(idx);
                                    }
                                    if secondary_button(ui, t(lang, "加载", "Load"), colors)
                                        .clicked()
                                    {
                                        load_idx = Some(idx);
                                    }
                                });
                            });
                        });
                    }
                    if let Some(i) = load_idx {
                        let p = state.custom_presets[i].clone();
                        state.vb = p.vb;
                        if state.vb.bass_pct > 200.0 {
                            state.vb.expert_unlock_300 = true;
                        }
                        state.vb.clamp_all();
                        state.tone = p.tone;
                        state.tone.clamp_all();
                        state.eq15 = p.eq15;
                        vb_ui.status_msg = Some(format!(
                            "{}{}",
                            t(lang, "已加载预设：", "Loaded preset: "),
                            p.name
                        ));
                        act = AdvancedVbAction::Immediate;
                    }
                    if let Some(i) = del_idx {
                        let removed = state.custom_presets.remove(i);
                        vb_ui.status_msg = Some(format!(
                            "{}{}",
                            t(lang, "已删除预设：", "Deleted preset: "),
                            removed.name
                        ));
                        act = AdvancedVbAction::Immediate;
                    }
                }
            });
        });

    act
}
