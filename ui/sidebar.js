const send = (type, payload) => {
  window.chrome.webview.postMessage(
    payload === undefined ? { type } : { type, payload }
  );
};

const ICONS = window.FEROX_ICONS;
const t = (key, vars) => window.FEROX_T(state?.settings?.language || "vi", key, vars);

let state = null;
let lastSig = "";
let lastLang = null;
let dragTabId = null;
let knownTabIds = new Set();
let initializedTabs = false;
let selectedMediaTabId = null;
let zmScrubbing = false;
let zmSeekScrubbing = false;
let zmVolScrubbing = false;
let zmDom = null;
const essentialNodes = new Map();
const vtabNodes = new Map();

const el = (id) => document.getElementById(id);

const dom = {
  essentialsGrid: el("essentialsGrid"),
  btnWorkspace: el("btnWorkspace"),
  wsIcon: el("wsIcon"),
  wsName: el("wsName"),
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
};

function wsIconSvg(name) {
  return ICONS[name] || ICONS.compass;
}

function initFooterIcons() {
  dom.newTabIcon.innerHTML = ICONS.plus;
  dom.wsChevron.innerHTML = ICONS.chevronDown;
  dom.sbPrivate.innerHTML = ICONS.incognito;
  dom.sbHistory.innerHTML = ICONS.clock;
  dom.sbBookmarks.innerHTML = ICONS.star;
  dom.sbDownloads.innerHTML = ICONS.download;
  dom.sbAdblock.innerHTML = ICONS.shield;
  dom.sbSettings.innerHTML = ICONS.settings;
}

function applyLocalizedLabels(lang) {
  if (lang === lastLang) return;
  lastLang = lang;
  document.documentElement.lang = lang;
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
}

function updateFaviconNode(fav, tab) {
  let key;
  let imgSrc = "";
  if (tab.is_loading) {
    key = "loading";
  } else if (tab.is_sleeping) {
    key = "sleep";
  } else if (tab.is_private) {
    key = "private";
  } else {
    imgSrc = tab.favicon_url || window.FEROX_FAVICON(tab.url, 32) || "";
    if (imgSrc) {
      key = `img:${imgSrc}`;
    } else {
      key = tab.url.startsWith("ferox://") ? "bolt" : "globe";
    }
  }

  if (fav.dataset.favKey === key) return;
  fav.dataset.favKey = key;

  if (key === "loading") {
    fav.innerHTML = '<span class="spinner"></span>';
  } else if (key === "sleep") {
    fav.innerHTML = ICONS.sleep;
  } else if (key === "private") {
    fav.innerHTML = ICONS.incognito;
  } else if (imgSrc) {
    const img = document.createElement("img");
    img.src = imgSrc;
    img.alt = "";
    img.width = 16;
    img.height = 16;
    img.onerror = () => {
      fav.innerHTML = tab.url.startsWith("ferox://") ? ICONS.bolt : ICONS.globe;
    };
    fav.innerHTML = "";
    fav.appendChild(img);
  } else {
    fav.innerHTML = key === "bolt" ? ICONS.bolt : ICONS.globe;
  }
}

function createEssentialEntry(tab) {
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "essential-tile";
  const fav = document.createElement("span");
  fav.className = "tab-favicon";
  fav.setAttribute("aria-hidden", "true");
  btn.appendChild(fav);

  btn.addEventListener("click", () => send("SwitchTab", { tab_id: btn._tab.id }));
  btn.addEventListener("mousedown", (e) => {
    if (e.button === 1) {
      e.preventDefault();
      send("CloseTab", { tab_id: btn._tab.id });
    }
  });
  btn.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    const r = btn.getBoundingClientRect();
    send("OpenPopup", {
      kind: `tabctx:${btn._tab.id}`,
      anchor_x: Math.max(8, e.clientX),
      anchor_y: r.bottom + 2,
      width: 230,
      height: 236,
    });
  });
  return { btn, fav };
}

