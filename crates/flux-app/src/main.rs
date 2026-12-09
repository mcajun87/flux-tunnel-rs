#![cfg_attr(windows, windows_subsystem = "windows")]

mod commands;
mod engine;
mod state;
mod subscription;
mod sysproxy;
mod tray;
mod unlock;
mod xray;

use std::time::Duration;
use tauri::Manager;

/// Tauri's GNU build does not embed a DPI-aware manifest, so the process starts
/// DPI-unaware and WebView2 then renders at the monitor scale inside a window
/// that was sized in physical pixels. Declare Per-Monitor V2 before any window
/// exists so logical sizing works and the UI is not clipped.
#[cfg(windows)]
fn enable_dpi_awareness() {
    #[link(name = "user32")]
    extern "system" {
        fn SetProcessDpiAwarenessContext(context: isize) -> i32;
        fn SetProcessDPIAware() -> i32;
    }
    unsafe {
        // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = (HANDLE)-4
        if SetProcessDpiAwarenessContext(-4) == 0 {
            let _ = SetProcessDPIAware();
        }
    }
}

#[cfg(not(windows))]
fn enable_dpi_awareness() {}

#[cfg(windows)]
fn force_window_size(app: &tauri::AppHandle, logical_width: f64, logical_height: f64) {
    #[link(name = "user32")]
    extern "system" {
        fn GetDpiForSystem() -> u32;
        fn SetWindowPos(
            hwnd: isize,
            insert_after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
    }
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = hwnd.0 as isize;
    let dpi = unsafe { GetDpiForSystem() }.max(96);
    let scale = dpi as f64 / 96.0;
    let width = (logical_width * scale).round() as i32;
    let height = (logical_height * scale).round() as i32;
    // SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE
    let result = unsafe {
        SetWindowPos(hwnd, 0, 0, 0, width, height, 0x0004 | 0x0010 | 0x0002)
    };
    let _ = std::fs::write(
        std::env::temp_dir().join("flux-resize.txt"),
        format!("dpi={dpi} scale={scale} target={width}x{height} result={result}"),
    );
    let _ = window.center();
}

/// Keep a local record of panics so a silent exit can be diagnosed later. The
/// file stays in the app data directory; nothing is uploaded.
///
/// The hook can only be installed once (installing it again would chain a
/// second writer and duplicate every crash file), so the target directory lives
/// in a static that later calls merely update.
static CRASH_DIR: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);
static CRASH_HOOK_INSTALLED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn install_crash_dump(data_dir: &std::path::Path) {
    if let Ok(mut slot) = CRASH_DIR.lock() {
        *slot = Some(data_dir.join("crash"));
    }
    if CRASH_HOOK_INSTALLED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let dir = CRASH_DIR.lock().ok().and_then(|slot| slot.clone());
        if let Some(dir) = dir {
            let _ = std::fs::create_dir_all(&dir);
            let stamp = unix_stamp();
            let payload = match info.payload().downcast_ref::<&str>() {
                Some(text) => (*text).to_string(),
                None => match info.payload().downcast_ref::<String>() {
                    Some(text) => text.clone(),
                    None => "panicked with a non-string payload".to_string(),
                },
            };
            let location = info
                .location()
                .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
                .unwrap_or_else(|| "unknown location".to_string());
            let thread = std::thread::current();
            let name = thread.name().unwrap_or("unnamed").to_string();
            let text = format!(
                "time: {stamp}\nthread: {name}\nlocation: {location}\nmessage: {payload}\n\nbacktrace:\n{}\n",
                std::backtrace::Backtrace::force_capture()
            );
            let _ = std::fs::write(dir.join(format!("panic-{stamp}.log")), text);
        }
        default_hook(info);
    }));
}

/// Timestamp without pulling in a date library: seconds since the epoch is
/// enough to order crash files and is what the log viewer sorts by.
fn unix_stamp() -> String {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(elapsed) => elapsed.as_secs().to_string(),
        Err(_) => "0".to_string(),
    }
}

