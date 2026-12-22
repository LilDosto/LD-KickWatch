import React from 'react';
import { motion, AnimatePresence } from 'framer-motion';
import { Sparkles, ArrowRight, X } from 'lucide-react';
import { useAppStore } from '../store/appStore';
import { LANDING_URL, openExternal } from '../lib/site';

export const UpdateBanner: React.FC = () => {
  const isUpdateBannerVisible = useAppStore((s) => s.isUpdateBannerVisible);
  const updateInfo = useAppStore((s) => s.updateInfo);
  const dismissUpdateBanner = useAppStore((s) => s.dismissUpdateBanner);
  const setIsUpdateModalOpen = useAppStore((s) => s.setIsUpdateModalOpen);

  if (!isUpdateBannerVisible || !updateInfo) return null;

  return (
    <AnimatePresence>
      <motion.div
        initial={{ opacity: 0, y: -14 }}
        animate={{ opacity: 1, y: 0 }}
        exit={{ opacity: 0, y: -14 }}
        transition={{ duration: 0.2 }}
        className="relative z-40 border-b border-[#2E3542]/70 bg-[#151921]"
      >
        <div className="share-banner-inner flex items-center justify-between gap-3 px-4 py-2">
          <button
            type="button"
            onClick={() => openExternal(LANDING_URL)}
            title="Yeni sürümü web sitesinde incele"
            className="flex items-center gap-3 min-w-0 text-left flex-1 group"
          >
            <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-[#247553]/30 border border-[#60E0B1]/40 text-[#60E0B1]">
              <Sparkles className="h-3.5 w-3.5" />
            </span>
            <span className="min-w-0">
              <span className="block truncate text-xs font-semibold text-[#60E0B1] group-hover:underline">
                Yeni sürüm yayınlandı: {updateInfo.version}
              </span>
              <span className="block truncate text-[11px] text-slate-400">
                Sürüm notlarını görmek ve indirmek için tıklayın
              </span>
            </span>
          </button>

          <div className="flex items-center gap-2 flex-shrink-0">
            <button
              type="button"
              onClick={() => {
                setIsUpdateModalOpen(true);
                dismissUpdateBanner();
              }}
              className="flex items-center gap-1.5 px-3 py-1 rounded-lg bg-[#247553] hover:bg-[#2e8f66] text-[#60E0B1] hover:text-white font-medium text-xs border border-[#60E0B1]/30 transition-all active:scale-95 shadow-sm"
            >
              <span>Güncelle</span>
              <ArrowRight className="h-3.5 w-3.5" />
            </button>

            <button
              type="button"
              onClick={dismissUpdateBanner}
              className="p-1 rounded-lg text-zinc-500 hover:text-zinc-300 hover:bg-white/5 transition-colors"
              title="Kapat"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>
      </motion.div>
    </AnimatePresence>
  );
};
