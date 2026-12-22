import React, { useState, useEffect } from 'react';
import {
  Settings,
  Volume2,
  Bell,
  PlaySquare,
  Clock,
  Save,
  RotateCcw,
  ExternalLink,
  FolderOpen,
  Monitor,
  Sparkles,
  RefreshCw,
  Copy,
  Terminal,
  Target,
} from 'lucide-react';
import { tauriApi } from '../lib/tauri';
import { useAppStore } from '../store/appStore';
import type { AppConfig } from '../types';

export const SettingsView: React.FC = () => {
  const config = useAppStore((s) => s.config);
  const saveConfig = useAppStore((s) => s.saveConfig);
  const addToast = useAppStore((s) => s.addToast);
  const checkForUpdates = useAppStore((s) => s.checkForUpdates);
  const updateProgress = useAppStore((s) => s.updateProgress);

  const [form, setForm] = useState<AppConfig | null>(null);
  const [isPlayingTestSound, setIsPlayingTestSound] = useState(false);
  const [isCopyingLogs, setIsCopyingLogs] = useState(false);

  useEffect(() => {
    if (config) {
      setForm({ ...config });
    }
  }, [config]);

  if (!form) {
    return (
      <div className="flex-1 flex items-center justify-center bg-[#101318]">
        <span className="text-xs text-slate-400 animate-pulse">
          Ayarlar yükleniyor...
        </span>
      </div>
    );
  }

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    await saveConfig(form);
  };

  const handleTestSound = async () => {
    try {
      setIsPlayingTestSound(true);
      await tauriApi.playTestSound(form.custom_sound_path || undefined, false);
      setTimeout(() => setIsPlayingTestSound(false), 800);
    } catch (err: any) {
      setIsPlayingTestSound(false);
      addToast({
        type: 'error',
        title: 'Ses Çalınamadı',
        message: err?.toString(),
      });
    }
  };

  const handleCreateShortcut = async () => {
    try {
      const msg = await tauriApi.createDesktopShortcut();
      addToast({
        type: 'success',
        title: 'Kısayol Oluşturuldu',
        message: msg,
      });
    } catch (err: any) {
      addToast({
        type: 'error',
        title: 'Kısayol Hatası',
        message: err?.toString(),
      });
    }
  };

  const handleOpenLogs = async () => {
    try {
      await tauriApi.openLogsDir();
    } catch (err: any) {
      addToast({
        type: 'error',
        title: 'Klasör Açılamadı',
        message: err?.toString(),
      });
    }
  };

  const handleCopyLogs = async () => {
    try {
      setIsCopyingLogs(true);
      const lines = await tauriApi.getRecentLogs();
      const report = lines.length > 0 ? lines.join('\n') : 'Henüz kaydedilmiş günlük verisi bulunmuyor.';
      await navigator.clipboard.writeText(report);
      setIsCopyingLogs(false);
      addToast({
        type: 'success',
        title: 'Hata Raporu Kopyalandı',
        message: `${lines.length} satırlık teşhis günlüğü panoya kopyalandı`,
      });
    } catch (err: any) {
      setIsCopyingLogs(false);
      addToast({
        type: 'error',
        title: 'Kopyalanamadı',
        message: err?.toString(),
      });
    }
  };

  const handleReset = async () => {
    if (confirm('Tüm ayarları varsayılan fabrika ayarlarına sıfırlamak istediğinize emin misiniz?')) {
      try {
        const defaultCfg = await tauriApi.resetConfig();
        setForm({ ...defaultCfg });
        addToast({
          type: 'info',
          title: 'Sıfırlandı',
          message: 'Tüm ayarlar varsayılana getirildi',
        });
      } catch (err: any) {
        addToast({
          type: 'error',
          title: 'Hata',
          message: err?.toString(),
        });
      }
    }
  };

  return (
    <div className="flex-1 flex flex-col h-full overflow-hidden bg-[#101318] select-none">
      {/* Settings Header */}
      <div className="h-14 px-6 bg-[#151921] border-b border-[#2E3542]/50 flex items-center justify-between shrink-0">
        <div className="flex items-center gap-2.5">
          <Settings className="w-5 h-5 text-[#60E0B1]" />
          <div>
            <h2 className="text-sm font-bold text-slate-100">Uygulama Ayarları</h2>
            <p className="text-[11px] text-slate-400">
              Oynatıcı, bildirim, ses ve sistem tercihleri
            </p>
          </div>
        </div>

        <button
          onClick={handleSave}
          className="px-4 py-2 rounded-xl bg-gradient-to-r from-[#247553] to-[#4CE0AC] text-[#101318] text-xs font-bold hover:brightness-110 active:scale-95 transition-all shadow-[0_0_15px_rgba(96,224,177,0.3)] flex items-center gap-1.5"
        >
          <Save className="w-4 h-4 stroke-[2.5]" />
          <span>Ayarları Kaydet</span>
        </button>
      </div>

      {/* Form Body */}
      <div className="flex-1 overflow-y-auto p-6 space-y-6 max-w-4xl custom-scrollbar">
        {/* Section: Oynatıcı Tercihleri */}
        <section className="bg-[#151921] border border-[#2E3542]/60 rounded-2xl p-5 space-y-4">
          <h3 className="text-xs font-bold text-slate-200 uppercase tracking-wider flex items-center gap-2">
            <PlaySquare className="w-4 h-4 text-[#60E0B1]" />
            Yayın Oynatıcı Seçimi & Kalite
          </h3>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
            <div>
              <label className="block text-xs font-medium text-slate-300 mb-1.5">
                Varsayılan Oynatıcı
              </label>
              <select
                value={form.player_type || form.player_choice || 'internal'}
                onChange={(e) =>
                  setForm({
                    ...form,
                    player_type: e.target.value as any,
                    player_choice: e.target.value,
                  })
                }
                className="w-full h-10 px-3 rounded-xl bg-[#1B202A] border border-[#2E3542] text-xs text-slate-200 focus:outline-none focus:border-[#60E0B1]"
              >
                <option value="internal">Uygulama İçi Native Oynatıcı (libmpv D3D11VA)</option>
                <option value="vlc">VLC Media Player (Harici)</option>
                <option value="mpv">MPV Player (Harici)</option>
                <option value="streamlink">Streamlink CLI</option>
              </select>
            </div>

            <div>
              <label className="block text-xs font-medium text-slate-300 mb-1.5">
                Varsayılan Kalite
              </label>
              <select
                value={form.default_quality || form.stream_quality || 'best'}
                onChange={(e) =>
                  setForm({
                    ...form,
                    default_quality: e.target.value,
                    stream_quality: e.target.value,
                  })
                }
                className="w-full h-10 px-3 rounded-xl bg-[#1B202A] border border-[#2E3542] text-xs text-slate-200 focus:outline-none focus:border-[#60E0B1]"
              >
                <option value="best">En Yüksek (1080p60 / Kaynak)</option>
                <option value="720p60">720p 60 FPS</option>
                <option value="720p">720p HD</option>
                <option value="480p">480p</option>
                <option value="360p">360p</option>
                <option value="worst">En Düşük (Düşük Bant Genişliği)</option>
              </select>
            </div>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-3 gap-3 pt-2">
            <div>
              <label className="block text-[11px] font-medium text-slate-400 mb-1">
                Özel VLC Yolu (İsteğe Bağlı)
              </label>
              <input
                type="text"
                placeholder="C:\Program Files\VideoLAN\VLC\vlc.exe"
                value={form.vlc_path || ''}
                onChange={(e) => setForm({ ...form, vlc_path: e.target.value })}
                className="w-full h-9 px-3 rounded-xl bg-[#1B202A] border border-[#2E3542] text-xs text-slate-200 focus:outline-none focus:border-[#60E0B1]"
              />
            </div>

            <div>
              <label className="block text-[11px] font-medium text-slate-400 mb-1">
                Özel MPV Yolu (İsteğe Bağlı)
              </label>
              <input
                type="text"
                placeholder="C:\Program Files\mpv\mpv.exe"
                value={form.mpv_path || ''}
                onChange={(e) => setForm({ ...form, mpv_path: e.target.value })}
                className="w-full h-9 px-3 rounded-xl bg-[#1B202A] border border-[#2E3542] text-xs text-slate-200 focus:outline-none focus:border-[#60E0B1]"
              />
            </div>

            <div>
              <label className="block text-[11px] font-medium text-slate-400 mb-1">
                Özel Streamlink Yolu (İsteğe Bağlı)
              </label>
              <input
                type="text"
                placeholder="C:\Program Files\Streamlink\bin\streamlink.exe"
                value={form.streamlink_path || ''}
                onChange={(e) => setForm({ ...form, streamlink_path: e.target.value })}
                className="w-full h-9 px-3 rounded-xl bg-[#1B202A] border border-[#2E3542] text-xs text-slate-200 focus:outline-none focus:border-[#60E0B1]"
              />
            </div>
          </div>

          {/* Custom player arguments */}
          <div className="pt-2">
            <label className="block text-[11px] font-medium text-slate-300 mb-1 flex items-center gap-1.5">
              <Terminal className="w-3.5 h-3.5 text-[#60E0B1]" />
              <span>Ek Oynatıcı Argümanları (VLC / MPV / Streamlink)</span>
            </label>
            <input
              type="text"
              placeholder="ör. --network-caching=1000 --hwdec=auto"
              value={form.custom_player_args || ''}
              onChange={(e) => setForm({ ...form, custom_player_args: e.target.value })}
              className="w-full h-9 px-3 rounded-xl bg-[#1B202A] border border-[#2E3542] text-xs text-slate-200 focus:outline-none focus:border-[#60E0B1] font-mono"
            />
            <span className="text-[10px] text-slate-500 mt-1 block">
              Harici oynatıcı başlatılırken eklenecek güvenli komut satırı parametreleri.
            </span>
          </div>
        </section>

        {/* Section: Yoklama & Yenileme */}
        <section className="bg-[#151921] border border-[#2E3542]/60 rounded-2xl p-5 space-y-4">
          <h3 className="text-xs font-bold text-slate-200 uppercase tracking-wider flex items-center gap-2">
            <Clock className="w-4 h-4 text-[#60E0B1]" />
            Arka Plan Yoklama & Yenileme
          </h3>

          <div className="flex items-center justify-between gap-4">
            <div className="max-w-md">
              <span className="text-xs font-semibold text-slate-200 block">
                Otomatik Canlı Yayın Kontrolü Aralığı
              </span>
              <span className="text-[11px] text-slate-400">
                Kick API'den favori kanalların durumunu otomatik kontrol etme sıklığı.
              </span>
            </div>

            <div className="flex items-center gap-2 shrink-0">
              <input
                type="number"
                min={15}
                max={300}
                value={form.refresh_interval_seconds}
                onChange={(e) =>
                  setForm({
                    ...form,
                    refresh_interval_seconds: Math.max(15, parseInt(e.target.value) || 60),
                  })
                }
                className="w-20 h-10 px-3 rounded-xl bg-[#1B202A] border border-[#2E3542] text-xs text-center font-bold text-[#60E0B1] focus:outline-none focus:border-[#60E0B1]"
              />
              <span className="text-xs text-slate-400">saniye</span>
            </div>
          </div>
        </section>

        {/* Section: Bildirimler ve Sesler */}
        <section className="bg-[#151921] border border-[#2E3542]/60 rounded-2xl p-5 space-y-4">
          <h3 className="text-xs font-bold text-slate-200 uppercase tracking-wider flex items-center gap-2">
            <Bell className="w-4 h-4 text-[#60E0B1]" />
            Canlı Bildirimleri & Ses Uyarıları
          </h3>

          <div className="space-y-3">
            {/* Desktop Notifications Toggle */}
            <label className="flex items-center justify-between p-3 rounded-xl bg-[#1B202A]/60 hover:bg-[#1B202A] transition-colors cursor-pointer">
              <div>
                <span className="text-xs font-semibold text-slate-200 block">
                  Windows Masaüstü Bildirimleri
                </span>
                <span className="text-[11px] text-slate-400">
                  Takip ettiğiniz bir yayıncı canlı yayına başladığında sistem bildirimi göster.
                </span>
              </div>
              <input
                type="checkbox"
                checked={form.notifications_enabled}
                onChange={(e) =>
                  setForm({ ...form, notifications_enabled: e.target.checked })
                }
                className="w-4 h-4 rounded text-[#60E0B1] accent-[#60E0B1] cursor-pointer"
              />
            </label>

            {/* Notify on category change */}
            <label className="flex items-center justify-between p-3 rounded-xl bg-[#1B202A]/60 hover:bg-[#1B202A] transition-colors cursor-pointer">
              <div>
                <span className="text-xs font-semibold text-slate-200 block">
                  Kategori Değişiklik Bildirimi
                </span>
                <span className="text-[11px] text-slate-400">
                  Yayındaki kanal oyun veya kategori değiştirdiğinde haber ver.
                </span>
              </div>
              <input
                type="checkbox"
                checked={form.notify_on_category_change ?? false}
                onChange={(e) =>
                  setForm({ ...form, notify_on_category_change: e.target.checked })
                }
                className="w-4 h-4 rounded text-[#60E0B1] accent-[#60E0B1] cursor-pointer"
              />
            </label>

            {/* Keyword alerts */}
            <div className="p-3 rounded-xl bg-[#1B202A]/60 space-y-2">
              <div className="flex items-center gap-1.5">
                <Target className="w-3.5 h-3.5 text-[#60E0B1]" />
                <span className="text-xs font-semibold text-slate-200">
                  Özel Anahtar Kelime Uyarıları (Hedef Takibi)
                </span>
              </div>
              <span className="text-[11px] text-slate-400 block">
                Yayın başlığında veya kategorisinde geçtiğinde acil bildirim tetiklenecek kelimeler (virgülle ayırın):
              </span>
              <input
                type="text"
                placeholder="ör. çekiliş, turnuva, drop, giveaway"
                value={form.alert_keywords || ''}
                onChange={(e) => setForm({ ...form, alert_keywords: e.target.value })}
                className="w-full h-9 px-3 rounded-xl bg-[#13161C] border border-[#2E3542] text-xs text-slate-200 focus:outline-none focus:border-[#60E0B1]"
              />
            </div>

            {/* Sound Notifications Toggle */}
            <label className="flex items-center justify-between p-3 rounded-xl bg-[#1B202A]/60 hover:bg-[#1B202A] transition-colors cursor-pointer">
              <div>
                <span className="text-xs font-semibold text-slate-200 block">
                  Sesli Uyarı Çal
                </span>
                <span className="text-[11px] text-slate-400">
                  Yayın başladığında yumuşak çift tonlu polifonik melodi çal.
                </span>
              </div>
              <input
                type="checkbox"
                checked={form.sound_notifications_enabled ?? form.sound_enabled ?? true}
                onChange={(e) =>
                  setForm({
                    ...form,
                    sound_notifications_enabled: e.target.checked,
                    sound_enabled: e.target.checked,
                  })
                }
                className="w-4 h-4 rounded text-[#60E0B1] accent-[#60E0B1] cursor-pointer"
              />
            </label>

            {/* Test sound button */}
            <div className="flex items-center justify-between pt-1">
              <div>
                <span className="text-xs font-medium text-slate-300 block">
                  Özel Ses Dosyası (WAV / MP3)
                </span>
                <span className="text-[10px] text-slate-500">
                  Boş bırakılırsa LD KickWatch çift tonlu sentez sesi kullanılır.
                </span>
              </div>

              <button
                type="button"
                onClick={handleTestSound}
                disabled={isPlayingTestSound}
                className="px-3 py-1.5 rounded-xl bg-[#1B202A] border border-[#2E3542] text-xs font-medium text-slate-300 hover:text-[#60E0B1] hover:border-[#60E0B1]/50 transition-colors flex items-center gap-1.5"
              >
                <Volume2 className={`w-3.5 h-3.5 ${isPlayingTestSound ? 'text-[#60E0B1] animate-bounce' : ''}`} />
                <span>Test Sesi Çal</span>
              </button>
            </div>
          </div>
        </section>

        {/* Section: Otomatik Güncelleme (Self-Hosted OTA) */}
        <section className="bg-[#151921] border border-[#2E3542]/60 rounded-2xl p-5 space-y-4">
          <div className="flex items-center justify-between">
            <h3 className="text-xs font-bold text-slate-200 uppercase tracking-wider flex items-center gap-2">
              <Sparkles className="w-4 h-4 text-[#60E0B1]" />
              Otomatik Güncelleme (OTA) & Sürüm
            </h3>
            <span className="text-[11px] font-mono px-2 py-0.5 rounded-full bg-[#1B202A] border border-[#2E3542] text-zinc-400">
              Mevcut Sürüm: <strong className="text-[#60E0B1]">v2.6.13</strong>
            </span>
          </div>

          <div className="space-y-3 pt-1">
            <label className="flex items-center justify-between cursor-pointer p-3 rounded-xl bg-[#101318]/60 border border-[#2E3542]/40 hover:border-[#60E0B1]/30 transition-all">
              <div>
                <span className="text-xs font-semibold text-slate-200 block">
                  Uygulama Açılırken Otomatik Güncelle
                </span>
                <span className="text-[11px] text-slate-400">
                  Uygulama başladığında sessizce yeni sürümü kontrol eder. Yeni sürüm varsa otomatik olarak indirip günceller.
                </span>
              </div>
              <input
                type="checkbox"
                checked={form.auto_update_on_startup ?? true}
                onChange={(e) =>
                  setForm({
                    ...form,
                    auto_update_on_startup: e.target.checked,
                  })
                }
                className="w-4 h-4 rounded text-[#60E0B1] accent-[#60E0B1] cursor-pointer"
              />
            </label>

            <div className="flex flex-wrap items-center justify-between gap-3 pt-2">
              <div className="text-[11px] text-slate-500">
                Güncellemeler doğrudan <span className="font-mono text-zinc-400">ttmadethat.shop</span> sunucusundan şifrelenmiş Minisign imzasıyla indirilir.
              </div>

              <button
                type="button"
                onClick={() => checkForUpdates(true)}
                disabled={updateProgress.status === 'checking'}
                className="px-4 py-2 rounded-xl bg-[#247553] hover:bg-[#2e8f66] border border-[#60E0B1]/40 text-xs font-semibold text-[#60E0B1] hover:text-white transition-all flex items-center gap-2 shadow-sm active:scale-95 disabled:opacity-50 disabled:cursor-not-allowed"
              >
                <RefreshCw className={`w-3.5 h-3.5 ${updateProgress.status === 'checking' ? 'animate-spin' : ''}`} />
                <span>{updateProgress.status === 'checking' ? 'Kontrol Ediliyor...' : 'Güncellemeleri Şimdi Kontrol Et'}</span>
              </button>
            </div>
          </div>
        </section>

        {/* Section: Sistem & Kısayollar */}
        <section className="bg-[#151921] border border-[#2E3542]/60 rounded-2xl p-5 space-y-4">
          <h3 className="text-xs font-bold text-slate-200 uppercase tracking-wider flex items-center gap-2">
            <Monitor className="w-4 h-4 text-[#60E0B1]" />
            Sistem Entegrasyonu, Günlükler & Araçlar
          </h3>

          <label className="flex items-center justify-between p-3 rounded-xl bg-[#1B202A]/60 hover:bg-[#1B202A] transition-colors cursor-pointer">
            <div>
              <span className="text-xs font-semibold text-slate-200 block">
                Kapatınca Sistem Tepsisine Küçült
              </span>
              <span className="text-[11px] text-slate-400">
                Açıkken kapat (X) tuşu uygulamayı tamamen kapatmak yerine sağ alt sistem tepsisine gizler.
              </span>
            </div>
            <input
              type="checkbox"
              checked={form.minimize_to_tray ?? false}
              onChange={(e) =>
                setForm({ ...form, minimize_to_tray: e.target.checked })
              }
              className="w-4 h-4 rounded text-[#60E0B1] accent-[#60E0B1] cursor-pointer"
            />
          </label>

          <div className="flex flex-wrap items-center gap-3">
            <button
              type="button"
              onClick={handleCreateShortcut}
              className="px-4 py-2 rounded-xl bg-[#1B202A] border border-[#2E3542] text-xs font-semibold text-slate-200 hover:text-[#60E0B1] hover:border-[#60E0B1]/50 transition-all flex items-center gap-2"
            >
              <ExternalLink className="w-4 h-4 text-[#60E0B1]" />
              <span>Masaüstü Kısayolu Oluştur</span>
            </button>

            <button
              type="button"
              onClick={handleOpenLogs}
              className="px-4 py-2 rounded-xl bg-[#1B202A] border border-[#2E3542] text-xs font-semibold text-slate-200 hover:text-white hover:border-slate-500 transition-all flex items-center gap-2"
            >
              <FolderOpen className="w-4 h-4 text-amber-400" />
              <span>Log Klasörünü Aç</span>
            </button>

            <button
              type="button"
              onClick={handleCopyLogs}
              disabled={isCopyingLogs}
              className="px-4 py-2 rounded-xl bg-[#1B202A] border border-[#2E3542] text-xs font-semibold text-slate-200 hover:text-[#60E0B1] hover:border-[#60E0B1]/50 transition-all flex items-center gap-2"
            >
              <Copy className="w-4 h-4 text-[#60E0B1]" />
              <span>{isCopyingLogs ? 'Alınıyor...' : 'Hata Raporunu Kopyala'}</span>
            </button>

            <button
              type="button"
              onClick={handleReset}
              className="px-4 py-2 rounded-xl bg-rose-500/10 border border-rose-500/30 text-xs font-semibold text-rose-400 hover:bg-rose-500/20 transition-all flex items-center gap-2 ml-auto"
            >
              <RotateCcw className="w-4 h-4" />
              <span>Varsayılana Sıfırla</span>
            </button>
          </div>
        </section>
      </div>
    </div>
  );
};
