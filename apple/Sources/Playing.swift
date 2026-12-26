import AVKit
import Observation
import os

private let log = Logger(subsystem: "io.github.zupermini09.lumen", category: "player")

/// One playback: opens the file, falls back on the server when that does not work, and tells the server how far it is.
@MainActor @Observable
final class Playing {
    /// The ways to play something, the best one first. When one does not work, the next one is tried.
    enum Way: Int {
        /// The file as it is, with an engine of Lumen's own.
        case file
        /// What AVPlayer takes; anything else the server repackages first.
        case system
        case converted
    }

    let card: Card
    /// What the system's player screen shows: the player for `system` and `converted`, or the one of the engine.
    private(set) var player: AVPlayer
    @ObservationIgnored private let system = AVPlayer()
    @ObservationIgnored private(set) var file: FilePlayer?
    private(set) var way: Way
    private(set) var paused = false
    private(set) var waiting = true
    /// The next episode follows in the place of this one.
    @ObservationIgnored var goesOn = false
    @ObservationIgnored private let session: Session
    @ObservationIgnored private var version: String?

    private(set) var stream: Stream?
    /// In milliseconds.
    private(set) var position: Int64
    private(set) var trouble: String?
    private(set) var ended = false
    private(set) var segments: [Segment] = []
    private(set) var next: Card?
    private(set) var line = ""
    private(set) var pictures: [SubtitlePicture] = []
    /// Goes up when the screen has to take the same player anew, as its bar lost the place.
    private(set) var returns = 0
    private(set) var quality: Int

    @ObservationIgnored private var lines: [SubtitleLine] = []
    /// Stands where the subtitles go while there are none to show yet.
    @ObservationIgnored private var notice = ""
    @ObservationIgnored private var audio: Int32?
    @ObservationIgnored private var subtitles = Subtitles.suggested
    /// The subtitle that the engine found inside the file.
    @ObservationIgnored private var said = ""
    @ObservationIgnored private var reconnects = 0
    @ObservationIgnored private var since = Date.now
    @ObservationIgnored private var opening: Task<Void, Never>?
    @ObservationIgnored private var others: [Task<Void, Never>] = []
    @ObservationIgnored private var clock: Any?
    @ObservationIgnored private var watching: [NSKeyValueObservation] = []
    @ObservationIgnored private var ending: NSObjectProtocol?
    @ObservationIgnored private var announced = false
    @ObservationIgnored private var reported = Date.distantPast
    @ObservationIgnored private var closed = false
    /// The file is open and stands where it should start. Before that the player's own position means nothing.
    @ObservationIgnored private var settled = false

    var segment: Segment? { segments.first { position >= $0.startMs && position < $0.endMs - 1000 } }

    init(session: Session, play: Play, quality: Int) {
        self.session = session
        self.quality = quality
        card = play.card
        position = play.from
        version = play.version
        player = system
        way = play.card.audio || quality > 0 ? .system : .file
        system.appliesMediaSelectionCriteriaAutomatically = false
        clock = system.addPeriodicTimeObserver(forInterval: CMTime(value: 1, timescale: 4), queue: .main) { [weak self] time in
            MainActor.assumeIsolated { self?.follow(time) }
        }
        watching.append(system.observe(\.timeControlStatus) { [weak self] _, _ in
            Task { @MainActor in
                guard let self, self.way != .file else { return }
                self.paused = self.system.timeControlStatus == .paused
                self.waiting = self.system.timeControlStatus == .waitingToPlayAtSpecifiedRate
                if self.announced { self.tell(.progress) }
            }
        })
        others.append(Task { await guardFile() })
        let card = card
        others.append(Task {
            segments = (try? await session.ask { $0.segments(id: card.id) }) ?? []
            log.info("parts: \(self.segments.map { "\($0.kind) \($0.startMs / 1000)-\($0.endMs / 1000) s" }.joined(separator: ", "), privacy: .public)")
        })
        if card.kind == "Episode" { others.append(Task { next = (try? await session.ask { try $0.episodeAfter(episode: card) }) ?? nil }) }
        open()
    }

