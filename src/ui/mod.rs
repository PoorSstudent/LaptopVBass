pub mod advanced_vbass;
pub mod calibration;
pub mod eq15;
pub mod file_dialog;
pub mod home;
pub mod settings;
pub mod theme;

use crate::apo::generator::{render_managed_config, write_managed_config_atomic};
use crate::apo::importer::{analyze_existing_config, ExistingConfigAnalysis};
use crate::apo::repair::{
    install_manual_dll, repair_dll_permissions_and_restart, restart_audiosrv_elevated,
    scan_audio_conflicts_for_devices, switch_apo_mode_and_restart,
};
use crate::apo::{
    build_anonymized_diagnostic_report, config_txt_path, detect_apo_install_dir,
    evaluate_health, inject_managed_include, is_managed_included, managed_txt_path,
    restore_original_config, vst_dll_path,
};
use crate::audio::devices::{enumerate_output_devices, quick_audio_topology_signature};
use crate::audio::sweep::SweepPlayer;
use crate::audio::vst_probe::{probe_vst2_dll, DllProbeInfo};
use crate::i18n::t;
use crate::model::{
    AppState, AudioDeviceInfo, CloseBehavior, HealthLevel, HealthReport, Language, APP_NAME,
    APP_VERSION,
};
use crate::ui::advanced_vbass::{render_advanced_vbass_tab, AdvancedVbAction, AdvancedVbUiState};
use crate::ui::calibration::{CalibrationModal, CalibrationOutcome};
use crate::ui::eq15::{render_eq15_tab, Eq15Change, Eq15UiState};
use crate::ui::home::render_home;
use crate::ui::settings::{
    render_devices_repair_tab, render_general_about_tab, SettingsAction, SettingsUiState,
};
use crate::ui::theme::{
    apply_theme, build_app_icon, chip_button, primary_button, resolve_accent_color,
    resolve_dark_mode, secondary_button, setup_native_fonts, subtle_panel_frame,
    sync_win32_titlebar_dark_mode, ThemeColors,
};
use crate::updater::{
    check_dual_updates, download_and_verify_asset, stage_exe_self_update, DualUpdateCheckResult,
};
use egui::{Align, Color32, Layout, RichText, Rounding, Vec2};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

#[derive(Default)]
struct TrayController {
    active: AtomicBool,
    exit_requested: AtomicBool,
    force_exit: AtomicBool,
    is_zh: AtomicBool,
    tray_hwnd_isize: std::sync::atomic::AtomicIsize,
}

static TRAY_STATE: OnceLock<Arc<TrayController>> = OnceLock::new();

fn tray_controller() -> Arc<TrayController> {
    TRAY_STATE
        .get_or_init(|| Arc::new(TrayController::default()))
        .clone()
}

#[cfg(windows)]
mod single_instance {
    use crate::model::APP_NAME;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE,
    };
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, PostMessageW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW, WM_USER,
    };

    const WM_TRAY_RESTORE: u32 = WM_USER + 43;

    pub struct SingleInstanceGuard(HANDLE);

    impl Drop for SingleInstanceGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    fn wide_z(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    /// Acquire per-session named mutex. If another instance is already running,
    /// wake/restore its window (even from system tray) and return `None`.
    pub fn try_acquire_or_wake_existing() -> Option<SingleInstanceGuard> {
        let name = wide_z("Local\\LaptopVBass_SingleInstance_v1");
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if handle.is_null() {
            return Some(SingleInstanceGuard(std::ptr::null_mut()));
        }
        let err = unsafe { GetLastError() };
        if err == ERROR_ALREADY_EXISTS {
            unsafe {
                CloseHandle(handle);
            }
            // First try waking a tray-minimized instance cleanly via its hidden tray window.
            let tray_cls = wide_z("LaptopVBassTrayWindowClass");
            let tray_hwnd = unsafe { FindWindowW(tray_cls.as_ptr(), std::ptr::null()) };
            if !tray_hwnd.is_null() {
                unsafe {
                    PostMessageW(tray_hwnd, WM_TRAY_RESTORE, 0, 0);
                }
                return None;
            }
            // Otherwise focus the visible main window.
            let title = wide_z(APP_NAME);
            let main_hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
            if !main_hwnd.is_null() {
                unsafe {
                    ShowWindow(main_hwnd, SW_SHOW);
                    ShowWindow(main_hwnd, SW_RESTORE);
                    SetForegroundWindow(main_hwnd);
                }
            }
            return None;
        }
        Some(SingleInstanceGuard(handle))
    }
}

#[cfg(not(windows))]
mod single_instance {
    pub struct SingleInstanceGuard;
    pub fn try_acquire_or_wake_existing() -> Option<SingleInstanceGuard> {
        Some(SingleInstanceGuard)
    }
}

