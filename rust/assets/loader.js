// --- Start ---------------------------------------------------------------
document.documentElement.dataset.theme = localStorage.getItem('cockpit2_theme') || 'auto';
(async () => {
  try {
    const res = await fetch('cockpit_bg.wasm?v=__VERSION__', { cache: 'no-cache' });
    if (!res.ok) throw new Error('cockpit_bg.wasm: HTTP ' + res.status);
    await __wbg_init({ module_or_path: await res.arrayBuffer() });
  } catch (err) {
    console.error(err);
    const box = document.getElementById('loading');
    if (box) {
      box.textContent = '';
      const h = document.createElement('h2');
      h.textContent = 'Das Cockpit konnte nicht starten.';
      const p = document.createElement('p');
      p.textContent = 'Bitte über das Desktop-Icon bzw. start_cockpit.cmd öffnen und mit F5 neu laden. Fehler: ' + (err && err.message ? err.message : err);
      box.append(h, p);
    }
  }
})();
if ('serviceWorker' in navigator && (location.hostname === 'localhost' || location.hostname === '127.0.0.1')) {
  navigator.serviceWorker.register('./sw.js').catch(() => {});
}
