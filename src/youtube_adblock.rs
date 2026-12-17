pub fn is_youtube_host(host: &str) -> bool {
    let clean = host.trim().to_ascii_lowercase();
    clean == "youtube.com" || clean.ends_with(".youtube.com")
}

pub const YOUTUBE_ADBLOCK_SCRIPT: &str = r#"(() => {
  'use strict';
  const host = (location.hostname || '').toLowerCase();
  if (
    host !== 'youtube.com' &&
    host !== 'www.youtube.com' &&
    host !== 'm.youtube.com' &&
    host !== 'music.youtube.com'
  ) {
    return;
  }
  if (window.__feroxYtAdblockInstalled) return;
  window.__feroxYtAdblockInstalled = true;

  const AD_OBJECT_KEYS = [
    'adSlotRenderer',
    'promotedSparklesWebRenderer',
    'promotedVideoRenderer',
    'displayAdRenderer',
    'inFeedAdLayoutRenderer',
    'actionCompanionAdRenderer',
    'companionSlotRenderer',
    'bannerPromoRenderer',
    'statementBannerRenderer',
    'playerLegacyDesktopWatchAdsRenderer',
    'brandVideoSingletonRenderer',
    'brandVideoShelfRenderer',
    'sparklesTextSearchRenderer',
    'searchPyvRenderer'
  ];

  function hasAdRenderer(item) {
    if (!item || typeof item !== 'object') return false;
    for (let i = 0; i < AD_OBJECT_KEYS.length; i++) {
      if (AD_OBJECT_KEYS[i] in item) return true;
    }
    const rich = item.richItemRenderer && item.richItemRenderer.content;
    if (rich && typeof rich === 'object') {
      for (let i = 0; i < AD_OBJECT_KEYS.length; i++) {
        if (AD_OBJECT_KEYS[i] in rich) return true;
      }
    }
    return false;
  }

  function isEnforcementPayload(errRenderer) {
    if (!errRenderer || typeof errRenderer !== 'object') return false;
    try {
      const txt = JSON.stringify(errRenderer).toLowerCase();
      return (
        txt.includes('ad blocker') ||
        txt.includes('ad-blocker') ||
        txt.includes('enforcement') ||
        txt.includes('trình chặn quảng cáo') ||
        txt.includes('chặn quảng cáo')
      );
    } catch (_) {
      return false;
    }
  }

  function pruneYtPayload(root) {
    if (!root || typeof root !== 'object') return root;
    const seen = new WeakSet();

    function walk(node, depth) {
      if (!node || typeof node !== 'object' || depth > 8 || seen.has(node)) {
        return;
      }
      seen.add(node);

      if (Array.isArray(node)) {
        let writeIdx = 0;
        for (let i = 0; i < node.length; i++) {
          const item = node[i];
          if (!hasAdRenderer(item)) {
            node[writeIdx++] = item;
            walk(item, depth + 1);
          }
        }
        if (writeIdx !== node.length) {
          node.length = writeIdx;
        }
        return;
      }

      if ('adPlacements' in node) node.adPlacements = [];
      if ('playerAds' in node) node.playerAds = [];
      if ('adSlots' in node) node.adSlots = [];
      if ('adBreakHeartbeatParams' in node) delete node.adBreakHeartbeatParams;

      if (node.auxiliaryUi && node.auxiliaryUi.messageRenderers) {
        if ('bkaEnforcementMessageViewModel' in node.auxiliaryUi.messageRenderers) {
          delete node.auxiliaryUi.messageRenderers.bkaEnforcementMessageViewModel;
        }
      }
      if (node.playabilityStatus && node.playabilityStatus.errorScreen) {
        const es = node.playabilityStatus.errorScreen;
        if (es.playerErrorMessageRenderer && isEnforcementPayload(es.playerErrorMessageRenderer)) {
          delete es.playerErrorMessageRenderer;
        }
        if (es.enforcementMessageViewModel) {
          delete es.enforcementMessageViewModel;
        }
      }

      const keys = Object.keys(node);
      for (let i = 0; i < keys.length; i++) {
        const k = keys[i];
        if (k === 'adPlacements' || k === 'playerAds' || k === 'adSlots') continue;
        const v = node[k];
        if (v && typeof v === 'object') {
          walk(v, depth + 1);
        }
      }
    }

    walk(root, 0);
    return root;
  }

  function trapGlobalResponse(propName) {
    try {
      let current = window[propName];
      if (current && typeof current === 'object') {
        pruneYtPayload(current);
      }
      Object.defineProperty(window, propName, {
        configurable: true,
        enumerable: true,
        get() {
          return current;
        },
        set(val) {
          current = val && typeof val === 'object' ? pruneYtPayload(val) : val;
        }
      });
    } catch (_) {}
  }
  trapGlobalResponse('ytInitialPlayerResponse');
  trapGlobalResponse('ytInitialData');

  const rawJsonParse = JSON.parse;
  JSON.parse = function(text, reviver) {
    const parsed = rawJsonParse.call(this, text, reviver);
    if (
      typeof text === 'string' &&
      (text.includes('adPlacements') ||
        text.includes('playerAds') ||
        text.includes('adSlots') ||
        text.includes('adSlotRenderer') ||
        text.includes('bkaEnforcementMessageViewModel'))
    ) {
      try {
        return pruneYtPayload(parsed);
      } catch (_) {}
    }
    return parsed;
  };

  if (typeof Response !== 'undefined' && Response.prototype && Response.prototype.json) {
    const rawRespJson = Response.prototype.json;
    Response.prototype.json = function() {
      const respUrl = this.url || '';
      return rawRespJson.call(this).then((data) => {
        if (
          respUrl.includes('/youtubei/v1/player') ||
          respUrl.includes('/youtubei/v1/next') ||
          respUrl.includes('/youtubei/v1/browse') ||
          respUrl.includes('/youtubei/v1/search') ||
          respUrl.includes('/youtubei/v1/reel/')
        ) {
          try {
            return pruneYtPayload(data);
          } catch (_) {}
        }
        return data;
      });
    };
  }

  if (typeof window.fetch === 'function') {
    const rawFetch = window.fetch;
    window.fetch = function(input, init) {
      const reqUrl = typeof input === 'string' ? input : (input && input.url) || '';
      if (
        reqUrl.includes('/pagead/') ||
        reqUrl.includes('/api/stats/ads') ||
        reqUrl.includes('/ptracking') ||
        reqUrl.includes('/get_midroll_info')
      ) {
        return Promise.resolve(
          new Response('{}', {
            status: 200,
            headers: { 'Content-Type': 'application/json' }
          })
        );
      }
      return rawFetch.apply(this, arguments);
    };
  }

  function injectYtStyle() {
    if (document.getElementById('ferox-yt-adblock-style')) return;
    const target = document.head || document.documentElement;
    if (!target) return;
    const style = document.createElement('style');
    style.id = 'ferox-yt-adblock-style';
    style.textContent = [
      'ytd-ad-slot-renderer,',
      'ytd-in-feed-ad-layout-renderer,',
      'ytd-banner-promo-renderer,',
      'ytd-statement-banner-renderer,',
      'ytd-display-ad-renderer,',
      'ytd-promoted-sparkles-web-renderer,',
      'ytd-promoted-video-renderer,',
      'ytd-action-companion-ad-renderer,',
      'ytd-companion-slot-renderer,',
      'ytd-player-legacy-desktop-watch-ads-renderer,',
      'ytd-engagement-panel-section-list-renderer[target-id="engagement-panel-ads"],',
      'ytd-rich-item-renderer:has(ytd-ad-slot-renderer),',
      'ytd-enforcement-message-view-model,',
      'tp-yt-paper-dialog:has(ytd-enforcement-message-view-model),',
      '#masthead-ad,',
      '#player-ads,',
      '.ytp-ad-module,',
      '.ytp-ad-overlay-container,',
      '.ytp-ad-text-overlay,',
      '.ytp-ad-player-overlay,',
      'ytmusic-mealbar-promo-renderer {',
      '  display: none !important;',
      '}'
    ].join('\n');
    target.appendChild(style);
  }

  let savedAudioState = null;

  function enforceYouTubeShield() {
    injectYtStyle();

    const enforcement = document.querySelector('ytd-enforcement-message-view-model');
    if (enforcement) {
      const dialog = enforcement.closest('tp-yt-paper-dialog') || enforcement;
      dialog.remove();
      document.body && document.body.style && (document.body.style.overflow = '');
      const mainVideo = document.querySelector('#movie_player video, video.html5-main-video');
      if (mainVideo && mainVideo.paused) {
        mainVideo.play().catch(() => {});
      }
    }

    const player = document.getElementById('movie_player');
    if (!player) return;
    const video = player.querySelector('video');
    const isAdShowing =
      player.classList.contains('ad-showing') ||
      player.classList.contains('ad-interrupting');

    if (isAdShowing && video) {
      if (!savedAudioState) {
        savedAudioState = {
          muted: video.muted,
          rate: video.playbackRate > 0 && video.playbackRate <= 4 ? video.playbackRate : 1
        };
      }
      video.muted = true;
      const skipBtn = document.querySelector(
        '.ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern, .ytp-ad-skip-button-slot button'
      );
      if (skipBtn) {
        skipBtn.click();
      }
      if (Number.isFinite(video.duration) && video.duration > 0 && video.duration < 300) {
        if (video.currentTime < video.duration - 0.15) {
          video.currentTime = video.duration;
        }
      } else if (video.playbackRate < 16) {
        video.playbackRate = 16;
      }
    } else if (savedAudioState && video) {
      video.muted = savedAudioState.muted;
      video.playbackRate = savedAudioState.rate;
      savedAudioState = null;
    }
  }

  let scheduled = false;
  function scheduleCheck() {
    if (scheduled) return;
    scheduled = true;
    queueMicrotask(() => {
      scheduled = false;
      enforceYouTubeShield();
    });
  }

  if (document.documentElement) {
    injectYtStyle();
    const obs = new MutationObserver(scheduleCheck);
    obs.observe(document.documentElement, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ['class']
    });
  } else {
    document.addEventListener('DOMContentLoaded', () => {
      injectYtStyle();
      const obs = new MutationObserver(scheduleCheck);
      obs.observe(document.documentElement, {
        childList: true,
        subtree: true,
        attributes: true,
        attributeFilter: ['class']
      });
    }, { once: true });
  }

  window.addEventListener('yt-navigate-finish', scheduleCheck);
  setInterval(() => {
    if (document.getElementById('movie_player')) {
      enforceYouTubeShield();
    }
  }, 350);
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_youtube_host_matching() {
        assert!(is_youtube_host("youtube.com"));
        assert!(is_youtube_host("www.youtube.com"));
        assert!(is_youtube_host("m.youtube.com"));
        assert!(is_youtube_host("music.youtube.com"));
        assert!(!is_youtube_host("notyoutube.com"));
        assert!(!is_youtube_host("example.com"));
    }

    #[test]
    fn test_youtube_adblock_script_contains_core_guards() {
        assert!(!YOUTUBE_ADBLOCK_SCRIPT.is_empty());
        assert!(YOUTUBE_ADBLOCK_SCRIPT.contains("__feroxYtAdblockInstalled"));
        assert!(YOUTUBE_ADBLOCK_SCRIPT.contains("ytInitialPlayerResponse"));
        assert!(YOUTUBE_ADBLOCK_SCRIPT.contains("adPlacements"));
        assert!(YOUTUBE_ADBLOCK_SCRIPT.contains("ytd-enforcement-message-view-model"));
    }
}
