//! Asking the server how to play something, and telling it how playback goes.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{ApiError, Client, MediaSource, PlaybackInfo, Result, Segment, Segments, Stream, TICKS_PER_MS, encode};
use crate::player::{Transfer, VideoHint};

/// Sent for "no limit": without one the server assumes a low default and refuses to send large files as they are.
const UNLIMITED: i64 = 1_000_000_000;
/// For conversions the user did not choose a quality for.
const FALLBACK_BITRATE: i64 = 20_000_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanRequest {
    pub item_id: String,
    pub audio_only: bool,
    pub source_id: Option<String>,
    pub max_bitrate: Option<i64>,
    /// Let the server convert the video even though it could send the file.
    pub convert: bool,
    pub audio: Option<i32>,
    /// A picture subtitle to draw into a converted video.
    pub burn_subtitle: Option<i32>,
    /// A television channel, which the server has to tune in to first.
    pub live: bool,
    /// The channel is open already; this is what the server calls it.
    pub live_stream: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub url: String,
    pub converted: bool,
    pub source: MediaSource,
    pub source_id: String,
    pub session_id: Option<String>,
    pub hint: VideoHint,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlanError {
    Api(ApiError),
    /// The server can neither send the file nor convert it.
    NoStream { conversion_allowed: bool },
}

impl From<ApiError> for PlanError {
    fn from(error: ApiError) -> Self {
        Self::Api(error)
    }
}

impl std::fmt::Display for PlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Api(e) => e.fmt(f),
            Self::NoStream { conversion_allowed: false } => {
                write!(f, "This video has to be converted before it can play, and the server does not allow that for your account. Ask the person who runs the server to turn on transcoding for you.")
            }
            Self::NoStream { .. } => write!(f, "The server could not find a way to send this video."),
        }
    }
}

impl Client {
    pub fn plan(&self, request: &PlanRequest) -> std::result::Result<Plan, PlanError> {
        let plan = self.plan_once(request)?;
        // Dolby Vision without an HDR10 base layer (profile 5) turns green and purple in any ordinary player.
        let bare_dolby = plan.source.video().is_some_and(|v| v.video_range_type.as_deref() == Some("DOVI"));
        if bare_dolby && !plan.converted && plan.source.supports_transcoding != Some(false) {
            // A channel that is open stays open; asking for it anew would occupy a second tuner.
            let live_stream = request.live_stream.clone().or_else(|| plan.source.live_stream_id.clone());
            return Ok(self.plan_once(&PlanRequest { convert: true, live_stream, ..request.clone() }).unwrap_or(plan));
        }
        Ok(plan)
    }

