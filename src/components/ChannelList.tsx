import React, { useMemo, useState } from 'react';
import {
  Search,
  RefreshCw,
  Users,
  Play,
  ExternalLink,
  Plus,
  Check,
  Flame,
  X,
  Tv,
  Clock,
} from 'lucide-react';
import { useAppStore } from '../store/appStore';
import { computeUptimeSeconds, formatUptimeCompact, useNowTick } from '../lib/time';
import type { ChannelCard as ChannelCardType } from '../types';

function rankBadgeStyle(rank: number): string {
  if (rank === 1) {
    return 'bg-gradient-to-r from-amber-400 to-yellow-300 text-[#101318] shadow-[0_0_12px_rgba(251,191,36,0.45)]';
  }
  if (rank === 2) {
    return 'bg-gradient-to-r from-slate-200 to-slate-400 text-[#101318]';
  }
  if (rank === 3) {
    return 'bg-gradient-to-r from-orange-400 to-amber-600 text-[#101318]';
  }
  return 'bg-[#101318]/85 text-[#60E0B1] border border-[#247553]/60';
}

export const ChannelList: React.FC = () => {
  const topTrChannels = useAppStore((s) => s.topTrChannels);
  const isLoadingTopTr = useAppStore((s) => s.isLoadingTopTr);
  const loadTopTrChannels = useAppStore((s) => s.loadTopTrChannels);
  const channels = useAppStore((s) => s.channels);
  const activeChannel = useAppStore((s) => s.activeChannel);
  const playChannel = useAppStore((s) => s.playChannel);
  const followChannel = useAppStore((s) => s.followChannel);
  const kickProfile = useAppStore((s) => s.kickProfile);

  const [filterQuery, setFilterQuery] = useState('');
  const nowMs = useNowTick(topTrChannels.some((c) => c.is_live && !!c.started_at), 30000);
  const [quickSlug, setQuickSlug] = useState('');

  const followedSlugSet = useMemo(() => {
    const set = new Set<string>();
    channels.forEach((c) => set.add(c.channel_name.toLowerCase()));
    return set;
  }, [channels]);

  const filteredTop = useMemo(() => {
    const q = filterQuery.trim().toLowerCase();
    if (!q) return topTrChannels;
    return topTrChannels.filter(
      (ch) =>
        ch.channel_name.toLowerCase().includes(q) ||
        ch.title.toLowerCase().includes(q) ||
        ch.category.toLowerCase().includes(q)
    );
  }, [topTrChannels, filterQuery]);

  const totalTopViewers = useMemo(
    () => topTrChannels.reduce((acc, ch) => acc + (ch.viewers || 0), 0),
    [topTrChannels]
  );

  const handleQuickWatch = (e: React.FormEvent) => {
    e.preventDefault();
    const cleaned = quickSlug
      .trim()
      .replace(/^@/, '')
      .replace(/^https?:\/\/(www\.)?kick\.com\//i, '')
      .replace(/\/+$/, '')
      .toLowerCase();
    if (!cleaned) return;

    const existing =
      topTrChannels.find((c) => c.channel_name.toLowerCase() === cleaned) ||
      channels.find((c) => c.channel_name.toLowerCase() === cleaned);

    const target: ChannelCardType = existing || {
      channel_name: cleaned,
      is_live: true,
      title: '',
      category: '',
      viewers: 0,
      verified: false,
      avatar_url: '',
      is_playing: false,
    };

    setQuickSlug('');
    void playChannel(target);
  };

  return (
    <div className="flex-1 flex flex-col h-full overflow-hidden bg-[#101318]">
      {/* Showcase Header */}
      <div className="p-4 border-b border-[#2E3542]/50 bg-[#11151D]/95 backdrop-blur-sm z-10 shrink-0 flex flex-col gap-3">
        <div className="flex items-center justify-between gap-3 flex-wrap">
          <div className="flex items-center gap-3 min-w-0">
            <div className="w-10 h-10 rounded-xl bg-gradient-to-br from-[#247553]/45 to-[#15241F] border border-[#60E0B1]/45 flex items-center justify-center shrink-0 shadow-[0_0_16px_rgba(96,224,177,0.2)]">
              <Flame className="w-5 h-5 text-[#60E0B1]" />
            </div>
            <div className="min-w-0">
              <div className="flex items-center gap-2 flex-wrap">
                <h1 className="text-sm sm:text-base font-extrabold text-slate-100 tracking-wide">
                  Kick Türkiye · Anlık En Çok İzlenen 12 Kanal
                </h1>
                {totalTopViewers > 0 && (
                  <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-[#1B222D] border border-[#2E3542] text-[11px] font-bold text-[#60E0B1]">
                    <Users className="w-3 h-3" />
                    {totalTopViewers.toLocaleString('tr-TR')} izleyici
                  </span>
                )}
              </div>
              <p className="text-[11px] text-slate-400">
                Takip ettiklerin soldaki panelde, Türkiye canlı sıralaması burada. Tek tıkla gecikmesiz izle.
              </p>
            </div>
          </div>

          <button
            onClick={() => void loadTopTrChannels()}
            disabled={isLoadingTopTr}
            className="h-9 px-3.5 rounded-xl bg-[#151A23] border border-[#2E3542] hover:border-[#60E0B1]/50 text-xs font-semibold text-slate-200 hover:text-[#60E0B1] transition-colors flex items-center gap-2 disabled:opacity-50 shrink-0"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${isLoadingTopTr ? 'animate-spin text-[#60E0B1]' : ''}`} />
            <span>Sıralamayı Yenile</span>
          </button>
        </div>

        {/* Filter + Direct Channel Quick-Open Bar */}
        <div className="flex items-center gap-2 flex-wrap">
          <div className="relative flex-1 min-w-[200px]">
            <Search className="w-4 h-4 text-slate-400 absolute left-3 top-1/2 -translate-y-1/2" />
            <input
              type="text"
              value={filterQuery}
              onChange={(e) => setFilterQuery(e.target.value)}
              placeholder="Top 12 içinde yayıncı, kategori veya başlık ara..."
              className="w-full h-9 pl-9 pr-8 rounded-xl bg-[#151921] border border-[#2E3542] text-xs text-slate-100 placeholder-slate-500 focus:outline-none focus:border-[#60E0B1] transition-all"
            />
            {filterQuery && (
              <button
                onClick={() => setFilterQuery('')}
                className="absolute right-2.5 top-1/2 -translate-y-1/2 text-slate-400 hover:text-slate-200"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            )}
          </div>

          <form onSubmit={handleQuickWatch} className="flex items-center gap-1.5">
            <input
              type="text"
              value={quickSlug}
              onChange={(e) => setQuickSlug(e.target.value)}
              placeholder="Özel kanal aç (örn: elraenn)..."
              className="w-48 sm:w-56 h-9 px-3 rounded-xl bg-[#151921] border border-[#2E3542] text-xs text-slate-100 placeholder-slate-500 focus:outline-none focus:border-[#60E0B1]"
            />
            <button
              type="submit"
              disabled={!quickSlug.trim()}
              className="h-9 px-3.5 rounded-xl bg-gradient-to-r from-[#247553] to-[#4CE0AC] text-[#101318] text-xs font-extrabold hover:brightness-110 disabled:opacity-45 transition-all flex items-center gap-1.5 shrink-0"
            >
              <Play className="w-3.5 h-3.5 fill-current" />
              <span>İzle</span>
            </button>
          </form>
        </div>
      </div>

      {/* Top 12 Showcase Grid */}
      <div className="flex-1 overflow-y-auto p-4 custom-scrollbar">
        {isLoadingTopTr && topTrChannels.length === 0 ? (
          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-4">
            {Array.from({ length: 12 }).map((_, idx) => (
              <div
                key={idx}
                className="rounded-2xl bg-[#151921] border border-[#2E3542]/60 overflow-hidden animate-pulse"
              >
                <div className="w-full aspect-video bg-[#1B202A]" />
                <div className="p-3.5 space-y-2">
                  <div className="h-3.5 w-2/3 bg-[#1B202A] rounded" />
                  <div className="h-3 w-full bg-[#1B202A] rounded" />
                </div>
              </div>
            ))}
          </div>
        ) : filteredTop.length > 0 ? (
          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-4">
            {filteredTop.map((channel) => {
              const rank =
                topTrChannels.findIndex(
                  (c) => c.channel_name.toLowerCase() === channel.channel_name.toLowerCase()
                ) + 1;
              const isPlayingHere =
                activeChannel?.channel_name.toLowerCase() === channel.channel_name.toLowerCase();
              const isInList = followedSlugSet.has(channel.channel_name.toLowerCase());

              return (
                <div
                  key={channel.channel_name}
                  onClick={() => void playChannel(channel)}
                  className={`group rounded-2xl overflow-hidden border cursor-pointer transition-all duration-200 flex flex-col bg-[#151921] ${
                    isPlayingHere
                      ? 'border-[#60E0B1] shadow-[0_0_24px_rgba(96,224,177,0.22)] ring-1 ring-[#60E0B1]/30'
                      : 'border-[#28303E] hover:border-[#60E0B1]/60 hover:-translate-y-0.5 hover:shadow-[0_12px_28px_rgba(0,0,0,0.45)]'
                  }`}
                >
                  {/* 16:9 Live Preview */}
                  <div className="relative w-full aspect-video bg-[#0B0E14] overflow-hidden">
                    {channel.thumbnail_url ? (
                      <img
                        src={channel.thumbnail_url}
                        alt={channel.channel_name}
                        loading="lazy"
                        className="w-full h-full object-cover group-hover:scale-105 transition-transform duration-300"
                      />
                    ) : (
                      <div className="w-full h-full bg-gradient-to-br from-[#172821] via-[#131822] to-[#0E1117] flex items-center justify-center">
                        <Tv className="w-10 h-10 text-[#60E0B1]/40" />
                      </div>
                    )}

                    {/* Gradient Scrim */}
                    <div className="absolute inset-0 bg-gradient-to-t from-black/80 via-transparent to-black/45 pointer-events-none" />

                    {/* Top-left Rank + CANLI Pill */}
                    <div className="absolute top-2.5 left-2.5 flex items-center gap-1.5">
                      <span
                        className={`px-2 py-0.5 rounded-lg text-[11px] font-black tracking-tight ${rankBadgeStyle(
                          rank
                        )}`}
                      >
                        #{rank}
                      </span>
                      <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-lg bg-rose-600/90 text-white text-[10px] font-extrabold tracking-wider uppercase shadow-sm">
                        <span className="w-1.5 h-1.5 rounded-full bg-white animate-pulse" />
                        CANLI
                      </span>
                    </div>

                    {/* Top-right quick actions on hover */}
                    <div
                      onClick={(e) => e.stopPropagation()}
                      className="absolute top-2.5 right-2.5 flex items-center gap-1 opacity-0 group-hover:opacity-100 transition-opacity"
                    >
                      {!isInList ? (
                        <button
                          onClick={() =>
                            void followChannel(
                              channel.channel_name,
                              true,
                              channel.category || undefined
                            )
                          }
                          title={kickProfile ? 'Kick hesabında takip et' : 'Sol listeye ekle'}
                          className="p-1.5 rounded-lg bg-black/75 text-slate-200 hover:text-[#60E0B1] border border-white/15 transition-colors"
                        >
                          <Plus className="w-3.5 h-3.5" />
                        </button>
                      ) : (
                        <span
                          title="Listende kayıtlı"
                          className="p-1.5 rounded-lg bg-[#247553]/85 text-[#60E0B1] border border-[#60E0B1]/40"
                        >
                          <Check className="w-3.5 h-3.5" />
                        </span>
                      )}
                      <button
                        onClick={() => void playChannel(channel, true)}
                        title="Harici oynatıcıda aç"
                        className="p-1.5 rounded-lg bg-black/75 text-slate-200 hover:text-[#60E0B1] border border-white/15 transition-colors"
                      >
                        <ExternalLink className="w-3.5 h-3.5" />
                      </button>
                    </div>

                    {/* Bottom-left Stream Uptime */}
                    {channel.is_live &&
                      computeUptimeSeconds(channel.started_at, undefined, nowMs) > 0 && (
                        <div
                          title="Canlı yayın süresi"
                          className="absolute bottom-2.5 left-2.5 inline-flex items-center gap-1 px-2 py-1 rounded-lg bg-black/75 backdrop-blur-sm border border-white/10 text-[11px] font-semibold text-slate-100"
                        >
                          <Clock className="w-3 h-3 text-[#60E0B1]" />
                          <span>
                            {formatUptimeCompact(
                              computeUptimeSeconds(channel.started_at, undefined, nowMs)
                            )}
                          </span>
                        </div>
                      )}

                    {/* Bottom-right Viewer Count */}
                    <div className="absolute bottom-2.5 right-2.5 inline-flex items-center gap-1.5 px-2 py-1 rounded-lg bg-black/75 backdrop-blur-sm border border-white/10 text-[11px] font-bold text-slate-100">
                      <Users className="w-3 h-3 text-[#60E0B1]" />
                      <span>{(channel.viewers || 0).toLocaleString('tr-TR')}</span>
                    </div>

                    {/* Center Play Overlay on Hover */}
                    <div className="absolute inset-0 flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity pointer-events-none">
                      <div className="w-12 h-12 rounded-full bg-[#4CE0AC]/90 text-[#0B0E14] flex items-center justify-center shadow-[0_0_24px_rgba(76,224,172,0.55)]">
                        <Play className="w-5 h-5 fill-current ml-0.5" />
                      </div>
                    </div>
                  </div>

                  {/* Card Footer */}
                  <div className="p-3 flex items-start gap-2.5">
                    <div className="w-9 h-9 rounded-xl overflow-hidden bg-[#1B202A] border border-[#2E3542] shrink-0 flex items-center justify-center">
                      {channel.avatar_url ? (
                        <img
                          src={channel.avatar_url}
                          alt={channel.channel_name}
                          className="w-full h-full object-cover"
                        />
                      ) : (
                        <span className="text-xs font-bold text-slate-300 uppercase">
                          {channel.channel_name.slice(0, 2)}
                        </span>
                      )}
                    </div>

                    <div className="min-w-0 flex-1">
                      <div className="flex items-center justify-between gap-2">
                        <h3 className="text-xs font-extrabold text-slate-100 group-hover:text-[#60E0B1] transition-colors truncate">
                          {channel.channel_name}
                        </h3>
                        {isPlayingHere && (
                          <span className="text-[9px] font-bold px-1.5 py-0.5 rounded bg-[#247553]/40 text-[#60E0B1] border border-[#247553]/60 shrink-0">
                            OYNATILIYOR
                          </span>
                        )}
                      </div>

                      <p className="text-[11px] text-slate-300 line-clamp-1 mt-0.5">
                        {channel.title || 'Canlı Yayın'}
                      </p>

                      {channel.category && (
                        <span className="inline-block mt-1.5 px-2 py-0.5 rounded-md bg-[#1B202A] border border-[#2A313E] text-[10px] font-medium text-[#60E0B1]/90 truncate max-w-full">
                          {channel.category}
                        </span>
                      )}
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        ) : (
          <div className="h-full flex flex-col items-center justify-center text-center p-8">
            <div className="w-16 h-16 rounded-2xl bg-[#151921] border border-[#2E3542] flex items-center justify-center mb-4">
              <Tv className="w-8 h-8 text-[#60E0B1]/60" />
            </div>
            <h3 className="text-base font-semibold text-slate-200">
              {filterQuery ? 'Eşleşen Kanal Bulunamadı' : 'Türkiye Canlı Listesi Alınamadı'}
            </h3>
            <p className="text-xs text-slate-400 max-w-sm mt-1.5 mb-5">
              {filterQuery
                ? `"${filterQuery}" aramasıyla eşleşen bir yayın bulunamadı.`
                : 'Kick Türkiye yayın listesi şu an alınamadı. Yenileyerek tekrar deneyebilirsiniz.'}
            </p>
            <button
              onClick={() => (filterQuery ? setFilterQuery('') : void loadTopTrChannels())}
              className="px-4 py-2 rounded-xl bg-gradient-to-r from-[#247553] to-[#4CE0AC] text-[#101318] text-xs font-bold hover:brightness-110 transition-all flex items-center gap-2"
            >
              <RefreshCw className="w-4 h-4" />
              <span>{filterQuery ? 'Filtreyi Temizle' : 'Tekrar Yükle'}</span>
            </button>
          </div>
        )}
      </div>
    </div>
  );
};
