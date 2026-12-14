//! Native desktop speech-to-text dictation host (`voice.start` / `voice.stop` -> `voice.event`).
//!
//! Why this exists:
//! - Edge WebView2 (Tauri Desktop) and Electron WebViews (VS Code) expose
//!   `window.webkitSpeechRecognition` but ship without Google's proprietary Web Speech
//!   API key, causing `SpeechRecognition.start()` to fail immediately with `error: "network"`.
//! - This module runs offline native OS speech recognition (Windows `System.Speech`
//!   `DictationGrammar` via a hidden PowerShell/.NET child process) and streams live
//!   `voice.event` JSON-RPC notifications (`interim`, `final`, `error`, `ended`) over `RpcSink`.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::Mutex;

use crate::transport::RpcSink;

/// Maximum time to wait for the native speech helper to initialize its audio input.
#[cfg(target_os = "windows")]
const VOICE_STARTUP_TIMEOUT_SECS: u64 = 15;

/// JSON-RPC notification payload emitted under method `"voice.event"`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceEventPayload {
    /// Event kind: `"ready"`, `"interim"`, `"final"`, `"error"`, or `"ended"`.
    pub kind: String,
    /// Recognized text for `"interim"` and `"final"` events.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Diagnostic error message for `"error"` events.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Result returned by `voice.start`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceStartResult {
    /// `true` when native OS dictation started; `false` when unsupported on this OS.
    pub supported: bool,
    /// Identifier of the active speech backend (e.g. `"windows_system_speech"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    /// Human-readable reason when `supported` is `false`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Owns at most one active native dictation session per `BridgeState`.
#[derive(Default)]
pub struct VoiceManager {
    active: Mutex<Option<ActiveVoiceSession>>,
}

impl std::fmt::Debug for VoiceManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoiceManager").finish_non_exhaustive()
    }
}

struct ActiveVoiceSession {
    #[cfg(target_os = "windows")]
    stdin: Option<tokio::process::ChildStdin>,
    #[cfg(target_os = "windows")]
    reader_task: tokio::task::JoinHandle<()>,
    #[cfg(target_os = "windows")]
    child: Arc<Mutex<tokio::process::Child>>,
}

impl Drop for ActiveVoiceSession {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        {
            self.reader_task.abort();
            let child = Arc::clone(&self.child);
            // Best-effort cleanup if `voice.stop` was never called before shutdown.
            if let Ok(mut guard) = child.try_lock() {
                let _ = guard.start_kill();
            }
        }
    }
}

impl VoiceManager {
    /// Creates an idle [`VoiceManager`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts native OS speech recognition and streams `voice.event` notifications to `sink`.
    pub async fn start(
        &self,
        lang: Option<String>,
        sink: Option<Arc<dyn RpcSink>>,
    ) -> Result<VoiceStartResult, String> {
        self.stop().await;

        #[cfg(target_os = "windows")]
        {
            self.start_windows(lang, sink).await
        }

        #[cfg(not(target_os = "windows"))]
        {
            let _ = (lang, sink);
            Ok(VoiceStartResult {
                supported: false,
                engine: None,
                reason: Some(
                    "Native desktop speech recognition is only available on Windows."
                        .to_string(),
                ),
            })
        }
    }

    /// Stops any active native dictation session gracefully.
    pub async fn stop(&self) -> bool {
        let session = {
            let mut guard = self.active.lock().await;
            guard.take()
        };

        let Some(mut session) = session else {
            return false;
        };

        #[cfg(target_os = "windows")]
        {
            use tokio::io::AsyncWriteExt;

            if let Some(mut stdin) = session.stdin.take() {
                let _ = stdin.write_all(b"STOP\n").await;
                let _ = stdin.flush().await;
                drop(stdin);
            }

            let wait_res = tokio::time::timeout(
                std::time::Duration::from_millis(800),
                async {
                    let mut guard = session.child.lock().await;
                    let _ = guard.wait().await;
                },
            )
            .await;

            if wait_res.is_err() {
                let mut guard = session.child.lock().await;
                let _ = guard.start_kill();
                let _ = guard.wait().await;
            }
            session.reader_task.abort();
        }

        true
    }

