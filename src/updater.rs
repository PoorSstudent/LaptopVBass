//! WinHTTP dual-repo GitHub updater with SemVer comparison, Atom rate-limit fallback,
//! streaming SHA-256 verification, and UTF-8-safe detached self-update staging.

use crate::model::{UpdateChannel, APP_GITHUB_REPO, CORE_GITHUB_REPO};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::fs::File;
use std::io::Write;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
}

#[derive(Clone, Debug)]
pub struct ReleaseInfo {
    pub repo: String,
    pub tag_name: String,
    pub version: String,
    pub is_prerelease: bool,
    pub html_url: String,
    pub body: String,
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Clone, Debug)]
pub struct ComponentUpdateStatus {
    pub repo: String,
    pub current_version: String,
    pub latest: Option<ReleaseInfo>,
    pub update_available: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct DualUpdateCheckResult {
    pub app: ComponentUpdateStatus,
    pub core_dll: ComponentUpdateStatus,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

/// Compare two SemVer strings (supporting optional leading `v`, `+build` metadata, and `-prerelease`).
/// Properly orders `0.1.0-alpha < 0.1.0 < 0.2.2-alpha < 0.2.3-alpha`.
pub fn compare_semver(a: &str, b: &str) -> Ordering {
    fn parse_parts(raw: &str) -> ((u64, u64, u64), Option<Vec<&str>>) {
        let trimmed = raw.trim().trim_start_matches(['v', 'V']);
        let without_build = trimmed.split('+').next().unwrap_or(trimmed);
        let (core, pre) = match without_build.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (without_build, None),
        };
        let mut nums = core.split('.').map(|s| s.parse::<u64>().unwrap_or(0));
        let major = nums.next().unwrap_or(0);
        let minor = nums.next().unwrap_or(0);
        let patch = nums.next().unwrap_or(0);
        let pre_ids = pre
            .filter(|p| !p.is_empty())
            .map(|p| p.split('.').collect::<Vec<_>>());
        ((major, minor, patch), pre_ids)
    }

    let (va, pa) = parse_parts(a);
    let (vb, pb) = parse_parts(b);
    match va.cmp(&vb) {
        Ordering::Equal => {}
        non_eq => return non_eq,
    }

    match (pa, pb) {
        (None, None) => Ordering::Equal,
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (Some(ia), Some(ib)) => {
            for (xa, xb) in ia.iter().zip(ib.iter()) {
                if xa == xb {
                    continue;
                }
                match (xa.parse::<u64>(), xb.parse::<u64>()) {
                    (Ok(na), Ok(nb)) => return na.cmp(&nb),
                    (Ok(_), Err(_)) => return Ordering::Less,
                    (Err(_), Ok(_)) => return Ordering::Greater,
                    (Err(_), Err(_)) => return xa.cmp(xb),
                }
            }
            ia.len().cmp(&ib.len())
        }
    }
}

/// Parse a `SHA256SUMS.txt` body and return the uppercase 64-hex hash matching `filename`.
pub fn parse_sha256sums(text: &str, filename: &str) -> Option<String> {
    let target = filename.trim();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(2, char::is_whitespace);
        let Some(hash_raw) = parts.next() else {
            continue;
        };
        let Some(rest) = parts.next() else {
            continue;
        };
        let hash = hash_raw.trim();
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let entry_name = rest.trim().trim_start_matches('*').trim();
        let entry_base = entry_name.rsplit(['/', '\\']).next().unwrap_or(entry_name);
        if entry_name.eq_ignore_ascii_case(target) || entry_base.eq_ignore_ascii_case(target) {
            return Some(hash.to_ascii_uppercase());
        }
    }
    None
}

