import React, { useMemo, useState } from 'react';
import {
  Tv,
  PlaySquare,
  LayoutGrid,
  Radio,
  RefreshCw,
  Settings,
  Info,
  LogIn,
  LogOut,
  UserRound,
  ArrowDownToLine,
} from 'lucide-react';
import { useAppStore } from '../store/appStore';
import type { ActiveTab } from '../types';

export const Sidebar: React.FC = () => {
  const activeTab = useAppStore((s) => s.activeTab);
  const setActiveTab = useAppStore((s) => s.setActiveTab);
  const isLiveDrawerOpen = useAppStore((s) => s.isLiveDrawerOpen);
  const toggleLiveDrawer = useAppStore((s) => s.toggleLiveDrawer);
  const refreshChannels = useAppStore((s) => s.refreshChannels);
  const isLoadingChannels = useAppStore((s) => s.isLoadingChannels);
  const channels = useAppStore((s) => s.channels);
  const activeChannel = useAppStore((s) => s.activeChannel);
  const playChannel = useAppStore((s) => s.playChannel);
  const liveChannels = useMemo(
    () =>
      channels
        .filter((c) => c.is_live)
        .sort((a, b) => (b.viewers || 0) - (a.viewers || 0)),
    [channels]
  );
  const liveCount = liveChannels.length;
  const kickProfile = useAppStore((s) => s.kickProfile);
  const kickBusy = useAppStore((s) => s.kickBusy);
  const openKickLogin = useAppStore((s) => s.openKickLogin);
  const logoutKick = useAppStore((s) => s.logoutKick);
  const syncKickFollows = useAppStore((s) => s.syncKickFollows);
  const [accountMenuOpen, setAccountMenuOpen] = useState(false);

  const navItems: { tab: ActiveTab; label: string; icon: React.ReactNode }[] = [
    {
      tab: 'channels',
      label: 'TR Top 12 (Anlık En Çok İzlenenler)',
      icon: <Tv className="w-5 h-5" />,
    },
    {
      tab: 'player',
      label: 'Oynatıcı',
      icon: <PlaySquare className="w-5 h-5" />,
    },
    {
      tab: 'squad',
      label: 'Çoklu İzleme (2x2)',
      icon: <LayoutGrid className="w-5 h-5" />,
    },
  ];

  return (
    <aside className="w-16 bg-[#101318] border-r border-[#2E3542]/50 flex flex-col items-center py-3 justify-between select-none z-40 shrink-0">
      {/* Top Nav Buttons */}
      <div className="flex flex-col items-center gap-2 w-full px-2 shrink-0">
        {/* Primary Highlight: Aktif Takip Edilenler Side Panel Toggle (Always Top) */}
        <div className="w-full flex flex-col items-center pb-2.5 mb-0.5 border-b border-[#2E3542]/60">
          <button
            onClick={() => toggleLiveDrawer()}
            title="Aktif Takip Edilenler Panelini Aç / Kapat"
            className={`relative w-12 h-12 rounded-2xl flex items-center justify-center transition-all duration-200 ${
              isLiveDrawerOpen
                ? 'bg-gradient-to-br from-[#247553] via-[#1C5C41] to-[#132920] text-[#60E0B1] border border-[#60E0B1]/70 shadow-[0_0_20px_rgba(96,224,177,0.32)] ring-1 ring-[#60E0B1]/25'
                : 'bg-[#151921] text-slate-300 hover:text-[#60E0B1] border border-[#2E3542] hover:border-[#60E0B1]/50 hover:bg-[#1B202A]'
            }`}
          >
            <Radio className={`w-5 h-5 ${liveCount > 0 ? 'animate-pulse text-[#60E0B1]' : ''}`} />
            {liveCount > 0 && (
              <span className="absolute -top-1.5 -right-1.5 min-w-[20px] px-1.5 py-0.5 text-[10px] font-extrabold rounded-full bg-gradient-to-r from-[#247553] to-[#4CE0AC] text-[#0B0E13] shadow-[0_2px_8px_rgba(76,224,172,0.5)] leading-none text-center">
                {liveCount}
              </span>
            )}
          </button>
        </div>

        {navItems.map((item) => {
          const isActive = activeTab === item.tab;
          return (
            <button
              key={item.tab}
              onClick={() => setActiveTab(item.tab)}
              title={item.label}
              className={`relative w-12 h-12 rounded-xl flex items-center justify-center transition-all duration-200 group ${
                isActive
                  ? 'bg-[#151921] text-[#60E0B1] shadow-[0_0_15px_rgba(96,224,177,0.2)] border border-[#247553]/60'
                  : 'text-slate-400 hover:text-slate-200 hover:bg-[#1B202A]/80'
              }`}
            >
              {item.icon}

              {/* Indicator bar */}
              {isActive && (
                <div className="absolute left-0 top-2.5 bottom-2.5 w-1 bg-[#60E0B1] rounded-r-full" />
              )}
            </button>
          );
        })}
      </div>

      {/* Collapsed Quick Live Streamer Tiles (shown between divider lines only when drawer is closed) */}
      {!isLiveDrawerOpen && (
        <div className="flex-1 min-h-0 w-full my-2 py-2 border-y border-[#2E3542]/70 overflow-y-auto no-scrollbar flex flex-col items-center gap-2 px-2">
          {liveChannels.map((ch) => {
            const isCurrent =
              activeChannel?.channel_name.toLowerCase() === ch.channel_name.toLowerCase();
            return (
              <button
                key={ch.channel_name}
                onClick={() => void playChannel(ch)}
                title={`${ch.channel_name}${ch.category ? ` · ${ch.category}` : ''} (${(ch.viewers || 0).toLocaleString('tr-TR')})`}
                className="w-12 shrink-0 flex flex-col items-center gap-1 group"
              >
                <div className="relative w-11 h-11 shrink-0">
                  <div
                    className={`w-full h-full rounded-xl overflow-hidden border-2 bg-[#1B202A] flex items-center justify-center transition-all duration-150 ${
                      isCurrent
                        ? 'border-[#60E0B1] shadow-[0_0_12px_rgba(96,224,177,0.35)]'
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
                      <span className="text-xs font-bold uppercase text-slate-300">
                        {ch.channel_name.slice(0, 2)}
                      </span>
                    )}
                  </div>
                  <span className="absolute -bottom-0.5 -right-0.5 w-2.5 h-2.5 rounded-full bg-[#4CE0AC] border-2 border-[#101318]" />
                </div>
                <span
                  className={`w-full text-[9px] font-bold leading-tight truncate text-center transition-colors ${
                    isCurrent
                      ? 'text-[#60E0B1]'
                      : 'text-slate-300 group-hover:text-[#60E0B1]'
                  }`}
                >
                  {ch.channel_name}
                </span>
              </button>
            );
          })}
        </div>
      )}

      {/* Bottom Nav Buttons */}
      <div className="flex flex-col items-center gap-2 w-full px-2 shrink-0">
        {/* Kick account: login button or avatar + account menu */}
        <div className="relative">
          {kickProfile ? (
            <button
              onClick={() => setAccountMenuOpen((open) => !open)}
              title={`${kickProfile.username} · Kick hesabı`}
              className="w-11 h-11 rounded-xl overflow-hidden border border-[#247553]/70 ring-1 ring-[#60E0B1]/30 flex items-center justify-center bg-[#1B202A] hover:border-[#60E0B1] transition-all"
            >
              {kickProfile.avatar_url ? (
                <img
                  src={kickProfile.avatar_url}
                  alt={kickProfile.username}
                  className="w-full h-full object-cover"
                />
              ) : (
                <UserRound className="w-5 h-5 text-[#60E0B1]" />
              )}
            </button>
          ) : (
            <button
              onClick={() => openKickLogin()}
              title="Kick ile Giriş Yap"
              className="w-12 h-12 rounded-xl flex items-center justify-center text-slate-400 hover:text-[#60E0B1] hover:bg-[#1B202A]/80 transition-all"
            >
              <LogIn className="w-5 h-5" />
            </button>
          )}

          {accountMenuOpen && kickProfile && (
            <div className="absolute bottom-0 left-14 w-60 rounded-xl bg-[#151921] border border-[#2E3542] shadow-2xl p-2 z-50">
              <div className="px-2 py-1.5 border-b border-[#2E3542]/60 mb-1">
                <p className="text-xs font-bold text-slate-100 truncate">
                  {kickProfile.username}
                </p>
                <p className="text-[10px] text-[#60E0B1]">Kick hesabı bağlı</p>
              </div>
              <button
                onClick={() => {
                  setAccountMenuOpen(false);
                  void syncKickFollows();
                }}
                disabled={kickBusy}
                className="w-full flex items-center gap-2 px-2 py-2 rounded-lg text-xs text-slate-200 hover:bg-[#1B202A] disabled:opacity-50 transition-colors"
              >
                <ArrowDownToLine className="w-4 h-4 text-[#60E0B1]" />
                Takip Edilenleri Senkronize Et
              </button>
              <button
                onClick={() => {
                  setAccountMenuOpen(false);
                  void logoutKick();
                }}
                className="w-full flex items-center gap-2 px-2 py-2 rounded-lg text-xs text-rose-300 hover:bg-rose-500/10 transition-colors"
              >
                <LogOut className="w-4 h-4" />
                Çıkış Yap
              </button>
            </div>
          )}
        </div>

        {/* Refresh Button */}
        <button
          onClick={() => refreshChannels()}
          disabled={isLoadingChannels}
          title="Kanalları Yenile (F5)"
          className="w-12 h-12 rounded-xl flex items-center justify-center text-slate-400 hover:text-slate-200 hover:bg-[#1B202A]/80 transition-all duration-200 disabled:opacity-50"
        >
          <RefreshCw
            className={`w-5 h-5 ${isLoadingChannels ? 'animate-spin text-[#60E0B1]' : ''}`}
          />
        </button>

        {/* Settings Button */}
        <button
          onClick={() => setActiveTab('settings')}
          title="Ayarlar"
          className={`w-12 h-12 rounded-xl flex items-center justify-center transition-all duration-200 ${
            activeTab === 'settings'
              ? 'bg-[#151921] text-[#60E0B1] border border-[#247553]/60'
              : 'text-slate-400 hover:text-slate-200 hover:bg-[#1B202A]/80'
          }`}
        >
          <Settings className="w-5 h-5" />
        </button>

        {/* About Button */}
        <button
          onClick={() => setActiveTab('about')}
          title="Hakkında"
          className={`w-12 h-12 rounded-xl flex items-center justify-center transition-all duration-200 ${
            activeTab === 'about'
              ? 'bg-[#151921] text-[#60E0B1] border border-[#247553]/60'
              : 'text-slate-400 hover:text-slate-200 hover:bg-[#1B202A]/80'
          }`}
        >
          <Info className="w-5 h-5" />
        </button>
      </div>
    </aside>
  );
};
