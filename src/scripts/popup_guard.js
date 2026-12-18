(() => {
  try {
    if (!location || location.hostname === 'ferox.app' || location.protocol === 'chrome-extension:') return;
  } catch (_) {
    return;
  }
  if (window.__feroxPopupGuardInstalled) return;
  window.__feroxPopupGuardInstalled = true;
  if (typeof window.__feroxPopupGuardEnabled === 'undefined') {
    window.__feroxPopupGuardEnabled = true;
  }

  const FEROX_BRIDGE_TOKEN = '__FEROX_BRIDGE_TOKEN__';
  const feroxPostMsg = (window.chrome && window.chrome.webview && typeof window.chrome.webview.postMessage === 'function')
    ? window.chrome.webview.postMessage.bind(window.chrome.webview)
    : null;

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
    'login.microsoftonline.com',
    'login.live.com',
    'appleid.apple.com',
    'github.com',
    'facebook.com',
    'paypal.com',
    'checkout.stripe.com',
    'discord.com',
    'x.com',
    'twitter.com',
    'linkedin.com',
    'auth0.com',
    'okta.com',
    'login.yahoo.com',
    'id.zalo.me'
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

  function isPopunderFeatures(features) {
    if (!features) return false;
    return /(?:^|[,\s])(width|height|left|top|popup|menubar|toolbar|location|status|resizable|scrollbars)\b/i.test(String(features));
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
      feroxPostMsg({
        __feroxPopupBlocked: true,
        ferox_token: FEROX_BRIDGE_TOKEN,
        url,
      });
    } catch (_) {}
  }

  let lastGestureTs = 0;
  let lastGestureOpenedCount = 0;
  let lastRealAnchorSite = '';

  function recordGesture(e) {
    if (e && e.isTrusted === false) return;
    lastGestureTs = Date.now();
    lastGestureOpenedCount = 0;
    lastRealAnchorSite = '';
    const target = e && e.target;
    const anchor = target && typeof target.closest === 'function' ? target.closest('a[href]') : null;
    if (anchor && !isSuspiciousOverlayAnchor(anchor)) {
      const info = parseUrlInfo(anchor.getAttribute('href'));
      if (info.protocol === 'http:' || info.protocol === 'https:') {
        lastRealAnchorSite = info.site;
      }
    }
  }

  window.addEventListener('pointerdown', recordGesture, true);
  window.addEventListener('keydown', (e) => {
    if (e && e.isTrusted !== false && (e.key === 'Enter' || e.key === ' ')) {
      recordGesture(e);
    }
  }, true);

  window.addEventListener('click', (e) => {
    if (window.__feroxPopupGuardEnabled === false) return;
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

  const origOpen = window.open;
  if (typeof origOpen === 'function') {
    window.open = function(rawUrl, target, features) {
      if (window.__feroxPopupGuardEnabled === false) {
        return origOpen.apply(this, arguments);
      }
      const tgt = String(target || '').toLowerCase();
      if (tgt === '_self' || tgt === '_top' || tgt === '_parent') {
        return origOpen.apply(this, arguments);
      }
      const isBlank = !rawUrl || String(rawUrl).trim() === '' || /^about:blank$/i.test(String(rawUrl).trim()) || /^javascript:/i.test(String(rawUrl).trim());
      const info = parseUrlInfo(rawUrl);
      const pageSite = siteKey(location.hostname);

      if (!isBlank && info.protocol !== 'http:' && info.protocol !== 'https:') {
        return origOpen.apply(this, arguments);
      }
      if (!isBlank && info.site && pageSite && info.site === pageSite) {
        return origOpen.apply(this, arguments);
      }
      if (!isBlank && isTrustedHost(info.host)) {
        return origOpen.apply(this, arguments);
      }

      const now = Date.now();
      const recentGesture = now - lastGestureTs <= 1200;
      const hasFeatures = isPopunderFeatures(features);
      const matchesClickedAnchor = !isBlank && info.site && lastRealAnchorSite && info.site === lastRealAnchorSite;

      if (isBlank || hasFeatures || !recentGesture || lastGestureOpenedCount >= 1 || !matchesClickedAnchor) {
        notifyBlocked(isBlank ? '' : info.href);
        return null;
      }

      lastGestureOpenedCount += 1;
      return origOpen.apply(this, arguments);
    };
  }

  const origAnchorClick = HTMLAnchorElement.prototype.click;
  if (typeof origAnchorClick === 'function') {
    HTMLAnchorElement.prototype.click = function() {
      if (window.__feroxPopupGuardEnabled !== false && !this.isConnected && !this.hasAttribute('download')) {
        const tgt = (this.getAttribute('target') || '').toLowerCase();
        if (tgt === '_blank' || tgt === '') {
          const info = parseUrlInfo(this.getAttribute('href'));
          const pageSite = siteKey(location.hostname);
          if ((info.protocol === 'http:' || info.protocol === 'https:') && info.site !== pageSite && !isTrustedHost(info.host)) {
            notifyBlocked(info.href);
            return;
          }
        }
      }
      return origAnchorClick.apply(this, arguments);
    };
  }
})();
