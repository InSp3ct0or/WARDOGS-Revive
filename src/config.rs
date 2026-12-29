use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UiLang {
    #[default]
    En,
    Ru,
    De,
    Uk,
}

impl UiLang {
    pub const ALL: [UiLang; 4] = [UiLang::En, UiLang::Ru, UiLang::De, UiLang::Uk];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Ru => "РУССКИЙ",
            Self::En => "ENGLISH",
            Self::De => "DEUTSCH",
            Self::Uk => "УКРАЇНСЬКА",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SmartMode {
    /// Стандартный: срабатывает сразу при начале реса, разворачивает игру, звук «Тактический медик».
    #[default]
    SmartAuto,
    /// Тихий режим: не перехватывает фокус; мягкий звук, мигание и всплывашка.
    SoftNotify,
    /// Только когда реально встал (дефибриллятор / полное снятие HUD нока).
    StrictDefib,
    /// Кино / YouTube: не перебивает фуллскрин-видео, автопауза медиа, сигнал при респавне, AFK-повтор.
    CinemaMode,
    /// Экономный: интервал опроса 600 мс в бою и 1500 мс в меню — минимум нагрузки.
    EcoMonitor,
    /// Свой режим: включается автоматически, если настройки изменены вручную и не совпадают с пресетами.
    Custom,
}

impl SmartMode {
    /// 5 встроенных пресетов (для сравнения и автоопределения).
    pub const PRESETS: [SmartMode; 5] = [
        SmartMode::SmartAuto,
        SmartMode::SoftNotify,
        SmartMode::StrictDefib,
        SmartMode::CinemaMode,
        SmartMode::EcoMonitor,
    ];

    /// Все 6 карточек в интерфейсе (5 пресетов + Свой режим).
    pub const ALL: [SmartMode; 6] = [
        SmartMode::SmartAuto,
        SmartMode::SoftNotify,
        SmartMode::StrictDefib,
        SmartMode::CinemaMode,
        SmartMode::EcoMonitor,
        SmartMode::Custom,
    ];

    pub const fn label_ru(self) -> &'static str {
        match self {
            Self::SmartAuto => "АВТОВОЗВРАТ",
            Self::SoftNotify => "ТИХИЙ РЕЖИМ",
            Self::StrictDefib => "ТОЛЬКО КОГДА ВСТАЛ",
            Self::CinemaMode => "КИНО / YOUTUBE",
            Self::EcoMonitor => "ЭКОНОМНЫЙ",
            Self::Custom => "СВОЙ РЕЖИМ",
        }
    }

