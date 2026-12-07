use crate::model::Node;
use crate::util::{sanitize_name, truncate_chars};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

pub const PROXY_GROUP: &str = "PROXY";

#[derive(Debug, Clone)]
pub struct EngineOptions {
    pub mixed_port: u16,
    pub controller_port: u16,
    pub secret: String,
    pub mode: String,
    pub log_level: String,
    pub allow_lan: bool,
    pub tun_enable: bool,
    pub ipv6: bool,
    pub dns_servers: Vec<String>,
    pub custom_rules: Vec<String>,
    /// 0 means every supported node.
    pub max_nodes: usize,
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            mixed_port: 10808,
            controller_port: 9090,
            secret: "flux-tunnel".to_string(),
            mode: "rule".to_string(),
            log_level: "info".to_string(),
            allow_lan: false,
            tun_enable: false,
            ipv6: false,
            dns_servers: vec!["223.5.5.5".to_string(), "119.29.29.29".to_string()],
            custom_rules: Vec::new(),
            max_nodes: 0,
        }
    }
}

/// Build a complete Clash configuration understood by the bundled engine.
///
/// Returns the configuration and a map from node id to the generated engine
/// proxy name (which is unique even when subscriptions contain duplicate
/// display names).
pub fn build_engine_config(
    nodes: &[Node],
    opts: &EngineOptions,
) -> (Value, HashMap<u64, String>) {
    let limit = if opts.max_nodes == 0 {
        usize::MAX
    } else {
        opts.max_nodes
    };

    let mut proxies: Vec<Value> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut mapping: HashMap<u64, String> = HashMap::new();

    for node in nodes.iter().filter(|node| node.supported()).take(limit) {
        let Some(Value::Object(mut proxy)) = node.clash.clone() else {
            continue;
        };
        normalize_list_fields(&mut proxy);
        let index = proxies.len();
        let display = sanitize_name(&node.name);
        let display = if display.is_empty() {
            format!("{}:{}", node.server, node.port)
        } else {
            truncate_chars(&display, 60)
        };
        let engine_name = format!("{index:05} {display}");
        proxy.insert("name".to_string(), json!(engine_name));
        proxies.push(Value::Object(proxy));
        names.push(engine_name.clone());
        mapping.insert(node.id, engine_name);
    }

    let mut config = Map::new();
    config.insert("mixed-port".to_string(), json!(opts.mixed_port));
    config.insert("allow-lan".to_string(), json!(opts.allow_lan));
    config.insert(
        "bind-address".to_string(),
        json!(if opts.allow_lan { "*" } else { "127.0.0.1" }),
    );
    config.insert("mode".to_string(), json!(normalize_mode(&opts.mode)));
    config.insert("log-level".to_string(), json!(opts.log_level));
    config.insert(
        "external-controller".to_string(),
        json!(format!("127.0.0.1:{}", opts.controller_port)),
    );
    config.insert("secret".to_string(), json!(opts.secret));
    config.insert("ipv6".to_string(), json!(opts.ipv6));
    config.insert("unified-delay".to_string(), json!(true));
    config.insert("tcp-concurrent".to_string(), json!(true));
    config.insert(
        "profile".to_string(),
        json!({ "store-selected": true, "store-fake-ip": true }),
    );

    // Only domestic resolvers are used on purpose: the fallback DoH endpoints
    // (1.1.1.1 / 8.8.8.8) are unreachable from CN networks, so every domain the
    // upstream resolver answers with a CN address burned the full DoH timeout.
    // Proxy server hostnames get their own resolver so a node is never blocked
    // by the policy resolver.
    let mut dns = json!({
        "enable": true,
        "ipv6": opts.ipv6,
        "listen": "127.0.0.1:1053",
        "default-nameserver": ["223.5.5.5", "119.29.29.29"],
        "proxy-server-nameserver": ["223.5.5.5", "119.29.29.29"],
        "nameserver": opts.dns_servers,
    });
    if opts.tun_enable {
        dns["enhanced-mode"] = json!("fake-ip");
        dns["fake-ip-range"] = json!("198.18.0.1/16");
        dns["fake-ip-filter"] = json!(["*.lan", "*.local", "localhost.ptlogin2.qq.com"]);
    }
    config.insert("dns".to_string(), dns);

    if opts.tun_enable {
        config.insert(
            "tun".to_string(),
            json!({
                "enable": true,
                "stack": "gvisor",
                "auto-route": true,
                "auto-detect-interface": true,
                "dns-hijack": ["any:53"],
                "mtu": 9000,
            }),
        );
    } else {
        config.insert("tun".to_string(), json!({ "enable": false }));
    }

    config.insert("proxies".to_string(), Value::Array(proxies));

    let mut group_proxies: Vec<Value> = names.iter().map(|name| json!(name)).collect();
    group_proxies.push(json!("DIRECT"));
    config.insert(
        "proxy-groups".to_string(),
        json!([{
            "name": PROXY_GROUP,
            "type": "select",
            "proxies": group_proxies,
        }]),
    );

    let mut rules: Vec<String> = vec![
        "DOMAIN-SUFFIX,local,DIRECT".to_string(),
        "IP-CIDR,127.0.0.0/8,DIRECT,no-resolve".to_string(),
        "IP-CIDR,10.0.0.0/8,DIRECT,no-resolve".to_string(),
        "IP-CIDR,172.16.0.0/12,DIRECT,no-resolve".to_string(),
        "IP-CIDR,192.168.0.0/16,DIRECT,no-resolve".to_string(),
        "IP-CIDR,100.64.0.0/10,DIRECT,no-resolve".to_string(),
        "IP-CIDR6,::1/128,DIRECT,no-resolve".to_string(),
    ];
    // User rules sit above the built-in ones, the same way Clash Verge's
    // "prepend custom rules" does; otherwise GEOIP,CN,DIRECT would swallow any
    // user rule that targets a domestically hosted domain.
    for rule in &opts.custom_rules {
        let rule = rule.trim();
        if rule.is_empty() || rule.starts_with('#') || rule.starts_with("//") || !rule.contains(',') {
            continue;
        }
        rules.push(rule.to_string());
    }
    rules.extend([
        // Without these the latency probe target (gstatic/cloudflare) resolves
        // to a polluted CN address and would be answered by GEOIP,CN,DIRECT,
        // so the probe would measure the direct route instead of the node.
        "DOMAIN-SUFFIX,gstatic.com,PROXY".to_string(),
        "DOMAIN-SUFFIX,google.com,PROXY".to_string(),
        "DOMAIN-SUFFIX,cloudflare.com,PROXY".to_string(),
        "DOMAIN-SUFFIX,github.com,PROXY".to_string(),
        "DOMAIN-SUFFIX,githubusercontent.com,PROXY".to_string(),
        "GEOIP,CN,DIRECT".to_string(),
    ]);
    rules.push(if names.is_empty() {
        "MATCH,DIRECT".to_string()
    } else {
        format!("MATCH,{PROXY_GROUP}")
    });
    config.insert("rules".to_string(), json!(rules));

    (Value::Object(config), mapping)
}

