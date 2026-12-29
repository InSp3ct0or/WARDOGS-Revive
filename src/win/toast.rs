use crate::win::window;
use std::cell::RefCell;
use std::sync::mpsc::{self, Sender};
use std::sync::OnceLock;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect,
    FrameRect, InvalidateRect, SelectObject, SetBkMode, SetTextColor, StretchDIBits, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DIB_RGB_COLORS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FW_BOLD, FW_NORMAL,
    FW_SEMIBOLD, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
    VARIABLE_PITCH,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, KillTimer, LoadCursorW,
    PostMessageW, RegisterClassW, SetTimer, ShowWindow, SystemParametersInfoW, TranslateMessage,
    IDC_HAND, MSG, SPI_GETWORKAREA, SW_HIDE, SW_SHOWNOACTIVATE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    WM_APP, WM_ERASEBKGND, WM_LBUTTONUP, WM_PAINT, WM_RBUTTONUP, WM_TIMER, WNDCLASSW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const TOAST_CLASS: PCWSTR = w!("WardogsReviveToastOverlay");
const WM_TOAST_SHOW: u32 = WM_APP + 41;
const WM_TOAST_HIDE: u32 = WM_APP + 42;
const TIMER_TICK: usize = 701;

const TOAST_W: i32 = 356;
const TOAST_H: i32 = 86;
const TOAST_DURATION_MS: u32 = 4600;
const TICK_MS: u32 = 50;

#[derive(Clone, Copy)]
pub enum ToastKind {
    Revive,
    Bleedout,
    #[allow(dead_code)]
    Info,
}

struct ToastPayload {
    kind: ToastKind,
    title: String,
    subtitle: String,
    game_hwnd_raw: isize,
}

struct ToastViewState {
    kind: ToastKind,
    title: String,
    subtitle: String,
    game_hwnd_raw: isize,
    elapsed_ms: u32,
    visible: bool,
    font_kicker: HFONT,
    font_title: HFONT,
    font_sub: HFONT,
    icon_bgra: Vec<u8>,
}

thread_local! {
    static TOAST_STATE: RefCell<Option<ToastViewState>> = const { RefCell::new(None) };
}

enum ToastCmd {
    Show(ToastPayload),
    Hide,
}

static TOAST_TX: OnceLock<Sender<ToastCmd>> = OnceLock::new();

fn ensure_toast_thread() -> &'static Sender<ToastCmd> {
    TOAST_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<ToastCmd>();
        let (hwnd_tx, hwnd_rx) = mpsc::channel::<isize>();

        std::thread::Builder::new()
            .name("wardogs-toast".to_string())
            .spawn(move || unsafe {
                let hinst = GetModuleHandleW(None).unwrap_or_default();
                let cursor = LoadCursorW(None, IDC_HAND).unwrap_or_default();
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(toast_wnd_proc),
                    hInstance: hinst.into(),
                    hCursor: cursor,
                    lpszClassName: TOAST_CLASS,
                    ..Default::default()
                };
                RegisterClassW(&wc);

                let (x, y) = calc_bottom_right_pos();
                let hwnd = CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    TOAST_CLASS,
                    w!("WARDOGS Toast"),
                    WS_POPUP,
                    x,
                    y,
                    TOAST_W,
                    TOAST_H,
                    None,
                    None,
                    Some(hinst.into()),
                    None,
                )
                .unwrap_or_default();

                // Prepare 32x32 BGRA icon pre-blended onto dark #121417 background
                const ICON_32: &[u8] = include_bytes!("../../assets/icon_32x32.rgba");
                let mut bgra = vec![0u8; 32 * 32 * 4];
                for i in 0..(32 * 32) {
                    let si = i * 4;
                    let r = ICON_32[si] as f32;
                    let g = ICON_32[si + 1] as f32;
                    let b = ICON_32[si + 2] as f32;
                    let a = ICON_32[si + 3] as f32 / 255.0;
                    let rr = (r * a + 18.0 * (1.0 - a)).clamp(0.0, 255.0) as u8;
                    let gg = (g * a + 20.0 * (1.0 - a)).clamp(0.0, 255.0) as u8;
                    let bb = (b * a + 23.0 * (1.0 - a)).clamp(0.0, 255.0) as u8;
                    bgra[si] = bb;
                    bgra[si + 1] = gg;
                    bgra[si + 2] = rr;
                    bgra[si + 3] = 255;
                }

                let font_kicker = make_font(-12, FW_SEMIBOLD.0 as i32);
                let font_title = make_font(-18, FW_BOLD.0 as i32);
                let font_sub = make_font(-14, FW_NORMAL.0 as i32);

                TOAST_STATE.with(|s| {
                    *s.borrow_mut() = Some(ToastViewState {
                        kind: ToastKind::Revive,
                        title: String::new(),
                        subtitle: String::new(),
                        game_hwnd_raw: 0,
                        elapsed_ms: 0,
                        visible: false,
                        font_kicker,
                        font_title,
                        font_sub,
                        icon_bgra: bgra,
                    });
                });

                let _ = hwnd_tx.send(hwnd.0 as isize);

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            })
            .ok();

        let hwnd_raw = hwnd_rx.recv().unwrap_or(0);
        std::thread::Builder::new()
            .name("wardogs-toast-bridge".to_string())
            .spawn(move || {
                while let Ok(cmd) = rx.recv() {
                    if hwnd_raw == 0 {
                        continue;
                    }
                    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
                    match cmd {
                        ToastCmd::Show(payload) => {
                            let boxed = Box::into_raw(Box::new(payload));
                            unsafe {
                                let _ = PostMessageW(
                                    Some(hwnd),
                                    WM_TOAST_SHOW,
                                    WPARAM(0),
                                    LPARAM(boxed as isize),
                                );
                            }
                        }
                        ToastCmd::Hide => unsafe {
                            let _ =
                                PostMessageW(Some(hwnd), WM_TOAST_HIDE, WPARAM(0), LPARAM(0));
                        },
                    }
                }
            })
            .ok();

        tx
    })
}