/// Resolve a possibly relative HTTP `Location` header against `base_url`.
pub fn resolve_redirect_url(base_url: &str, location: &str) -> String {
    let loc = location.trim();
    if loc.starts_with("https://") || loc.starts_with("http://") {
        return loc.to_string();
    }
    if loc.starts_with("//") {
        return format!("https:{loc}");
    }
    // Extract scheme + authority (`https://host[:port]`).
    if let Some((scheme, rest)) = base_url.split_once("://") {
        let authority = rest.split('/').next().unwrap_or(rest);
        if loc.starts_with('/') {
            return format!("{scheme}://{authority}{loc}");
        }
        let base_path = base_url.rsplit_once('/').map(|(p, _)| p).unwrap_or(base_url);
        return format!("{base_path}/{loc}");
    }
    loc.to_string()
}

fn is_prerelease_tag(tag: &str) -> bool {
    let lower = tag.to_ascii_lowercase();
    lower.contains("-alpha")
        || lower.contains("-beta")
        || lower.contains("-rc")
        || lower.contains("-pre")
        || lower.contains("-dev")
}

/// Parse GitHub's rate-limit-free `releases.atom` XML feed as a fallback when REST API returns 403.
pub fn parse_github_releases_atom(
    xml: &str,
    repo: &str,
    channel: UpdateChannel,
) -> Option<ReleaseInfo> {
    fn extract_between<'a>(src: &'a str, start: &str, end: &str) -> Option<&'a str> {
        let s = src.find(start)? + start.len();
        let e = src[s..].find(end)? + s;
        Some(&src[s..e])
    }

    fn unescape_xml(s: &str) -> String {
        s.replace("&amp;", "&")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
    }

    let mut pos = 0;
    while let Some(entry_rel) = xml[pos..].find("<entry>") {
        let entry_start = pos + entry_rel + "<entry>".len();
        let Some(entry_end_rel) = xml[entry_start..].find("</entry>") else {
            break;
        };
        let entry = &xml[entry_start..entry_start + entry_end_rel];
        pos = entry_start + entry_end_rel + "</entry>".len();

        let html_url = extract_between(entry, "href=\"", "\"")
            .map(unescape_xml)
            .unwrap_or_default();
        let tag_name = html_url
            .split("/releases/tag/")
            .nth(1)
            .map(|t| t.split(['?', '#', '/']).next().unwrap_or(t).trim())
            .filter(|t| !t.is_empty())
            .map(str::to_string);
        let Some(tag_name) = tag_name else {
            continue;
        };

        let is_pre = is_prerelease_tag(&tag_name);
        if channel == UpdateChannel::StableOnly && is_pre {
            continue;
        }

        let clean_ver = tag_name.trim_start_matches(['v', 'V']).to_string();
        let body = extract_between(entry, "<content", "</content>")
            .and_then(|c| c.split_once('>').map(|(_, rest)| rest))
            .map(unescape_xml)
            .unwrap_or_default();

        return Some(ReleaseInfo {
            repo: repo.to_string(),
            tag_name,
            version: clean_ver,
            is_prerelease: is_pre,
            html_url,
            body,
            assets: Vec::new(),
        });
    }
    None
}

/// Check both `PoorSstudent/LaptopVBass` and `PoorSstudent/LaptopVBass-Core` for updates.
pub fn check_dual_updates(
    current_app_ver: &str,
    current_dll_ver: Option<&str>,
    channel: UpdateChannel,
    proxy_override: &str,
) -> DualUpdateCheckResult {
    let app = check_single_repo(APP_GITHUB_REPO, current_app_ver, channel, proxy_override);
    let dll_cur = current_dll_ver.unwrap_or("0.0.0");
    let core_dll = check_single_repo(CORE_GITHUB_REPO, dll_cur, channel, proxy_override);
    DualUpdateCheckResult { app, core_dll }
}

