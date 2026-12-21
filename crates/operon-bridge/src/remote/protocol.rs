//! Wire schemas for Firebase RTDB presence/signaling, chunked DataChannel framing
//! (`"operon-rpc"`), and bidirectional AnyDesk UI state mirroring.

use operon_rs::config::schema::{HostKind, SessionMode};
use serde::{Deserialize, Serialize};

/// Label of the single ordered, reliable SCTP DataChannel used for Remote Control.
pub const DATA_CHANNEL_LABEL: &str = "operon-rpc";

/// Maximum age (ms) of a host's `last_seen_ms` heartbeat before Mobile marks it offline.
pub const ONLINE_STALE_THRESHOLD_MS: u64 = 65_000;

/// Safe UTF-8 payload chunk size kept well below WebRTC SCTP practical message ceilings.
pub const DC_CHUNK_BYTES: usize = 16 * 1024;

/// Maximum reassembled DataChannel message size (8 MiB) protecting against unbounded buffering.
pub const MAX_DC_MESSAGE_BYTES: usize = 8 * 1024 * 1024;

/// Online or offline Desktop / VS Code / Chrome host advertised by `remote.devices`.
///
/// Mirrors `RemoteDeviceInfo` in `apps/ui/src/ts/shared/types.ts` 1:1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteDeviceInfo {
    /// Stable machine device ID (`dev_<ULID>` from `~/.operon/device.local.json`).
    pub device_id: String,
    /// Host-scoped Firebase RTDB key (`{device_id}_{host}`) distinguishing Desktop/VS Code/Chrome
    /// on the same machine.
    #[serde(default)]
    pub peer_key: Option<String>,
    /// Human-readable device name (hostname or custom label).
    pub name: String,
    /// Originating host shell (`"desktop"`, `"vscode"`, or `"chrome"`).
    pub host: HostKind,
    /// Active workspace directory advertised by the host, if any.
    #[serde(default)]
    pub workspace_dir: Option<String>,
    /// Whether this host is currently reachable (`online == true` and heartbeat fresh).
    pub online: bool,
    /// Last heartbeat timestamp in Unix epoch milliseconds.
    #[serde(default)]
    pub last_seen_ms: Option<u64>,
}

/// Presence record stored at `/users/{uid}/devices/{peer_key}` in Firebase RTDB.
///
/// Deliberately omits local filesystem paths (`workspace_dir`) so private machine
/// paths never leak into the cloud or go stale when switching projects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevicePresenceRecord {
    pub device_id: String,
    pub peer_key: String,
    pub name: String,
    pub host: HostKind,
    pub online: bool,
    pub last_seen_ms: u64,
}

impl DevicePresenceRecord {
    /// Converts an RTDB presence record into a UI [`RemoteDeviceInfo`] evaluating heartbeat freshness.
    #[must_use]
    pub fn to_device_info(&self, now_ms: u64) -> RemoteDeviceInfo {
        let fresh =
            self.online && now_ms.saturating_sub(self.last_seen_ms) <= ONLINE_STALE_THRESHOLD_MS;
        RemoteDeviceInfo {
            device_id: self.device_id.clone(),
            peer_key: Some(self.peer_key.clone()),
            name: self.name.clone(),
            host: self.host,
            workspace_dir: None,
            online: fresh,
            last_seen_ms: Some(self.last_seen_ms),
        }
    }
}

/// Self-contained Non-Trickle SDP offer or answer stored at `/users/{uid}/signaling/{peer_key}/{offer|answer}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SdpSignalPayload {
    /// `"offer"` or `"answer"`.
    #[serde(rename = "type")]
    pub sdp_type: String,
    /// Full SDP description including gathered host + STUN (+ optional UPnP) ICE candidates.
    pub sdp: String,
    /// Unique handshake attempt ID (`sig_<ULID>`) rejecting stale offers/answers.
    pub session_id: String,
    /// Originating `peer_key` (`{device_id}_{host}`).
    pub from_peer: String,
    /// Unix epoch milliseconds when this payload was created.
    pub created_at_ms: u64,
}

/// Application-level envelope carried over the `"operon-rpc"` WebRTC DataChannel.
///
/// Chunks large JSON-RPC messages (e.g. `session.get` transcripts) safely across SCTP frames
/// and carries lightweight keepalive & graceful-close signals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "k", rename_all = "lowercase")]
pub enum DcPacket {
    /// Complete or chunked UTF-8 JSON-RPC 2.0 / remote control message.
    Msg {
        id: String,
        seq: u16,
        total: u16,
        data: String,
    },
    /// 15s P2P keepalive probe.
    Ping { ts: u64 },
    /// P2P keepalive reply.
    Pong { ts: u64 },
    /// Proactive graceful disconnect signal.
    Bye,
}

/// Lightweight descriptor for an open Right Sidebar tab mirrored over Remote Control.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteMirroredTab {
    pub id: String,
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub file_path: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
}

/// Mirrors the active screen, panel, tabs, model, and approval state between host and Mobile
/// for full AnyDesk-style control.
///
/// Matches `RemoteUiState` in `apps/ui/src/ts/shared/types.ts` 1:1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteUiState {
    pub active_mode: SessionMode,
    #[serde(default)]
    pub active_session_id: Option<String>,
    #[serde(default)]
    pub workspace_dir: Option<String>,
    #[serde(default)]
    pub active_branch_name: Option<String>,
    #[serde(default)]
    pub settings_open: bool,
    #[serde(default)]
    pub active_settings_tab: Option<String>,
    #[serde(default)]
    pub overview_open: bool,
    #[serde(default)]
    pub right_sidebar_open: bool,
    #[serde(default)]
    pub right_sidebar_tab: Option<String>,
    #[serde(default)]
    pub right_sidebar_tabs: Option<Vec<RemoteMirroredTab>>,
    #[serde(default)]
    pub right_sidebar_active_tab_id: Option<String>,
    #[serde(default)]
    pub review_scope: Option<String>,
    #[serde(default)]
    pub review_selected_file: Option<String>,
    #[serde(default)]
    pub remote_browser_url: Option<String>,
    #[serde(default)]
    pub auto_approve: bool,
    #[serde(default)]
    pub selected_model_by_mode: Option<serde_json::Value>,
    /// `"host"` or `"client"` to prevent echo loops during bidirectional mirroring.
    pub origin: String,
    #[serde(default)]
    pub seq: u64,
}

/// High-frequency, fire-and-forget UI interaction event (live typing, popover toggles,
/// sidebar search, scroll, explorer/review selection, browser frames/input) streamed
/// directly over the P2P DataChannel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteLiveEvent {
    /// Event kind (`"draft_text"`, `"popover"`, `"sidebar_search"`, `"focus_composer"`,
    /// `"click"`, `"right_tab"`, `"scroll"`, `"explorer_open"`, `"review_select"`,
    /// `"browser_frame"`, `"browser_input"`).
    pub kind: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub value: Option<serde_json::Value>,
    /// `"host"` or `"client"` to prevent echo loops.
    pub origin: String,
}

/// Host metadata returned by `remote.host_info` when Mobile is connected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteHostInfo {
    pub device_id: String,
    pub peer_key: String,
    pub name: String,
    pub host: HostKind,
    pub os: String,
    pub version: String,
    #[serde(default)]
    pub workspace_dir: Option<String>,
    #[serde(default = "default_true")]
    pub allow_terminal_and_apps: bool,
}

const fn default_true() -> bool {
    true
}

/// Current Unix timestamp in milliseconds.
#[must_use]
pub fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
