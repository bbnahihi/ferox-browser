use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, GetWindowRect, IsWindow,
    LoadCursorW, RegisterClassExW, SetWindowLongPtrW, SetWindowTextW, ShowWindow, CREATESTRUCTW,
    CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, IDC_ARROW, SW_SHOW, WM_CLOSE, WM_DESTROY, WM_NCCREATE,
    WM_SIZE, WNDCLASSEXW, WS_CLIPCHILDREN, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};

use crate::events::{AppEvent, EventSender};

const AUTH_POPUP_CLASS: PCWSTR = w!("FeroxAuthPopupWindow");

struct AuthPopupState {
    popup_id: u64,
    tx: EventSender,
}

struct CreatePayload {
    state: Option<Box<AuthPopupState>>,
}

fn ensure_auth_popup_class() {
    static REGISTERED: std::sync::Once = std::sync::Once::new();
    REGISTERED.call_once(|| unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(auth_popup_wnd_proc),
            hInstance: hinstance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: AUTH_POPUP_CLASS,
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc);
    });
}

unsafe extern "system" fn auth_popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        if !cs.lpCreateParams.is_null() {
            let payload = &mut *(cs.lpCreateParams as *mut CreatePayload);
            if let Some(boxed) = payload.state.take() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(boxed) as isize);
            }
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AuthPopupState;
    match msg {
        WM_SIZE => {
            if !ptr.is_null() {
                let st = &*ptr;
                let w = (lparam.0 & 0xFFFF) as i16 as i32;
                let h = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if w > 0 && h > 0 {
                    st.tx.emit(AppEvent::AuthPopupResized {
                        popup_id: st.popup_id,
                        width: w,
                        height: h,
                    });
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            if !ptr.is_null() {
                let st = Box::from_raw(ptr);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                st.tx.emit(AppEvent::AuthPopupClosed {
                    popup_id: st.popup_id,
                });
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn create_auth_popup_hwnd(
    owner: HWND,
    popup_id: u64,
    width_css: Option<i32>,
    height_css: Option<i32>,
    title: &str,
    tx: EventSender,
) -> Option<HWND> {
    ensure_auth_popup_class();
    unsafe {
        let dpi = GetDpiForWindow(owner);
        let scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
        let w = (width_css.unwrap_or(520).clamp(380, 1280) as f64 * scale).round() as i32;
        let h = (height_css.unwrap_or(680).clamp(340, 920) as f64 * scale).round() as i32;

        let mut owner_rc = RECT::default();
        let (x, y) = if GetWindowRect(owner, &mut owner_rc).is_ok() {
            let ox = owner_rc.left + ((owner_rc.right - owner_rc.left) - w) / 2;
            let oy = owner_rc.top + ((owner_rc.bottom - owner_rc.top) - h) / 2;
            (ox.max(0), oy.max(0))
        } else {
            (120, 80)
        };

        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        // Ownership transfers into GWLP_USERDATA inside WM_NCCREATE; if WM_NCCREATE never runs,
        // `payload` drops normally here with zero risk of double-free or leak.
        let mut payload = CreatePayload {
            state: Some(Box::new(AuthPopupState { popup_id, tx })),
        };
        let title_w = HSTRING::from(title);

        let hwnd = CreateWindowExW(
            Default::default(),
            AUTH_POPUP_CLASS,
            PCWSTR(title_w.as_ptr()),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN | WS_VISIBLE,
            x,
            y,
            w,
            h,
            Some(owner),
            None,
            Some(hinstance.into()),
            Some(&mut payload as *mut CreatePayload as *const _),
        );
        match hwnd {
            Ok(h) if !h.0.is_null() => {
                let _ = ShowWindow(h, SW_SHOW);
                Some(h)
            }
            _ => None,
        }
    }
}

pub fn set_auth_popup_title(hwnd: HWND, title: &str) {
    unsafe {
        if IsWindow(Some(hwnd)).as_bool() {
            let w = HSTRING::from(title);
            let _ = SetWindowTextW(hwnd, PCWSTR(w.as_ptr()));
        }
    }
}

pub fn destroy_auth_popup_hwnd(hwnd: HWND) {
    unsafe {
        if IsWindow(Some(hwnd)).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
    }
}
