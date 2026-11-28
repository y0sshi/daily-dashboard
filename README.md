# daily-dashboard

朝の通勤・通学前に必要な情報を 1 画面にまとめる、家族向けのセルフホスト型ダッシュボードです。
自宅の PC / NAS で動かし、スマホのブラウザ（ホーム画面に追加した PWA）から見ることを想定しています。

- **天気**: 天気カードに雨具・服装の判定も表示。現在の天気・今日（外出時間帯の終了後、既定では22時以降は明日）の最高/最低気温・降水確率・時間別予報
- **雨具**: 外出時間帯（既定 6〜21時）の降水確率・降水量から「傘／折りたたみ傘／不要」を判定（帰りの雨も見逃さない）
- **服装**: 外出時間帯の最低体感温度からおすすめの服装、寒暖差・強風・暑さの注意
- **運行情報**: メンバーごとに選んだ路線の運行状況（平常運転／遅延／運転見合わせ など）
- **乗換案内**: メンバーごとに登録した区間（例: 自宅最寄り駅→勤務先）の、今から出発する次の 3 本。普段は「07:12→07:43」の要約だけ表示し、タップで乗換・番線・運賃を表示。利用区間の路線が遅延していれば警告
- **道路**: 渋滞マップ（Google マップの交通状況レイヤー。道路の混み具合を緑・橙・赤で表示）、選んだ高速道路の事故・通行止め・規制（タップで区間ごとの一覧）と、車の経路の渋滞を考慮した所要時間（Google Routes API、任意）
- **ゴミ出し**: 今日と明日の収集品目（毎週・第n曜日のルールに対応）
- **天気の詳細**: 天気カードをタップすると、その日の 1 時間ごとの気温・湿度・降水確率のグラフと表を表示（今日／明日を切り替え可）
- **デスクトップ版**: Windows のタスクトレイに常駐するアプリ（Tauri）。サーバーを内蔵し、トレイから起動・停止や tailnet への HTTPS 公開ができる

家族メンバーは初回アクセス時に「自分は誰か」を選ぶと、その人の路線だけが表示されます（Cookie に保存）。

## 動かし方（開発・Windows）

必要なもの: Rust 1.89 以上

```powershell
Copy-Item config.example.toml config.toml   # 編集して地点・ゴミ出し・路線・メンバーを設定
cargo run
```

ブラウザで http://localhost:8080 を開きます。

## 設定

設定は `config.toml`（TOML）にまとめます。`config.example.toml` にコメント付きの例があります。
`config.toml` は自宅の位置情報などを含むため Git の管理対象外にしています。

| セクション | 内容 |
|---|---|
| `[household.location]` | 天気を取得する地点（緯度・経度） |
| `[household.outing]` | 雨具・服装を判定する外出時間帯（時） |
| `[[household.garbage]]` | ゴミ出しルール。`weekdays = ["mon", "thu"]`、第2・第4なら `weeks = [2, 4]` |
| `[[lines]]` | 運行情報を表示できる路線。取得元は `yahoo` か `odpt` のどちらか一方 |
| `[[members]]` | 家族メンバーと、各自が見る路線（`lines = ["odakyu-odawara"]`） |
| `[[members.commutes]]` | 乗換案内を出す区間（`from` / `to` に駅名、`name` は表示名） |
| `[[roads]]` | 事故・規制情報を表示できる高速道路。メンバーは `roads = ["tomei"]` で選ぶ |
| `[[members.drives]]` | 車の所要時間を出す経路（`from` / `to` に住所や施設名） |
| `[google]` | Google Routes API の 1 日の呼び出し上限（`daily_limit`、既定 150）と取得間隔（`refresh_minutes`、既定 15）、渋滞マップの初期ズーム（`map_zoom`、既定 11） |

### 路線の追加

