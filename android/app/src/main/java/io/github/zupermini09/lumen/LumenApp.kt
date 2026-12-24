package io.github.zupermini09.lumen

import android.app.Application
import android.content.Context
import android.os.Build
import androidx.annotation.Keep
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import coil3.ImageLoader
import coil3.PlatformContext
import coil3.SingletonImageLoader
import coil3.disk.DiskCache
import coil3.request.crossfade
import io.github.zupermini09.lumen.core.Account
import io.github.zupermini09.lumen.core.Device
import io.github.zupermini09.lumen.core.Catalog
import io.github.zupermini09.lumen.core.Listener
import io.github.zupermini09.lumen.core.Progress
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import okio.Path.Companion.toOkioPath

/** The Rust side. */
@Keep
object Native {
    init {
        System.loadLibrary("lumen_mobile")
    }

    @JvmStatic
    external fun start(context: Context)
}

/** One signed-in user. */
class Session(val account: Account, val catalog: Catalog, val progress: Progress)

class LumenApp : Application(), SingletonImageLoader.Factory {
    lateinit var store: Store
        private set

    /** For what has to be finished even if its page is gone. */
    val background = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    var session by mutableStateOf<Session?>(null)
        private set

    /** Why the sign-in page is back. */
    var notice by mutableStateOf("")

    /** Goes up when something was watched or marked, so that pages know they are out of date. */
    var changes by mutableIntStateOf(0)
        private set

    val abilities by lazy { abilities(this) }

    val device by lazy { Device(store.deviceId, if (Build.MODEL.startsWith(Build.MANUFACTURER, true)) Build.MODEL else "${Build.MANUFACTURER} ${Build.MODEL}") }

    override fun onCreate() {
        super.onCreate()
        Native.start(this)
        store = Store(this)
        store.account?.let(::open)
    }

    private fun open(account: Account) {
        val library = Catalog(account, device)
        val saved = object : Listener {
            override fun saved() = changed()
        }
        session = Session(account, library, Progress(library, saved))
    }

    fun signedIn(account: Account) {
        store.account = account
        notice = ""
        open(account)
    }

    fun changed() {
        background.launch(Dispatchers.Main) { changes++ }
    }

    /** The server no longer knows us. */
    fun signedOut(reason: String) {
        store.account = null
        session = null
        notice = reason
    }

    fun signOut() {
        val library = session?.catalog
        signedOut("")
        background.launch { runCatching { library?.signOut() } }
    }

    override fun newImageLoader(context: PlatformContext) = ImageLoader.Builder(context)
        .crossfade(200)
        .diskCache { DiskCache.Builder().directory(cacheDir.resolve("pictures").toOkioPath()).maxSizeBytes(300L shl 20).build() }
        .build()
}
