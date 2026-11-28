//! Yahoo!乗換案内の検索結果（https://transit.yahoo.co.jp/search/result）から、
//! 指定区間の「今から出発する経路」を取り出す。
//! ページに埋め込まれた `__NEXT_DATA__`（JSON）を読む。公開 API ではないため、
//! ページ構造が変わると取得できなくなる。結果は時刻表どおりで、遅延は反映されない。

use anyhow::Context;
use chrono::{DateTime, Datelike, NaiveTime, Timelike};
use chrono_tz::Tz;
use serde::{Deserialize, Deserializer};

const ENDPOINT: &str = "https://transit.yahoo.co.jp/search/result";

#[derive(Debug, Clone)]
pub struct Route {
    /// "HH:MM"
    pub departure: String,
    pub arrival: String,
    /// 例: "58分", "1時間3分"
    pub total_time: String,
    /// 円（IC 運賃）
    pub fare: String,
    pub transfers: u32,
    pub legs: Vec<Leg>,
}

/// 1 本の列車に乗る区間
#[derive(Debug, Clone)]
pub struct Leg {
    pub from: String,
    pub to: String,
    pub departure: String,
    pub arrival: String,
    /// 行き先を除いた路線名（例: "小田急小田原線急行"）
    pub line: String,
    /// 例: "新宿行"
    pub destination: String,
    /// 例: "4番線"
    pub platform: String,
}

#[derive(Debug, Clone)]
pub struct SearchResult {
    pub routes: Vec<Route>,
    /// 時刻表データの出典表記（交通新聞社など）
    pub notice: String,
    /// ブラウザで同じ検索結果を開く URL
    pub web_url: String,
}

pub async fn search(client: &reqwest::Client, from: &str, to: &str, now: DateTime<Tz>) -> anyhow::Result<SearchResult> {
    let minute = now.minute();
    let query = [
        ("from", from.to_string()),
        ("to", to.to_string()),
        // 1 = 出発時刻指定
        ("type", "1".to_string()),
        ("y", now.year().to_string()),
        ("m", format!("{:02}", now.month())),
        ("d", format!("{:02}", now.day())),
        ("hh", format!("{:02}", now.hour())),
        ("m1", (minute / 10).to_string()),
        ("m2", (minute % 10).to_string()),
        // IC 運賃・特急を使う・歩く速度は普通・到着が早い順
        ("ticket", "ic".to_string()),
        ("expkind", "1".to_string()),
        ("ws", "3".to_string()),
        ("s", "0".to_string()),
    ];
    let web_url = reqwest::Url::parse_with_params(ENDPOINT, &query)?.to_string();
    let html = client
        .get(&web_url)
        .send()
        .await
        .map_err(|e| e.without_url())
        .context("Yahoo!乗換案内へのリクエストに失敗")?
        .error_for_status()
        .map_err(|e| e.without_url())
        .context("Yahoo!乗換案内がエラーを返しました")?
        .text()
        .await?;
    let mut result = parse(&html)?;
    result.web_url = web_url;
    Ok(result)
}

