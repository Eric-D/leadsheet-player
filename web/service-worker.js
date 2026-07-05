// PWA cache strategy:
//  - Navigations (HTML): NETWORK-FIRST, so a new deploy is picked up immediately
//    (the fresh index.html points at the new hashed .js/.wasm). Falls back to
//    cache when offline.
//  - Other same-origin GETs (hashed, immutable assets): cache-first with a
//    background refresh.
// Bumping VERSION purges every older cache on activate, so a stale index that
// references a now-deleted asset can never strand the app on a white screen.
const VERSION = "v3";
const CACHE = `biab-${VERSION}`;
// (redeploy under a fresh commit sha: GitHub Pages keyed the previous deploy on
// the shared main/release sha and would not re-publish the corrected artifact.)

self.addEventListener("install", () => self.skipWaiting());

self.addEventListener("activate", (e) =>
  e.waitUntil(
    (async () => {
      const keys = await caches.keys();
      await Promise.all(keys.filter((k) => k !== CACHE).map((k) => caches.delete(k)));
      await self.clients.claim();
    })()
  )
);

self.addEventListener("fetch", (e) => {
  const req = e.request;
  if (req.method !== "GET" || new URL(req.url).origin !== location.origin) return;

  const isHTML =
    req.mode === "navigate" || (req.headers.get("accept") || "").includes("text/html");

  if (isHTML) {
    // `no-store` so the navigation never comes from the browser HTTP cache
    // (GitHub Pages serves HTML with a max-age) — always the freshest index,
    // which points at the current hashed .js/.wasm. Cache is the offline fallback.
    e.respondWith(
      fetch(req, { cache: "no-store" })
        .then((res) => {
          const copy = res.clone();
          caches.open(CACHE).then((c) => c.put(req, copy));
          return res;
        })
        .catch(() => caches.match(req).then((r) => r || caches.match("./index.html")))
    );
    return;
  }

  e.respondWith(
    caches.open(CACHE).then(async (cache) => {
      const cached = await cache.match(req, { ignoreSearch: true });
      const network = fetch(req)
        .then((res) => {
          if (res && res.ok) cache.put(req, res.clone());
          return res;
        })
        .catch(() => cached);
      return cached || network;
    })
  );
});
