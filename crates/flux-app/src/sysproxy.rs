//! Windows system proxy and auto-start integration.

#[cfg(windows)]
pub fn set_system_proxy(enable: bool, port: u16) -> Result<(), String> {
    use std::ptr::null_mut;
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    use windows_sys::Win32::Networking::WinInet::{
        InternetSetOptionW, INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED,
    };

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let path = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
    let (key, _) = hkcu
        .create_subkey(path)
        .map_err(|error| format!("打开 Internet 设置失败: {error}"))?;
    key.set_value("ProxyEnable", &if enable { 1u32 } else { 0u32 })
        .map_err(|error| format!("写入 ProxyEnable 失败: {error}"))?;
    if enable {
        key.set_value("ProxyServer", &format!("127.0.0.1:{port}"))
            .map_err(|error| format!("写入 ProxyServer 失败: {error}"))?;
        key.set_value(
            "ProxyOverride",
            &"<local>;localhost;127.*;10.*;172.16.*;172.17.*;172.18.*;172.19.*;172.20.*;172.21.*;172.22.*;172.23.*;172.24.*;172.25.*;172.26.*;172.27.*;172.28.*;172.29.*;172.30.*;172.31.*;192.168.*",
        )
        .map_err(|error| format!("写入 ProxyOverride 失败: {error}"))?;
    }
    unsafe {
        InternetSetOptionW(
            null_mut(),
            INTERNET_OPTION_SETTINGS_CHANGED,
            null_mut(),
            0,
        );
        InternetSetOptionW(null_mut(), INTERNET_OPTION_REFRESH, null_mut(), 0);
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn set_system_proxy(_enable: bool, _port: u16) -> Result<(), String> {
    Err("当前平台暂不支持自动设置系统代理，请手动把系统代理指向 127.0.0.1:7890".to_string())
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
