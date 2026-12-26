import AVKit
import SwiftUI

/// The system's own player with Lumen's buttons in it, or on a phone the screen for mpv.
struct Player: View {
    @Environment(Model.self) private var model
    @Environment(Session.self) private var session
    @Environment(\.dismiss) private var dismiss
    let play: Play
    /// Starts another one in the place of this one.
    let go: (Play) -> Void
    @State private var playing: Playing?
    @State private var skipped: Set<Int64> = []
    #if os(iOS)
    /// Goes up with every touch; the buttons at the top go away a while after the last one.
    @State private var touches = 0
    @State private var buttons = false
    @Environment(\.verticalSizeClass) private var height
    #else
    /// The remote's arrows move nothing while the skip button is there, so it goes away after a while.
    @State private var offered = false
    #endif

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            if let playing {
                #if os(iOS)
                if playing.way == .file {
                    PhoneScreen(playing: playing, skip: action(playing).map { ($0.name, $0.act) }, close: { dismiss() }) { if let stream = playing.stream { choices(playing, stream) } }
                } else { screen(playing) }
                #else
                screen(playing)
                #endif
                if let trouble = playing.trouble {
                    VStack(spacing: 20) {
                        Text(trouble).font(.text(Room.tv ? 28 : 16)).multilineTextAlignment(.center).frame(maxWidth: 520)
                        HStack(spacing: 14) {
                            MainButton(title: "Try again") { playing.again() }
                            Button("Close") { dismiss() }.font(.text(Room.tv ? 30 : 16, .medium)).padding(.horizontal, 12)
                        }
                    }
                    .padding(Room.side).frame(maxWidth: .infinity, maxHeight: .infinity).background(.black)
                }
            }
        }
        .inked()
        .onAppear {
            guard playing == nil else { return }
            playing = Playing(session: session, play: play, quality: model.store.quality)
        }
        .onDisappear { playing?.close() }
        #if os(tvOS)
        .task(id: playing?.segment) {
            offered = playing?.segment != nil
            if offered, (try? await Task.sleep(for: .seconds(15))) != nil { offered = false }
        }
        #endif
        .onChange(of: playing?.ended) { _, ended in
            guard ended == true else { return }
            if let playing, let next = playing.next, model.store.autoplay { follow(playing, next) } else { dismiss() }
        }
        .onChange(of: playing?.segment) { _, segment in
            guard let segment, let playing, model.store.skip == .always, !skipped.contains(segment.startMs), ["Intro", "Recap", "Commercial", "Outro"].contains(segment.kind) else { return }
            if segment.kind == "Outro" && !model.store.autoplay { return }
            jump(playing, segment)
        }
    }

    private func screen(_ playing: Playing) -> some View {
        Screen(playing: playing, player: playing.player, line: playing.line, pictures: playing.pictures, returns: playing.returns, stream: playing.stream, quality: playing.quality, action: action(playing))
            .ignoresSafeArea()
            #if os(iOS)
            .simultaneousGesture(TapGesture().onEnded { buttons = true; touches += 1 })
            // Only out of sight and not gone, or a menu that is open would close with it.
            .overlay(alignment: .top) { top(playing).opacity(buttons ? 1 : 0).allowsHitTesting(buttons) }
            .animation(.easeInOut(duration: 0.2), value: buttons)
            .task(id: touches) {
                if (try? await Task.sleep(for: .seconds(4))) != nil { buttons = false }
            }
            #endif
    }

    private func action(_ playing: Playing) -> Action? {
        #if os(tvOS)
        guard offered else { return nil }
        #endif
        guard model.store.skip != .never, playing.trouble == nil, let segment = playing.segment else { return nil }
        let name = switch segment.kind {
        case "Outro": playing.next != nil ? "Next episode" : "Skip credits"
        case "Intro": "Skip intro"
        case "Recap": "Skip recap"
        default: "Skip"
        }
        return Action(name: name) { jump(playing, segment) }
    }

    #if os(iOS)
    private func choices(_ playing: Playing, _ stream: Stream) -> some View {
        Menu {
            if stream.audioTracks.count > 1 {
                Picker("Sound", selection: Binding<Int32?>(get: { stream.audio }, set: { playing.pick(audio: $0, subtitle: stream.subtitle) })) {
                    ForEach(stream.audioTracks, id: \.index) { Text($0.name).tag(Int32?.some($0.index)) }
                }
                .pickerStyle(.menu)
            }
            if !stream.subtitleTracks.isEmpty {
                Picker("Subtitles", selection: Binding<Int32?>(get: { stream.subtitle }, set: { playing.pick(subtitle: $0) })) {
                    Text("Off").tag(Int32?.none)
                    ForEach(stream.subtitleTracks, id: \.index) { Text($0.name).tag(Int32?.some($0.index)) }
                }
                .pickerStyle(.menu)
            }
            Picker("Quality", selection: Binding(get: { playing.quality }, set: { playing.pick(quality: $0) })) {
                ForEach(Settings.qualities, id: \.0) { Text($0.1).tag($0.0) }
            }
            .pickerStyle(.menu)
            // Only the system's own player can send the picture to a TV.
            if playing.way == .file { Button("Play on a TV with AirPlay", systemImage: "airplay.video") { playing.leave() } }
        } label: {
            Image(systemName: "captions.bubble").font(.system(size: 18, weight: .medium)).frame(width: playing.way == .file ? 48 : 44, height: playing.way == .file ? 48 : 44).glass(Circle())
        }
        .accessibilityLabel("Sound, subtitles and quality")
    }

    /// The choices that the system's player on a phone has no place for, in line with its own buttons.
    private func top(_ playing: Playing) -> some View {
        Group {
            if let stream = playing.stream {
                choices(playing, stream)
            } else {
                // The system brings a button for this once there is a film.
                GlassButton(icon: "xmark", name: "Close") { dismiss() }
            }
        }
        // On its side a phone has no safe area at the top, but the system keeps away from the edge.
        .padding(.top, height == .compact ? 24 : 0)
    }
    #endif

    private func follow(_ playing: Playing, _ next: Card) {
        playing.goesOn = true
        go(Play(card: next, from: 0))
    }

    private func jump(_ playing: Playing, _ segment: Segment) {
        skipped.insert(segment.startMs)
        if segment.kind == "Outro", let next = playing.next { follow(playing, next) } else { playing.seek(segment.endMs) }
    }
}

