//! Firebase Realtime Database REST + short-lived SSE signaling client (`remote/signaling.rs`).
//!
//! Spark-plan 100-connection safety rules:
//! - Idle hosts hold **zero** persistent sockets: presence uses periodic REST `PATCH`
//!   heartbeats and offer checks use ETag (`If-None-Match`) REST `GET` polling.
//! - Mobile `remote.devices` uses a single stateless REST `GET`.
//! - Only `remote.connect` opens a **short-lived SSE stream** on `/answer.json`, which is
//!   dropped immediately once the matching Non-Trickle SDP Answer arrives (or times out).

use std::collections::HashMap;
use std::time::Duration;

use futures_util::StreamExt;
use operon_rs::error::{OperonError, Result as EngineResult};
use operon_rs::providers::ProviderHttpClient;
use operon_rs::sync::oauth::FirebaseSession;
use serde_json::Value;

use super::protocol::{DevicePresenceRecord, RemoteDeviceInfo, SdpSignalPayload, now_epoch_ms};

/// Result of an ETag-aware REST poll on `/users/{uid}/signaling/{peer_key}/offer.json`.
#[derive(Debug, Clone)]
pub enum OfferPollResult {
    /// Server returned `304 Not Modified`; nothing changed since last poll.
    NotModified,
    /// Server returned `200 OK` with either `Some(offer)` or `None` (cleared) plus new ETag.
    Updated {
        offer: Option<SdpSignalPayload>,
        etag: Option<String>,
    },
}

/// Stateless Firebase RTDB signaling client reusing `ProviderHttpClient` (Android WebPKI safe).
#[derive(Clone)]
pub struct FirebaseSignalingClient {
    http: ProviderHttpClient,
    database_url: String,
}

impl std::fmt::Debug for FirebaseSignalingClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FirebaseSignalingClient")
            .field("database_url", &self.database_url)
            .finish()
    }
}

impl FirebaseSignalingClient {
    /// Creates a new [`FirebaseSignalingClient`] rooted at `database_url`.
    #[must_use]
    pub fn new(http: ProviderHttpClient, database_url: impl Into<String>) -> Self {
        Self {
            http,
            database_url: database_url.into().trim_end_matches('/').to_string(),
        }
    }

    fn url(&self, path: &str, id_token: &str) -> String {
        let clean = path.trim_start_matches('/');
        format!("{}/{clean}.json?auth={id_token}", self.database_url)
    }

    /// Reads `/users/{uid}/devices.json` and returns Desktop / VS Code / Chrome hosts sorted online-first.
    pub async fn list_devices(
        &self,
        session: &FirebaseSession,
    ) -> EngineResult<Vec<RemoteDeviceInfo>> {
        let url = self.url(&format!("users/{}/devices", session.uid), &session.id_token);
        let resp = self
            .http
            .client()
            .get(&url)
            .timeout(Duration::from_secs(10))
            .send()
            .await?;

        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(OperonError::RemoteOffline(format!(
                "Firebase devices GET failed (HTTP {status}): {}",
                truncate(&body)
            )));
        }

        let body = resp.text().await.unwrap_or_default();
        let trimmed = body.trim();
        if trimmed.is_empty() || trimmed == "null" {
            return Ok(Vec::new());
        }

