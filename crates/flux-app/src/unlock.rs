//! 流媒体解锁检测。
//!
//! 判定逻辑逐项照 Clash Verge Rev 的 `clash-verge-media-unlock` crate：
//! 每个服务用自己的一套接口和状态字符串，地区取出口 IP 的国家码并转成旗帜
//! emoji；请求统一走本地混合端口（127.0.0.1:<mixed-port>），单项 15 秒超时。

use crate::state::AppState;
use chrono::Local;
use reqwest::{header::USER_AGENT, Client, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;
use tauri::State;

pub const BILIBILI_CHINA_MAINLAND: &str = "哔哩哔哩大陆";
pub const BILIBILI_HK_MC_TW: &str = "哔哩哔哩港澳台";
pub const BAHAMUT_ANIME: &str = "Bahamut Anime";
pub const CHATGPT_WEB: &str = "ChatGPT Web";
pub const CLAUDE: &str = "Claude";
pub const DISNEY: &str = "Disney+";
pub const GEMINI: &str = "Gemini";
pub const MUSE_AI: &str = "Muse AI";
pub const NETFLIX: &str = "Netflix";
pub const PRIME_VIDEO: &str = "Prime Video";
pub const SPOTIFY: &str = "Spotify";
pub const TIKTOK: &str = "TikTok";
pub const YOUTUBE_PREMIUM: &str = "YouTube Premium";

pub const ALL_NAMES: [&str; 13] = [
    BILIBILI_CHINA_MAINLAND,
    BILIBILI_HK_MC_TW,
    CHATGPT_WEB,
    CLAUDE,
    GEMINI,
    MUSE_AI,
    YOUTUBE_PREMIUM,
    BAHAMUT_ANIME,
    NETFLIX,
    DISNEY,
    PRIME_VIDEO,
    SPOTIFY,
    TIKTOK,
];

const ITEM_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Serialize)]
pub struct UnlockItem {
    pub name: String,
    pub status: String,
    pub region: Option<String>,
    pub check_time: Option<String>,
}

impl UnlockItem {
    fn checked(name: &str, status: impl Into<String>, region: Option<String>) -> Self {
        Self {
            name: name.to_string(),
            status: status.into(),
            region,
            check_time: Some(Local::now().format("%Y-%m-%d %H:%M:%S").to_string()),
        }
    }

    fn checked_region(name: &str, status: impl Into<String>, country_code: &str) -> Self {
        Self::checked(name, status, Some(region_label(country_code)))
    }

    fn pending(name: &str) -> Self {
        Self {
            name: name.to_string(),
            status: "Pending".to_string(),
            region: None,
            check_time: None,
        }
    }
}

fn region_label(code: &str) -> String {
    let upper = code.trim().to_ascii_uppercase();
    // 三位码（Gemini 会返回 CHN/RUS/BLR 这种）先折成两位。
    let alpha2 = match upper.as_str() {
        "CHN" => "CN".to_string(),
        "RUS" => "RU".to_string(),
        "BLR" => "BY".to_string(),
        "CUB" => "CU".to_string(),
        "IRN" => "IR".to_string(),
        "PRK" => "KP".to_string(),
        "SYR" => "SY".to_string(),
        "HKG" => "HK".to_string(),
        "MAC" => "MO".to_string(),
        _ => upper,
    };
    // 与 Clash Verge Rev 一致：国旗 emoji + 两位码，前端用打包的 Twemoji 字体渲染国旗。
    let bytes = alpha2.as_bytes();
    if bytes.len() != 2 || !bytes.iter().all(u8::is_ascii_uppercase) {
        return alpha2;
    }
    let first = 0x1F1E6u32 + (bytes[0] as u32) - ('A' as u32);
    let second = 0x1F1E6u32 + (bytes[1] as u32) - ('A' as u32);
    match (char::from_u32(first), char::from_u32(second)) {
        (Some(a), Some(b)) => format!("{a}{b}{alpha2}"),
        _ => alpha2,
    }
}

