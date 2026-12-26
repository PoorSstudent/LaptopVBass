use std::path::Path;

use crate::model::{ApoInstallMode, AudioDeviceInfo, ConflictItem};

#[derive(Clone, Copy)]
struct KnownConflictService {
    family: &'static str,
    service_names: &'static [&'static str],
    detail_zh: &'static str,
    detail_en: &'static str,
}

const KNOWN_CONFLICT_SERVICES: &[KnownConflictService] = &[
    KnownConflictService {
        family: "Dolby Audio",
        service_names: &["DolbyDAXAPI", "DAX3API", "DolbyService", "DolbyAtmosService"],
        detail_zh: "检测到杜比音效服务正在运行，可能与虚拟低音叠加导致失真或绕过 Equalizer APO。",
        detail_en: "Dolby Audio service is running; it may double-process bass or bypass Equalizer APO.",
    },
    KnownConflictService {
        family: "DTS Audio",
        service_names: &["DtsApo4Service", "DtsHpxService", "DtsAudioService"],
        detail_zh: "检测到 DTS 音效服务正在运行，可能改变扬声器频响或影响保护阈值。",
        detail_en: "DTS Audio service is running; it may alter speaker EQ or interfere with protection.",
    },
    KnownConflictService {
        family: "Nahimic",
        service_names: &["NahimicService", "AVoluteSS3Vad"],
        detail_zh: "检测到 Nahimic / Sonic Radar 服务正在运行，常见会导致 Equalizer APO 失效。",
        detail_en: "Nahimic service is running; this commonly prevents Equalizer APO from engaging.",
    },
    KnownConflictService {
        family: "Waves MaxxAudio",
        service_names: &["WavesSysSvc", "WavesAudioService"],
        detail_zh: "检测到 Waves MaxxAudio 服务正在运行，可能与虚拟低音重复增强造成破音。",
        detail_en: "Waves MaxxAudio service is running; it may stack processing and cause distortion.",
    },
    KnownConflictService {
        family: "ASUS Sonic Studio",
        service_names: &["SonicStudioService", "AsusAudioService"],
        detail_zh: "检测到 Sonic Studio 音效服务正在运行，建议在系统音效设置中关闭增强。",
        detail_en: "Sonic Studio audio enhancement service is running; consider disabling enhancements.",
    },
    KnownConflictService {
        family: "Sound Research / SmartAudio",
        service_names: &["SECOMNSvc", "CxUtilSvc", "FMService64"],
        detail_zh: "检测到 OEM 音效增强服务正在运行，可能影响 Equalizer APO 的挂载或动态。",
        detail_en: "OEM audio enhancement service is running; it may affect APO routing or dynamics.",
    },
];

const EQ_APO_PREMIX_CLSID_LOWER: &str = "{eacd2258-fcac-4ff4-b36d-419e924a6d79}";
const EQ_APO_POSTMIX_CLSID_LOWER: &str = "{ec1cc9ce-faed-4822-828a-82a81a6f018f}";
const ZERO_CLSID_LOWER: &str = "{00000000-0000-0000-0000-000000000000}";

/// Extract a canonical lowercase `{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}` CLSID if valid,
/// ignoring empty strings, `"!VALUE"` sentinels, zero GUID, and Equalizer APO's own CLSIDs.
pub(crate) fn extract_third_party_apo_clsid(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("!VALUE") {
        return None;
    }
    let start = trimmed.find('{')?;
    let end = trimmed[start..].find('}')? + start;
    let candidate = &trimmed[start..=end];
    if candidate.len() != 38 {
        return None;
    }
    let lower = candidate.to_ascii_lowercase();
    if lower == ZERO_CLSID_LOWER
        || lower == EQ_APO_PREMIX_CLSID_LOWER
        || lower == EQ_APO_POSTMIX_CLSID_LOWER
    {
        return None;
    }
    Some(lower)
}

/// Classify a third-party APO COM class name / DLL path into a known conflicting enhancement family.
pub(crate) fn classify_apo_brand(clsid_name: &str, dll_path: &str) -> Option<&'static str> {
    let hay = format!(
        "{} {}",
        clsid_name.to_ascii_lowercase(),
        dll_path.to_ascii_lowercase()
    );
    const RULES: &[(&str, &[&str])] = &[
        ("Dolby Audio", &["dolby", "dax3", "dax2", "daxapi", "pcee"]),
        ("DTS Audio", &["dtsapo", "dtshpx", "dtsaudio", "dts_apo", "dts "]),
        ("Nahimic", &["nahimic", "avolute", "a-volute", "sonicradar"]),
        ("Waves MaxxAudio", &["waves", "maxxaudio"]),
        ("ASUS Sonic Studio", &["sonicstudio", "asusaudio"]),
        (
            "Sound Research / SmartAudio",
            &["secomn", "soundresearch", "smartaudio", "fortemedia", "fmapo"],
        ),
        ("THX Spatial", &["thxapo", "thxspatial"]),
        ("Dirac Audio", &["dirac"]),
        ("Bang & Olufsen / Harman", &["bangolufsen", "harman"]),
        ("Creative Sound Blaster", &["soundblaster", "ctapo", "sbxapo"]),
        ("FxSound / Boom3D", &["fxsound", "dfx", "boom3d"]),
    ];
    for &(family, needles) in RULES {
        if needles.iter().any(|n| hay.contains(n)) {
            return Some(family);
        }
    }
    None
}