- **Yahoo!路線情報**: https://transit.yahoo.co.jp/diainfo/area/4 （関東）などから路線ページを開き、
  URL `https://transit.yahoo.co.jp/diainfo/109/0` の `109/0` 部分を `yahoo = "109/0"` に指定します。
- **ODPT（公共交通オープンデータセンター）**: https://developer.odpt.org/ でユーザ登録（無料）してアクセストークンを取得し、
  環境変数 `ODPT_CONSUMER_KEY` に設定したうえで、`odpt = "odpt.Railway:TokyoMetro.Chiyoda"` のように路線 ID を指定します。
  2026年11月時点の調査では、小田急電鉄・JR東日本の運行情報は ODPT では提供されていないため、これらは Yahoo!路線情報を使ってください。

### 乗換案内の区間

駅名は Yahoo!乗換案内で検索できる名前で指定します。同名・似た名前の駅がある場合は、意図しない駅が選ばれることがあるので、
「小田急多摩センター」のように事業者名を付けると確実です（https://transit.yahoo.co.jp/ で同じ駅名を検索して確認できます）。
経路は Yahoo!乗換案内の「到着が早い順」の結果なので、普段使う路線とは別の路線（例: 小田急ではなく京王）が出ることがあります。

- 外出時間帯（`[household.outing]`）は 5 分ごとに先読みし、詳細を開いたときに 1 分以上前の結果なら検索し直します
- 結果は時刻表どおりで遅延は反映されません。乗換案内の路線名が `[[lines]]` の路線名を含む場合、その路線の運行情報が平常でなければ警告を表示します
  （例: 乗換案内の「小田急小田原線快速急行」は `[[lines]]` の「小田急小田原線」と対応）

### 道路交通情報

- **高速道路の事故・通行止め・規制**: Yahoo!道路交通情報（情報: JARTIC）の「一覧」ページを 10 分ごとに取得します。
  道路の指定は https://roadway.yahoo.co.jp/road から道路のページを開き、URL `https://roadway.yahoo.co.jp/traffic/road/1031008/map` の
  `road/1031008` 部分を `yahoo = "road/1031008"` に書きます。首都高は路線ごと（例: 湾岸線 `urbanexway/1/road/2027230`）です。
  一覧には**渋滞の距離は載っていません**（地図表示のみ）。
- **車の所要時間（渋滞考慮）**: Google Routes API を使います。Google Cloud で API キーを発行し（支払い方法の登録が必要）、
  Routes API を有効にして、環境変数 `GOOGLE_MAPS_API_KEY` に設定します。キーがなければこの機能は使われません。
  - 渋滞を考慮した経路計算（`TRAFFIC_AWARE`）は料金区分「Compute Routes Pro」で、**月 5,000 回まで無料**（2026年11月時点）
  - 外出時間帯のみ `refresh_minutes`（既定 15 分）ごとに取得し、1 日の呼び出しは `daily_limit`（既定 150 回、月約 4,500 回）で止めます。
    経路が 2 本なら 1 日あたり 2 本 × 4 回/時 × 16 時間 = 128 回です
  - 「ふだんより+○分」は、交通状況を考慮しない所要時間（`staticDuration`）との差です

### 渋滞マップ

道路カードの「🗺️ 渋滞マップ」を押すと、`[household.location]` を中心に Google マップの交通状況レイヤー（緑＝順調・橙＝混雑・赤＝渋滞）を表示します。
地図は押したときだけ読み込みます。

- Maps JavaScript API を使うため、**ブラウザ用の API キー**を環境変数 `GOOGLE_MAPS_BROWSER_KEY` に設定します。
  このキーはページに埋め込まれて誰でも見られるので、Google Cloud で次の制限を必ずかけてください。
  - アプリケーションの制限: 「ウェブサイト」で、ダッシュボードの URL（例: `https://<NAS名>.<tailnet名>.ts.net/*`、開発時は `http://localhost:8080/*`）だけを許可
  - API の制限: Maps JavaScript API のみ
