use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ChatBadge {
    #[serde(rename = "type")]
    pub badge_type: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub count: Option<i64>,
    #[serde(default)]
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: String,
    pub username: String,
    pub color_hex: String,
    pub message: String,
    pub raw_message: String,
    pub timestamp: String,
    #[serde(default)]
    pub badges: Vec<ChatBadge>,
    #[serde(default)]
    pub user_id: Option<i64>,
    #[serde(default)]
    pub chatroom_id: i64,
    #[serde(default)]
    pub channel_slug: String,
}
