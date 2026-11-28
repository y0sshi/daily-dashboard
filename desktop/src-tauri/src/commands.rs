//! 設定画面（settings.html）から呼ぶコマンド。
//! ダッシュボードのウィンドウは外部（HTTP）のページを表示しているので、
//! どのコマンドも「設定」ウィンドウからの呼び出しだけを受け付ける。

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Window};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::server_ctl::{self, ServerInfo};
use crate::settings::{self, Settings};
use crate::{tailnet, tray, SETTINGS_WINDOW};

fn only_settings_window(window: &Window) -> Result<(), String> {
    if window.label() == SETTINGS_WINDOW {
        Ok(())
    } else {
        Err("この画面からは操作できません".into())
    }
}

#[derive(Serialize)]
pub struct KeysInfo {
    google: bool,
    browser: bool,
    odpt: bool,
}

#[derive(Serialize)]
pub struct UiState {
    settings: Settings,
    server: ServerInfo,
    /// サーバーが読む設定ファイル
    config_path: String,
    config_exists: bool,
    keys: KeysInfo,
    autostart: bool,
    settings_path: String,
    log_path: String,
}

fn env_set(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| !v.is_empty())
}

#[tauri::command]
pub fn get_state(app: AppHandle, window: Window) -> Result<UiState, String> {
    only_settings_window(&window)?;
    let s = settings::load(&app);
    let config = settings::server_config_location(&app, &s)?;
    Ok(UiState {
        config_path: config.display().to_string(),
        config_exists: config.is_file(),
        server: server_ctl::info(&app),
        keys: KeysInfo {
            google: env_set("GOOGLE_MAPS_API_KEY"),
            browser: env_set("GOOGLE_MAPS_BROWSER_KEY"),
            odpt: env_set("ODPT_CONSUMER_KEY"),
        },
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        settings_path: settings::settings_path(&app).map(|p| p.display().to_string()).unwrap_or_default(),
        log_path: settings::log_path(&app).map(|p| p.display().to_string()).unwrap_or_default(),
        settings: s,
    })
}

/// tailscale を呼ぶので別スレッドで
#[tauri::command]
pub async fn get_tailnet(app: AppHandle, window: Window) -> Result<tailnet::Status, String> {
    only_settings_window(&window)?;
    tauri::async_runtime::spawn_blocking(move || tray::refresh_tailnet(&app)).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_tailnet(app: AppHandle, window: Window, on: bool) -> Result<tailnet::Status, String> {
    only_settings_window(&window)?;
    tauri::async_runtime::spawn_blocking(move || tray::set_tailnet(&app, on)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn set_run_server(app: AppHandle, window: Window, on: bool) -> Result<(), String> {
    only_settings_window(&window)?;
    server_ctl::set_enabled(&app, on);
    Ok(())
}

#[tauri::command]
pub async fn restart_server(app: AppHandle, window: Window) -> Result<(), String> {
    only_settings_window(&window)?;
    server_ctl::restart(&app).await;
    Ok(())
}

/// 設定画面で編集できる項目
#[derive(Deserialize)]
pub struct SettingsInput {
    url: String,
    server_config: String,
    server_bind: String,
    tailnet_https_port: u16,
    always_on_top: bool,
}

/// 保存する。サーバーに関わる項目が変わり、サーバーが動いていれば再起動する
#[tauri::command]
pub async fn save_settings(app: AppHandle, window: Window, input: SettingsInput) -> Result<String, String> {
    only_settings_window(&window)?;
    let old = settings::load(&app);
    let new = Settings {
        url: input.url.trim().to_string(),
        server_config: input.server_config.trim().to_string(),
        server_bind: input.server_bind.trim().to_string(),
        tailnet_https_port: input.tailnet_https_port,
        always_on_top: input.always_on_top,
        ..old.clone()
    };
    new.validate()?;
    settings::save(&app, &new);

    if let Some(w) = app.get_webview_window(crate::MAIN) {
        let _ = w.set_always_on_top(new.always_on_top);
    }
    let server_changed = new.server_config != old.server_config || new.server_bind != old.server_bind;
    if server_changed && server_ctl::info(&app).running {
        server_ctl::restart(&app).await;
        return Ok("保存しました。サーバーを再起動しました".into());
    }
    if new.url != old.url && !new.run_server {
        crate::reload_main(&app);
    }
    Ok("保存しました".into())
}

#[tauri::command]
pub async fn pick_config_file(app: AppHandle, window: Window) -> Result<Option<String>, String> {
    only_settings_window(&window)?;
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog().file().set_title("ダッシュボードの設定ファイルを選ぶ").add_filter("TOML", &["toml"]).blocking_pick_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(picked.and_then(|p| p.into_path().ok()).map(|p| p.display().to_string()))
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, window: Window, on: bool) -> Result<bool, String> {
    only_settings_window(&window)?;
    let launcher = app.autolaunch();
    let result = if on { launcher.enable() } else { launcher.disable() };
    result.map_err(|e| format!("自動起動を切り替えられません: {e}"))?;
    Ok(launcher.is_enabled().unwrap_or(on))
}

/// "config" / "settings" / "log" / "folder" をアプリで開く
#[tauri::command]
pub fn open_file(app: AppHandle, window: Window, kind: String) -> Result<(), String> {
    only_settings_window(&window)?;
    let s = settings::load(&app);
    let path = match kind.as_str() {
        "config" => settings::server_config_path(&app, &s)?,
        "settings" => settings::settings_path(&app).ok_or("設定フォルダが見つかりません")?,
        "log" => settings::log_path(&app).ok_or("設定フォルダが見つかりません")?,
        "folder" => settings::app_dir(&app).ok_or("設定フォルダが見つかりません")?,
        _ => return Err("不明な項目です".into()),
    };
    app.opener().open_path(path.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

/// ダッシュボード・tailnet の URL を既定のブラウザで開く（http / https のみ）
#[tauri::command]
pub fn open_url(app: AppHandle, window: Window, url: String) -> Result<(), String> {
    only_settings_window(&window)?;
    let parsed = tauri::Url::parse(&url).map_err(|e| e.to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("http / https の URL だけ開けます".into());
    }
    app.opener().open_url(parsed.as_str(), None::<&str>).map_err(|e| e.to_string())
}

/// ログの末尾（最大 60 行）
#[tauri::command]
pub fn log_tail(app: AppHandle, window: Window) -> Result<String, String> {
    only_settings_window(&window)?;
    let path = settings::log_path(&app).ok_or("設定フォルダが見つかりません")?;
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    Ok(lines[lines.len().saturating_sub(60)..].join("\n"))
}
