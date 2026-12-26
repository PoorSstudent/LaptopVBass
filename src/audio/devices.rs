//! Windows Core Audio output endpoint enumerator, Equalizer APO FxProperties inspector,
//! and Windows theme / accent color reader.

use crate::model::{ApoInstallMode, AudioDeviceInfo};

const EQ_APO_PRE_MIX_CLSID: &str = "{EACD2258-FCAC-4FF4-B36D-419E924A6D79}";
const EQ_APO_POST_MIX_CLSID: &str = "{EC1CC9CE-FAED-4822-828A-82A81A6F018F}";

/// Pure classifier determining whether an endpoint represents a built-in laptop speaker,
/// optionally checking `PKEY_Device_EnumeratorName` (`HDAUDIO`, `INTELAUDIO`, `ACP`, etc.).
pub fn classify_builtin_speaker_with_enumerator(
    form_factor: Option<u32>,
    enumerator: &str,
    name: &str,
    connection_name: &str,
    friendly_name: &str,
) -> bool {
    if form_factor != Some(1) {
        return false;
    }

    let enum_up = enumerator.trim().to_ascii_uppercase();
    if !enum_up.is_empty() {
        const REJECT_ENUMS: &[&str] = &[
            "USB", "BTH", "BTHENUM", "BTHHFENUM", "SWD", "ROOT", "HID", "VID_",
        ];
        if REJECT_ENUMS.iter().any(|e| enum_up.contains(e)) {
            return false;
        }
    }

    let combined = format!("{name} {connection_name} {friendly_name}").to_lowercase();
    const REJECT_TOKENS: &[&str] = &[
        "usb",
        "bluetooth",
        "bth",
        "bt ",
        "a2dp",
        "hands-free",
        "hdmi",
        "displayport",
        "display audio",
        "thunderbolt",
        "dock",
        "nvidia high definition",
        "amd high definition",
        "headphone",
        "headset",
        "earphone",
        "earbud",
        "airpods",
        "freebuds",
        "tws",
        "virtual",
        "vb-audio",
        "vb-cable",
        "voicemeeter",
        "cable input",
        "steam streaming",
        "oculus",
        "virtual desktop",
        "nahimic mirroring",
        "sonar",
        "fxsound",
        "dfx audio",
        "boom3d",
        "elgato",
        "focusrite",
        "scarlett",
        "audient",
        "rode ",
        "shure",
        "hyperx",
        "logitech",
        "razer",
        "corsair",
        "steelseries",
        "creative",
        "sound blaster",
        "fiio",
        "topping",
        "smsl",
        "jbl",
        "bose",
        "marshall",
        "spdif",
        "s/pdif",
        "optical",
        "digital audio",
        "digital output",
        "耳机",
        "耳麦",
        "蓝牙",
        "虚拟",
        "显示器",
        "扩展坞",
        "声卡",
        "外置",
        "光纤",
        "数字音频",
        "数字输出",
    ];
    !REJECT_TOKENS.iter().any(|tok| combined.contains(tok))
}

/// Pure classifier determining whether an endpoint represents a built-in laptop speaker.
/// `form_factor == Some(1)` corresponds to `EndpointFormFactor::Speakers`.
pub fn classify_builtin_speaker(
    form_factor: Option<u32>,
    name: &str,
    connection_name: &str,
    friendly_name: &str,
) -> bool {
    classify_builtin_speaker_with_enumerator(form_factor, "", name, connection_name, friendly_name)
}

/// Safe UTF-16LE decoder for arbitrary byte slices (avoids unaligned `*const u16` casts).
pub fn decode_utf16le_lossy(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&units)
}

/// Extract trailing `{guid}` token from a Core Audio endpoint ID string.
pub fn extract_device_guid(endpoint_id: &str) -> String {
    if let (Some(open), Some(close)) = (endpoint_id.rfind('{'), endpoint_id.rfind('}')) {
        if close > open {
            return endpoint_id[open..=close].to_string();
        }
    }
    String::new()
}

