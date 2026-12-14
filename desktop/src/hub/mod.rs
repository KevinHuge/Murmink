//! Resolve public model repositories to a bounded download plan. Input URLs
//! stay in memory. Only model labels and the source type survive installation.
mod archive;
mod storage;
pub use storage::{installed, remove, Installed};
pub mod search;
use crate::models::{self, Transfer, MAX_BYTES};
use anyhow::{bail, ensure, Context, Result};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::Duration,
};

const SUFFIXES: &[&str] = &[
    "conv_frontend.onnx",
    "encoder.int8.onnx",
    "decoder.int8.onnx",
    "tokens.txt",
    "encoder.onnx",
    "decoder.onnx",
];
const TOKENIZER: &[&str] = &[
    "tokenizer/vocab.json",
    "tokenizer/tokenizer_config.json",
    "tokenizer/merges.txt",
];
const INCOMPATIBLE: &str = "No compatible sherpa-onnx files. Expected Qwen3-ASR INT8 or an encoder, decoder and tokens / 未找到可用的 sherpa-onnx 文件，请选择已转换的 ONNX 仓库。";

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Source {
    provider: String,
    location: String,
    #[serde(default)]
    sha256: String,
    #[serde(default)]
    languages: Vec<String>,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Model {
    preset: Option<String>,
    id: String,
    name: String,
    provider: String,
    format: String,
    bytes: Option<u64>,
    checked: usize,
    files: usize,
    #[serde(default)]
    repo: Option<String>,
    #[serde(default)]
    languages: Vec<String>,
}
#[derive(Clone)]
struct File {
    url: String,
    size: Option<u64>,
    sha: Option<String>,
}
struct Plan {
    model: Model,
    files: BTreeMap<String, File>,
    archive: Option<&'static str>,
}
fn suffix(name: &str) -> Option<&'static str> {
    [".tar.bz2", ".tar.gz", ".tgz", ".zip"]
        .into_iter()
        .find(|s| name.to_ascii_lowercase().ends_with(s))
}
fn checksum(s: &str) -> Result<Option<String>> {
    if s.is_empty() {
        return Ok(None);
    }
    ensure!(
        s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()),
        "Invalid SHA-256 / 校验值应为 64 位十六进制"
    );
    Ok(Some(s.to_ascii_lowercase()))
}
fn safe_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 180
        && s != "."
        && s != ".."
        && s.chars().all(|c| c.is_alphanumeric() || "._-".contains(c))
}
// Match the built-in packages by their pinned ONNX content, not by a repo name.
// Tokenizer files in some HF listings have no LFS digest. Pin them locally too.
fn match_preset(files: &mut BTreeMap<String, File>) -> Option<&'static str> {
    const SMALL: &[models::Artifact] = &[
        (
            "conv_frontend.onnx",
            44148281,
            "d22dc4423e0940e49884e903d2ea2f7e5567c14fc1aed97e4e26d6b8f208ef9e",
        ),
        (
            "encoder.int8.onnx",
            182491662,
            "60748d3e6744a57c9c91e1b17424a6c2990567e8adceb0783940c03ed98fa9d9",
        ),
        (
            "decoder.int8.onnx",
            755914231,
            "4f6885be5959ae26af3089d38ee7972c5fafbeeb1cf8d5e76eab6d8b61ca5771",
        ),
    ];
    for (kind, weights) in [("qwen", SMALL), ("qwenLarge", &models::LARGE_FILES[3..])] {
        let expected = weights.iter().chain(&models::LARGE_FILES[..3]);
        if expected.clone().all(|&(name, length, digest)| {
            files.get(name).is_some_and(|f| {
                f.size == Some(length)
                    && (f.sha.as_deref() == Some(digest)
                        || (name.starts_with("tokenizer/") && f.sha.is_none()))
            })
        }) {
            for &(name, _, digest) in expected {
                files.get_mut(name)?.sha = Some(digest.to_string());
            }
            return Some(kind);
        }
    }
    None
}
fn plan(
    name: String,
    provider: &str,
    format: &str,
    mut files: BTreeMap<String, File>,
    archive: Option<&'static str>,
) -> Result<Plan> {
    let preset = match_preset(&mut files);
    let name = match preset {
        Some("qwen") => "Qwen3-ASR 0.6B".to_owned(),
        Some("qwenLarge") => "Qwen3-ASR 1.7B".to_owned(),
        _ if format == "Qwen3-ASR" && name.starts_with("model_") => {
            format!("Qwen3-ASR {}", &name[6..])
        }
        _ => name,
    };
    let mut hash = Sha256::new();
    let mut bytes = Some(0u64);
    for (path, file) in &files {
        ensure!(
            file.size.is_none_or(|n| n > 0 && n <= MAX_BYTES),
            "Invalid file size"
        );
        bytes = bytes.zip(file.size).map(|(a, b)| a + b);
        hash.update(format!(
            "{path}\0{}\0{:?}\0{:?}\0",
            file.url, file.size, file.sha
        ));
    }
    ensure!(
        bytes.is_none_or(|n| n <= MAX_BYTES),
        "Model exceeds 6 GB / 模型超过 6 GB 上限"
    );
    let model = Model {
        preset: preset.map(str::to_owned),
        id: format!("{:x}", hash.finalize()),
        provider: provider.to_owned(),
        name,
        format: format.to_owned(),
        bytes,
        files: files.len(),
        repo: None,
        languages: Vec::new(),
        checked: files.values().filter(|f| f.sha.is_some()).count(),
    };
    Ok(Plan {
        model,
        files,
        archive,
    })
}
fn package(name: &str, provider: &str, file: File) -> Result<Plan> {
    let ext = suffix(name).context("Use .zip, .tar.gz or .tar.bz2 / 请输入模型压缩包链接")?;
    let title = &name[..name.len() - ext.len()];
    plan(
        title.to_string(),
        provider,
        "Archive",
        BTreeMap::from([("package".to_string(), file)]),
        Some(ext),
    )
}

