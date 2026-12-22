import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import type {
  AppConfig,
  ChannelCard,
  ChatMessage,
  HlsVariant,
  InstalledPlayerInfo,
  KickEmote,
  KickProfile,
  MpvStats,
  StreamPlaybackInfo,
} from '../types';

export const tauriApi = {
  // Channels
  async getChannels(): Promise<ChannelCard[]> {
    return invoke<ChannelCard[]>('get_channels');
  },

  async addChannel(channelName: string, groupName?: string): Promise<ChannelCard[]> {
    return invoke<ChannelCard[]>('add_channel', {
      channelName,
      groupName: groupName || null,
    });
  },

  async removeChannel(channelName: string): Promise<ChannelCard[]> {
    return invoke<ChannelCard[]>('remove_channel', { channelName });
  },

  async setChannelGroup(channelName: string, groupName?: string): Promise<void> {
    return invoke<void>('set_channel_group', {
      channelName,
      groupName: groupName || null,
    });
  },

  async refreshChannels(): Promise<ChannelCard[]> {
    return invoke<ChannelCard[]>('refresh_channels');
  },

  async importChannels(rawInput: string): Promise<number> {
    return invoke<number>('import_channels', { rawInput });
  },

  async exportChannels(): Promise<string> {
    return invoke<string>('export_channels');
  },

  async getTopTrChannels(): Promise<ChannelCard[]> {
    return invoke<ChannelCard[]>('get_top_tr_channels');
  },

  async getSmallTrChannels(): Promise<ChannelCard[]> {
    return invoke<ChannelCard[]>('get_small_tr_channels');
  },

  // Player
  async detectInstalledPlayers(): Promise<InstalledPlayerInfo[]> {
    return invoke<InstalledPlayerInfo[]>('detect_installed_players');
  },

  async playStream(
    channelName: string,
    quality?: string,
    forceExternal?: boolean
  ): Promise<StreamPlaybackInfo> {
    return invoke<StreamPlaybackInfo>('play_stream', {
      channelName,
      quality: quality || null,
      forceExternal: forceExternal !== undefined ? forceExternal : null,
    });
  },

  async stopStream(channelName?: string): Promise<void> {
    return invoke<void>('stop_stream', {
      channelName: channelName || null,
    });
  },

  async getStreamInfo(channelName: string): Promise<StreamPlaybackInfo> {
    return invoke<StreamPlaybackInfo>('get_stream_info', { channelName });
  },

  async getHlsVariants(masterUrl: string): Promise<HlsVariant[]> {
    return invoke<HlsVariant[]>('get_hls_variants', { masterUrl });
  },

  // Native libmpv Player
  async mpvLoadStream(
    url: string,
    headers?: Record<string, string>,
    slotId?: string
  ): Promise<void> {
    return invoke<void>('mpv_load_stream', {
      url,
      headers: headers ?? null,
      slotId: slotId ?? null,
    });
  },

  async mpvSetBounds(
    x: number,
    y: number,
    width: number,
    height: number,
    scaleFactor: number,
    slotId?: string,
    aboveParent?: boolean
  ): Promise<void> {
    return invoke<void>('mpv_set_bounds', {
      x,
      y,
      width,
      height,
      scaleFactor,
      slotId: slotId ?? null,
      aboveParent: aboveParent ?? null,
    });
  },

  async mpvSetVisible(
    visible: boolean,
    slotId?: string,
    aboveParent?: boolean
  ): Promise<void> {
    return invoke<void>('mpv_set_visible', {
      visible,
      slotId: slotId ?? null,
      aboveParent: aboveParent ?? null,
    });
  },

  async mpvSetPause(paused: boolean, slotId?: string): Promise<void> {
    return invoke<void>('mpv_set_pause', {
      paused,
      slotId: slotId ?? null,
    });
  },

  async mpvSetVolume(volume: number, slotId?: string): Promise<void> {
    return invoke<void>('mpv_set_volume', {
      volume,
      slotId: slotId ?? null,
    });
  },

  async mpvSetMute(muted: boolean, slotId?: string): Promise<void> {
    return invoke<void>('mpv_set_mute', {
      muted,
      slotId: slotId ?? null,
    });
  },

  async mpvSeekLive(slotId?: string): Promise<void> {
    return invoke<void>('mpv_seek_live', {
      slotId: slotId ?? null,
    });
  },

  async mpvSeekRelative(deltaSecs: number, slotId?: string): Promise<void> {
    return invoke<void>('mpv_seek_relative', {
      deltaSecs,
      slotId: slotId ?? null,
    });
  },

  async mpvSeekBehindLive(behindSecs: number, slotId?: string): Promise<void> {
    return invoke<void>('mpv_seek_behind_live', {
      behindSecs,
      slotId: slotId ?? null,
    });
  },

  async mpvLoadVodDvr(
    channelName: string,
    targetSecs: number,
    preferredHeight?: number | null,
    slotId?: string
  ): Promise<void> {
    return invoke<void>('mpv_load_vod_dvr', {
      channelName,
      targetSecs,
      preferredHeight: preferredHeight ?? null,
      slotId: slotId ?? null,
    });
  },

  async mpvUpdateLiveUrl(url: string, slotId?: string): Promise<void> {
    return invoke<void>('mpv_update_live_url', {
      url,
      slotId: slotId ?? null,
    });
  },

  async mpvStop(slotId?: string): Promise<void> {
    return invoke<void>('mpv_stop', {
      slotId: slotId ?? null,
    });
  },

  async mpvStopAll(): Promise<void> {
    return invoke<void>('mpv_stop_all');
  },

  // Chat
  async connectChat(channelName: string, chatroomId?: number): Promise<number> {
    return invoke<number>('connect_chat', {
      channelName,
      chatroomId: chatroomId || null,
    });
  },

  async disconnectChat(): Promise<void> {
    return invoke<void>('disconnect_chat');
  },

  async getChatStatus(): Promise<[string, number] | null> {
    return invoke<[string, number] | null>('get_chat_status');
  },

  // Config & System
  async getConfig(): Promise<AppConfig> {
    return invoke<AppConfig>('get_config');
  },

  async updateConfig(newConfig: AppConfig): Promise<AppConfig> {
    return invoke<AppConfig>('update_config', { newConfig });
  },

  async playTestSound(customSoundPath?: string, isAlert?: boolean): Promise<void> {
    return invoke<void>('play_test_sound', {
      customSoundPath: customSoundPath || null,
      isAlert: isAlert || false,
    });
  },

  async createDesktopShortcut(): Promise<string> {
    return invoke<string>('create_desktop_shortcut');
  },

  async openLogsDir(): Promise<string> {
    return invoke<string>('open_logs_dir');
  },

  async getRecentLogs(): Promise<string[]> {
    return invoke<string[]>('get_recent_logs');
  },

  async clearLogs(): Promise<void> {
    return invoke<void>('clear_logs');
  },

  async resetConfig(): Promise<AppConfig> {
    return invoke<AppConfig>('reset_config');
  },

  // Window Controls
  async minimizeWindow(): Promise<void> {
    const appWindow = getCurrentWindow();
    await appWindow.minimize();
  },

  async toggleMaximize(): Promise<boolean> {
    const appWindow = getCurrentWindow();
    const isMax = await appWindow.isMaximized();
    if (isMax) {
      await appWindow.unmaximize();
      return false;
    } else {
      await appWindow.maximize();
      return true;
    }
  },

  async isWindowMaximized(): Promise<boolean> {
    const appWindow = getCurrentWindow();
    return appWindow.isMaximized();
  },

  async closeWindow(): Promise<void> {
    const appWindow = getCurrentWindow();
    await appWindow.close();
  },

  async startDragging(): Promise<void> {
    const appWindow = getCurrentWindow();
    await appWindow.startDragging();
  },

  /** App-level fullscreen: keeps sidebar/chat usable instead of isolating the video */
  async isAppFullscreen(): Promise<boolean> {
    const appWindow = getCurrentWindow();
    return appWindow.isFullscreen();
  },

  async setAppFullscreen(fullscreen: boolean): Promise<void> {
    const appWindow = getCurrentWindow();
    await appWindow.setFullscreen(fullscreen);
  },

  // Events Listeners
  onChannelsLiveReady(callback: (channels: ChannelCard[]) => void): Promise<UnlistenFn> {
    return listen<ChannelCard[]>('channels:live-ready', (event) => callback(event.payload));
  },

  onChannelsUpdated(callback: (channels: ChannelCard[]) => void): Promise<UnlistenFn> {
    return listen<ChannelCard[]>('channels-updated', (event) => callback(event.payload));
  },

  onLiveStatusChanged(
    callback: (data: { channel_name: string; is_live: boolean; title: string; category: string; viewers: number }) => void
  ): Promise<UnlistenFn> {
    return listen('channel-live-status-changed', (event) => callback(event.payload as any));
  },

  onChatMessage(callback: (msg: ChatMessage) => void): Promise<UnlistenFn> {
    return listen<ChatMessage>('chat-message', (event) => callback(event.payload));
  },

  onChatConnectionState(callback: (connected: boolean) => void): Promise<UnlistenFn> {
    return listen<boolean>('chat-connection-state', (event) => callback(event.payload));
  },

  onStreamPlaybackChanged(callback: (info: StreamPlaybackInfo) => void): Promise<UnlistenFn> {
    return listen<StreamPlaybackInfo>('stream-playback-changed', (event) => callback(event.payload));
  },

  onStreamStopped(callback: () => void): Promise<UnlistenFn> {
    return listen('stream-stopped', () => callback());
  },

  /** Tray menu "Bildirimleri Sessize Al" toggle */
  onNotificationsChanged(callback: (enabled: boolean) => void): Promise<UnlistenFn> {
    return listen<boolean>('notifications-changed', (event) => callback(event.payload));
  },

  onMpvStats(callback: (stats: MpvStats) => void): Promise<UnlistenFn> {
    return listen<MpvStats>('mpv:stats', (event) => callback(event.payload));
  },

  onWindowDpiChanged(callback: (scaleFactor: number) => void): Promise<UnlistenFn> {
    return listen<number>('window-dpi-changed', (event) => callback(event.payload));
  },

  // Kick account
  async kickOpenLogin(): Promise<void> {
    return invoke<void>('kick_open_login');
  },

  async kickProfile(): Promise<KickProfile | null> {
    return invoke<KickProfile | null>('kick_auth_profile');
  },

  async kickManualToken(token: string): Promise<KickProfile> {
    return invoke<KickProfile>('kick_manual_token', { token });
  },

  async kickLogout(): Promise<void> {
    return invoke<void>('kick_logout');
  },

  async kickSyncFollowed(): Promise<number> {
    return invoke<number>('kick_sync_followed');
  },

  async kickSendMessage(
    chatroomId: number,
    content: string,
    reply?: { id: string; content: string; senderId: string; senderUsername: string } | null
  ): Promise<{ ok: boolean; message: string }> {
    return invoke('kick_send_message', {
      chatroomId,
      content,
      reply: reply
        ? {
            id: reply.id,
            content: reply.content,
            senderId: reply.senderId,
            senderUsername: reply.senderUsername,
          }
        : null,
    });
  },

  async kickChannelEmotes(channelSlug: string): Promise<KickEmote[]> {
    return invoke<KickEmote[]>('kick_channel_emotes', { channelSlug });
  },

  async kickFollowChannel(
    channelSlug: string,
    follow: boolean
  ): Promise<{ status: 'done' | 'window_opened'; following: boolean }> {
    return invoke<{ status: 'done' | 'window_opened'; following: boolean }>(
      'kick_follow_channel',
      { channelSlug, follow }
    );
  },

  async kickFollowState(channelSlug: string): Promise<boolean> {
    return invoke<boolean>('kick_follow_state', { channelSlug });
  },

  onKickFollowChanged(
    callback: (payload: { channel_slug: string; following: boolean }) => void
  ): Promise<UnlistenFn> {
    return listen<{ channel_slug: string; following: boolean }>('kick-follow-changed', (event) =>
      callback(event.payload)
    );
  },

  /** Emote image as a `data:` URL (curl + in-memory cache in Rust) */
  async fetchEmoteImage(emoteId: string): Promise<string> {
    return invoke<string>('fetch_emote_image', { emoteId });
  },

  async kickFormatMessage(content: string, emotes: KickEmote[]): Promise<string> {
    return invoke<string>('kick_format_message', { content, emotes });
  },

  onKickAuthChanged(callback: (profile: KickProfile | null) => void): Promise<UnlistenFn> {
    return listen<KickProfile | null>('kick-auth-changed', (event) => callback(event.payload));
  },
};
