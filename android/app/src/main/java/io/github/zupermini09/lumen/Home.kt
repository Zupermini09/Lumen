package io.github.zupermini09.lumen

import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil3.compose.AsyncImage
import coil3.compose.SubcomposeAsyncImage
import io.github.zupermini09.lumen.core.Card
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The front page: one title fills the screen, the shelf at the bottom says which. */
@Composable
fun Home(pages: Pages, place: Place) {
    val room = LocalRoom.current
    val libraries = load(pages, place, "libraries") { it.libraries() }
    val next = load(pages, place, "next") { it.upNext() }
    val list = load(pages, place, "list") { it.favorites() }
    val names = (libraries as? Load.Ready)?.value.orEmpty()
    if (next is Load.Failed) return Sorry(next.reason, next.again)
    val cards = (next as? Load.Ready)?.value

    var pointed by rememberSaveable { mutableStateOf<String?>(null) }
    val shelf = rememberLazyListState()
    // On a touch screen the picture follows the shelf as it is pushed along.
    val leading by remember(cards) { derivedStateOf { cards?.getOrNull(shelf.firstVisibleItemIndex + if (shelf.firstVisibleItemScrollOffset > 300) 1 else 0) } }
    val shown = (if (room.tv) cards?.firstOrNull { it.id == pointed } else leading) ?: cards?.firstOrNull()
    val art = shown?.let { it.backdrop ?: it.wide }
    LaunchedEffect(art) { if (art != null) pages.app.store.picture = art }

    val scroll = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val away by remember { derivedStateOf { if (scroll.firstVisibleItemIndex > 0) 1f else (scroll.firstVisibleItemScrollOffset / 900f).coerceIn(0f, 1f) } }
    val high = if (room.wide) room.height else room.height * 0.655f
    Box(Modifier.fillMaxSize()) {
        Art(art, Modifier.fillMaxWidth().height(high).graphicsLayer { alpha = 1f - 0.85f * away })
        val first = remember { FocusRequester() }
        if (cards != null) FocusOnTv(first, cards.isNotEmpty())
        CalmPage { LazyColumn(Modifier.fillMaxSize(), scroll, PaddingValues(bottom = if (room.wide) 40.dp else 110.dp), verticalArrangement = Arrangement.spacedBy(26.dp)) {
            item(key = "top") {
                // A glimpse of the next shelf shows that there is more.
                val rest = room.still * 9 / 16 + if (room.tv) 128.dp else 150.dp
                Column(Modifier.fillMaxWidth().heightIn(min = if (room.wide) room.height - rest else high - 20.dp)) {
                    if (room.wide) TopBar(pages, names) else LazyRow(Modifier.statusBarsPadding().padding(top = 8.dp), contentPadding = PaddingValues(horizontal = room.side), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        items(names, key = { it.id }) { GlassButton(it.name) { pages.open(What.Shelf(it)) } }
                    }
                    Box(Modifier.fillMaxWidth().weight(1f, false).heightIn(min = 250.dp))
                }
            }
            if (cards == null) item(key = "wait") { Waiting(Modifier.fillMaxWidth().height(200.dp)) }
            else if (cards.isEmpty() && names.isEmpty() && libraries is Load.Ready) item(key = "none") { Say("Nothing here yet", Modifier.padding(horizontal = room.side), 18.sp, color = Dim) }
            else if (cards.isNotEmpty()) item(key = "next") {
                ShelfRow("Up Next", cards, true, first = first, state = shelf, onFocus = { pointed = it.id; if (away > 0f) scope.launch { scroll.animateScrollToItem(0) } }, onLong = { pages.held = it }) { card ->
                    // Something started goes on; something new is looked at first.
                    if (card.playable && (card.kind == "Episode" || card.progress != null)) pages.play(card) else pages.choose(card)
                }
            }
            val mine = (list as? Load.Ready)?.value.orEmpty()
            if (mine.isNotEmpty()) item(key = "mine") { ShelfRow("My List", mine, false, onLong = { pages.held = it }) { pages.choose(it) } }
            items(names.filter { it.collection !in listOf("boxsets", "playlists") }, key = { it.id }) { library ->
                val latest = load(pages, place, "latest ${library.id}") { it.latest(library.id) }
                val new = (latest as? Load.Ready)?.value.orEmpty()
                if (new.isNotEmpty()) ShelfRow("New in ${library.name}", new, false, onLong = { pages.held = it }) { pages.choose(it) }
            }
        } }
        if (shown != null) {
            val rest = room.still * 9 / 16 + if (room.tv) 150.dp else 172.dp
            val top = if (room.wide) room.height - rest else high - 20.dp
            Box(Modifier.fillMaxWidth().height(top).graphicsLayer { translationY = if (scroll.firstVisibleItemIndex > 0) -5000f else -scroll.firstVisibleItemScrollOffset.toFloat() }, Alignment.BottomStart) {
                About(pages, shown)
            }
        }
    }
}