async fn get_text(client: &Client, url: &str) -> Option<String> {
    client.get(url).send().await.ok()?.text().await.ok()
}

async fn get_trace_location(client: &Client, url: &str) -> Option<String> {
    get_text(client, url)
        .await?
        .lines()
        .find_map(|line| line.strip_prefix("loc="))
        .map(str::to_owned)
}

fn extract_quoted_field<'a>(body: &'a str, key: &str) -> Option<&'a str> {
    let (_, rest) = body.split_once(&format!(r#""{key}""#))?;
    let value = rest.split_once(':')?.1.trim_start();
    let value = value.strip_prefix('"')?;
    Some(value.split_once('"')?.0)
}

fn classify_restricted_status(status: StatusCode) -> Option<&'static str> {
    if matches!(
        status,
        StatusCode::FORBIDDEN | StatusCode::UNAVAILABLE_FOR_LEGAL_REASONS
    ) {
        Some("No")
    } else if !status.is_success() {
        Some("Failed")
    } else {
        None
    }
}

fn find_string<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    match value {
        Value::Object(map) => map
            .get(key)
            .and_then(Value::as_str)
            .or_else(|| map.values().find_map(|v| find_string(v, key))),
        Value::Array(array) => array.iter().find_map(|v| find_string(v, key)),
        _ => None,
    }
}

fn find_bool(value: &Value, key: &str) -> Option<bool> {
    match value {
        Value::Object(map) => map
            .get(key)
            .and_then(Value::as_bool)
            .or_else(|| map.values().find_map(|v| find_bool(v, key))),
        Value::Array(array) => array.iter().find_map(|v| find_bool(v, key)),
        _ => None,
    }
}

// ---- 各项检测 ----------------------------------------------------------

async fn check_chatgpt(client: &Client) -> UnlockItem {
    let region = get_trace_location(client, "https://chat.openai.com/cdn-cgi/trace")
        .await
        .map(|loc| region_label(&loc));

    let status = get_text(client, "https://api.openai.com/compliance/cookie_requirements")
        .await
        .map(|body| {
            if body.to_ascii_lowercase().contains("unsupported_country") {
                "Unsupported Country/Region"
            } else {
                "Yes"
            }
        })
        .unwrap_or("Failed");

    UnlockItem::checked(CHATGPT_WEB, status, region)
}

const CLAUDE_BLOCKED: &[&str] = &["AF", "BY", "CN", "CU", "HK", "IR", "KP", "MO", "RU", "SY"];

async fn check_claude(client: &Client) -> UnlockItem {
    let Some(code) = get_trace_location(client, "https://claude.ai/cdn-cgi/trace")
        .await
        .map(|code| code.trim().to_ascii_uppercase())
    else {
        return UnlockItem::checked(CLAUDE, "Failed", None);
    };
    let status = if CLAUDE_BLOCKED.contains(&code.as_str()) {
        "No"
    } else {
        "Yes"
    };
    UnlockItem::checked_region(CLAUDE, status, &code)
}

const GEMINI_BLOCKED: [&str; 9] = ["CHN", "RUS", "BLR", "CUB", "IRN", "PRK", "SYR", "HKG", "MAC"];

async fn check_gemini(client: &Client) -> UnlockItem {
    let Ok(response) = client.get("https://gemini.google.com").send().await else {
        return UnlockItem::checked(GEMINI, "Failed", None);
    };
    let Ok(body) = response.text().await else {
        return UnlockItem::checked(GEMINI, "Failed", None);
    };
    let Some(code) = body
        .split_once(",2,1,200,\"")
        .and_then(|(_, rest)| rest.get(..3))
        .filter(|code| code.bytes().all(|c| c.is_ascii_uppercase()))
    else {
        return UnlockItem::checked(GEMINI, "Failed", None);
    };
    let status = if GEMINI_BLOCKED.contains(&code) {
        "No"
    } else {
        "Yes"
    };
    UnlockItem::checked_region(GEMINI, status, code)
}

