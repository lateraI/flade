use crate::FlacError;
use crate::bit_reader::BitReader;
use crate::crc::crc8;
use crate::crc::crc16;
use crate::metadata::StreamInfo;
use crate::simd::CpuFeatures;
use crate::simd::left_side_to_right;
use crate::simd::lpc_dot;
use crate::simd::mid_side_restore;
use crate::simd::right_side_to_left;

const FRAME_SYNC_CODE: u32 = 0x3FFE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockingStrategy {
    Fixed,
    Variable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelAssignment {
    Independent(u8),
    LeftSide,
    RightSide,
    MidSide,
}

impl ChannelAssignment {
    pub fn channel_count(self) -> u8 {
        match self {
            Self::Independent(count) => count,
            Self::LeftSide | Self::RightSide | Self::MidSide => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHeader {
    pub blocking_strategy: BlockingStrategy,
    pub block_size: u32,
    pub sample_rate: u32,
    pub channel_assignment: ChannelAssignment,
    pub bits_per_sample: u8,
    pub number: u64,
    pub header_length: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedFrame {
    pub header: FrameHeader,
    pub samples: Vec<Vec<i32>>,
    pub frame_length: usize,
}

pub struct FrameView<'a> {
    pub header: FrameHeader,
    pub frame_length: usize,
    pub samples: &'a [Vec<i32>],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameResult {
    pub header: FrameHeader,
    pub frame_length: usize,
}

pub struct FrameDecoder {
    channels: Vec<Vec<i32>>,
    max_block_size: usize,
    features: CpuFeatures,
}

impl FrameDecoder {
    pub fn new(channel_count: usize, max_block_size: usize) -> Self {
        let channels = (0..channel_count)
            .map(|_| Vec::with_capacity(max_block_size))
            .collect();

        Self {
            channels,
            max_block_size,
            features: CpuFeatures::detect(),
        }
    }

    pub fn channels(&self) -> &[Vec<i32>] {
        &self.channels
    }

    pub fn cpu_features(&self) -> CpuFeatures {
        self.features
    }

    pub fn into_channels(self) -> Vec<Vec<i32>> {
        self.channels
    }

    pub fn decode(
        &mut self,
        data: &[u8],
        stream_info: &StreamInfo,
    ) -> Result<FrameResult, FlacError> {
        let header = parse_frame_header(data, stream_info)?;
        let block_size = header.block_size as usize;
        let channel_count = header.channel_assignment.channel_count() as usize;

        if channel_count > self.channels.len() {
            return Err(FlacError::InvalidChannelAssignment);
        }
        if block_size > self.max_block_size {
            return Err(FlacError::InvalidBlockSize);
        }

        let mut reader = BitReader::new(data);
        reader.skip_bits(header.header_length * 8)?;

        let features = self.features;
        let channels = &mut self.channels;

        for (channel, samples) in channels.iter_mut().take(channel_count).enumerate() {
            let bits = channel_bits(&header, channel);
            decode_subframe(&mut reader, block_size, bits, samples, features)?;
        }

        reader.align_to_byte();
        let footer_offset = reader.bit_position() / 8;
        let footer = reader.read_bits(16)? as u16;
        let expected_crc = crc16(&data[..footer_offset]);
        if footer != expected_crc {
            return Err(FlacError::InvalidFrameCrc);
        }

        apply_channel_decorrelation(
            &header.channel_assignment,
            &mut channels[..channel_count],
            features,
        )?;

        Ok(FrameResult {
            header,
            frame_length: footer_offset + 2,
        })
    }
}

pub fn decode_frame(data: &[u8], stream_info: &StreamInfo) -> Result<DecodedFrame, FlacError> {
    let channel_count = usize::from(stream_info.channels);
    let max_block_size = usize::from(stream_info.max_block_size);
    let mut frame_decoder = FrameDecoder::new(channel_count, max_block_size);
    let result = frame_decoder.decode(data, stream_info)?;
    let mut samples = frame_decoder.into_channels();
    let decoded_channels = result.header.channel_assignment.channel_count() as usize;
    samples.truncate(decoded_channels);

    Ok(DecodedFrame {
        header: result.header,
        samples,
        frame_length: result.frame_length,
    })
}

pub fn parse_frame_header(data: &[u8], stream_info: &StreamInfo) -> Result<FrameHeader, FlacError> {
    let mut reader = BitReader::new(data);
    if reader.read_bits(14)? != FRAME_SYNC_CODE {
        return Err(FlacError::InvalidFrameSync);
    }

    if reader.read_bits(1)? != 0 {
        return Err(FlacError::InvalidFrameHeader);
    }

    let blocking_strategy = match reader.read_bits(1)? {
        0 => BlockingStrategy::Fixed,
        _ => BlockingStrategy::Variable,
    };

    let block_size_code = reader.read_bits(4)? as u8;
    let sample_rate_code = reader.read_bits(4)? as u8;
    let channel_code = reader.read_bits(4)? as u8;
    let sample_size_code = reader.read_bits(3)? as u8;

    if reader.read_bits(1)? != 0 {
        return Err(FlacError::InvalidFrameHeader);
    }
    let mut offset = reader.bit_position() / 8;
    let (number, number_length) = decode_utf8_number(&data[offset..])?;
    offset += number_length;

    let block_size = match block_size_code {
        0 => return Err(FlacError::InvalidBlockSize),
        1 => 192,
        2..=5 => 576u32 << (block_size_code - 2),
        6 => {
            let value = *data.get(offset).ok_or(FlacError::UnexpectedEof)?;
            offset += 1;
            u32::from(value) + 1
        }
        7 => {
            let high = *data.get(offset).ok_or(FlacError::UnexpectedEof)?;
            let low = *data.get(offset + 1).ok_or(FlacError::UnexpectedEof)?;
            offset += 2;
            u32::from(u16::from_be_bytes([high, low])) + 1
        }
        8..=15 => 256u32 << (block_size_code - 8),
        _ => return Err(FlacError::InvalidBlockSize),
    };

    let sample_rate = match sample_rate_code {
        0 => stream_info.sample_rate,
        1 => 88_200,
        2 => 176_400,
        3 => 192_000,
        4 => 8_000,
        5 => 16_000,
        6 => 22_050,
        7 => 24_000,
        8 => 32_000,
        9 => 44_100,
        10 => 48_000,
        11 => 96_000,
        12 => {
            let value = *data.get(offset).ok_or(FlacError::UnexpectedEof)?;
            offset += 1;
            u32::from(value) * 1000
        }
        13 => {
            let high = *data.get(offset).ok_or(FlacError::UnexpectedEof)?;
            let low = *data.get(offset + 1).ok_or(FlacError::UnexpectedEof)?;
            offset += 2;
            u32::from(u16::from_be_bytes([high, low]))
        }
        14 => {
            let high = *data.get(offset).ok_or(FlacError::UnexpectedEof)?;
            let low = *data.get(offset + 1).ok_or(FlacError::UnexpectedEof)?;
            offset += 2;
            u32::from(u16::from_be_bytes([high, low])) * 10
        }
        _ => return Err(FlacError::InvalidSampleRate),
    };

    if sample_rate == 0 {
        return Err(FlacError::InvalidSampleRate);
    }

    let channel_assignment = match channel_code {
        0..=7 => ChannelAssignment::Independent(channel_code + 1),
        8 => ChannelAssignment::LeftSide,
        9 => ChannelAssignment::RightSide,
        10 => ChannelAssignment::MidSide,
        _ => return Err(FlacError::InvalidChannelAssignment),
    };

    let bits_per_sample = match sample_size_code {
        0 => stream_info.bits_per_sample,
        1 => 8,
        2 => 12,
        4 => 16,
        5 => 20,
        6 => 24,
        7 => 32,
        _ => return Err(FlacError::InvalidSampleSize),
    };

    let expected_crc = crc8(&data[..offset]);
    let header_crc = *data.get(offset).ok_or(FlacError::UnexpectedEof)?;
    if header_crc != expected_crc {
        return Err(FlacError::InvalidHeaderCrc);
    }
    Ok(FrameHeader {
        blocking_strategy,
        block_size,
        sample_rate,
        channel_assignment,
        bits_per_sample,
        number,
        header_length: offset + 1,
    })
}

fn decode_utf8_number(data: &[u8]) -> Result<(u64, usize), FlacError> {
    let first = *data.first().ok_or(FlacError::UnexpectedEof)?;
    if first < 0x80 {
        return Ok((u64::from(first), 1));
    }

    let (continuation_count, mut value) = match first {
        0xC0..=0xDF => (1usize, u64::from(first & 0x1F)),
        0xE0..=0xEF => (2usize, u64::from(first & 0x0F)),
        0xF0..=0xF7 => (3usize, u64::from(first & 0x07)),
        0xF8..=0xFB => (4usize, u64::from(first & 0x03)),
        0xFC..=0xFD => (5usize, u64::from(first & 0x01)),
        0xFE => (6usize, 0u64),
        _ => return Err(FlacError::InvalidUtf8Number),
    };

    let total_length = continuation_count + 1;
    if data.len() < total_length {
        return Err(FlacError::UnexpectedEof);
    }

    for &byte in &data[1..total_length] {
        if (byte & 0xC0) != 0x80 {
            return Err(FlacError::InvalidUtf8Number);
        }
        value = (value << 6) | u64::from(byte & 0x3F);
    }

    Ok((value, total_length))
}

fn channel_bits(header: &FrameHeader, channel: usize) -> u32 {
    let bits = u32::from(header.bits_per_sample);
    match header.channel_assignment {
        ChannelAssignment::LeftSide | ChannelAssignment::MidSide if channel == 1 => bits + 1,
        ChannelAssignment::RightSide if channel == 0 => bits + 1,
        _ => bits,
    }
}

fn decode_subframe(
    reader: &mut BitReader<'_>,
    block_size: usize,
    bits_per_sample: u32,
    samples: &mut Vec<i32>,
    features: CpuFeatures,
) -> Result<(), FlacError> {
    if block_size == 0 || bits_per_sample == 0 || bits_per_sample > 32 {
        return Err(FlacError::InvalidSubframe);
    }
    if reader.read_bits(1)? != 0 {
        return Err(FlacError::InvalidSubframe);
    }

    samples.clear();
    let subframe_type = reader.read_bits(6)? as u8;
    let has_wasted_bits = reader.read_bits(1)? != 0;
    let wasted_bits = if has_wasted_bits {
        let zeros = reader.read_unary()?;
        let wasted = zeros.checked_add(1).ok_or(FlacError::InvalidSubframe)?;
        if wasted >= u64::from(bits_per_sample) {
            return Err(FlacError::InvalidSubframe);
        }
        wasted as u32
    } else {
        0
    };

    let effective_bits = bits_per_sample - wasted_bits;
    match subframe_type {
        0 => decode_constant(reader, block_size, effective_bits, samples)?,
        1 => decode_verbatim(reader, block_size, effective_bits, samples)?,
        8..=12 => decode_fixed(
            reader,
            block_size,
            effective_bits,
            usize::from(subframe_type - 8),
            samples,
        )?,
        32..=63 => decode_lpc(
            reader,
            block_size,
            effective_bits,
            usize::from(subframe_type - 31),
            samples,
            features,
        )?,
        _ => return Err(FlacError::InvalidSubframe),
    }

    if wasted_bits > 0 {
        for sample in samples {
            *sample = sample.wrapping_shl(wasted_bits);
        }
    }

    Ok(())
}

fn decode_constant(
    reader: &mut BitReader<'_>,
    block_size: usize,
    bits_per_sample: u32,
    samples: &mut Vec<i32>,
) -> Result<(), FlacError> {
    let sample = read_signed(reader, bits_per_sample)?;
    samples.resize(block_size, sample);
    Ok(())
}

fn decode_verbatim(
    reader: &mut BitReader<'_>,
    block_size: usize,
    bits_per_sample: u32,
    samples: &mut Vec<i32>,
) -> Result<(), FlacError> {
    samples.clear();
    for _ in 0..block_size {
        samples.push(read_signed(reader, bits_per_sample)?);
    }
    Ok(())
}

fn decode_fixed(
    reader: &mut BitReader<'_>,
    block_size: usize,
    bits_per_sample: u32,
    order: usize,
    samples: &mut Vec<i32>,
) -> Result<(), FlacError> {
    if order > block_size {
        return Err(FlacError::InvalidSubframe);
    }

    samples.clear();
    for _ in 0..order {
        samples.push(read_signed(reader, bits_per_sample)?);
    }

    match order {
        0 => decode_residual_each(reader, block_size, order, |residual| {
            push_sample(samples, residual)
        })?,
        1 => {
            let mut last = i64::from(samples[samples.len() - 1]);
            decode_residual_each(reader, block_size, order, |residual| {
                let value = last + residual;
                push_sample(samples, value)?;
                last = value;
                Ok(())
            })?;
        }
        2 => {
            let mut previous = i64::from(samples[samples.len() - 2]);
            let mut last = i64::from(samples[samples.len() - 1]);
            decode_residual_each(reader, block_size, order, |residual| {
                let value = (2 * last - previous) + residual;
                push_sample(samples, value)?;
                previous = last;
                last = value;
                Ok(())
            })?;
        }
        3 => {
            let mut previous2 = i64::from(samples[samples.len() - 3]);
            let mut previous = i64::from(samples[samples.len() - 2]);
            let mut last = i64::from(samples[samples.len() - 1]);
            decode_residual_each(reader, block_size, order, |residual| {
                let value = (3 * last - 3 * previous + previous2) + residual;
                push_sample(samples, value)?;
                previous2 = previous;
                previous = last;
                last = value;
                Ok(())
            })?;
        }
        4 => {
            let mut previous3 = i64::from(samples[samples.len() - 4]);
            let mut previous2 = i64::from(samples[samples.len() - 3]);
            let mut previous = i64::from(samples[samples.len() - 2]);
            let mut last = i64::from(samples[samples.len() - 1]);
            decode_residual_each(reader, block_size, order, |residual| {
                let value = (4 * last - 6 * previous + 4 * previous2 - previous3) + residual;
                push_sample(samples, value)?;
                previous3 = previous2;
                previous2 = previous;
                previous = last;
                last = value;
                Ok(())
            })?;
        }
        _ => return Err(FlacError::InvalidSubframe),
    }

    Ok(())
}

#[inline]
fn push_sample(samples: &mut Vec<i32>, value: i64) -> Result<(), FlacError> {
    if value < i64::from(i32::MIN) || value > i64::from(i32::MAX) {
        return Err(FlacError::InvalidSubframe);
    }
    samples.push(value as i32);
    Ok(())
}

fn decode_lpc(
    reader: &mut BitReader<'_>,
    block_size: usize,
    bits_per_sample: u32,
    order: usize,
    samples: &mut Vec<i32>,
    features: CpuFeatures,
) -> Result<(), FlacError> {
    if order > block_size {
        return Err(FlacError::InvalidSubframe);
    }

    samples.clear();
    for _ in 0..order {
        samples.push(read_signed(reader, bits_per_sample)?);
    }

    let precision_code = reader.read_bits(4)?;
    if precision_code == 15 {
        return Err(FlacError::InvalidSubframe);
    }
    let precision = precision_code + 1;

    let shift_raw = reader.read_bits(5)? as i32;
    let shift = if shift_raw >= 16 {
        shift_raw - 32
    } else {
        shift_raw
    };

    let mut coefficients = [0i32; 32];
    for index in 0..order {
        coefficients[order - 1 - index] = read_signed(reader, precision)?;
    }

    if order == 8 && shift >= 0 {
        return decode_lpc_order8_unrolled(
            reader,
            block_size,
            samples,
            &coefficients[..8],
            shift as u32,
        );
    }

    decode_residual_each(reader, block_size, order, |residual| {
        let start = samples.len() - order;
        let sum = lpc_dot(
            &samples[start..start + order],
            &coefficients[..order],
            features,
        );

        if shift >= 0 {
            let prediction = sum >> (shift as u32);
            let value = prediction
                .checked_add(residual)
                .ok_or(FlacError::InvalidSubframe)?;
            push_sample(samples, value)
        } else {
            let prediction = i128::from(sum) << ((-shift) as u32);
            let value = prediction + i128::from(residual);
            if value < i128::from(i32::MIN) || value > i128::from(i32::MAX) {
                return Err(FlacError::InvalidSubframe);
            }
            push_sample(samples, value as i64)
        }
    })
}

fn decode_lpc_order8_unrolled(
    reader: &mut BitReader<'_>,
    block_size: usize,
    samples: &mut Vec<i32>,
    coefficients: &[i32],
    shift: u32,
) -> Result<(), FlacError> {
    let mut w0 = samples[0];
    let mut w1 = samples[1];
    let mut w2 = samples[2];
    let mut w3 = samples[3];
    let mut w4 = samples[4];
    let mut w5 = samples[5];
    let mut w6 = samples[6];
    let mut w7 = samples[7];

    macro_rules! reconstruct {
        ($s0:expr, $s1:expr, $s2:expr, $s3:expr, $s4:expr, $s5:expr, $s6:expr, $s7:expr, $residual:expr) => {{
            let p0 = i64::from($s0) * i64::from(coefficients[0]);
            let p1 = i64::from($s1) * i64::from(coefficients[1]);
            let p2 = i64::from($s2) * i64::from(coefficients[2]);
            let p3 = i64::from($s3) * i64::from(coefficients[3]);
            let p4 = i64::from($s4) * i64::from(coefficients[4]);
            let p5 = i64::from($s5) * i64::from(coefficients[5]);
            let p6 = i64::from($s6) * i64::from(coefficients[6]);
            let p7 = i64::from($s7) * i64::from(coefficients[7]);
            let sum = ((p0 + p1) + (p2 + p3)) + ((p4 + p5) + (p6 + p7));
            let prediction = sum >> shift;
            let value = prediction + $residual;
            if value < i64::from(i32::MIN) || value > i64::from(i32::MAX) {
                return Err(FlacError::InvalidSubframe);
            }
            value as i32
        }};
    }

    let parameter_bits = match reader.read_bits(2)? {
        0 => 4u32,
        1 => 5u32,
        _ => return Err(FlacError::InvalidResidual),
    };
    let partition_order = reader.read_bits(4)? as usize;
    let partition_count = 1usize << partition_order;
    if block_size % partition_count != 0 {
        return Err(FlacError::InvalidResidual);
    }

    let partition_size = block_size / partition_count;
    let escape = (1u32 << parameter_bits) - 1;
    let mut pending = [0i64; 8];
    let mut pending_count = 0usize;

    for partition in 0..partition_count {
        let sample_count = if partition == 0 {
            if 8 > partition_size {
                return Err(FlacError::InvalidResidual);
            }
            partition_size - 8
        } else {
            partition_size
        };

        let parameter = reader.read_bits(parameter_bits)?;
        let mut raw_bits = 0u32;
        let kind = if parameter == escape {
            raw_bits = reader.read_bits(5)?;
            if raw_bits == 0 { 0u8 } else { 1u8 }
        } else {
            2u8
        };

        for _ in 0..sample_count {
            let residual = match kind {
                0 => 0i64,
                1 => i64::from(read_signed(reader, raw_bits)?),
                _ => reader.read_rice_signed(parameter)?,
            };
            pending[pending_count] = residual;
            pending_count += 1;

            if pending_count == 8 {
                let v0 = reconstruct!(w0, w1, w2, w3, w4, w5, w6, w7, pending[0]);
                let v1 = reconstruct!(w1, w2, w3, w4, w5, w6, w7, v0, pending[1]);
                let v2 = reconstruct!(w2, w3, w4, w5, w6, w7, v0, v1, pending[2]);
                let v3 = reconstruct!(w3, w4, w5, w6, w7, v0, v1, v2, pending[3]);
                let v4 = reconstruct!(w4, w5, w6, w7, v0, v1, v2, v3, pending[4]);
                let v5 = reconstruct!(w5, w6, w7, v0, v1, v2, v3, v4, pending[5]);
                let v6 = reconstruct!(w6, w7, v0, v1, v2, v3, v4, v5, pending[6]);
                let v7 = reconstruct!(w7, v0, v1, v2, v3, v4, v5, v6, pending[7]);
                samples.extend([v0, v1, v2, v3, v4, v5, v6, v7]);
                w0 = v0;
                w1 = v1;
                w2 = v2;
                w3 = v3;
                w4 = v4;
                w5 = v5;
                w6 = v6;
                w7 = v7;
                pending_count = 0;
            }
        }
    }

    for &residual in pending.iter().take(pending_count) {
        let value = reconstruct!(w0, w1, w2, w3, w4, w5, w6, w7, residual);
        samples.push(value);
        w0 = w1;
        w1 = w2;
        w2 = w3;
        w3 = w4;
        w4 = w5;
        w5 = w6;
        w6 = w7;
        w7 = value;
    }

    Ok(())
}

fn decode_residual_each<F>(
    reader: &mut BitReader<'_>,
    block_size: usize,
    order: usize,
    mut handle: F,
) -> Result<(), FlacError>
where
    F: FnMut(i64) -> Result<(), FlacError>,
{
    let parameter_bits = match reader.read_bits(2)? {
        0 => 4u32,
        1 => 5u32,
        _ => return Err(FlacError::InvalidResidual),
    };

    let partition_order = reader.read_bits(4)? as usize;
    let partition_count = 1usize << partition_order;
    if block_size % partition_count != 0 {
        return Err(FlacError::InvalidResidual);
    }

    let partition_size = block_size / partition_count;
    let escape = (1u32 << parameter_bits) - 1;

    for partition in 0..partition_count {
        let sample_count = if partition == 0 {
            if order > partition_size {
                return Err(FlacError::InvalidResidual);
            }
            partition_size - order
        } else {
            partition_size
        };

        let parameter = reader.read_bits(parameter_bits)?;
        if parameter == escape {
            let raw_bits = reader.read_bits(5)?;
            if raw_bits == 0 {
                for _ in 0..sample_count {
                    handle(0)?;
                }
            } else {
                for _ in 0..sample_count {
                    handle(i64::from(read_signed(reader, raw_bits)?))?;
                }
            }
            continue;
        }

        for _ in 0..sample_count {
            handle(reader.read_rice_signed(parameter)?)?;
        }
    }

    Ok(())
}

fn read_signed(reader: &mut BitReader<'_>, bits: u32) -> Result<i32, FlacError> {
    if bits == 0 {
        return Ok(0);
    }
    if bits > 32 {
        return Err(FlacError::InvalidSubframe);
    }

    let raw = reader.read_bits(bits)?;
    if bits == 32 {
        return Ok(raw as i32);
    }

    let sign_bit = 1u32 << (bits - 1);
    if (raw & sign_bit) != 0 {
        let mask = (1u32 << bits) - 1;
        Ok((raw | !mask) as i32)
    } else {
        Ok(raw as i32)
    }
}

fn apply_channel_decorrelation(
    assignment: &ChannelAssignment,
    channels: &mut [Vec<i32>],
    features: CpuFeatures,
) -> Result<(), FlacError> {
    match *assignment {
        ChannelAssignment::Independent(_) => Ok(()),
        ChannelAssignment::LeftSide => {
            if channels.len() != 2 {
                return Err(FlacError::InvalidChannelAssignment);
            }
            let (left, right) = channels.split_at_mut(1);
            left_side_to_right(&left[0], &mut right[0], features);
            Ok(())
        }
        ChannelAssignment::RightSide => {
            if channels.len() != 2 {
                return Err(FlacError::InvalidChannelAssignment);
            }
            let (side, right) = channels.split_at_mut(1);
            right_side_to_left(&mut side[0], &right[0], features);
            Ok(())
        }
        ChannelAssignment::MidSide => {
            if channels.len() != 2 {
                return Err(FlacError::InvalidChannelAssignment);
            }
            let (mid, side) = channels.split_at_mut(1);
            mid_side_restore(&mut mid[0], &mut side[0], features);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::BlockingStrategy;
    use super::ChannelAssignment;
    use super::parse_frame_header;
    use crate::FlacError;
    use crate::crc::crc8;
    use crate::metadata::StreamInfo;

    fn stream_info() -> StreamInfo {
        StreamInfo {
            min_block_size: 4096,
            max_block_size: 4096,
            min_frame_size: 0,
            max_frame_size: 0,
            sample_rate: 44_100,
            channels: 2,
            bits_per_sample: 16,
            total_samples: 0,
            md5: [0; 16],
        }
    }

    #[test]
    fn parses_fixed_frame_header() {
        let mut header = vec![0xFF, 0xF8, 0xC9, 0x18, 0x00];
        header.push(crc8(&header));
        let parsed = parse_frame_header(&header, &stream_info()).unwrap();

        assert_eq!(parsed.blocking_strategy, BlockingStrategy::Fixed);
        assert_eq!(parsed.block_size, 4096);
        assert_eq!(parsed.sample_rate, 44_100);
        assert_eq!(parsed.channel_assignment, ChannelAssignment::Independent(2));
        assert_eq!(parsed.bits_per_sample, 16);
        assert_eq!(parsed.number, 0);
        assert_eq!(parsed.header_length, 6);
    }

    #[test]
    fn parses_variable_frame_with_optional_fields() {
        let mut header = vec![0xFF, 0xF9, 0x7E, 0x00, 0xC4, 0xAC, 0x13, 0x87, 0x12, 0xC0];
        header.push(crc8(&header));
        let parsed = parse_frame_header(&header, &stream_info()).unwrap();

        assert_eq!(parsed.blocking_strategy, BlockingStrategy::Variable);
        assert_eq!(parsed.block_size, 5000);
        assert_eq!(parsed.sample_rate, 48_000);
        assert_eq!(parsed.channel_assignment, ChannelAssignment::Independent(1));
        assert_eq!(parsed.bits_per_sample, 16);
        assert_eq!(parsed.number, 300);
        assert_eq!(parsed.header_length, 11);
    }

    #[test]
    fn rejects_bad_header_crc() {
        let mut header = vec![0xFF, 0xF8, 0xC9, 0x18, 0x00];
        header.push(crc8(&header) ^ 0xFF);
        assert_eq!(
            parse_frame_header(&header, &stream_info()),
            Err(FlacError::InvalidHeaderCrc)
        );
    }
}
