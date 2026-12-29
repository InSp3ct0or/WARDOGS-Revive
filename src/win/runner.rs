use crate::config::Config;
use crate::detector::{ReviveStateMachine, TransitionEvent};
use crate::win::capture::{init_winrt_mta, WgcCapabilities, WgcRoiCapturer};
use crate::win::state::{SharedState, WatcherStatus};
use crate::win::tray::TrayHandle;
use crate::win::window;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn print_caps(caps: WgcCapabilities) {
    println!(
        "[WGC] supported={} cursor_toggle={} border_toggle={} min_update_interval={}",
        caps.supported, caps.cursor_toggle, caps.border_toggle, caps.min_update_interval
    );
    if caps.supported && !caps.border_toggle {
        println!(
            "[INFO] Обнаружена Windows 10 (без IsBorderRequired): пока игра НЕ в фокусе, вокруг окна будет штатная жёлтая рамка WGC. Как только игра разворачивается, захват отключается и рамка исчезает."
        );
    }
    if caps.supported && !caps.min_update_interval {
        println!(
            "[INFO] MinUpdateInterval недоступен на этой сборке Windows — используется программный throttle кадров до копирования с GPU."
        );
    }
}

pub fn run_probe(cfg: &Config, duration_secs: u64) -> Result<(), String> {
    init_winrt_mta();
    let caps = WgcCapabilities::probe();
    println!("=== WARDOGS Revive Watcher — режим диагностики (--probe) ===");
    print_caps(caps);
    if !caps.supported {
        return Err("WGC API недоступен в вашей версии Windows.".to_string());
    }

    println!(
        "[PROBE] Поиск окна (title contains {:?}, class {:?})...",
        cfg.window_title_contains, cfg.window_class
    );
    let Some(hwnd) = window::find_game_window(&cfg.window_title_contains, &cfg.window_class) else {
        return Err(
            "Окно WARDOGS не найдено. Запустите игру в 'Оконном полноэкранном' режиме и повторите."
                .to_string(),
        );
    };

    println!(
        "[PROBE] Найдено окно: title={:?} class={:?} minimized={} foreground={}",
        window::get_window_title(hwnd),
        window::get_window_class(hwnd),
        window::is_minimized(hwnd),
        window::is_foreground(hwnd)
    );
    if window::is_minimized(hwnd) {
        println!("[WARN] Окно свёрнуто (minimized)! Используйте Alt+Tab, а не Win+D.");
    }

    println!(
        "[PROBE] Старт захвата на {duration_secs} сек. Переключитесь по Alt+Tab в браузер/телеграм и проверьте, идут ли кадры..."
    );
    let poll_ms = Arc::new(AtomicU64::new(cfg.poll_interval_ms.max(50)));
    let capturer = WgcRoiCapturer::start(hwnd, poll_ms, cfg.thresholds.clone(), caps)?;

    let start = Instant::now();
    let deadline = start + Duration::from_secs(duration_secs);
    let mut total_samples = 0u64;
    let mut black_samples = 0u64;
    let mut last_log = Instant::now();

    while Instant::now() < deadline && !capturer.is_closed() {
        if let Some(s) = capturer.recv_timeout(Duration::from_millis(400)) {
            total_samples += 1;
            if s.metrics.all_black {
                black_samples += 1;
            }
            if last_log.elapsed() >= Duration::from_secs(1) {
                last_log = Instant::now();
                let m = &s.metrics;
                println!(
                    "[t={:4.1}s] {}x{} fg={} min={} frames={} black={} | match={} vig={}({:4.1}) [B]={:.2} ryad={:.2} heart={:.2} d1/2/3={:.2}/{:.2}/{:.2} anch={} grn_c={:.3} grn_l={:.3} glow=({:+.0},{:+.0}) => down={} rev={} defib={}",
                    start.elapsed().as_secs_f32(),
                    s.frame_width,
                    s.frame_height,
                    window::is_foreground(hwnd),
                    window::is_minimized(hwnd),
                    total_samples,
                    m.all_black,
                    m.in_match,
                    m.top_black_vignette,
                    m.top_avg_lum,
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
                    m.is_downed_frame,
                    m.is_reviving_green,
                    m.is_defib_alive_frame,
                );
            }
        }
    }

    println!("=== Итог диагностики ===");
    println!("Всего кадров получено: {total_samples} (чёрных: {black_samples})");
    if total_samples == 0 {
        println!("[RESULT] FAIL — кадры не поступают.");
    } else if black_samples == total_samples {
        println!("[RESULT] WARN — все кадры чёрные (проверьте права администратора / UAC).");
    } else {
        println!("[RESULT] OK — живой WGC-захват работает корректно!");
    }
    Ok(())
}

