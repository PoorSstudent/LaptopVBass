use crate::audio::vst_probe::DllProbeInfo;
use crate::i18n::t;
use crate::model::{
    ApoInstallMode, AppState, AudioDeviceInfo, CloseBehavior, HealthReport, Language,
    PresetShareBundle, ThemePreference, UpdateChannel, APP_GITHUB_REPO, APP_NAME, APP_VERSION,
    CORE_GITHUB_REPO, CORE_NAME_EN, CORE_NAME_ZH, EQUALIZER_APO_URL,
};
use crate::ui::theme::{
    card_frame, chip_button, danger_button, health_pill, primary_button, secondary_button,
    small_toggle_switch, subtle_panel_frame, ThemeColors,
};
use crate::updater::{ComponentUpdateStatus, DualUpdateCheckResult};
use egui::{Align, Layout, RichText, Ui};
use std::path::PathBuf;

pub struct SettingsUiState {
    pub repair_status: Option<(bool, String)>, // (is_error, msg)
    pub share_status: Option<(bool, String)>,  // (is_error, msg)
    pub update_checking: bool,
    pub update_downloading: bool,
    pub update_result: Option<DualUpdateCheckResult>,
    pub update_msg: Option<String>,
}

impl Default for SettingsUiState {
    fn default() -> Self {
        Self {
            repair_status: None,
            share_status: None,
            update_checking: false,
            update_downloading: false,
            update_result: None,
            update_msg: None,
        }
    }
}

pub enum SettingsAction {
    None,
    DebounceFlush,
    ImmediateFlush,
    RefreshSystem,
    ToggleApoMode(String, ApoInstallMode),
    RepairAclAndRestart,
    RestartAudiosrv,
    InjectInclude,
    ResetAudioDefaults,
    DetachAndRestore,
    InstallManualDll(PathBuf),
    CopyDiagnosticReport,
    CheckUpdates,
    UpdateApp,
    UpdateCoreDll,
    ThemeOrLangChanged,
}

