//! Long-lived offline worker. Wire format: little endian u32 byte length, followed by
//! mono s16le 16 kHz samples. Each request yields exactly one JSON line on stdout.
use anyhow::{bail, ensure, Context, Result};
use sherpa_onnx::{OfflineRecognizer, OfflineRecognizerConfig};
use std::{
    io::{Read, Write},
    path::Path,
    time::Instant,
};

// Qwen may return either plain text or a language header on each chunk.
// Leave literal mentions of the tag in the transcript intact.
fn qwen_transcript(output: &str) -> &str {
    let text = output.trim();
    let Some((header, body)) = text.split_once("<asr_text>") else {
        return text;
    };
    if header.trim().is_empty()
        || header
            .split_whitespace()
            .next()
            .is_some_and(|key| key.eq_ignore_ascii_case("language"))
    {
        body.trim()
    } else {
        text
    }
}

fn candidate_providers() -> Vec<&'static str> {
    let mut providers = Vec::with_capacity(3);
    #[cfg(target_os = "windows")]
    {
        let sys = std::env::var_os("SystemRoot")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"))
            .join("System32");
        if sys.join("nvcuda.dll").is_file() {
            providers.push("cuda");
        }
        if sys.join("DirectML.dll").is_file() {
            providers.push("directml");
        }
    }
    #[cfg(target_os = "linux")]
    {
        if Path::new("/dev/nvidia0").exists() || Path::new("/dev/nvidiactl").exists() {
            providers.push("cuda");
        }
    }
    providers.push("cpu");
    providers
}

fn model(dir: &Path, lang: &str) -> Result<(OfflineRecognizer, bool, &'static str)> {
    let mut c = OfflineRecognizerConfig::default();
    let m = &mut c.model_config;
    m.num_threads = 4;
    let file = |name: &str| -> Result<Option<String>> {
        let p = dir.join(name);
        ensure!(p.exists(), "Missing {}", p.display());
        Ok(Some(p.to_string_lossy().into_owned()))
    };
    let qwen = dir.join("conv_frontend.onnx").is_file();
    if qwen {
        // On the six-performance-core M1 Pro, five threads gave the best
        // median warm latency for 1.7B weights. Match by decoder size so
        // downloaded or imported 1.7B copies benefit regardless of folder name.
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        if dir
            .join("decoder.int8.onnx")
            .metadata()
            .is_ok_and(|meta| meta.len() >= 1_500_000_000)
            && std::process::Command::new("/usr/sbin/sysctl")
                .args(["-n", "hw.perflevel0.physicalcpu"])
                .output()
                .ok()
                .filter(|out| out.status.success())
                .and_then(|out| String::from_utf8(out.stdout).ok())
                .and_then(|n| n.trim().parse::<usize>().ok())
                .is_some_and(|cores| cores >= 6)
        {
            m.num_threads = 5;
        }
        m.tokens = Some(String::new());
        m.qwen3_asr.conv_frontend = file("conv_frontend.onnx")?;
        m.qwen3_asr.encoder = file("encoder.int8.onnx")?;
        m.qwen3_asr.decoder = file("decoder.int8.onnx")?;
        m.qwen3_asr.tokenizer = file("tokenizer")?;
        m.qwen3_asr.max_new_tokens = 448;
    } else {
        let find = |suffix: &str| -> Result<Option<String>> {
            let name = std::fs::read_dir(dir)?
                .flatten()
                .filter_map(|f| f.file_name().into_string().ok())
                .find(|f| f.ends_with(suffix))
                .with_context(|| format!("Missing *{suffix}"))?;
            file(&name)
        };
        m.tokens = find("tokens.txt")?;
        m.whisper.encoder = find("encoder.int8.onnx").or_else(|_| find("encoder.onnx"))?;
        m.whisper.decoder = find("decoder.int8.onnx").or_else(|_| find("decoder.onnx"))?;
        m.whisper.language = Some(lang.split('-').next().unwrap_or("").to_string());
        m.whisper.task = Some("transcribe".into());
    }
    for provider in candidate_providers() {
        c.model_config.provider = Some(provider.into());
        if let Some(recognizer) = OfflineRecognizer::create(&c) {
            return Ok((recognizer, qwen, provider));
        }
    }
    bail!("Cannot load ASR model")
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let start = Instant::now();
    let (m, qwen, provider) = model(
        Path::new(args.get(1).context("Model directory required")?),
        args.get(2).map_or("", String::as_str),
    )?;
    let mut out = std::io::stdout().lock();
    writeln!(
        out,
        "{}",
        serde_json::json!({"ready":true,"provider":provider,"ms":start.elapsed().as_millis()})
    )?;
    out.flush()?;
    let mut input = std::io::stdin().lock();
    loop {
        let mut header = [0; 4];
        if input.read_exact(&mut header).is_err() {
            break;
        }
        let n = u32::from_le_bytes(header) as usize;
        if n == 0 || !n.is_multiple_of(2) || n > 32_000 * 300 {
            bail!("Invalid audio frame")
        }
        let mut raw = vec![0; n];
        input.read_exact(&mut raw)?;
        let t = Instant::now();
        let pcm: Vec<_> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b) as f32 / 32768.)
            .collect();
        let stream = m.create_stream();
        stream.accept_waveform(16000, &pcm);
        m.decode(&stream);
        let output = stream.get_result().context("No ASR result")?;
        let text = if qwen {
            qwen_transcript(&output.text)
        } else {
            &output.text
        };
        writeln!(
            out,
            "{}",
            serde_json::json!({"text":text,"ms":t.elapsed().as_millis()})
        )?;
        out.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::qwen_transcript;
    use voice::writing::validate;

    #[test]
    fn metadata_does_not_count_as_dictation_or_a_protected_identifier() {
        let output = "language Chinese<asr_text>哈喽，哈喽，哈喽。";
        let raw = qwen_transcript(output);
        assert_eq!(raw, "哈喽，哈喽，哈喽。");
        assert!(validate(output, "哈喽。", "").is_err());
        assert!(validate(raw, "哈喽。", "").is_ok());
        assert!(validate(raw, "哈喽，哈喽，哈喽。", "").is_ok());
    }

    #[test]
    fn clean_each_chunk_before_joining() {
        let text = [
            " language Chinese\n<asr_text> 更新 API ",
            "language English<asr_text>please.",
            "language None<asr_text> ",
        ]
        .map(qwen_transcript)
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
        assert_eq!(text, "更新 API please.");
        assert_eq!(qwen_transcript("<asr_text>你好"), "你好");
        assert_eq!(qwen_transcript("language None<asr_text>OK"), "OK");
    }

    #[test]
    fn preserves_plain_text_and_literal_mentions() {
        for s in [
            "你好，World！",
            "language Chinese",
            "请解释 <asr_text> 标签。",
            "",
        ] {
            assert_eq!(qwen_transcript(s), s);
        }
        assert_eq!(
            qwen_transcript("language Chinese<asr_text>保留 <asr_text>。"),
            "保留 <asr_text>。"
        );
    }
}
