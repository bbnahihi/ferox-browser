const send = (type, payload) => {
  window.chrome.webview.postMessage(
    payload === undefined ? { type } : { type, payload }
  );
};

const ICONS = window.FEROX_ICONS;
const root = document.getElementById("root");
let lastState = null;
let lastAdblock = null;
let currentKind = null;
let mediaRangeDragging = false;

const t = (key, vars) => window.FEROX_T(lastState?.settings?.language || "vi", key, vars);

function dlStateLabel(state) {
  if (state === "completed") return t("dlCompleted");
  if (state === "paused") return t("dlPaused");
  if (state === "interrupted") return t("dlInterrupted");
  return t("dlInProgress");
}

function esc(s) {
  return String(s || "").replace(/[&<>"']/g, (c) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;"
  }[c]));
}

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

function renderPopup(kind, state, adblock, suggestions, selectedIdx = null) {
  const focusSel = currentKind === kind ? captureFocusSelector(root) : null;
  currentKind = kind;
  lastState = state;
  lastAdblock = adblock;
  window.__feroxFaviconCache = state?.faviconCache || state?.favicon_cache || {};
  document.documentElement.lang = state.settings.language === "en" ? "en" : "vi";
  document.body.classList.toggle("theme-light", state.settings.theme === "light");

  if (kind === "omnibox") {
    renderOmnibox(suggestions, selectedIdx);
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
  } else if (kind === "adblock") {
    renderAdblock(state, adblock);
  } else if (kind === "extensions") {
    renderExtensions(state);
  } else if (kind === "media") {
    renderMediaPopup(state);
  } else if (kind === "downloads") {
    renderDownloads(state);
  } else if (kind === "menu") {
    renderMenu(state);
  } else if (kind.startsWith("tabctx:")) {
    const tabId = Number(kind.split(":")[1]);
    renderTabContext(state, tabId);
  }
  if (focusSel) {
    root.querySelector(focusSel)?.focus();
  }
}

function renderOmnibox(suggestions, selectedIdx) {
  if (!suggestions || suggestions.length === 0) {
    root.innerHTML = `<div class="row-meta" style="padding:12px;">${esc(t("omniboxEmpty"))}</div>`;
    send("ResizePopup", { width: 520, height: 64 });
    return;
  }
  root.innerHTML = `<div role="listbox">${suggestions.map((s, idx) => {
    const icon = s.kind === "tab"
      ? ICONS.arrowRight
      : s.kind === "bookmark"
      ? ICONS.starFilled
      : s.kind === "history"
      ? ICONS.clock
      : s.kind === "internal"
      ? ICONS.bolt
      : ICONS.search;
    const isSel = idx === selectedIdx;
    const badge = s.kind === "tab"
      ? `<span class="badge" style="flex-shrink:0;">${esc(s.workspace_name || t("paletteSwitchTab"))}</span>`
      : "";
    return `<button type="button" class="menu-item ${isSel ? "selected" : ""}" role="option" aria-selected="${isSel ? "true" : "false"}" data-url="${esc(s.url)}" data-tab-id="${s.tab_id || ""}">
      <span class="menu-item-label" style="flex:1;">
        ${icon}
        <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(s.title)}</span>
      </span>
      ${badge}
      <span class="menu-shortcut" style="max-width:160px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(s.url)}</span>
    </button>`;
  }).join("")}</div>`;
  root.querySelectorAll("button[data-url]").forEach((b) => {
    b.addEventListener("mousedown", (e) => {
      e.preventDefault();
      if (b.dataset.tabId) {
        send("SwitchTab", { tab_id: Number(b.dataset.tabId) });
      } else {
        send("Navigate", { input: b.dataset.url });
      }
    });
  });
  send("ResizePopup", { width: 560, height: Math.min(360, suggestions.length * 40 + 24) });
}

let paletteSelected = 0;

