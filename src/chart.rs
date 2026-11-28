//! 1時間ごとの気温・湿度・降水確率をインライン SVG で描く（JS ライブラリ不要）。
//! 色は CSS クラス経由で指定するので、ライト/ダークの両テーマに追従する。

use std::fmt::Write;

use chrono::Timelike;

use crate::weather::Hour;

// スマホ幅（約330px）でも文字が読めるよう、viewBox は小さめにして拡大表示させる
const W: f64 = 480.0;
const H: f64 = 230.0;
const LEFT: f64 = 30.0;
const RIGHT: f64 = 36.0;
const TOP: f64 = 22.0;
const BOTTOM: f64 = 24.0;

/// 気温軸の範囲（最低-2℃〜最高+2℃を 2℃刻みに丸める）
fn temp_range(hours: &[&Hour]) -> (f64, f64) {
    let min = hours.iter().map(|h| h.temperature).fold(f64::INFINITY, f64::min);
    let max = hours.iter().map(|h| h.temperature).fold(f64::NEG_INFINITY, f64::max);
    let lo = ((min - 2.0) / 2.0).floor() * 2.0;
    let hi = ((max + 2.0) / 2.0).ceil() * 2.0;
    if hi - lo < 4.0 { (lo, lo + 4.0) } else { (lo, hi) }
}

/// 時間別予報（同じ日の連続した時間）からグラフの SVG を作る。データがなければ空文字。
pub fn hourly_svg(hours: &[&Hour]) -> String {
    if hours.is_empty() {
        return String::new();
    }
    let plot_w = W - LEFT - RIGHT;
    let plot_h = H - TOP - BOTTOM;
    let n = hours.len();
    let step = plot_w / n as f64;
    // 各時間の中心の x 座標
    let x = |i: usize| LEFT + step * (i as f64 + 0.5);
    let (t_lo, t_hi) = temp_range(hours);
    let y_temp = |t: f64| TOP + plot_h * (1.0 - (t - t_lo) / (t_hi - t_lo));
    let y_pct = |p: f64| TOP + plot_h * (1.0 - p.clamp(0.0, 100.0) / 100.0);

    let mut s = String::new();
    let _ = write!(
        s,
        r#"<svg class="hourly-chart" viewBox="0 0 {W} {H}" role="img" aria-label="1時間ごとの気温・湿度・降水確率のグラフ" xmlns="http://www.w3.org/2000/svg">"#
    );

    // 横グリッドと軸ラベル（左: 気温、右: %）
    for k in 0..=4 {
        let frac = k as f64 / 4.0;
        let y = TOP + plot_h * frac;
        let t = t_hi - (t_hi - t_lo) * frac;
        let pct = 100.0 - 100.0 * frac;
        let _ = write!(
            s,
            r#"<line class="grid" x1="{LEFT}" y1="{y:.1}" x2="{:.1}" y2="{y:.1}"/><text class="axis" x="{:.1}" y="{:.1}" text-anchor="end">{t:.0}°</text><text class="axis" x="{:.1}" y="{:.1}">{pct:.0}%</text>"#,
            W - RIGHT,
            LEFT - 6.0,
            y + 4.0,
            W - RIGHT + 6.0,
            y + 4.0,
        );
    }

    // 降水確率の棒
    let bar_w = step * 0.7;
    for (i, h) in hours.iter().enumerate() {
        if h.precip_prob <= 0.0 {
            continue;
        }
        let y = y_pct(h.precip_prob);
        let _ = write!(
            s,
            r#"<rect class="prob" x="{:.1}" y="{y:.1}" width="{bar_w:.1}" height="{:.1}" rx="2"/>"#,
            x(i) - bar_w / 2.0,
            TOP + plot_h - y,
        );
    }

    // 湿度（破線）と気温（実線）
    let points = |f: &dyn Fn(&Hour) -> f64| {
        hours.iter().enumerate().map(|(i, h)| format!("{:.1},{:.1}", x(i), f(h))).collect::<Vec<_>>().join(" ")
    };
    let _ = write!(s, r#"<polyline class="humidity" points="{}"/>"#, points(&|h| y_pct(h.humidity)));
    let _ = write!(s, r#"<polyline class="temp" points="{}"/>"#, points(&|h| y_temp(h.temperature)));

    // 3時間ごとに気温の点と値、時刻ラベル
    for (i, h) in hours.iter().enumerate() {
        let hour = h.time.hour();
        if hour % 3 != 0 {
            continue;
        }
        let (cx, cy) = (x(i), y_temp(h.temperature));
        let _ = write!(
            s,
            r#"<circle class="temp-dot" cx="{cx:.1}" cy="{cy:.1}" r="3"/><text class="temp-label" x="{cx:.1}" y="{:.1}" text-anchor="middle">{:.0}°</text><text class="axis" x="{cx:.1}" y="{:.1}" text-anchor="middle">{hour}時</text>"#,
            cy - 7.0,
            h.temperature,
            H - 7.0,
        );
    }

    s.push_str("</svg>");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn day(temps: &[f64]) -> Vec<Hour> {
        temps
            .iter()
            .enumerate()
            .map(|(i, &t)| Hour {
                time: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap().and_hms_opt(i as u32, 0, 0).unwrap(),
                temperature: t,
                apparent: t,
                humidity: 50.0,
                precip_prob: if i == 7 { 60.0 } else { 0.0 },
                precip_mm: 0.0,
                weather_code: 0,
                wind_speed: 0.0,
            })
            .collect()
    }

    #[test]
    fn empty_input_gives_empty_svg() {
        assert_eq!(hourly_svg(&[]), "");
    }

    #[test]
    fn draws_all_hours() {
        let hours = day(&(0..24).map(|i| 5.0 + i as f64 * 0.5).collect::<Vec<_>>());
        let refs: Vec<&Hour> = hours.iter().collect();
        let svg = hourly_svg(&refs);
        assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
        let temp_line = svg.split(r#"class="temp" points=""#).nth(1).unwrap().split('"').next().unwrap();
        assert_eq!(temp_line.split(' ').count(), 24);
        assert_eq!(svg.matches(r#"class="prob""#).count(), 1, "降水確率 0% の時間は棒を描かない");
        assert_eq!(svg.matches("時</text>").count(), 8, "3時間ごとに時刻ラベル");
        assert!(!svg.contains("NaN") && !svg.contains("inf"));
    }

    #[test]
    fn flat_temperature_does_not_divide_by_zero() {
        let hours = day(&[10.0; 24]);
        let refs: Vec<&Hour> = hours.iter().collect();
        let svg = hourly_svg(&refs);
        assert!(!svg.contains("NaN") && !svg.contains("inf"));
        assert_eq!(temp_range(&refs), (8.0, 12.0));
    }
}