/// Tab 3: Audio Devices, Equalizer APO Status & One-Click Repair.
pub fn render_devices_repair_tab(
    ui: &mut Ui,
    state: &mut AppState,
    devices: &[AudioDeviceInfo],
    health: &HealthReport,
    dll_info: &DllProbeInfo,
    apo_dir: Option<&std::path::Path>,
    sandbox_mode: bool,
    s_ui: &mut SettingsUiState,
    colors: &ThemeColors,
) -> SettingsAction {
    let mut act = SettingsAction::None;
    let lang = state.language;

    egui::ScrollArea::vertical()
        .id_salt("devices_repair_scroll")
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;

            // ─── Health Banner & Quick Status ───────────────────────────────
            card_frame(colors).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let pill_txt = match health.level {
                        crate::model::HealthLevel::Green => t(lang, "状态正常", "Healthy"),
                        crate::model::HealthLevel::Orange => t(lang, "需要留意", "Attention"),
                        crate::model::HealthLevel::Red => t(lang, "未生效/异常", "Action Needed"),
                    };
                    let _ = health_pill(ui, health.level, pill_txt, colors);
                    let summary = match lang {
                        Language::Zh => health.summary_zh.as_str(),
                        Language::En => health.summary_en.as_str(),
                    };
                    ui.label(RichText::new(summary).size(12.5).color(colors.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if chip_button(ui, t(lang, "刷新检测", "Refresh"), false, colors).clicked() {
                            act = SettingsAction::RefreshSystem;
                        }
                    });
                });

                if sandbox_mode {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(t(
                            lang,
                            "当前处于沙盒测试模式（--sandbox-apo），不会修改真实系统 Equalizer APO。",
                            "Sandbox mode (--sandbox-apo): live Equalizer APO config is untouched.",
                        ))
                        .size(11.0)
                        .color(colors.orange),
                    );
                }

                if let Some((is_err, msg)) = &s_ui.repair_status {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(msg)
                            .size(11.5)
                            .color(if *is_err { colors.red } else { colors.green }),
                    );
                }

                if !health.issues.is_empty() {
                    ui.add_space(6.0);
                    for issue in &health.issues {
                        subtle_panel_frame(colors).show(ui, |ui| {
                            let (dot, _) = colors.health_colors(issue.level);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("●").size(12.0).color(dot));
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    ui.label(
                                        RichText::new(match lang {
                                            Language::Zh => &issue.title_zh,
                                            Language::En => &issue.title_en,
                                        })
                                        .size(12.5)
                                        .color(colors.text)
                                        .strong(),
                                    );
                                    ui.label(
                                        RichText::new(match lang {
                                            Language::Zh => &issue.detail_zh,
                                            Language::En => &issue.detail_en,
                                        })
                                        .size(11.5)
                                        .color(colors.text_muted),
                                    );
                                });
                            });
                        });
                    }
                }
            });

            // ─── Equalizer APO & Core DLL Card ──────────────────────────────
            card_frame(colors).show(ui, |ui| {
                ui.label(
                    RichText::new(t(lang, "Equalizer APO 与算法核心", "Equalizer APO & Core DLL"))
                        .size(14.5)
                        .color(colors.text)
                        .strong(),
                );
                ui.add_space(6.0);

                if let Some(dir) = apo_dir {
                    ui.label(
                        RichText::new(format!(
                            "{}: {}",
                            t(lang, "安装目录", "Install Path"),
                            dir.display()
                        ))
                        .size(12.0)
                        .color(colors.text_muted),
                    );
                } else {
                    ui.label(
                        RichText::new(t(
                            lang,
                            "未检测到 Equalizer APO，请先下载安装官方版本（支持任意盘符）。",
                            "Equalizer APO not detected. Please install the official release (any drive supported).",
                        ))
                        .size(12.0)
                        .color(colors.red),
                    );
                    ui.hyperlink_to(
                        t(lang, "打开 Equalizer APO 官方下载页", "Open Equalizer APO Download Page"),
                        EQUALIZER_APO_URL,
                    );
                }

                let dll_label = if dll_info.valid_vst2 {
                    format!(
                        "{}: {} ({})",
                        t(lang, "算法核心", "Core DLL"),
                        dll_info.product_string.as_deref().unwrap_or("LaptopVBass"),
                        if health.dll_acl_ok {
                            t(lang, "ACL 正常", "ACL OK")
                        } else {
                            t(lang, "ACL 缺失", "ACL Missing")
                        }
                    )
                } else if dll_info.exists {
                    t(
                        lang,
                        "算法核心: 文件存在但 VST2 校验失败",
                        "Core DLL: file exists but failed VST2 probe",
                    )
                    .to_string()
                } else {
                    t(
                        lang,
                        "算法核心: 未找到 LaptopVBass.dll",
                        "Core DLL: LaptopVBass.dll not found",
                    )
                    .to_string()
                };
                ui.label(
                    RichText::new(dll_label).size(12.0).color(if dll_info.valid_vst2 && health.dll_acl_ok {
                        colors.text
                    } else {
                        colors.orange
                    }),
                );

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if let Some(dir) = apo_dir {
                        if secondary_button(ui, t(lang, "打开目录", "Open Folder"), colors)
                            .clicked()
                        {
                            crate::apo::repair::open_folder_in_explorer(dir);
                        }
                    }
                    if secondary_button(
                        ui,
                        t(lang, "手动安装/替换 .dll", "Install / Replace .dll"),
                        colors,
                    )
                    .clicked()
                    {
                        if let Some(path) = crate::ui::file_dialog::open_file_dialog(
                            t(lang, "选择 LaptopVBass.dll", "Select LaptopVBass.dll"),
                            &[("VST2 Plugin (*.dll)", "*.dll")],
                        ) {
                            act = SettingsAction::InstallManualDll(path);
                        }
                    }
                    if secondary_button(
                        ui,
                        t(lang, "打开系统声音设置", "Sound Settings"),
                        colors,
                    )
                    .clicked()
                    {
                        crate::apo::repair::open_windows_sound_settings();
                    }
                });
            });

            // ─── Audio Devices Card ─────────────────────────────────────────
            card_frame(colors).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(t(lang, "输出音频设备", "Output Devices"))
                            .size(14.5)
                            .color(colors.text)
                            .strong(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(t(lang, "自动锁定内置扬声器", "Auto-lock built-in speaker"))
                                .size(11.5)
                                .color(colors.text_muted),
                        );
                        if small_toggle_switch(ui, &mut state.auto_lock_builtin_speaker, colors)
                            .changed()
                        {
                            act = SettingsAction::ImmediateFlush;
                        }
                    });
                });
                ui.add_space(6.0);

                if devices.is_empty() {
                    ui.label(
                        RichText::new(t(lang, "未枚举到可用输出设备。", "No output devices found."))
                            .size(12.0)
                            .color(colors.text_subtle),
                    );
                } else {
                    for dev in devices {
                        subtle_panel_frame(colors).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let kind_badge = if dev.is_builtin_speaker {
                                    (t(lang, "内置扬声器", "Built-in"), colors.green)
                                } else {
                                    (t(lang, "耳机/外设", "Ext/HP"), colors.orange)
                                };
                                ui.label(
                                    RichText::new(format!("[{}]", kind_badge.0))
                                        .size(11.0)
                                        .color(kind_badge.1)
                                        .strong(),
                                );
                                let title = if dev.is_default {
                                    format!("{} ★", dev.name)
                                } else {
                                    dev.name.clone()
                                };
                                let name_max = (ui.available_width() - 185.0).max(120.0);
                                ui.add_sized(
                                    egui::Vec2::new(name_max, 18.0),
                                    egui::Label::new(
                                        RichText::new(title).size(12.5).color(colors.text),
                                    )
                                    .truncate(),
                                );

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if !state.auto_lock_builtin_speaker {
                                        let sel = dev.apo_selector();
                                        let mut checked =
                                            state.selected_device_selectors.contains(&sel);
                                        if ui.checkbox(&mut checked, "").changed() {
                                            if checked {
                                                state.selected_device_selectors.push(sel);
                                            } else {
                                                state
                                                    .selected_device_selectors
                                                    .retain(|x| x != &sel);
                                            }
                                            act = SettingsAction::ImmediateFlush;
                                        }
                                    }

                                    let apo_txt = if dev.apo_installed {
                                        match dev.apo_mode {
                                            Some(ApoInstallMode::SfxEfx) => "APO: SFX/EFX",
                                            Some(ApoInstallMode::LfxGfx) => "APO: LFX/GFX",
                                            None => "APO: OK",
                                        }
                                    } else {
                                        t(lang, "未挂载", "No APO")
                                    };
                                    ui.label(
                                        RichText::new(apo_txt).size(11.0).color(if dev.apo_installed {
                                            colors.green
                                        } else {
                                            colors.text_subtle
                                        }),
                                    );

                                    if dev.apo_installed && !dev.guid.is_empty() {
                                        let next_mode = match dev.apo_mode {
                                            Some(ApoInstallMode::SfxEfx) => ApoInstallMode::LfxGfx,
                                            _ => ApoInstallMode::SfxEfx,
                                        };
                                        if chip_button(ui, "SFX↔LFX", false, colors).clicked() {
                                            act = SettingsAction::ToggleApoMode(
                                                dev.guid.clone(),
                                                next_mode,
                                            );
                                        }
                                    }
                                });
                            });
                        });
                    }
                }
            });

            // ─── Conflicts Card ─────────────────────────────────────────────
            if !health.conflicts.is_empty() {
                card_frame(colors).show(ui, |ui| {
                    ui.label(
                        RichText::new(t(lang, "检测到可能冲突的音效服务", "Potential Audio Conflicts"))
                            .size(14.0)
                            .color(colors.orange)
                            .strong(),
                    );
                    ui.add_space(4.0);
                    for c in &health.conflicts {
                        ui.label(
                            RichText::new(format!(
                                "• {} — {}",
                                c.name,
                                match lang {
                                    Language::Zh => &c.detail_zh,
                                    Language::En => &c.detail_en,
                                }
                            ))
                            .size(12.0)
                            .color(colors.text_muted),
                        );
                    }
                });
            }

            // ─── One-Click Repair & Diagnostics ─────────────────────────────
            card_frame(colors).show(ui, |ui| {
                ui.label(
                    RichText::new(t(lang, "一键排障与恢复", "One-Click Repair & Diagnostics"))
                        .size(14.5)
                        .color(colors.text)
                        .strong(),
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if primary_button(
                        ui,
                        t(lang, "修复权限并重启音频服务", "Fix ACL & Restart Audio"),
                        colors,
                    )
                    .clicked()
                    {
                        act = SettingsAction::RepairAclAndRestart;
                    }
                    if secondary_button(ui, t(lang, "挂载 config.txt", "Mount Include"), colors)
                        .clicked()
                    {
                        act = SettingsAction::InjectInclude;
                    }
                    if secondary_button(ui, t(lang, "仅重启 Audiosrv", "Restart Audiosrv"), colors)
                        .clicked()
                    {
                        act = SettingsAction::RestartAudiosrv;
                    }
                    if secondary_button(
                        ui,
                        t(lang, "复制脱敏诊断报告", "Copy Diagnostic Report"),
                        colors,
                    )
                    .clicked()
                    {
                        act = SettingsAction::CopyDiagnosticReport;
                    }
                });

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);

                ui.horizontal_wrapped(|ui| {
                    if secondary_button(
                        ui,
                        t(lang, "重置音效参数（保留挂载）", "Reset Tuning Defaults"),
                        colors,
                    )
                    .clicked()
                    {
                        act = SettingsAction::ResetAudioDefaults;
                    }
                    if danger_button(
                        ui,
                        t(lang, "解除接管并还原原 config.txt", "Detach & Restore config.txt"),
                        colors,
                    )
                    .clicked()
                    {
                        act = SettingsAction::DetachAndRestore;
                    }
                });
            });
        });

    act
}

