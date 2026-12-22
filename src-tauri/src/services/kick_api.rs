use crate::error::AppError;
use crate::models::{ChannelCard, KickChannelResponse};
use futures_util::StreamExt;
use regex::Regex;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Semaphore;

static BATCH_TMP_SEQ: AtomicU64 = AtomicU64::new(1);
static SMALL_TR_RNG_SEQ: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FollowedChannelEntry {
    pub channel_slug: String,
    pub is_live: bool,
    pub title: String,
    pub category: String,
    pub viewers: i64,
    pub avatar_url: String,
    #[serde(default)]
    pub started_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LiveDvrSource {
    pub playlist_url: String,
    pub total_secs_hint: f64,
}

/// Normalizes Kick API timestamps (both RFC3339 and Kick's `"YYYY-MM-DD HH:MM:SS"` UTC string)
/// into strict UTC RFC3339 so frontend timers never suffer local-timezone offset skew.
pub fn normalize_kick_utc_timestamp(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.with_timezone(&chrono::Utc).to_rfc3339());
    }
    for fmt in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M:%S%.f"] {
        if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(trimmed, fmt) {
            return Some(naive.and_utc().to_rfc3339());
        }
    }
    None
}

/// Parses `/api/v2/channels/{slug}/videos` JSON response and returns
/// `(vod_master_url, normalized_started_at)` for the active live VOD (`is_live == true`).
pub fn parse_live_dvr_video_source(body: &str) -> Option<(String, Option<String>)> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let items = value
        .as_array()
        .or_else(|| value.get("data").and_then(|v| v.as_array()))?;

    for item in items {
        let is_live = item
            .get("is_live")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !is_live {
            continue;
        }
        let Some(raw_source) = item.get("source").and_then(|v| v.as_str()) else {
            continue;
        };
        let source = raw_source.trim();
        if source.is_empty() || validate_stream_url(source).is_err() {
            continue;
        }
        let started_at = item
            .get("start_time")
            .or_else(|| item.get("started_at"))
            .or_else(|| item.get("created_at"))
            .and_then(|v| v.as_str())
            .and_then(normalize_kick_utc_timestamp)
            .or_else(|| {
                item.get("livestream").and_then(|ls| {
                    ls.get("start_time")
                        .or_else(|| ls.get("created_at"))
                        .and_then(|v| v.as_str())
                        .and_then(normalize_kick_utc_timestamp)
                })
            });
        return Some((source.to_string(), started_at));
    }

    None
}

/// Parses total playable duration in seconds from an HLS media playlist, preferring
/// IVS/Twitch explicit total tags and falling back to summing `#EXTINF` segment lengths.
pub fn parse_hls_playlist_duration_secs(text: &str) -> Option<f64> {
    let mut extinf_sum = 0.0_f64;
    for raw in text.lines() {
        let line = raw.trim();
        if let Some(rest) = line
            .strip_prefix("#EXT-X-TWITCH-TOTAL-SECS:")
            .or_else(|| line.strip_prefix("#EXT-X-NET-LIVE-VIDEO-TOTAL-SECS:"))
        {
            if let Ok(secs) = rest.trim().parse::<f64>() {
                if secs.is_finite() && secs > 0.0 {
                    return Some(secs);
                }
            }
        } else if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let dur_part = rest.split(',').next().unwrap_or(rest).trim();
            if let Ok(dur) = dur_part.parse::<f64>() {
                if dur.is_finite() && dur > 0.0 {
                    extinf_sum += dur;
                }
            }
        }
    }
    if extinf_sum > 0.0 {
        Some(extinf_sum)
    } else {
        None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HlsVariant {
    pub index: usize,
    pub label: String,
    pub width: u32,
    pub height: u32,
    pub fps: Option<f64>,
    pub bandwidth: u64,
    pub url: String,
}

fn extract_m3u8_attr<'a>(attrs: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("{}=", key);
    for part in attrs.split(',') {
        let trimmed = part.trim();
        if let Some(val) = trimmed.strip_prefix(&prefix) {
            return Some(val.trim_matches('"').trim());
        }
    }
    None
}

pub fn parse_hls_variants(master_url: &str, m3u8_text: &str) -> Vec<HlsVariant> {
    let base = Url::parse(master_url).ok();
    let mut variants: Vec<HlsVariant> = Vec::new();

    for cap in HLS_STREAM_REGEX.captures_iter(m3u8_text) {
        let info = cap.get(1).map_or("", |m| m.as_str());
        let raw_line = cap.get(2).map_or("", |m| m.as_str()).trim();
        if raw_line.is_empty() || raw_line.starts_with('#') {
            continue;
        }

        let resolved_url = match (&base, Url::parse(raw_line)) {
            (_, Ok(abs)) => abs.to_string(),
            (Some(b), Err(_)) => match b.join(raw_line) {
                Ok(joined) => joined.to_string(),
                Err(_) => continue,
            },
            (None, Err(_)) => raw_line.to_string(),
        };

        let (width, height) = extract_m3u8_attr(info, "RESOLUTION")
            .and_then(|res| res.split_once('x'))
            .and_then(|(w, h)| match (w.parse::<u32>(), h.parse::<u32>()) {
                (Ok(wv), Ok(hv)) => Some((wv, hv)),
                _ => None,
            })
            .unwrap_or((0, 0));

        let fps = extract_m3u8_attr(info, "FRAME-RATE")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0);

        let bandwidth = extract_m3u8_attr(info, "BANDWIDTH")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);

        let label = if height > 0 {
            let rounded_fps = fps.map(|f| f.round() as u32).unwrap_or(0);
            if rounded_fps >= 50 {
                format!("{}p{}", height, rounded_fps)
            } else {
                format!("{}p", height)
            }
        } else if bandwidth > 0 {
            format!("{}k", bandwidth / 1000)
        } else {
            "Kaynak".to_string()
        };

        variants.push(HlsVariant {
            index: 0,
            label,
            width,
            height,
            fps,
            bandwidth,
            url: resolved_url,
        });
    }

    variants.sort_by(|a, b| {
        b.height
            .cmp(&a.height)
            .then_with(|| {
                let fa = a.fps.map(|f| f.round() as u32).unwrap_or(0);
                let fb = b.fps.map(|f| f.round() as u32).unwrap_or(0);
                fb.cmp(&fa)
            })
            .then_with(|| b.bandwidth.cmp(&a.bandwidth))
    });

    let mut seen_labels = HashSet::new();
    variants.retain(|v| seen_labels.insert(v.label.clone()));

    for (idx, v) in variants.iter_mut().enumerate() {
        v.index = idx;
    }

    variants
}

