#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod config;
mod detector;
#[cfg(windows)]
mod i18n;
mod roi;

#[cfg(windows)]
mod win;

use std::path::PathBuf;
use std::sync::Arc;

fn print_help() {
    println!(
        "WARDOGS-Revive — безопасный фоновый помощник для WARDOGS (Windows 10/11)\n\
         \n\
         Использование / Usage:\n\
           WARDOGS-Revive.exe                     Запуск с интерфейсом и треем / Launch GUI + tray\n\
           WARDOGS-Revive.exe --minimized         Запуск свёрнутым в трей / Start minimized to tray\n\
           WARDOGS-Revive.exe --cli               Консольный режим без GUI / Console-only mode\n\
           WARDOGS-Revive.exe --probe [сек]       Диагностика WGC (15 сек) / WGC capture diagnostics\n\
           WARDOGS-Revive.exe --test-tray         Самопроверка трея / System tray self-test\n\
           WARDOGS-Revive.exe --config <путь>     Путь к config.toml / Custom config path\n\
           WARDOGS-Revive.exe --help              Показать эту справку / Show this help\n"
    );
}

/// Resolves the default `config.toml` in strict priority order:
/// 1. `--config <path>` (handled by caller)
/// 2. `config.toml` next to `current_exe()` (portable mode)
/// 3. Existing `%APPDATA%\WARDOGS-Revive\config.toml` (prevents splitting settings)
/// 4. New `config.toml` next to `current_exe()` if folder is writable, else `%APPDATA%\WARDOGS-Revive\config.toml`.
fn resolve_default_config_path() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));

    if let Some(dir) = &exe_dir {
        let portable = dir.join("config.toml");
        if portable.exists() {
            return portable;
        }
    }

    let appdata_cfg = std::env::var("APPDATA").ok().map(|a| {
        PathBuf::from(a)
            .join("WARDOGS-Revive")
            .join("config.toml")
    });
    if let Some(ref cfg) = appdata_cfg {
        if cfg.exists() {
            return cfg.clone();
        }
    }

    if let Some(dir) = &exe_dir {
        let probe = dir.join(".wardogs_write_probe");
        if std::fs::write(&probe, b"").is_ok() {
            let _ = std::fs::remove_file(&probe);
            return dir.join("config.toml");
        }
    }

    appdata_cfg.unwrap_or_else(|| PathBuf::from("config.toml"))
}

#[cfg(windows)]
fn attach_parent_console_if_needed() {
    use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(windows)]
