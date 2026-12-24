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

    var body: some View {
        TabView {
            page { Home() }.tabItem { Label("Home", systemImage: "house.fill") }
            page { Search() }.tabItem { Label("Search", systemImage: "magnifyingglass") }
            page { Settings() }.tabItem { Label("Settings", systemImage: "slider.horizontal.3") }
        }
        .environment(session)
        .environment(\.play, PlayAction { play = $0 })
        // Not with `item:`: that would close and open the whole player between two episodes.
        .fullScreenCover(isPresented: Binding(get: { play != nil }, set: { if !$0 { play = nil } })) {
            if let start = play { Player(play: start) { play = $0 }.id(start.id).environment(session) }
        }
        .onChange(of: play?.id) { _, id in UIApplication.shared.isIdleTimerDisabled = id != nil }
    }

    private func page<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        NavigationStack {
            content()
                .navigationDestination(for: Place.self) { place in
                    switch place {
                    case .title(let card): Title(card: card)
                    case .library(let card): Library(card: card)
                    case .person(let person): PersonPage(person: person)
                    }
                }
        }
    }
}

/// Lets any page start a playback.
struct PlayAction {
    let start: (Play) -> Void
    func callAsFunction(_ card: Card, from: Int64? = nil, version: String? = nil) { start(Play(card: card, from: from ?? card.resumeMs, version: version)) }
}

private struct PlayKey: EnvironmentKey { static let defaultValue = PlayAction { _ in } }
extension EnvironmentValues {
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
    let question: (Catalog) throws -> Value
    @ViewBuilder let content: (Value) -> Content
    @State private var value: Value?
    @State private var trouble: String?
    @State private var tries = 0

    var body: some View {
        Group {
            if let value { content(value) } else { Waiting(trouble: trouble) { trouble = nil; tries += 1 } }
        }
        .task(id: [key, AnyHashable(session.changes), AnyHashable(tries)]) {
            do {
                let new = try await session.ask(question)
                if !Task.isCancelled { value = new }
            } catch Trouble.SignedOut(let reason) { model.signOut(reason) } catch { if value == nil { trouble = error.words } }
        }
    }
}

/// A picture with its name below it.
struct Tile: View {
    @Environment(\.play) private var play
    let card: Card
    var wide = false
    /// In "Up Next" a press goes on with the film; everywhere else it opens the page about it.
    var starts = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Group {
                if starts && card.playable { Button { play(card) } label: { art } } else { NavigationLink(value: Self.shelves.contains(card.kind) ? Place.library(card) : .title(card)) { art } }
            }
            .tile().accessibilityLabel(card.headline).contextMenu { Marks(card: card) }
            Text(card.headline).font(.text(Room.tv ? 26 : 14, .medium)).foregroundStyle(Color.ink)
            Text(card.subtitle).font(.text(Room.tv ? 22 : 13)).foregroundStyle(Color.dim)
        }
        .lineLimit(1).frame(width: width)
    }

    /// These hold other things and have no page of their own.
    private static let shelves: Set = ["CollectionFolder", "UserView", "BoxSet", "Folder", "Playlist", "Genre", "Person", "MusicAlbum", "MusicArtist", "PhotoAlbum"]

    private var width: CGFloat { wide ? Room.still : Room.poster }

    private var art: some View {
        Picture(address: wide ? card.wide ?? card.backdrop ?? card.poster : card.poster, fallback: card.name)
            .frame(width: width, height: wide ? width * 9 / 16 : width * 3 / 2)
            .overlay(alignment: .bottom) { if let progress = card.progress { Bar(progress: progress).padding(10) } }
            .overlay(alignment: .topTrailing) {
                if card.played { Image(systemName: "checkmark").font(.system(size: 12, weight: .bold)).padding(7).glass(Circle()).padding(8) }
                else if card.unwatched > 0 { Text("\(card.unwatched)").font(.text(13, .semibold)).padding(.horizontal, 9).padding(.vertical, 4).glass().padding(8) }
            }
            .clipShape(RoundedRectangle(cornerRadius: Room.tv ? 24 : 16, style: .continuous))
    }
}

struct Bar: View {
    let progress: Float
    var body: some View {
        GeometryReader { room in
            Capsule().fill(.white.opacity(0.35)).overlay(alignment: .leading) { Capsule().fill(.white).frame(width: room.size.width * CGFloat(progress)) }
        }
        .frame(height: 4)
    }
}

/// "Watched" and "my list", for the menu behind a long press.
struct Marks: View {
    @Environment(Session.self) private var session
    let card: Card

    var body: some View {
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

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(title).font(.display(Room.tv ? 34 : 20)).foregroundStyle(Color.ink).padding(.horizontal, Room.side)
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: Room.gap) { ForEach(cards) { Tile(card: $0, wide: wide, starts: starts) } }
                    .padding(.horizontal, Room.side)
            }
            .scrollClipDisabled()
        }
    }
}
