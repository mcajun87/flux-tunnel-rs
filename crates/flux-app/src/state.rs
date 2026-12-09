use crate::engine::EngineManager;
use flux_core::{Node, Settings, Subscription};
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex as StdMutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

pub const DEFAULT_SUBSCRIPTION_URL: &str =
    "https://raw.githubusercontent.com/mcajun87/free-node-aggregator/main/sub/sub.txt";

#[derive(Debug, Clone, Serialize)]
pub struct LogLine {
    pub ts: i64,
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Store {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub subscriptions: Vec<Subscription>,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub selected_node: Option<u64>,
    #[serde(default)]
    pub favorite_ids: HashSet<u64>,
    /// Nodes that have been through a latency test at least once, dead ones
    /// included. Without it "已测" only counted reachable nodes, so a run over
    /// 200 nodes reported "已测 7 个".
    #[serde(default)]
    pub tested_ids: HashSet<u64>,
    /// Parsed nodes are persisted separately (nodes.json) because the list can
    /// be tens of thousands of entries long.
    #[serde(skip)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub installed_at: i64,
    #[serde(default)]
    pub initialized: bool,
    /// 0 = ids generated before the 53-bit migration.
    #[serde(default)]
    pub id_version: u32,
    /// Unix time of the last "检查更新" run, shown in the about panel.
    #[serde(default)]
    pub last_update_check: i64,
}

fn default_version() -> u32 {
    1
}

impl Default for Store {
    fn default() -> Self {
        Self {
            version: 1,
            subscriptions: Vec::new(),
            settings: Settings::default(),
            selected_node: None,
            favorite_ids: HashSet::new(),
            tested_ids: HashSet::new(),
            nodes: Vec::new(),
            installed_at: now_ts(),
            initialized: false,
            id_version: 0,
            last_update_check: 0,
        }
    }
}

impl Store {
    pub fn bootstrap(&mut self) {
        if self.installed_at == 0 {
            self.installed_at = now_ts();
        }
        if !self.initialized {
            self.initialized = true;
            if self.subscriptions.is_empty() {
                let mut subscription = Subscription::new("免费节点聚合", DEFAULT_SUBSCRIPTION_URL);
                subscription.auto_update_hours = self.settings.subscription_interval_hours.max(1);
                self.subscriptions.push(subscription);
            }
        }
    }

    pub fn apply_favorites(&mut self) {
        for node in &mut self.nodes {
            node.favorite = self.favorite_ids.contains(&node.id);
        }
    }

