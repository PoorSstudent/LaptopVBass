use crate::model::{PluginTopology, VbParams, EQ15_FREQS, EQ15_RANGE_DB};

/// Analysis result of an existing Equalizer APO `config.txt`.
#[derive(Clone, Debug, Default)]
pub struct ExistingConfigAnalysis {
    pub has_existing_geq: bool,
    pub has_existing_vbass: bool,
    pub is_stock_default_only: bool,
    pub imported_eq15: Option<[f32; 15]>,
    pub imported_preamp_db: Option<f32>,
    pub imported_vb: Option<VbParams>,
    pub raw_geq_points: usize,
}

fn parse_geq_points(body: &str) -> Vec<(f64, f64)> {
    let mut pts = Vec::new();
    for seg in body.split(';') {
        let mut iter = seg.split_whitespace();
        let (Some(f_str), Some(g_str)) = (iter.next(), iter.next()) else {
            continue;
        };
        if let (Ok(freq), Ok(gain)) = (f_str.parse::<f64>(), g_str.parse::<f64>()) {
            if freq.is_finite() && freq > 0.0 && gain.is_finite() {
                pts.push((freq, gain));
            }
        }
    }
    pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    // Deduplicate equal frequencies, keeping the last value.
    let mut dedup: Vec<(f64, f64)> = Vec::with_capacity(pts.len());
    for (f, g) in pts {
        if let Some(last) = dedup.last_mut() {
            if (last.0 - f).abs() < 1e-6 {
                last.1 = g;
                continue;
            }
        }
        dedup.push((f, g));
    }
    dedup
}

fn interpolate_to_eq15(pts: &[(f64, f64)]) -> [f32; 15] {
    let mut out = [0.0f32; 15];
    let range = EQ15_RANGE_DB as f64;
    for (i, &target_f) in EQ15_FREQS.iter().enumerate() {
        let raw_g = if target_f <= pts[0].0 {
            pts[0].1
        } else if target_f >= pts[pts.len() - 1].0 {
            pts[pts.len() - 1].1
        } else {
            let mut interp = pts[0].1;
            for w in pts.windows(2) {
                let (f0, g0) = w[0];
                let (f1, g1) = w[1];
                if target_f >= f0 && target_f <= f1 {
                    let denom = (f1.ln() - f0.ln()).max(1e-12);
                    let t = (target_f.ln() - f0.ln()) / denom;
                    interp = g0 + t * (g1 - g0);
                    break;
                }
            }
            interp
        };
        let clamped = raw_g.clamp(-range, range);
        let rounded = (clamped * 2.0).round() * 0.5;
        out[i] = if rounded.abs() < 1e-4 {
            0.0
        } else {
            rounded as f32
        };
    }
    out
}

/// Extract the body of the first active (non-comment) `GraphicEQ:` line, or treat `text`
/// directly as semicolon-separated `freq gain` pairs if no `GraphicEQ:` prefix is present.
fn extract_geq_body(text: &str) -> Option<&str> {
    let trimmed = text.trim_start_matches('\u{feff}');
    for line in trimmed.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if t.len() >= 10 && t[..10].eq_ignore_ascii_case("graphiceq:") {
            return Some(t[10..].trim());
        }
    }
    let single = trimmed.trim();
    if !single.is_empty() && !single.contains('\n') && single.contains(';') {
        return Some(single);
    }
    None
}

/// Parse any Equalizer APO `GraphicEQ:` line (including 31-band or arbitrary points)
/// and log-frequency interpolate cleanly onto `EQ15_FREQS`, rounded to 0.5 dB and clamped to `[-15, 15]`.
pub fn parse_graphic_eq_to_15(text: &str) -> Option<[f32; 15]> {
    let body = extract_geq_body(text)?;
    let pts = parse_geq_points(body);
    if pts.is_empty() {
        return None;
    }
    Some(interpolate_to_eq15(&pts))
}

fn parse_preamp_db(line: &str) -> Option<f32> {
    let rest = line.get(7..)?.trim();
    let token = rest.split_whitespace().next()?;
    let numeric = token
        .trim_end_matches("dB")
        .trim_end_matches("DB")
        .trim_end_matches("db");
    let v = numeric.parse::<f32>().ok()?;
    if v.is_finite() {
        Some(v)
    } else {
        None
    }
}

#[derive(Clone, Debug, Default)]
struct ParsedVstLine {
    mode: Option<f32>,
    cutoff_n: Option<f32>,
    bass_n: Option<f32>,
    warmth_n: Option<f32>,
    iso_adpt_n: Option<f32>,
    box_f0_n: Option<f32>,
    protect_n: Option<f32>,
    ceiling_n: Option<f32>,
}

