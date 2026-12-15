use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
use std::{
    path::PathBuf,
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    time::timeout,
};

const RECOGNIZE_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Engine {
    pub exe: PathBuf,
    pub model: Option<PathBuf>,
    pub language: String,
}
pub struct Worker {
    pub engine: Engine,
    supports_context: bool,
    _child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    stderr: Arc<Mutex<Vec<String>>>,
}
impl Worker {
    pub async fn open(engine: Engine) -> Result<Self> {
        let mut c = Command::new(&engine.exe);
        if let Some(path) = &engine.model {
            c.arg(path);
        }
        #[cfg(windows)]
        c.creation_flags(0x08000000);
        let mut child = c
            .arg(&engine.language)
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("ASR worker missing or not executable")?;
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let stderr = Arc::new(Mutex::new(Vec::<String>::new()));
        if let Some(err_pipe) = child.stderr.take() {
            let log = stderr.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(err_pipe).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let mut buf = log.lock().unwrap();
                    if buf.len() >= 4 {
                        buf.remove(0);
                    }
                    buf.push(trimmed.chars().take(160).collect());
                }
            });
        }
        let mut w = Self {
            engine,
            supports_context: false,
            _child: child,
            stdin,
            stdout,
            stderr,
        };
        let v = timeout(Duration::from_secs(60), w.response()).await??;
        ensure!(v["ready"] == true, "ASR worker unavailable");
        w.supports_context = v["context"] == true;
        Ok(w)
    }
    async fn response(&mut self) -> Result<Value> {
        let mut line = String::new();
        if self.stdout.read_line(&mut line).await? == 0 {
            let detail = self.stderr.lock().unwrap().join(" | ");
            if detail.is_empty() {
                bail!("ASR process exited; check model files and language");
            }
            bail!("ASR process exited: {detail}");
        }
        let v: Value = serde_json::from_str(&line)?;
        if let Some(e) = v["error"].as_str() {
            bail!("{}", e)
        }
        Ok(v)
    }
    pub async fn recognize(&mut self, pcm: &[i16], context: &str) -> Result<String> {
        ensure!(
            !pcm.is_empty() && pcm.len() <= 16_000 * 300,
            "Invalid audio size"
        );
        let ctx_bytes = if self.supports_context {
            context.as_bytes()
        } else {
            &[]
        };
        let extra = if self.supports_context {
            4 + ctx_bytes.len()
        } else {
            0
        };
        let mut packet = Vec::with_capacity(extra + 4 + pcm.len() * 2);
        if self.supports_context {
            packet.extend((ctx_bytes.len() as u32).to_le_bytes());
            packet.extend_from_slice(ctx_bytes);
        }
        packet.extend(((pcm.len() * 2) as u32).to_le_bytes());
        for x in pcm {
            packet.extend_from_slice(&x.to_le_bytes())
        }
        self.stdin.write_all(&packet).await?;
        self.stdin.flush().await?;
        let v = timeout(RECOGNIZE_TIMEOUT, self.response())
            .await
            .context("ASR recognition timed out")??;
        Ok(v["text"]
            .as_str()
            .context("ASR response missing text")?
            .trim()
            .to_owned())
    }
}

/// Formats the personal dictionary (one entry per line, optional `alias => target`)
/// into a concise comma-separated hotword list suitable for Qwen3-ASR system context
/// and OpenAI/Groq transcription `prompt`.
pub fn format_asr_context(dictionary: &str) -> String {
    let mut terms = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for line in dictionary.lines() {
        let raw = line.trim();
        if raw.is_empty() || raw.starts_with('#') {
            continue;
        }
        // If entry uses `wrong => right` or `wrong -> right`, bias toward the canonical right side.
        let term = raw
            .split_once("=>")
            .or_else(|| raw.split_once("->"))
            .map_or(raw, |(_, rhs)| rhs)
            .trim();
        if term.is_empty() {
            continue;
        }
        if seen.insert(term.to_lowercase()) {
            terms.push(term);
            if terms.len() >= 80 {
                break;
            }
        }
    }
    terms.join(", ")
}

/// Strips the `language X<asr_text>` prefix emitted by Qwen3-ASR.
/// Returns empty when Qwen3-ASR explicitly reports `language None` (silence / non-speech).
pub fn clean_qwen_transcript(output: &str) -> &str {
    let text = output.trim();
    let Some((header, body)) = text.split_once("<asr_text>") else {
        return text;
    };
    let h = header.trim();
    if h.is_empty() {
        return body.trim();
    }
    let mut parts = h.split_whitespace();
    if parts
        .next()
        .is_some_and(|key| key.eq_ignore_ascii_case("language"))
    {
        if parts
            .next()
            .is_some_and(|lang| lang.eq_ignore_ascii_case("none"))
        {
            return "";
        }
        return body.trim();
    }
    text
}

/// Guards against Qwen3-ASR echoing back the dictionary context prompt on silence
/// or very brief noise.
pub fn strip_context_echo(text: &str, context: &str) -> String {
    let trimmed = text.trim();
    let ctx = context.trim();
    if trimmed.is_empty() || ctx.is_empty() {
        return trimmed.to_string();
    }
    if trimmed.eq_ignore_ascii_case(ctx) {
        return String::new();
    }
    // Check if the output is mostly a verbatim list of 3+ dictionary terms separated by commas/spaces.
    let ctx_terms: Vec<String> = ctx
        .split([',', '，', '、', '\n'])
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if ctx_terms.len() >= 2 {
        let out_terms: Vec<String> = trimmed
            .split([',', '，', '、', '。', '.'])
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        if out_terms.len() >= 3 && out_terms.iter().all(|t| ctx_terms.contains(t)) {
            return String::new();
        }
        // Strip leading verbatim context prefix if echoed before real speech.
        if let Some(rest) = trimmed.strip_prefix(ctx) {
            return rest
                .trim_start_matches([',', '，', '、', ' ', '\n', ':', '：'])
                .to_string();
        }
    }
    trimmed.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_personal_dictionary_into_asr_context() {
        let dict = "Murmink\n# comment\nread is => Redis\nmlx -> MLX\nMurmink\n成章\n";
        assert_eq!(format_asr_context(dict), "Murmink, Redis, MLX, 成章");
    }

    #[test]
    fn cleans_qwen_language_headers_including_silence() {
        assert_eq!(
            clean_qwen_transcript("language Chinese<asr_text>你好世界"),
            "你好世界"
        );
        assert_eq!(clean_qwen_transcript("language None<asr_text>"), "");
        assert_eq!(clean_qwen_transcript("language None<asr_text>杂音"), "");
        assert_eq!(clean_qwen_transcript("plain text"), "plain text");
    }

    #[test]
    fn strips_verbatim_context_echo_without_touching_real_speech() {
        let ctx = "Murmink, Redis, MLX, Qwen3-ASR";
        assert_eq!(
            strip_context_echo("Murmink, Redis, MLX, Qwen3-ASR", ctx),
            ""
        );
        assert_eq!(strip_context_echo("Murmink, Redis, MLX", ctx), "");
        assert_eq!(
            strip_context_echo("我们把 Murmink 迁到 MLX 上跑", ctx),
            "我们把 Murmink 迁到 MLX 上跑"
        );
    }
}
