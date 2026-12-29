use crate::win::state::SharedState;
use serde::Deserialize;
use std::ffi::c_void;
use std::sync::Arc;
use windows::core::{w, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts, INTERNET_DEFAULT_HTTPS_PORT,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE,
    WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPO_URL: &str = "https://github.com/InSp3ct0or/WARDOGS-Revive";
pub const REPO_RELEASES_URL: &str = "https://github.com/InSp3ct0or/WARDOGS-Revive/releases/latest";
pub const DIRECT_EXE_URL: &str =
    "https://github.com/InSp3ct0or/WARDOGS-Revive/releases/latest/download/WARDOGS-Revive.exe";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedbackKind {
    Idea,
    Feedback,
    Bug,
}

pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push('+'),
            other => {
                use std::fmt::Write;
                let _ = write!(&mut out, "%{other:02X}");
            }
        }
    }
    out
}

pub fn build_feedback_url(kind: FeedbackKind, title: &str, body: &str) -> String {
    let t = url_encode(title.trim());
    let b = url_encode(body.trim());
    match kind {
        FeedbackKind::Idea => format!(
            "{REPO_URL}/discussions/new?category=ideas&title={t}&body={b}"
        ),
        FeedbackKind::Feedback => format!(
            "{REPO_URL}/discussions/new?category=general&title={t}&body={b}"
        ),
        FeedbackKind::Bug => format!(
            "{REPO_URL}/issues/new?labels=bug&title={t}&body={b}"
        ),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub tag: String,
    pub html_url: String,
    pub download_url: String,
    pub summary_lines: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateCheckState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(UpdateInfo),
    Failed(String),
}

struct WinHttpHandle(*mut c_void);

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: Option<String>,
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

fn parse_semver(raw: &str) -> Option<(u32, u32, u32)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next().unwrap_or(trimmed);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
}

pub fn extract_release_summary(body: &str, max_lines: usize) -> Vec<String> {
    let mut out = Vec::new();
    for raw_line in body.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("## what's changed")
            || lower.starts_with("# ")
            || lower.starts_with("## ")
            || lower.starts_with("**full changelog**")
            || lower.starts_with("full changelog")
        {
            continue;
        }
        let cleaned = line
            .trim_start_matches(['-', '*', '•', ' '])
            .replace("**", "")
            .replace('`', "");
        let cleaned = cleaned.trim();
        if cleaned.is_empty() {
            continue;
        }
        let truncated: String = if cleaned.chars().count() > 110 {
            let mut s: String = cleaned.chars().take(107).collect();
            s.push_str("...");
            s
        } else {
            cleaned.to_string()
        };
        out.push(truncated);
        if out.len() >= max_lines {
            break;
        }
    }
    out
}

pub fn fetch_latest_release_against(current_version: &str) -> Result<Option<UpdateInfo>, String> {
    let session = unsafe {
        WinHttpOpen(
            w!("WARDOGS-Revive"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    };
    if session.is_null() {
        return Err("WinHttpOpen failed".to_string());
    }
    let session = WinHttpHandle(session);

    unsafe {
        let _ = WinHttpSetTimeouts(session.0, 4000, 4000, 4000, 5000);
    }

    let connect = unsafe {
        WinHttpConnect(
            session.0,
            w!("api.github.com"),
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        )
    };
    if connect.is_null() {
        return Err("WinHttpConnect failed".to_string());
    }
    let connect = WinHttpHandle(connect);

    let request = unsafe {
        WinHttpOpenRequest(
            connect.0,
            w!("GET"),
            w!("/repos/InSp3ct0or/WARDOGS-Revive/releases/latest"),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    };
    if request.is_null() {
        return Err("WinHttpOpenRequest failed".to_string());
    }
    let request = WinHttpHandle(request);

    let extra_headers: Vec<u16> =
        "Accept: application/vnd.github+json\r\nUser-Agent: WARDOGS-Revive\r\n"
            .encode_utf16()
            .collect();
    unsafe {
        let _ = WinHttpAddRequestHeaders(
            request.0,
            &extra_headers,
            WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
        );
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)
            .map_err(|e| format!("WinHttpSendRequest: {e}"))?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .map_err(|e| format!("WinHttpReceiveResponse: {e}"))?;
    }

    let mut status_code: u32 = 0;
    let mut status_size = std::mem::size_of::<u32>() as u32;
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status_code as *mut u32 as *mut c_void),
            &mut status_size,
            std::ptr::null_mut(),
        )
        .map_err(|e| format!("WinHttpQueryHeaders: {e}"))?;
    }

    if status_code == 404 {
        return Ok(None);
    }
    if status_code != 200 {
        return Err(format!("GitHub API HTTP {status_code}"));
    }

    const MAX_BODY_BYTES: usize = 128 * 1024;
    let mut body = Vec::with_capacity(4096);
    loop {
        let mut avail: u32 = 0;
        unsafe {
            WinHttpQueryDataAvailable(request.0, &mut avail)
                .map_err(|e| format!("WinHttpQueryDataAvailable: {e}"))?;
        }
        if avail == 0 {
            break;
        }
        let to_read = (avail as usize).min(MAX_BODY_BYTES.saturating_sub(body.len()));
        if to_read == 0 {
            break;
        }
        let mut chunk = vec![0u8; to_read];
        let mut read: u32 = 0;
        unsafe {
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr() as *mut c_void,
                to_read as u32,
                &mut read,
            )
            .map_err(|e| format!("WinHttpReadData: {e}"))?;
        }
        if read == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..read as usize]);
    }

    let release: GithubRelease =
        serde_json::from_slice(&body).map_err(|e| format!("JSON parse error: {e}"))?;

    if !is_newer_version(current_version, &release.tag_name) {
        return Ok(None);
    }

    let download_url = release
        .assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
        .map(|a| a.browser_download_url.clone())
        .unwrap_or_else(|| DIRECT_EXE_URL.to_string());

    let html_url = release
        .html_url
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| REPO_RELEASES_URL.to_string());

    let summary_lines = extract_release_summary(release.body.as_deref().unwrap_or(""), 4);

    Ok(Some(UpdateInfo {
        tag: release.tag_name,
        html_url,
        download_url,
        summary_lines,
    }))
}