/// Tab 4: General, Preset Sharing, Dual-Repo Updater & About/Licenses.
pub fn render_general_about_tab(
    ui: &mut Ui,
    state: &mut AppState,
    dll_info: &DllProbeInfo,
    s_ui: &mut SettingsUiState,
    colors: &ThemeColors,
) -> SettingsAction {
    let mut act = SettingsAction::None;
    let lang = state.language;

    egui::ScrollArea::vertical()
        .id_salt("general_about_scroll")
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;

            // ─── Appearance & Close Behavior ────────────────────────────────
            card_frame(colors).show(ui, |ui| {
                ui.label(
                    RichText::new(t(lang, "通用设置", "General"))
                        .size(14.5)
                        .color(colors.text)
                        .strong(),
                );
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    ui.label(RichText::new(t(lang, "外观主题", "Theme")).size(12.5).color(colors.text_muted));
                    for &(pref, zh, en) in &[
                        (ThemePreference::System, "跟随系统", "System"),
                        (ThemePreference::Light, "浅色", "Light"),
                        (ThemePreference::Dark, "深色", "Dark"),
                    ] {
                        if chip_button(ui, t(lang, zh, en), state.theme == pref, colors).clicked() {
                            state.theme = pref;
                            act = SettingsAction::ThemeOrLangChanged;
                        }
                    }
                });

                ui.horizontal(|ui| {
                    ui.label(RichText::new(t(lang, "界面语言", "Language")).size(12.5).color(colors.text_muted));
                    if chip_button(ui, "中文", state.language == Language::Zh, colors).clicked() {
                        state.language = Language::Zh;
                        act = SettingsAction::ThemeOrLangChanged;
                    }
                    if chip_button(ui, "English", state.language == Language::En, colors).clicked() {
                        state.language = Language::En;
                        act = SettingsAction::ThemeOrLangChanged;
                    }
                });

                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t(lang, "关闭窗口时", "On Window Close"))
                            .size(12.5)
                            .color(colors.text_muted),
                    );
                    if chip_button(
                        ui,
                        t(lang, "彻底退出（0 后台占用）", "Exit Completely (0 MB RAM)"),
                        state.close_behavior == CloseBehavior::ExitZeroRam,
                        colors,
                    )
                    .clicked()
                    {
                        state.close_behavior = CloseBehavior::ExitZeroRam;
                        act = SettingsAction::ImmediateFlush;
                    }
                    if chip_button(
                        ui,
                        t(lang, "最小化到托盘", "Minimize to Tray"),
                        state.close_behavior == CloseBehavior::MinimizeToTray,
                        colors,
                    )
                    .clicked()
                    {
                        state.close_behavior = CloseBehavior::MinimizeToTray;
                        act = SettingsAction::ImmediateFlush;
                    }
                });

                ui.label(
                    RichText::new(t(
                        lang,
                        "本软件不会添加任何开机自启项；音频处理由 Equalizer APO 在系统层独立运行。",
                        "No autostart entries are ever added. Audio processing runs natively inside Equalizer APO.",
                    ))
                    .size(11.0)
                    .color(colors.text_subtle),
                );
            });

            // ─── Preset Sharing (.json) ─────────────────────────────────────
            card_frame(colors).show(ui, |ui| {
                ui.label(
                    RichText::new(t(lang, "配置分享（.json）", "Preset Sharing (.json)"))
                        .size(14.5)
                        .color(colors.text)
                        .strong(),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if secondary_button(ui, t(lang, "导出预设文件", "Export Preset JSON"), colors)
                        .clicked()
                    {
                        if let Some(path) = crate::ui::file_dialog::save_file_dialog(
                            t(lang, "导出 LaptopVBass 预设", "Export LaptopVBass Preset"),
                            "LaptopVBass-Preset.json",
                            "json",
                            &[("JSON Preset (*.json)", "*.json")],
                        ) {
                            let bundle =
                                PresetShareBundle::from_state("Shared Preset".to_string(), state);
                            match serde_json::to_string_pretty(&bundle)
                                .map_err(|e| e.to_string())
                                .and_then(|s| std::fs::write(&path, s).map_err(|e| e.to_string()))
                            {
                                Ok(()) => {
                                    s_ui.share_status = Some((
                                        false,
                                        format!(
                                            "{} {}",
                                            t(lang, "已导出至", "Exported to"),
                                            path.display()
                                        ),
                                    ));
                                }
                                Err(e) => {
                                    s_ui.share_status = Some((true, e));
                                }
                            }
                        }
                    }

                    if secondary_button(ui, t(lang, "导入预设文件", "Import Preset JSON"), colors)
                        .clicked()
                    {
                        if let Some(path) = crate::ui::file_dialog::open_file_dialog(
                            t(lang, "导入 LaptopVBass 预设", "Import LaptopVBass Preset"),
                            &[("JSON Preset (*.json)", "*.json")],
                        ) {
                            match std::fs::read_to_string(&path)
                                .map_err(|e| e.to_string())
                                .and_then(|s| {
                                    serde_json::from_str::<PresetShareBundle>(&s)
                                        .map_err(|e| e.to_string())
                                }) {
                                Ok(bundle) => {
                                    state.vb = bundle.vb;
                                    state.vb.clamp_all();
                                    state.tone = bundle.tone;
                                    state.tone.clamp_all();
                                    state.eq15 = bundle.eq15;
                                    s_ui.share_status = Some((
                                        false,
                                        format!(
                                            "{} {}",
                                            t(lang, "已导入预设：", "Imported preset: "),
                                            bundle.name
                                        ),
                                    ));
                                    act = SettingsAction::ImmediateFlush;
                                }
                                Err(e) => {
                                    s_ui.share_status = Some((true, e));
                                }
                            }
                        }
                    }
                });

                if let Some((is_err, msg)) = &s_ui.share_status {
                    ui.label(
                        RichText::new(msg)
                            .size(11.5)
                            .color(if *is_err { colors.red } else { colors.green }),
                    );
                }
            });

            // ─── Dual-Repo Independent GitHub Updater ───────────────────────
            card_frame(colors).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(t(lang, "双仓库独立更新", "Independent Dual-Repo Updates"))
                            .size(14.5)
                            .color(colors.text)
                            .strong(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_enabled_ui(!s_ui.update_checking && !s_ui.update_downloading, |ui| {
                            let label = if s_ui.update_checking {
                                t(lang, "检查中…", "Checking...")
                            } else {
                                t(lang, "检查更新", "Check Updates")
                            };
                            if primary_button(ui, label, colors).clicked() {
                                act = SettingsAction::CheckUpdates;
                            }
                        });
                    });
                });
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    ui.label(RichText::new(t(lang, "更新通道", "Channel")).size(12.0).color(colors.text_muted));
                    if chip_button(
                        ui,
                        t(lang, "含 Alpha 预发布", "Include Alpha"),
                        state.update_channel == UpdateChannel::IncludeAlpha,
                        colors,
                    )
                    .clicked()
                    {
                        state.update_channel = UpdateChannel::IncludeAlpha;
                        act = SettingsAction::ImmediateFlush;
                    }
                    if chip_button(
                        ui,
                        t(lang, "仅正式版", "Stable Only"),
                        state.update_channel == UpdateChannel::StableOnly,
                        colors,
                    )
                    .clicked()
                    {
                        state.update_channel = UpdateChannel::StableOnly;
                        act = SettingsAction::ImmediateFlush;
                    }
                });

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(t(lang, "代理覆盖（可选）", "Proxy (optional)"))
                            .size(12.0)
                            .color(colors.text_muted),
                    );
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut state.proxy_override)
                                .hint_text("http://127.0.0.1:7890")
                                .desired_width(220.0),
                        )
                        .changed()
                    {
                        act = SettingsAction::DebounceFlush;
                    }
                });

                ui.add_space(4.0);
                // App row
                let app_status = s_ui.update_result.as_ref().map(|r| &r.app);
                if render_update_row(
                    ui,
                    lang,
                    APP_NAME,
                    APP_VERSION,
                    app_status,
                    s_ui.update_downloading,
                    colors,
                ) {
                    act = SettingsAction::UpdateApp;
                }

                // Core DLL row
                let core_name = t(lang, CORE_NAME_ZH, CORE_NAME_EN);
                let core_ver = dll_info
                    .version_string
                    .as_deref()
                    .unwrap_or(t(lang, "未安装", "Not installed"));
                let core_status = s_ui.update_result.as_ref().map(|r| &r.core_dll);
                if render_update_row(
                    ui,
                    lang,
                    core_name,
                    core_ver,
                    core_status,
                    s_ui.update_downloading,
                    colors,
                ) {
                    act = SettingsAction::UpdateCoreDll;
                }

                if let Some(msg) = &s_ui.update_msg {
                    ui.label(RichText::new(msg).size(11.5).color(colors.accent));
                }
            });

            // ─── About & Licenses ───────────────────────────────────────────
            card_frame(colors).show(ui, |ui| {
                ui.label(
                    RichText::new(t(lang, "关于与开源协议", "About & Open-Source Licenses"))
                        .size(14.5)
                        .color(colors.text)
                        .strong(),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("{} v{}  ·  MIT License", APP_NAME, APP_VERSION))
                        .size(12.5)
                        .color(colors.text),
                );
                ui.label(
                    RichText::new(t(
                        lang,
                        "纯 Rust 原生 GUI（egui / eframe + glow OpenGL），与算法核心及 Equalizer APO 完全解耦。",
                        "Pure-Rust native GUI (egui / eframe + glow OpenGL), fully decoupled from core DLL & Equalizer APO.",
                    ))
                    .size(11.5)
                    .color(colors.text_muted),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.hyperlink_to(
                        format!("GitHub: {}", APP_GITHUB_REPO),
                        format!("https://github.com/{}", APP_GITHUB_REPO),
                    );
                    ui.label("·");
                    ui.hyperlink_to(
                        format!("Core: {}", CORE_GITHUB_REPO),
                        format!("https://github.com/{}", CORE_GITHUB_REPO),
                    );
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new(t(
                        lang,
                        "第三方依赖：Equalizer APO 为独立官方未修改程序，遵循 GPL v2 协议，源码获取：",
                        "Third-party: Equalizer APO is an unmodified official program under GPL v2. Source:",
                    ))
                    .size(11.0)
                    .color(colors.text_subtle),
                );
                ui.hyperlink_to(EQUALIZER_APO_URL, EQUALIZER_APO_URL);
            });
        });

    act
}

