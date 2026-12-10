//! Per-user application appearance. Never changes operating-system settings.
use super::wide;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode { System, Light, Dark }

impl Mode {
    pub(super) fn from_index(index: isize) -> Self {
        match index { 1 => Self::Light, 2 => Self::Dark, _ => Self::System }
    }

    pub(super) fn index(self) -> usize {
        match self { Self::System => 0, Self::Light => 1, Self::Dark => 2 }
    }

    fn path() -> Option<PathBuf> {
        Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("Inchception").join("appearance.txt"))
    }

    pub(super) fn load() -> Self {
        match Self::path().and_then(|path| std::fs::read_to_string(path).ok()).as_deref().map(str::trim) {
            Some("light") => Self::Light,
            Some("dark") => Self::Dark,
            _ => Self::System,
        }
    }

    pub(super) fn save(self) -> Result<(), String> {
        let path = Self::path().ok_or("LOCALAPPDATA unavailable")?;
        let directory = path.parent().ok_or("Appearance path invalid")?;
        std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
        let temporary = path.with_extension("tmp");
        let value = match self { Self::System => "system", Self::Light => "light", Self::Dark => "dark" };
        std::fs::write(&temporary, value).map_err(|e| e.to_string())?;
        std::fs::rename(temporary, path).map_err(|e| e.to_string())
    }
}

// HIGHCONTRASTW layout from Win32. Query only; do not modify accessibility settings.
#[repr(C)]
struct Contrast {
    size: u32,
    flags: u32,
    scheme: *mut u16,
}
fn high_contrast() -> bool {
    let mut value = Contrast { size: std::mem::size_of::<Contrast>() as u32, flags: 0, scheme: null_mut() };
    // SAFETY: SPI_GETHIGHCONTRAST (0x0042) expects a writable HIGHCONTRASTW.
    // Prefer native colors if the setting cannot be read.
    unsafe { SystemParametersInfoW(0x0042, value.size, (&raw mut value).cast(), 0) == 0 || value.flags & 1 != 0 }
}

fn system_dark() -> bool {
    let path = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let name = wide("AppsUseLightTheme");
    let mut value = 1u32;
    let mut size = 4u32;
    // SAFETY: read-only registry lookup of a DWORD, no registry writes.
    unsafe { RegGetValueW(HKEY_CURRENT_USER, path.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD,
        null_mut(), (&raw mut value).cast(), &mut size) == 0 && value == 0 }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Palette { Native, Light, Dark }

thread_local! {
    static PALETTE: Cell<Palette> = const { Cell::new(Palette::Native) };
    // Own brushes until all controls using them have been repainted or destroyed.
    static BRUSHES: RefCell<Vec<(u32, HBRUSH)>> = const { RefCell::new(Vec::new()) };
}
fn rgb(r: u32, g: u32, b: u32) -> u32 { r | (g << 8) | (b << 16) }

pub(super) fn apply(hwnd: HWND, mode: Mode) {
    let palette = if high_contrast() { Palette::Native } else {
        match mode {
            Mode::Light => Palette::Light,
            Mode::Dark => Palette::Dark,
            Mode::System => if system_dark() { Palette::Dark } else { Palette::Light },
        }
    };
    PALETTE.with(|current| current.set(palette));
    let dark = i32::from(palette == Palette::Dark);
    // SAFETY: valid top-level HWND and BOOL. DWM's supported dark caption
    // attribute is best-effort on Windows versions that don't support it.
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, 20, (&raw const dark).cast(), 4);
        RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME);
    }
}

pub(super) fn color(index: SYS_COLOR_INDEX) -> u32 {
    let palette = PALETTE.with(Cell::get);
    match (palette, index) {
        (Palette::Light, COLOR_WINDOW) => rgb(255,255,255),
        (Palette::Light, COLOR_3DFACE) => rgb(242,242,247),
        (Palette::Light, COLOR_WINDOWTEXT) => rgb(26,26,30),
        (Palette::Light, COLOR_GRAYTEXT) => rgb(100,100,106),
        (Palette::Light, COLOR_3DSHADOW) => rgb(195,195,201),
        (Palette::Light, COLOR_HIGHLIGHT) => rgb(0,100,210),
        (Palette::Light, COLOR_HIGHLIGHTTEXT) => rgb(255,255,255),
        (Palette::Dark, COLOR_WINDOW) => rgb(38,38,42),
        (Palette::Dark, COLOR_3DFACE) => rgb(27,27,30),
        (Palette::Dark, COLOR_WINDOWTEXT) => rgb(245,245,247),
        (Palette::Dark, COLOR_GRAYTEXT) => rgb(180,180,185),
        (Palette::Dark, COLOR_3DSHADOW) => rgb(92,92,98),
        (Palette::Dark, COLOR_HIGHLIGHT) => rgb(0,97,195),
        (Palette::Dark, COLOR_HIGHLIGHTTEXT) => rgb(255,255,255),
        // SAFETY: read-only system palette.
        _ => unsafe { GetSysColor(index) },
    }
}

pub(super) fn brush(index: SYS_COLOR_INDEX) -> HBRUSH {
    if PALETTE.with(Cell::get) == Palette::Native {
        // SAFETY: system-owned brush, never deleted by us.
        return unsafe { GetSysColorBrush(index) };
    }
    let value = color(index);
    BRUSHES.with(|slot| {
        let mut brushes = slot.borrow_mut();
        if let Some((_, brush)) = brushes.iter().find(|(c, _)| *c == value) { return *brush; }
        // SAFETY: cache one owned brush per fixed palette color.
        let brush = unsafe { CreateSolidBrush(value) };
        if brush.is_null() { return unsafe { GetSysColorBrush(index) }; }
        brushes.push((value, brush));
        brush
    })
}

pub(super) fn release_brushes() {
    BRUSHES.with(|slot| {
        for (_, brush) in slot.borrow_mut().drain(..) {
            // SAFETY: called after the GUI message loop and window destruction.
            unsafe { DeleteObject(brush) };
        }
    });
}
