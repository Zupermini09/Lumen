import SwiftUI

/// Address, then the faces of who is there, then the password. Or a code instead.
struct SignIn: View {
    @Environment(Model.self) private var model
    private enum Step { case address, faces, password, code }
    @State private var step = Step.address
    @State private var address = ""
    @State private var name = ""
    @State private var password = ""
    @State private var server: Server?
    @State private var people: [Person] = []
    @State private var codes = false
    @State private var nearby: [NearbyServer] = []
    @State private var trouble: String?
    @State private var busy = false

    var body: some View {
        ZStack(alignment: .topLeading) {
            Color.black.ignoresSafeArea()
            ScrollView {
                VStack(spacing: 18) {
                    switch step {
                    case .address: addressStep
                    case .faces: faces
                    case .password: passwordStep
                    case .code: if let server { Code(server: server) { trouble = $0; step = .password } }
                    }
                    if busy { ProgressView() }
                    if let trouble = trouble ?? model.notice { Text(trouble).font(.text(Room.tv ? 24 : 14)).foregroundStyle(Color(red: 1, green: 0.47, blue: 0.42)).multilineTextAlignment(.center) }
                }
                .frame(maxWidth: Room.tv ? 900 : 440).padding(Room.side).padding(.top, 90).frame(maxWidth: .infinity)
            }
            if step != .address { GlassButton(icon: "chevron.left", name: "Back", act: back).padding(Room.side) }
        }
        .foregroundStyle(Color.ink)
        .onAppear { address = model.store.address }
        .task { nearby = (try? await away { nearbyServers() }) ?? [] }
    }

    @ViewBuilder private var addressStep: some View {
        Text("Connect to Jellyfin").font(.display(Room.tv ? 54 : 28))
        field(TextField("Server address", text: $address).keyboardType(.URL)).onSubmit { find(address) }
        MainButton(title: "Connect") { find(address) }.disabled(address.trimmingCharacters(in: .whitespaces).isEmpty || busy)
        if !nearby.isEmpty { Text("On your network").font(.text(13)).foregroundStyle(Color.dim).padding(.top, 12) }
        ForEach(nearby, id: \.address) { found in
            Button(found.name) { address = found.address; find(found.address) }.font(.text(Room.tv ? 28 : 16, .medium))
        }
    }

    @ViewBuilder private var faces: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: Room.tv ? 220 : 112), spacing: 24)], spacing: 24) {
            ForEach(people, id: \.name) { person in
                Button { pick(person) } label: {
                    VStack(spacing: 10) {
                        Group {
                            if person.picture != nil { Picture(address: person.picture) } else { Text(person.name.prefix(1).uppercased()).font(.display(Room.tv ? 80 : 44)) }
                        }
                        .frame(width: Room.tv ? 200 : 104, height: Room.tv ? 200 : 104).glass(Circle()).clipShape(Circle())
                        Text(person.name).font(.text(Room.tv ? 26 : 16, .medium)).lineLimit(1)
                    }
                }
                .buttonStyle(.plain).disabled(busy)
            }
        }
        Button("Someone else") { name = ""; step = .password }.font(.text(Room.tv ? 28 : 16, .medium)).padding(.top, 16)
    }

    @ViewBuilder private var passwordStep: some View {
        let known = people.contains { $0.name == name }
        Text(known ? name : "Sign in").font(.display(Room.tv ? 48 : 26))
        if !known { field(TextField("Name", text: $name).textContentType(.username)) }
        // Newer servers say that everybody has a password, so an empty one has to be possible.
        field(SecureField("Password", text: $password).textContentType(.password)).onSubmit(enter)
        MainButton(title: "Sign in", act: enter).disabled(name.trimmingCharacters(in: .whitespaces).isEmpty || busy)
        if codes { Button("Use a code instead") { trouble = nil; step = .code }.font(.text(Room.tv ? 28 : 16, .medium)) }
    }

    private func field(_ content: some View) -> some View {
        #if os(tvOS)
        content.autocorrectionDisabled().textInputAutocapitalization(.never)
        #else
        content.autocorrectionDisabled().textInputAutocapitalization(.never).font(.text(17)).padding(.horizontal, 20).frame(height: 52).glass()
        #endif
    }

    private func back() {
        trouble = nil
        password = ""
        step = step == .code ? .password : step == .password && !people.isEmpty ? .faces : .address
    }

    private func pick(_ person: Person) {
        name = person.name
        trouble = nil
        if person.hasPassword { step = .password } else { enter() }
    }

    private func find(_ address: String) {
        let device = model.store.device
        work {
            let found = try await away {
                let server = try connect(address: address, device: device)
                return (server, server.people(), server.quickConnect())
            }
            server = found.0
            people = found.1
            codes = found.2
            model.store.address = found.0.address()
            step = people.isEmpty ? .password : .faces
        }
    }

    private func enter() {
        guard let server else { return }
        let (name, password) = (name, password)
        work { model.enter(try await away { try server.signIn(name: name, password: password) }) }
    }

    private func work(_ act: @escaping @MainActor () async throws -> Void) {
        guard !busy else { return }
        busy = true
        trouble = nil
        model.notice = nil
        Task { @MainActor in
            do { try await act() } catch { trouble = error.words }
            busy = false
        }
    }
}

/// Quick Connect: a code to type in where somebody is signed in already.
private struct Code: View {
    @Environment(Model.self) private var model
    let server: Server
    let failed: (String) -> Void
    @State private var code = ""

    var body: some View {
        VStack(spacing: 18) {
            Text("Your code").font(.display(Room.tv ? 48 : 26))
            if code.isEmpty { ProgressView() } else { Text("\(String(code.prefix(3))) \(String(code.dropFirst(3)))").font(.display(Room.tv ? 110 : 60)).monospacedDigit() }
            Text("On a device where you are signed in to Jellyfin, open your profile, choose Quick Connect and type in this code.")
                .font(.text(Room.tv ? 26 : 15)).foregroundStyle(Color.dim).multilineTextAlignment(.center)
        }
        .task {
            do {
                let server = server
                let quick = try await away { try server.quickCode() }
                code = quick.code
                while true {
                    try await Task.sleep(for: .seconds(3))
                    if let account = try await away({ try server.quickSignIn(secret: quick.secret) }) { return model.enter(account) }
                }
            } catch is CancellationError {} catch { failed(error.words) }
        }
    }
}
