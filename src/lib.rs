use log::{error, info, warn};
use socket2::{Domain, Socket, Type};
use std::net::SocketAddr;
use tokio::net::{TcpListener, TcpStream};

pub mod config;
use config::Config;

pub async fn handle_connection(
    mut client: TcpStream,
    remote_addr: SocketAddr,
) -> std::io::Result<()> {
    let client_addr = client.peer_addr()?;
    info!("New connection from {} -> {}", client_addr, remote_addr);

    let mut server = TcpStream::connect(remote_addr).await?;
    server.set_nodelay(true)?;

    match tokio::io::copy_bidirectional(&mut client, &mut server).await {
        Ok((n1, n2)) => {
            info!(
                "Connection closed: {}. Up: {} bytes, Down: {} bytes",
                client_addr, n1, n2
            );
        }
        Err(e) => {
            error!("Connection error for {}: {}", client_addr, e);
        }
    }

    Ok(())
}

pub fn create_dual_stack_listener(bind: SocketAddr) -> std::io::Result<TcpListener> {
    let domain = if bind.is_ipv4() {
        Domain::IPV4
    } else {
        Domain::IPV6
    };

    let socket = Socket::new(domain, Type::STREAM, None)?;

    if bind.is_ipv6() {
        socket.set_only_v6(false)?;
    }

    #[cfg(unix)]
    {
        socket.set_reuse_address(true)?;
        #[cfg(target_os = "linux")]
        socket.set_reuse_port(true)?;
    }

    socket.set_nonblocking(true)?;
    socket.bind(&bind.into())?;
    socket.listen(1024)?;

    TcpListener::from_std(socket.into())
}

pub async fn run_forwarder(cfg: &Config) -> std::io::Result<()> {
    let listener = create_dual_stack_listener(cfg.local)?;
    info!("Listening on {} -> {}", cfg.local, cfg.remote);

    if !cfg.allow_nets.is_empty() {
        info!("Allow list: {:?}", cfg.allow_nets);
    }
    if !cfg.deny_nets.is_empty() {
        info!("Deny list: {:?}", cfg.deny_nets);
    }

    loop {
        let (client, peer_addr) = listener.accept().await?;

        if !config::check_acl(peer_addr.ip(), &cfg.allow_nets, &cfg.deny_nets) {
            warn!("Connection from {} rejected by ACL", peer_addr.ip());
            drop(client);
            continue;
        }

        client.set_nodelay(true)?;
        let remote = cfg.remote;

        tokio::spawn(async move {
            if let Err(e) = handle_connection(client, remote).await {
                error!("Failed to handle {}: {}", peer_addr, e);
            }
        });
    }
}
