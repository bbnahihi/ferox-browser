use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, FillRect, SelectObject, SetTextColor,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER,
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FF_SWISS, FONT_WEIGHT, HDC,
    HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS,
};

use crate::events::EventSender;

pub(super) struct PanelPaintState {
    pub title: String,
    pub url: String,
    pub light_theme: bool,
    pub lang_en: bool,
    pub hover_btn: usize,
    pub tx: EventSender,
    pub hwnd_content: HWND,
    pub btn_menu: RECT,
    pub btn_pin: RECT,
    pub btn_open: RECT,
    pub btn_close: RECT,
}

pub(super) struct GlancePaintState {
    pub title: String,
    pub url: String,
    pub light_theme: bool,
    pub lang_en: bool,
    pub hover_btn: usize,
    pub tx: EventSender,
    pub hwnd_content: HWND,
    pub btn_promote: RECT,
    pub btn_clean: RECT,
    pub btn_close: RECT,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct SplitPaintState {
    pub split_active: bool,
    pub split_x: i32,
    pub splitter_w: i32,
    pub active_is_left: bool,
    pub accent_rgb: u32,
    pub light_theme: bool,
    pub miniplayer_placeholder: bool,
    pub miniplayer_lang_en: bool,
}

impl Default for SplitPaintState {
    fn default() -> Self {
        Self {
            split_active: false,
            split_x: 0,
            splitter_w: 6,
            active_is_left: true,
            accent_rgb: 0x00F6823B,
            light_theme: false,
            miniplayer_placeholder: false,
            miniplayer_lang_en: false,
        }
    }
}

pub(super) struct MiniplayerPaintState {
    pub is_topmost: bool,
    pub is_large: bool,
    pub tx: EventSender,
    pub hwnd_content: HWND,
    pub hwnd_bg: HWND,
}

pub(super) fn parse_hex_colorref(hex: &str) -> u32 {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6 {
        if let Ok(rgb) = u32::from_str_radix(clean, 16) {
            let r = (rgb >> 16) & 0xFF;
            let g = (rgb >> 8) & 0xFF;
            let b = rgb & 0xFF;
            return (b << 16) | (g << 8) | r;
        }
    }
    0x00F6823B
}

pub(super) unsafe fn create_ui_font(scale: f64, pt_size: f64, weight: FONT_WEIGHT) -> HFONT {
    let font_h = -(pt_size * scale).round() as i32;
    CreateFontW(
        font_h,
        0,
        0,
        0,
        weight.0 as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
        w!("Segoe UI"),
    )
}

pub(super) unsafe fn fill_solid_rect(hdc: HDC, rc: &RECT, color: u32) {
    let brush = CreateSolidBrush(COLORREF(color));
    FillRect(hdc, rc, brush);
    let _ = DeleteObject(HGDIOBJ(brush.0));
}

pub(super) unsafe fn draw_header_button(
    hdc: HDC,
    rect: RECT,
    bg: u32,
    fg: u32,
    label: &str,
    font: HFONT,
    left_inset: Option<(i32, i32)>,
) {
    fill_solid_rect(hdc, &rect, bg);
    let _ = SetTextColor(hdc, COLORREF(fg));
    let old = SelectObject(hdc, HGDIOBJ(font.0));
    let mut wtxt: Vec<u16> = label.encode_utf16().collect();
    let (mut tr, flags) = if let Some((pad_l, pad_r)) = left_inset {
        (
            RECT {
                left: rect.left + pad_l,
                top: rect.top,
                right: rect.right - pad_r,
                bottom: rect.bottom,
            },
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        )
    } else {
        (
            rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        )
    };
    let _ = DrawTextW(hdc, &mut wtxt, &mut tr, flags);
    SelectObject(hdc, old);
}

#[inline]
pub(super) fn pt_in_rect(rc: &RECT, x: i32, y: i32) -> bool {
    x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
}

/// Returns the 1-based index of the matching rectangle, or 0 if none hit.
pub(super) fn hit_test_rects(rects: &[&RECT], x: i32, y: i32) -> usize {
    rects
        .iter()
        .position(|rc| pt_in_rect(rc, x, y))
        .map_or(0, |idx| idx + 1)
}
