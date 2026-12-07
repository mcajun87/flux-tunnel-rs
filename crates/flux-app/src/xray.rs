//! Xray sidecar management.
//!
//! mihomo stays the front engine that owns the mixed port, the rules and the
//! traffic counters. When a node is assigned to Xray (per-protocol "core type"
//! setting, or automatically when mihomo cannot build the proxy), this module
//! runs `xray.exe` with a single socks inbound and mihomo dials it as a local
//! socks5 proxy. Switching nodes only restarts the small sidecar, so the mixed
//! port and the system proxy never drop.

use crate::state::AppState;
use flux_core::model::Node;
use serde_json::Value;
use std::path::PathBuf;
use std::process::Stdio;
use tauri::{AppHandle, Manager};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::{Child, Command};

pub const XRAY_TAG: &str = "XRAY-FALLBACK";

/// Sidecar state kept next to the main engine handle.
#[derive(Default)]
pub struct XrayRuntime {
    pub child: Option<Child>,
    pub node_id: Option<u64>,
    pub socks_port: u16,
    pub http_port: u16,
}

/// Locate `xray.exe`: explicit setting, next to the engine binary, next to this
/// executable, then the two common install locations.
pub fn resolve_binary(app: &AppHandle) -> Option<PathBuf> {
    let state = app.state::<AppState>();
    let (configured, engine_path) = {
        let store = match state.store.try_read() {
            Ok(store) => store,
            Err(_) => return None,
        };
        (
            store.settings.xray_path.trim().to_string(),
            store.settings.engine_path.trim().to_string(),
        )
    };
    let mut candidates: Vec<PathBuf> = Vec::new();
    if !configured.is_empty() {
        candidates.push(PathBuf::from(&configured));
    }
    if !engine_path.is_empty() {
        if let Some(parent) = PathBuf::from(&engine_path).parent() {
            candidates.push(parent.join("xray.exe"));
        }
    }
    if let Some(resource_dir) = state.paths.resource_dir.clone() {
        candidates.push(resource_dir.join("engine").join("xray.exe"));
    }
    candidates.push(state.paths.exe_dir.join("xray.exe"));
    candidates.push(
        state
            .paths
            .exe_dir
            .join("resources")
            .join("engine")
            .join("xray.exe"),
    );
    candidates.into_iter().find(|path| path.is_file())
}

fn spawn_log_reader<R>(app: AppHandle, reader: R)
where
    R: AsyncRead + Unpin + Send + 'static,
{
    tauri::async_runtime::spawn(async move {
        let mut lines = BufReader::new(reader).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let state = app.state::<AppState>();
            let level = if line.contains("ERROR") || line.contains("Failed") {
                "error"
            } else if line.contains("WARNING") || line.contains("warning") {
                "warn"
            } else {
                "info"
            };
            state.push_log(&app, level, format!("[xray] {line}"));
        }
    });
}

fn port_is_open(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        std::time::Duration::from_millis(400),
    )
    .is_ok()
}

/// Stop the sidecar and forget which node it served.
pub async fn stop(app: &AppHandle) {
    let state = app.state::<AppState>();
    let mut engine = state.engine.lock().await;
    if let Some(mut child) = engine.xray.child.take() {
        let _ = child.start_kill();
        let _ = tokio::time::timeout(std::time::Duration::from_secs(3), child.wait()).await;
    }
    engine.xray.node_id = None;
    engine.xray.socks_port = 0;
    engine.xray.http_port = 0;
    state
        .xray_pid
        .store(0, std::sync::atomic::Ordering::Relaxed);
}

async fn spawn_sidecar(
    app: &AppHandle,
    binary: &PathBuf,
    config_path: &PathBuf,
    socks_port: u16,
) -> Result<Child, String> {
    let Ok(config) = tokio::fs::read_to_string(config_path).await else {
        return Err("Xray 配置写入失败".to_string());
    };
    if let Ok(value) = serde_json::from_str::<Value>(&config) {
        if value.get("inbounds").is_none() {
            return Err("Xray 配置缺少入站".to_string());
        }
    }
    let mut command = Command::new(binary);
    command
        .arg("run")
        .arg("-c")
        .arg(config_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("启动 Xray 失败: {error}"))?;
    if let Some(stdout) = child.stdout.take() {
        spawn_log_reader(app.clone(), stdout);
    }
    if let Some(stderr) = child.stderr.take() {
        spawn_log_reader(app.clone(), stderr);
    }
    for _ in 0..40 {
        if port_is_open(socks_port) {
            return Ok(child);
        }
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!("Xray 启动后立即退出: {status}"));
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
    let _ = child.start_kill();
    Err("Xray 启动超时（6 秒内端口未监听）".to_string())
}

