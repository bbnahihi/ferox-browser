const send = window.FEROX_SEND;

const ICONS = window.FEROX_ICONS;
const root = document.getElementById("root");
let lastState = null;
let lastAdblock = null;
let currentKind = null;
let mediaRangeDragging = false;
let cachedPopupDownloads = [];
const popupDlSpeedMap = new Map();
let pwArmedAt = 0;
document.addEventListener("visibilitychange", () => { pwArmedAt = performance.now(); });

// A page can make this popup open under the pointer in the middle of a double click, so a click
// that comes too soon after it opened is dropped and restarts the wait.
function pwClickIsDeliberate() {
  const now = performance.now();
  if (now - pwArmedAt >= 500) return true;
  pwArmedAt = now;
  return false;
}

const t = (key, vars) => window.FEROX_T(lastState?.settings?.language || "en", key, vars);

const dlStateLabel = (st) => window.FEROX_DL_LABEL(lastState?.settings?.language || "en", st);

const esc = window.FEROX_ESC;

function captureFocusSelector(container) {
  const a = document.activeElement;
  if (!a || !container.contains(a)) return null;
  if (a.id) return `#${CSS.escape(a.id)}`;
  for (const attr of ["data-act", "data-page", "data-pin", "data-open"]) {
    const val = a.getAttribute(attr);
    if (val) return `[${attr}="${CSS.escape(val)}"]`;
  }
  return null;
}

let omniboxPopupWidth = 520;
let omniboxQuery = "";

function renderPopup(kind, state, adblock, suggestions, selectedIdx = null, query = "", popupWidth = null, prompt = null) {
  const focusSel = currentKind === kind ? captureFocusSelector(root) : null;
  currentKind = kind;
  lastState = state;
  lastAdblock = adblock;
  if (Array.isArray(state?.downloads)) {
    cachedPopupDownloads = state.downloads;
  }
  if (typeof popupWidth === "number" && popupWidth >= 320) {
    omniboxPopupWidth = popupWidth;
  }
  window.__feroxFaviconCache = state?.favicon_cache || {};
  window.FEROX_APPLY_APPEARANCE(state.settings);

  if (kind === "omnibox") {
    omniboxQuery = query || "";
    renderOmnibox(suggestions, selectedIdx, omniboxQuery);
  } else if (kind === "perm_prompt") {
    renderPermissionPromptPopup(state, prompt);
  } else if (kind === "script_dialog") {
    renderScriptDialogPopup(state, prompt);
  } else if (kind === "palette") {
    renderCommandPalette(state);
  } else if (kind === "workspaces") {
    renderWorkspacesPopup(state);
  } else if (kind === "split") {
    renderSplitPopup(state);
  } else if (kind === "screenshot") {
    renderScreenshotPopup(state);
  } else if (kind === "webpanels") {
    renderWebPanelsPopup(state);
  } else if (kind === "siteinfo") {
    renderSiteInfoPopup(state, adblock);
  } else if (kind === "passwords") {
    renderPasswordsPopup(state);
  } else if (kind === "adblock") {
    renderAdblock(state, adblock);
  } else if (kind === "extensions") {
    renderExtensions(state);
  } else if (kind === "media") {
    renderMediaPopup(state);
  } else if (kind === "memory") {
    renderMemoryPopup(state);
  } else if (kind === "downloads") {
    renderDownloads(state);
  } else if (kind === "menu") {
    renderMenu(state);
  } else if (kind.startsWith("tabctx:")) {
    const tabId = Number(kind.slice(7));
    renderTabContext(state, tabId);
  } else if (kind.startsWith("bmctx:")) {
    const bmId = Number(kind.slice(6));
    renderBookmarkContext(state, bmId);
  } else if (kind.startsWith("bmfolder:")) {
    let folderName = kind.slice(9);
    try { folderName = decodeURIComponent(folderName); } catch {}
    renderBookmarkFolderPopup(state, folderName);
  } else if (kind === "bmbarctx") {
    renderBookmarkBarContext(state);
  } else if (kind === "omnictx") {
    renderOmniboxContext(state);
  } else if (kind === "reloadctx") {
    renderReloadContext(state);
  } else if (kind === "toolbarctx") {
    renderToolbarContext(state);
  } else if (kind === "sidebarctx") {
    renderSidebarContext(state);
  } else if (kind.startsWith("groupctx:")) {
    let groupName = kind.slice(9);
    try { groupName = decodeURIComponent(groupName); } catch {}
    renderTabGroupContext(state, groupName);
  } else if (kind.startsWith("extctx:")) {
    renderExtensionContext(state, kind.slice(7));
  }
  if (focusSel) {
    root.querySelector(focusSel)?.focus();
  }
}