- 車の所要時間用の `GOOGLE_MAPS_API_KEY`（サーバー側で使う）とは**別のキー**にしてください
- キーがない場合は、Google マップ（交通状況レイヤー付き）を開くリンクだけを表示します
- 地図の読み込みは従量課金です（無料枠あり）。料金は Google Maps Platform の料金ページで確認してください

### 環境変数

| 変数 | 既定値 | 内容 |
|---|---|---|
| `DASHBOARD_CONFIG` | `config.toml` | 設定ファイルのパス |
| `DASHBOARD_BIND` | 設定の `server.bind`（`0.0.0.0:8080`） | 待ち受けアドレス |
| `ODPT_CONSUMER_KEY` | なし | ODPT のアクセストークン（ODPT の路線を使うときのみ） |
| `ODPT_ENDPOINT` | `https://api.odpt.org/api/v4` | ODPT API のベース URL |
| `GOOGLE_MAPS_API_KEY` | なし | Google Routes API のキー（車の所要時間を出すときのみ。サーバー側で使用） |
| `GOOGLE_MAPS_BROWSER_KEY` | なし | Maps JavaScript API のキー（渋滞マップ。ページに埋め込まれるので HTTP リファラー制限必須） |
| `RUST_LOG` | `info` | ログレベル |

## Synology NAS（Docker）での運用

DS220+ など x86_64 の Synology を想定しています。

1. NAS 上に任意のフォルダ（例: `/volume1/docker/daily-dashboard`）を作り、このリポジトリを置く
2. `config/config.toml` を作成（`config.example.toml` をコピーして編集）
3. Container Manager →「プロジェクト」→ 作成 で、このフォルダの `compose.yaml` を指定して起動
   - NAS 上でのビルドは CPU 性能によっては時間がかかります。Windows PC で `docker build -t daily-dashboard:latest .` してから
     `docker save daily-dashboard:latest -o daily-dashboard.tar` で書き出し、Container Manager の「イメージ」→「インポート」で取り込む方法もあります。
4. ODPT を使う場合は `compose.yaml` の `environment` に `ODPT_CONSUMER_KEY` を追加します（トークンはリポジトリにコミットしないでください）。

コンテナは UTC で動きますが、日付・曜日の判定はコード内で明示的に日本時間（Asia/Tokyo）で行っています。

### スマホから見る（Tailscale）

1. NAS に Tailscale パッケージを入れ、家族のスマホにも Tailscale アプリを入れて同じ tailnet に参加
2. NAS で `tailscale serve` を使い、`https://<NAS名>.<tailnet名>.ts.net` → `http://localhost:8080` を公開
   （コマンドの書式は Tailscale のバージョンで異なるため、公式ドキュメントの `tailscale serve` を参照してください）
3. iPhone の Safari でその URL を開き、共有メニューから「ホーム画面に追加」

PWA（Service Worker）は HTTPS でのみ有効になるため、LAN の `http://192.168.x.x:8080` で開いた場合はオフライン表示などが動きません。

## デスクトップ版（Windows）

`desktop/` は Tauri 2 製のデスクトップアプリです。**サーバーを内蔵**していて、コンソールを開かずにタスクトレイから起動・停止できます。
サーバーを動かさない設定にすれば、NAS などで動いているダッシュボードを表示するだけのビューアとしても使えます。

### トレイメニュー（よく使う操作）

| 項目 | 内容 |
|---|---|
| 表示 / 再読み込み | ウィンドウを表示する / 表示先を読み直す（✕ で閉じてもトレイに格納。左クリックでも表示・非表示） |
| 設定… | 設定ウィンドウを開く |
| このPCでサーバーを動かす | 内蔵サーバーを起動・停止する。起動中はウィンドウがこの PC のサーバー（`http://localhost:8080`）を表示する |
| サーバー: … | 状態表示（動作中のアドレス、起動できなかった理由など） |
| tailnet に HTTPS で公開 | `tailscale serve` で、この PC のサーバーを tailnet 内に HTTPS で公開する・やめる |
| tailnet: … / tailnet の URL をブラウザで開く | 公開中の URL（例: `https://<PC名>.<tailnet名>.ts.net/`）の表示と、ブラウザで開くボタン |
| 終了 | サーバーを止めてアプリを終了する |