pub fn run_watch_cli(cfg: &Config) -> Result<(), String> {
    init_winrt_mta();
    let caps = WgcCapabilities::probe();
    println!("=== WARDOGS Revive Watcher (CLI) ===");
    print_caps(caps);
    if !caps.supported {
        return Err("WGC API недоступен в вашей версии Windows.".to_string());
    }

    let focus_sleep = Duration::from_millis(cfg.focus_check_interval_ms.max(100));
    let poll_ms = Arc::new(AtomicU64::new(cfg.poll_interval_ms.max(50)));
    let mut sm = ReviveStateMachine::from_config(cfg);
    let mut capturer: Option<WgcRoiCapturer> = None;
    let mut target_hwnd = None;
    let mut last_wait_log = false;
    let mut warned_minimized = false;
    let mut warned_black = false;

    loop {
        let hwnd = match target_hwnd {
            Some(h) if window::is_valid(h) => h,
            _ => {
                capturer = None;
                sm.reset_on_focus();
                match window::find_game_window(&cfg.window_title_contains, &cfg.window_class) {
                    Some(h) => {
                        println!(
                            "[WATCH] Найдено окно: {:?} ({:?})",
                            window::get_window_title(h),
                            window::get_window_class(h)
                        );
                        last_wait_log = false;
                        target_hwnd = Some(h);
                        h
                    }
                    None => {
                        if !last_wait_log {
                            println!("[WATCH] Ожидание запуска WARDOGS...");
                            last_wait_log = true;
                        }
                        std::thread::sleep(Duration::from_millis(1500));
                        continue;
                    }
                }
            }
        };

        if window::is_foreground(hwnd) {
            if capturer.take().is_some() {
                println!("[WATCH] Игра в фокусе — захват остановлен (0% нагрузки).");
            }
            sm.reset_on_focus();
            warned_minimized = false;
            warned_black = false;
            std::thread::sleep(focus_sleep);
            continue;
        }

        if window::is_minimized(hwnd) {
            if capturer.take().is_some() {
                println!("[WATCH] Окно свёрнуто — захват остановлен.");
            }
            if !warned_minimized {
                println!("[WARN] WARDOGS свёрнут! Используйте Alt+Tab, а не Win+D.");
                warned_minimized = true;
            }
            std::thread::sleep(focus_sleep);
            continue;
        }
        warned_minimized = false;

        if capturer.as_ref().map(|c| c.is_closed()).unwrap_or(true) {
            capturer = None;
            match WgcRoiCapturer::start(hwnd, Arc::clone(&poll_ms), cfg.thresholds.clone(), caps) {
                Ok(cap) => {
                    println!("[WATCH] Игра в фоне — мониторинг WGC запущен.");
                    capturer = Some(cap);
                }
                Err(e) => {
                    eprintln!("[ERROR] Не удалось запустить WGC: {e}");
                    std::thread::sleep(Duration::from_millis(1000));
                    continue;
                }
            }
        }

        if let Some(cap) = capturer.as_ref() {
            if let Some(sample) = cap.recv_timeout(focus_sleep) {
                if sample.metrics.all_black {
                    if !warned_black {
                        println!("[WARN] Чёрный кадр (возможно, UAC).");
                        warned_black = true;
                    }
                    continue;
                }
                warned_black = false;

                if let Some(event) = sm.update_with_options(
                    &sample.metrics,
                    sample.arrived_at,
                    cfg.revive_trigger,
                    cfg.notify_on_faction_select,
                ) {
                    match event {
                        TransitionEvent::Armed => {
                            println!(
                                "[ARMED] Обнаружен нок (якорей: {}/3).",
                                sample.metrics.downed_anchors
                            );
                        }
                        TransitionEvent::Disarmed => {
                            println!("[DISARMED] Выход в меню / респавн.");
                        }
                        TransitionEvent::Wake(reason) => {
                            println!("[WAKE] Подъём: {}!", reason.label_ru());
                            if cfg.play_sound {
                                let ev = if cfg.bring_to_front {
                                    crate::win::sound::SoundEvent::Revive
                                } else {
                                    crate::win::sound::SoundEvent::SoftNotify
                                };
                                crate::win::sound::play_event(
                                    cfg.sound_profile,
                                    ev,
                                    cfg.sound_volume,
                                );
                            }
                            if cfg.bring_to_front {
                                if cfg.pause_media_on_wake {
                                    crate::win::system::pause_system_media_async();
                                }
                                let _ = window::bring_to_foreground(hwnd, cfg.flash_taskbar);
                            } else if cfg.flash_taskbar {
                                window::flash_window(hwnd);
                            }
                        }
                    }
                }
            }
        }
    }
}

