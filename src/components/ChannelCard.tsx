import React, { useState } from 'react';
import {
  Play,
  ExternalLink,
  Users,
  CheckCircle2,
  Trash2,
  Tag,
  Radio,
  Clock,
} from 'lucide-react';
import { useAppStore } from '../store/appStore';
import { computeUptimeSeconds, formatUptimeCompact, useNowTick } from '../lib/time';
import type { ChannelCard as ChannelCardType } from '../types';

interface ChannelCardProps {
  channel: ChannelCardType;
  onEditGroup: (channel: ChannelCardType) => void;
}

export const ChannelCard: React.FC<ChannelCardProps> = ({ channel, onEditGroup }) => {
  const playChannel = useAppStore((s) => s.playChannel);
  const removeChannel = useAppStore((s) => s.removeChannel);
  const activeStream = useAppStore((s) => s.activeStream);

  const [isHovered, setIsHovered] = useState(false);
  const isCurrentlyPlaying =
    activeStream?.channel_name.toLowerCase() === channel.channel_name.toLowerCase();
  const nowMs = useNowTick(channel.is_live && !!channel.started_at, 30000);
  const uptimeSecs = channel.is_live
    ? computeUptimeSeconds(channel.started_at, undefined, nowMs)
    : 0;

  const handleCardClick = (e: React.MouseEvent) => {
    e.stopPropagation();
    playChannel(channel);
  };

  const handlePlayInternal = (e: React.MouseEvent) => {
    e.stopPropagation();
    playChannel(channel, false);
  };

  const handlePlayExternal = (e: React.MouseEvent) => {
    e.stopPropagation();
    playChannel(channel, true);
  };

  const handleRemove = (e: React.MouseEvent) => {
    e.stopPropagation();
    if (confirm(`"${channel.channel_name}" kanalını favorilerinizden kaldırmak istediğinize emin misiniz?`)) {
      removeChannel(channel.channel_name);
    }
  };

  return (
    <div
      onMouseEnter={() => setIsHovered(true)}
      onMouseLeave={() => setIsHovered(false)}
      onClick={handleCardClick}
      className={`group relative flex flex-col justify-between p-4 rounded-2xl cursor-pointer transition-all duration-300 border backdrop-blur-md select-none overflow-hidden ${
        isCurrentlyPlaying
          ? 'bg-[#151921] border-[#60E0B1]/60 shadow-[0_0_20px_rgba(96,224,177,0.25)]'
          : channel.is_live
          ? 'bg-[#151921]/90 hover:bg-[#1B202A] border-[#2E3542]/70 hover:border-[#60E0B1]/40 hover:shadow-[0_4px_25px_rgba(0,0,0,0.5)]'
          : 'bg-[#13161C]/80 hover:bg-[#181D26] border-[#242A35]/60 hover:border-[#2E3542] opacity-80 hover:opacity-100'
      }`}
    >
      {/* Top Row: Avatar, Name, Badges */}
      <div className="flex items-start gap-3">
        {/* Avatar with Live Indicator Ring */}
        <div className="relative shrink-0">
          <div
            className={`w-12 h-12 rounded-xl overflow-hidden bg-[#1B202A] flex items-center justify-center border ${
              channel.is_live
                ? 'border-[#60E0B1] ring-2 ring-[#60E0B1]/30 shadow-md'
                : 'border-[#2E3542]'
            }`}
          >
            {channel.avatar_url ? (
              <img
                src={channel.avatar_url}
                alt={channel.channel_name}
                className="w-full h-full object-cover"
                onError={(e) => {
                  (e.target as HTMLElement).style.display = 'none';
                }}
              />
            ) : (
              <span className="text-base font-bold text-slate-300 uppercase">
                {channel.channel_name.slice(0, 2)}
              </span>
            )}
          </div>

          {channel.is_live && (
            <span className="absolute -bottom-1 -right-1 flex h-3.5 w-3.5">
              <span className="animate-ping absolute inline-flex h-full w-full rounded-full bg-[#60E0B1] opacity-75" />
              <span className="relative inline-flex rounded-full h-3.5 w-3.5 bg-[#4CE0AC] border-2 border-[#101318]" />
            </span>
          )}
        </div>

        {/* Channel Details */}
        <div className="flex-1 min-w-0">
          <div className="flex items-center gap-1.5">
            <h3 className="text-sm font-semibold text-slate-100 truncate group-hover:text-[#60E0B1] transition-colors">
              {channel.channel_name}
            </h3>
            {channel.verified && (
              <span title="Doğrulanmış Kanal">
                <CheckCircle2 className="w-3.5 h-3.5 text-[#60E0B1] shrink-0" />
              </span>
            )}
          </div>

          {/* Group and Category */}
          <div className="flex items-center gap-2 mt-1 flex-wrap">
            {channel.is_live ? (
              <span className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded text-[10px] font-bold bg-[#247553]/40 text-[#60E0B1] border border-[#247553]/60">
                <Radio className="w-2.5 h-2.5" />
                CANLI
              </span>
            ) : (
              <span className="px-1.5 py-0.5 rounded text-[10px] font-medium bg-[#1B202A] text-slate-400 border border-[#2E3542]/50">
                ÇEVRİMDIŞI
              </span>
            )}

            {channel.category && (
              <span
                className="px-1.5 py-0.5 rounded text-[10px] font-medium bg-[#1B202A] text-slate-300 border border-[#2E3542]/50 truncate max-w-[120px]"
                title={channel.category}
              >
                {channel.category}
              </span>
            )}

            {channel.group_name && (
              <span className="px-1.5 py-0.5 rounded text-[10px] font-medium bg-[#1E2633] text-emerald-300 border border-emerald-500/30">
                {channel.group_name}
              </span>
            )}
          </div>
        </div>
      </div>

      {/* Stream Title */}
      <div className="mt-3 min-h-[36px]">
        {channel.is_live && channel.title ? (
          <p
            className="text-xs text-slate-300 line-clamp-2 leading-relaxed"
            title={channel.title}
          >
            {channel.title}
          </p>
        ) : (
          <p className="text-xs text-slate-500 italic">
            Yayın kapalı veya başlık bilgisi yok
          </p>
        )}
      </div>

      {/* Footer: Viewers Count & Action Buttons */}
      <div className="mt-3 pt-2.5 border-t border-[#2E3542]/40 flex items-center justify-between gap-2 flex-wrap">
        <div className="flex items-center gap-1.5 text-xs text-slate-400 shrink-0">
          {channel.is_live ? (
            <>
              <Users className="w-3.5 h-3.5 text-[#60E0B1]" />
              <span className="font-semibold text-slate-200">
                {channel.viewers.toLocaleString()}
              </span>
              <span className="hidden xl:inline text-[11px] text-slate-400">izleyici</span>
              {uptimeSecs > 0 && (
                <span
                  title="Canlı yayın süresi"
                  className="inline-flex items-center gap-1 text-[11px] font-medium text-slate-300 ml-1"
                >
                  <span>·</span>
                  <Clock className="w-3 h-3 text-[#60E0B1]" />
                  <span>{formatUptimeCompact(uptimeSecs)}</span>
                </span>
              )}
            </>
          ) : (
            <span className="text-[11px] text-slate-500">Beklemede</span>
          )}
        </div>

        {/* Action Buttons */}
        <div
          className={`flex items-center gap-0.5 flex-wrap justify-end transition-opacity duration-200 ${
            isHovered ? 'opacity-100' : 'opacity-70'
          }`}
        >
          {/* Group edit */}
          <button
            onClick={(e) => {
              e.stopPropagation();
              onEditGroup(channel);
            }}
            title="Grup Düzenle"
            className="p-1.5 rounded-lg text-slate-400 hover:text-slate-100 hover:bg-[#1B202A] transition-colors shrink-0"
          >
            <Tag className="w-3.5 h-3.5" />
          </button>

          {/* External player */}
          <button
            onClick={handlePlayExternal}
            title="Harici Oynatıcıda Aç (VLC/MPV)"
            className="p-1.5 rounded-lg text-slate-400 hover:text-[#60E0B1] hover:bg-[#1B202A] transition-colors shrink-0"
          >
            <ExternalLink className="w-3.5 h-3.5" />
          </button>

          {/* Play in-app */}
          <button
            onClick={handlePlayInternal}
            title="Uygulama İçi İzle"
            className="p-1.5 rounded-lg bg-[#247553]/60 text-[#60E0B1] hover:bg-[#247553] hover:text-white transition-colors"
          >
            <Play className="w-3.5 h-3.5 fill-current" />
          </button>

          {/* Delete */}
          <button
            onClick={handleRemove}
            title="Kanalı Kaldır"
            className="p-1.5 rounded-lg text-slate-400 hover:text-rose-400 hover:bg-[#1B202A] transition-colors"
          >
            <Trash2 className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>
    </div>
  );
};
