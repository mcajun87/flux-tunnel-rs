use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{App, AppHandle, Manager};

pub fn setup(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let show = MenuItem::with_id(app, "show", "显示主界面", true, None::<&str>)?;
    let connect = MenuItem::with_id(app, "connect", "连接（启用系统代理）", true, None::<&str>)?;
    // 关闭窗口默认只是收进托盘，用户很容易以为"已经退出了"。菜单里给一个明确的
    // 断开入口：停内核并还原系统代理，但窗口/托盘继续留着，随时能再连上。
    let disconnect = MenuItem::with_id(app, "disconnect", "断开连接（还原系统代理）", true, None::<&str>)?;
    let data = MenuItem::with_id(app, "data", "打开数据目录", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出 FluxTunnel", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[&show, &connect, &disconnect, &data, &quit],
    )?;

    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or("application icon is missing")?;

    TrayIconBuilder::new()
        .icon(icon)
        .menu(&menu)
        .tooltip("FluxTunnel")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_window(app),
            "connect" => {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = crate::engine::start_engine(handle).await;
                });
            }
            "disconnect" => {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = crate::engine::stop_engine(&handle).await;
                });
            }
            "data" => {
                let state = app.state::<crate::state::AppState>();
                let path = state.paths.data_dir.clone();
                let _ = std::process::Command::new("explorer").arg(path).spawn();
            }
            "quit" => {
                let state = app.state::<crate::state::AppState>();
                let backup = state.paths.data_dir.join("proxy_backup.txt");
                let _ = crate::sysproxy::set_system_proxy(false, 0, &backup, "");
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
                show_window(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}
