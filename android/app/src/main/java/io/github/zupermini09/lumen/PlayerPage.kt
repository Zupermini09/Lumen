package io.github.zupermini09.lumen

import android.app.Activity
import android.content.pm.ActivityInfo
import android.view.KeyEvent
import android.view.WindowManager
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.annotation.OptIn
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Forward10
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Replay10
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.Subtitles
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.media3.common.util.UnstableApi
import androidx.media3.ui.CaptionStyleCompat
import androidx.media3.ui.PlayerView
import androidx.media3.ui.SubtitleView
import kotlinx.coroutines.delay

private const val HIDE_AFTER = 4000L
private val SPEEDS = listOf(0.75f, 1f, 1.25f, 1.5f, 2f)

private enum class Panel { Tracks, More }

@OptIn(UnstableApi::class)
@Composable
fun PlayerPage(pages: Pages, what: What.Play) {
    val room = LocalRoom.current
    val app = pages.app
    val activity = LocalActivity.current
    val playing = remember { Playing(app, app, pages.session, what.card, what.fromMs, what.version) }
    var controls by remember { mutableStateOf(true) }
    var panel by remember { mutableStateOf<Panel?>(null) }
    /** Goes up with everything the viewer does, so that the controls stay a little longer. */
    var touched by remember { mutableIntStateOf(0) }
    val skipped = remember { mutableSetOf<Long>() }
    val screen = remember { FocusRequester() }
    val play = remember { FocusRequester() }
    val skip = remember { FocusRequester() }

    DisposableEffect(Unit) {
        activity?.let { fullScreen(it, !room.tv) }
        onDispose {
            playing.close()
            activity?.let(::restore)
        }
    }
    val awake = !playing.paused && playing.trouble == null
    DisposableEffect(awake) {
        val flag = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
        if (awake) activity?.window?.addFlags(flag)
        onDispose { activity?.window?.clearFlags(flag) }
    }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { playing.pause() }

    LaunchedEffect(controls, playing.paused, playing.waiting, panel, touched) {
        if (controls && panel == null && !playing.paused && !playing.waiting) {
            delay(HIDE_AFTER)
            controls = false
        }
    }
    val failed = playing.trouble != null
    LaunchedEffect(controls, panel, failed) {
        if (!room.tv || panel != null || failed) return@LaunchedEffect
        delay(30)
        runCatching { if (controls) play.requestFocus() else screen.requestFocus() }
    }

    val goOn by rememberUpdatedState { playing.next?.let { pages.playNext(it) } }
    LaunchedEffect(playing.ended) {
        if (!playing.ended) return@LaunchedEffect
        if (playing.next != null && app.store.autoplay) goOn() else pages.back()
    }
    val segment = playing.segment?.takeIf { app.store.skip != Skip.Never }
    val last = segment?.kind == "Outro"
    fun jump() {
        val it = segment ?: return
        skipped += it.startMs
        if (it.kind == "Outro" && playing.next != null) goOn() else playing.seek(it.endMs)
    }
    LaunchedEffect(segment) {
        if (segment == null || app.store.skip != Skip.Always || segment.startMs in skipped || segment.kind !in listOf("Intro", "Recap", "Commercial", "Outro")) return@LaunchedEffect
        if (last && !app.store.autoplay) return@LaunchedEffect
        jump()
    }

    BackHandler {
        when {
            panel != null -> panel = null
            room.tv && controls && !failed && !playing.waiting -> controls = false
            else -> pages.back()
        }
    }

    fun key(event: KeyEvent): Boolean {
        if (failed) return false
        touched++
        when (event.keyCode) {
            KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE, KeyEvent.KEYCODE_HEADSETHOOK, KeyEvent.KEYCODE_SPACE -> playing.toggle()
            KeyEvent.KEYCODE_MEDIA_PLAY -> if (playing.paused) playing.toggle()
            KeyEvent.KEYCODE_MEDIA_PAUSE, KeyEvent.KEYCODE_MEDIA_STOP -> playing.pause()
            KeyEvent.KEYCODE_MEDIA_FAST_FORWARD -> playing.skip(30_000)
            KeyEvent.KEYCODE_MEDIA_REWIND -> playing.skip(-30_000)
            KeyEvent.KEYCODE_MEDIA_NEXT -> goOn()
            else -> {
                if (controls || panel != null) return false
                // With nothing on screen the arrows skip, and OK pauses, or skips the intro when that is offered.
                when (event.keyCode) {
                    KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_ENTER -> if (segment != null) { jump(); return true } else playing.toggle()
                    KeyEvent.KEYCODE_DPAD_LEFT -> playing.skip(-10_000)
                    KeyEvent.KEYCODE_DPAD_RIGHT -> playing.skip(10_000)
                    KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_DOWN -> {}
                    else -> return false
                }
            }
        }
        controls = true
        return true
    }

    Box(
        Modifier.fillMaxSize().background(Color.Black).onPreviewKeyEvent { it.type == KeyEventType.KeyDown && key(it.nativeKeyEvent) }
            .focusRequester(screen).focusable(room.tv)
            .pointerInput(Unit) {
                detectTapGestures(
                    onDoubleTap = { at ->
                        // On the sides like everywhere else: ten seconds back or on.
                        if (at.x < size.width * 0.35f) playing.skip(-10_000) else if (at.x > size.width * 0.65f) playing.skip(10_000) else playing.toggle()
                        controls = true
                        touched++
                    },
                    onTap = { if (panel != null) panel = null else controls = !controls },
                )
            },
    ) {
        val view = Modifier.fillMaxSize()
        val size = app.store.subtitleSize
        val lifted = controls && panel == null && playing.trouble == null
        AndroidView(
            { context ->
                PlayerView(context).apply {
                    useController = false; isFocusable = false; player = playing.player; setShutterBackgroundColor(android.graphics.Color.BLACK)
                    // White with a dark edge, as in Lumen on a computer, and not a black box.
                    subtitleView?.setStyle(CaptionStyleCompat(android.graphics.Color.WHITE, 0, 0, CaptionStyleCompat.EDGE_TYPE_OUTLINE, android.graphics.Color.BLACK, android.graphics.Typeface.createFromAsset(context.assets, "Inter-Medium.otf")))
                }
            },
            view,
            update = {
                it.subtitleView?.setFractionalTextSize(SubtitleView.DEFAULT_TEXT_SIZE_FRACTION * size)
                // Above the timeline while that is there.
                it.subtitleView?.animate()?.translationY(if (lifted) -it.resources.displayMetrics.density * (if (room.tv) 112 else 84) else 0f)?.setDuration(180)?.start()
            },
            onRelease = { it.player = null },
        )
        if (playing.stream?.hasVideo == false) what.card.poster?.let { Picture(it, Modifier.align(Alignment.Center).size(260.dp).clip(Round)) }
        val trouble = playing.trouble
        if (trouble != null) Broken(trouble, { playing.again() }) { pages.back() }
        else {
            if (playing.waiting) CircularProgressIndicator(Modifier.align(Alignment.Center).size(if (controls && !room.tv) 92.dp else 44.dp), Ink.copy(alpha = 0.9f), 3.dp)
            AnimatedVisibility(controls && panel == null, enter = fadeIn(), exit = fadeOut()) {
                Controls(pages, playing, play, { touched++ }, { panel = it }) { goOn() }
            }
            if (segment != null && panel == null) {
                val text = when {
                    last && playing.next != null -> "Next episode"
                    last -> "Skip credits"
                    segment.kind == "Intro" -> "Skip intro"
                    segment.kind == "Recap" -> "Skip recap"
                    else -> "Skip"
                }
                Box(Modifier.align(Alignment.BottomEnd).safeDrawingPadding().padding(end = room.side, bottom = if (controls) 128.dp else 40.dp)) { MainButton(text, Icons.Rounded.SkipNext, Modifier.focusRequester(skip)) { jump() } }
            }
            panel?.let { Choose(playing, it) { panel = null } }
        }
    }
}

