#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
#[path = "../launcher_windows.rs"]
mod launcher_windows;

fn main() -> std::process::ExitCode {
    #[cfg(windows)]
    {
        if let Err(error) = launcher_windows::run() {
            launcher_windows::show_error(&error);
            return std::process::ExitCode::FAILURE;
        }
        std::process::ExitCode::SUCCESS
    }
    #[cfg(not(windows))]
    {
        eprintln!("The graphical update launcher is currently Windows-only.");
        std::process::ExitCode::FAILURE
    }
}
