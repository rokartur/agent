//! The trust of an update on Windows and Linux (ADR 0007, carried to the folder of the CEF build): the unpacked `ADE`
//! folder holds `update-manifest`, a list of every other file with its SHA-256 and size, and `update-manifest.sig`,
//! the 64-byte Ed25519 signature of the manifest by the release key. Agent holds the public half. A folder passes only
//! when the signature verifies, the manifest names this platform and a newer version, every listed file is there with
//! its digest and size, and nothing else is: no extra file, no link.
//!
//! The manifest is text, one field per line, LF ends:
//!
//! ```text
//! agent-update-manifest 1
//! version 0.1.150
//! target linux-x86_64
//! file <sha256 hex> <size> <path from the folder, / between parts>
//! ```
//!
//! The header line separates it from the `ade.sig` message of 0.1.138 and older (`version`, NUL, exe), so one signature
//! cannot be replayed as the other.
//!
//! The release job writes both files with `scripts/sign-tauri-update.py`, which package-tauri.sh runs, and checks the
//! archive with it as this module checks the folder before the package is uploaded.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use ring::digest::{Context, SHA256};
use ring::signature::{ED25519, UnparsedPublicKey};

use super::version::is_newer;

pub const MANIFEST: &str = "update-manifest";
pub const SIGNATURE: &str = "update-manifest.sig";
const HEADER: &str = "agent-update-manifest 1";
/// More files than a CEF build has by far: a bound on what a manifest may make Agent hash.
const MAX_FILES: usize = 10_000;

/// The public half, base64, of the Ed25519 key in the release job's `ADE_WINDOWS_SIGNING_KEY` secret (ADR 0007).
/// `scripts/sign-tauri-update.py` reads it from this line and signs with no other key, so the line keeps this form.
pub const RELEASE_KEY: &str = "n2zNuSqEOQd5Gu/VoIfTiwj7MUd36P7nW1sUSpPBNEI=";

/// An Ed25519 public key, 32 bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key(pub Vec<u8>);

impl Key {
    pub fn release() -> Key {
        Key::from_base64(RELEASE_KEY)
    }

