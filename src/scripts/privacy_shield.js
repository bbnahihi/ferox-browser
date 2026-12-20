(function(){
  try { if (!location || location.hostname === 'ferox.app' || location.protocol === 'chrome-extension:') return; } catch(_) { return; }
  const FP = '__FEROX_FP__';
  if (FP !== 'strict') return;
  const WHITELIST = __FEROX_WHITELIST__;
  try {
    const host = (location.hostname || '').toLowerCase().replace(/\.+$/, '');
    if (host && Array.isArray(WHITELIST) && WHITELIST.some((w) => host === w || host.endsWith('.' + w))) {
      return;
    }
  } catch(_) {}
  const guardSym = Symbol.for('__FEROX_INTERNAL_KEY__');
  let ns = window[guardSym];
  if (!ns) {
    ns = Object.create(null);
    Object.defineProperty(window, guardSym, { value: ns, enumerable: false, configurable: true, writable: false });
  }
  if (ns.privacyShieldInstalled) return;
  ns.privacyShieldInstalled = true;
  const SEED = __FEROX_SEED__;

  function hashOrigin(str) {
    let h = (SEED & 0xffffffff) >>> 0;
    for (let i = 0; i < str.length; i++) {
      h = Math.imul(h ^ str.charCodeAt(i), 16777619) >>> 0;
    }
    return h || 1337;
  }
  const siteSeed = hashOrigin((location && location.origin) || 'ferox');
  const noiseSign = (siteSeed & 1) ? 1 : -1;

  try {
    const origGetImageData = CanvasRenderingContext2D.prototype.getImageData;
    CanvasRenderingContext2D.prototype.getImageData = function() {
      const img = origGetImageData.apply(this, arguments);
      if (img && img.data && img.data.length >= 4) {
        const idx = (siteSeed % Math.max(1, Math.floor(img.data.length / 4))) * 4;
        const v = img.data[idx];
        img.data[idx] = v > 128 ? v - 1 : v + 1;
      }
      return img;
    };

    const origToDataUrl = HTMLCanvasElement.prototype.toDataURL;
    HTMLCanvasElement.prototype.toDataURL = function() {
      try {
        if (this.width > 0 && this.height > 0 && this.width <= 1024 && this.height <= 1024) {
          const copy = document.createElement('canvas');
          copy.width = this.width;
          copy.height = this.height;
          const ctx = copy.getContext('2d');
          if (ctx) {
            ctx.drawImage(this, 0, 0);
            const px = siteSeed % this.width;
            const py = (siteSeed >>> 8) % this.height;
            const d = origGetImageData.call(ctx, px, py, 1, 1);
            d.data[0] = d.data[0] > 128 ? d.data[0] - 1 : d.data[0] + 1;
            ctx.putImageData(d, px, py);
            return origToDataUrl.apply(copy, arguments);
          }
        }
      } catch(_) {}
      return origToDataUrl.apply(this, arguments);
    };
  } catch(_) {}

  try {
    if (typeof AudioBuffer !== 'undefined') {
      const noisedBuffers = typeof WeakSet !== 'undefined' ? new WeakSet() : null;
      const origChannel = AudioBuffer.prototype.getChannelData;
      AudioBuffer.prototype.getChannelData = function() {
        const arr = origChannel.apply(this, arguments);
        if (arr && arr.length > 0 && (!noisedBuffers || !noisedBuffers.has(arr))) {
          if (noisedBuffers) noisedBuffers.add(arr);
          const idx = siteSeed % arr.length;
          arr[idx] = arr[idx] + noiseSign * 1e-7;
        }
        return arr;
      };
    }
  } catch(_) {}

  try {
    const patchWebGL = function(proto) {
      if (!proto || !proto.prototype) return;
      const orig = proto.prototype.getParameter;
      proto.prototype.getParameter = function(p) {
        if (p === 37445) return 'Google Inc. (Generic)';
        if (p === 37446) return 'ANGLE (Generic GPU Direct3D11)';
        return orig.apply(this, arguments);
      };
    };
    if (typeof WebGLRenderingContext !== 'undefined') patchWebGL(WebGLRenderingContext);
    if (typeof WebGL2RenderingContext !== 'undefined') patchWebGL(WebGL2RenderingContext);
  } catch(_) {}

  try {
    const origNow = Performance.prototype.now;
    Performance.prototype.now = function() {
      return Math.floor(origNow.apply(this, arguments) * 10) / 10;
    };
  } catch(_) {}
})();
