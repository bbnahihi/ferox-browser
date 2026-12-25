use url::Url;

use crate::util::VIRTUAL_HOST;

pub struct InternalPageDef {
    pub slug: &'static str,
    pub title_en: &'static str,
    pub title_vi: &'static str,
    pub in_omnibox: bool,
}

pub const INTERNAL_PAGES: &[InternalPageDef] = &[
    InternalPageDef {
        slug: "newtab",
        title_en: "New Tab",
        title_vi: "Tab mới",
        in_omnibox: true,
    },
    InternalPageDef {
        slug: "adblock",
        title_en: "Ferox AdBlock — Stats & Filters",
        title_vi: "Ferox AdBlock — Thống kê & Bộ lọc",
        in_omnibox: true,
    },
    InternalPageDef {
        slug: "extensions",
        title_en: "Extensions",
        title_vi: "Tiện ích mở rộng (Extensions)",
        in_omnibox: true,
    },
    InternalPageDef {
        slug: "history",
        title_en: "History",
        title_vi: "Lịch sử duyệt web",
        in_omnibox: true,
    },
    InternalPageDef {
        slug: "bookmarks",
        title_en: "Bookmarks",
        title_vi: "Dấu trang (Bookmarks)",
        in_omnibox: true,
    },
    InternalPageDef {
        slug: "downloads",
        title_en: "Downloads",
        title_vi: "Tệp đã tải xuống",
        in_omnibox: true,
    },
    InternalPageDef {
        slug: "passwords",
        title_en: "Password Manager",
        title_vi: "Quản lý mật khẩu",
        in_omnibox: true,
    },
    InternalPageDef {
        slug: "settings",
        title_en: "Browser Settings",
        title_vi: "Cài đặt trình duyệt",
        in_omnibox: true,
    },
    InternalPageDef {
        slug: "blocked",
        title_en: "Blocked",
        title_vi: "Đã chặn",
        in_omnibox: false,
    },
    InternalPageDef {
        slug: "error",
        title_en: "Page Load Error",
        title_vi: "Lỗi tải trang",
        in_omnibox: false,
    },
];

struct SearchEngineDef {
    pub id: &'static str,
    pub label: &'static str,
    pub url_prefix: &'static str,
}

const SEARCH_ENGINES: &[SearchEngineDef] = &[
    SearchEngineDef {
        id: "duckduckgo",
        label: "DuckDuckGo",
        url_prefix: "https://duckduckgo.com/?q=",
    },
    SearchEngineDef {
        id: "bing",
        label: "Bing",
        url_prefix: "https://www.bing.com/search?q=",
    },
    SearchEngineDef {
        id: "brave",
        label: "Brave Search",
        url_prefix: "https://search.brave.com/search?q=",
    },
    SearchEngineDef {
        id: "startpage",
        label: "Startpage",
        url_prefix: "https://www.startpage.com/do/search?q=",
    },
    SearchEngineDef {
        id: "google",
        label: "Google",
        url_prefix: "https://www.google.com/search?q=",
    },
];

pub fn to_display_url(raw: &str) -> String {
    let prefix = format!("https://{}/", VIRTUAL_HOST);
    if let Some(rest) = raw.strip_prefix(&prefix) {
        let (path_part, query_part) = match rest.split_once('?') {
            Some((p, q)) => (p, Some(q)),
            None => (rest, None),
        };
        let page = path_part.strip_suffix(".html").unwrap_or(path_part);
        return match query_part {
            Some(q) => format!("ferox://{}?{}", page, q),
            None => format!("ferox://{}", page),
        };
    }
    raw.to_string()
}

pub fn to_real_url(display_or_url: &str) -> String {
    if let Some(rest) = display_or_url.strip_prefix("ferox://") {
        let (path_part, query_part) = match rest.split_once('?') {
            Some((p, q)) => (p, Some(q)),
            None => (rest, None),
        };
        let page = path_part.trim_matches('/');
        let page = if page.is_empty() { "newtab" } else { page };
        let safe_page = if INTERNAL_PAGES.iter().any(|p| p.slug == page) {
            page
        } else {
            "newtab"
        };
        return match query_part {
            Some(q) => format!("https://{}/{}.html?{}", VIRTUAL_HOST, safe_page, q),
            None => format!("https://{}/{}.html", VIRTUAL_HOST, safe_page),
        };
    }
    display_or_url.to_string()
}