fn youtube_status(status: StatusCode, body: &str) -> &'static str {
    let body = body.to_ascii_lowercase();
    if [
        "youtube premium is not available in your country",
        "premium is not available in your country",
        "premium is not available in your region",
    ]
    .iter()
    .any(|text| body.contains(text))
    {
        return "No";
    }
    if status.is_success()
        && ["youtube premium", "ad-free", r#""browseid":"spunlimited""#]
            .iter()
            .any(|text| body.contains(text))
    {
        "Yes"
    } else {
        "Failed"
    }
}

fn youtube_region(body: &str) -> Option<String> {
    ["GL", "countryCode", "country_code"]
        .iter()
        .find_map(|key| extract_quoted_field(body, key))
        .or_else(|| {
            let rest = body
                .split_once(r#"id="country-code""#)
                .or_else(|| body.split_once("id='country-code'"))?
                .1;
            let value = rest.split_once('>')?.1.split_once('<')?.0.trim();
            (!value.is_empty()).then_some(value)
        })
        .map(|code| region_label(code))
}

async fn check_youtube(client: &Client) -> UnlockItem {
    let Ok(response) = client.get("https://www.youtube.com/premium?hl=en").send().await else {
        return UnlockItem::checked(YOUTUBE_PREMIUM, "Failed", None);
    };
    let status = response.status();
    let Ok(body) = response.text().await else {
        return UnlockItem::checked(YOUTUBE_PREMIUM, "Failed", None);
    };
    let region = youtube_region(&body);
    UnlockItem::checked(YOUTUBE_PREMIUM, youtube_status(status, &body), region)
}

const NETFLIX_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Deserialize)]
struct FastResponse {
    targets: Vec<FastTarget>,
}

#[derive(Deserialize)]
struct FastTarget {
    location: FastLocation,
}

#[derive(Deserialize)]
struct FastLocation {
    country: String,
}

async fn netflix_title(client: &Client, id: &str) -> reqwest::Result<StatusCode> {
    client
        .get(format!("https://www.netflix.com/title/{id}"))
        .timeout(NETFLIX_REQUEST_TIMEOUT)
        .send()
        .await
        .map(|res| res.status())
}

async fn netflix_region(client: &Client) -> UnlockItem {
    let response = match client
        .get("https://www.netflix.com/title/80018499")
        .timeout(NETFLIX_REQUEST_TIMEOUT)
        .send()
        .await
    {
        Ok(res) => res,
        Err(_) => return UnlockItem::checked(NETFLIX, "Yes (但无法获取区域)", None),
    };
    let region = response
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .and_then(|location| location.split('/').nth(3))
        .and_then(|region| region.split('-').next())
        .filter(|region| !region.is_empty())
        .unwrap_or("us")
        .to_string();
    UnlockItem::checked_region(NETFLIX, "Yes", &region)
}

async fn netflix_cdn(client: &Client) -> UnlockItem {
    let response = match client
        .get("https://api.fast.com/netflix/speedtest/v2?https=true&token=YXNkZmFzZGxmbnNkYWZoYXNkZmhrYWxm&urlCount=5")
        .timeout(NETFLIX_REQUEST_TIMEOUT)
        .send()
        .await
    {
        Ok(res) => res,
        Err(_) => return UnlockItem::checked(NETFLIX, "Failed (CDN API)", None),
    };

    if response.status() == StatusCode::FORBIDDEN {
        return UnlockItem::checked(NETFLIX, "No (IP Banned By Netflix)", None);
    }

    match response.json::<FastResponse>().await {
        Ok(data) => data
            .targets
            .first()
            .map(|target| UnlockItem::checked_region(NETFLIX, "Yes", &target.location.country))
            .unwrap_or_else(|| UnlockItem::checked(NETFLIX, "Unknown", None)),
        Err(_) => UnlockItem::checked(NETFLIX, "Failed (解析错误)", None),
    }
}

