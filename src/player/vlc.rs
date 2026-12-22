//! VLC through libvlc 3, loaded at run time. Pictures are taken in VLC's own YUV format through its memory output and
//! drawn by our renderer, which gives one code path on every system, controls drawn over the video, and HDR handling
//! that VLC itself does not offer here.

use std::collections::{BTreeMap, VecDeque};
use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use libloading::Library;

use super::frames::{Buffer, Frame, FrameSink, PictureLayout, PixelFormat};
use super::{Engine, EngineKind, EngineProblem, OpenRequest, Phase, Playback, Track, TrackKind, VideoHint, redact};

type Ptr = *mut c_void;
type LogCallback = unsafe extern "C" fn(Ptr, c_int, *const c_void, *const c_char, Ptr);
type EventCallback = unsafe extern "C" fn(*const VlcEvent, Ptr);
type LockCallback = unsafe extern "C" fn(Ptr, *mut Ptr) -> Ptr;
type UnlockCallback = unsafe extern "C" fn(Ptr, Ptr, *const Ptr);
type DisplayCallback = unsafe extern "C" fn(Ptr, Ptr);
type SetupCallback = unsafe extern "C" fn(*mut Ptr, *mut c_char, *mut c_uint, *mut c_uint, *mut c_uint, *mut c_uint) -> c_uint;
type CleanupCallback = unsafe extern "C" fn(Ptr);
type FormatFn = unsafe extern "C" fn(*mut c_char, usize, *const c_char, Ptr) -> c_int;

#[repr(C)]
struct VlcEvent {
    kind: c_int,
    object: Ptr,
    cache: f32,
}

#[repr(C)]
struct TrackDescription {
    id: c_int,
    name: *const c_char,
    next: *mut TrackDescription,
}

const EVENT_BUFFERING: c_int = 0x103;
const LOG_ERROR: c_int = 4;
const SLAVE_SUBTITLE: c_int = 0;

/// Declares the libvlc functions we use and loads them all, so a missing one is found at start and not mid-film.
macro_rules! vlc_api {
    ($($name:ident: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        struct Api { $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)* }
        impl Api {
            unsafe fn load(lib: &Library) -> Result<Self, libloading::Error> {
                unsafe { Ok(Self { $($name: *lib.get(concat!("libvlc_", stringify!($name), "\0").as_bytes())?,)* }) }
            }
        }
    };
}

vlc_api! {
    new: fn(c_int, *const *const c_char) -> Ptr;
    release: fn(Ptr);
    get_version: fn() -> *const c_char;
    errmsg: fn() -> *const c_char;
    log_set: fn(Ptr, LogCallback, Ptr);
    log_unset: fn(Ptr);
    set_user_agent: fn(Ptr, *const c_char, *const c_char);
    media_new_location: fn(Ptr, *const c_char) -> Ptr;
    media_add_option: fn(Ptr, *const c_char);
    media_release: fn(Ptr);
    media_player_new_from_media: fn(Ptr) -> Ptr;
    media_player_release: fn(Ptr);
    media_player_event_manager: fn(Ptr) -> Ptr;
    event_attach: fn(Ptr, c_int, EventCallback, Ptr) -> c_int;
    event_detach: fn(Ptr, c_int, EventCallback, Ptr);
    media_player_play: fn(Ptr) -> c_int;
    media_player_stop: fn(Ptr);
    media_player_set_pause: fn(Ptr, c_int);
    media_player_get_state: fn(Ptr) -> c_int;
    media_player_get_time: fn(Ptr) -> i64;
    media_player_set_time: fn(Ptr, i64);
    media_player_get_length: fn(Ptr) -> i64;
    media_player_set_rate: fn(Ptr, f32) -> c_int;
    media_player_add_slave: fn(Ptr, c_int, *const c_char, bool) -> c_int;
    audio_set_volume: fn(Ptr, c_int) -> c_int;
    audio_set_mute: fn(Ptr, c_int);
    audio_get_track_description: fn(Ptr) -> *mut TrackDescription;
    audio_set_track: fn(Ptr, c_int) -> c_int;
    audio_set_delay: fn(Ptr, i64) -> c_int;
    video_get_spu_description: fn(Ptr) -> *mut TrackDescription;
    video_set_spu: fn(Ptr, c_int) -> c_int;
    video_set_spu_delay: fn(Ptr, i64) -> c_int;
    track_description_list_release: fn(*mut TrackDescription);
    video_set_callbacks: fn(Ptr, LockCallback, UnlockCallback, DisplayCallback, Ptr);
    video_set_format_callbacks: fn(Ptr, SetupCallback, CleanupCallback);
}

