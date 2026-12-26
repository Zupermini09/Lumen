import SwiftUI

// The colours of the other Lumen apps: black and white, the pictures bring the rest.
extension Color {
    static let ink = Color(red: 0.96, green: 0.96, blue: 0.965)
    static let dim = Color(red: 0.66, green: 0.66, blue: 0.68)
    static let raised = Color(red: 0.11, green: 0.11, blue: 0.118)
}

/// Sizes that differ between a phone, a tablet and a TV.
enum Room {
    #if os(tvOS)
    static let tv = true
    static let side: CGFloat = 80, poster: CGFloat = 220, still: CGFloat = 380, gap: CGFloat = 40
    #else
    static let tv = false
    static let side: CGFloat = 20, poster: CGFloat = 118, still: CGFloat = 208, gap: CGFloat = 14
    #endif
}

extension Font {
    static func display(_ size: CGFloat) -> Font { .custom("InterDisplay-Bold", size: size) }
    static func text(_ size: CGFloat, _ weight: Font.Weight = .regular) -> Font {
        .custom(weight == .semibold ? "Inter-SemiBold" : weight == .medium ? "Inter-Medium" : "Inter-Regular", size: size)
    }
}

extension View {
    /// Apple's own glass where the system has it, frosted glass before that.
    @ViewBuilder
    func glass<S: Shape>(_ shape: S = Capsule()) -> some View {
        #if compiler(>=6.2)
        if #available(iOS 26, tvOS 26, *) { glassEffect(.regular, in: shape) } else { background(.ultraThinMaterial, in: shape) }
        #else
        background(.ultraThinMaterial, in: shape)
        #endif
    }

    /// Moves a little towards the viewer when the remote is on it.
    @ViewBuilder
    func tile() -> some View {
        #if os(tvOS)
        buttonStyle(.card)
        #else
        buttonStyle(.plain)
        #endif
    }
}

extension View {
    /// Light text. A TV turns the text on what the remote is on black by itself, and a colour set from outside would stop that.
    @ViewBuilder
    func inked() -> some View {
        #if os(tvOS)
        self
        #else
        foregroundStyle(Color.ink)
        #endif
    }

    /// The remote finds its way in here from anywhere above or below, not only from right over it.
    @ViewBuilder
    func reachable() -> some View {
        #if os(tvOS)
        focusSection()
        #else
        self
        #endif
    }

    /// Tells whether a page is scrolled down, so that the art behind it can step back for the text. On a TV the focus tells that.
    @ViewBuilder
    func scrolled(_ low: Binding<Bool>) -> some View {
        #if os(tvOS)
        self
        #else
        background { GeometryReader { room in Color.clear.onChange(of: room.frame(in: .scrollView).minY < -90) { _, new in low.wrappedValue = new } } }
        #endif
    }

    /// Behind a whole page. On a phone it is as high as the screen, on a TV it also covers the edges.
    @ViewBuilder
    func behind() -> some View {
        #if os(tvOS)
        ignoresSafeArea()
        #else
        containerRelativeFrame(.vertical).ignoresSafeArea()
        #endif
    }
}

/// A round face that grows under the remote. The system's own style would put a white square behind it.
struct FaceStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View { Face(configuration: configuration) }

    private struct Face: View {
        @Environment(\.isFocused) private var focused
        let configuration: Configuration

        var body: some View {
            configuration.label
                .scaleEffect(configuration.isPressed ? 1.02 : focused ? 1.12 : 1)
                .opacity(focused || !Room.tv ? 1 : 0.8)
                .shadow(color: .black.opacity(focused ? 0.5 : 0), radius: 24, y: 14)
                .animation(.spring(duration: 0.28), value: focused)
        }
    }
}

/// The edge of a face while the remote is on it.
struct Ring: View {
    @Environment(\.isFocused) private var focused
    var body: some View { Circle().strokeBorder(.white, lineWidth: 5).padding(-9).opacity(focused ? 1 : 0) }
}

/// A picture from the server; a quiet surface until it is there.
struct Picture: View {
    let address: String?
    var fallback = ""
    var font = Font.text(Room.tv ? 24 : 15, .medium)

    @State private var image: UIImage?
    @State private var shown: String?

