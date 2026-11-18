// The harness may set TMPDIR inside a Git tree. Generated artifacts must remain
// outside source checkouts, so the Linux experiment tests use explicit scratch.
pub fn tempdir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("claw-wsp-test-")
        .tempdir_in("/tmp")
        .unwrap()
}

/// Write a little-endian GGUF v3 file: string metadata, then tensors
/// (name, dimensions with ne0 first, storage type, payload), 32-byte aligned.
#[allow(dead_code)]
pub fn write_gguf(
    path: &std::path::Path,
    metadata: &[(&str, &str)],
    tensors: &[(&str, Vec<u64>, u32, Vec<u8>)],
) {
    fn string(out: &mut Vec<u8>, s: &str) {
        out.extend((s.len() as u64).to_le_bytes());
        out.extend(s.as_bytes());
    }
    let mut b = b"GGUF".to_vec();
    b.extend(3u32.to_le_bytes());
    b.extend((tensors.len() as u64).to_le_bytes());
    b.extend((metadata.len() as u64).to_le_bytes());
    for (k, v) in metadata {
        string(&mut b, k);
        b.extend(8u32.to_le_bytes());
        string(&mut b, v);
    }
    let mut offset = 0u64;
    for (name, dims, ty, payload) in tensors {
        string(&mut b, name);
        b.extend((dims.len() as u32).to_le_bytes());
        for d in dims {
            b.extend(d.to_le_bytes());
        }
        b.extend(ty.to_le_bytes());
        b.extend(offset.to_le_bytes());
        offset = (offset + payload.len() as u64).next_multiple_of(32);
    }
    b.resize(b.len().next_multiple_of(32), 0);
    for (_, _, _, payload) in tensors {
        b.extend(payload);
        b.resize(b.len().next_multiple_of(32), 0);
    }
    std::fs::write(path, b).unwrap();
}

#[allow(dead_code)]
pub fn f32_payload(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}
