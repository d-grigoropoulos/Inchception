//! Windows-only UI and window fit/restore adapter.
//! All HWNDs are opaque OS handles. Calls run on the GUI thread.
use inchception::geometry::{Rect, centered_region};
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    COLOR_WINDOW, DEFAULT_GUI_FONT, GetMonitorInfoW, GetStockObject, GetSysColorBrush,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const PICK: usize = 100;
const PREVIEW: usize = 101;
const FIT: usize = 102;
const RESTORE: usize = 103;
const TIMER: usize = 1;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn last_error(action: &str) -> String {
    format!("{action}: {}", std::io::Error::last_os_error())
}

fn text(hwnd: HWND) -> String {
    let mut buffer = [0u16; 512];
    // SAFETY: buffer is writable for its entire declared length.
    let len = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
    String::from_utf16_lossy(&buffer[..len.max(0) as usize])
}

fn set_text(hwnd: HWND, value: &str) {
    // SAFETY: UTF-16 string is NUL terminated and alive throughout the call.
    unsafe { SetWindowTextW(hwnd, wide(value).as_ptr()) };
}

fn outer_rect(hwnd: HWND) -> Result<RECT, String> {
    let mut rect = RECT::default();
    // SAFETY: output points to a valid RECT; hwnd is an opaque handle.
    if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
        return Err(last_error("Cannot read window bounds"));
    }
    Ok(rect)
}

fn normal_window(hwnd: HWND) -> bool {
    // SAFETY: these APIs inspect an opaque HWND; no pointer is dereferenced in Rust.
    unsafe {
        !hwnd.is_null()
            && IsWindow(hwnd) != 0
            && IsWindowVisible(hwnd) != 0
            && IsIconic(hwnd) == 0
            && IsZoomed(hwnd) == 0
            && GetAncestor(hwnd, GA_ROOT) == hwnd
            && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_THICKFRAME != 0
            && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION
    }
}

struct Target {
    hwnd: HWND,
    process: u32,
    thread: u32,
    marker: Vec<u16>,
    owner: HWND,
    original: Option<WINDOWPLACEMENT>,
}

