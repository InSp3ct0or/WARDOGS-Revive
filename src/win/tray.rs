use crate::config::{SmartMode, UiLang};
use crate::i18n;
use crate::win::sound::{self, SoundEvent};
use crate::win::state::{SharedState, WatcherStatus};
use crate::win::toast::{self, ToastKind};
use crate::win::window;
use std::cell::RefCell;
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW,
    FillRect, SelectObject, SetBkMode, SetTextColor, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_LEFT, DT_NOPREFIX,
    DT_RIGHT, DT_SINGLELINE, DT_VCENTER, FW_BOLD, FW_NORMAL, FW_SEMIBOLD, HBITMAP, HBRUSH, HFONT,
    HGDIOBJ, OUT_DEFAULT_PRECIS, TRANSPARENT, VARIABLE_PITCH,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_SELECTED};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow,
    SetMenuInfo, TrackPopupMenu, TranslateMessage, CW_USEDEFAULT, HICON, HMENU, ICONINFO,
    MENUINFO, MF_DISABLED, MF_GRAYED, MF_OWNERDRAW, MF_POPUP, MIM_APPLYTOSUBMENUS,
    MIM_BACKGROUND, MSG, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON, WM_APP, WM_COMMAND,
    WM_DESTROY, WM_DRAWITEM, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_MEASUREITEM, WM_NULL,
    WM_RBUTTONUP, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};

pub const TRAY_WINDOW_CLASS: &str = "WardogsReviveWatcherTray";
pub const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
const WM_TRAY_SHUTDOWN: u32 = WM_APP + 2;
const WM_TRAY_REFRESH: u32 = WM_APP + 3;

pub const ID_TOGGLE_WINDOW: usize = 1001;
pub const ID_TOGGLE_PAUSE: usize = 1002;
pub const ID_TEST_NOTIFY: usize = 1003;
pub const ID_QUICK_MEDIA_PAUSE: usize = 1020;
pub const ID_QUICK_SOUND: usize = 1021;
pub const ID_QUICK_TOAST: usize = 1022;
pub const ID_QUICK_TYPING_GUARD: usize = 1023;
pub const ID_EXIT: usize = 1099;

const TRAY_ICON_ID: u32 = 1;

static TASKBAR_CREATED_MSG: OnceLock<u32> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TrayColor {
    Grey,
    Cyan,
    Amber,
    Green,
}

impl TrayColor {
    fn from_status(s: &WatcherStatus) -> Self {
        match s {
            WatcherStatus::Paused
            | WatcherStatus::WaitingForGame
            | WatcherStatus::GameInFocus
            | WatcherStatus::GameMinimized => Self::Grey,
            WatcherStatus::WatchingBackground => Self::Cyan,
            WatcherStatus::ArmedDowned
            | WatcherStatus::BlackFrames
            | WatcherStatus::Error(_) => Self::Amber,
            WatcherStatus::Revived | WatcherStatus::FactionReady => Self::Green,
        }
    }

    fn rgba(self) -> (u8, u8, u8) {
        match self {
            Self::Grey => (140, 148, 160),
            Self::Cyan => (229, 169, 26), // WARDOGS gold when watching in background
            Self::Amber => (249, 115, 22), // Intense amber/orange when downed & armed
            Self::Green => (34, 197, 94), // Emerald green on revive
        }
    }
}

struct IconSet {
    grey: HICON,
    cyan: HICON,
    amber: HICON,
    green: HICON,
}

unsafe impl Send for IconSet {}

impl IconSet {
    fn create() -> Result<Self, String> {
        Ok(Self {
            grey: create_status_icon(TrayColor::Grey)?,
            cyan: create_status_icon(TrayColor::Cyan)?,
            amber: create_status_icon(TrayColor::Amber)?,
            green: create_status_icon(TrayColor::Green)?,
        })
    }

    fn get(&self, color: TrayColor) -> HICON {
        match color {
            TrayColor::Grey => self.grey,
            TrayColor::Cyan => self.cyan,
            TrayColor::Amber => self.amber,
            TrayColor::Green => self.green,
        }
    }
}

impl Drop for IconSet {
    fn drop(&mut self) {
        unsafe {
            for icon in [self.grey, self.cyan, self.amber, self.green] {
                if !icon.is_invalid() {
                    let _ = DestroyIcon(icon);
                }
            }
        }
    }
}