pub fn spawn_update_check(shared: Arc<SharedState>, manual: bool) {
    if let Ok(mut g) = shared.inner.lock() {
        if matches!(g.update_state, UpdateCheckState::Checking) {
            return;
        }
        g.update_state = UpdateCheckState::Checking;
        if let Some(ctx) = &g.egui_ctx {
            ctx.request_repaint();
        }
    }

    let _ = std::thread::Builder::new()
        .name("wardogs-updater".to_string())
        .spawn(move || match fetch_latest_release_against(CURRENT_VERSION) {
            Ok(Some(info)) => {
                if let Ok(mut g) = shared.inner.lock() {
                    if manual && g.config.dismissed_update_tag.as_deref() == Some(&info.tag) {
                        g.config.dismissed_update_tag = None;
                    }
                    g.push_log(format!("Доступна новая версия WARDOGS-Revive: {}", info.tag));
                    g.update_state = UpdateCheckState::Available(info);
                    if let Some(ctx) = &g.egui_ctx {
                        ctx.request_repaint();
                    }
                }
            }
            Ok(None) => {
                if let Ok(mut g) = shared.inner.lock() {
                    if manual {
                        g.push_log(format!(
                            "Установлена актуальная версия (v{CURRENT_VERSION})."
                        ));
                    }
                    g.update_state = UpdateCheckState::UpToDate;
                    if let Some(ctx) = &g.egui_ctx {
                        ctx.request_repaint();
                    }
                }
            }
            Err(e) => {
                if let Ok(mut g) = shared.inner.lock() {
                    if manual {
                        g.push_log(format!("Не удалось проверить обновления: {e}"));
                    }
                    g.update_state = UpdateCheckState::Failed(e);
                    if let Some(ctx) = &g.egui_ctx {
                        ctx.request_repaint();
                    }
                }
            }
        });
}

pub fn open_url_in_browser(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    let wide: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_comparison() {
        assert!(is_newer_version("0.2.0", "v0.3.0"));
        assert!(is_newer_version("0.3.0", "v0.3.1"));
        assert!(is_newer_version("0.3.0", "1.0.0"));
        assert!(!is_newer_version("0.3.0", "v0.3.0"));
        assert!(!is_newer_version("0.3.0", "v0.2.9"));
        assert!(!is_newer_version("0.3.0", "invalid"));
    }

    #[test]
    fn test_extract_release_summary() {
        let body = "## What's Changed\n- Saved custom preset support\n* Subtle highlight for frequently toggled options\n- In-app GitHub update notifier\n**Full Changelog**: https://github.com/InSp3ct0or/WARDOGS-Revive/compare/v0.2.0...v0.3.0";
        let lines = extract_release_summary(body, 4);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "Saved custom preset support");
        assert_eq!(lines[1], "Subtle highlight for frequently toggled options");
        assert_eq!(lines[2], "In-app GitHub update notifier");
    }

    #[test]
    fn test_feedback_url_encoding() {
        let u_idea = build_feedback_url(FeedbackKind::Idea, "Новая идея", "Добавить звук!");
        assert!(u_idea.starts_with("https://github.com/InSp3ct0or/WARDOGS-Revive/discussions/new?category=ideas&title="));
        assert!(u_idea.contains("body="));

        let u_bug = build_feedback_url(FeedbackKind::Bug, "Crash test", "Line 1\nLine 2");
        assert!(u_bug.starts_with("https://github.com/InSp3ct0or/WARDOGS-Revive/issues/new?labels=bug&title=Crash+test"));
        assert!(u_bug.contains("%0A"));
    }
}
