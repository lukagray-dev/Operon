//! Pure-Rust DataChannel-only WebRTC peer transport backed by `str0m` (`rust-crypto`).
//!
//! Engineering invariants:
//! - Strictly **DataChannel-only** (label `"operon-rpc"`, ordered + reliable SCTP;
//!   zero audio/video m-lines, zero C++ `libwebrtc` dependencies).
//! - **Single-mutation drain invariant:** Every call to `rtc.handle_input(...)` or
//!   `channel.write(...)` immediately drains `rtc.poll_output()` until `Output::Timeout`.
//! - **Chunking invariant:** Outbound UTF-8 strings split cleanly at char boundaries
//!   `<= DC_CHUNK_BYTES` (16 KiB) and reassemble strictly in order with a `MAX_DC_MESSAGE_BYTES`
//!   (8 MiB) cap and `15s` stale-buffer eviction.
//! - Runs `15s` P2P `Ping`/`Pong` keepalives and disconnects cleanly if no datagram arrives
//!   for `45s` or if `Bye` is received.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use str0m::change::{SdpAnswer, SdpOffer, SdpPendingOffer};
use str0m::channel::ChannelId;
use str0m::net::{Protocol, Receive};
use str0m::{Event, IceConnectionState, Input, Output, Rtc};
use tokio::net::UdpSocket;
use tokio::sync::{Notify, mpsc, oneshot};
use tokio::task::JoinHandle;
use ulid::Ulid;

use super::ice::{DEFAULT_GATHER_BUDGET, DEFAULT_STUN_SERVERS, UpnpLease, gather_candidates};
use super::protocol::{
    DATA_CHANNEL_LABEL, DC_CHUNK_BYTES, DcPacket, MAX_DC_MESSAGE_BYTES, now_epoch_ms,
};

const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(15);
const KEEPALIVE_TIMEOUT: Duration = Duration::from_secs(45);
const REASSEMBLY_TTL: Duration = Duration::from_secs(15);

/// Events surfaced by a running [`WebRtcPeer`] to `remote::host` or `remote::client`.
#[derive(Debug)]
pub enum PeerEvent {
    /// `"operon-rpc"` DataChannel is open and ready to carry JSON-RPC frames.
    Open,
    /// Full reassembled UTF-8 message received over `"operon-rpc"`.
    Message(String),
    /// Peer closed cleanly (`Bye`), timed out, or ICE failed.
    Closed(String),
}

enum PeerCommand {
    SendText(String),
    SendLatestFrame { key: String, text: String },
    AcceptAnswer(String, oneshot::Sender<Result<(), String>>),
    Shutdown,
}

/// Async handle to a running `str0m` DataChannel peer task.
#[derive(Clone)]
pub struct WebRtcPeer {
    cmd_tx: mpsc::UnboundedSender<PeerCommand>,
    closed_notify: Arc<Notify>,
}

impl std::fmt::Debug for WebRtcPeer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebRtcPeer").finish_non_exhaustive()
    }
}

impl WebRtcPeer {
    /// Applies the remote host's Non-Trickle SDP Answer on the offerer peer.
    pub async fn accept_answer(&self, answer_sdp: String) -> Result<(), String> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(PeerCommand::AcceptAnswer(answer_sdp, tx))
            .map_err(|_| "WebRTC peer task already closed".to_string())?;
        rx.await
            .map_err(|_| "WebRTC peer dropped before applying answer".to_string())?
    }

    /// Sends a UTF-8 JSON message (automatically chunked if > 16 KiB) over `"operon-rpc"`.
    pub fn send_text(&self, text: impl Into<String>) -> Result<(), String> {
        self.cmd_tx
            .send(PeerCommand::SendText(text.into()))
            .map_err(|_| "WebRTC DataChannel peer is closed".to_string())
    }

    /// Enqueues a coalesced preview frame keyed by `key` (latest-frame-wins so stale
    /// browser screenshots never stall correlated RPC traffic).
    pub fn send_latest_frame(
        &self,
        key: impl Into<String>,
        text: impl Into<String>,
    ) -> Result<(), String> {
        self.cmd_tx
            .send(PeerCommand::SendLatestFrame {
                key: key.into(),
                text: text.into(),
            })
            .map_err(|_| "WebRTC DataChannel peer is closed".to_string())
    }

    /// Sends proactive `Bye` and terminates the peer loop cleanly.
    pub fn close(&self) {
        let _ = self.cmd_tx.send(PeerCommand::Shutdown);
    }

    /// Returns `true` when the peer task has exited.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.cmd_tx.is_closed()
    }

    /// Waits until the peer loop exits.
    pub async fn wait_closed(&self) {
        if !self.is_closed() {
            self.closed_notify.notified().await;
        }
    }
}

