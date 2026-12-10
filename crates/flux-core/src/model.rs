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
    AnyTls,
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
            Protocol::AnyTls => "anytls",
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
            "anytls" => Protocol::AnyTls,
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

/// One remote rule set, rendered into mihomo's `rule-providers` section.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RuleSet {
    /// Stable key used both in `rule-providers` and in the `RULE-SET` rule.
    pub id: String,
    pub alias: String,
    pub url: String,
    /// `domain` | `ipcidr` | `classical`
    pub behavior: String,
    /// `PROXY` | `DIRECT` | `REJECT`
    pub policy: String,
    /// Refresh period in hours; 0 keeps the downloaded copy forever.
    pub interval_hours: u32,
    pub enabled: bool,
}

/// One row of the structured custom rule table (the v2rayN routing editor
/// keeps a table instead of a free text blob).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RuleRow {
    /// `DOMAIN-SUFFIX` | `DOMAIN` | `DOMAIN-KEYWORD` | `IP-CIDR` | `IP-CIDR6`
    /// | `GEOIP` | `PROCESS-NAME` | `RAW`
    pub kind: String,
    /// Domain / CIDR / region / process name; `RAW` keeps the whole rule line.
    pub value: String,
    /// `PROXY` | `DIRECT` | `REJECT`
    pub policy: String,
    /// Free text remark; never reaches mihomo.
    pub note: String,
    pub enabled: bool,
}

impl Default for RuleRow {
    fn default() -> Self {
        Self {
            kind: "DOMAIN-SUFFIX".to_string(),
            value: String::new(),
            policy: "PROXY".to_string(),
            note: String::new(),
            enabled: true,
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
    /// Structured counterpart of [`Self::custom_rules`]; rows take precedence
    /// and are rendered by `clash::push_rule_rows`.
    pub custom_rule_rows: Vec<RuleRow>,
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

    // ---- Multi-core (v2rayN style "Core 类型设置") ----
    /// Run the Xray sidecar so protocols it dials better can be routed to it.
    pub xray_enabled: bool,
    /// Explicit xray.exe path; empty means auto-detect next to the main engine.
    pub xray_path: String,
    /// Local socks port of the sidecar; 0 means "mixed_port + 1".
    pub xray_port: u16,
    /// protocol name -> `auto` | `mihomo` | `xray`.
    pub core_map: std::collections::BTreeMap<String, String>,

    // ---- DNS (v2rayN style "DNS 基础设置") ----
    /// Resolver used for domains that go out directly.
    pub dns_direct: String,
    /// Resolver used for proxied domains (DoH/DoT accepted).
    pub dns_remote: String,
    /// Plain-IP resolver used to look up the DoH/DoT hostnames above.
    pub dns_bootstrap: String,
    /// `domain ip1 ip2` lines, one per line.
    pub dns_hosts: Vec<String>,
    /// Answer no AAAA records; keeps IPv4-only nodes from timing out on IPv6.
    pub block_aaaa: bool,
    /// Hand out fake IPs to TUN traffic so the rule engine can match domains;
    /// only takes effect while TUN mode is on.
    pub fake_ip: bool,
    /// CIDR the fake addresses are taken from.
    pub fake_ip_range: String,
    /// Domains that must resolve for real, one pattern per line (`*.lan`).
    pub fake_ip_filter: Vec<String>,

    // ---- System proxy (v2rayN style "系统代理设置") ----
    /// ProxyOverride list; empty means the built-in local ranges.
    pub proxy_bypass: String,

    // ---- Smart selection ----
    /// `latency` picks the smallest delay, `speed` downloads through the
    /// fastest candidates and picks the highest throughput.
    pub smart_select: String,
    /// File used to measure download throughput for `smart_select = speed`.
    pub speed_test_url: String,

    // ---- Outbound pre-resolution ----
    /// Legacy switch kept so older stores keep working; `presolve_mode`
    /// supersedes it and `true` here is read as `hosts`.
    pub outbound_presolve: bool,
    /// `off` | `hosts` | `proxy-only`
    ///
    /// v2rayN exposes this as "Outbound 域名预解析方式"; `hosts` writes every
    /// resolved proxy host into `dns.hosts`, `proxy-only` resolves just the
    /// selected node so startup is not blocked by thousands of lookups.
    pub presolve_mode: String,

    // ---- Routing preset (v2rayN style "路由设置") ----
    /// `bypass` (V4-绕过大陆/Whitelist) | `blacklist` (V4-黑名单) | `global`
    pub route_profile: String,
    /// Remote rule sets rendered as mihomo `rule-providers` + `RULE-SET` rules.
    pub rule_sets: Vec<RuleSet>,
    /// `asis` | `ipifnonmatch` | `ipondemand`（对应 v2rayN 域名解析策略三档）
    /// `ipifnonmatch` (resolve on demand) | `asis` (never resolve, i.e. every
    /// ipcidr rule carries `no-resolve`)
    pub rule_resolve: String,
    /// Reject ad domains. The domain list is not user managed: it is a fixed
    /// upstream feed that the engine refreshes on its own, only the switch is
    /// exposed in the UI.
    pub block_ads: bool,

    // ---- System proxy mode (v2rayN style "系统代理设置") ----
    /// `off` | `auto` | `unchanged`
    pub system_proxy_mode: String,
    /// While TUN owns every packet the system proxy is switched off; this
    /// remembers the mode to put back when TUN is turned off again.
    pub tun_proxy_paused_mode: String,

    // ---- Diagnostics ----
    /// Persist panic / crash records locally; never uploaded.
    pub crash_dump: bool,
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
            custom_rule_rows: Vec::new(),
            test_url: "https://www.gstatic.com/generate_204".to_string(),
            test_timeout_ms: 5000,
            test_concurrency: 32,
            current_info_url: "https://www.cloudflare.com/cdn-cgi/trace".to_string(),
            max_engine_nodes: 0,
            theme: "light".to_string(),
            language: "zh".to_string(),
            subscription_interval_hours: 6,
            silent_start: false,
            xray_enabled: false,
            xray_path: String::new(),
            xray_port: 0,
            core_map: std::collections::BTreeMap::new(),
            dns_direct: "223.5.5.5".to_string(),
            dns_remote: String::new(),
            dns_bootstrap: "119.29.29.29".to_string(),
            dns_hosts: Vec::new(),
            block_aaaa: true,
            fake_ip: true,
            fake_ip_range: "198.18.0.1/16".to_string(),
            fake_ip_filter: vec![
                "*.lan".to_string(),
                "*.local".to_string(),
                "localhost.ptlogin2.qq.com".to_string(),
            ],
            proxy_bypass: String::new(),
            smart_select: "latency".to_string(),
            speed_test_url: "https://cachefly.cachefly.net/10mb.test".to_string(),
            presolve_mode: "off".to_string(),
            route_profile: "bypass".to_string(),
            rule_sets: Vec::new(),
            rule_resolve: "ipifnonmatch".to_string(),
            block_ads: false,
            system_proxy_mode: "off".to_string(),
            tun_proxy_paused_mode: String::new(),
            crash_dump: false,
            outbound_presolve: false,
        }
    }
}

