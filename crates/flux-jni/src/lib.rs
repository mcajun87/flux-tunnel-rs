//! JNI bridge: exposes `flux-core` to the Android Compose front-end.
//!
//! The Kotlin side only ever passes raw subscription text in and gets JSON
//! back, so the parsing/merging/engine-config logic stays in Rust and the
//! Compose UI keeps no duplicate parser.

use jni::objects::{JClass, JString};
use jni::sys::{jint, jstring};
use jni::JNIEnv;
use serde_json::json;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

fn reply(env: &mut JNIEnv, body: serde_json::Value) -> jstring {
    let text = body.to_string();
    match env.new_string(text) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

/// Version string of the Rust core actually loaded in the process.
#[no_mangle]
pub extern "system" fn Java_com_mcajun87_fluxtunnel_compose_NativeBridge_version<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
) -> jstring {
    reply(
        &mut env,
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "core": "flux-core",
        }),
    )
}

/// Parse a subscription body (plain text or base64) and return its nodes.
///
/// Response shape:
/// `{"ok":true,"total":N,"duplicates":N,"nodes":[{"name":..,"protocol":..,"server":..,"port":..,"engine":true}]}`
#[no_mangle]
pub extern "system" fn Java_com_mcajun87_fluxtunnel_compose_NativeBridge_parseNodes<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    body: JString<'l>,
) -> jstring {
    let text: String = match env.get_string(&body) {
        Ok(s) => s.into(),
        Err(e) => {
            return reply(&mut env, json!({ "ok": false, "error": format!("bad string: {e}") }));
        }
    };
    let outcome = flux_core::parse_subscription(&text, "builtin");
    let nodes: Vec<serde_json::Value> = outcome
        .nodes
        .iter()
        .map(|n| {
            json!({
                "name": n.name,
                "protocol": n.protocol.as_str(),
                "server": n.server,
                "port": n.port,
                "engine": n.protocol.engine_supported(),
                // 原始 URI：导出剪贴板 / 删除无效配置要靠它回写订阅
                "raw": n.raw,
            })
        })
        .collect();
    reply(
        &mut env,
        json!({
            "ok": true,
            "total": outcome.total,
            "duplicates": outcome.duplicates,
            "nodes": nodes,
        }),
    )
}

/// How many nodes the Rust parser believes are dialable by the bundled engine.
#[no_mangle]
pub extern "system" fn Java_com_mcajun87_fluxtunnel_compose_NativeBridge_engineCount<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    body: JString<'l>,
) -> jstring {
    let text: String = match env.get_string(&body) {
        Ok(s) => s.into(),
        Err(_) => return reply(&mut env, json!({ "ok": false, "count": 0 })),
    };
    let outcome = flux_core::parse_subscription(&text, "builtin");
    let count = outcome
        .nodes
        .iter()
        .filter(|n| n.protocol.engine_supported())
        .count();
    reply(&mut env, json!({ "ok": true, "count": count }))
}

/// Build a runnable mihomo config (JSON is valid YAML) that carries *all*
/// nodes, so the UI can do real URL tests and switch nodes without restarting
/// the engine. `selected` marks the node that the PROXY group starts on.
#[no_mangle]
pub extern "system" fn Java_com_mcajun87_fluxtunnel_compose_NativeBridge_buildEngineAll<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    body: JString<'l>,
    mixed_port: jint,
    selected: jint,
    dns_list: JString<'l>,
) -> jstring {
    let text: String = match env.get_string(&body) {
        Ok(s) => s.into(),
        Err(e) => {
            return reply(&mut env, json!({ "ok": false, "error": format!("bad string: {e}") }));
        }
    };
    // 逗号分隔的解析器列表（可含 DoH URL），空着就用国内公共 DNS
    let dns_raw: String = env.get_string(&dns_list).map(|s| s.into()).unwrap_or_default();
    let mut nameservers: Vec<String> = dns_raw
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if nameservers.is_empty() {
        nameservers = vec!["223.5.5.5".to_string(), "119.29.29.29".to_string()];
    }
    let outcome = flux_core::parse_subscription(&text, "builtin");
    let mut proxies = Vec::new();
    let mut names: Vec<serde_json::Value> = Vec::new();
    let mut used: std::collections::HashMap<String, i32> = std::collections::HashMap::new();

    for (i, node) in outcome.nodes.iter().enumerate() {
        let Some(obj) = node.clash.clone() else { continue };
        // 同名节点加后缀，保证 clash 里名字唯一
        let base = node.name.clone();
        let cnt = used.entry(base.clone()).or_insert(0);
        let alias = if *cnt > 0 { format!("{base} #{}", *cnt) } else { base.clone() };
        *cnt += 1;
        let mut val = obj;
        if let serde_json::Value::Object(map) = &mut val {
            map.insert("name".into(), serde_json::Value::String(alias.clone()));
        }
        proxies.push(val);
        names.push(json!({ "index": i, "name": alias }));
    }

    if proxies.is_empty() {
        return reply(&mut env, json!({ "ok": false, "error": "没有可用的内核协议节点" }));
    }

    let mut group: Vec<String> = names
        .iter()
        .filter_map(|n| n.get("name").and_then(|v| v.as_str()).map(|s| s.to_string()))
        .collect();
    if let Some(n) = names.iter().find(|n| n.get("index").and_then(|v| v.as_i64()) == Some(selected as i64))
    {
        if let Some(name) = n.get("name").and_then(|v| v.as_str()) {
            group.retain(|x| x != name);
            group.insert(0, name.to_string());
        }
    }

    let cfg = json!({
        "mixed-port": mixed_port,
        "allow-lan": false,
        "bind-address": "127.0.0.1",
        "mode": "rule",
        "log-level": "info",
        "ipv6": true,
        "unified-delay": true,
        "tcp-concurrent": true,
        "external-controller": "127.0.0.1:9090",
        "dns": {
            "enable": true,
            "ipv6": false,
            "nameserver": nameservers
        },
        "proxies": proxies,
        "proxy-groups": [{
            "name": "PROXY",
            "type": "select",
            "proxies": group
        }],
        "rules": [
            // 本机与内网直连，避免把流量绕进代理
            "DOMAIN-SUFFIX,localhost,DIRECT",
            "IP-CIDR,127.0.0.0/8,DIRECT,no-resolve",
            "IP-CIDR,10.0.0.0/8,DIRECT,no-resolve",
            "IP-CIDR,172.16.0.0/12,DIRECT,no-resolve",
            "IP-CIDR,192.168.0.0/16,DIRECT,no-resolve",
            "IP-CIDR,100.64.0.0/10,DIRECT,no-resolve",
            "IP-CIDR,100.100.0.0/16,DIRECT,no-resolve",
            "MATCH,PROXY"
        ]
    });
    reply(
        &mut env,
        json!({ "ok": true, "yaml": cfg.to_string(), "nodes": names }),
    )
}

