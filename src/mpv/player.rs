use crate::error::{EngineError, Result};
use crate::mpv::ffi::{
    cstr, mpv_end_file_reason, mpv_event, mpv_event_end_file, mpv_event_log_message,
    mpv_event_property, mpv_event_start_file, mpv_handle, MpvLib, MPV_END_FILE_REASON_EOF,
    MPV_END_FILE_REASON_ERROR, MPV_END_FILE_REASON_QUIT, MPV_END_FILE_REASON_STOP,
    MPV_EVENT_AUDIO_RECONFIG, MPV_EVENT_END_FILE, MPV_EVENT_FILE_LOADED,
    MPV_EVENT_LOG_MESSAGE, MPV_EVENT_NONE, MPV_EVENT_PLAYBACK_RESTART,
    MPV_EVENT_PROPERTY_CHANGE, MPV_EVENT_QUEUE_OVERFLOW, MPV_EVENT_SEEK, MPV_EVENT_SHUTDOWN,
    MPV_EVENT_START_FILE, MPV_FORMAT_DOUBLE, MPV_FORMAT_FLAG, MPV_FORMAT_INT64,
    MPV_FORMAT_STRING,
};
use crate::types::ReplayGainMode;
use crossbeam_channel::Sender;
use parking_lot::Mutex;
use std::ffi::{c_double, c_int, CStr, CString};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

#[derive(Debug, Clone)]
pub struct MpvPlayerConfig {
    pub mpv_lib_path: Option<PathBuf>,
    pub client_name: String,
    pub audio_output: Option<String>,
    pub initial_volume: f64,
    pub replaygain: ReplayGainMode,
    pub gapless: bool,
}

impl Default for MpvPlayerConfig {
    fn default() -> Self {
        Self {
            mpv_lib_path: None,
            client_name: "VeloMusic".to_string(),
            audio_output: None,
            initial_volume: 100.0,
            replaygain: ReplayGainMode::Track,
            gapless: true,
        }
    }
}

#[derive(Debug, Clone)]
pub enum MpvEndReason {
    Eof,
    Stop,
    Quit,
    Error(i32, String),
    Other(i32),
}

#[derive(Debug, Clone)]
pub enum MpvEvent {
    StartFile {
        playlist_entry_id: i64,
        path: Option<String>,
    },
    FileLoaded,
    EndFile {
        reason: MpvEndReason,
        playlist_entry_id: i64,
    },
    PlaybackRestart,
    Seek,
    AudioReconfig,
    PausedChanged(bool),
    BufferingChanged(bool),
    IdleActiveChanged(bool),
    TimePosChanged(f64),
    DurationChanged(f64),
    VolumeChanged(f64),
    MuteChanged(bool),
    SampleRateChanged(Option<u32>),
    ChannelsChanged(Option<u8>),
    AudioCodecChanged(Option<String>),
    LogMessage {
        level: String,
        prefix: String,
        text: String,
    },
    Shutdown,
}

struct HandlePtr(*mut mpv_handle);
unsafe impl Send for HandlePtr {}
unsafe impl Sync for HandlePtr {}

/// Safe wrapper around an embedded in-process `libmpv` instance and its event thread.
pub struct MpvPlayer {
    lib: Arc<MpvLib>,
    handle: HandlePtr,
    shutdown: Arc<AtomicBool>,
    destroyed: AtomicBool,
    event_thread: Mutex<Option<JoinHandle<()>>>,
}

unsafe impl Send for MpvPlayer {}
unsafe impl Sync for MpvPlayer {}

impl MpvPlayer {
    pub fn new(config: &MpvPlayerConfig, events_tx: Sender<MpvEvent>) -> Result<Self> {
        let lib = MpvLib::load(config.mpv_lib_path.as_deref())?;

        let raw_handle = unsafe { (lib.mpv_create)() };
        if raw_handle.is_null() {
            return Err(EngineError::MpvInitFailed);
        }

        let setup_res = Self::configure_and_init(&lib, raw_handle, config);
        if let Err(err) = setup_res {
            unsafe { (lib.mpv_terminate_destroy)(raw_handle) };
            return Err(err);
        }

        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_lib = Arc::clone(&lib);
        let thread_handle = HandlePtr(raw_handle);
        let thread_shutdown = Arc::clone(&shutdown);

        let event_thread = thread::Builder::new()
            .name("mpv-events".to_string())
            .spawn(move || {
                run_event_loop(&thread_lib, thread_handle, &thread_shutdown, &events_tx);
            })
            .map_err(EngineError::Io)?;

        Ok(Self {
            lib,
            handle: HandlePtr(raw_handle),
            shutdown,
            destroyed: AtomicBool::new(false),
            event_thread: Mutex::new(Some(event_thread)),
        })
    }

