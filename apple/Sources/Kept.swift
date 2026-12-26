import SwiftUI

/// What is kept from last time, so that the app does not have to begin with an empty page.
enum Kept {
    private static func file(_ user: String) -> URL { URL.cachesDirectory.appending(path: "front-\(user).json") }

    static func front(_ user: String) -> Front? { (try? Data(contentsOf: file(user))).flatMap { try? JSONDecoder().decode(Front.self, from: $0) } }
    static func keep(_ front: Front, _ user: String) { try? JSONEncoder().encode(front).write(to: file(user), options: .atomic) }
    static func forget(_ user: String) { try? FileManager.default.removeItem(at: file(user)) }
}

/// Pictures from the server. An address names one picture for good, so nothing is fetched twice.
enum Pictures {
    /// Ready to be drawn. The system empties it when it needs the memory.
    private static let ready: NSCache<NSString, UIImage> = {
        let cache = NSCache<NSString, UIImage>()
        cache.totalCostLimit = 160 << 20
        return cache
    }()

    private static let session: URLSession = {
        let settings = URLSessionConfiguration.default
        settings.urlCache = URLCache(memoryCapacity: 16 << 20, diskCapacity: 400 << 20, directory: URL.cachesDirectory.appending(path: "pictures"))
        settings.requestCachePolicy = .returnCacheDataElseLoad
        return URLSession(configuration: settings)
    }()

    static func at(_ address: String?) -> UIImage? { address.flatMap { ready.object(forKey: $0 as NSString) } }

    static func get(_ address: String) async -> UIImage? {
        if let known = at(address) { return known }
        guard let url = URL(string: address) else { return nil }
        // A server that is busy making the picture smaller may fail the first time.
        for turn in 0..<3 {
            if turn > 0, (try? await Task.sleep(for: .seconds(2))) == nil { return nil }
            guard let (data, answer) = try? await session.data(from: url) else { continue }
            // It has no such picture, and asking again would not help.
            if let code = (answer as? HTTPURLResponse)?.statusCode, 400..<500 ~= code, code != 408, code != 429 { return nil }
            guard let image = await UIImage(data: data)?.byPreparingForDisplay() else { continue }
            ready.setObject(image, forKey: address as NSString, cost: Int(image.size.width * image.size.height * image.scale * image.scale * 4))
            return image
        }
        return nil
    }

    /// Only brings it onto the device, for what will probably be looked at next.
    static func fetch(_ address: String) async {
        guard at(address) == nil, let url = URL(string: address) else { return }
        _ = try? await session.data(from: url)
    }
}

private struct OldKey: EnvironmentKey { static let defaultValue = false }
extension EnvironmentValues {
    /// The page shows what was known before; the server has not answered yet.
    var old: Bool {
        get { self[OldKey.self] }
        set { self[OldKey.self] = newValue }
    }
}
