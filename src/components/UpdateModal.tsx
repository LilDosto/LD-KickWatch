import React from 'react';
import { motion, AnimatePresence } from 'framer-motion';
import { Download, RefreshCw, X, Sparkles, CheckCircle2, AlertCircle } from 'lucide-react';
import { useAppStore } from '../store/appStore';

function formatBytes(bytes: number): string {
  if (bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB'];
  const i = Math.floor(Math.log(bytes) / Math.log(1024));
  return `${(bytes / Math.pow(1024, i)).toFixed(1)} ${units[i]}`;
}

export const UpdateModal: React.FC = () => {
  const {
    isUpdateModalOpen,
    dismissUpdateModal,
    updateInfo,
    updateProgress,
    startUpdateInstall,
  } = useAppStore();

  if (!isUpdateModalOpen || !updateInfo) {
    return null;
  }

  const isBusy =
    updateProgress.status === 'downloading' ||
    updateProgress.status === 'installing' ||
    updateProgress.status === 'ready';

  return (
    <AnimatePresence>
      <div className="fixed inset-0 z-50 flex items-center justify-center p-4 bg-black/75 backdrop-blur-md">
        <motion.div
          initial={{ opacity: 0, scale: 0.95, y: 15 }}
          animate={{ opacity: 1, scale: 1, y: 0 }}
          exit={{ opacity: 0, scale: 0.95, y: 15 }}
          transition={{ duration: 0.2 }}
          className="relative w-full max-w-lg overflow-hidden rounded-2xl border border-white/10 bg-[#151921] shadow-2xl shadow-black/80"
        >
          {/* Top Decorative Gradient */}
          <div className="h-1.5 w-full bg-gradient-to-r from-emerald-500 via-teal-400 to-[#60E0B1]" />

          {/* Header */}
          <div className="flex items-start justify-between p-6 pb-4">
            <div className="flex items-center gap-3.5">
              <div className="flex h-11 w-11 items-center justify-center rounded-xl bg-[#1B202A] border border-[#2E3542] text-[#60E0B1] shadow-inner">
                {updateProgress.status === 'ready' ? (
                  <CheckCircle2 className="h-6 w-6 text-emerald-400" />
                ) : updateProgress.status === 'error' ? (
                  <AlertCircle className="h-6 w-6 text-rose-400" />
                ) : (
                  <Sparkles className="h-6 w-6 text-[#60E0B1]" />
                )}
              </div>
              <div>
                <h3 className="text-lg font-bold text-white tracking-wide flex items-center gap-2">
                  Yeni Güncelleme Mevcut
                </h3>
                <div className="flex items-center gap-2 mt-0.5">
                  <span className="text-xs text-zinc-400 font-mono">
                    v{updateInfo.currentVersion}
                  </span>
                  <span className="text-xs text-zinc-500">→</span>
                  <span className="text-xs font-semibold px-2 py-0.5 rounded-full bg-[#247553] text-[#60E0B1] border border-[#60E0B1]/30 font-mono">
                    v{updateInfo.version}
                  </span>
                </div>
              </div>
            </div>

            {!isBusy && (
              <button
                onClick={dismissUpdateModal}
                className="rounded-lg p-1.5 text-zinc-400 hover:bg-white/5 hover:text-white transition-colors"
                title="Kapat"
              >
                <X className="h-5 w-5" />
              </button>
            )}
          </div>

          {/* Release Notes */}
          <div className="px-6 py-2">
            <div className="text-xs font-semibold uppercase tracking-wider text-zinc-400 mb-2">
              Sürüm Notları
            </div>
            <div className="max-h-48 overflow-y-auto rounded-xl bg-[#101318] border border-[#2E3542]/70 p-3.5 text-xs text-zinc-300 leading-relaxed space-y-1 scrollbar-thin">
              {updateInfo.body ? (
                <div className="whitespace-pre-wrap font-sans">{updateInfo.body}</div>
              ) : (
                <p className="text-zinc-500 italic">Bu sürüm için detaylı sürüm notu eklenmedi.</p>
              )}
            </div>
          </div>

          {/* Progress / Status Area */}
          <div className="px-6 py-4">
            {updateProgress.status === 'downloading' && (
              <div className="space-y-2">
                <div className="flex justify-between text-xs text-zinc-300 font-medium">
                  <span className="flex items-center gap-1.5">
                    <RefreshCw className="h-3.5 w-3.5 animate-spin text-[#60E0B1]" />
                    Güncelleme İndiriliyor...
                  </span>
                  <span className="font-mono text-zinc-400">
                    {formatBytes(updateProgress.downloadedBytes)} / {formatBytes(updateProgress.totalBytes)} ({updateProgress.percentage}%)
                  </span>
                </div>
                {/* Progress Bar Container */}
                <div className="h-2.5 w-full overflow-hidden rounded-full bg-[#101318] border border-white/5">
                  <motion.div
                    className="h-full bg-gradient-to-r from-emerald-500 to-[#60E0B1] rounded-full shadow-[0_0_12px_rgba(96,224,177,0.5)]"
                    style={{ width: `${updateProgress.percentage}%` }}
                    transition={{ ease: 'easeOut', duration: 0.2 }}
                  />
                </div>
              </div>
            )}

            {updateProgress.status === 'installing' && (
              <div className="flex items-center gap-3 rounded-xl bg-[#101318] border border-emerald-500/20 p-3 text-xs text-emerald-300">
                <RefreshCw className="h-4 w-4 animate-spin text-[#60E0B1]" />
                <span>Güncelleme paketi sisteme uygulanıyor, lütfen bekleyin...</span>
              </div>
            )}

            {updateProgress.status === 'ready' && (
              <div className="flex items-center gap-3 rounded-xl bg-[#247553]/20 border border-emerald-500/40 p-3 text-xs text-emerald-200">
                <CheckCircle2 className="h-4 w-4 text-emerald-400 flex-shrink-0" />
                <span>Güncelleme başarıyla tamamlandı. Uygulama yeniden başlatılıyor...</span>
              </div>
            )}

            {updateProgress.status === 'error' && (
              <div className="flex items-center gap-2.5 rounded-xl bg-rose-950/30 border border-rose-500/30 p-3 text-xs text-rose-300">
                <AlertCircle className="h-4 w-4 text-rose-400 flex-shrink-0" />
                <span>{updateProgress.errorMessage || 'Güncelleme sırasında beklenmedik bir hata oluştu.'}</span>
              </div>
            )}
          </div>

          {/* Footer Actions */}
          <div className="flex items-center justify-end gap-3 px-6 py-4 border-t border-white/5 bg-[#101318]/50">
            {!isBusy && (
              <button
                type="button"
                onClick={dismissUpdateModal}
                className="px-4 py-2 rounded-xl text-xs font-medium text-zinc-400 hover:text-white hover:bg-white/5 transition-colors"
              >
                Daha Sonra
              </button>
            )}

            {updateProgress.status === 'error' && (
              <button
                type="button"
                onClick={() => startUpdateInstall()}
                className="flex items-center gap-2 px-4 py-2 rounded-xl text-xs font-semibold bg-rose-600 hover:bg-rose-500 text-white shadow-lg shadow-rose-950/50 transition-all active:scale-95"
              >
                <RefreshCw className="h-3.5 w-3.5" />
                Tekrar Dene
              </button>
            )}

            {(updateProgress.status === 'available' || updateProgress.status === 'idle') && (
              <button
                type="button"
                onClick={() => startUpdateInstall()}
                className="flex items-center gap-2 px-5 py-2.5 rounded-xl text-xs font-semibold bg-gradient-to-r from-[#247553] to-[#4CE0AC] text-zinc-950 hover:brightness-110 shadow-lg shadow-emerald-950/40 transition-all active:scale-95"
              >
                <Download className="h-3.5 w-3.5 text-zinc-950" />
                Şimdi Güncelle
              </button>
            )}

            {isBusy && updateProgress.status !== 'ready' && (
              <button
                type="button"
                disabled
                className="flex items-center gap-2 px-5 py-2.5 rounded-xl text-xs font-semibold bg-zinc-800 text-zinc-400 cursor-not-allowed"
              >
                <RefreshCw className="h-3.5 w-3.5 animate-spin" />
                İşlem Yapılıyor...
              </button>
            )}
          </div>
        </motion.div>
      </div>
    </AnimatePresence>
  );
};