    fn plan_once(&self, request: &PlanRequest) -> std::result::Result<Plan, PlanError> {
        let bitrate = request.max_bitrate.unwrap_or(if request.convert { FALLBACK_BITRATE } else { UNLIMITED });
        let mut body = json!({
            "UserId": self.user_id,
            "MaxStreamingBitrate": bitrate,
            "EnableDirectPlay": !request.convert,
            "EnableDirectStream": !request.convert,
            "EnableTranscoding": true,
            "DeviceProfile": device_profile(bitrate, request.burn_subtitle.is_some()),
        });
        // The server ignores the stream numbers unless it is told which version of the film they belong to.
        // A channel has no versions, and naming one gets an empty answer.
        if request.live {
            body["AutoOpenLiveStream"] = json!(true);
            if let Some(open) = &request.live_stream {
                body["LiveStreamId"] = json!(open);
            }
        } else {
            body["MediaSourceId"] = json!(request.source_id.as_ref().unwrap_or(&request.item_id));
        }
        if let Some(audio) = request.audio.filter(|_| !request.live) {
            body["AudioStreamIndex"] = json!(audio);
        }
        if let Some(subtitle) = request.burn_subtitle {
            body["SubtitleStreamIndex"] = json!(subtitle);
        } else if request.convert || request.max_bitrate.is_some() {
            // Or the server draws its own choice into the picture.
            body["SubtitleStreamIndex"] = json!(-1);
        }

        let path = format!("Items/{}/PlaybackInfo?userId={}", request.item_id, self.user_id);
        let info: PlaybackInfo = if request.live { self.tune_in(&path, &body)? } else { self.post(&path, &body)? };
        let Some(mut source) = info.media_sources.into_iter().next() else {
            return Err(PlanError::NoStream { conversion_allowed: true });
        };
        source.number_streams();
        let source_id = source.id.clone().unwrap_or_else(|| request.item_id.clone());
        let converted = source.transcoding_url.is_some();
        let url = match &source.transcoding_url {
            Some(url) if url.starts_with("http") => url.clone(),
            Some(url) => format!("{}/{}", self.address, url.trim_start_matches('/')),
            None if source.supports_direct_play.unwrap_or(true) || source.supports_direct_stream.unwrap_or(false) => {
                let kind = if request.audio_only { "Audio" } else { "Videos" };
                let live = source.live_stream_id.as_ref().map(|id| format!("&liveStreamId={}", encode(id))).unwrap_or_default();
                // Players cannot send our sign-in header, so the token goes in the address (and is kept out of logs).
                format!(
                    "{}/{kind}/{}/stream?static=true&mediaSourceId={}{live}&deviceId={}&ApiKey={}",
                    self.address,
                    request.item_id,
                    encode(&source_id),
                    encode(&self.device_id),
                    encode(&self.token)
                )
            }
            None => {
                // Nobody will watch it, so the tuner is free again.
                if let (None, Some(id)) = (&request.live_stream, &source.live_stream_id) {
                    let _ = self.close_live_stream(id);
                }
                return Err(PlanError::NoStream { conversion_allowed: source.supports_transcoding.unwrap_or(true) });
            }
        };
        let hint = source.video().map(|v| video_hint(v, converted)).unwrap_or_default();
        Ok(Plan { url, converted, source, source_id, session_id: info.play_session_id, hint })
    }

    /// Asks the server to open a channel. A dead one can take it five minutes to give up on, which is too long to look
    /// at; but the server only lets go of the channel when told to, so somebody has to stay for the answer.
    fn tune_in(&self, path: &str, body: &Value) -> Result<PlaybackInfo> {
        const PATIENCE: Duration = Duration::from_secs(75);
        let (answer, answered) = channel();
        let (client, path, body) = (self.clone(), path.to_owned(), body.clone());
        let reopened = body.get("LiveStreamId").is_some();
        let given_up = Arc::new(Mutex::new(false));
        let too_late = given_up.clone();
        std::thread::spawn(move || {
            let info: Result<PlaybackInfo> = client.post_patiently(&path, &body);
            // Held while sending, so an answer is either received or known to be late.
            let too_late = too_late.lock().unwrap_or_else(|e| e.into_inner());
            if !*too_late {
                let _ = answer.send(info);
            } else if let (false, Ok(info)) = (reopened, info) {
                for id in info.media_sources.iter().filter_map(|s| s.live_stream_id.as_ref()) {
                    let _ = client.close_live_stream(id);
                }
            }
        });
        if let Ok(info) = answered.recv_timeout(PATIENCE) {
            return info;
        }
        let mut given_up = given_up.lock().unwrap_or_else(|e| e.into_inner());
        *given_up = true;
        answered.try_recv().unwrap_or_else(|_| Err(ApiError::Timeout(self.host().to_owned())))
    }

    /// A subtitle as a file of its own.
    pub fn subtitle_url(&self, item: &str, source: &str, stream: &Stream) -> String {
        let format = match stream.codec.as_deref().map(str::to_lowercase).as_deref() {
            Some("ass" | "ssa") => "ass",
            Some("vtt" | "webvtt") => "vtt",
            _ => "srt",
        };
        format!("{}/Videos/{item}/{}/Subtitles/{}/0/Stream.{format}?ApiKey={}", self.address, encode(source), stream.index, encode(&self.token))
    }