    pub const fn title_case_ru(self) -> &'static str {
        match self {
            Self::SmartAuto => "Автовозврат",
            Self::SoftNotify => "Тихий режим",
            Self::StrictDefib => "Только когда встал",
            Self::CinemaMode => "Кино / YouTube",
            Self::EcoMonitor => "Экономный",
            Self::Custom => "Свой режим",
        }
    }

    pub const fn badge_ru(self) -> &'static str {
        match self {
            Self::SmartAuto => "ПО УМОЛЧАНИЮ",
            Self::SoftNotify => "БЕЗ ФОКУСА",
            Self::StrictDefib => "100% РЕС",
            Self::CinemaMode => "МЕДИА + ВИДЕО",
            Self::EcoMonitor => "МИН. НАГРУЗКА",
            Self::Custom => "КАСТОМ",
        }
    }

    pub const fn short_label_ru(self) -> &'static str {
        match self {
            Self::SmartAuto => "Автовозврат",
            Self::SoftNotify => "Тихий",
            Self::StrictDefib => "Когда встал",
            Self::CinemaMode => "Кино / YouTube",
            Self::EcoMonitor => "Экономный",
            Self::Custom => "Свой режим",
        }
    }

    pub const fn description_ru(self) -> &'static str {
        match self {
            Self::SmartAuto => {
                "Разворачивает игру сразу при начале реса руками, аптечкой или дефибом. Защита печати включена."
            }
            Self::SoftNotify => {
                "Не крадёт фокус окон. Подаёт мягкий звук, показывает всплывашку WARDOGS и мигает внизу."
            }
            Self::StrictDefib => {
                "Не дёргает на начале реса — вернёт в игру, только когда ты уже на ногах или после дефибриллятора."
            }
            Self::CinemaMode => {
                "Не перебивает фуллскрин-видео, ставит ролик на паузу при возврате, оповещает о респавне и повторяет сигнал."
            }
            Self::EcoMonitor => {
                "Редкий опрос экрана (0.6 с в бою, 1.5 с в меню) и быстрый возврат с минимальной нагрузкой."
            }
            Self::Custom => {
                "Включается сам, когда ты меняешь параметры вручную. Все настройки всегда видны во вкладке «Настройки»."
            }
        }
    }

    pub const fn menu_id(self) -> usize {
        match self {
            Self::SmartAuto => 1010,
            Self::SoftNotify => 1011,
            Self::StrictDefib => 1012,
            Self::CinemaMode => 1013,
            Self::EcoMonitor => 1014,
            Self::Custom => 1015,
        }
    }

    pub const fn from_menu_id(id: usize) -> Option<Self> {
        match id {
            1010 => Some(Self::SmartAuto),
            1011 => Some(Self::SoftNotify),
            1012 => Some(Self::StrictDefib),
            1013 => Some(Self::CinemaMode),
            1014 => Some(Self::EcoMonitor),
            1015 => Some(Self::Custom),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ReviveTrigger {
    /// Сразу при начале поднятия (руки / аптечка / дефибриллятор).
    #[default]
    AnyStart,
    /// Только когда персонаж реально встал / после дефибриллятора.
    FullReviveOnly,
}

impl ReviveTrigger {
    pub const ALL: [ReviveTrigger; 2] = [ReviveTrigger::AnyStart, ReviveTrigger::FullReviveOnly];

    pub const fn label_ru(self) -> &'static str {
        match self {
            Self::AnyStart => "СРАЗУ ПРИ НАЧАЛЕ РЕСА",
            Self::FullReviveOnly => "ТОЛЬКО КОГДА ВСТАЛ / ДЕФИБ",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SoundProfile {
    /// Восходящий тактико-медицинский перезвон (E5 -> A5 -> C#6).
    #[default]
    TacticalMedic,
    /// Короткий чёткий радио-пинг отряда.
    RadioComms,
    /// Мягкий, спокойный двойной колокольчик для наушников.
    SoftPing,
}

impl SoundProfile {
    pub const ALL: [SoundProfile; 3] = [
        SoundProfile::TacticalMedic,
        SoundProfile::RadioComms,
        SoundProfile::SoftPing,
    ];

    pub const fn label_ru(self) -> &'static str {
        match self {
            Self::TacticalMedic => "ТАКТИЧЕСКИЙ МЕДИК",
            Self::RadioComms => "КОРОТКАЯ РАЦИЯ",
            Self::SoftPing => "МЯГКИЙ ПИНГ",
        }
    }
}

/// Набор игровых параметров, полностью определяющих пресет (без системных настроек вроде громкости и автозапуска).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetProfile {
    pub revive_trigger: ReviveTrigger,
    pub poll_interval_ms: u64,
    pub adaptive_menu_polling: bool,
    pub bring_to_front: bool,
    pub play_sound: bool,
    pub flash_taskbar: bool,
    pub toast_overlay: bool,
    pub respect_fullscreen_other: bool,
    pub notify_on_bleedout: bool,
    pub pause_media_on_wake: bool,
    pub typing_guard: bool,
    pub afk_repeat_alert: bool,
    pub sound_profile: SoundProfile,
}

impl SmartMode {
    pub const fn profile(self) -> Option<PresetProfile> {
        match self {
            Self::SmartAuto => Some(PresetProfile {
                revive_trigger: ReviveTrigger::AnyStart,
                poll_interval_ms: 300,
                adaptive_menu_polling: true,
                bring_to_front: true,
                play_sound: true,
                flash_taskbar: true,
                toast_overlay: true,
                respect_fullscreen_other: false,
                notify_on_bleedout: false,
                pause_media_on_wake: false,
                typing_guard: true,
                afk_repeat_alert: false,
                sound_profile: SoundProfile::TacticalMedic,
            }),
            Self::SoftNotify => Some(PresetProfile {
                revive_trigger: ReviveTrigger::AnyStart,
                poll_interval_ms: 300,
                adaptive_menu_polling: true,
                bring_to_front: false,
                play_sound: true,
                flash_taskbar: true,
                toast_overlay: true,
                respect_fullscreen_other: true,
                notify_on_bleedout: false,
                pause_media_on_wake: false,
                typing_guard: false,
                afk_repeat_alert: false,
                sound_profile: SoundProfile::SoftPing,
            }),
            Self::StrictDefib => Some(PresetProfile {
                revive_trigger: ReviveTrigger::FullReviveOnly,
                poll_interval_ms: 300,
                adaptive_menu_polling: true,
                bring_to_front: true,
                play_sound: true,
                flash_taskbar: true,
                toast_overlay: true,
                respect_fullscreen_other: false,
                notify_on_bleedout: false,
                pause_media_on_wake: false,
                typing_guard: true,
                afk_repeat_alert: false,
                sound_profile: SoundProfile::TacticalMedic,
            }),
            Self::CinemaMode => Some(PresetProfile {
                revive_trigger: ReviveTrigger::AnyStart,
                poll_interval_ms: 300,
                adaptive_menu_polling: true,
                bring_to_front: true,
                play_sound: true,
                flash_taskbar: true,
                toast_overlay: true,
                respect_fullscreen_other: true,
                notify_on_bleedout: true,
                pause_media_on_wake: true,
                typing_guard: true,
                afk_repeat_alert: true,
                sound_profile: SoundProfile::SoftPing,
            }),
            Self::EcoMonitor => Some(PresetProfile {
                revive_trigger: ReviveTrigger::AnyStart,
                poll_interval_ms: 600,
                adaptive_menu_polling: true,
                bring_to_front: true,
                play_sound: true,
                flash_taskbar: true,
                toast_overlay: true,
                respect_fullscreen_other: false,
                notify_on_bleedout: false,
                pause_media_on_wake: false,
                typing_guard: false,
                afk_repeat_alert: false,
                sound_profile: SoundProfile::RadioComms,
            }),
            Self::Custom => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Config {
    pub window_title_contains: String,
    pub window_class: String,
    pub poll_interval_ms: u64,
    pub focus_check_interval_ms: u64,
    pub confirm_frames: u32,
    pub disarm_frames: u32,
    pub cooldown_secs: u64,

    // Поведение при поднятии (синхронизируется с пресетами)
    pub revive_trigger: ReviveTrigger,
    pub bring_to_front: bool,
    pub play_sound: bool,
    pub flash_taskbar: bool,
    pub toast_overlay: bool,
    pub respect_fullscreen_other: bool,
    pub notify_on_bleedout: bool,
    pub pause_media_on_wake: bool,
    pub typing_guard: bool,
    pub afk_repeat_alert: bool,
    pub adaptive_menu_polling: bool,
    pub sound_profile: SoundProfile,

    // Активный пресет (вычисляется или применяется)
    pub smart_mode: SmartMode,

    // Системные и аудио настройки (не сбрасывают пресет в Custom)
    pub language: UiLang,
    pub sound_volume: u8,
    pub tray_notifications: bool,
    pub minimize_to_tray: bool,
    pub start_minimized: bool,
    pub autostart_windows: bool,
    pub check_updates_on_startup: bool,
    pub dismissed_update_tag: Option<String>,

    // Сохранённый пользовательский пресет и счётчик ручных переключений (не влияют на определение пресета)
    pub custom_preset: Option<PresetProfile>,
    pub manual_toggles: BTreeMap<String, u32>,

    pub thresholds: Thresholds,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Thresholds {
    /// Maximum average luminance in top-center vignette ROI to consider the downed vignette active.
    pub top_vignette_max_avg_lum: f32,
    /// Minimum ratio of faction-colored pixels in each bottom-left team icon box.
    pub team_icon_min_ratio: f32,
    /// Minimum pure-white ratio inside the `[B]` damage log square badge.
    pub b_badge_min_ratio: f32,
    /// Minimum opaque neutral-grey ratio inside the `РЯДОМ` header bar.
    pub ryadom_bar_min_ratio: f32,
    /// Minimum bright-pixel ratio on the bottom-right heart icon when downed.
    pub heart_min_bright_ratio: f32,
    /// Minimum bright-pixel ratio on the units digit (`0`) of `000` HP when downed.
    pub hp_d3_min_bright_ratio: f32,
    /// Maximum bright-pixel ratio on leading zero digits (`00_`) when downed.
    pub hp_leading_zero_max_bright_ratio: f32,
    /// Minimum number of downed anchors (out of 3: `[B]`, `РЯДОМ`, `000`+heart) required to arm.
    pub min_downed_anchors: u8,
    /// Minimum bright-green pixel ratio in the center revive circle/icon.
    pub revive_center_green_min_ratio: f32,
    /// Minimum green pixel ratio in the `// ВАС ОЖИВЛЯЕТ //` strip.
    pub revive_label_green_min_ratio: f32,
    /// Minimum average `(G - R)` in the bottom glow strip under the revive circle.
    pub bottom_glow_min_g_minus_r: f32,
    /// Minimum average `(G - B)` in the bottom glow strip under the revive circle.
    pub bottom_glow_min_g_minus_b: f32,
}

impl Default for Config {
    fn default() -> Self {
        let p = SmartMode::SmartAuto.profile().unwrap();
        Self {
            window_title_contains: "WARDOGS".to_string(),
            window_class: "UnrealWindow".to_string(),
            poll_interval_ms: p.poll_interval_ms,
            focus_check_interval_ms: 500,
            confirm_frames: 2,
            disarm_frames: 4,
            cooldown_secs: 5,
            revive_trigger: p.revive_trigger,
            bring_to_front: p.bring_to_front,
            play_sound: p.play_sound,
            flash_taskbar: p.flash_taskbar,
            toast_overlay: p.toast_overlay,
            respect_fullscreen_other: p.respect_fullscreen_other,
            notify_on_bleedout: p.notify_on_bleedout,
            pause_media_on_wake: p.pause_media_on_wake,
            typing_guard: p.typing_guard,
            afk_repeat_alert: p.afk_repeat_alert,
            adaptive_menu_polling: p.adaptive_menu_polling,
            sound_profile: p.sound_profile,
            smart_mode: SmartMode::SmartAuto,
            language: UiLang::En,
            sound_volume: 80,
            tray_notifications: false,
            minimize_to_tray: true,
            start_minimized: false,
            autostart_windows: false,
            check_updates_on_startup: true,
            dismissed_update_tag: None,
            custom_preset: None,
            manual_toggles: BTreeMap::new(),
            thresholds: Thresholds::default(),
        }
    }
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            top_vignette_max_avg_lum: 15.0,
            team_icon_min_ratio: 0.05,
            b_badge_min_ratio: 0.25,
            ryadom_bar_min_ratio: 0.35,
            heart_min_bright_ratio: 0.18,
            hp_d3_min_bright_ratio: 0.10,
            hp_leading_zero_max_bright_ratio: 0.03,
            min_downed_anchors: 2,
            revive_center_green_min_ratio: 0.008,
            revive_label_green_min_ratio: 0.012,
            bottom_glow_min_g_minus_r: 12.0,
            bottom_glow_min_g_minus_b: 15.0,
        }
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub const DEFAULT_CONFIG_TOML: &str = r#"# Конфигурация WARDOGS-Revive
# ВАЖНО: Используйте "Оконный полноэкранный" (Borderless) и Alt+Tab (не Win+D).

window_title_contains = "WARDOGS"
window_class = "UnrealWindow"
poll_interval_ms = 300
focus_check_interval_ms = 500
confirm_frames = 2
disarm_frames = 4
cooldown_secs = 5

revive_trigger = "AnyStart"
bring_to_front = true
play_sound = true
flash_taskbar = true
toast_overlay = true
respect_fullscreen_other = false
notify_on_bleedout = false
pause_media_on_wake = false
typing_guard = true
afk_repeat_alert = false
adaptive_menu_polling = true
sound_profile = "TacticalMedic"

smart_mode = "SmartAuto"
language = "En"
sound_volume = 80
tray_notifications = false
minimize_to_tray = true
start_minimized = false
autostart_windows = false

[thresholds]
top_vignette_max_avg_lum = 15.0
team_icon_min_ratio = 0.05
b_badge_min_ratio = 0.25
ryadom_bar_min_ratio = 0.35
heart_min_bright_ratio = 0.18
hp_d3_min_bright_ratio = 0.10
hp_leading_zero_max_bright_ratio = 0.03
min_downed_anchors = 2
revive_center_green_min_ratio = 0.008
revive_label_green_min_ratio = 0.012
bottom_glow_min_g_minus_r = 12.0
bottom_glow_min_g_minus_b = 15.0
"#;

#[cfg_attr(not(windows), allow(dead_code))]
impl Config {
    pub fn current_profile(&self) -> PresetProfile {
        PresetProfile {
            revive_trigger: self.revive_trigger,
            poll_interval_ms: self.poll_interval_ms,
            adaptive_menu_polling: self.adaptive_menu_polling,
            bring_to_front: self.bring_to_front,
            play_sound: self.play_sound,
            flash_taskbar: self.flash_taskbar,
            toast_overlay: self.toast_overlay,
            respect_fullscreen_other: self.respect_fullscreen_other,
            notify_on_bleedout: self.notify_on_bleedout,
            pause_media_on_wake: self.pause_media_on_wake,
            typing_guard: self.typing_guard,
            afk_repeat_alert: self.afk_repeat_alert,
            sound_profile: self.sound_profile,
        }
    }

    fn apply_profile_fields(&mut self, p: PresetProfile) {
        self.revive_trigger = p.revive_trigger;
        self.poll_interval_ms = p.poll_interval_ms;
        self.adaptive_menu_polling = p.adaptive_menu_polling;
        self.bring_to_front = p.bring_to_front;
        self.play_sound = p.play_sound;
        self.flash_taskbar = p.flash_taskbar;
        self.toast_overlay = p.toast_overlay;
        self.respect_fullscreen_other = p.respect_fullscreen_other;
        self.notify_on_bleedout = p.notify_on_bleedout;
        self.pause_media_on_wake = p.pause_media_on_wake;
        self.typing_guard = p.typing_guard;
        self.afk_repeat_alert = p.afk_repeat_alert;
        self.sound_profile = p.sound_profile;
    }

    pub fn apply_preset(&mut self, mode: SmartMode) {
        if let Some(p) = mode.profile() {
            self.apply_profile_fields(p);
            self.smart_mode = mode;
        } else if let Some(saved) = self.custom_preset {
            self.apply_profile_fields(saved);
            self.smart_mode = self.detect_matching_preset();
        } else {
            self.smart_mode = SmartMode::Custom;
        }
    }

    pub fn has_saved_custom_preset(&self) -> bool {
        self.custom_preset.is_some()
    }

    /// Увеличивает счётчик ТОЛЬКО для ручного переключения конкретной настройки пользователем.
    /// Переключение пресетов этот счётчик никогда не трогает.
    pub fn record_manual_toggle(&mut self, key: &str) {
        let entry = self.manual_toggles.entry(key.to_string()).or_insert(0);
        *entry = entry.saturating_add(1);
    }

    pub fn clear_manual_toggles(&mut self) {
        self.manual_toggles.clear();
    }

    /// Возвращает `(count, intensity 0.35..=1.0)`, если опция входит в топ-4
    /// наиболее часто переключаемых вручную и нажималась не менее 3 раз.
    pub fn manual_toggle_highlight(&self, key: &str) -> Option<(u32, f32)> {
        const MIN_TOGGLES: u32 = 3;
        const MAX_HIGHLIGHTED: usize = 4;

        let count = *self.manual_toggles.get(key)?;
        if count < MIN_TOGGLES {
            return None;
        }
        let mut ranked: Vec<(&String, u32)> = self
            .manual_toggles
            .iter()
            .filter(|(_, &v)| v >= MIN_TOGGLES)
            .map(|(k, &v)| (k, v))
            .collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        let top_max = ranked.first()?.1.max(MIN_TOGGLES) as f32;
        if ranked
            .iter()
            .take(MAX_HIGHLIGHTED)
            .any(|(k, _)| k.as_str() == key)
        {
            let ratio = (count as f32 / top_max).clamp(0.0, 1.0);
            let intensity = 0.35 + 0.65 * ratio;
            Some((count, intensity))
        } else {
            None
        }
    }

    pub fn detect_matching_preset(&self) -> SmartMode {
        let cur = self.current_profile();
        for mode in SmartMode::PRESETS {
            if mode.profile() == Some(cur) {
                return mode;
            }
        }
        SmartMode::Custom
    }

    pub fn sync_preset_from_settings(&mut self) {
        self.sound_volume = self.sound_volume.clamp(20, 100);
        self.smart_mode = self.detect_matching_preset();
        if self.smart_mode == SmartMode::Custom {
            self.custom_preset = Some(self.current_profile());
        }
    }

    pub fn load_or_create(path: &Path) -> Result<Self, String> {
        if path.exists() {
            let content = fs::read_to_string(path)
                .map_err(|e| format!("Не удалось прочитать {}: {e}", path.display()))?;
            let mut cfg: Self = toml::from_str(&content)
                .map_err(|e| format!("Ошибка синтаксиса в {}: {e}", path.display()))?;
            // Мягкая миграция старых конфигов (до появления revive_trigger / toast_overlay)
            if !content.contains("revive_trigger") {
                match cfg.smart_mode {
                    SmartMode::StrictDefib => cfg.revive_trigger = ReviveTrigger::FullReviveOnly,
                    SmartMode::SoftNotify => cfg.bring_to_front = false,
                    SmartMode::EcoMonitor => cfg.poll_interval_ms = cfg.poll_interval_ms.max(600),
                    _ => {}
                }
            }
            cfg.sync_preset_from_settings();
            Ok(cfg)
        } else {
            if let Some(parent) = path.parent() {
                if !parent.as_os_str().is_empty() {
                    let _ = fs::create_dir_all(parent);
                }
            }
            let _ = fs::write(path, DEFAULT_CONFIG_TOML);
            Ok(Self::default())
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let body = toml::to_string_pretty(self)
            .map_err(|e| format!("Ошибка сериализации config.toml: {e}"))?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = fs::create_dir_all(parent);
            }
        }
        fs::write(path, body).map_err(|e| format!("Не удалось сохранить {}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_backwards_compat_and_roundtrip() {
        let legacy = r#"
window_title_contains = "WARDOGS"
window_class = "UnrealWindow"
poll_interval_ms = 250
[thresholds]
top_vignette_max_avg_lum = 14.0
"#;
        let parsed: Config = toml::from_str(legacy).expect("legacy config should parse");
        assert_eq!(parsed.poll_interval_ms, 250);
        assert_eq!(parsed.smart_mode, SmartMode::SmartAuto);
        assert!(parsed.adaptive_menu_polling);
        assert!(parsed.minimize_to_tray);
        assert!(!parsed.start_minimized);

        let mut custom = parsed.clone();
        custom.apply_preset(SmartMode::StrictDefib);
        assert_eq!(custom.revive_trigger, ReviveTrigger::FullReviveOnly);
        assert_eq!(custom.detect_matching_preset(), SmartMode::StrictDefib);

        custom.notify_on_bleedout = true;
        custom.sync_preset_from_settings();
        assert_eq!(custom.smart_mode, SmartMode::Custom);

        let serialized = toml::to_string_pretty(&custom).expect("serialize");
        let reparsed: Config = toml::from_str(&serialized).expect("reparse");
        assert_eq!(reparsed.smart_mode, SmartMode::Custom);
        assert!(reparsed.notify_on_bleedout);
    }

    #[test]
    fn test_all_presets_roundtrip_sync() {
        for mode in SmartMode::PRESETS {
            let mut cfg = Config::default();
            cfg.apply_preset(mode);
            assert_eq!(cfg.detect_matching_preset(), mode);
            // App-level settings must not break preset detection
            cfg.sound_volume = 55;
            cfg.autostart_windows = true;
            assert_eq!(cfg.detect_matching_preset(), mode);
            // Changing a behavior field turns it into Custom
            cfg.afk_repeat_alert = !cfg.afk_repeat_alert;
            assert_eq!(cfg.detect_matching_preset(), SmartMode::Custom);
        }
    }

    #[test]
    fn test_custom_preset_save_and_restore() {
        let mut cfg = Config::default();
        assert!(!cfg.has_saved_custom_preset());

        // Customize a couple of behavior fields manually
        cfg.pause_media_on_wake = true;
        cfg.notify_on_bleedout = true;
        cfg.sync_preset_from_settings();
        assert_eq!(cfg.smart_mode, SmartMode::Custom);
        assert!(cfg.has_saved_custom_preset());

        // Switch away to EcoMonitor
        cfg.apply_preset(SmartMode::EcoMonitor);
        assert_eq!(cfg.smart_mode, SmartMode::EcoMonitor);
        assert!(!cfg.pause_media_on_wake);
        assert_eq!(cfg.poll_interval_ms, 600);

        // Restore Custom preset
        cfg.apply_preset(SmartMode::Custom);
        assert_eq!(cfg.smart_mode, SmartMode::Custom);
        assert!(cfg.pause_media_on_wake);
        assert!(cfg.notify_on_bleedout);
        assert_eq!(cfg.poll_interval_ms, 300);
    }

    #[test]
    fn test_manual_toggle_tracking_and_top4_highlight() {
        let mut cfg = Config::default();
        // Preset switches never touch manual_toggles
        cfg.apply_preset(SmartMode::CinemaMode);
        cfg.apply_preset(SmartMode::EcoMonitor);
        assert!(cfg.manual_toggles.is_empty());

        for _ in 0..2 {
            cfg.record_manual_toggle("bring_to_front");
        }
        assert!(cfg.manual_toggle_highlight("bring_to_front").is_none());

        cfg.record_manual_toggle("bring_to_front");
        assert!(cfg.manual_toggle_highlight("bring_to_front").is_some());

        // Add 5 keys >= 3; only top 4 should highlight
        for _ in 0..8 {
            cfg.record_manual_toggle("pause_media_on_wake");
        }
        for _ in 0..6 {
            cfg.record_manual_toggle("typing_guard");
        }
        for _ in 0..5 {
            cfg.record_manual_toggle("play_sound");
        }
        for _ in 0..4 {
            cfg.record_manual_toggle("toast_overlay");
        }
        assert!(cfg.manual_toggle_highlight("pause_media_on_wake").is_some());
        assert!(cfg.manual_toggle_highlight("typing_guard").is_some());
        assert!(cfg.manual_toggle_highlight("play_sound").is_some());
        assert!(cfg.manual_toggle_highlight("toast_overlay").is_some());
        assert!(cfg.manual_toggle_highlight("bring_to_front").is_none());
    }
}
