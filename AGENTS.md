# Inchception development guidelines

Read [project.md](project.md) before changing architecture or scope. Keep the README accurate.

- Target Windows and macOS only; do not introduce Linux adapters or hosted CI jobs. Use `C:\Development\Inchception` as the standard Windows local checkout.
- Use stable Rust; keep the portable geometry core independent of OS APIs and UI.
- Prefer small, reversible changes and tests. Do not introduce dependencies without a specific need.
- Keep native OS operations in platform adapters. Document unsafe invariants and test window restoration, identity and DPI handling on actual target hardware.
- No telemetry, runtime network services, elevation, drivers or cursor confinement without explicit design approval.
- Never claim window management works based on geometry tests or compilation alone.
- All builds, formatting checks, linting and tests must run locally on Windows or macOS. Do not add GitHub Actions or other hosted build workflows. Commit Cargo.lock. Before a change is considered verified, run cargo fmt --check, cargo clippy --locked --all-targets -- -D warnings, cargo test --locked and cargo build --locked. Report any commands that could not be run.
- Prioritize M1 fit/restore before overlays, tray or workspace confinement. Document changed design decisions in project.md.