async fn check_netflix(client: &Client) -> UnlockItem {
    let cdn = netflix_cdn(client).await;
    if cdn.status == "Yes" || cdn.status.starts_with("No") {
        return cdn;
    }

    let (r1, r2) = tokio::join!(
        netflix_title(client, "81280792"),
        netflix_title(client, "70143836"),
    );
    let (Ok(status1), Ok(status2)) = (r1, r2) else {
        return UnlockItem::checked(NETFLIX, "Failed", None);
    };

    if status1 == StatusCode::NOT_FOUND && status2 == StatusCode::NOT_FOUND {
        return UnlockItem::checked(NETFLIX, "Originals Only", None);
    }
    if status1 == StatusCode::FORBIDDEN || status2 == StatusCode::FORBIDDEN {
        return UnlockItem::checked(NETFLIX, "No", None);
    }
    if [status1, status2]
        .iter()
        .any(|s| matches!(*s, StatusCode::OK | StatusCode::MOVED_PERMANENTLY))
    {
        return netflix_region(client).await;
    }
    UnlockItem::checked(
        NETFLIX,
        format!("Failed (状态码: {status1}_{status2})"),
        None,
    )
}

const DISNEY_AUTH: &str = "Bearer ZGlzbmV5JmJyb3dzZXImMS4wLjA.Cu56AgSfBTDag5NiRA81oLHkDZfu5L3CKadnefEAY84";
const DISNEY_DEVICE_URL: &str = "https://disney.api.edge.bamgrid.com/devices";
const DISNEY_TOKEN_URL: &str = "https://disney.api.edge.bamgrid.com/token";
const DISNEY_GRAPHQL_URL: &str = "https://disney.api.edge.bamgrid.com/graph/v1/device/graphql";

#[derive(Deserialize)]
struct DeviceResponse {
    assertion: String,
}

#[derive(Deserialize)]
struct TokenResponse {
    refresh_token: String,
}

fn disney_item(status: impl Into<String>, region: Option<String>) -> UnlockItem {
    UnlockItem::checked(DISNEY, status, region)
}

async fn disney_assertion(client: &Client) -> Result<String, UnlockItem> {
    let response = client
        .post(DISNEY_DEVICE_URL)
        .header("authorization", DISNEY_AUTH)
        .json(&json!({
            "deviceFamily": "browser",
            "applicationRuntime": "chrome",
            "deviceProfile": "windows",
            "attributes": {}
        }))
        .send()
        .await
        .map_err(|_| disney_item("Failed (Network Connection)", None))?;

    if response.status() == StatusCode::FORBIDDEN {
        return Err(disney_item("No (IP Banned By Disney+)", None));
    }
    response
        .json::<DeviceResponse>()
        .await
        .map(|data| data.assertion)
        .map_err(|_| disney_item("Failed (Cannot extract assertion)", None))
}

async fn disney_refresh_token(client: &Client, assertion: &str) -> Result<String, UnlockItem> {
    let response = client
        .post(DISNEY_TOKEN_URL)
        .header("authorization", DISNEY_AUTH)
        .form(&[
            (
                "grant_type",
                "urn:ietf:params:oauth:grant-type:token-exchange",
            ),
            ("latitude", "0"),
            ("longitude", "0"),
            ("platform", "browser"),
            ("subject_token", assertion),
            (
                "subject_token_type",
                "urn:bamtech:params:oauth:token-type:device",
            ),
        ])
        .send()
        .await
        .map_err(|_| disney_item("Failed (Network Connection)", None))?;

    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|_| disney_item("Failed (Cannot read token response)", None))?;

    if status == StatusCode::FORBIDDEN
        || body.contains("forbidden-location")
        || body.contains("403 ERROR")
    {
        return Err(disney_item("No (IP Banned By Disney+)", None));
    }
    serde_json::from_str::<TokenResponse>(&body)
        .map(|data| data.refresh_token)
        .map_err(|_| disney_item(format!("Failed (Cannot extract refresh token: {status})"), None))
}

async fn disney_unavailable(client: &Client) -> bool {
    client
        .get("https://disneyplus.com")
        .send()
        .await
        .map(|response| {
            let url = response.url().as_str();
            url.contains("preview") || url.contains("unavailable")
        })
        .unwrap_or(true)
}