fn tokenize_preserving_quotes(line: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'"' {
            let start = i + 1;
            i = start;
            while i < bytes.len() && bytes[i] != b'"' {
                i += 1;
            }
            tokens.push(&line[start..i]);
            if i < bytes.len() {
                i += 1;
            }
        } else {
            let start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            tokens.push(&line[start..i]);
        }
    }
    tokens
}

fn parse_vbass_vst_line(line: &str) -> Option<ParsedVstLine> {
    let lower = line.to_ascii_lowercase();
    if !lower.starts_with("vstplugin:") || !lower.contains("laptopvbass.dll") {
        return None;
    }
    let tokens = tokenize_preserving_quotes(line);
    let mut parsed = ParsedVstLine::default();
    let mut i = 1;
    while i + 1 < tokens.len() {
        let key = tokens[i];
        let val_str = tokens[i + 1];
        if let Ok(v) = val_str.parse::<f32>() {
            if v.is_finite() {
                if key.eq_ignore_ascii_case("Mode") {
                    parsed.mode = Some(v);
                } else if key.eq_ignore_ascii_case("Cutoff") {
                    parsed.cutoff_n = Some(v);
                } else if key.eq_ignore_ascii_case("Bass") {
                    parsed.bass_n = Some(v);
                } else if key.eq_ignore_ascii_case("Warmth") {
                    parsed.warmth_n = Some(v);
                } else if key.eq_ignore_ascii_case("IsoAdpt") {
                    parsed.iso_adpt_n = Some(v);
                } else if key.eq_ignore_ascii_case("BoxF0") {
                    parsed.box_f0_n = Some(v);
                } else if key.eq_ignore_ascii_case("Protect") {
                    parsed.protect_n = Some(v);
                } else if key.eq_ignore_ascii_case("Ceiling") {
                    parsed.ceiling_n = Some(v);
                }
            }
        }
        i += 2;
    }
    Some(parsed)
}

fn is_include_target(line: &str, filename_lower: &str) -> bool {
    if line.len() < 8 || !line[..8].eq_ignore_ascii_case("include:") {
        return false;
    }
    let target = line[8..].trim().trim_matches('"').to_ascii_lowercase();
    target == filename_lower || target.ends_with(&format!("\\{filename_lower}")) || target.ends_with(&format!("/{filename_lower}"))
}

