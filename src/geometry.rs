//! Pure native-pixel geometry, independent of OS window APIs.

use std::{error::Error, fmt};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeometryError {
    InvalidMonitor,
    InvalidDiagonal,
    TargetTooLarge,
    BelowOnePixel,
}

impl fmt::Display for GeometryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidMonitor => "monitor rectangle is empty or outside coordinate range",
            Self::InvalidDiagonal => "diagonals must be positive finite numbers",
            Self::TargetTooLarge => "target diagonal exceeds host diagonal",
            Self::BelowOnePixel => "target rounds to less than one pixel",
        })
    }
}

impl Error for GeometryError {}

/// Center a native-aspect-ratio region, assuming uniform pixel density.
/// Coordinates are desktop pixels, not DPI-scaled logical units.
/// Odd leftover pixels go to the right and bottom.
pub fn centered_region(host: Rect, physical: f64, target: f64) -> Result<Rect, GeometryError> {
    if host.width == 0
        || host.height == 0
        || i64::from(host.x) + i64::from(host.width) > i64::from(i32::MAX)
        || i64::from(host.y) + i64::from(host.height) > i64::from(i32::MAX)
    {
        return Err(GeometryError::InvalidMonitor);
    }
    if !physical.is_finite() || !target.is_finite() || physical <= 0.0 || target <= 0.0 {
        return Err(GeometryError::InvalidDiagonal);
    }
    if target > physical {
        return Err(GeometryError::TargetTooLarge);
    }

    let scale = target / physical;
    let width = (f64::from(host.width) * scale).round() as u32;
    let height = (f64::from(host.height) * scale).round() as u32;
    if width == 0 || height == 0 {
        return Err(GeometryError::BelowOnePixel);
    }

    // The offsets are within the validated host rectangle.
    let x = i64::from(host.x) + i64::from((host.width - width) / 2);
    let y = i64::from(host.y) + i64::from((host.height - height) / 2);
    Ok(Rect {
        x: x as i32,
        y: y as i32,
        width,
        height,
    })
}

/// Convert a measured horizontal pixel span into the host diagonal in inches.
/// Assumes square physical pixels and uniform scaling across the active panel.
pub fn calibrated_diagonal(host: Rect, pixels: u32, measured_cm: f64) -> Option<f64> {
    if host.width == 0
        || host.height == 0
        || pixels == 0
        || pixels > host.width
        || !measured_cm.is_finite()
        || measured_cm <= 0.0
    {
        return None;
    }
    let diagonal = f64::from(host.width).hypot(f64::from(host.height)) * measured_cm
        / (f64::from(pixels) * 2.54);
    (1.0..=300.0).contains(&diagonal).then_some(diagonal)
}

/// Physical diagonal reported by a valid EDID base block.
/// Prefer the first detailed timing's millimetre dimensions when available.
pub fn edid_diagonal(edid: &[u8]) -> Option<f64> {
    let block = edid.get(..128)?;
    if block[..8] != [0, 255, 255, 255, 255, 255, 255, 0]
        || block.iter().fold(0u8, |sum, &byte| sum.wrapping_add(byte)) != 0
    {
        return None;
    }
    for timing in block[54..126].chunks_exact(18) {
        if timing[0] == 0 && timing[1] == 0 {
            continue;
        }
        let width = u16::from(timing[12]) | (u16::from(timing[14] & 0xf0) << 4);
        let height = u16::from(timing[13]) | (u16::from(timing[14] & 0x0f) << 8);
        if width > 0 && height > 0 {
            let inches = f64::from(width).hypot(f64::from(height)) / 25.4;
            if (1.0..=300.0).contains(&inches) {
                return Some(inches);
            }
        }
    }
    if block[21] == 0 || block[22] == 0 {
        return None;
    }
    let inches = f64::from(block[21]).hypot(f64::from(block[22])) / 2.54;
    (1.0..=300.0).contains(&inches).then_some(inches)
}

/// Convert native desktop pixels to physical centimetres using the host PPI.
pub fn physical_dimensions(width: u32, height: u32, ppi: f64) -> Option<(f64, f64, f64)> {
    if width == 0 || height == 0 || !ppi.is_finite() || ppi <= 0.0 {
        return None;
    }
    let width_cm = f64::from(width) * 2.54 / ppi;
    let height_cm = f64::from(height) * 2.54 / ppi;
    let diagonal = width_cm.hypot(height_cm) / 2.54;
    if !diagonal.is_finite() {
        return None;
    }
    Some((width_cm, height_cm, diagonal))
}