/// Where a usable VLC may be: the copy shipped with Lumen first, then an installed one.
struct Location {
    library: PathBuf,
    plugins: Option<PathBuf>,
}

fn locations() -> Vec<Location> {
    let mut found = Vec::new();
    let mut folder = |dir: PathBuf| {
        let (library, plugins) = if cfg!(target_os = "macos") {
            (dir.join("lib/libvlc.dylib"), dir.join("plugins"))
        } else if cfg!(windows) {
            (dir.join("libvlc.dll"), dir.join("plugins"))
        } else {
            (dir.join("libvlc.so.5"), dir.join("vlc/plugins"))
        };
        if library.exists() {
            found.push(Location { library, plugins: Some(plugins) });
        }
    };
    if let Some(dir) = std::env::var_os("LUMEN_VLC_DIR") {
        folder(dir.into());
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.canonicalize().ok()).and_then(|e| e.parent().map(Path::to_path_buf)) {
        if cfg!(target_os = "macos") {
            folder(dir.join("../Frameworks/vlc"));
        } else {
            folder(dir.join("vlc"));
        }
    }
    if cfg!(target_os = "macos") {
        folder("/Applications/VLC.app/Contents/MacOS".into());
        if let Some(home) = dirs::home_dir() {
            folder(home.join("Applications/VLC.app/Contents/MacOS"));
        }
    } else if cfg!(windows) {
        for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
            if let Some(dir) = std::env::var_os(var) {
                folder(Path::new(&dir).join("VideoLAN").join("VLC"));
            }
        }
    } else {
        // The dynamic linker knows where the distribution keeps it.
        found.push(Location { library: "libvlc.so.5".into(), plugins: None });
    }
    found
}

fn open_library(path: &Path) -> Result<Library, libloading::Error> {
    #[cfg(windows)]
    unsafe {
        use libloading::os::windows::{LOAD_WITH_ALTERED_SEARCH_PATH, Library as WinLibrary};
        WinLibrary::load_with_flags(path, LOAD_WITH_ALTERED_SEARCH_PATH).map(Into::into)
    }
    #[cfg(not(windows))]
    unsafe {
        Library::new(path)
    }
}

/// Everything callbacks and players share; freed when the last user is gone.
struct Vlc {
    api: Api,
    instance: Ptr,
    log: Box<LogState>,
    version: String,
    // Declared last: the code must stay mapped until everything above is gone.
    _library: Library,
    _core: Option<Library>,
}

unsafe impl Send for Vlc {}
unsafe impl Sync for Vlc {}

impl Drop for Vlc {
    fn drop(&mut self) {
        unsafe {
            (self.api.log_unset)(self.instance);
            (self.api.release)(self.instance);
        }
    }
}

/// VLC reports problems only through its log; the last few errors end up on the error page's details.
struct LogState {
    format: Option<FormatFn>,
    _format_library: Option<Library>,
    errors: Mutex<Vec<String>>,
    drops: Mutex<Drops>,
}

/// Frames VLC threw away undecoded because the computer is too slow. Others build on them, so a few of those a second
/// turn the picture into garbage. A single burst, as after a jump, passes by itself.
#[derive(Default)]
struct Drops(VecDeque<Instant>);

