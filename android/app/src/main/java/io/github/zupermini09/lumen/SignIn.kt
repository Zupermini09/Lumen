package io.github.zupermini09.lumen

import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Dns
import androidx.compose.material.icons.rounded.Person
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil3.compose.AsyncImage
import io.github.zupermini09.lumen.core.NearbyServer
import io.github.zupermini09.lumen.core.Person
import io.github.zupermini09.lumen.core.Server
import io.github.zupermini09.lumen.core.Trouble
import io.github.zupermini09.lumen.core.connect
import io.github.zupermini09.lumen.core.nearbyServers
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private enum class Step { Address, Faces, Password, Code }

private class Found(val server: Server, val name: String, val people: List<Person>, val codes: Boolean)

/** The way in: which server, who, and a password or a code. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SignIn(app: LumenApp) {
    val room = LocalRoom.current
    val scope = rememberCoroutineScope()
    var step by remember { mutableStateOf(Step.Address) }
    var found by remember { mutableStateOf<Found?>(null) }
    var address by remember { mutableStateOf(app.store.address) }
    var name by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var trouble by remember { mutableStateOf(app.notice) }
    var nearby by remember { mutableStateOf<List<NearbyServer>>(emptyList()) }
    var job by remember { mutableStateOf<Job?>(null) }
    val first = remember { FocusRequester() }

    fun run(work: suspend () -> Unit) {
        job?.cancel()
        trouble = ""
        busy = true
        job = scope.launch {
            try {
                work()
            } catch (e: Trouble) {
                trouble = e.words
            }
            busy = false
        }
    }

    fun find(where: String) = run {
        val it = withContext(Dispatchers.IO) {
            coroutineScope {
                val server = connect(where, app.device)
                val people = async { server.people() }
                Found(server, server.name(), people.await(), server.quickConnect())
            }
        }
        address = it.server.address()
        app.store.address = address
        found = it
        step = if (it.people.isEmpty()) Step.Password else Step.Faces
    }

    fun enter(who: String, secret: String) = run {
        val server = found?.server ?: return@run
        try {
            app.signedIn(withContext(Dispatchers.IO) { server.signIn(who, secret) })
        } catch (e: Trouble.WrongPassword) {
            // The server let us believe that this one has no password.
            step = Step.Password
            throw e
        }
    }

    fun back() {
        job?.cancel()
        busy = false
        trouble = ""
        password = ""
        step = when (step) {
            Step.Code -> Step.Password
            Step.Password -> if (found?.people.isNullOrEmpty()) Step.Address else Step.Faces
            else -> Step.Address
        }
        if (step == Step.Address) found = null
    }

    // The server is known: no need to ask for it again.
    LaunchedEffect(Unit) {
        val before = trouble
        if (address.isNotEmpty()) {
            find(address)
            job?.join()
            if (trouble.isEmpty()) trouble = before
        }
    }
    LaunchedEffect(step) {
        while (step == Step.Address) {
            nearby = withContext(Dispatchers.IO) { runCatching { nearbyServers() }.getOrDefault(emptyList()) }
            delay(8000)
        }
    }
    BackHandler(step != Step.Address) { back() }
    FocusOnTv(first, step)

    Box(Modifier.fillMaxSize().background(Color.Black)) {
        found?.let { Behind(app.store.picture.ifEmpty { "${it.server.address()}/Branding/Splashscreen" }, step != Step.Faces) }
        Page(low = step == Step.Faces && app.store.picture.isNotEmpty()) {
            when (step) {
                Step.Address -> {
                    Say("Connect to Jellyfin", size = 28.sp, weight = FontWeight.Bold)
                    Spacer(Modifier.height(18.dp))
                    val web = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go)
                    Entry(address, { address = it }, "Server address", Modifier.widthIn(max = 420.dp).focusRequester(first), options = web, onDone = { if (address.isNotBlank()) find(address) })
                    MainButton("Connect", modifier = Modifier.widthIn(max = 420.dp).fillMaxWidth(), enabled = address.isNotBlank(), busy = busy) { find(address) }
                    Problem(trouble)
                    if (nearby.isNotEmpty()) {
                        Spacer(Modifier.height(10.dp))
                        Say("On your network", size = 13.sp, color = Dim)
                        nearby.forEach { server -> GlassButton(server.name, icon = Icons.Rounded.Dns) { address = server.address; find(server.address) } }
                    }
                }
                Step.Faces -> {
                    val people = found?.people.orEmpty()
                    val size = if (room.tv) 124.dp else if (room.wide) 128.dp else 104.dp
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(28.dp, Alignment.CenterHorizontally), verticalArrangement = Arrangement.spacedBy(22.dp)) {
                        people.forEachIndexed { i, person ->
                            Column(Modifier.width(size + 8.dp), Arrangement.spacedBy(10.dp), Alignment.CenterHorizontally) {
                                Box(
                                    (if (i == 0) Modifier.focusRequester(first) else Modifier).press(CircleShape, 1.08f, enabled = !busy) {
                                        name = person.name
                                        if (person.hasPassword) step = Step.Password else enter(person.name, "")
                                    }.background(Glass).size(size).semantics { contentDescription = person.name },
                                    Alignment.Center,
                                ) {
                                    if (person.picture != null) AsyncImage(person.picture, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                                    else Say(person.name.take(1).uppercase(), size = 44.sp, weight = FontWeight.SemiBold)
                                }
                                Say(person.name, size = 16.sp, weight = FontWeight.Medium, align = TextAlign.Center)
                            }
                        }
                    }
                    Problem(trouble)
                    Spacer(Modifier.height(6.dp))
                    GlassButton("Someone else", icon = Icons.Rounded.Person) { name = ""; step = Step.Password }
                }
                Step.Password -> {
                    val known = found?.people?.firstOrNull { it.name == name }
                    if (known?.picture != null) AsyncImage(known.picture, null, Modifier.size(96.dp).clip(CircleShape).background(Surface), contentScale = ContentScale.Crop)
                    Say(known?.name ?: "Sign in to ${found?.name.orEmpty()}", size = 26.sp, weight = FontWeight.Bold, align = TextAlign.Center, lines = 2)
                    Spacer(Modifier.height(10.dp))
                    val wide = Modifier.widthIn(max = 420.dp)
                    if (known == null) Entry(name, { name = it }, "Name", wide.focusRequester(first), options = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Next))
                    val secret = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password, imeAction = ImeAction.Go)
                    Entry(password, { password = it }, "Password", if (known == null) wide else wide.focusRequester(first), true, secret, { if (name.isNotBlank()) enter(name, password) })
                    MainButton("Sign in", modifier = wide.fillMaxWidth(), enabled = name.isNotBlank(), busy = busy) { enter(name, password) }
                    Problem(trouble)
                    if (found?.codes == true) GlassButton("Use a code instead") { trouble = ""; step = Step.Code }
                }
                Step.Code -> found?.let { Code(app, it, first) { problem -> back(); trouble = problem } }
            }
        }
        if (step != Step.Address) RoundButton(Icons.AutoMirrored.Rounded.ArrowBack, "Back", Modifier.safeDrawingPadding().padding(room.side, if (room.tv) 28.dp else 12.dp)) { back() }
    }
}

@Composable
private fun Problem(text: String) {
    if (text.isNotEmpty()) Say(text, Modifier.widthIn(max = 440.dp), 14.sp, color = Red, lines = 6, align = TextAlign.Center)
}

/** Quick Connect: a code to type in where somebody is signed in already. */
@Composable
private fun Code(app: LumenApp, found: Found, first: FocusRequester, failed: (String) -> Unit) {
    var code by remember { mutableStateOf("") }
    var round by remember { mutableIntStateOf(0) }
    LaunchedEffect(round) {
        code = ""
        try {
            val quick = withContext(Dispatchers.IO) { found.server.quickCode() }
            code = quick.code
            while (true) {
                delay(3000)
                val account = try {
                    withContext(Dispatchers.IO) { found.server.quickSignIn(quick.secret) }
                } catch (e: Trouble.Offline) {
                    // A hiccup of the network: the code is still good.
                    null
                }
                if (account != null) return@LaunchedEffect app.signedIn(account)
            }
        } catch (e: Trouble) {
            failed(e.words)
        }
    }
    Say("Your code", size = 26.sp, weight = FontWeight.Bold)
    if (code.isEmpty()) Waiting(Modifier.height(72.dp)) else Say(code.chunked(3).joinToString(" "), Modifier.semantics { contentDescription = code }, 56.sp, FontWeight.Bold)
    Say("On a device where you are signed in to Jellyfin, open your profile, choose Quick Connect and type in this code.", Modifier.widthIn(max = 420.dp), 15.sp, color = Dim, lines = 4, align = TextAlign.Center)
    GlassButton("New code", Modifier.focusRequester(first)) { round++ }
}

/** Something from this server across the screen: sharp behind the faces, out of focus behind the forms. */
@Composable
private fun Behind(url: String, soft: Boolean) = Box(Modifier.fillMaxSize()) {
    // Older devices cannot blur; there it is only darker.
    AsyncImage(url, null, Modifier.fillMaxSize().then(if (soft) Modifier.blur(40.dp) else Modifier), contentScale = ContentScale.Crop)
    val dark = if (!soft) 0f else if (Build.VERSION.SDK_INT >= 31) 0.5f else 0.78f
    Box(Modifier.fillMaxSize().shade(dark, if (soft) dark + 0.1f else 0.85f))
}

@Composable
private fun Page(low: Boolean, content: @Composable ColumnScope.() -> Unit) = BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding().imePadding()) {
    Column(
        Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).heightIn(min = maxHeight).padding(horizontal = 24.dp, vertical = if (low) 48.dp else 24.dp),
        Arrangement.spacedBy(14.dp, if (low) Alignment.Bottom else Alignment.CenterVertically), Alignment.CenterHorizontally, content,
    )
}
