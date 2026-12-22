import React, { useState } from 'react';
import {
  PlaySquare,
  Square,
  ExternalLink,
  Maximize2,
  RefreshCw,
  Users,
  MessageSquare,
  Radio,
  Tv,
  Heart,
  Volume2,
  VolumeX,
  ArrowLeftRight,
  X,
  Clock,
} from 'lucide-react';
import { useAppStore } from '../store/appStore';
import { tauriApi } from '../lib/tauri';
import {
  computeUptimeSeconds,
  formatDurationClock,
  formatUptimeCompact,
  useNowTick,
} from '../lib/time';
import { StreamVideo, type StreamLevel } from './StreamVideo';

interface PlayerViewProps {
  isMiniPlayer?: boolean;
  miniCorner?: 'right' | 'left';
  onToggleMiniCorner?: () => void;
}

export const PlayerView: React.FC<PlayerViewProps> = ({
  isMiniPlayer = false,
  miniCorner = 'right',
  onToggleMiniCorner,
}) => {
  const activeTab = useAppStore((s) => s.activeTab);
  const activeChannel = useAppStore((s) => s.activeChannel);
  const activeStream = useAppStore((s) => s.activeStream);
  const isPlaying = useAppStore((s) => s.isPlaying);
  const channels = useAppStore((s) => s.channels);
  const stopPlayback = useAppStore((s) => s.stopPlayback);
  const playChannel = useAppStore((s) => s.playChannel);
  const setActiveTab = useAppStore((s) => s.setActiveTab);
  const toggleChatDrawer = useAppStore((s) => s.toggleChatDrawer);
  const isChatDrawerOpen = useAppStore((s) => s.isChatDrawerOpen);
  const isLiveDrawerOpen = useAppStore((s) => s.isLiveDrawerOpen);
  const toggleLiveDrawer = useAppStore((s) => s.toggleLiveDrawer);
  const volume = useAppStore((s) => s.volume);
  const muted = useAppStore((s) => s.muted);
  const setVolume = useAppStore((s) => s.setVolume);
  const setMuted = useAppStore((s) => s.setMuted);
  const isFullscreen = useAppStore((s) => s.isFullscreen);
  const toggleFullscreen = useAppStore((s) => s.toggleFullscreen);
  const kickProfile = useAppStore((s) => s.kickProfile);
  const openKickLogin = useAppStore((s) => s.openKickLogin);
  const followChannel = useAppStore((s) => s.followChannel);
  const isUpdateModalOpen = useAppStore((s) => s.isUpdateModalOpen);
  const [isFollowing, setIsFollowing] = React.useState(false);
  const [followBusy, setFollowBusy] = React.useState(false);

  const [reloadKey, setReloadKey] = useState(0);
  const [levels, setLevels] = useState<StreamLevel[]>([]);
  const [currentLevel, setCurrentLevel] = useState<number>(-1);

  React.useEffect(() => {
    setCurrentLevel(-1);
    setLevels([]);
    const targetSlug = activeChannel?.channel_name.toLowerCase();
    if (!targetSlug) {
      setIsFollowing(false);
      return;
    }

    const inLocalList = useAppStore
      .getState()
      .channels.some((c) => c.channel_name.toLowerCase() === targetSlug);
    setIsFollowing(inLocalList);

    let cancelled = false;
    if (kickProfile && activeChannel) {
      void tauriApi
        .kickFollowState(activeChannel.channel_name)
        .then((state) => {
          if (!cancelled) setIsFollowing(state);
        })
        .catch(() => {});
    }

    let unlisten: (() => void) | undefined;
    void tauriApi
      .onKickFollowChanged(({ channel_slug, following }) => {
        if (!cancelled && channel_slug.toLowerCase() === targetSlug) {
          setIsFollowing(following);
        }
      })
      .then((fn) => {
        if (cancelled) fn();
        else unlisten = fn;
      })
      .catch(() => {});

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [activeChannel?.channel_name, kickProfile]);

  const isLive = activeStream?.is_live ?? activeChannel?.is_live ?? false;

  const handleReload = () => setReloadKey((k) => k + 1);

  const handleToggleFullscreen = () => {
    void toggleFullscreen();
  };

  const handleSwitchToExternal = () => {
    if (activeChannel) playChannel(activeChannel, true);
  };

  const handleToggleFollow = async () => {
    if (!activeChannel) return;
    if (!kickProfile) {
      void openKickLogin();
      return;
    }
    setFollowBusy(true);
    try {
      const next = !isFollowing;
      const result = await followChannel(
        activeChannel.channel_name,
        next,
        activeChannel.category || undefined
      );
      if (result === 'done') {
        setIsFollowing(next);
      }
    } finally {
      setFollowBusy(false);
    }
  };

  if (!isPlaying || !activeChannel) {
    return (
      <div className="flex-1 flex flex-col items-center justify-center bg-[#101318] p-6 text-center select-none">
        <div className="w-20 h-20 rounded-3xl bg-[#151921] border border-[#2E3542] flex items-center justify-center mb-5 shadow-2xl">
          <PlaySquare className="w-10 h-10 text-[#60E0B1]/60" />
        </div>
        <h2 className="text-lg font-bold text-slate-100">Şu Anda Oynatılan Yayın Yok</h2>
        <p className="text-xs text-slate-400 max-w-sm mt-2 mb-6">
          Kanallar sekmesinden canlı yayında olan bir kanala tıklayarak stüdyo oynatıcıda izlemeye
          başlayabilirsiniz.
        </p>
        <button
          onClick={() => setActiveTab('channels')}
          className="px-5 py-2.5 rounded-xl bg-gradient-to-r from-[#247553] to-[#4CE0AC] text-[#101318] text-xs font-bold hover:brightness-110 active:scale-95 transition-all flex items-center gap-2 shadow-[0_0_20px_rgba(96,224,177,0.3)]"
        >
          <Tv className="w-4 h-4 stroke-[2.5]" />
          <span>Kanal Listesine Git</span>
        </button>
      </div>
    );
  }

  const titleText = activeStream?.title || activeChannel.title || 'Başlık bilgisi yok';
  const viewersCount = activeStream?.viewers ?? activeChannel.viewers ?? 0;
  const startedAt = activeStream?.started_at ?? activeChannel.started_at ?? null;
  const nowMs = useNowTick(isLive && isPlaying && !!activeChannel && !!startedAt, 1000);
  const uptimeSecs = isLive ? computeUptimeSeconds(startedAt, undefined, nowMs) : 0;
  const liveChannelsCount = channels.filter((c) => c.is_live).length;

  const showStudioBar = !isMiniPlayer && !isFullscreen;
  const showVideoSurface = (activeTab === 'player' || isMiniPlayer) && !isUpdateModalOpen;

  return (
    <div className={isMiniPlayer ? 'w-full flex flex-col bg-[#151921]' : 'flex-1 flex flex-col h-full overflow-hidden bg-transparent'}>
      {isMiniPlayer && (
        <div className="h-9 px-2.5 bg-[#151921] border-b border-[#2E3542]/80 flex items-center justify-between gap-2 shrink-0 select-none">
          <button
            onClick={() => setActiveTab('player')}
            title="Oynatıcıyı Büyüt"
            className="flex items-center gap-2 min-w-0 flex-1 text-left group"
          >
            <span className="w-2 h-2 rounded-full bg-[#4CE0AC] animate-pulse shrink-0" />
            <span className="text-xs font-bold text-slate-100 group-hover:text-[#60E0B1] transition-colors truncate">
              {activeChannel.channel_name}
            </span>
            {isLive && viewersCount > 0 && (
              <span className="text-[10px] font-medium text-slate-400 shrink-0">
                · {viewersCount.toLocaleString()}
              </span>
            )}
            {isLive && uptimeSecs > 0 && (
              <span
                title="Canlı yayın süresi"
                className="text-[10px] font-mono text-[#60E0B1]/90 shrink-0"
              >
                · {formatUptimeCompact(uptimeSecs)}
              </span>
            )}
          </button>

          <div className="flex items-center gap-0.5 shrink-0">
            <button
              onClick={() => setMuted(!muted)}
              title={muted ? 'Sesi Aç' : 'Sessize Al'}
              className="p-1.5 rounded-lg text-slate-300 hover:text-white hover:bg-[#1B202A] transition-colors"
            >
              {muted ? <VolumeX className="w-3.5 h-3.5 text-rose-400" /> : <Volume2 className="w-3.5 h-3.5 text-[#60E0B1]" />}
            </button>

            {onToggleMiniCorner && (
              <button
                onClick={onToggleMiniCorner}
                title={miniCorner === 'right' ? 'Sol Alt Köşeye Taşı' : 'Sağ Alt Köşeye Taşı'}
                className="p-1.5 rounded-lg text-slate-300 hover:text-white hover:bg-[#1B202A] transition-colors"
              >
                <ArrowLeftRight className="w-3.5 h-3.5" />
              </button>
            )}

            <button
              onClick={() => setActiveTab('player')}
              title="Tam Oynatıcıya Dön"
              className="p-1.5 rounded-lg text-[#60E0B1] hover:text-white hover:bg-[#247553]/40 transition-colors"
            >
              <Maximize2 className="w-3.5 h-3.5" />
            </button>

            <button
              onClick={() => void stopPlayback()}
              title="Yayını Kapat"
              className="p-1.5 rounded-lg text-slate-400 hover:text-rose-400 hover:bg-rose-500/15 transition-colors"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
      )}

      {!isMiniPlayer && (
      <div
        className={`h-14 px-4 bg-[#151921] border-b border-[#2E3542]/60 flex items-center justify-between gap-4 z-10 shrink-0 ${
          !showStudioBar ? 'hidden' : ''
        }`}
      >
        <div className="flex items-center gap-2 min-w-[150px] flex-1">
          <button
            onClick={() => toggleLiveDrawer()}
            title="Yayını kesmeden aktif kanallara göz at"
            className={`px-2.5 py-1.5 rounded-xl border text-xs font-semibold flex items-center gap-1.5 transition-colors shrink-0 ${
              isLiveDrawerOpen
                ? 'bg-[#247553]/40 text-[#60E0B1] border-[#247553]'
                : 'bg-[#1B202A] text-slate-300 hover:text-white border-[#2E3542] hover:border-[#60E0B1]/40'
            }`}
          >
            <Radio className="w-3.5 h-3.5 text-[#60E0B1]" />
            <span className="hidden sm:inline">Canlı Kanallar</span>
            {liveChannelsCount > 0 && (
              <span className="px-1.5 py-0.2 rounded-full text-[10px] font-bold bg-[#247553]/50 text-[#60E0B1]">
                {liveChannelsCount}
              </span>
            )}
          </button>
          <div className="w-9 h-9 rounded-xl overflow-hidden bg-[#1B202A] border border-[#60E0B1]/50 shrink-0">
            {activeChannel.avatar_url ? (
              <img
                src={activeChannel.avatar_url}
                alt={activeChannel.channel_name}
                className="w-full h-full object-cover"
              />
            ) : (
              <span className="w-full h-full flex items-center justify-center text-xs font-bold text-slate-300 uppercase">
                {activeChannel.channel_name.slice(0, 2)}
              </span>
            )}
          </div>

          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <h2 className="text-sm font-bold text-slate-100 truncate min-w-[70px] max-w-[200px]">
                {activeChannel.channel_name}
              </h2>
              {isLive ? (
                <span className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded text-[10px] font-bold bg-[#247553]/40 text-[#60E0B1] border border-[#247553]/60">
                  <Radio className="w-2.5 h-2.5 animate-pulse" />
                  CANLI
                </span>
              ) : (
                <span className="px-1.5 py-0.5 rounded text-[10px] font-bold bg-[#1B202A] text-slate-400 border border-[#2E3542]">
                  ÇEVRİMDIŞI
                </span>
              )}
              {activeChannel.category && (
                <span className="hidden lg:inline-block text-[11px] text-slate-400 px-2 py-0.5 rounded bg-[#1B202A] border border-[#2E3542] truncate max-w-[130px]">
                  {activeChannel.category}
                </span>
              )}
            </div>

            <p className="text-xs text-slate-400 truncate max-w-xl">{titleText}</p>
          </div>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          {isLive && uptimeSecs > 0 && (
            <div
              title="Canlı yayın süresi"
              className="hidden sm:flex items-center gap-1.5 px-2.5 py-1 rounded-xl bg-[#1B202A] border border-[#2E3542] text-xs font-mono font-semibold text-slate-200 shrink-0"
            >
              <Clock className="w-3.5 h-3.5 text-[#60E0B1]" />
              <span>{formatDurationClock(uptimeSecs)}</span>
            </div>
          )}

          {isLive && viewersCount > 0 && (
            <div className="hidden md:flex items-center gap-1.5 px-2 py-1 rounded-xl bg-[#1B202A] border border-[#2E3542] text-xs font-semibold text-slate-300 mr-1 shrink-0">
              <Users className="w-3.5 h-3.5 text-[#60E0B1]" />
              <span>{viewersCount.toLocaleString()}</span>
            </div>
          )}

          {levels.length > 0 && (
            <select
              value={currentLevel}
              onChange={(e) => setCurrentLevel(Number(e.target.value))}
              title="Yayın Kalitesi"
              className="h-8 px-2 rounded-xl bg-[#1B202A] border border-[#2E3542] text-xs text-slate-200 focus:outline-none focus:border-[#60E0B1]"
            >
              <option value={-1}>Oto Kalite</option>
              {levels.map((lvl) => (
                <option key={lvl.index} value={lvl.index}>
                  {lvl.label}
                </option>
              ))}
            </select>
          )}

          <button
            onClick={() => void handleToggleFollow()}
            disabled={followBusy}
            title={
              kickProfile
                ? isFollowing
                  ? 'Kick hesabından takipten çık'
                  : 'Kick hesabından takip et'
                : 'Takip etmek için Kick hesabınızla giriş yapın'
            }
            className={`p-2 rounded-xl border transition-colors disabled:opacity-50 ${
              isFollowing
                ? 'bg-rose-500/15 text-rose-300 border-rose-500/40'
                : 'text-slate-400 hover:text-rose-300 hover:bg-[#1B202A] border-transparent hover:border-[#2E3542]'
            }`}
          >
            <Heart className={`w-4 h-4 ${isFollowing ? 'fill-rose-400' : ''}`} />
          </button>

          <button
            onClick={handleReload}
            title="Yayını Yeniden Yükle"
            className="p-2 rounded-xl text-slate-400 hover:text-white hover:bg-[#1B202A] border border-transparent hover:border-[#2E3542] transition-colors"
          >
            <RefreshCw className="w-4 h-4" />
          </button>

          <button
            onClick={handleSwitchToExternal}
            title="Harici Oynatıcıya Aktar (VLC/MPV kuruluysa)"
            className="p-2 rounded-xl text-slate-400 hover:text-[#60E0B1] hover:bg-[#1B202A] border border-transparent hover:border-[#2E3542] transition-colors"
          >
            <ExternalLink className="w-4 h-4" />
          </button>

          <button
            onClick={handleToggleFullscreen}
            title={isFullscreen ? 'Tam Ekrandan Çık' : 'Tam Ekran'}
            className="p-2 rounded-xl text-slate-400 hover:text-white hover:bg-[#1B202A] border border-transparent hover:border-[#2E3542] transition-colors"
          >
            <Maximize2 className="w-4 h-4" />
          </button>

          <button
            onClick={() => toggleChatDrawer()}
            title="Sohbet Panelini Aç/Kapat"
            className={`p-2 rounded-xl border transition-colors ${
              isChatDrawerOpen
                ? 'bg-[#247553]/40 text-[#60E0B1] border-[#247553]'
                : 'text-slate-400 hover:text-white hover:bg-[#1B202A] border-transparent hover:border-[#2E3542]'
            }`}
          >
            <MessageSquare className="w-4 h-4" />
          </button>

          <button
            onClick={() => stopPlayback()}
            title="Yayını Durdur"
            className="p-2 rounded-xl bg-rose-500/10 text-rose-400 hover:bg-rose-500/20 border border-rose-500/30 transition-colors"
          >
            <Square className="w-4 h-4" />
          </button>
        </div>
      </div>
      )}

      <div
        className={
          isMiniPlayer
            ? 'w-full aspect-video relative overflow-hidden bg-[#0B0D11] cursor-pointer'
            : 'flex-1 w-full h-full bg-transparent relative overflow-hidden'
        }
      >
        <StreamVideo
          slotId="main"
          channelName={activeChannel.channel_name}
          startedAt={startedAt}
          level={currentLevel}
          volume={volume}
          muted={muted}
          showControls={!isMiniPlayer}
          enableShortcuts={activeTab === 'player' && !isMiniPlayer}
          surfaceVisible={showVideoSurface}
          aboveParent={isMiniPlayer && !isUpdateModalOpen}
          onSurfaceClick={isMiniPlayer ? () => setActiveTab('player') : undefined}
          onToggleFullscreen={handleToggleFullscreen}
          onToggleMute={() => setMuted(!muted)}
          onVolumeChange={(value) => setVolume(value)}
          onToggleChat={!isMiniPlayer ? () => toggleChatDrawer() : undefined}
          isChatOpen={isChatDrawerOpen}
          onLevels={(l) => setLevels(l)}
          reloadToken={reloadKey}
        />
      </div>
    </div>
  );
};