/// Optional gathering parameters (overridable in loopback unit tests).
#[derive(Debug, Clone)]
pub struct IceGatherOptions<'a> {
    pub bind_addr: &'a str,
    pub stun_servers: &'a [&'a str],
    pub try_upnp: bool,
    pub budget: Duration,
}

impl Default for IceGatherOptions<'_> {
    fn default() -> Self {
        Self {
            bind_addr: "0.0.0.0:0",
            stun_servers: DEFAULT_STUN_SERVERS,
            try_upnp: !cfg!(any(target_os = "android", target_os = "ios")),
            budget: DEFAULT_GATHER_BUDGET,
        }
    }
}

/// Creates the **Offerer** side (`Mobile`), gathers Non-Trickle ICE (`GATHER_ONCE`),
/// and returns `(peer_handle, offer_sdp, event_rx, task_handle)`.
pub async fn create_offer_session(
    opts: IceGatherOptions<'_>,
) -> Result<
    (
        WebRtcPeer,
        String,
        mpsc::UnboundedReceiver<PeerEvent>,
        JoinHandle<()>,
    ),
    String,
> {
    let socket = UdpSocket::bind(opts.bind_addr)
        .await
        .map_err(|e| format!("failed to bind WebRTC UDP socket: {e}"))?;
    let gathered = gather_candidates(&socket, opts.stun_servers, opts.try_upnp, opts.budget).await;
    if gathered.candidates.is_empty() {
        return Err("ICE candidate gathering returned zero local candidates".to_string());
    }

    let mut rtc = Rtc::new(Instant::now());
    let local_cand_addr = gathered.candidates.first().map(str0m::Candidate::local);
    for cand in gathered.candidates {
        rtc.add_local_candidate(cand);
    }

    let mut sdp = rtc.sdp_api();
    let _cid = sdp.add_channel(DATA_CHANNEL_LABEL.to_string());
    let (offer, pending) = sdp
        .apply()
        .ok_or_else(|| "str0m failed to generate DataChannel SDP offer".to_string())?;
    let offer_sdp = offer.to_sdp_string();

    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (ev_tx, ev_rx) = mpsc::unbounded_channel();
    let closed_notify = Arc::new(Notify::new());
    let notify_clone = Arc::clone(&closed_notify);

    let handle = tokio::spawn(async move {
        run_peer_loop(
            rtc,
            socket,
            local_cand_addr,
            gathered.upnp_lease,
            Some(pending),
            cmd_rx,
            ev_tx,
        )
        .await;
        notify_clone.notify_waiters();
    });

    Ok((
        WebRtcPeer {
            cmd_tx,
            closed_notify,
        },
        offer_sdp,
        ev_rx,
        handle,
    ))
}

/// Creates the **Answerer** side (`Desktop` / `VS Code` / `Chrome`), gathers Non-Trickle ICE
/// (with best-effort Desktop UPnP), applies `offer_sdp`, and returns
/// `(peer_handle, answer_sdp, event_rx, task_handle)`.
pub async fn accept_offer_session(
    offer_sdp: &str,
    opts: IceGatherOptions<'_>,
) -> Result<
    (
        WebRtcPeer,
        String,
        mpsc::UnboundedReceiver<PeerEvent>,
        JoinHandle<()>,
    ),
    String,
