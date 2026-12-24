import SwiftUI

private struct Front {
    var libraries: [Card]
    var next: [Card]
    var latest: [Shelf]
}

/// The front page: large art, what to go on with, and what is new.
struct Home: View {
    var body: some View {
        Loaded { catalog in
            let libraries = try catalog.libraries()
            let latest = libraries.compactMap { library in (try? catalog.latest(library: library.id)).map { Shelf(title: "New in \(library.name)", cards: $0) } }
            return Front(libraries: libraries, next: try catalog.upNext(), latest: latest.filter { !$0.cards.isEmpty })
        } content: { front in FrontPage(front: front) }
    }
}

private struct FrontPage: View {
    @Environment(\.play) private var play
    let front: Front
    @State private var shown: String?

    private var top: [Card] { front.next.isEmpty ? front.latest.first?.cards ?? [] : front.next }
    private var card: Card? { top.first { $0.id == shown } ?? top.first }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Room.tv ? 50 : 28) {
                if let card { hero(card) }
                if !front.next.isEmpty { ShelfRow(title: "Up Next", cards: front.next, wide: true, starts: true) }
                ForEach(front.latest, id: \.title) { ShelfRow(title: $0.title, cards: $0.cards) }
            }
            .padding(.bottom, 40)
        }
        .background(alignment: .top) { Backdrop(address: card?.backdrop ?? card?.wide ?? card?.poster).containerRelativeFrame(.vertical).ignoresSafeArea() }
        .background(.black)
        .toolbar {
            ToolbarItemGroup(placement: .topBarLeading) { ForEach(front.libraries) { NavigationLink($0.name, value: Place.library($0)) } }
        }
    }

    private func hero(_ card: Card) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Spacer()
            Text(card.headline).font(.display(Room.tv ? 72 : 34)).lineLimit(2)
            Facts(card: card)
            if let code = card.code { Text("\(code)  \(card.name)").font(.text(Room.tv ? 28 : 15, .semibold)).lineLimit(1) }
            HStack(spacing: Room.tv ? 24 : 10) {
                if card.playable { MainButton(title: card.resumeMs > 0 ? "Resume" : "Play", icon: "play.fill") { play(card) } }
                NavigationLink(value: Place.title(card)) { Label("Details", systemImage: "info.circle") }.font(.text(Room.tv ? 28 : 16, .medium))
            }
        }
        .foregroundStyle(Color.ink).padding(.horizontal, Room.side)
        .containerRelativeFrame(.vertical, alignment: .bottomLeading) { height, _ in height * (Room.tv ? 0.52 : 0.6) }
        .contentShape(Rectangle())
        #if os(iOS)
        .gesture(DragGesture(minimumDistance: 30).onEnded { move in
            guard abs(move.translation.width) > abs(move.translation.height), let at = top.firstIndex(of: card) else { return }
            shown = top[(at + (move.translation.width < 0 ? 1 : top.count - 1)) % top.count].id
        })
        #endif
    }
}

private struct Grid: View {
    let cards: [Card]
    var more: () -> Void = {}

    var body: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: Room.poster), spacing: Room.gap, alignment: .top)], spacing: Room.tv ? 50 : 20) {
            ForEach(cards) { card in Tile(card: card).onAppear { if card.id == cards.last?.id { more() } } }
        }
        .padding(.horizontal, Room.side)
    }
}

/// Everything in a library or a collection, loaded in parts.
struct Library: View {
    @Environment(Session.self) private var session
    let card: Card
    @State private var choice = Choice(order: .name, reverse: false, unwatched: false, genre: nil)
    @State private var cards: [Card] = []
    @State private var total = -1
    @State private var trouble: String?
    /// Goes up when the list starts again, so that a late answer for the old one is thrown away.
    @State private var round = 0
    @State private var busy = false

    private static let part: UInt32 = 60
    private let orders: [(Order, String)] = [(.name, "Name"), (.added, "New"), (.released, "Year"), (.rating, "Rating"), (.length, "Length")]

