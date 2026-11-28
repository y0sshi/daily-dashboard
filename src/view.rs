//! 画面表示用のビューモデル。テンプレート側では整形済みの文字列だけを扱う。

use askama::Template;
use chrono::{DateTime, Datelike, Days, NaiveDate, Timelike};
use chrono_tz::Tz;

use crate::advice::{self, UmbrellaLevel};
use crate::config::{Commute, Config, Member, RoadConfig};
use crate::roads::{self, Cached, RoadCache};
use crate::route_search;
use crate::garbage;
use crate::state::{RouteCache, RouteEntry, WeatherCache, route_key};
use crate::trains::{Level, TrainCache};
use crate::time::weekday_ja;
use crate::weather;

pub struct DashboardView {
    pub household_name: String,
    pub location_label: String,
    pub date_label: String,
    pub updated_label: String,
    pub error: String,

    pub has_weather: bool,
    pub current_emoji: &'static str,
    pub current_label: &'static str,
    pub current_temp: String,
    pub current_apparent: String,

    /// 判定対象の日（夜は翌日）
    pub target_label: &'static str,
    /// 判定対象の日（YYYY-MM-DD）。天気詳細の取得に使う
    pub target_date: String,
    pub day_emoji: &'static str,
    pub day_label: &'static str,
    pub day_max: String,
    pub day_min: String,
    pub day_prob: String,

    pub umbrella_class: &'static str,
    pub umbrella_text: &'static str,
    pub umbrella_detail: String,

    pub clothing_summary: String,
    pub clothing_notes: Vec<String>,

    pub hours: Vec<HourView>,

    pub garbage_today: Vec<String>,
    pub garbage_today_label: String,
    pub garbage_tomorrow: Vec<String>,
    pub garbage_tomorrow_label: String,

    pub members: Vec<MemberLink>,
    /// 選択中のメンバー名（未選択なら空）
    pub member_name: String,

    pub trains: Vec<TrainView>,
    pub trains_updated: String,

    pub commutes: Vec<CommuteSummary>,

    pub drives: Vec<DriveSummary>,
    pub roads: Vec<RoadSummary>,
    /// 車の経路が設定されているのに API キーがない
    pub drives_need_key: bool,
    /// まだ取得中の情報がある（起動直後）。画面を短い間隔で読み直す
    pub loading: bool,
}

pub struct DriveSummary {
    pub label: String,
    /// 例: "32分"
    pub duration: String,
    /// 例: "ふだんより+8分" / "ほぼふだんどおり"
    pub delay: String,
    /// ok / warn / need
    pub class: &'static str,
    /// 例: "18.2km・国道246号"
    pub detail: String,
    pub note: String,
    /// Google マップで経路を開く URL
    pub maps_url: String,
}

pub struct RoadSummary {
    pub id: String,
    pub name: String,
    /// 例: "通行止め 1・事故 2・規制 10" / "事故・規制なし"
    pub summary: String,
    /// ok / warn / need
    pub class: &'static str,
    pub note: String,
}

/// 公共交通カードに畳んで出す通勤区間の要約
pub struct CommuteSummary {
    pub id: String,
    pub label: String,
    /// 例: "07:12→07:43"（最大 3 本）
    pub departures: Vec<String>,
    /// 利用区間の路線で平常運転でないもの
    pub alerts: Vec<Alert>,
    /// 出発便がないときの説明（取得中・エラーなど）
    pub note: String,
}

pub struct Alert {
    pub line: String,
    /// info / warn / need
    pub class: &'static str,
    pub title: String,
}

pub struct MemberLink {
    pub id: String,
    pub name: String,
    pub selected: bool,
}

pub struct TrainView {
    pub name: String,
    /// ok / info / warn / need / unknown
    pub class: &'static str,
    pub title: String,
    pub detail: String,
    pub source_label: &'static str,
    pub source_url: String,
    pub error: String,
}

pub struct HourView {
    pub time: String,
    pub emoji: &'static str,
    pub temp: String,
    pub prob: String,
    pub wet: bool,
}