    /// Asks the server how to play it, and starts at `position`.
    private func open() {
        opening?.cancel()
        let way = way
        let old = stream
        // Another sound or subtitle of a file that is open already does not need a new start.
        let stays = way == .file && settled && !ended && trouble == nil
        trouble = nil
        ended = false
        if !stays { (settled, waiting, since) = (false, true, .now) }
        let first = audio == nil && subtitles == .suggested
        let wish = Wish(id: card.id, version: version, audioOnly: card.audio, audio: audio, subtitles: subtitles, convert: way == .converted, maxBitrate: quality > 0 ? Int64(quality) : nil, abilities: way == .file ? nil : .here)
        opening = Task {
            do {
                let new: Stream
                if way == .file, first, let ready = await session.ahead.take(card, version) { new = ready } else {
                    new = try await session.ask { catalog in
                        if let old, old.converted, let name = old.session { try? catalog.stopConversion(session: name) }
                        return try catalog.stream(wish: wish)
                    }
                }
                guard !Task.isCancelled, !closed else {
                    // Nobody is waiting for this one any more.
                    if new.converted, let name = new.session { try? await session.ask { try $0.stopConversion(session: name) } }
                    return
                }
                guard let address = URL(string: new.url) else { return give("The server sent an address that does not work.") }
                log.info("opening, \(String(describing: way), privacy: .public), converted: \(new.converted), \(new.summary, privacy: .public)")
                if way == .file, new.converted || !new.hasVideo {
                    // The server does not give this file out as it is.
                    stream = new
                    self.way = .system
                    return open()
                }
                let same = stays && settled && old?.version == new.version
                stream = new
                if !same { said = "" }
                if way == .file {
                    if file == nil { file = try engine() }
                    show(file?.showsFiles == true ? nil : new.subtitleFile)
                    if same { file?.choose(new); return tell(.progress) }
                    settled = false
                    since = .now
                    file?.open(new, card, at: position)
                } else {
                    leaveFile()
                    show(new.subtitleFile)
                    start(AVPlayerItem(url: address))
                }
            } catch {
                if !Task.isCancelled { give(error.words) }
            }
        }
    }

    private func engine() throws -> FilePlayer {
        #if os(tvOS)
        try AetherPlayer { [weak self] in self?.heard($0) }
        #else
        try MPVPlayer { [weak self] in self?.heard($0) }
        #endif
    }

    private func leaveFile() {
        file?.close(goesOn: true)
        file = nil
        pictures = []
        if player !== system { player = system }
    }

