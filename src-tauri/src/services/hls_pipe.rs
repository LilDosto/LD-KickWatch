use crate::error::AppError;
use crate::services::kick_api::{parse_hls_variants, validate_stream_url, HlsVariant};
use futures_util::StreamExt;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, RANGE, USER_AGENT};
use reqwest::{Response, Url};
use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Notify};

const TS_PACKET_SIZE: usize = 188;
const PCR_WRAP_SECS: f64 = 8_589_934_592.0 / 90_000.0;
const POLL_INTERVAL: Duration = Duration::from_millis(200);
const PLAYLIST_FETCH_TIMEOUT: Duration = Duration::from_secs(5);
const SEGMENT_FIRST_BYTE_TIMEOUT: Duration = Duration::from_secs(12);
const SEGMENT_CHUNK_TIMEOUT: Duration = Duration::from_secs(12);
const LOCAL_ACCEPT_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_SEEN_SEGMENTS: usize = 256;
const SEGMENT_QUEUE_CAPACITY: usize = 128;
const MAX_DVR_RING_BYTES: usize = 140 * 1024 * 1024;

static SESSION_COUNTER: AtomicU64 = AtomicU64::new(1);

static PIPE_RUNTIME: LazyLock<Option<tokio::runtime::Runtime>> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("hls-pipe-rt")
        .enable_all()
        .build()
        .ok()
});

static PIPE_HTTP_CLIENT: LazyLock<Option<reqwest::Client>> = LazyLock::new(|| {
    reqwest::Client::builder()
        .tcp_nodelay(true)
        .http2_adaptive_window(true)
        .pool_max_idle_per_host(12)
        .pool_idle_timeout(Duration::from_secs(90))
        .connect_timeout(Duration::from_secs(6))
        .build()
        .ok()
});

fn pipe_runtime() -> Result<&'static tokio::runtime::Runtime, AppError> {
    PIPE_RUNTIME
        .as_ref()
        .ok_or_else(|| AppError::General("HLS pipe Tokio runtime başlatılamadı".to_string()))
}

