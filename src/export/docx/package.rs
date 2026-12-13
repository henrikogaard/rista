//! DOCX needs a ZIP container. Parts have fixed ASCII names and bounded sizes,
//! so stored entries need neither compression nor ZIP64 or filesystem access.
use super::ExportError;

#[derive(Default)]
pub(super) struct Package {
    bytes: Vec<u8>,
    directory: Vec<u8>,
    count: u16,
}

impl Package {
    pub fn add(&mut self, name: &str, data: &[u8]) -> Result<(), ExportError> {
        if self.bytes.len() + data.len() > 128 * 1024 * 1024 || self.count == u16::MAX - 1 {
            return Err(ExportError::TooLarge);
        }
        let offset = self.bytes.len() as u32;
        let len = (data.len() as u32).to_le_bytes();
        let mut header = Vec::new();
        // Version 2.0, no flags, STORE, midnight 1980-01-01.
        header.extend([20, 0, 0, 0, 0, 0, 0, 0, 33, 0]);
        header.extend(crc32fast::hash(data).to_le_bytes());
        header.extend(len);
        header.extend(len);
        header.extend((name.len() as u16).to_le_bytes());
        header.extend([0, 0]); // No extra fields.
        self.bytes.extend(b"PK\x03\x04");
        self.bytes.extend(&header);
        self.bytes.extend(name.as_bytes());
        self.bytes.extend(data);
        self.directory.extend(b"PK\x01\x02\x14\x00");
        self.directory.extend(header);
        self.directory.extend([0; 10]); // No comment, split disks or attributes.
        self.directory.extend(offset.to_le_bytes());
        self.directory.extend(name.as_bytes());
        self.count += 1;
        Ok(())
    }

    pub fn finish(mut self) -> Vec<u8> {
        let offset = self.bytes.len() as u32;
        self.bytes.extend(&self.directory);
        self.bytes.extend(b"PK\x05\x06");
        self.bytes.extend([0; 4]);
        self.bytes.extend(self.count.to_le_bytes());
        self.bytes.extend(self.count.to_le_bytes());
        self.bytes
            .extend((self.directory.len() as u32).to_le_bytes());
        self.bytes.extend(offset.to_le_bytes());
        self.bytes.extend([0; 2]);
        self.bytes
    }
}