impl Drops {
    const WINDOW: Duration = Duration::from_secs(5);
    const BURST: Duration = Duration::from_millis(1500);
    /// A second of film.
    const LIMIT: usize = 24;

    fn add(&mut self, now: Instant) {
        self.0.push_back(now);
        if self.0.len() > Self::LIMIT {
            self.0.pop_front();
        }
    }

    fn too_many(&self, now: Instant) -> bool {
        self.0.len() == Self::LIMIT && now.duration_since(self.0[0]) < Self::WINDOW && self.0[Self::LIMIT - 1] - self.0[0] > Self::BURST
    }
}

impl LogState {
    fn new() -> Self {
        #[cfg(unix)]
        {
            unsafe extern "C" {
                fn vsnprintf(buffer: *mut c_char, size: usize, format: *const c_char, args: Ptr) -> c_int;
            }
            Self { format: Some(vsnprintf), _format_library: None, errors: Mutex::default(), drops: Mutex::default() }
        }
        #[cfg(windows)]
        {
            // VLC is built against msvcrt, so its format strings are meant for this function.
            let library = unsafe { Library::new("msvcrt.dll") }.ok();
            let format = library.as_ref().and_then(|l| unsafe { l.get::<FormatFn>(b"_vsnprintf\0") }.ok().map(|f| *f));
            Self { format, _format_library: library, errors: Mutex::default(), drops: Mutex::default() }
        }
    }
}

unsafe extern "C" fn on_log(data: Ptr, level: c_int, _context: *const c_void, format: *const c_char, args: Ptr) {
    let state = unsafe { &*(data as *const LogState) };
    if !format.is_null() && unsafe { CStr::from_ptr(format) }.to_bytes().ends_with(b"late frames, dropping frame") {
        state.drops.lock().unwrap().add(Instant::now());
    }
    let verbose = log::log_enabled!(log::Level::Debug);
    if level < LOG_ERROR && !verbose {
        return;
    }
    let Some(print) = state.format else { return };
    let mut text = [0u8; 1024];
    unsafe { print(text.as_mut_ptr().cast(), text.len() - 1, format, args) };
    let message = redact(&CStr::from_bytes_until_nul(&text).unwrap_or_default().to_string_lossy());
    if level < LOG_ERROR {
        log::debug!("vlc: {message}");
        return;
    }
    log::warn!("vlc: {message}");
    let mut errors = state.errors.lock().unwrap();
    if errors.len() >= 6 {
        errors.remove(0);
    }
    errors.push(message);
}

pub struct VlcEngine {
    vlc: Arc<Vlc>,
}

impl VlcEngine {
    pub fn load(subtitle_scale: f32) -> Result<Self, EngineProblem> {
        let mut problem = EngineProblem::NotFound;
        for location in locations() {
            match Self::load_from(&location, subtitle_scale) {
                Ok(engine) => {
                    log::info!("using VLC from {}", location.library.display());
                    return Ok(engine);
                }
                // Keep the first real problem: "damaged" says more than "not found".
                Err(EngineProblem::NotFound) => {}
                Err(p) if problem == EngineProblem::NotFound => problem = p,
                Err(_) => {}
            }
        }
        Err(problem)
    }

