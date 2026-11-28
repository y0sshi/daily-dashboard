//! タスクトレイのメニュー。よく使う操作だけを置き、細かい設定は設定画面で行う。

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{App, AppHandle, Manager, Wry};
use tauri_plugin_opener::OpenerExt;

use crate::{server_ctl, settings, tailnet};

pub struct TrayItems {
    run_server: CheckMenuItem<Wry>,
    server_status: MenuItem<Wry>,
    tailnet: CheckMenuItem<Wry>,
    tailnet_status: MenuItem<Wry>,
    tailnet_open: MenuItem<Wry>,
}

/// メニューの文字は長すぎると切れるので短くする
fn short(s: &str) -> String {
    let one_line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() > 70 {
        one_line.chars().take(70).collect::<String>() + "…"
    } else {
        one_line
    }
}

pub fn set_server_status(app: &AppHandle, text: &str) {
    if let Some(items) = app.try_state::<TrayItems>() {
        let _ = items.server_status.set_text(short(text));
    }
}

pub fn set_run_server_checked(app: &AppHandle, on: bool) {
    if let Some(items) = app.try_state::<TrayItems>() {
        let _ = items.run_server.set_checked(on);
    }
}

/// tailnet の公開状態をトレイに反映する（tailscale を呼ぶのでブロッキング）
pub fn refresh_tailnet(app: &AppHandle) -> tailnet::Status {
    let s = settings::load(app);
    let st = tailnet::status(s.tailnet_https_port, &s.proxy_target());
    if let Some(items) = app.try_state::<TrayItems>() {
        let ours = st.state == "ours";
        let _ = items.tailnet.set_checked(ours);
        let _ = items.tailnet_open.set_enabled(ours && !st.url.is_empty());
        let text = match st.state.as_str() {
            "ours" if !st.url.is_empty() => format!("tailnet: {}", st.url),
            "free" => "tailnet: 公開していません".to_string(),
            _ => format!("tailnet: {}", st.message),
        };
        let _ = items.tailnet_status.set_text(short(&text));
    }
    st
}

/// tailnet への公開を切り替える（ブロッキング）
pub fn set_tailnet(app: &AppHandle, on: bool) -> Result<tailnet::Status, String> {
    let s = settings::load(app);
    let result = tailnet::set(on, s.tailnet_https_port, &s.proxy_target());
    let st = refresh_tailnet(app);
    if let Err(e) = &result {
        tracing::error!("tailscale serve の切り替えに失敗: {e}");
        if let Some(items) = app.try_state::<TrayItems>() {
            let _ = items.tailnet_status.set_text(short(&format!("tailnet: {e}")));
        }
    }
    result.map(|()| st)
}

pub fn build(app: &App) -> tauri::Result<()> {
    let s = settings::load(app.handle());
    let show = MenuItem::with_id(app, "show", "表示", true, None::<&str>)?;
    let reload = MenuItem::with_id(app, "reload", "再読み込み", true, None::<&str>)?;
    let open_settings = MenuItem::with_id(app, "open_settings", "設定…", true, None::<&str>)?;
    let run_server =
        CheckMenuItem::with_id(app, "run_server", "このPCでサーバーを動かす", true, s.run_server, None::<&str>)?;
    let server_status = MenuItem::with_id(app, "server_status", "サーバー: 停止中", false, None::<&str>)?;
    let tailnet = CheckMenuItem::with_id(app, "tailnet", "tailnet に HTTPS で公開", true, false, None::<&str>)?;
    let tailnet_status = MenuItem::with_id(app, "tailnet_status", "tailnet: 確認中…", false, None::<&str>)?;
    let tailnet_open = MenuItem::with_id(app, "tailnet_open", "tailnet の URL をブラウザで開く", false, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "終了", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &show,
            &reload,
            &open_settings,
            &PredefinedMenuItem::separator(app)?,
            &run_server,
            &server_status,
            &tailnet,
            &tailnet_status,
            &tailnet_open,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    app.manage(TrayItems {
        run_server: run_server.clone(),
        server_status,
        tailnet: tailnet.clone(),
        tailnet_status,
        tailnet_open,
    });

    let icon = app.default_window_icon().cloned().expect("アプリのアイコン");
    TrayIconBuilder::with_id("tray")
        .icon(icon)
        .tooltip("朝ダッシュボード")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "show" => crate::show_main(app),
            "reload" => {
                crate::reload_main(app);
                crate::show_main(app);
            }
            "open_settings" => crate::open_settings_window(app),
            "run_server" => server_ctl::set_enabled(app, !settings::load(app).run_server),
            // チェックはクリックで自動的に切り替わるが、実際の状態は refresh_tailnet で合わせ直す
            "tailnet" => {
                if let Some(items) = app.try_state::<TrayItems>() {
                    let _ = items.tailnet_status.set_text("tailnet: 切り替え中…");
                }
                let app = app.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    let s = settings::load(&app);
                    let on = tailnet::status(s.tailnet_https_port, &s.proxy_target()).state != "ours";
                    let _ = set_tailnet(&app, on);
                });
            }
            "tailnet_open" => {
                let port = settings::load(app).tailnet_https_port;
                if let Ok(url) = tailnet::url(port) {
                    let _ = app.opener().open_url(url, None::<&str>);
                }
            }
            "quit" => {
                server_ctl::stop(app);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                crate::toggle_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}
