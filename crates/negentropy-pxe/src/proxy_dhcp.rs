//! Async ProxyDHCP server (UDP ports 67 and 4011) built on tokio + dhcproto.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;

use chrono::Utc;
use dhcproto::v4::{
    Decodable, Decoder, DhcpOption, Encodable, Encoder, Message, MessageType, Opcode,
    OptionCode,
};
use negentropy_core::{ApplianceSettings, NegentropyError, NodeBootStage, TelemetryEvent};
use negentropy_db::Database;
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::UdpSocket;
use tokio::sync::{broadcast, watch};
use tracing::{debug, warn};

/// Client architecture codes from DHCP Option 93 (RFC 4578).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PxeArch {
    BiosX86,
    EfiX86_64,
    EfiArm64,
    Unknown(u16),
}

impl PxeArch {
    pub fn from_code(code: u16) -> Self {
        match code {
            0 => Self::BiosX86,
            7 | 9 => Self::EfiX86_64,
            11 => Self::EfiArm64,
            other => Self::Unknown(other),
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::BiosX86 => "i386-pc".to_string(),
            Self::EfiX86_64 => "x86_64-efi".to_string(),
            Self::EfiArm64 => "arm64-efi".to_string(),
            Self::Unknown(c) => format!("arch-{c}"),
        }
    }

    pub fn ipxe_bootfile(self) -> &'static str {
        match self {
            Self::BiosX86 => "undionly.kpxe",
            Self::EfiArm64 => "ipxe-arm64.efi",
            Self::EfiX86_64 | Self::Unknown(_) => "ipxe.efi",
        }
    }
}

/// Binds a broadcast-enabled UDP socket with `SO_REUSEADDR`.
pub fn bind_udp_broadcast(bind_ip: &str, port: u16) -> Result<UdpSocket, NegentropyError> {
    let ip: Ipv4Addr = bind_ip
        .parse()
        .map_err(|e| NegentropyError::Network(format!("invalid bind IP '{bind_ip}': {e}")))?;
    let addr = SocketAddr::V4(SocketAddrV4::new(ip, port));

    let sock = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))
        .map_err(|e| NegentropyError::Network(format!("socket create failed: {e}")))?;
    sock.set_reuse_address(true)
        .map_err(|e| NegentropyError::Network(format!("SO_REUSEADDR failed: {e}")))?;
    sock.set_broadcast(true)
        .map_err(|e| NegentropyError::Network(format!("SO_BROADCAST failed: {e}")))?;
    sock.set_nonblocking(true)
        .map_err(|e| NegentropyError::Network(format!("set_nonblocking failed: {e}")))?;
    sock.bind(&addr.into())
        .map_err(|e| NegentropyError::Network(format!("bind {addr} failed: {e}")))?;

    UdpSocket::from_std(sock.into())
        .map_err(|e| NegentropyError::Network(format!("tokio UdpSocket wrap failed: {e}")))
}

/// Runs the ProxyDHCP receive/respond loop until `shutdown_rx` becomes true.
pub async fn run_proxy_dhcp_loop(
    socket: UdpSocket,
    is_binl_port: bool,
    settings: Arc<ApplianceSettings>,
    db: Database,
    events_tx: broadcast::Sender<TelemetryEvent>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let mut buf = vec![0u8; 4096];
    loop {
        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    break;
                }
            }
            recv_res = socket.recv_from(&mut buf) => {
                let (len, peer) = match recv_res {
                    Ok(v) => v,
                    Err(e) => {
                        warn!(error = %e, "ProxyDHCP recv_from failed");
                        continue;
                    }
                };

                let Ok(req) = Message::decode(&mut Decoder::new(&buf[..len])) else {
                    continue;
                };

                if let Some((reply, meta)) = build_proxy_reply(&req, &settings, is_binl_port) {
                    let mut out = Vec::with_capacity(512);
                    if let Err(e) = reply.encode(&mut Encoder::new(&mut out)) {
                        warn!(error = %e, "failed to encode ProxyDHCP reply");
                        continue;
                    }

                    let dest = choose_reply_target(&req, peer);
                    if let Err(e) = socket.send_to(&out, dest).await {
                        warn!(error = %e, %dest, "ProxyDHCP send_to failed");
                        continue;
                    }

                    let stage = if meta.is_ipxe_client {
                        NodeBootStage::IpxeChainloaded
                    } else {
                        NodeBootStage::Discovered
                    };

                    let peer_ip = peer.ip().to_string();
                    let _ = db
                        .record_node_seen(&meta.mac_str, &meta.arch_label, Some(&peer_ip), stage)
                        .await;

                    let _ = events_tx.send(TelemetryEvent::PxePacket {
                        source_ip: peer_ip,
                        mac_address: meta.mac_str,
                        arch: meta.arch_label,
                        message_type: meta.req_type,
                        action: meta.action_desc,
                        timestamp: Utc::now(),
                    });
                }
            }
        }
    }
}

