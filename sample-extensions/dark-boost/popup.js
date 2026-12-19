const btn = document.getElementById("toggleBtn");
let enabled = false;

function refreshUI() {
  btn.textContent = enabled ? "ON — Click to disable" : "OFF — Click to enable";
  btn.classList.toggle("off", !enabled);
}

chrome.storage.local.get(["darkBoostEnabled"], (res) => {
  if (chrome.runtime.lastError) return;
  enabled = Boolean(res && res.darkBoostEnabled);
  refreshUI();
});

btn.addEventListener("click", () => {
  enabled = !enabled;
  chrome.storage.local.set({ darkBoostEnabled: enabled }, () => {
    if (chrome.runtime.lastError) return;
    refreshUI();
    chrome.tabs.query({ active: true, currentWindow: true }, (tabs) => {
      if (chrome.runtime.lastError || !tabs || !tabs[0] || tabs[0].id == null) return;
      chrome.tabs.sendMessage(tabs[0].id, { type: "SET_DARK_BOOST", enabled }, () => {
        void chrome.runtime.lastError;
      });
    });
  });
});
