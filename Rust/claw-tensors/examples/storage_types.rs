//! Storage types in weight files and the bytes that each takes.
//! `cargo run --release --example storage_types -- FILE...`

use claw_tensors::ModelFiles;
use std::{collections::BTreeMap, path::Path};

fn main() -> anyhow::Result<()> {
    for path in std::env::args().skip(1) {
        let mut totals: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        for tensor in ModelFiles::open(Path::new(&path))?.tensors() {
            let name = format!("{:?}", tensor.storage_type);
            let entry = totals.entry(name).or_default();
            *entry = (entry.0 + 1, entry.1 + tensor.bytes);
        }
        println!("{path}");
        for (name, (count, bytes)) in totals {
            println!("  {name}: {count} tensors, {} MiB", bytes >> 20);
        }
    }
    Ok(())
}
