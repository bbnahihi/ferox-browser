const send = (type, payload) => {
  window.chrome.webview.postMessage(
    payload === undefined ? { type } : { type, payload }
  );
};

const ICONS = window.FEROX_ICONS;
const t = (key, vars) => window.FEROX_T(state?.settings?.language || "vi", key, vars);

let state = null;
let omniboxFocused = false;
let matchCase = false;
let lastLang = null;
let lastBmSignature = "";
let lastExtSignature = "";
let prevActiveTabId = null;
let prevWasLoading = false;
let prevBookmarked = false;
let prevBlockedCount = 0;
let prevMaximized = null;
let prevReloadLoading = null;
let prevLockKey = null;
let prevStarState = null;
let prevShieldPaused = null;
let loadFinishTimer = null;
let omniboxInputTimer = null;
let findInputTimer = null;

const el = (id) => document.getElementById(id);

const dom = {
  btnToggleSidebar: el("btnToggleSidebar"),
  btnPinTopBar: el("btnPinTopBar"),
  btnBack: el("btnBack"),
  btnForward: el("btnForward"),
  btnReload: el("btnReload"),
  btnHome: el("btnHome"),
  omniboxLock: el("omniboxLock"),
  omniboxInput: el("omniboxInput"),
  zoomPill: el("zoomPill"),
  btnReader: el("btnReader"),
  btnBookmark: el("btnBookmark"),
  btnSplitView: el("btnSplitView"),
  btnScreenshot: el("btnScreenshot"),
  btnSidePanel: el("btnSidePanel"),
  btnShield: el("btnShield"),
  shieldIcon: el("shieldIcon"),
  shieldCount: el("shieldCount"),
  extStrip: el("extStrip"),
  btnExtensionsDrawer: el("btnExtensionsDrawer"),
  btnMedia: el("btnMedia"),
  mediaIcon: el("mediaIcon"),
  btnDownloads: el("btnDownloads"),
  downloadsIcon: el("downloadsIcon"),
  dlBadge: el("dlBadge"),
  btnMenu: el("btnMenu"),
  btnWinMin: el("btnWinMin"),
  btnWinMax: el("btnWinMax"),
  btnWinClose: el("btnWinClose"),
  loadProgress: el("loadProgress"),
  bookmarksBar: el("bookmarksBar"),
  findBar: el("findBar"),
  findInput: el("findInput"),
  findStatus: el("findStatus"),
  btnFindPrev: el("btnFindPrev"),
  btnFindNext: el("btnFindNext"),
  btnFindCase: el("btnFindCase"),
  btnFindClose: el("btnFindClose"),
  toast: el("toast"),
};

function triggerOneShotClass(node, cls) {
  if (!node) return;
  node.classList.remove(cls);
  void node.offsetWidth;
  node.classList.add(cls);
  node.addEventListener("animationend", () => node.classList.remove(cls), { once: true });
}

function initStaticIcons() {
  dom.btnToggleSidebar.innerHTML = ICONS.sidebar;
  dom.btnPinTopBar.innerHTML = ICONS.pin;
  dom.btnBack.innerHTML = ICONS.back;
  dom.btnForward.innerHTML = ICONS.forward;
  dom.btnReload.innerHTML = ICONS.reload;
  dom.btnHome.innerHTML = ICONS.home;
  dom.btnExtensionsDrawer.innerHTML = ICONS.puzzle;
  dom.mediaIcon.innerHTML = ICONS.media;
  dom.btnReader.innerHTML = ICONS.bookOpen;
  dom.btnSplitView.innerHTML = ICONS.split;
  dom.btnScreenshot.innerHTML = ICONS.camera;
  dom.btnSidePanel.innerHTML = ICONS.panelRight;
  dom.downloadsIcon.innerHTML = ICONS.download;
  dom.btnMenu.innerHTML = ICONS.menu;
  dom.btnFindPrev.innerHTML = ICONS.up;
  dom.btnFindNext.innerHTML = ICONS.down;
  dom.btnFindClose.innerHTML = ICONS.close;
  dom.btnWinMin.innerHTML = ICONS.winMin;
  dom.btnWinMax.innerHTML = ICONS.winMax;
  dom.btnWinClose.innerHTML = ICONS.close;
}

