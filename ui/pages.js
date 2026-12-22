const PAGE = document.body.dataset.page || "newtab";
const root = document.getElementById("app");
const ICONS = window.FEROX_ICONS;

let currentLang = "en";
let historyQuery = "";
let historyLimit = 60;
let dlSearchQuery = "";
let dlStatusFilter = "all";
let bmActiveFolder = "__all__";
let bmSearchQuery = "";
let bmSortBy = "newest";
let bmEditingId = null;
let bmRenamingFolder = false;
const bmSelectedIds = new Set();
let didInitialAnimate = false;
let suppressNtFocusOpen = false;
const t = (key, vars) => window.FEROX_T(currentLang, key, vars);

const dlStateLabel = (st) => window.FEROX_DL_LABEL(currentLang, st);

function shortcutLogoHtml(url) {
  const faviconUrl = window.FEROX_FAVICON(url);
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

const send = window.FEROX_SEND;

const esc = window.FEROX_ESC;

function fmtDate(ts) {
  if (!ts) return "—";
  return new Date(ts * 1000).toLocaleString(currentLang === "en" ? "en-US" : "vi-VN");
}

const fmtBytes = window.FEROX_FMT_BYTES;

const extractHost = window.FEROX_EXTRACT_HOST;

/**
 * Two-step inline confirmation for destructive actions without modal interruption.
 */
const armConfirm = window.FEROX_ARM_CONFIRM;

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
  if (!msg) return;
  if (msg.type === "PasswordRevealed") {
    if (PAGE === "passwords" && typeof window.__feroxOnPasswordRevealed === "function") {
      window.__feroxOnPasswordRevealed(msg.payload);
    }
    return;
  }
  if (msg.type === "VaultUnlockResult") {
    if (PAGE === "passwords" && typeof window.__feroxOnVaultUnlockResult === "function") {
      window.__feroxOnVaultUnlockResult(msg.payload);
    }
    return;
  }
  if (msg.type !== "PageData") return;
  const focusSel = capturePageFocus();
  const data = msg.payload;
  window.__feroxFaviconCache = data.favicon_cache || {};
  currentLang = data.settings.language || "en";
  window.FEROX_APPLY_APPEARANCE(data.settings);
  const pageTitleMap = {
    newtab: "pageTitleNewtab",
    adblock: "pageTitleAdblock",
    extensions: "pageTitleExtensions",
    history: "pageTitleHistory",
    bookmarks: "pageTitleBookmarks",
    downloads: "pageTitleDownloads",
    passwords: "pageTitlePasswords",
    settings: "pageTitleSettings",
    blocked: "pageTitleBlocked",
    error: "pageTitleError",
  };
  if (pageTitleMap[PAGE]) {
    document.title = t(pageTitleMap[PAGE]);
  }
  root.classList.remove("page-loading");
  root.setAttribute("aria-busy", "false");

  if (PAGE === "newtab") renderNewTab(data);
  else if (PAGE === "adblock") renderAdblockPage(data);
  else if (PAGE === "extensions") renderExtensionsPage(data);
  else if (PAGE === "history") renderHistoryPage(data);
  else if (PAGE === "bookmarks") renderBookmarksPage(data);
  else if (PAGE === "downloads") renderDownloadsPage(data);
  else if (PAGE === "passwords" && typeof renderPasswordsPage === "function") renderPasswordsPage(data);
  else if (PAGE === "settings") renderSettingsPage(data);
  else if (PAGE === "blocked") renderBlockedPage(data);
  else if (PAGE === "error") renderErrorPage(data);

  if (focusSel) {
    suppressNtFocusOpen = true;
    root.querySelector(focusSel)?.focus();
    suppressNtFocusOpen = false;
  }
});

