// PWA cache strategy:
//  - Navigations (HTML): NETWORK-FIRST, so a new deploy is picked up immediately
//    (the fresh index.html points at the new hashed .js/.wasm). Falls back to
//    cache when offline.
//  - Other same-origin GETs (hashed, immutable assets): cache-first with a
//    background refresh.
//
// BUILD is replaced at deploy time (deploy.yml seds "__BUILD__" -> git-describe)
// so EVERY deploy ships a byte-different SW. That is what makes an open PWA
// update on its own: a changed SW installs, skipWaiting()s, claims the page,
// and index.html's controllerchange handler reloads it. When BUILD stays the
// literal placeholder (local `trunk serve`), the cache name is simply fixed.
const BUILD = "__BUILD__";
// Channel is derived from the SW's own path (stable at /, dev under /dev/) so
// the two channels get DISTINCT cache names on the same origin — and the purge
// below only clears THIS channel's old caches, never the other's.
const CHANNEL = self.location.pathname.indexOf("/dev/") !== -1 ? "dev" : "stable";
const CACHE = `biab-${CHANNEL}-${BUILD}`;

self.addEventListener("install", () => self.skipWaiting());

self.addEventListener("activate", (e) =>
  e.waitUntil(
    (async () => {
      const keys = await caches.keys();
      const mine = `biab-${CHANNEL}-`;
      await Promise.all(
        keys.filter((k) => k.startsWith(mine) && k !== CACHE).map((k) => caches.delete(k))
      );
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
