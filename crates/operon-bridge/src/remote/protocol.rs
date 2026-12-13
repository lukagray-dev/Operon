//! Wire frames exchanged between `operon-relay`, `remote::host` (Desktop/VS Code),
//! and `remote::client` (Mobile Remote Cockpit).

use operon_rs::config::schema::HostKind;
use serde::{Deserialize, Serialize};

/// Online or paired Desktop / VS Code host advertised by `remote.devices`.
///
/// Mirrors `RemoteDeviceInfo` in `apps/ui/src/ts/shared/types.ts` 1:1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteDeviceInfo {
    /// Stable local device ID (`dev_<ULID>` from `~/.operon/device.local.json`).
    pub device_id: String,
    /// Human-readable device name (hostname or custom label).
    pub name: String,
    /// Originating host shell (`"desktop"` or `"vscode"`).
    pub host: HostKind,
    /// Active workspace directory advertised by the host, if any.
    #[serde(default)]
    pub workspace_dir: Option<String>,
    /// Whether this device currently holds an active connection on `operon-relay`.
    pub online: bool,
}

/// Role claimed by a WebSocket peer during the `Hello` handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RelayRole {
    /// Desktop or VS Code `operon` daemon accepting remote Work RPCs.
    Host,
    /// Mobile Remote Cockpit client discovering hosts and dispatching RPCs.
    Client,
}

/// Envelope frames carried over the WebSocket link to/from `operon-relay`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RelayFrame {
    /// Initial peer registration + Google ID token authentication.
    Hello {
        role: RelayRole,
        device_id: String,
        device_name: String,
        host: HostKind,
        #[serde(default)]
        workspace_dir: Option<String>,
        id_token: String,
    },
    /// Relay confirmation after validating the Google ID token.
    Welcome { sub: String, device_id: String },
    /// Client request asking the relay for online hosts sharing the same Google `sub`.
    ListDevices,
    /// Relay response or push update listing online hosts for the caller's Google `sub`.
    Devices { devices: Vec<RemoteDeviceInfo> },
    /// Routed JSON-RPC 2.0 frame (`payload` is a raw JSON-RPC request/response/notification).
    Forward {
        request_id: String,
        target_device_id: String,
        #[serde(default)]
        from_device_id: Option<String>,
        payload: String,
    },
    /// Emitted when `target_device_id` is disconnected or unreachable for the caller's `sub`.
    PeerOffline {
        target_device_id: String,
        #[serde(default)]
        request_id: Option<String>,
    },
    /// Emitted before closing when the Google ID token fails verification.
    AuthError { message: String },
    /// Application-level keepalive probe.
    Ping { ts: u64 },
    /// Application-level keepalive reply.
    Pong { ts: u64 },
}
