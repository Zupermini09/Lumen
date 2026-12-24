package io.github.zupermini09.lumen

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Remove
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material.icons.rounded.Tv
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.zupermini09.lumen.core.Card
import io.github.zupermini09.lumen.core.Catalog
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val clear = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
        enableEdgeToEdge(clear, clear)
        val app = application as LumenApp
        setContent {
            Look {
                val session = app.session
                if (session == null) SignIn(app) else key(session) { SignedIn(app, session) }
            }
        }
    }
}

@Composable
private fun SignedIn(app: LumenApp, session: Session) {
    val pages = remember { Pages(app, session) }
    val kept = rememberSaveableStateHolder()
    val place = pages.now
    val shown = remember { mutableSetOf<Int>() }
    LaunchedEffect(place) {
        // Pages that were left for good need no memory of how far they were scrolled.
        shown += place.id
        shown.filter { id -> pages.stack.none { it.id == id } }.forEach { kept.removeState(it); shown -= it }
    }
    BackHandler(pages.stack.size > 1) { pages.back() }
    kept.SaveableStateProvider(place.id) {
        CompositionLocalProvider(LocalPlace provides place) {
            when (val what = place.what) {
                What.Home -> Home(pages, place)
                What.Search -> Search(pages, place)
                What.Settings -> SettingsPage(pages)
                is What.Shelf -> ShelfPage(pages, place, what.card)
                is What.Title -> TitlePage(pages, place, what)
                is What.Play -> key(place.id) { PlayerPage(pages, what) }
            }
        }
    }
    val room = LocalRoom.current
    if (!room.wide && (place.what == What.Home || place.what == What.Search || place.what == What.Settings)) Dock(pages)
    pages.held?.let { HeldMenu(pages, it) }
}

/** The floating bar at the bottom of a phone. */
@Composable
private fun Dock(pages: Pages) = Box(Modifier.fillMaxSize(), Alignment.BottomCenter) {
    // What runs along underneath fades away, so that the names in the bar can be read.
    Box(Modifier.fillMaxWidth().height(130.dp).shade(0f, 0.9f))
    Row(Modifier.navigationBarsPadding().padding(bottom = 12.dp).clip(CircleShape).background(Color(0xF2242427)).padding(6.dp), Arrangement.spacedBy(4.dp)) {
        DockButton(pages, What.Home, Icons.Rounded.Home, "Home")
        DockButton(pages, What.Search, Icons.Rounded.Search, "Search")
        DockButton(pages, What.Settings, Icons.Rounded.Tune, "Settings")
    }
}

@Composable
private fun DockButton(pages: Pages, what: What, icon: ImageVector, name: String) {
    val on = pages.now.what == what
    Row(
        Modifier.press(CircleShape) { pages.jump(what) }.background(if (on) Color.White.copy(alpha = 0.16f) else Color.Transparent).padding(horizontal = 20.dp, vertical = 12.dp),
        Arrangement.spacedBy(8.dp), Alignment.CenterVertically,
    ) {
        Icon(icon, if (on) null else name, Modifier.size(24.dp), if (on) Ink else Dim)
        if (on) Say(name, size = 14.sp, weight = FontWeight.SemiBold)
    }
}

/** The bar at the top of a TV or tablet: the libraries by name. */
@Composable
fun TopBar(pages: Pages, libraries: List<Card>, modifier: Modifier = Modifier) {
    val room = LocalRoom.current
    val now = pages.now.what
    Row(modifier.fillMaxWidth().statusBarsPadding().padding(end = room.side).padding(vertical = if (room.tv) 16.dp else 4.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        // The space around the row is inside it, or the ring around the button in focus is cut off.
        LazyRow(Modifier.weight(1f), contentPadding = PaddingValues(start = room.side, end = 8.dp, top = 8.dp, bottom = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            item { GlassButton("Home", on = now == What.Home) { pages.jump(What.Home) } }
            items(libraries, key = { it.id }) { library -> GlassButton(library.name, on = (now as? What.Shelf)?.card?.id == library.id) { pages.jump(What.Shelf(library)) } }
        }
        RoundButton(Icons.Rounded.Search, "Search", size = 44.dp, on = now == What.Search) { pages.jump(What.Search) }
        RoundButton(Icons.Rounded.Tune, "Settings", size = 44.dp, on = now == What.Settings) { pages.jump(What.Settings) }
    }
}

/** For titles that were held down. */
@Composable
private fun HeldMenu(pages: Pages, card: Card) {
    val app = pages.app
    val first = remember { FocusRequester() }
    val tv = LocalRoom.current.tv
    LaunchedEffect(card) { if (tv) runCatching { first.requestFocus() } }
    fun tell(work: (Catalog) -> Unit) {
        pages.held = null
        app.background.launch { if (runCatching { work(pages.session.catalog) }.isSuccess) app.changed() }
    }
    fun go(way: () -> Unit) {
        pages.held = null
        way()
    }
    BackHandler { pages.held = null }
    Box(
        Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.6f)).clickable(remember { MutableInteractionSource() }, null) { pages.held = null }.navigationBarsPadding().padding(20.dp),
        if (tv) Alignment.Center else Alignment.BottomCenter,
    ) {
        Column(Modifier.widthIn(max = 420.dp).fillMaxWidth().clip(RoundedCornerShape(28.dp)).background(Surface).padding(10.dp)) {
            Say(card.headline, Modifier.padding(horizontal = 16.dp, vertical = 10.dp), 17.sp, FontWeight.SemiBold)
            if (card.playable) MenuRow(Icons.Rounded.PlayArrow, if (card.progress != null) "Resume" else "Play", Modifier.focusRequester(first)) { go { pages.play(card) } }
            MenuRow(Icons.Rounded.Info, "Details", if (card.playable) Modifier else Modifier.focusRequester(first)) { go { pages.choose(card) } }
            val series = card.seriesId
            if (series != null) MenuRow(Icons.Rounded.Tv, "Go to the show") { go { pages.open(What.Title(pages.showOf(card, series), card.seasonId)) } }
            if (card.kind in listOf("Movie", "Episode", "Series", "Season", "Video", "MusicVideo"))
                MenuRow(Icons.Rounded.Check, if (card.played) "Mark as not watched" else "Mark as watched") { tell { it.setPlayed(card.id, !card.played) } }
            MenuRow(if (card.favorite) Icons.Rounded.Remove else Icons.Rounded.Add, if (card.favorite) "Remove from my list" else "Add to my list") { tell { it.setFavorite(card.id, !card.favorite) } }
        }
    }
}

@Composable
fun MenuRow(icon: ImageVector?, text: String, modifier: Modifier = Modifier, detail: String = "", onClick: () -> Unit) = Row(
    modifier.fillMaxWidth().press(RoundedCornerShape(18.dp), 1.02f, onClick = onClick).heightIn(min = 52.dp).padding(horizontal = 16.dp, vertical = 8.dp),
    Arrangement.spacedBy(14.dp), Alignment.CenterVertically,
) {
    if (icon != null) Icon(icon, null, Modifier.size(22.dp), Ink) else Box(Modifier.size(22.dp))
    Column {
        Say(text, size = 16.sp)
        if (detail.isNotEmpty()) Say(detail, size = 13.sp, color = Dim)
    }
}
