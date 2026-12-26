use laptop_vbass_app::apo::generator::{render_managed_config, write_managed_config_atomic};
use laptop_vbass_app::apo::importer::analyze_existing_config;
use laptop_vbass_app::apo::{
    backup_txt_path, build_anonymized_diagnostic_report, config_txt_path, evaluate_health,
    inject_managed_include, is_managed_included, managed_txt_path, restore_original_config,
    MANAGED_BEGIN, MANAGED_END, MANAGED_INCLUDE_LINE,
};
use laptop_vbass_app::audio::sweep::{db_to_linear, render_sweep_block, SweepOscState};
use laptop_vbass_app::audio::vst_probe::{compute_file_sha256, probe_vst2_dll, DllProbeInfo};
use laptop_vbass_app::model::{
    ApoInstallMode, AppState, AudioDeviceInfo, ConflictItem, HealthLevel, HealthReport,
    PluginTopology, VbParams,
};
use laptop_vbass_app::updater::{compare_semver, parse_sha256sums};
use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::time::{SystemTime, UNIX_EPOCH};

static SANDBOX_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempSandbox {
    root: PathBuf,
}

impl TempSandbox {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seq = SANDBOX_COUNTER.fetch_add(1, AtomicOrdering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "laptopvbass_it_{label}_{}_{}_{}",
            std::process::id(),
            nanos,
            seq
        ));
        fs::create_dir_all(root.join("config")).expect("create sandbox config dir");
        fs::create_dir_all(root.join("VSTPlugins")).expect("create sandbox vst dir");
        Self { root }
    }

    fn path(&self) -> &Path {
        &self.root
    }
}

impl Drop for TempSandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn sample_builtin_speaker() -> AudioDeviceInfo {
    AudioDeviceInfo {
        id: "{0.0.0.00000000}.{11111111-2222-3333-4444-555555555555}".to_string(),
        name: "Speakers (Realtek Audio)".to_string(),
        connection_name: "Speakers".to_string(),
        guid: "{11111111-2222-3333-4444-555555555555}".to_string(),
        is_default: true,
        is_builtin_speaker: true,
        apo_installed: true,
        apo_mode: Some(ApoInstallMode::SfxEfx),
    }
}

#[test]
fn clean_config_injection_idempotency_backup_and_restore() {
    let sb = TempSandbox::new("inject_restore");
    let original = "Preamp: -2.0 dB\nFilter: ON PK Fc 2500 Hz Gain 1.5 dB Q 1.2\n";
    let cfg_path = config_txt_path(sb.path());
    fs::write(&cfg_path, original).expect("write initial config.txt");

    // First injection creates backup and adds managed include block non-destructively.
    inject_managed_include(sb.path(), false).expect("first inject");
    let after_first = fs::read_to_string(&cfg_path).expect("read after first inject");
    assert!(is_managed_included(&after_first));
    assert!(after_first.contains("Preamp: -2.0 dB"));
    assert!(after_first.contains("Filter: ON PK Fc 2500 Hz Gain 1.5 dB Q 1.2"));
    assert_eq!(after_first.matches(MANAGED_BEGIN).count(), 1);
    assert_eq!(after_first.matches(MANAGED_INCLUDE_LINE).count(), 1);
    assert_eq!(after_first.matches(MANAGED_END).count(), 1);

    let bak_path = backup_txt_path(sb.path());
    assert!(bak_path.exists());
    assert_eq!(fs::read_to_string(&bak_path).unwrap(), original);

    // Mutating live config.txt before second injection must NOT overwrite original backup.
    let modified = format!("{after_first}# user note\n");
    fs::write(&cfg_path, &modified).expect("modify live config");

    inject_managed_include(sb.path(), false).expect("second inject");
    let after_second = fs::read_to_string(&cfg_path).expect("read after second inject");
    assert!(is_managed_included(&after_second));
    assert_eq!(after_second.matches(MANAGED_BEGIN).count(), 1);
    assert_eq!(after_second.matches(MANAGED_INCLUDE_LINE).count(), 1);
    assert_eq!(after_second.matches(MANAGED_END).count(), 1);
    assert!(after_second.contains("# user note"));
    assert_eq!(
        fs::read_to_string(&bak_path).unwrap(),
        original,
        "backup must never be overwritten"
    );

    // Full restore brings back original config.txt cleanly.
    restore_original_config(sb.path()).expect("restore original");
    let restored = fs::read_to_string(&cfg_path).expect("read restored config");
    assert_eq!(restored, original);
    assert!(!is_managed_included(&restored));
}

