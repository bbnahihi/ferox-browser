(() => {
  try {
    if (!location || location.hostname === 'ferox.app' || location.protocol === 'chrome-extension:') return;
  } catch (_) {
    return;
  }
  const IS_TOP_FRAME = (() => {
    try { return window === window.top; } catch (_) { return false; }
  })();
  if (!IS_TOP_FRAME) return;
  const nsSym = Symbol.for('__FEROX_INTERNAL_KEY__');
  let ns = window[nsSym];
  if (!ns) {
    ns = Object.create(null);
    Object.defineProperty(window, nsSym, { value: ns, enumerable: false, configurable: true, writable: false });
  }
  if (ns.popupGuardInstalled) return;
  ns.popupGuardInstalled = true;

  const FEROX_BRIDGE_TOKEN = '__FEROX_BRIDGE_TOKEN__';
  const FEROX_HOST_TOKEN = '__FEROX_HOST_TOKEN__';
  let guardEnabled = true;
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
  if (window.chrome && window.chrome.webview && typeof window.chrome.webview.addEventListener === 'function') {
    window.chrome.webview.addEventListener('message', (ev) => {
      if (!ev || ev.isTrusted !== true) return;
      const d = ev.data;
      if (d && d.__feroxHostPopupGuard === true && d.ferox_host_token === FEROX_HOST_TOKEN) {
        guardEnabled = Boolean(d.enabled);
      }
    });
  }

  const TWO_LABEL_TLDS = new Set([
    'co.uk', 'org.uk', 'ac.uk', 'gov.uk',
    'com.vn', 'net.vn', 'org.vn', 'edu.vn', 'gov.vn',
    'com.au', 'net.au', 'org.au', 'edu.au',
    'co.jp', 'ne.jp', 'or.jp', 'ac.jp',
    'co.kr', 'or.kr', 'com.tw', 'com.hk', 'com.sg',
    'com.br', 'com.mx', 'co.in', 'co.id', 'co.th'
  ]);

  const TRUSTED_HOSTS = [
    'accounts.google.com',
    'apis.google.com',
    'login.microsoftonline.com',
    'login.live.com',
    'login.windows.net',
    'account.microsoft.com',
    'appleid.apple.com',
    'idmsa.apple.com',
    'github.com',
    'gitlab.com',
    'bitbucket.org',
    'facebook.com',
    'paypal.com',
    'checkout.stripe.com',
    'billing.stripe.com',
    'discord.com',
    'x.com',
    'twitter.com',
    'linkedin.com',
    'auth0.com',
    'okta.com',
    'oktapreview.com',
    'onelogin.com',
    'duosecurity.com',
    'pingidentity.com',
    'b2clogin.com',
    'amazoncognito.com',
    'clerk.accounts.dev',
    'clerk.com',
    'supabase.co',
    'firebaseapp.com',
    'workos.com',
    'stytch.com',
    'kinde.com',
    'frontegg.com',
    'descope.com',
    'id.atlassian.com',
    'login.salesforce.com',
    'signin.aws.amazon.com',
    'login.steampowered.com',
    'steamcommunity.com',
    'oauth.telegram.org',
    'accounts.spotify.com',
    'account.battle.net',
    'accounts.nintendo.com',
    'epicgames.com',
    'sonyentertainmentnetwork.com',
    'my.account.sony.com',
    'login.yahoo.com',
    'login.yahoo.co.jp',
    'id.zalo.me',
    'oauth.zaloapp.com',
    'twitch.tv',
    'slack.com',
    'accounts.snapchat.com',
    'access.line.me',
    'kakao.com',
    'accounts.kakao.com',
    'login.yandex.ru',
    'id.vk.com',
    'oauth.vk.com',
    'accounts.shopify.com'
  ];

  function siteKey(host) {
    const clean = String(host || '').toLowerCase().replace(/\.+$/, '');
    if (!clean || clean === 'localhost' || /^\d+\.\d+\.\d+\.\d+$/.test(clean) || clean.includes(':')) {
      return clean;
    }
    const parts = clean.split('.').filter(Boolean);
    if (parts.length <= 2) return clean;
    const tail2 = parts.slice(-2).join('.');
    if (TWO_LABEL_TLDS.has(tail2) && parts.length >= 3) {
      return parts.slice(-3).join('.');
    }
    return tail2;
  }

  function isTrustedHost(host) {
    const clean = String(host || '').toLowerCase().replace(/\.+$/, '');
    if (!clean) return false;
    return TRUSTED_HOSTS.some((h) => clean === h || clean.endsWith('.' + h));
  }

  function parseUrlInfo(raw) {
    try {
      const u = new URL(String(raw || 'about:blank'), location.href);
      return {
        href: u.href,
        protocol: u.protocol,
        host: (u.hostname || '').toLowerCase(),
        site: siteKey(u.hostname || ''),
      };
    } catch (_) {
      return { href: String(raw || ''), protocol: '', host: '', site: '' };
    }
  }

  function isSuspiciousOverlayAnchor(anchor) {
    if (!anchor || !anchor.isConnected) return true;
    let cs;
    try {
      cs = getComputedStyle(anchor);
    } catch (_) {
      return false;
    }
    if (!cs) return false;
    if (cs.display === 'none' || cs.visibility === 'hidden' || parseFloat(cs.opacity || '1') <= 0.05) {
      return true;
    }
    const rect = anchor.getBoundingClientRect();
    if (rect.width <= 1 || rect.height <= 1) return true;
    const vw = window.innerWidth || document.documentElement?.clientWidth || 1280;
    const vh = window.innerHeight || document.documentElement?.clientHeight || 720;
    if ((cs.position === 'fixed' || cs.position === 'absolute') && rect.width >= vw * 0.55 && rect.height >= vh * 0.55) {
      const hasText = (anchor.textContent || '').trim().length > 0;
      const hasMedia = Boolean(anchor.querySelector('img, svg, video, canvas, picture'));
      if (!hasText && !hasMedia) return true;
    }
    return false;
  }

  let lastNotifiedUrl = '';
  let lastNotifyTs = 0;
  function notifyBlocked(url) {
    if (!feroxPostMsg || !url) return;
    if (!/^https?:\/\//i.test(url)) return;
    const now = Date.now();
    if (url === lastNotifiedUrl && now - lastNotifyTs < 1500) return;
    lastNotifiedUrl = url;
    lastNotifyTs = now;
    try {
      safePost({
        __feroxPopupBlocked: true,
        ferox_token: FEROX_BRIDGE_TOKEN,
        url,
      });
    } catch (_) {}
  }

  window.addEventListener('click', (e) => {
    if (!guardEnabled) return;
    if (!e || e.isTrusted === false) return;
    const target = e.target;
    const anchor = target && typeof target.closest === 'function' ? target.closest('a[href]') : null;
    if (!anchor) return;
    const rawHref = anchor.getAttribute('href') || '';
    if (!rawHref || rawHref.startsWith('#')) return;
    const info = parseUrlInfo(rawHref);
    if (info.protocol !== 'http:' && info.protocol !== 'https:') return;
    const pageSite = siteKey(location.hostname);
    if (info.site && pageSite && info.site === pageSite) return;
    if (isTrustedHost(info.host)) return;
    if (anchor.hasAttribute('download')) return;

    const tgt = (anchor.getAttribute('target') || '').toLowerCase();
    if (tgt === '_blank' && isSuspiciousOverlayAnchor(anchor)) {
      e.preventDefault();
      e.stopImmediatePropagation();
      notifyBlocked(info.href);
    }
  }, true);
})();
