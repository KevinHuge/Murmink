use crate::settings::Settings;
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tokio::sync::Mutex;
use voice::worker::{Engine, Worker};

const QWEN_SMALL: &str = "sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25";
const QWEN_LARGE: &str = "sherpa-onnx-qwen3-asr-1.7B-int8";
const HF_ROOT:&str="https://huggingface.co/thieunv-asilla/sherpa-onnx-qwen3-asr-1.7B-int8/resolve/69eb686fd94a4a865bb5340a3d6ac0d7f1fec0d5";
pub(crate) type Artifact = (&'static str, u64, &'static str);
const ARCHIVE: Artifact = (
    "qwen.part",
    878702423,
    "393f8a14e2f5fb96746aaab342997a40641001fbd5bf9592a080a8329178ee96",
);
pub(crate) const LARGE_FILES: &[Artifact] = &[
    (
        "tokenizer/merges.txt",
        1671853,
        "8831e4f1a044471340f7c0a83d7bd71306a5b867e95fd870f74d0c5308a904d5",
    ),
    (
        "tokenizer/vocab.json",
        2776833,
        "ca10d7e9fb3ed18575dd1e277a2579c16d108e32f27439684afa0e10b1440910",
    ),
    (
        "tokenizer/tokenizer_config.json",
        12487,
        "4942d005604266809309cabc9f4e9cb89ce855d59b14681fdc0e1cc62ea26c4c",
    ),
    (
        "conv_frontend.onnx",
        48080441,
        "3cb27a9fe94d95c938e476f2012b21aba2ec0bfceef33b0e58acd208946bafdd",
    ),
    (
        "encoder.int8.onnx",
        314222162,
        "a5deedae034ece715de8ed204378d8c77f889af3a60c2566581135e84cced7cd",
    ),
    (
        "decoder.int8.onnx",
        2037458645,
        "c43c853fa6e97d08365cb8a5502b360b595cd43c00dc60e4d8ca7cc18cad460b",
    ),
];
pub(crate) fn pack(kind: &str) -> Result<&'static str> {
    match kind {
        "qwen" => Ok(QWEN_SMALL),
        "qwenLarge" => Ok(QWEN_LARGE),
        _ => anyhow::bail!("Unknown speech pack"),
    }
}
pub fn validate_folder(path: &Path) -> Result<()> {
    let mut files = std::fs::read_dir(path)?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect::<Vec<_>>();
    files.sort();
    if path.join("conv_frontend.onnx").is_file() {
        for name in [
            "encoder.int8.onnx",
            "decoder.int8.onnx",
            "tokenizer/vocab.json",
            "tokenizer/merges.txt",
            "tokenizer/tokenizer_config.json",
        ] {
            ensure!(path.join(name).is_file(), "Qwen3-ASR folder missing {name}");
        }
    } else {
        for suffix in ["tokens.txt", "encoder.onnx", "decoder.onnx"] {
            let alt = suffix.replace(".onnx", ".int8.onnx");
            ensure!(
                files
                    .iter()
                    .any(|name| name.ends_with(suffix) || name.ends_with(&alt)),
                "Whisper folder missing *{suffix} or *{alt}"
            );
        }
    }
    Ok(())
}
pub fn installed(root: &Path, kind: &str) -> bool {
    pack(kind).is_ok_and(|folder| root.join("models").join(folder).is_dir())
}
pub(crate) fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .https_only(true)
        .user_agent(concat!("Murmink/", env!("CARGO_PKG_VERSION")))
        .referer(false)
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(90))
        .build()?)
}

