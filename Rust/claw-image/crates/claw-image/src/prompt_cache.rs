//! Encoder outputs on disk. Encoding reads 16 GB of weights, which takes minutes
//! from a hard disk; its result for one prompt is about a megabyte.

use anyhow::{Context, Result, ensure};
use claw_tensors::{ModelFiles, write_safetensors};
use qwen_image::{pipeline::EncodedPrompt, prompt::templated};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub struct PromptCache {
    directory: PathBuf,
    /// Identifies the encoder: its configuration and the names and sizes of its
    /// files. The weights themselves are not hashed.
    encoder: String,
}

fn hexadecimal(digest: impl AsRef<[u8]>) -> String {
    digest.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

impl PromptCache {
    pub fn open(directory: &Path, encoder: &Path) -> Result<Self> {
        std::fs::create_dir_all(directory)
            .with_context(|| format!("create {}", directory.display()))?;
        let mut hash = Sha256::new();
        hash.update(std::fs::read(encoder.join("config.json")).context("read encoder config")?);
        for path in ModelFiles::open(encoder)?.paths() {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            hash.update(name.as_bytes());
            hash.update(std::fs::metadata(path)?.len().to_le_bytes());
        }
        Ok(Self {
            directory: directory.to_path_buf(),
            encoder: hexadecimal(hash.finalize()),
        })
    }

    fn path(&self, prompt: &str) -> PathBuf {
        let mut hash = Sha256::new();
        hash.update(self.encoder.as_bytes());
        hash.update(templated(prompt).as_bytes());
        let name = hexadecimal(hash.finalize());
        self.directory.join(format!("{name}.safetensors"))
    }

    pub fn get(&self, prompt: &str) -> Result<Option<EncodedPrompt>> {
        let path = self.path(prompt);
        if !path.exists() {
            return Ok(None);
        }
        let file = ModelFiles::open(&path)?;
        let shape = file.tensor("states")?.shape.clone();
        ensure!(
            shape.len() == 2,
            "{} is not a cached prompt",
            path.display()
        );
        Ok(Some(EncodedPrompt {
            tokens: shape[0],
            states: file.read_f32("states")?,
        }))
    }

    pub fn put(&self, prompt: &str, encoded: &EncodedPrompt) -> Result<()> {
        let width = encoded.states.len() / encoded.tokens;
        let shape = [encoded.tokens, width];
        write_safetensors(
            &self.path(prompt),
            &[("states", &shape, &encoded.states)],
            &[],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_depend_on_prompt_and_encoder() {
        let dir = tempfile::tempdir().unwrap();
        let encoder = dir.path().join("encoder");
        std::fs::create_dir(&encoder).unwrap();
        std::fs::write(encoder.join("config.json"), "{}").unwrap();
        let weights = encoder.join("model.safetensors");
        write_safetensors(&weights, &[("w", &[1], &[1.])], &[]).unwrap();
        let cache = PromptCache::open(&dir.path().join("cache"), &encoder).unwrap();
        let value = EncodedPrompt {
            tokens: 2,
            states: vec![1., 2., 3., 4.],
        };
        assert_eq!(cache.get("a").unwrap(), None);
        cache.put("a", &value).unwrap();
        assert_eq!(cache.get("a").unwrap(), Some(value));
        assert_eq!(cache.get("b").unwrap(), None);
        write_safetensors(&weights, &[("w", &[2], &[1., 2.])], &[]).unwrap();
        let other = PromptCache::open(&dir.path().join("cache"), &encoder).unwrap();
        assert_eq!(other.get("a").unwrap(), None);
    }
}
