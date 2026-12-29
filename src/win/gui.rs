use crate::config::{ReviveTrigger, SmartMode, SoundProfile, UiLang};
use crate::i18n;
use crate::win::sound::{self, SoundEvent};
use crate::win::state::{SharedState, WatcherStatus, APP_WINDOW_TITLE};
use crate::win::system;
use crate::win::toast::{self, ToastKind};
use crate::win::tray::TrayHandle;
use crate::win::updater::{self, FeedbackKind, UpdateCheckState};
use crate::win::window;
use eframe::egui::{
    self, Align2, Color32, ColorImage, CornerRadius, CursorIcon, FontData, FontDefinitions,
    FontFamily, FontId, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, TextureOptions, Vec2,
};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

// =========================================================================
// Darker WARDOGS Tactical Palette (inspired by in-game UI)
// =========================================================================
const BG_OBSIDIAN: Color32 = Color32::from_rgb(12, 13, 15);
const TOPBAR_BG: Color32 = Color32::from_rgb(16, 17, 20);
const PANEL_BG: Color32 = Color32::from_rgb(21, 22, 26);
const ROW_BG: Color32 = Color32::from_rgb(27, 29, 33);
const ROW_HOVER_BG: Color32 = Color32::from_rgb(35, 38, 44);
const GOLD: Color32 = Color32::from_rgb(229, 169, 26);
const GOLD_BRIGHT: Color32 = Color32::from_rgb(245, 195, 68);
const GOLD_TINT_BG: Color32 = Color32::from_rgb(38, 30, 15);
const EMERALD: Color32 = Color32::from_rgb(34, 197, 94);
const FREQ_CYAN: Color32 = Color32::from_rgb(86, 174, 218);
const ORANGE_ALERT: Color32 = Color32::from_rgb(249, 115, 22);
const RED_ALERT: Color32 = Color32::from_rgb(239, 68, 68);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(43, 46, 52);
const BORDER_HOVER: Color32 = Color32::from_rgb(80, 86, 96);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(240, 241, 244);
const TEXT_MUTED: Color32 = Color32::from_rgb(154, 160, 170);
const TEXT_DIM: Color32 = Color32::from_rgb(104, 110, 120);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Overview,
    Settings,
    Logs,
    Feedback,
}

fn display_font() -> FontFamily {
    FontFamily::Name("display".into())
}

fn display_text(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text)
        .family(display_font())
        .size(size)
        .color(color)
}

fn install_cyrillic_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    const PLAY_REGULAR: &[u8] = include_bytes!("../../assets/fonts/Play-Regular.ttf");
    fonts.font_data.insert(
        "wardogs_ui".to_owned(),
        Arc::new(FontData::from_static(PLAY_REGULAR)),
    );

    const RUSSO_ONE: &[u8] = include_bytes!("../../assets/fonts/RussoOne-Regular.ttf");
    fonts.font_data.insert(
        "wardogs_display".to_owned(),
        Arc::new(FontData::from_static(RUSSO_ONE)),
    );

    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
    prop.insert(0, "wardogs_ui".to_owned());

    let fallback_paths = [
        r"C:\Windows\Fonts\bahnschrift.ttf",
        r"C:\Windows\Fonts\segoeui.ttf",
    ];
    for (i, path) in fallback_paths.iter().enumerate() {
        if let Ok(bytes) = std::fs::read(path) {
            let key = format!("win_fallback_{i}");
            fonts
                .font_data
                .insert(key.clone(), Arc::new(FontData::from_owned(bytes)));
            prop.push(key);
        }
    }

    let display = fonts.families.entry(display_font()).or_default();
    display.push("wardogs_display".to_owned());
    display.push("wardogs_ui".to_owned());

    let mono_paths = [r"C:\Windows\Fonts\consola.ttf", r"C:\Windows\Fonts\cour.ttf"];
    for path in mono_paths {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("win_mono".to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .insert(0, "win_mono".to_owned());
            break;
        }
    }

    ctx.set_fonts(fonts);
}

fn apply_wardogs_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_OBSIDIAN;
    visuals.panel_fill = BG_OBSIDIAN;
    visuals.extreme_bg_color = Color32::from_rgb(10, 11, 13);
    visuals.widgets.noninteractive.bg_fill = PANEL_BG;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.bg_fill = ROW_BG;
    visuals.widgets.inactive.weak_bg_fill = ROW_BG;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(2);
    visuals.widgets.hovered.bg_fill = ROW_HOVER_BG;
    visuals.widgets.hovered.weak_bg_fill = ROW_HOVER_BG;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, GOLD);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(2);
    visuals.widgets.active.bg_fill = GOLD_TINT_BG;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, GOLD_BRIGHT);
    visuals.widgets.active.corner_radius = CornerRadius::same(2);
    visuals.selection.bg_fill = Color32::from_rgb(78, 58, 18);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    ctx.set_style(style);
}

pub struct WatcherApp {
    shared: Arc<SharedState>,
    tray: TrayHandle,
    start_minimized: bool,
    hwnd_captured: bool,
    did_initial_hide: bool,
    active_tab: ActiveTab,
    saved_until: Option<Instant>,
    logo_tex: Option<TextureHandle>,
    fb_kind: FeedbackKind,
    fb_title: String,
    fb_body: String,
    fb_attach_diag: bool,
    fb_sent_until: Option<Instant>,
}

impl WatcherApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        shared: Arc<SharedState>,
        tray: TrayHandle,
        start_minimized: bool,
        initial_tab: ActiveTab,
    ) -> Self {
        install_cyrillic_fonts(&cc.egui_ctx);
        apply_wardogs_theme(&cc.egui_ctx);

        // Load embedded 64x64 RGBA wolf-shield logo as egui texture
        const ICON_64: &[u8] = include_bytes!("../../assets/icon_64x64.rgba");
        let color_img = ColorImage::from_rgba_unmultiplied([64, 64], ICON_64);
        let logo_tex = Some(cc.egui_ctx.load_texture(
            "wardogs_logo",
            color_img,
            TextureOptions::LINEAR,
        ));

        // Sync autostart toggle with actual Windows Registry on launch
        let real_autostart = system::get_autostart_enabled();
        let should_check_updates = if let Ok(mut g) = shared.inner.lock() {
            g.egui_ctx = Some(cc.egui_ctx.clone());
            g.config.autostart_windows = real_autostart;
            g.config.check_updates_on_startup && matches!(g.update_state, UpdateCheckState::Idle)
        } else {
            false
        };
        if should_check_updates {
            updater::spawn_update_check(Arc::clone(&shared), false);
        }

        Self {
            shared,
            tray,
            start_minimized,
            hwnd_captured: false,
            did_initial_hide: false,
            active_tab: initial_tab,
            saved_until: None,
            logo_tex,
            fb_kind: FeedbackKind::Idea,
            fb_title: String::new(),
            fb_body: String::new(),
            fb_attach_diag: true,
            fb_sent_until: None,
        }
    }

    fn hide_to_tray(&self, _ctx: &egui::Context, show_hint: bool) {
        let raw = self.shared.gui_hwnd.load(Ordering::Relaxed);
        if raw != 0 {
            window::hide_gui(windows::Win32::Foundation::HWND(
                raw as *mut core::ffi::c_void,
            ));
        }
        self.shared.gui_visible.store(false, Ordering::Relaxed);
        if show_hint && !self.shared.shown_tray_tip.swap(true, Ordering::Relaxed) {
            self.tray.show_balloon(
                APP_WINDOW_TITLE,
                "Свёрнуто в трей — продолжаю следить за ресом в фоне.",
            );
        }
    }
}

fn status_color(status: &WatcherStatus) -> Color32 {
    match status {
        WatcherStatus::Paused | WatcherStatus::WaitingForGame => TEXT_MUTED,
        WatcherStatus::GameInFocus => Color32::from_rgb(190, 200, 212),
        WatcherStatus::GameMinimized | WatcherStatus::BlackFrames | WatcherStatus::Error(_) => {
            RED_ALERT
        }
        WatcherStatus::WatchingBackground => GOLD,
        WatcherStatus::ArmedDowned => ORANGE_ALERT,
        WatcherStatus::Revived | WatcherStatus::FactionReady => EMERALD,
    }
}

fn draw_corner_brackets(painter: &egui::Painter, rect: Rect, color: Color32, len: f32) {
    let s = Stroke::new(1.2_f32, color);
    // Top-left
    painter.line_segment([rect.left_top(), Pos2::new(rect.left() + len, rect.top())], s);
    painter.line_segment([rect.left_top(), Pos2::new(rect.left(), rect.top() + len)], s);
    // Top-right
    painter.line_segment([rect.right_top(), Pos2::new(rect.right() - len, rect.top())], s);
    painter.line_segment([rect.right_top(), Pos2::new(rect.right(), rect.top() + len)], s);
    // Bottom-left
    painter.line_segment([rect.left_bottom(), Pos2::new(rect.left() + len, rect.bottom())], s);
    painter.line_segment([rect.left_bottom(), Pos2::new(rect.left(), rect.bottom() - len)], s);
    // Bottom-right
    painter.line_segment([rect.right_bottom(), Pos2::new(rect.right() - len, rect.bottom())], s);
    painter.line_segment([rect.right_bottom(), Pos2::new(rect.right(), rect.bottom() - len)], s);
}

fn draw_led_square(ui: &mut egui::Ui, color: Color32, active: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
    let c = rect.center();
    if active {
        let halo = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 55);
        ui.painter()
            .rect_filled(Rect::from_center_size(c, Vec2::splat(10.0)), 1.0, halo);
    }
    ui.painter()
        .rect_filled(Rect::from_center_size(c, Vec2::splat(6.0)), 1.0, color);
}

fn draw_section_header(ui: &mut egui::Ui, title: &str, subtitle: Option<&str>) {
    ui.horizontal_wrapped(|ui| {
        ui.label(display_text("//", 13.8, GOLD));
        ui.label(display_text(title, 13.8, TEXT_PRIMARY));
        if let Some(sub) = subtitle {
            ui.label(RichText::new(sub).size(12.5).color(TEXT_DIM));
        }
    });
}