/// Insets from a Win32 outer rectangle to the visible DWM frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameInsets {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl FrameInsets {
    /// Expand a desired visible rectangle into the outer rectangle passed to Win32.
    pub fn outer_for(self, visible: Rect) -> Option<Rect> {
        if visible.width == 0 || visible.height == 0 {
            return None;
        }
        let left = i64::from(visible.x) - i64::from(self.left);
        let top = i64::from(visible.y) - i64::from(self.top);
        let width = i64::from(visible.width) + i64::from(self.left) + i64::from(self.right);
        let height = i64::from(visible.height) + i64::from(self.top) + i64::from(self.bottom);
        if width <= 0 || height <= 0 {
            return None;
        }
        i32::try_from(left + width).ok()?;
        i32::try_from(top + height).ok()?;
        Some(Rect {
            x: i32::try_from(left).ok()?,
            y: i32::try_from(top).ok()?,
            width: u32::try_from(width).ok()?,
            height: u32::try_from(height).ok()?,
        })
    }
}

/// The non-overlapping, non-empty strips covering host minus the visible region.
/// Returns None if either rectangle is empty, overflows, or the region is outside host.
pub fn matte_strips(host: Rect, region: Rect) -> Option<Vec<Rect>> {
    let right = |r: Rect| i64::from(r.x) + i64::from(r.width);
    let bottom = |r: Rect| i64::from(r.y) + i64::from(r.height);
    let hr = right(host);
    let hb = bottom(host);
    let rr = right(region);
    let rb = bottom(region);
    if host.width == 0
        || host.height == 0
        || region.width == 0
        || region.height == 0
        || hr > i64::from(i32::MAX)
        || hb > i64::from(i32::MAX)
        || region.x < host.x
        || region.y < host.y
        || rr > hr
        || rb > hb
    {
        return None;
    }
    let mut strips = Vec::with_capacity(4);
    let mut add = |x: i64, y: i64, width: i64, height: i64| {
        if width > 0 && height > 0 {
            strips.push(Rect {
                x: x as i32,
                y: y as i32,
                width: width as u32,
                height: height as u32,
            });
        }
    };
    let hx = i64::from(host.x);
    let hy = i64::from(host.y);
    let rx = i64::from(region.x);
    let ry = i64::from(region.y);
    add(hx, hy, i64::from(host.width), ry - hy);
    add(hx, rb, i64::from(host.width), hb - rb);
    add(hx, ry, rx - hx, i64::from(region.height));
    add(rr, ry, hr - rr, i64::from(region.height));
    Some(strips)
}


/// Move a visible window into a workspace, reducing only dimensions that
/// exceed the workspace. Native-pixel coordinates may have negative origins.
pub fn confine_rect(window: Rect, workspace: Rect) -> Option<Rect> {
    let right = i64::from(workspace.x) + i64::from(workspace.width);
    let bottom = i64::from(workspace.y) + i64::from(workspace.height);
    if window.width == 0
        || window.height == 0
        || workspace.width == 0
        || workspace.height == 0
        || right > i64::from(i32::MAX)
        || bottom > i64::from(i32::MAX)
    {
        return None;
    }
    let width = window.width.min(workspace.width);
    let height = window.height.min(workspace.height);
    Some(Rect {
        x: i64::from(window.x)
            .clamp(i64::from(workspace.x), right - i64::from(width)) as i32,
        y: i64::from(window.y)
            .clamp(i64::from(workspace.y), bottom - i64::from(height)) as i32,
        width,
        height,
    })
}


/// Center an exact native-pixel region, without changing display mode.
pub fn centered_pixels(host: Rect, width: u32, height: u32) -> Option<Rect> {
    if width == 0 || height == 0 || width > host.width || height > host.height
        || i64::from(host.x) + i64::from(host.width) > i64::from(i32::MAX)
        || i64::from(host.y) + i64::from(host.height) > i64::from(i32::MAX)
    {
        return None;
    }
    Some(Rect {
        x: (i64::from(host.x) + i64::from((host.width - width) / 2)) as i32,
        y: (i64::from(host.y) + i64::from((host.height - height) / 2)) as i32,
        width,
        height,
    })
}
