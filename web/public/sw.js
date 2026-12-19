const CACHE_PREFIX = 'verdict-margin-';
const CACHE = `${CACHE_PREFIX}v1`;
const SHELL = ['./', './index.html', './manifest.webmanifest', './icon.svg'];
const CHUNK_RE = /\.\/[A-Za-z0-9._-]+-[A-Za-z0-9_-]{6,}\.(?:js|wasm|css)/g;

self.addEventListener('install', (event) => {
  event.waitUntil((async () => {
    const cache = await caches.open(CACHE);
    await cache.addAll(SHELL);
    const html = await cache.match('./index.html');
    if (html) {
      const assets = [...new Set((await html.text()).match(/\.\/assets\/[A-Za-z0-9._-]+/g) || [])];
      if (assets.length) await Promise.allSettled(assets.map((u) => cache.add(u)));
      const seen = new Set(assets);
      const extra = [];
      for (const u of assets.filter((a) => a.endsWith('.js'))) {
        const js = await cache.match(u);
        if (!js) continue;
        for (const m of (await js.text()).match(CHUNK_RE) || []) {
          const sibling = `./assets/${m.slice(2)}`;
          if (!seen.has(sibling)) { seen.add(sibling); extra.push(sibling); }
        }
      }
      if (extra.length) await Promise.allSettled(extra.map((u) => cache.add(u)));
    }
    await self.skipWaiting();
  })());
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches.keys()
      .then((keys) => Promise.all(keys.filter((k) => k.startsWith(CACHE_PREFIX) && k !== CACHE).map((k) => caches.delete(k))))
      .then(() => self.clients.claim()),
  );
});

const cacheable = (res) => Boolean(res && res.ok && res.type === 'basic');

self.addEventListener('fetch', (event) => {
  const { request } = event;
  if (request.method !== 'GET') return;
  const url = new URL(request.url);
  if (url.origin !== self.location.origin) return;
  const scopePath = new URL(self.registration.scope).pathname;
  if (!url.pathname.startsWith(scopePath)) return;
  const rel = url.pathname.slice(scopePath.length);
  if (rel === 'sw.js' || rel === 'verdict-margin-offline.html') return;

  if (request.mode === 'navigate' || rel === '' || rel === 'index.html') {
    event.respondWith((async () => {
      const cache = await caches.open(CACHE);
      try {
        const res = await fetch(request);
        if (cacheable(res)) {
          cache.put(request, res.clone());
          if (rel === '' || rel === 'index.html') {
            cache.put('./', res.clone());
            cache.put('./index.html', res.clone());
          }
        }
        return res;
      } catch {
        return (await cache.match(request)) || (await cache.match('./index.html')) || (await cache.match('./')) || Response.error();
      }
    })());
  } else if (rel.startsWith('assets/')) {
    event.respondWith((async () => {
      const cache = await caches.open(CACHE);
      const hit = await cache.match(request);
      if (hit) return hit;
      try {
        const res = await fetch(request);
        if (cacheable(res)) cache.put(request, res.clone());
        return res;
      } catch {
        return Response.error();
      }
    })());
  } else {
    event.respondWith((async () => {
      const cache = await caches.open(CACHE);
      const hit = await cache.match(request);
      const net = fetch(request).then((res) => { if (cacheable(res)) cache.put(request, res.clone()); return res; }).catch(() => undefined);
      return hit || (await net) || Response.error();
    })());
  }
});
