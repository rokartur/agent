//! Color themes of the Open VSX registry (`open-vsx.ts`): what a search finds under a license that lets anyone take
//! it, and the archive of one, checked against its published sum. Nothing is asked before the user searches, and only
//! what they typed is sent.

use std::process::Stdio;

use serde_json::Value;

use crate::automations::crypto::{hex, sha256};

const REGISTRY: &str = "https://open-vsx.org/api/";
/// The licenses a theme may be taken under.
pub const LICENSES: [&str; 9] = ["0BSD", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "CC0-1.0", "ISC", "MIT", "MPL-2.0", "Unlicense"];
const FILE: usize = 256 * 1024;
const RESULTS: usize = 16;
pub const INVALID: &str = "Open VSX returned invalid extension data.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extension {
    pub publisher: String,
    pub name: String,
    pub version: String,
    pub title: String,
    pub license: String,
    download: String,
    checksum: String,
}

impl Extension {
    /// One without its files, to hold an archive against.
    pub fn new(publisher: &str, name: &str, version: &str, title: &str, license: &str) -> Extension {
        Extension { publisher: publisher.into(), name: name.into(), version: version.into(), title: title.into(), license: license.into(), download: String::new(), checksum: String::new() }
    }
}

fn id(value: &Value) -> Result<String, String> {
    let text = value.as_str().ok_or(INVALID)?;
    let rest = |byte: u8| byte.is_ascii_alphanumeric() || b"._+-".contains(&byte);
    let good = text.len() <= 151 && text.bytes().next().is_some_and(|byte| byte.is_ascii_alphanumeric()) && text.bytes().all(rest);
    if good { Ok(text.into()) } else { Err(INVALID.into()) }
}

/// The file at `url` of the registry, of `limit` bytes at most.
fn read(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    // Parsed too: `..` in a path would leave the registry's part of the site.
    let whole = crate::shell::Url::parse(url).map_err(|_| INVALID)?;
    if !url.starts_with(REGISTRY) || !whole.as_str().starts_with(REGISTRY) {
        return Err(INVALID.into());
    }
    let curl = crate::updates::tools::tool(if cfg!(windows) { "curl.exe" } else { "curl" })?;
    let limits = limit.to_string();
    let args =
        ["-q", "--silent", "--fail", "--proto", "=https", "--proto-redir", "=https", "--location", "--max-redirs", "5", "--connect-timeout", "8", "--max-time", "15", "--max-filesize", &limits, "--"];
    let answer = curl.sealed().args(args).arg(whole.as_str()).stdin(Stdio::null()).stderr(Stdio::null()).output().map_err(|error| error.to_string())?;
    // 63 is curl's own word for a file past the limit.
    if answer.stdout.len() > limit || answer.status.code() == Some(63) {
        return Err("The Open VSX file is too large.".into());
    }
    if answer.status.success() { Ok(answer.stdout) } else { Err("Open VSX did not return the requested file.".into()) }
}

fn json(bytes: &[u8]) -> Result<Value, String> {
    serde_json::from_slice(bytes).map_err(|_| INVALID.into())
}

/// None for an extension nobody may take the themes of.
fn extension(publisher: String, name: String, detail: &Value) -> Result<Option<Extension>, String> {
    let file = |key: &str| detail["files"][key].as_str().map(str::to_string);
    let (Some(download), Some(checksum)) = (file("download"), file("sha256")) else { return Err(INVALID.into()) };
    if detail["name"] != name.as_str() || detail["namespace"] != publisher.as_str() {
        return Err(INVALID.into());
    }
    let Some(license) = detail["license"].as_str().filter(|license| LICENSES.contains(license)) else { return Ok(None) };
    let title = detail["displayName"].as_str().map_or_else(|| name.clone(), |title| title.chars().take(100).collect());
    Ok(Some(Extension { publisher, name, version: id(&detail["version"])?, title, license: license.into(), download, checksum }))
}

