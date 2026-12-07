use crate::state::{now_ts, AppState};
use flux_core::clash::{build_engine_config, EngineOptions, PROXY_GROUP};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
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

pub async fn start_engine(app: AppHandle) -> Result<(), String> {
    {
        let state = app.state::<AppState>();
        let engine = state.engine.lock().await;
        if matches!(engine.status, EngineStatus::Starting | EngineStatus::Running) {
            return Ok(());
        }
    }

    let state = app.state::<AppState>();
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
        max_nodes: settings.max_engine_nodes,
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
        state
            .engine_pid
            .store(pid.unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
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

fn ensure_geoip(engine_path: &std::path::Path, runtime: &std::path::Path, app: &AppHandle) {    let target = runtime.join("Country.mmdb");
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

fn spawn_log_reader<R>(app: AppHandle, reader: R)where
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
                let (selected, system_proxy, mixed_port) = {
                    let store = state.store.read().await;
                    (
                        store.selected_node,
                        store.settings.system_proxy,
                        store.settings.mixed_port,
                    )
                };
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
                if system_proxy {
                    if let Err(error) = crate::sysproxy::set_system_proxy(true, mixed_port) {
                        state.push_log(&app, "warn", format!("恢复系统代理失败: {error}"));
                    }
                }
                return;
            }
            _ => {}
        }
    }
}

async fn fail_engine(app: &AppHandle, reason: &str) {
    let state = app.state::<AppState>();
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
    let was_proxy = {
        let mut store = state.store.write().await;
        let was = store.settings.system_proxy;
        store.settings.system_proxy = false;
        was
    };
    if was_proxy {
        let _ = crate::sysproxy::set_system_proxy(false, 0);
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
        return Err("引擎尚未运行".to_string());
    }
    let name = name.ok_or_else(|| "该节点未加载到引擎（可能协议不受支持）".to_string())?;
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

pub fn spawn_traffic_loop(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut upload_total = 0u64;
        let mut download_total = 0u64;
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
                continue;
            }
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

pub async fn engine_info(app: &AppHandle) -> EngineInfo {
    let state = app.state::<AppState>();
    let engine = state.engine.lock().await;
    engine.info()
}
