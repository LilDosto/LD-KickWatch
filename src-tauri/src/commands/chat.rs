use crate::error::AppError;
use crate::state::AppState;
use tauri::State;

#[tauri::command]
pub async fn connect_chat(
    channel_name: String,
    chatroom_id: Option<i64>,
    state: State<'_, AppState>,
) -> Result<i64, AppError> {
    let clean = channel_name
        .trim()
        .trim_start_matches('@')
        .trim_start_matches("https://kick.com/")
        .trim_start_matches("http://kick.com/")
        .trim_start_matches("kick.com/")
        .trim_end_matches('/')
        .to_lowercase();

    if clean.is_empty() {
        return Err(AppError::InvalidInput("Kanal adı belirtilmedi".to_string()));
    }

    let target_room_id = match chatroom_id {
        Some(id) if id > 0 => id,
        _ => {
            let channel_data = state.api.get_channel(&clean).await?;
            channel_data.chatroom.and_then(|c| c.id).ok_or_else(|| {
                AppError::General(format!(
                    "'{}' kanalına ait sohbet odası ID'si bulunamadı",
                    clean
                ))
            })?
        }
    };

    state.chat.connect(&clean, target_room_id).await?;

    Ok(target_room_id)
}

#[tauri::command]
pub async fn disconnect_chat(state: State<'_, AppState>) -> Result<(), AppError> {
    state.chat.disconnect().await;
    Ok(())
}

#[tauri::command]
pub async fn get_chat_status(
    state: State<'_, AppState>,
) -> Result<Option<(String, i64)>, AppError> {
    Ok(state.chat.get_current_channel().await)
}
