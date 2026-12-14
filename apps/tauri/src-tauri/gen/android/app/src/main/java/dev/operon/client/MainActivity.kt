package dev.operon.client

import android.os.Bundle
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.annotation.Keep

class MainActivity : TauriActivity() {
  private var webViewRef: WebView? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)

    // Route Android system back button / gesture through the shared WebView navigation stack
    // so open dialogs, menus, Settings pages, and the sidebar drawer step back before exiting.
    onBackPressedDispatcher.addCallback(
      this,
      object : OnBackPressedCallback(true) {
        override fun handleOnBackPressed() {
          val webView = webViewRef
          if (webView == null) {
            isEnabled = false
            onBackPressedDispatcher.onBackPressed()
            isEnabled = true
            return
          }
          webView.evaluateJavascript(
            "(function(){try{return Boolean(window.__operonHandleMobileBack&&window.__operonHandleMobileBack());}catch(_e){return false;}})()",
          ) { rawResult ->
            if (rawResult != "true") {
              isEnabled = false
              onBackPressedDispatcher.onBackPressed()
              isEnabled = true
            }
          }
        }
      },
    )
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    webViewRef = webView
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
