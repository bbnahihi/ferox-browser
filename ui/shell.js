const send = window.FEROX_SEND;
const esc = window.FEROX_ESC;

const ICONS = window.FEROX_ICONS;
const t = (key, vars) => window.FEROX_T(state?.settings?.language || "en", key, vars);

let state = null;
let omniboxFocused = false;
let omniboxPopupOpen = false;
let omniboxIsComposing = false;
let omniboxLastWasDelete = false;
let omniboxTypedQuery = "";
let omniboxContextMenuPending = false;
let omniboxCtxTimer = null;
let savedOmniSelection = null;
let matchCase = false;
let lastLang = null;
let lastBmSignature = "";
let lastExtSignature = "";
let lastSidebarSig = "";
let cachedBookmarks = [];
let cachedExtensions = [];
let cachedDownloads = [];
let prevActiveTabId = null;
let prevWasLoading = false;
let prevBookmarked = false;
let prevBlockedCount = 0;
let prevMaximized = null;
let prevReloadLoading = null;
let prevLockKey = null;
let prevStarState = null;
let prevShieldPaused = null;
let prevLocked = false;
let loadFinishTimer = null;
let omniboxInputTimer = null;
let omniboxBlurTimer = null;
let findInputTimer = null;
let prevUpdateKey = "";
let prevWebstoreKey = "";
let lastBmBarWidth = 0;
let overflowBarItems = [];

function cancelOmniboxBlurClose() {
  clearTimeout(omniboxBlurTimer);
  omniboxBlurTimer = null;
}

const el = (id) => document.getElementById(id);

const dom = {
  shellChrome: el("shellChrome"),
  shellSidebar: el("shellSidebar"),
  btnToggleSidebar: el("btnToggleSidebar"),
  btnPinTopBar: el("btnPinTopBar"),
  btnBack: el("btnBack"),
  btnForward: el("btnForward"),
  btnReload: el("btnReload"),
  btnHome: el("btnHome"),
  omniboxLock: el("omniboxLock"),
  omniboxInput: el("omniboxInput"),
  zoomPill: el("zoomPill"),
  btnInstallWebstore: el("btnInstallWebstore"),
  btnPasswords: el("btnPasswords"),
  btnReader: el("btnReader"),
  btnBookmark: el("btnBookmark"),
  btnSplitView: el("btnSplitView"),
  btnScreenshot: el("btnScreenshot"),
  btnSidePanel: el("btnSidePanel"),
  btnMemory: el("btnMemory"),
  memoryIcon: el("memoryIcon"),
  memoryText: el("memoryText"),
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
  btnUpdateApp: el("btnUpdateApp"),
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
  essentialsGrid: el("essentialsGrid"),
  btnWorkspace: el("btnWorkspace"),
  wsIcon: el("wsIcon"),
  wsName: el("wsName"),
  wsTabCount: el("wsTabCount"),
  wsChevron: el("wsChevron"),
  zenMediaBar: el("zenMediaBar"),
  wsStrip: el("wsStrip"),
  vtabsList: el("vtabsList"),
  btnNewTab: el("btnNewTab"),
  newTabIcon: el("newTabIcon"),
  newTabLabel: el("newTabLabel"),
  sbPrivate: el("sbPrivate"),
  sbHistory: el("sbHistory"),
  sbBookmarks: el("sbBookmarks"),
  sbDownloads: el("sbDownloads"),
  sbAdblock: el("sbAdblock"),
  sbSettings: el("sbSettings"),
  lockOverlay: el("lockOverlay"),
  lockForm: el("lockForm"),
  lockIcon: el("lockIcon"),
  lockTitle: el("lockTitle"),
  lockSub: el("lockSub"),
  lockPinInput: el("lockPinInput"),
  lockError: el("lockError"),
  btnUnlock: el("btnUnlock"),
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
  if (dom.btnPasswords) dom.btnPasswords.innerHTML = ICONS.key;
  dom.btnReader.innerHTML = ICONS.bookOpen;
  dom.btnSplitView.innerHTML = ICONS.split;
  dom.btnScreenshot.innerHTML = ICONS.camera;
  dom.btnSidePanel.innerHTML = ICONS.panelRight;
  if (dom.memoryIcon) dom.memoryIcon.innerHTML = ICONS.memory;
  dom.downloadsIcon.innerHTML = ICONS.download;
  dom.btnMenu.innerHTML = ICONS.menu;
  dom.btnFindPrev.innerHTML = ICONS.up;
  dom.btnFindNext.innerHTML = ICONS.down;
  dom.btnFindClose.innerHTML = ICONS.close;
  dom.btnWinMin.innerHTML = ICONS.winMin;
  dom.btnWinMax.innerHTML = ICONS.winMax;
  dom.btnWinClose.innerHTML = ICONS.close;

  dom.newTabIcon.innerHTML = ICONS.plus;
  dom.wsChevron.innerHTML = ICONS.chevronDown;
  dom.sbPrivate.innerHTML = ICONS.incognito;
  dom.sbHistory.innerHTML = ICONS.clock;
  dom.sbBookmarks.innerHTML = ICONS.star;
  dom.sbDownloads.innerHTML = ICONS.download;
  dom.sbAdblock.innerHTML = ICONS.shield;
  dom.sbSettings.innerHTML = ICONS.settings;
  if (dom.lockIcon) dom.lockIcon.innerHTML = ICONS.lock;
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
  if (dom.btnPasswords) {
    dom.btnPasswords.title = t("passwordsBtn");
    dom.btnPasswords.setAttribute("aria-label", t("passwordsBtn"));
  }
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

  dom.essentialsGrid.setAttribute("aria-label", t("pinnedTabs"));
  dom.vtabsList.setAttribute("aria-label", t("tabsListLabel"));
  dom.btnWorkspace.title = t("workspaces");
  dom.btnWorkspace.setAttribute("aria-label", t("workspaces"));
  dom.wsStrip.setAttribute("aria-label", t("workspaces"));
  dom.btnNewTab.title = t("newTabShortcut");
  dom.btnNewTab.setAttribute("aria-label", t("newTabShortcut"));
  dom.newTabLabel.textContent = t("newTab");
  dom.sbPrivate.title = `${t("privateTab")} (Ctrl+Shift+N)`;
  dom.sbPrivate.setAttribute("aria-label", t("privateTab"));
  dom.sbHistory.title = `${t("history")} (Ctrl+H)`;
  dom.sbHistory.setAttribute("aria-label", t("history"));
  dom.sbBookmarks.title = `${t("bookmarks")} (Ctrl+Shift+O)`;
  dom.sbBookmarks.setAttribute("aria-label", t("bookmarks"));
  dom.sbDownloads.title = t("downloadsBtn");
  dom.sbDownloads.setAttribute("aria-label", t("downloads"));
  dom.sbAdblock.title = t("adblockShield");
  dom.sbAdblock.setAttribute("aria-label", t("adblockShield"));
  dom.sbSettings.title = t("settings");
  dom.sbSettings.setAttribute("aria-label", t("settings"));
  if (dom.lockTitle) dom.lockTitle.textContent = t("lockScreenTitle");
  if (dom.lockSub) dom.lockSub.textContent = t("lockScreenSub");
  if (dom.lockPinInput) {
    dom.lockPinInput.placeholder = t("lockPinPlaceholder");
    dom.lockPinInput.setAttribute("aria-label", t("lockPinPlaceholder"));
  }
  if (dom.btnUnlock) dom.btnUnlock.textContent = t("lockUnlockBtn");
}

