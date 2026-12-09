//! Windows system proxy and auto-start integration.
//!
//! The system proxy is only ever touched when a backup file exists, i.e. when
//! this app is the one that turned it on. Without that guard, quitting while
//! the user runs another client on the same port (v2rayN also listens on
//! 127.0.0.1:10808) would silently wipe their own proxy setting.

#[cfg(windows)]
const DEFAULT_OVERRIDE: &str = "<local>;localhost;127.*;10.*;172.16.*;172.17.*;172.18.*;172.19.*;172.20.*;172.21.*;172.22.*;172.23.*;172.24.*;172.25.*;172.26.*;172.27.*;172.28.*;172.29.*;172.30.*;172.31.*;192.168.*";

#[cfg(windows)]
fn read_current() -> Option<(u32, String, String)> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        .ok()?;
    let enable: u32 = key.get_value("ProxyEnable").unwrap_or(0);
    let server: String = key.get_value("ProxyServer").unwrap_or_default();
    let bypass: String = key.get_value("ProxyOverride").unwrap_or_default();
    Some((enable, server, bypass))
}

#[cfg(windows)]
fn apply_proxy(enable: bool, server: &str, bypass: &str) -> Result<(), String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        .map_err(|error| format!("打开 Internet 设置失败: {error}"))?;
    key.set_value("ProxyEnable", &if enable { 1u32 } else { 0u32 })
        .map_err(|error| format!("写入 ProxyEnable 失败: {error}"))?;
    if enable {
        key.set_value("ProxyServer", &server)
            .map_err(|error| format!("写入 ProxyServer 失败: {error}"))?;
    }
    key.set_value("ProxyOverride", &bypass)
        .map_err(|error| format!("写入 ProxyOverride 失败: {error}"))?;
    Ok(())
}

#[cfg(windows)]
fn refresh_wininet() {
    use std::ptr::null_mut;
    use windows_sys::Win32::Networking::WinInet::{
        InternetSetOptionW, INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED,
    };
    unsafe {
        InternetSetOptionW(
            null_mut(),
            INTERNET_OPTION_SETTINGS_CHANGED,
            null_mut(),
            0,
        );
        InternetSetOptionW(null_mut(), INTERNET_OPTION_REFRESH, null_mut(), 0);
    }
}

#[cfg(windows)]
fn save_backup(backup: &std::path::Path, port: u16) -> Result<(), String> {
    if backup.is_file() {
        return Ok(());
    }
    let Some((enable, server, bypass)) = read_current() else {
        return Ok(());
    };
    // If the registry already points at our own mixed port, this value is a
    // leftover of an earlier run, not the user's original proxy. Storing it
    // would make "restore" re-enable a dead port, so record "off" instead.
    let body = if server.trim() == format!("127.0.0.1:{port}") {
        "0\n\n".to_string()
    } else {
        format!("{enable}\n{server}\n{bypass}")
    };
    std::fs::write(backup, body).map_err(|error| format!("保存原始代理设置失败: {error}"))
}

#[cfg(windows)]
fn restore_backup(backup: &std::path::Path) -> Result<(), String> {
    if !backup.is_file() {
        return Ok(());
    }
    let content = std::fs::read_to_string(backup).unwrap_or_default();
    let mut lines = content.lines();
    let enable = lines
        .next()
        .and_then(|value| value.trim().parse::<u32>().ok())
        .unwrap_or(0);
    let server = lines.next().unwrap_or("").to_string();
    let mut bypass = lines.next().unwrap_or("").to_string();
    if bypass.is_empty() {
        bypass = DEFAULT_OVERRIDE.to_string();
    }
    let result = if enable == 1 && !server.is_empty() {
        apply_proxy(true, &server, &bypass)
    } else {
        apply_proxy(false, "", &bypass)
    };
    let _ = std::fs::remove_file(backup);
    result
}

#[cfg(windows)]
pub fn set_system_proxy(
    enable: bool,
    port: u16,
    backup: &std::path::Path,
    bypass: &str,
) -> Result<(), String> {
    if enable {
        save_backup(backup, port)?;
        let override_list = if bypass.trim().is_empty() {
            DEFAULT_OVERRIDE
        } else {
            bypass.trim()
        };
        apply_proxy(true, &format!("127.0.0.1:{port}"), override_list)?;
    } else {
        restore_backup(backup)?;
    }
    refresh_wininet();
    Ok(())
}

#[cfg(windows)]
pub fn port_is_listening(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        std::time::Duration::from_millis(400),
    )
    .is_ok()
}

