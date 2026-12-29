#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoiAnchor {
    TopCenter,
    Center,
    BottomCenter,
    BottomLeft,
    MiddleRight,
    BottomRight,
}

/// Returns a short aspect ratio tag for non-16:9 frames (used in UI badge & logs).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn aspect_label(frame_w: u32, frame_h: u32) -> Option<&'static str> {
    if frame_w == 0 || frame_h == 0 {
        return None;
    }
    let aspect = frame_w as f32 / frame_h as f32;
    let std_16_9 = 16.0_f32 / 9.0_f32;
    if (aspect - std_16_9).abs() <= 0.04 {
        None
    } else if aspect >= 3.1 {
        Some("32:9")
    } else if aspect >= 2.15 {
        Some("21:9")
    } else if aspect <= 1.66 {
        Some("16:10")
    } else {
        Some("WIDE")
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NormRect {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl NormRect {
    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self { x1, y1, x2, y2 }
    }

    pub fn to_pixel_rect(self, frame_w: u32, frame_h: u32) -> Option<PixelRect> {
        if frame_w == 0 || frame_h == 0 {
            return None;
        }
        let x1 = (self.x1 * frame_w as f32).round().clamp(0.0, frame_w as f32) as u32;
        let y1 = (self.y1 * frame_h as f32).round().clamp(0.0, frame_h as f32) as u32;
        let x2 = (self.x2 * frame_w as f32).round().clamp(0.0, frame_w as f32) as u32;
        let y2 = (self.y2 * frame_h as f32).round().clamp(0.0, frame_h as f32) as u32;
        if x2 <= x1 || y2 <= y1 {
            return None;
        }
        Some(PixelRect {
            left: x1,
            top: y1,
            right: x2,
            bottom: y2,
        })
    }

    /// Maps a 16:9-calibrated normalized rect onto any aspect ratio (16:9, 21:9, 32:9, 16:10).
    /// On standard 16:9 frames this is pixel-identical to `to_pixel_rect`.
    pub fn to_pixel_rect_anchored(
        self,
        frame_w: u32,
        frame_h: u32,
        anchor: RoiAnchor,
    ) -> Option<PixelRect> {
        if frame_w == 0 || frame_h == 0 {
            return None;
        }
        let fw = frame_w as f32;
        let fh = frame_h as f32;
        let aspect = fw / fh;
        let std_16_9 = 16.0_f32 / 9.0_f32;

        if (aspect - std_16_9).abs() <= 0.02 {
            return self.to_pixel_rect(frame_w, frame_h);
        }

        let (vw, vh) = if aspect > std_16_9 {
            // Ultrawide (21:9 / 32:9): HUD scales by height, virtual 16:9 width = fh * 16/9
            (fh * std_16_9, fh)
        } else {
            // Taller screens (16:10): HUD scales by width, virtual 16:9 height = fw * 9/16
            (fw, fw / std_16_9)
        };

        let map_x = |nx: f32| -> f32 {
            match anchor {
                RoiAnchor::TopCenter | RoiAnchor::Center | RoiAnchor::BottomCenter => {
                    fw * 0.5 + (nx - 0.5) * vw
                }
                RoiAnchor::BottomLeft => nx * vw,
                RoiAnchor::MiddleRight | RoiAnchor::BottomRight => fw - (1.0 - nx) * vw,
            }
        };

        let map_y = |ny: f32| -> f32 {
            match anchor {
                RoiAnchor::TopCenter => ny * vh,
                RoiAnchor::Center | RoiAnchor::MiddleRight => fh * 0.5 + (ny - 0.5) * vh,
                RoiAnchor::BottomCenter | RoiAnchor::BottomLeft | RoiAnchor::BottomRight => {
                    fh - (1.0 - ny) * vh
                }
            }
        };

        let x1 = map_x(self.x1).round().clamp(0.0, fw) as u32;
        let y1 = map_y(self.y1).round().clamp(0.0, fh) as u32;
        let x2 = map_x(self.x2).round().clamp(0.0, fw) as u32;
        let y2 = map_y(self.y2).round().clamp(0.0, fh) as u32;
        if x2 <= x1 || y2 <= y1 {
            return None;
        }
        Some(PixelRect {
            left: x1,
            top: y1,
            right: x2,
            bottom: y2,
        })
    }

    /// Maps a global normalized sub-rect into local pixel coordinates inside `parent`.
    pub fn to_local_pixel_rect(self, parent: NormRect, buf_w: u32, buf_h: u32) -> Option<PixelRect> {
        let pw = parent.x2 - parent.x1;
        let ph = parent.y2 - parent.y1;
        if pw <= 0.0 || ph <= 0.0 || buf_w == 0 || buf_h == 0 {
            return None;
        }
        let lx1 = ((self.x1 - parent.x1) / pw * buf_w as f32)
            .round()
            .clamp(0.0, buf_w as f32) as u32;
        let ly1 = ((self.y1 - parent.y1) / ph * buf_h as f32)
            .round()
            .clamp(0.0, buf_h as f32) as u32;
        let lx2 = ((self.x2 - parent.x1) / pw * buf_w as f32)
            .round()
            .clamp(0.0, buf_w as f32) as u32;
        let ly2 = ((self.y2 - parent.y1) / ph * buf_h as f32)
            .round()
            .clamp(0.0, buf_h as f32) as u32;
        if lx2 <= lx1 || ly2 <= ly1 {
            return None;
        }
        Some(PixelRect {
            left: lx1,
            top: ly1,
            right: lx2,
            bottom: ly2,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

impl PixelRect {
    #[inline]
    pub fn width(self) -> u32 {
        self.right.saturating_sub(self.left)
    }

    #[inline]
    pub fn height(self) -> u32 {
        self.bottom.saturating_sub(self.top)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    Bgra,
    #[cfg_attr(not(test), allow(dead_code))]
    Rgb,
}

impl PixelFormat {
    #[inline]
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Bgra => 4,
            Self::Rgb => 3,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct RoiBuffer<'a> {
    pub width: u32,
    pub height: u32,
    pub row_pitch: usize,
    pub format: PixelFormat,
    pub data: &'a [u8],
}

impl<'a> RoiBuffer<'a> {
    pub fn new(
        width: u32,
        height: u32,
        row_pitch: usize,
        format: PixelFormat,
        data: &'a [u8],
    ) -> Self {
        Self {
            width,
            height,
            row_pitch,
            format,
            data,
        }
    }

    pub fn for_each_in(&self, rect: PixelRect, mut f: impl FnMut(u8, u8, u8)) {
        let right = rect.right.min(self.width);
        let bottom = rect.bottom.min(self.height);
        let bpp = self.format.bytes_per_pixel();
        for y in rect.top.min(bottom)..bottom {
            let row_start = y as usize * self.row_pitch;
            for x in rect.left.min(right)..right {
                let idx = row_start + x as usize * bpp;
                if idx + bpp <= self.data.len() {
                    let (r, g, b) = match self.format {
                        PixelFormat::Bgra => {
                            (self.data[idx + 2], self.data[idx + 1], self.data[idx])
                        }
                        PixelFormat::Rgb => (self.data[idx], self.data[idx + 1], self.data[idx + 2]),
                    };
                    f(r, g, b);
                }
            }
        }
    }

    pub fn max_lum(&self) -> u8 {
        let mut max_v = 0u8;
        let full = PixelRect {
            left: 0,
            top: 0,
            right: self.width,
            bottom: self.height,
        };
        self.for_each_in(full, |r, g, b| {
            let lum = ((r as u16 + g as u16 + b as u16) / 3) as u8;
            if lum > max_v {
                max_v = lum;
            }
        });
        max_v
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum RoiId {
    TopVignette = 0,
    TeamIcons = 1,
    DamageLogB = 2,
    RightBottom = 3,
    ReviveCircle = 4,
    BottomGlow = 5,
    FactionSelect = 6,
}

impl RoiId {
    pub const COUNT: usize = 7;
    pub const ALL: [RoiId; Self::COUNT] = [
        Self::TopVignette,
        Self::TeamIcons,
        Self::DamageLogB,
        Self::RightBottom,
        Self::ReviveCircle,
        Self::BottomGlow,
        Self::FactionSelect,
    ];

    pub const fn norm_rect(self) -> NormRect {
        match self {
            Self::TopVignette => TOP_VIGNETTE,
            Self::TeamIcons => TEAM_ICONS,
            Self::DamageLogB => DAMAGE_LOG_B,
            Self::RightBottom => RIGHT_BOTTOM,
            Self::ReviveCircle => REVIVE_CIRCLE,
            Self::BottomGlow => BOTTOM_GLOW,
            Self::FactionSelect => FACTION_SELECT,
        }
    }

    pub const fn anchor(self) -> RoiAnchor {
        match self {
            Self::TopVignette => RoiAnchor::TopCenter,
            Self::TeamIcons => RoiAnchor::BottomLeft,
            Self::DamageLogB => RoiAnchor::MiddleRight,
            Self::RightBottom => RoiAnchor::BottomRight,
            Self::ReviveCircle => RoiAnchor::BottomCenter,
            Self::BottomGlow => RoiAnchor::BottomCenter,
            Self::FactionSelect => RoiAnchor::Center,
        }
    }
}

// Primary capture ROIs (copied individually from GPU via CopySubresourceRegion)
pub const TOP_VIGNETTE: NormRect = NormRect::new(0.480, 0.015, 0.520, 0.050);
pub const TEAM_ICONS: NormRect = NormRect::new(0.045, 0.912, 0.152, 0.940);
pub const DAMAGE_LOG_B: NormRect = NormRect::new(0.867, 0.629, 0.877, 0.647);
pub const RIGHT_BOTTOM: NormRect = NormRect::new(0.865, 0.905, 0.980, 0.960);
pub const REVIVE_CIRCLE: NormRect = NormRect::new(0.460, 0.800, 0.540, 0.955);
pub const BOTTOM_GLOW: NormRect = NormRect::new(0.430, 0.955, 0.570, 0.995);
pub const FACTION_SELECT: NormRect = NormRect::new(0.385, 0.440, 0.615, 0.550);

// Sub-ROIs inside TEAM_ICONS
pub const SUB_BLUE_ICON: NormRect = NormRect::new(0.048, 0.915, 0.058, 0.935);
pub const SUB_RED_ICON: NormRect = NormRect::new(0.093, 0.915, 0.103, 0.935);
pub const SUB_GREEN_ICON: NormRect = NormRect::new(0.138, 0.915, 0.148, 0.935);

// Sub-ROIs inside RIGHT_BOTTOM
pub const SUB_RYADOM_BAR: NormRect = NormRect::new(0.8675, 0.910, 0.9775, 0.921);
pub const SUB_HP_HEART: NormRect = NormRect::new(0.9420, 0.9458, 0.9490, 0.9564);
pub const SUB_HP_D1: NormRect = NormRect::new(0.9515, 0.9449, 0.9560, 0.9564);
pub const SUB_HP_D2: NormRect = NormRect::new(0.9560, 0.9449, 0.9605, 0.9564);
pub const SUB_HP_D3: NormRect = NormRect::new(0.9605, 0.9449, 0.9655, 0.9564);

// Sub-ROIs inside REVIVE_CIRCLE
pub const SUB_REVIVE_CENTER: NormRect = NormRect::new(0.464, 0.804, 0.536, 0.955);
pub const SUB_REVIVE_LABEL: NormRect = NormRect::new(0.460, 0.800, 0.540, 0.818);

// Sub-ROIs inside FACTION_SELECT (blue left, red center, green right)
pub const SUB_FACTION_BLUE: NormRect = NormRect::new(0.390, 0.445, 0.450, 0.545);
pub const SUB_FACTION_RED: NormRect = NormRect::new(0.470, 0.445, 0.530, 0.545);
pub const SUB_FACTION_GREEN: NormRect = NormRect::new(0.550, 0.445, 0.610, 0.545);

pub struct RoiSet<'a> {
    pub top_vignette: RoiBuffer<'a>,
    pub team_icons: RoiBuffer<'a>,
    pub damage_log_b: RoiBuffer<'a>,
    pub right_bottom: RoiBuffer<'a>,
    pub revive_circle: RoiBuffer<'a>,
    pub bottom_glow: RoiBuffer<'a>,
    pub faction_select: RoiBuffer<'a>,
}

impl<'a> RoiSet<'a> {
    pub fn max_lum(&self) -> u8 {
        [
            self.top_vignette.max_lum(),
            self.team_icons.max_lum(),
            self.damage_log_b.max_lum(),
            self.right_bottom.max_lum(),
            self.revive_circle.max_lum(),
            self.bottom_glow.max_lum(),
            self.faction_select.max_lum(),
        ]
        .into_iter()
        .max()
        .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_anchored_roi_16_9_parity_and_ultrawide_16_10() {
        // 16:9 must be pixel-identical to to_pixel_rect
        for id in RoiId::ALL {
            let plain = id.norm_rect().to_pixel_rect(2560, 1440);
            let anchored = id.norm_rect().to_pixel_rect_anchored(2560, 1440, id.anchor());
            assert_eq!(plain, anchored, "16:9 mismatch on {id:?}");
        }
        assert_eq!(aspect_label(2560, 1440), None);
        assert_eq!(aspect_label(3440, 1440), Some("21:9"));
        assert_eq!(aspect_label(5120, 1440), Some("32:9"));
        assert_eq!(aspect_label(2560, 1600), Some("16:10"));

        // 21:9 (3440x1440): centered ROIs stay centered around x=1720, corner ROIs stay locked to edges
        let fc_21_9 = FACTION_SELECT
            .to_pixel_rect_anchored(3440, 1440, RoiAnchor::Center)
            .unwrap();
        let center_x = (fc_21_9.left + fc_21_9.right) / 2;
        assert!((center_x as i32 - 1720).abs() <= 1, "center_x={center_x}");

        let team_21_9 = TEAM_ICONS
            .to_pixel_rect_anchored(3440, 1440, RoiAnchor::BottomLeft)
            .unwrap();
        assert_eq!(team_21_9.left, (0.045 * 2560.0_f32).round() as u32);

        let rb_21_9 = RIGHT_BOTTOM
            .to_pixel_rect_anchored(3440, 1440, RoiAnchor::BottomRight)
            .unwrap();
        assert_eq!(rb_21_9.right, 3440 - ((1.0 - 0.980) * 2560.0_f32).round() as u32);

        // 16:10 (2560x1600): faction select centered at y=800, bottom HUD locked to bottom edge
        let fc_16_10 = FACTION_SELECT
            .to_pixel_rect_anchored(2560, 1600, RoiAnchor::Center)
            .unwrap();
        let center_y = (fc_16_10.top + fc_16_10.bottom) / 2;
        assert!((center_y as i32 - 793).abs() <= 2, "center_y={center_y}");
        let team_16_10 = TEAM_ICONS
            .to_pixel_rect_anchored(2560, 1600, RoiAnchor::BottomLeft)
            .unwrap();
        assert_eq!(team_16_10.bottom, 1600 - ((1.0 - 0.940) * 1440.0_f32).round() as u32);
    }
}
