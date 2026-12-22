//! The backup engine: mpv through libmpv, loaded at run time and rendering into memory like VLC does.

use std::ffi::{CString, c_char, c_int, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

use libloading::Library;

use super::frames::{Frame, FrameSink, PictureLayout, PixelFormat};
use super::vlc::{error_chain, text};
use super::{Engine, EngineKind, EngineProblem, OpenRequest, Phase, Playback, Track, TrackKind, Transfer, redact};

type Ptr = *mut c_void;

#[repr(C)]
struct MpvEvent {
    id: c_int,
    error: c_int,
    userdata: u64,
    data: Ptr,
}

#[repr(C)]
struct MpvProperty {
    name: *const c_char,
    format: c_int,
    data: Ptr,
}

#[repr(C)]
struct MpvEndFile {
    reason: c_int,
    error: c_int,
}

#[repr(C)]
struct MpvLog {
    prefix: *const c_char,
    level: *const c_char,
    text: *const c_char,
}

#[repr(C)]
struct RenderParam {
    kind: c_int,
    data: Ptr,
}

const EVENT_SHUTDOWN: c_int = 1;
const EVENT_LOG: c_int = 2;
const EVENT_END_FILE: c_int = 7;
const EVENT_FILE_LOADED: c_int = 8;
const EVENT_PROPERTY: c_int = 22;
const FORMAT_STRING: c_int = 1;
const FORMAT_FLAG: c_int = 3;
const FORMAT_DOUBLE: c_int = 5;
const END_EOF: c_int = 0;
const END_ERROR: c_int = 4;
const RENDER_API_TYPE: c_int = 1;
const RENDER_SW_SIZE: c_int = 17;
const RENDER_SW_FORMAT: c_int = 18;
const RENDER_SW_STRIDE: c_int = 19;
const RENDER_SW_POINTER: c_int = 20;
const UPDATE_FRAME: u64 = 1;

macro_rules! mpv_api {
    ($($name:ident: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        struct Api { $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)* }
        impl Api {
            unsafe fn load(lib: &Library) -> Result<Self, libloading::Error> {
                unsafe { Ok(Self { $($name: *lib.get(concat!("mpv_", stringify!($name), "\0").as_bytes())?,)* }) }
            }
        }
    };
}

mpv_api! {
    client_api_version: fn() -> u64;
    error_string: fn(c_int) -> *const c_char;
    create: fn() -> Ptr;
    initialize: fn(Ptr) -> c_int;
    terminate_destroy: fn(Ptr);
    set_option_string: fn(Ptr, *const c_char, *const c_char) -> c_int;
    set_property_async: fn(Ptr, u64, *const c_char, c_int, Ptr) -> c_int;
    command_async: fn(Ptr, u64, *const *const c_char) -> c_int;
    observe_property: fn(Ptr, u64, *const c_char, c_int) -> c_int;
    request_log_messages: fn(Ptr, *const c_char) -> c_int;
    wait_event: fn(Ptr, f64) -> *mut MpvEvent;
    wakeup: fn(Ptr);
    render_context_create: fn(*mut Ptr, Ptr, *mut RenderParam) -> c_int;
    render_context_set_update_callback: fn(Ptr, unsafe extern "C" fn(Ptr), Ptr);
    render_context_update: fn(Ptr) -> u64;
    render_context_render: fn(Ptr, *mut RenderParam) -> c_int;
    render_context_free: fn(Ptr);
}

struct Mpv {
    api: Api,
    version: String,
    subtitle_scale: f32,
    _library: Library,
}

fn libraries() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let names: &[&str] = if cfg!(target_os = "macos") {
        &["libmpv.2.dylib", "libmpv.dylib"]
    } else if cfg!(windows) {
        &["libmpv-2.dll", "mpv-2.dll"]
    } else {
        &["libmpv.so.2"]
    };
    let mut folders: Vec<PathBuf> = std::env::var_os("LUMEN_MPV_DIR").map(PathBuf::from).into_iter().collect();
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.canonicalize().ok()).and_then(|e| e.parent().map(PathBuf::from)) {
        folders.push(if cfg!(target_os = "macos") { dir.join("../Frameworks/mpv") } else { dir });
    }
    if cfg!(target_os = "macos") {
        folders.extend(["/opt/homebrew/lib", "/opt/homebrew/opt/mpv/lib", "/opt/local/lib", "/usr/local/lib"].map(PathBuf::from));
    } else if cfg!(windows) {
        for var in ["ProgramFiles", "ProgramW6432"] {
            folders.extend(std::env::var_os(var).map(|d| PathBuf::from(d).join("mpv")));
        }
        // Folders on PATH, where scoop and chocolatey put it.
        folders.extend(std::env::var_os("PATH").iter().flat_map(std::env::split_paths));
    }
    for folder in folders {
        paths.extend(names.iter().map(|n| folder.join(n)).filter(|p| p.exists()));
    }
    if cfg!(target_os = "linux") {
        paths.extend(names.iter().map(PathBuf::from));
    }
    paths
}

