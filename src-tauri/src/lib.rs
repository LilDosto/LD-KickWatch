pub mod commands;
pub mod error;
pub mod models;
pub mod services;
pub mod state;

use services::{AppLogger, MpvState, ShortcutService};
use state::AppState;
use std::sync::Arc;
use tauri::menu::{CheckMenuItem, Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WindowEvent};

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    if let Some(mpv) = app.try_state::<Arc<MpvState>>() {
        mpv.on_window_restored();
    }
}

/// `cargo tauri dev` runs the binary from a `debug` target directory; shortcut
/// repair must never point a real user shortcut at that throwaway build.
fn is_dev_executable() -> bool {
    std::env::current_exe()
        .map(|path| {
            let lowered = path.to_string_lossy().to_lowercase();
            lowered.contains("\\debug\\") || lowered.contains("/debug/")
        })
        .unwrap_or(false)
}

/// Persists the window geometry so the next launch reopens exactly where the
/// user left it (maximized state is remembered separately).
fn persist_window_state(window: &tauri::WebviewWindow, state: &AppState) {
    let is_maximized = window.is_maximized().unwrap_or(false);
    let scale = window.scale_factor().unwrap_or(1.0);
    let size = window
        .inner_size()
        .ok()
        .map(|size| size.to_logical::<u32>(scale));
    let position = window
        .outer_position()
        .ok()
        .map(|pos| pos.to_logical::<i32>(scale));

    let snapshot = {
        let mut cfg = state.config.blocking_write();
        cfg.window_maximized = is_maximized;
        if !is_maximized {
            if let Some(size) = size {
                cfg.window_width = size.width.max(820);
                cfg.window_height = size.height.max(560);
            }
            if let Some(position) = position {
                cfg.window_x = Some(position.x);
                cfg.window_y = Some(position.y);
            }
        }
        cfg.clone()
    };

    if let Err(err) = state.config_service.save(&snapshot) {
        log::warn!("Pencere durumu kaydedilemedi: {}", err);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Initialize rotating file logger before any other subsystem
    let _ = AppLogger::init();

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            show_main_window(app);
        }))
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::get_channels,
            commands::add_channel,
            commands::remove_channel,
            commands::set_channel_group,
            commands::refresh_channels,
            commands::import_channels,
            commands::export_channels,
            commands::get_top_tr_channels,
            commands::get_small_tr_channels,
            commands::detect_installed_players,
            commands::play_stream,
            commands::stop_stream,
            commands::get_stream_info,
            commands::get_hls_variants,
            commands::mpv_load_stream,
            commands::mpv_set_bounds,
            commands::mpv_set_visible,
            commands::mpv_set_pause,
            commands::mpv_set_volume,
            commands::mpv_set_mute,
            commands::mpv_seek_live,
            commands::mpv_seek_relative,
            commands::mpv_seek_behind_live,
            commands::mpv_load_vod_dvr,
            commands::mpv_update_live_url,
            commands::mpv_stop,
            commands::mpv_stop_all,
            commands::connect_chat,
            commands::disconnect_chat,
            commands::get_chat_status,
            commands::get_config,
            commands::update_config,
            commands::play_test_sound,
            commands::create_desktop_shortcut,
            commands::open_logs_dir,
            commands::get_recent_logs,
            commands::clear_logs,
            commands::reset_config,
            commands::kick_open_login,
            commands::kick_auth_profile,
            commands::kick_manual_token,
            commands::kick_logout,
            commands::kick_sync_followed,
            commands::kick_send_message,
            commands::kick_channel_emotes,
            commands::kick_follow_channel,
            commands::kick_format_message,
            commands::kick_follow_state,
            commands::fetch_emote_image,
        ])
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                let Some(state) = window.try_state::<AppState>() else {
                    return;
                };

                if let Some(webview) = window
                    .app_handle()
                    .get_webview_window(window.label())
                {
                    persist_window_state(&webview, &state);
                }

                let should_hide = state
                    .config
                    .try_read()
                    .map(|cfg| cfg.minimize_to_tray)
                    .unwrap_or(false);

                if should_hide {
                    api.prevent_close();
                    if let Some(mpv) = window.try_state::<Arc<MpvState>>() {
                        mpv.on_window_minimized_or_hidden();
                    }
                    let _ = window.hide();
                } else {
                    state.player.stop_all();
                    if let Some(mpv) = window.try_state::<Arc<MpvState>>() {
                        mpv.shutdown_all();
                    }
                }
            }
            WindowEvent::Moved(_) => {
                if window.label() == "main" {
                    if let Some(mpv) = window.try_state::<Arc<MpvState>>() {
                        mpv.on_window_moved();
                    }
                }
            }
            WindowEvent::Resized(size) => {
                if window.label() != "main" {
                    return;
                }
                if let Some(mpv) = window.try_state::<Arc<MpvState>>() {
                    if size.width == 0 || size.height == 0 {
                        mpv.on_window_minimized_or_hidden();
                    } else {
                        mpv.on_window_restored();
                    }
                }
            }
            WindowEvent::Focused(true) => {
                if window.label() == "main" {
                    if let Some(mpv) = window.try_state::<Arc<MpvState>>() {
                        mpv.ensure_z_order();
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if window.label() == "main" {
                    let _ = window.emit("window-dpi-changed", *scale_factor);
                    if let Some(mpv) = window.try_state::<Arc<MpvState>>() {
                        mpv.on_window_moved();
                    }
                }
            }
            _ => {}
        })
        .setup(|app| {
            let app_handle = app.handle().clone();
            let app_state = AppState::new(app_handle.clone())?;

            app_state.polling.start();
            app.manage(app_state);
            let mpv_state = Arc::new(MpvState::new(app_handle));
            app.manage(Arc::clone(&mpv_state));

            // Restore last window geometry / maximized state & enforce transparent WebView2 surface
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_background_color(Some(tauri::window::Color(0, 0, 0, 0)));
                mpv_state.attach_main_window(&window);
                if let Some(state) = app.try_state::<AppState>() {
                    let cfg = state.config.blocking_read();
                    let width = cfg.window_width.max(820);
                    let height = cfg.window_height.max(560);
                    let position = cfg.window_x.zip(cfg.window_y);
                    let maximized = cfg.window_maximized;
                    drop(cfg);

                    let _ = window.set_size(LogicalSize::new(width, height));
                    if let Some((x, y)) = position {
                        let _ = window.set_position(LogicalPosition::new(x, y));
                    }
                    if maximized {
                        let _ = window.maximize();
                    }
                }
            }

            // Repair stale Desktop / Start Menu shortcuts from older installs.
            // Never in dev builds: the debug executable must not hijack user shortcuts.
            if !is_dev_executable() {
                if let Err(err) = ShortcutService::repair_shortcuts() {
                    log::warn!("Kısayol onarımı atlandı: {}", err);
                }
            }

            let notifications_enabled = app
                .try_state::<AppState>()
                .and_then(|state| state.config.try_read().ok().map(|cfg| cfg.notifications_enabled))
                .unwrap_or(true);

            let show_item =
                MenuItem::with_id(app, "show", "Uygulamayı Göster", true, None::<&str>)?;
            let notifications_item = CheckMenuItem::with_id(
                app,
                "toggle-notifications",
                "Bildirimleri Sessize Al",
                true,
                !notifications_enabled,
                None::<&str>,
            )?;
            let quit_item = MenuItem::with_id(app, "quit", "Çıkış", true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&show_item, &notifications_item, &quit_item])?;

            let notifications_handle = notifications_item.clone();
            let mut tray_builder = TrayIconBuilder::with_id("main-tray")
                .tooltip("LD KickWatch")
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "show" => show_main_window(app),
                    "toggle-notifications" => {
                        let Some(state) = app.try_state::<AppState>() else {
                            return;
                        };
                        let (enabled, snapshot) = {
                            let mut cfg = state.config.blocking_write();
                            cfg.notifications_enabled = !cfg.notifications_enabled;
                            (cfg.notifications_enabled, cfg.clone())
                        };
                        let _ = notifications_handle.set_checked(!enabled);
                        if let Err(err) = state.config_service.save(&snapshot) {
                            log::warn!("Bildirim ayarı kaydedilemedi: {}", err);
                        }
                        let _ = app.emit("notifications-changed", enabled);
                    }
                    "quit" => {
                        if let Some(state) = app.try_state::<AppState>() {
                            if let Some(window) = app.get_webview_window("main") {
                                persist_window_state(&window, &state);
                            }
                            state.player.stop_all();
                        }
                        if let Some(mpv) = app.try_state::<Arc<MpvState>>() {
                            mpv.shutdown_all();
                        }
                        log::info!("Uygulama tepsi menüsünden kapatıldı.");
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            tray_builder.build(app)?;

            log::info!("LD KickWatch backend ve tüm servisler başarıyla başlatıldı.");
            Ok(())
        });

    let app = match builder.build(tauri::generate_context!()) {
        Ok(app) => app,
        Err(err) => {
            log::error!("LD KickWatch başlatılamadı: {}", err);
            return;
        }
    };

    app.run(|app_handle, event| {
        if matches!(
            event,
            tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
        ) {
            if let (Some(window), Some(state)) = (
                app_handle.get_webview_window("main"),
                app_handle.try_state::<AppState>(),
            ) {
                persist_window_state(&window, &state);
                state.player.stop_all();
            }
            if let Some(mpv) = app_handle.try_state::<Arc<MpvState>>() {
                mpv.shutdown_all();
            }
        }
    });
}
