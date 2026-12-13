use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use flade::BlockingStrategy;
use flade::parse_frame_header;
use flade::parse_stream_metadata;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("flade: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args_os().skip(1);

    let path = match (arguments.next(), arguments.next()) {
        (Some(path), None) => PathBuf::from(path),
        _ => {
            let error =
                std::io::Error::new(std::io::ErrorKind::InvalidInput, "usage: flade <file.flac>");
            return Err(error.into());
        }
    };

    let data = fs::read(path)?;
    let metadata = parse_stream_metadata(&data)?;
    let stream_info = &metadata.stream_info;

    println!(
        "{} Hz, {} channel(s), {} bits, {} samples",
        stream_info.sample_rate,
        stream_info.channels,
        stream_info.bits_per_sample,
        stream_info.total_samples
    );

    for block in &metadata.blocks {
        println!("{} block: {} bytes", block.block_type.name(), block.length);
    }

    if metadata.audio_offset < data.len() {
        let header = parse_frame_header(&data[metadata.audio_offset..], stream_info)?;
        let blocking = match header.blocking_strategy {
            BlockingStrategy::Fixed => "fixed",
            BlockingStrategy::Variable => "variable",
        };

        println!(
            "first frame: {} strategy, block size {}, number {}, {} Hz, {} channel(s), {} bits",
            blocking,
            header.block_size,
            header.number,
            header.sample_rate,
            header.channel_assignment.channel_count(),
            header.bits_per_sample
        );
    }
    Ok(())
}
