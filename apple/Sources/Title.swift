import SwiftUI

private struct Everything {
    var details: Details
    var similar: [Card]
    var seasons: [Card]
    var next: Card?
    /// The show an episode is from.
    var show: Card?
}

/// The page about a film, a show or an episode.
struct Title: View {
    @Environment(\.play) private var play
    @Environment(\.open) private var open
    @Environment(Session.self) private var session
    let card: Card
    /// Whether the remote is on the buttons, or further down where the picture would be in the way.
    @FocusState private var top: Bool
    @State private var low = false

    var body: some View {
        Loaded(key: AnyHashable(card.id)) { catalog in
            let show = card.kind == "Series"
            return Everything(
                details: try catalog.details(id: card.id), similar: (try? catalog.similar(id: card.id)) ?? [],
                seasons: show ? try catalog.seasons(series: card.id) : [], next: show ? (try? catalog.nextEpisode(series: card.id)) ?? nil : nil,
                show: card.kind == "Episode" ? card.seriesId.flatMap { try? catalog.details(id: $0).card } : nil)
        } content: { all in page(all) }
        .background(alignment: .top) { Backdrop(address: card.backdrop ?? card.wide ?? card.poster).behind().opacity(low ? 0.25 : 1).animation(.easeInOut(duration: 0.4), value: low) }
        .background(.black)
    }

    private func page(_ all: Everything) -> some View {
        let card = all.details.card
        return ScrollView {
            VStack(alignment: .leading, spacing: Room.tv ? 44 : 26) {
                VStack(alignment: .leading, spacing: 14) {
                    if let code = card.code { Text("\(card.headline)  \(code)").font(.text(Room.tv ? 28 : 15, .semibold)) }
                    Text(card.name).font(.display(Room.tv ? 72 : 34))
                    Facts(card: card)
                    HStack(spacing: Room.tv ? 24 : 10) {
                        if let next = all.next { MainButton(title: "\(next.resumeMs > 0 ? "Resume" : "Play") \(next.code ?? "")", icon: "play.fill") { play(next) } }
                        else if card.playable { MainButton(title: card.resumeMs > 0 ? "Resume" : "Play", icon: "play.fill") { play(card) } }
                        GlassButton(icon: card.played ? "checkmark.circle.fill" : "checkmark", name: card.played ? "Mark as not watched" : "Mark as watched") { session.mark(card, played: !card.played) }
                        GlassButton(icon: card.favorite ? "minus" : "plus", name: card.favorite ? "Remove from my list" : "Add to my list") { session.mark(card, favorite: !card.favorite) }
                        if let show = all.show { GlassButton(icon: "rectangle.stack", name: "Go to the show") { open(.title(show)) } }
                    }
                    .focused($top).onChange(of: top) { _, on in if Room.tv { low = !on } }
                    if all.details.versions.count > 1 {
                        Menu("Versions") { ForEach(all.details.versions, id: \.id) { version in Button("\(version.name)  \(version.summary)") { play(card, version: version.id) } } }
                    }
                    if !card.overview.isEmpty { Text(card.overview).font(.text(Room.tv ? 28 : 15)).frame(maxWidth: Room.tv ? 1100 : 700, alignment: .leading) }
                    if !all.details.genres.isEmpty { Text(all.details.genres.joined(separator: "   ")).font(.text(Room.tv ? 24 : 14)).foregroundStyle(Color.dim) }
                }
                .padding(.horizontal, Room.side)
                if !all.seasons.isEmpty { Seasons(series: card, seasons: all.seasons, first: all.next?.seasonId) }
                if !all.details.credits.isEmpty { people(all.details.credits) }
                if !all.similar.isEmpty { ShelfRow(title: "More like this", cards: all.similar) }
            }
            .inked().padding(.top, Room.tv ? 160 : 230).padding(.bottom, 60).scrolled($low)
        }
    }

    private func people(_ credits: [Credit]) -> some View {
        VStack(alignment: .leading, spacing: Room.tv ? 36 : 12) {
            Text("Cast and crew").font(.display(Room.tv ? 34 : 20)).padding(.horizontal, Room.side)
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: Room.gap) {
                    // One person can be there twice, as actor and as director.
                    ForEach(Array(credits.enumerated()), id: \.offset) { _, person in
                        NavigationLink(value: Place.person(person)) {
                            VStack(spacing: 6) {
                                Picture(address: person.picture, fallback: String(person.name.prefix(1)), font: .display(Room.tv ? 64 : 34)).frame(width: Room.tv ? 180 : 92, height: Room.tv ? 180 : 92).clipShape(Circle()).overlay { Ring() }
                                Text(person.name).font(.text(Room.tv ? 24 : 13, .medium))
                                Text(person.role).font(.text(Room.tv ? 20 : 12)).foregroundStyle(Color.dim)
                            }
                            .lineLimit(1).frame(width: Room.tv ? 200 : 104)
                        }
                        .buttonStyle(FaceStyle())
                    }
                }
                .padding(.horizontal, Room.side)
            }
            .scrollClipDisabled().reachable()
        }
    }
}

private struct Seasons: View {
    let series: Card
    let seasons: [Card]
    /// The season of the episode that comes next.
    let first: String?
    @State private var chosen: String?

    var body: some View {
        let season = chosen ?? first ?? seasons[0].id
        VStack(alignment: .leading, spacing: 14) {
            if seasons.count > 1 {
                Picker("Season", selection: Binding { season } set: { chosen = $0 }) { ForEach(seasons) { Text($0.name).tag($0.id) } }
                    .pickerStyle(.menu).padding(.horizontal, Room.side)
                    // The system leaves a margin of its own in front of the words.
                    .padding(.leading, Room.tv ? 0 : -12)
            }
            Loaded(key: AnyHashable(season)) { try $0.episodes(series: series.id, season: season) } content: { ShelfRow(title: "Episodes", cards: $0, wide: true, starts: true, ofShow: true) }
                .frame(minHeight: Room.still * 0.8).id(season)
        }
    }
}