    private func start(_ item: AVPlayerItem) {
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback)
        try? AVAudioSession.sharedInstance().setActive(true)
        item.externalMetadata = card.words
        watch(item)
        system.replaceCurrentItem(with: item)
    }

    /// Something happened in the engine.
    private func heard(_ news: FileNews) {
        guard !closed, way == .file else { return }
        switch news {
        case .open:
            log.info("the file plays after \(Int(-self.since.timeIntervalSinceNow * 1000)) ms")
            (settled, waiting, paused) = (true, false, false)
            tell(announced ? .progress : .start)
            announced = true
        case .at(let ms): at(ms)
        case .turned:
            paused = file?.paused ?? false
            if announced { tell(.progress) }
        case .waiting(let now): waiting = now
        case .screen(let player):
            if self.player === player { returns += 1 }
            self.player = player
        case .line(let text): said = text; write()
        case .pictures(let new): pictures = new
        case .ended: if settled { end() }
        case .failed(let reason):
            log.warning("the file does not play: \(reason, privacy: .public)")
            again(settled)
        }
    }

    /// Opens the file once more after it broke off, and leaves it to the server when that is no use.
    private func again(_ played: Bool) {
        guard trouble == nil, !ended else { return }
        settled = false
        if played, reconnects < 2 { reconnects += 1 } else { way = .system }
        open()
    }

    /// An engine that hangs says nothing, so its clock is watched.
    private func guardFile() async {
        var last = position, still = 0, good = 0
        while !Task.isCancelled {
            try? await Task.sleep(for: .seconds(1))
            guard way == .file, file != nil, trouble == nil, !ended else { still = 0; continue }
            if settled, paused || position != last {
                if !paused { good += 1 }
                (last, still) = (position, 0)
                if good >= 60 { (good, reconnects) = (0, 0) }
                continue
            }
            still += 1
            if still >= (settled ? 20 : 30) {
                log.warning("the file hangs at \(self.position / 1000) s")
                (still, good) = (0, 0)
                again(settled)
            }
        }
    }

    private func watch(_ item: AVPlayerItem) {
        if watching.count > 1 { watching.removeLast() }
        watching.append(item.observe(\.status) { [weak self] item, _ in
            Task { @MainActor in
                guard let self, self.system.currentItem === item else { return }
                if item.status == .readyToPlay { await self.ready(item) }
                if item.status == .failed { self.failed(item.error) }
            }
        })
        if let ending { NotificationCenter.default.removeObserver(ending) }
        ending = NotificationCenter.default.addObserver(forName: .AVPlayerItemDidPlayToEndTime, object: item, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.end() }
        }
    }

    private func ready(_ item: AVPlayerItem) async {
        // The player takes no jump before this moment.
        if position > 0 { _ = await system.seek(to: CMTime(value: position, timescale: 1000), toleranceBefore: .zero, toleranceAfter: .zero) }
        await choose(item)
        guard !closed, system.currentItem === item else { return }
        settled = true
        system.play()
        // Also after another sound or subtitle was chosen, so that the server remembers it.
        tell(announced ? .progress : .start)
        announced = true
    }

    private func choose(_ item: AVPlayerItem) async {
        // The server counts the tracks, the player finds its own; they are matched by their order in the file.
        guard let stream, !stream.converted else { return }
        let wishes: [(AVMediaCharacteristic, UInt32?)] = [(.audible, stream.audioPosition), (.legible, stream.subtitlePosition)]
        for (kind, wanted) in wishes {
            guard let group = try? await item.asset.loadMediaSelectionGroup(for: kind) else { continue }
            if let wanted, group.options.indices.contains(Int(wanted)) { item.select(group.options[Int(wanted)], in: group) } else if kind == .legible { item.select(nil, in: group) }
        }
    }

    private func follow(_ time: CMTime) {
        guard way != .file, time.isNumeric else { return }
        at(max(0, Int64(time.seconds * 1000)))
    }

    private func at(_ ms: Int64) {
        guard settled, !ended else { return }
        position = ms
        write()
        if !paused, Date.now.timeIntervalSince(reported) > 10 { tell(.progress) }
        // The next episode starts at once when the server was asked for it before.
        if let next, card.lengthMs > 0, card.lengthMs - ms < 120_000 { session.ahead.prepare(next, quality) }
    }

    private func write() {
        let text = lines.last { $0.start <= position && position < $0.end }?.text ?? (said.isEmpty ? notice : said)
        if text != line { line = text }
    }

    private func end() {
        // A stream that ends early was cut off.
        let length = card.lengthMs
        if length > 0, position < length * 97 / 100, length - position > 30_000, reconnects < 2 {
            reconnects += 1
            return open()
        }
        tell(.stop)
        announced = false
        ended = true
    }

    private func failed(_ error: Error?) {
        let error = error as NSError?
        log.warning("playing failed: \(error?.domain ?? "", privacy: .public) \(error?.code ?? 0)")
        let lost = [NSURLErrorNotConnectedToInternet, NSURLErrorTimedOut, NSURLErrorNetworkConnectionLost, NSURLErrorCannotConnectToHost]
        if error?.domain == NSURLErrorDomain, let code = error?.code, lost.contains(code) {
            guard reconnects < 2 else { return give("The connection to your server was lost. Check your network and try again.") }
            reconnects += 1
            opening = Task {
                try? await Task.sleep(for: .milliseconds(1500))
                if !Task.isCancelled { open() }
            }
        } else if way == .converted || card.audio {
            give("“\(card.name)” would not play on this device, and neither did what your server made of it. The file may be damaged. Try another one: if that plays, the problem is this file.")
        } else {
            way = .converted
            open()
        }
    }

    private func give(_ reason: String) {
        leaveFile()
        system.replaceCurrentItem(with: nil)
        trouble = reason
        if announced { tell(.stop) }
        announced = false
    }

    private func tell(_ moment: Moment) {
        guard let stream else { return }
        reported = .now
        if way != .file, let seen = system.currentItem?.accessLog()?.events.last {
            log.info("at \(self.position / 1000) s: \(seen.numberOfDroppedVideoFrames) frames dropped, \(seen.numberOfStalls) stops, \(Int(seen.observedBitrate / 1_000_000)) Mbit/s of \(Int(seen.indicatedBitrate / 1_000_000)) needed")
        }
        session.progress.tell(moment: moment, id: card.id, stream: stream, positionMs: position, paused: paused)
    }

    func again() {
        reconnects = 0
        way = first
        open()
    }

    private var first: Way { card.audio || quality > 0 ? .system : .file }

    func seek(_ ms: Int64) {
        guard settled else { return }
        position = ms
        write()
        if way == .file { file?.seek(ms) } else { system.seek(to: CMTime(value: ms, timescale: 1000), toleranceBefore: .zero, toleranceAfter: .zero) }
        if announced { tell(.progress) }
    }

    func toggle() {
        guard settled else { return }
        if way == .file { paused ? file?.play() : file?.pause() } else { paused ? system.play() : system.pause() }
    }

    /// Hands over to the system's own player, which can send the picture to another screen.
    func leave() {
        guard way == .file else { return }
        way = .system
        open()
    }

    /// What else was chosen has to stay chosen, or the server goes back to its own choice.
    func pick(audio: Int32? = nil, subtitle: Int32?) {
        self.audio = audio ?? stream?.audio
        subtitles = subtitle.map { Subtitles.number(index: $0) } ?? .off
        open()
    }

    func pick(quality: Int) {
        self.quality = quality
        // The engine has only the original.
        way = first
        settled = settled && way == .file && file != nil && stream?.converted == false
        pick(subtitle: stream?.subtitle)
    }

    func close() {
        guard !closed else { return }
        closed = true
        if announced { tell(.stop) }
        announced = false
        opening?.cancel()
        others.forEach { $0.cancel() }
        file?.close(goesOn: goesOn)
        file = nil
        if let clock { system.removeTimeObserver(clock) }
        if let ending { NotificationCenter.default.removeObserver(ending) }
        watching = []
        system.replaceCurrentItem(with: nil)
        if let stream, stream.converted, let name = stream.session { Task { [session] in try? await session.ask { try $0.stopConversion(session: name) } } }
    }

    /// AVPlayer cannot take a subtitle file next to a video, so Lumen draws those itself.
    private func show(_ file: SubtitleFile?) {
        lines = []
        notice = ""
        write()
        // The server turns every kind of text into this one.
        guard let file, let address = URL(string: file.url.replacingOccurrences(of: "/Stream.ass?", with: "/Stream.srt?").replacingOccurrences(of: "/Stream.vtt?", with: "/Stream.srt?")) else { return }
        others.append(Task {
            // The server first has to read the whole film to get at the text inside it, which takes minutes for a big one.
            // What stands in front of a server, such as Cloudflare, gives up before that. The server goes on, so ask again.
            var request = URLRequest(url: address)
            request.timeoutInterval = 900
            let asked = Date.now
            let slow = Task {
                try await Task.sleep(for: .seconds(4))
                if stream?.subtitleFile == file { await say("The subtitles are on their way. For a big film this can take a few minutes.") }
            }
            defer { slow.cancel() }
            var code = 0
            while Date.now.timeIntervalSince(asked) < 1200 {
                let answer = try? await URLSession.shared.data(for: request)
                guard !Task.isCancelled, stream?.subtitleFile == file else { return }
                code = (answer?.1 as? HTTPURLResponse)?.statusCode ?? 0
                if let data = answer?.0, code == 200 {
                    notice = ""
                    lines = SubtitleLine.read(String(decoding: data, as: UTF8.self))
                    log.info("subtitles: \(self.lines.count) lines after \(Int(Date.now.timeIntervalSince(asked))) s")
                    return
                }
                log.info("subtitles: answer \(code) after \(Int(Date.now.timeIntervalSince(asked))) s")
                // 0 is no answer at all, the others are from a server in between that would not wait.
                guard [0, 502, 503, 504, 522, 524].contains(code) else { break }
                try? await Task.sleep(for: .seconds(5))
            }
            guard !Task.isCancelled, stream?.subtitleFile == file else { return }
            slow.cancel()
            await say("Your server could not send these subtitles.")
        })
    }

    private func say(_ text: String) async {
        notice = text
        try? await Task.sleep(for: .seconds(7))
        if notice == text { notice = "" }
    }
}

