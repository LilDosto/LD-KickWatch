use crate::error::AppError;
use crate::models::{AppConfig, ChannelCard, KickChannelResponse};
use crate::services::config::ConfigService;
use crate::services::kick_api::{FollowedChannelEntry, KickApiService};
use crate::services::kick_auth::KickAuthContext;
use crate::services::sound::SoundService;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::{Mutex, RwLock};

fn normalize_slug(raw: &str) -> String {
    let compact: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    compact
        .trim_start_matches('@')
        .trim_start_matches("https://kick.com/")
        .trim_start_matches("http://kick.com/")
        .trim_start_matches("https://www.kick.com/")
        .trim_start_matches("kick.com/")
        .trim_end_matches('/')
        .to_lowercase()
}

#[derive(Clone)]
pub struct PollContext {
    pub app_handle: AppHandle,
    pub api: Arc<KickApiService>,
    pub config: Arc<RwLock<AppConfig>>,
    pub config_service: Arc<ConfigService>,
    pub prev_states: Arc<Mutex<HashMap<String, ChannelCard>>>,
    pub followed_only_cards: Arc<RwLock<Vec<ChannelCard>>>,
    pub poll_lock: Arc<Mutex<()>>,
    pub last_poll_completed: Arc<Mutex<Option<Instant>>>,
    pub has_completed_initial_poll: Arc<AtomicBool>,
}

pub struct PollingService {
    is_running: Arc<AtomicBool>,
    pub ctx: PollContext,
    pub prev_states: Arc<Mutex<HashMap<String, ChannelCard>>>,
}

impl PollingService {
    pub fn new(
        app_handle: AppHandle,
        api: Arc<KickApiService>,
        config: Arc<RwLock<AppConfig>>,
        config_service: Arc<ConfigService>,
    ) -> Self {
        let is_authed = !config.blocking_read().kick_token.trim().is_empty();
        let initial_cards = if is_authed {
            config_service.load_followed_cache()
        } else {
            config_service.load_channel_cache()
        };

        let mut initial_map = HashMap::new();
        let mut followed_list = Vec::new();
        for mut card in initial_cards {
            let clean = normalize_slug(&card.channel_name);
            if !clean.is_empty() {
                card.channel_name = clean.clone();
                card.is_playing = false;
                if is_authed {
                    followed_list.push(card.clone());
                }
                initial_map.insert(clean, card);
            }
        }

        let prev_states = Arc::new(Mutex::new(initial_map));
        let ctx = PollContext {
            app_handle,
            api,
            config,
            config_service,
            prev_states: Arc::clone(&prev_states),
            followed_only_cards: Arc::new(RwLock::new(followed_list)),
            poll_lock: Arc::new(Mutex::new(())),
            last_poll_completed: Arc::new(Mutex::new(None)),
            has_completed_initial_poll: Arc::new(AtomicBool::new(false)),
        };

        Self {
            is_running: Arc::new(AtomicBool::new(false)),
            ctx,
            prev_states,
        }
    }

    pub fn context(&self) -> PollContext {
        self.ctx.clone()
    }

    pub fn start(&self) {
        if self.is_running.swap(true, Ordering::SeqCst) {
            return;
        }

        let ctx = self.ctx.clone();
        let is_running = Arc::clone(&self.is_running);

        tauri::async_runtime::spawn(async move {
            while is_running.load(Ordering::SeqCst) {
                let interval_secs = {
                    let cfg = ctx.config.read().await;
                    cfg.refresh_interval_seconds.max(15)
                };

                let _ = ctx.poll_now().await;

                tokio::time::sleep(Duration::from_secs(interval_secs)).await;
            }
        });
    }

    pub fn stop(&self) {
        self.is_running.store(false, Ordering::SeqCst);
    }

    pub async fn get_cached_or_placeholder_cards(&self) -> Vec<ChannelCard> {
        self.ctx.get_cached_or_placeholder_cards().await
    }

