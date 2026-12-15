//! Long-lived Apple Silicon MLX GPU offline ASR worker.
//!
//! Wire format (advertised via `"context": true` in the ready handshake):
//!   [u32 le context_utf8_len][context_utf8_bytes][u32 le pcm_byte_len][mono s16le 16 kHz pcm]
//! Each request yields exactly one JSON line on stdout.

use anyhow::{bail, ensure, Context, Result};
use std::{
    io::{Read, Write},
    path::Path,
    time::Instant,
};
use voice::qwen3_mlx::Qwen3AsrMlx;

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let dir = Path::new(args.get(1).context("Model directory required")?);
    let start = Instant::now();
    let model = Qwen3AsrMlx::load(dir)?;
    // Warm up Metal GPU pipelines & weight pages so the very first utterance is fast.
    let _ = model.transcribe(&[0.0f32; 8_000], "");

    let mut out = std::io::stdout().lock();
    writeln!(
        out,
        "{}",
        serde_json::json!({
            "ready": true,
            "context": true,
            "backend": "mlx",
            "ms": start.elapsed().as_millis()
        })
    )?;
    out.flush()?;

    let mut input = std::io::stdin().lock();
    loop {
        let mut ctx_hdr = [0u8; 4];
        if input.read_exact(&mut ctx_hdr).is_err() {
            break;
        }
        let ctx_len = u32::from_le_bytes(ctx_hdr) as usize;
        ensure!(ctx_len <= 64 * 1024, "Context prompt too large");
        let mut ctx_buf = vec![0u8; ctx_len];
        if ctx_len > 0 {
            input.read_exact(&mut ctx_buf)?;
        }
        let context = String::from_utf8_lossy(&ctx_buf);

        let mut pcm_hdr = [0u8; 4];
        input.read_exact(&mut pcm_hdr)?;
        let n = u32::from_le_bytes(pcm_hdr) as usize;
        if n == 0 || !n.is_multiple_of(2) || n > 32_000 * 300 {
            bail!("Invalid audio frame");
        }
        let mut raw = vec![0u8; n];
        input.read_exact(&mut raw)?;

        let t = Instant::now();
        let pcm: Vec<f32> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b) as f32 / 32768.0)
            .collect();
        match model.transcribe(&pcm, &context) {
            Ok(text) => {
                writeln!(
                    out,
                    "{}",
                    serde_json::json!({"text": text, "ms": t.elapsed().as_millis()})
                )?;
            }
            Err(e) => {
                writeln!(out, "{}", serde_json::json!({"error": e.to_string()}))?;
            }
        }
        out.flush()?;
    }
    Ok(())
}
