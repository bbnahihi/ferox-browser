pub fn build_reader_mode_script(lang_en: bool) -> String {
    let prefix = if lang_en {
        "window.__feroxReaderLang='en';"
    } else {
        "window.__feroxReaderLang='vi';"
    };
    format!("{}{}", prefix, READER_MODE_TOGGLE_SCRIPT)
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
