//! Search is explicit. Inspect a bounded set of public repositories using the
//! same planner as installation, without fetching weights or trusting repo size.
use super::*;
use tokio::task::JoinSet;

#[derive(Serialize, Debug)]
pub struct Hit {
    model: Model,
    source: Source,
}
#[derive(Serialize, Debug, Default)]
pub struct Results {
    hits: Vec<Hit>,
    skipped: usize,
}

fn query_terms(provider: &str, query: &str) -> Result<(String, Option<&'static str>)> {
    let lower = query.trim().to_lowercase();
    ensure!(
        !lower.is_empty()
            && lower.len() <= 120
            && !lower.contains(['/', '?', '#', '&', '='])
            && !lower.chars().any(char::is_control),
        "Enter a model name / 请输入模型名称"
    );
    let key = lower.replace([' ', '-', '_'], "");
    let size = ["0.6b", "1.7b"].into_iter().find(|s| key.contains(s));
    let family = size.and_then(|s| key.strip_suffix(s)).unwrap_or(&key);
    let term = match family {
        "qwen" | "qwen3" | "qwenasr" | "qwen3asr" | "千问" | "通义千问" | "千问语音" | ""
            if provider == "ms" =>
        {
            "qwen3-asr-onnx"
        }
        "qwen" | "qwen3" | "qwenasr" | "qwen3asr" | "千问" | "通义千问" | "千问语音" | "" => {
            "sherpa-onnx-qwen3-asr"
        }
        "whisper" | "whisperonnx" => "sherpa-onnx-whisper",
        "粤语" | "广东话" | "cantonese" => "cantonese-onnx",
        _ if key.starts_with("whisper") && !key.contains("onnx") => {
            return Ok((format!("sherpa-onnx-{}", lower.replace(' ', "-")), None))
        }
        _ => return Ok((lower.replace(' ', "-"), None)),
    };
    Ok((term.to_string(), size))
}

pub(super) fn is_language(s: &str) -> bool {
    (s.len() == 2 && s.bytes().all(|c| c.is_ascii_lowercase()))
        || matches!(s, "yue" | "fil" | "cmn" | "zh-cn" | "zh-tw")
}

