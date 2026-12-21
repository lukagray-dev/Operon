//! Fast Non-Trickle ICE (`GATHER_ONCE`) candidate gathering (`remote/ice.rs`).
//!
//! Modeled on `D:\Nexus`'s `GATHER_ONCE` approach:
//! - Discovers local host candidate(s) and sends parallel RFC 5389 STUN Binding
//!   Requests over the **exact same UDP socket** driven by `str0m` so the router's
//!   NAT pinhole mapping matches subsequent ICE/DTLS traffic.
//! - Completes within a bounded `900ms` window (or returns early once all STUN
//!   servers reply).
//! - On non-mobile targets (Desktop / VS Code / Chrome), attempts an optional
//!   best-effort UPnP UDP port lease via `igd-next` and releases it on drop.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use str0m::Candidate;
use tokio::net::{UdpSocket, lookup_host};
use ulid::Ulid;

/// Default high-availability public STUN servers (no auth / zero server cost).
pub const DEFAULT_STUN_SERVERS: &[&str] = &[
    "stun.l.google.com:19302",
    "stun1.l.google.com:19302",
    "stun.cloudflare.com:3478",
];

/// Fast Non-Trickle ICE gathering window matching `D:\Nexus`'s `GATHER_ONCE` strategy.
pub const DEFAULT_GATHER_BUDGET: Duration = Duration::from_millis(900);

const STUN_MAGIC_COOKIE: u32 = 0x2112_A442;
const STUN_BINDING_REQUEST: u16 = 0x0001;
const STUN_BINDING_SUCCESS: u16 = 0x0101;
const STUN_ATTR_MAPPED_ADDRESS: u16 = 0x0001;
const STUN_ATTR_XOR_MAPPED_ADDRESS: u16 = 0x0020;

/// Best-effort Desktop UPnP lease released cleanly when the peer shuts down.
pub struct UpnpLease {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    gateway: Option<igd_next::aio::Gateway<igd_next::aio::tokio::Tokio>>,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    external_port: u16,
}

impl std::fmt::Debug for UpnpLease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpnpLease").finish_non_exhaustive()
    }
}

impl UpnpLease {
    fn empty() -> Self {
        Self {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            gateway: None,
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            external_port: 0,
        }
    }
}

impl Drop for UpnpLease {
    fn drop(&mut self) {
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        if let Some(gw) = self.gateway.take() {
            let port = self.external_port;
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    let _ = tokio::time::timeout(
                        Duration::from_secs(2),
                        gw.remove_port(igd_next::PortMappingProtocol::UDP, port),
                    )
                    .await;
                });
            }
        }
    }
}

/// Output of a `GATHER_ONCE` Non-Trickle ICE pass.
#[derive(Debug)]
pub struct GatheredIce {
    pub candidates: Vec<Candidate>,
    pub upnp_lease: UpnpLease,
}

/// Encodes an RFC 5389 STUN Binding Request carrying a 96-bit `tx_id`.
#[must_use]
pub fn encode_stun_binding_request(tx_id: [u8; 12]) -> [u8; 20] {
    let mut pkt = [0_u8; 20];
    pkt[0..2].copy_from_slice(&STUN_BINDING_REQUEST.to_be_bytes());
    // Message length = 0 (no attributes).
    pkt[2..4].copy_from_slice(&0_u16.to_be_bytes());
    pkt[4..8].copy_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
    pkt[8..20].copy_from_slice(&tx_id);
    pkt
}

