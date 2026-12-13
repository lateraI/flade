use std::fmt;
use std::fmt::Display;
use std::fmt::Formatter;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlacError {
    UnexpectedEof,
    InvalidStreamMarker,
    InvalidMetadataBlock,
    MissingStreamInfo,
    InvalidStreamInfo,
    InvalidReadSize,
    InvalidFrameSync,
    InvalidFrameHeader,
    InvalidUtf8Number,
    InvalidBlockSize,
    InvalidSampleRate,
    InvalidChannelAssignment,
    InvalidSampleSize,
    InvalidHeaderCrc,
    InvalidSubframe,
    InvalidResidual,
    InvalidFrameCrc,
}

impl Display for FlacError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::UnexpectedEof => "unexpected end of input",
            Self::InvalidStreamMarker => "invalid flac stream marker",
            Self::InvalidMetadataBlock => "invalid metadata block",
            Self::MissingStreamInfo => "missing stream info block",
            Self::InvalidStreamInfo => "invalid stream info",
            Self::InvalidReadSize => "bit read exceeds 32 bits",
            Self::InvalidFrameSync => "invalid frame sync code",
            Self::InvalidFrameHeader => "invalid frame header",
            Self::InvalidUtf8Number => "invalid coded frame or sample number",
            Self::InvalidBlockSize => "invalid block size code",
            Self::InvalidSampleRate => "invalid sample rate code",
            Self::InvalidChannelAssignment => "invalid channel assignment",
            Self::InvalidSampleSize => "invalid sample size code",
            Self::InvalidHeaderCrc => "frame header crc mismatch",
            Self::InvalidSubframe => "invalid subframe",
            Self::InvalidResidual => "invalid residual coding",
            Self::InvalidFrameCrc => "frame crc mismatch",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for FlacError {}
