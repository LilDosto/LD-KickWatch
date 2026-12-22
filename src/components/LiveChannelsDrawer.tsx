import React, { useMemo, useState } from 'react';
import {
  Radio,
  Users,
  X,
  Play,
  Search,
  RefreshCw,
  Plus,
  ChevronDown,
  ChevronRight,
  ArrowDownToLine,
  Sprout,
  Heart,
  Clock,
} from 'lucide-react';
import { useAppStore } from '../store/appStore';
import { computeUptimeSeconds, formatUptimeCompact, useNowTick } from '../lib/time';

function formatViewerCompact(count: number): string {
  if (count >= 1000) {
    return `${(count / 1000).toFixed(count >= 10000 ? 0 : 1)}B`;
  }
  return count.toLocaleString('tr-TR');
}

export const LiveChannelsDrawer: React.FC = () => {
  const isLiveDrawerOpen = useAppStore((s) => s.isLiveDrawerOpen);
  const toggleLiveDrawer = useAppStore((s) => s.toggleLiveDrawer);
  const channels = useAppStore((s) => s.channels);
  const activeChannel = useAppStore((s) => s.activeChannel);
  const playChannel = useAppStore((s) => s.playChannel);
  const refreshChannels = useAppStore((s) => s.refreshChannels);
  const isLoadingChannels = useAppStore((s) => s.isLoadingChannels);
  const kickProfile = useAppStore((s) => s.kickProfile);
  const syncKickFollows = useAppStore((s) => s.syncKickFollows);
  const kickBusy = useAppStore((s) => s.kickBusy);
  const addChannel = useAppStore((s) => s.addChannel);
  const followChannel = useAppStore((s) => s.followChannel);
  const smallTrChannels = useAppStore((s) => s.smallTrChannels);
  const isLoadingSmallTr = useAppStore((s) => s.isLoadingSmallTr);
  const loadSmallTrChannels = useAppStore((s) => s.loadSmallTrChannels);

  const [filterText, setFilterText] = useState('');
  const [showAddInput, setShowAddInput] = useState(false);
  const [newSlug, setNewSlug] = useState('');
  const [addingBusy, setAddingBusy] = useState(false);
  const [showOffline, setShowOffline] = useState(false);
  const [showSmallSupport, setShowSmallSupport] = useState(true);
  const nowMs = useNowTick(isLiveDrawerOpen, 30000);

  const query = filterText.trim().toLowerCase();

  const liveChannels = useMemo(
    () =>
      channels
        .filter((c) => {
          if (!c.is_live) return false;
          if (!query) return true;
          return (
            c.channel_name.toLowerCase().includes(query) ||
            c.title.toLowerCase().includes(query) ||
            c.category.toLowerCase().includes(query)
          );
        })
        .sort((a, b) => (b.viewers || 0) - (a.viewers || 0)),
    [channels, query]
  );

  const offlineChannels = useMemo(
    () =>
      channels
        .filter((c) => {
          if (c.is_live) return false;
          if (!query) return true;
          return c.channel_name.toLowerCase().includes(query);
        })
        .sort((a, b) => a.channel_name.localeCompare(b.channel_name)),
    [channels, query]
  );

  const totalLiveCount = useMemo(
    () => channels.filter((c) => c.is_live).length,
    [channels]
  );

  const supportChannels = useMemo(() => {
    const followedSet = new Set(channels.map((c) => c.channel_name.toLowerCase()));
    return smallTrChannels.filter((c) => {
      if (followedSet.has(c.channel_name.toLowerCase())) return false;
      if (!query) return true;
      return (
        c.channel_name.toLowerCase().includes(query) ||
        c.title.toLowerCase().includes(query) ||
        c.category.toLowerCase().includes(query)
      );
    });
  }, [smallTrChannels, channels, query]);

  if (!isLiveDrawerOpen) return null;

  const handleQuickAdd = async (e: React.FormEvent) => {
    e.preventDefault();
    const clean = newSlug.trim();
    if (!clean || addingBusy) return;
    setAddingBusy(true);
    const ok = await addChannel(clean);
    setAddingBusy(false);
    if (ok) {
      setNewSlug('');
      setShowAddInput(false);
    }
  };

  return (
    <aside className="w-72 bg-gradient-to-b from-[#141922] via-[#11151D] to-[#0E1117] border-r border-[#247553]/35 flex flex-col h-full z-30 shrink-0 select-none shadow-[6px_0_24px_rgba(0,0,0,0.45)]">
      {/* Studio Header with Subtle Emerald Glow */}
      <div className="relative px-3.5 py-3 bg-gradient-to-br from-[#172320] via-[#151A22] to-[#12161E] border-b border-[#247553]/40 shrink-0 overflow-hidden">
        <div className="absolute -top-10 -left-8 w-28 h-28 bg-[#60E0B1]/12 rounded-full blur-2xl pointer-events-none" />

        <div className="relative flex items-center justify-between gap-2">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="w-8 h-8 rounded-xl bg-gradient-to-br from-[#247553]/50 to-[#152921] border border-[#60E0B1]/45 flex items-center justify-center shrink-0 shadow-[0_0_12px_rgba(96,224,177,0.2)]">
              <Radio className="w-4 h-4 text-[#60E0B1] animate-pulse" />
            </div>
            <div className="min-w-0">
              <div className="flex items-center gap-1.5">
                <h3 className="text-xs font-extrabold tracking-wide text-slate-100 truncate">
                  Aktif Takip Edilenler
                </h3>
                <span className="px-1.5 py-0.5 rounded-full text-[10px] font-extrabold bg-[#247553]/55 text-[#60E0B1] border border-[#60E0B1]/35 leading-none">
                  {totalLiveCount}
                </span>
              </div>
              <p className="text-[10px] text-slate-400 truncate mt-0.5">
                {kickProfile ? `@${kickProfile.username} takip listesi` : 'Takip listen · canlı akış'}
              </p>
            </div>
          </div>

          <div className="flex items-center gap-0.5 shrink-0">
            {kickProfile ? (
              <button
                onClick={() => void syncKickFollows()}
                disabled={kickBusy}
                title="Kick takip listesini senkronize et"
                className="p-1.5 rounded-lg text-slate-400 hover:text-[#60E0B1] hover:bg-[#1B222C] transition-colors disabled:opacity-40"
              >
                <ArrowDownToLine className={`w-3.5 h-3.5 ${kickBusy ? 'animate-pulse text-[#60E0B1]' : ''}`} />
              </button>
            ) : (
              <button
                onClick={() => setShowAddInput((v) => !v)}
                title="Kanal ekle"
                className={`p-1.5 rounded-lg transition-colors ${
                  showAddInput
                    ? 'bg-[#247553]/40 text-[#60E0B1]'
                    : 'text-slate-400 hover:text-[#60E0B1] hover:bg-[#1B222C]'
                }`}
              >
                <Plus className="w-3.5 h-3.5" />
              </button>
            )}

            <button
              onClick={() => void refreshChannels()}
              disabled={isLoadingChannels}
              title="Canlı durumları yenile"
              className="p-1.5 rounded-lg text-slate-400 hover:text-[#60E0B1] hover:bg-[#1B222C] transition-colors disabled:opacity-40"
            >
              <RefreshCw
                className={`w-3.5 h-3.5 ${isLoadingChannels ? 'animate-spin text-[#60E0B1]' : ''}`}
              />
            </button>

            <button
              onClick={() => toggleLiveDrawer(false)}
              title="Paneli Gizle"
              className="p-1.5 rounded-lg text-slate-400 hover:text-white hover:bg-[#1B222C] transition-colors"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>

        {/* Inline Quick-Add Input (for guest / manual additions) */}
        {showAddInput && (
          <form onSubmit={handleQuickAdd} className="mt-2.5 flex items-center gap-1.5">
            <input
              type="text"
              value={newSlug}
              onChange={(e) => setNewSlug(e.target.value)}
              placeholder="Kanal adı ekle (örn: hype)..."
              autoFocus
              className="flex-1 h-7 px-2.5 rounded-lg bg-[#0F1319] border border-[#2E3542] text-[11px] text-slate-100 placeholder-slate-500 focus:outline-none focus:border-[#60E0B1]"
            />
            <button
              type="submit"
              disabled={addingBusy || !newSlug.trim()}
              className="h-7 px-2.5 rounded-lg bg-[#247553] text-[#60E0B1] text-[11px] font-bold hover:bg-[#2E9167] hover:text-white disabled:opacity-50 transition-colors"
            >
              Ekle
            </button>
          </form>
        )}

        {/* Instant Filter Input */}
        <div className="relative mt-2.5">
          <Search className="w-3.5 h-3.5 text-slate-500 absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
          <input
            type="text"
            value={filterText}
            onChange={(e) => setFilterText(e.target.value)}
            placeholder="Takip edilenlerde ara..."
            className="w-full h-7 pl-8 pr-7 rounded-lg bg-[#0E1218]/90 border border-[#28303D] text-[11px] text-slate-200 placeholder-slate-500 focus:outline-none focus:border-[#60E0B1]/70 transition-colors"
          />
          {filterText && (
            <button
              onClick={() => setFilterText('')}
              className="absolute right-2 top-1/2 -translate-y-1/2 text-slate-500 hover:text-slate-200"
            >
              <X className="w-3 h-3" />
            </button>
          )}
        </div>
      </div>

      {/* Scrollable Live & Offline Channels List */}
      <div className="flex-1 overflow-y-auto p-2 space-y-1.5 custom-scrollbar">
        {liveChannels.length === 0 ? (
          <div className="py-10 px-4 flex flex-col items-center justify-center text-center">
            <div className="w-11 h-11 rounded-2xl bg-[#161B24] border border-[#2E3542]/70 flex items-center justify-center mb-2.5">
              <Radio className="w-5 h-5 text-slate-500" />
            </div>
            <p className="text-xs font-semibold text-slate-300">
              {query ? 'Eşleşen canlı kanal yok' : 'Şu anda canlı yayın yok'}
            </p>
            <p className="text-[11px] text-slate-500 mt-1">
              {query
                ? 'Arama terimini temizleyip tekrar deneyin.'
                : 'Sağ taraftaki TR Top 12 vitrininden anlık popüler yayınları izleyebilirsiniz.'}
            </p>
          </div>
        ) : (
          liveChannels.map((ch) => {
            const isCurrent =
              activeChannel?.channel_name.toLowerCase() === ch.channel_name.toLowerCase();
            return (
              <button
                key={ch.channel_name}
                onClick={() => {
                  void playChannel(ch);
                }}
                className={`group relative w-full flex items-center gap-2.5 p-2 rounded-xl border text-left transition-all duration-150 ${
                  isCurrent
                    ? 'bg-gradient-to-r from-[#172B24] via-[#15221E] to-[#141A22] border-[#60E0B1]/75 shadow-[0_0_18px_rgba(96,224,177,0.18)]'
                    : 'bg-[#151A23]/85 hover:bg-[#1B222E] border-[#262E3B] hover:border-[#60E0B1]/45'
                }`}
              >
                {isCurrent && (
                  <span className="absolute left-0 top-2 bottom-2 w-1 rounded-r-full bg-[#4CE0AC]" />
                )}

                {/* Avatar with emerald live ring */}
                <div className="relative shrink-0">
                  <div
                    className={`w-10 h-10 rounded-xl overflow-hidden bg-[#1B202A] flex items-center justify-center border-2 transition-colors ${
                      isCurrent
                        ? 'border-[#4CE0AC] shadow-[0_0_10px_rgba(76,224,172,0.35)]'
                        : 'border-[#247553]/70 group-hover:border-[#60E0B1]'
                    }`}
                  >
                    {ch.avatar_url ? (
                      <img
                        src={ch.avatar_url}
                        alt={ch.channel_name}
                        className="w-full h-full object-cover"
                      />
                    ) : (
                      <span className="text-xs font-bold text-slate-300 uppercase">
                        {ch.channel_name.slice(0, 2)}
                      </span>
                    )}
                  </div>
                  <span className="absolute -bottom-0.5 -right-0.5 w-3 h-3 rounded-full bg-[#4CE0AC] border-2 border-[#12161E]" />
                </div>

                {/* Channel Details */}
                <div className="flex-1 min-w-0">
                  <div className="flex items-center justify-between gap-1.5">
                    <span
                      className={`text-xs font-bold truncate transition-colors ${
                        isCurrent
                          ? 'text-[#60E0B1]'
                          : 'text-slate-100 group-hover:text-[#60E0B1]'
                      }`}
                    >
                      {ch.channel_name}
                    </span>

                    <div className="flex items-center gap-1 shrink-0">
                      {isCurrent && (
                        <Play className="w-3 h-3 text-[#60E0B1] fill-current" />
                      )}
                      <span className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded-md bg-[#0E1218]/90 border border-[#28303D] text-[10px] font-bold text-slate-200">
                        <Users className="w-2.5 h-2.5 text-[#60E0B1]" />
                        {formatViewerCompact(ch.viewers || 0)}
                      </span>
                    </div>
                  </div>

                  <div className="flex items-center justify-between gap-2 mt-0.5">
                    <p className="text-[10px] font-medium text-[#60E0B1]/85 truncate">
                      {ch.category || 'Canlı Yayın'}
                    </p>
                    {computeUptimeSeconds(ch.started_at, undefined, nowMs) > 0 && (
                      <span
                        title="Canlı yayın süresi"
                        className="inline-flex items-center gap-0.5 text-[10px] font-mono text-slate-400 shrink-0"
                      >
                        <Clock className="w-2.5 h-2.5 text-[#60E0B1]/80" />
                        {formatUptimeCompact(computeUptimeSeconds(ch.started_at, undefined, nowMs))}
                      </span>
                    )}
                  </div>

                  {ch.title && (
                    <p className="text-[10px] text-slate-400 truncate mt-0.5">
                      {ch.title}
                    </p>
                  )}
                </div>
              </button>
            );
          })
        )}

        {/* Collapsible Offline Followed Section */}
        {offlineChannels.length > 0 && (
          <div className="pt-2 mt-2 border-t border-[#262E3B]/70">
            <button
              onClick={() => setShowOffline((v) => !v)}
              className="w-full flex items-center justify-between px-2 py-1.5 rounded-lg text-[11px] font-semibold text-slate-400 hover:text-slate-200 hover:bg-[#171C26] transition-colors"
            >
              <span className="flex items-center gap-1.5">
                {showOffline ? (
                  <ChevronDown className="w-3.5 h-3.5 text-slate-500" />
                ) : (
                  <ChevronRight className="w-3.5 h-3.5 text-slate-500" />
                )}
                Çevrimdışı Kanallar
              </span>
              <span className="px-1.5 py-0.5 rounded bg-[#1B202A] text-[10px] text-slate-400">
                {offlineChannels.length}
              </span>
            </button>

            {showOffline && (
              <div className="mt-1 space-y-1">
                {offlineChannels.map((ch) => (
                  <button
                    key={ch.channel_name}
                    onClick={() => void playChannel(ch)}
                    title={`${ch.channel_name} (Çevrimdışı)`}
                    className="w-full flex items-center gap-2.5 px-2 py-1.5 rounded-lg hover:bg-[#181D26] text-left transition-colors opacity-70 hover:opacity-100"
                  >
                    <div className="w-7 h-7 rounded-lg overflow-hidden bg-[#1B202A] border border-[#2A313E] shrink-0 flex items-center justify-center grayscale">
                      {ch.avatar_url ? (
                        <img
                          src={ch.avatar_url}
                          alt={ch.channel_name}
                          className="w-full h-full object-cover"
                        />
                      ) : (
                        <span className="text-[10px] font-bold text-slate-400 uppercase">
                          {ch.channel_name.slice(0, 2)}
                        </span>
                      )}
                    </div>
                    <span className="text-xs font-medium text-slate-400 truncate flex-1">
                      {ch.channel_name}
                    </span>
                    <span className="text-[9px] uppercase tracking-wide text-slate-500 font-semibold">
                      Kapalı
                    </span>
                  </button>
                ))}
              </div>
            )}
          </div>
        )}

        {/* Small Turkish Streamer Support Section (5-30 viewers, visible ONLY when drawer is open) */}
        <div className="pt-2 mt-2 border-t border-[#247553]/35">
          <div className="flex items-center justify-between gap-1 px-1">
            <button
              onClick={() => setShowSmallSupport((v) => !v)}
              className="flex-1 flex items-center justify-between px-1.5 py-1.5 rounded-lg text-[11px] font-bold text-[#60E0B1]/90 hover:text-[#60E0B1] hover:bg-[#17211F] transition-colors min-w-0"
            >
              <span className="flex items-center gap-1.5 truncate">
                {showSmallSupport ? (
                  <ChevronDown className="w-3.5 h-3.5 text-[#60E0B1]/80 shrink-0" />
                ) : (
                  <ChevronRight className="w-3.5 h-3.5 text-[#60E0B1]/80 shrink-0" />
                )}
                <Sprout className="w-3.5 h-3.5 text-[#60E0B1] shrink-0" />
                <span className="truncate">Ufak Yayıncılar</span>
              </span>
              <span className="px-1.5 py-0.5 rounded bg-[#182923] border border-[#247553]/50 text-[10px] text-[#60E0B1] shrink-0 ml-1">
                {supportChannels.length}
              </span>
            </button>
            <button
              onClick={() => void loadSmallTrChannels()}
              disabled={isLoadingSmallTr}
              title="Ufak yayıncıları yenile (rastgele 15)"
              className="p-1.5 rounded-lg text-slate-400 hover:text-[#60E0B1] hover:bg-[#1B222C] transition-colors disabled:opacity-40 shrink-0"
            >
              <RefreshCw
                className={`w-3 h-3 ${isLoadingSmallTr ? 'animate-spin text-[#60E0B1]' : ''}`}
              />
            </button>
          </div>

          {showSmallSupport && (
            <div className="mt-1.5 space-y-1.5">
              {supportChannels.length === 0 ? (
                <p className="px-2 py-2 text-[11px] text-slate-500 text-center">
                  {isLoadingSmallTr
                    ? 'Ufak yayıncılar taranıyor…'
                    : 'Şu an ufak yayıncı bulunamadı'}
                </p>
              ) : (
                supportChannels.map((ch) => {
                  const isCurrent =
                    activeChannel?.channel_name.toLowerCase() === ch.channel_name.toLowerCase();
                  return (
                    <div
                      key={`support-${ch.channel_name}`}
                      role="button"
                      tabIndex={0}
                      onClick={() => void playChannel(ch)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter' || e.key === ' ') {
                          e.preventDefault();
                          void playChannel(ch);
                        }
                      }}
                      className={`group relative w-full flex items-center gap-2.5 p-2 rounded-xl border text-left cursor-pointer transition-all duration-150 ${
                        isCurrent
                          ? 'bg-gradient-to-r from-[#172B24] via-[#15221E] to-[#141A22] border-[#60E0B1]/75 shadow-[0_0_16px_rgba(96,224,177,0.16)]'
                          : 'bg-[#141922]/85 hover:bg-[#1A212C] border-[#252D3A] hover:border-[#60E0B1]/45'
                      }`}
                    >
                      <div className="relative shrink-0">
                        <div className="w-8 h-8 rounded-lg overflow-hidden bg-[#1B202A] border border-[#247553]/70 flex items-center justify-center">
                          {ch.avatar_url ? (
                            <img
                              src={ch.avatar_url}
                              alt={ch.channel_name}
                              className="w-full h-full object-cover"
                            />
                          ) : (
                            <span className="text-[10px] font-bold text-slate-300 uppercase">
                              {ch.channel_name.slice(0, 2)}
                            </span>
                          )}
                        </div>
                        <span className="absolute -bottom-0.5 -right-0.5 w-2.5 h-2.5 rounded-full bg-[#4CE0AC] border-2 border-[#12161E]" />
                      </div>

                      <div className="flex-1 min-w-0">
                        <div className="flex items-center justify-between gap-1">
                          <span
                            className={`text-xs font-bold truncate transition-colors ${
                              isCurrent
                                ? 'text-[#60E0B1]'
                                : 'text-slate-100 group-hover:text-[#60E0B1]'
                            }`}
                          >
                            {ch.channel_name}
                          </span>
                          <div className="flex items-center gap-1 shrink-0">
                            <button
                              type="button"
                              onClick={(e) => {
                                e.stopPropagation();
                                void followChannel(ch.channel_name, true, ch.category || undefined);
                              }}
                              title={kickProfile ? 'Kick hesabında takip et' : 'Takip listesine ekle'}
                              className="opacity-0 group-hover:opacity-100 p-1 rounded-md bg-[#0E1218]/90 border border-[#28303D] text-slate-400 hover:text-rose-400 hover:border-rose-500/40 transition-all"
                            >
                              <Heart className="w-2.5 h-2.5" />
                            </button>
                            <span className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded-md bg-[#0E1218]/90 border border-[#247553]/50 text-[10px] font-bold text-[#60E0B1]">
                              <Users className="w-2.5 h-2.5" />
                              {ch.viewers}
                            </span>
                          </div>
                        </div>

                        <div className="flex items-center justify-between gap-2 mt-0.5">
                          <p className="text-[10px] font-medium text-slate-400 truncate">
                            {ch.category || 'Türkçe Yayın'}
                          </p>
                          {computeUptimeSeconds(ch.started_at, undefined, nowMs) > 0 && (
                            <span
                              title="Canlı yayın süresi"
                              className="inline-flex items-center gap-0.5 text-[10px] font-mono text-slate-400 shrink-0"
                            >
                              <Clock className="w-2.5 h-2.5 text-[#60E0B1]/80" />
                              {formatUptimeCompact(
                                computeUptimeSeconds(ch.started_at, undefined, nowMs)
                              )}
                            </span>
                          )}
                        </div>

                        {ch.title && (
                          <p className="text-[10px] text-slate-500 truncate mt-0.5">
                            {ch.title}
                          </p>
                        )}
                      </div>
                    </div>
                  );
                })
              )}
            </div>
          )}
        </div>
      </div>
    </aside>
  );
};
