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

pub const MEDIA_BRIDGE_ONLY_SCRIPT: &str = include_str!("scripts/media_bridge.js");
pub const GLANCE_LINK_SCRIPT: &str = include_str!("scripts/glance_link.js");

pub fn build_media_bridge_script(
    bridge_token: &str,
    internal_key: &str,
    hover_pip_enabled: bool,
    include_glance: bool,
) -> String {
    let hover_js = if hover_pip_enabled { "true" } else { "false" };
    let mut out = MEDIA_BRIDGE_ONLY_SCRIPT
        .replace("__FEROX_BRIDGE_TOKEN__", bridge_token)
        .replace("__FEROX_INTERNAL_KEY__", internal_key)
        .replace("__FEROX_HOVER_PIP__", hover_js);
    if include_glance {
        out.push('\n');
        out.push_str(
            &GLANCE_LINK_SCRIPT
                .replace("__FEROX_BRIDGE_TOKEN__", bridge_token)
                .replace("__FEROX_INTERNAL_KEY__", internal_key),
        );
    }
    out
}

fn ns_expr(internal_key: &str) -> String {
    let key_json = serde_json::to_string(internal_key).unwrap_or_else(|_| "\"\"".to_string());
    format!("window[Symbol.for({})]", key_json)
}

pub fn build_media_snapshot_script(internal_key: &str) -> String {
    format!(
        "(() => {{ const n = {}; return n && n.media ? n.media.snapshot() : null; }})()",
        ns_expr(internal_key)
    )
}

pub fn build_media_exit_miniplayer_script(internal_key: &str) -> String {
    format!(
        "(() => {{ const n = {}; return n && n.media ? n.media.exitMiniplayer() : null; }})()",
        ns_expr(internal_key)
    )
}

pub fn build_enter_miniplayer_script(
    internal_key: &str,
    nonce: u64,
    is_pinned: bool,
    lang_en: bool,
) -> String {
    format!(
        "(() => {{ const n = {}; return n && n.media ? n.media.enterMiniplayer({}, {}, {}) : null; }})()",
        ns_expr(internal_key),
        nonce,
        is_pinned,
        lang_en
    )
}

pub fn build_force_fallback_enter_miniplayer_script(
    internal_key: &str,
    nonce: u64,
    is_pinned: bool,
    lang_en: bool,
) -> String {
    format!(
        "(() => {{ const n = {}; if (n) n.forceFallbackMp = true; return n && n.media ? n.media.enterMiniplayer({}, {}, {}) : null; }})()",
        ns_expr(internal_key),
        nonce,
        is_pinned,
        lang_en
    )
}

pub fn build_set_pinned_script(internal_key: &str, is_pinned: bool) -> String {
    format!(
        "(() => {{ const n = {}; if (n && n.media) n.media.setPinned({}); }})()",
        ns_expr(internal_key),
        is_pinned
    )
}

pub fn build_hover_pip_toggle_script(internal_key: &str, enabled: bool) -> String {
    if enabled {
        format!(
            "(() => {{ const n = {}; if (n) n.hoverPipEnabled = true; }})()",
            ns_expr(internal_key)
        )
    } else {
        format!(
            "(() => {{ const n = {}; if (n) {{ n.hoverPipEnabled = false; if (n.hideHoverPip) n.hideHoverPip(); }} }})()",
            ns_expr(internal_key)
        )
    }
}

pub fn build_media_action_script(internal_key: &str, action: &str, value: f64) -> String {
    let action_json = serde_json::to_string(action).unwrap_or_else(|_| "\"\"".to_string());
    let val = if value.is_finite() { value } else { 0.0 };
    format!(
        "(() => {{ const n = {}; return n && n.media ? n.media.action({}, {}) : null; }})()",
        ns_expr(internal_key),
        action_json,
        val
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_media_action_script_escapes_action_and_nan() {
        let safe = build_media_action_script("k1", "set_rate", 1.5);
        assert!(safe.contains("\"set_rate\""));
        assert!(safe.contains("1.5"));

        let escaped = build_media_action_script("k1", "bad\");alert(1)//", f64::NAN);
        assert!(escaped.contains("\"bad\\\");alert(1)//\""));
        assert!(escaped.contains(", 0)"));
    }

    #[test]
    fn test_build_enter_and_pinned_scripts() {
        let enter = build_enter_miniplayer_script("k1", 42, true, false);
        assert!(enter.contains("enterMiniplayer(42, true, false)"));
        let pin = build_set_pinned_script("k1", false);
        assert!(pin.contains("setPinned(false)"));
        let script = build_media_bridge_script("test-token", "k1", true, true);
        assert!(script.contains("ferox-page-mp-placeholder"));
        assert!(script.contains("captureStream"));
        assert!(script.contains("fallback_reparent"));
        assert!(script.contains("suppressClickUntil"));
        assert!(script.contains("ferox_glance_url"));
        assert!(script.contains("fmp-captions"));
        assert!(script.contains("ytp-caption-window-container"));
        assert!(!script.contains("innerHTML"));
        assert!(script.contains("ferox-pip-hover-btn"));
        assert!(script.contains("__feroxOpenMiniplayer"));
        assert!(script.contains("test-token"));
        let priv_script = build_media_bridge_script("test-token", "k1", true, false);
        assert!(!priv_script.contains("ferox_glance_url"));

        let max_safe = crate::security::JS_MAX_SAFE_INTEGER;
        let enter_max = build_enter_miniplayer_script("k1", max_safe, true, true);
        assert!(enter_max.contains(&format!("enterMiniplayer({}, true, true)", max_safe)));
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