/// A button that the player shows for a while.
private struct Action {
    let name: String
    let act: () -> Void
}

private struct Screen: UIViewControllerRepresentable {
    let playing: Playing
    // Passed on by themselves, so that a change of one of them reaches the player.
    let player: AVPlayer
    let line: String
    let pictures: [SubtitlePicture]
    let returns: Int
    let stream: Stream?
    let quality: Int
    let action: Action?

    final class Overlay: NSObject, AVPlayerViewControllerDelegate {
        let line = UILabel()
        let pictures = PictureLines()
        var low: NSLayoutConstraint?
        let skip = UIButton(type: .system)
        var act: () -> Void = {}
        var shown = ""
        var returns = 0
        var menus: (Stream?, Int)?

        #if os(tvOS)
        weak var engine: AetherPlayer?
        func playerViewControllerWillStartPictureInPicture(_ screen: AVPlayerViewController) { MainActor.assumeIsolated { engine?.small = true } }
        func playerViewControllerDidStopPictureInPicture(_ screen: AVPlayerViewController) { MainActor.assumeIsolated { engine?.small = false } }

        /// The subtitles make room for the bar at the bottom.
        func playerViewController(_ screen: AVPlayerViewController, willTransitionToVisibilityOfTransportBar visible: Bool, with coordinator: any AVPlayerViewControllerAnimationCoordinator) {
            low?.constant = visible ? -340 : -90
            coordinator.addCoordinatedAnimations { screen.contentOverlayView?.layoutIfNeeded() }
        }
        #endif
    }

    func makeCoordinator() -> Overlay { Overlay() }

    func makeUIViewController(context: Context) -> AVPlayerViewController {
        let screen = AVPlayerViewController()
        screen.player = player
        #if os(iOS)
        screen.canStartPictureInPictureAutomaticallyFromInline = true
        #endif
        let overlay = context.coordinator
        #if os(tvOS)
        screen.delegate = overlay
        // Lumen has its own menu for them, with the names from the server. This leaves the system's one out.
        screen.allowedSubtitleOptionLanguages = ["zxx"]
        #endif
        overlay.line.numberOfLines = 0
        overlay.line.textAlignment = .center
        overlay.line.translatesAutoresizingMaskIntoConstraints = false
        guard let over = screen.contentOverlayView else { return screen }
        overlay.pictures.frame = over.bounds
        overlay.pictures.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        over.addSubview(overlay.pictures)
        over.addSubview(overlay.line)
        let low = overlay.line.bottomAnchor.constraint(equalTo: over.bottomAnchor, constant: Room.tv ? -90 : -34)
        overlay.low = low
        NSLayoutConstraint.activate([
            overlay.line.centerXAnchor.constraint(equalTo: over.centerXAnchor),
            overlay.line.widthAnchor.constraint(lessThanOrEqualTo: over.widthAnchor, multiplier: 0.85),
            low,
        ])
        #if os(iOS)
        overlay.skip.configuration = .borderedProminent()
        overlay.skip.configuration?.cornerStyle = .capsule
        overlay.skip.tintColor = .white
        overlay.skip.translatesAutoresizingMaskIntoConstraints = false
        overlay.skip.addAction(UIAction { _ in overlay.act() }, for: .touchUpInside)
        screen.view.addSubview(overlay.skip)
        NSLayoutConstraint.activate([
            overlay.skip.trailingAnchor.constraint(equalTo: screen.view.safeAreaLayoutGuide.trailingAnchor, constant: -20),
            overlay.skip.bottomAnchor.constraint(equalTo: screen.view.safeAreaLayoutGuide.bottomAnchor, constant: -122),
        ])
        #endif
        return screen
    }