function render(s) {
  state = s;
  const incomingFavs = s.favicon_cache;
  if (incomingFavs && typeof incomingFavs === "object") {
    window.__feroxFaviconCache = incomingFavs;
  } else if (!window.__feroxFaviconCache) {
    window.__feroxFaviconCache = {};
  }
  if (Array.isArray(s.bookmarks)) cachedBookmarks = s.bookmarks;
  if (Array.isArray(s.extensions)) cachedExtensions = s.extensions;
  if (Array.isArray(s.downloads)) cachedDownloads = s.downloads;
  const lang = s.settings.language === "vi" ? "vi" : "en";
  const langChanged = lang !== lastLang;

  window.FEROX_APPLY_APPEARANCE(s.settings);

  const chromeHeightCss = Number(s.shell_chrome_height ?? (s.settings.auto_hide_top_bar ? (s.chrome_floating ? 44 : 0) : 44));
  const sidebarTopCss = s.settings.auto_hide_top_bar ? 0 : chromeHeightCss;
  document.documentElement.style.setProperty("--shell-chrome-h", `${chromeHeightCss}px`);
  document.documentElement.style.setProperty("--shell-sidebar-top", `${sidebarTopCss}px`);
  dom.shellChrome.classList.toggle("hidden-top", chromeHeightCss <= 0);
  dom.shellChrome.classList.toggle("floating-top", Boolean(s.chrome_floating));
  dom.shellSidebar.classList.toggle("floating-side", Boolean(s.sidebar_floating));
  dom.toast.classList.toggle("toast-sidebar", chromeHeightCss <= 0);

  applyLocalizedLabels(lang);
  const locked = Boolean(s.is_locked);
  if (dom.shellChrome) dom.shellChrome.inert = locked;
  if (dom.shellSidebar) dom.shellSidebar.inert = locked;
  if (dom.lockOverlay) {
    dom.lockOverlay.hidden = !locked;
    if (locked && !prevLocked) {
      if (dom.lockError) dom.lockError.textContent = "";
      if (dom.lockPinInput) {
        dom.lockPinInput.value = "";
        setTimeout(() => dom.lockPinInput?.focus(), 30);
      }
    }
  }
  prevLocked = locked;
  renderToolbar(s, langChanged);
  renderBookmarksBar(s);
  renderExtensions(s);
  dom.findBar.classList.toggle("visible", s.find_bar_open);
  renderSidebar(s, lang);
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

  const sidePanelOpen = Boolean(s.side_panel_open);
  dom.btnSidePanel.classList.toggle("active", sidePanelOpen);
  dom.btnSidePanel.setAttribute("aria-pressed", sidePanelOpen ? "true" : "false");

  const readerActive = Boolean(s.reader_mode_active);
  dom.btnReader.classList.toggle("active", readerActive);
  dom.btnReader.setAttribute("aria-pressed", readerActive ? "true" : "false");

  const pendingUpdVer = s.pending_update_version || "";
  if (dom.btnUpdateApp) {
    const updKey = `${pendingUpdVer}|${s.settings.language}`;
    dom.btnUpdateApp.hidden = !pendingUpdVer;
    if (pendingUpdVer && updKey !== prevUpdateKey) {
      dom.btnUpdateApp.innerHTML = `${ICONS.download}<span>${esc(t("updatePillLabel", { v: pendingUpdVer }))}</span>`;
      dom.btnUpdateApp.title = t("restartToUpdate");
      prevUpdateKey = updKey;
    } else if (!pendingUpdVer) {
      prevUpdateKey = "";
    }
  }

  const sitePws = Array.isArray(s.active_site_passwords) ? s.active_site_passwords : [];
  const hasPwPrompt = Boolean(s.pending_password_prompt);
  if (dom.btnPasswords) {
    dom.btnPasswords.hidden = !(hasPwPrompt || sitePws.length > 0);
    dom.btnPasswords.classList.toggle("active", hasPwPrompt || sitePws.length > 0);
  }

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
  if (dom.btnInstallWebstore) {
    const isWebstoreUrl = Boolean(
      active?.url &&
      /^https:\/\/(?:chromewebstore\.google\.com\/detail\/|chrome\.google\.com\/webstore\/detail\/).*[\/=]([a-p]{32})(?:[/?#]|$)/i.test(active.url)
    );
    dom.btnInstallWebstore.hidden = !isWebstoreUrl;
    const wsKey = isWebstoreUrl ? s.settings.language : "";
    if (isWebstoreUrl && wsKey !== prevWebstoreKey) {
      dom.btnInstallWebstore.innerHTML = `${ICONS.puzzle}<span>${esc(t("webstoreOmniboxPill"))}</span>`;
      dom.btnInstallWebstore.title = t("webstoreInstallBtn");
      prevWebstoreKey = wsKey;
    } else if (!isWebstoreUrl) {
      prevWebstoreKey = "";
    }
  }
  if (!active) return;

  const sameTab = active.id === prevActiveTabId;
  if (!sameTab && dom.findStatus) {
    dom.findStatus.textContent = "";
    dom.findStatus.classList.remove("miss");
  }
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

  const hasWarn = Boolean(active.is_spoof_warning || active.cert_error);
  const blockedPopupsCount = Array.isArray(active.blocked_popups) ? active.blocked_popups.length : 0;
  const baseLockKey = hasWarn
    ? "danger"
    : active.is_private
      ? "private"
      : active.url.startsWith("https://")
        ? "https"
        : active.url.startsWith("ferox://")
          ? "internal"
          : "info";
  const lockKey = `${baseLockKey}:${blockedPopupsCount}`;
  if (prevLockKey !== lockKey) {
    const lock = dom.omniboxLock;
    lock.className = "omnibox-lock";
    let iconSvg = ICONS.info;
    if (baseLockKey === "danger") {
      iconSvg = ICONS.alert;
      lock.classList.add("danger");
    } else if (baseLockKey === "private") {
      iconSvg = ICONS.incognito;
      lock.classList.add("private");
    } else if (baseLockKey === "https") {
      iconSvg = ICONS.lock;
      lock.classList.add("https");
    } else if (baseLockKey === "internal") {
      iconSvg = ICONS.bolt;
    }
    const badgeHtml = blockedPopupsCount > 0
      ? `<span class="omnibox-lock-badge">${blockedPopupsCount > 9 ? "9+" : blockedPopupsCount}</span>`
      : "";
    lock.innerHTML = iconSvg + badgeHtml;
    prevLockKey = lockKey;
  }
  const lockLabel = hasWarn
    ? t("omniboxWarningTooltip")
    : blockedPopupsCount > 0
      ? `${t("siteInfo")} • ${t("omniboxPopupsTooltip", { n: blockedPopupsCount })}`
      : t("siteInfo");
  if (dom.omniboxLock.title !== lockLabel) {
    dom.omniboxLock.title = lockLabel;
    dom.omniboxLock.setAttribute("aria-label", lockLabel);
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

  if (dom.btnMemory) {
    const showMeter = s.settings?.show_memory_meter !== false;
    dom.btnMemory.hidden = !showMeter;
    const totalBytes = s.memory?.total_bytes || 0;
    const usedMb = Math.round(totalBytes / 1048576);
    const ramText = totalBytes <= 0
      ? "-- MB"
      : totalBytes >= 1073741824
      ? `${(totalBytes / 1073741824).toFixed(2)} GB`
      : `${usedMb} MB`;
    if (dom.memoryText && dom.memoryText.textContent !== ramText) {
      dom.memoryText.textContent = ramText;
    }
    const limitMb = Number(s.settings?.memory_limit_mb || 0);
    const isHigh = limitMb > 0 && usedMb >= limitMb;
    const isWarn = !isHigh && limitMb > 0 && usedMb >= limitMb * 0.8;
    dom.btnMemory.classList.toggle("warn", isWarn);
    dom.btnMemory.classList.toggle("high", isHigh);
    const memTitle = t("memBtnTitle", {
      ram: ramText,
      limit: limitMb > 0 ? `${limitMb} MB` : t("memCeilingOff"),
    });
    if (dom.btnMemory.title !== memTitle) {
      dom.btnMemory.title = memTitle;
      dom.btnMemory.setAttribute("aria-label", memTitle);
    }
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

  const activeDlCount = cachedDownloads.filter(
    (d) => d.state === "in_progress" || d.state === "pending_confirm"
  ).length;
  const badge = dom.dlBadge;
  badge.textContent = activeDlCount > 0 ? String(activeDlCount) : "";
  badge.classList.toggle("active", activeDlCount > 0);
  const dlLabel = activeDlCount > 0
    ? t("downloadsActive", { n: activeDlCount })
    : t("downloadsBtn");
  dom.btnDownloads.title = dlLabel;
  dom.btnDownloads.setAttribute("aria-label", dlLabel);
}

function isBarDefaultFolder(folderName) {
  const f = (folderName || "").trim().toLowerCase();
  return !f || f === "thanh dấu trang" || f === "bookmarks bar";
}

function layoutBookmarksBarOverflow() {
  const bar = dom.bookmarksBar;
  if (!bar || !bar.classList.contains("visible")) return;
  const pills = Array.from(bar.querySelectorAll(".bm-pill[data-bm-bar-item]"));
  const oldOverflow = bar.querySelector(".bm-overflow-btn");
  if (oldOverflow) oldOverflow.remove();
  pills.forEach((p) => { p.hidden = false; });
  bar.scrollLeft = 0;
  overflowBarItems = [];
  if (pills.length === 0) return;

  const barWidth = bar.clientWidth;
  if (barWidth <= 60) return;
  const padX = 20; // 10px left + 10px right padding on .bookmarks-bar
  const gap = 4;   // 4px flex gap
  const availNoBtn = barWidth - padX;
  const pillWidths = pills.map((p) => Math.ceil(p.getBoundingClientRect().width));

  let totalWidth = 0;
  for (let i = 0; i < pillWidths.length; i++) {
    totalWidth += (i > 0 ? gap : 0) + pillWidths[i];
  }
  if (totalWidth <= availNoBtn) return;

  // Reserve space for the "»" overflow button + gap
  const availWithBtn = Math.max(0, availNoBtn - 36);
  let used = 0;
  let visibleCount = 0;
  let overflowed = false;
  for (let i = 0; i < pills.length; i++) {
    const w = pillWidths[i];
    const nextUsed = used + (visibleCount > 0 ? gap : 0) + w;
    if (!overflowed && nextUsed <= availWithBtn) {
      used = nextUsed;
      visibleCount++;
    } else {
      overflowed = true;
      pills[i].hidden = true;
      overflowBarItems.push(pills[i]._barEntry);
    }
  }
  if (overflowBarItems.length > 0) {
    const moreBtn = document.createElement("button");
    moreBtn.type = "button";
    moreBtn.className = "bm-overflow-btn";
    moreBtn.textContent = "»";
    moreBtn.title = t("bmOverflowMore");
    moreBtn.setAttribute("aria-label", t("bmOverflowMore"));
    const offset = visibleCount;
    moreBtn.addEventListener("click", () => {
      cancelOmniboxBlurClose();
      const r = moreBtn.getBoundingClientRect();
      send("OpenPopup", {
        kind: `bmfolder:__overflow__:${offset}`,
        anchor_x: Math.max(8, r.right - 260),
        anchor_y: r.bottom + 2,
        width: 268,
        height: 360,
      });
    });
    bar.appendChild(moreBtn);
  }
}

function renderBookmarksBar(s) {
  const bar = dom.bookmarksBar;
  bar.classList.toggle("visible", s.settings.show_bookmarks_bar);
  if (!s.settings.show_bookmarks_bar) return;

  const barItems = [];
  const otherFolders = new Map();
  cachedBookmarks.forEach((b) => {
    if (isBarDefaultFolder(b.folder)) {
      barItems.push(b);
    } else {
      const fName = (b.folder || "").trim();
      if (!otherFolders.has(fName)) otherFolders.set(fName, []);
      otherFolders.get(fName).push(b);
    }
  });
  const folderNames = Array.from(otherFolders.keys()).sort((a, b) => a.localeCompare(b));

  const sig =
    barItems.map((b) => `${b.id}|${b.title}|${b.url}|${window.FEROX_FAVICON(b.url) || ""}`).join(";;") +
    "##" +
    folderNames.map((f) => `${f}:${otherFolders.get(f).length}`).join(",") +
    "##" +
    (s.settings.language || "en");
  const curW = Math.round(bar.clientWidth || 0);
  if (sig === lastBmSignature && curW === lastBmBarWidth) return;
  lastBmSignature = sig;
  lastBmBarWidth = curW;

  bar.innerHTML = "";
  const frag = document.createDocumentFragment();
  barItems.forEach((b) => {
    const pill = document.createElement("button");
    pill.type = "button";
    pill.className = "bm-pill";
    pill.dataset.bmBarItem = "1";
    pill._barEntry = { kind: "bookmark", bookmark: b };

    const logoUrl = window.FEROX_FAVICON(b.url);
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
    label.className = "bm-pill-label";
    label.textContent = b.title || b.url;
    pill.appendChild(label);
    pill.title = b.url;
    pill.addEventListener("click", () => send("Navigate", { input: b.url }));
    pill.addEventListener("auxclick", (e) => {
      if (e.button === 1) {
        e.preventDefault();
        send("NewTab", { url: b.url, private: false, active: false });
      }
    });
    pill.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      e.stopPropagation();
      cancelOmniboxBlurClose();
      const r = pill.getBoundingClientRect();
      send("OpenPopup", {
        kind: `bmctx:${b.id}`,
        anchor_x: Math.max(8, e.clientX),
        anchor_y: r.bottom + 2,
        width: 266,
        height: 410,
      });
    });
    frag.appendChild(pill);
  });

  folderNames.forEach((folderName) => {
    const count = otherFolders.get(folderName).length;
    const pill = document.createElement("button");
    pill.type = "button";
    pill.className = "bm-pill bm-folder-pill-bar";
    pill.dataset.bmBarItem = "1";
    pill._barEntry = { kind: "folder", folder: folderName, count };
    pill.appendChild(createIconSpan(ICONS.folder));
    const label = document.createElement("span");
    label.className = "bm-pill-label";
    label.textContent = folderName;
    pill.appendChild(label);
    pill.title = `${folderName} (${count})`;
    pill.addEventListener("click", () => {
      cancelOmniboxBlurClose();
      const r = pill.getBoundingClientRect();
      send("OpenPopup", {
        kind: `bmfolder:${encodeURIComponent(folderName)}`,
        anchor_x: Math.max(8, r.left),
        anchor_y: r.bottom + 2,
        width: 268,
        height: 360,
      });
    });
    pill.addEventListener("auxclick", (e) => {
      if (e.button === 1) {
        e.preventDefault();
        send("OpenBookmarkFolder", { folder: folderName });
      }
    });
    frag.appendChild(pill);
  });

  bar.appendChild(frag);
  requestAnimationFrame(layoutBookmarksBarOverflow);
}

if (typeof ResizeObserver !== "undefined" && dom.bookmarksBar) {
  const bmRo = new ResizeObserver(() => {
    const curW = Math.round(dom.bookmarksBar.clientWidth || 0);
    if (curW !== lastBmBarWidth) {
      lastBmBarWidth = curW;
      layoutBookmarksBarOverflow();
    }
  });
  bmRo.observe(dom.bookmarksBar);
}
dom.bookmarksBar?.addEventListener("wheel", (e) => {
  if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
    dom.bookmarksBar.scrollLeft += e.deltaY;
  }
}, { passive: true });

function createIconSpan(svgMarkup) {
  const span = document.createElement("span");
  span.setAttribute("aria-hidden", "true");
  span.style.display = "inline-flex";
  span.innerHTML = svgMarkup;
  return span;
}

function renderExtensions(s) {
  const pinnedExts = cachedExtensions.filter((e) => e.enabled && e.pinned);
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
    btn.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      e.stopPropagation();
      const r = btn.getBoundingClientRect();
      send("OpenPopup", {
        kind: `extctx:${ext.id}`,
        anchor_x: Math.max(8, e.clientX),
        anchor_y: r.bottom + 4,
        width: 248,
        height: 205,
      });
    });
    frag.appendChild(btn);
  });
  strip.appendChild(frag);
}

