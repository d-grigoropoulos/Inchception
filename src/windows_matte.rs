//! Non-activating, click-through black overlays. Owned exclusively by the GUI thread.
use inchception::geometry::{Rect, matte_strips};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{BLACK_BRUSH, COLOR_BTNFACE, DEFAULT_GUI_FONT, GetStockObject, GetSysColorBrush};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const HOTKEY: i32 = 201;
pub const RESTORE_EVENT: u32 = WM_APP + 2;
const RESTORE_ID: usize = 1;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn error(message: &str) -> String {
    format!("{message}: {}", std::io::Error::last_os_error())
}

unsafe extern "system" fn overlay_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        // SAFETY: forward the untouched message to the default window procedure.
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

// A separate, non-layered popup receives mouse input. The black strips
// remain click-through; the popup is not owned by the minimized controls.
unsafe extern "system" fn restore_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_COMMAND if wparam == RESTORE_ID && lparam != 0 => {
            // SAFETY: the property contains the GUI owner HWND, not a Rust pointer.
            unsafe {
                let owner = GetPropW(hwnd, wide("Inchception.RestoreOwner").as_ptr());
                if !owner.is_null() {
                    PostMessageW(owner, RESTORE_EVENT, hwnd as WPARAM, 0);
                }
            }
            0
        }
        // SAFETY: forward messages to Win32.
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

fn restore_bounds(host: Rect, region: Rect, dpi: u32) -> Result<(i32, i32, i32, i32), String> {
    let scaled = |n: u32| i64::from(n) * i64::from(dpi.max(96)) / 96;
    let width = scaled(92).min(i64::from(host.width));
    let height = scaled(30).min(i64::from(host.height));
    let margin = scaled(6);
    let right = i64::from(host.x) + i64::from(host.width);
    let bottom = i64::from(host.y) + i64::from(host.height);
    let top = i64::from(host.y);
    let left = i64::from(host.x);
    let region_bottom = i64::from(region.y) + i64::from(region.height);
    let region_right = i64::from(region.x) + i64::from(region.width);
    // Prefer top-right inside the upper matte; try bottom or right matte
    // next. If all strips are too thin, overlap only a small workspace corner.
    let x = (right - margin - width).max(left);
    let y = if i64::from(region.y) - top >= height + 2 * margin {
        top + margin
    } else if bottom - region_bottom >= height + 2 * margin {
        bottom - margin - height
    } else if right - region_right >= width + 2 * margin {
        top + margin
    } else {
        bottom - margin - height
    };
    let y = y.clamp(top, bottom - height);
    Ok((
        i32::try_from(x).map_err(|_| "Restore button x out of range")?,
        i32::try_from(y).map_err(|_| "Restore button y out of range")?,
        i32::try_from(width).map_err(|_| "Restore button width out of range")?,
        i32::try_from(height).map_err(|_| "Restore button height out of range")?,
    ))
}

pub struct Matte {
    owner: HWND,
    windows: Vec<HWND>,
    class: Vec<u16>,
    registered: bool,
    restore_class: Vec<u16>,
    restore_registered: bool,
    restore_window: HWND,
    restore_bounds: (i32, i32, i32, i32),
    pub host: Rect,
    pub region: Rect,
}

