# Inchception

> A screen within a screen.

A Rust-powered window management utility for people whose monitors are bigger than their ambitions

Inchception aims to simulate a smaller physical workspace within a larger display without changing display resolution or resampling the desktop.

## Current status

Early geometry prototype. The CLI computes a centered native-pixel region for a target diagonal with the same aspect ratio as the host. It does not yet resize windows or render black matte overlays. Windows is the first native target; macOS follows later. These are the only supported platforms; Linux is out of scope. See [project.md](project.md) for design and milestones.

## Build and run locally

Install [Rust](https://rustup.rs/) (stable, 1.85 or newer). On Windows, install Visual Studio Build Tools with the Desktop development with C++ workload; on macOS, install Xcode command line tools using `xcode-select --install`.

Windows (PowerShell):

```powershell
New-Item -ItemType Directory -Force -Path 'C:\Development'
Set-Location 'C:\Development'
git clone https://github.com/d-grigoropoulos/Inchception.git
Set-Location 'C:\Development\Inchception'
```

macOS (Terminal):

```sh
mkdir -p ~/Development
cd ~/Development
git clone https://github.com/d-grigoropoulos/Inchception.git
cd Inchception
```

For an existing checkout, move the repository directory (including `.git`) rather than cloning over or deleting uncommitted work. Run the following build commands from the checkout root:

```sh
cargo build --locked
cargo test --locked
cargo run --locked -- 3840 2160 55 32
cargo build --release --locked
```

Arguments: host width in pixels, host height in pixels, host diagonal in inches, target diagonal in inches.

Expected output:

```text
2234 x 1257 px at (803, 451)
```

Run the release binary directly:

- Windows (PowerShell): `.\target\release\inchception.exe 3840 2160 55 32`
- macOS: `./target/release/inchception 3840 2160 55 32`

No external crate dependencies, administrator privileges or GitHub Actions are needed for this prototype. The dimensions assume uniform pixel density and native aspect ratio.

## Development

```sh
rustup component add rustfmt clippy
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

See [AGENTS.md](AGENTS.md) for contributor and coding-agent guidance. This is a personal project; no distribution license has been selected.
