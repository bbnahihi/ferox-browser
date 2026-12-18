use std::path::{Path, PathBuf};

const UI_FILES: &[(&str, &str)] = &[
    ("styles.css", include_str!("../ui/styles.css")),
    ("shared.js", include_str!("../ui/shared.js")),
    ("shell.html", include_str!("../ui/shell.html")),
    ("shell.js", include_str!("../ui/shell.js")),
    ("shell_sidebar.js", include_str!("../ui/shell_sidebar.js")),
    ("popup.html", include_str!("../ui/popup.html")),
    ("popup.js", include_str!("../ui/popup.js")),
    ("popup_panels.js", include_str!("../ui/popup_panels.js")),
    ("pages.js", include_str!("../ui/pages.js")),
    ("pages_settings.js", include_str!("../ui/pages_settings.js")),
    ("pages_passwords.js", include_str!("../ui/pages_passwords.js")),
    ("newtab.html", include_str!("../ui/newtab.html")),
    ("adblock.html", include_str!("../ui/adblock.html")),
    ("extensions.html", include_str!("../ui/extensions.html")),
    ("history.html", include_str!("../ui/history.html")),
    ("bookmarks.html", include_str!("../ui/bookmarks.html")),
    ("downloads.html", include_str!("../ui/downloads.html")),
    ("passwords.html", include_str!("../ui/passwords.html")),
    ("settings.html", include_str!("../ui/settings.html")),
    ("blocked.html", include_str!("../ui/blocked.html")),
    ("error.html", include_str!("../ui/error.html")),
];

const STAMP_FILE: &str = ".ferox-ui-stamp";

fn compute_ui_stamp() -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for (name, contents) in UI_FILES {
        for b in name.as_bytes() {
            hash ^= *b as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x100000001b3);
        for b in contents.as_bytes() {
            hash ^= *b as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        hash ^= 0xfe;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("v2-{:016x}-{}", hash, UI_FILES.len())
}

pub fn ensure_ui_dir(data_dir: &Path) -> std::io::Result<PathBuf> {
    let ui_dir = data_dir.join("ui");
    std::fs::create_dir_all(&ui_dir)?;

    let expected_stamp = compute_ui_stamp();
    let stamp_path = ui_dir.join(STAMP_FILE);
    if std::fs::read_to_string(&stamp_path).ok().as_deref() == Some(expected_stamp.as_str())
        && UI_FILES.iter().all(|(name, _)| ui_dir.join(name).exists())
    {
        return Ok(ui_dir);
    }

    for (name, contents) in UI_FILES {
        let dest = ui_dir.join(name);
        let needs_write = match std::fs::read_to_string(&dest) {
            Ok(existing) => existing != *contents,
            Err(_) => true,
        };
        if needs_write {
            std::fs::write(dest, contents)?;
        }
    }
    if let Ok(entries) = std::fs::read_dir(&ui_dir) {
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();
            let is_known = name == STAMP_FILE || UI_FILES.iter().any(|(f, _)| *f == name.as_ref());
            if !is_known {
                let path = entry.path();
                if path.is_dir() {
                    let _ = std::fs::remove_dir_all(path);
                } else {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }
    let _ = std::fs::write(stamp_path, expected_stamp);
    Ok(ui_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ui_dir_stamp_fast_path_and_recovery() {
        let temp_root = std::env::temp_dir().join(format!("ferox_ui_stamp_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_root);

        let ui_dir = ensure_ui_dir(&temp_root).unwrap();
        assert!(ui_dir.join(STAMP_FILE).exists());
        assert!(ui_dir.join("shell.html").exists());

        // Second call hits fast path without error
        let ui_dir2 = ensure_ui_dir(&temp_root).unwrap();
        assert_eq!(ui_dir, ui_dir2);

        // Removing a UI file triggers automatic recovery
        std::fs::remove_file(ui_dir.join("shell.html")).unwrap();
        std::fs::write(ui_dir.join("chrome.html"), "<p>stale</p>").unwrap();
        std::fs::write(ui_dir.join("sidebar.js"), "console.log('stale')").unwrap();
        ensure_ui_dir(&temp_root).unwrap();
        assert!(ui_dir.join("shell.html").exists());
        assert!(!ui_dir.join("chrome.html").exists());
        assert!(!ui_dir.join("sidebar.js").exists());

        let _ = std::fs::remove_dir_all(&temp_root);
    }
}
