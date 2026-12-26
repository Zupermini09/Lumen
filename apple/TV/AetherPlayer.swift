import AetherEngine
import AVFoundation
import Combine
import UIKit

/// The engine of Swiftly (https://github.com/paulherter/swiftly-player), and what was learned there about using it: FFmpeg takes the
/// file apart on the Apple TV itself, and Apple's own player shows it. So the picture starts at once, Dolby Vision and HDR stay
/// as they are, and Lumen keeps the system's controls.
@MainActor
final class AetherPlayer: FilePlayer {
    private let engine: AetherEngine
    private let news: (FileNews) -> Void
    private(set) var paused = false
    let showsFiles = false

    private var bag = Set<AnyCancellable>()
    private var opening: Task<Void, Never>?
    /// Goes up with every opening, so that an old one cannot speak for a new one.
    private var turn = 0
    /// The film is there. Before that the engine's clock and state mean nothing.
    private var stands = false
    private var stream: Stream?
    /// The jump that is on its way; the clock still shows the old place until it has landed.
    private var jump = 0
    private var jumping = false
    private var told = Int64(-1)
    private var cues: [SubtitleCue] = []
    private var line = ""
    private var pictures: [SubtitlePicture] = []
    private var left: Date?
    private var app: [NSObjectProtocol] = []
    /// The film plays on in the small window while the app is away.
    var small = false { didSet { engine.pictureInPictureActive = small } }

    init(news: @escaping (FileNews) -> Void) throws {
        engine = try AetherEngine()
        // Else a second reader fetches the whole film once more for the subtitles, and takes half of the line from the picture.
        engine.maximumSubtitleOffsetSeconds = 0
        self.news = news
        watch()
    }

    func open(_ stream: Stream, _ card: Card, at start: Int64) {
        guard let address = URL(string: stream.url) else { return news(.failed("no address")) }
        turn += 1
        let mine = turn
        (stands, paused, jumping, told) = (false, false, false, -1)
        self.stream = stream
        clear()
        engine.setExternalMetadata(card.words)

        var options = LoadOptions()
        // Lumen draws the subtitles with its own font.
        options.skipsContainerAttachments = true
        // About two minutes ahead. A film of 80 Mbit/s runs dry with less when the server is busy for a moment.
        options.forwardBufferSegments = 30
        // Starts on the first half second of a piece. A whole one is 33 MB in a 4K film, many seconds when the server is reached from outside.
        options.progressiveSegmentDelivery = true
        // Begins as soon as the film arrives faster than it plays; the system itself waits much longer to be sure.
        options.vodStartsPromptly = true
        // The connection stays open for the jump to where the viewer stopped, and the index at the end comes along at once.
        options.boundsResumedHeadFetch = true
        options.sourceTailPrefetchBytes = 512 << 10
        options.generatesBackgroundScrubPreviews = false
        // What this chip cannot decode in hardware is better converted by the server than played as a slide show.
        options.escalatesToSoftwarePath = false
        options.initialSubtitleTrackID = stream.subtitleStream.map(Int.init)
        let window = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows).first { $0.isKeyWindow }
        if let window { options.matchContentEnabled = window.avDisplayManager.isDisplayCriteriaMatchingEnabled }