    fn load_from(location: &Location, subtitle_scale: f32) -> Result<Self, EngineProblem> {
        let path = location.library.display().to_string();
        let fail = |e: libloading::Error| {
            let reason = error_chain(&e);
            // A bare name goes through the system's search path; not finding it there means "not installed".
            if location.library.components().count() == 1 && reason.contains("No such file") {
                EngineProblem::NotFound
            } else {
                EngineProblem::from_load_error(&path, &reason)
            }
        };
        if let Some(plugins) = &location.plugins {
            // SAFETY: only read by libvlc, which starts right below on this thread.
            unsafe { std::env::set_var("VLC_PLUGIN_PATH", plugins) };
        }
        // libvlc needs libvlccore from the same folder; loading it first means the system need not search for it.
        let core = match location.library.parent().filter(|p| !p.as_os_str().is_empty()) {
            Some(dir) => {
                let name = if cfg!(target_os = "macos") {
                    "libvlccore.dylib"
                } else if cfg!(windows) {
                    "libvlccore.dll"
                } else {
                    "libvlccore.so.9"
                };
                Some(open_library(&dir.join(name)).map_err(fail)?)
            }
            None => None,
        };
        let library = open_library(&location.library).map_err(fail)?;
        let api = unsafe { Api::load(&library) }.map_err(fail)?;
        let version = unsafe { text((api.get_version)()) };
        if !version.starts_with("3.") {
            return Err(EngineProblem::UnsupportedVersion { version });
        }

        // Subtitle height is a fraction of the picture: bigger divisor, smaller text.
        let size = format!("--freetype-rel-fontsize={}", (18.0 / subtitle_scale.clamp(0.5, 2.5)).round() as i32);
        let args: Vec<CString> = ["--no-video-title-show", "--no-snapshot-preview", "--no-stats", "--no-lua", "--quiet", &size]
            .iter()
            .map(|a| CString::new(*a).unwrap())
            .collect();
        let pointers: Vec<*const c_char> = args.iter().map(|a| a.as_ptr()).collect();
        let start = |pointers: &[*const c_char]| unsafe { (api.new)(pointers.len() as c_int, pointers.as_ptr()) };
        let mut instance = start(&pointers);
        if instance.is_null() {
            // Some systems package the plugin that draws subtitles separately, and VLC refuses options of missing plugins.
            instance = start(&pointers[..pointers.len() - 1]);
            if !instance.is_null() {
                log::warn!("VLC has no freetype plugin: it cannot show text subtitles");
            }
        }
        if instance.is_null() {
            let reason = unsafe { text((api.errmsg)()) };
            return Err(EngineProblem::WouldNotStart {
                reason: if reason.is_empty() { format!("libvlc_new failed ({path}); its plugins may be missing") } else { reason },
            });
        }
        let log = Box::new(LogState::new());
        let agent = CString::new(concat!("Lumen/", env!("CARGO_PKG_VERSION"))).unwrap();
        unsafe {
            (api.log_set)(instance, on_log, &*log as *const LogState as Ptr);
            (api.set_user_agent)(instance, c"Lumen".as_ptr(), agent.as_ptr());
        }
        Ok(Self { vlc: Arc::new(Vlc { api, instance, log, version, _library: library, _core: core }) })
    }
}

impl Engine for VlcEngine {
    fn kind(&self) -> EngineKind {
        EngineKind::Vlc
    }

    fn version(&self) -> String {
        self.vlc.version.clone()
    }

