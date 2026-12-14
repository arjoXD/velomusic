//! Minimal, ABI-exact dynamic bindings to `libmpv` (Client API v2.x).
//!
//! Loaded at runtime via `libloading` so building the Rust crate never requires
//! `libclang`/`bindgen` or static `.lib` generation on Windows.

#![allow(non_camel_case_types, dead_code)]

use crate::error::{EngineError, Result};
use libloading::Library;
use std::ffi::{c_char, c_double, c_int, c_ulong, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[repr(C)]
pub struct mpv_handle {
    _private: [u8; 0],
}

pub type mpv_format = c_int;
pub const MPV_FORMAT_NONE: mpv_format = 0;
pub const MPV_FORMAT_STRING: mpv_format = 1;
pub const MPV_FORMAT_OSD_STRING: mpv_format = 2;
pub const MPV_FORMAT_FLAG: mpv_format = 3;
pub const MPV_FORMAT_INT64: mpv_format = 4;
pub const MPV_FORMAT_DOUBLE: mpv_format = 5;

pub type mpv_event_id = c_int;
pub const MPV_EVENT_NONE: mpv_event_id = 0;
pub const MPV_EVENT_SHUTDOWN: mpv_event_id = 1;
pub const MPV_EVENT_LOG_MESSAGE: mpv_event_id = 2;
pub const MPV_EVENT_START_FILE: mpv_event_id = 6;
pub const MPV_EVENT_END_FILE: mpv_event_id = 7;
pub const MPV_EVENT_FILE_LOADED: mpv_event_id = 8;
pub const MPV_EVENT_AUDIO_RECONFIG: mpv_event_id = 18;
pub const MPV_EVENT_SEEK: mpv_event_id = 20;
pub const MPV_EVENT_PLAYBACK_RESTART: mpv_event_id = 21;
pub const MPV_EVENT_PROPERTY_CHANGE: mpv_event_id = 22;
pub const MPV_EVENT_QUEUE_OVERFLOW: mpv_event_id = 24;

pub type mpv_end_file_reason = c_int;
pub const MPV_END_FILE_REASON_EOF: mpv_end_file_reason = 0;
pub const MPV_END_FILE_REASON_STOP: mpv_end_file_reason = 2;
pub const MPV_END_FILE_REASON_QUIT: mpv_end_file_reason = 3;
pub const MPV_END_FILE_REASON_ERROR: mpv_end_file_reason = 4;
pub const MPV_END_FILE_REASON_REDIRECT: mpv_end_file_reason = 5;

#[repr(C)]
pub struct mpv_event {
    pub event_id: mpv_event_id,
    pub error: c_int,
    pub reply_userdata: u64,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct mpv_event_property {
    pub name: *const c_char,
    pub format: mpv_format,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct mpv_event_start_file {
    pub playlist_entry_id: i64,
}

#[repr(C)]
pub struct mpv_event_end_file {
    pub reason: mpv_end_file_reason,
    pub error: c_int,
    pub playlist_entry_id: i64,
    pub playlist_insert_id: i64,
    pub playlist_insert_num_entries: c_int,
}

#[repr(C)]
pub struct mpv_event_log_message {
    pub prefix: *const c_char,
    pub level: *const c_char,
    pub text: *const c_char,
    pub log_level: c_int,
}

type FnClientApiVersion = unsafe extern "C" fn() -> c_ulong;
type FnErrorString = unsafe extern "C" fn(error: c_int) -> *const c_char;
type FnFree = unsafe extern "C" fn(data: *mut c_void);
type FnCreate = unsafe extern "C" fn() -> *mut mpv_handle;
type FnInitialize = unsafe extern "C" fn(ctx: *mut mpv_handle) -> c_int;
type FnTerminateDestroy = unsafe extern "C" fn(ctx: *mut mpv_handle);
type FnSetOptionString =
    unsafe extern "C" fn(ctx: *mut mpv_handle, name: *const c_char, data: *const c_char) -> c_int;
type FnCommand = unsafe extern "C" fn(ctx: *mut mpv_handle, args: *const *const c_char) -> c_int;
type FnSetProperty = unsafe extern "C" fn(
    ctx: *mut mpv_handle,
    name: *const c_char,
    format: mpv_format,
    data: *mut c_void,
) -> c_int;
type FnSetPropertyString =
    unsafe extern "C" fn(ctx: *mut mpv_handle, name: *const c_char, data: *const c_char) -> c_int;
type FnGetProperty = unsafe extern "C" fn(
    ctx: *mut mpv_handle,
    name: *const c_char,
    format: mpv_format,
    data: *mut c_void,
) -> c_int;
type FnGetPropertyString =
    unsafe extern "C" fn(ctx: *mut mpv_handle, name: *const c_char) -> *mut c_char;
type FnObserveProperty = unsafe extern "C" fn(
    mpv: *mut mpv_handle,
    reply_userdata: u64,
    name: *const c_char,
    format: mpv_format,
) -> c_int;
type FnWaitEvent =
    unsafe extern "C" fn(ctx: *mut mpv_handle, timeout: c_double) -> *mut mpv_event;
type FnWakeup = unsafe extern "C" fn(ctx: *mut mpv_handle);
type FnRequestLogMessages =
    unsafe extern "C" fn(ctx: *mut mpv_handle, min_level: *const c_char) -> c_int;

/// Dynamically loaded `libmpv` shared library and resolved symbol table.
pub struct MpvLib {
    _lib: Library,
    loaded_from: PathBuf,
    pub mpv_client_api_version: FnClientApiVersion,
    pub mpv_error_string: FnErrorString,
    pub mpv_free: FnFree,
    pub mpv_create: FnCreate,
    pub mpv_initialize: FnInitialize,
    pub mpv_terminate_destroy: FnTerminateDestroy,
    pub mpv_set_option_string: FnSetOptionString,
    pub mpv_command: FnCommand,
    pub mpv_set_property: FnSetProperty,
    pub mpv_set_property_string: FnSetPropertyString,
    pub mpv_get_property: FnGetProperty,
    pub mpv_get_property_string: FnGetPropertyString,
    pub mpv_observe_property: FnObserveProperty,
    pub mpv_wait_event: FnWaitEvent,
    pub mpv_wakeup: FnWakeup,
    pub mpv_request_log_messages: FnRequestLogMessages,
}

unsafe impl Send for MpvLib {}
unsafe impl Sync for MpvLib {}

impl MpvLib {
    pub fn load(explicit_path: Option<&Path>) -> Result<Arc<Self>> {
        let candidates = candidate_library_paths(explicit_path);
        let mut failures: Vec<String> = Vec::new();

        for path in &candidates {
            if path.components().count() > 1 && !path.exists() {
                continue;
            }
            match open_shared_library(path) {
                Ok(lib) => {
                    return Self::from_library(lib, path.clone());
                }
                Err(e) => {
                    failures.push(format!("{}: {e}", path.display()));
                }
            }
        }

        Err(EngineError::MpvLibraryLoad {
            tried: candidates,
            reason: if failures.is_empty() {
                "no candidate paths found".to_string()
            } else {
                failures.join("; ")
            },
        })
    }

    fn from_library(lib: Library, loaded_from: PathBuf) -> Result<Arc<Self>> {
        unsafe {
            let mpv_client_api_version = *lib
                .get::<FnClientApiVersion>(b"mpv_client_api_version\0")
                .map_err(|e| EngineError::MpvLibraryLoad {
                    tried: vec![loaded_from.clone()],
                    reason: e.to_string(),
                })?;
            let mpv_error_string = *lib.get::<FnErrorString>(b"mpv_error_string\0").map_err(|e| {
                EngineError::MpvLibraryLoad {
                    tried: vec![loaded_from.clone()],
                    reason: e.to_string(),
                }
            })?;
            let mpv_free = *lib.get::<FnFree>(b"mpv_free\0").map_err(|e| {
                EngineError::MpvLibraryLoad {
                    tried: vec![loaded_from.clone()],
                    reason: e.to_string(),
                }
            })?;
            let mpv_create = *lib.get::<FnCreate>(b"mpv_create\0").map_err(|e| {
                EngineError::MpvLibraryLoad {
                    tried: vec![loaded_from.clone()],
                    reason: e.to_string(),
                }
            })?;
            let mpv_initialize = *lib.get::<FnInitialize>(b"mpv_initialize\0").map_err(|e| {
                EngineError::MpvLibraryLoad {
                    tried: vec![loaded_from.clone()],
                    reason: e.to_string(),
                }
            })?;
            let mpv_terminate_destroy = *lib
                .get::<FnTerminateDestroy>(b"mpv_terminate_destroy\0")
                .map_err(|e| EngineError::MpvLibraryLoad {
                    tried: vec![loaded_from.clone()],
                    reason: e.to_string(),
                })?;
            let mpv_set_option_string = *lib
                .get::<FnSetOptionString>(b"mpv_set_option_string\0")
                .map_err(|e| EngineError::MpvLibraryLoad {
                    tried: vec![loaded_from.clone()],
                    reason: e.to_string(),
                })?;
            let mpv_command = *lib.get::<FnCommand>(b"mpv_command\0").map_err(|e| {
                EngineError::MpvLibraryLoad {
                    tried: vec![loaded_from.clone()],
                    reason: e.to_string(),
                }
            })?;
            let mpv_set_property = *lib
                .get::<FnSetProperty>(b"mpv_set_property\0")
                .map_err(|e| EngineError::MpvLibraryLoad {
                    tried: vec![loaded_from.clone()],
                    reason: e.to_string(),
                })?;
            let mpv_set_property_string = *lib
                .get::<FnSetPropertyString>(b"mpv_set_property_string\0")
                .map_err(|e| EngineError::MpvLibraryLoad {
                    tried: vec![loaded_from.clone()],
                    reason: e.to_string(),
                })?;
            let mpv_get_property = *lib
                .get::<FnGetProperty>(b"mpv_get_property\0")
                .map_err(|e| EngineError::MpvLibraryLoad {
                    tried: vec![loaded_from.clone()],
                    reason: e.to_string(),
                })?;
            let mpv_get_property_string = *lib
                .get::<FnGetPropertyString>(b"mpv_get_property_string\0")
                .map_err(|e| EngineError::MpvLibraryLoad {
                    tried: vec![loaded_from.clone()],
                    reason: e.to_string(),
                })?;
            let mpv_observe_property = *lib
                .get::<FnObserveProperty>(b"mpv_observe_property\0")
                .map_err(|e| EngineError::MpvLibraryLoad {
                    tried: vec![loaded_from.clone()],
                    reason: e.to_string(),
                })?;
            let mpv_wait_event = *lib.get::<FnWaitEvent>(b"mpv_wait_event\0").map_err(|e| {
                EngineError::MpvLibraryLoad {
                    tried: vec![loaded_from.clone()],
                    reason: e.to_string(),
                }
            })?;
            let mpv_wakeup = *lib.get::<FnWakeup>(b"mpv_wakeup\0").map_err(|e| {
                EngineError::MpvLibraryLoad {
                    tried: vec![loaded_from.clone()],
                    reason: e.to_string(),
                }
            })?;
            let mpv_request_log_messages = *lib
                .get::<FnRequestLogMessages>(b"mpv_request_log_messages\0")
                .map_err(|e| EngineError::MpvLibraryLoad {
                    tried: vec![loaded_from.clone()],
                    reason: e.to_string(),
                })?;

            Ok(Arc::new(Self {
                _lib: lib,
                loaded_from,
                mpv_client_api_version,
                mpv_error_string,
                mpv_free,
                mpv_create,
                mpv_initialize,
                mpv_terminate_destroy,
                mpv_set_option_string,
                mpv_command,
                mpv_set_property,
                mpv_set_property_string,
                mpv_get_property,
                mpv_get_property_string,
                mpv_observe_property,
                mpv_wait_event,
                mpv_wakeup,
                mpv_request_log_messages,
            }))
        }
    }

    pub fn loaded_from(&self) -> &Path {
        &self.loaded_from
    }

    pub fn api_version(&self) -> (u16, u16) {
        let v = unsafe { (self.mpv_client_api_version)() };
        (((v >> 16) & 0xFFFF) as u16, (v & 0xFFFF) as u16)
    }

    pub fn error_string(&self, code: c_int) -> String {
        unsafe {
            let ptr = (self.mpv_error_string)(code);
            if ptr.is_null() {
                format!("unknown mpv error ({code})")
            } else {
                CStr::from_ptr(ptr).to_string_lossy().into_owned()
            }
        }
    }

    pub fn check(&self, code: c_int) -> Result<()> {
        if code >= 0 {
            Ok(())
        } else {
            Err(EngineError::Mpv {
                code,
                message: self.error_string(code),
            })
        }
    }
}

pub fn cstr(s: &str) -> Result<CString> {
    CString::new(s)
        .map_err(|_| EngineError::InvalidArgument(format!("string contains interior NUL: {s}")))
}

fn open_shared_library(path: &Path) -> std::result::Result<Library, libloading::Error> {
    #[cfg(target_os = "windows")]
    {
        if path.components().count() > 1 {
            use libloading::os::windows::{Library as WinLib, LOAD_WITH_ALTERED_SEARCH_PATH};
            let win_lib = unsafe { WinLib::load_with_flags(path, LOAD_WITH_ALTERED_SEARCH_PATH) }?;
            return Ok(win_lib.into());
        }
    }
    unsafe { Library::new(path) }
}

fn candidate_library_paths(explicit_path: Option<&Path>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(p) = explicit_path {
        paths.push(p.to_path_buf());
    }
    if let Ok(env_path) = std::env::var("MPV_LIB_PATH") {
        if !env_path.trim().is_empty() {
            paths.push(PathBuf::from(env_path));
        }
    }

    #[cfg(target_os = "windows")]
    let names = ["libmpv-2.dll", "mpv-2.dll", "mpv-1.dll"];
    #[cfg(target_os = "macos")]
    let names = ["libmpv.2.dylib", "libmpv.dylib"];
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let names = ["libmpv.so.2", "libmpv.so"];

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for name in &names {
                paths.push(dir.join(name));
            }
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        for name in &names {
            paths.push(cwd.join(name));
            paths.push(cwd.join("vendor").join("libmpv").join(name));
        }
    }

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for name in &names {
        paths.push(manifest_dir.join("vendor").join("libmpv").join(name));
    }

    for name in &names {
        paths.push(PathBuf::from(name));
    }

    paths
}
