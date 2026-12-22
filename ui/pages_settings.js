function locatedFilesForBrowser(browser, wantBm, wantHist) {
  if (!browser) return [];
  const rows = [];
  const bmPath = wantBm && browser.has_bookmarks ? browser.bookmarks_path : null;
  const histPath = wantHist && browser.has_history ? browser.history_path : null;

  if (bmPath && histPath && bmPath === histPath) {
    rows.push({
      label: t("migrateFilesCombined"),
      path: bmPath,
      size: browser.bookmarks_size || browser.history_size || 0,
    });
    return rows;
  }
  if (bmPath) {
    rows.push({
      label: t("migrateFileBookmarks"),
      path: bmPath,
      size: browser.bookmarks_size || 0,
    });
  }
  if (histPath) {
    rows.push({
      label: t("migrateFileHistory"),
      path: histPath,
      size: browser.history_size || 0,
    });
  }
  return rows;
}

function renderLocatedFilesRows(browser, wantBm, wantHist) {
  const files = locatedFilesForBrowser(browser, wantBm, wantHist);
  if (files.length === 0) {
    return `<div class="row-meta">${esc(t("migrateFileMissing"))}</div>`;
  }
  return files
    .map(
      (f) => `
      <div class="perm-file-row">
        <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;">
          <span class="badge">${esc(f.label)}</span>
          <span class="row-meta">${esc(fmtBytes(f.size))}</span>
        </div>
        <div class="perm-file-path">${esc(f.path)}</div>
      </div>`
    )
    .join("");
}

function openImportPermissionModal({
  browsers,
  initialBrowserId,
  wantBookmarks,
  wantHistory,
  allowBrowserSwitch = false,
  triggerEl = null,
}) {
  if (!browsers || browsers.length === 0) return;
  document.getElementById("feroxPermModal")?.remove();

  let selectedBrowser =
    browsers.find((b) => b.id === initialBrowserId) || browsers[0];
  let bmChecked = Boolean(wantBookmarks && selectedBrowser.has_bookmarks);
  let histChecked = Boolean(wantHistory && selectedBrowser.has_history);

  const backdrop = document.createElement("div");
  backdrop.id = "feroxPermModal";
  backdrop.className = "perm-backdrop";
  backdrop.innerHTML = `
    <div class="perm-modal" role="dialog" aria-modal="true" aria-labelledby="permModalTitle">
      <div class="perm-header">
        <span class="perm-icon">${ICONS.shield}</span>
        <div style="min-width:0;flex:1;">
          <h2 id="permModalTitle" class="perm-title">${esc(t("permModalTitle"))}</h2>
          <p class="row-meta" style="white-space:normal;margin-top:2px;">${esc(t("permModalDesc"))}</p>
        </div>
      </div>

      <div class="perm-body">
        ${allowBrowserSwitch && browsers.length > 1
          ? `
            <div style="display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap;">
              <label for="permBrowserSelect" class="row-title">${esc(t("migrateSourceLabel"))}</label>
              <select id="permBrowserSelect" class="select-input" style="max-width:100%;">
                ${browsers.map((b) => `<option value="${esc(b.id)}" ${b.id === selectedBrowser.id ? "selected" : ""}>${esc(b.name)}</option>`).join("")}
              </select>
            </div>
          `
          : `
            <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;">
              <span id="permBrowserTitle" class="row-title">${esc(selectedBrowser.name)}</span>
              <div style="display:flex;gap:6px;flex-wrap:wrap;">
                <span id="permEngineBadge" class="badge">${esc(selectedBrowser.engine || "")}</span>
                <span id="permViaBadge" class="badge">${esc(selectedBrowser.detected_via || "")}</span>
              </div>
            </div>
          `}

        ${allowBrowserSwitch && browsers.length > 1
          ? `<div id="permMetaBadges" style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;">
               <span id="permEngineBadgeAlt" class="badge">${esc(selectedBrowser.engine || "")}</span>
               <span id="permViaBadgeAlt" class="badge">${esc(selectedBrowser.detected_via || "")}</span>
             </div>`
          : ""}

        <div class="perm-scope-group">
          <div class="row-meta" style="margin-bottom:4px;">${esc(t("permModalScopeLabel"))}</div>
          <label class="clear-opt">
            <input id="permOptBm" type="checkbox" ${bmChecked ? "checked" : ""} ${!selectedBrowser.has_bookmarks ? "disabled" : ""} />
            <span>${esc(t("migrateBookmarksOpt"))}</span>
          </label>
          <label class="clear-opt">
            <input id="permOptHist" type="checkbox" ${histChecked ? "checked" : ""} ${!selectedBrowser.has_history ? "disabled" : ""} />
            <span>${esc(t("migrateHistoryOpt"))}</span>
          </label>
        </div>

        <div class="perm-files">
          <div class="row-meta">${esc(t("migrateLocatedFilesLabel"))}</div>
          <div id="permFilesList"></div>
        </div>

        <div class="perm-note">${esc(t("permModalReadOnlyNote"))}</div>
      </div>

      <div class="perm-footer">
        <button id="permDenyBtn" type="button" class="btn">${esc(t("permModalDenyBtn"))}</button>
        <button id="permAllowBtn" type="button" class="btn btn-primary">${ICONS.shield}<span>${esc(t("permModalAllowBtn"))}</span></button>
      </div>
    </div>
  `;

  document.body.appendChild(backdrop);
  if (root) root.inert = true;

  const selectEl = document.getElementById("permBrowserSelect");
  const optBm = document.getElementById("permOptBm");
  const optHist = document.getElementById("permOptHist");
  const filesList = document.getElementById("permFilesList");
  const allowBtn = document.getElementById("permAllowBtn");
  const denyBtn = document.getElementById("permDenyBtn");

  const syncModal = () => {
    const engineBadge = document.getElementById("permEngineBadge") || document.getElementById("permEngineBadgeAlt");
    const viaBadge = document.getElementById("permViaBadge") || document.getElementById("permViaBadgeAlt");
    if (engineBadge) engineBadge.textContent = selectedBrowser.engine || "";
    if (viaBadge) viaBadge.textContent = selectedBrowser.detected_via || "";

    optBm.disabled = !selectedBrowser.has_bookmarks;
    if (!selectedBrowser.has_bookmarks) optBm.checked = false;
    optHist.disabled = !selectedBrowser.has_history;
    if (!selectedBrowser.has_history) optHist.checked = false;

    bmChecked = Boolean(optBm.checked);
    histChecked = Boolean(optHist.checked);
    filesList.innerHTML = renderLocatedFilesRows(selectedBrowser, bmChecked, histChecked);
    allowBtn.disabled = !bmChecked && !histChecked;
  };

  syncModal();

  selectEl?.addEventListener("change", () => {
    const next = browsers.find((b) => b.id === selectEl.value);
    if (!next) return;
    selectedBrowser = next;
    optBm.checked = Boolean((wantBookmarks || bmChecked) && next.has_bookmarks);
    optHist.checked = Boolean((wantHistory || histChecked) && next.has_history);
    syncModal();
  });
  optBm.addEventListener("change", syncModal);
  optHist.addEventListener("change", syncModal);

  const closeModal = () => {
    document.removeEventListener("keydown", onKey);
    if (root) root.inert = false;
    backdrop.remove();
    if (triggerEl && typeof triggerEl.focus === "function") {
      triggerEl.focus();
    }
  };

  const onKey = (e) => {
    if (e.key === "Escape") {
      e.preventDefault();
      closeModal();
    } else if (e.key === "Tab") {
      const focusables = Array.from(backdrop.querySelectorAll("button:not(:disabled), input:not(:disabled), select:not(:disabled)"));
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
    }
  };
  document.addEventListener("keydown", onKey);

  backdrop.addEventListener("click", (e) => {
    if (e.target === backdrop) closeModal();
  });
  denyBtn.addEventListener("click", closeModal);
  allowBtn.addEventListener("click", () => {
    if (!bmChecked && !histChecked) return;
    send("ImportBrowserData", {
      browser_id: selectedBrowser.id,
      bookmarks: bmChecked,
      history: histChecked,
      permission_granted: true,
    });
    closeModal();
  });

  allowBtn.focus();
}