/// Detect independent virtual audio interceptor devices set as the active default output.
pub(crate) fn detect_virtual_interceptor_device(devices: &[AudioDeviceInfo]) -> Option<ConflictItem> {
    const VIRTUAL_NEEDLES: &[(&str, &str)] = &[
        ("fxsound", "FxSound"),
        ("dfx audio", "DFX Audio"),
        ("boom3d", "Boom3D"),
        ("voicemeeter", "Voicemeeter"),
        ("steelseries sonar", "SteelSeries Sonar"),
    ];
    for d in devices.iter().filter(|d| d.is_default) {
        let hay = format!(
            "{} {}",
            d.name.to_ascii_lowercase(),
            d.connection_name.to_ascii_lowercase()
        );
        for &(needle, label) in VIRTUAL_NEEDLES {
            if hay.contains(needle) {
                return Some(ConflictItem {
                    name: label.to_string(),
                    kind: "virtual-device".to_string(),
                    detail_zh: format!(
                        "当前系统默认输出指向虚拟声卡「{}」，可能拦截音频并导致内置扬声器链路绕过或串联。",
                        label
                    ),
                    detail_en: format!(
                        "Default output points to virtual audio device '{}', which may intercept or double-process audio.",
                        label
                    ),
                });
            }
        }
    }
    None
}

#[cfg(windows)]
fn read_reg_string(root: windows_sys::Win32::System::Registry::HKEY, subkey: &str, value_name: Option<&str>) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, KEY_READ, REG_EXPAND_SZ, REG_SZ,
    };

    let subkey_w: Vec<u16> = std::ffi::OsStr::new(subkey)
        .encode_wide()
        .chain(Some(0))
        .collect();
    let mut hkey: HKEY = std::ptr::null_mut();
    let rc = unsafe { RegOpenKeyExW(root, subkey_w.as_ptr(), 0, KEY_READ, &mut hkey) };
    if rc != ERROR_SUCCESS {
        return None;
    }

    let val_w: Option<Vec<u16>> = value_name.map(|v| {
        std::ffi::OsStr::new(v)
            .encode_wide()
            .chain(Some(0))
            .collect()
    });
    let val_ptr = val_w
        .as_ref()
        .map(|v| v.as_ptr())
        .unwrap_or(std::ptr::null());

    let mut reg_type: u32 = 0;
    let mut byte_len: u32 = 0;
    let rc_size = unsafe {
        RegQueryValueExW(
            hkey,
            val_ptr,
            std::ptr::null_mut(),
            &mut reg_type,
            std::ptr::null_mut(),
            &mut byte_len,
        )
    };
    if rc_size != ERROR_SUCCESS || (reg_type != REG_SZ && reg_type != REG_EXPAND_SZ) || byte_len < 2 {
        unsafe { RegCloseKey(hkey) };
        return None;
    }

    let mut buf: Vec<u16> = vec![0u16; (byte_len as usize + 1) / 2];
    let rc_read = unsafe {
        RegQueryValueExW(
            hkey,
            val_ptr,
            std::ptr::null_mut(),
            &mut reg_type,
            buf.as_mut_ptr() as *mut u8,
            &mut byte_len,
        )
    };
    unsafe { RegCloseKey(hkey) };
    if rc_read != ERROR_SUCCESS {
        return None;
    }
    while buf.last() == Some(&0) {
        buf.pop();
    }
    Some(String::from_utf16_lossy(&buf))
}

