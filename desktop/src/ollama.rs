//! Only the user's loopback daemon is used for library management. Inference
//! goes through the same Chat Completions adapter as any other text connection.
use anyhow::{bail, ensure, Result};
use serde_json::{json, Value};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
const ROOT: &str = "http://127.0.0.1:11434/api";
fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(2))
        .read_timeout(Duration::from_secs(90))
        .build()?)
}
pub async fn list() -> Result<Vec<String>> {
    let v: Value = client()?
        .get(format!("{ROOT}/tags"))
        .timeout(Duration::from_secs(4))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(v["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["name"].as_str())
        .filter(|name| !name.contains("cloud"))
        .take(100)
        .map(String::from)
        .collect())
}
pub async fn pull(name: &str, paused: &AtomicBool, progress: impl Fn(u64)) -> Result<()> {
    ensure!(
        matches!(
            name,
            "qwen3:1.7b" | "qwen3:4b" | "qwen2.5:1.5b" | "qwen2.5:7b" | "llama3.2:3b"
        ),
        "Unknown local model"
    );
    let mut res = client()?
        .post(format!("{ROOT}/pull"))
        .json(&json!({"model":name,"stream":true}))
        .send()
        .await?
        .error_for_status()?;
    let mut line = Vec::new();
    let mut sent = 0;
    while let Some(chunk) = res.chunk().await? {
        ensure!(
            !paused.load(Ordering::Relaxed),
            "Download interrupted / 下载已中断"
        );
        for byte in chunk {
            if byte != b'\n' {
                ensure!(line.len() < 64 * 1024, "Invalid progress response");
                line.push(byte);
                continue;
            }
            if line.is_empty() {
                continue;
            }
            let v: Value = serde_json::from_slice(&line)?;
            line.clear();
            if v.get("error").is_some() {
                bail!("Ollama could not install this model / 下载失败")
            }
            if v["status"] == "success" {
                return Ok(());
            }
            if let (Some(done), Some(total)) = (v["completed"].as_u64(), v["total"].as_u64()) {
                if total > 10_000_000 {
                    let pct = done.saturating_mul(94) / total;
                    if pct > sent {
                        progress(pct.min(94));
                        sent = pct;
                    }
                }
            }
        }
    }
    bail!("Ollama stream ended before completion")
}