/// Hard ceiling for a single playlist/segment transfer (bytes).
const MAX_FETCH_BYTES: usize = 48 * 1024 * 1024;

/// Rejects anything that is not a public HTTP(S) endpoint, so the webview cannot
/// use this bridge as an SSRF primitive against loopback or LAN services.
pub fn validate_stream_url(raw: &str) -> Result<Url, AppError> {
    let url = Url::parse(raw)
        .map_err(|_| AppError::InvalidInput("Akış adresi geçersiz bir URL".to_string()))?;

    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::InvalidInput(
            "Akış adresi yalnızca HTTP/HTTPS olabilir".to_string(),
        ));
    }

    let host = url
        .host_str()
        .ok_or_else(|| AppError::InvalidInput("Akış adresinde sunucu adı yok".to_string()))?;

    if host.eq_ignore_ascii_case("localhost") || host.to_ascii_lowercase().ends_with(".localhost") {
        return Err(AppError::InvalidInput(
            "Yerel adreslere akış isteği yapılamaz".to_string(),
        ));
    }

    // IPv6 literals arrive bracketed ("[::1]"); strip before parsing.
    let literal = host.trim_start_matches('[').trim_end_matches(']');
    let forbidden = match literal.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => {
            v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4.is_unspecified()
        }
        Ok(IpAddr::V6(v6)) => {
            v6.is_loopback() || v6.is_unspecified() || (v6.segments()[0] & 0xfe00) == 0xfc00
        }
        Err(_) => false,
    };

    if forbidden {
        return Err(AppError::InvalidInput(
            "Yerel veya özel ağ adreslerine akış isteği yapılamaz".to_string(),
        ));
    }

    Ok(url)
}

static HLS_STREAM_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"#EXT-X-STREAM-INF:([^\r\n]+)[\r\n]+([^\r\n]+)")
        .expect("Geçersiz HLS yayın regex deseni")
});

const CHANNEL_CACHE_TTL: Duration = Duration::from_millis(2500);
const DVR_CACHE_TTL: Duration = Duration::from_secs(30);

pub struct KickApiService {
    client: reqwest::Client,
    channel_cache: Mutex<HashMap<String, (Instant, KickChannelResponse)>>,
    dvr_cache: Mutex<HashMap<String, (Instant, Option<(String, Option<String>)>)>>,
    inflight_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

const CHROME_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Kick's edge WAF answers the Rust/Tokio TLS+HTTP fingerprint with
/// `403 {"error":"Request blocked by security policy."}` while the very same
/// request from curl (bundled with Windows 10 1803+ and standard on macOS/Linux)
/// succeeds. API JSON therefore goes through curl, and plain `reqwest` is kept
/// only as a fallback for environments where curl is unavailable.
pub fn curl_binary() -> String {
    #[cfg(target_os = "windows")]
    {
        let system = r"C:\Windows\System32\curl.exe";
        if std::path::Path::new(system).exists() {
            return system.to_string();
        }
    }
    "curl".to_string()
}

impl KickApiService {
    pub fn new() -> Result<Self, AppError> {
        // Keep-alive pool for HLS segment fetches: reusing TLS connections is
        // what removes the per-segment latency spikes on 1080p60 streams.
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(12))
            .user_agent(CHROME_UA)
            .tcp_nodelay(true)
            .pool_max_idle_per_host(8)
            .pool_idle_timeout(Duration::from_secs(90))
            .build()?;

        Ok(Self {
            client,
            channel_cache: Mutex::new(HashMap::new()),
            dvr_cache: Mutex::new(HashMap::new()),
            inflight_locks: Mutex::new(HashMap::new()),
        })
    }

    async fn curl_json(url: &str) -> Option<(u16, String)> {
        let mut command = tokio::process::Command::new(curl_binary());
        command.args([
            "-sS",
            "-L",
            "--max-time",
            "15",
            "--max-filesize",
            "8388608",
            "-A",
            CHROME_UA,
            "-H",
            "Accept: application/json",
            "-H",
            "Accept-Language: en-US,en;q=0.9",
            "-H",
            "Referer: https://kick.com/",
            "-H",
            "Origin: https://kick.com",
            "-w",
            "\n%{http_code}",
            url,
        ]);

        #[cfg(target_os = "windows")]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }

        let output = command.output().await.ok()?;
        if !output.status.success() {
            return None;
        }

        let text = String::from_utf8(output.stdout).ok()?;
        let (body, code) = text.rsplit_once('\n')?;
        let status = code.trim().parse::<u16>().ok()?;
        Some((status, body.to_string()))
    }