fn shared_http_client() -> Result<&'static reqwest::Client, AppError> {
    PIPE_HTTP_CLIENT
        .as_ref()
        .ok_or_else(|| AppError::General("HLS pipe HTTP istemcisi başlatılamadı".to_string()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipeMode {
    Prefetch,
    LlHlsPart,
    StandardTs,
}

impl PipeMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            PipeMode::Prefetch => "prefetch",
            PipeMode::LlHlsPart => "llhls-part",
            PipeMode::StandardTs => "standard-ts",
        }
    }

    fn base_ingest_secs(&self) -> f64 {
        match self {
            PipeMode::Prefetch | PipeMode::LlHlsPart => 0.65,
            PipeMode::StandardTs => 1.10,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegmentKind {
    Regular,
    Part,
    Prefetch,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HlsSegment {
    pub url: String,
    pub canonical_key: String,
    pub duration_secs: f64,
    pub kind: SegmentKind,
    pub independent: bool,
    pub pdt_ms: Option<i64>,
    pub byte_range: Option<(u64, u64)>,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedMediaPlaylist {
    pub is_master: bool,
    pub has_encryption: bool,
    pub has_init_map: bool,
    pub is_endlist: bool,
    pub target_duration_secs: f64,
    pub media_sequence: u64,
    pub server_time_ms: Option<i64>,
    pub stream_total_secs: Option<f64>,
    pub segments: Vec<HlsSegment>,
    pub parts: Vec<HlsSegment>,
    pub prefetches: Vec<HlsSegment>,
}

#[derive(Debug, Clone)]
pub struct PipeSnapshot {
    pub live_edge_media_secs: f64,
    pub calibrated: bool,
    pub base_ingest_secs: f64,
    pub segments_streamed: u64,
    pub bytes_streamed: u64,
    pub stream_uptime_secs: Option<f64>,
    pub last_error: Option<String>,
}

#[derive(Debug)]
struct PipeTelemetryState {
    mode: PipeMode,
    started_at: Instant,
    initial_hint_secs: f64,
    total_pushed_media_secs: f64,
    live_edge_anchor: Option<(Instant, f64)>,
    stream_uptime_anchor: Option<(Instant, f64)>,
    segments_streamed: u64,
    bytes_streamed: u64,
    last_error: Option<String>,
}

impl PipeTelemetryState {
    fn new(mode: PipeMode, initial_hint_secs: f64, initial_uptime_secs: Option<f64>) -> Self {
        Self {
            mode,
            started_at: Instant::now(),
            initial_hint_secs: initial_hint_secs.clamp(0.0, 8.0),
            total_pushed_media_secs: 0.0,
            live_edge_anchor: None,
            stream_uptime_anchor: initial_uptime_secs
                .filter(|v| v.is_finite() && *v > 0.0)
                .map(|v| (Instant::now(), v)),
            segments_streamed: 0,
            bytes_streamed: 0,
            last_error: None,
        }
    }

    fn record_playlist_uptime(&mut self, total_secs: Option<f64>) {
        if let Some(secs) = total_secs.filter(|v| v.is_finite() && *v > 0.0) {
            self.stream_uptime_anchor = Some((Instant::now(), secs));
        }
    }

    fn record_bytes(&mut self, n: usize) {
        self.bytes_streamed = self.bytes_streamed.saturating_add(n as u64);
    }

    fn record_segment_eof(&mut self, duration_secs: f64, seg_elapsed: Duration) {
        self.segments_streamed = self.segments_streamed.saturating_add(1);
        let safe_dur = if duration_secs.is_finite() && duration_secs > 0.0 {
            duration_secs
        } else {
            2.0
        };
        self.total_pushed_media_secs += safe_dur;

        let elapsed_s = seg_elapsed.as_secs_f64();
        let can_anchor_live_edge = match self.mode {
            PipeMode::Prefetch | PipeMode::LlHlsPart => {
                elapsed_s >= (safe_dur * 0.45).min(0.8) || self.segments_streamed >= 2
            }
            PipeMode::StandardTs => self.segments_streamed >= 2,
        };

        if can_anchor_live_edge {
            self.live_edge_anchor = Some((Instant::now(), self.total_pushed_media_secs));
        } else if let Some((anchor_inst, anchor_media)) = self.live_edge_anchor {
            if anchor_media < self.total_pushed_media_secs {
                self.live_edge_anchor = Some((anchor_inst, self.total_pushed_media_secs));
            }
        }
    }

    fn snapshot(&self) -> PipeSnapshot {
        let (live_edge_media_secs, calibrated) = match self.live_edge_anchor {
            Some((anchor_inst, anchor_media)) => (
                anchor_media + anchor_inst.elapsed().as_secs_f64(),
                true,
            ),
            None => (
                self.initial_hint_secs + self.started_at.elapsed().as_secs_f64(),
                false,
            ),
        };
        let stream_uptime_secs = self
            .stream_uptime_anchor
            .map(|(anchor_inst, anchor_secs)| anchor_secs + anchor_inst.elapsed().as_secs_f64());

        PipeSnapshot {
            live_edge_media_secs,
            calibrated,
            base_ingest_secs: self.mode.base_ingest_secs(),
            segments_streamed: self.segments_streamed,
            bytes_streamed: self.bytes_streamed,
            stream_uptime_secs,
            last_error: self.last_error.clone(),
        }
    }
}

pub enum PipeStartResult {
    Piped(HlsPipeSession),
    DirectFallback(String),
}

#[derive(Debug, Clone)]
pub struct BufferedDvrSegment {
    pub seq: u64,
    pub duration_secs: f64,
    pub first_pcr_secs: Option<f64>,
    pub last_pcr_secs: Option<f64>,
    pub bytes: Arc<Vec<u8>>,
}

#[derive(Debug)]
pub struct DvrRingBuffer {
    segments: VecDeque<BufferedDvrSegment>,
    next_seq: u64,
    total_bytes: usize,
    total_secs: f64,
    max_bytes: usize,
}

impl Default for DvrRingBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl DvrRingBuffer {
    pub fn new() -> Self {
        Self::with_max_bytes(MAX_DVR_RING_BYTES)
    }

    pub fn with_max_bytes(max_bytes: usize) -> Self {
        Self {
            segments: VecDeque::new(),
            next_seq: 0,
            total_bytes: 0,
            total_secs: 0.0,
            max_bytes: max_bytes.max(TS_PACKET_SIZE * 16),
        }
    }

    pub fn push(&mut self, bytes: Vec<u8>, duration_secs: f64) {
        self.push_with_pcr(bytes, duration_secs, None, None);
    }

    pub fn push_with_pcr(
        &mut self,
        bytes: Vec<u8>,
        duration_secs: f64,
        first_pcr_secs: Option<f64>,
        last_pcr_secs: Option<f64>,
    ) {
        if bytes.is_empty() {
            return;
        }
        let safe_dur = if duration_secs.is_finite() && duration_secs > 0.0 {
            duration_secs
        } else {
            2.0
        };
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        let len = bytes.len();
        self.total_bytes = self.total_bytes.saturating_add(len);
        self.total_secs += safe_dur;
        self.segments.push_back(BufferedDvrSegment {
            seq,
            duration_secs: safe_dur,
            first_pcr_secs: first_pcr_secs.filter(|v| v.is_finite()),
            last_pcr_secs: last_pcr_secs.filter(|v| v.is_finite()),
            bytes: Arc::new(bytes),
        });

        while self.total_bytes > self.max_bytes && self.segments.len() > 2 {
            if let Some(old) = self.segments.pop_front() {
                self.total_bytes = self.total_bytes.saturating_sub(old.bytes.len());
                self.total_secs = (self.total_secs - old.duration_secs).max(0.0);
            }
        }
    }

    pub fn pts_bounds(&self) -> Option<(f64, f64)> {
        let first = self.segments.iter().find_map(|s| s.first_pcr_secs)?;
        let last = self.segments.iter().rev().find_map(|s| s.last_pcr_secs)?;
        if last >= first && (last - first) <= self.total_secs + 30.0 {
            Some((first, last))
        } else {
            None
        }
    }

    pub fn total_secs(&self) -> f64 {
        self.total_secs
    }

    pub fn len(&self) -> usize {
        self.segments.len()
    }

    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    pub fn get_segment(&self, seq: u64) -> Option<Arc<Vec<u8>>> {
        self.segments
            .iter()
            .find(|s| s.seq == seq)
            .map(|s| Arc::clone(&s.bytes))
    }

    pub fn render_m3u8(&self, token: &str) -> String {
        let max_dur = self
            .segments
            .iter()
            .map(|s| s.duration_secs)
            .fold(2.0f64, f64::max)
            .ceil()
            .max(1.0) as u64;
        let media_seq = self.segments.front().map(|s| s.seq).unwrap_or(0);

        let mut out = String::with_capacity(128 + self.segments.len() * 48);
        out.push_str("#EXTM3U\n#EXT-X-VERSION:3\n");
        out.push_str(&format!("#EXT-X-TARGETDURATION:{}\n", max_dur));
        out.push_str(&format!("#EXT-X-MEDIA-SEQUENCE:{}\n", media_seq));

        for seg in &self.segments {
            out.push_str(&format!(
                "#EXTINF:{:.3},\n/dvr/{}/seg/{}.ts\n",
                seg.duration_secs, token, seg.seq
            ));
        }
        out
    }
}

/// Decodes a 33-bit 90kHz MPEG-TS PCR base timestamp from an aligned 188-byte packet.
pub fn extract_ts_pcr_secs(packet: &[u8]) -> Option<f64> {
    if packet.len() < TS_PACKET_SIZE || packet[0] != 0x47 {
        return None;
    }
    let afc = (packet[3] >> 4) & 0x03;
    if afc != 2 && afc != 3 {
        return None;
    }
    let af_len = packet[4] as usize;
    if af_len < 7 || (packet[5] & 0x10) == 0 {
        return None;
    }
    let base: u64 = ((packet[6] as u64) << 25)
        | ((packet[7] as u64) << 17)
        | ((packet[8] as u64) << 9)
        | ((packet[9] as u64) << 1)
        | ((packet[10] as u64) >> 7);
    Some(base as f64 / 90_000.0)
}

fn compute_pcr_duration(first: Option<f64>, last: Option<f64>, fallback: f64) -> f64 {
    if let (Some(f), Some(l)) = (first, last) {
        let mut diff = l - f;
        if diff < -40_000.0 {
            diff += PCR_WRAP_SECS;
        }
        if (0.25..=16.0).contains(&diff) {
            return diff;
        }
    }
    fallback
}

/// Measures actual segment playback duration using first and last PCR timestamps.
pub fn measure_ts_duration_secs(data: &[u8], fallback: f64) -> f64 {
    let mut first: Option<f64> = None;
    let mut last: Option<f64> = None;
    for pkt in data.chunks_exact(TS_PACKET_SIZE) {
        if let Some(pcr) = extract_ts_pcr_secs(pkt) {
            if first.is_none() {
                first = Some(pcr);
            }
            last = Some(pcr);
        }
    }
    compute_pcr_duration(first, last, fallback)
}

fn find_ts_sync_offset(chunk: &[u8]) -> usize {
    if chunk.is_empty() || chunk[0] == 0x47 {
        return 0;
    }
    for i in 1..chunk.len() {
        if chunk[i] == 0x47 && (i + TS_PACKET_SIZE >= chunk.len() || chunk[i + TS_PACKET_SIZE] == 0x47)
        {
            return i;
        }
    }
    0
}

pub struct HlsPipeSession {
    local_url: String,
    dvr_playlist_url: String,
    mode: PipeMode,
    playlist_url: Arc<RwLock<String>>,
    telemetry: Arc<Mutex<PipeTelemetryState>>,
    dvr_ring: Option<Arc<Mutex<DvrRingBuffer>>>,
    live_sink: Arc<tokio::sync::Mutex<Option<TcpStream>>>,
    dvr_mode_detached: Arc<AtomicBool>,
    cancel: Arc<Notify>,
    cancelled: Arc<AtomicBool>,
    poller_handle: Option<tokio::task::JoinHandle<()>>,
    server_handle: Option<tokio::task::JoinHandle<()>>,
    pump_handle: Option<tokio::task::JoinHandle<()>>,
}

impl HlsPipeSession {
    pub fn start(
        upstream_url: &str,
        user_agent: &str,
        custom_headers: &[(String, String)],
        record_dvr: bool,
    ) -> Result<PipeStartResult, AppError> {
        validate_stream_url(upstream_url)?;

        let rt = pipe_runtime()?;
        let client = shared_http_client()?.clone();
        let headers = build_request_headers(user_agent, custom_headers);
        let upstream = upstream_url.to_string();

        let (tx, rx) = std::sync::mpsc::sync_channel::<Result<PipeStartResult, AppError>>(1);
        rt.spawn(async move {
            let res = start_async(client, upstream, headers, record_dvr).await;
            let _ = tx.send(res);
        });

        rx.recv().map_err(|_| {
            AppError::General("HLS yerel pipe başlatma görevi beklenmedik şekilde sonlandı".to_string())
        })?
    }

    pub fn local_url(&self) -> &str {
        &self.local_url
    }

    pub fn dvr_playlist_url(&self) -> &str {
        &self.dvr_playlist_url
    }

    pub fn mode(&self) -> PipeMode {
        self.mode
    }

    pub fn dvr_total_secs(&self) -> f64 {
        self.dvr_ring
            .as_ref()
            .and_then(|ring| ring.lock().ok().map(|g| g.total_secs()))
            .unwrap_or(0.0)
    }

    pub fn dvr_pts_bounds(&self) -> Option<(f64, f64)> {
        self.dvr_ring
            .as_ref()
            .and_then(|ring| ring.lock().ok().and_then(|g| g.pts_bounds()))
    }

    pub fn update_playlist_url(&self, new_url: &str) -> Result<(), AppError> {
        let validated = validate_stream_url(new_url)?;
        if let Ok(mut guard) = self.playlist_url.write() {
            *guard = validated.to_string();
        }
        Ok(())
    }

    pub fn detach_live_consumer(&self) {
        self.dvr_mode_detached.store(true, Ordering::SeqCst);
        if let Ok(rt) = pipe_runtime() {
            let sink = Arc::clone(&self.live_sink);
            rt.spawn(async move {
                let mut guard = sink.lock().await;
                if let Some(mut stream) = guard.take() {
                    let _ = stream.shutdown().await;
                }
            });
        }
    }

    pub fn snapshot(&self) -> PipeSnapshot {
        match self.telemetry.lock() {
            Ok(guard) => guard.snapshot(),
            Err(_) => PipeSnapshot {
                live_edge_media_secs: 0.0,
                calibrated: false,
                base_ingest_secs: self.mode.base_ingest_secs(),
                segments_streamed: 0,
                bytes_streamed: 0,
                stream_uptime_secs: None,
                last_error: None,
            },
        }
    }

    pub fn stop(&self) {
        if !self.cancelled.swap(true, Ordering::SeqCst) {
            self.cancel.notify_waiters();
        }
    }
}

impl Drop for HlsPipeSession {
    fn drop(&mut self) {
        self.stop();
        if let Some(handle) = self.poller_handle.take() {
            handle.abort();
        }
        if let Some(handle) = self.server_handle.take() {
            handle.abort();
        }
        if let Some(handle) = self.pump_handle.take() {
            handle.abort();
        }
    }
}

pub struct SeenTracker {
    order: VecDeque<String>,
    set: HashSet<String>,
    capacity: usize,
}

impl SeenTracker {
    pub fn new(capacity: usize) -> Self {
        Self {
            order: VecDeque::with_capacity(capacity),
            set: HashSet::with_capacity(capacity),
            capacity: capacity.max(16),
        }
    }

    pub fn contains(&self, key: &str) -> bool {
        self.set.contains(key)
    }

    pub fn insert(&mut self, key: String) -> bool {
        if self.set.contains(&key) {
            return false;
        }
        if self.order.len() >= self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.set.remove(&oldest);
            }
        }
        self.order.push_back(key.clone());
        self.set.insert(key);
        true
    }
}

fn build_request_headers(user_agent: &str, custom_headers: &[(String, String)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    let trimmed_ua = user_agent.trim();
    if !trimmed_ua.is_empty() {
        if let Ok(val) = HeaderValue::from_str(trimmed_ua) {
            map.insert(USER_AGENT, val);
        }
    }

    for (raw_key, raw_val) in custom_headers {
        let key = raw_key.trim();
        let val = raw_val.trim();
        if key.is_empty() || val.is_empty() || key.eq_ignore_ascii_case("user-agent") {
            continue;
        }
        if let (Ok(name), Ok(value)) = (
            HeaderName::from_bytes(key.as_bytes()),
            HeaderValue::from_str(val),
        ) {
            map.insert(name, value);
        }
    }

    map
}

fn extract_m3u8_attrs(raw: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;

    for ch in raw.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                current.push(ch);
            }
            ',' if !in_quotes => {
                if !current.trim().is_empty() {
                    parts.push(current.trim().to_string());
                }
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    if !current.trim().is_empty() {
        parts.push(current.trim().to_string());
    }

    for part in parts {
        if let Some((k, v)) = part.split_once('=') {
            let key = k.trim().to_ascii_uppercase();
            let val = v.trim().trim_matches('"').trim().to_string();
            pairs.push((key, val));
        }
    }

    pairs
}

fn find_attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.as_str())
}

fn resolve_uri(base: Option<&Url>, raw_uri: &str) -> Option<String> {
    let trimmed = raw_uri.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(abs) = Url::parse(trimmed) {
        return Some(abs.to_string());
    }
    base.and_then(|b| b.join(trimmed).ok()).map(|u| u.to_string())
}

pub fn canonical_segment_key(url: &str, byte_range: Option<(u64, u64)>) -> String {
    let base_key = match Url::parse(url) {
        Ok(mut parsed) => {
            let kept: Vec<(String, String)> = parsed
                .query_pairs()
                .filter(|(k, _)| !k.eq_ignore_ascii_case("dna"))
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect();
            parsed.set_fragment(None);
            if kept.is_empty() {
                parsed.set_query(None);
            } else {
                parsed.query_pairs_mut().clear().extend_pairs(&kept);
            }
            parsed.to_string()
        }
        Err(_) => {
            let without_frag = url.split('#').next().unwrap_or(url);
            match without_frag.split_once('?') {
                Some((path, query)) => {
                    let kept: Vec<&str> = query
                        .split('&')
                        .filter(|p| {
                            let k = p.split('=').next().unwrap_or("");
                            !k.eq_ignore_ascii_case("dna")
                        })
                        .collect();
                    if kept.is_empty() {
                        path.to_string()
                    } else {
                        format!("{}?{}", path, kept.join("&"))
                    }
                }
                None => without_frag.to_string(),
            }
        }
    };

    match byte_range {
        Some((off, len)) => format!("{}@{}+{}", base_key, off, len),
        None => base_key,
    }
}

fn parse_byte_range(spec: &str, running_offset: &mut u64) -> Option<(u64, u64)> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (len_str, off_opt) = match trimmed.split_once('@') {
        Some((l, o)) => (l.trim(), Some(o.trim())),
        None => (trimmed, None),
    };
    let len = len_str.parse::<u64>().ok()?;
    let offset = match off_opt {
        Some(o) => o.parse::<u64>().ok()?,
        None => *running_offset,
    };
    *running_offset = offset.saturating_add(len);
    Some((offset, len))
}

