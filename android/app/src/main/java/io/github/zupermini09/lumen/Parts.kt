package io.github.zupermini09.lumen

import android.view.KeyEvent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.focusRestorer
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.drawOutline
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import coil3.compose.AsyncImage
import io.github.zupermini09.lumen.core.Card

val Round = RoundedCornerShape(18.dp)

/** Can be tapped, and shows clearly when the remote is on it. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun Modifier.press(shape: Shape, lift: Float = 1.05f, enabled: Boolean = true, gap: Dp = 0.dp, onLong: (() -> Unit)? = null, onClick: () -> Unit): Modifier {
    val source = remember { MutableInteractionSource() }
    val focused by source.collectIsFocusedAsState()
    val pressed by source.collectIsPressedAsState()
    val scale by animateFloatAsState(if (pressed) 0.97f else if (focused) lift else 1f, label = "lift")
    return this
        .zIndex(if (focused) 1f else 0f)
        .graphicsLayer { scaleX = scale; scaleY = scale }
        .then(if (!focused) Modifier else if (gap == 0.dp) Modifier.border(3.dp, Color.White, shape) else Modifier.drawBehind {
            // Around white buttons a white ring needs some distance.
            val more = gap.toPx()
            val ring = shape.createOutline(Size(size.width + 2 * more, size.height + 2 * more), layoutDirection, this)
            translate(-more, -more) { drawOutline(ring, Color.White, style = Stroke(3.dp.toPx())) }
        })
        .clip(shape)
        .combinedClickable(source, null, enabled = enabled, onLongClick = onLong, onClick = onClick)
}

@Composable
fun MainButton(text: String, icon: ImageVector? = null, modifier: Modifier = Modifier, enabled: Boolean = true, busy: Boolean = false, onClick: () -> Unit) = Row(
    modifier.press(CircleShape, enabled = enabled && !busy, gap = 5.dp, onClick = onClick).background(if (enabled) Ink else SurfaceHigh).heightIn(min = 48.dp).padding(horizontal = 24.dp),
    Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally), Alignment.CenterVertically,
) {
    val color = if (enabled) Color.Black else Dim
    if (busy) CircularProgressIndicator(Modifier.size(20.dp), color, 2.dp) else {
        if (icon != null) Icon(icon, null, Modifier.size(22.dp), color)
        Say(text, size = 16.sp, weight = FontWeight.SemiBold, color = color)
    }
}

@Composable
fun GlassButton(text: String, modifier: Modifier = Modifier, icon: ImageVector? = null, on: Boolean = false, onClick: () -> Unit) = Row(
    modifier.press(CircleShape, gap = if (on) 5.dp else 0.dp, onClick = onClick).background(if (on) Ink else Glass).heightIn(min = 44.dp).padding(horizontal = 18.dp),
    Arrangement.spacedBy(8.dp), Alignment.CenterVertically,
) {
    if (icon != null) Icon(icon, null, Modifier.size(20.dp), if (on) Color.Black else Ink)
    Say(text, weight = FontWeight.Medium, color = if (on) Color.Black else Ink)
}

@Composable
fun RoundButton(icon: ImageVector, name: String, modifier: Modifier = Modifier, size: Dp = 48.dp, on: Boolean = false, tint: Color = Ink, onClick: () -> Unit) = Box(
    modifier.press(CircleShape, 1.1f, gap = if (on) 5.dp else 0.dp, onClick = onClick).background(if (on) Ink else Glass).size(size).semantics { contentDescription = name }, Alignment.Center,
) { Icon(icon, null, Modifier.size(size * 0.5f), if (on) Color.Black else tint) }

@Composable
fun Entry(
    text: String, change: (String) -> Unit, hint: String, modifier: Modifier = Modifier, secret: Boolean = false,
    options: KeyboardOptions = KeyboardOptions.Default, onDone: (() -> Unit)? = null, front: @Composable (RowScope.() -> Unit)? = null,
) {
    val source = remember { MutableInteractionSource() }
    val focused by source.collectIsFocusedAsState()
    val focus = LocalFocusManager.current
    // On a TV the field would keep the arrow keys for itself.
    val leave = Modifier.onPreviewKeyEvent { event ->
        val way = when (event.nativeKeyEvent.keyCode) {
            KeyEvent.KEYCODE_DPAD_DOWN -> FocusDirection.Down
            KeyEvent.KEYCODE_DPAD_UP -> FocusDirection.Up
            else -> return@onPreviewKeyEvent false
        }
        event.type == KeyEventType.KeyDown && focus.moveFocus(way)
    }
    BasicTextField(
        text, change, modifier.then(leave).semantics { contentDescription = hint }, singleLine = true, cursorBrush = SolidColor(Ink), interactionSource = source, keyboardOptions = options,
        keyboardActions = if (onDone == null) KeyboardActions.Default else KeyboardActions { onDone() },
        visualTransformation = if (secret) PasswordVisualTransformation() else VisualTransformation.None,
        textStyle = TextStyle(color = Ink, fontSize = 16.sp, fontFamily = LocalType.current.text),
        decorationBox = { field ->
            Row(
                Modifier.fillMaxWidth().background(Surface, CircleShape).border(if (focused) 2.dp else 1.dp, if (focused) Color.White else Color.White.copy(alpha = 0.16f), CircleShape).heightIn(min = 54.dp).padding(horizontal = 22.dp),
                Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
            ) {
                front?.invoke(this)
                Box(Modifier.weight(1f)) {
                    if (text.isEmpty()) Say(hint, size = 16.sp, color = Dim)
                    field()
                }
            }
        },
    )
}

@Composable
fun Picture(url: String?, modifier: Modifier = Modifier, name: String = "", scale: ContentScale = ContentScale.Crop) = Box(modifier.background(Surface), Alignment.Center) {
    if (url == null) Say(name, Modifier.padding(10.dp), 14.sp, FontWeight.SemiBold, Dim, 4, TextAlign.Center)
    else AsyncImage(url, null, Modifier.fillMaxSize(), contentScale = scale)
}

@Composable
fun Waiting(modifier: Modifier = Modifier.fillMaxSize()) = Box(modifier, Alignment.Center) { CircularProgressIndicator(Modifier.size(34.dp), Ink.copy(alpha = 0.8f), 3.dp) }

/** Something went wrong on the whole page. */
@Composable
fun Sorry(text: String, again: () -> Unit) {
    val first = remember { FocusRequester() }
    FocusOnTv(first)
    Column(Modifier.fillMaxSize().padding(32.dp), Arrangement.spacedBy(20.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
        Say(text, Modifier.widthIn(max = 460.dp), 16.sp, color = Ink, lines = 8, align = TextAlign.Center)
        MainButton("Try again", modifier = Modifier.focusRequester(first), onClick = again)
    }
}

/** Up to the edges of the screen again, inside a page that keeps its distance from them. */
fun Modifier.bleed(side: Dp) = layout { measurable, constraints ->
    val more = side.roundToPx() * 2
    val placeable = measurable.measure(constraints.copy(minWidth = constraints.maxWidth + more, maxWidth = constraints.maxWidth + more))
    layout(constraints.maxWidth, placeable.height) { placeable.place(-more / 2, 0) }
}

/** Below pictures, so that text on them can be read. */
fun Modifier.shade(from: Float = 0f, to: Float = 0.9f) = background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = from), Color.Black.copy(alpha = to))))