function applyLocalizedLabels(lang) {
  if (lang === lastLang) return;
  lastLang = lang;
  document.documentElement.lang = lang;
  dom.bookmarksBar.setAttribute("aria-label", t("bookmarksBarLabel"));
  dom.btnToggleSidebar.title = t("toggleSidebar");
  dom.btnToggleSidebar.setAttribute("aria-label", t("toggleSidebar"));
  dom.btnBack.title = t("back");
  dom.btnBack.setAttribute("aria-label", t("back"));
  dom.btnForward.title = t("forward");
  dom.btnForward.setAttribute("aria-label", t("forward"));
  dom.btnHome.title = t("home");
  dom.btnHome.setAttribute("aria-label", t("home"));
  dom.omniboxInput.placeholder = t("omniboxPlaceholder");
  dom.omniboxInput.setAttribute("aria-label", t("omniboxLabel"));
  dom.zoomPill.title = t("zoomResetLabel");
  dom.zoomPill.setAttribute("aria-label", t("zoomResetLabel"));
  dom.btnExtensionsDrawer.title = t("extensionsBtn");
  dom.btnExtensionsDrawer.setAttribute("aria-label", t("extensionsBtn"));
  dom.btnMedia.title = t("mediaBtn");
  dom.btnMedia.setAttribute("aria-label", t("mediaBtn"));
  dom.btnSplitView.title = t("splitView");
  dom.btnSplitView.setAttribute("aria-label", t("splitView"));
  dom.btnReader.title = t("readerMode");
  dom.btnReader.setAttribute("aria-label", t("readerMode"));
  dom.btnScreenshot.title = t("screenshot");
  dom.btnScreenshot.setAttribute("aria-label", t("screenshot"));
  dom.btnSidePanel.title = t("sidePanel");
  dom.btnSidePanel.setAttribute("aria-label", t("sidePanel"));
  dom.omniboxLock.title = t("siteInfo");
  dom.omniboxLock.setAttribute("aria-label", t("siteInfo"));
  dom.btnMenu.title = t("menuBtn");
  dom.btnMenu.setAttribute("aria-label", t("menuBtn"));
  dom.findInput.placeholder = t("findPlaceholder");
  dom.findInput.setAttribute("aria-label", t("findLabel"));
  dom.btnFindPrev.title = t("findPrev");
  dom.btnFindPrev.setAttribute("aria-label", t("findPrev"));
  dom.btnFindNext.title = t("findNext");
  dom.btnFindNext.setAttribute("aria-label", t("findNext"));
  dom.btnFindCase.title = t("findCase");
  dom.btnFindCase.setAttribute("aria-label", t("findCase"));
  dom.btnFindClose.title = t("findClose");
  dom.btnFindClose.setAttribute("aria-label", t("findClose"));
  dom.btnWinMin.title = t("winMinimize");
  dom.btnWinMin.setAttribute("aria-label", t("winMinimize"));
  dom.btnWinClose.title = t("winClose");
  dom.btnWinClose.setAttribute("aria-label", t("winClose"));
}

function render(s) {
  state = s;
  window.__feroxFaviconCache = s.faviconCache || s.favicon_cache || {};
  const lang = s.settings.language === "en" ? "en" : "vi";
  const langChanged = lang !== lastLang;
  document.body.classList.toggle("theme-light", s.settings.theme === "light");
  document.body.classList.toggle("floating", Boolean(s.chrome_floating));
  applyLocalizedLabels(lang);
  renderToolbar(s, langChanged);
  renderBookmarksBar(s);
  renderExtensions(s);
  dom.findBar.classList.toggle("visible", s.find_bar_open);
}

