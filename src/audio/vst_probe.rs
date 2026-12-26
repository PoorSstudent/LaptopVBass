//! Zero-coupling VST2 DLL prober (SHA-256 + safe LoadLibraryW / VSTPluginMain inspection).

use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::Path;

#[derive(Clone, Debug, Default)]
pub struct DllProbeInfo {
    pub exists: bool,
    pub valid_vst2: bool,
    pub product_string: Option<String>,
    pub version_string: Option<String>,
    pub vendor_version: i32,
    pub sha256: Option<String>,
    pub error: Option<String>,
}

/// Compute uppercase SHA-256 hex digest of a file on disk.
pub fn compute_file_sha256(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("Failed to open file: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Failed to read file: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(hex, "{b:02X}");
    }
    Ok(hex)
}

/// Extract a semantic/version token from a VST2 product string.
/// E.g., `"LaptopVBass 0.2.2-alpha"` -> `Some("0.2.2-alpha")`, `"MyPlug v1.2.3"` -> `Some("1.2.3")`.
pub fn parse_version_from_product(product: &str) -> Option<String> {
    for token in product.split_whitespace() {
        let clean = token
            .trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | ',' | ';'))
            .trim_start_matches(['v', 'V']);
        let mut chars = clean.chars();
        if let Some(first) = chars.next() {
            if first.is_ascii_digit() && clean.contains('.') {
                return Some(clean.to_string());
            }
        }
    }
    None
}

/// Validate that `path` is a readable 64-bit Windows PE image (`MZ` + `PE\0\0` + AMD64 `0x8664`).
pub fn validate_pe_x64(path: &Path) -> Result<(), String> {
    use std::io::{Seek, SeekFrom};

    let mut file = File::open(path).map_err(|e| format!("Failed to open DLL: {e}"))?;
    let mut dos = [0u8; 64];
    file.read_exact(&mut dos)
        .map_err(|_| "File is too small to be a valid Windows DLL".to_string())?;
    if &dos[0..2] != b"MZ" {
        return Err("Invalid DLL: missing MZ header".to_string());
    }
    let e_lfanew = u32::from_le_bytes([dos[60], dos[61], dos[62], dos[63]]) as u64;
    if e_lfanew < 64 || e_lfanew > 16 * 1024 * 1024 {
        return Err("Invalid DLL: corrupt PE header offset".to_string());
    }
    file.seek(SeekFrom::Start(e_lfanew))
        .map_err(|_| "Invalid DLL: PE header offset out of range".to_string())?;
    let mut pe = [0u8; 6];
    file.read_exact(&mut pe)
        .map_err(|_| "Invalid DLL: truncated PE header".to_string())?;
    if &pe[0..4] != b"PE\0\0" {
        return Err("Invalid DLL: missing PE signature".to_string());
    }
    let machine = u16::from_le_bytes([pe[4], pe[5]]);
    if machine != 0x8664 {
        return Err(format!(
            "Unsupported DLL architecture (machine 0x{machine:04X}; expected x64 0x8664)"
        ));
    }
    Ok(())
}

/// Probe a VST2 `.dll` file without retaining it loaded in memory.
/// Always calls `effClose` (if instantiated) and `FreeLibrary`.
pub fn probe_vst2_dll(dll_path: &Path) -> DllProbeInfo {
    let mut info = DllProbeInfo::default();
    if !dll_path.is_file() {
        info.error = Some("DLL file does not exist".to_string());
        return info;
    }
    info.exists = true;

    match compute_file_sha256(dll_path) {
        Ok(hash) => info.sha256 = Some(hash),
        Err(e) => {
            info.error = Some(e);
            return info;
        }
    }

    if let Err(e) = validate_pe_x64(dll_path) {
        info.error = Some(e);
        return info;
    }

    #[cfg(windows)]
    {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            probe_vst2_dll_win32(dll_path, &mut info);
        }));
        if res.is_err() {
            info.valid_vst2 = false;
            info.error = Some("Panic while probing VST2 DLL".to_string());
        }
    }

    #[cfg(not(windows))]
    {
        info.error = Some("VST2 DLL probing is only supported on Windows".to_string());
    }

    info
}

