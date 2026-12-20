(function(){
  try {
    if (location && location.hostname === 'ferox.app') return;
  } catch(_) { return; }
  const nsSym = Symbol.for('__FEROX_INTERNAL_KEY__');
  let ns = window[nsSym];
  if (!ns) {
    ns = Object.create(null);
    Object.defineProperty(window, nsSym, { value: ns, enumerable: false, configurable: true, writable: false });
  }
  if (ns.glanceLinkInstalled) return;
  ns.glanceLinkInstalled = true;
  const FEROX_BRIDGE_TOKEN = '__FEROX_BRIDGE_TOKEN__';
  const feroxPostMsg = (window.chrome && window.chrome.webview && typeof window.chrome.webview.postMessage === 'function')
    ? window.chrome.webview.postMessage.bind(window.chrome.webview)
    : null;
  const objCreate = Object.create;
  const objKeys = Object.keys;
  const safePost = (fields) => {
    if (!feroxPostMsg) return;
    const obj = objCreate(null);
    const keys = objKeys(fields);
    for (let i = 0; i < keys.length; i++) obj[keys[i]] = fields[keys[i]];
    feroxPostMsg(obj);
  };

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
      safePost({ ferox_glance_url: a.href, ferox_token: FEROX_BRIDGE_TOKEN });
    } catch(_) {}
  }, true);
})();
