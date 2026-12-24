(() => {
  try {
    if (!location || location.hostname === 'ferox.app' || location.protocol === 'chrome-extension:') return;
  } catch (_) {
    return;
  }
  const nsSym = Symbol.for('__FEROX_INTERNAL_KEY__');
  let ns = window[nsSym];
  if (!ns) {
    ns = Object.create(null);
    Object.defineProperty(window, nsSym, { value: ns, enumerable: false, configurable: true, writable: false });
  }
  if (ns.pwBridgeInstalled) return;
  ns.pwBridgeInstalled = true;

  const FEROX_BRIDGE_TOKEN = '__FEROX_BRIDGE_TOKEN__';
  const FEROX_HOST_TOKEN = '__FEROX_HOST_TOKEN__';
  const feroxPostMsg = (window.chrome && window.chrome.webview && typeof window.chrome.webview.postMessage === 'function')
    ? window.chrome.webview.postMessage.bind(window.chrome.webview)
    : null;
  const objCreate = Object.create;
  const objKeys = Object.keys;
  // The dropdown is built after page scripts ran, so page overrides of these must not see it.
  const reflectApply = Reflect.apply;
  const nativeAddListener = EventTarget.prototype.addEventListener;
  const nativeAttachShadow = Element.prototype.attachShadow;
  const listen = (el, type, fn) => reflectApply(nativeAddListener, el, [type, fn]);
  const safePost = (fields) => {
    if (!feroxPostMsg) return;
    const obj = objCreate(null);
    const keys = objKeys(fields);
    for (let i = 0; i < keys.length; i++) obj[keys[i]] = fields[keys[i]];
    feroxPostMsg(obj);
  };
  const IS_TOP_FRAME = (() => {
    try { return window === window.top; } catch (_) { return false; }
  })();

  const STEP_USER_KEY = '__ferox_last_user';
  const STEP_USER_TTL_MS = 300000;
  const PENDING_FILL_KEY = '__ferox_pending_fill';
  const PENDING_FILL_TTL_MS = 90000;
  const SVG_NS = 'http://www.w3.org/2000/svg';

  let pendingFillMem = null;
  let lastSentSig = '';
  let lastSentAt = 0;
  let lastFilledSig = '';
  let lastQueriedHref = '';
  let autoFilledForUrl = '';

  const pwState = {
    enabled: false,
    origin: '',
    lang: 'en',
    theme: 'dark',
    items: [],
  };

  let shadowHost = null;
  let shadowRoot = null;
  let badgeBtn = null;
  let dropdownEl = null;
  let activeInput = null;
  let dropdownOpen = false;
  let selectedIdx = 0;
  let filteredItems = [];
  let scanTimer = null;
  let hideBadgeTimer = null;

  function isVisibleInput(el) {
    if (!el || !el.isConnected || el.disabled || el.readOnly || el.type === 'hidden') return false;
    const style = window.getComputedStyle ? getComputedStyle(el) : null;
    if (style && (style.display === 'none' || style.visibility === 'hidden' || parseFloat(style.opacity || '1') < 0.2)) return false;
    if (el.getBoundingClientRect) {
      const r = el.getBoundingClientRect();
      if (r.width < 24 || r.height < 14) return false;
    }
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

  function inputMetaString(el) {
    return [el.name, el.id, el.placeholder, el.getAttribute('aria-label'), el.autocomplete]
      .filter(Boolean).join(' ').toLowerCase();
  }

  function isExcludedNonLoginInput(el) {
    const t = (el.type || 'text').toLowerCase();
    if (t !== 'email' && t !== 'text' && t !== 'tel') return true;
    const role = (el.getAttribute('role') || '').toLowerCase();
    if (role === 'searchbox' || role === 'combobox') return true;
    const meta = inputMetaString(el);
    return /search|query|filter|captcha|otp|totp|2fa|coupon|promo|tìm kiếm/.test(meta);
  }

  function isLikelyUsernameInput(el, allowGenericInForm) {
    if (!isVisibleInput(el) || isExcludedNonLoginInput(el)) return false;
    const t = (el.type || 'text').toLowerCase();
    const ac = (el.autocomplete || '').toLowerCase();
    const meta = inputMetaString(el);
    if (ac.includes('username') || ac.includes('email')) return true;
    if (t === 'email') return true;
    if (/user|email|e-mail|login|account|identifier|phone|mobile|signin|tài khoản|đăng nhập/.test(meta)) return true;
    if (allowGenericInForm && (t === 'text' || t === 'tel')) return true;
    return false;
  }

  function isLoginField(el) {
    if (!isVisibleInput(el) || el.tagName !== 'INPUT') return false;
    const t = (el.type || 'text').toLowerCase();
    if (t === 'password') return true;
    if (isExcludedNonLoginInput(el)) return false;
    const scope = el.form || el.getRootNode?.() || document;
    const hasNearbyPw = querySelectorAllDeep(scope, 'input[type="password"]').some(isVisibleInput);
    if (hasNearbyPw) return isLikelyUsernameInput(el, true);
    return isLikelyUsernameInput(el, false);
  }

  function isSignupPasswordInput(pwEl) {
    if (!pwEl) return false;
    const ac = (pwEl.autocomplete || '').toLowerCase();
    if (ac.includes('new-password')) return true;
    const scope = pwEl.form || pwEl.getRootNode?.() || document;
    const visPws = querySelectorAllDeep(scope, 'input[type="password"]').filter(isVisibleInput);
    return visPws.length >= 2;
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
        if (!isLikelyUsernameInput(inp, Boolean(inp.form))) continue;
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
      if (!isLikelyUsernameInput(inp, true)) continue;
      const val = (inp.value || '').trim();
      if (val) return val;
    }
    if (root !== document) {
      const docInputs = querySelectorAllDeep(document, 'input[type="email"], input[type="text"], input[type="tel"]');
      for (const inp of docInputs) {
        if (!isLikelyUsernameInput(inp, false)) continue;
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
      if (sig === lastFilledSig) return;
      const now = Date.now();
      if (sig === lastSentSig && now - lastSentAt < 1500) return;
      lastSentSig = sig;
      lastSentAt = now;
      try { sessionStorage.removeItem(STEP_USER_KEY); } catch (_) {}
      safePost({
        __feroxPasswordSave: true,
        ferox_token: FEROX_BRIDGE_TOKEN,
        username,
        password
      });
    } catch (_) {}
  }

  function readPendingFillId() {
    const now = Date.now();
    let rec = pendingFillMem;
    if (!rec) {
      try {
        const raw = sessionStorage.getItem(PENDING_FILL_KEY);
        if (raw) {
          const parsed = JSON.parse(raw);
          if (
            parsed &&
            typeof parsed.id === 'number' &&
            Number.isFinite(parsed.id) &&
            parsed.id > 0 &&
            typeof parsed.origin === 'string' &&
            typeof parsed.ts === 'number'
          ) {
            rec = { id: parsed.id, origin: parsed.origin, ts: parsed.ts };
            pendingFillMem = rec;
          } else {
            sessionStorage.removeItem(PENDING_FILL_KEY);
          }
        }
      } catch (_) {}
    }
    if (!rec) return null;
    if (now - rec.ts > PENDING_FILL_TTL_MS || rec.origin !== location.origin) {
      clearPendingFillId();
      return null;
    }
    return rec.id;
  }

  function savePendingFillId(id) {
    const numId = Number(id);
    if (!Number.isFinite(numId) || numId <= 0) return;
    const rec = { id: numId, origin: location.origin, ts: Date.now() };
    pendingFillMem = rec;
    try {
      sessionStorage.setItem(PENDING_FILL_KEY, JSON.stringify(rec));
    } catch (_) {}
  }

  function clearPendingFillId() {
    pendingFillMem = null;
    try {
      sessionStorage.removeItem(PENDING_FILL_KEY);
    } catch (_) {}
  }

  function makeSvgIcon(size, strokeWidth, shapes, rounded) {
    const svg = document.createElementNS(SVG_NS, 'svg');
    svg.setAttribute('width', String(size));
    svg.setAttribute('height', String(size));
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('fill', 'none');
    svg.setAttribute('stroke', 'currentColor');
    svg.setAttribute('stroke-width', String(strokeWidth));
    if (rounded) {
      svg.setAttribute('stroke-linecap', 'round');
      svg.setAttribute('stroke-linejoin', 'round');
    }
    svg.setAttribute('aria-hidden', 'true');
    for (let i = 0; i < shapes.length; i++) {
      const [tag, attrs] = shapes[i];
      const el = document.createElementNS(SVG_NS, tag);
      const keys = objKeys(attrs);
      for (let j = 0; j < keys.length; j++) {
        el.setAttribute(keys[j], String(attrs[keys[j]]));
      }
      svg.appendChild(el);
    }
    return svg;
  }

  function makeKeyIcon(size, strokeWidth, rounded) {
    return makeSvgIcon(size, strokeWidth, [
      ['circle', { cx: '7.5', cy: '15.5', r: '4.5' }],
      ['path', { d: 'm21 2-9.6 9.6' }],
      ['path', { d: 'm15.5 7.5 3 3L22 7l-3-3' }],
    ], rounded);
  }

  function makeUserIcon() {
    return makeSvgIcon(13, 2, [
      ['path', { d: 'M20 21v-2a4 4 0 0 0-4-4H8a4 4 0 0 0-4 4v2' }],
      ['circle', { cx: '12', cy: '7', r: '4' }],
    ], false);
  }

  function clearNode(node) {
    if (!node) return;
    if (typeof node.replaceChildren === 'function') {
      node.replaceChildren();
    } else {
      while (node.firstChild) node.removeChild(node.firstChild);
    }
  }

  function requestCredentials(force) {
    if (!IS_TOP_FRAME || !feroxPostMsg) return;
    if (location.protocol !== 'http:' && location.protocol !== 'https:') return;
    if (!force && lastQueriedHref === location.href) return;
    lastQueriedHref = location.href;
    safePost({
      __feroxPwQuery: true,
      ferox_token: FEROX_BRIDGE_TOKEN,
    });
  }

  function requestFill(id, isAuto, elHint) {
    if (!IS_TOP_FRAME || !feroxPostMsg || !id) return;
    ns.pwActiveInput = elHint || activeInput || null;
    safePost({
      __feroxPwFill: true,
      ferox_token: FEROX_BRIDGE_TOKEN,
      id,
      auto: Boolean(isAuto),
    });
  }

  function ensureShadowUi() {
    if (!IS_TOP_FRAME || shadowRoot) return;
    if (!document.documentElement) return;
    shadowHost = document.createElement('div');
    shadowHost.setAttribute('data-ferox-pw-ui', '1');
    shadowHost.style.cssText = 'position:fixed;top:0;left:0;width:0;height:0;z-index:2147483647;pointer-events:none;';
    shadowRoot = reflectApply(nativeAttachShadow, shadowHost, [{ mode: 'closed' }]);

    const style = document.createElement('style');
    style.textContent = `
      :host { all: initial; }
      .fpw-root {
        font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
        font-size: 13px;
        line-height: 1.35;
      }
      .fpw-badge {
        position: fixed;
        width: 22px;
        height: 22px;
        padding: 0;
        border: 1px solid rgba(255,255,255,0.16);
        border-radius: 6px;
        background: rgba(34, 29, 26, 0.92);
        color: #f4efea;
        display: none;
        align-items: center;
        justify-content: center;
        cursor: pointer;
        pointer-events: auto;
        box-shadow: 0 2px 6px rgba(0,0,0,0.28);
        transition: transform 110ms ease, background-color 110ms ease, border-color 110ms ease;
      }
      .fpw-root.light .fpw-badge {
        background: rgba(255,255,255,0.96);
        color: #1e1916;
        border-color: rgba(30,25,22,0.16);
        box-shadow: 0 2px 6px rgba(0,0,0,0.12);
      }
      .fpw-badge:hover, .fpw-badge.open {
        border-color: #3b82f6;
        color: #60a5fa;
        transform: scale(1.06);
      }
      .fpw-root.light .fpw-badge:hover, .fpw-root.light .fpw-badge.open {
        color: #2563eb;
      }
      .fpw-drop {
        position: fixed;
        min-width: 248px;
        max-width: 340px;
        border-radius: 10px;
        border: 1px solid rgba(255,255,255,0.14);
        background: #1d1816;
        color: #f4efea;
        box-shadow: 0 12px 32px rgba(0,0,0,0.45);
        padding: 6px;
        display: none;
        pointer-events: auto;
        box-sizing: border-box;
        animation: fpw-in 120ms cubic-bezier(0.2, 0.8, 0.2, 1);
      }
      .fpw-root.light .fpw-drop {
        background: #ffffff;
        color: #1e1916;
        border-color: rgba(30,25,22,0.14);
        box-shadow: 0 12px 30px rgba(0,0,0,0.16);
      }
      @keyframes fpw-in {
        from { opacity: 0; transform: translateY(-4px) scale(0.985); }
        to { opacity: 1; transform: none; }
      }
      .fpw-head {
        display: flex;
        align-items: center;
        gap: 6px;
        padding: 4px 8px 6px;
        font-size: 11px;
        font-weight: 600;
        color: #a99d95;
        border-bottom: 1px solid rgba(255,255,255,0.08);
        margin-bottom: 4px;
      }
      .fpw-root.light .fpw-head {
        color: #6b5f58;
        border-bottom-color: rgba(30,25,22,0.08);
      }
      .fpw-list {
        max-height: 210px;
        overflow-y: auto;
        display: flex;
        flex-direction: column;
        gap: 2px;
      }
      .fpw-item {
        width: 100%;
        display: flex;
        align-items: center;
        gap: 9px;
        padding: 7px 8px;
        border: none;
        border-radius: 7px;
        background: transparent;
        color: inherit;
        text-align: left;
        cursor: pointer;
        box-sizing: border-box;
      }
      .fpw-item:hover, .fpw-item.selected {
        background: rgba(59,130,246,0.16);
      }
      .fpw-ico {
        width: 24px;
        height: 24px;
        border-radius: 6px;
        background: rgba(255,255,255,0.06);
        display: inline-flex;
        align-items: center;
        justify-content: center;
        flex-shrink: 0;
        color: #60a5fa;
      }
      .fpw-root.light .fpw-ico {
        background: rgba(37,99,235,0.09);
        color: #2563eb;
      }
      .fpw-meta {
        flex: 1;
        min-width: 0;
        display: flex;
        flex-direction: column;
      }
      .fpw-user {
        font-weight: 600;
        font-size: 12.5px;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
      }
      .fpw-sub {
        font-size: 11px;
        color: #9b9088;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        display: flex;
        align-items: center;
        gap: 5px;
      }
      .fpw-root.light .fpw-sub { color: #6b5f58; }
      .fpw-tag {
        font-size: 10px;
        padding: 0 5px;
        border-radius: 999px;
        border: 1px solid rgba(59,130,246,0.35);
        color: #60a5fa;
      }
      .fpw-root.light .fpw-tag { color: #2563eb; }
    `;

    const wrap = document.createElement('div');
    wrap.className = 'fpw-root';

    badgeBtn = document.createElement('button');
    badgeBtn.type = 'button';
    badgeBtn.className = 'fpw-badge';
    badgeBtn.appendChild(makeKeyIcon(13, 2.1, true));
    listen(badgeBtn, 'mousedown', (e) => {
      if (e.isTrusted !== true) return;
      e.preventDefault();
      e.stopPropagation();
      if (!activeInput) return;
      if (dropdownOpen) {
        closeDropdown();
      } else {
        openDropdown(activeInput, true);
      }
    });

    dropdownEl = document.createElement('div');
    dropdownEl.className = 'fpw-drop';
    dropdownEl.setAttribute('role', 'listbox');

    wrap.appendChild(badgeBtn);
    wrap.appendChild(dropdownEl);
    shadowRoot.appendChild(style);
    shadowRoot.appendChild(wrap);
    document.documentElement.appendChild(shadowHost);
  }

  function applyShadowTheme() {
    if (!shadowRoot) return;
    const wrap = shadowRoot.querySelector('.fpw-root');
    if (wrap) {
      wrap.classList.toggle('light', pwState.theme === 'light');
    }
    if (badgeBtn) {
      badgeBtn.title = pwState.lang === 'vi' ? 'Điền mật khẩu đã lưu' : 'Fill saved password';
      badgeBtn.setAttribute('aria-label', badgeBtn.title);
    }
  }

  function computeFilteredItems(inp) {
    const items = Array.isArray(pwState.items) ? pwState.items : [];
    if (!inp || (inp.type || '').toLowerCase() === 'password') return items;
    const typed = (inp.value || '').trim().toLowerCase();
    if (!typed) return items;
    return items.filter((it) => (it.username || '').toLowerCase().includes(typed));
  }

  function positionUi() {
    if (!shadowRoot || !badgeBtn || !dropdownEl) return;
    if (!activeInput || !isVisibleInput(activeInput) || !pwState.enabled || pwState.items.length === 0) {
      hideAllUi();
      return;
    }
    const r = activeInput.getBoundingClientRect();
    const inView = r.bottom > 0 && r.top < window.innerHeight && r.right > 0 && r.left < window.innerWidth;
    if (!inView) {
      badgeBtn.style.display = 'none';
      dropdownEl.style.display = 'none';
      return;
    }
    const bw = 22;
    const bh = 22;
    const bx = Math.max(4, Math.min(window.innerWidth - bw - 4, r.right - bw - 6));
    const by = Math.max(4, Math.min(window.innerHeight - bh - 4, r.top + (r.height - bh) / 2));
    badgeBtn.style.left = `${Math.round(bx)}px`;
    badgeBtn.style.top = `${Math.round(by)}px`;
    badgeBtn.style.display = 'inline-flex';
    badgeBtn.classList.toggle('open', dropdownOpen);

    if (dropdownOpen) {
      const dw = Math.max(248, Math.min(340, Math.round(r.width)));
      dropdownEl.style.width = `${dw}px`;
      dropdownEl.style.display = 'block';
      const dh = dropdownEl.offsetHeight || 160;
      const spaceBelow = window.innerHeight - r.bottom - 8;
      const top = spaceBelow >= dh || spaceBelow >= r.top
        ? Math.min(window.innerHeight - dh - 6, r.bottom + 5)
        : Math.max(6, r.top - dh - 5);
      const left = Math.max(6, Math.min(window.innerWidth - dw - 6, r.left));
      dropdownEl.style.left = `${Math.round(left)}px`;
      dropdownEl.style.top = `${Math.round(top)}px`;
    } else {
      dropdownEl.style.display = 'none';
    }
  }

  function renderDropdown(allowFallbackAll) {
    if (!dropdownEl || !activeInput) return;
    const matched = computeFilteredItems(activeInput);
    filteredItems = matched.length > 0
      ? matched
      : (allowFallbackAll && Array.isArray(pwState.items) ? pwState.items.slice() : []);
    if (filteredItems.length === 0) {
      closeDropdown();
      return;
    }
    if (selectedIdx >= filteredItems.length) selectedIdx = 0;
    const title = pwState.lang === 'vi' ? 'Mật khẩu đã lưu' : 'Saved Passwords';
    const subTag = pwState.lang === 'vi' ? 'Cùng trang' : 'Related';

    clearNode(dropdownEl);
    const head = document.createElement('div');
    head.className = 'fpw-head';
    head.appendChild(makeKeyIcon(12, 2, false));
    const headTxt = document.createElement('span');
    headTxt.textContent = title;
    head.appendChild(headTxt);
    dropdownEl.appendChild(head);

    const list = document.createElement('div');
    list.className = 'fpw-list';
    filteredItems.forEach((item, idx) => {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = `fpw-item${idx === selectedIdx ? ' selected' : ''}`;
      btn.setAttribute('role', 'option');
      btn.setAttribute('aria-selected', idx === selectedIdx ? 'true' : 'false');

      const ico = document.createElement('span');
      ico.className = 'fpw-ico';
      ico.appendChild(makeUserIcon());

      const meta = document.createElement('span');
      meta.className = 'fpw-meta';

      const user = document.createElement('span');
      user.className = 'fpw-user';
      user.textContent = item.username || item.host || item.origin;

      const sub = document.createElement('span');
      sub.className = 'fpw-sub';
      const subHost = document.createElement('span');
      subHost.textContent = `${item.host || item.origin} • ••••••`;
      sub.appendChild(subHost);
      if (item.exact === false) {
        const tag = document.createElement('span');
        tag.className = 'fpw-tag';
        tag.textContent = subTag;
        sub.appendChild(tag);
      }

      meta.appendChild(user);
      meta.appendChild(sub);
      btn.appendChild(ico);
      btn.appendChild(meta);

      listen(btn, 'mouseenter', () => {
        selectedIdx = idx;
        list.querySelectorAll('.fpw-item').forEach((n, i) => n.classList.toggle('selected', i === idx));
      });
      listen(btn, 'mousedown', (e) => {
        if (e.isTrusted !== true) return;
        e.preventDefault();
        e.stopPropagation();
        chooseCredential(item);
      });
      list.appendChild(btn);
    });
    dropdownEl.appendChild(list);
    positionUi();
  }

  function chooseCredential(item) {
    if (!item) return;
    const targetInput = activeInput;
    const isPw = targetInput && (targetInput.type || '').toLowerCase() === 'password';
    if (!isPw) {
      savePendingFillId(item.id);
    } else {
      clearPendingFillId();
    }
    closeDropdown();
    requestFill(item.id, false, targetInput);
  }

  function openDropdown(inp, allowFallbackAll) {
    if (!IS_TOP_FRAME || !pwState.enabled || pwState.items.length === 0) return;
    ensureShadowUi();
    applyShadowTheme();
    activeInput = inp;
    dropdownOpen = true;
    selectedIdx = 0;
    renderDropdown(Boolean(allowFallbackAll));
  }

  function closeDropdown() {
    dropdownOpen = false;
    filteredItems = [];
    selectedIdx = 0;
    if (dropdownEl) dropdownEl.style.display = 'none';
    if (badgeBtn) badgeBtn.classList.remove('open');
  }

  function hideAllUi() {
    closeDropdown();
    if (badgeBtn) badgeBtn.style.display = 'none';
    activeInput = null;
  }

  function maybeAutoFillOnReady() {
    if (!IS_TOP_FRAME || !pwState.enabled || pwState.items.length === 0) return;
    if (pwState.origin !== location.origin) return;
    if (autoFilledForUrl === location.href) return;

    const visPws = querySelectorAllDeep(document, 'input[type="password"]').filter(isVisibleInput);
    if (visPws.length === 0) return;
    const pwEl = visPws[0];
    if (isSignupPasswordInput(pwEl) || (pwEl.value && pwEl.value.length > 0)) return;

    const pendingId = readPendingFillId();
    if (pendingId) {
      const matched = pwState.items.find((x) => x.id === pendingId);
      if (matched) {
        clearPendingFillId();
        autoFilledForUrl = location.href;
        requestFill(matched.id, true, pwEl);
        return;
      }
    }

    const exactItems = pwState.items.filter((x) => x.exact !== false);
    if (exactItems.length === 1) {
      autoFilledForUrl = location.href;
      requestFill(exactItems[0].id, true, pwEl);
    }
  }

  function scheduleScan() {
    if (!IS_TOP_FRAME) return;
    clearTimeout(scanTimer);
    scanTimer = setTimeout(() => {
      if (location.href !== lastQueriedHref) {
        autoFilledForUrl = '';
        requestCredentials(true);
        return;
      }
      if (pwState.enabled && pwState.items.length > 0) {
        maybeAutoFillOnReady();
        if (activeInput && isVisibleInput(activeInput)) {
          positionUi();
        }
      }
    }, 120);
  }

  function applyHostCredentials(payload) {
    try {
      if (!IS_TOP_FRAME || !payload || typeof payload !== 'object') return;
      pwState.enabled = Boolean(payload.enabled);
      pwState.origin = typeof payload.origin === 'string' ? payload.origin : '';
      pwState.lang = typeof payload.lang === 'string' ? payload.lang : 'en';
      pwState.theme = typeof payload.theme === 'string' ? payload.theme : 'dark';
      pwState.items = Array.isArray(payload.items) ? payload.items : [];
      if (!pwState.enabled || pwState.items.length === 0 || pwState.origin !== location.origin) {
        hideAllUi();
        return;
      }
      applyShadowTheme();
      maybeAutoFillOnReady();
      if (activeInput && isLoginField(activeInput)) {
        if (dropdownOpen) renderDropdown();
        else positionUi();
      } else {
        const focused = document.activeElement;
        if (focused && focused.tagName === 'INPUT' && isLoginField(focused)) {
          activeInput = focused;
          ensureShadowUi();
          applyShadowTheme();
          positionUi();
        }
      }
    } catch (_) {}
  }

  if (IS_TOP_FRAME && window.chrome && window.chrome.webview && typeof window.chrome.webview.addEventListener === 'function') {
    window.chrome.webview.addEventListener('message', (ev) => {
      if (!ev || ev.isTrusted !== true) return;
      const d = ev.data;
      if (d && d.__feroxHostPwCreds === true && d.ferox_host_token === FEROX_HOST_TOKEN) {
        applyHostCredentials(d);
      }
    });
  }

  ns.pwMarkFilled = (pwEl, userEl, u, p) => {
    if (p) {
      lastFilledSig = `${u || ''}\0${p}`;
    }
  };

  if (IS_TOP_FRAME) {
    document.addEventListener('focusin', (ev) => {
      if (ev.isTrusted !== true) return;
      clearTimeout(hideBadgeTimer);
      const path = ev.composedPath ? ev.composedPath() : [ev.target];
      const inp = path.find((n) => n && n.tagName === 'INPUT');
      if (!inp || !isLoginField(inp)) {
        hideAllUi();
        return;
      }
      activeInput = inp;
      ns.pwActiveInput = inp;
      if (pwState.origin !== location.origin) {
        requestCredentials(true);
      }
      if (!pwState.enabled || pwState.items.length === 0) return;
      ensureShadowUi();
      applyShadowTheme();
      if (!(inp.value || '').trim() && pwState.items.length > 0) {
        openDropdown(inp);
      } else {
        closeDropdown();
        positionUi();
      }
    }, true);

    document.addEventListener('focusout', () => {
      clearTimeout(hideBadgeTimer);
      hideBadgeTimer = setTimeout(() => {
        const ae = document.activeElement;
        if (ae && ae === shadowHost) return;
        if (!ae || !isLoginField(ae)) {
          hideAllUi();
        }
      }, 150);
    }, true);

    document.addEventListener('input', (ev) => {
      if (!dropdownOpen || !activeInput) return;
      const path = ev.composedPath ? ev.composedPath() : [ev.target];
      if (path.includes(activeInput)) {
        selectedIdx = 0;
        renderDropdown();
      }
    }, true);

    document.addEventListener('keydown', (ev) => {
      // Page scripts can dispatch key events: only a real key press may pick a credential.
      if (ev.isTrusted === true && dropdownOpen && filteredItems.length > 0) {
        if (ev.key === 'ArrowDown') {
          ev.preventDefault();
          ev.stopPropagation();
          selectedIdx = (selectedIdx + 1) % filteredItems.length;
          renderDropdown();
          return;
        }
        if (ev.key === 'ArrowUp') {
          ev.preventDefault();
          ev.stopPropagation();
          selectedIdx = (selectedIdx - 1 + filteredItems.length) % filteredItems.length;
          renderDropdown();
          return;
        }
        if (ev.key === 'Enter' && selectedIdx >= 0 && filteredItems[selectedIdx]) {
          ev.preventDefault();
          ev.stopPropagation();
          chooseCredential(filteredItems[selectedIdx]);
          return;
        }
        if (ev.key === 'Escape') {
          ev.preventDefault();
          ev.stopPropagation();
          closeDropdown();
          return;
        }
      }
      if (ev.key === 'Enter') {
        const path = ev.composedPath ? ev.composedPath() : [ev.target];
        const target = path.find((n) => n && n.tagName === 'INPUT');
        if (!target) return;
        const t = (target.type || 'text').toLowerCase();
        if (t === 'password' || t === 'email' || t === 'text' || t === 'tel') {
          captureFromScope(target.form || target.getRootNode?.() || document);
        }
      }
    }, true);

    window.addEventListener('scroll', () => {
      if (activeInput) positionUi();
    }, true);
    window.addEventListener('resize', () => {
      if (activeInput) positionUi();
    });
    window.addEventListener('pageshow', () => {
      autoFilledForUrl = '';
      requestCredentials(true);
    });
    window.addEventListener('popstate', scheduleScan);
    window.addEventListener('hashchange', scheduleScan);

    const observer = new MutationObserver(scheduleScan);
    const startObserve = () => {
      const target = document.documentElement || document;
      if (target) observer.observe(target, { childList: true, subtree: true });
      requestCredentials(true);
    };
    if (document.readyState === 'loading') {
      document.addEventListener('DOMContentLoaded', startObserve, { once: true });
    } else {
      startObserve();
    }
  } else {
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
  }

  document.addEventListener('submit', (ev) => {
    captureFromScope(ev.target && ev.target.querySelectorAll ? ev.target : document);
  }, true);

  document.addEventListener('click', (ev) => {
    const path = ev.composedPath ? ev.composedPath() : [ev.target];
    if (dropdownOpen && shadowHost && !path.includes(shadowHost) && !path.includes(activeInput)) {
      closeDropdown();
    }
    const btn = path.find((n) => n && n.matches && n.matches('button, input[type="submit"], [role="button"]'));
    if (!btn) return;
    const scope = btn.form || (btn.closest && btn.closest('form, main, section, div')) || btn.getRootNode?.() || document;
    captureFromScope(scope);
  }, true);
})();
