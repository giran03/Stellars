#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

pub mod audio;
pub mod commands;
pub mod dsp;
pub mod interop;
pub mod state;
pub mod tray;
pub mod update;

use commands::AppState;
use state::app_settings::CloseBehavior;
use state::config::RouterConfig;
use std::sync::atomic::{AtomicBool, Ordering};
use state::{backup, logging};
use state::debounced_save::DebouncedSaver;
use state::window_state::WindowState;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, RunEvent, WebviewUrl, WebviewWindowBuilder};

const AUTO_BACKUP_MIN_AGE_SECS: u64 = 24 * 60 * 60;
pub(crate) const AUTO_BACKUPS_KEPT: usize = 5;
pub(crate) const PRE_RESTORE_BACKUPS_KEPT: usize = 5;

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct DevicesChanged {
    added: Vec<String>,
    removed: Vec<String>,
    /// True when a configured device came back and the engine was restarted to re-bind it.
    reconnected: bool,
    /// True when the monitor output or microphone in use was unplugged and the engine moved to the
    /// Windows default device (it moves back by itself when the device returns).
    fell_back: bool,
}

static DEVICE_WATCH: OnceLock<Mutex<Option<interop::device_notify::DeviceWatchHandle>>> = OnceLock::new();
static FOREGROUND_WATCH: OnceLock<Mutex<Option<interop::foreground::ForegroundWatchHandle>>> = OnceLock::new();

/// Watches Windows audio endpoint changes via `IMMNotificationClient` (debounced ~200ms) and tells
/// the UI when devices appear or disappear. When a configured device returns or an active device
/// vanishes, the engine is restarted so it re-binds or falls back to the Windows default.
fn spawn_device_watcher(app: AppHandle) {
    let initial = interop::sessions::enumerate_audio_endpoints()
        .ok()
        .map(|list| list.into_iter().map(|e| (e.id, e.name)).collect::<BTreeMap<String, String>>());
    let mut previous: Option<BTreeMap<String, String>> = initial;
    let mut missing_configured: HashSet<String> = HashSet::new();

    if let (Some(prev), Some(state)) = (&previous, app.try_state::<AppState>()) {
        if let Ok(cfg) = state.current_engine().config.lock() {
            missing_configured = [
                cfg.master_output_device_id.clone(),
                cfg.dummy_sink_device_id.clone(),
                cfg.physical_mic_device_id.clone(),
                cfg.virtual_mic_output_device_id.clone(),
                cfg.stream.output_device_id.clone(),
            ]
            .into_iter()
            .flatten()
            .filter(|id| !prev.contains_key(id))
            .collect();
        }
    }

    let handle = interop::device_notify::spawn_device_watcher(move |default_changed| {
        if QUIT_REQUESTED.load(Ordering::Acquire) {
            return;
        }
        let Ok(list) = interop::sessions::enumerate_audio_endpoints() else {
            return;
        };
        let current: BTreeMap<String, String> =
            list.into_iter().map(|e| (e.id, e.name)).collect();

        let mut added = Vec::new();
        let mut removed = Vec::new();
        if let Some(prev) = &previous {
            added = current
                .iter()
                .filter(|(id, _)| !prev.contains_key(*id))
                .map(|(_, n)| n.clone())
                .collect();
            removed = prev
                .iter()
                .filter(|(id, _)| !current.contains_key(*id))
                .map(|(_, n)| n.clone())
                .collect();
        }

        let mut reconnected = false;
        let mut fell_back = false;
        if let Some(state) = app.try_state::<AppState>() {
            let (using_default_monitor, monitor_ids, configured): (bool, Vec<String>, Vec<String>) =
                match state.current_engine().config.lock() {
                    Ok(cfg) => (
                        cfg.master_output_device_id.is_none(),
                        [cfg.master_output_device_id.clone(), cfg.physical_mic_device_id.clone()]
                            .into_iter()
                            .flatten()
                            .collect(),
                        [
                            cfg.master_output_device_id.clone(),
                            cfg.dummy_sink_device_id.clone(),
                            cfg.physical_mic_device_id.clone(),
                            cfg.virtual_mic_output_device_id.clone(),
                            cfg.stream.output_device_id.clone(),
                        ]
                        .into_iter()
                        .flatten()
                        .collect(),
                    ),
                    Err(_) => (false, Vec::new(), Vec::new()),
                };
            if default_changed && using_default_monitor {
                state.rebind_volume_watcher();
            }
            let now_missing: HashSet<String> = configured
                .into_iter()
                .filter(|id| !current.contains_key(id))
                .collect();
            let came_back = previous.is_some()
                && missing_configured
                    .iter()
                    .any(|id| !now_missing.contains(id) && current.contains_key(id));
            // The monitor output or microphone in use just vanished: restart so the engine
            // binds to the Windows default instead of a dead device.
            let lost_in_use = previous.is_some()
                && monitor_ids
                    .iter()
                    .any(|id| now_missing.contains(id) && !missing_configured.contains(id));
            if (came_back || lost_in_use) && state.app_settings().auto_reconnect_devices {
                match state.restart_engine() {
                    Ok(()) if lost_in_use => {
                        fell_back = true;
                        state.rebind_volume_watcher();
                        logging::info("Audio device unplugged; engine moved to the Windows default");
                    }
                    Ok(()) => {
                        reconnected = true;
                        state.rebind_volume_watcher();
                        logging::info("Configured audio device reconnected; engine restarted");
                    }
                    Err(err) => logging::error(&format!("Engine restart after device change failed: {err}")),
                }
            }
            missing_configured = now_missing;
        }

        if !added.is_empty() || !removed.is_empty() {
            logging::info(&format!("Audio devices changed. added={added:?} removed={removed:?}"));
            let _ = app.emit("devices-changed", DevicesChanged { added, removed, reconnected, fell_back });
        }
        previous = Some(current);
    });

    if let Ok(mut guard) = DEVICE_WATCH.get_or_init(|| Mutex::new(None)).lock() {
        *guard = Some(handle);
    }
}

