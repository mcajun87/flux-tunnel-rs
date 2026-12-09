use crate::model::{Node, RuleRow, RuleSet};
use crate::util::{sanitize_name, truncate_chars};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

pub const PROXY_GROUP: &str = "PROXY";

/// The Xray sidecar exposed to mihomo as a local socks upstream. Nodes routed to
/// Xray are not written as Clash proxies at all; they all map to this one entry
/// and the sidecar is re-pointed at the chosen node before the switch.
#[derive(Debug, Clone)]
pub struct XrayUpstream {
    pub tag: String,
    pub socks_port: u16,
    pub node_ids: std::collections::HashSet<u64>,
}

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
    /// Structured custom rules; rendered ahead of the legacy text lines.
    pub rule_rows: Vec<RuleRow>,
    /// 0 means every supported node.
    pub max_nodes: usize,
    /// `domain ip1 ip2` lines.
    pub dns_hosts: Vec<String>,
    /// Plain resolver for direct domains; empty keeps `dns_servers`.
    pub dns_direct: String,
    /// Optional remote resolver (DoH/DoT) used for non-CN domains.
    pub dns_remote: String,
    /// Plain-IP resolver used to bootstrap the resolver hostnames.
    pub dns_bootstrap: String,
    /// Answer no AAAA records.
    pub block_aaaa: bool,
    /// Fake-IP answers, only honoured while `tun_enable` is set.
    pub fake_ip: bool,
    pub fake_ip_range: String,
    /// Domains that must keep resolving for real.
    pub fake_ip_filter: Vec<String>,
    /// `bypass` | `blacklist` | `global`; see `generate_rules`.
    pub route_profile: String,
    /// Remote rule sets, rendered into `rule-providers` and referenced by
    /// `RULE-SET` rules ahead of the user's own rules.
    pub rule_sets: Vec<RuleSet>,
    /// `ipifnonmatch` | `asis`; `asis` appends `no-resolve` to ipcidr rules.
    pub rule_resolve: String,
    /// Reject ad domains through a built-in provider the engine keeps fresh on
    /// its own; no entry for this feed is ever exposed in the UI.
    pub block_ads: bool,
    pub xray: Option<XrayUpstream>,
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
            rule_rows: Vec::new(),
            max_nodes: 0,
            dns_hosts: Vec::new(),
            dns_direct: String::new(),
            dns_remote: String::new(),
            dns_bootstrap: String::new(),
            block_aaaa: false,
            fake_ip: true,
            fake_ip_range: "198.18.0.1/16".to_string(),
            fake_ip_filter: Vec::new(),
            route_profile: "bypass".to_string(),
            rule_sets: Vec::new(),
            rule_resolve: "ipifnonmatch".to_string(),
            block_ads: false,
            xray: None,
        }
    }
}

