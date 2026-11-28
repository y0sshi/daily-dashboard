//! Open-Meteo から天気予報を取得する。

use anyhow::Context;
use chrono::{NaiveDate, NaiveDateTime, Timelike};
use serde::Deserialize;

const ENDPOINT: &str = "https://api.open-meteo.com/v1/forecast";

#[derive(Debug, Clone)]
pub struct Forecast {
    pub current: Current,
    pub hours: Vec<Hour>,
    pub days: Vec<Day>,
}

#[derive(Debug, Clone)]
pub struct Current {
    pub temperature: f64,
    pub apparent: f64,
    pub weather_code: u8,
}

#[derive(Debug, Clone)]
pub struct Hour {
    /// 現地時刻（Asia/Tokyo）
    pub time: NaiveDateTime,
    pub temperature: f64,
    pub apparent: f64,
    /// 相対湿度（%）
    pub humidity: f64,
    pub precip_prob: f64,
    pub precip_mm: f64,
    pub weather_code: u8,
    /// km/h
    pub wind_speed: f64,
}

#[derive(Debug, Clone)]
pub struct Day {
    pub date: NaiveDate,
    pub weather_code: u8,
    pub max: f64,
    pub min: f64,
    pub precip_prob_max: f64,
}

impl Forecast {
    /// 指定日の start_hour〜end_hour（両端含む）の時間別予報
    pub fn hours_between(&self, date: NaiveDate, start_hour: u32, end_hour: u32) -> Vec<&Hour> {
        self.hours
            .iter()
            .filter(|h| h.time.date() == date && (start_hour..=end_hour).contains(&h.time.hour()))
            .collect()
    }

    pub fn day(&self, date: NaiveDate) -> Option<&Day> {
        self.days.iter().find(|d| d.date == date)
    }
}

#[derive(Deserialize)]
struct RawResponse {
    current: RawCurrent,
    hourly: RawHourly,
    daily: RawDaily,
}

#[derive(Deserialize)]
struct RawCurrent {
    temperature_2m: f64,
    apparent_temperature: f64,
    weather_code: u8,
}

#[derive(Deserialize)]
struct RawHourly {
    time: Vec<String>,
    temperature_2m: Vec<Option<f64>>,
    apparent_temperature: Vec<Option<f64>>,
    relative_humidity_2m: Vec<Option<f64>>,
    precipitation_probability: Vec<Option<f64>>,
    precipitation: Vec<Option<f64>>,
    weather_code: Vec<Option<u8>>,
    wind_speed_10m: Vec<Option<f64>>,
}

#[derive(Deserialize)]
struct RawDaily {
    time: Vec<String>,
    weather_code: Vec<Option<u8>>,
    temperature_2m_max: Vec<Option<f64>>,
    temperature_2m_min: Vec<Option<f64>>,
    precipitation_probability_max: Vec<Option<f64>>,
}

pub async fn fetch(client: &reqwest::Client, latitude: f64, longitude: f64) -> anyhow::Result<Forecast> {
    let raw: RawResponse = client
        .get(ENDPOINT)
        .query(&[
            ("latitude", latitude.to_string()),
            ("longitude", longitude.to_string()),
            ("timezone", "Asia/Tokyo".to_string()),
            ("current", "temperature_2m,apparent_temperature,weather_code".to_string()),
            (
                "hourly",
                "temperature_2m,apparent_temperature,relative_humidity_2m,precipitation_probability,precipitation,weather_code,wind_speed_10m"
                    .to_string(),
            ),
            (
                "daily",
                "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max".to_string(),
            ),
            ("forecast_days", "3".to_string()),
        ])
        .send()
        .await
        .context("Open-Meteo へのリクエストに失敗")?
        .error_for_status()
        .context("Open-Meteo がエラーを返しました")?
        .json()
        .await
        .context("Open-Meteo のレスポンスを解釈できません")?;
    Ok(convert(raw))
}