> {
    let offer = SdpOffer::from_sdp_string(offer_sdp)
        .map_err(|e| format!("invalid remote WebRTC offer SDP: {e}"))?;

    let socket = UdpSocket::bind(opts.bind_addr)
        .await
        .map_err(|e| format!("failed to bind WebRTC UDP socket: {e}"))?;
    let gathered = gather_candidates(&socket, opts.stun_servers, opts.try_upnp, opts.budget).await;
    if gathered.candidates.is_empty() {
        return Err("ICE candidate gathering returned zero local candidates".to_string());
    }

    let mut rtc = Rtc::new(Instant::now());
    let local_cand_addr = gathered.candidates.first().map(str0m::Candidate::local);
    for cand in gathered.candidates {
        rtc.add_local_candidate(cand);
    }

    let answer: SdpAnswer = rtc
        .sdp_api()
        .accept_offer(offer)
        .map_err(|e| format!("str0m failed to accept WebRTC offer: {e}"))?;
    let answer_sdp = answer.to_sdp_string();

    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (ev_tx, ev_rx) = mpsc::unbounded_channel();
    let closed_notify = Arc::new(Notify::new());
    let notify_clone = Arc::clone(&closed_notify);

    let handle = tokio::spawn(async move {
        run_peer_loop(
            rtc,
            socket,
            local_cand_addr,
            gathered.upnp_lease,
            None,
            cmd_rx,
            ev_tx,
        )
        .await;
        notify_clone.notify_waiters();
    });

    Ok((
        WebRtcPeer {
            cmd_tx,
            closed_notify,
        },
        answer_sdp,
        ev_rx,
        handle,
    ))
}

struct PartialMessage {
    total: u16,
    chunks: Vec<Option<String>>,
    received: usize,
    total_bytes: usize,
    started_at: Instant,
}

#[derive(Default)]
struct Reassembler {
    inflight: HashMap<String, PartialMessage>,
}

impl Reassembler {
    fn push(
        &mut self,
        id: String,
        seq: u16,
        total: u16,
        data: String,
    ) -> Result<Option<String>, String> {
        self.evict_stale();
        if total == 0 || seq >= total {
            return Err("invalid DataChannel chunk header".to_string());
        }
        if total == 1 {
            if data.len() > MAX_DC_MESSAGE_BYTES {
                return Err("DataChannel message exceeds size limit".to_string());
            }
            return Ok(Some(data));
        }

        let entry = self
            .inflight
            .entry(id.clone())
            .or_insert_with(|| PartialMessage {
                total,
                chunks: vec![None; total as usize],
                received: 0,
                total_bytes: 0,
                started_at: Instant::now(),
            });
        if entry.total != total {
            self.inflight.remove(&id);
            return Err("inconsistent DataChannel chunk total".to_string());
        }
        if entry.chunks[seq as usize].is_none() {
            entry.total_bytes = entry.total_bytes.saturating_add(data.len());
            if entry.total_bytes > MAX_DC_MESSAGE_BYTES {
                self.inflight.remove(&id);
                return Err("reassembled DataChannel message exceeds 8 MiB limit".to_string());
            }
            entry.chunks[seq as usize] = Some(data);
            entry.received += 1;
        }
        if entry.received == entry.total as usize {
            let done = self.inflight.remove(&id).expect("present");
            let mut out = String::with_capacity(done.total_bytes);
            for part in done.chunks.into_iter().flatten() {
                out.push_str(&part);
            }
            return Ok(Some(out));
        }
        Ok(None)
    }

    fn evict_stale(&mut self) {
        let now = Instant::now();
        self.inflight
            .retain(|_, v| now.saturating_duration_since(v.started_at) < REASSEMBLY_TTL);
    }
}

/// Splits UTF-8 `text` cleanly along character boundaries with each slice `<= max_bytes`.
#[must_use]
pub fn chunk_utf8(text: &str, max_bytes: usize) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    let cap = max_bytes.max(1);
    if text.len() <= cap {
        return vec![text.to_string()];
    }
    let mut chunks = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let mut end = (start + cap).min(text.len());
        while end > start && !text.is_char_boundary(end) {
            end -= 1;
        }
        if end == start {
            // Single UTF-8 scalar larger than `cap` (impossible for cap >= 4, safe fallback).
            end = text[start..]
                .char_indices()
                .nth(1)
                .map_or(text.len(), |(i, _)| start + i);
        }
        chunks.push(text[start..end].to_string());
        start = end;
    }
    chunks
}

