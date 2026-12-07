use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use percent_encoding::percent_decode_str;

/// Decode a Base64 string in any of the variants found in subscriptions.
pub fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let cleaned: String = input.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    if cleaned.is_empty() {
        return None;
    }
    let unpadded = cleaned.trim_end_matches('=');
    for engine in [&URL_SAFE_NO_PAD, &STANDARD_NO_PAD, &URL_SAFE, &STANDARD] {
        if let Ok(bytes) = engine.decode(unpadded) {
            return Some(bytes);
        }
        if let Ok(bytes) = engine.decode(cleaned.as_bytes()) {
            return Some(bytes);
        }
    }
    None
}

pub fn decode_base64_string(input: &str) -> Option<String> {
    decode_base64(input).map(|b| String::from_utf8_lossy(&b).into_owned())
}

pub fn percent_decode(input: &str) -> String {
    percent_decode_str(input).decode_utf8_lossy().into_owned()
}

/// Split `host:port`, supporting bracketed IPv6 literals.
pub fn split_host_port(input: &str) -> Option<(String, u16)> {
    let input = input.trim();
    if input.starts_with('[') {
        let end = input.find(']')?;
        let host = &input[1..end];
        let rest = input[end + 1..].strip_prefix(':')?;
        let port = rest.parse::<u16>().ok()?;
        if host.is_empty() || port == 0 {
            return None;
        }
        return Some((host.to_string(), port));
    }
    let (host, port) = input.rsplit_once(':')?;
    let port = port.parse::<u16>().ok()?;
    let host = host.trim();
    if host.is_empty() || port == 0 {
        return None;
    }
    Some((host.to_string(), port))
}

/// Remove control characters and clamp the visible length.
pub fn sanitize_name(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut last_space = false;
    for ch in input.chars() {
        if ch.is_control() || ch == '\u{200b}' || ch == '\u{feff}' {
            continue;
        }
        if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    let trimmed = out.trim();
    trimmed.chars().take(90).collect()
}

pub fn truncate_chars(input: &str, max: usize) -> String {
    input.chars().take(max).collect()
}

/// FNV-1a 64-bit; stable across processes and releases.
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

pub fn stable_id(input: &str) -> u64 {
    // JavaScript numbers are IEEE-754 doubles and only represent integers up
    // to 2^53 exactly. Node ids cross the Tauri IPC boundary as JSON numbers,
    // so keep them inside that range or the UI will send rounded ids back and
    // engine lookups fail.
    fnv1a_64(input.as_bytes()) & ((1u64 << 53) - 1)
}

pub fn now_ts() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Extract an ISO-3166 alpha-2 country hint from a node name.
pub fn country_from_name(name: &str) -> Option<String> {
    // 1) Regional-indicator flag emoji.
    let chars: Vec<char> = name.chars().collect();
    for pair in chars.windows(2) {
        let a = pair[0] as u32;
        let b = pair[1] as u32;
        if (0x1F1E6..=0x1F1FF).contains(&a) && (0x1F1E6..=0x1F1FF).contains(&b) {
            let first = (b'A' + (a - 0x1F1E6) as u8) as char;
            let second = (b'A' + (b - 0x1F1E6) as u8) as char;
            return Some(format!("{first}{second}"));
        }
    }

    // 2) Chinese country names commonly used by Chinese node providers.
    const ZH: &[(&str, &str)] = &[
        ("美国", "US"),
        ("日本", "JP"),
        ("香港", "HK"),
        ("台湾", "TW"),
        ("新加坡", "SG"),
        ("韩国", "KR"),
        ("德国", "DE"),
        ("法国", "FR"),
        ("英国", "GB"),
        ("荷兰", "NL"),
        ("加拿大", "CA"),
        ("俄罗斯", "RU"),
        ("印度", "IN"),
        ("土耳其", "TR"),
        ("巴西", "BR"),
        ("澳大利亚", "AU"),
        ("意大利", "IT"),
        ("西班牙", "ES"),
        ("芬兰", "FI"),
        ("瑞典", "SE"),
        ("瑞士", "CH"),
        ("波兰", "PL"),
        ("奥地利", "AT"),
        ("爱尔兰", "IE"),
        ("挪威", "NO"),
        ("丹麦", "DK"),
        ("捷克", "CZ"),
        ("罗马尼亚", "RO"),
        ("乌克兰", "UA"),
        ("越南", "VN"),
        ("泰国", "TH"),
        ("马来西亚", "MY"),
        ("印尼", "ID"),
        ("印度尼西亚", "ID"),
        ("菲律宾", "PH"),
        ("阿根廷", "AR"),
        ("南非", "ZA"),
        ("阿联酋", "AE"),
        ("以色列", "IL"),
        ("伊朗", "IR"),
        ("墨西哥", "MX"),
        ("智利", "CL"),
        ("埃及", "EG"),
        ("尼日利亚", "NG"),
        ("巴基斯坦", "PK"),
        ("孟加拉", "BD"),
        ("中国", "CN"),
        ("澳门", "MO"),
        ("蒙古", "MN"),
        ("新西兰", "NZ"),
        ("葡萄牙", "PT"),
        ("希腊", "GR"),
        ("匈牙利", "HU"),
        ("保加利亚", "BG"),
        ("塞尔维亚", "RS"),
        ("哈萨克斯坦", "KZ"),
        ("沙特", "SA"),
        ("卡塔尔", "QA"),
        ("科威特", "KW"),
        ("哥伦比亚", "CO"),
        ("秘鲁", "PE"),
        ("委内瑞拉", "VE"),
    ];
    for (needle, code) in ZH {
        if name.contains(needle) {
            return Some((*code).to_string());
        }
    }

    // 3) Two-letter uppercase tokens such as `US_2`, `GB TROJAN-08`.
    let mut token = String::new();
    let mut tokens: Vec<String> = Vec::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            token.push(ch);
        } else if !token.is_empty() {
            tokens.push(std::mem::take(&mut token));
        }
    }
    if !token.is_empty() {
        tokens.push(token);
    }
    for token in tokens {
        if token.len() == 2 && token.chars().all(|c| c.is_ascii_uppercase()) {
            // Avoid matching things like "IP", "WS", "TCP", "TLS".
            const IGNORE: &[&str] = &["IP", "WS", "TCP", "TLS", "UDP", "SS", "VM", "VL", "HY", "TU", "WG", "ID"];
            if !IGNORE.contains(&token.as_str()) {
                return Some(token);
            }
        }
    }
    None
}

