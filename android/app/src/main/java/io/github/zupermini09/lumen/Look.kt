package io.github.zupermini09.lumen

import android.app.UiModeManager
import android.content.Context
import android.content.res.Configuration
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.gestures.BringIntoViewSpec
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp

// The colours of the desktop app: black and white, the pictures bring the rest.
val Ink = Color(0xFFF5F5F6)
val Dim = Color(0xFFA8A8AD)
val Surface = Color(0xFF1C1C1E)
val SurfaceHigh = Color(0xFF2C2C2F)
val On = Color(0xFF30D158)
val Red = Color(0xFFFF786C)

/** Frosted glass over a picture. */
val Glass = Color(0xB3242427)

/** How much room there is, and whether somebody holds a remote instead of touching the screen. */
data class Room(val tv: Boolean, val width: Dp, val height: Dp) {
    val wide get() = tv || width >= 700.dp
    val side get() = if (tv) 56.dp else if (wide) 32.dp else 20.dp
    val top get() = if (tv) 28.dp else 0.dp
    val poster get() = if (tv) 132.dp else if (wide) 144.dp else 118.dp
    val still get() = if (tv) 210.dp else if (wide) 250.dp else 208.dp
}

val LocalRoom = staticCompositionLocalOf { Room(false, 400.dp, 800.dp) }
val LocalType = staticCompositionLocalOf<Type> { error("inside Look only") }

class Type(val text: FontFamily, val display: FontFamily)

fun isTv(context: Context) =
    (context.getSystemService(Context.UI_MODE_SERVICE) as UiModeManager).currentModeType == Configuration.UI_MODE_TYPE_TELEVISION

@Composable
fun Look(content: @Composable () -> Unit) {
    val context = LocalContext.current
    val type = remember {
        val assets = context.assets
        Type(
            FontFamily(
                Font("Inter-Regular.otf", assets, FontWeight.Normal), Font("Inter-Medium.otf", assets, FontWeight.Medium),
                Font("Inter-SemiBold.otf", assets, FontWeight.SemiBold),
            ),
            FontFamily(Font("InterDisplay-SemiBold.ttf", assets, FontWeight.SemiBold), Font("InterDisplay-Bold.ttf", assets, FontWeight.Bold)),
        )
    }
    val tv = remember { isTv(context) }
    MaterialTheme(darkColorScheme(primary = Ink, onPrimary = Color.Black, background = Color.Black, surface = Color.Black, onSurface = Ink, onBackground = Ink)) {
        Surface(Modifier.fillMaxSize(), color = Color.Black) {
            BoxWithConstraints {
                CompositionLocalProvider(LocalRoom provides Room(tv, maxWidth, maxHeight), LocalType provides type, LocalContentColor provides Ink, content = content)
            }
        }
    }
}

/**
 * Moves the page only when what the remote is on would not be fully visible, together with its heading and the text
 * below it. By itself Android TV pulls everything to the same height, and the top of the page out of sight.
 */
@OptIn(ExperimentalFoundationApi::class)
private class Calm(private val above: Float, private val below: Float) : BringIntoViewSpec {
    override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float) = when {
        offset >= above && offset + size + below <= containerSize -> 0f
        offset < above -> offset - above
        else -> minOf(offset + size + below - containerSize, offset - above)
    }
}

/** For pages with shelves on a TV. The shelves themselves move as usual on Android TV. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun CalmPage(content: @Composable () -> Unit) {
    val density = LocalDensity.current
    val calm = remember { with(density) { Calm(72.dp.toPx(), 52.dp.toPx()) } }
    val usual = LocalBringIntoViewSpec.current
    if (LocalRoom.current.tv) CompositionLocalProvider(LocalBringIntoViewSpec provides calm, LocalAcross provides usual, content = content) else content()
}

/** How a row moves sideways when the page around it is calm. */
@OptIn(ExperimentalFoundationApi::class)
val LocalAcross = staticCompositionLocalOf<BringIntoViewSpec?> { null }

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun Across(content: @Composable () -> Unit) {
    val spec = LocalAcross.current
    if (spec != null) CompositionLocalProvider(LocalBringIntoViewSpec provides spec, content = content) else content()
}

/** All text goes through here, so that it all looks like one family. */
@Composable
fun Say(
    text: String, modifier: Modifier = Modifier, size: TextUnit = 15.sp, weight: FontWeight = FontWeight.Normal,
    color: Color = Ink, lines: Int = 1, align: TextAlign = TextAlign.Start,
) {
    val large = size.value >= 20
    Text(
        text, modifier, color = color, maxLines = lines, overflow = TextOverflow.Ellipsis, textAlign = align,
        style = TextStyle(
            fontFamily = if (large) LocalType.current.display else LocalType.current.text, fontWeight = weight, fontSize = size,
            lineHeight = size * if (large) 1.15f else 1.4f, letterSpacing = if (large) (-0.01).em else 0.em,
        ),
    )
}