    async fn fetch_channel_json(&self, url: &str) -> Result<KickChannelResponse, AppError> {
        if let Some((status, body)) = Self::curl_json(url).await {
            return Self::parse_channel_response(status, &body);
        }

        let response = self.client.get(url).send().await?;
        let status = response.status().as_u16();
        let body = response.text().await?;
        Self::parse_channel_response(status, &body)
    }

    fn parse_channel_response(status: u16, body: &str) -> Result<KickChannelResponse, AppError> {
        match status {
            200..=299 => {
                serde_json::from_str::<KickChannelResponse>(body).map_err(AppError::Serialization)
            }
            404 => Err(AppError::ChannelNotFound(String::new())),
            403 => Err(AppError::General(
                "Kick API isteği güvenlik politikası tarafından engellendi (403)".to_string(),
            )),
            code => Err(AppError::General(format!("Kick API hata kodu: {}", code))),
        }
    }

    fn channel_inflight_lock(&self, clean_name: &str) -> Option<Arc<tokio::sync::Mutex<()>>> {
        let mut locks = self.inflight_locks.lock().ok()?;
        if locks.len() > 256 {
            locks.retain(|_, lock| Arc::strong_count(lock) > 1);
        }
        Some(
            locks
                .entry(clean_name.to_string())
                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
                .clone(),
        )
    }

    pub fn get_cached_channel(&self, clean_name: &str) -> Option<KickChannelResponse> {
        let mut cache = self.channel_cache.lock().ok()?;
        if let Some((fetched_at, data)) = cache.get(clean_name) {
            if fetched_at.elapsed() < CHANNEL_CACHE_TTL {
                return Some(data.clone());
            }
            cache.remove(clean_name);
        }
        None
    }

    pub fn store_cached_channel(&self, clean_name: &str, data: &KickChannelResponse) {
        if let Ok(mut cache) = self.channel_cache.lock() {
            if cache.len() > 128 {
                cache.retain(|_, (ts, _)| ts.elapsed() < CHANNEL_CACHE_TTL);
                if cache.len() > 128 {
                    cache.clear();
                }
            }
            cache.insert(clean_name.to_string(), (Instant::now(), data.clone()));
        }
    }

    pub async fn get_channel(&self, channel_name: &str) -> Result<KickChannelResponse, AppError> {
        let clean_name = channel_name.trim().trim_start_matches('@').to_lowercase();
        if let Some(cached) = self.get_cached_channel(&clean_name) {
            return Ok(cached);
        }

        let lock = self.channel_inflight_lock(&clean_name);
        let _guard = match lock.as_ref() {
            Some(l) => Some(l.lock().await),
            None => None,
        };

        if let Some(cached) = self.get_cached_channel(&clean_name) {
            return Ok(cached);
        }

        let base_urls = [
            "https://kick.com/api/v2/channels",
            "https://kick.com/api/v1/channels",
        ];

        let mut last_error = None;
        for base in base_urls {
            let url = format!("{}/{}", base, clean_name);
            match self.fetch_channel_json(&url).await {
                Ok(data) => {
                    self.store_cached_channel(&clean_name, &data);
                    return Ok(data);
                }
                Err(AppError::ChannelNotFound(_)) => {
                    last_error = Some(AppError::ChannelNotFound(clean_name.clone()));
                }
                Err(err) => last_error = Some(err),
            }
        }

        Err(last_error.unwrap_or_else(|| AppError::ChannelNotFound(clean_name)))
    }

    pub async fn resolve_quality_url(&self, master_url: &str, quality: &str) -> String {
        if master_url.is_empty() || quality.is_empty() || quality.eq_ignore_ascii_case("best") {
            return master_url.to_string();
        }

        let resp = match self.client.get(master_url).send().await {
            Ok(r) if r.status().is_success() => r,
            _ => return master_url.to_string(),
        };

        let m3u8_text = match resp.text().await {
            Ok(t) => t,
            _ => return master_url.to_string(),
        };

        let clean_quality = quality
            .to_lowercase()
            .replace('p', "")
            .replace("60", "")
            .replace("30", "");

        let mut best_fallback = None;

        for cap in HLS_STREAM_REGEX.captures_iter(&m3u8_text) {
            let info = cap.get(1).map_or("", |m| m.as_str());
            let stream_url = cap.get(2).map_or("", |m| m.as_str()).trim();

            if info.to_lowercase().contains(&quality.to_lowercase()) {
                return stream_url.to_string();
            }

            if !clean_quality.is_empty() && info.to_lowercase().contains(&clean_quality) {
                best_fallback = Some(stream_url.to_string());
            }
        }

        best_fallback.unwrap_or_else(|| master_url.to_string())
    }

    pub async fn get_hls_variants(&self, master_url: &str) -> Result<Vec<HlsVariant>, AppError> {
        let bytes = self.fetch_stream_bytes(master_url, None, None).await?;
        let text = String::from_utf8_lossy(&bytes);
        Ok(parse_hls_variants(master_url, &text))
    }