fn check_single_repo(
    repo: &str,
    current_version: &str,
    channel: UpdateChannel,
    proxy_override: &str,
) -> ComponentUpdateStatus {
    let mut status = ComponentUpdateStatus {
        repo: repo.to_string(),
        current_version: current_version.to_string(),
        latest: None,
        update_available: false,
        error: None,
    };

    let list_url = format!("https://api.github.com/repos/{repo}/releases?per_page=30");
    match http_get_bytes(&list_url, true, proxy_override, 30_000) {
        Ok(bytes) => {
            if let Ok(releases) = serde_json::from_slice::<Vec<GhRelease>>(&bytes) {
                let candidate = releases.into_iter().find(|r| {
                    !r.draft
                        && match channel {
                            UpdateChannel::IncludeAlpha => true,
                            UpdateChannel::StableOnly => !r.prerelease,
                        }
                });
                if let Some(rel) = candidate {
                    apply_gh_release(&mut status, repo, current_version, rel);
                    return status;
                }
                // For StableOnly, if >30 prereleases precede latest stable, query /releases/latest.
                if channel == UpdateChannel::StableOnly {
                    let latest_url = format!("https://api.github.com/repos/{repo}/releases/latest");
                    if let Ok(b2) = http_get_bytes(&latest_url, true, proxy_override, 30_000) {
                        if let Ok(rel) = serde_json::from_slice::<GhRelease>(&b2) {
                            if !rel.draft && !rel.prerelease {
                                apply_gh_release(&mut status, repo, current_version, rel);
                                return status;
                            }
                        }
                    }
                }
                status.error = Some("暂无匹配版本 / No matching release published".to_string());
                return status;
            }
            status.error = Some("GitHub 响应格式异常 / Invalid GitHub JSON response".to_string());
            status
        }
        Err(HttpError::Status { code: 403, reset_ts }) => {
            // Shared proxy IPs frequently hit unauthenticated GitHub REST API rate limits;
            // fall back transparently to github.com's rate-limit-free releases.atom feed.
            let atom_url = format!("https://github.com/{repo}/releases.atom");
            match http_get_bytes(&atom_url, false, proxy_override, 30_000) {
                Ok(atom_bytes) => {
                    let xml = String::from_utf8_lossy(&atom_bytes);
                    if let Some(rel) = parse_github_releases_atom(&xml, repo, channel) {
                        status.update_available =
                            compare_semver(&rel.version, current_version) == Ordering::Greater;
                        status.latest = Some(rel);
                    } else {
                        status.error =
                            Some("暂无匹配版本 / No matching release published".to_string());
                    }
                }
                Err(HttpError::Status { code: 404, .. }) => {
                    status.error =
                        Some("仓库暂无已发布版本 / No releases published yet".to_string());
                }
                Err(_) => {
                    let hint = reset_ts
                        .map(|t| format!(" (reset Unix {t})"))
                        .unwrap_or_default();
                    status.error = Some(format!(
                        "GitHub API 限流且回退失败 / Rate limit reached (HTTP 403){hint}"
                    ));
                }
            }
            status
        }
        Err(HttpError::Status { code: 404, .. }) => {
            status.error = Some("仓库暂无已发布版本 / No releases published yet".to_string());
            status
        }
        Err(e) => {
            status.error = Some(e.to_display_string());
            status
        }
    }
}

fn apply_gh_release(
    status: &mut ComponentUpdateStatus,
    repo: &str,
    current_version: &str,
    rel: GhRelease,
) {
    let clean_ver = rel.tag_name.trim_start_matches(['v', 'V']).to_string();
    status.update_available = compare_semver(&clean_ver, current_version) == Ordering::Greater;
    status.latest = Some(ReleaseInfo {
        repo: repo.to_string(),
        tag_name: rel.tag_name,
        version: clean_ver,
        is_prerelease: rel.prerelease,
        html_url: rel.html_url,
        body: rel.body.unwrap_or_default(),
        assets: rel
            .assets
            .into_iter()
            .map(|a| ReleaseAsset {
                name: a.name,
                download_url: a.browser_download_url,
                size: a.size,
            })
            .collect(),
    });
}

