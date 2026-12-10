use crate::model::{Node, Protocol};
use crate::util::*;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub enum ParseError {
    #[error("unsupported scheme")]
    Unsupported,
    #[error("invalid uri")]
    Invalid,
    #[error("missing field {0}")]
    Missing(&'static str),
    #[error("decode error")]
    Decode,
}

pub struct ParsedNode {
    pub name: String,
    pub protocol: Protocol,
    pub server: String,
    pub port: u16,
    pub raw: String,
    pub clash: Option<Value>,
    pub fingerprint: String,
}

pub struct ParseOutcome {
    pub nodes: Vec<Node>,
    pub errors: BTreeMap<String, usize>,
    pub total: usize,
    pub duplicates: usize,
}

pub fn parse_subscription(body: &str, subscription_id: &str) -> ParseOutcome {
    let text = decode_subscription_body(body);
    if looks_like_clash_yaml(&text) {
        return parse_clash_yaml(&text, subscription_id);
    }
    let mut nodes = Vec::new();
    let mut errors: BTreeMap<String, usize> = BTreeMap::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut total = 0usize;
    let mut duplicates = 0usize;

    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        total += 1;
        let scheme = line
            .split_once("://")
            .map(|(s, _)| s.to_ascii_lowercase())
            .unwrap_or_else(|| "unknown".to_string());
        match parse_uri(line) {
            Ok(parsed) => {
                if !seen.insert(parsed.fingerprint.clone()) {
                    duplicates += 1;
                    continue;
                }
                let name = if parsed.name.trim().is_empty() {
                    format!("{}:{}", parsed.server, parsed.port)
                } else {
                    parsed.name
                };
                let name = sanitize_name(&name);
                let country = country_from_name(&name);
                nodes.push(Node {
                    id: stable_id(&parsed.fingerprint),
                    name,
                    protocol: parsed.protocol,
                    server: parsed.server,
                    port: parsed.port,
                    subscription_id: subscription_id.to_string(),
                    country,
                    latency_ms: None,
                    speed_bps: None,
                    favorite: false,
                    clash: parsed.clash,
                    raw: parsed.raw,
                    tag: String::new(),
                });
            }
            Err(_) => {
                *errors.entry(scheme).or_insert(0) += 1;
            }
        }
    }

    ParseOutcome {
        nodes,
        errors,
        total,
        duplicates,
    }
}

/// Clash / mihomo style YAML subscription (`proxies:` list). Most commercial
/// providers hand these out, and Clash Verge / v2rayN both accept them.
fn looks_like_clash_yaml(text: &str) -> bool {
    text.lines()
        .take(200)
        .any(|line| line.trim_start().starts_with("proxies:") || line.trim() == "proxy-providers:")
}

fn parse_clash_yaml(text: &str, subscription_id: &str) -> ParseOutcome {
    let mut nodes = Vec::new();
    let mut errors: BTreeMap<String, usize> = BTreeMap::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut total = 0usize;
    let mut duplicates = 0usize;

    let document: serde_yaml::Value = match serde_yaml::from_str(text) {
        Ok(value) => value,
        Err(_) => {
            errors.insert("yaml".to_string(), 1);
            return ParseOutcome {
                nodes,
                errors,
                total: 0,
                duplicates: 0,
            };
        }
    };
    let Some(proxies) = document.get("proxies").and_then(|value| value.as_sequence()) else {
        errors.insert("yaml-proxies".to_string(), 1);
        return ParseOutcome {
            nodes,
            errors,
            total: 0,
            duplicates: 0,
        };
    };

    for entry in proxies {
        total += 1;
        let Ok(Value::Object(proxy)) = serde_yaml::from_value::<Value>(entry.clone()) else {
            *errors.entry("yaml-entry".to_string()).or_insert(0) += 1;
            continue;
        };
        let kind = proxy
            .get("type")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let protocol = match kind.as_str() {
            "ss" | "shadowsocks" => Protocol::Shadowsocks,
            "ssr" => Protocol::Ssr,
            "vmess" => Protocol::Vmess,
            "vless" => Protocol::Vless,
            "trojan" => Protocol::Trojan,
            "hysteria2" | "hy2" => Protocol::Hysteria2,
            "tuic" => Protocol::Tuic,
            "anytls" => Protocol::AnyTls,
            "wireguard" => Protocol::Wireguard,
            "socks5" | "socks" => Protocol::Socks5,
            "http" => Protocol::Http,
            _ => Protocol::Unknown,
        };
        let server = proxy
            .get("server")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let port = proxy
            .get("port")
            .and_then(|value| {
                value
                    .as_u64()
                    .or_else(|| value.as_str()?.trim().parse::<u64>().ok())
            })
            .unwrap_or(0) as u16;
        if server.is_empty() || port == 0 {
            *errors.entry("yaml-missing".to_string()).or_insert(0) += 1;
            continue;
        }
        let raw_name = proxy
            .get("name")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        let name = if raw_name.trim().is_empty() {
            format!("{server}:{port}")
        } else {
            sanitize_name(&raw_name)
        };
        let fingerprint = serde_json::to_string(&Value::Object(proxy.clone()))
            .unwrap_or_else(|_| format!("{kind}|{server}|{port}|{raw_name}"));
        if !seen.insert(fingerprint.clone()) {
            duplicates += 1;
            continue;
        }
        let country = country_from_name(&name);
        nodes.push(Node {
            id: stable_id(&format!("yaml|{fingerprint}")),
            name,
            protocol,
            server,
            port,
            subscription_id: subscription_id.to_string(),
            country,
            latency_ms: None,
            speed_bps: None,
            favorite: false,
            clash: Some(Value::Object(proxy)),
            raw: fingerprint,
            tag: String::new(),
        });
    }

    ParseOutcome {
        nodes,
        errors,
        total,
        duplicates,
    }
}

