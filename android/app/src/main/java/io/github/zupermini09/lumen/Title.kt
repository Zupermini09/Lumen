package io.github.zupermini09.lumen

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Replay
import androidx.compose.material.icons.rounded.Tv
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.zupermini09.lumen.core.Card
import io.github.zupermini09.lumen.core.Catalog
import io.github.zupermini09.lumen.core.Version
import kotlinx.coroutines.launch

/** A film, an episode, or a show with its seasons. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun TitlePage(pages: Pages, place: Place, what: What.Title) {
    val room = LocalRoom.current
    val app = pages.app
    val id = what.card.id
    val series = what.card.kind == "Series"
    val loaded = load(pages, place, "details") { it.details(id) }
    if (loaded is Load.Failed) return Sorry(loaded.reason, loaded.again)
    val details = (loaded as? Load.Ready)?.value
    val card = details?.card ?: what.card
    val next = if (series) load(pages, place, "next") { it.nextEpisode(id) } else null
    val episode = (next as? Load.Ready)?.value
    val similar = (load(pages, place, "similar") { it.similar(id) } as? Load.Ready)?.value.orEmpty()
    var version by rememberSaveable { mutableStateOf<String?>(null) }

    fun tell(work: (Catalog) -> Unit) {
        app.background.launch { if (runCatching { work(pages.session.catalog) }.isSuccess) app.changed() }
    }

    val scroll = rememberLazyListState()
    val away by remember { derivedStateOf { if (scroll.firstVisibleItemIndex > 0) 1f else (scroll.firstVisibleItemScrollOffset / 900f).coerceIn(0f, 1f) } }
    val high = if (room.wide) room.height else room.height * 0.62f
    Box(Modifier.fillMaxSize()) {
        Art(card.backdrop ?: card.wide ?: card.poster, Modifier.fillMaxWidth().height(high).graphicsLayer { alpha = 1f - 0.8f * away }, true)
        val first = remember { FocusRequester() }
        FocusOnTv(first, details != null && (next == null || next is Load.Ready))
        CalmPage { LazyColumn(Modifier.fillMaxSize(), scroll, PaddingValues(bottom = 60.dp), verticalArrangement = Arrangement.spacedBy(26.dp)) {
            item(key = "top") {
                Column(
                    Modifier.padding(top = if (room.tv) 84.dp else if (room.wide) room.height * 0.3f else high * 0.62f, start = room.side, end = room.side).widthIn(max = 640.dp),
                    Arrangement.spacedBy(12.dp),
                ) {
                    Name(card, 92.dp)
                    if (card.kind == "Episode") Say(listOfNotNull(card.code, card.name).joinToString("  "), size = 18.sp, weight = FontWeight.SemiBold, lines = 2)
                    Facts(card)
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(10.dp), itemVerticalAlignment = Alignment.CenterVertically) {
                        val target = if (series) episode else card
                        if (target != null && target.playable) {
                            val verb = if (target.progress != null) "Resume" else "Play"
                            MainButton(if (series) listOfNotNull(verb, target.code).joinToString(" ") else verb, Icons.Rounded.PlayArrow, Modifier.focusRequester(first)) { pages.play(target, version = version) }
                            if (target.progress != null) RoundButton(Icons.Rounded.Replay, "Play from the beginning") { pages.play(target, 0, version) }
                        }
                        RoundButton(Icons.Rounded.Check, if (card.played) "Mark as not watched" else "Mark as watched", on = card.played) { tell { it.setPlayed(id, !card.played) } }
                        RoundButton(Icons.Rounded.Add, if (card.favorite) "Remove from my list" else "Add to my list", on = card.favorite) { tell { it.setFavorite(id, !card.favorite) } }
                        val show = card.seriesId
                        if (show != null) RoundButton(Icons.Rounded.Tv, "Go to the show") { pages.open(What.Title(pages.showOf(card, show), card.seasonId)) }
                    }
                    if (card.overview.isNotEmpty()) Story(card.overview)
                    val genres = details?.genres.orEmpty()
                    if (genres.isNotEmpty()) Say(genres.joinToString(", "), size = 14.sp, color = Dim, lines = 2)
                }
            }
            val versions = details?.versions.orEmpty()
            if (versions.size > 1) item(key = "versions") { Versions(versions, version ?: versions.first().id) { version = it } }
            if (series) item(key = "episodes") { Seasons(pages, place, id, what.season, episode) }
            val credits = details?.credits.orEmpty()
            if (credits.isNotEmpty()) item(key = "credits") {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Heading("Cast and crew")
                    LazyRow(contentPadding = PaddingValues(horizontal = room.side, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                        items(credits) { person ->
                            Column(Modifier.width(96.dp), Arrangement.spacedBy(2.dp), Alignment.CenterHorizontally) {
                                Box(Modifier.press(CircleShape, 1.08f) { pages.open(What.Shelf(personCard(person.id, person.name))) }.fillMaxWidth().aspectRatio(1f).semantics { contentDescription = person.name }) {
                                    if (person.picture != null) Picture(person.picture, Modifier.fillMaxSize())
                                    else Box(Modifier.fillMaxSize().background(SurfaceHigh), Alignment.Center) { Say(person.name.take(1), size = 30.sp, weight = FontWeight.SemiBold, color = Dim) }
                                }
                                Say(person.name, Modifier.padding(top = 6.dp), 13.sp, FontWeight.Medium, align = TextAlign.Center)
                                Say(person.role, size = 12.sp, color = Dim, align = TextAlign.Center)
                            }
                        }
                    }
                }
            }
            if (similar.isNotEmpty()) item(key = "similar") { ShelfRow("More like this", similar, false, onLong = { pages.held = it }) { pages.choose(it) } }
        } }
        if (!room.tv) RoundButton(Icons.AutoMirrored.Rounded.ArrowBack, "Back", Modifier.statusBarsPadding().padding(room.side, 8.dp), 44.dp) { pages.back() }
    }
}

private fun personCard(id: String, name: String) = Card(
    id = id, kind = "Person", collection = null, name = name, headline = name, subtitle = "", code = null, overview = "", facts = emptyList(), rating = null, poster = null, wide = null,
    backdrop = null, logo = null, progress = null, resumeMs = 0, lengthMs = 0, played = false, favorite = false, unwatched = 0, playable = false, audio = false, seriesId = null, seasonId = null, number = null,
)

/** The plot. Long ones open up when asked. */
@Composable
private fun Story(text: String) {
    var all by rememberSaveable { mutableStateOf(false) }
    val body = @Composable { modifier: Modifier -> Say(text, modifier, 15.sp, color = Ink.copy(alpha = 0.88f), lines = if (all) 40 else 4) }
    if (text.length > 200) Box(Modifier.press(RoundedCornerShape(12.dp), 1.01f) { all = !all }) { body(Modifier.padding(2.dp)) } else body(Modifier)
}

