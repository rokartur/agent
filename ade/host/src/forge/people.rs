//! Who a repository is read as, and the pictures of the people its pull requests and issues name.

use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use base64::Engine;
use serde_json::Value;

use super::host::{Provider, Remote};
use super::run::{Cli, Program};
use super::{Reach, bitbucket, bitbucket_data_center, forgejo};

/// What a host says of a repository once, for every later read of its lists.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Known {
    /// Who is signed in; empty when the host does not say, as for a token of a repository.
    pub login: String,
    pub private: bool,
}

type Slot = Arc<Mutex<Option<Known>>>;
static KNOWN: LazyLock<Mutex<HashMap<u64, Slot>>> = LazyLock::new(Default::default);

/// Asked of the host once for a repository and a sign-in, until `forget`. A host that did not answer is asked again.
pub(super) fn known(reach: &Reach, dir: &Path) -> Known {
    if reach.repo.is_empty() {
        return Known::default();
    }
    // Two reads that start together wait for one answer.
    let slot = KNOWN.lock().unwrap().entry(sign_in(reach)).or_default().clone();
    let mut held = slot.lock().unwrap();
    if held.is_none() {
        *held = ask(reach, dir);
    }
    held.clone().unwrap_or_default()
}

/// The sign-ins may have changed: every host is asked again.
pub(super) fn forget() {
    KNOWN.lock().unwrap().clear();
}

/// The repository and whose sign-in reads it, as a hash: the token itself is not kept here.
fn sign_in(reach: &Reach) -> u64 {
    let host = reach.repo.split('/').next().unwrap_or_default();
    let saved = reach.settings.hosts.iter().find(|each| each.host.eq_ignore_ascii_case(host));
    let mut hasher = DefaultHasher::new();
    (&reach.repo, &reach.cli.env, &reach.cli.bin).hash(&mut hasher);
    saved.map(|host| (&host.account, &host.token, &host.email, &host.api_token, &host.url)).hash(&mut hasher);
    hasher.finish()
}

fn ask(reach: &Reach, dir: &Path) -> Option<Known> {
    const VIEWER: &str = "query($owner:String!,$repo:String!){viewer{login} repository(owner:$owner,name:$repo){isPrivate}}";
    let slug = reach.repo.split_once('/').map_or("", |(_, slug)| slug);
    if reach.provider == Provider::Github {
        let said = reach.cli.json(Program::Gh, dir, &["api", "graphql", "-F", "owner={owner}", "-F", "repo={repo}", "-f", &format!("query={VIEWER}")]).ok()?;
        return Some(Known { login: said["data"]["viewer"]["login"].as_str()?.into(), private: said["data"]["repository"]["isPrivate"] == true });
    }
    let login = match reach.provider {
        Provider::Gitlab | Provider::Forgejo | Provider::Bitbucket | Provider::BitbucketDataCenter => reach.me(dir),
        _ => return Some(Known::default()),
    };
    let private = match reach.provider {
        Provider::Gitlab => reach.cli.json(Program::Glab, dir, &["api", "projects/:id"]).map(|project| project["visibility"] == "private"),
        Provider::Forgejo => forgejo::get(reach, dir, &format!("repos/{slug}")).map(|repository| repository["private"] == true),
        Provider::BitbucketDataCenter => bitbucket_data_center::private(reach),
        _ => bitbucket::private(reach),
    };
    if login.is_err() && private.is_err() {
        return None;
    }
    Some(Known { login: login.unwrap_or_default(), private: private.unwrap_or_default() })
}

/// The address of a person's picture, or empty. `gh` prints none, but GitHub serves a user's by the login; an app has
/// no such address.
pub(super) fn picture(reach: &Reach, person: &Value) -> String {
    if let Some(given) = ["avatarUrl", "avatar_url"].iter().find_map(|field| person[*field].as_str()) {
        return given.to_string();
    }
    let login = person["login"].as_str().unwrap_or("");
    let app = person["is_bot"] == true || person["__typename"] == "Bot";
    let plain = !login.is_empty() && login.len() <= 39 && login.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    if app || !plain || !reach.repo.starts_with("github.com/") { String::new() } else { format!("https://avatars.githubusercontent.com/{login}?s=80") }
}

