use crate::error::AppError;
use crate::models::AppConfig;
use crate::services::{
    ConfigService, KickApiService, PlayerService, PollingService, PusherChatService,
};
use std::sync::Arc;
use tauri::AppHandle;
use tokio::sync::RwLock;

pub struct AppState {
    pub app_handle: AppHandle,
    pub config: Arc<RwLock<AppConfig>>,
    pub config_service: Arc<ConfigService>,
    pub api: Arc<KickApiService>,
    pub player: Arc<PlayerService>,
    pub polling: Arc<PollingService>,
    pub chat: Arc<PusherChatService>,
    pub active_stream: Arc<RwLock<Option<String>>>,
}

impl AppState {
    pub fn new(app_handle: AppHandle) -> Result<Self, AppError> {
        let config_service = Arc::new(ConfigService::new()?);
        let initial_config = config_service.load();
        let config = Arc::new(RwLock::new(initial_config));

        let api = Arc::new(KickApiService::new()?);
        let player = Arc::new(PlayerService::new());
        let polling = Arc::new(PollingService::new(
            app_handle.clone(),
            api.clone(),
            config.clone(),
            config_service.clone(),
        ));
        let chat = Arc::new(PusherChatService::new(app_handle.clone()));
        let active_stream = Arc::new(RwLock::new(None));

        Ok(Self {
            app_handle,
            config,
            config_service,
            api,
            player,
            polling,
            chat,
            active_stream,
        })
    }
}
