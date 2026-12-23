//! What this computer keeps about links, in the app's folder: `linked-hosts.json` for what the settings show, and
//! `linked-hosts.secrets.json` for the tokens alone, both written whole through a temporary file and readable by this
//! user only. A file that does not read locks the page rather than being replaced: nothing is lost by a downgrade.
//!
//! A link has two ends. Here, `links` are the computers this one may work on (it holds their tokens), and `inbound`
//! the computers that may work here (this one holds only their SHA-256, and the client access token each stands for).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::access::Access;

pub const FILE: &str = "linked-hosts.json";
pub const SECRETS: &str = "linked-hosts.secrets.json";
pub const DAY_MS: u64 = 24 * 60 * 60 * 1000;
/// A link unused for this long ends, as a paired device does on the other computer.
pub const LINK_LIFE_MS: u64 = 30 * DAY_MS;
/// A revoked or ended link is remembered this long, so its computer hears why its token stopped working.
pub const ENDED_KEPT_MS: u64 = 30 * DAY_MS;
pub const MAX_LINKS: usize = 64;
pub const MAX_ROUTES: usize = 8;
pub const MAX_STARTED: usize = 256;
pub const LABEL_MAX: usize = 64;

/// The weights of the load balancing page, as the environments page stores them.
pub const PREFER: u8 = 100;
pub const NORMAL: u8 = 50;
pub const LESS: u8 = 25;
pub const MANUAL: u8 = 0;

/// Pull request sharing with one linked computer, as this computer allows it (T3 Code's pull request routing).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum Pr {
    #[default]
    Off,
    /// Pull requests, their checks and logs may be read through the other computer's source control access.
    Read,
    /// And merged, commented on, closed and re-run through it.
    Act,
}

impl Pr {
    pub fn title(self) -> &'static str {
        match self {
            Pr::Off => "Off",
            Pr::Read => "Read PRs",
            Pr::Act => "Read and act",
        }
    }
}

fn normal() -> u8 {
    NORMAL
}

/// A computer this one may work on.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub id: String,
    /// The link's id on the other computer, which its proofs and calls name.
    pub remote: String,
    /// The other computer's environment id: what it answers as.
    pub environment: String,
    /// The name it gave itself.
    pub label: String,
    /// The name it has on this computer; empty for its own.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub icon: String,
    /// Origins of its client access listener, preferred first.
    pub routes: Vec<String>,
    pub access: Access,
    /// Pull request sharing as this computer allows it.
    #[serde(default)]
    pub pr: Pr,
    /// As the other computer allows it, from its last answer.
    #[serde(default)]
    pub remote_pr: Pr,
    #[serde(default = "normal")]
    pub weight: u8,
    pub created: u64,
    /// When a route last answered as the computer.
    #[serde(default)]
    pub reached: u64,
    /// When the last attempt found no route.
    #[serde(default)]
    pub failed: u64,
    /// When it ends unless it is used before; each use moves it forward.
    #[serde(default)]
    pub expires: u64,
    /// The last failure: no route, or a call the computer refused.
    #[serde(default)]
    pub error: String,
    /// The route the last call went through.
    #[serde(default)]
    pub route: String,
    /// Routes where the computer refused the link's token.
    #[serde(default)]
    pub refused: Vec<String>,
    /// `revoked`, `expired` or `unlinked` once the other computer said the link ended.
    #[serde(default)]
    pub ended: String,
    /// Days by date, each the checks made and those that found the computer.
    #[serde(default)]
    pub presence: BTreeMap<String, (u32, u32)>,
    /// Its sessions with a turn running at the last look.
    #[serde(default)]
    pub busy: u32,
    /// Sessions this link started there, newest last.
    #[serde(default)]
    pub started: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Link {
    pub fn shown(&self) -> &str {
        if self.name.is_empty() { &self.label } else { &self.name }
    }
}

