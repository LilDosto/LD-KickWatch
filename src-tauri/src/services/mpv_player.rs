use crate::error::AppError;
use crate::services::hls_pipe::{HlsPipeSession, PipeStartResult};
use crate::services::kick_api::validate_stream_url;
use serde::Serialize;
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle, ThreadId};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

pub const DEFAULT_CHROME_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

const MPV_FORMAT_FLAG: c_int = 3;
const MPV_FORMAT_INT64: c_int = 4;
const MPV_FORMAT_DOUBLE: c_int = 5;

const MPV_EVENT_NONE: c_int = 0;
const MPV_EVENT_SHUTDOWN: c_int = 1;
const MPV_EVENT_LOG_MESSAGE: c_int = 2;
const MPV_EVENT_START_FILE: c_int = 6;
const MPV_EVENT_END_FILE: c_int = 7;
const MPV_EVENT_FILE_LOADED: c_int = 8;
const MPV_EVENT_IDLE: c_int = 11;
const MPV_EVENT_PLAYBACK_RESTART: c_int = 21;

const MPV_LOG_LEVEL_ERROR: c_int = 20;

const MPV_END_FILE_REASON_EOF: c_int = 0;
const MPV_END_FILE_REASON_STOP: c_int = 2;
const MPV_END_FILE_REASON_QUIT: c_int = 3;
const MPV_END_FILE_REASON_ERROR: c_int = 4;

#[repr(C)]
struct MpvHandleRaw {
    _unused: [u8; 0],
}

#[repr(C)]
struct MpvEvent {
    event_id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}

#[repr(C)]
struct MpvEventEndFile {
    reason: c_int,
    error: c_int,
    playlist_entry_id: i64,
    playlist_insert_id: i64,
    playlist_insert_num_entries: c_int,
}

#[repr(C)]
struct MpvEventLogMessage {
    prefix: *const c_char,
    level: *const c_char,
    text: *const c_char,
    log_level: c_int,
}

#[derive(Debug, Clone, Serialize)]
pub struct MpvStatsEvent {
    pub slot_id: String,
    pub latency_sec: f64,
    pub cache_duration: f64,
    pub fps: f64,
    pub bitrate: f64,
    pub is_buffering: bool,
    pub is_paused: bool,
    pub is_playing: bool,
    pub video_height: i64,
    pub playback_speed: f64,
    pub dvr_mode: String,
    pub is_timeshifted: bool,
    pub behind_live_secs: f64,
    pub ram_back_secs: f64,
    pub vod_position_secs: f64,
    pub vod_duration_secs: f64,
    pub stream_uptime_secs: f64,
    pub error: Option<String>,
}

impl MpvStatsEvent {
    fn idle(slot_id: &str, error: Option<String>) -> Self {
        Self {
            slot_id: slot_id.to_string(),
            latency_sec: 0.0,
            cache_duration: 0.0,
            fps: 0.0,
            bitrate: 0.0,
            is_buffering: false,
            is_paused: false,
            is_playing: false,
            video_height: 0,
            playback_speed: 1.0,
            dvr_mode: "live".to_string(),
            is_timeshifted: false,
            behind_live_secs: 0.0,
            ram_back_secs: 0.0,
            vod_position_secs: 0.0,
            vod_duration_secs: 0.0,
            stream_uptime_secs: 0.0,
            error,
        }
    }
}

/// Validates and merges caller-provided HTTP headers for mpv's `http-header-fields`
/// without allowing CRLF or comma delimiter injection. Returns `(custom_ua, header_fields_csv)`.
pub fn sanitize_http_headers(
    headers: Option<&HashMap<String, String>>,
) -> Result<(Option<String>, String), AppError> {
    let mut custom_ua: Option<String> = None;
    let mut has_referer = false;
    let mut has_origin = false;
    let mut fields: Vec<String> = Vec::new();

    if let Some(map) = headers {
        for (raw_key, raw_val) in map {
            let key = raw_key.trim();
            let val = raw_val.trim();

            if key.is_empty() {
                continue;
            }
            if key.contains('\r')
                || key.contains('\n')
                || key.contains(':')
                || !key
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                return Err(AppError::InvalidInput(format!(
                    "Geçersiz HTTP başlık adı: {}",
                    key
                )));
            }
            if val.contains('\r') || val.contains('\n') || val.contains('\0') {
                return Err(AppError::InvalidInput(format!(
                    "HTTP başlık değeri kontrol karakteri içeremez: {}",
                    key
                )));
            }
            // mpv `http-header-fields` treats unescaped commas as list separators
            let safe_val = val.replace(',', " ");
            if key.eq_ignore_ascii_case("user-agent") {
                if !safe_val.is_empty() {
                    custom_ua = Some(safe_val);
                }
                continue;
            }
            if key.eq_ignore_ascii_case("referer") {
                has_referer = true;
            } else if key.eq_ignore_ascii_case("origin") {
                has_origin = true;
            }
            fields.push(format!("{}: {}", key, safe_val));
        }
    }

    if !has_referer {
        fields.push("Referer: https://kick.com/".to_string());
    }
    if !has_origin {
        fields.push("Origin: https://kick.com".to_string());
    }

    Ok((custom_ua, fields.join(",")))
}

/// Dynamically loaded `libmpv-2.dll` symbol table.
/// Fields are ordered so function pointers sit before `_library`, which stays alive for the struct's lifetime.
struct MpvLib {
    mpv_create: unsafe extern "C" fn() -> *mut MpvHandleRaw,
    mpv_initialize: unsafe extern "C" fn(ctx: *mut MpvHandleRaw) -> c_int,
    mpv_terminate_destroy: unsafe extern "C" fn(ctx: *mut MpvHandleRaw),
    mpv_set_option: unsafe extern "C" fn(
        ctx: *mut MpvHandleRaw,
        name: *const c_char,
        format: c_int,
        data: *mut c_void,
    ) -> c_int,
    mpv_set_option_string: unsafe extern "C" fn(
        ctx: *mut MpvHandleRaw,
        name: *const c_char,
        data: *const c_char,
    ) -> c_int,
    mpv_set_property: unsafe extern "C" fn(
        ctx: *mut MpvHandleRaw,
        name: *const c_char,
        format: c_int,
        data: *mut c_void,
    ) -> c_int,
    mpv_set_property_string: unsafe extern "C" fn(
        ctx: *mut MpvHandleRaw,
        name: *const c_char,
        data: *const c_char,
    ) -> c_int,
    mpv_get_property: unsafe extern "C" fn(
        ctx: *mut MpvHandleRaw,
        name: *const c_char,
        format: c_int,
        data: *mut c_void,
    ) -> c_int,
    mpv_get_property_string:
        unsafe extern "C" fn(ctx: *mut MpvHandleRaw, name: *const c_char) -> *mut c_char,
    mpv_free: unsafe extern "C" fn(data: *mut c_void),
    mpv_request_log_messages:
        unsafe extern "C" fn(ctx: *mut MpvHandleRaw, min_level: *const c_char) -> c_int,
    mpv_command:
        unsafe extern "C" fn(ctx: *mut MpvHandleRaw, args: *const *const c_char) -> c_int,
    mpv_wait_event: unsafe extern "C" fn(ctx: *mut MpvHandleRaw, timeout: f64) -> *mut MpvEvent,
    mpv_error_string: unsafe extern "C" fn(error: c_int) -> *const c_char,
    _library: libloading::Library,
}

unsafe impl Send for MpvLib {}
unsafe impl Sync for MpvLib {}

impl MpvLib {
    fn candidate_paths(app_handle: Option<&AppHandle>) -> Vec<PathBuf> {
        let mut candidates = Vec::new();
        let dll_name = if cfg!(target_os = "windows") {
            "libmpv-2.dll"
        } else if cfg!(target_os = "macos") {
            "libmpv.2.dylib"
        } else {
            "libmpv.so.2"
        };

        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(dir) = exe_path.parent() {
                candidates.push(dir.join(dll_name));
                candidates.push(dir.join("resources").join(dll_name));
            }
        }

        if let Some(handle) = app_handle {
            if let Ok(res_dir) = handle.path().resource_dir() {
                candidates.push(res_dir.join(dll_name));
                candidates.push(res_dir.join("resources").join(dll_name));
            }
        }

        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd.join("src-tauri").join("resources").join(dll_name));
            candidates.push(cwd.join("resources").join(dll_name));
            candidates.push(cwd.join(dll_name));
        }

        if cfg!(target_os = "windows") {
            candidates.push(PathBuf::from(r"C:\Program Files\mpv\libmpv-2.dll"));
            candidates.push(PathBuf::from(r"C:\Program Files (x86)\mpv\libmpv-2.dll"));
        }

        candidates.push(PathBuf::from(dll_name));
        candidates
    }

    fn load(app_handle: Option<&AppHandle>) -> Result<Self, AppError> {
        let candidates = Self::candidate_paths(app_handle);
        let mut last_error = String::new();

        for path in candidates {
            let is_bare_name = path.components().count() == 1;
            if !is_bare_name && !path.exists() {
                continue;
            }

            let loaded = unsafe { libloading::Library::new(&path) };
            match loaded {
                Ok(lib) => {
                    return Self::bind_symbols(lib, &path);
                }
                Err(err) => {
                    last_error = format!("{} ({})", path.display(), err);
                }
            }
        }

        Err(AppError::PlayerNotFound(format!(
            "libmpv-2.dll bulunamadı. Dev için 'src-tauri/resources/libmpv-2.dll' içine, kurulu uygulama için exe yanına yerleştirin.{}",
            if last_error.is_empty() {
                String::new()
            } else {
                format!(" Son hata: {}", last_error)
            }
        )))
    }

    fn bind_symbols(lib: libloading::Library, path: &std::path::Path) -> Result<Self, AppError> {
        unsafe {
            let mpv_create = *lib
                .get::<unsafe extern "C" fn() -> *mut MpvHandleRaw>(b"mpv_create\0")
                .map_err(|e| {
                    AppError::PlayerNotFound(format!("libmpv sembol hatası (mpv_create): {}", e))
                })?;
            let mpv_initialize = *lib
                .get::<unsafe extern "C" fn(*mut MpvHandleRaw) -> c_int>(b"mpv_initialize\0")
                .map_err(|e| {
                    AppError::PlayerNotFound(format!(
                        "libmpv sembol hatası (mpv_initialize): {}",
                        e
                    ))
                })?;
            let mpv_terminate_destroy = *lib
                .get::<unsafe extern "C" fn(*mut MpvHandleRaw)>(b"mpv_terminate_destroy\0")
                .map_err(|e| {
                    AppError::PlayerNotFound(format!(
                        "libmpv sembol hatası (mpv_terminate_destroy): {}",
                        e
                    ))
                })?;
            let mpv_set_option = *lib
                .get::<unsafe extern "C" fn(*mut MpvHandleRaw, *const c_char, c_int, *mut c_void) -> c_int>(
                    b"mpv_set_option\0",
                )
                .map_err(|e| {
                    AppError::PlayerNotFound(format!(
                        "libmpv sembol hatası (mpv_set_option): {}",
                        e
                    ))
                })?;
            let mpv_set_option_string = *lib
                .get::<unsafe extern "C" fn(*mut MpvHandleRaw, *const c_char, *const c_char) -> c_int>(
                    b"mpv_set_option_string\0",
                )
                .map_err(|e| {
                    AppError::PlayerNotFound(format!(
                        "libmpv sembol hatası (mpv_set_option_string): {}",
                        e
                    ))
                })?;
            let mpv_set_property = *lib
                .get::<unsafe extern "C" fn(*mut MpvHandleRaw, *const c_char, c_int, *mut c_void) -> c_int>(
                    b"mpv_set_property\0",
                )
                .map_err(|e| {
                    AppError::PlayerNotFound(format!(
                        "libmpv sembol hatası (mpv_set_property): {}",
                        e
                    ))
                })?;
            let mpv_set_property_string = *lib
                .get::<unsafe extern "C" fn(*mut MpvHandleRaw, *const c_char, *const c_char) -> c_int>(
                    b"mpv_set_property_string\0",
                )
                .map_err(|e| {
                    AppError::PlayerNotFound(format!(
                        "libmpv sembol hatası (mpv_set_property_string): {}",
                        e
                    ))
                })?;
            let mpv_get_property = *lib
                .get::<unsafe extern "C" fn(*mut MpvHandleRaw, *const c_char, c_int, *mut c_void) -> c_int>(
                    b"mpv_get_property\0",
                )
                .map_err(|e| {
                    AppError::PlayerNotFound(format!(
                        "libmpv sembol hatası (mpv_get_property): {}",
                        e
                    ))
                })?;
            let mpv_get_property_string = *lib
                .get::<unsafe extern "C" fn(*mut MpvHandleRaw, *const c_char) -> *mut c_char>(
                    b"mpv_get_property_string\0",
                )
                .map_err(|e| {
                    AppError::PlayerNotFound(format!(
                        "libmpv sembol hatası (mpv_get_property_string): {}",
                        e
                    ))
                })?;
            let mpv_free = *lib
                .get::<unsafe extern "C" fn(*mut c_void)>(b"mpv_free\0")
                .map_err(|e| {
                    AppError::PlayerNotFound(format!("libmpv sembol hatası (mpv_free): {}", e))
                })?;
            let mpv_request_log_messages = *lib
                .get::<unsafe extern "C" fn(*mut MpvHandleRaw, *const c_char) -> c_int>(
                    b"mpv_request_log_messages\0",
                )
                .map_err(|e| {
                    AppError::PlayerNotFound(format!(
                        "libmpv sembol hatası (mpv_request_log_messages): {}",
                        e
                    ))
                })?;
            let mpv_command = *lib
                .get::<unsafe extern "C" fn(*mut MpvHandleRaw, *const *const c_char) -> c_int>(
                    b"mpv_command\0",
                )
                .map_err(|e| {
                    AppError::PlayerNotFound(format!("libmpv sembol hatası (mpv_command): {}", e))
                })?;
            let mpv_wait_event = *lib
                .get::<unsafe extern "C" fn(*mut MpvHandleRaw, f64) -> *mut MpvEvent>(
                    b"mpv_wait_event\0",
                )
                .map_err(|e| {
                    AppError::PlayerNotFound(format!(
                        "libmpv sembol hatası (mpv_wait_event): {}",
                        e
                    ))
                })?;
            let mpv_error_string = *lib
                .get::<unsafe extern "C" fn(c_int) -> *const c_char>(b"mpv_error_string\0")
                .map_err(|e| {
                    AppError::PlayerNotFound(format!(
                        "libmpv sembol hatası (mpv_error_string): {}",
                        e
                    ))
                })?;

            log::info!("libmpv başarıyla yüklendi: {}", path.display());
            Ok(Self {
                mpv_create,
                mpv_initialize,
                mpv_terminate_destroy,
                mpv_set_option,
                mpv_set_option_string,
                mpv_set_property,
                mpv_set_property_string,
                mpv_get_property,
                mpv_get_property_string,
                mpv_free,
                mpv_request_log_messages,
                mpv_command,
                mpv_wait_event,
                mpv_error_string,
                _library: lib,
            })
        }
    }

    fn error_message(&self, code: c_int) -> String {
        let ptr = unsafe { (self.mpv_error_string)(code) };
        if ptr.is_null() {
            return format!("mpv hata kodu {}", code);
        }
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned()
    }
}

struct MpvHandle {
    lib: Arc<MpvLib>,
    ctx: *mut MpvHandleRaw,
}

impl MpvHandle {
    fn create(lib: Arc<MpvLib>) -> Result<Self, AppError> {
        let ctx = unsafe { (lib.mpv_create)() };
        if ctx.is_null() {
            return Err(AppError::General(
                "libmpv oturumu oluşturulamadı (mpv_create null döndü)".to_string(),
            ));
        }
        Ok(Self { lib, ctx })
    }

