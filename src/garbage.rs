use chrono::{Datelike, NaiveDate};

use crate::config::GarbageRule;

/// その日が「月内で何回目のその曜日か」（1〜5）
pub fn nth_weekday_of_month(date: NaiveDate) -> u32 {
    (date.day() - 1) / 7 + 1
}

impl GarbageRule {
    pub fn applies(&self, date: NaiveDate) -> bool {
        self.weekdays.contains(&date.weekday())
            && self
                .weeks
                .as_ref()
                .is_none_or(|weeks| weeks.contains(&nth_weekday_of_month(date)))
    }
}

pub fn collections_on(rules: &[GarbageRule], date: NaiveDate) -> Vec<String> {
    rules
        .iter()
        .filter(|r| r.applies(date))
        .map(|r| r.name.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Weekday;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn rule(name: &str, weekdays: &[Weekday], weeks: Option<Vec<u32>>) -> GarbageRule {
        GarbageRule { name: name.into(), weekdays: weekdays.to_vec(), weeks }
    }

    #[test]
    fn nth_weekday() {
        // 2026年12月の水曜: 2, 9, 16, 23, 30
        assert_eq!(nth_weekday_of_month(d(2026, 12, 2)), 1);
        assert_eq!(nth_weekday_of_month(d(2026, 12, 9)), 2);
        assert_eq!(nth_weekday_of_month(d(2026, 12, 23)), 4);
        assert_eq!(nth_weekday_of_month(d(2026, 12, 30)), 5);
        assert_eq!(nth_weekday_of_month(d(2026, 12, 7)), 1);
        assert_eq!(nth_weekday_of_month(d(2026, 12, 8)), 2);
    }

    #[test]
    fn weekly_rule() {
        let r = rule("可燃", &[Weekday::Mon, Weekday::Thu], None);
        assert!(r.applies(d(2026, 11, 30))); // 月
        assert!(r.applies(d(2026, 12, 3))); // 木
        assert!(!r.applies(d(2026, 12, 1))); // 火
    }

    #[test]
    fn second_and_fourth_wednesday() {
        let r = rule("びん缶", &[Weekday::Wed], Some(vec![2, 4]));
        assert!(!r.applies(d(2026, 12, 2)));
        assert!(r.applies(d(2026, 12, 9)));
        assert!(!r.applies(d(2026, 12, 16)));
        assert!(r.applies(d(2026, 12, 23)));
        assert!(!r.applies(d(2026, 12, 30))); // 第5水曜は対象外
        assert!(!r.applies(d(2026, 12, 10))); // 第2木曜は対象外
    }

    #[test]
    fn month_boundary() {
        // 2027年1月の水曜: 6, 13, 20, 27 → 第2は13
        let r = rule("びん缶", &[Weekday::Wed], Some(vec![2]));
        assert!(!r.applies(d(2027, 1, 6)));
        assert!(r.applies(d(2027, 1, 13)));
    }

    #[test]
    fn fifth_occurrence_rule() {
        let r = rule("臨時", &[Weekday::Wed], Some(vec![5]));
        assert!(r.applies(d(2026, 12, 30)));
        assert!(!r.applies(d(2026, 12, 23)));
    }

    #[test]
    fn collections_lists_names() {
        let rules = vec![
            rule("可燃", &[Weekday::Wed], None),
            rule("びん缶", &[Weekday::Wed], Some(vec![2, 4])),
        ];
        assert_eq!(collections_on(&rules, d(2026, 12, 9)), vec!["可燃", "びん缶"]);
        assert_eq!(collections_on(&rules, d(2026, 12, 2)), vec!["可燃"]);
        assert!(collections_on(&rules, d(2026, 12, 1)).is_empty());
    }
}
