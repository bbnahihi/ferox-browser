use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct RawMediaSnapshot {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub has_video: bool,
    #[serde(default)]
    pub is_playing: bool,
    #[serde(default)]
    pub is_muted: bool,
    #[serde(default = "default_volume")]
    pub volume: f64,
    #[serde(default = "default_rate")]
    pub playback_rate: f64,
    #[serde(default)]
    pub current_time: f64,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub is_live: bool,
    #[serde(default)]
    pub in_miniplayer: bool,
}

fn default_volume() -> f64 {
    1.0
}

fn default_rate() -> f64 {
    1.0
}

pub const MEDIA_BRIDGE_SCRIPT: &str = concat!(
    include_str!("scripts/media_bridge.js"),
    "\n",
    include_str!("scripts/glance_link.js"),
);

pub const MEDIA_SNAPSHOT_SCRIPT: &str =
    "(() => window.__feroxMedia ? window.__feroxMedia.snapshot() : null)()";

pub const MEDIA_EXIT_MINIPLAYER_SCRIPT: &str =
    "(() => window.__feroxMedia ? window.__feroxMedia.exitMiniplayer() : null)()";

pub fn build_enter_miniplayer_script(nonce: u64, is_pinned: bool, lang_en: bool) -> String {
    format!(
        "(() => window.__feroxMedia ? window.__feroxMedia.enterMiniplayer({}, {}, {}) : null)()",
        nonce, is_pinned, lang_en
    )
}

pub fn build_set_pinned_script(is_pinned: bool) -> String {
    format!(
        "(() => {{ if (window.__feroxMedia) window.__feroxMedia.setPinned({}); }})()",
        is_pinned
    )
}

pub fn build_media_action_script(action: &str, value: f64) -> String {
    let action_json = serde_json::to_string(action).unwrap_or_else(|_| "\"\"".to_string());
    let val = if value.is_finite() { value } else { 0.0 };
    format!(
        "(() => window.__feroxMedia ? window.__feroxMedia.action({}, {}) : null)()",
        action_json, val
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_media_action_script_escapes_action_and_nan() {
        let safe = build_media_action_script("set_rate", 1.5);
        assert!(safe.contains("\"set_rate\""));
        assert!(safe.contains("1.5"));

        let escaped = build_media_action_script("bad\");alert(1)//", f64::NAN);
        assert!(escaped.contains("\"bad\\\");alert(1)//\""));
        assert!(escaped.contains(", 0)"));
    }

    #[test]
    fn test_build_enter_and_pinned_scripts() {
        let enter = build_enter_miniplayer_script(42, true, false);
        assert!(enter.contains("enterMiniplayer(42, true, false)"));
        let pin = build_set_pinned_script(false);
        assert!(pin.contains("setPinned(false)"));
        assert!(MEDIA_BRIDGE_SCRIPT.contains("ferox-page-mp-placeholder"));
        assert!(MEDIA_BRIDGE_SCRIPT.contains("captureStream"));
        assert!(MEDIA_BRIDGE_SCRIPT.contains("fallback_reparent"));
        assert!(MEDIA_BRIDGE_SCRIPT.contains("suppressClickUntil"));
        assert!(MEDIA_BRIDGE_SCRIPT.contains("ferox_glance_url"));
        assert!(MEDIA_BRIDGE_SCRIPT.contains("fmp-captions"));
        assert!(MEDIA_BRIDGE_SCRIPT.contains("ytp-caption-window-container"));
        assert!(!MEDIA_BRIDGE_SCRIPT.contains("innerHTML"));
        assert!(MEDIA_BRIDGE_SCRIPT.contains("ferox-pip-hover-btn"));
        assert!(MEDIA_BRIDGE_SCRIPT.contains("__feroxOpenMiniplayer"));
    }

    #[test]
    fn test_deserialize_raw_media_snapshot_defaults() {
        let s: RawMediaSnapshot =
            serde_json::from_str(r#"{"title":"Lo-fi","is_playing":true,"duration":120.5}"#)
                .unwrap();
        assert_eq!(s.title, "Lo-fi");
        assert!(s.is_playing);
        assert_eq!(s.duration, 120.5);
        assert_eq!(s.volume, 1.0);
        assert_eq!(s.playback_rate, 1.0);
        assert!(!s.in_miniplayer);
    }
}
