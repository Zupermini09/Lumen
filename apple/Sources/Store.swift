import Foundation
import Observation
import Security
import UIKit

enum Skip: String, CaseIterable { case ask, always, never }

/// Settings, and the signed-in user, who is kept in the keychain.
@MainActor @Observable
final class Store {
    @ObservationIgnored private let saved = UserDefaults.standard

    var address: String { didSet { saved.set(address, forKey: "address") } }
    var autoplay: Bool { didSet { saved.set(autoplay, forKey: "autoplay") } }
    var skip: Skip { didSet { saved.set(skip.rawValue, forKey: "skip") } }
    /// Bits per second; 0 for the original file.
    var quality: Int { didSet { saved.set(quality, forKey: "quality") } }

    /// The picture behind the sign-in page: something from this server.
    @ObservationIgnored var picture: String { didSet { saved.set(picture, forKey: "picture") } }

    /// Different on every device: a server signs out the old one when the same id signs in again.
    let device: Device

    init() {
        let saved = UserDefaults.standard
        address = saved.string(forKey: "address") ?? ""
        autoplay = saved.object(forKey: "autoplay") as? Bool ?? true
        skip = Skip(rawValue: saved.string(forKey: "skip") ?? "") ?? .ask
        quality = saved.integer(forKey: "quality")
        picture = saved.string(forKey: "picture") ?? ""
        let id = saved.string(forKey: "device") ?? UUID().uuidString
        saved.set(id, forKey: "device")
        device = Device(id: id, name: UIDevice.current.name)
    }

    var account: Account? {
        get {
            var query = Self.entry
            query[kSecReturnData as String] = true
            var found: CFTypeRef?
            guard SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess, let data = found as? Data,
                  let all = try? JSONDecoder().decode(Kept.self, from: data) else { return nil }
            return Account(address: all.address, serverName: all.server, userId: all.id, userName: all.name, avatar: all.avatar, token: all.token)
        }
        set {
            SecItemDelete(Self.entry as CFDictionary)
            guard let a = newValue,
                  let data = try? JSONEncoder().encode(Kept(address: a.address, server: a.serverName, id: a.userId, name: a.userName, avatar: a.avatar, token: a.token)) else { return }
            var entry = Self.entry
            entry[kSecValueData as String] = data
            entry[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            SecItemAdd(entry as CFDictionary, nil)
        }
    }

    private static let entry: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: "io.github.zupermini09.lumen", kSecAttrAccount as String: "account",
    ]

    private struct Kept: Codable {
        var address, server, id, name: String
        var avatar: String?
        var token: String
    }
}
