pub mod generator;
pub mod importer;
pub mod repair;

use std::fs;
use std::path::{Path, PathBuf};

use crate::audio::vst_probe::DllProbeInfo;
use crate::model::{
    AppState, AudioDeviceInfo, ConflictItem, HealthAction, HealthIssue, HealthLevel, HealthReport,
    APP_VERSION, BACKUP_CONFIG_FILENAME, MANAGED_CONFIG_FILENAME,
};

pub const MANAGED_BEGIN: &str = "# LaptopVBass-Managed-Begin";
pub const MANAGED_END: &str = "# LaptopVBass-Managed-End";
pub const MANAGED_INCLUDE_LINE: &str = "Include: LaptopVBass_managed.txt";

fn is_valid_apo_dir(path: &Path) -> bool {
    path.is_dir() && path.join("config").is_dir()
}

#[cfg(windows)]
fn read_hklm_string(subkey: &str, value_name: &str, flags: u32) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
        REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    };

    let subkey_w: Vec<u16> = std::ffi::OsStr::new(subkey)
        .encode_wide()
        .chain(Some(0))
        .collect();
    let value_w: Vec<u16> = std::ffi::OsStr::new(value_name)
        .encode_wide()
        .chain(Some(0))
        .collect();

    let mut hkey: HKEY = std::ptr::null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            subkey_w.as_ptr(),
            0,
            KEY_READ | flags,
            &mut hkey,
        )
    };
    if status != ERROR_SUCCESS || hkey.is_null() {
        return None;
    }

    let mut val_type: REG_VALUE_TYPE = 0;
    let mut byte_len: u32 = 0;
    let query_sz = unsafe {
        RegQueryValueExW(
            hkey,
            value_w.as_ptr(),
            std::ptr::null(),
            &mut val_type,
            std::ptr::null_mut(),
            &mut byte_len,
        )
    };
    if query_sz != ERROR_SUCCESS || (val_type != REG_SZ && val_type != REG_EXPAND_SZ) || byte_len < 2
    {
        unsafe {
            RegCloseKey(hkey);
        }
        return None;
    }

    let mut buf: Vec<u16> = vec![0; (byte_len as usize + 1) / 2];
    let query = unsafe {
        RegQueryValueExW(
            hkey,
            value_w.as_ptr(),
            std::ptr::null(),
            &mut val_type,
            buf.as_mut_ptr() as *mut u8,
            &mut byte_len,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    if query != ERROR_SUCCESS {
        return None;
    }

    let u16_len = (byte_len as usize) / 2;
    let slice = &buf[..u16_len.min(buf.len())];
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let s = String::from_utf16_lossy(&slice[..end]).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Detect the Equalizer APO installation directory.
pub fn detect_apo_install_dir(custom_override: &str) -> Option<PathBuf> {
    let trimmed = custom_override.trim();
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if is_valid_apo_dir(&p) {
            return Some(p);
        }
    }

    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Registry::{KEY_WOW64_32KEY, KEY_WOW64_64KEY};
        let probes = [
            ("SOFTWARE\\EqualizerAPO", KEY_WOW64_64KEY),
            ("SOFTWARE\\EqualizerAPO", KEY_WOW64_32KEY),
            ("SOFTWARE\\WOW6432Node\\EqualizerAPO", 0),
        ];
        for (subkey, flags) in probes {
            if let Some(dir) = read_hklm_string(subkey, "InstallPath", flags) {
                let p = PathBuf::from(dir);
                if is_valid_apo_dir(&p) {
                    return Some(p);
                }
            }
        }
    }

    for candidate in [
        r"C:\Program Files\EqualizerAPO",
        r"D:\Program Files\EqualizerAPO",
    ] {
        let p = PathBuf::from(candidate);
        if is_valid_apo_dir(&p) {
            return Some(p);
        }
    }

    None
}

pub fn config_txt_path(apo_dir: &Path) -> PathBuf {
    apo_dir.join("config").join("config.txt")
}

pub fn managed_txt_path(apo_dir: &Path) -> PathBuf {
    apo_dir.join("config").join(MANAGED_CONFIG_FILENAME)
}

pub fn backup_txt_path(apo_dir: &Path) -> PathBuf {
    apo_dir.join("config").join(BACKUP_CONFIG_FILENAME)
}

pub fn vst_dll_path(apo_dir: &Path) -> PathBuf {
    apo_dir.join("VSTPlugins").join("LaptopVBass.dll")
}

/// Return true if `config_txt` contains an active (uncommented) `Include: LaptopVBass_managed.txt`.
pub fn is_managed_included(config_txt: &str) -> bool {
    let target_lower = MANAGED_CONFIG_FILENAME.to_ascii_lowercase();
    for line in config_txt.trim_start_matches('\u{feff}').lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if t.len() >= 8 && t[..8].eq_ignore_ascii_case("include:") {
            let arg = t[8..].trim().trim_matches('"').to_ascii_lowercase();
            if arg == target_lower
                || arg.ends_with(&format!("\\{target_lower}"))
                || arg.ends_with(&format!("/{target_lower}"))
            {
                return true;
            }
        }
    }
    false
}

/// Ensure a one-time backup `config.txt.laptopvbass.bak` exists. NEVER overwrites an existing backup!
pub fn ensure_backup(apo_dir: &Path) -> Result<PathBuf, String> {
    let cfg = config_txt_path(apo_dir);
    let bak = backup_txt_path(apo_dir);
    if bak.exists() {
        return Ok(bak);
    }
    if let Some(parent) = bak.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
    }
    if cfg.exists() {
        fs::copy(&cfg, &bak).map_err(|e| format!("Failed to backup config.txt: {e}"))?;
    } else {
        fs::write(&bak, "").map_err(|e| format!("Failed to create empty backup: {e}"))?;
    }
    Ok(bak)
}

fn is_stock_minus6_preamp(trimmed: &str) -> bool {
    if trimmed.len() < 7 || !trimmed[..7].eq_ignore_ascii_case("preamp:") {
        return false;
    }
    let rest = trimmed[7..].trim();
    let Some(token) = rest.split_whitespace().next() else {
        return false;
    };
    let num = token
        .trim_end_matches("dB")
        .trim_end_matches("DB")
        .trim_end_matches("db");
    num.parse::<f32>()
        .map(|v| (v + 6.0).abs() <= 0.01)
        .unwrap_or(false)
}

fn is_preamp_line(trimmed: &str) -> bool {
    trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("preamp:")
}

