import SwiftUI
import UIKit

/// Where a page leads to.
enum Place: Hashable {
    case title(Card)
    case library(Card)
    case person(Credit)
}

/// A playback to start. Every start is a new one, also of the same film.
struct Play: Identifiable {
    let id = UUID()
    let card: Card
    let from: Int64
    var version: String?
}

struct Main: View {
    let session: Session
    @State private var play: Play?
    @State private var tab = "home"
    /// On a TV they stand next to Home in the bar at the top.
    @State private var libraries: [Card]

    init(session: Session) {
        self.session = session
        _libraries = State(initialValue: session.front?.libraries ?? [])
    }

    var body: some View {
        TabView(selection: $tab) {
            Stack { Home() }.tabItem { Label("Home", systemImage: "house.fill") }.tag("home")
            ForEach(libraries) { library in Stack { Library(card: library) }.tabItem { Text(library.name) }.tag(library.id) }
            Stack { Search() }.tabItem { Label("Search", systemImage: "magnifyingglass") }.tag("search")
            Stack { Settings() }.tabItem { Label("Settings", systemImage: "slider.horizontal.3") }.tag("settings")
        }
        .task {
            // The front page tells when the server cannot be reached; this only tries again.
            while Room.tv, !Task.isCancelled {
                if let found = try? await session.ask({ try $0.libraries() }) { libraries = found; return }
                try? await Task.sleep(for: .seconds(5))
            }
        }
        .environment(session)
        .environment(\.play, PlayAction { play = $0 })
        // Not with `item:`: that would close and open the whole player between two episodes.
        .fullScreenCover(isPresented: Binding(get: { play != nil }, set: { if !$0 { play = nil } })) {
            if let start = play { Player(play: start) { play = $0 }.id(start.id).environment(session) }
        }
        .onChange(of: play?.id) { _, id in UIApplication.shared.isIdleTimerDisabled = id != nil }
    }

}

/// One tab, and the pages opened from it.
private struct Stack<Content: View>: View {
    @ViewBuilder let content: () -> Content
    @State private var path: [Place] = []

    var body: some View {
        NavigationStack(path: $path) {
            content()
                .navigationDestination(for: Place.self) { place in
                    switch place {
                    case .title(let card): Title(card: card)
                    case .library(let card): Library(card: card, named: true)
                    case .person(let person): PersonPage(person: person)
                    }
                }
                #if os(tvOS)
                .toolbar(path.isEmpty ? .automatic : .hidden, for: .tabBar)
                #endif
        }
        .environment(\.open, OpenAction { path.append($0) })
    }
}

/// Opens a page from places that cannot hold a link, such as a menu.
struct OpenAction {
    var open: (Place) -> Void = { _ in }
    func callAsFunction(_ place: Place) { open(place) }
}

private struct OpenKey: EnvironmentKey { static let defaultValue = OpenAction() }

/// Lets any page start a playback.
struct PlayAction {
    let start: (Play) -> Void
    func callAsFunction(_ card: Card, from: Int64? = nil, version: String? = nil) { start(Play(card: card, from: from ?? card.resumeMs, version: version)) }
}

private struct PlayKey: EnvironmentKey { static let defaultValue = PlayAction { _ in } }
extension EnvironmentValues {
    var open: OpenAction {
        get { self[OpenKey.self] }
        set { self[OpenKey.self] = newValue }
    }
    var play: PlayAction {
        get { self[PlayKey.self] }
        set { self[PlayKey.self] = newValue }
    }
}

/// Asks the server for what a page shows: when it opens, after "Try again", and when something was watched meanwhile.
struct Loaded<Value, Content: View>: View {
    @Environment(Model.self) private var model
    @Environment(Session.self) private var session
    var key = AnyHashable(0)
    /// To show until the server has answered.
    var old: Value?
    let question: (Catalog) throws -> Value
    @ViewBuilder let content: (Value) -> Content
    @State private var value: Value?
    @State private var trouble: String?
    @State private var tries = 0
    /// What `value` is the answer to, and since when.
    @State private var asked: [AnyHashable] = []
    @State private var since = Date.distantPast

    var body: some View {
        Group {
            if let value = value ?? (trouble == nil ? old : nil) { content(value).environment(\.old, self.value == nil) } else { Waiting(trouble: trouble) { trouble = nil; tries += 1 } }
        }
        .task(id: [key, AnyHashable(session.changes), AnyHashable(tries)]) {
            // Coming back to a page starts this too; it should then be as it was left.
            let now = [key, AnyHashable(session.changes), AnyHashable(tries)]
            if value != nil, asked == now, since.timeIntervalSinceNow > -300 { return }
            do {
                let new = try await session.ask(question)
                if !Task.isCancelled { (value, asked, since) = (new, now, .now) }
            } catch Trouble.SignedOut(let reason) { model.signOut(reason) } catch { if value == nil { trouble = error.words } }
        }
    }
}