    func updateUIViewController(_ screen: AVPlayerViewController, context: Context) {
        let overlay = context.coordinator
        if screen.player !== player || overlay.returns != returns {
            overlay.returns = returns
            #if os(tvOS)
            // The engine sets the TV to Dolby Vision or HDR itself, before the film starts; two that do it get in each other's way.
            // The system only lets this be changed while the screen has no player, and ends the app otherwise.
            screen.player = nil
            screen.appliesPreferredDisplayCriteriaAutomatically = playing.file == nil
            #endif
            screen.player = player
        }
        overlay.pictures.show(pictures, over: player.currentItem?.presentationSize ?? .zero)
        #if os(tvOS)
        overlay.engine = playing.file as? AetherPlayer
        #endif
        overlay.line.attributedText = NSAttributedString(string: line, attributes: [
            .font: UIFont(name: "Inter-SemiBold", size: Room.tv ? 50 : 20) ?? .systemFont(ofSize: Room.tv ? 50 : 20, weight: .semibold),
            .foregroundColor: UIColor.white, .strokeColor: UIColor.black, .strokeWidth: -3,
        ])
        overlay.act = action?.act ?? {}
        #if os(iOS)
        overlay.skip.isHidden = action == nil
        overlay.skip.configuration?.title = action?.name
        overlay.skip.configuration?.baseForegroundColor = .black
        #else
        if overlay.shown != action?.name ?? "" {
            overlay.shown = action?.name ?? ""
            screen.contextualActions = action.map { action in [UIAction(title: action.name) { _ in overlay.act() }] } ?? []
        }
        // Setting them closes a menu that is open, so only when something is different.
        if overlay.menus == nil || overlay.menus?.0 != stream || overlay.menus?.1 != quality {
            overlay.menus = (stream, quality)
            screen.transportBarCustomMenuItems = menus
        }
        #endif
    }

    /// Sound, subtitles and quality, in the bar at the bottom of the player on Apple TV.
    #if os(tvOS)
    private var menus: [UIMenuElement] {
        guard let stream else { return [] }
        let playing = playing
        var all: [UIMenuElement] = []
        if stream.audioTracks.count > 1 {
            all.append(UIMenu(title: "Sound", image: UIImage(systemName: "speaker.wave.2"), children: stream.audioTracks.map { track in
                UIAction(title: track.name, subtitle: track.detail.isEmpty ? nil : track.detail, state: track.index == stream.audio ? .on : .off) { _ in playing.pick(audio: track.index, subtitle: stream.subtitle) }
            }))
        }
        if !stream.subtitleTracks.isEmpty {
            let off = UIAction(title: "Off", state: stream.subtitle == nil ? .on : .off) { _ in playing.pick(subtitle: nil) }
            all.append(UIMenu(title: "Subtitles", image: UIImage(systemName: "captions.bubble"), children: [off] + stream.subtitleTracks.map { track in
                UIAction(title: track.name, subtitle: track.detail.isEmpty ? nil : track.detail, state: track.index == stream.subtitle ? .on : .off) { _ in playing.pick(subtitle: track.index) }
            }))
        }
        all.append(UIMenu(title: "Quality", image: UIImage(systemName: "slider.horizontal.3"), children: Settings.qualities.map { bitrate, name in
            UIAction(title: name, state: bitrate == quality ? .on : .off) { _ in playing.pick(quality: bitrate) }
        }))
        return all
    }
    #endif
}

/// Subtitles that are pictures, where the disc wants them.
private final class PictureLines: UIView {
    func show(_ pictures: [SubtitlePicture], over size: CGSize) {
        isUserInteractionEnabled = false
        guard pictures.count + subviews.count > 0 else { return }
        subviews.forEach { $0.removeFromSuperview() }
        let film = size.width > 0 && size.height > 0 ? AVMakeRect(aspectRatio: size, insideRect: bounds) : bounds
        for picture in pictures {
            // The canvas is as wide as the film, but can be higher when black bars were cut off.
            let shape = picture.canvas.width > 0 ? picture.canvas.height / picture.canvas.width : film.height / max(film.width, 1)
            let high = film.width * shape
            let view = UIImageView(image: UIImage(cgImage: picture.image))
            view.frame = CGRect(x: film.minX + picture.place.minX * film.width, y: film.midY - high / 2 + picture.place.minY * high, width: picture.place.width * film.width, height: picture.place.height * high)
            addSubview(view)
        }
    }
}
