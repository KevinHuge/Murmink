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
            _child: child,
            stdin,
            stdout,
            stderr,
        };
        let v = timeout(Duration::from_secs(60), w.response()).await??;
        ensure!(v["ready"] == true, "ASR worker unavailable");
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
    pub async fn recognize(&mut self, pcm: &[i16]) -> Result<String> {
        ensure!(
            !pcm.is_empty() && pcm.len() <= 16_000 * 300,
            "Invalid audio size"
        );
        let mut packet = Vec::with_capacity(4 + pcm.len() * 2);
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
