//! Standalone native video window. All libmpv access stays on one thread.
//! The interface uses seconds throughout. Poll finished() even while paused
//! so that the native event queue is drained on window close.
use libloading::Library;
use std::ffi::{CStr, CString, c_char, c_int, c_ulong, c_void};
use std::ptr::{self, NonNull};
use std::sync::OnceLock;

type Handle = *mut c_void;
const DOUBLE: c_int = 5;
const LOAD: u64 = 1;
const POSITION: u64 = 2;
const DURATION: u64 = 3;

// ABI from libmpv's include/mpv/client.h, API major 2.
#[repr(C)]
struct Event {
    id: c_int,
    error: c_int,
    userdata: u64,
    data: *const c_void,
}

#[repr(C)]
struct Property {
    name: *const c_char,
    format: c_int,
    data: *const c_void,
}

struct Api {
    create: unsafe extern "C" fn() -> Handle,
    initialize: unsafe extern "C" fn(Handle) -> c_int,
    option: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    observe: unsafe extern "C" fn(Handle, u64, *const c_char, c_int) -> c_int,
    command: unsafe extern "C" fn(Handle, u64, *const *const c_char) -> c_int,
    wait: unsafe extern "C" fn(Handle, f64) -> *const Event,
    destroy: unsafe extern "C" fn(Handle),
    _lib: Library,
}

impl Api {
    fn load() -> Result<Self, String> {
        #[cfg(windows)]
        let path = std::env::current_exe()
            .map_err(|_| "Cannot locate the player installation.")?
            .with_file_name("libmpv-2.dll");
        #[cfg(target_os = "macos")]
        let path = "libmpv.2.dylib";
        #[cfg(all(not(windows), not(target_os = "macos")))]
        let path = "libmpv.so.2";

        // SAFETY: use the bundled Windows DLL by absolute path, otherwise
        // the system soname. Check ABI major before resolving the player API.
        // Keep the library alive for the process lifetime, including teardown.
        unsafe {
            let lib = Library::new(path).map_err(|_| "Install libmpv 2 or restore the bundled libmpv-2.dll.")?;
            let missing = |_| "The installed libmpv is incompatible.";
            let version = lib.get::<unsafe extern "C" fn() -> c_ulong>(c"mpv_client_api_version").map_err(missing)?;
            if version() >> 16 != 2 {
                return Err("This player requires libmpv API 2.".into());
            }
            Ok(Self {
                create: *lib.get(c"mpv_create").map_err(missing)?,
                initialize: *lib.get(c"mpv_initialize").map_err(missing)?,
                option: *lib.get(c"mpv_set_option_string").map_err(missing)?,
                observe: *lib.get(c"mpv_observe_property").map_err(missing)?,
                command: *lib.get(c"mpv_command_async").map_err(missing)?,
                wait: *lib.get(c"mpv_wait_event").map_err(missing)?,
                destroy: *lib.get(c"mpv_terminate_destroy").map_err(missing)?,
                _lib: lib,
            })
        }
    }
}

#[derive(Default)]
struct Playback {
    position: Option<f64>,
    duration: Option<f64>,
    ended: bool,
    failed: bool,
}

fn stream_url(input: &str) -> Result<CString, String> {
    let invalid = "Expected a valid HTTP or HTTPS stream.";
    let url = url::Url::parse(input).map_err(|_| invalid)?;
    if !matches!(url.scheme(), "https" | "http") || !url.has_host() || input.contains(char::is_control) {
        return Err(invalid.into());
    }
    CString::new(url.as_str()).map_err(|_| invalid.into())
}

pub struct Player {
    api: &'static Api,
    handle: NonNull<c_void>,
    playback: Playback,
}