function renderToolbar(s, langChanged) {
  const sidebarOpen = !s.settings.sidebar_collapsed;
  dom.btnToggleSidebar.classList.toggle("pressed", sidebarOpen);
  dom.btnToggleSidebar.setAttribute("aria-pressed", sidebarOpen ? "true" : "false");

  const topPinned = !s.settings.auto_hide_top_bar;
  dom.btnPinTopBar.classList.toggle("pressed", topPinned);
  dom.btnPinTopBar.setAttribute("aria-pressed", topPinned ? "true" : "false");
  const pinLabel = topPinned ? t("unpinTopBar") : t("pinTopBar");
  dom.btnPinTopBar.title = pinLabel;
  dom.btnPinTopBar.setAttribute("aria-label", pinLabel);

  const splitActive = Boolean(s.is_split_active);
  dom.btnSplitView.classList.toggle("pressed", splitActive);
  dom.btnSplitView.setAttribute("aria-pressed", splitActive ? "true" : "false");

  const sidePanelOpen = Boolean(s.sidePanelOpen ?? s.side_panel_open);
  dom.btnSidePanel.classList.toggle("active", sidePanelOpen);
  dom.btnSidePanel.setAttribute("aria-pressed", sidePanelOpen ? "true" : "false");

  const readerActive = Boolean(s.readerModeActive ?? s.reader_mode_active);
  dom.btnReader.classList.toggle("active", readerActive);
  dom.btnReader.setAttribute("aria-pressed", readerActive ? "true" : "false");

  const isMax = Boolean(s.is_maximized);
  if (prevMaximized !== isMax || langChanged) {
    if (prevMaximized !== isMax) {
      dom.btnWinMax.innerHTML = isMax ? ICONS.winRestore : ICONS.winMax;
    }
    const maxLabel = isMax ? t("winRestore") : t("winMaximize");
    dom.btnWinMax.title = maxLabel;
    dom.btnWinMax.setAttribute("aria-label", maxLabel);
    prevMaximized = isMax;
  }

  const active = s.tabs.find((tItem) => tItem.id === s.active_tab_id);
  if (!active) return;

  const sameTab = active.id === prevActiveTabId;
  const bar = dom.loadProgress;
  if (bar) {
    if (active.is_loading) {
      clearTimeout(loadFinishTimer);
      if (!prevWasLoading || !sameTab) {
        bar.classList.remove("finishing", "loading");
        void bar.offsetWidth;
        bar.classList.add("loading");
      }
    } else if (prevWasLoading && sameTab) {
      bar.classList.remove("loading");
      bar.classList.add("finishing");
      clearTimeout(loadFinishTimer);
      loadFinishTimer = setTimeout(() => bar.classList.remove("finishing"), 260);
    } else {
      clearTimeout(loadFinishTimer);
      bar.classList.remove("loading", "finishing");
    }
  }

  dom.btnBack.disabled = !active.can_go_back;
  dom.btnForward.disabled = !active.can_go_forward;

  const isLoading = Boolean(active.is_loading);
  if (prevReloadLoading !== isLoading || langChanged) {
    if (prevReloadLoading !== isLoading) {
      dom.btnReload.innerHTML = isLoading ? ICONS.close : ICONS.reload;
    }
    const reloadLabel = isLoading ? t("stopLoad") : t("reload");
    dom.btnReload.title = reloadLabel;
    dom.btnReload.setAttribute("aria-label", reloadLabel);
    prevReloadLoading = isLoading;
  }

  const lockKey = active.is_private
    ? "private"
    : active.url.startsWith("https://")
      ? "https"
      : active.url.startsWith("ferox://")
        ? "internal"
        : "info";
  if (prevLockKey !== lockKey) {
    const lock = dom.omniboxLock;
    lock.className = "omnibox-lock";
    if (lockKey === "private") {
      lock.innerHTML = ICONS.incognito;
      lock.classList.add("private");
    } else if (lockKey === "https") {
      lock.innerHTML = ICONS.lock;
      lock.classList.add("https");
    } else if (lockKey === "internal") {
      lock.innerHTML = ICONS.bolt;
    } else {
      lock.innerHTML = ICONS.info;
    }
    prevLockKey = lockKey;
  }

  if (!omniboxFocused) {
    const targetVal = active.display_url === "ferox://newtab" ? "" : active.display_url;
    if (dom.omniboxInput.value !== targetVal) {
      dom.omniboxInput.value = targetVal;
    }
  }

  const zoomPct = Math.round(active.zoom_factor * 100);
  const zp = dom.zoomPill;
  zp.textContent = `${zoomPct}%`;
  zp.classList.toggle("visible", zoomPct !== 100);

  const isBookmarked = Boolean(s.current_is_bookmarked);
  const star = dom.btnBookmark;
  if (prevStarState !== isBookmarked || langChanged) {
    if (prevStarState !== isBookmarked) {
      star.innerHTML = isBookmarked ? ICONS.starFilled : ICONS.star;
      star.classList.toggle("bookmarked", isBookmarked);
    }
    const bmLabel = isBookmarked ? t("bookmarkRemove") : t("bookmarkAdd");
    star.title = bmLabel;
    star.setAttribute("aria-label", bmLabel);
    prevStarState = isBookmarked;
  }
  if (sameTab && !prevBookmarked && isBookmarked) {
    triggerOneShotClass(star, "just-bookmarked");
  }

  const shield = dom.btnShield;
  const isPaused = !s.adblock_enabled || s.current_site_whitelisted;
  if (prevShieldPaused !== isPaused) {
    shield.classList.toggle("paused", isPaused);
    dom.shieldIcon.innerHTML = isPaused ? ICONS.shieldOff : ICONS.shield;
    prevShieldPaused = isPaused;
  }
  const blocked = active.blocked_count || 0;
  const shieldCountEl = dom.shieldCount;
  if (shieldCountEl.textContent !== String(blocked)) {
    shieldCountEl.textContent = blocked;
  }
  if (sameTab && blocked > prevBlockedCount) {
    triggerOneShotClass(shieldCountEl, "bump");
  }
  const shieldDesc = isPaused ? t("adblockShieldPaused") : t("adblockShieldActive", { n: blocked });
  if (shield.title !== shieldDesc) {
    shield.title = shieldDesc;
    shield.setAttribute("aria-label", shieldDesc);
  }

  prevActiveTabId = active.id;
  prevWasLoading = isLoading;
  prevBookmarked = isBookmarked;
  prevBlockedCount = blocked;

  const sessions = s.media_sessions || [];
  const mediaPlaying = sessions.some((m) => m.is_playing) || Boolean(s.miniplayer_tab_id);
  const mediaAny = sessions.length > 0 || Boolean(s.miniplayer_tab_id);
  dom.btnMedia.classList.toggle("playing", mediaPlaying);
  dom.btnMedia.classList.toggle("has-media", mediaAny);
  dom.btnMedia.classList.toggle("pressed", Boolean(s.miniplayer_tab_id));
  const mediaLabel = mediaPlaying ? t("mediaBtnActive") : t("mediaBtn");
  if (dom.btnMedia.title !== mediaLabel) {
    dom.btnMedia.title = mediaLabel;
    dom.btnMedia.setAttribute("aria-label", mediaLabel);
  }

  const activeDlCount = s.downloads.filter((d) => d.state === "in_progress").length;
  const badge = dom.dlBadge;
  badge.textContent = activeDlCount > 0 ? String(activeDlCount) : "";
  badge.classList.toggle("active", activeDlCount > 0);
  const dlLabel = activeDlCount > 0
    ? t("downloadsActive", { n: activeDlCount })
    : t("downloadsBtn");
  dom.btnDownloads.title = dlLabel;
  dom.btnDownloads.setAttribute("aria-label", dlLabel);
}

