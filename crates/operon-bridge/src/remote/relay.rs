//! Stateless zero-database WebSocket relay router (`operon-relay`).
//!
//! Inspired by Lunify Duo's zero-DB relay architecture (`D:\Lunify`), upgraded with
//! Google ID token verification so every device authenticates with its Google account
//! and frames route strictly between devices sharing the same verified `sub`.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use operon_rs::providers::ProviderHttpClient;
use operon_rs::sync::oauth::verify_id_token_with_client;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{RwLock, mpsc};
use tokio_tungstenite::tungstenite::Message;

use super::protocol::{RelayFrame, RelayRole, RemoteDeviceInfo};

/// Default Google OpenID `tokeninfo` endpoint used by `operon-relay`.
pub const DEFAULT_TOKENINFO_URL: &str = "https://oauth2.googleapis.com/tokeninfo";

#[derive(Clone)]
struct RegisteredPeer {
    role: RelayRole,
    info: RemoteDeviceInfo,
    tx: mpsc::UnboundedSender<RelayFrame>,
}

/// In-memory relay routing table keyed by `google_sub -> device_id`.
#[derive(Clone)]
pub struct RelayHub {
    http: ProviderHttpClient,
    tokeninfo_url: String,
    peers_by_sub: Arc<RwLock<HashMap<String, HashMap<String, RegisteredPeer>>>>,
    token_cache: Arc<RwLock<HashMap<String, (String, u64)>>>,
}

