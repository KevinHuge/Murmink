//! Native Apple Silicon MLX GPU inference engine for Qwen3-ASR (0.6B / 1.7B, quantized or FP16/BF16).
//!
//! Supports passing personal dictionary terms directly into the Qwen3-ASR system prompt
//! for acoustic/contextual biasing, plus stripping echoed context on silence/short utterances.

use crate::{
    bpe::BpeTokenizer,
    mel::MelExtractor,
    mlx_ffi::{clear_cache, concat, load_safetensors, Arr, MlxDtype, Stream},
    worker::{clean_qwen_transcript, strip_context_echo},
};
use anyhow::{anyhow, ensure, Context, Result};
use serde::Deserialize;
use std::{collections::HashMap, fs, path::Path};

#[derive(Deserialize)]
struct RootConfig {
    quantization: Option<QuantConfig>,
    thinker_config: ThinkerConfig,
}

#[derive(Deserialize, Clone, Copy)]
struct QuantConfig {
    group_size: i32,
    bits: i32,
}

#[derive(Deserialize)]
struct ThinkerConfig {
    #[serde(default = "default_audio_start")]
    audio_start_token_id: u32,
    #[serde(default = "default_audio_end")]
    audio_end_token_id: u32,
    audio_config: AudioConfig,
    text_config: TextConfig,
}

fn default_audio_start() -> u32 {
    151669
}
fn default_audio_end() -> u32 {
    151670
}

#[derive(Deserialize)]
struct AudioConfig {
    d_model: usize,
    encoder_attention_heads: usize,
    encoder_layers: usize,
    #[serde(default = "default_mel_bins")]
    num_mel_bins: usize,
    #[serde(default = "default_max_source_pos")]
    max_source_positions: usize,
    #[serde(default = "default_n_window")]
    n_window: usize,
    #[serde(default = "default_n_window_infer")]
    n_window_infer: usize,
}

fn default_mel_bins() -> usize {
    128
}
fn default_max_source_pos() -> usize {
    1500
}
fn default_n_window() -> usize {
    50
}
fn default_n_window_infer() -> usize {
    800
}

#[derive(Deserialize)]
struct TextConfig {
    num_hidden_layers: usize,
    num_attention_heads: usize,
    num_key_value_heads: usize,
    head_dim: usize,
    #[serde(default = "default_rms_eps")]
    rms_norm_eps: f32,
    #[serde(default = "default_rope_theta")]
    rope_theta: f32,
}

fn default_rms_eps() -> f32 {
    1e-6
}
fn default_rope_theta() -> f32 {
    1_000_000.0
}

enum Linear {
    Dense {
        weight_t: Arr, // transposed [in, out] for x @ W^T
        bias: Option<Arr>,
    },
    Quantized {
        weight: Arr,
        scales: Arr,
        biases: Option<Arr>,
        group_size: i32,
        bits: i32,
    },
}

impl Linear {
    fn load(
        weights: &mut HashMap<String, Arr>,
        prefix: &str,
        quant: Option<QuantConfig>,
        s: &Stream,
    ) -> Result<Self> {
        let w_key = format!("{prefix}.weight");
        let s_key = format!("{prefix}.scales");
        let b_key = format!("{prefix}.biases");
        let bias_key = format!("{prefix}.bias");
        let w = weights
            .remove(&w_key)
            .with_context(|| format!("Missing weight {w_key}"))?;
        if let Some(scales) = weights.remove(&s_key) {
            let q = quant.unwrap_or(QuantConfig {
                group_size: 64,
                bits: 4,
            });
            let biases = weights.remove(&b_key);
            Ok(Self::Quantized {
                weight: w,
                scales,
                biases,
                group_size: q.group_size,
                bits: q.bits,
            })
        } else {
            let weight_t = w.swapaxes(-1, -2, s)?;
            let bias = weights.remove(&bias_key);
            Ok(Self::Dense { weight_t, bias })
        }
    }

