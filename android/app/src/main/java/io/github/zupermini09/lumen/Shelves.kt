package io.github.zupermini09.lumen

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.ArrowDownward
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.zupermini09.lumen.core.Card
import io.github.zupermini09.lumen.core.Choice
import io.github.zupermini09.lumen.core.Order
import io.github.zupermini09.lumen.core.Page
import io.github.zupermini09.lumen.core.Shelf
import io.github.zupermini09.lumen.core.Trouble
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

private const val PAGE = 60

/** A long list, a page at a time. */
private class Growing {
    var cards = mutableStateListOf<Card>()
    var total by mutableIntStateOf(-1)
    var trouble by mutableStateOf<String?>(null)
    var choice by mutableStateOf(Choice(Order.NAME, false, false, null))

    /** What the list was loaded for, to notice when it is out of date. */
    var loadedFor: Any? = null
}

private val ORDERS = listOf(Order.NAME to "Name", Order.ADDED to "New", Order.RELEASED to "Year", Order.RATING to "Rating", Order.LENGTH to "Length")

/** What a library, collection, album or person has. */
@Composable
fun ShelfPage(pages: Pages, place: Place, parent: Card) {
    val room = LocalRoom.current
    val app = pages.app
    val list = remember { place.lists.getOrPut("grid") { Growing() } as Growing }
    val grid = rememberLazyGridState()
    var tries by remember { mutableIntStateOf(0) }
    val library = parent.kind == "CollectionFolder" || parent.kind == "UserView"
    val sortable = library || parent.kind == "Genre" || parent.kind == "BoxSet"
    val tops = load(pages, pages.stack.first(), "libraries") { it.libraries() }

    fun ask(start: Int, limit: Int) = pages.session.catalog.let { if (parent.kind == "Person") it.personTitles(parent.id).let { all -> Page(all, all.size.toUInt()) } else it.children(parent, list.choice, start.toUInt(), limit.toUInt()) }

    LaunchedEffect(list.choice, app.changes, tries) {
        val wanted = list.choice to app.changes
        suspend fun fetch(start: Int, limit: Int): Page? = try {
            list.trouble = null
            withContext(Dispatchers.IO) { ask(start, limit) }
        } catch (e: Trouble.SignedOut) {
            app.signedOut(e.reason)
            null
        } catch (e: Trouble) {
            list.trouble = e.words
            null
        }
        if (list.loadedFor != wanted) {
            // As much as was there before, so that the page does not jump.
            val same = (list.loadedFor as? Pair<*, *>)?.first == list.choice
            val page = fetch(0, if (same) maxOf(PAGE, list.cards.size) else PAGE) ?: return@LaunchedEffect
            list.cards.clear()
            list.cards += page.cards
            list.total = page.total.toInt()
            list.loadedFor = wanted
            if (!same) grid.scrollToItem(0)
        }
        snapshotFlow { grid.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0 }.collect { last ->
            while (list.cards.size < list.total && last > list.cards.size - PAGE / 2) {
                val page = fetch(list.cards.size, PAGE) ?: return@collect
                if (page.cards.isEmpty()) {
                    list.total = list.cards.size
                    return@collect
                }
                list.cards += page.cards
                if (last < list.cards.size - PAGE / 2) return@collect
            }
        }
    }

    val trouble = list.trouble
    if (list.total < 0 && trouble != null) return Sorry(trouble) { tries++ }
    val wide = list.cards.firstOrNull()?.kind in listOf("Episode", "Video", "MusicVideo")
    val first = remember { FocusRequester() }
    FocusOnTv(first, list.total >= 0)
    LazyVerticalGrid(
        GridCells.Adaptive(if (wide) room.still * 0.8f else room.poster - 12.dp), Modifier.fillMaxSize(), grid,
        contentPadding = PaddingValues(start = room.side, end = room.side, bottom = 48.dp), horizontalArrangement = Arrangement.spacedBy(16.dp), verticalArrangement = Arrangement.spacedBy(20.dp),
    ) {
        item(key = "head", span = { GridItemSpan(maxLineSpan) }) {
            Column(Modifier.statusBarsPadding().padding(top = 8.dp), Arrangement.spacedBy(14.dp)) {
                if (room.wide && library) TopBar(pages, (tops as? Load.Ready)?.value.orEmpty(), Modifier.bleed(room.side))
                Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                    if (!room.wide || !library) RoundButton(Icons.AutoMirrored.Rounded.ArrowBack, "Back", size = 44.dp) { pages.back() }
                    Say(parent.name, Modifier.weight(1f, false), 28.sp, FontWeight.Bold)
                    if (list.total > 0) Say("${list.total}", size = 15.sp, color = Dim)
                }
                if (sortable) Sorting(pages, place, parent, list, Modifier.focusRequester(first))
            }
        }
        itemsIndexed(list.cards, key = { i, card -> "${card.id} $i" }) { _, card -> Tile(card, wide, shelf = "grid", fill = true, onLong = { pages.held = card }) { pages.choose(card) } }
        if (list.total < 0) item(span = { GridItemSpan(maxLineSpan) }) { Waiting(Modifier.fillMaxWidth().height(300.dp)) }
        if (list.total == 0) item(span = { GridItemSpan(maxLineSpan) }) { Say(if (list.choice.unwatched || list.choice.genre != null) "Nothing fits these filters" else "Nothing here yet", Modifier.padding(top = 60.dp), 17.sp, color = Dim) }
        if (list.total > 0 && trouble != null) item(span = { GridItemSpan(maxLineSpan) }) { GlassButton("$trouble  Try again") { tries++ } }
    }
}