/** Name, facts and buttons of what is shown. */
@Composable
private fun About(pages: Pages, card: Card) {
    val room = LocalRoom.current
    Column(Modifier.padding(horizontal = room.side).widthIn(max = if (room.tv) 460.dp else 520.dp), Arrangement.spacedBy(10.dp)) {
        Name(card, if (room.wide) 84.dp else 92.dp)
        Facts(card)
        if (card.kind == "Episode") Say(listOfNotNull(card.code, card.name).joinToString("  "), size = 16.sp, weight = FontWeight.SemiBold)
        if (room.wide && card.overview.isNotEmpty()) Say(card.overview, size = 14.sp, color = Ink.copy(alpha = 0.86f), lines = 3)
        // On a TV the shelf itself starts things; buttons up here would only be in the way of the remote.
        if (!room.tv) Row(Modifier.padding(top = 4.dp), Arrangement.spacedBy(10.dp)) {
            if (card.playable) {
                val verb = if (card.progress != null) "Resume" else "Play"
                MainButton(verb, Icons.Rounded.PlayArrow) { pages.play(card) }
            }
            GlassButton("Details", Modifier.height(48.dp), Icons.Rounded.Info) { pages.choose(card) }
        }
    }
}

/** The title as its own lettering when there is one, else in type. */
@Composable
fun Name(card: Card, height: Dp) {
    val logo = card.logo
    val inType = @Composable { Say(card.headline, size = if (LocalRoom.current.wide) 40.sp else 34.sp, weight = FontWeight.Bold, lines = 2) }
    if (logo == null) inType()
    else SubcomposeAsyncImage(
        logo, null, Modifier.height(height).widthIn(max = 340.dp).semantics { contentDescription = card.headline },
        contentScale = ContentScale.Fit, alignment = Alignment.BottomStart, error = { inType() },
    )
}

/** A picture across the page. It changes once the new one is there, never to black. */
@Composable
fun Art(url: String?, modifier: Modifier = Modifier, strong: Boolean = false) = Box(modifier.background(Color.Black)) {
    var settled by remember { mutableStateOf(url) }
    LaunchedEffect(url) {
        // While the remote runs along the shelf the picture stays.
        delay(if (settled == null) 0 else 160)
        settled = url
    }
    Crossfade(settled, animationSpec = tween(450), label = "art") { AsyncImage(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop, alignment = Alignment.TopCenter) }
    val wide = LocalRoom.current.wide
    if (wide) Box(Modifier.fillMaxSize().background(Brush.horizontalGradient(0f to Color.Black.copy(alpha = if (strong) 0.86f else 0.62f), 0.7f to Color.Transparent)))
    Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0f to Color.Black.copy(alpha = 0.35f), 0.25f to Color.Transparent, 0.45f to Color.Transparent, 1f to if (wide && !strong) Color.Black.copy(alpha = 0.85f) else Color.Black)))
}