function resolveDohPreview(mode, provider, customUrl) {
  if (mode === "off") return "—";
  const presets = {
    cloudflare: "https://cloudflare-dns.com/dns-query",
    quad9: "https://dns.quad9.net/dns-query",
    nextdns: "https://dns.nextdns.io/",
    adguard: "https://dns.adguard-dns.com/dns-query",
    google: "https://dns.google/dns-query",
    mullvad: "https://dns.mullvad.net/dns-query",
  };
  const custom = (customUrl || "").trim();
  if (provider === "custom") return /^https:\/\//i.test(custom) ? custom : presets.cloudflare;
  if (provider === "nextdns" && /^https:\/\//i.test(custom)) return custom;
  return presets[provider] || presets.cloudflare;
}

let activeSettingsTab = "general";
let settingsSearchQuery = "";
let isSettingsDirty = false;
let lastSettingsMetaSig = "";
let lastSettingsMetaObj = null;
let liveSettingsSnapshot = null;
let liveSelectedTheme = "dark";
let liveSelectedAccent = "cobalt";
let liveSelectedWallpaper = "none";

const IN_PLACE_SETTING_KEYS = new Set([
  "theme",
  "accent_color",
  "newtab_wallpaper",
  "download_dir",
  "ask_where_to_save",
  "sync_folder_path",
  "sidebar_collapsed",
  "active_workspace_id",
  "last_sync_at",
  "window_x",
  "window_y",
  "window_w",
  "window_h",
  "window_maximized",
]);

function canPatchSettingsInPlace(prevMeta, nextMeta) {
  if (!prevMeta || !nextMeta) return false;
  if (
    prevMeta.p !== nextMeta.p
    || prevMeta.sp !== nextMeta.sp
    || prevMeta.r !== nextMeta.r
    || prevMeta.d !== nextMeta.d
    || JSON.stringify(prevMeta.u) !== JSON.stringify(nextMeta.u)
    || JSON.stringify(prevMeta.db) !== JSON.stringify(nextMeta.db)
  ) {
    return false;
  }
  const prevS = prevMeta.s || {};
  const nextS = nextMeta.s || {};
  const keys = new Set([...Object.keys(prevS), ...Object.keys(nextS)]);
  for (const k of keys) {
    if (IN_PLACE_SETTING_KEYS.has(k)) continue;
    if (JSON.stringify(prevS[k]) !== JSON.stringify(nextS[k])) return false;
  }
  return true;
}

function patchSettingsInPlace(data, nextMetaObj, nextMetaSig) {
  const nextS = { ...(nextMetaObj.s || {}) };
  liveSettingsSnapshot = nextS;
  liveSelectedTheme = nextS.theme === "light" ? "light" : "dark";
  liveSelectedAccent = nextS.accent_color || "cobalt";
  liveSelectedWallpaper = nextS.newtab_wallpaper || "none";

  const themeSelect = document.getElementById("sTheme");
  if (themeSelect) themeSelect.value = liveSelectedTheme;
  root.querySelectorAll("[data-theme-pick]").forEach((btn) => {
    const active = btn.dataset.themePick === liveSelectedTheme;
    btn.classList.toggle("active", active);
    btn.setAttribute("aria-pressed", active ? "true" : "false");
  });
  root.querySelectorAll("[data-accent-pick]").forEach((btn) => {
    const active = btn.dataset.accentPick === liveSelectedAccent;
    btn.classList.toggle("active", active);
    btn.setAttribute("aria-pressed", active ? "true" : "false");
  });
  root.querySelectorAll("[data-wallpaper-pick]").forEach((btn) => {
    const active = btn.dataset.wallpaperPick === liveSelectedWallpaper;
    btn.classList.toggle("active", active);
    btn.setAttribute("aria-pressed", active ? "true" : "false");
  });
  if (window.FEROX_APPLY_APPEARANCE) {
    window.FEROX_APPLY_APPEARANCE(nextS);
  }

  const dlDirEl = document.getElementById("sDownloadDir");
  if (dlDirEl) dlDirEl.textContent = nextS.download_dir || t("downloadDirDefault");
  const askSaveEl = document.getElementById("sAskWhereToSave");
  if (askSaveEl && typeof nextS.ask_where_to_save === "boolean") askSaveEl.checked = nextS.ask_where_to_save;
  const syncDirEl = document.getElementById("sSyncFolder");
  if (syncDirEl) syncDirEl.textContent = nextS.sync_folder_path || t("syncFolderEmpty");
  const syncLastEl = document.getElementById("sSyncLastAt");
  if (syncLastEl) syncLastEl.textContent = nextS.last_sync_at ? fmtDate(nextS.last_sync_at) : t("syncNever");

  lastSettingsMetaSig = nextMetaSig;
  lastSettingsMetaObj = nextMetaObj;
  renderBookmarksWorkspace(document.getElementById("settingsBookmarksMount"), data, { embedded: true });
}

const VALID_SETTINGS_TABS = ["general", "appearance", "tabs_media", "bookmarks", "security", "privacy", "sync", "updates"];
(() => {
  try {
    const qsSection = new URLSearchParams(location.search || "").get("section") || "";
    const hash = (location.hash || "").replace(/^#/, "").trim();
    if (VALID_SETTINGS_TABS.includes(qsSection)) activeSettingsTab = qsSection;
    else if (VALID_SETTINGS_TABS.includes(hash)) activeSettingsTab = hash;
  } catch {}
})();

function renderSettingsPage(data) {
  const nextMetaObj = {
    s: { ...(data.settings || {}) },
    p: Boolean(data.has_pin),
    sp: Boolean(data.has_sync_passphrase),
    r: Boolean(data.restart_required),
    d: Boolean(data.is_default_browser_registered),
    u: data.update_status || null,
    db: (data.detected_browsers || []).map((b) => b.id),
  };
  const nextMetaSig = JSON.stringify(nextMetaObj);
  if (isSettingsDirty && lastSettingsMetaSig && document.getElementById("settingsForm")) {
    if (nextMetaSig === lastSettingsMetaSig) {
      renderBookmarksWorkspace(document.getElementById("settingsBookmarksMount"), data, { embedded: true });
      return;
    }
    if (lastSettingsMetaObj && canPatchSettingsInPlace(lastSettingsMetaObj, nextMetaObj)) {
      patchSettingsInPlace(data, nextMetaObj, nextMetaSig);
      return;
    }
  }
  lastSettingsMetaSig = nextMetaSig;
  lastSettingsMetaObj = nextMetaObj;
  isSettingsDirty = false;

  const s = { ...(data.settings || {}) };
  liveSettingsSnapshot = s;
  const autoCleanChecked = s.auto_clean_urls !== false;
  const hasPin = Boolean(data.has_pin);
  const restartRequired = Boolean(data.restart_required);
  liveSelectedTheme = s.theme === "light" ? "light" : "dark";
  liveSelectedAccent = s.accent_color || "cobalt";
  liveSelectedWallpaper = s.newtab_wallpaper || "none";
  const wallpapersCatalog = window.FEROX_WALLPAPERS || [];
  const hasCustomWallpaper = s.newtab_wallpaper === "custom" && Boolean(s.newtab_wallpaper_file);
  const memPresets = [512, 800, 1024, 1536, 2048, 4096];
  const currentMemLimit = Number(s.memory_limit_mb || 0);
  let selectedDohMode = ["off", "default", "increased", "max"].includes(s.doh_mode) ? s.doh_mode : "default";
  const selectedDohProvider = s.doh_provider || "cloudflare";
  const dohCustomUrl = s.doh_custom_url || "";
  const accentsCatalog = window.FEROX_ACCENTS || [];
  const solidAccents = accentsCatalog.filter((a) => a.kind === "solid");
  const gradAccents = accentsCatalog.filter((a) => a.kind === "gradient");
  const appVersion = data.app_version || "1.3.1";
  const upd = data.update_status || {};
  const updState = upd.state || "idle";
  const latestVer = upd.latest_version || "";
  const updMsg = upd.message || "";
  const releaseNotes = upd.release_notes || "";
  const canInstall = Boolean(
    upd.update_available ??
    (updState === "available" || updState === "ready" || upd.download_url)
  );
  const isUpdBusy = updState === "checking" || updState === "downloading" || updState === "verifying";
  const updStateMap = {
    idle: { label: t("updIdle"), cls: "" },
    checking: { label: t("updChecking"), cls: "badge-info" },
    up_to_date: { label: t("updUpToDate"), cls: "badge-ok" },
    available: { label: t("updAvailable"), cls: "badge-info" },
    downloading: { label: t("updDownloading"), cls: "badge-info" },
    verifying: { label: t("updVerifying"), cls: "badge-info" },
    ready: { label: t("updReady"), cls: "badge-ok" },
    error: { label: t("updError"), cls: "badge-err" },
  };
  const updMeta = updStateMap[updState] || updStateMap.idle;

  const tabsMeta = [
    { id: "general", label: t("stTabGeneral"), icon: ICONS.settings },
    { id: "appearance", label: t("stTabAppearance"), icon: ICONS.sun },
    { id: "tabs_media", label: t("stTabTabsMedia"), icon: ICONS.layers },
    { id: "bookmarks", label: t("stTabBookmarks"), icon: ICONS.starFilled },
    { id: "security", label: t("stTabSecurity"), icon: ICONS.shield },
    { id: "privacy", label: t("stTabPrivacy"), icon: ICONS.lock },
    { id: "sync", label: t("stTabSync"), icon: ICONS.folder },
    { id: "updates", label: t("stTabUpdates"), icon: ICONS.command },
  ];
  if (!VALID_SETTINGS_TABS.includes(activeSettingsTab)) activeSettingsTab = "general";

  const kwItems = [
    { key: "@g / !g", target: "Google" },
    { key: "@yt / !yt", target: "YouTube" },
    { key: "@gh / !gh", target: "GitHub" },
    { key: "@w / !w", target: "Wikipedia" },
    { key: "@ddg / !ddg", target: "DuckDuckGo" },
    { key: "@mdn / !mdn", target: "MDN Docs" },
    { key: "@r / !r", target: "Reddit" },
    { key: "@npm / !npm", target: "npm" },
  ];

  const shortcutGroups = [
    {
      title: t("scCatNav"),
      rows: [
        [t("scFocusOmni"), "Ctrl+L / Alt+D / F6"],
        [t("scPasteGo"), "Ctrl+Shift+V"],
        [t("scReload"), "F5 / Ctrl+Shift+R"],
        [t("scBackFwd"), "Alt+Left / Alt+Right"],
        [t("scGoHome"), "Alt+Home"],
        [t("scFind"), "Ctrl+F"],
        [t("scFindNextPrev"), "F3 / Shift+F3"],
        [t("scSmartEsc"), "Esc"],
      ],
    },
    {
      title: t("scCatTabs"),
      rows: [
        [t("scNewTabClose"), "Ctrl+T / Ctrl+W / Ctrl+Shift+T"],
        [t("scSwitchTab"), "Ctrl+Tab / Ctrl+Shift+Tab"],
        [t("scTabPgSwitch"), "Ctrl+PgUp / Ctrl+PgDn"],
        [t("scWorkspace"), "Ctrl+Alt+Left / Right"],
        [t("scSplit"), "Ctrl+Shift+S"],
        [t("scBookmarkAll"), "Ctrl+D / Ctrl+Shift+D"],
        [t("scMuteTab"), "Ctrl+M"],
      ],
    },
    {
      title: t("scCatTools"),
      rows: [
        [t("scMiniplayer"), "Alt+P"],
        [t("scMediaCtrl"), "Ctrl+Shift+M"],
        [t("scReaderSide"), "Ctrl+Alt+R / Ctrl+Alt+P"],
        [t("scScreenshotClean"), "Ctrl+Shift+X / Ctrl+Shift+C"],
        [t("scPalette"), "Ctrl+K / Ctrl+Shift+P"],
        [t("scViewSource"), "Ctrl+U"],
      ],
    },
    {
      title: t("scCatPrivacy"),
      rows: [
        [t("scPrivateWin"), "Ctrl+Shift+N / Ctrl+N"],
        [t("scClearData"), "Ctrl+Shift+Del"],
        [t("scLockPin"), "Ctrl+Shift+L"],
        [t("scDevFullZoom"), "F12 / F11 / Ctrl + / - / 0"],
      ],
    },
  ];

  root.innerHTML = `
    <main class="page-shell settings-shell">
      <div class="settings-layout">
        <aside class="settings-nav" aria-label="${esc(t("settingsTitle"))}">
          <div class="settings-nav-brand">
            <h1 class="page-title">${ICONS.settings}<span>${esc(t("settingsTitle"))}</span></h1>
            <div class="page-subtitle">${esc(t("settingsSub"))}</div>
          </div>
          <div class="settings-search-wrap">
            ${ICONS.search}
            <input id="settingsSearchInput" type="search" class="settings-search-input" value="${esc(settingsSearchQuery)}" placeholder="${esc(t("stSearchPlaceholder"))}" aria-label="${esc(t("stSearchPlaceholder"))}" />
          </div>
          <div class="settings-nav-list" role="tablist" aria-orientation="vertical">
            ${tabsMeta.map((tab) => `
              <button type="button" role="tab" class="settings-nav-btn ${activeSettingsTab === tab.id ? "active" : ""}" data-settings-tab="${tab.id}" aria-selected="${activeSettingsTab === tab.id ? "true" : "false"}">
                ${tab.icon}
                <span>${esc(tab.label)}</span>
              </button>
            `).join("")}
          </div>
        </aside>

        <div class="settings-content">
          <form id="settingsForm" novalidate>
            <div class="settings-topbar">
              <div class="settings-topbar-meta">
                <h2 id="settingsPaneHeading" class="settings-pane-heading">${esc(tabsMeta.find((x) => x.id === activeSettingsTab)?.label || t("stTabGeneral"))}</h2>
                <span id="settingsUnsavedBadge" class="badge badge-info" hidden>${esc(t("stUnsavedBadge"))}</span>
              </div>
              <button id="btnSave" type="submit" class="btn btn-primary">${esc(t("saveSettings"))}</button>
            </div>
            <div id="settingsValidationErr" class="inline-error" role="alert" style="display:none;margin-bottom:10px;"></div>

            ${restartRequired ? `
              <div class="restart-banner" role="status">
                <span>${esc(t("restartBannerText"))}</span>
                <button id="btnRestartBrowser" type="button" class="btn btn-primary">${esc(t("restartNowBtn"))}</button>
              </div>
            ` : ""}

            <div id="settingsSearchEmpty" class="card settings-empty-box" hidden>${esc(t("stSearchEmpty"))}</div>

            <!-- 1. General -->
            <section class="settings-pane ${activeSettingsTab === "general" ? "active" : ""}" data-settings-pane="general" role="tabpanel">
              <div class="row-item" data-setting-item>
                <div><label for="sLang" class="row-title">${esc(t("langLabel"))}</label><div class="row-meta">${esc(t("langDesc"))}</div></div>
                <select id="sLang" class="select-input">
                  <option value="en" ${s.language !== "vi" ? "selected" : ""}>English</option>
                  <option value="vi" ${s.language === "vi" ? "selected" : ""}>Tiếng Việt</option>
                </select>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sSearch" class="row-title">${esc(t("searchLabel"))}</label><div class="row-meta">${esc(t("searchDesc"))}</div></div>
                <select id="sSearch" class="select-input">
                  <option value="google" ${s.search_engine === "google" ? "selected" : ""}>Google</option>
                  <option value="duckduckgo" ${s.search_engine === "duckduckgo" ? "selected" : ""}>DuckDuckGo</option>
                  <option value="bing" ${s.search_engine === "bing" ? "selected" : ""}>Bing</option>
                  <option value="brave" ${s.search_engine === "brave" ? "selected" : ""}>Brave Search</option>
                  <option value="startpage" ${s.search_engine === "startpage" ? "selected" : ""}>Startpage</option>
                  <option value="custom" ${s.search_engine === "custom" ? "selected" : ""}>${esc(t("searchEngineCustom"))}</option>
                </select>
              </div>
              <div id="customSearchRow" class="row-item" data-setting-item style="${s.search_engine === "custom" ? "" : "display:none;"}">
                <div><label for="sCustomSearchUrl" class="row-title">${esc(t("customSearchUrlLabel"))}</label><div class="row-meta">${esc(t("customSearchUrlDesc"))}</div></div>
                <input id="sCustomSearchUrl" class="text-input" value="${esc(s.custom_search_url || "")}" placeholder="https://kagi.com/search?q=%s" style="width:280px;" />
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sHome" class="row-title">${esc(t("homeLabel"))}</label></div>
                <input id="sHome" class="text-input" value="${esc(s.home_url)}" style="width:260px;" />
              </div>
              <div class="row-item" data-setting-item>
                <div style="min-width:0;flex:1;">
                  <div class="row-title">${esc(t("downloadDirLabel"))}</div>
                  <div id="sDownloadDir" class="perm-file-path" style="margin-top:4px;">${esc(s.download_dir || t("downloadDirDefault"))}</div>
                </div>
                <button id="btnPickDownloadDir" type="button" class="btn">${ICONS.folder}<span>${esc(t("downloadDirPickBtn"))}</span></button>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sAskWhereToSave" class="row-title">${esc(t("askWhereToSaveLabel"))}</label><div class="row-meta">${esc(t("askWhereToSaveDesc"))}</div></div>
                <span class="switch"><input id="sAskWhereToSave" type="checkbox" ${s.ask_where_to_save ? "checked" : ""}/><span class="slider"></span></span>
              </div>
              <div class="card" data-setting-item style="margin-top:12px;">
                <div class="row-title">${esc(t("kwSearchTitle"))}</div>
                <div class="row-meta" style="margin:3px 0 10px;">${esc(t("kwSearchSub"))}</div>
                <div class="kw-chip-grid">
                  ${kwItems.map((k) => `<div class="kw-chip"><kbd class="kbd-pill">${esc(k.key)}</kbd><span>${esc(k.target)}</span></div>`).join("")}
                </div>
              </div>
              <div class="row-item" data-setting-item style="margin-top:10px;">
                <div>
                  <div class="row-title">${esc(t("defaultBrowserTitle"))}</div>
                  <div class="row-meta">${esc(t("defaultBrowserSub"))}</div>
                </div>
                <div style="display:flex;align-items:center;gap:10px;flex-wrap:wrap;">
                  <span class="badge">${esc(data.is_default_browser_registered ? t("defaultBrowserRegistered") : t("defaultBrowserNotRegistered"))}</span>
                  <button id="btnRegDefault" type="button" class="btn">${esc(t("setDefaultBrowser"))}</button>
                </div>
              </div>
            </section>

            <!-- 2. Appearance -->
            <section class="settings-pane ${activeSettingsTab === "appearance" ? "active" : ""}" data-settings-pane="appearance" role="tabpanel">
              <div class="row-item" data-setting-item>
                <div><label for="sTheme" class="row-title">${esc(t("themeLabel"))}</label><div class="row-meta">${esc(t("themeDesc"))}</div></div>
                <select id="sTheme" class="select-input">
                  <option value="dark" ${liveSelectedTheme === "dark" ? "selected" : ""}>${esc(t("themeDark"))}</option>
                  <option value="light" ${liveSelectedTheme === "light" ? "selected" : ""}>${esc(t("themeLight"))}</option>
                </select>
              </div>
              <div class="personalize-card" data-setting-item>
                <div class="personalize-head">
                  <div>
                    <div class="row-title">${esc(t("personalizationTitle"))}</div>
                    <div class="row-meta">${esc(t("personalizationSub"))}</div>
                  </div>
                </div>
                <div class="personalize-block">
                  <div class="personalize-label">${esc(t("themeModeLabel"))}</div>
                  <div class="row-meta">${esc(t("themeModeDesc"))}</div>
                  <div class="theme-cards">
                    <button type="button" class="theme-card theme-card-dark ${liveSelectedTheme === "dark" ? "active" : ""}" data-theme-pick="dark" aria-pressed="${liveSelectedTheme === "dark" ? "true" : "false"}">
                      <span class="theme-preview theme-preview-dark" aria-hidden="true"><span></span><span></span></span>
                      <span class="theme-card-meta">
                        <strong>${esc(t("themeDark"))}</strong>
                        <span>${esc(t("themeDarkDesc"))}</span>
                      </span>
                    </button>
                    <button type="button" class="theme-card theme-card-light ${liveSelectedTheme === "light" ? "active" : ""}" data-theme-pick="light" aria-pressed="${liveSelectedTheme === "light" ? "true" : "false"}">
                      <span class="theme-preview theme-preview-light" aria-hidden="true"><span></span><span></span></span>
                      <span class="theme-card-meta">
                        <strong>${esc(t("themeLight"))}</strong>
                        <span>${esc(t("themeLightDesc"))}</span>
                      </span>
                    </button>
                  </div>
                </div>
                <div class="personalize-block">
                  <div class="personalize-label">${esc(t("accentColorLabel"))}</div>
                  <div class="row-meta">${esc(t("accentColorDesc"))}</div>
                  <div class="swatch-group-title">${esc(t("accentSolidLabel"))}</div>
                  <div class="swatch-grid">
                    ${solidAccents.map((a) => `
                      <button type="button" class="swatch-btn ${liveSelectedAccent === a.id ? "active" : ""}" data-accent-pick="${esc(a.id)}" aria-pressed="${liveSelectedAccent === a.id ? "true" : "false"}" title="${esc(t(a.nameKey))}">
                        <span class="swatch-dot" style="background:${esc(a.stops[0])};" aria-hidden="true"></span>
                        <span class="swatch-name">${esc(t(a.nameKey))}</span>
                      </button>
                    `).join("")}
                  </div>
                  <div class="swatch-group-title">${esc(t("accentGradientLabel"))}</div>
                  <div class="swatch-grid">
                    ${gradAccents.map((a) => `
                      <button type="button" class="swatch-btn ${liveSelectedAccent === a.id ? "active" : ""}" data-accent-pick="${esc(a.id)}" aria-pressed="${liveSelectedAccent === a.id ? "true" : "false"}" title="${esc(t(a.nameKey))}">
                        <span class="swatch-dot" style="background:linear-gradient(135deg, ${esc(a.stops.join(", "))});" aria-hidden="true"></span>
                        <span class="swatch-name">${esc(t(a.nameKey))}</span>
                      </button>
                    `).join("")}
                  </div>
                </div>
                <div class="personalize-block">
                  <div class="personalize-label">${esc(t("ntWallpaperTitle"))}</div>
                  <div class="row-meta">${esc(t("ntWallpaperDesc"))}</div>
                  <div class="wallpaper-grid">
                    ${wallpapersCatalog.map((w) => `
                      <button type="button" class="wallpaper-card ${liveSelectedWallpaper === w.id ? "active" : ""}" data-wallpaper-pick="${esc(w.id)}" aria-pressed="${liveSelectedWallpaper === w.id ? "true" : "false"}">
                        <span class="wallpaper-thumb" style="background:${esc(liveSelectedTheme === "light" ? w.swatchLight : w.swatchDark)};" aria-hidden="true"></span>
                        <span class="wallpaper-name">${esc(t(w.nameKey))}</span>
                      </button>
                    `).join("")}
                  </div>
                  <div class="wallpaper-custom-row">
                    <button id="btnPickWallpaper" type="button" class="btn">${ICONS.image}<span>${esc(t("ntWallpaperCustomBtn"))}</span></button>
                    ${hasCustomWallpaper ? `<span class="badge badge-ok">${esc(t("ntWallpaperCustomActive"))}</span><button id="btnClearWallpaper" type="button" class="btn">${esc(t("ntWallpaperClearBtn"))}</button>` : ""}
                  </div>
                </div>
              </div>
              <div class="row-item" data-setting-item>
                <label for="sBmBar" class="row-title">${esc(t("bmBarLabel"))}</label>
                <div style="display:flex;align-items:center;gap:10px;">
                  <button id="btnManageBookmarks" type="button" class="btn-sm">${esc(t("bmManageFromSettings"))}</button>
                  <span class="switch"><input id="sBmBar" type="checkbox" ${s.show_bookmarks_bar ? "checked" : ""}/><span class="slider"></span></span>
                </div>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sAutoHideTop" class="row-title">${esc(t("autoHideTopLabel"))}</label><div class="row-meta">${esc(t("autoHideTopDesc"))}</div></div>
                <span class="switch"><input id="sAutoHideTop" type="checkbox" ${s.auto_hide_top_bar !== false ? "checked" : ""}/><span class="slider"></span></span>
              </div>
            </section>

            <!-- 3. Tabs & Media -->
            <section class="settings-pane ${activeSettingsTab === "tabs_media" ? "active" : ""}" data-settings-pane="tabs_media" role="tabpanel">
              <div class="row-item" data-setting-item>
                <label for="sRestore" class="row-title">${esc(t("restoreLabel"))}</label>
                <span class="switch"><input id="sRestore" type="checkbox" ${s.restore_session ? "checked" : ""}/><span class="slider"></span></span>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sSleep" class="row-title">${esc(t("sleepLabel"))}</label><div class="row-meta">${esc(t("sleepDesc"))}</div></div>
                <input id="sSleep" type="number" min="0" max="240" class="text-input" value="${s.tab_sleep_minutes}" style="width:100px;" />
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sMemoryLimit" class="row-title">${esc(t("memLimitLabel"))}</label><div class="row-meta">${esc(t("memLimitDesc"))}</div></div>
                <select id="sMemoryLimit" class="select-input">
                  <option value="0" ${currentMemLimit === 0 ? "selected" : ""}>${esc(t("memLimitOffOpt"))}</option>
                  ${memPresets.map((mb) => `<option value="${mb}" ${currentMemLimit === mb ? "selected" : ""}>${mb} MB</option>`).join("")}
                  ${currentMemLimit > 0 && !memPresets.includes(currentMemLimit) ? `<option value="${currentMemLimit}" selected>${currentMemLimit} MB</option>` : ""}
                </select>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sShowMemoryMeter" class="row-title">${esc(t("memShowMeterLabel"))}</label><div class="row-meta">${esc(t("memShowMeterDesc"))}</div></div>
                <span class="switch"><input id="sShowMemoryMeter" type="checkbox" ${s.show_memory_meter !== false ? "checked" : ""}/><span class="slider"></span></span>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sAutoPip" class="row-title">${esc(t("autoPipLabel"))}</label><div class="row-meta">${esc(t("autoPipDesc"))}</div></div>
                <span class="switch"><input id="sAutoPip" type="checkbox" ${s.auto_pip_on_tab_switch ? "checked" : ""}/><span class="slider"></span></span>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sHoverPip" class="row-title">${esc(t("hoverPipLabel"))}</label><div class="row-meta">${esc(t("hoverPipDesc"))}</div></div>
                <span class="switch"><input id="sHoverPip" type="checkbox" ${s.hover_miniplayer_btn !== false ? "checked" : ""}/><span class="slider"></span></span>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sMpPauseClose" class="row-title">${esc(t("mpPauseOnCloseLabel"))}</label><div class="row-meta">${esc(t("mpPauseOnCloseDesc"))}</div></div>
                <span class="switch"><input id="sMpPauseClose" type="checkbox" ${s.miniplayer_pause_on_close !== false ? "checked" : ""}/><span class="slider"></span></span>
              </div>
            </section>

            <!-- 4. AdBlock & Security -->
            <section class="settings-pane ${activeSettingsTab === "security" ? "active" : ""}" data-settings-pane="security" role="tabpanel">
              <div class="row-item" data-setting-item>
                <label for="sAb" class="row-title">${esc(t("abEnableLabel"))}</label>
                <span class="switch"><input id="sAb" type="checkbox" ${s.adblock_enabled ? "checked" : ""}/><span class="slider"></span></span>
              </div>
              <div class="row-item" data-setting-item>
                <label for="sBlockTrackers" class="row-title">${esc(t("blockTrackersLabel"))}</label>
                <span class="switch"><input id="sBlockTrackers" type="checkbox" ${s.block_trackers !== false ? "checked" : ""}/><span class="slider"></span></span>
              </div>
              <div class="row-item" data-setting-item>
                <label for="sCosmetic" class="row-title">${esc(t("cosmeticLabel"))}</label>
                <span class="switch"><input id="sCosmetic" type="checkbox" ${s.cosmetic_filtering ? "checked" : ""}/><span class="slider"></span></span>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sCookieBanner" class="row-title">${esc(t("cookieBannerLabel"))}</label><div class="row-meta">${esc(t("cookieBannerDesc"))}</div></div>
                <span class="switch"><input id="sCookieBanner" type="checkbox" ${s.block_cookie_banners !== false ? "checked" : ""}/><span class="slider"></span></span>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sAutoCleanUrl" class="row-title">${esc(t("autoCleanUrlsLabel"))}</label><div class="row-meta">${esc(t("autoCleanUrlsDesc"))}</div></div>
                <span class="switch"><input id="sAutoCleanUrl" type="checkbox" ${autoCleanChecked ? "checked" : ""}/><span class="slider"></span></span>
              </div>
              <div class="row-item" data-setting-item>
                <label for="sAutoUpd" class="row-title">${esc(t("autoUpdateLabel"))}</label>
                <span class="switch"><input id="sAutoUpd" type="checkbox" ${s.auto_update_lists ? "checked" : ""}/><span class="slider"></span></span>
              </div>

              <div class="card" data-setting-item style="display:flex;flex-direction:column;gap:12px;margin:12px 0;">
                <div style="display:flex;align-items:flex-start;justify-content:space-between;gap:12px;flex-wrap:wrap;">
                  <div>
                    <div class="row-title" style="display:flex;align-items:center;gap:7px;">${ICONS.dns}<span>${esc(t("dohTitle"))}</span></div>
                    <div class="row-meta">${esc(t("dohSub"))}</div>
                  </div>
                  <span id="dohModeBadge" class="badge">${esc(t("dohMode" + selectedDohMode.charAt(0).toUpperCase() + selectedDohMode.slice(1)))}</span>
                </div>
                <div class="doh-modes" role="radiogroup" aria-label="${esc(t("dohTitle"))}">
                  ${[
                    { id: "off", titleKey: "dohModeOff", descKey: "dohModeOffDesc" },
                    { id: "default", titleKey: "dohModeDefault", descKey: "dohModeDefaultDesc" },
                    { id: "increased", titleKey: "dohModeIncreased", descKey: "dohModeIncreasedDesc" },
                    { id: "max", titleKey: "dohModeMax", descKey: "dohModeMaxDesc" },
                  ].map((m) => `
                    <button type="button" class="doh-mode-card ${selectedDohMode === m.id ? "active" : ""}" data-doh-mode="${m.id}" role="radio" aria-checked="${selectedDohMode === m.id ? "true" : "false"}">
                      <strong>${esc(t(m.titleKey))}</strong>
                      <span>${esc(t(m.descKey))}</span>
                    </button>
                  `).join("")}
                </div>
                <div class="row-item" style="border-bottom:none;padding:4px 0;">
                  <label for="sDohProvider" class="row-title">${esc(t("dohProviderLabel"))}</label>
                  <select id="sDohProvider" class="select-input" ${selectedDohMode === "off" ? "disabled" : ""}>
                    <option value="cloudflare" ${selectedDohProvider === "cloudflare" ? "selected" : ""}>${esc(t("dohProviderCloudflare"))}</option>
                    <option value="quad9" ${selectedDohProvider === "quad9" ? "selected" : ""}>${esc(t("dohProviderQuad9"))}</option>
                    <option value="nextdns" ${selectedDohProvider === "nextdns" ? "selected" : ""}>${esc(t("dohProviderNextdns"))}</option>
                    <option value="adguard" ${selectedDohProvider === "adguard" ? "selected" : ""}>${esc(t("dohProviderAdguard"))}</option>
                    <option value="google" ${selectedDohProvider === "google" ? "selected" : ""}>${esc(t("dohProviderGoogle"))}</option>
                    <option value="mullvad" ${selectedDohProvider === "mullvad" ? "selected" : ""}>${esc(t("dohProviderMullvad"))}</option>
                    <option value="custom" ${selectedDohProvider === "custom" ? "selected" : ""}>${esc(t("dohProviderCustom"))}</option>
                  </select>
                </div>
                <div id="dohCustomRow" class="row-item" style="border-bottom:none;padding:0;${selectedDohMode !== "off" && (selectedDohProvider === "custom" || selectedDohProvider === "nextdns") ? "" : "display:none;"}">
                  <div>
                    <label for="sDohCustomUrl" class="row-title">${esc(t("dohCustomUrlLabel"))}</label>
                    <div class="row-meta">${esc(t("dohCustomUrlHint"))}</div>
                  </div>
                  <input id="sDohCustomUrl" type="url" class="text-input" value="${esc(dohCustomUrl)}" placeholder="${esc(t("dohCustomUrlPlaceholder"))}" style="width:280px;" />
                </div>
                <div class="doh-endpoint-preview">
                  <span class="row-meta">${esc(t("dohActiveEndpoint"))}:</span>
                  <code id="dohEndpointPreview">${esc(resolveDohPreview(selectedDohMode, selectedDohProvider, dohCustomUrl))}</code>
                </div>
              </div>

              <div class="row-item" data-setting-item>
                <div><label for="sHttpsOnly" class="row-title">${esc(t("httpsOnlyLabel"))}</label><div class="row-meta">${esc(t("httpsOnlyDesc"))}</div></div>
                <span class="switch"><input id="sHttpsOnly" type="checkbox" ${s.https_only_mode !== false ? "checked" : ""}/><span class="slider"></span></span>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sPhishing" class="row-title">${esc(t("phishingLabel"))}</label><div class="row-meta">${esc(t("phishingDesc"))}</div></div>
                <span class="switch"><input id="sPhishing" type="checkbox" ${s.phishing_protection !== false ? "checked" : ""}/><span class="slider"></span></span>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sDownloadGuard" class="row-title">${esc(t("downloadGuardLabel"))}</label><div class="row-meta">${esc(t("downloadGuardDesc"))}</div></div>
                <span class="switch"><input id="sDownloadGuard" type="checkbox" ${s.download_guard_enabled !== false ? "checked" : ""}/><span class="slider"></span></span>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sPopupBlocker" class="row-title">${esc(t("popupBlockerLabel"))}</label><div class="row-meta">${esc(t("popupBlockerDesc"))}</div></div>
                <span class="switch"><input id="sPopupBlocker" type="checkbox" ${s.popup_blocker_enabled !== false ? "checked" : ""}/><span class="slider"></span></span>
              </div>
            </section>

            <!-- 5. Privacy & Passwords -->
            <section class="settings-pane ${activeSettingsTab === "privacy" ? "active" : ""}" data-settings-pane="privacy" role="tabpanel">
              <div class="row-item" data-setting-item>
                <div><label for="sTrackingPrev" class="row-title">${esc(t("trackingPrevLabel"))}</label><div class="row-meta">${esc(t("trackingPrevDesc"))}</div></div>
                <select id="sTrackingPrev" class="select-input">
                  <option value="off" ${s.tracking_prevention === "off" ? "selected" : ""}>${esc(t("tpOff"))}</option>
                  <option value="basic" ${s.tracking_prevention === "basic" ? "selected" : ""}>${esc(t("tpBasic"))}</option>
                  <option value="balanced" ${(s.tracking_prevention || "balanced") === "balanced" ? "selected" : ""}>${esc(t("tpBalanced"))}</option>
                  <option value="strict" ${s.tracking_prevention === "strict" ? "selected" : ""}>${esc(t("tpStrict"))}</option>
                </select>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sGpc" class="row-title">${esc(t("gpcLabel"))}</label><div class="row-meta">${esc(t("gpcDesc"))}</div></div>
                <span class="switch"><input id="sGpc" type="checkbox" ${s.gpc_enabled !== false ? "checked" : ""}/><span class="slider"></span></span>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sAntiFp" class="row-title">${esc(t("antiFpLabel"))}</label><div class="row-meta">${esc(t("antiFpDesc"))}</div></div>
                <select id="sAntiFp" class="select-input">
                  <option value="off" ${s.anti_fingerprint === "off" ? "selected" : ""}>${esc(t("afpOff"))}</option>
                  <option value="standard" ${(s.anti_fingerprint || "standard") === "standard" ? "selected" : ""}>${esc(t("afpStandard"))}</option>
                  <option value="strict" ${s.anti_fingerprint === "strict" ? "selected" : ""}>${esc(t("afpStrict"))}</option>
                </select>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sWebRtc" class="row-title">${esc(t("webrtcLabel"))}</label><div class="row-meta">${esc(t("webrtcDesc"))}</div></div>
                <span class="switch"><input id="sWebRtc" type="checkbox" ${s.webrtc_ip_protection ? "checked" : ""}/><span class="slider"></span></span>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sAutofill" class="row-title">${esc(t("autofillLabel"))}</label><div class="row-meta">${esc(t("autofillDesc"))}</div></div>
                <span class="switch"><input id="sAutofill" type="checkbox" ${s.autofill_enabled !== false ? "checked" : ""}/><span class="slider"></span></span>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sPasswordSave" class="row-title">${esc(t("passwordSaveLabel"))}</label><div class="row-meta">${esc(t("passwordSaveDesc"))}</div></div>
                <div style="display:flex;align-items:center;gap:10px;">
                  <button id="btnManagePasswords" type="button" class="btn-sm">${esc(t("pwManageFromSettings"))}</button>
                  <span class="switch"><input id="sPasswordSave" type="checkbox" ${s.password_autosave_enabled !== false ? "checked" : ""}/><span class="slider"></span></span>
                </div>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sClearOnExit" class="row-title">${esc(t("clearOnExitLabel"))}</label><div class="row-meta">${esc(t("clearOnExitDesc"))}</div></div>
                <span class="switch"><input id="sClearOnExit" type="checkbox" ${s.clear_on_exit ? "checked" : ""}/><span class="slider"></span></span>
              </div>
              <div class="row-item" data-setting-item>
                <div><label for="sPinStartup" class="row-title">${esc(t("pinStartupLabel"))}</label><div class="row-meta">${esc(t("pinStartupDesc"))}</div></div>
                <span class="switch"><input id="sPinStartup" type="checkbox" ${s.pin_lock_on_startup && hasPin ? "checked" : ""} ${hasPin ? "" : "disabled"}/><span class="slider"></span></span>
              </div>

              <div class="card" data-setting-item style="display:flex;flex-direction:column;gap:10px;margin-top:12px;">
                <div class="section-heading" style="margin-bottom:0;">
                  <span style="display:inline-flex;align-items:center;gap:8px;">${ICONS.key}<span>${esc(t("pinLockTitle"))}</span></span>
                  <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;">
                    <span class="badge ${data.vault_status?.tpm_backed || data.vault_status?.pin_protected ? "badge-ok" : "badge-info"}">${esc(t(({
                      pin_tpm_dpapi: "pwProtPinTpm",
                      pin_dpapi: "pwProtPinDpapi",
                      tpm_dpapi: "pwProtTpmDpapi",
                      dpapi: "pwProtDpapi",
                    })[data.vault_status?.protection] || "pwProtDpapi"))}</span>
                    <span class="badge ${hasPin ? "badge-ok" : ""}">${esc(t(hasPin ? "pinStatusEnabled" : "pinStatusDisabled"))}</span>
                  </div>
                </div>
                <div class="row-meta">${esc(t("pinLockSub"))}</div>
                ${hasPin ? `
                  <div style="display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap;">
                    <label for="pinCurrent" class="row-title">${esc(t("pinCurrentLabel"))}</label>
                    <input id="pinCurrent" type="password" maxlength="64" autocomplete="off" class="text-input" placeholder="${esc(t("pinPlaceholder"))}" style="width:200px;" />
                  </div>
                ` : ""}
                <div style="display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap;">
                  <label for="pinNew" class="row-title">${esc(t("pinNewLabel"))}</label>
                  <input id="pinNew" type="password" maxlength="64" autocomplete="off" class="text-input" placeholder="${esc(t("pinPlaceholder"))}" style="width:200px;" />
                </div>
                <div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center;">
                  <button id="btnSavePin" type="button" class="btn btn-primary">${esc(t(hasPin ? "pinChangeBtn" : "pinSetBtn"))}</button>
                  ${hasPin ? `<button id="btnLockNow" type="button" class="btn">${ICONS.lock}<span>${esc(t("lockNowBtn"))}</span></button>` : ""}
                  ${hasPin ? `<button id="btnRemovePin" type="button" class="btn btn-danger">${esc(t("pinRemoveBtn"))}</button>` : ""}
                </div>
                <div class="row-meta">${esc(t("pinLocalNote"))}</div>
              </div>

              <div class="card" data-setting-item style="display:flex;flex-direction:column;gap:8px;margin-top:12px;">
                <div class="section-heading" style="margin-bottom:2px;">
                  <span>${esc(t("clearDataTitle"))}</span>
                  <span class="row-meta">${esc(t("clearDataSub"))}</span>
                </div>
                <label class="clear-opt"><input id="cdHist" type="checkbox" checked /><span>${esc(t("clearHistoryOpt"))}</span></label>
                <label class="clear-opt"><input id="cdDl" type="checkbox" /><span>${esc(t("clearDownloadsOpt"))}</span></label>
                <label class="clear-opt"><input id="cdCookies" type="checkbox" /><span>${esc(t("clearCookiesOpt"))}</span></label>
                <label class="clear-opt"><input id="cdCache" type="checkbox" checked /><span>${esc(t("clearCacheOpt"))}</span></label>
                <label class="clear-opt"><input id="cdSite" type="checkbox" /><span>${esc(t("clearSiteDataOpt"))}</span></label>
                <div style="margin-top:6px;display:flex;gap:8px;flex-wrap:wrap;">
                  <button id="btnClearData" type="button" class="btn btn-danger">${esc(t("clearDataBtn"))}</button>
                  <button id="btnBurnSession" type="button" class="btn btn-danger">${ICONS.flame}<span>${esc(t("burnSessionBtn"))}</span></button>
                </div>
                <div class="row-meta">${esc(t("burnSessionSub"))}</div>
              </div>
            </section>

            <!-- 6. Sync & Import -->
            <section class="settings-pane ${activeSettingsTab === "sync" ? "active" : ""}" data-settings-pane="sync" role="tabpanel">
              <div class="card" data-setting-item style="display:flex;flex-direction:column;gap:10px;margin-bottom:12px;">
                <div class="section-heading" style="margin-bottom:0;">
                  <span>${esc(t("syncTitle"))}</span>
                  <span class="badge ${data.has_sync_passphrase ? "badge-ok" : ""}">${esc(t(data.has_sync_passphrase ? "syncPassSaved" : "syncPassNotSet"))}</span>
                </div>
                <div class="row-meta" style="white-space:normal;">${esc(t("syncSub"))}</div>
                <div style="display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap;">
                  <div style="min-width:0;flex:1;">
                    <div class="row-title">${esc(t("syncFolderLabel"))}</div>
                    <div id="sSyncFolder" class="perm-file-path" style="margin-top:4px;">${esc(s.sync_folder_path || t("syncFolderEmpty"))}</div>
                  </div>
                  <button id="btnPickSyncFolder" type="button" class="btn">${ICONS.folder}<span>${esc(t("syncPickFolderBtn"))}</span></button>
                </div>
                <div style="display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap;">
                  <label for="syncPassInput" class="row-title">${esc(t("syncPassphraseLabel"))}</label>
                  <div style="display:flex;gap:6px;flex-wrap:wrap;align-items:center;">
                    <input id="syncPassInput" type="password" autocomplete="off" class="text-input" placeholder="${esc(t("syncPassphrasePlaceholder"))}" style="width:220px;" />
                    <button id="btnSaveSyncPass" type="button" class="btn btn-primary">${esc(t("syncSavePassBtn"))}</button>
                    ${data.has_sync_passphrase ? `<button id="btnClearSyncPass" type="button" class="btn btn-danger">${esc(t("syncClearPassBtn"))}</button>` : ""}
                  </div>
                </div>
                <div class="row-item" style="border-bottom:none;padding:4px 0 0;">
                  <div><label for="sSyncAuto" class="row-title">${esc(t("syncAutoLabel"))}</label><div class="row-meta">${esc(t("syncAutoDesc"))}</div></div>
                  <span class="switch"><input id="sSyncAuto" type="checkbox" ${s.sync_auto_enabled ? "checked" : ""}/><span class="slider"></span></span>
                </div>
                <div style="display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap;">
                  <div class="row-meta">${esc(t("syncLastAt"))}: <strong id="sSyncLastAt">${esc(s.last_sync_at ? fmtDate(s.last_sync_at) : t("syncNever"))}</strong></div>
                  <button id="btnSyncNow" type="button" class="btn btn-primary">${ICONS.reload}<span>${esc(t("syncNowBtn"))}</span></button>
                </div>
              </div>

              <div class="card" data-setting-item style="display:flex;flex-direction:column;gap:10px;">
                <div class="section-heading" style="margin-bottom:0;">
                  <span>${esc(t("migrateTitle"))}</span>
                  <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
                    <span class="badge">${esc(t("migrateDetectedCount", { n: (data.detected_browsers || []).length }))}</span>
                    <button id="btnRescanBrowsers" type="button" class="btn-sm">${esc(t("migrateRescanBtn"))}</button>
                  </div>
                </div>
                <div class="row-meta">${esc(t("migrateSub"))}</div>
                ${(data.detected_browsers || []).length === 0
                  ? `<div style="display:flex;flex-direction:column;gap:8px;">
                      <div class="row-meta">${esc(t("migrateNoBrowsers"))}</div>
                      <div><button id="btnMigratePasswords" type="button" class="btn">${ICONS.key}<span>${esc(t("migratePasswordsBtn"))}</span></button></div>
                    </div>`
                  : `
                    <div style="display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap;">
                      <label for="migBrowser" class="row-title">${esc(t("migrateSourceLabel"))}</label>
                      <select id="migBrowser" class="select-input">
                        ${(data.detected_browsers || []).map((b) => `<option value="${esc(b.id)}">${esc(b.name)}</option>`).join("")}
                      </select>
                    </div>
                    <label class="clear-opt"><input id="migBm" type="checkbox" checked /><span>${esc(t("migrateBookmarksOpt"))}</span></label>
                    <label class="clear-opt"><input id="migHist" type="checkbox" checked /><span>${esc(t("migrateHistoryOpt"))}</span></label>
                    <div id="migLocatedFiles" class="mig-files-box"></div>
                    <div style="display:flex;gap:8px;flex-wrap:wrap;">
                      <button id="btnMigrateNow" type="button" class="btn btn-primary">${ICONS.importIcon}<span>${esc(t("migrateBtn"))}</span></button>
                      <button id="btnMigratePasswords" type="button" class="btn">${ICONS.key}<span>${esc(t("migratePasswordsBtn"))}</span></button>
                    </div>
                  `}
              </div>
            </section>

            <!-- 7. Updates & Shortcuts -->
            <section class="settings-pane ${activeSettingsTab === "updates" ? "active" : ""}" data-settings-pane="updates" role="tabpanel">
              <div class="card" data-setting-item style="display:flex;flex-direction:column;gap:10px;margin-bottom:12px;">
                <div class="section-heading" style="margin-bottom:0;">
                  <span>${esc(t("updatesTitle"))}</span>
                  <span class="badge">v${esc(appVersion)}</span>
                </div>
                <div class="row-meta">${esc(t("aboutBrowserName"))} &mdash; ${esc(t("updatesSub"))}</div>
                <div style="display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap;">
                  <div style="min-width:0;flex:1;">
                    <div class="row-title">${esc(t("currentVersion"))}: v${esc(appVersion)}${latestVer ? ` &rarr; ${esc(t("latestVersion"))}: v${esc(latestVer)}` : ""}</div>
                    <div class="row-meta" style="margin-top:2px;white-space:normal;">${esc(updMsg || updMeta.label)}</div>
                  </div>
                  <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
                    <span class="badge ${updMeta.cls}">${esc(updMeta.label)}</span>
                    <button id="btnCheckUpdates" type="button" class="btn" ${isUpdBusy ? "disabled" : ""}>${ICONS.reload}<span>${esc(t("checkUpdates"))}</span></button>
                    ${updState === "ready"
                      ? `<button id="btnApplyUpdate" type="button" class="btn btn-primary">${ICONS.download}<span>${esc(t("restartToUpdate"))}</span></button>`
                      : canInstall ? `<button id="btnInstallUpdate" type="button" class="btn btn-primary" ${isUpdBusy ? "disabled" : ""}>${ICONS.download}<span>${esc(t("downloadInstallUpdate"))}</span></button>` : ""}
                  </div>
                </div>
                <div class="row-item" style="border-bottom:none;padding:6px 0 0;">
                  <div><label for="sAutoUpdateApp" class="row-title">${esc(t("autoUpdateAppLabel"))}</label><div class="row-meta">${esc(t("autoUpdateAppDesc"))}</div></div>
                  <span class="switch"><input id="sAutoUpdateApp" type="checkbox" ${s.auto_update_app !== false ? "checked" : ""}/><span class="slider"></span></span>
                </div>
                ${releaseNotes ? `
                  <div class="update-notes-box">
                    <div class="row-meta" style="font-weight:600;margin-bottom:4px;">${esc(t("releaseNotes"))}</div>
                    <div class="update-notes-text">${esc(releaseNotes)}</div>
                  </div>
                ` : ""}
              </div>

              <div class="card" data-setting-item>
                <div class="section-heading" style="margin-bottom:4px;">
                  <span>${esc(t("shortcutsTitle"))}</span>
                </div>
                <div class="row-meta" style="margin-bottom:12px;">${esc(t("shortcutsSub"))}</div>
                <div class="shortcuts-grid">
                  ${shortcutGroups.map((g) => `
                    <div class="shortcut-group-card">
                      <div class="shortcut-group-title">${esc(g.title)}</div>
                      <div class="shortcut-rows">
                        ${g.rows.map(([desc, keys]) => `
                          <div class="shortcut-row">
                            <span>${esc(desc)}</span>
                            <kbd class="kbd-pill">${esc(keys)}</kbd>
                          </div>
                        `).join("")}
                      </div>
                    </div>
                  `).join("")}
                </div>
              </div>
            </section>
          </form>

          <!-- Bookmarks Manager Tab (outside #settingsForm to avoid nested forms) -->
          <section class="settings-pane ${activeSettingsTab === "bookmarks" ? "active" : ""}" data-settings-pane="bookmarks" role="tabpanel">
            <div id="settingsBookmarksMount"></div>
          </section>
        </div>
      </div>
    </main>
  `;

  const searchInput = document.getElementById("settingsSearchInput");
  const paneHeading = document.getElementById("settingsPaneHeading");
  const emptyBox = document.getElementById("settingsSearchEmpty");
  const navButtons = Array.from(root.querySelectorAll("[data-settings-tab]"));
  const panes = Array.from(root.querySelectorAll("[data-settings-pane]"));

  const saveBtn = document.getElementById("btnSave");
  const unsavedBadgeEl = document.getElementById("settingsUnsavedBadge");

  const syncSettingsView = () => {
    const q = settingsSearchQuery.trim().toLowerCase();
    let totalVisible = 0;
    panes.forEach((pane) => {
      const paneId = pane.dataset.settingsPane;
      const items = Array.from(pane.querySelectorAll("[data-setting-item]"));
      if (!q) {
        items.forEach((it) => it.classList.remove("settings-search-hidden"));
        pane.classList.toggle("active", paneId === activeSettingsTab);
        pane.classList.remove("search-active");
      } else {
        let paneVisible = 0;
        items.forEach((it) => {
          const isConditionallyHidden = it.hidden || it.style.display === "none";
          const hit = !isConditionallyHidden && (it.textContent || "").toLowerCase().includes(q);
          it.classList.toggle("settings-search-hidden", !hit);
          if (hit) paneVisible++;
        });
        totalVisible += paneVisible;
        pane.classList.remove("active");
        pane.classList.toggle("search-active", paneVisible > 0);
      }
    });
    navButtons.forEach((btn) => {
      const isActive = !q && btn.dataset.settingsTab === activeSettingsTab;
      btn.classList.toggle("active", isActive);
      btn.setAttribute("aria-selected", isActive ? "true" : "false");
    });
    if (paneHeading) {
      const activeMeta = tabsMeta.find((x) => x.id === activeSettingsTab);
      paneHeading.textContent = q ? t("stAllSearchResults") : (activeMeta ? activeMeta.label : t("stTabGeneral"));
    }
    if (saveBtn) {
      saveBtn.hidden = !q && activeSettingsTab === "bookmarks";
    }
    if (unsavedBadgeEl && !q && activeSettingsTab === "bookmarks") {
      unsavedBadgeEl.hidden = true;
    }
    if (emptyBox) {
      emptyBox.hidden = !q || totalVisible > 0;
    }
  };

  renderBookmarksWorkspace(document.getElementById("settingsBookmarksMount"), data, { embedded: true });

  const switchToSettingsTab = (tabId) => {
    activeSettingsTab = tabId;
    if (settingsSearchQuery) {
      settingsSearchQuery = "";
      if (searchInput) searchInput.value = "";
    }
    try {
      history.replaceState(null, "", `#${activeSettingsTab}`);
    } catch {}
    syncSettingsView();
  };

  navButtons.forEach((btn) => {
    btn.addEventListener("click", () => switchToSettingsTab(btn.dataset.settingsTab || "general"));
  });

  searchInput?.addEventListener("input", () => {
    settingsSearchQuery = searchInput.value;
    syncSettingsView();
  });

  syncSettingsView();

  const unsavedBadge = document.getElementById("settingsUnsavedBadge");
  const valErrEl = document.getElementById("settingsValidationErr");
  const markUnsaved = () => {
    isSettingsDirty = true;
    if (unsavedBadge) unsavedBadge.hidden = false;
  };
  const isFormSettingControl = (target) => {
    if (!target || !target.id) return false;
    const id = String(target.id);
    return id !== "settingsSearchInput"
      && id !== "sTheme"
      && !id.startsWith("cd")
      && !id.startsWith("mig")
      && !id.startsWith("pin")
      && id !== "syncPassInput";
  };
  const settingsFormEl = document.getElementById("settingsForm");
  settingsFormEl?.addEventListener("change", (e) => {
    if (isFormSettingControl(e.target)) markUnsaved();
  });
  settingsFormEl?.addEventListener("input", (e) => {
    if (isFormSettingControl(e.target)) markUnsaved();
  });

  const searchEngineEl = document.getElementById("sSearch");
  const customSearchRow = document.getElementById("customSearchRow");
  searchEngineEl?.addEventListener("change", () => {
    if (customSearchRow) customSearchRow.style.display = searchEngineEl.value === "custom" ? "" : "none";
    if (settingsSearchQuery.trim()) syncSettingsView();
  });
  document.getElementById("btnPickDownloadDir")?.addEventListener("click", () => send("PickDownloadFolder"));

  ["pinCurrent", "pinNew"].forEach((id) => {
    document.getElementById(id)?.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        document.getElementById("btnSavePin")?.click();
      }
    });
  });
  document.getElementById("syncPassInput")?.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      document.getElementById("btnSaveSyncPass")?.click();
    }
  });

  document.getElementById("btnRescanBrowsers")?.addEventListener("click", () => send("RescanBrowsers"));

  const browsersList = data.detected_browsers || [];
  const migSelect = document.getElementById("migBrowser");
  const migBm = document.getElementById("migBm");
  const migHist = document.getElementById("migHist");
  const migLocatedFiles = document.getElementById("migLocatedFiles");
  const migBtn = document.getElementById("btnMigrateNow");

  const renderMigPreview = (chosen) => {
    if (!migLocatedFiles || !chosen) return;
    migLocatedFiles.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;">
        <span class="row-meta">${esc(t("migrateDetectedViaLabel"))}</span>
        <div style="display:flex;gap:6px;flex-wrap:wrap;">
          <span class="badge">${esc(chosen.engine || "")}</span>
          <span class="badge">${esc(chosen.detected_via || "")}</span>
        </div>
      </div>
      <div>
        <div class="row-meta">${esc(t("migrateProfileDirLabel"))}</div>
        <div class="perm-file-path">${esc(chosen.profile_dir || "")}</div>
      </div>
      <div style="display:flex;flex-direction:column;gap:6px;">
        <div class="row-meta">${esc(t("migrateLocatedFilesLabel"))}</div>
        ${renderLocatedFilesRows(chosen, Boolean(migBm.checked), Boolean(migHist.checked))}
      </div>
    `;
    if (migBtn) migBtn.disabled = !migBm.checked && !migHist.checked;
  };

  const syncMigOpts = (resetChecks = true) => {
    if (!migSelect) return;
    const chosen = browsersList.find((b) => b.id === migSelect.value);
    if (!chosen) return;
    migBm.disabled = !chosen.has_bookmarks;
    migHist.disabled = !chosen.has_history;
    if (resetChecks) {
      migBm.checked = Boolean(chosen.has_bookmarks);
      migHist.checked = Boolean(chosen.has_history);
    } else {
      if (!chosen.has_bookmarks) migBm.checked = false;
      if (!chosen.has_history) migHist.checked = false;
    }
    renderMigPreview(chosen);
  };
  if (migSelect) {
    syncMigOpts(true);
    migSelect.addEventListener("change", () => syncMigOpts(true));
    migBm.addEventListener("change", () => syncMigOpts(false));
    migHist.addEventListener("change", () => syncMigOpts(false));
    migBtn?.addEventListener("click", () => {
      openImportPermissionModal({
        browsers: browsersList,
        initialBrowserId: migSelect.value,
        wantBookmarks: Boolean(migBm.checked),
        wantHistory: Boolean(migHist.checked),
        allowBrowserSwitch: false,
        triggerEl: migBtn,
      });
    });
  }

  document.getElementById("btnCheckUpdates")?.addEventListener("click", () => send("CheckForUpdates"));
  document.getElementById("btnInstallUpdate")?.addEventListener("click", () => send("DownloadAndInstallUpdate"));
  document.getElementById("btnApplyUpdate")?.addEventListener("click", () => send("ApplyPendingUpdate"));
  document.getElementById("btnManagePasswords")?.addEventListener("click", () => send("OpenInternalPage", { page: "passwords" }));
  document.getElementById("btnManageBookmarks")?.addEventListener("click", () => switchToSettingsTab("bookmarks"));
  document.getElementById("btnMigratePasswords")?.addEventListener("click", () => send("ImportPasswordsCsv"));
  document.getElementById("btnPickSyncFolder")?.addEventListener("click", () => send("PickSyncFolder"));
  document.getElementById("btnSaveSyncPass")?.addEventListener("click", () => {
    const inp = document.getElementById("syncPassInput");
    const passphrase = inp?.value || "";
    if (!passphrase) return;
    send("SetSyncPassphrase", { passphrase });
    inp.value = "";
  });
  document.getElementById("btnClearSyncPass")?.addEventListener("click", () => send("ClearSyncPassphrase"));
  document.getElementById("btnSyncNow")?.addEventListener("click", () => send("SyncNow"));
  document.getElementById("btnRegDefault")?.addEventListener("click", () => send("RegisterDefaultBrowser"));
  document.getElementById("btnRestartBrowser")?.addEventListener("click", () => send("RestartBrowser"));

  const dohProviderEl = document.getElementById("sDohProvider");
  const dohCustomRow = document.getElementById("dohCustomRow");
  const dohCustomUrlEl = document.getElementById("sDohCustomUrl");
  const dohPreviewEl = document.getElementById("dohEndpointPreview");
  const dohBadgeEl = document.getElementById("dohModeBadge");
  const syncDohUi = () => {
    const prov = dohProviderEl ? dohProviderEl.value : "cloudflare";
    if (dohProviderEl) dohProviderEl.disabled = selectedDohMode === "off";
    if (dohBadgeEl) {
      dohBadgeEl.textContent = t("dohMode" + selectedDohMode.charAt(0).toUpperCase() + selectedDohMode.slice(1));
    }
    if (dohCustomRow) {
      dohCustomRow.style.display = (selectedDohMode !== "off" && (prov === "custom" || prov === "nextdns")) ? "" : "none";
    }
    if (dohPreviewEl) {
      dohPreviewEl.textContent = resolveDohPreview(selectedDohMode, prov, dohCustomUrlEl?.value || "");
    }
  };
  root.querySelectorAll("[data-doh-mode]").forEach((btn) => {
    btn.addEventListener("click", () => {
      selectedDohMode = btn.dataset.dohMode || "default";
      root.querySelectorAll("[data-doh-mode]").forEach((b) => {
        const active = b.dataset.dohMode === selectedDohMode;
        b.classList.toggle("active", active);
        b.setAttribute("aria-checked", active ? "true" : "false");
      });
      syncDohUi();
      markUnsaved();
    });
  });
  dohProviderEl?.addEventListener("change", syncDohUi);
  dohCustomUrlEl?.addEventListener("input", syncDohUi);

  document.getElementById("btnSavePin")?.addEventListener("click", () => {
    const current_pin = document.getElementById("pinCurrent")?.value || "";
    const new_pin = document.getElementById("pinNew")?.value || "";
    send("SetPinLock", { current_pin, new_pin });
  });
  document.getElementById("btnRemovePin")?.addEventListener("click", () => {
    const current_pin = document.getElementById("pinCurrent")?.value || "";
    send("RemovePinLock", { current_pin });
  });
  document.getElementById("btnLockNow")?.addEventListener("click", () => send("LockBrowser"));

  const burnBtn = document.getElementById("btnBurnSession");
  if (burnBtn) {
    armConfirm(burnBtn, t("confirmBurnSession"), () => send("BurnSession"));
  }

  const clearDataBtn = document.getElementById("btnClearData");
  if (clearDataBtn) {
    armConfirm(clearDataBtn, t("confirmClearData"), () => {
      send("ClearBrowsingData", {
        history: document.getElementById("cdHist").checked,
        downloads: document.getElementById("cdDl").checked,
        cookies: document.getElementById("cdCookies").checked,
        cache: document.getElementById("cdCache").checked,
        site_data: document.getElementById("cdSite").checked,
      });
    });
  }

  const collectUpdatedSettings = () => ({
    ...(liveSettingsSnapshot || s),
    language: document.getElementById("sLang").value,
    theme: liveSelectedTheme,
    accent_color: liveSelectedAccent,
    newtab_wallpaper: liveSelectedWallpaper,
    search_engine: document.getElementById("sSearch").value,
    custom_search_url: document.getElementById("sCustomSearchUrl")?.value.trim() || "",
    home_url: document.getElementById("sHome").value.trim() || "ferox://newtab",
    ask_where_to_save: document.getElementById("sAskWhereToSave")?.checked ?? true,
    tab_sleep_minutes: Math.max(0, Number(document.getElementById("sSleep").value) || 0),
    memory_limit_mb: Math.max(0, Number(document.getElementById("sMemoryLimit")?.value) || 0),
    show_memory_meter: document.getElementById("sShowMemoryMeter")?.checked ?? true,
    restore_session: document.getElementById("sRestore").checked,
    show_bookmarks_bar: document.getElementById("sBmBar").checked,
    auto_hide_top_bar: document.getElementById("sAutoHideTop").checked,
    auto_pip_on_tab_switch: document.getElementById("sAutoPip").checked,
    hover_miniplayer_btn: document.getElementById("sHoverPip").checked,
    miniplayer_pause_on_close: document.getElementById("sMpPauseClose").checked,
    adblock_enabled: document.getElementById("sAb").checked,
    block_trackers: document.getElementById("sBlockTrackers")?.checked ?? true,
    cosmetic_filtering: document.getElementById("sCosmetic").checked,
    block_cookie_banners: document.getElementById("sCookieBanner").checked,
    auto_clean_urls: document.getElementById("sAutoCleanUrl").checked,
    auto_update_lists: document.getElementById("sAutoUpd").checked,
    doh_mode: selectedDohMode,
    doh_provider: document.getElementById("sDohProvider").value,
    doh_custom_url: document.getElementById("sDohCustomUrl").value.trim(),
    https_only_mode: document.getElementById("sHttpsOnly").checked,
    phishing_protection: document.getElementById("sPhishing").checked,
    download_guard_enabled: document.getElementById("sDownloadGuard").checked,
    popup_blocker_enabled: document.getElementById("sPopupBlocker").checked,
    tracking_prevention: document.getElementById("sTrackingPrev").value,
    gpc_enabled: document.getElementById("sGpc").checked,
    anti_fingerprint: document.getElementById("sAntiFp").value,
    webrtc_ip_protection: document.getElementById("sWebRtc").checked,
    autofill_enabled: document.getElementById("sAutofill").checked,
    password_autosave_enabled: document.getElementById("sPasswordSave").checked,
    clear_on_exit: document.getElementById("sClearOnExit").checked,
    pin_lock_on_startup: hasPin ? document.getElementById("sPinStartup").checked : false,
    auto_update_app: document.getElementById("sAutoUpdateApp")?.checked ?? true,
    sync_auto_enabled: document.getElementById("sSyncAuto")?.checked ?? false,
  });

  const themeSelect = document.getElementById("sTheme");
  const syncThemePickUi = () => {
    if (themeSelect) themeSelect.value = liveSelectedTheme;
    root.querySelectorAll("[data-theme-pick]").forEach((btn) => {
      const active = btn.dataset.themePick === liveSelectedTheme;
      btn.classList.toggle("active", active);
      btn.setAttribute("aria-pressed", active ? "true" : "false");
    });
  };
  const syncAccentPickUi = () => {
    root.querySelectorAll("[data-accent-pick]").forEach((btn) => {
      const active = btn.dataset.accentPick === liveSelectedAccent;
      btn.classList.toggle("active", active);
      btn.setAttribute("aria-pressed", active ? "true" : "false");
    });
  };
  const syncWallpaperPickUi = () => {
    root.querySelectorAll("[data-wallpaper-pick]").forEach((btn) => {
      const active = btn.dataset.wallpaperPick === liveSelectedWallpaper;
      btn.classList.toggle("active", active);
      btn.setAttribute("aria-pressed", active ? "true" : "false");
    });
  };
  const applyAndPersistAppearance = () => {
    const base = liveSettingsSnapshot || s;
    const appearanceOnly = {
      ...base,
      theme: liveSelectedTheme,
      accent_color: liveSelectedAccent,
      newtab_wallpaper: liveSelectedWallpaper,
    };
    base.theme = liveSelectedTheme;
    base.accent_color = liveSelectedAccent;
    base.newtab_wallpaper = liveSelectedWallpaper;
    window.FEROX_APPLY_APPEARANCE(appearanceOnly);
    send("SaveSettings", { settings: appearanceOnly });
  };

  themeSelect?.addEventListener("change", () => {
    liveSelectedTheme = themeSelect.value === "light" ? "light" : "dark";
    syncThemePickUi();
    applyAndPersistAppearance();
  });
  root.querySelectorAll("[data-theme-pick]").forEach((btn) => {
    btn.addEventListener("click", () => {
      liveSelectedTheme = btn.dataset.themePick === "light" ? "light" : "dark";
      syncThemePickUi();
      applyAndPersistAppearance();
    });
  });
  root.querySelectorAll("[data-accent-pick]").forEach((btn) => {
    btn.addEventListener("click", () => {
      liveSelectedAccent = btn.dataset.accentPick || "cobalt";
      syncAccentPickUi();
      applyAndPersistAppearance();
    });
  });
  root.querySelectorAll("[data-wallpaper-pick]").forEach((btn) => {
    btn.addEventListener("click", () => {
      liveSelectedWallpaper = btn.dataset.wallpaperPick || "none";
      syncWallpaperPickUi();
      applyAndPersistAppearance();
    });
  });
  document.getElementById("btnPickWallpaper")?.addEventListener("click", () => send("PickNewTabWallpaper"));
  document.getElementById("btnClearWallpaper")?.addEventListener("click", () => send("ClearNewTabWallpaper"));

  document.getElementById("settingsForm").addEventListener("submit", (e) => {
    e.preventDefault();
    const nextSettings = collectUpdatedSettings();
    if (nextSettings.search_engine === "custom") {
      const u = nextSettings.custom_search_url;
      if (!/^https?:\/\/.+/i.test(u) || !u.includes("%s")) {
        if (valErrEl) {
          valErrEl.textContent = t("customSearchUrlErr");
          valErrEl.style.display = "block";
        }
        switchToSettingsTab("general");
        document.getElementById("sCustomSearchUrl")?.focus();
        return;
      }
    }
    if (nextSettings.doh_mode !== "off" && nextSettings.doh_provider === "custom") {
      const du = nextSettings.doh_custom_url;
      if (!/^https:\/\/.+/i.test(du)) {
        if (valErrEl) {
          valErrEl.textContent = t("dohCustomUrlErr");
          valErrEl.style.display = "block";
        }
        switchToSettingsTab("security");
        document.getElementById("sDohCustomUrl")?.focus();
        return;
      }
    }
    if (valErrEl) valErrEl.style.display = "none";
    isSettingsDirty = false;
    window.FEROX_APPLY_APPEARANCE(nextSettings);
    send("SaveSettings", { settings: nextSettings });
    if (unsavedBadge) unsavedBadge.hidden = true;
  });
}

send("PageReady", { page: PAGE });
