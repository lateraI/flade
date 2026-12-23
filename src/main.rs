use std::error::Error;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::process::ExitCode;

use flade::BlockingStrategy;
use flade::Decoder;
use flade::decode_files_parallel;
use flade::peak_amplitude;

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
    let paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();

    if paths.is_empty() {
        let error = io::Error::new(io::ErrorKind::InvalidInput, "usage: flade <file.flac>...");
        return Err(error.into());
    }

    if paths.len() > 1 {
        let results = decode_files_parallel(&paths);
        let mut failures = 0usize;

        for (path, result) in paths.iter().zip(results) {
            match result {
                Ok(summary) => {
                    println!(
                        "{}: {} frame(s), {} sample(s), peak {}, md5 {}",
                        path.display(),
                        summary.frames,
                        summary.samples,
                        summary.peak,
                        summary.md5
                    );
                    if summary.md5.is_mismatch() {
                        failures += 1;
                    }
                }
                Err(error) => {
                    eprintln!("{}: {error}", path.display());
                    failures += 1;
                }
            }
        }

        if failures > 0 {
            let error = io::Error::other(format!("{failures} file(s) failed to decode"));
            return Err(error.into());
        }
        return Ok(());
    }

    run_single(&paths[0])
}

fn run_single(path: &Path) -> Result<(), Box<dyn Error>> {
    let data = std::fs::read(path)?;
    let mut decoder = Decoder::new(&data)?;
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

    let features = decoder.cpu_features();
    let mut frame_count = 0u64;
    let mut sample_count = 0u64;
    let mut peak = 0u32;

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
        peak = peak.max(peak_amplitude(frame.samples, features));
    }

    let md5 = decoder.md5_status();
    println!(
        "decoded {} frame(s), {} sample(s) per channel, peak {}, md5 {}",
        frame_count, sample_count, peak, md5
    );
    if md5.is_mismatch() {
        let error = io::Error::other("md5 mismatch");
        return Err(error.into());
    }

    Ok(())
}
