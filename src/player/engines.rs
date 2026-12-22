//! Finds and starts the engines, and remembers what went wrong with those that do not start.

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use super::{Engine, EngineProblem, mpv, vlc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EngineKind {
    Vlc,
    Mpv,
}

impl EngineKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Vlc => "VLC",
            Self::Mpv => "mpv",
        }
    }

    pub fn website(self) -> &'static str {
        match self {
            Self::Vlc => "https://www.videolan.org/vlc/",
            Self::Mpv => "https://mpv.io/installation/",
        }
    }
}

/// The user's choice in Settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EngineChoice {
    /// VLC, and mpv when VLC does not work.
    #[default]
    Automatic,
    VlcOnly,
    MpvOnly,
}

impl EngineChoice {
    pub fn order(self) -> &'static [EngineKind] {
        match self {
            Self::Automatic => &[EngineKind::Vlc, EngineKind::Mpv],
            Self::VlcOnly => &[EngineKind::Vlc],
            Self::MpvOnly => &[EngineKind::Mpv],
        }
    }
}

type Loaded = Result<Arc<dyn Engine>, EngineProblem>;

/// Engines are loaded once, on first use, and kept for the life of the app.
#[derive(Default)]
pub struct Engines {
    vlc: Mutex<Option<Loaded>>,
    mpv: Mutex<Option<Loaded>>,
    /// The smallest picture, in pixels, that VLC could not keep up with on this computer.
    heavy: Mutex<Option<u64>>,
}

impl Engines {
    /// VLC was too slow for a picture of this size.
    pub fn too_heavy(&self, pixels: u64) {
        let mut heavy = self.heavy.lock().unwrap();
        *heavy = Some(heavy.map_or(pixels, |h| h.min(pixels)));
    }

    pub fn is_too_heavy(&self, pixels: u64) -> bool {
        self.heavy.lock().unwrap().is_some_and(|h| pixels >= h)
    }

    /// Loads the engine if needed. Can take a second (VLC scans its plugins), so call it off the UI thread.
    pub fn get(&self, kind: EngineKind, subtitle_scale: f32) -> Loaded {
        // For trying out the fallback and the error page: LUMEN_BREAK=vlc or LUMEN_BREAK=vlc,mpv
        if std::env::var("LUMEN_BREAK").is_ok_and(|v| v.split(',').any(|n| n.eq_ignore_ascii_case(kind.name()))) {
            return Err(EngineProblem::NotFound);
        }
        let slot = match kind {
            EngineKind::Vlc => &self.vlc,
            EngineKind::Mpv => &self.mpv,
        };
        let mut slot = slot.lock().unwrap();
        if let Some(Ok(engine)) = &*slot {
            return Ok(engine.clone());
        }
        // A failed engine is tried again each time: the user may have installed it in the meantime.
        let loaded: Loaded = match kind {
            EngineKind::Vlc => vlc::VlcEngine::load(subtitle_scale).map(|e| Arc::new(e) as Arc<dyn Engine>),
            EngineKind::Mpv => mpv::MpvEngine::load(subtitle_scale).map(|e| Arc::new(e) as Arc<dyn Engine>),
        };
        match &loaded {
            Ok(engine) => log::info!("{} {} ready", kind.name(), engine.version()),
            Err(problem) => log::warn!("{} unavailable: {}", kind.name(), problem.technical()),
        }
        *slot = Some(loaded.clone());
        loaded
    }

    /// Forget the loaded engines so that changed engine settings (subtitle size) apply to the next video.
    pub fn reload(&self) {
        *self.vlc.lock().unwrap() = None;
        *self.mpv.lock().unwrap() = None;
    }
}