    pub async fn invalidate_cooldown(&self) {
        self.ctx.invalidate_cooldown().await;
    }

    pub async fn poll_now(&self) -> Vec<ChannelCard> {
        self.ctx.poll_now().await
    }

    pub async fn apply_followed_entries(
        &self,
        entries: &[FollowedChannelEntry],
        emit_live_ready: bool,
        is_complete_list: bool,
    ) -> Vec<ChannelCard> {
        self.ctx
            .apply_followed_entries(entries, emit_live_ready, is_complete_list)
            .await
    }

    pub async fn remove_followed_channel(&self, slug: &str) {
        self.ctx.remove_followed_channel(slug).await;
    }

    pub async fn upsert_followed_channel(&self, slug: &str) {
        self.ctx.upsert_followed_channel(slug).await;
    }

    pub async fn clear_all_cached_channels(&self) {
        self.ctx.clear_all_cached_channels().await;
    }

    pub async fn sync_cache_from_config(&self) {
        let (is_authed, channel_groups) = {
            let cfg = self.config_service_read_sync().await;
            (!cfg.0.trim().is_empty(), cfg.1)
        };

        if is_authed {
            let updated: Vec<ChannelCard> = {
                let mut list = self.ctx.followed_only_cards.write().await;
                for card in list.iter_mut() {
                    let clean = normalize_slug(&card.channel_name);
                    card.group_name = channel_groups.get(&clean).cloned();
                }
                list.clone()
            };
            self.ctx.config_service.save_followed_cache(&updated);
            let _ = self.ctx.app_handle.emit("channels-updated", &updated);
            return;
        }

        let cards = self.ctx.get_cached_or_placeholder_cards().await;
        {
            let mut prev = self.ctx.prev_states.lock().await;
            let keep: HashSet<String> = cards.iter().map(|c| c.channel_name.clone()).collect();
            prev.retain(|k, _| keep.contains(k));
            for c in &cards {
                prev.insert(c.channel_name.clone(), c.clone());
            }
        }
        self.ctx.config_service.save_channel_cache(&cards);
    }

    async fn config_service_read_sync(&self) -> (String, HashMap<String, String>) {
        let cfg = self.ctx.config.read().await;
        (cfg.kick_token.clone(), cfg.channel_groups.clone())
    }
}

impl PollContext {
    pub async fn invalidate_cooldown(&self) {
        *self.last_poll_completed.lock().await = None;
    }

    pub async fn get_cached_or_placeholder_cards(&self) -> Vec<ChannelCard> {
        let (kick_token, favorites, channel_groups) = {
            let cfg = self.config.read().await;
            (
                cfg.kick_token.clone(),
                cfg.favorites.clone(),
                cfg.channel_groups.clone(),
            )
        };

        // Logged-in mode strictly returns cached Kick followed channels only
        if !kick_token.trim().is_empty() {
            let followed = self.followed_only_cards.read().await;
            return followed
                .iter()
                .map(|c| {
                    let clean = normalize_slug(&c.channel_name);
                    let mut cloned = c.clone();
                    cloned.group_name = channel_groups
                        .get(&clean)
                        .or_else(|| channel_groups.get(&c.channel_name))
                        .cloned();
                    cloned
                })
                .collect();
        }

        let prev = self.prev_states.lock().await;
        let mut seen = HashSet::new();
        let mut cards = Vec::with_capacity(favorites.len());

        for fav in favorites {
            let clean = normalize_slug(&fav);
            if clean.is_empty() || !seen.insert(clean.clone()) {
                continue;
            }
            let grp = channel_groups
                .get(&clean)
                .or_else(|| channel_groups.get(&fav))
                .cloned();
            if let Some(cached) = prev.get(&clean) {
                let mut cloned = cached.clone();
                cloned.group_name = grp;
                cards.push(cloned);
            } else {
                cards.push(ChannelCard::new_offline(clean, grp));
            }
        }

        cards
    }

