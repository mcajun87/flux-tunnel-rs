use crate::engine::{self, EngineInfo};
use crate::state::{AppState, LogLine, StoreStats};
use crate::subscription::{self, RefreshReport};
use flux_core::{build_engine_config, CoreKind, EngineOptions, Node, Settings, Subscription};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Semaphore;

#[derive(Debug, Clone, Serialize)]
pub struct StateDto {
    pub version: String,
    pub engine: EngineInfo,
    pub settings: Settings,
    pub subscriptions: Vec<Subscription>,
    pub selected_node: Option<u64>,
    pub stats: StoreStats,
    pub logs: Vec<LogLine>,
    pub data_dir: String,
    pub boot_ts: i64,
    pub last_update_check: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct NodeDto {
    pub id: u64,
    pub name: String,
    pub protocol: String,
    pub server: String,
    pub port: u16,
    pub latency_ms: Option<u32>,
    pub speed_bps: Option<u64>,
    pub favorite: bool,
    pub country: Option<String>,
    pub subscription_id: String,
    pub supported: bool,
    pub tag: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NodePage {
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
    pub items: Vec<NodeDto>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct NodeQuery {
    pub search: String,
    pub protocol: String,
    pub subscription: String,
    pub status: String,
    pub sort: String,
    pub favorites_only: bool,
    pub offset: usize,
    pub limit: usize,
}

impl NodeQuery {
    fn normalized_limit(&self) -> usize {
        self.limit.clamp(1, 500)
    }
}

fn node_dto(node: &Node) -> NodeDto {
    NodeDto {
        id: node.id,
        name: node.name.clone(),
        protocol: node.protocol.as_str().to_string(),
        server: node.server.clone(),
        port: node.port,
        latency_ms: node.latency_ms,
        speed_bps: node.speed_bps.filter(|bps| *bps >= SPEED_MIN_BYTES / 6),
        favorite: node.favorite,
        country: node.country.clone(),
        subscription_id: node.subscription_id.clone(),
        supported: node.supported(),
        tag: node.tag.clone(),
    }
}

fn matches(node: &Node, query: &NodeQuery, needle: &str, tested: &HashSet<u64>) -> bool {
    if !query.protocol.is_empty() && node.protocol.as_str() != query.protocol {
        return false;
    }
    if !query.subscription.is_empty() && node.subscription_id != query.subscription {
        return false;
    }
    if query.favorites_only && !node.favorite {
        return false;
    }
    // A failed test stores `latency_ms = None`, so "dead" cannot be recognised
    // from the latency alone: `tested_ids` is what separates a dead node from
    // a node that was never measured.
    let was_tested = tested.contains(&node.id);
    match query.status.as_str() {
        "alive" => {
            if node.latency_ms.unwrap_or(0) == 0 {
                return false;
            }
        }
        "dead" => {
            if node.latency_ms.is_some() || !was_tested {
                return false;
            }
        }
        "untested" => {
            if node.latency_ms.is_some() || was_tested {
                return false;
            }
        }
        "supported" => {
            if !node.supported() {
                return false;
            }
        }
        _ => {}
    }
    if needle.is_empty() {
        return true;
    }
    node.name.to_lowercase().contains(needle)
        || node.server.to_lowercase().contains(needle)
        || node
            .country
            .as_deref()
            .map(|country| country.to_lowercase().contains(needle))
            .unwrap_or(false)
}

#[tauri::command]
pub async fn get_state(app: AppHandle, state: State<'_, AppState>) -> Result<StateDto, String> {
    let engine_info = engine::engine_info(&app).await;
    let (settings, subscriptions, selected_node, stats, data_dir, last_update_check) = {
        let store = state.store.read().await;
        (
            store.settings.clone(),
            store.subscriptions.clone(),
            store.selected_node,
            store.stats(),
            state.paths.data_dir.display().to_string(),
            store.last_update_check,
        )
    };
    Ok(StateDto {
        version: env!("CARGO_PKG_VERSION").to_string(),
        engine: engine_info,
        settings,
        subscriptions,
        selected_node,
        stats,
        logs: state.recent_logs(200),
        data_dir,
        boot_ts: state.boot_ts,
        last_update_check: last_update_check,
    })
}

#[tauri::command]
pub async fn query_nodes(
    state: State<'_, AppState>,
    query: NodeQuery,
) -> Result<NodePage, String> {
    let store = state.store.read().await;
    let needle = query.search.trim().to_lowercase();
    let limit = query.normalized_limit();
    let mut filtered: Vec<&Node> = store
        .nodes
        .iter()
        .filter(|node| matches(node, &query, &needle, &store.tested_ids))
        .collect();
    match query.sort.as_str() {
        "name" => filtered.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then(a.id.cmp(&b.id))
        }),
        "latency" => filtered.sort_by(|a, b| match (a.latency_ms, b.latency_ms) {
            (Some(x), Some(y)) => {
                let x = if x == 0 { u32::MAX } else { x };
                let y = if y == 0 { u32::MAX } else { y };
                x.cmp(&y)
            }
            (Some(x), None) => {
                if x == 0 {
                    Ordering::Greater
                } else {
                    Ordering::Less
                }
            }
            (None, Some(y)) => {
                if y == 0 {
                    Ordering::Less
                } else {
                    Ordering::Greater
                }
            }
            (None, None) => Ordering::Equal,
        }),
        "country" => filtered.sort_by(|a, b| {
            a.country
                .as_deref()
                .unwrap_or("ZZ")
                .cmp(b.country.as_deref().unwrap_or("ZZ"))
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        }),
        _ => {}
    }
    let total = filtered.len();
    let offset = query.offset.min(total);
    let items = filtered
        .iter()
        .skip(offset)
        .take(limit)
        .map(|node| node_dto(node))
        .collect();
    Ok(NodePage {
        total,
        offset,
        limit,
        items,
    })
}

#[tauri::command]
pub async fn node_ids(state: State<'_, AppState>, query: NodeQuery) -> Result<Vec<u64>, String> {
    let store = state.store.read().await;
    let needle = query.search.trim().to_lowercase();
    // limit == 0 means "no cap": the UI uses it to run a full sweep over every
    // node in the store (v2rayN-style), so do not truncate that request.
    let limit = if query.limit == 0 {
        usize::MAX
    } else {
        query.limit.min(5000)
    };
    Ok(store
        .nodes
        .iter()
        .filter(|node| matches(node, &query, &needle, &store.tested_ids))
        .take(limit)
        .map(|node| node.id)
        .collect())
}

#[tauri::command]
pub async fn get_node_detail(
    state: State<'_, AppState>,
    id: u64,
) -> Result<Value, String> {
    let store = state.store.read().await;
    let node = store
        .nodes
        .iter()
        .find(|node| node.id == id)
        .ok_or_else(|| "节点不存在".to_string())?;
    Ok(json!({
        "node": node_dto(node),
        "raw": node.raw.clone(),
        "clash": node.clash.clone(),
    }))
}

/// Asks the configured endpoint, through the running mixed port, which IP the
/// node actually exits from - the same idea as v2rayN's "current connection
/// info". The node's server address is not the exit address in general.
#[tauri::command]
pub async fn fetch_exit_info(app: AppHandle, state: State<'_, AppState>) -> Result<Value, String> {
    let info = engine::engine_info(&app).await;
    if info.status != engine::EngineStatus::Running {
        return Err("请先连接引擎".to_string());
    }
    let (url, port) = {
        let store = state.store.read().await;
        (
            store.settings.current_info_url.trim().to_string(),
            store.settings.mixed_port,
        )
    };
    if url.is_empty() {
        return Err("未配置当前连接信息测试网址".to_string());
    }
    let proxy = reqwest::Proxy::all(format!("http://127.0.0.1:{port}"))
        .map_err(|error| format!("代理配置无效: {error}"))?;
    let client = reqwest::Client::builder()
        .user_agent("FluxTunnel/0.1")
        .proxy(proxy)
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|error| error.to_string())?;
    let started = std::time::Instant::now();
    let response = client
        .get(&url)
        .send()
        .await
        .map_err(|error| format!("出口信息请求失败: {error}"))?;
    if !response.status().is_success() {
        return Err(format!("出口信息接口返回 HTTP {}", response.status()));
    }
    let body = response.text().await.map_err(|error| error.to_string())?;
    let (ip, loc) = flux_core::util::parse_exit_info(&body)
        .ok_or_else(|| "响应里没有找到 IP 字段".to_string())?;
    let elapsed_ms = started.elapsed().as_millis() as u64;
    state.push_log(
        &app,
        "info",
        format!(
            "当前出口 IP：{}{}（{} ms，经节点出口，来源 {}）",
            ip,
            loc.as_deref().map(|loc| format!(" · {loc}")).unwrap_or_default(),
            elapsed_ms,
            url
        ),
    );
    Ok(json!({
        "ip": ip,
        "loc": loc,
        "url": url,
        "elapsed_ms": elapsed_ms,
    }))
}