fn compute_effective_poll_ms(cfg: &Config, in_menu_long: bool) -> u64 {
    let base = cfg.poll_interval_ms.max(100);
    if cfg.adaptive_menu_polling && in_menu_long {
        1500
    } else {
        base
    }
}

fn sleep_interruptible(shared: &SharedState, total: Duration) {
    let mut remaining = total;
    while !remaining.is_zero() && !shared.stop_requested.load(Ordering::Relaxed) {
        let step = remaining.min(Duration::from_millis(100));
        std::thread::sleep(step);
        remaining = remaining.saturating_sub(step);
    }
}

fn push_status(shared: &SharedState, tray: &TrayHandle, status: WatcherStatus) {
    let changed = if let Ok(g) = shared.inner.lock() {
        g.status != status
    } else {
        false
    };
    if changed {
        shared.set_status(status);
        tray.refresh_status();
    }
}

pub fn run_watch_background(shared: Arc<SharedState>, tray: TrayHandle) {
    init_winrt_mta();
    let caps = WgcCapabilities::probe();
    let summary = format!(
        "WGC={} cursor={} border={} min_interval={}",
        caps.supported, caps.cursor_toggle, caps.border_toggle, caps.min_update_interval
    );
    if let Ok(mut g) = shared.inner.lock() {
        g.wgc_caps_summary = summary.clone();
        g.is_win10_border_limitation = caps.supported && !caps.border_toggle;
        g.push_log("Захват экрана готов к работе (безопасно для античита).");
    }
    if !caps.supported {
        let msg = "Захват экрана Windows недоступен на этой версии ОС.";
        shared.log(msg);
        push_status(&shared, &tray, WatcherStatus::Error(msg.to_string()));
        return;
    }

    let initial_cfg = shared
        .inner
        .lock()
        .map(|g| g.config.clone())
        .unwrap_or_default();
    let poll_ms_atomic = Arc::new(AtomicU64::new(initial_cfg.poll_interval_ms.max(100)));
    let mut sm = ReviveStateMachine::from_config(&initial_cfg);
    let mut capturer: Option<WgcRoiCapturer> = None;
    let mut target_hwnd = None;
    let mut warned_minimized = false;
    let mut warned_black = false;
    let mut black_streak: u32 = 0;
    let mut not_in_match_since: Option<Instant> = None;
    let mut revived_banner_until: Option<Instant> = None;
    let mut afk_next_remind: Option<Instant> = None;
    let mut afk_reminds_left: u8 = 0;

    while !shared.stop_requested.load(Ordering::Relaxed) {
        let cfg = shared
            .inner
            .lock()
            .map(|g| g.config.clone())
            .unwrap_or_default();
        let focus_sleep = Duration::from_millis(cfg.focus_check_interval_ms.max(100));

        if shared.paused.load(Ordering::Relaxed) {
            if capturer.take().is_some() {
                shared.log("Захват остановлен (пауза).");
            }
            sm.reset_on_focus();
            push_status(&shared, &tray, WatcherStatus::Paused);
            sleep_interruptible(&shared, Duration::from_millis(250));
            continue;
        }

        let hwnd = match target_hwnd {
            Some(h) if window::is_valid(h) => h,
            _ => {
                capturer = None;
                sm.reset_on_focus();
                not_in_match_since = None;
                match window::find_game_window(&cfg.window_title_contains, &cfg.window_class) {
                    Some(h) => {
                        let title = window::get_window_title(h);
                        if let Ok(mut g) = shared.inner.lock() {
                            g.window_title = title.clone();
                            g.last_game_hwnd = h.0 as isize;
                            g.push_log(format!("Найдено окно игры: \"{title}\""));
                        }
                        target_hwnd = Some(h);
                        h
                    }
                    None => {
                        if let Ok(mut g) = shared.inner.lock() {
                            g.window_title.clear();
                            g.last_game_hwnd = 0;
                        }
                        push_status(&shared, &tray, WatcherStatus::WaitingForGame);
                        sleep_interruptible(&shared, Duration::from_millis(1200));
                        continue;
                    }
                }
            }
        };

        if window::is_foreground(hwnd) {
            if capturer.take().is_some() {
                shared.log("Ты в игре — отслеживание на паузе (нагрузка 0%).");
            }
            sm.reset_on_focus();
            warned_minimized = false;
            warned_black = false;
            black_streak = 0;
            not_in_match_since = None;
            revived_banner_until = None;
            afk_next_remind = None;
            afk_reminds_left = 0;
            if let Ok(mut g) = shared.inner.lock() {
                g.focus_blocked_hint = false;
            }
            crate::win::toast::hide_toast();
            push_status(&shared, &tray, WatcherStatus::GameInFocus);
            sleep_interruptible(&shared, focus_sleep);
            continue;
        }

        if window::is_minimized(hwnd) {
            if capturer.take().is_some() {
                shared.log("Окно игры свёрнуто — отслеживание приостановлено.");
            }
            if !warned_minimized {
                shared.log("Подсказка: сворачивайся через Alt+Tab (в «Оконном полноэкранном» режиме), а не Win+D.");
                warned_minimized = true;
            }
            push_status(&shared, &tray, WatcherStatus::GameMinimized);
            sleep_interruptible(&shared, focus_sleep);
            continue;
        }
        warned_minimized = false;

        if capturer.as_ref().map(|c| c.is_closed()).unwrap_or(true) {
            capturer = None;
            let eff = compute_effective_poll_ms(&cfg, false);
            poll_ms_atomic.store(eff, Ordering::Relaxed);
            match WgcRoiCapturer::start(
                hwnd,
                Arc::clone(&poll_ms_atomic),
                cfg.thresholds.clone(),
                caps,
            ) {
                Ok(cap) => {
                    shared.log(format!(
                        "Игра в фоне — слежу за ресом (режим: {}, проверка каждые {:.1} сек).",
                        cfg.smart_mode.short_label_ru(),
                        eff as f32 / 1000.0
                    ));
                    capturer = Some(cap);
                    push_status(&shared, &tray, WatcherStatus::WatchingBackground);
                }
                Err(e) => {
                    shared.log(format!("Не удалось подключиться к окну игры: {e}"));
                    push_status(&shared, &tray, WatcherStatus::Error(e));
                    sleep_interruptible(&shared, Duration::from_millis(1200));
                    continue;
                }
            }
        }

        let in_menu_long = not_in_match_since
            .map(|t| t.elapsed() >= Duration::from_secs(5))
            .unwrap_or(false);
        let eff_poll = compute_effective_poll_ms(&cfg, in_menu_long);
        poll_ms_atomic.store(eff_poll, Ordering::Relaxed);

        if let Some(until) = revived_banner_until {
            if Instant::now() >= until {
                revived_banner_until = None;
                push_status(&shared, &tray, WatcherStatus::WatchingBackground);
            }
        }

        // AFK repeat reminder if user still hasn't returned to WARDOGS after revive
        if let Some(next_at) = afk_next_remind {
            if Instant::now() >= next_at {
                if !window::is_foreground(hwnd) && afk_reminds_left > 0 {
                    afk_reminds_left -= 1;
                    shared.log("Повторный сигнал: WARDOGS всё ещё в фоне после подъёма!");
                    if cfg.play_sound {
                        crate::win::sound::play_event(
                            cfg.sound_profile,
                            crate::win::sound::SoundEvent::Revive,
                            cfg.sound_volume,
                        );
                    }
                    if cfg.toast_overlay {
                        let s = crate::i18n::tr(cfg.language);
                        crate::win::toast::show_toast(
                            crate::win::toast::ToastKind::Revive,
                            s.toast_afk_title,
                            s.toast_afk_sub,
                            Some(hwnd),
                        );
                    }
                    if cfg.flash_taskbar {
                        window::flash_window(hwnd);
                    }
                    afk_next_remind = if afk_reminds_left > 0 {
                        Some(Instant::now() + Duration::from_millis(3500))
                    } else {
                        None
                    };
                } else {
                    afk_next_remind = None;
                    afk_reminds_left = 0;
                }
            }
        }

        if let Some(cap) = capturer.as_ref() {
            if let Some(sample) = cap.recv_timeout(Duration::from_millis(350)) {
                let m = &sample.metrics;
                if m.in_match {
                    not_in_match_since = None;
                } else if not_in_match_since.is_none() {
                    not_in_match_since = Some(Instant::now());
                }

                if let Ok(mut g) = shared.inner.lock() {
                    g.frame_width = sample.frame_width;
                    g.frame_height = sample.frame_height;
                    g.frames_captured = g.frames_captured.saturating_add(1);
                    g.effective_poll_ms = eff_poll;
                    g.last_metrics = Some(*m);
                    if let Some(ctx) = &g.egui_ctx {
                        ctx.request_repaint();
                    }
                }

                if m.all_black {
                    black_streak = black_streak.saturating_add(1);
                    if black_streak >= 6 {
                        push_status(&shared, &tray, WatcherStatus::BlackFrames);
                    }
                    if !warned_black {
                        shared.log("Чёрные кадры: проверь «Оконный полноэкранный» (Borderless) и права администратора.");
                        warned_black = true;
                    }
                    continue;
                }
                if black_streak >= 6 {
                    push_status(&shared, &tray, WatcherStatus::WatchingBackground);
                }
                black_streak = 0;
                warned_black = false;

                if let Some(event) = sm.update_with_options(
                    m,
                    sample.arrived_at,
                    cfg.revive_trigger,
                    cfg.notify_on_faction_select,
                ) {
                    match event {
                        TransitionEvent::Armed => {
                            shared.log(format!(
                                "Ты в ноке (совпало элементов: {}/3). Жду, когда начнут поднимать...",
                                m.downed_anchors
                            ));
                            push_status(&shared, &tray, WatcherStatus::ArmedDowned);
                        }
                        TransitionEvent::Disarmed => {
                            shared.log("Переход в меню или на экран респавна — ожидание сброшено.");
                            push_status(&shared, &tray, WatcherStatus::WatchingBackground);
                            afk_next_remind = None;
                            afk_reminds_left = 0;
                            if cfg.notify_on_bleedout {
                                if cfg.play_sound {
                                    crate::win::sound::play_event(
                                        cfg.sound_profile,
                                        crate::win::sound::SoundEvent::Bleedout,
                                        cfg.sound_volume,
                                    );
                                }
                                if cfg.toast_overlay {
                                    let s = crate::i18n::tr(cfg.language);
                                    crate::win::toast::show_toast(
                                        crate::win::toast::ToastKind::Bleedout,
                                        s.toast_bleedout_title,
                                        s.toast_bleedout_sub,
                                        Some(hwnd),
                                    );
                                }
                                if cfg.tray_notifications {
                                    tray.show_balloon(
                                        "WARDOGS Автовозврат",
                                        "Таймер нока закончился — открылся экран респавна.",
                                    );
                                }
                            }
                        }
                        TransitionEvent::Wake(reason) => {
                            let is_faction =
                                reason == crate::detector::WakeReason::FactionSelect;
                            let label = reason.label_ru();
                            if is_faction {
                                shared.log("Матч загружен — открыт выбор фракции!");
                                push_status(&shared, &tray, WatcherStatus::FactionReady);
                            } else {
                                shared.increment_session_revives();
                                shared.log(format!("Тебя поднимают ({label})!"));
                                push_status(&shared, &tray, WatcherStatus::Revived);
                            }
                            revived_banner_until = Some(Instant::now() + Duration::from_secs(4));

                            let other_fs = cfg.respect_fullscreen_other
                                && window::is_other_window_fullscreen(hwnd);
                            let soft_only = !cfg.bring_to_front || other_fs;

                            if other_fs && cfg.bring_to_front {
                                shared.log(
                                    "Открыто видео/окно на весь экран — отправлено тихое уведомление.",
                                );
                            }

                            if cfg.play_sound {
                                let ev = if soft_only {
                                    crate::win::sound::SoundEvent::SoftNotify
                                } else {
                                    crate::win::sound::SoundEvent::Revive
                                };
                                crate::win::sound::play_event(
                                    cfg.sound_profile,
                                    ev,
                                    cfg.sound_volume,
                                );
                            }

                            if cfg.toast_overlay {
                                let s = crate::i18n::tr(cfg.language);
                                let (t_title, t_sub) = if is_faction {
                                    (s.toast_faction_title, s.toast_faction_sub)
                                } else {
                                    (s.toast_revive_title, s.toast_revive_sub)
                                };
                                crate::win::toast::show_toast(
                                    crate::win::toast::ToastKind::Revive,
                                    t_title,
                                    t_sub,
                                    Some(hwnd),
                                );
                            }

                            if cfg.tray_notifications {
                                if is_faction {
                                    tray.show_balloon(
                                        "WARDOGS — Выбор фракции!",
                                        "Матч загрузился — возвращайся выбрать команду.",
                                    );
                                } else {
                                    tray.show_balloon(
                                        "WARDOGS — Тебя поднимают!",
                                        &format!("Причина: {label}"),
                                    );
                                }
                            }

                            if !soft_only {
                                // Smart Typing Guard: if user was actively typing (< 900ms ago),
                                // delay focus steal slightly so text isn't dumped into the game.
                                if cfg.typing_guard && crate::win::system::idle_duration_ms() < 900 {
                                    let wait_start = Instant::now();
                                    shared.log("Замечен ввод текста — короткая пауза перед возвратом...");
                                    while wait_start.elapsed() < Duration::from_millis(1400)
                                        && !shared.stop_requested.load(Ordering::Relaxed)
                                    {
                                        if window::is_foreground(hwnd)
                                            || crate::win::system::idle_duration_ms() >= 750
                                        {
                                            break;
                                        }
                                        std::thread::sleep(Duration::from_millis(100));
                                    }
                                }

                                if cfg.pause_media_on_wake {
                                    crate::win::system::pause_system_media_async();
                                }

                                if !window::is_foreground(hwnd) {
                                    let ok = window::bring_to_foreground(hwnd, cfg.flash_taskbar);
                                    if !ok {
                                        if let Ok(mut g) = shared.inner.lock() {
                                            g.focus_blocked_hint = true;
                                        }
                                        shared.log(
                                            "Windows не дала вывести игру поверх окна (возможно, игра запущена от имени администратора) — подан звук и всплывашка.",
                                        );
                                    } else {
                                        if let Ok(mut g) = shared.inner.lock() {
                                            g.focus_blocked_hint = false;
                                        }
                                        crate::win::toast::hide_toast();
                                    }
                                }
                            } else if cfg.flash_taskbar {
                                window::flash_window(hwnd);
                            }

                            if !is_faction && cfg.afk_repeat_alert && !window::is_foreground(hwnd) {
                                afk_reminds_left = 2;
                                afk_next_remind = Some(Instant::now() + Duration::from_millis(3500));
                            } else {
                                afk_reminds_left = 0;
                                afk_next_remind = None;
                            }
                        }
                    }
                }
            }
        }
    }

    drop(capturer);
    shared.log("Фоновый поток мониторинга завершён.");
}