/// Decodes a STUN Binding Success response matching `expected_tx_id`, preferring
/// `XOR-MAPPED-ADDRESS` with fallback to `MAPPED-ADDRESS`.
#[must_use]
pub fn decode_stun_binding_response(pkt: &[u8], expected_tx_id: [u8; 12]) -> Option<SocketAddr> {
    if pkt.len() < 20 {
        return None;
    }
    let msg_type = u16::from_be_bytes([pkt[0], pkt[1]]);
    let msg_len = u16::from_be_bytes([pkt[2], pkt[3]]) as usize;
    let cookie = u32::from_be_bytes([pkt[4], pkt[5], pkt[6], pkt[7]]);
    if msg_type != STUN_BINDING_SUCCESS || cookie != STUN_MAGIC_COOKIE {
        return None;
    }
    if pkt[8..20] != expected_tx_id {
        return None;
    }
    let end = 20_usize.checked_add(msg_len)?.min(pkt.len());
    let mut offset = 20;
    let mut fallback_mapped = None;

    while offset + 4 <= end {
        let attr_type = u16::from_be_bytes([pkt[offset], pkt[offset + 1]]);
        let attr_len = u16::from_be_bytes([pkt[offset + 2], pkt[offset + 3]]) as usize;
        offset += 4;
        if offset + attr_len > end {
            break;
        }
        let val = &pkt[offset..offset + attr_len];
        // STUN attributes are padded to 4-byte boundaries.
        let padded = (attr_len + 3) & !3;
        offset = offset.saturating_add(padded);

        if attr_type == STUN_ATTR_XOR_MAPPED_ADDRESS
            && let Some(addr) = parse_stun_addr(val, true, expected_tx_id)
        {
            return Some(addr);
        }
        if attr_type == STUN_ATTR_MAPPED_ADDRESS && fallback_mapped.is_none() {
            fallback_mapped = parse_stun_addr(val, false, expected_tx_id);
        }
    }

    fallback_mapped
}

fn parse_stun_addr(val: &[u8], xor: bool, tx_id: [u8; 12]) -> Option<SocketAddr> {
    if val.len() < 4 {
        return None;
    }
    let family = val[1];
    let raw_port = u16::from_be_bytes([val[2], val[3]]);
    let port = if xor {
        raw_port ^ (STUN_MAGIC_COOKIE >> 16) as u16
    } else {
        raw_port
    };

    match family {
        0x01 if val.len() >= 8 => {
            let mut ip_bytes = [val[4], val[5], val[6], val[7]];
            if xor {
                let c = STUN_MAGIC_COOKIE.to_be_bytes();
                for i in 0..4 {
                    ip_bytes[i] ^= c[i];
                }
            }
            Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::from(ip_bytes)), port))
        }
        0x02 if val.len() >= 20 => {
            let mut ip_bytes = [0_u8; 16];
            ip_bytes.copy_from_slice(&val[4..20]);
            if xor {
                let c = STUN_MAGIC_COOKIE.to_be_bytes();
                for i in 0..4 {
                    ip_bytes[i] ^= c[i];
                }
                for i in 0..12 {
                    ip_bytes[4 + i] ^= tx_id[i];
                }
            }
            Some(SocketAddr::new(
                IpAddr::V6(std::net::Ipv6Addr::from(ip_bytes)),
                port,
            ))
        }
        _ => None,
    }
}

/// Discovers the machine's primary outbound IPv4 address using a non-sending UDP route probe.
pub async fn discover_local_ipv4() -> Option<Ipv4Addr> {
    for target in ["8.8.8.8:80", "1.1.1.1:80"] {
        if let Ok(probe) = UdpSocket::bind("0.0.0.0:0").await
            && probe.connect(target).await.is_ok()
            && let Ok(local) = probe.local_addr()
            && let IpAddr::V4(ip) = local.ip()
            && !ip.is_unspecified()
        {
            return Some(ip);
        }
    }
    None
}