fn search_with(term: &str, read: impl Fn(&str, usize) -> Result<Vec<u8>, String> + Sync) -> Result<Vec<Extension>, String> {
    let mut url = crate::shell::Url::parse(&format!("{REGISTRY}-/search")).map_err(|error| error.to_string())?;
    url.query_pairs_mut().extend_pairs([("query", term.trim()), ("category", "Themes"), ("size", "16"), ("sortBy", "relevance"), ("sortOrder", "desc")]);
    let answer = json(&read(url.as_str(), 512 * 1024)?)?;
    let found = answer["extensions"].as_array().ok_or(INVALID)?;
    let one = |hit: &Value| {
        let (publisher, name) = (id(&hit["namespace"])?, id(&hit["name"])?);
        let detail = json(&read(&format!("{REGISTRY}{publisher}/{name}/latest"), FILE)?)?;
        extension(publisher, name, &detail)
    };
    let hits: Vec<_> = std::thread::scope(|scope| {
        let asked: Vec<_> = found.iter().take(RESULTS).map(|hit| scope.spawn(|| one(hit))).collect();
        asked.into_iter().map(|hit| hit.join().unwrap_or_else(|_| Err(INVALID.into()))).collect()
    });
    if !hits.is_empty() && hits.iter().all(Result::is_err) {
        return Err("Could not read the Open VSX results.".into());
    }
    Ok(hits.into_iter().filter_map(|hit| hit.ok().flatten()).collect())
}

/// The theme extensions `term` finds. It waits for the network: call it off the main thread.
pub fn search(term: &str) -> Result<Vec<Extension>, String> {
    search_with(term, read)
}

fn archive_with(extension: &Extension, read: impl Fn(&str, usize) -> Result<Vec<u8>, String>) -> Result<Vec<u8>, String> {
    let sum = String::from_utf8(read(&extension.checksum, 1024)?).map_err(|_| INVALID)?;
    let sum = sum.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
    if sum.len() != 64 || !sum.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(INVALID.into());
    }
    let archive = read(&extension.download, 20 * 1024 * 1024)?;
    if hex(&sha256(&archive)) == sum { Ok(archive) } else { Err("The Open VSX checksum does not match.".into()) }
}

/// The archive of an extension, as its publisher signed it off. It waits for the network.
pub fn archive(extension: &Extension) -> Result<Vec<u8>, String> {
    archive_with(extension, read)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn detail(name: &str, license: &str) -> Value {
        json!({ "namespace": "acme", "name": name, "version": "1.2.0", "displayName": "Night", "license": license,
            "files": { "download": format!("{REGISTRY}acme/{name}/1.2.0/file/{name}.vsix"), "sha256": format!("{REGISTRY}acme/{name}/1.2.0/file/{name}.sha256") } })
    }

    #[test]
    fn a_search_lists_what_may_be_taken() {
        let found = search_with("  one dark ", |url, _| {
            Ok(if url.contains("/-/search?") {
                assert!(url.contains("query=one+dark&category=Themes&size=16"), "{url}");
                json!({ "extensions": [{ "namespace": "acme", "name": "night" }, { "namespace": "acme", "name": "closed" }, { "namespace": "../x", "name": "a" }] })
            } else if url.ends_with("/acme/night/latest") {
                detail("night", "MIT")
            } else {
                detail("closed", "GPL-3.0")
            }
            .to_string()
            .into_bytes())
        })
        .unwrap();
        assert_eq!(found.iter().map(|found| (&*found.title, &*found.version, &*found.license)).collect::<Vec<_>>(), [("Night", "1.2.0", "MIT")]);
        assert_eq!(
            search_with("x", |url, _| if url.contains("search") { Ok(br#"{"extensions":[{"namespace":"a","name":"b"}]}"#.to_vec()) } else { Err("no".into()) }).unwrap_err(),
            "Could not read the Open VSX results."
        );
        assert_eq!(search_with("x", |_, _| Ok(b"{}".to_vec())).unwrap_err(), INVALID);
    }

    #[test]
    fn an_archive_is_what_its_sum_says() {
        let night = extension("acme".into(), "night".into(), &detail("night", "MIT")).unwrap().unwrap();
        let sum = hex(&sha256(b"zip"));
        let answer = |sum: String| move |url: &str, _: usize| Ok(if url.ends_with(".sha256") { sum.clone().into_bytes() } else { b"zip".to_vec() });
        assert_eq!(archive_with(&night, answer(format!("{}  night.vsix\n", sum.to_uppercase()))).unwrap(), b"zip");
        assert_eq!(archive_with(&night, answer("0".repeat(64))).unwrap_err(), "The Open VSX checksum does not match.");
        assert_eq!(archive_with(&night, answer("zz".into())).unwrap_err(), INVALID);
    }

    #[test]
    fn only_the_registry_is_asked() {
        for url in ["http://open-vsx.org/api/x", "https://open-vsx.org.evil.example/api/x", "https://open-vsx.org/api/../admin", "file:///etc/passwd"] {
            assert_eq!(read(url, 10).unwrap_err(), INVALID, "{url}");
        }
    }
}
