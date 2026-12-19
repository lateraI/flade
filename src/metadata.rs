use crate::FlacError;

const STREAM_MARKER: &[u8; 4] = b"fLaC";
const STREAM_INFO_LENGTH: usize = 34;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamInfo {
    pub min_block_size: u16,
    pub max_block_size: u16,
    pub min_frame_size: u32,
    pub max_frame_size: u32,
    pub sample_rate: u32,
    pub channels: u8,
    pub bits_per_sample: u8,
    pub total_samples: u64,
    pub md5: [u8; 16],
}

impl StreamInfo {
    pub fn parse(data: &[u8]) -> Result<Self, FlacError> {
        if data.len() != STREAM_INFO_LENGTH {
            return Err(FlacError::InvalidStreamInfo);
        }

        let min_block_size = u16::from_be_bytes([data[0], data[1]]);
        let max_block_size = u16::from_be_bytes([data[2], data[3]]);
        let min_frame_size = u32::from_be_bytes([0, data[4], data[5], data[6]]);
        let max_frame_size = u32::from_be_bytes([0, data[7], data[8], data[9]]);
        let packed = u64::from_be_bytes([
            data[10], data[11], data[12], data[13], data[14], data[15], data[16], data[17],
        ]);

        let sample_rate = ((packed >> 44) & 0x000F_FFFF) as u32;
        let channels = (((packed >> 41) & 0x7) as u8) + 1;
        let bits_per_sample = (((packed >> 36) & 0x1F) as u8) + 1;
        let total_samples = packed & 0x0000_000F_FFFF_FFFF;
        let mut md5 = [0u8; 16];
        md5.copy_from_slice(&data[18..34]);
        let info = Self {
            min_block_size,
            max_block_size,
            min_frame_size,
            max_frame_size,
            sample_rate,
            channels,
            bits_per_sample,
            total_samples,
            md5,
        };
        info.validate()?;
        Ok(info)
    }

