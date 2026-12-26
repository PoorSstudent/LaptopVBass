use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const APP_NAME: &str = "LaptopVBass";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const CORE_NAME_ZH: &str = "LaptopVBass 算法";
pub const CORE_NAME_EN: &str = "LaptopVBass Algorithm";
pub const APP_GITHUB_REPO: &str = "PoorSstudent/LaptopVBass";
pub const CORE_GITHUB_REPO: &str = "PoorSstudent/LaptopVBass-Core";
pub const EQUALIZER_APO_URL: &str = "https://sourceforge.net/projects/equalizerapo/";
pub const MANAGED_CONFIG_FILENAME: &str = "LaptopVBass_managed.txt";
pub const BACKUP_CONFIG_FILENAME: &str = "config.txt.laptopvbass.bak";

/// Standard ISO 15-band 2/3-octave Graphic EQ center frequencies (Hz).
pub const EQ15_FREQS: [f64; 15] = [
    25.0, 40.0, 63.0, 100.0, 160.0, 250.0, 400.0, 630.0, 1000.0, 1600.0, 2500.0, 4000.0, 6300.0,
    10000.0, 16000.0,
];

/// Foolproof Home tone slider limit (+/- 4.0 dB, 0.5 dB step).
pub const TONE_RANGE_DB: f32 = 4.0;
pub const TONE_STEP_DB: f32 = 0.5;
/// Advanced 15-band Graphic EQ slider limit (+/- 15.0 dB).
pub const EQ15_RANGE_DB: f32 = 15.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    Zh,
    En,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemePreference {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloseBehavior {
    /// Default: exit completely on window close (0 MB RAM, 0% CPU background).
    ExitZeroRam,
    /// Optional: hide window to Windows notification tray.
    MinimizeToTray,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PluginTopology {
    /// Recommended: Pre-EQ (Mode 0.5) -> Home Tone + 15-band GEQ -> Post-EQ (Mode 1.0).
    PrePostSandwich,
    /// Single instance (Mode 0.0) followed by Tone + GEQ (or before).
    AllInOne,
    /// Pre-EQ only (Mode 0.5).
    PreOnly,
    /// Post-EQ protection only (Mode 1.0).
    PostOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ApoInstallMode {
    SfxEfx,
    LfxGfx,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateChannel {
    IncludeAlpha,
    StableOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HealthLevel {
    /// Green dot: all checks pass and plugin is actively enhancing built-in speakers.
    Green,
    /// Orange dot: engine functional, but non-fatal attention needed (conflict, headphone bypass, uncalibrated).
    Orange,
    /// Red dot: plugin inactive or unable to work (missing APO/DLL, wiped registry, no ACL, Audiosrv stopped).
    Red,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HealthAction {
    InstallOrLocateApo,
    RepairApoMount,
    RepairDllPermissions,
    InstallOrLocateDll,
    RestartAudiosrv,
    InjectManagedInclude,
    OpenSoundSettings,
    OpenCalibration,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthIssue {
    pub level: HealthLevel,
    pub code: String,
    pub title_zh: String,
    pub title_en: String,
    pub detail_zh: String,
    pub detail_en: String,
    pub action: Option<HealthAction>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictItem {
    pub name: String,
    pub kind: String,
    pub detail_zh: String,
    pub detail_en: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HealthReport {
    pub level: HealthLevel,
    pub summary_zh: String,
    pub summary_en: String,
    pub issues: Vec<HealthIssue>,
    pub active_on_builtin_speaker: bool,
    pub default_device_is_headphone_or_ext: bool,
    pub apo_install_path: Option<String>,
    pub dll_path: Option<String>,
    pub dll_version: Option<String>,
    pub dll_sha256: Option<String>,
    pub dll_acl_ok: bool,
    pub config_include_ok: bool,
    pub audiosrv_running: bool,
    pub conflicts: Vec<ConflictItem>,
}

impl Default for HealthLevel {
    fn default() -> Self {
        HealthLevel::Orange
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub connection_name: String,
    pub guid: String,
    pub is_default: bool,
    pub is_builtin_speaker: bool,
    pub apo_installed: bool,
    pub apo_mode: Option<ApoInstallMode>,
}

impl AudioDeviceInfo {
    /// Equalizer APO `Device:` selector token.
    pub fn apo_selector(&self) -> String {
        if !self.guid.is_empty() {
            self.guid.clone()
        } else if !self.connection_name.is_empty() {
            format!("{} {}", self.connection_name, self.name)
        } else {
            self.name.clone()
        }
    }
}

/// Home 3-band foolproof tone controls (-4.0 .. +4.0 dB), additive over the 15-band GEQ.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToneState {
    pub bass_db: f32,
    pub mid_db: f32,
    pub treble_db: f32,
}

impl Default for ToneState {
    fn default() -> Self {
        Self {
            bass_db: 0.0,
            mid_db: 0.0,
            treble_db: 0.0,
        }
    }
}

impl ToneState {
    pub fn clamp_all(&mut self) {
        self.bass_db = self.bass_db.clamp(-TONE_RANGE_DB, TONE_RANGE_DB);
        self.mid_db = self.mid_db.clamp(-TONE_RANGE_DB, TONE_RANGE_DB);
        self.treble_db = self.treble_db.clamp(-TONE_RANGE_DB, TONE_RANGE_DB);
    }

    pub fn is_flat(&self) -> bool {
        self.bass_db.abs() < 0.05 && self.mid_db.abs() < 0.05 && self.treble_db.abs() < 0.05
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Eq15Preset {
    pub id: &'static str,
    pub name_zh: &'static str,
    pub name_en: &'static str,
    pub preamp_db: f32,
    pub gains_db: [f32; 15],
}

/// 5 practical built-in 15-band EQ presets (Flat / Pop Smooth / Vocal Clarity / Cinema / Warm & Gentle).
pub const EQ15_BUILTIN_PRESETS: [Eq15Preset; 5] = [
    Eq15Preset {
        id: "flat",
        name_zh: "平坦直通",
        name_en: "Flat",
        preamp_db: 0.0,
        gains_db: [0.0; 15],
    },
    Eq15Preset {
        id: "pop_smooth",
        name_zh: "流行耐听",
        name_en: "Pop Smooth",
        preamp_db: -1.5,
        gains_db: [
            0.0, 0.0, 0.5, 1.5, 2.0, 1.0, -0.5, -1.0, -0.5, 0.5, 1.0, 1.5, 1.5, 1.0, 0.5,
        ],
    },
    Eq15Preset {
        id: "vocal_clarity",
        name_zh: "人声清亮",
        name_en: "Vocal Clarity",
        preamp_db: -1.5,
        gains_db: [
            0.0, 0.0, 0.0, 0.5, 0.5, -1.0, -1.5, -0.5, 1.0, 2.0, 2.5, 2.0, 1.0, 0.5, 0.0,
        ],
    },
    Eq15Preset {
        id: "cinema",
        name_zh: "影院沉浸",
        name_en: "Cinema",
        preamp_db: -2.0,
        gains_db: [
            0.0, 0.5, 1.5, 2.5, 2.5, 1.5, 0.0, -1.0, 0.5, 1.5, 2.0, 1.5, 1.0, 1.0, 0.5,
        ],
    },
    Eq15Preset {
        id: "warm_gentle",
        name_zh: "温润护耳",
        name_en: "Warm & Gentle",
        preamp_db: -1.0,
        gains_db: [
            0.0, 0.0, 0.5, 1.5, 2.0, 1.5, 0.5, 0.0, -0.5, -1.0, -1.5, -2.0, -2.5, -3.0, -3.0,
        ],
    },
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Eq15State {
    pub enabled: bool,
    pub preamp_db: f32,
    pub gains_db: [f32; 15],
    pub active_preset_id: Option<String>,
}

impl Default for Eq15State {
    fn default() -> Self {
        Self {
            enabled: true,
            preamp_db: 0.0,
            gains_db: [0.0; 15],
            active_preset_id: Some("flat".to_string()),
        }
    }
}

impl Eq15State {
    pub fn is_flat(&self) -> bool {
        self.preamp_db.abs() < 0.05 && self.gains_db.iter().all(|g| g.abs() < 0.05)
    }

    pub fn apply_builtin(&mut self, preset: &Eq15Preset) {
        self.preamp_db = preset.preamp_db;
        self.gains_db = preset.gains_db;
        self.active_preset_id = Some(preset.id.to_string());
    }

    pub fn smooth_curve(&mut self) {
        let old = self.gains_db;
        for i in 0..15 {
            let l = if i > 0 { old[i - 1] } else { old[i] };
            let r = if i + 1 < 15 { old[i + 1] } else { old[i] };
            let v = 0.25 * l + 0.5 * old[i] + 0.25 * r;
            self.gains_db[i] = (v * 2.0).round() * 0.5;
        }
        self.active_preset_id = None;
    }

    pub fn reset(&mut self) {
        self.preamp_db = 0.0;
        self.gains_db = [0.0; 15];
        self.active_preset_id = Some("flat".to_string());
    }
}

/// Complete 8-parameter state matching LaptopVBass.dll VST2 ABI exactly.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VbParams {
    /// Home master toggle: when false, Pre-EQ synthesis is disabled while Tone/EQ15/Post-EQ remain active!
    pub enabled: bool,
    pub topology: PluginTopology,
    /// Cutoff / crossover frequency in [80.0, 220.0] Hz.
    pub cutoff_hz: f32,
    /// Virtual bass strength in [0.0, 300.0] % (Home slider capped at 200% unless expert_unlock_300).
    pub bass_pct: f32,
    pub expert_unlock_300: bool,
    /// Harmonic warmth tilt in [0.0, 100.0] %.
    pub warmth_pct: f32,
    /// ISO 226 loudness adaptation in [0.0, 100.0] %.
    pub iso_adpt_pct: f32,
    /// Enclosure resonance BoxF0 in [120.0, 650.0] Hz.
    pub box_f0_hz: f32,
    pub post_box_f0_independent: bool,
    pub post_box_f0_hz: f32,
    /// Excursion protection ceiling in [-18.0, 0.0] dBFS.
    pub protect_db: f32,
    pub post_protect_independent: bool,
    pub post_protect_db: f32,
    /// 8x True-Peak ceiling in [-3.0, -0.3] dBTP.
    pub ceiling_dbtp: f32,
}

impl Default for VbParams {
    fn default() -> Self {
        Self {
            enabled: true,
            topology: PluginTopology::PrePostSandwich,
            cutoff_hz: 120.0,
            bass_pct: 100.0,
            expert_unlock_300: false,
            warmth_pct: 50.0,
            iso_adpt_pct: 60.0,
            box_f0_hz: 240.0,
            post_box_f0_independent: false,
            post_box_f0_hz: 240.0,
            protect_db: -4.0,
            post_protect_independent: false,
            post_protect_db: -4.0,
            ceiling_dbtp: -1.0,
        }
    }
}

impl VbParams {
    pub fn clamp_all(&mut self) {
        self.cutoff_hz = self.cutoff_hz.clamp(80.0, 220.0);
        let max_bass = if self.expert_unlock_300 { 300.0 } else { 200.0 };
        self.bass_pct = self.bass_pct.clamp(0.0, max_bass);
        self.warmth_pct = self.warmth_pct.clamp(0.0, 100.0);
        self.iso_adpt_pct = self.iso_adpt_pct.clamp(0.0, 100.0);
        self.box_f0_hz = self.box_f0_hz.clamp(120.0, 650.0);
        self.post_box_f0_hz = self.post_box_f0_hz.clamp(120.0, 650.0);
        self.protect_db = self.protect_db.clamp(-18.0, 0.0);
        self.post_protect_db = self.post_protect_db.clamp(-18.0, 0.0);
        self.ceiling_dbtp = self.ceiling_dbtp.clamp(-3.0, -0.3);
    }

    pub fn effective_post_box_f0(&self) -> f32 {
        if self.post_box_f0_independent {
            self.post_box_f0_hz
        } else {
            self.box_f0_hz
        }
    }

    pub fn effective_post_protect(&self) -> f32 {
        if self.post_protect_independent {
            self.post_protect_db
        } else {
            self.protect_db
        }
    }

    /// Derive acoustic speaker parameters from user's interactive sine-slider roll-off frequency.
    /// Does NOT touch Tone or 15-band EQ!
    pub fn apply_calibration_rolloff(&mut self, f_rolloff_hz: f32) {
        let fc = f_rolloff_hz.clamp(80.0, 220.0);
        self.cutoff_hz = fc.round();
        let f0 = (fc * 2.10).clamp(150.0, 480.0).round();
        self.box_f0_hz = f0;
        self.post_box_f0_hz = f0;
        // Smaller/higher-rolloff micro-speakers benefit from slightly tighter excursion protection.
        let t = ((fc - 90.0) / 90.0).clamp(0.0, 1.0);
        let prot = -2.5 - 3.5 * t;
        let prot_step = (prot * 2.0).round() * 0.5;
        self.protect_db = prot_step;
        self.post_protect_db = prot_step;
        self.clamp_all();
    }

    // Exact VST2 normalized parameter encoders matching LaptopVBass.dll (`dsp.rs`):
    pub fn norm_cutoff(fc: f32) -> f32 {
        ((fc - 80.0) / 140.0).clamp(0.0, 1.0)
    }
    pub fn norm_bass(pct: f32) -> f32 {
        (pct / 300.0).clamp(0.0, 1.0)
    }
    pub fn norm_pct(pct: f32) -> f32 {
        (pct / 100.0).clamp(0.0, 1.0)
    }
    pub fn norm_box_f0(f0: f32) -> f32 {
        ((f0 - 120.0) / 530.0).clamp(0.0, 1.0)
    }
    pub fn norm_protect(db: f32) -> f32 {
        ((db + 18.0) / 18.0).clamp(0.0, 1.0)
    }
    pub fn norm_ceiling(db: f32) -> f32 {
        ((db + 3.0) / 2.7).clamp(0.0, 1.0)
    }

    pub fn decode_cutoff(n: f32) -> f32 {
        80.0 + n.clamp(0.0, 1.0) * 140.0
    }
    pub fn decode_bass(n: f32) -> f32 {
        n.clamp(0.0, 1.0) * 300.0
    }
    pub fn decode_box_f0(n: f32) -> f32 {
        120.0 + n.clamp(0.0, 1.0) * 530.0
    }
    pub fn decode_protect(n: f32) -> f32 {
        -18.0 + n.clamp(0.0, 1.0) * 18.0
    }
    pub fn decode_ceiling(n: f32) -> f32 {
        -3.0 + n.clamp(0.0, 1.0) * 2.7
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomPreset {
    pub name: String,
    pub vb: VbParams,
    pub tone: ToneState,
    pub eq15: Eq15State,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PresetShareBundle {
    pub format: String,
    pub name: String,
    pub app_version: String,
    pub vb: VbParams,
    pub tone: ToneState,
    pub eq15: Eq15State,
}

impl PresetShareBundle {
    pub const FORMAT_V1: &'static str = "LaptopVBass-Preset-v1";

    pub fn from_state(name: String, state: &AppState) -> Self {
        Self {
            format: Self::FORMAT_V1.to_string(),
            name,
            app_version: APP_VERSION.to_string(),
            vb: state.vb.clone(),
            tone: state.tone,
            eq15: state.eq15.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppState {
    pub schema_version: u32,
    pub calibrated: bool,
    pub first_launch_done: bool,
    pub migration_prompt_done: bool,
    pub language: Language,
    pub theme: ThemePreference,
    pub close_behavior: CloseBehavior,
    pub update_channel: UpdateChannel,
    pub proxy_override: String,
    pub custom_apo_path: String,
    pub auto_lock_builtin_speaker: bool,
    pub selected_device_selectors: Vec<String>,
    pub cached_builtin_selectors: Vec<String>,
    pub sweep_volume_db: f32,
    pub calibration_freq_hz: f32,
    pub vb: VbParams,
    pub tone: ToneState,
    pub eq15: Eq15State,
    pub custom_presets: Vec<CustomPreset>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            schema_version: 1,
            calibrated: false,
            first_launch_done: false,
            migration_prompt_done: false,
            language: detect_system_language(),
            theme: ThemePreference::System,
            close_behavior: CloseBehavior::ExitZeroRam,
            update_channel: UpdateChannel::IncludeAlpha,
            proxy_override: String::new(),
            custom_apo_path: String::new(),
            auto_lock_builtin_speaker: true,
            selected_device_selectors: Vec::new(),
            cached_builtin_selectors: Vec::new(),
            sweep_volume_db: -18.0,
            calibration_freq_hz: 120.0,
            vb: VbParams::default(),
            tone: ToneState::default(),
            eq15: Eq15State::default(),
            custom_presets: Vec::new(),
        }
    }
}

impl AppState {
    pub fn settings_file_path() -> PathBuf {
        if let Ok(appdata) = std::env::var("APPDATA") {
            PathBuf::from(appdata).join("LaptopVBass").join("settings.json")
        } else {
            PathBuf::from("settings.json")
        }
    }

    pub fn load_from_path(path: &std::path::Path) -> Self {
        if let Ok(raw) = std::fs::read_to_string(path) {
            let clean = raw.trim_start_matches('\u{feff}');
            if let Ok(mut s) = serde_json::from_str::<AppState>(clean) {
                s.vb.clamp_all();
                s.tone.clamp_all();
                s.sweep_volume_db = s.sweep_volume_db.clamp(-30.0, -8.0);
                s.calibration_freq_hz = s.calibration_freq_hz.clamp(60.0, 220.0);
                return s;
            }
        }
        Self::default()
    }

    pub fn save_to_path(&self, path: &std::path::Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    pub fn load() -> Self {
        Self::load_from_path(&Self::settings_file_path())
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to_path(&Self::settings_file_path())
    }

    /// Reset audio tuning parameters (VBass + Tone + EQ15) back to clean defaults
    /// without detaching Equalizer APO management.
    pub fn reset_audio_defaults(&mut self) {
        self.vb = VbParams::default();
        self.tone = ToneState::default();
        self.eq15 = Eq15State::default();
    }
}

/// Detect Windows UI language (Chinese -> Zh, otherwise En).
pub fn detect_system_language() -> Language {
    #[cfg(windows)]
    {
        let lang_id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        // Primary language ID 0x04 = LANG_CHINESE
        if (lang_id & 0x03FF) == 0x0004 {
            return Language::Zh;
        }
        return Language::En;
    }
    #[cfg(not(windows))]
    {
        Language::En
    }
}