fn render_update_row(
    ui: &mut Ui,
    lang: Language,
    title: &str,
    current_ver: &str,
    status: Option<&ComponentUpdateStatus>,
    downloading: bool,
    colors: &ThemeColors,
) -> bool {
    let mut clicked = false;
    subtle_panel_frame(colors).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new(title).size(12.5).color(colors.text).strong());
                ui.label(
                    RichText::new(format!("{}: {}", t(lang, "当前", "Current"), current_ver))
                        .size(11.0)
                        .color(colors.text_muted),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(st) = status {
                    if st.error.is_some() {
                        ui.label(
                            RichText::new(t(lang, "检查失败", "Check failed"))
                                .size(11.0)
                                .color(colors.red),
                        );
                    } else if st.update_available {
                        if let Some(rel) = &st.latest {
                            ui.add_enabled_ui(!downloading, |ui| {
                                let label = format!(
                                    "{} {}",
                                    t(lang, "更新至", "Update to"),
                                    rel.version
                                );
                                if primary_button(ui, &label, colors).clicked() {
                                    clicked = true;
                                }
                            });
                        }
                    } else {
                        ui.label(
                            RichText::new(t(lang, "已是最新", "Up to date"))
                                .size(11.5)
                                .color(colors.green),
                        );
                    }
                }
            });
        });
        if let Some(err) = status.and_then(|s| s.error.as_deref()) {
            ui.add_space(3.0);
            ui.label(RichText::new(err).size(11.0).color(colors.red));
        }
    });
    clicked
}