    /// Fetches an HLS playlist or media segment through the Rust client.
    ///
    /// Kick's CDN answers the Tauri webview origin without an
    /// `Access-Control-Allow-Origin` header, so browser-side `fetch`/XHR is
    /// blocked by CORS. Routing the bytes over the Tauri IPC bridge sidesteps
    /// that entirely and keeps signed tokens working.
    pub async fn fetch_stream_bytes(
        &self,
        raw_url: &str,
        range_start: Option<u64>,
        range_end: Option<u64>,
    ) -> Result<Vec<u8>, AppError> {
        let url = validate_stream_url(raw_url)?;

        let mut request = self.client.get(url).header(reqwest::header::ACCEPT, "*/*");

        if let Some(start) = range_start {
            let range = match range_end {
                Some(end) if end >= start => format!("bytes={}-{}", start, end),
                _ => format!("bytes={}-", start),
            };
            request = request.header(reqwest::header::RANGE, range);
        }

        let response = request.send().await?;
        let status = response.status();

        if !status.is_success() {
            let message = match status.as_u16() {
                401 | 403 | 404 => {
                    "Yayın akışı reddedildi (imza süresi dolmuş olabilir)".to_string()
                }
                410 => "Yayın akışı sona erdi".to_string(),
                code => format!("Akış sunucusu HTTP {} döndürdü", code),
            };
            return Err(AppError::StreamUnavailable(message));
        }

        if let Some(length) = response.content_length() {
            if length as usize > MAX_FETCH_BYTES {
                return Err(AppError::StreamUnavailable(
                    "Akış parçası izin verilen boyutu aşıyor".to_string(),
                ));
            }
        }

        let mut bytes: Vec<u8> = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            if bytes.len() + chunk.len() > MAX_FETCH_BYTES {
                return Err(AppError::StreamUnavailable(
                    "Akış parçası izin verilen boyutu aşıyor".to_string(),
                ));
            }
            bytes.extend_from_slice(&chunk);
        }

        if bytes.is_empty() {
            return Err(AppError::StreamUnavailable(
                "Akış sunucusu boş yanıt döndürdü".to_string(),
            ));
        }

        Ok(bytes)
    }

    pub async fn get_cached_avatar(&self, _channel_name: &str, remote_url: &str) -> String {
        // Return valid HTTPS URL directly so WebView2 renders without local filesystem restrictions
        // and benefits from browser disk/memory cache with standard HTTP caching headers.
        remote_url.to_string()
    }
}

impl KickApiService {
    /// Authenticated JSON call through the same curl-based engine that already
    /// bypasses Kick's Cloudflare WAF. Returns `(status, body)` so callers can
    /// surface rate-limit / slow-mode / sub-only messages verbatim.
    pub async fn authed_json(
        &self,
        method: &str,
        url: &str,
        body: Option<&str>,
        auth: &crate::services::KickAuthContext,
    ) -> Result<(u16, String), AppError> {
        validate_stream_url(url)?;

        let mut command = tokio::process::Command::new(curl_binary());
        let mut args: Vec<String> = vec![
            "-sS".into(),
            "-L".into(),
            "--max-time".into(),
            "20".into(),
            "--max-filesize".into(),
            "8388608".into(),
            "-X".into(),
            method.to_string(),
            "-A".into(),
            if auth.user_agent.is_empty() {
                CHROME_UA.to_string()
            } else {
                auth.user_agent.clone()
            },
            "-H".into(),
            "Accept: application/json, text/plain, */*".into(),
            "-H".into(),
            "Accept-Language: en-US,en;q=0.9".into(),
            "-H".into(),
            "Origin: https://kick.com".into(),
            "-H".into(),
            "Referer: https://kick.com/".into(),
            "-w".into(),
            "\n%{http_code}".into(),
        ];

        if !auth.token.is_empty() {
            args.push("-H".into());
            args.push(format!("Authorization: Bearer {}", auth.token));
        }
        if !auth.xsrf_token.is_empty() {
            args.push("-H".into());
            args.push(format!("X-XSRF-TOKEN: {}", auth.xsrf_token));
        }
        if !auth.cookie_header.is_empty() {
            args.push("-b".into());
            args.push(auth.cookie_header.clone());
        }
        if let Some(payload) = body {
            args.push("-H".into());
            args.push("Content-Type: application/json".into());
            args.push("--data-raw".into());
            args.push(payload.to_string());
        }
        args.push(url.to_string());

        command.args(&args);

        #[cfg(target_os = "windows")]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }

        let output = command.output().await.map_err(AppError::Io)?;
        let text = String::from_utf8_lossy(&output.stdout).to_string();
        let (body, code) = text.rsplit_once('\n').ok_or_else(|| {
            AppError::General("Kick yanýtý okunamadý (curl çýktýsý boþ)".to_string())
        })?;
        let status = code.trim().parse::<u16>().unwrap_or(0);
        Ok((status, body.to_string()))
    }

    /// Public JSON GET (used for emote listings, no auth required).
    pub async fn public_json(&self, url: &str) -> Result<String, AppError> {
        let auth = crate::services::KickAuthContext::default();
        let (status, body) = self.authed_json("GET", url, None, &auth).await?;
        if (200..300).contains(&status) {
            Ok(body)
        } else {
            Err(AppError::General(format!("Kick yanıtı HTTP {}", status)))
        }
    }