fn repo_id(provider: &str, location: &str) -> Result<String> {
    let raw = location.trim().trim_end_matches('/');
    let value = if raw.starts_with("https://") {
        let url = Url::parse(raw)?;
        let host = url.host_str().unwrap_or("");
        let path = url.path().trim_matches('/');
        match (provider, host) {
            ("hf", "huggingface.co" | "www.huggingface.co" | "hf.co") => {
                path.trim_end_matches("/tree/main")
            }
            (
                "ms",
                "modelscope.cn" | "www.modelscope.cn" | "modelscope.com" | "www.modelscope.com",
            ) => path
                .strip_prefix("models/")
                .unwrap_or(path)
                .trim_end_matches("/files")
                .trim_end_matches("/tree/master")
                .trim_end_matches("/summary"),
            _ => bail!("Check the repository host / 请检查仓库链接与来源是否一致"),
        }
        .to_string()
    } else {
        raw.to_string()
    };
    let id = value.trim_end_matches(".git");
    ensure!(
        id.split('/').count() == 2 && id.split('/').all(safe_name),
        "Enter owner/repository / 请填写 用户名/仓库名"
    );
    Ok(id.to_owned())
}
fn from_tree(provider: &str, id: &str, tree: Value) -> Result<Vec<Plan>> {
    let (label, url, entries) = match provider {
        "hf" => (
            "Hugging Face",
            format!("https://huggingface.co/{id}/resolve/main"),
            tree.as_array(),
        ),
        "ms" => (
            "ModelScope",
            format!("https://modelscope.cn/models/{id}/resolve/master"),
            tree["Data"]["Files"].as_array(),
        ),
        _ => bail!("Unknown source"),
    };
    let mut groups: BTreeMap<String, BTreeMap<String, File>> = BTreeMap::new();
    let mut external = std::collections::HashSet::new();
    let mut plans = Vec::new();
    for item in entries.context("Invalid model listing / 无法读取仓库列表")? {
        let (path, size, sha) = if provider == "hf" {
            if item["type"] != "file" {
                continue;
            }
            (&item["path"], &item["size"], &item["lfs"]["oid"])
        } else {
            if item["Type"] != "blob" {
                continue;
            }
            (&item["Path"], &item["Size"], &item["Sha256"])
        };
        let Some(path) = path.as_str().filter(|p| p.split('/').all(safe_name)) else {
            continue;
        };
        // The worker only receives self-contained ONNX graphs. Exclude graphs
        // with external tensor files, even when the graph itself is tiny.
        if let Some(graph) = path
            .strip_suffix(".data")
            .or_else(|| path.strip_suffix("_data"))
        {
            if graph.ends_with(".onnx") {
                external.insert(graph);
            }
        }
        let Some(size) = size.as_u64().filter(|n| *n > 0 && *n <= MAX_BYTES) else {
            continue;
        };
        let file = File {
            url: format!("{url}/{path}"),
            size: Some(size),
            sha: checksum(sha.as_str().unwrap_or(""))?,
        };
        let filename = path.rsplit('/').next().unwrap();
        if suffix(filename).is_some() {
            if plans.len() < 64 {
                plans.push(package(filename, label, file)?);
            }
            continue;
        }
        let key = TOKENIZER
            .iter()
            .chain(SUFFIXES)
            .find(|&&s| path.ends_with(s));
        if let Some(&key) = key {
            let prefix = &path[..path.len() - key.len()];
            groups
                .entry(prefix.to_string())
                .or_default()
                .insert(key.to_string(), file);
        }
    }
    let mut models = Vec::new();
    let shared = groups.get("").cloned().unwrap_or_default();
    for (prefix, mut files) in groups {
        let qwen = files.contains_key("conv_frontend.onnx");
        if qwen {
            for &key in TOKENIZER {
                if let Some(file) = shared.get(key) {
                    files.entry(key.to_owned()).or_insert_with(|| file.clone());
                }
            }
            if !SUFFIXES[..3]
                .iter()
                .chain(TOKENIZER)
                .all(|k| files.contains_key(*k))
            {
                continue;
            }
            files.retain(|k, _| {
                SUFFIXES[..3].contains(&k.as_str()) || TOKENIZER.contains(&k.as_str())
            });
        } else {
            if !files.contains_key("tokens.txt") {
                continue;
            }
            for family in ["encoder", "decoder"] {
                if files.contains_key(&format!("{family}.int8.onnx")) {
                    files.remove(&format!("{family}.onnx"));
                }
            }
            files.retain(|k, _| SUFFIXES.contains(&k.as_str()));
            if files.len() != 3 {
                continue;
            }
        }
        if files
            .keys()
            .any(|k| external.contains(format!("{prefix}{k}").as_str()))
        {
            continue;
        }
        let name = if prefix.is_empty() {
            id.rsplit('/').next().unwrap()
        } else {
            prefix.trim_end_matches(['-', '/', '_'])
        };
        models.push(plan(
            name.to_string(),
            label,
            if qwen { "Qwen3-ASR" } else { "Whisper ONNX" },
            files,
            None,
        )?);
        if models.len() >= 64 {
            break;
        }
    }
    models.extend(plans);
    for plan in &mut models {
        plan.model.repo = Some(id.to_string());
    }
    ensure!(!models.is_empty(), INCOMPATIBLE);
    Ok(models)
}

