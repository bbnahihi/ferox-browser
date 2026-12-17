const PAGE = document.body.dataset.page || "newtab";
const root = document.getElementById("app");
const ICONS = window.FEROX_ICONS;

let currentLang = "vi";
let historyQuery = "";
let historyLimit = 60;
let didInitialAnimate = false;
const t = (key, vars) => window.FEROX_T(currentLang, key, vars);

function dlStateLabel(state) {
  if (state === "completed") return t("dlCompleted");
  if (state === "paused") return t("dlPaused");
  if (state === "interrupted") return t("dlInterrupted");
  return t("dlInProgress");
}

function shortcutLogoHtml(url) {
  const faviconUrl = window.FEROX_FAVICON(url, 64);
  if (faviconUrl) {
    let originFav = "";
    try {
      originFav = `${new URL(url).origin}/favicon.ico`;
    } catch {}
    return `<span class="quick-tile-logo"><img src="${esc(faviconUrl)}" alt="" width="20" height="20" data-fallback-ico="${esc(originFav)}" /></span>`;
  }
  const icon = url === "ferox://adblock"
    ? ICONS.shield
    : url === "ferox://extensions"
    ? ICONS.puzzle
    : url === "ferox://settings"
    ? ICONS.settings
    : ICONS.bolt;
  return `<span class="quick-tile-logo" style="color:var(--accent);">${icon}</span>`;
}

const send = (type, payload) => {
  window.chrome.webview.postMessage(
    payload === undefined ? { type } : { type, payload }
  );
};

function esc(s) {
  return String(s || "").replace(/[&<>"']/g, (c) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;"
  }[c]));
}

function fmtDate(ts) {
  if (!ts) return "—";
  return new Date(ts * 1000).toLocaleString(currentLang === "en" ? "en-US" : "vi-VN");
}

