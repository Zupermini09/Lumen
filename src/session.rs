//! One playback, from pressing Play to the credits: picks an engine, notices when it does not work, moves on to the
//! next one, and explains itself when nothing is left to try. Independent of the user interface.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use crate::config::{Settings, SubtitleMode};
use crate::jellyfin::playback::{LiveStream, Plan, PlanError, PlanRequest, Report, ReportKind, Reporter};
use crate::jellyfin::{ApiError, Client, Item, MediaSource, Segment, Stream, TICKS_PER_MS};
use crate::player::{EngineKind, EngineProblem, Engines, FrameSink, OpenRequest, Phase, Playback, TrackKind};

/// Why VLC gave up on a video that did play.
const TOO_SLOW: &str = "too heavy for this computer";
/// Opening a large file over a slow line takes a while; a player that hangs takes forever.
const START_LIMIT: Duration = Duration::from_secs(40);
/// Sound but no picture for this long means the picture is not coming.
const PICTURE_LIMIT: Duration = Duration::from_secs(8);
/// The same while the server converts, which takes it a while to begin.
const CONVERTED_PICTURE_LIMIT: Duration = Duration::from_secs(25);
/// Waiting for the network this long, jumps aside, means the connection is too slow for the video.
const STALL_LIMIT: Duration = Duration::from_secs(10);
/// Filling up after a jump is normal.
const AFTER_JUMP: Duration = Duration::from_secs(15);
const REPORT_EVERY: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub engine: EngineKind,
    pub hardware: bool,
    pub convert: bool,
}

/// Everything to try, best first.
fn steps(order: &[EngineKind], hardware: bool, video: bool) -> Vec<Step> {
    let mut steps: Vec<Step> = order.iter().map(|&engine| Step { engine, hardware, convert: false }).collect();
    if video {
        steps.extend(order.iter().map(|&engine| Step { engine, hardware, convert: true }));
    }
    steps
}

/// The page shown when a video cannot be played, in plain language.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub title: String,
    pub message: String,
    pub engines: Vec<EngineAdvice>,
    /// For bug reports.
    pub details: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EngineAdvice {
    pub engine: EngineKind,
    pub problem: String,
    pub advice: String,
}

#[derive(Clone, Debug)]
enum Trouble {
    Engine(EngineProblem),
    Playback(String),
}

type History = Vec<(Step, Trouble)>;

fn explain(history: &History, item: &str) -> Failure {
    let details = history
        .iter()
        .map(|(step, trouble)| {
            let what = match trouble {
                Trouble::Engine(p) => p.technical(),
                Trouble::Playback(reason) => reason.clone(),
            };
            let how = match (step.convert, step.hardware) {
                (true, _) => "converted by the server",
                (false, true) => "original file",
                (false, false) => "original file, software decoding",
            };
            format!("{} ({how}): {what}", step.engine.name())
        })
        .collect::<Vec<_>>()
        .join("\n");
    let mut engines: Vec<EngineAdvice> = Vec::new();
    for (step, trouble) in history {
        if let Trouble::Engine(problem) = trouble
            && !engines.iter().any(|e| e.engine == step.engine)
        {
            engines.push(EngineAdvice { engine: step.engine, problem: problem.summary(step.engine), advice: problem.advice(step.engine) });
        }
    }
    let mut tried: Vec<&str> = Vec::new();
    for (step, trouble) in history {
        if matches!(trouble, Trouble::Playback(_)) && !tried.contains(&step.engine.name()) {
            tried.push(step.engine.name());
        }
    }
    let converted = history.iter().any(|(s, t)| s.convert && matches!(t, Trouble::Playback(_)));
    if tried.is_empty() {
        let message = if engines.len() > 1 {
            "Lumen plays your videos with VLC, and with mpv if VLC does not work. Right now it can use neither. Fix one of them and press Try again; VLC is the easiest."
        } else {
            "Lumen could not start the video player it needs. Fix it as described below and press Try again."
        };
        return Failure { title: "Lumen needs a video player".into(), message: message.into(), engines, details };
    }
    let mut message = format!("Lumen tried to play it with {}", tried.join(" and with "));
    if converted {
        message += ", and also asked your server to convert it";
    }
    message += ". Nothing worked. The file may be damaged, or the connection to your server may be too unstable. Try another video: if that one plays, the problem is this file.";
    // A missing backup is worth mentioning only after the main player failed on the file.
    Failure { title: format!("\"{item}\" would not play"), message, engines, details }
}

/// For a channel there is no file to blame, and other things to try.
fn explain_channel(history: &History, channel: &str) -> Failure {
    let failure = explain(history, channel);
    if !history.iter().any(|(_, t)| matches!(t, Trouble::Playback(_))) {
        return failure;
    }
    Failure { title: format!("No picture from {channel}"), message: NO_PICTURE.into(), engines: Vec::new(), ..failure }
}

const NO_PICTURE: &str = "Your server tuned in, but the channel sent nothing that can be shown. It may be off the air, or your TV provider may not allow another channel at the same time. Try again in a moment, or pick another channel.";

fn pixels(source: &MediaSource) -> Option<u64> {
    let video = source.video()?;
    Some(u64::from(video.width?) * u64::from(video.height?))
}