#[test]
fn migrate_31band_geq_and_legacy_pre_post_vbass() {
    let sb = TempSandbox::new("migrate_31band");
    let target_cutoff = 115.0_f32;
    let target_bass = 140.0_f32;
    let target_warmth = 60.0_f32;
    let target_iso = 55.0_f32;
    let target_f0 = 260.0_f32;
    let target_protect = -4.5_f32;
    let target_ceiling = -1.0_f32;

    let legacy_cfg = format!(
        "Preamp: -6 dB\n\
         # Custom room note\n\
         VSTPlugin: Library LaptopVBass.dll Mode 0.500000 Cutoff {:.6} Bass {:.6} Warmth {:.6} IsoAdpt {:.6} BoxF0 {:.6} Protect {:.6} Ceiling {:.6}\n\
         GraphicEQ: 20 -6; 25 -4; 31.5 -2; 40 0; 50 0.5; 63 1.0; 80 1.5; 100 3.0; 125 4.0; 160 2.5; 200 1.0; 250 0.5; 315 0; 400 -0.5; 500 -1.0; 630 -1.0; 800 -0.5; 1000 0.0; 1250 0.5; 1600 1.0; 2000 1.5; 2500 2.0; 3150 2.0; 4000 1.5; 5000 1.0; 6300 0.5; 8000 0.5; 10000 0.0; 12500 -0.5; 16000 -1.0; 20000 -2.0\n\
         VSTPlugin: Library LaptopVBass.dll Mode 1.000000 Cutoff {:.6} Bass {:.6} Warmth {:.6} IsoAdpt {:.6} BoxF0 {:.6} Protect {:.6} Ceiling {:.6}\n",
        VbParams::norm_cutoff(target_cutoff),
        VbParams::norm_bass(target_bass),
        VbParams::norm_pct(target_warmth),
        VbParams::norm_pct(target_iso),
        VbParams::norm_box_f0(target_f0),
        VbParams::norm_protect(target_protect),
        VbParams::norm_ceiling(target_ceiling),
        VbParams::norm_cutoff(target_cutoff),
        VbParams::norm_bass(target_bass),
        VbParams::norm_pct(target_warmth),
        VbParams::norm_pct(target_iso),
        VbParams::norm_box_f0(target_f0),
        VbParams::norm_protect(target_protect),
        VbParams::norm_ceiling(target_ceiling),
    );

    let analysis = analyze_existing_config(&legacy_cfg);
    assert!(analysis.has_existing_geq);
    assert!(analysis.has_existing_vbass);
    assert!(!analysis.is_stock_default_only);
    assert_eq!(analysis.raw_geq_points, 31);
    assert_eq!(analysis.imported_preamp_db, Some(-6.0));

    let eq15 = analysis.imported_eq15.expect("imported 15-band EQ");
    assert!((eq15[0] - (-4.0)).abs() < 0.01, "25 Hz band");
    assert!((eq15[1] - 0.0).abs() < 0.01, "40 Hz band");
    assert!((eq15[2] - 1.0).abs() < 0.01, "63 Hz band");
    assert!((eq15[3] - 3.0).abs() < 0.01, "100 Hz band");
    assert!((eq15[4] - 2.5).abs() < 0.01, "160 Hz band");
    assert!((eq15[8] - 0.0).abs() < 0.01, "1000 Hz band");
    assert!((eq15[14] - (-1.0)).abs() < 0.01, "16000 Hz band");

    let vb = analysis.imported_vb.expect("imported VbParams");
    assert_eq!(vb.topology, PluginTopology::PrePostSandwich);
    assert!((vb.cutoff_hz - target_cutoff).abs() < 0.5);
    assert!((vb.bass_pct - target_bass).abs() < 0.5);
    assert!((vb.warmth_pct - target_warmth).abs() < 0.5);
    assert!((vb.iso_adpt_pct - target_iso).abs() < 0.5);
    assert!((vb.box_f0_hz - target_f0).abs() < 1.0);
    assert!((vb.protect_db - target_protect).abs() < 0.25);
    assert!((vb.ceiling_dbtp - target_ceiling).abs() < 0.1);

    // Inject with duplicate commenting enabled.
    let cfg_path = config_txt_path(sb.path());
    fs::write(&cfg_path, &legacy_cfg).expect("write legacy config.txt");
    inject_managed_include(sb.path(), true).expect("inject with duplicate commenting");
    let migrated = fs::read_to_string(&cfg_path).expect("read migrated config.txt");
    assert!(is_managed_included(&migrated));
    assert!(migrated.contains("# Custom room note"));

    for line in migrated.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        assert!(
            !t.to_ascii_lowercase().starts_with("graphiceq:"),
            "legacy GraphicEQ must be commented out: {t}"
        );
        assert!(
            !t.to_ascii_lowercase().contains("laptopvbass.dll"),
            "legacy VSTPlugin line must be commented out: {t}"
        );
        assert!(
            !t.eq_ignore_ascii_case("preamp: -6 db"),
            "stock Preamp -6 dB must be commented out: {t}"
        );
    }
}

