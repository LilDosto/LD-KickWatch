use crate::error::AppError;
use crate::services::kick_auth::{
    cookie_header, find_cookie, format_emotes, normalize_session_token, percent_decode,
    profile_from_json, KickAuthContext, KickProfile,
};
use crate::state::AppState;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

static EMOTE_IMAGE_CACHE: LazyLock<Mutex<HashMap<String, String>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KickEmote {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub subscribers_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct KickSendResult {
    pub ok: bool,
    pub message: String,
}

fn auth_context(cfg: &crate::models::AppConfig) -> KickAuthContext {
    KickAuthContext {
        token: cfg.kick_token.clone(),
        cookie_header: cfg.kick_cookies.clone(),
        xsrf_token: cfg.kick_xsrf.clone(),
        user_agent: cfg.kick_user_agent.clone(),
    }
}

async fn validate_profile(
    api: &crate::services::KickApiService,
    auth: &KickAuthContext,
) -> Result<KickProfile, AppError> {
    let (status, body) = api
        .authed_json("GET", "https://kick.com/api/v1/user", None, auth)
        .await?;

    if status == 401 || status == 403 {
        return Err(AppError::General(
            "Kick oturumu doğrulanamadı. Lütfen yeniden giriş yapın.".to_string(),
        ));
    }
    if !(200..300).contains(&status) {
        return Err(AppError::General(format!(
            "Kick kullanıcı doğrulaması HTTP {} döndürdü",
            status
        )));
    }

    profile_from_json(&body)
}

async fn persist_profile(
    state: &AppState,
    auth: &KickAuthContext,
    profile: &KickProfile,
) -> Result<(), AppError> {
    let snapshot = {
        let mut cfg = state.config.write().await;
        cfg.kick_token = auth.token.clone();
        cfg.kick_cookies = auth.cookie_header.clone();
        cfg.kick_xsrf = auth.xsrf_token.clone();
        cfg.kick_user_agent = auth.user_agent.clone();
        cfg.kick_user_id = Some(profile.id);
        cfg.kick_username = profile.username.clone();
        cfg.kick_avatar = profile.avatar_url.clone();
        cfg.clone()
    };
    state.config_service.save(&snapshot)
}

#[tauri::command]
pub async fn kick_open_login(app: AppHandle) -> Result<(), AppError> {
    if let Some(existing) = app.get_webview_window("kick-auth") {
        let _ = existing.show();
        let _ = existing.set_focus();
        return Ok(());
    }

    let url = "https://kick.com/login"
        .parse()
        .map_err(|_| AppError::InvalidInput("Kick giriş adresi geçersiz".to_string()))?;

    let window = WebviewWindowBuilder::new(&app, "kick-auth", WebviewUrl::External(url))
        .title("Kick Hesabına Giriş Yap - LD KickWatch")
        .inner_size(480.0, 680.0)
        .center()
        .resizable(true)
        .focused(true)
        .build()
        .map_err(|err| AppError::General(format!("Giriş penceresi açılamadı: {}", err)))?;

    let _ = window.eval("document.title = 'Kick Hesabına Giriş Yap - LD KickWatch';");

    let poll_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        for _ in 0..300u32 {
            let Some(status) = poll_auth_once(&poll_handle).await else {
                // window closed by the user
                return;
            };
            match status {
                PollOutcome::Pending => {}
                PollOutcome::Authenticated(profile) => {
                    if let Some(window) = poll_handle.get_webview_window("kick-auth") {
                        let _ = window.close();
                    }
                    let _ = poll_handle.emit("kick-auth-changed", Some(profile));
                    if let Some(state) = poll_handle.try_state::<AppState>() {
                        let ctx = state.polling.context();
                        tauri::async_runtime::spawn(async move {
                            ctx.invalidate_cooldown().await;
                            let _ = ctx.poll_now().await;
                        });
                    }
                    return;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(1000)).await;
        }
    });

    Ok(())
}

enum PollOutcome {
    Pending,
    Authenticated(KickProfile),
}