/// On a Mac, VLC cannot draw subtitles on pictures that the graphics chip decoded.
fn loses_subtitles(step: Step) -> bool {
    cfg!(target_os = "macos") && step.engine == EngineKind::Vlc && step.hardware && !step.convert
}

/// What the background worker found.
enum Outcome {
    Opened(Box<Opened>),
    /// The server refused; no engine can change that.
    Server(PlanError),
    Exhausted,
}

struct Opened {
    playback: Box<dyn Playback>,
    plan: Plan,
    sink: Arc<FrameSink>,
    step: Step,
    audio: Option<i32>,
    subtitle: Option<i32>,
}

struct Work {
    outcome: Outcome,
    live_stream: Option<Arc<LiveStream>>,
    history: History,
    remaining: Vec<Step>,
}

struct Running {
    opened: Opened,
    since: Instant,
    /// The first picture (or sound) arrived.
    started: Option<Instant>,
    playing_since: Option<Instant>,
    tracks_set: bool,
    /// Subtitle files handed to the player, in order.
    added: Vec<i32>,
}

// There is only ever one of these.
#[allow(clippy::large_enum_variant)]
enum Stage {
    Working(Receiver<Work>),
    Running(Running),
    Finished,
    Failed(Failure),
}

/// Which version and tracks the viewer picked, before or during playback; None: go by the settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picks {
    pub source: Option<String>,
    pub audio: Option<i32>,
    pub subtitle: Option<Option<i32>>,
}

pub struct Session {
    pub item: Item,
    /// A television channel: no beginning, no end, nothing to skip to.
    pub live: bool,
    live_stream: Option<Arc<LiveStream>>,
    /// Paused since, and how far behind the broadcast earlier pauses have put us.
    paused_at: Option<Instant>,
    behind: Duration,
    client: Client,
    engines: Arc<Engines>,
    settings: Settings,
    wake: Arc<dyn Fn() + Send + Sync>,
    reporter: Arc<Reporter>,
    stage: Stage,
    history: History,
    remaining: Vec<Step>,
    picks: Picks,
    max_bitrate: Option<i64>,
    /// Where to start, and where to pick up again after a change of engine.
    position_ms: i64,
    length_ms: i64,
    seek_target: Option<(i64, Instant)>,
    /// When playback last jumped or changed tracks.
    jumped: Instant,
    /// How long it has stood still for the network, and when that was last added to.
    stalled: Duration,
    stall_seen: Option<Instant>,
    paused: bool,
    pub volume: u32,
    pub muted: bool,
    pub rate: f32,
    pub subtitle_delay_ms: i64,
    pub audio_delay_ms: i64,
    reported: Option<Instant>,
    announced: bool,
    /// Once is enough to hear that VLC does not work.
    told_backup: bool,
    reconnects: u32,
    pub segments: Vec<Segment>,
    segments_loading: Option<Receiver<Vec<Segment>>>,
    notice: Option<(String, Instant)>,
}

impl Session {
    pub fn new(client: Client, engines: Arc<Engines>, reporter: Arc<Reporter>, settings: &Settings, (item, start_ms, picks): (Item, i64, Picks), wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (send, segments_loading) = channel();
        let live = item.is_channel();
        if !live {
            let (segment_client, id) = (client.clone(), item.id.clone());
            std::thread::spawn(move || send.send(segment_client.segments(&id)));
        }
        let mut session = Self {
            live,
            live_stream: None,
            paused_at: None,
            behind: Duration::ZERO,
            length_ms: if live { 0 } else { item.runtime_ms() },
            item,
            client,
            engines,
            settings: settings.clone(),
            wake: Arc::new(wake),
            reporter,
            stage: Stage::Finished,
            history: Vec::new(),
            remaining: Vec::new(),
            picks,
            max_bitrate: settings.max_bitrate,
            position_ms: start_ms,
            seek_target: None,
            jumped: Instant::now(),
            stalled: Duration::ZERO,
            stall_seen: None,
            paused: false,
            volume: settings.volume,
            muted: false,
            rate: 1.0,
            subtitle_delay_ms: 0,
            audio_delay_ms: 0,
            reported: None,
            announced: false,
            told_backup: false,
            reconnects: 0,
            segments: Vec::new(),
            segments_loading: Some(segments_loading),
            notice: None,
        };
        session.start_over();
        session
    }

    /// Try everything from the top, at the current position.
    pub fn start_over(&mut self) {
        self.remaining = steps(self.settings.engine.order(), self.settings.hardware_decoding, !self.item.is_audio());
        self.history.clear();
        self.open_next();
    }

    fn open_next(&mut self) {
        let (send, receive) = channel();
        let (client, engines, settings, wake) = (self.client.clone(), self.engines.clone(), self.settings.clone(), self.wake.clone());
        let (mut remaining, mut history) = (std::mem::take(&mut self.remaining), std::mem::take(&mut self.history));
        let request = PlanRequest { item_id: self.item.id.clone(), audio_only: self.item.is_audio(), max_bitrate: self.max_bitrate, source_id: self.picks.source.clone(), live: self.live, ..Default::default() };
        let open = OpenRequest { start_ms: if self.live { 0 } else { self.position_ms }, volume: self.volume, muted: self.muted, rate: self.rate, ..Default::default() };
        let picks = self.picks.clone();
        let (reporter, mut live_stream) = (self.reporter.clone(), self.live_stream.take());
        self.behind = Duration::ZERO;
        self.stage = Stage::Working(receive);
        std::thread::spawn(move || {
            let outcome = work(&client, &engines, &settings, &wake, (&reporter, &mut live_stream), request, open, picks, &mut remaining, &mut history);
            let _ = send.send(Work { outcome, live_stream, history, remaining });
            wake();
        });
    }