function cleanDisplayUrl(raw) {
  if (!raw) return "";
  const stripped = raw.replace(/^https?:\/\//i, "");
  return stripped.replace(/^([^/]+)\/$/, "$1");
}

const highlightMatch = window.FEROX_HIGHLIGHT;

function renderOmniboxIcon(s) {
  const fallback = s.kind === "tab"
    ? ICONS.arrowRight
    : s.kind === "bookmark"
    ? ICONS.starFilled
    : s.kind === "history"
    ? ICONS.clock
    : s.kind === "internal"
    ? ICONS.bolt
    : ICONS.search;
  if (s.kind === "history" || s.kind === "bookmark" || s.kind === "tab") {
    const fav = window.FEROX_FAVICON(s.url);
    if (fav) {
      return `<span class="omni-ico"><img src="${esc(fav)}" alt="" width="16" height="16" data-omni-fav="1" /></span>`;
    }
  }
  return `<span class="omni-ico">${fallback}</span>`;
}

function renderOmnibox(suggestions, selectedIdx, query = omniboxQuery) {
  if (!suggestions || suggestions.length === 0) {
    root.innerHTML = `<div class="row-meta" style="padding:12px;">${esc(t("omniboxEmpty"))}</div>`;
    send("ResizePopup", { width: omniboxPopupWidth, height: 64 });
    return;
  }
  root.innerHTML = `<div class="omni-list" role="listbox">${suggestions.map((s, idx) => {
    const isSel = idx === selectedIdx;
    const isSearch = s.kind === "search";
    const dispUrl = isSearch ? "" : cleanDisplayUrl(s.url);
    const visitsBadge = s.kind === "history" && s.visit_count && s.visit_count >= 2
      ? `<span class="omni-visits">${esc(t("omniboxVisits", { n: s.visit_count }))}</span>`
      : "";
    const badge = s.kind === "tab"
      ? `<span class="badge" style="flex-shrink:0;">${esc(s.workspace_name || t("paletteSwitchTab"))}</span>`
      : s.kind === "bookmark"
      ? `<span class="omni-kind-star" title="${esc(t("bookmarks"))}">${ICONS.starFilled}</span>`
      : visitsBadge;
    const delBtn = s.kind === "history" && s.history_id
      ? `<button type="button" class="omni-del-btn" data-del-hist="${s.history_id}" title="${esc(t("omniboxRemoveHistory"))}" aria-label="${esc(t("omniboxRemoveHistory"))}">${ICONS.close}</button>`
      : "";
    return `<div class="omni-row ${isSel ? "selected" : ""}" role="option" aria-selected="${isSel ? "true" : "false"}" data-omni-idx="${idx}" data-url="${esc(s.url)}" data-tab-id="${s.tab_id || ""}">
      ${renderOmniboxIcon(s)}
      <div class="omni-main">
        <div class="omni-title">${highlightMatch(s.title || s.url, query)}</div>
        ${dispUrl ? `<div class="omni-url">${highlightMatch(dispUrl, query)}</div>` : ""}
      </div>
      ${badge}
      ${delBtn}
    </div>`;
  }).join("")}</div>`;

  root.querySelectorAll("img[data-omni-fav]").forEach((img) => {
    img.addEventListener("error", () => {
      const wrap = img.parentElement;
      if (wrap) wrap.innerHTML = ICONS.globe;
    });
  });

  root.querySelectorAll("[data-del-hist]").forEach((btn) => {
    btn.addEventListener("mousedown", (e) => {
      e.preventDefault();
      e.stopPropagation();
      const id = Number(btn.dataset.delHist);
      if (id > 0) send("DeleteHistoryItem", { id });
    });
  });

  root.querySelectorAll(".omni-row[data-url]").forEach((row) => {
    row.addEventListener("mousedown", (e) => {
      if (e.target.closest("[data-del-hist]")) return;
      e.preventDefault();
      if (row.dataset.tabId) {
        send("SwitchTab", { tab_id: Number(row.dataset.tabId) });
      } else {
        send("Navigate", { input: row.dataset.url });
      }
    });
  });

  root.querySelector(".omni-row.selected")?.scrollIntoView({ block: "nearest" });
  const rowH = 46;
  send("ResizePopup", { width: omniboxPopupWidth, height: Math.min(420, suggestions.length * rowH + 18) });
}

function renderSiteInfoPopup(state, ab) {
  const active = (state.tabs || []).find((x) => x.id === state.active_tab_id);
  const url = active?.url || "";
  const host = active?.host || "";
  let origin = "";
  try {
    const u = new URL(url);
    if (u.protocol === "http:" || u.protocol === "https:") origin = u.origin;
  } catch {}

  const connIcon = active?.is_private
    ? ICONS.incognito
    : url.startsWith("https://")
    ? ICONS.lock
    : url.startsWith("ferox://")
    ? ICONS.bolt
    : ICONS.info;
  const connText = active?.is_private
    ? t("connPrivate")
    : url.startsWith("https://")
    ? t("connSecure")
    : url.startsWith("ferox://")
    ? t("connInternal")
    : t("connInsecure");

  const permLabels = {
    camera: { label: t("permCamera"), icon: ICONS.camera },
    microphone: { label: t("permMic"), icon: ICONS.mic },
    geolocation: { label: t("permGeo"), icon: ICONS.mapPin },
    notifications: { label: t("permNotify"), icon: ICONS.bell },
    clipboard_read: { label: t("permClipboard"), icon: ICONS.clipboard },
  };
  const perms = state.active_site_permissions || [];
  const hasSpoof = Boolean(active?.is_spoof_warning);
  const certErr = active?.cert_error || "";
  const blockedPopups = Array.isArray(active?.blocked_popups) ? active.blocked_popups.slice(0, 3) : [];
  const jsDisabled = Boolean(active?.js_disabled);

  root.innerHTML = `
    <div style="padding:4px;">
      <div class="card" style="padding:10px 12px;margin-bottom:8px;">
        <div style="display:flex;align-items:center;gap:8px;font-weight:600;font-size:13.5px;">
          <span style="color:${(hasSpoof || certErr) ? "var(--danger)" : url.startsWith("https://") ? "var(--shield)" : "var(--text-secondary)"};display:inline-flex;">${(hasSpoof || certErr) ? ICONS.alert : connIcon}</span>
          <span>${esc(host || t("internalPage"))}</span>
        </div>
        <div class="row-meta" style="margin-top:3px;">${esc(connText)}</div>
      </div>

      ${hasSpoof ? `
        <div class="siteinfo-alert danger">
          <strong>${esc(t("spoofWarningTitle"))}</strong>
          <div>${esc(t("spoofWarningDesc"))} (${esc(active.spoof_punycode || host)})</div>
        </div>
      ` : ""}

      ${certErr ? `
        <div class="siteinfo-alert danger">
          <strong>${esc(t("certErrorTitle"))}</strong>
          <div>${esc(certErr)}</div>
        </div>
      ` : ""}

      ${blockedPopups.length > 0 ? `
        <div class="siteinfo-popups">
          <div class="popup-section-title" style="padding:0 0 4px;">${esc(t("blockedPopupsTitle", { n: active.blocked_popups.length }))}</div>
          ${blockedPopups.map((pUrl, idx) => `
            <div class="siteinfo-popup-row">
              <span class="row-meta" style="flex:1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;" title="${esc(pUrl)}">${esc(pUrl)}</span>
              <button type="button" class="btn-sm" data-pop-open="${idx}">${esc(t("popupOpenBtn"))}</button>
              <button type="button" class="btn-sm" data-pop-allow="${idx}">${esc(t("popupAllowAlwaysBtn"))}</button>
            </div>
          `).join("")}
        </div>
      ` : ""}

      ${origin ? `
        <div class="popup-section-title">${esc(t("sitePermissions"))}</div>
        <div class="card" style="padding:6px 10px;margin-bottom:8px;">
          <div class="siteinfo-perm-row">
            <span class="menu-item-label">${ICONS.code}<span>${esc(t("siteJsLabel"))}</span></span>
            <span class="switch"><input id="siteJsToggle" type="checkbox" ${jsDisabled ? "" : "checked"} aria-label="${esc(t("siteJsLabel"))}"/><span class="slider"></span></span>
          </div>
          ${perms.map((p) => {
            const meta = permLabels[p.kind] || { label: p.kind, icon: ICONS.info };
            return `<div class="siteinfo-perm-row">
              <span class="menu-item-label">${meta.icon}<span>${esc(meta.label)}</span></span>
              <select class="select-input" style="height:26px;font-size:12px;padding:0 6px;" data-perm-kind="${esc(p.kind)}" aria-label="${esc(meta.label)}">
                <option value="ask" ${p.state === "ask" ? "selected" : ""}>${esc(t("permAsk"))}</option>
                <option value="allow" ${p.state === "allow" ? "selected" : ""}>${esc(t("permAllow"))}</option>
                <option value="deny" ${p.state === "deny" ? "selected" : ""}>${esc(t("permDeny"))}</option>
              </select>
            </div>`;
          }).join("")}
        </div>
        <div style="display:flex;flex-direction:column;gap:6px;">
          <button id="btnCopyCleanUrl" type="button" class="btn" style="justify-content:center;height:30px;">
            ${ICONS.link}<span>${esc(t("copyCleanUrl"))}</span>
          </button>
          <button id="btnSiteAb" type="button" class="btn" style="justify-content:center;height:30px;">
            ${ab.site_whitelisted ? esc(t("resumeSite", { host })) : esc(t("pauseSite", { host }))}
          </button>
          <button id="btnClearSiteData" type="button" class="btn btn-danger" style="justify-content:center;height:30px;">
            ${esc(t("clearSiteDataBtn"))}
          </button>
        </div>
      ` : `<div class="row-meta" style="padding:8px 6px;">${esc(t("internalPage"))}</div>`}
    </div>
  `;

  document.getElementById("siteJsToggle")?.addEventListener("change", (ev) => {
    send("ToggleSiteJs", { origin, enabled: Boolean(ev.target.checked) });
  });
  root.querySelectorAll("[data-pop-open]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const pUrl = blockedPopups[Number(btn.dataset.popOpen)];
      if (pUrl) send("OpenBlockedPopup", { url: pUrl, allow_host: null });
    });
  });
  root.querySelectorAll("[data-pop-allow]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const pUrl = blockedPopups[Number(btn.dataset.popAllow)];
      if (pUrl) send("OpenBlockedPopup", { url: pUrl, allow_host: host });
    });
  });
  root.querySelectorAll("[data-perm-kind]").forEach((sel) => {
    sel.addEventListener("change", () => {
      send("SetSitePermission", { origin, kind: sel.dataset.permKind, state: sel.value });
    });
  });
  document.getElementById("btnCopyCleanUrl")?.addEventListener("click", () => {
    send("CopyCleanUrl", { tab_id: null });
    send("ClosePopup");
  });
  document.getElementById("btnSiteAb")?.addEventListener("click", () => {
    send("ToggleAdblockSite", { host });
  });
  document.getElementById("btnClearSiteData")?.addEventListener("click", () => {
    send("ClearSiteData", { origin, host });
  });
  let height = origin ? 458 : 140;
  if (hasSpoof) height += 62;
  if (certErr) height += 62;
  if (blockedPopups.length > 0) height += 36 + blockedPopups.length * 32;
  send("ResizePopup", { width: 332, height: Math.min(620, height) });
}

