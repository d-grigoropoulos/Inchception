use inchception::geometry::{Rect, centered_region};
use std::process::ExitCode;

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 4 {
        return Err(
            "usage: inchception <width_px> <height_px> <host_inches> <target_inches>".into(),
        );
    }
    let host = Rect {
        x: 0,
        y: 0,
        width: args[0].parse()?,
        height: args[1].parse()?,
    };
    let region = centered_region(host, args[2].parse()?, args[3].parse()?)?;
    println!(
        "{} x {} px at ({}, {})",
        region.width, region.height, region.x, region.y
    );
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Inchception: {error}");
            ExitCode::FAILURE
        }
    }
}
