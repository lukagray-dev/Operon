//! Android JNI adapters for `operon_rs::sync::oauth` (`TokenStore` + `OAuthBrowserLauncher`).
//!
//! Invokes `@JvmStatic @Keep` methods on `dev.operon.client.OperonAuthBridge` using the
//! `ClassLoader` attached to `ndk_context::android_context().context()`.
//!
//! Why we resolve the class via `context.getClassLoader().loadClass(...)` instead of calling
//! methods directly on `ctx.context()` or calling `env.find_class(...)`:
//! 1. Tauri/wry initializes `ndk_context` with the Android `Application` instance rather than
//!    `MainActivity`, so calling Activity methods on `ctx.context()` throws `NoSuchMethodError`.
//! 2. Background Tokio threads attached via `AttachCurrentThread` only see the bootstrap
//!    system ClassLoader in `env.find_class(...)`, which cannot find app Kotlin classes.
//! 3. `Application.getClassLoader()` returns the app's `PathClassLoader` on every thread.

#![cfg(target_os = "android")]

use std::fs;
use std::path::PathBuf;

use jni::JavaVM;
use jni::objects::{JClass, JObject, JString, JValue};
use operon_rs::config::atomic::atomic_write_str;
use operon_rs::error::{OperonError, Result as EngineResult};
use operon_rs::sync::oauth::{OAuthBrowserLauncher, TokenStore};

const AUTH_BRIDGE_CLASS_NAME: &str = "dev.operon.client.OperonAuthBridge";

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
        let encoded = fs::read_to_string(&self.token_file)
            .map_err(|e| OperonError::io(&self.token_file, e))?;
        let trimmed = encoded.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let plain = call_bridge_string_fn("keystoreDecrypt", trimmed).map_err(|e| {
            OperonError::AuthRequired(format!("Android Keystore decrypt failed: {e}"))
        })?;
        Ok((!plain.trim().is_empty()).then_some(plain))
    }

    fn save_refresh_token(&self, refresh_token: &str) -> EngineResult<()> {
        let encrypted = call_bridge_string_fn("keystoreEncrypt", refresh_token).map_err(|e| {
            OperonError::AuthRequired(format!("Android Keystore encrypt failed: {e}"))
        })?;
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

/// Attaches the current thread to the Android `JavaVM`, borrows the Android `Context`,
/// and loads `dev.operon.client.OperonAuthBridge` through the app's `ClassLoader`.
fn with_auth_bridge<T>(
    op_name: &str,
    f: impl FnOnce(&mut jni::JNIEnv<'_>, &JObject<'_>, &JClass<'_>) -> Result<T, String>,
) -> Result<T, String> {
    let ctx = ndk_context::android_context();
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }
        .map_err(|e| format!("failed to access Android JavaVM: {e}"))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|e| format!("failed to attach JNI thread: {e}"))?;
    let app_context = unsafe { JObject::from_raw(ctx.context().cast()) };
    if app_context.is_null() {
        return Err("Android Context from ndk_context is null".to_string());
    }

    let loader_val = match env.call_method(
        &app_context,
        "getClassLoader",
        "()Ljava/lang/ClassLoader;",
        &[],
    ) {
        Ok(val) => val,
        Err(err) => {
            let detail =
                describe_and_clear_java_exception(&mut env).unwrap_or_else(|| err.to_string());
            return Err(format!(
                "{op_name} failed to resolve Android ClassLoader: {detail}"
            ));
        }
    };
    let class_loader = loader_val
        .l()
        .map_err(|e| format!("{op_name} invalid ClassLoader return value: {e}"))?;
    if class_loader.is_null() {
        return Err(format!("{op_name} received null ClassLoader"));
    }

    let j_class_name = env
        .new_string(AUTH_BRIDGE_CLASS_NAME)
        .map_err(|e| format!("failed to allocate JNI class name: {e}"))?;
    let cls_val = match env.call_method(
        &class_loader,
        "loadClass",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        &[JValue::Object(&j_class_name)],
    ) {
        Ok(val) => val,
        Err(err) => {
            let detail =
                describe_and_clear_java_exception(&mut env).unwrap_or_else(|| err.to_string());
            return Err(format!(
                "{op_name} failed to load {AUTH_BRIDGE_CLASS_NAME}: {detail}"
            ));
        }
    };
    let cls_obj = cls_val
        .l()
        .map_err(|e| format!("{op_name} invalid Class return value: {e}"))?;
    let bridge_class = JClass::from(cls_obj);

    f(&mut env, &app_context, &bridge_class)
}

/// Launches `OperonAuthBridge.openExternalUrl(context, url)` via JNI.
pub fn open_android_external_url(url: &str) -> Result<(), String> {
    with_auth_bridge("openExternalUrl", |env, app_context, bridge_class| {
        let j_url = env
            .new_string(url)
            .map_err(|e| format!("failed to allocate JNI string: {e}"))?;
        let res = env.call_static_method(
            bridge_class,
            "openExternalUrl",
            "(Landroid/content/Context;Ljava/lang/String;)V",
            &[JValue::Object(app_context), JValue::Object(&j_url)],
        );
        if let Err(err) = res {
            let detail = describe_and_clear_java_exception(env).unwrap_or_else(|| err.to_string());
            return Err(format!("openExternalUrl JNI call failed: {detail}"));
        }
        Ok(())
    })
}

fn call_bridge_string_fn(method_name: &str, input: &str) -> Result<String, String> {
    with_auth_bridge(method_name, |env, _app_context, bridge_class| {
        let j_in = env
            .new_string(input)
            .map_err(|e| format!("failed to allocate JNI input string: {e}"))?;
        let out_val = match env.call_static_method(
            bridge_class,
            method_name,
            "(Ljava/lang/String;)Ljava/lang/String;",
            &[JValue::Object(&j_in)],
        ) {
            Ok(val) => val,
            Err(err) => {
                let detail =
                    describe_and_clear_java_exception(env).unwrap_or_else(|| err.to_string());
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
    })
}
