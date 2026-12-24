package io.github.zupermini09.lumen

import android.content.Context
import android.net.Uri
import android.util.Log
import androidx.annotation.OptIn
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.session.MediaSession
import io.github.zupermini09.lumen.core.Card
import io.github.zupermini09.lumen.core.Moment
import io.github.zupermini09.lumen.core.Segment
import io.github.zupermini09.lumen.core.Stream
import io.github.zupermini09.lumen.core.Subtitles
import io.github.zupermini09.lumen.core.Trouble
import io.github.zupermini09.lumen.core.Wish
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private const val SUBTITLE = "lumen-subtitle"
private const val RECONNECTS = 2
private const val REPORT_EVERY = 10_000L

/** Sound but no picture for this long means that the picture is not coming. */
private const val PICTURE_LIMIT = 10_000L

/** One playback: opens the file, has the server convert it when that does not work, and tells the server how far it is. */
@OptIn(UnstableApi::class)
class Playing(context: Context, private val app: LumenApp, private val session: Session, val card: Card, fromMs: Long, private val version: String?) {
    private val scope: CoroutineScope = MainScope()
    val player: ExoPlayer = ExoPlayer.Builder(context, DefaultRenderersFactory(context).setEnableDecoderFallback(true))
        .setAudioAttributes(AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MOVIE).build(), true)
        .setHandleAudioBecomingNoisy(true)
        .setSeekBackIncrementMs(10_000).setSeekForwardIncrementMs(10_000)
        .build()
    private val media = MediaSession.Builder(context, player).setId("lumen-${counter++}").build()

    var stream by mutableStateOf<Stream?>(null)
        private set
    var position by mutableLongStateOf(fromMs)
        private set
    var length by mutableLongStateOf(card.lengthMs)
        private set
    var paused by mutableStateOf(false)
        private set
    var waiting by mutableStateOf(true)
        private set
    var trouble by mutableStateOf<String?>(null)
        private set
    var ended by mutableStateOf(false)
        private set
    var segments by mutableStateOf<List<Segment>>(emptyList())
        private set
    var next by mutableStateOf<Card?>(null)
        private set
    var speed by mutableFloatStateOf(1f)
        private set
    var quality by mutableLongStateOf(app.store.quality)
        private set

    private var audio: Int? = null
    private var subtitles: Subtitles = Subtitles.Suggested
    private var convert = false
    private var reconnects = 0
    private var opening: Job? = null
    private var tracksSet = false
    private var started = false
    private var pictured = false
    private var playedWithoutPicture = 0L
    private var announced = false
    private var reported = 0L
    private var closed = false

    val segment get() = segments.firstOrNull { position >= it.startMs && position < it.endMs - 1000 }

    init {
        player.addListener(object : Player.Listener {
            override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
                paused = !playWhenReady
                if (announced) tell(Moment.PROGRESS)
            }

            override fun onPlaybackStateChanged(state: Int) {
                waiting = state == Player.STATE_BUFFERING || state == Player.STATE_IDLE && trouble == null
                if (state == Player.STATE_READY) ready()
                if (state == Player.STATE_ENDED) end()
            }

            override fun onRenderedFirstFrame() {
                pictured = true
                Log.i("lumen", "first picture, converted: ${stream?.converted}")
            }

            override fun onTracksChanged(tracks: Tracks) = choose(tracks)

            override fun onPlayerError(error: PlaybackException) = failed(error)
        })
        scope.launch { segments = withContext(Dispatchers.IO) { session.catalog.segments(card.id) } }
        scope.launch { next = withContext(Dispatchers.IO) { if (card.kind == "Episode") runCatching { session.catalog.episodeAfter(card) }.getOrNull() else null } }
        scope.launch {
            while (true) {
                delay(250)
                follow()
            }
        }
        open()
    }

    private fun follow() {
        if (stream == null || trouble != null || ended || opening?.isActive == true) return
        position = player.currentPosition.coerceAtLeast(0)
        if (player.duration != C.TIME_UNSET && player.duration > 0) length = player.duration
        val now = System.currentTimeMillis()
        if (announced && !paused && now - reported > REPORT_EVERY) tell(Moment.PROGRESS)
        if (!pictured && player.isPlaying && stream?.hasVideo == true) {
            playedWithoutPicture += 250
            if (playedWithoutPicture > PICTURE_LIMIT) fallBack("sound but no picture")
        }
    }

    /** Asks the server how to play it, and starts at `position`. */
    private fun open() {
        opening?.cancel()
        trouble = null
        ended = false
        waiting = true
        tracksSet = false
        started = false
        pictured = false
        playedWithoutPicture = 0
        val old = stream
        opening = scope.launch {
            val wish = Wish(card.id, version, card.audio, audio, subtitles, convert, quality.takeIf { it > 0 }, app.abilities)
            val new = try {
                withContext(Dispatchers.IO) {
                    stop(old)
                    session.catalog.stream(wish)
                }
            } catch (e: Trouble.SignedOut) {
                return@launch app.signedOut(e.reason)
            } catch (e: Trouble) {
                player.stop()
                waiting = false
                trouble = e.words
                return@launch
            }
            Log.i("lumen", "opening, converted: ${new.converted}, ${new.summary}")
            stream = new
            val item = MediaItem.Builder().setUri(new.url)
                .setMediaMetadata(MediaMetadata.Builder().setTitle(if (card.kind == "Episode") card.name else card.headline).setSubtitle(card.subtitle).setArtworkUri(card.poster?.let(Uri::parse)).build())
            if (new.converted) item.setMimeType("application/x-mpegURL")
            new.subtitleFile?.let { file ->
                item.setSubtitleConfigurations(listOf(MediaItem.SubtitleConfiguration.Builder(Uri.parse(file.url)).setMimeType(file.mime).setId(SUBTITLE).setSelectionFlags(C.SELECTION_FLAG_DEFAULT).build()))
            }
            player.trackSelectionParameters = player.trackSelectionParameters.buildUpon().clearOverrides().setTrackTypeDisabled(C.TRACK_TYPE_TEXT, new.subtitle == null).build()
            // Asked for only now: the viewer may have skipped while the server was thinking.
            player.setMediaItem(item.build(), position)
            player.prepare()
            player.playWhenReady = !paused
        }
    }

    private fun stop(old: Stream?) {
        val name = old?.session
        if (old?.converted == true && name != null) runCatching { session.catalog.stopConversion(name) }
    }

    /** The server counts the tracks, the player finds its own; they are matched by their order in the file. */
    private fun choose(tracks: Tracks) {
        val stream = stream ?: return
        if (tracks.isEmpty || tracksSet) return
        tracksSet = true
        val parameters = player.trackSelectionParameters.buildUpon()
        val sounds = tracks.groups.filter { it.type == C.TRACK_TYPE_AUDIO }
        val sound = stream.audioPosition?.let { sounds.getOrNull(it.toInt()) }
        val picture = tracks.groups.filter { it.type == C.TRACK_TYPE_VIDEO }
        // The player leaves out what it cannot decode without a word.
        if (stream.hasVideo && picture.isNotEmpty() && picture.none { it.isSupported }) return fallBack("no decoder for the picture")
        if (sound != null && !sound.isSupported || sounds.isNotEmpty() && sounds.none { it.isSupported }) return fallBack("no decoder for the sound")
        if (sound != null) parameters.setOverrideForType(TrackSelectionOverride(sound.mediaTrackGroup, 0))
        val texts = tracks.groups.filter { it.type == C.TRACK_TYPE_TEXT }
        val outside = texts.filter { group -> (0 until group.length).any { group.getTrackFormat(it).id?.endsWith(SUBTITLE) == true } }
        val text = if (stream.subtitleFile != null) outside.firstOrNull() else stream.subtitlePosition?.let { (texts - outside.toSet()).getOrNull(it.toInt()) }
        if (text != null) parameters.setOverrideForType(TrackSelectionOverride(text.mediaTrackGroup, 0))
        parameters.setTrackTypeDisabled(C.TRACK_TYPE_TEXT, text == null)
        player.trackSelectionParameters = parameters.build()
    }

    private fun ready() {
        waiting = false
        if (started) return
        started = true
        // Also after another sound or subtitle was chosen, so that the server remembers it.
        tell(if (announced) Moment.PROGRESS else Moment.START)
        announced = true
    }

    private fun end() {
        position = player.currentPosition
        // A stream that ends early was cut off.
        if (length > 0 && position < length * 97 / 100 && length - position > 30_000 && reconnects < RECONNECTS) {
            reconnects++
            Log.w("lumen", "the stream ended early, connecting again")
            return open()
        }
        tell(Moment.STOP)
        announced = false
        ended = true
    }

    private fun failed(error: PlaybackException) {
        Log.w("lumen", "playing failed: ${error.errorCodeName}")
        if (started) position = player.currentPosition.coerceAtLeast(0)
        val network = error.errorCode in 2000..2999 && error.errorCode != PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS
        when {
            error.errorCode == PlaybackException.ERROR_CODE_BEHIND_LIVE_WINDOW -> open()
            network && reconnects < RECONNECTS -> {
                reconnects++
                opening?.cancel()
                waiting = true
                opening = scope.launch {
                    delay(1500)
                    opening = null
                    open()
                }
            }
            network -> give("The connection to your server was lost. Check your network and try again.")
            else -> fallBack(error.errorCodeName)
        }
    }

    /** The device cannot play the file. The server can usually make something of it that it can. */
    private fun fallBack(why: String) {
        if (convert || card.audio) {
            return give("“${card.name}” would not play on this device, and neither did what your server made of it. The file may be damaged. Try another one: if that plays, the problem is this file.")
        }
        Log.i("lumen", "asking the server to convert it: $why")
        convert = true
        player.stop()
        open()
    }

    private fun give(reason: String) {
        player.stop()
        waiting = false
        trouble = reason
        if (announced) tell(Moment.STOP)
        announced = false
    }

    private fun tell(moment: Moment) {
        val stream = stream ?: return
        reported = System.currentTimeMillis()
        session.progress.tell(moment, card.id, stream, position, paused)
    }

    fun again() {
        reconnects = 0
        convert = false
        open()
    }

    fun toggle() {
        player.playWhenReady = !player.playWhenReady
    }

    fun pause() {
        player.playWhenReady = false
    }

    fun seek(ms: Long) {
        if (ended) return
        position = ms.coerceIn(0, if (length > 0) (length - 1000).coerceAtLeast(0) else Long.MAX_VALUE)
        player.seekTo(position)
        if (announced) tell(Moment.PROGRESS)
    }

    fun skip(ms: Long) = seek(position + ms)

    fun pickAudio(index: Int) {
        val stream = stream ?: return
        if (stream.audio == index) return
        audio = index
        // What else was chosen has to stay chosen.
        subtitles = stream.subtitle?.let { Subtitles.Number(it) } ?: Subtitles.Off
        open()
    }

    fun pickSubtitle(index: Int?) {
        if (stream?.subtitle == index) return
        audio = stream?.audio
        subtitles = index?.let { Subtitles.Number(it) } ?: Subtitles.Off
        open()
    }

    fun pickQuality(bitrate: Long) {
        if (quality == bitrate) return
        quality = bitrate
        audio = stream?.audio
        subtitles = stream?.subtitle?.let { Subtitles.Number(it) } ?: Subtitles.Off
        open()
    }

    fun pickSpeed(value: Float) {
        speed = value
        player.setPlaybackSpeed(value)
    }

    fun close() {
        if (closed) return
        closed = true
        if (announced) tell(Moment.STOP)
        announced = false
        opening?.cancel()
        scope.cancel()
        media.release()
        player.release()
        val last = stream
        app.background.launch { stop(last) }
    }

    private companion object {
        var counter = 0
    }
}
