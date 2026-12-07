//! Xray sidecar support: turning a parsed node into an Xray outbound, and the
//! two configs the app needs (one node for real traffic, one batch for tests).
//!
//! The sidecar exists because mihomo and Xray do not fail on the same servers:
//! a VLESS+REALITY or Trojan node that mihomo drops can still be dialled by
//! Xray, and v2rayN users expect to choose the core per protocol. Xray cannot
//! do Hysteria2/TUIC at all (`unknown transport protocol`), so those stay on
//! mihomo and are rejected here instead of silently producing a dead config.

use crate::model::Node;
use serde_json::{json, Map, Value};

/// Protocols this sidecar can actually dial.
pub fn supported(protocol: &str) -> bool {
    matches!(
        protocol,
        "vless" | "vmess" | "trojan" | "ss" | "socks5" | "http"
    )
}

fn string_field<'a>(proxy: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| proxy.get(*key).and_then(|value| value.as_str()))
}

fn bool_field(proxy: &Value, key: &str) -> bool {
    proxy.get(key).and_then(|value| value.as_bool()).unwrap_or(false)
}

fn u64_field(proxy: &Value, key: &str) -> Option<u64> {
    proxy.get(key).and_then(|value| {
        value
            .as_u64()
            .or_else(|| value.as_str().and_then(|text| text.trim().parse::<u64>().ok()))
    })
}

