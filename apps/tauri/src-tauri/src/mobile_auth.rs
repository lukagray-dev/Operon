//! Android JNI adapters for `operon_rs::sync::oauth` (`TokenStore` + `OAuthBrowserLauncher`).
//!
//! Invokes `@Keep` methods on `dev.operon.client.MainActivity` (which delegate to
//! `OperonAuthBridge`) using `ndk_context::android_context()` so background Tokio
//! threads never hit system-classloader `FindClass` errors.

#![cfg(target_os = "android")]

use std::fs;
use std::path::PathBuf;

use jni::JavaVM;
use jni::objects::{JObject, JString, JValue};
use operon_rs::config::atomic::atomic_write_str;
use operon_rs::error::{OperonError, Result as EngineResult};
use operon_rs::sync::oauth::{OAuthBrowserLauncher, TokenStore};

/// Android Keystore-encrypted file store for the Google OAuth refresh token.
#[derive(Debug, Clone)]
pub struct AndroidKeystoreTokenStore {
    token_file: PathBuf,
}

impl AndroidKeystoreTokenStore {
    /// Creates an [`AndroidKeystoreTokenStore`] persisting ciphertext at `token_file`.
    #[must_use]
    pub fn new(token_file: PathBuf) -> Self {
        Self { token_file }
    }
}

impl TokenStore for AndroidKeystoreTokenStore {
    fn load_refresh_token(&self) -> EngineResult<Option<String>> {
        if !self.token_file.is_file() {
            return Ok(None);
        }
        let encoded =
            fs::read_to_string(&self.token_file).map_err(|e| OperonError::io(&self.token_file, e))?;
        let trimmed = encoded.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let plain = call_activity_string_fn("keystoreDecrypt", trimmed)
            .map_err(|e| OperonError::AuthRequired(format!("Android Keystore decrypt failed: {e}")))?;
        Ok((!plain.trim().is_empty()).then_some(plain))
    }

    fn save_refresh_token(&self, refresh_token: &str) -> EngineResult<()> {
        let encrypted = call_activity_string_fn("keystoreEncrypt", refresh_token)
            .map_err(|e| OperonError::AuthRequired(format!("Android Keystore encrypt failed: {e}")))?;
        atomic_write_str(&self.token_file, &encrypted)
    }

    fn delete_refresh_token(&self) -> EngineResult<()> {
        if self.token_file.exists() {
            fs::remove_file(&self.token_file).map_err(|e| OperonError::io(&self.token_file, e))?;
        }
        Ok(())
    }
}

/// Android `Intent.ACTION_VIEW` browser launcher for Google OAuth consent & external links.
#[derive(Debug, Clone, Default)]
pub struct AndroidBrowserLauncher;

impl OAuthBrowserLauncher for AndroidBrowserLauncher {
    fn open_url(&self, url: &str) -> EngineResult<()> {
        open_android_external_url(url).map_err(OperonError::Session)
    }
}

/// Extracts the pending Java exception `toString()` message and clears it.
fn describe_and_clear_java_exception(env: &mut jni::JNIEnv<'_>) -> Option<String> {
    let Ok(has_exc) = env.exception_check() else {
        return None;
    };
    if !has_exc {
        return None;
    }
    let exc = env.exception_occurred().ok();
    let _ = env.exception_clear();
    let exc_obj = exc?;
    if exc_obj.is_null() {
        return None;
    }
    let msg_val = env
        .call_method(&exc_obj, "toString", "()Ljava/lang/String;", &[])
        .ok()?;
    let msg_obj = msg_val.l().ok()?;
    let j_str = JString::from(msg_obj);
    env.get_string(&j_str).ok().map(Into::into)
}

/// Launches `MainActivity.openExternalUrl(url)` via JNI.
pub fn open_android_external_url(url: &str) -> Result<(), String> {
    let ctx = ndk_context::android_context();
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }
        .map_err(|e| format!("failed to access Android JavaVM: {e}"))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|e| format!("failed to attach JNI thread: {e}"))?;
    let activity = unsafe { JObject::from_raw(ctx.context().cast()) };
    if activity.is_null() {
        return Err("Android Activity context is null".to_string());
    }

    let j_url = env
        .new_string(url)
        .map_err(|e| format!("failed to allocate JNI string: {e}"))?;
    let res = env.call_method(
        &activity,
        "openExternalUrl",
        "(Ljava/lang/String;)V",
        &[JValue::Object(&j_url)],
    );
    if let Err(err) = res {
        let detail = describe_and_clear_java_exception(&mut env)
            .unwrap_or_else(|| err.to_string());
        return Err(format!("openExternalUrl JNI call failed: {detail}"));
    }
    Ok(())
}

fn call_activity_string_fn(method_name: &str, input: &str) -> Result<String, String> {
    let ctx = ndk_context::android_context();
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }
        .map_err(|e| format!("failed to access Android JavaVM: {e}"))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|e| format!("failed to attach JNI thread: {e}"))?;
    let activity = unsafe { JObject::from_raw(ctx.context().cast()) };
    if activity.is_null() {
        return Err("Android Activity context is null".to_string());
    }

    let j_in = env
        .new_string(input)
        .map_err(|e| format!("failed to allocate JNI input string: {e}"))?;
    let out_val = match env.call_method(
        &activity,
        method_name,
        "(Ljava/lang/String;)Ljava/lang/String;",
        &[JValue::Object(&j_in)],
    ) {
        Ok(val) => val,
        Err(err) => {
            let detail = describe_and_clear_java_exception(&mut env)
                .unwrap_or_else(|| err.to_string());
            return Err(format!("{method_name} JNI call failed: {detail}"));
        }
    };

    let obj = out_val
        .l()
        .map_err(|e| format!("{method_name} returned non-object: {e}"))?;
    let j_str = JString::from(obj);
    let rust_str = env
        .get_string(&j_str)
        .map_err(|e| format!("failed to read JNI return string: {e}"))?;
    Ok(rust_str.into())
}
