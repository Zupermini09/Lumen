import AVFoundation
import VideoToolbox

extension Abilities {
    /// What AVPlayer takes. Of the kinds of files only MP4 and MOV; from an MKV the server passes the picture on untouched,
    /// in a stream that AVPlayer does take.
    @MainActor static let here: Abilities = {
        var video = [VideoAbility(codec: "h264", tenBit: false, maxWidth: 4096, maxHeight: 2304)]
        if VTIsHardwareDecodeSupported(kCMVideoCodecType_HEVC) { video.append(VideoAbility(codec: "hevc", tenBit: true, maxWidth: 4096, maxHeight: 2304)) }
        if VTIsHardwareDecodeSupported(kCMVideoCodecType_AV1) { video.append(VideoAbility(codec: "av1", tenBit: true, maxWidth: 4096, maxHeight: 2304)) }
        return Abilities(
            containers: ["mp4", "m4v", "mov", "mp3", "m4a", "flac", "wav"], video: video, audio: ["aac", "ac3", "eac3", "alac", "flac", "mp3"],
            subtitles: ["mov_text", "tx3g"], dolbyVision: AVPlayer.availableHDRModes.contains(.dolbyVision))
    }()
}
