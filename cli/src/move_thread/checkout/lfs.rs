//! Transfer Git's pointers only. Do not start git-lfs, contact an endpoint
//! or replace a staged pointer with its local, potentially very large, file.
use super::*;
use ring::digest::{Context, SHA256};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Pointer {
    blob: String,
    digest: String,
    size: u64,
    raw: Vec<u8>,
}

impl Pointer {
    fn parse(blob: &str, bytes: &[u8]) -> Result<Option<Self>, String> {
        let Ok(text) = std::str::from_utf8(bytes) else { return Ok(None) };
        let mut lines = text.lines();
        if !matches!(lines.next(), Some("version https://git-lfs.github.com/spec/v1" | "version https://hawser.github.com/spec/v1")) {
            return Ok(None);
        }
        let digest = lines.find_map(|line| line.strip_prefix("oid sha256:")).filter(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).ok_or(LFS)?;
        let size = lines.find_map(|line| line.strip_prefix("size ")).and_then(|size| size.parse().ok()).ok_or(LFS)?;
        Ok(Some(Self { blob: blob.to_owned(), digest: digest.to_owned(), size, raw: bytes.to_vec() }))
    }

    pub(super) fn matches(&self, path: &Path) -> bool {
        if !path.symlink_metadata().is_ok_and(|info| info.is_file()) {
            return false;
        }
        let mut options = fs::File::options();
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NONBLOCK | libc::O_NOFOLLOW);
        let Ok(mut file) = options.read(true).open(path) else {
            return false;
        };
        let Ok(meta) = file.metadata() else {
            return false;
        };
        if !meta.is_file() {
            return false;
        }
        if meta.len() == self.raw.len() as u64 {
            let mut raw = vec![0; self.raw.len()];
            if file.read_exact(&mut raw).is_err() {
                return false;
            }
            if raw == self.raw {
                return true;
            }
            if std::io::Seek::rewind(&mut file).is_err() {
                return false;
            }
        }
        if meta.len() != self.size {
            return false;
        }
        let mut hash = Context::new(&SHA256);
        let mut buf = [0; 65536];
        let mut input = file.take(self.size.saturating_add(1));
        loop {
            match input.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => hash.update(&buf[..n]),
                Err(_) => return false,
            }
        }
        input.limit() == 1 && hash.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect::<String>() == self.digest
    }
}

pub(super) fn pointers(store: &Store, tree: &str) -> Result<BTreeMap<String, Pointer>, String> {
    let listing = store.git(&["ls-tree", "-r", "-l", "-z", tree])?;
    let mut candidates = BTreeMap::<&str, Vec<&str>>::new();
    for row in listing.split_terminator('\0') {
        let (fields, name) = row.split_once('\t').ok_or(BAD)?;
        let mut fields = fields.split_ascii_whitespace();
        if fields.nth(1) != Some("blob") {
            continue;
        }
        let id = fields.next().filter(|id| object(id)).ok_or(BAD)?;
        let size = fields.next().and_then(|n| n.parse::<u64>().ok()).ok_or(BAD)?;
        if (120..1024).contains(&size) {
            candidates.entry(id).or_default().push(name);
        }
    }
    let ids = candidates.keys().map(|id| format!("{id}\n")).collect::<String>();
    let mut found = BTreeMap::new();
    store.batch(&ids, |id, _, bytes| {
        if let Some(pointer) = Pointer::parse(id, bytes)? {
            for name in &candidates[id] {
                found.insert((*name).to_owned(), pointer.clone());
            }
        }
        Ok(())
    })?;
    Ok(found)
}

/// Remote-tracking refs and commits already held by the receiving project
/// provide local evidence that a pointer was published. No fetch or push.
pub(super) fn checked(store: &Store, repo: &Path, head: &str, staged: &str, bases: &[String]) -> Result<BTreeMap<String, Pointer>, String> {
    let staged_files = pointers(store, staged)?;
    let parent = store.git(&["rev-parse", &format!("{head}^{{tree}}")])?;
    let mut needed = staged_files.values().map(|p| p.blob.clone()).collect::<HashSet<_>>();
    if parent != staged {
        needed.extend(pointers(store, &parent)?.into_values().map(|p| p.blob));
    }
    if !needed.is_empty() {
        let mut args = vec!["rev-list", "--objects", "--no-object-names", "--remotes"];
        for base in bases {
            if object(base) && store.git(&["cat-file", "-e", &format!("{base}^{{commit}}")]).is_ok() {
                args.push(base);
            }
        }
        for id in git(repo, &args)?.lines() {
            needed.remove(id);
        }
        if !needed.is_empty() {
            return Err(LFS.into());
        }
    }
    // A client without a Git LFS installation can stage a raw asset in a
    // filter=lfs path. Such an entry must not silently travel as ordinary Git.
    let names = store.git(&["ls-tree", "--name-only", "-r", "-z", staged])?;
    let list = store.dir.join("attributes");
    fs::write(&list, names).map_err(|e| e.to_string())?;
    let mut attributes = store.tree(repo);
    attributes.stdin(fs::File::open(list).map_err(|e| e.to_string())?);
    let response = run(attributes, &["check-attr", "--cached", "-z", "--stdin", "filter"])?;
    let mut entries = response.split_terminator('\0');
    while let Some(name) = entries.next() {
        if entries.next() != Some("filter") {
            return Err(BAD.into());
        }
        if entries.next().ok_or(BAD)? == "lfs" && !staged_files.contains_key(name) {
            return Err(LFS.into());
        }
    }
    Ok(staged_files)
}
