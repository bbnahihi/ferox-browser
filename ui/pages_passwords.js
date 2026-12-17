function generateStrongPassword(length = 16) {
  const charset = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%^&*-_";
  const buf = new Uint32Array(length);
  window.crypto.getRandomValues(buf);
  let out = "";
  for (let i = 0; i < length; i++) {
    out += charset[buf[i] % charset.length];
  }
  return out;
}

function renderPasswordsPage(data) {
  const list = data.passwords || [];
  const queryEl = document.getElementById("pwSearchInput");
  const prevQuery = queryEl ? queryEl.value : "";

  const enterClass = didInitialAnimate ? "" : " page-enter";
  didInitialAnimate = true;

  root.innerHTML = `
    <main class="page-shell${enterClass}">
      <div class="page-header">
        <div>
          <h1 class="page-title">${ICONS.key}<span>${esc(t("pwTitle"))}</span></h1>
          <div class="page-subtitle">${esc(t("pwSub"))}</div>
        </div>
        <button id="btnAddPwOpen" type="button" class="btn btn-primary">${ICONS.plus}<span>${esc(t("pwAddBtn"))}</span></button>
      </div>

      <section id="pwEditorCard" class="card" hidden style="margin-bottom:14px;">
        <form id="pwEditorForm" style="display:flex;flex-direction:column;gap:10px;">
          <input type="hidden" id="pwEditId" value="" />
          <div style="display:grid;grid-template-columns:repeat(auto-fit, minmax(210px, 1fr));gap:10px;">
            <div>
              <label for="pwEditSite" class="row-meta" style="display:block;margin-bottom:4px;">${esc(t("pwSiteLabel"))}</label>
              <input id="pwEditSite" type="text" class="text-input" placeholder="https://example.com" required style="width:100%;" />
            </div>
            <div>
              <label for="pwEditUser" class="row-meta" style="display:block;margin-bottom:4px;">${esc(t("pwUserLabel"))}</label>
              <input id="pwEditUser" type="text" class="text-input" placeholder="name@example.com" style="width:100%;" />
            </div>
            <div>
              <label for="pwEditPass" class="row-meta" style="display:block;margin-bottom:4px;">${esc(t("pwPassLabel"))}</label>
              <div style="display:flex;gap:6px;">
                <input id="pwEditPass" type="password" class="text-input" required style="flex:1;min-width:0;" />
                <button id="btnPwGen" type="button" class="btn-sm" title="${esc(t("pwGenerateBtn"))}">${esc(t("pwGenerateBtn"))}</button>
              </div>
            </div>
          </div>
          <div style="display:flex;gap:8px;justify-content:flex-end;">
            <button id="btnPwCancel" type="button" class="btn">${esc(t("pwCancelBtn"))}</button>
            <button type="submit" class="btn btn-primary">${esc(t("pwSaveBtn"))}</button>
          </div>
        </form>
      </section>

      <div style="margin-bottom:12px;">
        <input id="pwSearchInput" type="search" class="text-input" value="${esc(prevQuery)}" placeholder="${esc(t("pwSearchPlaceholder"))}" style="width:100%;max-width:420px;" />
      </div>

      <section id="pwListWrap" class="list-stack"></section>
    </main>
  `;

  const editorCard = document.getElementById("pwEditorCard");
  const editIdEl = document.getElementById("pwEditId");
  const editSiteEl = document.getElementById("pwEditSite");
  const editUserEl = document.getElementById("pwEditUser");
  const editPassEl = document.getElementById("pwEditPass");
  const searchInput = document.getElementById("pwSearchInput");
  const listWrap = document.getElementById("pwListWrap");

  const openEditor = (item = null) => {
    editorCard.hidden = false;
    editIdEl.value = item ? String(item.id) : "";
    editSiteEl.value = item ? item.origin : "";
    editUserEl.value = item ? item.username : "";
    editPassEl.value = item ? item.password : "";
    editPassEl.type = item ? "password" : "text";
    editSiteEl.focus();
  };

  document.getElementById("btnAddPwOpen")?.addEventListener("click", () => openEditor(null));
  document.getElementById("btnPwCancel")?.addEventListener("click", () => {
    editorCard.hidden = true;
  });
  document.getElementById("btnPwGen")?.addEventListener("click", () => {
    editPassEl.value = generateStrongPassword(16);
    editPassEl.type = "text";
  });
  document.getElementById("pwEditorForm")?.addEventListener("submit", (e) => {
    e.preventDefault();
    const idStr = editIdEl.value.trim();
    const origin = editSiteEl.value.trim();
    const username = editUserEl.value.trim();
    const password = editPassEl.value;
    if (!origin || !password) return;
    if (idStr) {
      send("UpdatePassword", { id: Number(idStr), origin, username, password });
    } else {
      send("SavePassword", { origin, username, password });
    }
    editorCard.hidden = true;
  });

  const renderRows = () => {
    const q = (searchInput.value || "").trim().toLowerCase();
    const filtered = q
      ? list.filter((p) =>
          `${p.host} ${p.origin} ${p.username}`.toLowerCase().includes(q)
        )
      : list;

    if (filtered.length === 0) {
      listWrap.innerHTML = `<div class="card row-meta">${esc(t("pwEmpty"))}</div>`;
      return;
    }

    listWrap.innerHTML = filtered.map((item) => {
      const logo = window.FEROX_FAVICON(item.origin);
      return `
        <div class="row-item" style="margin-bottom:8px;">
          <div style="display:flex;align-items:center;gap:12px;min-width:0;flex:1;">
            <span class="bm-favicon">${logo ? `<img src="${esc(logo)}" alt="" width="16" height="16" />` : ICONS.key}</span>
            <div style="min-width:0;flex:1;">
              <div class="row-title">${esc(item.host || item.origin)}</div>
              <div class="row-meta">${esc(item.username || "—")} • <code data-pw-mask="${item.id}">••••••••••••</code> • ${esc(fmtDate(item.updated_at))}</div>
            </div>
          </div>
          <div style="display:flex;gap:6px;flex-wrap:wrap;align-items:center;">
            <button type="button" class="btn-sm" data-pw-rev="${item.id}">${esc(t("pwShowPass"))}</button>
            <button type="button" class="btn-sm" data-pw-cpy-u="${item.id}">${esc(t("pwCopyUser"))}</button>
            <button type="button" class="btn-sm" data-pw-cpy-p="${item.id}">${esc(t("pwCopyPass"))}</button>
            <button type="button" class="btn-sm" data-pw-edit="${item.id}">${esc(t("pwEditBtn"))}</button>
            <button type="button" class="btn-sm btn-danger" data-pw-del="${item.id}">${esc(t("remove"))}</button>
          </div>
        </div>
      `;
    }).join("");

    listWrap.querySelectorAll("[data-pw-rev]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = Number(btn.dataset.pwRev);
        const item = list.find((p) => p.id === id);
        const maskEl = listWrap.querySelector(`[data-pw-mask="${id}"]`);
        if (!item || !maskEl) return;
        const revealed = btn.dataset.revealed === "1";
        btn.dataset.revealed = revealed ? "0" : "1";
        maskEl.textContent = revealed ? "••••••••••••" : item.password;
        btn.textContent = revealed ? t("pwShowPass") : t("pwHidePass");
      });
    });
    listWrap.querySelectorAll("[data-pw-cpy-u]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = Number(btn.dataset.pwCpyU);
        const item = list.find((p) => p.id === id);
        if (item?.username) {
          navigator.clipboard?.writeText?.(item.username).catch(() => {});
        }
      });
    });
    listWrap.querySelectorAll("[data-pw-cpy-p]").forEach((btn) => {
      btn.addEventListener("click", () => send("CopySavedPassword", { id: Number(btn.dataset.pwCpyP) }));
    });
    listWrap.querySelectorAll("[data-pw-edit]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const item = list.find((p) => p.id === Number(btn.dataset.pwEdit));
        if (item) openEditor(item);
      });
    });
    listWrap.querySelectorAll("[data-pw-del]").forEach((btn) => {
      armConfirm(btn, t("pwDeleteConfirm"), () => send("DeletePassword", { id: Number(btn.dataset.pwDel) }));
    });
  };

  renderRows();
  searchInput?.addEventListener("input", renderRows);
}
