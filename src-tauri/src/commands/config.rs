use crate::error::AppError;
use crate::models::AppConfig;
use crate::services::{AppLogger, ShortcutService, SoundService};
use crate::state::AppState;
use std::process::Command;
use tauri::State;

#[tauri::command]
pub async fn get_config(state: State<'_, AppState>) -> Result<AppConfig, AppError> {
    let cfg = state.config.read().await;
    Ok(cfg.clone())
}

#[tauri::command]
pub async fn update_config(
    new_config: AppConfig,
    state: State<'_, AppState>,
) -> Result<AppConfig, AppError> {
    state.config_service.save(&new_config)?;

    let mut cfg = state.config.write().await;
    *cfg = new_config.clone();

    Ok(new_config)
}

#[tauri::command]
pub async fn play_test_sound(
    custom_sound_path: Option<String>,
    is_alert: Option<bool>,
    _state: State<'_, AppState>,
) -> Result<(), AppError> {
    SoundService::play_notification(custom_sound_path.as_deref(), is_alert.unwrap_or(false))
}

#[tauri::command]
pub async fn create_desktop_shortcut() -> Result<String, AppError> {
    ShortcutService::create_desktop_shortcut()
}

#[tauri::command]
pub async fn open_logs_dir() -> Result<String, AppError> {
    let dir = AppLogger::get_instance()
        .map(|l| l.get_log_dir())
        .unwrap_or_else(|| {
            let mut d = dirs::data_local_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
            d.push("LDKickWatch");
            d
        });

    let _ = std::fs::create_dir_all(&dir);

    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .arg(dir.as_os_str())
            .spawn()
            .map_err(AppError::Io)?;
    }

    Ok(dir.to_string_lossy().to_string())
}

#[tauri::command]
pub async fn get_recent_logs() -> Result<Vec<String>, AppError> {
    let logs = AppLogger::get_instance()
        .map(|l| l.get_recent_logs())
        .unwrap_or_default();
    Ok(logs)
}

#[tauri::command]
pub async fn clear_logs() -> Result<(), AppError> {
    if let Some(logger) = AppLogger::get_instance() {
        logger.clear_logs()?;
    }
    Ok(())
}

#[tauri::command]
pub async fn reset_config(state: State<'_, AppState>) -> Result<AppConfig, AppError> {
    let default_cfg = AppConfig::default();
    state.config_service.save(&default_cfg)?;

    let mut cfg = state.config.write().await;
    *cfg = default_cfg.clone();

    Ok(default_cfg)
}
