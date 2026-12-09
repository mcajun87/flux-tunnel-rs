//! FluxTunnel mobile shell.
//!
//! First milestone: subscription management + node list on Android, with a
//! bundled node set so a fresh install already has something to show. The
//! VPN/TUN engine layer (VpnService + mihomo) is not part of this build yet.

use std::path::PathBuf;
use std::sync::Mutex;

use flux_core::{parse_subscription, Node, Subscription};
use serde::{Deserialize, Serialize};
use tauri::Manager;

const BUILTIN: &str = include_str!("../assets/sub-mini.txt");
const BUILTIN_ID: &str = "builtin";
const BUILTIN_NAME: &str = "内置节点";
const UA: &str = "FluxTunnel/0.1.14 (Android)";

#[derive(Default, Serialize, Deserialize)]
struct Persisted {
    subs: Vec<Subscription>,
    nodes: Vec<Node>,
}

struct AppState {
    inner: Mutex<Persisted>,
}

#[derive(Serialize)]
struct SubView {
    id: String,
    name: String,
    url: String,
    node_count: usize,
    source: String,
    last_updated: Option<i64>,
    last_error: Option<String>,
}

#[derive(Serialize)]
struct Snapshot {
    subs: Vec<SubView>,
    node_total: usize,
    alive_note: String,
}

fn view(subs: &[Subscription]) -> Snapshot {
    let mut out = Vec::new();
    let mut total = 0usize;
    for s in subs {
        out.push(SubView {
            id: s.id.clone(),
            name: s.name.clone(),
            url: s.url.clone(),
            node_count: s.node_count,
            source: s.source.clone(),
            last_updated: s.last_updated,
            last_error: s.last_error.clone(),
        });
        total += s.node_count;
    }
    Snapshot {
        subs: out,
        node_total: total,
        alive_note: "本版仅管理节点，VPN 接管将在下一版接入".into(),
    }
}

fn data_dir(app: &tauri::AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
}

fn store_path(app: &tauri::AppHandle) -> PathBuf {
    data_dir(app).join("mobile-store.json")
}

fn save(app: &tauri::AppHandle, data: &Persisted) {
    let path = store_path(app);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string(data) {
        let _ = std::fs::write(path, text);
    }
}

fn seed_builtin(data: &mut Persisted) {
    let mut sub = Subscription::new(BUILTIN_NAME, "builtin://sub-mini");
    sub.id = BUILTIN_ID.to_string();
    sub.source = "builtin".into();
    let mut outcome = parse_subscription(BUILTIN, BUILTIN_ID);
    for node in &mut outcome.nodes {
        node.subscription_id = BUILTIN_ID.into();
    }
    sub.node_count = outcome.nodes.len();
    sub.last_updated = Some(chrono::Utc::now().timestamp());
    data.nodes.retain(|n| n.subscription_id != BUILTIN_ID);
    data.nodes.extend(outcome.nodes);
    data.subs.retain(|s| s.id != BUILTIN_ID);
    data.subs.insert(0, sub);
}

fn nodes_for(data: &mut Persisted, id: &str) -> Vec<Node> {
    data.nodes
        .iter()
        .filter(|n| n.subscription_id == id)
        .cloned()
        .collect()
}

#[tauri::command]
fn snapshot(app: tauri::AppHandle, state: tauri::State<'_, AppState>) -> Snapshot {
    let mut guard = state.inner.lock().unwrap();
    if !guard.subs.iter().any(|s| s.id == BUILTIN_ID) {
        seed_builtin(&mut guard);
        let copy = Persisted {
            subs: guard.subs.clone(),
            nodes: guard.nodes.clone(),
        };
        drop(guard);
        save(&app, &copy);
        guard = state.inner.lock().unwrap();
        return view(&guard.subs);
    }
    view(&guard.subs)
}

#[tauri::command]
fn list_nodes(
    state: tauri::State<'_, AppState>,
    sub_id: Option<String>,
    search: Option<String>,
    limit: Option<usize>,
) -> Vec<Node> {
    let guard = state.inner.lock().unwrap();
    let needle = search.unwrap_or_default().to_lowercase();
    let wanted = sub_id.unwrap_or_default();
    let cap = limit.unwrap_or(300);
    guard
        .nodes
        .iter()
        .filter(|n| wanted.is_empty() || n.subscription_id == wanted)
        .filter(|n| {
            needle.is_empty()
                || n.name.to_lowercase().contains(&needle)
                || n.server.to_lowercase().contains(&needle)
        })
        .take(cap)
        .cloned()
        .collect()
}

