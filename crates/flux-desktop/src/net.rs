//! Local controller client (mihomo REST API), subscription download and exit
//! IP probe. No external HTTP crates needed for the controller: it is plain
//! HTTP on 127.0.0.1, so a minimal `TcpStream` request is enough.

use serde_json::Value;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

/// RFC 3986 percent-encoding for path segments / query values.
pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.as_bytes() {
        let keep = b.is_ascii_alphanumeric() || matches!(*b, b'-' | b'_' | b'.' | b'~');
        if keep {
            out.push(*b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn decode_chunked(body: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    loop {
        let Some((size_line, after)) = rest.split_once("\r\n") else {
            break;
        };
        let size = usize::from_str_radix(size_line.trim().split(';').next().unwrap_or("0"), 16)
            .unwrap_or(0);
        if size == 0 {
            break;
        }
        if after.len() < size {
            break;
        }
        out.push_str(&after[..size]);
        rest = after[size..].strip_prefix("\r\n").unwrap_or(&after[size..]);
    }
    out
}

/// One request against the local mihomo controller. `path` starts with `/`.
pub fn http_local(
    method: &str,
    port: u16,
    secret: &str,
    path: &str,
    body: Option<&str>,
    timeout_ms: u64,
) -> Result<HttpResponse, String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(1200))
        .map_err(|e| format!("连不上控制端口 127.0.0.1:{port}: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(timeout_ms)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(2000)));
    let payload = body.unwrap_or("");
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nAccept: application/json\r\n"
    );
    if !secret.is_empty() {
        req.push_str(&format!("Authorization: Bearer {secret}\r\n"));
    }
    if body.is_some() {
        req.push_str("Content-Type: application/json\r\n");
    }
    req.push_str(&format!("Content-Length: {}\r\n\r\n", payload.len()));
    req.push_str(payload);
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("写入控制端口失败: {e}"))?;
    let mut raw = Vec::new();
    let _ = stream.read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw).to_string();
    let Some((head, body)) = text.split_once("\r\n\r\n") else {
        return Err("控制器响应不完整".to_string());
    };
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    let chunked = head.to_ascii_lowercase().contains("transfer-encoding: chunked");
    let body = if chunked {
        decode_chunked(body)
    } else {
        body.to_string()
    };
    Ok(HttpResponse { status, body })
}