/// `domain ip1 ip2` (or `ip domain`) lines into the Clash `hosts` table.
fn parse_hosts(lines: &[String]) -> Map<String, Value> {
    let mut hosts = Map::new();
    for line in lines {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        // v2rayN writes `domain ip...`, a few guides write `ip domain`; the
        // token that carries letters is the domain either way.
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.len() < 2 {
            continue;
        }
        let Some(domain_index) = tokens
            .iter()
            .position(|token| token.contains(char::is_alphabetic))
        else {
            continue;
        };
        let domain = tokens[domain_index];
        let addresses: Vec<&str> = tokens
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != domain_index)
            .map(|(_, token)| *token)
            .collect();
        if domain.is_empty() || addresses.is_empty() {
            continue;
        }
        let list: Vec<Value> = addresses.iter().map(|ip| json!(ip)).collect();
        hosts.insert(domain.to_string(), Value::Array(list));
    }
    hosts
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
        if let Some(xray) = &opts.xray {
            if xray.node_ids.contains(&node.id) {
                mapping.insert(node.id, xray.tag.clone());
                continue;
            }
        }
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
    config.insert("mixed-port".to_string(), json!(opts.mixed_port));    config.insert("allow-lan".to_string(), json!(opts.allow_lan));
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
        "ipv6": opts.ipv6 && !opts.block_aaaa,
        "listen": "127.0.0.1:1053",
        "default-nameserver": ["223.5.5.5", "119.29.29.29"],
        "proxy-server-nameserver": ["223.5.5.5", "119.29.29.29"],
        "nameserver": opts.dns_servers,
    });
    if !opts.dns_bootstrap.trim().is_empty() {
        let bootstrap = json!([opts.dns_bootstrap.trim()]);
        dns["default-nameserver"] = bootstrap.clone();
        dns["proxy-server-nameserver"] = bootstrap;
    }
    if !opts.dns_direct.trim().is_empty() {
        dns["nameserver"] = json!([opts.dns_direct.trim()]);
    }
    if !opts.dns_remote.trim().is_empty() {
        // Opt-in only: an unreachable DoH endpoint here used to burn the full
        // timeout on every domestic lookup, so an empty value must keep the
        // simple resolver list above untouched.
        dns["fallback"] = json!([opts.dns_remote.trim()]);
        dns["fallback-filter"] = json!({ "geoip": true, "geoip-code": "CN" });
    }
    let hosts = parse_hosts(&opts.dns_hosts);
    if !hosts.is_empty() {
        dns["hosts"] = Value::Object(hosts);
    }
    if opts.tun_enable && opts.fake_ip {
        let range = opts.fake_ip_range.trim();
        dns["enhanced-mode"] = json!("fake-ip");
        dns["fake-ip-range"] = json!(if range.is_empty() { "198.18.0.1/16" } else { range });
        // Keep the built-in LAN/local bypasses even when the user edits the
        // list, otherwise router pages stop resolving inside TUN mode.
        let mut filter = vec![
            "*.lan".to_string(),
            "*.local".to_string(),
            "localhost.ptlogin2.qq.com".to_string(),
        ];
        for entry in &opts.fake_ip_filter {
            let entry = entry.trim();
            if !entry.is_empty() && !filter.iter().any(|known| known == entry) {
                filter.push(entry.to_string());
            }
        }
        dns["fake-ip-filter"] = json!(filter);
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

    let mut group_proxies: Vec<Value> = Vec::new();
    if let Some(xray) = &opts.xray {
        if !xray.node_ids.is_empty() {
            // All Xray-backed nodes share this single socks upstream; the
            // sidecar is repointed at the chosen node before the switch.
            proxies.push(json!({
                "name": xray.tag,
                "type": "socks5",
                "server": "127.0.0.1",
                "port": xray.socks_port,
                "udp": true,
            }));
            group_proxies.push(json!(xray.tag));
        }
    }
    config.insert("proxies".to_string(), Value::Array(proxies));
    group_proxies.extend(names.iter().map(|name| json!(name)));
    group_proxies.push(json!("DIRECT"));
    config.insert(
        "proxy-groups".to_string(),
        json!([{
            "name": PROXY_GROUP,
            "type": "select",
            "proxies": group_proxies,
        }]),
    );

    let has_proxy = group_proxies.len() > 1;
    let proxy_target = if has_proxy { PROXY_GROUP } else { "DIRECT" };
    let (providers, _, _) = rule_provider_section(opts, proxy_target);
    if !providers.is_empty() {
        config.insert("rule-providers".to_string(), Value::Object(providers));
    }
    let rules = generate_rules(opts, has_proxy);
    config.insert("rules".to_string(), json!(rules));

    (Value::Object(config), mapping)
}

/// Private ranges that must never be tunnelled, otherwise the engine cannot
/// reach its own controller and LAN discovery breaks.
fn local_rules() -> Vec<String> {
    vec![
        "DOMAIN-SUFFIX,local,DIRECT".to_string(),
        "IP-CIDR,127.0.0.0/8,DIRECT,no-resolve".to_string(),
        "IP-CIDR,10.0.0.0/8,DIRECT,no-resolve".to_string(),
        "IP-CIDR,172.16.0.0/12,DIRECT,no-resolve".to_string(),
        "IP-CIDR,192.168.0.0/16,DIRECT,no-resolve".to_string(),
        "IP-CIDR,100.64.0.0/10,DIRECT,no-resolve".to_string(),
        "IP-CIDR6,::1/128,DIRECT,no-resolve".to_string(),
    ]
}

