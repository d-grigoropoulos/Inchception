//! Local per-Windows-user settings. No network or repository writes.
use std::path::PathBuf;

pub const PRESETS: &[(&str, u32, u32)] = &[
    ("HD - 1280 x 720", 1280, 720),
    ("WXGA - 1366 x 768", 1366, 768),
    ("HD+ - 1600 x 900", 1600, 900),
    ("Full HD - 1920 x 1080", 1920, 1080),
    ("WUXGA - 1920 x 1200", 1920, 1200),
    ("QHD - 2560 x 1440", 2560, 1440),
    ("UW-FHD - 2560 x 1080", 2560, 1080),
    ("UW-QHD - 3440 x 1440", 3440, 1440),
    ("4K UHD - 3840 x 2160", 3840, 2160),
    ("5K - 5120 x 2880", 5120, 2880),
];

#[derive(Clone, Copy)]
pub enum Sizing {
    Inches(f64),
    Pixels(u32, u32),
}

pub struct Preferences {
    pub physical: f64,
    pub sizing: Sizing,
}

impl Default for Preferences {
    fn default() -> Self {
        Self { physical: 55.0, sizing: Sizing::Inches(32.0) }
    }
}

impl Preferences {
    fn path() -> Option<PathBuf> {
        Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("Inchception").join("defaults.txt"))
    }

    pub fn load() -> Option<Self> {
        let content = std::fs::read_to_string(Self::path()?).ok()?;
        let mut fields = content.split_whitespace();
        if fields.next()? != "v1" { return None; }
        let physical: f64 = fields.next()?.parse().ok()?;
        if !(1.0..=300.0).contains(&physical) { return None; }
        let sizing = match fields.next()? {
            "inches" => {
                let inches: f64 = fields.next()?.parse().ok()?;
                if !(0.0 < inches && inches <= 300.0) { return None; }
                Sizing::Inches(inches)
            }
            "pixels" => {
                let width: u32 = fields.next()?.parse().ok()?;
                let height: u32 = fields.next()?.parse().ok()?;
                if width == 0 || height == 0 { return None; }
                Sizing::Pixels(width, height)
            }
            _ => return None,
        };
        if fields.next().is_some() { return None; }
        Some(Self { physical, sizing })
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path().ok_or("LOCALAPPDATA unavailable")?;
        let directory = path.parent().ok_or("Default settings path invalid")?;
        std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
        let data = match self.sizing {
            Sizing::Inches(inches) => format!("v1 {} inches {inches}\n", self.physical),
            Sizing::Pixels(width, height) => format!("v1 {} pixels {width} {height}\n", self.physical),
        };
        let temporary = path.with_extension("tmp");
        std::fs::write(&temporary, data).map_err(|e| e.to_string())?;
        std::fs::rename(temporary, path).map_err(|e| e.to_string())
    }
}