    fn open(&self, request: &OpenRequest, sink: Arc<FrameSink>) -> Result<Box<dyn Playback>, String> {
        let api = &self.vlc.api;
        self.vlc.log.errors.lock().unwrap().clear();
        self.vlc.log.drops.lock().unwrap().0.clear();
        let url = CString::new(request.url.as_str()).map_err(|_| "bad address")?;
        let mut options = vec![":network-caching=2000".to_string(), ":http-reconnect".into()];
        if request.start_ms > 0 {
            options.push(format!(":start-time={:.3}", request.start_ms as f64 / 1000.0));
        }
        if !request.hardware_decoding {
            options.push(":avcodec-hw=none".into());
            options.push(":no-videotoolbox".into());
        }
        if request.video.is_none() {
            options.push(":no-video".into());
        }
        let shared = Box::new(Shared {
            sink,
            hint: request.video.unwrap_or_default(),
            layout: Mutex::new(None),
            busy: Mutex::default(),
            buffering: AtomicBool::new(false),
            next_id: AtomicU32::new(1),
        });
        unsafe {
            let media = (api.media_new_location)(self.vlc.instance, url.as_ptr());
            if media.is_null() {
                return Err(format!("VLC did not accept the address: {}", text((api.errmsg)())));
            }
            for option in options {
                (api.media_add_option)(media, CString::new(option).unwrap().as_ptr());
            }
            let player = (api.media_player_new_from_media)(media);
            (api.media_release)(media);
            if player.is_null() {
                return Err(format!("VLC did not create a player: {}", text((api.errmsg)())));
            }
            let data = &*shared as *const Shared as Ptr;
            if request.video.is_some() {
                (api.video_set_callbacks)(player, on_lock, on_unlock, on_display, data);
                (api.video_set_format_callbacks)(player, on_setup, on_cleanup);
            }
            (api.event_attach)((api.media_player_event_manager)(player), EVENT_BUFFERING, on_event, data);
            let playback = VlcPlayer { vlc: self.vlc.clone(), player, shared };
            playback.set_volume(request.volume, request.muted);
            if (request.rate - 1.0).abs() > 0.01 {
                playback.set_rate(request.rate);
            }
            if (api.media_player_play)(player) != 0 {
                return Err(format!("VLC did not start playing: {}", text((api.errmsg)())));
            }
            Ok(Box::new(VlcPlayback::new(playback)))
        }
    }
}

/// Reached from VLC's threads; outlives the player.
struct Shared {
    sink: Arc<FrameSink>,
    hint: VideoHint,
    layout: Mutex<Option<PictureLayout>>,
    /// Pictures VLC is filling or has not shown yet, by picture number.
    busy: Mutex<BTreeMap<usize, Buffer>>,
    buffering: AtomicBool,
    next_id: AtomicU32,
}

unsafe extern "C" fn on_setup(data: *mut Ptr, chroma: *mut c_char, width: *mut c_uint, height: *mut c_uint, pitches: *mut c_uint, lines: *mut c_uint) -> c_uint {
    let shared = unsafe { &*(*data as *const Shared) };
    let source = unsafe { std::slice::from_raw_parts(chroma as *const u8, 4) };
    // 10-bit formats, as decoded in memory or as handles to pictures on the GPU.
    let ten_bit = shared.hint.ten_bit || [&b"I0AL"[..], b"P010", b"CVPP", b"DX10", b"DXA0", b"VAOP"].contains(&source);
    let (format, name) = if ten_bit { (PixelFormat::I420P10, b"I0AL") } else { (PixelFormat::I420, b"I420") };
    // Decoders round sizes up to whole blocks (1080 becomes 1088); the server knows the real size.
    let (mut w, mut h) = unsafe { (*width, *height) };
    let hint = shared.hint;
    if (1..32).contains(&w.saturating_sub(hint.width)) {
        w = hint.width;
    }
    if (1..32).contains(&h.saturating_sub(hint.height)) {
        h = hint.height;
    }
    let layout = PictureLayout::new(format, w, h);
    log::info!("vlc video: {}x{} {} -> {}x{} {:?}", unsafe { *width }, unsafe { *height }, String::from_utf8_lossy(source), w, h, format);
    unsafe {
        std::ptr::copy_nonoverlapping(name.as_ptr(), chroma as *mut u8, 4);
        *width = w;
        *height = h;
        for plane in 0..3 {
            *pitches.add(plane) = layout.pitches[plane] as c_uint;
            *lines.add(plane) = layout.lines[plane] as c_uint;
        }
    }
    *shared.layout.lock().unwrap() = Some(layout);
    1
}

unsafe extern "C" fn on_cleanup(_data: Ptr) {}

