import SwiftUI

@main
struct LumenApp: App {
    @State private var model = Model()

    var body: some Scene {
        WindowGroup {
            Group {
                if let session = model.session { Main(session: session).id(session.account.userId) } else { SignIn() }
            }
            .environment(model)
            .preferredColorScheme(.dark)
            .tint(.white)
        }
    }
}

/// What the whole app shares: the settings and who is signed in.
@MainActor @Observable
final class Model {
    let store = Store()
    private(set) var session: Session?
    /// Why the user is back on the sign-in page.
    var notice: String?

    init() {
        if let account = store.account { session = Session(account, store.device) }
    }

    func enter(_ account: Account) {
        store.account = account
        store.address = account.address
        notice = nil
        session = Session(account, store.device)
    }

    func signOut(_ reason: String? = nil) {
        let old = session
        if let old { Kept.forget(old.account.userId) }
        store.account = nil
        session = nil
        notice = reason
        // With a reason the server has already ended the session itself.
        if reason == nil, let old { Task { try? await old.ask { try $0.signOut() } } }
    }
}

/// Everything that belongs to one signed-in user.
@MainActor @Observable
final class Session {
    let account: Account
    @ObservationIgnored let catalog: Catalog
    @ObservationIgnored private(set) var progress: Progress!
    @ObservationIgnored private(set) var ahead: Ahead!
    /// The front page as it was last time.
    @ObservationIgnored let front: Front?
    /// Goes up when something was watched or marked, so that pages load again.
    var changes = 0

    init(_ account: Account, _ device: Device) {
        self.account = account
        front = Kept.front(account.userId)
        catalog = Catalog(account: account, device: device)
        progress = Progress(library: catalog, listener: Saved { [weak self] in self?.changes += 1 })
        ahead = Ahead(self)
    }

    /// The core waits for the server, so that must not happen on the main thread.
    func ask<T>(_ question: @escaping (Catalog) throws -> T) async throws -> T {
        let catalog = catalog
        return try await away { try question(catalog) }
    }
}

private final class Saved: Listener, @unchecked Sendable {
    private let act: @MainActor () -> Void
    init(_ act: @escaping @MainActor () -> Void) { self.act = act }
    func saved() {
        let act = act
        Task { @MainActor in act() }
    }
}

/// Runs something slow outside the main thread. Not in a plain task: those share a few threads that must never wait.
func away<T>(_ work: @escaping () throws -> T) async throws -> T {
    try await withCheckedThrowingContinuation { done in
        DispatchQueue.global(qos: .userInitiated).async { done.resume(with: Result(catching: work)) }
    }
}

extension Trouble {
    var words: String {
        switch self {
        case .SignedOut(let reason), .WrongPassword(let reason), .Offline(let reason), .Other(let reason): reason
        }
    }
}

extension Error {
    var words: String { (self as? Trouble)?.words ?? localizedDescription }
}

extension Card: Identifiable {}
extension Credit: Identifiable {}
