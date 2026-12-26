import AVFoundation

/// Plays a file the way it lies on the server. AVPlayer opens no MKV, so for that the server first has to repackage it, which
/// is what makes a film slow to start. Apple TV and iPhone each have their own of these.
@MainActor
protocol FilePlayer: AnyObject {
    /// Whether the viewer stopped it for a while. Waiting for the network is not that.
    var paused: Bool { get }
    /// Whether subtitles in a file next to the film are its business too.
    var showsFiles: Bool { get }
    func open(_ stream: Stream, _ card: Card, at start: Int64)
    /// Another sound or subtitle of the file that is open.
    func choose(_ stream: Stream)
    func play()
    func pause()
    func seek(_ ms: Int64)
    /// `goesOn` when the next episode follows at once: the TV then stays in the mode it is in.
    func close(goesOn: Bool)
}

/// What a `FilePlayer` has to tell.
enum FileNews {
    /// The file plays, from where it should start.
    case open
    case at(Int64)
    /// It was paused or goes on.
    case turned
    case waiting(Bool)
    /// What the system's player screen has to show.
    case screen(AVPlayer)
    case line(String)
    case pictures([SubtitlePicture])
    case ended
    case failed(String)
}

/// Subtitles on a disc are pictures. `place` is where one goes on the canvas, from 0 to 1.
struct SubtitlePicture: Equatable {
    let id: Int
    let image: CGImage
    let place: CGRect
    let canvas: CGSize

    static func == (a: SubtitlePicture, b: SubtitlePicture) -> Bool { a.id == b.id }
}
