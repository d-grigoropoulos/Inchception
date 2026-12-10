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