function renderCommandPalette(state) {
  const wsMap = new Map((state.workspaces || []).map((w) => [w.id, w.name]));
  const items = [];

  (state.tabs || []).forEach((tab) => {
    items.push({
      group: t("paletteSwitchTab"),
      title: tab.title || tab.url,
      meta: wsMap.get(tab.workspace_id || "default") || "",
      icon: ICONS.arrowRight,
      search: `${tab.title} ${tab.url}`,
      run: () => send("SwitchTab", { tab_id: tab.id }),
    });
  });

  (state.workspaces || []).forEach((ws) => {
    items.push({
      group: t("workspaces"),
      title: `${t("switchWorkspace")}: ${ws.name}`,
      meta: ws.id === state.active_workspace_id ? "Active" : "",
      icon: ICONS[ws.icon] || ICONS.compass,
      search: `workspace ${ws.name}`,
      run: () => send("SwitchWorkspace", { id: ws.id }),
    });
  });

  const actions = [
    { act: "split_toggle", title: t("cmdToggleSplit"), shortcut: "Ctrl+Shift+S", icon: ICONS.split },
    ...(state.is_split_active ? [{ act: "split_swap", title: t("cmdSwapSplit"), shortcut: "", icon: ICONS.swap }] : []),
    { act: "new_workspace", title: t("cmdNewWorkspace"), shortcut: "", icon: ICONS.layers },
    { act: "toggle_sidebar", title: t("cmdToggleSidebar"), shortcut: "Ctrl+Alt+S", icon: ICONS.sidebar },
    { act: "toggle_side_panel", title: t("cmdSidePanel"), shortcut: "Ctrl+Alt+P", icon: ICONS.panelRight, run: () => send("ToggleSidePanel") },
    { act: "toggle_reader", title: t("cmdReaderMode"), shortcut: "Ctrl+Alt+R", icon: ICONS.bookOpen, run: () => send("ToggleReaderMode") },
    { act: "capture_visible", title: t("cmdCaptureVisible"), shortcut: "Ctrl+Shift+X", icon: ICONS.camera, run: () => { send("ClosePopup"); send("CaptureScreenshot", { fullPage: false }); } },
    { act: "capture_full", title: t("cmdCaptureFullPage"), shortcut: "", icon: ICONS.fullscreen, run: () => { send("ClosePopup"); send("CaptureScreenshot", { fullPage: true }); } },
    { act: "toggle_auto_hide_top", title: t("cmdToggleAutoHideTop"), shortcut: "Ctrl+Alt+T", icon: ICONS.pin },
    { act: "copy_clean_url", title: t("cmdCopyCleanUrl"), shortcut: "Ctrl+Shift+C", icon: ICONS.shield },
    { act: "open_media", title: t("cmdOpenMedia"), shortcut: "Ctrl+Shift+M", icon: ICONS.media },
    { act: "toggle_miniplayer", title: t("cmdToggleMiniplayer"), shortcut: "Alt+P", icon: ICONS.pip },
    { act: "toggle_bookmarks_bar", title: t("cmdToggleBmBar"), shortcut: "Ctrl+Shift+B", icon: ICONS.pin },
    { act: "private_tab", title: t("cmdPrivateTab"), shortcut: "Ctrl+Shift+N", icon: ICONS.incognito },
    { act: "sleep_idle", title: t("cmdSleepIdle"), shortcut: "", icon: ICONS.sleep },
    { act: "toggle_theme", title: t("cmdToggleTheme"), shortcut: "", icon: ICONS.sun },
    { act: "reopen_tab", title: t("cmdReopenTab"), shortcut: "Ctrl+Shift+T", icon: ICONS.reload },
    { act: "open_bookmarks", title: t("cmdBookmarks"), shortcut: "Ctrl+Shift+O", icon: ICONS.star },
    { act: "open_history", title: t("cmdHistory"), shortcut: "Ctrl+H", icon: ICONS.clock },
    { act: "open_downloads", title: t("cmdDownloads"), shortcut: "Ctrl+J", icon: ICONS.download },
    { act: "open_extensions", title: t("cmdExtensions"), shortcut: "", icon: ICONS.puzzle },
    { act: "open_adblock", title: t("cmdAdblock"), shortcut: "", icon: ICONS.shield },
    { act: "open_settings", title: t("cmdSettings"), shortcut: "", icon: ICONS.settings },
    { act: "devtools", title: t("cmdDevtools"), shortcut: "F12", icon: ICONS.terminal },
    { act: "fullscreen", title: t("cmdFullscreen"), shortcut: "F11", icon: ICONS.fullscreen },
  ];
  actions.forEach((a) => {
    items.push({
      group: t("paletteCmd"),
      title: a.title,
      meta: a.shortcut,
      icon: a.icon,
      search: `${a.title} ${a.act}`,
      run: a.run || (() => send("PaletteAction", { action: a.act })),
    });
  });

  (state.bookmarks || []).slice(0, 15).forEach((bm) => {
    items.push({
      group: t("bookmarks"),
      title: bm.title || bm.url,
      meta: bm.url,
      icon: ICONS.starFilled,
      search: `${bm.title} ${bm.url}`,
      run: () => send("Navigate", { input: bm.url }),
    });
  });

  root.innerHTML = `
    <div class="palette-wrap">
      <div class="palette-head">
        ${ICONS.command}
        <input id="paletteInput" class="palette-input" type="text"
               aria-label="${esc(t("commandPalette"))}"
               placeholder="${esc(t("palettePlaceholder"))}" />
      </div>
      <div id="paletteList" class="palette-list" role="listbox"></div>
    </div>
  `;

  const inputEl = document.getElementById("paletteInput");
  const listEl = document.getElementById("paletteList");
  let filtered = items.slice(0, 12);
  paletteSelected = 0;

  const paintList = () => {
    const q = inputEl.value.trim();
    const ql = q.toLowerCase();
    filtered = q
      ? items.filter((it) => it.search.toLowerCase().includes(ql)).slice(0, 12)
      : items.slice(0, 12);
    if (q && filtered.length === 0) {
      filtered = [{
        group: t("paletteSearchWeb"),
        title: `${t("paletteSearchWeb")}: "${q}"`,
        meta: "Enter",
        icon: ICONS.search,
        search: q,
        run: () => send("Navigate", { input: q }),
      }];
    }
    if (paletteSelected >= filtered.length) paletteSelected = 0;
    listEl.innerHTML = filtered.map((it, idx) => `
      <button type="button" class="menu-item ${idx === paletteSelected ? "selected" : ""}" role="option" aria-selected="${idx === paletteSelected ? "true" : "false"}" data-pidx="${idx}">
        <span class="menu-item-label" style="flex:1;">
          ${it.icon}
          <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(it.title)}</span>
        </span>
        <span class="badge">${esc(it.group)}</span>
        ${it.meta ? `<span class="menu-shortcut" style="max-width:130px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(it.meta)}</span>` : ""}
      </button>
    `).join("") || `<div class="row-meta" style="padding:10px;">${esc(t("paletteEmpty"))}</div>`;

    listEl.querySelectorAll("[data-pidx]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const entry = filtered[Number(btn.dataset.pidx)];
        if (entry) entry.run();
      });
    });
  };

  paintList();
  inputEl.focus();
  inputEl.addEventListener("input", () => {
    paletteSelected = 0;
    paintList();
  });
  inputEl.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown" && filtered.length > 0) {
      e.preventDefault();
      paletteSelected = (paletteSelected + 1) % filtered.length;
      paintList();
    } else if (e.key === "ArrowUp" && filtered.length > 0) {
      e.preventDefault();
      paletteSelected = (paletteSelected - 1 + filtered.length) % filtered.length;
      paintList();
    } else if (e.key === "Enter" && filtered.length > 0) {
      e.preventDefault();
      const entry = filtered[paletteSelected] || filtered[0];
      if (entry) entry.run();
    }
  });
}

let newWsIcon = "briefcase";
let newWsColor = "#3b82f6";

function renderWorkspacesPopup(state) {
  const wss = state.workspaces || [];
  const iconChoices = ["compass", "briefcase", "code", "book", "layers"];
  const colorChoices = ["#3b82f6", "#22c55e", "#a855f7", "#f59e0b", "#ef4444", "#06b6d4"];

  root.innerHTML = `
    <div style="padding:4px;">
      <div class="popup-section-title" style="display:flex;align-items:center;gap:6px;">
        ${ICONS.layers}<span>${esc(t("workspaces"))}</span>
      </div>
      <div style="display:flex;flex-direction:column;gap:4px;margin-bottom:10px;">
        ${wss.map((ws) => {
          const isCur = ws.id === state.active_workspace_id;
          const count = (state.tabs || []).filter((tab) => !tab.is_pinned && (tab.workspace_id || "default") === ws.id).length;
          return `<div class="ws-row ${isCur ? "active" : ""}">
            <button type="button" class="ws-row-btn" data-ws-switch="${esc(ws.id)}">
              <span style="display:inline-flex;color:${esc(ws.color)};">${ICONS[ws.icon] || ICONS.compass}</span>
              <span style="flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(ws.name)}</span>
              ${ws.isolated === true ? `<span class="badge">${esc(t("wsContainerBadge"))}</span>` : ""}
              <span class="badge">${count}</span>
            </button>
            ${wss.length > 1 ? `<button type="button" class="btn-sm" data-ws-del="${esc(ws.id)}" title="${esc(t("wsDelete"))}" aria-label="${esc(t("wsDelete"))}">${ICONS.trash}</button>` : ""}
          </div>`;
        }).join("")}
      </div>
      <div class="menu-sep"></div>
      <form id="wsCreateForm" style="padding:6px 4px 2px;display:flex;flex-direction:column;gap:8px;">
        <div class="popup-section-title" style="padding:0;">${esc(t("createWorkspace"))}</div>
        <input id="wsNewName" class="text-input" style="height:30px;font-size:12.5px;"
               aria-label="${esc(t("wsNamePlaceholder"))}"
               placeholder="${esc(t("wsNamePlaceholder"))}" />
        <div style="display:flex;align-items:center;justify-content:space-between;gap:6px;">
          <div style="display:flex;gap:4px;">
            ${iconChoices.map((ic) => `<button type="button" class="btn-sm ${newWsIcon === ic ? "active" : ""}" data-ws-ic="${ic}" aria-label="${ic}">${ICONS[ic]}</button>`).join("")}
          </div>
          <div style="display:flex;gap:5px;">
            ${colorChoices.map((col) => `<button type="button" class="ws-swatch ${newWsColor === col ? "active" : ""}" data-ws-col="${col}" style="background:${col};" aria-label="${col}"></button>`).join("")}
          </div>
        </div>
        <label class="clear-opt"><input id="wsNewIsolated" type="checkbox" /><span>${esc(t("wsIsolatedLabel"))}</span></label>
        <button type="submit" class="btn btn-primary" style="height:30px;justify-content:center;">${esc(t("wsCreateBtn"))}</button>
      </form>
    </div>
  `;

  root.querySelectorAll("[data-ws-switch]").forEach((b) => {
    b.addEventListener("click", () => send("SwitchWorkspace", { id: b.dataset.wsSwitch }));
  });
  root.querySelectorAll("[data-ws-del]").forEach((b) => {
    b.addEventListener("click", () => send("DeleteWorkspace", { id: b.dataset.wsDel }));
  });
  root.querySelectorAll("[data-ws-ic]").forEach((b) => {
    b.addEventListener("click", () => {
      newWsIcon = b.dataset.wsIc;
      renderWorkspacesPopup(state);
    });
  });
  root.querySelectorAll("[data-ws-col]").forEach((b) => {
    b.addEventListener("click", () => {
      newWsColor = b.dataset.wsCol;
      renderWorkspacesPopup(state);
    });
  });
  document.getElementById("wsCreateForm").addEventListener("submit", (e) => {
    e.preventDefault();
    const nameEl = document.getElementById("wsNewName");
    const name = nameEl.value.trim();
    if (!name) {
      nameEl.focus();
      return;
    }
    send("CreateWorkspace", { name, icon: newWsIcon, color: newWsColor, isolated: Boolean(document.getElementById("wsNewIsolated")?.checked) });
  });
  send("ResizePopup", { width: 300, height: Math.min(460, wss.length * 42 + 225) });
}

function renderSplitPopup() {
  root.innerHTML = `
    <div role="menu">
      <button type="button" role="menuitem" class="menu-item" data-sp="swap">
        <span class="menu-item-label">${ICONS.swap}<span>${esc(t("splitSwap"))}</span></span>
      </button>
      <button type="button" role="menuitem" class="menu-item" data-sp="reset">
        <span class="menu-item-label">${ICONS.split}<span>${esc(t("splitReset"))}</span></span>
      </button>
      <div class="menu-sep" role="separator"></div>
      <button type="button" role="menuitem" class="menu-item" data-sp="close" style="color:var(--danger);">
        <span class="menu-item-label">${ICONS.close}<span>${esc(t("splitClose"))}</span></span>
      </button>
    </div>
  `;
  root.querySelector('[data-sp="swap"]').addEventListener("click", () => send("SwapSplitPanes"));
  root.querySelector('[data-sp="reset"]').addEventListener("click", () => send("ResetSplitRatio"));
  root.querySelector('[data-sp="close"]').addEventListener("click", () => send("CloseSplitView"));
  send("ResizePopup", { width: 240, height: 148 });
}

function renderScreenshotPopup() {
  root.innerHTML = `
    <div role="menu">
      <div class="popup-section-title" style="display:flex;align-items:center;gap:6px;">
        ${ICONS.camera}<span>${esc(t("screenshotTitle"))}</span>
      </div>
      <button type="button" role="menuitem" class="menu-item" data-shot="visible">
        <span class="menu-item-label">${ICONS.camera}<span>${esc(t("captureVisible"))}</span></span>
        <span class="menu-shortcut">Ctrl+Shift+X</span>
      </button>
      <button type="button" role="menuitem" class="menu-item" data-shot="full">
        <span class="menu-item-label">${ICONS.fullscreen}<span>${esc(t("captureFullPage"))}</span></span>
      </button>
      <div class="menu-sep" role="separator"></div>
      <button type="button" role="menuitem" class="menu-item" data-shot="folder">
        <span class="menu-item-label">${ICONS.folder}<span>${esc(t("openScreenshotsFolder"))}</span></span>
      </button>
    </div>
  `;
  root.querySelector('[data-shot="visible"]').addEventListener("click", () => {
    send("ClosePopup");
    send("CaptureScreenshot", { fullPage: false });
  });
  root.querySelector('[data-shot="full"]').addEventListener("click", () => {
    send("ClosePopup");
    send("CaptureScreenshot", { fullPage: true });
  });
  root.querySelector('[data-shot="folder"]').addEventListener("click", () => {
    send("OpenScreenshotsFolder");
    send("ClosePopup");
  });
  send("ResizePopup", { width: 256, height: 156 });
}

function renderWebPanelsPopup(state) {
  const activeTab = (state.tabs || []).find((x) => x.id === state.active_tab_id);
  const canPinCurrent = Boolean(activeTab?.url && /^https?:\/\//i.test(activeTab.url));
  const panels = state.webPanels || state.web_panels || [];

  root.innerHTML = `
    <div style="padding:4px;">
      <div style="display:flex;align-items:center;justify-content:space-between;padding:4px 6px 8px;">
        <strong style="display:flex;align-items:center;gap:7px;font-size:14px;">${ICONS.panelRight}<span>${esc(t("webPanels"))}</span></strong>
        <button id="btnAddWebPanel" type="button" class="btn-sm" ${canPinCurrent ? "" : "disabled"} title="${esc(t("addCurrentWebPanel"))}" aria-label="${esc(t("addCurrentWebPanel"))}">${ICONS.plus}</button>
      </div>
      ${panels.length === 0
        ? `<div class="row-meta" style="padding:8px 6px;">${esc(t("noWebPanels"))}</div>`
        : panels.map((p, idx) => `
          <div class="webpanel-row">
            <button type="button" class="menu-item" data-panel-idx="${idx}">
              <span class="menu-item-label">${ICONS.globe}<span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(p.title || p.url)}</span></span>
            </button>
            <button type="button" class="btn-sm webpanel-remove" data-panel-del="${idx}" title="${esc(t("removeWebPanel"))}" aria-label="${esc(t("removeWebPanel"))}">${ICONS.close}</button>
          </div>
        `).join("")}
    </div>
  `;

  document.getElementById("btnAddWebPanel")?.addEventListener("click", () => {
    if (!canPinCurrent) return;
    send("AddWebPanel", { url: activeTab.url, title: activeTab.title || activeTab.host || activeTab.url });
  });
  root.querySelectorAll("[data-panel-idx]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const p = panels[Number(btn.dataset.panelIdx)];
      if (p) send("OpenSidePanelUrl", { url: p.url, title: p.title || p.url });
    });
  });
  root.querySelectorAll("[data-panel-del]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const p = panels[Number(btn.dataset.panelDel)];
      if (p) send("RemoveWebPanel", { url: p.url, id: p.id });
    });
  });
  send("ResizePopup", { width: 280, height: Math.min(360, 74 + Math.max(1, panels.length) * 34) });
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

  root.innerHTML = `
    <div style="padding:4px;">
      <div class="card" style="padding:10px 12px;margin-bottom:8px;">
        <div style="display:flex;align-items:center;gap:8px;font-weight:600;font-size:13.5px;">
          <span style="color:${url.startsWith("https://") ? "var(--shield)" : "var(--text-secondary)"};display:inline-flex;">${connIcon}</span>
          <span>${esc(host || t("internalPage"))}</span>
        </div>
        <div class="row-meta" style="margin-top:3px;">${esc(connText)}</div>
      </div>

      ${origin ? `
        <div class="popup-section-title">${esc(t("sitePermissions"))}</div>
        <div class="card" style="padding:6px 10px;margin-bottom:8px;">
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
          <button id="btnClearCookies" type="button" class="btn btn-danger" style="justify-content:center;height:30px;">
            ${esc(t("clearSiteCookies"))}
          </button>
        </div>
      ` : `<div class="row-meta" style="padding:8px 6px;">${esc(t("internalPage"))}</div>`}
    </div>
  `;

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
  document.getElementById("btnClearCookies")?.addEventListener("click", () => {
    send("ClearSiteCookies", { host });
  });
  send("ResizePopup", { width: 320, height: origin ? 421 : 140 });
}

function renderAdblock(state, ab) {
  const host = ab.current_host || t("internalPage");
  const canToggleSite = Boolean(ab.current_host);

  root.innerHTML = `
    <div class="shield-panel">
      <div class="shield-hero">
        <div>
          <div style="display:flex;align-items:center;gap:7px;font-weight:700;font-size:15px;">
            ${ab.enabled ? ICONS.shield : ICONS.shieldOff}
            <span>Ferox AdBlock</span>
          </div>
          <div class="row-meta">${esc(host)}</div>
        </div>
        <button id="btnGlobal" type="button" class="toggle-pill ${ab.enabled ? "on" : "off"}">
          ${ab.enabled ? t("adblockOn") : t("adblockOff")}
        </button>
      </div>

      <div class="shield-metrics-row">
        <div>
          <span class="stat-label">${esc(t("blockedPage"))}:</span>
          <strong style="color:var(--shield);margin-left:4px;">${ab.tab_blocked_count}</strong>
        </div>
        <div>
          <span class="stat-label">${esc(t("blockedTotal"))}:</span>
          <strong style="margin-left:4px;">${ab.total_blocked_count}</strong>
        </div>
      </div>

      ${canToggleSite ? `
      <button id="btnSite" type="button" class="btn" style="width:100%;justify-content:center;margin-bottom:8px;">
        ${ab.site_whitelisted ? esc(t("resumeSite", { host })) : esc(t("pauseSite", { host }))}
      </button>` : ""}

      <div class="popup-section-title">${esc(t("recentBlocked"))}</div>
      <div class="card" style="padding:4px 8px;max-height:130px;overflow:auto;">
        ${ab.recent_blocked.slice(0, 6).map((r) => `
          <div style="padding:5px 2px;border-bottom:1px solid var(--border);font-size:11.5px;">
            <div style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(r.url)}</div>
            <div class="row-meta">${esc(r.resource_type)}</div>
          </div>`).join("") || `<div class="row-meta" style="padding:8px;">${esc(t("noBlockedYet"))}</div>`}
      </div>

      <button id="btnManageAb" type="button" class="btn btn-primary" style="width:100%;justify-content:center;">
        ${esc(t("manageFilters"))}
      </button>
    </div>
  `;

  document.getElementById("btnGlobal").addEventListener("click", () => send("ToggleAdblockGlobal"));
  document.getElementById("btnSite")?.addEventListener("click", () => send("ToggleAdblockSite", { host: ab.current_host }));
  document.getElementById("btnManageAb").addEventListener("click", () => send("OpenInternalPage", { page: "adblock" }));
}

function renderExtensions(state) {
  const list = state.extensions;
  root.innerHTML = `
    <div style="padding:4px;">
      <div style="display:flex;align-items:center;justify-content:space-between;padding:4px 6px 10px;">
        <strong style="display:flex;align-items:center;gap:7px;font-size:15px;">${ICONS.puzzle}<span>${esc(t("extensions"))}</span></strong>
        <button id="btnExtMgr" type="button" class="btn-sm">${esc(t("manage"))}</button>
      </div>
      ${list.length === 0 ? `<div class="card row-meta" style="white-space:normal;">${esc(t("noExtensionsShort"))}</div>` : ""}
      ${list.map((ext) => `
        <div class="card" style="padding:10px;margin-bottom:8px;display:flex;align-items:center;gap:10px;">
          ${ext.icon_data_url
            ? `<img src="${ext.icon_data_url}" alt="" width="24" height="24" style="width:24px;height:24px;border-radius:5px;" />`
            : `<div class="ext-fallback" style="width:24px;height:24px;">${esc((ext.name || "E")[0])}</div>`}
          <div style="flex:1;min-width:0;">
            <div class="row-title">${esc(ext.name)}</div>
            <div class="row-meta">v${esc(ext.version)} ${ext.enabled ? "" : "• " + esc(t("disabledTag"))}</div>
          </div>
          ${ext.enabled && ext.popup_path ? `<button type="button" class="btn-sm" data-open="${esc(ext.id)}">${esc(t("open"))}</button>` : ""}
          <button type="button" class="btn-sm ${ext.pinned ? "active" : ""}" data-pin="${esc(ext.id)}" title="${esc(t("pinToggle"))}" aria-label="${esc(t("pinToggle"))}">${ICONS.pin}</button>
        </div>
      `).join("")}
      <div style="display:flex;gap:8px;margin-top:8px;">
        <button id="btnAddFolder" type="button" class="btn" style="flex:1;justify-content:center;">${ICONS.folder}<span>${esc(t("loadFolder"))}</span></button>
        <button id="btnAddPkg" type="button" class="btn" style="flex:1;justify-content:center;">${ICONS.package}<span>${esc(t("loadPackage"))}</span></button>
      </div>
    </div>
  `;
  document.getElementById("btnExtMgr").addEventListener("click", () => send("OpenInternalPage", { page: "extensions" }));
  document.getElementById("btnAddFolder").addEventListener("click", () => send("InstallExtensionFolder"));
  document.getElementById("btnAddPkg").addEventListener("click", () => send("InstallExtensionPackage"));
  root.querySelectorAll("[data-open]").forEach((b) => {
    b.addEventListener("click", () => send("OpenExtensionPopup", { id: b.dataset.open, anchor_x: 0, anchor_y: 0 }));
  });
  root.querySelectorAll("[data-pin]").forEach((b) => {
    b.addEventListener("click", () => send("TogglePinExtension", { id: b.dataset.pin }));
  });
}

function renderDownloads(state) {
  const dls = state.downloads.slice(0, 8);
  root.innerHTML = `
    <div style="padding:4px;">
      <div style="display:flex;align-items:center;justify-content:space-between;padding:4px 6px 10px;">
        <strong style="display:flex;align-items:center;gap:7px;font-size:15px;">${ICONS.download}<span>${esc(t("downloads"))}</span></strong>
        <button id="btnAllDl" type="button" class="btn-sm">${esc(t("viewAll"))}</button>
      </div>
      ${dls.length === 0 ? `<div class="card row-meta">${esc(t("noDownloads"))}</div>` : ""}
      ${dls.map((d) => {
        const pct = d.total_bytes > 0 ? Math.min(100, Math.round((d.received_bytes / d.total_bytes) * 100)) : 0;
        return `<div class="card" style="padding:10px;margin-bottom:8px;">
          <div class="row-title">${esc(d.filename)}</div>
          <div class="row-meta">${esc(dlStateLabel(d.state))} • ${formatBytes(d.received_bytes)}${d.total_bytes > 0 ? " / " + formatBytes(d.total_bytes) : ""}</div>
          ${d.state === "in_progress" ? `<div class="progress-bar" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${pct}"><div class="progress-fill" style="width:${pct}%"></div></div>` : ""}
          <div style="display:flex;gap:6px;margin-top:8px;">
            ${d.state === "completed" ? `<button type="button" class="btn-sm" data-open="${d.id}">${esc(t("openFile"))}</button><button type="button" class="btn-sm" data-folder="${d.id}">${esc(t("openFolder"))}</button>` : ""}
            ${d.state === "in_progress" ? `<button type="button" class="btn-sm" data-pause="${d.id}">${esc(t("pause"))}</button><button type="button" class="btn-sm" data-cancel="${d.id}">${esc(t("cancel"))}</button>` : ""}
            ${d.state === "paused" ? `<button type="button" class="btn-sm" data-resume="${d.id}">${esc(t("resume"))}</button><button type="button" class="btn-sm" data-cancel="${d.id}">${esc(t("cancel"))}</button>` : ""}
          </div>
        </div>`;
      }).join("")}
    </div>
  `;
  document.getElementById("btnAllDl").addEventListener("click", () => send("OpenInternalPage", { page: "downloads" }));
  root.querySelectorAll("[data-open]").forEach((b) => b.addEventListener("click", () => send("OpenDownloadFile", { id: Number(b.dataset.open) })));
  root.querySelectorAll("[data-folder]").forEach((b) => b.addEventListener("click", () => send("ShowDownloadInFolder", { id: Number(b.dataset.folder) })));
  root.querySelectorAll("[data-pause]").forEach((b) => b.addEventListener("click", () => send("PauseDownload", { id: Number(b.dataset.pause) })));
  root.querySelectorAll("[data-resume]").forEach((b) => b.addEventListener("click", () => send("ResumeDownload", { id: Number(b.dataset.resume) })));
  root.querySelectorAll("[data-cancel]").forEach((b) => b.addEventListener("click", () => send("CancelDownload", { id: Number(b.dataset.cancel) })));
}

function fmtMediaTime(sec) {
  const s = Math.max(0, Math.floor(sec || 0));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const rem = s % 60;
  const pad = (v) => String(v).padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(rem)}` : `${m}:${pad(rem)}`;
}

function renderMediaPopup(state) {
  if (mediaRangeDragging) return;
  const sessions = state.media_sessions || [];

  root.innerHTML = `
    <div style="padding:4px;">
      <div style="display:flex;align-items:center;justify-content:space-between;padding:4px 6px 10px;gap:8px;">
        <strong style="display:flex;align-items:center;gap:7px;font-size:15px;">${ICONS.media}<span>${esc(t("mediaTitle"))}</span></strong>
        <span class="badge">${sessions.length}</span>
      </div>
      ${sessions.length === 0
        ? `<div class="media-empty">${ICONS.media}<span>${esc(t("mediaEmpty"))}</span></div>`
        : sessions.map((m) => {
          const dur = m.duration > 0 ? Math.ceil(m.duration) : 0;
          const cur = dur > 0 ? Math.min(dur, Math.floor(m.current_time || 0)) : 0;
          const vol = Math.round((m.volume ?? 1) * 100);
          const rate = m.playback_rate || 1;
          const rates = [0.75, 1, 1.25, 1.5, 2];
          return `
            <div class="card media-card" data-media-tab="${m.tab_id}">
              <div class="media-card-head">
                <button type="button" class="media-title-btn" data-switch-tab="${m.tab_id}" title="${esc(t("mediaJumpTab"))}">
                  <div class="row-title">${esc(m.title || m.tab_title)}</div>
                  <div class="row-meta">${esc(m.artist ? `${m.artist} • ${m.host}` : m.host || m.tab_title)}</div>
                </button>
                <div style="display:flex;gap:4px;flex-shrink:0;align-items:center;">
                  ${m.in_miniplayer ? `<span class="badge" style="color:var(--accent);border-color:var(--accent);">${esc(t("mediaMiniplayerBadge"))}</span>` : ""}
                  <span class="badge" style="${m.is_playing ? "color:var(--shield);" : ""}">${esc(m.is_live ? t("mediaLiveBadge") : m.is_playing ? t("mediaPlayingBadge") : t("mediaPausedBadge"))}</span>
                </div>
              </div>

              <div class="media-seek-row">
                <span class="media-time">${m.is_live ? esc(t("mediaLiveBadge")) : fmtMediaTime(cur)}</span>
                <input type="range" class="media-range" data-seek-tab="${m.tab_id}"
                       min="0" max="${dur > 0 ? dur : 100}" step="1" value="${cur}"
                       ${m.is_live || dur <= 0 ? "disabled" : ""}
                       aria-label="${esc(t("mediaTitle"))} timeline" />
                <span class="media-time">${m.is_live || dur <= 0 ? "--:--" : fmtMediaTime(dur)}</span>
              </div>

              <div class="media-transport">
                <button type="button" class="btn-sm" data-act="prev" data-tid="${m.tab_id}" title="${esc(t("mediaPrev"))}" aria-label="${esc(t("mediaPrev"))}">${ICONS.skipBack}</button>
                <button type="button" class="btn-sm" data-act="seek_rel" data-val="-10" data-tid="${m.tab_id}" title="${esc(t("mediaBack10"))}" aria-label="${esc(t("mediaBack10"))}">${ICONS.rewind10}</button>
                <button type="button" class="media-play-btn" data-act="toggle_play" data-tid="${m.tab_id}" title="${esc(m.is_playing ? t("mediaPausedBadge") : t("mediaPlayingBadge"))}" aria-label="${esc(m.is_playing ? t("mediaPausedBadge") : t("mediaPlayingBadge"))}">${m.is_playing ? ICONS.pause : ICONS.play}</button>
                <button type="button" class="btn-sm" data-act="seek_rel" data-val="10" data-tid="${m.tab_id}" title="${esc(t("mediaFwd10"))}" aria-label="${esc(t("mediaFwd10"))}">${ICONS.forward10}</button>
                <button type="button" class="btn-sm" data-act="next" data-tid="${m.tab_id}" title="${esc(t("mediaNext"))}" aria-label="${esc(t("mediaNext"))}">${ICONS.skipForward}</button>
                <button type="button" class="btn-sm ${m.in_miniplayer ? "active" : ""}" data-mp-toggle="${m.tab_id}" style="margin-left:auto;display:inline-flex;align-items:center;gap:4px;" title="${esc(m.in_miniplayer ? t("mediaReturnTab") : t("mediaOpenMiniplayer"))}" aria-label="${esc(m.in_miniplayer ? t("mediaReturnTab") : t("mediaOpenMiniplayer"))}">${ICONS.pip}<span>${esc(m.in_miniplayer ? t("mediaReturnTab") : "Miniplayer")}</span></button>
              </div>

              <div class="media-util-row">
                <button type="button" class="btn-sm" data-act="toggle_mute" data-tid="${m.tab_id}" title="${esc(m.is_muted ? t("unmuteTab") : t("muteTab"))}" aria-label="${esc(m.is_muted ? t("unmuteTab") : t("muteTab"))}">${m.is_muted ? ICONS.mute : ICONS.volume}</button>
                <input type="range" class="media-range" style="flex:1;" data-vol-tab="${m.tab_id}"
                       min="0" max="100" step="1" value="${m.is_muted ? 0 : vol}"
                       aria-label="${esc(t("mediaVolume"))}" />
                <select class="select-input media-speed-select" data-rate-tab="${m.tab_id}" aria-label="${esc(t("mediaSpeed"))}">
                  ${rates.map((r) => `<option value="${r}" ${Math.abs(rate - r) < 0.05 ? "selected" : ""}>${r}x</option>`).join("")}
                </select>
              </div>
            </div>
          `;
        }).join("")}
    </div>
  `;

  root.querySelectorAll("[data-switch-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      send("SwitchTab", { tab_id: Number(btn.dataset.switchTab) });
      send("ClosePopup");
    });
  });
  root.querySelectorAll("[data-act][data-tid]").forEach((btn) => {
    btn.addEventListener("click", () => {
      send("MediaControl", {
        tab_id: Number(btn.dataset.tid),
        action: btn.dataset.act,
        value: Number(btn.dataset.val || 0),
      });
    });
  });
  root.querySelectorAll("[data-mp-toggle]").forEach((btn) => {
    btn.addEventListener("click", () => {
      send("ToggleMiniplayer", { tab_id: Number(btn.dataset.mpToggle) });
    });
  });
  root.querySelectorAll("[data-seek-tab]").forEach((inp) => {
    const startDrag = () => { mediaRangeDragging = true; };
    const endDrag = () => { mediaRangeDragging = false; };
    inp.addEventListener("pointerdown", startDrag);
    inp.addEventListener("pointerup", endDrag);
    inp.addEventListener("blur", endDrag);
    inp.addEventListener("change", () => {
      mediaRangeDragging = false;
      send("MediaControl", {
        tab_id: Number(inp.dataset.seekTab),
        action: "seek_abs",
        value: Number(inp.value || 0),
      });
    });
  });
  root.querySelectorAll("[data-vol-tab]").forEach((inp) => {
    const startDrag = () => { mediaRangeDragging = true; };
    const endDrag = () => { mediaRangeDragging = false; };
    inp.addEventListener("pointerdown", startDrag);
    inp.addEventListener("pointerup", endDrag);
    inp.addEventListener("blur", endDrag);
    inp.addEventListener("input", () => {
      send("MediaControl", {
        tab_id: Number(inp.dataset.volTab),
        action: "set_volume",
        value: Number(inp.value || 0) / 100,
      });
    });
    inp.addEventListener("change", endDrag);
  });
  root.querySelectorAll("[data-rate-tab]").forEach((sel) => {
    sel.addEventListener("change", () => {
      send("MediaControl", {
        tab_id: Number(sel.dataset.rateTab),
        action: "set_rate",
        value: Number(sel.value || 1),
      });
    });
  });

  const targetH = sessions.length === 0 ? 156 : Math.min(520, 62 + sessions.length * 176);
  send("ResizePopup", { width: 380, height: targetH });
}

function renderMenu(state) {
  const activeTab = state.tabs.find((x) => x.id === state.active_tab_id);
  const zoomPct = Math.round((activeTab?.zoom_factor || 1.0) * 100);
  const sidePanelOpen = Boolean(state.sidePanelOpen ?? state.side_panel_open);
  const panels = state.webPanels || state.web_panels || [];
  const canPinCurrent = Boolean(activeTab?.url && /^https?:\/\//i.test(activeTab.url));

  root.innerHTML = `<div role="menu">
    <button type="button" role="menuitem" class="menu-item" data-act="newtab"><span class="menu-item-label">${ICONS.plus}<span>${esc(t("newTab"))}</span></span><span class="menu-shortcut">Ctrl+T</span></button>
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
    <button type="button" role="menuitem" class="menu-item" data-page="settings"><span class="menu-item-label">${ICONS.settings}<span>${esc(t("settings"))}</span></span></button>
  </div>`;
  root.querySelectorAll("[data-page]").forEach((b) => {
    b.addEventListener("click", () => send("OpenInternalPage", { page: b.dataset.page }));
  });
  root.querySelector('[data-act="newtab"]').addEventListener("click", () => send("NewTab", { url: null, private: false }));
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
    send("CaptureScreenshot", { fullPage: false });
  });
  root.querySelector('[data-act="shot-full"]').addEventListener("click", () => {
    send("ClosePopup");
    send("CaptureScreenshot", { fullPage: true });
  });
  root.querySelector('[data-act="print"]').addEventListener("click", () => send("PrintPage"));
  root.querySelector('[data-act="fs"]').addEventListener("click", () => send("ToggleFullscreen"));
  root.querySelector('[data-act="devtools"]').addEventListener("click", () => send("OpenDevTools"));
  send("ResizePopup", { width: 295, height: Math.min(680, 620 + Math.min(panels.length, 5) * 32) });
}

function renderTabContext(state, tabId) {
  const tab = state.tabs.find((x) => x.id === tabId);
  if (!tab) return;
  const inSplit = Boolean(state.is_split_active && (tab.id === state.split_left_id || tab.id === state.split_right_id));
  const otherWss = (state.workspaces || []).filter((w) => w.id !== (tab.workspace_id || "default"));

  root.innerHTML = `<div role="menu">
    <button type="button" role="menuitem" class="menu-item" data-act="dup"><span>${esc(t("dupTab"))}</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="copy_clean_url"><span class="menu-item-label">${ICONS.link}<span>${esc(t("copyCleanUrl"))}</span></span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="pin"><span>${esc(tab.is_pinned ? t("unpinTab") : t("pinTab"))}</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="mute"><span>${esc(tab.is_muted ? t("unmuteTab") : t("muteTab"))}</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="miniplayer"><span class="menu-item-label">${ICONS.pip}<span>${esc(tab.in_miniplayer ? t("mediaReturnTab") : t("mediaOpenMiniplayer"))}</span></span></button>
    ${inSplit
      ? `<button type="button" role="menuitem" class="menu-item" data-act="unsplit"><span class="menu-item-label">${ICONS.split}<span>${esc(t("splitClose"))}</span></span></button>`
      : `<button type="button" role="menuitem" class="menu-item" data-act="splitwith" ${tab.id === state.active_tab_id ? "disabled" : ""}><span class="menu-item-label">${ICONS.split}<span>${esc(t("splitWithTab"))}</span></span></button>`}
    <button type="button" role="menuitem" class="menu-item" data-act="sleep" ${tab.id === state.active_tab_id ? "disabled" : ""}><span class="menu-item-label">${ICONS.sleep}<span>${esc(t("sleepTab"))}</span></span></button>
    ${otherWss.length > 0 ? `
      <div class="menu-sep" role="separator"></div>
      <div class="popup-section-title">${esc(t("wsMoveTab"))}</div>
      ${otherWss.map((w) => `<button type="button" role="menuitem" class="menu-item" data-move-ws="${esc(w.id)}"><span class="menu-item-label"><span style="display:inline-flex;color:${esc(w.color)};">${ICONS[w.icon] || ICONS.compass}</span><span>${esc(w.name)}</span></span></button>`).join("")}
    ` : ""}
    <div class="menu-sep" role="separator"></div>
    <button type="button" role="menuitem" class="menu-item" data-act="reopen"><span>${esc(t("reopenTab"))}</span><span class="menu-shortcut">Ctrl+Shift+T</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="close" style="color:var(--danger);"><span>${esc(t("closeTabItem"))}</span><span class="menu-shortcut">Ctrl+W</span></button>
  </div>`;
  root.querySelector('[data-act="dup"]').addEventListener("click", () => { send("DuplicateTab", { tab_id: tabId }); send("ClosePopup"); });
  root.querySelector('[data-act="copy_clean_url"]')?.addEventListener("click", () => { send("CopyCleanUrl", { tab_id: tabId }); send("ClosePopup"); });
  root.querySelector('[data-act="pin"]').addEventListener("click", () => { send("PinTab", { tab_id: tabId }); send("ClosePopup"); });
  root.querySelector('[data-act="mute"]').addEventListener("click", () => { send("ToggleMuteTab", { tab_id: tabId }); send("ClosePopup"); });
  root.querySelector('[data-act="miniplayer"]')?.addEventListener("click", () => send("ToggleMiniplayer", { tab_id: tabId }));
  root.querySelector('[data-act="splitwith"]')?.addEventListener("click", () => send("SplitWithTab", { tab_id: tabId }));
  root.querySelector('[data-act="unsplit"]')?.addEventListener("click", () => send("CloseSplitView"));
  root.querySelector('[data-act="sleep"]').addEventListener("click", () => { send("SleepTab", { tab_id: tabId }); send("ClosePopup"); });
  root.querySelectorAll("[data-move-ws]").forEach((b) => {
    b.addEventListener("click", () => send("MoveTabToWorkspace", { tab_id: tabId, workspace_id: b.dataset.moveWs }));
  });
  root.querySelector('[data-act="reopen"]').addEventListener("click", () => { send("ReopenClosedTab"); send("ClosePopup"); });
  root.querySelector('[data-act="close"]').addEventListener("click", () => { send("CloseTab", { tab_id: tabId }); send("ClosePopup"); });

  const extraH = otherWss.length > 0 ? 34 + otherWss.length * 34 : 0;
  send("ResizePopup", { width: 245, height: 346 + extraH });
}

function formatBytes(b) {
  if (!b || b <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let idx = 0;
  let val = b;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx++;
  }
  return `${val.toFixed(idx === 0 ? 0 : 1)} ${units[idx]}`;
}

window.chrome.webview.addEventListener("message", (ev) => {
  const msg = ev.data;
  if (!msg || !msg.type) return;
  if (msg.type === "PopupMode") {
    const p = msg.payload;
    renderPopup(p.kind, p.state, p.adblock, p.suggestions, null);
    root.classList.remove("popup-enter");
    void root.offsetWidth;
    root.classList.add("popup-enter");
  } else if (msg.type === "OmniboxSuggestions" && currentKind === "omnibox") {
    renderOmnibox(msg.payload.items, msg.payload.selected);
  } else if (
    msg.type === "StateUpdate" &&
    currentKind &&
    currentKind !== "palette" &&
    currentKind !== "workspaces" &&
    lastAdblock
  ) {
    renderPopup(currentKind, msg.payload, lastAdblock, []);
  }
});

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    e.preventDefault();
    send("ClosePopup");
  } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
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

send("PopupReady");