    /// Executes a chunked batch of HTTP GET requests using a single `curl.exe --parallel --parallel-max 12`
    /// process per chunk (sharing HTTP/2 + TLS inside one process), with a `Semaphore(10)` fallback.
    pub async fn curl_parallel_get(
        &self,
        urls: &[String],
        auth: Option<&crate::services::KickAuthContext>,
    ) -> Vec<Option<String>> {
        if urls.is_empty() {
            return Vec::new();
        }

        let mut results: Vec<Option<String>> = vec![None; urls.len()];

        for (chunk_idx, chunk) in urls.chunks(24).enumerate() {
            let chunk_offset = chunk_idx * 24;
            let seq = BATCH_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let tmp_dir =
                std::env::temp_dir().join(format!("ldkw_batch_{}_{}", std::process::id(), seq));

            let mut used_parallel = false;
            if std::fs::create_dir_all(&tmp_dir).is_ok() {
                let mut command = tokio::process::Command::new(curl_binary());
                let ua = auth
                    .filter(|a| !a.user_agent.is_empty())
                    .map(|a| a.user_agent.as_str())
                    .unwrap_or(CHROME_UA);

                let mut args: Vec<String> = vec![
                    "-sS".into(),
                    "-L".into(),
                    "--parallel".into(),
                    "--parallel-max".into(),
                    "12".into(),
                    "--max-time".into(),
                    "10".into(),
                    "--max-filesize".into(),
                    "8388608".into(),
                    "-A".into(),
                    ua.to_string(),
                    "-H".into(),
                    "Accept: application/json, text/plain, */*".into(),
                    "-H".into(),
                    "Accept-Language: en-US,en;q=0.9".into(),
                    "-H".into(),
                    "Origin: https://kick.com".into(),
                    "-H".into(),
                    "Referer: https://kick.com/".into(),
                ];

                if let Some(a) = auth {
                    if !a.token.is_empty() {
                        args.push("-H".into());
                        args.push(format!("Authorization: Bearer {}", a.token));
                    }
                    if !a.xsrf_token.is_empty() {
                        args.push("-H".into());
                        args.push(format!("X-XSRF-TOKEN: {}", a.xsrf_token));
                    }
                    if !a.cookie_header.is_empty() {
                        args.push("-b".into());
                        args.push(a.cookie_header.clone());
                    }
                }

                let mut valid_indices = Vec::with_capacity(chunk.len());
                for (i, url) in chunk.iter().enumerate() {
                    if validate_stream_url(url).is_err() {
                        continue;
                    }
                    let out_path = tmp_dir.join(format!("{}.json", i));
                    args.push("-o".into());
                    args.push(out_path.to_string_lossy().into_owned());
                    args.push(url.clone());
                    valid_indices.push(i);
                }

                if !valid_indices.is_empty() {
                    command.args(&args);
                    #[cfg(target_os = "windows")]
                    {
                        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                        command.creation_flags(CREATE_NO_WINDOW);
                    }

                    if let Ok(output) = command.output().await {
                        let mut any_non_empty = false;
                        for &i in &valid_indices {
                            let out_path = tmp_dir.join(format!("{}.json", i));
                            if let Ok(bytes) = std::fs::read(&out_path) {
                                if !bytes.is_empty() {
                                    results[chunk_offset + i] =
                                        Some(String::from_utf8_lossy(&bytes).into_owned());
                                    any_non_empty = true;
                                }
                            }
                        }
                        if output.status.success() || any_non_empty {
                            used_parallel = true;
                        }
                    }
                } else {
                    used_parallel = true;
                }

                let _ = std::fs::remove_dir_all(&tmp_dir);
            }

            if !used_parallel {
                let sem = Arc::new(Semaphore::new(10));
                let auth_owned = auth.cloned().unwrap_or_default();
                let tasks: Vec<_> = chunk
                    .iter()
                    .enumerate()
                    .map(|(i, url)| {
                        let sem_c = Arc::clone(&sem);
                        let u = url.clone();
                        let a = auth_owned.clone();
                        async move {
                            let _permit = sem_c.acquire().await;
                            let body = if !a.token.is_empty() {
                                self.authed_json("GET", &u, None, &a)
                                    .await
                                    .ok()
                                    .filter(|(s, _)| (200..300).contains(s))
                                    .map(|(_, b)| b)
                            } else {
                                Self::curl_json(&u)
                                    .await
                                    .filter(|(s, _)| (200..300).contains(s))
                                    .map(|(_, b)| b)
                            };
                            (i, body)
                        }
                    })
                    .collect();

                for (i, body) in futures_util::future::join_all(tasks).await {
                    results[chunk_offset + i] = body;
                }
            }
        }

        results
    }

    /// Stage 1 priority batch on `/api/v2/channels/followed` (fetches live-first pages in one
    /// parallel `curl.exe` call). Returns `(entries, next_cursor, all_done)`.
    pub async fn fetch_followed_live_batch(
        &self,
        auth: &crate::services::KickAuthContext,
    ) -> Result<(Vec<FollowedChannelEntry>, Option<u64>, bool), AppError> {
        let burst1_urls: Vec<String> = [0u64, 5, 10, 15]
            .iter()
            .map(|c| format!("https://kick.com/api/v2/channels/followed?cursor={}", c))
            .collect();
        let bodies1 = self.curl_parallel_get(&burst1_urls, Some(auth)).await;

        let first_parsed = bodies1
            .first()
            .and_then(|opt| opt.as_deref())
            .and_then(parse_followed_page);

        let mut entries: Vec<FollowedChannelEntry> = Vec::new();
        let mut seen_slugs: HashSet<String> = HashSet::new();
        let mut last_cursor_seen: Option<u64> = None;
        let mut all_done = false;
        let mut all_burst1_full = true;
        let mut last_item_was_live = false;

        if first_parsed.is_none() {
            // Surface real HTTP error (e.g. 401/403 expired session) via single authed call
            let (status, body) = self
                .authed_json(
                    "GET",
                    "https://kick.com/api/v2/channels/followed?cursor=0",
                    None,
                    auth,
                )
                .await?;
            if status == 401 || status == 403 {
                return Err(AppError::General(
                    "Kick oturumu sona ermiş. Yeniden giriş yapın.".to_string(),
                ));
            }
            if !(200..300).contains(&status) {
                return Err(AppError::General(format!(
                    "Takip listesi alınamadı (HTTP {})",
                    status
                )));
            }
            let Some((items, next_cursor)) = parse_followed_page(&body) else {
                return Ok((Vec::new(), None, true));
            };
            for item in items {
                if seen_slugs.insert(item.channel_slug.clone()) {
                    entries.push(item);
                }
            }
            let done = next_cursor.is_none();
            return Ok((entries, next_cursor, done));
        }

        for body_opt in &bodies1 {
            let Some(body) = body_opt.as_deref() else {
                all_burst1_full = false;
                continue;
            };
            let Some((items, next_cursor)) = parse_followed_page(body) else {
                all_burst1_full = false;
                continue;
            };
            let count = items.len();
            if count < 5 || next_cursor.is_none() {
                all_done = true;
                all_burst1_full = false;
            }
            last_cursor_seen = next_cursor;
            if let Some(last) = items.last() {
                last_item_was_live = last.is_live;
            }
            for item in items {
                if seen_slugs.insert(item.channel_slug.clone()) {
                    entries.push(item);
                }
            }
            if all_done {
                break;
            }
        }

        // If user follows 20+ live channels simultaneously, grab one extra 4-page burst
        if !all_done && all_burst1_full && last_item_was_live {
            let burst2_urls: Vec<String> = [20u64, 25, 30, 35]
                .iter()
                .map(|c| format!("https://kick.com/api/v2/channels/followed?cursor={}", c))
                .collect();
            let bodies2 = self.curl_parallel_get(&burst2_urls, Some(auth)).await;
            for body_opt in &bodies2 {
                let Some(body) = body_opt.as_deref() else {
                    break;
                };
                let Some((items, next_cursor)) = parse_followed_page(body) else {
                    break;
                };
                let count = items.len();
                last_cursor_seen = next_cursor;
                for item in items {
                    if seen_slugs.insert(item.channel_slug.clone()) {
                        entries.push(item);
                    }
                }
                if count < 5 || next_cursor.is_none() {
                    all_done = true;
                    break;
                }
            }
        }

        let next_cursor = if all_done {
            None
        } else {
            last_cursor_seen
        };
        Ok((entries, next_cursor, all_done))
    }