/// Download a release asset by streaming straight to disk with incremental SHA-256 hashing.
/// Fails and deletes the temp file if `SHA256SUMS.txt` is unreachable, missing the entry, or mismatched.
pub fn download_and_verify_asset(
    asset_url: &str,
    sha256sums_url: Option<&str>,
    expected_filename: &str,
    dest_path: &Path,
    proxy_override: &str,
) -> Result<String, String> {
    if let Some(parent) = dest_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create dir: {e}"))?;
    }

    let tmp_path = dest_path.with_extension("download.tmp");
    let actual_hash = http_download_to_file(asset_url, &tmp_path, proxy_override, 120_000)
        .map_err(|e| {
            let _ = std::fs::remove_file(&tmp_path);
            e.to_display_string()
        })?;

    if let Some(sums_url) = sha256sums_url {
        match http_get_bytes(sums_url, false, proxy_override, 30_000) {
            Ok(sums_bytes) => {
                let text = String::from_utf8_lossy(&sums_bytes);
                let Some(expected_hash) = parse_sha256sums(&text, expected_filename) else {
                    let _ = std::fs::remove_file(&tmp_path);
                    return Err(format!(
                        "SHA256SUMS.txt 缺少条目 / missing checksum entry for {expected_filename}"
                    ));
                };
                if !actual_hash.eq_ignore_ascii_case(&expected_hash) {
                    let _ = std::fs::remove_file(&tmp_path);
                    return Err(format!(
                        "SHA-256 校验失败 / mismatch for {expected_filename}: expected {expected_hash}, got {actual_hash}"
                    ));
                }
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp_path);
                return Err(format!(
                    "无法获取校验文件 / Failed to fetch SHA256SUMS.txt: {}",
                    e.to_display_string()
                ));
            }
        }
    }

    if dest_path.exists() {
        let _ = std::fs::remove_file(dest_path);
    }
    std::fs::rename(&tmp_path, dest_path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_path);
        format!("Failed to finalize download: {e}")
    })?;

    Ok(actual_hash)
}

/// Spawn a detached UTF-8 Windows helper script to replace the running executable after it exits
/// and relaunch the updated binary. Never deletes `downloaded_exe` if replacement fails.
pub fn stage_exe_self_update(downloaded_exe: &Path) -> Result<String, String> {
    if !downloaded_exe.is_file() {
        return Err("Downloaded executable does not exist".to_string());
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;

        let current_exe = std::env::current_exe()
            .map_err(|e| format!("Failed to locate running executable: {e}"))?;
        let pid = std::process::id();
        let script_path = std::env::temp_dir().join(format!("laptopvbass_update_{pid}.cmd"));

        let escape_pct = |s: &str| s.replace('%', "%%");
        let src = escape_pct(&downloaded_exe.to_string_lossy());
        let dst = escape_pct(&current_exe.to_string_lossy());
        let script = format!(
            "@echo off\r\n\
             chcp 65001 >nul\r\n\
             setlocal\r\n\
             set \"PID={pid}\"\r\n\
             set \"SRC={src}\"\r\n\
             set \"DST={dst}\"\r\n\
             set \"COPIED=0\"\r\n\
             for /l %%i in (1,1,30) do (\r\n\
               tasklist /FI \"PID eq %PID%\" 2>nul | find \"%PID%\" >nul\r\n\
               if errorlevel 1 goto replace\r\n\
               timeout /t 1 /nobreak >nul\r\n\
             )\r\n\
             :replace\r\n\
             for /l %%j in (1,1,10) do (\r\n\
               copy /y \"%SRC%\" \"%DST%\" >nul 2>&1\r\n\
               if not errorlevel 1 (\r\n\
                 set \"COPIED=1\"\r\n\
                 goto launch\r\n\
               )\r\n\
               timeout /t 1 /nobreak >nul\r\n\
             )\r\n\
             :launch\r\n\
             start \"\" \"%DST%\"\r\n\
             if \"%COPIED%\"==\"1\" del /q \"%SRC%\" >nul 2>&1\r\n\
             (goto) 2>nul & del \"%~f0\"\r\n"
        );
        std::fs::write(&script_path, script.as_bytes())
            .map_err(|e| format!("Failed to write update helper script: {e}"))?;

        Command::new("cmd.exe")
            .args(["/C", &script_path.to_string_lossy()])
            .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
            .spawn()
            .map_err(|e| format!("Failed to spawn update helper: {e}"))?;

        Ok("Self-update staged; please exit to finish replacing the executable.".to_string())
    }

    #[cfg(not(windows))]
    {
        Err("Self-update staging is only supported on Windows".to_string())
    }
}

