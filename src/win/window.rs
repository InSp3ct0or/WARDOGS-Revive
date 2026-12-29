use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, FlashWindowEx, GetClassNameW, GetForegroundWindow,
    GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindow, IsWindowVisible, SetForegroundWindow, ShowWindow, ShowWindowAsync,
    SwitchToThisWindow, FLASHWINFO, FLASHW_TIMERNOFG, FLASHW_TRAY, SW_HIDE,
    SW_RESTORE, SW_SHOWNORMAL,
};

struct SearchParams<'a> {
    title_contains_lower: String,
    class_filter: &'a str,
    found: Option<HWND>,
}

unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let params = &mut *(lparam.0 as *mut SearchParams<'_>);

    if !IsWindowVisible(hwnd).as_bool() {
        return true.into();
    }

    let title = get_window_title(hwnd);
    if title.is_empty() {
        return true.into();
    }

    if !title.to_lowercase().contains(&params.title_contains_lower) {
        return true.into();
    }

    if !params.class_filter.is_empty() {
        let class_name = get_window_class(hwnd);
        if !class_name.eq_ignore_ascii_case(params.class_filter) {
            return true.into();
        }
    }

    params.found = Some(hwnd);
    false.into()
}

/// Finds the game window via EnumWindows without calling OpenProcess on the game process.
pub fn find_game_window(title_contains: &str, class_filter: &str) -> Option<HWND> {
    let mut params = SearchParams {
        title_contains_lower: title_contains.to_lowercase(),
        class_filter,
        found: None,
    };
    unsafe {
        let _ = EnumWindows(
            Some(enum_windows_proc),
            LPARAM(&mut params as *mut SearchParams<'_> as isize),
        );
    }
    params.found
}

struct OwnWindowSearch {
    pid: u32,
    title: &'static str,
    found: Option<HWND>,
}

unsafe extern "system" fn enum_own_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let params = &mut *(lparam.0 as *mut OwnWindowSearch);
    let mut win_pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut win_pid));
    if win_pid == params.pid {
        let title = get_window_title(hwnd);
        if title == params.title {
            params.found = Some(hwnd);
            return false.into();
        }
    }
    true.into()
}

pub fn find_own_window_by_title(title: &'static str) -> Option<HWND> {
    let mut params = OwnWindowSearch {
        pid: unsafe { GetCurrentProcessId() },
        title,
        found: None,
    };
    unsafe {
        let _ = EnumWindows(
            Some(enum_own_window_proc),
            LPARAM(&mut params as *mut OwnWindowSearch as isize),
        );
    }
    params.found
}

pub fn show_and_focus_gui(hwnd: HWND) {
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return;
        }
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindowAsync(hwnd, SW_SHOWNORMAL);
        }
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
    }
}

pub fn hide_gui(hwnd: HWND) {
    unsafe {
        if IsWindow(Some(hwnd)).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_HIDE);
        }
    }
}

pub fn is_valid(hwnd: HWND) -> bool {
    unsafe { IsWindow(Some(hwnd)).as_bool() }
}

pub fn is_foreground(hwnd: HWND) -> bool {
    unsafe { GetForegroundWindow() == hwnd }
}

pub fn is_minimized(hwnd: HWND) -> bool {
    unsafe { IsIconic(hwnd).as_bool() }
}

pub fn get_window_title(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut buf);
        if copied <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}

pub fn get_window_class(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let copied = GetClassNameW(hwnd, &mut buf);
        if copied <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}

/// Checks whether a DIFFERENT foreground window (e.g. fullscreen YouTube/movie/game)
/// covers its entire monitor, so Smart Mode can downgrade focus steal to soft notification.
pub fn is_other_window_fullscreen(game_hwnd: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() || fg == game_hwnd || !IsWindowVisible(fg).as_bool() {
            return false;
        }
        let class = get_window_class(fg);
        if class.eq_ignore_ascii_case("Progman")
            || class.eq_ignore_ascii_case("WorkerW")
            || class.eq_ignore_ascii_case("Shell_TrayWnd")
            || class.eq_ignore_ascii_case("Shell_SecondaryTrayWnd")
        {
            return false;
        }
        let mut rect = RECT::default();
        if GetWindowRect(fg, &mut rect).is_err() {
            return false;
        }
        let monitor = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        if monitor.is_invalid() {
            return false;
        }
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut mi).as_bool() {
            return false;
        }
        let mr = mi.rcMonitor;
        rect.left <= mr.left && rect.top <= mr.top && rect.right >= mr.right && rect.bottom >= mr.bottom
    }
}

/// Brings the game window to the foreground without attaching to the game's thread
/// and without synthesizing keyboard/mouse input (SendInput).
pub fn bring_to_foreground(hwnd: HWND, flash_taskbar: bool) -> bool {
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return false;
        }

        // Only restore if genuinely minimized (do not un-maximize / alter a borderless window).
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }

        // Step 1: Plain Win32 request.
        if SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd {
            return true;
        }

        // Step 2: Attach ONLY to the current foreground window's thread (e.g. browser/Telegram),
        // never to the game's thread. Detach immediately afterward.
        let fg = GetForegroundWindow();
        if !fg.is_invalid() && fg != hwnd {
            let my_tid = GetCurrentThreadId();
            let fg_tid = GetWindowThreadProcessId(fg, None);
            if fg_tid != 0 && fg_tid != my_tid {
                let attached = AttachThreadInput(my_tid, fg_tid, true).as_bool();
                let _ = BringWindowToTop(hwnd);
                let _ = SetForegroundWindow(hwnd);
                if attached {
                    let _ = AttachThreadInput(my_tid, fg_tid, false);
                }
                if GetForegroundWindow() == hwnd {
                    return true;
                }
            }
        }

        // Step 3: Legacy fallback + taskbar flash.
        SwitchToThisWindow(hwnd, true);
        let ok = GetForegroundWindow() == hwnd;
        if !ok && flash_taskbar {
            flash_window(hwnd);
        }
        ok
    }
}

pub fn flash_window(hwnd: HWND) {
    unsafe {
        let info = FLASHWINFO {
            cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
            hwnd,
            dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG,
            uCount: 5,
            dwTimeout: 0,
        };
        let _ = FlashWindowEx(&info);
    }
}