/// A computer that may work on this one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Inbound {
    pub id: String,
    /// Its client access client: revoking that ends the link.
    pub client: String,
    pub environment: String,
    pub label: String,
    pub access: Access,
    /// Pull request sharing as this computer allows it to that one.
    #[serde(default)]
    pub pr: Pr,
    /// It may read and change this computer's settings, no further than its access. The owner gives this right with the
    /// invitation alone: a link made without it, or by a version before it, has none until it is made again.
    #[serde(default)]
    pub settings: bool,
    /// The SHA-256 of the link's token.
    pub token_sha256: String,
    pub created: u64,
    #[serde(default)]
    pub used: u64,
    /// Sessions it started here, newest last: the only ones it may change below full access.
    #[serde(default)]
    pub started: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A link that ended here, by its token's SHA-256, so the other computer hears why.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ended {
    /// The link's id here, which its proofs name.
    #[serde(default)]
    pub id: String,
    pub token_sha256: String,
    pub at: u64,
    /// `revoked`, `expired` or `unlinked`.
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stored {
    /// The owner turned linked environments on for this computer.
    #[serde(default)]
    pub enabled: bool,
    /// This installation's environment id, made when it is first turned on.
    #[serde(default)]
    pub environment: String,
    /// New sessions may start on linked computers by their load.
    #[serde(default)]
    pub balancing: bool,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default)]
    pub inbound: Vec<Inbound>,
    #[serde(default)]
    pub ended: Vec<Ended>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The tokens, apart: a view, a log line or an event never reads this file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Secrets {
    /// A link's token, by the link's id here.
    #[serde(default)]
    pub links: BTreeMap<String, String>,
    /// The client access token an inbound link stands for, by its id.
    #[serde(default)]
    pub inbound: BTreeMap<String, String>,
}

pub struct Store {
    root: PathBuf,
    pub stored: Stored,
    pub secrets: Secrets,
    /// Why nothing may change: a file that does not read.
    pub broken: Option<String>,
}

fn read<T: serde::de::DeserializeOwned + Default>(path: &Path) -> Result<T, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| format!("{} does not read ({error}). Linked environments are off until it is fixed or removed.", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(format!("Cannot read {} ({error}). Linked environments are off until it can be read.", path.display())),
    }
}

impl Store {
    /// Reads what is kept under `root`. Nothing is written.
    pub fn open(root: &Path) -> Store {
        let (stored, secrets) = (read::<Stored>(&root.join(FILE)), read::<Secrets>(&root.join(SECRETS)));
        let broken = stored.as_ref().err().or(secrets.as_ref().err()).cloned();
        Store { root: root.to_path_buf(), stored: stored.unwrap_or_default(), secrets: secrets.unwrap_or_default(), broken }
    }

    /// Makes a change and writes it, or changes nothing. The secrets are written first, so a link on disk never
    /// misses a token it was given; a token whose link is gone is dropped by the next write.
    pub fn change<T>(&mut self, change: impl FnOnce(&mut Stored, &mut Secrets) -> Result<T, String>) -> Result<T, String> {
        if let Some(reason) = &self.broken {
            return Err(reason.clone());
        }
        let (mut stored, mut secrets) = (self.stored.clone(), self.secrets.clone());
        let result = change(&mut stored, &mut secrets)?;
        secrets.links.retain(|id, _| stored.links.iter().any(|link| &link.id == id));
        secrets.inbound.retain(|id, _| stored.inbound.iter().any(|inbound| &inbound.id == id));
        if secrets != self.secrets {
            write(&self.root.join(SECRETS), &serde_json::to_value(&secrets).map_err(|error| error.to_string())?)?;
            self.secrets = secrets;
        }
        if stored != self.stored {
            write(&self.root.join(FILE), &serde_json::to_value(&stored).map_err(|error| error.to_string())?)?;
            self.stored = stored;
        }
        Ok(result)
    }

    pub fn link(&self, id: &str) -> Option<&Link> {
        self.stored.links.iter().find(|link| link.id == id)
    }

    pub fn token(&self, id: &str) -> Option<super::secret::Token> {
        self.secrets.links.get(id).map(|token| super::secret::Token::kept(token))
    }
}

fn write(path: &Path, value: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| format!("Cannot create {} ({error}). Nothing was changed.", parent.display()))?;
    }
    ade_core::store::write_json(path, value)
}

/// A name as a computer gives it: one line, at most `LABEL_MAX` characters, no control characters.
pub fn plain(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(LABEL_MAX).collect()
}

