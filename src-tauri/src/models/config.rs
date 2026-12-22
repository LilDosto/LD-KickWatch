use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_favorites")]
    pub favorites: Vec<String>,

    #[serde(default)]
    pub channel_groups: HashMap<String, String>,

    #[serde(default = "default_player_choice")]
    pub player_choice: String,

    #[serde(default = "default_player_choice")]
    pub player_type: String,

    #[serde(default = "default_refresh_interval")]
    pub refresh_interval_seconds: u64,

    #[serde(default)]
    pub start_minimized: bool,

    #[serde(default)]
    pub minimize_to_tray: bool,

    #[serde(default = "default_true")]
    pub notifications_enabled: bool,

    #[serde(default = "default_true")]
    pub sound_notifications_enabled: bool,

    #[serde(default)]
    pub custom_sound_path: String,

    #[serde(default = "default_true")]
    pub notify_on_category_change: bool,

    #[serde(default)]
    pub alert_keywords: String,

    #[serde(default)]
    pub run_on_startup: bool,

    #[serde(default)]
    pub auto_open_chat: bool,

    #[serde(default = "default_true")]
    pub show_embedded_chat: bool,

    #[serde(default)]
    pub streamlink_path: String,

    #[serde(default)]
    pub player_path: String,

    #[serde(default)]
    pub vlc_path: String,

    #[serde(default)]
    pub mpv_path: String,

    #[serde(default = "default_quality")]
    pub stream_quality: String,

    #[serde(default = "default_quality")]
    pub default_quality: String,

    #[serde(default)]
    pub extra_streamlink_args: String,

    #[serde(default)]
    pub custom_player_args: String,

    #[serde(default = "default_chat_max_messages")]
    pub chat_max_messages: usize,

    #[serde(default)]
    pub squad_view_slots: Vec<String>,

    #[serde(default = "default_true")]
    pub dark_mode: bool,

    #[serde(default = "default_true")]
    pub auto_update_on_startup: bool,

    #[serde(default = "default_volume")]
    pub volume: u8,

    #[serde(default)]
    pub muted: bool,

    #[serde(default = "default_window_width")]
    pub window_width: u32,

    #[serde(default = "default_window_height")]
    pub window_height: u32,

    #[serde(default)]
    pub window_x: Option<i32>,

    #[serde(default)]
    pub window_y: Option<i32>,

    #[serde(default)]
    pub window_maximized: bool,

    #[serde(default)]
    pub kick_token: String,

    #[serde(default)]
    pub kick_user_id: Option<i64>,

    #[serde(default)]
    pub kick_username: String,

    #[serde(default)]
    pub kick_avatar: String,

    #[serde(default)]
    pub kick_cookies: String,

    #[serde(default)]
    pub kick_xsrf: String,

    #[serde(default)]
    pub kick_user_agent: String,

    #[serde(default = "default_kick_color")]
    pub kick_chat_color: String,
}

fn default_favorites() -> Vec<String> {
    vec![
        "elwind".to_string(),
        "wtcn".to_string(),
        "pqueen".to_string(),
        "unlostv".to_string(),
        "kendinemuzisyen".to_string(),
    ]
}

fn default_player_choice() -> String {
    "internal".to_string()
}

fn default_refresh_interval() -> u64 {
    60
}

fn default_true() -> bool {
    true
}

fn default_quality() -> String {
    "best".to_string()
}

fn default_chat_max_messages() -> usize {
    500
}

fn default_volume() -> u8 {
    100
}

fn default_window_width() -> u32 {
    1340
}

fn default_window_height() -> u32 {
    820
}

fn default_kick_color() -> String {
    "#60E0B1".to_string()
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            favorites: default_favorites(),
            channel_groups: HashMap::new(),
            player_choice: default_player_choice(),
            player_type: default_player_choice(),
            refresh_interval_seconds: default_refresh_interval(),
            start_minimized: false,
            minimize_to_tray: false,
            notifications_enabled: true,
            sound_notifications_enabled: true,
            custom_sound_path: String::new(),
            notify_on_category_change: true,
            alert_keywords: String::new(),
            run_on_startup: false,
            auto_open_chat: false,
            show_embedded_chat: true,
            streamlink_path: String::new(),
            player_path: String::new(),
            vlc_path: String::new(),
            mpv_path: String::new(),
            stream_quality: default_quality(),
            default_quality: default_quality(),
            extra_streamlink_args: String::new(),
            custom_player_args: String::new(),
            chat_max_messages: default_chat_max_messages(),
            squad_view_slots: vec![String::new(), String::new(), String::new(), String::new()],
            dark_mode: true,
            auto_update_on_startup: true,
            volume: 100,
            muted: false,
            window_width: default_window_width(),
            window_height: default_window_height(),
            window_x: None,
            window_y: None,
            window_maximized: false,
            kick_token: String::new(),
            kick_user_id: None,
            kick_username: String::new(),
            kick_avatar: String::new(),
            kick_cookies: String::new(),
            kick_xsrf: String::new(),
            kick_user_agent: String::new(),
            kick_chat_color: default_kick_color(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_app_config_default_values() {
        let cfg = AppConfig::default();
        assert!(!cfg.favorites.is_empty());
        assert!(cfg.favorites.contains(&"wtcn".to_string()));
        assert!(cfg.notifications_enabled);
        assert!(cfg.auto_update_on_startup);
        assert_eq!(cfg.refresh_interval_seconds, 60);
        assert_eq!(cfg.squad_view_slots.len(), 4);
    }

    #[test]
    fn test_app_config_serde_roundtrip() {
        let mut cfg = AppConfig::default();
        cfg.favorites.push("test_streamer".to_string());
        cfg.player_type = "mpv".to_string();

        let json = serde_json::to_string(&cfg).expect("Serialization failed");
        let decoded: AppConfig = serde_json::from_str(&json).expect("Deserialization failed");

        assert_eq!(decoded.favorites, cfg.favorites);
        assert_eq!(decoded.player_type, "mpv");
    }
}