pub struct MpvEngine {
    mpv: Arc<Mpv>,
}

impl MpvEngine {
    pub fn load(subtitle_scale: f32) -> Result<Self, EngineProblem> {
        let mut problem = EngineProblem::NotFound;
        for path in libraries() {
            let name = path.display().to_string();
            let loaded = unsafe { Library::new(&path) }.and_then(|library| {
                let api = unsafe { Api::load(&library) }?;
                Ok((library, api))
            });
            match loaded {
                Ok((library, api)) => {
                    let api_version = unsafe { (api.client_api_version)() };
                    let version = format!("API {}.{}", api_version >> 16, api_version & 0xffff);
                    if api_version >> 16 != 2 {
                        problem = EngineProblem::UnsupportedVersion { version };
                        continue;
                    }
                    return Ok(Self { mpv: Arc::new(Mpv { api, version, subtitle_scale, _library: library }) });
                }
                Err(e) => {
                    let reason = error_chain(&e);
                    if !(path.components().count() == 1 && reason.contains("No such file")) {
                        problem = EngineProblem::from_load_error(&name, &reason);
                    }
                }
            }
        }
        Err(problem)
    }
}

impl Engine for MpvEngine {
    fn kind(&self) -> EngineKind {
        EngineKind::Mpv
    }

    fn version(&self) -> String {
        self.mpv.version.clone()
    }

    fn open(&self, request: &OpenRequest, sink: Arc<FrameSink>) -> Result<Box<dyn Playback>, String> {
        let api = &self.mpv.api;
        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return Err("mpv_create failed".into());
        }
        let handle = Handle(handle);
        let set = |name: &str, value: &str| {
            let (n, v) = (CString::new(name).unwrap(), CString::new(value).unwrap_or_default());
            let code = unsafe { (api.set_option_string)(handle.0, n.as_ptr(), v.as_ptr()) };
            if code < 0 {
                log::debug!("mpv does not know the option {name}");
            }
        };
        for (name, value) in [
            ("config", "no"),
            ("terminal", "no"),
            ("ytdl", "no"),
            ("load-scripts", "no"),
            ("osc", "no"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("idle", "yes"),
            ("cache", "yes"),
            // Otherwise a jump starts up to ten seconds early to find the line that is on screen, which has to be downloaded.
            ("demuxer-mkv-subtitle-preroll", "no"),
            ("demuxer-max-bytes", "128MiB"),
            ("demuxer-max-back-bytes", "32MiB"),
            ("audio-client-name", "Lumen"),
            ("user-agent", concat!("Lumen/", env!("CARGO_PKG_VERSION"))),
        ] {
            set(name, value);
        }
        set("vo", if request.video.is_some() { "libmpv" } else { "null" });
        set("vid", if request.video.is_some() { "auto" } else { "no" });
        set("hwdec", if request.hardware_decoding { "auto-copy" } else { "no" });
        set("volume", &request.volume.to_string());
        set("mute", if request.muted { "yes" } else { "no" });
        set("speed", &request.rate.to_string());
        set("sub-scale", &self.mpv.subtitle_scale.to_string());
        if request.start_ms > 0 {
            set("start", &format!("{:.3}", request.start_ms as f64 / 1000.0));
        }
        if request.video.is_some_and(|v| v.transfer != Transfer::Sdr) {
            // Our renderer does the HDR tone mapping, so tell mpv the picture is plain SDR and it leaves it alone.
            set("vf", "format=convert=no:gamma=bt.1886:primaries=bt.709");
        }

        let destroy = |message: String| {
            unsafe { (api.terminate_destroy)(handle.0) };
            Err(message)
        };
        let code = unsafe { (api.initialize)(handle.0) };
        if code < 0 {
            return destroy(format!("mpv did not start: {}", unsafe { text((api.error_string)(code)) }));
        }
        unsafe { (api.request_log_messages)(handle.0, c"error".as_ptr()) };
        for (id, name, format) in PROPERTIES {
            let name = CString::new(*name).unwrap();
            unsafe { (api.observe_property)(handle.0, *id, name.as_ptr(), *format) };
        }

        let state = Arc::new(State::default());
        let mut threads = Vec::new();
        if request.video.is_some() {
            let mut context = std::ptr::null_mut();
            let mut params = [
                RenderParam { kind: RENDER_API_TYPE, data: c"sw".as_ptr() as Ptr },
                RenderParam { kind: 0, data: std::ptr::null_mut() },
            ];
            let code = unsafe { (api.render_context_create)(&mut context, handle.0, params.as_mut_ptr()) };
            if code < 0 {
                return destroy(format!("mpv has no picture output: {}", unsafe { text((api.error_string)(code)) }));
            }
            unsafe { (api.render_context_set_update_callback)(context, on_update, &*state as *const State as Ptr) };
            let (mpv, state, context) = (self.mpv.clone(), state.clone(), Handle(context));
            threads.push(std::thread::spawn(move || render_loop(&mpv.api, context, &state, &sink)));
        }
        let (mpv, events, own) = (self.mpv.clone(), state.clone(), handle);
        threads.push(std::thread::spawn(move || event_loop(&mpv.api, own, &events)));

        let playback = MpvPlayback { mpv: self.mpv.clone(), handle, state, threads };
        playback.command(&["loadfile", &request.url]);
        Ok(Box::new(playback))
    }
}