    pub async fn apply_followed_entries(
        &self,
        entries: &[FollowedChannelEntry],
        emit_live_ready: bool,
        is_complete_list: bool,
    ) -> Vec<ChannelCard> {
        let channel_groups = {
            let cfg = self.config.read().await;
            cfg.channel_groups.clone()
        };

        let mut prev = self.prev_states.lock().await;
        let mut seen = HashSet::new();
        let mut cards = Vec::with_capacity(entries.len());

        for entry in entries {
            if entry.channel_slug.is_empty() || !seen.insert(entry.channel_slug.clone()) {
                continue;
            }
            let grp = channel_groups.get(&entry.channel_slug).cloned();
            let card = card_from_followed_entry(entry, grp, prev.get(&entry.channel_slug));
            prev.insert(entry.channel_slug.clone(), card.clone());
            cards.push(card);
        }

        if is_complete_list {
            prev.retain(|k, _| seen.contains(k));
        } else {
            let existing = self.followed_only_cards.read().await;
            for cached in existing.iter() {
                let clean = normalize_slug(&cached.channel_name);
                if !clean.is_empty() && seen.insert(clean.clone()) {
                    let mut cloned = cached.clone();
                    cloned.group_name = channel_groups.get(&clean).cloned();
                    cards.push(cloned);
                }
            }
        }
        drop(prev);

        {
            let mut list = self.followed_only_cards.write().await;
            *list = cards.clone();
        }

        if is_complete_list {
            self.config_service.save_followed_cache(&cards);
        }
        if emit_live_ready {
            let _ = self.app_handle.emit("channels:live-ready", &cards);
        }
        let _ = self.app_handle.emit("channels-updated", &cards);
        cards
    }

    pub async fn remove_followed_channel(&self, slug: &str) {
        let clean = normalize_slug(slug);
        let updated: Vec<ChannelCard> = {
            let mut list = self.followed_only_cards.write().await;
            list.retain(|c| normalize_slug(&c.channel_name) != clean);
            list.clone()
        };
        {
            let mut prev = self.prev_states.lock().await;
            prev.remove(&clean);
        }
        self.config_service.save_followed_cache(&updated);
        let _ = self.app_handle.emit("channels-updated", &updated);
    }

    pub async fn upsert_followed_channel(&self, slug: &str) {
        let clean = normalize_slug(slug);
        if clean.is_empty() {
            return;
        }
        let group_name = {
            let cfg = self.config.read().await;
            cfg.channel_groups.get(&clean).cloned()
        };
        let card = match self.api.get_channel(&clean).await {
            Ok(data) => map_response_to_card(clean.clone(), data, group_name),
            Err(_) => ChannelCard::new_offline(clean.clone(), group_name),
        };
        let updated = {
            let mut list = self.followed_only_cards.write().await;
            if let Some(slot) = list
                .iter_mut()
                .find(|c| normalize_slug(&c.channel_name) == clean)
            {
                *slot = card.clone();
            } else {
                list.push(card.clone());
            }
            list.sort_by(|a, b| {
                b.is_live
                    .cmp(&a.is_live)
                    .then_with(|| b.viewers.cmp(&a.viewers))
                    .then_with(|| a.channel_name.cmp(&b.channel_name))
            });
            list.clone()
        };
        {
            let mut prev = self.prev_states.lock().await;
            prev.insert(clean, card);
        }
        self.config_service.save_followed_cache(&updated);
        let _ = self.app_handle.emit("channels-updated", &updated);
    }

    pub async fn clear_all_cached_channels(&self) {
        self.followed_only_cards.write().await.clear();
        self.prev_states.lock().await.clear();
        *self.last_poll_completed.lock().await = None;
        self.has_completed_initial_poll
            .store(false, Ordering::SeqCst);
        let empty: Vec<ChannelCard> = Vec::new();
        let _ = self.app_handle.emit("channels:live-ready", &empty);
        let _ = self.app_handle.emit("channels-updated", &empty);
    }

