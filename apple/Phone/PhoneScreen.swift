import AVKit
import SwiftUI

/// The screen while mpv plays: the picture, and Lumen's own buttons over it.
struct PhoneScreen<Choices: View>: View {
    let playing: Playing
    let skip: (name: String, act: () -> Void)?
    let close: () -> Void
    @ViewBuilder let choices: () -> Choices

    @State private var shown = true
    /// Goes up with every touch; the buttons go away a while after the last one.
    @State private var touches = 0
    /// Where the finger holds the bar, from 0 to 1.
    @State private var held: Double?
    @State private var filled = false

    private var length: Int64 { max(playing.card.lengthMs, 1) }
    private var spot: Int64 { held.map { Int64($0 * Double(length)) } ?? playing.position }
    private var film: MPVPlayer? { playing.file as? MPVPlayer }

    var body: some View {
        ZStack {
            if let film { Film(engine: film.engine).id(ObjectIdentifier(film)).ignoresSafeArea() }
            touch.ignoresSafeArea()
            if shown {
                LinearGradient(stops: [.init(color: .black.opacity(0.6), location: 0), .init(color: .black.opacity(0.15), location: 0.35), .init(color: .black.opacity(0.15), location: 0.6), .init(color: .black.opacity(0.75), location: 1)], startPoint: .top, endPoint: .bottom)
                    .ignoresSafeArea().allowsHitTesting(false)
                buttons.transition(.opacity)
            } else if playing.waiting { ProgressView().controlSize(.large).tint(.white) }
        }
        .overlay(alignment: .bottomTrailing) {
            if let skip {
                Button(action: skip.act) { Text(skip.name).font(.text(16, .semibold)).foregroundStyle(.black).padding(.horizontal, 22).frame(height: 46).background(.white, in: Capsule()) }
                    .buttonStyle(.plain).padding(.trailing, 24).padding(.bottom, shown ? 104 : 28)
            }
        }
        .animation(.easeInOut(duration: 0.2), value: shown)
        .statusBarHidden(!shown).persistentSystemOverlays(shown ? .automatic : .hidden)
        .task(id: [touches, playing.paused ? 1 : 0, playing.waiting ? 1 : 0]) {
            guard shown, !playing.paused, !playing.waiting, held == nil else { return }
            if (try? await Task.sleep(for: .seconds(4))) != nil { shown = false }
        }
    }

    /// One tap for the buttons, two on a side for ten seconds, two fingers to fill the screen.
    private var touch: some View {
        GeometryReader { room in
            Color.clear.contentShape(Rectangle())
                .gesture(SpatialTapGesture(count: 2).onEnded { tap in
                    let side = tap.location.x / max(room.size.width, 1)
                    if side < 0.4 { jump(-10_000) } else if side > 0.6 { jump(10_000) } else { playing.toggle() }
                }.exclusively(before: TapGesture().onEnded { shown.toggle(); touches += 1 }))
                .simultaneousGesture(MagnifyGesture().onEnded { pinch in
                    filled = pinch.magnification > 1
                    film?.engine.setZoomedToFill(filled)
                })
        }
        // Whoever cannot see the screen needs a way back to the buttons.
        .accessibilityElement().accessibilityLabel("Show the controls").accessibilityAddTraits(.isButton)
        .accessibilityAction { shown = true; touches += 1 }
        .accessibilityHidden(shown)
    }