    /// Intros, credits and so on. Empty when the server does not have any or does not know about them.
    pub fn segments(&self, item: &str) -> Vec<Segment> {
        let mut list = self.get::<Segments>(&format!("MediaSegments/{item}")).map(|s| s.items).unwrap_or_default();
        list.retain(|s| s.end_ticks > s.start_ticks);
        list.sort_by_key(|s| s.start_ticks);
        list
    }
}

pub fn video_hint(stream: &Stream, converted: bool) -> VideoHint {
    // Conversions are H.264 with the HDR already taken out by the server.
    if converted {
        return VideoHint::default();
    }
    let range = stream.video_range_type.as_deref().unwrap_or("");
    let transfer = match stream.color_transfer.as_deref() {
        Some("smpte2084") => Transfer::Pq,
        Some("arib-std-b67") => Transfer::Hlg,
        _ if range.contains("HDR10") || range == "DOVIWithEL" => Transfer::Pq,
        _ if range.contains("HLG") => Transfer::Hlg,
        _ => Transfer::Sdr,
    };
    VideoHint {
        width: stream.width.unwrap_or(0),
        height: stream.height.unwrap_or(0),
        ten_bit: stream.bit_depth.unwrap_or(8) > 8,
        transfer,
        bt2020: transfer != Transfer::Sdr || stream.color_space.as_deref().is_some_and(|c| c.starts_with("bt2020")),
    }
}

