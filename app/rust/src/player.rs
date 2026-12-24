//! Embedded libmpv OpenGL and software renderers. All libmpv access stays on one thread.
//! The interface uses seconds throughout. Poll finished() even while paused
//! so that the native event queue is drained on window close.
mod graphics;
use crate::{
    catalog::{Stream, StreamHeaders},
    tracks::{Known, Text, Wishes},
};
pub use graphics::{install_graphics, shutdown_graphics};
use libloading::Library;
use std::ffi::{CStr, CString, c_char, c_int, c_ulong, c_void};
use std::ptr::{self, NonNull};
use std::sync::OnceLock;

type Handle = *mut c_void;
const DOUBLE: c_int = 5;
const LOAD: u64 = 1;
const POSITION: u64 = 2;
const DURATION: u64 = 3;
const PAUSE: u64 = 4;
const MUTE: u64 = 5;
const VOLUME: u64 = 6;
const SPEED: u64 = 7;
const AUDIO_DELAY: u64 = 8;
const SUB_DELAY: u64 = 9;
const SUB_SCALE: u64 = 10;
const TRACKS: u64 = 11;
const CHAPTERS: u64 = 12;
const BUFFERED: u64 = 13;
const SUB_ADD: u64 = 14;
const ZOOM: u64 = 15;
const FILL: u64 = 16;
const PITCH: u64 = 17;
const SUB_POSITION: u64 = 18;
const SUB_SPEED: u64 = 19;
const WIDTH: u64 = 20;
const HEIGHT: u64 = 21;
const FPS: u64 = 22;
const DROPPED: u64 = 23;
const AVSYNC: u64 = 24;
const NORMALIZE: u64 = 26;
const VERSION: u64 = 25;
const HWDEC: u64 = 27;
const VIDEO_CODEC: u64 = 28;
const AUDIO_CODEC: u64 = 29;
const COLORSPACE: u64 = 30;
const AUDIO_DEVICE: u64 = 31;
const AUDIO_DEVICES: u64 = 32;
const INTERPOLATION: u64 = 33;
const STRING: c_int = 1;
const FLAG: c_int = 3;
const NODE: c_int = 6;

#[repr(C)]
struct Param {
    kind: c_int,
    data: *mut c_void,
}
impl Param {
    fn end() -> Self {
        Self { kind: 0, data: ptr::null_mut() }
    }
    fn text(kind: c_int, text: &'static CStr) -> Self {
        Self { kind, data: text.as_ptr().cast_mut().cast() }
    }
}

#[repr(C)]
union Value {
    text: *const c_char,
    list: *const List,
    number: i64,
    flag: c_int,
    double: f64,
}
#[repr(C)]
struct Node {
    value: Value,
    format: c_int,
}
#[repr(C)]
struct List {
    len: c_int,
    values: *const Node,
    keys: *const *const c_char,
}

/// Copy only the fields our menus need before mpv releases its event.
///
/// # Safety
/// The supplied node must come from an active libmpv event. The backing lists
/// and key/value pointers remain owned by mpv until the next wait_event.
unsafe fn entries(root: &Node) -> Vec<Entry> {
    let mut entries = Vec::new();
    // SAFETY: check every union discriminator before dereferencing. The API
    // guarantees len valid entries for each array or map, with C string keys.
    unsafe {
        if root.format != 7 {
            return entries;
        }
        let rows = &*root.value.list;
        for i in 0..rows.len {
            let row = &*rows.values.add(i as usize);
            if row.format != 8 {
                continue;
            }
            let map = &*row.value.list;
            let mut e = Entry::default();
            for j in 0..map.len as usize {
                let key = CStr::from_ptr(*map.keys.add(j)).to_bytes();
                let v = &*map.values.add(j);
                match (key, v.format) {
                    (b"id", 4) => e.id = v.value.number,
                    (b"selected", FLAG) => e.selected = v.value.flag != 0,
                    (b"forced", FLAG) => e.forced = v.value.flag != 0,
                    (b"demux-channel-count", 4) => e.channels = v.value.number,
                    (b"time", DOUBLE) => e.time = v.value.double,
                    (b"type", 1) => e.kind = CStr::from_ptr(v.value.text).to_string_lossy().into_owned(),
                    (b"lang", 1) => e.lang = CStr::from_ptr(v.value.text).to_string_lossy().into_owned(),
                    (b"name", 1) => e.device = CStr::from_ptr(v.value.text).to_string_lossy().into_owned(),
                    (b"title" | b"description", 1) => {
                        e.title = CStr::from_ptr(v.value.text).to_string_lossy().into_owned()
                    }
                    _ => {}
                }
            }
            entries.push(e);
        }
    }
    entries
}