/// Whether a navigation that has only started may already replace the tab's displayed URL.
/// While web content is still on screen the answer is no: the page could start a navigation to a
/// trusted host that never answers and keep its own content under that host's name.
/// `about:blank` counts as web content once the tab has shown any (`web_content_seen`), because
/// an opener or popup can script it.
pub fn can_show_pending_url(
    web_content_seen: bool,
    committed_source: &str,
    pending_display: &str,
) -> bool {
    pending_display.starts_with("ferox://")
        || !web_content_seen
        || to_display_url(committed_source).starts_with("ferox://")
}

pub fn is_web_content_url(source: &str) -> bool {
    !source.is_empty()
        && source != "about:blank"
        && !to_display_url(source).starts_with("ferox://")
}

pub fn same_url(a: &str, b: &str) -> bool {
    a == b || matches!((url::Url::parse(a), url::Url::parse(b)), (Ok(x), Ok(y)) if x == y)
}

pub fn internal_page_name(display_url: &str) -> Option<String> {
    display_url
        .strip_prefix("ferox://")
        .map(|raw| raw.split('?').next().unwrap_or(raw).trim_matches('/').to_string())
        .filter(|p| !p.is_empty())
}

pub fn build_blocked_url(kind: &str, target_url: &str, reason: &str, issuer: &str) -> String {
    build_blocked_url_with_fallback(kind, target_url, reason, issuer, "")
}

pub fn build_blocked_url_with_fallback(
    kind: &str,
    target_url: &str,
    reason: &str,
    issuer: &str,
    http_url: &str,
) -> String {
    let mut ser = url::form_urlencoded::Serializer::new(String::new());
    ser.append_pair("kind", kind);
    ser.append_pair("url", target_url);
    ser.append_pair("reason", reason);
    if !issuer.is_empty() {
        ser.append_pair("issuer", issuer);
    }
    if !http_url.is_empty() {
        ser.append_pair("http_url", http_url);
    }
    format!("ferox://blocked?{}", ser.finish())
}

pub fn build_error_url(kind: &str, code: &str, target_url: &str, detail: &str) -> String {
    let mut ser = url::form_urlencoded::Serializer::new(String::new());
    ser.append_pair("kind", kind);
    ser.append_pair("code", code);
    ser.append_pair("url", target_url);
    if !detail.is_empty() {
        ser.append_pair("detail", detail);
    }
    format!("ferox://error?{}", ser.finish())
}

pub fn extract_error_target_url(display_url: &str) -> Option<String> {
    let query = display_url.strip_prefix("ferox://error?")?;
    for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
        if k == "url" {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

pub fn map_browser_internal_scheme(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("edge://")
        .or_else(|| lower.strip_prefix("chrome://"))?;
    let path = rest.split(['?', '#']).next().unwrap_or(rest).trim_matches('/');
    let mapped = match path {
        "" | "newtab" | "home" => "ferox://newtab".to_string(),
        "settings/passwords" | "passwords" | "wallet" | "wallet/passwords" => {
            "ferox://passwords".to_string()
        }
        p if p == "settings" || p.starts_with("settings/") => "ferox://settings".to_string(),
        p if p == "downloads" || p.starts_with("downloads/") => "ferox://downloads".to_string(),
        p if p == "history" || p.starts_with("history/") => "ferox://history".to_string(),
        p if p == "bookmarks"
            || p == "favorites"
            || p.starts_with("bookmarks/")
            || p.starts_with("favorites/") =>
        {
            "ferox://bookmarks".to_string()
        }
        p if p == "extensions" || p.starts_with("extensions/") => "ferox://extensions".to_string(),
        "adblock" => "ferox://adblock".to_string(),
        _ => build_error_url("internal", "ERR_UNSUPPORTED_SCHEME", trimmed, ""),
    };
    Some(mapped)
}

pub fn looks_like_url(input: &str) -> bool {
    if input.contains(' ') {
        return false;
    }
    if input.starts_with("localhost") || input.starts_with("127.0.0.1") {
        return true;
    }
    if let Ok(u) = Url::parse(&format!("https://{}", input)) {
        if let Some(host) = u.host_str() {
            return host.contains('.');
        }
    }
    false
}

fn find_search_engine(engine: &str) -> &'static SearchEngineDef {
    SEARCH_ENGINES
        .iter()
        .find(|e| e.id == engine)
        .unwrap_or(&SEARCH_ENGINES[SEARCH_ENGINES.len() - 1])
}

pub fn search_engine_label(engine: &str) -> &'static str {
    if engine == "custom" {
        return "Custom";
    }
    find_search_engine(engine).label
}

