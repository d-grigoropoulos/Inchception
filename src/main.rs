#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod windows_gui;

fn main() -> std::process::ExitCode {
    #[cfg(windows)]
    {
        if let Err(error) = windows_gui::run() {
            windows_gui::show_error(&error);
            return std::process::ExitCode::FAILURE;
        }
        std::process::ExitCode::SUCCESS
    }
    #[cfg(not(windows))]
    {
        eprintln!("Use bash macos/build.sh to build the native macOS app, or inchception-cli for geometry.");
        std::process::ExitCode::FAILURE
    }
}