    pub async fn poll_now(&self) -> Vec<ChannelCard> {
        let _poll_guard = self.poll_lock.lock().await;
        if let Some(last) = *self.last_poll_completed.lock().await {
            if last.elapsed() < Duration::from_millis(1500) {
                return self.get_cached_or_placeholder_cards().await;
            }
        }

        let (
            favorites,
            channel_groups,
            notifications_enabled,
            sound_enabled,
            custom_sound,
            notify_cat,
            keywords,
            kick_token,
            kick_cookies,
            kick_xsrf,
            kick_user_agent,
        ) = {
            let cfg = self.config.read().await;
            (
                cfg.favorites.clone(),
                cfg.channel_groups.clone(),
                cfg.notifications_enabled,
                cfg.sound_notifications_enabled,
                cfg.custom_sound_path.clone(),
                cfg.notify_on_category_change,
                cfg.alert_keywords.clone(),
                cfg.kick_token.clone(),
                cfg.kick_cookies.clone(),
                cfg.kick_xsrf.clone(),
                cfg.kick_user_agent.clone(),
            )
        };

        let is_authed = !kick_token.trim().is_empty();
        let prev_snapshot = self.prev_states.lock().await.clone();

        // Authenticated mode: `/api/v2/channels/followed` is the Single Source of Truth.
        // Never mix default_favorites or unfollowed channels from config.json.
        if is_authed {
            let auth = KickAuthContext {
                token: kick_token,
                cookie_header: kick_cookies,
                xsrf_token: kick_xsrf,
                user_agent: kick_user_agent,
            };

            match self.api.fetch_followed_live_batch(&auth).await {
                Ok((mut all_followed, next_cursor, all_done)) => {
                    let cached_followed = self.followed_only_cards.read().await.clone();

                    // Stage 1: emit live followed channels immediately (<500ms)
                    let mut stage1_seen = HashSet::new();
                    let mut stage1_cards = Vec::with_capacity(all_followed.len());
                    for entry in &all_followed {
                        if stage1_seen.insert(entry.channel_slug.clone()) {
                            let grp = channel_groups.get(&entry.channel_slug).cloned();
                            stage1_cards.push(card_from_followed_entry(
                                entry,
                                grp,
                                prev_snapshot.get(&entry.channel_slug),
                            ));
                        }
                    }
                    for cached in &cached_followed {
                        let clean = normalize_slug(&cached.channel_name);
                        if !clean.is_empty() && stage1_seen.insert(clean.clone()) {
                            let mut cloned = cached.clone();
                            cloned.group_name = channel_groups.get(&clean).cloned();
                            stage1_cards.push(cloned);
                        }
                    }
                    let _ = self.app_handle.emit("channels:live-ready", &stage1_cards);
                    let _ = self.app_handle.emit("channels-updated", &stage1_cards);

                    // Stage 2: collect all remaining followed pages and build authoritative list
                    if !all_done {
                        if let Some(cursor) = next_cursor {
                            let rest = self.api.fetch_followed_remaining(&auth, cursor, 500).await;
                            let mut seen_slugs: HashSet<String> = all_followed
                                .iter()
                                .map(|e| e.channel_slug.clone())
                                .collect();
                            for entry in rest {
                                if seen_slugs.insert(entry.channel_slug.clone()) {
                                    all_followed.push(entry);
                                }
                            }
                        }
                    }

                    let mut final_seen = HashSet::new();
                    let mut results = Vec::with_capacity(all_followed.len());
                    for entry in &all_followed {
                        if final_seen.insert(entry.channel_slug.clone()) {
                            let grp = channel_groups.get(&entry.channel_slug).cloned();
                            results.push(card_from_followed_entry(
                                entry,
                                grp,
                                prev_snapshot.get(&entry.channel_slug),
                            ));
                        }
                    }

                    // Keep local config.favorites strictly synchronized with Kick followed list
                    let new_favs: Vec<String> =
                        results.iter().map(|c| c.channel_name.clone()).collect();
                    let fav_set: HashSet<String> = new_favs.iter().cloned().collect();
                    {
                        let mut cfg = self.config.write().await;
                        if cfg.favorites != new_favs {
                            cfg.favorites = new_favs;
                            cfg.channel_groups
                                .retain(|k, _| fav_set.contains(&normalize_slug(k)));
                            let _ = self.config_service.save(&cfg);
                        }
                    }

                    self.finalize_poll(
                        &results,
                        &prev_snapshot,
                        false,
                        notifications_enabled,
                        sound_enabled,
                        &custom_sound,
                        notify_cat,
                        &keywords,
                    )
                    .await;

                    *self.followed_only_cards.write().await = results.clone();
                    self.config_service.save_followed_cache(&results);
                    let _ = self.app_handle.emit("channels-updated", &results);
                    *self.last_poll_completed.lock().await = Some(Instant::now());
                    return results;
                }
                Err(err) => {
                    log::warn!("Takip edilen kanallar toplu alınamadı: {}", err);
                    let preserved: Vec<ChannelCard> = self
                        .followed_only_cards
                        .read()
                        .await
                        .iter()
                        .map(|c| {
                            let clean = normalize_slug(&c.channel_name);
                            let mut cloned = c.clone();
                            cloned.group_name = channel_groups.get(&clean).cloned();
                            cloned
                        })
                        .collect();
                    let _ = self.app_handle.emit("channels:live-ready", &preserved);
                    let _ = self.app_handle.emit("channels-updated", &preserved);
                    *self.last_poll_completed.lock().await = Some(Instant::now());
                    return preserved;
                }
            }
        }

        // Guest mode: priority-partitioned parallel `curl --parallel` on user favorites
        let mut clean_favorites: Vec<(String, Option<String>)> = Vec::with_capacity(favorites.len());
        let mut seen = HashSet::new();
        for raw in favorites {
            let clean = normalize_slug(&raw);
            if clean.is_empty() || !seen.insert(clean.clone()) {
                continue;
            }
            let grp = channel_groups
                .get(&clean)
                .or_else(|| channel_groups.get(&raw))
                .cloned();
            clean_favorites.push((clean, grp));
        }

        if clean_favorites.is_empty() {
            let empty: Vec<ChannelCard> = Vec::new();
            self.prev_states.lock().await.clear();
            self.config_service.save_channel_cache(&empty);
            let _ = self.app_handle.emit("channels:live-ready", &empty);
            let _ = self.app_handle.emit("channels-updated", &empty);
            *self.last_poll_completed.lock().await = Some(Instant::now());
            return empty;
        }

        let total_channels = clean_favorites.len();
        let mut priority_slugs = Vec::new();
        let mut deferred_slugs = Vec::new();
        for (slug, _) in &clean_favorites {
            if prev_snapshot.get(slug).map(|c| c.is_live).unwrap_or(false) {
                priority_slugs.push(slug.clone());
            } else {
                deferred_slugs.push(slug.clone());
            }
        }
        if priority_slugs.is_empty() {
            let take_n = deferred_slugs.len().min(12);
            priority_slugs = deferred_slugs.drain(..take_n).collect();
        }

        let mut stage1_emitted = false;
        let mut combined = self.api.get_channels_batch(&priority_slugs).await;
        if !deferred_slugs.is_empty() {
            let stage1_cards: Vec<ChannelCard> = clean_favorites
                .iter()
                .map(|(slug, grp)| match combined.get(slug) {
                    Some(Ok(resp)) => map_response_to_card(slug.clone(), resp.clone(), grp.clone()),
                    _ => prev_snapshot
                        .get(slug)
                        .cloned()
                        .map(|mut c| {
                            c.group_name = grp.clone();
                            c
                        })
                        .unwrap_or_else(|| ChannelCard::new_offline(slug.clone(), grp.clone())),
                })
                .collect();
            let _ = self.app_handle.emit("channels:live-ready", &stage1_cards);
            let _ = self.app_handle.emit("channels-updated", &stage1_cards);
            stage1_emitted = true;

            let rest = self.api.get_channels_batch(&deferred_slugs).await;
            combined.extend(rest);
        }

        let mut network_error_count = 0usize;
        let mut results = Vec::with_capacity(total_channels);
        for (slug, grp) in &clean_favorites {
            match combined.remove(slug) {
                Some(Ok(resp)) => {
                    results.push(map_response_to_card(slug.clone(), resp, grp.clone()));
                }
                Some(Err(AppError::Network(_))) => {
                    network_error_count += 1;
                    if let Some(old) = prev_snapshot.get(slug) {
                        let mut cloned = old.clone();
                        cloned.group_name = grp.clone();
                        results.push(cloned);
                    } else {
                        results.push(ChannelCard::new_offline(slug.clone(), grp.clone()));
                    }
                }
                _ => {
                    results.push(ChannelCard::new_offline(slug.clone(), grp.clone()));
                }
            }
        }

        let is_major_outage = total_channels > 1 && network_error_count >= (total_channels * 3 / 4);
        if is_major_outage {
            log::warn!(
                "Genel ağ kesintisi algılandı ({}/{} kanal hata aldı). Bildirim fırtınası bastırıldı.",
                network_error_count,
                total_channels
            );
        }

        self.finalize_poll(
            &results,
            &prev_snapshot,
            is_major_outage,
            notifications_enabled,
            sound_enabled,
            &custom_sound,
            notify_cat,
            &keywords,
        )
        .await;

        if !is_major_outage {
            self.config_service.save_channel_cache(&results);
        }
        if !stage1_emitted {
            let _ = self.app_handle.emit("channels:live-ready", &results);
        }
        let _ = self.app_handle.emit("channels-updated", &results);
        *self.last_poll_completed.lock().await = Some(Instant::now());
        results
    }

