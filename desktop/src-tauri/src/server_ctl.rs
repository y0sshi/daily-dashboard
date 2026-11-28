//! 内蔵サーバーの起動・停止・再起動と状態。

use std::sync::Mutex;
use std::time::Duration;

use daily_dashboard::{Server, ServerOptions};
use serde::Serialize;
use tauri::{AppHandle, Manager};
use tokio::sync::oneshot;

use crate::{settings, tray};

#[derive(Default)]
pub struct ServerCtl {
    /// 動いているサーバーを止めるための送信口
    shutdown: Mutex<Option<oneshot::Sender<()>>>,
    info: Mutex<ServerInfo>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ServerInfo {
    /// 起動処理中または動作中
    pub running: bool,
    /// 例: "動作中（0.0.0.0:8080）" / "起動できません（…）"
    pub status: String,
    /// この PC で開く URL（動作中のみ）
    pub url: String,
}

pub fn info(app: &AppHandle) -> ServerInfo {
    app.state::<ServerCtl>().info.lock().unwrap().clone()
}

fn set_info(app: &AppHandle, running: bool, status: &str, url: &str) {
    *app.state::<ServerCtl>().info.lock().unwrap() =
        ServerInfo { running, status: status.to_string(), url: url.to_string() };
    tray::set_server_status(app, &format!("サーバー: {status}"));
    tray::set_run_server_checked(app, running);
}

pub fn start(app: &AppHandle) {
    let ctl = app.state::<ServerCtl>();
    if ctl.shutdown.lock().unwrap().is_some() {
        return;
    }
    let s = settings::load(app);
    let config_path = match settings::server_config_path(app, &s) {
        Ok(p) => p,
        Err(e) => {
            set_info(app, false, &format!("起動できません（{e}）"), "");
            return;
        }
    };
    // API キーなどは環境変数から（Windows のユーザー環境変数に設定しておく）
    let mut opts = ServerOptions::from_env();
    opts.config_path = config_path;
    opts.bind = Some(s.server_bind.clone());

    let (tx, rx) = oneshot::channel::<()>();
    *ctl.shutdown.lock().unwrap() = Some(tx);
    set_info(app, true, "起動中…", "");

    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        match Server::bind(opts).await {
            Ok(server) => {
                let addr = server.local_addr();
                let url = settings::load(&app).local_url().to_string();
                set_info(&app, true, &format!("動作中（{addr}）"), &url);
                crate::reload_main(&app);
                let result = server
                    .serve(async {
                        let _ = rx.await;
                    })
                    .await;
                app.state::<ServerCtl>().shutdown.lock().unwrap().take();
                match result {
                    Ok(()) => set_info(&app, false, "停止中", ""),
                    Err(e) => {
                        tracing::error!("サーバーが停止しました: {e:#}");
                        set_info(&app, false, &format!("異常終了（{e:#}）"), "");
                    }
                }
            }
            Err(e) => {
                tracing::error!("サーバーを起動できません: {e:#}");
                app.state::<ServerCtl>().shutdown.lock().unwrap().take();
                set_info(&app, false, &format!("起動できません（{e:#}）"), "");
            }
        }
    });
}

pub fn stop(app: &AppHandle) {
    if let Some(tx) = app.state::<ServerCtl>().shutdown.lock().unwrap().take() {
        let _ = tx.send(());
    }
}

/// 止まるのを待つ（最大 10 秒）
pub async fn wait_stopped(app: &AppHandle) {
    for _ in 0..100 {
        if !info(app).running {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// 設定の変更を反映するため、動いていれば止めてから起動し直す
pub async fn restart(app: &AppHandle) {
    stop(app);
    wait_stopped(app).await;
    start(app);
}

/// 「このPCでサーバーを動かす」の切り替え（設定に保存し、表示先も切り替える）
pub fn set_enabled(app: &AppHandle, on: bool) {
    let mut s = settings::load(app);
    s.run_server = on;
    settings::save(app, &s);
    if on {
        start(app);
    } else {
        stop(app);
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            wait_stopped(&app).await;
            crate::reload_main(&app);
        });
    }
}