/// A picture with its name below it.
struct Tile: View {
    @Environment(\.play) private var play
    let card: Card
    var wide = false
    /// As wide as its column, so that three fit on a phone.
    var fills = false
    /// In "Up Next" a press goes on with the film; everywhere else it opens the page about it.
    var starts = false
    /// On the show's own page its name goes without saying.
    var ofShow = false
    var onFocus: (Card) -> Void = { _ in }
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: Room.tv ? 6 : 8) {
            Group {
                if starts && card.playable { Button { play(card) } label: { art } } else { NavigationLink(value: Self.shelves.contains(card.kind) ? Place.library(card) : .title(card)) { art } }
            }
            .tile().focused($focused).accessibilityLabel(name).contextMenu { Marks(card: card, details: starts) }
            .padding(.bottom, Room.tv ? 14 : 0)
            Text(name).font(.text(Room.tv ? 26 : 14, .medium)).foregroundStyle(Color.ink)
            Text(line).font(.text(Room.tv ? 22 : 13)).foregroundStyle(Color.dim)
        }
        .lineLimit(1).frame(width: fills ? nil : width)
        .onChange(of: focused) { _, on in if on { onFocus(card) } }
    }

    /// These hold other things and have no page of their own.
    private static let shelves: Set = ["CollectionFolder", "UserView", "BoxSet", "Folder", "Playlist", "Genre", "Person", "MusicAlbum", "MusicArtist", "PhotoAlbum"]

    private var name: String { ofShow ? card.name : card.headline }
    /// "S1 E3, 19 min left" for what was started, else what it is.
    private var line: String {
        if let left = card.left { return [card.code, left].compactMap { $0 }.joined(separator: ", ") }
        return ofShow ? ([card.code].compactMap { $0 } + card.facts.suffix(1)).joined(separator: "  ") : card.subtitle
    }
    private var width: CGFloat { wide ? Room.still : Room.poster }

    private var art: some View {
        Color.clear.aspectRatio(wide ? 16 / 9 : 2 / 3, contentMode: .fit).frame(width: fills ? nil : width)
            .overlay { Picture(address: wide ? card.wide ?? card.backdrop ?? card.poster : card.poster, fallback: card.name) }
            .overlay(alignment: .bottom) { if let progress = card.progress { Bar(progress: progress).padding(10) } }
            .overlay(alignment: .topTrailing) {
                // Someone who is watching it again is not done with it.
                if card.played, card.progress == nil { Image(systemName: "checkmark").font(.system(size: Room.tv ? 20 : 12, weight: .bold)).padding(Room.tv ? 11 : 7).glass(Circle()).padding(8).accessibilityLabel("Watched") }
                else if card.unwatched > 0 { Text("\(card.unwatched)").font(.text(Room.tv ? 22 : 13, .semibold)).padding(.horizontal, Room.tv ? 14 : 9).padding(.vertical, Room.tv ? 6 : 4).glass().padding(8) }
            }
            .clipShape(RoundedRectangle(cornerRadius: Room.tv ? 24 : 16, style: .continuous))
    }
}

extension Card {
    /// "1 h 5 min left" of what was started and not finished.
    var left: String? {
        guard progress != nil, lengthMs > resumeMs else { return nil }
        let minutes = max(1, (lengthMs - resumeMs + 30_000) / 60_000)
        let words = minutes < 60 ? "\(minutes) min" : minutes % 60 == 0 ? "\(minutes / 60) h" : "\(minutes / 60) h \(minutes % 60) min"
        return words + " left"
    }
}

struct Bar: View {
    let progress: Float
    var body: some View {
        GeometryReader { room in
            Capsule().fill(.white.opacity(0.35)).overlay(alignment: .leading) { Capsule().fill(.white).frame(width: room.size.width * CGFloat(progress)) }
        }
        .frame(height: Room.tv ? 7 : 4)
    }
}

/// "Watched" and "my list", for the menu behind a long press.
struct Marks: View {
    @Environment(Session.self) private var session
    @Environment(\.open) private var open
    let card: Card
    /// For a tile that plays at once, so that its page can be reached too.
    var details = false

    var body: some View {
        if details { Button("Details", systemImage: "info.circle") { open(.title(card)) } }
        Button(card.played ? "Mark as not watched" : "Mark as watched", systemImage: "checkmark") { session.mark(card, played: !card.played) }
        Button(card.favorite ? "Remove from my list" : "Add to my list", systemImage: card.favorite ? "minus" : "plus") { session.mark(card, favorite: !card.favorite) }
    }
}

extension Session {
    func mark(_ card: Card, played: Bool? = nil, favorite: Bool? = nil) {
        Task {
            try? await ask { catalog in
                if let played { try catalog.setPlayed(id: card.id, played: played) }
                if let favorite { try catalog.setFavorite(id: card.id, favorite: favorite) }
            }
            changes += 1
        }
    }
}

struct ShelfRow: View {
    let title: String
    let cards: [Card]
    var wide = false
    var starts = false
    var ofShow = false
    var onFocus: (Card) -> Void = { _ in }

    var body: some View {
        VStack(alignment: .leading, spacing: Room.tv ? 22 : 12) {
            Text(title).font(.display(Room.tv ? 34 : 20)).foregroundStyle(Color.ink).padding(.horizontal, Room.side)
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: Room.gap) { ForEach(cards) { Tile(card: $0, wide: wide, starts: starts && (!Room.tv || $0.kind == "Episode" || $0.progress != nil), ofShow: ofShow, onFocus: onFocus) } }
                    .padding(.horizontal, Room.side)
            }
            .scrollClipDisabled().reachable()
        }
    }
}