#[derive(Clone, Copy)]
struct Handle(Ptr);
unsafe impl Send for Handle {}

const PROPERTIES: &[(u64, &str, c_int)] = &[
    (1, "time-pos", FORMAT_DOUBLE),
    (2, "duration", FORMAT_DOUBLE),
    (3, "pause", FORMAT_FLAG),
    (4, "paused-for-cache", FORMAT_FLAG),
    (5, "track-list", FORMAT_STRING),
    (6, "dwidth", FORMAT_DOUBLE),
    (7, "dheight", FORMAT_DOUBLE),
];

#[derive(Default)]
struct State {
    values: Mutex<Values>,
    /// Set when mpv has something new to draw.
    pending: Mutex<bool>,
    wake: Condvar,
    quit: AtomicBool,
}

#[derive(Default)]
struct Values {
    loaded: bool,
    ended: Option<Phase>,
    time: f64,
    duration: f64,
    paused: bool,
    buffering: bool,
    size: (f64, f64),
    tracks: Vec<(TrackKind, Track)>,
    errors: Vec<String>,
}

unsafe extern "C" fn on_update(data: Ptr) {
    let state = unsafe { &*(data as *const State) };
    *state.pending.lock().unwrap() = true;
    state.wake.notify_one();
}

/// Draws each new picture into memory at the size it is shown at (never larger than the video).
fn render_loop(api: &Api, context: Handle, state: &State, sink: &FrameSink) {
    loop {
        {
            let mut pending = state.pending.lock().unwrap();
            while !*pending && !state.quit.load(Ordering::Relaxed) {
                pending = state.wake.wait(pending).unwrap();
            }
            *pending = false;
        }
        if state.quit.load(Ordering::Relaxed) {
            break;
        }
        if unsafe { (api.render_context_update)(context.0) } & UPDATE_FRAME == 0 {
            continue;
        }
        let (width, height) = state.values.lock().unwrap().size;
        // Until the size is known there is nothing to show, but mpv waits for the picture to be taken.
        let (width, height) = if width < 1.0 || height < 1.0 { (16.0, 16.0) } else { (width, height) };
        let limit = match sink.target_height() {
            0 => 1080.0,
            h => f64::from(h),
        };
        let scale = (limit / height).min(1.0);
        let layout = PictureLayout::new(PixelFormat::Rgbx, ((width * scale) as u32).max(16), ((height * scale) as u32).max(16));
        let buffer = sink.buffer(layout.size());
        let mut size = [layout.width as c_int, layout.height as c_int];
        let mut stride = layout.pitches[0];
        let mut params = [
            RenderParam { kind: RENDER_SW_SIZE, data: size.as_mut_ptr().cast() },
            RenderParam { kind: RENDER_SW_FORMAT, data: c"rgb0".as_ptr() as Ptr },
            RenderParam { kind: RENDER_SW_STRIDE, data: (&raw mut stride).cast() },
            RenderParam { kind: RENDER_SW_POINTER, data: buffer.as_ptr().cast() },
            RenderParam { kind: 0, data: std::ptr::null_mut() },
        ];
        let code = unsafe { (api.render_context_render)(context.0, params.as_mut_ptr()) };
        if code >= 0 && layout.width > 16 {
            sink.publish(Frame { layout, buffer });
        }
    }
    unsafe { (api.render_context_free)(context.0) };
}

