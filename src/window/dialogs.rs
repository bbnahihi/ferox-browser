use std::path::PathBuf;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Threading::{
    GetCurrentProcess, ProcessPowerThrottling, SetProcessInformation,
    PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    PROCESS_POWER_THROTTLING_STATE,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, FileSaveDialog, IFileOpenDialog, IFileSaveDialog, IShellItem,
    SHCreateItemFromParsingName, ShellExecuteW, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM,
    FOS_OVERWRITEPROMPT, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

pub(super) fn pick_open_file_dialog(
    owner: HWND,
    title: PCWSTR,
    pick_folders: bool,
    filters: &[COMDLG_FILTERSPEC],
) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().ok()?;
        let extra = if pick_folders {
            FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM
        } else {
            FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM
        };
        dialog.SetOptions(opts | extra).ok()?;
        dialog.SetTitle(title).ok()?;
        if !filters.is_empty() {
            let _ = dialog.SetFileTypes(filters);
        }
        if dialog.Show(Some(owner)).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path_str = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const _));
        path_str.map(PathBuf::from)
    }
}

pub(super) fn pick_save_file_dialog(
    owner: HWND,
    title: PCWSTR,
    default_name: PCWSTR,
    default_ext: PCWSTR,
    filters: &[COMDLG_FILTERSPEC],
) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(opts | FOS_OVERWRITEPROMPT | FOS_FORCEFILESYSTEM)
            .ok()?;
        dialog.SetTitle(title).ok()?;
        dialog.SetFileName(default_name).ok()?;
        dialog.SetDefaultExtension(default_ext).ok()?;
        if !filters.is_empty() {
            let _ = dialog.SetFileTypes(filters);
        }
        if dialog.Show(Some(owner)).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path_str = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const _));
        path_str.map(PathBuf::from)
    }
}

pub fn pick_download_save_path(
    owner: Option<HWND>,
    title: &str,
    default_name: &str,
    initial_dir: &str,
) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(opts | FOS_OVERWRITEPROMPT | FOS_FORCEFILESYSTEM)
            .ok()?;
        let title_w = HSTRING::from(title);
        let name_w = HSTRING::from(default_name);
        dialog.SetTitle(PCWSTR(title_w.as_ptr())).ok()?;
        dialog.SetFileName(PCWSTR(name_w.as_ptr())).ok()?;
        if !initial_dir.trim().is_empty() {
            let dir_w = HSTRING::from(initial_dir.trim());
            if let Ok(folder_item) =
                SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(dir_w.as_ptr()), None)
            {
                let _ = dialog.SetDefaultFolder(&folder_item);
            }
        }
        if dialog.Show(owner).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path_str = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const _));
        path_str.map(PathBuf::from)
    }
}

pub fn set_process_eco_qos(enable: bool) {
    unsafe {
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: if enable {
                PROCESS_POWER_THROTTLING_EXECUTION_SPEED
            } else {
                0
            },
        };
        let _ = SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            &state as *const _ as *const std::ffi::c_void,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
    }
}

pub fn copy_text_to_clipboard(hwnd: HWND, text: &str) -> bool {
    let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = utf16.len() * std::mem::size_of::<u16>();
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) else {
            let _ = CloseClipboard();
            return false;
        };
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            let _ = GlobalFree(Some(hmem));
            let _ = CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(utf16.as_ptr(), ptr as *mut u16, utf16.len());
        let _ = GlobalUnlock(hmem);
        let ok = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(hmem.0))).is_ok();
        if !ok {
            let _ = GlobalFree(Some(hmem));
        }
        let _ = CloseClipboard();
        ok
    }
}

pub fn read_text_from_clipboard(hwnd: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return None;
        }
        let mut out = None;
        if let Ok(handle) = GetClipboardData(CF_UNICODETEXT.0 as u32) {
            if !handle.0.is_null() {
                let hmem = HGLOBAL(handle.0);
                let size_bytes = GlobalSize(hmem);
                if size_bytes >= std::mem::size_of::<u16>() {
                    let ptr = GlobalLock(hmem);
                    if !ptr.is_null() {
                        let max_u16 = (size_bytes / std::mem::size_of::<u16>()).min(65_536);
                        let slice = std::slice::from_raw_parts(ptr as *const u16, max_u16);
                        let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                        out = Some(String::from_utf16_lossy(&slice[..len]));
                        let _ = GlobalUnlock(hmem);
                    }
                }
            }
        }
        let _ = CloseClipboard();
        out
    }
}

pub fn clear_clipboard_if_matches(hwnd: HWND, expected: &str) -> bool {
    if expected.is_empty() {
        return false;
    }
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return false;
        }
        let mut matched = false;
        if let Ok(handle) = GetClipboardData(CF_UNICODETEXT.0 as u32) {
            if !handle.0.is_null() {
                let hmem = HGLOBAL(handle.0);
                let size_bytes = GlobalSize(hmem);
                if size_bytes >= std::mem::size_of::<u16>() {
                    let ptr = GlobalLock(hmem);
                    if !ptr.is_null() {
                        let max_u16 = size_bytes / std::mem::size_of::<u16>();
                        let slice = std::slice::from_raw_parts(ptr as *const u16, max_u16);
                        let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                        if String::from_utf16_lossy(&slice[..len]) == expected {
                            matched = true;
                        }
                        let _ = GlobalUnlock(hmem);
                    }
                }
            }
        }
        if matched {
            let _ = EmptyClipboard();
        }
        let _ = CloseClipboard();
        matched
    }
}

pub fn open_shell_path(path: &str) {
    unsafe {
        let wide = HSTRING::from(path);
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

pub fn show_in_explorer(path: &str) {
    unsafe {
        let arg = HSTRING::from(format!("/select,\"{}\"", path));
        ShellExecuteW(
            None,
            w!("open"),
            w!("explorer.exe"),
            PCWSTR(arg.as_ptr()),
            None,
            SW_SHOWNORMAL,
        );
    }
}
