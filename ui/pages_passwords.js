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
  const vs = data.vault_status || { protection: "dpapi", tpm_backed: false, pin_protected: false, unlocked: true };
  const protKeyMap = {
    pin_tpm_dpapi: "pwProtPinTpm",
    pin_dpapi: "pwProtPinDpapi",
    tpm_dpapi: "pwProtTpmDpapi",
    dpapi: "pwProtDpapi",
  };
  const protLabel = t(protKeyMap[vs.protection] || "pwProtDpapi");
  const protBadgeCls = vs.tpm_backed || vs.pin_protected ? "badge-ok" : "badge-info";
  const isVaultLocked = Boolean(vs.pin_protected && !vs.unlocked);
  const isVaultUnavailable = Boolean(!vs.pin_protected && !vs.unlocked);
  const queryEl = document.getElementById("pwSearchInput");
  const prevQuery = queryEl ? queryEl.value : "";

  const enterClass = didInitialAnimate ? "" : " page-enter";
  didInitialAnimate = true;

  if (isVaultUnavailable) {
    if (window.__feroxPwRevealTimers) {
      window.__feroxPwRevealTimers.forEach((tm) => clearTimeout(tm));
      window.__feroxPwRevealTimers.clear();
    }
    window.__feroxOnPasswordRevealed = null;
    window.__feroxOnVaultUnlockResult = null;
    root.innerHTML = `
      <main class="page-shell${enterClass}">
        <div class="page-header">
          <div>
            <h1 class="page-title">${ICONS.key}<span>${esc(t("pwTitle"))}</span></h1>
            <div class="page-subtitle" style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
              <span>${esc(t("pwSub"))}</span>
              <span class="badge badge-err">${ICONS.shield}<span>${esc(protLabel)}</span></span>
            </div>
          </div>
        </div>
        <section class="card" style="max-width:460px;margin:32px auto;padding:22px;display:flex;flex-direction:column;gap:10px;">
          <div style="display:flex;align-items:center;gap:10px;">
            <span style="color:var(--danger);display:inline-flex;">${ICONS.lock}</span>
            <div class="row-title" style="font-size:15px;">${esc(t("pwUnavailableTitle"))}</div>
          </div>
          <div class="row-meta" style="white-space:normal;">${esc(t("pwUnavailableSub"))}</div>
        </section>
      </main>
    `;
    return;
  }

  if (isVaultLocked) {
    if (window.__feroxPwRevealTimers) {
      window.__feroxPwRevealTimers.forEach((tm) => clearTimeout(tm));
      window.__feroxPwRevealTimers.clear();
    }
    window.__feroxOnPasswordRevealed = null;
    root.innerHTML = `
      <main class="page-shell${enterClass}">
        <div class="page-header">
          <div>
            <h1 class="page-title">${ICONS.key}<span>${esc(t("pwTitle"))}</span></h1>
            <div class="page-subtitle" style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
              <span>${esc(t("pwSub"))}</span>
              <span class="badge ${protBadgeCls}">${ICONS.shield}<span>${esc(protLabel)}</span></span>
            </div>
          </div>
        </div>
        <section class="card" style="max-width:440px;margin:32px auto;padding:22px;display:flex;flex-direction:column;gap:12px;">
          <div style="display:flex;align-items:center;gap:10px;">
            <span style="color:var(--accent);display:inline-flex;">${ICONS.lock}</span>
            <div class="row-title" style="font-size:15px;">${esc(t("pwLockedTitle"))}</div>
          </div>
          <div class="row-meta" style="white-space:normal;">${esc(t("pwLockedSub"))}</div>
          <form id="pwUnlockForm" style="display:flex;flex-direction:column;gap:10px;">
            <input id="pwUnlockPin" type="password" maxlength="64" autocomplete="off" class="text-input" placeholder="${esc(t("pwUnlockPinPlaceholder"))}" required style="width:100%;" />
            <div id="pwUnlockError" class="row-meta" style="color:var(--danger);min-height:16px;white-space:normal;"></div>
            <button type="submit" class="btn btn-primary" style="justify-content:center;">${ICONS.key}<span>${esc(t("pwUnlockBtn"))}</span></button>
          </form>
        </section>
      </main>
    `;
    const unlockInput = document.getElementById("pwUnlockPin");
    const unlockErr = document.getElementById("pwUnlockError");
    document.getElementById("pwUnlockForm")?.addEventListener("submit", (e) => {
      e.preventDefault();
      const pin = unlockInput?.value || "";
      if (!pin) return;
      if (unlockErr) unlockErr.textContent = "";
      send("UnlockVault", { pin });
    });
    window.__feroxOnVaultUnlockResult = ({ ok, message }) => {
      if (ok) {
        if (unlockErr) unlockErr.textContent = "";
        if (unlockInput) unlockInput.value = "";
      } else {
        if (unlockErr) unlockErr.textContent = message || "Incorrect PIN";
        if (unlockInput) {
          unlockInput.value = "";
          unlockInput.focus();
        }
      }
    };
    unlockInput?.focus();
    return;
  }

  window.__feroxOnVaultUnlockResult = null;
  root.innerHTML = `
    <main class="page-shell${enterClass}">
      <div class="page-header">
        <div>
          <h1 class="page-title">${ICONS.key}<span>${esc(t("pwTitle"))}</span></h1>
          <div class="page-subtitle" style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
            <span>${esc(t("pwSub"))}</span>
            <span class="badge ${protBadgeCls}">${ICONS.shield}<span>${esc(protLabel)}</span></span>
          </div>
        </div>
        <div class="pw-action-bar">
          ${vs.pin_protected && vs.unlocked ? `<button id="btnPwLockVault" type="button" class="btn">${ICONS.lock}<span>${esc(t("pwLockVaultBtn"))}</span></button>` : ""}
          <button id="btnAddPwOpen" type="button" class="btn btn-primary">${ICONS.plus}<span>${esc(t("pwAddBtn"))}</span></button>
          <button id="btnPwImportGuide" type="button" class="btn">${ICONS.importIcon}<span>${esc(t("pwImportBrowserBtn"))}</span></button>
          <button id="btnPwExportVault" type="button" class="btn">${ICONS.lock}<span>${esc(t("pwExportVaultBtn"))}</span></button>
          <button id="btnPwImportVault" type="button" class="btn">${ICONS.download}<span>${esc(t("pwImportVaultBtn"))}</span></button>
          <button id="btnPwExportCsv" type="button" class="btn">${esc(t("pwExportCsvBtn"))}</button>
        </div>
      </div>

      <section id="pwImportCard" class="card" hidden style="margin-bottom:14px;">
        <div class="row-title" style="margin-bottom:6px;">${esc(t("pwImportGuideTitle"))}</div>
        <ul style="margin:0 0 10px 18px;padding:0;display:flex;flex-direction:column;gap:4px;font-size:12.5px;color:var(--text-secondary);">
          <li>${esc(t("pwImportGuideZen"))}</li>
          <li>${esc(t("pwImportGuideChromium"))}</li>
          <li>${esc(t("pwImportGuideManagers"))}</li>
        </ul>
        <div class="row-meta" style="white-space:normal;margin-bottom:10px;">${esc(t("pwImportSecurityNote"))}</div>
        <div style="display:flex;gap:8px;justify-content:flex-end;">
          <button id="btnPwImportClose" type="button" class="btn">${esc(t("pwCancelBtn"))}</button>
          <button id="btnPwChooseImportFile" type="button" class="btn btn-primary">${ICONS.importIcon}<span>${esc(t("pwChooseImportFileBtn"))}</span></button>
        </div>
      </section>

      <section id="pwVaultCard" class="card" hidden style="margin-bottom:14px;">
        <form id="pwVaultForm" style="display:flex;flex-direction:column;gap:10px;">
          <div id="pwVaultTitle" class="row-title"></div>
          <div>
            <label for="pwVaultPass" class="row-meta" style="display:block;margin-bottom:4px;">${esc(t("pwPassphraseLabel"))}</label>
            <input id="pwVaultPass" type="password" autocomplete="off" minlength="6" class="text-input" placeholder="${esc(t("pwPassphrasePlaceholder"))}" required style="width:100%;max-width:380px;" />
          </div>
          <div style="display:flex;gap:8px;justify-content:flex-end;">
            <button id="btnPwVaultCancel" type="button" class="btn">${esc(t("pwCancelBtn"))}</button>
            <button type="submit" class="btn btn-primary">${esc(t("pwVaultActionGo"))}</button>
          </div>
        </form>
      </section>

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
                <button id="btnPwTogglePass" type="button" class="btn-sm" title="${esc(t("pwShowPass"))}" aria-label="${esc(t("pwShowPass"))}">${ICONS.eye}</button>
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
  const importCard = document.getElementById("pwImportCard");
  const vaultCard = document.getElementById("pwVaultCard");
  const vaultTitleEl = document.getElementById("pwVaultTitle");
  const vaultPassEl = document.getElementById("pwVaultPass");
  const editIdEl = document.getElementById("pwEditId");
  const editSiteEl = document.getElementById("pwEditSite");
  const editUserEl = document.getElementById("pwEditUser");
  const editPassEl = document.getElementById("pwEditPass");
  const searchInput = document.getElementById("pwSearchInput");
  const listWrap = document.getElementById("pwListWrap");
  let vaultMode = "export";
  if (window.__feroxPwRevealTimers) {
    window.__feroxPwRevealTimers.forEach((tm) => clearTimeout(tm));
  }
  const revealTimers = new Map();
  window.__feroxPwRevealTimers = revealTimers;

  const openEditor = (item = null, revealedPassword = "") => {
    importCard.hidden = true;
    vaultCard.hidden = true;
    editorCard.hidden = false;
    editIdEl.value = item ? String(item.id) : "";
    editSiteEl.value = item ? item.origin : "";
    editUserEl.value = item ? item.username : "";
    editPassEl.value = item ? revealedPassword : "";
    editPassEl.type = item ? "password" : "text";
    const togBtn = document.getElementById("btnPwTogglePass");
    if (togBtn) {
      const showing = editPassEl.type === "text";
      togBtn.innerHTML = showing ? ICONS.eyeOff : ICONS.eye;
      togBtn.title = showing ? t("pwHidePass") : t("pwShowPass");
      togBtn.setAttribute("aria-label", togBtn.title);
    }
    editSiteEl.focus();
  };

  const openVault = (mode) => {
    vaultMode = mode;
    editorCard.hidden = true;
    importCard.hidden = true;
    vaultCard.hidden = false;
    vaultTitleEl.textContent = mode === "export" ? t("pwVaultExportTitle") : t("pwVaultImportTitle");
    vaultPassEl.value = "";
    vaultPassEl.focus();
  };

  document.getElementById("btnPwLockVault")?.addEventListener("click", () => send("LockVault"));
  document.getElementById("btnAddPwOpen")?.addEventListener("click", () => openEditor(null));
  document.getElementById("btnPwImportGuide")?.addEventListener("click", () => {
    editorCard.hidden = true;
    vaultCard.hidden = true;
    importCard.hidden = !importCard.hidden;
  });
  document.getElementById("btnPwImportClose")?.addEventListener("click", () => { importCard.hidden = true; });
  document.getElementById("btnPwChooseImportFile")?.addEventListener("click", () => {
    importCard.hidden = true;
    send("ImportPasswordsCsv");
  });
  document.getElementById("btnPwExportVault")?.addEventListener("click", () => openVault("export"));
  document.getElementById("btnPwImportVault")?.addEventListener("click", () => openVault("import"));
  document.getElementById("btnPwVaultCancel")?.addEventListener("click", () => {
    vaultPassEl.value = "";
    vaultCard.hidden = true;
  });
  document.getElementById("pwVaultForm")?.addEventListener("submit", (e) => {
    e.preventDefault();
    const passphrase = vaultPassEl.value;
    vaultPassEl.value = "";
    if (!passphrase) return;
    vaultCard.hidden = true;
    send(vaultMode === "export" ? "ExportPasswordsEncrypted" : "ImportPasswordsEncrypted", { passphrase });
  });
  armConfirm(document.getElementById("btnPwExportCsv"), t("pwExportCsvConfirm"), () => send("ExportPasswordsCsv"));

  document.getElementById("btnPwCancel")?.addEventListener("click", () => {
    editPassEl.value = "";
    editorCard.hidden = true;
  });
  document.getElementById("btnPwGen")?.addEventListener("click", () => {
    editPassEl.value = generateStrongPassword(16);
    editPassEl.type = "text";
    const togBtn = document.getElementById("btnPwTogglePass");
    if (togBtn) {
      togBtn.innerHTML = ICONS.eyeOff;
      togBtn.title = t("pwHidePass");
      togBtn.setAttribute("aria-label", t("pwHidePass"));
    }
  });
  document.getElementById("btnPwTogglePass")?.addEventListener("click", (e) => {
    const btn = e.currentTarget;
    const isHidden = editPassEl.type === "password";
    editPassEl.type = isHidden ? "text" : "password";
    btn.innerHTML = isHidden ? ICONS.eyeOff : ICONS.eye;
    btn.title = isHidden ? t("pwHidePass") : t("pwShowPass");
    btn.setAttribute("aria-label", btn.title);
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
    editPassEl.value = "";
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
            <span class="bm-favicon">${logo ? `<img src="${esc(logo)}" alt="" width="16" height="16" data-pw-fav="1" />` : ICONS.key}</span>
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
        const maskEl = listWrap.querySelector(`[data-pw-mask="${id}"]`);
        if (!maskEl) return;
        const revealed = btn.dataset.revealed === "1";
        if (revealed) {
          clearTimeout(revealTimers.get(id));
          revealTimers.delete(id);
          btn.dataset.revealed = "0";
          maskEl.textContent = "••••••••••••";
          btn.textContent = t("pwShowPass");
        } else {
          send("RevealSavedPassword", { id, purpose: "reveal" });
        }
      });
    });
    listWrap.querySelectorAll("img[data-pw-fav]").forEach((img) => {
      img.addEventListener("error", () => {
        if (img.parentElement) img.parentElement.innerHTML = ICONS.key;
      });
    });
    listWrap.querySelectorAll("[data-pw-cpy-u]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = Number(btn.dataset.pwCpyU);
        const item = list.find((p) => p.id === id);
        if (item?.username) {
          send("CopyText", { text: item.username, clean_url: false, toast: t("pwCopiedUser") });
        }
      });
    });
    listWrap.querySelectorAll("[data-pw-cpy-p]").forEach((btn) => {
      btn.addEventListener("click", () => send("CopySavedPassword", { id: Number(btn.dataset.pwCpyP) }));
    });
    listWrap.querySelectorAll("[data-pw-edit]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = Number(btn.dataset.pwEdit);
        send("RevealSavedPassword", { id, purpose: "edit" });
      });
    });
    listWrap.querySelectorAll("[data-pw-del]").forEach((btn) => {
      armConfirm(btn, t("pwDeleteConfirm"), () => send("DeletePassword", { id: Number(btn.dataset.pwDel) }));
    });

    window.__feroxOnPasswordRevealed = ({ id, password, purpose }) => {
      if (purpose === "edit") {
        const item = list.find((p) => p.id === id);
        if (item) openEditor(item, password);
        return;
      }
      const maskEl = listWrap.querySelector(`[data-pw-mask="${id}"]`);
      const btn = listWrap.querySelector(`[data-pw-rev="${id}"]`);
      if (!maskEl || !btn) return;
      maskEl.textContent = password;
      btn.dataset.revealed = "1";
      btn.textContent = t("pwHidePass");
      clearTimeout(revealTimers.get(id));
      revealTimers.set(
        id,
        setTimeout(() => {
          maskEl.textContent = "••••••••••••";
          btn.dataset.revealed = "0";
          btn.textContent = t("pwShowPass");
          revealTimers.delete(id);
        }, 30000),
      );
    };
  };

  renderRows();
  searchInput?.addEventListener("input", renderRows);
}