fn wardogs_tab_button(ui: &mut egui::Ui, label: &str, selected: bool) -> bool {
    let font_id = FontId::new(13.0, display_font());
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        font_id,
        if selected { GOLD_BRIGHT } else { TEXT_MUTED },
    );
    let desired = Vec2::new((galley.size().x + 22.0).max(76.0), 36.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let hovered = resp.hovered();

    if selected {
        // Subtle warm upward gold glow like WARDOGS top navigation bar
        let glow = Color32::from_rgba_unmultiplied(229, 169, 26, 26);
        ui.painter().rect_filled(rect, 0.0, glow);
        let bottom_bar = Rect::from_min_max(
            Pos2::new(rect.left(), rect.bottom() - 3.0),
            rect.right_bottom(),
        );
        ui.painter().rect_filled(bottom_bar, 0.0, GOLD);
    } else {
        if hovered {
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(255, 255, 255, 10));
        }
        let bottom_bar = Rect::from_min_max(
            Pos2::new(rect.left(), rect.bottom() - 2.0),
            rect.right_bottom(),
        );
        ui.painter().rect_filled(
            bottom_bar,
            0.0,
            if hovered { BORDER_HOVER } else { BORDER_SUBTLE },
        );
    }

    let text_col = if selected {
        GOLD_BRIGHT
    } else if hovered {
        TEXT_PRIMARY
    } else {
        TEXT_MUTED
    };
    ui.painter().text(
        rect.center() - Vec2::new(0.0, 1.0),
        Align2::CENTER_CENTER,
        label,
        FontId::new(13.0, display_font()),
        text_col,
    );

    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn wardogs_action_button(ui: &mut egui::Ui, label: &str, accent: bool) -> bool {
    let font_id = FontId::new(12.2, FontFamily::Proportional);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_id.clone(), TEXT_PRIMARY);
    let desired = Vec2::new(galley.size().x + 18.0, 27.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let hovered = resp.hovered();

    let fill = if accent {
        if hovered {
            Color32::from_rgb(58, 45, 18)
        } else {
            GOLD_TINT_BG
        }
    } else if hovered {
        ROW_HOVER_BG
    } else {
        ROW_BG
    };
    let stroke = if accent {
        GOLD
    } else if hovered {
        BORDER_HOVER
    } else {
        BORDER_SUBTLE
    };
    let fg = if accent {
        GOLD_BRIGHT
    } else if hovered {
        TEXT_PRIMARY
    } else {
        Color32::from_rgb(206, 211, 219)
    };

    ui.painter()
        .rect_filled(rect, CornerRadius::same(1), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(1),
        Stroke::new(1.0_f32, stroke),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, font_id, fg);

    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Authentic WARDOGS-style rectangular toggle switch with golden grip-dot thumb (Screenshot 3).
fn draw_wardogs_switch(painter: &egui::Painter, rect: Rect, on: bool, hovered: bool) {
    let bg = if on {
        Color32::from_rgb(48, 35, 12)
    } else {
        Color32::from_rgb(22, 24, 28)
    };
    let border = if on {
        GOLD
    } else if hovered {
        BORDER_HOVER
    } else {
        Color32::from_rgb(76, 82, 92)
    };
    painter.rect_filled(rect, CornerRadius::same(1), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(1),
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );

    let pad = 2.0;
    let thumb_w = (rect.width() * 0.48).round();
    let thumb_rect = if on {
        Rect::from_min_max(
            Pos2::new(rect.right() - pad - thumb_w, rect.top() + pad),
            Pos2::new(rect.right() - pad, rect.bottom() - pad),
        )
    } else {
        Rect::from_min_max(
            Pos2::new(rect.left() + pad, rect.top() + pad),
            Pos2::new(rect.left() + pad + thumb_w, rect.bottom() - pad),
        )
    };
    let thumb_col = if on {
        GOLD
    } else {
        Color32::from_rgb(132, 138, 148)
    };
    painter.rect_filled(thumb_rect, CornerRadius::same(1), thumb_col);

    // Subtle 2x3 grip dots inside thumb (signature WARDOGS switch detail)
    let dot_col = if on {
        Color32::from_rgb(95, 65, 8)
    } else {
        Color32::from_rgb(60, 64, 72)
    };
    let cx = thumb_rect.center().x;
    let cy = thumb_rect.center().y;
    for dx in [-3.0_f32, 0.0, 3.0] {
        for dy in [-2.2_f32, 2.2] {
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(cx + dx, cy + dy), Vec2::splat(1.5)),
                0.0,
                dot_col,
            );
        }
    }
}

fn subtle_freq_bg(base: Color32, freq: Option<(u8, f32)>) -> Color32 {
    if let Some((_, intensity)) = freq {
        let dg = (3.0 + 3.0 * intensity).round() as u8;
        let db = (7.0 + 5.0 * intensity).round() as u8;
        Color32::from_rgb(
            base.r().saturating_sub(1),
            base.g().saturating_add(dg),
            base.b().saturating_add(db),
        )
    } else {
        base
    }
}

/// Draws a crisp, minimal cool-cyan tactical diamond `◆` (no noisy digits, zero confusion with gold ON/OFF switches).
fn draw_freq_badge(painter: &egui::Painter, right_x: f32, cy: f32, intensity: f32) {
    let alpha = (135.0 + 100.0 * intensity).round() as u8;
    let col = Color32::from_rgba_unmultiplied(FREQ_CYAN.r(), FREQ_CYAN.g(), FREQ_CYAN.b(), alpha);
    let dc = Pos2::new(right_x - 5.0, cy);
    let r = 3.6_f32;
    painter.add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(dc.x, dc.y - r),
            Pos2::new(dc.x + r, dc.y),
            Pos2::new(dc.x, dc.y + r),
            Pos2::new(dc.x - r, dc.y),
        ],
        col,
        Stroke::NONE,
    ));
}