function createVtabEntry(tab) {
  const item = document.createElement("div");
  item.className = "vtab";
  item.draggable = true;

  item.addEventListener("dragstart", () => { dragTabId = item._tab.id; });
  item.addEventListener("dragover", (e) => e.preventDefault());
  item.addEventListener("drop", (e) => {
    e.preventDefault();
    if (dragTabId !== null && dragTabId !== item._tab.id) {
      send("ReorderTab", { tab_id: dragTabId, to_index: item._globalIdx });
    }
    dragTabId = null;
  });
  item.addEventListener("mousedown", (e) => {
    if (e.button === 1) {
      e.preventDefault();
      send("CloseTab", { tab_id: item._tab.id });
    }
  });
  item.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    const r = item.getBoundingClientRect();
    send("OpenPopup", {
      kind: `tabctx:${item._tab.id}`,
      anchor_x: Math.max(8, e.clientX),
      anchor_y: r.bottom + 2,
      width: 230,
      height: 236,
    });
  });

  const mainBtn = document.createElement("button");
  mainBtn.type = "button";
  mainBtn.className = "vtab-main";
  mainBtn.addEventListener("click", () => send("SwitchTab", { tab_id: item._tab.id }));
  mainBtn.addEventListener("keydown", (e) => {
    const btns = Array.from(dom.vtabsList.querySelectorAll(".vtab-main"));
    const curIdx = btns.indexOf(mainBtn);
    let nextBtn = null;
    if (e.key === "ArrowDown") nextBtn = btns[(curIdx + 1) % btns.length];
    else if (e.key === "ArrowUp") nextBtn = btns[(curIdx - 1 + btns.length) % btns.length];
    else if (e.key === "Home") nextBtn = btns[0];
    else if (e.key === "End") nextBtn = btns[btns.length - 1];
    if (nextBtn) {
      e.preventDefault();
      nextBtn.focus();
      nextBtn.click();
    }
  });

  const fav = document.createElement("span");
  fav.className = "tab-favicon";
  fav.setAttribute("aria-hidden", "true");
  mainBtn.appendChild(fav);

  const titleEl = document.createElement("span");
  titleEl.className = "tab-title";
  mainBtn.appendChild(titleEl);
  item.appendChild(mainBtn);

  const actions = document.createElement("div");
  actions.className = "tab-actions";

  const audioBtn = document.createElement("button");
  audioBtn.type = "button";
  audioBtn.className = "tab-badge-btn";
  audioBtn.addEventListener("click", () => send("ToggleMuteTab", { tab_id: item._tab.id }));

  const mpBtn = document.createElement("button");
  mpBtn.type = "button";
  mpBtn.className = "tab-badge-btn mp-badge";
  mpBtn.innerHTML = ICONS.pip;
  mpBtn.addEventListener("click", () => send("CloseMiniplayer", { pause: false, focus_tab: true }));

  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "tab-close";
  closeBtn.innerHTML = ICONS.close;
  closeBtn.addEventListener("click", () => send("CloseTab", { tab_id: item._tab.id }));
  actions.appendChild(closeBtn);

  item.appendChild(actions);
  return { item, mainBtn, fav, titleEl, actions, mpBtn, audioBtn, closeBtn, audioKey: "" };
}