    #[allow(clippy::too_many_arguments)]
    async fn finalize_poll(
        &self,
        results: &[ChannelCard],
        prev_snapshot: &HashMap<String, ChannelCard>,
        is_major_outage: bool,
        notifications_enabled: bool,
        sound_enabled: bool,
        custom_sound: &str,
        notify_cat: bool,
        keywords: &str,
    ) {
        let allow_notifications = self.has_completed_initial_poll.swap(true, Ordering::SeqCst);
        if is_major_outage {
            return;
        }

        let keyword_list: Vec<String> = keywords
            .split(',')
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();

        let mut prev = self.prev_states.lock().await;
        let current_slugs: HashSet<String> =
            results.iter().map(|c| c.channel_name.clone()).collect();
        prev.retain(|k, _| current_slugs.contains(k));

        for current in results {
            let name = &current.channel_name;
            if allow_notifications {
                if let Some(old) = prev_snapshot.get(name) {
                    if !old.is_live && current.is_live {
                        log::info!("Kanal canlı yayına başladı: {}", name);
                        if notifications_enabled {
                            let _ = self.app_handle.emit(
                                "desktop-notification",
                                serde_json::json!({
                                    "title": format!("{} Yayında!", name.to_uppercase()),
                                    "body": format!("{}: {}", current.category, current.title)
                                }),
                            );
                        }
                        if sound_enabled {
                            let custom_opt = if custom_sound.is_empty() {
                                None
                            } else {
                                Some(custom_sound)
                            };
                            let _ = SoundService::play_notification(custom_opt, false);
                        }
                    } else if old.is_live && current.is_live {
                        if notify_cat
                            && !old.category.is_empty()
                            && old.category != current.category
                        {
                            log::info!(
                                "Kanal kategori değiştirdi: {} -> {}",
                                name,
                                current.category
                            );
                            if notifications_enabled {
                                let _ = self.app_handle.emit(
                                    "desktop-notification",
                                    serde_json::json!({
                                        "title": format!("{} Kategori Değiştirdi", name),
                                        "body": format!("Yeni Kategori: {}", current.category)
                                    }),
                                );
                            }
                            if sound_enabled {
                                let custom_opt = if custom_sound.is_empty() {
                                    None
                                } else {
                                    Some(custom_sound)
                                };
                                let _ = SoundService::play_notification(custom_opt, true);
                            }
                        }

                        if !keyword_list.is_empty() && old.title != current.title {
                            let title_lower = current.title.to_lowercase();
                            let cat_lower = current.category.to_lowercase();
                            let matched = keyword_list
                                .iter()
                                .find(|&kw| title_lower.contains(kw) || cat_lower.contains(kw));

                            if let Some(kw) = matched {
                                log::info!(
                                    "Anahtar kelime yakalandı: kanal={}, kelime={}",
                                    name,
                                    kw
                                );
                                if notifications_enabled {
                                    let _ = self.app_handle.emit(
                                        "desktop-notification",
                                        serde_json::json!({
                                            "title": format!("🎯 Anahtar Kelime Yakalandı: {}", kw),
                                            "body": format!("{}: {}", name, current.title)
                                        }),
                                    );
                                }
                                if sound_enabled {
                                    let custom_opt = if custom_sound.is_empty() {
                                        None
                                    } else {
                                        Some(custom_sound)
                                    };
                                    let _ = SoundService::play_notification(custom_opt, true);
                                }
                            }
                        }
                    }
                }
            }
            prev.insert(name.clone(), current.clone());
        }
    }
}