    var body: some View {
        ScrollView {
            if total < 0 { Waiting(trouble: trouble) { restart() }.frame(minHeight: 400) } else if cards.isEmpty { Text("Nothing here.").foregroundStyle(Color.dim).padding(60) } else { Grid(cards: cards) { load() } }
        }
        .background(.black).navigationTitle(card.name)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Menu {
                    ForEach(orders, id: \.1) { order, name in
                        // The same one again turns it round.
                        Button { choice.reverse = choice.order == order && !choice.reverse; choice.order = order } label: {
                            if choice.order == order { Label(name, systemImage: choice.reverse ? "arrow.up" : "arrow.down") } else { Text(name) }
                        }
                    }
                    Toggle("Not watched", isOn: $choice.unwatched)
                } label: { Label("Sort", systemImage: "line.3.horizontal.decrease") }
            }
        }
        .onAppear { if total < 0 { load() } }
        .onChange(of: choice) { restart() }
    }

    private func restart() {
        round += 1
        cards = []
        total = -1
        trouble = nil
        busy = false
        load()
    }

    private func load() {
        guard !busy, total < 0 || cards.count < total else { return }
        busy = true
        let (card, choice, start, mine) = (card, choice, UInt32(cards.count), round)
        Task {
            let answer: Result<Page, Error>
            do { answer = .success(try await session.ask { try $0.children(parent: card, choice: choice, start: start, limit: Self.part) }) } catch { answer = .failure(error) }
            guard mine == round else { return }
            busy = false
            switch answer {
            case .success(let page):
                let known = Set(cards.map(\.id))
                cards += page.cards.filter { !known.contains($0.id) }
                total = page.cards.isEmpty ? cards.count : Int(page.total)
            case .failure(let error): trouble = error.words
            }
        }
    }
}

struct PersonPage: View {
    let person: Credit
    var body: some View {
        Loaded { try $0.personTitles(person: person.id) } content: { cards in ScrollView { Grid(cards: cards) } }
            .background(.black).navigationTitle(person.name)
    }
}

struct Search: View {
    @Environment(Session.self) private var session
    @State private var term = ""
    @State private var found: [Shelf] = []
    @State private var searched = ""
    @State private var trouble: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                if let trouble { Text(trouble).padding(Room.side) }
                else if found.isEmpty && !searched.isEmpty { Text("Nothing found for “\(searched)”").foregroundStyle(Color.dim).padding(Room.side) }
                ForEach(found, id: \.title) { ShelfRow(title: $0.title, cards: $0.cards) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .background(.black).navigationTitle("Search")
        .searchable(text: $term, prompt: "Films, shows, people")
        .task(id: term) {
            let term = term.trimmingCharacters(in: .whitespaces)
            guard !term.isEmpty else { (found, searched, trouble) = ([], "", nil); return }
            // Waits until the typing stops.
            guard (try? await Task.sleep(for: .milliseconds(300))) != nil else { return }
            do {
                let new = try await session.ask { try $0.search(term: term) }
                if !Task.isCancelled { (found, searched, trouble) = (new, term, nil) }
            } catch { if !Task.isCancelled { trouble = error.words } }
        }
    }
}

struct Settings: View {
    @Environment(Model.self) private var model
    @Environment(Session.self) private var session

    static let qualities = [(0, "Original"), (20_000_000, "20 Mbit/s"), (10_000_000, "10 Mbit/s"), (5_000_000, "5 Mbit/s"), (2_500_000, "2.5 Mbit/s")]

    var body: some View {
        @Bindable var store = model.store
        Form {
            Section(session.account.serverName) { Text(session.account.userName).font(.text(Room.tv ? 32 : 20, .semibold)) }
            Section {
                Picker("Quality", selection: $store.quality) { ForEach(Self.qualities, id: \.0) { Text($0.1).tag($0.0) } }
            } footer: { Text("Lower only helps when the video keeps stopping. Your server then converts it.") }
            Section {
                Picker("Intros and credits", selection: $store.skip) {
                    Text("Show a button").tag(Skip.ask)
                    Text("Skip them").tag(Skip.always)
                    Text("Leave them").tag(Skip.never)
                }
                Toggle("Play the next episode by itself", isOn: $store.autoplay)
            }
            Section { Button("Sign out", role: .destructive) { model.signOut() } }
        }
        .navigationTitle("Settings")
    }
}