pub(crate) const MAX_BYTES: u64 = 6_000_000_000;
pub(crate) struct Transfer<'a> {
    pub path: PathBuf,
    pub size: Option<u64>,
    pub sha256: Option<&'a str>,
}
pub(crate) async fn fetch(
    client: &reqwest::Client,
    url: &str,
    transfer: Transfer<'_>,
    paused: &std::sync::atomic::AtomicBool,
    progress: impl Fn(u64, Option<u64>),
) -> Result<()> {
    use tokio::io::{AsyncSeekExt, AsyncWriteExt};
    let Transfer {
        path: part,
        mut size,
        sha256,
    } = transfer;
    std::fs::create_dir_all(part.parent().context("Missing staging path")?)?;
    // Resume only when the final bytes can be checked against a trusted digest.
    let mut done = part.metadata().map_or(0, |m| m.len());
    if sha256.is_none() || size.is_none_or(|s| done > s) {
        done = 0;
    }
    let running = || !paused.load(std::sync::atomic::Ordering::Relaxed);
    ensure!(running(), "Paused / 已暂停");
    if Some(done) != size {
        let mut request = client.get(url);
        if done > 0 {
            request = request.header("Range", format!("bytes={done}-"));
        }
        let mut r = request
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(reqwest::Error::without_url)?;
        if r.status() == 206 {
            let range = r
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            if !range.starts_with(&format!("bytes {done}-")) {
                let _ = std::fs::remove_file(&part);
                anyhow::bail!("Invalid download range. Retry / 分段响应无效，请重试");
            }
        } else {
            done = 0;
        }
        if let Some(bytes) = r.content_length() {
            let total = done.saturating_add(bytes);
            ensure!(
                total <= MAX_BYTES && size.is_none_or(|s| s == total),
                "Unexpected file size / 文件大小不符"
            );
            size = Some(total);
        }
        let mut f = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(done == 0)
            .open(&part)
            .await?;
        f.seek(std::io::SeekFrom::Start(done)).await?;
        while let Some(bytes) = r.chunk().await.map_err(reqwest::Error::without_url)? {
            if !running() {
                f.flush().await?;
                anyhow::bail!("Paused / 已暂停")
            }
            done += bytes.len() as u64;
            ensure!(done <= size.unwrap_or(MAX_BYTES), "Invalid download size");
            f.write_all(&bytes).await?;
            progress(done, size);
        }
        f.flush().await?;
    }
    ensure!(
        done > 0 && size.is_none_or(|s| s == done),
        "Incomplete download / 下载不完整"
    );
    progress(done, Some(done));
    if let Some(sha) = sha256 {
        let sha = sha.to_owned();
        tokio::task::spawn_blocking(move || -> Result<()> {
            let mut h = Sha256::new();
            std::io::copy(&mut std::fs::File::open(&part)?, &mut h)?;
            if format!("{:x}", h.finalize()) != sha {
                std::fs::remove_file(part)?;
                anyhow::bail!("SHA-256 mismatch / 文件校验失败，请重试")
            }
            Ok(())
        })
        .await??;
    }
    Ok(())
}
pub async fn download(
    root: PathBuf,
    kind: String,
    paused: &std::sync::atomic::AtomicBool,
    progress: impl Fn(u64),
) -> Result<()> {
    let folder = pack(&kind)?;
    let home = root.join("models");
    let dest = home.join(folder);
    ensure!(!dest.exists(), "Already installed");
    let stage = home.join(format!(".{kind}-stage"));
    let client = client()?;
    let archive = kind == "qwen";
    let files = if archive { &[ARCHIVE][..] } else { LARGE_FILES };
    let total: u64 = files.iter().map(|f| f.1).sum();
    let mut offset = 0;
    for &artifact in files {
        let url = if archive {
            format!("https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/{folder}.tar.bz2")
        } else {
            format!("{HF_ROOT}/{}", artifact.0)
        };
        let last = std::sync::atomic::AtomicU64::new(u64::MAX);
        fetch(
            &client,
            &url,
            Transfer {
                path: (if archive { &home } else { &stage }).join(artifact.0),
                size: Some(artifact.1),
                sha256: Some(artifact.2),
            },
            paused,
            |n, _| {
                let pct = (offset + n) * 100 / total;
                if last.swap(pct, std::sync::atomic::Ordering::Relaxed) != pct {
                    progress(pct);
                }
            },
        )
        .await?;
        offset += artifact.1;
    }
    tokio::task::spawn_blocking(move || -> Result<()> {
        if archive {
            let part = home.join(ARCHIVE.0);
            if stage.exists() {
                std::fs::remove_dir_all(&stage)?;
            }
            std::fs::create_dir_all(&stage)?;
            {
                let reader = bzip2::read::BzDecoder::new(std::fs::File::open(&part)?);
                let mut ar = tar::Archive::new(reader.take(2_500_000_000));
                for e in ar.entries()? {
                    let mut e = e?;
                    if e.header().entry_type().is_file() {
                        ensure!(e.unpack_in(&stage)?, "Invalid path");
                    }
                }
            }
            validate_folder(&stage.join(folder))?;
            std::fs::rename(stage.join(folder), dest)?;
            let _ = std::fs::remove_dir(stage);
            let _ = std::fs::remove_file(part);
        } else {
            validate_folder(&stage)?;
            std::fs::rename(stage, dest)?;
        }
        Ok(())
    })
    .await??;
    Ok(())
}
pub fn engine(root: &Path, c: &Settings, apple: bool) -> Result<Engine> {
    let base = std::env::current_exe()?
        .parent()
        .context("Missing executable folder")?
        .to_owned();
    let exe = base.join(format!(
        "{}{}",
        if apple { "apple-speech" } else { "voice-asr" },
        std::env::consts::EXE_SUFFIX
    ));
    let model = if apple {
        None
    } else {
        let p = if c.engine == "custom" {
            PathBuf::from(&c.custom_path)
        } else {
            root.join("models").join(pack(&c.engine)?)
        };
        ensure!(p.is_dir(), "Install or select a model first");
        Some(p)
    };
    Ok(Engine {
        exe,
        model,
        language: String::new(),
    })
}
#[derive(Default)]
pub struct Pool {
    local: Mutex<Option<Worker>>,
    apple: Mutex<Option<Worker>>,
    last: std::sync::Mutex<Option<Instant>>,
}
impl Pool {
    fn slot(&self, e: &Engine) -> &Mutex<Option<Worker>> {
        if e.model.is_some() {
            &self.local
        } else {
            &self.apple
        }
    }
    pub fn ready(&self, e: &Engine) -> bool {
        self.slot(e)
            .try_lock()
            .is_ok_and(|slot| slot.as_ref().is_some_and(|w| &w.engine == e))
    }
    pub async fn prepare(&self, e: Engine) -> Result<()> {
        let mut slot = self.slot(&e).lock().await;
        if !slot.as_ref().is_some_and(|w| w.engine == e) {
            *slot = None;
            *slot = Some(Worker::open(e).await?);
        }
        *self.last.lock().unwrap() = Some(Instant::now());
        Ok(())
    }
    pub async fn recognize(&self, e: Engine, pcm: &[i16]) -> Result<String> {
        let mut slot = self.slot(&e).lock().await;
        // Taking the worker out means cancellation drops the child rather than
        // leaving an unread response for the following session.
        let mut w = match slot.take().filter(|w| w.engine == e) {
            Some(w) => w,
            None => Worker::open(e).await?,
        };
        let mut parts = Vec::new();
        let mut start = 0;
        while start < pcm.len() {
            let mut end = pcm.len();
            if end - start > 16000 * 25 {
                // Split at the lowest-energy 100 ms window near the chunk end.
                end = (start + 16000 * 18..start + 16000 * 24)
                    .step_by(800)
                    .min_by_key(|&k| {
                        pcm[k - 800..k + 800]
                            .iter()
                            .map(|s| s.unsigned_abs() as u64)
                            .sum::<u64>()
                    })
                    .unwrap();
            }
            let s = w.recognize(&pcm[start..end]).await?;
            if !s.is_empty() {
                parts.push(s)
            }
            start = end;
        }
        *slot = Some(w);
        *self.last.lock().unwrap() = Some(Instant::now());
        Ok(join_segments(&parts))
    }
    pub fn release(&self, minutes: u64) -> bool {
        if minutes > 0
            && self
                .last
                .lock()
                .unwrap()
                .is_some_and(|t| t.elapsed() < Duration::from_secs(minutes.saturating_mul(60)))
        {
            return false;
        }
        let mut released = false;
        for s in [&self.local, &self.apple] {
            if let Ok(mut w) = s.try_lock() {
                if w.take().is_some() {
                    released = true;
                }
            }
        }
        released
    }
}