fn decode_subscription_body(body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.contains("://") {
        return trimmed.to_string();
    }
    if let Some(decoded) = decode_base64_string(trimmed) {
        // Some providers hand out base64-wrapped Clash YAML.
        if decoded.contains("://") || looks_like_clash_yaml(&decoded) {
            return decoded;
        }
    }
    trimmed.to_string()
}

pub fn parse_uri(uri: &str) -> Result<ParsedNode, ParseError> {
    let uri = uri.trim();
    let (scheme, _) = uri.split_once("://").ok_or(ParseError::Invalid)?;
    match scheme.to_ascii_lowercase().as_str() {
        "ss" => parse_ss(uri),
        "ssr" => parse_ssr(uri),
        "vmess" => parse_vmess(uri),
        "vless" => parse_vless(uri),
        "trojan" => parse_trojan(uri),
        "hysteria2" | "hy2" => parse_hysteria2(uri),
        "tuic" => parse_tuic(uri),
        "anytls" => parse_anytls(uri),
        "wireguard" | "wg" => parse_wireguard(uri),
        "socks5" | "socks" => parse_socks5(uri),
        "http" | "https" => parse_http(uri),
        _ => Err(ParseError::Unsupported),
    }
}

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

fn split_fragment(input: &str) -> (&str, Option<&str>) {
    match input.find('#') {
        Some(index) => (&input[..index], Some(&input[index + 1..])),
        None => (input, None),
    }
}

fn split_query(input: &str) -> (&str, Option<&str>) {
    match input.find('?') {
        Some(index) => (&input[..index], Some(&input[index + 1..])),
        None => (input, None),
    }
}

fn fragment_name(uri: &str) -> Option<String> {
    let (_, fragment) = split_fragment(uri);
    fragment
        .map(percent_decode)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Raw query map (duplicates preserved, `+` is NOT treated as a space).
fn raw_query(uri: &str) -> HashMap<String, Vec<String>> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    let Some((_, query)) = uri.split_once('?') else {
        return out;
    };
    let query = query.split('#').next().unwrap_or(query);
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        out.entry(percent_decode(key))
            .or_default()
            .push(percent_decode(value));
    }
    out
}

fn q1<'a>(query: &'a HashMap<String, Vec<String>>, key: &str) -> Option<&'a str> {
    query.get(key).and_then(|v| v.first()).map(|s| s.as_str())
}

fn proxy_base(kind: &str, server: &str, port: u16, name: &str) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("name".to_string(), json!(name));
    map.insert("type".to_string(), json!(kind));
    map.insert("server".to_string(), json!(server));
    map.insert("port".to_string(), json!(port));
    map
}

fn set(map: &mut Map<String, Value>, key: &str, value: Value) {
    map.insert(key.to_string(), value);
}

fn split_alpn(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|item| item.trim())
        .filter(|item| !item.is_empty())
        .map(|item| item.to_string())
        .collect()
}

fn value_str(value: &Value, key: &str) -> Option<String> {
    let item = value.get(key)?;
    if let Some(s) = item.as_str() {
        if s.is_empty() {
            return None;
        }
        return Some(s.to_string());
    }
    if let Some(n) = item.as_u64() {
        return Some(n.to_string());
    }
    if item.as_bool() == Some(true) {
        return Some("true".to_string());
    }
    None
}

fn value_u16(value: &Value, key: &str) -> Option<u16> {
    let item = value.get(key)?;
    if let Some(n) = item.as_u64() {
        return u16::try_from(n).ok();
    }
    item.as_str()?.trim().parse::<u16>().ok()
}

fn value_u64(value: &Value, key: &str) -> Option<u64> {
    let item = value.get(key)?;
    if let Some(n) = item.as_u64() {
        return Some(n);
    }
    item.as_str()?.trim().parse::<u64>().ok()
}

fn value_bool(value: &Value, key: &str) -> bool {
    match value.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => matches!(s.to_ascii_lowercase().as_str(), "true" | "tls" | "1"),
        Some(Value::Number(n)) => n.as_u64() == Some(1),
        _ => false,
    }
}

fn fingerprint(protocol: Protocol, server: &str, port: u16, secret: &str) -> String {
    format!("{}|{}|{}|{}", protocol.as_str(), server, port, secret)
}

fn ensure_port(port: u16) -> Result<u16, ParseError> {
    if port == 0 {
        Err(ParseError::Missing("port"))
    } else {
        Ok(port)
    }
}

fn b64_valid_len(input: &str, len: usize) -> bool {
    decode_base64(input)
        .map(|bytes| bytes.len() == len)
        .unwrap_or(false)
}

fn first_host(host: &str) -> String {
    host.split(',').next().unwrap_or(host).trim().to_string()
}

// ---------------------------------------------------------------------------
// Shadowsocks
// ---------------------------------------------------------------------------