async fn disney_fallback_region(client: &Client) -> Option<UnlockItem> {
    let body = client
        .get("https://www.disneyplus.com/")
        .send()
        .await
        .ok()?
        .text()
        .await
        .ok()?;
    let region = extract_quoted_field(&body, "region")?;
    Some(disney_item(
        "Yes",
        Some(format!("{} (from main page)", region_label(region))),
    ))
}

async fn check_disney(client: &Client) -> UnlockItem {
    let assertion = match disney_assertion(client).await {
        Ok(assertion) => assertion,
        Err(item) => return item,
    };
    let refresh_token = match disney_refresh_token(client, &assertion).await {
        Ok(token) => token,
        Err(item) => return item,
    };
    let unavailable = disney_unavailable(client).await;

    let response = match client
        .post(DISNEY_GRAPHQL_URL)
        .header("authorization", DISNEY_AUTH)
        .json(&json!({
            "query": "mutation refreshToken($input: RefreshTokenInput!) { refreshToken(refreshToken: $input) { activeSession { sessionId } } }",
            "variables": { "input": { "refreshToken": refresh_token } }
        }))
        .send()
        .await
    {
        Ok(response) => response,
        Err(_) => return disney_item("Failed (Network Connection)", None),
    };

    let status = response.status();
    let body = response.text().await.unwrap_or_default();

    if !status.is_success() || body.is_empty() {
        return disney_fallback_region(client)
            .await
            .unwrap_or_else(|| disney_item(format!("Failed (GraphQL: {status})"), None));
    }
    let Ok(data) = serde_json::from_str::<Value>(&body) else {
        return disney_fallback_region(client)
            .await
            .unwrap_or_else(|| disney_item("Failed (Invalid GraphQL Response)", None));
    };
    let Some(region) = find_string(&data, "countryCode") else {
        return disney_fallback_region(client)
            .await
            .unwrap_or_else(|| disney_item("No", None));
    };
    if region == "JP" {
        return UnlockItem::checked_region(DISNEY, "Yes", region);
    }
    if unavailable {
        return disney_item("No", None);
    }
    match find_bool(&data, "inSupportedLocation") {
        Some(true) => UnlockItem::checked_region(DISNEY, "Yes", region),
        Some(false) => disney_item(
            "Soon",
            Some(format!("{}（即将上线）", region_label(region))),
        ),
        None => disney_item(format!("Failed (Unknown region status for {region})"), None),
    }
}

async fn check_prime(client: &Client) -> UnlockItem {
    let response = match client.get("https://www.primevideo.com").send().await {
        Ok(response) => response,
        Err(_) => return UnlockItem::checked(PRIME_VIDEO, "Failed (Network Connection)", None),
    };
    let body = match response.text().await {
        Ok(body) => body,
        Err(_) => return UnlockItem::checked(PRIME_VIDEO, "Failed (Cannot Read Response)", None),
    };
    if body.contains("isServiceRestricted") {
        return UnlockItem::checked(PRIME_VIDEO, "No (Service Not Available)", None);
    }
    let region = body
        .split_once(r#""currentTerritory":""#)
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(region, _)| region.to_string());
    match region {
        Some(region) => UnlockItem::checked_region(PRIME_VIDEO, "Yes", &region),
        None => UnlockItem::checked(PRIME_VIDEO, "Failed (PAGE ERROR)", None),
    }
}

fn spotify_status(status: StatusCode, body: &str) -> &'static str {
    if let Some(status) = classify_restricted_status(status) {
        return status;
    }
    if body.to_ascii_lowercase().contains("not available in your country") {
        "No"
    } else {
        "Yes"
    }
}

