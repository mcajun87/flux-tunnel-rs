use crate::state::AppState;
use flux_core::parser::parse_subscription;
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

const MIRRORS: &[&str] = &[
    "https://ghproxy.net/",
    "https://ghfast.top/",
    "https://gh-proxy.com/",
    "https://ghproxy.cc/",
];

#[derive(Debug, Clone, Serialize)]
pub struct RefreshReport {
    pub subscription_id: String,
    pub node_count: usize,
    pub total: usize,
    pub duplicates: usize,
    pub errors: BTreeMap<String, usize>,
    pub source_url: String,
    pub elapsed_ms: u64,
}

fn candidates(raw: &str) -> Vec<String> {
    let mut list = vec![raw.to_string()];
    for mirror in MIRRORS {
        if !raw.starts_with(mirror) {
            list.push(format!("{mirror}{raw}"));
        }
    }
    if let Some(rest) = raw.strip_prefix("https://raw.githubusercontent.com/") {
        list.push(format!("https://raw.gitmirror.com/{rest}"));
        list.push(format!("https://raw.githack.com/{rest}"));
        let parts: Vec<&str> = rest.splitn(4, '/').collect();
        if parts.len() == 4 {
            let (owner, repo, branch, path) = (parts[0], parts[1], parts[2], parts[3]);
            list.push(format!(
                "https://cdn.jsdelivr.net/gh/{owner}/{repo}@{branch}/{path}"
            ));
        }
    }
    let mut seen = HashSet::new();
    list.retain(|item| seen.insert(item.clone()));
    list
}

async fn download_once(
    client: &reqwest::Client,
    url: &str,
    user_agent: &str,
    app: &AppHandle,
) -> Result<String, String> {
    let state = app.state::<AppState>();
    let agent = if user_agent.trim().is_empty() {
        "FluxTunnel/0.1 (v2rayN-compatible)"
    } else {
        user_agent
    };
    let response = client
        .get(url)
        .header(reqwest::header::USER_AGENT, agent)
        .header(reqwest::header::ACCEPT, "*/*")
        .timeout(Duration::from_secs(150))
        .send()
        .await
        .map_err(|error| format!("{error}"))?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status()));
    }
    let length = response.content_length().unwrap_or(0);
    let text = response
        .text()
        .await
        .map_err(|error| format!("读取响应失败: {error}"))?;
    if text.trim().is_empty() {
        return Err("响应为空".to_string());
    }
    state.push_log(app, "info", format!("订阅下载成功: {url}（{length} 字节）"));
    Ok(text)
}

/// Download a subscription, trying community mirrors and the GitHub API
/// fallback when the raw host is unreachable.
async fn download_subscription(
    app: AppHandle,
    url: &str,
    user_agent: &str,
    via_proxy: bool,
) -> Result<String, String> {
    let state = app.state::<AppState>();
    // "更新订阅(通过代理)" in v2rayN exists for the case where the subscription
    // host is only reachable once the tunnel is up, so the request must go
    // through the local mixed port rather than the system's direct route.
    let client = if via_proxy {
        let port = state.store.read().await.settings.mixed_port;
        state.push_log(
            &app,
            "info",
            format!("订阅下载走本地代理 127.0.0.1:{port}"),
        );
        reqwest::Client::builder()
            .timeout(Duration::from_secs(150))
            .proxy(
                reqwest::Proxy::all(format!("http://127.0.0.1:{port}"))
                    .map_err(|error| format!("代理配置无效: {error}"))?,
            )
            .build()
            .map_err(|error| format!("创建代理客户端失败: {error}"))?
    } else {
        state.http.clone()
    };
    let mut errors: Vec<String> = Vec::new();
    for candidate in candidates(url) {
        match download_once(&client, &candidate, user_agent, &app).await {
            Ok(text) => return Ok(text),
            Err(error) => {
                state.push_log(&app, "warn", format!("下载尝试失败 {candidate}: {error}"));
                errors.push(format!("{candidate}: {error}"));
            }
        }
    }

    if let Some(api_url) = github_api_url(url) {
        state.push_log(&app, "info", "尝试通过 GitHub API 获取订阅…");
        match download_github_api(&client, &api_url).await {
            Ok(text) => return Ok(text),
            Err(error) => errors.push(format!("GitHub API: {error}")),
        }
    }

    Err(format!(
        "订阅下载失败，已尝试 {} 个地址。最近错误：{}",
        errors.len(),
        errors.last().cloned().unwrap_or_default()
    ))
}