function renderBookmarksBar(s) {
  const bar = dom.bookmarksBar;
  bar.classList.toggle("visible", s.settings.show_bookmarks_bar);
  if (!s.settings.show_bookmarks_bar) return;

  const sig = s.bookmarks.slice(0, 20).map((b) => `${b.id}|${b.title}|${b.url}`).join(";;");
  if (sig === lastBmSignature) return;
  lastBmSignature = sig;

  bar.innerHTML = "";
  const frag = document.createDocumentFragment();
  s.bookmarks.slice(0, 20).forEach((b) => {
    const pill = document.createElement("button");
    pill.type = "button";
    pill.className = "bm-pill";

    const logoUrl = window.FEROX_FAVICON(b.url, 32);
    if (logoUrl) {
      const img = document.createElement("img");
      img.src = logoUrl;
      img.alt = "";
      img.width = 14;
      img.height = 14;
      img.onerror = () => {
        img.replaceWith(createIconSpan(ICONS.globe));
      };
      pill.appendChild(img);
    } else {
      pill.appendChild(createIconSpan(b.url.startsWith("ferox://") ? ICONS.bolt : ICONS.starFilled));
    }

    const label = document.createElement("span");
    label.textContent = b.title || b.url;
    pill.appendChild(label);
    pill.title = b.url;
    pill.addEventListener("click", () => send("Navigate", { input: b.url }));
    frag.appendChild(pill);
  });
  bar.appendChild(frag);
}

function createIconSpan(svgMarkup) {
  const span = document.createElement("span");
  span.setAttribute("aria-hidden", "true");
  span.style.display = "inline-flex";
  span.innerHTML = svgMarkup;
  return span;
}