    fn set_option_string(&self, name: &str, value: &str) -> Result<(), AppError> {
        let cname = CString::new(name)
            .map_err(|_| AppError::InvalidInput(format!("Geçersiz mpv seçenek adı: {}", name)))?;
        let cval = CString::new(value).map_err(|_| {
            AppError::InvalidInput(format!("Geçersiz mpv seçenek değeri: {}", name))
        })?;
        let rc = unsafe { (self.lib.mpv_set_option_string)(self.ctx, cname.as_ptr(), cval.as_ptr()) };
        if rc < 0 {
            return Err(AppError::General(format!(
                "mpv seçenek '{}' ayarlanamadı: {}",
                name,
                self.lib.error_message(rc)
            )));
        }
        Ok(())
    }

    fn set_option_i64(&self, name: &str, mut value: i64) -> Result<(), AppError> {
        let cname = CString::new(name)
            .map_err(|_| AppError::InvalidInput(format!("Geçersiz mpv seçenek adı: {}", name)))?;
        let rc = unsafe {
            (self.lib.mpv_set_option)(
                self.ctx,
                cname.as_ptr(),
                MPV_FORMAT_INT64,
                (&mut value as *mut i64).cast::<c_void>(),
            )
        };
        if rc < 0 {
            return Err(AppError::General(format!(
                "mpv int64 seçenek '{}' ayarlanamadı: {}",
                name,
                self.lib.error_message(rc)
            )));
        }
        Ok(())
    }

    fn initialize(&self) -> Result<(), AppError> {
        let rc = unsafe { (self.lib.mpv_initialize)(self.ctx) };
        if rc < 0 {
            return Err(AppError::General(format!(
                "mpv_initialize başarısız: {}",
                self.lib.error_message(rc)
            )));
        }
        Ok(())
    }

    fn set_property_string(&self, name: &str, value: &str) -> Result<(), AppError> {
        let cname = CString::new(name)
            .map_err(|_| AppError::InvalidInput(format!("Geçersiz mpv özellik adı: {}", name)))?;
        let cval = CString::new(value).map_err(|_| {
            AppError::InvalidInput(format!("Geçersiz mpv özellik değeri: {}", name))
        })?;
        let rc =
            unsafe { (self.lib.mpv_set_property_string)(self.ctx, cname.as_ptr(), cval.as_ptr()) };
        if rc < 0 {
            return Err(AppError::General(format!(
                "mpv özellik '{}' ayarlanamadı: {}",
                name,
                self.lib.error_message(rc)
            )));
        }
        Ok(())
    }

    fn set_property_flag(&self, name: &str, value: bool) -> Result<(), AppError> {
        let cname = CString::new(name)
            .map_err(|_| AppError::InvalidInput(format!("Geçersiz mpv özellik adı: {}", name)))?;
        let mut flag: c_int = if value { 1 } else { 0 };
        let rc = unsafe {
            (self.lib.mpv_set_property)(
                self.ctx,
                cname.as_ptr(),
                MPV_FORMAT_FLAG,
                (&mut flag as *mut c_int).cast::<c_void>(),
            )
        };
        if rc < 0 {
            return Err(AppError::General(format!(
                "mpv flag '{}' ayarlanamadı: {}",
                name,
                self.lib.error_message(rc)
            )));
        }
        Ok(())
    }

    fn set_property_f64(&self, name: &str, mut value: f64) -> Result<(), AppError> {
        let cname = CString::new(name)
            .map_err(|_| AppError::InvalidInput(format!("Geçersiz mpv özellik adı: {}", name)))?;
        let rc = unsafe {
            (self.lib.mpv_set_property)(
                self.ctx,
                cname.as_ptr(),
                MPV_FORMAT_DOUBLE,
                (&mut value as *mut f64).cast::<c_void>(),
            )
        };
        if rc < 0 {
            return Err(AppError::General(format!(
                "mpv double '{}' ayarlanamadı: {}",
                name,
                self.lib.error_message(rc)
            )));
        }
        Ok(())
    }

    fn get_property_f64(&self, name: &str) -> Option<f64> {
        let cname = CString::new(name).ok()?;
        let mut out: f64 = 0.0;
        let rc = unsafe {
            (self.lib.mpv_get_property)(
                self.ctx,
                cname.as_ptr(),
                MPV_FORMAT_DOUBLE,
                (&mut out as *mut f64).cast::<c_void>(),
            )
        };
        if rc >= 0 && out.is_finite() {
            Some(out)
        } else {
            None
        }
    }

    fn get_property_i64(&self, name: &str) -> Option<i64> {
        let cname = CString::new(name).ok()?;
        let mut out: i64 = 0;
        let rc = unsafe {
            (self.lib.mpv_get_property)(
                self.ctx,
                cname.as_ptr(),
                MPV_FORMAT_INT64,
                (&mut out as *mut i64).cast::<c_void>(),
            )
        };
        if rc >= 0 {
            Some(out)
        } else {
            None
        }
    }

    fn get_property_flag(&self, name: &str) -> Option<bool> {
        let cname = CString::new(name).ok()?;
        let mut out: c_int = 0;
        let rc = unsafe {
            (self.lib.mpv_get_property)(
                self.ctx,
                cname.as_ptr(),
                MPV_FORMAT_FLAG,
                (&mut out as *mut c_int).cast::<c_void>(),
            )
        };
        if rc >= 0 {
            Some(out != 0)
        } else {
            None
        }
    }

    fn get_property_string(&self, name: &str) -> Option<String> {
        let cname = CString::new(name).ok()?;
        let ptr = unsafe { (self.lib.mpv_get_property_string)(self.ctx, cname.as_ptr()) };
        if ptr.is_null() {
            return None;
        }
        let value = unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { (self.lib.mpv_free)(ptr.cast::<c_void>()) };
        Some(value)
    }

    fn request_log_messages(&self, min_level: &str) -> Result<(), AppError> {
        let clevel = CString::new(min_level)
            .map_err(|_| AppError::InvalidInput("Geçersiz log seviyesi".to_string()))?;
        let rc = unsafe { (self.lib.mpv_request_log_messages)(self.ctx, clevel.as_ptr()) };
        if rc < 0 {
            return Err(AppError::General(format!(
                "mpv log dinlemesi açılamadı: {}",
                self.lib.error_message(rc)
            )));
        }
        Ok(())
    }

    fn command(&self, args: &[&str]) -> Result<(), AppError> {
        let mut cstrings = Vec::with_capacity(args.len());
        for arg in args {
            let cstr = CString::new(*arg)
                .map_err(|_| AppError::InvalidInput("mpv komut argümanı geçersiz".to_string()))?;
            cstrings.push(cstr);
        }
        let mut ptrs: Vec<*const c_char> = cstrings.iter().map(|s| s.as_ptr()).collect();
        ptrs.push(std::ptr::null());

        let rc = unsafe { (self.lib.mpv_command)(self.ctx, ptrs.as_ptr()) };
        if rc < 0 {
            return Err(AppError::General(format!(
                "mpv komutu '{}' başarısız: {}",
                args.first().copied().unwrap_or(""),
                self.lib.error_message(rc)
            )));
        }
        Ok(())
    }

    fn wait_event(&self, timeout_secs: f64) -> Option<&MpvEvent> {
        let ev = unsafe { (self.lib.mpv_wait_event)(self.ctx, timeout_secs) };
        if ev.is_null() {
            None
        } else {
            Some(unsafe { &*ev })
        }
    }
}

impl Drop for MpvHandle {
    fn drop(&mut self) {
        if !self.ctx.is_null() {
            unsafe { (self.lib.mpv_terminate_destroy)(self.ctx) };
            self.ctx = std::ptr::null_mut();
        }
    }
}

#[derive(Debug, Clone)]
pub struct HostSlotSnapshot {
    pub key: String,
    pub hwnd: isize,
    pub logical_visible: bool,
    pub above_parent: bool,
    pub bounds: Option<(i32, i32, i32, i32)>,
}