#[cfg(windows)]
mod win32_tray {
    use super::tray_controller;
    use crate::model::APP_NAME;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
        DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW, LoadIconW, PostMessageW,
        PostQuitMessage, SetForegroundWindow, ShowWindow, TrackPopupMenu, TranslateMessage,
        IDI_APPLICATION, MF_STRING, MSG, SW_HIDE, SW_RESTORE, SW_SHOW, TPM_BOTTOMALIGN,
        TPM_LEFTALIGN, TPM_RETURNCMD, WM_CLOSE, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP,
        WM_RBUTTONUP, WM_USER,
    };

    #[link(name = "kernel32")]
    extern "system" {
        fn SetProcessWorkingSetSize(
            hProcess: HANDLE,
            dwMinimumWorkingSetSize: usize,
            dwMaximumWorkingSetSize: usize,
        ) -> i32;
    }

    #[repr(C)]
    #[allow(non_snake_case)]
    struct TrayWndClassW {
        style: u32,
        lpfnWndProc: Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>,
        cbClsExtra: i32,
        cbWndExtra: i32,
        hInstance: windows_sys::Win32::Foundation::HINSTANCE,
        hIcon: windows_sys::Win32::UI::WindowsAndMessaging::HICON,
        hCursor: windows_sys::Win32::UI::WindowsAndMessaging::HCURSOR,
        hbrBackground: *mut core::ffi::c_void,
        lpszMenuName: *const u16,
        lpszClassName: *const u16,
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassW(lpWndClass: *const TrayWndClassW) -> u16;
    }

    const WM_TRAY_CALLBACK: u32 = WM_USER + 42;
    const WM_TRAY_RESTORE: u32 = WM_USER + 43;
    const CMD_SHOW: usize = 1001;
    const CMD_EXIT: usize = 1002;
    const TRAY_UID: u32 = 1;

    fn wide_z(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    fn trim_working_set() {
        unsafe {
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }

    fn restore_main_window() {
        let title = wide_z(APP_NAME);
        let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
        if !hwnd.is_null() {
            unsafe {
                ShowWindow(hwnd, SW_SHOW);
                ShowWindow(hwnd, SW_RESTORE);
                SetForegroundWindow(hwnd);
            }
        }
    }

    pub fn hide_main_window() {
        let title = wide_z(APP_NAME);
        let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
        if !hwnd.is_null() {
            unsafe {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    fn remove_icon(hwnd: HWND) {
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = TRAY_UID;
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }

    unsafe extern "system" fn tray_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_TRAY_RESTORE => {
                restore_main_window();
                remove_icon(hwnd);
                tray_controller().active.store(false, Ordering::SeqCst);
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
                return 0;
            }
            WM_TRAY_CALLBACK => {
                let evt = (lparam & 0xFFFF) as u32;
                if evt == WM_LBUTTONUP || evt == WM_LBUTTONDBLCLK {
                    restore_main_window();
                    remove_icon(hwnd);
                    tray_controller().active.store(false, Ordering::SeqCst);
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    return 0;
                } else if evt == WM_RBUTTONUP {
                    let hmenu = CreatePopupMenu();
                    if !hmenu.is_null() {
                        let is_zh = tray_controller().is_zh.load(Ordering::Relaxed);
                        let show_lbl = wide_z(if is_zh { "显示窗口" } else { "Show Window" });
                        let exit_lbl = wide_z(if is_zh { "彻底退出" } else { "Exit" });
                        AppendMenuW(hmenu, MF_STRING, CMD_SHOW, show_lbl.as_ptr());
                        AppendMenuW(hmenu, MF_STRING, CMD_EXIT, exit_lbl.as_ptr());
                        let mut pt: POINT = std::mem::zeroed();
                        GetCursorPos(&mut pt);
                        SetForegroundWindow(hwnd);
                        let cmd = TrackPopupMenu(
                            hmenu,
                            TPM_RETURNCMD | TPM_BOTTOMALIGN | TPM_LEFTALIGN,
                            pt.x,
                            pt.y,
                            0,
                            hwnd,
                            std::ptr::null(),
                        ) as usize;
                        DestroyMenu(hmenu);
                        if cmd == CMD_SHOW {
                            restore_main_window();
                            remove_icon(hwnd);
                            tray_controller().active.store(false, Ordering::SeqCst);
                            PostMessageW(hwnd, WM_CLOSE, 0, 0);
                        } else if cmd == CMD_EXIT {
                            let ctrl = tray_controller();
                            ctrl.exit_requested.store(true, Ordering::SeqCst);
                            ctrl.force_exit.store(true, Ordering::SeqCst);
                            remove_icon(hwnd);
                            ctrl.active.store(false, Ordering::SeqCst);
                            let title = wide_z(APP_NAME);
                            let main_hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
                            if !main_hwnd.is_null() {
                                ShowWindow(main_hwnd, SW_SHOW);
                                PostMessageW(main_hwnd, WM_CLOSE, 0, 0);
                            }
                            PostMessageW(hwnd, WM_CLOSE, 0, 0);
                        }
                    }
                    return 0;
                }
            }
            WM_CLOSE => {
                remove_icon(hwnd);
                DestroyWindow(hwnd);
                return 0;
            }
            WM_DESTROY => {
                tray_controller().tray_hwnd_isize.store(0, Ordering::SeqCst);
                PostQuitMessage(0);
                return 0;
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    pub fn minimize_to_tray(egui_ctx: egui::Context, is_zh: bool) {
        let ctrl = tray_controller();
        ctrl.is_zh.store(is_zh, Ordering::Relaxed);
        if ctrl.active.swap(true, Ordering::SeqCst) {
            hide_main_window();
            trim_working_set();
            return;
        }
        hide_main_window();
        trim_working_set();
        std::thread::spawn(move || unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let cls_name = wide_z("LaptopVBassTrayWindowClass");
            let wc = TrayWndClassW {
                lpfnWndProc: Some(tray_wnd_proc),
                hInstance: hinst,
                lpszClassName: cls_name.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                0,
                cls_name.as_ptr(),
                cls_name.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                restore_main_window();
                ctrl.active.store(false, Ordering::SeqCst);
                return;
            }
            ctrl.tray_hwnd_isize.store(hwnd as isize, Ordering::SeqCst);

            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = hwnd;
            nid.uID = TRAY_UID;
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.uCallbackMessage = WM_TRAY_CALLBACK;
            // Load embedded custom waveform icon resource (ID 1), fallback to default app icon.
            let custom_icon = LoadIconW(hinst, 1usize as *const u16);
            nid.hIcon = if !custom_icon.is_null() {
                custom_icon
            } else {
                LoadIconW(std::ptr::null_mut(), IDI_APPLICATION)
            };
            let tip_text = if is_zh {
                "LaptopVBass — 点击恢复窗口"
            } else {
                "LaptopVBass — Click to restore"
            };
            let tip = wide_z(tip_text);
            let n = tip.len().min(nid.szTip.len());
            nid.szTip[..n].copy_from_slice(&tip[..n]);
            Shell_NotifyIconW(NIM_ADD, &nid);

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            ctrl.active.store(false, Ordering::SeqCst);
            ctrl.tray_hwnd_isize.store(0, Ordering::SeqCst);
            egui_ctx.request_repaint();
        });
    }

    pub fn cleanup_tray() {
        let ctrl = tray_controller();
        let raw = ctrl.tray_hwnd_isize.swap(0, Ordering::SeqCst);
        if raw != 0 {
            unsafe {
                PostMessageW(raw as HWND, WM_CLOSE, 0, 0);
            }
        }
        ctrl.active.store(false, Ordering::SeqCst);
    }
}

#[cfg(not(windows))]
mod win32_tray {
    pub fn minimize_to_tray(_egui_ctx: egui::Context, _is_zh: bool) {}
    pub fn cleanup_tray() {}
}

pub const HOME_SIZE: Vec2 = Vec2::new(460.0, 560.0);
pub const SETTINGS_SIZE: Vec2 = Vec2::new(720.0, 620.0);
const DEBOUNCE_DURATION: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewMode {
    Home,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingsTab {
    Eq15,
    AdvancedVbass,
    DevicesRepair,
    GeneralAbout,
}

struct SystemSnapshot {
    apo_dir: Option<PathBuf>,
    devices: Vec<AudioDeviceInfo>,
    dll_info: DllProbeInfo,
    health: HealthReport,
}

enum BgMessage {
    SystemRefreshed(SystemSnapshot),
    AudioTopologyChanged,
    UpdatesChecked(DualUpdateCheckResult),
    UpdateCompleted { is_app: bool, result: Result<String, String> },
}

pub struct LaptopVBassApp {
    state: AppState,
    settings_path: PathBuf,
    sandbox_apo_dir: Option<PathBuf>,
    apo_dir: Option<PathBuf>,
    devices: Vec<AudioDeviceInfo>,
    dll_info: DllProbeInfo,
    health: HealthReport,

    view: ViewMode,
    tab: SettingsTab,
    last_window_size: Vec2,

    colors: ThemeColors,
    accent: Color32,
    theme_checked_at: Instant,
    cjk_loaded: bool,

    dirty_since: Option<Instant>,
    config_dirty: bool,
    calibration_bypass: bool,
    sweep: SweepPlayer,
    calib_modal: CalibrationModal,

    migration_modal_open: bool,
    migration_analysis: Option<ExistingConfigAnalysis>,

    eq_ui: Eq15UiState,
    vb_ui: AdvancedVbUiState,
    s_ui: SettingsUiState,

    bg_rx: Option<Receiver<BgMessage>>,
    bg_tx: mpsc::Sender<BgMessage>,
    refreshing_system: bool,
    watcher_stop: Arc<AtomicBool>,
    startup_frames: u8,
}

fn parse_cli_args() -> (Option<PathBuf>, bool) {
    let args: Vec<String> = std::env::args().collect();
    let mut sandbox = None;
    let mut open_settings = false;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--sandbox-apo" {
            if let Some(dir) = args.get(i + 1) {
                sandbox = Some(PathBuf::from(dir));
            }
        } else if let Some(rest) = args[i].strip_prefix("--sandbox-apo=") {
            if !rest.is_empty() {
                sandbox = Some(PathBuf::from(rest));
            }
        } else if args[i] == "--open-settings" {
            open_settings = true;
        }
        i += 1;
    }
    (sandbox, open_settings)
}

pub fn run_app() -> eframe::Result<()> {
    let (sandbox_apo, open_settings) = parse_cli_args();

    // Enforce single instance for normal launches (sandbox QA launches bypass mutex).
    let _single_guard = if sandbox_apo.is_none() {
        match single_instance::try_acquire_or_wake_existing() {
            Some(g) => Some(g),
            None => return Ok(()),
        }
    } else {
        None
    };

    let initial_size = if open_settings {
        SETTINGS_SIZE
    } else {
        HOME_SIZE
    };
    let icon = std::sync::Arc::new(build_app_icon(resolve_accent_color()));

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_icon(icon)
            .with_inner_size(initial_size)
            .with_min_inner_size(initial_size)
            .with_resizable(true),
        // 2D UI never needs depth/stencil/MSAA framebuffers — trim GPU & RAM overhead.
        depth_buffer: 0,
        stencil_buffer: 0,
        multisampling: 0,
        ..Default::default()
    };

    eframe::run_native(
        APP_NAME,
        native_options,
        Box::new(move |cc| {
            let mut app = LaptopVBassApp::new(&cc.egui_ctx, sandbox_apo);
            if open_settings {
                app.view = ViewMode::Settings;
                app.last_window_size = SETTINGS_SIZE;
            }
            Ok(Box::new(app))
        }),
    )
}

impl LaptopVBassApp {
    fn new(ctx: &egui::Context, sandbox_apo_dir: Option<PathBuf>) -> Self {
        let settings_path = if let Some(ref sb) = sandbox_apo_dir {
            sb.join("sandbox_settings.json")
        } else {
            AppState::settings_file_path()
        };
        let state = AppState::load_from_path(&settings_path);
        let load_cjk = state.language == Language::Zh;
        setup_native_fonts(ctx, load_cjk);
        let accent = resolve_accent_color();
        let dark = resolve_dark_mode(state.theme);
        let colors = ThemeColors::build(dark, accent);
        apply_theme(ctx, &colors);

        let apo_dir = sandbox_apo_dir
            .clone()
            .or_else(|| detect_apo_install_dir(&state.custom_apo_path));

        // Inspect existing config.txt on first launch for safe migration prompt.
        let mut migration_modal_open = false;
        let mut migration_analysis = None;
        if !state.migration_prompt_done {
            if let Some(ref dir) = apo_dir {
                let cfg_path = config_txt_path(dir);
                if let Ok(raw) = std::fs::read_to_string(&cfg_path) {
                    if !is_managed_included(&raw) {
                        let analysis = analyze_existing_config(&raw);
                        if analysis.has_existing_geq || analysis.has_existing_vbass {
                            migration_modal_open = true;
                            migration_analysis = Some(analysis);
                        }
                    }
                }
            }
        }

        let mut calib_modal = CalibrationModal::default();
        if !state.first_launch_done && !migration_modal_open {
            calib_modal.open_with(state.calibration_freq_hz);
        }

        let (bg_tx, bg_rx) = mpsc::channel();
        let watcher_stop = Arc::new(AtomicBool::new(false));
        let mut app = Self {
            state,
            settings_path,
            sandbox_apo_dir,
            apo_dir,
            devices: Vec::new(),
            dll_info: DllProbeInfo::default(),
            health: HealthReport::default(),
            view: ViewMode::Home,
            tab: SettingsTab::Eq15,
            last_window_size: HOME_SIZE,
            colors,
            accent,
            theme_checked_at: Instant::now(),
            cjk_loaded: load_cjk,
            dirty_since: None,
            config_dirty: false,
            calibration_bypass: false,
            sweep: SweepPlayer::new(),
            calib_modal,
            migration_modal_open,
            migration_analysis,
            eq_ui: Eq15UiState::default(),
            vb_ui: AdvancedVbUiState::default(),
            s_ui: SettingsUiState::default(),
            bg_rx: Some(bg_rx),
            bg_tx,
            refreshing_system: false,
            watcher_stop,
            startup_frames: 0,
        };

        app.spawn_system_refresh();
        app.spawn_hotplug_watcher(ctx.clone());
        app
    }

    fn ensure_cjk_fonts(&mut self, ctx: &egui::Context) {
        if !self.cjk_loaded {
            setup_native_fonts(ctx, true);
            self.cjk_loaded = true;
        }
    }

    fn spawn_hotplug_watcher(&self, egui_ctx: egui::Context) {
        let stop = self.watcher_stop.clone();
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let mut last_sig = quick_audio_topology_signature();
            while !stop.load(Ordering::Relaxed) {
                for _ in 0..25 {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                // Pause polling while hidden in system tray to keep idle CPU strictly 0%.
                if tray_controller().active.load(Ordering::Relaxed) {
                    continue;
                }
                let cur = quick_audio_topology_signature();
                if cur != last_sig {
                    last_sig = cur;
                    if tx.send(BgMessage::AudioTopologyChanged).is_ok() {
                        egui_ctx.request_repaint();
                    }
                }
            }
        });
    }

    fn refresh_theme(&mut self, ctx: &egui::Context) {
        self.accent = resolve_accent_color();
        let dark = resolve_dark_mode(self.state.theme);
        self.colors = ThemeColors::build(dark, self.accent);
        apply_theme(ctx, &self.colors);
        sync_win32_titlebar_dark_mode(APP_NAME, dark);
        self.theme_checked_at = Instant::now();
    }

    fn set_view(&mut self, ctx: &egui::Context, mode: ViewMode) {
        self.view = mode;
        let target = match mode {
            ViewMode::Home => HOME_SIZE,
            ViewMode::Settings => SETTINGS_SIZE,
        };
        if (target - self.last_window_size).length() > 1.0 {
            self.last_window_size = target;
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(target));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(target));
        }
    }

    fn mark_dirty_debounce(&mut self) {
        self.config_dirty = true;
        self.dirty_since = Some(Instant::now());
    }

    fn save_settings_only(&self) {
        let _ = self.state.save_to_path(&self.settings_path);
    }

    fn flush_now(&mut self) {
        self.dirty_since = None;
        self.config_dirty = false;
        self.state.vb.clamp_all();
        self.state.tone.clamp_all();
        let _ = self.state.save_to_path(&self.settings_path);
        if let Some(ref dir) = self.apo_dir {
            let content = render_managed_config(&self.state, &self.devices, self.calibration_bypass);
            let _ = write_managed_config_atomic(dir, &content);
        }
    }

    fn spawn_system_refresh(&mut self) {
        if self.refreshing_system {
            return;
        }
        self.refreshing_system = true;
        let tx = self.bg_tx.clone();
        let state_snap = self.state.clone();
        let sandbox = self.sandbox_apo_dir.clone();

        std::thread::spawn(move || {
            let apo_dir = sandbox.or_else(|| detect_apo_install_dir(&state_snap.custom_apo_path));
            let devices = enumerate_output_devices();
            let dll_info = if let Some(ref dir) = apo_dir {
                probe_vst2_dll(&vst_dll_path(dir))
            } else {
                DllProbeInfo::default()
            };
            let conflicts = scan_audio_conflicts_for_devices(&devices);
            let health = evaluate_health(&state_snap, &devices, &dll_info, &conflicts);
            let _ = tx.send(BgMessage::SystemRefreshed(SystemSnapshot {
                apo_dir,
                devices,
                dll_info,
                health,
            }));
        });
    }

    fn spawn_check_updates(&mut self) {
        if self.s_ui.update_checking {
            return;
        }
        // Persist proxy override in settings.json without rewriting Equalizer APO managed config.
        self.save_settings_only();
        self.s_ui.update_checking = true;
        self.s_ui.update_msg = None;
        let tx = self.bg_tx.clone();
        let dll_ver = self.dll_info.version_string.clone();
        let channel = self.state.update_channel;
        let proxy = self.state.proxy_override.clone();

        std::thread::spawn(move || {
            let res = check_dual_updates(APP_VERSION, dll_ver.as_deref(), channel, &proxy);
            let _ = tx.send(BgMessage::UpdatesChecked(res));
        });
    }

    fn spawn_download_update(&mut self, is_app: bool) {
        if self.s_ui.update_downloading {
            return;
        }
        let Some(res) = &self.s_ui.update_result else {
            return;
        };
        let status = if is_app { &res.app } else { &res.core_dll };
        let Some(rel) = &status.latest else {
            return;
        };

        let target_asset = rel.assets.iter().find(|a| {
            let lower = a.name.to_lowercase();
            if is_app {
                lower.ends_with(".exe") && !lower.contains("setup")
            } else {
                lower == "laptopvbass.dll" || lower.ends_with(".dll")
            }
        });
        let Some(asset) = target_asset.cloned() else {
            self.s_ui.update_msg = Some(
                t(
                    self.state.language,
                    "未在 Release 中找到匹配的安装文件",
                    "No matching asset found in Release",
                )
                .to_string(),
            );
            return;
        };

        let sums_url = rel
            .assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
            .map(|a| a.download_url.clone());
        let proxy = self.state.proxy_override.clone();
        let apo_dir = self.apo_dir.clone();
        let tx = self.bg_tx.clone();
        let lang = self.state.language;

        self.s_ui.update_downloading = true;
        self.s_ui.update_msg = Some(format!(
            "{} {}...",
            t(lang, "正在下载并校验", "Downloading & verifying"),
            asset.name
        ));

        std::thread::spawn(move || {
            let tmp_dest = std::env::temp_dir().join(format!("lvb_update_{}", asset.name));
            let dl_res = download_and_verify_asset(
                &asset.download_url,
                sums_url.as_deref(),
                &asset.name,
                &tmp_dest,
                &proxy,
            );
            let final_res = match dl_res {
                Ok(_sha) => {
                    if is_app {
                        stage_exe_self_update(&tmp_dest)
                    } else if let Some(dir) = apo_dir {
                        install_manual_dll(&tmp_dest, &dir)
                    } else {
                        Err("Equalizer APO directory not found".to_string())
                    }
                }
                Err(e) => Err(e),
            };
            let _ = tx.send(BgMessage::UpdateCompleted {
                is_app,
                result: final_res,
            });
        });
    }

    fn drain_bg_messages(&mut self, ctx: &egui::Context) {
        let mut msgs = Vec::new();
        if let Some(rx) = &self.bg_rx {
            while let Ok(m) = rx.try_recv() {
                msgs.push(m);
            }
        }
        for m in msgs {
            match m {
                BgMessage::SystemRefreshed(snap) => {
                    self.refreshing_system = false;
                    self.apo_dir = snap.apo_dir;
                    // Upgrade fonts on demand if any Windows audio device name contains CJK/non-ASCII chars.
                    let needs_cjk = snap
                        .devices
                        .iter()
                        .any(|d| !d.name.is_ascii() || !d.connection_name.is_ascii());
                    if needs_cjk {
                        self.ensure_cjk_fonts(ctx);
                    }
                    // Cache built-in speaker selector(s) in settings.json so even fast edits never lose Device lock.
                    let builtins: Vec<String> = snap
                        .devices
                        .iter()
                        .filter(|d| d.is_builtin_speaker)
                        .map(|d| d.apo_selector())
                        .filter(|s| !s.trim().is_empty())
                        .collect();
                    if !builtins.is_empty() && builtins != self.state.cached_builtin_selectors {
                        self.state.cached_builtin_selectors = builtins;
                        self.save_settings_only();
                    }
                    self.devices = snap.devices;
                    self.dll_info = snap.dll_info;
                    self.health = snap.health;
                }
                BgMessage::AudioTopologyChanged => {
                    self.spawn_system_refresh();
                }
                BgMessage::UpdatesChecked(res) => {
                    self.s_ui.update_checking = false;
                    self.s_ui.update_result = Some(res);
                    self.s_ui.update_msg = Some(
                        t(self.state.language, "更新检查完成", "Update check finished").to_string(),
                    );
                }
                BgMessage::UpdateCompleted { is_app, result } => {
                    self.s_ui.update_downloading = false;
                    match result {
                        Ok(msg) => {
                            self.s_ui.update_msg = Some(msg);
                            if !is_app {
                                self.spawn_system_refresh();
                            }
                        }
                        Err(e) => {
                            self.s_ui.update_msg = Some(format!("Error: {}", e));
                        }
                    }
                }
            }
        }
    }

    fn health_pill_text(&self) -> &'static str {
        let lang = self.state.language;
        match self.health.level {
            HealthLevel::Green => t(lang, "已生效", "Active"),
            HealthLevel::Orange => {
                if self.health.default_device_is_headphone_or_ext {
                    t(lang, "耳机旁路", "HP Bypass")
                } else {
                    t(lang, "需留意", "Warning")
                }
            }
            HealthLevel::Red => t(lang, "未生效", "Inactive"),
        }
    }

    fn handle_settings_action(&mut self, ctx: &egui::Context, act: SettingsAction) {
        let lang = self.state.language;
        match act {
            SettingsAction::None => {}
            SettingsAction::DebounceFlush => {
                self.mark_dirty_debounce();
            }
            SettingsAction::ImmediateFlush => {
                self.flush_now();
                self.spawn_system_refresh();
            }
            SettingsAction::RefreshSystem => {
                self.spawn_system_refresh();
            }
            SettingsAction::ThemeOrLangChanged => {
                if self.state.language == Language::Zh {
                    self.ensure_cjk_fonts(ctx);
                }
                self.refresh_theme(ctx);
                self.save_settings_only();
            }
            SettingsAction::ToggleApoMode(guid, mode) => {
                if let Some(ref dir) = self.apo_dir {
                    let res = switch_apo_mode_and_restart(&guid, mode, dir);
                    self.s_ui.repair_status = Some(match res {
                        Ok(m) => (false, m),
                        Err(e) => (true, e),
                    });
                    self.spawn_system_refresh();
                }
            }
            SettingsAction::RepairAclAndRestart => {
                if let Some(ref dir) = self.apo_dir {
                    let res = repair_dll_permissions_and_restart(
                        &vst_dll_path(dir),
                        &managed_txt_path(dir),
                    );
                    self.s_ui.repair_status = Some(match res {
                        Ok(m) => (false, m),
                        Err(e) => (true, e),
                    });
                    self.spawn_system_refresh();
                }
            }
            SettingsAction::RestartAudiosrv => {
                let res = restart_audiosrv_elevated();
                self.s_ui.repair_status = Some(match res {
                    Ok(m) => (false, m),
                    Err(e) => (true, e),
                });
                self.spawn_system_refresh();
            }
            SettingsAction::InjectInclude => {
                if let Some(ref dir) = self.apo_dir {
                    let res = inject_managed_include(dir, false);
                    self.s_ui.repair_status = Some(match res {
                        Ok(()) => (
                            false,
                            t(lang, "已挂载到 config.txt", "Mounted into config.txt").to_string(),
                        ),
                        Err(e) => (true, e),
                    });
                    self.flush_now();
                    self.spawn_system_refresh();
                }
            }
            SettingsAction::ResetAudioDefaults => {
                self.state.reset_audio_defaults();
                self.flush_now();
                self.s_ui.repair_status = Some((
                    false,
                    t(
                        lang,
                        "已恢复默认音效参数（Equalizer APO 挂载保持不变）",
                        "Tuning parameters reset to defaults (APO mount kept)",
                    )
                    .to_string(),
                ));
            }
            SettingsAction::DetachAndRestore => {
                if let Some(ref dir) = self.apo_dir {
                    let res = restore_original_config(dir);
                    self.s_ui.repair_status = Some(match res {
                        Ok(()) => (
                            false,
                            t(lang, "已还原原始 config.txt", "Original config.txt restored")
                                .to_string(),
                        ),
                        Err(e) => (true, e),
                    });
                    self.spawn_system_refresh();
                }
            }
            SettingsAction::InstallManualDll(src) => {
                if let Some(ref dir) = self.apo_dir {
                    let res = install_manual_dll(&src, dir);
                    self.s_ui.repair_status = Some(match res {
                        Ok(m) => (false, m),
                        Err(e) => (true, e),
                    });
                    self.spawn_system_refresh();
                }
            }
            SettingsAction::CopyDiagnosticReport => {
                let report =
                    build_anonymized_diagnostic_report(&self.state, &self.health, &self.devices);
                ctx.copy_text(report);
                self.s_ui.repair_status = Some((
                    false,
                    t(
                        lang,
                        "已复制脱敏诊断报告到剪贴板（不含个人路径/用户名）",
                        "Copied anonymized diagnostic report (no personal paths/usernames)",
                    )
                    .to_string(),
                ));
            }
            SettingsAction::CheckUpdates => self.spawn_check_updates(),
            SettingsAction::UpdateApp => self.spawn_download_update(true),
            SettingsAction::UpdateCoreDll => self.spawn_download_update(false),
        }
    }

    fn show_migration_modal(&mut self, ctx: &egui::Context) {
        if !self.migration_modal_open {
            return;
        }
        let Some(analysis) = self.migration_analysis.clone() else {
            self.migration_modal_open = false;
            return;
        };
        let lang = self.state.language;
        let colors = self.colors;

        let screen = ctx.screen_rect();
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("mig_dim"),
        ))
        .rect_filled(screen, Rounding::ZERO, Color32::from_black_alpha(120));

        egui::Window::new(t(lang, "检测到现有 Equalizer APO 配置", "Existing Equalizer APO Config"))
            .id(egui::Id::new("migration_modal"))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(420.0, 0.0))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.label(
                    RichText::new(t(
                        lang,
                        "我们发现你的 config.txt 中已包含以下配置（原文件将自动完整备份为 .laptopvbass.bak）：",
                        "Your existing config.txt contains the following (automatically backed up to .laptopvbass.bak):",
                    ))
                    .size(12.0)
                    .color(colors.text_muted),
                );

                subtle_panel_frame(&colors).show(ui, |ui| {
                    if analysis.has_existing_geq {
                        ui.label(
                            RichText::new(format!(
                                "• {} ({} points → 15 bands)",
                                t(lang, "自定义 GraphicEQ 均衡曲线", "Custom GraphicEQ curve"),
                                analysis.raw_geq_points
                            ))
                            .size(12.0)
                            .color(colors.text),
                        );
                    }
                    if analysis.has_existing_vbass {
                        ui.label(
                            RichText::new(format!(
                                "• {}",
                                t(lang, "旧版 LaptopVBass.dll 挂载", "Existing LaptopVBass.dll mount")
                            ))
                            .size(12.0)
                            .color(colors.text),
                        );
                    }
                });

                ui.label(
                    RichText::new(t(
                        lang,
                        "为避免两套插件或均衡器串联叠加，建议直接「一键迁移并接管」（原配置会完整保留在 .bak 备份中，随时可还原）。",
                        "To prevent double-stacked DSP/EQ, choose Migrate & Manage (your original config is safely kept in .bak and can be restored anytime).",
                    ))
                    .size(11.5)
                    .color(colors.orange),
                );

                ui.horizontal(|ui| {
                    if secondary_button(
                        ui,
                        t(lang, "暂不修改（保持原配置）", "Not Now (Keep Untouched)"),
                        &colors,
                    )
                    .clicked()
                    {
                        self.migration_modal_open = false;
                        if !self.state.first_launch_done {
                            self.calib_modal.open_with(self.state.calibration_freq_hz);
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(
                            ui,
                            t(lang, "一键迁移并接管（推荐）", "Migrate & Manage (Rec.)"),
                            &colors,
                        )
                        .clicked()
                        {
                            if let Some(eq15) = analysis.imported_eq15 {
                                self.state.eq15.gains_db = eq15;
                                self.state.eq15.active_preset_id = None;
                            }
                            if let Some(preamp) = analysis.imported_preamp_db {
                                self.state.eq15.preamp_db = preamp;
                            }
                            if let Some(vb) = analysis.imported_vb {
                                self.state.vb = vb;
                                self.state.vb.clamp_all();
                            }
                            if let Some(ref dir) = self.apo_dir {
                                let _ = inject_managed_include(dir, true);
                            }
                            self.state.migration_prompt_done = true;
                            self.migration_modal_open = false;
                            self.flush_now();
                            if !self.state.first_launch_done {
                                self.calib_modal.open_with(self.state.calibration_freq_hz);
                            }
                            self.spawn_system_refresh();
                        }
                    });
                });
            });
    }
}