function openAnchoredPopup(btnEl, kind, width, height) {
  cancelOmniboxBlurClose();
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
dom.btnReload.addEventListener("auxclick", (e) => {
  if (e.button === 1 && state?.active_tab_id) {
    e.preventDefault();
    send("DuplicateTab", { tab_id: state.active_tab_id });
  }
});
dom.btnReload.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  e.stopPropagation();
  cancelOmniboxBlurClose();
  const r = dom.btnReload.getBoundingClientRect();
  send("OpenPopup", {
    kind: "reloadctx",
    anchor_x: Math.max(8, r.left),
    anchor_y: r.bottom + 4,
    width: 274,
    height: 175,
  });
});
dom.bookmarksBar.addEventListener("contextmenu", (e) => {
  if (e.target.closest(".bm-pill, .bm-overflow-btn")) return;
  e.preventDefault();
  e.stopPropagation();
  cancelOmniboxBlurClose();
  const r = dom.bookmarksBar.getBoundingClientRect();
  send("OpenPopup", {
    kind: "bmbarctx",
    anchor_x: Math.max(8, e.clientX),
    anchor_y: r.bottom + 2,
    width: 268,
    height: 315,
  });
});
dom.btnHome.addEventListener("click", () => send("Home"));
dom.btnHome.addEventListener("auxclick", (e) => {
  if (e.button === 1) {
    e.preventDefault();
    send("NewTab", { url: state?.settings?.home_url || null, private: false, active: true });
  }
});
dom.zoomPill.addEventListener("click", () => send("ZoomReset"));
dom.btnInstallWebstore?.addEventListener("click", () => {
  const active = state?.tabs?.find((x) => x.id === state.active_tab_id);
  if (active?.url) {
    send("InstallExtensionFromWebstore", { input: active.url });
  }
});
dom.btnPasswords?.addEventListener("click", (e) => openAnchoredPopup(e.currentTarget, "passwords", 330, 260));
dom.btnReader.addEventListener("click", () => send("ToggleReaderMode"));
dom.btnBookmark.addEventListener("click", () => send("ToggleBookmark"));
dom.omniboxLock.addEventListener("click", (e) => {
  cancelOmniboxBlurClose();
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

dom.btnMemory?.addEventListener("click", (e) => openAnchoredPopup(e.currentTarget, "memory", 340, 390));
dom.btnShield.addEventListener("click", (e) => openAnchoredPopup(e.currentTarget, "adblock", 350, 410));
dom.btnExtensionsDrawer.addEventListener("click", (e) => openAnchoredPopup(e.currentTarget, "extensions", 350, 390));
dom.btnMedia.addEventListener("click", (e) => openAnchoredPopup(e.currentTarget, "media", 380, 320));
dom.btnDownloads.addEventListener("click", (e) => openAnchoredPopup(e.currentTarget, "downloads", 360, 380));
dom.btnUpdateApp?.addEventListener("click", () => send("ApplyPendingUpdate"));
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
document.querySelector(".nav-bar").addEventListener("contextmenu", (e) => {
  if (e.target.closest(".omnibox-wrap, #btnReload, .ext-btn, .win-controls")) return;
  e.preventDefault();
  e.stopPropagation();
  const r = e.currentTarget.getBoundingClientRect();
  send("OpenPopup", {
    kind: "toolbarctx",
    anchor_x: Math.max(8, e.clientX),
    anchor_y: r.bottom + 2,
    width: 268,
    height: 310,
  });
});

const omni = dom.omniboxInput;
function acceptOmniboxInlineCompletion() {
  if (
    omniboxFocused &&
    omni.selectionStart !== null &&
    omni.selectionEnd !== null &&
    omni.selectionStart < omni.selectionEnd &&
    omni.selectionEnd === omni.value.length
  ) {
    const len = omni.value.length;
    omni.setSelectionRange(len, len);
    omniboxTypedQuery = omni.value;
    return true;
  }
  return false;
}

omni.addEventListener("compositionstart", () => {
  omniboxIsComposing = true;
});
omni.addEventListener("compositionend", () => {
  omniboxIsComposing = false;
  omniboxLastWasDelete = false;
  omniboxTypedQuery = omni.value;
  if (omniboxPopupOpen) {
    send("OmniboxInput", { query: omni.value });
  }
});
omni.addEventListener("beforeinput", (e) => {
  omniboxLastWasDelete = Boolean(e.inputType && e.inputType.startsWith("delete"));
});
omni.addEventListener("focus", () => {
  cancelOmniboxBlurClose();
  omniboxFocused = true;
  omniboxPopupOpen = true;
  omniboxLastWasDelete = false;
  omniboxTypedQuery = omni.value;
  send("ChromeFocusChanged", { focused: true });
  omni.setAttribute("aria-expanded", "true");
  omni.select();
  const r = omni.closest(".omnibox-wrap").getBoundingClientRect();
  send("OpenPopup", {
    kind: "omnibox",
    anchor_x: r.left,
    anchor_y: r.bottom + 4,
    width: Math.max(420, r.width),
    height: 280,
    query: omni.value,
  });
});
omni.addEventListener("blur", () => {
  clearTimeout(omniboxInputTimer);
  const wasOmniPopup = omniboxPopupOpen && !omniboxContextMenuPending;
  omniboxFocused = false;
  omniboxPopupOpen = false;
  omniboxIsComposing = false;
  send("ChromeFocusChanged", { focused: false });
  omni.setAttribute("aria-expanded", "false");
  if (wasOmniPopup) {
    cancelOmniboxBlurClose();
    omniboxBlurTimer = setTimeout(() => {
      omniboxBlurTimer = null;
      if (!omniboxFocused && !omniboxContextMenuPending) send("ClosePopup");
    }, 180);
  }
});
omni.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  e.stopPropagation();
  cancelOmniboxBlurClose();
  omniboxContextMenuPending = true;
  clearTimeout(omniboxCtxTimer);
  omniboxCtxTimer = setTimeout(() => { omniboxContextMenuPending = false; }, 350);
  omniboxPopupOpen = false;
  savedOmniSelection = {
    start: omniboxFocused ? (omni.selectionStart ?? 0) : 0,
    end: omniboxFocused ? (omni.selectionEnd ?? omni.value.length) : omni.value.length,
    value: omni.value,
  };
  const r = omni.closest(".omnibox-wrap").getBoundingClientRect();
  send("OpenPopup", {
    kind: "omnictx",
    anchor_x: Math.max(8, e.clientX),
    anchor_y: r.bottom + 4,
    width: 260,
    height: 300,
  });
});
omni.addEventListener("input", () => {
  omniboxTypedQuery = omni.value;
  if (omniboxIsComposing) return;
  clearTimeout(omniboxInputTimer);
  omniboxInputTimer = setTimeout(() => {
    if (!omniboxPopupOpen && omniboxFocused) {
      omniboxPopupOpen = true;
      const r = omni.closest(".omnibox-wrap").getBoundingClientRect();
      send("OpenPopup", {
        kind: "omnibox",
        anchor_x: r.left,
        anchor_y: r.bottom + 4,
        width: Math.max(420, r.width),
        height: 280,
        query: omni.value,
      });
    } else {
      send("OmniboxInput", { query: omni.value });
    }
  }, 16);
});
omni.addEventListener("keydown", (e) => {
  if (e.key === "Backspace" || e.key === "Delete") {
    omniboxLastWasDelete = true;
  } else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
    omniboxLastWasDelete = false;
  }
  if (e.key === "ArrowDown") {
    e.preventDefault();
    send("OmniboxMove", { delta: 1 });
  } else if (e.key === "ArrowUp") {
    e.preventDefault();
    send("OmniboxMove", { delta: -1 });
  } else if (e.key === "Tab" && omniboxPopupOpen) {
    e.preventDefault();
    if (!acceptOmniboxInlineCompletion()) {
      send("OmniboxMove", { delta: e.shiftKey ? -1 : 1 });
    }
  } else if (e.key === "Enter") {
    e.preventDefault();
    clearTimeout(omniboxInputTimer);
    omniboxPopupOpen = false;
    send("OmniboxSubmit", { input: omni.value });
    omni.blur();
  } else if (e.ctrlKey && e.shiftKey && (e.key === "V" || e.key === "v")) {
    e.preventDefault();
    clearTimeout(omniboxInputTimer);
    omniboxPopupOpen = false;
    send("PasteAndGo");
    omni.blur();
  } else if (e.key === "Escape") {
    clearTimeout(omniboxInputTimer);
    omniboxPopupOpen = false;
    const activeTab = state?.tabs?.find((x) => x.id === state.active_tab_id);
    if (activeTab) omni.value = activeTab.display_url === "ferox://newtab" ? "" : (activeTab.display_url ?? activeTab.url ?? "");
    send("ClosePopup");
    omni.blur();
  }
});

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
  if (e.key === "Enter" || e.key === "F3") {
    e.preventDefault();
    clearTimeout(findInputTimer);
    send("FindInPage", { query: findInput.value, forward: !e.shiftKey, match_case: matchCase });
  } else if (e.key === "Escape") {
    clearTimeout(findInputTimer);
    findStatus.textContent = "";
    findStatus.classList.remove("miss");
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
    findStatus.textContent = "";
    findStatus.classList.remove("miss");
    send("CloseFindBar");
  }
});