fn parse_daterange_server_time_ms(rest: &str) -> Option<i64> {
    let attrs = extract_m3u8_attrs(rest);
    if let Some(srv) = find_attr(&attrs, "X-SERVER-TIME") {
        if let Ok(secs) = srv.parse::<f64>() {
            if secs.is_finite() && secs > 0.0 {
                return Some((secs * 1000.0).round() as i64);
            }
        }
    }
    let is_timestamp = find_attr(&attrs, "CLASS")
        .map(|c| c.eq_ignore_ascii_case("timestamp"))
        .unwrap_or(false);
    if is_timestamp {
        if let Some(start_date) = find_attr(&attrs, "START-DATE") {
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(start_date) {
                return Some(dt.timestamp_millis());
            }
        }
    }
    None
}

fn url_looks_like_fmp4(url: &str) -> bool {
    let path_only = url.split('?').next().unwrap_or(url).to_ascii_lowercase();
    path_only.ends_with(".m4s")
        || path_only.ends_with(".mp4")
        || path_only.ends_with(".cmfv")
        || path_only.ends_with(".cmfa")
        || path_only.ends_with(".init")
}

pub fn parse_media_playlist(playlist_url: &str, text: &str) -> ParsedMediaPlaylist {
    let base = Url::parse(playlist_url).ok();
    let mut parsed = ParsedMediaPlaylist {
        target_duration_secs: 2.0,
        ..Default::default()
    };

    let mut expect_variant_uri = false;
    let mut pending_duration: Option<f64> = None;
    let mut pending_pdt_ms: Option<i64> = None;
    let mut pending_byte_range: Option<(u64, u64)> = None;
    let mut regular_byte_offset: u64 = 0;
    let mut part_byte_offset: u64 = 0;
    let mut last_regular_duration: Option<f64> = None;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            let _ = rest;
            parsed.is_master = true;
            expect_variant_uri = true;
            continue;
        }

        if let Some(rest) = line.strip_prefix("#EXT-X-TARGETDURATION:") {
            if let Ok(td) = rest.trim().parse::<f64>() {
                if td.is_finite() && td > 0.0 {
                    parsed.target_duration_secs = td;
                }
            }
            continue;
        }

        if let Some(rest) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            if let Ok(seq) = rest.trim().parse::<u64>() {
                parsed.media_sequence = seq;
            }
            continue;
        }

        if let Some(rest) = line
            .strip_prefix("#EXT-X-NET-LIVE-VIDEO-TOTAL-SECS:")
            .or_else(|| line.strip_prefix("#EXT-X-TWITCH-TOTAL-SECS:"))
        {
            if let Ok(secs) = rest.trim().parse::<f64>() {
                if secs.is_finite() && secs > 0.0 {
                    parsed.stream_total_secs = Some(secs);
                }
            }
            continue;
        }

        if let Some(rest) = line.strip_prefix("#EXT-X-KEY:") {
            let attrs = extract_m3u8_attrs(rest);
            let method = find_attr(&attrs, "METHOD").unwrap_or("NONE");
            if !method.eq_ignore_ascii_case("NONE") {
                parsed.has_encryption = true;
            }
            continue;
        }

        if line.starts_with("#EXT-X-MAP:") {
            parsed.has_init_map = true;
            continue;
        }

        if line.starts_with("#EXT-X-ENDLIST") {
            parsed.is_endlist = true;
            continue;
        }

        if let Some(rest) = line.strip_prefix("#EXT-X-DATERANGE:") {
            if let Some(srv_ms) = parse_daterange_server_time_ms(rest) {
                parsed.server_time_ms = Some(srv_ms);
            }
            continue;
        }

        if let Some(rest) = line.strip_prefix("#EXT-X-PROGRAM-DATE-TIME:") {
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(rest.trim()) {
                pending_pdt_ms = Some(dt.timestamp_millis());
            }
            continue;
        }

        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let dur_part = rest.split(',').next().unwrap_or(rest).trim();
            if let Ok(dur) = dur_part.parse::<f64>() {
                if dur.is_finite() && dur > 0.0 {
                    pending_duration = Some(dur);
                }
            }
            continue;
        }

        if let Some(rest) = line.strip_prefix("#EXT-X-BYTERANGE:") {
            pending_byte_range = parse_byte_range(rest, &mut regular_byte_offset);
            continue;
        }

        if let Some(rest) = line.strip_prefix("#EXT-X-PART:") {
            let attrs = extract_m3u8_attrs(rest);
            if let Some(raw_uri) = find_attr(&attrs, "URI") {
                if let Some(url) = resolve_uri(base.as_ref(), raw_uri) {
                    if url_looks_like_fmp4(&url) {
                        parsed.has_init_map = true;
                    }
                    let duration_secs = find_attr(&attrs, "DURATION")
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|v| v.is_finite() && *v > 0.0)
                        .unwrap_or(0.5);
                    let independent = find_attr(&attrs, "INDEPENDENT")
                        .map(|v| v.eq_ignore_ascii_case("YES"))
                        .unwrap_or(false);
                    let byte_range = find_attr(&attrs, "BYTERANGE")
                        .and_then(|spec| parse_byte_range(spec, &mut part_byte_offset));
                    let canonical_key = canonical_segment_key(&url, byte_range);
                    parsed.parts.push(HlsSegment {
                        url,
                        canonical_key,
                        duration_secs,
                        kind: SegmentKind::Part,
                        independent,
                        pdt_ms: None,
                        byte_range,
                    });
                }
            }
            continue;
        }

        if let Some(raw_uri) = line.strip_prefix("#EXT-X-PREFETCH:") {
            if let Some(url) = resolve_uri(base.as_ref(), raw_uri) {
                if url_looks_like_fmp4(&url) {
                    parsed.has_init_map = true;
                }
                let duration_secs = last_regular_duration
                    .unwrap_or_else(|| parsed.target_duration_secs.clamp(1.0, 4.5))
                    .clamp(0.5, 10.0);
                let canonical_key = canonical_segment_key(&url, None);
                parsed.prefetches.push(HlsSegment {
                    url,
                    canonical_key,
                    duration_secs,
                    kind: SegmentKind::Prefetch,
                    independent: true,
                    pdt_ms: None,
                    byte_range: None,
                });
            }
            continue;
        }

        if line.starts_with('#') {
            continue;
        }

        if expect_variant_uri {
            expect_variant_uri = false;
            continue;
        }

        if let Some(url) = resolve_uri(base.as_ref(), line) {
            if url_looks_like_fmp4(&url) {
                parsed.has_init_map = true;
            }
            let duration_secs = pending_duration
                .take()
                .unwrap_or_else(|| parsed.target_duration_secs.clamp(1.0, 6.0));
            last_regular_duration = Some(duration_secs);
            let pdt_ms = pending_pdt_ms.take();
            let byte_range = pending_byte_range.take();
            let canonical_key = canonical_segment_key(&url, byte_range);

            parsed.segments.push(HlsSegment {
                url,
                canonical_key,
                duration_secs,
                kind: SegmentKind::Regular,
                independent: true,
                pdt_ms,
                byte_range,
            });
        } else {
            pending_duration = None;
            pending_pdt_ms = None;
            pending_byte_range = None;
        }
    }

    parsed
}