function fmtBytes(b) {
  if (!b || b <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let i = 0;
  let v = b;
  while (v >= 1024 && i < units.length - 1) { v /= 1024; i++; }
  return `${v.toFixed(i === 0 ? 0 : 1)} ${units[i]}`;
}

function extractHost(url) {
  try {
    if (url.startsWith("ferox://")) return url;
    return new URL(url).hostname;
  } catch {
    return url;
  }
}

/**
 * Two-step inline confirmation for destructive actions without modal interruption.
 */
function armConfirm(btn, confirmLabel, onConfirmed) {
  let armed = false;
  let timer = null;
  const origHtml = btn.innerHTML;
  btn.addEventListener("click", () => {
    if (!armed) {
      armed = true;
      btn.classList.add("confirming");
      btn.textContent = confirmLabel;
      timer = setTimeout(() => {
        armed = false;
        btn.classList.remove("confirming");
        btn.innerHTML = origHtml;
      }, 3000);
    } else {
      clearTimeout(timer);
      onConfirmed();
    }
  });
}

function capturePageFocus() {
  const a = document.activeElement;
  if (!a || !root.contains(a)) return null;
  if (a.id) return `#${CSS.escape(a.id)}`;
  for (const attr of ["data-list", "data-tog", "data-pin", "data-del-rule", "data-unwl", "data-del"]) {
    const val = a.getAttribute(attr);
    if (val) return `[${attr}="${CSS.escape(val)}"]`;
  }
  return null;
}

window.chrome.webview.addEventListener("message", (ev) => {
  const msg = ev.data;
  if (!msg || msg.type !== "PageData") return;
  const focusSel = capturePageFocus();
  const data = msg.payload;
  window.__feroxFaviconCache = data.faviconCache || data.favicon_cache || {};
  currentLang = data.settings.language || "vi";
  document.documentElement.lang = currentLang;
  document.body.classList.toggle("theme-light", data.settings.theme === "light");
  root.setAttribute("aria-busy", "false");

  if (PAGE === "newtab") renderNewTab(data);
  else if (PAGE === "adblock") renderAdblockPage(data);
  else if (PAGE === "extensions") renderExtensionsPage(data);
  else if (PAGE === "history") renderHistoryPage(data);
  else if (PAGE === "bookmarks") renderBookmarksPage(data);
  else if (PAGE === "downloads") renderDownloadsPage(data);
  else if (PAGE === "settings") renderSettingsPage(data);

  if (focusSel) {
    root.querySelector(focusSel)?.focus();
  }
});

function renderNewTab(data) {
  const ab = data.adblock || { total_blocked_count: 0, compiled_rules_count: 0 };
  const shortcuts = (data.bookmarks && data.bookmarks.length > 0)
    ? data.bookmarks.slice(0, 9)
    : [
        { title: "Google", url: "https://www.google.com" },
        { title: "YouTube", url: "https://www.youtube.com" },
        { title: "GitHub", url: "https://github.com" },
        { title: "Wikipedia", url: "https://vi.wikipedia.org" },
        { title: "Ferox AdBlock", url: "ferox://adblock" },
        { title: "Extensions", url: "ferox://extensions" },
      ];

  const enterClass = didInitialAnimate ? "" : " page-enter";
  didInitialAnimate = true;

  root.innerHTML = `
    <main class="newtab-center${enterClass}">
      <div class="brand-row">
        <h1 class="brand-mark">Ferox<span>Browser</span></h1>
        <div class="newtab-status">
          ${ICONS.shield}
          <span>${esc(t("newtabBlockedLine", {
            n: ab.total_blocked_count.toLocaleString(),
            rules: ab.compiled_rules_count.toLocaleString(),
          }))}</span>
        </div>
      </div>

      <form id="ntForm" class="newtab-search">
        <span aria-hidden="true" style="display:flex;color:var(--text-muted);">${ICONS.search}</span>
        <input id="ntInput" type="text" autofocus
               aria-label="${esc(t("omniboxLabel"))}"
               placeholder="${esc(t("omniboxPlaceholder"))}" />
        <button type="submit" class="btn btn-primary" style="height:30px;border-radius:999px;">
          ${esc(t("go"))}
        </button>
      </form>

      <h2 class="section-heading" style="font-size:13px;color:var(--text-secondary);">
        <span>${esc(t("newtabShortcuts"))}</span>
      </h2>
      <div class="quick-grid">
        ${shortcuts.map((s) => `
          <button type="button" class="quick-tile" data-url="${esc(s.url)}">
            ${shortcutLogoHtml(s.url)}
            <span style="min-width:0;flex:1;">
              <div class="quick-tile-title">${esc(s.title)}</div>
              <div class="quick-tile-host">${esc(extractHost(s.url))}</div>
            </span>
          </button>`).join("")}
      </div>
    </main>
  `;

  root.querySelectorAll(".quick-tile-logo img").forEach((img) => {
    img.addEventListener("error", () => {
      const ico = img.dataset.fallbackIco;
      if (ico && img.dataset.triedIco !== "1" && img.getAttribute("src") !== ico) {
        img.dataset.triedIco = "1";
        img.src = ico;
      } else {
        const wrap = img.parentElement;
        if (wrap) wrap.innerHTML = ICONS.globe;
      }
    });
  });

  if (document.activeElement === document.body) {
    document.getElementById("ntInput")?.focus();
  }

  document.getElementById("ntForm").addEventListener("submit", (e) => {
    e.preventDefault();
    const val = document.getElementById("ntInput").value.trim();
    if (val) send("Navigate", { input: val });
  });
  root.querySelectorAll("[data-url]").forEach((b) => {
    b.addEventListener("click", () => send("Navigate", { input: b.dataset.url }));
  });
}

function renderAdblockPage(data) {
  const ab = data.adblock;
  root.innerHTML = `
    <main class="page-shell">
      <div class="page-header">
        <div>
          <h1 class="page-title">${ICONS.shield}<span>${esc(t("adblockTitle"))}</span></h1>
          <div class="page-subtitle">${esc(t("adblockSub"))}</div>
        </div>
        <div style="display:flex;gap:8px;">
          <button id="btnToggleGlobal" type="button" class="btn ${ab.enabled ? "btn-primary" : ""}">
            ${esc(ab.enabled ? t("adblockStatusOn") : t("adblockStatusOff"))}
          </button>
          <button id="btnUpdateLists" type="button" class="btn" ${ab.is_updating ? "disabled" : ""}>
            ${esc(ab.is_updating ? t("updating") : t("updateLists"))}
          </button>
        </div>
      </div>

      <div class="stats-strip">
        <div class="stat-inline">
          <span class="stat-label">${esc(t("blockedTotal"))}</span>
          <span class="stat-value green">${ab.total_blocked_count.toLocaleString()}</span>
        </div>
        <div class="stat-inline">
          <span class="stat-label">${esc(t("rulesActive"))}</span>
          <span class="stat-value blue">${ab.compiled_rules_count.toLocaleString()}</span>
        </div>
        <div class="stat-inline">
          <span class="stat-label">${esc(t("whitelistedSites"))}</span>
          <span class="stat-value">${ab.whitelist.length}</span>
        </div>
      </div>

      <section class="section-block">
        <h2 class="section-heading">${esc(t("builtinLists"))}</h2>
        ${ab.filter_lists.map((l) => `
          <div class="row-item">
            <div class="row-main">
              <div class="row-title">${esc(l.name)} <span class="badge">${l.rule_count.toLocaleString()} rules</span></div>
              <div class="row-meta">${esc(l.description)} • ${esc(t("updatedAt"))}: ${fmtDate(l.updated_at)}</div>
            </div>
            <span class="switch">
              <input type="checkbox" aria-label="${esc(l.name)}" data-list="${esc(l.id)}" ${l.enabled ? "checked" : ""}/>
              <span class="slider"></span>
            </span>
          </div>
        `).join("")}
      </section>

      <section class="section-block">
        <h2 class="section-heading">${esc(t("customRulesTitle"))}</h2>
        <form id="customRuleForm" style="display:flex;gap:8px;margin-bottom:8px;">
          <input id="customRuleInput" class="text-input" style="flex:1;"
                 aria-label="${esc(t("customRuleLabel"))}"
                 placeholder="${esc(t("customRulePlaceholder"))}" />
          <button type="submit" class="btn btn-primary">${esc(t("addRule"))}</button>
        </form>
        <div id="customRuleErr" class="inline-error" role="alert" style="display:none;"></div>
        ${ab.custom_rules.map((r) => `
          <div class="row-item">
            <code style="font-family:var(--font-mono);font-size:12.5px;">${esc(r.rule)}</code>
            <button type="button" class="btn-sm btn-danger" data-del-rule="${r.id}">${esc(t("delete"))}</button>
          </div>
        `).join("") || `<div class="row-meta">${esc(t("noCustomRules"))}</div>`}
      </section>

      <section class="section-block">
        <h2 class="section-heading">${esc(t("whitelistTitle"))}</h2>
        ${ab.whitelist.map((h) => `
          <div class="row-item">
            <span>${esc(h)}</span>
            <button type="button" class="btn-sm" data-unwl="${esc(h)}">${esc(t("reenableSite"))}</button>
          </div>
        `).join("") || `<div class="row-meta">${esc(t("noWhitelist"))}</div>`}
      </section>

      <section class="section-block">
        <div class="section-heading">
          <span>${esc(t("recentLogTitle"))}</span>
          ${ab.recent_blocked.length > 0 ? `<button id="btnClearLog" type="button" class="btn-sm btn-danger">${esc(t("clearLog"))}</button>` : ""}
        </div>
        ${ab.recent_blocked.slice(0, 40).map((b) => `
          <div class="row-item">
            <div class="row-main">
              <div class="row-title" style="font-family:var(--font-mono);font-size:12px;">${esc(b.url)}</div>
              <div class="row-meta">${esc(b.resource_type)} • ${esc(b.source_host || "—")} • ${esc(b.filter)}</div>
            </div>
          </div>
        `).join("") || `<div class="row-meta">${esc(t("noLogItems"))}</div>`}
      </section>
    </main>
  `;

  document.getElementById("btnToggleGlobal").addEventListener("click", () => send("ToggleAdblockGlobal"));
  document.getElementById("btnUpdateLists").addEventListener("click", () => send("UpdateFilterLists"));
  const clearBtn = document.getElementById("btnClearLog");
  if (clearBtn) armConfirm(clearBtn, t("confirmClearLog"), () => send("ClearBlockedLog"));

  root.querySelectorAll("[data-list]").forEach((cb) => {
    cb.addEventListener("change", () => send("ToggleFilterList", { id: cb.dataset.list, enabled: cb.checked }));
  });
  document.getElementById("customRuleForm").addEventListener("submit", (e) => {
    e.preventDefault();
    const input = document.getElementById("customRuleInput");
    const errEl = document.getElementById("customRuleErr");
    const v = input.value.trim();
    if (!v) {
      errEl.textContent = t("ruleEmptyErr");
      errEl.style.display = "block";
      input.focus();
      return;
    }
    errEl.style.display = "none";
    send("AddCustomFilter", { rule: v });
  });
  root.querySelectorAll("[data-del-rule]").forEach((b) => {
    b.addEventListener("click", () => send("RemoveCustomFilter", { id: Number(b.dataset.delRule) }));
  });
  root.querySelectorAll("[data-unwl]").forEach((b) => {
    b.addEventListener("click", () => send("ToggleAdblockSite", { host: b.dataset.unwl }));
  });
}

function renderExtensionsPage(data) {
  const list = data.extensions || [];
  root.innerHTML = `
    <main class="page-shell">
      <div class="page-header">
        <div>
          <h1 class="page-title">${ICONS.puzzle}<span>${esc(t("extTitle"))}</span></h1>
          <div class="page-subtitle">${esc(t("extSub"))}</div>
        </div>
        <div style="display:flex;gap:8px;">
          <button id="btnAddFolder" type="button" class="btn btn-primary">${ICONS.folder}<span>${esc(t("loadFolderFull"))}</span></button>
          <button id="btnAddPkg" type="button" class="btn">${ICONS.package}<span>${esc(t("loadPkgFull"))}</span></button>
        </div>
      </div>

      <div class="stats-grid" style="grid-template-columns:repeat(auto-fill, minmax(310px, 1fr));">
        ${list.map((ext) => `
          <div class="card ${ext.enabled ? "" : "ext-card disabled"}" style="display:flex;flex-direction:column;justify-content:space-between;gap:12px;margin:0;">
            <div style="display:flex;gap:12px;align-items:flex-start;">
              ${ext.icon_data_url
                ? `<img src="${ext.icon_data_url}" alt="" width="36" height="36" style="width:36px;height:36px;border-radius:7px;" />`
                : `<div class="ext-fallback" style="width:36px;height:36px;font-size:15px;">${esc((ext.name || "E")[0])}</div>`}
              <div style="min-width:0;flex:1;">
                <div style="display:flex;align-items:center;gap:8px;">
                  <strong style="font-size:15px;">${esc(ext.name)}</strong>
                  <span class="badge">v${esc(ext.version)}</span>
                </div>
                <div class="row-meta" style="white-space:normal;margin-top:4px;">${esc(ext.description || t("noDescription"))}</div>
                <div class="row-meta" style="margin-top:4px;font-family:var(--font-mono);font-size:11px;color:var(--text-muted);" title="${esc(ext.id)}">${esc(ext.id.slice(0, 12))}…</div>
              </div>
            </div>

            <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;padding-top:10px;border-top:1px solid var(--border);">
              <div style="display:flex;gap:6px;">
                <button type="button" class="btn-sm ${ext.pinned ? "active" : ""}" data-pin="${esc(ext.id)}">${ICONS.pin}<span>${esc(ext.pinned ? t("pinned") : t("pin"))}</span></button>
                ${ext.options_path ? `<button type="button" class="btn-sm" data-opt="${esc(ext.id)}">${esc(t("options"))}</button>` : ""}
                <button type="button" class="btn-sm btn-danger" data-rem="${esc(ext.id)}">${esc(t("remove"))}</button>
              </div>
              <span class="switch">
                <input type="checkbox" aria-label="${esc(ext.name)}" data-tog="${esc(ext.id)}" ${ext.enabled ? "checked" : ""} />
                <span class="slider"></span>
              </span>
            </div>
          </div>
        `).join("")}
      </div>

      ${list.length === 0 ? `
        <div class="section-block" style="text-align:center;padding:36px 16px;">
          <div style="font-size:16px;font-weight:600;margin-bottom:6px;">${esc(t("noExtInstalled"))}</div>
          <div class="page-subtitle">${esc(t("noExtHint"))}</div>
        </div>
      ` : ""}
    </main>
  `;

  document.getElementById("btnAddFolder").addEventListener("click", () => send("InstallExtensionFolder"));
  document.getElementById("btnAddPkg").addEventListener("click", () => send("InstallExtensionPackage"));
  root.querySelectorAll("[data-tog]").forEach((cb) => {
    cb.addEventListener("change", () => send("ToggleExtension", { id: cb.dataset.tog, enabled: cb.checked }));
  });
  root.querySelectorAll("[data-rem]").forEach((b) => {
    armConfirm(b, t("confirmRemove"), () => send("RemoveExtension", { id: b.dataset.rem }));
  });
  root.querySelectorAll("[data-pin]").forEach((b) => {
    b.addEventListener("click", () => send("TogglePinExtension", { id: b.dataset.pin }));
  });
  root.querySelectorAll("[data-opt]").forEach((b) => {
    b.addEventListener("click", () => send("OpenExtensionOptions", { id: b.dataset.opt }));
  });
}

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
    backdrop.remove();
    if (triggerEl && typeof triggerEl.focus === "function") {
      triggerEl.focus();
    }
  };

  const onKey = (e) => {
    if (e.key === "Escape") {
      e.preventDefault();
      closeModal();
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

function renderHistoryPage(data) {
  const items = data.history || [];
  const histBrowsers = (data.detected_browsers || []).filter((b) => b.has_history);

  root.innerHTML = `
    <main class="page-shell">
      <div class="page-header">
        <div>
          <h1 class="page-title">${ICONS.clock}<span>${esc(t("historyTitle"))}</span></h1>
          <div class="page-subtitle">${esc(t("historyCount", { n: items.length }))}</div>
        </div>
        <div style="display:flex;gap:8px;flex-wrap:wrap;">
          ${histBrowsers.length > 0 ? `<button id="btnImportHistFromBrowser" type="button" class="btn">${ICONS.importIcon}<span>${esc(t("importHistoryBrowserBtn"))}</span></button>` : ""}
          <input id="histFilter" class="text-input" value="${esc(historyQuery)}"
                 aria-label="${esc(t("historyFilterLabel"))}"
                 placeholder="${esc(t("historyFilterPlaceholder"))}" />
          ${items.length > 0 ? `<button id="btnClearHist" type="button" class="btn btn-danger">${esc(t("clearAllHistory"))}</button>` : ""}
        </div>
      </div>
      <div id="histList" class="section-block" style="padding-top:0;"></div>
    </main>
  `;

  const draw = () => {
    const filtered = historyQuery
      ? items.filter((i) => (i.title + " " + i.url).toLowerCase().includes(historyQuery.toLowerCase()))
      : items;
    const slice = filtered.slice(0, historyLimit);
    const remaining = filtered.length - slice.length;
    const container = document.getElementById("histList");

    container.innerHTML = slice.map((i) => `
      <div class="row-item">
        <button type="button" class="row-link" data-open="${esc(i.url)}">
          <div class="row-title">${esc(i.title)}</div>
          <div class="row-meta">${esc(i.url)} • ${i.visit_count} ${esc(t("visits"))} • ${fmtDate(i.visited_at)}</div>
        </button>
        <button type="button" class="btn-sm btn-danger" data-del="${i.id}">${esc(t("delete"))}</button>
      </div>
    `).join("") + (remaining > 0 ? `<div style="padding:12px 0;text-align:center;"><button id="btnHistMore" type="button" class="btn">${esc(t("showMore", { n: remaining }))}</button></div>` : "")
      || `<div class="row-meta" style="padding:12px 0;">${esc(t("noHistory"))}</div>`;

    container.querySelectorAll("[data-open]").forEach((el) => {
      el.addEventListener("click", () => send("Navigate", { input: el.dataset.open }));
    });
    container.querySelectorAll("[data-del]").forEach((el) => {
      el.addEventListener("click", () => send("DeleteHistoryItem", { id: Number(el.dataset.del) }));
    });
    document.getElementById("btnHistMore")?.addEventListener("click", () => {
      historyLimit += 60;
      draw();
    });
  };

  draw();
  let debounceTimer = null;
  document.getElementById("histFilter").addEventListener("input", (e) => {
    clearTimeout(debounceTimer);
    debounceTimer = setTimeout(() => {
      historyQuery = e.target.value;
      historyLimit = 60;
      draw();
    }, 120);
  });
  const clearBtn = document.getElementById("btnClearHist");
  if (clearBtn) armConfirm(clearBtn, t("confirmClearAllHistory"), () => send("ClearHistory"));
  const importHistBtn = document.getElementById("btnImportHistFromBrowser");
  importHistBtn?.addEventListener("click", () => {
    openImportPermissionModal({
      browsers: histBrowsers,
      initialBrowserId: histBrowsers[0]?.id,
      wantBookmarks: false,
      wantHistory: true,
      allowBrowserSwitch: true,
      triggerEl: importHistBtn,
    });
  });
}

function renderBookmarksPage(data) {
  const bms = data.bookmarks || [];
  const detected = (data.detected_browsers || []).filter((b) => b.has_bookmarks);
  root.innerHTML = `
    <main class="page-shell">
      <div class="page-header">
        <div>
          <h1 class="page-title">${ICONS.starFilled}<span>${esc(t("bookmarksTitle"))}</span></h1>
          <div class="page-subtitle">${esc(t("bookmarksCount", { n: bms.length }))}</div>
        </div>
        <div style="display:flex;gap:8px;flex-wrap:wrap;">
          ${detected.length > 0 ? `<button id="btnImportFromBrowser" type="button" class="btn">${ICONS.importIcon}<span>${esc(t("importFromBrowserBtn"))}</span></button>` : ""}
          <button id="btnImportHtml" type="button" class="btn">${ICONS.importIcon}<span>${esc(t("importHtml"))}</span></button>
          <button id="btnExportHtml" type="button" class="btn">${ICONS.exportIcon}<span>${esc(t("exportHtml"))}</span></button>
        </div>
      </div>

      <section class="section-block" style="padding-top:0;">
        <form id="bmAddForm" style="display:flex;gap:8px;margin-bottom:8px;">
          <input id="bmTitle" class="text-input" style="flex:1;"
                 aria-label="${esc(t("bmTitleLabel"))}"
                 placeholder="${esc(t("bmTitlePlaceholder"))}" />
          <input id="bmUrl" class="text-input" style="flex:2;"
                 aria-label="${esc(t("bmUrlLabel"))}"
                 placeholder="${esc(t("bmUrlPlaceholder"))}" />
          <button type="submit" class="btn btn-primary">${esc(t("addBookmark"))}</button>
        </form>
        <div id="bmErr" class="inline-error" role="alert" style="display:none;margin-bottom:8px;"></div>
        ${bms.map((b) => `
          <div class="row-item">
            <button type="button" class="row-link" data-open="${esc(b.url)}">
              <div class="row-title">${esc(b.title)}</div>
              <div class="row-meta">${esc(b.url)}</div>
            </button>
            <button type="button" class="btn-sm btn-danger" data-del="${b.id}">${esc(t("delete"))}</button>
          </div>
        `).join("") || `<div class="row-meta" style="padding:12px 0;">${esc(t("noBookmarks"))}</div>`}
      </section>
    </main>
  `;
  document.getElementById("bmAddForm").addEventListener("submit", (e) => {
    e.preventDefault();
    const title = document.getElementById("bmTitle").value.trim();
    const urlEl = document.getElementById("bmUrl");
    const errEl = document.getElementById("bmErr");
    const url = urlEl.value.trim();
    if (!url) {
      errEl.textContent = t("bmUrlErr");
      errEl.style.display = "block";
      urlEl.focus();
      return;
    }
    errEl.style.display = "none";
    send("AddBookmark", { title: title || url, url });
  });
  root.querySelectorAll("[data-open]").forEach((el) => el.addEventListener("click", () => send("Navigate", { input: el.dataset.open })));
  root.querySelectorAll("[data-del]").forEach((el) => el.addEventListener("click", () => send("DeleteBookmark", { id: Number(el.dataset.del) })));
  const importBrowserBtn = document.getElementById("btnImportFromBrowser");
  importBrowserBtn?.addEventListener("click", () => {
    openImportPermissionModal({
      browsers: detected,
      initialBrowserId: detected[0]?.id,
      wantBookmarks: true,
      wantHistory: false,
      allowBrowserSwitch: true,
      triggerEl: importBrowserBtn,
    });
  });
  document.getElementById("btnImportHtml")?.addEventListener("click", () => send("ImportBookmarksHtml"));
  document.getElementById("btnExportHtml")?.addEventListener("click", () => send("ExportBookmarksHtml"));
}

function renderDownloadsPage(data) {
  const dls = data.downloads || [];
  root.innerHTML = `
    <main class="page-shell">
      <div class="page-header">
        <div>
          <h1 class="page-title">${ICONS.download}<span>${esc(t("downloadsTitle"))}</span></h1>
          <div class="page-subtitle">${esc(t("downloadsCount", { n: dls.length }))}</div>
        </div>
        ${dls.length > 0 ? `<button id="btnClearDl" type="button" class="btn btn-danger">${esc(t("clearFinished"))}</button>` : ""}
      </div>
      <section class="section-block" style="padding-top:0;">
        ${dls.map((d) => {
          const pct = d.total_bytes > 0 ? Math.min(100, Math.round((d.received_bytes / d.total_bytes) * 100)) : 0;
          return `<div class="row-item">
            <div class="row-main">
              <div class="row-title">${esc(d.filename)} <span class="badge">${esc(dlStateLabel(d.state))}</span></div>
              <div class="row-meta">${esc(d.save_path)} • ${fmtBytes(d.received_bytes)}${d.total_bytes > 0 ? " / " + fmtBytes(d.total_bytes) : ""}</div>
              ${d.state === "in_progress" ? `<div class="progress-bar" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${pct}"><div class="progress-fill" style="width:${pct}%"></div></div>` : ""}
            </div>
            <div style="display:flex;gap:6px;">
              ${d.state === "completed" ? `<button type="button" class="btn-sm" data-open="${d.id}">${esc(t("openFile"))}</button><button type="button" class="btn-sm" data-folder="${d.id}">${esc(t("openFolder"))}</button>` : ""}
              ${d.state === "in_progress" ? `<button type="button" class="btn-sm" data-pause="${d.id}">${esc(t("pause"))}</button><button type="button" class="btn-sm" data-cancel="${d.id}">${esc(t("cancel"))}</button>` : ""}
              ${d.state === "paused" ? `<button type="button" class="btn-sm" data-resume="${d.id}">${esc(t("resume"))}</button><button type="button" class="btn-sm" data-cancel="${d.id}">${esc(t("cancel"))}</button>` : ""}
            </div>
          </div>`;
        }).join("") || `<div class="row-meta" style="padding:12px 0;">${esc(t("noDownloads"))}</div>`}
      </section>
    </main>
  `;
  const clearBtn = document.getElementById("btnClearDl");
  if (clearBtn) armConfirm(clearBtn, t("confirmClearFinished"), () => send("ClearDownloads"));
  root.querySelectorAll("[data-open]").forEach((b) => b.addEventListener("click", () => send("OpenDownloadFile", { id: Number(b.dataset.open) })));
  root.querySelectorAll("[data-folder]").forEach((b) => b.addEventListener("click", () => send("ShowDownloadInFolder", { id: Number(b.dataset.folder) })));
  root.querySelectorAll("[data-pause]").forEach((b) => b.addEventListener("click", () => send("PauseDownload", { id: Number(b.dataset.pause) })));
  root.querySelectorAll("[data-resume]").forEach((b) => b.addEventListener("click", () => send("ResumeDownload", { id: Number(b.dataset.resume) })));
  root.querySelectorAll("[data-cancel]").forEach((b) => b.addEventListener("click", () => send("CancelDownload", { id: Number(b.dataset.cancel) })));
}

function renderSettingsPage(data) {
  const s = { ...data.settings };
  const autoCleanChecked = (s.autoCleanUrls ?? s.auto_clean_urls) !== false;
  const appVersion = data.appVersion || data.app_version || "1.0.0";
  const upd = data.updateStatus || data.update_status || {};
  const updState = upd.state || "idle";
  const latestVer = upd.latestVersion || upd.latest_version || "";
  const updMsg = upd.message || "";
  const releaseNotes = upd.releaseNotes || upd.release_notes || "";
  const canInstall = Boolean(
    upd.updateAvailable ??
    upd.update_available ??
    (updState === "available" || updState === "ready" || upd.downloadUrl || upd.download_url)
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
  root.innerHTML = `
    <main class="page-shell">
      <form id="settingsForm">
      <div class="page-header">
        <div>
          <h1 class="page-title">${ICONS.settings}<span>${esc(t("settingsTitle"))}</span></h1>
          <div class="page-subtitle">${esc(t("settingsSub"))}</div>
        </div>
        <button id="btnSave" type="submit" class="btn btn-primary">${esc(t("saveSettings"))}</button>
      </div>

      <section class="section-block" style="padding-top:0;">
        <div class="row-item">
          <div><label for="sLang" class="row-title">${esc(t("langLabel"))}</label><div class="row-meta">${esc(t("langDesc"))}</div></div>
          <select id="sLang" class="select-input">
            <option value="vi" ${s.language === "vi" ? "selected" : ""}>Tiếng Việt</option>
            <option value="en" ${s.language === "en" ? "selected" : ""}>English</option>
          </select>
        </div>
        <div class="row-item">
          <div><label for="sTheme" class="row-title">${esc(t("themeLabel"))}</label><div class="row-meta">${esc(t("themeDesc"))}</div></div>
          <select id="sTheme" class="select-input">
            <option value="dark" ${s.theme === "dark" ? "selected" : ""}>${esc(t("themeDark"))}</option>
            <option value="light" ${s.theme === "light" ? "selected" : ""}>${esc(t("themeLight"))}</option>
          </select>
        </div>
        <div class="row-item">
          <div><label for="sSearch" class="row-title">${esc(t("searchLabel"))}</label><div class="row-meta">${esc(t("searchDesc"))}</div></div>
          <select id="sSearch" class="select-input">
            <option value="google" ${s.search_engine === "google" ? "selected" : ""}>Google</option>
            <option value="duckduckgo" ${s.search_engine === "duckduckgo" ? "selected" : ""}>DuckDuckGo</option>
            <option value="bing" ${s.search_engine === "bing" ? "selected" : ""}>Bing</option>
            <option value="brave" ${s.search_engine === "brave" ? "selected" : ""}>Brave Search</option>
            <option value="startpage" ${s.search_engine === "startpage" ? "selected" : ""}>Startpage</option>
          </select>
        </div>
        <div class="row-item">
          <div><label for="sHome" class="row-title">${esc(t("homeLabel"))}</label></div>
          <input id="sHome" class="text-input" value="${esc(s.home_url)}" style="width:260px;" />
        </div>
        <div class="row-item">
          <div><label for="sSleep" class="row-title">${esc(t("sleepLabel"))}</label><div class="row-meta">${esc(t("sleepDesc"))}</div></div>
          <input id="sSleep" type="number" min="0" max="240" class="text-input" value="${s.tab_sleep_minutes}" style="width:100px;" />
        </div>
        <div class="row-item">
          <label for="sRestore" class="row-title">${esc(t("restoreLabel"))}</label>
          <span class="switch"><input id="sRestore" type="checkbox" ${s.restore_session ? "checked" : ""}/><span class="slider"></span></span>
        </div>
        <div class="row-item">
          <label for="sBmBar" class="row-title">${esc(t("bmBarLabel"))}</label>
          <span class="switch"><input id="sBmBar" type="checkbox" ${s.show_bookmarks_bar ? "checked" : ""}/><span class="slider"></span></span>
        </div>
        <div class="row-item">
          <div><label for="sAutoHideTop" class="row-title">${esc(t("autoHideTopLabel"))}</label><div class="row-meta">${esc(t("autoHideTopDesc"))}</div></div>
          <span class="switch"><input id="sAutoHideTop" type="checkbox" ${s.auto_hide_top_bar !== false ? "checked" : ""}/><span class="slider"></span></span>
        </div>
        <div class="row-item">
          <div><label for="sAutoPip" class="row-title">${esc(t("autoPipLabel"))}</label><div class="row-meta">${esc(t("autoPipDesc"))}</div></div>
          <span class="switch"><input id="sAutoPip" type="checkbox" ${s.auto_pip !== false ? "checked" : ""}/><span class="slider"></span></span>
        </div>
        <div class="row-item">
          <label for="sAb" class="row-title">${esc(t("abEnableLabel"))}</label>
          <span class="switch"><input id="sAb" type="checkbox" ${s.adblock_enabled ? "checked" : ""}/><span class="slider"></span></span>
        </div>
        <div class="row-item">
          <label for="sCosmetic" class="row-title">${esc(t("cosmeticLabel"))}</label>
          <span class="switch"><input id="sCosmetic" type="checkbox" ${s.cosmetic_filtering ? "checked" : ""}/><span class="slider"></span></span>
        </div>
        <div class="row-item">
          <div><label for="sCookieBanner" class="row-title">${esc(t("cookieBannerLabel"))}</label><div class="row-meta">${esc(t("cookieBannerDesc"))}</div></div>
          <span class="switch"><input id="sCookieBanner" type="checkbox" ${s.block_cookie_banners !== false ? "checked" : ""}/><span class="slider"></span></span>
        </div>
        <div class="row-item">
          <div><label for="sAutoCleanUrl" class="row-title">${esc(t("autoCleanUrlsLabel"))}</label><div class="row-meta">${esc(t("autoCleanUrlsDesc"))}</div></div>
          <span class="switch"><input id="sAutoCleanUrl" type="checkbox" ${autoCleanChecked ? "checked" : ""}/><span class="slider"></span></span>
        </div>
        <div class="row-item">
          <label for="sAutoUpd" class="row-title">${esc(t("autoUpdateLabel"))}</label>
          <span class="switch"><input id="sAutoUpd" type="checkbox" ${s.auto_update_lists ? "checked" : ""}/><span class="slider"></span></span>
        </div>
      </section>
      </form>

      <section class="section-block">
        <div class="section-heading">
          <span>${esc(t("migrateTitle"))}</span>
          <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
            <span class="badge">${esc(t("migrateDetectedCount", { n: (data.detected_browsers || []).length }))}</span>
            <button id="btnRescanBrowsers" type="button" class="btn-sm">${esc(t("migrateRescanBtn"))}</button>
          </div>
        </div>
        <div class="row-meta" style="margin-bottom:10px;">${esc(t("migrateSub"))}</div>
        <div class="card" style="display:flex;flex-direction:column;gap:10px;">
          ${(data.detected_browsers || []).length === 0
            ? `<div class="row-meta">${esc(t("migrateNoBrowsers"))}</div>`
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
              <div>
                <button id="btnMigrateNow" type="button" class="btn btn-primary">${ICONS.importIcon}<span>${esc(t("migrateBtn"))}</span></button>
              </div>
            `}
        </div>
      </section>

      <section class="section-block">
        <div class="section-heading">
          <span>${esc(t("updatesTitle"))}</span>
          <span class="badge">v${esc(appVersion)}</span>
        </div>
        <div class="row-meta" style="margin-bottom:10px;">${esc(t("updatesSub"))}</div>
        <div class="card" style="display:flex;flex-direction:column;gap:10px;">
          <div style="display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap;">
            <div style="min-width:0;flex:1;">
              <div class="row-title">${esc(t("currentVersion"))}: v${esc(appVersion)}${latestVer ? ` &rarr; ${esc(t("latestVersion"))}: v${esc(latestVer)}` : ""}</div>
              <div class="row-meta" style="margin-top:2px;white-space:normal;">${esc(updMsg || updMeta.label)}</div>
            </div>
            <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
              <span class="badge ${updMeta.cls}">${esc(updMeta.label)}</span>
              <button id="btnCheckUpdates" type="button" class="btn" ${isUpdBusy ? "disabled" : ""}>${ICONS.reload}<span>${esc(t("checkUpdates"))}</span></button>
              ${canInstall ? `<button id="btnInstallUpdate" type="button" class="btn btn-primary" ${isUpdBusy ? "disabled" : ""}>${ICONS.download}<span>${esc(t("downloadInstallUpdate"))}</span></button>` : ""}
            </div>
          </div>
          ${releaseNotes ? `
            <div class="update-notes-box">
              <div class="row-meta" style="font-weight:600;margin-bottom:4px;">${esc(t("releaseNotes"))}</div>
              <div class="update-notes-text">${esc(releaseNotes)}</div>
            </div>
          ` : ""}
        </div>
      </section>

      <section class="section-block">
        <div class="row-item">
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

      <section class="section-block">
        <div class="section-heading">
          <span>${esc(t("clearDataTitle"))}</span>
          <span class="row-meta">${esc(t("clearDataSub"))}</span>
        </div>
        <div class="card" style="display:flex;flex-direction:column;gap:8px;">
          <label class="clear-opt"><input id="cdHist" type="checkbox" checked /><span>${esc(t("clearHistoryOpt"))}</span></label>
          <label class="clear-opt"><input id="cdDl" type="checkbox" /><span>${esc(t("clearDownloadsOpt"))}</span></label>
          <label class="clear-opt"><input id="cdCookies" type="checkbox" /><span>${esc(t("clearCookiesOpt"))}</span></label>
          <label class="clear-opt"><input id="cdCache" type="checkbox" checked /><span>${esc(t("clearCacheOpt"))}</span></label>
          <label class="clear-opt"><input id="cdSite" type="checkbox" /><span>${esc(t("clearSiteDataOpt"))}</span></label>
          <div style="margin-top:6px;">
            <button id="btnClearData" type="button" class="btn btn-danger">${esc(t("clearDataBtn"))}</button>
          </div>
        </div>
      </section>
    </main>
  `;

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
  document.getElementById("btnRegDefault")?.addEventListener("click", () => send("RegisterDefaultBrowser"));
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

  document.getElementById("settingsForm").addEventListener("submit", (e) => {
    e.preventDefault();
    const updated = {
      ...s,
      language: document.getElementById("sLang").value,
      theme: document.getElementById("sTheme").value,
      search_engine: document.getElementById("sSearch").value,
      home_url: document.getElementById("sHome").value.trim() || "ferox://newtab",
      tab_sleep_minutes: Math.max(0, Number(document.getElementById("sSleep").value) || 0),
      restore_session: document.getElementById("sRestore").checked,
      show_bookmarks_bar: document.getElementById("sBmBar").checked,
      auto_hide_top_bar: document.getElementById("sAutoHideTop").checked,
      auto_pip: document.getElementById("sAutoPip").checked,
      adblock_enabled: document.getElementById("sAb").checked,
      cosmetic_filtering: document.getElementById("sCosmetic").checked,
      block_cookie_banners: document.getElementById("sCookieBanner").checked,
      autoCleanUrls: document.getElementById("sAutoCleanUrl").checked,
      auto_update_lists: document.getElementById("sAutoUpd").checked,
    };
    send("SaveSettings", { settings: updated });
  });
}

send("PageReady", { page: PAGE });