fn main() {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let wants_console = raw_args.iter().any(|a| {
        matches!(
            a.as_str(),
            "--help" | "-h" | "--probe" | "--cli" | "--test-tray" | "--test-updater"
        )
    });
    if wants_console {
        attach_parent_console_if_needed();
    }

    let mut args = raw_args.into_iter();
    let mut config_path = resolve_default_config_path();
    let mut probe_secs: Option<u64> = None;
    let mut cli_mode = false;
    let mut test_tray = false;
    let mut test_updater = false;
    let mut demo_update = false;
    let mut demo_settings = false;
    let mut demo_feedback = false;
    let mut force_minimized = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                print_help();
                return;
            }
            "--cli" => cli_mode = true,
            "--test-tray" => test_tray = true,
            "--test-updater" => test_updater = true,
            "--demo-update" => demo_update = true,
            "--demo-settings" => demo_settings = true,
            "--demo-feedback" => demo_feedback = true,
            "--minimized" => force_minimized = true,
            "--config" => {
                if let Some(p) = args.next() {
                    config_path = PathBuf::from(p);
                } else {
                    eprintln!("[ERROR] Для --config нужен путь к файлу.");
                    std::process::exit(1);
                }
            }
            "--probe" => {
                let mut secs = 15u64;
                if let Some(next) = args.next() {
                    if let Ok(parsed) = next.parse::<u64>() {
                        secs = parsed.clamp(1, 300);
                    } else if next == "--config" {
                        if let Some(p) = args.next() {
                            config_path = PathBuf::from(p);
                        }
                    } else {
                        eprintln!("[WARN] Неизвестный аргумент после --probe: {next}");
                    }
                }
                probe_secs = Some(secs);
            }
            other => {
                eprintln!("[WARN] Неизвестный аргумент: {other}");
                print_help();
                std::process::exit(1);
            }
        }
    }

    if test_tray {
        if let Err(e) = win::tray::run_tray_self_test() {
            eprintln!("[ERROR] {e}");
            std::process::exit(1);
        }
        return;
    }

    if test_updater {
        match win::updater::fetch_latest_release_against("0.1.0") {
            Ok(Some(info)) => {
                println!("[OK] Found release: {}", info.tag);
                println!("     download_url: {}", info.download_url);
                println!("     html_url: {}", info.html_url);
                for line in &info.summary_lines {
                    println!("     bullet: {line}");
                }
            }
            Ok(None) => println!("[OK] No newer release found."),
            Err(e) => {
                eprintln!("[ERROR] Updater failed: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    let mut cfg = match config::Config::load_or_create(&config_path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[ERROR] {e}");
            std::process::exit(1);
        }
    };

    if let Some(secs) = probe_secs {
        if let Err(e) = win::runner::run_probe(&cfg, secs) {
            eprintln!("[ERROR] {e}");
            std::process::exit(1);
        }
        return;
    }

    if cli_mode {
        if let Err(e) = win::runner::run_watch_cli(&cfg) {
            eprintln!("[ERROR] {e}");
            std::process::exit(1);
        }
        return;
    }

    // Advance session launch counter (drives fast 2-3 launch decay for manual toggle habits)
    if !demo_update && !demo_settings && !demo_feedback {
        cfg.on_app_launch();
        let _ = cfg.save(&config_path);
    }

    // Default: GUI + System Tray + background watcher thread.
    let start_minimized = force_minimized || cfg.start_minimized;
    let shared = Arc::new(win::state::SharedState::new(
        cfg,
        config_path,
        start_minimized,
    ));
    if demo_update {
        if let Ok(mut g) = shared.inner.lock() {
            g.update_state = win::updater::UpdateCheckState::Available(win::updater::UpdateInfo {
                tag: "v0.4.0".to_string(),
                html_url: win::updater::REPO_RELEASES_URL.to_string(),
                download_url: win::updater::DIRECT_EXE_URL.to_string(),
                summary_lines: vec![
                    "Saved Custom Preset: 1-click restore from Overview and Tray".to_string(),
                    "Smart forgetting for frequently toggled settings (7-day decay)".to_string(),
                    "Built-in WinHTTP version check with release highlights".to_string(),
                ],
            });
        }
    }
    let (tray, tray_join) = match win::tray::spawn_tray(Arc::clone(&shared)) {
        Ok(pair) => pair,
        Err(e) => {
            eprintln!("[ERROR] Не удалось создать иконку в трее: {e}");
            std::process::exit(1);
        }
    };

    let watcher_shared = Arc::clone(&shared);
    let watcher_tray = tray.clone();
    let watcher_join = std::thread::Builder::new()
        .name("wardogs-watcher".to_string())
        .spawn(move || win::runner::run_watch_background(watcher_shared, watcher_tray))
        .expect("failed to spawn watcher thread");

    let initial_tab = if demo_feedback {
        win::gui::ActiveTab::Feedback
    } else if demo_settings {
        win::gui::ActiveTab::Settings
    } else {
        win::gui::ActiveTab::Overview
    };
    let gui_res = win::gui::run_gui(
        Arc::clone(&shared),
        tray.clone(),
        start_minimized,
        initial_tab,
    );

    shared
        .stop_requested
        .store(true, std::sync::atomic::Ordering::Relaxed);
    tray.shutdown();
    let _ = watcher_join.join();
    let _ = tray_join.join();

    if let Err(e) = gui_res {
        eprintln!("[ERROR] {e}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return;
    }
    let _ = PathBuf::from("config.toml");
    println!("wardogs-revive-watcher — утилита для Windows 10/11 (WGC).");
}