fn wardogs_toggle_row(
    ui: &mut egui::Ui,
    label: &str,
    hint: &str,
    value: &mut bool,
    state_on: &str,
    state_off: &str,
    compact: bool,
    freq: Option<(u8, f32)>,
    freq_prefix: &str,
) -> bool {
    let w = ui.available_width();
    let h = 36.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    let hovered = resp.hovered();

    let bg = if hovered {
        ROW_HOVER_BG
    } else {
        subtle_freq_bg(ROW_BG, freq)
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(1), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(1),
        Stroke::new(
            1.0_f32,
            if hovered {
                Color32::from_rgb(66, 72, 82)
            } else if freq.is_some() {
                Color32::from_rgb(44, 62, 76)
            } else {
                Color32::from_rgb(35, 38, 44)
            },
        ),
        egui::StrokeKind::Inside,
    );

    // Left bar is reserved EXCLUSIVELY for ON/OFF state (WARDOGS gold)
    if *value {
        let left_bar = Rect::from_min_max(
            Pos2::new(rect.left(), rect.top() + 1.0),
            Pos2::new(rect.left() + 2.5, rect.bottom() - 1.0),
        );
        ui.painter().rect_filled(left_bar, 0.0, GOLD);
    }

    let switch_w = 42.0;
    let switch_h = 20.0;
    let switch_rect = Rect::from_min_size(
        Pos2::new(
            rect.right() - 12.0 - switch_w,
            rect.center().y - switch_h * 0.5,
        ),
        Vec2::new(switch_w, switch_h),
    );
    draw_wardogs_switch(ui.painter(), switch_rect, *value, hovered);

    // Optional state word + vertical divider on non-compact width (exact Screenshot 3 feel!)
    let label_max_x = if !compact {
        let div_x = (rect.left() + w * 0.56).min(switch_rect.left() - 102.0);
        ui.painter().line_segment(
            [
                Pos2::new(div_x, rect.top() + 8.0),
                Pos2::new(div_x, rect.bottom() - 8.0),
            ],
            Stroke::new(1.0_f32, BORDER_SUBTLE),
        );
        let state_txt = if *value { state_on } else { state_off };
        let state_col = if *value { TEXT_PRIMARY } else { TEXT_DIM };
        ui.painter().text(
            Pos2::new(div_x + 12.0, rect.center().y),
            Align2::LEFT_CENTER,
            state_txt,
            FontId::new(12.2, FontFamily::Proportional),
            state_col,
        );
        div_x - 10.0
    } else {
        switch_rect.left() - 10.0
    };

    // Label (clipped safely so narrow window never overflows)
    let badge_reserve = if let Some((_, intensity)) = freq {
        draw_freq_badge(ui.painter(), label_max_x - 4.0, rect.center().y, intensity);
        18.0
    } else {
        0.0
    };
    let clip = Rect::from_min_max(
        Pos2::new(rect.left() + 12.0, rect.top()),
        Pos2::new((label_max_x - badge_reserve).max(rect.left() + 40.0), rect.bottom()),
    );
    ui.painter().with_clip_rect(clip).text(
        Pos2::new(rect.left() + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(13.2, FontFamily::Proportional),
        if hovered || *value {
            TEXT_PRIMARY
        } else {
            Color32::from_rgb(206, 211, 218)
        },
    );

    let hover_txt = if let Some((share_pct, _)) = freq {
        format!("{hint}\n\n◆ {freq_prefix} {share_pct}%")
    } else {
        hint.to_string()
    };
    let clicked = resp
        .on_hover_text(hover_txt)
        .on_hover_cursor(CursorIcon::PointingHand)
        .clicked();
    if clicked {
        *value = !*value;
    }
    clicked
}

/// Authentic WARDOGS arrow selector row (`◀  VALUE  ▶` + gold indicator pips underneath).
fn wardogs_selector_row(
    ui: &mut egui::Ui,
    label: &str,
    hint: &str,
    options: &[&str],
    selected_idx: usize,
    compact: bool,
    freq: Option<(u8, f32)>,
    freq_prefix: &str,
) -> Option<usize> {
    let w = ui.available_width();
    let h = if compact { 60.0 } else { 40.0 };
    let (rect, row_resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());

    ui.painter()
        .rect_filled(rect, CornerRadius::same(1), subtle_freq_bg(ROW_BG, freq));
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(1),
        Stroke::new(
            1.0_f32,
            if freq.is_some() {
                Color32::from_rgb(44, 62, 76)
            } else {
                Color32::from_rgb(35, 38, 44)
            },
        ),
        egui::StrokeKind::Inside,
    );

    let (ctrl_left, ctrl_right, ctrl_cy) = if compact {
        ui.painter().text(
            Pos2::new(rect.left() + 12.0, rect.top() + 14.0),
            Align2::LEFT_CENTER,
            label,
            FontId::new(12.2, FontFamily::Proportional),
            TEXT_MUTED,
        );
        if let Some((_, intensity)) = freq {
            draw_freq_badge(ui.painter(), rect.right() - 10.0, rect.top() + 14.0, intensity);
        }
        (rect.left() + 10.0, rect.right() - 10.0, rect.top() + 38.0)
    } else {
        let div_x = rect.left() + w * 0.46;
        ui.painter().line_segment(
            [
                Pos2::new(div_x, rect.top() + 8.0),
                Pos2::new(div_x, rect.bottom() - 8.0),
            ],
            Stroke::new(1.0_f32, BORDER_SUBTLE),
        );
        if let Some((_, intensity)) = freq {
            draw_freq_badge(ui.painter(), div_x - 8.0, rect.center().y, intensity);
        }
        let clip_w = if freq.is_some() { div_x - 28.0 } else { div_x - 10.0 };
        let clip = Rect::from_min_max(
            Pos2::new(rect.left() + 12.0, rect.top()),
            Pos2::new(clip_w.max(rect.left() + 40.0), rect.bottom()),
        );
        ui.painter().with_clip_rect(clip).text(
            Pos2::new(rect.left() + 12.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::new(13.2, FontFamily::Proportional),
            TEXT_PRIMARY,
        );
        (div_x + 8.0, rect.right() - 10.0, rect.center().y - 2.0)
    };

    let arrow_w = 26.0;
    let left_rect = Rect::from_center_size(
        Pos2::new(ctrl_left + arrow_w * 0.5, ctrl_cy),
        Vec2::new(arrow_w, 24.0),
    );
    let right_rect = Rect::from_center_size(
        Pos2::new(ctrl_right - arrow_w * 0.5, ctrl_cy),
        Vec2::new(arrow_w, 24.0),
    );

    let left_resp = ui
        .interact(left_rect, ui.id().with(label).with("prev"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let right_resp = ui
        .interact(right_rect, ui.id().with(label).with("next"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);

    // Draw crisp geometric vector arrows (never depends on font glyphs!)
    let lc = left_rect.center();
    let lcol = if left_resp.hovered() { GOLD_BRIGHT } else { TEXT_PRIMARY };
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(lc.x - 4.0, lc.y),
            Pos2::new(lc.x + 3.0, lc.y - 4.5),
            Pos2::new(lc.x + 3.0, lc.y + 4.5),
        ],
        lcol,
        Stroke::NONE,
    ));
    let rc = right_rect.center();
    let rcol = if right_resp.hovered() { GOLD_BRIGHT } else { TEXT_PRIMARY };
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(rc.x + 4.0, rc.y),
            Pos2::new(rc.x - 3.0, rc.y - 4.5),
            Pos2::new(rc.x - 3.0, rc.y + 4.5),
        ],
        rcol,
        Stroke::NONE,
    ));

    let cur_text = options.get(selected_idx).copied().unwrap_or("");
    let text_cx = (left_rect.right() + right_rect.left()) * 0.5;
    ui.painter().text(
        Pos2::new(text_cx, ctrl_cy),
        Align2::CENTER_CENTER,
        cur_text,
        FontId::new(12.6, FontFamily::Proportional),
        GOLD_BRIGHT,
    );

    // Signature WARDOGS little indicator pips under the value
    let count = options.len();
    if count > 1 {
        let pip_w = 5.0;
        let gap = 4.0;
        let total_w = count as f32 * pip_w + (count - 1) as f32 * gap;
        let start_x = text_cx - total_w * 0.5;
        let pip_y = ctrl_cy + 11.0;
        for i in 0..count {
            let pr = Rect::from_min_size(
                Pos2::new(start_x + i as f32 * (pip_w + gap), pip_y),
                Vec2::new(pip_w, 3.0),
            );
            ui.painter().rect_filled(
                pr,
                0.0,
                if i == selected_idx { GOLD } else { BORDER_HOVER },
            );
        }
    }

    let hover_txt = if let Some((share_pct, _)) = freq {
        format!("{hint}\n\n◆ {freq_prefix} {share_pct}%")
    } else {
        hint.to_string()
    };
    row_resp.on_hover_text(hover_txt);

    if left_resp.clicked() {
        Some(if selected_idx == 0 {
            options.len().saturating_sub(1)
        } else {
            selected_idx - 1
        })
    } else if right_resp.clicked() {
        Some((selected_idx + 1) % options.len().max(1))
    } else {
        None
    }
}

/// Authentic WARDOGS volume slider row (thin gold-filled track + crisp vertical white thumb).
fn wardogs_volume_row(ui: &mut egui::Ui, label: &str, volume: &mut u8, compact: bool) -> bool {
    let w = ui.available_width();
    let h = if compact { 56.0 } else { 38.0 };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());

    ui.painter()
        .rect_filled(rect, CornerRadius::same(1), ROW_BG);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(1),
        Stroke::new(1.0_f32, Color32::from_rgb(35, 38, 44)),
        egui::StrokeKind::Inside,
    );

    let (track_left, track_right, track_cy) = if compact {
        ui.painter().text(
            Pos2::new(rect.left() + 12.0, rect.top() + 14.0),
            Align2::LEFT_CENTER,
            format!("{label}: {}%", *volume),
            FontId::new(12.5, FontFamily::Proportional),
            TEXT_PRIMARY,
        );
        (rect.left() + 14.0, rect.right() - 14.0, rect.top() + 38.0)
    } else {
        let div_x = rect.left() + w * 0.46;
        ui.painter().line_segment(
            [
                Pos2::new(div_x, rect.top() + 8.0),
                Pos2::new(div_x, rect.bottom() - 8.0),
            ],
            Stroke::new(1.0_f32, BORDER_SUBTLE),
        );
        ui.painter().text(
            Pos2::new(rect.left() + 12.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::new(13.2, FontFamily::Proportional),
            TEXT_PRIMARY,
        );
        ui.painter().text(
            Pos2::new(div_x + 12.0, rect.center().y),
            Align2::LEFT_CENTER,
            format!("{}%", *volume),
            FontId::new(13.0, FontFamily::Monospace),
            TEXT_PRIMARY,
        );
        (div_x + 60.0, rect.right() - 16.0, rect.center().y)
    };

    let hit_rect = Rect::from_min_max(
        Pos2::new(track_left - 6.0, track_cy - 12.0),
        Pos2::new(track_right + 6.0, track_cy + 12.0),
    );
    let resp = ui
        .interact(hit_rect, ui.id().with("wardogs_vol_slider"), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::PointingHand);

    let mut changed = false;
    if (resp.dragged() || resp.clicked()) && track_right > track_left {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - track_left) / (track_right - track_left)).clamp(0.0, 1.0);
            let next = (20.0 + t * 80.0).round() as u8;
            if next != *volume {
                *volume = next;
                changed = true;
            }
        }
    }

    let frac = ((*volume as f32 - 20.0) / 80.0).clamp(0.0, 1.0);
    let thumb_x = track_left + frac * (track_right - track_left);

    let track_bg = Rect::from_min_max(
        Pos2::new(track_left, track_cy - 1.5),
        Pos2::new(track_right, track_cy + 1.5),
    );
    ui.painter()
        .rect_filled(track_bg, 0.0, Color32::from_rgb(56, 60, 68));

    let track_fill = Rect::from_min_max(
        Pos2::new(track_left, track_cy - 1.5),
        Pos2::new(thumb_x, track_cy + 1.5),
    );
    ui.painter().rect_filled(track_fill, 0.0, GOLD);

    // Crisp vertical white rectangular thumb (exact Screenshot 3 slider thumb!)
    let thumb = Rect::from_center_size(Pos2::new(thumb_x, track_cy), Vec2::new(5.0, 14.0));
    ui.painter().rect_filled(thumb, 0.0, TEXT_PRIMARY);

    changed
}

fn draw_anchor_pill(ui: &mut egui::Ui, label: &str, active: bool) {
    let (bg, border, text) = if active {
        (GOLD_TINT_BG, GOLD, GOLD_BRIGHT)
    } else {
        (Color32::from_rgb(24, 26, 30), BORDER_SUBTLE, TEXT_DIM)
    };
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(1))
        .inner_margin(egui::Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(11.8).color(text));
        });
}

fn draw_sensor_tile(
    ui: &mut egui::Ui,
    title: &str,
    value: &str,
    accent: Color32,
    active: bool,
    hint: &str,
) {
    let border = if active { accent } else { BORDER_SUBTLE };
    let resp = egui::Frame::new()
        .fill(ROW_BG)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(1))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(48.0);
            ui.label(RichText::new(title).size(11.8).color(TEXT_DIM));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                draw_led_square(ui, accent, active);
                ui.label(
                    RichText::new(value)
                        .size(13.5)
                        .color(if active { accent } else { TEXT_PRIMARY }),
                );
            });
        })
        .response;
    resp.on_hover_text(hint);
}

