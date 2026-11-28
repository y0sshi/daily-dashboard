//! 鉄道の運行情報。路線ごとに取得元（Yahoo!路線情報 / ODPT）を切り替える。

mod odpt;
mod yahoo;

use std::collections::HashMap;

use chrono::DateTime;
use chrono_tz::Tz;

use crate::config::{LineConfig, LineSource};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Normal,
    /// 平常運転以外の情報（運転再開、ダイヤ変更など）
    Info,
    Delay,
    Suspended,
}

impl Level {
    /// 見出しと本文から重大度を推定する。
    /// 見出しが「その他」でも本文が「運転を見合わせています」のことがあるので、平常でなければ本文も見る。
    /// （平常時の本文「事故・遅延に関する情報はありません」は見ない）
    pub fn classify(title: &str, detail: &str, normal: bool) -> Self {
        if let Some(level) = Self::from_keywords(title) {
            return level;
        }
        if normal || title.contains("平常") {
            return Level::Normal;
        }
        Self::from_keywords(detail).unwrap_or(Level::Info)
    }

    fn from_keywords(s: &str) -> Option<Self> {
        if s.contains("見合わせ") || s.contains("運休") || s.contains("運転中止") {
            Some(Level::Suspended)
        } else if s.contains("遅延") || s.contains("遅れ") || s.contains("乱れ") {
            Some(Level::Delay)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone)]
pub struct LineStatus {
    pub level: Level,
    /// 「平常運転」「遅延」「運転見合わせ」など
    pub title: String,
    pub detail: String,
    pub source_label: &'static str,
    pub source_url: String,
}

#[derive(Default)]
pub struct TrainCache {
    /// 路線 ID → 最後に取得できた状態
    pub statuses: HashMap<String, LineStatus>,
    /// 路線 ID → 直近の取得エラー（成功したら消す）
    pub errors: HashMap<String, String>,
    pub fetched_at: Option<DateTime<Tz>>,
}

pub struct Fetcher {
    pub client: reqwest::Client,
    pub odpt_key: Option<String>,
    pub odpt_endpoint: String,
}

impl Fetcher {
    pub async fn fetch(&self, line: &LineConfig) -> anyhow::Result<LineStatus> {
        match &line.source {
            LineSource::Yahoo(path) => yahoo::fetch(&self.client, path).await,
            LineSource::Odpt(railway) => {
                let key = self
                    .odpt_key
                    .as_deref()
                    .ok_or_else(|| anyhow::anyhow!("ODPT のアクセストークン（ODPT_CONSUMER_KEY）が未設定です"))?;
                odpt::fetch(&self.client, &self.odpt_endpoint, key, railway).await
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_titles() {
        let normal_text = "現在､事故･遅延に関する情報はありません。";
        assert_eq!(Level::classify("平常運転", normal_text, true), Level::Normal);
        assert_eq!(Level::classify("遅延", "", false), Level::Delay);
        assert_eq!(Level::classify("列車遅延", "", false), Level::Delay);
        assert_eq!(Level::classify("ダイヤ乱れ", "", false), Level::Delay);
        assert_eq!(Level::classify("運転見合わせ", "", false), Level::Suspended);
        assert_eq!(Level::classify("運転再開", "平常どおり運転しています。", false), Level::Info);
        assert_eq!(Level::classify("その他", "一部区間で運転を見合わせています。", false), Level::Suspended);
    }
}
