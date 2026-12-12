const CRC8_POLYNOMIAL: u8 = 0x07;
const CRC16_POLYNOMIAL: u16 = 0x8005;

const fn build_crc8_table() -> [u8; 256]
{
    let mut table = [0u8; 256];
    let mut index = 0usize;
    while index < 256
    {
        let mut value = index as u8;
        let mut bit = 0;
        while bit < 8
        {
            if (value & 0x80) != 0
            {
                value = (value << 1) ^ CRC8_POLYNOMIAL;
            }
            else
            {
                value <<= 1;
            }
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
}

const fn build_crc16_table() -> [u16; 256]
{
    let mut table = [0u16; 256];
    let mut index = 0usize;
    while index < 256
    {
        let mut value = (index as u16) << 8;
        let mut bit = 0;
        while bit < 8
        {
            if (value & 0x8000) != 0
            {
                value = (value << 1) ^ CRC16_POLYNOMIAL;
            }
            else
            {
                value <<= 1;
            }
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
}

static CRC8_TABLE: [u8; 256] = build_crc8_table();
static CRC16_TABLE: [u16; 256] = build_crc16_table();

pub fn crc8(data: &[u8]) -> u8
{
    let mut crc = 0u8;
    for &byte in data
    {
        crc = CRC8_TABLE[(crc ^ byte) as usize];
    }
    crc
}

pub fn crc16(data: &[u8]) -> u16
{
    let mut crc = 0u16;
    for &byte in data
    {
        let index = ((crc >> 8) as u8 ^ byte) as usize;
        crc = (crc << 8) ^ CRC16_TABLE[index];
    }
    crc
}

#[cfg(test)]
mod tests
{
    use super::crc8;
    use super::crc16;

    #[test]
    fn checks_known_crc_values()
    {
        let data = b"123456789";
        assert_eq!(crc8(data), 0xF4);
        assert_eq!(crc16(data), 0xFEE8);
    }
}