/// VLC and mpv play practically every file, so there are no limits on that side. When the server has to convert, it
/// makes H.264, which every machine can decode.
fn device_profile(bitrate: i64, burn: bool) -> Value {
    let subtitle = |format: &str, method: &str| json!({ "Format": format, "Method": method });
    // A player that knows no subtitles at all gets them drawn into the picture.
    let mut subtitles: Vec<Value> = ["srt", "subrip", "ass", "ssa", "vtt", "pgssub", "dvdsub", "dvbsub", "mov_text"].iter().map(|f| subtitle(f, "Embed")).collect();
    subtitles.extend(["srt", "ass", "ssa", "vtt"].iter().map(|f| subtitle(f, "External")));
    if burn {
        subtitles.clear();
    }
    json!({
        "Name": "Lumen",
        "MaxStreamingBitrate": bitrate,
        "MaxStaticBitrate": UNLIMITED,
        "DirectPlayProfiles": [{ "Type": "Video" }, { "Type": "Audio" }],
        "TranscodingProfiles": [{
            "Type": "Video", "Context": "Streaming", "Protocol": "hls", "Container": "ts",
            "VideoCodec": "h264", "AudioCodec": "aac,ac3", "MaxAudioChannels": "6", "MinSegments": 1, "BreakOnNonKeyFrames": true,
        }],
        "SubtitleProfiles": subtitles,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportKind {
    Start,
    Progress,
    Stop,
}

#[derive(Clone, Debug)]
pub struct Report {
    pub kind: ReportKind,
    pub item_id: String,
    pub source_id: String,
    pub session_id: Option<String>,
    pub position_ms: i64,
    pub paused: bool,
    pub converted: bool,
}

enum Message {
    Report(Report),
    CloseLiveStream(String),
}

/// A channel the server has tuned in to. It is handed back when nobody uses this any more, and only once: the server
/// counts viewers, and closing twice would take the channel away from somebody else.
pub struct LiveStream {
    pub id: String,
    reporter: Arc<Reporter>,
}

impl LiveStream {
    pub fn new(id: String, reporter: Arc<Reporter>) -> Self {
        Self { id, reporter }
    }
}

impl Drop for LiveStream {
    fn drop(&mut self) {
        self.reporter.closing.fetch_add(1, Ordering::SeqCst);
        self.reporter.post(Message::CloseLiveStream(std::mem::take(&mut self.id)));
    }
}

/// Sends progress in the background, one report after the other so they cannot overtake each other.
pub struct Reporter {
    queue: Mutex<Option<Sender<Message>>>,
    worker: JoinHandle<()>,
    /// Channels that are still being handed back.
    closing: Arc<AtomicUsize>,
}

impl Reporter {
    /// `stopped` is called once the server knows about the end of a playback.
    pub fn new(client: Client, stopped: impl Fn() + Send + 'static) -> Self {
        let (queue, messages) = channel::<Message>();
        let closing = Arc::new(AtomicUsize::new(0));
        let left = closing.clone();
        let worker = std::thread::spawn(move || {
            for message in messages {
                let report = match message {
                    Message::Report(report) => report,
                    Message::CloseLiveStream(id) => {
                        if let Err(e) = client.close_live_stream(&id) {
                            log::warn!("channel not closed: {e:?}");
                        }
                        left.fetch_sub(1, Ordering::SeqCst);
                        continue;
                    }
                };
                if let Err(e) = client.report(&report) {
                    log::warn!("progress not saved: {e:?}");
                }
                if report.kind == ReportKind::Stop {
                    stopped();
                }
            }
        });
        Self { queue: Mutex::new(Some(queue)), worker, closing }
    }

    pub fn send(&self, report: Report) {
        self.post(Message::Report(report));
    }

    fn post(&self, message: Message) {
        if let Some(queue) = &*self.queue.lock().unwrap() {
            let _ = queue.send(message);
        }
    }

    /// TV providers often allow one channel at a time, so the last one has to be closed before the next is opened.
    pub fn wait_until_closed(&self) {
        let deadline = Instant::now() + Duration::from_secs(6);
        while self.closing.load(Ordering::SeqCst) > 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Give the last reports a moment to go out before the app closes.
    pub fn finish(&self) {
        *self.queue.lock().unwrap() = None;
        let deadline = Instant::now() + Duration::from_secs(3);
        while !self.worker.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Client {
    fn report(&self, report: &Report) -> Result<()> {
        let path = match report.kind {
            ReportKind::Start => "Sessions/Playing",
            ReportKind::Progress => "Sessions/Playing/Progress",
            ReportKind::Stop => "Sessions/Playing/Stopped",
        };
        self.send(
            "POST",
            path,
            &json!({
                "ItemId": report.item_id,
                "MediaSourceId": report.source_id,
                "PlaySessionId": report.session_id,
                "PositionTicks": report.position_ms * TICKS_PER_MS,
                "IsPaused": report.paused,
                "CanSeek": true,
                "PlayMethod": if report.converted { "Transcode" } else { "DirectPlay" },
            }),
        )?;
        if report.kind == ReportKind::Stop && report.converted {
            self.stop_conversion(report.session_id.as_deref().unwrap_or(""))?;
        }
        Ok(())
    }

    pub fn stop_conversion(&self, session: &str) -> Result<()> {
        self.send("DELETE", &format!("Videos/ActiveEncodings?deviceId={}&playSessionId={}", encode(&self.device_id), encode(session)), &json!({}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(range: &str, transfer: Option<&str>) -> Stream {
        Stream { video_range_type: Some(range.into()), color_transfer: transfer.map(Into::into), bit_depth: Some(10), width: Some(3840), height: Some(2160), ..Default::default() }
    }

    #[test]
    fn recognises_hdr() {
        assert_eq!(video_hint(&stream("DOVIWithHDR10", Some("smpte2084")), false).transfer, Transfer::Pq);
        assert_eq!(video_hint(&stream("DOVIWithEL", None), false).transfer, Transfer::Pq);
        assert_eq!(video_hint(&stream("HLG", None), false).transfer, Transfer::Hlg);
        let sdr = video_hint(&stream("SDR", Some("bt709")), false);
        assert!(sdr.transfer == Transfer::Sdr && sdr.ten_bit && !sdr.bt2020);
    }

    #[test]
    fn conversions_are_plain_sdr() {
        let hint = video_hint(&stream("HDR10", Some("smpte2084")), true);
        assert!(hint.transfer == Transfer::Sdr && !hint.ten_bit);
    }
}
