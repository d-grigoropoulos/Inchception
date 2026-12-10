//! Windows-only UI and window fit/restore adapter.
//! All HWNDs are opaque OS handles. Calls run on the GUI thread.
use inchception::geometry::{
    FrameInsets, Rect, calibrated_diagonal, centered_pixels, centered_region, physical_dimensions,
};
#[path = "windows_appearance.rs"]
mod windows_appearance;
#[path = "windows_theme.rs"]
mod windows_theme;
#[path = "windows_app_rows.rs"]
mod windows_app_rows;
#[path = "windows_matte.rs"]
mod windows_matte;
#[path = "windows_monitor.rs"]
mod windows_monitor;
#[path = "windows_workspace.rs"]
mod windows_workspace;
#[path = "windows_preferences.rs"]
mod windows_preferences;
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_matte::Matte;
use windows_monitor::Display;
use windows_preferences::{Preferences, Sizing, PRESETS};
use windows_workspace::Workspace;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    COLOR_WINDOW, COLOR_WINDOWTEXT, CreateFontW, DEFAULT_GUI_FONT, DeleteObject, GetMonitorInfoW,
    GetStockObject, GetSysColorBrush, HDC, HFONT, HMONITOR, InvalidateRect,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, SetBkColor, SetTextColor,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const PICK: usize = 100;
const PREVIEW: usize = 101;
const FIT: usize = 102;
const RESTORE: usize = 103;
const DETECT: usize = 104;
const RULER: usize = 105;
const CALIBRATE: usize = 106;
const MATTE_ON: usize = 107;
const MATTE_OFF: usize = 108;
const MATTE_TIMER: usize = 2;
// Win32 STATIC control style SS_BLACKRECT.
const BLACK_RECT: u32 = 4;
const REFRESH: usize = 109;
const VIRTUAL_ON: usize = 110;
const VIRTUAL_OFF: usize = 111;
const WORKSPACE_ON: usize = 112;
const WORKSPACE_OFF: usize = 113;
const WORKSPACE_TIMER: usize = 4;
const LIST_TIMER: usize = 5;
const FIT_TIMER: usize = 6;
const SIZE_MODE: usize = 114;
const SAVE_DEFAULT: usize = 115;
const WINDOW_LIST: usize = 116;
const ADVANCED: usize = 117;
const PHYSICAL_FIELD: usize = 118;
const DESIRED_FIELD: usize = 119;
const WIDTH_FIELD: usize = 120;
const HEIGHT_FIELD: usize = 121;
const APPEARANCE_MODE: usize = 125;
const INCH_PRESETS: &[&str] = &["19", "21.5", "22", "23.8", "24", "25", "27", "28", "30", "32", "34", "38", "40", "42", "43", "48", "49", "55"];
const PHYSICAL_PRESETS: &[&str] = &["13.3", "14", "15.6", "16", "17.3", "19", "21.5", "22", "23.8", "24", "25", "27", "28", "30", "31.5", "32", "34", "38", "40", "41.5", "42", "43", "45", "48", "49", "50", "55", "57", "65", "75", "77", "83", "85", "98"];

const VIRTUAL_TIMER: usize = 3;
const VIRTUAL_EVENT: u32 = WM_APP + 1;
const IDLE_INTERVAL: u32 = 250;
const TRANSITION_INTERVAL: u32 = 30;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static EVENT_PENDING: Cell<bool> = const { Cell::new(false) };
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

fn visible_rect(hwnd: HWND) -> Result<RECT, String> {
    let mut rect = RECT::default();
    // SAFETY: rect is writable for exactly the requested size.
    let result = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&raw mut rect).cast(),
            size_of::<RECT>() as u32,
        )
    };
    if result < 0 || rect.right <= rect.left || rect.bottom <= rect.top {
        return Err("Cannot verify the visible window frame.".into());
    }
    Ok(rect)
}

fn frame_insets(hwnd: HWND) -> Result<FrameInsets, String> {
    let outer = outer_rect(hwnd)?;
    let visible = visible_rect(hwnd)?;
    let offset = |a: i32, b: i32| {
        let value = i64::from(a) - i64::from(b);
        if (-256..=256).contains(&value) {
            Ok(value as i32)
        } else {
            Err("Unusual frame borders; refusing to resize.".to_owned())
        }
    };
    Ok(FrameInsets {
        left: offset(visible.left, outer.left)?,
        top: offset(visible.top, outer.top)?,
        right: offset(outer.right, visible.right)?,
        bottom: offset(outer.bottom, visible.bottom)?,
    })
}

fn frame_matches(hwnd: HWND, region: Rect) -> bool {
    visible_rect(hwnd).is_ok_and(|r| {
        (i64::from(r.left) - i64::from(region.x)).abs() <= 2
            && (i64::from(r.top) - i64::from(region.y)).abs() <= 2
            && (i64::from(r.right) - i64::from(region.x) - i64::from(region.width)).abs() <= 2
            && (i64::from(r.bottom) - i64::from(region.y) - i64::from(region.height)).abs() <= 2
    })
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

fn listed_window(hwnd: HWND) -> bool {
    // SAFETY: inspect opaque window handles only.
    unsafe {
        !hwnd.is_null()
            && IsWindow(hwnd) != 0
            && IsWindowVisible(hwnd) != 0
            && hwnd != GetShellWindow()
            && GetAncestor(hwnd, GA_ROOTOWNER) == hwnd
            && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32
                & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) == 0
    }
}

