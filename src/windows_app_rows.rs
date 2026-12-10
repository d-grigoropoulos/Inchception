//! Local presentation metadata for the native owner-drawn window list.
//! Never uses executable names or icons to authorize window operations.
use super::{WindowChoice, wide};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::ptr::null_mut;
use std::rc::Rc;
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED, ODT_LISTBOX};
use windows_sys::Win32::UI::Shell::ExtractIconExW;
use windows_sys::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, HICON, IDI_APPLICATION, LoadIconW, SendMessageW, WM_GETFONT};

struct AppVisual {
    name: String,
    icon: HICON,
}
impl Drop for AppVisual {
    fn drop(&mut self) {
        if !self.icon.is_null() {
            // SAFETY: only icons owned by ExtractIconExW are stored here.
            unsafe { DestroyIcon(self.icon) };
        }
    }
}

struct Row {
    identity: (HWND, u32, u32),
    app: Rc<AppVisual>,
    title: String,
    state: &'static str,
}

thread_local! {
    static ROWS: RefCell<Vec<Row>> = const { RefCell::new(Vec::new()) };
}

fn visual_for(pid: u32) -> AppVisual {
    // SAFETY: limited-query handle only, valid writable UTF-16 buffer, closed on every path.
    let path = unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() { None } else {
            let mut buffer = vec![0u16; 32768];
            let mut len = buffer.len() as u32;
            let ok = QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut len);
            CloseHandle(handle);
            if ok != 0 && len as usize <= buffer.len() {
                Some(String::from_utf16_lossy(&buffer[..len as usize]))
            } else { None }
        }
    };
    let stem = path.as_deref().and_then(|value| Path::new(value).file_stem())
        .and_then(|value| value.to_str()).unwrap_or("Application");
    let name = match stem.to_ascii_lowercase().as_str() {
        "explorer" => "File Explorer".to_owned(),
        "brave" => "Brave".to_owned(),
        "thunderbird" => "Thunderbird".to_owned(),
        "chrome" => "Google Chrome".to_owned(),
        "msedge" => "Microsoft Edge".to_owned(),
        "firefox" => "Firefox".to_owned(),
        "notepad" => "Notepad".to_owned(),
        "code" => "Visual Studio Code".to_owned(),
        "winword" => "Microsoft Word".to_owned(),
        "excel" => "Microsoft Excel".to_owned(),
        "powerpnt" => "Microsoft PowerPoint".to_owned(),
        "outlook" => "Microsoft Outlook".to_owned(),
        "windowsterminal" => "Windows Terminal".to_owned(),
        _ => stem.to_owned(),
    };
    let mut icon = null_mut();
    if let Some(path) = path.as_deref() {
        // Do not access network paths for cosmetic metadata.
        if !path.starts_with("\\\\") {
            // SAFETY: local executable icon resources only. Extracted icon is owned.
            unsafe { ExtractIconExW(wide(path).as_ptr(), 0, &mut icon, null_mut(), 1) };
        }
    }
    AppVisual { name, icon }
}

pub(super) fn replace_rows(choices: &[WindowChoice]) -> Vec<String> {
    ROWS.with(|slot| {
        let mut rows = slot.borrow_mut();
        let mut cache: HashMap<u32, Rc<AppVisual>> = HashMap::new();
        // Reuse presentation resources only when a previous window identity is still present.
        for choice in choices {
            let identity = (choice.hwnd, choice.process, choice.thread);
            if let Some(old) = rows.iter().find(|row| row.identity == identity) {
                cache.insert(choice.process, Rc::clone(&old.app));
            }
        }
        let mut next = Vec::with_capacity(choices.len());
        let mut labels = Vec::with_capacity(choices.len());
        for choice in choices {
            let app = Rc::clone(cache.entry(choice.process)
                .or_insert_with(|| Rc::new(visual_for(choice.process))));
            let state = if choice.resizable { choice.state } else { "Not resizable" };
            // LBS_HASSTRINGS exposes meaningful native item strings to accessibility tools.
            labels.push(format!("{} — {} — {}", app.name, choice.title, state));
            next.push(Row { identity: (choice.hwnd, choice.process, choice.thread),
                app, title: choice.title.clone(), state });
        }
        *rows = next;
        labels
    })
}