    fn validate(&self) -> Result<(), FlacError> {
        if self.min_block_size < 16
            || self.max_block_size < self.min_block_size
            || self.sample_rate == 0
            || !(1..=8).contains(&self.channels)
            || !(4..=32).contains(&self.bits_per_sample)
        {
            return Err(FlacError::InvalidStreamInfo);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetadataBlockType {
    StreamInfo,
    Padding,
    Application,
    SeekTable,
    VorbisComment,
    CueSheet,
    Picture,
    Unknown(u8),
}

impl MetadataBlockType {
    pub fn name(self) -> &'static str {
        match self {
            Self::StreamInfo => "STREAMINFO",
            Self::Padding => "PADDING",
            Self::Application => "APPLICATION",
            Self::SeekTable => "SEEKTABLE",
            Self::VorbisComment => "VORBIS_COMMENT",
            Self::CueSheet => "CUESHEET",
            Self::Picture => "PICTURE",
            Self::Unknown(_) => "UNKNOWN",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetadataBlock {
    pub block_type: MetadataBlockType,
    pub offset: usize,
    pub length: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeekPoint {
    pub sample_number: u64,
    pub stream_offset: u64,
    pub frame_samples: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamMetadata {
    pub stream_info: StreamInfo,
    pub blocks: Vec<MetadataBlock>,
    pub seek_points: Vec<SeekPoint>,
    pub audio_offset: usize,
}

pub fn parse_stream_metadata(data: &[u8]) -> Result<StreamMetadata, FlacError> {
    if !data.starts_with(STREAM_MARKER) {
        return Err(FlacError::InvalidStreamMarker);
    }

    let mut offset = STREAM_MARKER.len();
    let mut stream_info = None;
    let mut blocks = Vec::new();
    let mut seek_points = Vec::new();

    loop {
        if data.len() - offset < 4 {
            return Err(FlacError::UnexpectedEof);
        }

        let header = data[offset];
        let is_last = (header & 0x80) != 0;
        let raw_type = header & 0x7F;
        let length = ((data[offset + 1] as usize) << 16)
            | ((data[offset + 2] as usize) << 8)
            | data[offset + 3] as usize;
        offset += 4;

        if raw_type == 127 {
            return Err(FlacError::InvalidMetadataBlock);
        }

        let block_type = match raw_type {
            0 => MetadataBlockType::StreamInfo,
            1 => MetadataBlockType::Padding,
            2 => MetadataBlockType::Application,
            3 => MetadataBlockType::SeekTable,
            4 => MetadataBlockType::VorbisComment,
            5 => MetadataBlockType::CueSheet,
            6 => MetadataBlockType::Picture,
            other => MetadataBlockType::Unknown(other),
        };

        let end = offset
            .checked_add(length)
            .ok_or(FlacError::InvalidMetadataBlock)?;

        if end > data.len() {
            return Err(FlacError::UnexpectedEof);
        }

        if block_type == MetadataBlockType::StreamInfo {
            if stream_info.is_some() {
                return Err(FlacError::InvalidMetadataBlock);
            }
            stream_info = Some(StreamInfo::parse(&data[offset..end])?);
        }

        if block_type == MetadataBlockType::SeekTable {
            if length % 18 != 0 {
                return Err(FlacError::InvalidMetadataBlock);
            }

            let mut position = offset;
            while position < end {
                let sample_number = u64::from_be_bytes([
                    data[position],
                    data[position + 1],
                    data[position + 2],
                    data[position + 3],
                    data[position + 4],
                    data[position + 5],
                    data[position + 6],
                    data[position + 7],
                ]);
                let stream_offset = u64::from_be_bytes([
                    data[position + 8],
                    data[position + 9],
                    data[position + 10],
                    data[position + 11],
                    data[position + 12],
                    data[position + 13],
                    data[position + 14],
                    data[position + 15],
                ]);
                let frame_samples = u16::from_be_bytes([data[position + 16], data[position + 17]]);

                if sample_number != u64::MAX {
                    seek_points.push(SeekPoint {
                        sample_number,
                        stream_offset,
                        frame_samples,
                    });
                }
                position += 18;
            }
        }

        blocks.push(MetadataBlock {
            block_type,
            offset,
            length,
        });
        offset = end;

        if is_last {
            break;
        }
    }

    let stream_info = stream_info.ok_or(FlacError::MissingStreamInfo)?;
    Ok(StreamMetadata {
        stream_info,
        blocks,
        seek_points,
        audio_offset: offset,
    })
}

#[cfg(test)]
mod tests {
    use super::parse_stream_metadata;
    use crate::FlacError;

    fn stream_info_payload(
        sample_rate: u32,
        channels: u8,
        bits_per_sample: u8,
        total_samples: u64,
    ) -> [u8; 34] {
        let mut payload = [0u8; 34];
        payload[0..2].copy_from_slice(&4096u16.to_be_bytes());
        payload[2..4].copy_from_slice(&4096u16.to_be_bytes());

        let packed = (u64::from(sample_rate) << 44)
            | (u64::from(channels - 1) << 41)
            | (u64::from(bits_per_sample - 1) << 36)
            | total_samples;
        payload[10..18].copy_from_slice(&packed.to_be_bytes());

        payload
    }

    #[test]
    fn parses_stream_info_and_skips_audio() {
        let payload = stream_info_payload(44_100, 2, 16, 123_456);
        let mut data = Vec::from(b"fLaC");
        data.extend_from_slice(&[0x80, 0, 0, 34]);
        data.extend_from_slice(&payload);
        data.extend_from_slice(&[0xFF, 0xF8]);
        let metadata = parse_stream_metadata(&data).unwrap();
        assert_eq!(metadata.audio_offset, 42);
        assert_eq!(metadata.stream_info.sample_rate, 44_100);
        assert_eq!(metadata.stream_info.channels, 2);
        assert_eq!(metadata.stream_info.bits_per_sample, 16);
        assert_eq!(metadata.stream_info.total_samples, 123_456);
    }

    #[test]
    fn rejects_missing_stream_info() {
        let data = [b'f', b'L', b'a', b'C', 0x81, 0, 0, 0];
        assert_eq!(
            parse_stream_metadata(&data),
            Err(FlacError::MissingStreamInfo)
        );
    }
}