    /// Stage 2 background fetch of remaining followed pages in 12-page (60-channel) parallel bursts.
    pub async fn fetch_followed_remaining(
        &self,
        auth: &crate::services::KickAuthContext,
        start_cursor: u64,
        max_channels: usize,
    ) -> Vec<FollowedChannelEntry> {
        let mut entries: Vec<FollowedChannelEntry> = Vec::new();
        let mut seen_slugs: HashSet<String> = HashSet::new();
        let mut cursor = start_cursor;

        for _burst in 0..8u32 {
            if entries.len() >= max_channels {
                break;
            }
            let urls: Vec<String> = (0..12u64)
                .map(|idx| {
                    format!(
                        "https://kick.com/api/v2/channels/followed?cursor={}",
                        cursor + idx * 5
                    )
                })
                .collect();

            let bodies = self.curl_parallel_get(&urls, Some(auth)).await;
            let mut reached_end = false;
            let mut advanced_cursor = None;

            for (idx, body_opt) in bodies.iter().enumerate() {
                let Some(body) = body_opt.as_deref() else {
                    reached_end = true;
                    break;
                };
                let Some((items, next_cursor)) = parse_followed_page(body) else {
                    reached_end = true;
                    break;
                };
                let count = items.len();
                for item in items {
                    if seen_slugs.insert(item.channel_slug.clone()) {
                        entries.push(item);
                    }
                }
                advanced_cursor = next_cursor.or(Some(cursor + (idx as u64 + 1) * 5));
                if count < 5 || next_cursor.is_none() || entries.len() >= max_channels {
                    reached_end = true;
                    break;
                }
            }

            if reached_end {
                break;
            }
            match advanced_cursor {
                Some(next) if next > cursor => cursor = next,
                _ => break,
            }
        }

        entries
    }

    /// Queries a batch of individual channel slugs via single-process `curl --parallel`, falling back
    /// concurrently via `Semaphore(10)` (`get_channel` v2->v1) only for any slug that failed to parse.
    pub async fn get_channels_batch(
        &self,
        slugs: &[String],
    ) -> HashMap<String, Result<KickChannelResponse, AppError>> {
        let mut unique_slugs: Vec<String> = Vec::with_capacity(slugs.len());
        let mut seen = HashSet::new();
        for raw in slugs {
            let clean = raw.trim().trim_start_matches('@').to_lowercase();
            if !clean.is_empty() && seen.insert(clean.clone()) {
                unique_slugs.push(clean);
            }
        }

        if unique_slugs.is_empty() {
            return HashMap::new();
        }

        let urls: Vec<String> = unique_slugs
            .iter()
            .map(|slug| format!("https://kick.com/api/v2/channels/{}", slug))
            .collect();
        let bodies = self.curl_parallel_get(&urls, None).await;

        let mut results: HashMap<String, Result<KickChannelResponse, AppError>> =
            HashMap::with_capacity(unique_slugs.len());
        let mut fallback_slugs: Vec<String> = Vec::new();

        for (slug, body_opt) in unique_slugs.into_iter().zip(bodies.into_iter()) {
            let parsed_ok = body_opt
                .as_deref()
                .and_then(|b| serde_json::from_str::<KickChannelResponse>(b).ok())
                .filter(|r| r.id.is_some() || r.slug.is_some() || r.user.is_some());

            if let Some(resp) = parsed_ok {
                results.insert(slug, Ok(resp));
            } else {
                fallback_slugs.push(slug);
            }
        }

        if !fallback_slugs.is_empty() {
            let sem = Arc::new(Semaphore::new(10));
            let tasks: Vec<_> = fallback_slugs
                .into_iter()
                .map(|slug| {
                    let sem_c = Arc::clone(&sem);
                    async move {
                        let _permit = sem_c.acquire().await;
                        let res = self.get_channel(&slug).await;
                        (slug, res)
                    }
                })
                .collect();

            for (slug, res) in futures_util::future::join_all(tasks).await {
                results.insert(slug, res);
            }
        }

        results
    }

