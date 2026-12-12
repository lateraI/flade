use crate::FlacError;
use crate::bit_reader::BitReader;
use crate::crc::crc8;
use crate::metadata::StreamInfo;

const FRAME_SYNC_CODE: u32 = 0x3FFE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockingStrategy
{
    Fixed,
    Variable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelAssignment
{
    Independent(u8),
    LeftSide,
    RightSide,
    MidSide,
}

impl ChannelAssignment
{
    pub fn channel_count(self) -> u8
    {
        match self
        {
            Self::Independent(count) => count,
            Self::LeftSide | Self::RightSide | Self::MidSide => 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameHeader
{
    pub blocking_strategy: BlockingStrategy,
    pub block_size: u32,
    pub sample_rate: u32,
    pub channel_assignment: ChannelAssignment,
    pub bits_per_sample: u8,
    pub number: u64,
    pub header_length: usize,
}

pub fn parse_frame_header(data: &[u8], stream_info: &StreamInfo) -> Result<FrameHeader, FlacError>
{
    let mut reader = BitReader::new(data);
    if reader.read_bits(14)? != FRAME_SYNC_CODE
    {
        return Err(FlacError::InvalidFrameSync);
    }
    if reader.read_bits(1)? != 0
    {
        return Err(FlacError::InvalidFrameHeader);
    }
    let blocking_strategy = match reader.read_bits(1)?
    {
        0 => BlockingStrategy::Fixed,
        _ => BlockingStrategy::Variable,
    };
    let block_size_code = reader.read_bits(4)? as u8;
    let sample_rate_code = reader.read_bits(4)? as u8;
    let channel_code = reader.read_bits(4)? as u8;
    let sample_size_code = reader.read_bits(3)? as u8;
    if reader.read_bits(1)? != 0
    {
        return Err(FlacError::InvalidFrameHeader);
    }
    let mut offset = reader.bit_position() / 8;
    let (number, number_length) = decode_utf8_number(&data[offset..])?;
    offset += number_length;

    let block_size = match block_size_code
    {
        0 => return Err(FlacError::InvalidBlockSize),
        1 => 192,
        2..=5 => 576u32 << (block_size_code - 2),
        6 =>
        {
            let value = *data.get(offset).ok_or(FlacError::UnexpectedEof)?;
            offset += 1;
            u32::from(value) + 1
        }
        7 =>
        {
            let high = *data.get(offset).ok_or(FlacError::UnexpectedEof)?;
            let low = *data.get(offset + 1).ok_or(FlacError::UnexpectedEof)?;
            offset += 2;
            u32::from(u16::from_be_bytes([high, low])) + 1
        }
        8..=15 => 256u32 << (block_size_code - 8),
        _ => return Err(FlacError::InvalidBlockSize),
    };

    let sample_rate = match sample_rate_code
    {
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
        12 =>
        {
            let value = *data.get(offset).ok_or(FlacError::UnexpectedEof)?;
            offset += 1;
            u32::from(value) * 1000
        }
        13 =>
        {
            let high = *data.get(offset).ok_or(FlacError::UnexpectedEof)?;
            let low = *data.get(offset + 1).ok_or(FlacError::UnexpectedEof)?;
            offset += 2;
            u32::from(u16::from_be_bytes([high, low]))
        }
        14 =>
        {
            let high = *data.get(offset).ok_or(FlacError::UnexpectedEof)?;
            let low = *data.get(offset + 1).ok_or(FlacError::UnexpectedEof)?;
            offset += 2;
            u32::from(u16::from_be_bytes([high, low])) * 10
        }
        _ => return Err(FlacError::InvalidSampleRate),
    };
    if sample_rate == 0
    {
        return Err(FlacError::InvalidSampleRate);
    }

    let channel_assignment = match channel_code
    {
        0..=7 => ChannelAssignment::Independent(channel_code + 1),
        8 => ChannelAssignment::LeftSide,
        9 => ChannelAssignment::RightSide,
        10 => ChannelAssignment::MidSide,
        _ => return Err(FlacError::InvalidChannelAssignment),
    };

    let bits_per_sample = match sample_size_code
    {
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
    if header_crc != expected_crc
    {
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

fn decode_utf8_number(data: &[u8]) -> Result<(u64, usize), FlacError>
{
    let first = *data.first().ok_or(FlacError::UnexpectedEof)?;
    if first < 0x80
    {
        return Ok((u64::from(first), 1));
    }
    let (continuation_count, mut value) = match first
    {
        0xC0..=0xDF => (1usize, u64::from(first & 0x1F)),
        0xE0..=0xEF => (2usize, u64::from(first & 0x0F)),
        0xF0..=0xF7 => (3usize, u64::from(first & 0x07)),
        0xF8..=0xFB => (4usize, u64::from(first & 0x03)),
        0xFC..=0xFD => (5usize, u64::from(first & 0x01)),
        0xFE => (6usize, 0u64),
        _ => return Err(FlacError::InvalidUtf8Number),
    };
    let total_length = continuation_count + 1;
    if data.len() < total_length
    {
        return Err(FlacError::UnexpectedEof);
    }
    for &byte in &data[1..total_length]
    {
        if (byte & 0xC0) != 0x80
        {
            return Err(FlacError::InvalidUtf8Number);
        }
        value = (value << 6) | u64::from(byte & 0x3F);
    }
    Ok((value, total_length))
}

#[cfg(test)]
mod tests
{
    use super::BlockingStrategy;
    use super::ChannelAssignment;
    use super::parse_frame_header;
    use crate::FlacError;
    use crate::crc::crc8;
    use crate::metadata::StreamInfo;

    fn stream_info() -> StreamInfo
    {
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
    fn parses_fixed_frame_header()
    {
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
    fn parses_variable_frame_with_optional_fields()
    {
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
    fn rejects_bad_header_crc()
    {
        let mut header = vec![0xFF, 0xF8, 0xC9, 0x18, 0x00];
        header.push(crc8(&header) ^ 0xFF);
        assert_eq!(
            parse_frame_header(&header, &stream_info()),
            Err(FlacError::InvalidHeaderCrc)
        );
    }
}
