//! Display identity, read-only EDID lookup, and per-monitor calibration persistence.
use inchception::geometry::{Rect, edid_diagonal};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    DICS_FLAG_GLOBAL, DIREG_DEV, SP_DEVICE_INTERFACE_DATA, SP_DEVINFO_DATA,
    SetupDiCreateDeviceInfoList, SetupDiDestroyDeviceInfoList, SetupDiGetDeviceInterfaceDetailW,
    SetupDiOpenDevRegKey, SetupDiOpenDeviceInterfaceW,
};
use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, GetLastError, HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    DISPLAY_DEVICEW, EnumDisplayDevicesW, GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST,
    MONITORINFOEXW, MonitorFromWindow,
};
use windows_sys::Win32::System::Registry::{
    KEY_READ, RRF_RT_REG_BINARY, RegCloseKey, RegGetValueW,
};

pub struct Display {
    pub handle: HMONITOR,
    pub bounds: Rect,
    pub work: RECT,
    pub interface: Option<String>,
}

impl Display {
    /// Read full monitor identity for calibration and explicit actions.
    pub fn of(hwnd: HWND) -> Result<Self, String> {
        Self::read(hwnd, true)
    }

    /// Lightweight live geometry read. Never use this for EDID or calibration.
    pub fn geometry_of(hwnd: HWND) -> Result<Self, String> {
        Self::read(hwnd, false)
    }

    fn read(hwnd: HWND, include_identity: bool) -> Result<Self, String> {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: monitor and display handles are opaque. Both output structs have
        // their required size set and remain valid throughout the calls.
        unsafe {
            let handle = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            if handle.is_null() || GetMonitorInfoW(handle, &mut info.monitorInfo) == 0 {
                return Err("Cannot read monitor information.".into());
            }
            let bounds = info.monitorInfo.rcMonitor;
            let width = u32::try_from(i64::from(bounds.right) - i64::from(bounds.left))
                .map_err(|_| "Invalid display width")?;
            let height = u32::try_from(i64::from(bounds.bottom) - i64::from(bounds.top))
                .map_err(|_| "Invalid display height")?;
            let mut interface = None;
            let mut active = 0;
            // Avoid display-device enumeration on frequent preview/watchdog calls.
            // EDD_GET_DEVICE_INTERFACE_NAME = 1; the path is opaque, never parsed.
            for index in 0..if include_identity { 64 } else { 0 } {
                let mut device = DISPLAY_DEVICEW {
                    cb: size_of::<DISPLAY_DEVICEW>() as u32,
                    ..Default::default()
                };
                if EnumDisplayDevicesW(info.szDevice.as_ptr(), index, &mut device, 1) == 0 {
                    break;
                }
                // DISPLAY_DEVICE_ACTIVE = 1 for monitor devices.
                if device.StateFlags & 1 != 0 {
                    active += 1;
                    let end = device
                        .DeviceID
                        .iter()
                        .position(|&v| v == 0)
                        .unwrap_or(device.DeviceID.len());
                    let value = String::from_utf16_lossy(&device.DeviceID[..end]);
                    if !value.is_empty() {
                        interface = Some(value);
                    }
                }
            }
            if active != 1 {
                interface = None;
            }
            Ok(Self {
                handle,
                bounds: Rect {
                    x: bounds.left,
                    y: bounds.top,
                    width,
                    height,
                },
                work: info.monitorInfo.rcWork,
                interface,
            })
        }
    }

    pub fn ppi(&self, inches: f64) -> Result<f64, String> {
        if !(1.0..=300.0).contains(&inches) {
            return Err("Enter a physical diagonal between 1 and 300 inches.".into());
        }
        Ok(f64::from(self.bounds.width).hypot(f64::from(self.bounds.height)) / inches)
    }

    fn key(&self) -> Option<String> {
        Some(format!(
            "{}|{}x{}",
            self.interface.as_ref()?,
            self.bounds.width,
            self.bounds.height
        ))
    }

    fn calibration_path(&self) -> Option<PathBuf> {
        let key = self.key()?;
        // Stable FNV-1a filename; the full identity is also checked inside the file.
        let hash = key.bytes().fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
        });
        Some(
            PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
                .join("Inchception")
                .join("calibration")
                .join(format!("{hash:016x}.txt")),
        )
    }

    pub fn load(&self) -> Option<f64> {
        let contents = std::fs::read_to_string(self.calibration_path()?).ok()?;
        let (key, value) = contents.split_once('\n')?;
        if key != self.key()? {
            return None;
        }
        let inches = value.trim().parse::<f64>().ok()?;
        (1.0..=300.0).contains(&inches).then_some(inches)
    }

    pub fn save(&self, inches: f64) -> Result<(), String> {
        let path = self
            .calibration_path()
            .ok_or("Display identity is ambiguous or unavailable")?;
        let key = self.key().ok_or("Display identity unavailable")?;
        if !(1.0..=300.0).contains(&inches) {
            return Err("Invalid calibration".into());
        }
        let directory = path.parent().ok_or("Invalid calibration directory")?;
        std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&temporary, format!("{key}\n{inches:.9}\n")).map_err(|e| e.to_string())?;
        if let Err(error) = std::fs::rename(&temporary, &path) {
            let _ = std::fs::remove_file(temporary);
            return Err(error.to_string());
        }
        Ok(())
    }

    pub fn reported_inches(&self) -> Option<f64> {
        edid_diagonal(&read_edid(self.interface.as_deref()?)?)
    }
}

fn read_edid(interface: &str) -> Option<Vec<u8>> {
    let path: Vec<u16> = interface.encode_utf16().chain(Some(0)).collect();
    let value: Vec<u16> = "EDID".encode_utf16().chain(Some(0)).collect();
    // SAFETY: SetupAPI is used only for the selected monitor's opaque device path.
    // Struct sizes, buffer lengths and lifetimes are set correctly. The registry
    // handle is opened read-only and both handles are closed on every return path.
    unsafe {
        let set = SetupDiCreateDeviceInfoList(null(), null_mut());
        if set as usize == usize::MAX {
            return None;
        }
        let result = (|| {
            let mut data = SP_DEVICE_INTERFACE_DATA {
                cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiOpenDeviceInterfaceW(set, path.as_ptr(), 0, &mut data) == 0 {
                return None;
            }
            let mut device = SP_DEVINFO_DATA {
                cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            let mut required = 0;
            let ok = SetupDiGetDeviceInterfaceDetailW(
                set,
                &data,
                null_mut(),
                0,
                &mut required,
                &mut device,
            );
            if ok == 0 && GetLastError() != ERROR_INSUFFICIENT_BUFFER {
                return None;
            }
            let key = SetupDiOpenDevRegKey(set, &device, DICS_FLAG_GLOBAL, 0, DIREG_DEV, KEY_READ);
            if key as usize == usize::MAX {
                return None;
            }
            let mut bytes = vec![0u8; 4096];
            let mut length = bytes.len() as u32;
            let status = RegGetValueW(
                key,
                null(),
                value.as_ptr(),
                RRF_RT_REG_BINARY,
                null_mut(),
                bytes.as_mut_ptr().cast(),
                &mut length,
            );
            RegCloseKey(key);
            if status != 0 || length as usize > bytes.len() {
                return None;
            }
            bytes.truncate(length as usize);
            Some(bytes)
        })();
        SetupDiDestroyDeviceInfoList(set);
        result
    }
}
