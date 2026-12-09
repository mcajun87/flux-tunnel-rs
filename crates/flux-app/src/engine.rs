use crate::state::{now_ts, AppState};
use crate::xray;
use flux_core::clash::{build_engine_config, EngineOptions, XrayUpstream, PROXY_GROUP};
use flux_core::CoreKind;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::{Child, Command};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineStatus {
    Stopped,
    Starting,
    Running,
    Stopping,
    Error,
}

#[derive(Debug, Clone, Serialize)]
pub struct EngineInfo {
    pub status: EngineStatus,
    pub mixed_port: u16,
    pub controller_port: u16,
    pub current: Option<u64>,
    pub error: Option<String>,
    pub version: Option<String>,
    pub engine_name: Option<String>,
    pub pid: Option<u32>,
    pub started_at: Option<i64>,
    pub node_count: usize,
}

pub struct EngineManager {
    pub child: Option<Child>,
    pub status: EngineStatus,
    pub mixed_port: u16,
    pub controller_port: u16,
    pub secret: String,
    pub names: HashMap<u64, String>,
    pub current: Option<u64>,
    pub error: Option<String>,
    pub started_at: Option<i64>,
    pub engine_path: Option<PathBuf>,
    pub version: Option<String>,
    pub engine_name: Option<String>,
    pub pid: Option<u32>,
    pub xray: xray::XrayRuntime,
    pub xray_ports: (u16, u16),
}

impl EngineManager {
    pub fn new() -> Self {
        Self {
            child: None,
            status: EngineStatus::Stopped,
            mixed_port: 7890,
            controller_port: 9090,
            secret: "flux-tunnel".to_string(),
            names: HashMap::new(),
            current: None,
            error: None,
            started_at: None,
            engine_path: None,
            version: None,
            engine_name: None,
            pid: None,
            xray: xray::XrayRuntime::default(),
            xray_ports: (0, 0),
        }
    }

    pub fn info(&self) -> EngineInfo {
        EngineInfo {
            status: self.status,
            mixed_port: self.mixed_port,
            controller_port: self.controller_port,
            current: self.current,
            error: self.error.clone(),
            version: self.version.clone(),
            engine_name: self.engine_name.clone(),
            pid: self.pid,
            started_at: self.started_at,
            node_count: self.names.len(),
        }
    }
}

pub async fn emit_engine(app: &AppHandle) {
    let state = app.state::<AppState>();
    let info = {
        let engine = state.engine.lock().await;
        engine.info()
    };
    let _ = app.emit("engine", info);
}

/// An engine left behind by a hard kill keeps holding the mixed port and the
/// DNS listener, which makes the fresh engine fail to bind. Only the pid we
/// recorded ourselves is touched, never a user's own mihomo process.
fn kill_orphan_engine(state: &AppState, app: &AppHandle) {
    let pid_file = state.paths.data_dir.join("engine.pid");
    let Ok(text) = std::fs::read_to_string(&pid_file) else {
        return;
    };
    let _ = std::fs::remove_file(&pid_file);
    let Ok(pid) = text.trim().parse::<u32>() else {
        return;
    };
    if pid == 0 || pid == std::process::id() {
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let alive = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .creation_flags(0x0800_0000)
            .output()
            .map(|output| {
                String::from_utf8_lossy(&output.stdout)
                    .to_ascii_lowercase()
                    .contains("mihomo")
                    || String::from_utf8_lossy(&output.stdout)
                        .to_ascii_lowercase()
                        .contains("clash")
            })
            .unwrap_or(false);
        if alive {
            let _ = std::process::Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .creation_flags(0x0800_0000)
                .output();
            state.push_log(app, "warn", format!("已清理上次残留的内核进程 {pid}"));
            std::thread::sleep(Duration::from_millis(600));
        }
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
    }
}

