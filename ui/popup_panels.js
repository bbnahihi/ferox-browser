const fmtMediaTime = window.FEROX_FMT_MEDIA_TIME;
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
    { act: "new_window", title: t("cmdNewWindow"), shortcut: "Ctrl+N", icon: ICONS.plus },
    { act: "split_toggle", title: t("cmdToggleSplit"), shortcut: "Ctrl+Shift+S", icon: ICONS.split },
    ...(state.is_split_active ? [{ act: "split_swap", title: t("cmdSwapSplit"), shortcut: "", icon: ICONS.swap }] : []),
    { act: "new_workspace", title: t("cmdNewWorkspace"), shortcut: "", icon: ICONS.layers },
    { act: "toggle_sidebar", title: t("cmdToggleSidebar"), shortcut: "Ctrl+Alt+S", icon: ICONS.sidebar },
    { act: "toggle_side_panel", title: t("cmdSidePanel"), shortcut: "Ctrl+Alt+P", icon: ICONS.panelRight, run: () => send("ToggleSidePanel") },
    ...(state.has_pin ? [{ act: "lock_browser", title: t("cmdLockBrowser"), shortcut: "Ctrl+Shift+L", icon: ICONS.lock, run: () => send("LockBrowser") }] : []),
    { act: "burn_session", title: t("cmdBurnSession"), shortcut: "", icon: ICONS.flame, run: () => send("BurnSession") },
    { act: "toggle_reader", title: t("cmdReaderMode"), shortcut: "Ctrl+Alt+R", icon: ICONS.bookOpen, run: () => send("ToggleReaderMode") },
    { act: "capture_visible", title: t("cmdCaptureVisible"), shortcut: "Ctrl+Shift+X", icon: ICONS.camera, run: () => { send("ClosePopup"); send("CaptureScreenshot", { full_page: false }); } },
    { act: "capture_full", title: t("cmdCaptureFullPage"), shortcut: "", icon: ICONS.fullscreen, run: () => { send("ClosePopup"); send("CaptureScreenshot", { full_page: true }); } },
    { act: "toggle_auto_hide_top", title: t("cmdToggleAutoHideTop"), shortcut: "Ctrl+Alt+T", icon: ICONS.pin },
    { act: "copy_clean_url", title: t("cmdCopyCleanUrl"), shortcut: "Ctrl+Shift+C", icon: ICONS.shield },
    { act: "copy_markdown_link", title: t("copyMarkdownLink"), shortcut: "", icon: ICONS.clipboard },
    { act: "hard_reload", title: t("hardReload"), shortcut: "Ctrl+Shift+R", icon: ICONS.reload },
    { act: "mute_active_tab", title: t("cmdMuteTab"), shortcut: "Ctrl+M", icon: ICONS.volume },
    { act: "bookmark_all_tabs", title: t("bookmarkAllTabs"), shortcut: "Ctrl+Shift+D", icon: ICONS.star },
    { act: "close_duplicates", title: t("closeDuplicateTabs"), shortcut: "", icon: ICONS.layers },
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
    { act: "open_passwords", title: t("cmdPasswords"), shortcut: "", icon: ICONS.key },
    { act: "open_extensions", title: t("cmdExtensions"), shortcut: "", icon: ICONS.puzzle },
    { act: "open_adblock", title: t("cmdAdblock"), shortcut: "", icon: ICONS.shield },
    { act: "open_settings", title: t("cmdSettings"), shortcut: "", icon: ICONS.settings },
    { act: "sync_now", title: t("cmdSyncNow"), shortcut: "", icon: ICONS.reload, run: () => send("SyncNow") },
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
      root.querySelectorAll("[data-ws-ic]").forEach((el) => el.classList.toggle("active", el === b));
    });
  });
  root.querySelectorAll("[data-ws-col]").forEach((b) => {
    b.addEventListener("click", () => {
      newWsColor = b.dataset.wsCol;
      root.querySelectorAll("[data-ws-col]").forEach((el) => el.classList.toggle("active", el === b));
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
    send("CaptureScreenshot", { full_page: false });
  });
  root.querySelector('[data-shot="full"]').addEventListener("click", () => {
    send("ClosePopup");
    send("CaptureScreenshot", { full_page: true });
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
  const panels = state.web_panels || [];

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
  const list = state.extensions || [];
  root.innerHTML = `
    <div style="padding:4px;">
      <div style="display:flex;align-items:center;justify-content:space-between;padding:4px 6px 10px;">
        <strong style="display:flex;align-items:center;gap:7px;font-size:15px;">${ICONS.puzzle}<span>${esc(t("extensions"))}</span></strong>
        <button id="btnExtMgr" type="button" class="btn-sm">${esc(t("manage"))}</button>
      </div>
      ${list.length === 0 ? `<div class="card row-meta" style="white-space:normal;">${esc(t("noExtensionsShort"))}</div>` : ""}
      ${list.map((ext) => `
        <div class="card" style="padding:10px;margin-bottom:8px;display:flex;align-items:center;gap:10px;">
          ${typeof ext.icon_data_url === "string" && ext.icon_data_url.startsWith("data:image/")
            ? `<img src="${esc(ext.icon_data_url)}" alt="" width="24" height="24" style="width:24px;height:24px;border-radius:5px;" />`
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
  const dls = (state.downloads || []).slice(0, 8);
  root.innerHTML = `
    <div style="padding:4px;">
      <div style="display:flex;align-items:center;justify-content:space-between;padding:4px 6px 10px;">
        <strong style="display:flex;align-items:center;gap:7px;font-size:15px;">${ICONS.download}<span>${esc(t("downloads"))}</span></strong>
        <button id="btnAllDl" type="button" class="btn-sm">${esc(t("viewAll"))}</button>
      </div>
      ${dls.length === 0 ? `<div class="card row-meta">${esc(t("noDownloads"))}</div>` : ""}
      ${dls.map((d) => {
        const pct = d.total_bytes > 0 ? Math.min(100, Math.round((d.received_bytes / d.total_bytes) * 100)) : 0;
        const riskLevel = d.risk_level || "safe";
        const riskBadge = riskLevel === "danger"
          ? `<span class="risk-badge danger">${esc(t("dlRiskDanger"))}</span>`
          : riskLevel === "warn"
          ? `<span class="risk-badge warn">${esc(t("dlRiskWarn"))}</span>`
          : "";
        return `<div class="card" style="padding:10px;margin-bottom:8px;">
          <div class="row-title" style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;"><span>${esc(d.filename)}</span>${riskBadge}</div>
          <div class="row-meta">${esc(dlStateLabel(d.state))} • ${formatBytes(d.received_bytes)}${d.total_bytes > 0 ? " / " + formatBytes(d.total_bytes) : ""}</div>
          ${d.risk_reason ? `<div class="row-meta" style="color:var(--${riskLevel === "danger" ? "danger" : "warn"});white-space:normal;margin-top:3px;">${esc(d.risk_reason)}</div>` : ""}
          ${d.state === "in_progress" ? `<div class="progress-bar" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${pct}"><div class="progress-fill" style="width:${pct}%"></div></div>` : ""}
          <div style="display:flex;gap:6px;margin-top:8px;">
            ${d.state === "pending_confirm" ? `<button type="button" class="btn-sm" data-approve="${d.id}">${esc(t("dlKeepBtn"))}</button><button type="button" class="btn-sm btn-danger" data-cancel="${d.id}">${esc(t("dlDiscardBtn"))}</button>` : ""}
            ${d.state === "completed" ? `<button type="button" class="btn-sm" data-open="${d.id}">${esc(t("openFile"))}</button><button type="button" class="btn-sm" data-folder="${d.id}">${esc(t("openFolder"))}</button>` : ""}
            ${d.state === "in_progress" ? `<button type="button" class="btn-sm" data-pause="${d.id}">${esc(t("pause"))}</button><button type="button" class="btn-sm" data-cancel="${d.id}">${esc(t("cancel"))}</button>` : ""}
            ${d.state === "paused" ? `<button type="button" class="btn-sm" data-resume="${d.id}">${esc(t("resume"))}</button><button type="button" class="btn-sm" data-cancel="${d.id}">${esc(t("cancel"))}</button>` : ""}
          </div>
        </div>`;
      }).join("")}
    </div>
  `;
  document.getElementById("btnAllDl").addEventListener("click", () => send("OpenInternalPage", { page: "downloads" }));
  root.querySelectorAll("[data-approve]").forEach((b) => b.addEventListener("click", () => send("ApproveDownload", { id: Number(b.dataset.approve) })));
  root.querySelectorAll("[data-open]").forEach((b) => b.addEventListener("click", () => send("OpenDownloadFile", { id: Number(b.dataset.open) })));
  root.querySelectorAll("[data-folder]").forEach((b) => b.addEventListener("click", () => send("ShowDownloadInFolder", { id: Number(b.dataset.folder) })));
  root.querySelectorAll("[data-pause]").forEach((b) => b.addEventListener("click", () => send("PauseDownload", { id: Number(b.dataset.pause) })));
  root.querySelectorAll("[data-resume]").forEach((b) => b.addEventListener("click", () => send("ResumeDownload", { id: Number(b.dataset.resume) })));
  root.querySelectorAll("[data-cancel]").forEach((b) => b.addEventListener("click", () => send("CancelDownload", { id: Number(b.dataset.cancel) })));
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
                ${m.in_miniplayer ? `<button type="button" class="btn-sm" data-mp-hide="${m.tab_id}" style="margin-left:auto;display:inline-flex;align-items:center;gap:4px;" title="${esc(t("mediaHideKeepPlaying"))}" aria-label="${esc(t("mediaHideKeepPlaying"))}">${ICONS.down}</button>` : ""}
                <button type="button" class="btn-sm ${m.in_miniplayer ? "active" : ""}" data-mp-toggle="${m.tab_id}" style="${m.in_miniplayer ? "" : "margin-left:auto;"}display:inline-flex;align-items:center;gap:4px;" title="${esc(m.in_miniplayer ? t("mediaReturnTab") : t("mediaOpenMiniplayer"))}" aria-label="${esc(m.in_miniplayer ? t("mediaReturnTab") : t("mediaOpenMiniplayer"))}">${ICONS.pip}<span>${esc(m.in_miniplayer ? t("mediaReturnTab") : "Miniplayer")}</span></button>
              </div>

              <div class="media-util-row">
                <button type="button" class="btn-sm" data-act="toggle_mute" data-tid="${m.tab_id}" title="${esc(m.is_muted ? t("unmuteTab") : t("muteTab"))}" aria-label="${esc(m.is_muted ? t("unmuteTab") : t("muteTab"))}">${m.is_muted ? ICONS.mute : ICONS.volume}</button>
                <input type="range" class="media-range ${m.is_muted ? "muted" : ""}" style="flex:1;" data-vol-tab="${m.tab_id}"
                       min="0" max="100" step="1" value="${vol}"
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
  root.querySelectorAll("[data-mp-hide]").forEach((btn) => {
    btn.addEventListener("click", () => {
      send("CloseMiniplayer", { pause: false, focus_tab: false });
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

function renderPasswordsPopup(state) {
  const prompt = state.pending_password_prompt || null;
  const creds = state.active_site_passwords || [];

  root.innerHTML = `
    <div style="padding:4px;display:flex;flex-direction:column;gap:8px;">
      <div style="display:flex;align-items:center;justify-content:space-between;padding:2px 4px;">
        <strong style="display:flex;align-items:center;gap:7px;font-size:14px;">${ICONS.key}<span>${esc(t("passwords"))}</span></strong>
        <button id="btnPwManageAll" type="button" class="btn-sm">${esc(t("pwManageAll"))}</button>
      </div>
      ${prompt ? `
        <div class="card" style="padding:10px;border-color:var(--border-focus);display:flex;flex-direction:column;gap:6px;">
          <div class="row-title">${esc(t(prompt.is_update ? "pwUpdatePromptTitle" : "pwSavePromptTitle", { host: prompt.host || prompt.origin }))}</div>
          <div class="row-meta">${esc(prompt.username || "—")} • ••••••••</div>
          <div style="display:flex;gap:8px;margin-top:4px;">
            <button id="btnPwConfirmSave" type="button" class="btn btn-primary" style="flex:1;justify-content:center;">${esc(t("pwSaveBtn"))}</button>
            <button id="btnPwDismissSave" type="button" class="btn">${esc(t("pwDismissBtn"))}</button>
          </div>
        </div>
      ` : ""}
      ${creds.length === 0 && !prompt
        ? `<div class="card row-meta" style="white-space:normal;">${esc(t("pwNoSiteLogins"))}</div>`
        : creds.map((c) => `
          <div class="card" style="padding:8px 10px;display:flex;align-items:center;gap:8px;">
            <div style="flex:1;min-width:0;">
              <div class="row-title" style="display:flex;align-items:center;gap:6px;">
                <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(c.username || c.origin)}</span>
                ${c.exact === false ? `<span class="badge" style="font-size:10px;padding:1px 6px;">${esc(t("pwSubdomainMatch"))}</span>` : ""}
              </div>
              <div class="row-meta">${esc(c.origin)}</div>
            </div>
            <button type="button" class="btn-sm" data-pw-fill="${c.id}">${esc(t("pwFillBtn"))}</button>
            <button type="button" class="btn-sm" data-pw-copy="${c.id}">${esc(t("pwCopyPass"))}</button>
          </div>
        `).join("")}
    </div>
  `;

  document.getElementById("btnPwManageAll")?.addEventListener("click", () => send("OpenInternalPage", { page: "passwords" }));
  document.getElementById("btnPwConfirmSave")?.addEventListener("click", () => send("ConfirmPendingPasswordSave", { save: true }));
  document.getElementById("btnPwDismissSave")?.addEventListener("click", () => send("ConfirmPendingPasswordSave", { save: false }));
  root.querySelectorAll("[data-pw-fill]").forEach((b) => {
    b.addEventListener("click", () => send("FillSavedPassword", { id: Number(b.dataset.pwFill) }));
  });
  root.querySelectorAll("[data-pw-copy]").forEach((b) => {
    b.addEventListener("click", () => send("CopySavedPassword", { id: Number(b.dataset.pwCopy) }));
  });

  const targetH = 62 + (prompt ? 116 : 0) + (creds.length > 0 ? creds.length * 60 : (!prompt ? 56 : 0));
  send("ResizePopup", { width: 330, height: Math.min(460, Math.max(130, targetH)) });
}

function renderPermissionPromptPopup(_state, prompt) {
  if (!prompt) return;
  const kindMeta = {
    camera: { labelKey: "permKindCamera", icon: ICONS.camera },
    microphone: { labelKey: "permKindMic", icon: ICONS.mic },
    geolocation: { labelKey: "permKindLocation", icon: ICONS.mapPin },
    notifications: { labelKey: "permKindNotifications", icon: ICONS.bell },
    clipboard_read: { labelKey: "permKindClipboard", icon: ICONS.clipboard },
    autoplay: { labelKey: "permKindAutoplay", icon: ICONS.play },
    local_fonts: { labelKey: "permKindFonts", icon: ICONS.info },
    midi: { labelKey: "permKindMidi", icon: ICONS.media },
    sensors: { labelKey: "permKindSensors", icon: ICONS.compass },
    file_read_write: { labelKey: "permKindFiles", icon: ICONS.folder },
    multiple_automatic_downloads: { labelKey: "permKindDownloads", icon: ICONS.download },
    window_management: { labelKey: "permKindWindows", icon: ICONS.layers },
  };
  const meta = kindMeta[prompt.kind] || { labelKey: "permKindUnknown", icon: ICONS.shield };
  const hostLabel = prompt.host || prompt.origin || "this site";

  root.innerHTML = `
    <div class="prompt-popup" role="dialog" aria-modal="true" aria-labelledby="permPromptTitle">
      <div class="prompt-header">
        <span class="prompt-icon">${meta.icon}</span>
        <div style="min-width:0;flex:1;">
          <div class="prompt-kicker">${ICONS.flame}<span>${esc(t("permPromptHeader"))}</span></div>
          <div id="permPromptTitle" class="prompt-host">${esc(hostLabel)}</div>
        </div>
      </div>
      <div class="prompt-body">${esc(t("permPromptAsk", { host: hostLabel, perm: t(meta.labelKey) }))}</div>
      ${prompt.is_private
        ? `<div class="row-meta" style="white-space:normal;">${esc(t("permPromptPrivateHint"))}</div>`
        : `<label class="prompt-remember"><input id="permRememberCb" type="checkbox" checked /><span>${esc(t("permPromptRemember"))}</span></label>`}
      <div class="prompt-actions">
        <button id="btnPermDeny" type="button" class="btn btn-danger">${esc(t("permPromptDeny"))}</button>
        <button id="btnPermAllow" type="button" class="btn btn-primary">${esc(t("permPromptAllow"))}</button>
      </div>
    </div>
  `;

  const rememberEl = document.getElementById("permRememberCb");
  const allowBtn = document.getElementById("btnPermAllow");
  const denyBtn = document.getElementById("btnPermDeny");
  allowBtn?.addEventListener("click", () => {
    send("RespondPermissionPrompt", {
      id: prompt.id,
      allow: true,
      remember: Boolean(rememberEl?.checked && !prompt.is_private),
    });
  });
  denyBtn?.addEventListener("click", () => {
    send("RespondPermissionPrompt", {
      id: prompt.id,
      allow: false,
      remember: Boolean(rememberEl?.checked && !prompt.is_private),
    });
  });
  allowBtn?.focus();

  const h = Math.min(300, Math.max(176, (root.scrollHeight || 190) + 10));
  send("ResizePopup", { width: 360, height: h });
}

function renderScriptDialogPopup(_state, prompt) {
  if (!prompt) return;
  const hostLabel = prompt.host || prompt.origin || "this page";
  const headerKey = prompt.kind === "confirm"
    ? "sdConfirmHeader"
    : prompt.kind === "prompt"
    ? "sdPromptHeader"
    : prompt.kind === "beforeunload"
    ? "sdBeforeUnloadHeader"
    : "sdAlertHeader";
  const msgText = prompt.kind === "beforeunload" && !prompt.message
    ? t("sdBeforeUnloadFallback")
    : prompt.message;
  const isPrompt = prompt.kind === "prompt";
  const isAlert = prompt.kind === "alert";
  const okLabel = prompt.kind === "beforeunload" ? t("sdLeave") : t("sdOk");
  const cancelLabel = prompt.kind === "beforeunload" ? t("sdStay") : t("sdCancel");

  root.innerHTML = `
    <div class="prompt-popup" role="dialog" aria-modal="true" aria-labelledby="sdDialogTitle">
      <div class="prompt-header">
        <span class="prompt-icon">${ICONS.flame}</span>
        <div style="min-width:0;flex:1;">
          <div class="prompt-kicker"><span>${esc(t("errBrandLabel"))}</span></div>
          <div id="sdDialogTitle" class="prompt-host">${esc(t(headerKey, { host: hostLabel }))}</div>
        </div>
      </div>
      <div class="sd-message">${esc(msgText || "")}</div>
      ${isPrompt ? `<input id="sdPromptInput" class="text-input" type="text" value="${esc(prompt.default_text || "")}" style="width:100%;" />` : ""}
      <div class="prompt-actions">
        ${!isAlert ? `<button id="btnSdCancel" type="button" class="btn">${esc(cancelLabel)}</button>` : ""}
        <button id="btnSdOk" type="button" class="btn btn-primary">${esc(okLabel)}</button>
      </div>
    </div>
  `;

  const inputEl = document.getElementById("sdPromptInput");
  const okBtn = document.getElementById("btnSdOk");
  const cancelBtn = document.getElementById("btnSdCancel");

  const submitOk = () => {
    send("RespondScriptDialog", {
      id: prompt.id,
      accepted: true,
      result_text: inputEl ? inputEl.value : "",
    });
  };
  const submitCancel = () => {
    send("RespondScriptDialog", {
      id: prompt.id,
      accepted: false,
      result_text: "",
    });
  };

  okBtn?.addEventListener("click", submitOk);
  cancelBtn?.addEventListener("click", submitCancel);
  if (inputEl) {
    inputEl.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        submitOk();
      }
    });
    inputEl.focus();
    inputEl.select();
  } else {
    okBtn?.focus();
  }

  const h = Math.min(420, Math.max(168, (root.scrollHeight || 200) + 10));
  send("ResizePopup", { width: 420, height: h });
}

send("PopupReady");
