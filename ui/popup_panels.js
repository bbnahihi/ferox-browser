const fmtMediaTime = window.FEROX_FMT_MEDIA_TIME;
let paletteSelected = 0;

window.addEventListener("pointerup", () => { mediaRangeDragging = false; });
window.addEventListener("pointercancel", () => { mediaRangeDragging = false; });
window.addEventListener("blur", () => { mediaRangeDragging = false; });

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
      meta: ws.id === state.active_workspace_id ? t("activeLabel") : "",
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
    { act: "burn_session", title: t("cmdBurnSession"), shortcut: "", icon: ICONS.flame, confirmFirst: true, run: () => send("BurnSession") },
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
      confirmFirst: Boolean(a.confirmFirst),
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
  let burnArmed = false;
  let burnArmTimer = null;
  paletteSelected = 0;

  const invokeEntry = (entry) => {
    if (!entry) return;
    if (entry.confirmFirst && !burnArmed) {
      burnArmed = true;
      clearTimeout(burnArmTimer);
      burnArmTimer = setTimeout(() => {
        burnArmed = false;
        paintList();
      }, 3000);
      paintList();
      return;
    }
    burnArmed = false;
    clearTimeout(burnArmTimer);
    entry.run();
  };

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
    listEl.innerHTML = filtered.map((it, idx) => {
      const armedRow = Boolean(it.confirmFirst && burnArmed);
      return `
      <button type="button" class="menu-item ${idx === paletteSelected ? "selected" : ""} ${armedRow ? "confirming" : ""}" role="option" aria-selected="${idx === paletteSelected ? "true" : "false"}" data-pidx="${idx}">
        <span class="menu-item-label" style="flex:1;">
          ${it.icon}
          <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(armedRow ? t("burnConfirmCmd") : it.title)}</span>
        </span>
        <span class="badge">${esc(it.group)}</span>
        ${it.meta ? `<span class="menu-shortcut" style="max-width:130px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(it.meta)}</span>` : ""}
      </button>
    `;
    }).join("") || `<div class="row-meta" style="padding:10px;">${esc(t("paletteEmpty"))}</div>`;

    listEl.querySelectorAll("[data-pidx]").forEach((btn) => {
      btn.addEventListener("click", () => {
        invokeEntry(filtered[Number(btn.dataset.pidx)]);
      });
    });
    listEl.querySelector(".selected")?.scrollIntoView({ block: "nearest" });
    send("ResizePopup", { width: 520, height: Math.min(440, Math.max(120, filtered.length * 36 + 72)) });
  };

  paintList();
  inputEl.focus();
  inputEl.addEventListener("input", () => {
    burnArmed = false;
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
      invokeEntry(filtered[paletteSelected] || filtered[0]);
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
  resizeContextPopup(350, 410);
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
  resizeContextPopup(350, 390);
}

function formatDlSpeedEta(d, speedMap) {
  if (!d || d.state !== "in_progress") {
    speedMap.delete(d?.id);
    return "";
  }
  const now = Date.now();
  const prev = speedMap.get(d.id);
  let bps = prev?.bps || 0;
  if (prev) {
    const dt = (now - prev.ts) / 1000;
    const db = (d.received_bytes || 0) - prev.bytes;
    if (dt >= 0.35 && db >= 0) {
      const inst = db / dt;
      bps = prev.bps > 0 ? prev.bps * 0.65 + inst * 0.35 : inst;
      speedMap.set(d.id, { bytes: d.received_bytes || 0, ts: now, bps });
    }
  } else {
    speedMap.set(d.id, { bytes: d.received_bytes || 0, ts: now, bps: 0 });
  }
  if (bps < 1024) return "";
  const speedText = `${formatBytes(bps)}/s`;
  if (d.total_bytes > 0 && d.received_bytes < d.total_bytes) {
    const remSec = Math.max(1, Math.round((d.total_bytes - d.received_bytes) / bps));
    const etaStr = remSec >= 3600
      ? `${Math.floor(remSec / 3600)}h ${Math.floor((remSec % 3600) / 60)}m`
      : remSec >= 60
      ? `${Math.floor(remSec / 60)}m ${remSec % 60}s`
      : `${remSec}s`;
    return `${speedText} • ${t("dlEtaLeft", { t: etaStr })}`;
  }
  return speedText;
}

function renderDownloads(state) {
  const allDls = Array.isArray(state.downloads) ? state.downloads : cachedPopupDownloads;
  const dls = allDls.slice(0, 8);
  const askSave = Boolean(state?.settings?.ask_where_to_save);
  root.innerHTML = `
    <div style="padding:4px;">
      <div style="display:flex;align-items:center;justify-content:space-between;padding:4px 6px 8px;gap:6px;">
        <strong style="display:flex;align-items:center;gap:7px;font-size:15px;">${ICONS.download}<span>${esc(t("downloads"))}</span></strong>
        <div style="display:flex;gap:5px;">
          <button id="btnOpenDlDir" type="button" class="btn-sm" title="${esc(t("dlOpenFolderBtn"))}" aria-label="${esc(t("dlOpenFolderBtn"))}">${ICONS.folder}</button>
          <button id="btnAllDl" type="button" class="btn-sm">${esc(t("viewAll"))}</button>
        </div>
      </div>
      <label class="dl-ask-toggle" style="margin:0 2px 8px;">
        <input id="popupDlAskSave" type="checkbox" ${askSave ? "checked" : ""} />
        <span>${esc(t("dlAskSaveShort"))}</span>
      </label>
      ${dls.length === 0 ? `<div class="card row-meta">${esc(t("noDownloads"))}</div>` : ""}
      ${dls.map((d) => {
        const pct = d.total_bytes > 0 ? Math.min(100, Math.round((d.received_bytes / d.total_bytes) * 100)) : 0;
        const speedEta = formatDlSpeedEta(d, popupDlSpeedMap);
        const riskLevel = d.risk_level || "safe";
        const riskBadge = riskLevel === "danger"
          ? `<span class="risk-badge danger">${esc(t("dlRiskDanger"))}</span>`
          : riskLevel === "warn"
          ? `<span class="risk-badge warn">${esc(t("dlRiskWarn"))}</span>`
          : "";
        const canRetry = d.state === "interrupted" && /^https?:\/\//i.test(d.url || "");
        return `<div class="card" style="padding:10px;margin-bottom:8px;">
          <div class="row-title" style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;"><span>${esc(d.filename)}</span>${riskBadge}</div>
          <div class="row-meta">${esc(dlStateLabel(d.state))}${d.total_bytes > 0 && (d.state === "in_progress" || d.state === "paused") ? ` (${pct}%)` : ""} • ${formatBytes(d.received_bytes)}${d.total_bytes > 0 ? " / " + formatBytes(d.total_bytes) : ""}${speedEta ? " • " + esc(speedEta) : ""}</div>
          ${d.risk_reason ? `<div class="row-meta" style="color:var(--${riskLevel === "danger" ? "danger" : "warn"});white-space:normal;margin-top:3px;">${esc(d.risk_reason)}</div>` : ""}
          ${(d.state === "in_progress" || d.state === "paused") ? `<div class="progress-bar" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${pct}"><div class="progress-fill${d.state === "paused" ? " paused" : ""}" style="width:${pct}%"></div></div>` : ""}
          <div class="dl-row-actions" style="margin-top:8px;">
            ${d.state === "pending_confirm" ? `<button type="button" class="btn-sm" data-approve="${d.id}">${esc(t("dlKeepBtn"))}</button><button type="button" class="btn-sm btn-danger" data-cancel="${d.id}">${esc(t("dlDiscardBtn"))}</button>` : ""}
            ${d.state === "completed" ? `<button type="button" class="btn-sm" data-open="${d.id}">${esc(t("openFile"))}</button><button type="button" class="btn-sm" data-folder="${d.id}">${esc(t("openFolder"))}</button><button type="button" class="btn-sm" data-remove="${d.id}">${esc(t("dlRemove"))}</button>` : ""}
            ${d.state === "in_progress" ? `<button type="button" class="btn-sm" data-pause="${d.id}">${esc(t("pause"))}</button><button type="button" class="btn-sm" data-cancel="${d.id}">${esc(t("cancel"))}</button>` : ""}
            ${d.state === "paused" ? `<button type="button" class="btn-sm" data-resume="${d.id}">${esc(t("resume"))}</button><button type="button" class="btn-sm" data-cancel="${d.id}">${esc(t("cancel"))}</button>` : ""}
            ${d.state === "interrupted" ? `${canRetry ? `<button type="button" class="btn-sm" data-retry="${d.id}">${esc(t("dlRetry"))}</button>` : ""}<button type="button" class="btn-sm" data-remove="${d.id}">${esc(t("dlRemove"))}</button>` : ""}
          </div>
        </div>`;
      }).join("")}
    </div>
  `;
  document.getElementById("btnOpenDlDir")?.addEventListener("click", () => send("OpenDownloadsFolder"));
  document.getElementById("btnAllDl").addEventListener("click", () => send("OpenInternalPage", { page: "downloads" }));
  document.getElementById("popupDlAskSave")?.addEventListener("change", (e) => {
    send("SetAskWhereToSave", { enabled: Boolean(e.target.checked) });
  });
  root.querySelectorAll("[data-approve]").forEach((b) => b.addEventListener("click", () => send("ApproveDownload", { id: Number(b.dataset.approve) })));
  root.querySelectorAll("[data-open]").forEach((b) => b.addEventListener("click", () => send("OpenDownloadFile", { id: Number(b.dataset.open) })));
  root.querySelectorAll("[data-folder]").forEach((b) => b.addEventListener("click", () => send("ShowDownloadInFolder", { id: Number(b.dataset.folder) })));
  root.querySelectorAll("[data-pause]").forEach((b) => b.addEventListener("click", () => send("PauseDownload", { id: Number(b.dataset.pause) })));
  root.querySelectorAll("[data-resume]").forEach((b) => b.addEventListener("click", () => send("ResumeDownload", { id: Number(b.dataset.resume) })));
  root.querySelectorAll("[data-cancel]").forEach((b) => b.addEventListener("click", () => send("CancelDownload", { id: Number(b.dataset.cancel) })));
  root.querySelectorAll("[data-retry]").forEach((b) => b.addEventListener("click", () => send("RetryDownload", { id: Number(b.dataset.retry) })));
  root.querySelectorAll("[data-remove]").forEach((b) => b.addEventListener("click", () => send("RemoveDownload", { id: Number(b.dataset.remove) })));
  resizeContextPopup(368, 430);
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
                <button type="button" class="media-play-btn" data-act="toggle_play" data-tid="${m.tab_id}" title="${esc(m.is_playing ? t("mediaPauseAction") : t("mediaPlayAction"))}" aria-label="${esc(m.is_playing ? t("mediaPauseAction") : t("mediaPlayAction"))}">${m.is_playing ? ICONS.pause : ICONS.play}</button>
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

function renderMemoryPopup(state) {
  const mem = state.memory || { total_bytes: 0, process_count: 0, entries: [] };
  const totalBytes = Number(mem.total_bytes || 0);
  const usedMb = Math.round(totalBytes / 1048576);
  const fmtRam = (bytes) => {
    if (!bytes || bytes <= 0) return "0 MB";
    if (bytes >= 1073741824) return `${(bytes / 1073741824).toFixed(2)} GB`;
    return `${Math.max(1, Math.round(bytes / 1048576))} MB`;
  };

  const limitMb = Number(state.settings?.memory_limit_mb || 0);
  const pct = limitMb > 0 ? Math.min(100, Math.round((usedMb / limitMb) * 100)) : 0;
  const isHigh = limitMb > 0 && usedMb >= limitMb;
  const isWarn = !isHigh && limitMb > 0 && usedMb >= limitMb * 0.8;

  const tabs = state.tabs || [];
  const sleepingTabs = tabs.filter((tb) => tb.is_sleeping).length;
  const activeTabs = Math.max(0, tabs.length - sleepingTabs);
  const sleepableTabs = tabs.filter((tb) => (
    !tb.is_pinned
    && !tb.is_sleeping
    && !tb.is_playing_audio
    && tb.id !== state.active_tab_id
    && tb.id !== state.split_left_id
    && tb.id !== state.split_right_id
    && !tb.in_miniplayer
    && !(tb.url || "").startsWith("ferox://")
  )).length;

  const procLabel = (kind) => {
    if (kind === "app") return t("memProcApp");
    if (kind === "browser") return t("memProcBrowser");
    if (kind === "renderer") return t("memProcRenderer");
    if (kind === "gpu") return t("memProcGpu");
    if (kind === "utility") return t("memProcUtility");
    return t("memProcOther");
  };

  const entries = Array.isArray(mem.entries) ? mem.entries : [];
  const maxEntryBytes = entries.reduce((m, e) => Math.max(m, Number(e.bytes || 0)), 1);

  root.innerHTML = `
    <div class="popup-panel mem-popup">
      <div class="popup-header">
        <div class="popup-title">${ICONS.memory}<span>${esc(t("memPopupTitle"))}</span></div>
        <button id="btnRefreshMem" type="button" class="icon-btn" title="${esc(t("memRefreshBtn"))}" aria-label="${esc(t("memRefreshBtn"))}">${ICONS.reload}</button>
      </div>

      <div class="mem-hero">
        <div class="mem-hero-top">
          <div>
            <div class="mem-hero-label">${esc(t("memTotalLabel"))}</div>
            <div class="mem-hero-val">${esc(fmtRam(totalBytes))}</div>
          </div>
          <span class="badge">${esc(t("memProcCount", { n: mem.process_count || 0 }))}</span>
        </div>

        <div class="mem-ceiling-row">
          <span>${esc(t("memCeilingLabel"))}</span>
          <span class="${isHigh ? "mem-text-high" : isWarn ? "mem-text-warn" : ""}">
            ${esc(limitMb > 0 ? t("memCeilingProgress", { used: usedMb, limit: limitMb }) : t("memCeilingOff"))}
          </span>
        </div>
        ${limitMb > 0 ? `
          <div class="mem-bar-track">
            <div class="mem-bar-fill ${isHigh ? "high" : isWarn ? "warn" : ""}" style="width:${pct}%"></div>
          </div>
        ` : ""}

        <div class="mem-stats-row">
          <span class="mem-stat-chip">${esc(t("memTabsActive", { n: activeTabs }))}</span>
          <span class="mem-stat-chip">${ICONS.sleep}<span>${esc(t("memTabsSleeping", { n: sleepingTabs }))}</span></span>
        </div>
      </div>

      <button id="btnSleepBgTabs" type="button" class="btn btn-primary mem-sleep-btn" ${sleepableTabs === 0 ? "disabled" : ""}>
        ${ICONS.sleep}
        <span>${esc(sleepableTabs > 0 ? t("memSleepAllBtn", { n: sleepableTabs }) : t("memNoSleepableTabs"))}</span>
      </button>

      <div class="mem-proc-heading">${esc(t("memProcessBreakdown"))}</div>
      <div class="mem-proc-list">
        ${entries.map((ent) => {
          const share = Math.max(4, Math.round((Number(ent.bytes || 0) / maxEntryBytes) * 100));
          return `
            <div class="mem-proc-row">
              <div class="mem-proc-meta">
                <span class="mem-proc-name">${esc(procLabel(ent.kind))} <em>×${ent.count || 1}</em></span>
                <span class="mem-proc-size">${esc(fmtRam(ent.bytes || 0))}</span>
              </div>
              <div class="mem-proc-track"><div class="mem-proc-bar" style="width:${share}%"></div></div>
            </div>
          `;
        }).join("")}
      </div>

      <div class="popup-footer">
        <button id="btnMemSettings" type="button" class="btn" style="width:100%;">
          ${ICONS.settings}<span>${esc(t("memOpenSettings"))}</span>
        </button>
      </div>
    </div>
  `;

  document.getElementById("btnRefreshMem")?.addEventListener("click", () => send("RefreshMemoryStats"));
  document.getElementById("btnSleepBgTabs")?.addEventListener("click", () => send("SleepAllBackgroundTabs"));
  document.getElementById("btnMemSettings")?.addEventListener("click", () => {
    send("OpenInternalPage", { page: "settings" });
    send("ClosePopup");
  });

  const targetH = Math.min(500, (limitMb > 0 ? 276 : 254) + entries.length * 36);
  send("ResizePopup", { width: 340, height: targetH });
}

function renderPasswordsPopup(state) {
  const vs = state.vault_status || { pin_protected: false, unlocked: true };
  const isVaultLocked = Boolean(vs.pin_protected && !vs.unlocked);
  const isVaultUnavailable = Boolean(!vs.pin_protected && !vs.unlocked);
  const prompt = state.pending_password_prompt || null;
  const creds = state.active_site_passwords || [];

  if (isVaultUnavailable) {
    root.innerHTML = `
      <div style="padding:4px;display:flex;flex-direction:column;gap:8px;">
        <div style="display:flex;align-items:center;justify-content:space-between;padding:2px 4px;">
          <strong style="display:flex;align-items:center;gap:7px;font-size:14px;">${ICONS.lock}<span>${esc(t("pwUnavailableTitle"))}</span></strong>
          <button id="btnPwManageAll" type="button" class="btn-sm">${esc(t("pwManageAll"))}</button>
        </div>
        <div class="card" style="padding:10px;margin-bottom:0;">
          <div class="row-meta" style="white-space:normal;color:var(--danger);">${esc(t("pwUnavailableSub"))}</div>
        </div>
      </div>
    `;
    document.getElementById("btnPwManageAll")?.addEventListener("click", () => send("OpenInternalPage", { page: "passwords" }));
    const h = Math.min(460, Math.max(145, Math.ceil(root.scrollHeight) + 16));
    send("ResizePopup", { width: 330, height: h });
    return;
  }

  if (isVaultLocked) {
    root.innerHTML = `
      <div style="padding:4px;display:flex;flex-direction:column;gap:8px;">
        <div style="display:flex;align-items:center;justify-content:space-between;padding:2px 4px;">
          <strong style="display:flex;align-items:center;gap:7px;font-size:14px;">${ICONS.lock}<span>${esc(t("pwLockedTitle"))}</span></strong>
          <button id="btnPwManageAll" type="button" class="btn-sm">${esc(t("pwManageAll"))}</button>
        </div>
        <div class="card" style="padding:10px;margin-bottom:0;display:flex;flex-direction:column;gap:8px;">
          <div class="row-meta" style="white-space:normal;">${esc(t("pwPopupLockedHint"))}</div>
          <form id="pwPopupUnlockForm" style="display:flex;flex-direction:column;gap:6px;">
            <input id="pwPopupUnlockPin" type="password" maxlength="64" autocomplete="off" class="text-input" placeholder="${esc(t("pwUnlockPinPlaceholder"))}" required style="width:100%;" />
            <div id="pwPopupUnlockError" class="row-meta" style="color:var(--danger);min-height:14px;white-space:normal;"></div>
            <button type="submit" class="btn btn-primary" style="justify-content:center;">${ICONS.key}<span>${esc(t("pwUnlockBtn"))}</span></button>
          </form>
        </div>
      </div>
    `;
    document.getElementById("btnPwManageAll")?.addEventListener("click", () => send("OpenInternalPage", { page: "passwords" }));
    document.getElementById("pwPopupUnlockForm")?.addEventListener("submit", (e) => {
      e.preventDefault();
      const inputEl = document.getElementById("pwPopupUnlockPin");
      const errEl = document.getElementById("pwPopupUnlockError");
      const pin = inputEl?.value || "";
      if (!pin) return;
      if (errEl) errEl.textContent = "";
      send("UnlockVault", { pin });
    });
    document.getElementById("pwPopupUnlockPin")?.focus();
    const h = Math.min(460, Math.max(240, Math.ceil(root.scrollHeight) + 20));
    send("ResizePopup", { width: 330, height: h });
    return;
  }

  root.innerHTML = `
    <div style="padding:4px;display:flex;flex-direction:column;gap:8px;">
      <div style="display:flex;align-items:center;justify-content:space-between;padding:2px 4px;gap:6px;">
        <strong style="display:flex;align-items:center;gap:7px;font-size:14px;">${ICONS.key}<span>${esc(t("passwords"))}</span></strong>
        <div style="display:flex;align-items:center;gap:6px;">
          ${vs.pin_protected && vs.unlocked ? `<button id="btnPwPopupLock" type="button" class="btn-sm" title="${esc(t("pwLockVaultBtn"))}" aria-label="${esc(t("pwLockVaultBtn"))}">${ICONS.lock}</button>` : ""}
          <button id="btnPwManageAll" type="button" class="btn-sm">${esc(t("pwManageAll"))}</button>
        </div>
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

  document.getElementById("btnPwPopupLock")?.addEventListener("click", () => send("LockVault"));
  document.getElementById("btnPwManageAll")?.addEventListener("click", () => send("OpenInternalPage", { page: "passwords" }));
  document.getElementById("btnPwConfirmSave")?.addEventListener("click", () => send("ConfirmPendingPasswordSave", { save: true }));
  document.getElementById("btnPwDismissSave")?.addEventListener("click", () => send("ConfirmPendingPasswordSave", { save: false }));
  root.querySelectorAll("[data-pw-fill]").forEach((b) => {
    b.addEventListener("click", () => {
      if (pwClickIsDeliberate()) send("FillSavedPassword", { id: Number(b.dataset.pwFill) });
    });
  });
  root.querySelectorAll("[data-pw-copy]").forEach((b) => {
    b.addEventListener("click", () => {
      if (pwClickIsDeliberate()) send("CopySavedPassword", { id: Number(b.dataset.pwCopy) });
    });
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
  const isHung = prompt.kind === "unresponsive";
  const headerKey = prompt.kind === "confirm"
    ? "sdConfirmHeader"
    : prompt.kind === "prompt"
    ? "sdPromptHeader"
    : prompt.kind === "beforeunload"
    ? "sdBeforeUnloadHeader"
    : isHung
    ? "sdUnresponsiveHeader"
    : "sdAlertHeader";
  const msgText = prompt.kind === "beforeunload" && !prompt.message
    ? t("sdBeforeUnloadFallback")
    : isHung
    ? t("sdUnresponsiveBody")
    : prompt.message;
  const isPrompt = prompt.kind === "prompt";
  const isAlert = prompt.kind === "alert";
  const okLabel = prompt.kind === "beforeunload" ? t("sdLeave") : isHung ? t("sdStopPage") : t("sdOk");
  const cancelLabel = prompt.kind === "beforeunload" ? t("sdStay") : isHung ? t("sdWait") : t("sdCancel");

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
    // Enter must not throw away a page that may still recover.
    (isHung ? cancelBtn : okBtn)?.focus();
  }

  const h = Math.min(420, Math.max(168, (root.scrollHeight || 200) + 10));
  send("ResizePopup", { width: 420, height: h });
}

function resizeContextPopup(width, fallbackHeight) {
  const measured = root.scrollHeight ? Math.ceil(root.scrollHeight) + 18 : fallbackHeight;
  send("ResizePopup", { width, height: Math.min(680, Math.max(104, measured)) });
}

function isBarDefaultBmFolder(f) {
  const low = (f || "").trim().toLowerCase();
  return !low || low === "thanh dấu trang" || low === "bookmarks bar";
}

function normalizeBmFolderForSend(raw) {
  const trimmed = (raw || "").trim();
  return isBarDefaultBmFolder(trimmed) ? "Thanh dấu trang" : trimmed;
}

function renderBookmarkContext(state, bmId) {
  const bm = (state.bookmarks || []).find((x) => x.id === bmId);
  if (!bm) {
    renderBookmarkBarContext(state);
    return;
  }
  const isWeb = /^https?:\/\//i.test(bm.url || "");
  let editing = false;

  const draw = () => {
    const safeTitle = (bm.title || bm.url || "").replace(/\[/g, "(").replace(/\]/g, ")");
    root.innerHTML = `<div role="menu">
      <div class="ctx-header">
        <div class="ctx-header-title">${ICONS.starFilled}<span>${esc(bm.title || bm.url)}</span></div>
        <div class="ctx-header-sub">${esc(cleanDisplayUrl(bm.url))}</div>
      </div>
      ${editing ? `
        <form id="ctxBmEditForm" class="ctx-inline-form">
          <input id="ctxBmTitle" type="text" class="text-input" value="${esc(bm.title || "")}" placeholder="${esc(t("bmTitlePlaceholder"))}" maxlength="160" />
          <input id="ctxBmUrl" type="text" class="text-input" value="${esc(bm.url || "")}" placeholder="${esc(t("bmUrlPlaceholder"))}" maxlength="2048" />
          <input id="ctxBmFolder" type="text" class="text-input" value="${esc(isBarDefaultBmFolder(bm.folder) ? t("bookmarksBar") : (bm.folder || "").trim())}" placeholder="${esc(t("bmFolderPlaceholder"))}" maxlength="64" />
          <div class="ctx-inline-actions">
            <button type="button" id="ctxBmCancel" class="btn-sm">${esc(t("bmCancel"))}</button>
            <button type="submit" class="btn-sm btn-primary">${esc(t("bmSaveEdit"))}</button>
          </div>
        </form>
      ` : `
        <button type="button" role="menuitem" class="menu-item" data-act="open_new"><span class="menu-item-label">${ICONS.plus}<span>${esc(t("bmOpenNewTab"))}</span></span></button>
        <button type="button" role="menuitem" class="menu-item" data-act="open_bg"><span class="menu-item-label">${ICONS.arrowRight}<span>${esc(t("ctxOpenBgTab"))}</span></span></button>
        <button type="button" role="menuitem" class="menu-item" data-act="open_priv"><span class="menu-item-label">${ICONS.incognito}<span>${esc(t("ctxOpenPrivateTab"))}</span></span></button>
        <button type="button" role="menuitem" class="menu-item" data-act="open_win"><span class="menu-item-label">${ICONS.externalLink}<span>${esc(t("ctxOpenNewWindow"))}</span></span></button>
        ${isWeb ? `
          <button type="button" role="menuitem" class="menu-item" data-act="open_glance"><span class="menu-item-label">${ICONS.eye}<span>${esc(t("ctxOpenGlance"))}</span></span></button>
          <button type="button" role="menuitem" class="menu-item" data-act="open_panel"><span class="menu-item-label">${ICONS.panelRight}<span>${esc(t("ctxOpenSidePanel"))}</span></span></button>
        ` : ""}
        <div class="menu-sep" role="separator"></div>
        <button type="button" role="menuitem" class="menu-item" data-act="edit"><span class="menu-item-label">${ICONS.edit}<span>${esc(t("ctxEditBookmark"))}</span></span></button>
        <button type="button" role="menuitem" class="menu-item" data-act="copy_url"><span class="menu-item-label">${ICONS.link}<span>${esc(t("copyCleanUrl"))}</span></span></button>
        <button type="button" role="menuitem" class="menu-item" data-act="copy_md"><span class="menu-item-label">${ICONS.clipboard}<span>${esc(t("copyMarkdownLink"))}</span></span></button>
        <div class="menu-sep" role="separator"></div>
        <button type="button" role="menuitem" class="menu-item danger-text" data-act="delete"><span class="menu-item-label">${ICONS.trash}<span>${esc(t("ctxDeleteBookmark"))}</span></span></button>
        <div class="menu-sep" role="separator"></div>
        <button type="button" role="menuitem" class="menu-item" data-act="manage"><span class="menu-item-label">${ICONS.folder}<span>${esc(t("ctxManageBookmarks"))}</span></span><span class="menu-shortcut">Ctrl+Shift+O</span></button>
        <button type="button" role="menuitem" class="menu-item" data-act="hide_bar"><span class="menu-item-label">${ICONS.eyeOff}<span>${esc(t("ctxHideBookmarksBar"))}</span></span><span class="menu-shortcut">Ctrl+Shift+B</span></button>
      `}
    </div>`;

    if (editing) {
      const form = document.getElementById("ctxBmEditForm");
      const titleIn = document.getElementById("ctxBmTitle");
      const urlIn = document.getElementById("ctxBmUrl");
      const folderIn = document.getElementById("ctxBmFolder");
      document.getElementById("ctxBmCancel")?.addEventListener("click", () => {
        editing = false;
        draw();
      });
      form?.addEventListener("submit", (e) => {
        e.preventDefault();
        const urlVal = (urlIn?.value || "").trim();
        if (!urlVal) {
          urlIn?.focus();
          return;
        }
        send("UpdateBookmark", {
          id: bm.id,
          title: (titleIn?.value || "").trim() || urlVal,
          url: urlVal,
          folder: normalizeBmFolderForSend(folderIn?.value),
        });
        send("ClosePopup");
      });
      titleIn?.focus();
      titleIn?.select();
      resizeContextPopup(296, 230);
      return;
    }

    root.querySelector('[data-act="open_new"]')?.addEventListener("click", () => send("NewTab", { url: bm.url, private: false, active: true }));
    root.querySelector('[data-act="open_bg"]')?.addEventListener("click", () => send("NewTab", { url: bm.url, private: false, active: false }));
    root.querySelector('[data-act="open_priv"]')?.addEventListener("click", () => send("NewTab", { url: bm.url, private: true, active: true }));
    root.querySelector('[data-act="open_win"]')?.addEventListener("click", () => send("NewWindow", { url: bm.url }));
    root.querySelector('[data-act="open_glance"]')?.addEventListener("click", () => send("OpenGlance", { url: bm.url }));
    root.querySelector('[data-act="open_panel"]')?.addEventListener("click", () => {
      send("OpenSidePanelUrl", { url: bm.url, title: bm.title || bm.url });
      send("ClosePopup");
    });
    root.querySelector('[data-act="edit"]')?.addEventListener("click", () => {
      editing = true;
      draw();
    });
    root.querySelector('[data-act="copy_url"]')?.addEventListener("click", () => {
      send("CopyText", { text: bm.url, clean_url: true, toast: t("ctxCopiedUrl") });
      send("ClosePopup");
    });
    root.querySelector('[data-act="copy_md"]')?.addEventListener("click", () => {
      send("CopyText", { text: `[${safeTitle}](${bm.url})`, clean_url: false, toast: t("ctxCopiedMd") });
      send("ClosePopup");
    });
    root.querySelector('[data-act="delete"]')?.addEventListener("click", () => {
      send("DeleteBookmark", { id: bm.id });
      send("ClosePopup");
    });
    root.querySelector('[data-act="manage"]')?.addEventListener("click", () => send("OpenInternalPage", { page: "bookmarks" }));
    root.querySelector('[data-act="hide_bar"]')?.addEventListener("click", () => {
      send("ToggleBookmarksBar");
      send("ClosePopup");
    });
    resizeContextPopup(276, 440);
  };

  draw();
}

function renderBookmarkBarContext(state) {
  const activeTab = (state.tabs || []).find((x) => x.id === state.active_tab_id);
  const canBookmarkCur = Boolean(activeTab && /^https?:\/\//i.test(activeTab.url || ""));
  const bmCount = (state.bookmarks || []).length;
  let adding = false;

  const draw = () => {
    root.innerHTML = `<div role="menu">
      ${adding ? `
        <div class="popup-section-title">${esc(t("ctxAddBookmarkNew"))}</div>
        <form id="ctxBmAddForm" class="ctx-inline-form">
          <input id="ctxBmAddTitle" type="text" class="text-input" value="${esc(canBookmarkCur ? (activeTab.title || "") : "")}" placeholder="${esc(t("bmTitlePlaceholder"))}" maxlength="160" />
          <input id="ctxBmAddUrl" type="text" class="text-input" value="${esc(canBookmarkCur ? (activeTab.url || "") : "")}" placeholder="${esc(t("bmUrlPlaceholder"))}" maxlength="2048" />
          <input id="ctxBmAddFolder" type="text" class="text-input" value="" placeholder="${esc(t("bmFolderPlaceholder"))}" maxlength="64" />
          <div class="ctx-inline-actions">
            <button type="button" id="ctxBmAddCancel" class="btn-sm">${esc(t("bmCancel"))}</button>
            <button type="submit" class="btn-sm btn-primary">${esc(t("addBookmark"))}</button>
          </div>
        </form>
      ` : `
        ${bmCount === 0 ? `<div class="popup-section-title">${esc(t("ctxEmptyBarHint"))}</div>` : ""}
        <button type="button" role="menuitem" class="menu-item" data-act="toggle_cur" ${canBookmarkCur ? "" : "disabled"}><span class="menu-item-label">${state.current_is_bookmarked ? ICONS.starFilled : ICONS.star}<span>${esc(state.current_is_bookmarked ? t("bookmarkRemove") : t("ctxAddCurrentPage"))}</span></span><span class="menu-shortcut">Ctrl+D</span></button>
        <button type="button" role="menuitem" class="menu-item" data-act="add_new"><span class="menu-item-label">${ICONS.plus}<span>${esc(t("ctxAddBookmarkNew"))}</span></span></button>
        <button type="button" role="menuitem" class="menu-item" data-act="bookmark_all"><span class="menu-item-label">${ICONS.layers}<span>${esc(t("bookmarkAllTabs"))}</span></span></button>
        <button type="button" role="menuitem" class="menu-item" data-act="open_all" ${bmCount === 0 ? "disabled" : ""}><span class="menu-item-label">${ICONS.externalLink}<span>${esc(t("ctxOpenAllBar"))}</span></span></button>
        <div class="menu-sep" role="separator"></div>
        <button type="button" role="menuitem" class="menu-item" data-act="manage"><span class="menu-item-label">${ICONS.folder}<span>${esc(t("ctxManageBookmarks"))}</span></span><span class="menu-shortcut">Ctrl+Shift+O</span></button>
        <button type="button" role="menuitem" class="menu-item" data-act="import_html"><span class="menu-item-label">${ICONS.importIcon}<span>${esc(t("importHtml"))}</span></span></button>
        <button type="button" role="menuitem" class="menu-item" data-act="export_html"><span class="menu-item-label">${ICONS.exportIcon}<span>${esc(t("exportHtml"))}</span></span></button>
        <div class="menu-sep" role="separator"></div>
        <button type="button" role="menuitem" class="menu-item" data-act="hide_bar"><span class="menu-item-label">${ICONS.eyeOff}<span>${esc(t("ctxHideBookmarksBar"))}</span></span><span class="menu-shortcut">Ctrl+Shift+B</span></button>
      `}
    </div>`;

    if (adding) {
      const form = document.getElementById("ctxBmAddForm");
      const titleIn = document.getElementById("ctxBmAddTitle");
      const urlIn = document.getElementById("ctxBmAddUrl");
      const folderIn = document.getElementById("ctxBmAddFolder");
      document.getElementById("ctxBmAddCancel")?.addEventListener("click", () => {
        adding = false;
        draw();
      });
      form?.addEventListener("submit", (e) => {
        e.preventDefault();
        const urlVal = (urlIn?.value || "").trim();
        if (!urlVal) {
          urlIn?.focus();
          return;
        }
        send("AddBookmark", {
          title: (titleIn?.value || "").trim() || urlVal,
          url: urlVal,
          folder: normalizeBmFolderForSend(folderIn?.value),
        });
        send("ClosePopup");
      });
      (canBookmarkCur ? titleIn : urlIn)?.focus();
      resizeContextPopup(296, 215);
      return;
    }

    root.querySelector('[data-act="toggle_cur"]')?.addEventListener("click", () => {
      send("ToggleBookmark");
      send("ClosePopup");
    });
    root.querySelector('[data-act="add_new"]')?.addEventListener("click", () => {
      adding = true;
      draw();
    });
    root.querySelector('[data-act="bookmark_all"]')?.addEventListener("click", () => {
      send("BookmarkAllTabs");
      send("ClosePopup");
    });
    root.querySelector('[data-act="open_all"]')?.addEventListener("click", () => send("OpenBookmarksBarAll"));
    root.querySelector('[data-act="manage"]')?.addEventListener("click", () => send("OpenInternalPage", { page: "bookmarks" }));
    root.querySelector('[data-act="import_html"]')?.addEventListener("click", () => {
      send("ImportBookmarksHtml");
      send("ClosePopup");
    });
    root.querySelector('[data-act="export_html"]')?.addEventListener("click", () => {
      send("ExportBookmarksHtml");
      send("ClosePopup");
    });
    root.querySelector('[data-act="hide_bar"]')?.addEventListener("click", () => {
      send("ToggleBookmarksBar");
      send("ClosePopup");
    });
    resizeContextPopup(276, 325);
  };

  draw();
}

function renderOmniboxContext(state) {
  const activeTab = (state.tabs || []).find((x) => x.id === state.active_tab_id);
  const isWeb = Boolean(activeTab && /^https?:\/\//i.test(activeTab.url || ""));
  root.innerHTML = `<div role="menu">
    <button type="button" role="menuitem" class="menu-item" data-act="cut"><span class="menu-item-label">${ICONS.cut}<span>${esc(t("ctxCut"))}</span></span><span class="menu-shortcut">Ctrl+X</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="copy"><span class="menu-item-label">${ICONS.copy}<span>${esc(t("ctxCopy"))}</span></span><span class="menu-shortcut">Ctrl+C</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="copy_clean" ${isWeb ? "" : "disabled"}><span class="menu-item-label">${ICONS.link}<span>${esc(t("copyCleanUrl"))}</span></span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="copy_md" ${isWeb ? "" : "disabled"}><span class="menu-item-label">${ICONS.clipboard}<span>${esc(t("copyMarkdownLink"))}</span></span></button>
    <div class="menu-sep" role="separator"></div>
    <button type="button" role="menuitem" class="menu-item" data-act="paste"><span class="menu-item-label">${ICONS.clipboard}<span>${esc(t("ctxPaste"))}</span></span><span class="menu-shortcut">Ctrl+V</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="paste_go"><span class="menu-item-label">${ICONS.arrowRight}<span>${esc(t("ctxPasteAndGo"))}</span></span><span class="menu-shortcut">Ctrl+Shift+V</span></button>
    <div class="menu-sep" role="separator"></div>
    <button type="button" role="menuitem" class="menu-item" data-act="select_all"><span class="menu-item-label">${ICONS.check}<span>${esc(t("ctxSelectAll"))}</span></span><span class="menu-shortcut">Ctrl+A</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="clear"><span class="menu-item-label">${ICONS.close}<span>${esc(t("ctxClearAddress"))}</span></span></button>
  </div>`;

  root.querySelector('[data-act="cut"]')?.addEventListener("click", () => send("OmniboxContextAction", { action: "cut" }));
  root.querySelector('[data-act="copy"]')?.addEventListener("click", () => send("OmniboxContextAction", { action: "copy" }));
  root.querySelector('[data-act="copy_clean"]')?.addEventListener("click", () => {
    send("CopyCleanUrl", { tab_id: state.active_tab_id });
    send("ClosePopup");
  });
  root.querySelector('[data-act="copy_md"]')?.addEventListener("click", () => {
    send("CopyMarkdownLink", { tab_id: state.active_tab_id });
    send("ClosePopup");
  });
  root.querySelector('[data-act="paste"]')?.addEventListener("click", () => send("OmniboxContextAction", { action: "paste" }));
  root.querySelector('[data-act="paste_go"]')?.addEventListener("click", () => send("PasteAndGo"));
  root.querySelector('[data-act="select_all"]')?.addEventListener("click", () => send("OmniboxContextAction", { action: "select_all" }));
  root.querySelector('[data-act="clear"]')?.addEventListener("click", () => send("OmniboxContextAction", { action: "clear" }));
  resizeContextPopup(268, 315);
}

function renderReloadContext(state) {
  root.innerHTML = `<div role="menu">
    <button type="button" role="menuitem" class="menu-item" data-act="reload"><span class="menu-item-label">${ICONS.reload}<span>${esc(t("reloadTab"))}</span></span><span class="menu-shortcut">F5</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="hard_reload"><span class="menu-item-label">${ICONS.bolt}<span>${esc(t("ctxHardReload"))}</span></span><span class="menu-shortcut">Ctrl+Shift+R</span></button>
    <div class="menu-sep" role="separator"></div>
    <button type="button" role="menuitem" class="menu-item" data-act="reload_all"><span class="menu-item-label">${ICONS.layers}<span>${esc(t("ctxReloadAllTabs"))}</span></span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="dup"><span class="menu-item-label">${ICONS.plus}<span>${esc(t("dupTab"))}</span></span></button>
  </div>`;

  root.querySelector('[data-act="reload"]')?.addEventListener("click", () => { send("Reload"); send("ClosePopup"); });
  root.querySelector('[data-act="hard_reload"]')?.addEventListener("click", () => { send("HardReload"); send("ClosePopup"); });
  root.querySelector('[data-act="reload_all"]')?.addEventListener("click", () => send("ReloadAllWorkspaceTabs"));
  root.querySelector('[data-act="dup"]')?.addEventListener("click", () => {
    send("DuplicateTab", { tab_id: state.active_tab_id });
    send("ClosePopup");
  });
  resizeContextPopup(284, 175);
}

function renderToolbarContext(state) {
  const showBm = Boolean(state.settings?.show_bookmarks_bar);
  const collapsed = Boolean(state.settings?.sidebar_collapsed);
  const autoHide = Boolean(state.settings?.auto_hide_top_bar);
  root.innerHTML = `<div role="menu">
    <button type="button" role="menuitemcheckbox" aria-checked="${showBm}" class="menu-item" data-act="bmbar"><span class="menu-item-label">${ICONS.star}<span>${esc(showBm ? t("ctxHideBookmarksBar") : t("ctxShowBookmarksBar"))}</span></span>${showBm ? ICONS.check : ""}</button>
    <button type="button" role="menuitemcheckbox" aria-checked="${!collapsed}" class="menu-item" data-act="sidebar"><span class="menu-item-label">${ICONS.sidebar}<span>${esc(collapsed ? t("ctxShowSidebar") : t("ctxHideSidebar"))}</span></span>${!collapsed ? ICONS.check : ""}</button>
    <button type="button" role="menuitemcheckbox" aria-checked="${autoHide}" class="menu-item" data-act="autohide"><span class="menu-item-label">${ICONS.pin}<span>${esc(t("ctxAutoHideTopBar"))}</span></span>${autoHide ? ICONS.check : ""}</button>
    <div class="menu-sep" role="separator"></div>
    <button type="button" role="menuitem" class="menu-item" data-act="new_tab"><span class="menu-item-label">${ICONS.plus}<span>${esc(t("newTab"))}</span></span><span class="menu-shortcut">Ctrl+T</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="reopen"><span class="menu-item-label">${ICONS.clock}<span>${esc(t("reopenTab"))}</span></span><span class="menu-shortcut">Ctrl+Shift+T</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="bm_all"><span class="menu-item-label">${ICONS.layers}<span>${esc(t("bookmarkAllTabs"))}</span></span></button>
    <div class="menu-sep" role="separator"></div>
    <button type="button" role="menuitem" class="menu-item" data-act="palette"><span class="menu-item-label">${ICONS.command}<span>${esc(t("commandPalette"))}</span></span><span class="menu-shortcut">Ctrl+Shift+P</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="settings"><span class="menu-item-label">${ICONS.settings}<span>${esc(t("settings"))}</span></span></button>
  </div>`;

  root.querySelector('[data-act="bmbar"]')?.addEventListener("click", () => { send("ToggleBookmarksBar"); send("ClosePopup"); });
  root.querySelector('[data-act="sidebar"]')?.addEventListener("click", () => { send("ToggleSidebar"); send("ClosePopup"); });
  root.querySelector('[data-act="autohide"]')?.addEventListener("click", () => { send("ToggleAutoHideTopBar"); send("ClosePopup"); });
  root.querySelector('[data-act="new_tab"]')?.addEventListener("click", () => send("NewTab", { url: null, private: false }));
  root.querySelector('[data-act="reopen"]')?.addEventListener("click", () => { send("ReopenClosedTab"); send("ClosePopup"); });
  root.querySelector('[data-act="bm_all"]')?.addEventListener("click", () => { send("BookmarkAllTabs"); send("ClosePopup"); });
  root.querySelector('[data-act="palette"]')?.addEventListener("click", () => send("OpenCommandPalette"));
  root.querySelector('[data-act="settings"]')?.addEventListener("click", () => send("OpenInternalPage", { page: "settings" }));
  resizeContextPopup(276, 320);
}

function renderSidebarContext(state) {
  const collapsed = Boolean(state.settings?.sidebar_collapsed);
  root.innerHTML = `<div role="menu">
    <button type="button" role="menuitem" class="menu-item" data-act="new_tab"><span class="menu-item-label">${ICONS.plus}<span>${esc(t("newTab"))}</span></span><span class="menu-shortcut">Ctrl+T</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="private"><span class="menu-item-label">${ICONS.incognito}<span>${esc(t("privateTab"))}</span></span><span class="menu-shortcut">Ctrl+Shift+N</span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="reopen"><span class="menu-item-label">${ICONS.clock}<span>${esc(t("reopenTab"))}</span></span><span class="menu-shortcut">Ctrl+Shift+T</span></button>
    <div class="menu-sep" role="separator"></div>
    <button type="button" role="menuitem" class="menu-item" data-act="bm_all"><span class="menu-item-label">${ICONS.star}<span>${esc(t("bookmarkAllTabs"))}</span></span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="reload_all"><span class="menu-item-label">${ICONS.reload}<span>${esc(t("ctxReloadAllTabs"))}</span></span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="close_dup"><span class="menu-item-label">${ICONS.layers}<span>${esc(t("closeDuplicateTabs"))}</span></span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="sleep_idle"><span class="menu-item-label">${ICONS.sleep}<span>${esc(t("ctxSleepIdleTabs"))}</span></span></button>
    <div class="menu-sep" role="separator"></div>
    <button type="button" role="menuitem" class="menu-item" data-act="sidebar"><span class="menu-item-label">${ICONS.sidebar}<span>${esc(collapsed ? t("ctxShowSidebar") : t("ctxHideSidebar"))}</span></span><span class="menu-shortcut">Ctrl+Alt+S</span></button>
  </div>`;

  root.querySelector('[data-act="new_tab"]')?.addEventListener("click", () => send("NewTab", { url: null, private: false }));
  root.querySelector('[data-act="private"]')?.addEventListener("click", () => send("NewTab", { url: null, private: true }));
  root.querySelector('[data-act="reopen"]')?.addEventListener("click", () => { send("ReopenClosedTab"); send("ClosePopup"); });
  root.querySelector('[data-act="bm_all"]')?.addEventListener("click", () => { send("BookmarkAllTabs"); send("ClosePopup"); });
  root.querySelector('[data-act="reload_all"]')?.addEventListener("click", () => send("ReloadAllWorkspaceTabs"));
  root.querySelector('[data-act="close_dup"]')?.addEventListener("click", () => { send("CloseDuplicateTabs"); send("ClosePopup"); });
  root.querySelector('[data-act="sleep_idle"]')?.addEventListener("click", () => { send("PaletteAction", { action: "sleep_idle" }); send("ClosePopup"); });
  root.querySelector('[data-act="sidebar"]')?.addEventListener("click", () => { send("ToggleSidebar"); send("ClosePopup"); });
  resizeContextPopup(272, 325);
}

function renderTabGroupContext(state, groupName) {
  const activeWs = state.active_workspace_id || "default";
  const members = (state.tabs || []).filter(
    (x) => !x.is_pinned && (x.workspace_id || "default") === activeWs && x.group_name === groupName
  );
  const groupColor = members[0]?.group_color || "#3b82f6";
  root.innerHTML = `<div role="menu">
    <div class="ctx-header">
      <div class="ctx-header-title"><span class="vtab-group-dot" style="background:${esc(groupColor)};"></span><span>${esc(groupName)}</span></div>
      <div class="ctx-header-sub">${esc(t("tabCountLabel", { n: members.length }))}</div>
    </div>
    <button type="button" role="menuitem" class="menu-item" data-act="new_in_group"><span class="menu-item-label">${ICONS.plus}<span>${esc(t("ctxNewTabInGroup"))}</span></span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="reload_group"><span class="menu-item-label">${ICONS.reload}<span>${esc(t("ctxReloadGroup"))}</span></span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="ungroup"><span class="menu-item-label">${ICONS.layers}<span>${esc(t("ctxUngroupAll"))}</span></span></button>
    <div class="menu-sep" role="separator"></div>
    <button type="button" role="menuitem" class="menu-item danger-text" data-act="close_group"><span class="menu-item-label">${ICONS.trash}<span>${esc(t("ctxCloseGroup"))}</span></span></button>
  </div>`;

  root.querySelector('[data-act="new_in_group"]')?.addEventListener("click", () => send("NewTabInGroup", { group_name: groupName, group_color: groupColor }));
  root.querySelector('[data-act="reload_group"]')?.addEventListener("click", () => send("ReloadTabGroup", { group_name: groupName }));
  root.querySelector('[data-act="ungroup"]')?.addEventListener("click", () => send("UngroupTabGroup", { group_name: groupName }));
  root.querySelector('[data-act="close_group"]')?.addEventListener("click", () => send("CloseTabGroup", { group_name: groupName }));
  resizeContextPopup(256, 225);
}

function renderExtensionContext(state, extId) {
  const ext = (state.extensions || []).find((x) => x.id === extId);
  if (!ext) {
    send("ClosePopup");
    return;
  }
  root.innerHTML = `<div role="menu">
    <div class="ctx-header">
      <div class="ctx-header-title">${ICONS.puzzle}<span>${esc(ext.name)}</span></div>
      ${ext.version ? `<div class="ctx-header-sub">v${esc(ext.version)}</div>` : ""}
    </div>
    ${ext.options_path ? `<button type="button" role="menuitem" class="menu-item" data-act="options"><span class="menu-item-label">${ICONS.settings}<span>${esc(t("options"))}</span></span></button>` : ""}
    <button type="button" role="menuitem" class="menu-item" data-act="unpin"><span class="menu-item-label">${ICONS.pin}<span>${esc(t("ctxUnpinExt"))}</span></span></button>
    <button type="button" role="menuitem" class="menu-item" data-act="manage"><span class="menu-item-label">${ICONS.puzzle}<span>${esc(t("ctxManageExts"))}</span></span></button>
    <div class="menu-sep" role="separator"></div>
    <button type="button" role="menuitem" class="menu-item danger-text" data-act="remove"><span class="menu-item-label">${ICONS.trash}<span>${esc(t("ctxRemoveExt"))}</span></span></button>
  </div>`;

  root.querySelector('[data-act="options"]')?.addEventListener("click", () => send("OpenExtensionOptions", { id: ext.id }));
  root.querySelector('[data-act="unpin"]')?.addEventListener("click", () => {
    send("TogglePinExtension", { id: ext.id });
    send("ClosePopup");
  });
  root.querySelector('[data-act="manage"]')?.addEventListener("click", () => send("OpenInternalPage", { page: "extensions" }));
  window.FEROX_ARM_CONFIRM(root.querySelector('[data-act="remove"]'), t("confirmRemove"), () => {
    send("RemoveExtension", { id: ext.id });
    send("ClosePopup");
  });
  resizeContextPopup(252, 220);
}

function renderBookmarkFolderPopup(state, folderKey) {
  const allBms = state.bookmarks || [];
  const isOverflow = folderKey === "__overflow__" || folderKey.startsWith("__overflow__:");
  const overflowOffset = folderKey.startsWith("__overflow__:")
    ? Math.max(0, parseInt(folderKey.slice("__overflow__:".length), 10) || 0)
    : 0;

  let entries = [];
  let foldersList = [];
  if (isOverflow) {
    const barEntries = allBms.filter((b) => isBarDefaultBmFolder(b.folder));
    const fMap = new Map();
    allBms.forEach((b) => {
      if (!isBarDefaultBmFolder(b.folder)) {
        const fn = (b.folder || "").trim();
        fMap.set(fn, (fMap.get(fn) || 0) + 1);
      }
    });
    const allFolders = Array.from(fMap.entries()).sort((a, b) => a[0].localeCompare(b[0]));
    entries = barEntries.slice(Math.min(overflowOffset, barEntries.length));
    const folderOffset = Math.max(0, overflowOffset - barEntries.length);
    foldersList = allFolders.slice(Math.min(folderOffset, allFolders.length));
  } else {
    entries = allBms.filter((b) => (b.folder || "").trim() === folderKey);
  }

  root.innerHTML = `<div role="menu">
    <div class="ctx-header">
      <div class="ctx-header-title">${ICONS.folder}<span>${esc(isOverflow ? t("bmOverflowMore") : folderKey)}</span></div>
      <div class="ctx-header-sub">${entries.length + foldersList.length}</div>
    </div>
    ${!isOverflow && entries.length > 0 ? `
      <button type="button" role="menuitem" class="menu-item" data-bmf-openall="1">
        <span class="menu-item-label">${ICONS.externalLink}<span>${esc(t("bmOpenAllInFolder"))}</span></span>
      </button>
      <div class="menu-sep" role="separator"></div>
    ` : ""}
    <div style="max-height:360px;overflow-y:auto;">
      ${entries.map((b) => {
        const fav = window.FEROX_FAVICON(b.url);
        return `<button type="button" role="menuitem" class="menu-item" data-bmf-url="${esc(b.url)}" data-bmf-id="${b.id}" title="${esc(b.url)}">
          <span class="menu-item-label" style="min-width:0;flex:1;">
            ${fav ? `<img src="${esc(fav)}" alt="" width="14" height="14" style="border-radius:3px;flex-shrink:0;" data-bmf-fav="1" />` : ICONS.starFilled}
            <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(b.title || b.url)}</span>
          </span>
        </button>`;
      }).join("")}
      ${foldersList.map(([fname, cnt]) => `
        <button type="button" role="menuitem" class="menu-item" data-bmf-sub="${esc(fname)}">
          <span class="menu-item-label">${ICONS.folder}<span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(fname)}</span></span>
          <span class="badge">${cnt}</span>
        </button>
      `).join("")}
      ${entries.length === 0 && foldersList.length === 0 ? `<div class="row-meta" style="padding:10px 8px;">${esc(t("bmFolderEmpty"))}</div>` : ""}
    </div>
    <div class="menu-sep" role="separator"></div>
    <button type="button" role="menuitem" class="menu-item" data-bmf-mgr="1"><span class="menu-item-label">${ICONS.star}<span>${esc(t("ctxManageBookmarks"))}</span></span></button>
  </div>`;

  root.querySelectorAll("img[data-bmf-fav]").forEach((img) => {
    img.addEventListener("error", () => {
      const span = document.createElement("span");
      span.style.display = "inline-flex";
      span.innerHTML = ICONS.globe;
      img.replaceWith(span);
    });
  });
  root.querySelector('[data-bmf-openall]')?.addEventListener("click", () => {
    send("OpenBookmarkFolder", { folder: folderKey });
    send("ClosePopup");
  });
  root.querySelectorAll("[data-bmf-sub]").forEach((btn) => {
    btn.addEventListener("click", () => {
      renderBookmarkFolderPopup(state, btn.dataset.bmfSub);
    });
  });
  root.querySelectorAll("[data-bmf-url]").forEach((btn) => {
    btn.addEventListener("click", () => {
      send("Navigate", { input: btn.dataset.bmfUrl });
      send("ClosePopup");
    });
    btn.addEventListener("auxclick", (e) => {
      if (e.button === 1) {
        e.preventDefault();
        send("NewTab", { url: btn.dataset.bmfUrl, private: false, active: false });
      }
    });
    btn.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      e.stopPropagation();
      renderBookmarkContext(state, Number(btn.dataset.bmfId));
    });
  });
  root.querySelector('[data-bmf-mgr]')?.addEventListener("click", () => send("OpenInternalPage", { page: "bookmarks" }));
  resizeContextPopup(278, 360);
}

send("PopupReady");