fn resizable_window(hwnd: HWND) -> bool {
    // SAFETY: style queries on an opaque window.
    unsafe {
        listed_window(hwnd)
            && IsHungAppWindow(hwnd) == 0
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
    fn capture(owner: HWND, hwnd: HWND) -> Result<Self, String> {
        Self::capture_allowed(owner, hwnd, false)
    }

    fn capture_allowed(owner: HWND, hwnd: HWND, workspace: bool) -> Result<Self, String> {
        // SAFETY: Win32 validates handles; buffers below are initialized and correctly sized.
        unsafe {
            let mut process = 0;
            let thread = GetWindowThreadProcessId(hwnd, &mut process);
            if !(resizable_window(hwnd) && !workspace || workspace && windows_workspace::eligible(hwnd))
                || process == std::process::id()
                || thread == 0
                || hwnd == GetShellWindow()
                || text(hwnd).is_empty()
            {
                return Err(
                    "Select a resizable application window.".into(),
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

    fn display(&self) -> Result<Display, String> {
        if !self.valid() || !resizable_window(self.hwnd) {
            return Err("Target closed or is no longer a resizable window.".into());
        }
        Display::of(self.hwnd)
    }

    fn save_placement(&mut self) -> Result<(), String> {
        if self.original.is_none() {
            let mut placement = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            // SAFETY: initialized placement and validated target.
            if !self.valid() || unsafe { GetWindowPlacement(self.hwnd, &mut placement) } == 0 {
                return Err(last_error("Cannot save original placement"));
            }
            self.original = Some(placement);
        }
        Ok(())
    }

    fn fit(&mut self, region: Rect, ppi: f64) -> Result<String, String> {
        if !self.valid() || !normal_window(self.hwnd) {
            return Err("Target is no longer a normal resizable window.".into());
        }
        let outer = frame_insets(self.hwnd)?
            .outer_for(region)
            .ok_or("Compensated frame is outside coordinate range.")?;
        let width = i32::try_from(outer.width).map_err(|_| "Width is out of range")?;
        let height = i32::try_from(outer.height).map_err(|_| "Height is out of range")?;
        self.save_placement()?;
        // SAFETY: size and position are validated; no activation or Z-order change is requested.
        if unsafe {
            SetWindowPos(
                self.hwnd,
                null_mut(),
                outer.x,
                outer.y,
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
        let actual = visible_rect(self.hwnd)?;
        let aw = u32::try_from(i64::from(actual.right) - i64::from(actual.left))
            .map_err(|_| "Invalid actual width")?;
        let ah = u32::try_from(i64::from(actual.bottom) - i64::from(actual.top))
            .map_err(|_| "Invalid actual height")?;
        let (cm_w, cm_h, inches) =
            physical_dimensions(aw, ah, ppi).ok_or("Cannot calculate actual physical size.")?;
        let match_bounds = (i64::from(actual.left) - i64::from(region.x)).abs() <= 2
            && (i64::from(actual.top) - i64::from(region.y)).abs() <= 2
            && aw.abs_diff(region.width) <= 2
            && ah.abs_diff(region.height) <= 2;
        let result = if match_bounds {
            "Fitted"
        } else {
            "Window adjusted bounds"
        };
        Ok(format!(
            "{result}: {aw} x {ah} px; {cm_w:.2} x {cm_h:.2} cm; {inches:.2} in estimated. Restore available."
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

#[derive(PartialEq, Eq)]
struct WindowChoice {
    hwnd: HWND,
    process: u32,
    thread: u32,
    title: String,
    state: &'static str,
    resizable: bool,
}

unsafe extern "system" fn collect_window(hwnd: HWND, data: LPARAM) -> i32 {
    // SAFETY: EnumWindows runs synchronously on this GUI thread; data points
    // to the live vector passed by window_choices, and no reference escapes.
    unsafe {
        if listed_window(hwnd) {
            let mut process = 0;
            let thread = GetWindowThreadProcessId(hwnd, &mut process);
            let mut cloaked = 0u32;
            if process != std::process::id()
                && thread != 0
                && DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED as u32,
                    (&raw mut cloaked).cast(),
                    size_of::<u32>() as u32,
                ) >= 0
                && cloaked == 0
            {
                let title = text(hwnd);
                if !title.trim().is_empty() {
                    let choices = &mut *(data as *mut Vec<WindowChoice>);
                    choices.push(WindowChoice {
                        hwnd,
                        process,
                        thread,
                        title,
                        state: if IsIconic(hwnd) != 0 { "Minimized" } else if IsZoomed(hwnd) != 0 { "Maximized" } else { "Open" },
                        resizable: resizable_window(hwnd),
                    });
                }
            }
        }
    }
    1
}

fn window_choices() -> Result<Vec<WindowChoice>, String> {
    let mut choices: Vec<WindowChoice> = Vec::new();
    // SAFETY: EnumWindows calls collect_window synchronously with a pointer
    // to this live vector and does not retain it.
    if unsafe { EnumWindows(Some(collect_window), (&raw mut choices) as LPARAM) } == 0 {
        return Err(last_error("Cannot list open windows"));
    }
    // Compute case-folded titles once per row rather than on every comparison.
    choices.sort_by_cached_key(|choice| (choice.title.to_lowercase(), choice.hwnd as usize));
    Ok(choices)
}

struct Ruler {
    monitor: HMONITOR,
    bounds: Rect,
    interface: Option<String>,
    pixels: u32,
}

/// A process/thread-scoped WinEvent subscription. Out-of-context delivery
/// runs on the installing GUI thread; no code is injected into the target.
struct WindowEvents(HWINEVENTHOOK);

impl WindowEvents {
    fn subscribe(target: &Target) -> Option<Self> {
        // Winuser.h constants: object state/location change and out-of-context.
        const STATE_CHANGE: u32 = 0x800A;
        const LOCATION_CHANGE: u32 = 0x800B;
        const OUT_OF_CONTEXT: u32 = 0;
        // SAFETY: callback is a static function; the hook is removed on this
        // same thread. The process and thread are validated by the caller.
        let hook = unsafe {
            SetWinEventHook(
                STATE_CHANGE,
                LOCATION_CHANGE,
                null_mut(),
                Some(window_event),
                target.process,
                target.thread,
                OUT_OF_CONTEXT,
            )
        };
        if hook.is_null() {
            None
        } else {
            Some(Self(hook))
        }
    }
}

impl Drop for WindowEvents {
    fn drop(&mut self) {
        // SAFETY: this is our live hook, on the thread that installed it.
        unsafe { UnhookWinEvent(self.0) };
    }
}

unsafe extern "system" fn window_event(
    hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    // OBJID_WINDOW and CHILDID_SELF are both zero. Ignore child controls.
    if hwnd.is_null() || object != 0 || child != 0 {
        return;
    }
    APP.with(|slot| {
        let Ok(slot) = slot.try_borrow() else {
            return;
        };
        let Some(app) = slot.as_ref() else {
            return;
        };
        if !app.target.as_ref().is_some_and(|target| target.hwnd == hwnd)
            || !app
                .virtual_max
                .as_ref()
                .and_then(|session| session.events.as_ref())
                .is_some_and(|events| events.0 == hook)
        {
            return;
        }
        // Coalesce bursts. The callback never resizes a window and never
        // takes a mutable App borrow. A timer covers missed notifications.
        EVENT_PENDING.with(|pending| {
            if !pending.get() {
                // SAFETY: post a private message to our GUI thread; no pointer
                // payload or borrowed data is passed.
                if unsafe { PostMessageW(app.host, VIRTUAL_EVENT, 0, 0) } != 0 {
                    pending.set(true);
                }
            }
        });
    });
}

/// Frozen workspace for an explicitly enabled, single-window maximize session.
struct VirtualMaximize {
    monitor: HMONITOR,
    host: Rect,
    region: Rect,
    ppi: f64,
    phase: MaximizePhase,
    attempts: Vec<Instant>,
    completed: u32,
    events: Option<WindowEvents>,
    timer_interval: u32,
}

enum MaximizePhase {
    Ready,
    Restoring(Instant),
    Settling { since: Instant, retried: bool },
}

impl VirtualMaximize {
    fn display_unchanged(&self) -> bool {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: monitor is an opaque handle; info has the required size.
        if unsafe { GetMonitorInfoW(self.monitor, &mut info) } == 0 {
            return false;
        }
        let bounds = info.rcMonitor;
        let work = info.rcWork;
        bounds.left == self.host.x
            && bounds.top == self.host.y
            && i64::from(bounds.right) == i64::from(self.host.x) + i64::from(self.host.width)
            && i64::from(bounds.bottom) == i64::from(self.host.y) + i64::from(self.host.height)
            && self.region.x >= work.left
            && self.region.y >= work.top
            && i64::from(self.region.x) + i64::from(self.region.width) <= i64::from(work.right)
            && i64::from(self.region.y) + i64::from(self.region.height) <= i64::from(work.bottom)
    }
}

struct App {
    host: HWND,
    physical: HWND,
    desired: HWND,
    size_mode: HWND,
    pixel_width: HWND,
    pixel_height: HWND,
    list_count: HWND,
    pending_fit: Option<(Rect, f64, HMONITOR, Instant)>,
    selected: HWND,
    status: HWND,
    source: HWND,
    bar: HWND,
    ruler_label: HWND,
    measurement: HWND,
    ruler: Option<Ruler>,
    matte: Option<Matte>,
    virtual_max: Option<VirtualMaximize>,
    virtual_status: HWND,
    workspace: Option<Workspace>,
    workspace_status: HWND,
    scale: i32,
    target: Option<Target>,
    window_list: HWND,
    choices: Vec<WindowChoice>,
    preview_label: HWND,
    preview_geometry: Option<(Rect, Rect)>,
    preview_diagonal: String,
    custom_pixels: (String, String),
    previous_size_mode: isize,
    desired_caption: HWND,
    pixel_controls: [HWND; 4],
    last_inches: String,
    advanced: Vec<HWND>,
    advanced_open: bool,
    appearance_mode: windows_theme::Mode,
    sizing_locked: Cell<bool>,
}

impl App {
    fn update_preview(&mut self) {
        // A running mode owns immutable geometry, even if the control panel
        // moves to a different display. The preview must reflect that session.
        let frozen = self.workspace.as_ref().map(|session| (session.host, session.region))
            .or_else(|| self.virtual_max.as_ref().map(|session| (session.host, session.region)))
            .or_else(|| self.matte.as_ref().map(|session| (session.host, session.region)));
        let geometry = if let Some(bounds) = frozen {
            Ok(bounds)
        } else {
            self.preview_display().and_then(|display| {
                let region = self.region_for(&display)?;
                Ok((display.bounds, region))
            })
        };
        let (next, label, diagonal) = match geometry {
            Ok((host, region)) => {
                let mode = unsafe { SendMessageW(self.size_mode, CB_GETCURSEL, 0, 0) };
                if mode == 0 {
                    for (field, value) in [(self.pixel_width, region.width), (self.pixel_height, region.height)] {
                        let value = value.to_string();
                        if text(field) != value { set_text(field, &value); }
                    }
                }
                let diagonal = self.physical_inches().ok()
                    .filter(|value| value.is_finite() && *value > 0.0)
                    .map(|value| value * f64::from(region.width).hypot(f64::from(region.height))
                        / f64::from(host.width).hypot(f64::from(host.height)))
                    .map(|value| format!("{value:.1}″").replace(".0″", "″"))
                    .unwrap_or_default();
                if mode != 0 && text(self.desired) != diagonal.trim_end_matches('″') {
                    set_text(self.desired, diagonal.trim_end_matches('″'));
                }
                (Some((host, region)),
                    format!("{} × {} px · {:.1}% of display area\r\nDisplay: {} × {} px",
                        region.width, region.height,
                        100.0 * f64::from(region.width) * f64::from(region.height)
                            / (f64::from(host.width) * f64::from(host.height)),
                        host.width, host.height), diagonal)
            }
            Err(error) => {
                if unsafe { SendMessageW(self.size_mode, CB_GETCURSEL, 0, 0) } == 0 {
                    for field in [self.pixel_width, self.pixel_height] {
                        if !text(field).is_empty() { set_text(field, ""); }
                    }
                }
                if unsafe { SendMessageW(self.size_mode, CB_GETCURSEL, 0, 0) } != 0 && !text(self.desired).is_empty() {
                    set_text(self.desired, "");
                }
                (None, error, String::new())
            }
        };
        if text(self.preview_label) != label {
            set_text(self.preview_label, &label);
        }
        if self.preview_geometry != next || self.preview_diagonal != diagonal {
            self.preview_geometry = next;
            self.preview_diagonal = diagonal;
            let rect = windows_appearance::scaled_rect([24, 230, 368, 355], self.scale);
            // SAFETY: invalidate the diagram only, avoiding repaint of native inputs.
            unsafe { InvalidateRect(self.host, &rect, 0) };
        }
    }

    fn toggle_advanced(&mut self) -> Result<String, String> {
        let open = !self.advanced_open;
        let height = if open { 776 } else { 664 };
        // SAFETY: own top-level window and controls on this GUI thread.
        unsafe {
            let mut client = RECT::default();
            let outer = outer_rect(self.host)?;
            if GetClientRect(self.host, &mut client) == 0 {
                return Err(last_error("Cannot measure settings panel"));
            }
            let width = outer.right - outer.left;
            let desired = height * self.scale / 96 + (outer.bottom - outer.top - client.bottom);
            let work = Display::of(self.host)?.work;
            if open && desired > work.bottom - work.top {
                return Err("Not enough vertical space for advanced settings at this display scaling.".into());
            }
            let y = outer.top.min((work.bottom - desired).max(work.top));
            if SetWindowPos(self.host, null_mut(), outer.left, y, width, desired,
                SWP_NOZORDER | SWP_NOACTIVATE) == 0 {
                return Err(last_error("Cannot resize settings panel"));
            }
            self.advanced_open = open;
            if !open { self.clear_ruler(); }
            for &control in &self.advanced {
                ShowWindow(control, if open { SW_SHOW } else { SW_HIDE });
            }
            let button = GetDlgItem(self.host, ADVANCED as i32);
            set_text(button, if open { "Advanced display settings  ▾" } else { "Advanced display settings  ▸" });
            let y = if open { 732 } else { 617 };
            SetWindowPos(self.status, null_mut(), 24 * self.scale / 96, y * self.scale / 96,
                782 * self.scale / 96, 42 * self.scale / 96, SWP_NOZORDER | SWP_NOACTIVATE);
            InvalidateRect(self.host, null(), 1);
        }
        Ok(if open { "Advanced settings expanded." } else { "Advanced settings collapsed." }.into())
    }

    fn message(&self, value: &str) {
        set_text(self.status, value);
    }

    fn physical_inches(&self) -> Result<f64, String> {
        text(self.physical)
            .trim()
            .parse::<f64>()
            .map_err(|_| "Enter a valid physical diagonal.".into())
    }

    fn display(&self) -> Result<Display, String> {
        if let Some(target) = self.target.as_ref() {
            target.display()
        } else {
            Display::of(self.host)
        }
    }

    fn preview_display(&self) -> Result<Display, String> {
        if let Some(target) = self.target.as_ref() {
            if !target.valid() || !resizable_window(target.hwnd) {
                return Err("Target closed or is no longer a resizable window.".into());
            }
            Display::geometry_of(target.hwnd)
        } else {
            Display::geometry_of(self.host)
        }
    }

    fn sizing(&self) -> Result<Sizing, String> {
        // SAFETY: size mode is our own combobox.
        let index = unsafe { SendMessageW(self.size_mode, CB_GETCURSEL, 0, 0) };
        if index == 0 {
            let inches = text(self.desired).trim().parse::<f64>()
                .map_err(|_| "Enter a valid target diagonal.")?;
            if !inches.is_finite() || inches <= 0.0 || inches > 300.0 {
                return Err("Target diagonal must be between 0 and 300 inches.".into());
            }
            Ok(Sizing::Inches(inches))
        } else if index == PRESETS.len() as isize + 1 {
            let width = text(self.pixel_width).trim().parse::<u32>()
                .map_err(|_| "Enter a positive pixel width.")?;
            let height = text(self.pixel_height).trim().parse::<u32>()
                .map_err(|_| "Enter a positive pixel height.")?;
            if width == 0 || height == 0 {
                return Err("Pixel dimensions must be positive.".into());
            }
            Ok(Sizing::Pixels(width, height))
        } else {
            let (_, width, height) = PRESETS.get(
                usize::try_from(index - 1).map_err(|_| "Choose a sizing mode.")?
            ).ok_or("Choose a sizing mode.")?;
            Ok(Sizing::Pixels(*width, *height))
        }
    }

    fn region_for(&self, display: &Display) -> Result<Rect, String> {
        let region = match self.sizing()? {
            Sizing::Inches(inches) => centered_region(display.bounds, self.physical_inches()?, inches)
                .map_err(|e| e.to_string())?,
            Sizing::Pixels(width, height) => centered_pixels(display.bounds, width, height)
                .ok_or("Selected resolution exceeds the monitor's native dimensions.")?,
        };
        let work = display.work;
        if region.x < work.left || region.y < work.top
            || i64::from(region.x) + i64::from(region.width) > i64::from(work.right)
            || i64::from(region.y) + i64::from(region.height) > i64::from(work.bottom)
        {
            return Err("Region overlaps the taskbar/work area. Choose a smaller size.".into());
        }
        Ok(region)
    }

    fn region(&self) -> Result<Rect, String> {
        self.region_for(&self.display()?)
    }

    fn mode_changed(&mut self) {
        // SAFETY: all controls belong to our GUI thread.
        unsafe {
            let index = SendMessageW(self.size_mode, CB_GETCURSEL, 0, 0);
            let custom_index = PRESETS.len() as isize + 1;
            let custom = index == custom_index;
            if self.previous_size_mode == custom_index && !custom {
                self.custom_pixels = (text(self.pixel_width), text(self.pixel_height));
            }
            if custom && self.previous_size_mode != custom_index {
                set_text(self.pixel_width, &self.custom_pixels.0);
                set_text(self.pixel_height, &self.custom_pixels.1);
            }
            if self.previous_size_mode == 0 && index != 0 {
                self.last_inches = text(self.desired);
            }
            if index == 0 && self.previous_size_mode != 0 {
                set_text(self.desired, &self.last_inches);
            }
            self.previous_size_mode = index;
            set_text(self.desired_caption, if index == 0 { "Desired size (inches)" } else { "Estimated size (inches)" });
            for &field in &self.pixel_controls {
                ShowWindow(field, if custom { SW_SHOW } else { SW_HIDE });
            }
            EnableWindow(self.desired, (index == 0) as i32);
            EnableWindow(self.pixel_width, custom as i32);
            EnableWindow(self.pixel_height, custom as i32);
            if index > 0 && !custom {
                if let Some((_, width, height)) = PRESETS.get((index - 1) as usize) {
                    set_text(self.pixel_width, &width.to_string());
                    set_text(self.pixel_height, &height.to_string());
                }
            }
        }
    }

    fn save_default(&self) -> Result<String, String> {
        let physical = self.physical_inches()?;
        let display = self.display().or_else(|_| Display::of(self.host))?;
        display.ppi(physical)?;
        let sizing = self.sizing()?;
        Preferences { physical, sizing }.save()?;
        Ok("Default saved on this PC for this Windows user. No cloud sync.".into())
    }

    fn fit_selected(&mut self) -> Result<String, String> {
        let index = unsafe { SendMessageW(self.window_list, LB_GETCURSEL, 0, 0) };
        let choice = usize::try_from(index).ok().and_then(|i| self.choices.get(i))
            .ok_or("Choose an application from the list first.")?;
        if !self.target.as_ref().is_some_and(|target| {
            target.valid() && target.hwnd == choice.hwnd && target.process == choice.process && target.thread == choice.thread
        }) {
            self.select_window()?;
        }
        let display = self.display()?;
        let region = self.region_for(&display)?;
        let ppi = display.ppi(self.physical_inches()?)?;
        let target = self.target.as_mut().ok_or("Choose an application first.")?;
        if normal_window(target.hwnd) {
            return target.fit(region, ppi);
        }
        target.save_placement()?;
        // SAFETY: the target has a validated identity and original placement.
        // Start the timer before posting the restore request.
        if unsafe { SetTimer(self.host, FIT_TIMER, 50, None) } == 0 {
            return Err(last_error("Cannot start fit timer"));
        }
        if unsafe { ShowWindowAsync(target.hwnd, SW_RESTORE) } == 0 {
            unsafe { KillTimer(self.host, FIT_TIMER) };
            return Err(last_error("Cannot restore selected window"));
        }
        self.pending_fit = Some((region, ppi, display.handle, Instant::now()));
        Ok("Restoring selected window before fitting...".into())
    }

    fn cancel_fit(&mut self) {
        self.pending_fit = None;
        // SAFETY: own GUI timer.
        unsafe { KillTimer(self.host, FIT_TIMER) };
    }

    fn check_fit(&mut self) {
        let Some((region, ppi, monitor, started)) = self.pending_fit else { return; };
        let result = if let Some(target) = self.target.as_mut() {
            if !target.valid() || started.elapsed() > Duration::from_secs(3) {
                Err("Fit timed out or window closed. Restore remains available.".into())
            } else if !normal_window(target.hwnd) {
                return;
            } else if unsafe { MonitorFromWindow(target.hwnd, MONITOR_DEFAULTTONEAREST) } != monitor {
                Err("Window moved to another monitor. Restore and try again.".into())
            } else {
                target.fit(region, ppi)
            }
        } else {
            Err("Selected window is missing.".into())
        };
        self.cancel_fit();
        self.message(&result.unwrap_or_else(|e| e));
    }

    fn clear_ruler(&mut self) {
        self.ruler = None;
        // SAFETY: bar is our own child window.
        unsafe { ShowWindow(self.bar, SW_HIDE) };
        set_text(self.ruler_label, "Show ruler on target monitor.");
    }

    fn show_ruler(&mut self) -> Result<String, String> {
        self.clear_ruler();
        let display = self.display()?;
        let ppi = display.ppi(self.physical_inches()?)?;
        // SAFETY: monitor handle queries and client rect use valid GUI handles/storage.
        unsafe {
            if MonitorFromWindow(self.host, MONITOR_DEFAULTTONEAREST) != display.handle {
                return Err("Move Inchception onto the target monitor first.".into());
            }
            let mut client = RECT::default();
            if GetClientRect(self.host, &mut client) == 0 {
                return Err(last_error("Cannot read ruler space"));
            }
            let margin = 24 * self.scale / 96;
            let available = (client.right - 2 * margin).min(344 * self.scale / 96).min(display.bounds.width as i32);
            if available < 20 {
                return Err("Not enough space to draw a ruler.".into());
            }
            let pixels = (ppi * 10.0 / 2.54)
                .round()
                .clamp(20.0, f64::from(available)) as i32;
            if SetWindowPos(
                self.bar,
                null_mut(),
                margin,
                672 * self.scale / 96,
                pixels,
                (5 * self.scale / 96).max(3),
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            ) == 0
            {
                return Err(last_error("Cannot draw ruler"));
            }
            let bar = outer_rect(self.bar)?;
            let right = i64::from(display.bounds.x) + i64::from(display.bounds.width);
            let bottom = i64::from(display.bounds.y) + i64::from(display.bounds.height);
            if bar.left < display.bounds.x
                || bar.top < display.bounds.y
                || i64::from(bar.right) > right
                || i64::from(bar.bottom) > bottom
            {
                self.clear_ruler();
                return Err("Move Inchception fully onto the target monitor.".into());
            }
            let actual = u32::try_from(i64::from(bar.right) - i64::from(bar.left))
                .map_err(|_| "Invalid ruler width")?;
            self.ruler = Some(Ruler {
                monitor: display.handle,
                bounds: display.bounds,
                interface: display.interface,
                pixels: actual,
            });
            let expected = f64::from(actual) * 2.54 / ppi;
            set_text(
                self.ruler_label,
                &format!("Reference: {actual} px; expected {expected:.2} cm. Measure black bar."),
            );
        }
        Ok("Measure the bar end to end; enter actual cm and click Calibrate.".into())
    }

    fn calibrate(&mut self) -> Result<String, String> {
        let display = self.display()?;
        let ruler = self.ruler.as_ref().ok_or("Click Show ruler first.")?;
        let bar = outer_rect(self.bar)?;
        // SAFETY: monitor handle queries do not dereference Rust pointers.
        let bar_monitor = unsafe { MonitorFromWindow(self.bar, MONITOR_DEFAULTTONEAREST) };
        if ruler.monitor != display.handle
            || ruler.bounds != display.bounds
            || ruler.interface != display.interface
            || bar_monitor != display.handle
            || bar.left < display.bounds.x
            || bar.top < display.bounds.y
            || i64::from(bar.right) > i64::from(display.bounds.x) + i64::from(display.bounds.width)
            || i64::from(bar.bottom)
                > i64::from(display.bounds.y) + i64::from(display.bounds.height)
            || i64::from(bar.right) - i64::from(bar.left) != i64::from(ruler.pixels)
        {
            self.clear_ruler();
            return Err("Monitor or ruler changed. Show the ruler again.".into());
        }
        let cm = text(self.measurement)
            .trim()
            .parse::<f64>()
            .map_err(|_| "Enter the measured length in centimetres.")?;
        let inches = calibrated_diagonal(display.bounds, ruler.pixels, cm)
            .ok_or("Invalid calibration measurement.")?;
        set_text(self.physical, &format!("{inches:.6}"));
        let saved = display.save(inches);
        set_text(
            self.source,
            "Size source: ruler measurement (square pixels assumed)",
        );
        self.clear_ruler();
        let ppi = display.ppi(inches)?;
        match saved {
            Ok(()) => Ok(format!(
                "Calibrated: {inches:.3} in, {ppi:.2} PPI. Saved for this monitor and resolution."
            )),
            Err(error) => Ok(format!(
                "Calibrated: {inches:.3} in, {ppi:.2} PPI. Session only: {error}"
            )),
        }
    }

    fn disable_virtual(&mut self) {
        if self.virtual_max.take().is_some() {
            // SAFETY: timer belongs to the GUI thread's own window.
            unsafe { KillTimer(self.host, VIRTUAL_TIMER) };
        }
        EVENT_PENDING.with(|pending| pending.set(false));
        set_text(self.virtual_status, "Virtual maximize: off");
    }

    fn enable_virtual(&mut self) -> Result<String, String> {
        if self.virtual_max.is_some() {
            return Ok("Virtual maximize is already enabled.".into());
        }
        let region = self.region()?;
        let target = self.target.as_ref().ok_or("Select a window first.")?;
        if target.original.is_none() || !frame_matches(target.hwnd, region) {
            return Err("Fit the selected window before enabling virtual maximize.".into());
        }
        let display = target.display()?;
        let ppi = display.ppi(self.physical_inches()?)?;
        // SAFETY: timer is registered on our own live GUI window.
        if unsafe { SetTimer(self.host, VIRTUAL_TIMER, IDLE_INTERVAL, None) } == 0 {
            return Err(last_error("Cannot start virtual maximize timer"));
        }
        let events = WindowEvents::subscribe(target);
        let event_driven = events.is_some();
        self.virtual_max = Some(VirtualMaximize {
            monitor: display.handle,
            host: display.bounds,
            region,
            ppi,
            phase: MaximizePhase::Ready,
            attempts: Vec::new(),
            completed: 0,
            events,
            timer_interval: IDLE_INTERVAL,
        });
        let mode = if event_driven { "events" } else { "timer fallback" };
        set_text(self.virtual_status, &format!("Virtual maximize: on ({mode})"));
        Ok("Use the selected window's normal maximize button. Restore ends the session.".into())
    }

    fn virtual_tick(&mut self) -> Result<(), String> {
        let Some(session) = self.virtual_max.as_mut() else {
            return Ok(());
        };
        let target = self.target.as_mut().ok_or("No selected window.")?;
        if !target.valid() || target.original.is_none() {
            return Err("Target closed or original placement is unavailable.".into());
        }
        // SAFETY: Win32 validates opaque window handles; no Rust pointers escape.
        let (monitor, minimized, maximized, visible) = unsafe {
            (
                MonitorFromWindow(target.hwnd, MONITOR_DEFAULTTONEAREST),
                IsIconic(target.hwnd) != 0,
                IsZoomed(target.hwnd) != 0,
                IsWindowVisible(target.hwnd) != 0,
            )
        };
        if minimized {
            // A minimized window can report a different monitor. Suspend rather
            // than cancel; a later restored window is validated again.
            session.phase = MaximizePhase::Ready;
            return Ok(());
        }
        if monitor != session.monitor || !visible || !session.display_unchanged() {
            return Err("Target moved, became hidden, or display geometry changed.".into());
        }

        // A short DWM/window-state transition after SetWindowPos is normal.
        // Confirm the frame on later ticks, not in the same API call.
        if let MaximizePhase::Settling { since, retried } = session.phase {
            if !maximized && frame_matches(target.hwnd, session.region) {
                session.phase = MaximizePhase::Ready;
                session.completed = session.completed.saturating_add(1);
                set_text(
                    self.virtual_status,
                    &format!(
                        "Virtual maximize: on ({} successful; {})",
                        session.completed,
                        if session.events.is_some() {
                            "events"
                        } else {
                            "timer fallback"
                        }
                    ),
                );
                return Ok(());
            }
            if maximized {
                // A fresh user maximize or an application that maximizes itself.
                // The rolling request limit below prevents an endless loop.
                session.phase = MaximizePhase::Ready;
            } else if since.elapsed() >= Duration::from_secs(1) {
                if retried {
                    return Err("Application refused the requested workspace bounds.".into());
                }
                target.fit(session.region, session.ppi)?;
                session.phase = MaximizePhase::Settling {
                    since: Instant::now(),
                    retried: true,
                };
                return Ok(());
            } else {
                return Ok(());
            }
        }

        if let MaximizePhase::Restoring(started) = session.phase {
            if started.elapsed() > Duration::from_secs(3) {
                return Err("The application did not leave native maximize.".into());
            }
            if maximized {
                return Ok(());
            }
            target.fit(session.region, session.ppi)?;
            session.phase = MaximizePhase::Settling {
                since: Instant::now(),
                retried: false,
            };
            return Ok(());
        }

        if !maximized {
            return Ok(());
        }
        // Permit repeated deliberate maximize clicks. Only stop a sustained
        // loop: more than eight native restore requests within ten seconds.
        let now = Instant::now();
        session
            .attempts
            .retain(|attempt| now.duration_since(*attempt) < Duration::from_secs(10));
        if session.attempts.len() >= 8 {
            return Err("Too many maximize requests; stopped to avoid a resize loop.".into());
        }
        // SAFETY: post a restore request to the validated selected window only.
        if unsafe { ShowWindowAsync(target.hwnd, SW_RESTORE) } == 0 {
            return Err(last_error("Cannot request normal window state"));
        }
        session.phase = MaximizePhase::Restoring(now);
        session.attempts.push(now);
        Ok(())
    }

    fn adjust_virtual_timer(&mut self) -> Result<(), String> {
        let Some(session) = self.virtual_max.as_mut() else {
            return Ok(());
        };
        let interval = if matches!(session.phase, MaximizePhase::Ready) {
            IDLE_INTERVAL
        } else {
            TRANSITION_INTERVAL
        };
        if interval != session.timer_interval {
            // SAFETY: replacing our own timer ID on the GUI thread is supported.
            if unsafe { SetTimer(self.host, VIRTUAL_TIMER, interval, None) } == 0 {
                return Err(last_error("Cannot update virtual maximize timer"));
            }
            session.timer_interval = interval;
        }
        Ok(())
    }

    fn check_virtual(&mut self) {
        if self.virtual_max.is_some()
            && self.matte.is_some()
            && self.target.as_ref().is_some_and(|target| {
                // SAFETY: query only the validated selected HWND.
                target.valid() && unsafe { IsZoomed(target.hwnd) != 0 }
            })
        {
            self.disable_matte(true);
        }
        if let Err(error) = self.virtual_tick().and_then(|()| self.adjust_virtual_timer()) {
            self.disable_virtual();
            self.disable_matte(true);
            set_text(self.virtual_status, &format!("Virtual maximize: stopped - {error}"));
            self.message("Restore remains available. Fit and enable again to retry.");
        }
    }

    fn enable_workspace(&mut self) -> Result<String, String> {
        if self.workspace.is_some() {
            return Err("Workspace already active or restoration pending. Disable first.".into());
        }
        if self.target.as_ref().is_some_and(|target| target.original.is_some()) {
            return Err("Restore the fitted window before enabling workspace mode.".into());
        }
        // Match the monitor used by the preview. If a window is selected,
        // its monitor is the workspace monitor; otherwise use this panel.
        let display = self.display()?;
        let physical = self.physical_inches()?;
        display.ppi(physical)?;
        let region = self.region_for(&display)?;
        let mut workspace = Workspace::new(self.host, &display, region)?;
        // SAFETY: timer belongs to the GUI thread. Drop releases the hotkey
        // if timer registration fails before any windows are modified.
        if unsafe { SetTimer(self.host, WORKSPACE_TIMER, 250, None) } == 0 {
            return Err(last_error("Cannot start workspace timer"));
        }
        self.target = None;
        self.clear_ruler();
        set_text(self.selected, &format!("Workspace display: {} × {} px", display.bounds.width, display.bounds.height));
        workspace.tick();
        set_text(self.workspace_status, &workspace.status());
        self.workspace = Some(workspace);
        Ok("Workspace active. Ctrl+Alt+Backspace stops and restores. Matte is optional.".into())
    }

    fn stop_workspace(&mut self, reveal: bool) -> Result<String, String> {
        self.disable_matte(reveal);
        // SAFETY: this timer is owned by our GUI thread.
        unsafe { KillTimer(self.host, WORKSPACE_TIMER) };
        let Some(mut workspace) = self.workspace.take() else {
            return Ok("Workspace is off.".into());
        };
        let report = workspace.stop();
        set_text(self.workspace_status, &workspace.status());
        if workspace.has_pending_restore() {
            self.workspace = Some(workspace);
        } else {
            set_text(self.selected, "No window selected");
        }
        report
    }

    fn check_workspace(&mut self) {
        let Some(workspace) = self.workspace.as_mut() else {
            return;
        };
        if !workspace.display_unchanged() {
            let report = self.stop_workspace(true).unwrap_or_else(|e| e);
            self.message(&format!("Display changed. {report}"));
            return;
        }
        workspace.tick();
        let status = workspace.status();
        if text(self.workspace_status) != status {
            set_text(self.workspace_status, &status);
        }
    }

    fn disable_matte(&mut self, reveal: bool) {
        if self.matte.take().is_some() {
            // SAFETY: timer and window belong to the GUI thread.
            unsafe {
                KillTimer(self.host, MATTE_TIMER);
                if reveal {
                    ShowWindow(self.host, SW_RESTORE);
                }
            }
        }
    }

    fn enable_matte(&mut self) -> Result<String, String> {
        if self.matte.is_some() {
            return Err("Matte is already active. Press Ctrl+Alt+M to disable.".into());
        }
        let (host, region) = if let Some(workspace) = self.workspace.as_ref() {
            if !workspace.active() || !workspace.display_unchanged() {
                return Err("Workspace is not active.".into());
            }
            (workspace.host, workspace.region)
        } else {
            let region = self.region()?;
            let target = self.target.as_ref().ok_or("Select a window first.")?;
            if target.original.is_none() {
                return Err("Fit the target window before enabling matte.".into());
            }
            let display = target.display()?;
            if !frame_matches(target.hwnd, region) {
                return Err("Fit the window to the current region before enabling matte.".into());
            }
            (display.bounds, region)
        };
        self.clear_ruler();
        let matte = Matte::enable(self.host, host, region)?;
        // SAFETY: register watchdog on our own live GUI window. If this fails,
        // local matte ownership drops every overlay and releases the hotkey.
        if unsafe { SetTimer(self.host, MATTE_TIMER, 500, None) } == 0 {
            return Err(last_error("Cannot start matte safety timer"));
        }
        self.matte = Some(matte);
        // SAFETY: minimize our own control window, not the target.
        unsafe { ShowWindow(self.host, SW_MINIMIZE) };
        Ok("Matte active. Click floating Restore to exit; Ctrl+Alt+M removes matte only.".into())
    }

    fn check_matte(&mut self) {
        let Some(matte) = self.matte.as_ref() else {
            return;
        };
        let valid = if let Some(workspace) = self.workspace.as_ref() {
            workspace.active() && workspace.display_unchanged()
        } else {
            self.target.as_ref().is_some_and(|target| {
                target.valid() && resizable_window(target.hwnd)
                    && Display::geometry_of(target.hwnd).is_ok_and(|display| display.bounds == matte.host
                        && matte.region.x >= display.work.left && matte.region.y >= display.work.top
                        && i64::from(matte.region.x) + i64::from(matte.region.width) <= i64::from(display.work.right)
                        && i64::from(matte.region.y) + i64::from(matte.region.height) <= i64::from(display.work.bottom))
                    && frame_matches(target.hwnd, matte.region)
            })
        };
        if !valid {
            self.disable_matte(true);
            self.message("Matte removed: target or display geometry changed.");
        } else if let Err(error) = matte.keep_restore_visible() {
            self.disable_matte(true);
            self.message(&format!("Matte removed: {error}"));
        }
    }

    fn sync_mode_buttons(&self) {
        // Do not allow geometry edits or a new selection while a session
        // depends on the captured region. Restore is deliberately never locked.
        let locked = self.workspace.is_some() || self.virtual_max.is_some()
            || self.matte.is_some() || self.pending_fit.is_some();
        if self.sizing_locked.replace(locked) != locked {
            // SAFETY: all controls are owned by this GUI thread.
            unsafe {
                for field in [self.physical, self.size_mode, self.window_list, self.measurement] {
                    EnableWindow(field, (!locked) as i32);
                }
                let index = SendMessageW(self.size_mode, CB_GETCURSEL, 0, 0);
                EnableWindow(self.desired, (!locked && index == 0) as i32);
                let custom = index == PRESETS.len() as isize + 1;
                for field in [self.pixel_width, self.pixel_height] {
                    EnableWindow(field, (!locked && custom) as i32);
                }
                for id in [SAVE_DEFAULT, PREVIEW, FIT, DETECT, RULER, CALIBRATE, REFRESH] {
                    let control = GetDlgItem(self.host, id as i32);
                    if !control.is_null() { EnableWindow(control, (!locked) as i32); }
                }
            }
        }
        // Buttons reflect authoritative session state, including watchdog and hotkey changes.
        for (id, label) in [
            (WORKSPACE_ON, match self.workspace.as_ref() {
                Some(workspace) if !workspace.active() => "Retry workspace restore",
                Some(_) => "Restore workspace",
                None => "Enable workspace",
            }),
            (MATTE_ON, if self.matte.is_some() { "Black matte: On" } else { "Black matte: Off" }),
            (VIRTUAL_ON, if self.virtual_max.is_some() { "Virtual maximize: On" } else { "Virtual maximize: Off" }),
        ] {
            // SAFETY: child controls are owned by this GUI thread.
            let button = unsafe { GetDlgItem(self.host, id as i32) };
            if !button.is_null() && text(button) != label {
                set_text(button, label);
                // The native button remains keyboard-operable; redraw its switch state.
                unsafe { InvalidateRect(button, null(), 0) };
            }
        }
    }

    fn action(&mut self, id: usize) -> Result<String, String> {
        if id == ADVANCED { return self.toggle_advanced(); }
        let id = match id {
            WORKSPACE_ON if self.workspace.is_some() => WORKSPACE_OFF,
            MATTE_ON if self.matte.is_some() => MATTE_OFF,
            VIRTUAL_ON if self.virtual_max.is_some() => VIRTUAL_OFF,
            _ => id,
        };
        if self.pending_fit.is_some() && id != RESTORE {
            return Err("Wait for the selected window to finish restoring, or click Restore.".into());
        }
        if id == WORKSPACE_OFF || (id == RESTORE && self.workspace.is_some()) {
            return self.stop_workspace(true);
        }
        if self.workspace.is_some() && !matches!(id, MATTE_ON | MATTE_OFF) {
            return Err("Disable workspace mode before changing settings.".into());
        }
        if id == MATTE_OFF {
            self.disable_matte(true);
            return Ok("Matte off. Window size unchanged.".into());
        }
        if id == VIRTUAL_OFF {
            self.disable_virtual();
            return Ok("Virtual maximize off. Window size unchanged.".into());
        }
        if self.matte.is_some() && id != RESTORE {
            return Err("Disable matte with Ctrl+Alt+M before changing settings.".into());
        }
        if self.virtual_max.is_some() && !matches!(id, RESTORE | MATTE_ON | VIRTUAL_ON) {
            return Err("Disable virtual maximize before changing workspace settings.".into());
        }
        match id {
            REFRESH => self.refresh_windows(),
            PICK => self.select_window(),
            PREVIEW => {
                let r = self.region()?;
                let ppi = self.display()?.ppi(self.physical_inches()?)?;
                let (cm_w, cm_h, diagonal) = physical_dimensions(r.width, r.height, ppi)
                    .ok_or("Cannot calculate physical dimensions.")?;
                Ok(format!(
                    "Preview: {} x {} px at ({}, {}). {:.2} x {:.2} cm; {:.2} in; {:.2} PPI (estimated).",
                    r.width, r.height, r.x, r.y, cm_w, cm_h, diagonal, ppi
                ))
            }
            FIT => self.fit_selected(),
            SAVE_DEFAULT => self.save_default(),
            DETECT => {
                let display = self.display()?;
                let inches = display
                    .reported_inches()
                    .ok_or("EDID size unavailable. Enter the size or use the ruler.")?;
                set_text(self.physical, &format!("{inches:.6}"));
                set_text(
                    self.source,
                    "Size source: EDID estimate; verify using ruler",
                );
                self.clear_ruler();
                self.action(PREVIEW)
            }
            RULER => self.show_ruler(),
            CALIBRATE => self.calibrate(),
            MATTE_ON => self.enable_matte(),
            WORKSPACE_ON => self.enable_workspace(),
            VIRTUAL_ON => self.enable_virtual(),
            RESTORE => {
                self.cancel_fit();
                self.disable_virtual();
                self.disable_matte(true);
                self.target.as_mut().ok_or("No target selected.")?.restore()
            }
            _ => Ok("".into()),
        }
    }

    fn refresh_windows(&mut self) -> Result<String, String> {
        // Release stale identity when a selected application closes.
        // Active sessions retain their own watchdog/restore responsibilities.
        if self.pending_fit.is_none() && self.virtual_max.is_none() && self.matte.is_none()
            && self.workspace.is_none() && self.target.as_ref().is_some_and(|target| !target.valid())
        {
            self.target = None;
            self.clear_ruler();
            set_text(self.selected, "No window selected");
        }
        let choices = window_choices()?;
        let count = choices.len();
        if self.choices != choices {
            // SAFETY: listbox belongs to our GUI thread; preserve selected HWND/PID/TID.
            let previous = unsafe { SendMessageW(self.window_list, LB_GETCURSEL, 0, 0) };
            let identity = usize::try_from(previous).ok().and_then(|i| self.choices.get(i))
                .map(|c| (c.hwnd, c.process, c.thread));
            let old_top = unsafe { SendMessageW(self.window_list, LB_GETTOPINDEX, 0, 0) };
            let top_identity = usize::try_from(old_top).ok().and_then(|i| self.choices.get(i))
                .map(|c| (c.hwnd, c.process, c.thread));
            let labels = windows_app_rows::replace_rows(&choices);
            unsafe {
                SendMessageW(self.window_list, WM_SETREDRAW, 0, 0);
                SendMessageW(self.window_list, LB_RESETCONTENT, 0, 0);
            }
            let mut failed = false;
            for label in labels {
                let label = wide(&label);
                if unsafe { SendMessageW(self.window_list, LB_ADDSTRING, 0, label.as_ptr() as LPARAM) } < 0 {
                    failed = true;
                    break;
                }
            }
            if failed {
                unsafe { SendMessageW(self.window_list, LB_RESETCONTENT, 0, 0); }
                self.choices.clear();
                windows_app_rows::replace_rows(&[]);
            } else {
                self.choices = choices;
                if let Some(index) = self.choices.iter().position(|c| Some((c.hwnd, c.process, c.thread)) == identity) {
                    unsafe { SendMessageW(self.window_list, LB_SETCURSEL, index, 0) };
                }
                if let Some(index) = self.choices.iter().position(|c| Some((c.hwnd, c.process, c.thread)) == top_identity) {
                    unsafe { SendMessageW(self.window_list, LB_SETTOPINDEX, index, 0) };
                }
            }
            unsafe {
                SendMessageW(self.window_list, WM_SETREDRAW, 1, 0);
                InvalidateRect(self.window_list, null(), 1);
            }
            if failed { return Err("Cannot populate application list.".into()); }
        }
        let label = format!("{} open window{} · Auto-refresh", count, if count == 1 { "" } else { "s" });
        if text(self.list_count) != label { set_text(self.list_count, &label); }
        Ok("Choose an application, then Fit window.".into())
    }

    fn select_window(&mut self) -> Result<String, String> {
        if self.target.as_ref().is_some_and(|t| t.valid() && t.original.is_some()) {
            return Err("Restore the fitted window before selecting another.".into());
        }
        // SAFETY: this is our own live listbox; LB_GETCURSEL returns an index.
        let index = unsafe { SendMessageW(self.window_list, LB_GETCURSEL, 0, 0) };
        let choice = usize::try_from(index)
            .ok()
            .and_then(|i| self.choices.get(i))
            .ok_or("Choose a window from the list first.")?;
        if !choice.resizable {
            return Err("This application is listed but does not support resizing.".into());
        }
        let hwnd = choice.hwnd;
        let mut process = 0;
        // SAFETY: process is writable and HWND is opaque; revalidate before capture.
        let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut process) };
        if thread != choice.thread || process != choice.process || text(hwnd) != choice.title {
            return Err("Window changed since refresh. Click Refresh and select again.".into());
        }
        // Drop the previous marker before capturing a new one, including reselecting
        // the same HWND; otherwise Drop could remove the new target's marker.
        self.target = None;
        self.clear_ruler();
        set_text(self.selected, "No window selected");
        let target = Target::capture(self.host, hwnd)?;
        let display = target.display()?;
        set_text(self.selected, &format!("Target: {}", text(target.hwnd)));
        if let Some(inches) = display.load() {
            set_text(self.physical, &format!("{inches:.6}"));
            set_text(
                self.source,
                "Size source: saved ruler calibration (editable)",
            );
        } else {
            set_text(self.source, "Size source: manual; Detect EDID or use ruler");
        }
        self.target = Some(target);
        Ok(format!("Selected: {}. Click Fit window or Preview.", text(hwnd)))
    }

    fn close(&mut self) -> bool {
        self.cancel_fit();
        if self.workspace.is_some() {
            if let Err(error) = self.stop_workspace(false) {
                // SAFETY: valid UTF-16 message and our own GUI owner.
                if unsafe {
                    MessageBoxW(
                        self.host,
                        wide(&format!("{error}\nExit without completing restoration?")).as_ptr(),
                        wide("Inchception").as_ptr(),
                        MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                    )
                } != IDYES {
                    return false;
                }
            }
        }
        self.disable_virtual();
        self.disable_matte(false);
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
        WM_PAINT => {
            APP.with(|slot| {
                let state = slot.try_borrow().ok();
                let app = state.as_ref().and_then(|slot| slot.as_ref());
                // Painting never calls the window-management backend.
                windows_appearance::paint(hwnd, app.map_or(96, |app| app.scale),
                    app.is_some_and(|app| app.advanced_open), app.and_then(|app| app.preview_geometry),
                    app.map_or("", |app| app.preview_diagonal.as_str()));
            });
            return 0;
        }
        WM_DRAWITEM => {
            if windows_appearance::draw_button(lparam, WORKSPACE_ON, [MATTE_ON, VIRTUAL_ON]) || windows_app_rows::draw_row(lparam) { return 1; }
        }
        WM_ERASEBKGND => {
            // The parent paint routine fills the entire invalid region.
            return 1;
        }
        WM_SYSCOLORCHANGE | WM_THEMECHANGED => {
            APP.with(|slot| {
                if let Ok(slot) = slot.try_borrow() {
                    if let Some(app) = slot.as_ref() {
                        windows_theme::apply(hwnd, app.appearance_mode);
                    }
                }
            });
        }
        WM_CTLCOLORLISTBOX => {
            // The owner-drawn application list is themed. Other listboxes
            // belong to native dropdowns and keep their native palette.
            if unsafe { GetDlgCtrlID(lparam as HWND) } == WINDOW_LIST as i32 {
                unsafe {
                    SetBkColor(wparam as HDC, windows_theme::color(COLOR_WINDOW));
                    SetTextColor(wparam as HDC, windows_theme::color(COLOR_WINDOWTEXT));
                }
                return windows_theme::brush(COLOR_WINDOW) as LRESULT;
            }
        }
        WM_CTLCOLOREDIT => {
            // Keep standard combo-box internals native for dropdown/caret compatibility.
            // Standalone numeric fields receive the application palette.
            let field = unsafe { GetDlgCtrlID(lparam as HWND) };
            if matches!(field as usize, WIDTH_FIELD | HEIGHT_FIELD) {
                unsafe {
                    SetBkColor(wparam as HDC, windows_theme::color(COLOR_WINDOW));
                    SetTextColor(wparam as HDC, windows_theme::color(COLOR_WINDOWTEXT));
                }
                return windows_theme::brush(COLOR_WINDOW) as LRESULT;
            }
        }
        WM_CTLCOLORSTATIC => {
            // Use the window background for text labels, but preserve the
            // system's disabled/read-only edit control treatment.
            // SAFETY: the message supplies a live HDC and child HWND.
            unsafe {
                let mut class = [0u16; 16];
                let len = GetClassNameW(lparam as HWND, class.as_mut_ptr(), class.len() as i32);
                if len > 0 && String::from_utf16_lossy(&class[..len as usize]).eq_ignore_ascii_case("Static") {
                    let dc = wparam as HDC;
                    SetBkColor(dc, windows_theme::color(COLOR_WINDOW));
                    let muted = matches!(GetDlgCtrlID(lparam as HWND), 122..=124);
                    SetTextColor(dc, windows_theme::color(if muted {
                        windows_sys::Win32::Graphics::Gdi::COLOR_GRAYTEXT
                    } else { COLOR_WINDOWTEXT }));
                    return windows_theme::brush(COLOR_WINDOW) as LRESULT;
                }
            }
        }
        WM_COMMAND => {
            let id = wparam & 0xffff;
            let notification = wparam >> 16;
            if id == APPEARANCE_MODE && notification == CBN_SELCHANGE as usize {
                APP.with(|slot| {
                    if let Ok(mut slot) = slot.try_borrow_mut() {
                        if let Some(app) = slot.as_mut() {
                            let index = unsafe { SendMessageW(lparam as HWND, CB_GETCURSEL, 0, 0) };
                            let mode = windows_theme::Mode::from_index(index);
                            app.appearance_mode = mode;
                            windows_theme::apply(app.host, mode);
                            app.message(&match mode.save() {
                                Ok(()) => "Appearance saved on this PC.".into(),
                                Err(error) => format!("Appearance applied, but could not save: {error}"),
                            });
                        }
                    }
                });
                return 0;
            }
            if (matches!(id, WIDTH_FIELD | HEIGHT_FIELD) && notification == EN_CHANGE as usize)
                || (matches!(id, PHYSICAL_FIELD | DESIRED_FIELD) && notification == CBN_EDITCHANGE as usize) {
                APP.with(|slot| { if let Ok(mut slot) = slot.try_borrow_mut() { if let Some(app) = slot.as_mut() { app.update_preview(); } } });
                return 0;
            }
            if matches!(id, PHYSICAL_FIELD | DESIRED_FIELD) && notification == CBN_SELCHANGE as usize {
                // A dropdown selection can precede the edit's text update. Read the
                // selected preset directly; the normal timer also refreshes preview.
                APP.with(|slot| {
                    if let Ok(mut slot) = slot.try_borrow_mut() {
                        if let Some(app) = slot.as_mut() {
                            let (field, presets) = if id == PHYSICAL_FIELD {
                                (app.physical, PHYSICAL_PRESETS)
                            } else {
                                (app.desired, INCH_PRESETS)
                            };
                            let index = unsafe { SendMessageW(field, CB_GETCURSEL, 0, 0) };
                            if let Some(value) = usize::try_from(index).ok().and_then(|i| presets.get(i)) {
                                set_text(field, value);
                            }
                            app.update_preview();
                        }
                    }
                });
                return 0;
            }
            if (id == SIZE_MODE && notification == CBN_SELCHANGE as usize) || (id == WINDOW_LIST && notification == LBN_SELCHANGE as usize) {
                APP.with(|slot| {
                    if let Ok(mut slot) = slot.try_borrow_mut() {
                        if let Some(app) = slot.as_mut() {
                            if id == SIZE_MODE { app.mode_changed(); app.update_preview(); } else {
                                // Highlighting is enough; never disturb an active fitted target.
                                if app.target.as_ref().is_some_and(|target| target.original.is_some()) {
                                    app.message("Restore the fitted window before fitting another.");
                                } else {
                                    let result = app.action(PICK);
                                    app.message(&result.unwrap_or_else(|e| e));
                                    app.update_preview();
                                }
                            }
                        }
                    }
                });
                return 0;
            }
            if matches!(
                id,
                PICK
                    | PREVIEW
                    | FIT
                    | RESTORE
                    | DETECT
                    | RULER
                    | CALIBRATE
                    | MATTE_ON
                    | MATTE_OFF
                    | REFRESH
                    | VIRTUAL_ON
                    | VIRTUAL_OFF
                    | WORKSPACE_ON
                    | WORKSPACE_OFF
                    | SAVE_DEFAULT
                    | ADVANCED
            ) && wparam >> 16 == 0
            {
                APP.with(|slot| {
                    if let Ok(mut slot) = slot.try_borrow_mut() {
                        if let Some(app) = slot.as_mut() {
                            let result = app.action(id);
                            app.message(&result.unwrap_or_else(|e| e));
                            app.sync_mode_buttons();
                            app.update_preview();
                        }
                    }
                });
                return 0;
            }
        }
        windows_matte::RESTORE_EVENT => {
            APP.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    if let Some(app) = slot.as_mut() {
                        if app.matte.as_ref().is_some_and(|matte| {
                            matte.is_restore_source(wparam as HWND)
                        }) {
                            let report = app.action(RESTORE);
                            app.message(&report.unwrap_or_else(|e| e));
                            // SAFETY: restore our own control panel without relying on gestures.
                            unsafe { ShowWindow(app.host, SW_RESTORE) };
                            app.sync_mode_buttons();
                            app.update_preview();
                        }
                    }
                }
            });
            return 0;
        }
        WM_HOTKEY if wparam == windows_workspace::HOTKEY as usize => {
            APP.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    if let Some(app) = slot.as_mut() {
                        let report = app.stop_workspace(true);
                        app.message(&report.unwrap_or_else(|e| e));
                        // SAFETY: reveal our own control window even without matte.
                        unsafe { ShowWindow(app.host, SW_RESTORE) };
                        app.sync_mode_buttons();
                        app.update_preview();
                    }
                }
            });
            return 0;
        }
        WM_TIMER if wparam == LIST_TIMER || wparam == FIT_TIMER => {
            APP.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    if let Some(app) = slot.as_mut() {
                        if wparam == FIT_TIMER {
                            app.check_fit();
                            app.update_preview();
                        } else if app.matte.is_none() && unsafe { IsIconic(app.host) == 0 } {
                            // Refresh cosmetics only when the panel can be seen.
                            // The independent workspace/virtual/matte timers still run.
                            let _ = app.refresh_windows();
                            app.update_preview();
                        }
                        app.sync_mode_buttons();
                    }
                }
            });
            return 0;
        }
        WM_TIMER if wparam == WORKSPACE_TIMER => {
            APP.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    if let Some(app) = slot.as_mut() {
                        app.check_workspace();
                        app.sync_mode_buttons();
                        if app.workspace.is_none() { app.update_preview(); }
                    }
                }
            });
            return 0;
        }
        WM_HOTKEY if wparam == windows_matte::HOTKEY as usize => {
            APP.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    if let Some(app) = slot.as_mut() {
                        app.disable_matte(true);
                        app.sync_mode_buttons();
                        app.update_preview();
                        app.message("Matte off. Window size unchanged.");
                    }
                }
            });
            return 0;
        }
        VIRTUAL_EVENT => {
            EVENT_PENDING.with(|pending| pending.set(false));
            APP.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    if let Some(app) = slot.as_mut() {
                        app.check_virtual();
                        app.sync_mode_buttons();
                        if app.virtual_max.is_none() { app.update_preview(); }
                    }
                }
            });
            return 0;
        }
        WM_TIMER if wparam == VIRTUAL_TIMER => {
            APP.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    if let Some(app) = slot.as_mut() {
                        app.check_virtual();
                        app.sync_mode_buttons();
                        if app.virtual_max.is_none() { app.update_preview(); }
                    }
                }
            });
            return 0;
        }
        WM_TIMER if wparam == MATTE_TIMER => {
            APP.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    if let Some(app) = slot.as_mut() {
                        app.check_matte();
                        app.sync_mode_buttons();
                        if app.matte.is_none() { app.update_preview(); }
                    }
                }
            });
            return 0;
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            APP.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    if let Some(app) = slot.as_mut() {
                        if message == WM_SETTINGCHANGE {
                            windows_theme::apply(hwnd, app.appearance_mode);
                        }
                        if message == WM_DISPLAYCHANGE && app.pending_fit.is_some() {
                            app.cancel_fit();
                            app.message("Display changed during fit. Restore the selected window and retry.");
                        }
                        if app.workspace.as_ref().is_some_and(|workspace| {
                            workspace.active() && (message == WM_DISPLAYCHANGE || !workspace.display_unchanged())
                        }) {
                            let report = app.stop_workspace(true).unwrap_or_else(|e| e);
                            app.message(&format!("Display changed. {report}"));
                        }
                        if app.virtual_max.as_ref().is_some_and(|session| {
                            message == WM_DISPLAYCHANGE || !session.display_unchanged()
                        }) {
                            app.disable_virtual();
                            set_text(app.virtual_status, "Virtual maximize: stopped (display changed)");
                            app.message("Display geometry changed. Fit again before enabling.");
                        }
                        if app.matte.is_some() {
                            if message == WM_DISPLAYCHANGE {
                                app.disable_matte(true);
                                app.message("Matte removed after display geometry changed.");
                            } else {
                                // Theme/other settings changes need not end a valid matte.
                                app.check_matte();
                            }
                        }
                        app.sync_mode_buttons();
                        app.update_preview();
                    }
                }
            });
        }
        WM_MOVE => {
            APP.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    if let Some(app) = slot.as_mut() { app.update_preview(); }
                }
            });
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