pub async fn start_engine(app: AppHandle) -> Result<(), String> {
    // A stop in flight still owns the ports and the child handle. Waiting it
    // out here keeps a quick stop -> start click from being dropped silently.
    let mut claimed = false;
    for _ in 0..30 {
        {
            let state = app.state::<AppState>();
            let mut engine = state.engine.lock().await;
            match engine.status {
                EngineStatus::Starting | EngineStatus::Running => return Ok(()),
                EngineStatus::Stopping => {}
                _ => {
                    // Claimed here, not after spawning, so two concurrent callers
                    // cannot both pass the guard and start a second engine on the
                    // same ports.
                    engine.status = EngineStatus::Starting;
                    engine.error = None;
                    claimed = true;
                }
            }
        }
        if claimed {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    if !claimed {
        return Err("引擎正在停止，请稍候再启动".to_string());
    }
    match start_engine_inner(app.clone()).await {
        Ok(()) => Ok(()),
        Err(error) => {
            let state = app.state::<AppState>();
            {
                let mut engine = state.engine.lock().await;
                if engine.status == EngineStatus::Starting {
                    engine.status = EngineStatus::Error;
                    engine.error = Some(error.clone());
                }
            }
            emit_engine(&app).await;
            Err(error)
        }
    }
}

async fn start_engine_inner(app: AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    kill_orphan_engine(state.inner(), &app);
    let (mut settings, nodes, selected) = {
        let store = state.store.read().await;
        (store.settings.clone(), store.nodes.clone(), store.selected_node)
    };

    let controller_port = find_free_port(settings.controller_port);
    let mixed_port = find_free_port(settings.mixed_port);
    if mixed_port != settings.mixed_port {
        state.push_log(
            &app,
            "warn",
            format!(
                "混合端口 {} 已被占用，改用 {}（可能是上次异常退出的内核残留）",
                settings.mixed_port, mixed_port
            ),
        );
        settings.mixed_port = mixed_port;
        let mut store = state.store.write().await;
        store.settings.mixed_port = mixed_port;
    }
    settings.controller_port = controller_port;
    let secret = format!(
        "flux-{:016x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos() as u64)
            .unwrap_or(0)
    );

    let engine_path = state
        .paths
        .resolve_engine(&settings.engine_path)
        .ok_or_else(|| {
            "未找到代理内核。请把 mihomo 放到 resources/engine/，或在设置中指定内核路径。".to_string()
        })?;
    ensure_geoip(&engine_path, &state.paths.runtime_dir, &app);

    let mut ordered = nodes;
    if settings.max_engine_nodes > 0 {
        if let Some(selected) = selected {
            if let Some(index) = ordered.iter().position(|node| node.id == selected) {
                let node = ordered.remove(index);
                ordered.insert(0, node);
            }
        }
    }

    // Which nodes the sidecar owns. `auto` keeps everything on mihomo unless it
    // cannot build the proxy, so enabling Xray never changes existing behaviour
    // by itself.
    let mut xray_ids: HashSet<u64> = HashSet::new();
    let mut socks_port = 0u16;
    let mut http_port = 0u16;
    if settings.xray_enabled {
        socks_port = find_free_port(settings.xray_socks_port());
        http_port = find_free_port(socks_port.saturating_add(1));
        for node in &ordered {
            let mihomo_capable = node.clash.is_some() && node.protocol.engine_supported();
            let xray_capable = node.clash.is_some() && flux_core::xray_protocol::supported(node.protocol.as_str());
            if !xray_capable {
                continue;
            }
            if settings.core_for(node.protocol.as_str(), mihomo_capable) == CoreKind::Xray {
                xray_ids.insert(node.id);
            }
        }
    }
    if !xray_ids.is_empty() {
        state.push_log(
            &app,
            "info",
            format!(
                "{} 个节点交由 Xray 内核承载（本地 socks {}），其余走 mihomo",
                xray_ids.len(),
                socks_port
            ),
        );
    }

    let options = EngineOptions {
        mixed_port: settings.mixed_port,
        controller_port: settings.controller_port,
        secret: secret.clone(),
        mode: settings.mode.clone(),
        log_level: settings.log_level.clone(),
        allow_lan: settings.allow_lan,
        tun_enable: settings.tun_enable,
        ipv6: settings.ipv6,
        dns_servers: settings.dns_servers.clone(),
        custom_rules: settings.custom_rules.clone(),
        rule_rows: settings.custom_rule_rows.clone(),
        max_nodes: settings.max_engine_nodes,
        dns_hosts: {
            // Pre-resolved proxy servers come first so a user entry for the
            // same domain still wins (it is written into the map last).
            let mut hosts = match settings.presolve() {
                "hosts" => {
                    let resolved = presolve_hosts(&ordered, None, Duration::from_secs(3)).await;
                    if !resolved.is_empty() {
                        state.push_log(
                            &app,
                            "info",
                            format!("出站预解析：{} 个节点域名已写入 dns.hosts", resolved.len()),
                        );
                    }
                    resolved
                }
                "proxy-only" => {
                    // Only the node that will actually be dialed needs its
                    // hostname pinned; the rest would cost startup time for
                    // nothing.
                    let picked: Vec<flux_core::model::Node> = selected
                        .and_then(|id| ordered.iter().find(|node| node.id == id).cloned())
                        .into_iter()
                        .collect();
                    let resolved = presolve_hosts(&picked, Some(8), Duration::from_secs(2)).await;
                    if !resolved.is_empty() {
                        state.push_log(&app, "info", "出站预解析：已解析当前节点域名");
                    }
                    resolved
                }
                _ => Vec::new(),
            };
            hosts.extend(settings.dns_hosts.iter().cloned());
            hosts
        },
        dns_direct: settings.dns_direct.clone(),
        dns_remote: settings.dns_remote.clone(),
        dns_bootstrap: settings.dns_bootstrap.clone(),
        block_aaaa: settings.block_aaaa,
        fake_ip: settings.fake_ip,
        fake_ip_range: settings.fake_ip_range.clone(),
        fake_ip_filter: settings.fake_ip_filter.clone(),
        route_profile: settings.route_profile().to_string(),
        rule_sets: settings.rule_sets.clone(),
        rule_resolve: settings.rule_resolve.clone(),
        block_ads: settings.block_ads,
        xray: if xray_ids.is_empty() {
            None
        } else {
            Some(XrayUpstream {
                tag: xray::XRAY_TAG.to_string(),
                socks_port,
                node_ids: xray_ids.clone(),
            })
        },
    };

    state.push_log(&app, "info", "正在生成引擎配置…");
    let config_path = state.paths.config_file.clone();
    let runtime_dir = state.paths.runtime_dir.clone();
    let (config, mapping) = tokio::task::spawn_blocking(move || {
        build_engine_config(&ordered, &options)
    })
    .await
    .map_err(|error| format!("生成配置失败: {error}"))?;

    let yaml = serde_yaml::to_string(&config).map_err(|error| format!("序列化配置失败: {error}"))?;
    tokio::fs::write(&config_path, yaml)
        .await
        .map_err(|error| format!("写入配置失败: {error}"))?;
    // mihomo downloads every `rule-provider` into this directory; creating it up
    // front keeps the first refresh from failing on a missing parent.
    let ruleset_dir = runtime_dir.join("rulesets");
    tokio::fs::create_dir_all(&ruleset_dir)
        .await
        .map_err(|error| format!("创建规则集目录失败: {error}"))?;

    state.push_log(
        &app,
        "info",
        format!(
            "引擎配置已写入（{} 个节点，混合端口 {}，控制端口 {}）",
            mapping.len(),
            settings.mixed_port,
            settings.controller_port
        ),
    );

    let mut command = Command::new(&engine_path);
    let is_mihomo = engine_path
        .file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.to_ascii_lowercase().contains("mihomo"))
        .unwrap_or(false);
    if is_mihomo {
        command.arg("-d").arg(&runtime_dir);
    } else {
        command
            .arg("-d")
            .arg(&runtime_dir)
            .arg("-c")
            .arg(&config_path)
            .arg("--compatibility");
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);

    let mut child = command
        .spawn()
        .map_err(|error| format!("启动引擎失败: {error}"))?;
    let pid = child.id();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    {
        let mut engine = state.engine.lock().await;
        engine.child = Some(child);
        engine.status = EngineStatus::Starting;
        engine.names = mapping;
        engine.error = None;
        engine.current = selected;
        engine.mixed_port = settings.mixed_port;
        engine.controller_port = settings.controller_port;
        engine.secret = secret;
        engine.started_at = Some(now_ts());
        engine.engine_path = Some(engine_path.clone());
        engine.engine_name = engine_path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .map(|stem| if is_mihomo { "mihomo" } else { stem }.to_string())
            .or_else(|| Some("mihomo".to_string()));
        engine.version = None;
        engine.pid = pid;
        engine.xray_ports = (socks_port, http_port);
        state
            .engine_pid
            .store(pid.unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(pid) = pid {
        let _ = std::fs::write(state.paths.data_dir.join("engine.pid"), pid.to_string());
    }
    let _ = state.persist_store().await;
    emit_engine(&app).await;

    if let Some(stdout) = stdout {
        spawn_log_reader(app.clone(), stdout);
    }
    if let Some(stderr) = stderr {
        spawn_log_reader(app.clone(), stderr);
    }

    let ready_app = app.clone();
    tauri::async_runtime::spawn(async move {
        wait_until_ready(ready_app).await;
    });
    Ok(())
}

fn ensure_geoip(engine_path: &std::path::Path, runtime: &std::path::Path, app: &AppHandle) {
    let target = runtime.join("Country.mmdb");
    if target.is_file() {
        return;
    }
    let mut candidates = Vec::new();
    if let Some(parent) = engine_path.parent() {
        candidates.push(parent.join("Country.mmdb"));
    }
    candidates.push(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("engine")
            .join("Country.mmdb"),
    );
    for candidate in candidates {
        if candidate.is_file() {
            if std::fs::copy(&candidate, &target).is_ok() {
                let state = app.state::<AppState>();
                state.push_log(app, "info", "已内置 Country.mmdb，跳过在线下载");
            }
            return;
        }
    }
}

fn find_free_port(preferred: u16) -> u16 {
    let preferred = preferred.max(1);
    for offset in 0..=20u16 {
        let port = preferred.saturating_add(offset);
        if port == 0 {
            break;
        }
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
    preferred
}

fn spawn_log_reader<R>(app: AppHandle, reader: R)
where
    R: AsyncRead + Unpin + Send + 'static,
{
    tauri::async_runtime::spawn(async move {
        let mut lines = BufReader::new(reader).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let state = app.state::<AppState>();
            let upper = line.to_ascii_uppercase();
            let level = if upper.contains("ERROR") || upper.contains("FAILED") {
                "error"
            } else if upper.contains("WARN") {
                "warn"
            } else {
                "info"
            };
            state.push_log(&app, level, line);
        }
    });
}

async fn wait_until_ready(app: AppHandle) {
    let state = app.state::<AppState>();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(180);
    loop {
        if tokio::time::Instant::now() > deadline {
            fail_engine(&app, "引擎启动超时（180 秒）").await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(400)).await;

        let (status, controller_port, secret) = {
            let engine = state.engine.lock().await;
            (engine.status, engine.controller_port, engine.secret.clone())
        };
        if status != EngineStatus::Starting {
            return;
        }

        let exited = {
            let mut engine = state.engine.lock().await;
            match engine.child.as_mut() {
                Some(child) => match child.try_wait() {
                    Ok(Some(status)) => Some(format!("引擎进程提前退出: {status}")),
                    Ok(None) => None,
                    Err(error) => Some(format!("无法读取引擎状态: {error}")),
                },
                None => Some("引擎进程丢失".to_string()),
            }
        };
        if let Some(reason) = exited {
            fail_engine(&app, &reason).await;
            return;
        }

        let url = format!("http://127.0.0.1:{controller_port}/version");
        match state
            .http
            .get(&url)
            .bearer_auth(&secret)
            .timeout(Duration::from_secs(2))
            .send()
            .await
        {
            Ok(response) if response.status().is_success() => {
                let version = response
                    .json::<Value>()
                    .await
                    .ok()
                    .and_then(|value| value["version"].as_str().map(|s| s.to_string()));
                let (selected, should_proxy, mixed_port, bypass) = {
                    let mut store = state.store.write().await;
                    let active = {
                        let settings = &store.settings;
                        settings.system_proxy_active() && !settings.tun_enable
                    };
                    if store.settings.system_proxy != active {
                        // Keep the boolean in step with the three-state mode so
                        // the switch on the home page never lies about the OS.
                        store.settings.system_proxy = active;
                    }
                    (
                        store.selected_node,
                        active,
                        store.settings.mixed_port,
                        store.settings.proxy_bypass.clone(),
                    )
                };
                let _ = state.persist_store().await;
                {
                    let mut engine = state.engine.lock().await;
                    engine.status = EngineStatus::Running;
                    engine.version = version;
                    engine.error = None;
                }
                state.push_log(&app, "info", "引擎已就绪");
                emit_engine(&app).await;
                if let Some(id) = selected {
                    if let Err(error) = select_node(&app, id).await {
                        state.push_log(&app, "warn", format!("恢复上次节点失败: {error}"));
                    }
                }
                if should_proxy {
                    let backup = state.paths.data_dir.join("proxy_backup.txt");
                    if let Err(error) = crate::sysproxy::set_system_proxy(
                        true,
                        mixed_port,
                        &backup,
                        &bypass,
                    ) {
                        state.push_log(&app, "warn", format!("恢复系统代理失败: {error}"));
                    }
                }
                return;
            }
            _ => {}
        }
    }
}

fn clear_pid_file(state: &AppState) {
    let _ = std::fs::remove_file(state.paths.data_dir.join("engine.pid"));
}

async fn fail_engine(app: &AppHandle, reason: &str) {
    let state = app.state::<AppState>();
    xray::stop(app).await;
    {
        let mut engine = state.engine.lock().await;
        if let Some(mut child) = engine.child.take() {
            let _ = child.start_kill();
        }
        engine.status = EngineStatus::Error;
        engine.error = Some(reason.to_string());
        engine.names.clear();
        engine.pid = None;
        state
            .engine_pid
            .store(0, std::sync::atomic::Ordering::Relaxed);
    }
    state.push_log(app, "error", format!("引擎启动失败: {reason}"));
    clear_pid_file(state.inner());
    emit_engine(app).await;
}

pub async fn stop_engine(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let child = {
        let mut engine = state.engine.lock().await;
        engine.status = EngineStatus::Stopping;
        engine.child.take()
    };
    if let Some(mut child) = child {
        let _ = child.start_kill();
        let _ = tokio::time::timeout(Duration::from_secs(4), child.wait()).await;
    }
    xray::stop(app).await;
    {
        let mut engine = state.engine.lock().await;
        engine.status = EngineStatus::Stopped;
        engine.names.clear();
        engine.current = None;
        engine.pid = None;
        engine.version = None;
        engine.error = None;
    }
    state
        .engine_pid
        .store(0, std::sync::atomic::Ordering::Relaxed);
    clear_pid_file(state.inner());
    let was_proxy = {
        let mut store = state.store.write().await;
        let was = store.settings.system_proxy;
        store.settings.system_proxy = false;
        was
    };
    if was_proxy {
        let backup = state.paths.data_dir.join("proxy_backup.txt");
        let _ = crate::sysproxy::set_system_proxy(false, 0, &backup, "");
        let _ = state.persist_store().await;
    }
    state.push_log(&app, "info", "引擎已停止");
    emit_engine(&app).await;
    Ok(())
}

pub async fn restart_engine(app: &AppHandle) -> Result<(), String> {
    stop_engine(app).await?;
    tokio::time::sleep(Duration::from_millis(300)).await;
    start_engine(app.clone()).await
}

pub async fn select_node(app: &AppHandle, id: u64) -> Result<(), String> {
    let state = app.state::<AppState>();
    let (name, controller_port, secret, status, xray_ports) = {
        let engine = state.engine.lock().await;
        (
            engine.names.get(&id).cloned(),
            engine.controller_port,
            engine.secret.clone(),
            engine.status,
            engine.xray_ports,
        )
    };
    if status != EngineStatus::Running {
        return Err("引擎尚未运行".to_string());
    }
    let name = name.ok_or_else(|| "该节点未加载到引擎（可能协议不受支持）".to_string())?;
    if name == xray::XRAY_TAG {
        let node = {
            let store = state.store.read().await;
            store.nodes.iter().find(|node| node.id == id).cloned()
        };
        let node = node.ok_or_else(|| "节点不存在".to_string())?;
        if xray_ports.0 == 0 {
            return Err("Xray 端口未初始化，请重启引擎".to_string());
        }
        xray::ensure_node(app, node, xray_ports.0, xray_ports.1).await?;
    }
    let url = format!(
        "http://127.0.0.1:{controller_port}/proxies/{}",
        PROXY_GROUP
    );
    let response = state
        .http
        .put(&url)
        .bearer_auth(&secret)
        .json(&json!({ "name": name }))
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .map_err(|error| format!("请求引擎失败: {error}"))?;
    if !response.status().is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(format!("切换节点失败: {body}"));
    }
    {
        let mut engine = state.engine.lock().await;
        engine.current = Some(id);
    }
    {
        let mut store = state.store.write().await;
        store.selected_node = Some(id);
    }
    let _ = state.persist_store().await;
    emit_engine(app).await;
    Ok(())
}

pub async fn set_mode(app: &AppHandle, mode: &str) -> Result<(), String> {
    let state = app.state::<AppState>();
    let (controller_port, secret, status) = {
        let engine = state.engine.lock().await;
        (engine.controller_port, engine.secret.clone(), engine.status)
    };
    if status == EngineStatus::Running {
        let response = state
            .http
            .patch(format!("http://127.0.0.1:{controller_port}/configs"))
            .bearer_auth(&secret)
            .json(&json!({ "mode": mode }))
            .timeout(Duration::from_secs(6))
            .send()
            .await
            .map_err(|error| format!("切换模式失败: {error}"))?;
        if !response.status().is_success() {
            return Err(format!(
                "切换模式失败: {}",
                response.text().await.unwrap_or_default()
            ));
        }
    }
    {
        let mut store = state.store.write().await;
        store.settings.mode = mode.to_string();
    }
    let _ = state.persist_store().await;
    Ok(())
}

pub async fn proxy_delay(
    app: &AppHandle,
    id: u64,
    test_url: &str,
    timeout_ms: u64,
) -> Result<u32, String> {
    let state = app.state::<AppState>();
    let (name, controller_port, secret, status) = {
        let engine = state.engine.lock().await;
        (
            engine.names.get(&id).cloned(),
            engine.controller_port,
            engine.secret.clone(),
            engine.status,
        )
    };
    if status != EngineStatus::Running {
        return Err("引擎未运行".to_string());
    }
    let name = name.ok_or_else(|| "节点未加载".to_string())?;
    let mut url = url::Url::parse(&format!("http://127.0.0.1:{controller_port}/"))
        .map_err(|error| error.to_string())?;
    {
        let mut segments = url
            .path_segments_mut()
            .map_err(|_| "非法控制器地址".to_string())?;
        segments.push("proxies").push(&name).push("delay");
    }
    let response = state
        .http
        .get(url)
        .query(&[
            ("timeout", timeout_ms.to_string()),
            ("url", test_url.to_string()),
        ])
        .bearer_auth(&secret)
        .timeout(Duration::from_millis(timeout_ms + 3000))
        .send()
        .await
        .map_err(|error| format!("测速请求失败: {error}"))?;
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("测速失败: {}", body.trim()));
    }
    let value: Value = serde_json::from_str(&body).map_err(|error| format!("解析测速结果失败: {error}"))?;
    value["delay"]
        .as_u64()
        .map(|delay| delay as u32)
        .ok_or_else(|| "测速结果缺少 delay".to_string())
}

