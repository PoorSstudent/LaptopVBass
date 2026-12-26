use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use crate::model::{AppState, Eq15State, PluginTopology, ToneState, VbParams, APP_VERSION, EQ15_FREQS, EQ15_RANGE_DB};

fn format_db_compact(val: f32) -> String {
    let v = if val.abs() < 0.005 { 0.0 } else { val };
    let s = format!("{:.1}", v);
    if let Some(stripped) = s.strip_suffix(".0") {
        if stripped == "-0" {
            "0".to_string()
        } else {
            stripped.to_string()
        }
    } else {
        s
    }
}

/// Format the 15-band Equalizer APO `GraphicEQ:` directive string.
pub fn format_graphic_eq_string(eq: &Eq15State) -> String {
    let mut parts = Vec::with_capacity(EQ15_FREQS.len());
    for (i, &freq) in EQ15_FREQS.iter().enumerate() {
        let g = eq.gains_db[i].clamp(-EQ15_RANGE_DB, EQ15_RANGE_DB);
        parts.push(format!("{} {}", freq as i32, format_db_compact(g)));
    }
    format!("GraphicEQ: {}", parts.join("; "))
}

fn format_vst_plugin_line(vb: &VbParams, mode: f32, box_f0_hz: f32, protect_db: f32) -> String {
    format!(
        "VSTPlugin: Library LaptopVBass.dll Mode {:.6} Cutoff {:.6} Bass {:.6} Warmth {:.6} IsoAdpt {:.6} BoxF0 {:.6} Protect {:.6} Ceiling {:.6}",
        mode,
        VbParams::norm_cutoff(vb.cutoff_hz),
        VbParams::norm_bass(vb.bass_pct),
        VbParams::norm_pct(vb.warmth_pct),
        VbParams::norm_pct(vb.iso_adpt_pct),
        VbParams::norm_box_f0(box_f0_hz),
        VbParams::norm_protect(protect_db),
        VbParams::norm_ceiling(vb.ceiling_dbtp),
    )
}