// Own the font for the lifetime of the control panel.
struct UiFont(HFONT);

impl Drop for UiFont {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: this is our CreateFontW result, never a stock font.
            unsafe { DeleteObject(self.0) };
        }
    }
}

fn control(
    parent: HWND,
    class: &str,
    label: &str,
    id: usize,
    style: u32,
    bounds: (i32, i32, i32, i32),
    appearance: (i32, HFONT),
) -> Result<HWND, String> {
    let (scale, font) = appearance;
    let (x, y, w, h) = bounds;
    let scaled = |v| v * scale / 96;
    // SAFETY: class/label are valid during creation, parent is our live GUI window,
    // and numeric control IDs are passed as opaque HMENU values.
    unsafe {
        let style = if class == "BUTTON" { style | BS_OWNERDRAW as u32 } else { style };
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
            if font.is_null() { GetStockObject(DEFAULT_GUI_FONT) as usize } else { font as usize },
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
            hIcon: LoadIconW(instance, 1usize as *const u16),
            hbrBackground: GetSysColorBrush(windows_sys::Win32::Graphics::Gdi::COLOR_3DFACE),
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return Err(last_error("Cannot register GUI class"));
        }
        let scale = GetDpiForSystem().max(96) as i32;
        // Segoe UI at 13 logical pixels. Fall back to the stock system font
        // if creation fails, retaining the current native control behavior.
        let font = UiFont(CreateFontW(
            -(13 * scale / 96), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0,
            wide("Segoe UI").as_ptr(),
        ));
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let host = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("Inchception").as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            850 * scale / 96,
            690 * scale / 96,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if host.is_null() {
            return Err(last_error("Cannot create main window"));
        }
        // Explicit borrowed argument types prevent the closure from inferring
        // a single long-lived label borrow across all control creations.
        let add = |class: &str, label: &str, id: usize, style: u32,
                   bounds: (i32, i32, i32, i32)| {
            control(host, class, label, id, style, bounds, (scale, font.0))
        };
        let prefs = Preferences::load().unwrap_or_default();
        let appearance_mode = windows_theme::Mode::load();
        windows_theme::apply(host, appearance_mode);
        let physical_label = prefs.physical.to_string();
        let heading = UiFont(CreateFontW(
            -(17 * scale / 96), 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0,
            wide("Segoe UI").as_ptr(),
        ));
        let section = |label: &str, bounds: (i32, i32, i32, i32)| {
            control(host, "STATIC", label, 0, 0, bounds, (scale, heading.0))
        };
        section("Inchception", (76, 16, 344, 25))?;
        add("STATIC", "A screen within a screen.", 122, 0, (76, 42, 344, 22))?;
        add("STATIC", "Appearance", 122, 0, (574, 29, 90, 24))?;
        let appearance = add("COMBOBOX", "", APPEARANCE_MODE,
            WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32, (670, 24, 136, 180))?;
        for label in ["System", "Light", "Dark"] {
            let value = wide(label);
            if SendMessageW(appearance, CB_ADDSTRING, 0, value.as_ptr() as LPARAM) < 0 {
                return Err("Cannot populate appearance choices.".into());
            }
        }
        SendMessageW(appearance, CB_SETCURSEL, appearance_mode.index(), 0);
        section("Workspace", (24, 85, 344, 24))?;
        section("Applications", (404, 85, 402, 24))?;
        add("STATIC", "Physical display (inches)", 0, 0, (24, 114, 210, 24))?;
        let physical = add("COMBOBOX", "", PHYSICAL_FIELD,
            WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWN as u32 | CBS_AUTOHSCROLL as u32,
            (256, 110, 112, 300))?;
        for value in PHYSICAL_PRESETS {
            let value = wide(value);
            if SendMessageW(physical, CB_ADDSTRING, 0, value.as_ptr() as LPARAM) < 0 {
                return Err("Cannot populate physical display sizes.".into());
            }
        }
        set_text(physical, &physical_label);
        let desired_caption = add("STATIC", "Desired size (inches)", 0, 0, (24, 146, 210, 24))?;
        let desired = add("COMBOBOX", "", DESIRED_FIELD, WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWN as u32 | CBS_AUTOHSCROLL as u32, (256, 142, 112, 300))?;
        for value in INCH_PRESETS {
            let value = wide(value);
            if SendMessageW(desired, CB_ADDSTRING, 0, value.as_ptr() as LPARAM) < 0 {
                return Err("Cannot populate inch presets.".into());
            }
        }
        let size_mode = add("COMBOBOX", "", SIZE_MODE, WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32, (24, 177, 344, 300))?;
        let mut selected_mode = 0;
        let mut desired_value = 32.0;
        let (mut width_value, mut height_value) = (1920, 1080);
        let mut labels = vec!["Size by diagonal (inches)"];
        labels.extend(PRESETS.iter().map(|(label, _, _)| *label));
        labels.push("Custom resolution");
        for label in labels {
            let value = wide(label);
            if SendMessageW(size_mode, CB_ADDSTRING, 0, value.as_ptr() as LPARAM) < 0 {
                return Err("Cannot populate resolution presets.".into());
            }
        }
        match prefs.sizing {
            Sizing::Inches(inches) => desired_value = inches,
            Sizing::Pixels(width, height) => {
                width_value = width;
                height_value = height;
                selected_mode = PRESETS.iter().position(|(_, w, h)| *w == width && *h == height)
                    .map_or(PRESETS.len() + 1, |i| i + 1);
            }
        }
        SendMessageW(size_mode, CB_SETCURSEL, selected_mode, 0);
        let desired_label = desired_value.to_string();
        let width_label = width_value.to_string();
        let height_label = height_value.to_string();
        set_text(desired, &desired_label);
        // Keep the pixel controls out of the default inch-based workspace UI.
        let pixel_caption = add("STATIC", "Custom pixels", 0, 0, (24, 205, 178, 24))?;
        let pixel_width = add("EDIT", &width_label, WIDTH_FIELD, WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32 | ES_RIGHT as u32, (208, 201, 65, 26))?;
        let pixel_times = add("STATIC", "x", 0, 0, (277, 205, 12, 24))?;
        let pixel_height = add("EDIT", &height_label, HEIGHT_FIELD, WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32 | ES_RIGHT as u32, (290, 201, 78, 26))?;
        let pixel_controls = [pixel_caption, pixel_width, pixel_times, pixel_height];
        for &field in &pixel_controls { ShowWindow(field, SW_HIDE); }
        for field in [physical, desired, size_mode, appearance] {
            SendMessageW(field, CB_SETITEMHEIGHT, usize::MAX, (22 * scale / 96) as LPARAM);
        }
        for field in [pixel_width, pixel_height] {
            // EM_SETMARGINS = 0x00d3; EC_LEFTMARGIN | EC_RIGHTMARGIN = 3.
            let margin = (6 * scale / 96).max(1) as u32;
            SendMessageW(field, 0x00d3, 3, (margin | (margin << 16)) as LPARAM);
        }
        add("BUTTON", "Save as default", SAVE_DEFAULT, WS_TABSTOP, (24, 396, 166, 30))?;
        add("BUTTON", "Preview", PREVIEW, WS_TABSTOP, (202, 396, 166, 30))?;
        add("BUTTON", "Enable workspace", WORKSPACE_ON, WS_TABSTOP, (24, 433, 344, 36))?;
        let workspace_status = add("STATIC", "Workspace: off", 0, 0, (24, 510, 344, 34))?;
        let preview_label = add("STATIC", "Choose workspace dimensions", 123, 0, (24, 357, 344, 38))?;
        add("BUTTON", "Advanced display settings  ▸", ADVANCED, WS_TABSTOP, (12, 563, 808, 36))?;
        let source = add("STATIC", "Size source: manual / local default", 0, 0, (24, 617, 344, 24))?;
        let ruler_label = add("STATIC", "Show ruler on target monitor.", 0, 0, (24, 644, 344, 24))?;
        let bar = add("STATIC", "", 0, BLACK_RECT, (24, 672, 1, 5))?;
        ShowWindow(bar, SW_HIDE);
        let detect_button = add("BUTTON", "Detect display size", DETECT, WS_TABSTOP, (404, 617, 195, 30))?;
        let ruler_button = add("BUTTON", "Show ruler", RULER, WS_TABSTOP, (611, 617, 195, 30))?;
        let measurement_label = add("STATIC", "Measured cm:", 0, 0, (404, 665, 100, 24))?;
        let measurement = add("EDIT", "", 0, WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32, (510, 661, 100, 28))?;
        let calibrate_button = add("BUTTON", "Calibrate", CALIBRATE, WS_TABSTOP, (622, 661, 184, 28))?;
        add("BUTTON", "Black matte: Off", MATTE_ON, WS_TABSTOP, (24, 474, 344, 30))?;
        add("STATIC", "Matte: Ctrl+Alt+M | Workspace: Ctrl+Alt+Backspace", 0, 0, (404, 524, 402, 24))?;
        let list_count = add("STATIC", "Open windows", 124, 0, (404, 113, 402, 24))?;
        let window_list = add("LISTBOX", "", WINDOW_LIST, WS_TABSTOP | WS_VSCROLL | LBS_NOTIFY as u32 | LBS_NOINTEGRALHEIGHT as u32 | LBS_OWNERDRAWFIXED as u32 | LBS_HASSTRINGS as u32, (404, 137, 402, 252))?;
        SendMessageW(window_list, LB_SETITEMHEIGHT, 0, (52 * scale / 96) as LPARAM);
        add("BUTTON", "Refresh", REFRESH, WS_TABSTOP, (404, 398, 100, 30))?;
        add("BUTTON", "Fit window", FIT, WS_TABSTOP, (514, 398, 182, 30))?;
        add("BUTTON", "Restore", RESTORE, WS_TABSTOP, (706, 398, 100, 30))?;
        let selected = add("STATIC", "No target selected", 0, 0, (404, 435, 402, 26))?;
        add("BUTTON", "Virtual maximize: Off", VIRTUAL_ON, WS_TABSTOP, (404, 465, 402, 30))?;
        let virtual_status = add("STATIC", "Virtual maximize: off", 0, 0, (404, 501, 402, 24))?;
        let status = add("STATIC", "Choose a size and enable workspace, or choose an application and fit it.", 0, 0, (24, 617, 782, 42))?;
        let advanced = vec![source, ruler_label, detect_button, ruler_button, measurement_label, measurement, calibrate_button];
        for &control in &advanced { ShowWindow(control, SW_HIDE); }
        APP.with(|slot| {
            *slot.borrow_mut() = Some(App {
                host,
                physical,
                desired,
                size_mode,
                pixel_width,
                pixel_height,
                list_count,
                pending_fit: None,
                selected,
                status,
                source,
                bar,
                ruler_label,
                measurement,
                ruler: None,
                matte: None,
                virtual_max: None,
                virtual_status,
                workspace: None,
                workspace_status,
                scale,
                target: None,
                window_list,
                choices: Vec::new(),
                preview_label,
                preview_geometry: None,
                preview_diagonal: String::new(),
                custom_pixels: (width_value.to_string(), height_value.to_string()),
                previous_size_mode: selected_mode as isize,
                desired_caption,
                pixel_controls,
                last_inches: desired_label,
                advanced,
                advanced_open: false,
                appearance_mode,
                sizing_locked: Cell::new(false),
            });
            if let Some(app) = slot.borrow_mut().as_mut() {
                app.mode_changed();
                app.update_preview();
                let result = app.refresh_windows();
                app.message(&result.unwrap_or_else(|e| e));
            }
        });
        if SetTimer(host, LIST_TIMER, 1500, None) == 0 {
            APP.with(|slot| { if let Some(app) = slot.borrow().as_ref() { app.message("Automatic refresh unavailable; use Refresh."); } });
        }
        let outer = outer_rect(host)?;
        let mut client = RECT::default();
        if GetClientRect(host, &mut client) != 0 {
            let height = 664 * scale / 96 + outer.bottom - outer.top - client.bottom;
            SetWindowPos(host, null_mut(), 0, 0, outer.right - outer.left, height,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        ShowWindow(host, SW_SHOW);
        let mut msg = MSG::default();
        loop {
            let result = GetMessageW(&mut msg, null_mut(), 0, 0);
            if result <= 0 {
                APP.with(|slot| {
                    if let Some(mut app) = slot.borrow_mut().take() {
                        app.cancel_fit();
                        let _ = app.stop_workspace(false);
                        app.disable_virtual();
                        app.disable_matte(false);
                        if let Some(target) = app.target.as_mut() {
                            let _ = target.restore();
                        }
                    }
                });
                if result == 0 { windows_theme::release_brushes(); }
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
