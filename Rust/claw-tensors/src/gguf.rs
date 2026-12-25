//! GGUF version 3 header.

use crate::{StorageType, TensorInfo};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::HashSet,
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
};

const MAXIMUM_HEADER: u64 = 256 << 20;
const MAXIMUM_STRING: u64 = 32 << 20;
const MAXIMUM_ITEMS: u64 = 10_000_000;

struct Cursor<'a> {
    reader: BufReader<&'a File>,
    position: u64,
    limit: u64,
    items: u64,
}

impl Cursor<'_> {
    fn advance(&mut self, bytes: u64) -> Result<()> {
        self.position = self
            .position
            .checked_add(bytes)
            .filter(|end| *end <= self.limit)
            .context("header is truncated or larger than the limit")?;
        Ok(())
    }
    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.advance(N as u64)?;
        let mut bytes = [0; N];
        self.reader.read_exact(&mut bytes)?;
        Ok(bytes)
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take()?))
    }
    fn skip(&mut self, bytes: u64) -> Result<()> {
        self.advance(bytes)?;
        self.reader.seek_relative(i64::try_from(bytes)?)?;
        Ok(())
    }
    fn string(&mut self) -> Result<String> {
        let length = self.u64()?;
        ensure!(length <= MAXIMUM_STRING, "string is too long");
        self.advance(length)?;
        let mut bytes = vec![0; length as usize];
        self.reader.read_exact(&mut bytes)?;
        String::from_utf8(bytes).context("string is not UTF-8")
    }
    fn skip_value(&mut self, value_type: u32, depth: u8) -> Result<()> {
        self.items += 1;
        ensure!(
            depth < 8 && self.items <= MAXIMUM_ITEMS,
            "metadata is nested too deeply or too long"
        );
        match value_type {
            0 | 1 | 7 => self.skip(1),
            2 | 3 => self.skip(2),
            4..=6 => self.skip(4),
            10..=12 => self.skip(8),
            8 => {
                let length = self.u64()?;
                ensure!(length <= MAXIMUM_STRING, "string is too long");
                self.skip(length)
            }
            9 => {
                let element_type = self.u32()?;
                let count = self.u64()?;
                ensure!(count <= MAXIMUM_ITEMS, "metadata array is too long");
                for _ in 0..count {
                    self.skip_value(element_type, depth + 1)?;
                }
                Ok(())
            }
            _ => bail!("invalid metadata type {value_type}"),
        }
    }
}

pub(crate) fn read_header(file: &File) -> Result<Vec<TensorInfo>> {
    let file_length = file.metadata()?.len();
    let mut reader = BufReader::new(file);
    reader.seek(SeekFrom::Start(0))?;
    let mut cursor = Cursor {
        reader,
        position: 0,
        limit: file_length.min(MAXIMUM_HEADER),
        items: 0,
    };
    ensure!(&cursor.take::<4>()? == b"GGUF", "missing GGUF magic");
    let version = cursor.u32()?;
    ensure!(version == 3, "GGUF version {version} is not supported");
    let tensor_count = cursor.u64()?;
    let key_count = cursor.u64()?;
    ensure!(
        (1..=100_000).contains(&tensor_count) && key_count <= 1_000_000,
        "invalid descriptor counts"
    );
    let mut alignment = 32u64;
    for _ in 0..key_count {
        let key = cursor.string()?;
        let value_type = cursor.u32()?;
        if key == "general.alignment" {
            ensure!(value_type == 4, "general.alignment must be a uint32");
            alignment = u64::from(cursor.u32()?);
        } else {
            cursor.skip_value(value_type, 0)?;
        }
    }
    ensure!(
        alignment.is_power_of_two() && alignment <= 4096,
        "invalid alignment {alignment}"
    );
    let mut names = HashSet::new();
    let mut tensors = Vec::with_capacity(tensor_count as usize);
    for _ in 0..tensor_count {
        let name = cursor.string()?;
        ensure!(
            !name.is_empty() && names.insert(name.clone()),
            "empty or repeated tensor name {name:?}"
        );
        let rank = cursor.u32()?;
        ensure!((1..=4).contains(&rank), "{name}: rank {rank}");
        let mut shape = Vec::new();
        let mut elements = 1usize;
        for _ in 0..rank {
            let extent = usize::try_from(cursor.u64()?)?;
            ensure!(extent > 0, "{name}: empty axis");
            elements = elements.checked_mul(extent).context("shape overflow")?;
            shape.push(extent);
        }
        shape.reverse();
        let storage_type = StorageType::from_ggml_id(cursor.u32()?).context(name.clone())?;
        ensure!(
            shape[shape.len() - 1].is_multiple_of(storage_type.block().0),
            "{name}: rows do not fill whole blocks"
        );
        let offset = cursor.u64()?;
        ensure!(offset % alignment == 0, "{name}: unaligned payload");
        tensors.push(TensorInfo {
            bytes: storage_type.bytes(elements)?,
            name,
            shape,
            storage_type,
            file: 0,
            offset,
        });
    }
    let data_start = cursor.position.next_multiple_of(alignment);
    for tensor in &mut tensors {
        tensor.offset = tensor
            .offset
            .checked_add(data_start)
            .context("offset overflow")?;
    }
    check_ranges(&tensors, file_length)?;
    Ok(tensors)
}

/// Payloads must lie inside the file and must not overlap.
pub(crate) fn check_ranges(tensors: &[TensorInfo], file_length: u64) -> Result<()> {
    let mut order: Vec<&TensorInfo> = tensors.iter().collect();
    order.sort_by_key(|t| t.offset);
    let mut previous_end = 0u64;
    for tensor in order {
        ensure!(
            tensor.offset >= previous_end,
            "{}: payload overlaps another tensor",
            tensor.name
        );
        previous_end = tensor
            .offset
            .checked_add(tensor.bytes as u64)
            .context("offset overflow")?;
        ensure!(
            previous_end <= file_length,
            "{}: payload ends at byte {previous_end}, the file has {file_length}",
            tensor.name
        );
    }
    Ok(())
}
