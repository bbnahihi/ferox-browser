use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct RawMediaSnapshot {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub has_video: bool,
    #[serde(default)]
    pub is_playing: bool,
    #[serde(default)]
    pub is_muted: bool,
    #[serde(default = "default_volume")]
    pub volume: f64,
    #[serde(default = "default_rate")]
    pub playback_rate: f64,
    #[serde(default)]
    pub current_time: f64,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub is_live: bool,
    #[serde(default)]
    pub in_miniplayer: bool,
}

fn default_volume() -> f64 {
    1.0
}

fn default_rate() -> f64 {
    1.0
}

pub const MEDIA_BRIDGE_SCRIPT: &str = r#"(function(){
  if (window.__feroxMediaInstalled) return;
  try {
    if (location && location.hostname === 'ferox.app') return;
  } catch(_) { return; }
  window.__feroxMediaInstalled = true;
  const nativeWindowOpen = typeof window.open === 'function' ? window.open.bind(window) : null;

  let lastActiveEl = null;
  document.addEventListener('play', (e) => {
    const t = e && e.target;
    if (t && (t.tagName === 'VIDEO' || t.tagName === 'AUDIO')) lastActiveEl = t;
  }, true);
  document.addEventListener('playing', (e) => {
    const t = e && e.target;
    if (t && (t.tagName === 'VIDEO' || t.tagName === 'AUDIO')) lastActiveEl = t;
  }, true);
  document.addEventListener('pause', (e) => {
    const t = e && e.target;
    if (t && (t.tagName === 'VIDEO' || t.tagName === 'AUDIO')) lastActiveEl = t;
  }, true);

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

  function collectMediaElements(root, out) {
    if (!root || !root.querySelectorAll) return;
    let nodes;
    try {
      nodes = root.querySelectorAll('video, audio');
    } catch(_) {
      return;
    }
    for (let i = 0; i < nodes.length; i++) {
      out.push(nodes[i]);
    }
    let all;
    try {
      all = root.querySelectorAll('*');
    } catch(_) {
      return;
    }
    for (let i = 0; i < all.length; i++) {
      const sr = all[i].shadowRoot;
      if (sr) collectMediaElements(sr, out);
    }
  }

  function isUsableMedia(el) {
    if (!el || !el.isConnected) return false;
    return Boolean(
      el.currentSrc ||
      el.src ||
      el.readyState > 0 ||
      (Number.isFinite(el.duration) && el.duration > 0) ||
      !el.paused
    );
  }

  function videoArea(el) {
    try {
      const r = el.getBoundingClientRect();
      return Math.max(0, r.width) * Math.max(0, r.height);
    } catch(_) {
      return 0;
    }
  }

  function pickBestVideo() {
    if (mpMode === 'adopt' && mpVideoEl && mpVideoEl.isConnected) return mpVideoEl;
    const ytVid = document.querySelector('#movie_player video.html5-main-video');
    if (ytVid && isUsableMedia(ytVid)) return ytVid;

    const all = [];
    collectMediaElements(document, all);
    const videos = all.filter((el) => el.tagName === 'VIDEO' && isUsableMedia(el));
    if (videos.length === 0) return null;

    const playingVideo = videos.find((v) => !v.paused && !v.ended && v.videoWidth > 0);
    if (playingVideo) return playingVideo;

    if (lastActiveEl && lastActiveEl.tagName === 'VIDEO' && isUsableMedia(lastActiveEl)) {
      return lastActiveEl;
    }

    videos.sort((a, b) => {
      const aHasDim = a.videoWidth > 0 ? 1 : 0;
      const bHasDim = b.videoWidth > 0 ? 1 : 0;
      if (aHasDim !== bHasDim) return bHasDim - aHasDim;
      return videoArea(b) - videoArea(a);
    });
    return videos[0] || null;
  }

  function pickPrimaryMedia() {
    if (mpMode === 'adopt' && mpVideoEl && mpVideoEl.isConnected) return mpVideoEl;
    const all = [];
    collectMediaElements(document, all);
    const usable = all.filter(isUsableMedia);
    if (usable.length === 0) return null;

    const playingVideo = usable.find((el) => el.tagName === 'VIDEO' && !el.paused && !el.ended);
    if (playingVideo) return playingVideo;

    const playingAny = usable.find((el) => !el.paused && !el.ended);
    if (playingAny) return playingAny;

    if (lastActiveEl && isUsableMedia(lastActiveEl)) return lastActiveEl;

    const bestVid = pickBestVideo();
    if (bestVid) return bestVid;

    return usable[0] || null;
  }

  function readSnapshot() {
    const el = pickPrimaryMedia();
    if (!el) return null;

    let title = '';
    let artist = '';
    try {
      const md = navigator.mediaSession && navigator.mediaSession.metadata;
      if (md) {
        if (md.title) title = String(md.title).trim();
        if (md.artist) artist = String(md.artist).trim();
      }
    } catch(_) {}
    if (!title) {
      title = String(document.title || '').trim();
    }

    const bestVid = pickBestVideo();
    const rawDur = el.duration;
    const isLive = rawDur === Infinity;
    const duration = (!isLive && Number.isFinite(rawDur) && rawDur > 0) ? rawDur : 0;
    const cur = Number.isFinite(el.currentTime) && el.currentTime >= 0 ? el.currentTime : 0;
    const vol = Number.isFinite(el.volume) ? Math.max(0, Math.min(1, el.volume)) : 1;
    const rate = Number.isFinite(el.playbackRate) && el.playbackRate > 0 ? el.playbackRate : 1;

    return {
      title: title,
      artist: artist,
      has_video: Boolean(bestVid || el.tagName === 'VIDEO'),
      is_playing: Boolean(!el.paused && !el.ended),
      is_muted: Boolean(el.muted || vol === 0),
      volume: vol,
      playback_rate: rate,
      current_time: cur,
      duration: duration,
      is_live: isLive,
      in_miniplayer: Boolean(mpActive)
    };
  }

  function triggerSiteNav(selectors) {
    for (let i = 0; i < selectors.length; i++) {
      try {
        const btn = document.querySelector(selectors[i]);
        if (btn && typeof btn.click === 'function') {
          btn.click();
          return true;
        }
      } catch(_) {}
    }
    return false;
  }

  function runAction(act, val) {
    const el = pickPrimaryMedia();
    if (!el) return null;
    const nVal = Number(val);

    if (act === 'toggle_play') {
      if (el.paused || el.ended) {
        try {
          const p = el.play();
          if (p && typeof p.catch === 'function') p.catch(() => {});
        } catch(_) {}
      } else {
        try { el.pause(); } catch(_) {}
      }
    } else if (act === 'play') {
      try {
        const p = el.play();
        if (p && typeof p.catch === 'function') p.catch(() => {});
      } catch(_) {}
    } else if (act === 'pause') {
      try { el.pause(); } catch(_) {}
    } else if (act === 'seek_rel') {
      const delta = Number.isFinite(nVal) ? nVal : 0;
      try {
        const maxT = (Number.isFinite(el.duration) && el.duration > 0) ? el.duration : 1e9;
        el.currentTime = Math.max(0, Math.min(maxT, (el.currentTime || 0) + delta));
      } catch(_) {}
    } else if (act === 'seek_abs') {
      if (Number.isFinite(nVal)) {
        try {
          const maxT = (Number.isFinite(el.duration) && el.duration > 0) ? el.duration : 1e9;
          el.currentTime = Math.max(0, Math.min(maxT, nVal));
        } catch(_) {}
      }
    } else if (act === 'toggle_mute') {
      try {
        el.muted = !el.muted;
        if (!el.muted && el.volume === 0) el.volume = 0.5;
      } catch(_) {}
    } else if (act === 'set_volume') {
      if (Number.isFinite(nVal)) {
        const clamped = Math.max(0, Math.min(1, nVal));
        try {
          el.volume = clamped;
          el.muted = clamped === 0;
        } catch(_) {}
      }
    } else if (act === 'set_rate') {
      if (Number.isFinite(nVal) && nVal >= 0.25 && nVal <= 4.0) {
        try { el.playbackRate = nVal; } catch(_) {}
      }
    } else if (act === 'prev') {
      const ok = triggerSiteNav([
        'a.ytp-prev-button',
        'button[data-testid="control-button-skip-back"]',
        '.skipControl__previous',
        'button[aria-label*="Previous" i]'
      ]);
      if (!ok) {
        try { el.currentTime = Math.max(0, (el.currentTime || 0) - 10); } catch(_) {}
      }
    } else if (act === 'next') {
      const ok = triggerSiteNav([
        'a.ytp-next-button',
        'button[data-testid="control-button-skip-forward"]',
        '.skipControl__next',
        'button[aria-label*="Next" i]'
      ]);
      if (!ok) {
        try {
          const maxT = (Number.isFinite(el.duration) && el.duration > 0) ? el.duration : 1e9;
          el.currentTime = Math.min(maxT, (el.currentTime || 0) + 10);
        } catch(_) {}
      }
    }

    return readSnapshot();
  }

  let mpNonce = 0;
  let mpPinned = true;
  let mpLangEn = false;
  let mpActive = false;
  let mpMode = 'none';
  let mpWin = null;
  let mpVideoEl = null;
  let mpStream = null;
  let mpAdoptMeta = null;
  let mpPageCleanup = null;
  let mpWatcherCleanup = null;
  let hudCleanup = null;

  function postMp(act) {
    try {
      if (mpNonce && window.chrome && window.chrome.webview && window.chrome.webview.postMessage) {
        window.chrome.webview.postMessage({ ferox_mp_nonce: mpNonce, act: String(act) });
      }
    } catch(_) {}
  }

  function clearMiniplayerMarkup() {
    if (mpMode === 'adopt' && mpVideoEl && mpAdoptMeta) {
      const wasPlaying = !mpVideoEl.paused && !mpVideoEl.ended;
      try {
        mpVideoEl.style.cssText = mpAdoptMeta.cssText || '';
        if (mpAdoptMeta.hadControls) mpVideoEl.setAttribute('controls', '');
        const ph = document.getElementById('ferox-page-mp-placeholder');
        if (ph && ph.parentNode) {
          ph.parentNode.insertBefore(mpVideoEl, ph);
        } else if (mpAdoptMeta.parent) {
          if (mpAdoptMeta.nextSibling && mpAdoptMeta.nextSibling.parentNode === mpAdoptMeta.parent) {
            mpAdoptMeta.parent.insertBefore(mpVideoEl, mpAdoptMeta.nextSibling);
          } else {
            mpAdoptMeta.parent.appendChild(mpVideoEl);
          }
        }
        if (wasPlaying) {
          const p = mpVideoEl.play();
          if (p && typeof p.catch === 'function') p.catch(() => {});
        }
      } catch(_) {}
    }

    if (mpStream) {
      try { mpStream.getTracks().forEach((t) => { try { t.stop(); } catch(_) {} }); } catch(_) {}
      mpStream = null;
    }

    if (typeof mpWatcherCleanup === 'function') {
      try { mpWatcherCleanup(); } catch(_) {}
      mpWatcherCleanup = null;
    }
    if (typeof mpPageCleanup === 'function') {
      try { mpPageCleanup(); } catch(_) {}
      mpPageCleanup = null;
    }
    if (typeof hudCleanup === 'function') {
      try { hudCleanup(); } catch(_) {}
      hudCleanup = null;
    }

    try {
      if (mpWin && !mpWin.closed) {
        mpWin.close();
      }
    } catch(_) {}
    mpWin = null;

    const oldPh = document.getElementById('ferox-page-mp-placeholder');
    if (oldPh) oldPh.remove();
    const oldPhStyle = document.getElementById('ferox-page-mp-style');
    if (oldPhStyle) oldPhStyle.remove();
    document.querySelectorAll('[data-ferox-mp-rel="1"]').forEach((el) => {
      el.removeAttribute('data-ferox-mp-rel');
    });

    const oldHud = document.getElementById('ferox-mp-hud');
    if (oldHud) oldHud.remove();
    const oldStyle = document.getElementById('ferox-miniplayer-style');
    if (oldStyle) oldStyle.remove();
    try { document.documentElement.removeAttribute('data-ferox-mp-hud'); } catch(_) {}

    document.querySelectorAll('[data-ferox-removed-controls="1"]').forEach((v) => {
      v.setAttribute('controls', '');
      v.removeAttribute('data-ferox-removed-controls');
    });
    document.querySelectorAll('[data-ferox-mp-video="1"]').forEach((v) => {
      v.removeAttribute('data-ferox-mp-video');
    });
    document.querySelectorAll('[data-ferox-mp-anc="1"]').forEach((a) => {
      a.removeAttribute('data-ferox-mp-anc');
    });

    mpActive = false;
    mpMode = 'none';
    mpVideoEl = null;
    mpAdoptMeta = null;
  }

  function mountPagePlaceholder(video, isAdopt) {
    if (typeof mpPageCleanup === 'function') {
      try { mpPageCleanup(); } catch(_) {}
      mpPageCleanup = null;
    }
    const prevPh = document.getElementById('ferox-page-mp-placeholder');
    if (prevPh) prevPh.remove();
    const prevStyle = document.getElementById('ferox-page-mp-style');
    if (prevStyle) prevStyle.remove();
    document.querySelectorAll('[data-ferox-mp-rel="1"]').forEach((el) => {
      el.removeAttribute('data-ferox-mp-rel');
    });

    if (!video || !video.isConnected) return;

    const phStyle = document.createElement('style');
    phStyle.id = 'ferox-page-mp-style';
    phStyle.textContent = `
      [data-ferox-mp-rel="1"] {
        position: relative !important;
      }
      #ferox-page-mp-placeholder {
        display: flex !important;
        flex-direction: column !important;
        align-items: center !important;
        justify-content: center !important;
        gap: 10px !important;
        padding: 16px !important;
        box-sizing: border-box !important;
        background: rgba(12, 14, 20, 0.92) !important;
        backdrop-filter: blur(22px) !important;
        -webkit-backdrop-filter: blur(22px) !important;
        color: #f8fafc !important;
        font-family: "Segoe UI Variable", "Segoe UI", system-ui, sans-serif !important;
        text-align: center !important;
        z-index: 2147483640 !important;
        pointer-events: auto !important;
        user-select: none !important;
      }
      #ferox-page-mp-placeholder .fmp-ph-icon {
        color: #60a5fa !important;
        display: inline-flex !important;
        align-items: center !important;
        justify-content: center !important;
      }
      #ferox-page-mp-placeholder .fmp-ph-label {
        font-size: 13px !important;
        font-weight: 600 !important;
        line-height: 1.4 !important;
        color: rgba(248, 250, 252, 0.94) !important;
      }
      #ferox-page-mp-return {
        height: 32px !important;
        padding: 0 14px !important;
        border-radius: 999px !important;
        border: 1px solid rgba(255, 255, 255, 0.2) !important;
        background: rgba(59, 130, 246, 0.9) !important;
        color: #ffffff !important;
        font-size: 12px !important;
        font-weight: 600 !important;
        cursor: pointer !important;
        transition: background-color 140ms ease !important;
      }
      #ferox-page-mp-return:hover {
        background: rgba(37, 99, 235, 1) !important;
      }
      #ferox-page-mp-return:focus-visible {
        outline: 2px solid #93c5fd !important;
        outline-offset: 2px !important;
      }
    `;
    (document.head || document.documentElement).appendChild(phStyle);

    const ph = document.createElement('div');
    ph.id = 'ferox-page-mp-placeholder';
    const labelText = mpLangEn ? 'Playing in Miniplayer' : 'Đang phát trong Miniplayer';
    const btnText = mpLangEn ? 'Return to tab' : 'Đưa về tab';
    ph.innerHTML = `
      <span class="fmp-ph-icon" aria-hidden="true">
        <svg width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
          <rect x="2" y="4" width="20" height="15" rx="2"/>
          <rect x="11" y="10" width="9" height="7" rx="1" fill="currentColor" stroke="none"/>
        </svg>
      </span>
      <span class="fmp-ph-label"></span>
      <button type="button" id="ferox-page-mp-return"></button>
    `;
    ph.querySelector('.fmp-ph-label').textContent = labelText;
    const retBtn = ph.querySelector('#ferox-page-mp-return');
    retBtn.textContent = btnText;
    retBtn.addEventListener('click', (e) => {
      e.preventDefault();
      e.stopPropagation();
      postMp('return');
    });
    ph.addEventListener('click', (e) => {
      e.stopPropagation();
    });

    if (isAdopt) {
      const rect = video.getBoundingClientRect();
      const cs = window.getComputedStyle(video);
      if (cs.position === 'absolute' || cs.position === 'fixed') {
        ph.style.position = cs.position;
        ph.style.left = cs.left;
        ph.style.top = cs.top;
        ph.style.right = cs.right;
        ph.style.bottom = cs.bottom;
        ph.style.width = rect.width > 0 ? `${rect.width}px` : '100%';
        ph.style.height = rect.height > 0 ? `${rect.height}px` : '100%';
      } else {
        ph.style.position = 'relative';
        ph.style.display = cs.display === 'inline' ? 'inline-flex' : 'flex';
        ph.style.width = rect.width > 0 ? `${rect.width}px` : '100%';
        ph.style.height = rect.height > 0 ? `${rect.height}px` : '240px';
        ph.style.margin = cs.margin;
        ph.style.flex = cs.flex;
        ph.style.gridArea = cs.gridArea;
      }
      if (video.parentNode) {
        video.parentNode.insertBefore(ph, video);
      }
      return;
    }

    const playerBox = video.closest(
      '#movie_player, .video-player__container, .bpx-player-video-area, .vp-video-wrapper, [data-a-target="video-player"]'
    );
    if (playerBox) {
      if (window.getComputedStyle(playerBox).position === 'static') {
        playerBox.setAttribute('data-ferox-mp-rel', '1');
      }
      ph.style.position = 'absolute';
      ph.style.inset = '0';
      playerBox.appendChild(ph);
      return;
    }

    const parent = video.parentElement || document.body;
    if (parent && window.getComputedStyle(parent).position === 'static') {
      parent.setAttribute('data-ferox-mp-rel', '1');
    }
    const pr = parent ? parent.getBoundingClientRect() : { width: 0, height: 0 };
    const vr = video.getBoundingClientRect();
    if (
      parent &&
      parent !== document.body &&
      parent !== document.documentElement &&
      Math.abs(pr.width - vr.width) <= 24 &&
      Math.abs(pr.height - vr.height) <= 24
    ) {
      ph.style.position = 'absolute';
      ph.style.inset = '0';
      parent.appendChild(ph);
      return;
    }

    ph.style.position = 'absolute';
    const syncRect = () => {
      if (!video.isConnected || !ph.isConnected || !parent) return;
      const pRect = parent.getBoundingClientRect();
      const vRect = video.getBoundingClientRect();
      const left = video.offsetParent === parent ? video.offsetLeft : (vRect.left - pRect.left + parent.scrollLeft);
      const top = video.offsetParent === parent ? video.offsetTop : (vRect.top - pRect.top + parent.scrollTop);
      const width = vRect.width || video.offsetWidth;
      const height = vRect.height || video.offsetHeight;
      ph.style.left = `${left}px`;
      ph.style.top = `${top}px`;
      ph.style.width = `${Math.max(0, width)}px`;
      ph.style.height = `${Math.max(0, height)}px`;
    };
    if (parent) {
      parent.appendChild(ph);
      syncRect();
    }
    let ro = null;
    if (typeof ResizeObserver === 'function') {
      ro = new ResizeObserver(syncRect);
      try { ro.observe(video); } catch(_) {}
      if (parent) {
        try { ro.observe(parent); } catch(_) {}
      }
    }
    window.addEventListener('resize', syncRect);
    mpPageCleanup = () => {
      window.removeEventListener('resize', syncRect);
      if (ro) {
        try { ro.disconnect(); } catch(_) {}
      }
    };
  }

  function fmtHudTime(sec) {
    const s = Math.max(0, Math.floor(sec || 0));
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    const rem = s % 60;
    const pad = (v) => String(v).padStart(2, '0');
    return h > 0 ? `${h}:${pad(m)}:${pad(rem)}` : `${m}:${pad(rem)}`;
  }

  function buildHoverHud(targetWin, targetDoc) {
    const tWin = targetWin || window;
    const tDoc = targetDoc || document;
    const hud = tDoc.createElement('div');
    hud.id = 'ferox-mp-hud';

    const L = mpLangEn ? {
      pin: 'Pin Always on Top',
      ret: 'Return to tab',
      close: 'Close Miniplayer',
      play: 'Play / Pause',
      back10: 'Rewind 10s',
      fwd10: 'Forward 10s',
      prev: 'Previous / back',
      next: 'Next / forward',
      mute: 'Mute / Unmute',
      vol: 'Volume',
      speed: 'Playback speed',
      live: 'LIVE'
    } : {
      pin: 'Ghim luôn nổi trên cùng',
      ret: 'Đưa về tab',
      close: 'Đóng Miniplayer',
      play: 'Phát / Tạm dừng',
      back10: 'Tua lùi 10 giây',
      fwd10: 'Tua tới 10 giây',
      prev: 'Trước / tua lùi',
      next: 'Tiếp / tua tới',
      mute: 'Tắt / bật tiếng',
      vol: 'Âm lượng',
      speed: 'Tốc độ phát',
      live: 'TRỰC TIẾP'
    };

    const svgPlay = '<svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor"><polygon points="6 4 20 12 6 20 6 4"/></svg>';
    const svgPause = '<svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor"><rect x="6" y="4" width="4" height="16"/><rect x="14" y="4" width="4" height="16"/></svg>';
    const svgVol = '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/></svg>';
    const svgMute = '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><line x1="22" y1="9" x2="16" y2="15"/><line x1="16" y1="9" x2="22" y2="15"/></svg>';

    hud.innerHTML = `
      <div id="fmp-hit" class="fmp-hit"></div>
      <div id="fmp-top" class="fmp-top">
        <span id="fmp-title" class="fmp-title"></span>
        <div class="fmp-top-btns">
          <button type="button" id="fmp-pin" class="fmp-icon-btn" title="${L.pin}" aria-label="${L.pin}">
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 17v5"/><path d="M9 3h6l-1 6 3 3v2H7v-2l3-3-1-6z"/></svg>
          </button>
          <button type="button" id="fmp-ret" class="fmp-icon-btn" title="${L.ret}" aria-label="${L.ret}">
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="9 14 4 9 9 4"/><path d="M20 20v-7a4 4 0 0 0-4-4H4"/></svg>
          </button>
          <button type="button" id="fmp-close" class="fmp-icon-btn fmp-close" title="${L.close}" aria-label="${L.close}">
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>
          </button>
        </div>
      </div>
      <div class="fmp-center">
        <button type="button" id="fmp-b10" class="fmp-circle-btn" title="${L.back10}" aria-label="${L.back10}">
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 3-6.7L3 8"/><polyline points="3 3 3 8 8 8"/></svg>
        </button>
        <button type="button" id="fmp-play" class="fmp-circle-btn fmp-play-lg" title="${L.play}" aria-label="${L.play}">${svgPlay}</button>
        <button type="button" id="fmp-f10" class="fmp-circle-btn" title="${L.fwd10}" aria-label="${L.fwd10}">
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 1 1-3-6.7L21 8"/><polyline points="21 3 21 8 16 8"/></svg>
        </button>
      </div>
      <div id="fmp-bottom" class="fmp-bottom">
        <input id="fmp-seek" class="fmp-seek" type="range" min="0" max="100" step="0.5" value="0" aria-label="Timeline" />
        <div class="fmp-bar">
          <span id="fmp-time" class="fmp-time">0:00 / 0:00</span>
          <div class="fmp-bar-right">
            <button type="button" id="fmp-prev" class="fmp-icon-btn" title="${L.prev}" aria-label="${L.prev}">
              <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor"><polygon points="19 20 9 12 19 4 19 20"/><rect x="5" y="4" width="2.2" height="16"/></svg>
            </button>
            <button type="button" id="fmp-next" class="fmp-icon-btn" title="${L.next}" aria-label="${L.next}">
              <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor"><polygon points="5 4 15 12 5 20 5 4"/><rect x="16.8" y="4" width="2.2" height="16"/></svg>
            </button>
            <button type="button" id="fmp-mute" class="fmp-icon-btn" title="${L.mute}" aria-label="${L.mute}">${svgVol}</button>
            <input id="fmp-vol" class="fmp-vol" type="range" min="0" max="100" step="1" value="100" aria-label="${L.vol}" />
            <button type="button" id="fmp-rate" class="fmp-rate-btn" title="${L.speed}" aria-label="${L.speed}">1x</button>
          </div>
        </div>
      </div>
    `;

    tDoc.documentElement.appendChild(hud);

    const hitEl = tDoc.getElementById('fmp-hit');
    const topEl = tDoc.getElementById('fmp-top');
    const titleEl = tDoc.getElementById('fmp-title');
    const pinBtn = tDoc.getElementById('fmp-pin');
    const retBtn = tDoc.getElementById('fmp-ret');
    const closeBtn = tDoc.getElementById('fmp-close');
    const b10Btn = tDoc.getElementById('fmp-b10');
    const playBtn = tDoc.getElementById('fmp-play');
    const f10Btn = tDoc.getElementById('fmp-f10');
    const seekEl = tDoc.getElementById('fmp-seek');
    const timeEl = tDoc.getElementById('fmp-time');
    const prevBtn = tDoc.getElementById('fmp-prev');
    const nextBtn = tDoc.getElementById('fmp-next');
    const muteBtn = tDoc.getElementById('fmp-mute');
    const volEl = tDoc.getElementById('fmp-vol');
    const rateBtn = tDoc.getElementById('fmp-rate');

    let hideTimer = null;
    let scrubbing = false;
    let downState = null;
    let suppressClickUntil = 0;

    const syncHudState = () => {
      const snap = readSnapshot();
      if (!snap) return;
      const tText = snap.title || '';
      if (titleEl.textContent !== tText) titleEl.textContent = tText;
      playBtn.innerHTML = snap.is_playing ? svgPause : svgPlay;
      muteBtn.innerHTML = snap.is_muted ? svgMute : svgVol;
      pinBtn.classList.toggle('pinned', Boolean(mpPinned));

      if (!scrubbing) {
        if (snap.is_live || snap.duration <= 0) {
          seekEl.disabled = true;
          seekEl.value = 0;
          timeEl.textContent = snap.is_live ? L.live : fmtHudTime(snap.current_time);
        } else {
          seekEl.disabled = false;
          seekEl.max = String(snap.duration);
          seekEl.value = String(Math.min(snap.duration, snap.current_time));
          timeEl.textContent = `${fmtHudTime(snap.current_time)} / ${fmtHudTime(snap.duration)}`;
        }
        volEl.value = String(snap.is_muted ? 0 : Math.round(snap.volume * 100));
      }
      rateBtn.textContent = `${Number(snap.playback_rate.toFixed(2))}x`;
    };

    const showHud = () => {
      hud.classList.add('visible');
      tDoc.documentElement.setAttribute('data-ferox-mp-hud', '1');
      syncHudState();
      clearTimeout(hideTimer);
      if (!scrubbing) {
        hideTimer = setTimeout(() => {
          if (!scrubbing) hideHud();
        }, 1800);
      }
    };

    const hideHud = () => {
      clearTimeout(hideTimer);
      if (scrubbing) return;
      hud.classList.remove('visible');
      tDoc.documentElement.setAttribute('data-ferox-mp-hud', '0');
    };

    const onMove = () => showHud();
    const onMouseLeave = () => hideHud();
    const onBlur = () => {
      downState = null;
      hideHud();
    };
    const onMediaTick = () => {
      if (hud.classList.contains('visible')) syncHudState();
    };

    const onPointerDown = (e) => {
      if (e.button !== 0) return;
      const hudVisible = hud.classList.contains('visible');
      showHud();
      const tgt = e.target;
      if (hudVisible && tgt && tgt.closest && tgt.closest('input[type="range"]')) {
        downState = null;
        return;
      }
      downState = {
        x: e.clientX,
        y: e.clientY,
        isBtn: Boolean(hudVisible && tgt && tgt.closest && tgt.closest('button')),
        fired: false
      };
    };

    const onPointerMove = (e) => {
      showHud();
      if (!downState || downState.fired) return;
      if ((e.buttons & 1) === 0) {
        downState = null;
        return;
      }
      const threshold = downState.isBtn ? 6 : 4;
      if (Math.hypot(e.clientX - downState.x, e.clientY - downState.y) >= threshold) {
        downState.fired = true;
        downState = null;
        suppressClickUntil = Date.now() + 500;
        postMp('drag');
      }
    };

    const onPointerUp = () => {
      downState = null;
    };

    const onCaptureClick = (e) => {
      if (suppressClickUntil && Date.now() < suppressClickUntil) {
        e.preventDefault();
        e.stopImmediatePropagation();
        suppressClickUntil = 0;
      }
    };

    const onKeyDown = (e) => {
      if (e.code === 'Space' || e.key === ' ') {
        e.preventDefault();
        runAction('toggle_play', 0);
        showHud();
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault();
        runAction('seek_rel', -5);
        showHud();
      } else if (e.key === 'ArrowRight') {
        e.preventDefault();
        runAction('seek_rel', 5);
        showHud();
      } else if (e.key === 'm' || e.key === 'M') {
        runAction('toggle_mute', 0);
        showHud();
      }
    };

    hud.addEventListener('mousemove', onMove);
    tDoc.addEventListener('mousemove', onMove);
    tDoc.addEventListener('mouseleave', onMouseLeave);
    tWin.addEventListener('blur', onBlur);
    tWin.addEventListener('pointerdown', onPointerDown, true);
    tWin.addEventListener('pointermove', onPointerMove, true);
    tWin.addEventListener('pointerup', onPointerUp, true);
    tWin.addEventListener('pointercancel', onPointerUp, true);
    tDoc.addEventListener('click', onCaptureClick, true);
    tWin.addEventListener('keydown', onKeyDown);

    document.addEventListener('timeupdate', onMediaTick, true);
    document.addEventListener('play', onMediaTick, true);
    document.addEventListener('pause', onMediaTick, true);
    document.addEventListener('volumechange', onMediaTick, true);
    document.addEventListener('ratechange', onMediaTick, true);
    document.addEventListener('loadedmetadata', onMediaTick, true);
    if (tDoc !== document) {
      tDoc.addEventListener('timeupdate', onMediaTick, true);
      tDoc.addEventListener('play', onMediaTick, true);
      tDoc.addEventListener('pause', onMediaTick, true);
      tDoc.addEventListener('volumechange', onMediaTick, true);
      tDoc.addEventListener('ratechange', onMediaTick, true);
      tDoc.addEventListener('loadedmetadata', onMediaTick, true);
    }

    topEl.addEventListener('dblclick', (e) => {
      if (e.target.closest('button')) return;
      postMp('dblclick');
    });

    hitEl.addEventListener('click', () => {
      runAction('toggle_play', 0);
      showHud();
    });
    hitEl.addEventListener('dblclick', () => {
      postMp('dblclick');
    });

    pinBtn.addEventListener('click', (e) => { e.stopPropagation(); postMp('toggle_pin'); showHud(); });
    retBtn.addEventListener('click', (e) => { e.stopPropagation(); postMp('return'); });
    closeBtn.addEventListener('click', (e) => { e.stopPropagation(); postMp('close'); });
    b10Btn.addEventListener('click', (e) => { e.stopPropagation(); runAction('seek_rel', -10); showHud(); });
    playBtn.addEventListener('click', (e) => { e.stopPropagation(); runAction('toggle_play', 0); showHud(); });
    f10Btn.addEventListener('click', (e) => { e.stopPropagation(); runAction('seek_rel', 10); showHud(); });
    prevBtn.addEventListener('click', (e) => { e.stopPropagation(); runAction('prev', 0); showHud(); });
    nextBtn.addEventListener('click', (e) => { e.stopPropagation(); runAction('next', 0); showHud(); });
    muteBtn.addEventListener('click', (e) => { e.stopPropagation(); runAction('toggle_mute', 0); showHud(); });

    const rates = [1, 1.25, 1.5, 2, 0.75];
    rateBtn.addEventListener('click', (e) => {
      e.stopPropagation();
      const snap = readSnapshot();
      const cur = snap ? snap.playback_rate : 1;
      let idx = rates.findIndex((r) => Math.abs(r - cur) < 0.05);
      const next = rates[(idx + 1) % rates.length];
      runAction('set_rate', next);
      showHud();
    });

    const startScrub = (e) => { e.stopPropagation(); scrubbing = true; clearTimeout(hideTimer); };
    const endScrub = () => { scrubbing = false; showHud(); };
    seekEl.addEventListener('pointerdown', startScrub);
    seekEl.addEventListener('pointerup', endScrub);
    seekEl.addEventListener('input', () => {
      runAction('seek_abs', Number(seekEl.value));
      syncHudState();
    });
    seekEl.addEventListener('change', endScrub);

    volEl.addEventListener('pointerdown', startScrub);
    volEl.addEventListener('pointerup', endScrub);
    volEl.addEventListener('input', () => {
      runAction('set_volume', Number(volEl.value) / 100);
      syncHudState();
    });
    volEl.addEventListener('change', endScrub);

    syncHudState();

    hudCleanup = () => {
      clearTimeout(hideTimer);
      try { tDoc.removeEventListener('mousemove', onMove); } catch(_) {}
      try { tDoc.removeEventListener('mouseleave', onMouseLeave); } catch(_) {}
      try { tWin.removeEventListener('blur', onBlur); } catch(_) {}
      try { tWin.removeEventListener('pointerdown', onPointerDown, true); } catch(_) {}
      try { tWin.removeEventListener('pointermove', onPointerMove, true); } catch(_) {}
      try { tWin.removeEventListener('pointerup', onPointerUp, true); } catch(_) {}
      try { tWin.removeEventListener('pointercancel', onPointerUp, true); } catch(_) {}
      try { tDoc.removeEventListener('click', onCaptureClick, true); } catch(_) {}
      try { tWin.removeEventListener('keydown', onKeyDown); } catch(_) {}

      document.removeEventListener('timeupdate', onMediaTick, true);
      document.removeEventListener('play', onMediaTick, true);
      document.removeEventListener('pause', onMediaTick, true);
      document.removeEventListener('volumechange', onMediaTick, true);
      document.removeEventListener('ratechange', onMediaTick, true);
      document.removeEventListener('loadedmetadata', onMediaTick, true);
      if (tDoc !== document) {
        try {
          tDoc.removeEventListener('timeupdate', onMediaTick, true);
          tDoc.removeEventListener('play', onMediaTick, true);
          tDoc.removeEventListener('pause', onMediaTick, true);
          tDoc.removeEventListener('volumechange', onMediaTick, true);
          tDoc.removeEventListener('ratechange', onMediaTick, true);
          tDoc.removeEventListener('loadedmetadata', onMediaTick, true);
        } catch(_) {}
      }
    };
  }

  function buildHudCss() {
    return `
      #ferox-mp-hud {
        position: fixed !important;
        inset: 0 !important;
        z-index: 2147483647 !important;
        opacity: 0;
        transition: opacity 180ms cubic-bezier(0.22, 1, 0.36, 1) !important;
        user-select: none !important;
        font-family: "Segoe UI Variable", "Segoe UI", system-ui, sans-serif !important;
        color: #f8fafc !important;
        pointer-events: auto !important;
      }
      #ferox-mp-hud.visible {
        opacity: 1 !important;
      }
      #ferox-mp-hud:not(.visible) .fmp-top,
      #ferox-mp-hud:not(.visible) .fmp-center,
      #ferox-mp-hud:not(.visible) .fmp-bottom {
        pointer-events: none !important;
      }
      .fmp-hit {
        position: absolute;
        inset: 0;
        cursor: grab;
      }
      .fmp-top {
        position: absolute;
        top: 0;
        left: 0;
        right: 0;
        padding: 10px 12px 22px;
        background: linear-gradient(to bottom, rgba(8, 8, 12, 0.78), rgba(8, 8, 12, 0));
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 8px;
        cursor: grab;
      }
      .fmp-title {
        font-size: 12px;
        font-weight: 600;
        color: #f8fafc;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        min-width: 0;
        flex: 1;
        text-shadow: 0 1px 3px rgba(0, 0, 0, 0.8);
      }
      .fmp-top-btns {
        display: inline-flex;
        align-items: center;
        gap: 4px;
        flex-shrink: 0;
      }
      .fmp-center {
        position: absolute;
        top: 50%;
        left: 50%;
        transform: translate(-50%, -50%);
        display: inline-flex;
        align-items: center;
        gap: 14px;
        pointer-events: none;
      }
      .fmp-circle-btn {
        pointer-events: auto;
        width: 36px;
        height: 36px;
        border-radius: 999px;
        border: 1px solid rgba(255, 255, 255, 0.16);
        background: rgba(15, 16, 22, 0.68);
        color: #f8fafc;
        display: inline-flex;
        align-items: center;
        justify-content: center;
        cursor: pointer;
        transition: background-color 140ms ease, transform 90ms ease;
      }
      .fmp-circle-btn:hover {
        background: rgba(255, 255, 255, 0.22);
      }
      .fmp-circle-btn:active {
        transform: scale(0.92);
      }
      .fmp-play-lg {
        width: 46px;
        height: 46px;
        background: rgba(37, 99, 235, 0.9);
        border-color: rgba(255, 255, 255, 0.24);
      }
      .fmp-play-lg:hover {
        background: rgba(59, 130, 246, 0.98);
      }
      .fmp-bottom {
        position: absolute;
        bottom: 0;
        left: 0;
        right: 0;
        padding: 20px 12px 10px;
        background: linear-gradient(to top, rgba(8, 8, 12, 0.85), rgba(8, 8, 12, 0));
        display: flex;
        flex-direction: column;
        gap: 6px;
        cursor: grab;
      }
      .fmp-seek {
        width: 100%;
        height: 4px;
        accent-color: #3b82f6;
        cursor: pointer;
        margin: 0;
      }
      .fmp-bar {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 8px;
      }
      .fmp-bar-right {
        display: inline-flex;
        align-items: center;
        gap: 4px;
      }
      .fmp-time {
        font-size: 11px;
        font-weight: 500;
        font-variant-numeric: tabular-nums;
        color: rgba(248, 250, 252, 0.9);
      }
      .fmp-vol {
        width: 56px;
        height: 4px;
        accent-color: #3b82f6;
        cursor: pointer;
        margin: 0 2px;
      }
      .fmp-icon-btn, .fmp-rate-btn {
        height: 26px;
        min-width: 26px;
        padding: 0 6px;
        border-radius: 6px;
        border: none;
        background: rgba(255, 255, 255, 0.08);
        color: #f8fafc;
        font-size: 11px;
        font-weight: 600;
        font-variant-numeric: tabular-nums;
        display: inline-flex;
        align-items: center;
        justify-content: center;
        cursor: pointer;
        transition: background-color 140ms ease, color 140ms ease;
      }
      .fmp-icon-btn:hover, .fmp-rate-btn:hover {
        background: rgba(255, 255, 255, 0.22);
      }
      .fmp-icon-btn.pinned {
        color: #60a5fa;
        background: rgba(59, 130, 246, 0.24);
      }
      .fmp-icon-btn.fmp-close:hover {
        background: #dc2626;
        color: #ffffff;
      }
    `;
  }

  function enterMiniplayer(nonce, isPinned, langEn) {
    clearMiniplayerMarkup();
    mpNonce = Number(nonce) || 0;
    mpPinned = isPinned !== false;
    mpLangEn = Boolean(langEn);
    mpActive = true;

    const hudCss = buildHudCss();
    const video = pickBestVideo();

    if (video && nativeWindowOpen) {
      let win = null;
      try {
        win = nativeWindowOpen('about:blank', `__ferox_mp_${mpNonce}`, 'popup,width=480,height=270');
      } catch(_) {
        win = null;
      }
      if (win && win.document) {
        mpWin = win;
        mpVideoEl = video;
        const pDoc = win.document;
        try {
          pDoc.title = 'Ferox Miniplayer';
        } catch(_) {}

        const pStyle = pDoc.createElement('style');
        pStyle.textContent = `
          html, body {
            margin: 0 !important;
            padding: 0 !important;
            width: 100% !important;
            height: 100% !important;
            overflow: hidden !important;
            background: #000 !important;
          }
          #fmp-stage {
            position: fixed !important;
            inset: 0 !important;
            width: 100% !important;
            height: 100% !important;
            background: #000 !important;
            overflow: hidden !important;
          }
          #fmp-poster, #fmp-mirror-video {
            position: absolute !important;
            inset: 0 !important;
            width: 100% !important;
            height: 100% !important;
            object-fit: contain !important;
            background: #000 !important;
          }
          #fmp-poster {
            z-index: 1 !important;
            pointer-events: none !important;
          }
          #fmp-mirror-video {
            z-index: 2 !important;
          }
          #fmp-captions {
            position: absolute !important;
            left: 50% !important;
            bottom: 14px !important;
            transform: translateX(-50%) !important;
            z-index: 3 !important;
            max-width: 92% !important;
            padding: 4px 10px !important;
            border-radius: 6px !important;
            background: rgba(8, 8, 12, 0.78) !important;
            color: #ffffff !important;
            font-family: "Segoe UI Variable", "Segoe UI", system-ui, sans-serif !important;
            font-size: 13px !important;
            font-weight: 500 !important;
            line-height: 1.35 !important;
            text-align: center !important;
            white-space: pre-line !important;
            pointer-events: none !important;
            text-shadow: 0 1px 2px rgba(0,0,0,0.85) !important;
            transition: bottom 180ms ease !important;
            display: none !important;
          }
          html[data-ferox-mp-hud="1"] #fmp-captions {
            bottom: 66px !important;
          }
          #fmp-captions.has-text {
            display: block !important;
          }
          ${hudCss}
        `;
        (pDoc.head || pDoc.documentElement).appendChild(pStyle);

        const stage = pDoc.createElement('div');
        stage.id = 'fmp-stage';
        const poster = pDoc.createElement('canvas');
        poster.id = 'fmp-poster';
        const mirrorVid = pDoc.createElement('video');
        mirrorVid.id = 'fmp-mirror-video';
        mirrorVid.autoplay = true;
        mirrorVid.muted = true;
        mirrorVid.playsInline = true;
        const captionsEl = pDoc.createElement('div');
        captionsEl.id = 'fmp-captions';
        captionsEl.setAttribute('aria-live', 'off');
        stage.appendChild(poster);
        stage.appendChild(mirrorVid);
        stage.appendChild(captionsEl);
        if (pDoc.body) {
          pDoc.body.innerHTML = '';
          pDoc.body.appendChild(stage);
        } else {
          pDoc.documentElement.appendChild(stage);
        }

        const paintPoster = (srcVid) => {
          try {
            if (!srcVid || !srcVid.videoWidth || !srcVid.videoHeight) return;
            poster.width = srcVid.videoWidth;
            poster.height = srcVid.videoHeight;
            const ctx = poster.getContext('2d');
            if (ctx) {
              ctx.drawImage(srcVid, 0, 0, poster.width, poster.height);
              poster.style.display = 'block';
            }
          } catch(_) {}
        };

        const attachStream = (srcVid) => {
          if (mpStream) {
            try { mpStream.getTracks().forEach((t) => { try { t.stop(); } catch(_) {} }); } catch(_) {}
            mpStream = null;
          }
          try {
            const capFn = srcVid.captureStream || srcVid.mozCaptureStream;
            if (typeof capFn !== 'function') return false;
            const raw = capFn.call(srcVid);
            if (!raw) return false;
            const vTracks = raw.getVideoTracks ? raw.getVideoTracks() : [];
            if (!vTracks || vTracks.length === 0) return false;
            mpStream = new MediaStream(vTracks);
            mirrorVid.srcObject = mpStream;
            const hidePosterWhenLive = () => {
              if (!srcVid.paused || mirrorVid.readyState >= 2) {
                poster.style.display = 'none';
              }
            };
            mirrorVid.onplaying = hidePosterWhenLive;
            mirrorVid.onloadeddata = hidePosterWhenLive;
            const p = mirrorVid.play();
            if (p && typeof p.catch === 'function') p.catch(() => {});
            return true;
          } catch(_) {
            return false;
          }
        };

        const setupCaptionMirror = (srcVideo) => {
          const applyCaptionText = (rawText) => {
            const text = String(rawText || '').replace(/\r\n/g, '\n').trim();
            if (captionsEl.textContent !== text) {
              captionsEl.textContent = text;
            }
            captionsEl.classList.toggle('has-text', text.length > 0);
          };

          const ytPlayerEl = document.querySelector('#movie_player');
          const readYtCaptions = () => {
            if (!ytPlayerEl) return '';
            const lines = ytPlayerEl.querySelectorAll('.ytp-caption-window-container .caption-visual-line');
            if (!lines || lines.length === 0) return '';
            const out = [];
            for (let i = 0; i < lines.length; i++) {
              const segs = lines[i].querySelectorAll('.ytp-caption-segment');
              let lineText = '';
              if (segs && segs.length > 0) {
                for (let j = 0; j < segs.length; j++) {
                  lineText += segs[j].textContent || '';
                }
              } else {
                lineText = lines[i].textContent || '';
              }
              lineText = lineText.trim();
              if (lineText) out.push(lineText);
            }
            return out.join('\n');
          };

          const readTrackCaptions = () => {
            if (!srcVideo || !srcVideo.textTracks) return '';
            const tracks = srcVideo.textTracks;
            const out = [];
            for (let i = 0; i < tracks.length; i++) {
              const track = tracks[i];
              if (!track || track.mode !== 'showing') continue;
              const cues = track.activeCues;
              if (!cues) continue;
              for (let j = 0; j < cues.length; j++) {
                const txt = cues[j] && cues[j].text ? String(cues[j].text).trim() : '';
                if (txt) out.push(txt);
              }
            }
            return out.join('\n');
          };

          const syncCaptions = () => {
            const ytText = readYtCaptions();
            applyCaptionText(ytText || readTrackCaptions());
          };

          let ytObserver = null;
          if (ytPlayerEl && typeof MutationObserver === 'function') {
            ytObserver = new MutationObserver(syncCaptions);
            try {
              ytObserver.observe(ytPlayerEl, { childList: true, subtree: true, characterData: true });
            } catch(_) {}
          }

          const attachedTracks = [];
          const attachTrack = (track) => {
            if (!track || attachedTracks.indexOf(track) !== -1) return;
            try {
              track.addEventListener('cuechange', syncCaptions);
              attachedTracks.push(track);
            } catch(_) {}
          };
          if (srcVideo && srcVideo.textTracks) {
            for (let i = 0; i < srcVideo.textTracks.length; i++) {
              attachTrack(srcVideo.textTracks[i]);
            }
          }
          const onTrackListChange = () => {
            if (srcVideo && srcVideo.textTracks) {
              for (let i = 0; i < srcVideo.textTracks.length; i++) {
                attachTrack(srcVideo.textTracks[i]);
              }
            }
            syncCaptions();
          };
          if (srcVideo && srcVideo.textTracks && typeof srcVideo.textTracks.addEventListener === 'function') {
            try {
              srcVideo.textTracks.addEventListener('addtrack', onTrackListChange);
              srcVideo.textTracks.addEventListener('change', syncCaptions);
            } catch(_) {}
          }

          syncCaptions();

          return () => {
            if (ytObserver) {
              try { ytObserver.disconnect(); } catch(_) {}
            }
            for (let i = 0; i < attachedTracks.length; i++) {
              try { attachedTracks[i].removeEventListener('cuechange', syncCaptions); } catch(_) {}
            }
            if (srcVideo && srcVideo.textTracks && typeof srcVideo.textTracks.removeEventListener === 'function') {
              try {
                srcVideo.textTracks.removeEventListener('addtrack', onTrackListChange);
                srcVideo.textTracks.removeEventListener('change', syncCaptions);
              } catch(_) {}
            }
            applyCaptionText('');
          };
        };

        paintPoster(video);
        let captionCleanup = setupCaptionMirror(video);
        if (attachStream(video)) {
          mpMode = 'stream';
          mountPagePlaceholder(video, false);

          const onSrcChange = () => {
            if (mpMode !== 'stream') return;
            const latest = pickBestVideo();
            if (!latest) return;
            const tracksEnded = !mpStream || mpStream.getVideoTracks().every((t) => t.readyState === 'ended');
            if (latest !== mpVideoEl || tracksEnded) {
              const switched = latest !== mpVideoEl;
              mpVideoEl = latest;
              paintPoster(latest);
              if (attachStream(latest)) {
                mountPagePlaceholder(latest, false);
              }
              if (switched) {
                if (typeof captionCleanup === 'function') {
                  try { captionCleanup(); } catch(_) {}
                }
                captionCleanup = setupCaptionMirror(latest);
              }
            }
          };
          const onPageHide = () => {
            try { if (mpWin && !mpWin.closed) mpWin.close(); } catch(_) {}
          };
          document.addEventListener('loadedmetadata', onSrcChange, true);
          document.addEventListener('loadeddata', onSrcChange, true);
          document.addEventListener('playing', onSrcChange, true);
          window.addEventListener('pagehide', onPageHide);
          mpWatcherCleanup = () => {
            document.removeEventListener('loadedmetadata', onSrcChange, true);
            document.removeEventListener('loadeddata', onSrcChange, true);
            document.removeEventListener('playing', onSrcChange, true);
            window.removeEventListener('pagehide', onPageHide);
            if (typeof captionCleanup === 'function') {
              try { captionCleanup(); } catch(_) {}
              captionCleanup = null;
            }
          };
        } else {
          mpMode = 'adopt';
          poster.style.display = 'none';
          mirrorVid.style.display = 'none';
          const wasPlaying = !video.paused && !video.ended;
          mpAdoptMeta = {
            parent: video.parentNode,
            nextSibling: video.nextSibling,
            cssText: video.style.cssText,
            hadControls: video.hasAttribute('controls')
          };
          mountPagePlaceholder(video, true);
          if (video.hasAttribute('controls')) {
            video.removeAttribute('controls');
          }
          video.style.cssText = 'position:absolute!important;inset:0!important;width:100%!important;height:100%!important;max-width:none!important;max-height:none!important;margin:0!important;padding:0!important;object-fit:contain!important;background:#000!important;z-index:2!important;';
          stage.appendChild(video);
          if (wasPlaying) {
            try {
              const p = video.play();
              if (p && typeof p.catch === 'function') p.catch(() => {});
            } catch(_) {}
          }
          const onPageHide = () => {
            try { if (mpWin && !mpWin.closed) mpWin.close(); } catch(_) {}
          };
          window.addEventListener('pagehide', onPageHide);
          mpWatcherCleanup = () => {
            window.removeEventListener('pagehide', onPageHide);
            if (typeof captionCleanup === 'function') {
              try { captionCleanup(); } catch(_) {}
              captionCleanup = null;
            }
          };
        }

        buildHoverHud(win, pDoc);
        return readSnapshot();
      }
    }

    mpMode = 'fallback';
    postMp('fallback_reparent');
    const style = document.createElement('style');
    style.id = 'ferox-miniplayer-style';

    const ytPlayer = document.querySelector('#movie_player');
    if (ytPlayer) {
      style.textContent = `
        html, body {
          overflow: hidden !important;
          background: #000 !important;
        }
        ytd-masthead, #masthead-container, #secondary, #below, #guide,
        tp-yt-app-drawer, #panels, .ytp-chrome-top, .ytp-chrome-bottom,
        .ytp-gradient-top, .ytp-gradient-bottom, .ytp-watermark,
        .ytp-paid-content-overlay, .iv-branding, .ytp-miniplayer-ui {
          display: none !important;
        }
        #movie_player, #movie_player .html5-video-container {
          position: fixed !important;
          inset: 0 !important;
          width: 100vw !important;
          height: 100vh !important;
          max-width: none !important;
          max-height: none !important;
          z-index: 2147483640 !important;
          background: #000 !important;
          margin: 0 !important;
          padding: 0 !important;
        }
        #movie_player video.html5-main-video {
          width: 100vw !important;
          height: 100vh !important;
          left: 0 !important;
          top: 0 !important;
          object-fit: contain !important;
        }
        html[data-ferox-mp-hud="1"] .ytp-caption-window-container {
          bottom: 64px !important;
          transition: bottom 180ms ease !important;
        }
        ${hudCss}
      `;
    } else {
      if (video) {
        video.setAttribute('data-ferox-mp-video', '1');
        if (video.hasAttribute('controls')) {
          video.removeAttribute('controls');
          video.setAttribute('data-ferox-removed-controls', '1');
        }
        let cur = video.parentElement;
        while (cur && cur !== document.documentElement && cur !== document.body) {
          cur.setAttribute('data-ferox-mp-anc', '1');
          cur = cur.parentElement;
        }
      }
      style.textContent = `
        html, body {
          overflow: hidden !important;
          background: #000 !important;
        }
        [data-ferox-mp-anc="1"] {
          transform: none !important;
          filter: none !important;
          perspective: none !important;
          contain: none !important;
          clip-path: none !important;
          overflow: visible !important;
          z-index: auto !important;
        }
        [data-ferox-mp-video="1"] {
          position: fixed !important;
          inset: 0 !important;
          width: 100vw !important;
          height: 100vh !important;
          max-width: none !important;
          max-height: none !important;
          object-fit: contain !important;
          background: #000 !important;
          z-index: 2147483645 !important;
          margin: 0 !important;
          padding: 0 !important;
        }
        ${hudCss}
      `;
    }

    (document.head || document.documentElement).appendChild(style);
    buildHoverHud(window, document);
    try { window.dispatchEvent(new Event('resize')); } catch(_) {}
    return readSnapshot();
  }

  function setPinned(isPinned) {
    mpPinned = Boolean(isPinned);
    const pDoc = mpWin && !mpWin.closed ? mpWin.document : document;
    const pinBtn = pDoc.getElementById('fmp-pin');
    if (pinBtn) pinBtn.classList.toggle('pinned', mpPinned);
  }

  function exitMiniplayer() {
    mpNonce = 0;
    clearMiniplayerMarkup();
    try { window.dispatchEvent(new Event('resize')); } catch(_) {}
    setTimeout(() => {
      try { window.dispatchEvent(new Event('resize')); } catch(_) {}
    }, 80);
    return readSnapshot();
  }

  window.__feroxMedia = {
    snapshot: readSnapshot,
    action: runAction,
    enterMiniplayer: enterMiniplayer,
    exitMiniplayer: exitMiniplayer,
    setPinned: setPinned
  };
})();"#;