#[test]
fn home_vbass_off_omits_pre_eq_keeps_tone_eq15_and_post_eq() {
    let mut state = AppState::default();
    state.vb.enabled = false;
    state.vb.topology = PluginTopology::PrePostSandwich;
    state.tone.bass_db = 2.0;
    state.tone.mid_db = -1.0;
    state.tone.treble_db = 1.5;
    state.eq15.enabled = true;
    state.eq15.preamp_db = -1.5;
    state.eq15.gains_db[4] = 2.0;
    state.eq15.gains_db[10] = -1.0;

    let devices = vec![sample_builtin_speaker()];
    let rendered = render_managed_config(&state, &devices, false);

    assert!(
        !rendered.contains("Mode 0.500000"),
        "Pre-EQ must be omitted when vb.enabled == false:\n{rendered}"
    );
    assert!(
        !rendered.contains("Mode 0.000000"),
        "AllInOne must not appear when vb.enabled == false:\n{rendered}"
    );
    assert!(rendered.contains("Filter: ON LSC Fc 120 Hz Gain 2 dB Q 0.707"));
    assert!(rendered.contains("Filter: ON PK Fc 1000 Hz Gain -1 dB Q 0.707"));
    assert!(rendered.contains("Filter: ON HSC Fc 6000 Hz Gain 1.5 dB Q 0.707"));
    assert!(rendered.contains("Preamp: -1.5 dB"));
    assert!(rendered.contains("GraphicEQ:"));
    assert!(
        rendered.contains("Mode 1.000000"),
        "Post-EQ protection must remain active when vb.enabled == false:\n{rendered}"
    );
}