#[derive(Default, Clone)]
pub(crate) struct Entry {
    pub device: String,
    pub id: i64,
    pub selected: bool,
    /// Subtitles that only cover foreign speech and signs.
    pub forced: bool,
    pub channels: i64,
    pub time: f64,
    pub kind: String,
    pub lang: String,
    pub title: String,
}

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
    create_renderer: unsafe extern "C" fn(*mut Handle, Handle, *mut Param) -> c_int,
    update: unsafe extern "C" fn(Handle) -> u64,
    render: unsafe extern "C" fn(Handle, *mut Param) -> c_int,
    free_renderer: unsafe extern "C" fn(Handle),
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
                create_renderer: *lib.get(c"mpv_render_context_create").map_err(missing)?,
                update: *lib.get(c"mpv_render_context_update").map_err(missing)?,
                render: *lib.get(c"mpv_render_context_render").map_err(missing)?,
                free_renderer: *lib.get(c"mpv_render_context_free").map_err(missing)?,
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

fn local_subtitle(path: &std::path::Path) -> Option<CString> {
    let ext = path.extension()?.to_str()?;
    if !path.is_absolute() || !(ext.eq_ignore_ascii_case("srt") || ext.eq_ignore_ascii_case("ass")) || !path.is_file() {
        return None;
    }
    CString::new(path.to_str()?).ok()
}

fn stream_url(input: &str) -> Result<CString, String> {
    let invalid = "Expected a valid HTTP or HTTPS stream.";
    let url = url::Url::parse(input).map_err(|_| invalid)?;
    if !matches!(url.scheme(), "https" | "http") || !url.has_host() || input.contains(char::is_control) {
        return Err(invalid.into());
    }
    CString::new(url.as_str()).map_err(|_| invalid.into())
}

#[derive(Default)]
pub(crate) struct Controls {
    pub paused: bool,
    pub muted: bool,
    pub volume: f64,
    pub speed: f64,
    pub audio_delay: f64,
    pub sub_delay: f64,
    pub sub_scale: f64,
    pub tracks: Vec<Entry>,
    pub chapters: Vec<Entry>,
    pub zoom: f64,
    pub fill: f64,
    pub pitch: bool,
    pub normalize: bool,
    pub sub_position: f64,
    pub sub_speed: f64,
    pub width: f64,
    pub height: f64,
    pub fps: f64,
    pub dropped: f64,
    pub avsync: f64,
    pub version: String,
    pub hwdec: String,
    pub video_codec: String,
    pub audio_codec: String,
    pub color_space: String,
    pub audio_device: String,
    pub audio_devices: Vec<Entry>,
    pub interpolation: bool,
    pub buffered: f64,
}

pub struct Player {
    headers: StreamHeaders,
    pub(crate) subtitles: crate::subtitles::Search,
    renderer: Option<NonNull<c_void>>,
    target: Option<graphics::Target>,
    pixels: Vec<u32>,
    size: [usize; 2],
    pub(crate) controls: Controls,
    api: &'static Api,
    handle: NonNull<c_void>,
    playback: Playback,
    /// What the settings ask for, until the file's tracks are known.
    wishes: Option<Wishes>,
    /// The audio and the subtitles were picked by hand.
    picked: (bool, bool),
}

impl Player {
    pub fn open(url: &str) -> Result<Self, String> {
        Self::open_with_headers(url, &StreamHeaders::default(), None)
    }

    /// `hardware` decodes on the graphics card where that is safe.
    /// `start` opens it there, in seconds, instead of loading the beginning first.
    pub fn open_stream(stream: &Stream, hardware: bool, start: Option<f64>) -> Result<Self, String> {
        let mut player = Self::open_with_headers(&stream.url, &stream.headers, start)?;
        if !hardware {
            player.set(c"hwdec", "no");
        }
        Ok(player)
    }