### 設定ウィンドウ（細かい設定）

トレイの「設定…」から開きます（`daily-dashboard-desktop.exe --settings` でも開けます）。アプリに同梱した画面で、
ダッシュボードの画面（tailnet の他の端末からも見られるページ）からは操作できません。

- **このPCのサーバー**: 状態の確認、起動・停止・再起動、読み込む設定ファイルの選択（参照…でファイル選択）、待ち受けアドレス
- **tailnet に HTTPS で公開**: 公開中の URL の確認、公開する・やめる、HTTPS ポート
- **表示・起動**: サーバーを動かさないときの表示先 URL（NAS など）、常に最前面、Windows 起動時に開く
- **API キー**: 環境変数が設定されているかの確認（値は表示しない）
- **ログ・ファイル**: サーバーのログの末尾の表示、ログ・設定フォルダを開く

設定ファイル・待ち受けアドレスを変えて保存すると、サーバーが動いていれば自動で再起動します。
設定は `%APPDATA%\local.dailydash.app\settings.json` に保存されます。

| 項目 | 既定値 | 内容 |
|---|---|---|
| `run_server` | `true` | このPCでサーバーを動かす（NAS を表示するだけにするなら `false`） |
| `server_config` | `""` | 内蔵サーバーの設定ファイルのパス。空なら `%APPDATA%\local.dailydash.app\config.toml`（初回は例から作成） |
| `server_bind` | `"0.0.0.0:8080"` | 待ち受けアドレス。`0.0.0.0` なら tailnet の端末から `http://<PC名>:8080` でも見られる（初回は Windows ファイアウォールの確認が出ることがあります） |
| `tailnet_https_port` | `443` | tailnet に公開する HTTPS ポート。ほかに `tailscale serve` で公開しているもの（例: 8443）とは別のポートにする |
| `url` | `"http://localhost:8080"` | サーバーを動かさないときに表示する URL。環境変数 `DAILY_DASHBOARD_URL` が優先 |
| `always_on_top` / `width` / `height` | | ウィンドウの設定 |

サーバーのログは `%APPDATA%\local.dailydash.app\server.log`（起動ごとに作り直す）です。

Google の API キー（`GOOGLE_MAPS_API_KEY` / `GOOGLE_MAPS_BROWSER_KEY`）や `ODPT_CONSUMER_KEY` は、Windows の**ユーザー環境変数**に設定してください（設定後はアプリを起動し直す）。

### tailnet への HTTPS 公開について

- この PC に Tailscale がインストールされ、tailnet に参加している必要があります。tailnet の設定で MagicDNS と HTTPS 証明書を有効にしてください
- 「公開」は `tailscale serve --bg --yes --https=<ポート> http://127.0.0.1:8080`、「やめる」は `tailscale serve --https=<ポート> off` を実行します。
  `tailscale serve reset` は使わないので、ほかに公開しているサービスはそのまま残ります。同じポートが別の公開に使われているときは上書きしません
- 公開の設定は Tailscale 側に保存されるので、アプリを終了しても残ります（サーバーが止まっている間はつながりません）。やめるときはメニューからオフにしてください
- 公開先は tailnet 内（自分の端末・共有したメンバー）だけで、インターネットには公開されません

### ビルド

必要なもの: Rust 1.89 以上、Node.js（インストーラー作成時のみ）、WebView2（Windows 11 は標準搭載）

```powershell
cd desktop/src-tauri
cargo run                      # 開発用に起動
```

```powershell
cd desktop
npm install
npm run app:build              # desktop/src-tauri/target/release/bundle/nsis/ にインストーラーを作成
```