impl Target {
    fn capture(owner: HWND) -> Result<Self, String> {
        // SAFETY: Win32 validates handles; buffers below are initialized and correctly sized.
        unsafe {
            let hwnd = GetForegroundWindow();
            let mut process = 0;
            let thread = GetWindowThreadProcessId(hwnd, &mut process);
            if !normal_window(hwnd)
                || process == std::process::id()
                || thread == 0
                || hwnd == GetShellWindow()
                || text(hwnd).is_empty()
            {
                return Err(
                    "Select a normal, resizable application window (not maximized).".into(),
                );
            }
            let mut cloaked = 0u32;
            if DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                (&raw mut cloaked).cast(),
                size_of::<u32>() as u32,
            ) < 0
                || cloaked != 0
            {
                return Err(
                    "This window is hidden or its visibility could not be verified.".into(),
                );
            }
            // The marker is an opaque value, not a dereferenced pointer. Window properties
            // disappear when the target is destroyed, helping reject recycled HWNDs.
            let marker = wide(&format!(
                "Inchception.{}.{}",
                std::process::id(),
                owner as usize
            ));
            if SetPropW(hwnd, marker.as_ptr(), owner) == 0 {
                return Err(last_error("Cannot identify target (possibly elevated)"));
            }
            Ok(Self {
                hwnd,
                process,
                thread,
                marker,
                owner,
                original: None,
            })
        }
    }

    fn valid(&self) -> bool {
        let mut process = 0;
        // SAFETY: property name remains alive; thread/process IDs are copied into valid memory.
        unsafe {
            IsWindow(self.hwnd) != 0
                && GetWindowThreadProcessId(self.hwnd, &mut process) == self.thread
                && process == self.process
                && GetPropW(self.hwnd, self.marker.as_ptr()) == self.owner
        }
    }

    fn region(&self, physical: f64, target: f64) -> Result<Rect, String> {
        if !self.valid() || !normal_window(self.hwnd) {
            return Err("Target closed or is no longer a normal resizable window.".into());
        }
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: monitor handle is obtained from the validated target; info is writable.
        unsafe {
            let monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
            if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0 {
                return Err(last_error("Cannot read target monitor"));
            }
        }
        let bounds = info.rcMonitor;
        let width = u32::try_from(i64::from(bounds.right) - i64::from(bounds.left))
            .map_err(|_| "Invalid monitor width")?;
        let height = u32::try_from(i64::from(bounds.bottom) - i64::from(bounds.top))
            .map_err(|_| "Invalid monitor height")?;
        let region = centered_region(
            Rect {
                x: bounds.left,
                y: bounds.top,
                width,
                height,
            },
            physical,
            target,
        )
        .map_err(|e| e.to_string())?;
        let work = info.rcWork;
        if region.x < work.left
            || region.y < work.top
            || i64::from(region.x) + i64::from(region.width) > i64::from(work.right)
            || i64::from(region.y) + i64::from(region.height) > i64::from(work.bottom)
        {
            return Err(
                "Region overlaps the taskbar/work-area boundary. Choose a smaller size.".into(),
            );
        }
        Ok(region)
    }

    fn fit(&mut self, region: Rect) -> Result<String, String> {
        if !self.valid() || !normal_window(self.hwnd) {
            return Err("Target is no longer a normal resizable window.".into());
        }
        let width = i32::try_from(region.width).map_err(|_| "Width is out of range")?;
        let height = i32::try_from(region.height).map_err(|_| "Height is out of range")?;
        if self.original.is_none() {
            let mut placement = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            // SAFETY: initialized placement has the required length and writable storage.
            if unsafe { GetWindowPlacement(self.hwnd, &mut placement) } == 0 {
                return Err(last_error("Cannot save original placement"));
            }
            self.original = Some(placement);
        }
        // SAFETY: size and position are validated; no activation or Z-order change is requested.
        if unsafe {
            SetWindowPos(
                self.hwnd,
                null_mut(),
                region.x,
                region.y,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            )
        } == 0
        {
            return Err(last_error(
                "Resize failed; original placement remains saved",
            ));
        }
        let actual = outer_rect(self.hwnd)?;
        if actual.left != region.x
            || actual.top != region.y
            || i64::from(actual.right) - i64::from(actual.left) != i64::from(width)
            || i64::from(actual.bottom) - i64::from(actual.top) != i64::from(height)
        {
            return Ok(format!(
                "Window adjusted the requested bounds: {} x {} at ({}, {}). Restore is available.",
                i64::from(actual.right) - i64::from(actual.left),
                i64::from(actual.bottom) - i64::from(actual.top),
                actual.left,
                actual.top
            ));
        }
        Ok(format!(
            "Fitted {width} x {height} px. Restore is available."
        ))
    }

    fn restore(&mut self) -> Result<String, String> {
        let Some(placement) = self.original else {
            return Ok("No resize to restore.".into());
        };
        if !self.valid() {
            self.original = None;
            return Ok(
                "Original window closed or identity changed; no restoration attempted.".into(),
            );
        }
        // SAFETY: placement was read from the same validated window and is still initialized.
        if unsafe { SetWindowPlacement(self.hwnd, &placement) } == 0 {
            return Err(last_error("Restore failed"));
        }
        self.original = None;
        Ok("Original placement restored (subject to application constraints).".into())
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        if self.valid() {
            // SAFETY: remove only our own marker from the validated target.
            unsafe { RemovePropW(self.hwnd, self.marker.as_ptr()) };
        }
    }
}

struct App {
    host: HWND,
    physical: HWND,
    desired: HWND,
    selected: HWND,
    status: HWND,
    target: Option<Target>,
    picking: bool,
}

impl App {
    fn message(&self, value: &str) {
        set_text(self.status, value);
    }