fn card_from_followed_entry(
    entry: &FollowedChannelEntry,
    group_name: Option<String>,
    prev: Option<&ChannelCard>,
) -> ChannelCard {
    let avatar_url = if !entry.avatar_url.is_empty() {
        entry.avatar_url.clone()
    } else {
        prev.map(|p| p.avatar_url.clone()).unwrap_or_default()
    };

    let started_at = if entry.is_live {
        entry
            .started_at
            .clone()
            .or_else(|| prev.filter(|p| p.is_live).and_then(|p| p.started_at.clone()))
    } else {
        None
    };

    ChannelCard {
        channel_name: entry.channel_slug.clone(),
        is_live: entry.is_live,
        title: if entry.is_live {
            entry.title.clone()
        } else {
            String::new()
        },
        category: if entry.is_live {
            entry.category.clone()
        } else {
            String::new()
        },
        viewers: if entry.is_live { entry.viewers } else { 0 },
        verified: prev.map(|p| p.verified).unwrap_or(false),
        avatar_url,
        group_name,
        is_playing: false,
        chatroom_id: prev.and_then(|p| p.chatroom_id),
        playback_url: prev.and_then(|p| p.playback_url.clone()),
        thumbnail_url: prev.and_then(|p| p.thumbnail_url.clone()),
        started_at,
    }
}

fn map_response_to_card(
    channel_name: String,
    data: KickChannelResponse,
    group_name: Option<String>,
) -> ChannelCard {
    let (is_live, title, category, viewers, started_at) = match data.livestream {
        Some(live) => {
            let started_at = live.normalized_started_at();
            let cat = live
                .categories
                .and_then(|cats| cats.into_iter().next())
                .and_then(|c| c.name)
                .unwrap_or_default();
            (
                true,
                live.session_title.unwrap_or_default(),
                cat,
                live.viewer_count.unwrap_or(0),
                started_at,
            )
        }
        None => (false, String::new(), String::new(), 0, None),
    };

    let avatar_url = data.user.and_then(|u| u.profile_pic).unwrap_or_default();

    ChannelCard {
        channel_name,
        is_live,
        title,
        category,
        viewers,
        verified: data.verified,
        avatar_url,
        group_name,
        is_playing: false,
        chatroom_id: data.chatroom.and_then(|c| c.id),
        playback_url: data.playback_url,
        thumbnail_url: None,
        started_at,
    }
}
