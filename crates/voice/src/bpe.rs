//! Lightweight Qwen2/Qwen3 byte-level BPE tokenizer.
//!
//! Reads `vocab.json`, `merges.txt`, and `tokenizer_config.json` from a Qwen3-ASR
//! model folder without pulling in heavy C++ regex/tokenizer runtimes.

use anyhow::{Context, Result};
use serde_json::Value;
use std::{collections::HashMap, fs, path::Path};

pub struct BpeTokenizer {
    encoder: HashMap<String, u32>,
    decoder: Vec<String>,
    merges: HashMap<(String, String), usize>,
    special_to_id: HashMap<String, u32>,
    special_ids: HashMap<u32, String>,
    byte_to_char: [char; 256],
    char_to_byte: HashMap<char, u8>,
}

impl BpeTokenizer {
    pub fn from_dir(dir: &Path) -> Result<Self> {
        let vocab_path = if dir.join("vocab.json").is_file() {
            dir.join("vocab.json")
        } else {
            dir.join("tokenizer").join("vocab.json")
        };
        let merges_path = if dir.join("merges.txt").is_file() {
            dir.join("merges.txt")
        } else {
            dir.join("tokenizer").join("merges.txt")
        };
        let cfg_path = if dir.join("tokenizer_config.json").is_file() {
            dir.join("tokenizer_config.json")
        } else {
            dir.join("tokenizer").join("tokenizer_config.json")
        };

        let vocab_str = fs::read_to_string(&vocab_path)
            .with_context(|| format!("Cannot read {}", vocab_path.display()))?;
        let encoder: HashMap<String, u32> =
            serde_json::from_str(&vocab_str).context("Invalid vocab.json")?;

        let mut max_id = encoder.values().copied().max().unwrap_or(0) as usize;
        let mut special_to_id = HashMap::new();
        let mut special_ids = HashMap::new();

        if let Ok(cfg_str) = fs::read_to_string(&cfg_path) {
            if let Ok(cfg) = serde_json::from_str::<Value>(&cfg_str) {
                if let Some(added) = cfg.get("added_tokens_decoder").and_then(|v| v.as_object()) {
                    for (id_str, obj) in added {
                        if let (Ok(id), Some(content)) = (
                            id_str.parse::<u32>(),
                            obj.get("content").and_then(|c| c.as_str()),
                        ) {
                            max_id = max_id.max(id as usize);
                            special_to_id.insert(content.to_string(), id);
                            special_ids.insert(id, content.to_string());
                        }
                    }
                }
            }
        }

        let mut decoder = vec![String::new(); max_id + 1];
        for (tok, &id) in &encoder {
            decoder[id as usize] = tok.clone();
        }
        for (&id, tok) in &special_ids {
            decoder[id as usize] = tok.clone();
        }

        let merges_str = fs::read_to_string(&merges_path)
            .with_context(|| format!("Cannot read {}", merges_path.display()))?;
        let mut merges = HashMap::new();
        let mut rank = 0usize;
        for line in merges_str.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with("#version") {
                continue;
            }
            if let Some((a, b)) = line.split_once(' ') {
                merges.insert((a.to_string(), b.to_string()), rank);
                rank += 1;
            }
        }