@Composable
private fun BoxScope.Broken(text: String, again: () -> Unit, leave: () -> Unit) {
    val first = remember { FocusRequester() }
    val tv = LocalRoom.current.tv
    LaunchedEffect(Unit) { if (tv) runCatching { first.requestFocus() } }
    Column(Modifier.align(Alignment.Center).safeDrawingPadding().padding(24.dp), Arrangement.spacedBy(20.dp), Alignment.CenterHorizontally) {
        Say(text, Modifier.widthIn(max = 520.dp), 16.sp, lines = 9, align = TextAlign.Center)
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            MainButton("Try again", modifier = Modifier.focusRequester(first), onClick = again)
            GlassButton("Close", Modifier.height(48.dp), onClick = leave)
        }
    }
}

@Composable
private fun Controls(pages: Pages, playing: Playing, play: FocusRequester, touch: () -> Unit, show: (Panel) -> Unit, next: () -> Unit) {
    val room = LocalRoom.current
    val card = playing.card
    Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxWidth().height(150.dp).shade(0.7f, 0f))
        Box(Modifier.align(Alignment.BottomCenter).fillMaxWidth().height(210.dp).shade(0f, 0.86f))
        Row(Modifier.fillMaxWidth().safeDrawingPadding().padding(room.side, if (room.tv) 28.dp else 12.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
            if (!room.tv) RoundButton(Icons.AutoMirrored.Rounded.ArrowBack, "Close the video", size = 44.dp) { pages.back() }
            Column(Modifier.weight(1f)) {
                Say(card.headline, size = if (room.tv) 24.sp else 18.sp, weight = FontWeight.SemiBold)
                val line = if (card.kind == "Episode") card.subtitle else playing.stream?.summary.orEmpty()
                if (line.isNotEmpty()) Say(line, size = 14.sp, color = Ink.copy(alpha = 0.75f))
            }
        }
        if (!room.tv) Row(Modifier.align(Alignment.Center), Arrangement.spacedBy(36.dp), Alignment.CenterVertically) {
            RoundButton(Icons.Rounded.Replay10, "Back 10 seconds", size = 56.dp) { touch(); playing.skip(-10_000) }
            RoundButton(if (playing.paused) Icons.Rounded.PlayArrow else Icons.Rounded.Pause, if (playing.paused) "Play" else "Pause", size = 76.dp) { touch(); playing.toggle() }
            RoundButton(Icons.Rounded.Forward10, "Forward 10 seconds", size = 56.dp) { touch(); playing.skip(10_000) }
        }
        Column(Modifier.align(Alignment.BottomCenter).safeDrawingPadding().padding(room.side, if (room.tv) 28.dp else 10.dp), Arrangement.spacedBy(if (room.tv) 14.dp else 4.dp)) {
            TimeLine(playing, touch)
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
                if (room.tv) RoundButton(if (playing.paused) Icons.Rounded.PlayArrow else Icons.Rounded.Pause, if (playing.paused) "Play" else "Pause", Modifier.focusRequester(play)) { touch(); playing.toggle() }
                Say("${clock(playing.position)}  /  ${clock(playing.length)}", Modifier.weight(1f), 14.sp)
                if (playing.next != null) GlassButton("Next episode", icon = Icons.Rounded.SkipNext) { next() }
                val stream = playing.stream
                if (stream != null && (stream.audioTracks.size > 1 || stream.subtitleTracks.isNotEmpty())) RoundButton(Icons.Rounded.Subtitles, "Sound and subtitles", size = 44.dp) { show(Panel.Tracks) }
                RoundButton(Icons.Rounded.Tune, "Quality and speed", size = 44.dp) { show(Panel.More) }
            }
        }
    }
}