function renderNewTab(data) {
  const ab = data.adblock || { total_blocked_count: 0, compiled_rules_count: 0 };
  const ntSettings = data.settings || {};
  const wpId = ntSettings.newtab_wallpaper || "none";
  const wpFile = String(ntSettings.newtab_wallpaper_file || "");
  const wpRev = Number(ntSettings.newtab_wallpaper_rev || 0);
  const validCustomWp = /^user_wallpaper\.(png|jpe?g|webp)$/i.test(wpFile);
  const effectiveWp = (wpId === "custom" && validCustomWp) ? "custom" : (wpId === "custom" ? "none" : wpId);
  document.body.dataset.wallpaper = effectiveWp;
  document.body.classList.toggle("has-wallpaper", effectiveWp !== "none");
  document.documentElement.style.setProperty(
    "--nt-custom-bg",
    effectiveWp === "custom" ? `url("${wpFile}?v=${wpRev}")` : "none"
  );
  const wpPresets = window.FEROX_WALLPAPERS || [];
  const isLightTheme = ntSettings.theme === "light";

  const shortcuts = (data.bookmarks && data.bookmarks.length > 0)
    ? data.bookmarks.slice(0, 9)
    : [
        { title: "Google", url: "https://www.google.com" },
        { title: "YouTube", url: "https://www.youtube.com" },
        { title: "GitHub", url: "https://github.com" },
        { title: "Wikipedia", url: currentLang === "vi" ? "https://vi.wikipedia.org" : "https://en.wikipedia.org" },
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

      <div class="nt-search-wrap">
        <form id="ntForm" class="newtab-search">
          <span aria-hidden="true" style="display:flex;color:var(--text-muted);">${ICONS.search}</span>
          <input id="ntInput" type="text" autocomplete="off" spellcheck="false"
                 aria-label="${esc(t("omniboxLabel"))}"
                 placeholder="${esc(t("omniboxPlaceholder"))}" />
          <button type="submit" class="btn btn-primary" style="height:30px;border-radius:999px;">
            ${esc(t("go"))}
          </button>
        </form>
        <div id="ntSuggest" class="nt-suggest" role="listbox" hidden></div>
      </div>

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

    <div class="nt-customize-anchor">
      <div id="ntCustomizeDrawer" class="nt-customize-drawer" role="dialog" aria-label="${esc(t("ntCustomizeTitle"))}" hidden>
        <div class="nt-customize-head">
          <span>${esc(t("ntCustomizeTitle"))}</span>
          <button id="btnNtCustomizeClose" type="button" class="icon-btn" aria-label="${esc(t("closePanel"))}">${ICONS.close}</button>
        </div>
        <div class="nt-wp-grid">
          ${wpPresets.map((w) => `
            <button type="button" class="nt-wp-chip ${effectiveWp === w.id ? "active" : ""}" data-nt-wp="${esc(w.id)}" aria-pressed="${effectiveWp === w.id ? "true" : "false"}">
              <span class="nt-wp-swatch" style="background:${esc(isLightTheme ? w.swatchLight : w.swatchDark)};" aria-hidden="true"></span>
              <span>${esc(t(w.nameKey))}</span>
            </button>
          `).join("")}
        </div>
        <div class="nt-customize-actions">
          <button id="btnNtPickWp" type="button" class="btn-sm">${ICONS.image}<span>${esc(t("ntWallpaperCustomBtn"))}</span></button>
          ${effectiveWp === "custom" ? `<button id="btnNtClearWp" type="button" class="btn-sm">${esc(t("ntWallpaperClearBtn"))}</button>` : ""}
          <button id="btnNtMoreAppearance" type="button" class="btn-sm">${ICONS.settings}<span>${esc(t("ntMoreAppearance"))}</span></button>
        </div>
      </div>
      <button id="btnNtCustomize" type="button" class="nt-customize-btn" aria-expanded="false" aria-controls="ntCustomizeDrawer">
        ${ICONS.image}<span>${esc(t("ntCustomizeBtn"))}</span>
      </button>
    </div>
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

  const ntInput = document.getElementById("ntInput");
  const ntSuggest = document.getElementById("ntSuggest");
  const ntHistory = Array.isArray(data.history) ? data.history : [];
  const ntBookmarks = Array.isArray(data.bookmarks) ? data.bookmarks : [];
  const ntPoolMap = new Map();
  const normNtUrl = (raw) => {
    try {
      const u = new URL(raw);
      if (u.protocol === "http:" || u.protocol === "https:") {
        return `${u.protocol}//${u.host.toLowerCase()}${u.pathname === "/" && !u.search && !u.hash ? "" : u.pathname}${u.search}${u.hash}`;
      }
    } catch {}
    return String(raw || "").trim().toLowerCase().replace(/\/+$/, "");
  };
  ntBookmarks.forEach((b) => {
    if (!b?.url) return;
    ntPoolMap.set(normNtUrl(b.url), {
      kind: "bookmark",
      title: b.title || b.url,
      url: b.url,
      visits: 1,
      ts: b.created_at || 0,
      bm: true,
    });
  });
  ntHistory.forEach((h) => {
    if (!h?.url) return;
    const key = normNtUrl(h.url);
    const prev = ntPoolMap.get(key);
    if (prev) {
      prev.visits = Math.max(prev.visits, h.visit_count || 1);
      prev.ts = Math.max(prev.ts, h.visited_at || 0);
      if (!prev.title && h.title) prev.title = h.title;
    } else {
      ntPoolMap.set(key, {
        kind: "history",
        title: h.title || h.url,
        url: h.url,
        visits: h.visit_count || 1,
        ts: h.visited_at || 0,
        bm: false,
      });
    }
  });
  const ntPool = Array.from(ntPoolMap.values());
  let ntItems = [];
  let ntSelected = -1;

  const hlNt = window.FEROX_HIGHLIGHT;

  const rankNtSuggestions = (rawQ) => {
    const q = String(rawQ || "").trim().toLowerCase();
    const nowSec = Math.floor(Date.now() / 1000);
    const tokens = q ? q.split(/\s+/).filter(Boolean) : [];
    const scored = [];
    for (const item of ntPool) {
      const ul = item.url.toLowerCase();
      const tl = item.title.toLowerCase();
      if (tokens.length > 0 && !tokens.every((tok) => ul.includes(tok) || tl.includes(tok))) {
        continue;
      }
      const noScheme = ul.replace(/^https?:\/\//i, "");
      const noWww = noScheme.replace(/^www\./i, "");
      const isRoot = (noWww.split("/")[1] || "") === "";
      let matchScore = 10;
      if (q) {
        if (noWww.startsWith(q) || noScheme.startsWith(q)) matchScore = isRoot ? 160 : 125;
        else if (noWww.split(".").some((s) => s.startsWith(q))) matchScore = isRoot ? 105 : 85;
        else if (tl.split(/\s+/).some((w) => w.startsWith(q))) matchScore = 88;
        else if (noWww.includes(q)) matchScore = isRoot ? 78 : 62;
        else matchScore = 54;
      }
      const ageH = Math.max(0, nowSec - item.ts) / 3600;
      const recency = ageH <= 1 ? 48 : ageH <= 24 ? 36 : ageH <= 168 ? 22 : ageH <= 720 ? 10 : 3;
      const frecency = Math.log(Math.max(1, item.visits) + 1) * 26 + recency;
      scored.push({
        ...item,
        score: matchScore + frecency + (item.bm ? 28 : 0) + (isRoot ? 14 : 0),
      });
    }
    scored.sort((a, b) => b.score - a.score || b.visits - a.visits);
    return scored.slice(0, 7);
  };

  const paintNtSuggest = (open) => {
    if (!ntSuggest) return;
    if (!open) {
      ntSuggest.hidden = true;
      ntSelected = -1;
      return;
    }
    const q = ntInput?.value || "";
    ntItems = rankNtSuggestions(q);
    if (ntItems.length === 0) {
      ntSuggest.hidden = true;
      ntSelected = -1;
      return;
    }
    if (ntSelected >= ntItems.length) ntSelected = -1;
    ntSuggest.innerHTML = ntItems.map((it, idx) => {
      const fav = window.FEROX_FAVICON(it.url);
      const disp = it.url.replace(/^https?:\/\//i, "").replace(/^([^/]+)\/$/, "$1");
      return `<button type="button" class="omni-row ${idx === ntSelected ? "selected" : ""}" role="option" aria-selected="${idx === ntSelected ? "true" : "false"}" data-nt-idx="${idx}">
        <span class="omni-ico">${fav ? `<img src="${esc(fav)}" alt="" width="16" height="16" data-nt-fav="1" />` : (it.bm ? ICONS.starFilled : ICONS.clock)}</span>
        <span class="omni-main">
          <span class="omni-title">${hlNt(it.title, q)}</span>
          <span class="omni-url">${hlNt(disp, q)}</span>
        </span>
        ${it.bm ? `<span class="omni-kind-star">${ICONS.starFilled}</span>` : (it.visits >= 2 ? `<span class="omni-visits">${esc(t("omniboxVisits", { n: it.visits }))}</span>` : "")}
      </button>`;
    }).join("");
    ntSuggest.hidden = false;
    ntSuggest.querySelectorAll("img[data-nt-fav]").forEach((img) => {
      img.addEventListener("error", () => {
        if (img.parentElement) img.parentElement.innerHTML = ICONS.globe;
      });
    });
    ntSuggest.querySelectorAll("[data-nt-idx]").forEach((btn) => {
      btn.addEventListener("mousedown", (e) => {
        e.preventDefault();
        const item = ntItems[Number(btn.dataset.ntIdx)];
        if (item) send("Navigate", { input: item.url });
      });
    });
  };

  if (ntInput) {
    ntInput.addEventListener("focus", () => {
      if (!suppressNtFocusOpen && (ntInput.value.trim() || ntPool.length > 0)) {
        paintNtSuggest(true);
      }
    });
    ntInput.addEventListener("click", () => {
      if (ntPool.length > 0) paintNtSuggest(true);
    });
    ntInput.addEventListener("input", () => {
      ntSelected = -1;
      paintNtSuggest(true);
    });
    ntInput.addEventListener("blur", () => {
      setTimeout(() => paintNtSuggest(false), 140);
    });
    ntInput.addEventListener("keydown", (e) => {
      if (e.key === "ArrowDown" && ntSuggest.hidden && ntPool.length > 0) {
        e.preventDefault();
        ntSelected = 0;
        paintNtSuggest(true);
        return;
      }
      if (ntSuggest.hidden || ntItems.length === 0) return;
      if (e.key === "ArrowDown") {
        e.preventDefault();
        ntSelected = (ntSelected + 1) % ntItems.length;
        paintNtSuggest(true);
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        ntSelected = ntSelected <= 0 ? ntItems.length - 1 : ntSelected - 1;
        paintNtSuggest(true);
      } else if (e.key === "Escape") {
        paintNtSuggest(false);
      } else if (e.key === "Enter" && ntSelected >= 0 && ntItems[ntSelected]) {
        e.preventDefault();
        send("Navigate", { input: ntItems[ntSelected].url });
      }
    });
  }

  if (document.activeElement === document.body) {
    suppressNtFocusOpen = true;
    ntInput?.focus();
    suppressNtFocusOpen = false;
  }

  document.getElementById("ntForm").addEventListener("submit", (e) => {
    e.preventDefault();
    const val = ntInput.value.trim();
    if (val) send("Navigate", { input: val });
  });
  root.querySelectorAll("[data-url]").forEach((b) => {
    b.addEventListener("click", () => send("Navigate", { input: b.dataset.url }));
  });

  const customizeBtn = document.getElementById("btnNtCustomize");
  const customizeDrawer = document.getElementById("ntCustomizeDrawer");
  const setDrawerOpen = (open) => {
    if (!customizeDrawer || !customizeBtn) return;
    customizeDrawer.hidden = !open;
    customizeBtn.setAttribute("aria-expanded", open ? "true" : "false");
  };
  customizeBtn?.addEventListener("click", (e) => {
    e.stopPropagation();
    setDrawerOpen(Boolean(customizeDrawer?.hidden));
  });
  document.getElementById("btnNtCustomizeClose")?.addEventListener("click", () => setDrawerOpen(false));
  customizeDrawer?.addEventListener("click", (e) => e.stopPropagation());
  if (!window.__feroxNtOutsideBound) {
    window.__feroxNtOutsideBound = true;
    document.addEventListener("click", () => {
      const d = document.getElementById("ntCustomizeDrawer");
      const b = document.getElementById("btnNtCustomize");
      if (d && !d.hidden) {
        d.hidden = true;
        b?.setAttribute("aria-expanded", "false");
      }
    });
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        const d = document.getElementById("ntCustomizeDrawer");
        const b = document.getElementById("btnNtCustomize");
        if (d && !d.hidden) {
          d.hidden = true;
          b?.setAttribute("aria-expanded", "false");
        }
      }
    });
  }
  root.querySelectorAll("[data-nt-wp]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const nextWp = btn.dataset.ntWp || "none";
      const nextSettings = { ...(data.settings || {}), newtab_wallpaper: nextWp };
      document.body.dataset.wallpaper = nextWp;
      document.body.classList.toggle("has-wallpaper", nextWp !== "none");
      document.documentElement.style.setProperty("--nt-custom-bg", "none");
      root.querySelectorAll("[data-nt-wp]").forEach((el) => {
        const active = el.dataset.ntWp === nextWp;
        el.classList.toggle("active", active);
        el.setAttribute("aria-pressed", active ? "true" : "false");
      });
      send("SaveSettings", { settings: nextSettings });
    });
  });
  document.getElementById("btnNtPickWp")?.addEventListener("click", () => {
    setDrawerOpen(false);
    send("PickNewTabWallpaper");
  });
  document.getElementById("btnNtClearWp")?.addEventListener("click", () => {
    setDrawerOpen(false);
    send("ClearNewTabWallpaper");
  });
  document.getElementById("btnNtMoreAppearance")?.addEventListener("click", () => {
    send("OpenInternalPage", { page: "settings" });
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
              <div class="row-title">${esc(l.name)} <span class="badge">${esc(t("rulesBadge", { n: l.rule_count.toLocaleString() }))}</span></div>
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

      <div class="card" style="margin-bottom:14px;">
        <div class="row-title" style="margin-bottom:4px;">${esc(t("webstoreInstallTitle"))}</div>
        <div class="row-meta" style="margin-bottom:10px;white-space:normal;">${esc(t("webstoreInstallSub"))}</div>
        <form id="extWebstoreForm" style="display:flex;gap:8px;flex-wrap:wrap;">
          <input id="extWebstoreInput" type="text" class="text-input" placeholder="${esc(t("webstoreInputPlaceholder"))}" style="flex:1;min-width:240px;" />
          <button type="submit" class="btn btn-primary">${ICONS.download}<span>${esc(t("webstoreInstallBtn"))}</span></button>
        </form>
      </div>

      <div class="stats-grid" style="grid-template-columns:repeat(auto-fill, minmax(310px, 1fr));">
        ${list.map((ext) => `
          <div class="card ${ext.enabled ? "" : "ext-card disabled"}" style="display:flex;flex-direction:column;justify-content:space-between;gap:12px;margin:0;">
            <div style="display:flex;gap:12px;align-items:flex-start;">
              ${typeof ext.icon_data_url === "string" && ext.icon_data_url.startsWith("data:image/")
                ? `<img src="${esc(ext.icon_data_url)}" alt="" width="36" height="36" style="width:36px;height:36px;border-radius:7px;" />`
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
  document.getElementById("extWebstoreForm")?.addEventListener("submit", (e) => {
    e.preventDefault();
    const val = document.getElementById("extWebstoreInput")?.value?.trim() || "";
    if (val) send("InstallExtensionFromWebstore", { input: val });
  });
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

function renderHistoryPage(data) {
  const items = data.history || [];
  const recentlyClosed = data.recently_closed || [];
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

      ${recentlyClosed.length > 0 ? `
        <section class="card hist-recent-box">
          <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;">
            <strong style="display:inline-flex;align-items:center;gap:6px;font-size:13px;">${ICONS.reload}<span>${esc(t("recentlyClosedTitle"))}</span></strong>
            <button id="btnClearRecentClosed" type="button" class="btn-sm">${esc(t("clearRecentlyClosed"))}</button>
          </div>
          <div class="hist-recent-list">
            ${recentlyClosed.map((c) => {
              const fav = window.FEROX_FAVICON(c.url);
              return `<button type="button" class="hist-recent-chip" data-reopen-id="${c.id}" title="${esc(c.url)}">
                ${fav ? `<img src="${esc(fav)}" alt="" width="14" height="14" data-hist-fav="1" />` : ICONS.globe}
                <span>${esc(c.title || c.url)}</span>
              </button>`;
            }).join("")}
          </div>
        </section>
      ` : ""}

      <div id="histList" class="section-block" style="padding-top:0;"></div>
    </main>
  `;

  root.querySelectorAll("[data-reopen-id]").forEach((btn) => {
    btn.addEventListener("click", () => send("ReopenClosedTabItem", { id: Number(btn.dataset.reopenId) }));
  });
  document.getElementById("btnClearRecentClosed")?.addEventListener("click", () => send("ClearClosedTabs"));

  const now = new Date();
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime() / 1000;
  const startOfYesterday = startOfToday - 86400;
  const bucketFor = (ts) => {
    if (ts >= startOfToday) return "today";
    if (ts >= startOfYesterday) return "yesterday";
    return "older";
  };
  const bucketLabel = (key) =>
    key === "today" ? t("histToday") : key === "yesterday" ? t("histYesterday") : t("histOlder");

  const draw = () => {
    const filtered = historyQuery
      ? items.filter((i) => (i.title + " " + i.url).toLowerCase().includes(historyQuery.toLowerCase()))
      : items;
    const slice = filtered.slice(0, historyLimit);
    const remaining = filtered.length - slice.length;
    const container = document.getElementById("histList");

    let html = "";
    let lastBucket = "";
    slice.forEach((i) => {
      const b = bucketFor(i.visited_at || 0);
      if (b !== lastBucket) {
        lastBucket = b;
        html += `<div class="hist-group-header">${esc(bucketLabel(b))}</div>`;
      }
      const fav = window.FEROX_FAVICON(i.url);
      html += `
        <div class="row-item">
          <button type="button" class="row-link" data-open="${esc(i.url)}" style="display:flex;align-items:center;gap:10px;">
            <span class="bm-favicon">${fav ? `<img src="${esc(fav)}" alt="" width="16" height="16" data-hist-fav="1" />` : ICONS.globe}</span>
            <span style="min-width:0;flex:1;">
              <div class="row-title">${esc(i.title)}</div>
              <div class="row-meta">${esc(i.url)} • ${i.visit_count} ${esc(t("visits"))} • ${fmtDate(i.visited_at)}</div>
            </span>
          </button>
          <div style="display:flex;gap:6px;flex-shrink:0;">
            <button type="button" class="btn-sm" data-open-bg="${esc(i.url)}" title="${esc(t("histOpenNewTab"))}" aria-label="${esc(t("histOpenNewTab"))}">${ICONS.arrowRight}</button>
            <button type="button" class="btn-sm" data-copy-hist="${esc(i.url)}">${esc(t("histCopyUrl"))}</button>
            <button type="button" class="btn-sm btn-danger" data-del="${i.id}">${esc(t("delete"))}</button>
          </div>
        </div>
      `;
    });

    container.innerHTML = html
      + (remaining > 0 ? `<div style="padding:12px 0;text-align:center;"><button id="btnHistMore" type="button" class="btn">${esc(t("showMore", { n: remaining }))}</button></div>` : "")
      || `<div class="row-meta" style="padding:12px 0;">${esc(t("noHistory"))}</div>`;

    container.querySelectorAll("img[data-hist-fav]").forEach((img) => {
      img.addEventListener("error", () => {
        if (img.parentElement) img.parentElement.innerHTML = ICONS.globe;
      });
    });
    container.querySelectorAll("[data-open]").forEach((el) => {
      el.addEventListener("click", () => send("Navigate", { input: el.dataset.open }));
    });
    container.querySelectorAll("[data-open-bg]").forEach((el) => {
      el.addEventListener("click", () => send("NewTab", { url: el.dataset.openBg, private: false, active: false }));
    });
    container.querySelectorAll("[data-copy-hist]").forEach((el) => {
      el.addEventListener("click", () => send("CopyText", { text: el.dataset.copyHist, clean_url: false, toast: t("ctxCopiedText") }));
    });
    container.querySelectorAll("[data-del]").forEach((el) => {
      el.addEventListener("click", () => send("DeleteHistoryItem", { id: Number(el.dataset.del) }));
    });
    document.getElementById("btnHistMore")?.addEventListener("click", () => {
      historyLimit += 60;
      draw();
    });
  };

  root.querySelectorAll("img[data-hist-fav]").forEach((img) => {
    img.addEventListener("error", () => {
      const sp = document.createElement("span");
      sp.style.display = "inline-flex";
      sp.innerHTML = ICONS.globe;
      img.replaceWith(sp);
    });
  });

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

const CANONICAL_DEFAULT_BM_FOLDER = "Thanh dấu trang";

function normalizeBookmarkFolder(raw) {
  const trimmed = (raw || "").trim();
  const low = trimmed.toLowerCase();
  if (!trimmed || low === "thanh dấu trang" || low === "bookmarks bar") {
    return CANONICAL_DEFAULT_BM_FOLDER;
  }
  return trimmed;
}

function displayBookmarkFolder(folder) {
  const canonical = normalizeBookmarkFolder(folder);
  return canonical === CANONICAL_DEFAULT_BM_FOLDER ? t("bookmarksBar") : canonical;
}

function renderBookmarksPage(data) {
  renderBookmarksWorkspace(root, data, { embedded: false });
}

function renderBookmarksWorkspace(mountEl, data, opts = {}) {
  if (!mountEl) return;
  const embedded = Boolean(opts.embedded);
  const bms = data.bookmarks || [];
  const detected = (data.detected_browsers || []).filter((b) => b.has_bookmarks);

  const validIds = new Set(bms.map((b) => b.id));
  for (const sid of Array.from(bmSelectedIds)) {
    if (!validIds.has(sid)) bmSelectedIds.delete(sid);
  }
  if (bmEditingId !== null && !validIds.has(bmEditingId)) {
    bmEditingId = null;
  }

  const folderCounts = new Map();
  bms.forEach((b) => {
    const f = normalizeBookmarkFolder(b.folder);
    folderCounts.set(f, (folderCounts.get(f) || 0) + 1);
  });
  const folders = Array.from(folderCounts.keys()).sort((a, b) => {
    if (a === CANONICAL_DEFAULT_BM_FOLDER) return -1;
    if (b === CANONICAL_DEFAULT_BM_FOLDER) return 1;
    return a.localeCompare(b);
  });
  if (bmActiveFolder !== "__all__") {
    bmActiveFolder = normalizeBookmarkFolder(bmActiveFolder);
    if (!folderCounts.has(bmActiveFolder)) {
      bmActiveFolder = "__all__";
      bmRenamingFolder = false;
    }
  }

  const defaultAddFolder = bmActiveFolder === "__all__"
    ? t("bookmarksBar")
    : displayBookmarkFolder(bmActiveFolder);
  const activeFolderLabel = bmActiveFolder === "__all__"
    ? t("bmAllFolders")
    : displayBookmarkFolder(bmActiveFolder);

  const bmFavHtml = (u) => {
    const fav = window.FEROX_FAVICON ? window.FEROX_FAVICON(u) : "";
    if (fav) {
      return `<img src="${esc(fav)}" alt="" width="16" height="16" style="border-radius:4px;flex-shrink:0;" onerror="this.style.display='none'" />`;
    }
    return `<span style="display:inline-flex;color:var(--accent);flex-shrink:0;">${u.startsWith("ferox://") ? ICONS.bolt : ICONS.starFilled}</span>`;
  };

  const folderTabsHtml = `
    <button type="button" role="tab" class="${embedded ? "bm-folder-pill-btn" : "settings-nav-btn bm-folder-btn"} ${bmActiveFolder === "__all__" ? "active" : ""}" data-bm-folder="__all__" aria-selected="${bmActiveFolder === "__all__" ? "true" : "false"}">
      ${ICONS.star}
      <span>${esc(t("bmAllFolders"))}</span>
      <span class="vtab-group-count">${bms.length}</span>
    </button>
    ${folders.map((f) => `
      <button type="button" role="tab" class="${embedded ? "bm-folder-pill-btn" : "settings-nav-btn bm-folder-btn"} ${bmActiveFolder === f ? "active" : ""}" data-bm-folder="${esc(f)}" aria-selected="${bmActiveFolder === f ? "true" : "false"}">
        ${ICONS.folder}
        <span>${esc(displayBookmarkFolder(f))}</span>
        <span class="vtab-group-count">${folderCounts.get(f)}</span>
      </button>
    `).join("")}
  `;

  const workspaceInner = `
    <div class="bm-toolbar">
      <div style="display:flex;align-items:center;gap:10px;flex-wrap:wrap;min-width:0;flex:1;">
        ${embedded ? `<div class="settings-search-wrap" style="min-width:210px;flex:1;max-width:300px;">${ICONS.search}<input id="bmSearchInput" type="search" class="settings-search-input" value="${esc(bmSearchQuery)}" placeholder="${esc(t("bmSearchPlaceholder"))}" aria-label="${esc(t("bmSearchPlaceholder"))}" /></div>` : `<h2 class="settings-pane-heading">${esc(activeFolderLabel)}</h2>`}
        ${bmActiveFolder !== "__all__" ? `
          <button id="btnBmOpenFolder" type="button" class="btn-sm">${ICONS.arrowRight}<span>${esc(t("bmOpenFolderAll"))}</span></button>
          <button id="btnBmRenameToggle" type="button" class="btn-sm">${esc(t("bmRenameFolder"))}</button>
          <button id="btnBmDeleteFolder" type="button" class="btn-sm btn-danger">${esc(t("bmDeleteFolder"))}</button>
        ` : ""}
      </div>
      <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
        <select id="bmSortSelect" class="select-input" aria-label="Sort bookmarks">
          <option value="newest" ${bmSortBy === "newest" ? "selected" : ""}>${esc(t("bmSortNewest"))}</option>
          <option value="title" ${bmSortBy === "title" ? "selected" : ""}>${esc(t("bmSortTitle"))}</option>
          <option value="domain" ${bmSortBy === "domain" ? "selected" : ""}>${esc(t("bmSortDomain"))}</option>
        </select>
        ${detected.length > 0 ? `<button id="btnImportFromBrowser" type="button" class="btn">${ICONS.importIcon}<span>${esc(t("importFromBrowserBtn"))}</span></button>` : ""}
        <button id="btnImportHtml" type="button" class="btn">${ICONS.importIcon}<span>${esc(t("importHtml"))}</span></button>
        <button id="btnExportHtml" type="button" class="btn">${ICONS.exportIcon}<span>${esc(t("exportHtml"))}</span></button>
      </div>
    </div>

    ${embedded ? `<div class="bm-folder-pills" role="tablist" aria-label="${esc(t("bmFoldersHeading"))}">${folderTabsHtml}</div>` : ""}

    ${bmActiveFolder !== "__all__" && bmRenamingFolder ? `
      <form id="bmRenameFolderForm" class="card bm-edit-form" style="margin-bottom:10px;">
        <input id="bmRenameFolderInput" class="text-input" value="${esc(displayBookmarkFolder(bmActiveFolder))}" style="flex:1;" maxlength="60" />
        <button type="submit" class="btn btn-primary">${esc(t("bmSaveEdit"))}</button>
        <button id="btnBmRenameCancel" type="button" class="btn">${esc(t("bmCancel"))}</button>
      </form>
    ` : ""}

    <form id="bmAddForm" class="bm-add-form">
      <input id="bmTitle" class="text-input" style="flex:1;min-width:140px;"
             aria-label="${esc(t("bmTitleLabel"))}"
             placeholder="${esc(t("bmTitlePlaceholder"))}" />
      <input id="bmUrl" class="text-input" style="flex:2;min-width:180px;"
             aria-label="${esc(t("bmUrlLabel"))}"
             placeholder="${esc(t("bmUrlPlaceholder"))}" />
      <input id="bmFolderInput" list="bmFolderList" class="text-input" style="width:165px;"
             value="${esc(defaultAddFolder)}" placeholder="${esc(t("bmFolderPlaceholder"))}" />
      <datalist id="bmFolderList">
        ${folders.map((f) => `<option value="${esc(displayBookmarkFolder(f))}"></option>`).join("")}
      </datalist>
      <button type="submit" class="btn btn-primary">${ICONS.plus}<span>${esc(t("addBookmark"))}</span></button>
    </form>
    <div id="bmErr" class="inline-error" role="alert" style="display:none;margin-bottom:8px;"></div>

    <div id="bmBulkBar" class="bm-bulk-bar" hidden>
      <label class="clear-opt"><input id="bmSelectAll" type="checkbox" /><span>${esc(t("bmSelectAll"))} (<span id="bmSelectedCount">0</span>)</span></label>
      <button id="btnBmDeleteSelected" type="button" class="btn-sm btn-danger">${esc(t("bmDeleteSelected"))}</button>
    </div>

    <div id="bmListWrap" class="section-block" style="padding-top:0;"></div>
  `;

  if (embedded) {
    mountEl.innerHTML = workspaceInner;
  } else {
    mountEl.innerHTML = `
      <main class="page-shell settings-shell">
        <div class="bm-layout">
          <aside class="settings-nav" aria-label="${esc(t("bmFoldersHeading"))}">
            <div class="settings-nav-brand">
              <h1 class="page-title">${ICONS.starFilled}<span>${esc(t("bookmarksTitle"))}</span></h1>
              <div class="page-subtitle">${esc(t("bookmarksCount", { n: bms.length }))}</div>
            </div>
            <div class="settings-search-wrap">
              ${ICONS.search}
              <input id="bmSearchInput" type="search" class="settings-search-input" value="${esc(bmSearchQuery)}"
                     placeholder="${esc(t("bmSearchPlaceholder"))}" aria-label="${esc(t("bmSearchPlaceholder"))}" />
            </div>
            <div class="popup-section-title" style="padding:2px 4px 0;">${esc(t("bmFoldersHeading"))}</div>
            <div class="settings-nav-list" role="tablist" aria-orientation="vertical">
              ${folderTabsHtml}
            </div>
          </aside>
          <div class="settings-content">${workspaceInner}</div>
        </div>
      </main>
    `;
  }

  const listWrap = mountEl.querySelector("#bmListWrap");
  const bulkBar = mountEl.querySelector("#bmBulkBar");
  const selectAllEl = mountEl.querySelector("#bmSelectAll");
  const selectedCountEl = mountEl.querySelector("#bmSelectedCount");
  const delSelectedBtn = mountEl.querySelector("#btnBmDeleteSelected");

  const getFilteredBookmarks = () => {
    const q = bmSearchQuery.trim().toLowerCase();
    let list = bms.filter((b) => {
      const f = normalizeBookmarkFolder(b.folder);
      if (bmActiveFolder !== "__all__" && f !== bmActiveFolder) return false;
      if (!q) return true;
      const displayF = displayBookmarkFolder(f);
      return `${b.title} ${b.url} ${f} ${displayF}`.toLowerCase().includes(q);
    });
    if (bmSortBy === "title") {
      list = [...list].sort((a, b) => (a.title || a.url).localeCompare(b.title || b.url));
    } else if (bmSortBy === "domain") {
      list = [...list].sort((a, b) => extractHost(a.url).localeCompare(extractHost(b.url)) || (a.title || "").localeCompare(b.title || ""));
    }
    return list;
  };

  const syncBulkBar = (filtered) => {
    const visibleSelected = filtered.filter((b) => bmSelectedIds.has(b.id)).length;
    if (bulkBar) bulkBar.hidden = bmSelectedIds.size === 0;
    if (selectedCountEl) selectedCountEl.textContent = String(bmSelectedIds.size);
    if (selectAllEl) {
      selectAllEl.checked = filtered.length > 0 && visibleSelected === filtered.length;
    }
  };

  const drawList = () => {
    const filtered = getFilteredBookmarks();
    syncBulkBar(filtered);

    if (filtered.length === 0) {
      listWrap.innerHTML = `<div class="row-meta" style="padding:18px 0;">${esc(bms.length === 0 ? t("noBookmarks") : t("bmEmptySearch"))}</div>`;
      return;
    }

    listWrap.innerHTML = filtered.map((b) => {
      const folderName = normalizeBookmarkFolder(b.folder);
      const folderLabel = displayBookmarkFolder(folderName);
      if (bmEditingId === b.id) {
        return `
          <form class="bm-row bm-edit-form" data-edit-form="${b.id}">
            <input type="text" class="text-input" data-edit-title value="${esc(b.title)}" placeholder="${esc(t("bmTitlePlaceholder"))}" style="flex:1;min-width:120px;" />
            <input type="text" class="text-input" data-edit-url value="${esc(b.url)}" placeholder="${esc(t("bmUrlPlaceholder"))}" style="flex:2;min-width:160px;" />
            <input type="text" list="bmFolderList" class="text-input" data-edit-folder value="${esc(folderLabel)}" placeholder="${esc(t("bmFolderPlaceholder"))}" style="width:140px;" />
            <button type="submit" class="btn-sm btn-primary">${esc(t("bmSaveEdit"))}</button>
            <button type="button" class="btn-sm" data-edit-cancel>${esc(t("bmCancel"))}</button>
          </form>
        `;
      }
      const checked = bmSelectedIds.has(b.id);
      return `
        <div class="bm-row ${checked ? "selected" : ""}">
          <input type="checkbox" class="bm-row-check" data-bm-check="${b.id}" ${checked ? "checked" : ""} aria-label="Select ${esc(b.title)}" />
          <button type="button" class="bm-row-main" data-open="${esc(b.url)}">
            ${bmFavHtml(b.url)}
            <div style="min-width:0;flex:1;">
              <div class="row-title" style="display:flex;align-items:center;gap:6px;">
                <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(b.title || b.url)}</span>
                <span class="bm-folder-pill">${esc(folderLabel)}</span>
              </div>
              <div class="row-meta" style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(b.url)}</div>
            </div>
          </button>
          <div class="bm-row-actions">
            <button type="button" class="btn-sm" data-open-bg="${esc(b.url)}" title="${esc(t("bmOpenNewTab"))}" aria-label="${esc(t("bmOpenNewTab"))}">${ICONS.arrowRight}</button>
            <button type="button" class="btn-sm" data-copy-url="${esc(b.url)}" title="${esc(t("bmCopyUrl"))}">${esc(t("bmCopyUrl"))}</button>
            <button type="button" class="btn-sm" data-edit-bm="${b.id}">${esc(t("bmEdit"))}</button>
            <button type="button" class="btn-sm btn-danger" data-del="${b.id}">${esc(t("delete"))}</button>
          </div>
        </div>
      `;
    }).join("");

    listWrap.querySelectorAll("[data-bm-check]").forEach((cb) => {
      cb.addEventListener("change", () => {
        const id = Number(cb.dataset.bmCheck);
        if (cb.checked) bmSelectedIds.add(id);
        else bmSelectedIds.delete(id);
        cb.closest(".bm-row")?.classList.toggle("selected", cb.checked);
        syncBulkBar(filtered);
      });
    });
    listWrap.querySelectorAll("[data-open]").forEach((el) => {
      el.addEventListener("click", () => send("Navigate", { input: el.dataset.open }));
    });
    listWrap.querySelectorAll("[data-open-bg]").forEach((el) => {
      el.addEventListener("click", () => send("NewTab", { url: el.dataset.openBg, private: false, active: false }));
    });
    listWrap.querySelectorAll("[data-copy-url]").forEach((el) => {
      el.addEventListener("click", () => {
        send("CopyText", { text: el.dataset.copyUrl, clean_url: false, toast: t("bmCopiedUrl") });
      });
    });
    listWrap.querySelectorAll("[data-edit-bm]").forEach((el) => {
      el.addEventListener("click", () => {
        bmEditingId = Number(el.dataset.editBm);
        drawList();
      });
    });
    listWrap.querySelectorAll("[data-edit-cancel]").forEach((el) => {
      el.addEventListener("click", () => {
        bmEditingId = null;
        drawList();
      });
    });
    listWrap.querySelectorAll("[data-edit-form]").forEach((form) => {
      form.addEventListener("submit", (e) => {
        e.preventDefault();
        const id = Number(form.dataset.editForm);
        const title = form.querySelector("[data-edit-title]")?.value?.trim() || "";
        const url = form.querySelector("[data-edit-url]")?.value?.trim() || "";
        const folder = normalizeBookmarkFolder(form.querySelector("[data-edit-folder]")?.value);
        if (!url) return;
        bmEditingId = null;
        send("UpdateBookmark", { id, title: title || url, url, folder });
      });
    });
    listWrap.querySelectorAll("[data-del]").forEach((el) => {
      el.addEventListener("click", () => send("DeleteBookmark", { id: Number(el.dataset.del) }));
    });
  };

  drawList();

  mountEl.querySelectorAll("[data-bm-folder]").forEach((btn) => {
    btn.addEventListener("click", () => {
      bmActiveFolder = btn.dataset.bmFolder || "__all__";
      bmRenamingFolder = false;
      bmEditingId = null;
      bmSelectedIds.clear();
      renderBookmarksWorkspace(mountEl, data, opts);
    });
  });

  mountEl.querySelector("#bmSearchInput")?.addEventListener("input", (e) => {
    bmSearchQuery = e.target.value;
    drawList();
  });

  mountEl.querySelector("#bmSortSelect")?.addEventListener("change", (e) => {
    bmSortBy = e.target.value || "newest";
    drawList();
  });

  selectAllEl?.addEventListener("change", () => {
    const filtered = getFilteredBookmarks();
    if (selectAllEl.checked) {
      filtered.forEach((b) => bmSelectedIds.add(b.id));
    } else {
      filtered.forEach((b) => bmSelectedIds.delete(b.id));
    }
    drawList();
  });

  if (delSelectedBtn) {
    armConfirm(delSelectedBtn, () => t("bmConfirmDeleteSelected", { n: bmSelectedIds.size }), () => {
      const ids = Array.from(bmSelectedIds);
      bmSelectedIds.clear();
      send("DeleteBookmarksBatch", { ids });
    });
  }

  mountEl.querySelector("#btnBmOpenFolder")?.addEventListener("click", () => {
    if (bmActiveFolder !== "__all__") send("OpenBookmarkFolder", { folder: bmActiveFolder });
  });
  mountEl.querySelector("#btnBmRenameToggle")?.addEventListener("click", () => {
    bmRenamingFolder = !bmRenamingFolder;
    renderBookmarksWorkspace(mountEl, data, opts);
    if (bmRenamingFolder) mountEl.querySelector("#bmRenameFolderInput")?.focus();
  });
  mountEl.querySelector("#btnBmRenameCancel")?.addEventListener("click", () => {
    bmRenamingFolder = false;
    renderBookmarksWorkspace(mountEl, data, opts);
  });
  mountEl.querySelector("#bmRenameFolderForm")?.addEventListener("submit", (e) => {
    e.preventDefault();
    const rawNext = mountEl.querySelector("#bmRenameFolderInput")?.value?.trim() || "";
    const nextName = normalizeBookmarkFolder(rawNext);
    if (!rawNext || nextName === bmActiveFolder) {
      bmRenamingFolder = false;
      renderBookmarksWorkspace(mountEl, data, opts);
      return;
    }
    const oldName = bmActiveFolder;
    bmActiveFolder = nextName;
    bmRenamingFolder = false;
    send("RenameBookmarkFolder", { old_folder: oldName, new_folder: nextName });
  });
  const delFolderBtn = mountEl.querySelector("#btnBmDeleteFolder");
  if (delFolderBtn && bmActiveFolder !== "__all__") {
    armConfirm(delFolderBtn, t("bmConfirmDeleteFolder"), () => {
      const target = bmActiveFolder;
      bmActiveFolder = "__all__";
      send("DeleteBookmarkFolder", { folder: target });
    });
  }

  mountEl.querySelector("#bmAddForm")?.addEventListener("submit", (e) => {
    e.preventDefault();
    const title = mountEl.querySelector("#bmTitle")?.value.trim() || "";
    const urlEl = mountEl.querySelector("#bmUrl");
    const errEl = mountEl.querySelector("#bmErr");
    const folder = normalizeBookmarkFolder(mountEl.querySelector("#bmFolderInput")?.value);
    const url = urlEl?.value.trim() || "";
    if (!url) {
      if (errEl) {
        errEl.textContent = t("bmUrlErr");
        errEl.style.display = "block";
      }
      urlEl?.focus();
      return;
    }
    if (errEl) errEl.style.display = "none";
    send("AddBookmark", { title: title || url, url, folder });
  });

  const importBrowserBtn = mountEl.querySelector("#btnImportFromBrowser");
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
  mountEl.querySelector("#btnImportHtml")?.addEventListener("click", () => send("ImportBookmarksHtml"));
  mountEl.querySelector("#btnExportHtml")?.addEventListener("click", () => send("ExportBookmarksHtml"));
}

const dlSpeedMap = new Map();
let latestDownloadsData = [];
let dlPageLang = "";

function formatPageDlSpeedEta(d) {
  if (!d || d.state !== "in_progress") {
    dlSpeedMap.delete(d?.id);
    return "";
  }
  const now = Date.now();
  const prev = dlSpeedMap.get(d.id);
  let bps = prev?.bps || 0;
  if (prev) {
    const dt = (now - prev.ts) / 1000;
    const db = (d.received_bytes || 0) - prev.bytes;
    if (dt >= 0.35 && db >= 0) {
      const inst = db / dt;
      bps = prev.bps > 0 ? prev.bps * 0.65 + inst * 0.35 : inst;
      dlSpeedMap.set(d.id, { bytes: d.received_bytes || 0, ts: now, bps });
    }
  } else {
    dlSpeedMap.set(d.id, { bytes: d.received_bytes || 0, ts: now, bps: 0 });
  }
  if (bps < 1024) return "";
  const speedText = `${fmtBytes(bps)}/s`;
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

function buildDownloadRowHtml(d) {
  const pct = d.total_bytes > 0 ? Math.min(100, Math.round((d.received_bytes / d.total_bytes) * 100)) : 0;
  const speedEta = formatPageDlSpeedEta(d);
  const riskLevel = d.risk_level || "safe";
  const riskBadge = riskLevel === "danger"
    ? `<span class="risk-badge danger">${esc(t("dlRiskDanger"))}</span>`
    : riskLevel === "warn"
    ? `<span class="risk-badge warn">${esc(t("dlRiskWarn"))}</span>`
    : "";
  const canRetry = d.state === "interrupted" && /^https?:\/\//i.test(d.url || "");
  return `<div class="row-item" data-dl-id="${d.id}" data-dl-state="${esc(d.state)}">
    <div class="row-main">
      <div class="row-title">${esc(d.filename)} <span class="badge" data-dl-badge>${esc(dlStateLabel(d.state))}${d.total_bytes > 0 && (d.state === "in_progress" || d.state === "paused") ? ` ${pct}%` : ""}</span> ${riskBadge}</div>
      <div class="row-meta" data-dl-meta>${esc(d.save_path)} • ${fmtBytes(d.received_bytes)}${d.total_bytes > 0 ? " / " + fmtBytes(d.total_bytes) : ""}${speedEta ? " • " + esc(speedEta) : ""}</div>
      ${d.risk_reason ? `<div class="row-meta" style="color:var(--${riskLevel === "danger" ? "danger" : "warn"});white-space:normal;">${esc(d.risk_reason)}</div>` : ""}
      ${(d.state === "in_progress" || d.state === "paused") ? `<div class="progress-bar" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${pct}"><div class="progress-fill${d.state === "paused" ? " paused" : ""}" style="width:${pct}%"></div></div>` : ""}
    </div>
    <div class="dl-row-actions">
      ${d.url ? `<button type="button" class="btn-sm" data-copy-dl="${esc(d.url)}">${esc(t("dlCopyLink"))}</button>` : ""}
      ${d.state === "pending_confirm" ? `<button type="button" class="btn-sm" data-approve="${d.id}">${esc(t("dlKeepBtn"))}</button><button type="button" class="btn-sm btn-danger" data-cancel="${d.id}">${esc(t("dlDiscardBtn"))}</button>` : ""}
      ${d.state === "completed" ? `<button type="button" class="btn-sm" data-open="${d.id}">${esc(t("openFile"))}</button><button type="button" class="btn-sm" data-folder="${d.id}">${esc(t("openFolder"))}</button><button type="button" class="btn-sm" data-remove="${d.id}">${esc(t("dlRemove"))}</button>` : ""}
      ${d.state === "in_progress" ? `<button type="button" class="btn-sm" data-pause="${d.id}">${esc(t("pause"))}</button><button type="button" class="btn-sm" data-cancel="${d.id}">${esc(t("cancel"))}</button>` : ""}
      ${d.state === "paused" ? `<button type="button" class="btn-sm" data-resume="${d.id}">${esc(t("resume"))}</button><button type="button" class="btn-sm" data-cancel="${d.id}">${esc(t("cancel"))}</button>` : ""}
      ${d.state === "interrupted" ? `${canRetry ? `<button type="button" class="btn-sm" data-retry="${d.id}">${esc(t("dlRetry"))}</button>` : ""}<button type="button" class="btn-sm" data-remove="${d.id}">${esc(t("dlRemove"))}</button>` : ""}
    </div>
  </div>`;
}

function bindDownloadRowActions(row) {
  row.querySelectorAll("[data-copy-dl]").forEach((b) => b.addEventListener("click", () => send("CopyText", { text: b.dataset.copyDl, clean_url: false, toast: t("ctxCopiedText") })));
  row.querySelectorAll("[data-approve]").forEach((b) => b.addEventListener("click", () => send("ApproveDownload", { id: Number(b.dataset.approve) })));
  row.querySelectorAll("[data-open]").forEach((b) => b.addEventListener("click", () => send("OpenDownloadFile", { id: Number(b.dataset.open) })));
  row.querySelectorAll("[data-folder]").forEach((b) => b.addEventListener("click", () => send("ShowDownloadInFolder", { id: Number(b.dataset.folder) })));
  row.querySelectorAll("[data-pause]").forEach((b) => b.addEventListener("click", () => send("PauseDownload", { id: Number(b.dataset.pause) })));
  row.querySelectorAll("[data-resume]").forEach((b) => b.addEventListener("click", () => send("ResumeDownload", { id: Number(b.dataset.resume) })));
  row.querySelectorAll("[data-cancel]").forEach((b) => b.addEventListener("click", () => send("CancelDownload", { id: Number(b.dataset.cancel) })));
  row.querySelectorAll("[data-retry]").forEach((b) => b.addEventListener("click", () => send("RetryDownload", { id: Number(b.dataset.retry) })));
  row.querySelectorAll("[data-remove]").forEach((b) => b.addEventListener("click", () => send("RemoveDownload", { id: Number(b.dataset.remove) })));
}

function patchDownloadsList() {
  const listWrap = document.getElementById("dlListWrap");
  if (!listWrap) return;
  const q = dlSearchQuery.trim().toLowerCase();
  const filtered = latestDownloadsData.filter((d) => {
    if (dlStatusFilter === "active" && !["in_progress", "paused", "pending_confirm"].includes(d.state)) return false;
    if (dlStatusFilter === "completed" && d.state !== "completed") return false;
    if (dlStatusFilter === "interrupted" && d.state !== "interrupted") return false;
    if (q && !`${d.filename} ${d.url} ${d.save_path}`.toLowerCase().includes(q)) return false;
    return true;
  });

  if (filtered.length === 0) {
    listWrap.innerHTML = `<div class="row-meta" style="padding:12px 0;">${esc(t("noDownloads"))}</div>`;
    return;
  }

  const existingRows = new Map();
  listWrap.querySelectorAll("[data-dl-id]").forEach((el) => {
    existingRows.set(Number(el.dataset.dlId), el);
  });

  const keepIds = new Set(filtered.map((d) => d.id));
  const emptyMsg = listWrap.querySelector(".row-meta:not([data-dl-meta])");
  if (emptyMsg && emptyMsg.parentElement === listWrap) emptyMsg.remove();

  // Remove stale rows
  for (const [id, el] of existingRows.entries()) {
    if (!keepIds.has(id)) {
      el.remove();
      existingRows.delete(id);
    }
  }

  // Update in place whenever state is unchanged so clicks/focus/confirm never get interrupted.
  let prevNode = null;
  for (const d of filtered) {
    const pct = d.total_bytes > 0 ? Math.min(100, Math.round((d.received_bytes / d.total_bytes) * 100)) : 0;
    let row = existingRows.get(d.id);
    if (!row || row.dataset.dlState !== d.state) {
      const tpl = document.createElement("div");
      tpl.innerHTML = buildDownloadRowHtml(d);
      const nextRow = tpl.firstElementChild;
      bindDownloadRowActions(nextRow);
      if (row) row.replaceWith(nextRow);
      else if (prevNode) prevNode.after(nextRow);
      else listWrap.prepend(nextRow);
      row = nextRow;
    } else {
      const badgeEl = row.querySelector("[data-dl-badge]");
      if (badgeEl) {
        badgeEl.textContent = `${dlStateLabel(d.state)}${d.total_bytes > 0 && (d.state === "in_progress" || d.state === "paused") ? ` ${pct}%` : ""}`;
      }
      const metaEl = row.querySelector("[data-dl-meta]");
      if (metaEl) {
        const speedEta = formatPageDlSpeedEta(d);
        metaEl.textContent = `${d.save_path} • ${fmtBytes(d.received_bytes)}${d.total_bytes > 0 ? " / " + fmtBytes(d.total_bytes) : ""}${speedEta ? " • " + speedEta : ""}`;
      }
      const bar = row.querySelector(".progress-bar");
      if (bar) {
        bar.setAttribute("aria-valuenow", String(pct));
        const fill = bar.querySelector(".progress-fill");
        if (fill) {
          fill.style.width = `${pct}%`;
          fill.classList.toggle("paused", d.state === "paused");
        }
      }
    }
    if (prevNode && prevNode.nextElementSibling !== row) {
      prevNode.after(row);
    }
    prevNode = row;
  }
}

function renderDownloadsPage(data) {
  latestDownloadsData = data.downloads || [];
  const dls = latestDownloadsData;
  const s = data.settings || {};
  const askSave = Boolean(s.ask_where_to_save);
  const saveDirText = s.download_dir || t("downloadDirDefault");

  if (document.getElementById("dlListWrap") && dlPageLang === currentLang) {
    const countEl = document.getElementById("dlSubtitleCount");
    if (countEl) countEl.textContent = t("downloadsCount", { n: dls.length });
    const askEl = document.getElementById("dlAskSaveToggle");
    if (askEl) askEl.checked = askSave;
    const dirEl = document.getElementById("dlCurrentDir");
    if (dirEl) dirEl.textContent = saveDirText;
    const clearBtn = document.getElementById("btnClearDl");
    if (clearBtn) clearBtn.hidden = dls.length === 0;
    const filterBar = document.getElementById("dlFilterBar");
    if (filterBar) filterBar.hidden = dls.length === 0;
    patchDownloadsList();
    return;
  }

  dlPageLang = currentLang;
  root.innerHTML = `
    <main class="page-shell">
      <div class="page-header">
        <div>
          <h1 class="page-title">${ICONS.download}<span>${esc(t("downloadsTitle"))}</span></h1>
          <div id="dlSubtitleCount" class="page-subtitle">${esc(t("downloadsCount", { n: dls.length }))}</div>
        </div>
        <div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center;">
          <button id="btnOpenDlFolder" type="button" class="btn">${ICONS.folder}<span>${esc(t("dlOpenFolderBtn"))}</span></button>
          <button id="btnClearDl" type="button" class="btn btn-danger" ${dls.length === 0 ? "hidden" : ""}>${esc(t("clearFinished"))}</button>
        </div>
      </div>
      <div class="dl-toolbar-card">
        <label class="dl-ask-toggle">
          <input id="dlAskSaveToggle" type="checkbox" ${askSave ? "checked" : ""} />
          <span>${esc(t("askWhereToSaveLabel"))}</span>
        </label>
        <div class="dl-dir-row">
          <span class="row-meta" id="dlCurrentDir" title="${esc(saveDirText)}">${esc(saveDirText)}</span>
          <button id="btnPickDlDirPage" type="button" class="btn-sm">${esc(t("dlChangeDirBtn"))}</button>
        </div>
      </div>
      <div id="dlFilterBar" class="dl-filter-bar" ${dls.length === 0 ? "hidden" : ""}>
        <input id="dlSearchInput" type="search" class="text-input" value="${esc(dlSearchQuery)}" placeholder="${esc(t("dlSearchPlaceholder"))}" aria-label="${esc(t("dlSearchPlaceholder"))}" style="flex:1;max-width:340px;" />
        <div class="dl-filter-pills" role="tablist">
          <button type="button" role="tab" class="dl-filter-pill ${dlStatusFilter === "all" ? "active" : ""}" data-dl-filter="all" aria-selected="${dlStatusFilter === "all" ? "true" : "false"}">${esc(t("dlFilterAll"))}</button>
          <button type="button" role="tab" class="dl-filter-pill ${dlStatusFilter === "active" ? "active" : ""}" data-dl-filter="active" aria-selected="${dlStatusFilter === "active" ? "true" : "false"}">${esc(t("dlFilterActive"))}</button>
          <button type="button" role="tab" class="dl-filter-pill ${dlStatusFilter === "completed" ? "active" : ""}" data-dl-filter="completed" aria-selected="${dlStatusFilter === "completed" ? "true" : "false"}">${esc(t("dlFilterCompleted"))}</button>
          <button type="button" role="tab" class="dl-filter-pill ${dlStatusFilter === "interrupted" ? "active" : ""}" data-dl-filter="interrupted" aria-selected="${dlStatusFilter === "interrupted" ? "true" : "false"}">${esc(t("dlFilterInterrupted"))}</button>
        </div>
      </div>
      <section id="dlListWrap" class="section-block" style="padding-top:0;"></section>
    </main>
  `;

  patchDownloadsList();
  document.getElementById("btnOpenDlFolder")?.addEventListener("click", () => send("OpenDownloadsFolder"));
  document.getElementById("btnPickDlDirPage")?.addEventListener("click", () => send("PickDownloadFolder"));
  document.getElementById("dlAskSaveToggle")?.addEventListener("change", (e) => {
    send("SetAskWhereToSave", { enabled: Boolean(e.target.checked) });
  });
  document.getElementById("dlSearchInput")?.addEventListener("input", (e) => {
    dlSearchQuery = e.target.value || "";
    patchDownloadsList();
  });
  root.querySelectorAll("[data-dl-filter]").forEach((btn) => {
    btn.addEventListener("click", () => {
      dlStatusFilter = btn.dataset.dlFilter || "all";
      root.querySelectorAll("[data-dl-filter]").forEach((b) => {
        const active = b.dataset.dlFilter === dlStatusFilter;
        b.classList.toggle("active", active);
        b.setAttribute("aria-selected", active ? "true" : "false");
      });
      patchDownloadsList();
    });
  });
  const clearBtn = document.getElementById("btnClearDl");
  if (clearBtn) armConfirm(clearBtn, t("confirmClearFinished"), () => send("ClearDownloads"));
}

function renderBlockedPage() {
  const qs = new URLSearchParams(window.location.search);
  const kind = qs.get("kind") || "threat";
  const targetUrl = qs.get("url") || "";
  const reason = qs.get("reason") || "";
  const issuer = qs.get("issuer") || "";
  const rawHttpFallback = qs.get("http_url") || "";
  const httpFallbackUrl = /^http:\/\//i.test(rawHttpFallback.trim()) ? rawHttpFallback.trim() : "";
  const titleKey = kind === "https"
    ? "blockedHttpsTitle"
    : kind === "cert"
    ? "blockedCertTitle"
    : "blockedThreatTitle";
  const descKey = kind === "https"
    ? "blockedHttpsDesc"
    : kind === "cert"
    ? "blockedCertDesc"
    : "blockedThreatDesc";
  root.innerHTML = `
    <main class="blocked-shell">
      <section class="blocked-card ${esc(kind)}" role="alert">
        <div class="ferox-page-brand">${ICONS.flame}<span>${esc(t("errBrandLabel"))}</span></div>
        <div class="blocked-icon" aria-hidden="true">${ICONS.alert}</div>
        <h1 class="blocked-title">${esc(t(titleKey))}</h1>
        <p class="blocked-desc">${esc(t(descKey))}</p>
        <div class="blocked-details">
          ${targetUrl ? `<div><span class="row-meta">${esc(t("blockedTargetLabel"))}</span><div class="perm-file-path">${esc(targetUrl)}</div></div>` : ""}
          ${reason ? `<div><span class="row-meta">${esc(t("blockedReasonLabel"))}</span><div>${esc(reason)}</div></div>` : ""}
          ${issuer ? `<div><span class="row-meta">${esc(t("blockedIssuerLabel"))}</span><div>${esc(issuer)}</div></div>` : ""}
        </div>
        <div class="blocked-actions">
          <button id="btnBlockedBack" type="button" class="btn btn-primary">${esc(t("blockedGoBack"))}</button>
          ${kind === "cert" && httpFallbackUrl ? `<button id="btnBlockedHttpWifi" type="button" class="btn">${esc(t("blockedOpenHttpWifi"))}</button>` : ""}
          ${targetUrl ? `<button id="btnBlockedProceed" type="button" class="btn btn-danger">${esc(t("blockedProceedRisk"))}</button>` : ""}
        </div>
      </section>
    </main>
  `;
  document.getElementById("btnBlockedBack")?.addEventListener("click", () => {
    if (window.history.length > 1) {
      window.history.back();
    } else {
      send("Navigate", { input: "ferox://newtab" });
    }
  });
  document.getElementById("btnBlockedHttpWifi")?.addEventListener("click", () => {
    send("BypassSecurityWarning", {
      kind: "https",
      url: httpFallbackUrl,
      host: extractHost(httpFallbackUrl),
    });
  });
  document.getElementById("btnBlockedProceed")?.addEventListener("click", () => {
    send("BypassSecurityWarning", {
      kind,
      url: targetUrl,
      host: extractHost(targetUrl),
    });
  });
}

function renderErrorPage() {
  const qs = new URLSearchParams(window.location.search);
  const kind = qs.get("kind") || "network";
  const code = qs.get("code") || "ERR_FAILED";
  const targetUrl = qs.get("url") || "";
  const detail = qs.get("detail") || "";

  let titleKey = "errGenericTitle";
  let descKey = "errGenericDesc";
  let tips = ["errOfflineTip1", "errDnsTip1"];
  let iconSvg = ICONS.wifiOff;
  let variantClass = "network";

  if (kind === "crash") {
    variantClass = "crash";
    iconSvg = ICONS.plugOff;
    tips = ["errCrashTip1", "errCrashTip2"];
    if (code === "TAB_OUT_OF_MEMORY") {
      titleKey = "errOomTitle";
      descKey = "errOomDesc";
    } else if (code === "TAB_UNRESPONSIVE") {
      titleKey = "errUnresponsiveTitle";
      descKey = "errUnresponsiveDesc";
    } else {
      titleKey = "errCrashTitle";
      descKey = "errCrashDesc";
    }
  } else if (kind === "internal") {
    variantClass = "internal";
    iconSvg = ICONS.bolt;
    tips = [];
    titleKey = "errUnsupportedTitle";
    descKey = "errUnsupportedDesc";
  } else {
    switch (code) {
      case "ERR_INTERNET_DISCONNECTED":
        titleKey = "errOfflineTitle";
        descKey = "errOfflineDesc";
        tips = ["errOfflineTip1", "errOfflineTip2"];
        break;
      case "ERR_NAME_NOT_RESOLVED":
        titleKey = "errDnsTitle";
        descKey = "errDnsDesc";
        tips = ["errDnsTip1", "errDnsTip2"];
        break;
      case "ERR_CONNECTION_REFUSED":
        titleKey = "errRefusedTitle";
        descKey = "errRefusedDesc";
        tips = ["errOfflineTip2"];
        break;
      case "ERR_CONNECTION_TIMED_OUT":
        titleKey = "errTimeoutTitle";
        descKey = "errTimeoutDesc";
        tips = ["errOfflineTip1", "errOfflineTip2"];
        break;
      case "ERR_ADDRESS_UNREACHABLE":
        titleKey = "errUnreachableTitle";
        descKey = "errUnreachableDesc";
        tips = ["errOfflineTip1", "errOfflineTip2"];
        break;
      case "ERR_CONNECTION_RESET":
      case "ERR_CONNECTION_ABORTED":
        titleKey = "errResetTitle";
        descKey = "errResetDesc";
        tips = ["errOfflineTip2"];
        break;
      case "ERR_TOO_MANY_REDIRECTS":
        titleKey = "errRedirectsTitle";
        descKey = "errRedirectsDesc";
        tips = [];
        break;
      default:
        break;
    }
  }

  root.innerHTML = `
    <main class="error-shell">
      <section class="error-card ${esc(variantClass)}" role="alert">
        <div class="error-top-row">
          <div class="ferox-page-brand">${ICONS.flame}<span>${esc(t("errBrandLabel"))}</span></div>
          <span class="error-code-pill">${esc(code)}</span>
        </div>
        <div class="error-icon ${esc(variantClass)}" aria-hidden="true">${iconSvg}</div>
        <h1 class="blocked-title">${esc(t(titleKey))}</h1>
        <p class="blocked-desc">${esc(t(descKey))}</p>
        ${tips.length > 0 ? `
          <ul class="error-tips">
            ${tips.map((k) => `<li>${esc(t(k))}</li>`).join("")}
          </ul>
        ` : ""}
        ${(targetUrl || detail) ? `
          <div class="error-details">
            ${targetUrl ? `<div><span class="row-meta">${esc(t("errUrlLabel"))}</span><div class="perm-file-path">${esc(targetUrl)}</div></div>` : ""}
            ${detail ? `<div><span class="row-meta">${esc(t("errCodeLabel"))}</span><div>${esc(detail)}</div></div>` : ""}
          </div>
        ` : ""}
        <div class="blocked-actions">
          ${kind === "internal"
            ? `<button id="btnErrSettings" type="button" class="btn btn-primary">${esc(t("errOpenSettings"))}</button>`
            : targetUrl
            ? `<button id="btnErrRetry" type="button" class="btn btn-primary">${ICONS.reload}<span>${esc(t("errTryAgain"))}</span></button>`
            : `<button id="btnErrHomePrimary" type="button" class="btn btn-primary">${esc(t("errGoHome"))}</button>`}
          <button id="btnErrBack" type="button" class="btn">${esc(t("errGoBack"))}</button>
          ${kind !== "internal" && targetUrl ? `<button id="btnErrHome" type="button" class="btn">${esc(t("errGoHome"))}</button>` : ""}
        </div>
      </section>
    </main>
  `;

  document.getElementById("btnErrRetry")?.addEventListener("click", () => {
    if (targetUrl) send("Navigate", { input: targetUrl });
  });
  document.getElementById("btnErrSettings")?.addEventListener("click", () => {
    send("Navigate", { input: "ferox://settings" });
  });
  document.getElementById("btnErrHome")?.addEventListener("click", () => {
    send("Navigate", { input: "ferox://newtab" });
  });
  document.getElementById("btnErrHomePrimary")?.addEventListener("click", () => {
    send("Navigate", { input: "ferox://newtab" });
  });
  document.getElementById("btnErrBack")?.addEventListener("click", () => {
    if (window.history.length > 2 && kind !== "internal") {
      window.history.go(-2);
    } else if (window.history.length > 1) {
      window.history.back();
    } else {
      send("Navigate", { input: "ferox://newtab" });
    }
  });
}