function renderExtensions(s) {
  const pinnedExts = s.extensions.filter((e) => e.enabled && e.pinned);
  const sig = pinnedExts.map((e) => `${e.id}|${e.name}|${e.icon_data_url ? 1 : 0}`).join(";;");
  if (sig === lastExtSignature) return;
  lastExtSignature = sig;

  const strip = dom.extStrip;
  strip.innerHTML = "";
  const frag = document.createDocumentFragment();
  pinnedExts.forEach((ext) => {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "ext-btn";
    btn.title = ext.name;
    btn.setAttribute("aria-label", ext.name);
    if (ext.icon_data_url) {
      const img = document.createElement("img");
      img.src = ext.icon_data_url;
      img.alt = "";
      img.width = 16;
      img.height = 16;
      btn.appendChild(img);
    } else {
      const fb = document.createElement("span");
      fb.className = "ext-fallback";
      fb.textContent = (ext.name || "E")[0].toUpperCase();
      btn.appendChild(fb);
    }
    btn.addEventListener("click", () => {
      const r = btn.getBoundingClientRect();
      send("OpenExtensionPopup", { id: ext.id, anchor_x: r.left, anchor_y: r.bottom + 4 });
    });
    frag.appendChild(btn);
  });
  strip.appendChild(frag);
}

function openAnchoredPopup(btnEl, kind, width, height) {
  const r = btnEl.getBoundingClientRect();
  send("OpenPopup", { kind, anchor_x: Math.max(8, r.right - width), anchor_y: r.bottom + 4, width, height });
}

initStaticIcons();

dom.btnToggleSidebar.addEventListener("click", () => send("ToggleSidebar"));
dom.btnPinTopBar.addEventListener("click", () => send("ToggleAutoHideTopBar"));
dom.btnBack.addEventListener("click", () => send("Back"));
dom.btnForward.addEventListener("click", () => send("Forward"));
dom.btnReload.addEventListener("click", () => {
  const active = state?.tabs.find((tItem) => tItem.id === state.active_tab_id);
  if (!active?.is_loading) {
    triggerOneShotClass(dom.btnReload, "reloading");
  }
  send(active?.is_loading ? "Stop" : "Reload");
});
dom.btnHome.addEventListener("click", () => send("Home"));
dom.zoomPill.addEventListener("click", () => send("ZoomReset"));
dom.btnReader.addEventListener("click", () => send("ToggleReaderMode"));
dom.btnBookmark.addEventListener("click", () => send("ToggleBookmark"));
dom.omniboxLock.addEventListener("click", (e) => {
  const r = e.currentTarget.getBoundingClientRect();
  send("OpenPopup", { kind: "siteinfo", anchor_x: Math.max(8, r.left), anchor_y: r.bottom + 6, width: 320, height: 375 });
});
dom.btnSplitView.addEventListener("click", (e) => {
  if (state?.is_split_active) {
    openAnchoredPopup(e.currentTarget, "split", 240, 155);
  } else {
    send("ToggleSplitView");
  }
});
dom.btnScreenshot.addEventListener("click", (e) => openAnchoredPopup(e.currentTarget, "screenshot", 256, 156));
dom.btnSidePanel.addEventListener("click", () => send("ToggleSidePanel"));

dom.btnShield.addEventListener("click", (e) => openAnchoredPopup(e.currentTarget, "adblock", 350, 410));
dom.btnExtensionsDrawer.addEventListener("click", (e) => openAnchoredPopup(e.currentTarget, "extensions", 350, 390));
dom.btnMedia.addEventListener("click", (e) => openAnchoredPopup(e.currentTarget, "media", 380, 320));
dom.btnDownloads.addEventListener("click", (e) => openAnchoredPopup(e.currentTarget, "downloads", 360, 380));
dom.btnMenu.addEventListener("click", (e) => openAnchoredPopup(e.currentTarget, "menu", 295, 620));
dom.btnWinMin.addEventListener("click", () => send("WindowMinimize"));
dom.btnWinMax.addEventListener("click", () => send("WindowToggleMaximize"));
dom.btnWinClose.addEventListener("click", () => send("WindowClose"));

document.querySelector(".win-controls").addEventListener("mousedown", (e) => {
  e.stopPropagation();
});

document.querySelector(".nav-bar").addEventListener("mousedown", (e) => {
  if (e.button !== 0) return;
  if (e.target.closest("button, input, a, .omnibox-wrap, .win-controls")) return;
  if (e.detail === 2) {
    send("WindowToggleMaximize");
  } else {
    send("WindowStartDrag");
  }
});