fn encode_packet_frames(text: &str) -> Vec<String> {
    let parts = chunk_utf8(text, DC_CHUNK_BYTES);
    let total = u16::try_from(parts.len()).unwrap_or(u16::MAX);
    let id = Ulid::new().to_string();
    parts
        .into_iter()
        .enumerate()
        .filter_map(|(i, data)| {
            let pkt = DcPacket::Msg {
                id: id.clone(),
                seq: i as u16,
                total,
                data,
            };
            serde_json::to_string(&pkt).ok()
        })
        .collect()
}

async fn run_peer_loop(
    mut rtc: Rtc,
    socket: UdpSocket,
    local_cand_addr: Option<SocketAddr>,
    _upnp_lease: UpnpLease,
    mut pending_offer: Option<SdpPendingOffer>,
    mut cmd_rx: mpsc::UnboundedReceiver<PeerCommand>,
    ev_tx: mpsc::UnboundedSender<PeerEvent>,
) {
    let local_addr: SocketAddr = match socket.local_addr() {
        Ok(a) => a,
        Err(e) => {
            let _ = ev_tx.send(PeerEvent::Closed(format!("UDP local_addr failed: {e}")));
            return;
        }
    };
    let effective_dst = if local_addr.ip().is_unspecified() {
        local_cand_addr.unwrap_or(local_addr)
    } else {
        local_addr
    };

    let mut channel_id: Option<ChannelId> = None;
    let mut outbound_queue: std::collections::VecDeque<String> = std::collections::VecDeque::new();
    let mut latest_frames: std::collections::BTreeMap<String, String> =
        std::collections::BTreeMap::new();
    let mut reassembler = Reassembler::default();
    let mut last_activity = Instant::now();
    let mut keepalive_timer = tokio::time::interval(KEEPALIVE_INTERVAL);
    keepalive_timer.tick().await;
    let mut recv_buf = vec![0_u8; 2048];
    let close_reason: String;

    loop {
        // When primary RPC/control queue is empty, promote one coalesced latest preview frame.
        if outbound_queue.is_empty()
            && let Some((_, next_preview)) = latest_frames.pop_first()
        {
            if next_preview.len() > MAX_DC_MESSAGE_BYTES {
                tracing::warn!(
                    "dropping oversized preview frame ({} bytes > {MAX_DC_MESSAGE_BYTES})",
                    next_preview.len()
                );
            } else {
                for frame in encode_packet_frames(&next_preview) {
                    outbound_queue.push_back(frame);
                }
            }
        }

        // Flush queued JSON frames while SCTP send window has room.
        if let Some(cid) = channel_id {
            while let Some(front) = outbound_queue.front() {
                let Some(mut ch) = rtc.channel(cid) else {
                    break;
                };
                match ch.write(false, front.as_bytes()) {
                    Ok(true) => {
                        outbound_queue.pop_front();
                    }
                    Ok(false) => break, // SCTP buffer full; wait for ChannelBufferedAmountLow / timeout.
                    Err(_) => {
                        outbound_queue.pop_front();
                        break;
                    }
                }
            }
        }

        // Single-mutation invariant: ALWAYS drain `poll_output()` until `Output::Timeout`.
        let mut next_timeout = Instant::now() + Duration::from_millis(200);
        let mut terminated = None;
        loop {
            match rtc.poll_output() {
                Ok(Output::Timeout(t)) => {
                    next_timeout = t;
                    break;
                }
                Ok(Output::Transmit(transmit)) => {
                    let _ = socket
                        .send_to(&transmit.contents, transmit.destination)
                        .await;
                }
                Ok(Output::Event(ev)) => match ev {
                    Event::ChannelOpen(cid, label) => {
                        if label == DATA_CHANNEL_LABEL {
                            channel_id = Some(cid);
                            last_activity = Instant::now();
                            let _ = ev_tx.send(PeerEvent::Open);
                        }
                    }
                    Event::ChannelData(data) => {
                        last_activity = Instant::now();
                        if let Ok(raw) = std::str::from_utf8(&data.data)
                            && let Ok(pkt) = serde_json::from_str::<DcPacket>(raw)
                        {
                            match pkt {
                                DcPacket::Msg {
                                    id,
                                    seq,
                                    total,
                                    data,
                                } => match reassembler.push(id, seq, total, data) {
                                    Ok(Some(full)) => {
                                        let _ = ev_tx.send(PeerEvent::Message(full));
                                    }
                                    Ok(None) => {}
                                    Err(err) => {
                                        tracing::debug!("dropped malformed DC frame: {err}");
                                    }
                                },
                                DcPacket::Ping { ts } => {
                                    if let Ok(pong) = serde_json::to_string(&DcPacket::Pong { ts })
                                    {
                                        outbound_queue.push_back(pong);
                                    }
                                }
                                DcPacket::Pong { .. } => {}
                                DcPacket::Bye => {
                                    terminated = Some("remote peer closed session".to_string());
                                    break;
                                }
                            }
                        }
                    }
                    Event::ChannelClose(cid) => {
                        if channel_id == Some(cid) {
                            channel_id = None;
                            terminated = Some("WebRTC DataChannel closed".to_string());
                            break;
                        }
                    }
                    Event::IceConnectionStateChange(IceConnectionState::Disconnected) => {
                        terminated = Some("WebRTC ICE disconnected".to_string());
                        break;
                    }
                    _ => {}
                },
                Err(e) => {
                    terminated = Some(format!("str0m error: {e}"));
                    break;
                }
            }
        }

        if let Some(reason) = terminated {
            close_reason = reason;
            break;
        }
        if !rtc.is_alive() {
            close_reason = "WebRTC peer no longer alive".to_string();
            break;
        }

        // Flush any Pong queued during Event::ChannelData before sleeping.
        if let Some(cid) = channel_id {
            let mut wrote = false;
            while let Some(front) = outbound_queue.front() {
                let Some(mut ch) = rtc.channel(cid) else {
                    break;
                };
                match ch.write(false, front.as_bytes()) {
                    Ok(true) => {
                        outbound_queue.pop_front();
                        wrote = true;
                    }
                    _ => break,
                }
            }
            if wrote {
                let _ = rtc.handle_input(Input::Timeout(Instant::now()));
                continue;
            }
        }

        let sleep_dur = next_timeout
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(500));

        tokio::select! {
            _ = tokio::time::sleep(sleep_dur) => {
                let _ = rtc.handle_input(Input::Timeout(Instant::now()));
            }
            _ = keepalive_timer.tick() => {
                if channel_id.is_some() {
                    if last_activity.elapsed() > KEEPALIVE_TIMEOUT {
                        close_reason = "WebRTC keepalive timed out".to_string();
                        break;
                    }
                    if let Ok(ping) = serde_json::to_string(&DcPacket::Ping { ts: now_epoch_ms() }) {
                        outbound_queue.push_back(ping);
                    }
                }
            }
            recv_res = socket.recv_from(&mut recv_buf) => {
                if let Ok((n, src)) = recv_res {
                    if let Ok(contents) = recv_buf[..n].try_into() {
                        let _ = rtc.handle_input(Input::Receive(
                            Instant::now(),
                            Receive {
                                proto: Protocol::Udp,
                                source: src,
                                destination: effective_dst,
                                contents,
                            },
                        ));
                    }
                }
            }
            cmd_opt = cmd_rx.recv() => {
                match cmd_opt {
                    Some(PeerCommand::SendText(text)) => {
                        if text.len() > MAX_DC_MESSAGE_BYTES {
                            tracing::warn!(
                                "dropping oversized outbound DC message ({} bytes > {MAX_DC_MESSAGE_BYTES})",
                                text.len()
                            );
                        } else {
                            for frame in encode_packet_frames(&text) {
                                outbound_queue.push_back(frame);
                            }
                        }
                    }
                    Some(PeerCommand::SendLatestFrame { key, text }) => {
                        // Latest-frame-wins: overwrite any unsent preview frame for this key.
                        latest_frames.insert(key, text);
                    }
                    Some(PeerCommand::AcceptAnswer(sdp_str, reply)) => {
                        let result = match pending_offer.take() {
                            Some(pending) => SdpAnswer::from_sdp_string(&sdp_str)
                                .map_err(|e| format!("invalid remote answer SDP: {e}"))
                                .and_then(|ans| {
                                    rtc.sdp_api()
                                        .accept_answer(pending, ans)
                                        .map_err(|e| format!("str0m accept_answer failed: {e}"))
                                }),
                            None => Err("no pending SDP offer".to_string()),
                        };
                        let _ = reply.send(result);
                    }
                    Some(PeerCommand::Shutdown) | None => {
                        if let Some(cid) = channel_id
                            && let Ok(bye) = serde_json::to_string(&DcPacket::Bye)
                            && let Some(mut ch) = rtc.channel(cid)
                        {
                            let _ = ch.write(false, bye.as_bytes());
                            while let Ok(Output::Transmit(t)) = rtc.poll_output() {
                                let _ = socket.send_to(&t.contents, t.destination).await;
                            }
                        }
                        rtc.disconnect();
                        close_reason = "disconnected".to_string();
                        break;
                    }
                }
            }
        }
    }

    let _ = ev_tx.send(PeerEvent::Closed(close_reason));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_chunker_splits_cleanly_without_breaking_multibyte_chars() {
        let input = "hello 🚀 日本語 ".repeat(2000);
        let chunks = chunk_utf8(&input, 512);
        assert!(chunks.len() > 20);
        assert!(chunks.iter().all(|c| c.len() <= 512));
        let reassembled = chunks.join("");
        assert_eq!(reassembled, input);
    }

    #[tokio::test]
    async fn two_str0m_peers_exchange_small_and_multichunk_messages_over_loopback() {
        let opts = IceGatherOptions {
            bind_addr: "127.0.0.1:0",
            stun_servers: &[],
            try_upnp: false,
            budget: Duration::from_millis(50),
        };

        let (offerer, offer_sdp, mut offer_rx, offer_task) =
            create_offer_session(opts.clone()).await.expect("offerer");
        let (answerer, answer_sdp, mut answer_rx, answer_task) =
            accept_offer_session(&offer_sdp, opts)
                .await
                .expect("answerer");
        offerer
            .accept_answer(answer_sdp)
            .await
            .expect("accept answer");

        // Wait until both sides fire `PeerEvent::Open`.
        async fn wait_open(rx: &mut mpsc::UnboundedReceiver<PeerEvent>) {
            tokio::time::timeout(Duration::from_secs(10), async {
                loop {
                    match rx.recv().await {
                        Some(PeerEvent::Open) => return,
                        Some(PeerEvent::Closed(r)) => panic!("closed before open: {r}"),
                        None => panic!("channel dropped before open"),
                        _ => {}
                    }
                }
            })
            .await
            .expect("timed out waiting for DataChannel Open");
        }
        tokio::join!(wait_open(&mut offer_rx), wait_open(&mut answer_rx));

        // 1. Small RPC message.
        offerer
            .send_text(r#"{"jsonrpc":"2.0","id":1,"method":"system.ping"}"#)
            .unwrap();
        let got_small = tokio::time::timeout(Duration::from_secs(5), answer_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(got_small, PeerEvent::Message(ref s) if s.contains("system.ping")));

        // 2. Large (>128 KiB) multi-chunk message with multi-byte UTF-8.
        let large_payload = format!(
            "{{\"data\":\"{}\"}}",
            "Operon P2P DataChannel ⚡🚀 ".repeat(6000)
        );
        assert!(large_payload.len() > 128 * 1024);
        answerer.send_text(large_payload.clone()).unwrap();
        let got_large = tokio::time::timeout(Duration::from_secs(10), offer_rx.recv())
            .await
            .unwrap()
            .unwrap();
        match got_large {
            PeerEvent::Message(received) => assert_eq!(received, large_payload),
            other => panic!("expected large Message, got {other:?}"),
        }

        // 3. Graceful Bye teardown.
        offerer.close();
        let closed = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                match answer_rx.recv().await {
                    Some(PeerEvent::Closed(_)) => return,
                    None => return,
                    _ => {}
                }
            }
        })
        .await;
        assert!(closed.is_ok(), "answerer should observe Bye close");

        offer_task.abort();
        answer_task.abort();
    }
}
