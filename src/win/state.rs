use crate::config::{Config, SmartMode};
use crate::detector::HudMetrics;
use crate::win::updater::UpdateCheckState;
use eframe::egui;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use windows::Win32::System::SystemInformation::GetLocalTime;

pub const APP_WINDOW_TITLE: &str = "WARDOGS-Revive";
const MAX_LOG_LINES: usize = 120;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatcherStatus {
    Paused,
    WaitingForGame,
    GameInFocus,
    GameMinimized,
    BlackFrames,
    WatchingBackground,
    ArmedDowned,
    Revived,
    FactionReady,
    Error(String),
}

impl WatcherStatus {
    pub fn tooltip_ru(&self) -> String {
        let state = match self {
            Self::Paused => "На паузе",
            Self::WaitingForGame => "Жду запуска игры",
            Self::GameInFocus => "Ты в игре (0% нагрузки)",
            Self::GameMinimized => "Окно свёрнуто (нужен Alt+Tab)",
            Self::BlackFrames => "Чёрные кадры (нужен Borderless)",
            Self::WatchingBackground => "Слежу за ресом в фоне",
            Self::ArmedDowned => "Ты в ноке — жду подъёма!",
            Self::Revived => "Тебя поднимают!",
            Self::FactionReady => "Матч загружен — выбор фракции!",
            Self::Error(_) => "Ошибка захвата экрана",
        };
        format!("WARDOGS-Revive — {state}")
    }
}

pub fn local_time_hms() -> String {
    let st = unsafe { GetLocalTime() };
    format!("{:02}:{:02}:{:02}", st.wHour, st.wMinute, st.wSecond)
}

pub struct AppState {
    pub config: Config,
    pub config_path: PathBuf,
    pub status: WatcherStatus,
    pub window_title: String,
    pub frame_width: u32,
    pub frame_height: u32,
    pub frames_captured: u64,
    pub effective_poll_ms: u64,
    pub last_metrics: Option<HudMetrics>,
    pub wgc_caps_summary: String,
    pub is_win10_border_limitation: bool,
    pub focus_blocked_hint: bool,
    pub session_revives: u32,
    pub last_game_hwnd: isize,
    pub update_state: UpdateCheckState,
    pub logs: VecDeque<String>,
    pub egui_ctx: Option<egui::Context>,
}

impl AppState {
    pub fn push_log(&mut self, msg: impl Into<String>) {
        let line = format!("[{}] {}", local_time_hms(), msg.into());
        if self.logs.len() >= MAX_LOG_LINES {
            self.logs.pop_front();
        }
        self.logs.push_back(line);
        if let Some(ctx) = &self.egui_ctx {
            ctx.request_repaint();
        }
    }
}

pub struct SharedState {
    pub inner: Mutex<AppState>,
    pub paused: AtomicBool,
    pub stop_requested: AtomicBool,
    pub gui_visible: AtomicBool,
    pub allow_exit: AtomicBool,
    pub shown_tray_tip: AtomicBool,
    pub gui_hwnd: AtomicIsize,
    pub tray_hwnd: AtomicIsize,
}

impl SharedState {
    pub fn new(config: Config, config_path: PathBuf, start_minimized: bool) -> Self {
        let effective_poll_ms = config.poll_interval_ms;
        Self {
            inner: Mutex::new(AppState {
                config,
                config_path,
                status: WatcherStatus::WaitingForGame,
                window_title: String::new(),
                frame_width: 0,
                frame_height: 0,
                frames_captured: 0,
                effective_poll_ms,
                last_metrics: None,
                wgc_caps_summary: String::new(),
                is_win10_border_limitation: false,
                focus_blocked_hint: false,
                session_revives: 0,
                last_game_hwnd: 0,
                update_state: UpdateCheckState::Idle,
                logs: VecDeque::new(),
                egui_ctx: None,
            }),
            paused: AtomicBool::new(false),
            stop_requested: AtomicBool::new(false),
            gui_visible: AtomicBool::new(!start_minimized),
            allow_exit: AtomicBool::new(false),
            shown_tray_tip: AtomicBool::new(false),
            gui_hwnd: AtomicIsize::new(0),
            tray_hwnd: AtomicIsize::new(0),
        }
    }

    pub fn log(&self, msg: impl Into<String>) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.push_log(msg);
        }
    }

    pub fn set_status(&self, status: WatcherStatus) {
        if let Ok(mut guard) = self.inner.lock() {
            if guard.status != status {
                guard.status = status;
                if let Some(ctx) = &guard.egui_ctx {
                    ctx.request_repaint();
                }
            }
        }
    }

    pub fn apply_preset(&self, mode: SmartMode, save: bool) {
        let save_res = if let Ok(mut guard) = self.inner.lock() {
            guard.config.apply_preset(mode);
            guard.push_log(format!("Пресет переключён: {}", mode.title_case_ru()));
            if let Some(ctx) = &guard.egui_ctx {
                ctx.request_repaint();
            }
            if save {
                let path = guard.config_path.clone();
                Some((guard.config.clone(), path))
            } else {
                None
            }
        } else {
            None
        };
        if let Some((cfg, path)) = save_res {
            if let Err(e) = cfg.save(&path) {
                self.log(format!("Ошибка сохранения config.toml: {e}"));
            }
        }
    }

    pub fn increment_session_revives(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.session_revives = guard.session_revives.saturating_add(1);
            if let Some(ctx) = &guard.egui_ctx {
                ctx.request_repaint();
            }
        }
    }

    pub fn toggle_pause(&self) -> bool {
        let prev = self.paused.load(Ordering::Relaxed);
        let next = !prev;
        self.paused.store(next, Ordering::Relaxed);
        if next {
            self.set_status(WatcherStatus::Paused);
            self.log("Отслеживание поставлено на паузу.");
        } else {
            self.set_status(WatcherStatus::WaitingForGame);
            self.log("Отслеживание возобновлено.");
        }
        next
    }

    pub fn save_config(&self) -> Result<(), String> {
        let (cfg, path) = {
            let guard = self
                .inner
                .lock()
                .map_err(|_| "Mutex poisoned".to_string())?;
            (guard.config.clone(), guard.config_path.clone())
        };
        cfg.save(&path)?;
        self.log(format!("Настройки сохранены в {}", path.display()));
        Ok(())
    }

    pub fn request_exit(&self) {
        self.allow_exit.store(true, Ordering::Relaxed);
        self.stop_requested.store(true, Ordering::Relaxed);
        let raw_gui = self.gui_hwnd.load(Ordering::Relaxed);
        if raw_gui != 0 {
            let hwnd = windows::Win32::Foundation::HWND(raw_gui as *mut core::ffi::c_void);
            unsafe {
                // Ensure the hidden winit/eframe window wakes up asynchronously to process close_requested().
                let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindowAsync(
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE,
                );
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    Some(hwnd),
                    windows::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                    windows::Win32::Foundation::WPARAM(0),
                    windows::Win32::Foundation::LPARAM(0),
                );
            }
        }
        let ctx = self.inner.lock().ok().and_then(|g| g.egui_ctx.clone());
        if let Some(c) = ctx {
            c.send_viewport_cmd(egui::ViewportCommand::Close);
            c.request_repaint();
        }
    }
}