#[cfg(windows)]
mod win32_probe {
    use super::*;
    use core::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH,
    };

    const VST_MAGIC: i32 = 0x5673_7450; // 'VstP'
    const EFF_CLOSE: i32 = 1;
    const EFF_GET_EFFECT_NAME: i32 = 45;
    const EFF_GET_PRODUCT_STRING: i32 = 48;
    const EFF_GET_VENDOR_VERSION: i32 = 49;
    const AUDIO_MASTER_VERSION: i32 = 1;

    type AudioMasterCallback = unsafe extern "C" fn(
        effect: *mut ProbeAEffect,
        opcode: i32,
        index: i32,
        value: isize,
        ptr: *mut c_void,
        opt: f32,
    ) -> isize;

    type VstPluginMainFn =
        unsafe extern "C" fn(callback: AudioMasterCallback) -> *mut ProbeAEffect;

    type DispatcherFn = unsafe extern "C" fn(
        effect: *mut ProbeAEffect,
        opcode: i32,
        index: i32,
        value: isize,
        ptr: *mut c_void,
        opt: f32,
    ) -> isize;

    type DummyProc = unsafe extern "C" fn();

    #[repr(C)]
    pub struct ProbeAEffect {
        pub magic: i32,
        pub dispatcher: Option<DispatcherFn>,
        pub process: Option<DummyProc>,
        pub set_parameter: Option<DummyProc>,
        pub get_parameter: Option<DummyProc>,
        pub num_programs: i32,
        pub num_params: i32,
        pub num_inputs: i32,
        pub num_outputs: i32,
        pub flags: i32,
        pub resvd1: isize,
        pub resvd2: isize,
        pub initial_delay: i32,
        pub real_qualities: i32,
        pub off_qualities: i32,
        pub io_ratio: f32,
        pub object: *mut c_void,
        pub user: *mut c_void,
        pub unique_id: i32,
        pub version: i32,
        pub process_replacing: Option<DummyProc>,
        pub process_double_replacing: Option<DummyProc>,
        pub future: [u8; 56],
    }

    const _: () = {
        assert!(core::mem::size_of::<ProbeAEffect>() == 192);
        assert!(core::mem::offset_of!(ProbeAEffect, dispatcher) == 8);
        assert!(core::mem::offset_of!(ProbeAEffect, version) == 116);
    };

    unsafe extern "C" fn host_callback(
        _effect: *mut ProbeAEffect,
        opcode: i32,
        _index: i32,
        _value: isize,
        _ptr: *mut c_void,
        _opt: f32,
    ) -> isize {
        if opcode == AUDIO_MASTER_VERSION {
            2400
        } else {
            0
        }
    }

    struct LibraryGuard(HMODULE);

    impl Drop for LibraryGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    FreeLibrary(self.0);
                }
            }
        }
    }

    fn read_nul_utf8(buf: &[u8]) -> String {
        let len = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        String::from_utf8_lossy(&buf[..len]).trim().to_string()
    }

    pub fn probe_vst2_dll_win32(dll_path: &Path, info: &mut DllProbeInfo) {
        let mut wide: Vec<u16> = dll_path.as_os_str().encode_wide().collect();
        wide.push(0);

        let hmod = unsafe {
            LoadLibraryExW(
                wide.as_ptr(),
                core::ptr::null_mut(),
                LOAD_WITH_ALTERED_SEARCH_PATH,
            )
        };
        if hmod.is_null() {
            let err = unsafe { windows_sys::Win32::Foundation::GetLastError() };
            info.error = Some(format!("LoadLibraryExW failed (Win32 error {err})"));
            return;
        }
        let _lib_guard = LibraryGuard(hmod);

        let proc_opt = unsafe {
            GetProcAddress(hmod, b"VSTPluginMain\0".as_ptr())
                .or_else(|| GetProcAddress(hmod, b"main\0".as_ptr()))
        };
        let Some(raw_proc) = proc_opt else {
            info.error = Some("Neither VSTPluginMain nor main export found".to_string());
            return;
        };

        let entry: VstPluginMainFn = unsafe { core::mem::transmute(raw_proc) };
        let effect = unsafe { entry(host_callback) };
        if effect.is_null() {
            info.error = Some("VSTPluginMain returned null AEffect".to_string());
            return;
        }

        let magic = unsafe { (*effect).magic };
        if magic != VST_MAGIC {
            info.error = Some(format!("Invalid VST2 magic: 0x{magic:08X}"));
            return;
        }

        let Some(dispatcher) = (unsafe { (*effect).dispatcher }) else {
            info.error = Some("VST2 dispatcher pointer is null".to_string());
            return;
        };

        info.valid_vst2 = true;

        let mut prod_buf = [0u8; 128];
        unsafe {
            dispatcher(
                effect,
                EFF_GET_PRODUCT_STRING,
                0,
                0,
                prod_buf.as_mut_ptr() as *mut c_void,
                0.0,
            );
        }
        let mut prod_str = read_nul_utf8(&prod_buf);
        if prod_str.is_empty() {
            let mut eff_buf = [0u8; 64];
            unsafe {
                dispatcher(
                    effect,
                    EFF_GET_EFFECT_NAME,
                    0,
                    0,
                    eff_buf.as_mut_ptr() as *mut c_void,
                    0.0,
                );
            }
            prod_str = read_nul_utf8(&eff_buf);
        }
        if !prod_str.is_empty() {
            info.version_string = parse_version_from_product(&prod_str);
            info.product_string = Some(prod_str);
        }

        let vendor_ver = unsafe {
            dispatcher(
                effect,
                EFF_GET_VENDOR_VERSION,
                0,
                0,
                core::ptr::null_mut(),
                0.0,
            )
        };
        if vendor_ver != 0 {
            info.vendor_version = vendor_ver as i32;
        } else {
            info.vendor_version = unsafe { (*effect).version };
        }

        // Always close VST2 instance before _lib_guard calls FreeLibrary.
        unsafe {
            dispatcher(effect, EFF_CLOSE, 0, 0, core::ptr::null_mut(), 0.0);
        }
    }
}