#[tauri::command]
pub async fn select_node(app: AppHandle, state: State<'_, AppState>, id: u64) -> Result<(), String> {    let supported = {
        let store = state.store.read().await;
        store
            .nodes
            .iter()
            .find(|node| node.id == id)
            .map(|node| node.supported())
            .ok_or_else(|| "节点不存在".to_string())?
    };
    if !supported {
        return Err("该节点协议暂不受 Rust 引擎支持（SSR / HTTP 代理）".to_string());
    }
    engine::select_node(&app, id).await?;
    let _ = app.emit("selected", json!({ "id": id }));
    Ok(())
}

#[tauri::command]
pub async fn set_favorite(
    app: AppHandle,
    state: State<'_, AppState>,
    id: u64,
    favorite: bool,
) -> Result<(), String> {
    {
        let mut store = state.store.write().await;
        if favorite {
            store.favorite_ids.insert(id);
        } else {
            store.favorite_ids.remove(&id);
        }
        if let Some(node) = store.nodes.iter_mut().find(|node| node.id == id) {
            node.favorite = favorite;
        }
    }
    state.persist_store().await.map_err(|error| error.to_string())?;
    let _ = app.emit("favorite", json!({ "id": id, "favorite": favorite }));
    Ok(())
}

#[tauri::command]
pub async fn delete_nodes(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<u64>,
) -> Result<usize, String> {
    if ids.is_empty() {
        return Ok(0);
    }
    let removed = {
        let mut store = state.store.write().await;
        let before = store.nodes.len();
        store.nodes.retain(|node| !ids.contains(&node.id));
        for id in &ids {
            store.favorite_ids.remove(id);
            store.tested_ids.remove(id);
        }
        before - store.nodes.len()
    };
    state.persist_store().await.map_err(|error| error.to_string())?;
    let _ = app.emit("nodes-changed", json!({ "removed": removed }));
    Ok(removed)
}

/// Drop every node that was tested and cannot be dialed, honouring the filters
/// the list is currently showing. The active node is never removed; a dead
/// selection would leave the engine pointing at nothing.
#[tauri::command]
pub async fn delete_dead_nodes(
    app: AppHandle,
    state: State<'_, AppState>,
    query: NodeQuery,
) -> Result<usize, String> {
    let removed = {
        let mut store = state.store.write().await;
        let needle = query.search.trim().to_lowercase();
        let selected = store.selected_node;
        let tested = store.tested_ids.clone();
        let mut dead: Vec<u64> = Vec::new();
        for node in &store.nodes {
            if Some(node.id) == selected {
                continue;
            }
            if node.latency_ms.is_some() || !tested.contains(&node.id) {
                continue;
            }
            if !matches(node, &query, &needle, &tested) {
                continue;
            }
            dead.push(node.id);
        }
        let before = store.nodes.len();
        store.nodes.retain(|node| !dead.contains(&node.id));
        for id in &dead {
            store.favorite_ids.remove(id);
            store.tested_ids.remove(id);
        }
        before - store.nodes.len()
    };
    if removed > 0 {
        state.persist().await.map_err(|error| error.to_string())?;
        let _ = app.emit("nodes-changed", json!({ "removed": removed }));
    }
    Ok(removed)
}

#[tauri::command]
pub async fn pin_nodes(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<u64>,
) -> Result<(), String> {
    if ids.is_empty() {
        return Ok(());
    }
    {
        let mut store = state.store.write().await;
        let mut pinned = Vec::new();
        let mut rest = Vec::new();
        for node in std::mem::take(&mut store.nodes) {
            if ids.contains(&node.id) {
                pinned.push(node);
            } else {
                rest.push(node);
            }
        }
        pinned.extend(rest);
        store.nodes = pinned;
    }
    state.persist_store().await.map_err(|error| error.to_string())?;
    let _ = app.emit("nodes-changed", json!({}));
    Ok(())
}

#[tauri::command]
pub async fn node_share_links(
    state: State<'_, AppState>,
    ids: Vec<u64>,
) -> Result<Vec<String>, String> {
    let store = state.store.read().await;
    Ok(store
        .nodes
        .iter()
        .filter(|node| ids.contains(&node.id))
        .map(|node| node.raw.clone())
        .filter(|raw| !raw.is_empty())
        .collect())
}

/// Raw TCP round-trip to the server port: no engine, no proxy, no URL. This is
/// what v2rayN calls the plain "延迟" pass and it works while disconnected.
async fn tcp_probe(server: &str, port: u16, timeout_ms: u64) -> Result<u32, String> {
    let addr = format!("{server}:{port}");
    let started = std::time::Instant::now();
    let limit = std::time::Duration::from_millis(timeout_ms);
    match tokio::time::timeout(limit, tokio::net::TcpStream::connect(&addr)).await {
        Ok(Ok(stream)) => {
            drop(stream);
            Ok(started.elapsed().as_millis().min(u32::MAX as u128) as u32)
        }
        Ok(Err(error)) => Err(error.to_string()),
        Err(_) => Err("timeout".to_string()),
    }
}

#[tauri::command]
pub async fn tcp_latency(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<u64>,
) -> Result<usize, String> {
    let mut seen = HashSet::new();
    let ids: Vec<u64> = ids
        .into_iter()
        .filter(|id| seen.insert(*id))
        .take(MAX_TEST_BATCH)
        .collect();
    if ids.is_empty() {
        return Err("没有可测速的节点".to_string());
    }
    if state.testing.swap(true, AtomicOrdering::SeqCst) {
        return Err("已有测试任务正在运行".to_string());
    }
    state.cancel_tests.store(false, AtomicOrdering::SeqCst);
    let (targets, concurrency, timeout_ms) = {
        let store = state.store.read().await;
        let mut list = Vec::new();
        for node in &store.nodes {
            if ids.contains(&node.id) {
                list.push((node.id, node.server.clone(), node.port));
            }
        }
        (
            list,
            store.settings.test_concurrency.clamp(1, 64),
            store.settings.test_timeout_ms.clamp(1000, 20000) as u64,
        )
    };
    let total = targets.len();
    let _ = app.emit("test-start", json!({ "total": total, "mode": "tcp" }));
    state.push_log(
        &app,
        "info",
        format!("开始 TCP 延迟测试：{total} 个节点，并发 {concurrency}"),
    );
    tauri::async_runtime::spawn(async move {
        let semaphore = Arc::new(Semaphore::new(concurrency));
        let ok_count = Arc::new(AtomicUsize::new(0));
        let fail_count = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for (id, server, port) in targets {
            if app
                .state::<AppState>()
                .cancel_tests
                .load(AtomicOrdering::SeqCst)
            {
                break;
            }
            let app = app.clone();
            let semaphore = semaphore.clone();
            let ok_count = ok_count.clone();
            let fail_count = fail_count.clone();
            handles.push(tauri::async_runtime::spawn(async move {
                let _permit = semaphore.acquire().await.ok();
                let result = tcp_probe(&server, port, timeout_ms).await;
                record_delay(&app, id, result, &ok_count, &fail_count).await;
            }));
        }
        for handle in handles {
            let _ = handle.await;
        }
        let state = app.state::<AppState>();
        state.testing.store(false, AtomicOrdering::SeqCst);
        let ok = ok_count.load(AtomicOrdering::SeqCst);
        let failed = fail_count.load(AtomicOrdering::SeqCst);
        let _ = state.persist().await;
        state.push_log(
            &app,
            "info",
            format!("TCP 延迟测试完成：成功 {ok} 个，失败 {failed} 个"),
        );
        let _ = app.emit(
            "test-done",
            json!({ "count": total, "ok": ok, "failed": failed, "mode": "tcp" }),
        );
    });
    Ok(total)
}