fn is_duplicate_legacy_line(trimmed: &str, comment_custom_preamp: bool) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("vstplugin:") && lower.contains("laptopvbass.dll") {
        return true;
    }
    if lower.starts_with("graphiceq:") {
        return true;
    }
    if comment_custom_preamp && is_preamp_line(trimmed) {
        return true;
    }
    is_stock_minus6_preamp(trimmed)
}

/// Non-destructively inject `# LaptopVBass-Managed-Begin / Include: LaptopVBass_managed.txt / # LaptopVBass-Managed-End`
/// into `config.txt`, optionally commenting out legacy duplicate lines.
pub fn inject_managed_include(
    apo_dir: &Path,
    comment_out_duplicates: bool,
) -> Result<(), String> {
    ensure_backup(apo_dir)?;
    let cfg_path = config_txt_path(apo_dir);
    let raw = if cfg_path.exists() {
        fs::read_to_string(&cfg_path).map_err(|e| format!("Failed to read config.txt: {e}"))?
    } else {
        String::new()
    };

    let newline = if raw.contains("\r\n") { "\r\n" } else { "\n" };
    let content = raw.trim_start_matches('\u{feff}');
    let already_included = is_managed_included(content);

    // If migrating an existing GraphicEQ line, also comment out its companion custom Preamp:
    // so it doesn't silently double-attenuate after LaptopVBass manages preamp inside managed.txt.
    let has_active_geq_outside_managed = if comment_out_duplicates {
        let mut in_blk = false;
        content.lines().any(|line| {
            let t = line.trim();
            if t.eq_ignore_ascii_case(MANAGED_BEGIN) {
                in_blk = true;
                return false;
            }
            if t.eq_ignore_ascii_case(MANAGED_END) {
                in_blk = false;
                return false;
            }
            !in_blk
                && !t.starts_with('#')
                && t.len() >= 10
                && t[..10].eq_ignore_ascii_case("graphiceq:")
        })
    } else {
        false
    };

    let mut out_lines: Vec<String> = Vec::new();
    let mut in_managed_block = false;
    for line in content.lines() {
        let t = line.trim();
        if t.eq_ignore_ascii_case(MANAGED_BEGIN) {
            in_managed_block = true;
            out_lines.push(line.to_string());
            continue;
        }
        if t.eq_ignore_ascii_case(MANAGED_END) {
            in_managed_block = false;
            out_lines.push(line.to_string());
            continue;
        }
        if !in_managed_block && comment_out_duplicates && !t.is_empty() && !t.starts_with('#') {
            if is_duplicate_legacy_line(t, has_active_geq_outside_managed) {
                out_lines.push(format!("# [LaptopVBass migrated] {line}"));
                continue;
            }
        }
        out_lines.push(line.to_string());
    }

    if !already_included {
        if let Some(last) = out_lines.last() {
            if !last.trim().is_empty() {
                out_lines.push(String::new());
            }
        }
        out_lines.push(MANAGED_BEGIN.to_string());
        out_lines.push(MANAGED_INCLUDE_LINE.to_string());
        out_lines.push(MANAGED_END.to_string());
    }

    let final_text = if out_lines.is_empty() {
        String::new()
    } else {
        format!("{}{newline}", out_lines.join(newline))
    };

    generator::write_file_atomic(&cfg_path, &final_text)
}

/// Restore `config.txt` from the original `config.txt.laptopvbass.bak` backup.
pub fn restore_original_config(apo_dir: &Path) -> Result<(), String> {
    let bak = backup_txt_path(apo_dir);
    if !bak.exists() {
        return Err("No original config.txt backup found / 未找到原始 config.txt 备份".to_string());
    }
    let original = fs::read_to_string(&bak).map_err(|e| format!("Failed to read backup: {e}"))?;
    generator::write_file_atomic(&config_txt_path(apo_dir), &original)
}

#[cfg(test)]
fn parse_icacls_local_service_rx(output: &str) -> bool {
    for line in output.lines() {
        let lower = line.to_ascii_lowercase();
        let is_local_service = lower.contains("local service")
            || lower.contains("s-1-5-19")
            || line.contains("本地服务");
        if !is_local_service {
            continue;
        }
        if lower.contains("(deny)") || lower.contains("deny:") || lower.contains(":(n)") {
            continue;
        }
        if lower.contains("(rx)")
            || lower.contains("(r)")
            || lower.contains("(m)")
            || lower.contains("(f)")
            || lower.contains("(r,")
            || lower.contains(",rx)")
            || lower.contains("(rx,")
        {
            return true;
        }
    }
    false
}