@Composable
fun Bar(progress: Float, modifier: Modifier = Modifier) = Box(modifier.height(4.dp).clip(CircleShape).background(Color.White.copy(alpha = 0.32f))) {
    Box(Modifier.fillMaxWidth(progress.coerceIn(0f, 1f)).height(4.dp).clip(CircleShape).background(Color.White))
}

/** A title on a shelf. */
@Composable
fun Tile(card: Card, wide: Boolean, modifier: Modifier = Modifier, fill: Boolean = false, shelf: String = "", onFocus: () -> Unit = {}, onLong: (() -> Unit)? = null, onClick: () -> Unit) {
    val room = LocalRoom.current
    val across = if (wide) room.still else room.poster
    val person = card.kind == "Person"
    val place = LocalPlace.current
    val name = "$shelf/${card.id}"
    val focus = remember { FocusRequester() }
    if (room.tv) LaunchedEffect(Unit) { if (place?.focused == name) runCatching { focus.requestFocus() } }
    val shape = if (person) CircleShape else Round
    Column(modifier.then(if (fill) Modifier.fillMaxWidth() else Modifier.width(across)), Arrangement.spacedBy(2.dp), if (person) Alignment.CenterHorizontally else Alignment.Start) {
        val shaped = if (person || card.audio || card.kind == "MusicAlbum") 1f else if (wide) 16f / 9 else 2f / 3
        Box(
            Modifier.focusRequester(focus).onFocusChanged {
                if (it.isFocused) {
                    place?.focused = name
                    onFocus()
                }
            }.press(shape, onLong = onLong, onClick = onClick).fillMaxWidth().aspectRatio(shaped)
                .semantics { contentDescription = listOf(card.headline, card.subtitle).filter { it.isNotEmpty() }.joinToString(", ") },
        ) {
            Picture(if (wide) card.wide ?: card.poster else card.poster ?: card.wide, Modifier.fillMaxSize(), card.headline)
            card.progress?.let { Bar(it, Modifier.align(Alignment.BottomCenter).padding(12.dp).fillMaxWidth()) }
            val corner = Modifier.align(Alignment.TopEnd).padding(8.dp)
            // Someone who is watching it again is not done with it.
            if (card.played && card.progress == null && card.kind != "Person") Box(corner.background(Glass, CircleShape).size(24.dp), Alignment.Center) { Icon(Icons.Rounded.Check, "Watched", Modifier.size(16.dp), Ink) }
            else if (card.unwatched > 0 && card.kind == "Series") Box(corner.background(Glass, CircleShape).padding(horizontal = 9.dp, vertical = 2.dp)) { Say("${card.unwatched}", size = 12.sp, weight = FontWeight.SemiBold) }
        }
        Spacer(Modifier.height(6.dp))
        val align = if (person) TextAlign.Center else TextAlign.Start
        Say(card.headline, size = 14.sp, weight = FontWeight.Medium, align = align)
        val left = if (card.progress != null) "${words(card.lengthMs - card.resumeMs)} left" else null
        val line = if (left == null) card.subtitle else listOfNotNull(card.code, left).joinToString(", ")
        if (line.isNotEmpty()) Say(line, size = 13.sp, color = Dim, align = align)
    }
}