async fn check_spotify(client: &Client) -> UnlockItem {
    let response = match client
        .get("https://www.spotify.com/api/content/v1/country-selector?platform=web&format=json")
        .send()
        .await
    {
        Ok(response) => response,
        Err(_) => return UnlockItem::checked(SPOTIFY, "Failed", None),
    };
    let status = response.status();
    let final_url = response.url().clone();
    let body = response.text().await.unwrap_or_default();

    let region = final_url
        .path_segments()
        .and_then(|mut segments| segments.next())
        .filter(|segment| !segment.is_empty() && *segment != "api")
        .and_then(|segment| segment.split('-').next())
        .map(|code| region_label(code))
        .or_else(|| {
            let code = body.split_once(r#""countryCode":""#)?.1.split_once('"')?.0;
            (!code.is_empty()).then(|| region_label(code))
        });

    UnlockItem::checked(SPOTIFY, spotify_status(status, &body), region)
}

fn tiktok_status(status: StatusCode, body: &str) -> &'static str {
    if let Some(status) = classify_restricted_status(status) {
        return status;
    }
    let body = body.to_ascii_lowercase();
    if [
        "access denied",
        "not available in your region",
        "tiktok is not available",
    ]
    .iter()
    .any(|text| body.contains(text))
    {
        "No"
    } else {
        "Yes"
    }
}

fn tiktok_region(body: &str) -> Option<String> {
    let region = extract_quoted_field(body, "region")?;
    let code = region.split('-').next()?;
    (!code.is_empty()).then(|| region_label(code))
}

async fn tiktok_probe(client: &Client, url: &str) -> (&'static str, Option<String>) {
    let Ok(response) = client.get(url).send().await else {
        return ("Failed", None);
    };
    let status = response.status();
    let Ok(body) = response.text().await else {
        return ("Failed", None);
    };
    (tiktok_status(status, &body), tiktok_region(&body))
}

async fn check_tiktok(client: &Client) -> UnlockItem {
    let (mut status, mut region) =
        tiktok_probe(client, "https://www.tiktok.com/cdn-cgi/trace").await;
    if region.is_none() || status == "Failed" {
        let (fallback_status, fallback_region) =
            tiktok_probe(client, "https://www.tiktok.com/").await;
        if status != "No" {
            status = fallback_status;
        }
        region = region.or(fallback_region);
    }
    UnlockItem::checked(TIKTOK, status, region)
}

#[derive(Deserialize)]
struct BilibiliResponse {
    code: i64,
}

async fn bilibili_check(client: &Client, name: &str, url: &str) -> UnlockItem {
    let status = match client.get(url).send().await {
        Ok(response) => match response.json::<BilibiliResponse>().await {
            Ok(body) => match body.code {
                0 => "Yes",
                -10403 => "No",
                _ => "Failed",
            },
            Err(_) => "Failed",
        },
        Err(_) => "Failed",
    };
    UnlockItem::checked(name, status, None)
}

#[derive(Deserialize)]
struct BahamutDevice {
    deviceid: String,
}

async fn check_bahamut(client: &Client) -> UnlockItem {
    const BAHAMUT_UA: &str =
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36";
    let get = |url: &str| client.get(url).header(USER_AGENT, BAHAMUT_UA);

    let device = match get("https://ani.gamer.com.tw/ajax/getdeviceid.php").send().await {
        Ok(res) => res.json::<BahamutDevice>().await.ok(),
        Err(_) => None,
    };
    let Some(device) = device else {
        return UnlockItem::checked(BAHAMUT_ANIME, "Failed", None);
    };

    let token_url = format!(
        "https://ani.gamer.com.tw/ajax/token.php?adID=89422&sn=37783&device={}",
        device.deviceid
    );
    let unlocked = match get(&token_url).send().await {
        Ok(res) => res.text().await.is_ok_and(|body| body.contains("animeSn")),
        Err(_) => false,
    };
    if !unlocked {
        return UnlockItem::checked(BAHAMUT_ANIME, "No", None);
    }

    let region = match get("https://ani.gamer.com.tw/").send().await {
        Ok(res) => res.text().await.ok().and_then(|body| {
            body.split_once("data-geo=\"")
                .and_then(|(_, rest)| rest.split_once('"'))
                .map(|(code, _)| region_label(code))
        }),
        Err(_) => None,
    };
    UnlockItem::checked(BAHAMUT_ANIME, "Yes", region)
}