/// Locale-proof Win32 DACL check verifying `NT AUTHORITY\LOCAL SERVICE` (`WinLocalServiceSid`)
/// has read & execute permission (with no explicit DENY) on `dll_path`.
#[cfg(windows)]
pub fn check_dll_local_service_acl(dll_path: &Path) -> bool {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{ERROR_SUCCESS, LocalFree};
    use windows_sys::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
    use windows_sys::Win32::Security::{
        AclSizeInformation, CreateWellKnownSid, EqualSid, GetAce, GetAclInformation,
        WinLocalServiceSid, ACCESS_ALLOWED_ACE, ACCESS_DENIED_ACE, ACL, ACL_SIZE_INFORMATION,
        DACL_SECURITY_INFORMATION, SECURITY_MAX_SID_SIZE,
    };

    const ACCESS_ALLOWED_ACE_TYPE: u8 = 0x0;
    const ACCESS_DENIED_ACE_TYPE: u8 = 0x1;
    const FILE_READ_DATA: u32 = 0x0001;
    const FILE_EXECUTE: u32 = 0x0020;
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_EXECUTE: u32 = 0x2000_0000;
    const GENERIC_ALL: u32 = 0x1000_0000;

    if !dll_path.exists() {
        return false;
    }

    let path_w: Vec<u16> = dll_path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();

    let mut p_dacl: *mut ACL = std::ptr::null_mut();
    let mut p_sd: *mut c_void = std::ptr::null_mut();
    let rc = unsafe {
        GetNamedSecurityInfoW(
            path_w.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut p_dacl,
            std::ptr::null_mut(),
            &mut p_sd,
        )
    };
    if rc != ERROR_SUCCESS {
        if !p_sd.is_null() {
            unsafe { LocalFree(p_sd) };
        }
        return false;
    }

    let result = (|| -> bool {
        // Null DACL grants full access to everyone.
        if p_dacl.is_null() {
            return true;
        }

        let mut sid_buf = [0u8; SECURITY_MAX_SID_SIZE as usize];
        let mut sid_len = sid_buf.len() as u32;
        let ok_sid = unsafe {
            CreateWellKnownSid(
                WinLocalServiceSid,
                std::ptr::null_mut(),
                sid_buf.as_mut_ptr() as *mut c_void,
                &mut sid_len,
            )
        };
        if ok_sid == 0 {
            return false;
        }
        let ls_sid = sid_buf.as_mut_ptr() as *mut c_void;

        let mut acl_info = ACL_SIZE_INFORMATION {
            AceCount: 0,
            AclBytesInUse: 0,
            AclBytesFree: 0,
        };
        let ok_info = unsafe {
            GetAclInformation(
                p_dacl,
                (&mut acl_info as *mut ACL_SIZE_INFORMATION).cast::<c_void>(),
                std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            )
        };
        if ok_info == 0 {
            return false;
        }

        let mut allowed_mask: u32 = 0;
        let mut denied_mask: u32 = 0;
        for i in 0..acl_info.AceCount {
            let mut p_ace: *mut c_void = std::ptr::null_mut();
            if unsafe { GetAce(p_dacl, i, &mut p_ace) } == 0 || p_ace.is_null() {
                continue;
            }
            let ace_type = unsafe { *(p_ace as *const u8) };
            if ace_type == ACCESS_DENIED_ACE_TYPE {
                let ace = unsafe { &*(p_ace as *const ACCESS_DENIED_ACE) };
                let ace_sid = (&ace.SidStart as *const u32).cast::<c_void>().cast_mut();
                if unsafe { EqualSid(ace_sid, ls_sid) } != 0 {
                    denied_mask |= ace.Mask;
                }
            } else if ace_type == ACCESS_ALLOWED_ACE_TYPE {
                let ace = unsafe { &*(p_ace as *const ACCESS_ALLOWED_ACE) };
                let ace_sid = (&ace.SidStart as *const u32).cast::<c_void>().cast_mut();
                if unsafe { EqualSid(ace_sid, ls_sid) } != 0 {
                    allowed_mask |= ace.Mask;
                }
            }
        }

        let effective = allowed_mask & !denied_mask;
        let has_read = (effective & (FILE_READ_DATA | GENERIC_READ | GENERIC_ALL)) != 0;
        let has_exec = (effective & (FILE_EXECUTE | GENERIC_EXECUTE | GENERIC_ALL)) != 0;
        has_read && has_exec
    })();

    if !p_sd.is_null() {
        unsafe { LocalFree(p_sd) };
    }
    result
}

#[cfg(not(windows))]
pub fn check_dll_local_service_acl(dll_path: &Path) -> bool {
    dll_path.exists()
}

/// Query Windows SCM to check whether the `Audiosrv` service is currently running.
#[cfg(windows)]
pub fn is_audiosrv_running() -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatus, SC_MANAGER_CONNECT,
        SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_STATUS,
    };

    let scm = unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT) };
    if scm.is_null() {
        return false;
    }
    let name_w: Vec<u16> = std::ffi::OsStr::new("Audiosrv")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let svc = unsafe { OpenServiceW(scm, name_w.as_ptr(), SERVICE_QUERY_STATUS) };
    if svc.is_null() {
        unsafe {
            CloseServiceHandle(scm);
        }
        return false;
    }
    let mut status: SERVICE_STATUS = unsafe { std::mem::zeroed() };
    let ok = unsafe { QueryServiceStatus(svc, &mut status) };
    unsafe {
        CloseServiceHandle(svc);
        CloseServiceHandle(scm);
    }
    ok != 0 && status.dwCurrentState == SERVICE_RUNNING
}

#[cfg(not(windows))]
pub fn is_audiosrv_running() -> bool {
    false
}

fn selector_matches_device(selector: &str, dev: &AudioDeviceInfo) -> bool {
    let s = selector.trim();
    if s.is_empty() {
        return false;
    }
    s.eq_ignore_ascii_case(&dev.apo_selector())
        || (!dev.guid.is_empty() && s.eq_ignore_ascii_case(&dev.guid))
        || (!dev.id.is_empty() && s.eq_ignore_ascii_case(&dev.id))
        || s.eq_ignore_ascii_case(&dev.name)
}

