use crate::FlacError;
use crate::frame::FrameDecoder;
use crate::frame::FrameHeader;
use crate::metadata::StreamInfo;
use crate::metadata::StreamMetadata;
use crate::metadata::parse_stream_metadata;
use crate::simd::CpuFeatures;

pub struct FrameView<'a> {
    pub header: FrameHeader,
    pub frame_length: usize,
    pub samples: &'a [Vec<i32>],
}

pub struct Decoder<'a> {
    data: &'a [u8],
    metadata: StreamMetadata,
    offset: usize,
    frame_decoder: FrameDecoder,
}

impl<'a> Decoder<'a> {
    pub fn new(data: &'a [u8]) -> Result<Self, FlacError> {
        let metadata = parse_stream_metadata(data)?;
        let offset = metadata.audio_offset;
        let channel_count = usize::from(metadata.stream_info.channels);
        let max_block_size = usize::from(metadata.stream_info.max_block_size);
        let frame_decoder = FrameDecoder::new(channel_count, max_block_size);

        Ok(Self {
            data,
            metadata,
            offset,
            frame_decoder,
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

    pub fn cpu_features(&self) -> CpuFeatures {
        self.frame_decoder.cpu_features()
    }

    pub fn next_frame(&mut self) -> Result<Option<FrameView<'_>>, FlacError> {
        if self.offset >= self.data.len() {
            return Ok(None);
        }

        let result = self
            .frame_decoder
            .decode(&self.data[self.offset..], &self.metadata.stream_info)?;
        self.offset += result.frame_length;

        Ok(Some(FrameView {
            header: result.header,
            frame_length: result.frame_length,
            samples: self.frame_decoder.channels(),
        }))
    }
}
