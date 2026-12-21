//! Persistent state: paths, settings store (`store.json`) and parsed node cache
//! (`nodes.json`). Everything lives in the per-user config directory.

use flux_core::{Node, Settings, Subscription};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const APP_NAME: &str = "FluxTunnel";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_SUB_URL: &str =
    "https://raw.githubusercontent.com/mcajun87/free-node-aggregator/main/sub/sub.txt";

pub struct Paths {
    pub config_dir: PathBuf,
    pub runtime_dir: PathBuf,
}

impl Paths {
    pub fn new() -> Self {
        let base = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("fluxtunnel-native");
        let runtime_dir = base.join("runtime");
        let _ = std::fs::create_dir_all(&runtime_dir);
        Self {
            config_dir: base,
            runtime_dir,
        }
    }

    pub fn store_file(&self) -> PathBuf {
        self.config_dir.join("store.json")
    }

    pub fn nodes_file(&self) -> PathBuf {
        self.config_dir.join("nodes.json")
    }

    pub fn proxy_backup_file(&self) -> PathBuf {
        self.config_dir.join("proxy_backup.txt")
    }

    pub fn exe_dir() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."))
    }

    fn engine_names() -> &'static [&'static str] {
        if cfg!(windows) {
            &["mihomo.exe", "clash-meta.exe", "clash.exe"]
        } else {
            &["mihomo", "clash-meta", "clash"]
        }
    }

    /// Locate the bundled mihomo binary. Order: env override → next to the
    /// executable → app data → /usr/lib/fluxtunnel (deb) → PATH.
    pub fn find_engine(&self) -> Option<PathBuf> {
        if let Ok(p) = std::env::var("FLUXTUNNEL_ENGINE") {
            let path = PathBuf::from(p);
            if path.is_file() {
                return Some(path);
            }
        }
        let exe_dir = Self::exe_dir();
        let mut dirs: Vec<PathBuf> = vec![
            exe_dir.clone(),
            exe_dir.join("engine"),
            exe_dir.join("resources").join("engine"),
            exe_dir.join("..").join("resources").join("engine"),
            self.config_dir.join("engine"),
        ];
        if !cfg!(windows) {
            dirs.push(PathBuf::from("/usr/lib/fluxtunnel"));
            dirs.push(PathBuf::from("/usr/lib/fluxtunnel/engine"));
            dirs.push(PathBuf::from("/opt/fluxtunnel"));
        }
        for dir in &dirs {
            for name in Self::engine_names() {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        // PATH lookup
        for name in Self::engine_names() {
            if let Ok(paths) = std::env::var("PATH") {
                for dir in std::env::split_paths(&paths) {
                    let candidate = dir.join(name);
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
        None
    }

    /// Candidate locations of Country.mmdb shipped beside the engine / app.
    pub fn geoip_candidates(&self) -> Vec<PathBuf> {
        let exe_dir = Self::exe_dir();
        let mut list = vec![
            exe_dir.join("Country.mmdb"),
            exe_dir.join("engine").join("Country.mmdb"),
            exe_dir
                .join("resources")
                .join("engine")
                .join("Country.mmdb"),
            exe_dir
                .join("..")
                .join("resources")
                .join("engine")
                .join("Country.mmdb"),
            self.config_dir.join("Country.mmdb"),
            self.config_dir.join("engine").join("Country.mmdb"),
            // development tree
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("flux-app")
                .join("resources")
                .join("engine")
                .join("Country.mmdb"),
        ];
        if !cfg!(windows) {
            list.push(PathBuf::from("/usr/lib/fluxtunnel/Country.mmdb"));
        }
        list
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    pub settings: Settings,
    pub subscriptions: Vec<Subscription>,
    pub selected: Option<u64>,
    pub favorites: Vec<u64>,
}

impl Default for Store {
    fn default() -> Self {
        let mut settings = Settings::default();
        settings.system_proxy_mode = "off".to_string();
        settings.theme = "light".to_string();
        // Same defaults as Android 0.1.20.
        settings.test_url = "https://www.gstatic.com/generate_204".to_string();
        settings.current_info_url = "https://speed.cloudflare.com/meta".to_string();
        Self {
            settings,
            subscriptions: vec![Subscription::new("免费节点聚合", DEFAULT_SUB_URL)],
            selected: None,
            favorites: Vec::new(),
        }
    }
}

pub fn load_store(paths: &Paths) -> Store {
    std::fs::read_to_string(paths.store_file())
        .ok()
        .and_then(|text| serde_json::from_str::<Store>(&text).ok())
        .unwrap_or_default()
}

pub fn save_store(paths: &Paths, store: &Store) {
    let _ = std::fs::create_dir_all(&paths.config_dir);
    if let Ok(text) = serde_json::to_string_pretty(store) {
        let _ = std::fs::write(paths.store_file(), text);
    }
}

pub fn load_nodes(paths: &Paths) -> Vec<Node> {
    let path = paths.nodes_file();
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(nodes) = serde_json::from_str::<Vec<Node>>(&text) {
            return nodes;
        }
    }
    // 首次启动没有缓存：先用随包的迷你节点，保证界面不是空的
    let body = include_str!("../assets/sub-mini.txt");
    let outcome = flux_core::parse_subscription(body, "builtin");
    outcome.nodes
}

pub fn save_nodes(paths: &Paths, nodes: &[Node]) {
    let _ = std::fs::create_dir_all(&paths.config_dir);
    if let Ok(text) = serde_json::to_string(nodes) {
        let _ = std::fs::write(paths.nodes_file(), text);
    }
}