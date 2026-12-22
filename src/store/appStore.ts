import { create } from 'zustand';
import { tauriApi } from '../lib/tauri';
import { checkAvailableUpdate, downloadAndApplyUpdate, closeCachedUpdate } from '../lib/updater';
import type {
  ActiveTab,
  AppConfig,
  ChannelCard,
  ChatMessage,
  KickEmote,
  KickProfile,
  StreamPlaybackInfo,
  ToastMessage,
  UpdateInfo,
  UpdateProgress,
} from '../types';

interface AppStoreState {
  // Navigation & UI
  activeTab: ActiveTab;
  setActiveTab: (tab: ActiveTab) => void;
  isLiveDrawerOpen: boolean;
  toggleLiveDrawer: (open?: boolean) => void;
  isChatDrawerOpen: boolean;
  toggleChatDrawer: (open?: boolean) => void;
  isFullscreen: boolean;
  setFullscreen: (fullscreen: boolean) => Promise<void>;
  toggleFullscreen: () => Promise<void>;

  // Channels & Filters
  channels: ChannelCard[];
  topTrChannels: ChannelCard[];
  smallTrChannels: ChannelCard[];
  isLoadingTopTr: boolean;
  isLoadingSmallTr: boolean;
  isLoadingChannels: boolean;
  searchQuery: string;
  setSearchQuery: (q: string) => void;
  selectedGroup: string;
  setSelectedGroup: (grp: string) => void;
  loadChannels: () => Promise<void>;
  loadTopTrChannels: () => Promise<void>;
  loadSmallTrChannels: () => Promise<void>;
  refreshChannels: () => Promise<void>;
  addChannel: (name: string, group?: string) => Promise<boolean>;
  removeChannel: (name: string) => Promise<void>;
  setChannelGroup: (name: string, group?: string) => Promise<void>;
  importChannels: (rawInput: string) => Promise<number>;
  exportChannels: () => Promise<string>;

  // Playback
  activeChannel: ChannelCard | null;
  activeStream: StreamPlaybackInfo | null;
  isPlaying: boolean;
  isLoadingPlayback: boolean;
  /** 0-100, persisted into config.json so it survives restarts */
  volume: number;
  muted: boolean;
  setVolume: (volume: number) => void;
  setMuted: (muted: boolean) => void;
  playChannel: (channel: ChannelCard, forceExternal?: boolean) => Promise<void>;
  stopPlayback: () => Promise<void>;

  // Multi-stream (Squad View)
  squadSlots: string[];
  activeSquadAudioIndex: number;
  setSquadSlot: (index: number, channelName: string) => void;
  clearSquadSlot: (index: number) => void;
  setActiveSquadAudioIndex: (index: number) => void;

  // Chat
  chatMessages: ChatMessage[];
  isChatConnected: boolean;
  activeChatChannel: string | null;
  activeChatroomId: number | null;
  connectChat: (channelName: string, chatroomId?: number) => Promise<void>;
  disconnectChat: () => Promise<void>;
  addChatMessage: (msg: ChatMessage) => void;
  addOptimisticMessage: (username: string, content: string) => void;
  clearChat: () => void;

  // Config
  config: AppConfig | null;
  loadConfig: () => Promise<void>;
  saveConfig: (cfg: AppConfig) => Promise<void>;
  /** Mirrors the tray menu "Bildirimleri Sessize Al" toggle into the UI */
  applyNotificationsEnabled: (enabled: boolean) => void;

  // Kick account (optional: guest mode keeps everything working)
  kickProfile: KickProfile | null;
  kickEmotes: KickEmote[];
  kickBusy: boolean;
  loadKickProfile: () => Promise<void>;
  openKickLogin: () => Promise<void>;
  logoutKick: () => Promise<void>;
  syncKickFollows: () => Promise<void>;
  followChannel: (
    channelSlug: string,
    follow: boolean,
    groupName?: string
  ) => Promise<'done' | 'window_opened' | 'error'>;
  setKickProfile: (profile: KickProfile | null) => void;
  loadKickEmotes: (channelSlug: string) => Promise<void>;
  kickChatColor: string;
  setKickChatColor: (color: string) => void;

  // Toasts
  toasts: ToastMessage[];
  addToast: (toast: Omit<ToastMessage, 'id' | 'timestamp'>) => void;
  removeToast: (id: string) => void;

