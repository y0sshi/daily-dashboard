//! 朝ダッシュボードのデスクトップ版。
//! - サーバー（リポジトリ直下のライブラリ）を内蔵し、起動・停止できる
//! - tailscale serve で tailnet に HTTPS 公開するかを切り替えられる
//! - サーバーを動かさない場合は、設定した URL（NAS など）を表示するだけのビューアになる
//! - よく使う操作はタスクトレイ、細かい設定は「設定」ウィンドウ（アプリ同梱の画面）
//!
//! ダッシュボードのウィンドウは HTTP のページを表示するので、そちらからはコマンドを呼べないようにしている
//! （各コマンドは「設定」ウィンドウからの呼び出しか確かめる）。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod server_ctl;
mod settings;
mod tailnet;
mod tray;

use std::fs;
use std::sync::Mutex;

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

pub const MAIN: &str = "main";
pub const SETTINGS_WINDOW: &str = "settings";
/// 自動起動時はトレイに格納した状態で始める
const MINIMIZED_ARG: &str = "--minimized";
/// 起動時に設定ウィンドウを開く（ショートカット用）
const SETTINGS_ARG: &str = "--settings";

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

pub fn toggle_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        if w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false) {
            let _ = w.hide();
        } else {
            show_main(app);
        }
    }
}

pub fn reload_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.navigate(settings::dashboard_url(app));
    }
}

/// 「設定」ウィンドウを開く（開いていれば前に出す）
pub fn open_settings_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(SETTINGS_WINDOW) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let result = WebviewWindowBuilder::new(app, SETTINGS_WINDOW, WebviewUrl::App("settings.html".into()))
        .title("朝ダッシュボード — 設定")
        .inner_size(560.0, 780.0)
        .min_inner_size(420.0, 480.0)
        .build();
    if let Err(e) = result {
        tracing::error!("設定ウィンドウを開けません: {e}");
    }
}

/// サーバーのログを %APPDATA%\local.dailydash.app\server.log に書く（起動ごとに作り直す）
fn init_logging(app: &AppHandle) {
    let Some(path) = settings::log_path(app) else { return };
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(file) = fs::File::create(&path) {
        let _ = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(tracing_subscriber::filter::LevelFilter::INFO)
            .with_writer(Mutex::new(file))
            .try_init();
    }
}

fn main() {
    tauri::Builder::default()
        // 2 回目の起動では既存のウィンドウを前に出す
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if args.iter().any(|a| a == SETTINGS_ARG) {
                open_settings_window(app);
            } else {
                show_main(app);
            }
        }))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec![MINIMIZED_ARG])))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(server_ctl::ServerCtl::default())
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::get_tailnet,
            commands::set_tailnet,
            commands::set_run_server,
            commands::restart_server,
            commands::save_settings,
            commands::pick_config_file,
            commands::set_autostart,
            commands::open_file,
            commands::open_url,
            commands::log_tail,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            init_logging(&handle);
            // 初回起動時に設定ファイルを作っておく
            if settings::settings_path(&handle).is_some_and(|p| !p.exists()) {
                settings::save(&handle, &settings::Settings::default());
            }
            let s = settings::load(&handle);
            let start_hidden = std::env::args().any(|a| a == MINIMIZED_ARG);

            WebviewWindowBuilder::new(app, MAIN, WebviewUrl::External(settings::dashboard_url(&handle)))
                .title("朝ダッシュボード")
                .inner_size(s.width, s.height)
                .min_inner_size(360.0, 480.0)
                .always_on_top(s.always_on_top)
                .visible(!start_hidden)
                .build()?;

            tray::build(app)?;

            if s.run_server {
                server_ctl::start(&handle);
            }
            if std::env::args().any(|a| a == SETTINGS_ARG) {
                open_settings_window(&handle);
            }
            // tailscale serve の設定は tailscale 側に残るので、起動時に状態を読み直す
            let h = handle.clone();
            tauri::async_runtime::spawn_blocking(move || {
                tray::refresh_tailnet(&h);
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            // ダッシュボードは ✕ で終了せずトレイに格納する（設定ウィンドウは普通に閉じる）
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == MAIN {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("アプリの起動に失敗しました");
}
