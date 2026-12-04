//! Async ProxyDHCP (UDP 67/4011), TFTP (UDP 69), and dynamic iPXE boot script engine.

pub mod ipxe;
pub mod proxy_dhcp;
pub mod tftp;

use std::sync::Arc;

use negentropy_core::{ApplianceSettings, NegentropyError, TelemetryEvent};
use negentropy_db::Database;
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;

/// Running handles and shutdown trigger for the embedded PXE engine.
pub struct PxeEngineHandle {
    shutdown_tx: watch::Sender<bool>,
    tasks: Vec<JoinHandle<()>>,
    pub bound_dhcp_port: u16,
    pub bound_binl_port: u16,
    pub bound_tftp_port: u16,
}

impl PxeEngineHandle {
    /// Signals all PXE/TFTP tasks to stop and awaits their completion.
    pub async fn stop(self) {
        let _ = self.shutdown_tx.send(true);
        for task in self.tasks {
            let _ = task.await;
        }
    }
}

/// Starts ProxyDHCP (67 + 4011) and TFTP (69) servers using the provided configuration.
pub async fn start_pxe_engine(
    settings: ApplianceSettings,
    db: Database,
    events_tx: broadcast::Sender<TelemetryEvent>,
) -> Result<PxeEngineHandle, NegentropyError> {
    let settings = Arc::new(settings);
    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    let dhcp_socket = proxy_dhcp::bind_udp_broadcast(&settings.bind_ip, settings.proxy_dhcp_port)?;
    let bound_dhcp_port = dhcp_socket.local_addr()?.port();

    let binl_socket =
        proxy_dhcp::bind_udp_broadcast(&settings.bind_ip, settings.proxy_dhcp_binl_port)?;
    let bound_binl_port = binl_socket.local_addr()?.port();

    let tftp_socket = tftp::bind_tftp_socket(&settings.bind_ip, settings.tftp_port)?;
    let bound_tftp_port = tftp_socket.local_addr()?.port();

    let tasks = vec![
        tokio::spawn(proxy_dhcp::run_proxy_dhcp_loop(
            dhcp_socket,
            false,
            settings.clone(),
            db.clone(),
            events_tx.clone(),
            shutdown_rx.clone(),
        )),
        tokio::spawn(proxy_dhcp::run_proxy_dhcp_loop(
            binl_socket,
            true,
            settings.clone(),
            db,
            events_tx.clone(),
            shutdown_rx.clone(),
        )),
        tokio::spawn(tftp::run_tftp_loop(
            tftp_socket,
            settings,
            events_tx,
            shutdown_rx,
        )),
    ];

    Ok(PxeEngineHandle {
        shutdown_tx,
        tasks,
        bound_dhcp_port,
        bound_binl_port,
        bound_tftp_port,
    })
}