/// Evaluate complete Equalizer APO + LaptopVBass health status (Red / Orange / Green).
pub fn evaluate_health(
    state: &AppState,
    devices: &[AudioDeviceInfo],
    dll_info: &DllProbeInfo,
    conflicts: &[ConflictItem],
) -> HealthReport {
    let mut issues: Vec<HealthIssue> = Vec::new();
    let apo_dir = detect_apo_install_dir(&state.custom_apo_path);
    let dll_path = apo_dir.as_ref().map(|d| vst_dll_path(d));
    let dll_acl_ok = dll_path
        .as_ref()
        .filter(|_| dll_info.exists)
        .map(|p| check_dll_local_service_acl(p))
        .unwrap_or(false);
    let config_include_ok = apo_dir
        .as_ref()
        .and_then(|d| fs::read_to_string(config_txt_path(d)).ok())
        .map(|txt| is_managed_included(&txt))
        .unwrap_or(false);
    let audiosrv_running = is_audiosrv_running();

    if apo_dir.is_none() {
        issues.push(HealthIssue {
            level: HealthLevel::Red,
            code: "apo_missing".to_string(),
            title_zh: "未检测到 Equalizer APO".to_string(),
            title_en: "Equalizer APO not found".to_string(),
            detail_zh: "请安装 Equalizer APO 或在设置中手动指定安装路径。".to_string(),
            detail_en: "Please install Equalizer APO or set its install folder in Settings.".to_string(),
            action: Some(HealthAction::InstallOrLocateApo),
        });
    }

    if !dll_info.exists {
        issues.push(HealthIssue {
            level: HealthLevel::Red,
            code: "dll_missing".to_string(),
            title_zh: "未找到 LaptopVBass.dll 插件".to_string(),
            title_en: "LaptopVBass.dll is missing".to_string(),
            detail_zh: "请下载或手动选择 LaptopVBass.dll 安装到 Equalizer APO 的 VSTPlugins 目录。".to_string(),
            detail_en: "Download or manually select LaptopVBass.dll to install into VSTPlugins.".to_string(),
            action: Some(HealthAction::InstallOrLocateDll),
        });
    } else if !dll_info.valid_vst2 {
        issues.push(HealthIssue {
            level: HealthLevel::Red,
            code: "dll_invalid".to_string(),
            title_zh: "LaptopVBass.dll 校验未通过".to_string(),
            title_en: "LaptopVBass.dll failed VST2 probe".to_string(),
            detail_zh: dll_info
                .error
                .clone()
                .unwrap_or_else(|| "无法作为有效 64 位 VST2 插件加载。".to_string()),
            detail_en: dll_info
                .error
                .clone()
                .unwrap_or_else(|| "Unable to load as a valid 64-bit VST2 plugin.".to_string()),
            action: Some(HealthAction::InstallOrLocateDll),
        });
    } else if !dll_acl_ok {
        issues.push(HealthIssue {
            level: HealthLevel::Red,
            code: "dll_acl_missing".to_string(),
            title_zh: "插件缺少 LOCAL SERVICE 读取权限".to_string(),
            title_en: "Missing LOCAL SERVICE permission on DLL".to_string(),
            detail_zh: "Windows 音频服务无法加载该 DLL，点击修复即可一键授权并重启音频服务。".to_string(),
            detail_en: "Audiosrv cannot load the DLL until LOCAL SERVICE is granted RX permission.".to_string(),
            action: Some(HealthAction::RepairDllPermissions),
        });
    }

    if !audiosrv_running {
        issues.push(HealthIssue {
            level: HealthLevel::Red,
            code: "audiosrv_stopped".to_string(),
            title_zh: "Windows 音频服务未运行".to_string(),
            title_en: "Windows Audio service is stopped".to_string(),
            detail_zh: "Audiosrv 服务已停止，请重新启动以恢复声音与音效处理。".to_string(),
            detail_en: "Audiosrv is stopped. Restart it to restore audio playback and APO processing.".to_string(),
            action: Some(HealthAction::RestartAudiosrv),
        });
    }

    if apo_dir.is_some() && !config_include_ok {
        issues.push(HealthIssue {
            level: HealthLevel::Red,
            code: "config_include_missing".to_string(),
            title_zh: "config.txt 尚未接入托管配置".to_string(),
            title_en: "config.txt does not include managed config".to_string(),
            detail_zh: "缺少 Include: LaptopVBass_managed.txt，当前调音参数不会生效。".to_string(),
            detail_en: "Include: LaptopVBass_managed.txt is missing so tuning changes will not apply.".to_string(),
            action: Some(HealthAction::InjectManagedInclude),
        });
    }

    // Target built-in speaker mount check (detects Windows Update APO wipe).
    let target_builtins: Vec<&AudioDeviceInfo> = if state.auto_lock_builtin_speaker {
        devices.iter().filter(|d| d.is_builtin_speaker).collect()
    } else if !state.selected_device_selectors.is_empty() {
        devices
            .iter()
            .filter(|d| {
                d.is_builtin_speaker
                    && state
                        .selected_device_selectors
                        .iter()
                        .any(|sel| selector_matches_device(sel, d))
            })
            .collect()
    } else {
        devices.iter().filter(|d| d.is_builtin_speaker).collect()
    };

    let lost_mount_devices: Vec<&AudioDeviceInfo> = target_builtins
        .iter()
        .copied()
        .filter(|d| !d.apo_installed)
        .collect();
    if devices.is_empty() {
        issues.push(HealthIssue {
            level: HealthLevel::Orange,
            code: "no_output_devices".to_string(),
            title_zh: "未检测到可用音频输出设备".to_string(),
            title_en: "No active audio output devices detected".to_string(),
            detail_zh: "请确认扬声器已启用且 Windows 音频服务正常，然后点击刷新。".to_string(),
            detail_en: "Ensure speakers are enabled and Windows Audio is running, then refresh.".to_string(),
            action: Some(HealthAction::OpenSoundSettings),
        });
    } else if !lost_mount_devices.is_empty() {
        let names = lost_mount_devices
            .iter()
            .map(|d| d.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        issues.push(HealthIssue {
            level: HealthLevel::Red,
            code: "apo_mount_lost".to_string(),
            title_zh: "内置扬声器已失去 Equalizer APO 挂载".to_string(),
            title_en: "Built-in speaker lost Equalizer APO mount".to_string(),
            detail_zh: format!("受影响设备：{names}（常见于 Windows 更新或驱动升级后）。"),
            detail_en: format!("Affected device(s): {names} (often after Windows or driver updates)."),
            action: Some(HealthAction::RepairApoMount),
        });
    }

    let default_device_is_headphone_or_ext = devices
        .iter()
        .find(|d| d.is_default)
        .map(|d| !d.is_builtin_speaker)
        .unwrap_or(false);

    if !conflicts.is_empty() {
        let (detail_zh, detail_en) = if conflicts.len() == 1 {
            (conflicts[0].detail_zh.clone(), conflicts[0].detail_en.clone())
        } else {
            let names = conflicts
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            (
                format!("检测到串联或冲突项：{names}。请在 Equalizer APO 配置器或系统声音设置中关闭额外音效。"),
                format!("Detected active conflicts: {names}. Disable extra enhancements in Equalizer APO or Windows Sound settings."),
            )
        };
        issues.push(HealthIssue {
            level: HealthLevel::Orange,
            code: "audio_conflict".to_string(),
            title_zh: "检测到可能冲突的系统音效".to_string(),
            title_en: "Potential conflicting audio enhancement detected".to_string(),
            detail_zh,
            detail_en,
            action: Some(HealthAction::OpenSoundSettings),
        });
    }

    if default_device_is_headphone_or_ext {
        issues.push(HealthIssue {
            level: HealthLevel::Orange,
            code: "external_device_bypass".to_string(),
            title_zh: "当前默认输出为耳机/外接设备（已自动旁路）".to_string(),
            title_en: "Default output is headphone/external (auto-bypassed)".to_string(),
            detail_zh: "虚拟低音仅针对笔记本内置扬声器生效，不会干扰耳机或蓝牙音箱。".to_string(),
            detail_en: "Enhancement targets built-in speakers only and leaves headphones/Bluetooth untouched.".to_string(),
            action: Some(HealthAction::OpenSoundSettings),
        });
    }

    if !state.calibrated {
        issues.push(HealthIssue {
            level: HealthLevel::Orange,
            code: "not_calibrated".to_string(),
            title_zh: "尚未完成扬声器低频听感校准".to_string(),
            title_en: "Speaker low-frequency calibration not completed".to_string(),
            detail_zh: "完成 30 秒正弦扫频校准可自动匹配您笔记本扬声器的真实下潜边界。".to_string(),
            detail_en: "Run the quick sine sweep to match your laptop speaker's physical roll-off.".to_string(),
            action: Some(HealthAction::OpenCalibration),
        });
    }

    let level = issues
        .iter()
        .map(|i| i.level)
        .max()
        .unwrap_or(HealthLevel::Green);

    let has_red = level == HealthLevel::Red;
    let active_on_builtin_speaker = !has_red
        && !default_device_is_headphone_or_ext
        && target_builtins.iter().any(|d| d.apo_installed);

    let (summary_zh, summary_en) = match level {
        HealthLevel::Green => (
            "运行正常 · 正在增强内置扬声器".to_string(),
            "Healthy · Actively enhancing built-in speakers".to_string(),
        ),
        HealthLevel::Orange => {
            if devices.is_empty() {
                (
                    "等待设备 · 未检测到可用音频输出设备".to_string(),
                    "Waiting · No active audio output devices detected".to_string(),
                )
            } else if default_device_is_headphone_or_ext {
                (
                    "引擎就绪 · 耳机/外接设备自动旁路中".to_string(),
                    "Ready · Auto-bypassed for headphone/external output".to_string(),
                )
            } else if !conflicts.is_empty() {
                (
                    "可用但有提醒 · 检测到系统音效冲突".to_string(),
                    "Functional with warning · Conflicting audio service detected".to_string(),
                )
            } else {
                (
                    "引擎就绪 · 建议完成首次扬声器校准".to_string(),
                    "Ready · Recommended to complete speaker calibration".to_string(),
                )
            }
        }
        HealthLevel::Red => (
            "异常 · 音效当前未生效，请按提示一键修复".to_string(),
            "Action needed · Enhancement inactive, use one-click repair".to_string(),
        ),
    };

    HealthReport {
        level,
        summary_zh,
        summary_en,
        issues,
        active_on_builtin_speaker,
        default_device_is_headphone_or_ext,
        apo_install_path: apo_dir.map(|p| p.to_string_lossy().to_string()),
        dll_path: dll_path.map(|p| p.to_string_lossy().to_string()),
        dll_version: dll_info.version_string.clone(),
        dll_sha256: dll_info.sha256.clone(),
        dll_acl_ok,
        config_include_ok,
        audiosrv_running,
        conflicts: conflicts.to_vec(),
    }
}

/// Scrub `C:\Users\<name>` (any drive letter, backslash or forward slash) and user env values.
pub(crate) fn scrub_pii(input: &str) -> String {
    let mut s = input.to_string();

    if let Ok(profile) = std::env::var("USERPROFILE") {
        let p = profile.trim();
        if !p.is_empty() {
            s = replace_case_insensitive(&s, p, r"C:\Users\<USER>");
            let fwd = p.replace('\\', "/");
            s = replace_case_insensitive(&s, &fwd, "C:/Users/<USER>");
        }
    }

    s = scrub_users_segments(&s);

    // Only scrub standalone USERNAME if it isn't a common English/audio word that would corrupt the report.
    const SAFE_WORDS: &[&str] = &[
        "user", "admin", "audio", "sound", "realtek", "intel", "system", "windows", "default",
        "speaker", "speakers", "headphone", "headphones", "device", "devices", "laptop", "bass",
        "warmth", "protect", "ceiling", "cutoff", "bypass", "active", "ready", "error", "warning",
        "health", "level", "green", "orange", "red", "true", "false", "none", "mode", "tone",
        "mid", "low", "high", "pre", "post", "pro", "dev", "win", "max", "min", "box", "app",
        "apo", "dll", "vst", "gui", "eq15", "usb", "hdmi",
    ];
    if let Ok(uname) = std::env::var("USERNAME") {
        let u = uname.trim();
        let u_lower = u.to_ascii_lowercase();
        if u.len() >= 4 && !SAFE_WORDS.contains(&u_lower.as_str()) {
            s = replace_case_insensitive(&s, u, "<USER>");
        }
    }

    s
}

fn replace_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return haystack.to_string();
    }
    let h_lower = haystack.to_ascii_lowercase();
    let n_lower = needle.to_ascii_lowercase();
    // Only safe byte-index slicing when ASCII case folding didn't change lengths.
    if h_lower.len() != haystack.len() || n_lower.len() != needle.len() {
        return haystack.replace(needle, replacement);
    }
    let mut out = String::with_capacity(haystack.len());
    let mut cursor = 0;
    while let Some(pos) = h_lower[cursor..].find(&n_lower) {
        let abs = cursor + pos;
        out.push_str(&haystack[cursor..abs]);
        out.push_str(replacement);
        cursor = abs + needle.len();
    }
    out.push_str(&haystack[cursor..]);
    out
}

