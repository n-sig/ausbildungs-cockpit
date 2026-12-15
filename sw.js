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

const CACHE_VERSION = 'v12';
const CACHE_NAME = 'cockpit-cache-' + CACHE_VERSION;
const CORE_ASSETS = [
  './dropzone.html',
  './app.ico',
  './python-runner.html'
];

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches.open(CACHE_NAME)
      // frisch vom Server, nicht die alte Seite aus dem Browser-Cache
      .then((cache) => cache.addAll(CORE_ASSETS.map((u) => new Request(u, { cache: 'no-cache' }))).catch(() => {}))
      .then(() => self.skipWaiting())
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches.keys()
      .then((keys) => {
        const old = keys.filter((k) => k !== CACHE_NAME);
        // Wechsel von einem Worker bis v6 (nicht beim ersten Start): Der holte Seiten ohne Rueckfrage beim
        // Server, ein offenes Fenster kann deshalb noch die alte dropzone.html aus dem Browser-Cache zeigen,
        // die nicht zur neuen cockpit_bg.wasm passt. Ab v7 fragt der Worker immer nach, spaeter also kein Neuladen.
        const upgrade = old.some((k) => /^cockpit-cache-v[1-6]$/.test(k));
        return Promise.all(old.map((k) => caches.delete(k))).then(() => upgrade);
      })
      .then((upgrade) => self.clients.claim().then(() => upgrade))
      // dann jedes Cockpit-Fenster einmal neu laden, jetzt ueber diesen Worker und damit frisch vom Server.
      // Nicht auf navigate() warten: Die Navigation kommt als fetch zu diesem Worker, und der bearbeitet fetch
      // erst, wenn activate fertig ist. Haengt navigate() an waitUntil, warten beide aufeinander.
      .then((upgrade) => upgrade && self.clients.matchAll({ type: 'window' }).then((list) => {
        list.filter((c) => c.frameType === 'top-level').forEach((c) => { c.navigate(c.url).catch(() => {}); });
      }))
  );
});

self.addEventListener('fetch', (event) => {
  const req = event.request;
  if (req.method !== 'GET') return;
  const url = new URL(req.url);
  if (url.origin !== self.location.origin) return;
  // Inhalte der Arbeitskopie (Berichtsheft, Notizen, Bilder) nie cachen
  if (/\/0[0-9]_[^/]+\//.test(url.pathname)) return;

  // Immer beim lokalen Server nachfragen (Antwort 304, wenn unveraendert): Ohne Cache-Control darf der
  // Browser sonst nach einem git pull eine alte dropzone.html aus seinem Cache nehmen, die nicht zur
  // neuen cockpit_bg.wasm passt. Seiten gehen ueber die URL als einfache GET-Anfrage (aeltere Browser
  // lehnen es ab, eine Seitenanfrage mit Optionen zu kopieren).
  const fresh = req.mode === 'navigate'
    ? fetch(req.url, { cache: 'no-cache', credentials: 'same-origin', redirect: 'manual' })
    : fetch(new Request(req, { cache: 'no-cache' }));
  event.respondWith(
    fresh.then((res) => {
      if (res && res.status === 200 && res.type === 'basic') {
        const copy = res.clone();
        caches.open(CACHE_NAME).then((cache) => cache.put(req, copy));
      }
      return res;
    }).catch(() =>
      caches.match(req).then((hit) => hit
        || (req.mode === 'navigate' ? caches.match('./dropzone.html')
          // Das Symbol kommt als app.ico?v=<Version>: notfalls das beim Installieren geholte app.ico
          : url.pathname.endsWith('/app.ico') ? caches.match('./app.ico').then((ico) => ico || Response.error())
          : Response.error()))
    )
  );
});
