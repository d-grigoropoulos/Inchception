//! Manually started Windows launcher: check GitHub, optionally build, then launch.
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::ptr::null_mut;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_DEFBUTTON2, MB_ICONERROR, MB_ICONQUESTION, MB_OK, MB_YESNO, MessageBoxW,
};

// Process creation flags from WinBase.h; no extra bindings are necessary.
const CREATE_NO_WINDOW: u32 = 0x08000000;
const CREATE_NEW_CONSOLE: u32 = 0x00000010;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn dialog(message: &str, flags: u32) -> i32 {
    // SAFETY: strings are NUL-terminated and live throughout the modal call.
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(message).as_ptr(),
            wide("Inchception Launcher").as_ptr(),
            flags,
        )
    }
}

fn ask(message: &str) -> bool {
    dialog(message, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES
}

pub fn show_error(message: &str) {
    dialog(message, MB_OK | MB_ICONERROR);
}

fn checkout() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    exe.ancestors()
        .find(|path| path.join(".git").exists() && path.join("Cargo.toml").is_file())
        .map(Path::to_path_buf)
        .ok_or_else(|| "Launcher must remain inside the Inchception Git checkout.".into())
}

fn output(root: &Path, program: &str, args: &[&str]) -> Result<Output, String> {
    Command::new(program)
        .args(args)
        .current_dir(root)
        .creation_flags(CREATE_NO_WINDOW)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "Never")
        .output()
        .map_err(|e| format!("Cannot run {program}: {e}"))
}

fn checked(result: Output, action: &str) -> Result<String, String> {
    if !result.status.success() {
        let detail = String::from_utf8_lossy(&result.stderr);
        let detail: String = detail.chars().take(1200).collect();
        return Err(format!("{action} failed ({}).\n{detail}", result.status));
    }
    Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    checked(output(root, "git", args)?, "Git")
}

fn application_running(root: &Path) -> Result<bool, String> {
    let result = checked(
        output(
            root,
            "tasklist.exe",
            &["/FI", "IMAGENAME eq inchception.exe", "/FO", "CSV", "/NH"],
        )?,
        "Process check",
    )?;
    Ok(result.lines().any(|line| {
        line.to_ascii_lowercase()
            .starts_with("\"inchception.exe\",")
    }))
}

fn ensure_closed(root: &Path) -> Result<(), String> {
    if application_running(root)? {
        return Err("Inchception is already running. Close it normally first.".into());
    }
    Ok(())
}

fn launch(root: &Path) -> Result<(), String> {
    ensure_closed(root)?;
    let exe = root.join("target").join("release").join("inchception.exe");
    if !exe.is_file() {
        return Err("No local Inchception executable. Run update.ps1 to build it.".into());
    }
    Command::new(exe)
        .current_dir(root)
        .spawn()
        .map_err(|e| format!("Cannot launch Inchception: {e}"))?;
    Ok(())
}

fn offer_existing(root: &Path, reason: &str) -> Result<(), String> {
    if !root.join("target/release/inchception.exe").is_file() {
        return Err(reason.to_owned());
    }
    if ask(&format!(
        "{reason}\n\nOpen the existing build without updating?"
    )) {
        launch(root)?;
    }
    Ok(())
}

fn build(root: &Path, expected: &str) -> Result<(), String> {
    ensure_closed(root)?;
    let target = root.join("target");
    // Open a normal console for Cargo's progress and diagnostics. Do not compile
    // the running launcher itself; it is refreshed separately via update.ps1.
    let result = Command::new("cargo")
        .args([
            "build",
            "--release",
            "--locked",
            "--bin",
            "inchception",
            "--bin",
            "inchception-cli",
            "--target-dir",
        ])
        .arg(&target)
        .current_dir(root)
        .creation_flags(CREATE_NEW_CONSOLE)
        .status()
        .map_err(|e| format!("Cannot start Cargo: {e}"))?;
    if !result.success() {
        return Err(format!(
            "Local build failed ({result}). No application was launched. Run update.ps1 in PowerShell to inspect the error."
        ));
    }
    if git(root, &["rev-parse", "HEAD"])? != expected
        || !git(root, &["status", "--porcelain", "--untracked-files=normal"])?.is_empty()
    {
        return Err("Source changed during the build. No application was launched.".into());
    }
    if !target.join("release/inchception.exe").is_file() {
        return Err("Build completed but the expected executable is missing.".into());
    }
    std::fs::write(target.join("inchception-built-commit"), expected)
        .map_err(|e| format!("Cannot record successful build: {e}"))?;
    launch(root)
}

pub fn run() -> Result<(), String> {
    let root = checkout()?;
    ensure_closed(&root)?;
    if git(&root, &["branch", "--show-current"])? != "main" {
        return offer_existing(&root, "The launcher updates the main branch only.");
    }
    if !git(
        &root,
        &["status", "--porcelain", "--untracked-files=normal"],
    )?
    .is_empty()
    {
        return offer_existing(
            &root,
            "Local source changes detected. No update was applied.",
        );
    }
    if let Err(error) = git(
        &root,
        &[
            "-c",
            "http.lowSpeedLimit=1000",
            "-c",
            "http.lowSpeedTime=15",
            "fetch",
            "origin",
            "main",
        ],
    ) {
        return offer_existing(&root, &format!("Update check unavailable.\n{error}"));
    }
    let local = git(&root, &["rev-parse", "HEAD"])?;
    let remote = git(&root, &["rev-parse", "FETCH_HEAD"])?;
    if local != remote {
        let ancestry = output(
            &root,
            "git",
            &["merge-base", "--is-ancestor", &local, &remote],
        )?;
        if ancestry.status.code() != Some(0) {
            return offer_existing(
                &root,
                "Local and remote history cannot be fast-forwarded. No update was applied.",
            );
        }
        if !ask(&format!(
            "A new Inchception update is available.\n\nLocal: {}\nGitHub: {}\n\nUpdate and build locally now? (No opens the existing build.)",
            &local[..local.len().min(7)],
            &remote[..remote.len().min(7)]
        )) {
            if root.join("target/release/inchception.exe").is_file() {
                launch(&root)?;
            }
            return Ok(());
        }
        ensure_closed(&root)?;
        if git(&root, &["branch", "--show-current"])? != "main"
            || git(&root, &["rev-parse", "HEAD"])? != local
            || !git(
                &root,
                &["status", "--porcelain", "--untracked-files=normal"],
            )?
            .is_empty()
        {
            return Err("Local checkout changed during the update check. Try again.".into());
        }
        git(&root, &["merge", "--ff-only", &remote])?;
        return build(&root, &remote);
    }

    let stamp =
        std::fs::read_to_string(root.join("target/inchception-built-commit")).unwrap_or_default();
    if stamp.trim() != local || !root.join("target/release/inchception.exe").is_file() {
        if ask(
            "Source is current, but the latest local build is not recorded. Build and launch now?",
        ) {
            return build(&root, &local);
        }
        if root.join("target/release/inchception.exe").is_file() {
            launch(&root)?;
        }
        return Ok(());
    }

    launch(&root)
}