/// Build a runnable mihomo config (JSON is valid YAML) for one node.
#[no_mangle]
pub extern "system" fn Java_com_mcajun87_fluxtunnel_compose_NativeBridge_buildEngineYaml<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    body: JString<'l>,
    index: jint,
    mixed_port: jint,
) -> jstring {
    let text: String = match env.get_string(&body) {
        Ok(s) => s.into(),
        Err(e) => {
            return reply(&mut env, json!({ "ok": false, "error": format!("bad string: {e}") }));
        }
    };
    let outcome = flux_core::parse_subscription(&text, "builtin");
    let node = match outcome.nodes.get(index.max(0) as usize) {
        Some(n) => n,
        None => {
            return reply(&mut env, json!({ "ok": false, "error": "节点下标越界" }));
        }
    };
    let mut proxy = match node.clash.clone() {
        Some(v) => v,
        None => {
            return reply(
                &mut env,
                json!({ "ok": false, "error": format!("{} 协议内核不支持", node.protocol.as_str()) }),
            );
        }
    };
    // 分组里引用的是解析出的显示名，这里强制对齐，避免 clash 对象自带名字和显示名不一致。
    if let serde_json::Value::Object(map) = &mut proxy {
        map.insert("name".into(), serde_json::Value::String(node.name.clone()));
    }
    let cfg = json!({
        "mixed-port": mixed_port,
        "allow-lan": false,
        "bind-address": "127.0.0.1",
        "mode": "rule",
        "log-level": "info",
        "ipv6": true,
        "unified-delay": true,
        "tcp-concurrent": true,
        "external-controller": "127.0.0.1:9090",
        "dns": {
            "enable": true,
            "ipv6": false,
            "nameserver": ["223.5.5.5", "119.29.29.29"]
        },
        "proxies": [proxy],
        "proxy-groups": [{
            "name": "PROXY",
            "type": "select",
            "proxies": [node.name.clone()]
        }],
        "rules": ["MATCH,PROXY"]
    });
    reply(&mut env, json!({ "ok": true, "yaml": cfg.to_string() }))
}

/// Real TCP handshake latency to a node's server:port.
/// Returns milliseconds, or -1 when unreachable / timeout.
#[no_mangle]
pub extern "system" fn Java_com_mcajun87_fluxtunnel_compose_NativeBridge_tcpPing<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    host: JString<'l>,
    port: jint,
    timeout_ms: jint,
) -> jint {
    let target: String = match env.get_string(&host) {
        Ok(s) => s.into(),
        Err(_) => return -1,
    };
    let port = port as u16;
    let timeout = Duration::from_millis(timeout_ms.max(1) as u64);
    let started = Instant::now();
    let addrs = match (target.as_str(), port).to_socket_addrs() {
        Ok(a) => a,
        Err(_) => return -1,
    };
    for addr in addrs {
        if TcpStream::connect_timeout(&addr, timeout).is_ok() {
            return started.elapsed().as_millis() as jint;
        }
    }
    -1
}