        let (byte_to_char, char_to_byte) = gpt2_byte_tables();
        Ok(Self {
            encoder,
            decoder,
            merges,
            special_to_id,
            special_ids,
            byte_to_char,
            char_to_byte,
        })
    }

    pub fn special_id(&self, token: &str) -> Option<u32> {
        self.special_to_id
            .get(token)
            .or_else(|| self.encoder.get(token))
            .copied()
    }

    /// Encode plain text (no special tokens). Used for system prompt / dictionary context.
    pub fn encode_text(&self, text: &str) -> Vec<u32> {
        let mut ids = Vec::new();
        for piece in pretokenize(text) {
            let mapped: String = piece
                .as_bytes()
                .iter()
                .map(|&b| self.byte_to_char[b as usize])
                .collect();
            for tok in self.bpe(&mapped) {
                if let Some(&id) = self.encoder.get(&tok) {
                    ids.push(id);
                } else {
                    for ch in tok.chars() {
                        let s = ch.to_string();
                        if let Some(&id) = self.encoder.get(&s) {
                            ids.push(id);
                        }
                    }
                }
            }
        }
        ids
    }

    /// Decode token IDs to UTF-8 string. Special tokens like `<asr_text>` are kept when
    /// `keep_asr_tag` is true so callers can strip the `language X<asr_text>` header cleanly.
    pub fn decode(&self, ids: &[u32], keep_asr_tag: bool) -> String {
        let mut bytes = Vec::with_capacity(ids.len() * 3);
        for &id in ids {
            if let Some(special) = self.special_ids.get(&id) {
                if keep_asr_tag && special == "<asr_text>" {
                    bytes.extend_from_slice(special.as_bytes());
                }
                continue;
            }
            let Some(piece) = self.decoder.get(id as usize) else {
                continue;
            };
            for ch in piece.chars() {
                if let Some(&b) = self.char_to_byte.get(&ch) {
                    bytes.push(b);
                }
            }
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn bpe(&self, token: &str) -> Vec<String> {
        let mut word: Vec<String> = token.chars().map(|c| c.to_string()).collect();
        if word.len() <= 1 {
            return word;
        }
        loop {
            let mut best_rank = usize::MAX;
            let mut best_idx = None;
            for i in 0..word.len() - 1 {
                if let Some(&r) = self.merges.get(&(word[i].clone(), word[i + 1].clone())) {
                    if r < best_rank {
                        best_rank = r;
                        best_idx = Some(i);
                    }
                }
            }
            let Some(_) = best_idx else { break };
            let target_a = word[best_idx.unwrap()].clone();
            let target_b = word[best_idx.unwrap() + 1].clone();
            let merged = format!("{target_a}{target_b}");
            let mut next = Vec::with_capacity(word.len());
            let mut i = 0;
            while i < word.len() {
                if i + 1 < word.len() && word[i] == target_a && word[i + 1] == target_b {
                    next.push(merged.clone());
                    i += 2;
                } else {
                    next.push(word[i].clone());
                    i += 1;
                }
            }
            word = next;
            if word.len() <= 1 {
                break;
            }
        }
        word
    }
}

/// GPT-2 / Qwen byte-level unicode bijection.
fn gpt2_byte_tables() -> ([char; 256], HashMap<char, u8>) {
    let mut bs: Vec<u8> = (b'!'..=b'~')
        .chain(0xA1u8..=0xACu8)
        .chain(0xAEu8..=0xFFu8)
        .collect();
    let mut cs: Vec<u32> = bs.iter().map(|&b| b as u32).collect();
    let mut n = 0u32;
    for b in 0u16..=255 {
        let b = b as u8;
        if !bs.contains(&b) {
            bs.push(b);
            cs.push(256 + n);
            n += 1;
        }
    }
    let mut byte_to_char = ['\0'; 256];
    let mut char_to_byte = HashMap::with_capacity(256);
    for (b, c) in bs.into_iter().zip(cs) {
        let ch = char::from_u32(c).unwrap();
        byte_to_char[b as usize] = ch;
        char_to_byte.insert(ch, b);
    }
    (byte_to_char, char_to_byte)
}

/// Simple Qwen-style pretokenizer splitting on whitespace, digits, punctuation, and letter runs.
/// Exact byte fidelity is guaranteed because every byte is preserved and BPE-merged.
fn pretokenize(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let start = chars[i].0;
        let c = chars[i].1;
        if c == '\r' || c == '\n' {
            i += 1;
            while i < chars.len() && (chars[i].1 == '\r' || chars[i].1 == '\n') {
                i += 1;
            }
        } else if c.is_ascii_digit() {
            // Qwen splits individual digits.
            i += 1;
        } else if c == ' ' && i + 1 < chars.len() && chars[i + 1].1.is_alphabetic() {
            // Leading space attached to following word (GPT-2 / Qwen convention).
            i += 1;
            while i < chars.len() && chars[i].1.is_alphabetic() {
                i += 1;
            }
        } else if c.is_alphabetic() {
            i += 1;
            while i < chars.len() && chars[i].1.is_alphabetic() {
                i += 1;
            }
        } else if c.is_whitespace() {
            i += 1;
            while i < chars.len()
                && chars[i].1.is_whitespace()
                && chars[i].1 != '\r'
                && chars[i].1 != '\n'
            {
                i += 1;
            }
        } else {
            i += 1;
        }
        let end = chars.get(i).map_or(text.len(), |&(idx, _)| idx);
        out.push(&text[start..end]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_table_roundtrip_all_256_bytes() {
        let (b2c, c2b) = gpt2_byte_tables();
        for b in 0u8..=255 {
            assert_eq!(c2b[&b2c[b as usize]], b);
        }
    }

    #[test]
    fn pretokenize_preserves_exact_utf8() {
        let s = "Vocabulary: Murmink, Qwen3-ASR, 成章 2026\nHello world!";
        let joined: String = pretokenize(s).into_iter().collect();
        assert_eq!(joined, s);
    }
}
