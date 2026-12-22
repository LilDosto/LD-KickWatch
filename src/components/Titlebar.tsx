import React, { useState, useEffect } from 'react';
import { Minus, Square, Copy, X, Radio } from 'lucide-react';
import { tauriApi } from '../lib/tauri';
import { useAppStore } from '../store/appStore';

export const Titlebar: React.FC = () => {
  const [isMaximized, setIsMaximized] = useState(false);
  const activeStream = useAppStore((s) => s.activeStream);
  const isPlaying = useAppStore((s) => s.isPlaying);

  useEffect(() => {
    tauriApi.isWindowMaximized().then(setIsMaximized).catch(() => {});
  }, []);

  const handleMinimize = async (e: React.MouseEvent) => {
    e.stopPropagation();
    try {
      await tauriApi.minimizeWindow();
    } catch (err) {
      console.error('Minimize error:', err);
    }
  };

  const handleToggleMaximize = async (e?: React.MouseEvent) => {
    if (e) e.stopPropagation();
    try {
      const maximized = await tauriApi.toggleMaximize();
      setIsMaximized(maximized);
    } catch (err) {
      console.error('Maximize error:', err);
    }
  };

  const handleClose = async (e: React.MouseEvent) => {
    e.stopPropagation();
    try {
      await tauriApi.closeWindow();
    } catch (err) {
      console.error('Close error:', err);
    }
  };

  return (
    <header className="h-10 select-none bg-[#101318] border-b border-[#2E3542]/50 flex items-center justify-between px-3 z-50 shrink-0">
      {/* Brand & Status (Draggable) */}
      <div
        data-tauri-drag-region
        onDoubleClick={() => handleToggleMaximize()}
        className="flex items-center gap-2.5 h-full"
      >
        <img
          src="/logo.png"
          alt="LD KickWatch"
          className="w-6 h-6 rounded-md object-contain pointer-events-none drop-shadow-[0_0_8px_rgba(96,224,177,0.35)]"
        />
        <div className="flex items-center gap-2 pointer-events-none">
          <span className="text-xs font-bold tracking-wider text-slate-100">
            LD <span className="text-[#60E0B1]">KICKWATCH</span>
          </span>
          <span className="text-[10px] font-medium px-1.5 py-0.5 rounded bg-[#1B202A] text-slate-400 border border-[#2E3542]">
            v2.6.13
          </span>
        </div>

        {isPlaying && activeStream && (
          <div className="flex items-center gap-1.5 ml-3 px-2 py-0.5 rounded-full bg-[#151921] border border-[#247553]/40 animate-pulse pointer-events-none">
            <Radio className="w-3 h-3 text-[#60E0B1]" />
            <span className="text-[11px] font-medium text-[#60E0B1] max-w-[200px] truncate">
              {activeStream.channel_name}
            </span>
            {activeStream.viewers > 0 && (
              <span className="text-[10px] text-slate-400">
                ({activeStream.viewers.toLocaleString()})
              </span>
            )}
          </div>
        )}
      </div>

      {/* Flexible Drag Spacer */}
      <div
        data-tauri-drag-region
        onDoubleClick={() => handleToggleMaximize()}
        className="flex-1 h-full"
      />

      {/* Window Controls (Non-draggable) */}
      <div className="flex items-center h-full -mr-3 relative z-50">
        <button
          type="button"
          onClick={handleMinimize}
          onMouseDown={(e) => e.stopPropagation()}
          className="h-full px-3.5 flex items-center justify-center text-slate-400 hover:text-slate-100 hover:bg-[#1B202A] transition-colors cursor-pointer"
          title="Küçült"
        >
          <Minus className="w-3.5 h-3.5 pointer-events-none" />
        </button>

        <button
          type="button"
          onClick={handleToggleMaximize}
          onMouseDown={(e) => e.stopPropagation()}
          className="h-full px-3.5 flex items-center justify-center text-slate-400 hover:text-slate-100 hover:bg-[#1B202A] transition-colors cursor-pointer"
          title={isMaximized ? 'Aşağı Geri Getir' : 'Ekranı Kapla'}
        >
          {isMaximized ? (
            <Copy className="w-3.5 h-3.5 rotate-180 pointer-events-none" />
          ) : (
            <Square className="w-3 h-3 pointer-events-none" />
          )}
        </button>

        <button
          type="button"
          onClick={handleClose}
          onMouseDown={(e) => e.stopPropagation()}
          className="h-full px-4 flex items-center justify-center text-slate-400 hover:text-white hover:bg-rose-600 transition-colors cursor-pointer"
          title="Kapat"
        >
          <X className="w-4 h-4 pointer-events-none" />
        </button>
      </div>
    </header>
  );
};
