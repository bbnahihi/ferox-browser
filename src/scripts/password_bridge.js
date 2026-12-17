(() => {
  try {
    if (!location || location.hostname === 'ferox.app' || location.protocol === 'chrome-extension:') return;
  } catch (_) {
    return;
  }
  if (window.__feroxPwBridgeInstalled) return;
  window.__feroxPwBridgeInstalled = true;

  let lastSentSig = '';
  let lastSentAt = 0;

  function isVisibleInput(el) {
    if (!el || el.disabled || el.type === 'hidden') return false;
    const style = window.getComputedStyle ? getComputedStyle(el) : null;
    if (style && (style.display === 'none' || style.visibility === 'hidden')) return false;
    return true;
  }

  function findUsernameForPassword(pwEl, scope) {
    const root = scope || pwEl.form || document;
    const inputs = Array.from(root.querySelectorAll('input'));
    const pwIdx = inputs.indexOf(pwEl);
    for (let i = (pwIdx >= 0 ? pwIdx - 1 : inputs.length - 1); i >= 0; i--) {
      const inp = inputs[i];
      if (!isVisibleInput(inp)) continue;
      const t = (inp.type || 'text').toLowerCase();
      if (t === 'email' || t === 'text' || t === 'tel') {
        const val = (inp.value || '').trim();
        if (val) return val;
      }
    }
    return '';
  }

  function captureFromScope(scope) {
    try {
      const root = scope || document;
      const pws = Array.from(root.querySelectorAll('input[type="password"]'));
      let targetPw = null;
      for (const pw of pws) {
        if (isVisibleInput(pw) && pw.value && pw.value.length > 0) {
          targetPw = pw;
          break;
        }
      }
      if (!targetPw) return;
      const password = targetPw.value;
      const username = findUsernameForPassword(targetPw, targetPw.form || root);
      const sig = `${username}\0${password}`;
      const now = Date.now();
      if (sig === lastSentSig && now - lastSentAt < 1500) return;
      lastSentSig = sig;
      lastSentAt = now;
      window.chrome?.webview?.postMessage({
        __feroxPasswordSave: true,
        username,
        password
      });
    } catch (_) {}
  }

  document.addEventListener('submit', (ev) => {
    captureFromScope(ev.target && ev.target.querySelectorAll ? ev.target : document);
  }, true);

  document.addEventListener('keydown', (ev) => {
    if (ev.key === 'Enter' && ev.target && ev.target.tagName === 'INPUT' && (ev.target.type || '').toLowerCase() === 'password') {
      captureFromScope(ev.target.form || document);
    }
  }, true);

  document.addEventListener('click', (ev) => {
    const btn = ev.target && ev.target.closest ? ev.target.closest('button, input[type="submit"], [role="button"]') : null;
    if (!btn) return;
    const scope = btn.form || btn.closest('form, main, section, div') || document;
    if (scope && scope.querySelector && scope.querySelector('input[type="password"]')) {
      captureFromScope(scope);
    }
  }, true);
})();