impl Settings {
    /// Local socks port the Xray sidecar listens on.
    pub fn xray_socks_port(&self) -> u16 {
        let candidate = if self.xray_port == 0 {
            self.mixed_port.saturating_add(1)
        } else {
            self.xray_port
        };
        // Xray 占 socks 与 socks+1 两个端口，撞上混合端口会让 mihomo 起不来。
        if candidate == self.mixed_port || candidate.saturating_add(1) == self.mixed_port {
            return self.mixed_port.saturating_add(1);
        }
        candidate
    }

    /// Which core should dial this protocol, given the user's per-protocol map.
    /// `auto` keeps everything on mihomo (it covers every protocol below) and
    /// only falls back to Xray when mihomo cannot build the proxy at all.
    pub fn core_for(&self, protocol: &str, mihomo_capable: bool) -> CoreKind {
        let chosen = self
            .core_map
            .get(protocol)
            .map(|value| value.as_str())
            .unwrap_or("auto");
        match chosen {
            "xray" if self.xray_enabled && crate::xray_protocol::supported(protocol) => CoreKind::Xray,
            "mihomo" => CoreKind::Mihomo,
            _ => {
                if mihomo_capable {
                    CoreKind::Mihomo
                } else if self.xray_enabled && crate::xray_protocol::supported(protocol) {
                    CoreKind::Xray
                } else {
                    CoreKind::Mihomo
                }
            }
        }
    }

    /// Normalized outbound pre-resolution mode. The legacy boolean is honoured
    /// so a store written before this option existed keeps its behaviour.
    pub fn presolve(&self) -> &'static str {
        match self.presolve_mode.as_str() {
            "hosts" => "hosts",
            "proxy-only" => "proxy-only",
            "off" if self.outbound_presolve => "hosts",
            _ => "off",
        }
    }

    /// `bypass` | `blacklist` | `global`, defaulting to the v2rayN whitelist
    /// preset because that is what this app has always generated.
    pub fn route_profile(&self) -> &'static str {
        match self.route_profile.as_str() {
            "blacklist" => "blacklist",
            "global" => "global",
            _ => "bypass",
        }
    }

    /// Whether the system proxy should currently be pointing at the engine.
    /// `unchanged` keeps whatever the user had before the app touched it, which
    /// is why it must never be treated as "enabled".
    pub fn system_proxy_active(&self) -> bool {
        match self.system_proxy_mode.as_str() {
            "auto" => true,
            "off" => false,
            _ => self.system_proxy,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoreKind {
    Mihomo,
    Xray,
}

