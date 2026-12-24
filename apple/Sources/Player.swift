import AVKit
import SwiftUI

/// The system's own player, with Lumen's buttons in it.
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
    @State private var buttons = true
    #endif

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            if let playing {
                Screen(playing: playing, line: playing.line, stream: playing.stream, quality: playing.quality, action: action(playing))
                    .ignoresSafeArea()
                    #if os(iOS)
                    .simultaneousGesture(TapGesture().onEnded { buttons = true; touches += 1 })
                    .overlay(alignment: .top) { if buttons { top(playing) } }
                    .animation(.easeInOut(duration: 0.2), value: buttons)
                    .task(id: touches) {
                        if (try? await Task.sleep(for: .seconds(4))) != nil { buttons = false }
                    }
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
        .foregroundStyle(Color.ink)
        .onAppear {
            guard playing == nil else { return }
            playing = Playing(session: session, play: play, quality: model.store.quality)
        }
        .onDisappear { playing?.close() }
        .onChange(of: playing?.ended) { _, ended in
            guard ended == true else { return }
            if let next = playing?.next, model.store.autoplay { go(Play(card: next, from: 0)) } else { dismiss() }
        }
        .onChange(of: playing?.segment) { _, segment in
            guard let segment, let playing, model.store.skip == .always, !skipped.contains(segment.startMs), ["Intro", "Recap", "Commercial", "Outro"].contains(segment.kind) else { return }
            if segment.kind == "Outro" && !model.store.autoplay { return }
            jump(playing, segment)
        }
    }

    private func action(_ playing: Playing) -> Action? {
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
    /// Closing, and the choices that the system's player on a phone has no place for.
    private func top(_ playing: Playing) -> some View {
        HStack(spacing: 10) {
            GlassButton(icon: "xmark", name: "Close") { dismiss() }
            if let stream = playing.stream {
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
                } label: {
                    Image(systemName: "captions.bubble").font(.system(size: 18, weight: .medium)).frame(width: 48, height: 48).glass(Circle())
                }
                .accessibilityLabel("Sound, subtitles and quality")
            }
        }
        .padding(.top, 8)
    }
    #endif

    private func jump(_ playing: Playing, _ segment: Segment) {
        skipped.insert(segment.startMs)
        if segment.kind == "Outro", let next = playing.next { go(Play(card: next, from: 0)) } else { playing.seek(segment.endMs) }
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
    let line: String
    let stream: Stream?
    let quality: Int
    let action: Action?

    final class Overlay {
        let line = UILabel()
        let skip = UIButton(type: .system)
        var act: () -> Void = {}
        var shown = ""
        var menus: (Stream?, Int)?
    }

    func makeCoordinator() -> Overlay { Overlay() }

    func makeUIViewController(context: Context) -> AVPlayerViewController {
        let screen = AVPlayerViewController()
        screen.player = playing.player
        #if os(iOS)
        screen.canStartPictureInPictureAutomaticallyFromInline = true
        #endif
        let overlay = context.coordinator
        overlay.line.numberOfLines = 0
        overlay.line.textAlignment = .center
        overlay.line.translatesAutoresizingMaskIntoConstraints = false
        guard let over = screen.contentOverlayView else { return screen }
        over.addSubview(overlay.line)
        NSLayoutConstraint.activate([
            overlay.line.centerXAnchor.constraint(equalTo: over.centerXAnchor),
            overlay.line.widthAnchor.constraint(lessThanOrEqualTo: over.widthAnchor, multiplier: 0.85),
            overlay.line.bottomAnchor.constraint(equalTo: over.bottomAnchor, constant: Room.tv ? -90 : -34),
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
            overlay.skip.bottomAnchor.constraint(equalTo: screen.view.safeAreaLayoutGuide.bottomAnchor, constant: -90),
        ])
        #endif
        return screen
    }

    func updateUIViewController(_ screen: AVPlayerViewController, context: Context) {
        let overlay = context.coordinator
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
                UIAction(title: track.name, subtitle: track.detail, state: track.index == stream.audio ? .on : .off) { _ in playing.pick(audio: track.index, subtitle: stream.subtitle) }
            }))
        }
        if !stream.subtitleTracks.isEmpty {
            let off = UIAction(title: "Off", state: stream.subtitle == nil ? .on : .off) { _ in playing.pick(subtitle: nil) }
            all.append(UIMenu(title: "Subtitles", image: UIImage(systemName: "captions.bubble"), children: [off] + stream.subtitleTracks.map { track in
                UIAction(title: track.name, subtitle: track.detail, state: track.index == stream.subtitle ? .on : .off) { _ in playing.pick(subtitle: track.index) }
            }))
        }
        all.append(UIMenu(title: "Quality", image: UIImage(systemName: "slider.horizontal.3"), children: Settings.qualities.map { bitrate, name in
            UIAction(title: name, state: bitrate == quality ? .on : .off) { _ in playing.pick(quality: bitrate) }
        }))
        return all
    }
    #endif
}
