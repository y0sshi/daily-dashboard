//! tailscale serve による tailnet への HTTPS 公開。ほかの公開（別ポート）には触れない。

use std::path::PathBuf;
use std::process::Command;

use serde::Serialize;

#[derive(Debug, PartialEq, Eq, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PortState {
    /// このダッシュボードを公開中
    Ours,
    /// 同じポートで別のものを公開中（上書きしない）
    Other,
    Free,
}

/// 設定画面・トレイ向けの公開状態
#[derive(Debug, Clone, Serialize)]
pub struct Status {
    /// "ours" / "other" / "free" / "error"
    pub state: String,
    /// 公開中の URL
    pub url: String,
    pub message: String,
}

fn exe() -> Option<PathBuf> {
    let installed = PathBuf::from(r"C:\Program Files\Tailscale\tailscale.exe");
    if installed.exists() {
        return Some(installed);
    }
    let name = if cfg!(windows) { "tailscale.exe" } else { "tailscale" };
    std::env::var_os("PATH").and_then(|paths| std::env::split_paths(&paths).map(|d| d.join(name)).find(|p| p.exists()))
}

/// tailscale を実行して標準出力を返す（コンソールウィンドウは出さない）
fn run(args: &[&str]) -> Result<String, String> {
    let exe = exe().ok_or("Tailscale が見つかりません（インストールしてください）")?;
    let mut cmd = Command::new(exe);
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().map_err(|e| format!("tailscale を実行できません: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    if out.status.success() {
        Ok(stdout)
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        Err(format!("{} {}", stdout.trim(), stderr.trim()).trim().to_string())
    }
}

/// `tailscale serve status --json` から、指定ポートの公開状態を判定する
pub fn port_state(status_json: &str, port: u16, target: &str) -> PortState {
    let v: serde_json::Value = serde_json::from_str(status_json).unwrap_or(serde_json::Value::Null);
    let suffix = format!(":{port}");
    let web = v.get("Web").and_then(|w| w.as_object());
    if let Some((_, handler)) = web.and_then(|w| w.iter().find(|(host, _)| host.ends_with(&suffix))) {
        // ハンドラのキー "/" は JSON Pointer では "~1"
        let proxy = handler.pointer("/Handlers/~1/Proxy").and_then(|p| p.as_str());
        let only_root = handler.get("Handlers").and_then(|h| h.as_object()).is_some_and(|h| h.len() == 1);
        return if proxy == Some(target) && only_root { PortState::Ours } else { PortState::Other };
    }
    if v.get("TCP").and_then(|t| t.get(port.to_string())).is_some() {
        PortState::Other
    } else {
        PortState::Free
    }
}

fn current(port: u16, target: &str) -> Result<PortState, String> {
    run(&["serve", "status", "--json"]).map(|out| port_state(&out, port, target))
}

/// この PC の tailnet 上の HTTPS URL
pub fn url(port: u16) -> Result<String, String> {
    let out = run(&["status", "--json"])?;
    let v: serde_json::Value =
        serde_json::from_str(&out).map_err(|e| format!("tailscale status を解釈できません: {e}"))?;
    let dns = v
        .pointer("/Self/DNSName")
        .and_then(|d| d.as_str())
        .map(|d| d.trim_end_matches('.').to_string())
        .filter(|d| !d.is_empty())
        .ok_or("この PC の tailnet 名が分かりません（MagicDNS を有効にしてください）")?;
    Ok(if port == 443 { format!("https://{dns}/") } else { format!("https://{dns}:{port}/") })
}

/// 公開状態を調べる（tailscale を呼ぶのでブロッキング）
pub fn status(port: u16, target: &str) -> Status {
    match current(port, target) {
        Ok(PortState::Ours) => match url(port) {
            Ok(u) => Status { state: "ours".into(), url: u, message: String::new() },
            Err(e) => Status { state: "ours".into(), url: String::new(), message: e },
        },
        Ok(PortState::Other) => Status {
            state: "other".into(),
            url: String::new(),
            message: format!("ポート {port} は別の公開に使われています。別のポートを指定してください"),
        },
        Ok(PortState::Free) => Status { state: "free".into(), url: String::new(), message: String::new() },
        Err(e) => Status { state: "error".into(), url: String::new(), message: e },
    }
}

/// 公開する / やめる（ブロッキング）。別の公開が使っているポートは上書きしない
pub fn set(on: bool, port: u16, target: &str) -> Result<(), String> {
    let https = format!("--https={port}");
    match (current(port, target)?, on) {
        (PortState::Ours, true) | (PortState::Free, false) => Ok(()),
        (PortState::Ours, false) => run(&["serve", &https, "off"]).map(|_| ()),
        (PortState::Free, true) => run(&["serve", "--bg", "--yes", &https, target]).map(|_| ()),
        (PortState::Other, true) => Err(format!("ポート {port} は別の公開に使われています。別のポートを指定してください")),
        // 別の公開は止めない
        (PortState::Other, false) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-11-29 時点の実際の `tailscale serve status --json`（ほかの公開が 8443/8444 にある状態）
    const OTHERS: &str = r#"{"TCP":{"8443":{"HTTPS":true},"8444":{"HTTPS":true}},
      "Web":{"pc.tail0000.ts.net:8443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:7390"}}},
             "pc.tail0000.ts.net:8444":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:7391"}}}}}"#;

    /// 同日、このダッシュボードを 443 で公開したときの実データ
    const PUBLISHED: &str = r#"{"TCP":{"443":{"HTTPS":true},"8443":{"HTTPS":true},"8444":{"HTTPS":true}},
      "Web":{"pc.tail0000.ts.net:443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:8080"}}},
             "pc.tail0000.ts.net:8443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:7390"}}},
             "pc.tail0000.ts.net:8444":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:7391"}}}}}"#;

    #[test]
    fn free_port_when_not_served() {
        assert_eq!(port_state(OTHERS, 443, "http://127.0.0.1:8080"), PortState::Free);
        assert_eq!(port_state("{}", 443, "http://127.0.0.1:8080"), PortState::Free);
        assert_eq!(port_state("", 443, "http://127.0.0.1:8080"), PortState::Free);
    }

    #[test]
    fn other_service_on_same_port_is_not_ours() {
        assert_eq!(port_state(OTHERS, 8443, "http://127.0.0.1:8080"), PortState::Other);
    }

    #[test]
    fn ours_when_published() {
        assert_eq!(port_state(PUBLISHED, 443, "http://127.0.0.1:8080"), PortState::Ours);
        assert_eq!(port_state(PUBLISHED, 443, "http://127.0.0.1:9090"), PortState::Other, "転送先が違えば別物");
    }
}
