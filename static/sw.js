// ネットワーク優先。サーバーに接続できないときは、最後に表示できた画面に
// 「接続できません」の帯を付けて出す（古い情報だと分かるように）。
// キャッシュするのはトップページと静的ファイルだけ（部分更新や /healthz はキャッシュしない）。
const CACHE = "daily-dashboard-v2";
const OFFLINE_BANNER =
  '<p class="offline-banner">⚠ サーバーに接続できません。前回取得した情報を表示しています（時刻は「最終更新」を参照）。</p>';

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (e) =>
  e.waitUntil(
    caches
      .keys()
      .then((keys) => Promise.all(keys.filter((k) => k !== CACHE).map((k) => caches.delete(k))))
      .then(() => self.clients.claim())
  )
);

function cacheable(url) {
  return url.pathname === "/" || url.pathname.startsWith("/static/") || url.pathname === "/manifest.webmanifest";
}

self.addEventListener("fetch", (event) => {
  const req = event.request;
  const url = new URL(req.url);
  if (req.method !== "GET" || url.origin !== self.location.origin) return;

  if (req.mode === "navigate") {
    event.respondWith(
      fetch(req)
        .then((res) => {
          if (res.ok && url.pathname === "/") {
            const copy = res.clone();
            caches.open(CACHE).then((c) => c.put("/", copy));
          }
          return res;
        })
        .catch(async () => {
          const cached = await caches.match("/");
          if (!cached) {
            return new Response("<p>サーバーに接続できません。</p>", {
              status: 503,
              headers: { "Content-Type": "text/html; charset=utf-8" },
            });
          }
          const html = (await cached.text()).replace("<body>", "<body>" + OFFLINE_BANNER);
          return new Response(html, { headers: { "Content-Type": "text/html; charset=utf-8" } });
        })
    );
    return;
  }

  if (!cacheable(url)) return; // 部分更新などはそのままネットワークへ（失敗はページ側で表示）
  event.respondWith(
    fetch(req)
      .then((res) => {
        if (res.ok) {
          const copy = res.clone();
          caches.open(CACHE).then((c) => c.put(req, copy));
        }
        return res;
      })
      .catch(() => caches.match(req))
  );
});
