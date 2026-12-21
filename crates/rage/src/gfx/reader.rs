use super::Error;

pub(super) struct Reader<'a> {
    bytes: &'a [u8],
    pub pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    pub fn take(&mut self, len: usize) -> Result<&'a [u8], Error> {
        let end = self.pos.checked_add(len).ok_or(Error::Limit("字段偏移"))?;
        let data = self
            .bytes
            .get(self.pos..end)
            .ok_or(Error::Truncated("标签数据"))?;
        self.pos = end;
        Ok(data)
    }

    pub fn rest(&self) -> &'a [u8] {
        &self.bytes[self.pos..]
    }

    pub fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        self.take(N)?
            .try_into()
            .map_err(|_| Error::Truncated("固定长度字段"))
    }

    pub fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }
    pub fn u16(&mut self) -> Result<u16, Error> {
        Ok(u16::from_le_bytes(self.array()?))
    }
    pub fn i16(&mut self) -> Result<i16, Error> {
        Ok(i16::from_le_bytes(self.array()?))
    }
    pub fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub fn cstr(&mut self) -> Result<&'a [u8], Error> {
        let len = self
            .rest()
            .iter()
            .position(|&byte| byte == 0)
            .ok_or(Error::Truncated("字符串终止符"))?;
        Ok(&self.take(len + 1)?[..len])
    }
}
