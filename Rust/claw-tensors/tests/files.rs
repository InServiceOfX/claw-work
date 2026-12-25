//! Synthetic files: valid ones, and one defect at a time.
use claw_tensors::{ModelFiles, StorageType};
use std::{fs, path::PathBuf};
use tempfile::TempDir;

fn string(out: &mut Vec<u8>, s: &str) {
    out.extend((s.len() as u64).to_le_bytes());
    out.extend(s.as_bytes());
}

/// (name, GGUF axes fastest first, ggml type, offset, payload)
type Entry<'a> = (&'a str, Vec<u64>, u32, u64, Vec<u8>);

fn gguf(entries: &[Entry], truncate: usize) -> Vec<u8> {
    let mut b = b"GGUF".to_vec();
    b.extend(3u32.to_le_bytes());
    b.extend((entries.len() as u64).to_le_bytes());
    b.extend(2u64.to_le_bytes());
    string(&mut b, "general.architecture");
    b.extend(8u32.to_le_bytes());
    string(&mut b, "synthetic");
    string(&mut b, "list"); // nested value that must be skipped correctly
    b.extend(9u32.to_le_bytes());
    b.extend(8u32.to_le_bytes());
    b.extend(2u64.to_le_bytes());
    string(&mut b, "a");
    string(&mut b, "bc");
    for (name, axes, ty, offset, _) in entries {
        string(&mut b, name);
        b.extend((axes.len() as u32).to_le_bytes());
        axes.iter().for_each(|a| b.extend(a.to_le_bytes()));
        b.extend(ty.to_le_bytes());
        b.extend(offset.to_le_bytes());
    }
    b.resize(b.len().next_multiple_of(32), 0);
    let start = b.len();
    for (_, _, _, offset, payload) in entries {
        let end = start + *offset as usize + payload.len();
        if b.len() < end {
            b.resize(end, 0);
        }
        b[end - payload.len()..end].copy_from_slice(payload);
    }
    b.truncate(b.len() - truncate);
    b
}

fn write(dir: &TempDir, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.path().join(name);
    fs::write(&path, bytes).unwrap();
    path
}

fn error(path: PathBuf) -> String {
    format!("{:#}", ModelFiles::open(&path).unwrap_err())
}