function renderMenu(state) {
  const activeTab = state.tabs.find((x) => x.id === state.active_tab_id);
  const zoomPct = Math.round((activeTab?.zoom_factor || 1.0) * 100);
  const sidePanelOpen = Boolean(state.side_panel_open);
  const panels = state.web_panels || [];
  const canPinCurrent = Boolean(activeTab?.url && /^https?:\/\//i.test(activeTab.url));

  root.innerHTML = `<div role="menu">
    <button type="button" role="menuitem" class="menu-item" data-act="newtab"><span class="menu-item-label">${ICONS.plus}<span>${esc(t("newTab"))}</span></span><span class="menu-shortcut">Ctrl+T</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="newwin"><span class="menu-item-label">${ICONS.plus}<span>${esc(t("newWindow"))}</span></span><span class="menu-shortcut">Ctrl+N</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="private"><span class="menu-item-label">${ICONS.incognito}<span>${esc(t("privateTab"))}</span></span><span class="menu-shortcut">Ctrl+Shift+N</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="palette"><span class="menu-item-label">${ICONS.command}<span>${esc(t("commandPalette"))}</span></span><span class="menu-shortcut">Ctrl+K</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="split"><span class="menu-item-label">${ICONS.split}<span>${esc(t("splitView"))}</span></span><span class="menu-shortcut">Ctrl+Shift+S</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="reader"><span class="menu-item-label">${ICONS.bookOpen}<span>${esc(t("readerModeShort"))}</span></span><span class="menu-shortcut">Ctrl+Alt+R</span></button>
    <button type="button" role="menuitemcheckbox" aria-checked="${sidePanelOpen ? "true" : "false"}" class="menu-item" data-act="sidepanel"><span class="menu-item-label">${ICONS.panelRight}<span>${esc(t("sidePanelShort"))}</span></span><span class="menu-shortcut">${sidePanelOpen ? ICONS.check : "Ctrl+Alt+P"}</span></button>
    <div class="menu-sep" role="separator"></div>
    <div style="display:flex;align-items:center;justify-content:space-between;padding:4px 8px 2px;">
      <span class="popup-section-title" style="padding:0;">${esc(t("webPanels"))}</span>
      <button id="btnMenuAddPanel" type="button" class="btn-sm" style="height:22px;min-width:22px;padding:0;" ${canPinCurrent ? "" : "disabled"} title="${esc(t("addCurrentWebPanel"))}" aria-label="${esc(t("addCurrentWebPanel"))}">${ICONS.plus}</button>
    </div>
    ${panels.length === 0
      ? `<div class="row-meta" style="padding:4px 10px 6px;">${esc(t("noWebPanels"))}</div>`
      : panels.slice(0, 5).map((p, idx) => `
        <div class="webpanel-row">
          <button type="button" role="menuitem" class="menu-item" data-menu-panel="${idx}">
            <span class="menu-item-label">${ICONS.globe}<span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(p.title || p.url)}</span></span>
          </button>
          <button type="button" class="btn-sm webpanel-remove" data-menu-panel-del="${idx}" title="${esc(t("removeWebPanel"))}" aria-label="${esc(t("removeWebPanel"))}">${ICONS.close}</button>
        </div>
      `).join("")}
    <div class="menu-sep" role="separator"></div>
    <button type="button" role="menuitem" class="menu-item" data-page="history"><span class="menu-item-label">${ICONS.clock}<span>${esc(t("history"))}</span></span><span class="menu-shortcut">Ctrl+H</span></button>
    <button type="button" role="menuitem" class="menu-item" data-page="bookmarks"><span class="menu-item-label">${ICONS.star}<span>${esc(t("bookmarks"))}</span></span><span class="menu-shortcut">Ctrl+Shift+O</span></button>
    <button type="button" role="menuitemcheckbox" aria-checked="${state.settings.show_bookmarks_bar ? "true" : "false"}" class="menu-item" data-act="bmbar"><span class="menu-item-label">${ICONS.pin}<span>${esc(t("bookmarksBar"))}</span></span><span class="menu-shortcut">${state.settings.show_bookmarks_bar ? ICONS.check : ""}</span></button>
    <button type="button" role="menuitemcheckbox" aria-checked="${state.settings.auto_hide_top_bar ? "true" : "false"}" class="menu-item" data-act="autohidetop"><span class="menu-item-label">${ICONS.pin}<span>${esc(t("toggleAutoHideTop"))}</span></span><span class="menu-shortcut">${state.settings.auto_hide_top_bar ? ICONS.check : ""}</span></button>
    <button type="button" role="menuitem" class="menu-item" data-page="downloads"><span class="menu-item-label">${ICONS.download}<span>${esc(t("downloads"))}</span></span><span class="menu-shortcut">Ctrl+J</span></button>
    <button type="button" role="menuitem" class="menu-item" data-page="passwords"><span class="menu-item-label">${ICONS.key}<span>${esc(t("passwords"))}</span></span></button>
    <button type="button" role="menuitem" class="menu-item" data-page="extensions"><span class="menu-item-label">${ICONS.puzzle}<span>${esc(t("extensions"))}</span></span></button>
    <button type="button" role="menuitem" class="menu-item" data-page="adblock"><span class="menu-item-label">${ICONS.shield}<span>Ferox AdBlock</span></span></button>
    <div class="menu-sep" role="separator"></div>
    <div class="menu-item" style="cursor:default;">
      <span>${esc(t("zoom"))}</span>
      <span style="display:flex;gap:4px;">
        <button type="button" class="btn-sm" data-act="zout" aria-label="Zoom out">−</button>
        <button type="button" class="btn-sm" data-act="zrst" aria-label="${esc(t("zoomResetLabel"))}">${zoomPct}%</button>
        <button type="button" class="btn-sm" data-act="zin" aria-label="Zoom in">+</button>
      </span>
    </div>
    <button type="button" role="menuitem" class="menu-item" data-act="shot-vis"><span class="menu-item-label">${ICONS.camera}<span>${esc(t("captureVisible"))}</span></span><span class="menu-shortcut">Ctrl+Shift+X</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="shot-full"><span class="menu-item-label">${ICONS.fullscreen}<span>${esc(t("captureFullPage"))}</span></span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="print"><span class="menu-item-label">${ICONS.printer}<span>${esc(t("print"))}</span></span><span class="menu-shortcut">Ctrl+P</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="fs"><span class="menu-item-label">${ICONS.fullscreen}<span>${esc(t("fullscreen"))}</span></span><span class="menu-shortcut">F11</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="devtools"><span class="menu-item-label">${ICONS.terminal}<span>${esc(t("devtools"))}</span></span><span class="menu-shortcut">F12</span></button>
    <div class="menu-sep" role="separator"></div>
    ${state.has_pin ? `<button type="button" role="menuitem" class="menu-item" data-act="lock"><span class="menu-item-label">${ICONS.lock}<span>${esc(t("menuLockBrowser"))}</span></span><span class="menu-shortcut">Ctrl+Shift+L</span></button>` : ""}
    <button type="button" role="menuitem" class="menu-item danger-text" data-act="burn"><span class="menu-item-label">${ICONS.flame}<span>${esc(t("menuBurnSession"))}</span></span></button>
    <button type="button" role="menuitem" class="menu-item" data-page="settings"><span class="menu-item-label">${ICONS.settings}<span>${esc(t("settings"))}</span></span></button>
  </div>`;
  root.querySelectorAll("[data-page]").forEach((b) => {
    b.addEventListener("click", () => send("OpenInternalPage", { page: b.dataset.page }));
  });
  root.querySelector('[data-act="newtab"]').addEventListener("click", () => send("NewTab", { url: null, private: false }));
  root.querySelector('[data-act="newwin"]')?.addEventListener("click", () => send("NewWindow", { url: null }));
  root.querySelector('[data-act="private"]').addEventListener("click", () => send("NewTab", { url: null, private: true }));
  root.querySelector('[data-act="palette"]').addEventListener("click", () => send("OpenCommandPalette"));
  root.querySelector('[data-act="split"]').addEventListener("click", () => send("ToggleSplitView"));
  root.querySelector('[data-act="reader"]').addEventListener("click", () => send("ToggleReaderMode"));
  root.querySelector('[data-act="sidepanel"]').addEventListener("click", () => send("ToggleSidePanel"));
  document.getElementById("btnMenuAddPanel")?.addEventListener("click", () => {
    if (!canPinCurrent) return;
    send("AddWebPanel", { url: activeTab.url, title: activeTab.title || activeTab.host || activeTab.url });
  });
  root.querySelectorAll("[data-menu-panel]").forEach((b) => {
    b.addEventListener("click", () => {
      const p = panels[Number(b.dataset.menuPanel)];
      if (p) send("OpenSidePanelUrl", { url: p.url, title: p.title || p.url });
    });
  });
  root.querySelectorAll("[data-menu-panel-del]").forEach((b) => {
    b.addEventListener("click", () => {
      const p = panels[Number(b.dataset.menuPanelDel)];
      if (p) send("RemoveWebPanel", { url: p.url, id: p.id });
    });
  });
  root.querySelector('[data-act="bmbar"]').addEventListener("click", () => send("ToggleBookmarksBar"));
  root.querySelector('[data-act="autohidetop"]').addEventListener("click", () => send("ToggleAutoHideTopBar"));
  root.querySelector('[data-act="zin"]').addEventListener("click", () => send("ZoomIn"));
  root.querySelector('[data-act="zout"]').addEventListener("click", () => send("ZoomOut"));
  root.querySelector('[data-act="zrst"]').addEventListener("click", () => send("ZoomReset"));
  root.querySelector('[data-act="shot-vis"]').addEventListener("click", () => {
    send("ClosePopup");
    send("CaptureScreenshot", { full_page: false });
  });
  root.querySelector('[data-act="shot-full"]').addEventListener("click", () => {
    send("ClosePopup");
    send("CaptureScreenshot", { full_page: true });
  });
  root.querySelector('[data-act="print"]').addEventListener("click", () => send("PrintPage"));
  root.querySelector('[data-act="fs"]').addEventListener("click", () => send("ToggleFullscreen"));
  root.querySelector('[data-act="devtools"]').addEventListener("click", () => send("OpenDevTools"));
  root.querySelector('[data-act="lock"]')?.addEventListener("click", () => send("LockBrowser"));
  window.FEROX_ARM_CONFIRM(root.querySelector('[data-act="burn"]'), t("confirmBurnSession"), () => send("BurnSession"));
  send("ResizePopup", { width: 295, height: Math.min(720, (state.has_pin ? 752 : 720) + Math.min(panels.length, 5) * 32) });
}