fn string_list(proxy: &Value, key: &str) -> Vec<String> {
    match proxy.get(key) {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| item.as_str().map(|text| text.trim().to_string()))
            .filter(|text| !text.is_empty())
            .collect(),
        Some(Value::String(raw)) => raw
            .split(',')
            .map(|item| item.trim().to_string())
            .filter(|item| !item.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

/// The `streamSettings` block shared by VLESS/VMess/Trojan.
fn stream_settings(proxy: &Value, network: &str) -> Result<Value, String> {
    let mut stream = Map::new();
    if network != "tcp" {
        stream.insert("network".to_string(), json!(network));
    }
    let reality = proxy.get("reality-opts");
    let tls = bool_field(proxy, "tls") || reality.is_some();
    if tls {
        let mut tls_settings = Map::new();
        if let Some(server_name) = string_field(proxy, &["servername", "sni", "server-name"]) {
            tls_settings.insert("serverName".to_string(), json!(server_name));
        }
        if bool_field(proxy, "skip-cert-verify") {
            tls_settings.insert("allowInsecure".to_string(), json!(true));
        }
        let alpn = string_list(proxy, "alpn");
        if !alpn.is_empty() {
            tls_settings.insert("alpn".to_string(), json!(alpn));
        }
        if let Some(fingerprint) = string_field(proxy, &["client-fingerprint", "fingerprint"]) {
            tls_settings.insert("fingerprint".to_string(), json!(fingerprint));
        }
        stream.insert("security".to_string(), json!(if reality.is_some() { "reality" } else { "tls" }));
        stream.insert("tlsSettings".to_string(), Value::Object(tls_settings));
        if let Some(reality) = reality {
            let mut reality_settings = Map::new();
            if let Some(public_key) = string_field(reality, &["public-key", "public_key"]) {
                reality_settings.insert("publicKey".to_string(), json!(public_key));
            }
            if let Some(short_id) = string_field(reality, &["short-id", "short_id"]) {
                reality_settings.insert("shortId".to_string(), json!(short_id));
            }
            if let Some(server_name) = string_field(proxy, &["servername", "sni"]) {
                reality_settings.insert("serverName".to_string(), json!(server_name));
            }
            if let Some(fingerprint) = string_field(proxy, &["client-fingerprint"]) {
                reality_settings.insert("fingerprint".to_string(), json!(fingerprint));
            }
            stream.insert("realitySettings".to_string(), Value::Object(reality_settings));
        }
    } else {
        stream.insert("security".to_string(), json!("none"));
    }

    if let Some(ws) = proxy.get("ws-opts").filter(|value| value.is_object()) {
        let mut ws_settings = Map::new();
        if let Some(path) = string_field(ws, &["path"]) {
            ws_settings.insert("path".to_string(), json!(path));
        }
        if let Some(host) = ws
            .get("headers")
            .and_then(|headers| string_field(headers, &["Host", "host"]))
        {
            ws_settings.insert("headers".to_string(), json!({ "Host": host }));
        }
        stream.insert("wsSettings".to_string(), Value::Object(ws_settings));
    }
    if let Some(grpc) = proxy.get("grpc-opts").filter(|value| value.is_object()) {
        let service = string_field(grpc, &["grpc-service-name"]).unwrap_or("");
        stream.insert(
            "grpcSettings".to_string(),
            json!({ "serviceName": service }),
        );
    }
    if let Some(h2) = proxy.get("h2-opts").filter(|value| value.is_object()) {
        let mut h2_settings = Map::new();
        let hosts = string_list(h2, "host");
        if !hosts.is_empty() {
            h2_settings.insert("host".to_string(), json!(hosts));
        }
        if let Some(path) = string_field(h2, &["path"]) {
            h2_settings.insert("path".to_string(), json!(path));
        }
        stream.insert("httpSettings".to_string(), Value::Object(h2_settings));
    }
    Ok(Value::Object(stream))
}

fn network_of(proxy: &Value) -> Result<&'static str, String> {
    let raw = string_field(proxy, &["network"]).unwrap_or("tcp");
    match raw.to_ascii_lowercase().as_str() {
        "tcp" | "" => Ok("tcp"),
        "ws" => Ok("ws"),
        "grpc" => Ok("grpc"),
        "h2" | "http" => Ok("http"),
        other => Err(format!("Xray 不支持该传输方式：{other}")),
    }
}

/// Build a single Xray outbound from the Clash proxy object of a node.
pub fn outbound_from_node(node: &Node, tag: &str) -> Result<Value, String> {
    let proxy = node
        .clash
        .as_ref()
        .ok_or_else(|| "该节点缺少协议参数，无法交给 Xray".to_string())?;
    let server = string_field(proxy, &["server"]).unwrap_or(node.server.as_str());
    let port = u64_field(proxy, "port").unwrap_or(node.port as u64);
    if server.is_empty() || port == 0 {
        return Err("节点地址或端口为空".to_string());
    }

    match node.protocol.as_str() {
        "vless" => {
            let network = network_of(proxy)?;
            let uuid = string_field(proxy, &["uuid"]).ok_or_else(|| "VLESS 节点缺少 uuid".to_string())?;
            let flow = string_field(proxy, &["flow"]).unwrap_or("");
            let mut user = Map::new();
            user.insert("id".to_string(), json!(uuid));
            user.insert("encryption".to_string(), json!("none"));
            if !flow.is_empty() {
                user.insert("flow".to_string(), json!(flow));
            }
            Ok(json!({
                "tag": tag,
                "protocol": "vless",
                "settings": { "vnext": [{
                    "address": server,
                    "port": port,
                    "users": [Value::Object(user)],
                }] },
                "streamSettings": stream_settings(proxy, network)?,
            }))
        }
        "vmess" => {
            let network = network_of(proxy)?;
            let uuid = string_field(proxy, &["uuid"]).ok_or_else(|| "VMess 节点缺少 uuid".to_string())?;
            let alter_id = u64_field(proxy, "alterId").unwrap_or(0);
            let security = string_field(proxy, &["cipher", "scy"]).unwrap_or("auto");
            Ok(json!({
                "tag": tag,
                "protocol": "vmess",
                "settings": { "vnext": [{
                    "address": server,
                    "port": port,
                    "users": [{
                        "id": uuid,
                        "alterId": alter_id,
                        "security": security,
                        "level": 0,
                    }],
                }] },
                "streamSettings": stream_settings(proxy, network)?,
            }))
        }
        "trojan" => {
            let network = network_of(proxy)?;
            let password =
                string_field(proxy, &["password"]).ok_or_else(|| "Trojan 节点缺少密码".to_string())?;
            Ok(json!({
                "tag": tag,
                "protocol": "trojan",
                "settings": { "servers": [{
                    "address": server,
                    "port": port,
                    "password": password,
                }] },
                "streamSettings": stream_settings(proxy, network)?,
            }))
        }
        "ss" => {
            if proxy.get("plugin").is_some() {
                return Err("带插件（obfs/v2ray-plugin）的 SS 节点 Xray 不支持".to_string());
            }
            let method = string_field(proxy, &["cipher", "method"])
                .ok_or_else(|| "SS 节点缺少加密方式".to_string())?;
            let password =
                string_field(proxy, &["password"]).ok_or_else(|| "SS 节点缺少密码".to_string())?;
            Ok(json!({
                "tag": tag,
                "protocol": "shadowsocks",
                "settings": { "servers": [{
                    "address": server,
                    "port": port,
                    "method": method,
                    "password": password,
                }] },
            }))
        }
        "socks5" => {
            let mut user = Map::new();
            if let Some(username) = string_field(proxy, &["username"]) {
                user.insert("user".to_string(), json!(username));
            }
            if let Some(password) = string_field(proxy, &["password"]) {
                user.insert("pass".to_string(), json!(password));
            }
            let users = if user.is_empty() {
                Value::Array(Vec::new())
            } else {
                Value::Array(vec![Value::Object(user)])
            };
            Ok(json!({
                "tag": tag,
                "protocol": "socks",
                "settings": { "servers": [{
                    "address": server,
                    "port": port,
                    "users": users,
                }] },
            }))
        }
        "http" => {
            let mut user = Map::new();
            if let Some(username) = string_field(proxy, &["username"]) {
                user.insert("user".to_string(), json!(username));
            }
            if let Some(password) = string_field(proxy, &["password"]) {
                user.insert("pass".to_string(), json!(password));
            }
            let users = if user.is_empty() {
                Value::Array(Vec::new())
            } else {
                Value::Array(vec![Value::Object(user)])
            };
            let mut outbound = json!({
                "tag": tag,
                "protocol": "http",
                "settings": { "servers": [{
                    "address": server,
                    "port": port,
                    "users": users,
                }] },
            });
            if bool_field(proxy, "tls") {
                outbound["streamSettings"] = stream_settings(proxy, "tcp")?;
            }
            Ok(outbound)
        }
        other => Err(format!("Xray 不支持该协议：{other}")),
    }
}

fn log_block(level: &str) -> Value {
    json!({ "loglevel": level, "error": "" })
}

/// Config for real traffic: one socks inbound (used by mihomo as an upstream)
/// and one http inbound (used by the exit-IP probe and by this app's tests).
pub fn build_single_config(node: &Node, socks_port: u16, http_port: u16) -> Result<Value, String> {
    let outbound = outbound_from_node(node, "proxy")?;
    Ok(json!({
        "log": log_block("warning"),
        "inbounds": [
            {
                "tag": "socks-in",
                "listen": "127.0.0.1",
                "port": socks_port,
                "protocol": "socks",
                "settings": { "auth": "noauth", "udp": true, "ip": "127.0.0.1" },
                "sniffing": { "enabled": true, "destOverride": ["http", "tls"] },
            },
            {
                "tag": "http-in",
                "listen": "127.0.0.1",
                "port": http_port,
                "protocol": "http",
                "settings": {},
                "sniffing": { "enabled": true, "destOverride": ["http", "tls"] },
            }
        ],
        "outbounds": [outbound, { "tag": "block", "protocol": "blackhole" }],
    }))
}

/// Config for a test batch: every node gets its own http inbound so the tests
/// can run in parallel inside a single Xray process.
pub fn build_test_config(nodes: &[(u64, Node)], base_port: u16) -> Result<(Value, Vec<(u64, u16)>), String> {
    let mut inbounds: Vec<Value> = Vec::new();
    let mut outbounds: Vec<Value> = Vec::new();
    let mut rules: Vec<Value> = Vec::new();
    let mut ports: Vec<(u64, u16)> = Vec::new();
    for (index, (id, node)) in nodes.iter().enumerate() {
        let tag = format!("out{index}");
        let outbound = outbound_from_node(node, &tag)?;
        let port = base_port + index as u16;
        inbounds.push(json!({
            "tag": format!("in{index}"),
            "listen": "127.0.0.1",
            "port": port,
            "protocol": "http",
            "settings": {},
        }));
        rules.push(json!({
            "type": "field",
            "inboundTag": [format!("in{index}")],
            "outboundTag": tag,
        }));
        outbounds.push(outbound);
        ports.push((*id, port));
    }
    outbounds.push(json!({ "tag": "block", "protocol": "blackhole" }));
    let config = json!({
        "log": log_block("error"),
        "inbounds": inbounds,
        "outbounds": outbounds,
        "routing": { "domainStrategy": "AsIs", "rules": rules },
    });
    Ok((config, ports))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Protocol;
    use serde_json::json;

    fn node(protocol: Protocol, clash: Value) -> Node {
        Node {
            id: 1,
            name: "n".to_string(),
            protocol,
            server: "example.com".to_string(),
            port: 443,
            subscription_id: "sub".to_string(),
            country: None,
            latency_ms: None,
            speed_bps: None,
            favorite: false,
            clash: Some(clash),
            raw: String::new(),
            tag: String::new(),
        }
    }

    #[test]
    fn vless_reality_becomes_reality_outbound() {
        let node = node(
            Protocol::Vless,
            json!({
                "server": "a.example.com",
                "port": 443,
                "uuid": "11111111-2222-3333-4444-555555555555",
                "flow": "xtls-rprx-vision",
                "network": "tcp",
                "tls": true,
                "servername": "www.microsoft.com",
                "reality-opts": { "public-key": "PUBKEY", "short-id": "ab12" },
                "client-fingerprint": "chrome",
            }),
        );
        let outbound = outbound_from_node(&node, "proxy").unwrap();
        assert_eq!(outbound["protocol"], "vless");
        assert_eq!(
            outbound["settings"]["vnext"][0]["users"][0]["flow"],
            "xtls-rprx-vision"
        );
        assert_eq!(outbound["streamSettings"]["security"], "reality");
        assert_eq!(
            outbound["streamSettings"]["realitySettings"]["publicKey"],
            "PUBKEY"
        );
    }

    #[test]
    fn trojan_ws_keeps_host_header() {
        let node = node(
            Protocol::Trojan,
            json!({
                "server": "t.example.com",
                "port": 443,
                "password": "pw",
                "network": "ws",
                "sni": "t.example.com",
                "ws-opts": { "path": "/ray", "headers": { "Host": "cdn.example.com" } },
            }),
        );
        let outbound = outbound_from_node(&node, "proxy").unwrap();
        assert_eq!(outbound["streamSettings"]["network"], "ws");
        assert_eq!(outbound["streamSettings"]["wsSettings"]["path"], "/ray");
        assert_eq!(
            outbound["streamSettings"]["wsSettings"]["headers"]["Host"],
            "cdn.example.com"
        );
    }

    #[test]
    fn hysteria2_is_rejected() {
        assert!(!supported("hysteria2"));
        let node = node(Protocol::Hysteria2, json!({ "server": "h", "port": 443 }));
        assert!(outbound_from_node(&node, "proxy").is_err());
    }

    #[test]
    fn test_config_allocates_one_port_per_node() {
        let nodes = vec![
            (
                1u64,
                node(
                    Protocol::Trojan,
                    json!({ "server": "a", "port": 443, "password": "x", "tls": true }),
                ),
            ),
            (
                2u64,
                node(
                    Protocol::Shadowsocks,
                    json!({ "server": "b", "port": 8388, "cipher": "aes-256-gcm", "password": "y" }),
                ),
            ),
        ];
        let (config, ports) = build_test_config(&nodes, 11000).unwrap();
        assert_eq!(ports, vec![(1, 11000), (2, 11001)]);
        assert_eq!(config["inbounds"].as_array().unwrap().len(), 2);
        assert_eq!(config["routing"]["rules"].as_array().unwrap().len(), 2);
    }
}
