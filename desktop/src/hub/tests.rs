use super::*;
use serde_json::json;

pub(super) fn temp_folder() -> PathBuf {
    std::env::temp_dir().join(format!(
        "voice-hub-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ))
}

#[test]
fn normalizes_repositories_and_rejects_invalid_inputs() {
    assert_eq!(
        repo_id("ms", "https://www.modelscope.cn/models/owner/name/files").unwrap(),
        "owner/name"
    );
    assert_eq!(
        repo_id("hf", "https://huggingface.co/owner/name/tree/main").unwrap(),
        "owner/name"
    );
    for raw in [
        "../foo",
        "name",
        "org/name/branch",
        "https://unknown.org/a/b",
        "a/b?query",
    ] {
        assert!(repo_id("hf", raw).is_err());
    }
    assert!(checksum("not-a-hash").is_err());
    assert!(checksum(&"B".repeat(64)).unwrap().is_some());
}

#[test]
fn filters_model_files_and_invalid_layouts() {
    let mut tree: Vec<_> = SUFFIXES[..3]
        .iter()
        .chain(TOKENIZER)
        .map(|name| json!({"type":"file","size":7,"path":format!("nested/{name}")}))
        .collect();
    tree.push(json!({"type":"file","size":500,"path":"model.safetensors"}));
    let plans = from_tree("hf", "abc/model", json!(tree)).unwrap();
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].model.bytes, Some(42));
    assert_eq!(plans[0].model.format, "Qwen3-ASR");
    assert_eq!(plans[0].files.len(), 6);
    tree.push(json!({"type":"file","path":"nested/decoder.int8.onnx.data","size":100}));
    assert!(from_tree("hf", "abc/model", json!(tree)).is_err());
    tree.pop();
    tree.remove(0);
    assert!(from_tree("hf", "abc/model", json!(tree)).is_err());
    let entries: Vec<_> = [
        "foo-encoder.int8.onnx",
        "foo-decoder.int8.onnx",
        "foo-tokens.txt",
        "../bad.zip",
    ]
    .iter()
    .map(|path| json!({"Path":path,"Size":1,"Type":"blob","Sha256":"a".repeat(64)}))
    .collect();
    let plans = from_tree("ms", "abc/model", json!({"Data":{"Files":entries}})).unwrap();
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].model.checked, 3);
    assert_eq!(plans[0].model.format, "Whisper ONNX");
    assert!(plans[0].files["tokens.txt"]
        .url
        .ends_with("/resolve/master/foo-tokens.txt"));
}

#[test]
fn only_expected_model_files_are_installed() -> Result<()> {
    use std::io::Write;
    let root = temp_folder();
    fs::create_dir(&root)?;
    let zip_file = root.join("pack.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&zip_file)?);
    for name in [
        "voice/model-encoder.onnx",
        "voice/model-decoder.onnx",
        "voice/model-tokens.txt",
        "voice/other.txt",
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())?;
        zip.write_all(b"sample")?;
    }
    zip.finish()?;
    let out = root.join("model");
    archive::extract(&zip_file, &out, ".zip")?;
    assert!(out.join("tokens.txt").is_file());
    assert!(!out.join("other.txt").exists());
    fs::remove_dir_all(root)?;
    Ok(())
}

fn source(provider: &str, location: &str) -> Source {
    Source {
        provider: provider.to_string(),
        location: location.to_string(),
        sha256: "".to_string(),
        languages: Vec::new(),
    }
}
#[tokio::test]
#[ignore = "queries public repositories"]
async fn public_indexes() -> Result<()> {
    for (provider, location) in [
        (
            "hf",
            "csukuangfj2/sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25",
        ),
        ("hf", "thieunv-asilla/sherpa-onnx-qwen3-asr-1.7B-int8"),
        ("ms", "zengshuishui/Qwen3-ASR-onnx"),
    ] {
        let plans = resolve(source(provider, location)).await?;
        assert!(!plans.is_empty());
        println!(
            "{provider} {} candidates, first {:?}",
            plans.len(),
            plans[0].model
        );
        if provider == "ms" {
            assert_eq!(plans.len(), 2)
        }
        assert_eq!(plans[0].model.checked, 6);
        {
            let file = &plans[0].files["tokenizer/tokenizer_config.json"];
            let root = temp_folder();
            models::fetch(
                &models::client()?,
                &file.url,
                Transfer {
                    path: root.join("sample"),
                    size: file.size,
                    sha256: file.sha.as_deref(),
                },
                &AtomicBool::new(false),
                |_, _| {},
            )
            .await?;
            fs::remove_dir_all(root)?;
        }
    }
    Ok(())
}

#[tokio::test]
#[ignore = "downloads a public model archive to a temporary directory"]
async fn public_archive() -> Result<()> {
    let location = std::env::var("VOICE_MODEL_ARCHIVE")?;
    let root = temp_folder();
    let m = resolve(source("url", &location)).await?.remove(0).model;
    println!("Archive size {:?}", m.bytes);
    let result = download(
        root.clone(),
        &m.id,
        source("url", &location),
        &AtomicBool::new(false),
        |_| {},
    )
    .await;
    if result.is_ok() {
        let items = installed(&root);
        assert_eq!(items.len(), 1);
        assert_eq!(m.id, items[0].model.id);
        if let Some(worker) = std::env::var_os("VOICE_ASR_WORKER") {
            let output = std::process::Command::new(worker)
                .arg(&items[0].path)
                .output()?;
            let stdout = String::from_utf8(output.stdout)?;
            assert!(stdout.contains("\"ready\":true"), "{stdout}");
            println!("verified local worker startup");
        }
    }
    let _ = fs::remove_dir_all(root);
    result
}

