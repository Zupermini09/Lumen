//! `lumen --probe <file or address>`: plays a few seconds without a window and says how it went. Used by CI on every
//! system to prove that the players load and deliver pictures.
//!
//! Options: --engine vlc|mpv, --software, --hdr, --start <ms>, --seconds <n>
//!          --relay  read through Lumen's own relay, --ready also after giving it time to prepare
//!          --screenshot <file.png>  play in a window and save what it shows
//!
//! `lumen --screenshot <file.png>` alone does that with the normal window.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::player::{EngineKind, Engines, FrameSink, OpenRequest, Phase, TrackKind, Transfer, VideoHint, render};

pub fn run() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let target = value("--probe")?;
    let has = |name: &str| args.iter().any(|a| a == name);
    let url = if target.contains("://") {
        target
    } else {
        let path = std::fs::canonicalize(&target).map(|p| p.display().to_string()).unwrap_or(target);
        let path = path.trim_start_matches(r"\\?\").replace('\\', "/");
        format!("file:///{}", path.trim_start_matches('/'))
    };
    let kind = if value("--engine").as_deref() == Some("mpv") { EngineKind::Mpv } else { EngineKind::Vlc };
    let engine = match Engines::default().get(kind, 1.0) {
        Ok(engine) => engine,
        Err(problem) => {
            println!("{} {}\n({})", problem.summary(kind), problem.advice(kind), problem.technical());
            return Some(2);
        }
    };
    println!("{} {}", engine.kind().name(), engine.version());
    let sink = Arc::new(FrameSink::new(|| {}));
    // The real size, as the server would tell it: decoders round up to whole blocks.
    let size = value("--size").and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))));
    let (width, height) = size.unwrap_or_default();
    let relay = (has("--relay") || has("--ready")).then(lumen_core::relay::Relay::start);
    let url = relay.as_ref().map_or(url.clone(), |r| r.address(&url));
    if has("--ready") {
        std::thread::sleep(Duration::from_secs(2));
    }
    let transfer = if has("--hdr") { Transfer::Pq } else { Transfer::Sdr };
    let request = OpenRequest {
        url,
        start_ms: value("--start").and_then(|s| s.parse().ok()).unwrap_or(0),
        video: Some(VideoHint { width, height, ten_bit: has("--hdr"), transfer, ..Default::default() }),
        hardware_decoding: !has("--software"),
        volume: 50,
        muted: false,
        rate: 1.0,
    };
    let hint = request.video.unwrap_or_default();
    let begin = Instant::now();
    let playback = match engine.open(&request, sink.clone()) {
        Ok(playback) => playback,
        Err(reason) => {
            println!("did not open: {reason}");
            return Some(3);
        }
    };
    if let Some(file) = value("--screenshot") {
        return Some(if window(file.into(), sink, hint) { 0 } else { 6 });
    }
    let seconds = value("--seconds").and_then(|s| s.parse().ok()).unwrap_or(4);
    let deadline = Instant::now() + Duration::from_secs(40);
    let mut first = None;
    let mut layout = None;
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
        if let Some(frame) = sink.take() {
            first.get_or_insert_with(Instant::now);
            layout = Some(frame.layout);
            sink.recycle(frame.buffer);
        }
        match playback.phase() {
            Phase::Failed(reason) => {
                println!("failed: {reason}");
                return Some(4);
            }
            Phase::Ended => break,
            _ => {}
        }
        if first.is_some_and(|f| f.elapsed() > Duration::from_secs(seconds)) {
            break;
        }
    }
    let audio = playback.tracks(TrackKind::Audio);
    let subtitles = playback.tracks(TrackKind::Subtitle);
    println!("first picture after {:?}, {} pictures, {layout:?}", first.map(|f| f - begin), sink.count());
    println!("time {} of {} ms, sound tracks {audio:?}, {} subtitles", playback.time_ms(), playback.length_ms(), subtitles.len());
    drop(playback);
    std::thread::sleep(Duration::from_millis(500));
    Some(if sink.count() > 10 { 0 } else { 5 })
}

/// Saves what the window shows after a few seconds, then closes it.
pub struct Screenshot {
    file: PathBuf,
    begin: Instant,
    after: Duration,
    asked: bool,
}

impl Screenshot {
    /// From the command line.
    pub fn wanted() -> Option<Self> {
        let mut args = std::env::args().skip_while(|a| a != "--screenshot").skip(1);
        args.next().map(|file| Self::new(file.into()))
    }

    fn new(file: PathBuf) -> Self {
        let seconds = std::env::args().skip_while(|a| a != "--seconds").nth(1).and_then(|s| s.parse().ok()).unwrap_or(3);
        Self { file, begin: Instant::now(), after: Duration::from_secs(seconds), asked: false }
    }

    pub fn update(&mut self, ctx: &egui::Context) {
        ctx.request_repaint_after(Duration::from_millis(100));
        if !self.asked && self.begin.elapsed() > self.after {
            self.asked = true;
            let (file, closing) = (self.file.clone(), ctx.clone());
            ctx.request_screenshot(move |shot| {
                let [w, h] = shot.resolution();
                let bytes: Vec<u8> = shot.pixels().iter().flat_map(|p| p.to_array()).collect();
                match image::save_buffer(&file, &bytes, w as u32, h as u32, image::ColorType::Rgba8) {
                    Ok(()) => println!("saved {}", file.display()),
                    Err(e) => println!("not saved: {e}"),
                }
                closing.send_viewport_cmd(egui::ViewportCommand::Close);
                closing.request_repaint();
            });
        }
    }
}

struct VideoWindow {
    sink: Arc<FrameSink>,
    hint: VideoHint,
    shot: Screenshot,
    opened: Instant,
}

impl eframe::App for VideoWindow {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0.0, egui::Color32::BLACK);
        render::paint(ui.painter(), area, &self.sink, self.hint, 16.0 / 9.0);
        if self.sink.count() == 0 && self.opened.elapsed() < Duration::from_secs(30) {
            // The picture is what counts, so wait for the first one.
            self.shot.begin = Instant::now();
        }
        self.shot.update(ui.ctx());
        ui.ctx().request_repaint();
    }
}

fn window(file: PathBuf, sink: Arc<FrameSink>, hint: VideoHint) -> bool {
    let app = VideoWindow { sink, hint, shot: Screenshot::new(file.clone()), opened: Instant::now() };
    let _ = std::fs::remove_file(&file);
    let result = eframe::run_native(
        "Lumen test",
        eframe::NativeOptions::default(),
        Box::new(move |cc| {
            let state = cc.wgpu_render_state.as_ref().ok_or("no graphics")?;
            println!("graphics: {} ({:?})", state.adapter.get_info().name, state.adapter.get_info().backend);
            state.renderer.write().callback_resources.insert(render::VideoRenderer::new(&state.device, state.target_format));
            Ok(Box::new(app))
        }),
    );
    if let Err(e) = &result {
        println!("no window: {e}");
    }
    result.is_ok() && file.exists()
}
