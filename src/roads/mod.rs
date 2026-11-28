//! 道路交通情報。
//! - 高速道路の事故・通行止め・規制: Yahoo!道路交通情報（情報: JARTIC）の一覧ページ
//! - 車の所要時間（渋滞考慮）: Google Routes API

pub mod google;
pub mod yahoo;

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate};
use chrono_tz::Tz;

/// 取得結果と取得時刻・エラーをまとめたキャッシュの 1 項目
#[derive(Debug, Clone)]
pub struct Cached<T> {
    pub value: Option<T>,
    pub fetched_at: Option<DateTime<Tz>>,
    pub error: Option<String>,
}

impl<T> Default for Cached<T> {
    fn default() -> Self {
        Self { value: None, fetched_at: None, error: None }
    }
}

#[derive(Default)]
pub struct RoadCache {
    /// 道路 ID → 事故・規制情報
    pub roads: HashMap<String, Cached<yahoo::RoadStatus>>,
    /// "出発→到着" → 車の所要時間
    pub drives: HashMap<String, Cached<google::DriveTime>>,
    /// Google API の当日の呼び出し回数（日付が変わったらリセット）
    pub google_calls: (Option<NaiveDate>, u32),
}

impl RoadCache {
    /// 1 日の上限に達していなければ呼び出し回数を 1 増やして true を返す
    pub fn take_google_quota(&mut self, today: NaiveDate, daily_limit: u32) -> bool {
        if self.google_calls.0 != Some(today) {
            self.google_calls = (Some(today), 0);
        }
        if self.google_calls.1 >= daily_limit {
            return false;
        }
        self.google_calls.1 += 1;
        true
    }
}

pub fn drive_key(from: &str, to: &str) -> String {
    format!("{from}→{to}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_quota_resets_daily() {
        let mut c = RoadCache::default();
        let d1 = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        assert!(c.take_google_quota(d1, 2));
        assert!(c.take_google_quota(d1, 2));
        assert!(!c.take_google_quota(d1, 2), "上限を超えたら呼ばない");
        assert!(c.take_google_quota(d2, 2), "翌日はリセット");
    }
}