    var body: some View {
        ZStack {
            if let image = shown == address ? image : Pictures.at(address) { Image(uiImage: image).resizable().scaledToFill().transition(.opacity) } else {
                Color.raised.overlay { Text(fallback).font(font).foregroundStyle(Color.dim).multilineTextAlignment(.center).padding(8) }
            }
        }
        .task(id: address) {
            guard let address, shown != address else { return }
            // Pictures that are there already do not fade in again.
            if let known = Pictures.at(address) { (image, shown) = (known, address); return }
            guard let new = await Pictures.get(address), !Task.isCancelled else { return }
            withAnimation(.easeOut(duration: 0.25)) { (image, shown) = (new, address) }
        }
    }
}

#if os(tvOS)
/// The name of a page. The system's own is grey and in the middle, away from what it belongs to.
struct Heading: View {
    let text: String
    var body: some View { Text(text).font(.display(56)).foregroundStyle(Color.ink).lineLimit(1) }
}
#endif

/// Art behind a page, dark towards the text. It changes once the new one is there, never to black.
struct Backdrop: View {
    let address: String?
    @State private var image: UIImage?

    var body: some View {
        Color.black.overlay { if let image { Image(uiImage: image).resizable().scaledToFill().id(image).transition(.opacity) } }
            .clipped()
            .overlay { LinearGradient(stops: [.init(color: .black.opacity(0.35), location: 0), .init(color: .clear, location: 0.3), .init(color: .black.opacity(0.75), location: 0.75), .init(color: .black, location: 1)], startPoint: .top, endPoint: .bottom) }
            .overlay { if Room.tv { LinearGradient(colors: [.black.opacity(0.65), .clear], startPoint: .leading, endPoint: .trailing) } }
            // As one picture, so that dimming it does not show the edge under the gradient.
            .compositingGroup()
            .animation(.easeInOut(duration: 0.4), value: image)
            .task(id: address) {
                // While the remote runs along the shelf the picture stays.
                if image != nil, (try? await Task.sleep(for: .milliseconds(160))) == nil { return }
                guard let address else { image = nil; return }
                if let new = await Pictures.get(address), !Task.isCancelled { image = new }
            }
    }
}

struct Facts: View {
    let card: Card
    var body: some View {
        HStack(spacing: Room.tv ? 22 : 12) {
            ForEach(Array(card.facts.enumerated()), id: \.offset) { Text($0.element) }
            if let rating = card.rating {
                HStack(spacing: Room.tv ? 8 : 5) { Image(systemName: "star.fill").imageScale(.small).accessibilityHidden(true); Text(String(format: "%.1f", rating)) }
            }
        }
        .font(.text(Room.tv ? 26 : 14)).foregroundStyle(Color.ink.opacity(0.85)).lineLimit(1)
    }
}

/// The white button: what most people came for.
struct MainButton: View {
    let title: String
    var icon: String?
    let act: () -> Void

    var body: some View {
        #if os(tvOS)
        Button(action: act) { label }
        #else
        Button(action: act) { label.foregroundStyle(.black).padding(.horizontal, 26).frame(minHeight: 48).background(.white, in: Capsule()) }.buttonStyle(.plain)
        #endif
    }

    private var label: some View {
        HStack(spacing: 10) {
            if let icon { Image(systemName: icon) }
            Text(title).font(.text(Room.tv ? 30 : 16, .semibold))
        }
    }
}

struct GlassButton: View {
    let icon: String
    let name: String
    let act: () -> Void

    var body: some View {
        #if os(tvOS)
        Button(action: act) { Image(systemName: icon).frame(width: 34, height: 34) }.buttonBorderShape(.circle).accessibilityLabel(name)
        #else
        Button(action: act) { Image(systemName: icon).font(.system(size: 18, weight: .medium)).frame(width: 48, height: 48).glass(Circle()) }
            .buttonStyle(.plain).accessibilityLabel(name)
        #endif
    }
}

/// Shows that a page is loading, or what went wrong.
struct Waiting: View {
    let trouble: String?
    let again: () -> Void

    var body: some View {
        VStack(spacing: 20) {
            if let trouble {
                Text(trouble).font(.text(Room.tv ? 28 : 16)).multilineTextAlignment(.center).frame(maxWidth: 520)
                MainButton(title: "Try again", act: again)
            } else { ProgressView() }
        }
        .padding(Room.side).frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