function renderWorkspaceChrome(s) {
  const workspaces = s.workspaces || [];
  const activeWs = workspaces.find((w) => w.id === s.active_workspace_id) || workspaces[0];
  if (activeWs) {
    document.documentElement.style.setProperty("--ws-accent", activeWs.color || "#3b82f6");
    dom.wsIcon.style.color = activeWs.color || "#3b82f6";
    dom.wsIcon.innerHTML = wsIconSvg(activeWs.icon);
    dom.wsName.textContent = activeWs.name;
  }

  dom.wsStrip.innerHTML = "";
  const frag = document.createDocumentFragment();
  workspaces.forEach((ws) => {
    const btn = document.createElement("button");
    btn.type = "button";
    const wsLabel = ws.isolated ? `${ws.name} (Container)` : ws.name;
    btn.className = `ws-pill ${ws.id === s.active_workspace_id ? "active" : ""}`;
    btn.title = wsLabel;
    btn.setAttribute("aria-label", wsLabel);
    btn.dataset.isolated = ws.isolated ? "1" : "0";
    if (ws.id === s.active_workspace_id) {
      btn.setAttribute("aria-current", "true");
    }
    btn.style.setProperty("--pill-color", ws.color || "#3b82f6");
    btn.innerHTML = wsIconSvg(ws.icon);
    btn.addEventListener("click", () => send("SwitchWorkspace", { id: ws.id }));
    frag.appendChild(btn);
  });

  const addBtn = document.createElement("button");
  addBtn.type = "button";
  addBtn.className = "ws-pill ws-pill-add";
  addBtn.title = t("createWorkspace");
  addBtn.setAttribute("aria-label", t("createWorkspace"));
  addBtn.innerHTML = ICONS.plus;
  addBtn.addEventListener("click", () => {
    const r = dom.wsStrip.getBoundingClientRect();
    send("OpenPopup", { kind: "workspaces", anchor_x: 10, anchor_y: Math.max(40, r.top - 360), width: 300, height: 360 });
  });
  frag.appendChild(addBtn);
  dom.wsStrip.appendChild(frag);
}

function syncOrder(container, desiredNodes) {
  for (let i = 0; i < desiredNodes.length; i++) {
    const node = desiredNodes[i];
    if (container.children[i] !== node) {
      container.insertBefore(node, container.children[i] || null);
    }
  }
}