#[derive(Clone, serde::Serialize)]
struct SceneApplied {
    id: String,
    name: String,
}

/// Applies a scene when one of its auto-apply apps gets focus via `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)`.
/// Only reacts when the foreground app changes, so manual tweaks are never overwritten while staying in the same app.
fn spawn_scene_watcher(app: AppHandle) {
    let own_exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()))
        .unwrap_or_default();
    let mut last_exe = String::new();
    let handle = interop::foreground::spawn_foreground_watcher(move |exe| {
        if QUIT_REQUESTED.load(Ordering::Acquire) {
            return;
        }
        if exe == own_exe || exe == last_exe {
            return;
        }
        last_exe = exe.clone();
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        let Some((scene_id, scene_name)) = state.matching_auto_scene(&exe) else {
            return;
        };
        match state.apply_scene_by_id(&scene_id) {
            Ok(_) => {
                logging::info(&format!("Scene '{scene_name}' applied automatically for {exe}"));
                let _ = app.emit("scene-applied", SceneApplied { id: scene_id, name: scene_name });
            }
            Err(err) => logging::warn(&format!("Automatic scene switch failed: {err}")),
        }
    });

    if let Ok(mut guard) = FOREGROUND_WATCH.get_or_init(|| Mutex::new(None)).lock() {
        *guard = Some(handle);
    }
}

/// One automatic backup per day, keeping the newest few.
fn run_auto_backup(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let dir = backup::backups_dir(&state.data_dir());
    if !backup::auto_backup_due(&dir, AUTO_BACKUP_MIN_AGE_SECS) {
        return;
    }
    let Ok(cfg) = state.current_engine().config.lock().map(|c| c.clone()) else {
        return;
    };
    match backup::create(&dir, backup::BackupKind::Auto, &cfg, &state.app_settings(), &state.presets_snapshot()) {
        Ok(info) => {
            logging::info(&format!("Automatic backup created: {}", info.name));
            backup::prune_kind(&dir, "auto", AUTO_BACKUPS_KEPT);
        }
        Err(err) => logging::warn(&format!("Automatic backup failed: {err}")),
    }
}

struct WindowTracker {
    state: Mutex<WindowState>,
    path: PathBuf,
    saver: DebouncedSaver,
}

static WINDOW_TRACKER: OnceLock<WindowTracker> = OnceLock::new();

fn init_window_tracker(data_dir: &std::path::Path) {
    let path = WindowState::path_in(data_dir);
    let initial = WindowState::load(&path).unwrap_or_default();
    let saver = DebouncedSaver::spawn(Duration::from_millis(500), || {
        flush_window_state();
    });
    let _ = WINDOW_TRACKER.set(WindowTracker {
        state: Mutex::new(initial),
        path,
        saver,
    });
}