@Composable
private fun TimeLine(playing: Playing, touch: () -> Unit) {
    val source = remember { MutableInteractionSource() }
    val focused by source.collectIsFocusedAsState()
    var drag by remember { mutableStateOf<Float?>(null) }
    val length = playing.length.coerceAtLeast(1)
    val at = drag ?: (playing.position.toFloat() / length).coerceIn(0f, 1f)
    BoxWithConstraints(
        Modifier.fillMaxWidth().height(36.dp).semantics { contentDescription = "Position" }
            .onPreviewKeyEvent { event ->
                val way = when (event.nativeKeyEvent.keyCode) {
                    KeyEvent.KEYCODE_DPAD_LEFT -> -1
                    KeyEvent.KEYCODE_DPAD_RIGHT -> 1
                    else -> return@onPreviewKeyEvent false
                }
                if (event.type == KeyEventType.KeyDown) {
                    touch()
                    // Faster the longer it is held down.
                    playing.skip(way * if (event.nativeKeyEvent.repeatCount > 12) 60_000L else if (event.nativeKeyEvent.repeatCount > 4) 30_000L else 10_000L)
                }
                true
            }
            .focusable(interactionSource = source)
            .pointerInput(length) {
                detectTapGestures { playing.seek((it.x / size.width * length).toLong()); touch() }
            }
            .pointerInput(length) {
                detectHorizontalDragGestures(
                    onDragStart = { drag = (it.x / size.width).coerceIn(0f, 1f) },
                    onDragCancel = { drag = null },
                    onDragEnd = { drag?.let { playing.seek((it * length).toLong()) }; drag = null; touch() },
                ) { change, _ -> drag = (change.position.x / size.width).coerceIn(0f, 1f); touch() }
            },
        Alignment.CenterStart,
    ) {
        Box(Modifier.fillMaxWidth().height(5.dp).clip(CircleShape).background(Color.White.copy(alpha = 0.3f))) { Box(Modifier.fillMaxWidth(at).fillMaxHeight().background(Color.White)) }
        val dot = if (focused || drag != null) 20.dp else 14.dp
        Box(Modifier.offset(x = (maxWidth - dot) * at).size(dot).then(if (focused) Modifier.border(3.dp, Color.Black.copy(alpha = 0.4f), CircleShape) else Modifier).clip(CircleShape).background(Color.White))
        if (drag != null) Box(Modifier.offset(x = (maxWidth - 72.dp) * at, y = (-34).dp).width(72.dp).clip(CircleShape).background(Glass).padding(vertical = 4.dp), Alignment.Center) { Say(clock((at * length).toLong()), size = 14.sp, weight = FontWeight.Medium) }
    }
}

