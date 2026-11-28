//! 内蔵サーバー（デスクトップアプリから使う）の起動・停止・再起動を確かめる。

use std::time::Duration;

use daily_dashboard::{EXAMPLE_CONFIG, Server, ServerOptions};

fn options(config: &std::path::Path) -> ServerOptions {
    ServerOptions {
        config_path: config.to_path_buf(),
        bind: Some("127.0.0.1:0".into()),
        odpt_key: None,
        odpt_endpoint: "https://api.odpt.org/api/v4".into(),
        google_key: None,
        google_browser_key: None,
    }
}

async fn healthz(addr: std::net::SocketAddr) -> Option<String> {
    let res = reqwest::get(format!("http://{addr}/healthz")).await.ok()?;
    res.text().await.ok()
}

#[tokio::test]
async fn starts_stops_and_restarts_on_same_port() {
    let dir = std::env::temp_dir().join(format!("daily-dashboard-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("config.toml");
    std::fs::write(&config, EXAMPLE_CONFIG).unwrap();

    // 起動
    let server = Server::bind(options(&config)).await.unwrap();
    let addr = server.local_addr();
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let handle = tokio::spawn(server.serve(async {
        let _ = rx.await;
    }));
    assert_eq!(healthz(addr).await.as_deref(), Some("ok"));

    // 停止
    tx.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(10), handle).await.expect("停止が終わらない").unwrap().unwrap();
    assert_eq!(healthz(addr).await, None, "停止後は応答しない");

    // 同じポートで再起動できる（トレイで OFF → ON）
    let mut opts = options(&config);
    opts.bind = Some(addr.to_string());
    let server = Server::bind(opts).await.expect("同じポートで再起動できる");
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let handle = tokio::spawn(server.serve(async {
        let _ = rx.await;
    }));
    assert_eq!(healthz(addr).await.as_deref(), Some("ok"));
    tx.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(10), handle).await.unwrap().unwrap().unwrap();

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn port_in_use_is_reported() {
    let dir = std::env::temp_dir().join(format!("daily-dashboard-test-busy-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("config.toml");
    std::fs::write(&config, EXAMPLE_CONFIG).unwrap();

    let busy = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut opts = options(&config);
    opts.bind = Some(busy.local_addr().unwrap().to_string());
    let err = Server::bind(opts).await.err().expect("使用中のポートでは起動できない");
    assert!(format!("{err:#}").contains("待ち受けできません"), "{err:#}");

    let _ = std::fs::remove_dir_all(&dir);
}
