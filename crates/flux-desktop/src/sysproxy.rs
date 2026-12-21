//! System proxy integration.
//!
//! * Windows: writes `ProxyEnable` / `ProxyServer` / `ProxyOverride` under
//!   `HKCU\...\Internet Settings`, clears any PAC script and notifies WinINET.
//!   The user's original values are backed up so turning the switch off puts
//!   them back instead of leaving a dead `127.0.0.1:<port>` behind.
//! * Linux (GNOME / Unity / Xfce via XSettings): `gsettings` on
//!   `org.gnome.system.proxy`.

use std::path::Path;

#[derive(Clone, Debug, Default)]
pub struct ProxyStatus {
    pub enabled: bool,
    pub server: String,
    pub ours: bool,
}

pub fn port_is_listening(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        std::time::Duration::from_millis(400),
    )
    .is_ok()
}

// ---------------------------------------------------------------------------
// Windows
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod imp {
    use super::ProxyStatus;
    use std::path::Path;

    const DEFAULT_OVERRIDE: &str = "<local>;localhost;127.*;10.*;172.16.*;172.17.*;172.18.*;172.19.*;172.20.*;172.21.*;172.22.*;172.23.*;172.24.*;172.25.*;172.26.*;172.27.*;172.28.*;172.29.*;172.30.*;172.31.*;192.168.*";
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";

    fn read_current() -> Option<(u32, String, String)> {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let key = hkcu.open_subkey(KEY).ok()?;
        let enable: u32 = key.get_value("ProxyEnable").unwrap_or(0);
        let server: String = key.get_value("ProxyServer").unwrap_or_default();
        let bypass: String = key.get_value("ProxyOverride").unwrap_or_default();
        Some((enable, server, bypass))
    }

    fn write_values(enable: bool, server: &str, bypass: &str) -> Result<(), String> {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu
            .create_subkey(KEY)
            .map_err(|e| format!("打开 Internet 设置失败: {e}"))?;
        key.set_value("ProxyEnable", &if enable { 1u32 } else { 0u32 })
            .map_err(|e| format!("写入 ProxyEnable 失败: {e}"))?;
        key.set_value("ProxyServer", &server)
            .map_err(|e| format!("写入 ProxyServer 失败: {e}"))?;
        key.set_value("ProxyOverride", &bypass)
            .map_err(|e| format!("写入 ProxyOverride 失败: {e}"))?;
        Ok(())
    }

    fn notify_wininet() {
        use std::ptr::null_mut;
        use windows_sys::Win32::Networking::WinInet::{
            InternetSetOptionW, INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED,
        };
        unsafe {
            InternetSetOptionW(null_mut(), INTERNET_OPTION_SETTINGS_CHANGED, null_mut(), 0);
            InternetSetOptionW(null_mut(), INTERNET_OPTION_REFRESH, null_mut(), 0);
        }
    }

    fn clear_pac() {
        use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
        use winreg::RegKey;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok(key) = hkcu.open_subkey_with_flags(KEY, KEY_READ | KEY_WRITE) {
            let pac: String = key.get_value("AutoConfigURL").unwrap_or_default();
            if !pac.trim().is_empty() {
                let _ = key.delete_value("AutoConfigURL");
            }
        }
    }

    pub fn status(backup: &Path, port: u16) -> ProxyStatus {
        let Some((enable, server, _)) = read_current() else {
            return ProxyStatus::default();
        };
        ProxyStatus {
            enabled: enable == 1,
            ours: server.trim() == format!("127.0.0.1:{port}"),
            server,
        }
    }

    pub fn enable(port: u16, backup: &Path, bypass: &str) -> Result<String, String> {
        if !super::port_is_listening(port) {
            return Err(format!("127.0.0.1:{port} 还没有监听，先启动内核再打开系统代理"));
        }
        if !backup.is_file() {
            if let Some((enable, server, old_bypass)) = read_current() {
                let body = if server.trim() == format!("127.0.0.1:{port}") {
                    "0\n\n".to_string()
                } else {
                    format!("{enable}\n{server}\n{old_bypass}")
                };
                let _ = std::fs::write(backup, body);
            }
        }
        let override_list = if bypass.trim().is_empty() {
            DEFAULT_OVERRIDE
        } else {
            bypass.trim()
        };
        write_values(true, &format!("127.0.0.1:{port}"), override_list)?;
        clear_pac();
        notify_wininet();
        Ok(format!("系统代理已开启 → 127.0.0.1:{port}"))
    }

    pub fn disable(backup: &Path) -> Result<String, String> {
        let mut server = String::new();
        let mut bypass = String::new();
        if backup.is_file() {
            let content = std::fs::read_to_string(backup).unwrap_or_default();
            let mut lines = content.lines();
            let _orig_enable = lines.next().unwrap_or("0");
            server = lines.next().unwrap_or("").to_string();
            bypass = lines.next().unwrap_or("").to_string();
        }
        if bypass.is_empty() {
            bypass = DEFAULT_OVERRIDE.to_string();
        }
        write_values(false, &server, &bypass)?;
        let _ = std::fs::remove_file(backup);
        notify_wininet();
        Ok("系统代理已关闭，已还原原始代理设置".to_string())
    }
}

