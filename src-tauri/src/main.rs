// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    ld_kickwatch_lib::run();
}

#[cfg(test)]
mod tests {
    use ld_kickwatch_lib::commands::channel::clean_channel_name;
    use ld_kickwatch_lib::models::config::AppConfig;
    use ld_kickwatch_lib::models::kick_api::KickChannelResponse;
    use ld_kickwatch_lib::models::{ChannelCard, ChatMessage};
    use ld_kickwatch_lib::services::hls_pipe::{
        canonical_segment_key, collect_new_segments, extract_ts_pcr_secs,
        measure_ts_duration_secs, parse_media_playlist, select_initial_segments, DvrRingBuffer,
        PipeMode, SeenTracker,
    };
    use ld_kickwatch_lib::services::kick_api::{
        filter_small_tr_livestreams, normalize_kick_utc_timestamp, parse_followed_page,
        parse_hls_playlist_duration_secs, parse_hls_variants, parse_live_dvr_video_source,
        parse_top_tr_livestreams, validate_stream_url as validate_media_url, KickApiService,
    };
    use ld_kickwatch_lib::services::mpv_player::{run_live_smoke_test, sanitize_http_headers};
    use ld_kickwatch_lib::services::player::{
        sanitize_extra_args, validate_channel_name, validate_stream_url,
    };
    use ld_kickwatch_lib::services::chat::badges_from_sender;
    use ld_kickwatch_lib::services::kick_auth::{format_emotes, normalize_session_token};
    use ld_kickwatch_lib::services::sound::SoundService;

    #[test]
    fn test_sound_wav_riff() {
        let wav = SoundService::generate_chime_wav(587.33, 880.0, 260);
        assert!(wav.len() > 44);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(&wav[36..40], b"data");
    }

    #[test]
    fn test_app_config() {
        let cfg = AppConfig::default();
        assert!(!cfg.favorites.is_empty());
        assert!(cfg.auto_update_on_startup);
        assert_eq!(cfg.refresh_interval_seconds, 60);
    }

    #[test]
    fn test_channel_name_validation() {
        assert!(validate_channel_name("valid_streamer-123").is_ok());
        assert!(validate_channel_name("").is_err());
        assert!(validate_channel_name("streamer;calc.exe").is_err());
        assert!(validate_channel_name("streamer&evil").is_err());
        assert!(validate_channel_name("streamer/test").is_err());
        assert!(validate_channel_name("streamer\"injection").is_err());
    }

    #[test]
    fn test_stream_url_validation() {
        assert!(validate_stream_url("https://stream.kick.com/live/master.m3u8").is_ok());
        assert!(validate_stream_url("http://stream.kick.com/live/master.m3u8").is_ok());
        assert!(validate_stream_url("--input-slave=calc").is_err());
        assert!(validate_stream_url("file:///etc/passwd").is_err());
        assert!(validate_stream_url("https://example.com/stream\nevil").is_err());
    }

    #[test]
    fn test_sanitize_extra_args() {
        let raw = "--network-caching=1000 --exec=cmd.exe --hwdec=auto --input-ipc-server=\\\\.\\pipe\\x --log-file=out.txt --stream-record=rec.ts -o=out.mp4 --sout=#std ;rmdir /s /q";
        let sanitized = sanitize_extra_args(raw);
        assert!(sanitized.contains(&"--network-caching=1000".to_string()));
        assert!(sanitized.contains(&"--hwdec=auto".to_string()));
        assert!(!sanitized.iter().any(|a| a.contains("--exec")));
        assert!(!sanitized.iter().any(|a| a.contains("cmd.exe")));
        assert!(!sanitized.iter().any(|a| a.contains("--input-ipc-server")));
        assert!(!sanitized.iter().any(|a| a.contains("--log-file")));
        assert!(!sanitized.iter().any(|a| a.contains("--stream-record")));
        assert!(!sanitized.iter().any(|a| a.contains("-o=")));
        assert!(!sanitized.iter().any(|a| a.contains("--sout")));
        assert!(!sanitized.iter().any(|a| a.contains(";")));
    }

    #[test]
    fn test_clean_channel_name() {
        assert_eq!(clean_channel_name("@StreamerName"), "streamername");
        assert_eq!(clean_channel_name("https://kick.com/Streamer/"), "streamer");
        assert_eq!(clean_channel_name("  kick.com/streamer  "), "streamer");
    }

