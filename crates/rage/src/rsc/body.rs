use std::io::{Read, Write};

use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};

use super::Error;

pub(super) struct ResourceBody {
    header: [u8; 16],
    pub data: Vec<u8>,
}

impl ResourceBody {
    pub fn decode(raw: &[u8]) -> Result<Self, Error> {
        let (header, compressed) = raw
            .split_first_chunk::<16>()
            .ok_or_else(|| Error::Format("容器长度不足 16 字节".into()))?;
        let mut data = Vec::new();
        DeflateDecoder::new(compressed).read_to_end(&mut data)?;
        Ok(Self {
            header: *header,
            data,
        })
    }

    pub fn encode(self) -> Result<Vec<u8>, Error> {
        encode(&self.header, &self.data)
    }
}

pub(super) fn encode(header: &[u8], data: &[u8]) -> Result<Vec<u8>, Error> {
    let mut encoder = DeflateEncoder::new(header.to_vec(), Compression::best());
    encoder.write_all(data)?;
    Ok(encoder.finish()?)
}