/// Watches the engine process after startup so a crash is reported instead of
/// leaving the UI claiming it is connected while traffic is already dead.
pub fn spawn_watchdog(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(3)).await;
            let state = app.state::<AppState>();
            let exit = {
                let mut engine = state.engine.lock().await;
                if engine.status != EngineStatus::Running {
                    None
                } else {
                    match engine.child.as_mut() {
                        Some(child) => match child.try_wait() {
                            Ok(Some(status)) => Some(status.to_string()),
                            Ok(None) => None,
                            Err(_) => None,
                        },
                        None => Some("进程丢失".to_string()),
                    }
                }
            };
            let Some(code) = exit else { continue };

            xray::stop(&app).await;
            let was_proxy = {
                let mut store = state.store.write().await;
                let was = store.settings.system_proxy;
                store.settings.system_proxy = false;
                was
            };
            if was_proxy {
                let backup = state.paths.data_dir.join("proxy_backup.txt");
                let _ = crate::sysproxy::set_system_proxy(false, 0, &backup, "");
            }
            {
                let mut engine = state.engine.lock().await;
                engine.child = None;
                engine.status = EngineStatus::Error;
                engine.error = Some(format!("引擎异常退出: {code}"));
                engine.names.clear();
                engine.pid = None;
                engine.version = None;
                state
                    .engine_pid
                    .store(0, std::sync::atomic::Ordering::Relaxed);
            }
            let _ = state.persist_store().await;
            clear_pid_file(state.inner());
            state.push_log(
                &app,
                "error",
                format!("引擎异常退出（{code}），连接已断开，请重新启动引擎"),
            );
            emit_engine(&app).await;
        }
    });
}

