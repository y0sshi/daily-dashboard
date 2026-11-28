//! HTTP サーバー本体。コマンド（src/main.rs）とデスクトップアプリ（desktop/）の両方から使う。

use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::get;
use chrono::Timelike;
use tokio::sync::RwLock;
use tokio::task::JoinHandle;

use crate::config::Config;
use crate::state::{AppState, RouteCache, RouteEntry, WeatherCache, route_key};
use crate::trains::{Fetcher, TrainCache};
use crate::{roads, route_search, time, view, weather};

const WEATHER_REFRESH: Duration = Duration::from_secs(15 * 60);
const TRAINS_REFRESH: Duration = Duration::from_secs(5 * 60);
/// 外部サイトへの負荷を抑えるため、路線ごとの取得の間隔をあける
const TRAINS_PER_LINE_PAUSE: Duration = Duration::from_secs(2);
/// 深夜（この時間帯の JST）は運行情報を取りに行かない
const TRAINS_QUIET_HOURS: std::ops::RangeInclusive<u32> = 1..=4;
const MEMBER_COOKIE: &str = "member";
/// 乗換案内の先読み間隔（外出時間帯のみ）
const ROUTES_REFRESH: Duration = Duration::from_secs(5 * 60);
/// 詳細を開いたとき、これより古ければ取り直す
const ROUTES_MAX_AGE_SECS: i64 = 60;
/// 高速道路の事故・規制情報の取得間隔（情報元の更新は 5 分おき）
const ROADS_REFRESH: Duration = Duration::from_secs(10 * 60);

/// サーバーの起動設定
#[derive(Debug, Clone)]
pub struct ServerOptions {
    pub config_path: PathBuf,
    /// 待ち受けアドレス。None なら設定ファイルの server.bind
    pub bind: Option<String>,
    pub odpt_key: Option<String>,
    pub odpt_endpoint: String,
    /// Google Routes API のキー（サーバー側で使用）
    pub google_key: Option<String>,
    /// Maps JavaScript API のキー（ページに埋め込む）
    pub google_browser_key: Option<String>,
}

impl ServerOptions {
    /// 環境変数から読む（DASHBOARD_CONFIG / DASHBOARD_BIND / ODPT_* / GOOGLE_MAPS_*）
    pub fn from_env() -> Self {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        Self {
            config_path: var("DASHBOARD_CONFIG").map(PathBuf::from).unwrap_or_else(default_config_path),
            bind: var("DASHBOARD_BIND"),
            odpt_key: var("ODPT_CONSUMER_KEY"),
            odpt_endpoint: var("ODPT_ENDPOINT").unwrap_or_else(|| "https://api.odpt.org/api/v4".into()),
            google_key: var("GOOGLE_MAPS_API_KEY"),
            google_browser_key: var("GOOGLE_MAPS_BROWSER_KEY"),
        }
    }
}

/// 取得ループのタスク。サーバーと一緒に破棄されたら止める
struct Tasks(Vec<JoinHandle<()>>);

impl Drop for Tasks {
    fn drop(&mut self) {
        for t in &self.0 {
            t.abort();
        }
    }
}

/// 待ち受けを開始したサーバー。`serve` で応答を始め、終了したら取得ループも止まる
pub struct Server {
    listener: tokio::net::TcpListener,
    app: Router,
    addr: SocketAddr,
    tasks: Tasks,
}

