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

pub fn internal_page_name(display_url: &str) -> Option<String> {
    display_url
        .strip_prefix("ferox://")
        .map(|raw| raw.split('?').next().unwrap_or(raw).trim_matches('/').to_string())
        .filter(|p| !p.is_empty())
}

pub fn build_blocked_url(kind: &str, target_url: &str, reason: &str, issuer: &str) -> String {
    let mut ser = url::form_urlencoded::Serializer::new(String::new());
    ser.append_pair("kind", kind);
    ser.append_pair("url", target_url);
    ser.append_pair("reason", reason);
    if !issuer.is_empty() {
        ser.append_pair("issuer", issuer);
    }
    format!("ferox://blocked?{}", ser.finish())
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
    find_search_engine(engine).label
}

pub fn build_search_url(engine: &str, query: &str) -> String {
    let encoded = url::form_urlencoded::byte_serialize(query.as_bytes()).collect::<String>();
    format!("{}{}", find_search_engine(engine).url_prefix, encoded)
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
}