pub fn sanitize_custom_search_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || !trimmed.contains("%s") {
        return None;
    }
    let test_url = trimmed.replace("%s", "test");
    let parsed = Url::parse(&test_url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return None;
    }
    Some(trimmed.to_string())
}

pub fn build_search_url(engine: &str, query: &str) -> String {
    let encoded = url::form_urlencoded::byte_serialize(query.as_bytes()).collect::<String>();
    format!("{}{}", find_search_engine(engine).url_prefix, encoded)
}

pub fn build_search_url_with_custom(engine: &str, custom_url: &str, query: &str) -> String {
    if engine == "custom" {
        if let Some(tpl) = sanitize_custom_search_url(custom_url) {
            let encoded =
                url::form_urlencoded::byte_serialize(query.as_bytes()).collect::<String>();
            return tpl.replace("%s", &encoded);
        }
    }
    build_search_url(engine, query)
}

/// Resolve bang/mention search keywords such as `@yt lofi` or `!gh rust`.
/// Returns `(engine_label, query_text, full_url)`.
pub fn resolve_keyword_search(raw: &str, lang: &str) -> Option<(&'static str, String, String)> {
    let trimmed = raw.trim();
    let split_idx = trimmed.find(char::is_whitespace)?;
    let prefix = &trimmed[..split_idx];
    let query = trimmed[split_idx..].trim();
    if query.is_empty() {
        return None;
    }
    let key = prefix.to_ascii_lowercase();
    let encoded: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
    let (label, url) = match key.as_str() {
        "@g" | "!g" => ("Google", format!("https://www.google.com/search?q={}", encoded)),
        "@yt" | "!yt" => (
            "YouTube",
            format!("https://www.youtube.com/results?search_query={}", encoded),
        ),
        "@gh" | "!gh" => ("GitHub", format!("https://github.com/search?q={}", encoded)),
        "@w" | "!w" => {
            let host = if lang == "vi" {
                "vi.wikipedia.org"
            } else {
                "en.wikipedia.org"
            };
            (
                "Wikipedia",
                format!("https://{}/w/index.php?search={}", host, encoded),
            )
        }
        "@ddg" | "!ddg" => ("DuckDuckGo", format!("https://duckduckgo.com/?q={}", encoded)),
        "@mdn" | "!mdn" => (
            "MDN",
            format!("https://developer.mozilla.org/en-US/search?q={}", encoded),
        ),
        "@r" | "!r" => ("Reddit", format!("https://www.reddit.com/search/?q={}", encoded)),
        "@npm" | "!npm" => ("npm", format!("https://www.npmjs.com/search?q={}", encoded)),
        _ => return None,
    };
    Some((label, query.to_string(), url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_url_never_labels_web_content_still_on_screen() {
        let evil = "https://evil.example/login";
        let bank = "https://bank.example/";
        let newtab = to_real_url("ferox://newtab");
        assert!(!can_show_pending_url(true, evil, "https://bank.example:81/"));
        assert!(!can_show_pending_url(true, "blob:https://evil.example/1", bank));
        // A popup can write into its opener after sending it to about:blank.
        assert!(!can_show_pending_url(true, "about:blank", bank));
        assert!(!can_show_pending_url(true, "", bank));
        assert!(can_show_pending_url(false, "about:blank", bank));
        assert!(can_show_pending_url(true, evil, "ferox://blocked?u=x"));
        assert!(can_show_pending_url(true, &newtab, bank));

        assert!(is_web_content_url(evil) && is_web_content_url("blob:https://evil.example/1"));
        assert!(!is_web_content_url("about:blank") && !is_web_content_url(&newtab));
        assert!(same_url("https://bank.example", bank));
        assert!(!same_url("https://bank.example:81/", bank));
    }

    #[test]
    fn test_resolve_keyword_search() {
        let (lbl, q, url) = resolve_keyword_search("@yt lo fi", "vi").unwrap();
        assert_eq!(lbl, "YouTube");
        assert_eq!(q, "lo fi");
        assert_eq!(url, "https://www.youtube.com/results?search_query=lo+fi");

        let (lbl_w, _, url_w_vi) = resolve_keyword_search("!W rust", "vi").unwrap();
        assert_eq!(lbl_w, "Wikipedia");
        assert!(url_w_vi.starts_with("https://vi.wikipedia.org/w/index.php?search=rust"));

        let (_, _, url_w_en) = resolve_keyword_search("@w rust", "en").unwrap();
        assert!(url_w_en.starts_with("https://en.wikipedia.org/w/index.php?search=rust"));

        assert!(resolve_keyword_search("@yt   ", "en").is_none());
        assert!(resolve_keyword_search("regular query", "en").is_none());
        assert!(resolve_keyword_search("@unknown test", "en").is_none());
    }

    #[test]
    fn test_error_url_and_scheme_mapping() {
        let err = build_error_url("network", "ERR_NAME_NOT_RESOLVED", "https://nope.invalid/a?b=1", "");
        assert!(err.starts_with("ferox://error?"));
        assert_eq!(
            extract_error_target_url(&err).as_deref(),
            Some("https://nope.invalid/a?b=1")
        );
        assert_eq!(extract_error_target_url("ferox://newtab"), None);

        assert_eq!(
            map_browser_internal_scheme("edge://settings"),
            Some("ferox://settings".to_string())
        );
        assert_eq!(
            map_browser_internal_scheme("EDGE://Settings/Passwords"),
            Some("ferox://passwords".to_string())
        );
        assert_eq!(
            map_browser_internal_scheme("chrome://downloads/"),
            Some("ferox://downloads".to_string())
        );
        assert_eq!(
            map_browser_internal_scheme("edge://favorites"),
            Some("ferox://bookmarks".to_string())
        );
        assert_eq!(
            map_browser_internal_scheme("chrome://extensions"),
            Some("ferox://extensions".to_string())
        );
        assert_eq!(
            map_browser_internal_scheme("edge://newtab"),
            Some("ferox://newtab".to_string())
        );
        let unsupported = map_browser_internal_scheme("edge://flags").unwrap();
        assert!(unsupported.starts_with("ferox://error?"));
        assert!(unsupported.contains("ERR_UNSUPPORTED_SCHEME"));

        // Must never intercept chrome-extension:// or normal web URLs
        assert_eq!(
            map_browser_internal_scheme("chrome-extension://abcdefghijklmnop/popup.html"),
            None
        );
        assert_eq!(map_browser_internal_scheme("https://example.com"), None);
        assert_eq!(map_browser_internal_scheme("ferox://settings"), None);
    }

    #[test]
    fn test_custom_search_engine_sanitization_and_building() {
        assert_eq!(
            build_search_url_with_custom("custom", "https://kagi.com/search?q=%s", "rust lang"),
            "https://kagi.com/search?q=rust+lang"
        );
        // Reject unsafe schemes or missing %s -> fall back to Google
        assert!(sanitize_custom_search_url("javascript:alert(%s)").is_none());
        assert!(sanitize_custom_search_url("https://kagi.com/search?q=fixed").is_none());
        assert!(build_search_url_with_custom("custom", "javascript:alert(%s)", "hello")
            .starts_with("https://www.google.com/search?q="));
        assert_eq!(search_engine_label("custom"), "Custom");
    }
}