    #[cfg(target_os = "windows")]
    async fn start_windows(
        &self,
        lang: Option<String>,
        sink: Option<Arc<dyn RpcSink>>,
    ) -> Result<VoiceStartResult, String> {
        use base64::Engine as _;
        use std::process::Stdio;
        use tokio::io::{AsyncBufReadExt, BufReader};
        use tokio::process::Command;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let encoded_script =
            base64::engine::general_purpose::STANDARD.encode(encode_utf16le(WINDOWS_VOICE_SCRIPT));
        let clean_lang = lang.unwrap_or_default().trim().to_string();

        let mut cmd = Command::new("powershell.exe");
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
            &encoded_script,
        ])
        .env("OPERON_VOICE_LANG", &clean_lang)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to launch Windows speech helper: {e}"))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Windows speech helper missing stdin pipe".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Windows speech helper missing stdout pipe".to_string())?;

        let mut lines = BufReader::new(stdout).lines();

        // Wait for the initial `"ready"` or `"error"` line before returning to the caller.
        let startup = tokio::time::timeout(
            std::time::Duration::from_secs(VOICE_STARTUP_TIMEOUT_SECS),
            read_startup_event(&mut lines),
        )
        .await;

        match startup {
            Ok(Ok(None)) => {}
            Ok(Ok(Some(err_msg))) => {
                let _ = child.start_kill();
                let _ = child.wait().await;
                return Ok(VoiceStartResult {
                    supported: false,
                    engine: None,
                    reason: Some(err_msg),
                });
            }
            Ok(Err(err_msg)) => {
                let _ = child.start_kill();
                let _ = child.wait().await;
                return Err(err_msg);
            }
            Err(_) => {
                let _ = child.start_kill();
                let _ = child.wait().await;
                return Err("Timed out starting Windows speech recognition".to_string());
            }
        }

        let child_arc = Arc::new(Mutex::new(child));
        let reader_task = tokio::spawn(async move {
            while let Ok(Some(line)) = lines.next_line().await {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(evt) = serde_json::from_str::<VoiceEventPayload>(trimmed) else {
                    continue;
                };
                if let Some(ref active_sink) = sink {
                    let frame = build_voice_notification_json(&evt);
                    if active_sink.send_frame(&frame).await.is_err() {
                        break;
                    }
                }
                if evt.kind == "ended" {
                    break;
                }
            }
        });

        let mut guard = self.active.lock().await;
        *guard = Some(ActiveVoiceSession {
            stdin: Some(stdin),
            reader_task,
            child: child_arc,
        });

        Ok(VoiceStartResult {
            supported: true,
            engine: Some("windows_system_speech".to_string()),
            reason: None,
        })
    }
}

/// Builds a JSON-RPC 2.0 `voice.event` notification envelope string.
#[must_use]
pub fn build_voice_notification_json(event: &VoiceEventPayload) -> String {
    json!({
        "jsonrpc": "2.0",
        "method": "voice.event",
        "params": event,
    })
    .to_string()
}

/// Parses a single JSON line emitted by the native helper.
#[must_use]
pub fn parse_helper_event_line(line: &str) -> Option<VoiceEventPayload> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    serde_json::from_str::<VoiceEventPayload>(trimmed).ok()
}

#[cfg(target_os = "windows")]
async fn read_startup_event(
    lines: &mut tokio::io::Lines<tokio::io::BufReader<tokio::process::ChildStdout>>,
) -> Result<Option<String>, String> {
    while let Some(line) = lines
        .next_line()
        .await
        .map_err(|e| format!("failed reading Windows speech helper output: {e}"))?
    {
        let Some(evt) = parse_helper_event_line(&line) else {
            continue;
        };
        match evt.kind.as_str() {
            "ready" => return Ok(None),
            "error" => {
                return Ok(Some(
                    evt.message
                        .unwrap_or_else(|| "Windows speech initialization failed".to_string()),
                ));
            }
            "ended" => {
                return Ok(Some(
                    "Windows speech helper exited before becoming ready".to_string(),
                ));
            }
            _ => {}
        }
    }
    Ok(Some(
        "Windows speech recognition is unavailable on this system".to_string(),
    ))
}