/// The picture of everyone `item` names, by login.
pub(super) fn pictures(reach: &Reach, item: &Value) -> BTreeMap<String, String> {
    fn find(reach: &Reach, value: &Value, found: &mut BTreeMap<String, String>) {
        if let Some(login) = value["login"].as_str() {
            let address = picture(reach, value);
            if !address.is_empty() {
                found.insert(login.to_string(), address);
            }
        }
        match value {
            Value::Array(values) => values.iter().for_each(|value| find(reach, value, found)),
            Value::Object(fields) => fields.iter().filter(|(name, _)| *name != "author" || value["isBot"] != true).for_each(|(_, value)| find(reach, value, found)),
            _ => {}
        }
    }
    let mut found = BTreeMap::new();
    find(reach, item, &mut found);
    found
}

const PICTURE_BYTES: usize = 1 << 20;
const PICTURES_KEPT: usize = 500;
/// The kinds a page draws as an image only: SVG is left out, since it can hold a script.
const PICTURE_KINDS: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// `address` when it is a picture of the host the repository is on: its own, or the one the host keeps pictures on.
fn allowed(address: &str, provider: Provider, remote: &Remote) -> Option<String> {
    let url = url::Url::parse(address).ok()?;
    let own = url.host_str().is_some_and(|host| match provider {
        Provider::Github => remote.host == "github.com" && host == "avatars.githubusercontent.com",
        Provider::Bitbucket => ["bitbucket.org", "avatar-management--avatars.us-west-2.prod.public.atl-paas.net"].contains(&host),
        Provider::Gitlab | Provider::Forgejo | Provider::BitbucketDataCenter => host.eq_ignore_ascii_case(&remote.host),
        _ => false,
    });
    let plain = url.scheme() == "https" && url.port().is_none() && url.username().is_empty() && url.password().is_none();
    (own && plain).then(|| url.to_string())
}

/// The picture at `address` as a data URL. No sign-in goes with the request and no redirect is followed.
pub(super) fn fetch(cli: &Cli, provider: Provider, remote: &Remote, address: &str) -> Result<String, String> {
    static KEPT: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);
    let address = allowed(address, provider, remote).ok_or("This picture is not on the repository's host.")?;
    if let Some(kept) = KEPT.lock().unwrap().get(&address) {
        return Ok(kept.clone());
    }
    let most = PICTURE_BYTES.to_string();
    let config = format!("url = \"{}\"\nrequest = \"GET\"\n", super::tracker::quoted(&address));
    // The first argument keeps the user's own `.curlrc` out: it may follow redirects or send a sign-in.
    let args = ["--disable", "--silent", "--fail", "--globoff", "--max-time", "15", "--max-filesize", &most, "--proto", "=https", "--write-out", "%{stderr}%{content_type}", "--config", "-"];
    let output = cli.run(Program::Curl, &std::env::temp_dir(), &args, Some(config.as_bytes()), Duration::from_secs(20))?;
    if !output.status.success() {
        return Err("The host did not send the picture.".into());
    }
    if output.stdout.is_empty() || output.stdout.len() > PICTURE_BYTES {
        return Err("The picture is empty or larger than 1 MB.".into());
    }
    let said = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
    let kind = said.split(';').next().unwrap_or_default().trim();
    let kind = PICTURE_KINDS.into_iter().find(|known| *known == kind).ok_or("The host sent something that is not a picture.")?;
    let data = format!("data:{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(&output.stdout));
    let mut kept = KEPT.lock().unwrap();
    if kept.len() >= PICTURES_KEPT {
        kept.clear();
    }
    kept.insert(address, data.clone());
    Ok(data)
}

/// The colour of a label as `#rrggbb`, or empty.
pub(super) fn label_color(label: &Value) -> String {
    let hex = label["color"].as_str().unwrap_or("").trim().trim_start_matches('#');
    if hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()) { format!("#{}", hex.to_ascii_lowercase()) } else { String::new() }
}

/// Whether `login` is among those a pull request asks for a review.
pub(super) fn asks_review_of(item: &Value, login: &str) -> bool {
    !login.is_empty() && item["reviewRequests"].as_array().into_iter().flatten().any(|asked| asked["login"].as_str().is_some_and(|asked| asked.eq_ignore_ascii_case(login)))
}