/// Rules that keep the latency probe off the direct route: without them
/// gstatic/cloudflare resolve to a polluted CN address and get answered by
/// `GEOIP,CN,DIRECT`, so a probe would test the wrong path.
fn probe_rules() -> Vec<String> {
    vec![
        "DOMAIN-SUFFIX,gstatic.com,PROXY".to_string(),
        "DOMAIN-SUFFIX,google.com,PROXY".to_string(),
        "DOMAIN-SUFFIX,cloudflare.com,PROXY".to_string(),
        "DOMAIN-SUFFIX,github.com,PROXY".to_string(),
        "DOMAIN-SUFFIX,githubusercontent.com,PROXY".to_string(),
    ]
}

/// Render the structured custom rule table. Values are validated here because
/// a half typed row must never reach mihomo: it refuses to start on a rule it
/// cannot parse. `RAW` rows keep whatever the user typed (legacy escape hatch).
///
/// `layered` mirrors Xray's `IPIfNonMatch`: IP rules are emitted into `ip` so the
/// caller can place them after the domain rules, because in that strategy a
/// domain is only resolved once no domain rule matched. Without layering every
/// rule lands in `domain` and keeps the user's order, which is `IPOnDemand`
/// (resolve as soon as an IP rule is reached).
fn push_rule_rows(
    domain: &mut Vec<String>,
    ip: &mut Vec<String>,
    rows: &[RuleRow],
    no_resolve: bool,
    layered: bool,
) {
    for row in rows.iter().filter(|row| row.enabled) {
        let value = row.value.trim();
        if value.is_empty() {
            continue;
        }
        let kind = row.kind.trim().to_ascii_uppercase();
        if kind == "RAW" {
            if value.contains(',') && !value.starts_with('#') && !value.starts_with("//") {
                domain.push(value.to_string());
            }
            continue;
        }
        let kind_ok = matches!(
            kind.as_str(),
            "DOMAIN-SUFFIX"
                | "DOMAIN"
                | "DOMAIN-KEYWORD"
                | "IP-CIDR"
                | "IP-CIDR6"
                | "GEOIP"
                | "PROCESS-NAME"
        );
        let policy = row.policy.trim().to_ascii_uppercase();
        let policy_ok = matches!(policy.as_str(), "PROXY" | "DIRECT" | "REJECT");
        // A comma inside the value would silently swallow the policy field.
        if !kind_ok || !policy_ok || value.contains(',') {
            continue;
        }
        let is_ip = matches!(kind.as_str(), "IP-CIDR" | "IP-CIDR6" | "GEOIP");
        if matches!(kind.as_str(), "IP-CIDR" | "IP-CIDR6") && !value.contains('/') {
            continue;
        }
        if matches!(kind.as_str(), "IP-CIDR" | "IP-CIDR6") && no_resolve {
            domain.push(format!("{kind},{value},{policy},no-resolve"));
            continue;
        }
        let line = format!("{kind},{value},{policy}");
        if is_ip && layered {
            ip.push(line);
        } else {
            domain.push(line);
        }
    }
}

/// Append user rules verbatim; garbage lines are skipped rather than handed to
/// mihomo, which refuses to start on an unparsable rule.
fn push_custom_rules(rules: &mut Vec<String>, custom: &[String]) {
    for rule in custom {
        let rule = rule.trim();
        if rule.is_empty() || rule.starts_with('#') || rule.starts_with("//") || !rule.contains(',') {
            continue;
        }
        rules.push(rule.to_string());
    }
}

/// Normalize one rule set into something mihomo accepts. Returns `None` for
/// disabled entries and for anything that is not an http(s) URL, so a half
/// filled table in the UI can never stop the engine from starting.
fn active_rule_sets(opts: &EngineOptions) -> Vec<(String, &RuleSet)> {
    let mut used = std::collections::HashSet::new();
    let mut sets = Vec::new();
    for set in &opts.rule_sets {
        if !set.enabled {
            continue;
        }
        let url = set.url.trim();
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            continue;
        }
        let base: String = set
            .id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        let base = if base.is_empty() { "ruleset".to_string() } else { base };
        let mut key = format!("rs_{base}");
        let mut index = 1;
        while used.contains(&key) {
            index += 1;
            key = format!("rs_{base}{index}");
        }
        used.insert(key.clone());
        sets.push((key, set));
    }
    sets
}