let tabFolderColor = "#3b82f6";

function renderTabContext(state, tabId) {
  const tab = state.tabs.find((x) => x.id === tabId);
  if (!tab) return;
  tabFolderColor = tab.group_color || "#3b82f6";
  const inSplit = Boolean(state.is_split_active && (tab.id === state.split_left_id || tab.id === state.split_right_id));
  const tabWs = tab.workspace_id || "default";
  const otherWss = (state.workspaces || []).filter((w) => w.id !== tabWs);
  const existingGroups = [];
  const seenGroups = new Set();
  (state.tabs || []).forEach((x) => {
    if (!x.is_pinned && (x.workspace_id || "default") === tabWs && x.group_name) {
      if (!seenGroups.has(x.group_name)) {
        seenGroups.add(x.group_name);
        existingGroups.push({ name: x.group_name, color: x.group_color || "#3b82f6" });
      }
    }
  });
  const folderColors = ["#3b82f6", "#22c55e", "#a855f7", "#f59e0b", "#ef4444"];

  const isWebTab = /^https?:\/\//i.test(tab.url || "");
  const isTabBookmarked = isWebTab && (state.bookmarks || []).some((b) => b.url === tab.url);

  root.innerHTML = `<div role="menu">
    <button type="button" role="menuitem" class="menu-item" data-act="reload"><span class="menu-item-label">${ICONS.reload}<span>${esc(t("reloadTab"))}</span></span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="dup"><span>${esc(t("dupTab"))}</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="move_newwin"><span class="menu-item-label">${ICONS.arrowRight}<span>${esc(t("moveTabNewWindow"))}</span></span></button>
    ${isWebTab ? `<button type="button" role="menuitem" class="menu-item" data-act="bookmark_tab"><span class="menu-item-label">${isTabBookmarked ? ICONS.starFilled : ICONS.star}<span>${esc(isTabBookmarked ? t("ctxRemoveBookmarkTab") : t("ctxBookmarkTab"))}</span></span></button>` : ""}
    <button type="button" role="menuitem" class="menu-item" data-act="copy_clean_url"><span class="menu-item-label">${ICONS.link}<span>${esc(t("copyCleanUrl"))}</span></span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="copy_md_link"><span class="menu-item-label">${ICONS.clipboard}<span>${esc(t("copyMarkdownLink"))}</span></span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="pin"><span>${esc(tab.is_pinned ? t("unpinTab") : t("pinTab"))}</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="mute"><span>${esc(tab.is_muted ? t("unmuteTab") : t("muteTab"))}</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="miniplayer"><span class="menu-item-label">${ICONS.pip}<span>${esc(tab.in_miniplayer ? t("mediaReturnTab") : t("mediaOpenMiniplayer"))}</span></span></button>
    ${inSplit
      ? `<button type="button" role="menuitem" class="menu-item" data-act="unsplit"><span class="menu-item-label">${ICONS.split}<span>${esc(t("splitClose"))}</span></span></button>`
      : `<button type="button" role="menuitem" class="menu-item" data-act="splitwith" ${tab.id === state.active_tab_id ? "disabled" : ""}><span class="menu-item-label">${ICONS.split}<span>${esc(t("splitWithTab"))}</span></span></button>`}
    ${tab.is_sleeping
      ? `<button type="button" role="menuitem" class="menu-item" data-act="wake"><span class="menu-item-label">${ICONS.bolt}<span>${esc(t("ctxWakeTab"))}</span></span></button>`
      : `<button type="button" role="menuitem" class="menu-item" data-act="sleep" ${tab.id === state.active_tab_id ? "disabled" : ""}><span class="menu-item-label">${ICONS.sleep}<span>${esc(t("sleepTab"))}</span></span></button>`}
    ${!tab.is_pinned ? `
      <div class="menu-sep" role="separator"></div>
      <div class="popup-section-title">${esc(t("tabFolderSection"))}</div>
      ${existingGroups.map((g) => `<button type="button" role="menuitem" class="menu-item" data-assign-group="${esc(g.name)}" data-assign-color="${esc(g.color)}"><span class="menu-item-label"><span class="vtab-group-dot" style="background:${esc(g.color)};"></span><span>${esc(g.name)}</span></span>${tab.group_name === g.name ? ICONS.check : ""}</button>`).join("")}
      <form id="tabFolderForm" class="tab-folder-row">
        <div style="display:flex;gap:4px;">
          <input id="tabFolderInput" type="text" class="text-input" value="${esc(tab.group_name || "")}" placeholder="${esc(t("tabFolderNewPlaceholder"))}" maxlength="24" style="flex:1;min-width:0;padding:4px 7px;font-size:12px;" />
          <button type="submit" class="btn-sm btn-primary">${esc(t("tabFolderAssignBtn"))}</button>
        </div>
        <div class="tab-folder-colors">
          ${folderColors.map((c) => `<button type="button" class="tab-folder-color-dot ${tabFolderColor === c ? "active" : ""}" data-folder-color="${c}" style="background:${c};" aria-label="${c}"></button>`).join("")}
          ${tab.group_name ? `<button type="button" id="btnUngroupTab" class="btn-sm" style="margin-left:auto;">${esc(t("tabFolderRemove"))}</button>` : ""}
        </div>
      </form>
    ` : ""}
    ${otherWss.length > 0 ? `
      <div class="menu-sep" role="separator"></div>
      <div class="popup-section-title">${esc(t("wsMoveTab"))}</div>
      ${otherWss.map((w) => `<button type="button" role="menuitem" class="menu-item" data-move-ws="${esc(w.id)}"><span class="menu-item-label"><span style="display:inline-flex;color:${esc(w.color)};">${ICONS[w.icon] || ICONS.compass}</span><span>${esc(w.name)}</span></span></button>`).join("")}
    ` : ""}
    <div class="menu-sep" role="separator"></div>
    <button type="button" role="menuitem" class="menu-item" data-act="reopen"><span>${esc(t("reopenTab"))}</span><span class="menu-shortcut">Ctrl+Shift+T</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="close_dup"><span>${esc(t("closeDuplicateTabs"))}</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="close_others"><span>${esc(t("closeOtherTabs"))}</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="close_below"><span>${esc(t("closeTabsBelow"))}</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="close" style="color:var(--danger);"><span>${esc(t("closeTabItem"))}</span><span class="menu-shortcut">Ctrl+W</span></button>
  </div>`;
  root.querySelector('[data-act="reload"]').addEventListener("click", () => { send("ReloadTab", { tab_id: tabId }); send("ClosePopup"); });
  root.querySelector('[data-act="dup"]').addEventListener("click", () => { send("DuplicateTab", { tab_id: tabId }); send("ClosePopup"); });
  root.querySelector('[data-act="move_newwin"]')?.addEventListener("click", () => send("MoveTabToNewWindow", { tab_id: tabId }));
  root.querySelector('[data-act="bookmark_tab"]')?.addEventListener("click", () => send("BookmarkTab", { tab_id: tabId }));
  root.querySelector('[data-act="copy_clean_url"]')?.addEventListener("click", () => { send("CopyCleanUrl", { tab_id: tabId }); send("ClosePopup"); });
  root.querySelector('[data-act="copy_md_link"]')?.addEventListener("click", () => { send("CopyMarkdownLink", { tab_id: tabId }); send("ClosePopup"); });
  root.querySelector('[data-act="pin"]').addEventListener("click", () => { send("PinTab", { tab_id: tabId }); send("ClosePopup"); });
  root.querySelector('[data-act="mute"]').addEventListener("click", () => { send("ToggleMuteTab", { tab_id: tabId }); send("ClosePopup"); });
  root.querySelector('[data-act="miniplayer"]')?.addEventListener("click", () => send("ToggleMiniplayer", { tab_id: tabId }));
  root.querySelector('[data-act="splitwith"]')?.addEventListener("click", () => send("SplitWithTab", { tab_id: tabId }));
  root.querySelector('[data-act="unsplit"]')?.addEventListener("click", () => send("CloseSplitView"));
  root.querySelector('[data-act="wake"]')?.addEventListener("click", () => send("WakeTab", { tab_id: tabId }));
  root.querySelector('[data-act="sleep"]')?.addEventListener("click", () => { send("SleepTab", { tab_id: tabId }); send("ClosePopup"); });
  root.querySelectorAll("[data-assign-group]").forEach((b) => {
    b.addEventListener("click", () => send("SetTabGroup", { tab_id: tabId, group_name: b.dataset.assignGroup, group_color: b.dataset.assignColor || tabFolderColor }));
  });
  root.querySelectorAll("[data-folder-color]").forEach((b) => {
    b.addEventListener("click", () => {
      tabFolderColor = b.dataset.folderColor;
      root.querySelectorAll("[data-folder-color]").forEach((el) => el.classList.toggle("active", el.dataset.folderColor === tabFolderColor));
    });
  });
  document.getElementById("tabFolderForm")?.addEventListener("submit", (e) => {
    e.preventDefault();
    const val = document.getElementById("tabFolderInput")?.value?.trim() || "";
    if (val) send("SetTabGroup", { tab_id: tabId, group_name: val, group_color: tabFolderColor });
  });
  document.getElementById("btnUngroupTab")?.addEventListener("click", () => send("UngroupTab", { tab_id: tabId }));
  root.querySelectorAll("[data-move-ws]").forEach((b) => {
    b.addEventListener("click", () => send("MoveTabToWorkspace", { tab_id: tabId, workspace_id: b.dataset.moveWs }));
  });
  root.querySelector('[data-act="reopen"]').addEventListener("click", () => { send("ReopenClosedTab"); send("ClosePopup"); });
  root.querySelector('[data-act="close_dup"]').addEventListener("click", () => { send("CloseDuplicateTabs"); send("ClosePopup"); });
  root.querySelector('[data-act="close_others"]').addEventListener("click", () => { send("CloseOtherTabs", { tab_id: tabId }); send("ClosePopup"); });
  root.querySelector('[data-act="close_below"]').addEventListener("click", () => { send("CloseTabsBelow", { tab_id: tabId }); send("ClosePopup"); });
  root.querySelector('[data-act="close"]').addEventListener("click", () => { send("CloseTab", { tab_id: tabId }); send("ClosePopup"); });

  const folderH = tab.is_pinned ? 0 : 102 + existingGroups.length * 32;
  const wsH = otherWss.length > 0 ? 34 + otherWss.length * 34 : 0;
  const measuredH = root.scrollHeight ? Math.ceil(root.scrollHeight) + 18 : 540 + folderH + wsH;
  send("ResizePopup", { width: 266, height: Math.min(680, measuredH) });
}

