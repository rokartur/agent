//! Reuse a known model without trusting the name, size or layout of an external cache.
//! Verify the private copy and never mutate or remove its source, including HF's symlinked snapshots.
use super::{AtomicBool, Known, Ordering, Path, PathBuf, digest, file};
use std::io::{Read, Write};

pub(super) fn candidates(home: &Path, model: &Known) -> Vec<PathBuf> {
    let name = super::file_name(model.name);
    let repository = super::gguf(model.name).map_or_else(|| "ggerganov/whisper.cpp".into(), super::Gguf::repository);
    let mut paths = Vec::new();
    for base in ["Library/Application Support", "AppData/Roaming", ".local/share", ".config"] {
        paths.push(home.join(base).join("com.pais.handy/models").join(&name));
    }
    let snapshots = home.join(format!(".cache/huggingface/hub/models--{}/snapshots", repository.replace('/', "--")));
    for entry in std::fs::read_dir(snapshots).into_iter().flatten().flatten().take(128) {
        paths.push(entry.path().join(&name));
    }
    paths.retain(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() == model.bytes));
    paths
}

pub(in crate::speech) fn import(home: &Path, source: &Path) -> Result<String, String> {
    let ext = source.extension().and_then(|ext| ext.to_str()).unwrap_or_default();
    if !["bin", "gguf"].iter().any(|format| ext.eq_ignore_ascii_case(format)) {
        return Err("Use a model of the list: a Whisper GGML .bin file, or a Parakeet, Canary or Moonshine .gguf file. Core ML, ONNX and MLX models cannot be imported here.".into());
    }
    let size = source.metadata().ok().filter(|m| m.is_file()).ok_or("Select a regular model file.")?.len();
    let model = super::every().find(|m| m.bytes == size).ok_or("This file is not the size of any model in the list.")?;
    install(home, source, model, &AtomicBool::new(false))?;
    Ok(model.name.to_owned())
}

pub(super) fn install(home: &Path, source: &Path, model: &Known, cancel: &AtomicBool) -> Result<(), String> {
    copy(source, &file(home, model.name), model, cancel)
}

/// Copies `source` to `path` once its bytes are those of `model`.
pub(in crate::speech) fn copy(source: &Path, path: &Path, model: &Known, cancel: &AtomicBool) -> Result<(), String> {
    let dir = path.parent().unwrap();
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let matches = |path: &Path| -> Result<bool, String> {
        if !path.metadata().is_ok_and(|m| m.is_file() && m.len() == model.bytes) {
            return Ok(false);
        }
        Ok(digest(path, cancel)?.is_some_and(|(bytes, sha)| bytes == model.bytes && sha == model.sha256))
    };
    if path.exists() {
        if matches(path)? {
            return Ok(());
        }
        return Err("The installed file differs from the catalog. Remove it before importing another copy.".into());
    }
    let mut input = std::fs::File::open(source).map_err(|e| e.to_string())?;
    let meta = input.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() != model.bytes {
        return Err("This is not the expected model file.".into());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    let mut chunk = vec![0u8; 1 << 20];
    let mut total = 0;
    while !cancel.load(Ordering::Relaxed) {
        let count = input.read(&mut chunk).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        total += count as u64;
        if total > model.bytes {
            return Err("The selected model changed while being copied.".into());
        }
        tmp.write_all(&chunk[..count]).map_err(|e| e.to_string())?;
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("Import cancelled.".into());
    }
    if !matches(tmp.path())? {
        return Err("The selected file does not match the catalog SHA-256.".into());
    }
    tmp.as_file().sync_all().map_err(|e| e.to_string())?;
    tmp.persist_noclobber(path).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const MODEL: Known = Known { name: "fixture", bytes: 5, sha256: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824", speed: 0, accuracy: 0 };
    #[test]
    fn handy_and_hf_are_verified_before_the_local_copy_is_published() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path();
        let bad = dir.join(".local/share/com.pais.handy/models/ggml-fixture.bin");
        let good = dir.join(".cache/huggingface/hub/models--ggerganov--whisper.cpp/snapshots/revision/ggml-fixture.bin");
        for path in [&bad, &good] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        }
        std::fs::write(&bad, b"wrong").unwrap();
        std::fs::write(&good, b"hello").unwrap();
        let cancel = AtomicBool::new(false);
        assert_eq!(candidates(dir, &MODEL), [bad.clone(), good.clone()]);
        assert!(install(dir, &bad, &MODEL, &cancel).is_err());
        let target = file(dir, MODEL.name);
        assert!(!target.exists());
        assert!(install(dir, &good, &MODEL, &AtomicBool::new(true)).is_err());
        assert!(!target.exists());
        install(dir, &good, &MODEL, &cancel).unwrap();
        std::fs::write(&good, b"other").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"hello");
        std::fs::write(&target, b"local").unwrap();
        assert!(install(dir, &good, &MODEL, &cancel).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"local");
        for name in ["model.mlmodel", "model.mlpackage", "parakeet.mlmodelc", "model.onnx", "model.safetensors", "model"] {
            assert!(import(dir, &dir.join(name)).unwrap_err().contains("Core ML, ONNX and MLX"));
        }
    }

    #[test]
    fn a_gguf_model_is_looked_for_where_handy_and_hf_keep_it() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path();
        let model = &super::super::gguf("moonshine-tiny").unwrap().model;
        let handy = dir.join("AppData/Roaming/com.pais.handy/models/moonshine-tiny-Q8_0.gguf");
        let hf = dir.join(".cache/huggingface/hub/models--handy-computer--moonshine-tiny-gguf/snapshots/f5c11906eba3f44cf305eed30feb9cbfb0b4b9d0/moonshine-tiny-Q8_0.gguf");
        for path in [&handy, &hf] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            // As long as the model, and nothing of it: a file that takes no room on the disk.
            std::fs::File::create(path).unwrap().set_len(model.bytes).unwrap();
        }
        assert_eq!(candidates(dir, model), [handy, hf.clone()]);
        // The right name and size are not the model: only its SHA-256 is.
        assert_eq!(import(dir, &hf), Err("The selected file does not match the catalog SHA-256.".into()));
        // An ONNX file under a name that is taken is told by its size.
        std::fs::write(dir.join("model.gguf"), "onnx").unwrap();
        assert_eq!(import(dir, &dir.join("model.gguf")), Err("This file is not the size of any model in the list.".into()));
        assert!(!file(dir, model.name).exists());
    }

    #[test]
    fn a_size_tells_one_model_from_every_other() {
        let sizes: std::collections::HashSet<_> = super::super::every().map(|model| model.bytes).collect();
        assert_eq!(sizes.len(), super::super::every().count());
    }
}