    fn configure_and_init(
        lib: &MpvLib,
        handle: *mut mpv_handle,
        config: &MpvPlayerConfig,
    ) -> Result<()> {
        let set_opt = |name: &str, val: &str| -> Result<()> {
            let k = cstr(name)?;
            let v = cstr(val)?;
            let rc = unsafe { (lib.mpv_set_option_string)(handle, k.as_ptr(), v.as_ptr()) };
            lib.check(rc)
        };

        set_opt("config", "no")?;
        set_opt("terminal", "no")?;
        set_opt("vid", "no")?;
        set_opt("vo", "null")?;
        set_opt("audio-display", "no")?;
        set_opt("idle", "yes")?;
        set_opt("keep-open", "no")?;
        set_opt("input-default-bindings", "no")?;
        set_opt("input-vo-keyboard", "no")?;
        set_opt("osc", "no")?;
        set_opt("osd-level", "0")?;
        set_opt("ytdl", "no")?;
        set_opt("sub-auto", "no")?;
        set_opt("load-scripts", "no")?;
        set_opt("hwdec", "no")?;
        set_opt("cache", "yes")?;
        set_opt("demuxer-max-bytes", "16MiB")?;
        set_opt("demuxer-max-back-bytes", "4MiB")?;
        set_opt("demuxer-readahead-secs", "30")?;
        set_opt("audio-buffer", "0.25")?;
        set_opt("network-timeout", "15")?;
        set_opt("tls-verify", "yes")?;
        set_opt(
            "gapless-audio",
            if config.gapless { "yes" } else { "no" },
        )?;
        set_opt(
            "prefetch-playlist",
            if config.gapless { "yes" } else { "no" },
        )?;
        set_opt("volume-max", "150")?;
        set_opt(
            "volume",
            &format!("{:.2}", config.initial_volume.clamp(0.0, 150.0)),
        )?;
        set_opt("replaygain", config.replaygain.as_mpv_arg())?;
        set_opt("audio-client-name", &config.client_name)?;

        if let Some(ao) = &config.audio_output {
            set_opt("ao", ao)?;
        }

        let init_rc = unsafe { (lib.mpv_initialize)(handle) };
        lib.check(init_rc)?;

        let observe = |name: &str, fmt: c_int| -> Result<()> {
            let k = cstr(name)?;
            let rc = unsafe { (lib.mpv_observe_property)(handle, 0, k.as_ptr(), fmt) };
            lib.check(rc)
        };

        observe("pause", MPV_FORMAT_FLAG)?;
        observe("paused-for-cache", MPV_FORMAT_FLAG)?;
        observe("idle-active", MPV_FORMAT_FLAG)?;
        observe("time-pos", MPV_FORMAT_DOUBLE)?;
        observe("duration", MPV_FORMAT_DOUBLE)?;
        observe("volume", MPV_FORMAT_DOUBLE)?;
        observe("mute", MPV_FORMAT_FLAG)?;
        observe("audio-params/samplerate", MPV_FORMAT_INT64)?;
        observe("audio-params/channel-count", MPV_FORMAT_INT64)?;
        observe("audio-codec-name", MPV_FORMAT_STRING)?;

        let warn_lvl = cstr("warn")?;
        let _ = unsafe { (lib.mpv_request_log_messages)(handle, warn_lvl.as_ptr()) };

        Ok(())
    }

    pub fn api_version(&self) -> (u16, u16) {
        self.lib.api_version()
    }

    pub fn loaded_library_path(&self) -> &Path {
        self.lib.loaded_from()
    }

    pub fn load_file(&self, path: &Path) -> Result<()> {
        let path_str = path.to_str().ok_or_else(|| {
            EngineError::InvalidArgument(format!("non-UTF8 path: {}", path.display()))
        })?;
        self.load_target(path_str)
    }

    pub fn load_target(&self, target: &str) -> Result<()> {
        self.command(&["loadfile", target, "replace"])
    }

    pub fn set_next_file(&self, path: &Path) -> Result<()> {
        let path_str = path.to_str().ok_or_else(|| {
            EngineError::InvalidArgument(format!("non-UTF8 path: {}", path.display()))
        })?;
        self.set_next_target(path_str)
    }