pub fn spawn_traffic_loop(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut upload_total = 0u64;
        let mut download_total = 0u64;
        let mut warned = false;
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let state = app.state::<AppState>();
            let (status, controller_port, secret) = {
                let engine = state.engine.lock().await;
                (engine.status, engine.controller_port, engine.secret.clone())
            };
            if status != EngineStatus::Running {
                continue;
            }
            let url = format!("http://127.0.0.1:{controller_port}/connections");
            let Ok(response) = state
                .http
                .get(&url)
                .bearer_auth(&secret)
                .timeout(Duration::from_secs(2))
                .send()
                .await
            else {
                continue;
            };
            if !response.status().is_success() {
                if !warned {
                    warned = true;
                    state.push_log(
                        &app,
                        "warn",
                        format!(
                            "流量统计接口返回 {}，面板网速可能一直显示 0（检查控制端口与 secret）",
                            response.status()
                        ),
                    );
                }
                continue;
            }
            warned = false;
            let Ok(value) = response.json::<Value>().await else {
                continue;
            };
            let up = value["uploadTotal"].as_u64().unwrap_or(upload_total);
            let down = value["downloadTotal"].as_u64().unwrap_or(download_total);
            let connections = value["connections"].as_array().map(|a| a.len()).unwrap_or(0);
            let _ = app.emit(
                "traffic",
                json!({
                    "uploadTotal": up,
                    "downloadTotal": down,
                    "uploadSpeed": up.saturating_sub(upload_total),
                    "downloadSpeed": down.saturating_sub(download_total),
                    "connections": connections,
                }),
            );
            upload_total = up;
            download_total = down;
        }
    });
}


