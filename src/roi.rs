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
}

impl RoiId {
    pub const COUNT: usize = 6;
    pub const ALL: [RoiId; Self::COUNT] = [
        Self::TopVignette,
        Self::TeamIcons,
        Self::DamageLogB,
        Self::RightBottom,
        Self::ReviveCircle,
        Self::BottomGlow,
    ];

    pub const fn norm_rect(self) -> NormRect {
        match self {
            Self::TopVignette => TOP_VIGNETTE,
            Self::TeamIcons => TEAM_ICONS,
            Self::DamageLogB => DAMAGE_LOG_B,
            Self::RightBottom => RIGHT_BOTTOM,
            Self::ReviveCircle => REVIVE_CIRCLE,
            Self::BottomGlow => BOTTOM_GLOW,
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

pub struct RoiSet<'a> {
    pub top_vignette: RoiBuffer<'a>,
    pub team_icons: RoiBuffer<'a>,
    pub damage_log_b: RoiBuffer<'a>,
    pub right_bottom: RoiBuffer<'a>,
    pub revive_circle: RoiBuffer<'a>,
    pub bottom_glow: RoiBuffer<'a>,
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
        ]
        .into_iter()
        .max()
        .unwrap_or(0)
    }
}
