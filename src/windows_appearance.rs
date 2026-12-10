//! Presentation-only Win32 drawing; native child controls own input and accessibility.
use super::{Rect, text, wide};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED, ODT_BUTTON};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DrawIconEx, LoadIconW, SendMessageW, WM_GETFONT};

fn rgb(r: u32, g: u32, b: u32) -> u32 { r | (g << 8) | (b << 16) }

pub(super) fn scaled_rect([left, top, right, bottom]: [i32; 4], dpi: i32) -> RECT {
    RECT { left: left * dpi / 96, top: top * dpi / 96, right: right * dpi / 96, bottom: bottom * dpi / 96 }
}

pub(super) fn rounded(dc: HDC, r: RECT, radius: i32, fill: u32, border: u32) {
    // SAFETY: the HDC belongs to the current paint/draw-item message.
    // Restore selected GDI objects before deleting our temporary objects.
    unsafe {
        let brush = CreateSolidBrush(fill);
        let pen = CreatePen(PS_SOLID, 1, border);
        if brush.is_null() || pen.is_null() {
            if !brush.is_null() { DeleteObject(brush); }
            if !pen.is_null() { DeleteObject(pen); }
            return;
        }
        let old_brush = SelectObject(dc, brush);
        let old_pen = SelectObject(dc, pen);
        RoundRect(dc, r.left, r.top, r.right, r.bottom, radius, radius);
        SelectObject(dc, old_pen);
        SelectObject(dc, old_brush);
        DeleteObject(pen);
        DeleteObject(brush);
    }
}

pub(super) fn paint(hwnd: HWND, dpi: i32, advanced: bool, geometry: Option<(Rect, Rect)>, diagonal: &str) {
    // SAFETY: called only for WM_PAINT on the owning thread; pair BeginPaint/EndPaint.
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        if dc.is_null() { return; }
        let paper = super::windows_theme::color(COLOR_WINDOW);
        let edge = super::windows_theme::color(COLOR_3DFACE);
        FillRect(dc, &ps.rcPaint, super::windows_theme::brush(COLOR_3DFACE));
        let status_y = if advanced { 725 } else { 610 };
        for bounds in [[12, 8, 820, 70], [12, 78, 380, 550], [392, 78, 820, 550],
                       [12, status_y, 820, status_y + 49]] {
            rounded(dc, scaled_rect(bounds, dpi), (16 * dpi / 96).max(1), paper, edge);
        }
        // Use the same embedded multi-resolution icon as Explorer and the title bar.
        // LoadIconW returns a shared handle; never destroy it.
        let icon = LoadIconW(GetModuleHandleW(null()), 1usize as *const u16);
        if !icon.is_null() {
            DrawIconEx(dc, 24 * dpi / 96, 17 * dpi / 96, icon,
                40 * dpi / 96, 40 * dpi / 96, 0, null_mut(), DI_NORMAL);
        }
        if advanced {
            rounded(dc, scaled_rect([12, 610, 820, 714], dpi), (16 * dpi / 96).max(1), paper, edge);
        }
        let slot = scaled_rect([24, 230, 368, 355], dpi);
        FillRect(dc, &slot, super::windows_theme::brush(COLOR_WINDOW));
        if let Some((host, region)) = geometry {
            let max_w = f64::from(slot.right - slot.left - 4);
            let max_h = f64::from(slot.bottom - slot.top - 4);
            if host.width > 0 && host.height > 0 && max_w > 0.0 && max_h > 0.0 {
                let factor = (max_w / f64::from(host.width)).min(max_h / f64::from(host.height));
                let w = (f64::from(host.width) * factor).round() as i32;
                let h = (f64::from(host.height) * factor).round() as i32;
                let x = slot.left + (slot.right - slot.left - w) / 2;
                let y = slot.top + (slot.bottom - slot.top - h) / 2;
                let outer = RECT { left: x, top: y, right: x + w, bottom: y + h };
                let black = rgb(8, 9, 11);
                rounded(dc, outer, (8 * dpi / 96).max(1), black, rgb(55, 55, 60));
                let left = x + (f64::from(region.x - host.x) * factor).round() as i32;
                let top = y + (f64::from(region.y - host.y) * factor).round() as i32;
                let inner = RECT { left, top, right: left + (f64::from(region.width) * factor).round() as i32,
                    bottom: top + (f64::from(region.height) * factor).round() as i32 };
                rounded(dc, inner, 2, black, rgb(0, 220, 233));
                if !diagonal.is_empty() && inner.right - inner.left >= 40 * dpi / 96 && inner.bottom - inner.top >= 24 * dpi / 96 {
                    let font = CreateFontW(-(18 * dpi / 96), 0, 0, 0, 500, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr());
                    let old_font = if font.is_null() { null_mut() } else { SelectObject(dc, font) };
                    let old_mode = SetBkMode(dc, TRANSPARENT as i32);
                    let old_color = SetTextColor(dc, rgb(238, 238, 238));
                    let value = wide(diagonal);
                    let mut bounds = inner;
                    DrawTextW(dc, value.as_ptr(), (value.len() - 1) as i32, &mut bounds, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                    SetTextColor(dc, old_color);
                    SetBkMode(dc, old_mode);
                    if !old_font.is_null() { SelectObject(dc, old_font); }
                    if !font.is_null() { DeleteObject(font); }
                }
            }
        }
        EndPaint(hwnd, &ps);
    }
}

