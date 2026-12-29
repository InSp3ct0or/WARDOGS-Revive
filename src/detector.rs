use crate::config::{Config, ReviveTrigger, SmartMode, Thresholds};
use crate::roi::{
    NormRect, RoiBuffer, RoiSet, FACTION_SELECT, REVIVE_CIRCLE, RIGHT_BOTTOM, SUB_BLUE_ICON,
    SUB_FACTION_BLUE, SUB_FACTION_GREEN, SUB_FACTION_RED, SUB_GREEN_ICON, SUB_HP_D1, SUB_HP_D2,
    SUB_HP_D3, SUB_HP_HEART, SUB_RED_ICON, SUB_REVIVE_CENTER, SUB_REVIVE_LABEL, SUB_RYADOM_BAR,
    TEAM_ICONS,
};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, Default)]
pub struct HudMetrics {
    pub all_black: bool,
    pub top_avg_lum: f32,
    #[cfg_attr(not(test), allow(dead_code))]
    pub top_avg_sat: f32,
    pub top_black_vignette: bool,

    #[allow(dead_code)]
    pub blue_icon_ratio: f32,
    #[allow(dead_code)]
    pub red_icon_ratio: f32,
    #[allow(dead_code)]
    pub green_icon_ratio: f32,
    pub in_match: bool,

    pub b_badge_white_ratio: f32,
    pub ryadom_grey_ratio: f32,
    pub heart_bright_ratio: f32,
    pub hp_d1_bright_ratio: f32,
    pub hp_d2_bright_ratio: f32,
    pub hp_d3_bright_ratio: f32,

    #[cfg_attr(not(test), allow(dead_code))]
    pub has_b_badge: bool,
    #[cfg_attr(not(test), allow(dead_code))]
    pub has_ryadom_bar: bool,
    #[cfg_attr(not(test), allow(dead_code))]
    pub has_zero_hp_heart: bool,
    pub downed_anchors: u8,

    pub revive_center_green_ratio: f32,
    pub revive_label_green_ratio: f32,
    pub bottom_glow_avg_g_minus_r: f32,
    pub bottom_glow_avg_g_minus_b: f32,
    #[cfg_attr(not(test), allow(dead_code))]
    pub bottom_glow_green: bool,

    #[cfg_attr(not(test), allow(dead_code))]
    pub faction_blue_ratio: f32,
    #[cfg_attr(not(test), allow(dead_code))]
    pub faction_red_ratio: f32,
    #[cfg_attr(not(test), allow(dead_code))]
    pub faction_green_ratio: f32,
    pub is_faction_select_frame: bool,

    pub is_downed_frame: bool,
    pub is_reviving_green: bool,
    pub is_defib_alive_frame: bool,
}

fn full_rect(buf: &RoiBuffer<'_>) -> crate::roi::PixelRect {
    crate::roi::PixelRect {
        left: 0,
        top: 0,
        right: buf.width,
        bottom: buf.height,
    }
}

fn ratio_in_sub(
    buf: &RoiBuffer<'_>,
    parent: NormRect,
    sub: NormRect,
    mut pred: impl FnMut(u8, u8, u8) -> bool,
) -> f32 {
    let Some(rect) = sub.to_local_pixel_rect(parent, buf.width, buf.height) else {
        return 0.0;
    };
    let mut total = 0u64;
    let mut matched = 0u64;
    buf.for_each_in(rect, |r, g, b| {
        total += 1;
        if pred(r, g, b) {
            matched += 1;
        }
    });
    if total == 0 {
        0.0
    } else {
        matched as f32 / total as f32
    }
}

fn avg_lum_and_sat(buf: &RoiBuffer<'_>) -> (f32, f32) {
    let mut total = 0u64;
    let mut sum_lum = 0u64;
    let mut sum_sat = 0u64;
    buf.for_each_in(full_rect(buf), |r, g, b| {
        total += 1;
        sum_lum += (r as u64 + g as u64 + b as u64) / 3;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        sum_sat += (max_c - min_c) as u64;
    });
    if total == 0 {
        (0.0, 0.0)
    } else {
        (
            sum_lum as f32 / total as f32,
            sum_sat as f32 / total as f32,
        )
    }
}

fn avg_g_diffs(buf: &RoiBuffer<'_>) -> (f32, f32) {
    let mut total = 0u64;
    let mut sum_gr = 0i64;
    let mut sum_gb = 0i64;
    buf.for_each_in(full_rect(buf), |r, g, b| {
        total += 1;
        sum_gr += g as i64 - r as i64;
        sum_gb += g as i64 - b as i64;
    });
    if total == 0 {
        (0.0, 0.0)
    } else {
        (sum_gr as f32 / total as f32, sum_gb as f32 / total as f32)
    }
}

#[inline]
fn lum_u8(r: u8, g: u8, b: u8) -> u16 {
    (r as u16 + g as u16 + b as u16) / 3
}

