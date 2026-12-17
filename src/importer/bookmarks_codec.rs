use std::collections::BTreeMap;

use serde_json::Value;

use crate::ipc::BookmarkItem;
use crate::util::{is_http_url, DEFAULT_BOOKMARK_FOLDER, OTHER_BOOKMARKS_FOLDER};

fn collect_chromium_node(node: &Value, folder: &str, out: &mut Vec<(String, String, String)>) {
    let node_type = node.get("type").and_then(|v| v.as_str()).unwrap_or("");
    if node_type == "url" {
        let url = node.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
        if is_http_url(url) {
            let title = node
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(url)
                .trim();
            out.push((
                if title.is_empty() { url.to_string() } else { title.to_string() },
                url.to_string(),
                folder.to_string(),
            ));
        }
        return;
    }

    if let Some(children) = node.get("children").and_then(|v| v.as_array()) {
        let name = node.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
        let next_folder = if name.is_empty() { folder } else { name };
        for child in children {
            collect_chromium_node(child, next_folder, out);
        }
    }
}

pub fn parse_chromium_bookmarks_json(raw: &str) -> Result<Vec<(String, String, String)>, String> {
    let root: Value =
        serde_json::from_str(raw).map_err(|e| format!("JSON dấu trang không hợp lệ: {}", e))?;
    let mut out = Vec::new();
    let Some(roots) = root.get("roots").and_then(|v| v.as_object()) else {
        return Ok(out);
    };
    for (root_key, root_val) in roots {
        let default_folder = match root_key.as_str() {
            "bookmark_bar" => DEFAULT_BOOKMARK_FOLDER,
            "other" => OTHER_BOOKMARKS_FOLDER,
            "synced" => "Đồng bộ",
            _ => "Đã nhập",
        };
        collect_chromium_node(root_val, default_folder, &mut out);
    }
    Ok(out)
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn extract_attr_ci(tag_body: &str, attr_name: &str) -> Option<String> {
    let lower = tag_body.to_ascii_lowercase();
    let needle = format!("{}=", attr_name.to_ascii_lowercase());
    let idx = lower.find(&needle)?;
    let after = tag_body[idx + needle.len()..].trim_start();
    let quote = after.chars().next()?;
    if quote == '"' || quote == '\'' {
        let rest = &after[quote.len_utf8()..];
        let end = rest.find(quote)?;
        Some(decode_html_entities(&rest[..end]))
    } else {
        let end = after.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(after.len());
        Some(decode_html_entities(&after[..end]))
    }
}

pub fn parse_netscape_bookmarks_html(raw: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut current_folder = DEFAULT_BOOKMARK_FOLDER.to_string();
    let mut cursor = 0usize;
    let lower = raw.to_ascii_lowercase();

    while cursor < raw.len() {
        let Some(rel_lt) = raw[cursor..].find('<') else {
            break;
        };
        let tag_start = cursor + rel_lt;
        let Some(rel_gt) = raw[tag_start..].find('>') else {
            break;
        };
        let tag_end = tag_start + rel_gt;
        let tag_inner = &raw[tag_start + 1..tag_end];
        let tag_inner_lower = &lower[tag_start + 1..tag_end];
        let trimmed_lower = tag_inner_lower.trim_start();

        if trimmed_lower.starts_with("h3") {
            if let Some(close_rel) = lower[tag_end + 1..].find("</h3>") {
                let text = decode_html_entities(raw[tag_end + 1..tag_end + 1 + close_rel].trim());
                if !text.is_empty() {
                    current_folder = text;
                }
                cursor = tag_end + 1 + close_rel + 5;
                continue;
            }
        } else if trimmed_lower.starts_with("a ") || trimmed_lower.starts_with("a\t") {
            if let Some(href) = extract_attr_ci(tag_inner, "href") {
                if let Some(close_rel) = lower[tag_end + 1..].find("</a>") {
                    let href_trimmed = href.trim();
                    if is_http_url(href_trimmed) {
                        let title_raw =
                            decode_html_entities(raw[tag_end + 1..tag_end + 1 + close_rel].trim());
                        let title = if title_raw.is_empty() {
                            href_trimmed.to_string()
                        } else {
                            title_raw
                        };
                        out.push((title, href_trimmed.to_string(), current_folder.clone()));
                    }
                    cursor = tag_end + 1 + close_rel + 4;
                    continue;
                }
            }
        }
        cursor = tag_end + 1;
    }
    out
}

pub fn export_netscape_bookmarks_html(items: &[BookmarkItem]) -> String {
    let mut grouped: BTreeMap<&str, Vec<&BookmarkItem>> = BTreeMap::new();
    for item in items {
        let folder = if item.folder.trim().is_empty() {
            DEFAULT_BOOKMARK_FOLDER
        } else {
            item.folder.as_str()
        };
        grouped.entry(folder).or_default().push(item);
    }

    let mut html = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n\
         <META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
         <TITLE>Ferox Bookmarks</TITLE>\n\
         <H1>Ferox Bookmarks</H1>\n\
         <DL><p>\n",
    );
    for (folder, entries) in grouped {
        html.push_str(&format!("    <DT><H3>{}</H3>\n    <DL><p>\n", escape_html(folder)));
        for bm in entries {
            html.push_str(&format!(
                "        <DT><A HREF=\"{}\" ADD_DATE=\"{}\">{}</A>\n",
                escape_html(&bm.url),
                bm.created_at.max(0),
                escape_html(&bm.title)
            ));
        }
        html.push_str("    </DL><p>\n");
    }
    html.push_str("</DL><p>\n");
    html
}