/// Point the sidecar at `node`. Returns once its socks port accepts connections.
pub async fn ensure_node(app: &AppHandle, node: Node, socks_port: u16, http_port: u16) -> Result<(), String> {
    let state = app.state::<AppState>();
    {
        let engine = state.engine.lock().await;
        if engine.xray.node_id == Some(node.id)
            && engine.xray.socks_port == socks_port
            && port_is_open(socks_port)
        {
            return Ok(());
        }
    }
    let binary = resolve_binary(app).ok_or_else(|| {
        "未找到 xray.exe，请把它放到内核目录，或在设置里填写 Xray 路径".to_string()
    })?;
    let config = flux_core::build_single_config(&node, socks_port, http_port)?;
    let config_path = state.paths.runtime_dir.join("xray.json");
    let body = serde_json::to_string_pretty(&config).map_err(|error| error.to_string())?;
    tokio::fs::write(&config_path, body)
        .await
        .map_err(|error| format!("写入 Xray 配置失败: {error}"))?;

    // The old process must release the socks port before the new one binds it.
    {
        let state = app.state::<AppState>();
        let mut engine = state.engine.lock().await;
        if let Some(mut child) = engine.xray.child.take() {
            let _ = child.start_kill();
            let _ = tokio::time::timeout(std::time::Duration::from_secs(3), child.wait()).await;
        }
        engine.xray.node_id = None;
    }

    let child = spawn_sidecar(app, &binary, &config_path, socks_port).await?;
    let pid = child.id().unwrap_or(0);
    {
        let mut engine = state.engine.lock().await;
        engine.xray.child = Some(child);
        engine.xray.node_id = Some(node.id);
        engine.xray.socks_port = socks_port;
        engine.xray.http_port = http_port;
    }
    state
        .xray_pid
        .store(pid, std::sync::atomic::Ordering::Relaxed);
    state.push_log(
        app,
        "info",
        format!(
            "Xray 已就绪：{}（{}:{}，本地 socks {}）",
            node.name, node.server, node.port, socks_port
        ),
    );
    Ok(())
}

/// Run a batch of nodes through one throwaway Xray process and measure each
/// node separately. Xray has no per-proxy latency API like mihomo, so every
/// node gets its own http inbound inside the temporary config.
pub async fn test_batch(
    app: &AppHandle,
    nodes: Vec<Node>,
    test_url: &str,
    timeout_ms: u64,
    concurrency: usize,
) -> Vec<(u64, Result<u32, String>)> {
    let state = app.state::<AppState>();
    let base_port = {
        let engine = state.engine.lock().await;
        engine.mixed_port.saturating_add(120)
    };
    let binary = match resolve_binary(app) {
        Some(binary) => binary,
        None => {
            return nodes
                .into_iter()
                .map(|node| (node.id, Err("未找到 xray.exe".to_string())))
                .collect()
        }
    };
    let entries: Vec<(u64, Node)> = nodes.into_iter().map(|node| (node.id, node)).collect();
    let (config, ports) = match flux_core::build_test_config(&entries, base_port) {
        Ok(value) => value,
        Err(error) => {
            return entries
                .into_iter()
                .map(|(id, _)| (id, Err(error.clone())))
                .collect()
        }
    };
    let config_path = state.paths.runtime_dir.join("xray-test.json");
    let body = match serde_json::to_string(&config) {
        Ok(body) => body,
        Err(error) => {
            return entries
                .into_iter()
                .map(|(id, _)| (id, Err(error.to_string())))
                .collect()
        }
    };
    if let Err(error) = tokio::fs::write(&config_path, body).await {
        return entries
            .into_iter()
            .map(|(id, _)| (id, Err(format!("写入测速配置失败: {error}"))))
            .collect();
    }
    let mut command = Command::new(&binary);
    command
        .arg("run")
        .arg("-c")
        .arg(&config_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        command.creation_flags(0x0800_0000);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return entries
                .into_iter()
                .map(|(id, _)| (id, Err(format!("启动 Xray 失败: {error}"))))
                .collect()
        }
    };
    for _ in 0..40 {
        if port_is_open(base_port) {
            break;
        }
        if let Ok(Some(status)) = child.try_wait() {
            return entries
                .into_iter()
                .map(|(id, _)| (id, Err(format!("Xray 测速进程退出: {status}"))))
                .collect();
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }

    let semaphore = std::sync::Arc::new(tokio::sync::Semaphore::new(concurrency.max(1)));
    let mut handles = Vec::new();
    for (id, port) in ports {
        let semaphore = semaphore.clone();
        let test_url = test_url.to_string();
        let app = app.clone();
        handles.push(tauri::async_runtime::spawn(async move {
            if app
                .state::<AppState>()
                .cancel_tests
                .load(std::sync::atomic::Ordering::SeqCst)
            {
                return (id, Err("已取消".to_string()));
            }
            let Ok(_permit) = semaphore.acquire().await else {
                return (id, Err("已取消".to_string()));
            };
            let proxy = match reqwest::Proxy::all(format!("http://127.0.0.1:{port}")) {
                Ok(proxy) => proxy,
                Err(error) => return (id, Err(error.to_string())),
            };
            let client = match reqwest::Client::builder()
                .user_agent("FluxTunnel/0.1")
                .proxy(proxy)
                .timeout(std::time::Duration::from_millis(timeout_ms))
                .build()
            {
                Ok(client) => client,
                Err(error) => return (id, Err(error.to_string())),
            };
            let started = std::time::Instant::now();
            match client.get(&test_url).send().await {
                Ok(response) if response.status().is_success() || response.status().as_u16() == 204 => {
                    (id, Ok(started.elapsed().as_millis() as u32))
                }
                Ok(response) => (
                    id,
                    Err(format!("HTTP {}", response.status())),
                ),
                Err(error) => (id, Err(format!("{error}"))),
            }
        }));
    }
    let mut results = Vec::new();
    for handle in handles {
        if let Ok(result) = handle.await {
            results.push(result);
        }
    }
    let _ = child.start_kill();
    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), child.wait()).await;
    results
}
