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
            #if os(tvOS)
            // Sharp behind the faces, out of focus behind the forms.
            if let server, step != .address {
                Backdrop(address: model.store.picture.isEmpty ? "\(server.address())/Branding/Splashscreen" : model.store.picture)
                    .blur(radius: step == .faces ? 0 : 50, opaque: true).overlay(.black.opacity(step == .faces ? 0 : 0.5))
                    .animation(.easeInOut(duration: 0.4), value: step).ignoresSafeArea()
            }
            #endif
            GeometryReader { room in ScrollView {
                VStack(spacing: Room.tv ? 28 : 18) {
                    switch step {
                    case .address: addressStep
                    case .faces: faces
                    case .password: passwordStep
                    case .code: if let server { Code(server: server) { trouble = $0; step = .password } }
                    }
                    if busy { ProgressView() }
                    if let trouble = trouble ?? model.notice { Text(trouble).font(.text(Room.tv ? 24 : 14)).foregroundStyle(Color(red: 1, green: 0.47, blue: 0.42)).multilineTextAlignment(.center) }
                }
                #if os(tvOS)
                .frame(maxWidth: step == .faces ? .infinity : 900).padding(.vertical, 20)
                .frame(maxWidth: .infinity, minHeight: room.size.height, alignment: step == .faces && !model.store.picture.isEmpty ? .bottom : .center)
                #else
                .frame(maxWidth: 440).padding(Room.side).padding(.top, 90).frame(maxWidth: .infinity)
                #endif
            }
            .scrollClipDisabled() }
            // A TV has a button for it on the remote.
            if step != .address, !Room.tv { GlassButton(icon: "chevron.left", name: "Back", act: back).padding(Room.side) }
        }
        .inked()
        #if os(tvOS)
        .onExitCommand(perform: step == .address ? nil : back)
        #endif
        .onAppear {
            address = model.store.address
            // Typing is slow with a remote, and the server is known.
            if Room.tv, !address.isEmpty { find(address, keep: model.notice) }
        }
        .task { nearby = (try? await away { nearbyServers() }) ?? [] }
    }

    @ViewBuilder private var addressStep: some View {
        Text("Connect to Jellyfin").font(.display(Room.tv ? 54 : 28))
        field(TextField("Server address", text: $address).keyboardType(.URL)).onSubmit { find(address) }
        MainButton(title: "Connect") { find(address) }.disabled(address.trimmingCharacters(in: .whitespaces).isEmpty || busy)
        if !nearby.isEmpty { Text("On your network").font(.text(Room.tv ? 24 : 13)).foregroundStyle(Color.dim).padding(.top, 12) }
        ForEach(nearby, id: \.address) { found in
            Button(found.name) { address = found.address; find(found.address) }.font(.text(Room.tv ? 28 : 16, .medium))
        }
    }

    @ViewBuilder private var faces: some View {
        #if os(tvOS)
        VStack(spacing: 50) {
            ForEach(Array(stride(from: 0, to: people.count, by: 6)), id: \.self) { row in
                HStack(spacing: 56) { ForEach(people[row..<min(row + 6, people.count)], id: \.name) { face($0) } }.focusSection()
            }
        }
        #else
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 112), spacing: 24)], spacing: 24) { ForEach(people, id: \.name) { face($0) } }
        #endif
        Button("Someone else") { name = ""; step = .password }.font(.text(Room.tv ? 28 : 16, .medium)).padding(.top, 16)
    }

    private func face(_ person: Person) -> some View {
        Button { pick(person) } label: {
            VStack(spacing: Room.tv ? 22 : 10) {
                Group {
                    if person.picture != nil { Picture(address: person.picture) } else { Text(person.name.prefix(1).uppercased()).font(.display(Room.tv ? 80 : 44)) }
                }
                .frame(width: Room.tv ? 210 : 104, height: Room.tv ? 210 : 104).glass(Circle()).clipShape(Circle()).overlay { Ring() }
                Text(person.name).font(.text(Room.tv ? 28 : 16, .medium)).lineLimit(1)
            }
        }
        .buttonStyle(FaceStyle()).disabled(busy)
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
        content.autocorrectionDisabled().textInputAutocapitalization(.never).font(.text(30))
        #endif
        #if os(iOS)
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

    private func find(_ address: String, keep notice: String? = nil) {
        let device = model.store.device
        work {
            let found = try await away {
                let server = try connect(address: address, device: device)
                return (server, server.people(), server.quickConnect())
            }
            server = found.0
            people = found.1
            codes = found.2
            // The picture is from the films of the server before.
            if model.store.address != found.0.address() { model.store.picture = "" }
            model.store.address = found.0.address()
            step = people.isEmpty ? .password : .faces
            trouble = notice
        }
    }

    private func enter() {
        guard let server else { return }
        let (name, password) = (name, password)
        work {
            do { model.enter(try await away { try server.signIn(name: name, password: password) }) } catch {
                // The server let us believe that this one has no password.
                if case Trouble.WrongPassword = error { step = .password }
                throw error
            }
        }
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
    @State private var round = 0

    var body: some View {
        VStack(spacing: 18) {
            Text("Your code").font(.display(Room.tv ? 48 : 26))
            if code.isEmpty { ProgressView() } else { Text("\(String(code.prefix(3))) \(String(code.dropFirst(3)))").font(.display(Room.tv ? 110 : 60)).monospacedDigit() }
            Text("On a device where you are signed in to Jellyfin, open your profile, choose Quick Connect and type in this code.")
                .font(.text(Room.tv ? 26 : 15)).foregroundStyle(Color.dim).multilineTextAlignment(.center)
            // Also because a remote needs something to be on.
            if Room.tv { MainButton(title: "New code") { round += 1 }.padding(.top, 20) }
        }
        .task(id: round) {
            code = ""
            do {
                let server = server
                let quick = try await away { try server.quickCode() }
                code = quick.code
                while true {
                    try await Task.sleep(for: .seconds(3))
                    do {
                        if let account = try await away({ try server.quickSignIn(secret: quick.secret) }) { return model.enter(account) }
                    } catch Trouble.Offline {} // A hiccup of the network: the code is still good.
                }
            } catch is CancellationError {} catch { failed(error.words) }
        }
    }
}