fn rule_set_behavior(behavior: &str) -> &'static str {
    match behavior.trim().to_ascii_lowercase().as_str() {
        "ipcidr" => "ipcidr",
        "classical" => "classical",
        _ => "domain",
    }
}

fn rule_set_policy<'a>(policy: &'a str, proxy_target: &'a str) -> &'a str {
    match policy.trim().to_ascii_uppercase().as_str() {
        "DIRECT" => "DIRECT",
        "REJECT" => "REJECT",
        _ => proxy_target,
    }
}

/// Fixed upstream feed behind the single 广告拦截 switch. It is deliberately
/// not part of `rule_sets`: there is no UI entry, no user editable URL and no
/// per-row configuration, the engine refreshes it once a day by itself.
const ADS_PROVIDER_KEY: &str = "rs_ads";
const ADS_PROVIDER_URL: &str =
    "https://fastly.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/reject.txt";
const ADS_PROVIDER_INTERVAL_SECS: u64 = 86400;

/// `rule-providers` section plus the matching `RULE-SET` rules. Remote sets are
/// downloaded by mihomo itself into `rulesets/` next to the runtime config.
///
/// Returns `(providers, rules_in_user_order, ipcidr_rules)`. The third list is
/// the ipcidr subset in the same order, so `IPIfNonMatch` can push those
/// `RULE-SET` lines behind the domain ones the way Xray does in its second pass.
fn rule_provider_section(
    opts: &EngineOptions,
    proxy_target: &str,
) -> (Map<String, Value>, Vec<String>, Vec<String>) {
    let mut providers = Map::new();
    let mut rules = Vec::new();
    let mut ip_rules = Vec::new();
    for (key, set) in active_rule_sets(opts) {
        let behavior = rule_set_behavior(&set.behavior);
        let mut entry = Map::new();
        entry.insert("type".to_string(), json!("http"));
        entry.insert("behavior".to_string(), json!(behavior));
        entry.insert("url".to_string(), json!(set.url.trim()));
        entry.insert("path".to_string(), json!(format!("./rulesets/{key}.txt")));
        if set.interval_hours > 0 {
            entry.insert(
                "interval".to_string(),
                json!(u64::from(set.interval_hours) * 3600),
            );
        }
        providers.insert(key.clone(), Value::Object(entry));
        let policy = rule_set_policy(&set.policy, proxy_target);
        let no_resolve = opts.rule_resolve == "asis" && behavior == "ipcidr";
        let line = if no_resolve {
            format!("RULE-SET,{key},{policy},no-resolve")
        } else {
            format!("RULE-SET,{key},{policy}")
        };
        if behavior == "ipcidr" {
            ip_rules.push(line.clone());
        }
        rules.push(line);
    }
    if opts.block_ads && !providers.contains_key(ADS_PROVIDER_KEY) {
        let mut entry = Map::new();
        entry.insert("type".to_string(), json!("http"));
        entry.insert("behavior".to_string(), json!("domain"));
        entry.insert("url".to_string(), json!(ADS_PROVIDER_URL));
        entry.insert(
            "path".to_string(),
            json!(format!("./rulesets/{ADS_PROVIDER_KEY}.txt")),
        );
        entry.insert("interval".to_string(), json!(ADS_PROVIDER_INTERVAL_SECS));
        providers.insert(ADS_PROVIDER_KEY.to_string(), Value::Object(entry));
        rules.push(format!("RULE-SET,{ADS_PROVIDER_KEY},REJECT"));
    }
    (providers, rules, ip_rules)
}

