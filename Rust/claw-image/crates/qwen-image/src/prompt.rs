//! The chat template around a prompt, and its tokens.

use anyhow::{Result, anyhow, ensure};
use std::path::Path;
use tokenizers::Tokenizer;

const SYSTEM: &str = "<|im_start|>system\nComprehend and analyze the provided prompt.<|im_end|>\n";

pub struct PromptTokenizer {
    tokenizer: Tokenizer,
    /// Tokens of the system message, whose hidden states are discarded.
    system_tokens: usize,
}

/// Tokens of a templated prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptTokens {
    pub ids: Vec<u32>,
    /// Leading tokens that the transformer does not see.
    pub skipped: usize,
}

/// The text given to the encoder. The encoder has no start token, so an empty
/// prompt is replaced by a space, as upstream.
pub fn templated(prompt: &str) -> String {
    let prompt = if prompt.is_empty() { " " } else { prompt };
    format!("{SYSTEM}<|im_start|>user\n{prompt}<|im_end|>\n<|im_start|>assistant\n")
}

impl PromptTokenizer {
    pub fn open(tokenizer_json: &Path) -> Result<Self> {
        let tokenizer = Tokenizer::from_file(tokenizer_json)
            .map_err(|e| anyhow!("{}: {e}", tokenizer_json.display()))?;
        let mut this = Self {
            tokenizer,
            system_tokens: 0,
        };
        this.system_tokens = this.encode(SYSTEM)?.len();
        Ok(this)
    }

    pub fn encode(&self, text: &str) -> Result<Vec<u32>> {
        let encoding = self
            .tokenizer
            .encode(text, false)
            .map_err(|e| anyhow!("tokenize: {e}"))?;
        Ok(encoding.get_ids().to_vec())
    }

    pub fn decode(&self, ids: &[u32]) -> Result<String> {
        self.tokenizer
            .decode(ids, false)
            .map_err(|e| anyhow!("decode tokens: {e}"))
    }

    pub fn prompt(&self, prompt: &str) -> Result<PromptTokens> {
        let ids = self.encode(&templated(prompt))?;
        ensure!(
            ids[..self.system_tokens] == self.encode(SYSTEM)?,
            "the system message does not tokenize to a prefix of the prompt"
        );
        Ok(PromptTokens {
            ids,
            skipped: self.system_tokens,
        })
    }
}