fn parse_ss(uri: &str) -> Result<ParsedNode, ParseError> {
    let rest = uri.strip_prefix("ss://").ok_or(ParseError::Invalid)?;
    let (before_fragment, fragment) = split_fragment(rest);
    let (main, query_str) = split_query(before_fragment);
    let display = fragment
        .map(percent_decode)
        .filter(|s| !s.trim().is_empty());

    // SIP002: ss://base64(method:password)@host:port
    // Legacy:  ss://base64(method:password@host:port)
    let (userinfo, hostport) = match main.rfind('@') {
        Some(index) => (&main[..index], &main[index + 1..]),
        None => {
            let decoded = decode_base64_string(main).ok_or(ParseError::Decode)?;
            let index = decoded.rfind('@').ok_or(ParseError::Invalid)?;
            let userinfo = decoded[..index].to_string();
            let hostport = decoded[index + 1..].to_string();
            let (host, port) = split_host_port(&hostport).ok_or(ParseError::Invalid)?;
            let (method, password) = userinfo.split_once(':').ok_or(ParseError::Missing("password"))?;
            let mut node = finish_ss(method, password, &host, port, display, query_str)?;
            node.raw = uri.to_string();
            return Ok(node);
        }
    };

    let userinfo = percent_decode(userinfo);
    let decoded_userinfo = if userinfo.contains(':') {
        userinfo
    } else {
        decode_base64_string(&userinfo).ok_or(ParseError::Decode)?
    };
    let (method, password) = decoded_userinfo
        .split_once(':')
        .ok_or(ParseError::Missing("password"))?;
    let (host, port) = split_host_port(hostport).ok_or(ParseError::Invalid)?;

    let mut node = finish_ss(method, password, &host, port, display, query_str)?;
    node.raw = uri.to_string();
    Ok(node)
}

fn finish_ss(
    method: &str,
    password: &str,
    host: &str,
    port: u16,
    display: Option<String>,
    query_str: Option<&str>,
) -> Result<ParsedNode, ParseError> {
    if method.trim().is_empty() || password.is_empty() {
        return Err(ParseError::Missing("password"));
    }
    let port = ensure_port(port)?;
    let name = display.unwrap_or_else(|| format!("{host}:{port}"));
    let mut map = proxy_base("ss", host, port, &name);
    set(&mut map, "cipher", json!(method));
    set(&mut map, "password", json!(password));
    set(&mut map, "udp", json!(true));

    if let Some(query_str) = query_str {
        let query = parse_pairs(query_str);
        if let Some(plugin) = q1(&query, "plugin") {
            if let Some((plugin_name, opts)) = build_ss_plugin(plugin) {
                set(&mut map, "plugin", json!(plugin_name));
                set(&mut map, "plugin-opts", opts);
            }
        }
    }

    Ok(ParsedNode {
        name,
        protocol: Protocol::Shadowsocks,
        server: host.to_string(),
        port,
        raw: String::new(),
        clash: Some(Value::Object(map)),
        fingerprint: fingerprint(Protocol::Shadowsocks, host, port, &format!("{method}:{password}")),
    })
}

fn parse_pairs(input: &str) -> HashMap<String, Vec<String>> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for pair in input.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        out.entry(percent_decode(key))
            .or_default()
            .push(percent_decode(value));
    }
    out
}

