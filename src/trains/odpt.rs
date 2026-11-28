//! 公共交通オープンデータセンター（ODPT）の列車運行情報 odpt:TrainInformation。
//! 利用には https://developer.odpt.org/ でのユーザ登録（無料）とアクセストークンが必要。

use anyhow::Context;
use serde::Deserialize;

use super::{Level, LineStatus};

#[derive(Debug, Deserialize)]
struct Item {
    #[serde(rename = "odpt:trainInformationStatus")]
    status: Option<LangText>,
    #[serde(rename = "odpt:trainInformationText")]
    text: Option<LangText>,
}

#[derive(Debug, Deserialize)]
struct LangText {
    ja: Option<String>,
}

pub async fn fetch(
    client: &reqwest::Client,
    endpoint: &str,
    consumer_key: &str,
    railway: &str,
) -> anyhow::Result<LineStatus> {
    let items: Vec<Item> = client
        .get(format!("{}/odpt:TrainInformation", endpoint.trim_end_matches('/')))
        .query(&[("odpt:railway", railway), ("acl:consumerKey", consumer_key)])
        .send()
        .await
        // URL にアクセストークンが含まれるため、エラーメッセージから URL を除く
        .map_err(|e| e.without_url())
        .context("ODPT へのリクエストに失敗")?
        .error_for_status()
        .map_err(|e| e.without_url())
        .context("ODPT がエラーを返しました")?
        .json()
        .await
        .map_err(|e| e.without_url())
        .context("ODPT のレスポンスを解釈できません")?;
    let item = items.into_iter().next().context("この路線の運行情報が返りませんでした")?;
    Ok(to_status(item))
}

fn to_status(item: Item) -> LineStatus {
    let status = item.status.and_then(|s| s.ja).filter(|s| !s.is_empty());
    let detail = item.text.and_then(|t| t.ja).unwrap_or_default();
    // 平常時は odpt:trainInformationStatus が省略される
    let normal = status.is_none();
    let title = status.unwrap_or_else(|| "平常運転".to_string());
    LineStatus {
        level: Level::classify(&title, &detail, normal),
        title,
        detail,
        source_label: "公共交通オープンデータセンター",
        source_url: "https://www.odpt.org/".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_when_status_missing() {
        let items: Vec<Item> = serde_json::from_str(
            r#"[{"odpt:railway":"odpt.Railway:TokyoMetro.Chiyoda","odpt:trainInformationText":{"ja":"平常どおり運転しています。"}}]"#,
        )
        .unwrap();
        let s = to_status(items.into_iter().next().unwrap());
        assert_eq!(s.level, Level::Normal);
        assert_eq!(s.detail, "平常どおり運転しています。");
    }

    #[test]
    fn delay_status() {
        let items: Vec<Item> = serde_json::from_str(
            r#"[{"odpt:trainInformationStatus":{"ja":"遅延","en":"Delay"},"odpt:trainInformationText":{"ja":"信号確認の影響で遅れが出ています。"}}]"#,
        )
        .unwrap();
        let s = to_status(items.into_iter().next().unwrap());
        assert_eq!(s.level, Level::Delay);
        assert_eq!(s.title, "遅延");
    }
}