        let map: HashMap<String, DevicePresenceRecord> =
            serde_json::from_str(trimmed).map_err(|e| OperonError::json("Firebase devices", e))?;
        let now_ms = now_epoch_ms();
        let mut devices: Vec<RemoteDeviceInfo> = map
            .into_values()
            .map(|rec| rec.to_device_info(now_ms))
            .collect();
        devices.sort_by(|a, b| {
            b.online
                .cmp(&a.online)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| {
                    a.peer_key
                        .as_deref()
                        .unwrap_or(&a.device_id)
                        .cmp(b.peer_key.as_deref().unwrap_or(&b.device_id))
                })
        });
        Ok(devices)
    }

    /// Publishes or refreshes a host presence heartbeat via REST `PATCH`.
    pub async fn put_presence(
        &self,
        session: &FirebaseSession,
        record: &DevicePresenceRecord,
    ) -> EngineResult<()> {
        let url = self.url(
            &format!("users/{}/devices/{}", session.uid, record.peer_key),
            &session.id_token,
        );
        let resp = self
            .http
            .client()
            .patch(&url)
            .timeout(Duration::from_secs(10))
            .json(record)
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(OperonError::RemoteOffline(format!(
                "Firebase presence PATCH failed (HTTP {status}): {}",
                truncate(&body)
            )));
        }
        Ok(())
    }

    /// Marks a host offline on graceful shutdown, sign-out, or toggle-off.
    pub async fn mark_offline(
        &self,
        session: &FirebaseSession,
        peer_key: &str,
    ) -> EngineResult<()> {
        let url = self.url(
            &format!("users/{}/devices/{peer_key}", session.uid),
            &session.id_token,
        );
        let payload = serde_json::json!({
            "online": false,
            "last_seen_ms": now_epoch_ms(),
        });
        let resp = self
            .http
            .client()
            .patch(&url)
            .timeout(Duration::from_secs(4))
            .json(&payload)
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(OperonError::RemoteOffline(format!(
                "Firebase offline PATCH failed (HTTP {status}): {}",
                truncate(&body)
            )));
        }
        Ok(())
    }

    /// Polls `/users/{uid}/signaling/{peer_key}/offer.json` using Firebase ETag caching.
    pub async fn poll_offer(
        &self,
        session: &FirebaseSession,
        peer_key: &str,
        etag: Option<&str>,
    ) -> EngineResult<OfferPollResult> {
        let url = self.url(
            &format!("users/{}/signaling/{peer_key}/offer", session.uid),
            &session.id_token,
        );
        let mut req = self
            .http
            .client()
            .get(&url)
            .timeout(Duration::from_secs(8))
            .header("X-Firebase-ETag", "true");
        if let Some(tag) = etag.filter(|s| !s.trim().is_empty()) {
            req = req.header(reqwest::header::IF_NONE_MATCH, tag);
        }

        let resp = req.send().await?;
        if resp.status() == reqwest::StatusCode::NOT_MODIFIED {
            return Ok(OfferPollResult::NotModified);
        }

        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(OperonError::RemoteOffline(format!(
                "Firebase offer poll failed (HTTP {status}): {}",
                truncate(&body)
            )));
        }

        let next_etag = resp
            .headers()
            .get(reqwest::header::ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let body = resp.text().await.unwrap_or_default();
        let trimmed = body.trim();
        let offer = if trimmed.is_empty() || trimmed == "null" {
            None
        } else {
            serde_json::from_str::<SdpSignalPayload>(trimmed).ok()
        };
        Ok(OfferPollResult::Updated {
            offer,
            etag: next_etag,
        })
    }

    /// Writes a Non-Trickle SDP Offer to `/users/{uid}/signaling/{peer_key}/offer.json`.
    pub async fn put_offer(
        &self,
        session: &FirebaseSession,
        peer_key: &str,
        payload: &SdpSignalPayload,
    ) -> EngineResult<()> {
        self.put_sdp_node(session, peer_key, "offer", payload).await
    }

    /// Writes a Non-Trickle SDP Answer to `/users/{uid}/signaling/{peer_key}/answer.json`.
    pub async fn put_answer(
        &self,
        session: &FirebaseSession,
        peer_key: &str,
        payload: &SdpSignalPayload,
    ) -> EngineResult<()> {
        self.put_sdp_node(session, peer_key, "answer", payload)
            .await
    }

    async fn put_sdp_node(
        &self,
        session: &FirebaseSession,
        peer_key: &str,
        node: &str,
        payload: &SdpSignalPayload,
    ) -> EngineResult<()> {
        let url = self.url(
            &format!("users/{}/signaling/{peer_key}/{node}", session.uid),
            &session.id_token,
        );
        let resp = self
            .http
            .client()
            .put(&url)
            .timeout(Duration::from_secs(10))
            .json(payload)
            .send()
            .await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(OperonError::RemoteOffline(format!(
                "Firebase {node} PUT failed (HTTP {status}): {}",
                truncate(&body)
            )));
        }
        Ok(())
    }

    /// Deletes stale `/users/{uid}/signaling/{peer_key}` offer & answer nodes.
    pub async fn clear_signaling(
        &self,
        session: &FirebaseSession,
        peer_key: &str,
    ) -> EngineResult<()> {
        let url = self.url(
            &format!("users/{}/signaling/{peer_key}", session.uid),
            &session.id_token,
        );
        let _ = self
            .http
            .client()
            .delete(&url)
            .timeout(Duration::from_secs(5))
            .send()
            .await?;
        Ok(())
    }

    /// Deletes only `/users/{uid}/signaling/{peer_key}/answer.json` before posting a new Offer.
    pub async fn clear_answer(
        &self,
        session: &FirebaseSession,
        peer_key: &str,
    ) -> EngineResult<()> {
        let url = self.url(
            &format!("users/{}/signaling/{peer_key}/answer", session.uid),
            &session.id_token,
        );
        let _ = self
            .http
            .client()
            .delete(&url)
            .timeout(Duration::from_secs(5))
            .send()
            .await?;
        Ok(())
    }

    /// Opens a **short-lived** Firebase RTDB SSE stream on `/answer.json` strictly during
    /// `remote.connect`, dropping the stream immediately once the matching Answer arrives.
    pub async fn await_answer_sse(
        &self,
        session: &FirebaseSession,
        peer_key: &str,
        expected_session_id: &str,
        timeout: Duration,
    ) -> EngineResult<SdpSignalPayload> {
        let url = self.url(
            &format!("users/{}/signaling/{peer_key}/answer", session.uid),
            &session.id_token,
        );
        let deadline = tokio::time::Instant::now() + timeout;

        let resp = tokio::time::timeout_at(
            deadline,
            self.http
                .client()
                .get(&url)
                .header(reqwest::header::ACCEPT, "text/event-stream")
                .send(),
        )
        .await
        .map_err(|_| {
            OperonError::RemoteOffline("timed out opening Firebase answer SSE".into())
        })??;

        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(OperonError::RemoteOffline(format!(
                "Firebase answer SSE rejected (HTTP {status}): {}",
                truncate(&body)
            )));
        }

        let mut stream = resp.bytes_stream();
        let mut buf = String::new();
        let mut current_event = String::new();

        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                return Err(OperonError::RemoteOffline(
                    "timed out waiting for WebRTC Answer SDP from host".to_string(),
                ));
            }
            let next_chunk = tokio::time::timeout(remaining, stream.next()).await;
            let Some(Ok(bytes)) = (match next_chunk {
                Ok(item) => item,
                Err(_) => {
                    return Err(OperonError::RemoteOffline(
                        "timed out waiting for WebRTC Answer SDP from host".to_string(),
                    ));
                }
            }) else {
                return Err(OperonError::RemoteOffline(
                    "Firebase answer SSE closed before host responded".to_string(),
                ));
            };

            buf.push_str(&String::from_utf8_lossy(&bytes));
            while let Some(nl) = buf.find('\n') {
                let line = buf[..nl].trim_end_matches('\r').to_string();
                buf.drain(..=nl);

                if let Some(ev) = line.strip_prefix("event:") {
                    current_event = ev.trim().to_string();
                } else if let Some(data_raw) = line.strip_prefix("data:") {
                    if current_event == "put" || current_event == "patch" {
                        let json_str = data_raw.trim();
                        if let Some(answer) = parse_sse_answer_event(json_str, expected_session_id)
                        {
                            // Dropping `stream` closes the short-lived SSE socket immediately.
                            return Ok(answer);
                        }
                    }
                } else if line.is_empty() {
                    current_event.clear();
                }
            }
        }
    }
}

