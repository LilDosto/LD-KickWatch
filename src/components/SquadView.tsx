import React, { useState } from 'react';
import {
  Volume2,
  VolumeX,
  X,
  Plus,
  RefreshCw,
  Sparkles,
  LayoutGrid,
  Radio,
} from 'lucide-react';
import { useAppStore } from '../store/appStore';
import { StreamVideo } from './StreamVideo';

export const SquadView: React.FC = () => {
  const squadSlots = useAppStore((s) => s.squadSlots);
  const setSquadSlot = useAppStore((s) => s.setSquadSlot);
  const clearSquadSlot = useAppStore((s) => s.clearSquadSlot);
  const activeSquadAudioIndex = useAppStore((s) => s.activeSquadAudioIndex);
  const setActiveSquadAudioIndex = useAppStore((s) => s.setActiveSquadAudioIndex);
  const channels = useAppStore((s) => s.channels);
  const volume = useAppStore((s) => s.volume);
  const globalMuted = useAppStore((s) => s.muted);
  const isUpdateModalOpen = useAppStore((s) => s.isUpdateModalOpen);
  const liveChannels = channels.filter((c) => c.is_live);

  const [slotToSelect, setSlotToSelect] = useState<number | null>(null);
  const [showAllPicker, setShowAllPicker] = useState(false);
  const [reloadKeys, setReloadKeys] = useState<number[]>([0, 0, 0, 0]);

  const pickerChannels = showAllPicker || liveChannels.length === 0 ? channels : liveChannels;

  const handleReloadSlot = (index: number) => {
    setReloadKeys((prev) => {
      const next = [...prev];
      next[index] = next[index] + 1;
      return next;
    });
  };

  const handleAutoFill = () => {
    liveChannels.slice(0, 4).forEach((ch, idx) => {
      setSquadSlot(idx, ch.channel_name);
    });
  };

  const handleClearAll = () => {
    for (let i = 0; i < 4; i++) {
      clearSquadSlot(i);
    }
  };

  const hasAnySlot = squadSlots.some(Boolean);

  return (
    <div
      className={`flex-1 flex flex-col h-full overflow-hidden ${
        hasAnySlot ? 'bg-transparent' : 'bg-[#101318]'
      }`}
    >
      {/* Top Toolbar (Opaque) */}
      <div className="h-12 px-4 bg-[#151921] border-b border-[#2E3542]/50 flex items-center justify-between gap-4 z-10 shrink-0">
        <div className="flex items-center gap-2">
          <LayoutGrid className="w-4 h-4 text-[#60E0B1]" />
          <h2 className="text-xs font-bold text-slate-100 tracking-wide uppercase">
            Çoklu İzleme Stüdyosu (2x2 Squad)
          </h2>
        </div>

        <div className="flex items-center gap-2">
          {liveChannels.length > 0 && (
            <button
              onClick={handleAutoFill}
              className="px-3 py-1.5 rounded-lg bg-[#247553]/40 text-[#60E0B1] border border-[#247553]/60 text-xs font-medium hover:bg-[#247553] hover:text-white transition-colors flex items-center gap-1.5"
              title="Canlı kanallarla otomatik doldur"
            >
              <Sparkles className="w-3.5 h-3.5" />
              <span>Canlıları Otomatik Yerleştir</span>
            </button>
          )}

          <button
            onClick={handleClearAll}
            className="px-3 py-1.5 rounded-lg bg-[#1B202A] text-slate-400 border border-[#2E3542] text-xs font-medium hover:text-rose-400 hover:border-rose-500/40 transition-colors"
          >
            Tümünü Temizle
          </button>
        </div>
      </div>

      {/* 2x2 Grid Viewport (Opaque outer borders prevent desktop bleed-through between tiles) */}
      <div
        className={`flex-1 grid grid-cols-2 grid-rows-2 gap-0 p-0 overflow-hidden ${
          hasAnySlot ? 'bg-transparent' : 'bg-[#0C0E12]'
        }`}
      >
        {squadSlots.map((slotChannel, index) => {
          const isAudioActive = activeSquadAudioIndex === index;
          const channelInfo = channels.find(
            (c) => c.channel_name.toLowerCase() === slotChannel.toLowerCase()
          );

          if (!slotChannel) {
            return (
              <div
                key={index}
                className="h-full w-full border-4 border-[#0C0E12] bg-[#0C0E12]"
              >
                <div
                  className="h-full w-full rounded-xl bg-[#13161C] border border-dashed border-[#2E3542] flex flex-col items-center justify-center p-4 text-center hover:border-[#60E0B1]/50 hover:bg-[#151921] transition-all group cursor-pointer"
                  onClick={() => setSlotToSelect(index)}
                >
                  <div className="w-12 h-12 rounded-xl bg-[#1B202A] border border-[#2E3542] group-hover:border-[#60E0B1] group-hover:scale-105 flex items-center justify-center mb-3 transition-all">
                    <Plus className="w-6 h-6 text-slate-400 group-hover:text-[#60E0B1]" />
                  </div>
                  <span className="text-xs font-semibold text-slate-300 group-hover:text-slate-100">
                    {index + 1}. Ekranı Ayarla
                  </span>
                  <span className="text-[11px] text-slate-500 mt-1">
                    Kanal seçmek için tıklayın
                  </span>
                </div>
              </div>
            );
          }

          return (
            <div
              key={index}
              onClick={() => setActiveSquadAudioIndex(index)}
              title={isAudioActive ? 'Ses bu ekranda' : 'Sesi bu ekrana vermek için tıkla'}
              className="relative h-full w-full border-4 border-[#0C0E12] overflow-hidden bg-transparent cursor-pointer"
            >
              {/* Active audio indicator frame over transparent viewport */}
              <div
                className={`pointer-events-none absolute inset-0 z-10 border transition-colors ${
                  isAudioActive
                    ? 'border-[#60E0B1] shadow-[inset_0_0_16px_rgba(96,224,177,0.25)]'
                    : 'border-[#2E3542]/70'
                }`}
              />

              {/* Overlay Header Controls */}
              <div
                onClick={(e) => e.stopPropagation()}
                className="absolute top-0 inset-x-0 h-9 bg-gradient-to-b from-black/80 via-black/40 to-transparent flex items-center justify-between px-3 z-20 pointer-events-auto"
              >
                <div className="flex items-center gap-2">
                  <span className="text-xs font-bold text-white drop-shadow">
                    {slotChannel}
                  </span>
                  {channelInfo?.is_live && (
                    <span className="flex items-center gap-1 text-[9px] font-bold text-[#60E0B1] px-1 rounded bg-black/60">
                      <Radio className="w-2 h-2" />
                      CANLI
                    </span>
                  )}
                </div>

                <div className="flex items-center gap-1">
                  <button
                    onClick={() => setActiveSquadAudioIndex(index)}
                    title={isAudioActive ? 'Ses Açık (Odakta)' : 'Sesi Bu Ekrana Ver'}
                    className={`p-1 rounded-md transition-colors ${
                      isAudioActive
                        ? 'bg-[#247553] text-[#60E0B1]'
                        : 'bg-black/60 text-slate-300 hover:text-white hover:bg-black/90'
                    }`}
                  >
                    {isAudioActive ? (
                      <Volume2 className="w-3.5 h-3.5" />
                    ) : (
                      <VolumeX className="w-3.5 h-3.5 text-slate-400" />
                    )}
                  </button>

                  <button
                    onClick={() => handleReloadSlot(index)}
                    title="Yenile"
                    className="p-1 rounded-md bg-black/60 text-slate-300 hover:text-white hover:bg-black/90 transition-colors"
                  >
                    <RefreshCw className="w-3.5 h-3.5" />
                  </button>

                  <button
                    onClick={() => clearSquadSlot(index)}
                    title="Kaldır"
                    className="p-1 rounded-md bg-black/60 text-slate-300 hover:text-rose-400 hover:bg-black/90 transition-colors"
                  >
                    <X className="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>

              {/* Native libmpv player slot */}
              <StreamVideo
                slotId={`squad-${index}`}
                channelName={slotChannel}
                muted={globalMuted || !isAudioActive}
                volume={volume}
                showControls={false}
                surfaceVisible={!isUpdateModalOpen}
                reloadToken={reloadKeys[index]}
                className="w-full h-full"
              />
            </div>
          );
        })}
      </div>

      {/* Select Channel Modal */}
      {slotToSelect !== null && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 backdrop-blur-sm p-4">
          <div className="w-full max-w-sm bg-[#151921] border border-[#2E3542] rounded-2xl p-5 shadow-2xl animate-in fade-in zoom-in-95 duration-150">
            <div className="flex items-center justify-between mb-4">
              <h3 className="text-sm font-bold text-slate-100">
                {slotToSelect + 1}. Ekrana Kanal Seç
              </h3>
              <button
                onClick={() => setSlotToSelect(null)}
                className="text-slate-400 hover:text-white"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <div className="space-y-1.5 max-h-60 overflow-y-auto custom-scrollbar pr-1">
              {pickerChannels.map((ch) => (
                <button
                  key={ch.channel_name}
                  onClick={() => {
                    setSquadSlot(slotToSelect, ch.channel_name);
                    setSlotToSelect(null);
                  }}
                  className="w-full flex items-center justify-between p-2.5 rounded-xl hover:bg-[#1B202A] border border-transparent hover:border-[#2E3542] transition-colors text-left"
                >
                  <div className="flex items-center gap-2.5 min-w-0">
                    <div className="w-7 h-7 rounded-lg overflow-hidden bg-[#101318] shrink-0 border border-[#2E3542]">
                      {ch.avatar_url ? (
                        <img
                          src={ch.avatar_url}
                          alt={ch.channel_name}
                          className="w-full h-full object-cover"
                        />
                      ) : (
                        <span className="w-full h-full flex items-center justify-center text-[10px] font-bold text-slate-400 uppercase">
                          {ch.channel_name.slice(0, 2)}
                        </span>
                      )}
                    </div>
                    <span className="text-xs font-semibold text-slate-200 truncate">
                      {ch.channel_name}
                    </span>
                  </div>

                  {ch.is_live && (
                    <span className="text-[10px] font-bold text-[#60E0B1] bg-[#247553]/40 px-1.5 py-0.5 rounded border border-[#247553]/60">
                      CANLI
                    </span>
                  )}
                </button>
              ))}
            </div>

            {liveChannels.length > 0 && channels.length > liveChannels.length && (
              <button
                onClick={() => setShowAllPicker((v) => !v)}
                className="mt-3 w-full text-[11px] font-semibold text-slate-400 hover:text-[#60E0B1] transition-colors"
              >
                {showAllPicker
                  ? `Yalnızca canlıları göster (${liveChannels.length})`
                  : `Tüm kanalları göster (${channels.length})`}
              </button>
            )}
          </div>
        </div>
      )}
    </div>
  );
};