const formatBytes = window.FEROX_FMT_BYTES;

window.chrome.webview.addEventListener("message", (ev) => {
  const msg = ev.data;
  if (!msg || !msg.type) return;
  if (msg.type === "PopupMode") {
    mediaRangeDragging = false;
    const p = msg.payload;
    const kindChanged = currentKind !== p.kind;
    pwArmedAt = performance.now();
    renderPopup(p.kind, p.state, p.adblock, p.suggestions, null, p.query || "", p.popup_width ?? null, p.prompt || null);
    if (kindChanged || p.kind !== "omnibox") {
      root.classList.remove("popup-enter");
      void root.offsetWidth;
      root.classList.add("popup-enter");
    }
  } else if (msg.type === "OmniboxSuggestions" && currentKind === "omnibox") {
    const p = msg.payload;
    if (typeof p.popup_width === "number" && p.popup_width >= 320) {
      omniboxPopupWidth = p.popup_width;
    }
    if (typeof p.query === "string") {
      omniboxQuery = p.query;
    }
    renderOmnibox(p.items, p.selected, omniboxQuery);
  } else if (msg.type === "VaultUnlockResult") {
    const inputEl = document.getElementById("pwPopupUnlockPin");
    const errEl = document.getElementById("pwPopupUnlockError");
    if (msg.payload?.ok) {
      if (errEl) errEl.textContent = "";
      if (inputEl) {
        inputEl.value = "";
        inputEl.blur();
      }
    } else {
      if (errEl) errEl.textContent = msg.payload?.message || "Incorrect PIN";
      if (inputEl) {
        inputEl.value = "";
        inputEl.focus();
      }
      const h = Math.min(460, Math.max(240, Math.ceil(root.scrollHeight) + 20));
      send("ResizePopup", { width: 330, height: h });
    }
    return;
  } else if (
    msg.type === "StateUpdate" &&
    currentKind &&
    currentKind !== "omnibox" &&
    currentKind !== "palette" &&
    currentKind !== "workspaces" &&
    currentKind !== "perm_prompt" &&
    currentKind !== "script_dialog" &&
    currentKind !== "bmbarctx" &&
    currentKind !== "omnictx" &&
    currentKind !== "reloadctx" &&
    currentKind !== "toolbarctx" &&
    currentKind !== "sidebarctx" &&
    !currentKind.startsWith("tabctx:") &&
    !currentKind.startsWith("bmctx:") &&
    !currentKind.startsWith("bmfolder:") &&
    !currentKind.startsWith("groupctx:") &&
    !currentKind.startsWith("extctx:") &&
    lastAdblock
  ) {
    const hasInteractiveState = Boolean(
      root.querySelector(".confirming") ||
      document.activeElement?.matches?.("input:not([type='range']), textarea, select")
    );
    const holdMedia =
      currentKind === "media" &&
      (mediaRangeDragging || document.activeElement?.matches?.("[data-rate-tab]"));
    if (!holdMedia && !hasInteractiveState) {
      renderPopup(currentKind, msg.payload, lastAdblock, []);
    }
  }
});

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    e.preventDefault();
    send("ClosePopup");
  } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    if (e.target && typeof e.target.matches === "function" && e.target.matches("input, textarea, select")) {
      return;
    }
    const items = Array.from(root.querySelectorAll('[role="menuitem"]:not(:disabled), [role="menuitemcheckbox"]:not(:disabled)'));
    if (items.length === 0) return;
    e.preventDefault();
    const cur = items.indexOf(document.activeElement);
    const next = e.key === "ArrowDown"
      ? items[(cur + 1) % items.length]
      : cur === -1
      ? items[items.length - 1]
      : items[(cur - 1 + items.length) % items.length];
    next?.focus();
  }
});