fn parse_sse_answer_event(json_str: &str, expected_session_id: &str) -> Option<SdpSignalPayload> {
    let val: Value = serde_json::from_str(json_str).ok()?;
    let data = val.get("data")?;
    if data.is_null() {
        return None;
    }
    let payload: SdpSignalPayload = serde_json::from_value(data.clone()).ok()?;
    if payload.sdp_type == "answer"
        && payload.session_id == expected_session_id
        && !payload.sdp.trim().is_empty()
    {
        Some(payload)
    } else {
        None
    }
}

fn truncate(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() <= 200 {
        trimmed.to_string()
    } else {
        let prefix: String = trimmed.chars().take(200).collect();
        format!("{prefix}...")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use operon_rs::config::schema::HostKind;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn test_session() -> FirebaseSession {
        FirebaseSession {
            uid: "uid_test".to_string(),
            id_token: "tok_test".to_string(),
            refresh_token: None,
            expires_at_epoch: u64::MAX,
        }
    }

    #[test]
    fn staleness_check_marks_old_heartbeat_offline() {
        let now = 1_000_000_u64;
        let fresh = DevicePresenceRecord {
            device_id: "dev_1".into(),
            peer_key: "dev_1_desktop".into(),
            name: "PC".into(),
            host: HostKind::Desktop,
            online: true,
            last_seen_ms: now - 10_000,
        };
        let stale = DevicePresenceRecord {
            last_seen_ms: now - 90_000,
            ..fresh.clone()
        };
        assert!(fresh.to_device_info(now).online);
        assert!(!stale.to_device_info(now).online);
    }

    #[test]
    fn sse_parser_accepts_only_matching_session_id() {
        let stale = r#"{"path":"/","data":{"type":"answer","sdp":"v=0...","session_id":"sig_old","from_peer":"p1","created_at_ms":1}}"#;
        let fresh = r#"{"path":"/","data":{"type":"answer","sdp":"v=0...ok","session_id":"sig_new","from_peer":"p1","created_at_ms":2}}"#;
        assert!(parse_sse_answer_event(stale, "sig_new").is_none());
        assert_eq!(
            parse_sse_answer_event(fresh, "sig_new").unwrap().sdp,
            "v=0...ok"
        );
    }

    #[tokio::test]
    async fn rest_devices_etag_poll_and_sse_answer_work_against_mock_rtdb() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let now_ms = now_epoch_ms();

        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0_u8; 4096];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first = req.lines().next().unwrap_or("");

                    if first.contains("/devices.json") {
                        let body = serde_json::json!({
                            "dev_a_desktop": {
                                "device_id": "dev_a",
                                "peer_key": "dev_a_desktop",
                                "name": "Desk",
                                "host": "desktop",
                                "online": true,
                                "last_seen_ms": now_ms
                            },
                            "dev_a_chrome": {
                                "device_id": "dev_a",
                                "peer_key": "dev_a_chrome",
                                "name": "Desk",
                                "host": "chrome",
                                "online": true,
                                "last_seen_ms": now_ms - 120_000
                            }
                        })
                        .to_string();
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                    } else if first.contains("/offer.json") {
                        if req
                            .to_ascii_lowercase()
                            .contains("if-none-match: \"etag-1\"")
                        {
                            let _ = sock
                                .write_all(b"HTTP/1.1 304 Not Modified\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                                .await;
                        } else {
                            let body = "null";
                            let resp = format!(
                                "HTTP/1.1 200 OK\r\nETag: \"etag-1\"\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                body.len(),
                                body
                            );
                            let _ = sock.write_all(resp.as_bytes()).await;
                        }
                    } else if first.contains("/answer.json") {
                        let sse = concat!(
                            "event: put\n",
                            "data: {\"path\":\"/\",\"data\":{\"type\":\"answer\",\"sdp\":\"v=0\\r\\n\",\"session_id\":\"sig_stale\",\"from_peer\":\"h\",\"created_at_ms\":1}}\n\n",
                            "event: put\n",
                            "data: {\"path\":\"/\",\"data\":{\"type\":\"answer\",\"sdp\":\"v=0\\r\\nok\",\"session_id\":\"sig_42\",\"from_peer\":\"h\",\"created_at_ms\":2}}\n\n"
                        );
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            sse.len(),
                            sse
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                    }
                });
            }
        });

        let client =
            FirebaseSignalingClient::new(ProviderHttpClient::new(), format!("http://{addr}"));
        let sess = test_session();

        let devices = client.list_devices(&sess).await.unwrap();
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].host, HostKind::Desktop);
        assert!(devices[0].online);
        assert_eq!(devices[1].host, HostKind::Chrome);
        assert!(!devices[1].online);

        let OfferPollResult::Updated { offer: None, etag } = client
            .poll_offer(&sess, "dev_a_desktop", None)
            .await
            .unwrap()
        else {
            panic!("expected Updated");
        };
        assert_eq!(etag.as_deref(), Some("\"etag-1\""));
        assert!(matches!(
            client
                .poll_offer(&sess, "dev_a_desktop", etag.as_deref())
                .await
                .unwrap(),
            OfferPollResult::NotModified
        ));

        let ans = client
            .await_answer_sse(&sess, "dev_a_desktop", "sig_42", Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(ans.sdp, "v=0\r\nok");
    }
}