@Composable
private fun Versions(versions: List<Version>, chosen: String, choose: (String) -> Unit) = Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
    Heading("Versions")
    LazyRow(contentPadding = PaddingValues(horizontal = LocalRoom.current.side, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        items(versions, key = { it.id }) { version ->
            GlassButton(listOf(version.name, version.summary).filter { it.isNotEmpty() }.joinToString("   ").ifEmpty { "Version" }, on = version.id == chosen) { choose(version.id) }
        }
    }
}

@Composable
private fun Seasons(pages: Pages, place: Place, series: String, wanted: String?, next: Card?) {
    val room = LocalRoom.current
    val seasons = when (val seasons = load(pages, place, "seasons") { it.seasons(series) }) {
        is Load.Ready -> seasons.value
        is Load.Failed -> return Say(seasons.reason, Modifier.padding(horizontal = room.side), color = Red, lines = 4)
        Load.Waiting -> return Waiting(Modifier.fillMaxWidth().height(160.dp))
    }
    var chosen by rememberSaveable { mutableStateOf(wanted) }
    val season = seasons.firstOrNull { it.id == chosen } ?: seasons.firstOrNull { it.id == next?.seasonId } ?: seasons.firstOrNull() ?: return
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        if (seasons.size == 1) Heading(season.name)
        else LazyRow(contentPadding = PaddingValues(horizontal = room.side, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            items(seasons, key = { it.id }) { GlassButton(it.name, on = it.id == season.id) { chosen = it.id } }
        }
        val episodes = when (val episodes = load(pages, place, "episodes ${season.id}") { it.episodes(series, season.id) }) {
            is Load.Ready -> episodes.value
            is Load.Failed -> return@Column Say(episodes.reason, Modifier.padding(horizontal = room.side), color = Red, lines = 4)
            Load.Waiting -> return@Column Waiting(Modifier.fillMaxWidth().height(200.dp))
        }
        // The show's name on every episode says nothing here.
        val shown = remember(episodes) { episodes.map { it.copy(headline = it.name, subtitle = listOfNotNull(it.code, it.facts.lastOrNull()).joinToString("  "), poster = null) } }
        if (room.wide) ShelfRow(null, shown, true, onLong = { card -> pages.held = episodes.first { it.id == card.id } }) { card -> pages.play(episodes.first { it.id == card.id }) }
        else Column(Modifier.padding(horizontal = room.side), Arrangement.spacedBy(18.dp)) {
            shown.forEachIndexed { i, card ->
                Column(Modifier.press(Round, 1.01f, onLong = { pages.held = episodes[i] }) { pages.play(episodes[i]) }, Arrangement.spacedBy(8.dp)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
                        Box(Modifier.width(142.dp).aspectRatio(16f / 9).clip(RoundedCornerShape(14.dp))) {
                            Picture(card.wide, Modifier.fillMaxSize(), card.code.orEmpty())
                            card.progress?.let { Bar(it, Modifier.align(Alignment.BottomCenter).padding(10.dp).fillMaxWidth()) }
                        }
                        Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
                            Say(listOfNotNull(card.number?.let { "$it." }, card.name).joinToString(" "), size = 16.sp, weight = FontWeight.Medium, lines = 2)
                            val left = if (card.progress != null) "${words(card.lengthMs - card.resumeMs)} left" else card.facts.lastOrNull().orEmpty()
                            Say(left, size = 13.sp, color = Dim)
                        }
                        if (card.played) Icon(Icons.Rounded.Check, "Watched", tint = Dim)
                    }
                    if (card.overview.isNotEmpty()) Say(card.overview, size = 14.sp, color = Dim, lines = 2)
                }
            }
        }
    }
}