fn convert(raw: RawResponse) -> Forecast {
    let h = raw.hourly;
    let hours = h
        .time
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            let time = NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M").ok()?;
            let temperature = (*h.temperature_2m.get(i)?)?;
            Some(Hour {
                time,
                temperature,
                apparent: h.apparent_temperature.get(i).copied().flatten().unwrap_or(temperature),
                humidity: h.relative_humidity_2m.get(i).copied().flatten().unwrap_or(0.0),
                precip_prob: h.precipitation_probability.get(i).copied().flatten().unwrap_or(0.0),
                precip_mm: h.precipitation.get(i).copied().flatten().unwrap_or(0.0),
                weather_code: h.weather_code.get(i).copied().flatten().unwrap_or(0),
                wind_speed: h.wind_speed_10m.get(i).copied().flatten().unwrap_or(0.0),
            })
        })
        .collect();

    let d = raw.daily;
    let days = d
        .time
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            Some(Day {
                date: NaiveDate::parse_from_str(t, "%Y-%m-%d").ok()?,
                weather_code: d.weather_code.get(i).copied().flatten().unwrap_or(0),
                max: (*d.temperature_2m_max.get(i)?)?,
                min: (*d.temperature_2m_min.get(i)?)?,
                precip_prob_max: d.precipitation_probability_max.get(i).copied().flatten().unwrap_or(0.0),
            })
        })
        .collect();

    Forecast {
        current: Current {
            temperature: raw.current.temperature_2m,
            apparent: raw.current.apparent_temperature,
            weather_code: raw.current.weather_code,
        },
        hours,
        days,
    }
}

/// WMO 天気コード → (絵文字, 日本語ラベル)
pub fn describe(code: u8) -> (&'static str, &'static str) {
    match code {
        0 => ("☀️", "快晴"),
        1 => ("🌤️", "晴れ"),
        2 => ("⛅", "晴れ時々くもり"),
        3 => ("☁️", "くもり"),
        45 | 48 => ("🌫️", "霧"),
        51 | 53 | 55 => ("🌦️", "霧雨"),
        56 | 57 => ("🌧️", "着氷性の霧雨"),
        61 => ("🌧️", "小雨"),
        63 => ("🌧️", "雨"),
        65 => ("🌧️", "強い雨"),
        66 | 67 => ("🌧️", "着氷性の雨"),
        71 => ("🌨️", "小雪"),
        73 => ("❄️", "雪"),
        75 => ("❄️", "大雪"),
        77 => ("🌨️", "霧雪"),
        80 | 81 => ("🌦️", "にわか雨"),
        82 => ("⛈️", "激しいにわか雨"),
        85 | 86 => ("🌨️", "にわか雪"),
        95 => ("⛈️", "雷雨"),
        96 | 99 => ("⛈️", "雷雨（ひょう）"),
        _ => ("❔", "不明"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_sample_response() {
        // 実際の Open-Meteo レスポンスを縮めたもの
        let json = r#"{
          "current": {"time":"2026-11-29T00:00","temperature_2m":12.5,"apparent_temperature":11.3,"weather_code":0},
          "hourly": {
            "time": ["2026-11-29T06:00","2026-11-29T07:00","2026-11-29T08:00"],
            "temperature_2m": [9.1, 9.2, null],
            "apparent_temperature": [6.9, 6.8, 7.1],
            "relative_humidity_2m": [80, 78, 70],
            "precipitation_probability": [35, null, 11],
            "precipitation": [0.0, 0.0, 0.0],
            "weather_code": [3, 3, 2],
            "wind_speed_10m": [3.9, 4.1, 5.0]
          },
          "daily": {
            "time": ["2026-11-29"],
            "weather_code": [3],
            "temperature_2m_max": [13.1],
            "temperature_2m_min": [6.9],
            "precipitation_probability_max": [35]
          }
        }"#;
        let raw: RawResponse = serde_json::from_str(json).unwrap();
        let f = convert(raw);
        assert_eq!(f.hours.len(), 2, "気温が null の時間は捨てる");
        assert_eq!(f.hours[1].precip_prob, 0.0);
        assert_eq!(f.hours[0].humidity, 80.0);
        let date = NaiveDate::from_ymd_opt(2026, 11, 29).unwrap();
        assert_eq!(f.hours_between(date, 7, 21).len(), 1);
        assert_eq!(f.day(date).unwrap().max, 13.1);
    }
}