#[tauri::command]
pub async fn test_delays(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<u64>,
    url: Option<String>,
    mode: Option<String>,
) -> Result<usize, String> {
    let info = engine::engine_info(&app).await;
    if info.status != engine::EngineStatus::Running {
        return Err("请先启动引擎再测速".to_string());
    }
    let measure_speed = mode.as_deref() == Some("speed");
    let mut seen = HashSet::new();
    let requested = ids.len();
    let ids: Vec<u64> = ids
        .into_iter()
        .filter(|id| seen.insert(*id))
        .take(MAX_TEST_BATCH)
        .collect();
    if ids.is_empty() {
        return Err("没有可测速的节点".to_string());
    }
    if state.testing.swap(true, AtomicOrdering::SeqCst) {
        return Err("已有测速任务正在运行".to_string());
    }
    state.cancel_tests.store(false, AtomicOrdering::SeqCst);
    if let Ok(mut batch) = state.last_test_batch.lock() {
        batch.clear();
        batch.extend(ids.iter().copied());
    }
    if requested > ids.len() {
        state.push_log(
            &app,
            "warn",
            format!(
                "本次请求 {requested} 个节点，超过单批上限，只测前 {} 个",
                ids.len()
            ),
        );
    }

    let (test_url, timeout_ms, concurrency) = {
        let store = state.store.read().await;
        (
            url.unwrap_or_else(|| store.settings.test_url.clone()),
            store.settings.test_timeout_ms.clamp(1000, 20000),
            store.settings.test_concurrency.clamp(1, 64),
        )
    };
    let (speed_url, mixed_port) = {
        let store = state.store.read().await;
        (store.settings.speed_test_url.clone(), store.settings.mixed_port)
    };
    let total = ids.len();
    let mapped = {
        let engine = state.engine.lock().await;
        ids.iter()
            .filter(|id| engine.names.contains_key(id))
            .count()
    };
    state.push_log(
        &app,
        "info",
        format!(
            "测速节点映射：{mapped}/{total} 个已加载到引擎（引擎共 {} 个）",
            engine::engine_info(&app).await.node_count
        ),
    );
    let _ = app.emit("test-start", json!({ "total": total, "mode": if measure_speed { "speed" } else { "latency" } }));
    state.push_log(
        &app,
        "info",
        format!(
            "开始{}：{total} 个节点，并发 {concurrency}，测速地址 {test_url}",
            if measure_speed { "延迟+速度测试" } else { "测速" }
        ),
    );

    // Split by core: mihomo answers `/proxies/<name>/delay`, Xray nodes cannot
    // (they are not proxies in mihomo's config at all) and run through a
    // throwaway Xray process instead.
    let (mihomo_ids, xray_nodes) = {
        let store = state.store.read().await;
        let mut mihomo = Vec::new();
        let mut xray = Vec::new();
        for id in &ids {
            let Some(node) = store.nodes.iter().find(|node| node.id == *id) else {
                continue;
            };
            let mihomo_capable = node.clash.is_some() && node.protocol.engine_supported();
            let xray_capable = store.settings.xray_enabled
                && node.clash.is_some()
                && flux_core::xray_protocol::supported(node.protocol.as_str());
            let core = if xray_capable {
                store.settings.core_for(node.protocol.as_str(), mihomo_capable)
            } else {
                CoreKind::Mihomo
            };
            match core {
                CoreKind::Xray => xray.push(node.clone()),
                CoreKind::Mihomo => mihomo.push(*id),
            }
        }
        (mihomo, xray)
    };
    if !xray_nodes.is_empty() {
        state.push_log(
            &app,
            "info",
            format!("其中 {} 个节点由 Xray 内核测速", xray_nodes.len()),
        );
    }

    let semaphore = Arc::new(Semaphore::new(concurrency));
    let ok_count = Arc::new(AtomicUsize::new(0));
    let fail_count = Arc::new(AtomicUsize::new(0));

    tauri::async_runtime::spawn(async move {
        let mut handles = Vec::new();
        for id in mihomo_ids {
            if app
                .state::<AppState>()
                .cancel_tests
                .load(AtomicOrdering::SeqCst)
            {
                break;
            }
            let app = app.clone();
            let semaphore = semaphore.clone();
            let test_url = test_url.clone();
            let ok_count = ok_count.clone();
            let fail_count = fail_count.clone();
            handles.push(tauri::async_runtime::spawn(async move {
                let Ok(_permit) = semaphore.acquire().await else {
                    return;
                };
                if app
                    .state::<AppState>()
                    .cancel_tests
                    .load(AtomicOrdering::SeqCst)
                {
                    return;
                }
                let result = engine::proxy_delay(&app, id, &test_url, timeout_ms).await;
                record_delay(&app, id, result, &ok_count, &fail_count).await;
            }));
        }
        for handle in handles {
            let _ = handle.await;
        }

        if !xray_nodes.is_empty() {
            let results =
                crate::xray::test_batch(&app, xray_nodes, &test_url, timeout_ms, concurrency).await;
            for (id, result) in results {
                record_delay(&app, id, result, &ok_count, &fail_count).await;
            }
        }

        if measure_speed {
            // Throughput can only be measured with real traffic on the node, so
            // this runs after the latency pass and only over the nodes that
            // answered, ordered by latency, capped to keep the disruption short.
            let candidates = collect_speed_candidates(&app, SPEED_BATCH, mixed_port).await;
            if !candidates.is_empty() {
                app.state::<AppState>().push_log(
                    &app,
                    "info",
                    format!("对延迟最优的 {} 个节点做下载测速", candidates.len()),
                );
                speed_probe(&app, candidates, mixed_port, &speed_url).await;
            }
        }

        let state = app.state::<AppState>();
        state.testing.store(false, AtomicOrdering::SeqCst);
        let ok = ok_count.load(AtomicOrdering::SeqCst);
        let failed = fail_count.load(AtomicOrdering::SeqCst);
        let _ = state.persist().await;
        state.push_log(
            &app,
            "info",
            format!("测速完成：成功 {ok} 个，失败 {failed} 个"),
        );
        let _ = app.emit(
            "test-done",
            json!({ "count": total, "ok": ok, "failed": failed }),
        );
    });

    Ok(total)
}

/// Store one node's latency and notify the UI, shared by both test paths.
async fn record_delay(
    app: &AppHandle,
    id: u64,
    result: Result<u32, String>,
    ok_count: &Arc<AtomicUsize>,
    fail_count: &Arc<AtomicUsize>,
) {
    match &result {
        Ok(_) => {
            ok_count.fetch_add(1, AtomicOrdering::SeqCst);
        }
        Err(error) => {
            let failed = fail_count.fetch_add(1, AtomicOrdering::SeqCst);
            if failed < 3 {
                let state = app.state::<AppState>();
                state.push_log(app, "warn", format!("测速失败节点 {id}: {error}"));
            }
        }
    }
    let latency = result.as_ref().ok().copied();
    {
        let state = app.state::<AppState>();
        let mut store = state.store.write().await;
        if let Some(node) = store.nodes.iter_mut().find(|node| node.id == id) {
            node.latency_ms = latency;
        }
        store.tested_ids.insert(id);
    }
    let _ = app.emit(
        "delay",
        json!({
            "id": id,
            "latency": result.as_ref().ok(),
            "ok": result.is_ok(),
            "error": result.err(),
        }),
    );
}