/** "1 h 5 min" */
fun words(ms: Long): String {
    val minutes = ((ms + 30_000) / 60_000).coerceAtLeast(1)
    return if (minutes < 60) "$minutes min" else if (minutes % 60 == 0L) "${minutes / 60} h" else "${minutes / 60} h ${minutes % 60} min"
}

/** "1:05:09" */
fun clock(ms: Long): String {
    val s = ms.coerceAtLeast(0) / 1000
    return if (s >= 3600) "%d:%02d:%02d".format(s / 3600, s / 60 % 60, s % 60) else "%d:%02d".format(s / 60, s % 60)
}

@Composable
fun Heading(text: String, modifier: Modifier = Modifier) = Say(text, modifier.padding(horizontal = LocalRoom.current.side), 20.sp, FontWeight.SemiBold)

/** A row of titles. The remote comes back to where it was. */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun ShelfRow(
    title: String?, cards: List<Card>, wide: Boolean, modifier: Modifier = Modifier, first: FocusRequester? = null, state: LazyListState = rememberLazyListState(),
    onFocus: (Card) -> Unit = {}, onLong: ((Card) -> Unit)? = null, open: (Card) -> Unit,
) {
    Column(modifier, Arrangement.spacedBy(10.dp)) {
        if (title != null) Heading(title)
        Across {
            LazyRow(
                Modifier.fillMaxWidth().then(if (first != null) Modifier.focusRequester(first) else Modifier).focusRestorer(), state,
                contentPadding = PaddingValues(horizontal = LocalRoom.current.side, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                itemsIndexed(cards, key = { i, card -> "${card.id} $i" }) { _, card ->
                    Tile(card, wide, shelf = title.orEmpty(), onFocus = { onFocus(card) }, onLong = onLong?.let { { it(card) } }) { open(card) }
                }
            }
        }
    }
}

/** Year, length, rating. */
@Composable
fun Facts(card: Card, modifier: Modifier = Modifier) = Row(modifier, Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
    card.facts.forEach { Say(it, size = 14.sp, color = Ink.copy(alpha = 0.86f)) }
    card.rating?.let { Say("★ ${"%.1f".format(it)}", size = 14.sp, color = Ink.copy(alpha = 0.86f)) }
}