/// Render the contents of `LaptopVBass_managed.txt`.
pub fn render_managed_config(
    state: &AppState,
    devices: &[crate::model::AudioDeviceInfo],
    calibration_bypass: bool,
) -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!(
        "# Managed automatically by LaptopVBass v{} — do not edit manually.",
        APP_VERSION
    ));

    if calibration_bypass {
        lines.push("# Calibration bypass active: all LaptopVBass DSP, Tone, and EQ15 paused.".to_string());
        return format!("{}\n", lines.join("\n"));
    }

    // Reset any prior Device/Channel scoping inherited from earlier lines in config.txt.
    lines.push("Device: all".to_string());
    lines.push("Channel: all".to_string());

    // Device lock line.
    if state.auto_lock_builtin_speaker {
        let selectors: Vec<String> = devices
            .iter()
            .filter(|d| d.is_builtin_speaker)
            .map(|d| d.apo_selector())
            .filter(|s| !s.trim().is_empty())
            .collect();
        if !selectors.is_empty() {
            lines.push(format!("Device: {}", selectors.join("; ")));
        } else if !devices.is_empty() {
            // Only non-builtin devices (headphones/BT/HDMI) are active — bypass safely.
            lines.push("# Auto-bypass: no built-in speaker detected; headphones/external output untouched.".to_string());
            return format!("{}\n", lines.join("\n"));
        } else {
            // Devices have not finished enumerating yet: fall back to cached built-in speaker selector(s)
            // so we NEVER accidentally emit a global lock-less config that affects headphones!
            let fallback_src = if !state.cached_builtin_selectors.is_empty() {
                &state.cached_builtin_selectors
            } else {
                &state.selected_device_selectors
            };
            let clean: Vec<&str> = fallback_src
                .iter()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect();
            if !clean.is_empty() {
                lines.push(format!("Device: {}", clean.join("; ")));
            }
        }
    } else if !state.selected_device_selectors.is_empty() {
        let clean: Vec<&str> = state
            .selected_device_selectors
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        if !clean.is_empty() {
            lines.push(format!("Device: {}", clean.join("; ")));
        }
    }

    let mut vb = state.vb.clone();
    vb.clamp_all();
    let mut tone: ToneState = state.tone;
    tone.clamp_all();

    // Pre-EQ stage: ONLY emitted when vb.enabled is true and topology includes a pre/all-in-one pass.
    if vb.enabled {
        match vb.topology {
            PluginTopology::PrePostSandwich => {
                lines.push("# Stage 1: Pre-EQ virtual bass synthesis".to_string());
                lines.push(format_vst_plugin_line(&vb, 0.5, vb.box_f0_hz, vb.protect_db));
            }
            PluginTopology::AllInOne => {
                lines.push("# Stage 1: All-In-One virtual bass + protection".to_string());
                lines.push(format_vst_plugin_line(&vb, 0.0, vb.box_f0_hz, vb.protect_db));
            }
            PluginTopology::PreOnly => {
                lines.push("# Stage 1: Pre-EQ virtual bass synthesis (PreOnly)".to_string());
                lines.push(format_vst_plugin_line(&vb, 0.5, vb.box_f0_hz, vb.protect_db));
            }
            PluginTopology::PostOnly => {
                // No Pre-EQ in PostOnly topology.
            }
        }
    } else {
        lines.push("# Virtual bass synthesis bypassed (Tone, 15-band GEQ, and Post-EQ protection remain active).".to_string());
    }

    // Home 3-band foolproof Tone controls (additive over 15-band GEQ, omitted if flat).
    if !tone.is_flat() {
        lines.push("# Stage 2: Home 3-band tone controls".to_string());
        if tone.bass_db.abs() >= 0.05 {
            lines.push(format!(
                "Filter: ON LSC Fc 120 Hz Gain {} dB Q 0.707",
                format_db_compact(tone.bass_db)
            ));
        }
        if tone.mid_db.abs() >= 0.05 {
            lines.push(format!(
                "Filter: ON PK Fc 1000 Hz Gain {} dB Q 0.707",
                format_db_compact(tone.mid_db)
            ));
        }
        if tone.treble_db.abs() >= 0.05 {
            lines.push(format!(
                "Filter: ON HSC Fc 6000 Hz Gain {} dB Q 0.707",
                format_db_compact(tone.treble_db)
            ));
        }
    }

    // 15-band Graphic EQ (emitted if enabled and non-flat).
    if state.eq15.enabled && !state.eq15.is_flat() {
        lines.push("# Stage 3: 15-band Graphic EQ".to_string());
        let preamp = state.eq15.preamp_db.clamp(-24.0, 24.0);
        if preamp.abs() >= 0.05 {
            lines.push(format!("Preamp: {} dB", format_db_compact(preamp)));
        }
        lines.push(format_graphic_eq_string(&state.eq15));
    }

    // Post-EQ excursion protection stage: emitted for PrePostSandwich | PostOnly even when !vb.enabled.
    if matches!(
        vb.topology,
        PluginTopology::PrePostSandwich | PluginTopology::PostOnly
    ) {
        lines.push("# Stage 4: Post-EQ excursion & true-peak protection".to_string());
        lines.push(format_vst_plugin_line(
            &vb,
            1.0,
            vb.effective_post_box_f0(),
            vb.effective_post_protect(),
        ));
    }

    format!("{}\n", lines.join("\n"))
}

/// Atomically replace a file with retry logic on Windows to avoid transient reader locks.
pub(crate) fn write_file_atomic(target: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
    }

    let tmp_name = format!(
        "{}.lvb.tmp",
        target
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or("config")
    );
    let tmp = target.with_file_name(tmp_name);

    {
        let mut f = File::create(&tmp).map_err(|e| format!("Failed to create temp file: {e}"))?;
        f.write_all(content.as_bytes())
            .map_err(|e| format!("Failed to write temp file: {e}"))?;
        f.sync_all()
            .map_err(|e| format!("Failed to flush temp file: {e}"))?;
    }

    let mut last_err = String::new();
    for attempt in 0..5 {
        match replace_file(&tmp, target) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = e;
                if attempt < 4 {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            }
        }
    }

    let _ = fs::remove_file(&tmp);
    Err(format!("Failed to atomically replace config: {last_err}"))
}

#[cfg(windows)]
fn replace_file(tmp: &Path, target: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING};

    let tmp_w: Vec<u16> = tmp.as_os_str().encode_wide().chain(Some(0)).collect();
    let dst_w: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
    let ok = unsafe { MoveFileExW(tmp_w.as_ptr(), dst_w.as_ptr(), MOVEFILE_REPLACE_EXISTING) };
    if ok != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error().to_string())
    }
}

#[cfg(not(windows))]
fn replace_file(tmp: &Path, target: &Path) -> Result<(), String> {
    fs::rename(tmp, target).map_err(|e| e.to_string())
}

/// Atomically write `LaptopVBass_managed.txt` inside `<apo_dir>\config\`.
pub fn write_managed_config_atomic(apo_dir: &Path, content: &str) -> Result<(), String> {
    let target = super::managed_txt_path(apo_dir);
    write_file_atomic(&target, content)
}