/// How many nodes get a real download test after the latency pass.
const SPEED_BATCH: usize = 8;

/// Upper bound for one latency sweep. Deliberately far above the old 2000 so a
/// v2rayN-style "test everything" sweep covers the whole subscription set; the
/// semaphore (<= 64 concurrent) still keeps the engine from being flooded.
const MAX_TEST_BATCH: usize = 50_000;

/// Below this many bytes in the measurement window the "download" is an error
/// page or a stalled handshake, not throughput, so no speed is recorded.
const SPEED_MIN_BYTES: u64 = 16 * 1024;

/// Latency-pass survivors that can actually be dialed through the mihomo
/// listener, ordered by latency. Xray-backed nodes are skipped: switching the
/// mixed port does not re-route that sidecar, so a download through it would
/// measure the wrong exit.
async fn collect_speed_candidates(
    app: &AppHandle,
    limit: usize,
    _mixed_port: u16,
) -> Vec<(u64, String)> {
    let state = app.state::<AppState>();
    let engine = state.engine.lock().await;
    let store = state.store.read().await;
    let mut candidates: Vec<(u64, String, u32)> = Vec::new();
    for node in &store.nodes {
        if !store.tested_ids.contains(&node.id) {
            continue;
        }
        let Some(latency) = node.latency_ms else {
            continue;
        };
        let Some(name) = engine.names.get(&node.id) else {
            continue;
        };
        if store.settings.xray_enabled
            && flux_core::xray_protocol::supported(node.protocol.as_str())
            && node.clash.is_some()
            && store.settings.core_for(node.protocol.as_str(), true) == CoreKind::Xray
        {
            continue;
        }
        candidates.push((node.id, name.clone(), latency));
    }
    drop(store);
    drop(engine);
    candidates.sort_by_key(|(_, _, latency)| *latency);
    candidates
        .into_iter()
        .take(limit)
        .map(|(id, name, _)| (id, name))
        .collect()
}

/// Point the proxy group at each candidate in turn and measure how fast the
/// configured speed-test file downloads. The user's original node is restored
/// afterwards so a "test" does not silently change what is in use.
async fn speed_probe(
    app: &AppHandle,
    candidates: Vec<(u64, String)>,
    mixed_port: u16,
    url: &str,
) {
    let state = app.state::<AppState>();
    let (controller_port, secret, previous) = {
        let engine = state.engine.lock().await;
        (
            engine.controller_port,
            engine.secret.clone(),
            engine
                .current
                .and_then(|id| engine.names.get(&id).cloned()),
        )
    };
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
    {
        Ok(client) => client,
        Err(error) => {
            state.push_log(app, "warn", format!("下载测速客户端创建失败: {error}"));
            return;
        }
    };
    let proxy = match reqwest::Proxy::all(format!("http://127.0.0.1:{mixed_port}")) {
        Ok(proxy) => proxy,
        Err(error) => {
            state.push_log(app, "warn", format!("下载测速代理配置失败: {error}"));
            return;
        }
    };
    let downstream = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .proxy(proxy)
        .build()
    {
        Ok(client) => client,
        Err(error) => {
            state.push_log(app, "warn", format!("下载测速客户端创建失败: {error}"));
            return;
        }
    };

    let mut tested = 0usize;
    for (id, name) in &candidates {
        if state.cancel_tests.load(AtomicOrdering::SeqCst) {
            break;
        }
        let switch = client
            .put(format!(
                "http://127.0.0.1:{controller_port}/proxies/PROXY"
            ))
            .bearer_auth(&secret)
            .json(&json!({ "name": name }))
            .send()
            .await;
        if switch.is_err() {
            continue;
        }
        // Give mihomo a moment to tear down the old connection pool.
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;

        let started = std::time::Instant::now();
        let (bytes, status_ok) = match downstream.get(url).send().await {
            Ok(response) => {
                let status_ok = response.status().is_success();
                let mut response = response;
                let mut total = 0u64;
                loop {
                    if started.elapsed() >= std::time::Duration::from_secs(6) {
                        break;
                    }
                    match response.chunk().await {
                        Ok(Some(chunk)) => {
                            total += chunk.len() as u64;
                            if total >= 8 * 1024 * 1024 {
                                break;
                            }
                        }
                        _ => break,
                    }
                }
                (total, status_ok)
            }
            Err(error) => {
                state.push_log(app, "warn", format!("下载测速失败 {name}: {error}"));
                (0u64, false)
            }
        };
        let elapsed = started.elapsed().as_secs_f64().max(0.001);
        // A dead node behind the proxy answers with 502 or a tiny error page;
        // without the guards below that handful of bytes reads as a raw
        // byte-per-second figure that looks like a real measurement.
        let bps = if !status_ok || bytes < SPEED_MIN_BYTES {
            None
        } else {
            Some((bytes as f64 / elapsed) as u64)
        };
        tested += 1;
        {
            let mut store = state.store.write().await;
            if let Some(node) = store.nodes.iter_mut().find(|node| node.id == *id) {
                node.speed_bps = bps;
            }
        }
        let _ = app.emit(
            "speed",
            json!({
                "id": id,
                "speed_bps": bps,
                "bytes": bytes,
            }),
        );
    }

    if let Some(name) = previous {
        let _ = client
            .put(format!(
                "http://127.0.0.1:{controller_port}/proxies/PROXY"
            ))
            .bearer_auth(&secret)
            .json(&json!({ "name": name }))
            .send()
            .await;
    }
    state.push_log(app, "info", format!("下载测速完成：{tested} 个节点"));
}

#[tauri::command]
pub async fn cancel_tests(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.cancel_tests.store(true, AtomicOrdering::SeqCst);
    let _ = app.emit("test-cancel", json!({}));
    Ok(())
}


