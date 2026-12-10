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