unsafe extern "C" fn on_lock(data: Ptr, planes: *mut Ptr) -> Ptr {
    let shared = unsafe { &*(data as *const Shared) };
    let layout = shared.layout.lock().unwrap().expect("VLC sets the format first");
    let buffer = shared.sink.buffer(layout.size());
    for plane in 0..3 {
        unsafe { *planes.add(plane) = buffer.as_ptr().add(layout.offset(plane)).cast() };
    }
    let id = shared.next_id.fetch_add(1, Ordering::Relaxed) as usize;
    let mut busy = shared.busy.lock().unwrap();
    // VLC may drop late pictures without showing them. It works on one at a time, so older ones are finished with.
    while busy.len() >= 4 {
        if let Some((_, old)) = busy.pop_first() {
            shared.sink.recycle(old);
        }
    }
    busy.insert(id, buffer);
    id as Ptr
}

unsafe extern "C" fn on_unlock(_data: Ptr, _picture: Ptr, _planes: *const Ptr) {}

unsafe extern "C" fn on_display(data: Ptr, picture: Ptr) {
    let shared = unsafe { &*(data as *const Shared) };
    let buffer = shared.busy.lock().unwrap().remove(&(picture as usize));
    let layout = *shared.layout.lock().unwrap();
    if let (Some(buffer), Some(layout)) = (buffer, layout) {
        shared.sink.publish(Frame { layout, buffer });
    }
}

unsafe extern "C" fn on_event(event: *const VlcEvent, data: Ptr) {
    let shared = unsafe { &*(data as *const Shared) };
    let event = unsafe { &*event };
    if event.kind == EVENT_BUFFERING {
        shared.buffering.store(event.cache < 99.9, Ordering::Relaxed);
    }
}

/// The player itself. Any call can wait for as long as VLC is busy, so only its own thread touches it.
struct VlcPlayer {
    vlc: Arc<Vlc>,
    player: Ptr,
    shared: Box<Shared>,
}

unsafe impl Send for VlcPlayer {}

impl Drop for VlcPlayer {
    /// Stopping waits for VLC's threads, which can take as long as a network timeout.
    fn drop(&mut self) {
        let api = &self.vlc.api;
        unsafe {
            (api.media_player_stop)(self.player);
            let manager = (api.media_player_event_manager)(self.player);
            (api.event_detach)(manager, EVENT_BUFFERING, on_event, &*self.shared as *const Shared as Ptr);
            (api.media_player_release)(self.player);
        }
    }
}

impl VlcPlayer {
    fn descriptions(&self, kind: TrackKind) -> Vec<Track> {
        let api = &self.vlc.api;
        let mut tracks = Vec::new();
        unsafe {
            let first = match kind {
                TrackKind::Audio => (api.audio_get_track_description)(self.player),
                TrackKind::Subtitle => (api.video_get_spu_description)(self.player),
            };
            let mut next = first;
            while !next.is_null() {
                // The list starts with a "Disable" entry, number -1.
                if (*next).id >= 0 {
                    tracks.push(Track { id: (*next).id as i64, name: text((*next).name) });
                }
                next = (*next).next;
            }
            if !first.is_null() {
                (api.track_description_list_release)(first);
            }
        }
        tracks
    }
}

impl VlcPlayer {
    fn phase(&self) -> Phase {
        match unsafe { (self.vlc.api.media_player_get_state)(self.player) } {
            3 => Phase::Playing,
            4 => Phase::Paused,
            5 | 6 => Phase::Ended,
            7 => {
                let errors = self.vlc.log.errors.lock().unwrap().join("; ");
                Phase::Failed(if errors.is_empty() { "VLC reported an error".into() } else { errors })
            }
            _ => Phase::Opening,
        }
    }

    fn time_ms(&self) -> i64 {
        unsafe { (self.vlc.api.media_player_get_time)(self.player) }.max(0)
    }

    fn length_ms(&self) -> i64 {
        unsafe { (self.vlc.api.media_player_get_length)(self.player) }.max(0)
    }