/// Build the rule list for one of the v2rayN routing presets.
///
/// * `bypass` — V4-绕过大陆 (Whitelist): everything except CN goes through the
///   proxy, which is the historical behaviour of this app.
/// * `blacklist` — V4-黑名单: only the listed domains are proxied, the rest is
///   direct, so no `GEOIP,CN,DIRECT` is emitted.
/// * `global` — V4-全局: everything through the proxy except LAN/loopback.
///
/// Order is LAN/loopback → user rules → rule sets → probe exceptions → preset
/// tail, so a hand written rule always wins over an imported set.
/// 结构化规则表 + 旧文本规则，按依赖的解析策略排成两层。
///
/// * `AsIs` / `IPOnDemand`：保持用户顺序，IP 规则在该出现的位置解析。
/// * `IPIfNonMatch`：域名规则先跑完，IP 规则统一挪到后面，只有域名规则全不
///   命中时才会去解析——和 Xray 的 `IPIfNonMatch` 是同一套语义。
fn push_layered_rules(
    rules: &mut Vec<String>,
    opts: &EngineOptions,
    no_resolve: bool,
    set_rules: Vec<String>,
    set_ip_rules: Vec<String>,
) {
    let layered = opts.rule_resolve == "ipifnonmatch";
    let mut domain = Vec::new();
    let mut ip = Vec::new();
    push_rule_rows(&mut domain, &mut ip, &opts.rule_rows, no_resolve, layered);
    rules.extend(domain);
    // 旧文本规则无法安全分类，保持原位置。
    push_custom_rules(rules, &opts.custom_rules);
    if layered {
        // 域名规则先跑完：域名类规则集 + 探针例外也留在这层，IP 类集合与 IP 行一起挪后。
        let set_domain: Vec<String> = set_rules
            .iter()
            .filter(|line| !set_ip_rules.contains(line))
            .cloned()
            .collect();
        rules.extend(set_domain);
        rules.extend(probe_rules());
        rules.extend(ip);
        rules.extend(set_ip_rules);
    } else {
        rules.extend(ip);
        rules.extend(set_rules);
        rules.extend(probe_rules());
    }
}

fn generate_rules(opts: &EngineOptions, has_proxy: bool) -> Vec<String> {
    let mut rules = local_rules();
    let proxy_target = if has_proxy { PROXY_GROUP } else { "DIRECT" };
    let no_resolve = opts.rule_resolve == "asis";
    let (_, set_rules, set_ip_rules) = rule_provider_section(opts, proxy_target);
    match opts.route_profile.as_str() {
        "global" => {
            // v2rayN's 全局 preset sends everything through the proxy, so the
            // user table and rule sets are inert here; only LAN/loopback stays
            // direct so the controller and local tools keep working.
            rules.push(format!("MATCH,{proxy_target}"));
            return rules;
        }
        "blacklist" => {
            push_layered_rules(&mut rules, opts, no_resolve, set_rules, set_ip_rules);
            rules.push(format!("MATCH,{proxy_target}"));
        }
        _ => {
            push_layered_rules(&mut rules, opts, no_resolve, set_rules, set_ip_rules);
            rules.push("GEOIP,CN,DIRECT".to_string());
            rules.push(format!("MATCH,{proxy_target}"));
        }
    }
    rules
}