fn build_ss_plugin(plugin: &str) -> Option<(String, Value)> {
    let mut parts = plugin.split(';');
    let name = parts.next()?.trim();
    let mut opts = Map::new();
    let mut tls = false;
    match name {
        "v2ray-plugin" => {
            let mut mode = "websocket".to_string();
            let mut host = String::new();
            let mut path = "/".to_string();
            for part in parts {
                if part == "tls" {
                    tls = true;
                } else if let Some((k, v)) = part.split_once('=') {
                    match k {
                        "mode" => mode = v.to_string(),
                        "host" => host = v.to_string(),
                        "path" => path = v.to_string(),
                        _ => {}
                    }
                }
            }
            set(&mut opts, "mode", json!(mode));
            if !host.is_empty() {
                set(&mut opts, "host", json!(host));
            }
            set(&mut opts, "path", json!(path));
            if tls {
                set(&mut opts, "tls", json!(true));
            }
            Some(("v2ray-plugin".to_string(), Value::Object(opts)))
        }
        "obfs-local" | "simple-obfs" | "obfs" => {
            let mut mode = "http".to_string();
            let mut host = String::new();
            for part in parts {
                if let Some((k, v)) = part.split_once('=') {
                    match k {
                        "obfs" => mode = v.to_string(),
                        "obfs-host" => host = v.to_string(),
                        _ => {}
                    }
                }
            }
            set(&mut opts, "mode", json!(mode));
            if !host.is_empty() {
                set(&mut opts, "host", json!(host));
            }
            Some(("obfs".to_string(), Value::Object(opts)))
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// VMess
// ---------------------------------------------------------------------------

fn parse_vmess(uri: &str) -> Result<ParsedNode, ParseError> {
    let payload = uri.strip_prefix("vmess://").ok_or(ParseError::Invalid)?;
    let decoded = decode_base64_string(payload).ok_or(ParseError::Decode)?;
    let value: Value = serde_json::from_str(decoded.trim()).map_err(|_| ParseError::Invalid)?;

    let server = value_str(&value, "add").ok_or(ParseError::Missing("add"))?;
    let port = ensure_port(value_u16(&value, "port").ok_or(ParseError::Missing("port"))?)?;
    let uuid = value_str(&value, "id").ok_or(ParseError::Missing("id"))?;
    let name = value_str(&value, "ps")
        .or_else(|| value_str(&value, "remarks"))
        .unwrap_or_else(|| format!("{server}:{port}"));

    let mut map = proxy_base("vmess", &server, port, &name);
    set(&mut map, "uuid", json!(uuid));
    set(&mut map, "alterId", json!(value_u64(&value, "aid").unwrap_or(0)));
    let cipher = value_str(&value, "scy").unwrap_or_else(|| "auto".to_string());
    set(&mut map, "cipher", json!(cipher));
    set(&mut map, "udp", json!(true));

    let net = value_str(&value, "net")
        .unwrap_or_else(|| "tcp".to_string())
        .to_ascii_lowercase();
    let host = value_str(&value, "host").unwrap_or_default();
    let path = value_str(&value, "path").unwrap_or_else(|| "/".to_string());
    let tls = value_bool(&value, "tls");
    if tls {
        set(&mut map, "tls", json!(true));
        let sni = value_str(&value, "sni").unwrap_or_else(|| host.clone());
        if !sni.is_empty() {
            set(&mut map, "servername", json!(sni));
        }
        if let Some(alpn) = value_str(&value, "alpn") {
            set(&mut map, "alpn", json!(split_alpn(&alpn)));
        }
    }

    match net.as_str() {
        "ws" => {
            set(&mut map, "network", json!("ws"));
            let mut opts = Map::new();
            set(&mut opts, "path", json!(path));
            if !host.is_empty() {
                let mut headers = Map::new();
                set(&mut headers, "Host", json!(first_host(&host)));
                set(&mut opts, "headers", Value::Object(headers));
            }
            set(&mut map, "ws-opts", Value::Object(opts));
        }
        "grpc" => {
            set(&mut map, "network", json!("grpc"));
            let mut opts = Map::new();
            set(&mut opts, "grpc-service-name", json!(path.trim_start_matches('/')));
            set(&mut map, "grpc-opts", Value::Object(opts));
        }
        "h2" => {
            set(&mut map, "network", json!("h2"));
            let mut opts = Map::new();
            if !host.is_empty() {
                set(&mut opts, "host", json!(host.split(',').map(|s| s.trim().to_string()).collect::<Vec<_>>()));
            }
            set(&mut opts, "path", json!(path));
            set(&mut map, "h2-opts", Value::Object(opts));
        }
        "xhttp" | "splithttp" => {
            set(&mut map, "network", json!("xhttp"));
            let mut opts = Map::new();
            set(&mut opts, "path", json!(path));
            if !host.is_empty() {
                set(&mut opts, "host", json!(first_host(&host)));
            }
            set(&mut map, "xhttp-opts", Value::Object(opts));
        }
        _ => {}
    }

    if let Some(fp) = value_str(&value, "fp") {
        set(&mut map, "client-fingerprint", json!(fp));
    }

    Ok(ParsedNode {
        name,
        protocol: Protocol::Vmess,
        server: server.clone(),
        port,
        raw: uri.to_string(),
        clash: Some(Value::Object(map)),
        fingerprint: fingerprint(Protocol::Vmess, &server, port, &uuid),
    })
}

// ---------------------------------------------------------------------------
// VLESS
// ---------------------------------------------------------------------------

fn parse_vless(uri: &str) -> Result<ParsedNode, ParseError> {
    let url = Url::parse(uri).map_err(|_| ParseError::Invalid)?;
    let server = url
        .host_str()
        .map(|h| h.trim_matches(['[', ']']).to_string())
        .ok_or(ParseError::Missing("server"))?;
    let port = ensure_port(url.port().unwrap_or(443))?;
    let uuid = percent_decode(url.username());
    if uuid.is_empty() {
        return Err(ParseError::Missing("uuid"));
    }
    let name = fragment_name(uri).unwrap_or_else(|| format!("{server}:{port}"));
    let query = raw_query(uri);

    let mut map = proxy_base("vless", &server, port, &name);
    set(&mut map, "uuid", json!(uuid));
    set(&mut map, "udp", json!(true));

    let security = q1(&query, "security").unwrap_or("none").to_ascii_lowercase();
    let mut tls = matches!(security.as_str(), "tls" | "xtls" | "reality");
    let mut reality = false;
    if security == "reality" {
        let pbk = q1(&query, "pbk").unwrap_or("");
        if !b64_valid_len(pbk, 32) {
            return Err(ParseError::Missing("reality public-key"));
        }
        reality = true;
        tls = true;
    }
    if let Some(insecure) = q1(&query, "allowInsecure").or_else(|| q1(&query, "insecure")) {
        if insecure == "1" || insecure.eq_ignore_ascii_case("true") {
            set(&mut map, "skip-cert-verify", json!(true));
        }
    }
    if tls {
        set(&mut map, "tls", json!(true));
        let sni = q1(&query, "sni")
            .or_else(|| q1(&query, "peer"))
            .or_else(|| q1(&query, "host"))
            .unwrap_or(&server);
        if !sni.is_empty() {
            set(&mut map, "servername", json!(sni));
        }
        if let Some(alpn) = q1(&query, "alpn") {
            set(&mut map, "alpn", json!(split_alpn(&alpn)));
        }
        if let Some(fp) = q1(&query, "fp") {
            set(&mut map, "client-fingerprint", json!(fp));
        }
    }
    if reality {
        let mut opts = Map::new();
        set(&mut opts, "public-key", json!(q1(&query, "pbk").unwrap_or("")));
        set(&mut opts, "short-id", json!(q1(&query, "sid").unwrap_or("")));
        set(&mut map, "reality-opts", Value::Object(opts));
    }
    if let Some(flow) = q1(&query, "flow") {
        if flow.starts_with("xtls-rprx") {
            set(&mut map, "flow", json!(flow));
        }
    }

    let net = q1(&query, "type")
        .or_else(|| q1(&query, "net"))
        .unwrap_or("tcp")
        .to_ascii_lowercase();
    let path = percent_decode(q1(&query, "path").unwrap_or("/"));
    let host = q1(&query, "host").unwrap_or("");
    match net.as_str() {
        "ws" => {
            set(&mut map, "network", json!("ws"));
            let mut opts = Map::new();
            set(&mut opts, "path", json!(path));
            if !host.is_empty() {
                let mut headers = Map::new();
                set(&mut headers, "Host", json!(first_host(host)));
                set(&mut opts, "headers", Value::Object(headers));
            }
            set(&mut map, "ws-opts", Value::Object(opts));
        }
        "grpc" => {
            set(&mut map, "network", json!("grpc"));
            let mut opts = Map::new();
            let service = q1(&query, "serviceName")
                .or_else(|| q1(&query, "path"))
                .unwrap_or("");
            set(&mut opts, "grpc-service-name", json!(service.trim_start_matches('/')));
            set(&mut map, "grpc-opts", Value::Object(opts));
        }
        "h2" | "http" => {
            set(&mut map, "network", json!("h2"));
            let mut opts = Map::new();
            if !host.is_empty() {
                set(&mut opts, "host", json!(host.split(',').map(|s| s.trim().to_string()).collect::<Vec<_>>()));
            }
            set(&mut opts, "path", json!(path));
            set(&mut map, "h2-opts", Value::Object(opts));
        }
        "xhttp" | "splithttp" => {
            set(&mut map, "network", json!("xhttp"));
            let mut opts = Map::new();
            set(&mut opts, "path", json!(path));
            if !host.is_empty() {
                set(&mut opts, "host", json!(first_host(host)));
            }
            set(&mut map, "xhttp-opts", Value::Object(opts));
        }
        _ => {
            // raw / tcp / http-obfs: plain TCP is the only dialect the engine
            // understands; keep the node rather than dropping it.
            set(&mut map, "network", json!("tcp"));
        }
    }

    Ok(ParsedNode {
        name,
        protocol: Protocol::Vless,
        server: server.clone(),
        port,
        raw: uri.to_string(),
        clash: Some(Value::Object(map)),
        fingerprint: fingerprint(Protocol::Vless, &server, port, &uuid),
    })
}

// ---------------------------------------------------------------------------
// Trojan
// ---------------------------------------------------------------------------

fn parse_trojan(uri: &str) -> Result<ParsedNode, ParseError> {
    let url = Url::parse(uri).map_err(|_| ParseError::Invalid)?;
    let server = url
        .host_str()
        .map(|h| h.trim_matches(['[', ']']).to_string())
        .ok_or(ParseError::Missing("server"))?;
    let port = ensure_port(url.port().unwrap_or(443))?;
    let password = percent_decode(url.username());
    if password.is_empty() {
        return Err(ParseError::Missing("password"));
    }
    let name = fragment_name(uri).unwrap_or_else(|| format!("{server}:{port}"));
    let query = raw_query(uri);

    let mut map = proxy_base("trojan", &server, port, &name);
    set(&mut map, "password", json!(password));
    set(&mut map, "udp", json!(true));
    let sni = q1(&query, "sni")
        .or_else(|| q1(&query, "peer"))
        .unwrap_or(&server);
    if !sni.is_empty() {
        set(&mut map, "sni", json!(sni));
    }
    if q1(&query, "allowInsecure").map(|v| v == "1").unwrap_or(false)
        || q1(&query, "insecure").map(|v| v == "1").unwrap_or(false)
    {
        set(&mut map, "skip-cert-verify", json!(true));
    }
    if let Some(alpn) = q1(&query, "alpn") {
        set(
            &mut map,
            "alpn",
            json!(alpn.split(',').map(|s| s.trim().to_string()).collect::<Vec<_>>()),
        );
    }
    if let Some(fp) = q1(&query, "fp") {
        set(&mut map, "client-fingerprint", json!(fp));
    }

    let net = q1(&query, "type")
        .or_else(|| q1(&query, "net"))
        .unwrap_or("tcp")
        .to_ascii_lowercase();
    match net.as_str() {
        "ws" => {
            set(&mut map, "network", json!("ws"));
            let mut opts = Map::new();
            set(&mut map, "network", json!("ws"));
            let path = percent_decode(q1(&query, "path").unwrap_or("/"));
            set(&mut opts, "path", json!(path));
            if let Some(host) = q1(&query, "host") {
                if !host.is_empty() {
                    let mut headers = Map::new();
                    set(&mut headers, "Host", json!(first_host(host)));
                    set(&mut opts, "headers", Value::Object(headers));
                }
            }
            set(&mut map, "ws-opts", Value::Object(opts));
        }
        "grpc" => {
            set(&mut map, "network", json!("grpc"));
            let mut opts = Map::new();
            let service = q1(&query, "serviceName")
                .or_else(|| q1(&query, "path"))
                .unwrap_or("");
            set(&mut opts, "grpc-service-name", json!(service.trim_start_matches('/')));
            set(&mut map, "grpc-opts", Value::Object(opts));
        }
        _ => {}
    }

    Ok(ParsedNode {
        name,
        protocol: Protocol::Trojan,
        server: server.clone(),
        port,
        raw: uri.to_string(),
        clash: Some(Value::Object(map)),
        fingerprint: fingerprint(Protocol::Trojan, &server, port, &password),
    })
}

// ---------------------------------------------------------------------------
// AnyTLS (anytls://password@host:port?insecure=1&sni=host#name)
// ---------------------------------------------------------------------------

fn parse_anytls(uri: &str) -> Result<ParsedNode, ParseError> {
    let url = Url::parse(uri).map_err(|_| ParseError::Invalid)?;
    let server = url
        .host_str()
        .map(|h| h.trim_matches(['[', ']']).to_string())
        .ok_or(ParseError::Missing("server"))?;
    let port = ensure_port(url.port().unwrap_or(443))?;
    // AnyTLS 的口令就是 URI 的 userinfo；有些源写成 host:port 前不带 @，这里不做兼容，
    // 缺口令直接报错，免得生成一个必然连不上的节点。
    let password = percent_decode(url.username());
    if password.is_empty() {
        return Err(ParseError::Missing("password"));
    }
    let name = fragment_name(uri).unwrap_or_else(|| format!("{server}:{port}"));
    let query = raw_query(uri);

    let mut map = proxy_base("anytls", &server, port, &name);
    set(&mut map, "password", json!(password));
    set(&mut map, "udp", json!(true));
    let sni = q1(&query, "sni")
        .or_else(|| q1(&query, "peer"))
        .unwrap_or(&server);
    if !sni.is_empty() {
        set(&mut map, "sni", json!(sni));
    }
    let insecure = q1(&query, "insecure")
        .or_else(|| q1(&query, "allowInsecure"))
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    if insecure {
        set(&mut map, "skip-cert-verify", json!(true));
    }
    let fp = q1(&query, "fp").unwrap_or("chrome");
    set(&mut map, "client-fingerprint", json!(fp));

    Ok(ParsedNode {
        name,
        protocol: Protocol::AnyTls,
        server: server.clone(),
        port,
        raw: uri.to_string(),
        clash: Some(Value::Object(map)),
        fingerprint: fingerprint(Protocol::AnyTls, &server, port, &password),
    })
}

// ---------------------------------------------------------------------------
// Hysteria2
// ---------------------------------------------------------------------------

fn parse_hysteria2(uri: &str) -> Result<ParsedNode, ParseError> {
    let normalized = if uri.starts_with("hy2://") {
        format!("hysteria2://{}", &uri[6..])
    } else {
        uri.to_string()
    };
    let url = Url::parse(&normalized).map_err(|_| ParseError::Invalid)?;
    let server = url
        .host_str()
        .map(|h| h.trim_matches(['[', ']']).to_string())
        .ok_or(ParseError::Missing("server"))?;
    let port = ensure_port(url.port().unwrap_or(443))?;
    let password = percent_decode(url.username());
    if password.is_empty() {
        return Err(ParseError::Missing("password"));
    }
    let name = fragment_name(uri).unwrap_or_else(|| format!("{server}:{port}"));
    let query = raw_query(&normalized);

    let mut map = proxy_base("hysteria2", &server, port, &name);
    set(&mut map, "password", json!(password));
    let sni = q1(&query, "sni").unwrap_or(&server);
    if !sni.is_empty() {
        set(&mut map, "sni", json!(sni));
    }
    let insecure = q1(&query, "insecure")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    set(&mut map, "skip-cert-verify", json!(insecure));
    if let Some(obfs) = q1(&query, "obfs") {
        if !obfs.is_empty() && obfs != "none" {
            set(&mut map, "obfs", json!(obfs));
            if let Some(pass) = q1(&query, "obfs-password").or_else(|| q1(&query, "obfsParam")) {
                set(&mut map, "obfs-password", json!(pass));
            }
        }
    }
    if let Some(alpn) = q1(&query, "alpn") {
        set(
            &mut map,
            "alpn",
            json!(alpn.split(',').map(|s| s.trim().to_string()).collect::<Vec<_>>()),
        );
    }

    Ok(ParsedNode {
        name,
        protocol: Protocol::Hysteria2,
        server: server.clone(),
        port,
        raw: uri.to_string(),
        clash: Some(Value::Object(map)),
        fingerprint: fingerprint(Protocol::Hysteria2, &server, port, &password),
    })
}

// ---------------------------------------------------------------------------
// TUIC
// ---------------------------------------------------------------------------

fn parse_tuic(uri: &str) -> Result<ParsedNode, ParseError> {
    let url = Url::parse(uri).map_err(|_| ParseError::Invalid)?;
    let server = url
        .host_str()
        .map(|h| h.trim_matches(['[', ']']).to_string())
        .ok_or(ParseError::Missing("server"))?;
    let port = ensure_port(url.port().unwrap_or(443))?;
    let uuid = percent_decode(url.username());
    let password = percent_decode(url.password().unwrap_or(""));
    if uuid.is_empty() {
        return Err(ParseError::Missing("uuid"));
    }
    let name = fragment_name(uri).unwrap_or_else(|| format!("{server}:{port}"));
    let query = raw_query(uri);

    let mut map = proxy_base("tuic", &server, port, &name);
    set(&mut map, "uuid", json!(uuid));
    set(&mut map, "password", json!(password));
    set(&mut map, "udp", json!(true));
    let sni = q1(&query, "sni").unwrap_or(&server);
    if !sni.is_empty() {
        set(&mut map, "sni", json!(sni));
    }
    let alpn = q1(&query, "alpn").unwrap_or("h3");
    set(
        &mut map,
        "alpn",
        json!(alpn.split(',').map(|s| s.trim().to_string()).collect::<Vec<_>>()),
    );
    if q1(&query, "allow_insecure").map(|v| v == "1").unwrap_or(false)
        || q1(&query, "insecure").map(|v| v == "1").unwrap_or(false)
    {
        set(&mut map, "skip-cert-verify", json!(true));
    }
    if let Some(congestion) = q1(&query, "congestion_control").or_else(|| q1(&query, "congestion-controller")) {
        set(&mut map, "congestion-controller", json!(congestion));
    }
    if let Some(mode) = q1(&query, "udp_relay_mode") {
        set(&mut map, "udp-relay-mode", json!(mode));
    }
    if q1(&query, "disable_sni").map(|v| v == "1" || v.eq_ignore_ascii_case("true")).unwrap_or(false) {
        set(&mut map, "disable-sni", json!(true));
    }

    Ok(ParsedNode {
        name,
        protocol: Protocol::Tuic,
        server: server.clone(),
        port,
        raw: uri.to_string(),
        clash: Some(Value::Object(map)),
        fingerprint: fingerprint(Protocol::Tuic, &server, port, &uuid),
    })
}

// ---------------------------------------------------------------------------
// WireGuard
// ---------------------------------------------------------------------------

fn parse_wireguard(uri: &str) -> Result<ParsedNode, ParseError> {
    let normalized = if uri.starts_with("wg://") {
        format!("wireguard://{}", &uri[5..])
    } else {
        uri.to_string()
    };
    let url = Url::parse(&normalized).map_err(|_| ParseError::Invalid)?;
    let server = url
        .host_str()
        .map(|h| h.trim_matches(['[', ']']).to_string())
        .ok_or(ParseError::Missing("server"))?;
    let port = ensure_port(url.port().unwrap_or(51820))?;
    let private_key = percent_decode(url.username());
    let query = raw_query(&normalized);
    let public_key = q1(&query, "publickey")
        .or_else(|| q1(&query, "public-key"))
        .ok_or(ParseError::Missing("publickey"))?;
    if private_key.is_empty() || public_key.is_empty() {
        return Err(ParseError::Missing("key"));
    }
    let name = fragment_name(uri).unwrap_or_else(|| format!("{server}:{port}"));

    let address_raw = q1(&query, "address").or_else(|| q1(&query, "ip")).unwrap_or("172.16.0.2/32");
    let mut ipv4 = None;
    let mut ipv6 = None;
    for part in address_raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if part.contains(':') {
            if ipv6.is_none() {
                ipv6 = Some(part.to_string());
            }
        } else if ipv4.is_none() {
            ipv4 = Some(part.to_string());
        }
    }

    let mut map = proxy_base("wireguard", &server, port, &name);
    set(&mut map, "private-key", json!(private_key));
    set(&mut map, "public-key", json!(public_key));
    set(&mut map, "ip", json!(ipv4.unwrap_or_else(|| "172.16.0.2/32".to_string())));
    if let Some(ipv6) = ipv6 {
        set(&mut map, "ipv6", json!(ipv6));
    }
    set(&mut map, "udp", json!(true));
    set(&mut map, "mtu", json!(value_or_default(&query, "mtu", "1420").parse::<u16>().unwrap_or(1420)));
    if let Some(reserved) = q1(&query, "reserved") {
        let bits: Vec<u8> = reserved
            .split(',')
            .filter_map(|s| s.trim().parse::<u8>().ok())
            .collect();
        if bits.len() >= 3 {
            set(&mut map, "reserved-bits", json!(bits));
        }
    }
    if let Some(dns) = q1(&query, "dns") {
        let servers: Vec<String> = dns.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        if !servers.is_empty() {
            set(&mut map, "dns", json!(servers));
            set(&mut map, "remote-dns-resolve", json!(true));
        }
    }
    set(&mut map, "allowed-ips", json!(["0.0.0.0/0", "::/0"]));

    Ok(ParsedNode {
        name,
        protocol: Protocol::Wireguard,
        server: server.clone(),
        port,
        raw: uri.to_string(),
        clash: Some(Value::Object(map)),
        fingerprint: fingerprint(Protocol::Wireguard, &server, port, &private_key),
    })
}

fn value_or_default(query: &HashMap<String, Vec<String>>, key: &str, default: &str) -> String {
    q1(query, key).unwrap_or(default).to_string()
}

// ---------------------------------------------------------------------------
// SSR (displayed, but not dialed by the Rust engine)
// ---------------------------------------------------------------------------

fn parse_ssr(uri: &str) -> Result<ParsedNode, ParseError> {
    let payload = uri.strip_prefix("ssr://").ok_or(ParseError::Invalid)?;
    let decoded = decode_base64_string(payload).ok_or(ParseError::Decode)?;
    let (head, query_raw) = decoded
        .split_once("/?")
        .or_else(|| decoded.split_once('?'))
        .unwrap_or((decoded.as_str(), ""));
    let fields: Vec<&str> = head.splitn(6, ':').collect();
    if fields.len() != 6 {
        return Err(ParseError::Invalid);
    }
    let server = fields[0].trim().to_string();
    let port = ensure_port(fields[1].trim().parse::<u16>().map_err(|_| ParseError::Invalid)?)?;
    let protocol = fields[2].trim();
    let method = fields[3].trim();
    let obfs = fields[4].trim();
    let password = decode_base64_string(fields[5].trim()).unwrap_or_default();
    let query = parse_pairs(query_raw);
    let remarks = q1(&query, "remarks")
        .and_then(|value| decode_base64_string(value))
        .filter(|s| !s.trim().is_empty());
    let name = remarks.unwrap_or_else(|| format!("{server}:{port}"));

    let _ = (protocol, method, obfs, password.as_str());
    Ok(ParsedNode {
        name,
        protocol: Protocol::Ssr,
        server: server.clone(),
        port,
        raw: uri.to_string(),
        clash: None,
        fingerprint: fingerprint(Protocol::Ssr, &server, port, &format!("{protocol}:{method}:{password}")),
    })
}

// ---------------------------------------------------------------------------
// SOCKS5 / HTTP
// ---------------------------------------------------------------------------

fn parse_socks5(uri: &str) -> Result<ParsedNode, ParseError> {
    let url = Url::parse(uri).map_err(|_| ParseError::Invalid)?;
    let server = url
        .host_str()
        .map(|h| h.trim_matches(['[', ']']).to_string())
        .ok_or(ParseError::Missing("server"))?;
    let port = ensure_port(url.port().unwrap_or(1080))?;
    let username = percent_decode(url.username());
    let password = percent_decode(url.password().unwrap_or(""));
    let name = fragment_name(uri).unwrap_or_else(|| format!("{server}:{port}"));
    let mut map = proxy_base("socks5", &server, port, &name);
    set(&mut map, "udp", json!(true));
    if !username.is_empty() {
        set(&mut map, "username", json!(username));
        set(&mut map, "password", json!(password));
    }
    Ok(ParsedNode {
        name,
        protocol: Protocol::Socks5,
        server: server.clone(),
        port,
        raw: uri.to_string(),
        clash: Some(Value::Object(map)),
        fingerprint: fingerprint(Protocol::Socks5, &server, port, &username),
    })
}

fn parse_http(uri: &str) -> Result<ParsedNode, ParseError> {
    let url = Url::parse(uri).map_err(|_| ParseError::Invalid)?;
    let server = url
        .host_str()
        .map(|h| h.trim_matches(['[', ']']).to_string())
        .ok_or(ParseError::Missing("server"))?;
    let port = ensure_port(url.port().unwrap_or(8080))?;
    let username = percent_decode(url.username());
    let name = fragment_name(uri).unwrap_or_else(|| format!("{server}:{port}"));
    Ok(ParsedNode {
        name,
        protocol: Protocol::Http,
        server: server.clone(),
        port,
        raw: uri.to_string(),
        clash: None,
        fingerprint: fingerprint(Protocol::Http, &server, port, &username),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    #[test]
    fn parses_ss_sip002() {
        let uri = "ss://YWVzLTI1Ni1nY206cGFzc3dvcmQ=@example.com:8388#%F0%9F%87%BA%F0%9F%87%B8%20US%20node";
        let node = parse_uri(uri).unwrap();
        assert_eq!(node.protocol, Protocol::Shadowsocks);
        assert_eq!(node.server, "example.com");
        assert_eq!(node.port, 8388);
        assert_eq!(node.name, "🇺🇸 US node");
        let clash = node.clash.unwrap();
        assert_eq!(clash["cipher"], "aes-256-gcm");
    }

    #[test]
    fn parses_vmess_json() {
        let json = json!({
            "v": "2",
            "ps": "测试节点",
            "add": "1.2.3.4",
            "port": "443",
            "id": "11111111-2222-3333-4444-555555555555",
            "aid": "0",
            "scy": "auto",
            "net": "ws",
            "host": "example.com",
            "path": "/ws",
            "tls": "tls",
            "sni": "example.com"
        });
        let encoded = base64::engine::general_purpose::STANDARD.encode(json.to_string());
        let uri = format!("vmess://{encoded}");
        let node = parse_uri(&uri).unwrap();
        assert_eq!(node.protocol, Protocol::Vmess);
        let clash = node.clash.unwrap();
        assert_eq!(clash["network"], "ws");
        assert_eq!(clash["ws-opts"]["path"], "/ws");
        assert_eq!(clash["tls"], true);
    }

    #[test]
    fn parses_vless_reality() {
        let key = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([7u8; 32]);
        let uri = format!(
            "vless://00000000-0000-0000-0000-000000000000@example.com:443?security=reality&sni=www.example.com&fp=chrome&pbk={key}&sid=abcd&type=tcp&flow=xtls-rprx-vision#Reality"
        );
        let node = parse_uri(&uri).unwrap();
        assert_eq!(node.protocol, Protocol::Vless);
        let clash = node.clash.unwrap();
        assert_eq!(clash["reality-opts"]["public-key"], key);
        assert_eq!(clash["flow"], "xtls-rprx-vision");
    }

    #[test]
    fn parses_trojan_and_hysteria2() {
        let trojan = parse_uri("trojan://pass@example.com:443?sni=example.com#T").unwrap();
        assert_eq!(trojan.clash.unwrap()["password"], "pass");
        let hy2 = parse_uri("hysteria2://pass@example.com:8443?sni=example.com&insecure=1#H").unwrap();
        let clash = hy2.clash.unwrap();
        assert_eq!(clash["password"], "pass");
        assert_eq!(clash["skip-cert-verify"], true);
    }

    #[test]
    fn parses_tuic_and_wireguard() {
        let tuic = parse_uri("tuic://uuid:pass@example.com:443?alpn=h3&congestion_control=bbr#T").unwrap();
        let clash = tuic.clash.unwrap();
        assert_eq!(clash["uuid"], "uuid");
        assert_eq!(clash["alpn"][0], "h3");

        let wg = parse_uri(
            "wireguard://cHJpdmF0ZQ==@example.com:51820?publickey=cHVibGlj&address=10.0.0.2/32&mtu=1280#WG",
        )
        .unwrap();
        let clash = wg.clash.unwrap();
        assert_eq!(clash["ip"], "10.0.0.2/32");
        assert_eq!(clash["mtu"], 1280);
    }

    #[test]
    fn parses_base64_subscription_and_dedupes() {
        let line = "trojan://pass@example.com:443#Node";
        let body = base64::engine::general_purpose::STANDARD.encode(format!("{line}\n{line}\n"));
        let outcome = parse_subscription(&body, "sub");
        assert_eq!(outcome.nodes.len(), 1);
        assert_eq!(outcome.duplicates, 1);
        assert_eq!(outcome.total, 2);
    }

    #[test]
    fn parses_clash_yaml_subscription() {
        let body = r#"
port: 7890
proxies:
  - name: "🇭🇰 HK 01"
    type: trojan
    server: hk.example.com
    port: 443
    password: secret
    sni: hk.example.com
  - name: "US 02"
    type: ss
    server: us.example.com
    port: 8388
    cipher: aes-256-gcm
    password: pass
  - name: "broken"
    type: vless
    server: ""
    port: 443
proxy-groups:
  - name: PROXY
    type: select
    proxies: ["🇭🇰 HK 01", "US 02"]
"#;
        let outcome = parse_subscription(body, "sub-yaml");
        assert_eq!(outcome.nodes.len(), 2);
        assert_eq!(outcome.total, 3);
        assert_eq!(outcome.duplicates, 0);
        let trojan = &outcome.nodes[0];
        assert_eq!(trojan.protocol, Protocol::Trojan);
        assert_eq!(trojan.server, "hk.example.com");
        assert_eq!(trojan.port, 443);
        assert_eq!(trojan.name, "🇭🇰 HK 01");
        let clash = trojan.clash.as_ref().unwrap();
        assert_eq!(clash["password"], "secret");
        assert_eq!(outcome.errors.get("yaml-missing"), Some(&1));
        assert_eq!(outcome.nodes[1].protocol, Protocol::Shadowsocks);
    }
}