pub async fn list_connections(app: &AppHandle) -> Result<Value, String> {
    let state = app.state::<AppState>();
    let (status, controller_port, secret) = {
        let engine = state.engine.lock().await;
        (engine.status, engine.controller_port, engine.secret.clone())
    };
    if status != EngineStatus::Running {
        return Ok(json!({ "connections": [], "uploadTotal": 0, "downloadTotal": 0 }));
    }
    let url = format!("http://127.0.0.1:{controller_port}/connections");
    let response = state
        .http
        .get(&url)
        .bearer_auth(&secret)
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("控制接口返回 {}", response.status()));
    }
    let value: Value = response.json().await.map_err(|error| error.to_string())?;
    let mut list = Vec::new();
    for item in value["connections"].as_array().cloned().unwrap_or_default() {
        let host = item["metadata"]["host"].as_str().unwrap_or("").to_string();
        let ip = item["metadata"]["destinationIP"].as_str().unwrap_or("").to_string();
        let port = item["metadata"]["destinationPort"].as_str().unwrap_or("").to_string();
        let dest = if ip.is_empty() {
            String::new()
        } else {
            format!("{ip}:{port}")
        };
        list.push(json!({
            "id": item["id"].as_str().unwrap_or(""),
            "host": if host.is_empty() { dest.clone() } else { host },
            "dest": dest,
            "rule": item["rule"].as_str().unwrap_or("--"),
            "chains": item["chains"]
                .as_array()
                .map(|list| list.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(" → "))
                .unwrap_or_default(),
            "upload": item["upload"].as_u64().unwrap_or(0),
            "download": item["download"].as_u64().unwrap_or(0),
            "start": item["start"].as_str().unwrap_or(""),
            "network": item["metadata"]["network"].as_str().unwrap_or(""),
        }));
    }
    Ok(json!({
        "connections": list,
        "uploadTotal": value["uploadTotal"].as_u64().unwrap_or(0),
        "downloadTotal": value["downloadTotal"].as_u64().unwrap_or(0),
    }))
}