/** The frosted panel at the side: sound and subtitles, or quality and speed. */
@Composable
private fun BoxScope.Choose(playing: Playing, panel: Panel, done: () -> Unit) {
    val room = LocalRoom.current
    val first = remember { FocusRequester() }
    LaunchedEffect(panel) { if (room.tv) { delay(30); runCatching { first.requestFocus() } } }
    val stream = playing.stream
    Column(
        Modifier.align(Alignment.CenterEnd).safeDrawingPadding().padding(16.dp).width(320.dp).clip(RoundedCornerShape(28.dp)).background(Color(0xF01C1C1E))
            .pointerInput(Unit) { detectTapGestures {} }.verticalScroll(rememberScrollState()).padding(10.dp),
    ) {
        var start: FocusRequester? = first
        @Composable
        fun pick(text: String, detail: String, on: Boolean, act: () -> Unit) {
            val here = start.also { start = null }
            MenuRow(if (on) Icons.Rounded.Check else null, text, if (here != null) Modifier.focusRequester(here) else Modifier, detail) { act(); done() }
        }
        when (panel) {
            Panel.Tracks -> {
                Label("Sound")
                stream?.audioTracks.orEmpty().forEach { track -> pick(track.name, track.detail, track.index == stream?.audio) { playing.pickAudio(track.index) } }
                Label("Subtitles")
                pick("Off", "", stream?.subtitle == null) { playing.pickSubtitle(null) }
                stream?.subtitleTracks.orEmpty().forEach { track -> pick(track.name, track.detail, track.index == stream?.subtitle) { playing.pickSubtitle(track.index) } }
            }
            Panel.More -> {
                Label("Quality")
                QUALITIES.forEach { (bitrate, name) -> pick(name, if (bitrate == playing.quality) (if (stream?.converted == true) "Converted by your server" else stream?.summary.orEmpty()) else "", bitrate == playing.quality) { playing.pickQuality(bitrate) } }
                Label("Speed")
                SPEEDS.forEach { speed -> pick("${speed.toString().removeSuffix(".0")}×", "", speed == playing.speed) { playing.pickSpeed(speed) } }
            }
        }
    }
}

@Composable
private fun Label(text: String) = Say(text, Modifier.padding(start = 16.dp, top = 12.dp, bottom = 4.dp), 13.sp, FontWeight.Medium, Dim)

private fun fullScreen(activity: Activity, turn: Boolean) {
    if (turn) activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
    WindowCompat.getInsetsController(activity.window, activity.window.decorView).apply {
        systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        hide(WindowInsetsCompat.Type.systemBars())
    }
}

private fun restore(activity: Activity) {
    activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
    WindowCompat.getInsetsController(activity.window, activity.window.decorView).show(WindowInsetsCompat.Type.systemBars())
}
