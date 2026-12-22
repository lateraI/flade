use crate::FlacError;
use crate::frame::FrameDecoder;
use crate::frame::FrameView;
use crate::md5::Md5Status;
use crate::md5::Md5Verifier;
use crate::metadata::StreamInfo;
use crate::metadata::StreamMetadata;
use crate::metadata::parse_stream_metadata;
use crate::simd::CpuFeatures;

pub struct Decoder<'a> {
    data: &'a [u8],
    metadata: StreamMetadata,
    offset: usize,
    sample_position: u64,
    frame_decoder: FrameDecoder,
    md5: Md5Verifier,
}

impl<'a> Decoder<'a> {
    pub fn new(data: &'a [u8]) -> Result<Self, FlacError> {
        let metadata = parse_stream_metadata(data)?;
        let offset = metadata.audio_offset;
        let channel_count = usize::from(metadata.stream_info.channels);
        let max_block_size = usize::from(metadata.stream_info.max_block_size);
        let frame_decoder = FrameDecoder::new(channel_count, max_block_size);
        let md5 = Md5Verifier::new(&metadata.stream_info, max_block_size);

        Ok(Self {
            data,
            metadata,
            offset,
            sample_position: 0,
            frame_decoder,
            md5,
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

    pub fn sample_position(&self) -> u64 {
        self.sample_position
    }

    pub fn cpu_features(&self) -> CpuFeatures {
        self.frame_decoder.cpu_features()
    }

    pub fn md5_status(&self) -> Md5Status {
        self.md5.status()
    }

    pub fn seek(&mut self, target_sample: u64) -> Result<u64, FlacError> {
        self.md5.invalidate();
        let total_samples = self.metadata.stream_info.total_samples;
        if total_samples != 0 && target_sample >= total_samples {
            return Err(FlacError::InvalidSeek);
        }

        let seek_point = self
            .metadata
            .seek_points
            .iter()
            .filter(|point| point.sample_number <= target_sample)
            .max_by_key(|point| point.sample_number);

        let (mut position, mut offset) = match seek_point {
            Some(point) => {
                let stream_offset =
                    usize::try_from(point.stream_offset).map_err(|_| FlacError::InvalidSeek)?;
                let offset = self
                    .metadata
                    .audio_offset
                    .checked_add(stream_offset)
                    .ok_or(FlacError::InvalidSeek)?;
                if offset > self.data.len() {
                    return Err(FlacError::InvalidSeek);
                }
                (point.sample_number, offset)
            }
            None => (0, self.metadata.audio_offset),
        };

        loop {
            if offset >= self.data.len() {
                return Err(FlacError::InvalidSeek);
            }

            let result = self
                .frame_decoder
                .decode(&self.data[offset..], &self.metadata.stream_info)?;
            let frame_end = position + u64::from(result.header.block_size);
            if target_sample < frame_end {
                self.offset = offset;
                self.sample_position = position;
                return Ok(position);
            }

            position = frame_end;
            offset += result.frame_length;
        }
    }

    pub fn next_frame(&mut self) -> Result<Option<FrameView<'_>>, FlacError> {
        if self.offset >= self.data.len() {
            return Ok(None);
        }

        let result = self
            .frame_decoder
            .decode(&self.data[self.offset..], &self.metadata.stream_info)?;
        let channel_count = usize::from(result.header.channel_assignment.channel_count());
        self.md5.update_frame(
            &self.frame_decoder.channels()[..channel_count],
            result.header.block_size as usize,
        )?;
        self.offset += result.frame_length;
        self.sample_position += u64::from(result.header.block_size);

        Ok(Some(FrameView {
            header: result.header,
            frame_length: result.frame_length,
            samples: self.frame_decoder.channels(),
        }))
    }
}