/// Rule count of each built-in route profile. v2rayN's 路由设置 table prints a
/// 数量 column next to every preset profile, so the UI needs the real number
/// instead of a hard coded guess.
pub fn route_profile_counts(
    rule_sets: &[RuleSet],
    custom_rules: &[String],
    rule_rows: &[RuleRow],
    block_ads: bool,
) -> Vec<(String, usize)> {
    ["bypass", "blacklist", "global"]
        .iter()
        .map(|profile| {
            let opts = EngineOptions {
                route_profile: (*profile).to_string(),
                rule_sets: rule_sets.to_vec(),
                custom_rules: custom_rules.to_vec(),
                rule_rows: rule_rows.to_vec(),
                block_ads,
                ..EngineOptions::default()
            };
            ((*profile).to_string(), generate_rules(&opts, true).len())
        })
        .collect()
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

    fn row(kind: &str, value: &str, policy: &str, enabled: bool) -> RuleRow {
        RuleRow {
            kind: kind.to_string(),
            value: value.to_string(),
            policy: policy.to_string(),
            note: String::new(),
            enabled,
        }
    }

    #[test]
    fn rule_rows_skip_disabled_and_broken_entries() {
        let opts = EngineOptions {
            route_profile: "bypass".to_string(),
            rule_rows: vec![
                row("DOMAIN-SUFFIX", "openai.com", "PROXY", true),
                row("DOMAIN", "off.com", "PROXY", false),
                row("DOMAIN", "bad,comma.com", "PROXY", true),
                row("IP-CIDR", "1.2.3.0/24", "DIRECT", true),
            ],
            ..EngineOptions::default()
        };
        let rules = generate_rules(&opts, true);
        assert!(rules.contains(&"DOMAIN-SUFFIX,openai.com,PROXY".to_string()));
        assert!(!rules.iter().any(|rule| rule.contains("off.com")));
        assert!(!rules.iter().any(|rule| rule.contains("bad,comma")));
        assert!(rules.contains(&"IP-CIDR,1.2.3.0/24,DIRECT".to_string()));
    }

    #[test]
    fn asis_appends_no_resolve_to_custom_ip_rows() {
        let opts = EngineOptions {
            route_profile: "bypass".to_string(),
            rule_resolve: "asis".to_string(),
            rule_rows: vec![row("IP-CIDR", "10.9.0.0/16", "DIRECT", true)],
            ..EngineOptions::default()
        };
        let rules = generate_rules(&opts, true);
        assert!(rules.contains(&"IP-CIDR,10.9.0.0/16,DIRECT,no-resolve".to_string()));
    }

    #[test]
    fn ip_if_non_match_layers_ipcidr_rule_sets_behind_domain_sets() {
        let set = |id: &str, behavior: &str| RuleSet {
            id: id.to_string(),
            alias: id.to_string(),
            url: format!("https://example.com/{id}.txt"),
            behavior: behavior.to_string(),
            policy: "DIRECT".to_string(),
            interval_hours: 0,
            enabled: true,
        };
        let sets = vec![set("ipfirst", "ipcidr"), set("domlast", "domain")];
        let opts = |resolve: &str| EngineOptions {
            route_profile: "bypass".to_string(),
            rule_resolve: resolve.to_string(),
            rule_sets: sets.clone(),
            ..EngineOptions::default()
        };
        let rules = generate_rules(&opts("ipifnonmatch"), true);
        let dom = rules.iter().position(|r| r.contains("domlast")).unwrap();
        let ip = rules.iter().position(|r| r.contains("ipfirst")).unwrap();
        assert!(dom < ip, "域名集合必须排在 ipcidr 集合之前：{rules:?}");

        let rules = generate_rules(&opts("ipondemand"), true);
        let ip = rules.iter().position(|r| r.contains("ipfirst")).unwrap();
        let dom = rules.iter().position(|r| r.contains("domlast")).unwrap();
        assert!(ip < dom, "IPOnDemand 必须保持导入顺序：{rules:?}");
    }

    #[test]
    fn ip_if_non_match_reorders_ip_rules_behind_domain_rules() {
        let rows = vec![
            row("DOMAIN", "first.com", "PROXY", true),
            row("IP-CIDR", "10.1.0.0/16", "DIRECT", true),
            row("DOMAIN-SUFFIX", "last.com", "REJECT", true),
        ];
        let ordered = EngineOptions {
            route_profile: "bypass".to_string(),
            rule_resolve: "ipifnonmatch".to_string(),
            rule_rows: rows.clone(),
            ..EngineOptions::default()
        };
        let as_is = EngineOptions {
            rule_resolve: "ipondemand".to_string(),
            rule_rows: rows,
            ..EngineOptions::default()
        };
        let rules = generate_rules(&ordered, true);
        let first = rules.iter().position(|r| r.contains("first.com")).unwrap();
        let last = rules.iter().position(|r| r.contains("last.com")).unwrap();
        let ip = rules.iter().position(|r| r.contains("10.1.0.0/16")).unwrap();
        assert!(first < last && last < ip, "域名规则必须排在 IP 规则之前：{rules:?}");

        let as_is_rules = generate_rules(&as_is, true);
        let ip2 = as_is_rules.iter().position(|r| r.contains("10.1.0.0/16")).unwrap();
        let last2 = as_is_rules.iter().position(|r| r.contains("last.com")).unwrap();
        assert!(ip2 < last2, "IPOnDemand 保持用户顺序：{as_is_rules:?}");
    }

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

    #[test]
    fn xray_nodes_share_one_socks_upstream() {
        let nodes = vec![node(1, "one"), node(2, "two")];
        let opts = EngineOptions {
            xray: Some(XrayUpstream {
                tag: "XRAY".to_string(),
                socks_port: 10809,
                node_ids: [2u64].into_iter().collect(),
            }),
            ..EngineOptions::default()
        };
        let (config, mapping) = build_engine_config(&nodes, &opts);
        assert_eq!(mapping[&1], "00000 one");
        assert_eq!(mapping[&2], "XRAY");
        let proxies = config["proxies"].as_array().unwrap();
        assert_eq!(proxies.len(), 2, "one clash proxy + one socks upstream");
        let socks = proxies
            .iter()
            .find(|proxy| proxy["name"] == "XRAY")
            .expect("socks upstream missing");
        assert_eq!(socks["type"], "socks5");
        assert_eq!(socks["port"], 10809);
        assert_eq!(
            config["proxy-groups"][0]["proxies"][0],
            json!("XRAY"),
            "the upstream must be selectable in the group"
        );
    }

    #[test]
    fn dns_hosts_accept_domain_first_and_ip_first() {
        let opts = EngineOptions {
            dns_hosts: vec![
                "example.com 1.2.3.4 5.6.7.8".to_string(),
                "9.9.9.9 other.com".to_string(),
                "# comment".to_string(),
                "broken".to_string(),
            ],
            ..EngineOptions::default()
        };
        let (config, _) = build_engine_config(&[], &opts);
        let hosts = &config["dns"]["hosts"];
        assert_eq!(hosts["example.com"][0], "1.2.3.4");
        assert_eq!(hosts["example.com"][1], "5.6.7.8");
        assert_eq!(hosts["other.com"][0], "9.9.9.9");
        assert!(hosts.get("broken").is_none());
    }

    #[test]
    fn bypass_profile_matches_cn_directly() {
        let rules = generate_rules(&EngineOptions::default(), true);
        assert_eq!(
            rules.last().unwrap(),
            "MATCH,PROXY",
            "whitelist mode falls through to the proxy"
        );
        assert!(rules.iter().any(|rule| rule == "GEOIP,CN,DIRECT"));
        assert!(rules.iter().any(|rule| rule.starts_with("DOMAIN-SUFFIX,gstatic.com")));
    }

    #[test]
    fn global_profile_drops_geolocation_rules() {
        let opts = EngineOptions {
            route_profile: "global".to_string(),
            custom_rules: vec!["DOMAIN,example.com,DIRECT".to_string()],
            ..EngineOptions::default()
        };
        let rules = generate_rules(&opts, true);
        assert_eq!(rules.last().unwrap(), "MATCH,PROXY");
        assert!(
            !rules.iter().any(|rule| rule.starts_with("GEOIP")),
            "global mode must not hand CN traffic back to direct"
        );
        assert!(
            !rules.iter().any(|rule| rule.contains("example.com")),
            "user rules are inert in global mode"
        );
        assert!(
            rules.iter().any(|rule| rule.contains("127.0.0.0/8")),
            "loopback must stay direct so the controller is reachable"
        );
    }

    #[test]
    fn blacklist_profile_keeps_local_rules_and_no_geoip() {
        let opts = EngineOptions {
            route_profile: "blacklist".to_string(),
            custom_rules: vec!["DOMAIN,example.com,PROXY".to_string()],
            ..EngineOptions::default()
        };
        let rules = generate_rules(&opts, true);
        assert_eq!(rules.last().unwrap(), "MATCH,PROXY");
        assert!(!rules.iter().any(|rule| rule.starts_with("GEOIP")));
    }

    #[test]
    fn single_node_group_targets_are_still_valid() {
        // With one supported proxy the group must not reference a name that
        // does not exist; the rules then point at DIRECT instead.
        let rules = generate_rules(&EngineOptions::default(), false);
        assert_eq!(rules.last().unwrap(), "MATCH,DIRECT");
    }
}