    fn region(&self) -> Result<Rect, String> {
        let physical = text(self.physical)
            .trim()
            .parse::<f64>()
            .map_err(|_| "Enter a valid physical diagonal.")?;
        let desired = text(self.desired)
            .trim()
            .parse::<f64>()
            .map_err(|_| "Enter a valid target diagonal.")?;
        self.target
            .as_ref()
            .ok_or("Select a window first.")?
            .region(physical, desired)
    }

    fn action(&mut self, id: usize) -> Result<String, String> {
        if self.picking {
            return Err("Selection pending. Click your target window now.".into());
        }
        match id {
            PICK => {
                if self.target.as_ref().is_some_and(|t| t.original.is_some()) {
                    return Err("Restore the fitted window before selecting another.".into());
                }
                self.target = None;
                set_text(self.selected, "No target selected");
                // SAFETY: timer is tied to our live GUI window and handled on its thread.
                if unsafe { SetTimer(self.host, TIMER, 3000, None) } == 0 {
                    return Err(last_error("Cannot start selection timer"));
                }
                self.picking = true;
                Ok("Click the target application within 3 seconds.".into())
            }
            PREVIEW => {
                let r = self.region()?;
                Ok(format!(
                    "Preview: {} x {} px at ({}, {}).",
                    r.width, r.height, r.x, r.y
                ))
            }
            FIT => {
                let r = self.region()?;
                self.target.as_mut().ok_or("Select a window first.")?.fit(r)
            }
            RESTORE => self.target.as_mut().ok_or("No target selected.")?.restore(),
            _ => Ok("".into()),
        }
    }

    fn capture(&mut self) -> Result<String, String> {
        self.picking = false;
        let target = Target::capture(self.host)?;
        set_text(self.selected, &format!("Target: {}", text(target.hwnd)));
        self.target = Some(target);
        self.action(PREVIEW)
    }

    fn close(&mut self) -> bool {
        if let Some(target) = self.target.as_mut() {
            if let Err(error) = target.restore() {
                // SAFETY: valid NUL-terminated strings and GUI owner; user can cancel exit.
                return unsafe {
                    MessageBoxW(
                        self.host,
                        wide(&format!("{error}\nExit without restoring?")).as_ptr(),
                        wide("Inchception").as_ptr(),
                        MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                    )
                } == IDYES;
            }
        }
        true
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_COMMAND => {
            let id = wparam & 0xffff;
            if matches!(id, PICK | PREVIEW | FIT | RESTORE) && wparam >> 16 == 0 {
                APP.with(|slot| {
                    if let Ok(mut slot) = slot.try_borrow_mut() {
                        if let Some(app) = slot.as_mut() {
                            let result = app.action(id);
                            app.message(&result.unwrap_or_else(|e| e));
                        }
                    }
                });
                return 0;
            }
        }
        WM_TIMER if wparam == TIMER => {
            // SAFETY: the timer belongs to the message recipient.
            unsafe { KillTimer(hwnd, TIMER) };
            APP.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    if let Some(app) = slot.as_mut() {
                        let result = app.capture();
                        app.message(&result.unwrap_or_else(|e| e));
                    }
                }
            });
            return 0;
        }
        WM_CLOSE => {
            let close = APP.with(|slot| {
                slot.try_borrow_mut()
                    .map(|mut slot| slot.as_mut().is_none_or(App::close))
                    .unwrap_or(false)
            });
            if close {
                APP.with(|slot| {
                    slot.borrow_mut().take();
                });
                // SAFETY: own window, destroyed on the creating thread.
                unsafe { DestroyWindow(hwnd) };
            }
            return 0;
        }
        WM_DESTROY => {
            // SAFETY: posts termination to the GUI thread's message queue.
            unsafe { PostQuitMessage(0) };
            return 0;
        }
        _ => {}
    }
    // SAFETY: unhandled messages are forwarded with their original parameters.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