fn choose_preferred_variant(variants: &[HlsVariant]) -> Option<&HlsVariant> {
    variants
        .iter()
        .find(|v| v.height == 1080)
        .or_else(|| variants.iter().find(|v| v.height == 720))
        .or_else(|| variants.first())
}

async fn fetch_playlist_text(
    client: &reqwest::Client,
    url: &str,
    headers: &HeaderMap,
) -> Result<(String, String), AppError> {
    let resp = tokio::time::timeout(
        PLAYLIST_FETCH_TIMEOUT,
        client.get(url).headers(headers.clone()).send(),
    )
    .await
    .map_err(|_| AppError::General("HLS playlist isteği zaman aşımına uğradı".to_string()))?
    .map_err(AppError::Network)?;

    let status = resp.status();
    if !status.is_success() {
        return Err(AppError::General(format!(
            "HLS playlist HTTP {} döndürdü",
            status.as_u16()
        )));
    }

    let final_url = resp.url().to_string();
    let text = tokio::time::timeout(PLAYLIST_FETCH_TIMEOUT, resp.text())
        .await
        .map_err(|_| AppError::General("HLS playlist okuma zaman aşımına uğradı".to_string()))?
        .map_err(AppError::Network)?;

    Ok((final_url, text))
}

fn compute_initial_hint_secs(parsed: &ParsedMediaPlaylist, default_dur: f64) -> f64 {
    let last_seg_end_ms = parsed.segments.last().and_then(|s| {
        s.pdt_ms
            .map(|pdt| pdt.saturating_add((s.duration_secs * 1000.0).round() as i64))
    });

    match (parsed.server_time_ms, last_seg_end_ms) {
        (Some(srv), Some(end)) => {
            let diff = (srv - end) as f64 / 1000.0;
            if (0.0..=8.0).contains(&diff) {
                diff
            } else {
                (default_dur * 0.5).clamp(0.4, 2.0)
            }
        }
        _ => (default_dur * 0.5).clamp(0.4, 2.0),
    }
}