fn draw_text(dc: HDC, value: &str, mut rect: RECT, flags: u32) {
    let value = wide(value);
    // SAFETY: valid UTF-16 buffer and paint HDC, local RECT.
    unsafe { DrawTextW(dc, value.as_ptr(), (value.len() - 1) as i32, &mut rect,
        flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS); }
}

pub(super) fn draw_row(lparam: LPARAM) -> bool {
    if lparam == 0 { return false; }
    // SAFETY: valid DRAWITEMSTRUCT for the duration of the message.
    unsafe {
        let item = &*(lparam as *const DRAWITEMSTRUCT);
        if item.CtlType != ODT_LISTBOX { return false; }
        let dc = item.hDC;
        let r = item.rcItem;
        FillRect(dc, &r, super::windows_theme::brush(COLOR_WINDOW));
        if item.itemID == u32::MAX { return true; }
        ROWS.with(|slot| {
            let Ok(rows) = slot.try_borrow() else { return; };
            let Some(row) = rows.get(item.itemID as usize) else { return; };
            let selected = item.itemState & ODS_SELECTED != 0;
            let h = r.bottom - r.top;
            let unit = |v: i32| (v * h / 52).max(1);
            if selected {
                let inset = RECT { left: r.left + unit(2), top: r.top + unit(2), right: r.right - unit(2), bottom: r.bottom - unit(2) };
                // Rounded selection preserves the OS accent and high-contrast palette.
                let accent = super::windows_theme::color(COLOR_HIGHLIGHT);
                super::windows_appearance::rounded(dc, inset, unit(10), accent, accent);
            }
            let icon_size = unit(30);
            let icon = if row.app.icon.is_null() { LoadIconW(null_mut(), IDI_APPLICATION) } else { row.app.icon };
            if !icon.is_null() {
                DrawIconEx(dc, r.left + unit(8), r.top + (h - icon_size) / 2, icon,
                    icon_size, icon_size, 0, null_mut(), DI_NORMAL);
            }
            let old_mode = SetBkMode(dc, TRANSPARENT as i32);
            let old_color = SetTextColor(dc, super::windows_theme::color(if selected { COLOR_HIGHLIGHTTEXT } else { COLOR_WINDOWTEXT }));
            let left = r.left + unit(48);
            let right = r.right - unit(8);
            let state_width = unit(100).min((right - left).max(0) / 2);
            let top_line = RECT { left, top: r.top + unit(4), right: right - state_width, bottom: r.top + h/2 };
            let state_line = RECT { left: right - state_width, top: top_line.top, right, bottom: top_line.bottom };
            let font = SendMessageW(item.hwndItem, WM_GETFONT, 0, 0);
            let bold = CreateFontW(-unit(14), 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr());
            let old_font = if bold.is_null() { null_mut() } else { SelectObject(dc, bold) };
            draw_text(dc, &row.app.name, top_line, DT_LEFT);
            if !old_font.is_null() { SelectObject(dc, old_font); }
            if !bold.is_null() { DeleteObject(bold); }
            let old_font = if font == 0 { null_mut() } else { SelectObject(dc, font as _) };
            if !selected { SetTextColor(dc, super::windows_theme::color(COLOR_GRAYTEXT)); }
            draw_text(dc, row.state, state_line, DT_RIGHT);
            let second = RECT { left, top: r.top + h/2, right, bottom: r.bottom - unit(4) };
            draw_text(dc, &row.title, second, DT_LEFT);
            if !old_font.is_null() { SelectObject(dc, old_font); }
            SetTextColor(dc, old_color);
            SetBkMode(dc, old_mode);
            if item.itemState & ODS_FOCUS != 0 {
                let focus = RECT { left: r.left + 2, top: r.top + 2, right: r.right - 2, bottom: r.bottom - 2 };
                DrawFocusRect(dc, &focus);
            }
            if !selected {
                let separator = RECT { left, top: r.bottom - 1, right, bottom: r.bottom };
                FillRect(dc, &separator, super::windows_theme::brush(COLOR_3DFACE));
            }
        });
        true
    }
}