fn create_status_icon(color: TrayColor) -> Result<HICON, String> {
    let size: i32 = 32;
    let (cr, cg, cb) = color.rgba();

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bits_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
    let hbm_color: HBITMAP = unsafe {
        CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0)
            .map_err(|e| format!("CreateDIBSection failed: {e}"))?
    };
    if bits_ptr.is_null() {
        unsafe {
            let _ = DeleteObject(HGDIOBJ(hbm_color.0));
        }
        return Err("CreateDIBSection returned null bits".to_string());
    }

    let pixels =
        unsafe { std::slice::from_raw_parts_mut(bits_ptr as *mut u8, (size * size * 4) as usize) };
    const ICON_32: &[u8] = include_bytes!("../../assets/icon_32x32.rgba");

    let dot_cx = 24.5_f32;
    let dot_cy = 24.5_f32;
    let dot_inner_r = 4.6_f32;
    let dot_border_r = 6.2_f32;

    for y in 0..size {
        for x in 0..size {
            let idx = ((y * size + x) * 4) as usize;
            let mut r = ICON_32[idx] as f32;
            let mut g = ICON_32[idx + 1] as f32;
            let mut b = ICON_32[idx + 2] as f32;
            let mut a = ICON_32[idx + 3] as f32 / 255.0;

            let dx = x as f32 - dot_cx;
            let dy = y as f32 - dot_cy;
            let dist = (dx * dx + dy * dy).sqrt();

            if dist <= dot_border_r {
                let (ov_r, ov_g, ov_b, ov_a) = if dist <= dot_inner_r {
                    let aa = ((dot_inner_r - dist) / 0.8).clamp(0.0, 1.0);
                    let border_cov = ((dot_border_r - dist) / 0.8).clamp(0.0, 1.0);
                    let rr = 14.0 * (1.0 - aa) + cr as f32 * aa;
                    let gg = 16.0 * (1.0 - aa) + cg as f32 * aa;
                    let bb = 20.0 * (1.0 - aa) + cb as f32 * aa;
                    (rr, gg, bb, border_cov)
                } else {
                    let border_cov = ((dot_border_r - dist) / 0.8).clamp(0.0, 1.0);
                    (14.0, 16.0, 20.0, border_cov)
                };

                let out_a = ov_a + a * (1.0 - ov_a);
                if out_a > 0.0001 {
                    r = (ov_r * ov_a + r * a * (1.0 - ov_a)) / out_a;
                    g = (ov_g * ov_a + g * a * (1.0 - ov_a)) / out_a;
                    b = (ov_b * ov_a + b * a * (1.0 - ov_a)) / out_a;
                }
                a = out_a;
            }

            pixels[idx] = (b * a).clamp(0.0, 255.0) as u8;
            pixels[idx + 1] = (g * a).clamp(0.0, 255.0) as u8;
            pixels[idx + 2] = (r * a).clamp(0.0, 255.0) as u8;
            pixels[idx + 3] = (a * 255.0).clamp(0.0, 255.0) as u8;
        }
    }

    let hbm_mask: HBITMAP = unsafe { CreateBitmap(size, size, 1, 1, None) };
    let ii = ICONINFO {
        fIcon: true.into(),
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: hbm_mask,
        hbmColor: hbm_color,
    };

    let hicon = unsafe {
        let res = CreateIconIndirect(&ii).map_err(|e| format!("CreateIconIndirect failed: {e}"));
        let _ = DeleteObject(HGDIOBJ(hbm_color.0));
        let _ = DeleteObject(HGDIOBJ(hbm_mask.0));
        res?
    };

    Ok(hicon)
}

fn copy_wide_trunc(dst: &mut [u16], text: &str) {
    dst.fill(0);
    let max = dst.len().saturating_sub(1);
    for (i, ch) in text.encode_utf16().take(max).enumerate() {
        dst[i] = ch;
    }
}

fn make_nid(hwnd: HWND, icon: HICON, tip: &str) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY_CALLBACK,
        hIcon: icon,
        ..Default::default()
    };
    copy_wide_trunc(&mut nid.szTip, tip);
    nid
}

fn show_balloon_raw(hwnd: HWND, icon: HICON, tip: &str, title: &str, body: &str) -> bool {
    let mut nid = make_nid(hwnd, icon, tip);
    nid.uFlags |= NIF_INFO;
    nid.dwInfoFlags = NIIF_INFO;
    copy_wide_trunc(&mut nid.szInfoTitle, title);
    copy_wide_trunc(&mut nid.szInfo, body);
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool() }
}

fn spawn_balloon_async(hwnd_raw: isize, title: &str, body: &str) {
    if hwnd_raw == 0 {
        return;
    }
    let title = title.to_string();
    let body = body.to_string();
    std::thread::spawn(move || {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: HWND(hwnd_raw as *mut core::ffi::c_void),
            uID: TRAY_ICON_ID,
            uFlags: NIF_INFO,
            dwInfoFlags: NIIF_INFO,
            ..Default::default()
        };
        copy_wide_trunc(&mut nid.szInfoTitle, &title);
        copy_wide_trunc(&mut nid.szInfo, &body);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    });
}

// =========================================================================
// Owner-Drawn Dark WARDOGS Tray Menu (documented Win32 MF_OWNERDRAW)
// =========================================================================

#[derive(Clone, Copy, PartialEq, Eq)]
enum MenuRowKind {
    Header,
    Separator,
    Action,
    Submenu,
    Danger,
}

struct MenuRowData {
    kind: MenuRowKind,
    label: String,
    hint: String,
    checked: bool,
    bold: bool,
    status_rgb: Option<(u8, u8, u8)>,
}

struct TrayMenuTheme {
    bg_brush: HBRUSH,
    font_header: HFONT,
    font_normal: HFONT,
    font_bold: HFONT,
    font_hint: HFONT,
}

impl TrayMenuTheme {
    unsafe fn create() -> Self {
        let make = |h: i32, w: i32| {
            CreateFontW(
                h,
                0,
                0,
                0,
                w,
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
        };
        Self {
            bg_brush: CreateSolidBrush(rgb(20, 22, 26)),
            font_header: make(-12, FW_BOLD.0 as i32),
            font_normal: make(-14, FW_NORMAL.0 as i32),
            font_bold: make(-14, FW_SEMIBOLD.0 as i32),
            font_hint: make(-12, FW_NORMAL.0 as i32),
        }
    }
}

impl Drop for TrayMenuTheme {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(HGDIOBJ(self.bg_brush.0));
            let _ = DeleteObject(HGDIOBJ(self.font_header.0));
            let _ = DeleteObject(HGDIOBJ(self.font_normal.0));
            let _ = DeleteObject(HGDIOBJ(self.font_bold.0));
            let _ = DeleteObject(HGDIOBJ(self.font_hint.0));
        }
    }
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