enum HttpError {
    Status { code: u32, reset_ts: Option<String> },
    Other(String),
}

impl HttpError {
    fn to_display_string(&self) -> String {
        match self {
            HttpError::Status { code: 403, reset_ts } => {
                let hint = reset_ts
                    .as_deref()
                    .map(|t| format!(" (reset Unix {t})"))
                    .unwrap_or_default();
                format!("GitHub API 限流 / Rate limit reached (HTTP 403){hint}")
            }
            HttpError::Status { code: 404, .. } => {
                "资源未找到 / Release or asset not found (HTTP 404)".to_string()
            }
            HttpError::Status { code, .. } => format!("HTTP 请求失败 / HTTP error {code}"),
            HttpError::Other(msg) => msg.clone(),
        }
    }
}

#[cfg(windows)]
fn http_get_bytes(
    url: &str,
    github_api: bool,
    proxy_override: &str,
    receive_timeout_ms: i32,
) -> Result<Vec<u8>, HttpError> {
    let mut out = Vec::new();
    win32_http::http_get_stream_winhttp(
        url,
        github_api,
        proxy_override,
        receive_timeout_ms,
        |chunk| {
            out.extend_from_slice(chunk);
            Ok(())
        },
    )?;
    Ok(out)
}

#[cfg(windows)]
fn http_download_to_file(
    url: &str,
    dest_path: &Path,
    proxy_override: &str,
    receive_timeout_ms: i32,
) -> Result<String, HttpError> {
    let mut file = File::create(dest_path)
        .map_err(|e| HttpError::Other(format!("Failed to create temp file: {e}")))?;
    let mut hasher = Sha256::new();
    win32_http::http_get_stream_winhttp(url, false, proxy_override, receive_timeout_ms, |chunk| {
        file.write_all(chunk)
            .map_err(|e| format!("Failed to write temp file: {e}"))?;
        hasher.update(chunk);
        Ok(())
    })?;
    file.flush()
        .map_err(|e| HttpError::Other(format!("Failed to flush temp file: {e}")))?;
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(hex, "{b:02X}");
    }
    Ok(hex)
}

#[cfg(not(windows))]
fn http_get_bytes(
    _url: &str,
    _github_api: bool,
    _proxy_override: &str,
    _receive_timeout_ms: i32,
) -> Result<Vec<u8>, HttpError> {
    Err(HttpError::Other("WinHTTP is only available on Windows".to_string()))
}

#[cfg(not(windows))]
fn http_download_to_file(
    _url: &str,
    _dest_path: &Path,
    _proxy_override: &str,
    _receive_timeout_ms: i32,
) -> Result<String, HttpError> {
    Err(HttpError::Other("WinHTTP is only available on Windows".to_string()))
}

