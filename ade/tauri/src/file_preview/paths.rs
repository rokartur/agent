//! Where a previewed file may be, and what its first bytes say about it. Only std, like `editors.rs`.

use std::path::{Path, PathBuf};

/// The most `read_range` gives in one call.
pub const READ_LIMIT: u32 = 16 << 20;
/// How much of a file decides whether it is text.
pub const SNIFF_BYTES: usize = 8 << 10;

/// A file or folder inside the session's folder.
#[derive(Debug, PartialEq, Eq)]
pub struct Located {
    pub absolute: PathBuf,
    /// Relative to the folder, `/`-separated; empty for the folder itself.
    pub relative: String,
}

/// `path` (relative, or absolute under `root`) when it exists inside `root`. A `..`, a path elsewhere and a
/// symlink that leaves the folder are refused.
pub fn locate(root: &Path, path: &str) -> Result<Located, String> {
    let outside = || format!("{path} is outside the session's folder.");
    let root = ade_core::workspace::canonicalize(root).map_err(|error| format!("Cannot read {}: {error}", root.display()))?;
    let given = Path::new(path);
    let joined = if given.is_absolute() {
        given.to_path_buf()
    } else {
        // Only plain names: `..` is refused before the disk is asked, so a missing `../x` still reads as outside.
        if !given.components().all(|part| matches!(part, std::path::Component::Normal(_) | std::path::Component::CurDir)) {
            return Err(outside());
        }
        root.join(given)
    };
    let absolute = ade_core::workspace::canonicalize(&joined).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound if given.is_absolute() && !joined.starts_with(&root) => outside(),
        std::io::ErrorKind::NotFound => format!("{path} does not exist. It may have been moved or deleted."),
        _ => format!("Cannot open {path}: {error}"),
    })?;
    let relative = absolute.strip_prefix(&root).map_err(|_| outside())?;
    let relative = relative.components().map(|part| part.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
    Ok(Located { absolute, relative })
}

/// Binary: a NUL, or bytes that are not UTF-8 apart from a character cut at the end of the sample.
pub fn looks_binary(sample: &[u8]) -> bool {
    if sample.contains(&0) {
        return true;
    }
    match std::str::from_utf8(sample) {
        Ok(_) => false,
        // `error_len() == None`: the bytes end inside a character, which the cut made.
        Err(error) => error.error_len().is_some(),
    }
}

/// Up to `length` (capped at `READ_LIMIT`) bytes of `file` from `offset`; empty past the end.
pub fn read_range(file: &Path, offset: u64, length: u32) -> std::io::Result<Vec<u8>> {
    use std::io::{Read, Seek};
    let mut handle = std::fs::File::open(file)?;
    if !handle.metadata()?.is_file() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a regular file"));
    }
    handle.seek(std::io::SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    handle.take(u64::from(length.min(READ_LIMIT))).read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ade-file-previews-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/a.rs"), "fn main() {}").unwrap();
        ade_core::workspace::canonicalize(&dir).unwrap()
    }

    #[test]
    fn a_path_is_located_only_inside_the_folder() {
        let root = scratch("locate");
        assert_eq!(locate(&root, "src/a.rs").unwrap(), Located { absolute: root.join("src/a.rs"), relative: "src/a.rs".into() });
        assert_eq!(locate(&root, "").unwrap().relative, "");
        assert_eq!(locate(&root, "src/").unwrap().relative, "src");
        let absolute = root.join("src/a.rs");
        assert_eq!(locate(&root, absolute.to_str().unwrap()).unwrap().relative, "src/a.rs");
        for refused in ["../x", "src/../../x", "/etc/hosts", "src/missing.rs"] {
            assert!(locate(&root, refused).is_err(), "{refused}");
        }
        assert!(locate(&root, "../x").unwrap_err().contains("outside the session's folder"));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", root.join("out")).unwrap();
            assert!(locate(&root, "out/hosts").is_err());
            std::os::unix::fs::symlink("src/a.rs", root.join("alias.rs")).unwrap();
            assert_eq!(locate(&root, "alias.rs").unwrap().relative, "src/a.rs");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn text_is_told_from_binary_by_its_first_bytes() {
        assert!(!looks_binary(b"plain text\n"));
        assert!(!looks_binary("zażółć gęślą jaźń".as_bytes()));
        assert!(!looks_binary(b""));
        // A sample can end inside a character.
        assert!(!looks_binary(&"ż".as_bytes()[..1]));
        assert!(looks_binary(b"PK\x03\x04\x00\x00"));
        assert!(looks_binary(b"\xff\xfe\xfdtext more text"));
    }

    #[test]
    fn a_range_is_read_in_bounds() {
        let root = scratch("range");
        let file = root.join("src/a.rs");
        assert_eq!(read_range(&file, 3, 4).unwrap(), b"main");
        assert_eq!(read_range(&file, 10, 100).unwrap(), b"{}");
        assert!(read_range(&file, 1000, 10).unwrap().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }
}
