//! The I2C buses of graphics cards: what a bus can do, whoever provides it. The mainboard's, where the
//! memory sits, isn't one of them and is left alone.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BusKind {
    /// NVIDIA GPU I2C via NVAPI.
    Nvidia,
}

#[derive(Debug, Clone)]
pub struct BusInfo {
    pub name: String,
    pub kind: BusKind,
    pub vendor: u16,
    pub device: u16,
    pub sub_vendor: u16,
    pub sub_device: u16,
    pub port: u8,
}

/// SMBus operations in Linux i2c-dev terms. Errors are negative status codes.
pub trait Bus: Send {
    fn info(&self) -> &BusInfo;
    fn write_quick(&mut self, addr: u8) -> Result<(), i32>;
    fn read_byte(&mut self, addr: u8) -> Result<u8, i32>;
    fn read_byte_data(&mut self, addr: u8, reg: u8) -> Result<u8, i32>;
    fn write_byte_data(&mut self, addr: u8, reg: u8, val: u8) -> Result<(), i32>;
    fn read_word_data(&mut self, addr: u8, reg: u8) -> Result<u16, i32>;
    fn write_word_data(&mut self, addr: u8, reg: u8, val: u16) -> Result<(), i32>;
    /// SMBus block write: register, a length byte, then the bytes .
    fn write_block_data(&mut self, addr: u8, reg: u8, data: &[u8]) -> Result<(), i32> {
        let mut framed = Vec::with_capacity(data.len() + 1);
        framed.push(data.len().min(32) as u8);
        framed.extend_from_slice(&data[..data.len().min(32)]);
        self.write_i2c_block(addr, reg, &framed)
    }
    /// I2C block write: register, then the bytes (no length prefix).
    fn write_i2c_block(&mut self, addr: u8, reg: u8, data: &[u8]) -> Result<(), i32>;
    fn read_i2c_block(&mut self, addr: u8, reg: u8, len: usize) -> Result<Vec<u8>, i32>;
    /// Raw I2C: bytes with no register.
    fn i2c_write(&mut self, addr: u8, data: &[u8]) -> Result<(), i32>;
    fn i2c_read(&mut self, addr: u8, len: usize) -> Result<Vec<u8>, i32>;
}