    /// Fetches the top currently live Turkish Kick channels sorted by viewer count.
    pub async fn fetch_top_tr_livestreams(&self, limit: usize) -> Result<Vec<ChannelCard>, AppError> {
        let target = limit.clamp(1, 24);
        let featured_url = "https://kick.com/stream/featured-livestreams/tr";
        let list_url = "https://kick.com/stream/livestreams/tr?page=1&limit=28&sort=desc&strict=true";

        let mut seen = HashSet::new();
        let mut cards = Vec::new();

        let primary_body = match Self::curl_json(featured_url).await {
            Some((200..=299, body)) => Ok(body),
            _ => self.public_json(featured_url).await,
        }?;

        for card in parse_top_tr_livestreams(&primary_body, true) {
            if seen.insert(card.channel_name.clone()) {
                cards.push(card);
            }
        }

        if cards.len() < target {
            let extra_body_opt = match Self::curl_json(list_url).await {
                Some((200..=299, body)) => Some(body),
                _ => self.public_json(list_url).await.ok(),
            };
            if let Some(extra_body) = extra_body_opt {
                for card in parse_top_tr_livestreams(&extra_body, true) {
                    if seen.insert(card.channel_name.clone()) {
                        cards.push(card);
                    }
                }
            }
        }

        cards.sort_by(|a, b| b.viewers.cmp(&a.viewers));
        cards.truncate(target);
        Ok(cards)
    }

    /// Samples Turkish livestream pages in a single parallel curl batch and returns
    /// live Turkish channels currently between 5 and 30 viewers.
    pub async fn fetch_small_tr_livestreams(
        &self,
        limit: usize,
    ) -> Result<Vec<ChannelCard>, AppError> {
        let target = limit.clamp(1, 30);
        let pages: [u32; 10] = [2, 5, 8, 11, 14, 17, 20, 22, 24, 26];
        let urls: Vec<String> = pages
            .iter()
            .map(|p| {
                format!(
                    "https://kick.com/stream/livestreams/tr?page={}&limit=32&sort=desc&strict=true",
                    p
                )
            })
            .collect();

        let responses = self.curl_parallel_get(&urls, None).await;
        let mut collected = Vec::new();
        for body in responses.into_iter().flatten() {
            collected.extend(parse_top_tr_livestreams(&body, true));
        }

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x517c_c1b7_2722_0a95);
        let seq = SMALL_TR_RNG_SEQ.fetch_add(1, Ordering::Relaxed);
        let seed = nanos ^ seq.rotate_left(17);

        Ok(filter_small_tr_livestreams(collected, 5, 30, target, seed))
    }

    /// Resolves the active live VOD (`is_live == true`) playlist for full-broadcast rewind.
    /// Invoked on-demand only when the user scrubs earlier than the local RAM back-buffer.
    pub async fn get_live_dvr_source(
        &self,
        channel_name: &str,
        preferred_height: Option<u32>,
    ) -> Result<LiveDvrSource, AppError> {
        let clean = channel_name.trim().trim_start_matches('@').to_lowercase();
        if clean.is_empty() {
            return Err(AppError::InvalidInput("Kanal adı belirtilmedi".to_string()));
        }

        let cached = self.dvr_cache.lock().ok().and_then(|mut cache| {
            if let Some((ts, entry)) = cache.get(&clean) {
                if ts.elapsed() < DVR_CACHE_TTL {
                    return Some(entry.clone());
                }
                cache.remove(&clean);
            }
            None
        });

        let resolved = match cached {
            Some(entry) => entry,
            None => {
                let url = format!("https://kick.com/api/v2/channels/{}/videos", clean);
                let body = match Self::curl_json(&url).await {
                    Some((200..=299, b)) => b,
                    _ => self.public_json(&url).await?,
                };
                let parsed = parse_live_dvr_video_source(&body);
                if let Ok(mut cache) = self.dvr_cache.lock() {
                    if cache.len() > 64 {
                        cache.retain(|_, (ts, _)| ts.elapsed() < DVR_CACHE_TTL);
                        if cache.len() > 64 {
                            cache.clear();
                        }
                    }
                    cache.insert(clean.clone(), (Instant::now(), parsed.clone()));
                }
                parsed
            }
        };

        let Some((source_url, started_at)) = resolved else {
            return Err(AppError::StreamUnavailable(
                "Bu yayıncı canlı yayın kaydını (VOD) kapatmış; yalnızca izlediğiniz son dakikalar geri sarılabilir.".to_string(),
            ));
        };

        let variants = self.get_hls_variants(&source_url).await.unwrap_or_default();
        let chosen = if let Some(target_h) = preferred_height.filter(|&h| h > 0) {
            variants
                .iter()
                .find(|v| v.height == target_h)
                .or_else(|| variants.iter().find(|v| v.height > 0 && v.height <= target_h))
                .or_else(|| variants.iter().find(|v| v.height == 1080))
                .or_else(|| variants.iter().find(|v| v.height == 720))
                .or_else(|| variants.first())
        } else {
            variants
                .iter()
                .find(|v| v.height == 1080)
                .or_else(|| variants.iter().find(|v| v.height == 720))
                .or_else(|| variants.first())
        };

        let playlist_url = chosen
            .map(|v| v.url.clone())
            .unwrap_or_else(|| source_url);

        let direct_duration = match self
            .client
            .get(&playlist_url)
            .header("Referer", "https://kick.com/")
            .header("Origin", "https://kick.com")
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => resp
                .text()
                .await
                .ok()
                .and_then(|t| parse_hls_playlist_duration_secs(&t)),
            _ => None,
        };
        let exact_playlist_duration = match direct_duration {
            Some(dur) => Some(dur),
            None => match Self::curl_json(&playlist_url).await {
                Some((200..=299, text)) => parse_hls_playlist_duration_secs(&text),
                _ => None,
            },
        };

        let total_secs_hint = exact_playlist_duration.unwrap_or_else(|| {
            started_at
                .as_deref()
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map(|dt| {
                    (chrono::Utc::now() - dt.with_timezone(&chrono::Utc))
                        .num_seconds()
                        .max(0) as f64
                })
                .unwrap_or(0.0)
        });

        Ok(LiveDvrSource {
            playlist_url,
            total_secs_hint,
        })
    }
}