impl Matte {
    pub fn enable(owner: HWND, host: Rect, region: Rect) -> Result<Self, String> {
        let strips = matte_strips(host, region).ok_or("Invalid matte geometry.")?;
        if strips.is_empty() {
            return Err("The target already occupies the whole monitor.".into());
        }
        let dimensions: Vec<_> = strips
            .into_iter()
            .map(|r| {
                Ok((
                    r,
                    i32::try_from(r.width).map_err(|_| "Matte width out of range")?,
                    i32::try_from(r.height).map_err(|_| "Matte height out of range")?,
                ))
            })
            .collect::<Result<_, &str>>()?;
        let mut matte = Self {
            owner,
            windows: Vec::with_capacity(4),
            class: wide("Inchception.Matte"),
            registered: false,
            restore_class: wide("Inchception.MatteRestore"),
            restore_registered: false,
            restore_window: null_mut(),
            // SAFETY: owner is the live control panel window.
            restore_bounds: restore_bounds(host, region, unsafe { GetDpiForWindow(owner) })?,
            host,
            region,
        };
        // SAFETY: all handles are created and destroyed on the GUI thread. The class
        // string lives until Drop; the stock brush is system-owned. Register the
        // emergency hotkey before creating any overlay, and roll back on every error.
        unsafe {
            if RegisterHotKey(
                owner,
                HOTKEY,
                MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                u32::from(b'M'),
            ) == 0
            {
                return Err(error("Cannot register Ctrl+Alt+M; matte not enabled"));
            }
            matte.registered = true;
            let instance = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(overlay_proc),
                hInstance: instance,
                hbrBackground: GetStockObject(BLACK_BRUSH) as _,
                lpszClassName: matte.class.as_ptr(),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(error("Cannot register matte class"));
            }
            let restore_class = WNDCLASSW {
                lpfnWndProc: Some(restore_proc),
                hInstance: instance,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
                lpszClassName: matte.restore_class.as_ptr(),
                ..Default::default()
            };
            if RegisterClassW(&restore_class) == 0 {
                return Err(error("Cannot register restore button class"));
            }
            matte.restore_registered = true;
            let (x, y, width, height) = matte.restore_bounds;
            let popup = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                matte.restore_class.as_ptr(),
                wide("Inchception Restore").as_ptr(),
                WS_POPUP,
                x,
                y,
                width,
                height,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if popup.is_null() {
                return Err(error("Cannot create matte restore window"));
            }
            matte.restore_window = popup;
            if SetPropW(popup, wide("Inchception.RestoreOwner").as_ptr(), owner) == 0 {
                return Err(error("Cannot attach restore button"));
            }
            let button = CreateWindowExW(
                0,
                wide("BUTTON").as_ptr(),
                wide("Restore").as_ptr(),
                WS_CHILD | WS_VISIBLE,
                0,
                0,
                width,
                height,
                popup,
                RESTORE_ID as _,
                instance,
                null(),
            );
            if button.is_null() {
                return Err(error("Cannot create restore button"));
            }
            SendMessageW(button, WM_SETFONT, GetStockObject(DEFAULT_GUI_FONT) as WPARAM, 1);
            for (r, width, height) in dimensions {
                let hwnd = CreateWindowExW(
                    WS_EX_TOPMOST
                        | WS_EX_TOOLWINDOW
                        | WS_EX_NOACTIVATE
                        | WS_EX_LAYERED
                        | WS_EX_TRANSPARENT,
                    matte.class.as_ptr(),
                    wide("").as_ptr(),
                    WS_POPUP,
                    r.x,
                    r.y,
                    width,
                    height,
                    null_mut(),
                    null_mut(),
                    instance,
                    null(),
                );
                if hwnd.is_null() {
                    return Err(error("Cannot create matte strip"));
                }
                matte.windows.push(hwnd);
                if SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) == 0 {
                    return Err(error("Cannot set matte opacity"));
                }
                if SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    r.x,
                    r.y,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                ) == 0
                {
                    return Err(error("Cannot position matte strip"));
                }
            }
        }
        matte.keep_restore_visible()?;
        Ok(matte)
    }

    pub fn is_restore_source(&self, source: HWND) -> bool {
        !source.is_null() && source == self.restore_window
    }

    pub fn keep_restore_visible(&self) -> Result<(), String> {
        let (x, y, width, height) = self.restore_bounds;
        // SAFETY: this is our own independent popup. Reassert topmost and
        // visibility without activating it or changing other windows' state.
        unsafe {
            if IsWindow(self.restore_window) == 0 {
                return Err("Matte restore button is no longer available.".into());
            }
            if IsIconic(self.restore_window) != 0 {
                ShowWindow(self.restore_window, SW_SHOWNOACTIVATE);
            }
            if SetWindowPos(self.restore_window, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW) == 0 {
                return Err(error("Cannot keep matte restore button visible"));
            }
        }
        Ok(())
    }
}

impl Drop for Matte {
    fn drop(&mut self) {
        // SAFETY: these are our own overlay handles and our registered hotkey.
        unsafe {
            if !self.restore_window.is_null() {
                RemovePropW(self.restore_window, wide("Inchception.RestoreOwner").as_ptr());
                DestroyWindow(self.restore_window);
            }
            if self.restore_registered {
                UnregisterClassW(self.restore_class.as_ptr(), GetModuleHandleW(null()));
            }
            for hwnd in self.windows.drain(..) {
                DestroyWindow(hwnd);
            }
            if self.registered {
                UnregisterHotKey(self.owner, HOTKEY);
                UnregisterClassW(self.class.as_ptr(), GetModuleHandleW(null()));
            }
        }
    }
}