fn join_segments(parts: &[String]) -> String {
    let mut out = String::new();
    for part in parts {
        if out
            .chars()
            .last()
            .is_some_and(|c| c.is_ascii_alphanumeric())
            && part
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric())
        {
            out.push(' ');
        }
        out.push_str(part);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    // One word may be misheard. Score the whole utterance against its transcript.
    fn edits(reference: &str, decoded: &str) -> (usize, usize) {
        let tokens = |s: &str| {
            s.to_lowercase()
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<Vec<_>>()
        };
        let a = tokens(reference);
        let b = tokens(decoded);
        let mut row: Vec<_> = (0..=b.len()).collect();
        for (i, x) in a.iter().enumerate() {
            let mut prev = row[0];
            row[0] = i + 1;
            for (j, y) in b.iter().enumerate() {
                let new = (prev + usize::from(x != y))
                    .min(row[j] + 1)
                    .min(row[j + 1] + 1);
                prev = row[j + 1];
                row[j + 1] = new;
            }
        }
        (row[b.len()], a.len())
    }
    #[test]
    fn transcript_scoring() {
        assert_eq!(edits("Барсук!", "барсук"), (0, 6));
        assert_eq!(edits("cat", "bat"), (1, 3));
        assert_eq!(edits("cat", ""), (3, 3));
    }
    #[test]
    fn join_segments_avoids_cjk_spaces() {
        let s = |v: &[&str]| join_segments(&v.iter().map(|x| (*x).to_string()).collect::<Vec<_>>());
        assert_eq!(s(&["明天上午", "十点开会"]), "明天上午十点开会");
        assert_eq!(s(&["hello", "world"]), "hello world");
        assert_eq!(s(&["发给", "Alex", "先别", "merge"]), "发给Alex先别merge");
    }

    #[test]
    fn unknown_model_is_never_a_download_url() {
        assert!(pack("https://example.com/model").is_err());
        assert!(pack("../qwen").is_err());
    }

    // Run explicitly, after building the separate executable. Normal tests stay offline.
    #[tokio::test]
    #[ignore = "downloads 3.29 GB unless VOICE_ARCHIVES is set"]
    async fn verified_model_replay() -> Result<()> {
        let worker =
            PathBuf::from(std::env::var_os("VOICE_ASR_WORKER").context("Set VOICE_ASR_WORKER")?);
        ensure!(worker.is_file(), "Build voice-asr first");
        let root = std::env::temp_dir().join(format!(
            "voice-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        std::fs::create_dir(&root)?;
        struct Temp(PathBuf);
        impl Drop for Temp {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Temp(root.clone());
        let home = root.join("models");
        std::fs::create_dir(&home)?;
        for kind in ["qwen", "qwenLarge"] {
            let folder = pack(kind)?;
            if let Some(cache) = std::env::var_os("VOICE_ARCHIVES") {
                let cache = PathBuf::from(cache);
                if kind == "qwen" {
                    std::fs::copy(
                        cache.join(format!("{folder}.tar.bz2")),
                        home.join(ARCHIVE.0),
                    )?;
                } else {
                    let stage = home.join(".qwenLarge-stage");
                    std::fs::create_dir_all(stage.join("tokenizer"))?;
                    for (name, _, _) in LARGE_FILES {
                        std::fs::copy(cache.join("qwen-large").join(name), stage.join(name))?;
                    }
                }
            }
            download(root.clone(), kind.into(), &AtomicBool::new(false), |_| {}).await?;
            assert!(installed(&root, kind));
            let wav = home.join(QWEN_SMALL).join("test_wavs/ru1.wav");
            let pcm = crate::mic::read_wav(wav)?;
            let seconds = pcm.len() as f64 / 16000.;
            let engine = Engine {
                exe: worker.clone(),
                model: Some(home.join(folder)),
                language: "ru-RU".into(),
            };
            let start = Instant::now();
            let pool = Pool::default();
            pool.prepare(engine.clone()).await?;
            let cold = start.elapsed().as_millis();
            assert!(pool.ready(&engine));
            let t = Instant::now();
            let text = pool.recognize(engine.clone(), &pcm).await?;
            println!(
                "{kind} cold={cold}ms rtf={:.3} text={text}",
                t.elapsed().as_secs_f64() / seconds
            );
            let (errors, chars) = edits(
                "Барсук, живущий в киевском зоопарке, совершил побег из своего вольера.",
                &text,
            );
            println!("{kind} {errors}/{chars} character errors");
            assert!(
                errors * 4 <= chars,
                "More than 25% character errors in smoke sample"
            );
            pool.release(0);
            assert!(!pool.ready(&engine));
        }
        Ok(())
    }
}
