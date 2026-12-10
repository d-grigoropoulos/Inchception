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

#[test]
fn matte_covers_only_unused_pixels() {
    use inchception::geometry::matte_strips;
    let host = Rect {
        x: -3840,
        y: -101,
        ..HOST
    };
    let region = centered_region(host, 55.0, 32.0).unwrap();
    let strips = matte_strips(host, region).unwrap();
    assert_eq!(strips.len(), 4);
    let area = |r: Rect| u64::from(r.width) * u64::from(r.height);
    let overlap = |a: Rect, b: Rect| {
        let right = |r: Rect| i64::from(r.x) + i64::from(r.width);
        let bottom = |r: Rect| i64::from(r.y) + i64::from(r.height);
        i64::from(a.x.max(b.x)) < right(a).min(right(b))
            && i64::from(a.y.max(b.y)) < bottom(a).min(bottom(b))
    };
    assert_eq!(
        strips.iter().copied().map(area).sum::<u64>() + area(region),
        area(host)
    );
    for (i, &strip) in strips.iter().enumerate() {
        assert!(!overlap(strip, region));
        assert!(strips[..i].iter().all(|&other| !overlap(strip, other)));
    }
}

#[test]
fn matte_handles_full_size_and_invalid_regions() {
    use inchception::geometry::matte_strips;
    assert_eq!(matte_strips(HOST, HOST), Some(vec![]));
    assert_eq!(matte_strips(HOST, Rect { x: -1, ..HOST }), None);
    assert_eq!(matte_strips(HOST, Rect { width: 0, ..HOST }), None);
    assert_eq!(
        matte_strips(
            Rect {
                x: i32::MAX,
                ..HOST
            },
            HOST
        ),
        None
    );
}


#[test]
fn workspace_preserves_small_windows_and_clamps_edges() {
    use inchception::geometry::confine_rect;
    let workspace = Rect {
        x: -1000,
        y: 100,
        width: 800,
        height: 600,
    };
    let inside = Rect {
        x: -900,
        y: 200,
        width: 300,
        height: 200,
    };
    assert_eq!(confine_rect(inside, workspace), Some(inside));
    assert_eq!(
        confine_rect(Rect { x: -100, y: 650, ..inside }, workspace),
        Some(Rect { x: -500, y: 500, ..inside })
    );
    assert_eq!(confine_rect(HOST, workspace), Some(workspace));
    assert_eq!(confine_rect(Rect { width: 0, ..inside }, workspace), None);
}


#[test]
fn pixel_presets_are_exact_and_centered() {
    use inchception::geometry::centered_pixels;
    assert_eq!(
        centered_pixels(HOST, 1920, 1080),
        Some(Rect { x: 960, y: 540, width: 1920, height: 1080 })
    );
    assert_eq!(centered_pixels(HOST, 4000, 1000), None);
    assert_eq!(centered_pixels(HOST, 0, 1080), None);
    let negative = Rect { x: -3840, ..HOST };
    assert_eq!(centered_pixels(negative, 2560, 1440).unwrap().x, -3200);
}

#[test]
fn current_windows_qhd_reference() {
    let host = Rect { x: 0, y: 0, width: 2560, height: 1440 };
    assert_eq!(centered_region(host, 55.0, 32.0),
        Ok(Rect { x: 535, y: 301, width: 1489, height: 838 }));
}

#[test]
fn future_42_to_32_four_k_reference() {
    assert_eq!(centered_region(HOST, 42.0, 32.0),
        Ok(Rect { x: 457, y: 257, width: 2926, height: 1646 }));
}

#[test]
fn future_42_to_32_logical_points_reference() {
    let host = Rect { x: 0, y: 0, width: 1920, height: 1080 };
    assert_eq!(centered_region(host, 42.0, 32.0),
        Ok(Rect { x: 228, y: 128, width: 1463, height: 823 }));
}