#[cfg(windows)]
use win32_probe::probe_vst2_dll_win32;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_version_from_product_strings() {
        assert_eq!(
            parse_version_from_product("LaptopVBass 0.2.2-alpha"),
            Some("0.2.2-alpha".to_string())
        );
        assert_eq!(
            parse_version_from_product("MyPlugin v1.2.3"),
            Some("1.2.3".to_string())
        );
        assert_eq!(parse_version_from_product("NoVersionHere"), None);
    }

    #[test]
    fn probe_missing_file_reports_non_existent() {
        let missing = std::env::temp_dir().join("laptopvbass_definitely_missing_12345.dll");
        let info = probe_vst2_dll(&missing);
        assert!(!info.exists);
        assert!(!info.valid_vst2);
        assert!(info.sha256.is_none());
        assert!(info.error.is_some());
    }

    #[cfg(windows)]
    #[test]
    fn probe_real_laptopvbass_core_dll_if_present() {
        let dll = std::env::var_os("LVB_TEST_DLL_PATH")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join("LaptopVBass-Core")
                    .join("dist")
                    .join("LaptopVBass.dll")
            });
        if !dll.is_file() {
            return;
        }
        let info = probe_vst2_dll(&dll);
        assert!(info.exists, "DLL should exist");
        assert!(info.valid_vst2, "probe error: {:?}", info.error);
        assert!(info.sha256.as_deref().is_some_and(|h| h.len() == 64));
        assert!(
            info.product_string
                .as_deref()
                .is_some_and(|p| p.contains("LaptopVBass")),
            "unexpected product_string: {:?}",
            info.product_string
        );
        assert!(
            info.version_string.is_some(),
            "expected version_string from {:?}",
            info.product_string
        );
        assert!(info.vendor_version > 0);
    }

    #[test]
    fn validate_pe_x64_rejects_corrupt_and_non_x64_files() {
        let dir = std::env::temp_dir().join("lvb_pe_test");
        let _ = std::fs::create_dir_all(&dir);
        let bad = dir.join("not_pe.dll");
        std::fs::write(&bad, b"not a dll at all, just text padding to exceed 64 bytes........................").unwrap();
        assert!(validate_pe_x64(&bad).is_err());

        let mut pe32 = vec![0u8; 128];
        pe32[0..2].copy_from_slice(b"MZ");
        pe32[60..64].copy_from_slice(&64u32.to_le_bytes());
        pe32[64..68].copy_from_slice(b"PE\0\0");
        pe32[68..70].copy_from_slice(&0x014Cu16.to_le_bytes()); // x86 32-bit
        let f32 = dir.join("x86.dll");
        std::fs::write(&f32, &pe32).unwrap();
        let err = validate_pe_x64(&f32).unwrap_err();
        assert!(err.contains("014C"), "unexpected error: {err}");

        let _ = std::fs::remove_file(&bad);
        let _ = std::fs::remove_file(&f32);
        let _ = std::fs::remove_dir(&dir);
    }
}