    private var buttons: some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                GlassButton(icon: "xmark", name: "Close", act: close)
                Spacer()
                if film?.engine.isPictureInPictureSupported() == true {
                    GlassButton(icon: "pip.enter", name: "Small window") { film?.engine.startPictureInPicture() }
                }
                choices()
            }
            Spacer()
            HStack(spacing: 38) {
                round("gobackward.10", "Back 10 seconds", 58, 24) { jump(-10_000) }
                // Works while it loads too, so that a tap right after a jump is not lost.
                Button { playing.toggle(); touches += 1 } label: {
                    ZStack {
                        if playing.waiting { ProgressView().controlSize(.large).tint(.white) } else {
                            Image(systemName: playing.paused ? "play.fill" : "pause.fill").font(.system(size: 32, weight: .semibold)).frame(width: 78, height: 78).glass(Circle())
                        }
                    }
                    .frame(width: 78, height: 78).contentShape(Circle())
                }
                .buttonStyle(.plain).accessibilityLabel(playing.paused ? "Play" : "Pause")
                round("goforward.10", "Forward 10 seconds", 58, 24) { jump(10_000) }
            }
            Spacer()
            VStack(alignment: .leading, spacing: 8) {
                Text(playing.card.headline).font(.display(19)).lineLimit(1)
                if !playing.card.subtitle.isEmpty { Text(playing.card.subtitle).font(.text(13)).foregroundStyle(.white.opacity(0.75)).lineLimit(1) }
                bar
                HStack {
                    Text(Self.clock(spot))
                    Spacer()
                    Text("−" + Self.clock(length - spot))
                }
                .font(.text(12, .medium)).monospacedDigit().foregroundStyle(.white.opacity(0.8))
            }
        }
        .foregroundStyle(.white).padding(.horizontal, 20).padding(.vertical, 12)
    }

    private func round(_ icon: String, _ name: String, _ size: CGFloat, _ font: CGFloat, _ act: @escaping () -> Void) -> some View {
        Button(action: act) { Image(systemName: icon).font(.system(size: font, weight: .semibold)).frame(width: size, height: size).glass(Circle()).contentShape(Circle()) }
            .buttonStyle(.plain).accessibilityLabel(name)
    }

    private var bar: some View {
        GeometryReader { room in
            let width = max(room.size.width, 1), done = min(max(Double(spot) / Double(length), 0), 1)
            let read = min(max(Double(playing.position + (film?.ahead ?? 0)) / Double(length), done), 1)
            ZStack(alignment: .leading) {
                Capsule().fill(.white.opacity(0.22))
                Capsule().fill(.white.opacity(0.25)).frame(width: width * read)
                Rectangle().fill(.white).frame(width: width * done)
            }
            .frame(height: held == nil ? 6 : 12).clipShape(Capsule()).frame(maxHeight: .infinity)
            .contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 0).onChanged { held = min(max($0.location.x / width, 0), 1) }.onEnded { _ in
                playing.seek(spot)
                held = nil
                touches += 1
            })
            .animation(.spring(duration: 0.25), value: held == nil)
        }
        .frame(height: 30)
        .accessibilityElement().accessibilityLabel("Position").accessibilityValue(Self.clock(spot))
        .accessibilityAdjustableAction { jump($0 == .increment ? 10_000 : -10_000) }
    }

    private func jump(_ ms: Int64) {
        playing.seek(min(max(playing.position + ms, 0), max(length - 1000, 0)))
        touches += 1
    }

    static func clock(_ ms: Int64) -> String {
        let s = max(ms, 0) / 1000
        return s >= 3600 ? String(format: "%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60) : String(format: "%d:%02d", s / 60, s % 60)
    }
}

/// Where mpv draws.
private struct Film: UIViewRepresentable {
    let engine: MPVPlayerEngine

    func makeUIView(context: Context) -> Canvas { Canvas(engine) }
    func updateUIView(_ view: Canvas, context: Context) {}

    final class Canvas: UIView {
        private let engine: MPVPlayerEngine

        init(_ engine: MPVPlayerEngine) {
            self.engine = engine
            super.init(frame: .zero)
            backgroundColor = .black
            clipsToBounds = true
            layer.addSublayer(engine.displayLayer)
        }

        required init?(coder: NSCoder) { nil }

        override func layoutSubviews() {
            super.layoutSubviews()
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            engine.displayLayer.frame = bounds
            engine.displayLayer.contentsScale = traitCollection.displayScale
            engine.syncSubtitleLayerFrame()
            CATransaction.commit()
        }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            engine.setPictureInPictureHostVisible(window != nil)
        }
    }
}