/// The Clash/Mihomo schema requires these fields to be lists. Older stores
/// persisted them as comma separated strings, which Clash Verge rejects.
fn normalize_list_fields(proxy: &mut Map<String, Value>) {
    for key in ["alpn", "ports", "hysteria2-ports"] {
        let Some(Value::String(raw)) = proxy.get(key).cloned() else {
            continue;
        };
        let items: Vec<Value> = raw
            .split(',')
            .map(|item| item.trim())
            .filter(|item| !item.is_empty())
            .map(|item| json!(item))
            .collect();
        if items.is_empty() {
            proxy.remove(key);
        } else {
            proxy.insert(key.to_string(), Value::Array(items));
        }
    }
}

fn normalize_mode(mode: &str) -> &'static str {    match mode.to_ascii_lowercase().as_str() {
        "global" => "global",
        "direct" => "direct",
        _ => "rule",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Protocol;

    fn node(id: u64, name: &str) -> Node {
        Node {
            id,
            name: name.to_string(),
            protocol: Protocol::Trojan,
            server: "example.com".to_string(),
            port: 443,
            subscription_id: "sub".to_string(),
            country: Some("US".to_string()),
            latency_ms: None,
            speed_bps: None,
            favorite: false,
            clash: Some(json!({
                "name": name,
                "type": "trojan",
                "server": "example.com",
                "port": 443,
                "password": "pass",
            })),
            raw: String::new(),
            tag: String::new(),
        }
    }

    #[test]
    fn names_are_unique_and_mapped() {
        let nodes = vec![node(1, "same"), node(2, "same"), node(3, "other")];
        let (config, mapping) = build_engine_config(&nodes, &EngineOptions::default());
        let names = mapping.values().cloned().collect::<Vec<_>>();
        assert_eq!(names.len(), 3);
        assert_ne!(mapping[&1], mapping[&2]);
        assert_eq!(config["proxy-groups"][0]["name"], PROXY_GROUP);
        assert_eq!(
            config["rules"].as_array().unwrap().last().unwrap().as_str(),
            Some("MATCH,PROXY")
        );
        assert_eq!(config["proxies"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn empty_state_falls_back_to_direct() {
        let (config, _) = build_engine_config(&[], &EngineOptions::default());
        let rules = config["rules"].as_array().unwrap();
        assert_eq!(rules.last().unwrap(), "MATCH,DIRECT");
    }
}
