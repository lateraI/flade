use crate::FlacError;

pub struct BitReader<'a> {
    data: &'a [u8],
    bit_position: usize,
}

impl<'a> BitReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            bit_position: 0,
        }
    }

    pub fn bit_position(&self) -> usize {
        self.bit_position
    }

    pub fn skip_bits(&mut self, count: usize) -> Result<(), FlacError> {
        if count > self.remaining_bits() {
            return Err(FlacError::UnexpectedEof);
        }

        self.bit_position += count;
        Ok(())
    }

    pub fn align_to_byte(&mut self) {
        let remainder = self.bit_position % 8;
        if remainder != 0 {
            self.bit_position += 8 - remainder;
        }
    }

    fn remaining_bits(&self) -> usize {
        self.data.len() * 8 - self.bit_position
    }

    #[inline]
    fn load_word(&self, byte_offset: usize) -> u64 {
        let bytes = &self.data[byte_offset..byte_offset + 8];
        u64::from_be_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ])
    }

    #[inline]
    pub fn read_bits(&mut self, count: u32) -> Result<u32, FlacError> {
        if count > 32 {
            return Err(FlacError::InvalidReadSize);
        }

        let count = count as usize;
        if count > self.remaining_bits() {
            return Err(FlacError::UnexpectedEof);
        }

        if count == 0 {
            return Ok(0);
        }

        let byte_offset = self.bit_position / 8;
        let bit_offset = self.bit_position % 8;

        if byte_offset + 8 <= self.data.len() {
            let word = self.load_word(byte_offset);
            let value = ((word << bit_offset) >> (64 - count)) as u32;
            self.bit_position += count;
            return Ok(value);
        }

        let byte_count = (bit_offset + count).div_ceil(8);

        let mut window = 0u64;
        for index in 0..byte_count {
            let byte = self.data[byte_offset + index];
            window = (window << 8) | u64::from(byte);
        }

        let shift = byte_count * 8 - bit_offset - count;
        let mask = (1u64 << count) - 1;
        let value = ((window >> shift) & mask) as u32;

        self.bit_position += count;
        Ok(value)
    }

    #[inline]
    pub fn read_unary(&mut self) -> Result<u64, FlacError> {
        let total_bits = self.data.len() * 8;
        let mut zeros = 0u64;

        loop {
            if self.bit_position >= total_bits {
                return Err(FlacError::UnexpectedEof);
            }

            let byte = self.data[self.bit_position / 8];
            let bit = self.bit_position % 8;
            let available = 8 - bit;
            let shifted = byte << bit;

            if shifted == 0 {
                zeros += available as u64;
                self.bit_position += available;
                continue;
            }

            let leading = shifted.leading_zeros() as usize;
            zeros += leading as u64;
            self.bit_position += leading + 1;
            return Ok(zeros);
        }
    }

    #[inline]
    pub fn read_rice_signed(&mut self, parameter: u32) -> Result<i64, FlacError> {
        if parameter <= 32 && self.bit_position < self.data.len() * 8 {
            let byte_offset = self.bit_position / 8;
            if byte_offset + 8 <= self.data.len() {
                let bit_offset = self.bit_position % 8;
                let shifted = self.load_word(byte_offset) << bit_offset;
                if shifted != 0 {
                    let leading = shifted.leading_zeros() as usize;
                    let consumed = leading + 1 + parameter as usize;
                    if consumed <= 64 - bit_offset {
                        let remainder = if parameter == 0 {
                            0u64
                        } else {
                            let rest = shifted << (leading + 1);
                            rest >> (64 - parameter)
                        };
                        let unsigned = ((leading as u64) << parameter) | remainder;
                        self.bit_position += consumed;
                        return Ok(((unsigned >> 1) as i64) ^ -((unsigned & 1) as i64));
                    }
                }
            }
        }

        let quotient = self.read_unary()?;
        if parameter > 0 && quotient > (u64::MAX >> parameter) {
            return Err(FlacError::InvalidResidual);
        }

        let unsigned = if parameter == 0 {
            quotient
        } else {
            let remainder = self.read_bits(parameter)?;
            (quotient << parameter) | u64::from(remainder)
        };

        Ok(((unsigned >> 1) as i64) ^ -((unsigned & 1) as i64))
    }
}

#[cfg(test)]
mod tests {
    use super::BitReader;
    use crate::FlacError;

    #[test]
    fn reads_values_across_byte_boundaries() {
        let data = [0xAB, 0xCD];
        let mut reader = BitReader::new(&data);
        assert_eq!(reader.read_bits(4), Ok(0xA));
        assert_eq!(reader.read_bits(8), Ok(0xBC));
        assert_eq!(reader.read_bits(4), Ok(0xD));
        assert_eq!(reader.bit_position(), 16);
    }

    #[test]
    fn reads_full_word_across_bytes() {
        let data = [0x12, 0x34, 0x56, 0x78, 0x9A];
        let mut reader = BitReader::new(&data);

        assert_eq!(reader.read_bits(4), Ok(0x1));
        assert_eq!(reader.read_bits(32), Ok(0x2345_6789));
        assert_eq!(reader.read_bits(4), Ok(0xA));
    }

    #[test]
    fn reports_eof_and_invalid_width() {
        let data = [0xAA];
        let mut reader = BitReader::new(&data);
        assert_eq!(reader.read_bits(9), Err(FlacError::UnexpectedEof));
        assert_eq!(reader.read_bits(33), Err(FlacError::InvalidReadSize));
    }
}
