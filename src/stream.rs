use std::io;
use std::io::Read;

use crate::FlacError;
use crate::error::DecodeError;
use crate::frame::FrameDecoder;
use crate::frame::FrameView;
use crate::md5::Md5Status;
use crate::md5::Md5Verifier;
use crate::metadata::StreamInfo;
use crate::metadata::StreamMetadata;
use crate::metadata::parse_stream_metadata;
use crate::simd::CpuFeatures;

const DEFAULT_BUFFER_SIZE: usize = 64 * 1024;

pub struct StreamingDecoder<R> {
    reader: R,
    buffer: Vec<u8>,
    start: usize,
    buffer_size: usize,
    metadata: StreamMetadata,
    frame_decoder: FrameDecoder,
    md5: Md5Verifier,
    eof: bool,
}

impl<R: Read> StreamingDecoder<R> {
    pub fn new(reader: R) -> Result<Self, DecodeError> {
        Self::with_buffer_size(reader, DEFAULT_BUFFER_SIZE)
    }

    pub fn with_buffer_size(mut reader: R, buffer_size: usize) -> Result<Self, DecodeError> {
        if buffer_size == 0 {
            let error = io::Error::new(
                io::ErrorKind::InvalidInput,
                "streaming buffer size must be greater than zero",
            );
            return Err(error.into());
        }

        let mut buffer = Vec::with_capacity(buffer_size.max(4));
        let metadata = loop {
            match parse_stream_metadata(&buffer) {
                Ok(metadata) => break metadata,
                Err(FlacError::InvalidStreamMarker) if buffer.len() < 4 => {}
                Err(FlacError::UnexpectedEof) => {}
                Err(error) => return Err(error.into()),
            }

            if !read_more(&mut reader, &mut buffer, buffer_size)? {
                return Err(FlacError::UnexpectedEof.into());
            }
        };

        let audio_offset = metadata.audio_offset;
        buffer.copy_within(audio_offset.., 0);
        let remaining = buffer.len() - audio_offset;
        buffer.truncate(remaining);

        let frame_reserve = (metadata.stream_info.max_frame_size as usize)
            .saturating_add(buffer_size)
            .max(buffer_size);
        buffer.reserve(frame_reserve.saturating_sub(buffer.capacity()));

        let channel_count = usize::from(metadata.stream_info.channels);
        let max_block_size = usize::from(metadata.stream_info.max_block_size);
        let frame_decoder = FrameDecoder::new(channel_count, max_block_size);
        let md5 = Md5Verifier::new(&metadata.stream_info, max_block_size);

        Ok(Self {
            reader,
            buffer,
            start: 0,
            buffer_size,
            metadata,
            frame_decoder,
            md5,
            eof: false,
        })
    }

    pub fn metadata(&self) -> &StreamMetadata {
        &self.metadata
    }

    pub fn stream_info(&self) -> &StreamInfo {
        &self.metadata.stream_info
    }

    pub fn buffer_size(&self) -> usize {
        self.buffer_size
    }

    pub fn buffered_bytes(&self) -> usize {
        self.buffer.len() - self.start
    }

    pub fn cpu_features(&self) -> CpuFeatures {
        self.frame_decoder.cpu_features()
    }

    pub fn md5_status(&self) -> Md5Status {
        self.md5.status()
    }

    pub fn next_frame(&mut self) -> Result<Option<FrameView<'_>>, DecodeError> {
        let Self {
            reader,
            buffer,
            start,
            buffer_size,
            metadata,
            frame_decoder,
            md5,
            eof,
        } = self;

        loop {
            if *start < buffer.len() {
                match frame_decoder.decode(&buffer[*start..], &metadata.stream_info) {
                    Ok(result) => {
                        let frame_length = result.frame_length;
                        let channel_count =
                            usize::from(result.header.channel_assignment.channel_count());
                        md5.update_frame(
                            &frame_decoder.channels()[..channel_count],
                            result.header.block_size as usize,
                        )?;
                        *start += frame_length;
                        if *start == buffer.len() {
                            buffer.clear();
                            *start = 0;
                        }

                        return Ok(Some(FrameView {
                            header: result.header,
                            frame_length,
                            samples: frame_decoder.channels(),
                        }));
                    }
                    Err(FlacError::UnexpectedEof) if !*eof => {}
                    Err(error) => return Err(error.into()),
                }
            } else if *eof {
                return Ok(None);
            }

            if *eof {
                return Err(FlacError::UnexpectedEof.into());
            }

            if *start > 0 {
                buffer.copy_within(*start.., 0);
                let remaining = buffer.len() - *start;
                buffer.truncate(remaining);
                *start = 0;
            }

            if !read_more(reader, buffer, *buffer_size)? {
                *eof = true;
            }
        }
    }
}

fn read_more<R: Read>(
    reader: &mut R,
    buffer: &mut Vec<u8>,
    buffer_size: usize,
) -> Result<bool, DecodeError> {
    let start = buffer.len();
    buffer.resize(start + buffer_size, 0);

    loop {
        match reader.read(&mut buffer[start..]) {
            Ok(0) => {
                buffer.truncate(start);
                return Ok(false);
            }
            Ok(read) => {
                buffer.truncate(start + read);
                return Ok(true);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
                buffer.truncate(start);
                return Err(error.into());
            }
        }
    }
}
