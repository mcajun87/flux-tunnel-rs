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
    // ProxyServer 无论开关都写：关闭时用于把启用前的地址写回原样，避免留
    // 下 127.0.0.1:<我们的端口> 这种"下次在 IE 里再打开就指到别人端口"的坑。
    key.set_value("ProxyServer", &server)
        .map_err(|error| format!("写入 ProxyServer 失败: {error}"))?;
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

/// 只把 ProxyEnable 写成 0，其余值原样留着。
/// 关闭代理不该顺手改掉用户的 ProxyServer / ProxyOverride。
#[cfg(windows)]
fn disable_only() -> Result<(), String> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Internet Settings",
            KEY_READ | KEY_WRITE,
        )
        .map_err(|error| format!("打开 Internet 设置失败: {error}"))?;
    key.set_value("ProxyEnable", &0u32)
        .map_err(|error| format!("写入 ProxyEnable 失败: {error}"))?;
    Ok(())
}

/// 把备份里的原始值写回去（可能重新打开代理），调用方随后必须再强制关闭
/// ProxyEnable，保证"恢复原值"最终落到能上网的状态。
#[cfg(windows)]
fn restore_values(backup: &std::path::Path) -> bool {
    if !backup.is_file() {
        return false;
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
        apply_proxy(false, &server, &bypass)
    };
    result.is_ok()
}

#[cfg(windows)]
pub fn set_system_proxy(
    enable: bool,
    port: u16,
    backup: &std::path::Path,
    bypass: &str,
) -> Result<String, String> {
    if enable {
        save_backup(backup, port)?;
        proxy_on(port, bypass)
    } else {
        let message = proxy_off(backup)?;
        let _ = std::fs::remove_file(backup);
        Ok(message)
    }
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

/// 删掉会压过静态代理的 PAC 脚本，返回脚本地址（空的表示本来就没有）。
#[cfg(windows)]
fn clear_pac() -> String {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(key) = hkcu.open_subkey_with_flags(
        r"Software\Microsoft\Windows\CurrentVersion\Internet Settings",
        KEY_READ | KEY_WRITE,
    ) else {
        return String::new();
    };
    let pac: String = key.get_value("AutoConfigURL").unwrap_or_default();
    if !pac.trim().is_empty() {
        let _ = key.delete_value("AutoConfigURL");
    }
    pac
}

/// 打开"走代理"：把 IE/WinINET 指向本地混合端口，并清掉会抢方向盘的 PAC
/// 脚本。端口没监听时直接报错，绝不把用户指到一个死端口上。
#[cfg(windows)]
pub fn proxy_on(port: u16, bypass: &str) -> Result<String, String> {
    if !port_is_listening(port) {
        return Err(format!("127.0.0.1:{port} 还没有监听，先启动内核再打开代理"));
    }
    let override_list = if bypass.trim().is_empty() {
        DEFAULT_OVERRIDE
    } else {
        bypass.trim()
    };
    apply_proxy(true, &format!("127.0.0.1:{port}"), override_list)?;
    let pac = clear_pac();
    refresh_wininet();
    Ok(if pac.trim().is_empty() {
        format!("已走代理：127.0.0.1:{port}")
    } else {
        format!("已走代理：127.0.0.1:{port}；同时清掉了 PAC 脚本 {pac}")
    })
}

/// 打开"正常上网"：先把留有备份的原始值写回，再强制关掉 ProxyEnable。
/// 无论原值是什么，结果都是直连，不存在"恢复了却还是断网"这条路径。
#[cfg(windows)]
pub fn proxy_off(backup: &std::path::Path) -> Result<String, String> {
    let restored = restore_values(backup);
    disable_only()?;
    let pac = clear_pac();
    refresh_wininet();
    let mut message = String::from("已切回直连（系统代理已关闭）");
    if restored {
        message.push_str("，并写回了启用前的原始代理地址");
    }
    if !pac.trim().is_empty() {
        message.push_str(&format!("；清掉了残留的 PAC 脚本 {pac}"));
    }
    Ok(message)
}

/// 诊断信息给设置页的"IE 代理"一行用：开关、地址、端口是否活着、有没有 PAC。
#[cfg(windows)]
pub fn diagnose(backup: &std::path::Path, port: u16) -> serde_json::Value {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        .ok();
    let enable = key
        .as_ref()
        .and_then(|key| key.get_value::<u32, _>("ProxyEnable").ok())
        .unwrap_or(0)
        == 1;
    let server = key
        .as_ref()
        .and_then(|key| key.get_value::<String, _>("ProxyServer").ok())
        .unwrap_or_default();
    let pac = key
        .as_ref()
        .and_then(|key| key.get_value::<String, _>("AutoConfigURL").ok())
        .unwrap_or_default();
    let auto_detect = key
        .as_ref()
        .and_then(|key| key.get_value::<u32, _>("AutoDetect").ok())
        .unwrap_or(1)
        != 0;
    let listening = port_is_listening(port);
    let ours = server.trim() == format!("127.0.0.1:{port}");
    // 代理开着、但地址里的端口没人监听，IE 会一直转到超时，表现就是断网。
    let dead = enable && !server.trim().is_empty() && server_ports(&server).iter().any(|p| !port_is_listening(*p));
    serde_json::json!({
        "enable": enable,
        "server": server,
        "ours": ours,
        "listening": listening,
        "autoConfig": pac,
        "autoDetect": auto_detect,
        "dead": dead,
        "backup": backup.is_file(),
    })
}

#[cfg(windows)]
pub fn force_clear(backup: &std::path::Path, port: u16) -> Result<String, String> {
    let Some((enable, server, _)) = read_current() else {
        return Err("读取系统代理注册表失败".to_string());
    };
    if backup.is_file() {
        let message = proxy_off(backup)?;
        let _ = std::fs::remove_file(backup);
        return Ok(message);
    }
    let ours = server.trim() == format!("127.0.0.1:{port}");
    if enable == 1 && ours {
        let message = proxy_off(std::path::Path::new(""))?;
        return Ok(message);
    }
    if enable == 1 {
        return Ok(format!(
            "系统代理指向 {server}，不是 FluxTunnel 设置的，未做改动"
        ));
    }
    Ok("系统代理本来就没有开启，无需修复".to_string())
}

/// `127.0.0.1:10808` / `http=127.0.0.1:10808;https=127.0.0.1:10808` → 端口列表。
#[cfg(windows)]
fn server_ports(server: &str) -> Vec<u16> {
    server
        .split(';')
        .filter_map(|part| part.rsplit(':').next())
        .filter_map(|port| port.trim().parse::<u16>().ok())
        .collect()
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
        let _ = proxy_off(backup);
        let _ = std::fs::remove_file(backup);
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
) -> Result<String, String> {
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

#[cfg(not(windows))]
pub fn proxy_on(_port: u16, _bypass: &str) -> Result<String, String> {
    Err("当前平台不支持自动设置系统代理".to_string())
}

#[cfg(not(windows))]
pub fn proxy_off(_backup: &std::path::Path) -> Result<String, String> {
    Err("当前平台不支持自动设置系统代理".to_string())
}

#[cfg(not(windows))]
pub fn diagnose(_backup: &std::path::Path, _port: u16) -> serde_json::Value {
    serde_json::json!({ "enable": false, "server": "", "ours": false, "listening": false, "autoConfig": "", "autoDetect": false, "dead": false })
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