impl Player {
    pub fn open(url: &str) -> Result<Self, String> {
        let url = stream_url(url)?;
        static API: OnceLock<Result<Api, String>> = OnceLock::new();
        let api = API.get_or_init(Api::load).as_ref().map_err(Clone::clone)?;
        // SAFETY: fresh handle, owned exclusively by Player from this point.
        let handle = NonNull::new(unsafe { (api.create)() }).ok_or("Could not create the player.")?;
        let mut player = Self { api, handle, playback: Playback::default() };
        let raw = handle.as_ptr();
        for (key, value) in [
            (c"input-default-bindings", c"yes"),
            (c"input-vo-keyboard", c"yes"),
            (c"osc", c"yes"),
            (c"hwdec", c"auto-safe"),
            (c"tls-verify", c"yes"),
            (c"ytdl", c"no"),
            (c"title", c"Couchmates"),
        ] {
            // SAFETY: static strings and a live uninitialized handle.
            if unsafe { (api.option)(raw, key.as_ptr(), value.as_ptr()) } < 0 {
                return Err(format!("Unsupported mpv option: {}", key.to_string_lossy()));
            }
        }
        // SAFETY: initialize once before observing properties or sending commands.
        if unsafe { (api.initialize)(raw) } < 0 {
            return Err("Could not initialize video playback.".into());
        }
        for (tag, name) in [(POSITION, c"time-pos"), (DURATION, c"duration")] {
            // SAFETY: the property names are static and the requested format is MPV_FORMAT_DOUBLE.
            if unsafe { (api.observe)(raw, tag, name.as_ptr(), DOUBLE) } < 0 {
                return Err("Could not monitor video playback.".into());
            }
        }
        if !player.send(LOAD, &[c"loadfile", &url, c"replace"]) {
            return Err("Could not open this stream.".into());
        }
        Ok(player)
    }

    fn send(&mut self, tag: u64, args: &[&CStr]) -> bool {
        let mut argv: Vec<_> = args.iter().map(|s| s.as_ptr()).collect();
        argv.push(ptr::null());
        // SAFETY: mpv copies this null-terminated array before returning.
        unsafe { (self.api.command)(self.handle.as_ptr(), tag, argv.as_ptr()) >= 0 }
    }

    pub fn toggle_pause(&mut self) {
        self.send(0, &[c"cycle", c"pause"]);
    }

    pub fn seek_relative(&mut self, seconds: i32) {
        let offset = CString::new(seconds.to_string()).expect("decimal integer");
        self.send(0, &[c"seek", &offset, c"relative+exact"]);
    }

    pub fn seek_to(&mut self, seconds: f64) {
        if seconds.is_finite() && seconds >= 0. {
            let offset = CString::new(seconds.to_string()).expect("decimal seconds");
            self.send(0, &[c"seek", &offset, c"absolute+exact"]);
        }
    }

    pub fn position(&mut self) -> Option<f64> {
        self.poll();
        self.playback.position
    }

    pub fn duration(&mut self) -> Option<f64> {
        self.poll();
        self.playback.duration
    }

    pub fn finished(&mut self) -> bool {
        self.poll();
        self.playback.ended
    }

    pub fn failed(&self) -> bool {
        self.playback.failed
    }

    fn poll(&mut self) {
        while !self.playback.ended {
            // SAFETY: the native event and its payload stay valid until the next
            // wait call. Only access a payload after checking its discriminator.
            unsafe {
                let event = &*(self.api.wait)(self.handle.as_ptr(), 0.0);
                match event.id {
                    0 => break,
                    1 => self.playback.ended = true, // shutdown
                    5 if event.userdata == LOAD && event.error < 0 => {
                        self.playback.failed = true;
                        self.playback.ended = true;
                    }
                    7 if !event.data.is_null() => {
                        // mpv_event_end_file starts with mpv_end_file_reason.
                        let reason = *event.data.cast::<c_int>();
                        self.playback.ended = reason != 5; // redirected playlist continues
                        self.playback.failed = reason == 4;
                    }
                    22 if !event.data.is_null() => {
                        let property = &*event.data.cast::<Property>();
                        if property.format == DOUBLE && !property.data.is_null() {
                            let value = *property.data.cast::<f64>();
                            match event.userdata {
                                POSITION if value.is_finite() => self.playback.position = Some(value.max(0.0)),
                                DURATION if value.is_finite() && value > 0.0 => self.playback.duration = Some(value),
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: sole owner, no callbacks, valid even on initialization failure.
        unsafe { (self.api.destroy)(self.handle.as_ptr()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_local_paths_and_control_characters_before_loading_mpv() {
        for url in ["file:///secret", "edl://part", "-", "https://host/\0file", "http://host/a\nb"] {
            assert!(Player::open(url).is_err());
        }
    }

    #[test]
    fn preserves_signed_stream_parameters() {
        let url = "https://example.org/movie?key=a%2Fb&sig=A+B=";
        assert_eq!(stream_url(url).unwrap().as_bytes(), url.as_bytes());
    }
}