fn floats(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

#[test]
fn gguf_shapes_are_reversed_and_payloads_read() {
    let dir = TempDir::new().unwrap();
    let matrix: Vec<f32> = (0..6).map(|x| x as f32).collect();
    let mut block = 0x3C00u16.to_le_bytes().to_vec();
    block.extend((0..32).map(|x| x as u8));
    let bytes = gguf(
        &[
            ("matrix", vec![3, 2], 0, 0, floats(&matrix)),
            ("quantized", vec![32], 8, 32, block),
        ],
        0,
    );
    let model = ModelFiles::open(&write(&dir, "m.gguf", &bytes)).unwrap();
    assert_eq!(model.tensor("matrix").unwrap().shape, [2, 3]);
    assert_eq!(model.read_f32("matrix").unwrap(), matrix);
    let quantized = model.tensor("quantized").unwrap();
    assert_eq!(quantized.storage_type, StorageType::Q8_0);
    assert_eq!(quantized.bytes, 34);
    assert_eq!(model.read_f32("quantized").unwrap()[31], 31.);
    assert!(model.tensor_with_shape("matrix", &[3, 2]).is_err());
    assert!(model.tensor("absent").is_err());
}

#[test]
fn defective_gguf_files_are_rejected() {
    let dir = TempDir::new().unwrap();
    let data = floats(&[1.; 16]);
    let good = |offset, ty| gguf(&[("t", vec![16], ty, offset, data.clone())], 0);
    assert!(ModelFiles::open(&write(&dir, "ok", &good(0, 0))).is_ok());
    let cut = gguf(&[("t", vec![16], 0, 0, data.clone())], 4);
    assert!(error(write(&dir, "cut", &cut)).contains("payload ends"));
    assert!(error(write(&dir, "unaligned", &good(8, 0))).contains("unaligned"));
    assert!(error(write(&dir, "type", &good(0, 3))).contains("unsupported GGML"));
    assert!(error(write(&dir, "blocks", &good(0, 8))).contains("whole blocks"));
    let overlap = gguf(
        &[
            ("a", vec![16], 0, 0, data.clone()),
            ("b", vec![16], 0, 32, data.clone()),
        ],
        0,
    );
    assert!(error(write(&dir, "overlap", &overlap)).contains("overlaps"));
    let twice = gguf(
        &[
            ("a", vec![16], 0, 0, data.clone()),
            ("a", vec![16], 0, 64, data),
        ],
        0,
    );
    assert!(error(write(&dir, "twice", &twice)).contains("repeated"));
}

fn safetensors(header: &str, payload: &[u8]) -> Vec<u8> {
    let mut b = (header.len() as u64).to_le_bytes().to_vec();
    b.extend(header.as_bytes());
    b.extend(payload);
    b
}

#[test]
fn sharded_safetensors_open_through_index_or_directory() {
    let dir = TempDir::new().unwrap();
    let one = r#"{"__metadata__":{"format":"pt"},"a":{"dtype":"F32","shape":[1,2],"data_offsets":[0,8]}}"#;
    let two = r#"{"b":{"dtype":"BF16","shape":[2],"data_offsets":[0,4]}}"#;
    write(
        &dir,
        "m-1.safetensors",
        &safetensors(one, &floats(&[1., 2.])),
    );
    write(
        &dir,
        "m-2.safetensors",
        &safetensors(two, &[0x80, 0x3f, 0x00, 0xc0]),
    );
    let index = write(
        &dir,
        "m.safetensors.index.json",
        br#"{"weight_map":{"a":"m-1.safetensors","b":"m-2.safetensors"}}"#,
    );
    for path in [index, dir.path().to_path_buf()] {
        let model = ModelFiles::open(&path).unwrap();
        assert_eq!(model.read_f32("a").unwrap(), [1., 2.]);
        assert_eq!(model.read_f32("b").unwrap(), [1., -2.]);
        assert_eq!(model.tensors().count(), 2);
    }
}

#[test]
fn defective_safetensors_files_are_rejected() {
    let dir = TempDir::new().unwrap();
    let short = r#"{"a":{"dtype":"F32","shape":[2],"data_offsets":[0,4]}}"#;
    let s = write(&dir, "s", &safetensors(short, &[0; 8]));
    assert!(error(s).contains("does not match"));
    let outside = r#"{"a":{"dtype":"F32","shape":[2],"data_offsets":[4,12]}}"#;
    let o = write(&dir, "o", &safetensors(outside, &[0; 8]));
    assert!(error(o).contains("payload ends"));
    let index = br#"{"weight_map":{"a":"../elsewhere.safetensors"}}"#;
    let i = write(&dir, "x.safetensors.index.json", index);
    assert!(error(i).contains("outside its directory"));
}

#[test]
fn a_git_lfs_pointer_is_named_as_such() {
    let dir = TempDir::new().unwrap();
    let text = "version https://git-lfs.github.com/spec/v1\noid sha256:0\nsize 14230000000\n";
    let message = error(write(&dir, "model.gguf", text.as_bytes()));
    assert!(message.contains("Git LFS pointer") && message.contains("14230000000"));
}

#[test]
fn written_files_can_be_read_back() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("w.safetensors");
    let (a, b) = ([1f32, 2., 3., 4., 5., 6.], [7f32]);
    let arrays: [(&str, &[usize], &[f32]); 2] = [("a", &[2, 3], &a), ("b", &[1], &b)];
    claw_tensors::write_safetensors(&path, &arrays, &[("seed", "5")]).unwrap();
    let model = ModelFiles::open(&path).unwrap();
    assert_eq!(model.tensor("a").unwrap().shape, [2, 3]);
    assert_eq!(model.read_f32("a").unwrap(), a);
    assert_eq!(model.read_f32("b").unwrap(), b);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    let wrong: [(&str, &[usize], &[f32]); 1] = [("a", &[2], &a)];
    assert!(claw_tensors::write_safetensors(&path, &wrong, &[]).is_err());
}