    fn forward(&self, x: &Arr, s: &Stream) -> Result<Arr> {
        match self {
            Self::Dense { weight_t, bias } => {
                let y = x.matmul(weight_t, s)?;
                match bias {
                    Some(b) => y.add(b, s),
                    None => Ok(y),
                }
            }
            Self::Quantized {
                weight,
                scales,
                biases,
                group_size,
                bits,
            } => x.quantized_matmul(weight, scales, biases.as_ref(), *group_size, *bits, s),
        }
    }
}

enum Embedding {
    Dense {
        weight: Arr,
        weight_t: Arr,
    },
    Quantized {
        weight: Arr,
        scales: Arr,
        biases: Option<Arr>,
        group_size: i32,
        bits: i32,
        dtype: MlxDtype,
    },
}

impl Embedding {
    fn load(
        weights: &mut HashMap<String, Arr>,
        prefix: &str,
        quant: Option<QuantConfig>,
        s: &Stream,
    ) -> Result<Self> {
        let w = weights
            .remove(&format!("{prefix}.weight"))
            .with_context(|| format!("Missing {prefix}.weight"))?;
        if let Some(scales) = weights.remove(&format!("{prefix}.scales")) {
            let q = quant.unwrap_or(QuantConfig {
                group_size: 64,
                bits: 4,
            });
            let dtype = scales.dtype();
            let biases = weights.remove(&format!("{prefix}.biases"));
            Ok(Self::Quantized {
                weight: w,
                scales,
                biases,
                group_size: q.group_size,
                bits: q.bits,
                dtype,
            })
        } else {
            let weight_t = w.swapaxes(-1, -2, s)?;
            Ok(Self::Dense {
                weight: w,
                weight_t,
            })
        }
    }

    fn dtype(&self) -> MlxDtype {
        match self {
            Self::Dense { weight, .. } => weight.dtype(),
            Self::Quantized { dtype, .. } => *dtype,
        }
    }

    fn embed(&self, ids: &Arr, s: &Stream) -> Result<Arr> {
        match self {
            Self::Dense { weight, .. } => weight.take_axis(ids, 0, s),
            Self::Quantized {
                weight,
                scales,
                biases,
                group_size,
                bits,
                dtype,
            } => {
                let w_rows = weight.take_axis(ids, 0, s)?;
                let s_rows = scales.take_axis(ids, 0, s)?;
                let b_rows = match biases {
                    Some(b) => Some(b.take_axis(ids, 0, s)?),
                    None => None,
                };
                w_rows.dequantize(&s_rows, b_rows.as_ref(), *group_size, *bits, *dtype, s)
            }
        }
    }

    fn as_linear(&self, h: &Arr, s: &Stream) -> Result<Arr> {
        match self {
            Self::Dense { weight_t, .. } => h.matmul(weight_t, s),
            Self::Quantized {
                weight,
                scales,
                biases,
                group_size,
                bits,
                ..
            } => h.quantized_matmul(weight, scales, biases.as_ref(), *group_size, *bits, s),
        }
    }
}

struct AudioLayer {
    attn_norm_w: Arr,
    attn_norm_b: Arr,
    q_proj: Linear,
    k_proj: Linear,
    v_proj: Linear,
    out_proj: Linear,
    ffn_norm_w: Arr,
    ffn_norm_b: Arr,
    fc1: Linear,
    fc2: Linear,
}

struct AudioEncoder {
    d_model: usize,
    num_heads: usize,
    head_dim: usize,
    scale: f32,
    n_window: usize,
    n_window_infer: usize,
    dtype: MlxDtype,
    conv1_w: Arr,
    conv1_b: Arr,
    conv2_w: Arr,
    conv2_b: Arr,
    conv3_w: Arr,
    conv3_b: Arr,
    conv_out: Linear,
    pos_emb: Arr,
    layers: Vec<AudioLayer>,
    ln_post_w: Arr,
    ln_post_b: Arr,
    proj1: Linear,
    proj2: Linear,
}

struct TextLayer {
    input_norm: Arr,
    q_proj: Linear,
    k_proj: Linear,
    v_proj: Linear,
    o_proj: Linear,
    q_norm: Arr,
    k_norm: Arr,
    post_norm: Arr,
    gate_proj: Linear,
    up_proj: Linear,
    down_proj: Linear,
}

