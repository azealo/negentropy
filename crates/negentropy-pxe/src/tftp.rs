//! Async TFTP server (RFC 1350 + RFC 2347/2348 blksize & tsize) serving iPXE bootloaders.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use negentropy_core::{ApplianceSettings, NegentropyError, TelemetryEvent};
use tokio::net::UdpSocket;
use tokio::sync::{broadcast, watch};
use tracing::{debug, warn};

const OP_RRQ: u16 = 1;
const OP_DATA: u16 = 3;
const OP_ACK: u16 = 4;
const OP_ERROR: u16 = 5;
const OP_OACK: u16 = 6;

const DEFAULT_BLKSIZE: usize = 512;
const MAX_BLKSIZE: usize = 1468;

/// Binds the TFTP UDP listener socket.
pub fn bind_tftp_socket(bind_ip: &str, port: u16) -> Result<UdpSocket, NegentropyError> {
    let ip: Ipv4Addr = bind_ip
        .parse()
        .map_err(|e| NegentropyError::Network(format!("invalid bind IP '{bind_ip}': {e}")))?;
    let addr = SocketAddr::V4(SocketAddrV4::new(ip, port));
    let std_sock = std::net::UdpSocket::bind(addr)
        .map_err(|e| NegentropyError::Network(format!("TFTP bind {addr} failed: {e}")))?;
    std_sock
        .set_nonblocking(true)
        .map_err(|e| NegentropyError::Network(format!("TFTP nonblocking failed: {e}")))?;
    UdpSocket::from_std(std_sock)
        .map_err(|e| NegentropyError::Network(format!("TFTP tokio wrap failed: {e}")))
}

/// Runs the TFTP server loop until `shutdown_rx` signals shutdown.
pub async fn run_tftp_loop(
    socket: UdpSocket,
    settings: Arc<ApplianceSettings>,
    events_tx: broadcast::Sender<TelemetryEvent>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let mut buf = [0u8; 1024];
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
                        warn!(error = %e, "TFTP recv_from failed");
                        continue;
                    }
                };
                if len < 4 {
                    continue;
                }
                let opcode = u16::from_be_bytes([buf[0], buf[1]]);
                if opcode != OP_RRQ {
                    continue;
                }

                let Ok(rrq) = parse_rrq(&buf[2..len]) else {
                    continue;
                };

                let settings_cloned = settings.clone();
                let events_cloned = events_tx.clone();
                tokio::spawn(async move {
                    if let Err(e) = handle_rrq(peer, rrq, &settings_cloned, &events_cloned).await {
                        warn!(%peer, error = %e, "TFTP transfer failed");
                    }
                });
            }
        }
    }
}

#[derive(Debug)]
struct TftpRrq {
    filename: String,
    blksize: usize,
    has_blksize_opt: bool,
    has_tsize_opt: bool,
}

fn parse_rrq(payload: &[u8]) -> Result<TftpRrq, NegentropyError> {
    let parts: Vec<&[u8]> = payload.split(|b| *b == 0).collect();
    if parts.len() < 2 {
        return Err(NegentropyError::Network("malformed TFTP RRQ".to_string()));
    }
    let filename = String::from_utf8_lossy(parts[0]).trim_start_matches('/').to_string();
    let _mode = String::from_utf8_lossy(parts[1]);

    let mut blksize = DEFAULT_BLKSIZE;
    let mut has_blksize_opt = false;
    let mut has_tsize_opt = false;

    let mut idx = 2;
    while idx + 1 < parts.len() {
        let key = String::from_utf8_lossy(parts[idx]).to_ascii_lowercase();
        let val = String::from_utf8_lossy(parts[idx + 1]);
        match key.as_str() {
            "blksize" => {
                if let Ok(parsed) = val.parse::<usize>() {
                    blksize = parsed.clamp(8, MAX_BLKSIZE);
                    has_blksize_opt = true;
                }
            }
            "tsize" => {
                has_tsize_opt = true;
            }
            _ => {}
        }
        idx += 2;
    }

    Ok(TftpRrq {
        filename,
        blksize,
        has_blksize_opt,
        has_tsize_opt,
    })
}

/// Resolves a TFTP asset path safely without directory traversal.
pub fn resolve_tftp_asset(assets_dir: &str, filename: &str) -> Option<PathBuf> {
    let clean = Path::new(filename);
    if clean.is_absolute()
        || clean
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir))
    {
        return None;
    }

    let base = Path::new(assets_dir);
    let direct = base.join(clean);
    if direct.is_file() {
        return Some(direct);
    }

    // Nix's `ipxe` package places binaries directly or under share/ipxe; check basename fallback.
    if let Some(file_name) = clean.file_name() {
        let alt = base.join("share").join("ipxe").join(file_name);
        if alt.is_file() {
            return Some(alt);
        }
    }
    None
}