async fn poll_auth_once(app: &AppHandle) -> Option<PollOutcome> {
    let window = app.get_webview_window("kick-auth")?;
    let url = "https://kick.com".parse().ok()?;
    let cookies = window.cookies_for_url(url).ok()?;

    let pairs: Vec<(String, String)> = cookies
        .iter()
        .map(|cookie| (cookie.name().to_string(), cookie.value().to_string()))
        .collect();

    let raw_token = find_cookie(&pairs, "session_token")?;
    let token = normalize_session_token(raw_token);
    if token.is_empty() {
        return Some(PollOutcome::Pending);
    }

    let auth = KickAuthContext {
        token,
        cookie_header: cookie_header(&pairs),
        xsrf_token: find_cookie(&pairs, "XSRF-TOKEN")
            .map(percent_decode)
            .unwrap_or_default(),
        user_agent: String::new(),
    };

    let state = app.try_state::<AppState>()?;
    match validate_profile(&state.api, &auth).await {
        Ok(profile) => {
            if persist_profile(&state, &auth, &profile).await.is_err() {
                return Some(PollOutcome::Pending);
            }
            let _ = window.emit("kick-auth-detected", &profile);
            Some(PollOutcome::Authenticated(profile))
        }
        Err(_) => Some(PollOutcome::Pending),
    }
}

#[tauri::command]
pub async fn kick_auth_profile(state: State<'_, AppState>) -> Result<Option<KickProfile>, AppError> {
    let cfg = state.config.read().await;
    if cfg.kick_token.is_empty() {
        return Ok(None);
    }
    Ok(Some(KickProfile {
        id: cfg.kick_user_id.unwrap_or(0),
        username: cfg.kick_username.clone(),
        avatar_url: cfg.kick_avatar.clone(),
    }))
}