#[derive(Template)]
#[template(path = "index.html")]
pub struct IndexTemplate {
    pub d: DashboardView,
}

#[derive(Template)]
#[template(path = "dashboard.html")]
pub struct DashboardTemplate {
    pub d: DashboardView,
}

fn date_label(date: NaiveDate) -> String {
    format!("{}月{}日（{}）", date.month(), date.day(), weekday_ja(date.weekday()))
}

fn deg(v: f64) -> String {
    format!("{:.0}°", v)
}

fn trains_view(config: &Config, cache: &TrainCache, member: Option<&Member>) -> Vec<TrainView> {
    // メンバー未選択なら、設定されている全路線を出す
    let lines: Vec<_> = match member {
        Some(m) => m.lines.iter().filter_map(|id| config.lines.iter().find(|l| &l.id == id)).collect(),
        None => config.lines.iter().collect(),
    };
    lines
        .into_iter()
        .map(|line| {
            let error = cache.errors.get(&line.id).cloned().unwrap_or_default();
            match cache.statuses.get(&line.id) {
                Some(s) => TrainView {
                    name: line.name.clone(),
                    class: match s.level {
                        Level::Normal => "ok",
                        Level::Info => "info",
                        Level::Delay => "warn",
                        Level::Suspended => "need",
                    },
                    title: s.title.clone(),
                    // 平常時の定型文は省いて画面をすっきりさせる
                    detail: if s.level == Level::Normal { String::new() } else { s.detail.clone() },
                    source_label: s.source_label,
                    source_url: s.source_url.clone(),
                    error,
                },
                None => TrainView {
                    name: line.name.clone(),
                    class: "unknown",
                    title: if error.is_empty() { "取得中".into() } else { "取得失敗".into() },
                    detail: String::new(),
                    source_label: "",
                    source_url: String::new(),
                    error,
                },
            }
        })
        .collect()
}

/// 全角英数字を半角にし、空白を除く（「ＪＲ山手線」と「JR山手線」を同一視するため）
fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// 乗換案内の路線名（例: "小田急小田原線急行"）に対応する、設定済み路線の運行情報が平常でなければ返す
fn alert_for_line(config: &Config, trains: &TrainCache, leg_line: &str) -> Option<Alert> {
    let leg = normalize(leg_line);
    let line = config.lines.iter().find(|l| {
        let name = normalize(&l.name);
        !name.is_empty() && leg.contains(&name)
    })?;
    let status = trains.statuses.get(&line.id)?;
    let class = match status.level {
        Level::Normal => return None,
        Level::Info => "info",
        Level::Delay => "warn",
        Level::Suspended => "need",
    };
    Some(Alert { line: line.name.clone(), class, title: status.title.clone() })
}

fn upcoming_routes(entry: &RouteEntry, now: DateTime<Tz>) -> Vec<&route_search::Route> {
    entry
        .result
        .as_ref()
        .map(|r| r.routes.iter().filter(|rt| route_search::is_upcoming(&rt.departure, now.time())).take(3).collect())
        .unwrap_or_default()
}

fn commute_summaries(
    config: &Config,
    trains: &TrainCache,
    routes: &RouteCache,
    member: Option<&Member>,
    now: DateTime<Tz>,
) -> Vec<CommuteSummary> {
    let empty = RouteEntry::default();
    config
        .commutes()
        .into_iter()
        // メンバー選択中はその人の区間だけ
        .filter(|(_, m, _)| member.is_none_or(|sel| sel.id == m.id))
        .map(|(id, m, c)| {
            let entry = routes.entries.get(&route_key(&c.from, &c.to)).unwrap_or(&empty);
            let upcoming = upcoming_routes(entry, now);
            let mut alerts: Vec<Alert> = Vec::new();
            for leg in upcoming.iter().flat_map(|r| r.legs.iter()) {
                if let Some(a) = alert_for_line(config, trains, &leg.line) {
                    if !alerts.iter().any(|x| x.line == a.line) {
                        alerts.push(a);
                    }
                }
            }
            let note = if !upcoming.is_empty() {
                String::new()
            } else if let Some(e) = &entry.error {
                format!("取得できませんでした: {e}")
            } else if entry.fetched_at.is_none() {
                "取得中…".into()
            } else {
                "タップで最新の便を検索".into()
            };
            let label = if member.is_some() { c.label() } else { format!("{}：{}", m.name, c.label()) };
            CommuteSummary {
                id,
                label,
                departures: upcoming.iter().map(|r| format!("{}→{}", r.departure, r.arrival)).collect(),
                alerts,
                note,
            }
        })
        .collect()
}