    /// Moves things along; call it every frame.
    pub fn tick(&mut self) {
        if let Some(receiver) = &self.segments_loading {
            match receiver.try_recv() {
                Ok(segments) => {
                    self.segments = segments;
                    self.segments_loading = None;
                }
                Err(TryRecvError::Disconnected) => self.segments_loading = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        match &mut self.stage {
            Stage::Working(receiver) => {
                let work = match receiver.try_recv() {
                    Ok(work) => work,
                    Err(TryRecvError::Empty) => return,
                    Err(TryRecvError::Disconnected) => {
                        self.stage = Stage::Failed(Failure {
                            title: "Something went wrong inside Lumen".into(),
                            message: "The player stopped unexpectedly. Press Try again; if it keeps happening, restart Lumen.".into(),
                            engines: Vec::new(),
                            details: "playback worker panicked".into(),
                        });
                        return;
                    }
                };
                self.history = work.history;
                self.remaining = work.remaining;
                self.live_stream = work.live_stream;
                self.stage = match work.outcome {
                    Outcome::Opened(opened) => Stage::Running(Running { opened: *opened, since: Instant::now(), started: None, playing_since: None, tracks_set: false, added: Vec::new() }),
                    Outcome::Server(error) if self.live && !matches!(error, PlanError::Api(ApiError::Unreachable(_) | ApiError::SignedOut)) => Stage::Failed(Failure {
                        title: format!("{} did not open", self.item.name),
                        message: "Your server could not tune in to the channel. It may be off the air, or your TV provider may not allow another channel at the same time. Try again in a moment, or pick another channel.".into(),
                        engines: Vec::new(),
                        details: format!("{error:?}"),
                    }),
                    Outcome::Server(error) => Stage::Failed(Failure {
                        title: "Your server could not send this video".into(),
                        message: error.to_string(),
                        engines: Vec::new(),
                        details: format!("{error:?}"),
                    }),
                    Outcome::Exhausted if self.live => Stage::Failed(explain_channel(&self.history, &self.item.name)),
                    Outcome::Exhausted => Stage::Failed(explain(&self.history, &self.item.name)),
                };
                if matches!(self.stage, Stage::Failed(_)) {
                    self.live_stream = None;
                }
            }
            Stage::Running(_) => self.watch(),
            _ => {}
        }
    }

    fn watch(&mut self) {
        let Stage::Running(run) = &mut self.stage else { return };
        let phase = run.opened.playback.phase();
        let video = !self.item.is_audio();
        let time = run.opened.playback.time_ms();

        if run.started.is_none() {
            let pictures = run.opened.sink.count() > 0;
            if phase == Phase::Playing && run.playing_since.is_none() && time > 0 {
                run.playing_since = Some(Instant::now());
            }
            if matches!(phase, Phase::Playing | Phase::Paused) && (pictures || (!video && time > 0)) {
                run.started = Some(Instant::now());
                self.on_started();
                return;
            }
            let limit = if run.opened.plan.converted { CONVERTED_PICTURE_LIMIT } else { PICTURE_LIMIT };
            let trouble = match phase {
                Phase::Failed(reason) => Some(reason),
                Phase::Ended => Some("playback ended before it began".into()),
                _ if run.playing_since.is_some_and(|t| t.elapsed() > limit) => Some("sound but no picture".into()),
                _ if run.since.elapsed() > START_LIMIT => Some(format!("nothing happened for {} seconds", START_LIMIT.as_secs())),
                _ => None,
            };
            if let Some(reason) = trouble {
                self.move_on(reason);
            }
            return;
        }

        if !run.tracks_set {
            self.set_initial_tracks();
        }
        let Stage::Running(run) = &mut self.stage else { return };
        if run.opened.playback.too_slow() && !run.opened.plan.converted && !self.remaining.is_empty() {
            // Faster than normal is no fair measure.
            if self.rate <= 1.0
                && let Some(pixels) = pixels(&run.opened.plan.source)
            {
                self.engines.too_heavy(pixels);
            }
            self.move_on(TOO_SLOW.into());
            return;
        }
        let stalling = run.opened.playback.buffering() && !self.paused && self.jumped.elapsed() > AFTER_JUMP;
        let can_convert = video && !run.opened.plan.converted;
        let before = std::mem::replace(&mut self.stall_seen, stalling.then(Instant::now));
        if let (true, Some(before)) = (stalling && self.stalled < STALL_LIMIT, before) {
            self.stalled += before.elapsed();
            if self.stalled >= STALL_LIMIT && can_convert {
                self.say("Your connection is slow for this video. A lower quality will play better.");
            }
        }
        let Stage::Running(run) = &mut self.stage else { return };
        let length = run.opened.playback.length_ms();
        if length > 0 && !self.live {
            self.length_ms = length;
        }
        if !matches!(phase, Phase::Ended | Phase::Failed(_)) {
            if let Some((target, at)) = self.seek_target
                && ((time - target).abs() < 1500 || at.elapsed() > Duration::from_secs(if run.opened.plan.converted { 20 } else { 5 }))
            {
                self.seek_target = None;
            }
            if self.seek_target.is_none() && time > 0 {
                self.position_ms = time;
            }
        }
        if run.started.is_some_and(|s| s.elapsed() > Duration::from_secs(60)) {
            self.reconnects = 0;
        }
        match phase {
            // A lost connection looks like the end of the file.
            Phase::Ended if self.length_ms > 0 && self.position_ms < self.length_ms - 30_000 && self.position_ms < self.length_ms * 97 / 100 => {
                self.reconnect("the stream ended early".into());
            }
            // Television does not end.
            Phase::Ended if self.live => self.reconnect("the broadcast stopped".into()),
            Phase::Ended => {
                self.position_ms = self.length_ms;
                self.finish();
            }
            Phase::Failed(reason) => self.reconnect(reason),
            _ => {
                if self.reported.is_none_or(|t| t.elapsed() > REPORT_EVERY) {
                    self.report(ReportKind::Progress);
                }
            }
        }
    }

    fn on_started(&mut self) {
        self.jumped = Instant::now();
        self.stalled = Duration::ZERO;
        let Stage::Running(run) = &self.stage else { return };
        let step = run.opened.step;
        let player = run.opened.playback.as_ref();
        player.set_volume(self.volume, self.muted);
        if self.paused {
            player.set_paused(true);
        }
        if self.audio_delay_ms != 0 {
            player.set_audio_delay(self.audio_delay_ms);
        }
        log::info!("playing with {} (hardware: {}, converted: {})", step.engine.name(), step.hardware, run.opened.plan.converted);
        let engine_failed = self.history.iter().any(|(s, _)| s.engine == EngineKind::Vlc);
        let slow = matches!(self.history.iter().rfind(|(s, _)| s.engine == EngineKind::Vlc), Some((_, Trouble::Playback(r))) if r == TOO_SLOW);
        if step.convert && slow {
            self.say("This video is too heavy for this computer, so your server is converting it");
        } else if step.engine == EngineKind::Mpv && slow {
            self.say("This video is too heavy for VLC on this computer, so Lumen is using mpv");
        } else if step.convert && self.live {
            self.say("Your server is converting this channel");
        } else if step.convert && !self.history.is_empty() {
            self.say("This file did not play directly, so your server is converting it");
        } else if step.engine == EngineKind::Mpv && engine_failed && !std::mem::replace(&mut self.told_backup, true) {
            self.say("VLC is not working, so Lumen is using mpv");
        }
        if !self.announced {
            self.announced = true;
            self.report(ReportKind::Start);
        }
        self.report(ReportKind::Progress);
    }

    /// The current way of playing does not work; go on with the next.
    fn move_on(&mut self, reason: String) {
        let Stage::Running(run) = &self.stage else { return };
        let step = run.opened.step;
        log::warn!("{} did not play it (hardware: {}, converted: {}): {reason}", step.engine.name(), step.hardware, step.convert);
        if step.hardware && reason.contains("no picture") {
            self.remaining.insert(0, Step { hardware: false, ..step });
        }
        self.stop_conversion();
        self.history.push((step, Trouble::Playback(reason)));
        self.open_next();
    }

    /// It was playing fine and stopped: most likely the network. Open it again where it was.
    fn reconnect(&mut self, reason: String) {
        let Stage::Running(run) = &self.stage else { return };
        let step = run.opened.step;
        self.reconnects += 1;
        if self.reconnects > 2 {
            self.stop_conversion();
            self.report(ReportKind::Stop);
            self.stage = Stage::Failed(Failure {
                title: if self.live { format!("{} stopped", self.item.name) } else { "The connection was lost".into() },
                message: if self.live { "The channel keeps breaking off. It may have gone off the air, or something else is using your TV connection. Try again, or pick another channel." } else { "Lumen kept losing the stream from your server. Check your internet connection, then press Try again to continue where you were." }.into(),
                engines: Vec::new(),
                details: format!("{}: {reason}", step.engine.name()),
            });
            self.reconnects = 0;
            self.announced = false;
            self.live_stream = None;
            return;
        }
        log::warn!("reconnecting: {reason}");
        self.say("Reconnecting…");
        self.stop_conversion();
        // What broke off is no use any more; tune in again.
        self.live_stream = None;
        self.remaining.insert(0, step);
        self.open_next();
    }

    fn set_initial_tracks(&mut self) {
        let Stage::Running(run) = &mut self.stage else { return };
        let expected = run.opened.plan.source.streams("Audio").count().min(1);
        let waited = run.started.is_some_and(|s| s.elapsed() > Duration::from_secs(3));
        if run.opened.playback.tracks(TrackKind::Audio).len() < expected && !waited {
            return;
        }
        run.tracks_set = true;
        let (audio, subtitle, converted) = (run.opened.audio, run.opened.subtitle, run.opened.plan.converted);
        // A conversion holds only the chosen sound.
        if let (Some(audio), false) = (audio, converted) {
            self.apply_audio(audio);
        }
        if converted {
            return;
        }
        self.apply_subtitle(subtitle);
        if self.subtitle_delay_ms != 0 {
            self.set_subtitle_delay(self.subtitle_delay_ms);
        }
    }

    fn apply_audio(&self, index: i32) {
        let Stage::Running(run) = &self.stage else { return };
        let position = run.opened.plan.source.streams("Audio").filter(|s| !s.is_external).position(|s| s.index == index);
        let tracks = run.opened.playback.tracks(TrackKind::Audio);
        if let Some(track) = position.and_then(|p| tracks.get(p)) {
            run.opened.playback.set_track(TrackKind::Audio, Some(track.id));
        }
    }

    fn apply_subtitle(&mut self, index: Option<i32>) {
        let Stage::Running(run) = &mut self.stage else { return };
        let plan = &run.opened.plan;
        let player = run.opened.playback.as_ref();
        let Some(stream) = index.and_then(|i| plan.source.media_streams.iter().find(|s| s.index == i)) else {
            player.set_track(TrackKind::Subtitle, None);
            return;
        };
        if stream.is_external {
            // A file next to the video.
            let embedded = plan.source.streams("Subtitle").filter(|s| !s.is_external).count();
            if let Some(at) = run.added.iter().position(|i| *i == stream.index) {
                if let Some(track) = player.tracks(TrackKind::Subtitle).get(embedded + at) {
                    player.set_track(TrackKind::Subtitle, Some(track.id));
                }
            } else if is_text(stream) {
                run.added.push(stream.index);
                player.add_subtitle(&self.client.subtitle_url(&self.item.id, &plan.source_id, stream));
            }
            return;
        }
        let position = plan.source.streams("Subtitle").filter(|s| !s.is_external).position(|s| s.index == stream.index);
        if let Some(track) = position.and_then(|p| player.tracks(TrackKind::Subtitle).get(p).cloned()) {
            player.set_track(TrackKind::Subtitle, Some(track.id));
        }
    }

    // ---- What the controls do ----

    pub fn pick_audio(&mut self, index: i32) {
        self.picks.audio = Some(index);
        let Stage::Running(run) = &mut self.stage else { return };
        run.opened.audio = Some(index);
        if run.opened.plan.converted {
            self.reopen();
        } else {
            self.apply_audio(index);
        }
    }

    pub fn pick_subtitle(&mut self, index: Option<i32>) {
        self.picks.subtitle = Some(index);
        let Stage::Running(run) = &mut self.stage else { return };
        run.opened.subtitle = index;
        // Subtitles are drawn into a conversion, so changing them means converting again.
        if run.opened.plan.converted || (index.is_some() && loses_subtitles(run.opened.step)) {
            self.reopen();
        } else {
            self.apply_subtitle(index);
        }
    }

    pub fn set_quality(&mut self, max_bitrate: Option<i64>) {
        if self.max_bitrate != max_bitrate {
            self.max_bitrate = max_bitrate;
            self.reopen();
        }
    }

    /// Not when they are part of the picture.
    pub fn can_shift_subtitles(&self) -> bool {
        matches!(&self.stage, Stage::Running(run) if !run.opened.plan.converted && run.opened.subtitle.is_some())
    }

    pub fn quality(&self) -> Option<i64> {
        self.max_bitrate
    }

    fn reopen(&mut self) {
        self.stop_conversion();
        self.start_over();
    }

    pub fn toggle_pause(&mut self) {
        self.set_paused(!self.paused);
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.jumped = Instant::now();
        self.paused = paused;
        if paused {
            self.paused_at.get_or_insert_with(Instant::now);
        } else if let Some(since) = self.paused_at.take() {
            self.behind += since.elapsed();
        }
        // While it still opens this waits for the first picture (see on_started), or that would never come.
        if let Stage::Running(run) = &self.stage
            && run.started.is_some()
        {
            run.opened.playback.set_paused(paused);
            self.report(ReportKind::Progress);
        }
    }

    /// How far behind the broadcast we are, after a pause.
    pub fn behind(&self) -> Duration {
        self.behind + self.paused_at.map_or(Duration::ZERO, |since| since.elapsed())
    }

    /// Back to what is being broadcast now.
    pub fn go_live(&mut self) {
        self.paused = false;
        self.paused_at = None;
        self.reopen();
    }

    pub fn seek(&mut self, ms: i64) {
        if self.live {
            return;
        }
        let end = if self.length_ms > 0 { self.length_ms - 1000 } else { i64::MAX };
        let target = ms.clamp(0, end.max(0));
        self.position_ms = target;
        self.jumped = Instant::now();
        if let Stage::Running(run) = &mut self.stage {
            run.opened.playback.seek(target);
            if run.started.is_none() {
                // The wait for the first picture begins anew.
                run.since = Instant::now();
                run.playing_since = None;
            }
            self.seek_target = Some((target, Instant::now()));
            self.reported = None;
        }
    }

    pub fn skip(&mut self, ms: i64) {
        self.seek(self.position_ms + ms);
    }

    pub fn set_volume(&mut self, volume: u32, muted: bool) {
        (self.volume, self.muted) = (volume.min(100), muted);
        if let Some(player) = self.player() {
            player.set_volume(self.volume, self.muted);
        }
    }

    pub fn set_rate(&mut self, rate: f32) {
        self.rate = rate;
        if let Some(player) = self.player() {
            player.set_rate(rate);
        }
    }

    pub fn set_subtitle_delay(&mut self, ms: i64) {
        self.subtitle_delay_ms = ms;
        if let Some(player) = self.player() {
            player.set_subtitle_delay(ms);
        }
    }

    pub fn set_audio_delay(&mut self, ms: i64) {
        self.audio_delay_ms = ms;
        if let Some(player) = self.player() {
            player.set_audio_delay(ms);
        }
    }

    // ---- What the screen shows ----

    fn player(&self) -> Option<&dyn Playback> {
        match &self.stage {
            Stage::Running(run) => Some(run.opened.playback.as_ref()),
            _ => None,
        }
    }

    pub fn picture(&self) -> Option<(&Arc<FrameSink>, &Plan)> {
        match &self.stage {
            Stage::Running(run) if run.started.is_some() => Some((&run.opened.sink, &run.opened.plan)),
            _ => None,
        }
    }

    pub fn source(&self) -> Option<&MediaSource> {
        match &self.stage {
            Stage::Running(run) => Some(&run.opened.plan.source),
            _ => None,
        }
    }

    pub fn failure(&self) -> Option<&Failure> {
        match &self.stage {
            Stage::Failed(failure) => Some(failure),
            _ => None,
        }
    }

    pub fn finished(&self) -> bool {
        matches!(self.stage, Stage::Finished)
    }

    /// Nothing moves on screen: opening, or waiting for the network.
    pub fn waiting(&self) -> bool {
        match &self.stage {
            Stage::Working(_) => true,
            Stage::Running(run) => run.started.is_none() || (!self.paused && (run.opened.playback.buffering() || self.seek_target.is_some_and(|(_, at)| at.elapsed() > Duration::from_millis(500)))),
            _ => false,
        }
    }

    /// Until the first picture: which player opens it, and whether the server converts it on the way.
    pub fn opening(&self) -> Option<(EngineKind, bool)> {
        match &self.stage {
            Stage::Running(run) if run.started.is_none() => Some((run.opened.step.engine, run.opened.plan.converted)),
            _ => None,
        }
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    pub fn position_ms(&self) -> i64 {
        self.position_ms
    }

    pub fn length_ms(&self) -> i64 {
        self.length_ms
    }

    pub fn audio(&self) -> Option<i32> {
        match &self.stage {
            Stage::Running(run) => run.opened.audio,
            _ => None,
        }
    }

    pub fn subtitle(&self) -> Option<i32> {
        match &self.stage {
            Stage::Running(run) => run.opened.subtitle,
            _ => None,
        }
    }

    /// What is on screen, "4K HEVC · Dolby Vision · 62 Mbit/s", and how it gets there, "DTS-HD MA 5.1 · Original file · VLC".
    pub fn how(&self) -> [String; 2] {
        let Stage::Running(run) = &self.stage else { return Default::default() };
        let source = &run.opened.plan.source;
        let video = source.video();
        let picture = [
            video.map(|v| format!("{} {}", v.resolution().unwrap_or_default(), v.codec.as_deref().unwrap_or_default().to_uppercase()).trim().to_owned()),
            video.and_then(|v| v.dynamic_range()).map(str::to_owned),
            source.bitrate.filter(|b| *b > 0).map(|b| format!("{:.0} Mbit/s", (b as f64 / 1e6).max(1.0))),
        ];
        let sound = source.streams("Audio").find(|s| Some(s.index) == self.audio()).map(|s| s.format());
        let way = if run.opened.plan.converted { "Converted by the server" } else if self.live { "Straight from the channel" } else { "Original file" };
        let way = [sound, Some(way.to_owned()), Some(run.opened.step.engine.name().to_owned())];
        let join = |parts: [Option<String>; 3]| parts.into_iter().flatten().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("    ");
        [join(picture), join(way)]
    }

    pub fn segment(&self) -> Option<&Segment> {
        let ticks = self.position_ms * TICKS_PER_MS;
        self.segments.iter().find(|s| s.kind != "Unknown" && ticks >= s.start_ticks && ticks < s.end_ticks - 1000 * TICKS_PER_MS)
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), Instant::now()));
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_ref().filter(|(_, at)| at.elapsed() < Duration::from_secs(5)).map(|(text, _)| text.as_str())
    }

