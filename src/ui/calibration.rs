use crate::audio::sweep::SweepPlayer;
use crate::i18n::t;
use crate::model::AppState;
use crate::ui::theme::{
    custom_hslider, custom_log_freq_slider, primary_button, secondary_button, subtle_panel_frame,
    ThemeColors,
};
use egui::{Align, Color32, Layout, Pos2, Rect, RichText, Rounding, Stroke, Vec2};
use std::time::{Duration, Instant};

const BYPASS_SETTLE_DELAY: Duration = Duration::from_millis(160);

pub struct CalibrationModal {
    pub open: bool,
    pub freq_hz: f32,
    pub playing: bool,
    pub bypass_active: bool,
    pub pending_start_at: Option<Instant>,
    pub volume_dirty: bool,
    pub error_msg: Option<String>,
}

impl Default for CalibrationModal {
    fn default() -> Self {
        Self {
            open: false,
            freq_hz: 120.0,
            playing: false,
            bypass_active: false,
            pending_start_at: None,
            volume_dirty: false,
            error_msg: None,
        }
    }
}

pub enum CalibrationOutcome {
    None,
    BypassChanged(bool),
    Completed(f32),
    Skipped,
    Closed { save_settings_only: bool },
}

impl CalibrationModal {
    pub fn open_with(&mut self, current_freq_hz: f32) {
        self.open = true;
        self.freq_hz = current_freq_hz.clamp(60.0, 220.0);
        self.playing = false;
        self.pending_start_at = None;
        self.volume_dirty = false;
        self.error_msg = None;
    }

    pub fn force_stop(&mut self, sweep: &mut SweepPlayer) -> bool {
        sweep.stop();
        self.playing = false;
        self.pending_start_at = None;
        if self.bypass_active {
            self.bypass_active = false;
            return true;
        }
        false
    }

    fn begin_play(&mut self, ctx: &egui::Context) -> CalibrationOutcome {
        self.error_msg = None;
        self.pending_start_at = Some(Instant::now() + BYPASS_SETTLE_DELAY);
        ctx.request_repaint_after(Duration::from_millis(40));
        if !self.bypass_active {
            self.bypass_active = true;
            CalibrationOutcome::BypassChanged(true)
        } else {
            CalibrationOutcome::None
        }
    }