pub async fn close_connection(app: &AppHandle, id: Option<String>) -> Result<(), String> {
    let state = app.state::<AppState>();
    let (status, controller_port, secret) = {
        let engine = state.engine.lock().await;
        (engine.status, engine.controller_port, engine.secret.clone())
    };
    if status != EngineStatus::Running {
        return Ok(());
    }
    let url = match id {
        Some(value) if !value.is_empty() => {
            format!("http://127.0.0.1:{controller_port}/connections/{value}")
        }
        _ => format!("http://127.0.0.1:{controller_port}/connections"),
    };
    let response = state
        .http
        .delete(&url)
        .bearer_auth(&secret)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("关闭连接失败 {}", response.status()));
    }
    Ok(())
}

fn classify_unlock(kind: &str, code: u16, body: &str) -> (&'static str, String) {
    if kind == "trace" {
        let loc = body
            .lines()
            .find_map(|line| line.strip_prefix("loc="))
            .unwrap_or("")
            .trim()
            .to_string();
        if loc.is_empty() {
            return ("failed", "无法解析出口地区".to_string());
        }
        if loc == "CN" {
            return ("restricted", format!("出口地区 {loc}"));
        }
        return ("unlocked", format!("出口地区 {loc}"));
    }
    match code {
        200 | 204 | 301 | 302 | 303 => ("unlocked", String::new()),
        403 | 451 => ("restricted", format!("HTTP {code}")),
        _ => ("failed", format!("HTTP {code}")),
    }
}