    fn set_paused(&self, paused: bool) {
        unsafe { (self.vlc.api.media_player_set_pause)(self.player, paused as c_int) }
    }

    fn seek(&self, ms: i64) {
        unsafe { (self.vlc.api.media_player_set_time)(self.player, ms.max(0)) }
    }

    fn set_volume(&self, percent: u32, muted: bool) {
        unsafe {
            (self.vlc.api.audio_set_volume)(self.player, percent as c_int);
            (self.vlc.api.audio_set_mute)(self.player, muted as c_int);
        }
    }

    fn set_rate(&self, rate: f32) {
        unsafe { (self.vlc.api.media_player_set_rate)(self.player, rate) };
    }

    fn set_track(&self, kind: TrackKind, id: Option<i64>) {
        let id = id.unwrap_or(-1) as c_int;
        unsafe {
            match kind {
                TrackKind::Audio => (self.vlc.api.audio_set_track)(self.player, id),
                TrackKind::Subtitle => (self.vlc.api.video_set_spu)(self.player, id),
            };
        }
    }

    fn add_subtitle(&self, url: &str) {
        if let Ok(url) = CString::new(url) {
            unsafe { (self.vlc.api.media_player_add_slave)(self.player, SLAVE_SUBTITLE, url.as_ptr(), true) };
        }
    }

    fn set_subtitle_delay(&self, ms: i64) {
        unsafe { (self.vlc.api.video_set_spu_delay)(self.player, ms * 1000) };
    }

    fn set_audio_delay(&self, ms: i64) {
        unsafe { (self.vlc.api.audio_set_delay)(self.player, ms * 1000) };
    }
}

enum Command {
    Pause(bool),
    Seek(i64),
    Volume(u32, bool),
    Rate(f32),
    Track(TrackKind, Option<i64>),
    AddSubtitle(String),
    SubtitleDelay(i64),
    AudioDelay(i64),
}

/// What the player was doing when its thread last looked.
struct Snapshot {
    phase: Phase,
    time: i64,
    length: i64,
    audio: Vec<Track>,
    subtitles: Vec<Track>,
    buffering: bool,
    too_slow: bool,
}

/// The side the interface talks to: everything here returns at once, whatever VLC is doing.
struct VlcPlayback {
    commands: Sender<Command>,
    snapshot: Arc<Mutex<Snapshot>>,
}

impl VlcPlayback {
    fn new(player: VlcPlayer) -> Self {
        let (commands, receiver) = channel();
        let snapshot = Arc::new(Mutex::new(Snapshot { phase: Phase::Opening, time: 0, length: 0, audio: Vec::new(), subtitles: Vec::new(), buffering: false, too_slow: false }));
        let shown = snapshot.clone();
        // The thread ends, and with it the player, when this handle is dropped.
        std::thread::spawn(move || run(&player, &receiver, &shown));
        Self { commands, snapshot }
    }

    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }
}