fn scrub_users_segments(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if i + 8 < chars.len()
            && chars[i].is_ascii_alphabetic()
            && chars[i + 1] == ':'
            && (chars[i + 2] == '\\' || chars[i + 2] == '/')
        {
            let sep = chars[i + 2];
            let seg: String = chars[i + 3..i + 8].iter().collect();
            if seg.eq_ignore_ascii_case("users") && chars.get(i + 8) == Some(&sep) {
                // Copy "C:\Users\"
                for &c in &chars[i..i + 9] {
                    out.push(c);
                }
                i += 9;
                // Skip username up to next separator/whitespace/quote/delimiter
                let start = i;
                while i < chars.len()
                    && !matches!(
                        chars[i],
                        '\\' | '/' | ' ' | '\t' | '\r' | '\n' | '"' | '\'' | ')' | ']' | '>' | ';' | ','
                    )
                {
                    i += 1;
                }
                if i > start {
                    out.push_str("<USER>");
                }
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Build an anonymized diagnostic report safe for GitHub Issues (zero PII / username paths).
pub fn build_anonymized_diagnostic_report(
    state: &AppState,
    health: &HealthReport,
    devices: &[AudioDeviceInfo],
) -> String {
    let mut lines = Vec::new();
    lines.push(format!("LaptopVBass Diagnostic Report (v{})", APP_VERSION));
    lines.push("========================================".to_string());
    lines.push(format!("Health Level: {:?}", health.level));
    lines.push(format!("Summary: {}", health.summary_en));
    lines.push(format!(
        "Active on Built-in Speaker: {}",
        health.active_on_builtin_speaker
    ));
    lines.push(format!(
        "Default Is Headphone/External: {}",
        health.default_device_is_headphone_or_ext
    ));
    lines.push(format!(
        "APO Path: {}",
        health.apo_install_path.as_deref().unwrap_or("<missing>")
    ));
    lines.push(format!(
        "DLL Path: {}",
        health.dll_path.as_deref().unwrap_or("<missing>")
    ));
    lines.push(format!(
        "DLL Version: {}",
        health.dll_version.as_deref().unwrap_or("<unknown>")
    ));
    lines.push(format!(
        "DLL SHA-256: {}",
        health.dll_sha256.as_deref().unwrap_or("<unknown>")
    ));
    lines.push(format!("DLL LOCAL SERVICE ACL OK: {}", health.dll_acl_ok));
    lines.push(format!("config.txt Include OK: {}", health.config_include_ok));
    lines.push(format!("Audiosrv Running: {}", health.audiosrv_running));
    lines.push(format!("Calibrated: {}", state.calibrated));
    lines.push(format!(
        "Auto Lock Built-in Speaker: {}",
        state.auto_lock_builtin_speaker
    ));
    lines.push(format!(
        "Topology: {:?}, VB Enabled: {}, Cutoff: {:.1} Hz, Bass: {:.1}%, Warmth: {:.1}%, IsoAdpt: {:.1}%, BoxF0: {:.1} Hz (Post: {:.1} Hz), Protect: {:.1} dBFS (Post: {:.1} dBFS), Ceiling: {:.1} dBTP",
        state.vb.topology,
        state.vb.enabled,
        state.vb.cutoff_hz,
        state.vb.bass_pct,
        state.vb.warmth_pct,
        state.vb.iso_adpt_pct,
        state.vb.box_f0_hz,
        state.vb.effective_post_box_f0(),
        state.vb.protect_db,
        state.vb.effective_post_protect(),
        state.vb.ceiling_dbtp,
    ));
    lines.push(format!(
        "Tone (dB): Bass={:.1}, Mid={:.1}, Treble={:.1}",
        state.tone.bass_db, state.tone.mid_db, state.tone.treble_db
    ));
    lines.push(format!(
        "EQ15: enabled={}, preamp={:.1} dB, flat={}",
        state.eq15.enabled,
        state.eq15.preamp_db,
        state.eq15.is_flat()
    ));

    lines.push(String::new());
    lines.push(format!("Issues ({}):", health.issues.len()));
    for issue in &health.issues {
        lines.push(format!(
            "  - [{:?}] {}: {}",
            issue.level, issue.code, issue.title_en
        ));
    }

    lines.push(String::new());
    lines.push(format!("Conflicts ({}):", health.conflicts.len()));
    for c in &health.conflicts {
        lines.push(format!("  - {} ({})", c.name, c.kind));
    }

    lines.push(String::new());
    lines.push(format!("Output Devices ({}):", devices.len()));
    for d in devices {
        lines.push(format!(
            "  - {} | builtin={} | default={} | apo_installed={} | mode={:?}",
            d.name, d.is_builtin_speaker, d.is_default, d.apo_installed, d.apo_mode
        ));
    }

    scrub_pii(&lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Eq15State, PluginTopology};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_apo_sandbox(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!("lvb_apo_test_{tag}_{nanos}"));
        fs::create_dir_all(root.join("config")).unwrap();
        fs::create_dir_all(root.join("VSTPlugins")).unwrap();
        root
    }

    fn cleanup_sandbox(dir: &Path) {
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn backup_never_overwrites_and_restore_works() {
        let sandbox = make_temp_apo_sandbox("backup");
        let cfg = config_txt_path(&sandbox);
        let original = "Preamp: -6 dB\r\nInclude: example.txt\r\nGraphicEQ: 25 0; 100 2; 16000 0\r\n";
        fs::write(&cfg, original).unwrap();

        let bak = ensure_backup(&sandbox).unwrap();
        assert_eq!(fs::read_to_string(&bak).unwrap(), original);

        // Mutate config.txt and verify ensure_backup does NOT overwrite existing backup.
        fs::write(&cfg, "Preamp: -1 dB\r\n").unwrap();
        ensure_backup(&sandbox).unwrap();
        assert_eq!(fs::read_to_string(&bak).unwrap(), original);

        // Restore original content before testing duplicate migration.
        fs::write(&cfg, original).unwrap();

        // Inject managed include and comment out duplicates.
        inject_managed_include(&sandbox, true).unwrap();
        let injected = fs::read_to_string(&cfg).unwrap();
        assert!(is_managed_included(&injected));
        assert!(injected.contains(MANAGED_BEGIN));
        assert!(injected.contains(MANAGED_END));
        assert!(injected.contains("# [LaptopVBass migrated] Preamp: -6 dB"));
        assert!(injected.contains("# [LaptopVBass migrated] GraphicEQ:"));
        assert!(injected.contains("Include: example.txt"));

        // Inject again is idempotent (no duplicate managed block).
        inject_managed_include(&sandbox, false).unwrap();
        let twice = fs::read_to_string(&cfg).unwrap();
        assert_eq!(twice.matches(MANAGED_BEGIN).count(), 1);

        // Restore restores exact original.
        restore_original_config(&sandbox).unwrap();
        assert_eq!(fs::read_to_string(&cfg).unwrap(), original);

        // Test custom Preamp: commenting ONLY when migrating an active GraphicEQ:
        let sandbox2 = make_temp_apo_sandbox("preamp_mig");
        let cfg2 = config_txt_path(&sandbox2);
        fs::write(&cfg2, "Preamp: -3.5 dB\n").unwrap();
        inject_managed_include(&sandbox2, true).unwrap();
        let kept = fs::read_to_string(&cfg2).unwrap();
        assert!(kept.contains("Preamp: -3.5 dB"));
        assert!(!kept.contains("# [LaptopVBass migrated] Preamp: -3.5 dB"));
        cleanup_sandbox(&sandbox2);

        let sandbox3 = make_temp_apo_sandbox("preamp_geq");
        let cfg3 = config_txt_path(&sandbox3);
        fs::write(&cfg3, "Preamp: -3.5 dB\nGraphicEQ: 25 0; 100 3; 16000 0\n").unwrap();
        inject_managed_include(&sandbox3, true).unwrap();
        let migrated = fs::read_to_string(&cfg3).unwrap();
        assert!(migrated.contains("# [LaptopVBass migrated] Preamp: -3.5 dB"));
        assert!(migrated.contains("# [LaptopVBass migrated] GraphicEQ:"));
        cleanup_sandbox(&sandbox3);

        cleanup_sandbox(&sandbox);
    }

    #[test]
    fn win32_acl_check_handles_real_or_sandbox_file() {
        let sandbox = make_temp_apo_sandbox("acl");
        let f = sandbox.join("dummy.dll");
        fs::write(&f, b"test").unwrap();
        // Calling on a missing file must return false.
        assert!(!check_dll_local_service_acl(&sandbox.join("nonexistent.dll")));
        // Calling on an existing sandbox file must not panic (result depends on inherited ACEs).
        let _ = check_dll_local_service_acl(&f);
        cleanup_sandbox(&sandbox);

        // Read-only sanity check against real installed LaptopVBass.dll if present.
        let live_dll = Path::new(r"C:\Program Files\EqualizerAPO\VSTPlugins\LaptopVBass.dll");
        if live_dll.exists() {
            assert!(check_dll_local_service_acl(live_dll));
        }
    }

    #[test]
    fn is_managed_included_ignores_comments() {
        assert!(!is_managed_included("# Include: LaptopVBass_managed.txt\n"));
        assert!(is_managed_included("Include: LaptopVBass_managed.txt\n"));
        assert!(is_managed_included("  include: \"LaptopVBass_managed.txt\"\r\n"));
    }

    #[test]
    fn icacls_parser_checks_rx_and_rejects_deny() {
        let ok = "LaptopVBass.dll NT AUTHORITY\\LOCAL SERVICE:(RX)\n";
        assert!(parse_icacls_local_service_rx(ok));
        let ok_sid = "LaptopVBass.dll S-1-5-19:(I)(RX)\n";
        assert!(parse_icacls_local_service_rx(ok_sid));
        let deny = "LaptopVBass.dll NT AUTHORITY\\LOCAL SERVICE:(DENY)(RX)\n";
        assert!(!parse_icacls_local_service_rx(deny));
        let missing = "LaptopVBass.dll BUILTIN\\Users:(RX)\n";
        assert!(!parse_icacls_local_service_rx(missing));
    }

    #[test]
    fn generator_handles_bypass_disable_vb_and_sandwich() {
        let mut state = AppState::default();
        let speaker = AudioDeviceInfo {
            id: "dev-1".to_string(),
            name: "Speakers (Realtek)".to_string(),
            connection_name: "Speakers".to_string(),
            guid: "{11111111-2222-3333-4444-555555555555}".to_string(),
            is_default: true,
            is_builtin_speaker: true,
            apo_installed: true,
            apo_mode: Some(crate::model::ApoInstallMode::SfxEfx),
        };
        let devs = vec![speaker];

        // 1. Calibration bypass => pure comments only.
        let bypass = generator::render_managed_config(&state, &devs, true);
        assert!(!bypass.contains("VSTPlugin:"));
        assert!(!bypass.contains("Filter:"));
        assert!(!bypass.contains("GraphicEQ:"));
        assert!(!bypass.contains("Device:"));

        // 2. Default PrePostSandwich with Tone + EQ15.
        state.tone.bass_db = 2.0;
        state.tone.treble_db = -1.5;
        state.eq15.preamp_db = -1.0;
        state.eq15.gains_db[3] = 2.5; // 100 Hz
        let cfg = generator::render_managed_config(&state, &devs, false);
        assert!(cfg.contains("Device: all\nChannel: all"));
        assert!(cfg.contains("Device: {11111111-2222-3333-4444-555555555555}"));
        assert!(cfg.contains("VSTPlugin: Library LaptopVBass.dll Mode 0.500000"));
        assert!(cfg.contains("Filter: ON LSC Fc 120 Hz Gain 2 dB Q 0.707"));
        assert!(cfg.contains("Filter: ON HSC Fc 6000 Hz Gain -1.5 dB Q 0.707"));
        assert!(!cfg.contains("Filter: ON PK Fc 1000 Hz"));
        assert!(cfg.contains("Preamp: -1 dB"));
        assert!(cfg.contains("GraphicEQ: 25 0; 40 0; 63 0; 100 2.5;"));
        assert!(cfg.contains("VSTPlugin: Library LaptopVBass.dll Mode 1.000000"));

        // 3. vb.enabled = false skips Pre-EQ (Mode 0.5) while keeping Tone, EQ15, and Post-EQ (Mode 1.0)!
        state.vb.enabled = false;
        let disabled = generator::render_managed_config(&state, &devs, false);
        assert!(!disabled.contains("Mode 0.500000"));
        assert!(disabled.contains("Filter: ON LSC Fc 120 Hz Gain 2 dB Q 0.707"));
        assert!(disabled.contains("GraphicEQ:"));
        assert!(disabled.contains("Mode 1.000000"));

        // 4. AllInOne mode uses Mode 0.000000 and no Post-EQ.
        state.vb.enabled = true;
        state.vb.topology = PluginTopology::AllInOne;
        state.tone.reset();
        state.eq15 = Eq15State::default();
        let aio = generator::render_managed_config(&state, &devs, false);
        assert!(aio.contains("Mode 0.000000"));
        assert!(!aio.contains("Mode 1.000000"));
        assert!(!aio.contains("Filter:"));
        assert!(!aio.contains("GraphicEQ:"));

        // 5. Atomic write in sandbox.
        let sandbox = make_temp_apo_sandbox("gen");
        generator::write_managed_config_atomic(&sandbox, &cfg).unwrap();
        let written = fs::read_to_string(managed_txt_path(&sandbox)).unwrap();
        assert_eq!(written, cfg);
        cleanup_sandbox(&sandbox);
    }

    #[test]
    fn generator_uses_cached_builtin_selector_when_devices_empty() {
        let mut s = AppState::default();
        s.auto_lock_builtin_speaker = true;
        s.cached_builtin_selectors = vec!["{c30ce9f6-0dcc-4c89-babe-f7db7445ca7c}".to_string()];
        let out = generator::render_managed_config(&s, &[], false);
        assert!(
            out.contains("Device: {c30ce9f6-0dcc-4c89-babe-f7db7445ca7c}"),
            "must retain cached built-in speaker lock before device enumeration completes"
        );
    }

    #[test]
    fn generator_auto_bypasses_when_only_headphones_present() {
        let state = AppState::default();
        let hp = AudioDeviceInfo {
            id: "hp-1".to_string(),
            name: "Headphones (Bluetooth)".to_string(),
            connection_name: "Headphones".to_string(),
            guid: "{aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee}".to_string(),
            is_default: true,
            is_builtin_speaker: false,
            apo_installed: false,
            apo_mode: None,
        };
        let cfg = generator::render_managed_config(&state, &[hp], false);
        assert!(!cfg.contains("VSTPlugin:"));
        assert!(cfg.contains("Auto-bypass"));
    }

    #[test]
    fn importer_parses_31band_and_analyzes_stock_vs_custom() {
        // 31-band GraphicEQ curve with boost at 100 Hz (+3) and cut at 1000 Hz (-2).
        let g31 = "GraphicEQ: 20 0; 25 0; 31.5 0; 40 0; 50 1; 63 1.5; 80 2.5; 100 3; 125 2; 160 1; 200 0; 250 0; 315 0; 400 0; 500 -0.5; 630 -1; 800 -1.5; 1000 -2; 1250 -1.5; 1600 -1; 2000 0; 2500 0; 3150 0; 4000 0; 5000 0; 6300 1; 8000 1; 10000 1.5; 12500 2; 16000 2; 20000 2";
        let eq15 = importer::parse_graphic_eq_to_15(g31).unwrap();
        assert!((eq15[3] - 3.0).abs() < 0.01); // 100 Hz
        assert!((eq15[8] + 2.0).abs() < 0.01); // 1000 Hz
        assert!((eq15[14] - 2.0).abs() < 0.01); // 16000 Hz

        // Out-of-range clamp [-15, 15].
        let extreme = importer::parse_graphic_eq_to_15("GraphicEQ: 25 -22.4; 1000 18.7; 16000 0.24").unwrap();
        assert_eq!(extreme[0], -15.0);
        assert_eq!(extreme[8], 15.0);
        assert_eq!(extreme[14], 0.0);

        // Stock default config detection.
        let stock = "Preamp: -6 dB\nInclude: example.txt\nGraphicEQ: 25 0; 40 0; 63 0; 100 0; 160 0; 250 0; 400 0; 630 0; 1000 0; 1600 0; 2500 0; 4000 0; 6300 0; 10000 0; 16000 0\n";
        let sa = importer::analyze_existing_config(stock);
        assert!(sa.is_stock_default_only);
        assert!(!sa.has_existing_vbass);
        assert!(sa.has_existing_geq);
        assert_eq!(sa.raw_geq_points, 15);

        // Existing VBass Pre+Post sandwich config migration.
        let mut vb = crate::model::VbParams::default();
        vb.cutoff_hz = 135.0;
        vb.bass_pct = 140.0;
        vb.post_box_f0_independent = true;
        vb.post_box_f0_hz = 310.0;
        let mut st = AppState::default();
        st.vb = vb;
        let rendered = generator::render_managed_config(&st, &[], false);
        let full = format!("Preamp: -2.0 dB\n{g31}\n{rendered}");
        let ca = importer::analyze_existing_config(&full);
        assert!(!ca.is_stock_default_only);
        assert!(ca.has_existing_geq);
        assert!(ca.has_existing_vbass);
        assert_eq!(ca.imported_preamp_db, Some(-2.0));
        let ivb = ca.imported_vb.unwrap();
        assert_eq!(ivb.topology, PluginTopology::PrePostSandwich);
        assert!((ivb.cutoff_hz - 135.0).abs() <= 1.0);
        assert!((ivb.bass_pct - 140.0).abs() <= 1.0);
        assert!(ivb.post_box_f0_independent);
        assert!((ivb.post_box_f0_hz - 310.0).abs() <= 1.0);

        // Quoted path with spaces in VSTPlugin: Library "..."
        let quoted = "VSTPlugin: Library \"C:\\Program Files\\EqualizerAPO\\VSTPlugins\\LaptopVBass.dll\" Mode 0.000000 Cutoff 0.500000 Bass 0.500000\n";
        let qa = importer::analyze_existing_config(quoted);
        assert!(qa.has_existing_vbass);
        let qvb = qa.imported_vb.unwrap();
        assert_eq!(qvb.topology, PluginTopology::AllInOne);
        assert!((qvb.cutoff_hz - 150.0).abs() <= 1.0);
        assert!((qvb.bass_pct - 150.0).abs() <= 1.0);
    }

    #[test]
    fn diagnostic_report_scrubs_user_paths() {
        let mut state = AppState::default();
        state.custom_apo_path = r"C:\Users\AliceSmith\AppData\Local\APO".to_string();
        let health = HealthReport {
            level: HealthLevel::Orange,
            summary_en: "Warning".to_string(),
            apo_install_path: Some(r"C:\Users\AliceSmith\EqualizerAPO".to_string()),
            dll_path: Some(r"D:\Users\Bob_99\VSTPlugins\LaptopVBass.dll".to_string()),
            ..Default::default()
        };
        let report = build_anonymized_diagnostic_report(&state, &health, &[]);
        assert!(!report.contains("AliceSmith"));
        assert!(!report.contains("Bob_99"));
        assert!(report.contains(r"C:\Users\<USER>\EqualizerAPO"));
        assert!(report.contains(r"D:\Users\<USER>\VSTPlugins\LaptopVBass.dll"));
    }

    #[test]
    fn evaluate_health_red_orange_green() {
        let mut state = AppState::default();
        let sandbox = make_temp_apo_sandbox("health");
        state.custom_apo_path = sandbox.to_string_lossy().to_string();
        let speaker = AudioDeviceInfo {
            id: "spk".to_string(),
            name: "Internal Speakers".to_string(),
            connection_name: "Speakers".to_string(),
            guid: "{12345678-1234-1234-1234-123456789abc}".to_string(),
            is_default: true,
            is_builtin_speaker: true,
            apo_installed: false,
            apo_mode: None,
        };
        let missing_dll = DllProbeInfo::default();
        let report = evaluate_health(&state, &[speaker], &missing_dll, &[]);
        assert_eq!(report.level, HealthLevel::Red);
        assert!(report.issues.iter().any(|i| i.code == "dll_missing"));
        assert!(report.issues.iter().any(|i| i.code == "apo_mount_lost"));
        assert!(report.issues.iter().any(|i| i.code == "config_include_missing"));
        assert!(!report.active_on_builtin_speaker);

        // Empty device list must NOT report a false Green.
        let empty_report = evaluate_health(&state, &[], &missing_dll, &[]);
        assert_ne!(empty_report.level, HealthLevel::Green);
        assert!(empty_report.issues.iter().any(|i| i.code == "no_output_devices"));
        cleanup_sandbox(&sandbox);
    }
}
