package io.github.zupermini09.lumen

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import io.github.zupermini09.lumen.core.Account
import java.security.KeyStore
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import org.json.JSONObject

enum class Skip { Ask, Always, Never }

/** Settings and the signed-in user. */
class Store(context: Context) {
    private val saved = context.getSharedPreferences("lumen", Context.MODE_PRIVATE)

    /** Different on every device: a server signs out the old one when the same id signs in again. */
    val deviceId: String = saved.getString("device", null) ?: UUID.randomUUID().toString().also { id -> saved.edit { putString("device", id) } }

    var autoplay by Kept(saved.getBoolean("autoplay", true)) { putBoolean("autoplay", it) }
    var skip by Kept(Skip.entries.firstOrNull { it.name == saved.getString("skip", null) } ?: Skip.Ask) { putString("skip", it.name) }

    /** 1 is the normal size. */
    var subtitleSize by Kept(saved.getFloat("subtitleSize", 1f)) { putFloat("subtitleSize", it) }

    /** Bits per second; 0 for the original file. */
    var quality by Kept(saved.getLong("quality", 0)) { putLong("quality", it) }

    /** For the next sign-in. */
    var address by Kept(saved.getString("address", null) ?: "") { putString("address", it) }

    /** The picture behind the sign-in page: something from this server. */
    var picture by Kept(saved.getString("picture", null) ?: "") { putString("picture", it) }

    var account: Account?
        get() = saved.getString("account", null)?.let { text ->
            runCatching {
                val all = JSONObject(unlock(text))
                Account(
                    address = all.getString("address"), serverName = all.getString("server"), userId = all.getString("id"),
                    userName = all.getString("name"), avatar = all.optString("avatar").ifEmpty { null }, token = all.getString("token"),
                )
            }.onFailure { Log.w("lumen", "the saved sign-in cannot be read: ${it.javaClass.simpleName}") }.getOrNull()
        }
        set(value) {
            if (value == null) return saved.edit { remove("account") }
            val all = JSONObject().put("address", value.address).put("server", value.serverName).put("id", value.userId)
                .put("name", value.userName).put("avatar", value.avatar ?: "").put("token", value.token)
            // Some devices have a broken key store. Then the sign-in lasts until the app is closed.
            runCatching { lock(all.toString()) }.onSuccess { text -> saved.edit { putString("account", text) } }
                .onFailure { Log.w("lumen", "the sign-in cannot be saved: ${it.javaClass.simpleName}") }
            address = value.address
        }

    private fun key(): SecretKey {
        val keys = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (keys.getKey("lumen", null) as? SecretKey)?.let { return it }
        val how = KeyGenParameterSpec.Builder("lumen", KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply { init(how) }.generateKey()
    }

    private fun lock(text: String): String {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key()) }
        return Base64.encodeToString(cipher.iv + cipher.doFinal(text.toByteArray()), Base64.NO_WRAP)
    }

    private fun unlock(text: String): String {
        val bytes = Base64.decode(text, Base64.NO_WRAP)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, bytes, 0, 12)) }
        return String(cipher.doFinal(bytes, 12, bytes.size - 12))
    }

    /** A setting that pages follow and that is still there tomorrow. */
    private inner class Kept<T>(first: T, private val save: android.content.SharedPreferences.Editor.(T) -> Unit) {
        private var now by mutableStateOf(first)
        operator fun getValue(of: Any?, property: Any?): T = now
        operator fun setValue(of: Any?, property: Any?, value: T) {
            now = value
            saved.edit { save(value) }
        }
    }
}