#[derive(Deserialize)]
struct NextData {
    props: Props,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Props {
    page_props: PageProps,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageProps {
    navi_search_param: Option<NaviSearchParam>,
    kousyou_result: Option<KousyouResult>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NaviSearchParam {
    #[serde(default, deserialize_with = "null_as_default")]
    feature_info_list: Vec<FeatureInfo>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FeatureInfo {
    summary_info: SummaryInfo,
    #[serde(default, deserialize_with = "null_as_default")]
    edge_info_list: Vec<EdgeInfo>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SummaryInfo {
    departure_time: String,
    arrival_time: String,
    total_time: String,
    #[serde(default)]
    total_price: Option<String>,
    #[serde(default)]
    transfer_count: Option<String>,
}

/// 経路上の「地点」。その地点から乗る路線と、到着/出発時刻を持つ
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EdgeInfo {
    station_name: String,
    #[serde(default, deserialize_with = "null_as_default")]
    rail_name_excluding_destination: String,
    /// 徒歩区間では null
    #[serde(default, deserialize_with = "null_as_default")]
    destination: String,
    #[serde(default, deserialize_with = "null_as_default")]
    time_info: Vec<TimeInfo>,
    #[serde(default)]
    riding_position_info: Option<RidingPosition>,
}

#[derive(Deserialize)]
struct TimeInfo {
    time: String,
    /// 1 = 出発（乗換駅）, 2 = 到着（乗換駅）, 3 = 始発駅の出発 / 終着駅の到着
    #[serde(rename = "type")]
    kind: u8,
}

#[derive(Deserialize)]
struct RidingPosition {
    /// 例: ["4", "番線"]。番線が不明な区間では [null, "情報なし"]
    #[serde(default, deserialize_with = "null_as_default")]
    departure: Vec<Option<String>>,
}

#[derive(Deserialize)]
struct KousyouResult {
    detail: Option<KousyouDetail>,
}

#[derive(Deserialize)]
struct KousyouDetail {
    #[serde(default, deserialize_with = "null_as_default")]
    kousyou: String,
}

/// ["4", "番線"] → "4番線"。番線が分からないものは空にする
fn platform(parts: &[Option<String>]) -> String {
    let joined: String = parts.iter().flatten().map(String::as_str).collect();
    if joined.contains("情報なし") || parts.first().is_some_and(Option::is_none) { String::new() } else { joined }
}

/// null を既定値（空文字・空配列）として読む
fn null_as_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

impl EdgeInfo {
    fn time(&self, kinds: &[u8]) -> String {
        self.time_info.iter().find(|t| kinds.contains(&t.kind)).map(|t| t.time.clone()).unwrap_or_default()
    }
}

fn next_data_json(html: &str) -> Option<&str> {
    const START: &str = r#"<script id="__NEXT_DATA__" type="application/json">"#;
    let start = html.find(START)? + START.len();
    let end = start + html[start..].find("</script>")?;
    Some(&html[start..end])
}

pub fn parse(html: &str) -> anyhow::Result<SearchResult> {
    let json = next_data_json(html).context("検索結果のデータが見つかりません（ページ構造が変わった可能性）")?;
    let data: NextData = serde_json::from_str(json).context("検索結果のデータを解釈できません")?;
    let pp = data.props.page_props;
    let features = pp
        .navi_search_param
        .context("経路が見つかりません（駅名を確認してください）")?
        .feature_info_list;
    anyhow::ensure!(!features.is_empty(), "経路が見つかりません（駅名を確認してください）");

    let routes = features
        .into_iter()
        .map(|f| {
            let e = &f.edge_info_list;
            let legs = e
                .windows(2)
                .map(|w| Leg {
                    from: w[0].station_name.clone(),
                    to: w[1].station_name.clone(),
                    departure: w[0].time(&[1, 3]),
                    arrival: w[1].time(&[2, 3]),
                    line: w[0].rail_name_excluding_destination.clone(),
                    destination: w[0].destination.clone(),
                    platform: w[0]
                        .riding_position_info
                        .as_ref()
                        .map(|r| platform(&r.departure))
                        .unwrap_or_default(),
                })
                .collect();
            Route {
                departure: f.summary_info.departure_time,
                arrival: f.summary_info.arrival_time,
                total_time: f.summary_info.total_time,
                fare: f.summary_info.total_price.unwrap_or_default(),
                transfers: f.summary_info.transfer_count.and_then(|c| c.parse().ok()).unwrap_or(0),
                legs,
            }
        })
        .collect();

    let notice = pp
        .kousyou_result
        .and_then(|k| k.detail)
        .map(|d| d.kousyou.replace("<br>", " "))
        .unwrap_or_default();

    Ok(SearchResult { routes, notice, web_url: String::new() })
}

/// まだ出発していない経路か（深夜 0 時またぎを考慮し、12 時間以上前の時刻は翌日とみなす）
pub fn is_upcoming(departure: &str, now: NaiveTime) -> bool {
    let Ok(dep) = NaiveTime::parse_from_str(departure, "%H:%M") else {
        return true;
    };
    let diff = dep.signed_duration_since(now).num_minutes();
    diff >= 0 || diff < -12 * 60
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-11-29 時点の実ページ（町田→東京）の __NEXT_DATA__ から必要な部分だけ抜粋
    const SAMPLE: &str = r#"<html><script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{
      "naviSearchParam":{"featureInfoList":[
        {"summaryInfo":{"departureTime":"09:49","arrivalTime":"10:47","totalTime":"58分","totalPrice":"640","transferCount":"1"},
         "edgeInfoList":[
          {"stationName":"町田","railNameExcludingDestination":"小田急小田原線急行","destination":"新宿行","timeInfo":[{"time":"09:49","type":3}],"ridingPositionInfo":{"departure":["4","番線"],"arrival":["6","番線"],"position":[]}},
          {"stationName":"新宿","railNameExcludingDestination":"ＪＲ中央線快速","destination":"東京行","timeInfo":[{"time":"10:26","type":2},{"time":"10:33","type":1}],"ridingPositionInfo":{"departure":["8","番線"],"arrival":["1","番線"],"position":[]}},
          {"stationName":"東京","railNameExcludingDestination":"ＪＲ中央線快速","destination":"東京行","timeInfo":[{"time":"10:47","type":3}]}
         ]}
      ]},
      "kousyouResult":{"detail":{"kousyou":"交承 平成25年77号 ＪＲデータの内容は<br>…"}}
    }}}</script></html>"#;

    #[test]
    fn parses_route_with_transfer() {
        let r = parse(SAMPLE).unwrap();
        assert_eq!(r.routes.len(), 1);
        let route = &r.routes[0];
        assert_eq!((route.departure.as_str(), route.arrival.as_str()), ("09:49", "10:47"));
        assert_eq!(route.transfers, 1);
        assert_eq!(route.fare, "640");
        assert_eq!(route.legs.len(), 2);
        let l0 = &route.legs[0];
        assert_eq!((l0.from.as_str(), l0.to.as_str()), ("町田", "新宿"));
        assert_eq!((l0.departure.as_str(), l0.arrival.as_str()), ("09:49", "10:26"));
        assert_eq!(l0.line, "小田急小田原線急行");
        assert_eq!(l0.platform, "4番線");
        let l1 = &route.legs[1];
        assert_eq!((l1.departure.as_str(), l1.arrival.as_str()), ("10:33", "10:47"));
        assert_eq!(l1.line, "ＪＲ中央線快速");
        assert!(r.notice.starts_with("交承") && !r.notice.contains("<br>"));
    }

    #[test]
    fn walking_leg_with_null_destination() {
        // 2026-11-29 時点の実ページ（新宿→多摩センター）。乗換駅間の徒歩区間は destination が null
        let html = r#"<script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"naviSearchParam":{"featureInfoList":[
          {"summaryInfo":{"departureTime":"10:00","arrivalTime":"10:40","totalTime":"40分","totalPrice":"336","transferCount":"0"},
           "edgeInfoList":[
            {"stationName":"新宿","railNameExcludingDestination":"京王線特急","destination":"京王八王子行","timeInfo":[{"time":"10:00","type":3}],"ridingPositionInfo":null},
            {"stationName":"京王多摩センター","railNameExcludingDestination":"徒歩","destination":null,"timeInfo":[{"time":"10:35","type":2},{"time":"10:35","type":1}]},
            {"stationName":"多摩センター","railNameExcludingDestination":"徒歩","destination":null,"timeInfo":[{"time":"10:40","type":3}]}
           ]}]}}}}</script>"#;
        let r = parse(html).unwrap();
        let legs = &r.routes[0].legs;
        assert_eq!(legs.len(), 2);
        assert_eq!(legs[1].line, "徒歩");
        assert_eq!(legs[1].destination, "");
        assert_eq!(legs[0].platform, "");
    }

    #[test]
    fn unknown_platform_is_empty() {
        // 2026-11-29 時点の実ページ（新百合ヶ丘→小田急多摩センター）。番線不明の区間は [null, "情報なし"]
        assert_eq!(platform(&[None, Some("情報なし".into())]), "");
        assert_eq!(platform(&[Some("4".into()), Some("番線".into())]), "4番線");
        let html = r#"<script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"naviSearchParam":{"featureInfoList":[
          {"summaryInfo":{"departureTime":"12:01","arrivalTime":"12:13","totalTime":"12分","totalPrice":"178","transferCount":"0"},
           "edgeInfoList":[
            {"stationName":"新百合ヶ丘","railNameExcludingDestination":"小田急多摩線","destination":"唐木田行","timeInfo":[{"time":"12:01","type":3}],"ridingPositionInfo":{"departure":[null,"情報なし"],"arrival":[null,"情報なし"],"position":[]}},
            {"stationName":"小田急多摩センター","railNameExcludingDestination":"小田急多摩線","destination":"唐木田行","timeInfo":[{"time":"12:13","type":3}],"ridingPositionInfo":{"departure":[null,"情報なし"],"arrival":[null,"情報なし"],"position":[]}}
           ]}]}}}}</script>"#;
        let r = parse(html).unwrap();
        assert_eq!(r.routes[0].legs[0].platform, "");
    }

    #[test]
    fn no_routes_is_error() {
        let html = r#"<script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"naviSearchParam":{"featureInfoList":[]}}}}</script>"#;
        assert!(parse(html).is_err());
        assert!(parse("<html></html>").is_err());
    }

    #[test]
    fn upcoming_handles_midnight() {
        let t = |s: &str| NaiveTime::parse_from_str(s, "%H:%M").unwrap();
        assert!(is_upcoming("07:12", t("07:10")));
        assert!(is_upcoming("07:10", t("07:10")));
        assert!(!is_upcoming("07:05", t("07:10")));
        assert!(is_upcoming("00:05", t("23:50")), "日付をまたいだ終電後の便");
    }
}