dom.btnWorkspace.addEventListener("click", () => {
  const r = dom.btnWorkspace.getBoundingClientRect();
  send("OpenPopup", { kind: "workspaces", anchor_x: 10, anchor_y: r.bottom + 4, width: 300, height: 370 });
});
dom.btnNewTab.addEventListener("click", () => send("NewTab", { url: null, private: false }));
dom.sbPrivate.addEventListener("click", () => send("NewTab", { url: null, private: true }));
dom.sbHistory.addEventListener("click", () => send("OpenInternalPage", { page: "history" }));
dom.sbBookmarks.addEventListener("click", () => send("OpenInternalPage", { page: "bookmarks" }));
dom.sbDownloads.addEventListener("click", () => send("OpenInternalPage", { page: "downloads" }));
dom.sbAdblock.addEventListener("click", () => send("OpenInternalPage", { page: "adblock" }));
dom.sbSettings.addEventListener("click", () => send("OpenInternalPage", { page: "settings" }));

window.chrome.webview.addEventListener("message", (ev) => {
  const msg = ev.data;
  if (!msg || !msg.type) return;
  if (msg.type === "StateUpdate") render(msg.payload);
  if (msg.type === "FocusOmnibox") {
    omni.focus();
    omni.select();
  }
  if (msg.type === "OmniboxEdit") {
    const act = msg.payload?.action || "";
    const clipText = msg.payload?.text || "";
    const curVal = omni.value || "";
    const sel = savedOmniSelection && savedOmniSelection.value === curVal
      ? savedOmniSelection
      : { start: 0, end: curVal.length, value: curVal };
    const focusWithValue = (nextVal, caretStart, caretEnd) => {
      const wasFocused = omniboxFocused;
      omni.value = nextVal;
      omniboxTypedQuery = nextVal;
      omni.focus();
      omni.setSelectionRange(caretStart, caretEnd);
      if (wasFocused && omniboxPopupOpen) {
        send("OmniboxInput", { query: nextVal });
      }
    };
    if (act === "copy") {
      const text = sel.start < sel.end ? curVal.slice(sel.start, sel.end) : curVal;
      if (text) send("CopyText", { text, clean_url: false, toast: t("ctxCopiedText") });
    } else if (act === "cut") {
      const hasRange = sel.start < sel.end;
      const text = hasRange ? curVal.slice(sel.start, sel.end) : curVal;
      if (text) {
        send("CopyText", { text, clean_url: false, toast: t("ctxCopiedText") });
        const nextVal = hasRange ? curVal.slice(0, sel.start) + curVal.slice(sel.end) : "";
        const caret = hasRange ? sel.start : 0;
        focusWithValue(nextVal, caret, caret);
      }
    } else if (act === "paste") {
      const cleanPaste = clipText.replace(/[\r\n]+/g, " ");
      const nextVal = curVal.slice(0, sel.start) + cleanPaste + curVal.slice(sel.end);
      const caret = sel.start + cleanPaste.length;
      focusWithValue(nextVal, caret, caret);
    } else if (act === "select_all") {
      focusWithValue(curVal, 0, curVal.length);
    } else if (act === "clear") {
      focusWithValue("", 0, 0);
    }
    savedOmniSelection = null;
  }
  if (msg.type === "OmniboxInlineHint" && omniboxFocused) {
    const p = msg.payload || {};
    if (p.preview_url) {
      omni.value = p.preview_url;
      const len = omni.value.length;
      omni.setSelectionRange(len, len);
    } else if (
      p.completion &&
      !omniboxIsComposing &&
      !omniboxLastWasDelete &&
      p.query === omni.value &&
      omni.selectionStart === omni.value.length &&
      omni.selectionEnd === omni.value.length
    ) {
      const q = p.query;
      const comp = p.completion;
      if (comp.length > q.length && comp.toLowerCase().startsWith(q.toLowerCase())) {
        omni.value = q + comp.slice(q.length);
        omni.setSelectionRange(q.length, omni.value.length);
      }
    }
  }
  if (msg.type === "EscapeChrome") {
    clearTimeout(omniboxInputTimer);
    omniboxPopupOpen = false;
    const activeTab = state?.tabs?.find((x) => x.id === state.active_tab_id);
    if (activeTab) {
      omni.value = activeTab.display_url === "ferox://newtab" ? "" : (activeTab.display_url ?? activeTab.url ?? "");
    }
    send("ClosePopup");
    omni.blur();
  }
  if (msg.type === "OpenFindBar") {
    setTimeout(() => { findInput.focus(); findInput.select(); }, 30);
  }
  if (msg.type === "FindResult") {
    const q = msg.payload.query?.trim();
    const total = Number(msg.payload.total_matches || 0);
    const activeMatch = Number(msg.payload.active_match || 0);
    if (!q) {
      findStatus.textContent = "";
      findStatus.classList.remove("miss");
    } else if (msg.payload.found) {
      findStatus.textContent = total > 0
        ? t("findMatchCount", { a: activeMatch || 1, n: total })
        : t("findFound");
      findStatus.classList.remove("miss");
    } else {
      findStatus.textContent = t("findNotFound");
      findStatus.classList.add("miss");
    }
  }
  if (msg.type === "UnlockResult") {
    if (msg.payload?.ok) {
      if (dom.lockError) dom.lockError.textContent = "";
      if (dom.lockPinInput) dom.lockPinInput.value = "";
    } else {
      if (dom.lockError) dom.lockError.textContent = msg.payload?.message || "Incorrect PIN";
      if (dom.lockPinInput) {
        dom.lockPinInput.value = "";
        dom.lockPinInput.focus();
      }
    }
  }
  if (msg.type === "Toast") {
    const toastEl = dom.toast;
    toastEl.textContent = msg.payload.message;
    toastEl.className = `toast show ${msg.payload.level || "info"}${Number(state?.shell_chrome_height ?? 1) <= 0 ? " toast-sidebar" : ""}`;
    clearTimeout(window.__toastTimer);
    window.__toastTimer = setTimeout(() => toastEl.classList.remove("show"), 3200);
  }
});

dom.lockForm?.addEventListener("submit", (e) => {
  e.preventDefault();
  send("UnlockBrowser", { pin: dom.lockPinInput?.value || "" });
});
dom.lockOverlay?.addEventListener("keydown", (e) => {
  if (e.key !== "Tab" || dom.lockOverlay.hidden) return;
  const focusables = Array.from(dom.lockOverlay.querySelectorAll("input:not(:disabled), button:not(:disabled)"));
  if (focusables.length === 0) return;
  const first = focusables[0];
  const last = focusables[focusables.length - 1];
  if (e.shiftKey && document.activeElement === first) {
    e.preventDefault();
    last.focus();
  } else if (!e.shiftKey && document.activeElement === last) {
    e.preventDefault();
    first.focus();
  }
});