struct TrayContext {
    shared: Arc<SharedState>,
    icons: IconSet,
    menu_theme: TrayMenuTheme,
}

thread_local! {
    static TRAY_CTX: RefCell<Option<TrayContext>> = const { RefCell::new(None) };
    /// Keeps MenuRowData alive strictly for the duration of TrackPopupMenu.
    static ACTIVE_MENU_ROWS: RefCell<Vec<Box<MenuRowData>>> = const { RefCell::new(Vec::new()) };
}

fn with_tray_ctx<R>(f: impl FnOnce(&TrayContext) -> R) -> Option<R> {
    TRAY_CTX.with(|cell| cell.borrow().as_ref().map(f))
}

fn clone_tray_shared() -> Option<Arc<SharedState>> {
    with_tray_ctx(|ctx| Arc::clone(&ctx.shared))
}

fn refresh_tray_icon(hwnd: HWND, ctx: &TrayContext) {
    let status = ctx
        .shared
        .inner
        .lock()
        .map(|g| g.status.clone())
        .unwrap_or(WatcherStatus::WaitingForGame);
    let icon = ctx.icons.get(TrayColor::from_status(&status));
    let tip = status.tooltip_ru();
    let nid = make_nid(hwnd, icon, &tip);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

fn toggle_gui_visibility(shared: &SharedState) {
    let raw = shared.gui_hwnd.load(std::sync::atomic::Ordering::Relaxed);
    if raw == 0 {
        return;
    }
    let hwnd = HWND(raw as *mut core::ffi::c_void);
    let visible = unsafe {
        windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd).as_bool()
    };
    if visible {
        window::hide_gui(hwnd);
        shared
            .gui_visible
            .store(false, std::sync::atomic::Ordering::Relaxed);
    } else {
        window::show_and_focus_gui(hwnd);
        shared
            .gui_visible
            .store(true, std::sync::atomic::Ordering::Relaxed);
        if let Ok(g) = shared.inner.lock() {
            if let Some(ctx) = &g.egui_ctx {
                ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Focus);
                ctx.request_repaint();
            }
        }
    }
}

fn push_owner_row(hmenu: HMENU, id: usize, flags: windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_FLAGS, row: MenuRowData) {
    let boxed = Box::new(row);
    let ptr = &*boxed as *const MenuRowData as *const u16;
    ACTIVE_MENU_ROWS.with(|r| r.borrow_mut().push(boxed));
    unsafe {
        let _ = AppendMenuW(hmenu, flags | MF_OWNERDRAW, id, PCWSTR(ptr));
    }
}

struct MenuSnapshot {
    lang: UiLang,
    paused: bool,
    gui_visible: bool,
    status: WatcherStatus,
    current_mode: SmartMode,
    has_custom_preset: bool,
    pause_media: bool,
    play_sound: bool,
    toast_overlay: bool,
    typing_guard: bool,
}

fn apply_dark_menu_bg(hmenu: HMENU, bg_brush: HBRUSH) {
    let mi = MENUINFO {
        cbSize: std::mem::size_of::<MENUINFO>() as u32,
        fMask: MIM_BACKGROUND | MIM_APPLYTOSUBMENUS,
        hbrBack: bg_brush,
        ..Default::default()
    };
    unsafe {
        let _ = SetMenuInfo(hmenu, &mi);
    }
}