extension Card {
    /// What the system shows about a film while it plays.
    var words: [AVMetadataItem] {
        let words: [(AVMetadataIdentifier, String)] = [(.commonIdentifierTitle, headline), (.iTunesMetadataTrackSubTitle, subtitle)]
        return words.map { name, text in
            let data = AVMutableMetadataItem()
            data.identifier = name
            data.value = text as NSString
            data.extendedLanguageTag = "und"
            return data
        }
    }
}

/// Asks the server how to play what will probably be played next, while the viewer is still choosing.
@MainActor
final class Ahead {
    private weak var session: Session?
    private var asked: [String: (Task<Stream?, Never>, Date)] = [:]

    init(_ session: Session) { self.session = session }

    func prepare(_ card: Card, _ quality: Int) {
        // What was chosen for one version would not hold for another.
        guard card.playable, !card.audio, quality == 0, let session else { return }
        if let (_, since) = asked[card.id], since.timeIntervalSinceNow > -300 { return }
        // Only the last few, and nothing that is old.
        asked = asked.filter { $0.value.1.timeIntervalSinceNow > -300 }
        let wish = Wish(id: card.id, version: nil, audioOnly: false, audio: nil, subtitles: .suggested, convert: false, maxBitrate: nil, abilities: nil)
        let task = Task { () -> Stream? in
            guard let stream = try? await session.ask({ try $0.stream(wish: wish) }) else { return nil }
            #if os(tvOS)
            if !stream.converted { AetherPlayer.warm(stream, at: card.resumeMs) }
            #endif
            return stream
        }
        asked[card.id] = (task, .now)
    }

