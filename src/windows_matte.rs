//! Non-activating, click-through black overlays. Owned exclusively by the GUI thread.
use inchception::geometry::{Rect, matte_strips};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const HOTKEY: i32 = 201;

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

pub struct Matte {
    owner: HWND,
    windows: Vec<HWND>,
    class: Vec<u16>,
    registered: bool,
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
        Ok(matte)
    }
}

impl Drop for Matte {
    fn drop(&mut self) {
        // SAFETY: these are our own overlay handles and our registered hotkey.
        unsafe {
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
