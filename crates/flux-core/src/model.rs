use serde::{Deserialize, Serialize};

/// Transport protocol of a proxy node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    Shadowsocks,
    Ssr,
    Vmess,
    Vless,
    Trojan,
    Hysteria2,
    Tuic,
    Wireguard,
    Socks5,
    Http,
    Unknown,
}

impl Protocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Protocol::Shadowsocks => "ss",
            Protocol::Ssr => "ssr",
            Protocol::Vmess => "vmess",
            Protocol::Vless => "vless",
            Protocol::Trojan => "trojan",
            Protocol::Hysteria2 => "hysteria2",
            Protocol::Tuic => "tuic",
            Protocol::Wireguard => "wireguard",
            Protocol::Socks5 => "socks5",
            Protocol::Http => "http",
            Protocol::Unknown => "unknown",
        }
    }

    pub fn from_scheme(scheme: &str) -> Protocol {
        match scheme.to_ascii_lowercase().as_str() {
            "ss" => Protocol::Shadowsocks,
            "ssr" => Protocol::Ssr,
            "vmess" => Protocol::Vmess,
            "vless" => Protocol::Vless,
            "trojan" => Protocol::Trojan,
            "hysteria2" | "hy2" => Protocol::Hysteria2,
            "tuic" => Protocol::Tuic,
            "wireguard" | "wg" => Protocol::Wireguard,
            "socks5" | "socks" => Protocol::Socks5,
            "http" | "https" => Protocol::Http,
            _ => Protocol::Unknown,
        }
    }

    /// Whether the bundled Rust engine can actually dial this protocol.
    pub fn engine_supported(self) -> bool {
        !matches!(self, Protocol::Ssr | Protocol::Http | Protocol::Unknown)
    }
}

/// A single proxy node, ready to be written into an engine configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    /// Stable 64-bit identity derived from protocol/address/credential.
    pub id: u64,
    pub name: String,
    pub protocol: Protocol,
    pub server: String,
    pub port: u16,
    #[serde(default)]
    pub subscription_id: String,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub latency_ms: Option<u32>,
    #[serde(default)]
    pub speed_bps: Option<u64>,
    #[serde(default)]
    pub favorite: bool,
    /// Clash proxy object. `None` for protocols the Rust engine cannot dial.
    #[serde(default)]
    pub clash: Option<serde_json::Value>,
    /// Original URI, kept for export / diagnostics.
    #[serde(default)]
    pub raw: String,
    /// Optional grouping tag taken from the subscription (e.g. provider name).
    #[serde(default)]
    pub tag: String,
}

impl Node {
    pub fn supported(&self) -> bool {
        self.protocol.engine_supported() && self.clash.is_some()
    }
}

/// A subscription source.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Subscription {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_interval")]
    pub auto_update_hours: u32,
    #[serde(default)]
    pub last_updated: Option<i64>,
    #[serde(default)]
    pub node_count: usize,
    #[serde(default)]
    pub last_error: Option<String>,
    /// `remote`, `file` or `builtin`.
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(default)]
    pub user_agent: String,
}

fn default_true() -> bool {
    true
}

fn default_interval() -> u32 {
    6
}

fn default_source() -> String {
    "remote".to_string()
}

impl Subscription {
    pub fn new(name: impl Into<String>, url: impl Into<String>) -> Self {
        let url = url.into();
        let id = crate::util::stable_id(&url);
        Self {
            id: format!("sub-{id:016x}"),
            name: name.into(),
            url,
            enabled: true,
            auto_update_hours: 6,
            last_updated: None,
            node_count: 0,
            last_error: None,
            source: "remote".to_string(),
            user_agent: String::new(),
        }
    }
}

/// Persistent application settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub mixed_port: u16,
    pub controller_port: u16,
    pub secret: String,
    pub allow_lan: bool,
    /// rule | global | direct
    pub mode: String,
    pub log_level: String,
    pub tun_enable: bool,
    pub ipv6: bool,
    pub dns_servers: Vec<String>,
    /// Whether the Windows system proxy is enabled.
    pub system_proxy: bool,
    pub auto_connect: bool,
    pub auto_launch: bool,
    pub close_to_tray: bool,
    /// Explicit engine binary path; empty means auto-detect.
    pub engine_path: String,
    pub custom_rules: Vec<String>,
    pub test_url: String,
    pub test_timeout_ms: u64,
    pub test_concurrency: usize,
    /// Endpoint used to show the real exit IP of the selected node.
    pub current_info_url: String,
    /// 0 = load every parsed node into the engine.
    pub max_engine_nodes: usize,
    /// dark | light
    pub theme: String,
    /// zh | en
    pub language: String,
    pub subscription_interval_hours: u32,
    pub silent_start: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mixed_port: 10808,
            controller_port: 9090,
            secret: "flux-tunnel".to_string(),
            allow_lan: false,
            mode: "rule".to_string(),
            log_level: "info".to_string(),
            tun_enable: false,
            ipv6: false,
            dns_servers: vec!["223.5.5.5".to_string(), "119.29.29.29".to_string()],
            system_proxy: false,
            auto_connect: true,
            auto_launch: false,
            close_to_tray: true,
            engine_path: String::new(),
            custom_rules: Vec::new(),
            test_url: "https://www.gstatic.com/generate_204".to_string(),
            test_timeout_ms: 5000,
            test_concurrency: 32,
            current_info_url: "https://www.cloudflare.com/cdn-cgi/trace".to_string(),
            max_engine_nodes: 0,
            theme: "dark".to_string(),
            language: "zh".to_string(),
            subscription_interval_hours: 6,
            silent_start: false,
        }
    }
}