async fn resolve(src: Source) -> Result<Vec<Plan>> {
    let client = models::client()?;
    if src.provider == "url" {
        let url = Url::parse(src.location.trim())
            .context("Enter an HTTPS URL / 请填写完整的 HTTPS 链接")?;
        ensure!(
            url.scheme() == "https"
                && url.username().is_empty()
                && url.password().is_none()
                && url.host_str().is_some()
                && url.fragment().is_none(),
            "Use an HTTPS link without credentials / 请使用不含登录信息的 HTTPS 链接"
        );
        let name = url.path().rsplit('/').next().unwrap();
        ensure!(
            suffix(name).is_some() && name.len() <= 240,
            "Expected .zip, .tar.gz or .tar.bz2 / 需要模型压缩包直链"
        );
        let sha = checksum(src.sha256.trim())?;
        let response = client
            .head(url.clone())
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(reqwest::Error::without_url)?;
        ensure!(
            response.status().is_success() || matches!(response.status().as_u16(), 403 | 405 | 501),
            "Download link unavailable / 下载链接不可用 ({})",
            response.status()
        );
        let size = if response.status().is_success() {
            response
                .headers()
                .get("content-length")
                .and_then(|n| n.to_str().ok()?.parse().ok())
                .filter(|n| *n > 0)
        } else {
            None
        };
        return Ok(vec![package(
            name,
            "HTTPS",
            File {
                url: url.to_string(),
                size,
                sha,
            },
        )?]);
    }
    let tree = repository(&client, &src, 20).await?;
    let mut plans = from_tree(&src.provider, &repo_id(&src.provider, &src.location)?, tree)?;
    let languages = src
        .languages
        .into_iter()
        .filter(|tag| search::is_language(tag))
        .take(64)
        .collect::<Vec<_>>();
    for plan in &mut plans {
        plan.model.languages = languages.clone();
    }
    Ok(plans)
}