#[test]
fn calibration_rolloff_preserves_tone_and_eq15() {
    let mut state = AppState::default();
    state.tone.bass_db = 2.5;
    state.tone.mid_db = -0.5;
    state.tone.treble_db = 1.0;
    state.eq15.preamp_db = -2.0;
    state.eq15.gains_db = [
        -1.0, 0.0, 1.0, 2.0, 1.5, 0.5, -0.5, -1.0, 0.0, 0.5, 1.0, 1.5, 1.0, 0.5, 0.0,
    ];
    let saved_tone = state.tone;
    let saved_eq15 = state.eq15.clone();

    let mut f0s = Vec::new();
    let mut prots = Vec::new();
    for rolloff in [180.0_f32, 120.0_f32, 90.0_f32] {
        state.vb.apply_calibration_rolloff(rolloff);
        assert_eq!(state.vb.cutoff_hz, rolloff);
        assert_eq!(state.tone, saved_tone, "calibration must not overwrite Tone");
        assert_eq!(state.eq15, saved_eq15, "calibration must not overwrite EQ15");
        f0s.push(state.vb.box_f0_hz);
        prots.push(state.vb.protect_db);
    }

    assert!(f0s[0] > f0s[1] && f0s[1] > f0s[2], "BoxF0 must scale with rolloff: {f0s:?}");
    assert!(
        prots[0] <= prots[1] && prots[1] <= prots[2],
        "Higher rolloff must apply tighter or equal protection: {prots:?}"
    );
}

#[test]
fn calibration_bypass_generates_pure_bypass_config() {
    let mut state = AppState::default();
    state.vb.enabled = true;
    state.tone.bass_db = 3.0;
    state.eq15.preamp_db = -2.0;
    state.eq15.gains_db[3] = 4.0;
    let devices = vec![sample_builtin_speaker()];

    let rendered = render_managed_config(&state, &devices, true);
    assert!(!rendered.contains("VSTPlugin:"), "unexpected VSTPlugin:\n{rendered}");
    assert!(!rendered.contains("Filter:"), "unexpected Filter:\n{rendered}");
    assert!(!rendered.contains("Preamp:"), "unexpected Preamp:\n{rendered}");
    assert!(!rendered.contains("GraphicEQ:"), "unexpected GraphicEQ:\n{rendered}");
    assert!(!rendered.contains("Device:"), "unexpected Device:\n{rendered}");
    assert!(
        rendered.to_ascii_lowercase().contains("bypass"),
        "bypass config should clearly mark bypass state:\n{rendered}"
    );
}

#[test]
fn atomic_write_managed_config_leaves_no_temp_file() {
    let sb = TempSandbox::new("atomic_write");
    let content = "# test managed config\n";
    write_managed_config_atomic(sb.path(), content).expect("atomic write");
    let target = managed_txt_path(sb.path());
    assert_eq!(fs::read_to_string(&target).unwrap(), content);
    let entries: Vec<_> = fs::read_dir(sb.path().join("config"))
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert!(
        !entries.iter().any(|n| n.ends_with(".tmp")),
        "temp file leaked: {entries:?}"
    );
}

#[test]
fn probe_real_vst2_dll_if_present() {
    let env_override = std::env::var_os("LVB_TEST_DLL_PATH").map(PathBuf::from);
    let candidate = env_override.clone().unwrap_or_else(|| {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("LaptopVBass-Core")
            .join("dist")
            .join("LaptopVBass.dll")
    });

    if !candidate.exists() {
        eprintln!(
            "Skipping real DLL probe: {:?} not present in this environment",
            candidate
        );
        return;
    }

    let info = probe_vst2_dll(&candidate);
    assert!(info.exists, "expected DLL to exist: {info:?}");
    assert!(info.valid_vst2, "expected valid VST2 DLL: {info:?}");
    assert!(info.error.is_none(), "unexpected probe error: {info:?}");
    let sha = info.sha256.as_deref().expect("expected sha256");
    assert_eq!(sha.len(), 64);
    assert!(sha.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase()));

    let version = info
        .version_string
        .as_deref()
        .expect("expected version_string from VST2 product string");
    if env_override.is_none() {
        assert!(
            version.contains("0.2.2-alpha"),
            "expected version containing 0.2.2-alpha, got {version:?}"
        );
    } else {
        assert!(!version.trim().is_empty());
    }
}