fn show_context_menu_detached(hwnd: HWND, snap: MenuSnapshot, bg_brush: HBRUSH) {
    ACTIVE_MENU_ROWS.with(|r| r.borrow_mut().clear());

    unsafe {
        let Ok(hmenu) = CreatePopupMenu() else {
            return;
        };
        let Ok(sub_modes) = CreatePopupMenu() else {
            let _ = DestroyMenu(hmenu);
            return;
        };
        let Ok(sub_quick) = CreatePopupMenu() else {
            let _ = DestroyMenu(sub_modes);
            let _ = DestroyMenu(hmenu);
            return;
        };

        apply_dark_menu_bg(hmenu, bg_brush);
        apply_dark_menu_bg(sub_modes, bg_brush);
        apply_dark_menu_bg(sub_quick, bg_brush);

        let s = i18n::tr(snap.lang);

        // --- Submenu 1: Режим работы (5 пресетов + Свой режим) ---
        push_owner_row(
            sub_modes,
            0,
            MF_DISABLED | MF_GRAYED,
            MenuRowData {
                kind: MenuRowKind::Header,
                label: s.tray_modes_hdr.to_string(),
                hint: String::new(),
                checked: false,
                bold: true,
                status_rgb: None,
            },
        );
        for mode in SmartMode::PRESETS {
            push_owner_row(
                sub_modes,
                mode.menu_id(),
                Default::default(),
                MenuRowData {
                    kind: MenuRowKind::Action,
                    label: i18n::preset_label(snap.lang, mode).to_string(),
                    hint: i18n::preset_badge(snap.lang, mode).to_string(),
                    checked: mode == snap.current_mode,
                    bold: mode == snap.current_mode,
                    status_rgb: None,
                },
            );
        }
        push_owner_row(
            sub_modes,
            0,
            MF_DISABLED | MF_GRAYED,
            MenuRowData {
                kind: MenuRowKind::Separator,
                label: String::new(),
                hint: String::new(),
                checked: false,
                bold: false,
                status_rgb: None,
            },
        );
        push_owner_row(
            sub_modes,
            SmartMode::Custom.menu_id(),
            if snap.current_mode == SmartMode::Custom || snap.has_custom_preset {
                Default::default()
            } else {
                MF_DISABLED | MF_GRAYED
            },
            MenuRowData {
                kind: MenuRowKind::Action,
                label: i18n::preset_label(snap.lang, SmartMode::Custom).to_string(),
                hint: if snap.current_mode == SmartMode::Custom {
                    s.tray_active.to_string()
                } else if snap.has_custom_preset {
                    s.custom_saved_badge.to_string()
                } else {
                    s.tray_auto.to_string()
                },
                checked: snap.current_mode == SmartMode::Custom,
                bold: snap.current_mode == SmartMode::Custom,
                status_rgb: None,
            },
        );

        // --- Submenu 2: Быстрые переключатели ---
        push_owner_row(
            sub_quick,
            0,
            MF_DISABLED | MF_GRAYED,
            MenuRowData {
                kind: MenuRowKind::Header,
                label: s.tray_quick_hdr.to_string(),
                hint: String::new(),
                checked: false,
                bold: true,
                status_rgb: None,
            },
        );
        let quick_items = [
            (ID_QUICK_MEDIA_PAUSE, s.tray_q_media, snap.pause_media),
            (ID_QUICK_SOUND, s.tray_q_sound, snap.play_sound),
            (ID_QUICK_TOAST, s.tray_q_toast, snap.toast_overlay),
            (ID_QUICK_TYPING_GUARD, s.tray_q_typing, snap.typing_guard),
        ];
        for (id, label, on) in quick_items {
            push_owner_row(
                sub_quick,
                id,
                Default::default(),
                MenuRowData {
                    kind: MenuRowKind::Action,
                    label: label.to_string(),
                    hint: if on { s.tray_on } else { s.tray_off }.to_string(),
                    checked: on,
                    bold: false,
                    status_rgb: None,
                },
            );
        }

        // --- Main Tray Menu ---
        let short_status = match &snap.status {
            WatcherStatus::Paused => "PAUSE",
            WatcherStatus::WaitingForGame => "WAIT",
            WatcherStatus::GameInFocus => "IN GAME",
            WatcherStatus::GameMinimized => "MIN",
            WatcherStatus::BlackFrames => "BLACK",
            WatcherStatus::WatchingBackground => "ACTIVE",
            WatcherStatus::ArmedDowned => "DOWNED",
            WatcherStatus::Revived => "REVIVE!",
            WatcherStatus::FactionReady => "MATCH!",
            WatcherStatus::Error(_) => "ERR",
        };
        let status_rgb = TrayColor::from_status(&snap.status).rgba();
        push_owner_row(
            hmenu,
            0,
            MF_DISABLED | MF_GRAYED,
            MenuRowData {
                kind: MenuRowKind::Header,
                label: "// WARDOGS REVIVE".to_string(),
                hint: short_status.to_string(),
                checked: false,
                bold: true,
                status_rgb: Some(status_rgb),
            },
        );
        push_owner_row(
            hmenu,
            0,
            MF_DISABLED | MF_GRAYED,
            MenuRowData {
                kind: MenuRowKind::Separator,
                label: String::new(),
                hint: String::new(),
                checked: false,
                bold: false,
                status_rgb: None,
            },
        );
        push_owner_row(
            hmenu,
            ID_TOGGLE_WINDOW,
            Default::default(),
            MenuRowData {
                kind: MenuRowKind::Action,
                label: if snap.gui_visible {
                    s.tray_hide
                } else {
                    s.tray_open
                }
                .to_string(),
                hint: String::new(),
                checked: false,
                bold: true,
                status_rgb: None,
            },
        );
        push_owner_row(
            hmenu,
            ID_TOGGLE_PAUSE,
            Default::default(),
            MenuRowData {
                kind: MenuRowKind::Action,
                label: if snap.paused {
                    s.tray_resume
                } else {
                    s.tray_pause
                }
                .to_string(),
                hint: if snap.paused { s.tray_off } else { s.tray_on }.to_string(),
                checked: !snap.paused,
                bold: false,
                status_rgb: None,
            },
        );
        push_owner_row(
            hmenu,
            0,
            MF_DISABLED | MF_GRAYED,
            MenuRowData {
                kind: MenuRowKind::Separator,
                label: String::new(),
                hint: String::new(),
                checked: false,
                bold: false,
                status_rgb: None,
            },
        );
        push_owner_row(
            hmenu,
            sub_modes.0 as usize,
            MF_POPUP,
            MenuRowData {
                kind: MenuRowKind::Submenu,
                label: s.tray_modes.to_string(),
                hint: i18n::preset_label(snap.lang, snap.current_mode).to_string(),
                checked: false,
                bold: false,
                status_rgb: None,
            },
        );
        push_owner_row(
            hmenu,
            sub_quick.0 as usize,
            MF_POPUP,
            MenuRowData {
                kind: MenuRowKind::Submenu,
                label: s.tray_quick.to_string(),
                hint: String::new(),
                checked: false,
                bold: false,
                status_rgb: None,
            },
        );
        push_owner_row(
            hmenu,
            0,
            MF_DISABLED | MF_GRAYED,
            MenuRowData {
                kind: MenuRowKind::Separator,
                label: String::new(),
                hint: String::new(),
                checked: false,
                bold: false,
                status_rgb: None,
            },
        );
        push_owner_row(
            hmenu,
            ID_TEST_NOTIFY,
            Default::default(),
            MenuRowData {
                kind: MenuRowKind::Action,
                label: s.tray_test.to_string(),
                hint: String::new(),
                checked: false,
                bold: false,
                status_rgb: None,
            },
        );
        push_owner_row(
            hmenu,
            0,
            MF_DISABLED | MF_GRAYED,
            MenuRowData {
                kind: MenuRowKind::Separator,
                label: String::new(),
                hint: String::new(),
                checked: false,
                bold: false,
                status_rgb: None,
            },
        );
        push_owner_row(
            hmenu,
            ID_EXIT,
            Default::default(),
            MenuRowData {
                kind: MenuRowKind::Danger,
                label: s.tray_exit.to_string(),
                hint: String::new(),
                checked: false,
                bold: false,
                status_rgb: None,
            },
        );

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(
            hmenu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            Some(0),
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(hmenu);
    }

    ACTIVE_MENU_ROWS.with(|r| r.borrow_mut().clear());
}

unsafe fn handle_measure_item(lparam: LPARAM) {
    if lparam.0 == 0 {
        return;
    }
    let mis = &mut *(lparam.0 as *mut MEASUREITEMSTRUCT);
    if mis.itemData == 0 {
        return;
    }
    let row = &*(mis.itemData as *const MenuRowData);
    match row.kind {
        MenuRowKind::Separator => {
            mis.itemWidth = 264;
            mis.itemHeight = 9;
        }
        MenuRowKind::Header => {
            mis.itemWidth = 276;
            mis.itemHeight = 28;
        }
        MenuRowKind::Action | MenuRowKind::Submenu | MenuRowKind::Danger => {
            mis.itemWidth = 276;
            mis.itemHeight = 32;
        }
    }
}

unsafe fn handle_draw_item(lparam: LPARAM) {
    if lparam.0 == 0 {
        return;
    }
    let dis = &*(lparam.0 as *const DRAWITEMSTRUCT);
    if dis.itemData == 0 {
        return;
    }
    let row = &*(dis.itemData as *const MenuRowData);
    let hdc = dis.hDC;
    let rc = dis.rcItem;
    let selected = (dis.itemState.0 & ODS_SELECTED.0) != 0;

    with_tray_ctx(|ctx| {
        let theme = &ctx.menu_theme;

        match row.kind {
            MenuRowKind::Separator => {
                let bg = CreateSolidBrush(rgb(20, 22, 26));
                FillRect(hdc, &rc, bg);
                let _ = DeleteObject(HGDIOBJ(bg.0));

                let cy = (rc.top + rc.bottom) / 2;
                let line = RECT {
                    left: rc.left + 10,
                    top: cy,
                    right: rc.right - 10,
                    bottom: cy + 1,
                };
                let lb = CreateSolidBrush(rgb(45, 49, 56));
                FillRect(hdc, &line, lb);
                let _ = DeleteObject(HGDIOBJ(lb.0));
            }
            MenuRowKind::Header => {
                let bg = CreateSolidBrush(rgb(14, 15, 18));
                FillRect(hdc, &rc, bg);
                let _ = DeleteObject(HGDIOBJ(bg.0));

                SetBkMode(hdc, TRANSPARENT);
                let old_f = SelectObject(hdc, HGDIOBJ(theme.font_header.0));
                SetTextColor(hdc, rgb(229, 169, 26));
                let mut text: Vec<u16> = row.label.encode_utf16().collect();
                let mut tr = RECT {
                    left: rc.left + 12,
                    top: rc.top,
                    right: rc.right - 12,
                    bottom: rc.bottom,
                };
                DrawTextW(hdc, &mut text, &mut tr, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);

                if !row.hint.is_empty() {
                    let (sr, sg, sb) = row.status_rgb.unwrap_or((156, 163, 175));
                    SetTextColor(hdc, rgb(sr, sg, sb));
                    let mut htxt: Vec<u16> = row.hint.encode_utf16().collect();
                    let mut hr = RECT {
                        left: rc.left + 12,
                        top: rc.top,
                        right: rc.right - 12,
                        bottom: rc.bottom,
                    };
                    DrawTextW(hdc, &mut htxt, &mut hr, DT_RIGHT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
                }
                SelectObject(hdc, old_f);
            }
            MenuRowKind::Action | MenuRowKind::Submenu | MenuRowKind::Danger => {
                let bg_col = if selected {
                    if row.kind == MenuRowKind::Danger {
                        rgb(58, 24, 26)
                    } else {
                        rgb(36, 39, 46)
                    }
                } else {
                    rgb(20, 22, 26)
                };
                let bg = CreateSolidBrush(bg_col);
                FillRect(hdc, &rc, bg);
                let _ = DeleteObject(HGDIOBJ(bg.0));

                // Left 3px WARDOGS gold/red accent bar on hover or active checked item
                if selected || row.checked {
                    let bar_col = if row.kind == MenuRowKind::Danger && selected {
                        rgb(239, 68, 68)
                    } else {
                        rgb(229, 169, 26)
                    };
                    let bar = CreateSolidBrush(bar_col);
                    let br = RECT {
                        left: rc.left,
                        top: rc.top + 3,
                        right: rc.left + 3,
                        bottom: rc.bottom - 3,
                    };
                    FillRect(hdc, &br, bar);
                    let _ = DeleteObject(HGDIOBJ(bar.0));
                }

                // Active checkmark indicator square
                if row.checked {
                    let dot = CreateSolidBrush(rgb(229, 169, 26));
                    let cy = (rc.top + rc.bottom) / 2;
                    let dr = RECT {
                        left: rc.left + 11,
                        top: cy - 3,
                        right: rc.left + 17,
                        bottom: cy + 3,
                    };
                    FillRect(hdc, &dr, dot);
                    let _ = DeleteObject(HGDIOBJ(dot.0));
                }

                SetBkMode(hdc, TRANSPARENT);
                let font = if row.bold {
                    theme.font_bold
                } else {
                    theme.font_normal
                };
                let old_f = SelectObject(hdc, HGDIOBJ(font.0));
                let fg = if row.kind == MenuRowKind::Danger {
                    if selected {
                        rgb(252, 165, 165)
                    } else {
                        rgb(239, 120, 120)
                    }
                } else if row.checked {
                    rgb(250, 214, 108)
                } else {
                    rgb(236, 239, 244)
                };
                SetTextColor(hdc, fg);

                let right_pad = if row.kind == MenuRowKind::Submenu { 24 } else { 14 };
                let mut text: Vec<u16> = row.label.encode_utf16().collect();
                let mut tr = RECT {
                    left: rc.left + 26,
                    top: rc.top,
                    right: rc.right - right_pad,
                    bottom: rc.bottom,
                };
                DrawTextW(hdc, &mut text, &mut tr, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);

                if !row.hint.is_empty() {
                    SelectObject(hdc, HGDIOBJ(theme.font_hint.0));
                    let hcol = if row.checked || row.kind == MenuRowKind::Submenu {
                        rgb(229, 169, 26)
                    } else {
                        rgb(138, 145, 158)
                    };
                    SetTextColor(hdc, hcol);
                    let mut htxt: Vec<u16> = row.hint.encode_utf16().collect();
                    let mut hr = RECT {
                        left: rc.left + 26,
                        top: rc.top,
                        right: rc.right - right_pad,
                        bottom: rc.bottom,
                    };
                    DrawTextW(hdc, &mut htxt, &mut hr, DT_RIGHT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
                }

                SelectObject(hdc, old_f);
            }
        }
    });
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if let Some(&tb_msg) = TASKBAR_CREATED_MSG.get() {
        if msg == tb_msg && tb_msg != 0 {
            with_tray_ctx(|ctx| {
                let status = ctx
                    .shared
                    .inner
                    .lock()
                    .map(|g| g.status.clone())
                    .unwrap_or(WatcherStatus::WaitingForGame);
                let nid = make_nid(
                    hwnd,
                    ctx.icons.get(TrayColor::from_status(&status)),
                    &status.tooltip_ru(),
                );
                let _ = Shell_NotifyIconW(NIM_ADD, &nid);
            });
            return LRESULT(0);
        }
    }

    match msg {
        WM_MEASUREITEM => {
            handle_measure_item(lparam);
            LRESULT(1)
        }
        WM_DRAWITEM => {
            handle_draw_item(lparam);
            LRESULT(1)
        }
        WM_TRAY_CALLBACK => {
            let event = (lparam.0 & 0xFFFF) as u32;
            match event {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                    if let Some(shared) = clone_tray_shared() {
                        toggle_gui_visibility(&shared);
                    }
                }
                WM_RBUTTONUP => {
                    let info = with_tray_ctx(|ctx| {
                        let paused = ctx.shared.paused.load(std::sync::atomic::Ordering::Relaxed);
                        let raw_gui =
                            ctx.shared.gui_hwnd.load(std::sync::atomic::Ordering::Relaxed);
                        let gui_visible = if raw_gui != 0 {
                            windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(HWND(
                                raw_gui as *mut core::ffi::c_void,
                            ))
                            .as_bool()
                        } else {
                            ctx.shared
                                .gui_visible
                                .load(std::sync::atomic::Ordering::Relaxed)
                        };
                        let (status, cfg) = ctx
                            .shared
                            .inner
                            .lock()
                            .map(|g| (g.status.clone(), g.config.clone()))
                            .unwrap_or_else(|_| {
                                (
                                    WatcherStatus::WaitingForGame,
                                    crate::config::Config::default(),
                                )
                            });
                        (
                            MenuSnapshot {
                                lang: cfg.language,
                                paused,
                                gui_visible,
                                status,
                                current_mode: cfg.smart_mode,
                                has_custom_preset: cfg.has_saved_custom_preset(),
                                pause_media: cfg.pause_media_on_wake,
                                play_sound: cfg.play_sound,
                                toast_overlay: cfg.toast_overlay,
                                typing_guard: cfg.typing_guard,
                            },
                            ctx.menu_theme.bg_brush,
                        )
                    });
                    if let Some((snap, brush)) = info {
                        show_context_menu_detached(hwnd, snap, brush);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = wparam.0 & 0xFFFF;
            if cmd == ID_EXIT {
                if let Some(shared) = clone_tray_shared() {
                    shared.request_exit();
                }
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            if let Some(mode) = SmartMode::from_menu_id(cmd) {
                if let Some(shared) = clone_tray_shared() {
                    let can_apply = mode != SmartMode::Custom
                        || shared
                            .inner
                            .lock()
                            .map(|g| g.config.has_saved_custom_preset())
                            .unwrap_or(false);
                    if can_apply {
                        shared.apply_preset(mode, true);
                        with_tray_ctx(|ctx| refresh_tray_icon(hwnd, ctx));
                    }
                }
                return LRESULT(0);
            }
            match cmd {
                ID_TOGGLE_WINDOW => {
                    if let Some(shared) = clone_tray_shared() {
                        toggle_gui_visibility(&shared);
                    }
                }
                ID_TOGGLE_PAUSE => {
                    if let Some(shared) = clone_tray_shared() {
                        shared.toggle_pause();
                    }
                    with_tray_ctx(|ctx| refresh_tray_icon(hwnd, ctx));
                }
                ID_QUICK_MEDIA_PAUSE | ID_QUICK_SOUND | ID_QUICK_TOAST | ID_QUICK_TYPING_GUARD => {
                    if let Some(shared) = clone_tray_shared() {
                        let save_pair = if let Ok(mut g) = shared.inner.lock() {
                            match cmd {
                                ID_QUICK_MEDIA_PAUSE => {
                                    g.config.pause_media_on_wake = !g.config.pause_media_on_wake;
                                    g.config.record_manual_toggle("pause_media_on_wake");
                                }
                                ID_QUICK_SOUND => {
                                    g.config.play_sound = !g.config.play_sound;
                                    g.config.record_manual_toggle("play_sound");
                                }
                                ID_QUICK_TOAST => {
                                    g.config.toast_overlay = !g.config.toast_overlay;
                                    g.config.record_manual_toggle("toast_overlay");
                                }
                                ID_QUICK_TYPING_GUARD => {
                                    g.config.typing_guard = !g.config.typing_guard;
                                    g.config.record_manual_toggle("typing_guard");
                                }
                                _ => {}
                            }
                            g.config.sync_preset_from_settings();
                            if let Some(ctx) = &g.egui_ctx {
                                ctx.request_repaint();
                            }
                            Some((g.config.clone(), g.config_path.clone()))
                        } else {
                            None
                        };
                        if let Some((cfg, path)) = save_pair {
                            let _ = cfg.save(&path);
                        }
                    }
                }
                ID_TEST_NOTIFY => {
                    if let Some(shared) = clone_tray_shared() {
                        let (lang, profile, vol, game_raw) = shared
                            .inner
                            .lock()
                            .map(|g| {
                                (
                                    g.config.language,
                                    g.config.sound_profile,
                                    g.config.sound_volume,
                                    g.last_game_hwnd,
                                )
                            })
                            .unwrap_or_default();
                        let s = i18n::tr(lang);
                        sound::play_event(profile, SoundEvent::Revive, vol);
                        let ghwnd = if game_raw != 0 {
                            Some(HWND(game_raw as *mut core::ffi::c_void))
                        } else {
                            None
                        };
                        toast::show_toast(
                            ToastKind::Revive,
                            s.toast_revive_title,
                            s.toast_test_sub,
                            ghwnd,
                        );
                        shared.log("Запущена проверка сигнала и всплывашки из трея.");
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_TRAY_REFRESH => {
            with_tray_ctx(|ctx| {
                refresh_tray_icon(hwnd, ctx);
            });
            LRESULT(0)
        }
        WM_TRAY_SHUTDOWN => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: TRAY_ICON_ID,
                ..Default::default()
            };
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[derive(Clone)]
pub struct TrayHandle {
    hwnd_raw: Arc<std::sync::atomic::AtomicIsize>,
}

impl TrayHandle {
    pub fn refresh_status(&self) {
        let raw = self.hwnd_raw.load(std::sync::atomic::Ordering::Relaxed);
        if raw != 0 {
            let hwnd = HWND(raw as *mut core::ffi::c_void);
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_TRAY_REFRESH, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn show_balloon(&self, title: &str, body: &str) -> bool {
        let raw = self.hwnd_raw.load(std::sync::atomic::Ordering::Relaxed);
        if raw == 0 {
            return false;
        }
        spawn_balloon_async(raw, title, body);
        true
    }

    pub fn shutdown(&self) {
        let raw = self.hwnd_raw.load(std::sync::atomic::Ordering::Relaxed);
        if raw != 0 {
            let hwnd = HWND(raw as *mut core::ffi::c_void);
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_TRAY_SHUTDOWN, WPARAM(0), LPARAM(0));
            }
        }
    }
}

pub fn spawn_tray(shared: Arc<SharedState>) -> Result<(TrayHandle, JoinHandle<()>), String> {
    let hwnd_raw = Arc::new(std::sync::atomic::AtomicIsize::new(0));
    let hwnd_raw_thread = Arc::clone(&hwnd_raw);
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();

    let join = std::thread::Builder::new()
        .name("wardogs-tray".to_string())
        .spawn(move || {
            let icons = match IconSet::create() {
                Ok(i) => i,
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };
            let menu_theme = unsafe { TrayMenuTheme::create() };

            TRAY_CTX.with(|cell| {
                *cell.borrow_mut() = Some(TrayContext {
                    shared: Arc::clone(&shared),
                    icons,
                    menu_theme,
                });
            });

            let hinstance = unsafe { GetModuleHandleW(None).unwrap_or_default() };
            let class_wide: Vec<u16> = TRAY_WINDOW_CLASS
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();

            let wc = WNDCLASSW {
                lpfnWndProc: Some(tray_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: PCWSTR(class_wide.as_ptr()),
                ..Default::default()
            };
            unsafe {
                let _ = RegisterClassW(&wc);
                let tb = RegisterWindowMessageW(w!("TaskbarCreated"));
                let _ = TASKBAR_CREATED_MSG.set(tb);
            }

            let hwnd = match unsafe {
                CreateWindowExW(
                    Default::default(),
                    PCWSTR(class_wide.as_ptr()),
                    w!("WARDOGS Revive Watcher Tray"),
                    WS_OVERLAPPEDWINDOW,
                    CW_USEDEFAULT,
                    CW_USEDEFAULT,
                    0,
                    0,
                    None,
                    None,
                    Some(hinstance.into()),
                    None,
                )
            } {
                Ok(h) => h,
                Err(e) => {
                    let _ = ready_tx.send(Err(format!("CreateWindowExW (tray) failed: {e}")));
                    return;
                }
            };

            hwnd_raw_thread.store(hwnd.0 as isize, std::sync::atomic::Ordering::Relaxed);
            shared
                .tray_hwnd
                .store(hwnd.0 as isize, std::sync::atomic::Ordering::Relaxed);

            let added = with_tray_ctx(|ctx| {
                let nid = make_nid(
                    hwnd,
                    ctx.icons.get(TrayColor::Grey),
                    "WARDOGS Автовозврат — Запуск...",
                );
                unsafe { Shell_NotifyIconW(NIM_ADD, &nid).as_bool() }
            })
            .unwrap_or(false);

            if !added {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                let _ = ready_tx.send(Err("Shell_NotifyIconW(NIM_ADD) вернул FALSE".to_string()));
                return;
            }

            let _ = ready_tx.send(Ok(()));

            let mut msg = MSG::default();
            unsafe {
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }

            TRAY_CTX.with(|cell| {
                *cell.borrow_mut() = None;
            });
            hwnd_raw_thread.store(0, std::sync::atomic::Ordering::Relaxed);
            shared
                .tray_hwnd
                .store(0, std::sync::atomic::Ordering::Relaxed);
        })
        .map_err(|e| format!("Не удалось запустить поток трея: {e}"))?;

    match ready_rx.recv() {
        Ok(Ok(())) => Ok((TrayHandle { hwnd_raw }, join)),
        Ok(Err(e)) => {
            let _ = join.join();
            Err(e)
        }
        Err(e) => {
            let _ = join.join();
            Err(format!("Поток трея завершился неожиданно: {e}"))
        }
    }
}

unsafe extern "system" fn self_test_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub fn run_tray_self_test() -> Result<(), String> {
    println!("=== Тест системного трея Windows (Shell_NotifyIconW) ===");
    let icons = IconSet::create()?;
    println!("[OK] Созданы 4 иконки статуса 32×32 ARGB в памяти.");

    let hinstance = unsafe { GetModuleHandleW(None).unwrap_or_default() };
    let class_name = w!("WardogsReviveWatcherTraySelfTest");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(self_test_wnd_proc),
        hInstance: hinstance.into(),
        lpszClassName: class_name,
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassW(&wc);
    }

    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            class_name,
            w!("TraySelfTest"),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinstance.into()),
            None,
        )
        .map_err(|e| format!("CreateWindowExW failed: {e}"))?
    };

    let nid_add = make_nid(hwnd, icons.cyan, "WARDOGS Revive Watcher — SelfTest");
    let ok_add = unsafe { Shell_NotifyIconW(NIM_ADD, &nid_add).as_bool() };
    println!("[{}] NIM_ADD", if ok_add { "OK" } else { "FAIL" });

    let nid_mod = make_nid(hwnd, icons.green, "WARDOGS Revive Watcher — SelfTest OK");
    let ok_mod = unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid_mod).as_bool() };
    println!("[{}] NIM_MODIFY (иконка + tooltip)", if ok_mod { "OK" } else { "FAIL" });

    let ok_balloon = show_balloon_raw(
        hwnd,
        icons.green,
        "WARDOGS Revive Watcher — SelfTest OK",
        "WARDOGS Revive Watcher",
        "Самопроверка системного трея выполнена успешно!",
    );
    println!("[{}] NIF_INFO (balloon notification)", if ok_balloon { "OK" } else { "FAIL" });

    std::thread::sleep(std::time::Duration::from_millis(400));

    let nid_del = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        ..Default::default()
    };
    let ok_del = unsafe { Shell_NotifyIconW(NIM_DELETE, &nid_del).as_bool() };
    println!("[{}] NIM_DELETE", if ok_del { "OK" } else { "FAIL" });

    unsafe {
        let _ = DestroyWindow(hwnd);
    }

    if ok_add && ok_mod && ok_balloon && ok_del {
        println!("[RESULT] Трей полностью исправен!");
        Ok(())
    } else {
        Err("Одна из операций Shell_NotifyIconW вернула FALSE".to_string())
    }
}
