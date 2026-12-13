use crate::FlacError;
use crate::frame::DecodedFrame;
use crate::frame::decode_frame;
use crate::metadata::StreamInfo;
use crate::metadata::StreamMetadata;
use crate::metadata::parse_stream_metadata;

pub struct Decoder<'a> {
    data: &'a [u8],
    metadata: StreamMetadata,
    offset: usize,
}

impl<'a> Decoder<'a> {
    pub fn new(data: &'a [u8]) -> Result<Self, FlacError> {
        let metadata = parse_stream_metadata(data)?;
        let offset = metadata.audio_offset;
        Ok(Self {
            data,
            metadata,
            offset,
        })
    }

    pub fn metadata(&self) -> &StreamMetadata {
        &self.metadata
    }

    pub fn stream_info(&self) -> &StreamInfo {
        &self.metadata.stream_info
    }

    pub fn offset(&self) -> usize {
        self.offset
    }

    pub fn next_frame(&mut self) -> Result<Option<DecodedFrame>, FlacError> {
        if self.offset >= self.data.len() {
            return Ok(None);
        }

        let frame = decode_frame(&self.data[self.offset..], &self.metadata.stream_info)?;
        self.offset += frame.frame_length;
        Ok(Some(frame))
    }
}
