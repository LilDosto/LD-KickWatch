use crate::error::AppError;
use std::collections::HashMap;
use std::path::Path;
use std::process::{Child, Command};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
pub struct ExternalPlayerOptions<'a> {
    pub channel_name: &'a str,
    pub player_type: &'a str,
    pub stream_url: &'a str,
    pub player_path: Option<&'a str>,
    pub streamlink_path: Option<&'a str>,
    pub quality: &'a str,
    pub extra_args: Option<&'a str>,
}

pub struct PlayerService {
    active_processes: Arc<Mutex<HashMap<String, Child>>>,
}

impl Default for PlayerService {
    fn default() -> Self {
        Self::new()
    }
}

pub fn validate_channel_name(name: &str) -> Result<(), AppError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(AppError::InvalidInput(
            "Kanal adı geçersiz uzunlukta".to_string(),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(AppError::InvalidInput(
            "Kanal adı yalnızca harf, rakam, tire (-) ve alt çizgi (_) içerebilir".to_string(),
        ));
    }
    Ok(())
}

pub fn validate_stream_url(url: &str) -> Result<(), AppError> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") && !trimmed.starts_with("http://") {
        return Err(AppError::InvalidInput(
            "Yayın bağlantısı geçerli bir HTTP/HTTPS URL'si olmalıdır".to_string(),
        ));
    }
    if trimmed.contains('\n')
        || trimmed.contains('\r')
        || trimmed.contains('"')
        || trimmed.contains('\'')
    {
        return Err(AppError::InvalidInput(
            "Yayın bağlantısı geçersiz karakterler içeriyor".to_string(),
        ));
    }
    Ok(())
}

pub fn sanitize_extra_args(raw_args: &str) -> Vec<String> {
    // Dangerous argument tokens that could lead to command execution
    const BLOCKED_TOKENS: &[&str] = &[
        "--exec",
        "--system",
        "--command",
        "--hook",
        "--player-passthrough",
        "--script",
        "--input-ipc-server",
        "--input-unix-socket",
        "--log-file",
        "--dump-stats",
        "--stream-record",
        "--record-file",
        "--output",
        "--sout",
        "cmd.exe",
        "powershell",
        "powershell.exe",
        "bash",
        "sh",
    ];

    let mut safe_args = Vec::new();
    for token in raw_args.split_whitespace() {
        let lower = token.to_lowercase();
        let is_blocked = BLOCKED_TOKENS.iter().any(|b| lower.contains(b))
            || lower == "-o"
            || lower.starts_with("-o=")
            || lower == "--o"
            || lower.starts_with("--o=");
        if !is_blocked && !token.contains(';') && !token.contains('&') && !token.contains('|') {
            safe_args.push(token.to_string());
        } else {
            log::warn!(
                "Güvenlik filtresi tarafından engellenen oynatıcı argümanı: {}",
                token
            );
        }
    }
    safe_args
}