    #[test]
    fn test_media_bridge_rejects_local_targets() {
        assert!(validate_media_url("file:///C:/Windows/win.ini").is_err());
        assert!(validate_media_url("http://localhost:8080/live.m3u8").is_err());
        assert!(validate_media_url("http://127.0.0.1/live.m3u8").is_err());
        assert!(validate_media_url("http://192.168.1.20/live.m3u8").is_err());
        assert!(validate_media_url("http://169.254.169.254/latest/meta-data").is_err());
        assert!(validate_media_url("https://[::1]/live.m3u8").is_err());
        assert!(validate_media_url("not a url").is_err());
        assert!(validate_media_url("https://kick.com/api/v2/channels/x").is_ok());
    }

    /// Live network check: pulls a real Kick manifest and variant playlist
    /// through the Rust bridge (the path that bypasses the CDN's CORS rules).
    /// Run manually with: cargo test -- --ignored
    #[tokio::test]
    #[ignore = "requires network access to kick.com"]
    async fn test_media_bridge_fetches_live_stream() {
        let service = KickApiService::new().expect("KickApiService");
        let feed = std::process::Command::new("curl")
            .args([
                "-sS",
                "--max-time",
                "15",
                "-H",
                "Accept: application/json",
                "https://kick.com/stream/livestreams/en?page=1&limit=3",
            ])
            .output()
            .expect("curl feed");
        let feed = String::from_utf8(feed.stdout).expect("utf8 feed");
        let feed_json: serde_json::Value = serde_json::from_str(&feed).expect("feed json");
        let slug = feed_json["data"][0]["channel"]["slug"]
            .as_str()
            .expect("live channel slug")
            .to_string();

        let channel = service.get_channel(&slug).await.expect("channel info");
        let playback_url = channel.playback_url.expect("playback url");

        let manifest = service
            .fetch_stream_bytes(&playback_url, None, None)
            .await
            .expect("manifest bytes");
        let manifest_text = String::from_utf8_lossy(&manifest);
        assert!(
            manifest_text.starts_with("#EXTM3U"),
            "unexpected manifest: {manifest_text}"
        );

        let variant_line = manifest_text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty() && !line.starts_with('#'))
            .expect("variant playlist entry")
            .to_string();
        let variant_url = reqwest::Url::parse(&playback_url)
            .expect("base url")
            .join(&variant_line)
            .expect("variant url");