struct TextDecoder {
    num_heads: usize,
    num_kv_heads: usize,
    head_dim: usize,
    scale: f32,
    rms_eps: f32,
    rope_theta: f32,
    embed: Embedding,
    layers: Vec<TextLayer>,
    norm: Arr,
    lm_head: Option<Linear>,
}

pub struct Qwen3AsrMlx {
    stream: Stream,
    mel: MelExtractor,
    tokenizer: BpeTokenizer,
    audio: AudioEncoder,
    text: TextDecoder,
    im_start_id: u32,
    im_end_id: u32,
    endoftext_id: u32,
    audio_start_id: u32,
    audio_end_id: u32,
}

fn take_w(map: &mut HashMap<String, Arr>, key: &str) -> Result<Arr> {
    map.remove(key)
        .with_context(|| format!("Missing tensor: {key}"))
}

fn feat_extract_output_len(input_len: usize) -> usize {
    let leave = input_len % 100;
    let feat = if leave == 0 { 0 } else { (leave - 1) / 2 + 1 };
    let after2 = if feat == 0 { 0 } else { (feat - 1) / 2 + 1 };
    let after3 = if after2 == 0 { 0 } else { (after2 - 1) / 2 + 1 };
    after3 + (input_len / 100) * 13
}

fn build_sinusoidal_pos_emb(
    length: usize,
    channels: usize,
    dtype: MlxDtype,
    s: &Stream,
) -> Result<Arr> {
    ensure!(channels.is_multiple_of(2), "d_model must be even");
    let half = channels / 2;
    let log_inc = (10_000.0f64).ln() / (half - 1) as f64;
    let inv: Vec<f64> = (0..half).map(|i| (-log_inc * i as f64).exp()).collect();
    let mut data = vec![0.0f32; length * channels];
    for pos in 0..length {
        let p = pos as f64;
        for j in 0..half {
            let v = p * inv[j];
            data[pos * channels + j] = v.sin() as f32;
            data[pos * channels + half + j] = v.cos() as f32;
        }
    }
    Arr::from_f32_slice(&data, &[length as i32, channels as i32])?.astype(dtype, s)
}