#[cfg(target_os = "windows")]
mod win_host {
    use super::HostSlotSnapshot;
    use crate::error::AppError;
    use std::ptr::{null, null_mut};
    use std::sync::{Once, OnceLock};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BeginPaint, ClientToScreen, CreateSolidBrush, EndPaint, FillRect, InvalidateRect, HBRUSH,
        HDC, PAINTSTRUCT,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetWindow,
        GetWindowLongPtrW, GetWindowLongW, GetWindowRect, IsIconic, IsWindow, IsWindowVisible,
        KillTimer, PeekMessageW, RegisterClassExW, SetTimer, SetWindowLongPtrW, SetWindowLongW,
        SetWindowPos, ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW, GWLP_HWNDPARENT,
        GWL_EXSTYLE, GW_HWNDNEXT, GW_HWNDPREV, HTTRANSPARENT, HWND_TOP, MA_NOACTIVATEANDEAT, MSG,
        PM_REMOVE, SIZE_MINIMIZED, SWP_FRAMECHANGED, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, WM_ACTIVATE, WM_DISPLAYCHANGE, WM_ERASEBKGND,
        WM_EXITSIZEMOVE, WM_MOUSEACTIVATE, WM_MOVE, WM_NCDESTROY, WM_NCHITTEST, WM_PAINT,
        WM_SHOWWINDOW, WM_SIZE, WM_TIMER, WM_WINDOWPOSCHANGED, WNDCLASSEXW, WS_CLIPSIBLINGS,
        WS_DISABLED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
        WS_POPUP, WS_VISIBLE,
    };

    const MAIN_SUBCLASS_ID: usize = 0x4C44_4B57;
    pub const WATCHDOG_TIMER_ID: usize = 0x4C44_5744;

    static REGISTER_CLASS: Once = Once::new();
    static DARK_BRUSH: OnceLock<isize> = OnceLock::new();

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn dark_brush() -> HBRUSH {
        let raw = *DARK_BRUSH.get_or_init(|| unsafe {
            // Win32 COLORREF 0x00BBGGRR for solid #0B0D11
            CreateSolidBrush(0x0011_0D0B) as isize
        });
        raw as HBRUSH
    }

    unsafe extern "system" fn mpv_host_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            // Forward all mouse movement, clicks, double-clicks and wheel to WebView2 above
            WM_NCHITTEST => HTTRANSPARENT as LRESULT,
            WM_MOUSEACTIVATE => MA_NOACTIVATEANDEAT as LRESULT,
            // Avoid white/black flash erase cycle during rapid resize; WM_PAINT paints #0B0D11
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                if !hdc.is_null() {
                    FillRect(hdc, &ps.rcPaint, dark_brush());
                }
                EndPaint(hwnd, &ps);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe extern "system" fn backdrop_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_NCHITTEST => HTTRANSPARENT as LRESULT,
            WM_MOUSEACTIVATE => MA_NOACTIVATEANDEAT as LRESULT,
            WM_ERASEBKGND => {
                let mut rc: RECT = std::mem::zeroed();
                if GetClientRect(hwnd, &mut rc) != 0 {
                    FillRect(wparam as HDC, &rc, dark_brush());
                }
                1
            }
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                if !hdc.is_null() {
                    FillRect(hdc, &ps.rcPaint, dark_brush());
                }
                EndPaint(hwnd, &ps);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe extern "system" fn main_window_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _uid_subclass: usize,
        dw_ref_data: usize,
    ) -> LRESULT {
        if dw_ref_data == 0 {
            return DefSubclassProc(hwnd, msg, wparam, lparam);
        }

        if msg == WM_NCDESTROY {
            let res = DefSubclassProc(hwnd, msg, wparam, lparam);
            super::MpvState::detach_subclass_from_raw(dw_ref_data, hwnd as isize);
            return res;
        }

        let state = &*(dw_ref_data as *const super::MpvState);

        match msg {
            WM_SIZE => {
                let res = DefSubclassProc(hwnd, msg, wparam, lparam);
                state.set_window_hidden_from_subclass(wparam == SIZE_MINIMIZED as usize);
                state.sync_hosts_on_ui_thread(None);
                res
            }
            WM_SHOWWINDOW => {
                let res = DefSubclassProc(hwnd, msg, wparam, lparam);
                state.set_window_hidden_from_subclass(wparam == 0);
                state.sync_hosts_on_ui_thread(None);
                res
            }
            WM_WINDOWPOSCHANGED | WM_MOVE | WM_ACTIVATE | WM_EXITSIZEMOVE | WM_DISPLAYCHANGE => {
                let res = DefSubclassProc(hwnd, msg, wparam, lparam);
                state.sync_hosts_on_ui_thread(None);
                res
            }
            WM_TIMER if wparam == WATCHDOG_TIMER_ID => {
                state.sync_hosts_on_ui_thread(None);
                0
            }
            _ => DefSubclassProc(hwnd, msg, wparam, lparam),
        }
    }

    pub fn install_main_subclass(parent_raw: isize, state_ptr: usize) -> bool {
        if parent_raw == 0 || state_ptr == 0 {
            return false;
        }
        unsafe {
            SetWindowSubclass(
                parent_raw as HWND,
                Some(main_window_subclass_proc),
                MAIN_SUBCLASS_ID,
                state_ptr,
            ) != 0
        }
    }

    pub fn remove_main_subclass(parent_raw: isize) {
        if parent_raw == 0 {
            return;
        }
        unsafe {
            let _ = RemoveWindowSubclass(
                parent_raw as HWND,
                Some(main_window_subclass_proc),
                MAIN_SUBCLASS_ID,
            );
        }
    }

    pub fn start_watchdog_timer(parent_raw: isize) {
        if parent_raw == 0 {
            return;
        }
        unsafe {
            let _ = SetTimer(parent_raw as HWND, WATCHDOG_TIMER_ID, 120, None);
        }
    }

    pub fn stop_watchdog_timer(parent_raw: isize) {
        if parent_raw == 0 {
            return;
        }
        unsafe {
            let _ = KillTimer(parent_raw as HWND, WATCHDOG_TIMER_ID);
        }
    }

    fn ensure_class_registered() {
        REGISTER_CLASS.call_once(|| {
            let hinstance = unsafe { GetModuleHandleW(null()) };
            let brush = dark_brush();

            let host_class = to_wide("LDKickWatchMpvHost");
            let host_wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(mpv_host_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: brush,
                lpszMenuName: null(),
                lpszClassName: host_class.as_ptr(),
                hIconSm: null_mut(),
            };

            let backdrop_class = to_wide("LDKickWatchBackdrop");
            let backdrop_wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(backdrop_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: brush,
                lpszMenuName: null(),
                lpszClassName: backdrop_class.as_ptr(),
                hIconSm: null_mut(),
            };

            unsafe {
                RegisterClassExW(&host_wc);
                RegisterClassExW(&backdrop_wc);
            }
        });
    }

    unsafe fn prev_above_parent(parent: HWND, video: HWND) -> HWND {
        let mut prev = GetWindow(parent, GW_HWNDPREV);
        while prev == video {
            prev = GetWindow(prev, GW_HWNDPREV);
        }
        if prev.is_null() {
            return HWND_TOP;
        }
        let ex = GetWindowLongW(prev, GWL_EXSTYLE) as u32;
        if (ex & WS_EX_TOPMOST) != 0 {
            HWND_TOP
        } else {
            prev
        }
    }

    unsafe fn sync_owner_and_insert_after(
        parent: HWND,
        video: HWND,
        above_parent: bool,
    ) -> (HWND, bool) {
        let target_owner = if above_parent { parent as isize } else { 0 };
        if GetWindowLongPtrW(video, GWLP_HWNDPARENT) != target_owner {
            SetWindowLongPtrW(video, GWLP_HWNDPARENT, target_owner);
        }

        // Behind-parent video hosts must remain 100% opaque (no WS_EX_TRANSPARENT);
        // only floating above-parent PiP uses WS_EX_TRANSPARENT so clicks route to WebView2.
        let current_ex = GetWindowLongW(video, GWL_EXSTYLE) as u32;
        let desired_ex = if above_parent {
            current_ex | WS_EX_TRANSPARENT
        } else {
            current_ex & !WS_EX_TRANSPARENT
        };
        let ex_style_changed = desired_ex != current_ex;
        if ex_style_changed {
            SetWindowLongW(video, GWL_EXSTYLE, desired_ex as i32);
        }

        let insert_after = if above_parent {
            prev_above_parent(parent, video)
        } else {
            parent
        };
        (insert_after, ex_style_changed)
    }

    unsafe fn window_rect_state(hwnd: HWND) -> Option<(i32, i32, i32, i32)> {
        let mut rc: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut rc) == 0 {
            return None;
        }
        Some((rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top))
    }

    pub fn enforce_z_order(parent_raw: isize, video_raw: isize, above_parent: bool) {
        if parent_raw == 0 || video_raw == 0 {
            return;
        }
        let parent = parent_raw as HWND;
        let video = video_raw as HWND;

        unsafe {
            if IsIconic(parent) != 0 || IsWindowVisible(parent) == 0 {
                ShowWindow(video, SW_HIDE);
                return;
            }
            let (insert_after, ex_changed) =
                sync_owner_and_insert_after(parent, video, above_parent);
            let flags = SWP_NOMOVE
                | SWP_NOSIZE
                | SWP_NOACTIVATE
                | if ex_changed { SWP_FRAMECHANGED } else { 0 };
            SetWindowPos(video, insert_after, 0, 0, 0, 0, flags);
        }
    }

    pub fn create_child_hwnd(parent_raw: isize) -> Result<isize, AppError> {
        if parent_raw == 0 {
            return Err(AppError::General(
                "Ana pencere HWND değeri alınamadı".to_string(),
            ));
        }

        ensure_class_registered();
        let class_name = to_wide("LDKickWatchMpvHost");
        let hinstance = unsafe { GetModuleHandleW(null()) };

        // Unowned borderless popup WITHOUT WS_EX_TRANSPARENT so it stays opaque behind WebView2
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class_name.as_ptr(),
                null(),
                WS_POPUP | WS_CLIPSIBLINGS | WS_DISABLED,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                hinstance,
                null(),
            )
        };

        if hwnd.is_null() {
            return Err(AppError::General(format!(
                "Video alt penceresi oluşturulamadı (Win32 err: {})",
                std::io::Error::last_os_error()
            )));
        }

        enforce_z_order(parent_raw, hwnd as isize, false);
        Ok(hwnd as isize)
    }

    pub fn create_backdrop_hwnd(parent_raw: isize) -> Result<isize, AppError> {
        if parent_raw == 0 {
            return Err(AppError::General(
                "Ana pencere HWND değeri alınamadı".to_string(),
            ));
        }

        ensure_class_registered();
        let class_name = to_wide("LDKickWatchBackdrop");
        let hinstance = unsafe { GetModuleHandleW(null()) };

        // Opaque solid #0B0D11 backdrop covering the main client area behind transparent punch-through slots
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class_name.as_ptr(),
                null(),
                WS_POPUP | WS_CLIPSIBLINGS | WS_DISABLED,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                hinstance,
                null(),
            )
        };

        if hwnd.is_null() {
            return Err(AppError::General(format!(
                "Oynatıcı arka plan penceresi oluşturulamadı (Win32 err: {})",
                std::io::Error::last_os_error()
            )));
        }

        Ok(hwnd as isize)
    }

    pub fn update_child_bounds(
        parent_raw: isize,
        video_raw: isize,
        client_x: i32,
        client_y: i32,
        w: i32,
        h: i32,
        visible: bool,
        above_parent: bool,
    ) {
        if parent_raw == 0 || video_raw == 0 {
            return;
        }
        let parent = parent_raw as HWND;
        let video = video_raw as HWND;

        unsafe {
            if w <= 0 || h <= 0 || IsIconic(parent) != 0 || IsWindowVisible(parent) == 0 {
                ShowWindow(video, SW_HIDE);
                return;
            }

            let mut pt = POINT {
                x: client_x,
                y: client_y,
            };
            ClientToScreen(parent, &mut pt);

            let (insert_after, ex_changed) =
                sync_owner_and_insert_after(parent, video, above_parent);
            let ex_flag = if ex_changed { SWP_FRAMECHANGED } else { 0 };

            if !visible {
                // Keep hidden HWND sized to exact screen pixels so D3D11 SwapChain pre-allocates accurately
                SetWindowPos(
                    video,
                    insert_after,
                    pt.x,
                    pt.y,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_HIDEWINDOW | ex_flag,
                );
                return;
            }

            let was_visible = IsWindowVisible(video) != 0;
            let size_changed = window_rect_state(video)
                .map(|(_, _, pw, ph)| pw != w || ph != h)
                .unwrap_or(true);

            SetWindowPos(
                video,
                insert_after,
                pt.x,
                pt.y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | ex_flag,
            );
            if !was_visible || size_changed {
                InvalidateRect(video, null(), 0);
            }
        }
    }

    pub fn sync_stack(
        parent_raw: isize,
        backdrop_raw: isize,
        window_hidden: bool,
        slots: &[HostSlotSnapshot],
    ) -> bool {
        if parent_raw == 0 {
            return false;
        }
        let parent = parent_raw as HWND;
        unsafe {
            if IsWindow(parent) == 0 {
                return false;
            }

            if window_hidden || IsIconic(parent) != 0 || IsWindowVisible(parent) == 0 {
                for slot in slots {
                    if slot.hwnd != 0 {
                        let hwnd = slot.hwnd as HWND;
                        if IsWindow(hwnd) != 0 && IsWindowVisible(hwnd) != 0 {
                            ShowWindow(hwnd, SW_HIDE);
                        }
                    }
                }
                if backdrop_raw != 0 {
                    let backdrop = backdrop_raw as HWND;
                    if IsWindow(backdrop) != 0 && IsWindowVisible(backdrop) != 0 {
                        ShowWindow(backdrop, SW_HIDE);
                    }
                }
                return false;
            }

            let mut client_rc: RECT = std::mem::zeroed();
            if GetClientRect(parent, &mut client_rc) == 0 {
                return false;
            }
            let mut origin = POINT { x: 0, y: 0 };
            ClientToScreen(parent, &mut origin);
            let client_w = (client_rc.right - client_rc.left).max(0);
            let client_h = (client_rc.bottom - client_rc.top).max(0);

            let mut above_slots: Vec<(&HostSlotSnapshot, (i32, i32, i32, i32))> = Vec::new();
            let mut behind_slots: Vec<(&HostSlotSnapshot, (i32, i32, i32, i32))> = Vec::new();

            for slot in slots {
                if slot.hwnd == 0 {
                    continue;
                }
                let hwnd = slot.hwnd as HWND;
                if IsWindow(hwnd) == 0 {
                    continue;
                }
                match slot.bounds {
                    Some((x, y, w, h)) if slot.logical_visible && w > 0 && h > 0 => {
                        if slot.above_parent {
                            above_slots.push((slot, (x, y, w, h)));
                        } else {
                            behind_slots.push((slot, (x, y, w, h)));
                        }
                    }
                    _ => {
                        if IsWindowVisible(hwnd) != 0 {
                            ShowWindow(hwnd, SW_HIDE);
                        }
                    }
                }
            }

            above_slots.sort_by(|a, b| a.0.key.cmp(&b.0.key));
            behind_slots.sort_by(|a, b| a.0.key.cmp(&b.0.key));

            for (slot, (x, y, w, h)) in &above_slots {
                let hwnd = slot.hwnd as HWND;
                let (insert_after, ex_changed) = sync_owner_and_insert_after(parent, hwnd, true);
                let tx = origin.x + *x;
                let ty = origin.y + *y;
                let was_visible = IsWindowVisible(hwnd) != 0;
                let prev_rect = window_rect_state(hwnd);
                let rect_matches = prev_rect == Some((tx, ty, *w, *h));
                let size_changed = prev_rect.map(|(_, _, pw, ph)| pw != *w || ph != *h).unwrap_or(true);
                let z_ok = if insert_after == HWND_TOP {
                    let prev = GetWindow(hwnd, GW_HWNDPREV);
                    prev.is_null() || (GetWindowLongW(prev, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST) != 0
                } else {
                    GetWindow(insert_after, GW_HWNDNEXT) == hwnd
                };

                if !was_visible || !rect_matches || !z_ok || ex_changed {
                    let flags = SWP_NOACTIVATE
                        | SWP_SHOWWINDOW
                        | if ex_changed { SWP_FRAMECHANGED } else { 0 };
                    SetWindowPos(hwnd, insert_after, tx, ty, *w, *h, flags);
                    if !was_visible || size_changed {
                        InvalidateRect(hwnd, null(), 0);
                    }
                }
            }

            let mut insert_after = parent;
            for (slot, (x, y, w, h)) in &behind_slots {
                let hwnd = slot.hwnd as HWND;
                let (_ignored_after, ex_changed) = sync_owner_and_insert_after(parent, hwnd, false);
                let tx = origin.x + *x;
                let ty = origin.y + *y;
                let was_visible = IsWindowVisible(hwnd) != 0;
                let prev_rect = window_rect_state(hwnd);
                let rect_matches = prev_rect == Some((tx, ty, *w, *h));
                let size_changed = prev_rect.map(|(_, _, pw, ph)| pw != *w || ph != *h).unwrap_or(true);
                let z_ok = GetWindow(insert_after, GW_HWNDNEXT) == hwnd;

                if !was_visible || !rect_matches || !z_ok || ex_changed {
                    let flags = SWP_NOACTIVATE
                        | SWP_SHOWWINDOW
                        | if ex_changed { SWP_FRAMECHANGED } else { 0 };
                    SetWindowPos(hwnd, insert_after, tx, ty, *w, *h, flags);
                    if !was_visible || size_changed {
                        InvalidateRect(hwnd, null(), 0);
                    }
                }
                insert_after = hwnd;
            }

            if backdrop_raw != 0 {
                let backdrop = backdrop_raw as HWND;
                if IsWindow(backdrop) != 0 {
                    if !behind_slots.is_empty() && client_w > 0 && client_h > 0 {
                        let was_visible = IsWindowVisible(backdrop) != 0;
                        let prev_rect = window_rect_state(backdrop);
                        let rect_matches = prev_rect == Some((origin.x, origin.y, client_w, client_h));
                        let size_changed = prev_rect
                            .map(|(_, _, pw, ph)| pw != client_w || ph != client_h)
                            .unwrap_or(true);
                        let z_ok = GetWindow(insert_after, GW_HWNDNEXT) == backdrop;

                        if !was_visible || !rect_matches || !z_ok {
                            SetWindowPos(
                                backdrop,
                                insert_after,
                                origin.x,
                                origin.y,
                                client_w,
                                client_h,
                                SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            );
                            if !was_visible || size_changed {
                                InvalidateRect(backdrop, null(), 0);
                            }
                        }
                    } else if IsWindowVisible(backdrop) != 0 {
                        ShowWindow(backdrop, SW_HIDE);
                    }
                }
            }

            !behind_slots.is_empty() || !above_slots.is_empty()
        }
    }

    pub fn destroy_child(video_raw: isize) {
        if video_raw != 0 {
            unsafe {
                DestroyWindow(video_raw as HWND);
            }
        }
    }

    pub fn create_offscreen_parent_hwnd() -> Result<isize, AppError> {
        ensure_class_registered();
        let class_name = to_wide("LDKickWatchMpvHost");
        let hinstance = unsafe { GetModuleHandleW(null()) };
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class_name.as_ptr(),
                null(),
                WS_POPUP | WS_VISIBLE,
                -32000,
                -32000,
                1280,
                720,
                null_mut(),
                null_mut(),
                hinstance,
                null(),
            )
        };
        if hwnd.is_null() {
            return Err(AppError::General(format!(
                "Test üst penceresi oluşturulamadı (Win32 err: {})",
                std::io::Error::last_os_error()
            )));
        }
        Ok(hwnd as isize)
    }

    pub fn pump_messages() {
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        while unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0 {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod win_host {
    use super::HostSlotSnapshot;
    use crate::error::AppError;

    pub fn install_main_subclass(_parent_raw: isize, _state_ptr: usize) -> bool {
        false
    }
    pub fn remove_main_subclass(_parent_raw: isize) {}
    pub fn start_watchdog_timer(_parent_raw: isize) {}
    pub fn stop_watchdog_timer(_parent_raw: isize) {}
    pub fn enforce_z_order(_parent_raw: isize, _video_raw: isize, _above_parent: bool) {}
    pub fn create_child_hwnd(_parent_raw: isize) -> Result<isize, AppError> {
        Ok(0)
    }
    pub fn create_backdrop_hwnd(_parent_raw: isize) -> Result<isize, AppError> {
        Ok(0)
    }
    pub fn update_child_bounds(
        _parent_raw: isize,
        _video_raw: isize,
        _x: i32,
        _y: i32,
        _w: i32,
        _h: i32,
        _visible: bool,
        _above_parent: bool,
    ) {
    }
    pub fn sync_stack(
        _parent_raw: isize,
        _backdrop_raw: isize,
        _window_hidden: bool,
        _slots: &[HostSlotSnapshot],
    ) -> bool {
        false
    }
    pub fn destroy_child(_video_raw: isize) {}
    pub fn create_offscreen_parent_hwnd() -> Result<isize, AppError> {
        Ok(0)
    }
    pub fn pump_messages() {}
}

enum MpvCommand {
    LoadStream {
        url: String,
        custom_ua: Option<String>,
        http_headers_csv: String,
    },
    SetPause(bool),
    SetVolume(f64),
    SetMute(bool),
    SeekLive,
    SeekRelative(f64),
    SeekBehindLive(f64),
    LoadVodDvr {
        vod_url: String,
        start_secs: f64,
        total_secs_hint: f64,
    },
    UpdateLiveUrl(String),
    Stop,
    Shutdown,
}

struct WorkerStartup {
    slot_id: String,
    wid: i64,
    lib: Arc<MpvLib>,
    app_handle: AppHandle,
    initial_volume: f64,
    initial_muted: bool,
    rx: Receiver<MpvCommand>,
}

struct SlotWorker {
    tx: Sender<MpvCommand>,
    join_handle: JoinHandle<()>,
}

struct SlotEntry {
    child_hwnd: isize,
    parent_hwnd: isize,
    logical_visible: bool,
    above_parent: bool,
    last_bounds: Option<(i32, i32, i32, i32)>,
    desired_volume: f64,
    desired_muted: bool,
    worker: Option<SlotWorker>,
}

pub struct MpvState {
    app_handle: AppHandle,
    main_thread_id: ThreadId,
    lib_cache: Mutex<Option<Arc<MpvLib>>>,
    slots: Mutex<HashMap<String, SlotEntry>>,
    window_hidden: AtomicBool,
    main_hwnd: AtomicIsize,
    backdrop_hwnd: AtomicIsize,
    subclass_installed: AtomicBool,
    subclass_ref_ptr: AtomicUsize,
    watchdog_active: AtomicBool,
    in_host_sync: AtomicBool,
}

impl MpvState {
    pub fn new(app_handle: AppHandle) -> Self {
        Self {
            app_handle,
            main_thread_id: thread::current().id(),
            lib_cache: Mutex::new(None),
            slots: Mutex::new(HashMap::new()),
            window_hidden: AtomicBool::new(false),
            main_hwnd: AtomicIsize::new(0),
            backdrop_hwnd: AtomicIsize::new(0),
            subclass_installed: AtomicBool::new(false),
            subclass_ref_ptr: AtomicUsize::new(0),
            watchdog_active: AtomicBool::new(false),
            in_host_sync: AtomicBool::new(false),
        }
    }

    pub fn normalize_slot_id(slot_id: Option<&str>) -> String {
        match slot_id {
            Some(s) if !s.trim().is_empty() => s.trim().to_string(),
            _ => "main".to_string(),
        }
    }

    fn snapshot_slots(slots: &HashMap<String, SlotEntry>) -> Vec<HostSlotSnapshot> {
        slots
            .iter()
            .map(|(key, entry)| HostSlotSnapshot {
                key: key.clone(),
                hwnd: entry.child_hwnd,
                logical_visible: entry.logical_visible,
                above_parent: entry.above_parent,
                bounds: entry.last_bounds,
            })
            .collect()
    }

    #[cfg(target_os = "windows")]
    fn set_window_hidden_from_subclass(&self, hidden: bool) {
        self.window_hidden.store(hidden, Ordering::SeqCst);
    }

    #[cfg(target_os = "windows")]
    fn detach_subclass_from_raw(raw_state: usize, hwnd_raw: isize) {
        if raw_state == 0 {
            return;
        }
        unsafe {
            let state_ref = &*(raw_state as *const Self);
            if state_ref.subclass_installed.swap(false, Ordering::SeqCst) {
                state_ref.watchdog_active.store(false, Ordering::SeqCst);
                win_host::stop_watchdog_timer(hwnd_raw);
                win_host::remove_main_subclass(hwnd_raw);
            }
            let ptr = state_ref.subclass_ref_ptr.swap(0, Ordering::SeqCst);
            if ptr != 0 {
                drop(Arc::from_raw(ptr as *const Self));
            }
        }
    }

    fn detach_subclass_on_ui_thread(&self, hwnd_raw: isize) {
        let target_hwnd = if hwnd_raw != 0 {
            hwnd_raw
        } else {
            self.main_hwnd.load(Ordering::SeqCst)
        };
        if self.subclass_installed.swap(false, Ordering::SeqCst) {
            self.watchdog_active.store(false, Ordering::SeqCst);
            if target_hwnd != 0 {
                win_host::stop_watchdog_timer(target_hwnd);
                win_host::remove_main_subclass(target_hwnd);
            }
        }
        let ptr = self.subclass_ref_ptr.swap(0, Ordering::SeqCst);
        if ptr != 0 {
            unsafe {
                drop(Arc::from_raw(ptr as *const Self));
            }
        }
    }

    fn sync_hosts_on_ui_thread(&self, fallback_snapshot: Option<&[HostSlotSnapshot]>) {
        struct HostSyncGuard<'a>(&'a AtomicBool);
        impl Drop for HostSyncGuard<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }

        if self
            .in_host_sync
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let _guard = HostSyncGuard(&self.in_host_sync);

        let live_snapshot: Option<Vec<HostSlotSnapshot>> = self
            .slots
            .try_lock()
            .ok()
            .map(|guard| Self::snapshot_slots(&guard));
        let snapshot_ref: &[HostSlotSnapshot] = match (live_snapshot.as_deref(), fallback_snapshot)
        {
            (Some(live), _) => live,
            (None, Some(fallback)) => fallback,
            (None, None) => return,
        };

        let mut parent_raw = self.main_hwnd.load(Ordering::SeqCst);
        if parent_raw == 0 {
            if let Ok(resolved) = self.main_hwnd_raw() {
                if resolved != 0 {
                    self.main_hwnd.store(resolved, Ordering::SeqCst);
                    parent_raw = resolved;
                }
            }
        }

        let backdrop_raw = self.backdrop_hwnd.load(Ordering::SeqCst);
        let any_visible = win_host::sync_stack(
            parent_raw,
            backdrop_raw,
            self.window_hidden.load(Ordering::SeqCst),
            snapshot_ref,
        );

        if parent_raw != 0 {
            if any_visible {
                if self
                    .watchdog_active
                    .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
                {
                    win_host::start_watchdog_timer(parent_raw);
                }
            } else if self.watchdog_active.swap(false, Ordering::SeqCst) {
                win_host::stop_watchdog_timer(parent_raw);
            }
        }
    }

    pub fn attach_main_window(self: &Arc<Self>, window: &tauri::WebviewWindow) {
        #[cfg(target_os = "windows")]
        let parent_raw = match window.hwnd() {
            Ok(hwnd) => hwnd.0 as isize,
            Err(err) => {
                log::warn!("Ana pencere HWND alınamadı (attach_main_window): {}", err);
                return;
            }
        };
        #[cfg(not(target_os = "windows"))]
        let parent_raw = {
            let _ = window;
            0isize
        };

        if parent_raw == 0 {
            return;
        }

        self.main_hwnd.store(parent_raw, Ordering::SeqCst);
        let this = Arc::clone(self);
        if let Err(err) = self.run_on_ui_sync(move || {
            if this.backdrop_hwnd.load(Ordering::SeqCst) == 0 {
                match win_host::create_backdrop_hwnd(parent_raw) {
                    Ok(backdrop) if backdrop != 0 => {
                        if this
                            .backdrop_hwnd
                            .compare_exchange(0, backdrop, Ordering::SeqCst, Ordering::SeqCst)
                            .is_err()
                        {
                            win_host::destroy_child(backdrop);
                        }
                    }
                    Ok(_) => {}
                    Err(err) => {
                        log::warn!("Oynatıcı arka plan penceresi oluşturulamadı: {}", err);
                    }
                }
            }

            if this
                .subclass_installed
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                let raw_ptr = Arc::into_raw(Arc::clone(&this)) as usize;
                this.subclass_ref_ptr.store(raw_ptr, Ordering::SeqCst);
                if !win_host::install_main_subclass(parent_raw, raw_ptr) {
                    this.subclass_installed.store(false, Ordering::SeqCst);
                    let ptr = this.subclass_ref_ptr.swap(0, Ordering::SeqCst);
                    if ptr != 0 {
                        unsafe {
                            drop(Arc::from_raw(ptr as *const Self));
                        }
                    }
                }
            }

            this.sync_hosts_on_ui_thread(None);
            Ok(())
        }) {
            log::warn!("Ana pencere alt sınıfı bağlanamadı: {}", err);
        }
    }

    fn get_or_load_lib(&self) -> Result<Arc<MpvLib>, AppError> {
        let mut guard = self
            .lib_cache
            .lock()
            .map_err(|_| AppError::General("libmpv önbellek kilidi bozuldu".to_string()))?;
        if let Some(lib) = guard.as_ref() {
            return Ok(Arc::clone(lib));
        }
        let lib = Arc::new(MpvLib::load(Some(&self.app_handle))?);
        *guard = Some(Arc::clone(&lib));
        Ok(lib)
    }

    fn run_on_ui_sync<T: Send + 'static>(
        &self,
        f: impl FnOnce() -> Result<T, AppError> + Send + 'static,
    ) -> Result<T, AppError> {
        if thread::current().id() == self.main_thread_id {
            return f();
        }
        let (tx, rx) = mpsc::sync_channel(1);
        self.app_handle
            .run_on_main_thread(move || {
                let res = f();
                let _ = tx.send(res);
            })
            .map_err(|e| AppError::General(format!("Ana UI iş parçacığı çağrısı başarısız: {}", e)))?;

        rx.recv().map_err(|_| {
            AppError::General("Ana UI iş parçacığından yanıt alınamadı".to_string())
        })?
    }

    fn main_hwnd_raw(&self) -> Result<isize, AppError> {
        let cached = self.main_hwnd.load(Ordering::SeqCst);
        if cached != 0 {
            return Ok(cached);
        }
        let window = self
            .app_handle
            .get_webview_window("main")
            .ok_or_else(|| AppError::General("Ana pencere bulunamadı".to_string()))?;

        #[cfg(target_os = "windows")]
        {
            let hwnd = window
                .hwnd()
                .map_err(|e| AppError::General(format!("Pencere HWND alınamadı: {}", e)))?;
            let raw = hwnd.0 as isize;
            self.main_hwnd.store(raw, Ordering::SeqCst);
            return Ok(raw);
        }

        #[cfg(not(target_os = "windows"))]
        {
            let _ = window;
            Ok(0)
        }
    }

    fn ensure_slot_host(&self, slot_key: &str) -> Result<(isize, isize), AppError> {
        {
            let slots = self
                .slots
                .lock()
                .map_err(|_| AppError::General("Oynatıcı slot kilidi bozuldu".to_string()))?;
            if let Some(entry) = slots.get(slot_key) {
                return Ok((entry.parent_hwnd, entry.child_hwnd));
            }
        }

        let need_backdrop = self.backdrop_hwnd.load(Ordering::SeqCst) == 0;
        let (parent_raw, child_raw, maybe_backdrop) = self.run_on_ui_sync({
            let app = self.app_handle.clone();
            move || {
                let window = app
                    .get_webview_window("main")
                    .ok_or_else(|| AppError::General("Ana pencere bulunamadı".to_string()))?;

                #[cfg(target_os = "windows")]
                let parent = window
                    .hwnd()
                    .map_err(|e| AppError::General(format!("Pencere HWND alınamadı: {}", e)))?
                    .0 as isize;
                #[cfg(not(target_os = "windows"))]
                let parent = {
                    let _ = window;
                    0isize
                };

                let child = win_host::create_child_hwnd(parent)?;
                let backdrop = if need_backdrop && parent != 0 {
                    win_host::create_backdrop_hwnd(parent).unwrap_or(0)
                } else {
                    0
                };
                Ok((parent, child, backdrop))
            }
        })?;

        if parent_raw != 0 {
            let _ = self
                .main_hwnd
                .compare_exchange(0, parent_raw, Ordering::SeqCst, Ordering::SeqCst);
        }
        if maybe_backdrop != 0
            && self
                .backdrop_hwnd
                .compare_exchange(0, maybe_backdrop, Ordering::SeqCst, Ordering::SeqCst)
                .is_err()
        {
            let _ = self.run_on_ui_sync(move || {
                win_host::destroy_child(maybe_backdrop);
                Ok(())
            });
        }

        let existing_pair: Option<(isize, isize)> = {
            let mut slots = self
                .slots
                .lock()
                .map_err(|_| AppError::General("Oynatıcı slot kilidi bozuldu".to_string()))?;

            if let Some(existing) = slots.get(slot_key) {
                Some((existing.parent_hwnd, existing.child_hwnd))
            } else {
                slots.insert(
                    slot_key.to_string(),
                    SlotEntry {
                        child_hwnd: child_raw,
                        parent_hwnd: parent_raw,
                        logical_visible: false,
                        above_parent: false,
                        last_bounds: None,
                        desired_volume: 100.0,
                        desired_muted: false,
                        worker: None,
                    },
                );
                None
            }
        };

        if let Some((existing_parent, existing_child)) = existing_pair {
            if child_raw != 0 && child_raw != existing_child {
                let _ = self.run_on_ui_sync(move || {
                    win_host::destroy_child(child_raw);
                    Ok(())
                });
            }
            return Ok((existing_parent, existing_child));
        }

        Ok((parent_raw, child_raw))
    }

    fn ensure_worker(&self, slot_key: &str) -> Result<Sender<MpvCommand>, AppError> {
        let (_parent_raw, child_raw) = self.ensure_slot_host(slot_key)?;
        let lib = self.get_or_load_lib()?;

        let mut slots = self
            .slots
            .lock()
            .map_err(|_| AppError::General("Oynatıcı slot kilidi bozuldu".to_string()))?;
        let entry = slots
            .get_mut(slot_key)
            .ok_or_else(|| AppError::General("Oynatıcı slotu bulunamadı".to_string()))?;

        if let Some(worker) = entry.worker.as_ref() {
            if !worker.join_handle.is_finished() {
                return Ok(worker.tx.clone());
            }
            entry.worker = None;
        }

        let (tx, rx) = mpsc::channel();
        let (init_tx, init_rx) = mpsc::sync_channel::<Result<(), AppError>>(1);
        let startup = WorkerStartup {
            slot_id: slot_key.to_string(),
            wid: child_raw as i64,
            lib,
            app_handle: self.app_handle.clone(),
            initial_volume: entry.desired_volume,
            initial_muted: entry.desired_muted,
            rx,
        };

        let thread_name = format!("mpv-{}", slot_key);
        let join_handle = thread::Builder::new()
            .name(thread_name)
            .spawn(move || run_mpv_worker(startup, init_tx))
            .map_err(|e| AppError::General(format!("mpv iş parçacığı başlatılamadı: {}", e)))?;

        match init_rx.recv() {
            Ok(Ok(())) => {
                entry.worker = Some(SlotWorker {
                    tx: tx.clone(),
                    join_handle,
                });
                Ok(tx)
            }
            Ok(Err(err)) => {
                let _ = join_handle.join();
                Err(err)
            }
            Err(_) => {
                let _ = join_handle.join();
                Err(AppError::General(
                    "mpv başlatma iş parçacığı beklenmedik şekilde sonlandı".to_string(),
                ))
            }
        }
    }

    fn active_worker_tx(&self, slot_key: &str) -> Result<Option<Sender<MpvCommand>>, AppError> {
        let slots = self
            .slots
            .lock()
            .map_err(|_| AppError::General("Oynatıcı slot kilidi bozuldu".to_string()))?;
        Ok(slots
            .get(slot_key)
            .and_then(|entry| entry.worker.as_ref())
            .filter(|w| !w.join_handle.is_finished())
            .map(|w| w.tx.clone()))
    }

    pub fn load_stream(
        &self,
        url: &str,
        headers: Option<&HashMap<String, String>>,
        slot_id: Option<&str>,
    ) -> Result<(), AppError> {
        let validated = validate_stream_url(url)?;
        let (custom_ua, http_headers_csv) = sanitize_http_headers(headers)?;
        let key = Self::normalize_slot_id(slot_id);
        let tx = self.ensure_worker(&key)?;

        tx.send(MpvCommand::LoadStream {
            url: validated.to_string(),
            custom_ua,
            http_headers_csv,
        })
        .map_err(|_| AppError::General("mpv oynatıcıya komut gönderilemedi".to_string()))
    }

    pub fn set_bounds(
        self: &Arc<Self>,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        scale_factor: f64,
        slot_id: Option<&str>,
        above_parent: Option<bool>,
    ) -> Result<(), AppError> {
        let key = Self::normalize_slot_id(slot_id);
        let (parent_raw, child_raw) = self.ensure_slot_host(&key)?;

        let safe_scale = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        let px_x = (x * safe_scale).round() as i32;
        let px_y = (y * safe_scale).round() as i32;
        let px_w = (width * safe_scale).round().max(0.0) as i32;
        let px_h = (height * safe_scale).round().max(0.0) as i32;

        let (visible_now, above_now, snapshot) = {
            let mut slots = self
                .slots
                .lock()
                .map_err(|_| AppError::General("Oynatıcı slot kilidi bozuldu".to_string()))?;
            let (vis, above) = if let Some(entry) = slots.get_mut(&key) {
                entry.last_bounds = Some((px_x, px_y, px_w, px_h));
                if let Some(above) = above_parent {
                    entry.above_parent = above;
                }
                (
                    entry.logical_visible && !self.window_hidden.load(Ordering::SeqCst),
                    entry.above_parent,
                )
            } else {
                (false, false)
            };
            (vis, above, Self::snapshot_slots(&slots))
        };

        let this = Arc::clone(self);
        self.run_on_ui_sync(move || {
            if !visible_now {
                win_host::update_child_bounds(
                    parent_raw,
                    child_raw,
                    px_x,
                    px_y,
                    px_w,
                    px_h,
                    false,
                    above_now,
                );
            }
            this.sync_hosts_on_ui_thread(Some(&snapshot));
            Ok(())
        })
    }

    pub fn set_visible(
        self: &Arc<Self>,
        visible: bool,
        slot_id: Option<&str>,
        above_parent: Option<bool>,
    ) -> Result<(), AppError> {
        let key = Self::normalize_slot_id(slot_id);

        if visible {
            let _ = self.ensure_slot_host(&key)?;
        }

        let snapshot_opt: Option<Vec<HostSlotSnapshot>> = {
            let mut slots = self
                .slots
                .lock()
                .map_err(|_| AppError::General("Oynatıcı slot kilidi bozuldu".to_string()))?;
            if let Some(entry) = slots.get_mut(&key) {
                entry.logical_visible = visible;
                if let Some(above) = above_parent {
                    entry.above_parent = above;
                }
                Some(Self::snapshot_slots(&slots))
            } else {
                None
            }
        };

        if let Some(snapshot) = snapshot_opt {
            let this = Arc::clone(self);
            self.run_on_ui_sync(move || {
                this.sync_hosts_on_ui_thread(Some(&snapshot));
                Ok(())
            })?;
        }

        Ok(())
    }

    pub fn set_pause(&self, paused: bool, slot_id: Option<&str>) -> Result<(), AppError> {
        let key = Self::normalize_slot_id(slot_id);
        if let Some(tx) = self.active_worker_tx(&key)? {
            let _ = tx.send(MpvCommand::SetPause(paused));
        }
        Ok(())
    }

    pub fn set_volume(&self, volume: f64, slot_id: Option<&str>) -> Result<(), AppError> {
        let key = Self::normalize_slot_id(slot_id);
        let clamped = if volume.is_finite() {
            volume.clamp(0.0, 100.0)
        } else {
            100.0
        };

        let tx_opt = {
            let mut slots = self
                .slots
                .lock()
                .map_err(|_| AppError::General("Oynatıcı slot kilidi bozuldu".to_string()))?;
            if let Some(entry) = slots.get_mut(&key) {
                entry.desired_volume = clamped;
                entry
                    .worker
                    .as_ref()
                    .filter(|w| !w.join_handle.is_finished())
                    .map(|w| w.tx.clone())
            } else {
                None
            }
        };

        if let Some(tx) = tx_opt {
            let _ = tx.send(MpvCommand::SetVolume(clamped));
        }
        Ok(())
    }

    pub fn set_mute(&self, muted: bool, slot_id: Option<&str>) -> Result<(), AppError> {
        let key = Self::normalize_slot_id(slot_id);

        let tx_opt = {
            let mut slots = self
                .slots
                .lock()
                .map_err(|_| AppError::General("Oynatıcı slot kilidi bozuldu".to_string()))?;
            if let Some(entry) = slots.get_mut(&key) {
                entry.desired_muted = muted;
                entry
                    .worker
                    .as_ref()
                    .filter(|w| !w.join_handle.is_finished())
                    .map(|w| w.tx.clone())
            } else {
                None
            }
        };

        if let Some(tx) = tx_opt {
            let _ = tx.send(MpvCommand::SetMute(muted));
        }
        Ok(())
    }

    pub fn seek_live(&self, slot_id: Option<&str>) -> Result<(), AppError> {
        let key = Self::normalize_slot_id(slot_id);
        if let Some(tx) = self.active_worker_tx(&key)? {
            let _ = tx.send(MpvCommand::SeekLive);
        }
        Ok(())
    }

    pub fn seek_relative(&self, delta_secs: f64, slot_id: Option<&str>) -> Result<(), AppError> {
        if !delta_secs.is_finite() {
            return Err(AppError::InvalidInput("Geçersiz sarma süresi".to_string()));
        }
        let key = Self::normalize_slot_id(slot_id);
        if let Some(tx) = self.active_worker_tx(&key)? {
            let _ = tx.send(MpvCommand::SeekRelative(delta_secs));
        }
        Ok(())
    }

    pub fn seek_behind_live(
        &self,
        behind_secs: f64,
        slot_id: Option<&str>,
    ) -> Result<(), AppError> {
        if !behind_secs.is_finite() {
            return Err(AppError::InvalidInput("Geçersiz canlı farkı".to_string()));
        }
        let key = Self::normalize_slot_id(slot_id);
        if let Some(tx) = self.active_worker_tx(&key)? {
            let _ = tx.send(MpvCommand::SeekBehindLive(behind_secs.max(0.0)));
        }
        Ok(())
    }

    pub fn load_vod_dvr(
        &self,
        vod_url: &str,
        start_secs: f64,
        total_secs_hint: f64,
        slot_id: Option<&str>,
    ) -> Result<(), AppError> {
        let validated = validate_stream_url(vod_url)?;
        let safe_start = if start_secs.is_finite() {
            start_secs.max(0.0)
        } else {
            0.0
        };
        let safe_hint = if total_secs_hint.is_finite() {
            total_secs_hint.max(0.0)
        } else {
            0.0
        };
        let key = Self::normalize_slot_id(slot_id);
        let tx = self.ensure_worker(&key)?;
        tx.send(MpvCommand::LoadVodDvr {
            vod_url: validated.to_string(),
            start_secs: safe_start,
            total_secs_hint: safe_hint,
        })
        .map_err(|_| AppError::General("mpv oynatıcıya VOD DVR komutu gönderilemedi".to_string()))
    }

    pub fn update_live_url(&self, url: &str, slot_id: Option<&str>) -> Result<(), AppError> {
        let validated = validate_stream_url(url)?;
        let key = Self::normalize_slot_id(slot_id);
        if let Some(tx) = self.active_worker_tx(&key)? {
            let _ = tx.send(MpvCommand::UpdateLiveUrl(validated.to_string()));
        }
        Ok(())
    }

    pub fn stop(self: &Arc<Self>, slot_id: Option<&str>) -> Result<(), AppError> {
        let key = Self::normalize_slot_id(slot_id);
        let snapshot_opt = {
            let mut slots = self
                .slots
                .lock()
                .map_err(|_| AppError::General("Oynatıcı slot kilidi bozuldu".to_string()))?;
            if let Some(entry) = slots.get_mut(&key) {
                entry.logical_visible = false;
                entry.above_parent = false;
                if let Some(worker) = entry.worker.as_ref() {
                    if !worker.join_handle.is_finished() {
                        let _ = worker.tx.send(MpvCommand::Stop);
                    }
                }
                Some(Self::snapshot_slots(&slots))
            } else {
                None
            }
        };

        if let Some(snapshot) = snapshot_opt {
            let this = Arc::clone(self);
            let _ = self.run_on_ui_sync(move || {
                this.sync_hosts_on_ui_thread(Some(&snapshot));
                Ok(())
            });
        }
        Ok(())
    }

    pub fn stop_all(self: &Arc<Self>) {
        let mut txs: Vec<Sender<MpvCommand>> = Vec::new();
        let snapshot = {
            let Ok(mut slots) = self.slots.lock() else {
                return;
            };
            for entry in slots.values_mut() {
                entry.logical_visible = false;
                entry.above_parent = false;
                if let Some(w) = entry.worker.as_ref().filter(|w| !w.join_handle.is_finished()) {
                    txs.push(w.tx.clone());
                }
            }
            Self::snapshot_slots(&slots)
        };

        for tx in txs {
            let _ = tx.send(MpvCommand::Stop);
        }

        if !snapshot.is_empty() || self.backdrop_hwnd.load(Ordering::SeqCst) != 0 {
            let this = Arc::clone(self);
            let _ = self.run_on_ui_sync(move || {
                this.sync_hosts_on_ui_thread(Some(&snapshot));
                Ok(())
            });
        }
    }

    pub fn on_window_minimized_or_hidden(self: &Arc<Self>) {
        self.window_hidden.store(true, Ordering::SeqCst);
        let snapshot = {
            let Ok(slots) = self.slots.lock() else {
                return;
            };
            Self::snapshot_slots(&slots)
        };

        if !snapshot.is_empty() || self.backdrop_hwnd.load(Ordering::SeqCst) != 0 {
            let this = Arc::clone(self);
            let _ = self.run_on_ui_sync(move || {
                this.sync_hosts_on_ui_thread(Some(&snapshot));
                Ok(())
            });
        }
    }

    pub fn on_window_restored(self: &Arc<Self>) {
        self.window_hidden.store(false, Ordering::SeqCst);
        let snapshot = {
            let Ok(slots) = self.slots.lock() else {
                return;
            };
            Self::snapshot_slots(&slots)
        };

        if !snapshot.is_empty() || self.backdrop_hwnd.load(Ordering::SeqCst) != 0 {
            let this = Arc::clone(self);
            let _ = self.run_on_ui_sync(move || {
                this.sync_hosts_on_ui_thread(Some(&snapshot));
                Ok(())
            });
        }
    }

    pub fn on_window_moved(self: &Arc<Self>) {
        if self.window_hidden.load(Ordering::SeqCst) {
            return;
        }
        let snapshot = {
            let Ok(slots) = self.slots.lock() else {
                return;
            };
            Self::snapshot_slots(&slots)
        };

        if snapshot.iter().any(|s| s.logical_visible) {
            let this = Arc::clone(self);
            let _ = self.run_on_ui_sync(move || {
                this.sync_hosts_on_ui_thread(Some(&snapshot));
                Ok(())
            });
        }
    }

    pub fn ensure_z_order(self: &Arc<Self>) {
        if self.window_hidden.load(Ordering::SeqCst) {
            return;
        }
        let snapshot = {
            let Ok(slots) = self.slots.lock() else {
                return;
            };
            Self::snapshot_slots(&slots)
        };

        if snapshot.iter().any(|s| s.logical_visible) {
            let this = Arc::clone(self);
            let _ = self.run_on_ui_sync(move || {
                this.sync_hosts_on_ui_thread(Some(&snapshot));
                Ok(())
            });
        }
    }

    pub fn shutdown_all(self: &Arc<Self>) {
        let drained: Vec<(Option<SlotWorker>, isize)> = {
            let Ok(mut slots) = self.slots.lock() else {
                return;
            };
            slots
                .drain()
                .map(|(_, entry)| (entry.worker, entry.child_hwnd))
                .collect()
        };

        let mut hwnds = Vec::with_capacity(drained.len());
        for (worker_opt, hwnd) in drained {
            if let Some(worker) = worker_opt {
                let _ = worker.tx.send(MpvCommand::Shutdown);
                let _ = worker.join_handle.join();
            }
            if hwnd != 0 {
                hwnds.push(hwnd);
            }
        }

        let backdrop_raw = self.backdrop_hwnd.swap(0, Ordering::SeqCst);
        let main_raw = self.main_hwnd.load(Ordering::SeqCst);
        let this = Arc::clone(self);
        let _ = self.run_on_ui_sync(move || {
            for hwnd in hwnds {
                win_host::destroy_child(hwnd);
            }
            if backdrop_raw != 0 {
                win_host::destroy_child(backdrop_raw);
            }
            this.detach_subclass_on_ui_thread(main_raw);
            Ok(())
        });
    }
}