impl Server {
    /// 設定を読み込み、ポートを確保して、データの取得を始める（tokio ランタイム内で呼ぶこと）
    pub async fn bind(opts: ServerOptions) -> anyhow::Result<Self> {
        use anyhow::Context;

        let config = Config::load(&opts.config_path)?;
        let bind = opts.bind.clone().unwrap_or_else(|| config.server.bind.clone());
        let listener = tokio::net::TcpListener::bind(&bind)
            .await
            .with_context(|| format!("{bind} で待ち受けできません（ほかのプログラムが使用中の可能性）"))?;
        let addr = listener.local_addr()?;

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .user_agent(concat!("daily-dashboard/", env!("CARGO_PKG_VERSION"), " (self-hosted family dashboard)"))
            .build()?;
        let fetcher = Fetcher { client: client.clone(), odpt_key: opts.odpt_key.clone(), odpt_endpoint: opts.odpt_endpoint.clone() };

        let state = AppState {
            client: client.clone(),
            routes: Arc::new(RwLock::new(RouteCache::default())),
            roads: Arc::new(RwLock::new(roads::RoadCache::default())),
            google_key: opts.google_key.clone(),
            // ページの script 内に埋め込むため、キーとして妥当な文字だけのものを受け付ける
            google_browser_key: opts
                .google_browser_key
                .clone()
                .filter(|k| k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')),
            config: Arc::new(config),
            weather: Arc::new(RwLock::new(WeatherCache::default())),
            trains: Arc::new(RwLock::new(TrainCache::default())),
        };

        let tasks = Tasks(vec![
            tokio::spawn(refresh_weather_loop(state.clone(), client)),
            tokio::spawn(refresh_trains_loop(state.clone(), fetcher)),
            tokio::spawn(refresh_routes_loop(state.clone())),
            tokio::spawn(refresh_roads_loop(state.clone())),
            tokio::spawn(refresh_drives_loop(state.clone())),
        ]);

        Ok(Self { listener, app: router(state), addr, tasks })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// `shutdown` が完了するまで応答する
    pub async fn serve(self, shutdown: impl Future<Output = ()> + Send + 'static) -> anyhow::Result<()> {
        tracing::info!("listening on http://{}", self.addr);
        let _tasks = self.tasks;
        axum::serve(self.listener, self.app).with_graceful_shutdown(shutdown).await?;
        tracing::info!("サーバーを停止しました");
        Ok(())
    }
}

fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/partials/dashboard", get(dashboard_partial))
        .route("/partials/weather/{date}", get(weather_detail))
        .route("/partials/transit/{id}", get(transit_detail))
        .route("/partials/road/{id}", get(road_detail))
        .route("/partials/traffic-map", get(traffic_map))
        .route("/member/{id}", get(select_member))
        .route("/healthz", get(|| async { "ok" }))
        .route(
            "/manifest.webmanifest",
            get(|| async { asset("application/manifest+json", include_bytes!("../static/manifest.webmanifest")) }),
        )
        .route("/sw.js", get(|| async { asset("text/javascript; charset=utf-8", include_bytes!("../static/sw.js")) }))
        .route("/static/style.css", get(|| async { asset("text/css; charset=utf-8", include_bytes!("../static/style.css")) }))
        .route("/static/icon-192.png", get(|| async { asset("image/png", include_bytes!("../static/icon-192.png")) }))
        .route("/static/icon-512.png", get(|| async { asset("image/png", include_bytes!("../static/icon-512.png")) }))
        .route(
            "/static/apple-touch-icon.png",
            get(|| async { asset("image/png", include_bytes!("../static/apple-touch-icon.png")) }),
        )
        .with_state(state)
}

/// 静的ファイルは小さいので毎回取り直す（更新後に古い CSS が残らないように）
fn asset(content_type: &'static str, body: &'static [u8]) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, content_type), (header::CACHE_CONTROL, "no-cache")], body)
}

async fn refresh_weather_loop(state: AppState, client: reqwest::Client) {
    let loc = state.config.household.location.clone();
    let mut interval = tokio::time::interval(WEATHER_REFRESH);
    loop {
        interval.tick().await;
        match weather::fetch(&client, loc.latitude, loc.longitude).await {
            Ok(forecast) => {
                let mut w = state.weather.write().await;
                w.forecast = Some(forecast);
                w.fetched_at = Some(time::now_jst());
                w.last_error = None;
                tracing::info!("天気を更新しました");
            }
            Err(e) => {
                tracing::warn!("天気の取得に失敗: {e:#}");
                state.weather.write().await.last_error =
                    Some(format!("天気の取得に失敗しました（前回の値を表示中）: {e}"));
            }
        }
    }
}

async fn refresh_trains_loop(state: AppState, fetcher: Fetcher) {
    if state.config.lines.is_empty() {
        return;
    }
    let mut interval = tokio::time::interval(TRAINS_REFRESH);
    loop {
        interval.tick().await;
        let started = time::now_jst();
        // 起動直後は深夜でも一度は取得する
        if TRAINS_QUIET_HOURS.contains(&started.hour()) && state.trains.read().await.fetched_at.is_some() {
            continue;
        }
        for (i, line) in state.config.lines.iter().enumerate() {
            if i > 0 {
                tokio::time::sleep(TRAINS_PER_LINE_PAUSE).await;
            }
            let result = fetcher.fetch(line).await;
            let mut t = state.trains.write().await;
            match result {
                Ok(status) => {
                    t.statuses.insert(line.id.clone(), status);
                    t.errors.remove(&line.id);
                }
                Err(e) => {
                    tracing::warn!("{} の運行情報の取得に失敗: {e:#}", line.name);
                    t.errors.insert(line.id.clone(), format!("{e:#}"));
                }
            }
        }
        state.trains.write().await.fetched_at = Some(time::now_jst());
        tracing::info!("運行情報を更新しました");
    }
}

