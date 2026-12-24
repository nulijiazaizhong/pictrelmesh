use anyhow::{ensure, Result};
use mesh_protocol::Public;
use std::{collections::VecDeque, fs, path::Path};

const FILE: &str = "used-devices.bin";
const LIMIT: usize = 1024;

pub struct Registrations(VecDeque<Public>);

impl Registrations {
    pub fn load() -> Result<Self> {
        let mut entries = VecDeque::new();
        if Path::new(FILE).try_exists()? {
            let bytes = fs::read(FILE)?;
            ensure!(
                bytes.len() <= LIMIT * 32 && bytes.len() % 32 == 0,
                "Invalid device registry"
            );
            for bytes in bytes.chunks_exact(32) {
                entries.push_back(Public::from_slice(bytes).unwrap());
            }
        }
        Ok(Self(entries))
    }
    pub fn used(&self, pk: &Public) -> bool {
        self.0.contains(pk)
    }
    pub fn retire(&mut self, pk: Public) -> Result<()> {
        ensure!(!self.used(&pk), "Registration already used");
        if self.0.len() == LIMIT {
            self.0.pop_front();
        }
        self.0.push_back(pk);
        let bytes: Vec<u8> = self.0.iter().flat_map(|k| k.0).collect();
        fs::write("used-devices.tmp", bytes)?;
        fs::rename("used-devices.tmp", FILE)?;
        Ok(())
    }
}