fn run(player: &VlcPlayer, commands: &Receiver<Command>, shown: &Mutex<Snapshot>) {
    let mut looked: Option<Instant> = None;
    loop {
        let mut waiting = match commands.recv_timeout(Duration::from_millis(40)) {
            Ok(first) => vec![first],
            Err(RecvTimeoutError::Timeout) => Vec::new(),
            Err(RecvTimeoutError::Disconnected) => return,
        };
        waiting.extend(commands.try_iter());
        if !waiting.is_empty() {
            looked = None;
        }
        // Of several jumps in a row only the last matters.
        let last_seek = waiting.iter().rposition(|c| matches!(c, Command::Seek(_)));
        for (i, command) in waiting.into_iter().enumerate() {
            match command {
                Command::Pause(paused) => player.set_paused(paused),
                Command::Seek(ms) if Some(i) == last_seek => player.seek(ms),
                Command::Seek(_) => {}
                Command::Volume(percent, muted) => player.set_volume(percent, muted),
                Command::Rate(rate) => player.set_rate(rate),
                Command::Track(kind, id) => player.set_track(kind, id),
                Command::AddSubtitle(url) => player.add_subtitle(&url),
                Command::SubtitleDelay(ms) => player.set_subtitle_delay(ms),
                Command::AudioDelay(ms) => player.set_audio_delay(ms),
            }
        }
        // Listing tracks is more work and they rarely change.
        let tracks = looked.is_none_or(|at| at.elapsed() > Duration::from_millis(400)).then(|| {
            looked = Some(Instant::now());
            (player.descriptions(TrackKind::Audio), player.descriptions(TrackKind::Subtitle))
        });
        let (phase, time, length) = (player.phase(), player.time_ms(), player.length_ms());
        let mut shown = shown.lock().unwrap();
        (shown.phase, shown.time, shown.length) = (phase, time, length);
        shown.buffering = player.shared.buffering.load(Ordering::Relaxed);
        shown.too_slow = player.vlc.log.drops.lock().unwrap().too_many(Instant::now());
        if let Some((audio, subtitles)) = tracks {
            (shown.audio, shown.subtitles) = (audio, subtitles);
        }
    }
}

impl Playback for VlcPlayback {
    fn phase(&self) -> Phase {
        self.snapshot.lock().unwrap().phase.clone()
    }

    fn time_ms(&self) -> i64 {
        self.snapshot.lock().unwrap().time
    }

    fn length_ms(&self) -> i64 {
        self.snapshot.lock().unwrap().length
    }

    fn buffering(&self) -> bool {
        self.snapshot.lock().unwrap().buffering
    }

    fn too_slow(&self) -> bool {
        self.snapshot.lock().unwrap().too_slow
    }

    fn set_paused(&self, paused: bool) {
        self.send(Command::Pause(paused));
    }

    fn seek(&self, ms: i64) {
        self.send(Command::Seek(ms));
    }

    fn set_volume(&self, percent: u32, muted: bool) {
        self.send(Command::Volume(percent, muted));
    }

    fn set_rate(&self, rate: f32) {
        self.send(Command::Rate(rate));
    }

    fn tracks(&self, kind: TrackKind) -> Vec<Track> {
        let snapshot = self.snapshot.lock().unwrap();
        match kind {
            TrackKind::Audio => snapshot.audio.clone(),
            TrackKind::Subtitle => snapshot.subtitles.clone(),
        }
    }

    fn set_track(&self, kind: TrackKind, id: Option<i64>) {
        self.send(Command::Track(kind, id));
    }

    fn add_subtitle(&self, url: &str) {
        self.send(Command::AddSubtitle(url.to_owned()));
    }

    fn set_subtitle_delay(&self, ms: i64) {
        self.send(Command::SubtitleDelay(ms));
    }

    fn set_audio_delay(&self, ms: i64) {
        self.send(Command::AudioDelay(ms));
    }
}

pub(super) unsafe fn text(pointer: *const c_char) -> String {
    if pointer.is_null() { String::new() } else { unsafe { CStr::from_ptr(pointer) }.to_string_lossy().into_owned() }
}

pub(super) fn error_chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(inner) = source {
        text = format!("{text}: {inner}");
        source = inner.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hiccup_is_not_a_slow_computer() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut drops = Drops::default();
        (0..12).for_each(|i| drops.add(at(i * 40)));
        assert!(!drops.too_many(at(500)));
        (0..12).for_each(|i| drops.add(at(60_000 + i * 40)));
        assert!(!drops.too_many(at(60_500)));
        (0..12).for_each(|i| drops.add(at(62_000 + i * 40)));
        assert!(drops.too_many(at(62_500)));
        assert!(!drops.too_many(at(70_000)));
        (0..40).for_each(|i| drops.add(at(80_000 + i * 20)));
        assert!(!drops.too_many(at(80_800)));
    }
}