    pub fn set_next_target(&self, target: &str) -> Result<()> {
        self.command(&["playlist-clear"])?;
        self.command(&["loadfile", target, "append"])
    }

    pub fn clear_next_file(&self) -> Result<()> {
        self.command(&["playlist-clear"])
    }

    pub fn set_http_headers(&self, headers: &[(String, String)]) -> Result<()> {
        for (key, val) in headers {
            if key.eq_ignore_ascii_case("user-agent") {
                let k = cstr("user-agent")?;
                let v = cstr(val)?;
                let _ = unsafe {
                    (self.lib.mpv_set_property_string)(self.handle.0, k.as_ptr(), v.as_ptr())
                };
            }
        }
        // Only forward auth/origin headers without commas, because mpv's string-list
        // `http-header-fields` splits on `,` (which breaks `Accept` / `Accept-Language`).
        let extra: Vec<String> = headers
            .iter()
            .filter(|(k, v)| {
                let keep_key = k.eq_ignore_ascii_case("referer")
                    || k.eq_ignore_ascii_case("origin")
                    || k.eq_ignore_ascii_case("cookie")
                    || k.eq_ignore_ascii_case("authorization");
                keep_key && !v.contains(',')
            })
            .map(|(k, v)| format!("{k}: {v}"))
            .collect();
        let joined = extra.join(",");
        let k = cstr("http-header-fields")?;
        let v = cstr(&joined)?;
        let _ =
            unsafe { (self.lib.mpv_set_property_string)(self.handle.0, k.as_ptr(), v.as_ptr()) };
        Ok(())
    }

    pub fn stop(&self) -> Result<()> {
        self.command(&["stop"])
    }

    pub fn set_pause(&self, paused: bool) -> Result<()> {
        let mut flag: c_int = if paused { 1 } else { 0 };
        let k = cstr("pause")?;
        let rc = unsafe {
            (self.lib.mpv_set_property)(
                self.handle.0,
                k.as_ptr(),
                MPV_FORMAT_FLAG,
                (&mut flag as *mut c_int).cast(),
            )
        };
        self.lib.check(rc)
    }

    pub fn seek_absolute(&self, secs: f64) -> Result<()> {
        let target = format!("{:.3}", secs.max(0.0));
        self.command(&["seek", &target, "absolute"])
    }

    pub fn seek_relative(&self, delta_secs: f64) -> Result<()> {
        let delta = format!("{delta_secs:.3}");
        self.command(&["seek", &delta, "relative"])
    }

    pub fn set_volume(&self, volume: f64) -> Result<()> {
        let mut v: c_double = volume.clamp(0.0, 150.0);
        let k = cstr("volume")?;
        let rc = unsafe {
            (self.lib.mpv_set_property)(
                self.handle.0,
                k.as_ptr(),
                MPV_FORMAT_DOUBLE,
                (&mut v as *mut c_double).cast(),
            )
        };
        self.lib.check(rc)
    }

    pub fn set_mute(&self, muted: bool) -> Result<()> {
        let mut flag: c_int = if muted { 1 } else { 0 };
        let k = cstr("mute")?;
        let rc = unsafe {
            (self.lib.mpv_set_property)(
                self.handle.0,
                k.as_ptr(),
                MPV_FORMAT_FLAG,
                (&mut flag as *mut c_int).cast(),
            )
        };
        self.lib.check(rc)
    }

    pub fn set_replaygain(&self, mode: ReplayGainMode) -> Result<()> {
        let k = cstr("replaygain")?;
        let v = cstr(mode.as_mpv_arg())?;
        let rc =
            unsafe { (self.lib.mpv_set_property_string)(self.handle.0, k.as_ptr(), v.as_ptr()) };
        self.lib.check(rc)
    }

    pub fn set_audio_filters(&self, filter_spec: &str) -> Result<()> {
        let k = cstr("af")?;
        let v = cstr(filter_spec)?;
        let rc =
            unsafe { (self.lib.mpv_set_property_string)(self.handle.0, k.as_ptr(), v.as_ptr()) };
        self.lib.check(rc)
    }

    pub fn get_time_pos(&self) -> Option<f64> {
        self.get_double("time-pos")
    }

    pub fn get_duration(&self) -> Option<f64> {
        self.get_double("duration")
    }