#[cfg(windows)]
fn inspect_endpoint_apo_chain_conflicts(guid: &str) -> Vec<ConflictItem> {
    use windows_sys::Win32::System::Registry::{HKEY_CLASSES_ROOT, HKEY_LOCAL_MACHINE};

    let Ok(norm_guid) = normalize_guid_with_braces(guid) else {
        return Vec::new();
    };

    let mut found_clsids: Vec<(String, bool)> = Vec::new(); // (clsid, is_child_apo)

    // 1. Endpoint FxProperties APO slots (,1 LFX, ,2 GFX, ,5 SFX, ,6 MFX, ,7 EFX)
    let fx_key = format!(
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render\{norm_guid}\FxProperties"
    );
    const FX_SLOTS: &[&str] = &[
        "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},1",
        "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},2",
        "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},5",
        "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},6",
        "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},7",
    ];
    for &slot in FX_SLOTS {
        if let Some(raw) = read_reg_string(HKEY_LOCAL_MACHINE, &fx_key, Some(slot)) {
            if let Some(clsid) = extract_third_party_apo_clsid(&raw) {
                found_clsids.push((clsid, false));
            }
        }
    }

    // 2. Equalizer APO Child APOs (present when "Use original APO" is enabled!)
    let child_key = format!(r"SOFTWARE\EqualizerAPO\Child APOs\{norm_guid}");
    const CHILD_SLOTS: &[&str] = &[
        "PreMixChild",
        "PostMixChild",
        "LfxChild",
        "GfxChild",
        "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},1",
        "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},2",
        "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},5",
        "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},6",
        "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},7",
    ];
    for &slot in CHILD_SLOTS {
        if let Some(raw) = read_reg_string(HKEY_LOCAL_MACHINE, &child_key, Some(slot)) {
            if let Some(clsid) = extract_third_party_apo_clsid(&raw) {
                found_clsids.push((clsid, true));
            }
        }
    }

    let mut conflicts = Vec::new();
    let mut seen_families: Vec<&'static str> = Vec::new();
    for (clsid, is_child) in found_clsids {
        let cls_key = format!(r"CLSID\{clsid}");
        let inproc_key = format!(r"CLSID\{clsid}\InprocServer32");
        let cls_name = read_reg_string(HKEY_CLASSES_ROOT, &cls_key, None).unwrap_or_default();
        let dll_path = read_reg_string(HKEY_CLASSES_ROOT, &inproc_key, None).unwrap_or_default();
        if let Some(family) = classify_apo_brand(&cls_name, &dll_path) {
            if seen_families.contains(&family) {
                continue;
            }
            seen_families.push(family);
            let (kind, detail_zh, detail_en) = if is_child {
                (
                    format!("apo-child:{clsid}"),
                    format!(
                        "检测到 {family} 正作为子级原厂 APO 串联在内置扬声器管线中。请在 Equalizer APO 配置器中取消勾选「Use original APO」。"
                    ),
                    format!(
                        "{family} is chained inside Equalizer APO's Child APOs on your speaker. Uncheck 'Use original APO' in Equalizer APO Configurator."
                    ),
                )
            } else {
                (
                    format!("apo-fx:{clsid}"),
                    format!(
                        "检测到 {family} 正直接挂载在内置扬声器 APO 槽位中，可能与虚拟低音叠加或产生失真。"
                    ),
                    format!(
                        "{family} is directly mounted in your speaker's APO slot and may double-process audio."
                    ),
                )
            };
            conflicts.push(ConflictItem {
                name: family.to_string(),
                kind,
                detail_zh,
                detail_en,
            });
        }
    }
    conflicts
}