async fn check_muse(client: &Client) -> UnlockItem {
    const AYMH_MARKERS: &[&str] = &[
        "Sorry, something went wrong",
        "static.facebook.com/images/logos",
    ];
    let region = get_trace_location(client, "https://www.cloudflare.com/cdn-cgi/trace")
        .await
        .map(|code| code.trim().to_ascii_uppercase())
        .map(|code| region_label(&code));

    let Ok(response) = client.get("https://muse.ai").send().await else {
        return UnlockItem::checked(MUSE_AI, "Failed (Network Connection)", region);
    };
    let status = response.status();
    let landed_on_aymh = response.url().host_str() == Some("auth.muse.ai");
    let body = response.text().await.unwrap_or_default();
    let behind_anti_bot =
        landed_on_aymh || AYMH_MARKERS.iter().any(|marker| body.contains(marker));
    let result = if behind_anti_bot {
        "Risky"
    } else if status.is_success() {
        "Yes"
    } else {
        classify_restricted_status(status).unwrap_or("Failed")
    };
    UnlockItem::checked(MUSE_AI, result, region)
}

async fn check_one(client: &Client, name: &str) -> Option<UnlockItem> {
    Some(match name {
        BILIBILI_CHINA_MAINLAND => {
            bilibili_check(
                client,
                BILIBILI_CHINA_MAINLAND,
                "https://api.bilibili.com/pgc/player/web/playurl?avid=82846771&qn=0&type=&otype=json&ep_id=307247&fourk=1&fnver=0&fnval=16&module=bangumi",
            )
            .await
        }
        BILIBILI_HK_MC_TW => {
            bilibili_check(
                client,
                BILIBILI_HK_MC_TW,
                "https://api.bilibili.com/pgc/player/web/playurl?avid=18281381&cid=29892777&qn=0&type=&otype=json&ep_id=183799&fourk=1&fnver=0&fnval=16&module=bangumi",
            )
            .await
        }
        BAHAMUT_ANIME => check_bahamut(client).await,
        CHATGPT_WEB => check_chatgpt(client).await,
        CLAUDE => check_claude(client).await,
        DISNEY => check_disney(client).await,
        GEMINI => check_gemini(client).await,
        MUSE_AI => check_muse(client).await,
        NETFLIX => check_netflix(client).await,
        PRIME_VIDEO => check_prime(client).await,
        SPOTIFY => check_spotify(client).await,
        TIKTOK => check_tiktok(client).await,
        YOUTUBE_PREMIUM => check_youtube(client).await,
        _ => return None,
    })
}

fn build_client(mixed_port: u16) -> Result<Client, String> {
    let proxy = reqwest::Proxy::all(format!("http://127.0.0.1:{mixed_port}"))
        .map_err(|error| format!("创建代理失败: {error}"))?;
    Client::builder()
        .http1_only()
        .user_agent(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36",
        )
        .danger_accept_invalid_certs(true)
        .danger_accept_invalid_hostnames(true)
        .tcp_keepalive(Duration::from_secs(60))
        .cookie_store(true)
        .proxy(proxy)
        .build()
        .map_err(|error| format!("创建 HTTP 客户端失败: {error}"))
}

/// 全部检测项，初始都是待检测（与 Clash Verge Rev 的 `get_unlock_items` 一致）。
#[tauri::command]
pub async fn unlock_items() -> Vec<UnlockItem> {
    ALL_NAMES.iter().map(|name| UnlockItem::pending(name)).collect()
}

/// 单项检测。前端自己按 4 并发跑，结果随每项完成即时回收。
#[tauri::command]
pub async fn unlock_check(state: State<'_, AppState>, name: String) -> Result<UnlockItem, String> {
    let mixed_port = {
        let engine = state.engine.lock().await;
        engine.mixed_port
    };
    let client = build_client(mixed_port)?;
    let item = tokio::time::timeout(ITEM_TIMEOUT, check_one(&client, &name))
        .await
        .map_err(|_| format!("检测超时: {name}"))?
        .ok_or_else(|| format!("未知的检测项目: {name}"))?;
    Ok(item)
}