    /// Hands it out once: a playback that was over needs a new one.
    func take(_ card: Card, _ version: String?) async -> Stream? {
        guard let (task, since) = asked.removeValue(forKey: card.id), since.timeIntervalSinceNow > -600 else { return nil }
        guard let stream = await task.value, version == nil || version == stream.version else { return nil }
        return stream
    }
}

/// One subtitle of an SRT file. Times are in milliseconds.
struct SubtitleLine: Equatable {
    let start: Int64
    let end: Int64
    let text: String

    static func read(_ file: String) -> [SubtitleLine] {
        let rows = file.replacingOccurrences(of: "\r\n", with: "\n").replacingOccurrences(of: "\u{FEFF}", with: "")
        return rows.components(separatedBy: "\n\n").compactMap { block in
            let rows = block.split(separator: "\n").map(String.init)
            guard let at = rows.firstIndex(where: { $0.contains("-->") }) else { return nil }
            let times = rows[at].components(separatedBy: "-->").compactMap(time)
            let text = rows[(at + 1)...].joined(separator: "\n").replacingOccurrences(of: "<[^>]*>|\\{\\\\[^}]*\\}", with: "", options: .regularExpression)
            return times.count == 2 && !text.isEmpty ? SubtitleLine(start: times[0], end: times[1], text: text) : nil
        }
    }

    /// "01:02:03,450"
    private static func time(_ text: String) -> Int64? {
        let word = text.trimmingCharacters(in: .whitespaces).split(separator: " ").first ?? ""
        let parts = word.replacingOccurrences(of: ",", with: ".").split(separator: ":").compactMap { Double($0) }
        return parts.count == 3 ? Int64(((parts[0] * 60 + parts[1]) * 60 + parts[2]) * 1000) : nil
    }
}