pub async fn probe_unlock(app: &AppHandle, service: String) -> Result<Value, String> {
    let state = app.state::<AppState>();
    let mixed_port = {
        let engine = state.engine.lock().await;
        engine.mixed_port
    };
    let proxy = reqwest::Proxy::all(format!("http://127.0.0.1:{mixed_port}"))
        .map_err(|error| error.to_string())?;
    let client = reqwest::Client::builder()
        .proxy(proxy)
        .danger_accept_invalid_certs(true)
        .timeout(Duration::from_secs(10))
        .user_agent(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        )
        .build()
        .map_err(|error| error.to_string())?;
    let (url, kind) = match service.as_str() {
        "bilibili_cn" => ("https://www.bilibili.com/", "page"),
        "bilibili_hk" => ("https://www.bilibili.com/", "page"),
        "bahamut" => ("https://ani.gamer.com.tw/", "page"),
        "chatgpt" => ("https://chatgpt.com/cdn-cgi/trace", "trace"),
        "claude" => ("https://claude.ai/cdn-cgi/trace", "trace"),
        "disney" => ("https://www.disneyplus.com/", "page"),
        "gemini" => ("https://gemini.google.com/", "page"),
        "muse" => ("https://www.museasia.com/", "page"),
        "netflix" => ("https://www.netflix.com/title/81280792", "page"),
        "prime" => ("https://www.primevideo.com/", "page"),
        "spotify" => ("https://open.spotify.com/", "page"),
        "tiktok" => ("https://www.tiktok.com/", "page"),
        "youtube" => ("https://www.youtube.com/premium", "page"),
        other => return Err(format!("未知服务：{other}")),
    };
    let started = std::time::Instant::now();
    match client.get(url).send().await {
        Ok(response) => {
            let code = response.status().as_u16();
            let body = response.text().await.unwrap_or_default();
            let (state_text, detail) = classify_unlock(kind, code, &body);
            Ok(json!({
                "service": service,
                "state": state_text,
                "code": code,
                "latency": started.elapsed().as_millis() as u64,
                "detail": detail,
            }))
        }
        Err(error) => Ok(json!({
            "service": service,
            "state": "failed",
            "code": 0,
            "latency": started.elapsed().as_millis() as u64,
            "detail": error.to_string(),
        })),
    }
}