#[tauri::command]
pub async fn auto_select_fastest(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<u64>, String> {
    let (smart_select, mixed_port, speed_url) = {
        let store = state.store.read().await;
        (
            store.settings.smart_select.clone(),
            store.settings.mixed_port,
            store.settings.speed_test_url.clone(),
        )
    };
    let batch = state
        .last_test_batch
        .lock()
        .map(|batch| batch.clone())
        .unwrap_or_default();
    // Latency ranking always comes first: it is the cheap filter that tells us
    // which handful of nodes deserves a throughput measurement.
    let mut ranked: Vec<(u64, u32)> = {
        let store = state.store.read().await;
        store
            .nodes
            .iter()
            // Rank only the batch that was just measured; old latency values
            // from earlier runs are stale and would pick an already-dead node.
            .filter(|node| batch.is_empty() || batch.contains(&node.id))
            .filter(|node| node.supported())
            .filter_map(|node| {
                node.latency_ms
                    .filter(|latency| *latency > 0)
                    .map(|latency| (node.id, latency))
            })
            .collect()
    };
    ranked.sort_by_key(|(_, latency)| *latency);
    if ranked.is_empty() {
        return Err("还没有可用测速结果，请先测速".to_string());
    }

    let mut best = ranked[0].0;
    if smart_select == "speed" && !speed_url.trim().is_empty() {
        // The combined latency+speed test already wrote downlink numbers for
        // this batch; reuse them instead of switching nodes again, which would
        // interrupt the connection for another minute.
        let measured: Option<(u64, u64)> = {
            let store = state.store.read().await;
            store
                .nodes
                .iter()
                .filter(|node| batch.is_empty() || batch.contains(&node.id))
                .filter_map(|node| node.speed_bps.map(|bps| (node.id, bps)))
                .filter(|(_, bps)| *bps >= SPEED_MIN_BYTES / 6)
                .max_by_key(|(_, bps)| *bps)
        };
        if let Some((id, speed)) = measured {
            state.push_log(
                &app,
                "info",
                format!(
                    "按已测速度选中节点 {id}（{:.2} MB/s）",
                    speed as f64 / 1_048_576.0
                ),
            );
            engine::select_node(&app, id).await?;
            return Ok(Some(id));
        }
        let candidates: Vec<u64> = ranked.iter().take(4).map(|(id, _)| *id).collect();
        let mut winner: Option<(u64, u64)> = None;
        for id in candidates {
            match measure_speed(&app, id, mixed_port, speed_url.trim()).await {
                Some(bps) => {
                    {
                        let mut store = state.store.write().await;
                        if let Some(node) = store.nodes.iter_mut().find(|node| node.id == id) {
                            node.speed_bps = Some(bps);
                        }
                    }
                    let _ = app.emit(
                        "speed",
                        json!({ "id": id, "speed_bps": bps }),
                    );
                    state.push_log(
                        &app,
                        "info",
                        format!("节点 {id} 下行 {:.2} MB/s", bps as f64 / 1_048_576.0),
                    );
                    if winner.map_or(true, |(_, speed)| bps > speed) {
                        winner = Some((id, bps));
                    }
                }
                None => {
                    state.push_log(&app, "warn", format!("节点 {id} 下载测速失败"));
                }
            }
        }
        if let Some((id, speed)) = winner {
            state.push_log(
                &app,
                "info",
                format!(
                    "按最快速度选中节点 {id}（{:.2} MB/s）",
                    speed as f64 / 1_048_576.0
                ),
            );
            best = id;
        } else {
            state.push_log(&app, "warn", "下载测速全部失败，退回最低延迟节点");
        }
    }

    engine::select_node(&app, best).await?;
    let _ = app.emit("selected", json!({ "id": best }));
    Ok(Some(best))
}

/// Route the mixed port at one node and download for up to a few seconds,
/// returning the measured throughput in bytes per second.
async fn measure_speed(app: &AppHandle, id: u64, mixed_port: u16, url: &str) -> Option<u64> {
    engine::select_node(app, id).await.ok()?;
    let proxy = reqwest::Proxy::all(format!("http://127.0.0.1:{mixed_port}")).ok()?;
    let client = reqwest::Client::builder()
        .proxy(proxy)
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .ok()?;
    let started = std::time::Instant::now();
    let mut response = client.get(url).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut total: u64 = 0;
    let deadline = started + std::time::Duration::from_secs(6);
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                total += chunk.len() as u64;
                if total >= 8 * 1024 * 1024 || std::time::Instant::now() >= deadline {
                    break;
                }
            }
            _ => break,
        }
    }
    let seconds = started.elapsed().as_secs_f64();
    if total < 32 * 1024 || seconds < 0.2 {
        return None;
    }
    Some((total as f64 / seconds) as u64)
}

#[tauri::command]
pub async fn add_subscription(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    url: String,
    auto_update_hours: Option<u32>,
) -> Result<Subscription, String> {
    let url = url.trim().to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("订阅链接必须以 http:// 或 https:// 开头".to_string());
    }
    let mut subscription = Subscription::new(if name.trim().is_empty() { "新订阅" } else { name.trim() }, url);
    if let Some(hours) = auto_update_hours {
        subscription.auto_update_hours = hours.min(168);
    }
    {
        let mut store = state.store.write().await;
        if store.subscriptions.iter().any(|entry| entry.url == subscription.url) {
            return Err("该订阅已存在".to_string());
        }
        store.subscriptions.push(subscription.clone());
    }
    state.persist_store().await.map_err(|error| error.to_string())?;
    let _ = app.emit("subscriptions", json!(null));

    let app2 = app.clone();
    let id = subscription.id.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = subscription::refresh_subscription(app2.clone(), id.clone(), false).await {
            let state = app2.state::<AppState>();
            state.push_log(&app2, "error", format!("订阅更新失败: {error}"));
            let mut store = state.store.write().await;
            if let Some(entry) = store.subscriptions.iter_mut().find(|entry| entry.id == id) {
                entry.last_error = Some(error);
            }
        }
    });
    Ok(subscription)
}

#[tauri::command]
pub async fn update_subscription(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    via_proxy: Option<bool>,
) -> Result<RefreshReport, String> {
    let via_proxy = via_proxy.unwrap_or(false);
    match subscription::refresh_subscription(app.clone(), id.clone(), via_proxy).await {
        Ok(report) => Ok(report),
        Err(error) => {
            let mut store = state.store.write().await;
            if let Some(entry) = store.subscriptions.iter_mut().find(|entry| entry.id == id) {
                entry.last_error = Some(error.clone());
            }
            drop(store);
            let _ = state.persist_store().await;
            let _ = app.emit("subscriptions", json!(null));
            Err(error)
        }
    }
}

#[tauri::command]
pub async fn delete_subscription(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    {
        let mut store = state.store.write().await;
        store.subscriptions.retain(|entry| entry.id != id);
        store.nodes.retain(|node| node.subscription_id != id);
        if let Some(selected) = store.selected_node {
            if !store.nodes.iter().any(|node| node.id == selected) {
                store.selected_node = None;
            }
        }
    }
    state.persist().await.map_err(|error| error.to_string())?;
    let _ = app.emit("subscriptions", json!(null));
    let _ = app.emit("nodes-changed", json!({}));
    Ok(())
}

#[tauri::command]
pub async fn import_subscription(
    app: AppHandle,
    name: String,
    content: String,
) -> Result<RefreshReport, String> {
    subscription::import_subscription_text(
        app,
        if name.trim().is_empty() {
            "本地导入".to_string()
        } else {
            name.trim().to_string()
        },
        content,
        "local://import".to_string(),
    )
    .await
}

#[tauri::command]
pub async fn refresh_all(
    app: AppHandle,
    state: State<'_, AppState>,
    via_proxy: Option<bool>,
) -> Result<Vec<RefreshReport>, String> {
    let via_proxy = via_proxy.unwrap_or(false);
    let ids: Vec<String> = {
        let store = state.store.read().await;
        store
            .subscriptions
            .iter()
            .filter(|subscription| subscription.enabled && subscription.source == "remote")
            .map(|subscription| subscription.id.clone())
            .collect()
    };
    let mut reports = Vec::new();
    for id in ids {
        match subscription::refresh_subscription(app.clone(), id, via_proxy).await {
            Ok(report) => reports.push(report),
            Err(error) => {
                let state = state.inner();
                state.push_log(&app, "warn", format!("刷新订阅失败: {error}"));
            }
        }
    }
    Ok(reports)
}