#[tauri::command]
pub async fn kick_manual_token(
    token: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<KickProfile, AppError> {
    let normalized = normalize_session_token(&token);
    if normalized.is_empty() {
        return Err(AppError::InvalidInput(
            "Geçerli bir session_token girilmedi".to_string(),
        ));
    }

    let auth = KickAuthContext {
        token: normalized,
        ..Default::default()
    };
    let profile = validate_profile(&state.api, &auth).await?;
    persist_profile(&state, &auth, &profile).await?;
    let _ = app.emit("kick-auth-changed", Some(profile.clone()));
    let ctx = state.polling.context();
    tauri::async_runtime::spawn(async move {
        ctx.invalidate_cooldown().await;
        let _ = ctx.poll_now().await;
    });
    Ok(profile)
}

#[tauri::command]
pub async fn kick_logout(app: AppHandle, state: State<'_, AppState>) -> Result<(), AppError> {
    let snapshot = {
        let mut cfg = state.config.write().await;
        cfg.kick_token.clear();
        cfg.kick_cookies.clear();
        cfg.kick_xsrf.clear();
        cfg.kick_user_agent.clear();
        cfg.kick_user_id = None;
        cfg.kick_username.clear();
        cfg.kick_avatar.clear();
        cfg.favorites.clear();
        cfg.channel_groups.clear();
        cfg.clone()
    };
    state.config_service.save(&snapshot)?;
    state.config_service.clear_channel_caches();
    state.polling.clear_all_cached_channels().await;

    // Wipe the WebView2 profile as well, otherwise Kick's session cookies keep
    // the account "remembered" after logout / uninstall.
    for label in ["kick-auth", "main"] {
        if let Some(window) = app.get_webview_window(label) {
            if label == "kick-auth" {
                let _ = window.close();
            }
            let _ = window.clear_all_browsing_data();
        }
    }
    let _ = app.emit("kick-auth-changed", Option::<KickProfile>::None);
    Ok(())
}

#[tauri::command]
pub async fn kick_sync_followed(state: State<'_, AppState>) -> Result<usize, AppError> {
    let cfg = state.config.read().await.clone();
    if cfg.kick_token.is_empty() {
        return Err(AppError::General(
            "Takip listesini senkronize etmek için Kick hesabına giriş yapın".to_string(),
        ));
    }
    let auth = auth_context(&cfg);

    // Stage 1 (<500ms): fetch live-first pages in parallel and push live channels to UI immediately
    let (mut entries, next_cursor, all_done) = state.api.fetch_followed_live_batch(&auth).await?;

    state
        .polling
        .apply_followed_entries(&entries, true, false)
        .await;

    // Stage 2: collect complete followed list (Single Source of Truth) without stale/unfollowed channels
    if !all_done {
        if let Some(cursor) = next_cursor {
            let rest = state.api.fetch_followed_remaining(&auth, cursor, 500).await;
            let mut existing_slugs: HashSet<String> =
                entries.iter().map(|e| e.channel_slug.clone()).collect();
            for entry in rest {
                if existing_slugs.insert(entry.channel_slug.clone()) {
                    entries.push(entry);
                }
            }
        }
    }

    let mut unique_slugs: Vec<String> = Vec::with_capacity(entries.len());
    let mut seen_slugs = HashSet::new();
    for entry in &entries {
        if !entry.channel_slug.is_empty() && seen_slugs.insert(entry.channel_slug.clone()) {
            unique_slugs.push(entry.channel_slug.clone());
        }
    }

    let added = {
        let mut cfg = state.config.write().await;
        let prev_set: HashSet<String> = cfg
            .favorites
            .iter()
            .map(|f| crate::commands::channel::clean_channel_name(f))
            .collect();
        let added_count = unique_slugs
            .iter()
            .filter(|slug| !prev_set.contains(*slug))
            .count();

        if cfg.favorites != unique_slugs {
            cfg.favorites = unique_slugs;
            cfg.channel_groups
                .retain(|k, _| seen_slugs.contains(&crate::commands::channel::clean_channel_name(k)));
            state.config_service.save(&cfg)?;
        }
        added_count
    };

    state
        .polling
        .apply_followed_entries(&entries, false, true)
        .await;

    Ok(added)
}

#[tauri::command]
pub async fn kick_send_message(
    chatroom_id: i64,
    content: String,
    reply: Option<serde_json::Value>,
    state: State<'_, AppState>,
) -> Result<KickSendResult, AppError> {
    let cfg = state.config.read().await.clone();
    if cfg.kick_token.is_empty() {
        return Err(AppError::General(
            "Mesaj göndermek için Kick hesabına giriş yapın".to_string(),
        ));
    }
    let text = content.trim();
    if text.is_empty() {
        return Err(AppError::InvalidInput("Mesaj boş olamaz".to_string()));
    }
    if text.len() > 500 {
        return Err(AppError::InvalidInput(
            "Mesaj 500 karakterden uzun olamaz".to_string(),
        ));
    }

    let auth = auth_context(&cfg);
    let mut payload = json!({ "content": text, "type": "message" });
    if let Some(reply) = reply {
        payload = json!({
            "content": text,
            "type": "reply",
            "metadata": {
                "original_message": {
                    "id": reply.get("id").cloned().unwrap_or(serde_json::Value::Null),
                    "content": reply.get("content").cloned().unwrap_or(serde_json::Value::Null)
                },
                "original_sender": {
                    "id": reply.get("senderId").cloned().unwrap_or(serde_json::Value::Null),
                    "username": reply.get("senderUsername").cloned().unwrap_or(serde_json::Value::Null)
                }
            }
        });
    }

    let body = payload.to_string();
    let url = format!("https://kick.com/api/v2/messages/send/{}", chatroom_id);
    let (status, response_body) = state
        .api
        .authed_json("POST", &url, Some(&body), &auth)
        .await?;

    if (200..300).contains(&status) {
        return Ok(KickSendResult {
            ok: true,
            message: "Mesaj gönderildi".to_string(),
        });
    }

    let kick_message = serde_json::from_str::<serde_json::Value>(&response_body)
        .ok()
        .and_then(|value| {
            value
                .get("message")
                .or_else(|| value.get("error"))
                .and_then(|field| field.as_str())
                .map(|text| text.to_string())
        })
        .unwrap_or_default();

    let friendly = match status {
        429 => "Yavaş mod açık: biraz bekleyip tekrar deneyin.".to_string(),
        401 | 403 => {
            if kick_message.is_empty() {
                "Mesaj gönderilemedi: oturum veya kanal izni yok (abone/takipçi kısıtı olabilir)."
                    .to_string()
            } else {
                format!("Mesaj gönderilemedi: {}", kick_message)
            }
        }
        422 => format!(
            "Kick mesajı reddetti{}",
            if kick_message.is_empty() {
                String::new()
            } else {
                format!(": {}", kick_message)
            }
        ),
        code => format!("Mesaj gönderilemedi (HTTP {})", code),
    };

    Err(AppError::General(friendly))
}

#[tauri::command]
pub async fn kick_channel_emotes(
    channel_slug: String,
    state: State<'_, AppState>,
) -> Result<Vec<KickEmote>, AppError> {
    let clean = crate::commands::channel::clean_channel_name(&channel_slug);
    let cfg = state.config.read().await.clone();
    let auth = auth_context(&cfg);
    let url = format!("https://kick.com/emotes/{}", clean);

    let (status, body) = state.api.authed_json("GET", &url, None, &auth).await?;
    let payload = if (200..300).contains(&status) {
        body
    } else {
        state.api.public_json(&url).await?
    };

    let value: serde_json::Value = serde_json::from_str(&payload)
        .map_err(|_| AppError::General("Emote listesi okunamadý".to_string()))?;

    let mut emotes: Vec<KickEmote> = Vec::new();
    if let Some(groups) = value.as_array() {
        for group in groups {
            let group_id = group
                .get("id")
                .and_then(|id| {
                    id.as_str()
                        .map(|text| text.to_string())
                        .or_else(|| id.as_i64().map(|number| number.to_string()))
                })
                .unwrap_or_default();
            let slug = group
                .get("slug")
                .and_then(|slug| slug.as_str())
                .unwrap_or("");

            let category = match group_id.as_str() {
                "Global" => "Global",
                "Emoji" => "Emoji",
                "Collectibles" => "Collectibles",
                _ if slug == clean => "Channel",
                _ => "Subscribed",
            };

            if let Some(items) = group.get("emotes").and_then(|emotes| emotes.as_array()) {
                for emote in items {
                    let id = emote.get("id").and_then(|id| {
                        id.as_str()
                            .map(|text| text.to_string())
                            .or_else(|| id.as_i64().map(|number| number.to_string()))
                    });
                    let name = emote
                        .get("name")
                        .and_then(|name| name.as_str())
                        .map(|text| text.to_string());
                    if let (Some(id), Some(name)) = (id, name) {
                        emotes.push(KickEmote {
                            id,
                            name,
                            category: category.to_string(),
                            subscribers_only: emote
                                .get("subscribers_only")
                                .and_then(|flag| flag.as_bool())
                                .unwrap_or(false),
                        });
                    }
                }
            }
        }
    }

    emotes.sort_by_key(|emote| emote.name.to_lowercase());
    emotes.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name) && a.id == b.id);
    Ok(emotes)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KickFollowResult {
    pub status: String,
    pub following: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KickFollowChangedEvent {
    pub channel_slug: String,
    pub following: bool,
}

async fn check_follow_state_with_fallback(
    api: &crate::services::KickApiService,
    auth: &KickAuthContext,
    clean: &str,
) -> Option<bool> {
    let url = format!("https://kick.com/api/v2/channels/{}/me", clean);
    let (mut status, mut body) = api.authed_json("GET", &url, None, auth).await.ok()?;

    if (status == 401 || status == 403 || status == 419) && !auth.cookie_header.is_empty() {
        let bearer_only = KickAuthContext {
            token: auth.token.clone(),
            ..Default::default()
        };
        if let Ok((s2, b2)) = api.authed_json("GET", &url, None, &bearer_only).await {
            status = s2;
            body = b2;
        }
    }

    if !(200..300).contains(&status) {
        return None;
    }

    let value: serde_json::Value = serde_json::from_str(&body).ok()?;
    value
        .get("is_following")
        .or_else(|| value.get("following"))
        .and_then(|flag| flag.as_bool())
}

async fn apply_local_follow_change(app: &AppHandle, state: &AppState, clean: &str, follow: bool) {
    let snapshot = {
        let mut cfg = state.config.write().await;
        if follow {
            if !cfg
                .favorites
                .iter()
                .any(|favorite| crate::commands::channel::clean_channel_name(favorite) == clean)
            {
                cfg.favorites.push(clean.to_string());
            }
        } else {
            cfg.favorites
                .retain(|favorite| crate::commands::channel::clean_channel_name(favorite) != clean);
        }
        cfg.clone()
    };
    let _ = state.config_service.save(&snapshot);

    if follow {
        state.polling.upsert_followed_channel(clean).await;
    } else {
        state.polling.remove_followed_channel(clean).await;
    }

    let _ = app.emit(
        "kick-follow-changed",
        KickFollowChangedEvent {
            channel_slug: clean.to_string(),
            following: follow,
        },
    );
}

#[tauri::command]
pub async fn kick_follow_channel(
    channel_slug: String,
    follow: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<KickFollowResult, AppError> {
    let cfg = state.config.read().await.clone();
    if cfg.kick_token.is_empty() {
        return Err(AppError::General(
            "Takip için Kick hesabına giriş yapın".to_string(),
        ));
    }
    let clean = crate::commands::channel::clean_channel_name(&channel_slug);
    if clean.is_empty() {
        return Err(AppError::InvalidInput("Kanal adı geçersiz".to_string()));
    }

    let auth = auth_context(&cfg);
    let url = format!("https://kick.com/api/v2/channels/{}/follow", clean);
    let method = if follow { "POST" } else { "DELETE" };
    let body = if follow { Some("{}".to_string()) } else { None };

    let (mut status, mut response_body) = state
        .api
        .authed_json(method, &url, body.as_deref(), &auth)
        .await?;

    // Retry without stale session/CSRF cookies if Kick rejects old XSRF cookies
    if (status == 419 || status == 403 || status == 401) && !auth.cookie_header.is_empty() {
        let bearer_only = KickAuthContext {
            token: auth.token.clone(),
            ..Default::default()
        };
        if let Ok((s2, b2)) = state
            .api
            .authed_json(method, &url, body.as_deref(), &bearer_only)
            .await
        {
            status = s2;
            response_body = b2;
        }
    }

    if (200..300).contains(&status) || status == 204 {
        apply_local_follow_change(&app, &state, &clean, follow).await;
        return Ok(KickFollowResult {
            status: "done".to_string(),
            following: follow,
        });
    }

    // Confirm whether follow state already matches what the user requested
    if let Some(actual) = check_follow_state_with_fallback(&state.api, &auth, &clean).await {
        if actual == follow {
            apply_local_follow_change(&app, &state, &clean, follow).await;
            return Ok(KickFollowResult {
                status: "done".to_string(),
                following: follow,
            });
        }
    }

    // Kick protects /follow with browser Kasada / CSRF verification (403 / 419 / 429):
    // Open the real Kick channel page inside the signed-in WebView2 profile and auto-sync
    // as soon as the user clicks Follow / Unfollow.
    if matches!(status, 403 | 419 | 429) {
        if let Some(existing) = app.get_webview_window("kick-follow") {
            let _ = existing.close();
        }

        let target_url = format!("https://kick.com/{}", clean)
            .parse()
            .map_err(|_| AppError::InvalidInput("Kick kanal adresi geçersiz".to_string()))?;

        let window = WebviewWindowBuilder::new(&app, "kick-follow", WebviewUrl::External(target_url))
            .title(&format!("Kick · {} - Takip Et", clean))
            .inner_size(980.0, 720.0)
            .center()
            .resizable(true)
            .focused(true)
            .build()
            .map_err(|err| AppError::General(format!("Kick takip penceresi açılamadı: {}", err)))?;
        let _ = window.show();
        let _ = window.set_focus();

        let watch_app = app.clone();
        let watch_slug = clean.clone();
        let fallback_auth = auth.clone();
        tauri::async_runtime::spawn(async move {
            for _ in 0..120u32 {
                tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                let Some(win) = watch_app.get_webview_window("kick-follow") else {
                    return;
                };
                let Some(st) = watch_app.try_state::<AppState>() else {
                    return;
                };

                let mut fresh_auth = fallback_auth.clone();
                if let Ok(kick_url) = "https://kick.com".parse() {
                    if let Ok(cookies) = win.cookies_for_url(kick_url) {
                        let pairs: Vec<(String, String)> = cookies
                            .iter()
                            .map(|c| (c.name().to_string(), c.value().to_string()))
                            .collect();
                        if let Some(raw_tok) = find_cookie(&pairs, "session_token") {
                            let norm = normalize_session_token(raw_tok);
                            if !norm.is_empty() {
                                fresh_auth.token = norm;
                            }
                        }
                        let chdr = cookie_header(&pairs);
                        if !chdr.is_empty() {
                            fresh_auth.cookie_header = chdr;
                        }
                        if let Some(xsrf) = find_cookie(&pairs, "XSRF-TOKEN") {
                            fresh_auth.xsrf_token = percent_decode(xsrf);
                        }
                    }
                }

                if check_follow_state_with_fallback(&st.api, &fresh_auth, &watch_slug).await
                    == Some(follow)
                {
                    let snapshot = {
                        let mut cfg = st.config.write().await;
                        if !fresh_auth.token.is_empty() {
                            cfg.kick_token = fresh_auth.token;
                        }
                        if !fresh_auth.cookie_header.is_empty() {
                            cfg.kick_cookies = fresh_auth.cookie_header;
                        }
                        if !fresh_auth.xsrf_token.is_empty() {
                            cfg.kick_xsrf = fresh_auth.xsrf_token;
                        }
                        cfg.clone()
                    };
                    let _ = st.config_service.save(&snapshot);
                    apply_local_follow_change(&watch_app, &st, &watch_slug, follow).await;
                    if let Some(w) = watch_app.get_webview_window("kick-follow") {
                        let _ = w.close();
                    }
                    return;
                }
            }
        });

        return Ok(KickFollowResult {
            status: "window_opened".to_string(),
            following: !follow,
        });
    }

    let detail = serde_json::from_str::<serde_json::Value>(&response_body)
        .ok()
        .and_then(|value| {
            value
                .get("message")
                .or_else(|| value.get("error"))
                .and_then(|field| field.as_str())
                .map(|text| text.to_string())
        })
        .unwrap_or_default();

    Err(AppError::General(if detail.is_empty() {
        format!("Takip isteği başarısız (HTTP {})", status)
    } else {
        format!("Takip isteği başarısız: {}", detail)
    }))
}

#[tauri::command]
pub async fn kick_follow_state(
    channel_slug: String,
    state: State<'_, AppState>,
) -> Result<bool, AppError> {
    let cfg = state.config.read().await.clone();
    if cfg.kick_token.is_empty() {
        return Ok(false);
    }
    let clean = crate::commands::channel::clean_channel_name(&channel_slug);
    if clean.is_empty() {
        return Ok(false);
    }

    let auth = auth_context(&cfg);
    if let Some(following) = check_follow_state_with_fallback(&state.api, &auth, &clean).await {
        return Ok(following);
    }

    Ok(cfg
        .favorites
        .iter()
        .any(|f| crate::commands::channel::clean_channel_name(f) == clean))
}

/// Downloads an emote image through curl and returns a `data:` URL so the
/// chat can always render it, even if the WebView blocks files.kick.com.
#[tauri::command]
pub async fn fetch_emote_image(emote_id: String) -> Result<String, AppError> {
    let id: String = emote_id.chars().filter(|c| c.is_ascii_digit()).collect();
    if id.is_empty() || id.len() > 12 {
        return Err(AppError::InvalidInput("GeÃ§ersiz emote kimliÄŸi".to_string()));
    }

    if let Ok(cache) = EMOTE_IMAGE_CACHE.lock() {
        if let Some(cached) = cache.get(&id) {
            return Ok(cached.clone());
        }
    }

    let url = format!("https://files.kick.com/emotes/{}/fullsize", id);
    let mut command = tokio::process::Command::new(crate::services::kick_api::curl_binary());
    command.args([
        "-sS",
        "-L",
        "--max-time",
        "20",
        "--max-filesize",
        "2097152",
        "-A",
        "Mozilla/5.0",
        &url,
    ]);

    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    let output = command.output().await.map_err(AppError::Io)?;
    let bytes = output.stdout;
    if !output.status.success() || bytes.is_empty() {
        return Err(AppError::General(
            "Emote gÃ¶rseli indirilemedi".to_string(),
        ));
    }

    let mime = if bytes.starts_with(b"GIF8") {
        "image/gif"
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        "image/jpeg"
    } else {
        "image/webp"
    };

    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let data_url = format!("data:{};base64,{}", mime, encoded);

    if let Ok(mut cache) = EMOTE_IMAGE_CACHE.lock() {
        if cache.len() > 400 {
            cache.clear();
        }
        cache.insert(id, data_url.clone());
    }

    Ok(data_url)
}

/// Formats `:emote:` shortcuts with the channel emote map before sending.
#[tauri::command]
pub fn kick_format_message(
    content: String,
    emotes: Vec<KickEmote>,
) -> Result<String, AppError> {
    let map: Vec<(String, String)> = emotes
        .into_iter()
        .map(|emote| (emote.name, emote.id))
        .collect();
    Ok(format_emotes(&content, &map))
}