fn flush_window_state() {
    if let Some(tracker) = WINDOW_TRACKER.get() {
        if let Ok(ws) = tracker.state.lock() {
            let _ = ws.save(&tracker.path);
        }
    }
}

fn capture_window_geometry(window: &tauri::Window) {
    if window.label() != "main" {
        return;
    }
    let Some(tracker) = WINDOW_TRACKER.get() else {
        return;
    };
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    let maximized = window.is_maximized().unwrap_or(false);
    if let Ok(mut ws) = tracker.state.lock() {
        ws.maximized = maximized;
        if !maximized {
            if let Ok(pos) = window.outer_position() {
                ws.x = pos.x;
                ws.y = pos.y;
            }
            if let Ok(size) = window.inner_size() {
                if size.width > 0 && size.height > 0 {
                    ws.width = size.width;
                    ws.height = size.height;
                    *ws = ws.normalized();
                }
            }
        }
    }
    tracker.saver.request();
}

fn restore_window_geometry(window: &tauri::WebviewWindow) {
    let Some(tracker) = WINDOW_TRACKER.get() else {
        return;
    };
    let ws = match tracker.state.lock() {
        Ok(g) => *g,
        Err(_) => return,
    };
    let _ = window.set_size(PhysicalSize::new(ws.width, ws.height));
    if ws.is_on_screen() {
        let _ = window.set_position(PhysicalPosition::new(ws.x, ws.y));
    }
    if ws.maximized {
        let _ = window.maximize();
    }
}

static QUIT_REQUESTED: AtomicBool = AtomicBool::new(false);
static CLOSING_MAIN_WINDOW: AtomicBool = AtomicBool::new(false);
static RECREATING_MAIN_WINDOW: AtomicBool = AtomicBool::new(false);

struct RecreateGuard;
impl Drop for RecreateGuard {
    fn drop(&mut self) {
        RECREATING_MAIN_WINDOW.store(false, Ordering::Release);
    }
}

fn show_existing_main_window(app: &AppHandle, window: &tauri::WebviewWindow) {
    set_main_window_hidden(app, false);
    let _ = window.show();
    if window.is_minimized().unwrap_or(false) {
        let _ = window.unminimize();
    }
    let _ = window.set_focus();
    // Resize events fired while restoring can briefly mark it hidden; it is visible now.
    set_main_window_hidden(app, false);
}

/// Restores the main window immediately if it exists and is not mid-teardown, or recreates
/// it on a worker thread so tray clicks never block the event loop.
pub(crate) fn request_open_main_window(app: &AppHandle) {
    if !CLOSING_MAIN_WINDOW.load(Ordering::Acquire) {
        if let Some(window) = app.get_webview_window("main") {
            show_existing_main_window(app, &window);
            return;
        }
    }
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("tray-open".into())
        .spawn(move || show_or_recreate_main_window(&app));
}

