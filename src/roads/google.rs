//! Google Routes API（computeRoutes）で、渋滞を考慮した車の所要時間を取る。
//! routingPreference=TRAFFIC_AWARE は料金区分「Compute Routes Pro」（月 5,000 回まで無料）。
//! API キーはリクエストヘッダーで送り、URL やエラーメッセージには含めない。

use anyhow::Context;
use serde::Deserialize;
use serde_json::json;

const ENDPOINT: &str = "https://routes.googleapis.com/directions/v2:computeRoutes";
const FIELD_MASK: &str = "routes.duration,routes.staticDuration,routes.distanceMeters,routes.description";

#[derive(Debug, Clone, PartialEq)]
pub struct DriveTime {
    /// 渋滞を考慮した所要時間（秒）
    pub duration_secs: u64,
    /// 交通状況を考慮しない所要時間（秒）。「ふだん」の目安
    pub static_secs: Option<u64>,
    pub distance_m: Option<u64>,
    /// 経路の概要（例: "国道246号"）
    pub description: String,
}

impl DriveTime {
    /// ふだんより何分多いか（少ない場合は 0）
    pub fn delay_minutes(&self) -> u64 {
        self.static_secs.map_or(0, |s| self.duration_secs.saturating_sub(s) / 60)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Response {
    #[serde(default)]
    routes: Vec<RawRoute>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRoute {
    duration: Option<String>,
    static_duration: Option<String>,
    distance_meters: Option<u64>,
    #[serde(default)]
    description: String,
}

#[derive(Deserialize)]
struct ErrorBody {
    error: ErrorDetail,
}

#[derive(Deserialize)]
struct ErrorDetail {
    #[serde(default)]
    message: String,
    #[serde(default)]
    status: String,
    /// 拒否理由（SERVICE_DISABLED / API_KEY_SERVICE_BLOCKED / BILLING_DISABLED など）
    #[serde(default)]
    details: Vec<ErrorInfo>,
}

#[derive(Deserialize)]
struct ErrorInfo {
    #[serde(default)]
    reason: Option<String>,
}

/// エラーレスポンスを「状態 理由 メッセージ」の 1 行にまとめる
fn describe_error(text: &str) -> String {
    let Ok(e) = serde_json::from_str::<ErrorBody>(text) else {
        return String::new();
    };
    let reasons: Vec<String> = e.error.details.into_iter().filter_map(|d| d.reason).collect();
    let mut out = e.error.status;
    if !reasons.is_empty() {
        out.push_str(&format!(" [{}]", reasons.join(", ")));
    }
    out.push(' ');
    out.push_str(&e.error.message);
    out
}

/// "1234s" → 1234
fn parse_secs(s: &str) -> Option<u64> {
    s.strip_suffix('s')?.split('.').next()?.parse().ok()
}

pub async fn fetch(client: &reqwest::Client, api_key: &str, from: &str, to: &str) -> anyhow::Result<DriveTime> {
    let body = json!({
        "origin": { "address": from },
        "destination": { "address": to },
        "travelMode": "DRIVE",
        "routingPreference": "TRAFFIC_AWARE",
        "languageCode": "ja-JP",
        "regionCode": "JP",
        "units": "METRIC",
    });
    let res = client
        .post(ENDPOINT)
        .header("X-Goog-Api-Key", api_key)
        .header("X-Goog-FieldMask", FIELD_MASK)
        .json(&body)
        .send()
        .await
        .map_err(|e| e.without_url())
        .context("Google Routes API へのリクエストに失敗")?;
    let status = res.status();
    let text = res.text().await?;
    if !status.is_success() {
        let detail = describe_error(&text);
        anyhow::bail!("Google Routes API がエラーを返しました（HTTP {status}）{detail}");
    }
    parse(&text)
}

pub fn parse(json: &str) -> anyhow::Result<DriveTime> {
    let res: Response = serde_json::from_str(json).context("Google Routes API のレスポンスを解釈できません")?;
    let route = res.routes.into_iter().next().context("経路が見つかりません（出発地・目的地を確認してください）")?;
    Ok(DriveTime {
        duration_secs: route.duration.as_deref().and_then(parse_secs).context("所要時間がありません")?,
        static_secs: route.static_duration.as_deref().and_then(parse_secs),
        distance_m: route.distance_meters,
        description: route.description,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_route() {
        // Routes API のレスポンス形式（ドキュメントの例に合わせたもの。実キーでは未検証）
        let d = parse(r#"{"routes":[{"distanceMeters":18234,"duration":"2160s","staticDuration":"1680s","description":"国道246号"}]}"#).unwrap();
        assert_eq!(d.duration_secs, 2160);
        assert_eq!(d.static_secs, Some(1680));
        assert_eq!(d.distance_m, Some(18234));
        assert_eq!(d.delay_minutes(), 8);
    }

    #[test]
    fn error_includes_reason() {
        let body = r#"{"error":{"code":403,"message":"Requests to this API are blocked.","status":"PERMISSION_DENIED","details":[{"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":"API_KEY_SERVICE_BLOCKED","domain":"googleapis.com"}]}}"#;
        assert_eq!(describe_error(body), "PERMISSION_DENIED [API_KEY_SERVICE_BLOCKED] Requests to this API are blocked.");
        assert_eq!(describe_error("not json"), "");
    }

    #[test]
    fn no_route_is_error() {
        assert!(parse(r#"{}"#).is_err());
        assert!(parse(r#"{"routes":[]}"#).is_err());
    }

    #[test]
    fn faster_than_usual_is_zero_delay() {
        let d = DriveTime { duration_secs: 1000, static_secs: Some(1200), distance_m: None, description: String::new() };
        assert_eq!(d.delay_minutes(), 0);
        assert_eq!(parse_secs("12.5s"), Some(12));
    }
}