/// Gathers host, STUN reflexive (`srflx`), and optional Desktop UPnP candidates on `socket`.
pub async fn gather_candidates(
    socket: &UdpSocket,
    stun_servers: &[&str],
    try_upnp: bool,
    budget: Duration,
) -> GatheredIce {
    let local_bound = match socket.local_addr() {
        Ok(addr) => addr,
        Err(_) => {
            return GatheredIce {
                candidates: Vec::new(),
                upnp_lease: UpnpLease::empty(),
            };
        }
    };
    let port = local_bound.port();

    let mut seen: HashSet<SocketAddr> = HashSet::new();
    let mut candidates: Vec<Candidate> = Vec::new();

    // 1. Host candidates (bound IP if explicit, primary outbound LAN IPv4, or loopback).
    let primary_ip = if !local_bound.ip().is_unspecified() {
        local_bound.ip()
    } else if let Some(lan_ip) = discover_local_ipv4().await {
        IpAddr::V4(lan_ip)
    } else {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    };
    let base_addr = SocketAddr::new(primary_ip, port);
    if seen.insert(base_addr)
        && let Ok(cand) = Candidate::host(base_addr, "udp")
    {
        candidates.push(cand);
    }

    // 2. Parallel STUN Binding Requests over the exact same UDP socket used by `str0m`.
    if !stun_servers.is_empty() && !budget.is_zero() {
        let mut pending: Vec<([u8; 12], SocketAddr)> = Vec::new();
        for server in stun_servers {
            let resolve_res =
                tokio::time::timeout(Duration::from_millis(250), lookup_host(*server)).await;
            if let Ok(Ok(addrs)) = resolve_res
                && let Some(target) = addrs.into_iter().find(SocketAddr::is_ipv4)
            {
                let ulid_bytes = Ulid::new().to_bytes();
                let mut tx_id = [0_u8; 12];
                tx_id.copy_from_slice(&ulid_bytes[4..16]);
                let req = encode_stun_binding_request(tx_id);
                if socket.send_to(&req, target).await.is_ok() {
                    pending.push((tx_id, target));
                }
            }
        }

        if !pending.is_empty() {
            let deadline = Instant::now() + budget;
            let mut matched: HashSet<[u8; 12]> = HashSet::new();
            let mut buf = [0_u8; 1500];

            while matched.len() < pending.len() {
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                let remaining = deadline.saturating_duration_since(now);
                match tokio::time::timeout(remaining, socket.recv_from(&mut buf)).await {
                    Ok(Ok((n, _src))) => {
                        for (tx_id, _) in &pending {
                            if matched.contains(tx_id) {
                                continue;
                            }
                            if let Some(srflx_addr) =
                                decode_stun_binding_response(&buf[..n], *tx_id)
                            {
                                matched.insert(*tx_id);
                                if seen.insert(srflx_addr)
                                    && let Ok(cand) =
                                        Candidate::server_reflexive(srflx_addr, base_addr, "udp")
                                {
                                    candidates.push(cand);
                                }
                                break;
                            }
                        }
                    }
                    _ => break,
                }
            }
        }
    }

    // 3. Optional Desktop UPnP UDP mapping (non-blocking best-effort).
    #[cfg_attr(any(target_os = "android", target_os = "ios"), allow(unused_mut))]
    let mut upnp_lease = UpnpLease::empty();
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if try_upnp
        && let IpAddr::V4(lan_v4) = primary_ip
        && !lan_v4.is_loopback()
        && let Ok(Ok(gw)) = tokio::time::timeout(
            Duration::from_millis(1200),
            igd_next::aio::tokio::search_gateway(igd_next::SearchOptions {
                timeout: Some(Duration::from_millis(1000)),
                ..Default::default()
            }),
        )
        .await
        && let Ok(Ok(ext_ip)) =
            tokio::time::timeout(Duration::from_millis(800), gw.get_external_ip()).await
        && let Ok(Ok(())) = tokio::time::timeout(
            Duration::from_millis(800),
            gw.add_port(
                igd_next::PortMappingProtocol::UDP,
                port,
                SocketAddr::new(IpAddr::V4(lan_v4), port),
                3600,
                "Operon P2P",
            ),
        )
        .await
    {
        let ext_addr = SocketAddr::new(ext_ip, port);
        if seen.insert(ext_addr)
            && let Ok(cand) = Candidate::server_reflexive(ext_addr, base_addr, "udp")
        {
            candidates.push(cand);
        }
        upnp_lease.gateway = Some(gw);
        upnp_lease.external_port = port;
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let _ = try_upnp;

    GatheredIce {
        candidates,
        upnp_lease,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_mock_xor_mapped_response(tx_id: [u8; 12], mapped: SocketAddr) -> Vec<u8> {
        let mut resp = vec![0_u8; 20];
        resp[0..2].copy_from_slice(&STUN_BINDING_SUCCESS.to_be_bytes());
        resp[4..8].copy_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
        resp[8..20].copy_from_slice(&tx_id);

        let xor_port = mapped.port() ^ (STUN_MAGIC_COOKIE >> 16) as u16;
        let mut attr = Vec::new();
        match mapped.ip() {
            IpAddr::V4(v4) => {
                attr.extend_from_slice(&STUN_ATTR_XOR_MAPPED_ADDRESS.to_be_bytes());
                attr.extend_from_slice(&8_u16.to_be_bytes());
                attr.push(0);
                attr.push(0x01);
                attr.extend_from_slice(&xor_port.to_be_bytes());
                let c = STUN_MAGIC_COOKIE.to_be_bytes();
                let o = v4.octets();
                for i in 0..4 {
                    attr.push(o[i] ^ c[i]);
                }
            }
            IpAddr::V6(v6) => {
                attr.extend_from_slice(&STUN_ATTR_XOR_MAPPED_ADDRESS.to_be_bytes());
                attr.extend_from_slice(&20_u16.to_be_bytes());
                attr.push(0);
                attr.push(0x02);
                attr.extend_from_slice(&xor_port.to_be_bytes());
                let c = STUN_MAGIC_COOKIE.to_be_bytes();
                let o = v6.octets();
                for i in 0..4 {
                    attr.push(o[i] ^ c[i]);
                }
                for i in 0..12 {
                    attr.push(o[4 + i] ^ tx_id[i]);
                }
            }
        }
        let len = attr.len() as u16;
        resp[2..4].copy_from_slice(&len.to_be_bytes());
        resp.extend_from_slice(&attr);
        resp
    }

    #[test]
    fn stun_encode_and_decode_ipv4_ipv6_and_reject_bad_packets() {
        let tx = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        let req = encode_stun_binding_request(tx);
        assert_eq!(req.len(), 20);
        assert_eq!(&req[8..20], &tx);

        let v4: SocketAddr = "203.0.113.42:54321".parse().unwrap();
        let resp_v4 = build_mock_xor_mapped_response(tx, v4);
        assert_eq!(decode_stun_binding_response(&resp_v4, tx), Some(v4));
        assert!(decode_stun_binding_response(&resp_v4, [9; 12]).is_none());

        let v6: SocketAddr = "[2001:db8::7]:40000".parse().unwrap();
        let resp_v6 = build_mock_xor_mapped_response(tx, v6);
        assert_eq!(decode_stun_binding_response(&resp_v6, tx), Some(v6));

        assert!(decode_stun_binding_response(&[0; 10], tx).is_none());
    }

    #[tokio::test]
    async fn gather_candidates_collects_host_and_srflx_from_loopback_stun() {
        let stun_sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let stun_addr = stun_sock.local_addr().unwrap();
        let expected_srflx: SocketAddr = "198.51.100.77:60123".parse().unwrap();

        tokio::spawn(async move {
            let mut buf = [0_u8; 512];
            if let Ok((n, peer)) = stun_sock.recv_from(&mut buf).await
                && n >= 20
            {
                let mut tx = [0_u8; 12];
                tx.copy_from_slice(&buf[8..20]);
                let resp = build_mock_xor_mapped_response(tx, expected_srflx);
                let _ = stun_sock.send_to(&resp, peer).await;
            }
        });

        let sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let stun_str = stun_addr.to_string();
        let gathered =
            gather_candidates(&sock, &[&stun_str], false, Duration::from_millis(500)).await;
        assert!(gathered.candidates.len() >= 2);
        assert!(
            gathered
                .candidates
                .iter()
                .any(|c| c.addr() == expected_srflx)
        );
    }
}