/// Device-aware, non-admin read-only audio conflict scanner:
/// 1. Inspects target speaker endpoints' live `FxProperties` and `EqualizerAPO\Child APOs` chains
///    so actively chained third-party OEM APOs are always flagged accurately.
/// 2. Flags virtual audio interceptor devices (FxSound / Voicemeeter / Boom3D / Sonar) when set as default.
/// 3. Only flags idle background OEM Windows services (e.g. `DtsApo4Service`) when Equalizer APO has NOT
///    cleanly bypassed them on the target built-in speaker(s), eliminating false-positive orange warnings.
#[cfg(windows)]
pub fn scan_audio_conflicts_for_devices(devices: &[AudioDeviceInfo]) -> Vec<ConflictItem> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatus,
        SC_MANAGER_CONNECT, SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_STATUS,
    };

    let mut found = Vec::new();

    // 1. Check virtual audio device interceptors on default output.
    if let Some(vdev) = detect_virtual_interceptor_device(devices) {
        found.push(vdev);
    }

    // 2. Determine target speaker endpoints (built-in speakers, or fallback to default device).
    let targets: Vec<&AudioDeviceInfo> = {
        let builtins: Vec<&AudioDeviceInfo> =
            devices.iter().filter(|d| d.is_builtin_speaker).collect();
        if !builtins.is_empty() {
            builtins
        } else {
            devices.iter().filter(|d| d.is_default).collect()
        }
    };

    // Inspect live APO chains on every target speaker endpoint.
    for dev in &targets {
        if !dev.guid.is_empty() {
            for c in inspect_endpoint_apo_chain_conflicts(&dev.guid) {
                if !found.iter().any(|existing| existing.name == c.name) {
                    found.push(c);
                }
            }
        }
    }

    // If Equalizer APO IS mounted on all target speakers, any OEM service NOT present in the
    // live FxProperties / Child APOs chain above is cleanly bypassed (idle OEM background service).
    let all_targets_mounted_by_eq_apo =
        !targets.is_empty() && targets.iter().all(|d| d.apo_installed && !d.guid.is_empty());
    if all_targets_mounted_by_eq_apo {
        return found;
    }

    // 3. Fallback service scan when Equalizer APO isn't mounted on target speaker(s) yet.
    let scm = unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT) };
    if scm.is_null() {
        return found;
    }

    for entry in KNOWN_CONFLICT_SERVICES {
        if found.iter().any(|c| c.name == entry.family) {
            continue;
        }
        let mut matched_svc: Option<&str> = None;
        for &svc_name in entry.service_names {
            let name_w: Vec<u16> = std::ffi::OsStr::new(svc_name)
                .encode_wide()
                .chain(Some(0))
                .collect();
            let svc = unsafe { OpenServiceW(scm, name_w.as_ptr(), SERVICE_QUERY_STATUS) };
            if svc.is_null() {
                continue;
            }
            let mut status: SERVICE_STATUS = unsafe { std::mem::zeroed() };
            let ok = unsafe { QueryServiceStatus(svc, &mut status) };
            unsafe {
                CloseServiceHandle(svc);
            }
            if ok != 0 && status.dwCurrentState == SERVICE_RUNNING {
                matched_svc = Some(svc_name);
                break;
            }
        }

        if let Some(svc_name) = matched_svc {
            found.push(ConflictItem {
                name: entry.family.to_string(),
                kind: format!("service:{svc_name}"),
                detail_zh: entry.detail_zh.to_string(),
                detail_en: entry.detail_en.to_string(),
            });
        }
    }

    unsafe {
        CloseServiceHandle(scm);
    }
    found
}

/// Non-admin read-only check of Windows services for known conflicting audio enhancements.
#[cfg(windows)]
pub fn scan_audio_conflicts() -> Vec<ConflictItem> {
    scan_audio_conflicts_for_devices(&[])
}

#[cfg(not(windows))]
pub fn scan_audio_conflicts_for_devices(_devices: &[AudioDeviceInfo]) -> Vec<ConflictItem> {
    Vec::new()
}

#[cfg(not(windows))]
pub fn scan_audio_conflicts() -> Vec<ConflictItem> {
    Vec::new()
}

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn normalize_guid_with_braces(guid: &str) -> Result<String, String> {
    let trimmed = guid.trim().trim_matches('{').trim_matches('}');
    let valid = trimmed.len() == 36
        && trimmed
            .bytes()
            .enumerate()
            .all(|(i, b)| match i {
                8 | 13 | 18 | 23 => b == b'-',
                _ => b.is_ascii_hexdigit(),
            });
    if !valid {
        return Err(format!("Invalid device GUID format: {guid}"));
    }
    Ok(format!("{{{trimmed}}}"))
}