impl Qwen3AsrMlx {
    pub fn load(dir: &Path) -> Result<Self> {
        let stream = Stream::init_gpu()?;
        let cfg_str = fs::read_to_string(dir.join("config.json"))
            .with_context(|| format!("Cannot read {}/config.json", dir.display()))?;
        let cfg: RootConfig = serde_json::from_str(&cfg_str).context("Invalid config.json")?;
        let quant = cfg.quantization;
        let acfg = cfg.thinker_config.audio_config;
        let tcfg = cfg.thinker_config.text_config;

        let tokenizer = BpeTokenizer::from_dir(dir)?;
        let mel = MelExtractor::new(acfg.num_mel_bins);

        // Load all *.safetensors files (supports both single-file and sharded checkpoints).
        let mut safetensor_files: Vec<_> = fs::read_dir(dir)?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "safetensors"))
            .collect();
        safetensor_files.sort();
        ensure!(
            !safetensor_files.is_empty(),
            "No .safetensors files in {}",
            dir.display()
        );

        let mut weights = HashMap::new();
        for sf in safetensor_files {
            let part = load_safetensors(&sf, &stream)?;
            for (k, v) in part {
                let norm_k = k.strip_prefix("thinker.").unwrap_or(&k).to_string();
                weights.insert(norm_k, v);
            }
        }

        // Handle Conv2d weight layout: PyTorch OIHW -> MLX OHWI if needed.
        let fix_conv = |w: Arr| -> Result<Arr> {
            let sh = w.shape();
            // Conv2d kernels are 3x3: in OHWI shape is [480, 3, 3, Cin], in OIHW it is [480, Cin, 3, 3].
            if sh.len() == 4 && sh[1] != 3 && sh[2] == 3 && sh[3] == 3 {
                w.transpose(&[0, 2, 3, 1], &stream)
            } else {
                Ok(w)
            }
        };

        let conv1_w = fix_conv(take_w(&mut weights, "audio_tower.conv2d1.weight")?)?;
        let audio_dtype = conv1_w.dtype();
        let conv1_b = take_w(&mut weights, "audio_tower.conv2d1.bias")?;
        let conv2_w = fix_conv(take_w(&mut weights, "audio_tower.conv2d2.weight")?)?;
        let conv2_b = take_w(&mut weights, "audio_tower.conv2d2.bias")?;
        let conv3_w = fix_conv(take_w(&mut weights, "audio_tower.conv2d3.weight")?)?;
        let conv3_b = take_w(&mut weights, "audio_tower.conv2d3.bias")?;
        let conv_out = Linear::load(&mut weights, "audio_tower.conv_out", quant, &stream)?;
        let pos_emb = build_sinusoidal_pos_emb(
            acfg.max_source_positions,
            acfg.d_model,
            audio_dtype,
            &stream,
        )?;

        let mut audio_layers = Vec::with_capacity(acfg.encoder_layers);
        for i in 0..acfg.encoder_layers {
            let p = format!("audio_tower.layers.{i}");
            audio_layers.push(AudioLayer {
                attn_norm_w: take_w(&mut weights, &format!("{p}.self_attn_layer_norm.weight"))?,
                attn_norm_b: take_w(&mut weights, &format!("{p}.self_attn_layer_norm.bias"))?,
                q_proj: Linear::load(
                    &mut weights,
                    &format!("{p}.self_attn.q_proj"),
                    quant,
                    &stream,
                )?,
                k_proj: Linear::load(
                    &mut weights,
                    &format!("{p}.self_attn.k_proj"),
                    quant,
                    &stream,
                )?,
                v_proj: Linear::load(
                    &mut weights,
                    &format!("{p}.self_attn.v_proj"),
                    quant,
                    &stream,
                )?,
                out_proj: Linear::load(
                    &mut weights,
                    &format!("{p}.self_attn.out_proj"),
                    quant,
                    &stream,
                )?,
                ffn_norm_w: take_w(&mut weights, &format!("{p}.final_layer_norm.weight"))?,
                ffn_norm_b: take_w(&mut weights, &format!("{p}.final_layer_norm.bias"))?,
                fc1: Linear::load(&mut weights, &format!("{p}.fc1"), quant, &stream)?,
                fc2: Linear::load(&mut weights, &format!("{p}.fc2"), quant, &stream)?,
            });
        }
        let ln_post_w = take_w(&mut weights, "audio_tower.ln_post.weight")?;
        let ln_post_b = take_w(&mut weights, "audio_tower.ln_post.bias")?;
        let proj1 = Linear::load(&mut weights, "audio_tower.proj1", quant, &stream)?;
        let proj2 = Linear::load(&mut weights, "audio_tower.proj2", quant, &stream)?;

        let audio = AudioEncoder {
            d_model: acfg.d_model,
            num_heads: acfg.encoder_attention_heads,
            head_dim: acfg.d_model / acfg.encoder_attention_heads,
            scale: ((acfg.d_model / acfg.encoder_attention_heads) as f32).powf(-0.5),
            n_window: acfg.n_window,
            n_window_infer: acfg.n_window_infer,
            dtype: audio_dtype,
            conv1_w,
            conv1_b,
            conv2_w,
            conv2_b,
            conv3_w,
            conv3_b,
            conv_out,
            pos_emb,
            layers: audio_layers,
            ln_post_w,
            ln_post_b,
            proj1,
            proj2,
        };

        let embed = Embedding::load(&mut weights, "model.embed_tokens", quant, &stream)?;
        let mut text_layers = Vec::with_capacity(tcfg.num_hidden_layers);
        for i in 0..tcfg.num_hidden_layers {
            let p = format!("model.layers.{i}");
            text_layers.push(TextLayer {
                input_norm: take_w(&mut weights, &format!("{p}.input_layernorm.weight"))?,
                q_proj: Linear::load(
                    &mut weights,
                    &format!("{p}.self_attn.q_proj"),
                    quant,
                    &stream,
                )?,
                k_proj: Linear::load(
                    &mut weights,
                    &format!("{p}.self_attn.k_proj"),
                    quant,
                    &stream,
                )?,
                v_proj: Linear::load(
                    &mut weights,
                    &format!("{p}.self_attn.v_proj"),
                    quant,
                    &stream,
                )?,
                o_proj: Linear::load(
                    &mut weights,
                    &format!("{p}.self_attn.o_proj"),
                    quant,
                    &stream,
                )?,
                q_norm: take_w(&mut weights, &format!("{p}.self_attn.q_norm.weight"))?,
                k_norm: take_w(&mut weights, &format!("{p}.self_attn.k_norm.weight"))?,
                post_norm: take_w(
                    &mut weights,
                    &format!("{p}.post_attention_layernorm.weight"),
                )?,
                gate_proj: Linear::load(
                    &mut weights,
                    &format!("{p}.mlp.gate_proj"),
                    quant,
                    &stream,
                )?,
                up_proj: Linear::load(&mut weights, &format!("{p}.mlp.up_proj"), quant, &stream)?,
                down_proj: Linear::load(
                    &mut weights,
                    &format!("{p}.mlp.down_proj"),
                    quant,
                    &stream,
                )?,
            });
        }
        let norm = take_w(&mut weights, "model.norm.weight")?;
        let lm_head = if weights.contains_key("lm_head.weight") {
            Some(Linear::load(&mut weights, "lm_head", quant, &stream)?)
        } else {
            None
        };

        let text = TextDecoder {
            num_heads: tcfg.num_attention_heads,
            num_kv_heads: tcfg.num_key_value_heads,
            head_dim: tcfg.head_dim,
            scale: (tcfg.head_dim as f32).powf(-0.5),
            rms_eps: tcfg.rms_norm_eps,
            rope_theta: tcfg.rope_theta,
            embed,
            layers: text_layers,
            norm,
            lm_head,
        };

        let im_start_id = tokenizer.special_id("<|im_start|>").unwrap_or(151644);
        let im_end_id = tokenizer.special_id("<|im_end|>").unwrap_or(151645);
        let endoftext_id = tokenizer.special_id("<|endoftext|>").unwrap_or(151643);
        let audio_start_id = tokenizer
            .special_id("<|audio_start|>")
            .unwrap_or(cfg.thinker_config.audio_start_token_id);
        let audio_end_id = tokenizer
            .special_id("<|audio_end|>")
            .unwrap_or(cfg.thinker_config.audio_end_token_id);

        stream.sync()?;

        Ok(Self {
            stream,
            mel,
            tokenizer,
            audio,
            text,
            im_start_id,
            im_end_id,
            endoftext_id,
            audio_start_id,
            audio_end_id,
        })
    }

    fn encode_audio(&self, pcm: &[f32]) -> Result<Arr> {
        let s = &self.stream;
        let (n_frames, mel_data) = self.mel.extract(pcm);
        ensure!(n_frames > 0, "Audio too short for Mel extraction");
        let n_mels = self.mel.n_mels();

        let chunk_size = self.audio.n_window * 2; // 100
        let num_chunks = n_frames.div_ceil(chunk_size);
        let mut chunk_lens = Vec::with_capacity(num_chunks);
        let mut max_chunk_len = 0usize;
        for c in 0..num_chunks {
            let start = c * chunk_size;
            let len = (n_frames - start).min(chunk_size);
            chunk_lens.push(len);
            max_chunk_len = max_chunk_len.max(len);
        }

        // Pack chunks directly into [num_chunks, n_mels, max_chunk_len, 1] in f32, then cast once.
        let mut padded = vec![0.0f32; num_chunks * n_mels * max_chunk_len];
        for (ci, &clen) in chunk_lens.iter().enumerate() {
            let t_start = ci * chunk_size;
            for m in 0..n_mels {
                let src = &mel_data[m * n_frames + t_start..m * n_frames + t_start + clen];
                let dst_off = (ci * n_mels + m) * max_chunk_len;
                padded[dst_off..dst_off + clen].copy_from_slice(src);
            }
        }

        let mut x = Arr::from_f32_slice(
            &padded,
            &[num_chunks as i32, n_mels as i32, max_chunk_len as i32, 1],
        )?
        .astype(self.audio.dtype, s)?;

        // 3x Conv2d (stride=2, padding=1) + bias + GELU
        x = x
            .conv2d(&self.audio.conv1_w, 2, 1, s)?
            .add(&self.audio.conv1_b, s)?
            .gelu(s)?;
        x = x
            .conv2d(&self.audio.conv2_w, 2, 1, s)?
            .add(&self.audio.conv2_b, s)?
            .gelu(s)?;
        x = x
            .conv2d(&self.audio.conv3_w, 2, 1, s)?
            .add(&self.audio.conv3_b, s)?
            .gelu(s)?;

        let sh = x.shape(); // [b, f, t, c]
        let (b, f, t, c) = (sh[0], sh[1], sh[2], sh[3]);
        x = x.transpose(&[0, 2, 3, 1], s)?.reshape(&[b, t, c * f], s)?;
        x = self.audio.conv_out.forward(&x, s)?;

        // Add sinusoidal positional embedding [1, t, d_model]
        let pos = self
            .audio
            .pos_emb
            .slice(&[0, 0], &[t, self.audio.d_model as i32], s)?
            .expand_dims(&[0], s)?;
        x = x.add(&pos, s)?;

        // Unpad chunks and concatenate along time -> [total_tokens, d_model]
        let after_lens: Vec<i32> = chunk_lens
            .iter()
            .map(|&cl| feat_extract_output_len(cl) as i32)
            .collect();
        let max_after_cnn = *after_lens.iter().max().unwrap_or(&0);
        let mut parts = Vec::with_capacity(num_chunks);
        for (i, &vlen) in after_lens.iter().enumerate() {
            if vlen > 0 {
                let seg = x
                    .slice(
                        &[i as i32, 0, 0],
                        &[i as i32 + 1, vlen, self.audio.d_model as i32],
                        s,
                    )?
                    .squeeze(0, s)?;
                parts.push(seg);
            }
        }
        let part_refs: Vec<&Arr> = parts.iter().collect();
        let mut h = if part_refs.len() == 1 {
            parts.into_iter().next().unwrap()
        } else {
            concat(&part_refs, 0, s)?
        };

        let seq_len = h.shape()[0] as usize;
        let window_aftercnn =
            max_after_cnn as usize * (self.audio.n_window_infer / (self.audio.n_window * 2));
        let mask = if window_aftercnn > 0 && seq_len > window_aftercnn {
            let mut m = vec![-1e9f32; seq_len * seq_len];
            let mut off = 0;
            while off < seq_len {
                let end = (off + window_aftercnn).min(seq_len);
                for r in off..end {
                    for col in off..end {
                        m[r * seq_len + col] = 0.0;
                    }
                }
                off = end;
            }
            Some(
                Arr::from_f32_slice(&m, &[1, 1, seq_len as i32, seq_len as i32])?
                    .astype(self.audio.dtype, s)?,
            )
        } else {
            None
        };

        h = h.expand_dims(&[0], s)?; // [1, L, d_model]
        let (nh, hd, dm) = (
            self.audio.num_heads as i32,
            self.audio.head_dim as i32,
            self.audio.d_model as i32,
        );
        let mask_mode = if mask.is_some() { "array" } else { "" };

        for layer in &self.audio.layers {
            let normed = h.layer_norm(&layer.attn_norm_w, &layer.attn_norm_b, 1e-5, s)?;
            let q = layer
                .q_proj
                .forward(&normed, s)?
                .reshape(&[1, seq_len as i32, nh, hd], s)?
                .transpose(&[0, 2, 1, 3], s)?;
            let k = layer
                .k_proj
                .forward(&normed, s)?
                .reshape(&[1, seq_len as i32, nh, hd], s)?
                .transpose(&[0, 2, 1, 3], s)?;
            let v = layer
                .v_proj
                .forward(&normed, s)?
                .reshape(&[1, seq_len as i32, nh, hd], s)?
                .transpose(&[0, 2, 1, 3], s)?;
            let attn = q
                .sdpa(&k, &v, self.audio.scale, mask_mode, mask.as_ref(), s)?
                .transpose(&[0, 2, 1, 3], s)?
                .reshape(&[1, seq_len as i32, dm], s)?;
            h = h.add(&layer.out_proj.forward(&attn, s)?, s)?;

            let ffn_in = h.layer_norm(&layer.ffn_norm_w, &layer.ffn_norm_b, 1e-5, s)?;
            let ffn_mid = layer.fc1.forward(&ffn_in, s)?.gelu(s)?;
            h = h.add(&layer.fc2.forward(&ffn_mid, s)?, s)?;
        }

        h = h.squeeze(0, s)?;
        h = h.layer_norm(&self.audio.ln_post_w, &self.audio.ln_post_b, 1e-5, s)?;
        h = self.audio.proj1.forward(&h, s)?.gelu(s)?;
        let out = self.audio.proj2.forward(&h, s)?;
        out.astype(self.text.embed.dtype(), s)
    }

    fn text_step(
        &self,
        embeds: &Arr, // [1, L, H]
        cache: &mut [Option<(Arr, Arr)>],
        offset: i32,
    ) -> Result<Arr> {
        let s = &self.stream;
        let l = embeds.shape()[1];
        let nh = self.text.num_heads as i32;
        let nkv = self.text.num_kv_heads as i32;
        let hd = self.text.head_dim as i32;
        let mask_mode = if l > 1 { "causal" } else { "" };

        let mut h = embeds.clone();
        for (i, layer) in self.text.layers.iter().enumerate() {
            let normed = h.rms_norm(&layer.input_norm, self.text.rms_eps, s)?;
            let q = layer
                .q_proj
                .forward(&normed, s)?
                .reshape(&[1, l, nh, hd], s)?
                .rms_norm(&layer.q_norm, self.text.rms_eps, s)?
                .transpose(&[0, 2, 1, 3], s)?
                .rope(hd, self.text.rope_theta, offset, s)?;
            let k_new = layer
                .k_proj
                .forward(&normed, s)?
                .reshape(&[1, l, nkv, hd], s)?
                .rms_norm(&layer.k_norm, self.text.rms_eps, s)?
                .transpose(&[0, 2, 1, 3], s)?
                .rope(hd, self.text.rope_theta, offset, s)?;
            let v_new = layer
                .v_proj
                .forward(&normed, s)?
                .reshape(&[1, l, nkv, hd], s)?
                .transpose(&[0, 2, 1, 3], s)?;

            let (k_full, v_full) = match cache[i].take() {
                Some((k_prev, v_prev)) => (
                    concat(&[&k_prev, &k_new], 2, s)?,
                    concat(&[&v_prev, &v_new], 2, s)?,
                ),
                None => (k_new, v_new),
            };

            let attn = q
                .sdpa(&k_full, &v_full, self.text.scale, mask_mode, None, s)?
                .transpose(&[0, 2, 1, 3], s)?
                .reshape(&[1, l, nh * hd], s)?;
            cache[i] = Some((k_full, v_full));

            h = h.add(&layer.o_proj.forward(&attn, s)?, s)?;

            let mlp_in = h.rms_norm(&layer.post_norm, self.text.rms_eps, s)?;
            let gate = layer.gate_proj.forward(&mlp_in, s)?.silu(s)?;
            let up = layer.up_proj.forward(&mlp_in, s)?;
            let mlp_out = layer.down_proj.forward(&gate.mul(&up, s)?, s)?;
            h = h.add(&mlp_out, s)?;
        }

        // Only project the final position's hidden state to logits.
        let last = if l > 1 {
            let hidden = h.shape()[2];
            h.slice(&[0, l - 1, 0], &[1, l, hidden], s)?
        } else {
            h
        };
        let normed = last.rms_norm(&self.text.norm, self.text.rms_eps, s)?;
        match &self.text.lm_head {
            Some(head) => head.forward(&normed, s),
            None => self.text.embed.as_linear(&normed, s),
        }
    }

    pub fn transcribe(&self, pcm: &[f32], context: &str) -> Result<String> {
        let s = &self.stream;
        // Pad very short utterances (< 0.5 s) with trailing silence for stable encoder frames.
        let min_samples = 8_000;
        let owned;
        let audio_in = if pcm.len() < min_samples {
            owned = [pcm, &vec![0.0f32; min_samples - pcm.len()]].concat();
            owned.as_slice()
        } else {
            pcm
        };

        let audio_feats = self.encode_audio(audio_in)?;
        audio_feats.eval()?;

        // Prompt:
        // <|im_start|>system\n{context}<|im_end|>\n<|im_start|>user\n<|audio_start|>[audio]<|audio_end|><|im_end|>\n<|im_start|>assistant\n
        let mut prefix = Vec::with_capacity(64);
        prefix.push(self.im_start_id);
        prefix.extend(self.tokenizer.encode_text("system\n"));
        if !context.trim().is_empty() {
            prefix.extend(self.tokenizer.encode_text(context.trim()));
        }
        prefix.push(self.im_end_id);
        prefix.extend(self.tokenizer.encode_text("\n"));
        prefix.push(self.im_start_id);
        prefix.extend(self.tokenizer.encode_text("user\n"));
        prefix.push(self.audio_start_id);

        let mut suffix = Vec::with_capacity(16);
        suffix.push(self.audio_end_id);
        suffix.push(self.im_end_id);
        suffix.extend(self.tokenizer.encode_text("\n"));
        suffix.push(self.im_start_id);
        suffix.extend(self.tokenizer.encode_text("assistant\n"));

        let prefix_arr = Arr::from_u32_slice(&prefix, &[prefix.len() as i32])?;
        let suffix_arr = Arr::from_u32_slice(&suffix, &[suffix.len() as i32])?;
        let prefix_emb = self.text.embed.embed(&prefix_arr, s)?;
        let suffix_emb = self.text.embed.embed(&suffix_arr, s)?;
        let merged =
            concat(&[&prefix_emb, &audio_feats, &suffix_emb], 0, s)?.expand_dims(&[0], s)?;
        let prompt_len = merged.shape()[1];

        let mut cache: Vec<Option<(Arr, Arr)>> = vec![None; self.text.layers.len()];
        let logits = self.text_step(&merged, &mut cache, 0)?;
        let mut next_tok = logits.argmax(-1, s)?.item_u32()?;

        let max_new_tokens = 448;
        let mut generated = Vec::with_capacity(64);
        let mut repeat_run = 0usize;
        let mut prev_tok = u32::MAX;

        for offset in (prompt_len..).take(max_new_tokens) {
            if next_tok == self.im_end_id || next_tok == self.endoftext_id {
                break;
            }
            generated.push(next_tok);
            if next_tok == prev_tok {
                repeat_run += 1;
                if repeat_run >= 12 {
                    break;
                }
            } else {
                repeat_run = 1;
                prev_tok = next_tok;
            }
            if has_ngram_loop(&generated, 8, 4) {
                break;
            }

            let tok_arr = Arr::from_u32_slice(&[next_tok], &[1, 1])?;
            let tok_emb = self.text.embed.embed(&tok_arr, s)?;
            let step_logits = self.text_step(&tok_emb, &mut cache, offset)?;
            next_tok = step_logits.argmax(-1, s)?.item_u32()?;
        }

        drop(cache);
        clear_cache();

        let raw = self.tokenizer.decode(&generated, true);
        let cleaned = clean_qwen_transcript(&raw);
        let final_text = strip_context_echo(cleaned, context);
        Ok(final_text)
    }
}

fn has_ngram_loop(tokens: &[u32], span: usize, times: usize) -> bool {
    if tokens.len() < span * times {
        return false;
    }
    let tail = &tokens[tokens.len() - span..];
    let mut hits = 0;
    let mut i = 0;
    while i + span <= tokens.len() {
        if &tokens[i..i + span] == tail {
            hits += 1;
            if hits >= times {
                return true;
            }
            i += span;
        } else {
            i += 1;
        }
    }
    false
}

/// Validates that a directory contains an MLX Qwen3-ASR model checkpoint.
pub fn is_mlx_qwen_dir(dir: &Path) -> bool {
    if !dir.join("config.json").is_file() || !dir.join("vocab.json").is_file() {
        return false;
    }
    let has_weights = fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| e.path().extension().is_some_and(|ext| ext == "safetensors"));
    if !has_weights {
        return false;
    }
    fs::read_to_string(dir.join("config.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.get("model_type")?.as_str().map(|m| m == "qwen3_asr"))
        .unwrap_or(false)
}

#[allow(dead_code)]
fn _err_helper(msg: &str) -> anyhow::Error {
    anyhow!("{msg}")
}