pub fn select_initial_segments(
    parsed: &ParsedMediaPlaylist,
    seen: &mut SeenTracker,
) -> Option<(PipeMode, Vec<HlsSegment>, f64)> {
    if !parsed.parts.is_empty() {
        for seg in &parsed.segments {
            seen.insert(seg.canonical_key.clone());
        }
        let start_idx = parsed
            .parts
            .iter()
            .rposition(|p| p.independent)
            .unwrap_or(parsed.parts.len().saturating_sub(1));

        for part in &parsed.parts[..start_idx] {
            seen.insert(part.canonical_key.clone());
        }

        let mut initial = Vec::new();
        for part in &parsed.parts[start_idx..] {
            if seen.insert(part.canonical_key.clone()) {
                initial.push(part.clone());
            }
        }
        let hint = initial
            .iter()
            .map(|p| p.duration_secs)
            .sum::<f64>()
            .clamp(0.25, 2.0);
        return Some((PipeMode::LlHlsPart, initial, hint));
    }

    if !parsed.prefetches.is_empty() {
        for seg in &parsed.segments {
            seen.insert(seg.canonical_key.clone());
        }
        let mut initial = Vec::new();
        for pref in &parsed.prefetches {
            if seen.insert(pref.canonical_key.clone()) {
                initial.push(pref.clone());
            }
        }
        let default_dur = initial
            .first()
            .map(|s| s.duration_secs)
            .unwrap_or(parsed.target_duration_secs);
        let hint = compute_initial_hint_secs(parsed, default_dur);
        return Some((PipeMode::Prefetch, initial, hint));
    }

    if let Some(last_seg) = parsed.segments.last() {
        for seg in &parsed.segments[..parsed.segments.len().saturating_sub(1)] {
            seen.insert(seg.canonical_key.clone());
        }
        let mut initial = Vec::new();
        if seen.insert(last_seg.canonical_key.clone()) {
            initial.push(last_seg.clone());
        }
        let hint = last_seg.duration_secs.clamp(0.5, 4.0);
        return Some((PipeMode::StandardTs, initial, hint));
    }

    None
}

async fn start_async(
    client: reqwest::Client,
    upstream_url: String,
    headers: HeaderMap,
    record_dvr: bool,
) -> Result<PipeStartResult, AppError> {
    let (mut effective_url, mut playlist_text) =
        fetch_playlist_text(&client, &upstream_url, &headers).await?;

    if !playlist_text.contains("#EXTM3U") {
        return Ok(PipeStartResult::DirectFallback(upstream_url));
    }

    let mut parsed = parse_media_playlist(&effective_url, &playlist_text);
    if parsed.is_master {
        let variants = parse_hls_variants(&effective_url, &playlist_text);
        let Some(chosen) = choose_preferred_variant(&variants) else {
            return Ok(PipeStartResult::DirectFallback(effective_url));
        };
        validate_stream_url(&chosen.url)?;
        let (variant_final_url, variant_text) =
            fetch_playlist_text(&client, &chosen.url, &headers).await?;
        effective_url = variant_final_url;
        playlist_text = variant_text;
        parsed = parse_media_playlist(&effective_url, &playlist_text);
    }

    if parsed.is_master || parsed.has_encryption || parsed.has_init_map {
        return Ok(PipeStartResult::DirectFallback(effective_url));
    }

    let mut seen = SeenTracker::new(MAX_SEEN_SEGMENTS);
    let Some((mode, initial_segments, initial_hint_secs)) =
        select_initial_segments(&parsed, &mut seen)
    else {
        return Ok(PipeStartResult::DirectFallback(effective_url));
    };

    if initial_segments.is_empty() {
        return Ok(PipeStartResult::DirectFallback(effective_url));
    }

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| AppError::General(format!("HLS yerel soket açılamadı: {}", e)))?;
    let local_port = listener
        .local_addr()
        .map_err(|e| AppError::General(format!("HLS yerel port alınamadı: {}", e)))?
        .port();

    let seq = SESSION_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let token = format!("{:08x}{:08x}", seq, nanos);
    let expected_path = format!("/live/{}.ts", token);
    let local_url = format!("http://127.0.0.1:{}{}", local_port, expected_path);
    let dvr_playlist_url = format!("http://127.0.0.1:{}/dvr/{}/playlist.m3u8", local_port, token);

    let playlist_url = Arc::new(RwLock::new(effective_url));
    let cancel = Arc::new(Notify::new());
    let cancelled = Arc::new(AtomicBool::new(false));
    let dvr_mode_detached = Arc::new(AtomicBool::new(false));
    let live_connected = Arc::new(Notify::new());
    let telemetry = Arc::new(Mutex::new(PipeTelemetryState::new(
        mode,
        initial_hint_secs,
        parsed.stream_total_secs,
    )));
    let dvr_ring = if record_dvr {
        Some(Arc::new(Mutex::new(DvrRingBuffer::new())))
    } else {
        None
    };
    let live_sink = Arc::new(tokio::sync::Mutex::new(None));

    let (seg_tx, seg_rx) = mpsc::channel::<HlsSegment>(SEGMENT_QUEUE_CAPACITY);
    for seg in initial_segments {
        let _ = seg_tx.try_send(seg);
    }

    let poller_handle = if !parsed.is_endlist {
        let p_client = client.clone();
        let p_url = Arc::clone(&playlist_url);
        let p_headers = headers.clone();
        let p_seen = seen;
        let p_tx = seg_tx;
        let p_cancel = Arc::clone(&cancel);
        let p_cancelled = Arc::clone(&cancelled);
        let p_telemetry = Arc::clone(&telemetry);
        Some(tokio::spawn(async move {
            run_playlist_poller(
                p_client,
                p_url,
                p_headers,
                mode,
                p_seen,
                p_tx,
                p_cancel,
                p_cancelled,
                p_telemetry,
            )
            .await;
        }))
    } else {
        drop(seg_tx);
        None
    };

    let srv_token = token.clone();
    let srv_expected_path = expected_path;
    let srv_dvr_ring = dvr_ring.clone();
    let srv_live_sink = Arc::clone(&live_sink);
    let srv_live_connected = Arc::clone(&live_connected);
    let srv_detached = Arc::clone(&dvr_mode_detached);
    let srv_cancel = Arc::clone(&cancel);
    let srv_cancelled = Arc::clone(&cancelled);
    let server_handle = tokio::spawn(async move {
        run_local_http_server(
            listener,
            srv_token,
            srv_expected_path,
            srv_dvr_ring,
            srv_live_sink,
            srv_live_connected,
            srv_detached,
            srv_cancel,
            srv_cancelled,
        )
        .await;
    });

    let pump_live_sink = Arc::clone(&live_sink);
    let pump_live_connected = Arc::clone(&live_connected);
    let pump_dvr_ring = dvr_ring.clone();
    let pump_detached = Arc::clone(&dvr_mode_detached);
    let pump_cancel = Arc::clone(&cancel);
    let pump_cancelled = Arc::clone(&cancelled);
    let pump_telemetry = Arc::clone(&telemetry);
    let pump_handle = tokio::spawn(async move {
        run_segment_pump(
            client,
            headers,
            seg_rx,
            pump_live_sink,
            pump_live_connected,
            pump_dvr_ring,
            pump_detached,
            pump_cancel,
            pump_cancelled,
            pump_telemetry,
        )
        .await;
    });

    Ok(PipeStartResult::Piped(HlsPipeSession {
        local_url,
        dvr_playlist_url,
        mode,
        playlist_url,
        telemetry,
        dvr_ring,
        live_sink,
        dvr_mode_detached,
        cancel,
        cancelled,
        poller_handle,
        server_handle: Some(server_handle),
        pump_handle: Some(pump_handle),
    }))
}