    pub fn from_base64(text: &str) -> Key {
        use base64::Engine as _;
        Key(base64::engine::general_purpose::STANDARD.decode(text).expect("an update key is base64"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    pub target: String,
    pub files: Vec<Entry>,
}

pub fn parse(text: &str) -> Result<Manifest, String> {
    let bad = |why: &str| format!("Refused the update, its manifest {why}.");
    let body = text.strip_suffix('\n').ok_or_else(|| bad("does not end with a line break"))?;
    let mut lines = body.split('\n');
    if lines.next() != Some(HEADER) {
        return Err(bad("is not an Agent update manifest"));
    }
    let version = lines.next().and_then(|line| line.strip_prefix("version ")).ok_or_else(|| bad("names no version"))?.to_string();
    let target = lines.next().and_then(|line| line.strip_prefix("target ")).ok_or_else(|| bad("names no target"))?.to_string();
    let mut files = Vec::new();
    for line in lines {
        let rest = line.strip_prefix("file ").ok_or_else(|| bad("has a line that is not a file"))?;
        let mut parts = rest.splitn(3, ' ');
        let (Some(sha256), Some(size), Some(path)) = (parts.next(), parts.next(), parts.next()) else { return Err(bad("has an incomplete file line")) };
        let size = size.parse().map_err(|_| bad("has a file size that is not a number"))?;
        if sha256.len() != 64 || !sha256.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)) {
            return Err(bad("has a digest that is not SHA-256 hex"));
        }
        if !safe_path(path) || path == MANIFEST || path == SIGNATURE {
            return Err(bad("names a path outside its folder"));
        }
        files.push(Entry { path: path.to_string(), sha256: sha256.to_string(), size });
        if files.len() > MAX_FILES {
            return Err(bad("lists too many files"));
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    if !files.iter().all(|file| seen.insert(file.path.clone())) {
        return Err(bad("lists a file twice"));
    }
    Ok(Manifest { version, target, files })
}

/// A relative path of plain parts joined by `/`: no root, drive, `..`, `.`, backslash, control character or empty part.
fn safe_path(path: &str) -> bool {
    !path.is_empty() && !path.contains(['\\', ':']) && !path.chars().any(char::is_control) && path.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Every file under `dir` but the manifest and its signature, with digest and size. A link or any other non-file entry
/// is an error: the manifest cannot vouch for where it points.
pub fn describe(dir: &Path) -> Result<Vec<Entry>, String> {
    let mut files = Vec::new();
    walk(dir, "", &mut files)?;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

fn walk(dir: &Path, prefix: &str, files: &mut Vec<Entry>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|error| format!("Cannot read {}: {error}.", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("Cannot read {}: {error}.", dir.display()))?;
        let name = entry.file_name().into_string().map_err(|_| "Refused the update, it holds a file name that is not UTF-8.".to_string())?;
        let path = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
        let kind = std::fs::symlink_metadata(entry.path()).map_err(|error| format!("Cannot read {}: {error}.", entry.path().display()))?.file_type();
        if kind.is_dir() {
            walk(&entry.path(), &path, files)?;
        } else if kind.is_file() {
            if prefix.is_empty() && (name == MANIFEST || name == SIGNATURE) {
                continue;
            }
            let (sha256, size) = digest(&entry.path())?;
            files.push(Entry { path, sha256, size });
            if files.len() > MAX_FILES {
                return Err("Refused the update, it holds too many files.".into());
            }
        } else {
            return Err(format!("Refused the update, {path} is a link or a special file."));
        }
    }
    Ok(())
}

fn digest(path: &Path) -> Result<(String, u64), String> {
    let mut file = std::fs::File::open(path).map_err(|error| format!("Cannot read {}: {error}.", path.display()))?;
    let mut context = Context::new(&SHA256);
    let mut buffer = vec![0; 1 << 16];
    let mut size = 0;
    loop {
        let read = file.read(&mut buffer).map_err(|error| format!("Cannot read {}: {error}.", path.display()))?;
        if read == 0 {
            break;
        }
        context.update(&buffer[..read]);
        size += read as u64;
    }
    Ok((context.finish().as_ref().iter().map(|byte| format!("{byte:02x}")).collect(), size))
}

/// Whether `signature` is `key`'s Ed25519 signature of `message`.
pub fn signed(message: &[u8], signature: &[u8], key: &Key) -> bool {
    signature.len() == 64 && key.0.len() == 32 && UnparsedPublicKey::new(&ED25519, &key.0).verify(message, signature).is_ok()
}

/// Checks the unpacked folder `dir` as the module says; returns the version it carries. Any refusal leaves `dir` as it is.
pub fn verify_folder(dir: &Path, key: &Key, current: &str, target: &str) -> Result<String, String> {
    let read = |name: &str| std::fs::read(dir.join(name)).map_err(|error| format!("Refused the update, it has no {name}: {error}."));
    let (text, signature) = (read(MANIFEST)?, read(SIGNATURE)?);
    if !signed(&text, &signature, key) {
        return Err("Refused the update, its signature is not Agent's.".into());
    }
    let text = String::from_utf8(text).map_err(|_| "Refused the update, its manifest is not UTF-8.".to_string())?;
    let manifest = parse(&text)?;
    if manifest.target != target {
        return Err(format!("Refused the update, it is built for {} and this is {target}.", manifest.target));
    }
    if !is_newer(&manifest.version, current) {
        return Err(format!("Refused the update, its version {} is not newer than {current}.", manifest.version));
    }
    let listed: BTreeMap<&str, &Entry> = manifest.files.iter().map(|file| (file.path.as_str(), file)).collect();
    let found = describe(dir)?;
    for file in &found {
        match listed.get(file.path.as_str()) {
            None => return Err(format!("Refused the update, {} is not in its signed manifest.", file.path)),
            Some(entry) if entry.sha256 != file.sha256 || entry.size != file.size => return Err(format!("Refused the update, {} changed after signing.", file.path)),
            Some(_) => {}
        }
    }
    if found.len() != listed.len() {
        let present: std::collections::BTreeSet<&str> = found.iter().map(|file| file.path.as_str()).collect();
        let missing = listed.keys().find(|path| !present.contains(*path)).copied().unwrap_or_default();
        return Err(format!("Refused the update, {missing} from its signed manifest is missing."));
    }
    Ok(manifest.version)
}

#[cfg(test)]
pub mod tests {
    use std::path::{Path, PathBuf};

    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    use super::{HEADER, Key, MANIFEST, Manifest, RELEASE_KEY, SIGNATURE, describe, parse, signed, verify_folder};

    /// The manifest's text, files sorted by path: what the release job signs.
    pub fn render(manifest: &Manifest) -> String {
        let mut text = format!("{HEADER}\nversion {}\ntarget {}\n", manifest.version, manifest.target);
        let mut files = manifest.files.clone();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        for file in files {
            text.push_str(&format!("file {} {} {}\n", file.sha256, file.size, file.path));
        }
        text
    }

    /// A key made for one test and thrown away with it.
    pub fn test_key() -> (Ed25519KeyPair, Key) {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let key = Key(pair.public_key().as_ref().to_vec());
        (pair, key)
    }

    /// Writes a signed manifest for every file in `dir`, as the release job does.
    pub fn sign_folder(dir: &Path, pair: &Ed25519KeyPair, version: &str, target: &str) {
        let text = render(&Manifest { version: version.into(), target: target.into(), files: describe(dir).unwrap() });
        std::fs::write(dir.join(MANIFEST), &text).unwrap();
        std::fs::write(dir.join(SIGNATURE), pair.sign(text.as_bytes()).as_ref()).unwrap();
    }

    pub fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ade-updates-manifest-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("locales")).unwrap();
        std::fs::write(dir.join("ade-tauri"), b"new binary").unwrap();
        std::fs::write(dir.join("libcef.so"), vec![7; 100_000]).unwrap();
        std::fs::write(dir.join("locales/en-US.pak"), b"strings").unwrap();
        dir
    }

    #[test]
    fn a_signed_complete_newer_folder_passes() {
        let (pair, key) = test_key();
        let dir = folder("ok");
        sign_folder(&dir, &pair, "0.1.150", "linux-x86_64");
        assert_eq!(verify_folder(&dir, &key, "0.1.149", "linux-x86_64"), Ok("0.1.150".into()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn another_key_a_changed_an_added_or_a_missing_file_is_refused() {
        let (pair, key) = test_key();
        let (_, other) = test_key();
        let dir = folder("refused");
        sign_folder(&dir, &pair, "0.1.150", "linux-x86_64");
        assert_eq!(verify_folder(&dir, &other, "0.1.149", "linux-x86_64").unwrap_err(), "Refused the update, its signature is not Agent's.");
        assert_eq!(verify_folder(&dir, &Key::release(), "0.1.149", "linux-x86_64").unwrap_err(), "Refused the update, its signature is not Agent's.");
        std::fs::write(dir.join("locales/en-US.pak"), b"strinGs").unwrap();
        assert_eq!(verify_folder(&dir, &key, "0.1.149", "linux-x86_64").unwrap_err(), "Refused the update, locales/en-US.pak changed after signing.");
        std::fs::write(dir.join("locales/en-US.pak"), b"strings").unwrap();
        std::fs::write(dir.join("extra.so"), b"planted").unwrap();
        assert_eq!(verify_folder(&dir, &key, "0.1.149", "linux-x86_64").unwrap_err(), "Refused the update, extra.so is not in its signed manifest.");
        std::fs::remove_file(dir.join("extra.so")).unwrap();
        std::fs::remove_file(dir.join("libcef.so")).unwrap();
        assert_eq!(verify_folder(&dir, &key, "0.1.149", "linux-x86_64").unwrap_err(), "Refused the update, libcef.so from its signed manifest is missing.");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_older_build_or_one_for_another_platform_is_refused_though_signed() {
        let (pair, key) = test_key();
        let dir = folder("older");
        sign_folder(&dir, &pair, "0.1.148", "linux-x86_64");
        assert_eq!(verify_folder(&dir, &key, "0.1.149", "linux-x86_64").unwrap_err(), "Refused the update, its version 0.1.148 is not newer than 0.1.149.");
        sign_folder(&dir, &pair, "0.1.150", "windows-x86_64");
        assert_eq!(verify_folder(&dir, &key, "0.1.149", "linux-x86_64").unwrap_err(), "Refused the update, it is built for windows-x86_64 and this is linux-x86_64.");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_the_folder_is_refused() {
        let (pair, key) = test_key();
        let dir = folder("link");
        sign_folder(&dir, &pair, "0.1.150", "linux-x86_64");
        std::os::unix::fs::symlink("/etc/passwd", dir.join("locales/link")).unwrap();
        assert_eq!(verify_folder(&dir, &key, "0.1.149", "linux-x86_64").unwrap_err(), "Refused the update, locales/link is a link or a special file.");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_manifest_reaching_outside_or_listing_twice_does_not_parse() {
        let digest = "0".repeat(64);
        let head = "agent-update-manifest 1\nversion 0.1.150\ntarget linux-x86_64\n";
        for path in ["../x", "/etc/passwd", "a/../b", "C:/x", "a\\b", "a//b", "update-manifest.sig"] {
            assert_eq!(parse(&format!("{head}file {digest} 1 {path}\n")).unwrap_err(), "Refused the update, its manifest names a path outside its folder.", "{path}");
        }
        assert_eq!(parse(&format!("{head}file {digest} 1 a\nfile {digest} 1 a\n")).unwrap_err(), "Refused the update, its manifest lists a file twice.");
        assert_eq!(parse(&format!("{head}file {} 1 a\n", "G".repeat(64))).unwrap_err(), "Refused the update, its manifest has a digest that is not SHA-256 hex.");
        assert_eq!(parse("agent-update-manifest 2\n").unwrap_err(), "Refused the update, its manifest is not an Agent update manifest.");
        let parsed = parse(&format!("{head}file {digest} 12 locales/name with space.pak\n")).unwrap();
        assert_eq!(parsed.files[0].path, "locales/name with space.pak");
        assert_eq!(render(&parsed), format!("{head}file {digest} 12 locales/name with space.pak\n"));
    }

    /// The release job's own signer, `scripts/sign-tauri-update.py`, run as package-tauri.sh runs it, against Agent's check:
    /// one format, one key. The script in the repository signs with RELEASE_KEY alone, so it refuses a test key; a copy in a
    /// tree whose manifest.rs trusts the test key signs with it. Its byte-for-byte match with OpenSSL is
    /// sign-tauri-update_test.py's. `ADE_UPDATES_PYTHON` names a Python 3.9 or later, `python3` by default.
    #[cfg(unix)]
    #[test]
    fn a_folder_signed_by_the_release_script_passes() {
        use base64::Engine as _;
        use std::io::Write as _;
        use std::process::{Command, Output, Stdio};

        let python = std::env::var("ADE_UPDATES_PYTHON").unwrap_or_else(|_| "python3".into());
        let run = |script: &Path, args: &[&str], key: &[u8]| -> Output {
            let mut child = Command::new(&python)
                .arg("-I")
                .arg(script)
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap_or_else(|error| panic!("cannot run {python}: {error}; set ADE_UPDATES_PYTHON to a Python 3.9 or later"));
            // A refusal can come before the script reads the key, so a closed pipe fails nothing here.
            let _ = child.stdin.take().expect("piped").write_all(key);
            child.wait_with_output().unwrap()
        };
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        let engine = base64::engine::general_purpose::STANDARD;

        // The script reads the key Agent trusts from this file.
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/sign-tauri-update.py");
        let printed = run(&repository, &["release-key"], b"");
        assert!(printed.status.success(), "{}", text(&printed.stderr));
        assert_eq!(text(&printed.stdout).trim(), RELEASE_KEY);

        // A key made for this test, in PKCS#8 PEM as ring writes it: version 2, with the public half.
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let key = Key(Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap().public_key().as_ref().to_vec());
        let encoded = engine.encode(pkcs8.as_ref());
        let lines: Vec<&str> = encoded.as_bytes().chunks(64).map(|line| std::str::from_utf8(line).unwrap()).collect();
        let pem = format!("-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n", lines.join("\n"));
        let tree = std::env::temp_dir().join(format!("ade-updates-script-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tree);
        std::fs::create_dir_all(tree.join("scripts")).unwrap();
        std::fs::create_dir_all(tree.join("tauri/src/updates")).unwrap();
        let script = tree.join("scripts/sign-tauri-update.py");
        std::fs::copy(&repository, &script).unwrap();
        std::fs::write(tree.join("tauri/src/updates/manifest.rs"), format!("pub const RELEASE_KEY: &str = \"{}\";\n", engine.encode(&key.0))).unwrap();

        let dir = folder("script");
        std::fs::write(dir.join("locales/name with space.pak"), b"spaced").unwrap();
        let path = dir.to_str().unwrap();
        let sign = ["sign", path, "--version", "0.1.150", "--target", "linux-x86_64"];
        let check = ["verify", path, "--version", "0.1.150", "--target", "linux-x86_64"];

        // The repository's script signs with no key but RELEASE_KEY, and does not echo the one it was given.
        let refused = run(&repository, &sign, pem.as_bytes());
        assert_eq!(refused.status.code(), Some(1), "{}", text(&refused.stderr));
        assert!(text(&refused.stderr).contains(&format!("but Agent trusts {RELEASE_KEY}")), "{}", text(&refused.stderr));
        assert!(!text(&refused.stderr).contains(&encoded[24..64]));
        assert!(!dir.join(MANIFEST).exists());
        assert!(!dir.join(SIGNATURE).exists());

        let signing = run(&script, &sign, pem.as_bytes());
        assert!(signing.status.success(), "{}", text(&signing.stderr));
        assert_eq!(verify_folder(&dir, &key, "0.1.149", "linux-x86_64"), Ok("0.1.150".into()));
        assert_eq!(verify_folder(&dir, &Key::release(), "0.1.149", "linux-x86_64").unwrap_err(), "Refused the update, its signature is not Agent's.");
        assert_eq!(verify_folder(&dir, &key, "0.1.149", "windows-x86_64").unwrap_err(), "Refused the update, it is built for linux-x86_64 and this is windows-x86_64.");
        let checked = run(&script, &check, b"");
        assert!(checked.status.success(), "{}", text(&checked.stderr));

        // The detached signature of a whole file, as the Windows zip gets one.
        let file = dir.join("libcef.so");
        let detached = run(&script, &["sign-file", file.to_str().unwrap()], pem.as_bytes());
        assert!(detached.status.success(), "{}", text(&detached.stderr));
        assert!(signed(&std::fs::read(&file).unwrap(), &std::fs::read(dir.join("libcef.so.sig")).unwrap(), &key));
        std::fs::remove_file(dir.join("libcef.so.sig")).unwrap();

        // A file changed after signing fails both checks.
        std::fs::write(dir.join("locales/en-US.pak"), b"strinGs").unwrap();
        assert_eq!(verify_folder(&dir, &key, "0.1.149", "linux-x86_64").unwrap_err(), "Refused the update, locales/en-US.pak changed after signing.");
        let changed = run(&script, &check, b"");
        assert_eq!(changed.status.code(), Some(1));
        assert!(text(&changed.stderr).contains("'locales/en-US.pak' in"), "{}", text(&changed.stderr));
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&tree).unwrap();
    }

    #[test]
    fn the_release_key_is_an_ed25519_public_key_and_checks_nothing_else() {
        let key = Key::release();
        assert_eq!(key.0.len(), 32);
        assert!(!signed(b"agent-update-manifest 1\n", &[0; 64], &key));
        assert!(!signed(b"x", &[0; 10], &key));
    }
}