        opening?.cancel()
        opening = Task {
            do {
                _ = try await engine.load(url: address, startPosition: start > 500 ? Double(start) / 1000 : nil, options: options, audioSourceStreamIndex: stream.audioStream)
                guard mine == turn, !Task.isCancelled else { return }
                guard engine.videoRoute != .software, engine.currentAVPlayer != nil else { return fail("only plays in software") }
                engine.play()
                stand()
            } catch is CancellationError {
                // Another opening took over, or the film was closed.
            } catch {
                if mine == turn { fail("\(engine.errorInfo?.kind.rawValue ?? "") \(error.localizedDescription)") }
            }
        }
    }

    private func watch() {
        engine.$currentAVPlayer.sink { [weak self] player in if let player { self?.news(.screen(player)) } }.store(in: &bag)
        engine.$state.sink { [weak self] state in self?.turned(state) }.store(in: &bag)
        engine.$isBuffering.removeDuplicates().sink { [weak self] waiting in
            guard let self, stands else { return }
            news(.waiting(waiting))
        }.store(in: &bag)
        // A film without its sound is worse than one that the server converts.
        engine.$audioDelivery.sink { [weak self] delivery in if delivery == .droppedNoPipeline { self?.fail("no sound") } }.store(in: &bag)
        engine.clock.$currentTime.sink { [weak self] seconds in self?.tick(seconds) }.store(in: &bag)
        engine.$subtitleCues.sink { [weak self] cues in
            guard let self else { return }
            self.cues = cues
            draw()
        }.store(in: &bag)
        let center = NotificationCenter.default
        app = [
            center.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { [weak self] _ in MainActor.assumeIsolated { self?.left = .now } },
            center.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in MainActor.assumeIsolated { self?.back() } },
        ]
    }

    private func turned(_ state: PlaybackState) {
        guard stands else { return }
        switch state {
        case .playing, .paused:
            let now = state == .paused
            if now != paused { paused = now; news(.turned) }
        case .ended:
            news(.ended)
        case .error(let reason):
            fail(reason)
        default: break
        }
    }

    private func stand() {
        guard !stands else { return }
        stands = true
        news(.open)
    }

    private func fail(_ reason: String) {
        // Once is enough; what comes next is another opening or the end.
        guard turn > 0, stream != nil else { return }
        jumping = false
        stream = nil
        stands = false
        news(.failed(reason))
    }

    private func tick(_ seconds: Double) {
        guard stands, !jumping, seconds.isFinite, seconds >= 0 else { return }
        draw()
        let now = Int64(seconds * 1000)
        // Four times a second is plenty for everything else.
        guard abs(now - told) >= 250 else { return }
        told = now
        news(.at(now))
    }

    private func draw() {
        let now = engine.clock.sourceTime
        let here = stream?.subtitleStream == nil ? [] : cues.filter { $0.startTime <= now && now < $0.endTime }
        let text = here.compactMap(\.text).joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
        if text != line { line = text; news(.line(text)) }
        let new = here.compactMap { cue in
            if case .image(let image) = cue.body { SubtitlePicture(id: cue.id, image: image.cgImage, place: image.position, canvas: image.canvasSize) } else { nil }
        }
        if new != pictures { pictures = new; news(.pictures(new)) }
    }

    private func clear() {
        cues = []
        draw()
    }

    func choose(_ new: Stream) {
        let old = stream
        stream = new
        if let track = new.audioStream, track != old?.audioStream { engine.selectAudioTrack(index: Int(track)) }
        guard new.subtitleStream != old?.subtitleStream else { return }
        clear()
        if let track = new.subtitleStream { engine.selectSubtitleTrack(index: Int(track)) } else { engine.clearSubtitle() }
    }

    func play() { engine.play() }
    func pause() { engine.pause() }

    func seek(_ ms: Int64) {
        jump += 1
        let mine = jump
        jumping = true
        Task {
            await engine.seek(to: Double(ms) / 1000)
            if mine == jump { jumping = false }
        }
    }

    /// The system takes the decoder away from an app that is not on the screen for a while. The film then comes back paused, where it was.
    private func back() {
        let long = (left?.timeIntervalSinceNow ?? 0) < -15
        left = nil
        guard stands, !small, long || engine.needsForegroundVideoRestore else { return }
        let mine = turn
        jumping = true
        Task {
            // It would start by itself, so it is paused as soon as it has begun.
            let rebuilding = Task { try await engine.reloadAtCurrentPosition() }
            await Task.yield()
            engine.pause()
            let worked: Void? = try? await rebuilding.value
            guard mine == turn else { return }
            if case .error(let reason) = engine.state { return fail(reason) }
            if worked == nil || engine.state == .idle { return fail("did not come back") }
            engine.pause()
            // Else the bar of the system stands at the start until the film goes on.
            if let player = engine.currentAVPlayer { news(.screen(player)) }
            if mine == turn { jumping = false }
        }
    }

    func close(goesOn: Bool) {
        turn += 1
        bag = []
        app.forEach(NotificationCenter.default.removeObserver)
        app = []
        stream = nil
        stands = false
        opening?.cancel()
        // Else some receivers go on with the last bit of the sound.
        engine.deactivatesAudioSessionOnStop = !goesOn
        engine.stop(resetDisplayCriteria: !goesOn)
    }

    /// Fetches the start of a film that will probably be played next, and what comes at `start`.
    static func warm(_ stream: Stream, at start: Int64) {
        guard let address = URL(string: stream.url) else { return }
        Task.detached(priority: .utility) { await AetherEngine.prewarm(url: address, startPosition: start > 500 ? Double(start) / 1000 : nil) }
    }
}
