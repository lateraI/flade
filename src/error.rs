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
    InvalidSeek,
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
            Self::InvalidSeek => "invalid seek position",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for FlacError {}

#[derive(Debug)]
pub enum DecodeError {
    Io(std::io::Error),
    Flac(FlacError),
}

impl Display for DecodeError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "io error: {error}"),
            Self::Flac(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for DecodeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Flac(error) => Some(error),
        }
    }
}

impl From<FlacError> for DecodeError {
    fn from(error: FlacError) -> Self {
        Self::Flac(error)
    }
}

impl From<std::io::Error> for DecodeError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}