fn main() {
    enable_dpi_awareness();
    let app = tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();
            let paths = state::Paths::new(&handle).map_err(|error| error.to_string())?;
            let store = state::load_store(&paths);
            // Local crash forensics: written to the data dir only, never sent
            // anywhere, and only when the user opted in.
            if store.settings.crash_dump {
                install_crash_dump(&paths.data_dir);
            }
            let http = reqwest::Client::builder()
                .user_agent("FluxTunnel/0.1")
                .timeout(Duration::from_secs(180))
                .build()?;
            app.manage(state::AppState::new(paths, store, http));
            tray::setup(app)?;

            if let Some(window) = app.get_webview_window("main") {
                if std::env::args().any(|arg| arg == "--silent") {
                    let _ = window.hide();
                }
            }

            // The window is declared as 954x736 logical pixels. Some Windows
            // builds create it using physical pixels when the process becomes
            // DPI-aware, which shrinks the WebView viewport and clips the UI.
            // Force the physical size with Win32 once the window has settled on
            // its monitor (GetDpiForWindow is still 96 during setup).
            #[cfg(windows)]
            {
                let resize_handle = handle.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(1200)).await;
                    force_window_size(&resize_handle, 954.0, 736.0);
                });
            }

            engine::spawn_traffic_loop(handle.clone());
            engine::spawn_watchdog(handle.clone());
            subscription::spawn_auto_refresh_loop(handle.clone());

            let bootstrap_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                commands::bootstrap(bootstrap_handle).await;
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                let state = app.state::<state::AppState>();
                if state
                    .close_to_tray
                    .load(std::sync::atomic::Ordering::Relaxed)
                {
                    api.prevent_close();
                    let _ = window.hide();
                } else {
                    let backup = state.paths.data_dir.join("proxy_backup.txt");
                    let _ = sysproxy::set_system_proxy(false, 0, &backup, "");
                    app.exit(0);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::query_nodes,
            commands::node_ids,
            commands::get_node_detail,
            commands::select_node,
            commands::fetch_exit_info,
            commands::set_favorite,
            commands::delete_nodes,
            commands::delete_dead_nodes,
            commands::pin_nodes,
            commands::node_share_links,
            commands::tcp_latency,
            commands::test_delays,
            commands::cancel_tests,
            commands::auto_select_fastest,
            commands::add_subscription,
            commands::update_subscription,
            commands::delete_subscription,
            commands::import_subscription,
            commands::refresh_all,
            commands::update_settings,
            commands::set_system_proxy,
            commands::set_system_proxy_mode,
            commands::system_proxy_status,
            commands::repair_system_proxy,
            commands::proxy_diagnose,
            commands::set_tun,
            commands::set_mode,
            commands::start_engine,
            commands::stop_engine,
            commands::restart_engine,
            commands::get_logs,
            commands::clear_logs,
            commands::open_data_dir,
            commands::xray_info,
            commands::export_config,
            commands::route_profiles,
            commands::list_connections,
            commands::close_connection,
            commands::probe_unlock,
            unlock::unlock_items,
            unlock::unlock_check,
            commands::bing_wallpapers,
            commands::system_info,
            commands::check_update,
            commands::quit_app,
        ])
        .build(tauri::generate_context!())
        .expect("error while building FluxTunnel");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            let state = app_handle.state::<state::AppState>();
            // Last-resort restore: whichever path led here (window close, tray
            // quit, app.exit from the UI), never leave Windows pointed at a
            // mixed port that is about to die.
            let backup = state.paths.data_dir.join("proxy_backup.txt");
            let _ = sysproxy::set_system_proxy(false, 0, &backup, "");
            let pid = state
                .engine_pid
                .load(std::sync::atomic::Ordering::Relaxed);
            let xray_pid = state
                .xray_pid
                .load(std::sync::atomic::Ordering::Relaxed);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                if pid > 0 {
                    let _ = std::process::Command::new("taskkill")
                        .args(["/PID", &pid.to_string(), "/T", "/F"])
                        .creation_flags(0x0800_0000)
                        .output();
                }
                if xray_pid > 0 {
                    let _ = std::process::Command::new("taskkill")
                        .args(["/PID", &xray_pid.to_string(), "/T", "/F"])
                        .creation_flags(0x0800_0000)
                        .output();
                }
            }
        }
    });
}
