# claw-tensors

Reads model weights from GGUF and safetensors files (single or sharded) without loading
them whole. No CUDA, no Python, no model names.

```rust
use claw_tensors::ModelFiles;

let model = ModelFiles::open("model.gguf".as_ref())?; // or .safetensors, or a directory
for tensor in model.tensors() {
    println!("{} {:?} {:?}", tensor.name, tensor.shape, tensor.storage_type);
}
let values: Vec<f32> = model.read_f32("transformer_blocks.0.attn.to_q.weight")?;
```

Shapes list the slowest axis first in both formats, so a matrix is `[outputs, inputs]`.
Storage types: F32, F16, BF16, Q8_0, Q4_0 and the K-quantizations Q4_K, Q5_K, Q6_K.
`read_range` and `read_into` read part of a tensor or into existing memory, and
`release_pages` keeps a large load from filling the page cache. A file that is still a
Git LFS pointer is reported as such. `write_safetensors` writes FP32 arrays.

`cargo test --release` runs the tests, which build their own small files.
