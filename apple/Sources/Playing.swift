import AVKit
import Observation
import os

private let log = Logger(subsystem: "io.github.zupermini09.lumen", category: "player")

/// One playback: opens the file, has the server convert it when that does not work, and tells the server how far it is.
@MainActor @Observable
final class Playing {
    let card: Card
    @ObservationIgnored let player = AVPlayer()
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
    private(set) var quality: Int

    @ObservationIgnored private var lines: [SubtitleLine] = []
    /// Stands where the subtitles go while there are none to show yet.
    @ObservationIgnored private var notice = ""
    @ObservationIgnored private var audio: Int32?
    @ObservationIgnored private var subtitles = Subtitles.suggested
    @ObservationIgnored private var convert = false
    @ObservationIgnored private var reconnects = 0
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
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback)
        try? AVAudioSession.sharedInstance().setActive(true)
        player.appliesMediaSelectionCriteriaAutomatically = false
        clock = player.addPeriodicTimeObserver(forInterval: CMTime(value: 1, timescale: 4), queue: .main) { [weak self] time in
            MainActor.assumeIsolated { self?.follow(time) }
        }
        watching.append(player.observe(\.timeControlStatus) { [weak self] _, _ in
            Task { @MainActor in if let self, self.announced { self.tell(.progress) } }
        })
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
        trouble = nil
        ended = false
        settled = false
        let wish = Wish(id: card.id, version: version, audioOnly: card.audio, audio: audio, subtitles: subtitles, convert: convert, maxBitrate: quality > 0 ? Int64(quality) : nil, abilities: .here)
        let old = stream
        opening = Task {
            do {
                let new = try await session.ask { catalog in
                    if let old, old.converted, let name = old.session { try? catalog.stopConversion(session: name) }
                    return try catalog.stream(wish: wish)
                }
                guard !Task.isCancelled, !closed else {
                    // Nobody is waiting for this one any more.
                    if new.converted, let name = new.session { try? await session.ask { try $0.stopConversion(session: name) } }
                    return
                }
                guard let address = URL(string: new.url) else { return give("The server sent an address that does not work.") }
                log.info("opening, converted: \(new.converted), \(new.summary, privacy: .public)")
                stream = new
                show(new.subtitleFile)
                let item = AVPlayerItem(url: address)
                let words: [(AVMetadataIdentifier, String)] = [(.commonIdentifierTitle, card.headline), (.iTunesMetadataTrackSubTitle, card.subtitle)]
                item.externalMetadata = words.map { name, text in
                    let data = AVMutableMetadataItem()
                    data.identifier = name
                    data.value = text as NSString
                    data.extendedLanguageTag = "und"
                    return data
                }
                watch(item)
                player.replaceCurrentItem(with: item)
            } catch {
                if !Task.isCancelled { give(error.words) }
            }
        }
    }

    private func watch(_ item: AVPlayerItem) {
        if watching.count > 1 { watching.removeLast() }
        watching.append(item.observe(\.status) { [weak self] item, _ in
            Task { @MainActor in
                guard let self, self.player.currentItem === item else { return }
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
        if position > 0 { _ = await player.seek(to: CMTime(value: position, timescale: 1000), toleranceBefore: .zero, toleranceAfter: .zero) }
        await choose(item)
        guard !closed, player.currentItem === item else { return }
        settled = true
        player.play()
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
        guard settled, !ended, time.isNumeric else { return }
        position = max(0, Int64(time.seconds * 1000))
        let text = lines.last { $0.start <= position && position < $0.end }?.text ?? notice
        if text != line { line = text }
        if player.timeControlStatus == .playing, Date.now.timeIntervalSince(reported) > 10 { tell(.progress) }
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
        } else if convert || card.audio {
            give("“\(card.name)” would not play on this device, and neither did what your server made of it. The file may be damaged. Try another one: if that plays, the problem is this file.")
        } else {
            convert = true
            open()
        }
    }

    private func give(_ reason: String) {
        player.replaceCurrentItem(with: nil)
        trouble = reason
        if announced { tell(.stop) }
        announced = false
    }

    private func tell(_ moment: Moment) {
        guard let stream else { return }
        reported = .now
        if let seen = player.currentItem?.accessLog()?.events.last {
            log.info("at \(self.position / 1000) s: \(seen.numberOfDroppedVideoFrames) frames dropped, \(seen.numberOfStalls) stops, \(Int(seen.observedBitrate / 1_000_000)) Mbit/s of \(Int(seen.indicatedBitrate / 1_000_000)) needed")
        }
        session.progress.tell(moment: moment, id: card.id, stream: stream, positionMs: position, paused: player.timeControlStatus == .paused)
    }

    func again() {
        reconnects = 0
        convert = false
        open()
    }

    func seek(_ ms: Int64) {
        guard settled else { return }
        position = ms
        player.seek(to: CMTime(value: ms, timescale: 1000), toleranceBefore: .zero, toleranceAfter: .zero)
        if announced { tell(.progress) }
    }

    /// What else was chosen has to stay chosen, or the server goes back to its own choice.
    func pick(audio: Int32? = nil, subtitle: Int32?) {
        self.audio = audio ?? stream?.audio
        subtitles = subtitle.map { Subtitles.number(index: $0) } ?? .off
        open()
    }

    func pick(quality: Int) {
        self.quality = quality
        pick(subtitle: stream?.subtitle)
    }

    func close() {
        guard !closed else { return }
        closed = true
        if announced { tell(.stop) }
        announced = false
        opening?.cancel()
        others.forEach { $0.cancel() }
        if let clock { player.removeTimeObserver(clock) }
        if let ending { NotificationCenter.default.removeObserver(ending) }
        watching = []
        player.replaceCurrentItem(with: nil)
        if let stream, stream.converted, let name = stream.session { Task { [session] in try? await session.ask { try $0.stopConversion(session: name) } } }
    }

    /// AVPlayer cannot take a subtitle file next to a video, so Lumen draws those itself.
    private func show(_ file: SubtitleFile?) {
        lines = []
        line = ""
        notice = ""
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