fn candidates(
    provider: &str,
    value: &Value,
    size: Option<&str>,
) -> Result<Vec<(String, Vec<String>)>> {
    let rows = if provider == "hf" {
        value
    } else {
        &value["data"]["models"]
    };
    let mut repos = Vec::new();
    for row in rows
        .as_array()
        .context("Invalid catalog response / 无法读取搜索结果")?
    {
        if row["private"] == true || !(row["gated"].is_null() || row["gated"] == false) {
            continue;
        }
        let Some(id) = row["id"].as_str().and_then(|s| repo_id(provider, s).ok()) else {
            continue;
        };
        let key = id.to_lowercase();
        if !key.contains("onnx")
            && !key.contains("sherpa")
            && !row["tags"].as_array().is_some_and(|tags| {
                tags.iter()
                    .any(|v| v.as_str().is_some_and(|s| s.contains("onnx")))
            })
        {
            continue;
        }
        if size.is_some_and(|s| !key.contains(s) && (key.contains("0.6b") || key.contains("1.7b")))
        {
            continue;
        }
        let languages = row["tags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|s| s.strip_prefix("language:").unwrap_or(s))
            .filter(|s| is_language(s))
            .take(64)
            .map(String::from)
            .collect();
        repos.push((id, languages));
    }
    // Prefer known conversions if the platform returned them, then sherpa builds.
    repos.sort_by_key(|(id, _)| match id.as_str() {
        "csukuangfj2/sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25"
        | "thieunv-asilla/sherpa-onnx-qwen3-asr-1.7B-int8"
        | "zengshuishui/Qwen3-ASR-onnx" => 0,
        _ if id.to_lowercase().contains("sherpa") => 1,
        _ => 2,
    });
    repos.truncate(8);
    Ok(repos)
}

// A single repository may contain several sizes. Match the selected file
// prefix, not the repository name, when a specific variant was requested.
fn variant_matches(term: &str, name: &str, size: Option<&str>) -> bool {
    let name = name.to_ascii_lowercase();
    if let Some(size) = size {
        return name.contains(size);
    }
    if let Some(variant) = term.strip_prefix("sherpa-onnx-whisper-") {
        let compact = |s: &str| s.replace(['-', '_', ' ', '.'], "");
        return compact(&name).contains(&compact(variant));
    }
    true
}

async fn search(provider: &str, query: &str) -> Result<Results> {
    let (term, size) = query_terms(provider, query)?;
    let (base, limit) = match provider {
        "hf" => ("https://huggingface.co/api/models", "limit"),
        "ms" => ("https://modelscope.cn/openapi/v1/models", "page_size"),
        _ => bail!("Unknown catalog"),
    };
    let client = models::client()?;
    let mut url = Url::parse(base)?;
    url.query_pairs_mut()
        .append_pair("search", &term)
        .append_pair(limit, "40");
    let index = read_index(&client, url.as_str(), 10).await?;
    let mut jobs = JoinSet::new();
    let mut results = Results::default();
    for (rank, (location, languages)) in candidates(provider, &index, size)?.into_iter().enumerate()
    {
        let source = Source {
            provider: provider.into(),
            location,
            sha256: String::new(),
            languages,
        };
        let client = client.clone();
        let term = term.clone();
        jobs.spawn(async move {
            let tree = repository(&client, &source, 7).await?;
            // A readable but incompatible tree is a normal search miss.
            let plans = from_tree(&source.provider, &source.location, tree).unwrap_or_default();
            let hits = plans
                .into_iter()
                .filter(|p| {
                    p.archive.is_none()
                        && (p.model.format == "Qwen3-ASR"
                            || format!("{} {}", source.location, p.model.name)
                                .to_lowercase()
                                .contains("whisper"))
                        && variant_matches(&term, &p.model.name, size)
                })
                .map(|mut p| {
                    p.model.languages = source.languages.clone();
                    Hit {
                        model: p.model,
                        source: source.clone(),
                    }
                })
                .collect::<Vec<_>>();
            Ok::<_, anyhow::Error>((rank, hits))
        });
    }
    let mut ordered = BTreeMap::new();
    while let Some(job) = jobs.join_next().await {
        match job {
            Ok(Ok((rank, hits))) => {
                ordered.insert(rank, hits);
            }
            _ => results.skipped += 1,
        }
    }
    for hit in ordered.into_values().flatten() {
        if results.hits.iter().any(|h| {
            h.model.id == hit.model.id
                || (hit.model.preset.is_some() && h.model.preset == hit.model.preset)
        }) {
            continue;
        }
        results.hits.push(hit);
        if results.hits.len() == 24 {
            break;
        }
    }
    Ok(results)
}

#[tauri::command]
pub async fn search_models(provider: String, query: String) -> crate::Response<Results> {
    search(&provider, &query).await.map_err(crate::err)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn specific_search_excludes_other_variants() {
        let (term, _) = query_terms("hf", "Whisper tiny").unwrap();
        assert!(variant_matches(&term, "tiny.en", None));
        assert!(!variant_matches(&term, "base", None));
        assert!(variant_matches(
            "qwen3-asr-onnx",
            "Qwen3-ASR 0.6B",
            Some("0.6b")
        ));
        assert!(!variant_matches(
            "qwen3-asr-onnx",
            "Qwen3-ASR 1.7B",
            Some("0.6b")
        ));
    }

    #[test]
    fn maps_aliases_and_filters_catalog_metadata() -> Result<()> {
        use serde_json::json;
        assert_eq!(
            query_terms("hf", "千问 0.6B")?,
            ("sherpa-onnx-qwen3-asr".into(), Some("0.6b"))
        );
        assert_eq!(query_terms("ms", "Qwen3-ASR")?.0, "qwen3-asr-onnx");
        assert!(query_terms("hf", "https://example.com?key=one").is_err());
        let rows = json!([
            {"id":"abc/whisper-onnx","tags":["zh","en","onnx","language:yue","--"]},
            {"id":"abc/private-onnx","private":true},
            {"id":"org/gated-onnx","gated":"manual"},
            {"id":"../bad-onnx"},
            {"id":"abc/other-onnx-1.7b"},
            {"id":"abc/weights","tags":["pytorch"]}
        ]);
        let hf = candidates("hf", &rows, Some("0.6b"))?;
        assert_eq!(hf.len(), 1);
        assert_eq!(hf[0].1, ["zh", "en", "yue"]);
        assert_eq!(
            hf,
            candidates("ms", &json!({"data":{"models":rows}}), Some("0.6b"))?
        );
        Ok(())
    }

    #[tokio::test]
    #[ignore = "downloads a public speech model to temporary storage and loads the local worker"]
    async fn catalog_lifecycle() -> Result<()> {
        let worker = std::env::var("VOICE_ASR_WORKER")?;
        let provider = std::env::var("VOICE_CATALOG").unwrap_or_else(|_| "hf".into());
        let hit = search(&provider, "whisper tiny")
            .await?
            .hits
            .into_iter()
            .find(|h| h.model.name == "tiny" && h.model.bytes.is_some_and(|n| n < 150_000_000))
            .context("missing test model")?;
        let id = hit.model.id;
        let root = super::super::tests::temp_folder();
        let run = async {
            download(
                root.clone(),
                &id,
                hit.source,
                &AtomicBool::new(false),
                |_| {},
            )
            .await?;
            let rows = installed(&root);
            assert_eq!(rows.len(), 1);
            let mut cfg = crate::settings::Settings::load(&root)?;
            cfg.engine = "custom".into();
            cfg.custom_path = rows[0].path.to_string_lossy().into_owned();
            cfg.validate()?;
            let out = std::process::Command::new(worker)
                .arg(&cfg.custom_path)
                .output()?;
            ensure!(
                String::from_utf8_lossy(&out.stdout).contains("\"ready\":true"),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(remove(&root, &id, &mut cfg).is_err());
            cfg.engine = "qwen".into();
            remove(&root, &id, &mut cfg)?;
            assert!(installed(&root).is_empty());
            Ok(())
        }
        .await;
        let _ = fs::remove_dir_all(root);
        run
    }

    #[tokio::test]
    #[ignore = "reads public search and repository indexes"]
    async fn live_catalogs() -> Result<()> {
        for query in ["千问", "Whisper"] {
            for provider in ["hf", "ms"] {
                let r = search(provider, query).await?;
                println!(
                    "{provider} {query}: {} skipped, {} hits",
                    r.skipped,
                    r.hits.len()
                );
                for h in &r.hits {
                    println!(
                        "{} {} {:?} {:?} {:?}",
                        h.source.location,
                        h.model.name,
                        h.model.bytes,
                        h.model.preset,
                        h.model.languages
                    );
                }
                assert!(!r.hits.is_empty());
                assert!(r
                    .hits
                    .iter()
                    .all(|h| h.model.bytes.is_some() && h.model.format != "Archive"));
            }
        }
        Ok(())
    }
}