impl RelayHub {
    /// Creates a new [`RelayHub`] verifying Google ID tokens against `tokeninfo_url`.
    #[must_use]
    pub fn new(tokeninfo_url: impl Into<String>) -> Self {
        Self {
            http: ProviderHttpClient::new(),
            tokeninfo_url: tokeninfo_url.into(),
            peers_by_sub: Arc::new(RwLock::new(HashMap::new())),
            token_cache: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    async fn verify_token(&self, id_token: &str) -> Result<String, String> {
        let now = now_epoch_secs();
        {
            let guard = self.token_cache.read().await;
            if let Some((sub, exp)) = guard.get(id_token)
                && *exp > now + 15
            {
                return Ok(sub.clone());
            }
        }

        let claims = verify_id_token_with_client(&self.http, &self.tokeninfo_url, id_token)
            .await
            .map_err(|e| e.to_string())?;
        let exp = claims.exp.unwrap_or(now + 300);
        {
            let mut guard = self.token_cache.write().await;
            // Keep cache bounded so long-running relays stay tiny in memory.
            if guard.len() > 2048 {
                guard.retain(|_, (_, e)| *e > now + 15);
            }
            guard.insert(id_token.to_string(), (claims.sub.clone(), exp));
        }
        Ok(claims.sub)
    }

    async fn list_hosts_for_sub(&self, sub: &str) -> Vec<RemoteDeviceInfo> {
        let guard = self.peers_by_sub.read().await;
        let Some(bucket) = guard.get(sub) else {
            return Vec::new();
        };
        let mut hosts: Vec<RemoteDeviceInfo> = bucket
            .values()
            .filter(|peer| peer.role == RelayRole::Host)
            .map(|peer| peer.info.clone())
            .collect();
        hosts.sort_by(|a, b| {
            a.name
                .cmp(&b.name)
                .then_with(|| a.device_id.cmp(&b.device_id))
        });
        hosts
    }

    async fn broadcast_hosts_to_clients(&self, sub: &str) {
        let hosts = self.list_hosts_for_sub(sub).await;
        let client_txs: Vec<mpsc::UnboundedSender<RelayFrame>> = {
            let guard = self.peers_by_sub.read().await;
            guard
                .get(sub)
                .map(|bucket| {
                    bucket
                        .values()
                        .filter(|p| p.role == RelayRole::Client)
                        .map(|p| p.tx.clone())
                        .collect()
                })
                .unwrap_or_default()
        };

        let frame = RelayFrame::Devices { devices: hosts };
        for tx in client_txs {
            let _ = tx.send(frame.clone());
        }
    }

    async fn register_peer(&self, sub: &str, peer: RegisteredPeer) {
        let role = peer.role;
        let device_id = peer.info.device_id.clone();
        {
            let mut guard = self.peers_by_sub.write().await;
            let bucket = guard.entry(sub.to_string()).or_default();
            bucket.insert(device_id, peer);
        }
        if role == RelayRole::Host {
            self.broadcast_hosts_to_clients(sub).await;
        }
    }

    async fn unregister_peer(&self, sub: &str, device_id: &str, role: RelayRole) {
        {
            let mut guard = self.peers_by_sub.write().await;
            if let Some(bucket) = guard.get_mut(sub) {
                bucket.remove(device_id);
                if bucket.is_empty() {
                    guard.remove(sub);
                }
            }
        }
        if role == RelayRole::Host {
            self.broadcast_hosts_to_clients(sub).await;
        }
    }

    async fn forward_within_sub(
        &self,
        sub: &str,
        from_device_id: &str,
        request_id: String,
        target_device_id: String,
        payload: String,
    ) -> Result<(), RelayFrame> {
        let target_tx = {
            let guard = self.peers_by_sub.read().await;
            guard
                .get(sub)
                .and_then(|bucket| bucket.get(&target_device_id))
                .map(|p| p.tx.clone())
        };

        let Some(tx) = target_tx else {
            return Err(RelayFrame::PeerOffline {
                target_device_id,
                request_id: Some(request_id),
            });
        };

        let routed = RelayFrame::Forward {
            request_id: request_id.clone(),
            target_device_id: target_device_id.clone(),
            from_device_id: Some(from_device_id.to_string()),
            payload,
        };
        if tx.send(routed).is_err() {
            return Err(RelayFrame::PeerOffline {
                target_device_id,
                request_id: Some(request_id),
            });
        }
        Ok(())
    }
}

/// Runs the stateless WebSocket relay accept loop on `listener` until it fails or is aborted.
pub async fn run_relay_server(listener: TcpListener, tokeninfo_url: impl Into<String>) {
    let hub = RelayHub::new(tokeninfo_url);
    while let Ok((stream, peer_addr)) = listener.accept().await {
        let hub_cloned = hub.clone();
        tokio::spawn(async move {
            if let Err(err) = handle_connection(hub_cloned, stream).await {
                tracing::debug!("relay connection {peer_addr} closed: {err}");
            }
        });
    }
}

async fn handle_connection(hub: RelayHub, stream: TcpStream) -> Result<(), String> {
    let ws = tokio_tungstenite::accept_async(stream)
        .await
        .map_err(|e| format!("WebSocket handshake failed: {e}"))?;
    let (mut ws_write, mut ws_read) = ws.split();

    let (tx, mut rx) = mpsc::unbounded_channel::<RelayFrame>();
    let writer_task = tokio::spawn(async move {
        while let Some(frame) = rx.recv().await {
            let Ok(text) = serde_json::to_string(&frame) else {
                continue;
            };
            if ws_write.send(Message::Text(text.into())).await.is_err() {
                break;
            }
        }
    });

    // First frame must be `Hello` authenticating the peer via Google ID token.
    let hello_msg =
        match tokio::time::timeout(std::time::Duration::from_secs(15), ws_read.next()).await {
            Ok(Some(Ok(Message::Text(txt)))) => txt,
            _ => {
                writer_task.abort();
                return Err("timed out or disconnected before Hello".to_string());
            }
        };

    let RelayFrame::Hello {
        role,
        device_id,
        device_name,
        host,
        workspace_dir,
        id_token,
    } = serde_json::from_str::<RelayFrame>(&hello_msg)
        .map_err(|e| format!("invalid Hello frame: {e}"))?
    else {
        let _ = tx.send(RelayFrame::AuthError {
            message: "expected Hello frame first".to_string(),
        });
        writer_task.abort();
        return Err("first frame was not Hello".to_string());
    };

    if device_id.trim().is_empty() {
        let _ = tx.send(RelayFrame::AuthError {
            message: "device_id must not be empty".to_string(),
        });
        writer_task.abort();
        return Err("empty device_id".to_string());
    }

    let sub = match hub.verify_token(&id_token).await {
        Ok(sub) => sub,
        Err(err) => {
            let _ = tx.send(RelayFrame::AuthError {
                message: err.clone(),
            });
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            writer_task.abort();
            return Err(err);
        }
    };

    let clean_device_id = device_id.trim().to_string();
    let peer = RegisteredPeer {
        role,
        info: RemoteDeviceInfo {
            device_id: clean_device_id.clone(),
            name: if device_name.trim().is_empty() {
                clean_device_id.clone()
            } else {
                device_name.trim().to_string()
            },
            host,
            workspace_dir,
            online: true,
        },
        tx: tx.clone(),
    };
    hub.register_peer(&sub, peer).await;

    let _ = tx.send(RelayFrame::Welcome {
        sub: sub.clone(),
        device_id: clean_device_id.clone(),
    });

    while let Some(msg_res) = ws_read.next().await {
        let Ok(msg) = msg_res else {
            break;
        };
        let text = match msg {
            Message::Text(t) => t,
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) | Message::Binary(_) | Message::Frame(_) => {
                continue;
            }
        };

        let Ok(frame) = serde_json::from_str::<RelayFrame>(&text) else {
            continue;
        };

        match frame {
            RelayFrame::ListDevices => {
                let devices = hub.list_hosts_for_sub(&sub).await;
                let _ = tx.send(RelayFrame::Devices { devices });
            }
            RelayFrame::Forward {
                request_id,
                target_device_id,
                payload,
                ..
            } => {
                if let Err(offline_frame) = hub
                    .forward_within_sub(
                        &sub,
                        &clean_device_id,
                        request_id,
                        target_device_id,
                        payload,
                    )
                    .await
                {
                    let _ = tx.send(offline_frame);
                }
            }
            RelayFrame::Ping { ts } => {
                let _ = tx.send(RelayFrame::Pong { ts });
            }
            _ => {}
        }
    }

    hub.unregister_peer(&sub, &clean_device_id, role).await;
    writer_task.abort();
    Ok(())
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
