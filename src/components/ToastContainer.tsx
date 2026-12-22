import React from 'react';
import {
  CheckCircle2,
  AlertCircle,
  AlertTriangle,
  Info,
  X,
} from 'lucide-react';
import { useAppStore } from '../store/appStore';
import type { ToastMessage } from '../types';

export const ToastContainer: React.FC = () => {
  const toasts = useAppStore((s) => s.toasts);
  const removeToast = useAppStore((s) => s.removeToast);

  if (toasts.length === 0) return null;

  return (
    <div className="fixed bottom-4 right-4 z-50 flex flex-col gap-2 max-w-sm w-full pointer-events-none select-none">
      {toasts.map((toast) => (
        <ToastItem
          key={toast.id}
          toast={toast}
          onClose={() => removeToast(toast.id)}
        />
      ))}
    </div>
  );
};

const ToastItem: React.FC<{ toast: ToastMessage; onClose: () => void }> = ({
  toast,
  onClose,
}) => {
  const icons = {
    success: <CheckCircle2 className="w-4 h-4 text-[#60E0B1] shrink-0 mt-0.5" />,
    error: <AlertCircle className="w-4 h-4 text-rose-400 shrink-0 mt-0.5" />,
    warning: <AlertTriangle className="w-4 h-4 text-amber-400 shrink-0 mt-0.5" />,
    info: <Info className="w-4 h-4 text-sky-400 shrink-0 mt-0.5" />,
  };

  const borderColors = {
    success: 'border-[#247553]/70',
    error: 'border-rose-500/50',
    warning: 'border-amber-500/50',
    info: 'border-sky-500/50',
  };

  return (
    <div
      className={`pointer-events-auto flex items-start justify-between gap-3 p-3.5 rounded-2xl bg-[#151921]/95 backdrop-blur-md border ${
        borderColors[toast.type]
      } shadow-2xl animate-in slide-in-from-bottom-2 duration-150`}
    >
      <div className="flex items-start gap-2.5 min-w-0">
        {icons[toast.type]}
        <div className="min-w-0">
          <h4 className="text-xs font-bold text-slate-100">{toast.title}</h4>
          {toast.message && (
            <p className="text-[11px] text-slate-300 mt-0.5 break-words leading-tight">
              {toast.message}
            </p>
          )}
        </div>
      </div>

      <button
        onClick={onClose}
        className="text-slate-400 hover:text-white p-1 rounded-lg transition-colors"
      >
        <X className="w-3.5 h-3.5" />
      </button>
    </div>
  );
};