fn drive_summaries(config: &Config, roads: &RoadCache, member: Option<&Member>) -> Vec<DriveSummary> {
    config
        .drives()
        .into_iter()
        .filter(|(m, _)| member.is_none_or(|sel| sel.id == m.id))
        .map(|(m, d)| {
            let label = if member.is_some() { d.label() } else { format!("{}：{}", m.name, d.label()) };
            let maps_url = reqwest::Url::parse_with_params(
                "https://www.google.com/maps/dir/",
                &[("api", "1"), ("origin", d.from.as_str()), ("destination", d.to.as_str()), ("travelmode", "driving")],
            )
            .map(|u| u.to_string())
            .unwrap_or_default();
            let empty = Cached::default();
            let entry = roads.drives.get(&roads::drive_key(&d.from, &d.to)).unwrap_or(&empty);
            match &entry.value {
                Some(t) => {
                    let delay = t.delay_minutes();
                    let mut detail = Vec::new();
                    if let Some(m) = t.distance_m {
                        detail.push(format!("{:.1}km", m as f64 / 1000.0));
                    }
                    if !t.description.is_empty() {
                        detail.push(t.description.clone());
                    }
                    if let Some(at) = entry.fetched_at {
                        detail.push(format!("{} 時点", at.format("%H:%M")));
                    }
                    DriveSummary {
                        label,
                        duration: format_minutes(t.duration_secs / 60),
                        delay: if delay >= 3 { format!("ふだんより+{delay}分") } else { "ほぼふだんどおり".into() },
                        class: if delay >= 15 { "need" } else if delay >= 5 { "warn" } else { "ok" },
                        detail: detail.join("・"),
                        note: entry.error.clone().map(|e| format!("更新に失敗: {e}")).unwrap_or_default(),
                        maps_url,
                    }
                }
                None => DriveSummary {
                    label,
                    duration: String::new(),
                    delay: String::new(),
                    class: "",
                    detail: String::new(),
                    note: match &entry.error {
                        Some(e) => format!("取得できませんでした: {e}"),
                        None => "外出時間帯に取得します".into(),
                    },
                    maps_url,
                },
            }
        })
        .collect()
}

fn format_minutes(min: u64) -> String {
    if min >= 60 { format!("{}時間{}分", min / 60, min % 60) } else { format!("{min}分") }
}