#[test]
fn semver_ordering_and_tampered_sha256_rejection() {
    assert_eq!(compare_semver("0.1.0-alpha", "0.1.0"), Ordering::Less);
    assert_eq!(compare_semver("0.1.0", "0.2.2-alpha"), Ordering::Less);
    assert_eq!(compare_semver("0.2.2-alpha", "0.2.3-alpha"), Ordering::Less);
    assert_eq!(compare_semver("v0.2.2-alpha", "0.2.2-alpha+build.5"), Ordering::Equal);
    assert_eq!(compare_semver("1.0.0", "0.9.9"), Ordering::Greater);
    assert_eq!(compare_semver("0.2.2-alpha.2", "0.2.2-alpha.10"), Ordering::Less);

    let sb = TempSandbox::new("sha256_verify");
    let asset = sb.path().join("LaptopVBass.dll");
    fs::write(&asset, b"authentic payload bytes").expect("write authentic file");
    let real_hash = compute_file_sha256(&asset).expect("hash authentic file");
    let sums = format!(
        "{}  LaptopVBass.dll\n0000000000000000000000000000000000000000000000000000000000000000  other.zip\n",
        real_hash.to_ascii_lowercase()
    );

    let expected = parse_sha256sums(&sums, "LaptopVBass.dll").expect("parse hash");
    assert_eq!(expected, real_hash);
    assert!(parse_sha256sums(&sums, "missing.exe").is_none());

    // Tamper single byte and verify SHA-256 check rejects it.
    fs::write(&asset, b"tampered! payload bytes").expect("write tampered file");
    let tampered_hash = compute_file_sha256(&asset).expect("hash tampered file");
    assert_ne!(
        tampered_hash, expected,
        "tampered file must not match expected SHA-256"
    );
}

#[test]
fn anonymized_diagnostic_report_leaks_no_user_paths() {
    let mut state = AppState::default();
    let synthetic_user = "ExampleAlice";
    state.custom_apo_path = format!(r"C:\Users\{synthetic_user}\Audio\EqualizerAPO");

    let mut health = HealthReport {
        level: HealthLevel::Green,
        summary_en: "Active on built-in speaker".to_string(),
        active_on_builtin_speaker: true,
        apo_install_path: Some(format!(r"C:\Users\{synthetic_user}\EqualizerAPO")),
        dll_path: Some(format!(r"C:\Users\{synthetic_user}\Desktop\LaptopVBass.dll")),
        dll_version: Some("0.2.2-alpha".to_string()),
        dll_acl_ok: true,
        config_include_ok: true,
        audiosrv_running: true,
        ..Default::default()
    };
    if let Ok(profile) = std::env::var("USERPROFILE") {
        health.dll_path = Some(format!(r"{profile}\Desktop\LaptopVBass.dll"));
    }

    let devices = vec![sample_builtin_speaker()];
    let report = build_anonymized_diagnostic_report(&state, &health, &devices);
    let lower = report.to_ascii_lowercase();

    assert!(
        !lower.contains(&synthetic_user.to_ascii_lowercase()),
        "synthetic username leaked:\n{report}"
    );
    assert!(
        report.contains("<USER>"),
        "expected scrubbed <USER> placeholder:\n{report}"
    );
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if !profile.trim().is_empty() {
            assert!(
                !lower.contains(&profile.to_ascii_lowercase()),
                "USERPROFILE path leaked:\n{report}"
            );
        }
    }
    if let Ok(uname) = std::env::var("USERNAME") {
        let u = uname.trim();
        if u.len() >= 3 && !u.eq_ignore_ascii_case("user") && !u.eq_ignore_ascii_case("admin") {
            assert!(
                !lower.contains(&u.to_ascii_lowercase()),
                "USERNAME leaked:\n{report}"
            );
        }
    }
}