    // ---- Telling the server ----

    fn report(&mut self, kind: ReportKind) {
        let Stage::Running(run) = &self.stage else { return };
        if kind != ReportKind::Start && !self.announced {
            return;
        }
        self.reported = Some(Instant::now());
        let plan = &run.opened.plan;
        self.reporter.send(Report {
            kind,
            item_id: self.item.id.clone(),
            source_id: plan.source_id.clone(),
            session_id: plan.session_id.clone(),
            position_ms: self.position_ms,
            paused: self.paused,
            converted: plan.converted,
        });
    }

    /// A conversion the player no longer reads keeps the server busy for nothing.
    fn stop_conversion(&self) {
        if let Stage::Running(run) = &self.stage
            && run.opened.plan.converted
        {
            let (client, session) = (self.client.clone(), run.opened.plan.session_id.clone());
            std::thread::spawn(move || client.stop_conversion(session.as_deref().unwrap_or("")));
        }
    }

    fn finish(&mut self) {
        self.report(ReportKind::Stop);
        self.announced = false;
        self.stage = Stage::Finished;
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.report(ReportKind::Stop);
    }
}

#[allow(clippy::too_many_arguments)]
fn work(
    client: &Client,
    engines: &Engines,
    settings: &Settings,
    wake: &Arc<dyn Fn() + Send + Sync>,
    (reporter, live_stream): (&Arc<Reporter>, &mut Option<Arc<LiveStream>>),
    request: PlanRequest,
    open: OpenRequest,
    picks: Picks,
    remaining: &mut Vec<Step>,
    history: &mut History,
) -> Outcome {
    while !remaining.is_empty() {
        let step = remaining.remove(0);
        let engine = match engines.get(step.engine, settings.subtitle_scale) {
            Ok(engine) => engine,
            Err(problem) => {
                history.push((step, Trouble::Engine(problem)));
                remaining.retain(|s| s.engine != step.engine);
                continue;
            }
        };
        if request.live && live_stream.is_none() {
            reporter.wait_until_closed();
        }
        let mut request = PlanRequest { convert: step.convert, live_stream: live_stream.as_ref().map(|s| s.id.clone()), ..request.clone() };
        let mut plan = match client.plan(&request) {
            Ok(plan) => {
                if let (true, None, Some(id)) = (request.live, &live_stream, &plan.source.live_stream_id) {
                    *live_stream = Some(Arc::new(LiveStream::new(id.clone(), reporter.clone())));
                }
                // A conversion that fails once fails again, and every try takes a while.
                if request.live && plan.converted {
                    remaining.clear();
                }
                plan
            }
            // The conversion was a last resort; the story is what happened before it.
            Err(PlanError::NoStream { .. }) if step.convert && !history.is_empty() => {
                remaining.clear();
                break;
            }
            Err(error) => return Outcome::Server(error),
        };
        // VLC showed before that it is too slow for this, so spare the viewer from seeing it again.
        if step.engine == EngineKind::Vlc && !plan.converted && !remaining.is_empty() && pixels(&plan.source).is_some_and(|p| engines.is_too_heavy(p)) {
            log::info!("skipping VLC: a video this large was too heavy for it");
            continue;
        }
        let (mut audio, mut subtitle) = choose_tracks(&plan.source, settings);
        audio = picks.audio.or(audio);
        subtitle = picks.subtitle.unwrap_or(subtitle);
        if plan.converted && !request.live {
            // The server draws subtitles into the picture: players lose track of the time when they load them next to a conversion.
            if subtitle.is_some() || (audio.is_some() && audio != plan.source.default_audio_stream_index) {
                request = PlanRequest { audio, burn_subtitle: subtitle, source_id: Some(plan.source_id.clone()), convert: true, ..request };
                plan = match client.plan(&request) {
                    Ok(plan) => plan,
                    Err(error) => return Outcome::Server(error),
                };
            }
        }
        let step = Step { hardware: step.hardware && !(subtitle.is_some() && loses_subtitles(step)), ..step };
        let wake = wake.clone();
        let sink = Arc::new(FrameSink::new(move || wake()));
        let open = OpenRequest {
            url: plan.url.clone(),
            video: (!request.audio_only).then_some(plan.hint),
            hardware_decoding: step.hardware,
            ..open.clone()
        };
        match engine.open(&open, sink.clone()) {
            Ok(playback) => return Outcome::Opened(Box::new(Opened { playback, plan, sink, step, audio, subtitle })),
            Err(reason) => {
                log::warn!("{} did not open it: {reason}", step.engine.name());
                history.push((step, Trouble::Playback(reason)));
            }
        }
    }
    Outcome::Exhausted
}

