use std::collections::BTreeMap;

use serde_json::Value;

use crate::ipc::BookmarkItem;
use crate::util::{is_http_url, DEFAULT_BOOKMARK_FOLDER, OTHER_BOOKMARKS_FOLDER};

const MAX_BOOKMARK_DEPTH: usize = 64;

fn collect_chromium_node(
    node: &Value,
    folder: &str,
    depth: usize,
    out: &mut Vec<(String, String, String)>,
) {
    if depth > MAX_BOOKMARK_DEPTH {
        return;
    }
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
            collect_chromium_node(child, next_folder, depth + 1, out);
        }
    }
}

pub fn parse_chromium_bookmarks_json(raw: &str) -> Result<Vec<(String, String, String)>, String> {
    let root: Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid bookmarks JSON: {}", e))?;
    let mut out = Vec::new();
    let Some(roots) = root.get("roots").and_then(|v| v.as_object()) else {
        return Ok(out);
    };
    for (root_key, root_val) in roots {
        let default_folder = match root_key.as_str() {
            "bookmark_bar" => DEFAULT_BOOKMARK_FOLDER,
            "other" => OTHER_BOOKMARKS_FOLDER,
            "synced" => "Synced",
            _ => "Imported",
        };
        collect_chromium_node(root_val, default_folder, 0, &mut out);
    }
    Ok(out)
}

fn decode_html_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(semi_rel) = s[i + 1..].find(';') {
                if semi_rel > 0 && semi_rel <= 12 {
                    let entity = &s[i + 1..i + 1 + semi_rel];
                    let decoded: Option<char> = match entity {
                        "amp" => Some('&'),
                        "lt" => Some('<'),
                        "gt" => Some('>'),
                        "quot" => Some('"'),
                        "apos" => Some('\''),
                        "nbsp" => Some(' '),
                        _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                            u32::from_str_radix(&entity[2..], 16)
                                .ok()
                                .and_then(char::from_u32)
                        }
                        _ if entity.starts_with('#') => entity[1..]
                            .parse::<u32>()
                            .ok()
                            .and_then(char::from_u32),
                        _ => None,
                    };
                    if let Some(ch) = decoded {
                        out.push(ch);
                        i += semi_rel + 2;
                        continue;
                    }
                }
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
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
    let mut search_from = 0usize;
    let idx = loop {
        let rel = lower[search_from..].find(&needle)?;
        let pos = search_from + rel;
        let boundary_ok = pos == 0
            || lower.as_bytes()[pos - 1].is_ascii_whitespace()
            || lower.as_bytes()[pos - 1] == b'/';
        if boundary_ok {
            break pos;
        }
        search_from = pos + needle.len();
    };
    let after = tag_body[idx + needle.len()..].trim_start();
    let quote = after.chars().next()?;
    if quote == '"' || quote == '\'' {
        let rest = &after[quote.len_utf8()..];
        let end = rest.find(quote)?;
        Some(decode_html_entities(&rest[..end]))
    } else {
        let end = after
            .find(|c: char| c.is_whitespace() || c == '>')
            .unwrap_or(after.len());
        Some(decode_html_entities(&after[..end]))
    }
}

pub fn parse_netscape_bookmarks_html(raw: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut folder_stack: Vec<String> = Vec::new();
    let mut dl_pushed: Vec<bool> = Vec::new();
    let mut pending_folder: Option<String> = None;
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

        let tag_name: &str = trimmed_lower
            .split(|c: char| c.is_ascii_whitespace() || c == '/')
            .next()
            .unwrap_or("");

        if trimmed_lower.starts_with("/dl") {
            if dl_pushed.pop() == Some(true) {
                folder_stack.pop();
            }
            pending_folder = None;
            cursor = tag_end + 1;
            continue;
        }

        if tag_name == "dl" {
            if let Some(f) = pending_folder.take() {
                folder_stack.push(f);
                dl_pushed.push(true);
            } else {
                dl_pushed.push(false);
            }
            cursor = tag_end + 1;
            continue;
        }

        if tag_name == "h3" {
            if let Some(close_rel) = lower[tag_end + 1..].find("</h3>") {
                let text = decode_html_entities(raw[tag_end + 1..tag_end + 1 + close_rel].trim());
                if !text.is_empty() {
                    pending_folder = Some(text);
                }
                cursor = tag_end + 1 + close_rel + 5;
                continue;
            }
        } else if tag_name == "a" && trimmed_lower.len() > 1 {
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
                        let current_folder = folder_stack
                            .last()
                            .or(pending_folder.as_ref())
                            .map(|s| s.as_str())
                            .unwrap_or(DEFAULT_BOOKMARK_FOLDER);
                        out.push((title, href_trimmed.to_string(), current_folder.to_string()));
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