/// Parses one page from `/api/v2/channels/followed` into `(entries, nextCursor)`.
pub fn parse_followed_page(body: &str) -> Option<(Vec<FollowedChannelEntry>, Option<u64>)> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let items = value.get("channels")?.as_array()?;
    let next_cursor = value.get("nextCursor").and_then(|v| {
        v.as_u64()
            .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
    });

    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let raw_slug = item
            .get("channel_slug")
            .and_then(|v| v.as_str())
            .or_else(|| item.get("slug").and_then(|v| v.as_str()))
            .or_else(|| {
                item.get("channel")
                    .and_then(|ch| ch.get("slug"))
                    .and_then(|v| v.as_str())
            })
            .unwrap_or("");
        let slug = raw_slug.trim().trim_start_matches('@').to_lowercase();
        if slug.is_empty() {
            continue;
        }

        let is_live = item
            .get("is_live")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let title = item
            .get("session_title")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let category = item
            .get("category_name")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let viewers = item
            .get("viewer_count")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let avatar_url = item
            .get("profile_picture")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let started_at = if is_live {
            item.get("start_time")
                .or_else(|| item.get("started_at"))
                .or_else(|| item.get("created_at"))
                .and_then(|v| v.as_str())
                .and_then(normalize_kick_utc_timestamp)
                .or_else(|| {
                    item.get("livestream").and_then(|ls| {
                        ls.get("start_time")
                            .or_else(|| ls.get("started_at"))
                            .or_else(|| ls.get("created_at"))
                            .and_then(|v| v.as_str())
                            .and_then(normalize_kick_utc_timestamp)
                    })
                })
        } else {
            None
        };

        out.push(FollowedChannelEntry {
            channel_slug: slug,
            is_live,
            title,
            category,
            viewers,
            avatar_url,
            started_at,
        });
    }

    Some((out, next_cursor))
}

/// Parses Kick's `featured-livestreams/tr` or `livestreams/tr` payload into live `ChannelCard` entries.
pub fn parse_top_tr_livestreams(body: &str, only_turkish: bool) -> Vec<ChannelCard> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return Vec::new();
    };
    let Some(items) = value
        .get("data")
        .and_then(|v| v.as_array())
        .or_else(|| value.as_array())
    else {
        return Vec::new();
    };

    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if item.get("is_live").and_then(|v| v.as_bool()) == Some(false) {
            continue;
        }
        if only_turkish {
            let lang = item
                .get("language")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_lowercase();
            if !matches!(lang.as_str(), "turkish" | "türkçe" | "tr") {
                continue;
            }
        }

        let Some(channel_obj) = item.get("channel") else {
            continue;
        };
        let raw_slug = channel_obj
            .get("slug")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let slug = raw_slug.trim().trim_start_matches('@').to_lowercase();
        if slug.is_empty() {
            continue;
        }

        let viewers = item
            .get("viewer_count")
            .and_then(|v| v.as_i64())
            .or_else(|| item.get("viewers").and_then(|v| v.as_i64()))
            .unwrap_or(0);
        let title = item
            .get("session_title")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let category = item
            .get("categories")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|cat| cat.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let avatar_url = channel_obj
            .get("user")
            .and_then(|u| {
                u.get("profilepic")
                    .or_else(|| u.get("profile_pic"))
                    .and_then(|v| v.as_str())
            })
            .unwrap_or_default()
            .to_string();
        let playback_url = channel_obj
            .get("playback_url")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let thumbnail_url = item
            .get("thumbnail")
            .and_then(|t| t.get("src"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let started_at = item
            .get("start_time")
            .or_else(|| item.get("started_at"))
            .or_else(|| item.get("created_at"))
            .and_then(|v| v.as_str())
            .and_then(normalize_kick_utc_timestamp);

        out.push(ChannelCard {
            channel_name: slug,
            is_live: true,
            title,
            category,
            viewers,
            verified: false,
            avatar_url,
            group_name: Some("TR Top 12".to_string()),
            is_playing: false,
            chatroom_id: None,
            playback_url,
            thumbnail_url,
            started_at,
        });
    }

    out
}

/// Filters live channels to those strictly within `[min_viewers, max_viewers]`, deduplicates,
/// shuffles them independently of viewer count using `seed`, and caps at `limit`.
pub fn filter_small_tr_livestreams(
    cards: Vec<ChannelCard>,
    min_viewers: i64,
    max_viewers: i64,
    limit: usize,
    seed: u64,
) -> Vec<ChannelCard> {
    let mut seen = HashSet::new();
    let mut out: Vec<ChannelCard> = cards
        .into_iter()
        .filter(|c| c.is_live && c.viewers >= min_viewers && c.viewers <= max_viewers)
        .filter(|c| seen.insert(c.channel_name.clone()))
        .collect();

    let mut state = if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed };
    for i in (1..out.len()).rev() {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        let rnd = state.wrapping_mul(0x2545_F491_4F6C_DD1D);
        let j = (rnd as usize) % (i + 1);
        out.swap(i, j);
    }

    out.truncate(limit);
    out
}