fn github_api_url(raw: &str) -> Option<String> {
    let rest = raw.strip_prefix("https://raw.githubusercontent.com/")?;
    let parts: Vec<&str> = rest.splitn(4, '/').collect();
    if parts.len() != 4 {
        return None;
    }
    Some(format!(
        "https://api.github.com/repos/{}/{}/contents/{}?ref={}",
        parts[0], parts[1], parts[3], parts[2]
    ))
}

async fn download_github_api(client: &reqwest::Client, url: &str) -> Result<String, String> {
    let response = client
        .get(url)
        .header(reqwest::header::USER_AGENT, "FluxTunnel/0.1")
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .timeout(Duration::from_secs(150))
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status()));
    }
    let value: serde_json::Value = response.json().await.map_err(|error| error.to_string())?;
    let content = value["content"].as_str().unwrap_or("");
    if !content.is_empty() {
        if let Some(bytes) = flux_core::util::decode_base64(content) {
            return Ok(String::from_utf8_lossy(&bytes).into_owned());
        }
    }
    let git_url = value["git_url"]
        .as_str()
        .ok_or_else(|| "响应缺少 git_url".to_string())?;
    let blob: serde_json::Value = client
        .get(git_url)
        .header(reqwest::header::USER_AGENT, "FluxTunnel/0.1")
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .timeout(Duration::from_secs(150))
        .send()
        .await
        .map_err(|error| error.to_string())?
        .json()
        .await
        .map_err(|error| error.to_string())?;
    let content = blob["content"]
        .as_str()
        .ok_or_else(|| "blob 响应缺少 content".to_string())?;
    let bytes = flux_core::util::decode_base64(content).ok_or_else(|| "base64 解码失败".to_string())?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

pub async fn refresh_subscription(
    app: AppHandle,
    subscription_id: String,
    via_proxy: bool,
) -> Result<RefreshReport, String> {
    let started = std::time::Instant::now();
    let state = app.state::<AppState>();
    let subscription = {
        let store = state.store.read().await;
        store
            .subscriptions
            .iter()
            .find(|subscription| subscription.id == subscription_id)
            .cloned()
            .ok_or_else(|| "订阅不存在".to_string())?
    };
    if subscription.source == "file" {
        return Err("本地导入的订阅无需下载，请重新导入文件".to_string());
    }

    let _ = app.emit(
        "sub-progress",
        serde_json::json!({ "id": subscription.id, "stage": "download", "message": "正在下载订阅…" }),
    );
    let body = download_subscription(
        app.clone(),
        &subscription.url,
        &subscription.user_agent,
        via_proxy,
    )
    .await?;

    let _ = app.emit(
        "sub-progress",
        serde_json::json!({ "id": subscription.id, "stage": "parse", "message": "正在解析节点…" }),
    );
    let sub_id = subscription.id.clone();
    let parsed = tokio::task::spawn_blocking(move || parse_subscription(&body, &sub_id))
        .await
        .map_err(|error| format!("解析任务失败: {error}"))?;

    let node_count = parsed.nodes.len();
    let report = RefreshReport {
        subscription_id: subscription.id.clone(),
        node_count,
        total: parsed.total,
        duplicates: parsed.duplicates,
        errors: parsed.errors.clone(),
        source_url: subscription.url.clone(),
        elapsed_ms: started.elapsed().as_millis() as u64,
    };

    let mut store = state.store.write().await;
    let favorites = store.favorite_ids.clone();
    let merge = flux_core::merge_subscription_nodes(
        &mut store.nodes,
        &subscription.id,
        parsed.nodes,
        &favorites,
    );
    let owned = store
        .nodes
        .iter()
        .filter(|node| node.subscription_id == subscription.id)
        .count();

    if let Some(entry) = store
        .subscriptions
        .iter_mut()
        .find(|entry| entry.id == subscription.id)
    {
        entry.last_updated = Some(crate::state::now_ts());
        // Report the nodes this subscription actually owns, not just the ones
        // newly added: a refresh that brings back the same nodes adds 0 but the
        // subscription still holds them.
        entry.node_count = owned;
        entry.last_error = None;
    }

    let node_total = store.nodes.len();
    drop(store);
    if let Err(error) = state.persist().await {
        state.push_log(&app, "warn", format!("保存节点缓存失败: {error}"));
    }

    state.push_log(
        &app,
        "info",
        format!(
            "订阅「{}」更新完成：解析 {} 条，去重 {} 条，可用 {} 条，其中与其它订阅重合 {} 条，耗时 {} ms",
            subscription.name,
            report.total,
            report.duplicates,
            owned,
            merge.duplicates,
            report.elapsed_ms
        ),
    );
    let _ = app.emit("subscriptions", report.clone());
    let _ = app.emit("nodes-changed", serde_json::json!({ "total": node_total }));
    Ok(report)
}