const omni = dom.omniboxInput;
omni.addEventListener("focus", () => {
  omniboxFocused = true;
  send("ChromeFocusChanged", { focused: true });
  omni.setAttribute("aria-expanded", "true");
  omni.select();
  const r = omni.closest(".omnibox-wrap").getBoundingClientRect();
  send("OpenPopup", { kind: "omnibox", anchor_x: r.left, anchor_y: r.bottom + 4, width: Math.max(420, r.width), height: 280 });
  send("OmniboxInput", { query: omni.value });
});
omni.addEventListener("blur", () => {
  clearTimeout(omniboxInputTimer);
  omniboxFocused = false;
  send("ChromeFocusChanged", { focused: false });
  omni.setAttribute("aria-expanded", "false");
  setTimeout(() => {
    if (!omniboxFocused) send("ClosePopup");
  }, 180);
});
omni.addEventListener("input", () => {
  clearTimeout(omniboxInputTimer);
  omniboxInputTimer = setTimeout(() => {
    send("OmniboxInput", { query: omni.value });
  }, 45);
});
omni.addEventListener("keydown", (e) => {
  if (e.key === "ArrowDown") {
    e.preventDefault();
    send("OmniboxMove", { delta: 1 });
  } else if (e.key === "ArrowUp") {
    e.preventDefault();
    send("OmniboxMove", { delta: -1 });
  } else if (e.key === "Enter") {
    e.preventDefault();
    clearTimeout(omniboxInputTimer);
    send("OmniboxSubmit", { input: omni.value });
    omni.blur();
  } else if (e.key === "Escape") {
    clearTimeout(omniboxInputTimer);
    send("ClosePopup");
    omni.blur();
  }
});

// Find bar
const findInput = dom.findInput;
const findStatus = dom.findStatus;
findInput.addEventListener("focus", () => send("ChromeFocusChanged", { focused: true }));
findInput.addEventListener("blur", () => send("ChromeFocusChanged", { focused: false }));
findInput.addEventListener("input", () => {
  if (!findInput.value.trim()) {
    findStatus.textContent = "";
    findStatus.classList.remove("miss");
  }
  clearTimeout(findInputTimer);
  findInputTimer = setTimeout(() => {
    send("FindInPage", { query: findInput.value, forward: true, match_case: matchCase });
  }, 60);
});
findInput.addEventListener("keydown", (e) => {
  if (e.key === "Enter") {
    clearTimeout(findInputTimer);
    send("FindInPage", { query: findInput.value, forward: !e.shiftKey, match_case: matchCase });
  } else if (e.key === "Escape") {
    clearTimeout(findInputTimer);
    send("CloseFindBar");
  }
});
dom.btnFindNext.addEventListener("click", () => {
  clearTimeout(findInputTimer);
  send("FindInPage", { query: findInput.value, forward: true, match_case: matchCase });
});
dom.btnFindPrev.addEventListener("click", () => {
  clearTimeout(findInputTimer);
  send("FindInPage", { query: findInput.value, forward: false, match_case: matchCase });
});
dom.btnFindCase.addEventListener("click", () => {
  clearTimeout(findInputTimer);
  matchCase = !matchCase;
  dom.btnFindCase.classList.toggle("active", matchCase);
  dom.btnFindCase.setAttribute("aria-pressed", matchCase ? "true" : "false");
  send("FindInPage", { query: findInput.value, forward: true, match_case: matchCase });
});
dom.btnFindClose.addEventListener("click", () => {
  clearTimeout(findInputTimer);
  findStatus.textContent = "";
  findStatus.classList.remove("miss");
  send("CloseFindBar");
});
dom.findBar.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    e.preventDefault();
    clearTimeout(findInputTimer);
    send("CloseFindBar");
  }
});

window.chrome.webview.addEventListener("message", (ev) => {
  const msg = ev.data;
  if (!msg || !msg.type) return;
  if (msg.type === "StateUpdate") render(msg.payload);
  if (msg.type === "FocusOmnibox") {
    omni.focus();
    omni.select();
  }
  if (msg.type === "OpenFindBar") {
    setTimeout(() => { findInput.focus(); findInput.select(); }, 30);
  }
  if (msg.type === "FindResult") {
    const q = msg.payload.query?.trim();
    if (!q) {
      findStatus.textContent = "";
      findStatus.classList.remove("miss");
    } else if (msg.payload.found) {
      findStatus.textContent = t("findFound");
      findStatus.classList.remove("miss");
    } else {
      findStatus.textContent = t("findNotFound");
      findStatus.classList.add("miss");
    }
  }
  if (msg.type === "Toast") {
    const toastEl = dom.toast;
    toastEl.textContent = msg.payload.message;
    toastEl.className = `toast show ${msg.payload.level || "info"}`;
    clearTimeout(window.__toastTimer);
    window.__toastTimer = setTimeout(() => toastEl.classList.remove("show"), 3200);
  }
});

send("ChromeReady");
