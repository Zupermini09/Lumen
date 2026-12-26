import os

/// Lumen's stand-in for Streamyfin's log: what its player has to say goes to the system's log.
final class PlayerLog: Sendable {
    static let shared = PlayerLog()
    private let log = Logger(subsystem: "io.github.zupermini09.lumen", category: "mpv")

    func log(_ message: String, type: String = "General") {
        let message = LogRedaction.redactCredentials(message)
        switch type {
        case "Error": log.error("\(message, privacy: .public)")
        case "Warn": log.warning("\(message, privacy: .public)")
        default: log.info("\(message, privacy: .public)")
        }
    }
}
