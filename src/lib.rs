pub mod bit_reader;
pub mod crc;
pub mod decoder;
pub mod frame;
pub mod metadata;
pub mod simd;
pub mod stream;

mod error;

pub use decoder::Decoder;
pub use error::DecodeError;
pub use error::FlacError;
pub use frame::BlockingStrategy;
pub use frame::ChannelAssignment;
pub use frame::DecodedFrame;
pub use frame::FrameDecoder;
pub use frame::FrameHeader;
pub use frame::FrameResult;
pub use frame::FrameView;
pub use frame::decode_frame;
pub use frame::parse_frame_header;
pub use metadata::MetadataBlock;
pub use metadata::MetadataBlockType;
pub use metadata::StreamInfo;
pub use metadata::StreamMetadata;
pub use metadata::parse_stream_metadata;
pub use simd::CpuFeatures;
pub use stream::StreamingDecoder;
