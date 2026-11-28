//! アプリの設定（`%APPDATA%\local.dailydash.app\settings.json`）とファイルの置き場所。

use std::fs;
use std::path::PathBuf;

use daily_dashboard::EXAMPLE_CONFIG;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Url};

pub const DEFAULT_URL: &str = "http://localhost:8080";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// サーバーを動かさないときに表示する URL（例: https://nas.xxxx.ts.net）
    pub url: String,
    pub always_on_top: bool,
    pub width: f64,
    pub height: f64,
    /// このPCでサーバーを動かす
    pub run_server: bool,
    /// サーバーの設定ファイル。空なら %APPDATA%\local.dailydash.app\config.toml（初回は例から作成）
    pub server_config: String,
    /// サーバーの待ち受けアドレス（tailnet の端末から直接見るなら 0.0.0.0）
    pub server_bind: String,
    /// tailscale serve で公開する HTTPS ポート（ほかの公開と重ならないもの）
    pub tailnet_https_port: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            url: DEFAULT_URL.into(),
            always_on_top: false,
            width: 480.0,
            height: 900.0,
            // サーバー内蔵のアプリなので、既定で動かす（NAS を表示するだけにするなら false）
            run_server: true,
            server_config: String::new(),
            server_bind: "0.0.0.0:8080".into(),
            tailnet_https_port: 443,
        }
    }
}

impl Settings {
    pub fn server_port(&self) -> u16 {
        self.server_bind.rsplit(':').next().and_then(|p| p.parse().ok()).unwrap_or(8080)
    }

    pub fn local_url(&self) -> Url {
        Url::parse(&format!("http://localhost:{}", self.server_port())).expect("正しい URL")
    }

    /// tailscale serve の転送先
    pub fn proxy_target(&self) -> String {
        format!("http://127.0.0.1:{}", self.server_port())
    }

    /// 設定画面から受け取った値を確かめる
    pub fn validate(&self) -> Result<(), String> {
        self.server_bind
            .parse::<std::net::SocketAddr>()
            .map_err(|_| format!("待ち受けアドレス「{}」は「0.0.0.0:8080」の形式で指定してください", self.server_bind))?;
        if self.tailnet_https_port == 0 {
            return Err("tailnet の HTTPS ポートは 1〜65535 で指定してください".into());
        }
        match Url::parse(self.url.trim()) {
            Ok(u) if matches!(u.scheme(), "http" | "https") => {}
            _ => return Err(format!("表示先 URL「{}」は http:// か https:// で始めてください", self.url)),
        }
        let config = self.server_config.trim();
        if !config.is_empty() && !std::path::Path::new(config).is_file() {
            return Err(format!("設定ファイル「{config}」が見つかりません"));
        }
        Ok(())
    }
}

pub fn app_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok()
}

pub fn settings_path(app: &AppHandle) -> Option<PathBuf> {
    app_dir(app).map(|d| d.join("settings.json"))
}

pub fn log_path(app: &AppHandle) -> Option<PathBuf> {
    app_dir(app).map(|d| d.join("server.log"))
}

pub fn load(app: &AppHandle) -> Settings {
    settings_path(app)
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save(app: &AppHandle, s: &Settings) {
    let Some(path) = settings_path(app) else { return };
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(s) {
        let _ = fs::write(path, text);
    }
}

/// サーバーが読む設定ファイルの場所（作成はしない）
pub fn server_config_location(app: &AppHandle, s: &Settings) -> Result<PathBuf, String> {
    if s.server_config.trim().is_empty() {
        Ok(app_dir(app).ok_or("設定フォルダが見つかりません")?.join("config.toml"))
    } else {
        Ok(PathBuf::from(s.server_config.trim()))
    }
}

/// サーバーの設定ファイル。既定の場所になければ例から作る
pub fn server_config_path(app: &AppHandle, s: &Settings) -> Result<PathBuf, String> {
    let path = server_config_location(app, s)?;
    if !path.exists() {
        if !s.server_config.trim().is_empty() {
            return Err(format!("設定ファイル「{}」が見つかりません", path.display()));
        }
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        fs::write(&path, EXAMPLE_CONFIG).map_err(|e| format!("設定ファイルを作れません: {e}"))?;
    }
    Ok(path)
}

/// 表示先 URL。サーバーを動かしているときはこの PC のサーバー。
/// それ以外は環境変数 DAILY_DASHBOARD_URL → 設定の url（http / https のみ）
pub fn dashboard_url(app: &AppHandle) -> Url {
    let s = load(app);
    if s.run_server {
        return s.local_url();
    }
    let raw = std::env::var("DAILY_DASHBOARD_URL").unwrap_or(s.url);
    match Url::parse(raw.trim()) {
        Ok(u) if matches!(u.scheme(), "http" | "https") => u,
        _ => Url::parse(DEFAULT_URL).expect("既定 URL は正しい"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_fill_missing_fields() {
        // 以前の版の settings.json（新しい項目がない）でも読める
        let s: Settings = serde_json::from_str(
            r#"{"url":"http://localhost:8080","always_on_top":false,"width":480.0,"height":900.0}"#,
        )
        .unwrap();
        assert!(s.run_server, "以前の版の設定でも、既定でサーバーを動かす");
        assert_eq!(s.server_bind, "0.0.0.0:8080");
        assert_eq!(s.server_port(), 8080);
        assert_eq!(s.proxy_target(), "http://127.0.0.1:8080");
        assert_eq!(s.tailnet_https_port, 443);
    }

    #[test]
    fn validation() {
        assert!(Settings::default().validate().is_ok());
        let bad_bind = Settings { server_bind: "8080".into(), ..Settings::default() };
        assert!(bad_bind.validate().is_err());
        let bad_url = Settings { url: "ftp://x".into(), ..Settings::default() };
        assert!(bad_url.validate().is_err());
        let missing = Settings { server_config: r"Z:\no\such\config.toml".into(), ..Settings::default() };
        assert!(missing.validate().is_err());
        let zero = Settings { tailnet_https_port: 0, ..Settings::default() };
        assert!(zero.validate().is_err());
    }
}
