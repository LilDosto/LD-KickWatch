<div align="center">

<img src="public/logo.png" width="96" alt="LD KickWatch Logo" />

# LD KickWatch

**Kick.com için masaüstü canlı yayın stüdyosu, 2x2 Çoklu Yayın ve canlı sohbet istemcisi • Desktop livestreaming studio, 2x2 Squad View, and live chat client for Kick.com**

[![License: MIT](https://img.shields.io/badge/License-MIT-10B981?style=for-the-badge)](./LICENSE)
[![Release](https://img.shields.io/badge/Release-v2.6.13-60E0B1?style=for-the-badge)](https://github.com/LilDosto/LD-KickWatch/releases/latest)
[![Stack](https://img.shields.io/badge/Stack-Tauri%20v2%20%7C%20Rust%20%7C%20React%2018-orange?style=for-the-badge)](https://v2.tauri.app)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D6?style=for-the-badge)](https://github.com/LilDosto/LD-KickWatch/releases/latest)

[🇹🇷 Türkçe](#-türkçe) • [🇬🇧 English](#-english) • [🌐 Website](https://ttmadethat.shop/static/ld-kickwatch-landing/) • [📦 Releases](https://github.com/LilDosto/LD-KickWatch/releases/latest)

</div>

---

## 🇹🇷 Türkçe

**LD KickWatch**, favori Kick.com yayıncılarınızı takip etmenizi, canlı yayınları düşük gecikmeli uygulama içi MPV/HLS oynatıcı veya 2x2 Çoklu Yayın (Squad View) ekranında izlemenizi ve gerçek zamanlı sohbete katılmanızı sağlayan **Tauri v2 + Rust + React 18** tabanlı masaüstü istemcisidir.

### v2.6.13 Öne Çıkanlar

- **Ultra Düşük Gecikme (~0.8s) & Sıfır Ses Kesintisi:** Canlı yayında saf düşük gecikme (`cache=no`) ile akıcı oynatma.
- **Kesintisiz 4 Dakikalık Token Yenileme:** Kick imzalı oynatma token'ı yenilenirken donma veya sahne tekrarı olmadan sıcak URL geçişi.
- **Yerel RAM HLS + Arşiv DVR Geri Sarma Motoru:** PCR tabanlı segment süre ölçümü ve tam kare hizalı geri sarma desteği.
- **Tauri v2 & Asenkron Rust Çekirdeği:** Tokio tabanlı arka plan servisleri, tekil örnek (`single-instance`) pencere koruması ve sistem tepsisi entegrasyonu.
- **Dahili & Harici Yayın Oynatıcıları:** Entegre MPV görünümü (`MpvViewport`) + HLS (`hls.js`), Rust CORS/WAF köprüsü (`hls_pipe`), kalite seçimi (160p–1080p / Oto) ve harici oynatıcı (VLC/MPV) desteği.
- **2x2 Çoklu Yayın (Squad View):** Aynı anda 4 canlı yayını 2x2 ızgarada izleme, canlı favori kanalları otomatik yerleştirme ve tek tıkla solo ses odağı.
- **Kick Pusher WebSocket Canlı Sohbet:** Sağ çekmece sohbet paneli, Kick emote/rozet desteği, Kick oturumu ile mesaj gönderme ve yukarı kaydırmada otomatik duraklatma.
- **Canlı Takip, Bildirimler & OTA Güncelleme:** Kanal gruplama, Top TR / Küçük TR yayın keşfi, canlı yayın ve kategori bildirimleri, polifonik zil veya özel `.wav`/`.mp3` uyarıları, global kısayollar ve Minisign imzalı OTA güncellemeler.

### Kurulum

**Son Kullanıcı (Windows x64):**
1. [Releases](https://github.com/LilDosto/LD-KickWatch/releases/latest) sayfasından `LD-KickWatch-Setup-v2.6.13.exe` (NSIS) veya `LD-KickWatch-2.6.13.msi` dosyasını indirip kurun.
2. Favori Kick kanallarınızı ekleyin; canlı olduklarında anında bildirim alın ve tek tıkla izleyin (`F5` yenileme, `Escape` panel kapatma).

**Geliştirici (Kaynaktan Derleme):**
> Not: Yerleşik MPV oynatıcı için `src-tauri/resources/README.txt` dosyasındaki talimata göre `libmpv-2.dll` dosyasını `src-tauri/resources/` içine yerleştirmeniz gerekir.

```powershell
npm install
npm run tauri dev      # Geliştirme modunda çalıştır
npm run tauri build    # Windows kurulum paketlerini (.exe / .msi) derle
```

### Proje Yapısı

```text
├── public/                 # Uygulama ikonları ve statik varlıklar
├── src/                    # React 18 + TypeScript + Tailwind arayüzü
│   ├── components/         # Oynatıcı, 2x2 Squad, Sohbet, Ayarlar, Güncelleme bileşenleri
│   ├── lib/                # Tauri IPC köprüsü, zaman ve OTA yardımcıları
│   ├── store/              # Zustand durum yönetimi
│   └── types/              # TypeScript tip tanımları
└── src-tauri/              # Tauri v2 + Rust çekirdeği
    ├── capabilities/       # Tauri v2 güvenlik izinleri
    ├── resources/          # libmpv-2.dll kurulum rehberi
    └── src/
        ├── commands/       # IPC komutları (kanal, sohbet, ayar, oynatıcı, kick)
        ├── models/         # Veri modelleri
        └── services/       # HLS boru hattı, MPV oynatıcı, Kick API, Pusher sohbet, polling
```

---

## 🇬🇧 English

**LD KickWatch** is a **Tauri v2 + Rust + React 18** desktop livestreaming studio and live chat client for Kick.com featuring ultra-low-latency MPV/HLS playback, 2x2 Squad View, real-time Pusher WebSocket chat, and instant stream notifications.

### What's New in v2.6.13

- **Ultra-Low Latency (~0.8s) & Zero Audio Drops:** Pure low-latency live playback (`cache=no`) with smooth audio/video sync.
- **Seamless 4-Minute Token Refresh:** Hot URL swap during Kick signed playback token renewal with zero stutter or scene replay.
- **Local RAM HLS + Archive DVR Rewind:** PCR-based segment duration measurement and frame-aligned local DVR seeking.
- **Tauri v2 & Async Rust Core:** Tokio background polling/streaming services, single-instance guard, and system tray integration.
- **Built-in & External Players:** Embedded MPV (`MpvViewport`) and HLS (`hls.js`) with Rust CORS/WAF bridge (`hls_pipe`), quality selector (160p–1080p / Auto), and external VLC/MPV launch.
- **2x2 Squad View:** Watch up to 4 live streams simultaneously with auto-fill for live channels and one-click solo audio focus.
- **Live Pusher WebSocket Chat:** Toggleable right-side chat drawer with Kick emote/badge rendering, Kick auth session support, and scroll-up auto-pause.
- **Stream Tracking & OTA Updates:** Channel grouping, TR stream discovery, live/category notifications, custom `.wav`/`.mp3` sound alerts, global shortcuts, and Minisign-verified OTA updates.

### Installation

**End Users (Windows x64):**
1. Download `LD-KickWatch-Setup-v2.6.13.exe` (NSIS) or `LD-KickWatch-2.6.13.msi` from [Releases](https://github.com/LilDosto/LD-KickWatch/releases/latest) and run the installer.
2. Add your favorite Kick.com channels to receive live alerts and watch directly inside the app (`F5` refresh, `Escape` close drawer).

**Developers (Build from Source):**
> Note: For embedded MPV playback, place `libmpv-2.dll` inside `src-tauri/resources/` as described in `src-tauri/resources/README.txt`.

```powershell
npm install
npm run tauri dev      # Run in development mode
npm run tauri build    # Build Windows production installers (.exe / .msi)
```

---

## 📄 Lisans / License

Bu proje [MIT Lisansı](./LICENSE) altında lisanslanmıştır. • Licensed under the [MIT License](./LICENSE).

---

## Other Projects by LilDosto

- **[Velavox](https://github.com/LilDosto/Velavox)** — Lightweight, end-to-end encrypted desktop voice, video & chat app built with Rust + Tauri v2 (Zero Electron, 60 FPS screen share, Double Ratchet v3 & OpenMLS). [Website](https://ttmadethat.shop/velavox/) · [Releases](https://github.com/LilDosto/Velavox/releases/latest)
