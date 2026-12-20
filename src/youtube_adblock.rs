pub fn is_youtube_host(host: &str) -> bool {
    let clean = host.trim().to_ascii_lowercase();
    clean == "youtube.com" || clean.ends_with(".youtube.com")
}

pub const YOUTUBE_ADBLOCK_SCRIPT: &str = include_str!("scripts/youtube_adblock.js");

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
        assert!(YOUTUBE_ADBLOCK_SCRIPT.contains("Symbol.for('ferox.yt.adblock.v1')"));
        assert!(!YOUTUBE_ADBLOCK_SCRIPT.contains("window.__ferox"));
        assert!(YOUTUBE_ADBLOCK_SCRIPT.contains("ytInitialPlayerResponse"));
        assert!(YOUTUBE_ADBLOCK_SCRIPT.contains("adPlacements"));
        assert!(YOUTUBE_ADBLOCK_SCRIPT.contains("ytd-enforcement-message-view-model"));
    }
}