@Composable
private fun Sorting(pages: Pages, place: Place, parent: Card, list: Growing, modifier: Modifier) {
    val genres = (load(pages, place, "genres") { it.genres(parent) } as? Load.Ready)?.value.orEmpty()
    val choice = list.choice
    val side = LocalRoom.current.side
    Column(Modifier.bleed(side), Arrangement.spacedBy(10.dp)) {
        LazyRow(modifier, contentPadding = PaddingValues(horizontal = side), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            items(ORDERS) { (order, name) ->
                val on = choice.order == order
                val arrow = if (choice.reverse) Icons.Rounded.ArrowUpward else Icons.Rounded.ArrowDownward
                GlassButton(name, icon = if (on) arrow else null, on = on) { list.choice = choice.copy(order = order, reverse = on && !choice.reverse) }
            }
            item { GlassButton("Not watched", on = choice.unwatched) { list.choice = choice.copy(unwatched = !choice.unwatched) } }
        }
        if (genres.size > 1) LazyRow(contentPadding = PaddingValues(horizontal = side), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            items(genres) { genre -> GlassButton(genre, on = choice.genre == genre) { list.choice = choice.copy(genre = genre.takeIf { it != choice.genre }) } }
        }
    }
}

@Composable
fun Search(pages: Pages, place: Place) {
    val room = LocalRoom.current
    var term by rememberSaveable { mutableStateOf("") }
    var found by remember { mutableStateOf(place.lists["found"] as List<Shelf>?) }
    var trouble by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    val field = remember { FocusRequester() }
    val libraries = load(pages, pages.stack.first(), "libraries") { it.libraries() }
    LaunchedEffect(term.trim(), pages.app.changes) {
        val wanted = term.trim() to pages.app.changes
        if (term.isBlank()) {
            found = null
            return@LaunchedEffect
        }
        if (place.lists["for"] == wanted) return@LaunchedEffect
        delay(350)
        busy = true
        trouble = null
        try {
            found = withContext(Dispatchers.IO) { pages.session.catalog.search(term.trim()) }
            place.lists["found"] = found!!
            place.lists["for"] = wanted
        } catch (e: Trouble.SignedOut) {
            pages.app.signedOut(e.reason)
        } catch (e: Trouble) {
            trouble = e.words
        } finally {
            busy = false
        }
    }
    LaunchedEffect(Unit) { if (term.isEmpty() && place.focused == null) runCatching { field.requestFocus() } }
    LazyColumn(Modifier.fillMaxSize().imePadding(), contentPadding = PaddingValues(bottom = 120.dp), verticalArrangement = Arrangement.spacedBy(24.dp)) {
        item(key = "field") {
            Column {
                if (room.wide) TopBar(pages, (libraries as? Load.Ready)?.value.orEmpty()) else Column(Modifier.statusBarsPadding().height(12.dp)) {}
                Entry(
                    term, { term = it }, "Films, shows, people", Modifier.padding(horizontal = room.side).widthIn(max = 640.dp).focusRequester(field),
                    options = KeyboardOptions(imeAction = ImeAction.Search), front = { Icon(Icons.Rounded.Search, null, tint = Dim) },
                )
            }
        }
        val shelves = found
        val problem = trouble
        if (problem != null) item { Say(problem, Modifier.padding(horizontal = room.side), color = Red, lines = 5) }
        else if (shelves == null) { if (busy) item { Waiting(Modifier.fillMaxWidth().height(200.dp)) } }
        else if (shelves.isEmpty()) item { Say("Nothing found for “${term.trim()}”", Modifier.padding(horizontal = room.side), 17.sp, color = Dim, lines = 2) }
        else items(shelves, key = { it.title }) { shelf -> ShelfRow(shelf.title, shelf.cards, shelf.title == "Episodes", onLong = { if (it.kind != "Person") pages.held = it }) { pages.choose(it) } }
    }
}