async fn fetch(url: &str) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .user_agent(UA)
        .timeout(std::time::Duration::from_secs(45))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client.get(url).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    resp.text().await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_subscription(
    app: tauri::AppHandle,
    name: String,
    url: String,
) -> Result<Snapshot, String> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("只支持 http(s) 订阅链接".into());
    }
    let body = fetch(&url).await?;
    let state = app.state::<AppState>();
    let mut guard = state.inner.lock().unwrap();
    let id = format!("sub-{}", url.len() as u64 ^ body.len() as u64);
    let mut sub = Subscription::new(if name.trim().is_empty() { "新订阅".to_string() } else { name }, url.clone());
    sub.id = id.clone();
    sub.source = "remote".into();
    let mut outcome = parse_subscription(&body, &id);
    for node in &mut outcome.nodes {
        node.subscription_id = id.clone();
    }
    sub.node_count = outcome.nodes.len();
    sub.last_updated = Some(chrono::Utc::now().timestamp());
    guard.nodes.retain(|n| n.subscription_id != id);
    guard.nodes.extend(outcome.nodes);
    guard.subs.retain(|s| s.id != id);
    guard.subs.push(sub);
    let copy = Persisted { subs: guard.subs.clone(), nodes: guard.nodes.clone() };
    let snap = view(&guard.subs);
    drop(guard);
    save(&app, &copy);
    Ok(snap)
}

#[tauri::command]
async fn refresh_subscription(
    app: tauri::AppHandle,
    id: String,
) -> Result<Snapshot, String> {
    let state = app.state::<AppState>();
    let url = {
        let guard = state.inner.lock().unwrap();
        guard
            .subs
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.url.clone())
            .ok_or_else(|| "订阅不存在".to_string())?
    };
    if url.starts_with("builtin://") {
        let mut guard = state.inner.lock().unwrap();
        seed_builtin(&mut guard);
        let snap = view(&guard.subs);
        let copy = Persisted { subs: guard.subs.clone(), nodes: guard.nodes.clone() };
        drop(guard);
        save(&app, &copy);
        return Ok(snap);
    }
    let body = fetch(&url).await?;
    let mut outcome = parse_subscription(&body, &id);
    let mut guard = state.inner.lock().unwrap();
    guard.nodes.retain(|n| n.subscription_id != id);
    let count = outcome.nodes.len();
    for node in &mut outcome.nodes {
        node.subscription_id = id.clone();
    }
    guard.nodes.extend(outcome.nodes);
    if let Some(sub) = guard.subs.iter_mut().find(|s| s.id == id) {
        sub.node_count = count;
        sub.last_updated = Some(chrono::Utc::now().timestamp());
        sub.last_error = None;
    }
    let snap = view(&guard.subs);
    let copy = Persisted { subs: guard.subs.clone(), nodes: guard.nodes.clone() };
    drop(guard);
    save(&app, &copy);
    Ok(snap)
}

#[tauri::command]
fn remove_subscription(app: tauri::AppHandle, state: tauri::State<'_, AppState>, id: String) -> Snapshot {
    let mut guard = state.inner.lock().unwrap();
    if id == BUILTIN_ID {
        return view(&guard.subs);
    }
    guard.subs.retain(|s| s.id != id);
    guard.nodes.retain(|n| n.subscription_id != id);
    let snap = view(&guard.subs);
    let copy = Persisted { subs: guard.subs.clone(), nodes: guard.nodes.clone() };
    drop(guard);
    save(&app, &copy);
    snap
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let path = store_path(&app.handle().clone());
            let mut persisted = std::fs::read_to_string(&path)
                .ok()
                .and_then(|t| serde_json::from_str::<Persisted>(&t).ok())
                .unwrap_or_default();
            if !persisted.subs.iter().any(|s| s.id == BUILTIN_ID) {
                seed_builtin(&mut persisted);
            }
            app.manage(AppState {
                inner: Mutex::new(persisted),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            list_nodes,
            add_subscription,
            refresh_subscription,
            remove_subscription
        ])
        .run(tauri::generate_context!())
        .expect("error while running FluxTunnel mobile");
}
