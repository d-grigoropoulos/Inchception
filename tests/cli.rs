use std::process::Command;

#[test]
fn logical_resolution_cli_centers_non_native_aspect() {
    let output = Command::new(env!("CARGO_BIN_EXE_focal-cli"))
        .args(["--pixels", "1920", "1080", "1280", "800"])
        .output().expect("launch focal-cli");
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "1280 x 800 px at (320, 140)");
}

#[test]
fn oversized_resolution_is_rejected() {
    let output = Command::new(env!("CARGO_BIN_EXE_focal-cli"))
        .args(["--pixels", "1920", "1080", "1921", "720"])
        .output().expect("launch focal-cli");
    assert!(!output.status.success());
}

#[test]
fn existing_inches_cli_remains_compatible() {
    let output = Command::new(env!("CARGO_BIN_EXE_focal-cli"))
        .args(["1920", "1080", "42", "32"])
        .output().expect("launch focal-cli");
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "1463 x 823 px at (228, 128)");
}