#[tauri::command]
pub async fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> Result<Value, String> {
    let mut next = settings;
    next.mixed_port = next.mixed_port.clamp(1, 65535);
    next.controller_port = next.controller_port.clamp(1, 65535);
    next.test_concurrency = next.test_concurrency.clamp(1, 64);
    next.test_timeout_ms = next.test_timeout_ms.clamp(1000, 20000);
    next.mode = match next.mode.as_str() {
        "global" | "direct" | "rule" => next.mode.clone(),
        _ => "rule".to_string(),
    };
    next.route_profile = match next.route_profile.as_str() {
        "bypass" | "blacklist" | "global" => next.route_profile.clone(),
        _ => "bypass".to_string(),
    };
    next.presolve_mode = match next.presolve_mode.as_str() {
        "off" | "hosts" | "proxy-only" => next.presolve_mode.clone(),
        _ => "off".to_string(),
    };
    next.system_proxy_mode = match next.system_proxy_mode.as_str() {
        "off" | "auto" | "unchanged" => next.system_proxy_mode.clone(),
        _ => "off".to_string(),
    };
    next.rule_resolve = match next.rule_resolve.as_str() {
        "asis" | "ipifnonmatch" | "ipondemand" => next.rule_resolve.clone(),
        _ => "ipifnonmatch".to_string(),
    };
    // 开了 IPv6 就不能再阻止 AAAA，否则 ipv6 会被配置层静默关掉。
    if next.ipv6 {
        next.block_aaaa = false;
    }

    let restart_required = {
        let store = state.store.read().await;
        let old = &store.settings;
        old.mixed_port != next.mixed_port
            || old.controller_port != next.controller_port
            || old.secret != next.secret
            || old.allow_lan != next.allow_lan
            || old.tun_enable != next.tun_enable
            || old.ipv6 != next.ipv6
            || old.dns_servers != next.dns_servers
            || old.custom_rules != next.custom_rules
        || old.custom_rule_rows != next.custom_rule_rows
            || old.max_engine_nodes != next.max_engine_nodes
            || old.engine_path != next.engine_path
            || old.log_level != next.log_level
            || old.xray_enabled != next.xray_enabled
            || old.xray_path != next.xray_path
            || old.xray_port != next.xray_port
            || old.core_map != next.core_map
            || old.dns_direct != next.dns_direct
            || old.dns_remote != next.dns_remote
            || old.dns_bootstrap != next.dns_bootstrap
            || old.dns_hosts != next.dns_hosts
            || old.block_aaaa != next.block_aaaa
            || old.fake_ip != next.fake_ip
            || old.fake_ip_range != next.fake_ip_range
            || old.fake_ip_filter != next.fake_ip_filter
            || old.outbound_presolve != next.outbound_presolve
            || old.presolve_mode != next.presolve_mode
            || old.route_profile != next.route_profile
            || old.block_ads != next.block_ads
    };

    let bypass_changed = {
        let store = state.store.read().await;
        store.settings.proxy_bypass != next.proxy_bypass
    };
    let interval_changed = {
        let store = state.store.read().await;
        store.settings.subscription_interval_hours != next.subscription_interval_hours
    };

    if next.auto_launch {
        let _ = crate::sysproxy::set_autostart(true);
    } else {
        let _ = crate::sysproxy::set_autostart(false);
    }

    {
        let mut store = state.store.write().await;
        store.settings = next.clone();
    }
    if next.crash_dump {
        crate::install_crash_dump(&state.paths.data_dir);
    }
    state
        .close_to_tray
        .store(next.close_to_tray, AtomicOrdering::Relaxed);
    state.persist_store().await.map_err(|error| error.to_string())?;
    // 全局订阅间隔改了要落到每个订阅上，否则老订阅仍按自己的旧周期跑。
    if interval_changed {
        let hours = next.subscription_interval_hours.max(1);
        {
            let mut store = state.store.write().await;
            for subscription in store.subscriptions.iter_mut() {
                if subscription.source == "remote" {
                    subscription.auto_update_hours = hours;
                }
            }
        }
        let _ = state.persist_store().await;
    }
    // 例外列表改了要立刻重写注册表，否则用户改完发现绕过规则没生效。
    if bypass_changed {
        let info = engine::engine_info(&app).await;
        if info.status == engine::EngineStatus::Running {
            let (mode, port, bypass, tun) = {
                let store = state.store.read().await;
                (
                    store.settings.system_proxy_mode.clone(),
                    store.settings.mixed_port,
                    store.settings.proxy_bypass.clone(),
                    store.settings.tun_enable,
                )
            };
            if mode == "auto" && !tun && crate::sysproxy::port_is_listening(port) {
                let backup = state.paths.data_dir.join("proxy_backup.txt");
                let _ = crate::sysproxy::set_system_proxy(true, port, &backup, &bypass);
            }
        }
    }
    let _ = engine::set_mode(&app, &next.mode).await;
    let _ = app.emit("settings", json!(next));
    Ok(json!({ "restart_required": restart_required }))
}

