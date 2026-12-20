(() => {
  try {
    if (!location || location.hostname === 'ferox.app' || location.protocol === 'chrome-extension:') return;
    const sym = Symbol.for('__FEROX_INTERNAL_KEY__');
    let ns = window[sym];
    if (!ns) {
      ns = Object.create(null);
      Object.defineProperty(window, sym, {
        value: ns,
        enumerable: false,
        configurable: true,
        writable: false,
      });
    }
    if (window.chrome && window.chrome.webview) {
      const wv = window.chrome.webview;
      if (!ns.postMessage && typeof wv.postMessage === 'function') {
        Object.defineProperty(ns, 'postMessage', {
          value: wv.postMessage.bind(wv),
          enumerable: false,
          configurable: false,
          writable: false,
        });
      }
      try {
        delete window.chrome.webview;
      } catch (_) {}
    }
  } catch (_) {}
})();
