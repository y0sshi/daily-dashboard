//! Yahoo!路線情報の運行情報ページ（https://transit.yahoo.co.jp/diainfo/{会社}/{路線}）を解析する。
//! 公開 API ではないため、ページ構造が変わると取得できなくなる。

use anyhow::Context;

use super::{Level, LineStatus};

const BASE: &str = "https://transit.yahoo.co.jp/diainfo/";

pub async fn fetch(client: &reqwest::Client, path: &str) -> anyhow::Result<LineStatus> {
    let url = format!("{BASE}{path}");
    let html = client
        .get(&url)
        .send()
        .await
        .map_err(|e| e.without_url())
        .context("Yahoo!路線情報へのリクエストに失敗")?
        .error_for_status()
        .map_err(|e| e.without_url())
        .context("Yahoo!路線情報がエラーを返しました")?
        .text()
        .await?;
    let (title, detail, normal) =
        parse_status(&html).context("運行情報の欄が見つかりません（ページ構造が変わった可能性）")?;
    Ok(LineStatus {
        level: Level::classify(&title, &detail, normal),
        title,
        detail,
        source_label: "Yahoo!路線情報",
        source_url: url,
    })
}

/// `<div id="mdServiceStatus"><dl><dt>…見出し…</dt><dd class="normal|…">…詳細…</dd></dl></div>`
/// から (見出し, 詳細, 平常か) を取り出す。
pub fn parse_status(html: &str) -> Option<(String, String, bool)> {
    let block = &html[html.find("id=\"mdServiceStatus\"")?..];
    let block = &block[..block.find("</dl>")?];

    let dt_start = block.find("<dt")?;
    let dt_body = dt_start + block[dt_start..].find('>')? + 1;
    let dt_end = dt_body + block[dt_body..].find("</dt>")?;
    let title = clean_text(&block[dt_body..dt_end]);

    let dd_start = block.find("<dd")?;
    let dd_tag_end = dd_start + block[dd_start..].find('>')?;
    let normal = block[dd_start..dd_tag_end].contains("normal");
    let dd_body = dd_tag_end + 1;
    let dd_end = block[dd_body..].find("</dd>").map_or(block.len(), |i| dd_body + i);
    let detail = clean_text(&block[dd_body..dd_end]);

    (!title.is_empty()).then_some((title, detail, normal))
}

/// タグを除去し、実体参照を戻し、空白をまとめる
fn clean_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_normal_operation() {
        // 2026-11-29 時点の実ページから抜粋
        let html = r#"<div id="mdServiceStatus"><dl><dt><span class="icnNormalLarge"></span>平常運転</dt><dd class="normal"><p>現在､事故･遅延に関する情報はありません。</p></dd></dl></div><div id="avdsrch">"#;
        let (title, detail, normal) = parse_status(html).unwrap();
        assert_eq!(title, "平常運転");
        assert_eq!(detail, "現在､事故･遅延に関する情報はありません。");
        assert!(normal);
        assert_eq!(Level::classify(&title, &detail, normal), Level::Normal);
    }

    #[test]
    fn parses_trouble() {
        // 2026-11-28 時点の実ページ（JR久留里線）から抜粋。見出しは「その他」だが本文は運転見合わせ
        let html = r#"<div id="mdServiceStatus"><dl><dt><span class="icnAlertLarge"></span>その他</dt><dd class="trouble"><p>台風災害の影響で、久留里〜上総亀山駅間の運転を見合わせています。代行輸送を行っています。<span>（11月28日 5時0分掲載）</span></p></dd></dl></div>"#;
        let (title, detail, normal) = parse_status(html).unwrap();
        assert_eq!(title, "その他");
        assert_eq!(
            detail,
            "台風災害の影響で、久留里〜上総亀山駅間の運転を見合わせています。代行輸送を行っています。 （11月28日 5時0分掲載）"
        );
        assert!(!normal);
        assert_eq!(Level::classify(&title, &detail, normal), Level::Suspended);
    }

    #[test]
    fn missing_block_is_none() {
        assert!(parse_status("<html><body>メンテナンス中</body></html>").is_none());
    }

    #[test]
    fn unescapes_entities() {
        assert_eq!(clean_text("<p>A&amp;B &lt;C&gt;</p>"), "A&B <C>");
    }
}