        let variant = service
            .fetch_stream_bytes(variant_url.as_str(), None, None)
            .await
            .expect("variant bytes");
        assert!(
            String::from_utf8_lossy(&variant).contains("#EXTINF"),
            "variant playlist has no segments"
        );
    }

    #[test]
    fn test_session_token_decoding() {
        // Kick stores the bearer token URL-encoded; pipes must be restored.
        assert_eq!(
            normalize_session_token("%7Cabc%7Cdef%2Bghi%3D"),
            "|abc|def+ghi="
        );
        assert_eq!(normalize_session_token("Bearer 12345%7Ctoken"), "12345|token");
        assert_eq!(normalize_session_token("  12345|token  "), "12345|token");
    }

    #[test]
    fn test_emote_wire_format() {
        let emotes = vec![
            ("KEKW".to_string(), "KEKW".to_string()),
            ("catJAM".to_string(), "catJAM".to_string()),
        ];
        assert_eq!(
            format_emotes("hi :kekw: there", &emotes),
            "hi [emote:KEKW:KEKW] there"
        );
        assert_eq!(format_emotes("plain", &emotes), "plain");
        assert_eq!(format_emotes(":unknown:", &emotes), ":unknown:");
    }

    #[test]
    fn test_chat_badges_parsing() {
        let payload: serde_json::Value = serde_json::from_str(
            r#"{"identity":{"badges":[{"type":"moderator","text":"Moderator","active":true},{"type":"subscriber","text":"Subscriber","count":6,"active":true}]}}"#,
        )
        .expect("payload");
        let badges = badges_from_sender(Some(&payload));
        assert_eq!(badges.len(), 2);
        assert_eq!(badges[0].badge_type, "moderator");
        assert_eq!(badges[1].count, Some(6));

        let legacy: serde_json::Value =
            serde_json::from_str(r#"{"badges":[{"type":"vip","text":"VIP"}]}"#).expect("legacy");
        assert_eq!(badges_from_sender(Some(&legacy)).len(), 1);
        assert!(badges_from_sender(None).is_empty());
    }

    #[test]
    fn test_parse_hls_variants_sorting_and_urls() {
        let master = "https://cdn.example.com/hls/v1/master.m3u8?token=abc";
        let playlist = r#"#EXTM3U
#EXT-X-STREAM-INF:BANDWIDTH=1200000,RESOLUTION=852x480,FRAME-RATE=30.000
480p30/playlist.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=6500000,RESOLUTION=1920x1080,FRAME-RATE=60.000
https://edge.example.com/1080p60/index.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=3500000,RESOLUTION=1280x720,FRAME-RATE=60.000
720p60/index.m3u8
"#;
        let variants = parse_hls_variants(master, playlist);
        assert_eq!(variants.len(), 3);
        assert_eq!(variants[0].label, "1080p60");
        assert_eq!(variants[0].url, "https://edge.example.com/1080p60/index.m3u8");
        assert_eq!(variants[1].label, "720p60");
        assert_eq!(
            variants[1].url,
            "https://cdn.example.com/hls/v1/720p60/index.m3u8"
        );
        assert_eq!(variants[2].label, "480p");
    }

    #[test]
    fn test_sanitize_http_headers() {
        let mut headers = std::collections::HashMap::new();
        headers.insert("X-Custom".to_string(), "val1,val2".to_string());
        let (ua, fields) = sanitize_http_headers(Some(&headers)).expect("valid headers");
        assert!(ua.is_none());
        assert!(fields.contains("Referer: https://kick.com/"));
        assert!(fields.contains("Origin: https://kick.com"));
        assert!(fields.contains("X-Custom: val1 val2"));

        let mut evil = std::collections::HashMap::new();
        evil.insert("X-Test".to_string(), "bad\r\nInjected: 1".to_string());
        assert!(sanitize_http_headers(Some(&evil)).is_err());
    }

    #[tokio::test]
    #[ignore = "requires network and libmpv-2.dll"]
    async fn test_live_libmpv_kick_stream() {
        let service = KickApiService::new().expect("KickApiService");
        let mut chosen_slug = String::new();
        let mut playback_url = String::new();

        if let Ok(ch) = service.get_channel("wtcn").await {
            if ch.livestream.is_some() {
                if let Some(url) = ch.playback_url {
                    chosen_slug = "wtcn".to_string();
                    playback_url = url;
                }
            }
        }

        if playback_url.is_empty() {
            let feed = std::process::Command::new("curl")
                .args([
                    "-sS",
                    "--max-time",
                    "15",
                    "-H",
                    "Accept: application/json",
                    "https://kick.com/stream/livestreams/en?page=1&limit=3",
                ])
                .output()
                .expect("curl feed");
            let feed_str = String::from_utf8(feed.stdout).expect("utf8 feed");
            let feed_json: serde_json::Value = serde_json::from_str(&feed_str).expect("feed json");
            let slug = feed_json["data"][0]["channel"]["slug"]
                .as_str()
                .expect("live channel slug")
                .to_string();
            let ch = service.get_channel(&slug).await.expect("channel info");
            chosen_slug = slug;
            playback_url = ch.playback_url.expect("playback_url");
        }

        let variants = service
            .get_hls_variants(&playback_url)
            .await
            .expect("get_hls_variants");
        println!(
            "[LIVE TEST] Kanal={} | Varyant sayısı={} | İlk={:?}",
            chosen_slug,
            variants.len(),
            variants.first().map(|v| (&v.label, &v.url))
        );

        let target_url = variants
            .iter()
            .find(|v| v.height == 1080)
            .or_else(|| variants.first())
            .map(|v| v.url.clone())
            .unwrap_or(playback_url);

        let report = run_live_smoke_test(&target_url, 12).expect("run_live_smoke_test");
        println!("[LIVE TEST] MpvSmokeReport: {:#?}", report);

        assert!(report.is_playing, "mpv playback never started");
        assert!(report.height > 0, "video height remained 0");
        assert!(!report.video_codec.is_empty(), "video_codec empty");
        assert!(!report.audio_codec.is_empty(), "audio_codec empty");
        assert!(report.segments_streamed >= 1, "no piped segments streamed");
        assert!(report.bytes_streamed > 0, "no piped bytes streamed");
        assert!(
            report.estimated_latency_sec <= 2.2,
            "live latency regressed: {:.2}s",
            report.estimated_latency_sec
        );
        assert!(
            !report
                .warnings
                .iter()
                .any(|w| w.contains("Audio device underrun")),
            "unexpected audio underrun warning: {:?}",
            report.warnings
        );
        assert!(
            report.dvr_total_secs >= 3.5,
            "RAM DVR did not record live segments: {:.2}s",
            report.dvr_total_secs
        );
        assert!(report.hot_swap_ok, "live hot-swap update_playlist_url failed");
        assert!(report.ram_dvr_ok, "RAM DVR transition failed");
        assert!(report.ram_dvr_seek_ok, "RAM DVR seek failed");
        assert!(report.return_live_ok, "return to live from RAM DVR failed");
        assert!(report.error.is_none(), "mpv error: {:?}", report.error);
    }

    #[test]
    fn test_hls_pipe_canonical_key_strips_kick_dna() {
        let a = "https://fa723fc1b171.cloudfront.hls.live-video.net/v1/segment/ABC123.ts?dna=TokenOne111";
        let b = "https://fa723fc1b171.cloudfront.hls.live-video.net/v1/segment/ABC123.ts?dna=TokenTwo222";
        assert_eq!(canonical_segment_key(a, None), canonical_segment_key(b, None));
        assert_eq!(
            canonical_segment_key(a, None),
            "https://fa723fc1b171.cloudfront.hls.live-video.net/v1/segment/ABC123.ts"
        );

        let c = "https://cdn.example.com/seg.ts?token=keepme&dna=dropme";
        let d = "https://cdn.example.com/seg.ts?token=keepme&dna=other";
        assert_eq!(canonical_segment_key(c, None), canonical_segment_key(d, None));
        assert_eq!(
            canonical_segment_key(c, Some((100, 500))),
            "https://cdn.example.com/seg.ts?token=keepme@100+500"
        );
    }

    #[test]
    fn test_hls_pipe_kick_prefetch_manifest_and_dedup() {
        let url = "https://fa723fc1b171.euc12.playlist.live-video.net/v1/playlist/var.m3u8";
        let m3u8 = r#"#EXTM3U
#EXT-X-VERSION:3
#EXT-X-TARGETDURATION:6
#EXT-X-MEDIA-SEQUENCE:26248
#EXT-X-DATERANGE:ID="playlist-creation-1795109300",CLASS="timestamp",START-DATE="2026-11-19T17:28:06.000Z",END-ON-NEXT=YES,X-SERVER-TIME="1795109286.00"
#EXT-X-PROGRAM-DATE-TIME:2026-11-19T17:27:58.000Z
#EXTINF:2.000,live
https://cdn.example.net/v1/segment/SEG_OLD.ts?dna=dna1
#EXT-X-PROGRAM-DATE-TIME:2026-11-19T17:28:00.000Z
#EXTINF:2.000,live
https://cdn.example.net/v1/segment/SEG_LAST.ts?dna=dna1
#EXT-X-PREFETCH:https://cdn.example.net/v1/segment/PREF_0.ts?dna=dna1
#EXT-X-PREFETCH:https://cdn.example.net/v1/segment/PREF_1.ts?dna=dna1
"#;
        let parsed = parse_media_playlist(url, m3u8);
        assert!(!parsed.is_master);
        assert!(!parsed.has_encryption);
        assert!(!parsed.has_init_map);
        assert_eq!(parsed.segments.len(), 2);
        assert_eq!(parsed.prefetches.len(), 2);
        assert_eq!(parsed.prefetches[0].duration_secs, 2.0);
        assert_eq!(
            parsed.prefetches[0].canonical_key,
            "https://cdn.example.net/v1/segment/PREF_0.ts"
        );

        let mut seen = SeenTracker::new(64);
        let (mode, initial, _hint) =
            select_initial_segments(&parsed, &mut seen).expect("prefetch selection");
        assert_eq!(mode, PipeMode::Prefetch);
        assert_eq!(initial.len(), 2);
        assert_eq!(
            initial[0].canonical_key,
            "https://cdn.example.net/v1/segment/PREF_0.ts"
        );
        assert_eq!(
            initial[1].canonical_key,
            "https://cdn.example.net/v1/segment/PREF_1.ts"
        );

        let next_m3u8 = r#"#EXTM3U
#EXT-X-TARGETDURATION:6
#EXT-X-MEDIA-SEQUENCE:26249
#EXTINF:2.000,live
https://cdn.example.net/v1/segment/SEG_LAST.ts?dna=dna2
#EXTINF:2.000,live
https://cdn.example.net/v1/segment/PREF_0.ts?dna=dna2
#EXT-X-PREFETCH:https://cdn.example.net/v1/segment/PREF_1.ts?dna=dna2
#EXT-X-PREFETCH:https://cdn.example.net/v1/segment/PREF_2.ts?dna=dna2
"#;
        let next_parsed = parse_media_playlist(url, next_m3u8);
        let queued = collect_new_segments(mode, &next_parsed, &mut seen);
        assert_eq!(queued.len(), 1);
        assert_eq!(
            queued[0].canonical_key,
            "https://cdn.example.net/v1/segment/PREF_2.ts"
        );
    }

    #[test]
    fn test_hls_pipe_llhls_parts_relative_uri_and_byterange() {
        let url = "https://stream.example.com/live/high/playlist.m3u8";
        let m3u8 = r#"#EXTM3U
#EXT-X-TARGETDURATION:2
#EXTINF:2.000,
seg100.ts
#EXT-X-PART:DURATION=0.33333,URI="part101_0.ts",BYTERANGE="18800@0"
#EXT-X-PART:DURATION=0.33333,URI="part101_1.ts",INDEPENDENT=YES,BYTERANGE="22560"
#EXT-X-PART:DURATION=0.33333,URI="part101_2.ts",BYTERANGE="19740"
"#;
        let parsed = parse_media_playlist(url, m3u8);
        assert!(!parsed.has_init_map);
        assert_eq!(parsed.parts.len(), 3);
        assert!(!parsed.parts[0].independent);
        assert!(parsed.parts[1].independent);
        assert_eq!(
            parsed.parts[1].url,
            "https://stream.example.com/live/high/part101_1.ts"
        );
        assert_eq!(parsed.parts[0].byte_range, Some((0, 18800)));
        assert_eq!(parsed.parts[1].byte_range, Some((18800, 22560)));
        assert_eq!(parsed.parts[2].byte_range, Some((41360, 19740)));

        let mut seen = SeenTracker::new(64);
        let (mode, initial, _hint) =
            select_initial_segments(&parsed, &mut seen).expect("llhls selection");
        assert_eq!(mode, PipeMode::LlHlsPart);
        assert_eq!(initial.len(), 2);
        assert_eq!(
            initial[0].url,
            "https://stream.example.com/live/high/part101_1.ts"
        );
    }

    #[test]
    fn test_hls_pipe_detects_encrypted_and_fmp4_for_fallback() {
        let url = "https://cdn.example.com/live/playlist.m3u8";
        let encrypted = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"\n#EXTINF:2.0\nseg1.ts\n";
        let p_enc = parse_media_playlist(url, encrypted);
        assert!(p_enc.has_encryption);

        let fmp4 = "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:2.0\nseg1.m4s\n";
        let p_fmp4 = parse_media_playlist(url, fmp4);
        assert!(p_fmp4.has_init_map);

        let clear = "#EXTM3U\n#EXT-X-KEY:METHOD=NONE\n#EXTINF:2.0\nseg1.ts\n";
        let p_clear = parse_media_playlist(url, clear);
        assert!(!p_clear.has_encryption);
        assert!(!p_clear.has_init_map);
    }

    #[test]
    fn test_parse_followed_page_live_and_offline() {
        let payload = r#"{
            "nextCursor": 10,
            "channels": [
                {
                    "channel_id": 24783370,
                    "is_live": true,
                    "profile_picture": "https://files.kick.com/images/user/1/pic.webp",
                    "channel_slug": "Hype",
                    "viewer_count": 14327,
                    "category_name": "GTA",
                    "session_title": "Live Stream!"
                },
                {
                    "channel_slug": "@OfflineUser",
                    "is_live": false,
                    "viewer_count": 0,
                    "category_name": "",
                    "session_title": ""
                }
            ]
        }"#;

        let (entries, next_cursor) = parse_followed_page(payload).expect("valid followed page");
        assert_eq!(next_cursor, Some(10));
        assert_eq!(entries.len(), 2);

        assert_eq!(entries[0].channel_slug, "hype");
        assert!(entries[0].is_live);
        assert_eq!(entries[0].viewers, 14327);
        assert_eq!(entries[0].category, "GTA");
        assert_eq!(entries[0].title, "Live Stream!");
        assert_eq!(
            entries[0].avatar_url,
            "https://files.kick.com/images/user/1/pic.webp"
        );

        assert_eq!(entries[1].channel_slug, "offlineuser");
        assert!(!entries[1].is_live);
        assert_eq!(entries[1].viewers, 0);
    }

    #[test]
    fn test_channel_cache_roundtrip() {
        let cards = vec![
            ChannelCard {
                channel_name: "hype".to_string(),
                is_live: true,
                title: "Gaming".to_string(),
                category: "FPS".to_string(),
                viewers: 5000,
                verified: true,
                avatar_url: "https://files.kick.com/a.webp".to_string(),
                group_name: Some("Favs".to_string()),
                is_playing: false,
                chatroom_id: Some(99),
                playback_url: Some("https://cdn.example/master.m3u8".to_string()),
                thumbnail_url: Some("https://images.kick.com/thumb.webp".to_string()),
                started_at: Some("2026-11-20T12:00:00+00:00".to_string()),
            },
            ChannelCard::new_offline("someone".to_string(), None),
        ];

        let json = serde_json::to_string(&cards).expect("serialize channel cache");
        let parsed: Vec<ChannelCard> =
            serde_json::from_str(&json).expect("deserialize channel cache");
        assert_eq!(parsed, cards);
    }

    #[test]
    fn test_chat_message_includes_source_identity() {
        let msg = ChatMessage {
            id: "msg-1".to_string(),
            username: "tester".to_string(),
            color_hex: "#60E0B1".to_string(),
            message: "selam".to_string(),
            raw_message: "selam".to_string(),
            timestamp: "22:55".to_string(),
            badges: Vec::new(),
            user_id: Some(77),
            chatroom_id: 123456,
            channel_slug: "hype".to_string(),
        };

        let json = serde_json::to_string(&msg).expect("serialize chat message");
        let decoded: ChatMessage = serde_json::from_str(&json).expect("deserialize chat message");
        assert_eq!(decoded.chatroom_id, 123456);
        assert_eq!(decoded.channel_slug, "hype");
        assert_eq!(decoded.id, "msg-1");
    }

    #[tokio::test]
    async fn test_kick_api_channel_cache_hits_without_network() {
        let api = KickApiService::new().expect("KickApiService");
        assert!(api.get_cached_channel("hype").is_none());

        let sample = KickChannelResponse {
            id: Some(42),
            slug: Some("hype".to_string()),
            verified: true,
            playback_url: Some("https://cdn.example/master.m3u8".to_string()),
            user: None,
            livestream: None,
            chatroom: None,
        };
        api.store_cached_channel("hype", &sample);

        let cached = api
            .get_channel(" @Hype ")
            .await
            .expect("get_channel should serve fresh in-memory cache without network");
        assert_eq!(cached.id, Some(42));
        assert_eq!(cached.slug.as_deref(), Some("hype"));
    }

    #[test]
    fn test_parse_top_tr_livestreams_filters_turkish_and_extracts_fields() {
        let payload = r#"{
            "data": [
                {
                    "session_title": "GTA RP Gecesi",
                    "is_live": true,
                    "language": "Turkish",
                    "viewer_count": 48500,
                    "thumbnail": { "src": "https://images.kick.com/tr1.webp" },
                    "categories": [{ "name": "Grand Theft Auto V" }],
                    "channel": {
                        "slug": "Rraenee",
                        "playback_url": "https://cdn.example/rraenee.m3u8",
                        "user": { "profilepic": "https://files.kick.com/rraenee.webp" }
                    }
                },
                {
                    "session_title": "English Only",
                    "is_live": true,
                    "language": "English",
                    "viewer_count": 90000,
                    "channel": {
                        "slug": "englishstreamer",
                        "user": { "profilepic": "" }
                    }
                }
            ]
        }"#;

        let parsed = parse_top_tr_livestreams(payload, true);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].channel_name, "rraenee");
        assert_eq!(parsed[0].viewers, 48500);
        assert_eq!(parsed[0].category, "Grand Theft Auto V");
        assert_eq!(parsed[0].title, "GTA RP Gecesi");
        assert_eq!(
            parsed[0].thumbnail_url.as_deref(),
            Some("https://images.kick.com/tr1.webp")
        );
        assert_eq!(
            parsed[0].playback_url.as_deref(),
            Some("https://cdn.example/rraenee.m3u8")
        );
    }

    #[test]
    fn test_filter_small_tr_livestreams_keeps_5_to_30_unique_random_15() {
        let mk = |name: &str, viewers: i64, live: bool| ChannelCard {
            channel_name: name.to_string(),
            is_live: live,
            title: String::new(),
            category: String::new(),
            viewers,
            verified: false,
            avatar_url: String::new(),
            group_name: None,
            is_playing: false,
            chatroom_id: None,
            playback_url: None,
            thumbnail_url: None,
            started_at: None,
        };

        let mut input = vec![
            mk("too_low", 4, true),
            mk("too_high", 31, true),
            mk("offline_chan", 12, false),
            mk("dup_chan", 17, true),
            mk("dup_chan", 17, true),
        ];
        for i in 0..20 {
            input.push(mk(&format!("small_{}", i), 5 + (i % 26), true));
        }

        let picked = filter_small_tr_livestreams(input.clone(), 5, 30, 15, 12345);
        assert_eq!(picked.len(), 15);
        assert!(picked.iter().all(|c| c.is_live && (5..=30).contains(&c.viewers)));

        let picked_other = filter_small_tr_livestreams(input, 5, 30, 15, 987654321);
        assert_eq!(picked_other.len(), 15);
        let names_a: Vec<&str> = picked.iter().map(|c| c.channel_name.as_str()).collect();
        let names_b: Vec<&str> = picked_other.iter().map(|c| c.channel_name.as_str()).collect();
        assert_ne!(names_a, names_b);
    }

    #[test]
    fn test_normalize_kick_utc_timestamp() {
        assert_eq!(
            normalize_kick_utc_timestamp("2026-11-20 12:06:26").as_deref(),
            Some("2026-11-20T12:06:26+00:00")
        );
        assert_eq!(
            normalize_kick_utc_timestamp("2026-11-20T12:06:26.123Z").as_deref(),
            Some("2026-11-20T12:06:26.123+00:00")
        );
        assert_eq!(
            normalize_kick_utc_timestamp("2026-11-20T15:06:26+03:00").as_deref(),
            Some("2026-11-20T12:06:26+00:00")
        );
        assert!(normalize_kick_utc_timestamp("").is_none());
        assert!(normalize_kick_utc_timestamp("not-a-timestamp").is_none());
    }

    #[test]
    fn test_parse_media_playlist_extracts_stream_total_secs() {
        let playlist = "\
#EXTM3U
#EXT-X-VERSION:3
#EXT-X-TARGETDURATION:6
#EXT-X-NET-LIVE-VIDEO-TOTAL-SECS:9564.000
#EXTINF:2.000,live
seg1.ts
";
        let parsed = parse_media_playlist("https://cdn.example/playlist.m3u8", playlist);
        assert_eq!(parsed.stream_total_secs, Some(9564.0));

        let twitch_style = "\
#EXTM3U
#EXT-X-TARGETDURATION:10
#EXT-X-TWITCH-TOTAL-SECS:9606.500
#EXTINF:10.000,
0.ts
";
        let parsed2 = parse_media_playlist("https://stream.kick.com/vod/playlist.m3u8", twitch_style);
        assert_eq!(parsed2.stream_total_secs, Some(9606.5));
    }

    #[test]
    fn test_parse_live_dvr_video_source_picks_active_live_vod() {
        let payload = r#"[
            {
                "id": 100,
                "is_live": false,
                "start_time": "2026-11-19 10:00:00",
                "source": "https://stream.kick.com/old_vod/master.m3u8"
            },
            {
                "id": 101,
                "is_live": true,
                "start_time": "2026-11-20 12:06:26",
                "source": "https://stream.kick.com/live_dvr/master.m3u8"
            }
        ]"#;
        let parsed = parse_live_dvr_video_source(payload);
        assert_eq!(
            parsed,
            Some((
                "https://stream.kick.com/live_dvr/master.m3u8".to_string(),
                Some("2026-11-20T12:06:26+00:00".to_string())
            ))
        );

        let offline_only = r#"[{"id":1,"is_live":false,"source":"https://stream.kick.com/x.m3u8"}]"#;
        assert!(parse_live_dvr_video_source(offline_only).is_none());

        let local_ssrf = r#"[{"id":2,"is_live":true,"source":"http://127.0.0.1/evil.m3u8"}]"#;
        assert!(parse_live_dvr_video_source(local_ssrf).is_none());
    }

    fn make_ts_pcr_packet(pcr_ticks: u64) -> [u8; 188] {
        let mut pkt = [0xffu8; 188];
        pkt[0] = 0x47;
        pkt[1] = 0x41;
        pkt[2] = 0x00;
        pkt[3] = 0x30; // adaptation field + payload
        pkt[4] = 0x07; // adaptation field length
        pkt[5] = 0x10; // PCR flag
        pkt[6] = ((pcr_ticks >> 25) & 0xff) as u8;
        pkt[7] = ((pcr_ticks >> 17) & 0xff) as u8;
        pkt[8] = ((pcr_ticks >> 9) & 0xff) as u8;
        pkt[9] = ((pcr_ticks >> 1) & 0xff) as u8;
        pkt[10] = (((pcr_ticks & 0x01) as u8) << 7) | 0x7e;
        pkt[11] = 0x00;
        pkt
    }

    #[test]
    fn test_extract_ts_pcr_and_duration() {
        let p0 = make_ts_pcr_packet(90_000 * 10);
        assert_eq!(extract_ts_pcr_secs(&p0), Some(10.0));

        let mut seg = Vec::new();
        seg.extend_from_slice(&p0);
        seg.extend_from_slice(&[0u8; 188]); // non-0x47 skipped safely
        seg.extend_from_slice(&make_ts_pcr_packet(90_000 * 13 + 45_000));
        let dur = measure_ts_duration_secs(&seg, 2.0);
        assert!((dur - 3.5).abs() < 1e-4, "expected 3.5s, got {}", dur);

        // 33-bit PCR wraparound across 2^33 - 90000 -> +180000 ticks (3.0s elapsed)
        let near_wrap = (1u64 << 33) - 90_000;
        let wrapped = 180_000;
        let mut wrap_seg = Vec::new();
        wrap_seg.extend_from_slice(&make_ts_pcr_packet(near_wrap));
        wrap_seg.extend_from_slice(&make_ts_pcr_packet(wrapped));
        let wrap_dur = measure_ts_duration_secs(&wrap_seg, 2.0);
        assert!(
            (wrap_dur - 3.0).abs() < 1e-3,
            "expected ~3.0s across PCR wrap, got {}",
            wrap_dur
        );
    }

    #[test]
    fn test_dvr_ring_buffer_eviction_and_playlist() {
        let mut ring = DvrRingBuffer::with_max_bytes(5000);
        ring.push_with_pcr(vec![0x47; 2000], 2.5, Some(1000.0), Some(1002.5));
        ring.push_with_pcr(vec![0x47; 2000], 3.0, Some(1002.5), Some(1005.5));
        ring.push_with_pcr(vec![0x47; 2000], 1.75, Some(1005.5), Some(1007.25)); // pushes over 5000, evicts seq 0

        assert_eq!(ring.len(), 2);
        assert!(ring.get_segment(0).is_none());
        assert_eq!(ring.get_segment(1).map(|b| b.len()), Some(2000));
        assert_eq!(ring.get_segment(2).map(|b| b.len()), Some(2000));
        assert!((ring.total_secs() - 4.75).abs() < 1e-6);
        assert_eq!(ring.pts_bounds(), Some((1002.5, 1007.25)));

        let m3u8 = ring.render_m3u8("tok123");
        assert!(m3u8.starts_with("#EXTM3U"));
        assert!(m3u8.contains("#EXT-X-MEDIA-SEQUENCE:1"));
        assert!(m3u8.contains("#EXTINF:3.000,\n/dvr/tok123/seg/1.ts"));
        assert!(m3u8.contains("#EXTINF:1.750,\n/dvr/tok123/seg/2.ts"));
        assert!(!m3u8.contains("#EXT-X-ENDLIST"));
    }

    #[test]
    fn test_parse_hls_playlist_duration_secs() {
        let with_total = "\
#EXTM3U
#EXT-X-TWITCH-TOTAL-SECS:5939.950
#EXTINF:11.650,
0.ts
";
        assert_eq!(parse_hls_playlist_duration_secs(with_total), Some(5939.95));

        let extinf_only = "\
#EXTM3U
#EXTINF:10.5,
0.ts
#EXTINF:12.25,
1.ts
";
        assert_eq!(parse_hls_playlist_duration_secs(extinf_only), Some(22.75));
    }
}