## 外部データ・ライセンス表記

| データ | 提供元 | 条件 |
|---|---|---|
| 天気予報 | [Open-Meteo](https://open-meteo.com/) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)。非商用は API キー不要 |
| 運行情報（`yahoo`） | [Yahoo!路線情報](https://transit.yahoo.co.jp/diainfo)（情報提供: レスキューナウ） | 公開 API ではなく、運行情報ページの HTML を解析しています。ページ構造の変更で取得できなくなることがあります。各サービスの利用規約を確認のうえ、個人利用の範囲でご利用ください |
| 運行情報（`odpt`） | [公共交通オープンデータセンター](https://www.odpt.org/) | 開発者サイトの利用規約・各データのライセンスに従ってください |
| 道路交通情報 | [Yahoo!道路交通情報](https://roadway.yahoo.co.jp/)（情報: JARTIC） | 公開 API ではなく、一覧ページの HTML を解析しています（robots.txt は全ページ許可）。ページ構造の変更で取得できなくなることがあります |
| 渋滞マップ | [Google Maps JavaScript API](https://developers.google.com/maps/documentation/javascript)（交通状況レイヤー） | Google Maps Platform の利用規約に従ってください。従量課金（無料枠あり） |
| 車の所要時間 | [Google Routes API](https://developers.google.com/maps/documentation/routes) | Google Maps Platform の利用規約に従ってください。従量課金（無料枠あり） |
| 乗換案内 | [Yahoo!乗換案内](https://transit.yahoo.co.jp/) | 公開 API ではなく、検索結果ページに埋め込まれたデータを解析しています（robots.txt で `/search/result/` は許可）。時刻データには交通新聞社などの権利表記があり、無断転載・複写は禁じられているため、画面にその表記を表示し、家族内での閲覧に留めてください |

外部サイトへの負荷を抑えるため、運行情報は 5 分ごと（路線間は 2 秒あける）、深夜 1〜4 時は取得しません。乗換案内は外出時間帯のみ 5 分ごとに先読みします。天気は 15 分ごとに取得します。

運行情報は参考情報です。正確な情報は各鉄道会社の発表を確認してください。

画面の部分更新に [htmx](https://htmx.org/) を CDN（unpkg）から読み込んでいます。

## 開発

```powershell
cargo test
```

主なファイル:

- `src/weather.rs` — Open-Meteo からの取得
- `src/advice.rs` — 雨具・服装の判定ルール（しきい値はこのファイルにまとまっています）
- `src/chart.rs` — 天気詳細のグラフ（サーバー側で SVG を生成）
- `src/garbage.rs` — ゴミ出しの曜日ルール
- `src/trains/` — 運行情報（`yahoo.rs` / `odpt.rs`）
- `src/route_search.rs` — 乗換案内（Yahoo!乗換案内の検索結果の解析）
- `src/roads/` — 道路交通情報（`yahoo.rs`: 高速道路の事故・規制 / `google.rs`: 車の所要時間）
- `templates/` — 画面（askama テンプレート）
- `static/` — CSS・PWA マニフェスト・Service Worker・アイコン（`python tools/make_icons.py static desktop/src-tauri/icons` で生成）
- `src/lib.rs` / `src/server.rs` — サーバー本体（`Server::bind` → `serve`。コマンドとデスクトップ版の両方から使う）
- `desktop/` — デスクトップ版（Tauri。サーバー内蔵、tailscale serve の切り替え、設定ウィンドウ `desktop/dist/settings.html`）

## ライセンス

以下のいずれかを選択して利用できます。

- MIT License（[LICENSE-MIT](LICENSE-MIT)）
- Apache License, Version 2.0（[LICENSE-APACHE](LICENSE-APACHE)）

本プロジェクトへのコントリビューションは、特に明記しない限り上記のデュアルライセンスで提供されたものとみなします。