#[cfg(windows)]
fn run_elevated_ps_script(script: &str) -> Result<(), String> {
    use std::fs;
    use std::os::windows::ffi::OsStrExt;
    use std::time::{SystemTime, UNIX_EPOCH};
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let base = format!("lvb_elevated_{}_{}", std::process::id(), stamp);
    let script_path = std::env::temp_dir().join(format!("{base}.ps1"));
    let err_path = std::env::temp_dir().join(format!("{base}.err.txt"));
    let err_q = ps_quote(&err_path.to_string_lossy());

    // Wrap script so real PowerShell exception messages are captured to err_path.
    let wrapped = format!(
        "$ErrorActionPreference = 'Stop'\r\n\
         try {{\r\n\
         {script}\r\n\
         }} catch {{\r\n\
             ($_ | Out-String) | Set-Content -LiteralPath {err_q} -Encoding UTF8\r\n\
             exit 1\r\n\
         }}\r\n"
    );

    // UTF-8 BOM guarantees Windows PowerShell 5.1 decodes Unicode paths cleanly.
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(wrapped.as_bytes());
    fs::write(&script_path, bytes).map_err(|e| format!("Failed to write helper script: {e}"))?;

    let verb_w: Vec<u16> = std::ffi::OsStr::new("runas")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let exe_w: Vec<u16> = std::ffi::OsStr::new("powershell.exe")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let params = format!(
        "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \"{}\"",
        script_path.display()
    );
    let params_w: Vec<u16> = std::ffi::OsStr::new(&params)
        .encode_wide()
        .chain(Some(0))
        .collect();

    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.fMask = SEE_MASK_NOCLOSEPROCESS;
    sei.lpVerb = verb_w.as_ptr();
    sei.lpFile = exe_w.as_ptr();
    sei.lpParameters = params_w.as_ptr();
    sei.nShow = SW_HIDE;

    let launched = unsafe { ShellExecuteExW(&mut sei) };
    if launched == 0 {
        let _ = fs::remove_file(&script_path);
        let _ = fs::remove_file(&err_path);
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() == Some(ERROR_CANCELLED as i32) {
            return Err("UAC elevation cancelled by user / 用户已取消管理员授权".to_string());
        }
        return Err(format!("Failed to launch elevated helper: {err}"));
    }

    let mut timed_out = false;
    let result = if !sei.hProcess.is_null() {
        let wait = unsafe { WaitForSingleObject(sei.hProcess, 60_000) };
        let mut exit_code: u32 = 1;
        let out = if wait == WAIT_OBJECT_0 {
            let got = unsafe { GetExitCodeProcess(sei.hProcess, &mut exit_code) };
            if got != 0 && exit_code == 0 {
                Ok(())
            } else {
                let detail = fs::read_to_string(&err_path)
                    .ok()
                    .map(|s| s.trim_start_matches('\u{feff}').trim().to_string())
                    .filter(|s| !s.is_empty());
                if let Some(msg) = detail {
                    Err(super::scrub_pii(&format!(
                        "Elevated task failed (code {exit_code}): {msg}"
                    )))
                } else {
                    Err(format!("Elevated task exited with code {exit_code}"))
                }
            }
        } else if wait == WAIT_TIMEOUT {
            timed_out = true;
            Err("Elevated task timed out after 60s / 管理员任务超时".to_string())
        } else {
            Err("Failed while waiting for elevated task".to_string())
        };
        unsafe {
            CloseHandle(sei.hProcess);
        }
        out
    } else {
        Ok(())
    };

    // Only delete helper files once the elevated process is no longer running.
    if !timed_out {
        let _ = fs::remove_file(&script_path);
        let _ = fs::remove_file(&err_path);
    }
    result
}

#[cfg(not(windows))]
fn run_elevated_ps_script(_script: &str) -> Result<(), String> {
    Err("Windows-only elevated operation".to_string())
}

/// Remove any explicit DENY ACE for `LOCAL SERVICE`, grant `LOCAL SERVICE:(RX)` & `Users:(RX)`
/// on `LaptopVBass.dll` (using locale-independent well-known SIDs), and restart `Audiosrv`.
pub fn repair_dll_permissions_and_restart(
    dll_path: &Path,
    managed_cfg: &Path,
) -> Result<String, String> {
    if !dll_path.exists() {
        return Err(format!("DLL not found: {}", dll_path.display()));
    }
    let dll_q = ps_quote(&dll_path.to_string_lossy());
    let cfg_q = ps_quote(&managed_cfg.to_string_lossy());
    let script = format!(
        "& icacls {dll_q} /remove:d '*S-1-5-19' /Q 2>$null | Out-Null\r\n\
         & icacls {dll_q} /grant '*S-1-5-19:(RX)' /grant '*S-1-5-32-545:(RX)' /Q | Out-Null\r\n\
         if ($LASTEXITCODE -ne 0) {{ throw \"icacls failed on DLL with code $LASTEXITCODE\" }}\r\n\
         if (Test-Path -LiteralPath {cfg_q}) {{\r\n\
             & icacls {cfg_q} /grant '*S-1-5-19:(R)' /grant '*S-1-5-32-545:(M)' /Q | Out-Null\r\n\
         }}\r\n\
         Restart-Service -Name 'Audiosrv' -Force\r\n\
         $svc = Get-Service -Name 'Audiosrv'\r\n\
         if ($svc.Status -ne 'Running') {{ throw 'Audiosrv did not return to Running state.' }}\r\n\
         exit 0\r\n"
    );
    run_elevated_ps_script(&script)?;
    Ok("DLL permissions repaired and Audiosrv restarted / 权限已修复并重启音频服务".to_string())
}

