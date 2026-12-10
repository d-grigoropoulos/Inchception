//! Manually started Windows launcher: check GitHub, optionally build, then launch.
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::ptr::null_mut;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_DEFBUTTON2, MB_ICONERROR, MB_ICONQUESTION, MB_OK, MB_YESNO, MessageBoxW,
};

// Process creation flags from WinBase.h; no extra bindings are necessary.
const CREATE_NO_WINDOW: u32 = 0x08000000;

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
    let staging = target.join("launcher-build");
    let log_path = target.join("inchception-build.log");
    std::fs::create_dir_all(&staging)
        .map_err(|e| format!("Cannot create local build directory: {e}"))?;
    let log = std::fs::File::create(&log_path)
        .map_err(|e| format!("Cannot create build log: {e}"))?;
    let stderr = log
        .try_clone()
        .map_err(|e| format!("Cannot open build log for diagnostics: {e}"))?;

    // Build the GUI in isolation: a failed Cargo invocation cannot replace the
    // previously installed GUI or the running launcher. The manual script
    // remains responsible for rebuilding the launcher and geometry CLI.
    let result = Command::new("cargo")
        .args([
            "build",
            "--release",
            "--locked",
            "--bin",
            "inchception",
            "--target-dir",
        ])
        .arg(&staging)
        .current_dir(root)
        .env("CARGO_TERM_COLOR", "never")
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(stderr))
        .status()
        .map_err(|e| format!("Cannot start Cargo: {e}"))?;
    if !result.success() {
        let detail = std::fs::read_to_string(&log_path).unwrap_or_default();
        let tail: String = detail
            .chars()
            .rev()
            .take(1400)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if ask(&format!(
            "Local build failed ({result}). The installed GUI was not replaced or launched.\n\n{tail}\n\nOpen the full local build log in Notepad?"
        )) {
            Command::new("notepad.exe")
                .arg(&log_path)
                .spawn()
                .map_err(|e| format!("Cannot open log {}: {e}", log_path.display()))?;
        }
        return Ok(());
    }

    if git(root, &["rev-parse", "HEAD"])? != expected
        || !git(root, &["status", "--porcelain", "--untracked-files=normal"])?.is_empty()
    {
        return Err("Source changed during the build. No application was installed.".into());
    }
    let built = staging.join("release/inchception.exe");
    if !built.is_file() {
        return Err("Build completed but the expected executable is missing.".into());
    }
    let installed = target.join("release/inchception.exe");
    std::fs::create_dir_all(target.join("release"))
        .map_err(|e| format!("Cannot create release directory: {e}"))?;
    // Copy rather than move the Cargo artifact so incremental builds can reuse it.
    // Rename the sibling temporary file over the installed GUI only after copying.
    let pending = target.join("release/inchception-update.tmp");
    std::fs::copy(&built, &pending)
        .map_err(|e| format!("Cannot stage updated executable: {e}"))?;
    ensure_closed(root)?;
    std::fs::rename(&pending, &installed)
        .map_err(|e| format!("Cannot replace the installed GUI: {e}"))?;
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
