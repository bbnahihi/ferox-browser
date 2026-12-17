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