/// Copy a user-supplied `LaptopVBass.dll` into `<apo_dir>\VSTPlugins\LaptopVBass.dll`
/// using safe `.old.<ts>` rename (immune to `audiodg.exe` sharing violations),
/// grant `LOCAL SERVICE:(RX)` & `Users:(RX)`, and safely restart `Audiosrv`.
pub fn install_manual_dll(src_dll: &Path, apo_dir: &Path) -> Result<String, String> {
    if !src_dll.exists() {
        return Err(format!("Source DLL not found: {}", src_dll.display()));
    }
    let dest_dir = apo_dir.join("VSTPlugins");
    let dest_dll = super::vst_dll_path(apo_dir);
    let src_q = ps_quote(&src_dll.to_string_lossy());
    let dir_q = ps_quote(&dest_dir.to_string_lossy());
    let dst_q = ps_quote(&dest_dll.to_string_lossy());

    let script = format!(
        "New-Item -ItemType Directory -Force -Path {dir_q} | Out-Null\r\n\
         $stamp = Get-Date -Format 'yyyyMMddHHmmss'\r\n\
         try {{\r\n\
             if ((Get-Service -Name 'Audiosrv').Status -eq 'Running') {{\r\n\
                 Stop-Service -Name 'Audiosrv' -Force\r\n\
             }}\r\n\
             for ($w = 0; $w -lt 25; $w++) {{\r\n\
                 if (-not (Get-Process -Name 'audiodg' -ErrorAction SilentlyContinue)) {{ break }}\r\n\
                 Start-Sleep -Milliseconds 200\r\n\
             }}\r\n\
             Get-ChildItem -LiteralPath {dir_q} -Filter 'LaptopVBass.dll.old.*' -ErrorAction SilentlyContinue | ForEach-Object {{\r\n\
                 Remove-Item -LiteralPath $_.FullName -Force -ErrorAction SilentlyContinue\r\n\
             }}\r\n\
             if (Test-Path -LiteralPath {dst_q}) {{\r\n\
                 $oldName = \"LaptopVBass.dll.old.$stamp\"\r\n\
                 Rename-Item -LiteralPath {dst_q} -NewName $oldName -Force\r\n\
             }}\r\n\
             Copy-Item -LiteralPath {src_q} -Destination {dst_q} -Force\r\n\
             & icacls {dst_q} /remove:d '*S-1-5-19' /Q 2>$null | Out-Null\r\n\
             & icacls {dst_q} /grant '*S-1-5-19:(RX)' /grant '*S-1-5-32-545:(RX)' /Q | Out-Null\r\n\
             if ($LASTEXITCODE -ne 0) {{ throw \"icacls failed on installed DLL with code $LASTEXITCODE\" }}\r\n\
         }} finally {{\r\n\
             Start-Service -Name 'Audiosrv'\r\n\
         }}\r\n\
         exit 0\r\n"
    );
    run_elevated_ps_script(&script)?;
    Ok("LaptopVBass.dll installed, ACL granted, and Audiosrv restarted / 插件已安装并授权".to_string())
}