#[test]
fn utf8_bom_crlf_chinese_device_round_trip_and_backup_parity() {
    let sb = TempSandbox::new("bom_crlf_zh");
    let original = "\u{feff}# 扬声器预设\r\nDevice: 扬声器 Realtek(R) Audio\r\nFilter: ON PK Fc 1200 Hz Gain -1 dB Q 1.0\r\n";
    let cfg_path = config_txt_path(sb.path());
    fs::write(&cfg_path, original).expect("write BOM+CRLF config");

    inject_managed_include(sb.path(), false).expect("inject into BOM+CRLF config");
    let after = fs::read_to_string(&cfg_path).expect("read injected config");
    assert!(is_managed_included(&after));
    assert!(after.contains("扬声器预设"));
    assert!(after.contains("Device: 扬声器 Realtek(R) Audio"));
    assert!(after.contains("\r\n"), "CRLF line endings should be preserved");

    let bak = fs::read_to_string(backup_txt_path(sb.path())).expect("read backup");
    assert_eq!(bak, original, "backup must match original byte-for-byte incl. BOM+CRLF");

    // Second injection stays idempotent.
    inject_managed_include(sb.path(), false).expect("second inject");
    let after2 = fs::read_to_string(&cfg_path).expect("read second inject");
    assert_eq!(after2.matches(MANAGED_INCLUDE_LINE).count(), 1);

    restore_original_config(sb.path()).expect("restore BOM+CRLF config");
    assert_eq!(fs::read_to_string(&cfg_path).unwrap(), original);
}

#[test]
fn headphone_only_devices_emit_pure_auto_bypass() {
    let mut state = AppState::default();
    state.auto_lock_builtin_speaker = true;
    state.vb.enabled = true;
    state.tone.bass_db = 3.0;
    state.eq15.gains_db[3] = 2.5;

    let hp_only = vec![AudioDeviceInfo {
        id: "{0.0.0.00000000}.{aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee}".to_string(),
        name: "Headphones (USB Audio)".to_string(),
        connection_name: "Headphones".to_string(),
        guid: "{aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee}".to_string(),
        is_default: true,
        is_builtin_speaker: false,
        apo_installed: false,
        apo_mode: None,
    }];

    let rendered = render_managed_config(&state, &hp_only, false);
    assert!(
        !rendered.contains("VSTPlugin:"),
        "headphone-only output must bypass VSTPlugin:\n{rendered}"
    );
    assert!(
        !rendered.contains("GraphicEQ:"),
        "headphone-only output must bypass GraphicEQ:\n{rendered}"
    );
    assert!(
        rendered.to_ascii_lowercase().contains("bypass"),
        "expected explicit auto-bypass comment:\n{rendered}"
    );
}

#[test]
fn all_topologies_and_independent_post_eq_overrides() {
    let devices = vec![sample_builtin_speaker()];

    // AllInOne
    let mut s = AppState::default();
    s.vb.enabled = true;
    s.vb.topology = PluginTopology::AllInOne;
    let out = render_managed_config(&s, &devices, false);
    assert!(out.contains("Mode 0.000000"), "AllInOne expected:\n{out}");
    assert!(!out.contains("Mode 0.500000"));
    assert!(!out.contains("Mode 1.000000"));

    // PreOnly
    s.vb.topology = PluginTopology::PreOnly;
    let out = render_managed_config(&s, &devices, false);
    assert!(out.contains("Mode 0.500000"), "PreOnly expected:\n{out}");
    assert!(!out.contains("Mode 1.000000"));

    // PostOnly with independent BoxF0 and Protect
    s.vb.topology = PluginTopology::PostOnly;
    s.vb.box_f0_hz = 320.0;
    s.vb.protect_db = -5.0;
    s.vb.post_box_f0_independent = true;
    s.vb.post_box_f0_hz = 210.0;
    s.vb.post_protect_independent = true;
    s.vb.post_protect_db = -1.5;
    let out = render_managed_config(&s, &devices, false);
    assert!(!out.contains("Mode 0.500000"));
    assert!(out.contains("Mode 1.000000"), "PostOnly expected:\n{out}");
    let expected_f0 = format!("BoxF0 {:.6}", VbParams::norm_box_f0(210.0));
    let expected_prot = format!("Protect {:.6}", VbParams::norm_protect(-1.5));
    assert!(out.contains(&expected_f0), "independent post BoxF0 missing:\n{out}");
    assert!(out.contains(&expected_prot), "independent post Protect missing:\n{out}");
}