impl eframe::App for LaptopVBassApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_bg_messages(ctx);

        // Periodically refresh Windows dark/accent theme if set to System.
        if self.state.theme == crate::model::ThemePreference::System
            && self.theme_checked_at.elapsed() > Duration::from_secs(5)
        {
            self.refresh_theme(ctx);
        }

        // 200 ms debounce writer for smooth slider dragging without disk thrash.
        if let Some(since) = self.dirty_since {
            if since.elapsed() >= DEBOUNCE_DURATION {
                self.flush_now();
            } else {
                ctx.request_repaint_after(DEBOUNCE_DURATION.saturating_sub(since.elapsed()));
            }
        }

        // Sync native Win32 DWM titlebar dark/light mode once HWND exists.
        if self.startup_frames == 1 {
            sync_win32_titlebar_dark_mode(APP_NAME, self.colors.dark);
        }

        // If user clicked Exit from system tray menu, close cleanly now.
        if tray_controller().exit_requested.swap(false, Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        // Handle clean window close (default ExitZeroRam: stop sweep, flush ONLY if dirty, 0 MB RAM).
        if ctx.input(|i| i.viewport().close_requested()) {
            let had_bypass = self.calib_modal.force_stop(&mut self.sweep) || self.calibration_bypass;
            self.calibration_bypass = false;
            if had_bypass || self.config_dirty || self.dirty_since.is_some() {
                self.flush_now();
            }
            let force_exit = tray_controller().force_exit.swap(false, Ordering::SeqCst);
            if !force_exit && self.state.close_behavior == CloseBehavior::MinimizeToTray {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                win32_tray::minimize_to_tray(ctx.clone(), self.state.language == Language::Zh);
            } else {
                self.watcher_stop.store(true, Ordering::SeqCst);
                win32_tray::cleanup_tray();
            }
        }

        let colors = self.colors;
        let lang = self.state.language;

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(colors.bg)
                    .inner_margin(egui::Margin::same(16.0)),
            )
            .show(ctx, |ui| match self.view {
                ViewMode::Home => {
                    let pill_txt = self.health_pill_text();
                    let act = render_home(ui, &mut self.state, self.health.level, pill_txt, &colors);
                    if act.toggle_language {
                        self.state.language = match self.state.language {
                            Language::Zh => Language::En,
                            Language::En => {
                                self.ensure_cjk_fonts(ctx);
                                Language::Zh
                            }
                        };
                        self.save_settings_only();
                    }
                    if act.open_settings {
                        self.set_view(ctx, ViewMode::Settings);
                    }
                    if act.open_repair {
                        self.tab = SettingsTab::DevicesRepair;
                        self.set_view(ctx, ViewMode::Settings);
                        self.spawn_system_refresh();
                    }
                    if act.open_calibration {
                        self.calib_modal.open_with(self.state.calibration_freq_hz);
                    }
                    if act.immediate_flush {
                        self.flush_now();
                    } else if act.schedule_debounce {
                        self.mark_dirty_debounce();
                    }
                }
                ViewMode::Settings => {
                    // Header bar with Back button + 4 tabs
                    ui.horizontal(|ui| {
                        if secondary_button(ui, t(lang, "← 返回主页", "← Home"), &colors).clicked()
                        {
                            self.set_view(ctx, ViewMode::Home);
                        }
                        ui.add_space(6.0);
                        for &(tab, zh, en) in &[
                            (SettingsTab::Eq15, "15段均衡", "15-Band EQ"),
                            (SettingsTab::AdvancedVbass, "虚拟低音", "VBass"),
                            (SettingsTab::DevicesRepair, "设备与排障", "Devices & Repair"),
                            (SettingsTab::GeneralAbout, "通用与更新", "General & Updates"),
                        ] {
                            if chip_button(ui, t(lang, zh, en), self.tab == tab, &colors).clicked() {
                                self.tab = tab;
                                if tab == SettingsTab::DevicesRepair {
                                    self.spawn_system_refresh();
                                }
                            }
                        }
                    });
                    ui.add_space(10.0);

                    match self.tab {
                        SettingsTab::Eq15 => {
                            match render_eq15_tab(
                                ui,
                                ctx,
                                &mut self.state,
                                &mut self.eq_ui,
                                &colors,
                            ) {
                                Eq15Change::None => {}
                                Eq15Change::Debounce => self.mark_dirty_debounce(),
                                Eq15Change::Immediate => self.flush_now(),
                            }
                        }
                        SettingsTab::AdvancedVbass => {
                            match render_advanced_vbass_tab(
                                ui,
                                &mut self.state,
                                &mut self.vb_ui,
                                &colors,
                            ) {
                                AdvancedVbAction::None => {}
                                AdvancedVbAction::Debounce => self.mark_dirty_debounce(),
                                AdvancedVbAction::Immediate => self.flush_now(),
                                AdvancedVbAction::OpenCalibration => {
                                    self.calib_modal.open_with(self.state.calibration_freq_hz);
                                }
                            }
                        }
                        SettingsTab::DevicesRepair => {
                            let act = render_devices_repair_tab(
                                ui,
                                &mut self.state,
                                &self.devices,
                                &self.health,
                                &self.dll_info,
                                self.apo_dir.as_deref(),
                                self.sandbox_apo_dir.is_some(),
                                &mut self.s_ui,
                                &colors,
                            );
                            self.handle_settings_action(ctx, act);
                        }
                        SettingsTab::GeneralAbout => {
                            let act = render_general_about_tab(
                                ui,
                                &mut self.state,
                                &self.dll_info,
                                &mut self.s_ui,
                                &colors,
                            );
                            self.handle_settings_action(ctx, act);
                        }
                    }
                }
            });

        // Modals
        self.show_migration_modal(ctx);

        match self
            .calib_modal
            .show(ctx, &mut self.state, &mut self.sweep, &colors)
        {
            CalibrationOutcome::None => {}
            CalibrationOutcome::BypassChanged(active) => {
                self.calibration_bypass = active;
                self.flush_now();
            }
            CalibrationOutcome::Completed(freq) => {
                self.calibration_bypass = false;
                self.state.calibration_freq_hz = freq.round();
                self.state.vb.apply_calibration_rolloff(freq);
                self.state.calibrated = true;
                self.state.first_launch_done = true;
                self.flush_now();
                self.spawn_system_refresh();
            }
            CalibrationOutcome::Skipped => {
                self.calibration_bypass = false;
                self.state.calibration_freq_hz = 120.0;
                self.state.first_launch_done = true;
                self.flush_now();
            }
            CalibrationOutcome::Closed { save_settings_only } => {
                if self.calibration_bypass {
                    self.calibration_bypass = false;
                    self.flush_now();
                } else if save_settings_only {
                    self.save_settings_only();
                }
            }
        }

        if self.startup_frames < 5 {
            self.startup_frames += 1;
            ctx.request_repaint_after(Duration::from_millis(60));
        } else if self.refreshing_system
            || self.s_ui.update_checking
            || self.s_ui.update_downloading
        {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.watcher_stop.store(true, Ordering::SeqCst);
        win32_tray::cleanup_tray();
        let had_bypass = self.calib_modal.force_stop(&mut self.sweep) || self.calibration_bypass;
        self.calibration_bypass = false;
        if had_bypass || self.config_dirty || self.dirty_since.is_some() {
            self.flush_now();
        }
    }
}
