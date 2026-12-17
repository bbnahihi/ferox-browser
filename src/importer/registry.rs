#[derive(Debug, Clone)]
pub(super) struct RegistryBrowserEntry {
    pub(super) key_name: String,
    pub(super) display_name: String,
    pub(super) exe_path: Option<String>,
}

pub(super) fn expand_env_vars(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        if let Some(end) = after_start.find('%') {
            let var_name = &after_start[..end];
            if !var_name.is_empty() {
                let resolved = std::env::var(var_name).ok().or_else(|| {
                    std::env::vars()
                        .find(|(k, _)| k.eq_ignore_ascii_case(var_name))
                        .map(|(_, v)| v)
                });
                if let Some(val) = resolved {
                    out.push_str(&val);
                    rest = &after_start[end + 1..];
                    continue;
                }
            }
            out.push('%');
            rest = after_start;
        } else {
            out.push('%');
            rest = after_start;
        }
    }
    out.push_str(rest);
    out
}

pub(super) fn parse_command_exe_path(raw_cmd: &str) -> Option<String> {
    let trimmed = raw_cmd.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = if let Some(stripped) = trimmed.strip_prefix('"') {
        let end = stripped.find('"')?;
        stripped[..end].trim()
    } else {
        let lower = trimmed.to_ascii_lowercase();
        if let Some(exe_idx) = lower.find(".exe") {
            let after = exe_idx + 4;
            trimmed[..after].trim()
        } else {
            trimmed.split_whitespace().next()?
        }
    };
    let expanded = expand_env_vars(candidate).trim().to_string();
    if expanded.is_empty() {
        None
    } else {
        Some(expanded)
    }
}

pub(super) fn is_ferox_entry(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    lower == "ferox" || lower == "feroxbrowser" || lower.contains("feroxbrowser")
}

pub(super) fn should_skip_browser_name(key_or_name: &str) -> bool {
    let lower = key_or_name.trim().to_ascii_lowercase();
    lower.is_empty()
        || is_ferox_entry(&lower)
        || lower == "ferox browser"
        || lower == "iexplore.exe"
        || lower == "internet explorer"
}

#[cfg(windows)]
mod win_reg {
    use super::{expand_env_vars, parse_command_exe_path, should_skip_browser_name, RegistryBrowserEntry};
    use windows::core::{HSTRING, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    };

    struct RegKeyGuard(HKEY);

    impl Drop for RegKeyGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }

    fn open_key(root: HKEY, subkey: &str) -> Option<RegKeyGuard> {
        let subkey_w = HSTRING::from(subkey);
        let mut hkey = HKEY::default();
        let err = unsafe {
            RegOpenKeyExW(
                root,
                PCWSTR(subkey_w.as_ptr()),
                None,
                KEY_READ,
                &mut hkey,
            )
        };
        if err == ERROR_SUCCESS {
            Some(RegKeyGuard(hkey))
        } else {
            None
        }
    }

    fn read_reg_string(hkey: HKEY, value_name: Option<&str>) -> Option<String> {
        let name_w = value_name.map(HSTRING::from);
        let name_ptr = match name_w.as_ref() {
            Some(h) => PCWSTR(h.as_ptr()),
            None => PCWSTR::null(),
        };
        let mut val_type = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        let query_err = unsafe {
            RegQueryValueExW(hkey, name_ptr, None, Some(&mut val_type), None, Some(&mut size))
        };
        if query_err != ERROR_SUCCESS || size == 0 {
            return None;
        }
        let mut raw_bytes = vec![0u8; size as usize + 2];
        let mut actual_size = raw_bytes.len() as u32;
        let read_err = unsafe {
            RegQueryValueExW(
                hkey,
                name_ptr,
                None,
                Some(&mut val_type),
                Some(raw_bytes.as_mut_ptr()),
                Some(&mut actual_size),
            )
        };
        if read_err != ERROR_SUCCESS {
            return None;
        }
        if val_type != REG_SZ && val_type != REG_EXPAND_SZ {
            return None;
        }
        let u16_len = (actual_size as usize) / 2;
        let mut units = Vec::with_capacity(u16_len);
        for chunk in raw_bytes[..u16_len * 2].as_chunks::<2>().0 {
            units.push(u16::from_le_bytes([chunk[0], chunk[1]]));
        }
        while units.last() == Some(&0) {
            units.pop();
        }
        let decoded = String::from_utf16_lossy(&units).trim().to_string();
        if decoded.is_empty() {
            None
        } else if val_type == REG_EXPAND_SZ {
            Some(expand_env_vars(&decoded))
        } else {
            Some(decoded)
        }
    }

    fn enum_subkeys(hkey: HKEY) -> Vec<String> {
        let mut out = Vec::new();
        let mut idx = 0u32;
        loop {
            let mut buf = [0u16; 260];
            let mut len = buf.len() as u32;
            let err = unsafe {
                RegEnumKeyExW(
                    hkey,
                    idx,
                    Some(PWSTR(buf.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if err == ERROR_NO_MORE_ITEMS {
                break;
            }
            if err == ERROR_SUCCESS && len > 0 {
                out.push(String::from_utf16_lossy(&buf[..len as usize]));
            }
            idx += 1;
        }
        out
    }

    pub(in crate::importer) fn read_registry_browsers() -> Vec<RegistryBrowserEntry> {
        let hives = [
            (HKEY_CURRENT_USER, r"SOFTWARE\Clients\StartMenuInternet"),
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\Clients\StartMenuInternet"),
            (
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\WOW6432Node\Clients\StartMenuInternet",
            ),
        ];

        let mut results = Vec::new();
        let mut seen = std::collections::HashSet::new();

        for (root_hive, base_path) in hives {
            let Some(base_guard) = open_key(root_hive, base_path) else {
                continue;
            };
            for sub in enum_subkeys(base_guard.0) {
                if should_skip_browser_name(&sub) {
                    continue;
                }
                let entry_path = format!(r"{}\{}", base_path, sub);
                let Some(entry_guard) = open_key(root_hive, &entry_path) else {
                    continue;
                };
                let caps_name = open_key(root_hive, &format!(r"{}\Capabilities", entry_path))
                    .and_then(|g| read_reg_string(g.0, Some("ApplicationName")));
                let default_name = read_reg_string(entry_guard.0, None);
                let display_name = default_name
                    .or(caps_name)
                    .unwrap_or_else(|| sub.clone());

                if should_skip_browser_name(&display_name) {
                    continue;
                }

                let exe_path = open_key(root_hive, &format!(r"{}\shell\open\command", entry_path))
                    .and_then(|g| read_reg_string(g.0, None))
                    .and_then(|cmd| parse_command_exe_path(&cmd));

                let dedup_key = exe_path
                    .as_ref()
                    .map(|p| p.to_ascii_lowercase())
                    .unwrap_or_else(|| display_name.to_ascii_lowercase());
                if !seen.insert(dedup_key) {
                    continue;
                }

                results.push(RegistryBrowserEntry {
                    key_name: sub,
                    display_name,
                    exe_path,
                });
            }
        }
        results
    }
}

#[cfg(not(windows))]
mod win_reg {
    use super::RegistryBrowserEntry;

    pub(in crate::importer) fn read_registry_browsers() -> Vec<RegistryBrowserEntry> {
        Vec::new()
    }
}

pub(super) fn read_registry_browsers() -> Vec<RegistryBrowserEntry> {
    win_reg::read_registry_browsers()
}