/// Switch Equalizer APO mount mode (`SfxEfx` or `LfxGfx`) on the target render endpoint
/// using both real Equalizer APO 1.4.2 CLSIDs (`PreMix` & `PostMix`) and the `Child APOs` v2 schema,
/// without orphaning `,6` (`MFX`), then restart `Audiosrv`.
pub fn switch_apo_mode_and_restart(
    device_guid: &str,
    mode: ApoInstallMode,
    apo_dir: &Path,
) -> Result<String, String> {
    let guid = normalize_guid_with_braces(device_guid)?;
    let fx_key = format!(
        "HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\MMDevices\\Audio\\Render\\{guid}\\FxProperties"
    );
    let child_key = format!("HKLM:\\SOFTWARE\\EqualizerAPO\\Child APOs\\{guid}");
    let premix_clsid = "{EACD2258-FCAC-4FF4-B36D-419E924A6D79}";
    let postmix_clsid = "{EC1CC9CE-FAED-4822-828A-82A81A6F018F}";
    let disable_sysfx = "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},5";
    let is_sfx = matches!(mode, ApoInstallMode::SfxEfx);
    let mode_label = if is_sfx { "SFX/EFX (MFX)" } else { "LFX/GFX" };

    let cfg_dir = apo_dir.join("config");
    let backup_path = cfg_dir.join(format!(
        "fx_backup_{}.reg",
        guid.trim_matches(|c| c == '{' || c == '}')
    ));
    let raw_reg_key = format!(
        "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\MMDevices\\Audio\\Render\\{guid}\\FxProperties"
    );
    let device_selector = apo_dir.join("DeviceSelector.exe");

    let script = format!(
        "$fx = {fx_q}\r\n\
         $child = {child_q}\r\n\
         $preClsid = {pre_q}\r\n\
         $postClsid = {post_q}\r\n\
         $isSfx = {is_sfx}\r\n\
         if (-not (Test-Path -LiteralPath $fx)) {{ throw 'Audio endpoint FxProperties key not found.' }}\r\n\
         if (-not (Test-Path -LiteralPath {cfg_dir_q})) {{ New-Item -ItemType Directory -Force -Path {cfg_dir_q} | Out-Null }}\r\n\
         if (-not (Test-Path -LiteralPath {bak_q})) {{\r\n\
             & reg.exe export {raw_q} {bak_q} /y | Out-Null\r\n\
         }}\r\n\
         if (-not (Test-Path -LiteralPath $child)) {{ New-Item -Path $child -Force | Out-Null }}\r\n\
         $slots = @(\r\n\
             '{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},1',\r\n\
             '{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},2',\r\n\
             '{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},5',\r\n\
             '{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},6',\r\n\
             '{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},7'\r\n\
         )\r\n\
         $fxProps = Get-ItemProperty -LiteralPath $fx -ErrorAction SilentlyContinue\r\n\
         $childProps = Get-ItemProperty -LiteralPath $child -ErrorAction SilentlyContinue\r\n\
         foreach ($v in $slots) {{\r\n\
             $existingChild = $childProps.$v\r\n\
             if ($null -eq $existingChild) {{\r\n\
                 $cur = $fxProps.$v\r\n\
                 if ($null -ne $cur -and $cur -ne $preClsid -and $cur -ne $postClsid) {{\r\n\
                     New-ItemProperty -LiteralPath $child -Name $v -Value ([string]$cur) -PropertyType String -Force | Out-Null\r\n\
                 }} else {{\r\n\
                     New-ItemProperty -LiteralPath $child -Name $v -Value '!VALUE' -PropertyType String -Force | Out-Null\r\n\
                 }}\r\n\
             }}\r\n\
         }}\r\n\
         if ($null -eq $childProps.PreMixChild) {{ New-ItemProperty -LiteralPath $child -Name 'PreMixChild' -Value '' -PropertyType String -Force | Out-Null }}\r\n\
         if ($null -eq $childProps.PostMixChild) {{ New-ItemProperty -LiteralPath $child -Name 'PostMixChild' -Value '' -PropertyType String -Force | Out-Null }}\r\n\
         if ($null -eq $childProps.AllowSilentBufferModification) {{ New-ItemProperty -LiteralPath $child -Name 'AllowSilentBufferModification' -Value 'false' -PropertyType String -Force | Out-Null }}\r\n\
         New-ItemProperty -LiteralPath $child -Name 'Version' -Value 2 -PropertyType DWord -Force | Out-Null\r\n\
         try {{\r\n\
             if ($isSfx) {{\r\n\
                 $hasEfxMode = $null -ne $fxProps.'{{d3993a3f-99c2-4402-b5ec-a92a0367664b}},7'\r\n\
                 New-ItemProperty -LiteralPath $fx -Name '{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},5' -Value $preClsid -PropertyType String -Force | Out-Null\r\n\
                 if ($hasEfxMode) {{\r\n\
                     New-ItemProperty -LiteralPath $fx -Name '{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},7' -Value $postClsid -PropertyType String -Force | Out-Null\r\n\
                     Remove-ItemProperty -LiteralPath $fx -Name '{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},6' -ErrorAction SilentlyContinue\r\n\
                 }} else {{\r\n\
                     New-ItemProperty -LiteralPath $fx -Name '{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},6' -Value $postClsid -PropertyType String -Force | Out-Null\r\n\
                     Remove-ItemProperty -LiteralPath $fx -Name '{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},7' -ErrorAction SilentlyContinue\r\n\
                 }}\r\n\
                 Remove-ItemProperty -LiteralPath $fx -Name '{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},1' -ErrorAction SilentlyContinue\r\n\
                 Remove-ItemProperty -LiteralPath $fx -Name '{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},2' -ErrorAction SilentlyContinue\r\n\
             }} else {{\r\n\
                 New-ItemProperty -LiteralPath $fx -Name '{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},1' -Value $preClsid -PropertyType String -Force | Out-Null\r\n\
                 New-ItemProperty -LiteralPath $fx -Name '{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},2' -Value $postClsid -PropertyType String -Force | Out-Null\r\n\
                 Remove-ItemProperty -LiteralPath $fx -Name '{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},5' -ErrorAction SilentlyContinue\r\n\
                 Remove-ItemProperty -LiteralPath $fx -Name '{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},6' -ErrorAction SilentlyContinue\r\n\
                 Remove-ItemProperty -LiteralPath $fx -Name '{{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}},7' -ErrorAction SilentlyContinue\r\n\
             }}\r\n\
             New-ItemProperty -LiteralPath $fx -Name {dis_q} -Value 0 -PropertyType DWord -Force | Out-Null\r\n\
         }} catch {{\r\n\
             throw \"Registry write denied ($($_.Exception.Message)). Please open {ds_hint} to switch APO mode.\"\r\n\
         }}\r\n\
         Restart-Service -Name 'Audiosrv' -Force\r\n\
         exit 0\r\n",
        fx_q = ps_quote(&fx_key),
        child_q = ps_quote(&child_key),
        pre_q = ps_quote(premix_clsid),
        post_q = ps_quote(postmix_clsid),
        is_sfx = if is_sfx { "$true" } else { "$false" },
        cfg_dir_q = ps_quote(&cfg_dir.to_string_lossy()),
        bak_q = ps_quote(&backup_path.to_string_lossy()),
        raw_q = ps_quote(&raw_reg_key),
        dis_q = ps_quote(disable_sysfx),
        ds_hint = device_selector.file_name().and_then(|s| s.to_str()).unwrap_or("DeviceSelector.exe"),
    );

    run_elevated_ps_script(&script)?;
    Ok(format!(
        "Switched Equalizer APO mode to {mode_label} and restarted Audiosrv / 已切换为 {mode_label} 并重启音频服务"
    ))
}

