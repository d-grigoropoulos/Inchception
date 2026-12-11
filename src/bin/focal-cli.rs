use focal::geometry::{Rect, centered_pixels, centered_region};
use std::process::ExitCode;

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let pixels = args.first().is_some_and(|arg| arg == "--pixels");
    let values = if pixels { &args[1..] } else { &args[..] };
    if values.len() != 4 {
        return Err("usage: focal-cli <width> <height> <host_inches> <target_inches> or focal-cli --pixels <host_width> <host_height> <width> <height>".into());
    }
    let host = Rect {
        x: 0,
        y: 0,
        width: values[0].parse()?,
        height: values[1].parse()?,
    };
    let region = if pixels {
        centered_pixels(host, values[2].parse()?, values[3].parse()?)
            .ok_or("requested dimensions do not fit the host")?
    } else {
        centered_region(host, values[2].parse()?, values[3].parse()?)?
    };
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
            eprintln!("Focal: {error}");
            ExitCode::FAILURE
        }
    }
}