#[tauri::command]
pub async fn set_system_proxy(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<Value, String> {
    let (port, bypass, tun_enable) = {
        let store = state.store.read().await;
        (
            store.settings.mixed_port,
            store.settings.proxy_bypass.clone(),
            store.settings.tun_enable,
        )
    };
    if enabled {
        let info = engine::engine_info(&app).await;
        if info.status != engine::EngineStatus::Running {
            return Err("请先启动引擎".to_string());
        }
        if tun_enable {
            return Err("TUN 模式已接管全部流量，系统代理不需要开启".to_string());
        }
    }
    let backup = state.paths.data_dir.join("proxy_backup.txt");
    let message = crate::sysproxy::set_system_proxy(enabled, port, &backup, &bypass)?;
    {
        let mut store = state.store.write().await;
        store.settings.system_proxy = enabled;
        store.settings.system_proxy_mode = if enabled { "auto" } else { "off" }.to_string();
    }
    state.persist_store().await.map_err(|error| error.to_string())?;
    let _ = app.emit("system-proxy", json!({ "enabled": enabled }));
    Ok(json!({ "enabled": enabled, "message": message }))
}

/// IE / WinINET 代理的现场诊断：开关、地址、端口是否还活着、有没有 PAC 脚本
/// 在抢方向盘。首页的"代理网络"开关和设置页的"IE 代理"一行都吃这份数据。
#[tauri::command]
pub async fn proxy_diagnose(state: State<'_, AppState>) -> Result<Value, String> {
    let port = {
        let store = state.store.read().await;
        store.settings.mixed_port
    };
    let backup_path = state.paths.data_dir.join("proxy_backup.txt");
    let mut value = crate::sysproxy::diagnose(&backup_path, port);
    value["port"] = json!(port);
    Ok(value)
}

/// The three-state system proxy switch v2rayN exposes: `off` clears it, `auto`
/// points it at the mixed port, `unchanged` leaves the OS setting untouched so
/// a user who manages their proxy elsewhere is not fought over.
#[tauri::command]
pub async fn set_system_proxy_mode(
    app: AppHandle,
    state: State<'_, AppState>,
    mode: String,
) -> Result<Value, String> {
    let mode = match mode.as_str() {
        "auto" => "auto",
        "off" => "off",
        "unchanged" => "unchanged",
        _ => return Err("未知的系统代理模式".to_string()),
    };
    let (port, bypass) = {
        let store = state.store.read().await;
        (
            store.settings.mixed_port,
            store.settings.proxy_bypass.clone(),
        )
    };
    if mode == "auto" {
        let info = engine::engine_info(&app).await;
        if info.status != engine::EngineStatus::Running {
            return Err("请先启动引擎".to_string());
        }
    }
    if mode == "auto" {
        let tun_enable = {
            let store = state.store.read().await;
            store.settings.tun_enable
        };
        if tun_enable {
            return Err("TUN 模式已接管全部流量，系统代理不需要开启".to_string());
        }
        // 改了混合端口但还没重启内核时，这里必须拦住：否则系统代理会被
        // 指到一个没人监听的端口，用户会直接断网。
        if !crate::sysproxy::port_is_listening(port) {
            return Err(format!(
                "127.0.0.1:{port} 还没有监听，请先重启内核再开启系统代理"
            ));
        }
    }
    let backup = state.paths.data_dir.join("proxy_backup.txt");
    let message = match mode {
        "auto" => crate::sysproxy::set_system_proxy(true, port, &backup, &bypass)?,
        "off" => crate::sysproxy::set_system_proxy(false, port, &backup, &bypass)?,
        _ => String::new(),
    };
    {
        let mut store = state.store.write().await;
        store.settings.system_proxy_mode = mode.to_string();
        // `unchanged` deliberately keeps the previous flag: we did not touch
        // the OS setting, so we must not claim it reflects our state.
        if mode != "unchanged" {
            store.settings.system_proxy = mode == "auto";
        }
    }
    state.persist_store().await.map_err(|error| error.to_string())?;
    let _ = app.emit(
        "system-proxy",
        json!({ "mode": mode, "enabled": mode == "auto" }),
    );
    Ok(json!({ "mode": mode, "message": message }))
}

/// What Windows currently thinks the proxy is, for the settings page. Reading
/// only: it never writes, so it is safe to poll.
#[tauri::command]
pub async fn system_proxy_status(
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let (port, bypass) = {
        let store = state.store.read().await;
        (
            store.settings.mixed_port,
            store.settings.proxy_bypass.clone(),
        )
    };
    let backup = state.paths.data_dir.join("proxy_backup.txt");
    let (enabled, server, ours, backup_exists) = crate::sysproxy::status(&backup, port);
    Ok(json!({
        "enabled": enabled,
        "server": server,
        "ours": ours,
        "backup": backup_exists,
        "port": port,
        "bypass": bypass,
        "text": crate::sysproxy::status_text(&backup, port),
    }))
}

/// The settings-page repair button. Refuses while the engine runs: clearing the
/// proxy then would cut the user's own traffic instead of repairing anything.
#[tauri::command]
pub async fn repair_system_proxy(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let info = engine::engine_info(&app).await;
    if info.status == engine::EngineStatus::Running {
        return Err("引擎正在运行，请先点「断开连接」再修复系统代理".to_string());
    }
    let (port, _) = {
        let store = state.store.read().await;
        (store.settings.mixed_port, store.settings.proxy_bypass.clone())
    };
    let backup = state.paths.data_dir.join("proxy_backup.txt");
    let message = crate::sysproxy::force_clear(&backup, port)?;
    {
        let mut store = state.store.write().await;
        if store.settings.system_proxy {
            store.settings.system_proxy = false;
            store.settings.system_proxy_mode = "off".to_string();
        }
    }
    let _ = state.persist_store().await;
    let _ = app.emit("system-proxy", json!({ "enabled": false }));
    let _ = app.emit("settings", json!({}));
    Ok(json!({ "message": message }))
}

#[tauri::command]
pub async fn set_tun(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), String> {
    let (prev_mode, was_on) = {
        let store = state.store.read().await;
        (
            store.settings.system_proxy_mode.clone(),
            store.settings.system_proxy,
        )
    };
    // v2rayN 的联动：TUN 接管全部流量时系统代理必须让位，否则流量会先被
    // 系统代理送进本地混合端口、再进 TUN，等于自己代理自己。
    if enabled && was_on {
        let backup = state.paths.data_dir.join("proxy_backup.txt");
        crate::sysproxy::set_system_proxy(false, 0, &backup, "")?;
    }
    {
        let mut store = state.store.write().await;
        if enabled {
            if was_on {
                store.settings.system_proxy = false;
                if store.settings.tun_proxy_paused_mode.is_empty() {
                    store.settings.tun_proxy_paused_mode = prev_mode;
                }
                store.settings.system_proxy_mode = "off".to_string();
            }
        } else {
            // 关掉 TUN 后把之前被暂停的系统代理模式接回来，重启时按它重新设置。
            let paused = std::mem::take(&mut store.settings.tun_proxy_paused_mode);
            if !paused.is_empty() && paused != "off" {
                store.settings.system_proxy_mode = paused;
                store.settings.system_proxy = false;
            }
        }
        store.settings.tun_enable = enabled;
    }
    state.persist_store().await.map_err(|error| error.to_string())?;
    let info = engine::engine_info(&app).await;
    if info.status == engine::EngineStatus::Running {
        engine::restart_engine(&app).await?;
    }
    let _ = app.emit("settings", json!({ "tun_enable": enabled }));
    Ok(())
}

#[tauri::command]
pub async fn set_mode(app: AppHandle, mode: String) -> Result<(), String> {
    engine::set_mode(&app, &mode).await?;
    let _ = app.emit("mode", json!({ "mode": mode }));
    Ok(())
}

#[tauri::command]
pub async fn start_engine(app: AppHandle) -> Result<(), String> {
    engine::start_engine(app).await
}

#[tauri::command]
pub async fn stop_engine(app: AppHandle) -> Result<(), String> {
    engine::stop_engine(&app).await
}

#[tauri::command]
pub async fn restart_engine(app: AppHandle) -> Result<(), String> {
    engine::restart_engine(&app).await
}

#[tauri::command]
pub async fn get_logs(state: State<'_, AppState>, limit: Option<usize>) -> Result<Vec<LogLine>, String> {
    Ok(state.recent_logs(limit.unwrap_or(400).min(600)))
}

#[tauri::command]
pub async fn clear_logs(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if let Ok(mut logs) = state.logs.lock() {
        logs.clear();
    }
    let _ = tokio::fs::write(&state.paths.log_file, b"").await;
    let _ = app.emit("logs-cleared", json!({}));
    Ok(())
}

#[tauri::command]
pub async fn list_connections(app: AppHandle) -> Result<serde_json::Value, String> {
    engine::list_connections(&app).await
}

#[tauri::command]
pub async fn close_connection(app: AppHandle, id: Option<String>) -> Result<(), String> {
    engine::close_connection(&app, id).await
}

#[tauri::command]
pub async fn probe_unlock(app: AppHandle, service: String) -> Result<serde_json::Value, String> {
    engine::probe_unlock(&app, service).await
}

#[tauri::command]
pub async fn open_data_dir(state: State<'_, AppState>) -> Result<(), String> {
    let path = state.paths.data_dir.clone();
    open_path(&path)
}

/// Diagnostics for the Xray sidecar: whether the binary can be found and what
/// it is currently serving.
#[tauri::command]
pub async fn xray_info(app: AppHandle, state: State<'_, AppState>) -> Result<Value, String> {
    let path = crate::xray::resolve_binary(&app);
    let (running, node, socks_port) = {
        let engine = state.engine.lock().await;
        (
            engine.xray.node_id.is_some(),
            engine.xray.node_id,
            engine.xray.socks_port,
        )
    };
    let enabled = {
        let store = state.store.read().await;
        store.settings.xray_enabled
    };
    Ok(json!({
        "available": path.is_some(),
        "path": path.map(|path| path.display().to_string()).unwrap_or_default(),
        "enabled": enabled,
        "running": running,
        "node": node,
        "socks_port": socks_port,
    }))
}

#[tauri::command]
pub async fn route_profiles(state: State<'_, AppState>) -> Result<Vec<Value>, String> {
    let (rule_sets, custom_rules, rule_rows, block_ads) = {
        let store = state.store.read().await;
        (
            store.settings.rule_sets.clone(),
            store.settings.custom_rules.clone(),
            store.settings.custom_rule_rows.clone(),
            store.settings.block_ads,
        )
    };
    Ok(flux_core::clash::route_profile_counts(
        &rule_sets,
        &custom_rules,
        &rule_rows,
        block_ads,
    )
        .into_iter()
        .map(|(profile, count)| json!({ "profile": profile, "count": count }))
        .collect())
}

#[tauri::command]
pub async fn export_config(state: State<'_, AppState>) -> Result<String, String> {
    let target = state.paths.data_dir.join("config-export.yaml");
    let (settings, nodes) = {
        let store = state.store.read().await;
        (store.settings.clone(), store.nodes.clone())
    };
    let options = EngineOptions {
        mixed_port: settings.mixed_port,
        controller_port: settings.controller_port,
        secret: settings.secret.clone(),
        mode: settings.mode.clone(),
        log_level: settings.log_level.clone(),
        allow_lan: settings.allow_lan,
        tun_enable: settings.tun_enable,
        ipv6: settings.ipv6,
        dns_servers: settings.dns_servers.clone(),
        custom_rules: settings.custom_rules.clone(),
        rule_rows: settings.custom_rule_rows.clone(),
        max_nodes: settings.max_engine_nodes,
        dns_hosts: settings.dns_hosts.clone(),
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
        // The exported file is meant for other clients: Xray nodes are exported
        // as plain Clash proxies so the profile stays self-contained.
        xray: None,
    };
    let (config, _) = tokio::task::spawn_blocking(move || build_engine_config(&nodes, &options))
        .await
        .map_err(|error| format!("生成配置失败: {error}"))?;
    let yaml = serde_yaml::to_string(&config).map_err(|error| format!("序列化配置失败: {error}"))?;
    tokio::fs::write(&target, yaml)
        .await
        .map_err(|error| format!("导出失败: {error}"))?;
    Ok(target.display().to_string())
}

#[tauri::command]
pub async fn quit_app(app: AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let backup = state.paths.data_dir.join("proxy_backup.txt");
    let _ = crate::sysproxy::set_system_proxy(false, 0, &backup, "");
    app.exit(0);
    Ok(())
}

fn open_path(path: &std::path::Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg(path)
            .spawn()
            .map_err(|error| error.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(path)
            .spawn()
            .map_err(|error| error.to_string())?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub async fn bootstrap(app: AppHandle) {
    let state = app.state::<AppState>();
    let _ = state.persist().await;
    {
        let (port, enabled, bypass) = {
            let store = state.store.read().await;
            (
                store.settings.mixed_port,
                store.settings.system_proxy,
                store.settings.proxy_bypass.clone(),
            )
        };
        let backup = state.paths.data_dir.join("proxy_backup.txt");
        crate::sysproxy::reconcile(&backup, port, enabled, &bypass);
    }
    let mut seeded = false;
    if let Ok(seed_path) = std::env::var("FLUX_SEED_FILE") {
        let empty = state.store.read().await.nodes.is_empty();
        if empty {
            if let Ok(content) = tokio::fs::read_to_string(&seed_path).await {
                match subscription::import_subscription_text(
                    app.clone(),
                    "本地导入".to_string(),
                    content,
                    format!("local://{seed_path}"),
                )
                .await
                {
                    Ok(report) => {
                        seeded = true;
                        state.push_log(
                            &app,
                            "info",
                            format!("已载入本地种子订阅：{} 个节点", report.node_count),
                        );
                    }
                    Err(error) => state.push_log(&app, "error", format!("载入种子订阅失败: {error}")),
                }
            }
        }
    }

    if !seeded {
        let due = {
            let store = state.store.read().await;
            store
                .subscriptions
                .iter()
                .find(|subscription| {
                    subscription.enabled
                        && subscription.source == "remote"
                        && subscription.last_updated.is_none()
                })
                .map(|subscription| subscription.id.clone())
        };
        if let Some(id) = due {
            let app2 = app.clone();
            tauri::async_runtime::spawn(async move {
                let state = app2.state::<AppState>();
                state.push_log(&app2, "info", "首次启动，正在拉取默认订阅…");
                if let Err(error) = subscription::refresh_subscription(app2.clone(), id.clone(), false).await {
                    state.push_log(&app2, "warn", format!("默认订阅拉取失败: {error}"));
                    let mut store = state.store.write().await;
                    if let Some(entry) = store.subscriptions.iter_mut().find(|entry| entry.id == id) {
                        entry.last_error = Some(error);
                    }
                }
            });
        }
    }

    let auto_connect = {
        let store = state.store.read().await;
        store.settings.auto_connect
    };
    let skip_engine = std::env::var("FLUX_NO_ENGINE").map(|v| v == "1").unwrap_or(false);
    if auto_connect && !skip_engine {
        if let Err(error) = engine::start_engine(app.clone()).await {
            state.push_log(&app, "error", format!("自动连接失败: {error}"));
        }
    }
    let _ = app.emit("ready", json!({}));
}

#[derive(Serialize)]
pub struct BingImage {
    pub data: String,
    pub date: String,
    pub title: String,
    pub copyright: String,
}

#[tauri::command]
pub async fn bing_wallpapers(app: AppHandle, count: Option<u8>) -> Result<Vec<BingImage>, String> {
    use base64::Engine as _;
    let n = count.unwrap_or(2).clamp(1, 4);
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let api = format!("https://www.bing.com/HPImageArchive.aspx?format=js&idx=0&n={n}&mkt=zh-CN");
    let body: Value = client
        .get(&api)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let images = body
        .get("images")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if images.is_empty() {
        return Err("必应接口没有返回图片".to_string());
    }
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("bing");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (index, img) in images.iter().enumerate() {
        let date = img.get("startdate").and_then(Value::as_str).unwrap_or("").to_string();
        let title = img.get("title").and_then(Value::as_str).unwrap_or("").to_string();
        let copyright = img.get("copyright").and_then(Value::as_str).unwrap_or("").to_string();
        let url = img.get("url").and_then(Value::as_str).unwrap_or("");
        if url.is_empty() {
            continue;
        }
        let cache = dir.join(format!("bing_{date}_{index}.jpg"));
        if !cache.exists() {
            let full = format!("https://www.bing.com{url}&w=1280&h=720&rs=1");
            let bytes = client
                .get(&full)
                .send()
                .await
                .map_err(|e| e.to_string())?
                .bytes()
                .await
                .map_err(|e| e.to_string())?;
            std::fs::write(&cache, &bytes).map_err(|e| e.to_string())?;
        }
        let bytes = std::fs::read(&cache).map_err(|e| e.to_string())?;
        let data = format!(
            "data:image/jpeg;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(&bytes)
        );
        out.push(BingImage { data, date, title, copyright });
    }
    Ok(out)
}

#[tauri::command]
pub async fn system_info() -> Result<Value, String> {
    Ok(json!({ "os": os_label(), "arch": std::env::consts::ARCH }))
}

#[cfg(windows)]
fn os_label() -> String {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    use winreg::RegKey;
    let key = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let Ok(key) = key else {
        return "Windows".to_string();
    };
    let product: String = key.get_value("ProductName").unwrap_or_default();
    let build: String = key.get_value("CurrentBuild").unwrap_or_default();
    let display: String = key.get_value("DisplayVersion").unwrap_or_default();
    let ubr: u32 = key.get_value("UBR").unwrap_or(0);
    let number: u32 = build.parse().unwrap_or(0);
    // 微软在 Win11 上一直没改 ProductName，还写着 Windows 10，
    // 只能按 build 号把前缀纠正过来，版次（Enterprise LTSC 2024 等）原样保留。
    let mut name = if product.is_empty() {
        "Windows".to_string()
    } else if number >= 22000 {
        product.replacen("Windows 10", "Windows 11", 1)
    } else {
        product
    };
    // LTSC/IoT 的名字里已经带了年份，再拼 24H2 就是重复。
    if !display.is_empty() && !name.contains("LTSC") && !name.contains(&display) {
        name.push(' ');
        name.push_str(&display);
    }
    let build_label = if ubr > 0 {
        format!("{build}.{ubr}")
    } else {
        build
    };
    if build_label.is_empty() {
        name
    } else {
        format!("{name}（{build_label}）")
    }
}

#[cfg(not(windows))]
fn os_label() -> String {
    std::env::consts::OS.to_string()
}

fn version_greater(latest: &str, current: &str) -> bool {
    let parse = |text: &str| -> Vec<u64> {
        text.trim_start_matches('v')
            .split('.')
            .map(|part| part.parse::<u64>().unwrap_or(0))
            .collect()
    };
    let left = parse(latest);
    let right = parse(current);
    for index in 0..left.len().max(right.len()) {
        let a = left.get(index).copied().unwrap_or(0);
        let b = right.get(index).copied().unwrap_or(0);
        if a != b {
            return a > b;
        }
    }
    false
}

#[tauri::command]
pub async fn check_update(state: State<'_, AppState>) -> Result<Value, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let client = reqwest::Client::builder()
        .user_agent("flux-tunnel-update")
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|error| error.to_string())?;
    let response = client
        .get("https://api.github.com/repos/mcajun87/flux-tunnel-rs/releases/latest")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|error| format!("请求检查更新失败: {error}"))?;
    if !response.status().is_success() {
        return Err(format!("检查更新失败：GitHub 返回 {}", response.status()));
    }
    let body: Value = response.json().await.map_err(|error| error.to_string())?;
    let latest = body["tag_name"]
        .as_str()
        .unwrap_or_default()
        .trim_start_matches('v')
        .to_string();
    let newer = !latest.is_empty() && version_greater(&latest, &current);
    let checked_at = crate::state::now_ts();
    {
        let mut store = state.store.write().await;
        store.last_update_check = checked_at;
    }
    let _ = state.persist_store().await;
    Ok(json!({
        "current": current,
        "latest": latest,
        "newer": newer,
        "checked_at": checked_at,
    }))
}