fn draw_preset_card(
    ui: &mut egui::Ui,
    lang: UiLang,
    mode: SmartMode,
    selected: bool,
    has_saved_custom: bool,
    min_h: f32,
) -> bool {
    let is_custom = mode == SmartMode::Custom;
    let s = i18n::tr(lang);
    let fill = if selected { GOLD_TINT_BG } else { ROW_BG };
    let stroke = if selected {
        Stroke::new(1.2_f32, GOLD)
    } else {
        Stroke::new(1.0_f32, BORDER_SUBTLE)
    };

    let frame_resp = egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(1))
        .inner_margin(egui::Margin::symmetric(10, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(min_h);

            ui.horizontal(|ui| {
                let title_col = if selected { GOLD_BRIGHT } else { TEXT_PRIMARY };
                ui.label(display_text(i18n::preset_label(lang, mode), 12.6, title_col));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (b_bg, b_stroke, b_txt, badge_text) = if selected {
                        (
                            Color32::from_rgb(66, 48, 12),
                            GOLD,
                            GOLD_BRIGHT,
                            i18n::preset_badge(lang, mode),
                        )
                    } else if is_custom && has_saved_custom {
                        (
                            Color32::from_rgb(36, 32, 20),
                            Color32::from_rgb(138, 108, 36),
                            GOLD_BRIGHT,
                            s.custom_saved_badge,
                        )
                    } else if is_custom {
                        (
                            Color32::from_rgb(26, 28, 34),
                            BORDER_SUBTLE,
                            TEXT_DIM,
                            i18n::preset_badge(lang, mode),
                        )
                    } else {
                        (
                            Color32::from_rgb(22, 24, 28),
                            BORDER_SUBTLE,
                            TEXT_MUTED,
                            i18n::preset_badge(lang, mode),
                        )
                    };
                    egui::Frame::new()
                        .fill(b_bg)
                        .stroke(Stroke::new(1.0_f32, b_stroke))
                        .corner_radius(CornerRadius::same(1))
                        .inner_margin(egui::Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(RichText::new(badge_text).size(10.5).color(b_txt));
                        });
                });
            });

            ui.add_space(4.0);
            let desc_text = if is_custom && has_saved_custom {
                s.custom_saved_desc
            } else {
                i18n::preset_desc(lang, mode)
            };
            ui.add(
                egui::Label::new(
                    RichText::new(desc_text)
                        .size(12.4)
                        .color(if selected {
                            Color32::from_rgb(224, 228, 234)
                        } else {
                            TEXT_MUTED
                        }),
                )
                .wrap(),
            );
        });

    let rect = frame_resp.response.rect;
    if selected {
        let top_bar = Rect::from_min_max(rect.left_top(), Pos2::new(rect.right(), rect.top() + 2.5));
        ui.painter().rect_filled(top_bar, 0.0, GOLD);
    }

    let click = ui
        .interact(
            rect,
            ui.id().with("preset_card").with(mode.menu_id()),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);

    if click.hovered() && !selected {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(1),
            Stroke::new(1.0_f32, BORDER_HOVER),
            egui::StrokeKind::Inside,
        );
    }
    click.clicked()
}