function fmtMediaTime(sec) {
  const s = Math.max(0, Math.floor(sec || 0));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const rem = s % 60;
  const pad = (v) => String(v).padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(rem)}` : `${m}:${pad(rem)}`;
}

function initZenMediaBar() {
  if (zmDom || !dom.zenMediaBar) return;
  const bar = dom.zenMediaBar;
  bar.innerHTML = `
    <div class="zm-head">
      <span id="zmArt" class="zm-art" aria-hidden="true"></span>
      <button id="zmInfoBtn" type="button" class="zm-info-btn">
        <span id="zmTitle" class="zm-title"></span>
        <span id="zmSub" class="zm-sub"></span>
      </button>
      <button id="zmSwitchBtn" type="button" class="zm-switch-btn" hidden></button>
      <button id="zmPipBtn" type="button" class="zm-btn zm-pip-btn"></button>
    </div>
    <div class="zm-controls">
      <button id="zmPrevBtn" type="button" class="zm-btn"></button>
      <button id="zmPlayBtn" type="button" class="zm-btn zm-play-btn"></button>
      <button id="zmNextBtn" type="button" class="zm-btn"></button>
      <div id="zmVolWrap" class="zm-vol-wrap">
        <button id="zmMuteBtn" type="button" class="zm-btn"></button>
        <input id="zmVolRange" class="zm-vol-range" type="range" min="0" max="100" step="1" value="100" />
      </div>
    </div>
    <div class="zm-seek-drawer">
      <div class="zm-seek-inner">
        <input id="zmSeekRange" class="zm-seek-range" type="range" min="0" max="100" step="1" value="0" />
        <div class="zm-seek-meta">
          <span id="zmCurTime" class="zm-time">0:00</span>
          <div class="zm-seek-btns">
            <button id="zmBack10Btn" type="button" class="zm-btn zm-btn-xs"></button>
            <button id="zmRateBtn" type="button" class="zm-rate-btn">1x</button>
            <button id="zmFwd10Btn" type="button" class="zm-btn zm-btn-xs"></button>
          </div>
          <span id="zmDurTime" class="zm-time">0:00</span>
        </div>
      </div>
    </div>
    <div class="zm-hairline" aria-hidden="true">
      <div id="zmHairlineFill" class="zm-hairline-fill"></div>
    </div>
  `;

  zmDom = {
    art: el("zmArt"),
    infoBtn: el("zmInfoBtn"),
    title: el("zmTitle"),
    sub: el("zmSub"),
    switchBtn: el("zmSwitchBtn"),
    pipBtn: el("zmPipBtn"),
    prevBtn: el("zmPrevBtn"),
    playBtn: el("zmPlayBtn"),
    nextBtn: el("zmNextBtn"),
    volWrap: el("zmVolWrap"),
    muteBtn: el("zmMuteBtn"),
    volRange: el("zmVolRange"),
    seekRange: el("zmSeekRange"),
    curTime: el("zmCurTime"),
    durTime: el("zmDurTime"),
    back10Btn: el("zmBack10Btn"),
    rateBtn: el("zmRateBtn"),
    fwd10Btn: el("zmFwd10Btn"),
    hairlineFill: el("zmHairlineFill"),
    artKey: "",
    playKey: "",
    muteKey: "",
  };

  zmDom.pipBtn.innerHTML = ICONS.pip;
  zmDom.prevBtn.innerHTML = ICONS.skipBack;
  zmDom.nextBtn.innerHTML = ICONS.skipForward;
  zmDom.back10Btn.innerHTML = ICONS.rewind10;
  zmDom.fwd10Btn.innerHTML = ICONS.forward10;

  zmDom.infoBtn.addEventListener("click", () => {
    if (selectedMediaTabId) send("SwitchTab", { tab_id: selectedMediaTabId });
  });
  zmDom.switchBtn.addEventListener("click", () => {
    const sessions = state?.media_sessions || [];
    if (sessions.length <= 1) return;
    const idx = sessions.findIndex((m) => m.tab_id === selectedMediaTabId);
    const next = sessions[(idx + 1) % sessions.length];
    selectedMediaTabId = next.tab_id;
    renderZenMediaBar(state);
  });
  zmDom.pipBtn.addEventListener("click", () => {
    if (selectedMediaTabId) send("ToggleMiniplayer", { tab_id: selectedMediaTabId });
  });
  zmDom.prevBtn.addEventListener("click", () => {
    if (selectedMediaTabId) send("MediaControl", { tab_id: selectedMediaTabId, action: "prev", value: 0 });
  });
  zmDom.playBtn.addEventListener("click", () => {
    if (selectedMediaTabId) send("MediaControl", { tab_id: selectedMediaTabId, action: "toggle_play", value: 0 });
  });
  zmDom.nextBtn.addEventListener("click", () => {
    if (selectedMediaTabId) send("MediaControl", { tab_id: selectedMediaTabId, action: "next", value: 0 });
  });
  zmDom.muteBtn.addEventListener("click", () => {
    if (selectedMediaTabId) send("MediaControl", { tab_id: selectedMediaTabId, action: "toggle_mute", value: 0 });
  });
  zmDom.back10Btn.addEventListener("click", () => {
    if (selectedMediaTabId) send("MediaControl", { tab_id: selectedMediaTabId, action: "seek_rel", value: -10 });
  });
  zmDom.fwd10Btn.addEventListener("click", () => {
    if (selectedMediaTabId) send("MediaControl", { tab_id: selectedMediaTabId, action: "seek_rel", value: 10 });
  });

  const rates = [1, 1.25, 1.5, 2, 0.75];
  zmDom.rateBtn.addEventListener("click", () => {
    if (!selectedMediaTabId) return;
    const sessions = state?.media_sessions || [];
    const cur = sessions.find((m) => m.tab_id === selectedMediaTabId)?.playback_rate || 1;
    const idx = rates.findIndex((r) => Math.abs(r - cur) < 0.05);
    const next = rates[(idx + 1) % rates.length];
    send("MediaControl", { tab_id: selectedMediaTabId, action: "set_rate", value: next });
  });

  const beginScrub = (isSeek) => {
    zmScrubbing = true;
    if (isSeek) zmSeekScrubbing = true;
    else zmVolScrubbing = true;
    dom.zenMediaBar.classList.add("scrubbing");
  };
  const endScrub = () => {
    zmScrubbing = false;
    zmSeekScrubbing = false;
    zmVolScrubbing = false;
    dom.zenMediaBar.classList.remove("scrubbing");
  };

  zmDom.seekRange.addEventListener("pointerdown", () => beginScrub(true));
  zmDom.seekRange.addEventListener("pointerup", endScrub);
  zmDom.seekRange.addEventListener("blur", endScrub);
  zmDom.seekRange.addEventListener("input", () => {
    zmDom.curTime.textContent = fmtMediaTime(Number(zmDom.seekRange.value || 0));
  });
  zmDom.seekRange.addEventListener("change", () => {
    endScrub();
    if (selectedMediaTabId) {
      send("MediaControl", {
        tab_id: selectedMediaTabId,
        action: "seek_abs",
        value: Number(zmDom.seekRange.value || 0),
      });
    }
  });

  zmDom.volRange.addEventListener("pointerdown", () => beginScrub(false));
  zmDom.volRange.addEventListener("pointerup", endScrub);
  zmDom.volRange.addEventListener("blur", endScrub);
  zmDom.volRange.addEventListener("input", () => {
    if (selectedMediaTabId) {
      send("MediaControl", {
        tab_id: selectedMediaTabId,
        action: "set_volume",
        value: Number(zmDom.volRange.value || 0) / 100,
      });
    }
  });
  zmDom.volRange.addEventListener("change", endScrub);

  zmDom.volWrap.addEventListener("wheel", (e) => {
    if (!selectedMediaTabId) return;
    e.preventDefault();
    const cur = Number(zmDom.volRange.value || 0);
    const next = Math.max(0, Math.min(100, cur + (e.deltaY < 0 ? 5 : -5)));
    zmDom.volRange.value = String(next);
    send("MediaControl", {
      tab_id: selectedMediaTabId,
      action: "set_volume",
      value: next / 100,
    });
  }, { passive: false });
}

function renderZenMediaBar(s) {
  initZenMediaBar();
  const bar = dom.zenMediaBar;
  if (!bar || !zmDom) return;
  const sessions = s.media_sessions || [];
  if (sessions.length === 0) {
    bar.hidden = true;
    selectedMediaTabId = null;
    return;
  }
  bar.hidden = false;
  bar.setAttribute("aria-label", t("mediaTitle"));

  let chosen = sessions.find((m) => m.tab_id === selectedMediaTabId);
  if (!chosen) {
    chosen = sessions[0];
    selectedMediaTabId = chosen.tab_id;
  }
  const chosenIdx = Math.max(0, sessions.indexOf(chosen));

  const titleText = chosen.title || chosen.tab_title || "";
  if (zmDom.title.textContent !== titleText) zmDom.title.textContent = titleText;
  const subText = chosen.artist ? `${chosen.artist} • ${chosen.host}` : (chosen.host || chosen.tab_title || "");
  if (zmDom.sub.textContent !== subText) zmDom.sub.textContent = subText;
  const jumpTip = `${t("mediaJumpTab")}: ${titleText}`;
  if (zmDom.infoBtn.title !== jumpTip) {
    zmDom.infoBtn.title = jumpTip;
    zmDom.infoBtn.setAttribute("aria-label", jumpTip);
  }

  const artKey = chosen.favicon_url || "icon";
  if (zmDom.artKey !== artKey) {
    zmDom.artKey = artKey;
    if (chosen.favicon_url) {
      zmDom.art.innerHTML = `<img src="${esc(chosen.favicon_url)}" alt="" width="16" height="16" />`;
      const img = zmDom.art.querySelector("img");
      if (img) img.onerror = () => { zmDom.art.innerHTML = ICONS.media; };
    } else {
      zmDom.art.innerHTML = ICONS.media;
    }
  }

  if (sessions.length > 1) {
    zmDom.switchBtn.hidden = false;
    zmDom.switchBtn.textContent = `${chosenIdx + 1}/${sessions.length}`;
    zmDom.switchBtn.title = t("mediaCycleTab");
    zmDom.switchBtn.setAttribute("aria-label", t("mediaCycleTab"));
  } else {
    zmDom.switchBtn.hidden = true;
  }

  const pipLabel = chosen.in_miniplayer ? t("mediaReturnTab") : t("mediaOpenMiniplayer");
  zmDom.pipBtn.classList.toggle("active", Boolean(chosen.in_miniplayer));
  if (zmDom.pipBtn.title !== pipLabel) {
    zmDom.pipBtn.title = pipLabel;
    zmDom.pipBtn.setAttribute("aria-label", pipLabel);
  }

  const playKey = chosen.is_playing ? "pause" : "play";
  if (zmDom.playKey !== playKey) {
    zmDom.playKey = playKey;
    zmDom.playBtn.innerHTML = chosen.is_playing ? ICONS.pause : ICONS.play;
  }
  const playTip = chosen.is_playing ? t("mediaPausedBadge") : t("mediaPlayingBadge");
  if (zmDom.playBtn.title !== playTip) {
    zmDom.playBtn.title = playTip;
    zmDom.playBtn.setAttribute("aria-label", playTip);
  }

  const muteKey = chosen.is_muted ? "muted" : "vol";
  if (zmDom.muteKey !== muteKey) {
    zmDom.muteKey = muteKey;
    zmDom.muteBtn.innerHTML = chosen.is_muted ? ICONS.mute : ICONS.volume;
  }
  const muteTip = chosen.is_muted ? t("unmuteTab") : t("muteTab");
  if (zmDom.muteBtn.title !== muteTip) {
    zmDom.muteBtn.title = muteTip;
    zmDom.muteBtn.setAttribute("aria-label", muteTip);
  }

  if (zmDom.prevBtn.title !== t("mediaPrev")) {
    zmDom.prevBtn.title = t("mediaPrev");
    zmDom.prevBtn.setAttribute("aria-label", t("mediaPrev"));
    zmDom.nextBtn.title = t("mediaNext");
    zmDom.nextBtn.setAttribute("aria-label", t("mediaNext"));
    zmDom.back10Btn.title = t("mediaBack10");
    zmDom.back10Btn.setAttribute("aria-label", t("mediaBack10"));
    zmDom.fwd10Btn.title = t("mediaFwd10");
    zmDom.fwd10Btn.setAttribute("aria-label", t("mediaFwd10"));
    zmDom.volRange.setAttribute("aria-label", t("mediaVolume"));
    zmDom.rateBtn.title = t("mediaSpeed");
    zmDom.rateBtn.setAttribute("aria-label", t("mediaSpeed"));
    zmDom.seekRange.setAttribute("aria-label", `${t("mediaTitle")} timeline`);
  }

  if (!zmVolScrubbing) {
    const vol = chosen.is_muted ? 0 : Math.round((chosen.volume ?? 1) * 100);
    zmDom.volRange.value = String(vol);
  }

  const rate = chosen.playback_rate || 1;
  const rateStr = `${Number(rate.toFixed(2))}x`;
  if (zmDom.rateBtn.textContent !== rateStr) zmDom.rateBtn.textContent = rateStr;

  const dur = chosen.duration > 0 ? Math.ceil(chosen.duration) : 0;
  const cur = dur > 0 ? Math.min(dur, Math.floor(chosen.current_time || 0)) : Math.floor(chosen.current_time || 0);
  if (!zmSeekScrubbing) {
    zmDom.seekRange.disabled = Boolean(chosen.is_live || dur <= 0);
    zmDom.seekRange.max = String(dur > 0 ? dur : 100);
    zmDom.seekRange.value = String(dur > 0 ? cur : 0);
    zmDom.curTime.textContent = chosen.is_live ? t("mediaLiveBadge") : fmtMediaTime(cur);
    zmDom.durTime.textContent = chosen.is_live || dur <= 0 ? "--:--" : fmtMediaTime(dur);
  }
  const pct = dur > 0 ? Math.min(100, Math.max(0, (cur / dur) * 100)) : (chosen.is_live ? 100 : 0);
  zmDom.hairlineFill.style.width = `${pct.toFixed(1)}%`;
}

function render(s) {
  state = s;
  const lang = s.settings.language === "en" ? "en" : "vi";
  document.body.classList.toggle("theme-light", s.settings.theme === "light");
  document.body.classList.toggle("floating", Boolean(s.sidebar_floating));
  applyLocalizedLabels(lang);
  renderZenMediaBar(s);

  const sig =
    (s.active_workspace_id || "default") + "::" +
    (s.split_left_id || 0) + ":" + (s.split_right_id || 0) + "::" +
    (s.workspaces || []).map((w) => `${w.id}|${w.name}|${w.icon}|${w.color}|${w.isolated ? 1 : 0}`).join(",") + "::" +
    s.tabs.map((tab) => [
      tab.id,
      tab.id === s.active_tab_id ? 1 : 0,
      tab.is_pinned ? 1 : 0,
      tab.is_sleeping ? 1 : 0,
      tab.is_private ? 1 : 0,
      tab.is_loading ? 1 : 0,
      tab.is_muted ? 1 : 0,
      tab.is_playing_audio ? 1 : 0,
      tab.workspace_id || "default",
      tab.favicon_url,
      tab.title || tab.url,
    ].join("|")).join(";;") + "::" + lang;

  if (sig === lastSig) return;
  lastSig = sig;

  renderWorkspaceChrome(s);

  const essentials = dom.essentialsGrid;
  const list = dom.vtabsList;
  const hadFocusInList = list.contains(document.activeElement);
  const hadFocusInEss = essentials.contains(document.activeElement);

  const activeWsId = s.active_workspace_id || "default";
  const pinned = s.tabs.filter((x) => x.is_pinned);
  const regular = s.tabs.filter((x) => !x.is_pinned && (x.workspace_id || "default") === activeWsId);
  const pinnedIds = new Set(pinned.map((x) => x.id));
  const regularIds = new Set(regular.map((x) => x.id));

  for (const [id, entry] of essentialNodes.entries()) {
    if (!pinnedIds.has(id)) {
      entry.btn.remove();
      essentialNodes.delete(id);
    }
  }
  for (const [id, entry] of vtabNodes.entries()) {
    if (!regularIds.has(id)) {
      entry.item.remove();
      vtabNodes.delete(id);
    }
  }

  const desiredEss = [];
  pinned.forEach((tab) => {
    let entry = essentialNodes.get(tab.id);
    if (!entry) {
      entry = createEssentialEntry(tab);
      essentialNodes.set(tab.id, entry);
    }
    const { btn, fav } = entry;
    btn._tab = tab;
    const isActive = tab.id === s.active_tab_id;
    btn.classList.toggle("active", isActive);
    if (isActive) {
      btn.setAttribute("aria-current", "page");
    } else {
      btn.removeAttribute("aria-current");
    }
    const label = tab.title || tab.url;
    if (btn.title !== label) {
      btn.title = label;
      btn.setAttribute("aria-label", label);
    }
    updateFaviconNode(fav, tab);
    desiredEss.push(btn);
  });
  syncOrder(essentials, desiredEss);

  const desiredList = [];
  const globalIndexById = new Map();
  s.tabs.forEach((x, idx) => globalIndexById.set(x.id, idx));

  regular.forEach((tab) => {
    const globalIdx = globalIndexById.get(tab.id);
    const isActive = tab.id === s.active_tab_id;
    let entry = vtabNodes.get(tab.id);
    if (!entry) {
      entry = createVtabEntry(tab);
      vtabNodes.set(tab.id, entry);
      if (initializedTabs && !knownTabIds.has(tab.id)) {
        entry.item.classList.add("vtab-enter");
        entry.item.addEventListener("animationend", () => entry.item.classList.remove("vtab-enter"), { once: true });
      }
    }
    const { item, mainBtn, fav, titleEl, actions, mpBtn, audioBtn, closeBtn } = entry;
    item._tab = tab;
    item._globalIdx = globalIdx;

    item.classList.toggle("active", isActive);
    item.classList.toggle("sleeping", Boolean(tab.is_sleeping));
    item.classList.toggle("private", Boolean(tab.is_private));
    item.classList.toggle("in-miniplayer", Boolean(tab.in_miniplayer));
    const inSplit = Boolean(s.is_split_active && (tab.id === s.split_left_id || tab.id === s.split_right_id));
    item.classList.toggle("in-split", inSplit);

    if (isActive) {
      mainBtn.setAttribute("aria-current", "page");
    } else {
      mainBtn.removeAttribute("aria-current");
    }
    mainBtn.tabIndex = isActive ? 0 : -1;
    const tip = tab.title || tab.url;
    if (mainBtn.title !== tip) mainBtn.title = tip;
    updateFaviconNode(fav, tab);

    const titleText = tab.title || tab.url || t("newTab");
    if (titleEl.textContent !== titleText) titleEl.textContent = titleText;

    if (tab.in_miniplayer) {
      if (mpBtn.parentNode !== actions) {
        actions.insertBefore(mpBtn, closeBtn);
      }
      mpBtn.tabIndex = isActive ? 0 : -1;
      const mpLabel = t("mediaReturnTab");
      if (mpBtn.title !== mpLabel) {
        mpBtn.title = mpLabel;
        mpBtn.setAttribute("aria-label", mpLabel);
      }
    } else if (mpBtn.parentNode === actions) {
      mpBtn.remove();
    }

    const showAudio = Boolean(tab.is_playing_audio || tab.is_muted);
    if (showAudio) {
      if (audioBtn.parentNode !== actions) {
        actions.insertBefore(audioBtn, closeBtn);
      }
      audioBtn.tabIndex = isActive ? 0 : -1;
      const audioKey = tab.is_muted ? "muted" : "playing";
      if (entry.audioKey !== audioKey) {
        audioBtn.innerHTML = tab.is_muted ? ICONS.mute : ICONS.volume;
        entry.audioKey = audioKey;
      }
      const muteLabel = tab.is_muted ? t("unmuteTab") : t("muteTab");
      if (audioBtn.title !== muteLabel) {
        audioBtn.title = muteLabel;
        audioBtn.setAttribute("aria-label", muteLabel);
      }
    } else if (audioBtn.parentNode === actions) {
      audioBtn.remove();
    }

    closeBtn.tabIndex = isActive ? 0 : -1;
    const closeTip = t("closeTab");
    const closeAria = `${closeTip}: ${tip}`;
    if (closeBtn.title !== closeTip) closeBtn.title = closeTip;
    if (closeBtn.getAttribute("aria-label") !== closeAria) {
      closeBtn.setAttribute("aria-label", closeAria);
    }

    desiredList.push(item);
  });
  syncOrder(list, desiredList);

  if (hadFocusInList) {
    list.querySelector('.vtab-main[aria-current="page"]')?.focus();
  } else if (hadFocusInEss) {
    essentials.querySelector('.essential-tile[aria-current="page"]')?.focus();
  }
  knownTabIds = new Set(s.tabs.map((x) => x.id));
  initializedTabs = true;
}

initFooterIcons();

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
  if (msg && msg.type === "StateUpdate") {
    render(msg.payload);
  }
});

send("SidebarReady");