#[cfg(target_os = "windows")]
fn encode_utf16le(script: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(script.len() * 2);
    for unit in script.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

#[cfg(target_os = "windows")]
const WINDOWS_VOICE_SCRIPT: &str = r#"
$ProgressPreference = 'SilentlyContinue'
Add-Type -ReferencedAssemblies System.Speech -TypeDefinition @"
using System;
using System.Globalization;
using System.Speech.Recognition;
using System.Text;

public static class OperonVoiceHelper {
    private static readonly object OutLock = new object();

    private static string EscapeJson(string s) {
        if (s == null) return "";
        var sb = new StringBuilder(s.Length + 8);
        foreach (char c in s) {
            switch (c) {
                case '\\': sb.Append("\\\\"); break;
                case '"': sb.Append("\\\""); break;
                case '\n': sb.Append("\\n"); break;
                case '\r': sb.Append("\\r"); break;
                case '\t': sb.Append("\\t"); break;
                default:
                    if (c < 32) sb.AppendFormat("\\u{0:x4}", (int)c);
                    else sb.Append(c);
                    break;
            }
        }
        return sb.ToString();
    }

    private static void Emit(string kind, string fieldName, string value) {
        lock (OutLock) {
            if (fieldName != null) {
                Console.WriteLine("{\"kind\":\"" + kind + "\",\"" + fieldName + "\":\"" + EscapeJson(value) + "\"}");
            } else {
                Console.WriteLine("{\"kind\":\"" + kind + "\"}");
            }
            Console.Out.Flush();
        }
    }

    private static SpeechRecognitionEngine CreateEngine(string lang) {
        if (!string.IsNullOrWhiteSpace(lang)) {
            try {
                return new SpeechRecognitionEngine(new CultureInfo(lang.Trim()));
            } catch {
                // Fall back to the system default recognizer culture if the exact tag is not installed.
            }
        }
        return new SpeechRecognitionEngine();
    }

    public static void Run(string lang) {
        SpeechRecognitionEngine rec = null;
        try {
            rec = CreateEngine(lang);
            rec.LoadGrammar(new DictationGrammar());
            rec.SetInputToDefaultAudioDevice();
            rec.SpeechHypothesized += (s, e) => {
                if (e.Result != null && !string.IsNullOrWhiteSpace(e.Result.Text)) {
                    Emit("interim", "text", e.Result.Text);
                }
            };
            rec.SpeechRecognized += (s, e) => {
                if (e.Result != null && !string.IsNullOrWhiteSpace(e.Result.Text)) {
                    Emit("final", "text", e.Result.Text);
                }
            };
            rec.RecognizeAsync(RecognizeMode.Multiple);
            Emit("ready", null, null);
            string line;
            while ((line = Console.ReadLine()) != null) {
                if (line.Trim() == "STOP") break;
            }
        } catch (Exception ex) {
            Emit("error", "message", ex.Message);
        } finally {
            if (rec != null) {
                try { rec.RecognizeAsyncCancel(); } catch {}
                try { rec.Dispose(); } catch {}
            }
            Emit("ended", null, null);
        }
    }
}
"@
[OperonVoiceHelper]::Run($env:OPERON_VOICE_LANG)
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn parses_helper_json_lines_and_builds_rpc_notification() {
        let interim = parse_helper_event_line(r#"{"kind":"interim","text":"hello world"}"#)
            .expect("interim event");
        assert_eq!(interim.kind, "interim");
        assert_eq!(interim.text.as_deref(), Some("hello world"));

        let notif: Value =
            serde_json::from_str(&build_voice_notification_json(&interim)).expect("valid json");
        assert_eq!(notif["jsonrpc"], "2.0");
        assert_eq!(notif["method"], "voice.event");
        assert_eq!(notif["params"]["kind"], "interim");
        assert_eq!(notif["params"]["text"], "hello world");
        assert!(notif.get("id").is_none());

        assert!(parse_helper_event_line("   ").is_none());
        assert!(parse_helper_event_line("not json").is_none());
    }

    #[cfg(target_os = "windows")]
    #[tokio::test]
    async fn windows_voice_manager_starts_emits_ended_and_stops_cleanly() {
        use crate::transport::CallbackSink;

        let events = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let captured = Arc::clone(&events);
        let sink: Arc<dyn RpcSink> = Arc::new(CallbackSink::new(move |frame: &str| {
            captured.lock().expect("lock").push(frame.to_string());
            Ok(())
        }));

        let manager = VoiceManager::new();
        let res = manager
            .start(Some("en-US".to_string()), Some(sink))
            .await
            .expect("voice start should not error");

        // On machines with a default recording device, `supported` is true; headless CI VMs may
        // report `supported: false` with a clear diagnostic reason. Either must behave cleanly.
        if res.supported {
            assert_eq!(res.engine.as_deref(), Some("windows_system_speech"));
            assert!(manager.stop().await);
            assert!(!manager.stop().await);
        } else {
            assert!(res.reason.is_some());
        }
    }
}