pub fn is_text(stream: &Stream) -> bool {
    let codec = stream.codec.as_deref().unwrap_or("").to_lowercase();
    stream.is_text_subtitle_stream || !["pgs", "dvd", "dvb", "xsub", "vobsub"].iter().any(|c| codec.contains(c))
}

/// Different codes for the same language.
pub fn same_language(a: &str, b: &str) -> bool {
    const GROUPS: &[&[&str]] = &[
        &["nor", "nob", "nno", "no", "nb", "nn"],
        &["eng", "en"],
        &["ger", "deu", "de"],
        &["fre", "fra", "fr"],
        &["dut", "nld", "nl"],
        &["spa", "es"],
        &["swe", "sv"],
        &["dan", "da"],
        &["fin", "fi"],
        &["ita", "it"],
        &["por", "pt"],
        &["pol", "pl"],
        &["jpn", "ja"],
        &["kor", "ko"],
        &["chi", "zho", "zh"],
        &["rus", "ru"],
        &["cze", "ces", "cs"],
        &["ice", "isl", "is"],
    ];
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    a == b || GROUPS.iter().any(|g| g.contains(&a.as_str()) && g.contains(&b.as_str()))
}

/// The sound and subtitles to start with.
pub fn choose_tracks(source: &MediaSource, settings: &Settings) -> (Option<i32>, Option<i32>) {
    let speaks = |s: &Stream, language: &str| s.language.as_deref().is_some_and(|l| same_language(l, language));
    let audio = settings
        .audio_language
        .as_deref()
        .and_then(|language| {
            let mut matching: Vec<_> = source.streams("Audio").filter(|s| speaks(s, language)).collect();
            matching.sort_by_key(|s| !s.is_default);
            matching.first().map(|s| s.index)
        })
        .or(source.default_audio_stream_index)
        .or_else(|| source.streams("Audio").next().map(|s| s.index));
    let spoken = source.streams("Audio").find(|s| Some(s.index) == audio).and_then(|s| s.language.clone());

    let wanted = settings.subtitle_language.as_deref();
    let find = |forced: bool, language: Option<&str>| {
        source.streams("Subtitle").find(|s| s.is_forced == forced && language.is_none_or(|l| speaks(s, l))).map(|s| s.index)
    };
    let subtitle = match settings.subtitle_mode {
        SubtitleMode::Off => None,
        SubtitleMode::OnlyForced => find(true, wanted.or(spoken.as_deref())),
        SubtitleMode::Always => find(false, wanted).or_else(|| find(true, wanted)),
        SubtitleMode::Automatic => match wanted {
            None => source.default_subtitle_stream_index.filter(|i| *i >= 0),
            // Subtitles in the language already spoken are only for the foreign parts.
            Some(language) if spoken.as_deref().is_some_and(|s| same_language(s, language)) => find(true, Some(language)),
            Some(language) => find(false, Some(language)).or_else(|| find(true, Some(language))),
        },
    };
    (audio, subtitle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::EngineChoice;

    fn stream(index: i32, kind: &str, language: &str, forced: bool) -> Stream {
        Stream { index, kind: kind.into(), language: Some(language.into()), is_forced: forced, codec: Some("subrip".into()), ..Default::default() }
    }

    fn film() -> MediaSource {
        MediaSource {
            media_streams: vec![
                stream(0, "Video", "eng", false),
                stream(1, "Audio", "eng", false),
                stream(2, "Audio", "nob", false),
                stream(3, "Subtitle", "eng", true),
                stream(4, "Subtitle", "eng", false),
                stream(5, "Subtitle", "nor", false),
            ],
            default_audio_stream_index: Some(1),
            default_subtitle_stream_index: Some(4),
            ..Default::default()
        }
    }

    #[test]
    fn tracks_follow_the_server_until_told_otherwise() {
        let mut settings = Settings::default();
        assert_eq!(choose_tracks(&film(), &settings), (Some(1), Some(4)));
        settings.subtitle_mode = SubtitleMode::Off;
        assert_eq!(choose_tracks(&film(), &settings), (Some(1), None));
    }

    #[test]
    fn tracks_follow_the_preferred_languages() {
        let mut settings = Settings { audio_language: Some("nor".into()), subtitle_language: Some("nor".into()), ..Default::default() };
        // Norwegian sound needs no Norwegian subtitles.
        assert_eq!(choose_tracks(&film(), &settings), (Some(2), None));
        settings.audio_language = Some("eng".into());
        assert_eq!(choose_tracks(&film(), &settings), (Some(1), Some(5)));
        settings.subtitle_language = Some("eng".into());
        assert_eq!(choose_tracks(&film(), &settings), (Some(1), Some(3)));
        settings.subtitle_mode = SubtitleMode::Always;
        assert_eq!(choose_tracks(&film(), &settings), (Some(1), Some(4)));
    }

    #[test]
    fn a_heavy_video_says_nothing_about_lighter_ones() {
        let engines = Engines::default();
        assert!(!engines.is_too_heavy(3840 * 2160));
        engines.too_heavy(3840 * 2160);
        engines.too_heavy(7680 * 4320);
        assert!(engines.is_too_heavy(3840 * 2160));
        assert!(!engines.is_too_heavy(1920 * 1080));
    }

    #[test]
    fn vlc_first_then_mpv_then_conversion() {
        let order: Vec<_> = steps(EngineChoice::Automatic.order(), true, true).iter().map(|s| (s.engine, s.convert)).collect();
        use EngineKind::{Mpv, Vlc};
        assert_eq!(order, [(Vlc, false), (Mpv, false), (Vlc, true), (Mpv, true)]);
        assert_eq!(steps(EngineChoice::Automatic.order(), true, false).len(), 2);
    }

    #[test]
    fn failure_without_players_tells_how_to_get_one() {
        let step = |engine| Step { engine, hardware: true, convert: false };
        let history = vec![
            (step(EngineKind::Vlc), Trouble::Engine(EngineProblem::NotFound)),
            (step(EngineKind::Mpv), Trouble::Engine(EngineProblem::NotFound)),
        ];
        let failure = explain(&history, "Elf");
        assert_eq!(failure.title, "Lumen needs a video player");
        assert_eq!(failure.engines.len(), 2);
        assert!(failure.engines[0].advice.contains("VLC") || failure.engines[0].advice.contains("vlc"));
    }

    #[test]
    fn failure_of_a_file_says_what_was_tried() {
        let step = |engine, convert| Step { engine, hardware: true, convert };
        let history = vec![
            (step(EngineKind::Vlc, false), Trouble::Playback("codec".into())),
            (step(EngineKind::Mpv, false), Trouble::Engine(EngineProblem::NotFound)),
            (step(EngineKind::Vlc, true), Trouble::Playback("404".into())),
        ];
        let failure = explain(&history, "Elf");
        assert!(failure.title.contains("Elf"));
        assert!(failure.message.contains("VLC") && failure.message.contains("convert"));
        assert!(!failure.message.contains("404") && failure.details.contains("404"));
    }
}