    fn open_with_headers(url: &str, headers: &StreamHeaders, start: Option<f64>) -> Result<Self, String> {
        if let Some(target) = graphics::Target::new()
            && let Ok(player) = Self::with_renderer(url, headers, Some(target), start)
        {
            return Ok(player);
        }
        Self::with_renderer(url, headers, None, start)
    }

    fn with_renderer(
        url: &str,
        headers: &StreamHeaders,
        target: Option<graphics::Target>,
        start: Option<f64>,
    ) -> Result<Self, String> {
        let url = stream_url(url)?;
        static API: OnceLock<Result<Api, String>> = OnceLock::new();
        let api = API.get_or_init(Api::load).as_ref().map_err(Clone::clone)?;
        // SAFETY: fresh handle, owned exclusively by Player from this point.
        let handle = NonNull::new(unsafe { (api.create)() }).ok_or("Could not create the player.")?;
        let mut player = Self {
            headers: headers.clone(),
            subtitles: Default::default(),
            api,
            handle,
            playback: Playback::default(),
            wishes: None,
            picked: (false, false),
            renderer: None,
            target,
            pixels: Vec::new(),
            size: [0; 2],
            controls: Controls {
                sub_speed: 1.,
                sub_position: 100.,
                pitch: true,
                speed: 1.,
                sub_scale: 1.,
                volume: 100.,
                ..Controls::default()
            },
        };
        player.subtitles.stream = url.to_string_lossy().into_owned();
        let raw = handle.as_ptr();
        for (key, value) in [
            (c"vo", c"libmpv"),
            (c"osc", c"no"),
            (c"hwdec", if player.target.is_some() { c"auto-safe" } else { c"no" }),
            (c"tls-verify", c"yes"),
            (c"ytdl", c"no"),
            (c"title", c"Couchmates"),
            (c"gpu-dumb-mode", if player.target.is_some() && graphics::software_driver() { c"yes" } else { c"auto" }),
        ] {
            // SAFETY: static strings and a live uninitialized handle.
            if unsafe { (api.option)(raw, key.as_ptr(), value.as_ptr()) } < 0 {
                return Err(format!("Unsupported mpv option: {}", key.to_string_lossy()));
            }
        }
        let origin = headers.origin.as_ref().map(|o| format!("Origin: {o}"));
        let start = start.map(|s| s.to_string());
        for (key, value) in [
            (c"user-agent", &headers.agent),
            (c"referrer", &headers.referer),
            (c"http-header-fields", &origin),
            (c"start", &start),
        ] {
            let Some(value) = value else { continue };
            let text = CString::new(value.as_str()).map_err(|_| "Invalid playback option.")?;
            // SAFETY: mpv copies the option while both strings are alive, before initialization.
            if unsafe { (api.option)(raw, key.as_ptr(), text.as_ptr()) } < 0 {
                return Err("Unsupported stream options.".into());
            }
        }
        // SAFETY: initialize once before observing properties or sending commands.
        if unsafe { (api.initialize)(raw) } < 0 {
            return Err("Could not initialize video playback.".into());
        }
        if let Some(target) = player.target.as_mut() {
            player.renderer = Some(target.create(api, handle).ok_or("OpenGL initialization failed.")?);
        } else {
            let mut renderer = ptr::null_mut();
            let mut params = [Param::text(1, c"sw"), Param::end()];
            // SAFETY: the terminated list and output storage live through creation.
            if unsafe { (api.create_renderer)(&mut renderer, raw, params.as_mut_ptr()) } < 0 || renderer.is_null() {
                return Err("Could not initialize the embedded video renderer.".into());
            }
            player.renderer = NonNull::new(renderer);
        }
        for (tag, name, format) in [
            (POSITION, c"time-pos", DOUBLE),
            (DURATION, c"duration", DOUBLE),
            (PAUSE, c"pause", FLAG),
            (MUTE, c"mute", FLAG),
            (VOLUME, c"volume", DOUBLE),
            (SPEED, c"speed", DOUBLE),
            (AUDIO_DELAY, c"audio-delay", DOUBLE),
            (SUB_DELAY, c"sub-delay", DOUBLE),
            (SUB_SCALE, c"sub-scale", DOUBLE),
            (TRACKS, c"track-list", NODE),
            (CHAPTERS, c"chapter-list", NODE),
            (ZOOM, c"video-zoom", DOUBLE),
            (FILL, c"panscan", DOUBLE),
            (PITCH, c"audio-pitch-correction", FLAG),
            (NORMALIZE, c"audio-normalize-downmix", FLAG),
            (SUB_POSITION, c"sub-pos", DOUBLE),
            (SUB_SPEED, c"sub-speed", DOUBLE),
            (WIDTH, c"width", DOUBLE),
            (HEIGHT, c"height", DOUBLE),
            (FPS, c"container-fps", DOUBLE),
            (DROPPED, c"frame-drop-count", DOUBLE),
            (AVSYNC, c"avsync", DOUBLE),
            (VERSION, c"mpv-version", STRING),
            (HWDEC, c"hwdec-current", STRING),
            (VIDEO_CODEC, c"video-format", STRING),
            (AUDIO_CODEC, c"audio-codec-name", STRING),
            (AUDIO_DEVICE, c"audio-device", STRING),
            (AUDIO_DEVICES, c"audio-device-list", NODE),
            (INTERPOLATION, c"interpolation", FLAG),
            (COLORSPACE, c"video-params/gamma", STRING),
            (BUFFERED, c"demuxer-cache-time", DOUBLE),
        ] {
            // SAFETY: the property names are static and formats follow client.h.
            if unsafe { (api.observe)(raw, tag, name.as_ptr(), format) } < 0 {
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

    pub fn uses_opengl(&self) -> bool {
        self.target.is_some()
    }

    pub(crate) fn paint_gl(&mut self, ui: &eframe::egui::Ui, rect: eframe::egui::Rect) -> bool {
        let (Some(target), Some(renderer)) = (&mut self.target, self.renderer) else {
            return false;
        };
        if target.paint(self.api, renderer, ui, rect).is_ok() {
            return true;
        }
        // A lost or unsupported framebuffer can leave mpv without a VO.
        // Reopen only once with software, preserving playback position.
        match Self::with_renderer(&self.subtitles.stream, &self.headers, None, self.playback.position) {
            Ok(mut fallback) => {
                fallback.set_paused(self.paused());
                fallback.set_speed(self.speed());
                fallback.set_volume(self.volume());
                if self.controls.muted {
                    fallback.toggle_mute();
                }
                fallback.set(c"sub-scale", self.controls.sub_scale);
                *self = fallback;
            }
            Err(_) => {
                self.playback.failed = true;
                self.playback.ended = true;
            }
        }
        false
    }

    /// RGB0 (four bytes per pixel). The final byte must be ignored.
    /// Only redraw new frames or after a size change. Software output is
    /// capped by the caller to keep memory traffic bounded on UHD screens.
    pub(crate) fn render_frame(&mut self, size: [usize; 2]) -> Option<&[u32]> {
        let ctx = self.renderer?.as_ptr();
        let [w, h] = size;
        if self.uses_opengl() || self.playback.ended || w == 0 || h == 0 || w > 1920 || h > 1920 {
            return None;
        }
        // SAFETY: the context is live, and all render calls are serialized on
        // the owning thread. Advanced control is disabled, so polling is OK.
        let changed = unsafe { (self.api.update)(ctx) } & 1 != 0;
        if !changed && size == self.size {
            return None;
        }
        self.size = size;
        self.pixels.resize(w * h, 0);
        let mut dims = [w as c_int, h as c_int];
        let mut stride = w * 4;
        let mut block: c_int = 0;
        let mut params = [
            Param { kind: 17, data: dims.as_mut_ptr().cast() },
            Param::text(18, c"rgb0"),
            Param { kind: 19, data: ptr::from_mut(&mut stride).cast() },
            Param { kind: 20, data: self.pixels.as_mut_ptr().cast() },
            Param { kind: 12, data: ptr::from_mut(&mut block).cast() },
            Param::end(),
        ];
        // SAFETY: u32 storage has four-byte alignment and exactly stride*h
        // writable bytes. All parameter storage remains valid for render().
        if unsafe { (self.api.render)(ctx, params.as_mut_ptr()) } < 0 {
            self.playback.failed = true;
            self.playback.ended = true;
            return None;
        }
        Some(&self.pixels)
    }

    pub(crate) fn set(&mut self, property: &CStr, value: impl ToString) {
        if let Ok(value) = CString::new(value.to_string()) {
            self.send(0, &[c"set", property, &value]);
        }
    }

    pub(crate) fn toggle_mute(&mut self) {
        self.send(0, &[c"cycle", c"mute"]);
    }

    /// The tracks to choose once the file is open, and the subtitles' size.
    pub fn start_with(&mut self, wishes: Wishes, scale: f64) {
        self.wishes = Some(wishes);
        if scale.is_finite() {
            self.set(c"sub-scale", scale.clamp(0.5, 2.5));
        }
    }

    /// Start with these tracks, counted from 1 in the file. Subtitle 0 is none.
    /// Without either, the settings decide.
    pub fn choose_tracks(&mut self, audio: Option<u32>, subtitle: Option<u32>) {
        if audio.is_some() && subtitle.is_some() {
            self.wishes = None;
        }
        self.picked = (audio.is_some(), subtitle.is_some());
        if let Some(track) = audio {
            self.set(c"aid", track);
        }
        match subtitle {
            Some(0) => self.set(c"sid", "no"),
            Some(track) => self.set(c"sid", track),
            None => {}
        }
    }

    /// Follow the settings as soon as the file's tracks are known.
    fn follow_wishes(&mut self) {
        let of = |kind: &str| self.controls.tracks.iter().filter(|t| t.kind == kind).collect::<Vec<_>>();
        let (sounds, texts) = (of("audio"), of("sub"));
        if sounds.is_empty() && texts.is_empty() {
            return;
        }
        let Some(wishes) = self.wishes.take() else { return };
        let known = |list: &[&Entry]| {
            let reduce = |t: &&Entry| (t.id, t.lang.clone(), t.forced);
            list.iter().map(reduce).collect::<Vec<_>>()
        };
        fn borrow(list: &[(i64, String, bool)]) -> Vec<Known<'_>> {
            list.iter().map(|(number, language, forced)| Known { number: *number, language, forced: *forced }).collect()
        }
        let playing = sounds.iter().find(|t| t.selected).or(sounds.first()).map(|t| t.id);
        let (sounds, texts) = (known(&sounds), known(&texts));
        let wanted = wishes.sound(&borrow(&sounds)).filter(|_| !self.picked.0);
        if let Some(number) = wanted {
            self.set(c"aid", number);
        }
        if self.picked.1 {
            return;
        }
        let heard = sounds.iter().find(|t| Some(t.0) == wanted.or(playing)).map_or("", |t| &t.1);
        match wishes.text(&borrow(&texts), heard) {
            Text::Track(number) => self.set(c"sid", number),
            Text::None => self.set(c"sid", "no"),
            Text::Own => {}
        }
    }

    fn add_subtitle(&mut self, path: CString, title: &str) {
        let title = CString::new(title.replace(char::is_control, " ")).unwrap_or_default();
        if self.send(SUB_ADD, &[c"sub-add", &path, c"select", &title]) {
            self.subtitles.loading = true;
            self.subtitles.loaded = false;
            self.subtitles.message = "Loading subtitle…".into();
        } else {
            self.subtitles.message = "Could not load that subtitle.".into();
        }
    }

    pub(crate) fn process_subtitles(&mut self, drop: Option<&std::path::Path>) {
        if self.subtitles.loading {
            return;
        }
        if let Some(path) = drop {
            // Dropping a file supersedes an outstanding online request.
            let stream = std::mem::take(&mut self.subtitles.stream);
            self.subtitles = Default::default();
            self.subtitles.stream = stream;
            if let Some(file) = local_subtitle(path) {
                self.add_subtitle(file, path.file_name().and_then(|f| f.to_str()).unwrap_or("Local subtitle"));
            } else {
                self.subtitles.message = "Choose a local .srt or .ass file.".into();
            }
        } else if let Some((url, title)) = self.subtitles.poll() {
            match stream_url(&url) {
                Ok(file) => self.add_subtitle(file, &title),
                Err(_) => self.subtitles.message = "The Hub returned an invalid subtitle link.".into(),
            }
        }
    }

    pub fn paused(&self) -> bool {
        self.controls.paused
    }
    pub fn set_paused(&mut self, paused: bool) {
        self.set(c"pause", if paused { "yes" } else { "no" });
    }
    pub fn volume(&self) -> f64 {
        self.controls.volume
    }
    pub fn set_volume(&mut self, volume: f64) {
        if volume.is_finite() {
            self.set(c"volume", volume.clamp(0., 100.));
        }
    }
    pub fn speed(&self) -> f64 {
        self.controls.speed
    }
    pub fn smooth_motion(&mut self, enabled: bool) {
        if self.uses_opengl() {
            self.set(c"video-sync", if enabled { "display-resample" } else { "audio" });
            if enabled {
                self.set(c"tscale", "oversample");
            }
            self.set(c"interpolation", if enabled { "yes" } else { "no" });
        }
    }
    pub fn set_speed(&mut self, speed: f64) {
        if speed.is_finite() {
            self.set(c"speed", speed.clamp(0.1, 4.));
        }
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
                    5 if event.userdata == SUB_ADD => {
                        self.subtitles.loading = false;
                        self.subtitles.loaded = event.error >= 0;
                        self.subtitles.message = if event.error < 0 {
                            "Could not load that subtitle. Try another file."
                        } else {
                            "Subtitles on"
                        }
                        .into();
                    }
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
                        if property.data.is_null() {
                            continue;
                        }
                        if property.format == STRING {
                            // MPV_FORMAT_STRING stores a char ** valid for this event.
                            let ptr = *property.data.cast::<*const c_char>();
                            if !ptr.is_null() {
                                let value = CStr::from_ptr(ptr).to_string_lossy().into_owned();
                                match event.userdata {
                                    VERSION => self.controls.version = value,
                                    HWDEC => self.controls.hwdec = value,
                                    VIDEO_CODEC => self.controls.video_codec = value,
                                    AUDIO_CODEC => self.controls.audio_codec = value,
                                    AUDIO_DEVICE => self.controls.audio_device = value,
                                    COLORSPACE => self.controls.color_space = value,
                                    _ => {}
                                }
                            }
                        } else if property.format == FLAG {
                            let flag = *property.data.cast::<c_int>() != 0;
                            match event.userdata {
                                PITCH => self.controls.pitch = flag,
                                INTERPOLATION => self.controls.interpolation = flag,
                                NORMALIZE => self.controls.normalize = flag,
                                MUTE => self.controls.muted = flag,
                                PAUSE => self.controls.paused = flag,
                                _ => {}
                            }
                        } else if property.format == NODE {
                            let list = entries(&*property.data.cast::<Node>());
                            match event.userdata {
                                AUDIO_DEVICES => self.controls.audio_devices = list,
                                TRACKS => {
                                    self.controls.tracks = list;
                                    self.follow_wishes();
                                }
                                CHAPTERS => self.controls.chapters = list,
                                _ => {}
                            }
                        } else if property.format == DOUBLE {
                            let value = *property.data.cast::<f64>();
                            match event.userdata {
                                VOLUME => self.controls.volume = value,
                                SPEED => self.controls.speed = value,
                                SUB_SCALE => self.controls.sub_scale = value,
                                SUB_DELAY => self.controls.sub_delay = value,
                                AUDIO_DELAY => self.controls.audio_delay = value,
                                ZOOM => self.controls.zoom = value,
                                FILL => self.controls.fill = value,
                                SUB_POSITION => self.controls.sub_position = value,
                                SUB_SPEED => self.controls.sub_speed = value,
                                WIDTH => self.controls.width = value,
                                HEIGHT => self.controls.height = value,
                                FPS => self.controls.fps = value,
                                DROPPED => self.controls.dropped = value,
                                AVSYNC => self.controls.avsync = value,
                                BUFFERED => self.controls.buffered = value,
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
        unsafe {
            if let Some(renderer) = self.renderer.take() {
                (self.api.free_renderer)(renderer.as_ptr());
            }
            (self.api.destroy)(self.handle.as_ptr());
        }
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
    fn drop_rejects_urls_and_non_subtitles() {
        for input in ["relative.srt", "https://example.org/file.ass", "file:///tmp/sub.srt", file!()] {
            assert!(local_subtitle(std::path::Path::new(input)).is_none());
        }
    }

    #[test]
    fn preserves_signed_stream_parameters() {
        let url = "https://example.org/movie?key=a%2Fb&sig=A+B=";
        assert_eq!(stream_url(url).unwrap().as_bytes(), url.as_bytes());
    }

    #[test]
    #[ignore = "Requires the libmpv 2 shared library. No display or external media needed."]
    fn embedded_video_decodes_and_reports_changes() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            thread,
            time::{Duration, Instant},
        };
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/sample.y4m", socket.local_addr().unwrap());
        // One second of neutral gray 4:2:0 frames. Use an in-memory local
        // server to exercise the same HTTP transport as a real catalog.
        let server = thread::spawn(move || {
            let (mut conn, _) = socket.accept().unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut buf = [0; 4096];
            let mut used = 0;
            while !buf[..used].windows(4).any(|w| w == b"\r\n\r\n") {
                let n = conn.read(&mut buf[used..]).unwrap();
                assert!(n > 0);
                used += n;
            }
            assert!(
                String::from_utf8_lossy(&buf[..used]).to_ascii_lowercase().contains("user-agent: couchmatesfixture")
            );
            let mut video = b"YUV4MPEG2 W64 H48 F10:1 Ip A1:1 C420jpeg\n".to_vec();
            for _ in 0..10 {
                video.extend_from_slice(b"FRAME\n");
                video.extend_from_slice(&[128; 64 * 48 * 3 / 2]);
            }
            write!(conn,"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",video.len()).unwrap();
            conn.write_all(&video).unwrap();
        });
        let mut p = Player::open_with_headers(
            &url,
            &StreamHeaders { agent: Some("CouchmatesFixture".into()), ..Default::default() },
            None,
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut decoded = false;
        let mut observed = false;
        let mut video_track = false;
        let mut selected = false;
        let path = std::env::temp_dir().join(format!("couchmates-test-{}.SRT", std::process::id()));
        let mut file = std::fs::File::create_new(&path).unwrap();
        file.write_all(b"1\n00:00:00,000 --> 00:00:00,900\nTest\n\n").unwrap();
        drop(file);
        p.set_volume(37.);
        p.set_speed(0.75);
        p.set(c"video-zoom", 0.25);
        p.set(c"panscan", 1);
        p.set(c"sub-pos", 83);
        p.set(c"sub-speed", 1.02);
        p.set(c"audio-pitch-correction", "no");
        p.set(c"audio-normalize-downmix", "yes");
        p.set(c"audio-delay", 0.15);
        p.set(c"sub-delay", -0.25);
        while !p.finished() {
            assert!(Instant::now() < deadline, "decoder timeout");
            if let Some(pixels) = p.render_frame([64, 48]) {
                let [r, g, b, _] = pixels[24 * 64 + 32].to_ne_bytes();
                decoded |= [r, g, b].iter().all(|v| (110..150).contains(v));
            }
            observed |= (p.volume() - 37.).abs() < 0.01 && (p.speed() - 0.75).abs() < 0.01;
            if !video_track && p.controls.tracks.iter().any(|track| track.kind == "video") && p.position().is_some() {
                video_track = true;
                p.process_subtitles(Some(&path));
            }
            selected |= p.controls.tracks.iter().any(|track| track.kind == "sub" && track.selected);
            thread::sleep(Duration::from_millis(10));
        }
        server.join().unwrap();
        assert!(!p.failed());
        std::fs::remove_file(path).unwrap();
        assert!(selected, "{}", p.subtitles.message);
        assert!(decoded && observed && video_track);
        let c = &p.controls;
        assert!(!c.version.is_empty());
        assert!(!c.audio_device.is_empty());
        assert!(c.audio_devices.iter().any(|d| d.device == "auto"));
        assert_eq!((c.width, c.height), (64., 48.));
        assert!(c.normalize && !c.pitch && c.fill == 1. && c.sub_position == 83.);
        assert!((c.zoom - 0.25).abs() < 0.001 && (c.sub_speed - 1.02).abs() < 0.001);
        assert!((c.audio_delay - 0.15).abs() < 0.001 && (c.sub_delay + 0.25).abs() < 0.001);
    }
}
