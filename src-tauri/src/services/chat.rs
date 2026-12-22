use crate::error::AppError;
use crate::models::ChatMessage;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, Mutex};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

struct ActiveChatSession {
    session_id: u64,
    chatroom_id: i64,
    join_handle: JoinHandle<()>,
    ctrl_tx: mpsc::UnboundedSender<String>,
}

pub struct PusherChatService {
    pub app_handle: AppHandle,
    session_counter: Arc<AtomicU64>,
    current_channel: Arc<Mutex<Option<(String, i64)>>>,
    active_session: Arc<Mutex<Option<ActiveChatSession>>>,
}

impl PusherChatService {
    pub fn new(app_handle: AppHandle) -> Self {
        Self {
            app_handle,
            session_counter: Arc::new(AtomicU64::new(0)),
            current_channel: Arc::new(Mutex::new(None)),
            active_session: Arc::new(Mutex::new(None)),
        }
    }

    pub async fn connect(&self, channel_name: &str, chatroom_id: i64) -> Result<(), AppError> {
        self.disconnect().await;

        let channel_name = channel_name.trim().trim_start_matches('@').to_lowercase();
        let session_id = self.session_counter.fetch_add(1, Ordering::SeqCst) + 1;

        {
            let mut cur = self.current_channel.lock().await;
            *cur = Some((channel_name.clone(), chatroom_id));
        }

        let session_counter = Arc::clone(&self.session_counter);
        let app_handle = self.app_handle.clone();
        let (ctrl_tx, mut ctrl_rx) = mpsc::unbounded_channel::<String>();
        let slug_owned = channel_name.clone();

        let join_handle = tauri::async_runtime::spawn(async move {
            let mut reconnect_attempt: u32 = 0;

            while session_counter.load(Ordering::SeqCst) == session_id {
                let ws_url = "wss://ws-us2.pusher.com/app/34bf7a0ff419a2a775b9?protocol=7&client=js&version=8.4.0&flash=false";

                match connect_async(ws_url).await {
                    Ok((ws_stream, _)) => {
                        if session_counter.load(Ordering::SeqCst) != session_id {
                            break;
                        }

                        reconnect_attempt = 0;
                        let _ = app_handle.emit("chat-connection-state", true);

                        let (mut write, mut read) = ws_stream.split();
                        let mut ping_interval = tokio::time::interval(Duration::from_secs(30));
                        ping_interval.tick().await;

                        while session_counter.load(Ordering::SeqCst) == session_id {
                            tokio::select! {
                                Some(unsub_payload) = ctrl_rx.recv() => {
                                    let _ = write.send(Message::Text(unsub_payload.into())).await;
                                    let _ = write.send(Message::Close(None)).await;
                                    return;
                                }
                                _ = ping_interval.tick() => {
                                    let ping_msg = json!({
                                        "event": "pusher:ping",
                                        "data": {}
                                    });
                                    if let Err(e) = write.send(Message::Text(ping_msg.to_string().into())).await {
                                        log::warn!("Pusher ping iletim hatası: {}", e);
                                        break;
                                    }
                                }
                                msg = read.next() => {
                                    if session_counter.load(Ordering::SeqCst) != session_id {
                                        let unsub = json!({
                                            "event": "pusher:unsubscribe",
                                            "data": { "channel": format!("chatrooms.{}.v2", chatroom_id) }
                                        });
                                        let _ = write.send(Message::Text(unsub.to_string().into())).await;
                                        let _ = write.send(Message::Close(None)).await;
                                        return;
                                    }

                                    match msg {
                                        Some(Ok(Message::Text(text))) => {
                                            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                                                let event = v.get("event").and_then(|e| e.as_str()).unwrap_or("");

                                                if event == "pusher:connection_established" {
                                                    let sub_payload = json!({
                                                        "event": "pusher:subscribe",
                                                        "data": {
                                                            "auth": "",
                                                            "channel": format!("chatrooms.{}.v2", chatroom_id)
                                                        }
                                                    });
                                                    let _ = write.send(Message::Text(sub_payload.to_string().into())).await;
                                                } else if event == "pusher:ping" {
                                                    let pong = json!({
                                                        "event": "pusher:pong",
                                                        "data": {}
                                                    });
                                                    let _ = write.send(Message::Text(pong.to_string().into())).await;
                                                } else if event == "App\\Events\\ChatMessageEvent" || event == "ChatMessageEvent" {
                                                    if session_counter.load(Ordering::SeqCst) != session_id {
                                                        return;
                                                    }
                                                    if let Some(data_str) = v.get("data").and_then(|d| d.as_str()) {
                                                        if let Ok(inner) = serde_json::from_str::<Value>(data_str) {
                                                            let raw_content = inner.get("content").and_then(|c| c.as_str()).unwrap_or("").to_string();
                                                            let content = raw_content.clone();

                                                            let sender = inner.get("sender");
                                                            let username = sender
                                                                .and_then(|s| s.get("username"))
                                                                .and_then(|u| u.as_str())
                                                                .unwrap_or("?")
                                                                .to_string();

                                                            let color_hex = sender
                                                                .and_then(|s| s.get("identity"))
                                                                .and_then(|i| i.get("color"))
                                                                .and_then(|c| c.as_str())
                                                                .unwrap_or("#60E0B1")
                                                                .to_string();

                                                            let user_id = sender
                                                                .and_then(|s| s.get("id"))
                                                                .and_then(|i| i.as_i64());

                                                            let badges = badges_from_sender(sender);
                                                            let msg_id = inner
                                                                .get("id")
                                                                .and_then(|i| i.as_str())
                                                                .map(|s| s.to_string())
                                                                .unwrap_or_else(|| chrono::Local::now().timestamp_millis().to_string());

                                                            let time_str = chrono::Local::now().format("%H:%M").to_string();

                                                            let chat_msg = ChatMessage {
                                                                id: msg_id,
                                                                username,
                                                                color_hex,
                                                                message: content,
                                                                raw_message: raw_content,
                                                                timestamp: time_str,
                                                                badges,
                                                                user_id,
                                                                chatroom_id,
                                                                channel_slug: slug_owned.clone(),
                                                            };

                                                            if session_counter.load(Ordering::SeqCst) == session_id {
                                                                let _ = app_handle.emit("chat-message", &chat_msg);
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        Some(Ok(Message::Close(_))) | None => {
                                            break;
                                        }
                                        Some(Err(e)) => {
                                            log::warn!("Pusher okuma hatası: {}", e);
                                            break;
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                    }
                    Err(e) => {
                        log::warn!("Pusher bağlantı hatası: {}", e);
                    }
                }

                if session_counter.load(Ordering::SeqCst) != session_id {
                    break;
                }

                let _ = app_handle.emit("chat-connection-state", false);

                reconnect_attempt = reconnect_attempt.saturating_add(1);
                let delay_secs = (2u64.pow(reconnect_attempt.min(5))).min(30);
                tokio::time::sleep(Duration::from_secs(delay_secs)).await;
            }
        });

        let mut slot = self.active_session.lock().await;
        *slot = Some(ActiveChatSession {
            session_id,
            chatroom_id,
            join_handle,
            ctrl_tx,
        });

        Ok(())
    }

    pub async fn disconnect(&self) {
        self.session_counter.fetch_add(1, Ordering::SeqCst);

        if let Some(prev) = self.active_session.lock().await.take() {
            let unsub = json!({
                "event": "pusher:unsubscribe",
                "data": { "channel": format!("chatrooms.{}.v2", prev.chatroom_id) }
            });
            let _ = prev.ctrl_tx.send(unsub.to_string());
            let _ = prev.session_id;
            prev.join_handle.abort();
        }

        let mut cur = self.current_channel.lock().await;
        *cur = None;
        let _ = self.app_handle.emit("chat-connection-state", false);
    }

    pub async fn get_current_channel(&self) -> Option<(String, i64)> {
        let cur = self.current_channel.lock().await;
        cur.clone()
    }
}

/// Extracts chat badges from a Pusher `sender` object. Kick has shipped both
/// `sender.identity.badges` and `sender.badges` over time, so both are checked.
pub fn badges_from_sender(sender: Option<&Value>) -> Vec<crate::models::ChatBadge> {
    let Some(sender) = sender else {
        return Vec::new();
    };

    let badges = sender
        .get("identity")
        .and_then(|identity| identity.get("badges"))
        .and_then(|badges| badges.as_array())
        .or_else(|| sender.get("badges").and_then(|badges| badges.as_array()));

    badges
        .map(|items| {
            items
                .iter()
                .filter_map(|badge| {
                    let badge_type = badge.get("type").and_then(|t| t.as_str())?.to_string();
                    Some(crate::models::ChatBadge {
                        badge_type,
                        text: badge
                            .get("text")
                            .and_then(|t| t.as_str())
                            .unwrap_or("")
                            .to_string(),
                        count: badge.get("count").and_then(|c| c.as_i64()),
                        active: badge.get("active").and_then(|a| a.as_bool()).unwrap_or(true),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}