fn event_loop(api: &Api, handle: Handle, state: &State) {
    while !state.quit.load(Ordering::Relaxed) {
        let event = unsafe { &*(api.wait_event)(handle.0, 1.0) };
        match event.id {
            EVENT_SHUTDOWN => break,
            EVENT_FILE_LOADED => state.values.lock().unwrap().loaded = true,
            EVENT_LOG => {
                let message = unsafe { &*(event.data as *const MpvLog) };
                let line = redact(unsafe { format!("{}: {}", text(message.prefix), text(message.text)) }.trim());
                log::warn!("mpv: {line}");
                let mut values = state.values.lock().unwrap();
                if values.errors.len() < 6 {
                    values.errors.push(line);
                }
            }
            EVENT_END_FILE => {
                let end = unsafe { &*(event.data as *const MpvEndFile) };
                let mut values = state.values.lock().unwrap();
                values.ended = match end.reason {
                    END_EOF => Some(Phase::Ended),
                    END_ERROR => {
                        let mut reason = unsafe { text((api.error_string)(end.error)) };
                        for error in &values.errors {
                            reason = format!("{reason}; {error}");
                        }
                        Some(Phase::Failed(reason))
                    }
                    _ => values.ended.take(),
                };
            }
            EVENT_PROPERTY => {
                let property = unsafe { &*(event.data as *const MpvProperty) };
                let mut values = state.values.lock().unwrap();
                unsafe {
                    match (event.userdata, property.format) {
                        (1, FORMAT_DOUBLE) => values.time = *(property.data as *const f64),
                        (2, FORMAT_DOUBLE) => values.duration = *(property.data as *const f64),
                        (3, FORMAT_FLAG) => values.paused = *(property.data as *const c_int) != 0,
                        (4, FORMAT_FLAG) => values.buffering = *(property.data as *const c_int) != 0,
                        (5, FORMAT_STRING) => values.tracks = parse_tracks(&text(*(property.data as *const *const c_char))),
                        (6, FORMAT_DOUBLE) => values.size.0 = *(property.data as *const f64),
                        (7, FORMAT_DOUBLE) => values.size.1 = *(property.data as *const f64),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

fn parse_tracks(json: &str) -> Vec<(TrackKind, Track)> {
    let list: Vec<serde_json::Value> = serde_json::from_str(json).unwrap_or_default();
    list.iter()
        .filter_map(|t| {
            let kind = match t["type"].as_str()? {
                "audio" => TrackKind::Audio,
                "sub" => TrackKind::Subtitle,
                _ => return None,
            };
            let name = t["title"].as_str().or(t["lang"].as_str()).unwrap_or("Track").to_string();
            Some((kind, Track { id: t["id"].as_i64()?, name }))
        })
        .collect()
}

struct MpvPlayback {
    mpv: Arc<Mpv>,
    handle: Handle,
    state: Arc<State>,
    threads: Vec<JoinHandle<()>>,
}

impl MpvPlayback {
    fn command(&self, args: &[&str]) {
        let args: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap_or_default()).collect();
        let mut pointers: Vec<*const c_char> = args.iter().map(|a| a.as_ptr()).collect();
        pointers.push(std::ptr::null());
        unsafe { (self.mpv.api.command_async)(self.handle.0, 0, pointers.as_ptr()) };
    }

    fn set(&self, name: &str, value: &str) {
        let (name, value) = (CString::new(name).unwrap(), CString::new(value).unwrap_or_default());
        let mut pointer = value.as_ptr();
        // mpv copies the value before returning.
        unsafe { (self.mpv.api.set_property_async)(self.handle.0, 0, name.as_ptr(), FORMAT_STRING, (&raw mut pointer).cast()) };
    }
}

impl Drop for MpvPlayback {
    fn drop(&mut self) {
        self.state.quit.store(true, Ordering::Relaxed);
        {
            let _pending = self.state.pending.lock().unwrap();
            self.state.wake.notify_all();
        }
        unsafe { (self.mpv.api.wakeup)(self.handle.0) };
        let (mpv, handle, state, threads) = (self.mpv.clone(), self.handle, self.state.clone(), std::mem::take(&mut self.threads));
        // The render thread frees its context, which has to happen before the player goes away.
        std::thread::spawn(move || {
            let handle = handle;
            for thread in threads {
                let _ = thread.join();
            }
            unsafe { (mpv.api.terminate_destroy)(handle.0) };
            drop(state);
        });
    }
}

impl Playback for MpvPlayback {
    fn phase(&self) -> Phase {
        let values = self.state.values.lock().unwrap();
        match &values.ended {
            Some(phase) => phase.clone(),
            None if !values.loaded => Phase::Opening,
            None if values.paused => Phase::Paused,
            None => Phase::Playing,
        }
    }

    fn time_ms(&self) -> i64 {
        (self.state.values.lock().unwrap().time * 1000.0).max(0.0) as i64
    }

    fn length_ms(&self) -> i64 {
        (self.state.values.lock().unwrap().duration * 1000.0) as i64
    }

    fn buffering(&self) -> bool {
        self.state.values.lock().unwrap().buffering
    }

    fn set_paused(&self, paused: bool) {
        self.set("pause", if paused { "yes" } else { "no" });
    }

    fn seek(&self, ms: i64) {
        self.command(&["seek", &format!("{:.3}", ms.max(0) as f64 / 1000.0), "absolute"]);
    }

    fn set_volume(&self, percent: u32, muted: bool) {
        self.set("volume", &percent.to_string());
        self.set("mute", if muted { "yes" } else { "no" });
    }

    fn set_rate(&self, rate: f32) {
        self.set("speed", &rate.to_string());
    }

    fn tracks(&self, kind: TrackKind) -> Vec<Track> {
        let values = self.state.values.lock().unwrap();
        values.tracks.iter().filter(|(k, _)| *k == kind).map(|(_, t)| t.clone()).collect()
    }

    fn set_track(&self, kind: TrackKind, id: Option<i64>) {
        let name = if kind == TrackKind::Audio { "aid" } else { "sid" };
        self.set(name, &id.map_or("no".to_string(), |i| i.to_string()));
        if id.is_some() {
            // To fill in the new track mpv goes back in the file and downloads what it already had once more, which takes
            // long for a large film. A jump to where we are makes it start from here.
            self.command(&["seek", "0", "relative+exact"]);
        }
    }

    fn add_subtitle(&self, url: &str) {
        self.command(&["sub-add", url, "select"]);
    }

    fn set_subtitle_delay(&self, ms: i64) {
        self.set("sub-delay", &(ms as f64 / 1000.0).to_string());
    }

    fn set_audio_delay(&self, ms: i64) {
        self.set("audio-delay", &(ms as f64 / 1000.0).to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_track_list() {
        let json = r#"[{"id":1,"type":"video"},{"id":1,"type":"audio","lang":"eng"},{"id":1,"type":"sub","title":"Signs"},{"id":2,"type":"sub"}]"#;
        let tracks = parse_tracks(json);
        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks[0], (TrackKind::Audio, Track { id: 1, name: "eng".into() }));
        assert_eq!(tracks[2].1.name, "Track");
        assert!(parse_tracks("nonsense").is_empty());
    }
}
