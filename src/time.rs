use chrono::{DateTime, Utc, Weekday};
use chrono_tz::{Asia::Tokyo, Tz};

/// コンテナは UTC で動くため、「今日」は必ず JST で明示的に計算する。
pub fn now_jst() -> DateTime<Tz> {
    to_jst(Utc::now())
}

pub fn to_jst(utc: DateTime<Utc>) -> DateTime<Tz> {
    utc.with_timezone(&Tokyo)
}

pub fn weekday_ja(w: Weekday) -> &'static str {
    ["月", "火", "水", "木", "金", "土", "日"][w.num_days_from_monday() as usize]
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, NaiveDate, TimeZone};

    #[test]
    fn utc_evening_is_next_day_in_jst() {
        // 2026-11-30 21:30 UTC = 2026-12-01 06:30 JST（火）
        let utc = Utc.with_ymd_and_hms(2026, 11, 30, 21, 30, 0).unwrap();
        let jst = to_jst(utc);
        assert_eq!(jst.date_naive(), NaiveDate::from_ymd_opt(2026, 12, 1).unwrap());
        assert_eq!(jst.weekday(), Weekday::Tue);
        assert_eq!(weekday_ja(jst.weekday()), "火");
    }
}