#[test]
fn matches_shared_tokenizer_in_multisize_repositories() {
    let entries: Vec<_> = TOKENIZER
        .iter()
        .map(|n| n.to_string())
        .chain(
            ["small", "large"]
                .into_iter()
                .flat_map(|p| SUFFIXES[..3].iter().map(move |name| format!("{p}/{name}"))),
        )
        .map(|path| json!({"Path":path,"Type":"blob","Size":9,"Sha256":"b".repeat(64)}))
        .collect();
    let plans = from_tree("ms", "org/asr", json!({"Data":{"Files":entries}})).unwrap();
    assert_eq!(plans.len(), 2);
    assert!(plans
        .iter()
        .all(|p| p.files.len() == 6 && p.model.bytes == Some(54)));
    assert_ne!(plans[0].model.id, plans[1].model.id);
}

#[tokio::test]
async fn wrong_digest_is_not_installed() -> Result<()> {
    let root = temp_folder();
    fs::create_dir(&root)?;
    let path = root.join("part");
    fs::write(&path, b"abc")?;
    let r = models::fetch(
        &models::client()?,
        "https://example.invalid/model",
        Transfer {
            path: path.clone(),
            size: Some(3),
            sha256: Some(&"0".repeat(64)),
        },
        &AtomicBool::new(false),
        |_, _| {},
    )
    .await;
    assert!(r.is_err());
    assert!(!path.exists());
    fs::remove_dir_all(root)?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires a local Qwen pack, network access and the ASR worker"]
async fn resume_hub_install() -> Result<()> {
    let cache = PathBuf::from(std::env::var("VOICE_QWEN_SMALL")?);
    let worker = std::env::var("VOICE_ASR_WORKER")?;
    for (provider, repo) in [
        (
            "hf",
            "csukuangfj2/sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25",
        ),
        ("ms", "zengshuishui/Qwen3-ASR-onnx"),
    ] {
        let p = resolve(source(provider, repo)).await?.remove(0);
        assert_eq!(p.model.preset.as_deref(), Some("qwen"));
        let root = temp_folder();
        let stage = root
            .join("models/downloads")
            .join(format!(".{}.part/model", p.model.id));
        fs::create_dir_all(&stage)?;
        for name in &SUFFIXES[..3] {
            fs::copy(cache.join(name), stage.join(name))?;
        }
        // Use real requests for the shared tokenizer, including a partial file.
        fs::create_dir_all(stage.join("tokenizer"))?;
        let vocab = "tokenizer/vocab.json";
        fs::write(stage.join(vocab), &fs::read(cache.join(vocab))?[..2048])?;
        let result = download(
            root.clone(),
            &p.model.id,
            source(provider, repo),
            &AtomicBool::new(false),
            |_| {},
        )
        .await;
        if result.is_ok() {
            assert!(models::installed(&root, "qwen"));
            let out = std::process::Command::new(&worker)
                .arg(root.join("models").join(models::pack("qwen")?))
                .output()?;
            assert!(String::from_utf8_lossy(&out.stdout).contains("\"ready\":true"));
            println!("{provider} worker ready");
        }
        let _ = fs::remove_dir_all(root);
        result?;
    }
    Ok(())
}

#[test]
fn delete_is_scoped_to_inactive_managed_models() -> Result<()> {
    use crate::settings::Settings;
    let root = temp_folder();
    let mut cfg = Settings::load(&root)?;
    let preset = root.join("models").join(models::pack("qwen")?);
    let external = root.join("external");
    for dir in [&preset, &external] {
        fs::create_dir_all(dir.join("tokenizer"))?;
        for name in SUFFIXES[..3].iter().chain(TOKENIZER) {
            fs::write(dir.join(name), b"model")?;
        }
    }
    let plans = from_tree(
        "hf",
        "owner/whisper-onnx",
        json!([
            {"type":"file","size":5,"path":"x-encoder.onnx"},
            {"type":"file","size":5,"path":"x-decoder.onnx"},
            {"type":"file","size":5,"path":"x-tokens.txt"}
        ]),
    )?;
    let plan = &plans[0];
    let id = &plan.model.id;
    let home = root.join("models/downloads");
    let path = home.join(id);
    fs::create_dir_all(&path)?;
    for name in plan.files.keys() {
        fs::write(path.join(name), b"model")?;
    }
    fs::write(
        path.join("model-info.json"),
        serde_json::to_vec(&plan.model)?,
    )?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(&external, home.join("f".repeat(64)))?;
    assert_eq!(installed(&root).len(), 2);
    cfg.engine = "qwen".into();
    for bad in [
        "apple",
        "qwen",
        "../external",
        "custom",
        &"f".repeat(64),
        external.to_str().unwrap(),
    ] {
        assert!(remove(&root, bad, &mut cfg).is_err());
    }
    cfg.engine = "custom".into();
    cfg.custom_path = preset.join(".").to_string_lossy().into_owned();
    assert!(remove(&root, "qwen", &mut cfg).is_err());
    cfg.custom_path = path.to_string_lossy().into_owned();
    assert!(remove(&root, id, &mut cfg).is_err());
    remove(&root, "qwen", &mut cfg)?;
    assert!(!preset.exists() && path.exists());
    cfg.engine = "apple".into();
    remove(&root, id, &mut cfg)?;
    assert!(!path.exists() && cfg.custom_path.is_empty());
    assert!(Settings::load(&root)?.custom_path.is_empty());
    assert!(external.join("conv_frontend.onnx").exists());
    fs::remove_dir_all(root)?;
    Ok(())
}
