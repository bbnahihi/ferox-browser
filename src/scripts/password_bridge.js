(() => {
  try {
    if (!location || location.hostname === 'ferox.app' || location.protocol === 'chrome-extension:') return;
  } catch (_) {
    return;
  }
  if (window.__feroxPwBridgeInstalled) return;
  window.__feroxPwBridgeInstalled = true;
  const FEROX_BRIDGE_TOKEN = '__FEROX_BRIDGE_TOKEN__';
  const feroxPostMsg = (window.chrome && window.chrome.webview && typeof window.chrome.webview.postMessage === 'function')
    ? window.chrome.webview.postMessage.bind(window.chrome.webview)
    : null;

  const STEP_USER_KEY = '__ferox_last_user';
  const STEP_USER_TTL_MS = 300000;
  let lastSentSig = '';
  let lastSentAt = 0;

  function isVisibleInput(el) {
    if (!el || el.disabled || el.type === 'hidden') return false;
    const style = window.getComputedStyle ? getComputedStyle(el) : null;
    if (style && (style.display === 'none' || style.visibility === 'hidden')) return false;
    return true;
  }

  function querySelectorAllDeep(root, selector) {
    const out = [];
    const seen = new Set();
    function walk(node) {
      if (!node || seen.has(node)) return;
      seen.add(node);
      if (node.querySelectorAll) {
        node.querySelectorAll(selector).forEach((el) => out.push(el));
        node.querySelectorAll('*').forEach((el) => {
          if (el.shadowRoot) walk(el.shadowRoot);
        });
      }
    }
    walk(root || document);
    return out;
  }

  function readRememberedUsername() {
    try {
      const raw = sessionStorage.getItem(STEP_USER_KEY);
      if (!raw) return '';
      const parsed = JSON.parse(raw);
      if (!parsed || typeof parsed.u !== 'string' || typeof parsed.ts !== 'number') return '';
      if (Date.now() - parsed.ts > STEP_USER_TTL_MS) {
        sessionStorage.removeItem(STEP_USER_KEY);
        return '';
      }
      return parsed.u.trim();
    } catch (_) {
      return '';
    }
  }

  function rememberUsernameFromScope(scope) {
    try {
      const root = scope || document;
      const inputs = querySelectorAllDeep(root, 'input[type="email"], input[type="text"], input:not([type]), input[type="tel"]');
      for (const inp of inputs) {
        if (!isVisibleInput(inp)) continue;
        const val = (inp.value || '').trim();
        if (val) {
          sessionStorage.setItem(STEP_USER_KEY, JSON.stringify({ u: val, ts: Date.now() }));
          return;
        }
      }
    } catch (_) {}
  }

  function findUsernameForPassword(pwEl, scope) {
    const root = scope || pwEl.form || pwEl.getRootNode?.() || document;
    const inputs = querySelectorAllDeep(root, 'input');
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
    if (root !== document) {
      const docInputs = querySelectorAllDeep(document, 'input[type="email"], input[type="text"], input[type="tel"]');
      for (const inp of docInputs) {
        if (!isVisibleInput(inp)) continue;
        const val = (inp.value || '').trim();
        if (val) return val;
      }
    }
    return '';
  }

  function captureFromScope(scope) {
    try {
      const root = scope || document;
      const pws = querySelectorAllDeep(root, 'input[type="password"]');
      let targetPw = null;
      for (const pw of pws) {
        if (isVisibleInput(pw) && pw.value && pw.value.length > 0) {
          targetPw = pw;
          break;
        }
      }
      if (!targetPw && root !== document) {
        for (const pw of querySelectorAllDeep(document, 'input[type="password"]')) {
          if (isVisibleInput(pw) && pw.value && pw.value.length > 0) {
            targetPw = pw;
            break;
          }
        }
      }
      if (!targetPw) {
        rememberUsernameFromScope(root);
        return;
      }
      const password = targetPw.value;
      let username = findUsernameForPassword(targetPw, targetPw.form || root);
      if (!username) {
        username = readRememberedUsername();
      }
      const sig = `${username}\0${password}`;
      const now = Date.now();
      if (sig === lastSentSig && now - lastSentAt < 1500) return;
      lastSentSig = sig;
      lastSentAt = now;
      try { sessionStorage.removeItem(STEP_USER_KEY); } catch (_) {}
      if (feroxPostMsg) {
        feroxPostMsg({
          __feroxPasswordSave: true,
          ferox_token: FEROX_BRIDGE_TOKEN,
          username,
          password
        });
      }
    } catch (_) {}
  }

  document.addEventListener('submit', (ev) => {
    captureFromScope(ev.target && ev.target.querySelectorAll ? ev.target : document);
  }, true);

  document.addEventListener('keydown', (ev) => {
    if (ev.key !== 'Enter') return;
    const path = ev.composedPath ? ev.composedPath() : [ev.target];
    const target = path.find((n) => n && n.tagName === 'INPUT');
    if (!target) return;
    const t = (target.type || 'text').toLowerCase();
    if (t === 'password' || t === 'email' || t === 'text' || t === 'tel') {
      captureFromScope(target.form || target.getRootNode?.() || document);
    }
  }, true);

  document.addEventListener('click', (ev) => {
    const path = ev.composedPath ? ev.composedPath() : [ev.target];
    const btn = path.find((n) => n && n.matches && n.matches('button, input[type="submit"], [role="button"]'));
    if (!btn) return;
    const scope = btn.form || (btn.closest && btn.closest('form, main, section, div')) || btn.getRootNode?.() || document;
    captureFromScope(scope);
  }, true);
})();