    fn get_double(&self, name: &str) -> Option<f64> {
        let k = cstr(name).ok()?;
        let mut val: c_double = 0.0;
        let rc = unsafe {
            (self.lib.mpv_get_property)(
                self.handle.0,
                k.as_ptr(),
                MPV_FORMAT_DOUBLE,
                (&mut val as *mut c_double).cast(),
            )
        };
        if rc >= 0 {
            Some(val)
        } else {
            None
        }
    }

    pub fn get_string(&self, name: &str) -> Option<String> {
        read_string_prop(&self.lib, self.handle.0, name)
    }

    pub fn command(&self, args: &[&str]) -> Result<()> {
        let c_args: Vec<CString> = args.iter().map(|s| cstr(s)).collect::<Result<Vec<_>>>()?;
        let mut ptrs: Vec<*const std::ffi::c_char> = c_args.iter().map(|s| s.as_ptr()).collect();
        ptrs.push(ptr::null());
        let rc = unsafe { (self.lib.mpv_command)(self.handle.0, ptrs.as_ptr()) };
        self.lib.check(rc)
    }

    pub fn shutdown(&self) {
        if self.shutdown.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = self.command(&["quit"]);
        unsafe { (self.lib.mpv_wakeup)(self.handle.0) };
        if let Some(handle) = self.event_thread.lock().take() {
            let _ = handle.join();
        }
    }
}

impl Drop for MpvPlayer {
    fn drop(&mut self) {
        self.shutdown();
        if !self.destroyed.swap(true, Ordering::AcqRel) {
            unsafe { (self.lib.mpv_terminate_destroy)(self.handle.0) };
        }
    }
}

fn run_event_loop(
    lib: &MpvLib,
    handle: HandlePtr,
    shutdown: &AtomicBool,
    tx: &Sender<MpvEvent>,
) {
    while !shutdown.load(Ordering::Acquire) {
        let ev_ptr: *mut mpv_event = unsafe { (lib.mpv_wait_event)(handle.0, -1.0) };
        if ev_ptr.is_null() {
            continue;
        }
        let ev = unsafe { &*ev_ptr };
        match ev.event_id {
            MPV_EVENT_NONE => continue,
            MPV_EVENT_SHUTDOWN => {
                let _ = tx.send(MpvEvent::Shutdown);
                break;
            }
            MPV_EVENT_START_FILE => {
                let entry_id = if !ev.data.is_null() {
                    unsafe { (*(ev.data as *const mpv_event_start_file)).playlist_entry_id }
                } else {
                    0
                };
                let path = read_string_prop(lib, handle.0, "path");
                let _ = tx.send(MpvEvent::StartFile {
                    playlist_entry_id: entry_id,
                    path,
                });
            }
            MPV_EVENT_FILE_LOADED => {
                let _ = tx.send(MpvEvent::FileLoaded);
            }
            MPV_EVENT_END_FILE => {
                if !ev.data.is_null() {
                    let end = unsafe { &*(ev.data as *const mpv_event_end_file) };
                    let reason = parse_end_reason(lib, end.reason, end.error);
                    let _ = tx.send(MpvEvent::EndFile {
                        reason,
                        playlist_entry_id: end.playlist_entry_id,
                    });
                }
            }
            MPV_EVENT_PLAYBACK_RESTART => {
                let _ = tx.send(MpvEvent::PlaybackRestart);
            }
            MPV_EVENT_SEEK => {
                let _ = tx.send(MpvEvent::Seek);
            }
            MPV_EVENT_AUDIO_RECONFIG => {
                let _ = tx.send(MpvEvent::AudioReconfig);
            }
            MPV_EVENT_PROPERTY_CHANGE => {
                if !ev.data.is_null() {
                    let prop = unsafe { &*(ev.data as *const mpv_event_property) };
                    if let Some(mapped) = map_property_change(prop) {
                        let _ = tx.send(mapped);
                    }
                }
            }
            MPV_EVENT_LOG_MESSAGE => {
                if !ev.data.is_null() {
                    let msg = unsafe { &*(ev.data as *const mpv_event_log_message) };
                    let level = unsafe_cstr_lossy(msg.level);
                    let prefix = unsafe_cstr_lossy(msg.prefix);
                    let text = unsafe_cstr_lossy(msg.text).trim_end().to_string();
                    let _ = tx.send(MpvEvent::LogMessage {
                        level,
                        prefix,
                        text,
                    });
                }
            }
            MPV_EVENT_QUEUE_OVERFLOW => {
                let _ = tx.send(MpvEvent::LogMessage {
                    level: "warn".to_string(),
                    prefix: "mpv-events".to_string(),
                    text: "mpv event ringbuffer overflowed".to_string(),
                });
            }
            _ => {}
        }
    }
}

