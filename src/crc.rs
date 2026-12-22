const CRC8_POLYNOMIAL: u8 = 0x07;
const CRC16_POLYNOMIAL: u16 = 0x8005;

const fn build_crc8_table() -> [u8; 256] {
    let mut table = [0u8; 256];
    let mut index = 0usize;

    while index < 256 {
        let mut value = index as u8;
        let mut bit = 0;

        while bit < 8 {
            if (value & 0x80) != 0 {
                value = (value << 1) ^ CRC8_POLYNOMIAL;
            } else {
                value <<= 1;
            }
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
}

const fn build_crc16_tables() -> [[u16; 256]; 8] {
    let mut tables = [[0u16; 256]; 8];
    let mut index = 0usize;

    while index < 256 {
        let mut value = (index as u16) << 8;
        let mut bit = 0;

        while bit < 8 {
            if (value & 0x8000) != 0 {
                value = (value << 1) ^ CRC16_POLYNOMIAL;
            } else {
                value <<= 1;
            }
            bit += 1;
        }
        tables[0][index] = value;
        index += 1;
    }

    let mut table_index = 1usize;
    while table_index < 8 {
        let mut index = 0usize;
        while index < 256 {
            let previous = tables[table_index - 1][index];
            tables[table_index][index] = (previous << 8) ^ tables[0][(previous >> 8) as usize];
            index += 1;
        }
        table_index += 1;
    }
    tables
}

static CRC8_TABLE: [u8; 256] = build_crc8_table();
static CRC16_TABLES: [[u16; 256]; 8] = build_crc16_tables();

pub fn crc8(data: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &byte in data {
        crc = CRC8_TABLE[(crc ^ byte) as usize];
    }
    crc
}

pub fn crc16(data: &[u8]) -> u16 {
    let mut crc = 0u16;
    let mut chunks = data.chunks_exact(8);

    for chunk in &mut chunks {
        let high = (crc >> 8) as u8;
        let low = crc as u8;
        crc = CRC16_TABLES[7][(high ^ chunk[0]) as usize]
            ^ CRC16_TABLES[6][(low ^ chunk[1]) as usize]
            ^ CRC16_TABLES[5][chunk[2] as usize]
            ^ CRC16_TABLES[4][chunk[3] as usize]
            ^ CRC16_TABLES[3][chunk[4] as usize]
            ^ CRC16_TABLES[2][chunk[5] as usize]
            ^ CRC16_TABLES[1][chunk[6] as usize]
            ^ CRC16_TABLES[0][chunk[7] as usize];
    }

    for &byte in chunks.remainder() {
        let index = ((crc >> 8) as u8 ^ byte) as usize;
        crc = (crc << 8) ^ CRC16_TABLES[0][index];
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::crc8;
    use super::crc16;

    #[test]
    fn checks_known_crc_values() {
        let data = b"123456789";
        assert_eq!(crc8(data), 0xF4);
        assert_eq!(crc16(data), 0xFEE8);
    }
}
