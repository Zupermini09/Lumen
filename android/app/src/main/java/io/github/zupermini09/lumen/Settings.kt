package io.github.zupermini09.lumen

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil3.compose.AsyncImage

/** Bits per second, and what to call it. */
val QUALITIES = listOf(0L to "Original", 20_000_000L to "High, 20 Mbit/s", 10_000_000L to "Good, 10 Mbit/s", 5_000_000L to "Medium, 5 Mbit/s", 2_500_000L to "Low, 2.5 Mbit/s")

val SUBTITLE_SIZES = listOf(0.75f to "Small", 1f to "Normal", 1.3f to "Large", 1.6f to "Very large")

@Composable
fun SettingsPage(pages: Pages) {
    val room = LocalRoom.current
    val app = pages.app
    val store = app.store
    val account = pages.session.account
    val first = remember { FocusRequester() }
    FocusOnTv(first)
    val libraries = load(pages, pages.stack.first(), "libraries") { it.libraries() }
    CalmPage { Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(bottom = if (room.tv) 40.dp else 120.dp), Arrangement.spacedBy(16.dp)) {
        if (room.wide) TopBar(pages, (libraries as? Load.Ready)?.value.orEmpty()) else Box(Modifier.statusBarsPadding().height(12.dp))
        Column(Modifier.padding(horizontal = room.side).widthIn(max = 640.dp), Arrangement.spacedBy(16.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(18.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(76.dp).clip(CircleShape).background(SurfaceHigh), Alignment.Center) {
                    if (account.avatar != null) AsyncImage(account.avatar, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                    else Say(account.userName.take(1).uppercase(), size = 32.sp, weight = FontWeight.SemiBold)
                }
                Column(Modifier.weight(1f)) {
                    Say(account.userName, size = 24.sp, weight = FontWeight.Bold)
                    Say(account.serverName, size = 14.sp, color = Dim)
                }
            }
            Group("Quality", "Lower only helps when the video keeps stopping. Your server then converts it.") {
                Choices(QUALITIES, store.quality, Modifier.focusRequester(first)) { store.quality = it }
            }
            Group("Subtitle size") { Choices(SUBTITLE_SIZES, store.subtitleSize) { store.subtitleSize = it } }
            Group("Intros and credits") { Choices(listOf(Skip.Ask to "Show a button", Skip.Always to "Skip them", Skip.Never to "Leave them"), store.skip) { store.skip = it } }
            Box(Modifier.press(RoundedCornerShape(24.dp), 1.01f) { store.autoplay = !store.autoplay }.semantics { stateDescription = if (store.autoplay) "On" else "Off" }) {
                Row(Modifier.fillMaxWidth().background(Surface).padding(20.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
                    Say("Play the next episode by itself", Modifier.weight(1f), 16.sp, FontWeight.Medium, lines = 2)
                    Switch(store.autoplay)
                }
            }
            GlassButton("Sign out") { app.signOut() }
            Say("Lumen ${BuildConfig.VERSION_NAME}", size = 13.sp, color = Dim)
        }
    } }
}

@Composable
private fun Switch(on: Boolean) = Box(
    Modifier.size(52.dp, 32.dp).clip(CircleShape).background(if (on) On else SurfaceHigh).padding(3.dp), if (on) Alignment.CenterEnd else Alignment.CenterStart,
) { Box(Modifier.size(26.dp).clip(CircleShape).background(Color.White)) }

@Composable
private fun Group(title: String, hint: String = "", content: @Composable () -> Unit) = Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(24.dp)).background(Surface).padding(20.dp), Arrangement.spacedBy(12.dp)) {
    Say(title, size = 16.sp, weight = FontWeight.Medium)
    content()
    if (hint.isNotEmpty()) Say(hint, size = 13.sp, color = Dim, lines = 3)
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun <T> Choices(all: List<Pair<T, String>>, now: T, modifier: Modifier = Modifier, choose: (T) -> Unit) = FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
    all.forEachIndexed { i, (value, name) ->
        val on = value == now
        Box((if (i == 0) modifier else Modifier).press(CircleShape, gap = if (on) 4.dp else 0.dp) { choose(value) }.background(if (on) Ink else SurfaceHigh).padding(horizontal = 16.dp, vertical = 10.dp)) {
            Say(name, size = 14.sp, weight = FontWeight.Medium, color = if (on) Color.Black else Ink)
        }
    }
}