/// 1 区間を検索してキャッシュに入れる
async fn refresh_route(state: &AppState, from: &str, to: &str) {
    let now = time::now_jst();
    let result = route_search::search(&state.client, from, to, now).await;
    let mut cache = state.routes.write().await;
    let entry = cache.entries.entry(route_key(from, to)).or_default();
    match result {
        Ok(r) => {
            entry.result = Some(r);
            entry.fetched_at = Some(now);
            entry.error = None;
        }
        Err(e) => {
            tracing::warn!("{from}→{to} の乗換検索に失敗: {e:#}");
            entry.error = Some(format!("{e:#}"));
        }
    }
}

/// 外出時間帯は乗換案内を先読みしておく（起動直後は時間帯に関係なく一度取得）
async fn refresh_routes_loop(state: AppState) {
    let mut keys: Vec<(String, String)> =
        state.config.commutes().iter().map(|(_, _, c)| (c.from.clone(), c.to.clone())).collect();
    keys.sort();
    keys.dedup();
    if keys.is_empty() {
        return;
    }
    let outing = state.config.household.outing.clone();
    let mut interval = tokio::time::interval(ROUTES_REFRESH);
    let mut first = true;
    loop {
        interval.tick().await;
        let hour = time::now_jst().hour();
        if !first && !(outing.start_hour..=outing.end_hour).contains(&hour) {
            continue;
        }
        first = false;
        for (i, (from, to)) in keys.iter().enumerate() {
            if i > 0 {
                tokio::time::sleep(TRAINS_PER_LINE_PAUSE).await;
            }
            refresh_route(&state, from, to).await;
        }
    }
}

/// 高速道路の事故・規制情報（深夜は取りに行かない。起動直後は一度取得）
async fn refresh_roads_loop(state: AppState) {
    if state.config.roads.is_empty() {
        return;
    }
    let mut interval = tokio::time::interval(ROADS_REFRESH);
    let mut first = true;
    loop {
        interval.tick().await;
        if !first && TRAINS_QUIET_HOURS.contains(&time::now_jst().hour()) {
            continue;
        }
        first = false;
        for (i, road) in state.config.roads.iter().enumerate() {
            if i > 0 {
                tokio::time::sleep(TRAINS_PER_LINE_PAUSE).await;
            }
            let result = roads::yahoo::fetch(&state.client, &road.yahoo).await;
            let now = time::now_jst();
            let mut cache = state.roads.write().await;
            let entry = cache.roads.entry(road.id.clone()).or_default();
            match result {
                Ok(v) => {
                    entry.value = Some(v);
                    entry.fetched_at = Some(now);
                    entry.error = None;
                }
                Err(e) => {
                    tracing::warn!("{} の道路交通情報の取得に失敗: {e:#}", road.name);
                    entry.error = Some(format!("{e:#}"));
                }
            }
        }
    }
}

/// 車の所要時間（Google Routes API）。キーがあるときだけ、外出時間帯に取得する。
/// 無料枠を超えないよう 1 日の呼び出し回数に上限を設ける。
async fn refresh_drives_loop(state: AppState) {
    let Some(key) = state.google_key.clone() else { return };
    let mut keys: Vec<(String, String)> =
        state.config.drives().iter().map(|(_, d)| (d.from.clone(), d.to.clone())).collect();
    keys.sort();
    keys.dedup();
    if keys.is_empty() {
        return;
    }
    let outing = state.config.household.outing.clone();
    let google = state.config.google.clone();
    let mut interval = tokio::time::interval(Duration::from_secs(google.refresh_minutes.max(5) * 60));
    loop {
        interval.tick().await;
        let now = time::now_jst();
        if !(outing.start_hour..=outing.end_hour).contains(&now.hour()) {
            continue;
        }
        for (from, to) in &keys {
            if !state.roads.write().await.take_google_quota(now.date_naive(), google.daily_limit) {
                tracing::warn!("Google Routes API の 1 日の上限（{} 回）に達したため取得を止めます", google.daily_limit);
                break;
            }
            let result = roads::google::fetch(&state.client, &key, from, to).await;
            let mut cache = state.roads.write().await;
            let entry = cache.drives.entry(roads::drive_key(from, to)).or_default();
            match result {
                Ok(v) => {
                    entry.value = Some(v);
                    entry.fetched_at = Some(time::now_jst());
                    entry.error = None;
                }
                Err(e) => {
                    tracing::warn!("{from}→{to} の所要時間の取得に失敗: {e:#}");
                    entry.error = Some(format!("{e:#}"));
                }
            }
        }
    }
}