// ---------------------------------------------------------------------------
// Linux (gsettings / GNOME proxy)
// ---------------------------------------------------------------------------

#[cfg(not(windows))]
mod imp {
    use super::ProxyStatus;
    use std::path::Path;
    use std::process::Command;

    fn gset(schema: &str, key: &str, value: &str) -> Result<(), String> {
        let out = Command::new("gsettings")
            .args(["set", schema, key, value])
            .output()
            .map_err(|e| format!("调用 gsettings 失败: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }

    fn gget(schema: &str, key: &str) -> String {
        Command::new("gsettings")
            .args(["get", schema, key])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default()
    }

    pub fn status(_backup: &Path, port: u16) -> ProxyStatus {
        let mode = gget("org.gnome.system.proxy", "mode");
        let host = gget("org.gnome.system.proxy.http", "host").replace('\'', "");
        let p = gget("org.gnome.system.proxy.http", "port");
        ProxyStatus {
            enabled: mode.contains("manual"),
            ours: host == "127.0.0.1" && p == port.to_string(),
            server: if host.is_empty() { String::new() } else { format!("{host}:{p}") },
        }
    }

    pub fn enable(port: u16, _backup: &Path, _bypass: &str) -> Result<String, String> {
        if !super::port_is_listening(port) {
            return Err(format!("127.0.0.1:{port} 还没有监听，先启动内核再打开系统代理"));
        }
        let port_s = port.to_string();
        gset("org.gnome.system.proxy.http", "host", "127.0.0.1")?;
        gset("org.gnome.system.proxy.http", "port", &port_s)?;
        gset("org.gnome.system.proxy.https", "host", "127.0.0.1")?;
        gset("org.gnome.system.proxy.https", "port", &port_s)?;
        gset("org.gnome.system.proxy.socks", "host", "127.0.0.1")?;
        gset("org.gnome.system.proxy.socks", "port", &port_s)?;
        gset(
            "org.gnome.system.proxy",
            "ignore-hosts",
            "['localhost', '127.0.0.0/8', '::1', '10.0.0.0/8', '172.16.0.0/12', '192.168.0.0/16']",
        )?;
        gset("org.gnome.system.proxy", "mode", "manual")?;
        Ok(format!("GNOME 系统代理已开启 → 127.0.0.1:{port}"))
    }

    pub fn disable(_backup: &Path) -> Result<String, String> {
        gset("org.gnome.system.proxy", "mode", "none")?;
        Ok("GNOME 系统代理已关闭".to_string())
    }
}

pub use imp::{disable, enable, status};