async fn handle_rrq(
    peer: SocketAddr,
    rrq: TftpRrq,
    settings: &ApplianceSettings,
    events_tx: &broadcast::Sender<TelemetryEvent>,
) -> Result<(), NegentropyError> {
    let sock = UdpSocket::bind("0.0.0.0:0").await?;
    sock.connect(peer).await?;

    let Some(asset_path) = resolve_tftp_asset(&settings.ipxe_assets_dir, &rrq.filename) else {
        send_tftp_error(&sock, 1, "File not found").await?;
        return Err(NegentropyError::NotFound(format!(
            "TFTP asset '{}' not found in '{}'",
            rrq.filename, settings.ipxe_assets_dir
        )));
    };

    let data = tokio::fs::read(&asset_path).await?;
    debug!(%peer, filename = %rrq.filename, size = data.len(), "Starting TFTP transfer");

    if rrq.has_blksize_opt || rrq.has_tsize_opt {
        let mut oack = Vec::new();
        oack.extend_from_slice(&OP_OACK.to_be_bytes());
        if rrq.has_blksize_opt {
            oack.extend_from_slice(b"blksize\0");
            oack.extend_from_slice(rrq.blksize.to_string().as_bytes());
            oack.push(0);
        }
        if rrq.has_tsize_opt {
            oack.extend_from_slice(b"tsize\0");
            oack.extend_from_slice(data.len().to_string().as_bytes());
            oack.push(0);
        }
        send_and_wait_ack(&sock, &oack, 0).await?;
    }

    let mut block_num: u16 = 1;
    let mut offset: usize = 0;
    loop {
        let end = (offset + rrq.blksize).min(data.len());
        let chunk = &data[offset..end];

        let mut pkt = Vec::with_capacity(4 + chunk.len());
        pkt.extend_from_slice(&OP_DATA.to_be_bytes());
        pkt.extend_from_slice(&block_num.to_be_bytes());
        pkt.extend_from_slice(chunk);

        send_and_wait_ack(&sock, &pkt, block_num).await?;
        offset = end;

        if chunk.len() < rrq.blksize {
            break;
        }
        block_num = block_num.wrapping_add(1);
    }

    let _ = events_tx.send(TelemetryEvent::TftpTransfer {
        peer: peer.ip().to_string(),
        filename: rrq.filename,
        bytes_sent: data.len() as u64,
        completed: true,
        timestamp: Utc::now(),
    });
    Ok(())
}

async fn send_and_wait_ack(
    sock: &UdpSocket,
    packet: &[u8],
    expected_block: u16,
) -> Result<(), NegentropyError> {
    let mut ack_buf = [0u8; 64];
    for _attempt in 0..5 {
        sock.send(packet).await?;
        let res = tokio::time::timeout(Duration::from_secs(2), sock.recv(&mut ack_buf)).await;
        if let Ok(Ok(n)) = res {
            if n >= 4 {
                let op = u16::from_be_bytes([ack_buf[0], ack_buf[1]]);
                let blk = u16::from_be_bytes([ack_buf[2], ack_buf[3]]);
                if op == OP_ACK && blk == expected_block {
                    return Ok(());
                }
                if op == OP_ERROR {
                    return Err(NegentropyError::Network("client aborted TFTP transfer".into()));
                }
            }
        }
    }
    Err(NegentropyError::Network(format!(
        "TFTP ACK timeout for block {expected_block}"
    )))
}

async fn send_tftp_error(sock: &UdpSocket, code: u16, msg: &str) -> Result<(), NegentropyError> {
    let mut pkt = Vec::with_capacity(5 + msg.len());
    pkt.extend_from_slice(&OP_ERROR.to_be_bytes());
    pkt.extend_from_slice(&code.to_be_bytes());
    pkt.extend_from_slice(msg.as_bytes());
    pkt.push(0);
    let _ = sock.send(&pkt).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn tftp_transfers_file_with_blksize_negotiation() {
        let tmp = std::env::temp_dir().join(format!("negentropy-tftp-{}", uuid_suffix()));
        tokio::fs::create_dir_all(&tmp).await.unwrap();
        let payload = vec![0x42u8; 2048];
        tokio::fs::write(tmp.join("ipxe.efi"), &payload)
            .await
            .unwrap();

        let settings = Arc::new(ApplianceSettings {
            bind_ip: "127.0.0.1".to_string(),
            tftp_port: 0,
            ipxe_assets_dir: tmp.to_string_lossy().into_owned(),
            ..ApplianceSettings::default()
        });

        let sock = bind_tftp_socket("127.0.0.1", 0).unwrap();
        let server_addr = sock.local_addr().unwrap();
        let (tx, _rx) = broadcast::channel(16);
        let (sd_tx, sd_rx) = watch::channel(false);

        let srv = tokio::spawn(run_tftp_loop(sock, settings, tx, sd_rx));

        let client = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let mut rrq = Vec::new();
        rrq.extend_from_slice(&OP_RRQ.to_be_bytes());
        rrq.extend_from_slice(b"ipxe.efi\0octet\0blksize\x001024\0");
        client.send_to(&rrq, server_addr).await.unwrap();

        let mut buf = [0u8; 2048];
        let (_n, xfer_peer) = client.recv_from(&mut buf).await.unwrap();
        assert_eq!(u16::from_be_bytes([buf[0], buf[1]]), OP_OACK);

        // ACK block 0 for OACK
        client
            .send_to(&[0, 4, 0, 0], xfer_peer)
            .await
            .unwrap();

        let mut received = Vec::new();
        loop {
            let (n, _) = client.recv_from(&mut buf).await.unwrap();
            assert_eq!(u16::from_be_bytes([buf[0], buf[1]]), OP_DATA);
            let blk = &buf[2..4];
            received.extend_from_slice(&buf[4..n]);
            client
                .send_to(&[0, 4, blk[0], blk[1]], xfer_peer)
                .await
                .unwrap();
            if n - 4 < 1024 {
                break;
            }
        }

        assert_eq!(received, payload);
        let _ = sd_tx.send(true);
        let _ = srv.await;
        let _ = tokio::fs::remove_dir_all(&tmp).await;
    }

    fn uuid_suffix() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    }
}
