// =========================================================================
// Ausbildungs-Cockpit | Service Worker (Offline-Rettung)
// =========================================================================
// Regel seit v5 (Cockpit 2.0, Rust/WebAssembly):
//   ALLE eigenen Dateien kommen zuerst vom lokalen Server (Network-First).
//   Der Cache springt nur ein, wenn der Server nicht antwortet. So passen
//   dropzone.html und cockpit_bg.wasm immer zusammen - eine alte .wasm zu
//   einer neuen Seite waere ein kaputtes Cockpit.
//   Fremde Adressen (GitHub-API, Python-Download) fasst der Worker nie an.
// =========================================================================

const CACHE_VERSION = 'v6';
const CACHE_NAME = 'cockpit-cache-' + CACHE_VERSION;
const CORE_ASSETS = [
  './dropzone.html',
  './app.ico',
  './python-runner.html'
];

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches.open(CACHE_NAME)
      .then((cache) => cache.addAll(CORE_ASSETS).catch(() => {}))
      .then(() => self.skipWaiting())
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches.keys()
      .then((keys) => Promise.all(keys.filter((k) => k !== CACHE_NAME).map((k) => caches.delete(k))))
      .then(() => self.clients.claim())
  );
});

self.addEventListener('fetch', (event) => {
  const req = event.request;
  if (req.method !== 'GET') return;
  const url = new URL(req.url);
  if (url.origin !== self.location.origin) return;
  // Inhalte der Arbeitskopie (Berichtsheft, Notizen, Bilder) nie cachen
  if (/\/0[0-9]_[^/]+\//.test(url.pathname)) return;

  event.respondWith(
    fetch(req).then((res) => {
      if (res && res.status === 200 && res.type === 'basic') {
        const copy = res.clone();
        caches.open(CACHE_NAME).then((cache) => cache.put(req, copy));
      }
      return res;
    }).catch(() =>
      caches.match(req).then((hit) => hit || (req.mode === 'navigate' ? caches.match('./dropzone.html') : Response.error()))
    )
  );
});