/// Classify Equalizer APO registry install mode from an `FxProperties` value name.
pub fn classify_apo_mode_from_value_name(value_name: &str) -> ApoInstallMode {
    let suffix = value_name.rsplit(',').next().unwrap_or("").trim();
    match suffix {
        "1" | "2" => ApoInstallMode::LfxGfx,
        _ => ApoInstallMode::SfxEfx,
    }
}

/// Enumerate active Windows render (output) audio devices via Core Audio COM.
pub fn enumerate_output_devices() -> Vec<AudioDeviceInfo> {
    #[cfg(windows)]
    {
        win32_audio::enumerate_output_devices_win32()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Ultra-lightweight snapshot `(default_endpoint_id, active_render_count)` for hot-plug detection
/// (< 0.5 ms COM query, zero registry or DLL probing).
pub fn quick_audio_topology_signature() -> Option<(String, u32)> {
    #[cfg(windows)]
    {
        win32_audio::quick_audio_topology_signature_win32()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Detect whether Windows apps are configured to use dark mode.
pub fn detect_windows_dark_mode() -> bool {
    #[cfg(windows)]
    {
        win32_audio::read_hkcu_dword(
            r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            "AppsUseLightTheme",
        )
        .map(|v| v == 0)
        .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Read Windows DWM accent color as `(R, G, B)`.
pub fn detect_windows_accent_rgb() -> Option<(u8, u8, u8)> {
    #[cfg(windows)]
    {
        // HKCU\Software\Microsoft\Windows\DWM\AccentColor is stored as 0xAABBGGRR.
        if let Some(abgr) = win32_audio::read_hkcu_dword(
            r"Software\Microsoft\Windows\DWM",
            "AccentColor",
        ) {
            let r = (abgr & 0xFF) as u8;
            let g = ((abgr >> 8) & 0xFF) as u8;
            let b = ((abgr >> 16) & 0xFF) as u8;
            return Some((r, g, b));
        }
        // Fallback: ColorizationColor is 0xAARRGGBB.
        if let Some(argb) = win32_audio::read_hkcu_dword(
            r"Software\Microsoft\Windows\DWM",
            "ColorizationColor",
        ) {
            let r = ((argb >> 16) & 0xFF) as u8;
            let g = ((argb >> 8) & 0xFF) as u8;
            let b = (argb & 0xFF) as u8;
            return Some((r, g, b));
        }
        None
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
mod win32_audio {
    use super::*;
    use core::ffi::c_void;
    use core::ptr::{null, null_mut};
    use windows_sys::core::{GUID, HRESULT};
    use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS, S_FALSE, S_OK};
    use windows_sys::Win32::Media::Audio::{
        eConsole, eMultimedia, eRender, DEVICE_STATE_ACTIVE,
    };
    use windows_sys::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_APARTMENTTHREADED, STGM_READ,
    };
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY, REG_DWORD, REG_EXPAND_SZ, REG_MULTI_SZ,
        REG_SZ,
    };

    const RPC_E_CHANGED_MODE: HRESULT = 0x8001_0106u32 as i32;
    const VT_UI4: u16 = 19;
    const VT_LPWSTR: u16 = 31;

    const CLSID_MM_DEVICE_ENUMERATOR: GUID = GUID {
        data1: 0xBCDE_0395,
        data2: 0xE52F,
        data3: 0x467C,
        data4: [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E],
    };

    const IID_IMM_DEVICE_ENUMERATOR: GUID = GUID {
        data1: 0xA956_64D2,
        data2: 0x9614,
        data3: 0x4F35,
        data4: [0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6],
    };

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct PropertyKey {
        fmtid: GUID,
        pid: u32,
    }

    const PKEY_DEVICE_FRIENDLY_NAME: PropertyKey = PropertyKey {
        fmtid: GUID {
            data1: 0xA45C_254E,
            data2: 0xDF1C,
            data3: 0x4EFD,
            data4: [0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0],
        },
        pid: 14,
    };

    const PKEY_DEVICE_DESC: PropertyKey = PropertyKey {
        fmtid: GUID {
            data1: 0xA45C_254E,
            data2: 0xDF1C,
            data3: 0x4EFD,
            data4: [0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0],
        },
        pid: 2,
    };

    const PKEY_DEVICE_ENUMERATOR_NAME: PropertyKey = PropertyKey {
        fmtid: GUID {
            data1: 0xA45C_254E,
            data2: 0xDF1C,
            data3: 0x4EFD,
            data4: [0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0],
        },
        pid: 24,
    };

    const PKEY_DEVICE_INTERFACE_FRIENDLY_NAME: PropertyKey = PropertyKey {
        fmtid: GUID {
            data1: 0x026E_516E,
            data2: 0xB814,
            data3: 0x414B,
            data4: [0x83, 0xCD, 0x85, 0x6D, 0x6F, 0xEF, 0x48, 0x22],
        },
        pid: 2,
    };

    const PKEY_AUDIO_ENDPOINT_FORM_FACTOR: PropertyKey = PropertyKey {
        fmtid: GUID {
            data1: 0x1DA5_D803,
            data2: 0xD492,
            data3: 0x4EDD,
            data4: [0x8C, 0x23, 0xE0, 0xC0, 0xFF, 0xEE, 0x7F, 0x0E],
        },
        pid: 0,
    };

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct PropVariant {
        vt: u16,
        reserved1: u16,
        reserved2: u16,
        reserved3: u16,
        data: [u64; 2],
    }

    impl Default for PropVariant {
        fn default() -> Self {
            Self {
                vt: 0,
                reserved1: 0,
                reserved2: 0,
                reserved3: 0,
                data: [0; 2],
            }
        }
    }

    #[link(name = "ole32")]
    extern "system" {
        fn PropVariantClear(pvar: *mut PropVariant) -> HRESULT;
    }

    #[repr(C)]
    struct IUnknownVtbl {
        query_interface: usize,
        add_ref: usize,
        release: unsafe extern "system" fn(this: *mut c_void) -> u32,
    }

    #[repr(C)]
    struct IMMDeviceEnumeratorVtbl {
        base: IUnknownVtbl,
        enum_audio_endpoints: unsafe extern "system" fn(
            this: *mut c_void,
            data_flow: i32,
            state_mask: u32,
            devices: *mut *mut c_void,
        ) -> HRESULT,
        get_default_audio_endpoint: unsafe extern "system" fn(
            this: *mut c_void,
            data_flow: i32,
            role: i32,
            endpoint: *mut *mut c_void,
        ) -> HRESULT,
    }

    #[repr(C)]
    struct IMMDeviceCollectionVtbl {
        base: IUnknownVtbl,
        get_count: unsafe extern "system" fn(this: *mut c_void, count: *mut u32) -> HRESULT,
        item: unsafe extern "system" fn(
            this: *mut c_void,
            index: u32,
            device: *mut *mut c_void,
        ) -> HRESULT,
    }

    #[repr(C)]
    struct IMMDeviceVtbl {
        base: IUnknownVtbl,
        activate: usize,
        open_property_store: unsafe extern "system" fn(
            this: *mut c_void,
            stgm_access: u32,
            properties: *mut *mut c_void,
        ) -> HRESULT,
        get_id: unsafe extern "system" fn(this: *mut c_void, id: *mut *mut u16) -> HRESULT,
        get_state: unsafe extern "system" fn(this: *mut c_void, state: *mut u32) -> HRESULT,
    }

    #[repr(C)]
    struct IPropertyStoreVtbl {
        base: IUnknownVtbl,
        get_count: usize,
        get_at: usize,
        get_value: unsafe extern "system" fn(
            this: *mut c_void,
            key: *const PropertyKey,
            pv: *mut PropVariant,
        ) -> HRESULT,
    }

    struct ComPtr(*mut c_void);

    impl ComPtr {
        fn new(ptr: *mut c_void) -> Option<Self> {
            if ptr.is_null() {
                None
            } else {
                Some(Self(ptr))
            }
        }
        unsafe fn vtbl<T>(&self) -> &T {
            &**(self.0 as *const *const T)
        }
    }

    impl Drop for ComPtr {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let vtbl = &**(self.0 as *const *const IUnknownVtbl);
                    (vtbl.release)(self.0);
                }
            }
        }
    }

    struct CoInitGuard(bool);

    impl Drop for CoInitGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    struct RegKeyGuard(HKEY);

    impl Drop for RegKeyGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    RegCloseKey(self.0);
                }
            }
        }
    }

    unsafe fn pwstr_to_string(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        while *ptr.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(core::slice::from_raw_parts(ptr, len))
    }

    unsafe fn get_device_id(dev: &ComPtr) -> Option<String> {
        let mut id_ptr: *mut u16 = null_mut();
        let hr = (dev.vtbl::<IMMDeviceVtbl>().get_id)(dev.0, &mut id_ptr);
        if hr < 0 || id_ptr.is_null() {
            return None;
        }
        let s = pwstr_to_string(id_ptr);
        CoTaskMemFree(id_ptr as *const c_void);
        Some(s)
    }

    unsafe fn get_prop_string(store: &ComPtr, key: &PropertyKey) -> String {
        let mut pv = PropVariant::default();
        let hr = (store.vtbl::<IPropertyStoreVtbl>().get_value)(store.0, key, &mut pv);
        let out = if hr >= 0 && pv.vt == VT_LPWSTR {
            let ptr = pv.data[0] as *const u16;
            pwstr_to_string(ptr)
        } else {
            String::new()
        };
        PropVariantClear(&mut pv);
        out
    }

    unsafe fn get_prop_u32(store: &ComPtr, key: &PropertyKey) -> Option<u32> {
        let mut pv = PropVariant::default();
        let hr = (store.vtbl::<IPropertyStoreVtbl>().get_value)(store.0, key, &mut pv);
        let out = if hr >= 0 && pv.vt == VT_UI4 {
            Some(pv.data[0] as u32)
        } else {
            None
        };
        PropVariantClear(&mut pv);
        out
    }

    fn to_wide_nul(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(core::iter::once(0)).collect()
    }

    pub fn read_hkcu_dword(subkey: &str, value_name: &str) -> Option<u32> {
        let sub_w = to_wide_nul(subkey);
        let val_w = to_wide_nul(value_name);
        let mut key: HKEY = null_mut();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                sub_w.as_ptr(),
                0,
                KEY_READ,
                &mut key,
            )
        };
        if status != ERROR_SUCCESS {
            return None;
        }
        let _guard = RegKeyGuard(key);

        let mut data: u32 = 0;
        let mut data_len: u32 = core::mem::size_of::<u32>() as u32;
        let mut reg_type: u32 = 0;
        let status = unsafe {
            RegQueryValueExW(
                key,
                val_w.as_ptr(),
                null(),
                &mut reg_type,
                (&mut data as *mut u32).cast::<u8>(),
                &mut data_len,
            )
        };
        if status == ERROR_SUCCESS && reg_type == REG_DWORD {
            Some(data)
        } else {
            None
        }
    }

    fn detect_apo_in_registry(guid: &str) -> (bool, Option<ApoInstallMode>) {
        if guid.is_empty() {
            return (false, None);
        }
        let subkey = format!(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render\{guid}\FxProperties"
        );
        let sub_w = to_wide_nul(&subkey);
        let mut key: HKEY = null_mut();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                sub_w.as_ptr(),
                0,
                KEY_READ | KEY_WOW64_64KEY,
                &mut key,
            )
        };
        if status != ERROR_SUCCESS {
            return (false, None);
        }
        let _guard = RegKeyGuard(key);

        let pre_needle = EQ_APO_PRE_MIX_CLSID.to_ascii_uppercase();
        let post_needle = EQ_APO_POST_MIX_CLSID.to_ascii_uppercase();
        let mut index: u32 = 0;
        let mut name_buf = vec![0u16; 256];
        let mut data_buf = vec![0u8; 4096];
        let mut found_mode: Option<ApoInstallMode> = None;
        let mut resize_retries: u32 = 0;
        const MAX_RESIZE_RETRIES: u32 = 4;

        loop {
            let mut name_len = name_buf.len() as u32;
            let mut data_len = data_buf.len() as u32;
            let mut reg_type: u32 = 0;
            let st = unsafe {
                RegEnumValueW(
                    key,
                    index,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    null(),
                    &mut reg_type,
                    data_buf.as_mut_ptr(),
                    &mut data_len,
                )
            };
            if st == ERROR_MORE_DATA {
                if resize_retries < MAX_RESIZE_RETRIES {
                    resize_retries += 1;
                    if data_len as usize > data_buf.len() {
                        data_buf.resize(data_len as usize + 64, 0);
                    }
                    if name_len as usize + 1 > name_buf.len() {
                        name_buf.resize(name_len as usize + 64, 0);
                    } else if data_len as usize <= data_buf.len() {
                        name_buf.resize(name_buf.len() * 2, 0);
                    }
                    continue;
                }
                resize_retries = 0;
                index += 1;
                continue;
            }
            if st != ERROR_SUCCESS {
                break;
            }
            resize_retries = 0;
            index += 1;

            if reg_type == REG_SZ || reg_type == REG_EXPAND_SZ || reg_type == REG_MULTI_SZ {
                let slice = &data_buf[..(data_len as usize).min(data_buf.len())];
                let text = decode_utf16le_lossy(slice).to_ascii_uppercase();
                if text.contains(&pre_needle) || text.contains(&post_needle) {
                    let vname = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                    let mode = classify_apo_mode_from_value_name(&vname);
                    if mode == ApoInstallMode::SfxEfx {
                        return (true, Some(ApoInstallMode::SfxEfx));
                    }
                    found_mode = Some(mode);
                }
            }
        }

        (found_mode.is_some(), found_mode)
    }

    pub fn enumerate_output_devices_win32() -> Vec<AudioDeviceInfo> {
        let mut results = Vec::new();

        let hr_init = unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) };
        let should_uninit = hr_init == S_OK || hr_init == S_FALSE;
        if hr_init < 0 && hr_init != RPC_E_CHANGED_MODE {
            return results;
        }
        let _co_guard = CoInitGuard(should_uninit);

        let mut enum_raw: *mut c_void = null_mut();
        let hr = unsafe {
            CoCreateInstance(
                &CLSID_MM_DEVICE_ENUMERATOR,
                null_mut(),
                CLSCTX_ALL,
                &IID_IMM_DEVICE_ENUMERATOR,
                &mut enum_raw,
            )
        };
        if hr < 0 {
            return results;
        }
        let Some(enumerator) = ComPtr::new(enum_raw) else {
            return results;
        };

        let default_id = unsafe {
            let mut def_raw: *mut c_void = null_mut();
            let mut hr = (enumerator
                .vtbl::<IMMDeviceEnumeratorVtbl>()
                .get_default_audio_endpoint)(
                enumerator.0,
                eRender,
                eMultimedia,
                &mut def_raw,
            );
            if hr < 0 || def_raw.is_null() {
                def_raw = null_mut();
                hr = (enumerator
                    .vtbl::<IMMDeviceEnumeratorVtbl>()
                    .get_default_audio_endpoint)(
                    enumerator.0,
                    eRender,
                    eConsole,
                    &mut def_raw,
                );
            }
            if hr >= 0 {
                ComPtr::new(def_raw).and_then(|d| get_device_id(&d))
            } else {
                None
            }
        }
        .unwrap_or_default();

        let mut col_raw: *mut c_void = null_mut();
        let hr = unsafe {
            (enumerator
                .vtbl::<IMMDeviceEnumeratorVtbl>()
                .enum_audio_endpoints)(
                enumerator.0,
                eRender,
                DEVICE_STATE_ACTIVE,
                &mut col_raw,
            )
        };
        if hr < 0 {
            return results;
        }
        let Some(collection) = ComPtr::new(col_raw) else {
            return results;
        };

        let mut count: u32 = 0;
        let hr = unsafe {
            (collection.vtbl::<IMMDeviceCollectionVtbl>().get_count)(collection.0, &mut count)
        };
        if hr < 0 {
            return results;
        }

        for i in 0..count {
            let mut dev_raw: *mut c_void = null_mut();
            let hr = unsafe {
                (collection.vtbl::<IMMDeviceCollectionVtbl>().item)(collection.0, i, &mut dev_raw)
            };
            if hr < 0 {
                continue;
            }
            let Some(dev) = ComPtr::new(dev_raw) else {
                continue;
            };
            let Some(id) = (unsafe { get_device_id(&dev) }) else {
                continue;
            };

            let mut store_raw: *mut c_void = null_mut();
            let hr = unsafe {
                (dev.vtbl::<IMMDeviceVtbl>().open_property_store)(
                    dev.0,
                    STGM_READ as u32,
                    &mut store_raw,
                )
            };
            if hr < 0 {
                continue;
            }
            let Some(store) = ComPtr::new(store_raw) else {
                continue;
            };

            let friendly_name = unsafe { get_prop_string(&store, &PKEY_DEVICE_FRIENDLY_NAME) };
            let device_desc = unsafe { get_prop_string(&store, &PKEY_DEVICE_DESC) };
            let connection_name =
                unsafe { get_prop_string(&store, &PKEY_DEVICE_INTERFACE_FRIENDLY_NAME) };
            let enumerator_name = unsafe { get_prop_string(&store, &PKEY_DEVICE_ENUMERATOR_NAME) };
            let form_factor = unsafe { get_prop_u32(&store, &PKEY_AUDIO_ENDPOINT_FORM_FACTOR) };

            let name = if !device_desc.trim().is_empty() {
                device_desc.trim().to_string()
            } else {
                friendly_name.trim().to_string()
            };
            let conn = connection_name.trim().to_string();
            let guid = extract_device_guid(&id);
            let is_default = !default_id.is_empty() && id.eq_ignore_ascii_case(&default_id);
            let is_builtin_speaker = classify_builtin_speaker_with_enumerator(
                form_factor,
                &enumerator_name,
                &name,
                &conn,
                &friendly_name,
            );
            let (apo_installed, apo_mode) = detect_apo_in_registry(&guid);

            results.push(AudioDeviceInfo {
                id,
                name,
                connection_name: conn,
                guid,
                is_default,
                is_builtin_speaker,
                apo_installed,
                apo_mode,
            });
        }

        results.sort_by(|a, b| {
            b.is_default
                .cmp(&a.is_default)
                .then_with(|| b.is_builtin_speaker.cmp(&a.is_builtin_speaker))
                .then_with(|| a.name.cmp(&b.name))
        });

        results
    }

    pub fn quick_audio_topology_signature_win32() -> Option<(String, u32)> {
        let hr_init = unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) };
        let should_uninit = hr_init == S_OK || hr_init == S_FALSE;
        if hr_init < 0 && hr_init != RPC_E_CHANGED_MODE {
            return None;
        }
        let _co_guard = CoInitGuard(should_uninit);

        let mut enum_raw: *mut c_void = null_mut();
        let hr = unsafe {
            CoCreateInstance(
                &CLSID_MM_DEVICE_ENUMERATOR,
                null_mut(),
                CLSCTX_ALL,
                &IID_IMM_DEVICE_ENUMERATOR,
                &mut enum_raw,
            )
        };
        if hr < 0 {
            return None;
        }
        let enumerator = ComPtr::new(enum_raw)?;

        let default_id = unsafe {
            let mut def_raw: *mut c_void = null_mut();
            let mut hr = (enumerator
                .vtbl::<IMMDeviceEnumeratorVtbl>()
                .get_default_audio_endpoint)(
                enumerator.0,
                eRender,
                eMultimedia,
                &mut def_raw,
            );
            if hr < 0 || def_raw.is_null() {
                def_raw = null_mut();
                hr = (enumerator
                    .vtbl::<IMMDeviceEnumeratorVtbl>()
                    .get_default_audio_endpoint)(
                    enumerator.0,
                    eRender,
                    eConsole,
                    &mut def_raw,
                );
            }
            if hr >= 0 {
                ComPtr::new(def_raw).and_then(|d| get_device_id(&d))
            } else {
                None
            }
        }
        .unwrap_or_default();

        let mut col_raw: *mut c_void = null_mut();
        let hr = unsafe {
            (enumerator
                .vtbl::<IMMDeviceEnumeratorVtbl>()
                .enum_audio_endpoints)(
                enumerator.0,
                eRender,
                DEVICE_STATE_ACTIVE,
                &mut col_raw,
            )
        };
        let mut count: u32 = 0;
        if hr >= 0 {
            if let Some(collection) = ComPtr::new(col_raw) {
                let _ = unsafe {
                    (collection.vtbl::<IMMDeviceCollectionVtbl>().get_count)(
                        collection.0,
                        &mut count,
                    )
                };
            }
        }
        Some((default_id, count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_builtin_vs_external_devices() {
        assert!(classify_builtin_speaker(
            Some(1),
            "Speakers",
            "Realtek(R) Audio",
            "Speakers (Realtek(R) Audio)"
        ));
        assert!(classify_builtin_speaker(
            Some(1),
            "扬声器",
            "Realtek(R) Audio",
            "扬声器 (Realtek(R) Audio)"
        ));
        assert!(!classify_builtin_speaker(
            Some(3),
            "Headphones",
            "Realtek(R) Audio",
            "Headphones (Realtek(R) Audio)"
        ));
        assert!(!classify_builtin_speaker(
            Some(1),
            "Speakers",
            "AirPods Pro Bluetooth",
            "Speakers (AirPods Pro Bluetooth)"
        ));
        assert!(!classify_builtin_speaker(
            Some(1),
            "Speakers",
            "USB Audio Device",
            "Speakers (USB Audio Device)"
        ));
        assert!(!classify_builtin_speaker(
            Some(9),
            "DELL U2723QE",
            "NVIDIA High Definition Audio",
            "DELL U2723QE (NVIDIA High Definition Audio)"
        ));
        assert!(!classify_builtin_speaker(
            Some(1),
            "CABLE Input",
            "VB-Audio Virtual Cable",
            "CABLE Input (VB-Audio Virtual Cable)"
        ));
        assert!(classify_builtin_speaker_with_enumerator(
            Some(1),
            "INTELAUDIO",
            "扬声器",
            "Realtek(R) Audio",
            "扬声器 (Realtek(R) Audio)"
        ));
        assert!(!classify_builtin_speaker_with_enumerator(
            Some(1),
            "BTHENUM",
            "Speakers",
            "Audio Device",
            "Speakers"
        ));
        assert!(!classify_builtin_speaker_with_enumerator(
            Some(1),
            "USB",
            "Speakers",
            "DAC",
            "Speakers"
        ));
        assert_eq!(decode_utf16le_lossy(&[0x7B, 0x00, 0x41, 0x00, 0x7D, 0x00]), "{A}");
    }

    #[test]
    fn extracts_guid_from_endpoint_id() {
        let id = "{0.0.0.00000000}.{12345678-9abc-def0-1234-56789abcdef0}";
        assert_eq!(
            extract_device_guid(id),
            "{12345678-9abc-def0-1234-56789abcdef0}"
        );
        assert_eq!(extract_device_guid("no-guid"), "");
    }

    #[test]
    fn classifies_apo_mode_suffixes() {
        assert_eq!(
            classify_apo_mode_from_value_name("{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},1"),
            ApoInstallMode::LfxGfx
        );
        assert_eq!(
            classify_apo_mode_from_value_name("{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},2"),
            ApoInstallMode::LfxGfx
        );
        assert_eq!(
            classify_apo_mode_from_value_name("{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},5"),
            ApoInstallMode::SfxEfx
        );
        assert_eq!(
            classify_apo_mode_from_value_name("{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},6"),
            ApoInstallMode::SfxEfx
        );
    }

    #[cfg(windows)]
    #[test]
    fn enumerates_without_panicking_and_reads_theme() {
        let _devices = enumerate_output_devices();
        let _dark = detect_windows_dark_mode();
        let _accent = detect_windows_accent_rgb();
    }
}
