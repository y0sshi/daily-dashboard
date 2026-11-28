use std::sync::Arc;

use chrono::DateTime;
use chrono_tz::Tz;
use tokio::sync::RwLock;

use std::collections::HashMap;

use crate::config::Config;
use crate::roads::RoadCache;
use crate::route_search::SearchResult;
use crate::trains::TrainCache;
use crate::weather::Forecast;

/// 外部 API の結果キャッシュ。取得に失敗しても前回の値を表示し続ける。
#[derive(Default)]
pub struct WeatherCache {
    pub forecast: Option<Forecast>,
    pub fetched_at: Option<DateTime<Tz>>,
    pub last_error: Option<String>,
}

/// 乗換検索の結果。キーは "出発→到着"
#[derive(Default)]
pub struct RouteCache {
    pub entries: HashMap<String, RouteEntry>,
}

#[derive(Default, Clone)]
pub struct RouteEntry {
    pub result: Option<SearchResult>,
    pub fetched_at: Option<DateTime<Tz>>,
    pub error: Option<String>,
}

pub fn route_key(from: &str, to: &str) -> String {
    format!("{from}→{to}")
}

#[derive(Clone)]
pub struct AppState {
    pub client: reqwest::Client,
    pub routes: Arc<RwLock<RouteCache>>,
    pub roads: Arc<RwLock<RoadCache>>,
    /// Google Routes API のキー（環境変数 GOOGLE_MAPS_API_KEY）
    pub google_key: Option<String>,
    /// 渋滞マップ（Maps JavaScript API）用のブラウザ向けキー（環境変数 GOOGLE_MAPS_BROWSER_KEY）。
    /// ページに埋め込まれるので、Google Cloud で HTTP リファラー制限をかけたものを使う
    pub google_browser_key: Option<String>,
    pub config: Arc<Config>,
    pub weather: Arc<RwLock<WeatherCache>>,
    pub trains: Arc<RwLock<TrainCache>>,
}