fn parse_end_reason(lib: &MpvLib, reason: mpv_end_file_reason, error: c_int) -> MpvEndReason {
    match reason {
        MPV_END_FILE_REASON_EOF => MpvEndReason::Eof,
        MPV_END_FILE_REASON_STOP => MpvEndReason::Stop,
        MPV_END_FILE_REASON_QUIT => MpvEndReason::Quit,
        MPV_END_FILE_REASON_ERROR => MpvEndReason::Error(error, lib.error_string(error)),
        other => MpvEndReason::Other(other),
    }
}

fn map_property_change(prop: &mpv_event_property) -> Option<MpvEvent> {
    if prop.name.is_null() {
        return None;
    }
    let name = unsafe { CStr::from_ptr(prop.name) }.to_str().ok()?;

    match (name, prop.format) {
        ("pause", MPV_FORMAT_FLAG) if !prop.data.is_null() => {
            let v = unsafe { *(prop.data as *const c_int) } != 0;
            Some(MpvEvent::PausedChanged(v))
        }
        ("paused-for-cache", MPV_FORMAT_FLAG) if !prop.data.is_null() => {
            let v = unsafe { *(prop.data as *const c_int) } != 0;
            Some(MpvEvent::BufferingChanged(v))
        }
        ("idle-active", MPV_FORMAT_FLAG) if !prop.data.is_null() => {
            let v = unsafe { *(prop.data as *const c_int) } != 0;
            Some(MpvEvent::IdleActiveChanged(v))
        }
        ("time-pos", MPV_FORMAT_DOUBLE) if !prop.data.is_null() => {
            let v = unsafe { *(prop.data as *const c_double) };
            Some(MpvEvent::TimePosChanged(v))
        }
        ("duration", MPV_FORMAT_DOUBLE) if !prop.data.is_null() => {
            let v = unsafe { *(prop.data as *const c_double) };
            Some(MpvEvent::DurationChanged(v))
        }
        ("volume", MPV_FORMAT_DOUBLE) if !prop.data.is_null() => {
            let v = unsafe { *(prop.data as *const c_double) };
            Some(MpvEvent::VolumeChanged(v))
        }
        ("mute", MPV_FORMAT_FLAG) if !prop.data.is_null() => {
            let v = unsafe { *(prop.data as *const c_int) } != 0;
            Some(MpvEvent::MuteChanged(v))
        }
        ("audio-params/samplerate", MPV_FORMAT_INT64) if !prop.data.is_null() => {
            let v = unsafe { *(prop.data as *const i64) };
            Some(MpvEvent::SampleRateChanged(u32::try_from(v).ok()))
        }
        ("audio-params/samplerate", _) => Some(MpvEvent::SampleRateChanged(None)),
        ("audio-params/channel-count", MPV_FORMAT_INT64) if !prop.data.is_null() => {
            let v = unsafe { *(prop.data as *const i64) };
            Some(MpvEvent::ChannelsChanged(u8::try_from(v).ok()))
        }
        ("audio-params/channel-count", _) => Some(MpvEvent::ChannelsChanged(None)),
        ("audio-codec-name", MPV_FORMAT_STRING) if !prop.data.is_null() => {
            let s_ptr = unsafe { *(prop.data as *const *const std::ffi::c_char) };
            if s_ptr.is_null() {
                Some(MpvEvent::AudioCodecChanged(None))
            } else {
                let s = unsafe { CStr::from_ptr(s_ptr) }.to_string_lossy().into_owned();
                Some(MpvEvent::AudioCodecChanged(Some(s)))
            }
        }
        ("audio-codec-name", _) => Some(MpvEvent::AudioCodecChanged(None)),
        _ => None,
    }
}

fn read_string_prop(lib: &MpvLib, handle: *mut mpv_handle, name: &str) -> Option<String> {
    let k = cstr(name).ok()?;
    let ptr = unsafe { (lib.mpv_get_property_string)(handle, k.as_ptr()) };
    if ptr.is_null() {
        return None;
    }
    let s = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
    unsafe { (lib.mpv_free)(ptr.cast()) };
    Some(s)
}

fn unsafe_cstr_lossy(ptr: *const std::ffi::c_char) -> String {
    if ptr.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned()
    }
}