fn road_summaries(config: &Config, roads: &RoadCache, member: Option<&Member>) -> Vec<RoadSummary> {
    let selected: Vec<&RoadConfig> = match member {
        Some(m) => m.roads.iter().filter_map(|id| config.road(id)).collect(),
        None => config.roads.iter().collect(),
    };
    selected
        .into_iter()
        .map(|r| {
            let entry = roads.roads.get(&r.id);
            let (summary, class) = match entry.and_then(|e| e.value.as_ref()) {
                Some(st) => {
                    // 通行止め等（強調表示）> 事故 > その他 の順に 1 項目 1 回だけ数える
                    let closed = st.items().filter(|i| i.severe).count();
                    let accidents = st.items().filter(|i| !i.severe && i.is_accident()).count();
                    let others = st.items().count() - closed - accidents;
                    let mut parts = Vec::new();
                    if closed > 0 {
                        parts.push(format!("通行止め等 {closed}"));
                    }
                    if accidents > 0 {
                        parts.push(format!("事故 {accidents}"));
                    }
                    if others > 0 {
                        parts.push(format!("規制等 {others}"));
                    }
                    let class = if closed > 0 { "need" } else if accidents > 0 { "warn" } else { "ok" };
                    (if parts.is_empty() { "事故・規制なし".to_string() } else { parts.join("・") }, class)
                }
                None => (String::new(), ""),
            };
            let note = match entry {
                Some(e) if e.value.is_none() => e.error.clone().map(|x| format!("取得できませんでした: {x}")).unwrap_or_default(),
                None => "取得中…".into(),
                _ => String::new(),
            };
            RoadSummary { id: r.id.clone(), name: r.name.clone(), summary, class, note }
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub fn build(
    config: &Config,
    cache: &WeatherCache,
    trains: &TrainCache,
    routes: &RouteCache,
    roads: &RoadCache,
    has_google_key: bool,
    member: Option<&Member>,
    now: DateTime<Tz>,
) -> DashboardView {
    let hh = &config.household;
    let today = now.date_naive();
    let tomorrow = today.checked_add_days(Days::new(1)).unwrap_or(today);

    // 外出時間帯を過ぎたら翌日の予報で判定する
    let (target_date, target_label) =
        if now.hour() > hh.outing.end_hour { (tomorrow, "明日") } else { (today, "今日") };

    let mut v = DashboardView {
        household_name: hh.name.clone(),
        location_label: hh.location.label.clone(),
        date_label: date_label(today),
        updated_label: match cache.fetched_at {
            Some(t) => format!("最終更新 {}", t.format("%H:%M")),
            None => "天気は未取得".to_string(),
        },
        error: cache.last_error.clone().unwrap_or_default(),
        has_weather: false,
        current_emoji: "",
        current_label: "",
        current_temp: String::new(),
        current_apparent: String::new(),
        target_label,
        target_date: target_date.format("%Y-%m-%d").to_string(),
        day_emoji: "",
        day_label: "",
        day_max: String::new(),
        day_min: String::new(),
        day_prob: String::new(),
        umbrella_class: "",
        umbrella_text: "",
        umbrella_detail: String::new(),
        clothing_summary: String::new(),
        clothing_notes: Vec::new(),
        hours: Vec::new(),
        garbage_today: garbage::collections_on(&hh.garbage, today),
        garbage_today_label: date_label(today),
        garbage_tomorrow: garbage::collections_on(&hh.garbage, tomorrow),
        garbage_tomorrow_label: date_label(tomorrow),
        members: config
            .members
            .iter()
            .map(|m| MemberLink {
                id: m.id.clone(),
                name: m.name.clone(),
                selected: member.is_some_and(|sel| sel.id == m.id),
            })
            .collect(),
        member_name: member.map(|m| m.name.clone()).unwrap_or_default(),
        trains: trains_view(config, trains, member),
        commutes: commute_summaries(config, trains, routes, member, now),
        drives: if has_google_key { drive_summaries(config, roads, member) } else { Vec::new() },
        roads: road_summaries(config, roads, member),
        drives_need_key: !has_google_key
            && config.drives().iter().any(|(m, _)| member.is_none_or(|sel| sel.id == m.id)),
        loading: false,
        trains_updated: match trains.fetched_at {
            Some(t) => format!("{} 時点", t.format("%H:%M")),
            None => String::new(),
        },
    };

    v.loading = cache.forecast.is_none()
        || (!config.lines.is_empty() && trains.fetched_at.is_none())
        || v.commutes.iter().any(|c| c.departures.is_empty() && c.note == "取得中…")
        || v.roads.iter().any(|r| r.summary.is_empty() && r.note == "取得中…");

    let Some(f) = &cache.forecast else {
        return v;
    };
    v.has_weather = true;

    let (emoji, label) = weather::describe(f.current.weather_code);
    v.current_emoji = emoji;
    v.current_label = label;
    v.current_temp = deg(f.current.temperature);
    v.current_apparent = deg(f.current.apparent);

    if let Some(day) = f.day(target_date) {
        let (emoji, label) = weather::describe(day.weather_code);
        v.day_emoji = emoji;
        v.day_label = label;
        v.day_max = deg(day.max);
        v.day_min = deg(day.min);
        v.day_prob = format!("{:.0}%", day.precip_prob_max);
    }

    let window = f.hours_between(target_date, hh.outing.start_hour, hh.outing.end_hour);

    let u = advice::umbrella(&window);
    (v.umbrella_class, v.umbrella_text) = match u.level {
        UmbrellaLevel::Needed => ("need", "傘を持っていこう"),
        UmbrellaLevel::Folding => ("warn", "折りたたみ傘があると安心"),
        UmbrellaLevel::NotNeeded => ("ok", "傘はいりません"),
    };
    let window_label = format!("{}〜{}時", hh.outing.start_hour, hh.outing.end_hour);
    let amount = if u.total_mm > 0.0 { format!("・予想降水量 {:.1}mm", u.total_mm) } else { String::new() };
    v.umbrella_detail = match u.from_hour {
        Some(h) => format!("{h}時ごろから雨の可能性（{window_label}の最大降水確率 {:.0}%{amount}）", u.max_prob),
        None => format!("{window_label}の最大降水確率 {:.0}%{amount}", u.max_prob),
    };

    if let Some(c) = advice::clothing(&window) {
        v.clothing_summary = c.summary.to_string();
        v.clothing_notes = c.notes;
    }

    v.hours = window
        .iter()
        .filter(|h| (h.time.hour() - hh.outing.start_hour) % 3 == 0)
        .map(|h| HourView {
            time: format!("{}時", h.time.hour()),
            emoji: weather::describe(h.weather_code).0,
            temp: deg(h.temperature),
            prob: format!("{:.0}%", h.precip_prob),
            wet: h.precip_prob >= 30.0 || h.precip_mm > 0.0,
        })
        .collect();

    v
}

/// 天気カードをタップしたときに開く、1日分の時間別詳細
#[derive(Template)]
#[template(path = "weather_detail.html")]
pub struct WeatherDetailTemplate {
    pub date_label: String,
    pub tabs: Vec<DayTab>,
    pub summary: String,
    pub chart_svg: String,
    pub rows: Vec<DetailRow>,
}

pub struct DayTab {
    pub date: String,
    pub label: String,
    pub selected: bool,
}

pub struct DetailRow {
    pub time: String,
    pub emoji: &'static str,
    pub label: &'static str,
    pub temp: String,
    pub humidity: String,
    pub prob: String,
    pub precip: String,
    pub wind: String,
    pub wet: bool,
}

/// 指定日の時間別詳細。予報に含まれない日なら None
pub fn build_weather_detail(cache: &WeatherCache, date: NaiveDate) -> Option<WeatherDetailTemplate> {
    let f = cache.forecast.as_ref()?;
    let hours = f.hours_between(date, 0, 23);
    if hours.is_empty() {
        return None;
    }
    let summary = match f.day(date) {
        Some(d) => {
            let (emoji, label) = weather::describe(d.weather_code);
            format!("{emoji} {label}　最高 {} / 最低 {}　降水確率 {:.0}%", deg(d.max), deg(d.min), d.precip_prob_max)
        }
        None => String::new(),
    };
    let tabs = f
        .days
        .iter()
        .take(2)
        .zip(["今日", "明日"])
        .map(|(d, name)| DayTab {
            date: d.date.format("%Y-%m-%d").to_string(),
            label: format!("{name} {}/{}", d.date.month(), d.date.day()),
            selected: d.date == date,
        })
        .collect();
    let rows = hours
        .iter()
        .map(|h| {
            let (emoji, label) = weather::describe(h.weather_code);
            DetailRow {
                time: format!("{}時", h.time.hour()),
                emoji,
                label,
                temp: format!("{:.1}°", h.temperature),
                humidity: format!("{:.0}%", h.humidity),
                prob: format!("{:.0}%", h.precip_prob),
                precip: if h.precip_mm > 0.0 { format!("{:.1}mm", h.precip_mm) } else { "-".into() },
                wind: format!("{:.1}m/s", h.wind_speed / 3.6),
                wet: h.precip_prob >= 30.0 || h.precip_mm > 0.0,
            }
        })
        .collect();
    Some(WeatherDetailTemplate {
        date_label: date_label(date),
        tabs,
        summary,
        chart_svg: crate::chart::hourly_svg(&hours),
        rows,
    })
}

/// 通勤区間をタップしたときに開く乗換案内の詳細
#[derive(Template)]
#[template(path = "transit_detail.html")]
pub struct TransitDetailTemplate {
    pub label: String,
    pub routes: Vec<RouteView>,
    pub fetched_label: String,
    pub error: String,
    pub notice: String,
    pub web_url: String,
}

pub struct RouteView {
    pub departure: String,
    pub arrival: String,
    pub total_time: String,
    pub fare: String,
    pub transfers: u32,
    pub legs: Vec<LegView>,
}

pub struct LegView {
    pub departure: String,
    pub from: String,
    pub platform: String,
    pub line: String,
    pub destination: String,
    pub arrival: String,
    pub to: String,
    pub alert_class: &'static str,
    pub alert_title: String,
}

pub fn build_transit_detail(
    config: &Config,
    trains: &TrainCache,
    commute: &Commute,
    entry: &RouteEntry,
    now: DateTime<Tz>,
) -> TransitDetailTemplate {
    let routes = upcoming_routes(entry, now)
        .into_iter()
        .map(|r| RouteView {
            departure: r.departure.clone(),
            arrival: r.arrival.clone(),
            total_time: r.total_time.clone(),
            fare: r.fare.clone(),
            transfers: r.transfers,
            legs: r
                .legs
                .iter()
                .map(|l| {
                    let alert = alert_for_line(config, trains, &l.line);
                    LegView {
                        departure: l.departure.clone(),
                        from: l.from.clone(),
                        platform: l.platform.clone(),
                        line: l.line.clone(),
                        destination: l.destination.clone(),
                        arrival: l.arrival.clone(),
                        to: l.to.clone(),
                        alert_class: alert.as_ref().map_or("", |a| a.class),
                        alert_title: alert.map(|a| a.title).unwrap_or_default(),
                    }
                })
                .collect(),
        })
        .collect();
    TransitDetailTemplate {
        label: commute.label(),
        routes,
        fetched_label: entry.fetched_at.map(|t| format!("{} 検索", t.format("%H:%M"))).unwrap_or_default(),
        error: entry.error.clone().unwrap_or_default(),
        notice: entry.result.as_ref().map(|r| r.notice.clone()).unwrap_or_default(),
        web_url: entry.result.as_ref().map(|r| r.web_url.clone()).unwrap_or_default(),
    }
}

/// 道路カードの「渋滞マップ」で開く地図
#[derive(Template)]
#[template(path = "traffic_map.html")]
pub struct TrafficMapTemplate {
    pub has_key: bool,
    pub key: String,
    pub lat: f64,
    pub lng: f64,
    pub zoom: u8,
    pub maps_url: String,
}

pub fn build_traffic_map(config: &Config, browser_key: Option<&str>) -> TrafficMapTemplate {
    let loc = &config.household.location;
    let zoom = config.google.map_zoom.clamp(3, 18);
    // Google マップの URL（交通状況レイヤー付き）
    let maps_url = reqwest::Url::parse_with_params(
        "https://www.google.com/maps/@",
        &[
            ("api", "1".to_string()),
            ("map_action", "map".to_string()),
            ("center", format!("{},{}", loc.latitude, loc.longitude)),
            ("zoom", zoom.to_string()),
            ("layer", "traffic".to_string()),
        ],
    )
    .map(|u| u.to_string())
    .unwrap_or_default();
    TrafficMapTemplate {
        has_key: browser_key.is_some(),
        key: browser_key.unwrap_or_default().to_string(),
        lat: loc.latitude,
        lng: loc.longitude,
        zoom,
        maps_url,
    }
}

/// 高速道路をタップしたときに開く事故・規制情報の詳細
#[derive(Template)]
#[template(path = "road_detail.html")]
pub struct RoadDetailTemplate {
    pub name: String,
    pub updated: String,
    pub lanes: Vec<LaneView>,
    pub error: String,
    pub source_url: String,
}

pub struct LaneView {
    pub name: String,
    pub items: Vec<RoadItemView>,
}

pub struct RoadItemView {
    pub section: String,
    pub content: String,
    pub cause: String,
    /// need（通行止め等）/ warn（事故）/ ""（その他）
    pub class: &'static str,
}

pub fn build_road_detail(road: &RoadConfig, entry: Option<&Cached<roads::yahoo::RoadStatus>>) -> RoadDetailTemplate {
    let status = entry.and_then(|e| e.value.as_ref());
    RoadDetailTemplate {
        name: road.name.clone(),
        updated: status.map(|s| s.updated.clone()).unwrap_or_default(),
        lanes: status
            .map(|s| {
                s.lanes
                    .iter()
                    .map(|l| {
                        let mut items: Vec<RoadItemView> = l
                            .items
                            .iter()
                            .map(|i| RoadItemView {
                                section: i.section.clone(),
                                content: i.content.clone(),
                                cause: i.cause.clone(),
                                class: if i.severe { "need" } else if i.is_accident() { "warn" } else { "" },
                            })
                            .collect();
                        // 通行止め・事故を先に
                        items.sort_by_key(|i| match i.class {
                            "need" => 0,
                            "warn" => 1,
                            _ => 2,
                        });
                        LaneView { name: l.name.clone(), items }
                    })
                    .collect()
            })
            .unwrap_or_default(),
        error: entry.and_then(|e| e.error.clone()).unwrap_or_default(),
        source_url: status.map(|s| s.source_url.clone()).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trains::LineStatus;

    fn config() -> Config {
        toml::from_str(
            "[household]\nname='x'\n[household.location]\nlabel='x'\nlatitude=0.0\nlongitude=0.0\n\
             [[lines]]\nid='oda'\nname='小田急小田原線'\nyahoo='109/0'\n\
             [[lines]]\nid='yam'\nname='JR山手線'\nyahoo='21/0'\n",
        )
        .unwrap()
    }

    fn status(level: Level, title: &str) -> LineStatus {
        LineStatus { level, title: title.into(), detail: String::new(), source_label: "", source_url: String::new() }
    }

    #[test]
    fn traffic_map_without_key_has_link_only() {
        let c = config();
        let t = build_traffic_map(&c, None);
        assert!(!t.has_key);
        assert!(t.maps_url.starts_with("https://www.google.com/maps/@?api=1"));
        assert!(t.maps_url.contains("layer=traffic"));
        let html = t.render().unwrap();
        assert!(!html.contains("maps.googleapis.com"), "キーがなければスクリプトを読まない");
        let with_key = build_traffic_map(&c, Some("AIzaTest-key_1")).render().unwrap();
        assert!(with_key.contains("key=AIzaTest-key_1&amp;loading=async") || with_key.contains("key=AIzaTest-key_1&loading=async"));
    }

    #[test]
    fn normalizes_fullwidth() {
        assert_eq!(normalize("ＪＲ山手線"), "JR山手線");
    }

    #[test]
    fn matches_leg_line_to_configured_line() {
        let c = config();
        let mut t = TrainCache::default();
        t.statuses.insert("oda".into(), status(Level::Delay, "遅延"));
        t.statuses.insert("yam".into(), status(Level::Normal, "平常運転"));
        let a = alert_for_line(&c, &t, "小田急小田原線快速急行").unwrap();
        assert_eq!((a.class, a.title.as_str()), ("warn", "遅延"));
        assert!(alert_for_line(&c, &t, "ＪＲ山手線").is_none(), "平常運転なら出さない");
        assert!(alert_for_line(&c, &t, "東京メトロ千代田線").is_none(), "未設定の路線");
    }
}
