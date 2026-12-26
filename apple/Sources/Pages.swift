import SwiftUI

/// The front page: large art, what to go on with, and what is new.
struct Home: View {
    @Environment(Session.self) private var session

    var body: some View {
        Loaded(old: session.front) { try $0.front() } content: { front in FrontPage(front: front) }
    }
}

private struct FrontPage: View {
    @Environment(\.play) private var start
    @Environment(\.old) private var old
    @Environment(Model.self) private var model
    @Environment(Session.self) private var session
    let front: Front
    @State private var shown: String?
    /// The remote is on one of the lower shelves, or the page is scrolled down.
    @State private var low = false
    @State private var asking = false

    /// From a page of last time only after asking how far it is by now: it may have gone on in another room.
    private var play: PlayAction {
        guard old else { return start }
        return PlayAction { [start, session] wanted in
            // A second press while it asks changes nothing.
            guard !asking else { return }
            asking = true
            Task {
                let now = try? await session.ask { try $0.details(id: wanted.card.id).card }
                asking = false
                start.start(Play(card: now ?? wanted.card, from: now?.resumeMs ?? wanted.from, version: wanted.version))
            }
        }
    }
    private var top: [Card] { front.next.isEmpty ? front.latest.first?.cards ?? [] : front.next }
    private var card: Card? { top.first { $0.id == shown } ?? top.first }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Room.tv ? 50 : 28) {
                if let card { hero(card) }
                if !front.next.isEmpty { ShelfRow(title: "Up Next", cards: front.next, wide: true, starts: true) { shown = $0.id; if Room.tv { low = false } } }
                ForEach(front.latest, id: \.title) { shelf in
                    ShelfRow(title: shelf.title, cards: shelf.cards) { card in
                        // With nothing to go on with, the first shelf is the one that leads.
                        let leads = front.next.isEmpty && shelf.title == front.latest.first?.title
                        if leads { shown = card.id }
                        if Room.tv { low = !leads }
                    }
                }
            }
            .padding(.bottom, 40).scrolled($low)
        }
        .environment(\.play, play)
        .background(alignment: .top) {
            Backdrop(address: card?.backdrop ?? card?.wide ?? card?.poster).behind()
                .opacity(low ? 0.2 : 1).animation(.easeInOut(duration: 0.4), value: low)
        }
        .background(.black)
        // A press on it plays at once, so it is made ready as soon as someone stays on it.
        .task(id: [card?.id, old ? "old" : nil, card.map { "\($0.resumeMs)" }]) {
            guard !old, let card, front.next.contains(card), (try? await Task.sleep(for: .milliseconds(400))) != nil else { return }
            session.ahead.prepare(card, model.store.quality)
        }
        .onChange(of: old ? nil : front, initial: true) { _, new in if let new { Kept.keep(new, session.account.userId) } }
        // So that the art changes at once when the next one is chosen.
        .task(id: old) { if !old { for card in top.prefix(6).dropFirst() { if let art = card.backdrop ?? card.wide { await Pictures.fetch(art) } } } }
        .onChange(of: card?.backdrop ?? card?.wide, initial: true) { _, art in if let art { model.store.picture = art } }
        #if os(iOS)
        .toolbar {
            ToolbarItemGroup(placement: .topBarLeading) { ForEach(front.libraries) { NavigationLink($0.name, value: Place.library($0)) } }
        }
        #endif
    }

    private func hero(_ card: Card) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Spacer()
            Text(card.headline).font(.display(Room.tv ? 72 : 34)).lineLimit(2)
            Facts(card: card)
            if let code = card.code { Text("\(code)  \(card.name)").font(.text(Room.tv ? 28 : 15, .semibold)).lineLimit(1) }
            #if os(tvOS)
            // The shelf itself starts things; buttons up here would only be in the way of the remote.
            if !card.overview.isEmpty { Text(card.overview).font(.text(26)).foregroundStyle(Color.ink.opacity(0.86)).lineLimit(3).frame(maxWidth: 900, alignment: .leading) }
            #else
            HStack(spacing: 10) {
                if card.playable { MainButton(title: card.resumeMs > 0 ? "Resume" : "Play", icon: "play.fill") { play(card) } }
                NavigationLink(value: Place.title(card)) { Label("Details", systemImage: "info.circle") }.font(.text(16, .medium))
            }
            #endif
        }
        .foregroundStyle(Color.ink).padding(.horizontal, Room.side)
        .containerRelativeFrame(.vertical, alignment: .bottomLeading) { height, _ in height * (Room.tv ? 0.56 : 0.6) }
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
        // Early enough that the end is not seen.
        let near = Set(cards.suffix(24).prefix(1).map(\.id) + cards.suffix(1).map(\.id))
        LazyVGrid(columns: [GridItem(.adaptive(minimum: Room.tv ? Room.poster : 100), spacing: Room.gap, alignment: .top)], spacing: Room.tv ? 50 : 20) {
            ForEach(cards) { card in Tile(card: card, fills: !Room.tv).onAppear { if near.contains(card.id) { more() } } }
        }
        .padding(.horizontal, Room.side).reachable()
    }
}

/// Everything in a library or a collection, loaded in parts.
struct Library: View {
    @Environment(Session.self) private var session
    let card: Card
    /// On the TV a tab says the name already; a page opened from elsewhere has to say it itself.
    var named = false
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
            #if os(tvOS)
            HStack { if named { Heading(text: card.name) }; Spacer(); sort }.padding(.horizontal, Room.side).padding(.bottom, 30).focusSection()
            #endif
            if total < 0 { Waiting(trouble: trouble) { restart() }.frame(minHeight: 400) } else if cards.isEmpty { Text("Nothing here.").foregroundStyle(Color.dim).padding(60) } else { Grid(cards: cards) { load() } }
        }
        .background(.black)
        #if os(iOS)
        .navigationTitle(card.name)
        .toolbar { ToolbarItem(placement: .topBarTrailing) { sort } }
        #endif
        .onAppear { if total < 0 { load() } }
        .onChange(of: choice) { restart() }
        .onChange(of: session.changes) { refresh() }
    }

    private var sort: some View {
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

    private func restart() {
        round += 1
        cards = []
        total = -1
        trouble = nil
        busy = false
        load()
    }

    /// Something was watched: the same cards again, with what is true about them now.
    private func refresh() {
        guard total >= 0, !cards.isEmpty, !busy else { return }
        let (card, choice, count, mine) = (card, choice, UInt32(cards.count), round)
        Task {
            guard let page = try? await session.ask({ try $0.children(parent: card, choice: choice, start: 0, limit: count) }), mine == round, cards.count == Int(count) else { return }
            (cards, total) = (page.cards, Int(page.total))
        }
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
        Loaded { try $0.personTitles(person: person.id) } content: { cards in
            ScrollView {
                #if os(tvOS)
                Heading(text: person.name).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, Room.side).padding(.bottom, 30)
                #endif
                Grid(cards: cards)
            }
        }
        .background(.black)
        #if os(iOS)
        .navigationTitle(person.name)
        #endif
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

    static let qualities = [(0, "Original"), (20_000_000, "High, 20 Mbit/s"), (10_000_000, "Good, 10 Mbit/s"), (5_000_000, "Medium, 5 Mbit/s"), (2_500_000, "Low, 2.5 Mbit/s")]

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
                    // In the app's white its white knob would not be seen.
                    .tint(.green)
            }
            Section { Button("Sign out", role: .destructive) { model.signOut() } }
        }
        .navigationTitle("Settings")
    }
}
