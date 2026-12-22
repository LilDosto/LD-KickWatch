import React, { useEffect, useState } from 'react';
import { Titlebar } from './components/Titlebar';
import { Sidebar } from './components/Sidebar';
import { LiveChannelsDrawer } from './components/LiveChannelsDrawer';
import { ChannelList } from './components/ChannelList';
import { PlayerView } from './components/PlayerView';
import { SquadView } from './components/SquadView';
import { SettingsView } from './components/SettingsView';
import { AboutView } from './components/AboutView';
import { ChatDrawer } from './components/ChatDrawer';
import { ToastContainer } from './components/ToastContainer';
import { UpdateModal } from './components/UpdateModal';
import { UpdateBanner } from './components/UpdateBanner';
import { useAppStore } from './store/appStore';
import { tauriApi } from './lib/tauri';

export const App: React.FC = () => {
  const activeTab = useAppStore((s) => s.activeTab);
  const loadConfig = useAppStore((s) => s.loadConfig);
  const loadChannels = useAppStore((s) => s.loadChannels);
  const loadTopTrChannels = useAppStore((s) => s.loadTopTrChannels);
  const loadSmallTrChannels = useAppStore((s) => s.loadSmallTrChannels);
  const refreshChannels = useAppStore((s) => s.refreshChannels);
  const addChatMessage = useAppStore((s) => s.addChatMessage);
  const toggleChatDrawer = useAppStore((s) => s.toggleChatDrawer);
  const checkForUpdates = useAppStore((s) => s.checkForUpdates);
  const loadKickProfile = useAppStore((s) => s.loadKickProfile);
  const setKickProfile = useAppStore((s) => s.setKickProfile);
  const isFullscreen = useAppStore((s) => s.isFullscreen);
  const setFullscreen = useAppStore((s) => s.setFullscreen);
  const isPlaying = useAppStore((s) => s.isPlaying);
  const activeChannel = useAppStore((s) => s.activeChannel);
  const activeStream = useAppStore((s) => s.activeStream);
  const squadSlots = useAppStore((s) => s.squadSlots);
  const [miniCorner, setMiniCorner] = useState<'right' | 'left'>('right');

  useEffect(() => {
    // Initial data loading
    loadConfig();
    loadChannels();
    loadTopTrChannels();
    loadSmallTrChannels();
    loadKickProfile();

    // Silent background startup update check (non-blocking, fails gracefully if offline)
    const updateTimer = setTimeout(() => {
      checkForUpdates(false);
    }, 1200);

    // Tauri backend event listeners with leak-safe mounting guard
    let mounted = true;
    const unlistens: Array<() => void> = [];

    const registerListener = async (promise: Promise<() => void>) => {
      try {
        const unlisten = await promise;
        if (mounted) {
          unlistens.push(unlisten);
        } else {
          unlisten();
        }
      } catch {
        // Listener initialization caught cleanly
      }
    };

    registerListener(
      tauriApi.onChannelsLiveReady((liveChannels) => {
        useAppStore.setState({ channels: liveChannels, isLoadingChannels: false });
      })
    );

    registerListener(
      tauriApi.onChannelsUpdated((updatedChannels) => {
        useAppStore.setState({ channels: updatedChannels, isLoadingChannels: false });
      })
    );

    registerListener(
      tauriApi.onChatMessage((msg) => {
        addChatMessage(msg);
      })
    );

    registerListener(
      tauriApi.onChatConnectionState((connected) => {
        useAppStore.setState({ isChatConnected: connected });
      })
    );

    registerListener(
      tauriApi.onStreamPlaybackChanged((info) => {
        const current = useAppStore.getState().activeChannel;
        if (current && current.channel_name.toLowerCase() !== info.channel_name.toLowerCase()) {
          return;
        }
        useAppStore.setState({
          activeStream: info,
          isPlaying: true,
        });
      })
    );

    registerListener(
      tauriApi.onStreamStopped(() => {
        void useAppStore.getState().disconnectChat();
        useAppStore.setState({
          isPlaying: false,
          activeStream: null,
          activeChannel: null,
          isChatDrawerOpen: false,
        });
      })
    );

    registerListener(
      tauriApi.onKickAuthChanged((profile) => {
        setKickProfile(profile);
      })
    );

    registerListener(
      tauriApi.onKickFollowChanged(({ channel_slug, following }) => {
        void tauriApi
          .getChannels()
          .then((cards) => {
            useAppStore.setState({ channels: cards });
          })
          .catch(() => {});
        useAppStore.getState().addToast({
          type: 'success',
          title: following ? 'Takip Edildi' : 'Takipten Çıkıldı',
          message: `${channel_slug} ${
            following ? 'Kick hesabında takip listene eklendi.' : 'takip listenden çıkarıldı.'
          }`,
        });
      })
    );

    registerListener(
      tauriApi.onNotificationsChanged((enabled) => {
        useAppStore.getState().applyNotificationsEnabled(enabled);
      })
    );

    // Keyboard Shortcuts
    const handleKeyDown = async (e: KeyboardEvent) => {
      if (e.key === 'F5') {
        e.preventDefault();
        refreshChannels();
      } else if (e.key === 'Escape') {
        // Esc exits app fullscreen first, then falls back to closing chat
        if (useAppStore.getState().isFullscreen) {
          await setFullscreen(false);
          return;
        }
        toggleChatDrawer(false);
      }
    };

    window.addEventListener('keydown', handleKeyDown);

    return () => {
      mounted = false;
      clearTimeout(updateTimer);
      window.removeEventListener('keydown', handleKeyDown);
      unlistens.forEach((u) => u());
    };
  }, []);

  const isVideoSurfaceRoute =
    (activeTab === 'player' && isPlaying && activeStream?.player_mode !== 'external') ||
    (activeTab === 'squad' && squadSlots.some(Boolean));

  const isMiniPlayer =
    !isFullscreen &&
    isPlaying &&
    Boolean(activeChannel) &&
    activeTab !== 'player' &&
    activeTab !== 'squad' &&
    activeStream?.player_mode !== 'external';

  return (
    <div
      className={`h-screen w-screen flex flex-col overflow-hidden text-slate-100 select-none ${
        isVideoSurfaceRoute ? 'bg-transparent' : 'bg-[#101318]'
      }`}
    >
      {/* Native-feel custom Titlebar (hidden in fullscreen) */}
      {!isFullscreen && <Titlebar />}

      {/* Non-intrusive Update Notification Banner */}
      {!isFullscreen && <UpdateBanner />}

      {/* Main Workspace */}
      <div className="flex-1 flex overflow-hidden">
        {/* Navigation Rail (hidden in fullscreen) */}
        {!isFullscreen && <Sidebar />}

        {/* Expandable Active Live Followed Channels Drawer (side-by-side without stopping video) */}
        {!isFullscreen && <LiveChannelsDrawer />}

        {/* View Switcher */}
        <main className="flex-1 flex overflow-hidden relative">
          {activeTab === 'channels' && <ChannelList />}
          {(activeTab === 'player' || (isPlaying && Boolean(activeChannel))) && (
            <div
              className={
                activeTab === 'player'
                  ? 'flex-1 flex overflow-hidden'
                  : isMiniPlayer
                    ? `absolute bottom-4 ${
                        miniCorner === 'right' ? 'right-4' : 'left-4'
                      } z-40 w-[340px] sm:w-[360px] rounded-2xl bg-[#151921] border-2 border-[#60E0B1]/70 shadow-[0_16px_48px_rgba(0,0,0,0.85)] overflow-hidden flex flex-col`
                    : 'hidden'
              }
            >
              <PlayerView
                isMiniPlayer={isMiniPlayer}
                miniCorner={miniCorner}
                onToggleMiniCorner={() =>
                  setMiniCorner((prev) => (prev === 'right' ? 'left' : 'right'))
                }
              />
            </div>
          )}
          {activeTab === 'squad' && <SquadView />}
          {activeTab === 'settings' && <SettingsView />}
          {activeTab === 'about' && <AboutView />}
        </main>

        {/* Stream-scoped Live Pusher Chat Drawer (only mounted with active PlayerView) */}
        {activeTab === 'player' && isPlaying && activeChannel && <ChatDrawer />}
      </div>

      {/* Global Notifications & Modals */}
      <ToastContainer />
      <UpdateModal />
    </div>
  );
};
export default App;
