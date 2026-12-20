pub fn build_reader_mode_script(lang_en: bool, bridge_token: &str, internal_key: &str) -> String {
    let key_json = serde_json::to_string(internal_key).unwrap_or_else(|_| "\"\"".to_string());
    let lang = if lang_en { "en" } else { "vi" };
    let prefix = format!(
        "(() => {{ const s = Symbol.for({key_json}); let n = window[s]; if (!n) {{ n = Object.create(null); Object.defineProperty(window, s, {{ value: n, enumerable: false, configurable: true, writable: false }}); }} n.readerLang = '{lang}'; }})();",
    );
    let body = READER_MODE_TOGGLE_SCRIPT
        .replace("__FEROX_BRIDGE_TOKEN__", bridge_token)
        .replace("__FEROX_INTERNAL_KEY__", internal_key);
    format!("{}{}", prefix, body)
}

const READER_MODE_TOGGLE_SCRIPT: &str = include_str!("scripts/reader_mode.js");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_mode_script_contains_required_controls_and_sanitization() {
        assert!(!READER_MODE_TOGGLE_SCRIPT.is_empty());
        assert!(READER_MODE_TOGGLE_SCRIPT.contains("__feroxReaderMode"));
        assert!(READER_MODE_TOGGLE_SCRIPT.contains("ferox-reader-host"));
        assert!(READER_MODE_TOGGLE_SCRIPT.contains("ferox_reader_prefs"));
        assert!(READER_MODE_TOGGLE_SCRIPT.contains("attachShadow"));
        assert!(READER_MODE_TOGGLE_SCRIPT.contains("javascript:"));
        assert!(READER_MODE_TOGGLE_SCRIPT.contains("data:text/html"));
        assert!(READER_MODE_TOGGLE_SCRIPT.contains("'entered'"));
        assert!(READER_MODE_TOGGLE_SCRIPT.contains("'exited'"));
    }
}