#[derive(Debug)]
pub struct ProxyReplyMeta {
    pub mac_str: String,
    pub arch_label: String,
    pub req_type: String,
    pub action_desc: String,
    pub is_ipxe_client: bool,
}

/// Evaluates an incoming DHCPv4 request and constructs a ProxyDHCP Offer/Ack when applicable.
///
/// Never assigns an IP address (`yiaddr` remains `0.0.0.0`) so it coexists cleanly with any
/// existing router DHCP server.
pub fn build_proxy_reply(
    req: &Message,
    settings: &ApplianceSettings,
    is_binl_port: bool,
) -> Option<(Message, ProxyReplyMeta)> {
    if req.opcode() != Opcode::BootRequest {
        return None;
    }

    let msg_type = match req.opts().get(OptionCode::MessageType)? {
        DhcpOption::MessageType(t) => *t,
        _ => return None,
    };

    if !matches!(msg_type, MessageType::Discover | MessageType::Request) {
        return None;
    }

    let vendor_class = match req.opts().get(OptionCode::ClassIdentifier) {
        Some(DhcpOption::ClassIdentifier(bytes)) => String::from_utf8_lossy(bytes).into_owned(),
        _ => String::new(),
    };

    let user_class = match req.opts().get(OptionCode::UserClass) {
        Some(DhcpOption::UserClass(bytes)) => String::from_utf8_lossy(bytes).into_owned(),
        _ => String::new(),
    };

    let is_ipxe_client = user_class.contains("iPXE");
    let is_pxe_client = vendor_class.starts_with("PXEClient");
    if !is_pxe_client && !is_ipxe_client {
        return None;
    }

    // Standard port 67 responds to DISCOVER with OFFER (ProxyDHCP mode).
    // BINL port 4011 (or direct REQUEST to server) responds to REQUEST with ACK.
    let reply_type = match (msg_type, is_binl_port) {
        (MessageType::Discover, false) => MessageType::Offer,
        (MessageType::Request, true) => MessageType::Ack,
        (MessageType::Request, false) => {
            // If client didn't use port 4011 (e.g., iPXE standard DHCPREQUEST), still answer ACK
            // only if it specifically asks for bootfile or is already iPXE.
            if !is_ipxe_client {
                return None;
            }
            MessageType::Ack
        }
        _ => return None,
    };

    let arch = extract_arch(req);
    let server_ip: Ipv4Addr = settings.advertise_ip.parse().ok()?;

    let bootfile = if is_ipxe_client {
        format!(
            "http://{}:{}/ipxe/boot.ipxe?mac=${{net0/mac}}&arch=${{buildarch}}",
            settings.advertise_ip, settings.http_port
        )
    } else {
        arch.ipxe_bootfile().to_string()
    };

    let mac_bytes = req.chaddr();
    let mac_str = mac_bytes
        .iter()
        .take(6)
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(":");

    let mut reply = Message::default();
    reply
        .set_opcode(Opcode::BootReply)
        .set_htype(req.htype())
        .set_xid(req.xid())
        .set_secs(0)
        .set_flags(req.flags())
        .set_ciaddr(Ipv4Addr::UNSPECIFIED)
        .set_yiaddr(Ipv4Addr::UNSPECIFIED)
        .set_siaddr(server_ip)
        .set_giaddr(req.giaddr())
        .set_chaddr(mac_bytes)
        .set_fname(bootfile.as_bytes());

    reply
        .opts_mut()
        .insert(DhcpOption::MessageType(reply_type));
    reply
        .opts_mut()
        .insert(DhcpOption::ServerIdentifier(server_ip));
    reply
        .opts_mut()
        .insert(DhcpOption::ClassIdentifier(b"PXEClient".to_vec()));
    reply
        .opts_mut()
        .insert(DhcpOption::BootfileName(bootfile.as_bytes().to_vec()));

    let action_desc = format!("{reply_type:?} -> {bootfile}");
    debug!(%mac_str, %action_desc, "Prepared ProxyDHCP reply");

    Some((
        reply,
        ProxyReplyMeta {
            mac_str,
            arch_label: arch.label(),
            req_type: format!("{msg_type:?}"),
            action_desc,
            is_ipxe_client,
        },
    ))
}