/// Analyze an existing Equalizer APO `config.txt` for migration and stock-default detection.
pub fn analyze_existing_config(config_txt: &str) -> ExistingConfigAnalysis {
    let text = config_txt.trim_start_matches('\u{feff}');
    let mut analysis = ExistingConfigAnalysis::default();
    let mut vst_lines: Vec<ParsedVstLine> = Vec::new();
    let mut has_custom_directive = false;
    let mut in_managed_block = false;
    let mut geq_is_all_zero = true;

    for raw_line in text.lines() {
        let t = raw_line.trim();
        if t.is_empty() {
            continue;
        }
        if t.eq_ignore_ascii_case(super::MANAGED_BEGIN) {
            in_managed_block = true;
            continue;
        }
        if t.eq_ignore_ascii_case(super::MANAGED_END) {
            in_managed_block = false;
            continue;
        }
        if in_managed_block || t.starts_with('#') {
            continue;
        }

        if t.len() >= 10 && t[..10].eq_ignore_ascii_case("graphiceq:") {
            let pts = parse_geq_points(t[10..].trim());
            if !pts.is_empty() {
                analysis.has_existing_geq = true;
                analysis.raw_geq_points = pts.len();
                analysis.imported_eq15 = Some(interpolate_to_eq15(&pts));
                if pts.iter().any(|&(_, g)| g.abs() >= 0.05) {
                    geq_is_all_zero = false;
                    has_custom_directive = true;
                }
            }
            continue;
        }

        if t.len() >= 7 && t[..7].eq_ignore_ascii_case("preamp:") {
            if let Some(p) = parse_preamp_db(t) {
                analysis.imported_preamp_db = Some(p);
                if (p + 6.0).abs() > 0.05 {
                    has_custom_directive = true;
                }
            } else {
                has_custom_directive = true;
            }
            continue;
        }

        if let Some(vst) = parse_vbass_vst_line(t) {
            analysis.has_existing_vbass = true;
            vst_lines.push(vst);
            has_custom_directive = true;
            continue;
        }

        if is_include_target(t, "example.txt")
            || is_include_target(t, &crate::model::MANAGED_CONFIG_FILENAME.to_ascii_lowercase())
        {
            continue;
        }

        // Any other active directive (Filter:, VSTPlugin:, Copy:, Channel:, Device:, Include: other.txt, etc.)
        has_custom_directive = true;
    }

    if !vst_lines.is_empty() {
        let mut vb = VbParams::default();
        let mut pre_line: Option<&ParsedVstLine> = None;
        let mut post_line: Option<&ParsedVstLine> = None;
        let mut all_in_one: Option<&ParsedVstLine> = None;

        for vl in &vst_lines {
            let m = vl.mode.unwrap_or(0.0);
            if m >= 0.75 {
                post_line = Some(vl);
            } else if m >= 0.25 {
                pre_line = Some(vl);
            } else {
                all_in_one = Some(vl);
            }
        }

        if let Some(pre) = pre_line {
            if let Some(v) = pre.cutoff_n {
                vb.cutoff_hz = VbParams::decode_cutoff(v).round();
            }
            if let Some(v) = pre.bass_n {
                vb.bass_pct = VbParams::decode_bass(v).round();
                if vb.bass_pct > 200.0 {
                    vb.expert_unlock_300 = true;
                }
            }
            if let Some(v) = pre.warmth_n {
                vb.warmth_pct = (v.clamp(0.0, 1.0) * 100.0).round();
            }
            if let Some(v) = pre.iso_adpt_n {
                vb.iso_adpt_pct = (v.clamp(0.0, 1.0) * 100.0).round();
            }
            if let Some(v) = pre.box_f0_n {
                vb.box_f0_hz = VbParams::decode_box_f0(v).round();
                vb.post_box_f0_hz = vb.box_f0_hz;
            }
            if let Some(v) = pre.protect_n {
                vb.protect_db = (VbParams::decode_protect(v) * 2.0).round() * 0.5;
                vb.post_protect_db = vb.protect_db;
            }
            if let Some(v) = pre.ceiling_n {
                vb.ceiling_dbtp = (VbParams::decode_ceiling(v) * 10.0).round() * 0.1;
            }
            if let Some(post) = post_line {
                vb.topology = PluginTopology::PrePostSandwich;
                if let Some(v) = post.box_f0_n {
                    let pf0 = VbParams::decode_box_f0(v).round();
                    if (pf0 - vb.box_f0_hz).abs() > 0.5 {
                        vb.post_box_f0_independent = true;
                        vb.post_box_f0_hz = pf0;
                    }
                }
                if let Some(v) = post.protect_n {
                    let pprot = (VbParams::decode_protect(v) * 2.0).round() * 0.5;
                    if (pprot - vb.protect_db).abs() > 0.1 {
                        vb.post_protect_independent = true;
                        vb.post_protect_db = pprot;
                    }
                }
                if let Some(pc) = post.ceiling_n {
                    let post_ceil = (VbParams::decode_ceiling(pc) * 10.0).round() * 0.1;
                    // Preserve stricter Post-EQ ceiling when Pre-EQ didn't specify one or is hotter.
                    if pre.ceiling_n.is_none() || post_ceil < vb.ceiling_dbtp {
                        vb.ceiling_dbtp = post_ceil;
                    }
                }
            } else {
                vb.topology = PluginTopology::PreOnly;
            }
        } else if let Some(aio) = all_in_one {
            vb.topology = PluginTopology::AllInOne;
            if let Some(v) = aio.cutoff_n {
                vb.cutoff_hz = VbParams::decode_cutoff(v).round();
            }
            if let Some(v) = aio.bass_n {
                vb.bass_pct = VbParams::decode_bass(v).round();
                if vb.bass_pct > 200.0 {
                    vb.expert_unlock_300 = true;
                }
            }
            if let Some(v) = aio.warmth_n {
                vb.warmth_pct = (v.clamp(0.0, 1.0) * 100.0).round();
            }
            if let Some(v) = aio.iso_adpt_n {
                vb.iso_adpt_pct = (v.clamp(0.0, 1.0) * 100.0).round();
            }
            if let Some(v) = aio.box_f0_n {
                vb.box_f0_hz = VbParams::decode_box_f0(v).round();
                vb.post_box_f0_hz = vb.box_f0_hz;
            }
            if let Some(v) = aio.protect_n {
                vb.protect_db = (VbParams::decode_protect(v) * 2.0).round() * 0.5;
                vb.post_protect_db = vb.protect_db;
            }
            if let Some(v) = aio.ceiling_n {
                vb.ceiling_dbtp = (VbParams::decode_ceiling(v) * 10.0).round() * 0.1;
            }
        } else if let Some(post) = post_line {
            vb.topology = PluginTopology::PostOnly;
            if let Some(v) = post.box_f0_n {
                vb.box_f0_hz = VbParams::decode_box_f0(v).round();
                vb.post_box_f0_hz = vb.box_f0_hz;
            }
            if let Some(v) = post.protect_n {
                vb.protect_db = (VbParams::decode_protect(v) * 2.0).round() * 0.5;
                vb.post_protect_db = vb.protect_db;
            }
            if let Some(v) = post.ceiling_n {
                vb.ceiling_dbtp = (VbParams::decode_ceiling(v) * 10.0).round() * 0.1;
            }
        }

        vb.clamp_all();
        analysis.imported_vb = Some(vb);
    }

    analysis.is_stock_default_only = !has_custom_directive && geq_is_all_zero && !analysis.has_existing_vbass;
    analysis
}