fn show_or_recreate_main_window(app: &AppHandle) {
    if !CLOSING_MAIN_WINDOW.load(Ordering::Acquire) {
        if let Some(window) = app.get_webview_window("main") {
            show_existing_main_window(app, &window);
            return;
        }
    }
    if RECREATING_MAIN_WINDOW
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let _guard = RecreateGuard;

    // If the previous window is mid-teardown (CloseRequested -> Destroyed), wait briefly for it
    // to finish closing so we don't show a dying window or collide on the "main" label.
    if CLOSING_MAIN_WINDOW.load(Ordering::Acquire) {
        for _ in 0..140 {
            if !CLOSING_MAIN_WINDOW.load(Ordering::Acquire)
                && app.get_webview_window("main").is_none()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    if let Some(window) = app.get_webview_window("main") {
        if !CLOSING_MAIN_WINDOW.load(Ordering::Acquire) {
            show_existing_main_window(app, &window);
            return;
        }
    }

    let settings = app.try_state::<AppState>().map(|s| s.app_settings());
    let (always_on_top, is_light) = match settings {
        Some(s) => (s.always_on_top, tray::is_light_theme(s.theme)),
        None => (false, false),
    };
    let bg_color = if is_light {
        tauri::window::Color(242, 241, 246, 255)
    } else {
        tauri::window::Color(17, 17, 19, 255)
    };

    // Recreate the WebView2 window on demand after it was destroyed on close
    match WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("Stellars — Multi-Bus Audio Router")
        .inner_size(1280.0, 820.0)
        .min_inner_size(1024.0, 700.0)
        .resizable(true)
        .decorations(false)
        .shadow(true)
        .background_color(bg_color)
        .always_on_top(always_on_top)
        .visible(false)
        .build()
    {
        Ok(window) => {
            restore_window_geometry(&window);
            let _ = window.show();
            let _ = window.set_focus();
            set_main_window_hidden(app, false);
        }
        Err(err) => {
            logging::warn(&format!("Failed to recreate main window: {err}"));
        }
    }
}

/// Tells the meter stream whether the main window can be seen, so it can stop while it cannot.
fn set_main_window_hidden(app: &AppHandle, hidden: bool) {
    if let Some(state) = app.try_state::<AppState>() {
        state.meter_pacing.set_window_hidden(hidden);
    }
}

/// Stops the meter stream and audio engine, then exits the whole process.
pub(crate) fn quit_application(app: &AppHandle) {
    QUIT_REQUESTED.store(true, Ordering::SeqCst);
    crate::tray::notify_state_changed();
    interop::hotkeys::stop();
    if let Some(cell) = DEVICE_WATCH.get() {
        if let Ok(mut g) = cell.lock() {
            if let Some(h) = g.take() {
                h.stop();
            }
        }
    }
    if let Some(cell) = FOREGROUND_WATCH.get() {
        if let Ok(mut g) = cell.lock() {
            if let Some(h) = g.take() {
                h.stop();
            }
        }
    }
    flush_window_state();
    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(mut g) = state.volume_watcher.lock() {
            if let Some(w) = g.take() {
                w.stop();
            }
        }
        if let Some(flag) = state
            .meter_stream_cancel
            .lock()
            .ok()
            .and_then(|mut g| g.take())
        {
            flag.store(true, Ordering::Release);
        }
        state.flush_config();
        state.current_engine().shutdown();
        state::session_guard::end(&state.data_dir());
    }
    logging::info("Stellars quitting");
    app.exit(0);
}

/// Applies "always on top", persisted geometry, and "start minimized to tray" before the user sees the window.
fn apply_startup_window_settings(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let settings = state.app_settings();
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_always_on_top(settings.always_on_top);
        restore_window_geometry(&window);
        if settings.start_minimized {
            let _ = window.hide();
            state.meter_pacing.set_window_hidden(true);
        }
    }
}

fn start_global_hotkeys(app: AppHandle, initial: state::app_settings::GlobalHotkeys) {
    use interop::hotkeys::HotkeyAction;
    interop::hotkeys::start(initial, move |action| {
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        match action {
            HotkeyAction::MuteMic => {
                let muted = state.toggle_mic_mute();
                logging::info(if muted { "Hotkey: microphone muted" } else { "Hotkey: microphone unmuted" });
                let _ = app.emit("config-changed", ());
            }
            HotkeyAction::MuteAll => {
                let muted = state.toggle_mute_all();
                logging::info(if muted { "Hotkey: all channels muted" } else { "Hotkey: channel mutes restored" });
                let _ = app.emit("config-changed", ());
            }
            HotkeyAction::NextScene => {
                if let Some(name) = state.next_scene() {
                    logging::info(&format!("Hotkey: scene switched to {name}"));
                    let _ = app.emit("scene-applied", SceneApplied { id: String::new(), name });
                }
            }
            HotkeyAction::ChatMixUp | HotkeyAction::ChatMixDown => {
                let delta = if action == HotkeyAction::ChatMixUp { 0.1 } else { -0.1 };
                let engine = state.current_engine();
                let current = engine
                    .config
                    .lock()
                    .map(|c| c.chat_mix_balance)
                    .unwrap_or(0.0);
                let next = (current + delta).clamp(-1.0, 1.0);
                engine.set_chat_mix(next);
                state.persist_config(&engine);
                let _ = app.emit("config-changed", ());
            }
        }
    });
}

