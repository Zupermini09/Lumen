//! Why an engine cannot be used, in words anyone can follow.

use super::EngineKind;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineProblem {
    /// No library anywhere we looked.
    NotFound,
    /// Built for another processor (an Intel VLC on an Apple Silicon Mac, a 32-bit VLC on 64-bit Windows).
    WrongArchitecture { path: String },
    /// Found, but the operating system could not load it.
    CannotLoad { path: String, reason: String },
    UnsupportedVersion { version: String },
    /// Loaded, but it refused to start.
    WouldNotStart { reason: String },
}

impl EngineProblem {
    /// Sort a loader error into one of the kinds above.
    pub fn from_load_error(path: &str, reason: &str) -> Self {
        let lower = reason.to_lowercase();
        let wrong = ["incompatible architecture", "wrong architecture", "wrong elf class", "not a valid win32", "os error 193", "mach-o, but wrong"];
        if wrong.iter().any(|w| lower.contains(w)) {
            Self::WrongArchitecture { path: path.into() }
        } else {
            Self::CannotLoad { path: path.into(), reason: reason.into() }
        }
    }

    /// One plain sentence: what is wrong.
    pub fn summary(&self, engine: EngineKind) -> String {
        let name = engine.name();
        match self {
            Self::NotFound => format!("{name} is not installed on this computer."),
            Self::WrongArchitecture { .. } => format!("The installed {name} is made for a different type of processor, so Lumen cannot use it."),
            Self::CannotLoad { .. } => format!("{name} is installed, but it looks damaged or incomplete."),
            Self::UnsupportedVersion { version } => format!("The installed {name} (version {version}) is not one Lumen can use."),
            Self::WouldNotStart { .. } => format!("{name} is installed, but it did not start."),
        }
    }

    /// One plain sentence: what to do about it.
    pub fn advice(&self, engine: EngineKind) -> String {
        match (self, engine) {
            (Self::NotFound, _) => install_advice(engine).into(),
            (Self::WrongArchitecture { .. }, EngineKind::Vlc) if cfg!(target_os = "macos") => {
                "Get the Apple Silicon version of VLC from videolan.org and replace the one you have.".into()
            }
            (Self::WrongArchitecture { .. }, EngineKind::Vlc) if cfg!(windows) => {
                "Uninstall VLC, then install the 64-bit version from videolan.org.".into()
            }
            (Self::UnsupportedVersion { .. }, EngineKind::Vlc) => "Install VLC 3 (the normal release) from videolan.org.".into(),
            _ => format!("Reinstall {}. {}", engine.name(), install_advice(engine)),
        }
    }

    /// The part for bug reports.
    pub fn technical(&self) -> String {
        match self {
            Self::NotFound => "library not found".into(),
            Self::WrongArchitecture { path } => format!("wrong architecture: {path}"),
            Self::CannotLoad { path, reason } => format!("{path}: {reason}"),
            Self::UnsupportedVersion { version } => format!("unsupported version {version}"),
            Self::WouldNotStart { reason } => reason.clone(),
        }
    }
}

pub fn install_advice(engine: EngineKind) -> &'static str {
    if cfg!(target_os = "macos") {
        match engine {
            EngineKind::Vlc => "Download VLC from videolan.org and drag it into your Applications folder.",
            EngineKind::Mpv => "If you use Homebrew, run: brew install mpv",
        }
    } else if cfg!(windows) {
        match engine {
            EngineKind::Vlc => "Download the 64-bit VLC from videolan.org and run the installer.",
            EngineKind::Mpv => "Put libmpv-2.dll (from mpv.io/installation) in the folder where Lumen is installed.",
        }
    } else {
        linux_advice(engine, &std::fs::read_to_string("/etc/os-release").unwrap_or_default())
    }
}

/// The install command for the distribution described by /etc/os-release.
fn linux_advice(engine: EngineKind, os_release: &str) -> &'static str {
    let ids: String = os_release
        .lines()
        .filter_map(|l| l.strip_prefix("ID=").or_else(|| l.strip_prefix("ID_LIKE=")))
        .map(|v| v.trim_matches('"').to_lowercase() + " ")
        .collect();
    let is = |name: &str| ids.split_whitespace().any(|id| id == name);
    match engine {
        EngineKind::Vlc if is("debian") || is("ubuntu") => "In a terminal, run: sudo apt install vlc",
        EngineKind::Vlc if is("arch") => "In a terminal, run: sudo pacman -S vlc vlc-plugins-all",
        EngineKind::Vlc if is("fedora") => "In a terminal, run: sudo dnf install vlc vlc-plugins-extra vlc-plugin-ffmpeg",
        EngineKind::Vlc => "Install VLC with your system's software manager.",
        EngineKind::Mpv if is("debian") || is("ubuntu") => "In a terminal, run: sudo apt install libmpv2",
        EngineKind::Mpv if is("arch") => "In a terminal, run: sudo pacman -S mpv",
        EngineKind::Mpv if is("fedora") => "In a terminal, run: sudo dnf install mpv-libs",
        EngineKind::Mpv => "Install mpv with your system's software manager.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_loader_errors() {
        let mac = "dlopen(/Applications/VLC.app/x.dylib): tried: ... (mach-o file, but is an incompatible architecture (have 'x86_64', need 'arm64'))";
        assert!(matches!(EngineProblem::from_load_error("x", mac), EngineProblem::WrongArchitecture { .. }));
        let win = "LoadLibraryExW failed: %1 is not a valid Win32 application. (os error 193)";
        assert!(matches!(EngineProblem::from_load_error("x", win), EngineProblem::WrongArchitecture { .. }));
        assert!(matches!(EngineProblem::from_load_error("x", "file too short"), EngineProblem::CannotLoad { .. }));
    }

    #[test]
    fn linux_advice_knows_the_distributions() {
        assert!(linux_advice(EngineKind::Vlc, "NAME=x\nID=linuxmint\nID_LIKE=\"ubuntu debian\"").contains("apt"));
        assert!(linux_advice(EngineKind::Vlc, "ID=cachyos\nID_LIKE=arch").contains("pacman"));
        assert!(linux_advice(EngineKind::Mpv, "ID=fedora").contains("dnf"));
        assert!(linux_advice(EngineKind::Vlc, "ID=void").contains("software manager"));
    }

    #[test]
    fn plain_text_never_shows_jargon() {
        for problem in [
            EngineProblem::NotFound,
            EngineProblem::WrongArchitecture { path: "/x/libvlc.so".into() },
            EngineProblem::CannotLoad { path: "/x/libvlc.so".into(), reason: "undefined symbol".into() },
            EngineProblem::WouldNotStart { reason: "code -3".into() },
        ] {
            for engine in [EngineKind::Vlc, EngineKind::Mpv] {
                let text = format!("{} {}", problem.summary(engine), problem.advice(engine));
                for word in ["libvlc", "symbol", "code", "dlopen"] {
                    assert!(!text.contains(word), "{text}");
                }
            }
        }
    }
}