#[test]
fn quoted_vst_path_commented_while_standalone_custom_preamp_preserved() {
    let sb = TempSandbox::new("quoted_vst");
    let cfg = "\
Preamp: -3.5 dB\n\
VSTPlugin: Library \"C:\\Program Files\\EqualizerAPO\\VSTPlugins\\LaptopVBass.dll\" Mode 0.0 Cutoff 0.286 Bass 0.333\n\
Filter: ON PK Fc 4000 Hz Gain -1.0 dB Q 1.0\n";
    let cfg_path = config_txt_path(sb.path());
    fs::write(&cfg_path, cfg).expect("write cfg");

    inject_managed_include(sb.path(), true).expect("inject with duplicate commenting");
    let out = fs::read_to_string(&cfg_path).expect("read out");
    assert!(is_managed_included(&out));
    assert!(
        out.lines().any(|l| l.trim() == "Preamp: -3.5 dB"),
        "standalone non-stock Preamp -3.5 dB must remain active:\n{out}"
    );
    assert!(
        out.lines()
            .filter(|l| !l.trim().starts_with('#'))
            .all(|l| !l.to_ascii_lowercase().contains("laptopvbass.dll")),
        "quoted legacy VSTPlugin line must be commented out:\n{out}"
    );
    assert!(out.lines().any(|l| l.trim() == "Filter: ON PK Fc 4000 Hz Gain -1.0 dB Q 1.0"));
}

#[test]
fn evaluate_health_matrix_covers_red_orange_green() {
    let mut state = AppState::default();
    state.calibrated = true;
    state.auto_lock_builtin_speaker = true;

    let dummy_invalid_dll = DllProbeInfo {
        exists: false,
        valid_vst2: false,
        error: Some("missing".to_string()),
        ..Default::default()
    };

    // Red when APO dir cannot be found.
    state.custom_apo_path = r"Z:\NonExistent_LaptopVBass_APO_Dir".to_string();
    let r_missing = evaluate_health(&state, &[sample_builtin_speaker()], &dummy_invalid_dll, &[]);
    assert_eq!(r_missing.level, HealthLevel::Red);

    // Orange when no output devices are detected (must never report false Green!).
    let sb = TempSandbox::new("health_matrix");
    let cfg_path = config_txt_path(sb.path());
    fs::write(&cfg_path, format!("{MANAGED_INCLUDE_LINE}\n")).unwrap();
    state.custom_apo_path = sb.path().to_string_lossy().to_string();
    let dll_ok = DllProbeInfo {
        exists: true,
        valid_vst2: true,
        version_string: Some("0.2.2-alpha".to_string()),
        sha256: Some("A".repeat(64)),
        ..Default::default()
    };
    let r_empty = evaluate_health(&state, &[], &dll_ok, &[]);
    assert_ne!(
        r_empty.level,
        HealthLevel::Green,
        "empty device list must never report Green"
    );

    // Red when built-in speaker lost APO mount (e.g. Windows update wipe).
    let mut lost_dev = sample_builtin_speaker();
    lost_dev.apo_installed = false;
    let r_lost = evaluate_health(&state, &[lost_dev], &dll_ok, &[]);
    assert_eq!(r_lost.level, HealthLevel::Red);

    // Orange when conflict detected or uncalibrated.
    let conflict = ConflictItem {
        name: "SampleApoSvc".to_string(),
        kind: "Service".to_string(),
        detail_zh: "冲突".to_string(),
        detail_en: "Conflict".to_string(),
    };
    let r_conflict = evaluate_health(&state, &[sample_builtin_speaker()], &dll_ok, &[conflict]);
    assert_ne!(r_conflict.level, HealthLevel::Green);

    // Headphone default device triggers auto-bypass flag.
    let mut hp = sample_builtin_speaker();
    hp.is_builtin_speaker = false;
    hp.apo_installed = false;
    let r_hp = evaluate_health(&state, &[hp], &dll_ok, &[]);
    assert!(r_hp.default_device_is_headphone_or_ext);
    assert_ne!(r_hp.level, HealthLevel::Green);
}

