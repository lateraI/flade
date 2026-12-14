use std::error::Error;
use std::fs::File;
use std::path::PathBuf;
use std::process::ExitCode;

use flade::BlockingStrategy;
use flade::StreamingDecoder;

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

    let file = File::open(path)?;
    let mut decoder = StreamingDecoder::new(file)?;
    let stream_info = decoder.stream_info();

    println!(
        "{} Hz, {} channel(s), {} bits, {} samples",
        stream_info.sample_rate,
        stream_info.channels,
        stream_info.bits_per_sample,
        stream_info.total_samples
    );

    let metadata = decoder.metadata();
    for block in &metadata.blocks {
        println!("{} block: {} bytes", block.block_type.name(), block.length);
    }

    let mut frame_count = 0u64;
    let mut sample_count = 0u64;
    let mut peak = 0i64;

    while let Some(frame) = decoder.next_frame()? {
        if frame_count == 0 {
            let header = &frame.header;
            let blocking = match header.blocking_strategy {
                BlockingStrategy::Fixed => "fixed",
                BlockingStrategy::Variable => "variable",
            };

            println!(
                "first frame: {} strategy, block size {}, number {}, {} Hz, {} channel(s), {} bits, {} bytes",
                blocking,
                header.block_size,
                header.number,
                header.sample_rate,
                header.channel_assignment.channel_count(),
                header.bits_per_sample,
                frame.frame_length
            );
        }

        frame_count += 1;
        sample_count += u64::from(frame.header.block_size);
        for sample in frame.samples.iter().flatten() {
            peak = peak.max(i64::from(*sample).abs());
        }
    }

    println!(
        "decoded {} frame(s), {} sample(s) per channel, peak {}",
        frame_count, sample_count, peak
    );

    Ok(())
}