    fn stop_play(&mut self, sweep: &mut SweepPlayer) -> CalibrationOutcome {
        sweep.stop();
        self.playing = false;
        self.pending_start_at = None;
        if self.bypass_active {
            self.bypass_active = false;
            CalibrationOutcome::BypassChanged(false)
        } else {
            CalibrationOutcome::None
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        state: &mut AppState,
        sweep: &mut SweepPlayer,
        colors: &ThemeColors,
    ) -> CalibrationOutcome {
        if !self.open {
            return CalibrationOutcome::None;
        }

        let lang = state.language;
        let mut outcome = CalibrationOutcome::None;

        // Finish deferred playback once Equalizer APO has had ~160 ms to reload the bypass file.
        if let Some(target_at) = self.pending_start_at {
            let now = Instant::now();
            if now >= target_at {
                self.pending_start_at = None;
                match sweep.start(self.freq_hz, state.sweep_volume_db) {
                    Ok(()) => {
                        self.playing = true;
                        self.error_msg = None;
                    }
                    Err(e) => {
                        self.playing = false;
                        self.error_msg = Some(e);
                        if self.bypass_active {
                            self.bypass_active = false;
                            outcome = CalibrationOutcome::BypassChanged(false);
                        }
                    }
                }
            } else {
                ctx.request_repaint_after(target_at.saturating_duration_since(now).min(Duration::from_millis(35)));
            }
        }

        // Keyboard shortcuts for fast hands-on speaker sweep calibration.
        let (k_space, k_left, k_right, k_enter, k_esc, k_shift) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::Space),
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Escape),
                i.modifiers.shift,
            )
        });
        if k_esc {
            sweep.stop();
            self.playing = false;
            self.pending_start_at = None;
            self.bypass_active = false;
            self.open = false;
            let save_only = std::mem::take(&mut self.volume_dirty);
            return CalibrationOutcome::Closed {
                save_settings_only: save_only,
            };
        }
        if k_enter {
            sweep.stop();
            self.playing = false;
            self.pending_start_at = None;
            self.bypass_active = false;
            self.open = false;
            self.volume_dirty = false;
            return CalibrationOutcome::Completed(self.freq_hz);
        }
        if k_left || k_right {
            let step = if k_shift { 1.0 } else { 2.0 };
            // Left = higher Hz (220), Right = lower Hz (60) matching slider direction.
            let delta = if k_left { step } else { -step };
            let next = (self.freq_hz + delta).clamp(60.0, 220.0);
            if (next - self.freq_hz).abs() > 1e-4 {
                self.freq_hz = next;
                if self.playing {
                    sweep.set_frequency(self.freq_hz);
                }
            }
        }
        if k_space {
            if self.playing || self.pending_start_at.is_some() {
                outcome = self.stop_play(sweep);
            } else {
                outcome = self.begin_play(ctx);
            }
        }

        // Subtle backdrop dimmer (on Middle layer, BELOW Foreground modal window!).
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("calib_dim"),
        ));
        painter.rect_filled(screen, Rounding::ZERO, Color32::from_black_alpha(125));

        let mut keep_open = true;
        egui::Window::new(t(lang, "扬声器低频校准", "Speaker Low-End Calibration"))
            .id(egui::Id::new("calibration_modal"))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(392.0, 0.0))
            .open(&mut keep_open)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;

                ui.label(
                    RichText::new(t(
                        lang,
                        "播放纯净正弦波（已自动临时旁路效果），从 220 Hz 缓慢滑向 60 Hz。\n在声音明显变小或刚好听不清的位置停下，然后点击「完成校准」。",
                        "Plays a pure sine tone (effects auto-bypassed). Slowly slide from 220 Hz down to 60 Hz.\nStop where the speaker noticeably drops off, then click Complete.",
                    ))
                    .size(12.0)
                    .color(colors.text_muted),
                );

                // Big Live Frequency Readout Panel
                subtle_panel_frame(colors).show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(format!("{:.0} Hz", self.freq_hz))
                                .size(34.0)
                                .color(colors.accent)
                                .strong(),
                        );
                        let hint = if self.freq_hz >= 170.0 {
                            t(lang, "较高频段 — 大多数轻薄本仍清晰发声", "Upper range — most ultrabooks sound clear")
                        } else if self.freq_hz >= 130.0 {
                            t(lang, "常见笔记本扬声器物理滚降区间", "Typical laptop speaker roll-off zone")
                        } else if self.freq_hz >= 95.0 {
                            t(lang, "较大腔体扬声器物理滚降区间", "Larger-cavity laptop roll-off zone")
                        } else {
                            t(lang, "超低频段 — 确认确实能听到基音而非仅失真", "Sub-bass — verify true pitch, not distortion")
                        };
                        ui.label(RichText::new(hint).size(11.5).color(colors.text_muted));
                    });

                    ui.add_space(6.0);

                    // Visual roll-off gradient bar (220 Hz left -> 60 Hz right)
                    let bar_w = ui.available_width();
                    let (bar_rect, _) =
                        ui.allocate_exact_size(Vec2::new(bar_w, 8.0), egui::Sense::hover());
                    let p = ui.painter();
                    let steps = 24;
                    let step_w = bar_rect.width() / steps as f32;
                    for i in 0..steps {
                        let t_frac = i as f32 / (steps - 1) as f32;
                        let col = if t_frac < 0.45 {
                            crate::ui::theme::lerp_color(colors.green, colors.orange, t_frac / 0.45)
                        } else {
                            crate::ui::theme::lerp_color(
                                colors.orange,
                                colors.red,
                                (t_frac - 0.45) / 0.55,
                            )
                        };
                        let r = Rect::from_min_max(
                            Pos2::new(bar_rect.left() + i as f32 * step_w, bar_rect.top()),
                            Pos2::new(
                                bar_rect.left() + (i + 1) as f32 * step_w + 0.5,
                                bar_rect.bottom(),
                            ),
                        );
                        p.rect_filled(r, Rounding::same(2.0), col);
                    }
                    let l_lo = 60.0_f32.log2();
                    let l_hi = 220.0_f32.log2();
                    let marker_frac =
                        ((l_hi - self.freq_hz.clamp(60.0, 220.0).log2()) / (l_hi - l_lo))
                            .clamp(0.0, 1.0);
                    let marker_x = bar_rect.left() + marker_frac * bar_rect.width();
                    p.line_segment(
                        [
                            Pos2::new(marker_x, bar_rect.top() - 2.0),
                            Pos2::new(marker_x, bar_rect.bottom() + 2.0),
                        ],
                        Stroke::new(2.5_f32, Color32::WHITE),
                    );
                });

                // Reversed logarithmic frequency slider: left 220 Hz -> right 60 Hz
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("220 Hz").size(11.0).color(colors.text_subtle));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new("60 Hz").size(11.0).color(colors.text_subtle));
                        });
                    });
                    if custom_log_freq_slider(
                        ui,
                        &mut self.freq_hz,
                        60.0,
                        220.0,
                        120.0,
                        colors,
                    )
                    .changed()
                    {
                        if self.playing {
                            sweep.set_frequency(self.freq_hz);
                        }
                    }
                });

                // Play/Stop + Safe Audition Volume Control
                ui.horizontal(|ui| {
                    let is_active = self.playing || self.pending_start_at.is_some();
                    let play_label = if self.playing {
                        t(lang, "■ 停止试听", "■ Stop Tone")
                    } else if self.pending_start_at.is_some() {
                        t(lang, "… 正在旁路", "... Bypassing")
                    } else {
                        t(lang, "▶ 播放试听音", "▶ Play Tone")
                    };
                    let btn_resp = if is_active {
                        crate::ui::theme::danger_button(ui, play_label, colors)
                    } else {
                        primary_button(ui, play_label, colors)
                    };
                    if btn_resp.clicked() {
                        if is_active {
                            outcome = self.stop_play(sweep);
                        } else {
                            outcome = self.begin_play(ctx);
                        }
                    }

                    if self.bypass_active {
                        ui.label(
                            RichText::new(t(lang, "● 效果已旁路", "● Bypassed"))
                                .size(11.5)
                                .color(colors.orange),
                        );
                    }
                });

                // Audition volume slider (-30 .. -8 dBFS)
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(t(lang, "试听音量", "Test Vol"))
                            .size(12.0)
                            .color(colors.text_muted),
                    );
                    if custom_hslider(
                        ui,
                        &mut state.sweep_volume_db,
                        -30.0..=-8.0,
                        1.0,
                        -18.0,
                        colors,
                        false,
                    )
                    .changed()
                    {
                        self.volume_dirty = true;
                        if self.playing {
                            sweep.set_volume_db(state.sweep_volume_db);
                        }
                    }
                    ui.label(
                        RichText::new(format!("{:.0} dB", state.sweep_volume_db))
                            .size(11.5)
                            .color(colors.text_muted),
                    );
                });

                if let Some(err) = &self.error_msg {
                    ui.label(RichText::new(err).size(11.5).color(colors.red));
                }

                ui.label(
                    RichText::new(t(
                        lang,
                        "快捷键：空格 播放/停止 · ←/→ 微调 · Enter 完成 · Esc 关闭",
                        "Shortcuts: Space Play/Stop · ←/→ Nudge · Enter Done · Esc Close",
                    ))
                    .size(10.5)
                    .color(colors.text_subtle),
                );

                ui.label(
                    RichText::new(t(
                        lang,
                        "校准仅自动设置分频点与保护参数，不会修改你的音色或 15 段均衡器。",
                        "Calibration updates crossover & protection only — Tone and 15-band EQ stay untouched.",
                    ))
                    .size(11.0)
                    .color(colors.text_subtle),
                );

                ui.separator();

                ui.horizontal(|ui| {
                    if secondary_button(ui, t(lang, "跳过（默认 120 Hz）", "Skip (120 Hz)"), colors)
                        .clicked()
                    {
                        sweep.stop();
                        self.playing = false;
                        self.pending_start_at = None;
                        self.bypass_active = false;
                        self.open = false;
                        self.volume_dirty = false;
                        outcome = CalibrationOutcome::Skipped;
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(ui, t(lang, "完成校准", "Complete"), colors).clicked() {
                            sweep.stop();
                            self.playing = false;
                            self.pending_start_at = None;
                            self.bypass_active = false;
                            self.open = false;
                            self.volume_dirty = false;
                            outcome = CalibrationOutcome::Completed(self.freq_hz);
                        }
                    });
                });
            });

        if !keep_open {
            sweep.stop();
            self.playing = false;
            self.pending_start_at = None;
            self.bypass_active = false;
            self.open = false;
            let save_only = std::mem::take(&mut self.volume_dirty);
            if matches!(outcome, CalibrationOutcome::None) {
                outcome = CalibrationOutcome::Closed {
                    save_settings_only: save_only,
                };
            }
        }

        outcome
    }
}