impl eframe::App for WatcherApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.shared.allow_exit.load(Ordering::Relaxed) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        if !self.hwnd_captured {
            if let Some(hwnd) = window::find_own_window_by_title(APP_WINDOW_TITLE) {
                self.shared.gui_hwnd.store(hwnd.0 as isize, Ordering::Relaxed);
                self.hwnd_captured = true;
                system::enable_dark_titlebar(hwnd);
                if self.start_minimized && !self.did_initial_hide {
                    self.did_initial_hide = true;
                    self.hide_to_tray(ctx, false);
                }
            }
        }

        if ctx.input(|i| i.viewport().close_requested()) {
            let minimize = self
                .shared
                .inner
                .lock()
                .map(|g| g.config.minimize_to_tray)
                .unwrap_or(true);
            if minimize && !self.shared.allow_exit.load(Ordering::Relaxed) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.hide_to_tray(ctx, true);
            }
        }

        ctx.request_repaint_after(Duration::from_millis(250));

        let (
            mut cfg,
            status,
            win_title,
            fw,
            fh,
            eff_poll,
            metrics,
            is_win10_border,
            focus_blocked_hint,
            session_revives,
            last_game_hwnd,
            update_state,
            logs,
        ) = {
            let g = self.shared.inner.lock().unwrap();
            (
                g.config.clone(),
                g.status.clone(),
                g.window_title.clone(),
                g.frame_width,
                g.frame_height,
                g.effective_poll_ms,
                g.last_metrics,
                g.is_win10_border_limitation,
                g.focus_blocked_hint,
                g.session_revives,
                g.last_game_hwnd,
                g.update_state.clone(),
                g.logs.iter().cloned().collect::<Vec<_>>(),
            )
        };
        let paused = self.shared.paused.load(Ordering::Relaxed);
        let lang = cfg.language;
        let s = i18n::tr(lang);
        let mut behavior_changed = false;
        let mut app_cfg_changed = false;

        // =================================================================
        // TOP WARDOGS NAVIGATION BAR
        // =================================================================
        egui::TopBottomPanel::top("wardogs_topbar")
            .frame(
                egui::Frame::new()
                    .fill(TOPBAR_BG)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin {
                        left: 12,
                        right: 12,
                        top: 4,
                        bottom: 0,
                    }),
            )
            .show(ctx, |ui| {
                let avail_w = ui.available_width();
                let stacked_topbar = avail_w < 610.0;
                let pause_lbl = if paused { s.btn_resume } else { s.btn_pause };

                if stacked_topbar {
                    ui.horizontal(|ui| {
                        if let Some(tex) = &self.logo_tex {
                            ui.add(egui::Image::new((tex.id(), Vec2::splat(22.0))));
                        }
                        ui.label(display_text("WARDOGS", 13.5, TEXT_PRIMARY));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if wardogs_action_button(ui, s.btn_to_tray, false) {
                                self.hide_to_tray(ctx, true);
                            }
                            if wardogs_action_button(ui, pause_lbl, paused) {
                                self.shared.toggle_pause();
                                self.tray.refresh_status();
                            }
                        });
                    });
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        if wardogs_tab_button(
                            ui,
                            s.tab_overview,
                            self.active_tab == ActiveTab::Overview,
                        ) {
                            self.active_tab = ActiveTab::Overview;
                        }
                        if wardogs_tab_button(
                            ui,
                            s.tab_settings,
                            self.active_tab == ActiveTab::Settings,
                        ) {
                            self.active_tab = ActiveTab::Settings;
                        }
                        if wardogs_tab_button(ui, s.tab_logs, self.active_tab == ActiveTab::Logs) {
                            self.active_tab = ActiveTab::Logs;
                        }
                        if wardogs_tab_button(
                            ui,
                            s.tab_feedback,
                            self.active_tab == ActiveTab::Feedback,
                        ) {
                            self.active_tab = ActiveTab::Feedback;
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        if let Some(tex) = &self.logo_tex {
                            ui.add(egui::Image::new((tex.id(), Vec2::splat(26.0))));
                        }
                        ui.add_space(2.0);
                        ui.label(display_text("WARDOGS", 14.5, TEXT_PRIMARY));
                        ui.add_space(8.0);

                        if wardogs_tab_button(
                            ui,
                            s.tab_overview,
                            self.active_tab == ActiveTab::Overview,
                        ) {
                            self.active_tab = ActiveTab::Overview;
                        }
                        if wardogs_tab_button(
                            ui,
                            s.tab_settings,
                            self.active_tab == ActiveTab::Settings,
                        ) {
                            self.active_tab = ActiveTab::Settings;
                        }
                        if wardogs_tab_button(ui, s.tab_logs, self.active_tab == ActiveTab::Logs) {
                            self.active_tab = ActiveTab::Logs;
                        }
                        if wardogs_tab_button(
                            ui,
                            s.tab_feedback,
                            self.active_tab == ActiveTab::Feedback,
                        ) {
                            self.active_tab = ActiveTab::Feedback;
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if wardogs_action_button(ui, s.btn_to_tray, false) {
                                self.hide_to_tray(ctx, true);
                            }
                            if wardogs_action_button(ui, pause_lbl, paused) {
                                self.shared.toggle_pause();
                                self.tray.refresh_status();
                            }
                            if avail_w >= 720.0 {
                                egui::Frame::new()
                                    .fill(Color32::from_rgb(13, 14, 17))
                                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                    .corner_radius(CornerRadius::same(1))
                                    .inner_margin(egui::Margin::symmetric(8, 4))
                                    .show(ui, |ui| {
                                        ui.with_layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(s.counter_revives)
                                                        .size(11.5)
                                                        .color(TEXT_DIM),
                                                );
                                                ui.label(
                                                    RichText::new(session_revives.to_string())
                                                        .monospace()
                                                        .size(12.5)
                                                        .color(GOLD_BRIGHT),
                                                );
                                            },
                                        );
                                    })
                                    .response
                                    .on_hover_text(s.counter_revives_hint);
                            }
                        });
                    });
                }
            });

        // =================================================================
        // CENTRAL ADAPTIVE CONTENT
        // =================================================================
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG_OBSIDIAN).inner_margin(12.0))
            .show(ctx, |ui| {
                let avail_w = ui.available_width();
                let compact = avail_w < 490.0;

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // Subtle in-app update reminder banner (only if newer GitHub release is available & not dismissed)
                        if let UpdateCheckState::Available(ref info) = update_state {
                            if cfg.dismissed_update_tag.as_deref() != Some(info.tag.as_str()) {
                                egui::Frame::new()
                                    .fill(GOLD_TINT_BG)
                                    .stroke(Stroke::new(1.0_f32, GOLD))
                                    .corner_radius(CornerRadius::same(1))
                                    .inner_margin(egui::Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(display_text(
                                                format!("// {} {}", s.upd_available, info.tag),
                                                12.4,
                                                GOLD_BRIGHT,
                                            ));
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if wardogs_action_button(ui, "×", false) {
                                                        cfg.dismissed_update_tag =
                                                            Some(info.tag.clone());
                                                        app_cfg_changed = true;
                                                    }
                                                    if wardogs_action_button(ui, s.upd_notes, false)
                                                    {
                                                        updater::open_url_in_browser(
                                                            &info.html_url,
                                                        );
                                                    }
                                                    if wardogs_action_button(
                                                        ui,
                                                        s.upd_download,
                                                        true,
                                                    ) {
                                                        updater::open_url_in_browser(
                                                            &info.download_url,
                                                        );
                                                    }
                                                },
                                            );
                                        });
                                        if !info.summary_lines.is_empty() {
                                            ui.add_space(4.0);
                                            for line in &info.summary_lines {
                                                ui.label(
                                                    RichText::new(format!("• {line}"))
                                                        .size(12.0)
                                                        .color(Color32::from_rgb(220, 224, 232)),
                                                );
                                            }
                                        }
                                    });
                                ui.add_space(8.0);
                            }
                        }

                        match self.active_tab {
                        // -------------------------------------------------
                        // TAB 1: ОБЗОР (Status + 6 Presets + 4 Sensors)
                        // -------------------------------------------------
                        ActiveTab::Overview => {
                            // 1. Hero Status Card with corner brackets
                            let col = status_color(&status);
                            let hero_resp = egui::Frame::new()
                                .fill(PANEL_BG)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(1))
                                .inner_margin(egui::Margin::symmetric(12, 10))
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        draw_led_square(
                                            ui,
                                            col,
                                            matches!(
                                                status,
                                                WatcherStatus::WatchingBackground
                                                    | WatcherStatus::ArmedDowned
                                                    | WatcherStatus::Revived
                                                    | WatcherStatus::FactionReady
                                                    | WatcherStatus::BlackFrames
                                            ),
                                        );
                                        ui.label(display_text(
                                            i18n::status_label(lang, &status),
                                            13.5,
                                            col,
                                        ));
                                    });

                                    if focus_blocked_hint {
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new(format!("⚠ {}", s.focus_blocked_hint))
                                                .size(11.8)
                                                .color(ORANGE_ALERT),
                                        );
                                    }

                                    ui.add_space(6.0);
                                    ui.horizontal_wrapped(|ui| {
                                        let (g_bg, g_stroke, g_txt, g_lbl) = if win_title.is_empty()
                                        {
                                            (
                                                Color32::from_rgb(26, 28, 32),
                                                BORDER_SUBTLE,
                                                TEXT_MUTED,
                                                s.game_not_running.to_string(),
                                            )
                                        } else {
                                            (
                                                Color32::from_rgb(16, 42, 26),
                                                EMERALD,
                                                Color32::from_rgb(134, 239, 172),
                                                format!(
                                                    "{} {}",
                                                    s.game_prefix,
                                                    win_title.trim().to_uppercase()
                                                ),
                                            )
                                        };
                                        egui::Frame::new()
                                            .fill(g_bg)
                                            .stroke(Stroke::new(1.0_f32, g_stroke))
                                            .corner_radius(CornerRadius::same(1))
                                            .inner_margin(egui::Margin::symmetric(7, 2))
                                            .show(ui, |ui| {
                                                ui.label(RichText::new(g_lbl).size(11.5).color(g_txt));
                                            });

                                        egui::Frame::new()
                                            .fill(GOLD_TINT_BG)
                                            .stroke(Stroke::new(1.0_f32, GOLD))
                                            .corner_radius(CornerRadius::same(1))
                                            .inner_margin(egui::Margin::symmetric(7, 2))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} {}",
                                                        s.preset_prefix,
                                                        i18n::preset_label(lang, cfg.smart_mode)
                                                    ))
                                                    .size(11.5)
                                                    .color(GOLD_BRIGHT),
                                                );
                                            });

                                        if compact {
                                            egui::Frame::new()
                                                .fill(ROW_BG)
                                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                                .corner_radius(CornerRadius::same(1))
                                                .inner_margin(egui::Margin::symmetric(7, 2))
                                                .show(ui, |ui| {
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{} {session_revives}",
                                                            s.counter_revives
                                                        ))
                                                        .size(11.5)
                                                        .color(TEXT_MUTED),
                                                    );
                                                });
                                        }

                                        if is_win10_border {
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new("WIN 10 ?")
                                                            .size(11.5)
                                                            .color(TEXT_DIM),
                                                    )
                                                    .on_hover_text(s.win10_hint);
                                                },
                                            );
                                        }
                                    });
                                });
                            draw_corner_brackets(
                                ui.painter(),
                                hero_resp.response.rect,
                                Color32::from_rgb(95, 76, 30),
                                7.0,
                            );

                            ui.add_space(12.0);

                            // 2. Adaptive Presets Grid (5 built-in + 6th Custom)
                            draw_section_header(ui, s.sec_modes, Some(s.sec_modes_sub));
                            ui.add_space(5.0);

                            let preset_cols = if avail_w >= 760.0 {
                                3
                            } else if avail_w >= 470.0 {
                                2
                            } else {
                                1
                            };
                            let min_card_h = if preset_cols == 3 { 92.0 } else { 84.0 };

                            let has_saved_custom = cfg.has_saved_custom_preset();
                            for chunk in SmartMode::ALL.chunks(preset_cols) {
                                if preset_cols == 1 {
                                    for &mode in chunk {
                                        if draw_preset_card(
                                            ui,
                                            lang,
                                            mode,
                                            cfg.smart_mode == mode,
                                            has_saved_custom,
                                            min_card_h,
                                        ) {
                                            if mode == SmartMode::Custom
                                                && (!has_saved_custom
                                                    || cfg.smart_mode == SmartMode::Custom)
                                            {
                                                self.active_tab = ActiveTab::Settings;
                                            } else {
                                                cfg.apply_preset(mode);
                                                self.shared.apply_preset(mode, true);
                                                self.tray.refresh_status();
                                                self.saved_until =
                                                    Some(Instant::now() + Duration::from_secs(2));
                                            }
                                        }
                                        ui.add_space(6.0);
                                    }
                                } else {
                                    ui.columns(preset_cols, |cols| {
                                        for (idx, &mode) in chunk.iter().enumerate() {
                                            if draw_preset_card(
                                                &mut cols[idx],
                                                lang,
                                                mode,
                                                cfg.smart_mode == mode,
                                                has_saved_custom,
                                                min_card_h,
                                            ) {
                                                if mode == SmartMode::Custom
                                                    && (!has_saved_custom
                                                        || cfg.smart_mode == SmartMode::Custom)
                                                {
                                                    self.active_tab = ActiveTab::Settings;
                                                } else {
                                                    cfg.apply_preset(mode);
                                                    self.shared.apply_preset(mode, true);
                                                    self.tray.refresh_status();
                                                    self.saved_until = Some(
                                                        Instant::now() + Duration::from_secs(2),
                                                    );
                                                }
                                            }
                                        }
                                    });
                                    ui.add_space(6.0);
                                }
                            }

                            ui.add_space(8.0);

                            // 3. Adaptive Live Sensors Panel
                            egui::Frame::new()
                                .fill(PANEL_BG)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(1))
                                .inner_margin(egui::Margin::same(12))
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        draw_section_header(ui, s.sec_sensors, None);
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                let meta = if fw > 0 {
                                                    if let Some(ar) = crate::roi::aspect_label(fw, fh)
                                                    {
                                                        format!(
                                                            "{fw}×{fh} ({ar}) • {:.1} {}",
                                                            eff_poll as f32 / 1000.0,
                                                            s.poll_unit
                                                        )
                                                    } else {
                                                        format!(
                                                            "{fw}×{fh} • {:.1} {}",
                                                            eff_poll as f32 / 1000.0,
                                                            s.poll_unit
                                                        )
                                                    }
                                                } else {
                                                    format!(
                                                        "{} {:.1} {}",
                                                        s.poll_prefix,
                                                        eff_poll as f32 / 1000.0,
                                                        s.poll_unit
                                                    )
                                                };
                                                ui.label(
                                                    RichText::new(meta)
                                                        .monospace()
                                                        .size(11.8)
                                                        .color(TEXT_DIM),
                                                );
                                            },
                                        );
                                    });

                                    ui.add_space(8.0);

                                    if let Some(m) = metrics {
                                        let match_val = if m.in_match {
                                            s.sensor_in_match
                                        } else {
                                            s.sensor_in_menu
                                        };
                                        let match_col =
                                            if m.in_match { EMERALD } else { TEXT_MUTED };

                                        let vig_val = if m.top_black_vignette {
                                            s.sensor_knock_dark
                                        } else {
                                            s.sensor_normal_screen
                                        };
                                        let vig_col = if m.top_black_vignette {
                                            ORANGE_ALERT
                                        } else {
                                            TEXT_MUTED
                                        };

                                        let (rev_val, rev_col, rev_on) = if m.is_reviving_green {
                                            (s.sensor_reviving_now, EMERALD, true)
                                        } else if m.is_defib_alive_frame {
                                            (s.sensor_on_feet, EMERALD, true)
                                        } else if m.is_downed_frame {
                                            (s.sensor_downed_wait, GOLD, true)
                                        } else {
                                            (s.sensor_waiting, TEXT_MUTED, false)
                                        };

                                        let draw_anchors_tile = |ui: &mut egui::Ui| {
                                            let enough = m.downed_anchors >= 2;
                                            let border = if enough { GOLD } else { BORDER_SUBTLE };
                                            egui::Frame::new()
                                                .fill(ROW_BG)
                                                .stroke(Stroke::new(1.0_f32, border))
                                                .corner_radius(CornerRadius::same(1))
                                                .inner_margin(egui::Margin::symmetric(10, 8))
                                                .show(ui, |ui| {
                                                    ui.set_width(ui.available_width());
                                                    ui.set_min_height(48.0);
                                                    ui.horizontal(|ui| {
                                                        ui.label(
                                                            RichText::new(s.sensor_anchors)
                                                                .size(11.8)
                                                                .color(TEXT_DIM),
                                                        );
                                                        ui.with_layout(
                                                            egui::Layout::right_to_left(
                                                                egui::Align::Center,
                                                            ),
                                                            |ui| {
                                                                ui.label(
                                                                    RichText::new(format!(
                                                                        "{} {}",
                                                                        m.downed_anchors,
                                                                        s.sensor_of_3
                                                                    ))
                                                                    .size(11.5)
                                                                    .color(if enough {
                                                                        GOLD_BRIGHT
                                                                    } else {
                                                                        TEXT_DIM
                                                                    }),
                                                                );
                                                            },
                                                        );
                                                    });
                                                    ui.add_space(4.0);
                                                    ui.horizontal(|ui| {
                                                        draw_anchor_pill(ui, "[B]", m.has_b_badge);
                                                        draw_anchor_pill(
                                                            ui,
                                                            "BAR",
                                                            m.has_ryadom_bar,
                                                        );
                                                        draw_anchor_pill(
                                                            ui,
                                                            "000 ♥",
                                                            m.has_zero_hp_heart,
                                                        );
                                                    });
                                                })
                                                .response
                                                .on_hover_text(s.sensor_anchors_hint);
                                        };

                                        if compact {
                                            draw_sensor_tile(
                                                ui,
                                                s.sensor_state,
                                                match_val,
                                                match_col,
                                                m.in_match,
                                                s.sensor_state_hint,
                                            );
                                            ui.add_space(5.0);
                                            draw_sensor_tile(
                                                ui,
                                                s.sensor_knock_screen,
                                                vig_val,
                                                vig_col,
                                                m.top_black_vignette,
                                                s.sensor_knock_hint,
                                            );
                                            ui.add_space(5.0);
                                            draw_anchors_tile(ui);
                                            ui.add_space(5.0);
                                            draw_sensor_tile(
                                                ui,
                                                s.sensor_revive,
                                                rev_val,
                                                rev_col,
                                                rev_on,
                                                s.sensor_revive_hint,
                                            );
                                        } else {
                                            ui.columns(2, |cols| {
                                                draw_sensor_tile(
                                                    &mut cols[0],
                                                    s.sensor_state,
                                                    match_val,
                                                    match_col,
                                                    m.in_match,
                                                    s.sensor_state_hint,
                                                );
                                                draw_sensor_tile(
                                                    &mut cols[1],
                                                    s.sensor_knock_screen,
                                                    vig_val,
                                                    vig_col,
                                                    m.top_black_vignette,
                                                    s.sensor_knock_hint,
                                                );
                                            });
                                            ui.add_space(6.0);
                                            ui.columns(2, |cols| {
                                                draw_anchors_tile(&mut cols[0]);
                                                draw_sensor_tile(
                                                    &mut cols[1],
                                                    s.sensor_revive,
                                                    rev_val,
                                                    rev_col,
                                                    rev_on,
                                                    s.sensor_revive_hint,
                                                );
                                            });
                                        }
                                    } else {
                                        egui::Frame::new()
                                            .fill(ROW_BG)
                                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                            .corner_radius(CornerRadius::same(1))
                                            .inner_margin(egui::Margin::symmetric(12, 12))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.label(
                                                    RichText::new(s.sensor_idle_note)
                                                        .size(12.8)
                                                        .color(TEXT_MUTED),
                                                );
                                            });
                                    }
                                });
                        }

                        // -------------------------------------------------
                        // TAB 2: НАСТРОЙКИ (Authentic WARDOGS Settings Style)
                        // -------------------------------------------------
                        ActiveTab::Settings => {
                            // Active preset sync bar
                            egui::Frame::new()
                                .fill(GOLD_TINT_BG)
                                .stroke(Stroke::new(1.0_f32, GOLD))
                                .corner_radius(CornerRadius::same(1))
                                .inner_margin(egui::Margin::symmetric(12, 8))
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(display_text(
                                            format!(
                                                "{} {}",
                                                s.active_preset,
                                                i18n::preset_label(lang, cfg.smart_mode)
                                            ),
                                            12.4,
                                            GOLD_BRIGHT,
                                        ));
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if wardogs_action_button(ui, s.btn_default, false) {
                                                    cfg.apply_preset(SmartMode::SmartAuto);
                                                    behavior_changed = true;
                                                }
                                                if let Some(until) = self.saved_until {
                                                    if Instant::now() < until {
                                                        ui.label(
                                                            RichText::new(s.saved_ok)
                                                                .size(12.0)
                                                                .color(EMERALD),
                                                        );
                                                    }
                                                }
                                            },
                                        );
                                    });
                                    ui.add_space(3.0);
                                    ui.label(
                                        RichText::new(if cfg.smart_mode == SmartMode::Custom {
                                            s.banner_custom_desc
                                        } else {
                                            s.banner_preset_desc
                                        })
                                        .size(12.2)
                                        .color(TEXT_MUTED),
                                    );
                                });

                            ui.add_space(8.0);

                            // Language selector right at the top so EN/DE/UK users find it instantly
                            let lang_idx = UiLang::ALL
                                .iter()
                                .position(|&l| l == cfg.language)
                                .unwrap_or(0);
                            let lang_labels = [
                                UiLang::En.label(),
                                UiLang::Ru.label(),
                                UiLang::De.label(),
                                UiLang::Uk.label(),
                            ];
                            if let Some(next) = wardogs_selector_row(
                                ui,
                                s.opt_language,
                                s.opt_language_hint,
                                &lang_labels,
                                lang_idx,
                                compact,
                                None,
                                s.freq_toggle_tooltip,
                            ) {
                                cfg.language = UiLang::ALL[next];
                                app_cfg_changed = true;
                            }

                            ui.add_space(10.0);

                            // Section A: Поведение при поднятии
                            draw_section_header(ui, s.sec_behavior, None);
                            ui.add_space(4.0);

                            let trig_idx = match cfg.revive_trigger {
                                ReviveTrigger::AnyStart => 0,
                                ReviveTrigger::FullReviveOnly => 1,
                            };
                            let trig_labels = [
                                i18n::trigger_label(lang, ReviveTrigger::AnyStart),
                                i18n::trigger_label(lang, ReviveTrigger::FullReviveOnly),
                            ];
                            if let Some(next) = wardogs_selector_row(
                                ui,
                                s.opt_trigger,
                                s.opt_trigger_hint,
                                &trig_labels,
                                trig_idx,
                                compact,
                                cfg.manual_toggle_highlight("revive_trigger"),
                                s.freq_toggle_tooltip,
                            ) {
                                cfg.revive_trigger = ReviveTrigger::ALL[next];
                                cfg.record_manual_toggle("revive_trigger");
                                behavior_changed = true;
                            }
                            ui.add_space(3.0);

                            let poll_idx = if cfg.poll_interval_ms >= 500 { 1 } else { 0 };
                            if let Some(next) = wardogs_selector_row(
                                ui,
                                s.opt_poll,
                                s.opt_poll_hint,
                                &[s.poll_normal, s.poll_eco],
                                poll_idx,
                                compact,
                                cfg.manual_toggle_highlight("poll_interval_ms"),
                                s.freq_toggle_tooltip,
                            ) {
                                cfg.poll_interval_ms = if next == 1 { 600 } else { 300 };
                                cfg.record_manual_toggle("poll_interval_ms");
                                behavior_changed = true;
                            }
                            ui.add_space(3.0);

                            let h_focus = cfg.manual_toggle_highlight("bring_to_front");
                            if wardogs_toggle_row(
                                ui,
                                s.opt_focus,
                                s.opt_focus_hint,
                                &mut cfg.bring_to_front,
                                s.state_on,
                                s.state_off,
                                compact,
                                h_focus,
                                s.freq_toggle_tooltip,
                            ) {
                                cfg.record_manual_toggle("bring_to_front");
                                behavior_changed = true;
                            }
                            ui.add_space(3.0);

                            let h_flash = cfg.manual_toggle_highlight("flash_taskbar");
                            if wardogs_toggle_row(
                                ui,
                                s.opt_flash,
                                s.opt_flash_hint,
                                &mut cfg.flash_taskbar,
                                s.state_on,
                                s.state_off,
                                compact,
                                h_flash,
                                s.freq_toggle_tooltip,
                            ) {
                                cfg.record_manual_toggle("flash_taskbar");
                                behavior_changed = true;
                            }
                            ui.add_space(3.0);

                            let h_toast = cfg.manual_toggle_highlight("toast_overlay");
                            if wardogs_toggle_row(
                                ui,
                                s.opt_toast,
                                s.opt_toast_hint,
                                &mut cfg.toast_overlay,
                                s.state_on,
                                s.state_off,
                                compact,
                                h_toast,
                                s.freq_toggle_tooltip,
                            ) {
                                cfg.record_manual_toggle("toast_overlay");
                                behavior_changed = true;
                            }

                            ui.add_space(10.0);

                            // Section B: Умные функции
                            draw_section_header(ui, s.sec_smart, None);
                            ui.add_space(4.0);

                            let h_media = cfg.manual_toggle_highlight("pause_media_on_wake");
                            if wardogs_toggle_row(
                                ui,
                                s.opt_pause_media,
                                s.opt_pause_media_hint,
                                &mut cfg.pause_media_on_wake,
                                s.state_on,
                                s.state_off,
                                compact,
                                h_media,
                                s.freq_toggle_tooltip,
                            ) {
                                cfg.record_manual_toggle("pause_media_on_wake");
                                behavior_changed = true;
                            }
                            ui.add_space(3.0);

                            let h_typing = cfg.manual_toggle_highlight("typing_guard");
                            if wardogs_toggle_row(
                                ui,
                                s.opt_typing_guard,
                                s.opt_typing_guard_hint,
                                &mut cfg.typing_guard,
                                s.state_on,
                                s.state_off,
                                compact,
                                h_typing,
                                s.freq_toggle_tooltip,
                            ) {
                                cfg.record_manual_toggle("typing_guard");
                                behavior_changed = true;
                            }
                            ui.add_space(3.0);

                            let h_afk = cfg.manual_toggle_highlight("afk_repeat_alert");
                            if wardogs_toggle_row(
                                ui,
                                s.opt_afk_repeat,
                                s.opt_afk_repeat_hint,
                                &mut cfg.afk_repeat_alert,
                                s.state_on,
                                s.state_off,
                                compact,
                                h_afk,
                                s.freq_toggle_tooltip,
                            ) {
                                cfg.record_manual_toggle("afk_repeat_alert");
                                behavior_changed = true;
                            }
                            ui.add_space(3.0);

                            let h_fs = cfg.manual_toggle_highlight("respect_fullscreen_other");
                            if wardogs_toggle_row(
                                ui,
                                s.opt_respect_fs,
                                s.opt_respect_fs_hint,
                                &mut cfg.respect_fullscreen_other,
                                s.state_on,
                                s.state_off,
                                compact,
                                h_fs,
                                s.freq_toggle_tooltip,
                            ) {
                                cfg.record_manual_toggle("respect_fullscreen_other");
                                behavior_changed = true;
                            }
                            ui.add_space(3.0);

                            let h_bleed = cfg.manual_toggle_highlight("notify_on_bleedout");
                            if wardogs_toggle_row(
                                ui,
                                s.opt_bleedout,
                                s.opt_bleedout_hint,
                                &mut cfg.notify_on_bleedout,
                                s.state_on,
                                s.state_off,
                                compact,
                                h_bleed,
                                s.freq_toggle_tooltip,
                            ) {
                                cfg.record_manual_toggle("notify_on_bleedout");
                                behavior_changed = true;
                            }
                            ui.add_space(3.0);

                            let h_faction = cfg.manual_toggle_highlight("notify_on_faction_select");
                            if wardogs_toggle_row(
                                ui,
                                s.opt_faction_select,
                                s.opt_faction_select_hint,
                                &mut cfg.notify_on_faction_select,
                                s.state_on,
                                s.state_off,
                                compact,
                                h_faction,
                                s.freq_toggle_tooltip,
                            ) {
                                cfg.record_manual_toggle("notify_on_faction_select");
                                behavior_changed = true;
                            }
                            ui.add_space(3.0);

                            let h_menu = cfg.manual_toggle_highlight("adaptive_menu_polling");
                            if wardogs_toggle_row(
                                ui,
                                s.opt_menu_slow,
                                s.opt_menu_slow_hint,
                                &mut cfg.adaptive_menu_polling,
                                s.state_on,
                                s.state_off,
                                compact,
                                h_menu,
                                s.freq_toggle_tooltip,
                            ) {
                                cfg.record_manual_toggle("adaptive_menu_polling");
                                behavior_changed = true;
                            }

                            ui.add_space(10.0);

                            // Section C: Аудио и прослушка
                            draw_section_header(ui, s.sec_audio, None);
                            ui.add_space(4.0);

                            let h_sound = cfg.manual_toggle_highlight("play_sound");
                            if wardogs_toggle_row(
                                ui,
                                s.opt_sound,
                                s.opt_sound_hint,
                                &mut cfg.play_sound,
                                s.state_on,
                                s.state_off,
                                compact,
                                h_sound,
                                s.freq_toggle_tooltip,
                            ) {
                                cfg.record_manual_toggle("play_sound");
                                behavior_changed = true;
                            }
                            ui.add_space(3.0);

                            let prof_idx = match cfg.sound_profile {
                                SoundProfile::TacticalMedic => 0,
                                SoundProfile::RadioComms => 1,
                                SoundProfile::SoftPing => 2,
                            };
                            let prof_labels = [
                                i18n::sound_profile_label(lang, SoundProfile::TacticalMedic),
                                i18n::sound_profile_label(lang, SoundProfile::RadioComms),
                                i18n::sound_profile_label(lang, SoundProfile::SoftPing),
                            ];
                            if let Some(next) = wardogs_selector_row(
                                ui,
                                s.opt_sound_theme,
                                s.opt_sound_theme_hint,
                                &prof_labels,
                                prof_idx,
                                compact,
                                cfg.manual_toggle_highlight("sound_profile"),
                                s.freq_toggle_tooltip,
                            ) {
                                cfg.sound_profile = SoundProfile::ALL[next];
                                cfg.record_manual_toggle("sound_profile");
                                behavior_changed = true;
                                sound::play_event(
                                    cfg.sound_profile,
                                    SoundEvent::Revive,
                                    cfg.sound_volume,
                                );
                            }
                            ui.add_space(3.0);

                            if wardogs_volume_row(ui, s.opt_volume, &mut cfg.sound_volume, compact)
                            {
                                app_cfg_changed = true;
                            }
                            ui.add_space(6.0);

                            ui.horizontal_wrapped(|ui| {
                                if wardogs_action_button(ui, s.btn_test_revive, true) {
                                    sound::play_event(
                                        cfg.sound_profile,
                                        SoundEvent::Revive,
                                        cfg.sound_volume,
                                    );
                                }
                                if wardogs_action_button(ui, s.btn_test_soft, false) {
                                    sound::play_event(
                                        cfg.sound_profile,
                                        SoundEvent::SoftNotify,
                                        cfg.sound_volume,
                                    );
                                }
                                if wardogs_action_button(ui, s.btn_test_bleedout, false) {
                                    sound::play_event(
                                        cfg.sound_profile,
                                        SoundEvent::Bleedout,
                                        cfg.sound_volume,
                                    );
                                }
                                if wardogs_action_button(ui, s.btn_test_toast, false) {
                                    sound::play_event(
                                        cfg.sound_profile,
                                        SoundEvent::Revive,
                                        cfg.sound_volume,
                                    );
                                    let ghwnd = if last_game_hwnd != 0 {
                                        Some(windows::Win32::Foundation::HWND(
                                            last_game_hwnd as *mut core::ffi::c_void,
                                        ))
                                    } else {
                                        None
                                    };
                                    toast::show_toast(
                                        ToastKind::Revive,
                                        s.toast_revive_title,
                                        s.toast_test_sub,
                                        ghwnd,
                                    );
                                    self.shared.log("Запущена проверка сигнала и всплывашки.");
                                }
                            });

                            ui.add_space(10.0);

                            // Section D: Система и трей
                            draw_section_header(ui, s.sec_system, None);
                            ui.add_space(4.0);

                            if wardogs_toggle_row(
                                ui,
                                s.opt_autostart,
                                s.opt_autostart_hint,
                                &mut cfg.autostart_windows,
                                s.state_on,
                                s.state_off,
                                compact,
                                None,
                                s.freq_toggle_tooltip,
                            ) {
                                match system::set_autostart_enabled(cfg.autostart_windows) {
                                    Ok(()) => {
                                        self.shared.log(if cfg.autostart_windows {
                                            "Автозапуск с Windows включён."
                                        } else {
                                            "Автозапуск с Windows отключён."
                                        });
                                        app_cfg_changed = true;
                                    }
                                    Err(e) => {
                                        cfg.autostart_windows = !cfg.autostart_windows;
                                        self.shared.log(format!("Ошибка автозапуска: {e}"));
                                    }
                                }
                            }
                            ui.add_space(3.0);

                            if wardogs_toggle_row(
                                ui,
                                s.opt_min_tray,
                                s.opt_min_tray_hint,
                                &mut cfg.minimize_to_tray,
                                s.state_on,
                                s.state_off,
                                compact,
                                None,
                                s.freq_toggle_tooltip,
                            ) {
                                app_cfg_changed = true;
                            }
                            ui.add_space(3.0);

                            if wardogs_toggle_row(
                                ui,
                                s.opt_start_min,
                                s.opt_start_min_hint,
                                &mut cfg.start_minimized,
                                s.state_on,
                                s.state_off,
                                compact,
                                None,
                                s.freq_toggle_tooltip,
                            ) {
                                app_cfg_changed = true;
                            }
                            ui.add_space(3.0);

                            if wardogs_toggle_row(
                                ui,
                                s.opt_win_notify,
                                s.opt_win_notify_hint,
                                &mut cfg.tray_notifications,
                                s.state_on,
                                s.state_off,
                                compact,
                                None,
                                s.freq_toggle_tooltip,
                            ) {
                                app_cfg_changed = true;
                            }
                            ui.add_space(3.0);

                            if wardogs_toggle_row(
                                ui,
                                s.opt_check_updates,
                                s.opt_check_updates_hint,
                                &mut cfg.check_updates_on_startup,
                                s.state_on,
                                s.state_off,
                                compact,
                                None,
                                s.freq_toggle_tooltip,
                            ) {
                                app_cfg_changed = true;
                            }

                            if cfg.has_manual_toggles() {
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    if wardogs_action_button(ui, s.btn_reset_freq, false) {
                                        cfg.clear_manual_toggles();
                                        app_cfg_changed = true;
                                    }
                                });
                            }
                        }

                        // -------------------------------------------------
                        // TAB 3: ЖУРНАЛ, ТЕЛЕМЕТРИЯ И О ПРОГРАММЕ
                        // -------------------------------------------------
                        ActiveTab::Logs => {
                            egui::Frame::new()
                                .fill(PANEL_BG)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(1))
                                .inner_margin(egui::Margin::same(12))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        draw_section_header(ui, s.sec_logs, None);
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if wardogs_action_button(ui, s.btn_clear, false) {
                                                    if let Ok(mut g) = self.shared.inner.lock() {
                                                        g.logs.clear();
                                                    }
                                                }
                                            },
                                        );
                                    });
                                    ui.add_space(8.0);
                                    egui::ScrollArea::vertical()
                                        .id_salt("wardogs_log_scroll")
                                        .max_height(260.0)
                                        .stick_to_bottom(true)
                                        .show(ui, |ui| {
                                            for line in &logs {
                                                ui.label(
                                                    RichText::new(line)
                                                        .monospace()
                                                        .size(12.2)
                                                        .color(Color32::from_rgb(206, 212, 220)),
                                                );
                                            }
                                        });
                                });

                            ui.add_space(10.0);

                            egui::Frame::new()
                                .fill(PANEL_BG)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(1))
                                .inner_margin(egui::Margin::same(12))
                                .show(ui, |ui| {
                                    draw_section_header(
                                        ui,
                                        s.sec_telemetry,
                                        Some(s.sec_telemetry_sub),
                                    );
                                    ui.add_space(6.0);
                                    if let Some(m) = metrics {
                                        ui.label(
                                            RichText::new(format!(
                                                "top_lum={:.1} | [B]={:.2} | BAR={:.2} | heart={:.2} | hp_d3={:.2}\nrev_center={:.3} | rev_label={:.3} | glow_gr={:.1} | glow_gb={:.1}",
                                                m.top_avg_lum,
                                                m.b_badge_white_ratio,
                                                m.ryadom_grey_ratio,
                                                m.heart_bright_ratio,
                                                m.hp_d3_bright_ratio,
                                                m.revive_center_green_ratio,
                                                m.revive_label_green_ratio,
                                                m.bottom_glow_avg_g_minus_r,
                                                m.bottom_glow_avg_g_minus_b,
                                            ))
                                            .monospace()
                                            .size(12.0)
                                            .color(TEXT_MUTED),
                                        );
                                    } else {
                                        ui.label(
                                            RichText::new(s.no_frames_note)
                                                .size(12.5)
                                                .color(TEXT_DIM),
                                        );
                                    }
                                });

                            ui.add_space(10.0);

                            // Subtle legal + AI origin footer (no annoying startup popups!)
                            egui::Frame::new()
                                .fill(PANEL_BG)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(1))
                                .inner_margin(egui::Margin::same(12))
                                .show(ui, |ui| {
                                    draw_section_header(ui, s.sec_about, None);
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(s.about_disclaimer)
                                            .size(12.0)
                                            .color(TEXT_PRIMARY),
                                    );
                                    ui.add_space(3.0);
                                    ui.label(
                                        RichText::new(s.about_origin)
                                            .size(12.0)
                                            .color(GOLD_BRIGHT),
                                    );
                                    ui.add_space(3.0);
                                    ui.label(
                                        RichText::new(s.about_fonts)
                                            .size(11.5)
                                            .color(TEXT_DIM),
                                    );
                                    ui.add_space(8.0);
                                    ui.horizontal_wrapped(|ui| {
                                        let checking =
                                            matches!(update_state, UpdateCheckState::Checking);
                                        if wardogs_action_button(
                                            ui,
                                            if checking {
                                                s.upd_checking
                                            } else {
                                                s.upd_check_now
                                            },
                                            false,
                                        ) && !checking
                                        {
                                            updater::spawn_update_check(
                                                Arc::clone(&self.shared),
                                                true,
                                            );
                                        }
                                        match &update_state {
                                            UpdateCheckState::UpToDate => {
                                                ui.label(
                                                    RichText::new(s.upd_up_to_date)
                                                        .size(12.0)
                                                        .color(EMERALD),
                                                );
                                            }
                                            UpdateCheckState::Available(info) => {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} {}",
                                                        s.upd_available, info.tag
                                                    ))
                                                    .size(12.0)
                                                    .color(GOLD_BRIGHT),
                                                );
                                            }
                                            UpdateCheckState::Failed(_) => {
                                                ui.label(
                                                    RichText::new(s.upd_failed)
                                                        .size(12.0)
                                                        .color(TEXT_DIM),
                                                );
                                            }
                                            _ => {}
                                        }
                                    });
                                });
                        }

                        // -------------------------------------------------
                        // TAB 4: ОТЗЫВ / ИДЕИ (Pre-filled GitHub Discussions / Issues)
                        // -------------------------------------------------
                        ActiveTab::Feedback => {
                            egui::Frame::new()
                                .fill(PANEL_BG)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(1))
                                .inner_margin(egui::Margin::same(14))
                                .show(ui, |ui| {
                                    draw_section_header(ui, s.sec_feedback, Some(s.sec_feedback_sub));
                                    ui.add_space(10.0);

                                    let cats = [
                                        (FeedbackKind::Idea, s.fb_cat_idea, s.fb_cat_idea_sub),
                                        (
                                            FeedbackKind::Feedback,
                                            s.fb_cat_general,
                                            s.fb_cat_general_sub,
                                        ),
                                        (FeedbackKind::Bug, s.fb_cat_bug, s.fb_cat_bug_sub),
                                    ];

                                    let draw_cat_card = |ui: &mut egui::Ui,
                                                         _kind: FeedbackKind,
                                                         title: &str,
                                                         sub: &str,
                                                         selected: bool|
                                     -> bool {
                                        let fill = if selected { GOLD_TINT_BG } else { ROW_BG };
                                        let stroke = if selected {
                                            Stroke::new(1.2_f32, GOLD)
                                        } else {
                                            Stroke::new(1.0_f32, BORDER_SUBTLE)
                                        };
                                        let fr = egui::Frame::new()
                                            .fill(fill)
                                            .stroke(stroke)
                                            .corner_radius(CornerRadius::same(1))
                                            .inner_margin(egui::Margin::symmetric(10, 9))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.label(display_text(
                                                    title,
                                                    12.2,
                                                    if selected {
                                                        GOLD_BRIGHT
                                                    } else {
                                                        TEXT_PRIMARY
                                                    },
                                                ));
                                                ui.add_space(2.0);
                                                ui.label(
                                                    RichText::new(sub)
                                                        .size(11.4)
                                                        .color(TEXT_MUTED),
                                                );
                                            });
                                        let rect = fr.response.rect;
                                        if selected {
                                            let top_bar = Rect::from_min_max(
                                                rect.left_top(),
                                                Pos2::new(rect.right(), rect.top() + 2.5),
                                            );
                                            ui.painter().rect_filled(top_bar, 0.0, GOLD);
                                        }
                                        let click = ui
                                            .interact(
                                                rect,
                                                ui.id().with("fb_cat").with(title),
                                                Sense::click(),
                                            )
                                            .on_hover_cursor(CursorIcon::PointingHand);
                                        if click.hovered() && !selected {
                                            ui.painter().rect_stroke(
                                                rect,
                                                CornerRadius::same(1),
                                                Stroke::new(1.0_f32, BORDER_HOVER),
                                                egui::StrokeKind::Inside,
                                            );
                                        }
                                        click.clicked()
                                    };

                                    if compact {
                                        for (kind, title, sub) in cats {
                                            if draw_cat_card(
                                                ui,
                                                kind,
                                                title,
                                                sub,
                                                self.fb_kind == kind,
                                            ) {
                                                self.fb_kind = kind;
                                            }
                                            ui.add_space(5.0);
                                        }
                                    } else {
                                        ui.columns(3, |cols| {
                                            for (idx, (kind, title, sub)) in
                                                cats.iter().enumerate()
                                            {
                                                if draw_cat_card(
                                                    &mut cols[idx],
                                                    *kind,
                                                    title,
                                                    sub,
                                                    self.fb_kind == *kind,
                                                ) {
                                                    self.fb_kind = *kind;
                                                }
                                            }
                                        });
                                    }

                                    ui.add_space(12.0);
                                    ui.label(
                                        RichText::new(s.fb_title_label)
                                            .size(11.8)
                                            .color(TEXT_MUTED),
                                    );
                                    ui.add_space(4.0);
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.fb_title)
                                            .desired_width(f32::INFINITY)
                                            .hint_text(s.fb_title_hint)
                                            .margin(egui::Margin::symmetric(10, 7)),
                                    );

                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new(s.fb_body_label)
                                            .size(11.8)
                                            .color(TEXT_MUTED),
                                    );
                                    ui.add_space(4.0);
                                    ui.add(
                                        egui::TextEdit::multiline(&mut self.fb_body)
                                            .desired_width(f32::INFINITY)
                                            .desired_rows(6)
                                            .hint_text(s.fb_body_hint)
                                            .margin(egui::Margin::symmetric(10, 8)),
                                    );

                                    ui.add_space(10.0);
                                    wardogs_toggle_row(
                                        ui,
                                        s.fb_attach_diag,
                                        s.fb_attach_diag_hint,
                                        &mut self.fb_attach_diag,
                                        s.state_on,
                                        s.state_off,
                                        compact,
                                        None,
                                        s.freq_toggle_tooltip,
                                    );

                                    ui.add_space(12.0);
                                    ui.horizontal_wrapped(|ui| {
                                        if wardogs_action_button(ui, s.fb_send_btn, true) {
                                            let mut body = self.fb_body.trim().to_string();
                                            if self.fb_attach_diag {
                                                let res_txt = if fw > 0 {
                                                    format!("{fw}x{fh}")
                                                } else {
                                                    "N/A".to_string()
                                                };
                                                let os_txt = if is_win10_border {
                                                    "Windows 10"
                                                } else {
                                                    "Windows 10/11"
                                                };
                                                let diag = format!(
                                                    "\n\n---\n*Environment (auto-attached, no personal data):*\n- App: WARDOGS-Revive v{}\n- Preset: {:?}\n- Language: {:?}\n- OS: {}\n- Frame: {}",
                                                    updater::CURRENT_VERSION,
                                                    cfg.smart_mode,
                                                    cfg.language,
                                                    os_txt,
                                                    res_txt
                                                );
                                                body.push_str(&diag);
                                            }
                                            let url = updater::build_feedback_url(
                                                self.fb_kind,
                                                &self.fb_title,
                                                &body,
                                            );
                                            updater::open_url_in_browser(&url);
                                            self.fb_sent_until =
                                                Some(Instant::now() + Duration::from_secs(6));
                                            self.shared.log(
                                                "Открыта предзаполненная форма обратной связи на GitHub.",
                                            );
                                        }
                                        if wardogs_action_button(ui, s.fb_open_repo, false) {
                                            updater::open_url_in_browser(&format!(
                                                "{}/discussions",
                                                updater::REPO_URL
                                            ));
                                        }
                                        if let Some(until) = self.fb_sent_until {
                                            if Instant::now() < until {
                                                ui.label(
                                                    RichText::new(s.fb_sent_ok)
                                                        .size(12.2)
                                                        .color(EMERALD),
                                                );
                                            }
                                        }
                                    });

                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new(s.fb_note).size(11.6).color(TEXT_DIM),
                                    );
                                });
                        }
                    };
                });
            });

        if behavior_changed || app_cfg_changed {
            if behavior_changed {
                cfg.sync_preset_from_settings();
            }
            if let Ok(mut g) = self.shared.inner.lock() {
                g.config = cfg;
            }
            match self.shared.save_config() {
                Ok(()) => {
                    self.saved_until = Some(Instant::now() + Duration::from_secs(2));
                    self.tray.refresh_status();
                }
                Err(e) => {
                    self.shared.log(format!("Ошибка сохранения настроек: {e}"));
                }
            }
        }
    }
}

pub fn run_gui(
    shared: Arc<SharedState>,
    tray: TrayHandle,
    start_minimized: bool,
    initial_tab: ActiveTab,
) -> Result<(), String> {
    const ICON_64: &[u8] = include_bytes!("../../assets/icon_64x64.rgba");
    let app_icon = Arc::new(egui::IconData {
        rgba: ICON_64.to_vec(),
        width: 64,
        height: 64,
    });

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([740.0, 760.0])
            .with_min_inner_size([430.0, 480.0])
            .with_icon(app_icon)
            .with_title(APP_WINDOW_TITLE),
        ..Default::default()
    };

    eframe::run_native(
        APP_WINDOW_TITLE,
        options,
        Box::new(move |cc| {
            Ok(Box::new(WatcherApp::new(
                cc,
                shared,
                tray,
                start_minimized,
                initial_tab,
            )))
        }),
    )
    .map_err(|e| format!("Ошибка запуска окна: {e}"))
}
