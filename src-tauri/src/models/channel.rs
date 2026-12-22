use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChannelCard {
    pub channel_name: String,
    pub is_live: bool,
    pub title: String,
    pub category: String,
    pub viewers: i64,
    pub verified: bool,
    pub avatar_url: String,
    pub group_name: Option<String>,
    pub is_playing: bool,
    pub chatroom_id: Option<i64>,
    pub playback_url: Option<String>,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
    #[serde(default)]
    pub started_at: Option<String>,
}

impl ChannelCard {
    pub fn new_offline(name: String, group_name: Option<String>) -> Self {
        Self {
            channel_name: name,
            is_live: false,
            title: String::new(),
            category: String::new(),
            viewers: 0,
            verified: false,
            avatar_url: String::new(),
            group_name,
            is_playing: false,
            chatroom_id: None,
            playback_url: None,
            thumbnail_url: None,
            started_at: None,
        }
    }
}