/// Restart Windows Audio service (`Audiosrv`) with UAC elevation.
pub fn restart_audiosrv_elevated() -> Result<String, String> {
    let script = "$ErrorActionPreference = 'Stop'\r\nRestart-Service -Name 'Audiosrv' -Force\r\nexit 0\r\n";
    run_elevated_ps_script(script)?;
    Ok("Windows Audio service restarted / Windows 音频服务已重启".to_string())
}

/// Open Windows Sound Settings (`ms-settings:sound`).
#[cfg(windows)]
pub fn open_windows_sound_settings() {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb: Vec<u16> = std::ffi::OsStr::new("open").encode_wide().chain(Some(0)).collect();
    let target: Vec<u16> = std::ffi::OsStr::new("ms-settings:sound")
        .encode_wide()
        .chain(Some(0))
        .collect();
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(not(windows))]
pub fn open_windows_sound_settings() {}

/// Open a folder in Windows Explorer.
#[cfg(windows)]
pub fn open_folder_in_explorer(dir: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb: Vec<u16> = std::ffi::OsStr::new("open").encode_wide().chain(Some(0)).collect();
    let target: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(not(windows))]
pub fn open_folder_in_explorer(_dir: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn third_party_clsid_filter_skips_eq_apo_and_sentinels() {
        assert_eq!(extract_third_party_apo_clsid(""), None);
        assert_eq!(extract_third_party_apo_clsid("!VALUE"), None);
        assert_eq!(
            extract_third_party_apo_clsid("{00000000-0000-0000-0000-000000000000}"),
            None
        );
        assert_eq!(
            extract_third_party_apo_clsid("{EACD2258-FCAC-4FF4-B36D-419E924A6D79}"),
            None
        );
        assert_eq!(
            extract_third_party_apo_clsid("{EC1CC9CE-FAED-4822-828A-82A81A6F018F}"),
            None
        );
        assert_eq!(
            extract_third_party_apo_clsid("{11112222-3333-4444-5555-666677778888}"),
            Some("{11112222-3333-4444-5555-666677778888}".to_string())
        );
    }

    #[test]
    fn brand_classifier_detects_oem_apos_without_false_flagging_stock() {
        assert_eq!(
            classify_apo_brand("DTS Audio Processing Object", r"C:\Windows\System32\DtsApo4.dll"),
            Some("DTS Audio")
        );
        assert_eq!(
            classify_apo_brand("Dolby DAX3 APO", r"C:\Windows\System32\DAX3API.dll"),
            Some("Dolby Audio")
        );
        assert_eq!(
            classify_apo_brand("A-Volute Nahimic APO", r"C:\Windows\System32\NahimicAPONS3.dll"),
            Some("Nahimic")
        );
        assert_eq!(
            classify_apo_brand("Microsoft Audio System Effects", r"C:\Windows\System32\WMALFXGFXDSP.dll"),
            None
        );
    }

    #[test]
    fn detects_virtual_interceptor_default_device() {
        let devs = vec![AudioDeviceInfo {
            id: "dev1".to_string(),
            name: "FxSound Speakers".to_string(),
            connection_name: "FxSound Audio Enhancer".to_string(),
            guid: "{aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee}".to_string(),
            is_default: true,
            is_builtin_speaker: false,
            apo_installed: false,
            apo_mode: None,
        }];
        let c = detect_virtual_interceptor_device(&devs).expect("should detect FxSound");
        assert_eq!(c.name, "FxSound");
        assert_eq!(c.kind, "virtual-device");
    }
}
