use inchception::geometry::{GeometryError, Rect, centered_region};

const HOST: Rect = Rect {
    x: 0,
    y: 0,
    width: 3840,
    height: 2160,
};

#[test]
fn reference_case() {
    assert_eq!(
        centered_region(HOST, 55.0, 32.0),
        Ok(Rect {
            x: 803,
            y: 451,
            width: 2234,
            height: 1257,
        })
    );
}

#[test]
fn full_size() {
    assert_eq!(centered_region(HOST, 55.0, 55.0), Ok(HOST));
}

#[test]
fn negative_monitor_origin() {
    let host = Rect {
        x: -3840,
        y: -2160,
        ..HOST
    };
    let region = centered_region(host, 55.0, 32.0).unwrap();
    assert_eq!((region.x, region.y), (-3037, -1709));
}

#[test]
fn invalid_sizes() {
    for invalid in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            centered_region(HOST, invalid, 32.0),
            Err(GeometryError::InvalidDiagonal)
        );
        assert_eq!(
            centered_region(HOST, 55.0, invalid),
            Err(GeometryError::InvalidDiagonal)
        );
    }
    assert_eq!(
        centered_region(HOST, 55.0, 56.0),
        Err(GeometryError::TargetTooLarge)
    );
    assert_eq!(
        centered_region(HOST, 55.0, 0.00001),
        Err(GeometryError::BelowOnePixel)
    );
}

#[test]
fn invalid_monitor() {
    assert_eq!(
        centered_region(Rect { width: 0, ..HOST }, 55.0, 32.0),
        Err(GeometryError::InvalidMonitor)
    );
    assert_eq!(
        centered_region(
            Rect {
                x: i32::MAX,
                ..HOST
            },
            55.0,
            32.0
        ),
        Err(GeometryError::InvalidMonitor)
    );
}

#[test]
fn odd_remainder_goes_to_bottom_right() {
    let host = Rect {
        x: 0,
        y: 0,
        width: 7,
        height: 7,
    };
    assert_eq!(
        centered_region(host, 7.0, 4.0),
        Ok(Rect {
            x: 1,
            y: 1,
            width: 4,
            height: 4,
        })
    );
}


#[test]
fn ruler_calibration_recovers_known_diagonal() {
    use inchception::geometry::calibrated_diagonal;
    let ppi = 3840.0_f64.hypot(2160.0) / 55.0;
    let measured_cm = 500.0 * 2.54 / ppi;
    let diagonal = calibrated_diagonal(HOST, 500, measured_cm).unwrap();
    assert!((diagonal - 55.0).abs() < 1e-10);
    assert_eq!(calibrated_diagonal(HOST, 0, 10.0), None);
    assert_eq!(calibrated_diagonal(HOST, 500, f64::NAN), None);
}

#[test]
fn edid_uses_reported_dimensions_and_rejects_bad_checksum() {
    use inchception::geometry::edid_diagonal;
    let mut edid = [0u8; 128];
    edid[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
    edid[21] = 60;
    edid[22] = 34;
    edid[127] = 0u8.wrapping_sub(edid[..127].iter().fold(0u8, |s, &b| s.wrapping_add(b)));
    let expected = 60.0_f64.hypot(34.0) / 2.54;
    assert!((edid_diagonal(&edid).unwrap() - expected).abs() < 1e-10);
    edid[21] = 61;
    assert_eq!(edid_diagonal(&edid), None);
}

#[test]
fn visible_frame_compensation() {
    use inchception::geometry::FrameInsets;
    let visible = Rect {
        x: 803,
        y: 451,
        width: 2234,
        height: 1257,
    };
    let insets = FrameInsets {
        left: 7,
        top: 0,
        right: 7,
        bottom: 7,
    };
    assert_eq!(
        insets.outer_for(visible),
        Some(Rect {
            x: 796,
            y: 451,
            width: 2248,
            height: 1264,
        })
    );
}

#[test]
fn physical_readout_matches_pixel_density() {
    use inchception::geometry::physical_dimensions;
    let (width, height, diagonal) = physical_dimensions(1920, 1080, 92.0).unwrap();
    assert!((width - 1920.0 * 2.54 / 92.0).abs() < 1e-10);
    assert!((height - 1080.0 * 2.54 / 92.0).abs() < 1e-10);
    assert!((diagonal - 1920.0_f64.hypot(1080.0) / 92.0).abs() < 1e-10);
}