/// Parses the "current exit" probe response. Accepts JSON endpoints
/// (`clientIp` / `ip` / `origin`) and Cloudflare's plain `key=value` trace,
/// which is far more reliable through free nodes than `speed.cloudflare.com`
/// (that one answers 403 `{}` on many of them).
pub fn parse_exit_info(text: &str) -> Option<(String, Option<String>)> {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(text) {
        for key in ["clientIp", "clientIP", "ip", "client_ip", "query", "origin"] {
            if let Some(raw) = value.get(key).and_then(|entry| entry.as_str()) {
                let first = raw.split(',').next().unwrap_or("").trim();
                if !first.is_empty() {
                    return Some((first.to_string(), None));
                }
            }
        }
    }
    let mut ip = None;
    let mut loc = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(value) = trimmed.strip_prefix("ip=") {
            let value = value.trim();
            if !value.is_empty() {
                ip = Some(value.to_string());
            }
        } else if let Some(value) = trimmed.strip_prefix("loc=") {
            let value = value.trim();
            if !value.is_empty() {
                loc = Some(value.to_string());
            }
        }
    }
    ip.map(|value| (value, loc))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_base64_variants() {
        assert_eq!(decode_base64_string("aGVsbG8=").unwrap(), "hello");
        assert_eq!(decode_base64_string("aGVsbG8").unwrap(), "hello");
        assert_eq!(decode_base64_string("aGVsbG8h").unwrap(), "hello!");
    }

    #[test]
    fn splits_ipv6_host_port() {
        assert_eq!(
            split_host_port("[2001:db8::1]:443"),
            Some(("2001:db8::1".to_string(), 443))
        );
        assert_eq!(
            split_host_port("example.com:8443"),
            Some(("example.com".to_string(), 8443))
        );
    }

    #[test]
    fn detects_country() {
        assert_eq!(country_from_name("🇺🇸 US_2"), Some("US".to_string()));
        assert_eq!(country_from_name("日本 东京 01"), Some("JP".to_string()));
        assert_eq!(country_from_name("HK_93 | 114KB/s"), Some("HK".to_string()));
    }

    #[test]
    fn parses_exit_info_from_json_and_trace() {
        assert_eq!(
            parse_exit_info(r#"{"clientIp":"200.181.82.226"}"#),
            Some(("200.181.82.226".to_string(), None))
        );
        assert_eq!(
            parse_exit_info(r#"{"origin":"1.2.3.4, 5.6.7.8"}"#),
            Some(("1.2.3.4".to_string(), None))
        );
        let trace = "fl=582f196\nh=www.cloudflare.com\nip=200.181.82.226\nts=1\nloc=HK\n";
        assert_eq!(
            parse_exit_info(trace),
            Some(("200.181.82.226".to_string(), Some("HK".to_string())))
        );
        assert_eq!(parse_exit_info("{}"), None);
    }
}
