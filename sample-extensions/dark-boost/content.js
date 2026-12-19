const STYLE_ID = "ferox-dark-boost-style";

function applyDarkBoost(enabled) {
  let style = document.getElementById(STYLE_ID);
  if (enabled) {
    if (!style) {
      style = document.createElement("style");
      style.id = STYLE_ID;
      style.textContent = `
        html { filter: invert(0.92) hue-rotate(180deg) !important; background: #111 !important; }
        img, video, picture, canvas, svg { filter: invert(1) hue-rotate(180deg) !important; }
      `;
      (document.head || document.documentElement).appendChild(style);
    }
  } else if (style) {
    style.remove();
  }
}

chrome.storage.local.get(["darkBoostEnabled"], (res) => {
  if (chrome.runtime.lastError) return;
  applyDarkBoost(Boolean(res && res.darkBoostEnabled));
});

chrome.runtime.onMessage.addListener((msg) => {
  if (msg && msg.type === "SET_DARK_BOOST") {
    applyDarkBoost(Boolean(msg.enabled));
  }
});
