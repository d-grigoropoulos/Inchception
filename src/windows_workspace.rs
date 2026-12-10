//! Opt-in, bounded reconciliation on the GUI thread. No injection or input hooks.
use super::{Display, Target, frame_insets, last_error, text, visible_rect};
use inchception::geometry::{Rect, confine_rect};
use std::ptr::null_mut;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const HOTKEY: i32 = 202;
const MAX_TRACKED: usize = 64;
const ACTION_INTERVAL: Duration = Duration::from_millis(750);
const MAX_ATTEMPTS: u8 = 3;

pub(super) fn eligible(hwnd: HWND) -> bool {
    // SAFETY: inspect opaque HWNDs, with initialized output storage.
    unsafe {
        if hwnd.is_null()
            || IsWindow(hwnd) == 0
            || IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
            || IsHungAppWindow(hwnd) != 0
            || hwnd == GetShellWindow()
            || GetAncestor(hwnd, GA_ROOTOWNER) != hwnd
            || GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_THICKFRAME == 0
            || GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION != WS_CAPTION
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32
                & (WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE) != 0
        {
            return false;
        }
        let mut process = 0;
        let thread = GetWindowThreadProcessId(hwnd, &mut process);
        if thread == 0 || process == std::process::id() || text(hwnd).trim().is_empty() {
            return false;
        }
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        ) >= 0 && cloaked == 0
    }
}

unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> i32 {
    // SAFETY: EnumWindows calls synchronously with a pointer to a live vector.
    unsafe {
        let windows = &mut *(data as *mut Vec<HWND>);
        if eligible(hwnd) {
            windows.push(hwnd);
        }
    }
    1
}

fn moving(thread: u32) -> bool {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // GUI_INMOVESIZE = 0x0002. If the query fails, do not move the window.
    unsafe { GetGUIThreadInfo(thread, &mut info) == 0 || info.flags & 2 != 0 }
}

struct Managed {
    target: Target,
    last_action: Option<Instant>,
    attempts: u8,
    fill_after_restore: bool,
}

impl Managed {
    fn new(owner: HWND, hwnd: HWND) -> Result<Self, String> {
        let mut target = Target::capture_allowed(owner, hwnd, true)?;
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        // SAFETY: read original placement before any modification.
        if !target.valid() || unsafe { GetWindowPlacement(hwnd, &mut placement) } == 0 {
            return Err(last_error("Cannot save window placement"));
        }
        target.original = Some(placement);
        Ok(Self {
            target,
            last_action: None,
            attempts: 0,
            fill_after_restore: false,
        })
    }

    fn apply(&mut self, region: Rect) -> Result<(), String> {
        let hwnd = self.target.hwnd;
        if !self.target.valid() || !eligible(hwnd) || moving(self.target.thread) {
            return Ok(());
        }
        // SAFETY: query only our validated target.
        let maximized = unsafe { IsZoomed(hwnd) != 0 };
        let current = if maximized {
            None
        } else {
            Some(rect_of(hwnd)?)
        };
        let desired = if self.fill_after_restore || maximized {
            region
        } else {
            confine_rect(current.ok_or("Window bounds missing")?, region)
                .ok_or("Invalid workspace geometry")?
        };
        if current == Some(desired) {
            self.fill_after_restore = false;
            self.attempts = 0;
            return Ok(());
        }
        if self.attempts >= MAX_ATTEMPTS {
            return Err("Window did not accept workspace bounds".into());
        }
        if self.last_action.is_some_and(|last| last.elapsed() < ACTION_INTERVAL) {
            return Ok(());
        }
        if maximized {
            // Foreground maximize: restore normally. Background maximize:
            // request normal display without activation to avoid stealing focus.
            // SAFETY: asynchronous request to the validated HWND.
            let show = unsafe {
                if GetForegroundWindow() == hwnd { SW_RESTORE } else { SW_SHOWNOACTIVATE }
            };
            if unsafe { ShowWindowAsync(hwnd, show) } == 0 {
                return Err(last_error("Cannot request window restore"));
            }
            self.fill_after_restore = true;
        } else {
            let outer = frame_insets(hwnd)?
                .outer_for(desired)
                .ok_or("Invalid compensated bounds")?;
            let width = i32::try_from(outer.width).map_err(|_| "Width out of range")?;
            let height = i32::try_from(outer.height).map_err(|_| "Height out of range")?;
            // SAFETY: asynchronous cross-thread move; no activation or Z-order change.
            if unsafe {
                SetWindowPos(
                    hwnd, null_mut(), outer.x, outer.y, width, height,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS,
                )
            } == 0 {
                return Err(last_error("Cannot confine window"));
            }
        }
        self.last_action = Some(Instant::now());
        self.attempts += 1;
        Ok(())
    }

    fn restore(&mut self) -> bool {
        if !self.target.valid() {
            self.target.original = None;
            return true;
        }
        let Some(mut placement) = self.target.original else {
            return true;
        };
        // WPF_ASYNCWINDOWPLACEMENT = 4. Request restoration without blocking
        // on a foreign GUI thread. Success means accepted, not verified.
        placement.flags |= 4;
        if unsafe { SetWindowPlacement(self.target.hwnd, &placement) } == 0 {
            return false;
        }
        self.target.original = None;
        true
    }
}

