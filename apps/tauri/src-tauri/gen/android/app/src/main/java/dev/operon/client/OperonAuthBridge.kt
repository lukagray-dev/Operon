package dev.operon.client

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.annotation.Keep
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Native Android bridge supporting Google OAuth 2.0 PKCE browser launch and
 * hardware-backed Android Keystore encryption for OAuth refresh tokens.
 *
 * All public methods are `@JvmStatic` + `@Keep` so Rust JNI (`mobile_auth.rs`)
 * can load this singleton via `Application.getClassLoader()` from any Tokio worker
 * thread without depending on `ndk_context` holding an `Activity` instance.
 */
object OperonAuthBridge {
    private const val ANDROID_KEYSTORE = "AndroidKeyStore"
    private const val KEY_ALIAS = "dev.operon.oauth.refresh_key"
    private const val TRANSFORMATION = "AES/GCM/NoPadding"
    private const val GCM_IV_BYTES = 12
    private const val GCM_TAG_BITS = 128

    /** Opens a validated `https://` URL in the Android system browser / Custom Tab handler. */
    @JvmStatic
    @Keep
    fun openExternalUrl(context: Context, rawUrl: String) {
        val clean = rawUrl.trim()
        require(clean.startsWith("https://") && clean.length > "https://".length) {
            "only https:// URLs are permitted"
        }
        val baseIntent = Intent(Intent.ACTION_VIEW, Uri.parse(clean)).apply {
            addCategory(Intent.CATEGORY_BROWSABLE)
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        val appCtx = context.applicationContext ?: context
        try {
            appCtx.startActivity(baseIntent)
        } catch (_: Exception) {
            val chooser = Intent.createChooser(baseIntent, "Open with browser").apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            appCtx.startActivity(chooser)
        }
    }

    /** Encrypts `plaintext` using the hardware-backed AES-256-GCM key and returns Base64(iv || ct). */
    @JvmStatic
    @Keep
    fun keystoreEncrypt(plaintext: String): String {
        val secretKey = getOrCreateSecretKey()
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, secretKey)
        val iv = cipher.iv
        require(iv.size == GCM_IV_BYTES) { "unexpected GCM IV length: ${iv.size}" }
        val ciphertext = cipher.doFinal(plaintext.toByteArray(Charsets.UTF_8))
        val combined = ByteArray(iv.size + ciphertext.size)
        System.arraycopy(iv, 0, combined, 0, iv.size)
        System.arraycopy(ciphertext, 0, combined, iv.size, ciphertext.size)
        return Base64.encodeToString(combined, Base64.NO_WRAP)
    }

    /** Decrypts Base64(iv || ct) produced by [keystoreEncrypt] back into the UTF-8 secret. */
    @JvmStatic
    @Keep
    fun keystoreDecrypt(encoded: String): String {
        val combined = Base64.decode(encoded.trim(), Base64.NO_WRAP)
        require(combined.size > GCM_IV_BYTES) { "corrupted keystore payload" }
        val iv = combined.copyOfRange(0, GCM_IV_BYTES)
        val ciphertext = combined.copyOfRange(GCM_IV_BYTES, combined.size)
        val secretKey = getOrCreateSecretKey()
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.DECRYPT_MODE, secretKey, GCMParameterSpec(GCM_TAG_BITS, iv))
        val plain = cipher.doFinal(ciphertext)
        return String(plain, Charsets.UTF_8)
    }

    @Synchronized
    private fun getOrCreateSecretKey(): SecretKey {
        val keyStore = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        val existing = keyStore.getKey(KEY_ALIAS, null) as? SecretKey
        if (existing != null) {
            return existing
        }
        val keyGen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, ANDROID_KEYSTORE)
        val spec = KeyGenParameterSpec.Builder(
            KEY_ALIAS,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
        )
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        keyGen.init(spec)
        return keyGen.generateKey()
    }
}