pub async fn engine_info(app: &AppHandle) -> EngineInfo {
    let state = app.state::<AppState>();
    let engine = state.engine.lock().await;
    engine.info()
}

/// Best-effort resolution of proxy server hostnames before the engine starts.
///
/// Only a bounded slice is attempted (the most responsive nodes first, budgeted
/// in wall-clock time) because a subscription can contain thousands of distinct
/// hosts and blocking startup on all of them would cost minutes.
async fn presolve_hosts(
    nodes: &[flux_core::model::Node],
    limit: Option<usize>,
    budget: Duration,
) -> Vec<String> {
    let limit = limit.unwrap_or(200);
    let mut candidates: Vec<&flux_core::model::Node> = nodes
        .iter()
        .filter(|node| node.supported() && !node.server.is_empty())
        .filter(|node| node.server.parse::<std::net::IpAddr>().is_err())
        .collect();
    candidates.sort_by_key(|node| node.latency_ms.unwrap_or(u32::MAX));

    let mut seen: HashSet<&str> = HashSet::new();
    let mut domains: Vec<&str> = Vec::new();
    for node in candidates {
        if domains.len() >= limit {
            break;
        }
        if seen.insert(node.server.as_str()) {
            domains.push(node.server.as_str());
        }
    }

    let started = std::time::Instant::now();
    let mut resolved: Vec<String> = Vec::new();
    for chunk in domains.chunks(32) {
        if started.elapsed() >= budget {
            break;
        }
        let mut tasks = Vec::new();
        for domain in chunk {
            let domain = domain.to_string();
            tasks.push(tokio::spawn(async move {
                let ip = {
                    let lookup = tokio::time::timeout(
                        Duration::from_millis(1200),
                        tokio::net::lookup_host((domain.as_str(), 443u16)),
                    )
                    .await;
                    match lookup {
                        Ok(Ok(mut addrs)) => addrs.next().map(|addr| addr.ip().to_string()),
                        _ => None,
                    }
                };
                ip.map(|ip| (domain, ip))
            }));
        }
        for task in tasks {
            if let Ok(Some((domain, ip))) = task.await {
                resolved.push(format!("{domain} {ip}"));
            }
        }
    }
    resolved
}
