(function(){
  if (window.__feroxGlanceLinkInstalled) return;
  try {
    if (location && location.hostname === 'ferox.app') return;
  } catch(_) { return; }
  window.__feroxGlanceLinkInstalled = true;

  document.addEventListener('click', (e) => {
    if (!e || !e.altKey || e.ctrlKey || e.shiftKey || e.metaKey || e.button !== 0) return;
    const tgt = e.target;
    if (!tgt) return;
    if (tgt.closest && (tgt.closest('#ferox-mp-hud') || tgt.closest('#ferox-page-mp-placeholder'))) return;
    const a = tgt.closest ? tgt.closest('a[href]') : null;
    if (!a || !a.href || !/^https?:\/\//i.test(a.href)) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    try {
      if (window.chrome && window.chrome.webview && window.chrome.webview.postMessage) {
        window.chrome.webview.postMessage({ ferox_glance_url: a.href });
      }
    } catch(_) {}
  }, true);
})();
