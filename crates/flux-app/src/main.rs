#![cfg_attr(windows, windows_subsystem = "windows")]

mod commands;
mod engine;
mod state;
mod subscription;
mod sysproxy;
mod tray;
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

fn main() {
    enable_dpi_awareness();
    let app = tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();
            let paths = state::Paths::new(&handle).map_err(|error| error.to_string())?;
            let store = state::load_store(&paths);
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

            // The window is declared as 1180x740 logical pixels. Some Windows
            // builds create it using physical pixels when the process becomes
            // DPI-aware, which shrinks the WebView viewport and clips the UI.
            // Force the physical size with Win32 once the window has settled on
            // its monitor (GetDpiForWindow is still 96 during setup).
            #[cfg(windows)]
            {
                let resize_handle = handle.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(1200)).await;
                    force_window_size(&resize_handle, 1180.0, 740.0);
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
            commands::quit_app,
        ])
        .build(tauri::generate_context!())
        .expect("error while building FluxTunnel");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            let state = app_handle.state::<state::AppState>();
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
