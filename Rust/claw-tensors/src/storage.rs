use anyhow::{Result, bail, ensure};

/// Number formats of stored tensors. Block layouts are those of ggml.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StorageType {
    F32,
    F16,
    Bf16,
    /// 32 signed 8-bit values with one FP16 scale.
    Q8_0,
    /// 32 signed 4-bit values with one FP16 scale.
    Q4_0,
    /// 256 values of 4 bits, eight 6-bit scales and minima.
    Q4K,
    /// 256 values of 5 bits, eight 6-bit scales and minima.
    Q5K,
    /// 256 values of 6 bits, sixteen 8-bit scales.
    Q6K,
}

impl StorageType {
    pub const ALL: [Self; 8] = [
        Self::F32,
        Self::F16,
        Self::Bf16,
        Self::Q8_0,
        Self::Q4_0,
        Self::Q4K,
        Self::Q5K,
        Self::Q6K,
    ];

    /// The identifier used in GGUF files.
    pub fn ggml_id(self) -> u32 {
        match self {
            Self::F32 => 0,
            Self::F16 => 1,
            Self::Q4_0 => 2,
            Self::Q8_0 => 8,
            Self::Q4K => 12,
            Self::Q5K => 13,
            Self::Q6K => 14,
            Self::Bf16 => 30,
        }
    }

    pub fn from_ggml_id(id: u32) -> Result<Self> {
        match Self::ALL.into_iter().find(|t| t.ggml_id() == id) {
            Some(t) => Ok(t),
            None => bail!("unsupported GGML storage type {id}"),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::F32 => "F32",
            Self::F16 => "F16",
            Self::Bf16 => "BF16",
            Self::Q8_0 => "Q8_0",
            Self::Q4_0 => "Q4_0",
            Self::Q4K => "Q4_K",
            Self::Q5K => "Q5_K",
            Self::Q6K => "Q6_K",
        }
    }

    /// (values per block, bytes per block)
    pub fn block(self) -> (usize, usize) {
        match self {
            Self::F32 => (1, 4),
            Self::F16 | Self::Bf16 => (1, 2),
            Self::Q8_0 => (32, 34),
            Self::Q4_0 => (32, 18),
            Self::Q4K => (256, 144),
            Self::Q5K => (256, 176),
            Self::Q6K => (256, 210),
        }
    }

    /// Bytes occupied by `elements` values.
    pub fn bytes(self, elements: usize) -> Result<usize> {
        let (values, bytes) = self.block();
        ensure!(
            elements > 0 && elements.is_multiple_of(values),
            "{elements} values do not fill whole {} blocks",
            self.name()
        );
        (elements / values)
            .checked_mul(bytes)
            .ok_or_else(|| anyhow::anyhow!("storage size overflow"))
    }
}
