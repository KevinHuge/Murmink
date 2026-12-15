use super::*;
use crate::settings::Settings;

#[derive(Serialize)]
pub struct Installed {
    pub(super) model: Model,
    pub(super) path: PathBuf,
    bytes: u64,
}

fn folder_size(dir: &Path) -> Result<u64> {
    let mut total = 0;
    for item in fs::read_dir(dir)? {
        let entry = item?;
        let kind = entry.file_type()?;
        ensure!(!kind.is_symlink(), "Unexpected model link");
        if kind.is_dir() {
            total += folder_size(&entry.path())?;
        } else if kind.is_file() {
            total += entry.metadata()?.len();
        }
    }
    Ok(total)
}

fn metadata(path: &Path) -> Option<Model> {
    let info = path.join("model-info.json");
    let meta = info.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 64 * 1024 {
        return None;
    }
    serde_json::from_slice(&fs::read(info).ok()?).ok()
}

// Only fixed package directories and validated, content-addressed hub installs
// are owned by this application. Never traverse a user-provided custom path.
pub fn installed(root: &Path) -> Vec<Installed> {
    let base = root.join("models");
    let mut rows = Vec::new();
    if !base.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return rows;
    }
    for (kind, name, provider) in [
        (
            "qwen",
            "Qwen3-ASR 0.6B",
            if models::APPLE_SILICON {
                "Hugging Face"
            } else {
                "sherpa-onnx"
            },
        ),
        ("qwenLarge", "Qwen3-ASR 1.7B", "Hugging Face"),
    ] {
        let path = base.join(models::pack(kind).unwrap());
        if !path.symlink_metadata().is_ok_and(|m| m.is_dir())
            || models::validate_folder(&path).is_err()
        {
            continue;
        }
        let Ok(bytes) = folder_size(&path) else {
            continue;
        };
        let mut model = metadata(&path)
            .filter(|m| m.preset.as_deref() == Some(kind))
            .unwrap_or_else(|| Model {
                preset: Some(kind.into()),
                id: kind.into(),
                name: name.into(),
                provider: provider.into(),
                format: "Qwen3-ASR".into(),
                bytes: Some(bytes),
                checked: 6,
                files: 6,
                repo: None,
                languages: Vec::new(),
            });
        model.id = kind.to_owned();
        model.name = name.to_owned();
        rows.push(Installed { model, path, bytes });
    }
    let home = base.join("downloads");
    if !home.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return rows;
    }
    for entry in fs::read_dir(home).into_iter().flatten().flatten() {
        let path = entry.path();
        let id = entry.file_name();
        let Some(id) = id.to_str() else { continue };
        if id.len() != 64
            || !id.bytes().all(|b| b.is_ascii_hexdigit())
            || !entry.file_type().is_ok_and(|k| k.is_dir())
        {
            continue;
        }
        let Some(model) = metadata(&path) else {
            continue;
        };
        if id != model.id || model.preset.is_some() || models::validate_folder(&path).is_err() {
            continue;
        }
        let Ok(bytes) = folder_size(&path) else {
            continue;
        };
        rows.push(Installed { model, path, bytes });
    }
    rows.sort_by(|a, b| a.model.name.cmp(&b.model.name));
    rows
}

pub fn remove(root: &Path, id: &str, cfg: &mut Settings) -> Result<()> {
    let item = installed(root)
        .into_iter()
        .find(|row| row.model.id == id)
        .context("Not a managed model / 未找到可管理的模型")?;
    let path = &item.path;
    let canonical = path.canonicalize()?;
    ensure!(
        canonical.starts_with(root.canonicalize()?.join("models")),
        "Invalid model path"
    );
    let referenced = !cfg.custom_path.is_empty()
        && Path::new(&cfg.custom_path)
            .canonicalize()
            .is_ok_and(|p| p.starts_with(&canonical));
    ensure!(
        cfg.engine != id && !(cfg.engine == "custom" && referenced),
        "Switch models first / 请先切换到其他模型"
    );
    let trash = path.with_file_name(format!(".{id}.removing"));
    ensure!(!trash.try_exists()?, "Pending removal / 上次删除未完成");
    fs::rename(path, &trash)?;
    if referenced {
        let mut next = cfg.clone();
        next.custom_path.clear();
        if let Err(e) = next.save(root) {
            fs::rename(&trash, path)?;
            return Err(e);
        }
        *cfg = next;
    }
    if let Err(e) = fs::remove_dir_all(&trash) {
        let _ = fs::rename(&trash, path);
        return Err(e.into());
    }
    Ok(())
}