fn configure_and_init_mpv(
    lib: &Arc<MpvLib>,
    wid: i64,
    initial_volume: f64,
    initial_muted: bool,
) -> Result<MpvHandle, AppError> {
    let attempts = [
        ("gpu-next,gpu", Some("d3d11"), "auto-safe"),
        ("gpu", Some("d3d11"), "no"),
        ("gpu,direct3d", None, "no"),
    ];

    let mut last_err = None;
    for (idx, (vo, gpu_api, hwdec)) in attempts.iter().enumerate() {
        let handle = MpvHandle::create(Arc::clone(lib))?;
        let mut setup_res = Ok(());

        setup_res = setup_res.and_then(|_| handle.set_option_i64("wid", wid));
        setup_res = setup_res.and_then(|_| handle.set_option_string("profile", "low-latency"));
        setup_res = setup_res.and_then(|_| handle.set_option_string("vo", vo));
        if let Some(api) = gpu_api {
            setup_res = setup_res.and_then(|_| handle.set_option_string("gpu-api", api));
        }
        setup_res = setup_res.and_then(|_| handle.set_option_string("hwdec", hwdec));
        let _ = handle.set_option_string("hwdec-codecs", "all");

        setup_res = setup_res
            .and_then(|_| handle.set_option_string("cache", "no"))
            .and_then(|_| handle.set_option_string("cache-pause", "no"))
            .and_then(|_| handle.set_option_string("demuxer-readahead-secs", "0.15"))
            .and_then(|_| handle.set_option_string("demuxer-max-bytes", "16MiB"))
            .and_then(|_| handle.set_option_string("demuxer-max-back-bytes", "2MiB"))
            .and_then(|_| handle.set_option_string("hr-seek", "no"))
            .and_then(|_| handle.set_option_string("audio-buffer", "0.22"))
            .and_then(|_| handle.set_option_string("audio-pitch-correction", "yes"))
            .and_then(|_| handle.set_option_string("framedrop", "vo"))
            .and_then(|_| {
                handle.set_option_string(
                    "demuxer-lavf-o",
                    "live_start_index=-1,fflags=nobuffer,http_persistent=1,http_multiple=1",
                )
            })
            .and_then(|_| handle.set_option_string("demuxer-lavf-probesize", "32768"))
            .and_then(|_| handle.set_option_string("demuxer-lavf-analyzeduration", "0.15"))
            .and_then(|_| handle.set_option_string("untimed", "no"))
            .and_then(|_| handle.set_option_string("video-sync", "audio"))
            .and_then(|_| handle.set_option_string("hls-bitrate", "max"))
            .and_then(|_| handle.set_option_string("idle", "yes"))
            .and_then(|_| handle.set_option_string("keep-open", "no"))
            .and_then(|_| handle.set_option_string("osc", "no"))
            .and_then(|_| handle.set_option_string("osd-level", "0"))
            .and_then(|_| handle.set_option_string("input-default-bindings", "no"))
            .and_then(|_| handle.set_option_string("input-vo-keyboard", "no"))
            .and_then(|_| handle.set_option_string("input-cursor", "no"))
            .and_then(|_| handle.set_option_string("cursor-autohide", "no"))
            .and_then(|_| handle.set_option_string("force-window", "no"))
            .and_then(|_| handle.set_option_string("keepaspect", "yes"))
            .and_then(|_| handle.set_option_string("background-color", "#000000"))
            .and_then(|_| handle.set_option_string("network-timeout", "10"))
            .and_then(|_| handle.set_option_string("user-agent", DEFAULT_CHROME_UA))
            .and_then(|_| {
                handle.set_option_string(
                    "http-header-fields",
                    "Referer: https://kick.com/,Origin: https://kick.com",
                )
            })
            .and_then(|_| {
                handle.set_option_string(
                    "stream-lavf-o",
                    "reconnect=1,reconnect_streamed=1,reconnect_delay_max=2",
                )
            });

        let _ = handle.set_option_string("swapchain-depth", "2");
        let _ = handle.set_option_string("title", "LD KickWatch");
        let _ = handle.set_option_string("volume", &format!("{:.0}", initial_volume));
        let _ = handle.set_option_string("mute", if initial_muted { "yes" } else { "no" });

        match setup_res.and_then(|_| handle.initialize()) {
            Ok(()) => {
                if idx > 0 {
                    log::warn!(
                        "libmpv yazılımsal fallback profiliyle başlatıldı (vo={}, hwdec={}).",
                        vo,
                        hwdec
                    );
                }
                return Ok(handle);
            }
            Err(err) => {
                log::warn!(
                    "libmpv başlatma denemesi #{} (vo={}, hwdec={}) başarısız: {}",
                    idx + 1,
                    vo,
                    hwdec,
                    err
                );
                last_err = Some(err);
            }
        }
    }

    Err(last_err.unwrap_or_else(|| {
        AppError::General("libmpv hiçbir video çıkış profili ile başlatılamadı".to_string())
    }))
}