/// The date of `now` as a day's key, in UTC.
pub fn day(now: u64) -> String {
    let days = (now / DAY_MS) as i64;
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Records a check of a computer: `online` or not, on the day of `now`. Two weeks are kept.
pub fn sample(presence: &mut BTreeMap<String, (u32, u32)>, now: u64, online: bool) {
    let entry = presence.entry(day(now)).or_default();
    entry.0 += 1;
    entry.1 += u32::from(online);
    while presence.len() > 14 {
        let oldest = presence.keys().next().cloned().unwrap_or_default();
        presence.remove(&oldest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(id: &str) -> Link {
        Link { id: id.into(), remote: "r".into(), environment: "e".into(), label: "Studio".into(), routes: vec!["https://studio.example.ts.net".into()], created: 1, ..Link::default() }
    }

    #[test]
    fn nothing_is_written_until_something_changes_and_then_only_this_user_reads_it() {
        let root = tempfile::tempdir().unwrap();
        let mut store = Store::open(root.path());
        assert!(store.broken.is_none() && store.stored == Stored::default());
        assert!(std::fs::read_dir(root.path()).unwrap().next().is_none(), "opening writes nothing");
        store
            .change(|stored, secrets| {
                stored.links.push(link("a"));
                secrets.links.insert("a".into(), "token-a".into());
                Ok(())
            })
            .unwrap();
        let again = Store::open(root.path());
        assert_eq!(again.stored.links.len(), 1);
        assert_eq!(again.token("a").unwrap().expose(), "token-a");
        let shown = std::fs::read_to_string(root.path().join(FILE)).unwrap();
        assert!(!shown.contains("token-a"), "the token is not in the file the page's view is made from");
        #[cfg(unix)]
        for file in [FILE, SECRETS] {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(root.path().join(file)).unwrap().permissions().mode() & 0o077, 0, "{file}");
        }
    }

    #[test]
    fn a_failed_change_changes_nothing_and_a_token_goes_with_its_link() {
        let root = tempfile::tempdir().unwrap();
        let mut store = Store::open(root.path());
        store
            .change(|stored, secrets| {
                stored.links.push(link("a"));
                secrets.links.insert("a".into(), "token-a".into());
                Ok(())
            })
            .unwrap();
        let refused: Result<(), String> = store.change(|stored, _| {
            stored.links.clear();
            Err("no".into())
        });
        assert!(refused.is_err() && store.stored.links.len() == 1);
        store
            .change(|stored, _| {
                stored.links.clear();
                Ok(())
            })
            .unwrap();
        assert!(Store::open(root.path()).secrets.links.is_empty(), "no token outlives its link");
    }

    #[test]
    fn a_file_that_does_not_read_locks_without_being_replaced() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join(FILE), b"{ not json").unwrap();
        let mut store = Store::open(root.path());
        assert!(store.broken.as_deref().is_some_and(|reason| reason.contains("does not read")));
        assert!(
            store
                .change(|stored, _| {
                    stored.enabled = true;
                    Ok(())
                })
                .is_err()
        );
        assert_eq!(std::fs::read(root.path().join(FILE)).unwrap(), b"{ not json");
    }

    #[test]
    fn fields_of_a_newer_version_are_kept() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join(FILE),
            br#"{"enabled": true, "future": 1, "links": [{"id": "a", "remote": "r", "environment": "e", "label": "L", "routes": [], "access": "auto", "created": 1, "later": true}]}"#,
        )
        .unwrap();
        let mut store = Store::open(root.path());
        store
            .change(|stored, _| {
                stored.balancing = true;
                Ok(())
            })
            .unwrap();
        let written: Value = serde_json::from_slice(&std::fs::read(root.path().join(FILE)).unwrap()).unwrap();
        assert_eq!((written["future"].clone(), written["links"][0]["later"].clone(), written["links"][0]["weight"].clone()), (serde_json::json!(1), serde_json::json!(true), serde_json::json!(50)));
    }

    #[test]
    fn days_are_dates_and_two_weeks_are_kept() {
        assert_eq!(day(0), "1970-01-01");
        assert_eq!(day(1_800_000_000_000), "2027-01-15");
        assert_eq!(day(951_782_400_000), "2000-02-29");
        let mut presence = BTreeMap::new();
        for at in 0..20 {
            sample(&mut presence, at * DAY_MS, at % 2 == 0);
        }
        sample(&mut presence, 19 * DAY_MS + 1, true);
        assert_eq!(presence.len(), 14);
        assert_eq!(presence.get(&day(19 * DAY_MS)), Some(&(2, 1)));
        assert_eq!(plain("  A\u{7}\nB  "), "AB");
        assert_eq!(plain(&"x".repeat(100)).len(), LABEL_MAX);
    }
}