pub fn analyze_rois(rois: &RoiSet<'_>, t: &Thresholds) -> HudMetrics {
    let all_black = rois.max_lum() <= 2;

    let (top_avg_lum, top_avg_sat) = avg_lum_and_sat(&rois.top_vignette);
    let top_black_vignette = top_avg_lum <= t.top_vignette_max_avg_lum;

    let blue_icon_ratio = ratio_in_sub(&rois.team_icons, TEAM_ICONS, SUB_BLUE_ICON, |r, _g, b| {
        b > 120 && (b as i16 - r as i16) > 40
    });
    let red_icon_ratio = ratio_in_sub(&rois.team_icons, TEAM_ICONS, SUB_RED_ICON, |r, g, b| {
        r > 130 && (r as i16 - g as i16) > 45 && (r as i16 - b as i16) > 45
    });
    let green_icon_ratio =
        ratio_in_sub(&rois.team_icons, TEAM_ICONS, SUB_GREEN_ICON, |r, g, b| {
            g > 120 && (g as i16 - r as i16) > 35 && (g as i16 - b as i16) > 35
        });
    let in_match = blue_icon_ratio >= t.team_icon_min_ratio
        && red_icon_ratio >= t.team_icon_min_ratio
        && green_icon_ratio >= t.team_icon_min_ratio;

    let b_badge_white_ratio = {
        let mut total = 0u64;
        let mut white = 0u64;
        rois.damage_log_b
            .for_each_in(full_rect(&rois.damage_log_b), |r, g, b| {
                total += 1;
                if r > 210 && g > 210 && b > 210 {
                    white += 1;
                }
            });
        if total == 0 {
            0.0
        } else {
            white as f32 / total as f32
        }
    };

    let ryadom_grey_ratio =
        ratio_in_sub(&rois.right_bottom, RIGHT_BOTTOM, SUB_RYADOM_BAR, |r, g, b| {
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            (85..=125).contains(&r)
                && (85..=125).contains(&g)
                && (85..=125).contains(&b)
                && (max_c - min_c) <= 12
        });

    let heart_bright_ratio =
        ratio_in_sub(&rois.right_bottom, RIGHT_BOTTOM, SUB_HP_HEART, |r, g, b| {
            lum_u8(r, g, b) > 135
        });
    let hp_d1_bright_ratio =
        ratio_in_sub(&rois.right_bottom, RIGHT_BOTTOM, SUB_HP_D1, |r, g, b| {
            lum_u8(r, g, b) > 135
        });
    let hp_d2_bright_ratio =
        ratio_in_sub(&rois.right_bottom, RIGHT_BOTTOM, SUB_HP_D2, |r, g, b| {
            lum_u8(r, g, b) > 135
        });
    let hp_d3_bright_ratio =
        ratio_in_sub(&rois.right_bottom, RIGHT_BOTTOM, SUB_HP_D3, |r, g, b| {
            lum_u8(r, g, b) > 135
        });

    let has_b_badge = b_badge_white_ratio >= t.b_badge_min_ratio;
    let has_ryadom_bar = ryadom_grey_ratio >= t.ryadom_bar_min_ratio;
    let has_zero_hp_heart = heart_bright_ratio >= t.heart_min_bright_ratio
        && hp_d3_bright_ratio >= t.hp_d3_min_bright_ratio
        && hp_d1_bright_ratio < t.hp_leading_zero_max_bright_ratio
        && hp_d2_bright_ratio < t.hp_leading_zero_max_bright_ratio;

    let downed_anchors = has_b_badge as u8 + has_ryadom_bar as u8 + has_zero_hp_heart as u8;

    let revive_center_green_ratio = ratio_in_sub(
        &rois.revive_circle,
        REVIVE_CIRCLE,
        SUB_REVIVE_CENTER,
        |r, g, b| g > 130 && (g as i16 - r as i16) > 50 && (g as i16 - b as i16) > 50,
    );
    let revive_label_green_ratio = ratio_in_sub(
        &rois.revive_circle,
        REVIVE_CIRCLE,
        SUB_REVIVE_LABEL,
        |r, g, b| g > 100 && (g as i16 - r as i16) > 35 && (g as i16 - b as i16) > 35,
    );
    let (bottom_glow_avg_g_minus_r, bottom_glow_avg_g_minus_b) = avg_g_diffs(&rois.bottom_glow);
    let bottom_glow_green = bottom_glow_avg_g_minus_r >= t.bottom_glow_min_g_minus_r
        && bottom_glow_avg_g_minus_b >= t.bottom_glow_min_g_minus_b;

    let faction_blue_ratio = ratio_in_sub(
        &rois.faction_select,
        FACTION_SELECT,
        SUB_FACTION_BLUE,
        |r, g, b| b > 45 && (b as i16 - r as i16) > 20 && b >= g,
    );
    let faction_red_ratio = ratio_in_sub(
        &rois.faction_select,
        FACTION_SELECT,
        SUB_FACTION_RED,
        |r, g, b| r > 55 && (r as i16 - g as i16) > 20 && (r as i16 - b as i16) > 20,
    );
    let faction_green_ratio = ratio_in_sub(
        &rois.faction_select,
        FACTION_SELECT,
        SUB_FACTION_GREEN,
        |r, g, b| g > 45 && (g as i16 - r as i16) > 20 && (g as i16 - b as i16) > 15,
    );
    let is_faction_select_frame = !all_black
        && !in_match
        && (8.0..=55.0).contains(&top_avg_lum)
        && top_avg_sat <= 8.0
        && faction_blue_ratio >= t.faction_icon_min_ratio
        && faction_red_ratio >= t.faction_icon_min_ratio
        && faction_green_ratio >= t.faction_icon_min_ratio;

    let is_downed_frame = in_match && top_black_vignette && downed_anchors >= t.min_downed_anchors;
    let is_reviving_green = revive_center_green_ratio >= t.revive_center_green_min_ratio
        && (revive_label_green_ratio >= t.revive_label_green_min_ratio || bottom_glow_green);
    let is_defib_alive_frame = in_match && downed_anchors == 0 && !top_black_vignette;

    HudMetrics {
        all_black,
        top_avg_lum,
        top_avg_sat,
        top_black_vignette,
        blue_icon_ratio,
        red_icon_ratio,
        green_icon_ratio,
        in_match,
        b_badge_white_ratio,
        ryadom_grey_ratio,
        heart_bright_ratio,
        hp_d1_bright_ratio,
        hp_d2_bright_ratio,
        hp_d3_bright_ratio,
        has_b_badge,
        has_ryadom_bar,
        has_zero_hp_heart,
        downed_anchors,
        revive_center_green_ratio,
        revive_label_green_ratio,
        bottom_glow_avg_g_minus_r,
        bottom_glow_avg_g_minus_b,
        bottom_glow_green,
        faction_blue_ratio,
        faction_red_ratio,
        faction_green_ratio,
        is_faction_select_frame,
        is_downed_frame,
        is_reviving_green,
        is_defib_alive_frame,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchState {
    Disarmed,
    ArmedDowned,
    Cooldown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WakeReason {
    HandsOrMedkit,
    Defibrillator,
    FactionSelect,
    #[allow(dead_code)]
    Bleedout,
}

impl WakeReason {
    #[cfg_attr(not(windows), allow(dead_code))]
    pub const fn label_ru(self) -> &'static str {
        match self {
            Self::HandsOrMedkit => "руки / аптечка (зелёный индикатор)",
            Self::Defibrillator => "дефибриллятор (мгновенный подъём)",
            Self::FactionSelect => "выбор фракции — матч загружен",
            Self::Bleedout => "таймер кровотечения истёк",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionEvent {
    Armed,
    Disarmed,
    Wake(WakeReason),
}

pub struct ReviveStateMachine {
    state: WatchState,
    confirm_frames: u32,
    disarm_frames: u32,
    cooldown: Duration,
    cooldown_until: Option<Instant>,

    downed_streak: u32,
    green_streak: u32,
    defib_streak: u32,
    lost_match_streak: u32,
    faction_streak: u32,
    faction_clear_streak: u32,
    faction_notified: bool,
}

impl ReviveStateMachine {
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn from_config(cfg: &Config) -> Self {
        Self::new(
            cfg.confirm_frames.max(1),
            cfg.disarm_frames.max(1),
            Duration::from_secs(cfg.cooldown_secs),
        )
    }

    pub fn new(confirm_frames: u32, disarm_frames: u32, cooldown: Duration) -> Self {
        Self {
            state: WatchState::Disarmed,
            confirm_frames: confirm_frames.max(1),
            disarm_frames: disarm_frames.max(1),
            cooldown,
            cooldown_until: None,
            downed_streak: 0,
            green_streak: 0,
            defib_streak: 0,
            lost_match_streak: 0,
            faction_streak: 0,
            faction_clear_streak: 0,
            faction_notified: false,
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn state(&self) -> WatchState {
        self.state
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn reset_on_focus(&mut self) {
        self.state = WatchState::Disarmed;
        self.cooldown_until = None;
        self.faction_notified = false;
        self.reset_streaks();
    }

    fn reset_streaks(&mut self) {
        self.downed_streak = 0;
        self.green_streak = 0;
        self.defib_streak = 0;
        self.lost_match_streak = 0;
        self.faction_streak = 0;
        self.faction_clear_streak = 0;
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn update(&mut self, m: &HudMetrics, now: Instant) -> Option<TransitionEvent> {
        self.update_with_mode(m, now, SmartMode::SmartAuto)
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn update_with_mode(
        &mut self,
        m: &HudMetrics,
        now: Instant,
        mode: SmartMode,
    ) -> Option<TransitionEvent> {
        let trigger = if mode == SmartMode::StrictDefib {
            ReviveTrigger::FullReviveOnly
        } else {
            ReviveTrigger::AnyStart
        };
        self.update_with_trigger(m, now, trigger)
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn update_with_trigger(
        &mut self,
        m: &HudMetrics,
        now: Instant,
        trigger: ReviveTrigger,
    ) -> Option<TransitionEvent> {
        self.update_with_options(m, now, trigger, false)
    }

    pub fn update_with_options(
        &mut self,
        m: &HudMetrics,
        now: Instant,
        trigger: ReviveTrigger,
        notify_on_faction_select: bool,
    ) -> Option<TransitionEvent> {
        if m.all_black {
            // Do not advance transitions on completely black/blocked frames.
            return None;
        }

        let ignore_early_green = trigger == ReviveTrigger::FullReviveOnly;

        match self.state {
            WatchState::Cooldown => {
                if !m.is_faction_select_frame {
                    self.faction_clear_streak += 1;
                    if self.faction_clear_streak >= self.disarm_frames {
                        self.faction_notified = false;
                    }
                } else {
                    self.faction_clear_streak = 0;
                }
                if let Some(until) = self.cooldown_until {
                    if now >= until {
                        self.state = WatchState::Disarmed;
                        self.cooldown_until = None;
                        self.reset_streaks();
                    }
                }
                None
            }
            WatchState::Disarmed => {
                if m.is_faction_select_frame {
                    self.faction_clear_streak = 0;
                    if notify_on_faction_select && !self.faction_notified {
                        self.faction_streak += 1;
                        if self.faction_streak >= self.confirm_frames {
                            self.faction_notified = true;
                            self.enter_cooldown(now);
                            return Some(TransitionEvent::Wake(WakeReason::FactionSelect));
                        }
                    }
                } else {
                    self.faction_streak = 0;
                    if self.faction_notified {
                        self.faction_clear_streak += 1;
                        if self.faction_clear_streak >= self.disarm_frames {
                            self.faction_notified = false;
                            self.faction_clear_streak = 0;
                        }
                    }
                }

                if m.is_downed_frame {
                    // If user Alt+Tabbed out while already being revived green, wake immediately after confirm
                    // (unless StrictDefib mode is active, which waits until actually back up).
                    if !ignore_early_green && m.is_reviving_green {
                        self.green_streak += 1;
                        if self.green_streak >= self.confirm_frames {
                            self.enter_cooldown(now);
                            return Some(TransitionEvent::Wake(WakeReason::HandsOrMedkit));
                        }
                    } else {
                        self.green_streak = 0;
                    }

                    self.downed_streak += 1;
                    if self.downed_streak >= self.confirm_frames {
                        self.state = WatchState::ArmedDowned;
                        self.reset_streaks();
                        return Some(TransitionEvent::Armed);
                    }
                } else {
                    self.downed_streak = 0;
                    self.green_streak = 0;
                }
                None
            }
            WatchState::ArmedDowned => {
                // Early trigger: hands / medkit green indicator while still downed (disabled in StrictDefib).
                if !ignore_early_green && m.is_reviving_green && m.in_match {
                    self.green_streak += 1;
                    self.defib_streak = 0;
                    self.lost_match_streak = 0;
                    if self.green_streak >= self.confirm_frames {
                        self.enter_cooldown(now);
                        return Some(TransitionEvent::Wake(WakeReason::HandsOrMedkit));
                    }
                    return None;
                } else {
                    self.green_streak = 0;
                }

                // Instant trigger: defibrillator (downed HUD vanished, top vignette gone, still in match).
                if m.is_defib_alive_frame {
                    self.defib_streak += 1;
                    self.lost_match_streak = 0;
                    if self.defib_streak >= self.confirm_frames {
                        self.enter_cooldown(now);
                        return Some(TransitionEvent::Wake(WakeReason::Defibrillator));
                    }
                    return None;
                } else {
                    self.defib_streak = 0;
                }

                // Left match / opened settings menu / respawn screen.
                if !m.in_match && m.downed_anchors == 0 {
                    self.lost_match_streak += 1;
                    if self.lost_match_streak >= self.disarm_frames {
                        self.state = WatchState::Disarmed;
                        self.reset_streaks();
                        return Some(TransitionEvent::Disarmed);
                    }
                } else {
                    self.lost_match_streak = 0;
                }

                None
            }
        }
    }

    fn enter_cooldown(&mut self, now: Instant) {
        self.state = WatchState::Cooldown;
        self.cooldown_until = Some(now + self.cooldown);
        self.reset_streaks();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roi::{PixelFormat, RoiId};
    use std::path::Path;

    const IMG_DOWNED: &str = "/home/antigravity/upload/47dc9ffd-dd70-4969-ac99-056325e8d2ba/image.png";
    const IMG_REVIVE_1: &str =
        "/home/antigravity/upload/47dc9ffd-dd70-4969-ac99-056325e8d2ba/image_2.png";
    const IMG_REVIVE_2: &str =
        "/home/antigravity/upload/47dc9ffd-dd70-4969-ac99-056325e8d2ba/image_3.png";
    const IMG_REVIVE_3: &str =
        "/home/antigravity/upload/47dc9ffd-dd70-4969-ac99-056325e8d2ba/image_4.png";
    const IMG_MENU: &str = "/home/antigravity/upload/47dc9ffd-dd70-4969-ac99-056325e8d2ba/image_5.png";
    const IMG_ALIVE: &str = "/home/antigravity/upload/12807557-267c-44ec-8fa0-f4e83f6c20d9/image.png";

    struct OwnedRoi {
        width: u32,
        height: u32,
        row_pitch: usize,
        format: PixelFormat,
        data: Vec<u8>,
    }

    impl OwnedRoi {
        fn as_buf(&self) -> RoiBuffer<'_> {
            RoiBuffer::new(self.width, self.height, self.row_pitch, self.format, &self.data)
        }
    }

    fn extract_rois_from_png(
        path: &str,
        format: PixelFormat,
        extra_pitch_bytes: usize,
    ) -> [OwnedRoi; RoiId::COUNT] {
        let img = image::ImageReader::open(path)
            .expect("failed to open screenshot")
            .with_guessed_format()
            .expect("failed to guess image format")
            .decode()
            .expect("failed to decode screenshot")
            .to_rgb8();
        let (fw, fh) = img.dimensions();
        let bpp = format.bytes_per_pixel();

        RoiId::ALL.map(|id| {
            let pr = id.norm_rect().to_pixel_rect(fw, fh).expect("valid ROI");
            let rw = pr.width();
            let rh = pr.height();
            let row_pitch = rw as usize * bpp + extra_pitch_bytes;
            let mut data = vec![0xAAu8; rh as usize * row_pitch];
            for y in 0..rh {
                for x in 0..rw {
                    let p = img.get_pixel(pr.left + x, pr.top + y).0;
                    let idx = y as usize * row_pitch + x as usize * bpp;
                    match format {
                        PixelFormat::Rgb => {
                            data[idx] = p[0];
                            data[idx + 1] = p[1];
                            data[idx + 2] = p[2];
                        }
                        PixelFormat::Bgra => {
                            data[idx] = p[2];
                            data[idx + 1] = p[1];
                            data[idx + 2] = p[0];
                            data[idx + 3] = 255;
                        }
                    }
                }
            }
            OwnedRoi {
                width: rw,
                height: rh,
                row_pitch,
                format,
                data,
            }
        })
    }

    fn roi_set(owned: &[OwnedRoi; RoiId::COUNT]) -> RoiSet<'_> {
        RoiSet {
            top_vignette: owned[RoiId::TopVignette as usize].as_buf(),
            team_icons: owned[RoiId::TeamIcons as usize].as_buf(),
            damage_log_b: owned[RoiId::DamageLogB as usize].as_buf(),
            right_bottom: owned[RoiId::RightBottom as usize].as_buf(),
            revive_circle: owned[RoiId::ReviveCircle as usize].as_buf(),
            bottom_glow: owned[RoiId::BottomGlow as usize].as_buf(),
            faction_select: owned[RoiId::FactionSelect as usize].as_buf(),
        }
    }

    fn zero_roi(roi: &mut OwnedRoi) {
        roi.data.fill(0);
    }

    fn screenshots_present() -> bool {
        [
            IMG_DOWNED,
            IMG_REVIVE_1,
            IMG_REVIVE_2,
            IMG_REVIVE_3,
            IMG_MENU,
            IMG_ALIVE,
        ]
        .iter()
        .all(|p| Path::new(p).exists())
    }

    #[test]
    fn test_bgra_rgb_and_row_pitch_parity() {
        if !screenshots_present() {
            return;
        }
        let t = Thresholds::default();
        for path in [IMG_DOWNED, IMG_REVIVE_1, IMG_ALIVE, IMG_MENU] {
            let rgb = extract_rois_from_png(path, PixelFormat::Rgb, 0);
            let bgra_padded = extract_rois_from_png(path, PixelFormat::Bgra, 37);
            let m_rgb = analyze_rois(&roi_set(&rgb), &t);
            let m_bgra = analyze_rois(&roi_set(&bgra_padded), &t);

            assert_eq!(m_rgb.all_black, m_bgra.all_black, "all_black mismatch on {path}");
            assert_eq!(m_rgb.in_match, m_bgra.in_match, "in_match mismatch on {path}");
            assert_eq!(
                m_rgb.downed_anchors, m_bgra.downed_anchors,
                "anchors mismatch on {path}"
            );
            assert_eq!(
                m_rgb.is_downed_frame, m_bgra.is_downed_frame,
                "downed mismatch on {path}"
            );
            assert_eq!(
                m_rgb.is_reviving_green, m_bgra.is_reviving_green,
                "green mismatch on {path}"
            );
            assert_eq!(
                m_rgb.is_defib_alive_frame, m_bgra.is_defib_alive_frame,
                "defib mismatch on {path}"
            );
            assert!((m_rgb.bottom_glow_avg_g_minus_r - m_bgra.bottom_glow_avg_g_minus_r).abs() < 1e-4);
            assert!((m_rgb.bottom_glow_avg_g_minus_b - m_bgra.bottom_glow_avg_g_minus_b).abs() < 1e-4);
            assert!((m_rgb.ryadom_grey_ratio - m_bgra.ryadom_grey_ratio).abs() < 1e-6);
        }
    }

    #[test]
    fn test_real_screenshots_metrics_and_classification() {
        if !screenshots_present() {
            return;
        }
        let t = Thresholds::default();
        let cases = [
            ("downed", IMG_DOWNED),
            ("revive1", IMG_REVIVE_1),
            ("revive2", IMG_REVIVE_2),
            ("revive3", IMG_REVIVE_3),
            ("menu", IMG_MENU),
            ("alive", IMG_ALIVE),
        ];

        for (label, path) in cases {
            let rois = extract_rois_from_png(path, PixelFormat::Bgra, 0);
            let m = analyze_rois(&roi_set(&rois), &t);
            println!(
                "{label:8}: black={} in_match={} top={:5.1}(vig={}) [B]={:.3} ryadom={:.3} heart={:.3} d1={:.3} d2={:.3} d3={:.3} anchors={} grn_c={:.4} grn_l={:.4} glow=({:+.1},{:+.1},{}) => downed={} rev={} defib={}",
                m.all_black,
                m.in_match,
                m.top_avg_lum,
                m.top_black_vignette,
                m.b_badge_white_ratio,
                m.ryadom_grey_ratio,
                m.heart_bright_ratio,
                m.hp_d1_bright_ratio,
                m.hp_d2_bright_ratio,
                m.hp_d3_bright_ratio,
                m.downed_anchors,
                m.revive_center_green_ratio,
                m.revive_label_green_ratio,
                m.bottom_glow_avg_g_minus_r,
                m.bottom_glow_avg_g_minus_b,
                m.bottom_glow_green,
                m.is_downed_frame,
                m.is_reviving_green,
                m.is_defib_alive_frame,
            );

            assert!(!m.all_black, "{label} should not be all_black");

            match label {
                "downed" => {
                    assert!(m.in_match);
                    assert!(m.top_black_vignette);
                    assert!(m.has_b_badge);
                    assert!(m.has_ryadom_bar, "ryadom ratio was {}", m.ryadom_grey_ratio);
                    assert!(m.has_zero_hp_heart);
                    assert_eq!(m.downed_anchors, 3);
                    assert!(m.is_downed_frame);
                    assert!(!m.is_reviving_green);
                    assert!(!m.is_defib_alive_frame);
                }
                "revive1" | "revive2" | "revive3" => {
                    assert!(m.in_match);
                    assert!(m.top_black_vignette);
                    assert!(m.has_b_badge);
                    assert!(m.has_ryadom_bar, "ryadom ratio was {} on {label}", m.ryadom_grey_ratio);
                    assert!(m.has_zero_hp_heart);
                    assert_eq!(m.downed_anchors, 3);
                    assert!(m.is_downed_frame);
                    assert!(m.is_reviving_green);
                    assert!(!m.is_defib_alive_frame);
                }
                "menu" => {
                    assert!(!m.in_match);
                    assert_eq!(m.downed_anchors, 0);
                    assert!(!m.is_downed_frame);
                    assert!(!m.is_reviving_green);
                    assert!(!m.is_defib_alive_frame);
                }
                "alive" => {
                    assert!(m.in_match);
                    assert!(!m.top_black_vignette);
                    assert_eq!(m.downed_anchors, 0);
                    assert!(!m.is_downed_frame);
                    assert!(!m.is_reviving_green);
                    assert!(m.is_defib_alive_frame);
                }
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn test_arms_with_one_missing_anchor() {
        if !screenshots_present() {
            return;
        }
        let t = Thresholds::default();

        let mut no_b = extract_rois_from_png(IMG_DOWNED, PixelFormat::Bgra, 0);
        zero_roi(&mut no_b[RoiId::DamageLogB as usize]);
        let m1 = analyze_rois(&roi_set(&no_b), &t);
        assert_eq!(m1.downed_anchors, 2);
        assert!(m1.is_downed_frame);

        let mut no_rb = extract_rois_from_png(IMG_DOWNED, PixelFormat::Bgra, 0);
        zero_roi(&mut no_rb[RoiId::RightBottom as usize]);
        let m2 = analyze_rois(&roi_set(&no_rb), &t);
        assert_eq!(m2.downed_anchors, 1);
        assert!(!m2.is_downed_frame);
    }

    #[test]
    fn test_state_machine_real_sequences() {
        if !screenshots_present() {
            return;
        }
        let t = Thresholds::default();
        let m_downed = analyze_rois(&roi_set(&extract_rois_from_png(IMG_DOWNED, PixelFormat::Bgra, 0)), &t);
        let m_rev1 = analyze_rois(&roi_set(&extract_rois_from_png(IMG_REVIVE_1, PixelFormat::Bgra, 0)), &t);
        let m_rev2 = analyze_rois(&roi_set(&extract_rois_from_png(IMG_REVIVE_2, PixelFormat::Bgra, 0)), &t);
        let m_rev3 = analyze_rois(&roi_set(&extract_rois_from_png(IMG_REVIVE_3, PixelFormat::Bgra, 0)), &t);
        let m_alive = analyze_rois(&roi_set(&extract_rois_from_png(IMG_ALIVE, PixelFormat::Bgra, 0)), &t);
        let m_menu = analyze_rois(&roi_set(&extract_rois_from_png(IMG_MENU, PixelFormat::Bgra, 0)), &t);

        let t0 = Instant::now();

        // 1. Disarmed -> alive / menu never arms or wakes
        let mut sm = ReviveStateMachine::new(2, 3, Duration::from_secs(5));
        for i in 0..5 {
            assert_eq!(sm.update(&m_alive, t0 + Duration::from_millis(i * 300)), None);
            assert_eq!(sm.update(&m_menu, t0 + Duration::from_millis(i * 300 + 100)), None);
            assert_eq!(sm.state(), WatchState::Disarmed);
        }

        // 2. downed -> revive1 -> revive2 fires HandsOrMedkit
        assert_eq!(sm.update(&m_downed, t0), None);
        assert_eq!(sm.update(&m_downed, t0 + Duration::from_millis(300)), Some(TransitionEvent::Armed));
        assert_eq!(sm.state(), WatchState::ArmedDowned);
        assert_eq!(sm.update(&m_rev1, t0 + Duration::from_millis(600)), None);
        assert_eq!(
            sm.update(&m_rev2, t0 + Duration::from_millis(900)),
            Some(TransitionEvent::Wake(WakeReason::HandsOrMedkit))
        );
        assert_eq!(sm.state(), WatchState::Cooldown);
        // Cooldown suppresses repeated wakes
        assert_eq!(sm.update(&m_rev3, t0 + Duration::from_millis(1200)), None);
        assert_eq!(sm.update(&m_alive, t0 + Duration::from_millis(1500)), None);
        // After cooldown expires, returns to Disarmed
        assert_eq!(sm.update(&m_alive, t0 + Duration::from_secs(7)), None);
        assert_eq!(sm.state(), WatchState::Disarmed);

        // 3. downed -> alive fires Defibrillator
        let mut sm2 = ReviveStateMachine::new(2, 3, Duration::from_secs(5));
        assert_eq!(sm2.update(&m_downed, t0), None);
        assert_eq!(sm2.update(&m_downed, t0 + Duration::from_millis(300)), Some(TransitionEvent::Armed));
        assert_eq!(sm2.update(&m_alive, t0 + Duration::from_millis(600)), None);
        assert_eq!(
            sm2.update(&m_alive, t0 + Duration::from_millis(900)),
            Some(TransitionEvent::Wake(WakeReason::Defibrillator))
        );

        // 4. downed -> menu disarms cleanly without wake
        let mut sm3 = ReviveStateMachine::new(2, 3, Duration::from_secs(5));
        assert_eq!(sm3.update(&m_downed, t0), None);
        assert_eq!(sm3.update(&m_downed, t0 + Duration::from_millis(300)), Some(TransitionEvent::Armed));
        assert_eq!(sm3.update(&m_menu, t0 + Duration::from_millis(600)), None);
        assert_eq!(sm3.update(&m_menu, t0 + Duration::from_millis(900)), None);
        assert_eq!(sm3.update(&m_menu, t0 + Duration::from_millis(1200)), Some(TransitionEvent::Disarmed));
        assert_eq!(sm3.state(), WatchState::Disarmed);

        // 5. Alt-tabbed directly during green revive wakes cleanly
        let mut sm4 = ReviveStateMachine::new(2, 3, Duration::from_secs(5));
        assert_eq!(sm4.update(&m_rev1, t0), None);
        assert_eq!(
            sm4.update(&m_rev3, t0 + Duration::from_millis(300)),
            Some(TransitionEvent::Wake(WakeReason::HandsOrMedkit))
        );
    }

    #[test]
    fn test_strict_defib_mode_ignores_early_green() {
        let t0 = Instant::now();
        let downed = HudMetrics {
            in_match: true,
            top_black_vignette: true,
            downed_anchors: 3,
            is_downed_frame: true,
            ..Default::default()
        };
        let reviving = HudMetrics {
            in_match: true,
            top_black_vignette: true,
            downed_anchors: 3,
            is_downed_frame: true,
            is_reviving_green: true,
            ..Default::default()
        };
        let alive = HudMetrics {
            in_match: true,
            top_black_vignette: false,
            downed_anchors: 0,
            is_defib_alive_frame: true,
            ..Default::default()
        };

        let mut sm = ReviveStateMachine::new(2, 3, Duration::from_secs(5));
        assert_eq!(sm.update_with_mode(&downed, t0, SmartMode::StrictDefib), None);
        assert_eq!(
            sm.update_with_mode(&downed, t0 + Duration::from_millis(300), SmartMode::StrictDefib),
            Some(TransitionEvent::Armed)
        );
        // Green progress should NOT wake in StrictDefib mode.
        assert_eq!(
            sm.update_with_mode(&reviving, t0 + Duration::from_millis(600), SmartMode::StrictDefib),
            None
        );
        assert_eq!(
            sm.update_with_mode(&reviving, t0 + Duration::from_millis(900), SmartMode::StrictDefib),
            None
        );
        assert_eq!(sm.state(), WatchState::ArmedDowned);

        // Once actually back up (defib / knock HUD vanished), it wakes!
        assert_eq!(
            sm.update_with_mode(&alive, t0 + Duration::from_millis(1200), SmartMode::StrictDefib),
            None
        );
        assert_eq!(
            sm.update_with_mode(&alive, t0 + Duration::from_millis(1500), SmartMode::StrictDefib),
            Some(TransitionEvent::Wake(WakeReason::Defibrillator))
        );
    }

    #[test]
    fn test_faction_select_state_machine_and_oneshot() {
        let t0 = Instant::now();
        let faction = HudMetrics {
            in_match: false,
            top_avg_lum: 25.0,
            top_avg_sat: 0.0,
            faction_blue_ratio: 0.30,
            faction_red_ratio: 0.22,
            faction_green_ratio: 0.24,
            is_faction_select_frame: true,
            ..Default::default()
        };
        let loading = HudMetrics {
            in_match: false,
            top_avg_lum: 25.0,
            top_avg_sat: 0.0,
            is_faction_select_frame: false,
            ..Default::default()
        };

        // Disabled option never wakes on faction select
        let mut sm_off = ReviveStateMachine::new(2, 3, Duration::from_secs(5));
        for i in 0..4 {
            assert_eq!(
                sm_off.update_with_options(
                    &faction,
                    t0 + Duration::from_millis(i * 300),
                    ReviveTrigger::AnyStart,
                    false
                ),
                None
            );
        }

        // Enabled option wakes after confirm_frames, then suppresses spam while still on faction screen
        let mut sm = ReviveStateMachine::new(2, 3, Duration::from_secs(5));
        assert_eq!(
            sm.update_with_options(&faction, t0, ReviveTrigger::AnyStart, true),
            None
        );
        assert_eq!(
            sm.update_with_options(
                &faction,
                t0 + Duration::from_millis(300),
                ReviveTrigger::AnyStart,
                true
            ),
            Some(TransitionEvent::Wake(WakeReason::FactionSelect))
        );
        // Even after cooldown expires, still on same faction screen -> no repeat wake
        assert_eq!(
            sm.update_with_options(&faction, t0 + Duration::from_secs(7), ReviveTrigger::AnyStart, true),
            None
        );
        assert_eq!(
            sm.update_with_options(
                &faction,
                t0 + Duration::from_secs(8),
                ReviveTrigger::AnyStart,
                true
            ),
            None
        );
        // Leaving faction screen for disarm_frames re-arms it for the next match
        for i in 0..3 {
            assert_eq!(
                sm.update_with_options(
                    &loading,
                    t0 + Duration::from_secs(9 + i),
                    ReviveTrigger::AnyStart,
                    true
                ),
                None
            );
        }
        assert_eq!(
            sm.update_with_options(&faction, t0 + Duration::from_secs(13), ReviveTrigger::AnyStart, true),
            None
        );
        assert_eq!(
            sm.update_with_options(&faction, t0 + Duration::from_secs(14), ReviveTrigger::AnyStart, true),
            Some(TransitionEvent::Wake(WakeReason::FactionSelect))
        );
    }

    #[test]
    fn test_real_faction_select_and_loading_screenshots() {
        let p_load = r"C:\Users\Volodymyr\.gemini\antigravity\brain\dda2de4f-0e18-4193-81b2-3e8f57688d35\.user_uploaded\media_1798576624556_d97c0199.jpg";
        let p_faction = r"C:\Users\Volodymyr\.gemini\antigravity\brain\dda2de4f-0e18-4193-81b2-3e8f57688d35\.user_uploaded\media_1798576635444_d55e4053.jpg";
        let p_deploy = r"C:\Users\Volodymyr\.gemini\antigravity\brain\dda2de4f-0e18-4193-81b2-3e8f57688d35\.user_uploaded\media_1798576640029_fc93390a.jpg";
        if ![p_load, p_faction, p_deploy]
            .iter()
            .all(|p| Path::new(p).exists())
        {
            return;
        }
        let t = Thresholds::default();

        let m_load = analyze_rois(&roi_set(&extract_rois_from_png(p_load, PixelFormat::Bgra, 0)), &t);
        let m_faction = analyze_rois(&roi_set(&extract_rois_from_png(p_faction, PixelFormat::Bgra, 0)), &t);
        let m_deploy = analyze_rois(&roi_set(&extract_rois_from_png(p_deploy, PixelFormat::Bgra, 0)), &t);

        assert!(!m_load.is_faction_select_frame, "OZETI loading must not trigger faction select");
        assert!(!m_deploy.is_faction_select_frame, "Deploying screen must not trigger faction select");
        assert!(
            m_faction.is_faction_select_frame,
            "Faction select must trigger (lum={:.1} sat={:.1} b={:.3} r={:.3} g={:.3})",
            m_faction.top_avg_lum,
            m_faction.top_avg_sat,
            m_faction.faction_blue_ratio,
            m_faction.faction_red_ratio,
            m_faction.faction_green_ratio
        );
    }
}