/// Honours "close button quits" and "minimize to tray".
fn handle_close_and_minimize(window: &tauri::Window, event: &tauri::WindowEvent) {
    let Some(state) = window.app_handle().try_state::<AppState>() else {
        return;
    };
    let settings = state.app_settings();
    if let tauri::WindowEvent::Resized(_) = event {
        let hidden = window.is_minimized().unwrap_or(false) || !window.is_visible().unwrap_or(true);
        state.meter_pacing.set_window_hidden(hidden);
    }
    if matches!(event, tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_)) {
        capture_window_geometry(window);
    }
    match event {
        // Only a visible window can be focused, so this always clears a stuck "hidden" state.
        tauri::WindowEvent::Focused(true) => state.meter_pacing.set_window_hidden(false),
        tauri::WindowEvent::CloseRequested { .. } => {
            capture_window_geometry(window);
            flush_window_state();
            if window.label() == "main" {
                CLOSING_MAIN_WINDOW.store(true, Ordering::Release);
            }
            // Hide immediately so closing feels instant while WebView2 tears down in the background.
            let _ = window.hide();
            state.meter_pacing.set_window_hidden(true);
            if settings.close_behavior == CloseBehavior::Quit {
                quit_application(window.app_handle());
            }
        }
        tauri::WindowEvent::Resized(_)
            if settings.minimize_to_tray && window.is_minimized().unwrap_or(false) =>
        {
            if window.label() == "main" {
                CLOSING_MAIN_WINDOW.store(true, Ordering::Release);
            }
            let _ = window.hide();
            state.meter_pacing.set_window_hidden(true);
            // Destroy the WebView2 window (without triggering CloseRequested/Quit) so
            // msedgewebview2.exe exits in the background just like closing to tray.
            let _ = window.destroy();
        }
        _ => {}
    }
}

/// `stellars.exe --setup-cables`, run by the installer: sets up the virtual audio cables and exits
/// without opening a window or starting the audio engine.
fn run_cable_setup_and_exit() {
    if let Some(dir) = RouterConfig::default_config_path().parent() {
        logging::init(dir);
    }
    logging::info("Installer: setting up virtual audio cables");
    let (actions, reboot_recommended) = interop::cables::run_installer_setup();
    for line in actions {
        logging::info(&format!("Installer: {line}"));
    }
    if reboot_recommended {
        logging::info("Installer: Windows needs a restart before the virtual cables appear");
        std::process::exit(interop::cables::SETUP_REBOOT_EXIT_CODE);
    }
}

/// `stellars.exe --uninstall-cables`, run by the uninstaller: removes the cables Stellars installed
/// and restores the Windows audio routing, then exits.
fn run_cable_uninstall_and_exit() {
    if let Some(dir) = RouterConfig::default_config_path().parent() {
        logging::init(dir);
    }
    logging::info("Uninstaller: restoring Windows audio");
    let (actions, reboot_recommended) = interop::uninstall::run_uninstaller_cleanup();
    for line in actions {
        logging::info(&format!("Uninstaller: {line}"));
    }
    if reboot_recommended {
        std::process::exit(interop::uninstall::UNINSTALL_REBOOT_EXIT_CODE);
    }
}