  // OTA Updater
  updateInfo: UpdateInfo | null;
  updateProgress: UpdateProgress;
  isUpdateModalOpen: boolean;
  isUpdateBannerVisible: boolean;
  setIsUpdateModalOpen: (open: boolean) => void;
  dismissUpdateBanner: () => void;
  checkForUpdates: (manual?: boolean) => Promise<void>;
  startUpdateInstall: () => Promise<void>;
  dismissUpdateModal: () => void;
}

export const useAppStore = create<AppStoreState>((set, get) => ({
  // Navigation & UI
  activeTab: 'channels',
  setActiveTab: (tab) => {
    const prev = get().activeTab;
    if (tab === 'squad' && get().isPlaying && get().activeStream?.player_mode !== 'external') {
      void tauriApi.mpvSetVisible(false, 'main').catch(() => {});
      void tauriApi.mpvStop('main').catch(() => {});
      void get().disconnectChat();
      set({
        isPlaying: false,
        activeStream: null,
        activeChannel: null,
        isChatDrawerOpen: false,
      });
    } else if (prev === 'squad' && tab !== 'squad') {
      for (let i = 0; i < 4; i++) {
        void tauriApi.mpvSetVisible(false, `squad-${i}`).catch(() => {});
        void tauriApi.mpvStop(`squad-${i}`).catch(() => {});
      }
    }
    if (prev === 'player' && tab !== 'player' && get().isFullscreen) {
      void get().setFullscreen(false);
    }
    set({ activeTab: tab });
  },
  isLiveDrawerOpen: true,
  toggleLiveDrawer: (open) =>
    set((s) => ({
      isLiveDrawerOpen: open !== undefined ? open : !s.isLiveDrawerOpen,
    })),
  isChatDrawerOpen: false,
  toggleChatDrawer: (open) =>
    set((s) => ({
      isChatDrawerOpen: open !== undefined ? open : !s.isChatDrawerOpen,
    })),
  isFullscreen: false,
  setFullscreen: async (fullscreen) => {
    try {
      await tauriApi.setAppFullscreen(fullscreen);
      set({ isFullscreen: fullscreen });
    } catch {
      /* keep current UI state if OS rejects fullscreen */
    }
  },
  toggleFullscreen: async () => {
    const next = !get().isFullscreen;
    await get().setFullscreen(next);
  },

  // Channels & Filters
  channels: [],
  topTrChannels: [],
  smallTrChannels: [],
  isLoadingTopTr: false,
  isLoadingSmallTr: false,
  isLoadingChannels: false,
  searchQuery: '',
  setSearchQuery: (searchQuery) => set({ searchQuery }),
  // Live-first: the app opens on the "Canlıda" pill so only running streams show.
  selectedGroup: 'LIVE',
  setSelectedGroup: (selectedGroup) => set({ selectedGroup }),

  loadTopTrChannels: async () => {
    try {
      set({ isLoadingTopTr: true });
      const top = await tauriApi.getTopTrChannels();
      set({ topTrChannels: top });
    } catch {
      /* keep previous top TR snapshot on transient network errors */
    } finally {
      set({ isLoadingTopTr: false });
    }
  },

  loadSmallTrChannels: async () => {
    try {
      set({ isLoadingSmallTr: true });
      const small = await tauriApi.getSmallTrChannels();
      set({ smallTrChannels: small });
    } catch {
      /* keep previous 5-30 viewer support snapshot on transient network errors */
    } finally {
      set({ isLoadingSmallTr: false });
    }
  },

  loadChannels: async () => {
    try {
      const cards = await tauriApi.getChannels();
      set({ channels: cards, isLoadingChannels: false });
      // Silently revalidate in background (Stale-While-Revalidate)
      const refreshed = await tauriApi.refreshChannels();
      set({ channels: refreshed, isLoadingChannels: false });
    } catch (err: any) {
      get().addToast({
        type: 'error',
        title: 'Kanallar Yüklenemedi',
        message: err?.toString() || 'Bilinmeyen hata oluştu',
      });
    } finally {
      set({ isLoadingChannels: false });
    }
  },

  refreshChannels: async () => {
    try {
      set({ isLoadingChannels: true });
      void get().loadTopTrChannels();
      void get().loadSmallTrChannels();
      const refreshed = await tauriApi.refreshChannels();
      set({ channels: refreshed });
      get().addToast({
        type: 'success',
        title: 'Güncellendi',
        message: `${refreshed.length} kanal durumu yenilendi`,
      });
    } catch (err: any) {
      get().addToast({
        type: 'error',
        title: 'Yenileme Hatası',
        message: err?.toString() || 'Yenileme başarısız',
      });
    } finally {
      set({ isLoadingChannels: false });
    }
  },

  addChannel: async (name: string, group?: string) => {
    try {
      const cards = await tauriApi.addChannel(name, group);
      set({ channels: cards });
      get().addToast({
        type: 'success',
        title: 'Kanal Eklendi',
        message: `${name} takip listenize başarıyla eklendi`,
      });
      return true;
    } catch (err: any) {
      get().addToast({
        type: 'error',
        title: 'Kanal Eklenemedi',
        message: err?.toString() || 'Eklenirken hata oluştu',
      });
      return false;
    }
  },

  removeChannel: async (name: string) => {
    try {
      const cards = await tauriApi.removeChannel(name);
      set({ channels: cards });
      if (get().activeChannel?.channel_name.toLowerCase() === name.toLowerCase()) {
        void tauriApi.mpvSetVisible(false, 'main').catch(() => {});
        void tauriApi.mpvStop('main').catch(() => {});
        void get().disconnectChat();
        set({
          activeChannel: null,
          activeStream: null,
          isPlaying: false,
          isChatDrawerOpen: false,
        });
      }
      get().addToast({
        type: 'info',
        title: 'Kanal Kaldırıldı',
        message: `${name} listeden çıkarıldı`,
      });
    } catch (err: any) {
      get().addToast({
        type: 'error',
        title: 'Hata',
        message: err?.toString() || 'Kanal kaldırılamadı',
      });
    }
  },

  setChannelGroup: async (name: string, group?: string) => {
    try {
      await tauriApi.setChannelGroup(name, group);
      set((s) => ({
        channels: s.channels.map((c) =>
          c.channel_name.toLowerCase() === name.toLowerCase()
            ? { ...c, group_name: group || null }
            : c
        ),
      }));
    } catch (err: any) {
      get().addToast({
        type: 'error',
        title: 'Grup Güncellenemedi',
        message: err?.toString(),
      });
    }
  },

  importChannels: async (rawInput: string) => {
    try {
      const count = await tauriApi.importChannels(rawInput);
      const refreshed = await tauriApi.refreshChannels();
      set({ channels: refreshed });
      get().addToast({
        type: 'success',
        title: 'İçe Aktarma Tamamlandı',
        message: `${count} yeni kanal eklendi`,
      });
      return count;
    } catch (err: any) {
      get().addToast({
        type: 'error',
        title: 'İçe Aktarma Hatası',
        message: err?.toString(),
      });
      return 0;
    }
  },

  exportChannels: async () => {
    return tauriApi.exportChannels();
  },

  // Playback
  activeChannel: null,
  activeStream: null,
  isPlaying: false,
  isLoadingPlayback: false,
  volume: 100,
  muted: false,

  setVolume: (volume) => {
    const clamped = Math.max(0, Math.min(100, Math.round(volume)));
    set({ volume: clamped, muted: clamped === 0 });
    scheduleAudioSave(get);
  },

  setMuted: (muted) => {
    set({ muted });
    scheduleAudioSave(get);
  },

  playChannel: async (channel: ChannelCard, forceExternal?: boolean) => {
    const reqId = ++playRequestSeq;
    const cleanSlug = channel.channel_name.trim().toLowerCase();
    const useInternal =
      forceExternal !== true && (get().config?.player_type || 'internal').toLowerCase() === 'internal';

    try {
      if (useInternal && get().activeTab === 'squad') {
        for (let i = 0; i < 4; i++) {
          const squadSlotId = `squad-${i}`;
          void tauriApi.mpvSetVisible(false, squadSlotId).catch(() => {});
          void tauriApi.mpvStop(squadSlotId).catch(() => {});
        }
      }

      seenMessageIds.clear();
      pendingOptimistic.length = 0;
      set({
        isLoadingPlayback: true,
        activeChannel: channel,
        activeStream: null,
        isPlaying: useInternal,
        activeTab: useInternal ? 'player' : get().activeTab,
        chatMessages: [],
        activeChatChannel: cleanSlug,
        activeChatroomId: channel.chatroom_id ?? null,
        isChatConnected: false,
        isChatDrawerOpen: useInternal ? true : get().isChatDrawerOpen,
      });

      void get().connectChat(cleanSlug, channel.chatroom_id || undefined);

      const streamInfo = await tauriApi.playStream(
        channel.channel_name,
        undefined,
        forceExternal
      );

      if (reqId !== playRequestSeq) return;

      set((state) => ({
        activeStream: streamInfo,
        isPlaying: true,
        activeChannel:
          streamInfo.started_at &&
          state.activeChannel &&
          state.activeChannel.channel_name.toLowerCase() ===
            channel.channel_name.toLowerCase()
            ? { ...state.activeChannel, started_at: streamInfo.started_at }
            : state.activeChannel,
        channels: streamInfo.started_at
          ? state.channels.map((ch) =>
              ch.channel_name.toLowerCase() === channel.channel_name.toLowerCase()
                ? { ...ch, started_at: streamInfo.started_at }
                : ch
            )
          : state.channels,
      }));

      if (streamInfo.player_mode === 'internal') {
        set({ activeTab: 'player' });
      } else {
        get().addToast({
          type: 'success',
          title: 'Harici Oynatıcı Başlatıldı',
          message: `${channel.channel_name} yayını harici oynatıcıda açıldı`,
        });
      }
    } catch (err: any) {
      if (reqId !== playRequestSeq) return;
      set({
        isPlaying: false,
        activeStream: null,
        isChatDrawerOpen: false,
      });
      void get().disconnectChat();
      get().addToast({
        type: 'error',
        title: 'Yayın Başlatılamadı',
        message: err?.toString() || 'Yayın açılamadı',
      });
    } finally {
      if (reqId === playRequestSeq) {
        set({ isLoadingPlayback: false });
      }
    }
  },

  stopPlayback: async () => {
    try {
      playRequestSeq += 1;
      const cur = get().activeChannel;
      await tauriApi.mpvSetVisible(false, 'main').catch(() => {});
      await tauriApi.mpvStop('main').catch(() => {});
      await tauriApi.stopStream(cur?.channel_name);
      await get().disconnectChat();
      if (get().isFullscreen) {
        await get().setFullscreen(false);
      }
      seenMessageIds.clear();
      pendingOptimistic.length = 0;
      set({
        isPlaying: false,
        activeStream: null,
        activeChannel: null,
        isChatDrawerOpen: false,
        chatMessages: [],
      });
    } catch (err: any) {
      get().addToast({
        type: 'error',
        title: 'Hata',
        message: err?.toString(),
      });
    }
  },

  // Multi-stream with automatic disk persistence
  squadSlots: ['', '', '', ''],
  activeSquadAudioIndex: 0,
  setSquadSlot: (index, channelName) => {
    const clean = channelName.trim().toLowerCase();
    const currentSlots = [...get().squadSlots];
    currentSlots[index] = clean;
    set({ squadSlots: currentSlots });

    const cfg = get().config;
    if (cfg) {
      const updatedCfg = withLiveAudio({ ...cfg, squad_view_slots: currentSlots });
      tauriApi.updateConfig(updatedCfg).then((saved) => {
        set({ config: saved });
      }).catch(() => {});
    }
  },
  clearSquadSlot: (index) => {
    const currentSlots = [...get().squadSlots];
    currentSlots[index] = '';
    set({ squadSlots: currentSlots });

    const cfg = get().config;
    if (cfg) {
      const updatedCfg = withLiveAudio({ ...cfg, squad_view_slots: currentSlots });
      tauriApi.updateConfig(updatedCfg).then((saved) => {
        set({ config: saved });
      }).catch(() => {});
    }
  },
  setActiveSquadAudioIndex: (activeSquadAudioIndex) =>
    set({ activeSquadAudioIndex }),

  // Chat
  chatMessages: [],
  isChatConnected: false,
  activeChatChannel: null,
  activeChatroomId: null,

  connectChat: async (channelName: string, chatroomId?: number) => {
    const reqId = ++chatRequestSeq;
    const cleanSlug = channelName.trim().toLowerCase();
    try {
      seenMessageIds.clear();
      pendingOptimistic.length = 0;
      set({
        activeChatChannel: cleanSlug,
        activeChatroomId: chatroomId ?? null,
        chatMessages: [],
        isChatConnected: false,
      });
      const resolvedRoomId = await tauriApi.connectChat(cleanSlug, chatroomId);
      if (reqId !== chatRequestSeq) return;
      set({
        activeChatChannel: cleanSlug,
        activeChatroomId: resolvedRoomId,
        isChatConnected: true,
      });
    } catch (err: any) {
      if (reqId !== chatRequestSeq) return;
      get().addToast({
        type: 'warning',
        title: 'Sohbet Bağlantısı Kurulamadı',
        message: err?.toString(),
      });
      set({ isChatConnected: false });
    }
  },

  disconnectChat: async () => {
    chatRequestSeq += 1;
    seenMessageIds.clear();
    pendingOptimistic.length = 0;
    try {
      await tauriApi.disconnectChat();
    } catch {}
    set({
      isChatConnected: false,
      activeChatChannel: null,
      activeChatroomId: null,
      chatMessages: [],
    });
  },

  addChatMessage: (msg: ChatMessage) =>
    set((s) => {
      if (!s.isPlaying || !s.activeChannel) return s;

      const activeSlug = (s.activeChatChannel || s.activeChannel.channel_name || '')
        .trim()
        .toLowerCase();
      if (msg.channel_slug && activeSlug && msg.channel_slug.trim().toLowerCase() !== activeSlug) {
        return s;
      }
      if (msg.chatroom_id && s.activeChatroomId && msg.chatroom_id !== s.activeChatroomId) {
        return s;
      }

      if (seenMessageIds.has(msg.id)) return s;

      // Drop the Pusher echo of our own optimistic message and prune expired entries
      const normalized = msg.message.trim().toLowerCase();
      const now = Date.now();
      for (let i = pendingOptimistic.length - 1; i >= 0; i--) {
        if (now - pendingOptimistic[i].at >= 30000) {
          pendingOptimistic.splice(i, 1);
        }
      }
      const pendingIndex = pendingOptimistic.findIndex(
        (entry) =>
          entry.normalized === normalized &&
          entry.username.toLowerCase() === msg.username.toLowerCase()
      );
      if (pendingIndex >= 0) {
        pendingOptimistic.splice(pendingIndex, 1);
        seenMessageIds.add(msg.id);
        return s;
      }

      seenMessageIds.add(msg.id);
      while (seenMessageIds.size > 600) {
        const oldest = seenMessageIds.values().next().value;
        if (oldest !== undefined) seenMessageIds.delete(oldest);
        else break;
      }

      // Hard-cap chat messages at 400 (respecting smaller config values down to 50)
      const configured = s.config?.chat_max_messages;
      const max =
        typeof configured === 'number' && configured >= 50
          ? Math.min(configured, 400)
          : 300;
      const updated = [...s.chatMessages, msg];
      if (updated.length > max) {
        updated.splice(0, updated.length - max);
      }
      return { chatMessages: updated };
    }),

  addOptimisticMessage: (username, content) =>
    set((s) => {
      const time = new Date();
      const stamp = `${time.getHours().toString().padStart(2, '0')}:${time
        .getMinutes()
        .toString()
        .padStart(2, '0')}`;
      const message: ChatMessage = {
        id: `local-${time.getTime()}-${Math.random().toString(36).slice(2, 7)}`,
        username,
        color_hex: get().kickChatColor,
        message: content,
        raw_message: content,
        timestamp: stamp,
      };
      pendingOptimistic.push({
        username,
        normalized: content.trim().toLowerCase(),
        at: time.getTime(),
      });
      return { chatMessages: [...s.chatMessages, message] };
    }),

  clearChat: () => {
    seenMessageIds.clear();
    pendingOptimistic.length = 0;
    set({ chatMessages: [] });
  },

  // Config
  config: null,
  loadConfig: async () => {
    try {
      const cfg = await tauriApi.getConfig();
      set({
        config: cfg,
        kickChatColor: cfg.kick_chat_color || '#60E0B1',
        volume: typeof cfg.volume === 'number' ? Math.max(0, Math.min(100, cfg.volume)) : 100,
        muted: Boolean(cfg.muted),
        squadSlots:
          cfg.squad_view_slots && cfg.squad_view_slots.length === 4
            ? cfg.squad_view_slots
            : ['', '', '', ''],
      });
    } catch (err: any) {
      logError('Konfigürasyon yüklenemedi', err);
    }
  },

  saveConfig: async (cfg: AppConfig) => {
    try {
      const saved = await tauriApi.updateConfig(withLiveAudio(cfg));
      set({ config: saved });
      get().addToast({
        type: 'success',
        title: 'Ayarlar Kaydedildi',
        message: 'Tüm tercihleriniz başarıyla güncellendi',
      });
    } catch (err: any) {
      get().addToast({
        type: 'error',
        title: 'Ayarlar Kaydedilemedi',
        message: err?.toString(),
      });
    }
  },

  // Mirrors the tray menu toggle (Rust already saved the config)
  applyNotificationsEnabled: (enabled) =>
    set((s) => ({
      config: s.config ? { ...s.config, notifications_enabled: enabled } : s.config,
    })),

  kickProfile: null,
  kickEmotes: [],
  kickBusy: false,
  kickChatColor: '#60E0B1',

  setKickProfile: (kickProfile) => set({ kickProfile }),

  loadKickProfile: async () => {
    try {
      const profile = await tauriApi.kickProfile();
      set({ kickProfile: profile });
    } catch {
      set({ kickProfile: null });
    }
  },

  openKickLogin: async () => {
    try {
      await tauriApi.kickOpenLogin();
    } catch (err: any) {
      get().addToast({
        type: 'error',
        title: 'Giriş Penceresi Açılamadı',
        message: err?.toString() || 'Kick giriş penceresi açılamadı.',
      });
    }
  },

  logoutKick: async () => {
    try {
      await tauriApi.kickLogout();
      set({ kickProfile: null, kickEmotes: [], channels: [], isLiveDrawerOpen: false });
      get().addToast({
        type: 'info',
        title: 'Çıkış Yapıldı',
        message: 'Kick hesabı bağlantısı kaldırıldı. Misafir modunda izlemeye devam edebilirsiniz.',
      });
    } catch (err: any) {
      get().addToast({ type: 'error', title: 'Çıkış Hatası', message: err?.toString() });
    }
  },

  syncKickFollows: async () => {
    try {
      set({ kickBusy: true });
      const added = await tauriApi.kickSyncFollowed();
      const cards = await tauriApi.getChannels();
      set({ channels: cards });
      get().addToast({
        type: 'success',
        title: 'Takip Listesi Senkronize Edildi',
        message:
          added > 0
            ? `Kick hesabınızdan ${added} yeni takip edilen kanal eklendi.`
            : 'Takip listeniz zaten günceldi, yeni kanal eklenmedi.',
      });
    } catch (err: any) {
      get().addToast({
        type: 'error',
        title: 'Senkronizasyon Başarısız',
        message: err?.toString() || 'Takip listesi alınamadı.',
      });
    } finally {
      set({ kickBusy: false });
    }
  },

  followChannel: async (channelSlug: string, follow: boolean, groupName?: string) => {
    const clean = channelSlug.trim().toLowerCase();
    if (!clean) return 'error';

    if (!get().kickProfile) {
      if (follow) {
        const added = await get().addChannel(clean, groupName);
        return added ? 'done' : 'error';
      }
      await get().removeChannel(clean);
      return 'done';
    }

    try {
      const res = await tauriApi.kickFollowChannel(clean, follow);
      if (res.status === 'done') {
        const cards = await tauriApi.getChannels();
        set({ channels: cards });
      } else {
        get().addToast({
          type: 'info',
          title: 'Kick Kanal Sayfası Açıldı',
          message: `Açılan pencerede "${follow ? 'Takip Et' : 'Takibi Bırak'}" butonuna basın; işlem sonrası pencere otomatik kapanıp listeniz güncellenecek.`,
        });
      }
      return res.status;
    } catch (err: any) {
      get().addToast({
        type: 'error',
        title: 'Takip İşlemi Başarısız',
        message: err?.toString() || 'Kick takip isteği tamamlanamadı.',
      });
      return 'error';
    }
  },

  setKickChatColor: (color) => {
    set({ kickChatColor: color });
    const cfg = get().config;
    if (cfg) {
      void tauriApi
        .updateConfig({ ...cfg, kick_chat_color: color })
        .then((saved) => set({ config: saved }))
        .catch(() => {});
    }
  },

  loadKickEmotes: async (channelSlug: string) => {
    try {
      const emotes = await tauriApi.kickChannelEmotes(channelSlug);
      set({ kickEmotes: emotes });
    } catch {
      set({ kickEmotes: [] });
    }
  },

  // Toasts
  toasts: [],
  addToast: (toast) => {
    const id = Math.random().toString(36).substring(2, 9);
    const newToast: ToastMessage = {
      ...toast,
      id,
      timestamp: Date.now(),
    };
    set((s) => ({ toasts: [...s.toasts, newToast] }));

    setTimeout(() => {
      get().removeToast(id);
    }, 4500);
  },

  removeToast: (id) =>
    set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),

  // OTA Updater
  updateInfo: null,
  updateProgress: {
    status: 'idle',
    downloadedBytes: 0,
    totalBytes: 0,
    percentage: 0,
  },
  isUpdateModalOpen: false,
  isUpdateBannerVisible: false,
  setIsUpdateModalOpen: (open) => set({ isUpdateModalOpen: open }),
  dismissUpdateBanner: () => set({ isUpdateBannerVisible: false }),
  dismissUpdateModal: () => {
    closeCachedUpdate();
    set({ isUpdateModalOpen: false });
  },

  checkForUpdates: async (manual = false) => {
    try {
      if (manual) {
        set((s) => ({ updateProgress: { ...s.updateProgress, status: 'checking' } }));
      }
      const info = await checkAvailableUpdate();
      if (!info) {
        set((s) => ({ updateProgress: { ...s.updateProgress, status: 'idle' } }));
        if (manual) {
          get().addToast({
            type: 'info',
            title: 'Sürümünüz Güncel',
            message: 'Tebrikler! En güncel LD KickWatch sürümünü kullanıyorsunuz.',
          });
        }
        return;
      }

      set({
        updateInfo: info,
        updateProgress: {
          status: 'available',
          downloadedBytes: 0,
          totalBytes: 0,
          percentage: 0,
        },
      });

      const autoUpdate = get().config?.auto_update_on_startup ?? true;
      if (!manual && autoUpdate) {
        // Auto-update on startup -> open modal and start download
        set({ isUpdateModalOpen: true });
        await get().startUpdateInstall();
      } else {
        // Show banner/toast so user can open modal
        set({ isUpdateBannerVisible: true });
        if (manual) {
          set({ isUpdateModalOpen: true });
        } else {
          get().addToast({
            type: 'info',
            title: `Yeni Sürüm (${info.version}) Yayınlandı!`,
            message: 'Sürüm notlarını görmek ve güncellemek için bildirime tıklayın.',
          });
        }
      }
    } catch (err: any) {
      set((s) => ({
        updateProgress: {
          ...s.updateProgress,
          status: 'idle',
        },
      }));
      if (manual) {
        get().addToast({
          type: 'error',
          title: 'Güncelleme Kontrolü Başarısız',
          message: 'Güncelleme sunucusuna erişilemedi veya sunucu şu anda askıda.',
        });
      }
    }
  },

  startUpdateInstall: async () => {
    try {
      await downloadAndApplyUpdate((progress) => {
        set({ updateProgress: progress });
      });
    } catch (err: any) {
      get().addToast({
        type: 'error',
        title: 'Güncelleme Başarısız',
        message: err?.message || 'Güncelleme paketi yüklenirken bir hata oluştu.',
      });
    }
  },
}));

function logError(msg: string, err: any) {
  console.error(`[LD KickWatch] ${msg}:`, err);
}

let audioSaveTimer: number | undefined;
let playRequestSeq = 0;
let chatRequestSeq = 0;
const seenMessageIds = new Set<string>();
const pendingOptimistic: { username: string; normalized: string; at: number }[] = [];

/** Keeps a stale config snapshot from clobbering volume/mute on unrelated saves. */
function withLiveAudio(cfg: AppConfig): AppConfig {
  const { volume, muted } = useAppStore.getState();
  return { ...cfg, volume, muted };
}

/** Debounced persist of volume/mute into config.json (slider drags fire fast). */
function scheduleAudioSave(get: () => AppStoreState) {
  if (audioSaveTimer) window.clearTimeout(audioSaveTimer);
  audioSaveTimer = window.setTimeout(() => {
    const state = get();
    if (!state.config) return;
    void tauriApi
      .updateConfig({ ...state.config, volume: state.volume, muted: state.muted })
      .then((saved) => setQuietly(saved))
      .catch(() => {});
  }, 350);
}

function setQuietly(config: AppConfig) {
  useAppStore.setState({ config });
}
