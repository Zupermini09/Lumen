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

/// A picture from the server; a quiet surface until it is there.
struct Picture: View {
    let address: String?
    var fallback = ""

    var body: some View {
        AsyncImage(url: address.flatMap { URL(string: $0) }, transaction: Transaction(animation: .easeOut(duration: 0.25))) { phase in
            if let image = phase.image { image.resizable().scaledToFill() } else {
                Color.raised.overlay { Text(fallback).font(.text(15, .medium)).foregroundStyle(Color.dim).multilineTextAlignment(.center).padding(8) }
            }
        }
    }
}

/// Art behind a page, dark towards the text.
struct Backdrop: View {
    let address: String?

    var body: some View {
        Color.black.overlay { if address != nil { Picture(address: address).id(address).transition(.opacity) } }
            .clipped()
            .overlay { LinearGradient(stops: [.init(color: .black.opacity(0.35), location: 0), .init(color: .clear, location: 0.3), .init(color: .black.opacity(0.75), location: 0.75), .init(color: .black, location: 1)], startPoint: .top, endPoint: .bottom) }
            .overlay { if Room.tv { LinearGradient(colors: [.black.opacity(0.65), .clear], startPoint: .leading, endPoint: .trailing) } }
            .animation(.easeInOut(duration: 0.4), value: address)
    }
}

struct Facts: View {
    let card: Card
    var body: some View {
        HStack(spacing: 12) {
            ForEach(Array(card.facts.enumerated()), id: \.offset) { Text($0.element) }
            if let rating = card.rating { Label(String(format: "%.1f", rating), systemImage: "star.fill").labelStyle(.titleAndIcon) }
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
        Button(action: act) { Image(systemName: icon) }.accessibilityLabel(name)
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