    pub fn stats(&self) -> StoreStats {
        let mut per_protocol: std::collections::BTreeMap<String, usize> = Default::default();
        let mut countries: HashSet<String> = HashSet::new();
        let mut supported = 0usize;
        let mut tested = 0usize;
        let mut alive = 0usize;
        for node in &self.nodes {
            *per_protocol
                .entry(node.protocol.as_str().to_string())
                .or_insert(0) += 1;
            if let Some(country) = &node.country {
                countries.insert(country.clone());
            }
            if node.supported() {
                supported += 1;
            }
            if node.latency_ms.is_some() || self.tested_ids.contains(&node.id) {
                tested += 1;
            }
            if let Some(latency) = node.latency_ms {
                if latency > 0 {
                    alive += 1;
                }
            }
        }
        StoreStats {
            total: self.nodes.len(),
            supported,
            tested,
            alive,
            favorites: self.favorite_ids.len(),
            subscriptions: self.subscriptions.len(),
            countries: countries.len(),
            per_protocol,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct StoreStats {
    pub total: usize,
    pub supported: usize,
    pub tested: usize,
    pub alive: usize,
    pub favorites: usize,
    pub subscriptions: usize,
    pub countries: usize,
    pub per_protocol: std::collections::BTreeMap<String, usize>,
}

pub struct Paths {
    pub data_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub config_file: PathBuf,
    pub store_file: PathBuf,
    pub nodes_file: PathBuf,
    pub log_file: PathBuf,
    pub resource_dir: Option<PathBuf>,
    pub exe_dir: PathBuf,
}

impl Paths {
    pub fn new(app: &AppHandle) -> anyhow::Result<Self> {
        let data_dir = app.path().app_data_dir()?;
        std::fs::create_dir_all(&data_dir)?;
        let runtime_dir = data_dir.join("runtime");
        std::fs::create_dir_all(&runtime_dir)?;
        let resource_dir = app.path().resource_dir().ok();
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| data_dir.clone());
        Ok(Self {
            config_file: runtime_dir.join("config.yaml"),
            log_file: data_dir.join("engine.log"),
            store_file: data_dir.join("store.json"),
            nodes_file: data_dir.join("nodes.json"),
            data_dir,
            runtime_dir,
            resource_dir,
            exe_dir,
        })
    }

    /// Locate the bundled proxy engine.
    pub fn resolve_engine(&self, configured: &str) -> Option<PathBuf> {
        let configured = configured.trim();
        if !configured.is_empty() {
            let path = PathBuf::from(configured);
            if path.is_file() {
                return Some(path);
            }
        }
        if let Ok(path) = std::env::var("FLUX_ENGINE_PATH") {
            let path = PathBuf::from(path);
            if path.is_file() {
                return Some(path);
            }
        }

        let names: &[&str] = if cfg!(windows) {
            &["mihomo.exe", "mihomo", "clash-rs.exe", "clash-rs"]
        } else {
            &["mihomo", "mihomo.exe", "clash-rs", "clash-rs.exe"]
        };
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Some(resource_dir) = &self.resource_dir {
            dirs.push(resource_dir.join("resources").join("engine"));
            dirs.push(resource_dir.join("engine"));
        }
        dirs.push(self.exe_dir.join("resources").join("engine"));
        dirs.push(self.exe_dir.join("engine"));
        dirs.push(self.exe_dir.clone());
        if let Ok(cwd) = std::env::current_dir() {
            dirs.push(cwd.join("resources").join("engine"));
            dirs.push(cwd.join("crates").join("flux-app").join("resources").join("engine"));
        }
        dirs.push(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("resources")
                .join("engine"),
        );

        for dir in dirs {
            for name in names {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        None
    }
}

pub struct AppState {
    pub paths: Paths,
    pub store: tokio::sync::RwLock<Store>,
    pub engine: tokio::sync::Mutex<EngineManager>,
    pub http: reqwest::Client,
    pub logs: StdMutex<VecDeque<LogLine>>,
    pub persist_lock: tokio::sync::Mutex<()>,
    pub boot_ts: i64,
    pub testing: std::sync::atomic::AtomicBool,
    pub cancel_tests: std::sync::atomic::AtomicBool,
    /// Node ids of the most recent test batch, so "select fastest" only ranks
    /// nodes that were actually tested now instead of stale old results.
    pub last_test_batch: StdMutex<HashSet<u64>>,
    pub close_to_tray: std::sync::atomic::AtomicBool,
    pub engine_pid: std::sync::atomic::AtomicU32,
    pub xray_pid: std::sync::atomic::AtomicU32,
}

impl AppState {
    pub fn new(paths: Paths, store: Store, http: reqwest::Client) -> Self {
        let close_to_tray = store.settings.close_to_tray;
        let mut logs = VecDeque::with_capacity(600);
        for line in load_tail_logs(&paths.log_file, 200) {
            logs.push_back(line);
        }
        Self {
            paths,
            store: tokio::sync::RwLock::new(store),
            engine: tokio::sync::Mutex::new(EngineManager::new()),
            http,
            logs: StdMutex::new(logs),
            persist_lock: tokio::sync::Mutex::new(()),
            boot_ts: now_ts(),
            testing: std::sync::atomic::AtomicBool::new(false),
            cancel_tests: std::sync::atomic::AtomicBool::new(false),
            last_test_batch: StdMutex::new(HashSet::new()),
            close_to_tray: std::sync::atomic::AtomicBool::new(close_to_tray),
            engine_pid: std::sync::atomic::AtomicU32::new(0),
            xray_pid: std::sync::atomic::AtomicU32::new(0),
        }
    }

    pub async fn persist(&self) -> anyhow::Result<()> {
        let _guard = self.persist_lock.lock().await;
        let (store_bytes, nodes_bytes) = {
            let store = self.store.read().await;
            (
                serde_json::to_vec_pretty(&*store)?,
                serde_json::to_vec(&store.nodes)?,
            )
        };
        tokio::fs::write(&self.paths.store_file, store_bytes).await?;
        tokio::fs::write(&self.paths.nodes_file, nodes_bytes).await?;
        Ok(())
    }

    pub async fn persist_store(&self) -> anyhow::Result<()> {
        let _guard = self.persist_lock.lock().await;
        let bytes = {
            let store = self.store.read().await;
            serde_json::to_vec_pretty(&*store)?
        };
        tokio::fs::write(&self.paths.store_file, bytes).await?;
        Ok(())
    }

    pub fn push_log(&self, app: &AppHandle, level: &str, message: impl Into<String>) {
        let message = message.into();
        let line = LogLine {
            ts: now_ts(),
            level: level.to_string(),
            message: message.clone(),
        };
        if let Ok(mut logs) = self.logs.lock() {
            logs.push_back(line.clone());
            while logs.len() > 600 {
                logs.pop_front();
            }
            let path = &self.paths.log_file;
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .ok();
            // mihomo at info level prints one line per connection, so this file
            // grows by megabytes per hour; keep it bounded at 8 MB.
            let too_big = file
                .as_ref()
                .and_then(|handle| handle.metadata().ok())
                .map(|meta| meta.len() > 8 * 1024 * 1024)
                .unwrap_or(false);
            if too_big {
                drop(file);
                let old = path.with_extension("log.1");
                let _ = std::fs::remove_file(&old);
                let _ = std::fs::rename(path, &old);
                file = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                    .ok();
            }
            if let Some(mut handle) = file {
                use std::io::Write;
                let _ = writeln!(
                    handle,
                    "{} [{}] {}",
                    chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
                    level.to_uppercase(),
                    message
                );
            }
        }
        let _ = app.emit("log", line);
    }

    pub fn recent_logs(&self, limit: usize) -> Vec<LogLine> {
        let Ok(logs) = self.logs.lock() else {
            return Vec::new();
        };
        let skip = logs.len().saturating_sub(limit);
        logs.iter().skip(skip).cloned().collect()
    }
}

/// Replays the tail of the log file so the log page is not empty right after
/// a restart. Lines are written as `2026-12-07 20:46:09 [INFO] message`.
fn load_tail_logs(path: &Path, limit: usize) -> Vec<LogLine> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut lines: Vec<LogLine> = Vec::new();
    for raw in text.lines() {
        let raw = raw.trim_end();
        if raw.is_empty() {
            continue;
        }
        let (ts, rest) = match raw.split_once(" [") {
            Some((stamp, rest)) => {
                let ts = chrono::NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d %H:%M:%S")
                    .map(|value| value.and_utc().timestamp() + 8 * 3600)
                    .unwrap_or(0);
                (ts, rest)
            }
            None => (0, raw),
        };
        let (level, message) = match rest.split_once("] ") {
            Some((level, message)) => (level.to_ascii_lowercase(), message),
            None => ("info".to_string(), rest),
        };
        lines.push(LogLine {
            ts,
            level,
            message: message.to_string(),
        });
        if lines.len() > limit * 2 {
            let drop = lines.len() - limit;
            lines.drain(0..drop);
        }
    }
    if lines.len() > limit {
        let drop = lines.len() - limit;
        lines.drain(0..drop);
    }
    lines
}

pub fn load_store(paths: &Paths) -> Store {    let mut store = std::fs::read_to_string(&paths.store_file)
        .ok()
        .and_then(|text| serde_json::from_str::<Store>(&text).ok())
        .unwrap_or_default();
    if let Ok(text) = std::fs::read_to_string(&paths.nodes_file) {
        if let Ok(nodes) = serde_json::from_str::<Vec<Node>>(&text) {
            store.nodes = nodes;
        }
    }
    migrate_node_ids(&mut store);
    // Migrate the old defaults once, so existing installs pick up the new
    // mixed port and HTTPS test URL.
    if store.settings.mixed_port == 7890 {
        store.settings.mixed_port = 10808;
    }
    if store.settings.test_url == "http://www.gstatic.com/generate_204" {
        store.settings.test_url = "https://www.gstatic.com/generate_204".to_string();
    }
    // `speed.cloudflare.com/meta` answers 403 `{}` through most free nodes;
    // Cloudflare's plain `cdn-cgi/trace` gives `ip=` plus `loc=`.
    if store.settings.current_info_url.contains("speed.cloudflare.com/meta") {
        store.settings.current_info_url = "https://www.cloudflare.com/cdn-cgi/trace".to_string();
    }
    store.apply_favorites();
    store.bootstrap();
    store
}

/// Recompute legacy 64-bit ids with the 53-bit hash used by the UI. Without
/// this, every id above 2^53 is rounded by JavaScript and engine lookups fail.
fn migrate_node_ids(store: &mut Store) {
    if store.id_version >= 1 {
        return;
    }
    let mut mapping = std::collections::HashMap::new();
    for node in &mut store.nodes {
        if let Ok(parsed) = flux_core::parser::parse_uri(&node.raw) {
            let new_id = flux_core::util::stable_id(&parsed.fingerprint);
            if new_id != node.id {
                mapping.insert(node.id, new_id);
                node.id = new_id;
            }
        }
    }
    if let Some(selected) = store.selected_node {
        if let Some(new_id) = mapping.get(&selected) {
            store.selected_node = Some(*new_id);
        }
    }
    store.favorite_ids = store
        .favorite_ids
        .iter()
        .map(|id| mapping.get(id).copied().unwrap_or(*id))
        .collect();
    store.id_version = 1;
}

pub fn now_ts() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

use tauri::Emitter;
