import AVFoundation
import UIKit

/// The player of Streamyfin (https://github.com/streamyfin/streamyfin): mpv, drawing where picture in picture can take it along.
/// It opens every file as it is, so the server has nothing to do first.
@MainActor
final class MPVPlayer: FilePlayer {
    let engine = MPVPlayerEngine()
    private let news: (FileNews) -> Void
    private(set) var paused = false
    // mpv draws all subtitles into the picture, so that they are there in the small window as well.
    let showsFiles = true

    private var stream: Stream?
    private var stands = false
    /// What is read already, in milliseconds after the current place.
    private(set) var ahead: Int64 = 0
    private var ears: Ears?

    init(news: @escaping (FileNews) -> Void) throws {
        self.news = news
        let ears = Ears(self)
        self.ears = ears
        engine.delegate = ears
        engine.setSkipIntervals(forward: 10, backward: 10)
        try engine.start()
    }

    func open(_ stream: Stream, _ card: Card, at start: Int64) {
        guard let address = URL(string: stream.url) else { return news(.failed("no address")) }
        self.stream = stream
        (stands, paused, ahead) = (false, false, 0)
        var words = ["title": card.headline, "artist": card.subtitle]
        if let picture = card.wide ?? card.poster { words["artworkUri"] = picture }
        engine.setNowPlayingMetadata(words)
        var config = VideoLoadConfig(url: address)
        config.startPosition = start > 500 ? Double(start) / 1000 : nil
        config.initialAudioId = stream.audioPosition.map { Int($0) + 1 }
        config.initialSubtitleId = stream.subtitlePosition.map { Int($0) + 1 } ?? -1
        // Two minutes, or as much as a phone can hold in memory.
        config.cacheEnabled = "yes"
        config.cacheSeconds = 120
        config.demuxerMaxBytes = 200
        config.demuxerMaxBackBytes = 40
        engine.loadVideo(config: config, force: true)
    }

    func choose(_ new: Stream) {
        let old = stream
        stream = new
        if let track = new.audioPosition, track != old?.audioPosition { engine.setAudioTrack(Int(track) + 1) }
        if new.subtitle != old?.subtitle { subtitles(new) }
    }

    private func subtitles(_ stream: Stream) {
        if let track = stream.subtitlePosition { engine.setSubtitleTrack(Int(track) + 1) } else if let file = stream.subtitleFile { engine.addSubtitleFile(url: file.url, select: true) } else { engine.disableSubtitles() }
    }

    func play() { engine.play() }
    func pause() { engine.pause() }
    func seek(_ ms: Int64) { engine.seekTo(position: Double(ms) / 1000, exact: true) }

    func close(goesOn: Bool) {
        stream = nil
        stands = false
        engine.delegate = nil
        engine.shutdown()
    }

    /// Streamyfin's engine tells everything on the main thread, but its protocol does not say so.
    private final class Ears: NSObject, PlayerEngineDelegate {
        private weak var owner: MPVPlayer?
        init(_ owner: MPVPlayer) { self.owner = owner }

        private func tell(_ act: @MainActor (MPVPlayer) -> Void) {
            MainActor.assumeIsolated { if let owner, owner.stream != nil { act(owner) } }
        }

        func engine(_ engine: TransportEngine, didLoad config: VideoLoadConfig) {}
        func engine(_ engine: TransportEngine, didBecomeReadyToSeek ready: Bool) {}
        func engine(_ engine: TransportEngine, didDetectHDRMode mode: HDRMode, fps: Double) {}
        func engine(_ engine: TransportEngine, didChangePictureInPicture isActive: Bool) {}

        func engine(_ engine: TransportEngine, didUpdateProgress position: Double, duration: Double, cacheSeconds: Double) {
            tell { me in
                me.ahead = Int64(cacheSeconds * 1000)
                if me.stands { me.news(.at(Int64(position * 1000))) }
            }
        }

        func engine(_ engine: TransportEngine, didChangePause isPaused: Bool) {
            tell { me in
                guard me.stands, me.paused != isPaused else { return }
                me.paused = isPaused
                me.news(.turned)
            }
        }

        func engine(_ engine: TransportEngine, didChangeLoading isLoading: Bool) {
            tell { me in
                // It loads until the first picture is there.
                if !isLoading, !me.stands {
                    me.stands = true
                    me.news(.open)
                }
                if me.stands { me.news(.waiting(isLoading)) }
            }
        }

        func engine(_ engine: TransportEngine, didBecomeTracksReady ready: Bool) {
            tell { me in if let stream = me.stream, stream.subtitlePosition == nil, stream.subtitleFile != nil { me.subtitles(stream) } }
        }

        func engine(_ engine: TransportEngine, didFailWithError message: String) {
            tell { me in
                me.stream = nil
                me.stands = false
                me.news(.failed(message))
            }
        }

        func engineDidReachEnd(_ engine: TransportEngine) { tell { $0.news(.ended) } }
    }
}
