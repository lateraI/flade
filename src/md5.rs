use std::fmt;
use std::fmt::Display;
use std::fmt::Formatter;

use md5::Digest;
use md5::Md5;

use crate::FlacError;
use crate::metadata::StreamInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Md5Status {
    Missing,
    Verified,
    Mismatch {
        expected: [u8; 16],
        actual: [u8; 16],
    },
    Incomplete {
        hashed_samples: u64,
        total_samples: u64,
    },
    Invalidated,
}

impl Md5Status {
    pub fn is_verified(self) -> bool {
        matches!(self, Self::Verified)
    }

    pub fn is_mismatch(self) -> bool {
        matches!(self, Self::Mismatch { .. })
    }
}

impl Display for Md5Status {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => formatter.write_str("not present"),
            Self::Verified => formatter.write_str("verified"),
            Self::Mismatch { expected, actual } => {
                formatter.write_str("mismatch (expected ")?;
                write_hex(formatter, expected)?;
                formatter.write_str(", got ")?;
                write_hex(formatter, actual)?;
                formatter.write_str(")")
            }
            Self::Incomplete {
                hashed_samples,
                total_samples,
            } => write!(
                formatter,
                "incomplete ({hashed_samples}/{total_samples} samples)"
            ),
            Self::Invalidated => formatter.write_str("unavailable after seek"),
        }
    }
}

fn write_hex(formatter: &mut Formatter<'_>, bytes: &[u8; 16]) -> fmt::Result {
    for byte in bytes {
        write!(formatter, "{byte:02x}")?;
    }
    Ok(())
}

pub struct Md5Verifier {
    hasher: Md5,
    expected: [u8; 16],
    channels: usize,
    bytes_per_sample: usize,
    total_samples: u64,
    hashed_samples: u64,
    buffer: Vec<u8>,
    enabled: bool,
    invalidated: bool,
}

impl Md5Verifier {
    pub fn new(stream_info: &StreamInfo, max_block_size: usize) -> Self {
        let bytes_per_sample = usize::from(stream_info.bits_per_sample.div_ceil(8));
        let channels = usize::from(stream_info.channels);
        let enabled = stream_info.md5 != [0u8; 16];
        let capacity = max_block_size
            .saturating_mul(channels)
            .saturating_mul(bytes_per_sample);

        Self {
            hasher: Md5::new(),
            expected: stream_info.md5,
            channels,
            bytes_per_sample,
            total_samples: stream_info.total_samples,
            hashed_samples: 0,
            buffer: Vec::with_capacity(capacity),
            enabled,
            invalidated: false,
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled && !self.invalidated
    }

    pub fn hashed_samples(&self) -> u64 {
        self.hashed_samples
    }

    pub fn invalidate(&mut self) {
        self.invalidated = true;
    }

    pub fn update_frame(
        &mut self,
        channels: &[Vec<i32>],
        block_size: usize,
    ) -> Result<(), FlacError> {
        if !self.is_enabled() {
            return Ok(());
        }
        if channels.len() < self.channels {
            return Err(FlacError::InvalidChannelAssignment);
        }

        for channel in channels.iter().take(self.channels) {
            if channel.len() < block_size {
                return Err(FlacError::InvalidSubframe);
            }
        }

        let byte_count = block_size
            .checked_mul(self.channels)
            .and_then(|count| count.checked_mul(self.bytes_per_sample))
            .ok_or(FlacError::InvalidSubframe)?;
        self.buffer.resize(byte_count, 0);
        self.pack_samples(channels, block_size);
        self.hasher.update(&self.buffer);
        self.hashed_samples += block_size as u64;
        Ok(())
    }

    fn pack_samples(&mut self, channels: &[Vec<i32>], block_size: usize) {
        let output = &mut self.buffer;

        if self.bytes_per_sample == 2 && self.channels == 2 {
            let left = &channels[0];
            let right = &channels[1];
            let mut offset = 0usize;

            for sample_index in 0..block_size {
                let left_value = left[sample_index] as i16 as u16;
                let right_value = right[sample_index] as i16 as u16;
                output[offset] = left_value as u8;
                output[offset + 1] = (left_value >> 8) as u8;
                output[offset + 2] = right_value as u8;
                output[offset + 3] = (right_value >> 8) as u8;
                offset += 4;
            }
            return;
        }

        let mut offset = 0usize;
        for sample_index in 0..block_size {
            for channel in channels.iter().take(self.channels) {
                let encoded = channel[sample_index].to_le_bytes();
                let end = offset + self.bytes_per_sample;
                output[offset..end].copy_from_slice(&encoded[..self.bytes_per_sample]);
                offset = end;
            }
        }
    }

    pub fn status(&self) -> Md5Status {
        if self.invalidated {
            return Md5Status::Invalidated;
        }
        if !self.enabled {
            return Md5Status::Missing;
        }
        if self.total_samples != 0 && self.hashed_samples != self.total_samples {
            return Md5Status::Incomplete {
                hashed_samples: self.hashed_samples,
                total_samples: self.total_samples,
            };
        }

        let digest = self.hasher.clone().finalize();
        let mut actual = [0u8; 16];
        actual.copy_from_slice(&digest);

        if actual == self.expected {
            Md5Status::Verified
        } else {
            Md5Status::Mismatch {
                expected: self.expected,
                actual,
            }
        }
    }
}