pub(super) fn draw_button(lparam: LPARAM, primary_id: usize, switches: [usize; 2]) -> bool {
    if lparam == 0 { return false; }
    // SAFETY: WM_DRAWITEM provides a valid DRAWITEMSTRUCT for this call.
    unsafe {
        let item = &*(lparam as *const DRAWITEMSTRUCT);
        if item.CtlType != ODT_BUTTON { return false; }
        let dc = item.hDC;
        let r = item.rcItem;
        let pressed = item.itemState & ODS_SELECTED != 0;
        let disabled = item.itemState & ODS_DISABLED != 0;
        let focused = item.itemState & ODS_FOCUS != 0;
        let label = text(item.hwndItem);
        let primary = item.CtlID as usize == primary_id && label.starts_with("Enable");
        let is_switch = switches.contains(&(item.CtlID as usize));
        let paper = super::windows_theme::color(COLOR_WINDOW);
        let ink = super::windows_theme::color(COLOR_WINDOWTEXT);
        let edge = super::windows_theme::color(COLOR_3DSHADOW);
        let highlight = super::windows_theme::color(COLOR_HIGHLIGHT);
        let highlight_text = super::windows_theme::color(COLOR_HIGHLIGHTTEXT);
        let (fill, border, foreground) = if disabled {
            (super::windows_theme::color(COLOR_3DFACE), edge, super::windows_theme::color(COLOR_GRAYTEXT))
        } else if primary || pressed {
            (highlight, highlight, highlight_text)
        } else {
            (paper, edge, ink)
        };
        FillRect(dc, &r, super::windows_theme::brush(COLOR_WINDOW));
        let radius = ((r.bottom - r.top) / 3).max(4);
        if !is_switch { rounded(dc, r, radius, fill, border); }
        let old_bk = SetBkMode(dc, TRANSPARENT as i32);
        let old_color = SetTextColor(dc, if is_switch { if disabled { super::windows_theme::color(COLOR_GRAYTEXT) } else { ink } } else { foreground });
        let font = SendMessageW(item.hwndItem, WM_GETFONT, 0, 0);
        let old_font = if font == 0 { null_mut() } else { SelectObject(dc, font as _) };
        let mut bounds = r;
        bounds.left += 4;
        bounds.right -= 4;
        if is_switch {
            // Derive visual state from the authoritative accessible button label.
            let on = label.ends_with(": On");
            let h = r.bottom - r.top;
            let track_h = (h * 2 / 3).max(12);
            let track_w = track_h * 18 / 10;
            let right = r.right - 4;
            let top = r.top + (h - track_h) / 2;
            let track = RECT { left: right - track_w, top, right, bottom: top + track_h };
            let track_color = if disabled { super::windows_theme::color(COLOR_3DFACE) }
                else if on { highlight } else { super::windows_theme::color(COLOR_3DSHADOW) };
            rounded(dc, track, track_h, track_color, track_color);
            let inset = (track_h / 8).max(2);
            let knob = (track_h - inset * 2).max(1);
            let knob_x = if on { right - inset - knob } else { track.left + inset };
            let thumb = RECT { left: knob_x, top: top + inset, right: knob_x + knob, bottom: top + inset + knob };
            let thumb_color = if on && !disabled { highlight_text } else { paper };
            rounded(dc, thumb, knob, thumb_color, thumb_color);
            bounds.left += 4;
            bounds.right = track.left - 10;
            let display = wide(&label);
            DrawTextW(dc, display.as_ptr(), (display.len() - 1) as i32, &mut bounds,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
        } else {
            let label = wide(&label);
            DrawTextW(dc, label.as_ptr(), (label.len() - 1) as i32, &mut bounds,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
        }
        if !old_font.is_null() { SelectObject(dc, old_font); }
        SetBkMode(dc, old_bk);
        SetTextColor(dc, old_color);
        if focused {
            let focus = RECT { left: r.left + 4, top: r.top + 4, right: r.right - 4, bottom: r.bottom - 4 };
            DrawFocusRect(dc, &focus);
        }
        true
    }
}
