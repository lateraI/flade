use crate::FlacError;

pub struct BitReader<'a>
{
    data: &'a [u8],
    bit_position: usize,
}

impl<'a> BitReader<'a>
{
    pub fn new(data: &'a [u8]) -> Self
    {
        Self {
            data,
            bit_position: 0,
        }
    }

    pub fn bit_position(&self) -> usize
    {
        self.bit_position
    }

    fn remaining_bits(&self) -> usize
    {
        self.data.len() * 8 - self.bit_position
    }

    pub fn read_bits(&mut self, count: u32) -> Result<u32, FlacError>
    {
        if count > 32
        {
            return Err(FlacError::InvalidReadSize);
        }
        if count as usize > self.remaining_bits()
        {
            return Err(FlacError::UnexpectedEof);
        }
        let mut value = 0u32;
        for _ in 0..count
        {
            let byte = self.data[self.bit_position / 8];
            let shift = 7 - (self.bit_position % 8);
            value = (value << 1) | u32::from((byte >> shift) & 1);
            self.bit_position += 1;
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests
{
    use super::BitReader;
    use crate::FlacError;

    #[test]
    fn reads_values_across_byte_boundaries()
    {
        let data = [0xAB, 0xCD];
        let mut reader = BitReader::new(&data);
        assert_eq!(reader.read_bits(4), Ok(0xA));
        assert_eq!(reader.read_bits(8), Ok(0xBC));
        assert_eq!(reader.read_bits(4), Ok(0xD));
        assert_eq!(reader.bit_position(), 16);
    }

    #[test]
    fn reports_eof_and_invalid_width()
    {
        let data = [0xAA];
        let mut reader = BitReader::new(&data);
        assert_eq!(reader.read_bits(9), Err(FlacError::UnexpectedEof));
        assert_eq!(reader.read_bits(33), Err(FlacError::InvalidReadSize));
    }
}