/// Snapshot of the OS proxy for the settings page: whether it is on, what it
/// points at, whether that address is our own mixed port, and whether we still
/// hold a backup of the user's original value.
#[cfg(windows)]
pub fn status(backup: &std::path::Path, port: u16) -> (bool, String, bool, bool) {
    let Some((enable, server, _)) = read_current() else {
        return (false, String::new(), false, backup.is_file());
    };
    let ours = server.trim() == format!("127.0.0.1:{port}");
    (enable == 1, server, ours, backup.is_file())
}

/// Explicit "repair the proxy" action for the settings page. Restores the
/// user's own value when a backup exists, otherwise only switches off a
/// setting that points at our own dead port; anything else is left alone.
#[cfg(windows)]
pub fn force_clear(backup: &std::path::Path, port: u16) -> Result<String, String> {
    let Some((enable, server, _)) = read_current() else {
        return Err("读取系统代理注册表失败".to_string());
    };
    if backup.is_file() {
        restore_backup(backup)?;
        refresh_wininet();
        return Ok("已还原为 FluxTunnel 启用前的系统代理设置".to_string());
    }
    let ours = server.trim() == format!("127.0.0.1:{port}");
    if enable == 1 && ours {
        apply_proxy(false, "", DEFAULT_OVERRIDE)?;
        refresh_wininet();
        return Ok("已关闭残留的系统代理".to_string());
    }
    if enable == 1 {
        return Ok(format!(
            "系统代理指向 {server}，不是 FluxTunnel 设置的，未做改动"
        ));
    }
    Ok("系统代理本来就没有开启，无需修复".to_string())
}

#[cfg(windows)]
pub fn status_text(backup: &std::path::Path, port: u16) -> String {
    let (enable, server, ours, backup_exists) = status(backup, port);
    if !enable {
        return "当前未启用系统代理".to_string();
    }
    if ours {
        return format!("当前指向 127.0.0.1:{port}（FluxTunnel）");
    }
    if backup_exists {
        return format!("当前指向 {server}（FluxTunnel 记录的原值）");
    }
    format!("当前指向 {server}（其他程序设置）")
}

/// Clears a proxy left behind by an unclean shutdown, restoring the user's own
/// settings; re-applies ours when the store says it should be on. Without a
/// backup, a matching port is only treated as ours when nothing is listening on
/// it - otherwise it is another client of the user's (v2rayN also uses 10808).
#[cfg(windows)]
pub fn reconcile(backup: &std::path::Path, port: u16, expected_on: bool, bypass: &str) {
    let Some((enable, server, _)) = read_current() else {
        return;
    };
    let ours = server.trim() == format!("127.0.0.1:{port}");
    if expected_on {
        if enable != 1 || !ours {
            let _ = set_system_proxy(true, port, backup, bypass);
        }
    } else if backup.is_file() {
        // Only undo a change we made ourselves; the backup proves ownership.
        let _ = restore_backup(backup);
        refresh_wininet();
    } else if enable == 1 && ours && !port_is_listening(port) {
        let _ = apply_proxy(false, "", DEFAULT_OVERRIDE);
        refresh_wininet();
    }
}

#[cfg(not(windows))]
pub fn set_system_proxy(
    _enable: bool,
    _port: u16,
    _backup: &std::path::Path,
    _bypass: &str,
) -> Result<(), String> {
    Err("当前平台暂不支持自动设置系统代理，请手动把系统代理指向 127.0.0.1:10808".to_string())
}

#[cfg(not(windows))]
pub fn reconcile(_backup: &std::path::Path, _port: u16, _expected_on: bool, _bypass: &str) {}

#[cfg(not(windows))]
pub fn status(_backup: &std::path::Path, _port: u16) -> (bool, String, bool, bool) {
    (false, String::new(), false, false)
}

#[cfg(not(windows))]
pub fn status_text(_backup: &std::path::Path, _port: u16) -> String {
    "当前平台不支持自动设置系统代理".to_string()
}

#[cfg(not(windows))]
pub fn force_clear(_backup: &std::path::Path, _port: u16) -> Result<String, String> {
    Err("当前平台不支持自动设置系统代理".to_string())
}

#[cfg(windows)]
pub fn set_autostart(enable: bool) -> Result<(), String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .map_err(|error| format!("打开启动项注册表失败: {error}"))?;
    if enable {
        let exe = std::env::current_exe().map_err(|error| format!("获取程序路径失败: {error}"))?;
        let value = format!("\"{}\" --silent", exe.display());
        key.set_value("FluxTunnel", &value)
            .map_err(|error| format!("写入开机启动失败: {error}"))?;
    } else {
        let _ = key.delete_value("FluxTunnel");
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn set_autostart(_enable: bool) -> Result<(), String> {
    Ok(())
}