#[cfg(windows)]
mod win32_http {
    use super::{resolve_redirect_url, HttpError};
    use core::ffi::c_void;
    use core::ptr::{null, null_mut};
    use windows_sys::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest,
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts, URL_COMPONENTS,
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_NAMED_PROXY, WINHTTP_FLAG_SECURE,
        WINHTTP_INTERNET_SCHEME_HTTPS, WINHTTP_OPTION_REDIRECT_POLICY,
        WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP, WINHTTP_QUERY_CUSTOM,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
    };

    const USER_AGENT: &str = "LaptopVBass-Updater/0.1";
    const MAX_REDIRECTS: usize = 8;

    struct WinHttpHandle(*mut c_void);
    impl Drop for WinHttpHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    fn to_wide_nul(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(core::iter::once(0)).collect()
    }

    fn crack_url(url: &str) -> Result<(String, u16, String, bool), HttpError> {
        let wide = to_wide_nul(url);
        let mut host = vec![0u16; 256];
        let mut path = vec![0u16; 2048];
        let mut extra = vec![0u16; 2048];
        let mut comps = URL_COMPONENTS {
            dwStructSize: core::mem::size_of::<URL_COMPONENTS>() as u32,
            lpszScheme: null_mut(),
            dwSchemeLength: 0,
            nScheme: 0,
            lpszHostName: host.as_mut_ptr(),
            dwHostNameLength: host.len() as u32,
            nPort: 0,
            lpszUserName: null_mut(),
            dwUserNameLength: 0,
            lpszPassword: null_mut(),
            dwPasswordLength: 0,
            lpszUrlPath: path.as_mut_ptr(),
            dwUrlPathLength: path.len() as u32,
            lpszExtraInfo: extra.as_mut_ptr(),
            dwExtraInfoLength: extra.len() as u32,
        };
        let ok = unsafe { WinHttpCrackUrl(wide.as_ptr(), 0, 0, &mut comps) };
        if ok == 0 {
            return Err(HttpError::Other(format!("Invalid URL: {url}")));
        }
        let host_str = String::from_utf16_lossy(&host[..comps.dwHostNameLength as usize]);
        let path_str = String::from_utf16_lossy(&path[..comps.dwUrlPathLength as usize]);
        let extra_str = String::from_utf16_lossy(&extra[..comps.dwExtraInfoLength as usize]);
        let full_path = if path_str.is_empty() {
            format!("/{extra_str}")
        } else {
            format!("{path_str}{extra_str}")
        };
        let is_https = comps.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS;
        Ok((host_str, comps.nPort, full_path, is_https))
    }

    fn query_custom_header(req: *mut c_void, header_name: &str) -> Option<String> {
        let name_w = to_wide_nul(header_name);
        let mut buf = vec![0u16; 128];
        let mut len: u32 = (buf.len() * 2) as u32;
        let ok = unsafe {
            WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_CUSTOM,
                name_w.as_ptr(),
                buf.as_mut_ptr().cast::<c_void>(),
                &mut len,
                null_mut(),
            )
        };
        if ok == 0 {
            return None;
        }
        let chars = (len as usize) / 2;
        let s = String::from_utf16_lossy(&buf[..chars])
            .trim_matches('\0')
            .trim()
            .to_string();
        if s.is_empty() { None } else { Some(s) }
    }

    pub fn http_get_stream_winhttp<F>(
        initial_url: &str,
        github_api: bool,
        proxy_override: &str,
        receive_timeout_ms: i32,
        mut on_chunk: F,
    ) -> Result<(), HttpError>
    where
        F: FnMut(&[u8]) -> Result<(), String>,
    {
        let ua_w = to_wide_nul(USER_AGENT);
        let proxy_trim = proxy_override.trim();
        let proxy_w = if proxy_trim.is_empty() {
            None
        } else {
            Some(to_wide_nul(proxy_trim))
        };

        let access_type = if proxy_w.is_some() {
            WINHTTP_ACCESS_TYPE_NAMED_PROXY
        } else {
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY
        };
        let proxy_ptr = proxy_w.as_ref().map_or(null(), |v| v.as_ptr());

        let session_raw = unsafe { WinHttpOpen(ua_w.as_ptr(), access_type, proxy_ptr, null(), 0) };
        if session_raw.is_null() {
            let err = unsafe { windows_sys::Win32::Foundation::GetLastError() };
            return Err(HttpError::Other(format!("WinHttpOpen failed (error {err})")));
        }
        let session = WinHttpHandle(session_raw);

        unsafe {
            WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, receive_timeout_ms);
            let mut redir_policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
            WinHttpSetOption(
                session.0,
                WINHTTP_OPTION_REDIRECT_POLICY,
                (&mut redir_policy as *mut u32).cast::<c_void>(),
                core::mem::size_of::<u32>() as u32,
            );
        }

        let mut current_url = initial_url.to_string();
        for _ in 0..=MAX_REDIRECTS {
            let (host, port, path, is_https) = crack_url(&current_url)?;
            if !is_https {
                return Err(HttpError::Other(format!(
                    "Refusing non-HTTPS URL: {current_url}"
                )));
            }
            let host_w = to_wide_nul(&host);
            let path_w = to_wide_nul(&path);
            let verb_w = to_wide_nul("GET");

            let conn_raw = unsafe { WinHttpConnect(session.0, host_w.as_ptr(), port, 0) };
            if conn_raw.is_null() {
                let err = unsafe { windows_sys::Win32::Foundation::GetLastError() };
                return Err(HttpError::Other(format!(
                    "WinHttpConnect failed (error {err})"
                )));
            }
            let conn = WinHttpHandle(conn_raw);

            let req_raw = unsafe {
                WinHttpOpenRequest(
                    conn.0,
                    verb_w.as_ptr(),
                    path_w.as_ptr(),
                    null(),
                    null(),
                    null(),
                    WINHTTP_FLAG_SECURE,
                )
            };
            if req_raw.is_null() {
                let err = unsafe { windows_sys::Win32::Foundation::GetLastError() };
                return Err(HttpError::Other(format!(
                    "WinHttpOpenRequest failed (error {err})"
                )));
            }
            let req = WinHttpHandle(req_raw);

            let headers = if github_api {
                "Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n"
            } else {
                "Accept: */*\r\n"
            };
            let hdr_w = to_wide_nul(headers);
            let sent = unsafe {
                WinHttpSendRequest(
                    req.0,
                    hdr_w.as_ptr(),
                    (hdr_w.len() - 1) as u32,
                    null(),
                    0,
                    0,
                    0,
                )
            };
            if sent == 0 {
                let err = unsafe { windows_sys::Win32::Foundation::GetLastError() };
                return Err(HttpError::Other(format!(
                    "WinHttpSendRequest failed (error {err})"
                )));
            }

            let recvd = unsafe { WinHttpReceiveResponse(req.0, null_mut()) };
            if recvd == 0 {
                let err = unsafe { windows_sys::Win32::Foundation::GetLastError() };
                return Err(HttpError::Other(format!(
                    "WinHttpReceiveResponse failed (error {err})"
                )));
            }

            let mut status_code: u32 = 0;
            let mut status_len: u32 = core::mem::size_of::<u32>() as u32;
            unsafe {
                WinHttpQueryHeaders(
                    req.0,
                    WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                    null(),
                    (&mut status_code as *mut u32).cast::<c_void>(),
                    &mut status_len,
                    null_mut(),
                );
            }

            if matches!(status_code, 301 | 302 | 303 | 307 | 308) {
                let mut loc_buf = vec![0u16; 2048];
                let mut loc_bytes: u32 = (loc_buf.len() * 2) as u32;
                let ok = unsafe {
                    WinHttpQueryHeaders(
                        req.0,
                        WINHTTP_QUERY_LOCATION,
                        null(),
                        loc_buf.as_mut_ptr().cast::<c_void>(),
                        &mut loc_bytes,
                        null_mut(),
                    )
                };
                if ok == 0 {
                    return Err(HttpError::Other(format!(
                        "HTTP {status_code} redirect without Location header"
                    )));
                }
                let chars = (loc_bytes as usize) / 2;
                let loc = String::from_utf16_lossy(&loc_buf[..chars])
                    .trim_matches('\0')
                    .trim()
                    .to_string();
                if loc.is_empty() {
                    return Err(HttpError::Other(format!(
                        "HTTP {status_code} redirect had empty Location"
                    )));
                }
                current_url = resolve_redirect_url(&current_url, &loc);
                continue;
            }

            if status_code == 403 {
                let reset_ts = query_custom_header(req.0, "X-RateLimit-Reset");
                return Err(HttpError::Status {
                    code: 403,
                    reset_ts,
                });
            }
            if status_code == 404 {
                return Err(HttpError::Status {
                    code: 404,
                    reset_ts: None,
                });
            }
            if !(200..300).contains(&status_code) {
                return Err(HttpError::Status {
                    code: status_code,
                    reset_ts: None,
                });
            }

            let mut buf = vec![0u8; 64 * 1024];
            loop {
                let mut avail: u32 = 0;
                let ok = unsafe { WinHttpQueryDataAvailable(req.0, &mut avail) };
                if ok == 0 {
                    let err = unsafe { windows_sys::Win32::Foundation::GetLastError() };
                    return Err(HttpError::Other(format!(
                        "WinHttpQueryDataAvailable failed (error {err})"
                    )));
                }
                if avail == 0 {
                    break;
                }
                let want = (avail as usize).min(buf.len()) as u32;
                let mut read: u32 = 0;
                let ok = unsafe {
                    WinHttpReadData(req.0, buf.as_mut_ptr().cast::<c_void>(), want, &mut read)
                };
                if ok == 0 {
                    let err = unsafe { windows_sys::Win32::Foundation::GetLastError() };
                    return Err(HttpError::Other(format!(
                        "WinHttpReadData failed (error {err})"
                    )));
                }
                if read == 0 {
                    break;
                }
                on_chunk(&buf[..read as usize]).map_err(HttpError::Other)?;
            }
            return Ok(());
        }

        Err(HttpError::Other("Too many HTTP redirects".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_ordering_matches_spec() {
        assert_eq!(compare_semver("0.1.0-alpha", "0.1.0"), Ordering::Less);
        assert_eq!(compare_semver("0.1.0", "0.2.2-alpha"), Ordering::Less);
        assert_eq!(compare_semver("0.2.2-alpha", "0.2.3-alpha"), Ordering::Less);
        assert_eq!(
            compare_semver("v0.2.2-alpha", "0.2.2-alpha"),
            Ordering::Equal
        );
        assert_eq!(
            compare_semver("0.2.2-alpha.2", "0.2.2-alpha.10"),
            Ordering::Less
        );
        assert_eq!(
            compare_semver("1.0.0+build.1", "1.0.0+build.2"),
            Ordering::Equal
        );
        assert_eq!(compare_semver("0.3.0", "0.2.9"), Ordering::Greater);
    }

    #[test]
    fn parses_sha256sums_formats() {
        let hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let text = format!("# comment\n{hash}  LaptopVBass.dll\n{hash} *LaptopVBass.exe\n");
        assert_eq!(
            parse_sha256sums(&text, "LaptopVBass.dll"),
            Some(hash.to_ascii_uppercase())
        );
        assert_eq!(
            parse_sha256sums(&text, "laptopvbass.exe"),
            Some(hash.to_ascii_uppercase())
        );
        assert_eq!(parse_sha256sums(&text, "missing.bin"), None);
    }

    #[test]
    fn parses_atom_feed_and_respects_channel() {
        let atom = r#"<feed>
            <entry>
                <link rel="alternate" type="text/html" href="https://github.com/PoorSstudent/LaptopVBass/releases/tag/v0.2.0-alpha"/>
                <title>0.2.0-alpha</title>
                <content type="html">&lt;p&gt;Alpha notes&lt;/p&gt;</content>
            </entry>
            <entry>
                <link rel="alternate" type="text/html" href="https://github.com/PoorSstudent/LaptopVBass/releases/tag/v0.1.0"/>
                <title>0.1.0</title>
                <content type="html">Stable notes</content>
            </entry>
        </feed>"#;
        let alpha = parse_github_releases_atom(atom, APP_GITHUB_REPO, UpdateChannel::IncludeAlpha)
            .expect("should parse alpha");
        assert_eq!(alpha.version, "0.2.0-alpha");
        assert!(alpha.is_prerelease);
        let stable = parse_github_releases_atom(atom, APP_GITHUB_REPO, UpdateChannel::StableOnly)
            .expect("should skip alpha and parse stable");
        assert_eq!(stable.version, "0.1.0");
        assert!(!stable.is_prerelease);
    }

    #[test]
    fn resolves_relative_redirects() {
        assert_eq!(
            resolve_redirect_url("https://github.com/a/b", "/c/d?x=1"),
            "https://github.com/c/d?x=1"
        );
        assert_eq!(
            resolve_redirect_url("https://github.com/a/b", "https://cdn.example.com/file.zip"),
            "https://cdn.example.com/file.zip"
        );
        assert_eq!(
            resolve_redirect_url("https://github.com/a/b", "//cdn.example.com/f"),
            "https://cdn.example.com/f"
        );
    }
}
