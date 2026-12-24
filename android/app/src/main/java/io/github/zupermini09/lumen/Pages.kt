package io.github.zupermini09.lumen

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.focus.FocusRequester
import io.github.zupermini09.lumen.core.Card
import io.github.zupermini09.lumen.core.Catalog
import io.github.zupermini09.lumen.core.Trouble
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

/** One page on the way back. Keeps what it loaded, so that going back shows it at once. */
class Place(val what: What) {
    val id = next++
    val loaded = mutableStateMapOf<String, Loaded>()

    /** Longer lists, which grow while scrolling. */
    val lists = mutableMapOf<String, Any>()

    /** Where the remote was, so that it is there again after going back. */
    var focused: String? = null

    private companion object {
        var next = 0
    }
}

class Loaded(val value: Any?, val at: Int)

sealed interface What {
    data object Home : What
    data object Search : What
    data object Settings : What
    data class Shelf(val card: Card) : What
    data class Title(val card: Card, val season: String? = null) : What
    data class Play(val card: Card, val fromMs: Long, val version: String? = null) : What
}

class Pages(val app: LumenApp, val session: Session) {
    val stack = mutableStateListOf(Place(What.Home))
    val now get() = stack.last()

    /** The title somebody held down. */
    var held by mutableStateOf<Card?>(null)

    fun open(what: What) {
        stack += Place(what)
    }

    /** From the bar at the top or bottom: the way back leads to the front page. */
    fun jump(what: What) {
        if (now.what == what) return
        while (stack.size > 1) stack.removeAt(stack.lastIndex)
        if (what != What.Home) open(what)
    }

    fun back() {
        if (stack.size > 1) stack.removeAt(stack.lastIndex)
    }

    /** What a tap on a title does: films and shows are looked at first, the rest opens or plays. */
    fun choose(card: Card) {
        val series = card.seriesId
        when (card.kind) {
            "CollectionFolder", "UserView", "BoxSet", "Folder", "Playlist", "Genre", "Person", "MusicAlbum", "MusicArtist", "PhotoAlbum" -> open(What.Shelf(card))
            "Season" -> open(if (series == null) What.Shelf(card) else What.Title(showOf(card, series), card.id))
            "Audio" -> play(card, 0)
            else -> open(What.Title(card))
        }
    }

    /** What stands in for a show until its page has loaded. */
    fun showOf(part: Card, series: String) = part.copy(
        id = series, kind = "Series", name = part.headline, subtitle = "", code = null, overview = "", facts = emptyList(), rating = null,
        progress = null, played = false, playable = false, seriesId = null, seasonId = null,
    )

    fun play(card: Card, fromMs: Long = card.resumeMs, version: String? = null) = open(What.Play(card, fromMs, version))

    /** The next episode takes the place of the one that ended. */
    fun playNext(card: Card) {
        stack[stack.lastIndex] = Place(What.Play(card, card.resumeMs))
    }
}

sealed interface Load<out T> {
    data object Waiting : Load<Nothing>
    data class Ready<T>(val value: T) : Load<T>
    data class Failed(val reason: String, val again: () -> Unit) : Load<Nothing>
}

/**
 * Loads something for a page. What was loaded before stays on screen until something newer has arrived, and also if
 * the server cannot be reached just then.
 */
@Composable
fun <T> load(pages: Pages, place: Place, key: String, ask: (Catalog) -> T): Load<T> {
    val app = pages.app
    var tries by remember(key) { mutableIntStateOf(0) }
    var trouble by remember(key) { mutableStateOf<String?>(null) }
    val changes = app.changes
    LaunchedEffect(key, changes, tries) {
        if (place.loaded[key]?.at == changes) return@LaunchedEffect
        trouble = null
        try {
            place.loaded[key] = Loaded(withContext(Dispatchers.IO) { ask(pages.session.catalog) }, changes)
        } catch (e: Trouble.SignedOut) {
            app.signedOut(e.reason)
        } catch (e: Trouble) {
            trouble = e.words
        }
    }
    val had = place.loaded[key]
    val wrong = trouble
    @Suppress("UNCHECKED_CAST")
    return if (had != null) Load.Ready(had.value as T) else if (wrong != null) Load.Failed(wrong) { tries++ } else Load.Waiting
}

val Trouble.words
    get() = when (this) {
        is Trouble.SignedOut -> reason
        is Trouble.WrongPassword -> reason
        is Trouble.Offline -> reason
        is Trouble.Other -> reason
    }

/** The page something is on. */
val LocalPlace = staticCompositionLocalOf<Place?> { null }

/** Puts the remote on something once it is there. Touch screens need no such thing. */
@Composable
fun FocusOnTv(target: FocusRequester, key: Any? = Unit) {
    val tv = LocalRoom.current.tv
    val place = LocalPlace.current
    LaunchedEffect(target, key) {
        if (!tv || place?.focused != null) return@LaunchedEffect
        repeat(20) {
            if (runCatching { target.requestFocus() }.isSuccess) return@LaunchedEffect
            delay(50)
        }
    }
}
