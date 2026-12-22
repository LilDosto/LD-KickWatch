export interface ChannelCard {
  channel_name: string;
  is_live: boolean;
  title: string;
  category: string;
  viewers: number;
  verified: boolean;
  avatar_url: string;
  group_name?: string | null;
  is_playing: boolean;
  chatroom_id?: number | null;
  playback_url?: string | null;
  thumbnail_url?: string | null;
  started_at?: string | null;
}

export interface AppConfig {
  favorites: string[];
  channel_groups: Record<string, string>;
  player_choice?: string;
  player_type: 'internal' | 'vlc' | 'mpv' | 'streamlink' | string;
  default_quality: string;
  stream_quality?: string;
  refresh_interval_seconds: number;
  notifications_enabled: boolean;
  sound_enabled: boolean;
  sound_notifications_enabled?: boolean;
  custom_sound_path?: string;
  notify_categories?: string[];
  notify_on_category_change?: boolean;
  alert_keywords?: string[] | string;
  vlc_path?: string;
  mpv_path?: string;
  streamlink_path?: string;
  player_path?: string;
  custom_player_args?: string;
  extra_streamlink_args?: string;
  squad_view_slots: string[];
  dark_mode: boolean;
  auto_update_on_startup?: boolean;
  start_minimized?: boolean;
  minimize_to_tray?: boolean;
  run_on_startup?: boolean;
  auto_open_chat?: boolean;
  show_embedded_chat?: boolean;
  chat_max_messages?: number;
  volume?: number;
  muted?: boolean;
  window_width?: number;
  window_height?: number;
  window_x?: number | null;
  window_y?: number | null;
  window_maximized?: boolean;
  kick_token?: string;
  kick_user_id?: number | null;
  kick_username?: string;
  kick_avatar?: string;
  kick_cookies?: string;
  kick_xsrf?: string;
  kick_user_agent?: string;
  kick_chat_color?: string;
}

export interface ChatBadge {
  type: string;
  text?: string;
  count?: number | null;
  active?: boolean;
}

export interface ChatMessage {
  id: string;
  username: string;
  color_hex: string;
  message: string;
  raw_message: string;
  timestamp: string;
  badges?: ChatBadge[];
  user_id?: number | null;
  chatroom_id?: number;
  channel_slug?: string;
}

export interface StreamPlaybackInfo {
  channel_name: string;
  is_live: boolean;
  playback_url: string | null;
  embed_url: string;
  player_mode: 'internal' | 'external';
  player_type: string;
  title: string;
  viewers: number;
  started_at?: string | null;
}

export interface InstalledPlayerInfo {
  name: string;
  path: string | null;
  available: boolean;
}

export interface ToastMessage {
  id: string;
  type: 'success' | 'error' | 'info' | 'warning';
  title: string;
  message?: string;
  timestamp: number;
}

export interface UpdateInfo {
  version: string;
  currentVersion: string;
  body?: string;
  date?: string;
}

export interface UpdateProgress {
  status: 'idle' | 'checking' | 'available' | 'downloading' | 'installing' | 'ready' | 'error';
  downloadedBytes: number;
  totalBytes: number;
  percentage: number;
  errorMessage?: string;
}

export interface KickProfile {
  id: number;
  username: string;
  avatar_url: string;
}

export interface KickEmote {
  id: string;
  name: string;
  category?: string;
  subscribers_only?: boolean;
}

export interface HlsVariant {
  index: number;
  label: string;
  width: number;
  height: number;
  fps?: number | null;
  bandwidth: number;
  url: string;
}

export interface MpvStats {
  slot_id: string;
  latency_sec: number;
  cache_duration: number;
  fps: number;
  bitrate: number;
  is_buffering: boolean;
  is_paused: boolean;
  is_playing: boolean;
  video_height: number;
  playback_speed: number;
  error: string | null;
  dvr_mode?: 'live' | 'ram' | 'vod';
  is_timeshifted?: boolean;
  behind_live_secs?: number;
  ram_back_secs?: number;
  vod_position_secs?: number;
  vod_duration_secs?: number;
  stream_uptime_secs?: number | null;
}

export type ActiveTab = 'channels' | 'player' | 'squad' | 'settings' | 'about';
