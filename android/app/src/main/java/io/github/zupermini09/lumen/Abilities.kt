package io.github.zupermini09.lumen

import android.content.Context
import android.media.MediaCodecInfo
import android.media.MediaCodecInfo.CodecProfileLevel
import android.media.MediaCodecList
import android.os.Build
import android.util.Log
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.audio.AudioCapabilities
import io.github.zupermini09.lumen.core.Abilities
import io.github.zupermini09.lumen.core.VideoAbility

private val VIDEO = mapOf(
    "video/avc" to "h264", "video/hevc" to "hevc", "video/x-vnd.on2.vp8" to "vp8", "video/x-vnd.on2.vp9" to "vp9",
    "video/av01" to "av1", "video/mpeg2" to "mpeg2video", "video/mp4v-es" to "mpeg4",
)
private val AUDIO = mapOf(
    "audio/mp4a-latm" to "aac", "audio/mpeg" to "mp3", "audio/ac3" to "ac3", "audio/eac3" to "eac3", "audio/vnd.dts" to "dts",
    "audio/true-hd" to "truehd", "audio/flac" to "flac", "audio/opus" to "opus", "audio/vorbis" to "vorbis",
)
private val TEN_BIT = mapOf(
    "video/hevc" to setOf(CodecProfileLevel.HEVCProfileMain10, CodecProfileLevel.HEVCProfileMain10HDR10, CodecProfileLevel.HEVCProfileMain10HDR10Plus),
    "video/x-vnd.on2.vp9" to setOf(CodecProfileLevel.VP9Profile2, CodecProfileLevel.VP9Profile2HDR, CodecProfileLevel.VP9Profile2HDR10Plus),
    "video/av01" to setOf(CodecProfileLevel.AV1ProfileMain10, CodecProfileLevel.AV1ProfileMain10HDR10, CodecProfileLevel.AV1ProfileMain10HDR10Plus),
)

/** What this device can decode, and what the TV or receiver behind it takes as it is. */
@OptIn(UnstableApi::class)
fun abilities(context: Context): Abilities {
    val decoders = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.filter { !it.isEncoder }
    val types = decoders.flatMap { decoder -> decoder.supportedTypes.map { it.lowercase() } }.toSet()

    val video = VIDEO.mapNotNull { (type, codec) ->
        val able = decoders.filter { decoder -> decoder.supportedTypes.any { it.equals(type, true) } }.map { it to it.getCapabilitiesForType(type) }
        if (able.isEmpty()) return@mapNotNull null
        fun width(of: Pair<MediaCodecInfo, MediaCodecInfo.CodecCapabilities>): Int {
            val most = of.second.videoCapabilities?.supportedWidths?.upper ?: 0
            // Without a chip for it, 4K is a slide show whatever the decoder promises.
            return if (software(of.first)) minOf(most, 1920) else most
        }
        val best = able.maxBy { width(it) }
        val width = width(best)
        val height = best.second.videoCapabilities?.supportedHeights?.upper ?: 0
        val deep = TEN_BIT[type].orEmpty()
        VideoAbility(codec, able.any { (_, can) -> can.profileLevels.any { it.profile in deep } }, width.toUInt(), height.toUInt())
    }

    val through = AudioCapabilities.getCapabilities(context, AudioAttributes.DEFAULT, null)
    val audio = AUDIO.filterKeys { it in types }.values.toMutableSet()
    if (through.supportsEncoding(C.ENCODING_AC3)) audio += "ac3"
    if (through.supportsEncoding(C.ENCODING_E_AC3)) audio += "eac3"
    if (through.supportsEncoding(C.ENCODING_DTS)) audio += "dts"
    if (through.supportsEncoding(C.ENCODING_DOLBY_TRUEHD)) audio += "truehd"
    audio += listOf("pcm_s16le", "pcm_s24le")

    return Abilities(
        containers = listOf("mkv", "webm", "mp4", "m4v", "mov", "ts", "mpegts", "m2ts", "avi", "flv", "3gp"),
        video = video,
        audio = audio.toList(),
        subtitles = listOf("srt", "subrip", "ass", "ssa", "vtt", "webvtt", "mov_text", "pgssub", "dvdsub", "dvbsub"),
        dolbyVision = "video/dolby-vision" in types,
    ).also { Log.i("lumen", "can decode ${it.video.joinToString { v -> "${v.codec} ${v.maxWidth}${if (v.tenBit) " 10 bit" else ""}" }}; ${it.audio}; Dolby Vision: ${it.dolbyVision}") }
}

private fun software(decoder: MediaCodecInfo) =
    if (Build.VERSION.SDK_INT >= 29) decoder.isSoftwareOnly else decoder.name.startsWith("OMX.google.") || decoder.name.startsWith("c2.android.")