#[test]
fn sweep_osc_offline_continuity_no_clip_no_nan() {
    let gain = db_to_linear(-18.0);
    assert!(gain > 0.1 && gain < 0.2);

    let mut osc = SweepOscState::new(220.0, gain, 48_000);
    let mut buf = vec![0i16; 960 * 2];
    let mut prev_sample = 0i16;
    let mut max_step = 0i32;

    // Glide from 220 Hz down to 60 Hz across 20 blocks (400 ms), then fade out.
    for block in 0..20 {
        let t = block as f32 / 19.0;
        let freq = 220.0 * (60.0_f32 / 220.0_f32).powf(t);
        let env = if block < 16 { 1.0 } else { 0.0 };
        render_sweep_block(&mut buf, &mut osc, freq, gain, env);

        assert!(osc.phase.is_finite());
        assert!(osc.current_freq_hz.is_finite() && (60.0..=220.0).contains(&osc.current_freq_hz));
        assert!(osc.env.is_finite() && (0.0..=1.0).contains(&osc.env));

        for pair in buf.chunks_exact(2) {
            assert_eq!(pair[0], pair[1], "sweep must be identical dual-mono");
            let step = (pair[0] as i32 - prev_sample as i32).abs();
            if step > max_step {
                max_step = step;
            }
            prev_sample = pair[0];
        }
    }

    assert!(osc.current_freq_hz < 75.0, "expected glide close to 60 Hz, got {}", osc.current_freq_hz);
    assert_eq!(osc.env, 0.0, "expected fade-out to reach silence");
    assert!(
        max_step < 600,
        "unexpected click/discontinuity in sweep: max_step={max_step}"
    );
}

#[test]
fn app_state_serde_migration_and_clamping() {
    let sb = TempSandbox::new("serde_migrate");
    let cfg_path = sb.path().join("settings.json");

    // Minimal legacy JSON missing almost every new field.
    fs::write(&cfg_path, r#"{ "calibrated": true }"#).expect("write legacy json");
    let loaded = AppState::load_from_path(&cfg_path);
    assert!(loaded.calibrated);
    assert!((loaded.vb.cutoff_hz - 120.0).abs() < 0.01);
    assert_eq!(loaded.eq15.gains_db.len(), 15);

    // Out-of-range values must be safely clamped on load (full struct JSON so serde succeeds).
    let mut val = serde_json::to_value(AppState::default()).expect("serialize default AppState");
    val["sweep_volume_db"] = serde_json::json!(5.0);
    val["calibration_freq_hz"] = serde_json::json!(10.0);
    val["vb"]["cutoff_hz"] = serde_json::json!(999.0);
    val["vb"]["bass_pct"] = serde_json::json!(999.0);
    val["vb"]["protect_db"] = serde_json::json!(12.0);
    val["vb"]["ceiling_dbtp"] = serde_json::json!(2.0);
    val["tone"]["bass_db"] = serde_json::json!(20.0);
    val["tone"]["mid_db"] = serde_json::json!(-20.0);
    val["tone"]["treble_db"] = serde_json::json!(99.0);
    fs::write(&cfg_path, serde_json::to_string(&val).unwrap()).expect("write extreme json");
    let clamped = AppState::load_from_path(&cfg_path);
    assert_eq!(clamped.sweep_volume_db, -8.0);
    assert_eq!(clamped.calibration_freq_hz, 60.0);
    assert_eq!(clamped.vb.cutoff_hz, 220.0);
    assert_eq!(clamped.vb.bass_pct, 200.0);
    assert_eq!(clamped.vb.protect_db, 0.0);
    assert_eq!(clamped.vb.ceiling_dbtp, -0.3);
    assert_eq!(clamped.tone.bass_db, 4.0);
    assert_eq!(clamped.tone.mid_db, -4.0);
    assert_eq!(clamped.tone.treble_db, 4.0);
}