#[allow(clippy::too_many_arguments)]
async fn run_playlist_poller(
    client: reqwest::Client,
    playlist_url: Arc<RwLock<String>>,
    headers: HeaderMap,
    mode: PipeMode,
    mut seen: SeenTracker,
    seg_tx: mpsc::Sender<HlsSegment>,
    cancel: Arc<Notify>,
    cancelled: Arc<AtomicBool>,
    telemetry: Arc<Mutex<PipeTelemetryState>>,
) {
    let mut interval = tokio::time::interval(POLL_INTERVAL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // Skip immediate first tick because start_async already fetched t=0 playlist
    interval.tick().await;

    let mut consecutive_failures: u32 = 0;
    let mut consecutive_404: u32 = 0;

    loop {
        if cancelled.load(Ordering::SeqCst) {
            break;
        }
        tokio::select! {
            _ = cancel.notified() => break,
            _ = interval.tick() => {}
        }
        if cancelled.load(Ordering::SeqCst) {
            break;
        }

        let current_url = match playlist_url.read() {
            Ok(guard) => guard.clone(),
            Err(_) => break,
        };

        let poll_res = tokio::select! {
            _ = cancel.notified() => break,
            res = fetch_playlist_for_poll(&client, &current_url, &headers) => res,
        };

        let text = match poll_res {
            Ok(body) => {
                consecutive_failures = 0;
                consecutive_404 = 0;
                body
            }
            Err(PollHttpError::Status(code)) if code == 404 || code == 410 => {
                consecutive_404 += 1;
                consecutive_failures += 1;
                if consecutive_404 >= 3 || consecutive_failures >= 15 {
                    set_telemetry_error(
                        &telemetry,
                        format!("HLS playlist HTTP {} ile sonlandı", code),
                    );
                    break;
                }
                continue;
            }
            Err(PollHttpError::Status(code)) => {
                consecutive_failures += 1;
                if consecutive_failures >= 15 {
                    set_telemetry_error(
                        &telemetry,
                        format!("HLS playlist HTTP {} hatası", code),
                    );
                    break;
                }
                continue;
            }
            Err(PollHttpError::Transport(msg)) => {
                consecutive_failures += 1;
                if consecutive_failures >= 15 {
                    set_telemetry_error(&telemetry, msg);
                    break;
                }
                continue;
            }
        };

        let parsed = parse_media_playlist(&current_url, &text);
        if parsed.is_master {
            let variants = parse_hls_variants(&current_url, &text);
            if let Some(chosen) = choose_preferred_variant(&variants) {
                if validate_stream_url(&chosen.url).is_ok() {
                    if let Ok(mut guard) = playlist_url.write() {
                        *guard = chosen.url.clone();
                    }
                    continue;
                }
            }
        }
        if parsed.has_encryption || parsed.has_init_map {
            set_telemetry_error(
                &telemetry,
                "Yayın şifreli/fMP4 moduna geçti".to_string(),
            );
            break;
        }

        if parsed.stream_total_secs.is_some() {
            if let Ok(mut guard) = telemetry.lock() {
                guard.record_playlist_uptime(parsed.stream_total_secs);
            }
        }

        let mut to_enqueue = collect_new_segments(mode, &parsed, &mut seen);
        let queued = SEGMENT_QUEUE_CAPACITY.saturating_sub(seg_tx.capacity());
        if queued > 5 && to_enqueue.len() > 1 {
            if let Some(newest) = to_enqueue.pop() {
                to_enqueue = vec![newest];
            }
        }
        for seg in to_enqueue {
            let send_res = tokio::select! {
                _ = cancel.notified() => return,
                res = seg_tx.send(seg) => res,
            };
            if send_res.is_err() {
                return;
            }
        }

        if parsed.is_endlist {
            break;
        }
    }
}

enum PollHttpError {
    Status(u16),
    Transport(String),
}

async fn fetch_playlist_for_poll(
    client: &reqwest::Client,
    url: &str,
    headers: &HeaderMap,
) -> Result<String, PollHttpError> {
    let resp = tokio::time::timeout(
        PLAYLIST_FETCH_TIMEOUT,
        client.get(url).headers(headers.clone()).send(),
    )
    .await
    .map_err(|_| PollHttpError::Transport("Playlist yoklama zaman aşımı".to_string()))?
    .map_err(|e| PollHttpError::Transport(e.to_string()))?;

    let status = resp.status();
    if !status.is_success() {
        return Err(PollHttpError::Status(status.as_u16()));
    }

    tokio::time::timeout(PLAYLIST_FETCH_TIMEOUT, resp.text())
        .await
        .map_err(|_| PollHttpError::Transport("Playlist okuma zaman aşımı".to_string()))?
        .map_err(|e| PollHttpError::Transport(e.to_string()))
}

pub fn collect_new_segments(
    mode: PipeMode,
    parsed: &ParsedMediaPlaylist,
    seen: &mut SeenTracker,
) -> Vec<HlsSegment> {
    match mode {
        PipeMode::LlHlsPart => {
            for seg in &parsed.segments {
                seen.insert(seg.canonical_key.clone());
            }
            let mut unseen: Vec<HlsSegment> = parsed
                .parts
                .iter()
                .filter(|p| !seen.contains(&p.canonical_key))
                .cloned()
                .collect();
            if unseen.len() > 8 {
                let drop_before = unseen
                    .iter()
                    .rposition(|p| p.independent)
                    .unwrap_or(unseen.len().saturating_sub(3));
                for skipped in &unseen[..drop_before] {
                    seen.insert(skipped.canonical_key.clone());
                }
                unseen = unseen.split_off(drop_before);
            }
            for item in &unseen {
                seen.insert(item.canonical_key.clone());
            }
            unseen
        }
        PipeMode::Prefetch => {
            for seg in &parsed.segments {
                seen.insert(seg.canonical_key.clone());
            }
            if !parsed.prefetches.is_empty() {
                let mut out = Vec::new();
                for pref in &parsed.prefetches {
                    if seen.insert(pref.canonical_key.clone()) {
                        out.push(pref.clone());
                    }
                }
                out
            } else if let Some(last) = parsed.segments.last() {
                if seen.insert(last.canonical_key.clone()) {
                    vec![last.clone()]
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            }
        }
        PipeMode::StandardTs => {
            let unseen: Vec<&HlsSegment> = parsed
                .segments
                .iter()
                .filter(|s| !seen.contains(&s.canonical_key))
                .collect();
            if unseen.len() > 2 {
                if let Some(&last) = unseen.last() {
                    for s in &unseen[..unseen.len() - 1] {
                        seen.insert(s.canonical_key.clone());
                    }
                    seen.insert(last.canonical_key.clone());
                    return vec![last.clone()];
                }
                Vec::new()
            } else {
                let mut out = Vec::with_capacity(unseen.len());
                for s in unseen {
                    seen.insert(s.canonical_key.clone());
                    out.push(s.clone());
                }
                out
            }
        }
    }
}

fn set_telemetry_error(telemetry: &Arc<Mutex<PipeTelemetryState>>, msg: String) {
    if let Ok(mut guard) = telemetry.lock() {
        if guard.last_error.is_none() {
            guard.last_error = Some(msg);
        }
    }
}

fn parse_http_byte_range(spec: &str, total_len: usize) -> Option<(usize, usize)> {
    if total_len == 0 {
        return None;
    }
    let trimmed = spec.trim();
    let rest = trimmed.strip_prefix("bytes=")?;
    let first_range = rest.split(',').next()?.trim();
    let (start_str, end_str) = first_range.split_once('-')?;
    let start_str = start_str.trim();
    let end_str = end_str.trim();

    if start_str.is_empty() {
        let suffix = end_str.parse::<usize>().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total_len.saturating_sub(suffix);
        return Some((start, total_len - 1));
    }

    let start = start_str.parse::<usize>().ok()?;
    if start >= total_len {
        return None;
    }
    let end = if end_str.is_empty() {
        total_len - 1
    } else {
        end_str.parse::<usize>().ok()?.min(total_len - 1)
    };
    if start <= end {
        Some((start, end))
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_local_http_connection(
    mut stream: TcpStream,
    token: String,
    expected_live_path: String,
    dvr_ring: Option<Arc<Mutex<DvrRingBuffer>>>,
    live_sink: Arc<tokio::sync::Mutex<Option<TcpStream>>>,
    live_connected: Arc<Notify>,
    dvr_mode_detached: Arc<AtomicBool>,
) {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 1024];

    let header_end = loop {
        let read_res =
            tokio::time::timeout(Duration::from_secs(5), stream.read(&mut chunk)).await;
        let n = match read_res {
            Ok(Ok(0)) => return,
            Ok(Ok(n)) => n,
            Ok(Err(_)) | Err(_) => return,
        };
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if buf.len() > 8192 {
            let _ = stream
                .write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n")
                .await;
            return;
        }
    };

    let req_text = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = req_text.lines();
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_target = parts.next().unwrap_or("");
    let target_path = raw_target.split('?').next().unwrap_or("");

    let range_header = lines.find_map(|line| {
        let (k, v) = line.split_once(':')?;
        if k.trim().eq_ignore_ascii_case("range") {
            Some(v.trim().to_string())
        } else {
            None
        }
    });

    let is_head = method.eq_ignore_ascii_case("HEAD");
    let is_get = method.eq_ignore_ascii_case("GET");
    if !is_head && !is_get {
        let _ = stream
            .write_all(b"HTTP/1.1 405 Method Not Allowed\r\nConnection: close\r\n\r\n")
            .await;
        return;
    }

    if target_path == expected_live_path {
        if is_head {
            let head_resp = b"HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nCache-Control: no-store\r\nAccept-Ranges: none\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(head_resp).await;
            return;
        }

        let _ = stream.set_nodelay(true);
        let resp_headers = b"HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nCache-Control: no-store\r\nAccept-Ranges: none\r\nConnection: close\r\n\r\n";
        if stream.write_all(resp_headers).await.is_err() {
            return;
        }
        if !dvr_mode_detached.load(Ordering::SeqCst) {
            let mut guard = live_sink.lock().await;
            *guard = Some(stream);
            drop(guard);
            live_connected.notify_waiters();
        }
        return;
    }

    let dvr_playlist_path = format!("/dvr/{}/playlist.m3u8", token);
    if target_path == dvr_playlist_path {
        let body = dvr_ring
            .as_ref()
            .and_then(|ring| ring.lock().ok().map(|g| g.render_m3u8(&token)))
            .unwrap_or_else(|| {
                "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:2\n#EXT-X-MEDIA-SEQUENCE:0\n"
                    .to_string()
            });
        let headers = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(headers.as_bytes()).await;
        if is_get {
            let _ = stream.write_all(body.as_bytes()).await;
        }
        let _ = stream.shutdown().await;
        return;
    }

    let dvr_seg_prefix = format!("/dvr/{}/seg/", token);
    if let Some(rest) = target_path.strip_prefix(&dvr_seg_prefix) {
        if let Some(seq_str) = rest.strip_suffix(".ts") {
            if let Ok(seq) = seq_str.parse::<u64>() {
                let seg_bytes = dvr_ring
                    .as_ref()
                    .and_then(|ring| ring.lock().ok().and_then(|g| g.get_segment(seq)));
                let Some(bytes) = seg_bytes else {
                    let _ = stream
                        .write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n")
                        .await;
                    return;
                };

                let total_len = bytes.len();
                let _ = stream.set_nodelay(true);

                if let Some(ref rh) = range_header {
                    if let Some((start, end)) = parse_http_byte_range(rh, total_len) {
                        let chunk_len = end - start + 1;
                        let headers = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Type: video/mp2t\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                            start, end, total_len, chunk_len
                        );
                        if stream.write_all(headers.as_bytes()).await.is_ok() && is_get {
                            let _ = stream.write_all(&bytes[start..=end]).await;
                        }
                        let _ = stream.shutdown().await;
                        return;
                    } else {
                        let err_resp = format!(
                            "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nConnection: close\r\n\r\n",
                            total_len
                        );
                        let _ = stream.write_all(err_resp.as_bytes()).await;
                        return;
                    }
                }

                let headers = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                    total_len
                );
                if stream.write_all(headers.as_bytes()).await.is_ok() && is_get {
                    let _ = stream.write_all(&bytes[..]).await;
                }
                let _ = stream.shutdown().await;
                return;
            }
        }
    }

    let _ = stream
        .write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n")
        .await;
}

#[allow(clippy::too_many_arguments)]
async fn run_local_http_server(
    listener: TcpListener,
    token: String,
    expected_live_path: String,
    dvr_ring: Option<Arc<Mutex<DvrRingBuffer>>>,
    live_sink: Arc<tokio::sync::Mutex<Option<TcpStream>>>,
    live_connected: Arc<Notify>,
    dvr_mode_detached: Arc<AtomicBool>,
    cancel: Arc<Notify>,
    cancelled: Arc<AtomicBool>,
) {
    loop {
        if cancelled.load(Ordering::SeqCst) {
            break;
        }
        let accept_res = tokio::select! {
            _ = cancel.notified() => break,
            res = listener.accept() => res,
        };
        let Ok((stream, _addr)) = accept_res else {
            break;
        };
        let tok = token.clone();
        let path = expected_live_path.clone();
        let ring = dvr_ring.clone();
        let sink = Arc::clone(&live_sink);
        let notif = Arc::clone(&live_connected);
        let detached = Arc::clone(&dvr_mode_detached);
        tokio::spawn(async move {
            handle_local_http_connection(stream, tok, path, ring, sink, notif, detached).await;
        });
    }
}

async fn open_segment_response(
    client: reqwest::Client,
    seg: HlsSegment,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let mut req_headers = headers;
    if let Some((offset, len)) = seg.byte_range {
        if len > 0 {
            let end = offset.saturating_add(len).saturating_sub(1);
            if let Ok(val) = HeaderValue::from_str(&format!("bytes={}-{}", offset, end)) {
                req_headers.insert(RANGE, val);
            }
        }
    }

    let resp = tokio::time::timeout(
        SEGMENT_FIRST_BYTE_TIMEOUT,
        client.get(&seg.url).headers(req_headers).send(),
    )
    .await
    .map_err(|_| AppError::General("Segment bağlantı zaman aşımı".to_string()))?
    .map_err(AppError::Network)?;

    let status = resp.status();
    if !status.is_success() {
        return Err(AppError::General(format!(
            "Segment HTTP {} hatası",
            status.as_u16()
        )));
    }

    Ok(resp)
}

async fn open_segment_with_retry(
    client: &reqwest::Client,
    seg: &HlsSegment,
    headers: &HeaderMap,
    preopened: Option<(HlsSegment, tokio::task::JoinHandle<Result<Response, AppError>>)>,
    cancel: &Arc<Notify>,
) -> Result<(Response, Option<(HlsSegment, tokio::task::JoinHandle<Result<Response, AppError>>)>), AppError>
{
    let mut carried_next = None;
    let first_attempt = match preopened {
        Some((pre_seg, handle)) if pre_seg.canonical_key == seg.canonical_key => {
            tokio::select! {
                _ = cancel.notified() => return Err(AppError::General("Pipe durduruldu".to_string())),
                res = handle => match res {
                    Ok(inner) => inner,
                    Err(e) => Err(AppError::General(format!("Pre-open görev hatası: {}", e))),
                }
            }
        }
        other => {
            carried_next = other;
            tokio::select! {
                _ = cancel.notified() => return Err(AppError::General("Pipe durduruldu".to_string())),
                res = open_segment_response(client.clone(), seg.clone(), headers.clone()) => res,
            }
        }
    };

    if let Ok(resp) = first_attempt {
        return Ok((resp, carried_next));
    }

    // Retry transient segment unavailability (e.g., aggressive PREFETCH just before edge warm)
    let retry_delays_ms = [80u64, 150, 250, 400, 600, 800, 1000];
    for (retry_idx, &delay_ms) in retry_delays_ms.iter().enumerate() {
        tokio::select! {
            _ = cancel.notified() => return Err(AppError::General("Pipe durduruldu".to_string())),
            _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
        }
        let res = tokio::select! {
            _ = cancel.notified() => return Err(AppError::General("Pipe durduruldu".to_string())),
            res = open_segment_response(client.clone(), seg.clone(), headers.clone()) => res,
        };
        if let Ok(resp) = res {
            return Ok((resp, carried_next));
        }
        if retry_idx + 1 == retry_delays_ms.len() {
            return res.map(|r| (r, carried_next));
        }
    }

    Err(AppError::General("Segment açılamadı".to_string()))
}

#[allow(clippy::too_many_arguments)]
async fn run_segment_pump(
    client: reqwest::Client,
    headers: HeaderMap,
    mut seg_rx: mpsc::Receiver<HlsSegment>,
    live_sink: Arc<tokio::sync::Mutex<Option<TcpStream>>>,
    live_connected: Arc<Notify>,
    dvr_ring: Option<Arc<Mutex<DvrRingBuffer>>>,
    dvr_mode_detached: Arc<AtomicBool>,
    cancel: Arc<Notify>,
    cancelled: Arc<AtomicBool>,
    telemetry: Arc<Mutex<PipeTelemetryState>>,
) {
    let wait_deadline = Instant::now() + LOCAL_ACCEPT_TIMEOUT;
    loop {
        if cancelled.load(Ordering::SeqCst) {
            return;
        }
        if live_sink.lock().await.is_some() || dvr_mode_detached.load(Ordering::SeqCst) {
            break;
        }
        let remaining = wait_deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            set_telemetry_error(
                &telemetry,
                "mpv yerel akış soketine zamanında bağlanmadı".to_string(),
            );
            return;
        }
        tokio::select! {
            _ = cancel.notified() => return,
            _ = tokio::time::sleep(remaining.min(Duration::from_millis(250))) => {}
            _ = live_connected.notified() => {}
        }
    }

    let mut preopened: Option<(HlsSegment, tokio::task::JoinHandle<Result<Response, AppError>>)> =
        None;
    let mut ts_rem = [0u8; TS_PACKET_SIZE];
    let mut ts_rem_len: usize;
    let record_dvr = dvr_ring.is_some();

    loop {
        if cancelled.load(Ordering::SeqCst) {
            break;
        }

        let next_seg = if let Some((seg, handle)) = preopened.take() {
            preopened = Some((seg.clone(), handle));
            seg
        } else {
            tokio::select! {
                _ = cancel.notified() => break,
                maybe_seg = seg_rx.recv() => match maybe_seg {
                    Some(seg) => seg,
                    None => break,
                }
            }
        };

        let seg_started = Instant::now();
        let (resp, carried) = match open_segment_with_retry(
            &client,
            &next_seg,
            &headers,
            preopened.take(),
            &cancel,
        )
        .await
        {
            Ok(pair) => pair,
            Err(err) => {
                log::warn!("[hls-pipe] segment atlandı ({}): {}", next_seg.kind_label(), err);
                continue;
            }
        };
        preopened = carried;

        let mut byte_stream = resp.bytes_stream();
        let mut clean_eof = false;
        let mut scratch = Vec::with_capacity(64 * 1024);
        let mut seg_buf = if record_dvr {
            Vec::with_capacity(512 * 1024)
        } else {
            Vec::new()
        };
        ts_rem_len = 0;
        let mut first_chunk = true;
        let mut first_pcr: Option<f64> = None;
        let mut last_pcr: Option<f64> = None;

        loop {
            if cancelled.load(Ordering::SeqCst) {
                break;
            }

            let next_chunk = tokio::select! {
                _ = cancel.notified() => break,
                res = tokio::time::timeout(SEGMENT_CHUNK_TIMEOUT, byte_stream.next()) => res,
            };

            let raw_chunk = match next_chunk {
                Ok(Some(Ok(bytes))) => bytes,
                Ok(Some(Err(err))) => {
                    log::warn!("[hls-pipe] segment akışı kesildi: {}", err);
                    break;
                }
                Ok(None) => {
                    clean_eof = true;
                    break;
                }
                Err(_) => {
                    log::warn!("[hls-pipe] segment veri okuma zaman aşımı");
                    break;
                }
            };

            let chunk = if first_chunk {
                first_chunk = false;
                let sync_off = find_ts_sync_offset(&raw_chunk);
                &raw_chunk[sync_off..]
            } else {
                &raw_chunk[..]
            };

            if chunk.is_empty() {
                continue;
            }

            scratch.clear();
            if ts_rem_len > 0 {
                scratch.extend_from_slice(&ts_rem[..ts_rem_len]);
                ts_rem_len = 0;
            }
            scratch.extend_from_slice(chunk);

            let aligned_len = (scratch.len() / TS_PACKET_SIZE) * TS_PACKET_SIZE;
            let leftover = scratch.len() - aligned_len;
            if leftover > 0 {
                ts_rem[..leftover].copy_from_slice(&scratch[aligned_len..]);
                ts_rem_len = leftover;
            }

            if aligned_len > 0 {
                let aligned = &scratch[..aligned_len];
                for pkt in aligned.chunks_exact(TS_PACKET_SIZE) {
                    if let Some(pcr) = extract_ts_pcr_secs(pkt) {
                        if first_pcr.is_none() {
                            first_pcr = Some(pcr);
                        }
                        last_pcr = Some(pcr);
                    }
                }
                if record_dvr {
                    seg_buf.extend_from_slice(aligned);
                }

                if !dvr_mode_detached.load(Ordering::SeqCst) {
                    let write_outcome: Option<bool> = {
                        let mut sink_guard = live_sink.lock().await;
                        if let Some(socket) = sink_guard.as_mut() {
                            match tokio::select! {
                                _ = cancel.notified() => None,
                                res = socket.write_all(aligned) => Some(res),
                            } {
                                Some(Ok(())) => Some(true),
                                Some(Err(_)) => {
                                    *sink_guard = None;
                                    Some(false)
                                }
                                None => None,
                            }
                        } else {
                            Some(true)
                        }
                    };

                    match write_outcome {
                        Some(true) => {
                            if let Ok(mut guard) = telemetry.lock() {
                                guard.record_bytes(aligned_len);
                            }
                        }
                        Some(false) => {
                            if !dvr_mode_detached.load(Ordering::SeqCst) {
                                // Local player closed socket cleanly on stop/channel switch
                                cancelled.store(true, Ordering::SeqCst);
                                cancel.notify_waiters();
                                if let Some((_, h)) = preopened.take() {
                                    h.abort();
                                }
                                return;
                            }
                        }
                        None => return,
                    }
                }
            }

            // Pipeline next queued segment HTTP GET only after first real data chunk arrives
            if preopened.is_none() {
                if let Ok(upcoming) = seg_rx.try_recv() {
                    let c = client.clone();
                    let h = headers.clone();
                    let s = upcoming.clone();
                    let handle = tokio::spawn(async move { open_segment_response(c, s, h).await });
                    preopened = Some((upcoming, handle));
                }
            }
        }

        if clean_eof {
            let measured_dur =
                compute_pcr_duration(first_pcr, last_pcr, next_seg.duration_secs);
            if let Ok(mut guard) = telemetry.lock() {
                guard.record_segment_eof(measured_dur, seg_started.elapsed());
            }
            if let Some(ref ring) = dvr_ring {
                if !seg_buf.is_empty() {
                    if let Ok(mut g) = ring.lock() {
                        g.push_with_pcr(seg_buf, measured_dur, first_pcr, last_pcr);
                    }
                }
            }
        }
    }

    if let Some((_, h)) = preopened.take() {
        h.abort();
    }
    let mut guard = live_sink.lock().await;
    if let Some(mut socket) = guard.take() {
        let _ = socket.shutdown().await;
    }
}

impl HlsSegment {
    fn kind_label(&self) -> &'static str {
        match self.kind {
            SegmentKind::Regular => "regular",
            SegmentKind::Part => "part",
            SegmentKind::Prefetch => "prefetch",
        }
    }
}
