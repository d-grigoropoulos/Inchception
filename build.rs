//! Generate a multi-resolution Windows icon and resource file locally.
//! No resource compiler, downloaded artwork or new Cargo dependency needed.
use std::{env, fs, path::PathBuf};

const SIZES: [u32; 7] = [16, 20, 24, 32, 48, 64, 256];

fn word(out: &mut Vec<u8>, value: u16) {
    out.extend(value.to_le_bytes());
}
fn dword(out: &mut Vec<u8>, value: u32) {
    out.extend(value.to_le_bytes());
}
fn align4(out: &mut Vec<u8>) {
    while out.len() % 4 != 0 {
        out.push(0);
    }
}

// Rounded rectangular shapes in a 64 by 64 design coordinate system.
fn rounded(x: f64, y: f64, bounds: [f64; 4], radius: f64) -> bool {
    let [l, t, r, b] = bounds;
    if x < l || x >= r || y < t || y >= b {
        return false;
    }
    let cx = x.clamp(l + radius, r - radius);
    let cy = y.clamp(t + radius, b - radius);
    (x - cx).powi(2) + (y - cy).powi(2) <= radius * radius
}

fn artwork(size: u32, x: f64, y: f64) -> [u8; 4] {
    if !rounded(x, y, [0.5, 0.5, 63.5, 63.5], 9.6) {
        return [0, 0, 0, 0];
    }
    // Charcoal (#34383e) at top-left, near-black (#08090b) at bottom-right.
    const WHITE: [u8; 4] = [238, 238, 238, 255];
    const CYAN: [u8; 4] = [233, 220, 0, 255];

    // Thin bezels at normal sizes, optically reinforced at small sizes.
    // The full-size master uses four concentric outlines, with the
    // outer symbol spanning 76% of the 63-unit tile over the charcoal gradient.
    // At 16–20 px, omit one intermediate outline for legibility.
    let (scales, stroke): (&[f64], f64) = match size {
        0..=20 => (&[1.0, 0.7, 0.4], 3.2),
        21..=32 => (&[1.0, 0.8, 0.6, 0.4], 2.0),
        33..=64 => (&[1.0, 0.8, 0.6, 0.4], 1.3),
        _ => (&[1.0, 0.8, 0.6, 0.4], 0.8),
    };
    for (index, scale) in scales.iter().enumerate() {
        let half = 23.94 * scale;
        let outer = half + stroke / 2.0;
        let inner = half - stroke / 2.0;
        let outside = rounded(x, y, [32.0 - outer, 32.0 - outer, 32.0 + outer, 32.0 + outer], 0.43 + stroke / 2.0);
        let inside = rounded(x, y, [32.0 - inner, 32.0 - inner, 32.0 + inner, 32.0 + inner], (0.43 - stroke / 2.0).max(0.0));
        if outside && !inside {
            return if index + 1 == scales.len() { CYAN } else { WHITE };
        }
    }
    let t = ((x + y) / 128.0).clamp(0.0, 1.0);
    let mix = |light: f64, dark: f64| (light + (dark - light) * t).round() as u8;
    // BGRA, consistent with the sRGB SVG master.
    [mix(62.0, 11.0), mix(56.0, 9.0), mix(52.0, 8.0), 255]
}

fn pixel(size: u32, x: u32, y: u32) -> [u8; 4] {
    let mut total = [0u32; 4];
    // Supersample for crisp, antialiased artwork at taskbar sizes.
    for sy in 0..4 {
        for sx in 0..4 {
            let px = (f64::from(x) + (f64::from(sx) + 0.5) / 4.0) * 64.0
                / f64::from(size);
            let py = (f64::from(y) + (f64::from(sy) + 0.5) / 4.0) * 64.0
                / f64::from(size);
            let c = artwork(size, px, py);
            for i in 0..4 {
                total[i] += u32::from(c[i]);
            }
        }
    }
    if total[3] == 0 {
        return [0; 4];
    }
    [
        (total[0] * 255 / total[3]) as u8,
        (total[1] * 255 / total[3]) as u8,
        (total[2] * 255 / total[3]) as u8,
        ((total[3] + 8) / 16) as u8,
    ]
}

fn dib(size: u32) -> Vec<u8> {
    let mut out = Vec::new();
    dword(&mut out, 40); // BITMAPINFOHEADER
    dword(&mut out, size);
    dword(&mut out, size * 2); // XOR bitmap plus AND mask
    word(&mut out, 1);
    word(&mut out, 32);
    for _ in 0..6 {
        dword(&mut out, 0); // BI_RGB and remaining optional fields
    }
    let mut mask = Vec::new();
    let stride = (size.div_ceil(32) * 4) as usize;
    for y in (0..size).rev() {
        let mut row = vec![0u8; stride];
        for x in 0..size {
            let color = pixel(size, x, y);
            out.extend(color);
            if color[3] == 0 {
                row[(x / 8) as usize] |= 0x80 >> (x % 8);
            }
        }
        mask.extend(row);
    }
    out.extend(mask);
    out
}

// Numeric type/name ordinals give a 32-byte, DWORD-aligned resource header.
fn resource(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    dword(out, data.len() as u32);
    dword(out, 32);
    word(out, 0xffff);
    word(out, kind);
    word(out, 0xffff);
    word(out, id);
    dword(out, 0); // data version
    word(out, if kind == 0 { 0 } else { 0x1030 });
    word(out, if kind == 0 { 0 } else { 0x0409 });
    dword(out, 0); // version
    dword(out, 0); // characteristics
    out.extend(data);
    align4(out);
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    let mut res = Vec::new();
    resource(&mut res, 0, 0, &[]); // required null resource
    let mut group = Vec::new();
    word(&mut group, 0);
    word(&mut group, 1); // icon group
    word(&mut group, SIZES.len() as u16);
    for (index, size) in SIZES.into_iter().enumerate() {
        let bitmap = dib(size);
        let id = (index + 2) as u16;
        resource(&mut res, 3, id, &bitmap); // RT_ICON
        group.extend([size as u8, size as u8, 0, 0]); // 0 denotes 256
        word(&mut group, 1);
        word(&mut group, 32);
        dword(&mut group, bitmap.len() as u32);
        word(&mut group, id);
    }
    resource(&mut res, 14, 1, &group); // RT_GROUP_ICON, ID 1
    let path = out.join("inchception-icon.res");
    fs::write(&path, res).expect("Write local icon resource");
    for bin in ["inchception", "inchception-launcher"] {
        println!("cargo:rustc-link-arg-bin={bin}={}", path.display());
    }
}