fn main() {
    if interop::uninstall::is_uninstall_invocation(std::env::args()) {
        run_cable_uninstall_and_exit();
        return;
    }
    if interop::cables::is_setup_invocation(std::env::args()) {
        run_cable_setup_and_exit();
        return;
    }
    let app = tauri::Builder::default()
        // Must be the first plugin. A second launch exits right away and asks this instance to
        // show its window instead.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            let app = app.clone();
            // Window creation must not run on the callback's thread.
            let _ = std::thread::Builder::new()
                .name("single-instance".into())
                .spawn(move || show_or_recreate_main_window(&app));
        }))
        .setup(|app| {
            let config_path = RouterConfig::default_config_path();
            if let Some(dir) = config_path.parent() {
                logging::init(dir);
            }
            logging::install_panic_hook();
            logging::info(&format!("Stellars {} starting", env!("CARGO_PKG_VERSION")));
            // A leftover marker means the last session crashed: apps may still be routed to the
            // silent sink in Windows, so send them back to their normal device first.
            let crashed = config_path.parent().is_some_and(state::session_guard::begin);
            if crashed {
                logging::warn("The previous session did not end cleanly; resetting per-app audio routing");
                let _ = interop::policy::clear_all_persisted_endpoints();
            }
            let app_state = AppState::new(config_path);
            app_state.recovered_from_crash.store(crashed, Ordering::Relaxed);
            let data_dir = app_state.data_dir();
            init_window_tracker(&data_dir);
            let initial_hotkeys = app_state.app_settings().hotkeys;
            let initial_monitor = app_state
                .current_engine()
                .config
                .lock()
                .ok()
                .and_then(|c| c.master_output_device_id.clone());
            let vol_watcher = interop::endpoint_volume::EndpointVolumeWatcher::spawn(
                app.handle().clone(),
                initial_monitor,
            );
            if let Ok(mut g) = app_state.volume_watcher.lock() {
                *g = Some(vol_watcher);
            }
            app.manage(app_state);
            tray::setup(app.handle())?;
            apply_startup_window_settings(app.handle());
            run_auto_backup(app.handle());
            spawn_device_watcher(app.handle().clone());
            spawn_scene_watcher(app.handle().clone());
            start_global_hotkeys(app.handle().clone(), initial_hotkeys);
            update::start(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            handle_close_and_minimize(window, event);
            // Section 0 & Phase 4.3:
            // When the user closes the window, we stop the 60Hz meter channel and let Tauri
            // destroy the WebviewWindow (terminating msedgewebview2.exe so background RAM < 15 MB).
            if let tauri::WindowEvent::Destroyed = event {
                if window.label() == "main" {
                    CLOSING_MAIN_WINDOW.store(false, Ordering::Release);
                }
                if let Some(state) = window.app_handle().try_state::<AppState>() {
                    if let Ok(mut cancel_guard) = state.meter_stream_cancel.lock() {
                        if let Some(flag) = cancel_guard.take() {
                            flag.store(true, Ordering::Release);
                        }
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_router_state,
            commands::refresh_audio_processes,
            commands::set_chat_mix,
            commands::set_master_volume,
            commands::get_monitor_hardware_volume,
            commands::set_monitor_hardware_volume,
            commands::set_stream_config,
            commands::set_stream_channel,
            commands::set_bus_volume_mute,
            commands::set_bus_audition,
            commands::set_eq_band,
            commands::get_eq_curve,
            commands::set_bus_dynamics,
            commands::set_mic_to_monitor,
            commands::route_process_to_bus,
            commands::unroute_process,
            commands::reset_all_endpoints,
            commands::set_audio_devices,
            commands::set_windows_default_device,
            commands::get_virtual_cable_status,
            commands::auto_route_virtual_cables,
            commands::install_or_repair_virtual_cables,
            commands::subscribe_peak_meters,
            commands::set_meter_rate,
            commands::window_minimize,
            commands::window_toggle_maximize,
            commands::window_close,
            commands::window_is_maximized,
            commands::get_app_settings,
            commands::set_app_settings,
            commands::get_app_info,
            commands::open_data_folder,
            commands::open_external,
            commands::quit_application,
            commands::get_diagnostics,
            commands::get_log_tail,
            commands::get_update_status,
            commands::check_for_updates,
            commands::download_update,
            commands::install_update,
            commands::get_setup_checks,
            commands::restore_windows_audio,
            commands::resume_audio_engine,
            commands::export_support_file,
            commands::export_presets,
            commands::export_presets_file,
            commands::import_presets,
            commands::open_logs_folder,
            commands::create_backup,
            commands::list_backups,
            commands::delete_backup,
            commands::open_backups_folder,
            commands::restore_backup,
            commands::set_bus_extras,
            commands::set_ducking,
            commands::set_process_volume,
            commands::get_presets,
            commands::save_user_preset,
            commands::delete_user_preset,
            commands::save_scene,
            commands::update_scene,
            commands::delete_scene,
            commands::apply_scene,
            commands::save_output_profile,
            commands::delete_output_profile,
            commands::apply_output_profile,
            commands::set_app_theme,
            commands::set_global_hotkeys,
            commands::set_mic_sidetone,
            commands::set_sidetone_gain,
            commands::set_mic_sidetone_gain,
            commands::set_bus_pan,
            commands::set_test_tone,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Stellars Sonar Tauri application");

    app.run(|_app_handle, event| {
        // Keep the Rust WASAPI engine alive in the System Tray when the WebView2 window is destroyed
        if let RunEvent::ExitRequested { api, .. } = event {
            if !QUIT_REQUESTED.load(Ordering::SeqCst) {
                api.prevent_exit();
            }
        }
    });
}