unsafe fn make_font(height: i32, weight: i32) -> HFONT {
    CreateFontW(
        height,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        VARIABLE_PITCH.0 as u32,
        w!("Segoe UI"),
    )
}

unsafe fn calc_bottom_right_pos() -> (i32, i32) {
    let mut wa = RECT::default();
    let ok = SystemParametersInfoW(
        SPI_GETWORKAREA,
        0,
        Some(&mut wa as *mut RECT as *mut core::ffi::c_void),
        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
    )
    .is_ok();
    if ok && wa.right > TOAST_W && wa.bottom > TOAST_H {
        (wa.right - TOAST_W - 18, wa.bottom - TOAST_H - 18)
    } else {
        (40, 40)
    }
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

unsafe extern "system" fn toast_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TOAST_SHOW => {
            if lparam.0 != 0 {
                let payload = Box::from_raw(lparam.0 as *mut ToastPayload);
                TOAST_STATE.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        st.kind = payload.kind;
                        st.title = payload.title;
                        st.subtitle = payload.subtitle;
                        st.game_hwnd_raw = payload.game_hwnd_raw;
                        st.elapsed_ms = 0;
                        st.visible = true;
                    }
                });
                let (x, y) = calc_bottom_right_pos();
                let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
                    hwnd,
                    Some(windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST),
                    x,
                    y,
                    TOAST_W,
                    TOAST_H,
                    windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE
                        | windows::Win32::UI::WindowsAndMessaging::SWP_SHOWWINDOW,
                );
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = InvalidateRect(Some(hwnd), None, false);
                let _ = SetTimer(Some(hwnd), TIMER_TICK, TICK_MS, None);
            }
            LRESULT(0)
        }
        WM_TOAST_HIDE => {
            let _ = KillTimer(Some(hwnd), TIMER_TICK);
            let _ = ShowWindow(hwnd, SW_HIDE);
            TOAST_STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.visible = false;
                }
            });
            LRESULT(0)
        }
        WM_TIMER => {
            let mut should_hide = false;
            TOAST_STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.elapsed_ms = st.elapsed_ms.saturating_add(TICK_MS);
                    // Auto-hide immediately if WARDOGS came into foreground
                    if st.game_hwnd_raw != 0 {
                        let ghwnd = HWND(st.game_hwnd_raw as *mut core::ffi::c_void);
                        if window::is_foreground(ghwnd) {
                            should_hide = true;
                        }
                    }
                    if st.elapsed_ms >= TOAST_DURATION_MS {
                        should_hide = true;
                    }
                }
            });
            if should_hide {
                let _ = KillTimer(Some(hwnd), TIMER_TICK);
                let _ = ShowWindow(hwnd, SW_HIDE);
                TOAST_STATE.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        st.visible = false;
                    }
                });
            } else {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let mut game_raw = 0isize;
            TOAST_STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    game_raw = st.game_hwnd_raw;
                    st.visible = false;
                }
            });
            let _ = KillTimer(Some(hwnd), TIMER_TICK);
            let _ = ShowWindow(hwnd, SW_HIDE);
            if game_raw != 0 {
                let ghwnd = HWND(game_raw as *mut core::ffi::c_void);
                let _ = window::bring_to_foreground(ghwnd, false);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let _ = KillTimer(Some(hwnd), TIMER_TICK);
            let _ = ShowWindow(hwnd, SW_HIDE);
            TOAST_STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.visible = false;
                }
            });
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            TOAST_STATE.with(|s| {
                if let Some(st) = s.borrow().as_ref() {
                    let accent = match st.kind {
                        ToastKind::Revive => rgb(34, 197, 94),   // Emerald green
                        ToastKind::Bleedout => rgb(239, 68, 68), // Alert red
                        ToastKind::Info => rgb(229, 169, 26),    // WARDOGS gold
                    };

                    // Dark charcoal background #121417
                    let bg_brush = CreateSolidBrush(rgb(18, 20, 23));
                    let full = RECT { left: 0, top: 0, right: TOAST_W, bottom: TOAST_H };
                    FillRect(hdc, &full, bg_brush);
                    let _ = DeleteObject(HGDIOBJ(bg_brush.0));

                    // Sharp hairline border #34383F
                    let border_brush = CreateSolidBrush(rgb(52, 56, 63));
                    FrameRect(hdc, &full, border_brush);
                    let _ = DeleteObject(HGDIOBJ(border_brush.0));

                    // Left 4px vertical tactical accent bar
                    let bar_brush = CreateSolidBrush(accent);
                    let left_bar = RECT { left: 0, top: 0, right: 4, bottom: TOAST_H };
                    FillRect(hdc, &left_bar, bar_brush);

                    // Bottom countdown progress bar (3px)
                    let frac = 1.0 - (st.elapsed_ms as f32 / TOAST_DURATION_MS as f32).clamp(0.0, 1.0);
                    let prog_w = ((TOAST_W - 4) as f32 * frac) as i32;
                    let track_brush = CreateSolidBrush(rgb(34, 37, 42));
                    let track_rect = RECT { left: 4, top: TOAST_H - 3, right: TOAST_W, bottom: TOAST_H };
                    FillRect(hdc, &track_rect, track_brush);
                    let _ = DeleteObject(HGDIOBJ(track_brush.0));

                    if prog_w > 0 {
                        let prog_rect = RECT {
                            left: 4,
                            top: TOAST_H - 3,
                            right: 4 + prog_w,
                            bottom: TOAST_H,
                        };
                        FillRect(hdc, &prog_rect, bar_brush);
                    }
                    let _ = DeleteObject(HGDIOBJ(bar_brush.0));

                    // Draw embedded 32x32 WARDOGS wolf-shield icon
                    let bmi = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: 32,
                            biHeight: -32,
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    };
                    let _ = StretchDIBits(
                        hdc,
                        16,
                        24,
                        34,
                        34,
                        0,
                        0,
                        32,
                        32,
                        Some(st.icon_bgra.as_ptr() as *const core::ffi::c_void),
                        &bmi,
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );

                    SetBkMode(hdc, TRANSPARENT);

                    // Kicker: // WARDOGS АВТОВОЗВРАТ
                    let old_font = SelectObject(hdc, HGDIOBJ(st.font_kicker.0));
                    SetTextColor(hdc, rgb(229, 169, 26));
                    let mut kicker: Vec<u16> = "// WARDOGS АВТОВОЗВРАТ".encode_utf16().collect();
                    let mut r_kicker = RECT { left: 62, top: 10, right: TOAST_W - 12, bottom: 26 };
                    DrawTextW(hdc, &mut kicker, &mut r_kicker, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);

                    // Main title
                    SelectObject(hdc, HGDIOBJ(st.font_title.0));
                    SetTextColor(hdc, rgb(243, 244, 246));
                    let mut title: Vec<u16> = st.title.encode_utf16().collect();
                    let mut r_title = RECT { left: 62, top: 27, right: TOAST_W - 12, bottom: 52 };
                    DrawTextW(hdc, &mut title, &mut r_title, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);

                    // Subtitle
                    SelectObject(hdc, HGDIOBJ(st.font_sub.0));
                    SetTextColor(hdc, rgb(161, 168, 179));
                    let mut sub: Vec<u16> = st.subtitle.encode_utf16().collect();
                    let mut r_sub = RECT { left: 62, top: 53, right: TOAST_W - 12, bottom: 72 };
                    DrawTextW(hdc, &mut sub, &mut r_sub, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);

                    SelectObject(hdc, old_font);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn show_toast(kind: ToastKind, title: &str, subtitle: &str, game_hwnd: Option<HWND>) {
    let tx = ensure_toast_thread();
    let _ = tx.send(ToastCmd::Show(ToastPayload {
        kind,
        title: title.to_string(),
        subtitle: subtitle.to_string(),
        game_hwnd_raw: game_hwnd.map(|h| h.0 as isize).unwrap_or(0),
    }));
}

pub fn hide_toast() {
    if let Some(tx) = TOAST_TX.get() {
        let _ = tx.send(ToastCmd::Hide);
    }
}