/// `GET /version` → version string when the controller is up.
pub fn version(port: u16, secret: &str) -> Option<String> {
    let resp = http_local("GET", port, secret, "/version", None, 800).ok()?;
    if resp.status != 200 {
        return None;
    }
    let value: Value = serde_json::from_str(&resp.body).ok()?;
    value
        .get("version")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

/// Switch the node selected inside a proxy group (`PROXY` by default).
pub fn select(port: u16, secret: &str, group: &str, name: &str) -> Result<(), String> {
    let path = format!("/proxies/{}", percent_encode(group));
    let body = serde_json::json!({ "name": name }).to_string();
    let resp = http_local("PUT", port, secret, &path, Some(&body), 4000)?;
    if (200..300).contains(&resp.status) {
        Ok(())
    } else {
        Err(format!("切换节点失败 (HTTP {})", resp.status))
    }
}

/// Real proxy delay test (`GET /proxies/{name}/delay`). Returns ms or -1.
pub fn delay(port: u16, secret: &str, name: &str, url: &str, timeout_ms: u64) -> i64 {
    let path = format!(
        "/proxies/{}/delay?url={}&timeout={}",
        percent_encode(name),
        percent_encode(url),
        timeout_ms
    );
    let Ok(resp) = http_local("GET", port, secret, &path, None, timeout_ms + 2500) else {
        return -1;
    };
    if resp.status != 200 {
        return -1;
    }
    serde_json::from_str::<Value>(&resp.body)
        .ok()
        .and_then(|v| v.get("delay").and_then(|d| d.as_i64()))
        .unwrap_or(-1)
}

pub fn patch_mode(port: u16, secret: &str, mode: &str) -> Result<(), String> {
    let body = serde_json::json!({ "mode": mode }).to_string();
    let resp = http_local("PATCH", port, secret, "/configs", Some(&body), 3000)?;
    if (200..300).contains(&resp.status) {
        Ok(())
    } else {
        Err(format!("切换模式失败 (HTTP {})", resp.status))
    }
}

pub fn connections(port: u16, secret: &str) -> Result<Value, String> {
    let resp = http_local("GET", port, secret, "/connections", None, 2500)?;
    if resp.status != 200 {
        return Err(format!("HTTP {}", resp.status));
    }
    serde_json::from_str(&resp.body).map_err(|e| e.to_string())
}

pub fn close_connection(port: u16, secret: &str, id: &str) -> Result<(), String> {
    let path = format!("/connections/{}", percent_encode(id));
    let resp = http_local("DELETE", port, secret, &path, None, 2500)?;
    if (200..300).contains(&resp.status) {
        Ok(())
    } else {
        Err(format!("HTTP {}", resp.status))
    }
}

pub fn close_all_connections(port: u16, secret: &str) -> Result<(), String> {
    let resp = http_local("DELETE", port, secret, "/connections", None, 2500)?;
    if (200..300).contains(&resp.status) {
        Ok(())
    } else {
        Err(format!("HTTP {}", resp.status))
    }
}

pub fn rules(port: u16, secret: &str) -> Result<Vec<(String, String, String)>, String> {
    let resp = http_local("GET", port, secret, "/rules", None, 2500)?;
    if resp.status != 200 {
        return Err(format!("HTTP {}", resp.status));
    }
    let value: Value = serde_json::from_str(&resp.body).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for item in value["rules"].as_array().cloned().unwrap_or_default() {
        out.push((
            item["type"].as_str().unwrap_or("").to_string(),
            item["payload"].as_str().unwrap_or("").to_string(),
            item["proxy"].as_str().unwrap_or("").to_string(),
        ));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Subscription download
// ---------------------------------------------------------------------------

const MIRRORS: &[&str] = &[
    "https://ghproxy.net/",
    "https://ghfast.top/",
    "https://gh-proxy.com/",
    "https://ghproxy.cc/",
];

fn candidates(raw: &str) -> Vec<String> {
    let mut list = vec![raw.to_string()];
    for mirror in MIRRORS {
        if !raw.starts_with(mirror) {
            list.push(format!("{mirror}{raw}"));
        }
    }
    if let Some(rest) = raw.strip_prefix("https://raw.githubusercontent.com/") {
        list.push(format!("https://raw.gitmirror.com/{rest}"));
        list.push(format!("https://raw.githack.com/{rest}"));
        let parts: Vec<&str> = rest.splitn(4, '/').collect();
        if parts.len() == 4 {
            list.push(format!(
                "https://cdn.jsdelivr.net/gh/{}@{}/{}",
                parts[0..2].join("/"),
                parts[2],
                parts[3]
            ));
        }
    }
    let mut seen = std::collections::HashSet::new();
    list.retain(|item| seen.insert(item.clone()));
    list
}

fn build_agent(via_proxy: Option<u16>) -> Result<ureq::Agent, String> {
    // Use the OS TLS stack (OpenSSL / SChannel on Windows) so the system trust
    // store, including enterprise/campus proxies, is respected.
    let connector = native_tls::TlsConnector::builder()
        .build()
        .map_err(|e| format!("初始化 TLS 失败: {e}"))?;
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(12))
        .timeout_read(Duration::from_secs(90))
        .timeout_write(Duration::from_secs(20))
        .user_agent("FluxTunnel/0.1 (v2rayN-compatible)")
        .tls_connector(std::sync::Arc::new(connector));
    if let Some(port) = via_proxy {
        let proxy = ureq::Proxy::new(&format!("http://127.0.0.1:{port}"))
            .map_err(|e| format!("本地代理地址无效: {e}"))?;
        builder = builder.proxy(proxy);
    }
    Ok(builder.build())
}

/// Download a subscription body, trying community mirrors when the raw host is
/// not reachable. `via_proxy` routes the request through the local mixed port
/// (same idea as v2rayN's "通过代理更新订阅").
pub fn download_subscription(
    url: &str,
    via_proxy: Option<u16>,
    mut log: impl FnMut(String),
) -> Result<String, String> {
    let agent = build_agent(via_proxy)?;
    let mut last_error = String::from("没有尝试任何地址");
    for candidate in candidates(url) {
        let result = agent.get(&candidate).call();
        match result {
            Ok(resp) => {
                // ureq's into_string() caps bodies at 10 MB; real aggregator
                // subscriptions can be larger, so read the stream with our own cap.
                const MAX_BODY: u64 = 64 * 1024 * 1024;
                let mut buf = Vec::new();
                match resp.into_reader().take(MAX_BODY + 1).read_to_end(&mut buf) {
                    Ok(_) if buf.len() as u64 > MAX_BODY => {
                        last_error = format!("{candidate}: 响应超过 64 MB，已放弃");
                    }
                    Ok(_) if buf.is_empty() => {
                        last_error = format!("{candidate}: 响应为空");
                    }
                    Ok(_) => {
                        let text = String::from_utf8_lossy(&buf).into_owned();
                        if !text.trim().is_empty() {
                            log(format!("订阅下载成功: {candidate}（{} 字节）", text.len()));
                            return Ok(text);
                        }
                        last_error = format!("{candidate}: 响应为空");
                    }
                    Err(e) => {
                        last_error = format!("{candidate}: 读取失败 {e}");
                    }
                }
            }
            Err(ureq::Error::Status(code, _)) => {
                last_error = format!("{candidate}: HTTP {code}");
            }
            Err(e) => {
                last_error = format!("{candidate}: {e}");
            }
        }
        log(format!("下载尝试失败 {last_error}"));
    }
    Err(last_error)
}

// ---------------------------------------------------------------------------
// Exit IP probe (through the local mixed port)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct ExitInfo {
    pub ip: String,
    pub country: String,
    pub region: String,
    pub city: String,
    pub isp: String,
    pub colo: String,
    pub ms: u64,
}

/// Probe the configured connection-info URL through the local mixed port.
/// Understands Cloudflare `speed.cloudflare.com/meta`, ip.sb style JSON and
/// Cloudflare `cdn-cgi/trace` text.
pub fn check_exit(port: u16, url: &str) -> Result<ExitInfo, String> {
    let agent = build_agent(Some(port))?;
    let scheme_end = url.find("://").map(|i| i + 3).unwrap_or(0);
    let slash = url[scheme_end..].find('/').map(|i| scheme_end + i);
    let referer = match slash {
        Some(i) => url[..=i].to_string(),
        None => format!("{url}/"),
    };
    let t0 = Instant::now();
    let resp = agent
        .get(url)
        .set("Accept", "application/json, text/plain, */*")
        .set("Referer", &referer)
        .call()
        .map_err(|e| match e {
            ureq::Error::Status(code, _) => format!("HTTP {code}"),
            other => format!("请求失败: {other}"),
        })?;
    let body = resp.into_string().map_err(|e| format!("读取响应失败: {e}"))?;
    let ms = t0.elapsed().as_millis() as u64;

    if let Ok(value) = serde_json::from_str::<Value>(&body) {
        let s = |keys: &[&str]| -> String {
            for key in keys {
                if let Some(v) = value.get(*key).and_then(|v| v.as_str()) {
                    if !v.trim().is_empty() {
                        return v.to_string();
                    }
                }
            }
            String::new()
        };
        let colo = value
            .get("colo")
            .and_then(|c| c.get("iata"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .or_else(|| value.get("colo").and_then(|v| v.as_str()).map(|s| s.to_string()))
            .unwrap_or_default();
        let ip = s(&["ip", "clientIp", "query"]);
        if !ip.is_empty() {
            return Ok(ExitInfo {
                ip,
                country: s(&["country", "countryCode"]),
                region: s(&["region", "regionName"]),
                city: s(&["city"]),
                isp: s(&["isp", "organization", "asOrganization", "org"]),
                colo,
                ms,
            });
        }
    }
    // cdn-cgi/trace key=value text
    let mut ip = String::new();
    let mut colo = String::new();
    let mut loc = String::new();
    for line in body.lines() {
        if let Some(v) = line.strip_prefix("ip=") {
            ip = v.to_string();
        } else if let Some(v) = line.strip_prefix("loc=") {
            loc = v.to_string();
        } else if let Some(v) = line.strip_prefix("colo=") {
            colo = v.to_string();
        }
    }
    if !ip.is_empty() {
        return Ok(ExitInfo {
            ip,
            country: loc,
            region: String::new(),
            city: String::new(),
            isp: String::new(),
            colo,
            ms,
        });
    }
    Err("响应里没有找到 IP 字段".to_string())
}