pub const MEDIA_SNAPSHOT_SCRIPT: &str =
    "(() => window.__feroxMedia ? window.__feroxMedia.snapshot() : null)()";

pub const MEDIA_EXIT_MINIPLAYER_SCRIPT: &str =
    "(() => window.__feroxMedia ? window.__feroxMedia.exitMiniplayer() : null)()";

pub fn build_enter_miniplayer_script(nonce: u64, is_pinned: bool, lang_en: bool) -> String {
    format!(
        "(() => window.__feroxMedia ? window.__feroxMedia.enterMiniplayer({}, {}, {}) : null)()",
        nonce, is_pinned, lang_en
    )
}

pub fn build_set_pinned_script(is_pinned: bool) -> String {
    format!(
        "(() => {{ if (window.__feroxMedia) window.__feroxMedia.setPinned({}); }})()",
        is_pinned
    )
}

pub fn build_media_action_script(action: &str, value: f64) -> String {
    let action_json = serde_json::to_string(action).unwrap_or_else(|_| "\"\"".to_string());
    let val = if value.is_finite() { value } else { 0.0 };
    format!(
        "(() => window.__feroxMedia ? window.__feroxMedia.action({}, {}) : null)()",
        action_json, val
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_media_action_script_escapes_action_and_nan() {
        let safe = build_media_action_script("set_rate", 1.5);
        assert!(safe.contains("\"set_rate\""));
        assert!(safe.contains("1.5"));

        let escaped = build_media_action_script("bad\");alert(1)//", f64::NAN);
        assert!(escaped.contains("\"bad\\\");alert(1)//\""));
        assert!(escaped.contains(", 0)"));
    }

    #[test]
    fn test_build_enter_and_pinned_scripts() {
        let enter = build_enter_miniplayer_script(42, true, false);
        assert!(enter.contains("enterMiniplayer(42, true, false)"));
        let pin = build_set_pinned_script(false);
        assert!(pin.contains("setPinned(false)"));
        assert!(MEDIA_BRIDGE_SCRIPT.contains("ferox-page-mp-placeholder"));
        assert!(MEDIA_BRIDGE_SCRIPT.contains("captureStream"));
        assert!(MEDIA_BRIDGE_SCRIPT.contains("fallback_reparent"));
        assert!(MEDIA_BRIDGE_SCRIPT.contains("suppressClickUntil"));
        assert!(MEDIA_BRIDGE_SCRIPT.contains("ferox_glance_url"));
        assert!(MEDIA_BRIDGE_SCRIPT.contains("fmp-captions"));
        assert!(MEDIA_BRIDGE_SCRIPT.contains("ytp-caption-window-container"));
    }

    #[test]
    fn test_deserialize_raw_media_snapshot_defaults() {
        let s: RawMediaSnapshot =
            serde_json::from_str(r#"{"title":"Lo-fi","is_playing":true,"duration":120.5}"#)
                .unwrap();
        assert_eq!(s.title, "Lo-fi");
        assert!(s.is_playing);
        assert_eq!(s.duration, 120.5);
        assert_eq!(s.volume, 1.0);
        assert_eq!(s.playback_rate, 1.0);
        assert!(!s.in_miniplayer);
    }
}