fn extract_arch(req: &Message) -> PxeArch {
    match req.opts().get(OptionCode::ClientSystemArchitecture) {
        Some(DhcpOption::ClientSystemArchitecture(arch)) => {
            // Inspect raw or known arch enum via debug/representation if needed
            let code = u16::from(*arch);
            PxeArch::from_code(code)
        }
        Some(DhcpOption::Unknown(opt)) if opt.data().len() >= 2 => {
            let code = u16::from_be_bytes([opt.data()[0], opt.data()[1]]);
            PxeArch::from_code(code)
        }
        _ => PxeArch::EfiX86_64,
    }
}

fn choose_reply_target(req: &Message, peer: SocketAddr) -> SocketAddr {
    if !req.ciaddr().is_unspecified() {
        return SocketAddr::V4(SocketAddrV4::new(req.ciaddr(), peer.port().max(68)));
    }
    if req.flags().broadcast() || peer.ip() == Ipv4Addr::UNSPECIFIED {
        SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, 68))
    } else {
        peer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_pxe_discover(is_ipxe: bool) -> Message {
        let mut msg = Message::default();
        msg.set_opcode(Opcode::BootRequest)
            .set_xid(0xdead_beef)
            .set_chaddr(&[0x52, 0x54, 0x00, 0x12, 0x34, 0x56]);
        msg.opts_mut()
            .insert(DhcpOption::MessageType(MessageType::Discover));
        msg.opts_mut().insert(DhcpOption::ClassIdentifier(
            b"PXEClient:Arch:00007:UNDI:003016".to_vec(),
        ));
        if is_ipxe {
            msg.opts_mut()
                .insert(DhcpOption::UserClass(b"iPXE".to_vec()));
        }
        msg
    }

    #[test]
    fn proxy_dhcp_offers_ipxe_efi_then_http_script() {
        let settings = ApplianceSettings {
            advertise_ip: "192.168.10.2".to_string(),
            http_port: 8080,
            ..ApplianceSettings::default()
        };

        let pxe_disc = sample_pxe_discover(false);
        let (offer, meta) =
            build_proxy_reply(&pxe_disc, &settings, false).expect("should reply to PXEClient");
        assert_eq!(offer.yiaddr(), Ipv4Addr::UNSPECIFIED);
        assert_eq!(offer.siaddr(), Ipv4Addr::new(192, 168, 10, 2));
        assert!(!meta.is_ipxe_client);
        assert!(String::from_utf8_lossy(offer.fname().unwrap_or_default()).contains("ipxe.efi"));

        let ipxe_disc = sample_pxe_discover(true);
        let (offer2, meta2) =
            build_proxy_reply(&ipxe_disc, &settings, false).expect("should reply to iPXE");
        assert!(meta2.is_ipxe_client);
        assert!(
            String::from_utf8_lossy(offer2.fname().unwrap_or_default())
                .contains("http://192.168.10.2:8080/ipxe/boot.ipxe")
        );
    }
}