fn member_from_cookie(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == MEMBER_COOKIE)
        .map(|(_, v)| v.to_string())
}

async fn build_view(state: &AppState, headers: &HeaderMap) -> view::DashboardView {
    let member_id = member_from_cookie(headers);
    let member = member_id.as_deref().and_then(|id| state.config.member(id));
    view::build(
        &state.config,
        &*state.weather.read().await,
        &*state.trains.read().await,
        &*state.routes.read().await,
        &*state.roads.read().await,
        state.google_key.is_some(),
        member,
        time::now_jst(),
    )
}

async fn index(State(state): State<AppState>, headers: HeaderMap) -> Result<Html<String>, (StatusCode, String)> {
    render(view::IndexTemplate { d: build_view(&state, &headers).await })
}

async fn dashboard_partial(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Html<String>, (StatusCode, String)> {
    render(view::DashboardTemplate { d: build_view(&state, &headers).await })
}

async fn weather_detail(
    State(state): State<AppState>,
    Path(date): Path<String>,
) -> Result<Html<String>, (StatusCode, String)> {
    let date = chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d")
        .map_err(|_| (StatusCode::BAD_REQUEST, "日付は YYYY-MM-DD で指定してください".to_string()))?;
    let detail = view::build_weather_detail(&*state.weather.read().await, date)
        .ok_or((StatusCode::NOT_FOUND, "この日の予報はありません".to_string()))?;
    render(detail)
}

/// 通勤区間の乗換案内の詳細。キャッシュが古ければその場で検索し直す
async fn transit_detail(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Html<String>, (StatusCode, String)> {
    let commute = state.config.commute(&id).ok_or((StatusCode::NOT_FOUND, "区間が見つかりません".to_string()))?;
    let key = route_key(&commute.from, &commute.to);
    let now = time::now_jst();
    let stale = state
        .routes
        .read()
        .await
        .entries
        .get(&key)
        .and_then(|e| e.fetched_at)
        .is_none_or(|t| (now - t).num_seconds() > ROUTES_MAX_AGE_SECS);
    if stale {
        refresh_route(&state, &commute.from, &commute.to).await;
    }
    let entry: RouteEntry = state.routes.read().await.entries.get(&key).cloned().unwrap_or_default();
    let detail = view::build_transit_detail(&state.config, &*state.trains.read().await, commute, &entry, time::now_jst());
    render(detail)
}

/// 高速道路の事故・規制情報の詳細
async fn road_detail(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Html<String>, (StatusCode, String)> {
    let road = state.config.road(&id).ok_or((StatusCode::NOT_FOUND, "道路が見つかりません".to_string()))?;
    let detail = view::build_road_detail(road, state.roads.read().await.roads.get(&road.id));
    render(detail)
}

/// 渋滞マップ（Google マップの交通状況レイヤー）。キーがなければ Google マップへのリンクだけ
async fn traffic_map(State(state): State<AppState>) -> Result<Html<String>, (StatusCode, String)> {
    render(view::build_traffic_map(&state.config, state.google_browser_key.as_deref()))
}

/// 「自分は誰か」を Cookie に保存してトップへ戻る
async fn select_member(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    // 設定にある ID だけを受け付ける（ID は英数字等に検証済みなので Cookie にそのまま入れられる）
    let Some(member) = state.config.member(&id) else {
        return (StatusCode::NOT_FOUND, "member not found").into_response();
    };
    let cookie = format!("{MEMBER_COOKIE}={}; Path=/; Max-Age=31536000; SameSite=Lax; HttpOnly", member.id);
    ([(header::SET_COOKIE, cookie)], Redirect::to("/")).into_response()
}

fn render(t: impl Template) -> Result<Html<String>, (StatusCode, String)> {
    t.render().map(Html).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

/// 環境変数 DASHBOARD_CONFIG がないときの設定ファイル。
/// カレントの config.toml、なければ Docker 用の config/config.toml
fn default_config_path() -> PathBuf {
    let root = PathBuf::from("config.toml");
    let docker = PathBuf::from("config").join("config.toml");
    if !root.exists() && docker.exists() { docker } else { root }
}