fn control(
    parent: HWND,
    class: &str,
    label: &str,
    id: usize,
    style: u32,
    bounds: (i32, i32, i32, i32),
    scale: i32,
) -> Result<HWND, String> {
    let (x, y, w, h) = bounds;
    let scaled = |v| v * scale / 96;
    // SAFETY: class/label are valid during creation, parent is our live GUI window,
    // and numeric control IDs are passed as opaque HMENU values.
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            wide(class).as_ptr(),
            wide(label).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            scaled(x),
            scaled(y),
            scaled(w),
            scaled(h),
            parent,
            id as _,
            GetModuleHandleW(null()),
            null(),
        );
        if hwnd.is_null() {
            return Err(last_error("Cannot create control"));
        }
        SendMessageW(
            hwnd,
            WM_SETFONT,
            GetStockObject(DEFAULT_GUI_FONT) as usize,
            1,
        );
        Ok(hwnd)
    }
}

pub fn run() -> Result<(), String> {
    // SAFETY: all window creation and message dispatch occur on this thread. Class name
    // and registration fields remain valid throughout registration and creation.
    unsafe {
        if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) == 0 {
            return Err(last_error("Cannot enable per-monitor DPI awareness"));
        }
        let instance = GetModuleHandleW(null());
        let class = wide("Inchception.Main");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return Err(last_error("Cannot register GUI class"));
        }
        let scale = GetDpiForSystem().max(96) as i32;
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let host = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("Inchception - A screen within a screen").as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            500 * scale / 96,
            355 * scale / 96,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if host.is_null() {
            return Err(last_error("Cannot create main window"));
        }
        let add =
            |class, label, id, style, bounds| control(host, class, label, id, style, bounds, scale);
        add(
            "STATIC",
            "Physical monitor diagonal (inches):",
            0,
            0,
            (16, 20, 280, 24),
        )?;
        let physical = add(
            "EDIT",
            "55",
            0,
            WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
            (310, 18, 110, 26),
        )?;
        add(
            "STATIC",
            "Target diagonal (inches):",
            0,
            0,
            (16, 58, 280, 24),
        )?;
        let desired = add(
            "EDIT",
            "32",
            0,
            WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
            (310, 56, 110, 26),
        )?;
        add(
            "BUTTON",
            "Select window (3 sec)",
            PICK,
            WS_TABSTOP,
            (16, 100, 210, 34),
        )?;
        add(
            "BUTTON",
            "Preview",
            PREVIEW,
            WS_TABSTOP,
            (238, 100, 182, 34),
        )?;
        let selected = add("STATIC", "No target selected", 0, 0, (16, 146, 430, 28))?;
        add("BUTTON", "Fit window", FIT, WS_TABSTOP, (16, 184, 210, 34))?;
        add(
            "BUTTON",
            "Restore",
            RESTORE,
            WS_TABSTOP,
            (238, 184, 182, 34),
        )?;
        let status = add(
            "STATIC",
            "Enter sizes, then select a normal application window.",
            0,
            0,
            (16, 232, 430, 66),
        )?;
        APP.with(|slot| {
            *slot.borrow_mut() = Some(App {
                host,
                physical,
                desired,
                selected,
                status,
                target: None,
                picking: false,
            });
        });
        ShowWindow(host, SW_SHOW);
        let mut msg = MSG::default();
        loop {
            let result = GetMessageW(&mut msg, null_mut(), 0, 0);
            if result <= 0 {
                APP.with(|slot| {
                    if let Some(mut app) = slot.borrow_mut().take() {
                        if let Some(target) = app.target.as_mut() {
                            let _ = target.restore();
                        }
                    }
                });
                return if result < 0 {
                    Err(last_error("Message loop failed"))
                } else {
                    Ok(())
                };
            }
            if IsDialogMessageW(host, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

pub fn show_error(error: &str) {
    // SAFETY: both UTF-16 strings are valid through the call.
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(error).as_ptr(),
            wide("Inchception").as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}
