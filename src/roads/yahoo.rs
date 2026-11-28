//! Yahoo!道路交通情報の一覧ページ（https://roadway.yahoo.co.jp/traffic/{path}/list）を解析する。
//! 一覧に載るのは事故・通行止め・規制で、渋滞の距離は載らない（地図表示のみ）。
//! 公開 API ではないため、ページ構造が変わると取得できなくなる。

use anyhow::Context;

const BASE: &str = "https://roadway.yahoo.co.jp/traffic/";

#[derive(Debug, Clone)]
pub struct RoadStatus {
    /// 例: "11月29日 9時55分 現在"
    pub updated: String,
    pub lanes: Vec<Lane>,
    pub source_url: String,
}

/// 上り・下り（首都高は東行・西行、内回・外回など）
#[derive(Debug, Clone)]
pub struct Lane {
    /// 例: "東名高速（上り）"
    pub name: String,
    pub items: Vec<RoadItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoadItem {
    /// 例: "横浜町田IC付近" / "日進JCT→東名三好IC"
    pub section: String,
    /// 例: "車線規制" / "通行止" / "規制なし"
    pub content: String,
    /// 例: "衝突事故" / "工事" / "故障車"
    pub cause: String,
    /// 通行止め・冬用タイヤ規制など（ページで強調表示されているもの）
    pub severe: bool,
}

impl RoadItem {
    pub fn is_accident(&self) -> bool {
        self.cause.contains("事故")
    }
}

impl RoadStatus {
    pub fn items(&self) -> impl Iterator<Item = &RoadItem> {
        self.lanes.iter().flat_map(|l| l.items.iter())
    }
}

pub async fn fetch(client: &reqwest::Client, path: &str) -> anyhow::Result<RoadStatus> {
    let url = format!("{BASE}{path}/list");
    let html = client
        .get(&url)
        .send()
        .await
        .map_err(|e| e.without_url())
        .context("Yahoo!道路交通情報へのリクエストに失敗")?
        .error_for_status()
        .map_err(|e| e.without_url())
        .context("Yahoo!道路交通情報がエラーを返しました")?
        .text()
        .await?;
    let mut status = parse(&html)?;
    status.source_url = url;
    Ok(status)
}

/// `<h2 id="up-lane|down-lane" class="ttl-label">名前</h2>` の後ろの `<table class="rinfo-table">` を読む
pub fn parse(html: &str) -> anyhow::Result<RoadStatus> {
    let updated = between(html, r#"class="update-time">"#, "<").map(clean).unwrap_or_default();
    let mut lanes = Vec::new();
    for id in ["up-lane", "down-lane"] {
        let marker = format!(r#"<h2 id="{id}""#);
        let Some(pos) = html.find(&marker) else { continue };
        let rest = &html[pos..];
        let name = between(rest, ">", "</h2>").map(clean).unwrap_or_default();
        // この見出しの直後（次の h2 より前）にある表だけを対象にする
        let section_end = rest[marker.len()..].find("<h2").map_or(rest.len(), |i| i + marker.len());
        let section = &rest[..section_end];
        let items = match between(section, "<tbody>", "</tbody>") {
            Some(tbody) => parse_rows(tbody),
            None => Vec::new(),
        };
        lanes.push(Lane { name, items });
    }
    anyhow::ensure!(
        !lanes.is_empty() || html.contains("rinfo-table") || !updated.is_empty(),
        "事故・規制情報の欄が見つかりません（ページ構造が変わった可能性）"
    );
    Ok(RoadStatus { updated, lanes, source_url: String::new() })
}

fn parse_rows(tbody: &str) -> Vec<RoadItem> {
    tbody
        .split("<tr")
        .skip(1)
        .filter_map(|row| {
            let cells: Vec<&str> = row.split("<td").skip(1).collect();
            // 区間が colspan=2 の 1 セルか、起点・終点の 2 セルか
            let (section, rest) = if cells.first()?.contains("colspan") {
                (clean(cell_body(cells[0])), &cells[1..])
            } else {
                let start = clean(cell_body(cells.first()?));
                let end = clean(cell_body(cells.get(1)?));
                (format!("{start}{end}"), &cells[2..])
            };
            let content_raw = cell_body(rest.first()?);
            let severe = content_raw.contains("alert-text");
            let content = clean(content_raw).replace("[!]", "").trim().to_string();
            let cause = rest.get(1).map(|c| clean(cell_body(c))).unwrap_or_default();
            Some(RoadItem { section, content, cause, severe })
        })
        .collect()
}

/// `<td ...>本文</td>` の本文部分
fn cell_body(cell: &str) -> &str {
    let start = cell.find('>').map_or(0, |i| i + 1);
    let end = cell.find("</td>").unwrap_or(cell.len());
    &cell[start..end.max(start)]
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let a = s.find(start)? + start.len();
    let b = a + s[a..].find(end)?;
    Some(&s[a..b])
}

/// タグを除き、実体参照を戻し、空白をまとめる
fn clean(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&gt;", ">")
        .replace("&lt;", "<")
        .replace("&amp;", "&")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-11-29 時点の実ページ（東名高速）から抜粋
    const SAMPLE: &str = r#"<div class="ttl-underline cf"> <h1>東名高速の事故・渋滞情報</h1> <ul class="update-info cf"> <li>情報：JARTIC</li> <li class="update-time">11月29日 9時55分 現在</li> </ul> </div>
<h2 id="up-lane" class="ttl-label">東名高速（上り）</h2> <table class="rinfo-table"> <thead> <tr> <th colspan="2">規制区間</th> <th>規制内容</th> <th>原因</th> </tr> </thead> <tbody>
<tr> <td colspan="2">守山PA・スマートIC付近</td> <td>路肩規制</td> <td>衝突事故</td> </tr>
<tr> <td class="start-point">日進JCT</td> <td class="end-point">→東名三好IC</td> <td>路肩規制</td> <td>工事</td> </tr>
<tr> <td colspan="2">横浜町田IC入口(東京IC方面)</td> <td>車線規制</td> <td>衝突事故</td> </tr>
</tbody> </table>
<h2 id="down-lane" class="ttl-label">東名高速（下り）</h2> <table class="rinfo-table"> <thead> <tr> <th colspan="2">規制区間</th> <th>規制内容</th> <th>原因</th> </tr> </thead> <tbody>
<tr> <td class="start-point">右ルート：大井松田IC</td> <td class="end-point">→左右合流(足柄側)</td> <td><span class="alert-icon">[!]</span><strong class="alert-text">通行止</strong></td> <td>工事</td> </tr>
<tr> <td colspan="2">沼津IC付近</td> <td>規制なし</td> <td>故障車</td> </tr>
</tbody> </table>
<div class="ttl-label tw cf"> <h2 id="js-anchor-tweet">東名高速のつぶやき</h2></div>"#;

    #[test]
    fn parses_lanes_and_items() {
        let s = parse(SAMPLE).unwrap();
        assert_eq!(s.updated, "11月29日 9時55分 現在");
        assert_eq!(s.lanes.len(), 2);
        assert_eq!(s.lanes[0].name, "東名高速（上り）");
        assert_eq!(s.lanes[0].items.len(), 3);
        assert_eq!(
            s.lanes[0].items[1],
            RoadItem { section: "日進JCT→東名三好IC".into(), content: "路肩規制".into(), cause: "工事".into(), severe: false }
        );
        assert!(s.lanes[0].items[0].is_accident());
        let closed = &s.lanes[1].items[0];
        assert_eq!(closed.content, "通行止");
        assert!(closed.severe);
        assert_eq!(s.items().count(), 5);
    }

    #[test]
    fn lane_without_table_is_empty() {
        let html = r#"<li class="update-time">11月29日 9時55分 現在</li><h2 id="up-lane" class="ttl-label">湾岸線（東行）</h2><p>情報はありません</p><h2 id="down-lane" class="ttl-label">湾岸線（西行）</h2><table class="rinfo-table"><tbody><tr> <td colspan="2">幸浦付近</td> <td>1車線規制</td> <td>工事</td> </tr></tbody></table>"#;
        let s = parse(html).unwrap();
        assert!(s.lanes[0].items.is_empty(), "次の見出しの表を拾わない");
        assert_eq!(s.lanes[1].items.len(), 1);
    }

    #[test]
    fn unrelated_page_is_error() {
        assert!(parse("<html>メンテナンス中</html>").is_err());
    }
}