impl PlayerService {
    pub fn new() -> Self {
        Self {
            active_processes: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn find_vlc(&self, configured_path: Option<&str>) -> Option<String> {
        if let Some(cfg) = configured_path {
            if !cfg.trim().is_empty() && Path::new(cfg).exists() {
                return Some(cfg.to_string());
            }
        }

        let candidates = [
            r"C:\Program Files\VideoLAN\VLC\vlc.exe",
            r"C:\Program Files (x86)\VideoLAN\VLC\vlc.exe",
        ];

        for path in &candidates {
            if Path::new(path).exists() {
                return Some(path.to_string());
            }
        }

        Self::find_in_path("vlc.exe")
    }

    pub fn find_mpv(&self, configured_path: Option<&str>) -> Option<String> {
        if let Some(cfg) = configured_path {
            if !cfg.trim().is_empty() && Path::new(cfg).exists() {
                return Some(cfg.to_string());
            }
        }

        let candidates = [
            r"C:\Program Files\mpv\mpv.exe",
            r"C:\Program Files (x86)\mpv\mpv.exe",
        ];

        for path in &candidates {
            if Path::new(path).exists() {
                return Some(path.to_string());
            }
        }

        Self::find_in_path("mpv.exe")
    }

    pub fn find_streamlink(&self, configured_path: Option<&str>) -> Option<String> {
        if let Some(cfg) = configured_path {
            if !cfg.trim().is_empty() && Path::new(cfg).exists() {
                return Some(cfg.to_string());
            }
        }

        let candidates = [
            r"C:\Program Files\Streamlink\bin\streamlink.exe",
            r"C:\Program Files (x86)\Streamlink\bin\streamlink.exe",
        ];

        for path in &candidates {
            if Path::new(path).exists() {
                return Some(path.to_string());
            }
        }

        Self::find_in_path("streamlink.exe")
    }

    fn find_in_path(binary_name: &str) -> Option<String> {
        let path_var = std::env::var("PATH").ok()?;
        for dir in std::env::split_paths(&path_var) {
            let full = dir.join(binary_name);
            if full.exists() {
                return Some(full.to_string_lossy().to_string());
            }
        }
        None
    }

    pub fn is_playing(&self, channel_name: &str) -> bool {
        let mut map = match self.active_processes.lock() {
            Ok(m) => m,
            Err(_) => return false,
        };

        if let Some(child) = map.get_mut(channel_name) {
            match child.try_wait() {
                Ok(None) => true,
                _ => {
                    map.remove(channel_name);
                    false
                }
            }
        } else {
            false
        }
    }

    pub fn play_external(&self, opts: ExternalPlayerOptions<'_>) -> Result<String, AppError> {
        validate_channel_name(opts.channel_name)?;
        validate_stream_url(opts.stream_url)?;

        self.stop(opts.channel_name);

        let sanitized_args = opts.extra_args.map(sanitize_extra_args).unwrap_or_default();

        let child = if opts.player_type.eq_ignore_ascii_case("streamlink") {
            let sl_path = self
                .find_streamlink(opts.streamlink_path)
                .ok_or_else(|| AppError::PlayerNotFound("Streamlink bulunamadı".to_string()))?;
            let player_bin = self
                .find_vlc(opts.player_path)
                .or_else(|| self.find_mpv(opts.player_path))
                .unwrap_or_else(|| "vlc".to_string());

            let mut cmd = Command::new(sl_path);
            let kick_page = format!("https://kick.com/{}", opts.channel_name);
            cmd.arg(&kick_page)
                .arg(opts.quality)
                .arg("--player")
                .arg(&player_bin)
                .arg("--title")
                .arg(format!("{} - LD KickWatch", opts.channel_name));

            for arg in sanitized_args {
                cmd.arg(arg);
            }

            cmd.spawn().map_err(AppError::Io)?
        } else if opts.player_type.eq_ignore_ascii_case("mpv") {
            let bin = self
                .find_mpv(opts.player_path)
                .ok_or_else(|| AppError::PlayerNotFound("MPV Player bulunamadı".to_string()))?;

            let mut cmd = Command::new(bin);
            cmd.arg(format!("--title={} - LD KickWatch", opts.channel_name));

            for arg in sanitized_args {
                cmd.arg(arg);
            }

            // "--" stops option processing in MPV to prevent flag injection
            cmd.arg("--").arg(opts.stream_url);

            cmd.spawn().map_err(AppError::Io)?
        } else {
            // Default: VLC
            let bin = self.find_vlc(opts.player_path).ok_or_else(|| {
                AppError::PlayerNotFound("VLC Media Player bulunamadı".to_string())
            })?;

            let mut cmd = Command::new(bin);
            cmd.arg("--no-video-title-show")
                .arg("--network-caching=800")
                .arg(format!("--meta-title={} - LD KickWatch", opts.channel_name));

            for arg in sanitized_args {
                cmd.arg(arg);
            }

            // "--" stops option processing in VLC
            cmd.arg("--").arg(opts.stream_url);

            cmd.spawn().map_err(AppError::Io)?
        };

        if let Ok(mut map) = self.active_processes.lock() {
            map.insert(opts.channel_name.to_lowercase(), child);
        }

        log::info!(
            "Harici oynatıcı başlatıldı: kanal={}, oynatıcı={}",
            opts.channel_name,
            opts.player_type
        );
        Ok(format!(
            "{} yayını harici oynatıcıda başlatıldı.",
            opts.channel_name
        ))
    }

    pub fn stop(&self, channel_name: &str) {
        if let Ok(mut map) = self.active_processes.lock() {
            if let Some(child) = map.remove(&channel_name.to_lowercase()) {
                Self::kill_process(child);
            }
        }
    }

    pub fn stop_all(&self) {
        if let Ok(mut map) = self.active_processes.lock() {
            for (_, child) in map.drain() {
                Self::kill_process(child);
            }
        }
    }

    fn kill_process(mut child: Child) {
        let pid = child.id();
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            let _ = Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}
