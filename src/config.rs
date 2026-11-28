use std::path::Path;

use anyhow::Context;
use chrono::Weekday;
use serde::{Deserialize, Deserializer};

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub server: ServerConfig,
    pub household: Household,
    #[serde(default)]
    pub members: Vec<Member>,
    /// 運行情報を表示できる路線の一覧（メンバーはここから選ぶ）
    #[serde(default)]
    pub lines: Vec<LineConfig>,
    /// 事故・規制情報を表示できる高速道路の一覧（メンバーはここから選ぶ）
    #[serde(default)]
    pub roads: Vec<RoadConfig>,
    #[serde(default)]
    pub google: GoogleConfig,
}

/// 高速道路（Yahoo!道路交通情報の一覧ページ）
#[derive(Debug, Clone, Deserialize)]
pub struct RoadConfig {
    pub id: String,
    pub name: String,
    /// https://roadway.yahoo.co.jp/traffic/{yahoo}/list の {yahoo} 部分
    /// （例: "road/1031008"＝東名高速、"urbanexway/1/road/2027230"＝首都高湾岸線）
    pub yahoo: String,
}

/// Google Routes API（車の所要時間）。API キーは環境変数 GOOGLE_MAPS_API_KEY
#[derive(Debug, Clone, Deserialize)]
pub struct GoogleConfig {
    /// 1 日に呼び出す上限（無料枠の超過を防ぐ）。渋滞考慮の経路計算は月 5,000 回まで無料
    #[serde(default = "default_google_daily_limit")]
    pub daily_limit: u32,
    /// 外出時間帯に所要時間を取り直す間隔（分）
    #[serde(default = "default_google_refresh_minutes")]
    pub refresh_minutes: u64,
    /// 渋滞マップの初期ズーム（中心は household.location）。10 で市区町村をまたぐ程度
    #[serde(default = "default_map_zoom")]
    pub map_zoom: u8,
}

impl Default for GoogleConfig {
    fn default() -> Self {
        Self {
            daily_limit: default_google_daily_limit(),
            refresh_minutes: default_google_refresh_minutes(),
            map_zoom: default_map_zoom(),
        }
    }
}

fn default_google_daily_limit() -> u32 {
    150
}

fn default_google_refresh_minutes() -> u64 {
    15
}

fn default_map_zoom() -> u8 {
    11
}

#[derive(Debug, Clone, Deserialize)]
#[serde(try_from = "RawLine")]
pub struct LineConfig {
    pub id: String,
    pub name: String,
    pub source: LineSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineSource {
    /// Yahoo!路線情報の "{会社コード}/{路線コード}"（例: "109/0"）
    Yahoo(String),
    /// ODPT の路線 ID（例: "odpt.Railway:TokyoMetro.Chiyoda"）
    Odpt(String),
}

#[derive(Deserialize)]
struct RawLine {
    id: String,
    name: String,
    yahoo: Option<String>,
    odpt: Option<String>,
}

impl TryFrom<RawLine> for LineConfig {
    type Error = String;

