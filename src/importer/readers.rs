use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::{params, Connection};

use crate::util::{DEFAULT_BOOKMARK_FOLDER, OTHER_BOOKMARKS_FOLDER};

const WEBKIT_EPOCH_OFFSET_USEC: i64 = 11_644_473_600_000_000;

struct TempSqliteCopy {
    dir: PathBuf,
    db_path: PathBuf,
}

impl TempSqliteCopy {
    fn from_source(src: &Path) -> Result<Self, String> {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "ferox_import_{}_{}",
            std::process::id(),
            seq
        ));
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Không tạo được thư mục tạm: {}", e))?;

        let file_name = src
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("data.sqlite");
        let db_path = dir.join(file_name);
        if let Err(err) = std::fs::copy(src, &db_path) {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(format!("Không sao chép được dữ liệu nguồn: {}", err));
        }

        if let Some(parent) = src.parent() {
            for suffix in ["-wal", "-shm"] {
                let side_name = format!("{}{}", file_name, suffix);
                let side_src = parent.join(&side_name);
                if side_src.is_file() {
                    let _ = std::fs::copy(&side_src, dir.join(&side_name));
                }
            }
        }

        Ok(Self { dir, db_path })
    }
}

impl Drop for TempSqliteCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub(super) fn read_chromium_history(
    history_path: &Path,
    limit: usize,
) -> Result<Vec<(String, String, i64, i64)>, String> {
    let copy = TempSqliteCopy::from_source(history_path)?;
    let conn = Connection::open(&copy.db_path)
        .map_err(|e| format!("Không mở được CSDL lịch sử Chromium: {}", e))?;
    let sql = format!(
        "SELECT COALESCE(NULLIF(TRIM(title), ''), url),
                url,
                CASE WHEN visit_count > 0 THEN visit_count ELSE 1 END,
                CASE WHEN last_visit_time > {offset}
                     THEN (last_visit_time - {offset}) / 1000000
                     ELSE 0 END
         FROM urls
         WHERE (url LIKE 'http://%' OR url LIKE 'https://%') AND hidden = 0
         ORDER BY last_visit_time DESC
         LIMIT ?1",
        offset = WEBKIT_EPOCH_OFFSET_USEC
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("Lỗi truy vấn lịch sử Chromium: {}", e))?;
    let rows = stmt
        .query_map(params![limit as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })
        .map_err(|e| format!("Không đọc được lịch sử Chromium: {}", e))?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

fn normalize_gecko_folder(raw_title: &str, raw_guid: &str) -> String {
    match raw_guid.trim() {
        "toolbar_____" => return DEFAULT_BOOKMARK_FOLDER.to_string(),
        "menu________" => return "Bookmarks Menu".to_string(),
        "unfiled_____" => return OTHER_BOOKMARKS_FOLDER.to_string(),
        "mobile______" => return "Mobile".to_string(),
        _ => {}
    }
    match raw_title.trim() {
        "" | "menu" => "Bookmarks Menu".to_string(),
        "toolbar" => DEFAULT_BOOKMARK_FOLDER.to_string(),
        "unfiled" => OTHER_BOOKMARKS_FOLDER.to_string(),
        "mobile" => "Mobile".to_string(),
        other => other.to_string(),
    }
}

fn moz_bookmarks_has_guid(conn: &Connection) -> bool {
    let Ok(mut stmt) = conn.prepare("PRAGMA table_info(moz_bookmarks)") else {
        return false;
    };
    let res = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map(|rows| rows.flatten().any(|col| col.eq_ignore_ascii_case("guid")));
    res.unwrap_or(false)
}

fn query_gecko_bookmarks(conn: &Connection) -> Result<Vec<(String, String, String)>, String> {
    let sql = if moz_bookmarks_has_guid(conn) {
        "SELECT COALESCE(NULLIF(TRIM(b.title), ''), NULLIF(TRIM(p.title), ''), p.url),
                p.url,
                COALESCE(parent.title, ''),
                COALESCE(parent.guid, '')
         FROM moz_bookmarks b
         JOIN moz_places p ON b.fk = p.id
         LEFT JOIN moz_bookmarks parent ON b.parent = parent.id
         WHERE b.type = 1
           AND (p.url LIKE 'http://%' OR p.url LIKE 'https://%')
         ORDER BY b.id ASC"
    } else {
        "SELECT COALESCE(NULLIF(TRIM(b.title), ''), NULLIF(TRIM(p.title), ''), p.url),
                p.url,
                COALESCE(parent.title, ''),
                ''
         FROM moz_bookmarks b
         JOIN moz_places p ON b.fk = p.id
         LEFT JOIN moz_bookmarks parent ON b.parent = parent.id
         WHERE b.type = 1
           AND (p.url LIKE 'http://%' OR p.url LIKE 'https://%')
         ORDER BY b.id ASC"
    };
    let mut stmt = conn
        .prepare(sql)
        .map_err(|e| format!("Failed to query Firefox/Zen bookmarks: {}", e))?;
    let rows = stmt
        .query_map([], |row| {
            let title: String = row.get(0)?;
            let url: String = row.get(1)?;
            let raw_folder: String = row.get(2)?;
            let raw_guid: String = row.get(3)?;
            Ok((title, url, normalize_gecko_folder(&raw_folder, &raw_guid)))
        })
        .map_err(|e| format!("Failed to read Firefox/Zen bookmarks: {}", e))?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

fn query_gecko_history(
    conn: &Connection,
    limit: usize,
) -> Result<Vec<(String, String, i64, i64)>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT COALESCE(NULLIF(TRIM(title), ''), url),
                    url,
                    CASE WHEN visit_count > 0 THEN visit_count ELSE 1 END,
                    COALESCE(last_visit_date / 1000000, 0)
             FROM moz_places
             WHERE (url LIKE 'http://%' OR url LIKE 'https://%')
               AND visit_count > 0
               AND hidden = 0
             ORDER BY last_visit_date DESC
             LIMIT ?1",
        )
        .map_err(|e| format!("Lỗi truy vấn lịch sử Firefox/Zen: {}", e))?;
    let rows = stmt
        .query_map(params![limit as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })
        .map_err(|e| format!("Không đọc được lịch sử Firefox/Zen: {}", e))?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

#[allow(clippy::type_complexity)]
pub(super) fn read_gecko_places(
    places_path: &Path,
    want_bookmarks: bool,
    want_history: bool,
    history_limit: usize,
) -> Result<(Vec<(String, String, String)>, Vec<(String, String, i64, i64)>), String> {
    let copy = TempSqliteCopy::from_source(places_path)?;
    let conn = Connection::open(&copy.db_path)
        .map_err(|e| format!("Không mở được places.sqlite: {}", e))?;
    let bookmarks = if want_bookmarks {
        query_gecko_bookmarks(&conn)?
    } else {
        Vec::new()
    };
    let history = if want_history {
        query_gecko_history(&conn, history_limit)?
    } else {
        Vec::new()
    };
    Ok((bookmarks, history))
}

#[cfg(test)]
pub(super) fn read_gecko_bookmarks(places_path: &Path) -> Result<Vec<(String, String, String)>, String> {
    Ok(read_gecko_places(places_path, true, false, 0)?.0)
}

#[cfg(test)]
pub(super) fn read_gecko_history(
    places_path: &Path,
    limit: usize,
) -> Result<Vec<(String, String, i64, i64)>, String> {
    Ok(read_gecko_places(places_path, false, true, limit)?.1)
}
