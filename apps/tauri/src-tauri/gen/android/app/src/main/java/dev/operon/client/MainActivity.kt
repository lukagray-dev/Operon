package dev.operon.client

import android.os.Bundle
import androidx.activity.enableEdgeToEdge
import androidx.annotation.Keep

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
  }

  /** Invoked via JNI from Rust `mobile_auth` to launch Android's system browser for OAuth/links. */
  @Keep
  fun openExternalUrl(url: String) {
    OperonAuthBridge.openExternalUrl(this, url)
  }

  /** Invoked via JNI from Rust `mobile_auth` to encrypt OAuth refresh tokens with Android Keystore. */
  @Keep
  fun keystoreEncrypt(plaintext: String): String {
    return OperonAuthBridge.keystoreEncrypt(plaintext)
  }

  /** Invoked via JNI from Rust `mobile_auth` to decrypt OAuth refresh tokens with Android Keystore. */
  @Keep
  fun keystoreDecrypt(encoded: String): String {
    return OperonAuthBridge.keystoreDecrypt(encoded)
  }
}
