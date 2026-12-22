use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KickCategory {
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KickLivestream {
    pub session_title: Option<String>,
    pub viewer_count: Option<i64>,
    pub categories: Option<Vec<KickCategory>>,
    pub start_time: Option<String>,
    pub created_at: Option<String>,
}

impl KickLivestream {
    pub fn normalized_started_at(&self) -> Option<String> {
        self.start_time
            .as_deref()
            .and_then(crate::services::kick_api::normalize_kick_utc_timestamp)
            .or_else(|| {
                self.created_at
                    .as_deref()
                    .and_then(crate::services::kick_api::normalize_kick_utc_timestamp)
            })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KickUser {
    pub username: Option<String>,
    pub profile_pic: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KickChatroom {
    pub id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KickChannelResponse {
    pub id: Option<i64>,
    pub slug: Option<String>,
    #[serde(default)]
    pub verified: bool,
    pub playback_url: Option<String>,
    pub user: Option<KickUser>,
    pub livestream: Option<KickLivestream>,
    pub chatroom: Option<KickChatroom>,
}
