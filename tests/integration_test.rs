use forward::config::{check_acl, Config};
use forward::{create_dual_stack_listener, handle_connection};
use std::net::SocketAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{timeout, Duration};

// 启动一个 echo server，返回监听的地址
async fn start_echo_server() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let (mut rx, mut tx) = socket.split();
                let _ = tokio::io::copy(&mut rx, &mut tx).await;
            });
        }
    });

    addr
}

// 启动 forwarder，返回监听的地址
async fn start_forwarder(cfg: &Config) -> SocketAddr {
    let bind_addr = cfg.local;
    let listener = create_dual_stack_listener(bind_addr).unwrap();
    let addr = listener.local_addr().unwrap();
    let remote = cfg.remote;
    let allow = cfg.allow_nets.clone();
    let deny = cfg.deny_nets.clone();

    tokio::spawn(async move {
        loop {
            let (client, peer_addr) = listener.accept().await.unwrap();

            if !check_acl(peer_addr.ip(), &allow, &deny) {
                drop(client);
                continue;
            }

            client.set_nodelay(true).unwrap();
            tokio::spawn(async move {
                if let Err(e) = handle_connection(client, remote).await {
                    eprintln!("Forward error for {}: {}", peer_addr, e);
                }
            });
        }
    });

    addr
}

async fn test_echo_via(addr: SocketAddr) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.set_nodelay(true).unwrap();

    let msg = b"Hello, forwarder!";
    stream.write_all(msg).await.unwrap();

    let mut buf = vec![0u8; msg.len()];
    let n = timeout(Duration::from_secs(5), stream.read_exact(&mut buf))
        .await
        .expect("timeout")
        .expect("read error");

    assert_eq!(n, msg.len());
    assert_eq!(&buf, msg);
}

fn make_config(remote: SocketAddr) -> Config {
    Config {
        local: "[::]:0".parse().unwrap(),
        remote,
        allow_nets: vec![],
        deny_nets: vec![],
    }
}

#[tokio::test]
async fn test_ipv4_client_to_ipv4_server() {
    let echo_addr = start_echo_server().await;
    let cfg = make_config(echo_addr);
    let fwd_addr = start_forwarder(&cfg).await;

    let ipv4_addr = SocketAddr::new("127.0.0.1".parse().unwrap(), fwd_addr.port());
    test_echo_via(ipv4_addr).await;
}

#[tokio::test]
async fn test_ipv6_client_to_ipv4_server() {
    let echo_addr = start_echo_server().await;
    let cfg = make_config(echo_addr);
    let fwd_addr = start_forwarder(&cfg).await;

    test_echo_via(fwd_addr).await;
}

#[tokio::test]
async fn test_large_data_transfer() {
    let echo_addr = start_echo_server().await;
    let cfg = make_config(echo_addr);
    let fwd_addr = start_forwarder(&cfg).await;

    let mut stream = TcpStream::connect(fwd_addr).await.unwrap();

    let data = vec![0xABu8; 1024 * 1024]; // 1MB
    stream.write_all(&data).await.unwrap();
    stream.shutdown().await.unwrap();

    let mut received = Vec::new();
    let n = timeout(Duration::from_secs(10), stream.read_to_end(&mut received))
        .await
        .expect("timeout")
        .expect("read error");

    assert_eq!(n, data.len());
    assert_eq!(received, data);
}

#[tokio::test]
async fn test_multiple_concurrent_connections() {
    let echo_addr = start_echo_server().await;
    let cfg = make_config(echo_addr);
    let fwd_addr = start_forwarder(&cfg).await;

    let mut handles = vec![];
    for i in 0..10 {
        let addr = fwd_addr;
        handles.push(tokio::spawn(async move {
            let mut stream = TcpStream::connect(addr).await.unwrap();
            let msg = format!("conn-{}", i);
            stream.write_all(msg.as_bytes()).await.unwrap();

            let mut buf = vec![0u8; msg.len()];
            stream.read_exact(&mut buf).await.unwrap();
            assert_eq!(String::from_utf8(buf).unwrap(), msg);
        }));
    }

    for h in handles {
        h.await.unwrap();
    }
}

#[tokio::test]
async fn test_allow_list_blocks_unlisted_ip() {
    let echo_addr = start_echo_server().await;
    let mut cfg = make_config(echo_addr);
    // 只允许一个不存在的 IP
    cfg.allow_nets = vec!["192.0.2.1/32".parse().unwrap()];
    let fwd_addr = start_forwarder(&cfg).await;

    let mut stream = TcpStream::connect(fwd_addr).await.unwrap();
    stream.write_all(b"test").await.unwrap();

    // 由于 ACL 拒绝，连接会被静默丢弃，这里 read 应该超时或返回 0
    let mut buf = [0u8; 4];
    let res = timeout(Duration::from_millis(300), stream.read(&mut buf)).await;
    // 可能超时，也可能读到 0（对端已关闭/未发送数据）
    assert!(
        res.is_err() || res.unwrap().unwrap_or(0) == 0,
        "Expected connection to be blocked by allow-list"
    );
}

#[tokio::test]
async fn test_deny_list_blocks_ip() {
    let echo_addr = start_echo_server().await;
    let mut cfg = make_config(echo_addr);
    // 拒绝本地回环
    cfg.deny_nets = vec!["127.0.0.1/32".parse().unwrap()];
    let fwd_addr = start_forwarder(&cfg).await;

    let ipv4_addr = SocketAddr::new("127.0.0.1".parse().unwrap(), fwd_addr.port());
    let mut stream = TcpStream::connect(ipv4_addr).await.unwrap();
    stream.write_all(b"test").await.unwrap();

    let mut buf = [0u8; 4];
    let res = timeout(Duration::from_millis(300), stream.read(&mut buf)).await;
    assert!(
        res.is_err() || res.unwrap().unwrap_or(0) == 0,
        "Expected connection to be blocked by deny-list"
    );
}

#[tokio::test]
async fn test_allow_list_with_cidr_allows_matching_ip() {
    let echo_addr = start_echo_server().await;
    let mut cfg = make_config(echo_addr);
    // 允许 127.0.0.0/8
    cfg.allow_nets = vec!["127.0.0.0/8".parse().unwrap()];
    let fwd_addr = start_forwarder(&cfg).await;

    let ipv4_addr = SocketAddr::new("127.0.0.1".parse().unwrap(), fwd_addr.port());
    test_echo_via(ipv4_addr).await;
}
