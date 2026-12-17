const btn = document.getElementById("toggleBtn");
let enabled = false;

function refreshUI() {
  btn.textContent = enabled ? "Đang BẬT — Nhấn để tắt" : "Đang TẮT — Nhấn để bật";
  btn.classList.toggle("off", !enabled);
}

chrome.storage.local.get(["darkBoostEnabled"], (res) => {
  enabled = Boolean(res.darkBoostEnabled);
  refreshUI();
});

btn.addEventListener("click", () => {
  enabled = !enabled;
  chrome.storage.local.set({ darkBoostEnabled: enabled }, () => {
    refreshUI();
    chrome.tabs.query({ active: true, currentWindow: true }, (tabs) => {
      if (tabs && tabs[0]) {
        chrome.tabs.sendMessage(tabs[0].id, { type: "SET_DARK_BOOST", enabled });
      }
    });
  });
});