/// Import a local subscription file (used by the UI file picker and by
/// automated tests through `FLUX_SEED_FILE`).
pub async fn import_subscription_text(
    app: AppHandle,
    name: String,
    content: String,
    url: String,
) -> Result<RefreshReport, String> {
    let started = std::time::Instant::now();
    let state = app.state::<AppState>();
    let subscription_id = {
        let mut store = state.store.write().await;
        let mut subscription = flux_core::Subscription::new(name, url.clone());
        subscription.source = "file".to_string();
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        subscription.id = format!("sub-{unique}");
        let id = subscription.id.clone();
        store.subscriptions.push(subscription);
        id
    };
    let sub_id = subscription_id.clone();
    let parsed = tokio::task::spawn_blocking(move || parse_subscription(&content, &sub_id))
        .await
        .map_err(|error| format!("解析任务失败: {error}"))?;
    let report = RefreshReport {
        subscription_id: subscription_id.clone(),
        node_count: parsed.nodes.len(),
        total: parsed.total,
        duplicates: parsed.duplicates,
        errors: parsed.errors.clone(),
        source_url: url,
        elapsed_ms: started.elapsed().as_millis() as u64,
    };
    let mut store = state.store.write().await;
    let favorites = store.favorite_ids.clone();
    let merge = flux_core::merge_subscription_nodes(
        &mut store.nodes,
        &subscription_id,
        parsed.nodes,
        &favorites,
    );
    let owned = store
        .nodes
        .iter()
        .filter(|node| node.subscription_id == subscription_id)
        .count();
    if let Some(entry) = store
        .subscriptions
        .iter_mut()
        .find(|entry| entry.id == subscription_id)
    {
        entry.last_updated = Some(crate::state::now_ts());
        entry.node_count = owned;
    }
    drop(store);
    let _ = state.persist().await;
    state.push_log(
        &app,
        "info",
        format!(
            "已导入本地订阅「{}」：新增 {} 个，与已有订阅重合 {} 个，本订阅共 {} 个节点",
            subscription_id, merge.added, merge.duplicates, owned
        ),
    );
    let _ = app.emit("subscriptions", report.clone());
    Ok(report)
}

pub fn spawn_auto_refresh_loop(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(300)).await;
            let state = app.state::<AppState>();
            let due: Vec<String> = {
                let store = state.store.read().await;
                let now = crate::state::now_ts();
                store
                    .subscriptions
                    .iter()
                    .filter(|subscription| {
                        subscription.enabled
                            && subscription.source == "remote"
                            && subscription.auto_update_hours > 0
                            && subscription.last_updated.map_or(true, |last| {
                                now - last >= (subscription.auto_update_hours as i64) * 3600
                            })
                    })
                    .map(|subscription| subscription.id.clone())
                    .collect()
            };
            for id in due {
                if let Err(error) = refresh_subscription(app.clone(), id.clone(), false).await {
                    let state = app.state::<AppState>();
                    state.push_log(&app, "warn", format!("自动更新订阅 {id} 失败: {error}"));
                    let mut store = state.store.write().await;
                    if let Some(entry) = store.subscriptions.iter_mut().find(|entry| entry.id == id) {
                        entry.last_error = Some(error);
                    }
                }
            }
        }
    });
}
