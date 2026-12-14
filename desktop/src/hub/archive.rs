use crate::models::{validate_folder, MAX_BYTES};
use anyhow::{ensure, Context, Result};
use std::{
    fs::{self, File},
    io::Read,
    path::{Component, Path, PathBuf},
};

// Only copy model inputs. Never unpack arbitrary archive paths, executables,
// symlinks, permissions or metadata. All inputs must belong to one folder.
struct Pack<'a> {
    root: &'a Path,
    parent: Option<PathBuf>,
    left: u64,
}
impl Pack<'_> {
    fn copy(&mut self, path: &Path, bytes: impl Read) -> Result<()> {
        ensure!(
            path.components()
                .all(|p| matches!(p, Component::Normal(_) | Component::CurDir)),
            "Invalid model path"
        );
        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .context("Invalid file name")?;
        let mut parent = path.parent().context("Missing directory")?;
        let name = if parent.ends_with("tokenizer")
            && matches!(
                filename,
                "merges.txt" | "vocab.json" | "tokenizer_config.json"
            ) {
            parent = parent.parent().context("Invalid tokenizer folder")?;
            format!("tokenizer/{filename}")
        } else if let Some(suffix) = super::SUFFIXES.iter().find(|s| filename.ends_with(**s)) {
            suffix.to_string()
        } else {
            return Ok(());
        };
        let base = self.parent.get_or_insert_with(|| parent.to_owned());
        ensure!(
            base == parent,
            "Multiple model folders / 请提供单个模型的压缩包"
        );
        let mut out = File::create_new(self.root.join(name))?;
        let n = std::io::copy(&mut bytes.take(self.left + 1), &mut out)?;
        ensure!(n > 0 && n <= self.left, "Invalid model size");
        self.left -= n;
        Ok(())
    }
}
pub fn extract(input: &Path, dest: &Path, suffix: &str) -> Result<()> {
    fs::create_dir_all(dest.join("tokenizer"))?;
    let mut pack = Pack {
        root: dest,
        parent: None,
        left: MAX_BYTES,
    };
    let file = File::open(input)?;
    if suffix == ".zip" {
        let mut zip = zip::ZipArchive::new(file)?;
        ensure!(zip.len() <= 4096, "Too many archive entries");
        for index in 0..zip.len() {
            let entry = zip.by_index(index)?;
            if !entry.is_file() || entry.is_symlink() {
                continue;
            }
            let path = entry.enclosed_name().context("Unsafe ZIP path")?;
            pack.copy(&path, entry)?;
        }
    } else {
        let reader: Box<dyn Read> = if suffix == ".tar.bz2" {
            Box::new(bzip2::read::BzDecoder::new(file))
        } else {
            Box::new(flate2::read::GzDecoder::new(file))
        };
        let mut tar = tar::Archive::new(reader.take(MAX_BYTES + 64 * 1024 * 1024));
        for (i, e) in tar.entries()?.enumerate() {
            ensure!(i < 4096, "Too many archive entries");
            let entry = e?;
            if entry.header().entry_type().is_file() {
                let path = entry.path()?.into_owned();
                pack.copy(&path, entry)?;
            }
        }
    }
    validate_folder(dest).context("Unsupported archive / 压缩包缺少兼容的 ONNX 模型文件")
}