fn rect_of(hwnd: HWND) -> Result<Rect, String> {
    let r = visible_rect(hwnd)?;
    Ok(Rect {
        x: r.left,
        y: r.top,
        width: u32::try_from(i64::from(r.right) - i64::from(r.left))
            .map_err(|_| "Invalid window width")?,
        height: u32::try_from(i64::from(r.bottom) - i64::from(r.top))
            .map_err(|_| "Invalid window height")?,
    })
}

pub(super) struct Workspace {
    owner: HWND,
    monitor: HMONITOR,
    pub host: Rect,
    pub region: Rect,
    managed: Vec<Managed>,
    active: bool,
    hotkey: bool,
    skipped: usize,
}

impl Workspace {
    pub fn new(owner: HWND, display: &Display, region: Rect) -> Result<Self, String> {
        let mut workspace = Self {
            owner,
            monitor: display.handle,
            host: display.bounds,
            region,
            managed: Vec::new(),
            active: false,
            hotkey: false,
            skipped: 0,
        };
        if !workspace.display_unchanged() {
            return Err("Workspace overlaps taskbar or display bounds. Choose a smaller size.".into());
        }
        // SAFETY: register on our own live GUI window before modifying any targets.
        if unsafe {
            RegisterHotKey(owner, HOTKEY, MOD_ALT | MOD_CONTROL | MOD_NOREPEAT, 0x08)
        } == 0 {
            return Err(last_error("Ctrl+Alt+Backspace unavailable; workspace not enabled"));
        }
        workspace.hotkey = true;
        workspace.active = true;
        Ok(workspace)
    }

    pub fn active(&self) -> bool { self.active }

    pub fn has_pending_restore(&self) -> bool { !self.managed.is_empty() }

    pub fn display_unchanged(&self) -> bool {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: initialized output storage and opaque monitor handle.
        if unsafe { GetMonitorInfoW(self.monitor, &mut info) } == 0 { return false; }
        let b = info.rcMonitor;
        let w = info.rcWork;
        b.left == self.host.x && b.top == self.host.y
            && i64::from(b.right) == i64::from(self.host.x) + i64::from(self.host.width)
            && i64::from(b.bottom) == i64::from(self.host.y) + i64::from(self.host.height)
            && self.region.x >= w.left && self.region.y >= w.top
            && i64::from(self.region.x) + i64::from(self.region.width) <= i64::from(w.right)
            && i64::from(self.region.y) + i64::from(self.region.height) <= i64::from(w.bottom)
    }

    pub fn tick(&mut self) {
        if !self.active { return; }
        self.managed.retain(|entry| entry.target.valid());
        let mut windows: Vec<HWND> = Vec::new();
        // SAFETY: EnumWindows is synchronous and does not retain the vector pointer.
        if unsafe { EnumWindows(Some(collect), (&raw mut windows) as LPARAM) } == 0 {
            return;
        }
        self.skipped = 0;
        for hwnd in windows {
            // SAFETY: inspect the eligible top-level window's current monitor.
            if unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) } != self.monitor {
                continue;
            }
            let mut process = 0;
            let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut process) };
            if thread == 0 { continue; }
            if let Some(entry) = self.managed.iter_mut().find(|entry| entry.target.hwnd == hwnd) {
                // apply revalidates the target and checks for active drag/resize.
                if entry.apply(self.region).is_err() { self.skipped += 1; }
                continue;
            }
            if moving(thread) { continue; }
            let needs_change = unsafe { IsZoomed(hwnd) != 0 } || rect_of(hwnd)
                .is_ok_and(|r| confine_rect(r, self.region) != Some(r));
            if !needs_change { continue; }
            if self.managed.len() >= MAX_TRACKED {
                self.skipped += 1;
                continue;
            }
            match Managed::new(self.owner, hwnd) {
                Ok(mut entry) => {
                    if entry.apply(self.region).is_err() { self.skipped += 1; }
                    self.managed.push(entry);
                }
                Err(_) => self.skipped += 1,
            }
        }
    }

    pub fn status(&self) -> String {
        if self.active {
            format!("Workspace: on | {} tracked | {} skipped | Ctrl+Alt+Backspace",
                self.managed.len(), self.skipped)
        } else if self.has_pending_restore() {
            format!("Workspace: off | {} restore requests failed; retry Restore", self.managed.len())
        } else {
            "Workspace: off (Ctrl+Alt+Backspace to stop)".into()
        }
    }

    pub fn stop(&mut self) -> Result<String, String> {
        self.active = false;
        if self.hotkey {
            // SAFETY: this is our own registered hotkey.
            unsafe { UnregisterHotKey(self.owner, HOTKEY) };
            self.hotkey = false;
        }
        let count = self.managed.len();
        self.managed.retain_mut(|entry| !entry.restore());
        if self.managed.is_empty() {
            Ok(format!("Workspace off. Restoration requested for {count} tracked windows."))
        } else {
            Err(format!("Workspace off. {} restoration requests failed. Click Retry workspace restore to retry.", self.managed.len()))
        }
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
