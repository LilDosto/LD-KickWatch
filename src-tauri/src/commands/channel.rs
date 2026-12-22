use crate::error::AppError;
use crate::models::ChannelCard;
use crate::state::AppState;
use tauri::State;

pub fn clean_channel_name(raw: &str) -> String {
    // Users paste all sorts of shapes: "@name", "https://kick.com/name/",
    // " kick.com/name " or even "na me" — normalise everything to a bare slug.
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

#[tauri::command]
pub async fn get_channels(state: State<'_, AppState>) -> Result<Vec<ChannelCard>, AppError> {
    Ok(state.polling.get_cached_or_placeholder_cards().await)
}

#[tauri::command]
pub async fn add_channel(
    channel_name: String,
    group_name: Option<String>,
    state: State<'_, AppState>,
) -> Result<Vec<ChannelCard>, AppError> {
    let clean = clean_channel_name(&channel_name);

    if clean.is_empty() {
        return Err(AppError::InvalidInput("Kanal adı boş olamaz".to_string()));
    }

    {
        let mut cfg = state.config.write().await;
        if !cfg.favorites.iter().any(|f| clean_channel_name(f) == clean) {
            cfg.favorites.push(clean.clone());
        }
        if let Some(grp) = group_name {
            if !grp.trim().is_empty() {
                cfg.channel_groups
                    .insert(clean.clone(), grp.trim().to_string());
            }
        }
        state.config_service.save(&cfg)?;
    }

    state.polling.invalidate_cooldown().await;
    // Refresh immediately
    refresh_channels(state).await
}

#[tauri::command]
pub async fn remove_channel(
    channel_name: String,
    state: State<'_, AppState>,
) -> Result<Vec<ChannelCard>, AppError> {
    let clean = clean_channel_name(&channel_name);

    {
        let mut cfg = state.config.write().await;
        cfg.favorites.retain(|f| clean_channel_name(f) != clean);
        cfg.channel_groups.remove(&clean);
        state.config_service.save(&cfg)?;
    }

    state.player.stop(&clean);
    state.polling.sync_cache_from_config().await;
    state.polling.invalidate_cooldown().await;

    refresh_channels(state).await
}

#[tauri::command]
pub async fn set_channel_group(
    channel_name: String,
    group_name: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let clean = clean_channel_name(&channel_name);

    {
        let mut cfg = state.config.write().await;
        if let Some(grp) = group_name {
            if grp.trim().is_empty() {
                cfg.channel_groups.remove(&clean);
            } else {
                cfg.channel_groups.insert(clean, grp.trim().to_string());
            }
        } else {
            cfg.channel_groups.remove(&clean);
        }
        state.config_service.save(&cfg)?;
    }

    state.polling.sync_cache_from_config().await;
    Ok(())
}

#[tauri::command]
pub async fn refresh_channels(state: State<'_, AppState>) -> Result<Vec<ChannelCard>, AppError> {
    Ok(state.polling.poll_now().await)
}

#[tauri::command]
pub async fn import_channels(
    raw_input: String,
    state: State<'_, AppState>,
) -> Result<usize, AppError> {
    let mut added_count = 0;
    let mut to_add = Vec::new();

    // Check if input is JSON
    if let Ok(json_val) = serde_json::from_str::<serde_json::Value>(&raw_input) {
        if let Some(arr) = json_val.as_array() {
            for item in arr {
                if let Some(s) = item.as_str() {
                    let clean = clean_channel_name(s);
                    if !clean.is_empty() {
                        to_add.push(clean);
                    }
                } else if let Some(obj) = item.as_object() {
                    if let Some(name) = obj
                        .get("name")
                        .or_else(|| obj.get("channel_name"))
                        .and_then(|v| v.as_str())
                    {
                        let clean = clean_channel_name(name);
                        if !clean.is_empty() {
                            to_add.push(clean);
                        }
                    }
                }
            }
        }
    } else {
        // Line-by-line or comma separated
        for part in raw_input.split([',', '\n', '\r', ';']) {
            let clean = clean_channel_name(part);
            if !clean.is_empty() {
                to_add.push(clean);
            }
        }
    }

    {
        let mut cfg = state.config.write().await;
        for ch in to_add {
            if !cfg.favorites.iter().any(|f| clean_channel_name(f) == ch) {
                cfg.favorites.push(ch);
                added_count += 1;
            }
        }
        if added_count > 0 {
            state.config_service.save(&cfg)?;
        }
    }

    if added_count > 0 {
        state.polling.invalidate_cooldown().await;
    }
    let _ = refresh_channels(state).await;

    Ok(added_count)
}

#[tauri::command]
pub async fn export_channels(state: State<'_, AppState>) -> Result<String, AppError> {
    let cfg = state.config.read().await;
    let export_data = serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "exported_at": chrono::Utc::now().to_rfc3339(),
        "favorites": cfg.favorites,
        "channel_groups": cfg.channel_groups,
    });
    serde_json::to_string_pretty(&export_data).map_err(AppError::Serialization)
}

#[tauri::command]
pub async fn get_top_tr_channels(state: State<'_, AppState>) -> Result<Vec<ChannelCard>, AppError> {
    state.api.fetch_top_tr_livestreams(12).await
}

#[tauri::command]
pub async fn get_small_tr_channels(state: State<'_, AppState>) -> Result<Vec<ChannelCard>, AppError> {
    state.api.fetch_small_tr_livestreams(15).await
}
