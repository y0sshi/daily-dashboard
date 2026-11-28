//! 雨具・服装の判定ルール。しきい値はこのファイルにまとめる。

use chrono::Timelike;

use crate::weather::Hour;

/// 降水確率がこれ以上なら傘が必要
const UMBRELLA_PROB_NEEDED: f64 = 50.0;
/// 降水確率がこれ以上なら折りたたみ傘
const UMBRELLA_PROB_FOLDING: f64 = 30.0;
/// 外出時間帯の合計降水量（mm）がこれ以上なら傘が必要
const UMBRELLA_MM_NEEDED: f64 = 1.0;
/// 外出時間帯の合計降水量（mm）がこれ以上なら折りたたみ傘
const UMBRELLA_MM_FOLDING: f64 = 0.2;

/// 体感温度の最低値（℃）がこの値未満なら、その服装
const CLOTHING_BY_MIN_APPARENT: &[(f64, &str)] = &[
    (3.0, "ダウンコート＋マフラー・手袋"),
    (8.0, "厚手のコート"),
    (13.0, "コートかジャケット＋セーター"),
    (18.0, "薄手のジャケットやカーディガン"),
    (23.0, "長袖シャツ"),
    (27.0, "半袖＋羽織るもの"),
];
const CLOTHING_HOT: &str = "半袖・涼しい服装";

/// 最高気温と最低体感温度の差がこれ以上なら重ね着を勧める
const LAYERING_DIFF: f64 = 8.0;
/// 風速（km/h）がこれ以上なら注意
const WINDY_KMH: f64 = 30.0;
/// 最高気温がこれ以上なら熱中症に注意
const HEAT_TEMP: f64 = 30.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UmbrellaLevel {
    NotNeeded,
    Folding,
    Needed,
}

#[derive(Debug, Clone)]
pub struct UmbrellaAdvice {
    pub level: UmbrellaLevel,
    pub max_prob: f64,
    pub total_mm: f64,
    /// 雨の可能性が出てくる最初の時刻（時）
    pub from_hour: Option<u32>,
}

pub fn umbrella(hours: &[&Hour]) -> UmbrellaAdvice {
    let max_prob = hours.iter().map(|h| h.precip_prob).fold(0.0, f64::max);
    let total_mm: f64 = hours.iter().map(|h| h.precip_mm).sum();

    let level = if max_prob >= UMBRELLA_PROB_NEEDED || total_mm >= UMBRELLA_MM_NEEDED {
        UmbrellaLevel::Needed
    } else if max_prob >= UMBRELLA_PROB_FOLDING || total_mm >= UMBRELLA_MM_FOLDING {
        UmbrellaLevel::Folding
    } else {
        UmbrellaLevel::NotNeeded
    };

    let from_hour = match level {
        UmbrellaLevel::NotNeeded => None,
        _ => hours
            .iter()
            .find(|h| h.precip_prob >= UMBRELLA_PROB_FOLDING || h.precip_mm > 0.0)
            .map(|h| h.time.hour()),
    };

    UmbrellaAdvice { level, max_prob, total_mm, from_hour }
}

#[derive(Debug, Clone)]
pub struct ClothingAdvice {
    pub summary: &'static str,
    pub notes: Vec<String>,
}

pub fn clothing(hours: &[&Hour]) -> Option<ClothingAdvice> {
    if hours.is_empty() {
        return None;
    }
    let min_apparent = hours.iter().map(|h| h.apparent).fold(f64::INFINITY, f64::min);
    let max_temp = hours.iter().map(|h| h.temperature).fold(f64::NEG_INFINITY, f64::max);
    let max_wind = hours.iter().map(|h| h.wind_speed).fold(0.0, f64::max);

    let summary = CLOTHING_BY_MIN_APPARENT
        .iter()
        .find(|(limit, _)| min_apparent < *limit)
        .map(|(_, s)| *s)
        .unwrap_or(CLOTHING_HOT);

    let mut notes = Vec::new();
    if max_temp - min_apparent >= LAYERING_DIFF {
        notes.push("寒暖差が大きいので脱ぎ着しやすい重ね着を".to_string());
    }
    if max_wind >= WINDY_KMH {
        notes.push("風が強め。体感はさらに低くなります".to_string());
    }
    if max_temp >= HEAT_TEMP {
        notes.push("暑くなります。水分補給と熱中症に注意".to_string());
    }

    Some(ClothingAdvice { summary, notes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn hour(h: u32, temp: f64, apparent: f64, prob: f64, mm: f64, wind: f64) -> Hour {
        Hour {
            time: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap().and_hms_opt(h, 0, 0).unwrap(),
            temperature: temp,
            apparent,
            humidity: 60.0,
            precip_prob: prob,
            precip_mm: mm,
            weather_code: 0,
            wind_speed: wind,
        }
    }

    fn refs(v: &[Hour]) -> Vec<&Hour> {
        v.iter().collect()
    }

    #[test]
    fn umbrella_thresholds() {
        let dry = [hour(7, 10.0, 9.0, 29.0, 0.0, 0.0)];
        assert_eq!(umbrella(&refs(&dry)).level, UmbrellaLevel::NotNeeded);

        let folding = [hour(7, 10.0, 9.0, 30.0, 0.0, 0.0)];
        assert_eq!(umbrella(&refs(&folding)).level, UmbrellaLevel::Folding);

        let needed = [hour(7, 10.0, 9.0, 50.0, 0.0, 0.0)];
        assert_eq!(umbrella(&refs(&needed)).level, UmbrellaLevel::Needed);

        let drizzle = [hour(7, 10.0, 9.0, 10.0, 0.2, 0.0)];
        assert_eq!(umbrella(&refs(&drizzle)).level, UmbrellaLevel::Folding);

        let wet = [hour(7, 10.0, 9.0, 10.0, 0.6, 0.0), hour(8, 10.0, 9.0, 10.0, 0.4, 0.0)];
        assert_eq!(umbrella(&refs(&wet)).level, UmbrellaLevel::Needed);
    }

    #[test]
    fn evening_rain_is_caught() {
        let day = [
            hour(7, 10.0, 9.0, 0.0, 0.0, 0.0),
            hour(12, 14.0, 13.0, 10.0, 0.0, 0.0),
            hour(19, 9.0, 7.0, 70.0, 1.5, 0.0),
        ];
        let a = umbrella(&refs(&day));
        assert_eq!(a.level, UmbrellaLevel::Needed);
        assert_eq!(a.from_hour, Some(19));
    }

    #[test]
    fn clothing_boundaries() {
        let at = |app: f64| clothing(&refs(&[hour(7, app, app, 0.0, 0.0, 0.0)])).unwrap().summary;
        assert_eq!(at(2.9), "ダウンコート＋マフラー・手袋");
        assert_eq!(at(3.0), "厚手のコート");
        assert_eq!(at(12.9), "コートかジャケット＋セーター");
        assert_eq!(at(22.9), "長袖シャツ");
        assert_eq!(at(27.0), CLOTHING_HOT);
    }

    #[test]
    fn clothing_notes() {
        let day = [hour(7, 6.0, 4.0, 0.0, 0.0, 35.0), hour(14, 13.0, 12.0, 0.0, 0.0, 10.0)];
        let a = clothing(&refs(&day)).unwrap();
        assert_eq!(a.notes.len(), 2, "{:?}", a.notes);
        assert!(clothing(&[]).is_none());
    }
}