    fn try_from(r: RawLine) -> Result<Self, String> {
        let source = match (r.yahoo, r.odpt) {
            (Some(y), None) => {
                let ok = y.split('/').count() == 2
                    && y.split('/').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
                if !ok {
                    return Err(format!("路線 {:?}: yahoo は \"109/0\" の形式で指定してください", r.id));
                }
                LineSource::Yahoo(y)
            }
            (None, Some(o)) => LineSource::Odpt(o),
            _ => return Err(format!("路線 {:?}: yahoo と odpt のどちらか一方を指定してください", r.id)),
        };
        Ok(LineConfig { id: r.id, name: r.name, source })
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServerConfig {
    #[serde(default = "default_bind")]
    pub bind: String,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self { bind: default_bind() }
    }
}

fn default_bind() -> String {
    "0.0.0.0:8080".to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct Household {
    pub name: String,
    pub location: Location,
    #[serde(default)]
    pub outing: Outing,
    #[serde(default)]
    pub garbage: Vec<GarbageRule>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Location {
    pub label: String,
    pub latitude: f64,
    pub longitude: f64,
}

/// 雨具・服装を判定する外出時間帯
#[derive(Debug, Clone, Deserialize)]
pub struct Outing {
    pub start_hour: u32,
    pub end_hour: u32,
}

impl Default for Outing {
    fn default() -> Self {
        Self { start_hour: 6, end_hour: 21 }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Member {
    /// 英数字・ハイフン・アンダースコアのみ（Cookie に保存する）
    pub id: String,
    pub name: String,
    /// 運行情報を表示する路線の ID（[[lines]] の id）
    #[serde(default)]
    pub lines: Vec<String>,
    /// 乗換案内を出す区間（例: 自宅最寄り駅 → 勤務先最寄り駅）
    #[serde(default)]
    pub commutes: Vec<Commute>,
    /// 事故・規制情報を表示する高速道路の ID（[[roads]] の id）
    #[serde(default)]
    pub roads: Vec<String>,
    /// 車の所要時間を出す経路
    #[serde(default)]
    pub drives: Vec<Drive>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Drive {
    #[serde(default)]
    pub name: String,
    /// 出発地（住所や施設名。Google マップで検索できるもの）
    pub from: String,
    pub to: String,
}

impl Drive {
    pub fn label(&self) -> String {
        if self.name.is_empty() { format!("{}→{}", self.from, self.to) } else { self.name.clone() }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Commute {
    /// 表示名（省略時は「出発→到着」）
    #[serde(default)]
    pub name: String,
    /// 出発駅（Yahoo!乗換案内で検索できる駅名）
    pub from: String,
    /// 到着駅
    pub to: String,
}

impl Commute {
    pub fn label(&self) -> String {
        if self.name.is_empty() { format!("{}→{}", self.from, self.to) } else { self.name.clone() }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct GarbageRule {
    pub name: String,
    #[serde(deserialize_with = "deserialize_weekdays")]
    pub weekdays: Vec<Weekday>,
    /// 月内で何回目のその曜日か（例: [2, 4] = 第2・第4）。None なら毎週。
    #[serde(default)]
    pub weeks: Option<Vec<u32>>,
}

pub fn parse_weekday(s: &str) -> Option<Weekday> {
    let s = s.trim();
    let ja = s
        .strip_suffix("曜日")
        .or_else(|| s.strip_suffix('曜'))
        .unwrap_or(s);
    match ja {
        "月" => return Some(Weekday::Mon),
        "火" => return Some(Weekday::Tue),
        "水" => return Some(Weekday::Wed),
        "木" => return Some(Weekday::Thu),
        "金" => return Some(Weekday::Fri),
        "土" => return Some(Weekday::Sat),
        "日" => return Some(Weekday::Sun),
        _ => {}
    }
    s.parse::<Weekday>().ok()
}

fn deserialize_weekdays<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Weekday>, D::Error> {
    let raw: Vec<String> = Vec::deserialize(d)?;
    raw.iter()
        .map(|s| {
            parse_weekday(s).ok_or_else(|| serde::de::Error::custom(format!("曜日として解釈できません: {s:?}")))
        })
        .collect()
}

impl Config {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("設定ファイルを読み込めません: {}", path.display()))?;
        let config: Config = toml::from_str(&text)
            .with_context(|| format!("設定ファイルの形式が不正です: {}", path.display()))?;
        anyhow::ensure!(
            config.household.outing.start_hour <= config.household.outing.end_hour
                && config.household.outing.end_hour <= 23,
            "household.outing は 0 <= start_hour <= end_hour <= 23 で指定してください"
        );
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> anyhow::Result<()> {
        let mut line_ids = std::collections::HashSet::new();
        for l in &self.lines {
            anyhow::ensure!(line_ids.insert(l.id.as_str()), "路線 ID {:?} が重複しています", l.id);
        }
        let mut road_ids = std::collections::HashSet::new();
        for r in &self.roads {
            anyhow::ensure!(road_ids.insert(r.id.as_str()), "道路 ID {:?} が重複しています", r.id);
            anyhow::ensure!(
                !r.yahoo.is_empty()
                    && !r.yahoo.contains("..")
                    && r.yahoo.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'/'),
                "道路 {:?}: yahoo は \"road/1031008\" の形式で指定してください",
                r.id
            );
        }
        let mut member_ids = std::collections::HashSet::new();
        for m in &self.members {
            anyhow::ensure!(
                !m.id.is_empty() && m.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
                "メンバー ID {:?} は英数字・ハイフン・アンダースコアで指定してください",
                m.id
            );
            anyhow::ensure!(member_ids.insert(m.id.as_str()), "メンバー ID {:?} が重複しています", m.id);
            for l in &m.lines {
                anyhow::ensure!(
                    line_ids.contains(l.as_str()),
                    "メンバー {:?} の路線 {:?} が [[lines]] にありません",
                    m.id,
                    l
                );
            }
            for r in &m.roads {
                anyhow::ensure!(
                    road_ids.contains(r.as_str()),
                    "メンバー {:?} の道路 {:?} が [[roads]] にありません",
                    m.id,
                    r
                );
            }
            for d in &m.drives {
                anyhow::ensure!(
                    !d.from.trim().is_empty() && !d.to.trim().is_empty(),
                    "メンバー {:?} の drives は from と to を指定してください",
                    m.id
                );
            }
            for c in &m.commutes {
                anyhow::ensure!(
                    !c.from.trim().is_empty() && !c.to.trim().is_empty(),
                    "メンバー {:?} の commutes は from と to を指定してください",
                    m.id
                );
            }
        }
        Ok(())
    }

    pub fn member(&self, id: &str) -> Option<&Member> {
        self.members.iter().find(|m| m.id == id)
    }

    /// 全メンバーの通勤区間を (ID, 区間) で列挙する。ID は "{メンバーID}-{番号}"
    pub fn commutes(&self) -> Vec<(String, &Member, &Commute)> {
        self.members
            .iter()
            .flat_map(|m| m.commutes.iter().enumerate().map(move |(i, c)| (format!("{}-{}", m.id, i), m, c)))
            .collect()
    }

    pub fn road(&self, id: &str) -> Option<&RoadConfig> {
        self.roads.iter().find(|r| r.id == id)
    }

    /// 全メンバーの車の経路（重複除去前）
    pub fn drives(&self) -> Vec<(&Member, &Drive)> {
        self.members.iter().flat_map(|m| m.drives.iter().map(move |d| (m, d))).collect()
    }

    pub fn commute(&self, id: &str) -> Option<&Commute> {
        self.commutes().into_iter().find(|(cid, _, _)| cid == id).map(|(_, _, c)| c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_english_and_japanese_weekdays() {
        assert_eq!(parse_weekday("mon"), Some(Weekday::Mon));
        assert_eq!(parse_weekday("Thursday"), Some(Weekday::Thu));
        assert_eq!(parse_weekday("水"), Some(Weekday::Wed));
        assert_eq!(parse_weekday("金曜"), Some(Weekday::Fri));
        assert_eq!(parse_weekday("土曜日"), Some(Weekday::Sat));
        assert_eq!(parse_weekday("日"), Some(Weekday::Sun));
        assert_eq!(parse_weekday("日曜日"), Some(Weekday::Sun));
        assert_eq!(parse_weekday("x"), None);
    }

    #[test]
    fn example_config_parses() {
        let text = include_str!("../config.example.toml");
        let c: Config = toml::from_str(text).unwrap();
        assert_eq!(c.household.garbage.len(), 3);
        assert_eq!(c.household.garbage[2].weeks, Some(vec![2, 4]));
        c.validate().unwrap();
        assert_eq!(c.lines[0].source, LineSource::Yahoo("109/0".into()));
    }

    fn with_lines(extra: &str) -> Result<Config, String> {
        let text = format!(
            "[household]\nname='x'\n[household.location]\nlabel='x'\nlatitude=0\nlongitude=0\n{extra}"
        );
        let c: Config = toml::from_str(&text).map_err(|e| e.to_string())?;
        c.validate().map_err(|e| e.to_string())?;
        Ok(c)
    }

    #[test]
    fn line_needs_exactly_one_source() {
        assert!(with_lines("[[lines]]\nid='a'\nname='A'\n").is_err());
        assert!(with_lines("[[lines]]\nid='a'\nname='A'\nyahoo='1/0'\nodpt='x'\n").is_err());
        assert!(with_lines("[[lines]]\nid='a'\nname='A'\nyahoo='../x'\n").is_err());
        assert!(with_lines("[[lines]]\nid='a'\nname='A'\nodpt='odpt.Railway:TokyoMetro.Ginza'\n").is_ok());
    }

    #[test]
    fn road_validation() {
        assert!(with_lines("[[roads]]\nid='t'\nname='東名'\nyahoo='road/1031008'\n").is_ok());
        assert!(with_lines("[[roads]]\nid='t'\nname='東名'\nyahoo='../x'\n").is_err());
        assert!(with_lines("[[roads]]\nid='t'\nname='東名'\nyahoo='road/1031008'\n[[members]]\nid='p'\nname='P'\nroads=['zz']\n").is_err());
        let c = with_lines("[[members]]\nid='p'\nname='P'\n[[members.drives]]\nfrom='A'\nto='B'\n").unwrap();
        assert_eq!(c.members[0].drives[0].label(), "A→B");
        assert_eq!(c.google.daily_limit, 150);
    }

    #[test]
    fn member_validation() {
        let line = "[[lines]]\nid='a'\nname='A'\nyahoo='1/0'\n";
        assert!(with_lines(&format!("{line}[[members]]\nid='p'\nname='P'\nlines=['a']\n")).is_ok());
        assert!(with_lines(&format!("{line}[[members]]\nid='p'\nname='P'\nlines=['zzz']\n")).is_err());
        assert!(with_lines(&format!("{line}[[members]]\nid='p;x'\nname='P'\n")).is_err());
        assert!(with_lines(&format!("{line}[[members]]\nid='p'\nname='P'\n[[members]]\nid='p'\nname='Q'\n")).is_err());
    }
}
