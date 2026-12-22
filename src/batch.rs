use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::thread;

use crate::DecodeError;
use crate::Decoder;
use crate::Md5Status;
use crate::peak_amplitude;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeSummary {
    pub frames: u64,
    pub samples: u64,
    pub peak: i64,
    pub md5: Md5Status,
}

pub fn decode_file(path: &Path) -> Result<DecodeSummary, DecodeError> {
    let data = fs::read(path)?;
    let mut decoder = Decoder::new(&data)?;
    let features = decoder.cpu_features();
    let mut summary = DecodeSummary {
        frames: 0,
        samples: 0,
        peak: 0,
        md5: Md5Status::Missing,
    };

    while let Some(frame) = decoder.next_frame()? {
        summary.frames += 1;
        summary.samples += u64::from(frame.header.block_size);
        summary.peak = summary
            .peak
            .max(i64::from(peak_amplitude(frame.samples, features)));
    }

    summary.md5 = decoder.md5_status();
    Ok(summary)
}

pub fn decode_files_parallel<P>(paths: &[P]) -> Vec<Result<DecodeSummary, DecodeError>>
where
    P: AsRef<Path> + Sync,
{
    if paths.is_empty() {
        return Vec::new();
    }

    let worker_count = thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1)
        .min(paths.len());
    let next_index = AtomicUsize::new(0);
    let (sender, receiver) = mpsc::channel();

    thread::scope(|scope| {
        for _ in 0..worker_count {
            let sender = sender.clone();
            let next_index = &next_index;
            scope.spawn(move || {
                loop {
                    let index = next_index.fetch_add(1, Ordering::Relaxed);
                    if index >= paths.len() {
                        break;
                    }

                    let result = decode_file(paths[index].as_ref());
                    if sender.send((index, result)).is_err() {
                        break;
                    }
                }
            });
        }

        drop(sender);
        let mut results: Vec<(usize, Result<DecodeSummary, DecodeError>)> =
            receiver.iter().collect();
        results.sort_by_key(|(index, _)| *index);
        results.into_iter().map(|(_, result)| result).collect()
    })
}