fn parse_http_headers_csv(csv: &str) -> Vec<(String, String)> {
    csv.split(',')
        .filter_map(|entry| {
            let (k, v) = entry.split_once(':')?;
            let key = k.trim();
            let val = v.trim();
            if key.is_empty() || val.is_empty() {
                None
            } else {
                Some((key.to_string(), val.to_string()))
            }
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DvrPlaybackMode {
    Live,
    RamDvr,
    VodDvr,
}

impl DvrPlaybackMode {
    fn as_str(self) -> &'static str {
        match self {
            DvrPlaybackMode::Live => "live",
            DvrPlaybackMode::RamDvr => "ram",
            DvrPlaybackMode::VodDvr => "vod",
        }
    }
}

fn apply_live_mpv_profile(handle: &MpvHandle, slot_id: &str) {
    let checks = [
        ("start", "none"),
        ("cache", "no"),
        ("cache-pause", "no"),
        ("hr-seek", "no"),
        ("demuxer-readahead-secs", "0.15"),
        ("demuxer-max-bytes", "16MiB"),
        ("demuxer-max-back-bytes", "2MiB"),
        ("demuxer-lavf-probesize", "32768"),
        ("demuxer-lavf-analyzeduration", "0.15"),
    ];
    for (k, v) in checks {
        if let Err(err) = handle.set_property_string(k, v) {
            log::warn!("[mpv:{}] live profile '{}'={} failed: {}", slot_id, k, v, err);
        }
    }
    let _ = handle.set_property_f64("speed", 1.0);
}

fn apply_dvr_mpv_profile(handle: &MpvHandle, start_secs: f64, is_local_ram: bool, slot_id: &str) {
    let start_str = format!("{:.2}", start_secs);
    let checks = [
        ("cache", "yes"),
        ("cache-pause", "yes"),
        ("hr-seek", "yes"),
        ("demuxer-readahead-secs", if is_local_ram { "12" } else { "8" }),
        ("demuxer-max-bytes", "64MiB"),
        ("demuxer-max-back-bytes", "64MiB"),
        ("demuxer-lavf-format", ""),
        (
            "demuxer-lavf-o",
            if is_local_ram {
                "live_start_index=0,http_persistent=1"
            } else {
                "http_persistent=1,http_multiple=1"
            },
        ),
        (
            "stream-lavf-o",
            if is_local_ram {
                "reconnect=0"
            } else {
                "reconnect=1,reconnect_streamed=1,reconnect_delay_max=2"
            },
        ),
        ("demuxer-lavf-probesize", "131072"),
        ("demuxer-lavf-analyzeduration", "0.5"),
        ("start", start_str.as_str()),
    ];
    for (k, v) in checks {
        if let Err(err) = handle.set_property_string(k, v) {
            log::warn!("[mpv:{}] dvr profile '{}'={} failed: {}", slot_id, k, v, err);
        }
    }
    let _ = handle.set_property_f64("speed", 1.0);
}

fn start_playback_source(
    handle: &MpvHandle,
    url: &str,
    ua: &str,
    http_headers_csv: &str,
    slot_id: &str,
    record_dvr: bool,
) -> Result<Option<HlsPipeSession>, AppError> {
    apply_live_mpv_profile(handle, slot_id);
    let header_pairs = parse_http_headers_csv(http_headers_csv);
    let pipe_res = match HlsPipeSession::start(url, ua, &header_pairs, record_dvr) {
        Ok(res) => res,
        Err(err) => {
            log::warn!(
                "[mpv:{}] Rust HLS pipe başlatılamadı, doğrudan HLS moduna dönülüyor: {}",
                slot_id,
                err
            );
            PipeStartResult::DirectFallback(url.to_string())
        }
    };

    match pipe_res {
        PipeStartResult::Piped(session) => {
            let _ = handle.set_property_string("demuxer-lavf-format", "mpegts");
            let _ =
                handle.set_property_string("demuxer-lavf-o", "fflags=+nobuffer+discardcorrupt");
            let _ = handle.set_property_string("stream-lavf-o", "reconnect=0");
            log::info!(
                "[mpv:{}] Rust HLS Pipe aktif (mode={}, dvr={}) -> {}",
                slot_id,
                session.mode().as_str(),
                record_dvr,
                session.local_url()
            );
            handle.command(&["loadfile", session.local_url(), "replace"])?;
            Ok(Some(session))
        }
        PipeStartResult::DirectFallback(direct_url) => {
            let _ = handle.set_property_string("demuxer-lavf-format", "");
            let _ = handle.set_property_string(
                "demuxer-lavf-o",
                "live_start_index=-1,fflags=nobuffer,http_persistent=1,http_multiple=1",
            );
            let _ = handle.set_property_string(
                "stream-lavf-o",
                "reconnect=1,reconnect_streamed=1,reconnect_delay_max=2",
            );
            log::info!("[mpv:{}] Doğrudan HLS fallback aktif: {}", slot_id, direct_url);
            handle.command(&["loadfile", &direct_url, "replace"])?;
            Ok(None)
        }
    }
}

fn static_vod_duration(handle: &MpvHandle, hint_secs: f64, tp: Option<f64>) -> f64 {
    let mpv_dur = handle
        .get_property_f64("duration")
        .filter(|d| d.is_finite() && *d > 0.0)
        .unwrap_or(0.0);
    mpv_dur.max(hint_secs).max(tp.unwrap_or(0.0)).max(0.0)
}

fn ram_dvr_window(
    handle: &MpvHandle,
    active_pipe: &Option<HlsPipeSession>,
    vod_duration_hint: f64,
) -> (f64, f64, f64) {
    let ring_secs = active_pipe
        .as_ref()
        .map(|p| p.dvr_total_secs())
        .unwrap_or(vod_duration_hint)
        .max(0.1);
    let pts_bounds = active_pipe.as_ref().and_then(|p| p.dvr_pts_bounds());
    let max_pts = handle
        .get_property_f64("duration")
        .filter(|d| d.is_finite() && *d > 0.0)
        .or_else(|| pts_bounds.map(|(_, e)| e))
        .unwrap_or(ring_secs);
    let min_pts = pts_bounds
        .map(|(s, _)| s)
        .unwrap_or_else(|| (max_pts - ring_secs).max(0.0))
        .min(max_pts);
    (min_pts, max_pts, ring_secs)
}

struct WorkerPlaybackState {
    current_url: Option<String>,
    current_ua: String,
    current_headers_csv: String,
    active_pipe: Option<HlsPipeSession>,
    is_playing: bool,
    file_loaded: bool,
    file_loaded_at: Option<Instant>,
    is_paused: bool,
    catchup_active: bool,
    dvr_mode: DvrPlaybackMode,
    vod_duration_hint: f64,
    ignore_next_end_file: bool,
    logged_pipeline: bool,
    last_error: Option<String>,
    wall_anchor: Option<(Instant, f64)>,
    prev_pts: Option<f64>,
    stream_start_pts: Option<f64>,
}

impl WorkerPlaybackState {
    fn reset_common_playback(&mut self) {
        self.is_paused = false;
        self.is_playing = false;
        self.file_loaded = false;
        self.file_loaded_at = None;
        self.catchup_active = false;
        self.last_error = None;
        self.wall_anchor = None;
        self.prev_pts = None;
        self.stream_start_pts = None;
    }

    fn switch_to_live_edge(
        &mut self,
        handle: &MpvHandle,
        slot_id: &str,
        record_dvr: bool,
        mark_ignore_end_file: bool,
    ) {
        self.active_pipe = None;
        self.dvr_mode = DvrPlaybackMode::Live;
        self.vod_duration_hint = 0.0;
        self.reset_common_playback();
        let _ = handle.set_property_flag("pause", false);
        apply_live_mpv_profile(handle, slot_id);
        if let Some(ref url) = self.current_url {
            if mark_ignore_end_file {
                self.ignore_next_end_file = true;
            }
            match start_playback_source(
                handle,
                url,
                &self.current_ua,
                &self.current_headers_csv,
                slot_id,
                record_dvr,
            ) {
                Ok(pipe_opt) => {
                    self.active_pipe = pipe_opt;
                }
                Err(err) => {
                    self.last_error = Some(err.to_string());
                }
            }
        }
    }

    fn try_enter_ram_dvr(&mut self, handle: &MpvHandle, slot_id: &str, behind_secs: f64) -> bool {
        let Some((dvr_total, pts_bounds, playlist_url)) = self.active_pipe.as_ref().map(|p| {
            (
                p.dvr_total_secs(),
                p.dvr_pts_bounds(),
                p.dvr_playlist_url().to_string(),
            )
        }) else {
            return false;
        };
        if dvr_total < 2.0 {
            return false;
        }
        if let Some(ref pipe) = self.active_pipe {
            pipe.detach_live_consumer();
        }
        let target_start = match pts_bounds {
            Some((start_pts, end_pts)) => {
                (end_pts - behind_secs.max(1.0)).clamp(start_pts, (end_pts - 1.5).max(start_pts))
            }
            None => -behind_secs.clamp(1.0, (dvr_total - 1.0).max(1.0)),
        };
        self.dvr_mode = DvrPlaybackMode::RamDvr;
        self.vod_duration_hint = dvr_total;
        self.reset_common_playback();
        self.ignore_next_end_file = true;
        let _ = handle.set_property_flag("pause", false);
        apply_dvr_mpv_profile(handle, target_start, true, slot_id);
        if let Err(err) = handle.command(&["loadfile", &playlist_url, "replace"]) {
            self.last_error = Some(err.to_string());
        }
        true
    }
}

fn run_mpv_worker(startup: WorkerStartup, init_tx: mpsc::SyncSender<Result<(), AppError>>) {
    let WorkerStartup {
        slot_id,
        wid,
        lib,
        app_handle,
        initial_volume,
        initial_muted,
        rx,
    } = startup;

    let record_dvr = slot_id == "main";
    let handle = match configure_and_init_mpv(&lib, wid, initial_volume, initial_muted) {
        Ok(h) => {
            if let Err(err) = h.request_log_messages("warn") {
                log::warn!("[mpv:{}] {}", slot_id, err);
            }
            let _ = init_tx.send(Ok(()));
            h
        }
        Err(err) => {
            let _ = init_tx.send(Err(err));
            return;
        }
    };

    let mut st = WorkerPlaybackState {
        current_url: None,
        current_ua: DEFAULT_CHROME_UA.to_string(),
        current_headers_csv: "Referer: https://kick.com/,Origin: https://kick.com".to_string(),
        active_pipe: None,
        is_playing: false,
        file_loaded: false,
        file_loaded_at: None,
        is_paused: false,
        catchup_active: false,
        dvr_mode: DvrPlaybackMode::Live,
        vod_duration_hint: 0.0,
        ignore_next_end_file: false,
        logged_pipeline: false,
        last_error: None,
        wall_anchor: None,
        prev_pts: None,
        stream_start_pts: None,
    };
    let mut last_stats_emit = Instant::now();
    let mut force_emit_stats = false;

    loop {
        // Drain pending IPC commands before polling mpv events
        let mut should_exit = false;
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                MpvCommand::LoadStream {
                    url,
                    custom_ua,
                    http_headers_csv,
                } => {
                    st.active_pipe = None;
                    let ua = custom_ua.unwrap_or_else(|| DEFAULT_CHROME_UA.to_string());
                    let _ = handle.set_property_string("user-agent", &ua);
                    let _ = handle.set_property_string("http-header-fields", &http_headers_csv);
                    let _ = handle.set_property_flag("pause", false);

                    if st.current_url.is_some() {
                        st.ignore_next_end_file = true;
                    }
                    st.current_url = Some(url.clone());
                    st.current_ua = ua;
                    st.current_headers_csv = http_headers_csv;
                    st.dvr_mode = DvrPlaybackMode::Live;
                    st.vod_duration_hint = 0.0;
                    st.reset_common_playback();

                    match start_playback_source(
                        &handle,
                        &url,
                        &st.current_ua,
                        &st.current_headers_csv,
                        &slot_id,
                        record_dvr,
                    ) {
                        Ok(pipe_opt) => {
                            st.active_pipe = pipe_opt;
                        }
                        Err(err) => {
                            st.last_error = Some(err.to_string());
                            let _ = app_handle.emit(
                                "mpv:stats",
                                MpvStatsEvent::idle(&slot_id, st.last_error.clone()),
                            );
                        }
                    }
                }
                MpvCommand::UpdateLiveUrl(new_url) => {
                    st.current_url = Some(new_url.clone());
                    if let Some(ref pipe) = st.active_pipe {
                        let _ = pipe.update_playlist_url(&new_url);
                    }
                }
                MpvCommand::SetPause(paused) => {
                    st.is_paused = paused;
                    force_emit_stats = true;
                    let _ = handle.set_property_flag("pause", paused);
                    if paused && st.catchup_active {
                        let _ = handle.set_property_f64("speed", 1.0);
                        st.catchup_active = false;
                    }
                }
                MpvCommand::SetVolume(vol) => {
                    let _ = handle.set_property_f64("volume", vol);
                }
                MpvCommand::SetMute(muted) => {
                    let _ = handle.set_property_flag("mute", muted);
                }
                MpvCommand::SeekRelative(delta_secs) => match st.dvr_mode {
                    DvrPlaybackMode::VodDvr => {
                        let tp = handle.get_property_f64("time-pos").unwrap_or(0.0);
                        let dur = static_vod_duration(&handle, st.vod_duration_hint, Some(tp));
                        let target = (tp + delta_secs).clamp(0.0, (dur - 2.0).max(0.0));
                        let _ = handle.command(&["seek", &format!("{:.2}", target), "absolute+exact"]);
                        force_emit_stats = true;
                    }
                    DvrPlaybackMode::RamDvr => {
                        let (min_pts, max_pts, _ring_secs) =
                            ram_dvr_window(&handle, &st.active_pipe, st.vod_duration_hint);
                        let cur = handle.get_property_f64("time-pos").unwrap_or(max_pts);
                        let target = (cur + delta_secs).clamp(min_pts, max_pts);
                        if delta_secs > 0.0 && (max_pts - target) <= 2.0 {
                            st.switch_to_live_edge(&handle, &slot_id, record_dvr, true);
                        } else {
                            let _ = handle
                                .command(&["seek", &format!("{:.2}", target), "absolute+exact"]);
                            force_emit_stats = true;
                        }
                    }
                    DvrPlaybackMode::Live => {
                        if delta_secs < 0.0
                            && st.try_enter_ram_dvr(&handle, &slot_id, -delta_secs)
                        {
                            force_emit_stats = true;
                        }
                    }
                },
                MpvCommand::SeekBehindLive(behind_secs) => {
                    let behind = behind_secs.max(0.0);
                    if behind <= 2.0 && st.dvr_mode != DvrPlaybackMode::Live {
                        st.switch_to_live_edge(&handle, &slot_id, record_dvr, true);
                    } else {
                        match st.dvr_mode {
                            DvrPlaybackMode::VodDvr => {
                                let tp = handle.get_property_f64("time-pos");
                                let dur = static_vod_duration(&handle, st.vod_duration_hint, tp);
                                let target = (dur - behind).clamp(0.0, (dur - 2.0).max(0.0));
                                let _ = handle.command(&[
                                    "seek",
                                    &format!("{:.2}", target),
                                    "absolute+exact",
                                ]);
                                force_emit_stats = true;
                            }
                            DvrPlaybackMode::RamDvr => {
                                let (min_pts, max_pts, _ring_secs) =
                                    ram_dvr_window(&handle, &st.active_pipe, st.vod_duration_hint);
                                let target =
                                    (max_pts - behind).clamp(min_pts, (max_pts - 1.0).max(min_pts));
                                let _ = handle.command(&[
                                    "seek",
                                    &format!("{:.2}", target),
                                    "absolute+exact",
                                ]);
                                force_emit_stats = true;
                            }
                            DvrPlaybackMode::Live => {
                                if behind > 2.0
                                    && st.try_enter_ram_dvr(&handle, &slot_id, behind)
                                {
                                    force_emit_stats = true;
                                }
                            }
                        }
                    }
                }
                MpvCommand::LoadVodDvr {
                    vod_url,
                    start_secs,
                    total_secs_hint,
                } => {
                    let had_active_playback =
                        st.active_pipe.is_some() || st.is_playing || st.file_loaded;
                    st.active_pipe = None;
                    st.dvr_mode = DvrPlaybackMode::VodDvr;
                    st.vod_duration_hint = total_secs_hint.max(0.0);
                    st.reset_common_playback();
                    if had_active_playback {
                        st.ignore_next_end_file = true;
                    }
                    let safe_start = if total_secs_hint > 10.0 {
                        start_secs.clamp(0.0, total_secs_hint - 8.0)
                    } else {
                        start_secs.max(0.0)
                    };

                    let _ = handle.set_property_flag("pause", false);
                    apply_dvr_mpv_profile(&handle, safe_start, false, &slot_id);

                    if let Err(err) = handle.command(&["loadfile", &vod_url, "replace"]) {
                        st.last_error = Some(err.to_string());
                        let _ = app_handle.emit(
                            "mpv:stats",
                            MpvStatsEvent::idle(&slot_id, st.last_error.clone()),
                        );
                    }
                }
                MpvCommand::SeekLive => {
                    st.switch_to_live_edge(&handle, &slot_id, record_dvr, true);
                    if let Some(ref err) = st.last_error {
                        let _ = app_handle
                            .emit("mpv:stats", MpvStatsEvent::idle(&slot_id, Some(err.clone())));
                    }
                }
                MpvCommand::Stop => {
                    st.active_pipe = None;
                    if st.current_url.is_some() {
                        st.ignore_next_end_file = true;
                    }
                    st.current_url = None;
                    st.dvr_mode = DvrPlaybackMode::Live;
                    st.vod_duration_hint = 0.0;
                    st.reset_common_playback();
                    apply_live_mpv_profile(&handle, &slot_id);
                    let _ = handle.command(&["stop"]);
                    let _ = app_handle.emit("mpv:stats", MpvStatsEvent::idle(&slot_id, None));
                }
                MpvCommand::Shutdown => {
                    st.active_pipe = None;
                    let _ = handle.command(&["quit"]);
                    should_exit = true;
                    break;
                }
            }
        }

        if should_exit {
            break;
        }

        // Process mpv event queue with short 35ms timeout for snappy command handling
        let mut timeout = 0.035;
        loop {
            let Some(ev) = handle.wait_event(timeout) else {
                break;
            };
            timeout = 0.0;

            match ev.event_id {
                MPV_EVENT_NONE => break,
                MPV_EVENT_SHUTDOWN => {
                    st.active_pipe = None;
                    st.dvr_mode = DvrPlaybackMode::Live;
                    st.vod_duration_hint = 0.0;
                    st.reset_common_playback();
                    should_exit = true;
                    break;
                }
                MPV_EVENT_START_FILE => {
                    st.is_playing = false;
                    st.file_loaded = false;
                    st.file_loaded_at = None;
                    st.last_error = None;
                    st.logged_pipeline = false;
                    st.wall_anchor = None;
                    st.prev_pts = None;
                    st.stream_start_pts = None;
                }
                MPV_EVENT_LOG_MESSAGE => {
                    if !ev.data.is_null() {
                        let msg = unsafe { &*ev.data.cast::<MpvEventLogMessage>() };
                        let prefix = if msg.prefix.is_null() {
                            "mpv".to_string()
                        } else {
                            unsafe { CStr::from_ptr(msg.prefix) }
                                .to_string_lossy()
                                .into_owned()
                        };
                        let level_str = if msg.level.is_null() {
                            "warn".to_string()
                        } else {
                            unsafe { CStr::from_ptr(msg.level) }
                                .to_string_lossy()
                                .into_owned()
                        };
                        let text = if msg.text.is_null() {
                            String::new()
                        } else {
                            unsafe { CStr::from_ptr(msg.text) }
                                .to_string_lossy()
                                .trim_end()
                                .to_string()
                        };
                        if !text.is_empty() {
                            if msg.log_level <= MPV_LOG_LEVEL_ERROR {
                                log::error!("[mpv:{}:{}:{}] {}", slot_id, level_str, prefix, text);
                            } else {
                                log::warn!("[mpv:{}:{}:{}] {}", slot_id, level_str, prefix, text);
                            }
                        }
                    }
                }
                MPV_EVENT_FILE_LOADED | MPV_EVENT_PLAYBACK_RESTART => {
                    if ev.event_id == MPV_EVENT_FILE_LOADED {
                        let _ = handle.set_property_string("start", "none");
                    }
                    st.file_loaded = true;
                    st.file_loaded_at.get_or_insert_with(Instant::now);
                    st.ignore_next_end_file = false;
                    st.last_error = None;
                    if handle.get_property_flag("vo-configured").unwrap_or(false)
                        || handle.get_property_i64("height").unwrap_or(0) > 0
                    {
                        st.is_playing = true;
                        force_emit_stats = true;
                    }
                    if let Some(tp) = handle.get_property_f64("time-pos") {
                        st.wall_anchor = Some((Instant::now(), tp));
                        st.prev_pts = Some(tp);
                        if ev.event_id == MPV_EVENT_PLAYBACK_RESTART {
                            st.stream_start_pts.get_or_insert(tp);
                        }
                    }
                    if ev.event_id == MPV_EVENT_PLAYBACK_RESTART || !st.logged_pipeline {
                        let current_vo = handle
                            .get_property_string("current-vo")
                            .unwrap_or_default();
                        let hwdec_current = handle
                            .get_property_string("hwdec-current")
                            .unwrap_or_default();
                        let video_codec = handle
                            .get_property_string("video-codec")
                            .unwrap_or_default();
                        let height = handle.get_property_i64("height").unwrap_or(0);
                        if !current_vo.is_empty() || !hwdec_current.is_empty() {
                            st.logged_pipeline = true;
                            log::info!(
                                "[mpv:{}] Pipeline aktif: vo={}, hwdec={}, codec={}, yukseklik={}p",
                                slot_id,
                                if current_vo.is_empty() { "yok" } else { &current_vo },
                                if hwdec_current.is_empty() { "software" } else { &hwdec_current },
                                if video_codec.is_empty() { "bilinmiyor" } else { &video_codec },
                                height
                            );
                        }
                    }
                }
                MPV_EVENT_IDLE => {
                    if st.current_url.is_none() {
                        st.is_playing = false;
                        st.file_loaded = false;
                        st.file_loaded_at = None;
                    }
                }
                MPV_EVENT_END_FILE => {
                    if st.ignore_next_end_file {
                        st.ignore_next_end_file = false;
                        continue;
                    }
                    let (reason, err_code) = if !ev.data.is_null() {
                        let end = unsafe { &*ev.data.cast::<MpvEventEndFile>() };
                        (end.reason, end.error)
                    } else {
                        (MPV_END_FILE_REASON_ERROR, ev.error)
                    };

                    if reason == MPV_END_FILE_REASON_STOP || reason == MPV_END_FILE_REASON_QUIT {
                        continue;
                    }

                    // If RAM or VOD DVR replay reaches the end, recover cleanly back to live edge
                    if st.dvr_mode != DvrPlaybackMode::Live && reason == MPV_END_FILE_REASON_EOF {
                        if st.current_url.is_some() {
                            st.switch_to_live_edge(&handle, &slot_id, record_dvr, false);
                            if st.last_error.is_none() {
                                continue;
                            }
                        }
                    }

                    let pipe_err = st
                        .active_pipe
                        .as_ref()
                        .and_then(|pipe| pipe.snapshot().last_error);
                    st.active_pipe = None;
                    st.dvr_mode = DvrPlaybackMode::Live;
                    st.vod_duration_hint = 0.0;
                    st.reset_common_playback();
                    apply_live_mpv_profile(&handle, &slot_id);

                    let msg = if let Some(upstream_err) = pipe_err {
                        upstream_err
                    } else if reason == MPV_END_FILE_REASON_ERROR {
                        format!(
                            "Yayın akışı kesildi ({})",
                            lib.error_message(if err_code != 0 { err_code } else { ev.error })
                        )
                    } else if reason == MPV_END_FILE_REASON_EOF {
                        "Yayın akışı sonlandı".to_string()
                    } else {
                        "Yayın akışı beklenmedik şekilde durdu".to_string()
                    };
                    st.last_error = Some(msg.clone());
                    let _ = app_handle.emit("mpv:stats", MpvStatsEvent::idle(&slot_id, Some(msg)));
                }
                _ => {}
            }
        }

        if should_exit {
            break;
        }

        if st.file_loaded && !st.is_playing {
            let vo_ready = handle.get_property_flag("vo-configured").unwrap_or(false)
                || handle.get_property_i64("height").unwrap_or(0) > 0
                || st
                    .file_loaded_at
                    .is_some_and(|t| t.elapsed() >= Duration::from_millis(1200));
            if vo_ready {
                st.is_playing = true;
                force_emit_stats = true;
            }
        }

        // Emit periodic telemetry & run smooth 2-gear live-edge catch-up every 400ms
        if force_emit_stats || last_stats_emit.elapsed() >= Duration::from_millis(400) {
            force_emit_stats = false;
            last_stats_emit = Instant::now();

            let cache_duration = handle
                .get_property_f64("demuxer-cache-duration")
                .unwrap_or(0.0)
                .max(0.0);
            let is_buffering = handle
                .get_property_flag("paused-for-cache")
                .unwrap_or(false);
            st.is_paused = handle.get_property_flag("pause").unwrap_or(st.is_paused);

            let fps = handle
                .get_property_f64("estimated-vf-fps")
                .filter(|v| *v > 0.0)
                .or_else(|| handle.get_property_f64("container-fps"))
                .unwrap_or(0.0)
                .max(0.0);
            let bitrate = handle
                .get_property_f64("video-bitrate")
                .unwrap_or(0.0)
                .max(0.0);
            let video_height = handle.get_property_i64("height").unwrap_or(0).max(0);
            let mut speed = handle.get_property_f64("speed").unwrap_or(1.0);

            let time_pos = handle.get_property_f64("time-pos");
            let mut anchor_drift = 0.0;

            if st.is_playing && st.dvr_mode == DvrPlaybackMode::Live {
                if let Some(tp) = time_pos {
                    if st.stream_start_pts.is_none() {
                        st.stream_start_pts = Some(tp);
                    }
                    // Guard against HLS PTS discontinuity / reset
                    if let Some(pp) = st.prev_pts {
                        if (tp - pp).abs() > 12.0 || tp < -2.0 {
                            st.wall_anchor = Some((Instant::now(), tp));
                            st.stream_start_pts = Some(tp);
                        }
                    }
                    st.prev_pts = Some(tp);

                    match st.wall_anchor {
                        Some((anchor_instant, anchor_tp)) => {
                            let elapsed_wall = anchor_instant.elapsed().as_secs_f64();
                            let elapsed_media = tp - anchor_tp;
                            anchor_drift = (elapsed_wall - elapsed_media).max(0.0);
                            if elapsed_media - elapsed_wall > 0.3 {
                                st.wall_anchor = Some((Instant::now(), tp));
                                anchor_drift = 0.0;
                            }
                        }
                        None => {
                            st.wall_anchor = Some((Instant::now(), tp));
                        }
                    }
                }
            }

            let pipe_snap_opt = st.active_pipe.as_ref().map(|p| p.snapshot());

            let (ram_back_secs, vod_position_secs, vod_duration_secs, behind_live_secs, stream_uptime_secs) =
                if !st.is_playing {
                    (0.0, 0.0, 0.0, 0.0, 0.0)
                } else {
                    match st.dvr_mode {
                        DvrPlaybackMode::Live => {
                            let ram_back = st
                                .active_pipe
                                .as_ref()
                                .map(|p| p.dvr_total_secs())
                                .unwrap_or(0.0);
                            let uptime = pipe_snap_opt
                                .as_ref()
                                .and_then(|s| s.stream_uptime_secs)
                                .unwrap_or(0.0);
                            (ram_back, 0.0, 0.0, 0.0, uptime)
                        }
                        DvrPlaybackMode::RamDvr => {
                            let (min_pts, max_pts, ring_secs) =
                                ram_dvr_window(&handle, &st.active_pipe, st.vod_duration_hint);
                            let tp = time_pos.unwrap_or(max_pts).clamp(min_pts, max_pts);
                            let behind = (max_pts - tp).clamp(0.0, ring_secs);
                            let pos_in_ring = (ring_secs - behind).clamp(0.0, ring_secs);
                            let uptime = pipe_snap_opt
                                .as_ref()
                                .and_then(|s| s.stream_uptime_secs)
                                .unwrap_or(ring_secs);
                            (ring_secs, pos_in_ring, ring_secs, behind, uptime)
                        }
                        DvrPlaybackMode::VodDvr => {
                            let vod_dur =
                                static_vod_duration(&handle, st.vod_duration_hint, time_pos);
                            let tp_val = time_pos.unwrap_or(0.0).clamp(0.0, vod_dur.max(0.0));
                            let behind = (vod_dur - tp_val).max(0.0);
                            (0.0, tp_val, vod_dur, behind, vod_dur)
                        }
                    }
                };

            let (latency_sec, behind_cdn_opt) = if !st.is_playing {
                (0.0, None)
            } else if st.dvr_mode != DvrPlaybackMode::Live {
                (behind_live_secs, None)
            } else if let Some(ref snap) = pipe_snap_opt {
                let played_secs = match (st.stream_start_pts, time_pos) {
                    (Some(s), Some(tp)) => (tp - s).max(0.0),
                    _ => 0.0,
                };
                let behind_cdn = (snap.live_edge_media_secs - played_secs).max(0.0);
                let lat = (snap.base_ingest_secs
                    + behind_cdn.max(anchor_drift).max(cache_duration))
                .max(0.0);
                (lat, Some((snap.calibrated, behind_cdn)))
            } else {
                const BASE_LIVE_HEADROOM_SECS: f64 = 1.25;
                let lat = (BASE_LIVE_HEADROOM_SECS + cache_duration.max(anchor_drift)).max(0.0);
                (lat, None)
            };

            if st.is_playing
                && !st.is_paused
                && !is_buffering
                && st.dvr_mode == DvrPlaybackMode::Live
            {
                let desired_speed = match behind_cdn_opt {
                    Some((calibrated, behind_cdn)) => {
                        let has_safe_buffer =
                            cache_duration >= 0.28 || (calibrated && behind_cdn >= 1.35);
                        if has_safe_buffer && behind_cdn > 2.6 {
                            1.12
                        } else if has_safe_buffer
                            && (behind_cdn > 1.35 || (!calibrated && latency_sec > 2.2))
                        {
                            1.06
                        } else if st.catchup_active && behind_cdn > 0.95 && cache_duration >= 0.22 {
                            1.04
                        } else {
                            1.0
                        }
                    }
                    None => {
                        if latency_sec > 2.4 && cache_duration >= 0.28 {
                            1.06
                        } else if st.catchup_active && latency_sec > 1.6 && cache_duration >= 0.22 {
                            1.04
                        } else {
                            1.0
                        }
                    }
                };

                if (desired_speed - speed).abs() > 0.005 {
                    if handle.set_property_f64("speed", desired_speed).is_ok() {
                        let was_active = st.catchup_active;
                        st.catchup_active = desired_speed > 1.005;
                        speed = desired_speed;
                        if was_active && !st.catchup_active {
                            if let Some(tp) = time_pos {
                                st.wall_anchor = Some((Instant::now(), tp));
                            }
                        }
                    }
                }
            } else if st.catchup_active || (speed - 1.0).abs() > 0.005 {
                if handle.set_property_f64("speed", 1.0).is_ok() {
                    st.catchup_active = false;
                    speed = 1.0;
                }
            }

            if st.current_url.is_some() || st.last_error.is_some() {
                let stats = MpvStatsEvent {
                    slot_id: slot_id.clone(),
                    latency_sec,
                    cache_duration,
                    fps,
                    bitrate,
                    is_buffering,
                    is_paused: st.is_paused,
                    is_playing: st.is_playing,
                    video_height,
                    playback_speed: speed,
                    dvr_mode: st.dvr_mode.as_str().to_string(),
                    is_timeshifted: st.dvr_mode != DvrPlaybackMode::Live,
                    behind_live_secs,
                    ram_back_secs,
                    vod_position_secs,
                    vod_duration_secs,
                    stream_uptime_secs,
                    error: st.last_error.clone(),
                };
                let _ = app_handle.emit("mpv:stats", &stats);
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct MpvSmokeReport {
    pub pipe_mode: String,
    pub vo: String,
    pub hwdec: String,
    pub video_codec: String,
    pub audio_codec: String,
    pub width: i64,
    pub height: i64,
    pub fps: f64,
    pub bitrate: f64,
    pub cache_duration: f64,
    pub estimated_latency_sec: f64,
    pub segments_streamed: u64,
    pub bytes_streamed: u64,
    pub dvr_total_secs: f64,
    pub hot_swap_ok: bool,
    pub ram_dvr_ok: bool,
    pub ram_dvr_seek_ok: bool,
    pub return_live_ok: bool,
    pub time_to_first_frame_ms: u128,
    pub is_playing: bool,
    pub warnings: Vec<String>,
    pub error: Option<String>,
}

/// Self-contained headless hardware + CDN smoke test exercising the exact
/// `libmpv-2.dll` + Win32 child `HWND` + Rust HLS pipe + Kick header pipeline,
/// live catch-up, hot URL swap, RAM DVR transition/seek, and return-to-live.
pub fn run_live_smoke_test(url: &str, max_secs: u64) -> Result<MpvSmokeReport, AppError> {
    let validated = validate_stream_url(url)?;
    let (custom_ua, http_headers_csv) = sanitize_http_headers(None)?;
    let lib = Arc::new(MpvLib::load(None)?);

    let parent_hwnd = win_host::create_offscreen_parent_hwnd()?;
    let child_hwnd = match win_host::create_child_hwnd(parent_hwnd) {
        Ok(hwnd) => hwnd,
        Err(err) => {
            win_host::destroy_child(parent_hwnd);
            return Err(err);
        }
    };
    win_host::update_child_bounds(parent_hwnd, child_hwnd, 0, 0, 1280, 720, true, false);

    let mut report = MpvSmokeReport {
        pipe_mode: String::new(),
        vo: String::new(),
        hwdec: String::new(),
        video_codec: String::new(),
        audio_codec: String::new(),
        width: 0,
        height: 0,
        fps: 0.0,
        bitrate: 0.0,
        cache_duration: 0.0,
        estimated_latency_sec: 0.0,
        segments_streamed: 0,
        bytes_streamed: 0,
        dvr_total_secs: 0.0,
        hot_swap_ok: false,
        ram_dvr_ok: false,
        ram_dvr_seek_ok: false,
        return_live_ok: false,
        time_to_first_frame_ms: 0,
        is_playing: false,
        warnings: Vec::new(),
        error: None,
    };

    {
        let handle = match configure_and_init_mpv(&lib, child_hwnd as i64, 0.0, true) {
            Ok(h) => h,
            Err(err) => {
                win_host::destroy_child(child_hwnd);
                win_host::destroy_child(parent_hwnd);
                return Err(err);
            }
        };

        let _ = handle.request_log_messages("warn");
        let ua = custom_ua.as_deref().unwrap_or(DEFAULT_CHROME_UA);
        let _ = handle.set_property_string("user-agent", ua);
        let _ = handle.set_property_string("http-header-fields", &http_headers_csv);

        let started_at = Instant::now();
        let mut active_pipe = match start_playback_source(
            &handle,
            validated.as_str(),
            ua,
            &http_headers_csv,
            "smoke",
            true,
        ) {
            Ok(pipe_opt) => {
                report.pipe_mode = pipe_opt
                    .as_ref()
                    .map(|p| p.mode().as_str().to_string())
                    .unwrap_or_else(|| "direct".to_string());
                pipe_opt
            }
            Err(err) => {
                report.error = Some(err.to_string());
                None
            }
        };

        if report.error.is_none() {
            let max_duration = Duration::from_secs(max_secs.max(16));
            let mut playback_started_at: Option<Instant> = None;
            let mut stream_start_pts: Option<f64> = None;
            let mut prev_pts: Option<f64> = None;
            let mut wall_anchor: Option<(Instant, f64)> = None;
            let mut catchup_active = false;
            let mut hot_swapped = false;

            while started_at.elapsed() < max_duration {
                win_host::pump_messages();

                let mut timeout = 0.05;
                let mut should_break = false;
                loop {
                    let Some(ev) = handle.wait_event(timeout) else {
                        break;
                    };
                    timeout = 0.0;

                    match ev.event_id {
                        MPV_EVENT_NONE => break,
                        MPV_EVENT_SHUTDOWN => {
                            should_break = true;
                            break;
                        }
                        MPV_EVENT_LOG_MESSAGE => {
                            if !ev.data.is_null() {
                                let msg = unsafe { &*ev.data.cast::<MpvEventLogMessage>() };
                                let prefix = if msg.prefix.is_null() {
                                    "mpv".to_string()
                                } else {
                                    unsafe { CStr::from_ptr(msg.prefix) }
                                        .to_string_lossy()
                                        .into_owned()
                                };
                                let level_str = if msg.level.is_null() {
                                    "warn".to_string()
                                } else {
                                    unsafe { CStr::from_ptr(msg.level) }
                                        .to_string_lossy()
                                        .into_owned()
                                };
                                let text = if msg.text.is_null() {
                                    String::new()
                                } else {
                                    unsafe { CStr::from_ptr(msg.text) }
                                        .to_string_lossy()
                                        .trim_end()
                                        .to_string()
                                };
                                if !text.is_empty() && report.warnings.len() < 40 {
                                    report
                                        .warnings
                                        .push(format!("[{}:{}] {}", level_str, prefix, text));
                                }
                            }
                        }
                        MPV_EVENT_FILE_LOADED | MPV_EVENT_PLAYBACK_RESTART => {
                            report.is_playing = true;
                            if playback_started_at.is_none() {
                                playback_started_at = Some(Instant::now());
                                report.time_to_first_frame_ms = started_at.elapsed().as_millis();
                            }
                            if let Some(tp) = handle.get_property_f64("time-pos") {
                                wall_anchor = Some((Instant::now(), tp));
                                prev_pts = Some(tp);
                                if ev.event_id == MPV_EVENT_PLAYBACK_RESTART {
                                    stream_start_pts.get_or_insert(tp);
                                }
                            }
                        }
                        MPV_EVENT_END_FILE => {
                            let (reason, err_code) = if !ev.data.is_null() {
                                let end = unsafe { &*ev.data.cast::<MpvEventEndFile>() };
                                (end.reason, end.error)
                            } else {
                                (MPV_END_FILE_REASON_ERROR, ev.error)
                            };
                            if reason != MPV_END_FILE_REASON_STOP
                                && reason != MPV_END_FILE_REASON_QUIT
                            {
                                report.error = Some(format!(
                                    "MPV_EVENT_END_FILE reason={} err={}",
                                    reason,
                                    lib.error_message(if err_code != 0 {
                                        err_code
                                    } else {
                                        ev.error
                                    })
                                ));
                                should_break = true;
                                break;
                            }
                        }
                        _ => {}
                    }
                }

                if should_break {
                    break;
                }

                let time_pos = handle.get_property_f64("time-pos");
                let cache_duration = handle
                    .get_property_f64("demuxer-cache-duration")
                    .unwrap_or(0.0)
                    .max(0.0);
                let mut anchor_drift = 0.0;
                if report.is_playing {
                    if let Some(tp) = time_pos {
                        if stream_start_pts.is_none() {
                            stream_start_pts = Some(tp);
                        }
                        if let Some(pp) = prev_pts {
                            if (tp - pp).abs() > 12.0 || tp < -2.0 {
                                stream_start_pts = Some(tp);
                                wall_anchor = Some((Instant::now(), tp));
                            }
                        }
                        prev_pts = Some(tp);
                        match wall_anchor {
                            Some((anchor_inst, anchor_tp)) => {
                                let elapsed_wall = anchor_inst.elapsed().as_secs_f64();
                                let elapsed_media = tp - anchor_tp;
                                anchor_drift = (elapsed_wall - elapsed_media).max(0.0);
                                if elapsed_media - elapsed_wall > 0.3 {
                                    wall_anchor = Some((Instant::now(), tp));
                                    anchor_drift = 0.0;
                                }
                            }
                            None => wall_anchor = Some((Instant::now(), tp)),
                        }
                    }
                }

                if report.is_playing {
                    if let Some(ref pipe) = active_pipe {
                        let snap = pipe.snapshot();
                        let played_secs = match (stream_start_pts, time_pos) {
                            (Some(s), Some(tp)) => (tp - s).max(0.0),
                            _ => 0.0,
                        };
                        let behind_cdn = (snap.live_edge_media_secs - played_secs).max(0.0);
                        let lat = (snap.base_ingest_secs
                            + behind_cdn.max(anchor_drift).max(cache_duration))
                        .max(0.0);
                        let has_safe_buffer =
                            cache_duration >= 0.28 || (snap.calibrated && behind_cdn >= 1.35);
                        let desired_speed = if has_safe_buffer && behind_cdn > 2.6 {
                            1.12
                        } else if has_safe_buffer
                            && (behind_cdn > 1.35 || (!snap.calibrated && lat > 2.2))
                        {
                            1.06
                        } else if catchup_active && behind_cdn > 0.95 && cache_duration >= 0.22 {
                            1.04
                        } else {
                            1.0
                        };
                        let cur_spd = handle.get_property_f64("speed").unwrap_or(1.0);
                        if (desired_speed - cur_spd).abs() > 0.005
                            && handle.set_property_f64("speed", desired_speed).is_ok()
                        {
                            catchup_active = desired_speed > 1.005;
                        }
                    }
                }

                if let Some(pb_at) = playback_started_at {
                    if !hot_swapped && pb_at.elapsed() >= Duration::from_secs(4) {
                        hot_swapped = true;
                        if let Some(ref pipe) = active_pipe {
                            report.hot_swap_ok = pipe.update_playlist_url(validated.as_str()).is_ok();
                        }
                    }

                    let h = handle.get_property_i64("height").unwrap_or(0);
                    let w = handle.get_property_i64("width").unwrap_or(0);
                    let (pipe_segs, dvr_secs) = active_pipe
                        .as_ref()
                        .map(|p| (p.snapshot().segments_streamed, p.dvr_total_secs()))
                        .unwrap_or((1, 0.0));
                    if pb_at.elapsed() >= Duration::from_secs(9) && h > 0 && pipe_segs >= 2 {
                        report.width = w;
                        report.height = h;
                        report.vo = handle
                            .get_property_string("current-vo")
                            .unwrap_or_default();
                        report.hwdec = handle
                            .get_property_string("hwdec-current")
                            .unwrap_or_default();
                        report.video_codec = handle
                            .get_property_string("video-codec")
                            .unwrap_or_default();
                        report.audio_codec = handle
                            .get_property_string("audio-codec")
                            .unwrap_or_default();
                        report.fps = handle
                            .get_property_f64("estimated-vf-fps")
                            .filter(|v| *v > 0.0)
                            .or_else(|| handle.get_property_f64("container-fps"))
                            .unwrap_or(0.0);
                        report.bitrate = handle.get_property_f64("video-bitrate").unwrap_or(0.0);
                        report.cache_duration = cache_duration;
                        report.dvr_total_secs = dvr_secs;
                        if let Some(ref pipe) = active_pipe {
                            let snap = pipe.snapshot();
                            report.segments_streamed = snap.segments_streamed;
                            report.bytes_streamed = snap.bytes_streamed;
                            let played_secs = match (stream_start_pts, time_pos) {
                                (Some(s), Some(tp)) => (tp - s).max(0.0),
                                _ => 0.0,
                            };
                            let behind_cdn = (snap.live_edge_media_secs - played_secs).max(0.0);
                            report.estimated_latency_sec = (snap.base_ingest_secs
                                + behind_cdn.max(report.cache_duration))
                            .max(0.0);
                        } else {
                            report.estimated_latency_sec = 1.25 + report.cache_duration;
                        }
                        break;
                    }
                }
            }
        }

        // Phase 2 & 3: test RAM DVR transition -> seek -> return to live (if live phase succeeded)
        if report.error.is_none() && report.is_playing && report.dvr_total_secs >= 3.0 {
            if let Some(ref pipe) = active_pipe {
                pipe.detach_live_consumer();
                let dvr_url = pipe.dvr_playlist_url().to_string();
                let pts_bounds = pipe.dvr_pts_bounds();
                let target_start = match pts_bounds {
                    Some((start_pts, end_pts)) => {
                        (end_pts - 4.0).clamp(start_pts, (end_pts - 1.5).max(start_pts))
                    }
                    None => -4.0,
                };
                apply_dvr_mpv_profile(&handle, target_start, true, "smoke");
                if let Err(err) = handle.command(&["loadfile", &dvr_url, "replace"]) {
                    report.error = Some(format!("RAM DVR loadfile failed: {}", err));
                } else {
                    let phase_start = Instant::now();
                    let mut ignore_old_end = true;
                    while phase_start.elapsed() < Duration::from_secs(6) {
                        win_host::pump_messages();
                        while let Some(ev) = handle.wait_event(0.05) {
                            match ev.event_id {
                                MPV_EVENT_NONE => break,
                                MPV_EVENT_FILE_LOADED | MPV_EVENT_PLAYBACK_RESTART => {
                                    ignore_old_end = false;
                                    if handle.get_property_i64("height").unwrap_or(0) > 0 {
                                        report.ram_dvr_ok = true;
                                    }
                                }
                                MPV_EVENT_END_FILE => {
                                    if ignore_old_end {
                                        ignore_old_end = false;
                                        continue;
                                    }
                                    let end = if !ev.data.is_null() {
                                        unsafe { &*ev.data.cast::<MpvEventEndFile>() }.reason
                                    } else {
                                        MPV_END_FILE_REASON_ERROR
                                    };
                                    if end != MPV_END_FILE_REASON_STOP
                                        && end != MPV_END_FILE_REASON_QUIT
                                    {
                                        report.error = Some(format!("RAM DVR END_FILE reason={}", end));
                                        break;
                                    }
                                }
                                _ => {}
                            }
                        }
                        if report.error.is_some()
                            || (report.ram_dvr_ok && phase_start.elapsed() >= Duration::from_millis(900))
                        {
                            break;
                        }
                    }

                    if report.error.is_none() && report.ram_dvr_ok {
                        let tp_before = handle.get_property_f64("time-pos");
                        let dur_dvr = handle.get_property_f64("duration");
                        let pct_before = handle.get_property_f64("percent-pos");
                        println!(
                            "[SMOKE RAM DVR] pts_bounds={:?} target_start={:.2} before_seek: time-pos={:?} duration={:?} percent-pos={:?} ring_secs={:.2}",
                            pts_bounds, target_start, tp_before, dur_dvr, pct_before, pipe.dvr_total_secs()
                        );
                        let min_bound = pts_bounds.map(|(s, _)| s).unwrap_or(0.0);
                        let seek_target = (tp_before.unwrap_or(target_start) - 2.0).max(min_bound);
                        if handle
                            .command(&["seek", &format!("{:.2}", seek_target), "absolute+exact"])
                            .is_ok()
                        {
                            let seek_wait = Instant::now();
                            while seek_wait.elapsed() < Duration::from_millis(1200) {
                                win_host::pump_messages();
                                while let Some(ev) = handle.wait_event(0.05) {
                                    if ev.event_id == MPV_EVENT_NONE {
                                        break;
                                    }
                                }
                            }
                            let tp_after = handle.get_property_f64("time-pos");
                            println!("[SMOKE RAM DVR] seek_target={:.2} after_seek: time-pos={:?}", seek_target, tp_after);
                            report.ram_dvr_seek_ok = match (tp_before, tp_after) {
                                (Some(b), Some(a)) => {
                                    let stepped_back = a < b + 0.5 && (a - seek_target).abs() <= 2.5;
                                    if !stepped_back {
                                        report.error = Some(format!(
                                            "RAM DVR seek did not land accurately: before={:.2}, target={:.2}, after={:.2}",
                                            b, seek_target, a
                                        ));
                                    }
                                    stepped_back
                                }
                                _ => false,
                            };
                        }
                    }
                }
            }

            if report.error.is_none() && report.ram_dvr_ok {
                active_pipe = None;
                let live_pipe = match start_playback_source(
                    &handle,
                    validated.as_str(),
                    ua,
                    &http_headers_csv,
                    "smoke",
                    true,
                ) {
                    Ok(p) => p,
                    Err(err) => {
                        report.error = Some(format!("Return to live failed: {}", err));
                        None
                    }
                };
                if report.error.is_none() {
                    let live_wait = Instant::now();
                    let mut ignore_old_end = true;
                    while live_wait.elapsed() < Duration::from_secs(6) {
                        win_host::pump_messages();
                        while let Some(ev) = handle.wait_event(0.05) {
                            match ev.event_id {
                                MPV_EVENT_NONE => break,
                                MPV_EVENT_FILE_LOADED | MPV_EVENT_PLAYBACK_RESTART => {
                                    ignore_old_end = false;
                                    if handle.get_property_i64("height").unwrap_or(0) > 0 {
                                        report.return_live_ok = true;
                                    }
                                }
                                MPV_EVENT_END_FILE => {
                                    if ignore_old_end {
                                        ignore_old_end = false;
                                    }
                                }
                                _ => {}
                            }
                        }
                        if report.return_live_ok
                            && live_wait.elapsed() >= Duration::from_millis(1200)
                        {
                            break;
                        }
                    }
                }
                drop(live_pipe);
            }
        }

        let _ = handle.command(&["stop"]);
        drop(active_pipe);
    }

    win_host::destroy_child(child_hwnd);
    win_host::destroy_child(parent_hwnd);
    Ok(report)
}
