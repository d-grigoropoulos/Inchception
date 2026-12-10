//! Windows-only UI and window fit/restore adapter.
//! All HWNDs are opaque OS handles. Calls run on the GUI thread.
use inchception::geometry::{
    FrameInsets, Rect, calibrated_diagonal, centered_region, physical_dimensions,
};
#[path = "windows_matte.rs"]
mod windows_matte;
#[path = "windows_monitor.rs"]
mod windows_monitor;
#[path = "windows_workspace.rs"]
mod windows_workspace;
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_matte::Matte;
use windows_monitor::Display;
use windows_workspace::Workspace;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    COLOR_WINDOW, DEFAULT_GUI_FONT, GetMonitorInfoW, GetStockObject, GetSysColorBrush, HMONITOR,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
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
            if !(normal_window(hwnd) || (workspace && windows_workspace::eligible(hwnd)))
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

    fn display(&self) -> Result<Display, String> {
        if !self.valid() || !normal_window(self.hwnd) {
            return Err("Target closed or is no longer a normal resizable window.".into());
        }
        Display::of(self.hwnd)
    }

    fn region(&self, physical: f64, target: f64) -> Result<Rect, String> {
        let display = self.display()?;
        let region =
            centered_region(display.bounds, physical, target).map_err(|e| e.to_string())?;
        let work = display.work;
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

    fn fit(&mut self, region: Rect, ppi: f64) -> Result<String, String> {
        if !self.valid() || !normal_window(self.hwnd) {
            return Err("Target is no longer a normal resizable window.".into());
        }
        let outer = frame_insets(self.hwnd)?
            .outer_for(region)
            .ok_or("Compensated frame is outside coordinate range.")?;
        let width = i32::try_from(outer.width).map_err(|_| "Width is out of range")?;
        let height = i32::try_from(outer.height).map_err(|_| "Height is out of range")?;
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

struct WindowChoice {
    hwnd: HWND,
    process: u32,
    thread: u32,
    title: String,
}

unsafe extern "system" fn collect_window(hwnd: HWND, data: LPARAM) -> i32 {
    // SAFETY: EnumWindows runs synchronously on this GUI thread; data points
    // to the live vector passed by window_choices, and no reference escapes.
    unsafe {
        if normal_window(hwnd) && hwnd != GetShellWindow() {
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
    choices.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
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
}

impl App {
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
        self.target
            .as_ref()
            .ok_or("Select a window first.")?
            .display()
    }

    fn region(&self) -> Result<Rect, String> {
        let physical = self.physical_inches()?;
        let desired = text(self.desired)
            .trim()
            .parse::<f64>()
            .map_err(|_| "Enter a valid target diagonal.")?;
        self.target
            .as_ref()
            .ok_or("Select a window first.")?
            .region(physical, desired)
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
            let margin = 16 * self.scale / 96;
            let available = (client.right - 2 * margin).min(display.bounds.width as i32);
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
                338 * self.scale / 96,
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
        let display = Display::of(self.host)?;
        let physical = self.physical_inches()?;
        display.ppi(physical)?;
        let desired = text(self.desired)
            .trim()
            .parse::<f64>()
            .map_err(|_| "Enter a valid target diagonal.")?;
        let region = centered_region(display.bounds, physical, desired)
            .map_err(|e| e.to_string())?;
        let mut workspace = Workspace::new(self.host, &display, region)?;
        // SAFETY: timer belongs to the GUI thread. Drop releases the hotkey
        // if timer registration fails before any windows are modified.
        if unsafe { SetTimer(self.host, WORKSPACE_TIMER, 250, None) } == 0 {
            return Err(last_error("Cannot start workspace timer"));
        }
        self.target = None;
        self.clear_ruler();
        set_text(self.selected, "Workspace monitor: Inchception's current display");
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
        set_text(self.workspace_status, &workspace.status());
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
                target.display().is_ok_and(|display| display.bounds == matte.host)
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

    fn action(&mut self, id: usize) -> Result<String, String> {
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
            FIT => {
                let r = self.region()?;
                let ppi = self.display()?.ppi(self.physical_inches()?)?;
                self.target
                    .as_mut()
                    .ok_or("Select a window first.")?
                    .fit(r, ppi)
            }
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
                self.disable_virtual();
                self.disable_matte(true);
                self.target.as_mut().ok_or("No target selected.")?.restore()
            }
            _ => Ok("".into()),
        }
    }

    fn refresh_windows(&mut self) -> Result<String, String> {
        let choices = window_choices()?;
        // SAFETY: the combobox belongs to this GUI thread. CB_ADDSTRING copies
        // each NUL-terminated string before returning.
        unsafe {
            SendMessageW(self.window_list, CB_RESETCONTENT, 0, 0);
        }
        self.choices.clear();
        for choice in choices {
            let label = wide(&format!("{} [PID {}]", choice.title, choice.process));
            let index = unsafe {
                SendMessageW(self.window_list, CB_ADDSTRING, 0, label.as_ptr() as LPARAM)
            };
            if index < 0 {
                return Err("Cannot populate window list. Click Refresh.".into());
            }
            self.choices.push(choice);
        }
        if self.choices.is_empty() {
            return Ok(
                "No eligible windows. Open an app, restore it down from maximized, then Refresh."
                    .into(),
            );
        }
        // SAFETY: index zero exists in our unsorted combobox.
        unsafe { SendMessageW(self.window_list, CB_SETCURSEL, 0, 0) };
        Ok(format!(
            "{} eligible windows. Choose one from the list and click Select.",
            self.choices.len()
        ))
    }

    fn select_window(&mut self) -> Result<String, String> {
        if self.target.as_ref().is_some_and(|t| t.original.is_some()) {
            return Err("Restore the fitted window before selecting another.".into());
        }
        // SAFETY: this is our own live combobox; CB_GETCURSEL returns an index.
        let index = unsafe { SendMessageW(self.window_list, CB_GETCURSEL, 0, 0) };
        let choice = usize::try_from(index)
            .ok()
            .and_then(|i| self.choices.get(i))
            .ok_or("Choose a window from the list first.")?;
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
        set_text(self.selected, "No target selected");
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
        self.action(PREVIEW)
    }

    fn close(&mut self) -> bool {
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
        WM_COMMAND => {
            let id = wparam & 0xffff;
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
            ) && wparam >> 16 == 0
            {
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
                    }
                }
            });
            return 0;
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            APP.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    if let Some(app) = slot.as_mut() {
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
                            app.disable_matte(true);
                            app.message("Matte removed after display or system settings changed.");
                        }
                    }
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
            600 * scale / 96,
            740 * scale / 96,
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
        let window_list = add(
            "COMBOBOX",
            "",
            0,
            WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
            (16, 100, 300, 240),
        )?;
        add(
            "BUTTON",
            "Refresh",
            REFRESH,
            WS_TABSTOP,
            (326, 100, 105, 30),
        )?;
        add(
            "BUTTON",
            "Select",
            PICK,
            WS_TABSTOP,
            (441, 100, 105, 30),
        )?;
        add(
            "BUTTON",
            "Preview",
            PREVIEW,
            WS_TABSTOP,
            (435, 184, 110, 34),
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
            (16, 232, 550, 65),
        )?;
        let source = add("STATIC", "Size source: manual", 0, 0, (16, 294, 550, 22))?;
        let ruler_label = add(
            "STATIC",
            "Show ruler on target monitor.",
            0,
            0,
            (16, 316, 550, 22),
        )?;
        let bar = add("STATIC", "", 0, BLACK_RECT, (16, 338, 1, 5))?;
        ShowWindow(bar, SW_HIDE);
        add(
            "BUTTON",
            "Detect EDID size",
            DETECT,
            WS_TABSTOP,
            (16, 357, 160, 30),
        )?;
        add(
            "BUTTON",
            "Show ruler",
            RULER,
            WS_TABSTOP,
            (186, 357, 140, 30),
        )?;
        add("STATIC", "Measured cm:", 0, 0, (16, 401, 116, 24))?;
        let measurement = add(
            "EDIT",
            "",
            0,
            WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
            (138, 397, 100, 26),
        )?;
        add(
            "BUTTON",
            "Calibrate",
            CALIBRATE,
            WS_TABSTOP,
            (248, 395, 170, 30),
        )?;
        add(
            "BUTTON",
            "Enable matte",
            MATTE_ON,
            WS_TABSTOP,
            (16, 440, 210, 34),
        )?;
        add(
            "BUTTON",
            "Disable matte",
            MATTE_OFF,
            WS_TABSTOP,
            (238, 440, 182, 34),
        )?;
        add(
            "STATIC",
            "Emergency exit: Ctrl+Alt+M (matte only).",
            0,
            0,
            (16, 485, 550, 24),
        )?;
        add(
            "BUTTON",
            "Enable virtual maximize",
            VIRTUAL_ON,
            WS_TABSTOP,
            (16, 517, 210, 34),
        )?;
        add(
            "BUTTON",
            "Disable virtual maximize",
            VIRTUAL_OFF,
            WS_TABSTOP,
            (238, 517, 210, 34),
        )?;
        let virtual_status = add(
            "STATIC",
            "Virtual maximize: off",
            0,
            0,
            (16, 558, 550, 24),
        )?;
        add(
            "BUTTON",
            "Enable workspace",
            WORKSPACE_ON,
            WS_TABSTOP,
            (16, 586, 210, 32),
        )?;
        add(
            "BUTTON",
            "Disable workspace",
            WORKSPACE_OFF,
            WS_TABSTOP,
            (238, 586, 210, 32),
        )?;
        let workspace_status = add(
            "STATIC",
            "Workspace: off (Ctrl+Alt+Backspace to stop)",
            0,
            0,
            (16, 625, 550, 44),
        )?;
        APP.with(|slot| {
            *slot.borrow_mut() = Some(App {
                host,
                physical,
                desired,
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
            });
            if let Some(app) = slot.borrow_mut().as_mut() {
                let result = app.refresh_windows();
                app.message(&result.unwrap_or_else(|e| e));
            }
        });
        ShowWindow(host, SW_SHOW);
        let mut msg = MSG::default();
        loop {
            let result = GetMessageW(&mut msg, null_mut(), 0, 0);
            if result <= 0 {
                APP.with(|slot| {
                    if let Some(mut app) = slot.borrow_mut().take() {
                        let _ = app.stop_workspace(false);
                        app.disable_virtual();
                        app.disable_matte(false);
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