async fn repository(client: &reqwest::Client, src: &Source, timeout: u64) -> Result<Value> {
    let id = repo_id(&src.provider, &src.location)?;
    let listing = match src.provider.as_str() {
        "hf" => format!("https://huggingface.co/api/models/{id}/tree/main?recursive=true"),
        "ms" => format!(
            "https://modelscope.cn/api/v1/models/{id}/repo/files?Revision=master&Recursive=true"
        ),
        _ => bail!("Unknown provider"),
    };
    read_index(client, &listing, timeout).await
}
async fn read_index(client: &reqwest::Client, listing: &str, timeout: u64) -> Result<Value> {
    let mut response = client
        .get(listing)
        .timeout(Duration::from_secs(timeout))
        .send()
        .await
        .map_err(reqwest::Error::without_url)?;
    ensure!(
        response.status().is_success(),
        "Cannot read public repository / 无法访问公开仓库 ({})",
        response.status()
    );
    let mut buf = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(reqwest::Error::without_url)?
    {
        ensure!(
            buf.len() + chunk.len() <= 4_000_000,
            "Repository index too large"
        );
        buf.extend_from_slice(&chunk)
    }
    Ok(serde_json::from_slice(&buf)?)
}

#[tauri::command]
pub async fn inspect_model(source: Source) -> crate::Response<Vec<Model>> {
    resolve(source)
        .await
        .map(|plans| plans.into_iter().map(|p| p.model).collect())
        .map_err(crate::err)
}

pub async fn download(
    root: PathBuf,
    id: &str,
    source: Source,
    paused: &AtomicBool,
    progress: impl Fn(u64),
) -> Result<()> {
    let plan = resolve(source)
        .await?
        .into_iter()
        .find(|p| p.model.id == id)
        .context("Model changed, check again / 模型已变化，请重新检查")?;
    let client = models::client()?;
    let home = root.join("models/downloads");
    let dest = match &plan.model.preset {
        Some(kind) => root.join("models").join(models::pack(kind)?),
        None => home.join(&plan.model.id),
    };
    ensure!(!dest.exists(), "Already installed / 模型已安装");
    let stage = home.join(format!(".{}.part", plan.model.id));
    let package = stage.join("package");
    let output = stage.join("model");
    let mut offset = 0;
    let last = AtomicU64::new(u64::MAX);
    for (name, file) in &plan.files {
        let path = if plan.archive.is_some() {
            package.clone()
        } else {
            output.join(name)
        };
        let transfer = Transfer {
            path,
            size: file.size,
            sha256: file.sha.as_deref(),
        };
        models::fetch(&client, &file.url, transfer, paused, |n, size| {
            if let Some(total) = plan.model.bytes.or(size) {
                let pct = (offset + n) * 100 / total;
                if last.swap(pct, Ordering::Relaxed) != pct {
                    progress(pct);
                }
            }
        })
        .await
        .map_err(|e| anyhow::anyhow!("{name}: {e}"))?;
        offset += file.size.unwrap_or(0);
    }
    ensure!(!paused.load(Ordering::Relaxed), "Paused / 已暂停");
    progress(100);
    tokio::task::spawn_blocking(move || -> Result<()> {
        let result = (|| -> Result<()> {
            if let Some(ext) = plan.archive {
                if output.exists() {
                    fs::remove_dir_all(&output)?;
                }
                archive::extract(&package, &output, ext)?;
            }
            models::validate_folder(&output)?;
            fs::write(
                output.join("model-info.json"),
                serde_json::to_vec(&plan.model)?,
            )?;
            fs::rename(&output, &dest)?;
            Ok(())
        })();
        let _ = fs::remove_dir_all(stage);
        result
    })
    .await??;
    Ok(())
}

#[cfg(test)]
mod tests;
